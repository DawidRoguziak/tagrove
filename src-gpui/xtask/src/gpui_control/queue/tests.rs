use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use super::*;

// Port of the queue tests of session-support.test.js. (The test "console polls coalesce while
// the queue is blocked" went with the relic it tested.)

fn deferred() -> (mpsc::Sender<()>, mpsc::Receiver<()>) {
    mpsc::channel()
}

fn log() -> Arc<Mutex<Vec<&'static str>>> {
    Arc::default()
}

fn ran(log: &Arc<Mutex<Vec<&'static str>>>) -> Vec<&'static str> {
    log.lock().expect("log").clone()
}

fn never() -> bool {
    false
}

#[test]
fn stop_runs_outside_the_command_queue_while_a_command_hangs_and_skips_queued_work() {
    let stopping = Arc::new(AtomicBool::new(false));
    let queue = CommandQueue::new({
        let stopping = Arc::clone(&stopping);
        move || stopping.load(Ordering::SeqCst)
    });
    let (release, hang) = deferred();
    let (started_sender, started) = mpsc::channel();
    let ran_log = log();

    let hanging = queue.dispatch(
        "doctor",
        {
            let ran_log = Arc::clone(&ran_log);
            move || {
                ran_log.lock().expect("log").push("doctor");
                started_sender.send(()).expect("started");
                hang.recv().expect("released");
                Ok("late")
            }
        },
        never,
    );
    let queued = queue.dispatch(
        "click",
        {
            let ran_log = Arc::clone(&ran_log);
            move || {
                ran_log.lock().expect("log").push("click");
                Ok("clicked")
            }
        },
        never,
    );
    started
        .recv_timeout(Duration::from_secs(5))
        .expect("the first command started");
    let stopped = queue.dispatch(
        "stop",
        {
            let stopping = Arc::clone(&stopping);
            let ran_log = Arc::clone(&ran_log);
            move || {
                stopping.store(true, Ordering::SeqCst);
                ran_log.lock().expect("log").push("stop");
                Ok("stopped")
            }
        },
        never,
    );
    assert_eq!(
        stopped.wait_timeout(Duration::from_secs(5)),
        Some(Ok("stopped")),
        "stop must not wait behind the hung command"
    );
    assert!(hanging.wait_timeout(Duration::from_millis(50)).is_none());
    release.send(()).expect("release");
    assert_eq!(hanging.wait(), Ok("late"));
    assert_eq!(queued.wait(), Err(SESSION_STOPPING.to_owned()));
    let inspect_log = Arc::clone(&ran_log);
    assert_eq!(
        queue
            .dispatch(
                "inspect",
                move || {
                    inspect_log.lock().expect("log").push("inspect");
                    Ok("inspected")
                },
                never
            )
            .wait(),
        Err(SESSION_STOPPING.to_owned())
    );
    // A repeated stop still runs its job (cleanup itself is idempotent).
    assert_eq!(
        queue.dispatch("stop", || Ok("again"), never).wait(),
        Ok("again")
    );
    assert_eq!(ran(&ran_log), ["doctor", "stop"]);
}

#[test]
fn queued_commands_whose_client_left_are_not_run_and_a_failure_does_not_block_the_queue() {
    let queue = CommandQueue::new(never);
    let (release, hang) = deferred();
    let ran_log = log();
    let gone = Arc::new(AtomicBool::new(false));

    let first = queue.dispatch(
        "wait",
        move || {
            hang.recv().expect("released");
            Err::<&str, _>("wait timed out".to_owned())
        },
        never,
    );
    let abandoned = queue.dispatch(
        "click",
        {
            let ran_log = Arc::clone(&ran_log);
            move || {
                ran_log.lock().expect("log").push("click");
                Ok("clicked")
            }
        },
        {
            let gone = Arc::clone(&gone);
            move || gone.load(Ordering::SeqCst)
        },
    );
    let next = queue.dispatch(
        "inspect",
        {
            let ran_log = Arc::clone(&ran_log);
            move || {
                ran_log.lock().expect("log").push("inspect");
                Ok("inspected")
            }
        },
        never,
    );
    gone.store(true, Ordering::SeqCst);
    release.send(()).expect("release");
    assert_eq!(first.wait(), Err("wait timed out".to_owned()));
    assert_eq!(abandoned.wait(), Err(CLIENT_GONE.to_owned()));
    assert_eq!(next.wait(), Ok("inspected"));
    assert_eq!(ran(&ran_log), ["inspect"]);
}

#[test]
fn commands_run_one_at_a_time_in_the_order_they_came() {
    let queue = CommandQueue::new(never);
    let order = Arc::new(Mutex::new(Vec::new()));
    let pending: Vec<_> = (0..20)
        .map(|index| {
            let order = Arc::clone(&order);
            queue.dispatch(
                "click",
                move || {
                    order.lock().expect("order").push(index);
                    Ok(index)
                },
                never,
            )
        })
        .collect();
    for (index, dispatched) in pending.into_iter().enumerate() {
        assert_eq!(dispatched.wait(), Ok(index));
    }
    assert_eq!(*order.lock().expect("order"), (0..20).collect::<Vec<_>>());
}

#[test]
fn a_command_that_panics_fails_and_does_not_stop_the_queue() {
    let queue = CommandQueue::new(never);
    let panicked = queue.dispatch::<()>("click", || panic!("a bug"), never);
    assert_eq!(panicked.wait(), Err("The command panicked.".to_owned()));
    assert_eq!(queue.dispatch("click", || Ok(1), never).wait(), Ok(1));
}
