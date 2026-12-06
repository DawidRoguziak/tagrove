//! The specs of the session test and what a run does with them (port of `validateSpec`,
//! `orderSpecs`, `selectSpecs`, `gateReason`, `sessionStartArguments` and `listLines` of
//! `e2e/gpui/gpui-e2e-support.js`). A spec is a static of `specs/` registered in
//! [`super::specs::SPECS`]; the compiler checks what the JavaScript checked of a module's
//! exports, and [`validate_spec`] the rest.

use std::collections::BTreeSet;

use super::{cli, context::Cx};
use crate::scenarios::validate_scenario_id;

/// A tier; the order of the variants is the order of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    Core,
    Video,
    Scale,
}

impl Tier {
    pub const ALL: [Self; 3] = [Self::Core, Self::Video, Self::Scale];
    /// Without --tier or --spec: the core tier, and the video tier when libmpv is found.
    pub const DEFAULT: [Self; 2] = [Self::Core, Self::Video];

    pub fn name(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Video => "video",
            Self::Scale => "scale",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.name() == text)
    }
}

/// What a step returns: nothing, or why it failed.
pub type Check<T = ()> = Result<T, String>;

/// One step of a spec: its name (in the TAP lines, the evidence and `--list`) and what it does.
#[derive(Clone, Copy)]
pub struct Step {
    pub name: &'static str,
    pub run: fn(&mut Cx<'_>) -> Check,
}

/// A spec: its name, tier, the scenario it starts from and its steps, in order.
pub struct Spec {
    pub name: &'static str,
    pub tier: Tier,
    pub scenario: &'static str,
    pub steps: &'static [Step],
}

impl std::fmt::Debug for Spec {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name)
    }
}

/// The spec run first within its tier, so a broken window shows before the longer specs.
pub const FIRST_SPEC: &str = "smoke";
/// The scale tier runs only with this variable set to 1.
pub const SCALE_VARIABLE: &str = "MEDIATAGGER_E2E_SCALE";
/// The options of a run whose specs are all of the scale tier: a measurement session
/// (docs/development/testing.md, "Measurement sessions").
pub const SCALE_START_OPTIONS: [&str; 4] =
    ["--release", "--frame-log", "--launch-timeout", "120000"];

/// What the compiler does not check of a spec: a valid name and scenario id, at least one
/// step, and steps with names that are not blank and unique within the spec.
pub fn validate_spec(spec: &Spec) -> Result<(), String> {
    let place = format!("spec {}", spec.name);
    cli::validate_spec_name(spec.name)?;
    validate_scenario_id(spec.scenario)?;
    if spec.steps.is_empty() {
        return Err(format!("{place}: steps must be a non-empty array"));
    }
    let mut names = BTreeSet::new();
    for step in spec.steps {
        if step.name.trim().is_empty() {
            return Err(format!("{place}: every step has a name and a run function"));
        }
        if !names.insert(step.name) {
            return Err(format!(
                "{place}: the step \"{}\" is there twice",
                step.name
            ));
        }
    }
    Ok(())
}

/// Tier order, the first spec, then the name.
pub fn order_specs(specs: &mut [&'static Spec]) {
    specs.sort_by(|a, b| {
        a.tier
            .cmp(&b.tier)
            .then((a.name != FIRST_SPEC).cmp(&(b.name != FIRST_SPEC)))
            .then(a.name.cmp(b.name))
    });
}

/// What decides whether a tier can run here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gates {
    pub libmpv: bool,
    /// `MEDIATAGGER_E2E_SCALE` is `1`.
    pub scale: bool,
}

/// Why specs of a tier cannot run here, or `None`.
pub fn gate_reason(tier: Tier, gates: Gates) -> Option<String> {
    match tier {
        Tier::Video if !gates.libmpv => {
            Some("libmpv was not found (ldconfig -p, /usr/lib*)".to_owned())
        }
        Tier::Scale if !gates.scale => Some(format!("{SCALE_VARIABLE}=1 is not set")),
        _ => None,
    }
}

/// What a run does with the specs: `run` in order, `skipped` with the reason of each
/// (printed, never silent). `refused` is set when an explicit choice (--tier or --spec)
/// cannot run at all.
#[derive(Debug, Default)]
pub struct Selection {
    pub run: Vec<&'static Spec>,
    pub skipped: Vec<(&'static Spec, String)>,
    pub refused: Option<String>,
}

/// The specs `options` choose from `specs` (ordered), held against `gates` when there are
/// gates (`--list` shows the choice without them).
pub fn select_specs(
    specs: &[&'static Spec],
    options: &cli::Options,
    gates: Option<Gates>,
) -> Result<Selection, String> {
    let chosen: Vec<&'static Spec> = if options.specs.is_empty() {
        let tiers: Vec<Tier> = match options.tier {
            None => Tier::DEFAULT.to_vec(),
            Some(cli::TierChoice::All) => Tier::ALL.to_vec(),
            Some(cli::TierChoice::One(tier)) => vec![tier],
        };
        specs
            .iter()
            .copied()
            .filter(|spec| tiers.contains(&spec.tier))
            .collect()
    } else {
        let mut chosen = options
            .specs
            .iter()
            .map(|name| {
                specs
                    .iter()
                    .copied()
                    .find(|spec| spec.name == name)
                    .ok_or_else(|| {
                        let names: Vec<&str> = specs.iter().map(|spec| spec.name).collect();
                        format!(
                            "Unknown spec {}; the specs are {}",
                            crate::fsx::json_string(name),
                            names.join(", ")
                        )
                    })
            })
            .collect::<Result<Vec<_>, String>>()?;
        order_specs(&mut chosen);
        chosen
    };
    let Some(gates) = gates else {
        return Ok(Selection {
            run: chosen,
            ..Selection::default()
        });
    };
    let mut selection = Selection::default();
    for spec in chosen {
        match gate_reason(spec.tier, gates) {
            Some(reason) => selection.skipped.push((spec, reason)),
            None => selection.run.push(spec),
        }
    }
    let explicit = !options.specs.is_empty() || options.tier.is_some();
    if explicit && selection.run.is_empty() && !selection.skipped.is_empty() {
        let mut reasons: Vec<&str> = Vec::new();
        for (_, reason) in &selection.skipped {
            if !reasons.contains(&reason.as_str()) {
                reasons.push(reason);
            }
        }
        selection.refused = Some(format!(
            "nothing of the chosen specs can run here: {}",
            reasons.join("; ")
        ));
    }
    Ok(selection)
}

/// The options of the run's one `gpui:control start`: the first spec's scenario and, when
/// every spec of the run is of the scale tier, a measurement session (the release build, a
/// frame log for `cargo xtask measure frames`, and a longer wait for a launch on an indexed
/// large library). A run that mixes tiers keeps the debug build of the other specs.
pub fn session_start_arguments(specs: &[&Spec]) -> Result<Vec<String>, String> {
    let Some(first) = specs.first() else {
        return Err("A run without specs starts no session".to_owned());
    };
    let mut args = vec!["--scenario".to_owned(), first.scenario.to_owned()];
    if specs.iter().all(|spec| spec.tier == Tier::Scale) {
        args.extend(
            SCALE_START_OPTIONS
                .iter()
                .map(|option| (*option).to_owned()),
        );
    }
    Ok(args)
}

/// The lines of `--list`: each spec with its tier and scenario, then its numbered steps.
pub fn list_lines(specs: &[&Spec]) -> Vec<String> {
    specs
        .iter()
        .flat_map(|spec| {
            std::iter::once(format!(
                "{} {} {}",
                spec.name,
                spec.tier.name(),
                spec.scenario
            ))
            .chain(
                spec.steps
                    .iter()
                    .enumerate()
                    .map(|(index, step)| format!("  {} {}", index + 1, step.name)),
            )
        })
        .collect()
}
