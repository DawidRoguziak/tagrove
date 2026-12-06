//! The guard of every capture of the screen (port of `e2e/display.js`). A native screenshot
//! (`import -window root`) reads the whole X screen, so on a developer desktop it would capture
//! unrelated windows into `artifacts/`. Every capture goes through [`capture_display`], which
//! refuses unless the display is the run's own private Xvfb:
//! - `DISPLAY` is a local `:N`, equal to `MEDIATAGGER_NATIVE_DISPLAY`, and not `:0` or `:1`;
//! - `XAUTHORITY` is an absolute path;
//! - a live Xvfb owned by this user serves that display with exactly that authority file,
//!   either as `-auth` (older xvfb-run) or as `XAUTHORITY` in its environment (newer xvfb-run).
//!
//! The checks run before any process touches the display and fail; they never skip.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

use crate::fsx;

/// The three variables the guard reads (`undefined` in the JavaScript: `None` here).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisplayEnv {
    pub display: Option<String>,
    pub native_display: Option<String>,
    pub xauthority: Option<String>,
}

impl DisplayEnv {
    pub fn from_process() -> Self {
        let get = |name: &str| std::env::var(name).ok();
        Self {
            display: get("DISPLAY"),
            native_display: get("MEDIATAGGER_NATIVE_DISPLAY"),
            xauthority: get("XAUTHORITY"),
        }
    }
}

/// The number of a `:N` display name (`^:\d+$` with ASCII digits).
fn display_number(display: &str) -> Option<f64> {
    let digits = display.strip_prefix(':')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Refuses unless `env` names the private display of this run, as seen from `proc_root` (the
/// real one is `/proc`) by the user `uid` (`None`: any user).
pub fn assert_private_display(
    env: &DisplayEnv,
    proc_root: &Path,
    uid: Option<u32>,
) -> Result<(), String> {
    let display = env.display.as_deref();
    let Some(number) = display.and_then(display_number) else {
        let shown = display.map_or_else(|| "undefined".to_owned(), fsx::json_string);
        return Err(format!(
            "Refusing native capture: DISPLAY {shown} is not a local :N display."
        ));
    };
    let display = display.unwrap_or_default();
    if env.native_display.as_deref() != Some(display) {
        return Err(
            "Refusing native capture: DISPLAY is not MEDIATAGGER_NATIVE_DISPLAY (the run's private display)."
                .to_owned(),
        );
    }
    if number <= 1.0 {
        return Err(format!(
            "Refusing native capture: {display} may be a real desktop."
        ));
    }
    let authority = match env.xauthority.as_deref() {
        Some(authority) if Path::new(authority).is_absolute() => authority,
        _ => return Err(
            "Refusing native capture: XAUTHORITY must name the private display's authority file."
                .to_owned(),
        ),
    };
    if !owned_xvfb_serves(display, authority, proc_root, uid) {
        return Err(format!(
            "Refusing native capture: no Xvfb owned by this user serves {display} with authority {authority}."
        ));
    }
    Ok(())
}

/// [`assert_private_display`] on the environment of this process, the real `/proc` and this
/// user.
pub fn assert_private_display_of_process() -> Result<(), String> {
    // SAFETY: getuid has no failure mode and touches no memory.
    let uid = unsafe { libc::getuid() };
    assert_private_display(&DisplayEnv::from_process(), Path::new("/proc"), Some(uid))
}

fn split_nul(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|byte| *byte == 0)
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect()
}

fn owned_xvfb_serves(display: &str, authority: &str, proc_root: &Path, uid: Option<u32>) -> bool {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        if process_serves(&proc_root.join(&name), display, authority, uid) == Some(true) {
            return true;
        }
    }
    false
}

/// Whether the process in `directory` is an Xvfb of the user serving `display` with
/// `authority`. `None`: the process exited while it was read (keep looking).
fn process_serves(
    directory: &Path,
    display: &str,
    authority: &str,
    uid: Option<u32>,
) -> Option<bool> {
    if uid.is_some_and(|uid| fs::metadata(directory).map_or(true, |metadata| metadata.uid() != uid))
    {
        return Some(false);
    }
    let argv = split_nul(&fs::read(directory.join("cmdline")).ok()?);
    let program = argv.first().map_or("", String::as_str);
    let basename = Path::new(program)
        .file_name()
        .map_or(String::new(), |name| name.to_string_lossy().into_owned());
    if basename != "Xvfb" || argv.get(1).map(String::as_str) != Some(display) {
        return Some(false);
    }
    if let Some(auth) = argv.iter().position(|arg| arg == "-auth") {
        if auth > 0 && argv.get(auth + 1).map(String::as_str) == Some(authority) {
            return Some(true);
        }
    }
    // Newer xvfb-run starts Xvfb with XAUTHORITY in its environment instead of `-auth`.
    let environ = split_nul(&fs::read(directory.join("environ")).ok()?);
    Some(
        environ
            .iter()
            .any(|variable| *variable == format!("XAUTHORITY={authority}")),
    )
}

/// Captures the private display's root window (optionally cropped, `WxH+X+Y`) into `file` with
/// ImageMagick's `import`, after [`assert_private_display_of_process`].
pub fn capture_display(file: &Path, crop: Option<&str>) -> Result<(), String> {
    assert_private_display_of_process()?;
    let display = std::env::var("DISPLAY").unwrap_or_default();
    let mut command = Command::new("import");
    command.args(["-display", &display, "-window", "root"]);
    if let Some(crop) = crop {
        command.args(["-crop", crop]);
    }
    command.arg(PathBuf::from(file));
    let output = command
        .output()
        .map_err(|error| format!("cannot run import: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Command failed: import\n{}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake `/proc`: `(pid, argv, environ)` for each process.
    fn fake_proc(processes: &[(&str, &[&str], &[&str])]) -> tempfile::TempDir {
        let root = tempfile::tempdir().expect("temporary directory");
        for (pid, argv, environ) in processes {
            let directory = root.path().join(pid);
            fs::create_dir(&directory).expect("create the process");
            fs::write(directory.join("cmdline"), format!("{}\0", argv.join("\0")))
                .expect("cmdline");
            fs::write(
                directory.join("environ"),
                format!("{}\0", environ.join("\0")),
            )
            .expect("environ");
        }
        root
    }

    fn env(display: Option<&str>, native: Option<&str>, authority: Option<&str>) -> DisplayEnv {
        DisplayEnv {
            display: display.map(str::to_owned),
            native_display: native.map(str::to_owned),
            xauthority: authority.map(str::to_owned),
        }
    }

    #[test]
    fn the_capture_guard_accepts_only_the_runs_own_private_xvfb() {
        let auth = "/tmp/xvfb-run.abc/Xauthority";
        let env_auth = format!("XAUTHORITY={auth}.env");
        let own_auth = format!("XAUTHORITY={auth}");
        let proc_root = fake_proc(&[
            (
                "10",
                &[
                    "/usr/bin/Xvfb",
                    ":99",
                    "-screen",
                    "0",
                    "1440x900x24",
                    "-nolisten",
                    "tcp",
                    "-auth",
                    auth,
                ],
                &[],
            ),
            ("11", &["Xvfb", ":0", "-auth", auth], &[]),
            ("12", &["/usr/bin/Xorg", ":1", "-auth", auth], &[]),
            ("13", &["Xvfb", ":0"], &[own_auth.as_str()]),
            // Newer xvfb-run passes the authority file through Xvfb's environment.
            (
                "14",
                &["Xvfb", ":77", "-screen", "0", "1440x900x24"],
                &["DISPLAY=:0", env_auth.as_str()],
            ),
        ]);
        let root = proc_root.path();
        let ok = env(Some(":99"), Some(":99"), Some(auth));
        assert_eq!(assert_private_display(&ok, root, None), Ok(()));
        let via_environ = env(Some(":77"), Some(":77"), Some(&format!("{auth}.env")));
        assert_eq!(assert_private_display(&via_environ, root, None), Ok(()));

        let refusals = [
            env(None, Some(":99"), Some(auth)),
            env(Some("remote:99"), Some("remote:99"), Some(auth)),
            env(Some(":99.0"), Some(":99.0"), Some(auth)),
            env(Some(":99"), None, Some(auth)),
            env(Some(":98"), Some(":99"), Some(auth)),
            env(Some(":0"), Some(":0"), Some(auth)),
            env(Some(":1"), Some(":1"), Some(auth)),
            env(Some(":99"), Some(":99"), None),
            env(Some(":99"), Some(":99"), Some("Xauthority")),
            env(Some(":99"), Some(":99"), Some("/tmp/other/Xauthority")),
            env(Some(":42"), Some(":42"), Some(auth)),
            env(Some(":77"), Some(":77"), Some(auth)),
            env(Some(":99"), Some(":99"), Some(&format!("{auth}.env"))),
        ];
        for refused in &refusals {
            let error =
                assert_private_display(refused, root, None).expect_err(&format!("{refused:?}"));
            assert!(
                error.starts_with("Refusing native capture"),
                "{refused:?}: {error}"
            );
        }
        let error = assert_private_display(&ok, &root.join("missing"), None).expect_err("no /proc");
        assert!(error.contains("no Xvfb"), "{error}");
    }

    #[test]
    fn the_refusals_say_what_is_wrong() {
        let auth = "/a/Xauthority";
        let root = Path::new("/nonexistent");
        let message =
            |env: DisplayEnv| assert_private_display(&env, root, None).expect_err("refused");
        assert_eq!(
            message(env(None, None, None)),
            "Refusing native capture: DISPLAY undefined is not a local :N display."
        );
        assert_eq!(
            message(env(Some("x:1"), None, None)),
            "Refusing native capture: DISPLAY \"x:1\" is not a local :N display."
        );
        assert_eq!(
            message(env(Some(":9"), Some(":8"), Some(auth))),
            "Refusing native capture: DISPLAY is not MEDIATAGGER_NATIVE_DISPLAY (the run's private display)."
        );
        assert_eq!(
            message(env(Some(":1"), Some(":1"), Some(auth))),
            "Refusing native capture: :1 may be a real desktop."
        );
        assert_eq!(
            message(env(Some(":9"), Some(":9"), Some("rel"))),
            "Refusing native capture: XAUTHORITY must name the private display's authority file."
        );
        assert_eq!(
            message(env(Some(":9"), Some(":9"), Some(auth))),
            "Refusing native capture: no Xvfb owned by this user serves :9 with authority /a/Xauthority."
        );
    }

    #[test]
    fn the_capture_guard_ignores_an_xvfb_owned_by_another_user() {
        let auth = "/tmp/xvfb-run.abc/Xauthority";
        let proc_root = fake_proc(&[("10", &["Xvfb", ":99", "-auth", auth], &[])]);
        let env = env(Some(":99"), Some(":99"), Some(auth));
        let uid = fs::metadata(proc_root.path().join("10"))
            .expect("metadata")
            .uid();
        assert_eq!(
            assert_private_display(&env, proc_root.path(), Some(uid)),
            Ok(())
        );
        let error = assert_private_display(&env, proc_root.path(), Some(uid + 1))
            .expect_err("another user");
        assert!(error.contains("no Xvfb"), "{error}");
    }
}
