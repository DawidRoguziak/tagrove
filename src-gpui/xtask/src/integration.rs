//! Fast, RAM-budgeted workspace integration test runner (`cargo xtask test:integration`).
//!
//! Builds the workspace integration test binaries (`--tests`, excluding `--lib` and `--bins`) in
//! one `cargo test --no-run` invocation (through `mold` when installed) and executes them
//! concurrently under a host-aware RAM budget without per-test process-spawn overhead.
//!
//! Process and concurrency isolation are preserved where required:
//! - `media_tagger_gpui::large_picture_memory` always runs in its own process with
//!   `--test-threads=1` so its counting `#[global_allocator]` stays exact.
//! - Headless renderer tests (`llvmpipe` / wgpu) in `views`, `gallery`, `lightbox`, and
//!   `process` are split into dedicated `--test-threads=1` jobs capped by a separate renderer
//!   concurrency limit (default 2, matching `src-gpui/.config/nextest.toml`) so software
//!   rasterization never oversubscribes CPU cores or spikes process RSS.
//! - Subprocess-spawning suites (`process`, `xtask`) run with bounded per-binary thread counts.

use std::{
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

use serde::Deserialize;

use crate::{
    cargo_dev, process,
    unit::{
        has_test_threads_arg, is_xtask_cargo_var, parse_libtest_summary, parse_positive_u64,
        parse_positive_usize, read_available_ram_mb, read_env_ram_mb, resolve_ram_budget_mb,
        RamBudgetGate, TestCounts, RAM_BUDGET_ENV,
    },
    USAGE,
};

const DEFAULT_RENDERER_JOBS: usize = 2;
/// Default ceiling on concurrent integration test processes so peak RSS stays bounded even on
/// high-core hosts with large available RAM (can be overridden via `-j` / `--jobs`).
const MAX_DEFAULT_JOBS: usize = 6;
/// Default Mesa llvmpipe thread cap per headless renderer job when `LP_NUM_THREADS` is unset,
/// preventing software rasterizers from spawning `nproc` threads per renderer process.
const DEFAULT_LLVMPIPE_THREADS: usize = 4;

const VIEWS_SETTINGS_RENDER_FILTERS: &[&str] = &["settings_render::"];
const VIEWS_UI_RENDER_FILTERS: &[&str] = &[
    "kit::",
    "tutorial_render::",
    "color_picker::the_parts_are_drawn_with_their_gradients_and_the_checkerboard",
    "shell_window::the_empty_shell_renders_through_the_headless_renderer",
    "search_window::the_suggestion_list_renders_below_the_field",
    "search_window::the_tools_divider_is_drawn",
    "text_input::the_field_draws_its_states_with_the_theme_tokens",
];
const GALLERY_RENDER_FILTERS: &[&str] = &["gallery_position_render::"];
const LIGHTBOX_RENDER_FILTERS: &[&str] = &["lightbox_render::"];
const PROCESS_RENDER_FILTERS: &[&str] = &["fonts::"];

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    help: bool,
    verbose: bool,
    packages: Vec<String>,
    tests: Vec<String>,
    ram_budget_mb: Option<u64>,
    max_jobs: Option<usize>,
    renderer_jobs: Option<usize>,
    test_threads: Option<usize>,
    passthrough: Vec<OsString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IntegrationBinary {
    package: String,
    name: String,
    executable: PathBuf,
    manifest_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobKind {
    /// Regular integration tests running in-process with bounded libtest threads.
    Normal,
    /// Headless wgpu/llvmpipe renderer or font re-exec tests: isolated `--test-threads=1`,
    /// capped by `SlotGate` (default 2) so llvmpipe never oversubscribes cores or RAM.
    Renderer,
    /// Counting global allocator suite (`large_picture_memory`): isolated `--test-threads=1`.
    IsolatedMemory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TestJob {
    label: String,
    binary: IntegrationBinary,
    kind: JobKind,
    /// Extra libtest args prepended before user passthrough (used for renderer/non-renderer splits).
    slice_args: Vec<String>,
    /// Whether this job represents an internal slice of a split binary (so libtest's
    /// `filtered_out` reflects the sibling slice rather than user filtering).
    internal_slice: bool,
    estimated_ram_mb: u64,
    priority: u8,
}

struct JobOutcome {
    job: TestJob,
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
    let binaries = match build_integration_binaries(root, &options.packages, &options.tests) {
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
        eprintln!("integration: no integration test binaries matched");
        return if options.tests.is_empty() { 0 } else { USAGE };
    }

    let split_renderer = !has_selection_filter(&options.passthrough);
    let jobs = plan_jobs(binaries, split_renderer);

    let cpus = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4);
    let default_max_jobs = default_max_jobs(cpus, jobs.len());
    let max_jobs = options
        .max_jobs
        .unwrap_or(default_max_jobs)
        .clamp(1, jobs.len());
    let renderer_jobs = options
        .renderer_jobs
        .unwrap_or(DEFAULT_RENDERER_JOBS)
        .max(1);
    let planned_concurrency = planned_parallelism(&jobs, ram_budget_mb, max_jobs);
    let llvmpipe_threads = cpus.clamp(1, DEFAULT_LLVMPIPE_THREADS);

    let avail_display = available_mb
        .map(|mb| format!(" (host available {mb} MiB)"))
        .unwrap_or_default();
    eprintln!(
        "integration: built in {:.2}s; {} {}, budget {} MiB{}, max parallel {}, max renderer {}",
        build_elapsed.as_secs_f64(),
        jobs.len(),
        if jobs.len() == 1 { "job" } else { "jobs" },
        ram_budget_mb,
        avail_display,
        planned_concurrency,
        renderer_jobs,
    );

    // Fixed gate acquisition order: `renderer_gate` -> `ram_gate` (never reversed),
    // preventing deadlock by construction.
    let renderer_gate = Arc::new(SlotGate::new(renderer_jobs));
    let ram_gate = Arc::new(RamBudgetGate::new(ram_budget_mb, max_jobs));
    let passthrough = &options.passthrough;
    let explicit_threads = options.test_threads;
    let user_set_threads = has_test_threads_arg(passthrough);
    let verbose = options.verbose;

    let outcomes: Vec<JobOutcome> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .into_iter()
            .map(|job| {
                let renderer_gate = Arc::clone(&renderer_gate);
                let ram_gate = Arc::clone(&ram_gate);
                scope.spawn(move || {
                    let _renderer_permit =
                        (job.kind == JobKind::Renderer).then(|| renderer_gate.acquire());
                    let _ram_permit = ram_gate.acquire(job.estimated_ram_mb, || {
                        read_available_ram_mb(Path::new("/proc/meminfo"))
                    });
                    let threads = if user_set_threads {
                        None
                    } else {
                        Some(threads_for_job(
                            &job,
                            explicit_threads,
                            cpus,
                            planned_concurrency,
                            ram_budget_mb,
                        ))
                    };
                    run_job(job, threads, llvmpipe_threads, verbose, passthrough)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .expect("integration test runner thread panicked")
            })
            .collect()
    });

    let mut totals = TestCounts::default();
    let mut exit_code = 0u8;
    let mut failed_outcomes = Vec::new();

    for outcome in &outcomes {
        let status = if outcome.exit_code == 0 {
            "ok  "
        } else {
            "FAIL"
        };
        if let Some(counts) = outcome.counts {
            totals.passed += counts.passed;
            totals.failed += counts.failed;
            totals.ignored += counts.ignored;
            if !outcome.job.internal_slice {
                totals.filtered_out += counts.filtered_out;
            }
            eprintln!(
                "  {status} {:<44} {:5.2}s  {} passed, {} failed, {} ignored",
                outcome.job.label,
                outcome.duration.as_secs_f64(),
                counts.passed,
                counts.failed,
                counts.ignored,
            );
        } else {
            eprintln!(
                "  {status} {:<44} {:5.2}s  exit {}",
                outcome.job.label,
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
            print_captured_output(&outcome.job.label, outcome);
        }
    }

    for outcome in failed_outcomes {
        print_captured_output(&outcome.job.label, outcome);
    }

    eprintln!(
        "integration summary [{:.2}s total, {:.2}s run]: {} passed, {} failed, {} ignored ({} filtered out)",
        total_started.elapsed().as_secs_f64(),
        total_started
            .elapsed()
            .saturating_sub(build_elapsed)
            .as_secs_f64(),
        totals.passed,
        totals.failed,
        totals.ignored,
        totals.filtered_out,
    );

    exit_code
}

fn print_captured_output(label: &str, outcome: &JobOutcome) {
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
        "Usage: cargo xtask test:integration [options] [-- <libtest args…>]\n\n",
        "Runs workspace Rust integration test binaries (--tests) in parallel under a RAM budget,\n",
        "preserving process isolation for large_picture_memory and headless renderer suites.\n\n",
        "Options:\n",
        "  -p, --package <name>        Run only this workspace package (repeatable)\n",
        "  -t, --test <name>           Run only this integration test binary (repeatable)\n",
        "      --ram-budget-mb <n>     Max estimated concurrent RAM in MiB (or TAGROVE_TEST_RAM_MB)\n",
        "  -j, --jobs <n>              Max concurrent test jobs\n",
        "      --renderer-jobs <n>     Max concurrent headless renderer jobs (default 2)\n",
        "      --test-threads <n>      Per-job libtest worker thread count (isolated jobs stay 1)\n",
        "  -v, --verbose               Print full test output even when passing\n",
        "  -h, --help                  Show this message\n",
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
            "-t" | "--test" => {
                let value = iter
                    .next()
                    .ok_or_else(|| format!("{text} requires a test binary name"))?;
                let name = value.to_string_lossy().into_owned();
                if name.is_empty() {
                    return Err(format!("{text} requires a non-empty test binary name"));
                }
                options.tests.push(name);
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
            "--renderer-jobs" => {
                let value = iter
                    .next()
                    .ok_or("--renderer-jobs requires a positive integer")?;
                options.renderer_jobs = Some(parse_positive_usize("--renderer-jobs", value)?);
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
            other if other.starts_with("--test=") => {
                let name = other.trim_start_matches("--test=");
                if name.is_empty() {
                    return Err("--test requires a non-empty test binary name".to_owned());
                }
                options.tests.push(name.to_owned());
            }
            other if other.starts_with("--ram-budget-mb=") => {
                let raw = OsStr::new(other.trim_start_matches("--ram-budget-mb="));
                options.ram_budget_mb = Some(parse_positive_u64("--ram-budget-mb", raw)?);
            }
            other if other.starts_with("--jobs=") => {
                let raw = OsStr::new(other.trim_start_matches("--jobs="));
                options.max_jobs = Some(parse_positive_usize("--jobs", raw)?);
            }
            other if other.starts_with("--renderer-jobs=") => {
                let raw = OsStr::new(other.trim_start_matches("--renderer-jobs="));
                options.renderer_jobs = Some(parse_positive_usize("--renderer-jobs", raw)?);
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

/// Returns true when user passthrough arguments select or filter tests, so internal
/// renderer/non-renderer splitting should be skipped in favor of running the user's filter
/// directly.
fn has_selection_filter(passthrough: &[OsString]) -> bool {
    let mut skip_value = false;
    for arg in passthrough {
        if skip_value {
            skip_value = false;
            continue;
        }
        let text = arg.to_string_lossy();
        match text.as_ref() {
            "--skip" | "--exact" | "--ignored" | "--include-ignored" | "--list" => return true,
            other if other.starts_with("--skip=") => return true,
            // libtest flags that take a separate value argument (not a positional test filter).
            "--test-threads" | "--color" | "--format" | "--logfile" | "--report-time" => {
                skip_value = true;
            }
            other if other.starts_with('-') => {}
            _ => return true,
        }
    }
    false
}

fn build_integration_binaries(
    root: &Path,
    packages: &[String],
    tests: &[String],
) -> Result<Vec<IntegrationBinary>, (u8, String)> {
    let mut cargo_args: Vec<OsString> = vec![
        "test".into(),
        "--manifest-path".into(),
        "src-gpui/Cargo.toml".into(),
        "--locked".into(),
        "--no-run".into(),
        "--tests".into(),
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
            if tests.is_empty() || tests.iter().any(|name| name == &binary.name) {
                binaries.push(binary);
            }
        }
    }

    let status = child
        .wait()
        .map_err(|error| (1, format!("waiting for cargo failed: {error}")))?;
    let code = process::exit_code_of(status);
    if code != 0 {
        return Err((code, String::new()));
    }

    Ok(binaries)
}

#[derive(Deserialize)]
struct CargoMessage {
    reason: String,
    #[serde(default)]
    package_id: Option<String>,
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

fn parse_cargo_artifact_line(line: &str) -> Option<IntegrationBinary> {
    let message: CargoMessage = serde_json::from_str(line).ok()?;
    if message.reason != "compiler-artifact" {
        return None;
    }
    if !message.profile.as_ref().is_some_and(|profile| profile.test) {
        return None;
    }
    let executable = PathBuf::from(message.executable?);
    let target = message.target?;
    if !target.kind.iter().any(|kind| kind == "test") {
        return None;
    }
    let manifest_dir = message
        .manifest_path
        .as_deref()
        .and_then(|path| Path::new(path).parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let package = package_name_from_artifact(message.package_id.as_deref(), &manifest_dir)
        .unwrap_or_else(|| target.name.clone());

    Some(IntegrationBinary {
        package,
        name: target.name,
        executable,
        manifest_dir,
    })
}

fn package_name_from_artifact(package_id: Option<&str>, manifest_dir: &Path) -> Option<String> {
    if let Some(id) = package_id {
        // Cargo >= 1.77 pkgid spec: `path+file:///.../media_tagger_gpui#0.1.1`
        // or `path+file:///.../media_tagger_gpui#name@0.1.1`.
        if let Some((prefix, fragment)) = id.split_once('#') {
            if let Some((name, _version)) = fragment.split_once('@') {
                if !name.is_empty() {
                    return Some(name.to_owned());
                }
            }
            if let Some(dir_name) = prefix.rsplit('/').next() {
                if !dir_name.is_empty() {
                    return Some(dir_name.to_owned());
                }
            }
        }
        // Legacy format: `media_tagger_gpui 0.1.1 (path+file://...)`
        if let Some(first) = id.split_whitespace().next() {
            if !first.is_empty() && !first.contains("://") {
                return Some(first.to_owned());
            }
        }
    }
    manifest_dir
        .file_name()
        .and_then(OsStr::to_str)
        .map(str::to_owned)
}

fn skip_args(patterns: &[&str]) -> Vec<String> {
    let mut args = Vec::with_capacity(patterns.len() * 2);
    for pattern in patterns {
        args.push("--skip".to_owned());
        args.push((*pattern).to_owned());
    }
    args
}

fn plan_jobs(binaries: Vec<IntegrationBinary>, split_renderer: bool) -> Vec<TestJob> {
    let mut jobs = Vec::new();
    for binary in binaries {
        let base_label = format!("{}::{}", binary.package, binary.name);
        if binary.package == "media_tagger_gpui" && binary.name == "large_picture_memory" {
            jobs.push(TestJob {
                label: base_label,
                binary,
                kind: JobKind::IsolatedMemory,
                slice_args: Vec::new(),
                internal_slice: false,
                estimated_ram_mb: 512,
                priority: 35,
            });
            continue;
        }

        if split_renderer && binary.package == "media_tagger_gpui" {
            match binary.name.as_str() {
                "views" => {
                    let all_render: Vec<&str> = VIEWS_SETTINGS_RENDER_FILTERS
                        .iter()
                        .chain(VIEWS_UI_RENDER_FILTERS.iter())
                        .copied()
                        .collect();
                    jobs.push(TestJob {
                        label: format!("{base_label} [renderer:settings]"),
                        binary: binary.clone(),
                        kind: JobKind::Renderer,
                        slice_args: VIEWS_SETTINGS_RENDER_FILTERS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        internal_slice: true,
                        estimated_ram_mb: 450,
                        priority: 95,
                    });
                    jobs.push(TestJob {
                        label: format!("{base_label} [renderer:ui]"),
                        binary: binary.clone(),
                        kind: JobKind::Renderer,
                        slice_args: VIEWS_UI_RENDER_FILTERS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        internal_slice: true,
                        estimated_ram_mb: 450,
                        priority: 90,
                    });
                    jobs.push(TestJob {
                        label: base_label,
                        binary,
                        kind: JobKind::Normal,
                        slice_args: skip_args(&all_render),
                        internal_slice: true,
                        estimated_ram_mb: 380,
                        priority: 70,
                    });
                    continue;
                }
                "gallery" => {
                    jobs.push(TestJob {
                        label: format!("{base_label} [renderer]"),
                        binary: binary.clone(),
                        kind: JobKind::Renderer,
                        slice_args: GALLERY_RENDER_FILTERS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        internal_slice: true,
                        estimated_ram_mb: 420,
                        priority: 85,
                    });
                    jobs.push(TestJob {
                        label: base_label,
                        binary,
                        kind: JobKind::Normal,
                        slice_args: skip_args(GALLERY_RENDER_FILTERS),
                        internal_slice: true,
                        estimated_ram_mb: 350,
                        priority: 60,
                    });
                    continue;
                }
                "lightbox" => {
                    jobs.push(TestJob {
                        label: format!("{base_label} [renderer]"),
                        binary: binary.clone(),
                        kind: JobKind::Renderer,
                        slice_args: LIGHTBOX_RENDER_FILTERS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        internal_slice: true,
                        estimated_ram_mb: 420,
                        priority: 80,
                    });
                    jobs.push(TestJob {
                        label: base_label,
                        binary,
                        kind: JobKind::Normal,
                        slice_args: skip_args(LIGHTBOX_RENDER_FILTERS),
                        internal_slice: true,
                        estimated_ram_mb: 350,
                        priority: 65,
                    });
                    continue;
                }
                "process" => {
                    jobs.push(TestJob {
                        label: format!("{base_label} [renderer:fonts]"),
                        binary: binary.clone(),
                        kind: JobKind::Renderer,
                        slice_args: PROCESS_RENDER_FILTERS
                            .iter()
                            .map(|s| (*s).to_owned())
                            .collect(),
                        internal_slice: true,
                        estimated_ram_mb: 380,
                        priority: 75,
                    });
                    jobs.push(TestJob {
                        label: base_label,
                        binary,
                        kind: JobKind::Normal,
                        slice_args: skip_args(PROCESS_RENDER_FILTERS),
                        internal_slice: true,
                        estimated_ram_mb: 350,
                        priority: 40,
                    });
                    continue;
                }
                _ => {}
            }
        }

        let (estimated_ram_mb, priority) = binary_profile(&binary.package, &binary.name);
        jobs.push(TestJob {
            label: base_label,
            binary,
            kind: JobKind::Normal,
            slice_args: Vec::new(),
            internal_slice: false,
            estimated_ram_mb,
            priority,
        });
    }

    // Longest-pole renderer and GPUI suites start first.
    jobs.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.label.cmp(&b.label))
    });
    jobs
}

/// Conservative working-set estimate (MiB) and scheduling priority (higher starts first) for
/// unsplit integration binaries.
fn binary_profile(package: &str, binary: &str) -> (u64, u8) {
    match (package, binary) {
        ("media_tagger_gpui", "views") => (700, 70),
        ("media_tagger_gpui", "lightbox") => (520, 65),
        ("media_tagger_gpui", "gallery") => (560, 60),
        ("media_tagger_core", "core") => (450, 55),
        ("xtask", "xtask") => (400, 50),
        ("media_tagger_client", "client") => (280, 45),
        ("media_tagger_gpui", "process") => (400, 40),
        _ => (400, 20),
    }
}

fn default_max_jobs(cpus: usize, total_jobs: usize) -> usize {
    (cpus / 2).clamp(2, MAX_DEFAULT_JOBS).min(total_jobs.max(1))
}

fn planned_parallelism(jobs: &[TestJob], ram_budget_mb: u64, max_jobs: usize) -> usize {
    let mut used = 0u64;
    let mut count = 0usize;
    for job in jobs {
        if count >= max_jobs {
            break;
        }
        if count == 0 || used.saturating_add(job.estimated_ram_mb) <= ram_budget_mb {
            used = used.saturating_add(job.estimated_ram_mb);
            count += 1;
        }
    }
    count.max(1)
}

fn threads_for_job(
    job: &TestJob,
    explicit_threads: Option<usize>,
    cpus: usize,
    planned_concurrency: usize,
    ram_budget_mb: u64,
) -> usize {
    match job.kind {
        // Strict isolation: counting global allocator and llvmpipe software rasterizer always
        // run one test at a time per process.
        JobKind::IsolatedMemory | JobKind::Renderer => 1,
        JobKind::Normal => {
            if let Some(explicit) = explicit_threads {
                return explicit.max(1);
            }
            let cpus = cpus.max(1);
            if ram_budget_mb < 1_024 {
                return (cpus / 4).clamp(1, 3);
            }
            if planned_concurrency <= 1 {
                return cpus;
            }
            match (job.binary.package.as_str(), job.binary.name.as_str()) {
                // Subprocess-spawning suites keep a tighter thread cap so child processes never
                // fan out unboundedly in RAM.
                ("xtask", _) | ("media_tagger_gpui", "process") => (cpus / 4).clamp(2, 4),
                // Heavy GPUI window suites get balanced threads across concurrent jobs.
                ("media_tagger_gpui", _) => (cpus / 2).clamp(2, 6),
                _ => (cpus / 2).clamp(2, 6),
            }
        }
    }
}

fn run_job(
    job: TestJob,
    test_threads: Option<usize>,
    llvmpipe_threads: usize,
    verbose: bool,
    passthrough: &[OsString],
) -> JobOutcome {
    let started = Instant::now();
    let mut command = Command::new(&job.binary.executable);
    command.current_dir(&job.binary.manifest_dir);
    for (name, _) in std::env::vars_os() {
        if is_xtask_cargo_var(&name) {
            command.env_remove(&name);
        }
    }
    command.env("CARGO_MANIFEST_DIR", &job.binary.manifest_dir);
    command.env("CARGO_PKG_NAME", &job.binary.package);
    if job.kind == JobKind::Renderer && std::env::var_os("LP_NUM_THREADS").is_none() {
        command.env("LP_NUM_THREADS", llvmpipe_threads.to_string());
    }

    if !verbose {
        command.arg("--quiet");
    }
    if let Some(threads) = test_threads {
        command.arg("--test-threads").arg(threads.to_string());
    }
    command.args(&job.slice_args);
    command.args(passthrough);

    match command.output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let counts = parse_libtest_summary(&stdout);
            JobOutcome {
                job,
                exit_code: process::exit_code_of(output.status),
                duration: started.elapsed(),
                counts,
                stdout,
                stderr,
                spawn_error: None,
            }
        }
        Err(error) => JobOutcome {
            job,
            exit_code: process::NOT_STARTED,
            duration: started.elapsed(),
            counts: None,
            stdout: String::new(),
            stderr: String::new(),
            spawn_error: Some(format!("cannot run integration test binary: {error}")),
        },
    }
}

struct SlotGate {
    max_slots: usize,
    in_use: Mutex<usize>,
    condvar: Condvar,
}

struct SlotPermit<'a> {
    gate: &'a SlotGate,
}

impl SlotGate {
    fn new(max_slots: usize) -> Self {
        Self {
            max_slots: max_slots.max(1),
            in_use: Mutex::new(0),
            condvar: Condvar::new(),
        }
    }

    fn acquire(&self) -> SlotPermit<'_> {
        let mut guard = self.in_use.lock().unwrap_or_else(|e| e.into_inner());
        while *guard >= self.max_slots {
            guard = self.condvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        *guard += 1;
        SlotPermit { gate: self }
    }
}

impl Drop for SlotPermit<'_> {
    fn drop(&mut self) {
        let mut guard = self.gate.in_use.lock().unwrap_or_else(|e| e.into_inner());
        *guard = guard.saturating_sub(1);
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

    fn fake_bin(package: &str, name: &str) -> IntegrationBinary {
        IntegrationBinary {
            package: package.to_owned(),
            name: name.to_owned(),
            executable: PathBuf::from(format!("/target/{name}")),
            manifest_dir: PathBuf::from(format!("/repo/src-gpui/crates/{package}")),
        }
    }

    #[test]
    fn parses_options_and_forwards_libtest_arguments() {
        let parsed = parse_args(&os(&[
            "-p",
            "media_tagger_gpui",
            "--test=views",
            "-t",
            "gallery",
            "--ram-budget-mb",
            "2048",
            "-j",
            "4",
            "--renderer-jobs=1",
            "--test-threads",
            "6",
            "-v",
            "tags_window::",
            "--",
            "--nocapture",
        ]))
        .expect("valid options");
        assert_eq!(
            parsed,
            Options {
                help: false,
                verbose: true,
                packages: vec!["media_tagger_gpui".into()],
                tests: vec!["views".into(), "gallery".into()],
                ram_budget_mb: Some(2048),
                max_jobs: Some(4),
                renderer_jobs: Some(1),
                test_threads: Some(6),
                passthrough: os(&["tags_window::", "--nocapture"]),
            }
        );
    }

    #[test]
    fn rejects_invalid_or_missing_option_values() {
        for bad in [
            &["--ram-budget-mb", "0"][..],
            &["--jobs", "0"][..],
            &["--renderer-jobs", "0"][..],
            &["--test-threads", "0"][..],
            &["-p"][..],
            &["-t"][..],
            &["--test="][..],
        ] {
            assert!(parse_args(&os(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn detects_selection_filters_in_passthrough_arguments() {
        assert!(!has_selection_filter(&os(&[])));
        assert!(!has_selection_filter(&os(&[
            "--nocapture",
            "--show-output",
            "--color",
            "never",
            "--test-threads",
            "4"
        ])));
        assert!(has_selection_filter(&os(&["tags_window::"])));
        assert!(has_selection_filter(&os(&["--skip", "slow"])));
        assert!(has_selection_filter(&os(&["--exact", "foo"])));
        assert!(has_selection_filter(&os(&["--ignored"])));
        assert!(has_selection_filter(&os(&["--list"])));
    }

    #[test]
    fn extracts_only_integration_test_artifacts_from_cargo_json() {
        let integration = r#"{"reason":"compiler-artifact","package_id":"path+file:///repo/src-gpui/crates/media_tagger_gpui#0.1.1","manifest_path":"/repo/src-gpui/crates/media_tagger_gpui/Cargo.toml","executable":"/repo/target/debug/deps/views-123","profile":{"test":true},"target":{"name":"views","kind":["test"]}}"#;
        let lib_test = r#"{"reason":"compiler-artifact","package_id":"path+file:///repo/src-gpui/crates/media_tagger_core#0.1.1","manifest_path":"/repo/src-gpui/crates/media_tagger_core/Cargo.toml","executable":"/repo/target/debug/deps/media_tagger_core-abc","profile":{"test":true},"target":{"name":"media_tagger_core","kind":["lib"]}}"#;
        let bin_test = r#"{"reason":"compiler-artifact","package_id":"path+file:///repo/src-gpui/xtask#0.1.1","manifest_path":"/repo/src-gpui/xtask/Cargo.toml","executable":"/repo/target/debug/deps/xtask-def","profile":{"test":true},"target":{"name":"xtask","kind":["bin"]}}"#;
        let non_test = r#"{"reason":"compiler-artifact","package_id":"path+file:///repo/src-gpui/xtask#0.1.1","manifest_path":"/repo/src-gpui/xtask/Cargo.toml","executable":"/repo/target/debug/xtask","profile":{"test":false},"target":{"name":"xtask","kind":["bin"]}}"#;

        let parsed = parse_cargo_artifact_line(integration).expect("integration binary");
        assert_eq!(parsed.package, "media_tagger_gpui");
        assert_eq!(parsed.name, "views");
        assert_eq!(
            parsed.manifest_dir,
            PathBuf::from("/repo/src-gpui/crates/media_tagger_gpui")
        );

        assert_eq!(parse_cargo_artifact_line(lib_test), None);
        assert_eq!(parse_cargo_artifact_line(bin_test), None);
        assert_eq!(parse_cargo_artifact_line(non_test), None);
    }

    #[test]
    fn plans_exact_disjoint_renderer_splits_and_isolates_memory_suite() {
        let binaries = vec![
            fake_bin("media_tagger_core", "core"),
            fake_bin("media_tagger_client", "client"),
            fake_bin("media_tagger_gpui", "views"),
            fake_bin("media_tagger_gpui", "gallery"),
            fake_bin("media_tagger_gpui", "lightbox"),
            fake_bin("media_tagger_gpui", "process"),
            fake_bin("media_tagger_gpui", "large_picture_memory"),
            fake_bin("xtask", "xtask"),
        ];

        let jobs = plan_jobs(binaries.clone(), true);
        // 4 split GPUI binaries produce 9 jobs (views=3, gallery=2, lightbox=2, process=2)
        // + 4 unsplit binaries (core, client, large_picture_memory, xtask) = 13 jobs.
        assert_eq!(jobs.len(), 13);

        // Renderer jobs in views partition all 8 skipped patterns with no duplicates.
        let views_normal = jobs
            .iter()
            .find(|j| j.label == "media_tagger_gpui::views")
            .expect("normal views");
        let (pairs, remainder) = views_normal.slice_args.as_chunks::<2>();
        assert!(remainder.is_empty());
        let skipped: Vec<&str> = pairs
            .iter()
            .map(|[flag, pattern]| {
                assert_eq!(flag, "--skip");
                pattern.as_str()
            })
            .collect();
        let mut renderer_selected: Vec<&str> = jobs
            .iter()
            .filter(|j| j.binary.name == "views" && j.kind == JobKind::Renderer)
            .flat_map(|j| j.slice_args.iter().map(String::as_str))
            .collect();
        let mut skipped_sorted = skipped.clone();
        skipped_sorted.sort_unstable();
        renderer_selected.sort_unstable();
        assert_eq!(skipped_sorted, renderer_selected);

        // large_picture_memory is always IsolatedMemory and forced to 1 thread.
        let memory = jobs
            .iter()
            .find(|j| j.binary.name == "large_picture_memory")
            .expect("memory job");
        assert_eq!(memory.kind, JobKind::IsolatedMemory);
        assert_eq!(threads_for_job(memory, Some(8), 16, 4, 4096), 1);

        // Renderer jobs are always forced to 1 thread even when --test-threads is set.
        let renderer = jobs
            .iter()
            .find(|j| j.kind == JobKind::Renderer)
            .expect("renderer job");
        assert_eq!(threads_for_job(renderer, Some(8), 16, 4, 4096), 1);

        // When user supplies a selection filter, no binary is split.
        let unsplit = plan_jobs(binaries, false);
        assert_eq!(unsplit.len(), 8);
        assert!(unsplit.iter().all(|j| !j.internal_slice));
    }

    #[test]
    fn slot_gate_enforces_maximum_concurrent_renderers() {
        let gate = Arc::new(SlotGate::new(2));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));

        std::thread::scope(|scope| {
            for _ in 0..6 {
                let gate = Arc::clone(&gate);
                let active = Arc::clone(&active);
                let peak = Arc::clone(&peak);
                scope.spawn(move || {
                    let _permit = gate.acquire();
                    let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(15));
                    active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        assert_eq!(peak.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn default_max_jobs_caps_concurrency_on_high_core_hosts() {
        assert_eq!(default_max_jobs(2, 13), 2);
        assert_eq!(default_max_jobs(8, 13), 4);
        assert_eq!(default_max_jobs(16, 13), 6);
        assert_eq!(default_max_jobs(64, 13), 6);
        assert_eq!(default_max_jobs(16, 1), 1);
    }
}
