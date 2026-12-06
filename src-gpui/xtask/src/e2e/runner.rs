//! Running the steps of the specs through one session (port of `runSteps`, `runSpecs`,
//! `formatResult` and `evidenceStem` of `e2e/gpui/gpui-e2e-support.js`). Nothing here starts
//! a session: the steps get a [`Control`], which is the session's in a run and a stand-in in
//! the tests.

use std::panic::{self, AssertUnwindSafe};
use std::path::Path;

use super::{
    cli::validate_spec_name,
    context::{Control, Cx},
    select::{Spec, Step},
};

/// What became of one step (or of the switch to a spec's scenario).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepRecord {
    pub name: String,
    pub ok: bool,
    pub ms: u64,
    pub error: Option<String>,
    /// Where the evidence of a failed step is, relative to the root.
    pub evidence: Option<String>,
    /// Why there is no evidence; never hides the step's own error.
    pub evidence_error: Option<String>,
    /// The spec, in the results of a run over several.
    pub spec: Option<String>,
}

/// The steps of one spec: `ok` when every step ran and passed; `skipped` names the steps
/// after a failure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StepsOutcome {
    pub ok: bool,
    pub results: Vec<StepRecord>,
    pub skipped: Vec<String>,
}

/// What the run of the steps of one spec calls besides the steps.
pub trait StepHooks {
    /// Milliseconds of a clock.
    fn now(&mut self) -> u64;
    /// One result, with the step's index in its spec.
    fn report(&mut self, _result: &StepRecord, _index: usize) {}
    /// The evidence of the failed step `index` (-1: the switch to the spec's scenario), taken
    /// before anything else happens to the session: where it is, or why it could not be taken.
    fn evidence(
        &mut self,
        _control: &mut dyn Control,
        _index: i64,
        _step: &str,
        _error: &str,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }
}

/// The message of a panic in a step, so that an accidental `unwrap` fails the step with
/// evidence instead of ending the runner without stopping the session.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let text = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".to_owned());
    format!("the step panicked: {text}")
}

/// Runs `step`, a panic included, and returns its error.
fn run_step(step: &Step, cx: &mut Cx<'_>) -> Option<String> {
    match panic::catch_unwind(AssertUnwindSafe(|| (step.run)(cx))) {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(error),
        Err(payload) => Some(panic_message(payload.as_ref())),
    }
}

/// Runs the steps of one spec in order and stops at the first that fails: the later steps build
/// on the state the earlier ones left. The evidence of the failed step is taken before the
/// report; what goes wrong with it is noted and never hides the step's own error.
pub fn run_steps(steps: &[Step], cx: &mut Cx<'_>, hooks: &mut dyn StepHooks) -> StepsOutcome {
    let mut results: Vec<StepRecord> = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let started = hooks.now();
        let error = run_step(step, cx);
        let ms = hooks.now().saturating_sub(started);
        let Some(error) = error else {
            let result = StepRecord {
                name: step.name.to_owned(),
                ok: true,
                ms,
                ..StepRecord::default()
            };
            hooks.report(&result, index);
            results.push(result);
            continue;
        };
        let mut result = StepRecord {
            name: step.name.to_owned(),
            ok: false,
            ms,
            error: Some(error.clone()),
            ..StepRecord::default()
        };
        match hooks.evidence(cx.control(), index as i64, step.name, &error) {
            Ok(evidence) => result.evidence = evidence,
            Err(failure) => result.evidence_error = Some(failure),
        }
        hooks.report(&result, index);
        results.push(result);
        break;
    }
    StepsOutcome {
        ok: results.len() == steps.len() && results.iter().all(|result| result.ok),
        skipped: steps[results.len()..]
            .iter()
            .map(|step| step.name.to_owned())
            .collect(),
        results,
    }
}

/// The outcome of one spec in a run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecOutcome {
    pub spec: String,
    pub ok: bool,
    pub results: Vec<StepRecord>,
    pub skipped: Vec<String>,
}

/// The outcome of a run: `total` counts every step of every spec, also those not run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOutcome {
    pub ok: bool,
    pub outcomes: Vec<SpecOutcome>,
    pub passed: usize,
    pub total: usize,
    pub failed: Vec<String>,
}

/// What a run over several specs calls besides the steps.
pub trait Hooks {
    fn now(&mut self) -> u64;
    /// Before a spec starts.
    fn announce(&mut self, _spec: &Spec) {}
    /// One result a step with its number in the whole run (from 0).
    fn report(&mut self, _result: &StepRecord, _number: usize) {}
    /// The evidence of a failed step of `spec`, as [`StepHooks::evidence`].
    fn evidence(
        &mut self,
        _control: &mut dyn Control,
        _spec: &str,
        _index: i64,
        _step: &str,
        _error: &str,
    ) -> Result<Option<String>, String> {
        Ok(None)
    }
}

/// The hooks of one spec's steps inside a run.
struct OfSpec<'h> {
    hooks: &'h mut dyn Hooks,
    spec: &'static str,
    first: usize,
}

impl StepHooks for OfSpec<'_> {
    fn now(&mut self) -> u64 {
        self.hooks.now()
    }

    fn report(&mut self, result: &StepRecord, index: usize) {
        let mut result = result.clone();
        result.spec = Some(self.spec.to_owned());
        self.hooks.report(&result, self.first + index);
    }

    fn evidence(
        &mut self,
        control: &mut dyn Control,
        index: i64,
        step: &str,
        error: &str,
    ) -> Result<Option<String>, String> {
        self.hooks.evidence(control, self.spec, index, step, error)
    }
}

/// Runs the specs through one session started in `started_scenario`. Every spec after the
/// first, and a first one of another scenario, begins with `scenario <id>` (a fresh profile
/// and seed). A failed step or switch ends its spec, and the run goes on with the next one.
pub fn run_specs(
    specs: &[&'static Spec],
    control: &mut dyn Control,
    root: &Path,
    evidence: &Path,
    started_scenario: Option<&str>,
    hooks: &mut dyn Hooks,
) -> RunOutcome {
    let mut outcomes = Vec::new();
    let mut offset = 0;
    for (position, spec) in specs.iter().enumerate() {
        hooks.announce(spec);
        let first = offset;
        offset += spec.steps.len();
        if position > 0 || Some(spec.scenario) != started_scenario {
            let started = hooks.now();
            if let Err(error) = control.command("scenario", &[spec.scenario.to_owned()]) {
                let name = format!("scenario {}", spec.scenario);
                let mut result = StepRecord {
                    name: name.clone(),
                    ok: false,
                    ms: hooks.now().saturating_sub(started),
                    error: Some(error.clone()),
                    ..StepRecord::default()
                };
                match hooks.evidence(control, spec.name, -1, &name, &error) {
                    Ok(evidence) => result.evidence = evidence,
                    Err(failure) => result.evidence_error = Some(failure),
                }
                let mut reported = result.clone();
                reported.spec = Some(spec.name.to_owned());
                hooks.report(&reported, first);
                outcomes.push(SpecOutcome {
                    spec: spec.name.to_owned(),
                    ok: false,
                    results: vec![result],
                    skipped: spec.steps.iter().map(|step| step.name.to_owned()).collect(),
                });
                continue;
            }
        }
        let mut cx = Cx::new(control, spec.name, evidence, root);
        let outcome = run_steps(
            spec.steps,
            &mut cx,
            &mut OfSpec {
                hooks,
                spec: spec.name,
                first,
            },
        );
        outcomes.push(SpecOutcome {
            spec: spec.name.to_owned(),
            ok: outcome.ok,
            results: outcome.results,
            skipped: outcome.skipped,
        });
    }
    RunOutcome {
        ok: outcomes.iter().all(|outcome| outcome.ok),
        passed: outcomes
            .iter()
            .flat_map(|outcome| &outcome.results)
            .filter(|result| result.ok)
            .count(),
        total: offset,
        failed: outcomes
            .iter()
            .filter(|outcome| !outcome.ok)
            .map(|outcome| outcome.spec.clone())
            .collect(),
        outcomes,
    }
}

/// One line a step, in the form of the Test Anything Protocol; a failure adds its error, line
/// by line, and its evidence.
pub fn format_result(result: &StepRecord, index: usize) -> String {
    let status = if result.ok { "ok" } else { "not ok" };
    let label = match &result.spec {
        Some(spec) => format!("{spec}: {}", result.name),
        None => result.name.clone(),
    };
    let mut lines = vec![format!(
        "{status} {} - {label} ({} ms)",
        index + 1,
        result.ms
    )];
    if !result.ok {
        for line in result.error.as_deref().unwrap_or_default().split('\n') {
            lines.push(format!("  # {line}"));
        }
        if let Some(evidence) = &result.evidence {
            lines.push(format!("  # evidence: {evidence}"));
        }
        if let Some(error) = &result.evidence_error {
            lines.push(format!("  # no evidence: {error}"));
        }
    }
    lines.join("\n")
}

/// The file name stem of a failed step's evidence:
/// `failed-smoke-03-a-search-changes-the-result-count` (`index` -1, the switch to the
/// scenario, is `00`).
pub fn evidence_stem(index: i64, name: &str, spec: Option<&str>) -> Result<String, String> {
    let mut slug = String::new();
    for character in name.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(60).collect();
    let prefix = match spec {
        Some(spec) => format!("failed-{}", validate_spec_name(spec)?),
        None => "failed".to_owned(),
    };
    let slug = if slug.is_empty() { "step" } else { &slug };
    Ok(format!("{prefix}-{:02}-{slug}", index + 1))
}
