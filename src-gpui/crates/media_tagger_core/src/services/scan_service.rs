use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use crate::{
    app::state::AppState,
    db,
    error::AppResult,
    indexer,
    models::{ScanCompletion, ScanSummary},
    services::{
        db_pool::{OperationPermit, PooledConnection},
        progress::emit_progress,
    },
};

#[cfg(test)]
use crate::db::delete_stale_assets_by_prefix;

const MAX_SCAN_WORKERS: usize = 8;
const SCAN_QUEUE_CAPACITY: usize = 1024;
const SCAN_DB_BATCH_SIZE: usize = 512;
// While discovery dispatches one full batch, workers may finish the already
// queued tasks plus that batch before the next result drain.
const SCAN_RESULT_QUEUE_CAPACITY: usize =
    SCAN_QUEUE_CAPACITY + SCAN_DB_BATCH_SIZE + MAX_SCAN_WORKERS;
/// Minimum spacing of library-revision bumps from committed scan batches.
const SCAN_REVISION_INTERVAL: Duration = Duration::from_secs(1);

/// Decides which committed scan batches carry a library-revision bump.
///
/// Query sessions and duplicate snapshots live only in process memory, so the
/// revision has to move before readers can observe new rows for long, not with
/// every commit. The first batch bumps at once, later batches at most once per
/// interval, and the scan bumps when it ends or fails if any committed batch
/// remains uncovered (ADR 0092).
#[derive(Debug)]
struct ScanRevisionThrottle {
    interval: Duration,
    last_bump: Option<Instant>,
    unbumped_commits: bool,
    bumps: usize,
}

impl ScanRevisionThrottle {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_bump: None,
            unbumped_commits: false,
            bumps: 0,
        }
    }

    /// Whether the batch about to commit must bump inside its transaction.
    fn due(&self, now: Instant) -> bool {
        self.last_bump
            .is_none_or(|last| now.saturating_duration_since(last) >= self.interval)
    }

    /// Records a committed query-visible change and whether it bumped.
    fn committed(&mut self, bumped: bool, now: Instant) {
        if bumped {
            self.last_bump = Some(now);
            self.unbumped_commits = false;
            self.bumps += 1;
        } else {
            self.unbumped_commits = true;
        }
    }
}

/// The scan's single pooled connection and its write policy: IMMEDIATE
/// transactions, yielding to waiting user writes, and throttled revisions.
struct ScanWriter<'a> {
    conn: PooledConnection,
    permit: &'a OperationPermit,
    revisions: ScanRevisionThrottle,
    /// Files per discovery and write batch: `SCAN_DB_BATCH_SIZE`, smaller only in tests.
    batch_size: usize,
    yields: usize,
    yield_time: Duration,
}

impl<'a> ScanWriter<'a> {
    fn new(permit: &'a OperationPermit, batch_size: usize) -> AppResult<Self> {
        Ok(Self {
            conn: permit.connection()?,
            permit,
            revisions: ScanRevisionThrottle::new(SCAN_REVISION_INTERVAL),
            batch_size,
            yields: 0,
            yield_time: Duration::ZERO,
        })
    }

    /// Lets queued favorite/tag/group writes commit before the next batch.
    fn yield_to_user_writes(&mut self) {
        let waited = self.permit.yield_to_user_writes();
        if !waited.is_zero() {
            self.yields += 1;
            self.yield_time += waited;
        }
    }

    fn begin_immediate(&self) -> rusqlite::Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)
    }

    /// Bumps the library revision if any committed batch is still uncovered;
    /// a no-op rescan with no query-visible changes leaves the revision untouched.
    fn finish(&mut self) -> AppResult<()> {
        if self.revisions.unbumped_commits {
            db::bump_library_revision(&self.conn)?;
            self.revisions.committed(true, Instant::now());
        }
        Ok(())
    }
}

/// Compact in-memory set of asset IDs seen under the current scan root, backed
/// by a dense bitset for ordinary positive IDs and a `HashSet` overflow.
#[derive(Default)]
struct SeenAssetIds {
    bits: Vec<u64>,
    overflow: HashSet<i64>,
}

const MAX_SEEN_BITSET_ID: i64 = 32_000_000;

impl SeenAssetIds {
    fn insert(&mut self, id: i64) {
        if (0..=MAX_SEEN_BITSET_ID).contains(&id) {
            let idx = id as usize;
            let word = idx >> 6;
            if word >= self.bits.len() {
                self.bits.resize(word + 1, 0);
            }
            self.bits[word] |= 1u64 << (idx & 63);
        } else {
            self.overflow.insert(id);
        }
    }

    #[inline(always)]
    fn contains(&self, id: i64) -> bool {
        if (0..=MAX_SEEN_BITSET_ID).contains(&id) {
            let idx = id as usize;
            let word = idx >> 6;
            self.bits
                .get(word)
                .is_some_and(|&bits| (bits & (1u64 << (idx & 63))) != 0)
        } else {
            !self.overflow.is_empty() && self.overflow.contains(&id)
        }
    }
}

impl Drop for ScanWriter<'_> {
    fn drop(&mut self) {
        // An error or panic must not leave committed rows behind an unchanged
        // revision for the rest of the process. Best effort: the error that
        // ended the scan is already being reported.
        if self.revisions.unbumped_commits {
            let _ = db::bump_library_revision(&self.conn);
        }
    }
}

pub fn sort_scan_roots_by_created_desc(
    roots: Vec<crate::models::ScanRoot>,
) -> Vec<crate::models::ScanRoot> {
    let mut roots_with_created_at = roots
        .into_iter()
        .map(|path| {
            let created_at = std::fs::metadata(&path.path)
                .and_then(|metadata| metadata.created())
                .ok();
            (path, created_at)
        })
        .collect::<Vec<_>>();

    roots_with_created_at.sort_by(
        |(left_path, left_created), (right_path, right_created)| match (left_created, right_created)
        {
            (Some(left), Some(right)) => right
                .cmp(left)
                .then_with(|| left_path.path.cmp(&right_path.path)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => left_path.path.cmp(&right_path.path),
        },
    );

    roots_with_created_at
        .into_iter()
        .map(|(path, _)| path)
        .collect()
}

pub fn scan_roots(
    roots: &[String],
    state: &AppState,
    permit: &crate::services::db_pool::OperationPermit,
    app: &impl crate::services::progress::ProgressSink,
) -> AppResult<ScanSummary> {
    scan_roots_in_batches(roots, state, permit, app, SCAN_DB_BATCH_SIZE)
}

fn scan_roots_in_batches(
    roots: &[String],
    state: &AppState,
    permit: &crate::services::db_pool::OperationPermit,
    app: &impl crate::services::progress::ProgressSink,
    batch_size: usize,
) -> AppResult<ScanSummary> {
    if roots.is_empty() {
        let _ = emit_progress(
            app,
            "scan-empty",
            0,
            0,
            "No scan folders configured".to_string(),
        );
        return Ok(empty_scan_summary());
    }

    let started = std::time::Instant::now();
    let mut indexed = 0usize;
    let mut removed = 0usize;
    let mut failed = 0usize;
    let mut total_db_writes = 0usize;
    let mut completion = ScanCompletion::Complete;
    let mut writer = ScanWriter::new(permit, batch_size)?;

    for (root_idx, root_str) in roots.iter().enumerate() {
        let root = PathBuf::from(root_str);
        if !is_valid_scan_root(&root) {
            failed += 1;
            completion = ScanCompletion::Partial;
            let _ = emit_progress(
                app,
                "scan-skip",
                root_idx + 1,
                roots.len(),
                format!("Skipping invalid folder: {root_str}"),
            );
            continue;
        }

        let generation = scan_generation().saturating_add(root_idx as i64);
        let scan_worker_count = resolve_scan_worker_count(usize::MAX);
        let (task_sender, task_receiver) =
            mpsc::sync_channel::<(PathBuf, String, indexer::FileFingerprint)>(SCAN_QUEUE_CAPACITY);
        let (result_sender, result_receiver) =
            mpsc::sync_channel::<indexer::IndexResult>(SCAN_RESULT_QUEUE_CAPACITY);
        let shared_task_receiver = Arc::new(Mutex::new(task_receiver));
        let mut worker_handles = Vec::with_capacity(scan_worker_count);

        for worker_idx in 0..scan_worker_count {
            let receiver = Arc::clone(&shared_task_receiver);
            let sender = result_sender.clone();
            let ffmpeg_path = state.ffmpeg_path.clone();
            let operation = permit.clone();
            worker_handles.push(
                thread::Builder::new()
                    .name(format!("scan-worker-{worker_idx}"))
                    .spawn(move || {
                        let _operation = operation;
                        loop {
                            let task = match receiver.lock() {
                                Ok(receiver) => receiver.recv(),
                                Err(_) => return,
                            };
                            let (path, kind, fingerprint) = match task {
                                Ok(task) => task,
                                Err(_) => break,
                            };
                            let result = indexer::scan_one_with_fingerprint(
                                path,
                                kind,
                                ffmpeg_path.as_path(),
                                fingerprint,
                            );
                            if sender.send(result).is_err() {
                                break;
                            }
                        }
                    })?,
            );
        }
        drop(result_sender);

        let mut missing_mapping_ids = Vec::<i64>::new();
        let mut seen_ids = SeenAssetIds::default();
        let mut unchanged_count = 0usize;
        let mut queued = 0usize;
        let mut discovery_failures = 0usize;
        let mut discovered_count = 0usize;
        let mut completed_changed = 0usize;
        let mut changed_indexed = 0usize;
        let mut changed_failed = 0usize;
        let mut pending_writes = Vec::with_capacity(batch_size);
        let mut discovery_batch =
            Vec::<(PathBuf, String, indexer::FileFingerprint)>::with_capacity(batch_size);
        let warnings = indexer::ScanWarningLog::default();
        let discovery = indexer::visit_supported_files(&root, &warnings, |path, kind| {
            discovered_count += 1;
            let fingerprint = match indexer::read_file_fingerprint(&path) {
                Ok(value) => value,
                Err(error) => {
                    discovery_failures += 1;
                    warnings.warn(|| format!("cannot read {}: {error}", path.display()));
                    if discovered_count.is_multiple_of(100) {
                        let _ = emit_progress(
                            app,
                            "counting",
                            discovered_count,
                            discovered_count,
                            format!(
                                "[{}/{}] Discovered {discovered_count} files",
                                root_idx + 1,
                                roots.len()
                            ),
                        );
                    }
                    return Ok(());
                }
            };
            discovery_batch.push((path, kind, fingerprint));
            if discovery_batch.len() >= batch_size {
                dispatch_discovery_batch(
                    &mut writer,
                    &mut discovery_batch,
                    &task_sender,
                    &mut seen_ids,
                    &mut missing_mapping_ids,
                    &mut unchanged_count,
                    &mut total_db_writes,
                    &mut queued,
                    root_str,
                    generation,
                )?;
                drain_ready_scan_results(
                    &mut writer,
                    &result_receiver,
                    &mut pending_writes,
                    &mut seen_ids,
                    &mut completed_changed,
                    &mut changed_indexed,
                    &mut changed_failed,
                    &warnings,
                    root_str,
                    generation,
                )?;
            }
            if discovered_count.is_multiple_of(100) {
                let _ = emit_progress(
                    app,
                    "counting",
                    discovered_count,
                    discovered_count,
                    format!(
                        "[{}/{}] Discovered {discovered_count} files",
                        root_idx + 1,
                        roots.len()
                    ),
                );
            }
            Ok(())
        })?;
        let total = discovery.discovered;
        dispatch_discovery_batch(
            &mut writer,
            &mut discovery_batch,
            &task_sender,
            &mut seen_ids,
            &mut missing_mapping_ids,
            &mut unchanged_count,
            &mut total_db_writes,
            &mut queued,
            root_str,
            generation,
        )?;
        drain_ready_scan_results(
            &mut writer,
            &result_receiver,
            &mut pending_writes,
            &mut seen_ids,
            &mut completed_changed,
            &mut changed_indexed,
            &mut changed_failed,
            &warnings,
            root_str,
            generation,
        )?;
        drop(task_sender);

        if !missing_mapping_ids.is_empty() {
            writer.yield_to_user_writes();
            db::touch_scan_root_assets(&writer.conn, &missing_mapping_ids, root_str, generation)?;
            total_db_writes += missing_mapping_ids.len();
            missing_mapping_ids.clear();
        }
        while completed_changed < queued {
            let result = result_receiver
                .recv()
                .map_err(|e| format!("scan worker disconnected: {e}"))?;
            accept_scan_result(
                &mut writer,
                result,
                &mut pending_writes,
                &mut seen_ids,
                &mut completed_changed,
                &mut changed_indexed,
                &mut changed_failed,
                &warnings,
                root_str,
                generation,
            )?;
            let processed = unchanged_count + completed_changed;
            if processed.is_multiple_of(100) || completed_changed == queued {
                let _ = emit_progress(
                    app,
                    "scanning",
                    processed,
                    total,
                    format!(
                        "[{}/{}] Scanning {processed}/{total}",
                        root_idx + 1,
                        roots.len()
                    ),
                );
            }
        }
        changed_indexed += flush_scan_batch(
            &mut writer,
            &mut pending_writes,
            &mut seen_ids,
            root_str,
            generation,
        )?;
        total_db_writes += changed_indexed;
        indexed += unchanged_count + changed_indexed;
        failed += discovery.traversal_errors + discovery_failures + changed_failed;

        for handle in worker_handles {
            handle
                .join()
                .map_err(|_| "scan worker panicked".to_string())?;
        }
        warnings.finish_root(root_str);

        let root_scan_complete =
            discovery.is_complete() && discovery_failures == 0 && changed_failed == 0;
        if root_scan_complete {
            let existing_root_ids = db::list_scan_root_asset_ids(&writer.conn, root_str)?;
            let stale_asset_ids: Vec<i64> = existing_root_ids
                .into_iter()
                .filter(|&id| !seen_ids.contains(id))
                .collect();
            let removed_for_root = if stale_asset_ids.is_empty() {
                0
            } else {
                writer.yield_to_user_writes();
                let removed_now =
                    db::prune_scan_root_asset_ids(&writer.conn, root_str, &stale_asset_ids)?;
                total_db_writes += stale_asset_ids.len();
                if removed_now > 0 {
                    // The prune bumped inside its own transaction.
                    writer.revisions.committed(true, Instant::now());
                }
                removed_now
            };
            removed += removed_for_root;
            let _ = emit_progress(
                app,
                "cleanup",
                total,
                total,
                format!(
                    "[{}/{}] Cleanup finished, removed {removed_for_root} stale entries",
                    root_idx + 1,
                    roots.len()
                ),
            );
        } else {
            completion = ScanCompletion::Partial;
            let warning_count = discovery.traversal_errors + discovery_failures + changed_failed;
            let _ = emit_progress(
                app,
                "cleanup",
                total,
                total,
                format!(
                    "[{}/{}] Partial scan finished with {warning_count} warning(s); cleanup skipped and existing records preserved",
                    root_idx + 1,
                    roots.len()
                ),
            );
        }
    }

    writer.finish()?;
    if total_db_writes > 0 {
        db::optimize(&writer.conn)?;
    }
    if std::env::var_os("MEDIATAGGER_PERF").is_some() {
        eprintln!(
            "[perf] name=scan elapsed_ms={} indexed={indexed} removed={removed} failed={failed} revision_bumps={} user_write_yields={} yield_ms={}",
            started.elapsed().as_millis(),
            writer.revisions.bumps,
            writer.yields,
            writer.yield_time.as_millis()
        );
    }
    Ok(ScanSummary {
        completion,
        indexed,
        removed,
        failed,
    })
}

fn scan_generation() -> i64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .min(i64::MAX as u128) as i64
}

#[allow(clippy::too_many_arguments)]
fn dispatch_discovery_batch(
    writer: &mut ScanWriter<'_>,
    batch: &mut Vec<(PathBuf, String, indexer::FileFingerprint)>,
    sender: &mpsc::SyncSender<(PathBuf, String, indexer::FileFingerprint)>,
    seen_ids: &mut SeenAssetIds,
    missing_mapping_ids: &mut Vec<i64>,
    unchanged_count: &mut usize,
    total_db_writes: &mut usize,
    queued: &mut usize,
    root: &str,
    generation: i64,
) -> anyhow::Result<()> {
    if batch.is_empty() {
        return Ok(());
    }
    let paths = batch
        .iter()
        .map(|(path, _, _)| path.to_string_lossy().to_string())
        .collect::<Vec<_>>();
    let existing = db::list_asset_fingerprints_for_root_paths(&writer.conn, root, &paths)?;
    for (path, kind, fingerprint) in batch.drain(..) {
        let path_text = path.to_string_lossy().to_string();
        if let Some((current, mapped_to_root)) = existing.get(&path_text) {
            if current.kind == kind
                && current.size_bytes == fingerprint.size_bytes
                && current.modified_at_ns == fingerprint.modified_at_ns
            {
                seen_ids.insert(current.id);
                *unchanged_count += 1;
                if !mapped_to_root {
                    missing_mapping_ids.push(current.id);
                }
                continue;
            }
        }
        sender
            .send((path, kind, fingerprint))
            .map_err(|e| anyhow::anyhow!("scan task queue disconnected: {e}"))?;
        *queued += 1;
    }
    if missing_mapping_ids.len() >= writer.batch_size {
        writer.yield_to_user_writes();
        db::touch_scan_root_assets(&writer.conn, missing_mapping_ids, root, generation)?;
        *total_db_writes += missing_mapping_ids.len();
        missing_mapping_ids.clear();
    }
    Ok(())
}

fn flush_scan_batch(
    writer: &mut ScanWriter<'_>,
    pending: &mut Vec<indexer::IndexedItem>,
    seen_ids: &mut SeenAssetIds,
    root: &str,
    generation: i64,
) -> AppResult<usize> {
    if pending.is_empty() {
        return Ok(0);
    }
    writer.yield_to_user_writes();
    let bump = writer.revisions.due(Instant::now());
    let tx = writer.begin_immediate()?;
    let mut batch_ids = Vec::with_capacity(pending.len());
    for item in pending.iter() {
        let id = db::upsert_indexed_asset_returning_id(
            &tx,
            &item.asset,
            item.fingerprint_mtime_ns,
            item.is_animated,
            root,
            generation,
        )?;
        batch_ids.push(id);
    }
    // Sessions are in-memory, so a crash cannot leave a stale one behind; a
    // live process sees these rows after the next throttled, final, or
    // error-path bump (`ScanRevisionThrottle`, `ScanWriter::drop`).
    if bump {
        db::bump_library_revision_in_tx(&tx)?;
    }
    tx.commit()?;
    for id in batch_ids {
        seen_ids.insert(id);
    }
    writer.revisions.committed(bump, Instant::now());
    let written = pending.len();
    pending.clear();
    Ok(written)
}

#[allow(clippy::too_many_arguments)]
fn drain_ready_scan_results(
    writer: &mut ScanWriter<'_>,
    receiver: &mpsc::Receiver<indexer::IndexResult>,
    pending: &mut Vec<indexer::IndexedItem>,
    seen_ids: &mut SeenAssetIds,
    completed: &mut usize,
    indexed: &mut usize,
    failed: &mut usize,
    warnings: &indexer::ScanWarningLog,
    root: &str,
    generation: i64,
) -> AppResult<()> {
    while let Ok(result) = receiver.try_recv() {
        accept_scan_result(
            writer, result, pending, seen_ids, completed, indexed, failed, warnings, root,
            generation,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn accept_scan_result(
    writer: &mut ScanWriter<'_>,
    result: indexer::IndexResult,
    pending: &mut Vec<indexer::IndexedItem>,
    seen_ids: &mut SeenAssetIds,
    completed: &mut usize,
    indexed: &mut usize,
    failed: &mut usize,
    warnings: &indexer::ScanWarningLog,
    root: &str,
    generation: i64,
) -> AppResult<()> {
    *completed += 1;
    *failed += result.failed;
    if let Some(warning) = result.warning {
        warnings.warn(|| warning);
    }
    if let Some(item) = result.item {
        pending.push(item);
    }
    if pending.len() >= writer.batch_size {
        *indexed += flush_scan_batch(writer, pending, seen_ids, root, generation)?;
    }
    Ok(())
}

fn resolve_scan_worker_count(total_files: usize) -> usize {
    let available_parallelism = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(4);
    resolve_scan_worker_count_with_parallelism(total_files, available_parallelism)
}

fn resolve_scan_worker_count_with_parallelism(
    total_files: usize,
    available_parallelism: usize,
) -> usize {
    if total_files == 0 {
        return 1;
    }

    let workers = available_parallelism.clamp(1, MAX_SCAN_WORKERS);
    workers.min(total_files)
}

fn empty_scan_summary() -> ScanSummary {
    ScanSummary {
        completion: ScanCompletion::Complete,
        indexed: 0,
        removed: 0,
        failed: 0,
    }
}

fn is_valid_scan_root(root: &Path) -> bool {
    root.exists() && root.is_dir()
}

#[cfg(test)]
fn cleanup_stale_assets_for_root(
    conn: &rusqlite::Connection,
    root: &str,
    now_unix: i64,
) -> AppResult<usize> {
    Ok(delete_stale_assets_by_prefix(conn, root, now_unix)?)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use crate::{db, test_support::new_asset};

    use super::{
        cleanup_stale_assets_for_root, empty_scan_summary, is_valid_scan_root,
        resolve_scan_worker_count_with_parallelism,
    };

    #[test]
    fn revision_throttle_bumps_first_batch_then_once_per_interval() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut throttle = super::ScanRevisionThrottle::new(second);
        assert!(throttle.due(start), "the first batch always bumps");
        throttle.committed(true, start);
        assert!(!throttle.unbumped_commits);

        for offset in [1, 400, 999] {
            let now = start + Duration::from_millis(offset);
            assert!(!throttle.due(now), "batch at +{offset} ms must not bump");
            throttle.committed(false, now);
        }
        assert!(throttle.unbumped_commits);

        let later = start + second;
        assert!(throttle.due(later));
        throttle.committed(true, later);
        assert!(!throttle.unbumped_commits);
        assert_eq!(throttle.bumps, 2);
    }

    fn writer_fixture() -> (
        tempfile::TempDir,
        std::sync::Arc<crate::services::db_pool::DatabaseRuntime>,
    ) {
        let dir = tempdir().expect("tempdir");
        let runtime = crate::services::db_pool::DatabaseRuntime::new(dir.path().join("media.db"));
        db::init_schema(&runtime.admit().unwrap().connection().unwrap()).unwrap();
        (dir, runtime)
    }

    fn revision(runtime: &std::sync::Arc<crate::services::db_pool::DatabaseRuntime>) -> i64 {
        db::current_library_revision(&runtime.admit().unwrap().connection().unwrap()).unwrap()
    }

    #[test]
    fn scan_writer_bumps_on_early_exit_only_when_commits_are_uncovered() {
        let (_dir, runtime) = writer_fixture();
        let permit = runtime.admit().unwrap();
        let before = revision(&runtime);

        // Error/panic exit after an unbumped batch: Drop bumps once.
        let mut writer = super::ScanWriter::new(&permit, super::SCAN_DB_BATCH_SIZE).unwrap();
        writer.revisions.committed(true, std::time::Instant::now());
        writer.revisions.committed(false, std::time::Instant::now());
        drop(writer);
        assert_eq!(revision(&runtime), before + 1);

        // Every commit already covered: no extra bump.
        let mut writer = super::ScanWriter::new(&permit, super::SCAN_DB_BATCH_SIZE).unwrap();
        writer.revisions.committed(true, std::time::Instant::now());
        drop(writer);
        assert_eq!(revision(&runtime), before + 1);

        // The success path bumps when an uncovered commit exists, and Drop then has nothing to do.
        let mut writer = super::ScanWriter::new(&permit, super::SCAN_DB_BATCH_SIZE).unwrap();
        writer.revisions.committed(false, std::time::Instant::now());
        writer.finish().unwrap();
        drop(writer);
        assert_eq!(revision(&runtime), before + 2);

        // No-op scan with zero uncovered commits leaves the revision untouched.
        let mut writer = super::ScanWriter::new(&permit, super::SCAN_DB_BATCH_SIZE).unwrap();
        writer.finish().unwrap();
        drop(writer);
        assert_eq!(revision(&runtime), before + 2);
    }

    #[test]
    fn scan_holds_one_connection_and_throttles_batch_revisions() {
        let (dir, runtime) = writer_fixture();
        let root = dir.path().join("library");
        fs::create_dir_all(&root).unwrap();
        let seed = root.join("seed.png");
        image::RgbImage::new(2, 2).save(&seed).unwrap();
        // The property is one connection and throttled revisions across batches, not the
        // production batch size: 20 files in batches of 8 still give three batches (8 + 8 + 4).
        assert_eq!(super::SCAN_DB_BATCH_SIZE, 512, "the production batch size");
        for index in 1..20 {
            fs::copy(&seed, root.join(format!("copy-{index}.png"))).unwrap();
        }
        db::add_scan_root(
            &runtime.admit().unwrap().connection().unwrap(),
            &root.to_string_lossy(),
        )
        .unwrap();
        let state = crate::test_support::app_state_over(
            runtime.clone(),
            &dir.path().join("media.db"),
            &dir.path().join("thumbs"),
            1,
        );
        let before = revision(&runtime);
        let most_checked_out = std::sync::atomic::AtomicUsize::new(0);
        let sink = |_progress: crate::models::ScanProgress| -> crate::error::AppResult<()> {
            most_checked_out.fetch_max(
                runtime.checked_out_connections(),
                std::sync::atomic::Ordering::SeqCst,
            );
            Ok(())
        };
        let started = std::time::Instant::now();
        let permit = runtime.admit().unwrap();
        let summary = super::scan_roots_in_batches(
            &[root.to_string_lossy().into()],
            &state,
            &permit,
            &sink,
            8,
        )
        .unwrap();
        let elapsed = started.elapsed();
        assert_eq!(summary.indexed, 20);
        assert_eq!(
            most_checked_out.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        let bumps = revision(&runtime) - before;
        // First batch plus the final bump, and at most one per elapsed second.
        assert!(bumps >= 2, "{bumps}");
        assert!(
            bumps <= 2 + elapsed.as_secs() as i64,
            "{bumps} in {elapsed:?}"
        );
    }

    #[test]
    fn resolve_scan_worker_count_uses_single_worker_for_empty_batches() {
        assert_eq!(resolve_scan_worker_count_with_parallelism(0, 8), 1);
    }

    #[test]
    fn resolve_scan_worker_count_does_not_exceed_file_count() {
        assert_eq!(resolve_scan_worker_count_with_parallelism(3, 12), 3);
    }

    #[test]
    fn resolve_scan_worker_count_respects_available_parallelism() {
        assert_eq!(resolve_scan_worker_count_with_parallelism(200, 6), 6);
    }

    #[test]
    fn resolve_scan_worker_count_falls_back_to_at_least_one_worker() {
        assert_eq!(resolve_scan_worker_count_with_parallelism(5, 0), 1);
    }

    #[test]
    fn empty_scan_summary_returns_zeroed_counts() {
        let summary = empty_scan_summary();
        assert_eq!(summary.indexed, 0);
        assert_eq!(summary.removed, 0);
        assert_eq!(summary.failed, 0);
    }

    #[test]
    fn is_valid_scan_root_detects_missing_and_existing_directories() {
        let tmp = tempdir().expect("tempdir");
        let valid_root = tmp.path().join("library");
        fs::create_dir_all(&valid_root).expect("create valid root");
        let invalid_root = tmp.path().join("missing-root");

        assert!(is_valid_scan_root(&valid_root));
        assert!(!is_valid_scan_root(&invalid_root));
    }

    #[test]
    fn cleanup_stale_assets_for_root_removes_missing_files_under_root() {
        let tmp = tempdir().expect("tempdir");
        let db_path = tmp.path().join("media.db");

        let conn = db::open_connection(&db_path).expect("open db");
        db::init_schema(&conn).expect("init schema");

        let root = tmp.path().join("library");
        fs::create_dir_all(&root).expect("create root");
        let current = root.join("current.png");
        image::RgbImage::new(2, 2)
            .save(&current)
            .expect("save current image");
        db::upsert_asset(&conn, &new_asset(&current, "image", 10, None))
            .expect("seed current asset");

        let stale = root.join("stale.png");
        db::upsert_asset(&conn, &new_asset(&stale, "image", 1, None)).expect("seed stale asset");

        conn.execute(
            "UPDATE assets SET indexed_at = 10 WHERE path = ?1",
            rusqlite::params![current.to_string_lossy().to_string()],
        )
        .expect("set current indexed_at");
        conn.execute(
            "UPDATE assets SET indexed_at = 1 WHERE path = ?1",
            rusqlite::params![stale.to_string_lossy().to_string()],
        )
        .expect("set stale indexed_at");

        let removed = cleanup_stale_assets_for_root(&conn, &root.to_string_lossy(), 5)
            .expect("cleanup stale");
        assert_eq!(removed, 1);

        let conn = db::open_connection(&db_path).expect("reopen db");
        let page = db::test_support::session_page(&conn, 0, 50, &[], &[], None, false)
            .expect("list assets");
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].path, current.to_string_lossy().to_string());
    }

    struct ScanFixture {
        dir: tempfile::TempDir,
        runtime: std::sync::Arc<crate::services::db_pool::DatabaseRuntime>,
        state: crate::app::state::AppState,
        root: std::path::PathBuf,
    }

    /// A temporary library folder, its database and an `AppState` over it.
    fn scan_fixture() -> ScanFixture {
        let (dir, runtime) = writer_fixture();
        let root = dir.path().join("library");
        fs::create_dir_all(&root).unwrap();
        db::add_scan_root(
            &runtime.admit().unwrap().connection().unwrap(),
            &root.to_string_lossy(),
        )
        .unwrap();
        let state = crate::test_support::app_state_over(
            runtime.clone(),
            &dir.path().join("media.db"),
            &dir.path().join("thumbs"),
            1,
        );
        ScanFixture {
            dir,
            runtime,
            state,
            root,
        }
    }

    impl ScanFixture {
        /// Scans `roots` in batches of `batch_size`: the summary and every progress event.
        fn scan(
            &self,
            roots: &[&std::path::Path],
            batch_size: usize,
        ) -> (crate::models::ScanSummary, Vec<crate::models::ScanProgress>) {
            let events = std::sync::Mutex::new(Vec::new());
            let sink = |progress: crate::models::ScanProgress| -> crate::error::AppResult<()> {
                events.lock().unwrap().push(progress);
                Ok(())
            };
            let roots = roots
                .iter()
                .map(|root| root.to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            let permit = self.runtime.admit().unwrap();
            let summary =
                super::scan_roots_in_batches(&roots, &self.state, &permit, &sink, batch_size)
                    .unwrap();
            (summary, events.into_inner().unwrap())
        }

        fn scan_root(&self) -> (crate::models::ScanSummary, Vec<crate::models::ScanProgress>) {
            self.scan(&[self.root.as_path()], super::SCAN_DB_BATCH_SIZE)
        }

        /// The indexed (size, modified_at, width) of the file `path`, if it has a row.
        fn asset(&self, path: &std::path::Path) -> Option<(i64, i64, Option<i64>)> {
            use rusqlite::OptionalExtension;
            self.runtime
                .admit()
                .unwrap()
                .connection()
                .unwrap()
                .query_row(
                    "SELECT size_bytes, modified_at, width FROM assets WHERE path = ?1",
                    [path.to_string_lossy().to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .unwrap()
        }

        fn asset_count(&self) -> i64 {
            self.runtime
                .admit()
                .unwrap()
                .connection()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM assets", [], |row| row.get(0))
                .unwrap()
        }
    }

    fn is_complete(summary: &crate::models::ScanSummary) -> bool {
        matches!(summary.completion, crate::models::ScanCompletion::Complete)
    }

    fn set_modified(path: &std::path::Path, modified: std::time::SystemTime) {
        fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    }

    #[test]
    fn a_scan_root_that_is_a_file_fails_the_root_and_the_other_roots_still_scan() {
        let fixture = scan_fixture();
        let file_root = fixture.dir.path().join("photo.jpg");
        fs::write(&file_root, b"not a folder").unwrap();
        let photo = fixture.root.join("one.jpg");
        fs::write(&photo, b"junk").unwrap();

        let (summary, events) = fixture.scan(&[&file_root, &fixture.root], 8);

        assert_eq!(summary.failed, 1);
        assert!(!is_complete(&summary));
        assert_eq!(summary.indexed, 1);
        let skip = events
            .iter()
            .find(|event| event.phase == "scan-skip")
            .expect("the skipped root is reported");
        assert_eq!((skip.processed, skip.total), (1, 2));
        assert_eq!(fixture.asset_count(), 1, "the file root is not indexed");
        assert!(fixture.asset(&photo).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_scan_reports_discovery_every_hundred_files_and_ends_with_all_files_scanned() {
        use std::os::unix::fs::PermissionsExt;
        let mut fixture = scan_fixture();
        for index in 0..100 {
            fs::write(fixture.root.join(format!("file-{index:03}.jpg")), b"junk").unwrap();
        }
        // One video whose probe is slow, so a result is still outstanding when the
        // results ready after discovery are drained and the scan waits for the rest.
        fs::write(fixture.root.join("slow.mp4"), b"junk").unwrap();
        let tools = fixture.dir.path().join("tools");
        fs::create_dir_all(&tools).unwrap();
        let probe = tools.join("ffprobe");
        fs::write(&probe, b"#!/bin/sh\nsleep 0.1\n").unwrap();
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
        fixture.state.ffmpeg_path = tools.join("ffmpeg");

        let (summary, events) = fixture.scan_root();

        assert_eq!(summary.indexed, 101);
        assert!(is_complete(&summary));
        let counting = events
            .iter()
            .filter(|event| event.phase == "counting")
            .map(|event| (event.processed, event.total))
            .collect::<Vec<_>>();
        assert_eq!(counting, vec![(100, 100)]);
        let last_scanning = events
            .iter()
            .rfind(|event| event.phase == "scanning")
            .expect("a scanning event");
        assert_eq!((last_scanning.processed, last_scanning.total), (101, 101));
    }

    /// Makes the directory unreadable for its files' metadata until dropped.
    #[cfg(unix)]
    struct Unsearchable(std::path::PathBuf);

    #[cfg(unix)]
    impl Unsearchable {
        fn new(directory: &std::path::Path) -> Self {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(directory, fs::Permissions::from_mode(0o444)).unwrap();
            Self(directory.to_path_buf())
        }
    }

    #[cfg(unix)]
    impl Drop for Unsearchable {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_whose_metadata_cannot_be_read_makes_the_root_partial_and_keeps_its_old_rows() {
        let fixture = scan_fixture();
        let kept = fixture.root.join("kept.jpg");
        let vanished = fixture.root.join("vanished.jpg");
        fs::write(&kept, b"junk").unwrap();
        fs::write(&vanished, b"junk").unwrap();
        let (first, _) = fixture.scan_root();
        assert_eq!(first.indexed, 2);

        fs::remove_file(&vanished).unwrap();
        let locked_folder = fixture.root.join("locked");
        fs::create_dir_all(&locked_folder).unwrap();
        let locked = locked_folder.join("a.jpg");
        fs::write(&locked, b"junk").unwrap();
        let _unsearchable = Unsearchable::new(&locked_folder);
        if fs::metadata(&locked).is_ok() {
            return; // A privileged user is not kept out.
        }

        let (summary, _) = fixture.scan_root();

        assert_eq!(summary.failed, 1);
        assert!(!is_complete(&summary));
        assert_eq!(summary.removed, 0);
        assert!(
            fixture.asset(&vanished).is_some(),
            "a partial root keeps its old rows"
        );
        assert!(fixture.asset(&kept).is_some());
    }

    #[test]
    fn a_second_scan_reads_again_only_the_files_whose_size_or_modified_time_changed() {
        let fixture = scan_fixture();
        let [same, resized, touched] =
            ["same.png", "resized.png", "touched.png"].map(|name| fixture.root.join(name));
        for path in [&same, &resized, &touched] {
            image::RgbImage::new(2, 2).save(path).unwrap();
        }
        let original = |path: &std::path::Path| fs::metadata(path).unwrap().modified().unwrap();
        let (same_modified, resized_modified, touched_modified) =
            (original(&same), original(&resized), original(&touched));
        let (first, _) = fixture.scan_root();
        assert_eq!(first.indexed, 3);
        let (same_size, _, same_width) = fixture.asset(&same).unwrap();
        assert_eq!(same_width, Some(2));
        let (_, touched_seconds, _) = fixture.asset(&touched).unwrap();

        // Unchanged fingerprint behind other bytes: not read again.
        fs::write(&same, vec![0u8; same_size as usize]).unwrap();
        set_modified(&same, same_modified);
        // Another size, the same modified time.
        image::RgbImage::new(9, 9).save(&resized).unwrap();
        set_modified(&resized, resized_modified);
        // Another modified time, the same size.
        let touched_size = fs::metadata(&touched).unwrap().len() as usize;
        fs::write(&touched, vec![0u8; touched_size]).unwrap();
        let later = touched_modified + std::time::Duration::from_secs(5);
        set_modified(&touched, later);
        assert_ne!(fs::metadata(&resized).unwrap().len() as i64, same_size);

        let (second, _) = fixture.scan_root();

        assert_eq!(second.indexed, 3);
        assert_eq!(fixture.asset(&same).unwrap().2, Some(2), "not read again");
        let (size, _, width) = fixture.asset(&resized).unwrap();
        assert_eq!(size, fs::metadata(&resized).unwrap().len() as i64);
        assert_eq!(width, Some(9), "a new size is read again");
        let (_, seconds, width) = fixture.asset(&touched).unwrap();
        assert_eq!(seconds, touched_seconds + 5);
        assert_eq!(width, None, "a new modified time is read again");
    }

    #[test]
    fn a_scan_counts_unchanged_files_across_batches_as_indexed() {
        let fixture = scan_fixture();
        for index in 0..3 {
            fs::write(fixture.root.join(format!("file-{index}.jpg")), b"junk").unwrap();
        }
        let (first, _) = fixture.scan(&[&fixture.root], 2);
        assert_eq!(first.indexed, 3);

        let (second, _) = fixture.scan(&[&fixture.root], 2);

        assert_eq!(second.indexed, 3);
        assert_eq!(second.removed, 0);
        assert!(is_complete(&second));
    }

    #[test]
    fn a_scan_yields_to_a_waiting_user_write_before_it_writes_a_batch() {
        let (dir, runtime) = writer_fixture();
        let permit = runtime.admit().unwrap();
        db::add_scan_root(&permit.connection().unwrap(), "root").unwrap();
        let mut writer = super::ScanWriter::new(&permit, 1).unwrap();
        let user = permit.user_write_connection().unwrap();
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let user_write = {
            let finished = finished.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(30));
                finished.store(true, std::sync::atomic::Ordering::SeqCst);
                drop(user);
            })
        };
        let mut pending = vec![crate::indexer::IndexedItem {
            asset: new_asset(&dir.path().join("one.jpg"), "image", 1, None),
            fingerprint_mtime_ns: 1,
            is_animated: None,
        }];

        let mut seen_ids = super::SeenAssetIds::default();
        let written =
            super::flush_scan_batch(&mut writer, &mut pending, &mut seen_ids, "root", 1).unwrap();

        assert_eq!(written, 1);
        assert!(
            finished.load(std::sync::atomic::Ordering::SeqCst),
            "the batch waited for the user write"
        );
        user_write.join().unwrap();
    }

    #[test]
    fn unchanged_rescan_keeps_revision_and_handles_overlapping_roots_and_deletes() {
        let (dir, runtime) = writer_fixture();
        let outer = dir.path().join("outer");
        let inner = outer.join("inner");
        fs::create_dir_all(&inner).unwrap();
        image::RgbImage::new(2, 2)
            .save(outer.join("top.png"))
            .unwrap();
        image::RgbImage::new(2, 2)
            .save(inner.join("nested.png"))
            .unwrap();

        let outer_str = outer.to_string_lossy().to_string();
        let inner_str = inner.to_string_lossy().to_string();
        {
            let conn = runtime.admit().unwrap().connection().unwrap();
            db::add_scan_root(&conn, &outer_str).unwrap();
            db::add_scan_root(&conn, &inner_str).unwrap();
        }
        let state = crate::test_support::app_state_over(
            runtime.clone(),
            &dir.path().join("media.db"),
            &dir.path().join("thumbs"),
            1,
        );
        let permit = runtime.admit().unwrap();
        let noop = |_: crate::models::ScanProgress| Ok(());

        // 1. Initial scan of outer indexes both files and creates mappings for outer.
        let first =
            super::scan_roots(std::slice::from_ref(&outer_str), &state, &permit, &noop).unwrap();
        assert_eq!(first.indexed, 2);
        assert_eq!(first.removed, 0);

        // 2. Unchanged rescan of outer performs zero revision bumps and keeps mappings intact.
        let rev_after_first = revision(&runtime);
        let rescan =
            super::scan_roots(std::slice::from_ref(&outer_str), &state, &permit, &noop).unwrap();
        assert_eq!(rescan.indexed, 2);
        assert_eq!(rescan.removed, 0);
        assert_eq!(revision(&runtime), rev_after_first);

        // 3. Scanning overlapping inner root creates missing mapping for nested.png without
        // bumping the library revision (asset itself was unchanged).
        let overlap =
            super::scan_roots(std::slice::from_ref(&inner_str), &state, &permit, &noop).unwrap();
        assert_eq!(overlap.indexed, 1);
        assert_eq!(overlap.removed, 0);
        assert_eq!(revision(&runtime), rev_after_first);
        {
            let conn = permit.connection().unwrap();
            assert_eq!(
                db::list_scan_root_asset_ids(&conn, &inner_str)
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                db::list_scan_root_asset_ids(&conn, &outer_str)
                    .unwrap()
                    .len(),
                2
            );
        }

        // 4. Deleting nested.png and scanning ONLY inner removes inner's mapping while outer
        // still owns the row (removed == 0); scanning outer then prunes the now-orphaned row.
        fs::remove_file(inner.join("nested.png")).unwrap();
        let prune_inner =
            super::scan_roots(std::slice::from_ref(&inner_str), &state, &permit, &noop).unwrap();
        assert_eq!(prune_inner.removed, 0);
        assert_eq!(revision(&runtime), rev_after_first);

        let prune_outer =
            super::scan_roots(std::slice::from_ref(&outer_str), &state, &permit, &noop).unwrap();
        assert_eq!(prune_outer.removed, 1);
        assert!(revision(&runtime) > rev_after_first);
    }

    #[test]
    fn seen_asset_ids_handles_overflow_in_boundary_word() {
        let mut seen = super::SeenAssetIds::default();
        let boundary = super::MAX_SEEN_BITSET_ID;
        assert_eq!(boundary % 64, 0);

        // Inserting MAX_SEEN_BITSET_ID allocates word `boundary >> 6` (bit 0).
        // IDs boundary+1..=boundary+63 map to the same word index but live in `overflow`.
        seen.insert(boundary);
        seen.insert(-1);
        for id in (boundary + 1)..=(boundary + 63) {
            if id % 2 == 1 {
                seen.insert(id);
            }
        }
        seen.insert(boundary + 64);

        assert!(seen.contains(boundary));
        assert!(seen.contains(-1));
        assert!(!seen.contains(-2));
        for id in (boundary + 1)..=(boundary + 63) {
            assert_eq!(
                seen.contains(id),
                id % 2 == 1,
                "boundary overflow id {id} lookup mismatch"
            );
        }
        assert!(seen.contains(boundary + 64));
        assert!(!seen.contains(boundary + 65));
    }
}
