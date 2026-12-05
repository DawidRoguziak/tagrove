//! Meta-tag search at scale (ADR 0078): 1,000,000 assets and 10,000 links, some in
//! deep chains and some in wide, overlapping families. Times the first page of a
//! query (the session build and its first page, after a revision bump), the ID range
//! of the whole result and a page read, for a meta-tag, an exclusion and two meta-tags
//! ANDed, against the same queries of tags without links. Also times the statement of
//! a plain tag against the former `GROUP BY … HAVING COUNT(*) = n` statement and the
//! write that widens its impact. A measurement, not a check: run alone, in release
//! mode, with `TMPDIR` on a disk-backed file system:
//!
//! ```sh
//! TMPDIR=/var/tmp cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_core \
//!   --features measure --test measure meta_tag_search -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Output lines start with `[meta-tags]` and contain only counts and timings.

use std::{
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Instant,
};

use media_tagger_core::{
    db,
    models::{AssetQueryPageResult, StartAssetQueryResult},
    services::{asset_query_service::AssetQueryFilters, db_pool::DatabaseRuntime},
};

const ROWS: i64 = 1_000_000;
const PAGE_SIZE: usize = 128;
const ITERATIONS: usize = 7;

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1_000.0
}

fn summary(samples: &[f64]) -> String {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let pick = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    format!(
        "n={} min_ms={:.2} p50_ms={:.2} max_ms={:.2}",
        sorted.len(),
        sorted[0],
        pick(0.5),
        sorted[sorted.len() - 1]
    )
}

/// 1M assets with the sort keys the app writes, 20,000 vocabulary tags with 0–3 per
/// asset, `common` on 20%, `rare` on 0.5% and `large` on 36.45% (as many assets as
/// the closure of `family-wide` matches). Links (10,000):
/// - 50 chains of 21 tags (`tag-00001` → `tag-00002` → … → `tag-00021`, …): 1,000
///   links; the top of the first chain is `tag-00021`;
/// - `family-wide` with the 5,000 members `tag-02001` … `tag-07000`;
/// - `family-mid` with the 3,000 members `tag-05001` … `tag-08000`, overlapping
///   the wide family in 2,000 members;
/// - ten families of 100 members each among `tag-09001` … `tag-10000`.
fn seed(path: &Path) -> f64 {
    let started = Instant::now();
    let conn = db::open_connection(path).unwrap();
    db::init_schema(&conn).unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    tx.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         INSERT INTO assets(
           path, file_name, file_name_key, kind, size_bytes, modified_at,
           fingerprint_mtime_ns, is_favorite, media_group_key,
           media_group_key_normalized, media_group_order
         )
         SELECT
           '/synthetic/' || printf('%03d', i % 1000) || '/asset-' || printf('%07d', i) || '.jpg',
           'asset-' || printf('%07d', i) || '.jpg', 'asset-' || printf('%07d', i) || '.jpg',
           'image', 50000 + i,
           1420070400 + ((i * 2654435761) % 315360000),
           (1420070400 + ((i * 2654435761) % 315360000)) * 1000000000,
           0,
           CASE WHEN (i / 4) % 10 = 0 THEN 'Group ' || (i / 4) ELSE NULL END,
           CASE WHEN (i / 4) % 10 = 0 THEN 'group ' || (i / 4) ELSE NULL END,
           CASE WHEN (i / 4) % 10 = 0 THEN (i % 4) + 1 ELSE NULL END
         FROM n",
        [ROWS],
    )
    .unwrap();
    tx.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
         INSERT INTO tags(id, name) SELECT i, 'tag-' || printf('%05d', i) FROM n;
         INSERT INTO tags(id, name) VALUES
           (20001, 'common'), (20002, 'rare'), (20003, 'family-wide'), (20004, 'family-mid'),
           (20015, 'large');
         WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 9)
         INSERT INTO tags(id, name) SELECT 20005 + i, 'family-small-' || i FROM n;
         INSERT INTO asset_tags(asset_id, tag_id)
           SELECT a.id, ((a.id * 13 + j.j * 7919) % 20000) + 1
           FROM assets a
           JOIN (SELECT 0 AS j UNION ALL SELECT 1 UNION ALL SELECT 2) j ON j.j < a.id % 4;
         INSERT INTO asset_tags(asset_id, tag_id) SELECT id, 20001 FROM assets WHERE id % 5 = 2;
         INSERT INTO asset_tags(asset_id, tag_id) SELECT id, 20002 FROM assets WHERE id % 200 = 3;
         INSERT INTO asset_tags(asset_id, tag_id) SELECT id, 20015 FROM assets WHERE id % 2000 < 729;
         UPDATE assets SET tag_count = (SELECT COUNT(*) FROM asset_tags WHERE asset_id = assets.id);
         INSERT INTO tag_meta(tag_id) SELECT id FROM tags WHERE id > 20000 AND id <> 20015;
         -- 50 chains of 21 tags.
         INSERT INTO tag_links(tag_id, meta_tag_id)
           SELECT id, id + 1 FROM tags WHERE id <= 1050 AND id % 21 <> 0;
         INSERT INTO tag_links(tag_id, meta_tag_id)
           SELECT id, 20003 FROM tags WHERE id BETWEEN 2001 AND 7000;
         INSERT INTO tag_links(tag_id, meta_tag_id)
           SELECT id, 20004 FROM tags WHERE id BETWEEN 5001 AND 8000;
         INSERT INTO tag_links(tag_id, meta_tag_id)
           SELECT id, 20005 + (id - 9001) / 100 FROM tags WHERE id BETWEEN 9001 AND 10000;",
    )
    .unwrap();
    tx.commit().unwrap();
    db::bump_library_revision(&conn).unwrap();
    assert_eq!(db::count_inconsistent_sort_keys(&conn).unwrap(), 0);
    let links: i64 = conn
        .query_row("SELECT COUNT(*) FROM tag_links", [], |row| row.get(0))
        .unwrap();
    assert_eq!(links, 10_000);
    db::optimize(&conn).unwrap();
    ms(started)
}

fn filters(include: &[&str], exclude: &[&str]) -> AssetQueryFilters {
    AssetQueryFilters {
        tags_and: include.iter().map(|tag| (*tag).to_owned()).collect(),
        tags_not: exclude.iter().map(|tag| (*tag).to_owned()).collect(),
        kind: None,
        favorites_only: false,
        meta_filter: None,
    }
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// `start_asset_query` minus IPC: the session build and its first page.
fn start(runtime: &Arc<DatabaseRuntime>, filters: AssetQueryFilters) -> (f64, u64, usize) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst);
    let request = runtime.queries.begin_request("meta-tags", generation);
    let started = Instant::now();
    let permit = runtime.admit().unwrap();
    let result = runtime
        .queries
        .start(&permit, filters, PAGE_SIZE, request, generation)
        .unwrap();
    let elapsed = ms(started);
    match result {
        StartAssetQueryResult::Ready {
            session_id, total, ..
        } => (elapsed, session_id, total),
        StartAssetQueryResult::Superseded => panic!("superseded"),
    }
}

/// Runs a statement to its last row and returns the row count.
fn drain(conn: &rusqlite::Connection, sql: &str, values: &[i64]) -> usize {
    let mut stmt = conn.prepare(sql).unwrap();
    let mut rows = stmt.query(rusqlite::params_from_iter(values)).unwrap();
    let mut count = 0;
    while rows.next().unwrap().is_some() {
        count += 1;
    }
    count
}

#[test]
#[ignore = "measurement: run explicitly, alone, in release mode"]
fn meta_tag_search_at_one_million_assets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("media.db");
    println!(
        "[meta-tags] fixture rows={ROWS} links=10000 seed_ms={:.0}",
        seed(&path)
    );
    let runtime = DatabaseRuntime::new(path.clone());
    let mut writer = db::open_connection(&path).unwrap();

    let cases: [(&str, &[&str], &[&str]); 14] = [
        ("plain_common", &["common"], &[]),
        ("plain_rare", &["rare"], &[]),
        ("plain_vocabulary_tag", &["tag-15000"], &[]),
        ("plain_large", &["large"], &[]),
        ("exclude_plain_large", &[], &["large"]),
        ("meta_chain_top", &["tag-00021"], &[]),
        ("meta_family_wide", &["family-wide"], &[]),
        ("meta_family_small", &["family-small-3"], &[]),
        ("exclude_plain_common", &[], &["common"]),
        ("exclude_meta_family_wide", &[], &["family-wide"]),
        ("and_plain_common_rare", &["common", "rare"], &[]),
        ("and_meta_wide_mid", &["family-wide", "family-mid"], &[]),
        (
            "and_meta_wide_plain_common",
            &["family-wide", "common"],
            &[],
        ),
        (
            "meta_wide_minus_meta_mid",
            &["family-wide"],
            &["family-mid"],
        ),
    ];
    for (name, include, exclude) in cases {
        let mut samples = Vec::new();
        let mut matches = 0;
        let mut session = 0;
        for _ in 0..ITERATIONS {
            db::bump_library_revision(&writer).unwrap();
            let (elapsed, id, total) = start(&runtime, filters(include, exclude));
            samples.push(elapsed);
            matches = total;
            session = id;
        }
        let ranges: Vec<f64> = (0..5)
            .map(|_| {
                let started = Instant::now();
                let permit = runtime.admit().unwrap();
                let bytes = runtime
                    .queries
                    .id_range(&permit, session, 0, matches.max(1) - 1)
                    .unwrap()
                    .expect("current session");
                assert_eq!(bytes.len(), (matches + 1) * 8);
                ms(started)
            })
            .collect();
        let pages: Vec<f64> = (0..5)
            .map(|step| {
                let started = Instant::now();
                let permit = runtime.admit().unwrap();
                let offset = (step * 7_919 * PAGE_SIZE) % matches.max(1);
                let result = runtime
                    .queries
                    .page(&permit, session, offset, PAGE_SIZE)
                    .unwrap();
                assert!(!matches!(result, AssetQueryPageResult::Stale));
                ms(started)
            })
            .collect();
        println!(
            "[meta-tags] metric=first_page filter={name} matches={matches} {}",
            summary(&samples)
        );
        println!(
            "[meta-tags] metric=id_range_whole filter={name} span={matches} {}",
            summary(&ranges)
        );
        println!("[meta-tags] metric=page filter={name} {}", summary(&pages));
    }

    // The statement alone for a plain tag: the former count of assignments
    // against the semi-join on a one-tag closure.
    let conn = db::open_connection(&path).unwrap();
    let common: i64 = conn
        .query_row("SELECT id FROM tags WHERE name = 'common'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let legacy = "SELECT a.id, a.modified_at, a.sort_bucket_id, a.sort_group_null_order,
                         a.media_group_order
                  FROM assets a
                  WHERE a.id IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (?1)
                                 GROUP BY asset_id HAVING COUNT(*) = 1)";
    let closure = "WITH RECURSIVE included_0(id) AS (
                     SELECT id FROM tags WHERE id IN (?1)
                     UNION
                     SELECT l.tag_id FROM tag_links l JOIN included_0 g ON l.meta_tag_id = g.id)
                   SELECT a.id, a.modified_at, a.sort_bucket_id, a.sort_group_null_order,
                          a.media_group_order
                   FROM assets a
                   WHERE a.id IN (SELECT asset_id FROM asset_tags
                                  WHERE tag_id IN (SELECT id FROM included_0))";
    for (name, sql) in [("legacy_having", legacy), ("closure_semi_join", closure)] {
        let mut rows = 0;
        let samples: Vec<f64> = (0..ITERATIONS)
            .map(|_| {
                let started = Instant::now();
                rows = drain(&conn, sql, &[common]);
                ms(started)
            })
            .collect();
        println!(
            "[meta-tags] metric=statement_plain_common form={name} rows={rows} {}",
            summary(&samples)
        );
    }

    // A write on the bottom of a chain widens its impact to the 20 tags above it.
    let samples: Vec<f64> = (0..ITERATIONS)
        .map(|step| {
            let tags = if step % 2 == 0 {
                vec!["tag-00001".to_string()]
            } else {
                vec![]
            };
            let started = Instant::now();
            db::set_asset_tags_with_revision(&mut writer, 3, &tags).unwrap();
            ms(started)
        })
        .collect();
    println!(
        "[meta-tags] metric=set_asset_tags_chain_bottom {}",
        summary(&samples)
    );
}
