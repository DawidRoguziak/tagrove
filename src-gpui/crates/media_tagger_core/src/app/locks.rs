use std::sync::{PoisonError, RwLockReadGuard, RwLockWriteGuard, TryLockError};

use crate::services::db_pool::{MaintenancePermit, OperationPermit};

use crate::{app::state::AppState, error::AppResult};

// Lock guards recover from poisoning instead of failing forever: once a
// panicked holder poisoned a mutex, every later command would otherwise be
// rejected for the remaining process lifetime. The protected data stays valid,
// so resuming after a panic is the controlled way to keep serving requests.

fn recover_scan_mutex<'a>(
    result: Result<
        std::sync::MutexGuard<'a, ()>,
        std::sync::PoisonError<std::sync::MutexGuard<'a, ()>>,
    >,
) -> AppResult<std::sync::MutexGuard<'a, ()>> {
    Ok(result.unwrap_or_else(PoisonError::into_inner))
}

fn recover_thumb_write<'a>(
    result: Result<RwLockWriteGuard<'a, ()>, PoisonError<RwLockWriteGuard<'a, ()>>>,
) -> AppResult<RwLockWriteGuard<'a, ()>> {
    Ok(result.unwrap_or_else(PoisonError::into_inner))
}

pub fn with_scan_lock<T>(
    state: &AppState,
    action: impl FnOnce(&OperationPermit) -> AppResult<T>,
) -> AppResult<T> {
    let permit = state.database.admit()?;
    let _guard = recover_scan_mutex(state.scan_lock.lock())?;
    action(&permit)
}

pub fn with_thumb_lock<T>(
    state: &AppState,
    action: impl FnOnce(&OperationPermit) -> AppResult<T>,
) -> AppResult<T> {
    let permit = state.database.admit()?;
    let _guard = recover_thumb_write(state.thumb_lock.write())?;
    action(&permit)
}

/// Admits a thumbnail render/ensure operation without holding `thumb_lock`.
///
/// The service takes [`thumb_read_section`] around each database read,
/// publication commit and file removal, and never while it waits for the
/// scheduler. A waiting exclusive writer (clear, delete, rename, root
/// removal) therefore waits for at most one short section, and new
/// thumbnail work waits only for that writer, not for a long render.
pub fn with_thumb_operation<T>(
    state: &AppState,
    action: impl FnOnce(&OperationPermit) -> AppResult<T>,
) -> AppResult<T> {
    let permit = state.database.admit()?;
    action(&permit)
}

/// Shared `thumb_lock` guard for one short thumbnail section. Callers already
/// hold an operation permit and no other workflow lock; never nest sections.
pub fn thumb_read_section(state: &AppState) -> RwLockReadGuard<'_, ()> {
    state
        .thumb_lock
        .read()
        .unwrap_or_else(PoisonError::into_inner)
}

pub fn with_scan_and_thumb_lock<T>(
    state: &AppState,
    action: impl FnOnce(&OperationPermit) -> AppResult<T>,
) -> AppResult<T> {
    let permit = state.database.admit()?;
    let _scan_guard = recover_scan_mutex(state.scan_lock.lock())?;
    let _thumb_guard = recover_thumb_write(state.thumb_lock.write())?;
    action(&permit)
}

/// [`with_scan_and_thumb_lock`] for interactive commands that must not wait
/// for a scan: returns `Ok(None)` without running `action` when `scan_lock` is
/// already held. Scans and the other combined workflows hold it for their whole
/// run, while the thumbnail write lock that follows waits only for short read
/// sections, so only the scan mutex is tried. The order is unchanged: the
/// permit, then `scan_lock`, then the exclusive `thumb_lock`.
pub fn try_with_scan_and_thumb_lock<T>(
    state: &AppState,
    action: impl FnOnce(&OperationPermit) -> AppResult<T>,
) -> AppResult<Option<T>> {
    let permit = state.database.admit()?;
    let _scan_guard = match state.scan_lock.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return Ok(None),
    };
    let _thumb_guard = recover_thumb_write(state.thumb_lock.write())?;
    action(&permit).map(Some)
}

pub fn with_database_maintenance<T>(
    state: &AppState,
    action: impl FnOnce(&MaintenancePermit) -> AppResult<T>,
) -> AppResult<T> {
    let permit = state.database.maintenance()?;
    let _scan_guard = recover_scan_mutex(state.scan_lock.lock())?;
    let _thumb_guard = recover_thumb_write(state.thumb_lock.write())?;
    action(&permit)
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, TryLockError,
    };
    use std::time::{Duration, Instant};

    use super::{thumb_read_section, with_database_maintenance, with_scan_and_thumb_lock};
    use crate::test_support::app_state;

    /// Waits until `scan_lock` is held by someone else, without holding it in between.
    fn wait_until_scan_lock_is_taken(state: &crate::app::state::AppState) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(state.scan_lock.try_lock(), Err(TryLockError::WouldBlock)) {
            assert!(Instant::now() < deadline, "scan_lock was never taken");
            std::thread::yield_now();
        }
    }

    #[test]
    fn the_combined_lock_takes_scan_lock_before_it_waits_for_the_thumbnail_lock() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let state = app_state(tmp.path(), 1);
        let ran = AtomicBool::new(false);
        let section = thumb_read_section(&state);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                with_scan_and_thumb_lock(&state, |_| {
                    ran.store(true, Ordering::SeqCst);
                    Ok(())
                })
            });
            // The worker holds scan_lock while a short thumbnail section keeps it waiting.
            wait_until_scan_lock_is_taken(&state);
            assert!(!ran.load(Ordering::SeqCst));
            drop(section);
            worker.join().expect("worker").expect("combined lock");
        });
        assert!(ran.load(Ordering::SeqCst));
    }

    #[test]
    fn maintenance_waits_for_admitted_work_before_it_takes_any_workflow_lock() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let state = app_state(tmp.path(), 1);
        let ran = AtomicBool::new(false);
        let operation = state.database.admit().expect("permit");
        let (entering, entered) = mpsc::channel();
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                entering.send(()).expect("signal");
                with_database_maintenance(&state, |_| {
                    ran.store(true, Ordering::SeqCst);
                    Ok(())
                })
            });
            entered.recv().expect("worker started");
            // A negative wait: nothing can signal that the worker is parked in the gate.
            std::thread::sleep(Duration::from_millis(20));
            // While the gate waits for the admitted operation, scan_lock stays free.
            drop(
                state
                    .scan_lock
                    .try_lock()
                    .expect("scan_lock is not taken before the gate"),
            );
            assert!(!ran.load(Ordering::SeqCst));
            drop(operation);
            worker.join().expect("worker").expect("maintenance");
        });
        assert!(ran.load(Ordering::SeqCst));
    }
}
