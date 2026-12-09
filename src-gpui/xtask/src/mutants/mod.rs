//! `cargo xtask mutants`, `mutants:install` and `mutants:sandbox-check`: mutation testing of the
//! core and the client with cargo-mutants, only inside a bubblewrap sandbox under a systemd scope
//! with resource limits (ADR 0073, `docs/development/testing.md` "Mutation testing"). The port of
//! `scripts/mutants.mjs`: the same arguments, order, probe, messages and exit codes.
//!
//! A mutant is deliberately broken code: a path guard that answers "yes", a cleanup that walks
//! the wrong directory. The sandbox is what keeps that code away from real data: the process
//! sees /usr and /etc read-only, the toolchain and the workspace read-only, nothing else of
//! /home, no network, no session bus and no display. It may write only to
//! `src-gpui/target-mutants/`, to a private /tmp in memory and to an empty HOME in memory. There
//! is no option that runs cargo-mutants without it, and there is no `--in-place`.
//!
//!   cargo xtask mutants:sandbox-check   prove the sandbox (every run starts with it)
//!   cargo xtask mutants:install         cargo-mutants into src-gpui/target-mutants/tools
//!   cargo xtask mutants [options]       mutate what changed against main (default)
//!     --all                 every mutant of the selected crates instead of the diff
//!     --base <ref>          the diff's base: merge-base(<ref>, HEAD), default main
//!     --crate core|client   only this crate (repeatable; default both)
//!     --file <glob>         only files matching (repeatable; relative to src-gpui)
//!     --jobs <n>            parallel builds of cargo-mutants (default 4)
//!     --re <regex>          only mutants whose name (as --list shows it) matches (repeatable)
//!     --shard <k/n>         only shard k of n (0-based), to split a long run
//!     --list                list the mutants, run nothing

mod diff;
mod lock;
mod options;
mod probe;
mod sandbox;
mod summary;
mod supervise;

use std::{
    ffi::OsString,
    io::Write,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use sandbox::Mode;

use crate::{cargo_dev, process, USAGE};

pub const CARGO_MUTANTS_VERSION: &str = "27.1.0";
/// The crates that may be mutated, short name and package, in this order. The GPUI adapter is
/// out of scope (ADR 0073).
pub const CRATES: [(&str, &str); 2] = [
    ("core", "media_tagger_core"),
    ("client", "media_tagger_client"),
];

pub struct Limits {
    pub memory_max: &'static str,
    pub tasks_max: u32,
    pub cpu_weight: u32,
    pub io_weight: u32,
    /// The size of the in-memory /tmp and HOME.
    pub tmp_bytes: u64,
    pub min_free_bytes: u64,
    pub max_scratch_bytes: u64,
    pub build_jobs: u32,
}

const GIB: u64 = 1024 * 1024 * 1024;

pub const LIMITS: Limits = Limits {
    memory_max: "16G",
    tasks_max: 4096,
    cpu_weight: 20,
    io_weight: 20,
    tmp_bytes: 4 * GIB,
    min_free_bytes: 50 * GIB,
    max_scratch_bytes: 80 * GIB,
    build_jobs: 8,
};

/// Mount points inside the sandbox.
pub struct Sandbox {
    pub src: &'static str,
    pub out: &'static str,
    pub tools: &'static str,
    pub tmp: &'static str,
    pub home: &'static str,
    pub cargo: &'static str,
    pub rustup: &'static str,
}

pub const SANDBOX: Sandbox = Sandbox {
    src: "/work/src",
    out: "/work/out",
    tools: "/work/out/tools",
    tmp: "/work/out/tmp",
    home: "/work/home",
    cargo: "/work/cargo",
    rustup: "/work/rustup",
};

/// Files outside src-gpui that the crates' code and tests read through relative paths
/// (`include_str!("../../../../../LICENSE")`, `CARGO_MANIFEST_DIR/../../../docs/design`).
/// cargo-mutants copies only the workspace into TMPDIR, so TMPDIR stands for the repository
/// root: these entries are bound there read-only (run mode only). A test below fails when a crate
/// reaches a repository path this list does not cover.
pub const REPO_INPUTS: [&str; 4] = [
    "LICENSE",
    "PRIVACY.md",
    "packaging/flatpak/publisher.json",
    "docs/design",
];

const USAGE_LINE: &str =
    "usage: cargo xtask mutants [options] | mutants:install | mutants:sandbox-check";

/// The paths of a checkout: the root, `src-gpui` and the scratch directory
/// `src-gpui/target-mutants`, as UTF-8 strings (the sandbox arguments are text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub root: String,
    pub workspace: String,
    pub scratch: String,
}

impl Layout {
    /// The layout of the checkout at `root` (an absolute, normalized path).
    pub fn of(root: &str) -> Self {
        let workspace = sandbox::join(root, "src-gpui");
        Self {
            root: root.to_owned(),
            scratch: sandbox::join(&workspace, "target-mutants"),
            workspace,
        }
    }

    fn from_root(root: &Path) -> Result<Self, String> {
        let root = root
            .to_str()
            .ok_or_else(|| format!("the repository path {} is not UTF-8", root.display()))?;
        Ok(Self::of(root))
    }

    fn tools_bin(&self) -> String {
        sandbox::join(&self.scratch, "tools/bin")
    }
}

/// `cargo xtask mutants:sandbox-check`: the probe alone, without the lock.
pub fn sandbox_check_main(root: &Path, args: &[OsString]) -> u8 {
    if !args.is_empty() {
        eprintln!("{USAGE_LINE}");
        return USAGE;
    }
    report(Layout::from_root(root).and_then(|layout| sandbox_check(&layout).map(|()| 0)))
}

/// `cargo xtask mutants:install`: cargo-mutants into `src-gpui/target-mutants/tools`, built in
/// the sandbox with the network.
pub fn install_main(root: &Path, args: &[OsString]) -> u8 {
    if !args.is_empty() {
        eprintln!("{USAGE_LINE}");
        return USAGE;
    }
    report(Layout::from_root(root).and_then(|layout| install(&layout)))
}

/// `cargo xtask mutants [options]`.
pub fn run_main(root: &Path, args: &[OsString]) -> u8 {
    let argv: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    report(Layout::from_root(root).and_then(|layout| run(&layout, &argv)))
}

/// An error is printed as `mutants: <message>` and exits 1.
fn report(result: Result<u8, String>) -> u8 {
    match result {
        Ok(code) => code,
        Err(message) => {
            eprintln!("mutants: {message}");
            1
        }
    }
}

/// Whether `name` is an executable file on `PATH`.
fn on_path(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH");
    cargo_dev::find_on_path(name, path.as_deref(), cargo_dev::executable_file)
}

/// The sandbox tools exist, the scratch directories exist, and the scratch file system has
/// 50 GiB free.
fn preflight(layout: &Layout) -> Result<(), String> {
    let missing: Vec<&str> = ["bwrap", "systemd-run", "systemctl"]
        .into_iter()
        .filter(|name| on_path(name).is_none())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "missing {}: mutants never run without the sandbox",
            missing.join(", ")
        ));
    }
    for dir in [
        layout.scratch.clone(),
        sandbox::join(&layout.scratch, "tools"),
        sandbox::join(&layout.scratch, "tmp"),
    ] {
        std::fs::create_dir_all(&dir).map_err(|error| format!("cannot create {dir}: {error}"))?;
    }
    let free = free_bytes(&layout.scratch)?;
    if free < LIMITS.min_free_bytes {
        return Err(format!(
            "only {} GiB free on the scratch file system (need 50 GiB)",
            gib(free)
        ));
    }
    Ok(())
}

/// The bytes an unprivileged process may still write on the file system of `path`.
fn free_bytes(path: &str) -> Result<u64, String> {
    let c_path = std::ffi::CString::new(path).map_err(|error| error.to_string())?;
    // SAFETY: statvfs fills the zeroed structure from the NUL-terminated path.
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stats) } != 0 {
        return Err(format!(
            "cannot read the free space of {path}: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(stats.f_bavail.saturating_mul(stats.f_frsize))
}

/// The size of the scratch directory (`du -sb`), 0 when it cannot be read.
fn scratch_bytes(scratch: &str) -> u64 {
    Command::new("du")
        .args(["-sb", scratch])
        .output()
        .ok()
        .and_then(|output| {
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            let digits: String = text
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .unwrap_or(0)
}

/// Bytes in GiB with one decimal, ties rounded up (JavaScript's `toFixed(1)`).
fn gib(bytes: u64) -> String {
    let tenths = (u128::from(bytes) * 10 + u128::from(GIB) / 2) / u128::from(GIB);
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// A variable that must be UTF-8 when set: HOME and the toolchain directories name paths the
/// sandbox binds or hides.
fn text_variable(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!("{name} is not UTF-8")),
    }
}

fn host() -> Result<sandbox::Host, String> {
    let mut values = Vec::new();
    for name in ["HOME", "CARGO_HOME", "RUSTUP_HOME"] {
        values.push((name, text_variable(name)?));
    }
    sandbox::host_paths(&|name| {
        values
            .iter()
            .find(|(key, _)| *key == name)
            .and_then(|(_, value)| value.clone())
    })
}

/// The arguments of `systemd-run` for `command` in the sandbox of `mode`, and the scope's unit.
fn sandbox_command(
    layout: &Layout,
    mode: Mode,
    command: &[String],
) -> Result<(String, Vec<String>), String> {
    let host = host()?;
    let toolchain = Path::new(&layout.root).join("rust-toolchain.toml");
    let channel = sandbox::toolchain_channel(
        &std::fs::read_to_string(&toolchain)
            .map_err(|error| format!("cannot read {}: {error}", toolchain.display()))?,
    )?;
    let unit = format!("tagrove-mutants-{}-{}", mode.name(), std::process::id());
    let term = std::env::var_os("TERM").map(|term| term.to_string_lossy().into_owned());
    let mut args = sandbox::scope_args(&unit);
    args.push("bwrap".to_owned());
    args.extend(sandbox::bwrap_args(
        mode,
        layout,
        &host,
        &channel,
        term.as_deref(),
        &sandbox::describe_path,
    ));
    args.extend(command.iter().cloned());
    Ok((unit, args))
}

/// The probe in the check sandbox: its output is printed, and any check that did not report
/// `ok` (or a non-zero exit) fails.
fn sandbox_check(layout: &Layout) -> Result<(), String> {
    preflight(layout)?;
    let home = host()?.home;
    let (_, args) = sandbox_command(
        layout,
        Mode::Check,
        &[
            "/usr/bin/env".to_owned(),
            format!("PROBE_REPO={}", layout.root),
            format!("PROBE_HOME={home}"),
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            probe::PROBE.to_owned(),
        ],
    )?;
    let (output, code) = match process::command(Path::new(&layout.root), "systemd-run")
        .args(&args)
        .output()
    {
        Ok(result) => (
            format!(
                "{}{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            ),
            result.status.code(),
        ),
        Err(_) => (String::new(), None),
    };
    let failures = probe::probe_failures(&output);
    print!("{output}");
    let _ = std::io::stdout().flush();
    if code != Some(0) || !failures.is_empty() {
        let detail = if failures.is_empty() {
            format!(
                "exit {}",
                code.map_or_else(|| "null".to_owned(), |code| code.to_string())
            )
        } else {
            failures.join(", ")
        };
        return Err(format!("the sandbox check failed: {detail}"));
    }
    println!(
        "mutants: the sandbox holds ({} checks)",
        probe::PROBE_CHECKS.len()
    );
    Ok(())
}

/// `command` in the sandbox of `mode` under its scope, with the terminal; stopped on SIGINT or
/// SIGTERM, and with `watch` also on low disk space or a scratch directory over its limit.
fn run_in_sandbox(
    layout: &Layout,
    mode: Mode,
    command: &[String],
    watch: bool,
) -> Result<u8, String> {
    let (unit, args) = sandbox_command(layout, mode, command)?;
    let signals = supervise::Signals::install();
    let mut last_watch = Instant::now();
    let code = supervise::supervise(
        process::command(Path::new(&layout.root), "systemd-run").args(&args),
        || signals.interrupted(),
        || {
            if signals.interrupted() {
                return Some("interrupted");
            }
            if watch && last_watch.elapsed() >= Duration::from_secs(30) {
                last_watch = Instant::now();
                // A file system that cannot be read counts as full: the run stops.
                if free_bytes(&layout.scratch).unwrap_or(0) < LIMITS.min_free_bytes {
                    return Some("less than 50 GiB free on the disk");
                }
                if scratch_bytes(&layout.scratch) > LIMITS.max_scratch_bytes {
                    return Some("target-mutants passed 80 GiB");
                }
            }
            None
        },
        |child| supervise::stop_scope(&unit, child),
    );
    drop(signals);
    Ok(code)
}

fn install(layout: &Layout) -> Result<u8, String> {
    preflight(layout)?;
    let _lock = lock::acquire(Path::new(&layout.scratch))?;
    let code = run_in_sandbox(
        layout,
        Mode::Install,
        &[
            "cargo",
            "install",
            "--locked",
            "cargo-mutants",
            "--version",
            CARGO_MUTANTS_VERSION,
            "--root",
            SANDBOX.tools,
        ]
        .map(str::to_owned),
        false,
    )?;
    if code == 0 {
        println!(
            "mutants: cargo-mutants {CARGO_MUTANTS_VERSION} in {}",
            layout.tools_bin()
        );
    }
    Ok(code)
}

fn run(layout: &Layout, argv: &[String]) -> Result<u8, String> {
    let options = options::parse_run_args(argv)?;
    preflight(layout)?;
    let _lock = lock::acquire(Path::new(&layout.scratch))?;
    sandbox_check(layout)?;
    if !Path::new(&layout.tools_bin())
        .join("cargo-mutants")
        .exists()
    {
        return Err("cargo-mutants is not installed: cargo xtask mutants:install".to_owned());
    }
    process::remove_file_if_present(&Path::new(&layout.scratch).join("run/summary.json"))?;
    let mut diff_file = None;
    let mut base = None;
    if !options.all {
        let diff = diff::write_diff(layout, &options.base, &options.crates)?;
        if diff.empty {
            summary::write_summary(layout, &summary::empty_record(&options, &diff.base))?;
            println!(
                "mutants: no Rust change of {} against {}",
                options.crates.join(", "),
                options.base
            );
            return Ok(0);
        }
        println!(
            "mutants: the diff against {} ({})",
            options.base,
            diff.base.get(..10).unwrap_or(&diff.base)
        );
        diff_file = Some(diff.file);
        base = Some(diff.base);
    }
    let tmp = Path::new(&layout.scratch).join("tmp");
    clear_scratch_tmp(&tmp)?;
    let mut command = cargo_prefix(
        std::env::var_os(cargo_dev::LINKER_VARIABLE).as_deref(),
        on_path("mold"),
    );
    command.extend(options::cargo_mutants_args(&options, diff_file.as_deref()));
    let code = run_in_sandbox(layout, Mode::Run, &command, true)?;
    if !options.list {
        summary::summarize(layout, &options, base.as_deref(), code)?;
    }
    Ok(code)
}

/// mold as in `cargo_dev.rs` (ADR 0065), when the sandbox sees it (only /usr is there):
/// `<mold> -run cargo`, otherwise `cargo`.
/// Empties the sandbox's TMPDIR (`target-mutants/tmp`) for a new run. A test that takes the
/// write permission from its temporary directory and gives it back later leaves the directory
/// behind without it when nextest ends the test in between (`terminate = "immediate"` once
/// another test caught the mutant); the owner's `rwx` is first given back to every directory
/// below, without following symbolic links, so that the removal cannot fail on such a leftover.
fn clear_scratch_tmp(tmp: &Path) -> Result<(), String> {
    restore_owner_access(tmp);
    match std::fs::remove_dir_all(tmp) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot remove {}: {error}", tmp.display())),
    }
    std::fs::create_dir_all(tmp)
        .map_err(|error| format!("cannot create {}: {error}", tmp.display()))
}

/// Adds `u+rwx` to `dir` and every directory below it; never follows a symbolic link and
/// leaves files as they are (removing a file needs only its directory's permission). Errors
/// are left to the removal that follows, which names the path.
fn restore_owner_access(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(metadata) = std::fs::symlink_metadata(dir) else {
        return;
    };
    if !metadata.file_type().is_dir() {
        return;
    }
    let mode = metadata.permissions().mode();
    if mode & 0o700 != 0o700 {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode | 0o700));
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        restore_owner_access(&entry.path());
    }
}

fn cargo_prefix(linker: Option<&std::ffi::OsStr>, mold: Option<std::path::PathBuf>) -> Vec<String> {
    let mold = mold
        .filter(|_| linker != Some(std::ffi::OsStr::new("default")))
        .and_then(|mold| mold.to_str().map(str::to_owned))
        .filter(|mold| mold.starts_with("/usr/"));
    match mold {
        Some(mold) => vec![mold, "-run".to_owned(), "cargo".to_owned()],
        None => vec!["cargo".to_owned()],
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, ffi::OsStr, path::PathBuf};

    use super::*;

    #[test]
    fn the_scratch_tmp_is_cleared_also_with_a_directory_left_without_write_permission() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = tempfile::tempdir().unwrap();
        let tmp = scratch.path().join("tmp");
        let locked = tmp.join(".tmpAbCd12");
        std::fs::create_dir_all(locked.join("inner")).unwrap();
        std::fs::write(locked.join("ui-preferences.json"), "{}").unwrap();
        std::fs::write(locked.join("inner/file"), "x").unwrap();
        std::fs::set_permissions(locked.join("inner"), std::fs::Permissions::from_mode(0o000))
            .unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        // A link out of the tmp directory is removed, never followed.
        let outside = scratch.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o500)).unwrap();
        std::os::unix::fs::symlink(&outside, tmp.join("link")).unwrap();

        clear_scratch_tmp(&tmp).unwrap();

        assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
        let mode = std::fs::metadata(&outside).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o500);
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o700)).unwrap();
        // A missing tmp directory is created.
        std::fs::remove_dir(&tmp).unwrap();
        clear_scratch_tmp(&tmp).unwrap();
        assert!(tmp.is_dir());
    }

    #[test]
    fn the_free_space_is_given_in_gib_with_ties_rounded_up() {
        assert_eq!(gib(0), "0.0");
        assert_eq!(gib(GIB / 4), "0.3", "0.25 rounds up as toFixed does");
        assert_eq!(gib(GIB * 49 + GIB / 2), "49.5");
        assert_eq!(gib(GIB * 12), "12.0");
        assert_eq!(gib(GIB * 49 + GIB * 99 / 100), "50.0");
    }

    #[test]
    fn cargo_runs_through_mold_only_when_the_sandbox_can_see_it() {
        let usr = Some(PathBuf::from("/usr/bin/mold"));
        assert_eq!(
            cargo_prefix(None, usr.clone()),
            ["/usr/bin/mold", "-run", "cargo"]
        );
        assert_eq!(
            cargo_prefix(Some(OsStr::new("mold")), usr.clone()),
            ["/usr/bin/mold", "-run", "cargo"]
        );
        assert_eq!(cargo_prefix(Some(OsStr::new("default")), usr), ["cargo"]);
        assert_eq!(
            cargo_prefix(None, Some(PathBuf::from("/opt/mold"))),
            ["cargo"]
        );
        assert_eq!(cargo_prefix(None, None), ["cargo"]);
    }

    #[test]
    fn the_layout_is_the_root_src_gpui_and_target_mutants() {
        assert_eq!(
            Layout::of("/checkout/repo"),
            Layout {
                root: "/checkout/repo".to_owned(),
                workspace: "/checkout/repo/src-gpui".to_owned(),
                scratch: "/checkout/repo/src-gpui/target-mutants".to_owned(),
            }
        );
        assert_eq!(
            Layout::of("/checkout/repo").tools_bin(),
            "/checkout/repo/src-gpui/target-mutants/tools/bin"
        );
    }

    /// The string literal that starts at `text[at..]` (`"…"` without escapes), if any.
    fn literal_at(text: &str, at: usize) -> Option<&str> {
        let rest = text[at..].strip_prefix('"')?;
        let end = rest.find('"')?;
        (end > 0).then(|| &rest[..end])
    }

    fn word_byte(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || byte == b'_'
    }

    /// The repository paths one Rust file reads: `include_str!`/`include_bytes!` outside the
    /// workspace, and in a file that builds `CARGO_MANIFEST_DIR/../../..` the literals of
    /// `repository_root().join("…")` and `root.join("…")`.
    fn reached_by(file: &Path, text: &str, checkout: &str, reached: &mut BTreeSet<String>) {
        let workspace = format!("{checkout}/src-gpui/");
        let dir = file
            .parent()
            .and_then(Path::to_str)
            .expect("a UTF-8 parent");
        for needle in ["include_str!(", "include_bytes!("] {
            for (at, _) in text.match_indices(needle) {
                let after = &text[at + needle.len()..];
                let skipped = after.len() - after.trim_start().len();
                if let Some(relative) = literal_at(text, at + needle.len() + skipped) {
                    let target = sandbox::join(dir, relative);
                    if !target.starts_with(&workspace) {
                        let relative = target
                            .strip_prefix(&format!("{checkout}/"))
                            .unwrap_or(&target);
                        reached.insert(relative.to_owned());
                    }
                }
            }
        }
        if text.contains(r#"CARGO_MANIFEST_DIR")).join("../../..")"#) {
            for (at, _) in text.match_indices(".join(\"") {
                let before = &text[..at];
                let named = before.ends_with("repository_root()")
                    || (before.ends_with("root")
                        && !before
                            .as_bytes()
                            .get(before.len().wrapping_sub(5))
                            .is_some_and(|byte| word_byte(*byte)));
                let Some(literal) = literal_at(text, at + ".join(".len()) else {
                    continue;
                };
                let closed = text[at + ".join(".len() + literal.len() + 2..].starts_with(')');
                if named && closed {
                    reached.insert(literal.to_owned());
                }
            }
        }
    }

    fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read the directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, files);
            } else if path.extension() == Some(OsStr::new("rs")) {
                files.push(path);
            }
        }
    }

    // cargo-mutants copies only src-gpui; a crate that reads a repository file by a relative
    // path fails its baseline build or tests unless REPO_INPUTS covers the file.
    #[test]
    fn repo_inputs_covers_every_repository_file_the_core_and_the_client_read() {
        let checkout = sandbox::join(env!("CARGO_MANIFEST_DIR"), "../..");
        let mut reached = BTreeSet::new();
        for (_, package) in CRATES {
            let mut files = Vec::new();
            walk(
                &Path::new(&checkout).join("src-gpui/crates").join(package),
                &mut files,
            );
            for file in files {
                let text = std::fs::read_to_string(&file).expect("read a source");
                reached_by(&file, &text, &checkout, &mut reached);
            }
        }
        assert!(
            reached.contains("LICENSE") && reached.contains("PRIVACY.md"),
            "the scan finds them: {reached:?}"
        );
        for file in &reached {
            assert!(
                REPO_INPUTS
                    .iter()
                    .any(|entry| file == entry || file.starts_with(&format!("{entry}/"))),
                "{file} is read by a crate but not in REPO_INPUTS"
            );
        }
    }

    #[test]
    fn the_scan_reads_includes_and_joins_on_the_repository_root() {
        let mut reached = BTreeSet::new();
        let file = Path::new("/c/src-gpui/crates/x/src/a.rs");
        reached_by(
            file,
            r#"include_str!( "../../../../LICENSE"); include_bytes!("b.bin");"#,
            "/c",
            &mut reached,
        );
        assert_eq!(reached, BTreeSet::from(["LICENSE".to_owned()]));
        reached.clear();
        reached_by(
            file,
            r#"fn r() { Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..") }
               repository_root().join("docs/a"); root.join("b/c"); other_root.join("no");
               root.join(x); root.join("d")?;"#,
            "/c",
            &mut reached,
        );
        assert_eq!(
            reached,
            BTreeSet::from(["b/c".to_owned(), "d".to_owned(), "docs/a".to_owned()])
        );
    }
}
