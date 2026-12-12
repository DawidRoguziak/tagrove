use std::{
    fs,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
};

use super::*;

// Port of "stops an owned process tree, supports repeated cleanup, leaves unrelated process
// alive" of session-support.test.js, with real children (sh with sleeps) in process groups of
// their own, plus the atomicity of "stopping, start, list" that the JavaScript had by being
// single-threaded.

const PROC: &str = "/proc";

fn members(group: u32) -> Vec<u32> {
    live_group_members(Path::new(PROC), group).expect("the process list")
}

/// A shell in its own process group with two sleeping children of its own.
fn tree() -> Child {
    Command::new("sh")
        .args(["-c", "sleep 1000 & sleep 1000 & wait"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("a process tree")
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn stops_an_owned_process_tree_supports_repeated_cleanup_leaves_unrelated_process_alive() {
    let mut owned = tree();
    let mut other = tree();
    let group = owned.id();
    wait_for("the tree is running", || members(group).len() >= 3);
    assert!(members(group).contains(&group));

    stop_owned_group(group).expect("the first stop");
    stop_owned_group(group).expect("a repeated stop");
    assert_eq!(members(group), Vec::<u32>::new());
    assert!(
        members(other.id()).contains(&other.id()),
        "a process of another group is not touched"
    );

    stop_owned_group(other.id()).expect("the other group");
    owned.wait().expect("collect the owned child");
    other.wait().expect("collect the other child");
    // A group number of nothing is no error either, and 0 is not a group.
    stop_owned_group(0).expect("no group");
}

#[test]
fn a_process_that_ignores_sigterm_is_killed() {
    let mut child = Command::new("sh")
        .args(["-c", "trap '' TERM; sleep 1000 & wait"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("a stubborn tree");
    let group = child.id();
    wait_for("the trap is set", || members(group).len() >= 2);
    thread::sleep(Duration::from_millis(100));
    // Short looks, so the SIGTERM round does not take the driver's two seconds.
    stop_group(Path::new(PROC), group, 5, Duration::from_millis(40)).expect("killed");
    assert_eq!(members(group), Vec::<u32>::new());
    child.wait().expect("collect");
}

#[test]
fn a_group_that_never_empties_is_reported_and_its_data_kept() {
    // A fake /proc whose process of the group never goes away.
    let fake = tempfile::tempdir().expect("fake proc");
    let entry = fake.path().join("4242");
    fs::create_dir(&entry).expect("process");
    fs::write(entry.join("stat"), "4242 (a b) c) S 1 4242 4242 0 0\n").expect("stat");
    let own_group = 4242_u32;
    assert_eq!(
        live_group_members(fake.path(), own_group).expect("members"),
        vec![4242]
    );
    // The signals are recorded, not sent: the group is not a real one. The fake process stays,
    // so the look-ups run out after SIGTERM and SIGKILL.
    let sent = std::sync::Mutex::new(Vec::new());
    let error = stop_group_with(
        fake.path(),
        own_group,
        2,
        Duration::from_millis(1),
        &|group, signal| {
            sent.lock().expect("signals").push((group, signal));
            Err(io::Error::from_raw_os_error(libc::ESRCH))
        },
    )
    .expect_err("stuck");
    assert_eq!(
        error,
        "Owned process group 4242 did not stop; preserving temporary data."
    );
    assert_eq!(
        *sent.lock().expect("signals"),
        [(4242, libc::SIGTERM), (4242, libc::SIGKILL)]
    );
    // A signal that fails for another reason than a missing group is an error at once.
    let error = stop_group_with(
        fake.path(),
        own_group,
        2,
        Duration::from_millis(1),
        &|_, _| Err(io::Error::from_raw_os_error(libc::EPERM)),
    )
    .expect_err("refused");
    assert!(error.starts_with("kill 4242: "), "{error}");
}

#[test]
fn the_process_list_skips_zombies_other_groups_and_names_that_are_not_processes() {
    let fake = tempfile::tempdir().expect("fake proc");
    let stat = |pid: &str, text: &str| {
        let entry = fake.path().join(pid);
        fs::create_dir(&entry).expect("process");
        fs::write(entry.join("stat"), text).expect("stat");
    };
    stat("10", "10 (sh) S 1 77 77 0 0\n");
    stat("11", "11 (sleep) Z 10 77 77 0 0\n");
    stat("12", "12 (sleep) S 10 88 88 0 0\n");
    stat("13", "13 (we ird) ) name) R 10 77 77 0 0\n");
    fs::create_dir(fake.path().join("self")).expect("not a pid");
    fs::create_dir(fake.path().join("14")).expect("a process that has no stat any more");
    assert_eq!(
        live_group_members(fake.path(), 77).expect("members"),
        vec![10, 13]
    );
    assert_eq!(
        live_group_members(fake.path(), 88).expect("members"),
        vec![12]
    );
    assert!(is_group_alive(fake.path(), 10, 77).expect("leader alive"));
    // Leader 11 is a zombie, but member 13 is still live in group 77 (fallback scan).
    assert!(is_group_alive(fake.path(), 11, 77).expect("fallback member alive"));
    // Missing leader and no live members in group 99.
    assert!(!is_group_alive(fake.path(), 99, 99).expect("empty group"));
}

fn marker(directory: &Path) -> PathBuf {
    directory.join("started")
}

#[test]
fn a_session_that_is_stopping_starts_nothing() {
    let directory = tempfile::tempdir().expect("directory");
    let children = OwnedChildren::new();
    assert!(!children.is_stopping());
    assert!(children.begin_stopping().is_empty());
    assert!(children.is_stopping());
    let mut command = Command::new("touch");
    command.arg(marker(directory.path()));
    assert!(matches!(
        children.spawn(&mut command),
        Err(SpawnError::Stopping)
    ));
    assert_eq!(
        SpawnError::Stopping.to_string(),
        "The session is stopping or stopped; the command was not run."
    );
    thread::sleep(Duration::from_millis(100));
    assert!(!marker(directory.path()).exists(), "nothing was started");
}

#[test]
fn every_child_that_starts_is_in_the_list_the_cleanup_takes() {
    // Spawning while the cleanup begins: each spawn either failed with Stopping or is in
    // the list that begin_stopping returned, so no child is left behind (the second Xvfb of
    // an interrupted start).
    for _ in 0..20 {
        let children = Arc::new(OwnedChildren::new());
        let barrier = Arc::new(Barrier::new(5));
        let spawners: Vec<_> = (0..4)
            .map(|_| {
                let children = Arc::clone(&children);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    let mut started = Vec::new();
                    for _ in 0..5 {
                        let mut command = Command::new("sleep");
                        command
                            .arg("1000")
                            .stdout(Stdio::null())
                            .stderr(Stdio::null());
                        match children.spawn(&mut command) {
                            Ok(child) => started.push(child.pid),
                            Err(SpawnError::Stopping) => break,
                            Err(SpawnError::Io(error)) => panic!("{error}"),
                        }
                    }
                    started
                })
            })
            .collect();
        barrier.wait();
        let listed: Vec<u32> = children
            .begin_stopping()
            .iter()
            .map(|child| child.pid)
            .collect();
        let started: Vec<u32> = spawners
            .into_iter()
            .flat_map(|spawner| spawner.join().expect("a spawner"))
            .collect();
        // The listing is taken once; whatever started after it must not exist.
        let late: Vec<&u32> = started.iter().filter(|pid| !listed.contains(pid)).collect();
        assert!(
            late.is_empty(),
            "children started after the cleanup took the list: {late:?}"
        );
        for pid in &started {
            stop_group(Path::new("/proc"), *pid, 100, Duration::from_millis(10)).expect("stop");
        }
        for child in children.begin_stopping() {
            child.wait().expect("collect");
        }
    }
}

#[test]
fn a_retired_child_is_stopped_collected_and_forgotten() {
    let children = OwnedChildren::new();
    let mut command = Command::new("sh");
    command
        .args(["-c", "sleep 1000 & sleep 1000 & wait"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = children.spawn(&mut command).expect("a tree");
    wait_for("the tree is running", || members(child.pid).len() >= 3);
    assert!(!child.exited());
    assert_eq!(children.count(), 1);
    // The children come last started first.
    let listed = children.begin_stopping();
    assert_eq!(listed.len(), 1);
    children.retire(&child).expect("retired");
    assert_eq!(children.count(), 0);
    assert!(child.exited());
    assert_eq!(members(child.pid), Vec::<u32>::new());
}
