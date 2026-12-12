//! The real program runner of the driver (Node's `execFile`): a short program with its output
//! read whole, its exit code, and a timeout that ends it. The X tools of a session go through
//! [`super::xtool::XTool`], which hands this runner the environment of the private display; the
//! description of a capture (`magick identify`), `xdotool version` of the doctor and
//! `--identifier` of the binary run with the environment of the driver.
//!
//! These programs are not in a process group of the session: they are short, and the runner
//! itself ends one that outlives its timeout (SIGTERM, as Node does, then SIGKILL) and collects
//! it before it returns, so nothing of them is left behind.

use std::{
    io::Read,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::{
    xtool::{ToolError, ToolOutput, ToolRun},
    Env,
};
use crate::fsx;

/// How long a program that ignores SIGTERM gets before SIGKILL.
const KILL_GRACE: Duration = Duration::from_millis(2_000);

/// Runs `program args…`: with `env` as its whole environment (the driver's own when
/// `None`), from `cwd`, ended after `timeout_ms` (none when `None`). The output of a
/// program that exited 0, or why it did not.
pub fn exec(
    program: &str,
    args: &[String],
    env: Option<&Env>,
    timeout_ms: Option<u64>,
    cwd: Option<&std::path::Path>,
) -> Result<ToolOutput, ToolError> {
    exec_with_kill_grace(program, args, env, timeout_ms, cwd, KILL_GRACE)
}

fn exec_with_kill_grace(
    program: &str,
    args: &[String],
    env: Option<&Env>,
    timeout_ms: Option<u64>,
    cwd: Option<&std::path::Path>,
    kill_grace: Duration,
) -> Result<ToolOutput, ToolError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(env) = env {
        command.env_clear().envs(env);
    }
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = command.spawn().map_err(|error| ToolError {
        message: spawn_message(program, &error),
        exit_code: None,
        stderr: String::new(),
    })?;
    let stdout = reader(child.stdout.take());
    let stderr = reader(child.stderr.take());
    let (status, timed_out) = wait_with_timeout(&mut child, timeout_ms, kill_grace);
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    let line = std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    match status {
        Some(status) if status.success() && !timed_out => Ok(ToolOutput { stdout, stderr }),
        Some(status) => {
            let message = if timed_out {
                format!(
                    "Command failed: {line} (timed out after {} ms)\n{stderr}",
                    timeout_ms.unwrap_or(0)
                )
            } else {
                format!("Command failed: {line}\n{stderr}")
            };
            Err(ToolError {
                message,
                exit_code: if timed_out { None } else { status.code() },
                stderr,
            })
        }
        None => Err(ToolError {
            message: format!("Command failed: {line}: it could not be collected"),
            exit_code: None,
            stderr,
        }),
    }
}

/// The message of a program that could not start, as Node words it (`spawn xdotool ENOENT`).
pub fn spawn_message(program: &str, error: &std::io::Error) -> String {
    match fsx::errno_name(error) {
        Some(name) => format!("spawn {program} {name}"),
        None => format!("spawn {program}: {error}"),
    }
}

/// The code Node puts on the error of a program that did not run (`ENOENT`), or the exit
/// code of one that said no: what `error.code ?? error.message` shows.
pub fn error_code(error: &ToolError) -> String {
    match error.exit_code {
        Some(code) => code.to_string(),
        None => error
            .message
            .strip_prefix("spawn ")
            .and_then(|rest| rest.rsplit_once(' '))
            .map(|(_, code)| code.to_owned())
            .filter(|code| code.starts_with('E'))
            .unwrap_or_else(|| error.message.clone()),
    }
}

fn reader<R: Read + Send + 'static>(pipe: Option<R>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Waits for `child`; past `timeout_ms` it is sent SIGTERM, and SIGKILL when it does not end
/// within [`KILL_GRACE`]. The child is always collected. Returns its status and whether it
/// ran out of time.
fn wait_with_timeout(
    child: &mut Child,
    timeout_ms: Option<u64>,
    kill_grace: Duration,
) -> (Option<ExitStatus>, bool) {
    let Some(timeout_ms) = timeout_ms else {
        return (child.wait().ok(), false);
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (Some(status), false),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            Ok(None) => break,
            Err(_) => return (child.wait().ok(), false),
        }
    }
    // The child is not collected yet, so its pid is still its own.
    // SAFETY: kill with the pid of our own uncollected child and a signal number.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
    let grace = Instant::now() + kill_grace;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (Some(status), true),
            Ok(None) if Instant::now() < grace => thread::sleep(Duration::from_millis(5)),
            _ => break,
        }
    }
    let _ = child.kill();
    (child.wait().ok(), true)
}

/// The executor of [`super::xtool::XTool`]: [`exec`] with the environment and the timeout of
/// the run.
pub fn execute_tool(
    program: &str,
    args: &[String],
    run: &ToolRun,
) -> Result<ToolOutput, ToolError> {
    exec(program, args, Some(&run.env), Some(run.timeout_ms), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn a_program_that_exits_0_gives_its_output() {
        let output = exec(
            "sh",
            &strings(&["-c", "echo out; echo err >&2"]),
            None,
            Some(5_000),
            None,
        )
        .expect("ran");
        assert_eq!(output.stdout, "out\n");
        assert_eq!(output.stderr, "err\n");
    }

    #[test]
    fn a_program_that_says_no_gives_its_code_and_stderr() {
        let error = exec(
            "sh",
            &strings(&["-c", "echo nope >&2; exit 3"]),
            None,
            Some(5_000),
            None,
        )
        .expect_err("exit 3");
        assert_eq!(error.exit_code, Some(3));
        assert_eq!(error.stderr, "nope\n");
        assert!(
            error.message.starts_with("Command failed: sh -c"),
            "{}",
            error.message
        );
        assert_eq!(error_code(&error), "3");
    }

    #[test]
    fn a_program_that_cannot_start_is_named_as_node_names_it() {
        let error = exec("/no/such/program", &[], None, Some(1_000), None).expect_err("missing");
        assert_eq!(error.message, "spawn /no/such/program ENOENT");
        assert_eq!(error.exit_code, None);
        assert_eq!(error_code(&error), "ENOENT");
    }

    #[test]
    fn a_program_past_its_timeout_is_ended_and_collected() {
        assert_eq!(KILL_GRACE, Duration::from_millis(2_000));
        let started = Instant::now();
        // The shell ignores SIGTERM, so the runner has to follow with SIGKILL.
        let error = exec_with_kill_grace(
            "sh",
            &strings(&["-c", "trap '' TERM; while :; do sleep 0.02; done"]),
            None,
            Some(100),
            None,
            Duration::from_millis(100),
        )
        .expect_err("timed out");
        assert_eq!(error.exit_code, None);
        assert!(
            error.message.contains("timed out after 100 ms"),
            "{}",
            error.message
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_environment_is_the_one_given_and_nothing_else() {
        let mut env = Env::new();
        env.insert("PATH".into(), "/usr/bin:/bin".into());
        env.insert("ONLY".into(), "this".into());
        let output = exec(
            "sh",
            &strings(&["-c", "env | sort"]),
            Some(&env),
            Some(5_000),
            None,
        )
        .expect("ran");
        let lines: Vec<&str> = output
            .stdout
            .lines()
            .filter(|line| {
                !line.starts_with("PWD=") && !line.starts_with("SHLVL=") && !line.starts_with("_=")
            })
            .collect();
        assert_eq!(lines, ["ONLY=this", "PATH=/usr/bin:/bin"]);
    }
}
