//! One mutants run (or install) at a time per checkout: the runs share
//! `src-gpui/target-mutants` (copies, output, the mount points of `REPO_INPUTS`). The lock file
//! names its owner's PID; a lock whose owner is gone is stale and is taken over. Never delete a
//! lock by hand while its owner lives.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The lock as the messages name it, relative to the repository root.
pub const LOCK_PATH: &str = "src-gpui/target-mutants/active.lock";

/// The lock of this process; dropping it removes the file when it still names this process.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
    pid: u32,
}

impl Drop for Lock {
    fn drop(&mut self) {
        if fs::read_to_string(&self.path).is_ok_and(|text| text.trim() == self.pid.to_string()) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Takes `<scratch>/active.lock` for this process (`<pid>\n`, created exclusively), taking over
/// a stale lock; at most two attempts.
pub fn acquire(scratch: &Path) -> Result<Lock, String> {
    acquire_as(scratch, std::process::id(), &process_alive)
}

fn acquire_as(scratch: &Path, pid: u32, is_alive: &dyn Fn(i32) -> bool) -> Result<Lock, String> {
    let path = scratch.join("active.lock");
    for _ in 0..2 {
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                // The lock exists from here on; a failed write leaves it naming no process,
                // which the next run takes over as stale.
                let lock = Lock {
                    path: path.clone(),
                    pid,
                };
                file.write_all(format!("{pid}\n").as_bytes())
                    .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
                return Ok(lock);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let owner = fs::read_to_string(&path)
                    .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
                if !lock_is_stale(&owner, is_alive) {
                    return Err(format!(
                        "another mutants run (PID {}) holds {LOCK_PATH}",
                        owner.trim()
                    ));
                }
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(format!("cannot remove {}: {error}", path.display())),
                }
            }
            Err(error) => return Err(format!("cannot create {}: {error}", path.display())),
        }
    }
    Err("cannot take the mutants lock".to_owned())
}

/// A lock is stale when its text does not start with a positive PID (JavaScript's
/// `parseInt(text, 10)`: leading white space, a sign, then digits) or that process is gone.
pub fn lock_is_stale(text: &str, is_alive: &dyn Fn(i32) -> bool) -> bool {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let digits: &str = &digits[..digits
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(digits.len())];
    if digits.is_empty() || negative {
        return true;
    }
    match digits.parse::<i32>() {
        Ok(pid) if pid > 0 => !is_alive(pid),
        // Zero, or beyond any PID: no process can own it.
        _ => true,
    }
}

/// `kill(pid, 0)` succeeds, or fails only for lack of permission.
pub fn process_alive(pid: i32) -> bool {
    // SAFETY: signal 0 checks for the process and sends nothing.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_is_stale_when_its_owner_is_gone_or_it_names_no_process() {
        assert!(!lock_is_stale("4242\n", &|_| true));
        assert!(lock_is_stale("4242\n", &|_| false));
        assert!(lock_is_stale("", &|_| true));
        assert!(lock_is_stale("not a pid", &|_| true));
        assert!(lock_is_stale("0\n", &|_| true));
        assert!(lock_is_stale("-12\n", &|_| true));
        assert!(lock_is_stale("99999999999999999999\n", &|_| true));
        assert!(!lock_is_stale("  17abc", &|pid| pid == 17));
    }

    #[test]
    fn this_process_is_alive_and_a_reaped_child_is_not() {
        assert!(process_alive(std::process::id() as i32));
        let mut child = std::process::Command::new("true")
            .spawn()
            .expect("spawn true");
        let pid = child.id() as i32;
        child.wait().expect("wait");
        assert!(!process_alive(pid));
    }

    #[test]
    fn the_lock_is_taken_refused_while_its_owner_lives_and_taken_over_when_stale() {
        let scratch = tempfile::tempdir().expect("temporary directory");
        let path = scratch.path().join("active.lock");

        let lock = acquire_as(scratch.path(), 4242, &|_| true).expect("the first run takes it");
        assert_eq!(fs::read_to_string(&path).expect("read"), "4242\n");
        assert_eq!(
            acquire_as(scratch.path(), 7, &|pid| pid == 4242).expect_err("held"),
            "another mutants run (PID 4242) holds src-gpui/target-mutants/active.lock"
        );
        drop(lock);
        assert!(!path.exists(), "released by its owner");

        fs::write(&path, "4242\n").expect("a lock of a dead run");
        let lock = acquire_as(scratch.path(), 7, &|_| false).expect("taken over");
        assert_eq!(fs::read_to_string(&path).expect("read"), "7\n");

        fs::write(&path, "8\n").expect("someone else's lock now");
        drop(lock);
        assert!(
            path.exists(),
            "a lock that names another process is left alone"
        );
    }

    #[test]
    fn a_lock_that_cannot_be_read_is_an_error_and_not_taken_over() {
        let scratch = tempfile::tempdir().expect("temporary directory");
        let path = scratch.path().join("active.lock");
        fs::create_dir(&path).expect("a directory in the way");
        // The directory reads as an error, which is not a stale lock to take over.
        assert!(acquire_as(scratch.path(), 7, &|_| false)
            .expect_err("refused")
            .starts_with("cannot read "));
    }
}
