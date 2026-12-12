use super::*;

/// Total time an ordinary connection waits for a busy SQLite lock.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

#[cfg(test)]
thread_local! {
    static TEST_BUSY_TIMEOUT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

fn current_busy_timeout() -> Duration {
    #[cfg(test)]
    if let Some(override_timeout) = TEST_BUSY_TIMEOUT.with(std::cell::Cell::get) {
        return override_timeout;
    }
    BUSY_TIMEOUT
}

/// Busy handler for short user metadata writes. SQLite's default handler
/// backs off to 100 ms sleeps, so a waiting writer can keep missing the short
/// gaps between back-to-back scan batches. This one retries every millisecond
/// within the same `BUSY_TIMEOUT` budget.
pub(crate) fn poll_busy_lock_quickly(attempt: i32) -> bool {
    thread_local! {
        static STARTED: std::cell::Cell<Option<std::time::Instant>> =
            const { std::cell::Cell::new(None) };
    }
    let started = STARTED.with(|started| {
        if attempt == 0 || started.get().is_none() {
            started.set(Some(std::time::Instant::now()));
        }
        started.get().unwrap_or_else(std::time::Instant::now)
    });
    if started.elapsed() >= current_busy_timeout() {
        return false;
    }
    thread::sleep(Duration::from_millis(1));
    true
}

/// Open an isolated database during startup or in service fixtures.
pub fn open_connection(db_path: &Path) -> anyhow::Result<Connection> {
    open_connection_untracked(db_path)
}

pub(crate) fn open_connection_untracked(db_path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(db_path)
        .with_context(|| format!("cannot open sqlite db at {}", db_path.display()))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "cache_size", -65_536i64)?;
    conn.pragma_update(None, "mmap_size", 268_435_456i64)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(conn)
}

pub fn open_connection_read_only(db_path: &Path) -> anyhow::Result<Connection> {
    open_connection_read_only_untracked(db_path)
}

pub(crate) fn open_connection_read_only_untracked(db_path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("cannot open sqlite db read-only at {}", db_path.display()))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    struct BusyTimeoutGuard(Option<Duration>);

    impl BusyTimeoutGuard {
        fn set(timeout: Duration) -> Self {
            let previous = TEST_BUSY_TIMEOUT.with(|slot| slot.replace(Some(timeout)));
            Self(previous)
        }
    }

    impl Drop for BusyTimeoutGuard {
        fn drop(&mut self) {
            TEST_BUSY_TIMEOUT.with(|slot| slot.set(self.0));
        }
    }

    #[test]
    fn the_busy_handler_retries_until_the_timeout_and_every_new_wait_gets_a_fresh_budget() {
        assert_eq!(BUSY_TIMEOUT, Duration::from_secs(5));
        let budget = Duration::from_millis(60);
        let _guard = BusyTimeoutGuard::set(budget);

        // A wait starts with attempt 0 and retries at once.
        assert!(poll_busy_lock_quickly(0));

        // It keeps retrying and gives up only after the busy timeout has passed.
        let started = Instant::now();
        let hard_limit = budget + Duration::from_secs(2);
        let mut attempt = 1;
        while poll_busy_lock_quickly(attempt) {
            assert!(
                started.elapsed() < hard_limit,
                "the handler never gave up after {attempt} attempts"
            );
            attempt += 1;
        }
        assert!(
            started.elapsed() >= budget - Duration::from_millis(10),
            "gave up after {:?}, before the busy timeout",
            started.elapsed()
        );
        assert!(attempt > 1, "the first retries were granted");

        // The next wait on this thread (attempt 0 again) gets a new budget.
        assert!(poll_busy_lock_quickly(0));
        assert!(poll_busy_lock_quickly(1));
    }

    #[test]
    fn the_busy_handler_lets_a_writer_wait_for_a_lock_that_is_released_soon() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("busy.db");
        let holder = open_connection(&path).expect("holder");
        holder
            .execute_batch("CREATE TABLE t(v INTEGER)")
            .expect("table");
        let mut waiter = open_connection(&path).expect("waiter");
        waiter
            .busy_handler(Some(poll_busy_lock_quickly))
            .expect("busy handler");
        holder
            .execute_batch("BEGIN IMMEDIATE")
            .expect("hold the write lock");

        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            holder.execute_batch("COMMIT").expect("release");
        });
        waiter
            .execute("INSERT INTO t(v) VALUES (1)", [])
            .expect("the write waits for the lock instead of failing");
        release.join().expect("holder thread");

        let rows: i64 = waiter
            .query_row("SELECT COUNT(*) FROM t", [], |row| row.get(0))
            .expect("count");
        assert_eq!(rows, 1);
    }
}
