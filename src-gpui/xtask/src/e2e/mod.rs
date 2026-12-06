//! `cargo xtask test:e2e:gpui`: the specs of the session test through one real GPUI session
//! (port of `e2e/gpui/gpui-e2e.js` and `gpui-e2e-support.js`, plan tooling-in-rust, stage 6a).
//! It starts one `gpui:control` session of this binary (which builds the E2E binary behind its
//! guards and seeds a fresh temporary media root) in the scenario of the first spec, switches the
//! scenario between specs, drives each spec's steps through the real window, and always stops
//! the session. A failed step leaves a screenshot, the application log and the error in
//! `artifacts/gpui-control/<session>/`, ends its spec, and the run goes on with the next spec;
//! the exit status is 1 when anything failed.
//!
//! Display-bound and serial: it refuses to start while the `gpui:control` lock exists, and
//! `gpui:control start` refuses again once it holds the lock. `--list` needs neither.

pub mod cli;
// The context and the checks hold what the specs of stage 6b use besides the smoke's.
#[allow(dead_code)]
pub mod context;
pub mod evidence;
pub mod launcher;
pub mod libmpv;
pub mod runner;
pub mod select;
#[allow(dead_code)]
pub mod snap;
pub mod specs;

#[cfg(test)]
mod tests;

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

use launcher::{say, say_err, Controller, Session};
use runner::{format_result, Hooks, StepRecord};
use select::{Gates, Spec, SCALE_VARIABLE};

use crate::{fsx, gpui_control::lock::GPUI_CONTROL_LOCK};

/// `cargo xtask test:e2e:gpui [--tier …|--spec …] [--list]`.
pub fn main(root: &Path, args: &[OsString]) -> u8 {
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match run(root, &args) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(message) => {
            say_err(&message);
            1
        }
    }
}

/// The run: `Ok(false)` when a step failed, `Err` when the run itself could not go on.
fn run(root: &Path, args: &[String]) -> Result<bool, String> {
    let options = cli::parse_arguments(args)?;
    let specs = specs::specs()?;
    if options.list {
        let selection = select::select_specs(&specs, &options, None)?;
        for line in select::list_lines(&selection.run) {
            say(&line);
        }
        return Ok(true);
    }
    if root.join(GPUI_CONTROL_LOCK).exists() {
        return Err(format!(
            "Refusing to run the GPUI session test: {GPUI_CONTROL_LOCK} exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock."
        ));
    }
    let gates = Gates {
        libmpv: libmpv::find_libmpv_here(),
        scale: std::env::var_os(SCALE_VARIABLE).is_some_and(|value| value == "1"),
    };
    let plan = select::select_specs(&specs, &options, Some(gates))?;
    for (spec, reason) in &plan.skipped {
        say(&format!(
            "# skipped spec {} ({}): {reason}",
            spec.name,
            spec.tier.name()
        ));
    }
    if let Some(refused) = &plan.refused {
        return Err(format!("Refusing to run the GPUI session test: {refused}"));
    }
    if plan.run.is_empty() {
        say("# no spec to run");
        return Ok(true);
    }

    let binary = std::env::current_exe()
        .map_err(|error| format!("cannot find the xtask binary: {error}"))?;
    let controller = Arc::new(Controller::new(
        root,
        &binary,
        select::session_start_arguments(&plan.run)?,
    ));
    let interrupted = Arc::new(AtomicBool::new(false));
    {
        let controller = Arc::clone(&controller);
        let interrupted = Arc::clone(&interrupted);
        launcher::on_signals(move |name, code| {
            interrupted.store(true, Ordering::SeqCst);
            say_err(&format!(
                "test:e2e:gpui interrupted by {name}; stopping the session"
            ));
            if let Err(error) = controller.stop() {
                say_err(&error);
            }
            std::process::exit(i32::from(code));
        });
    }

    let outcome = session(root, &controller, &plan.run);
    // Also after a failed start or step: the session never outlives the test. A signal stops
    // it on its own thread and ends the process with its code.
    if interrupted.load(Ordering::SeqCst) {
        park_forever();
    }
    let stopped = controller.stop();
    if interrupted.load(Ordering::SeqCst) {
        park_forever();
    }
    // As the JavaScript's `finally`: an error of the stop wins over the run's.
    stopped?;
    outcome
}

/// Waits for the signal's thread to end the process.
fn park_forever() -> ! {
    loop {
        std::thread::park();
    }
}

/// The session of a run: start, the specs, the summary; whether every step passed.
fn session(root: &Path, controller: &Controller, run: &[&'static Spec]) -> Result<bool, String> {
    let ready = controller.start()?;
    let evidence = ready
        .get("evidence")
        .and_then(serde_json::Value::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| "The READY line of the session names no evidence folder.".to_owned())?;
    let started = Instant::now();
    let mut hooks = Printed {
        root: root.to_path_buf(),
        evidence: evidence.clone(),
        clock: Instant::now(),
    };
    let outcome = runner::run_specs(
        run,
        &mut Session(controller),
        root,
        &evidence,
        Some(run[0].scenario),
        &mut hooks,
    );
    for spec in &outcome.outcomes {
        for name in &spec.skipped {
            say(&format!("# skipped: {}: {name}", spec.spec));
        }
    }
    let failed = if outcome.failed.is_empty() {
        String::new()
    } else {
        format!("; failed specs: {}", outcome.failed.join(", "))
    };
    say(&format!(
        "# {}/{} steps of {} specs passed in {} ms{failed}; session {}",
        outcome.passed,
        outcome.total,
        run.len(),
        started.elapsed().as_millis(),
        fsx::relative(root, &evidence)
    ));
    Ok(outcome.ok)
}

/// The hooks of a real run: TAP lines on standard output, evidence in the session's folder.
struct Printed {
    root: PathBuf,
    evidence: PathBuf,
    clock: Instant,
}

impl Hooks for Printed {
    fn now(&mut self) -> u64 {
        u64::try_from(self.clock.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn announce(&mut self, spec: &Spec) {
        say(&format!(
            "# spec {} ({}, scenario {})",
            spec.name,
            spec.tier.name(),
            spec.scenario
        ));
    }

    fn report(&mut self, result: &StepRecord, number: usize) {
        say(&format_result(result, number));
    }

    fn evidence(
        &mut self,
        control: &mut dyn context::Control,
        spec: &str,
        index: i64,
        step: &str,
        error: &str,
    ) -> Result<Option<String>, String> {
        evidence::take_evidence(
            control,
            &self.root,
            &self.evidence,
            spec,
            index,
            step,
            error,
        )
        .map(Some)
    }
}
