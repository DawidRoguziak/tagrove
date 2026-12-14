//! The lock of the checkout, `artifacts/gpui-control/active.lock` (port of `acquireLock` and
//! `releaseLock`). One controller owns a checkout at a time. The file is created exclusively
//! and removed only by its owner; a lock nobody owns any more is never recognized or removed
//! here, because a stale lock is for a person to inspect (docs/development/testing.md,
//! troubleshooting: never delete a lock because a client cannot connect).

use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::fsx;

/// The relative path of the lock in the repository.
pub const GPUI_CONTROL_LOCK: &str = "artifacts/gpui-control/active.lock";

/// What the lock file says: the session and the process (the daemon) that owns the checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockOwner {
    pub id: String,
    pub pid: u32,
}

/// The lock a controller holds; give it back with [`release_lock`].
#[derive(Debug)]
pub struct Lock {
    handle: File,
}

/// Creates the lock file exclusively and writes `owner` into it (compact JSON, no line
/// break). Refuses when the file exists.
pub fn acquire_lock(lock_path: &Path, owner: &LockOwner) -> Result<Lock, String> {
    let mut handle = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(lock_path)
    {
        Ok(handle) => handle,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(format!(
                "A GPUI controller may already own this checkout. Inspect {}; do not delete a live lock.",
                lock_path.display()
            ));
        }
        Err(error) => return Err(fsx::node_message(&error, "open", lock_path)),
    };
    let text = serde_json::to_string(owner).map_err(|error| error.to_string())?;
    handle
        .write_all(text.as_bytes())
        .map_err(|error| fsx::node_message(&error, "write", lock_path))?;
    Ok(Lock { handle })
}

/// Removes the lock only while it still names this session, so a lock another controller
/// wrote is never deleted. Returns whether it was removed; a lock that is gone, or cannot be
/// read as a lock, is left alone and is not an error.
pub fn release_lock(lock_path: &Path, lock: Lock, id: &str) -> Result<bool, String> {
    drop(lock.handle);
    let owner = fs::read_to_string(lock_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    if owner
        .as_ref()
        .and_then(|owner| owner.get("id"))
        .and_then(serde_json::Value::as_str)
        != Some(id)
    {
        return Ok(false);
    }
    fs::remove_file(lock_path).map_err(|error| fsx::node_message(&error, "unlink", lock_path))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn owner(id: &str, pid: u32) -> LockOwner {
        LockOwner {
            id: id.to_owned(),
            pid,
        }
    }

    fn read(path: &Path) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(path).expect("read the lock")).expect("JSON")
    }

    // gpui-control-support.test.js: "the checkout lock is exclusive and only its owner
    // removes it".
    #[test]
    fn the_checkout_lock_is_exclusive_and_only_its_owner_removes_it() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let lock_path = directory.path().join("active.lock");

        let first = acquire_lock(&lock_path, &owner(ID, 100)).expect("the first lock");
        assert_eq!(read(&lock_path), serde_json::json!({"id": ID, "pid": 100}));
        // The file holds compact JSON in the order id, pid, and nothing else.
        assert_eq!(
            fs::read_to_string(&lock_path).expect("text"),
            format!("{{\"id\":\"{ID}\",\"pid\":100}}")
        );
        let error = acquire_lock(&lock_path, &owner(OTHER, 101)).expect_err("a second lock");
        assert!(error.contains("may already own this checkout"), "{error}");
        assert!(error.contains("do not delete a live lock"), "{error}");
        assert_eq!(read(&lock_path), serde_json::json!({"id": ID, "pid": 100}));
        assert_eq!(release_lock(&lock_path, first, ID), Ok(true));
        assert!(!lock_path.exists());

        // A lock that names another session is left alone.
        let second = acquire_lock(&lock_path, &owner(ID, 100)).expect("the second lock");
        fs::write(&lock_path, format!("{{\"id\":\"{OTHER}\",\"pid\":101}}")).expect("overwrite");
        assert_eq!(release_lock(&lock_path, second, ID), Ok(false));
        assert_eq!(
            read(&lock_path),
            serde_json::json!({"id": OTHER, "pid": 101})
        );

        // A lock that is already gone is not an error.
        fs::remove_file(&lock_path).expect("remove");
        let third = acquire_lock(&lock_path, &owner(ID, 100)).expect("the third lock");
        fs::remove_file(&lock_path).expect("remove");
        assert_eq!(release_lock(&lock_path, third, ID), Ok(false));
    }

    #[test]
    fn a_lock_file_that_is_not_json_is_not_removed() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let lock_path = directory.path().join("active.lock");
        let lock = acquire_lock(&lock_path, &owner(ID, 1)).expect("lock");
        fs::write(&lock_path, "not json").expect("overwrite");
        assert_eq!(release_lock(&lock_path, lock, ID), Ok(false));
        assert!(lock_path.exists());
    }
}
