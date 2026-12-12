//! Fast, RAM-budgeted workspace unit test runner (`cargo xtask test:unit`).
//!
//! Builds the workspace unit-test binaries (`--lib --bins`) in a single `cargo test --no-run`
//! invocation (through `mold` when installed) and runs the compiled libtest binaries in parallel
//! without per-test process-spawn overhead, bounded by a host-aware RAM budget so concurrent test
//! binaries never overload memory.

use std::{
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use serde::Deserialize;

use crate::{cargo_dev, process, USAGE};

/// Environment variable overriding the default RAM ceiling (in MiB) for `test:unit`.
pub const RAM_BUDGET_ENV: &str = "TAGROVE_TEST_RAM_MB";

const DEFAULT_FALLBACK_RAM_MB: u64 = 2_048;
const MIN_AUTO_RAM_MB: u64 = 512;
const MAX_AUTO_RAM_MB: u64 = 4_096;
/// Extra free host RAM reserve required before starting an *additional* concurrent binary.
const LIVE_RAM_RESERVE_MB: u64 = 256;
/// Poll interval while waiting for host free memory to recover.
const LIVE_RAM_WAIT: Duration = Duration::from_millis(50);

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    help: bool,
    verbose: bool,
    packages: Vec<String>,
    ram_budget_mb: Option<u64>,
    max_jobs: Option<usize>,
    test_threads: Option<usize>,
    passthrough: Vec<OsString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnitBinary {
    package: String,
    target_kind: String,
    executable: PathBuf,
    manifest_dir: PathBuf,
    estimated_ram_mb: u64,
    priority: u8,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TestCounts {
    pub(crate) passed: usize,
    pub(crate) failed: usize,
    pub(crate) ignored: usize,
    pub(crate) filtered_out: usize,
}

struct BinaryOutcome {
    binary: UnitBinary,
    exit_code: u8,
    duration: Duration,
    counts: Option<TestCounts>,
    stdout: String,
    stderr: String,
    spawn_error: Option<String>,
}

pub fn main(root: &Path, args: &[OsString]) -> u8 {
    let options = match parse_args(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}");
            eprint!("{}", help_text());
            return USAGE;
        }
    };
    if options.help {
        print!("{}", help_text());
        return 0;
    }

    let available_mb = read_available_ram_mb(Path::new("/proc/meminfo"));
    let env_budget = match read_env_ram_mb(std::env::var_os(RAM_BUDGET_ENV).as_deref()) {
        Ok(value) => value,
        Err(message) => {
            eprintln!("error: {message}");
            return USAGE;
        }
    };
    let ram_budget_mb = resolve_ram_budget_mb(options.ram_budget_mb, env_budget, available_mb);

    let total_started = Instant::now();
    let build_started = Instant::now();
    let binaries = match build_unit_binaries(root, &options.packages) {
        Ok(binaries) => binaries,
        Err((code, message)) => {
            if !message.is_empty() {
                eprintln!("error: {message}");
            }
            return code;
        }
    };
    let build_elapsed = build_started.elapsed();

    if binaries.is_empty() {
        eprintln!("unit: no unit test binaries matched");
        return 0;
    }

    let cpus = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4);
    let max_jobs = options
        .max_jobs
        .unwrap_or(binaries.len())
        .clamp(1, binaries.len());
    let planned_concurrency = planned_parallelism(&binaries, ram_budget_mb, max_jobs);

    let avail_display = available_mb
        .map(|mb| format!(" (host available {mb} MiB)"))
        .unwrap_or_default();
    eprintln!(
        "unit: built {} {} in {:.2}s; budget {} MiB{}, max parallel {}",
        binaries.len(),
        if binaries.len() == 1 {
            "binary"
        } else {
            "binaries"
        },
        build_elapsed.as_secs_f64(),
        ram_budget_mb,
        avail_display,
        planned_concurrency,
    );

    let gate = Arc::new(RamBudgetGate::new(ram_budget_mb, max_jobs));
    let passthrough = &options.passthrough;
    let explicit_threads = options.test_threads;
    let user_set_threads = has_test_threads_arg(passthrough);
    let verbose = options.verbose;

    let outcomes: Vec<BinaryOutcome> = std::thread::scope(|scope| {
        let handles: Vec<_> = binaries
            .into_iter()
            .map(|binary| {
                let gate = Arc::clone(&gate);
                scope.spawn(move || {
                    let _permit = gate.acquire(binary.estimated_ram_mb, || {
                        read_available_ram_mb(Path::new("/proc/meminfo"))
                    });
                    let threads = if user_set_threads {
                        None
                    } else {
                        Some(explicit_threads.unwrap_or_else(|| {
                            threads_for_binary(
                                &binary.package,
                                cpus,
                                planned_concurrency,
                                ram_budget_mb,
                            )
                        }))
                    };
                    run_unit_binary(binary, threads, verbose, passthrough)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("unit test runner thread panicked"))
            .collect()
    });

    let mut totals = TestCounts::default();
    let mut exit_code = 0u8;
    let mut failed_outcomes = Vec::new();

    for outcome in &outcomes {
        let label = format!(
            "{} ({})",
            outcome.binary.package, outcome.binary.target_kind
        );
        let status = if outcome.exit_code == 0 {
            "ok  "
        } else {
            "FAIL"
        };
        if let Some(counts) = outcome.counts {
            totals.passed += counts.passed;
            totals.failed += counts.failed;
            totals.ignored += counts.ignored;
            totals.filtered_out += counts.filtered_out;
            eprintln!(
                "  {status} {label:<28} {:5.2}s  {} passed, {} failed, {} ignored",
                outcome.duration.as_secs_f64(),
                counts.passed,
                counts.failed,
                counts.ignored,
            );
        } else {
            eprintln!(
                "  {status} {label:<28} {:5.2}s  exit {}",
                outcome.duration.as_secs_f64(),
                outcome.exit_code,
            );
        }
        if outcome.exit_code != 0 {
            if exit_code == 0 {
                exit_code = outcome.exit_code;
            }
            failed_outcomes.push(outcome);
        } else if verbose {
            print_captured_output(&label, outcome);
        }
    }

    for outcome in failed_outcomes {
        let label = format!(
            "{} ({})",
            outcome.binary.package, outcome.binary.target_kind
        );
        print_captured_output(&label, outcome);
    }

    eprintln!(
        "unit summary [{:.2}s total, {:.2}s run]: {} passed, {} failed, {} ignored ({} filtered out)",
        total_started.elapsed().as_secs_f64(),
        total_started.elapsed().saturating_sub(build_elapsed).as_secs_f64(),
        totals.passed,
        totals.failed,
        totals.ignored,
        totals.filtered_out,
    );

    exit_code
}

fn print_captured_output(label: &str, outcome: &BinaryOutcome) {
    eprintln!("\n─── {label} ───");
    if let Some(error) = &outcome.spawn_error {
        eprintln!("error: {error}");
    }
    if !outcome.stdout.is_empty() {
        eprint!("{}", outcome.stdout);
        if !outcome.stdout.ends_with('\n') {
            eprintln!();
        }
    }
    if !outcome.stderr.is_empty() {
        eprint!("{}", outcome.stderr);
        if !outcome.stderr.ends_with('\n') {
            eprintln!();
        }
    }
}

fn help_text() -> &'static str {
    concat!(
        "Usage: cargo xtask test:unit [options] [-- <libtest args…>]\n\n",
        "Runs workspace Rust unit test binaries (--lib --bins) in parallel under a RAM budget.\n\n",
        "Options:\n",
        "  -p, --package <name>     Run only this workspace package (repeatable)\n",
        "      --ram-budget-mb <n>  Max estimated concurrent RAM in MiB (or TAGROVE_TEST_RAM_MB)\n",
        "  -j, --jobs <n>           Max concurrent test binaries\n",
        "      --test-threads <n>   Per-binary libtest worker thread count\n",
        "  -v, --verbose            Print full test output even when passing\n",
        "  -h, --help               Show this message\n",
    )
}

fn parse_args(args: &[OsString]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy();
        match text.as_ref() {
            "--" => {
                options.passthrough.extend(iter.cloned());
                break;
            }
            "-h" | "--help" => options.help = true,
            "-v" | "--verbose" => options.verbose = true,
            "-p" | "--package" => {
                let value = iter
                    .next()
                    .ok_or_else(|| format!("{text} requires a package name"))?;
                let package = value.to_string_lossy().into_owned();
                if package.is_empty() {
                    return Err(format!("{text} requires a non-empty package name"));
                }
                options.packages.push(package);
            }
            "--ram-budget-mb" => {
                let value = iter
                    .next()
                    .ok_or("--ram-budget-mb requires a positive integer in MiB")?;
                options.ram_budget_mb = Some(parse_positive_u64("--ram-budget-mb", value)?);
            }
            "-j" | "--jobs" => {
                let value = iter
                    .next()
                    .ok_or_else(|| format!("{text} requires a positive integer"))?;
                options.max_jobs = Some(parse_positive_usize(&text, value)?);
            }
            "--test-threads" => {
                let value = iter
                    .next()
                    .ok_or("--test-threads requires a positive integer")?;
                options.test_threads = Some(parse_positive_usize("--test-threads", value)?);
            }
            other if other.starts_with("--package=") => {
                let package = other.trim_start_matches("--package=");
                if package.is_empty() {
                    return Err("--package requires a non-empty package name".to_owned());
                }
                options.packages.push(package.to_owned());
            }
            other if other.starts_with("--ram-budget-mb=") => {
                let raw = OsStr::new(other.trim_start_matches("--ram-budget-mb="));
                options.ram_budget_mb = Some(parse_positive_u64("--ram-budget-mb", raw)?);
            }
            other if other.starts_with("--jobs=") => {
                let raw = OsStr::new(other.trim_start_matches("--jobs="));
                options.max_jobs = Some(parse_positive_usize("--jobs", raw)?);
            }
            other if other.starts_with("--test-threads=") => {
                let raw = OsStr::new(other.trim_start_matches("--test-threads="));
                options.test_threads = Some(parse_positive_usize("--test-threads", raw)?);
            }
            _ => options.passthrough.push(arg.clone()),
        }
    }
    Ok(options)
}

pub(crate) fn parse_positive_u64(flag: &str, raw: &OsStr) -> Result<u64, String> {
    let text = raw.to_string_lossy();
    let value: u64 = text
        .parse()
        .map_err(|_| format!("{flag} expects a positive integer, got {text:?}"))?;
    if value == 0 {
        return Err(format!("{flag} must be at least 1"));
    }
    Ok(value)
}

pub(crate) fn parse_positive_usize(flag: &str, raw: &OsStr) -> Result<usize, String> {
    let text = raw.to_string_lossy();
    let value: usize = text
        .parse()
        .map_err(|_| format!("{flag} expects a positive integer, got {text:?}"))?;
    if value == 0 {
        return Err(format!("{flag} must be at least 1"));
    }
    Ok(value)
}

pub(crate) fn read_env_ram_mb(raw: Option<&OsStr>) -> Result<Option<u64>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    parse_positive_u64(RAM_BUDGET_ENV, raw).map(Some)
}

pub(crate) fn read_available_ram_mb(meminfo_path: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(meminfo_path).ok()?;
    parse_meminfo_available_mb(&text)
}

fn parse_meminfo_available_mb(text: &str) -> Option<u64> {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

pub(crate) fn resolve_ram_budget_mb(
    flag_mb: Option<u64>,
    env_mb: Option<u64>,
    available_mb: Option<u64>,
) -> u64 {
    if let Some(mb) = flag_mb.or(env_mb) {
        return mb;
    }
    match available_mb {
        Some(avail) => (avail / 2).clamp(MIN_AUTO_RAM_MB, MAX_AUTO_RAM_MB),
        None => DEFAULT_FALLBACK_RAM_MB,
    }
}

fn build_unit_binaries(root: &Path, packages: &[String]) -> Result<Vec<UnitBinary>, (u8, String)> {
    let mut cargo_args: Vec<OsString> = vec![
        "test".into(),
        "--manifest-path".into(),
        "src-gpui/Cargo.toml".into(),
        "--locked".into(),
        "--no-run".into(),
        "--lib".into(),
        "--bins".into(),
        "--message-format=json-render-diagnostics".into(),
    ];
    if packages.is_empty() {
        cargo_args.push("--workspace".into());
    } else {
        for package in packages {
            cargo_args.push("-p".into());
            cargo_args.push(package.into());
        }
    }

    let path = std::env::var_os("PATH");
    let spec = cargo_dev::cargo_command(
        &cargo_args,
        std::env::var_os(cargo_dev::LINKER_VARIABLE).as_deref(),
        |name| cargo_dev::find_on_path(name, path.as_deref(), cargo_dev::executable_file),
    );
    let mut command = process::command(root, &spec.program);
    command
        .args(&spec.args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());

    let mut child = command.spawn().map_err(|error| {
        (
            process::NOT_STARTED,
            format!("cannot run {}: {error}", spec.program.to_string_lossy()),
        )
    })?;

    let stdout = child.stdout.take().expect("stdout piped");
    let mut binaries = Vec::new();
    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|error| (1, format!("reading cargo output failed: {error}")))?;
        if let Some(binary) = parse_cargo_artifact_line(&line) {
            binaries.push(binary);
        }
    }

    let status = child
        .wait()
        .map_err(|error| (1, format!("waiting for cargo failed: {error}")))?;
    let code = process::exit_code_of(status);
    if code != 0 {
        return Err((code, String::new()));
    }

    // Schedule longest-pole binaries first so critical-path suites start immediately.
    binaries.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.package.cmp(&b.package))
            .then_with(|| a.target_kind.cmp(&b.target_kind))
    });
    Ok(binaries)
}

#[derive(Deserialize)]
struct CargoMessage {
    reason: String,
    #[serde(default)]
    manifest_path: Option<String>,
    #[serde(default)]
    executable: Option<String>,
    #[serde(default)]
    profile: Option<CargoProfile>,
    #[serde(default)]
    target: Option<CargoTarget>,
}

#[derive(Deserialize)]
struct CargoProfile {
    #[serde(default)]
    test: bool,
}

#[derive(Deserialize)]
struct CargoTarget {
    name: String,
    #[serde(default)]
    kind: Vec<String>,
}

fn parse_cargo_artifact_line(line: &str) -> Option<UnitBinary> {
    let message: CargoMessage = serde_json::from_str(line).ok()?;
    if message.reason != "compiler-artifact" {
        return None;
    }
    if !message.profile.as_ref().is_some_and(|profile| profile.test) {
        return None;
    }
    let executable = PathBuf::from(message.executable?);
    let target = message.target?;
    let target_kind = if target
        .kind
        .iter()
        .any(|kind| kind == "lib" || kind == "rlib")
    {
        "lib".to_owned()
    } else if target.kind.iter().any(|kind| kind == "bin") {
        "bin".to_owned()
    } else {
        return None;
    };
    let manifest_dir = message
        .manifest_path
        .as_deref()
        .and_then(|path| Path::new(path).parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let (estimated_ram_mb, priority) = binary_profile(&target.name);
    Some(UnitBinary {
        package: target.name,
        target_kind,
        executable,
        manifest_dir,
        estimated_ram_mb,
        priority,
    })
}

/// Conservative working-set estimate (MiB) and scheduling priority (higher starts first).
fn binary_profile(package: &str) -> (u64, u8) {
    match package {
        "media_tagger_core" => (400, 40),
        "media_tagger_client" => (320, 30),
        "media_tagger_gpui" => (420, 20),
        "xtask" => (350, 10),
        _ => (350, 5),
    }
}

fn planned_parallelism(binaries: &[UnitBinary], ram_budget_mb: u64, max_jobs: usize) -> usize {
    let mut used = 0u64;
    let mut count = 0usize;
    for binary in binaries {
        if count >= max_jobs {
            break;
        }
        if count == 0 || used.saturating_add(binary.estimated_ram_mb) <= ram_budget_mb {
            used = used.saturating_add(binary.estimated_ram_mb);
            count += 1;
        }
    }
    count.max(1)
}

fn threads_for_binary(
    package: &str,
    cpus: usize,
    planned_concurrency: usize,
    ram_budget_mb: u64,
) -> usize {
    let cpus = cpus.max(1);
    if ram_budget_mb < 1_024 {
        return (cpus / 4).clamp(1, 4);
    }
    if planned_concurrency <= 1 {
        return cpus;
    }
    if package == "media_tagger_core" {
        ((cpus * 3) / 4).clamp(2, 12)
    } else {
        (cpus / 2).clamp(2, 8)
    }
}

pub(crate) fn has_test_threads_arg(args: &[OsString]) -> bool {
    args.iter().any(|arg| {
        let text = arg.to_string_lossy();
        text == "--test-threads" || text.starts_with("--test-threads=")
    })
}

fn run_unit_binary(
    binary: UnitBinary,
    test_threads: Option<usize>,
    verbose: bool,
    passthrough: &[OsString],
) -> BinaryOutcome {
    let started = Instant::now();
    let mut command = Command::new(&binary.executable);
    command.current_dir(&binary.manifest_dir);
    for (name, _) in std::env::vars_os() {
        if is_xtask_cargo_var(&name) {
            command.env_remove(&name);
        }
    }
    command.env("CARGO_MANIFEST_DIR", &binary.manifest_dir);
    command.env("CARGO_PKG_NAME", &binary.package);

    if !verbose {
        command.arg("--quiet");
    }
    if let Some(threads) = test_threads {
        command.arg("--test-threads").arg(threads.to_string());
    }
    command.args(passthrough);

    match command.output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let counts = parse_libtest_summary(&stdout);
            BinaryOutcome {
                binary,
                exit_code: process::exit_code_of(output.status),
                duration: started.elapsed(),
                counts,
                stdout,
                stderr,
                spawn_error: None,
            }
        }
        Err(error) => BinaryOutcome {
            binary,
            exit_code: process::NOT_STARTED,
            duration: started.elapsed(),
            counts: None,
            stdout: String::new(),
            stderr: String::new(),
            spawn_error: Some(format!("cannot run unit test binary: {error}")),
        },
    }
}

pub(crate) fn is_xtask_cargo_var(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name.starts_with("CARGO_PKG_")
        || matches!(
            name,
            "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_PRIMARY_PACKAGE"
                | "CARGO_CRATE_NAME"
                | "CARGO_BIN_NAME"
        )
}

pub(crate) fn parse_libtest_summary(output: &str) -> Option<TestCounts> {
    let line = output
        .lines()
        .rev()
        .find(|line| line.starts_with("test result:"))?;
    let mut counts = TestCounts::default();
    let mut seen_any = false;
    for part in line.split(';') {
        let mut tokens = part.split_whitespace();
        while let Some(token) = tokens.next() {
            if let Ok(number) = token.parse::<usize>() {
                match tokens.next() {
                    Some("passed") => {
                        counts.passed = number;
                        seen_any = true;
                    }
                    Some("failed") => {
                        counts.failed = number;
                        seen_any = true;
                    }
                    Some("ignored") => {
                        counts.ignored = number;
                        seen_any = true;
                    }
                    Some("filtered") => {
                        counts.filtered_out = number;
                        seen_any = true;
                    }
                    _ => {}
                }
            }
        }
    }
    seen_any.then_some(counts)
}

struct GateState {
    in_flight_ram_mb: u64,
    in_flight_jobs: usize,
}

pub(crate) struct RamBudgetGate {
    budget_mb: u64,
    max_jobs: usize,
    state: Mutex<GateState>,
    condvar: Condvar,
}

pub(crate) struct RamPermit<'a> {
    gate: &'a RamBudgetGate,
    ram_mb: u64,
}

impl RamBudgetGate {
    pub(crate) fn new(budget_mb: u64, max_jobs: usize) -> Self {
        Self {
            budget_mb,
            max_jobs: max_jobs.max(1),
            state: Mutex::new(GateState {
                in_flight_ram_mb: 0,
                in_flight_jobs: 0,
            }),
            condvar: Condvar::new(),
        }
    }

    pub(crate) fn acquire(
        &self,
        ram_mb: u64,
        live_available_mb: impl Fn() -> Option<u64>,
    ) -> RamPermit<'_> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let can_start_first = guard.in_flight_jobs == 0;
            let fits_budget = guard.in_flight_jobs < self.max_jobs
                && guard.in_flight_ram_mb.saturating_add(ram_mb) <= self.budget_mb;
            if can_start_first {
                guard.in_flight_jobs += 1;
                guard.in_flight_ram_mb = guard.in_flight_ram_mb.saturating_add(ram_mb);
                return RamPermit { gate: self, ram_mb };
            }
            if fits_budget {
                let host_has_room = live_available_mb()
                    .is_none_or(|avail| avail >= ram_mb.saturating_add(LIVE_RAM_RESERVE_MB));
                if host_has_room {
                    guard.in_flight_jobs += 1;
                    guard.in_flight_ram_mb = guard.in_flight_ram_mb.saturating_add(ram_mb);
                    return RamPermit { gate: self, ram_mb };
                }
                let (next, _) = self
                    .condvar
                    .wait_timeout(guard, LIVE_RAM_WAIT)
                    .unwrap_or_else(|e| e.into_inner());
                guard = next;
                continue;
            }
            guard = self.condvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Drop for RamPermit<'_> {
    fn drop(&mut self) {
        let mut guard = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.in_flight_jobs = guard.in_flight_jobs.saturating_sub(1);
        guard.in_flight_ram_mb = guard.in_flight_ram_mb.saturating_sub(self.ram_mb);
        drop(guard);
        self.gate.condvar.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_options_and_forwards_libtest_arguments() {
        let parsed = parse_args(&os(&[
            "-p",
            "media_tagger_core",
            "--package=xtask",
            "--ram-budget-mb",
            "1536",
            "-j",
            "2",
            "--test-threads=4",
            "--verbose",
            "thumbs::",
            "--",
            "--nocapture",
            "--skip",
            "slow",
        ]))
        .expect("valid options");
        assert_eq!(
            parsed,
            Options {
                help: false,
                verbose: true,
                packages: vec!["media_tagger_core".into(), "xtask".into()],
                ram_budget_mb: Some(1536),
                max_jobs: Some(2),
                test_threads: Some(4),
                passthrough: os(&["thumbs::", "--nocapture", "--skip", "slow"]),
            }
        );
    }

    #[test]
    fn rejects_invalid_numeric_or_missing_option_values() {
        for bad in [
            &["--ram-budget-mb", "0"][..],
            &["--ram-budget-mb", "abc"][..],
            &["--ram-budget-mb"][..],
            &["--jobs", "0"][..],
            &["--test-threads", "0"][..],
            &["-p"][..],
            &["--package="][..],
        ] {
            assert!(parse_args(&os(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn resolves_ram_budget_from_flag_env_and_meminfo() {
        assert_eq!(
            parse_meminfo_available_mb(
                "MemTotal:       31457280 kB\nMemFree:         2000000 kB\nMemAvailable:   16384000 kB\n"
            ),
            Some(16_000)
        );
        assert_eq!(parse_meminfo_available_mb("MemTotal: 1000 kB\n"), None);

        // Explicit flag wins over env and host memory.
        assert_eq!(
            resolve_ram_budget_mb(Some(900), Some(1200), Some(16_000)),
            900
        );
        // Env wins over host memory.
        assert_eq!(resolve_ram_budget_mb(None, Some(1200), Some(16_000)), 1200);
        // Auto mode takes 50% of MemAvailable, clamped to [512, 4096].
        assert_eq!(resolve_ram_budget_mb(None, None, Some(16_000)), 4_096);
        assert_eq!(resolve_ram_budget_mb(None, None, Some(3_000)), 1_500);
        assert_eq!(resolve_ram_budget_mb(None, None, Some(600)), 512);
        assert_eq!(
            resolve_ram_budget_mb(None, None, None),
            DEFAULT_FALLBACK_RAM_MB
        );
    }

    #[test]
    fn extracts_only_lib_and_bin_test_artifacts_from_cargo_json() {
        let lib_test = r#"{"reason":"compiler-artifact","manifest_path":"/repo/src-gpui/crates/media_tagger_core/Cargo.toml","executable":"/repo/target/debug/deps/media_tagger_core-abc","profile":{"test":true},"target":{"name":"media_tagger_core","kind":["lib"]}}"#;
        let bin_test = r#"{"reason":"compiler-artifact","manifest_path":"/repo/src-gpui/xtask/Cargo.toml","executable":"/repo/target/debug/deps/xtask-def","profile":{"test":true},"target":{"name":"xtask","kind":["bin"]}}"#;
        let integration_test = r#"{"reason":"compiler-artifact","manifest_path":"/repo/src-gpui/crates/media_tagger_core/Cargo.toml","executable":"/repo/target/debug/deps/core-123","profile":{"test":true},"target":{"name":"core","kind":["test"]}}"#;
        let non_test = r#"{"reason":"compiler-artifact","manifest_path":"/repo/src-gpui/xtask/Cargo.toml","executable":"/repo/target/debug/xtask","profile":{"test":false},"target":{"name":"xtask","kind":["bin"]}}"#;

        let core = parse_cargo_artifact_line(lib_test).expect("lib test binary");
        assert_eq!(core.package, "media_tagger_core");
        assert_eq!(core.target_kind, "lib");
        assert_eq!(
            core.manifest_dir,
            PathBuf::from("/repo/src-gpui/crates/media_tagger_core")
        );

        let xtask = parse_cargo_artifact_line(bin_test).expect("bin test binary");
        assert_eq!(xtask.package, "xtask");
        assert_eq!(xtask.target_kind, "bin");

        assert_eq!(parse_cargo_artifact_line(integration_test), None);
        assert_eq!(parse_cargo_artifact_line(non_test), None);
        assert_eq!(parse_cargo_artifact_line("not json"), None);
    }

    #[test]
    fn parses_libtest_summary_lines() {
        let out = "running 557 tests\n...\ntest result: ok. 555 passed; 0 failed; 2 ignored; 0 measured; 2 filtered out; finished in 1.23s\n";
        assert_eq!(
            parse_libtest_summary(out),
            Some(TestCounts {
                passed: 555,
                failed: 0,
                ignored: 2,
                filtered_out: 2,
            })
        );
        assert_eq!(parse_libtest_summary("no summary here"), None);
    }

    #[test]
    fn ram_gate_enforces_budget_and_never_deadlocks_on_small_budgets() {
        // Budget of 500 MiB allows only one 400 MiB binary at a time.
        let gate = Arc::new(RamBudgetGate::new(500, 4));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));

        std::thread::scope(|scope| {
            for _ in 0..3 {
                let gate = Arc::clone(&gate);
                let active = Arc::clone(&active);
                let max_active = Arc::clone(&max_active);
                scope.spawn(move || {
                    let _permit = gate.acquire(400, || Some(4_096));
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(15));
                    active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(max_active.load(Ordering::SeqCst), 1);

        // Even a budget smaller than a single binary still makes forward progress.
        let tiny_gate = RamBudgetGate::new(100, 2);
        let _permit = tiny_gate.acquire(400, || Some(50));
    }

    #[test]
    fn threads_for_binary_respects_budget_and_concurrency() {
        assert_eq!(threads_for_binary("media_tagger_core", 16, 4, 4096), 12);
        assert_eq!(threads_for_binary("media_tagger_client", 16, 4, 4096), 8);
        assert_eq!(threads_for_binary("media_tagger_core", 16, 1, 4096), 16);
        assert_eq!(threads_for_binary("media_tagger_core", 16, 4, 512), 4);
        assert!(has_test_threads_arg(&os(&["--test-threads=2"])));
        assert!(has_test_threads_arg(&os(&["--test-threads", "2"])));
        assert!(!has_test_threads_arg(&os(&["--nocapture"])));
    }
}
