//! The session test without a display (port of `e2e/gpui/gpui-e2e-support.test.js` and
//! `controller-support.test.js`): the smoke's steps against a stand-in for the window
//! ([`FakeControl`], the JavaScript's `standIn`), which answers each command the way the
//! application was seen to, the command line, the specs and their selection, the libmpv lookup,
//! a run over several specs, the TAP lines, the evidence names and the launcher's helpers.

use std::{cell::Cell, collections::BTreeSet, path::Path};

use serde_json::{json, Value};

use super::{
    cli::{parse_arguments, Options, TierChoice},
    context::{Control, Cx},
    launcher::{
        on_signals, parse_controller_line, settles_within, ControllerLine, SIGNAL_EXIT_CODES,
    },
    libmpv::{find_libmpv, libmpv_listed},
    runner::{evidence_stem, format_result, run_specs, run_steps, Hooks, StepHooks, StepRecord},
    select::{
        list_lines, order_specs, select_specs, session_start_arguments, validate_spec, Check,
        Gates, Spec, Step, Tier, SCALE_START_OPTIONS,
    },
    snap::{at, check_close, json_eq, Snap},
    specs::{self, smoke},
};
use crate::{
    gpui_control::{args::validate_command, input::parse_target_name},
    scenarios::{load_catalogue, require_scenario, SCREEN_HEIGHT, SCREEN_WIDTH},
};

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// Behaviours of the stand-in that can be switched off.
#[derive(Default, Clone, Copy)]
struct Faults {
    search_never_applies: bool,
    no_tooltip: bool,
    /// A move from a shown tooltip is answered before the next control's tooltip shows, as an
    /// idle rule that asks only whether some tooltip shows does.
    idle_before_the_next_tooltip: bool,
}

/// A stand-in for one session: it accepts only valid commands and keeps the few facts the
/// smoke reads.
#[derive(Default)]
struct FakeControl {
    faults: Faults,
    commands: Vec<Vec<String>>,
    view_settings: bool,
    active: bool,
    tooltip: Option<&'static str>,
    field: bool,
    all_selected: bool,
    text: String,
    applied: String,
    mode: bool,
    count: u64,
    lightbox: bool,
    section: String,
    scroll_top: i64,
    bar: bool,
}

impl FakeControl {
    fn new(faults: Faults) -> Self {
        Self {
            faults,
            section: "scan".to_owned(),
            ..Self::default()
        }
    }

    fn snapshot(&self) -> Value {
        let results = if self.applied.is_empty() {
            smoke::SEEDED_FILES
        } else {
            0
        };
        let settings = self.view_settings;
        let mut focus = vec!["UiLayers Shell"];
        if self.lightbox {
            focus.push("UiModal Lightbox");
        } else {
            if !settings {
                focus.push("Gallery");
            }
            if self.field {
                focus.push("TextInput");
            }
        }
        let mut scrollbars = Vec::new();
        if settings {
            scrollbars.push(json!({"name": "settings-page", "visible": self.bar, "offset": self.scroll_top, "maxOffset": 1230}));
        }
        if self.lightbox {
            scrollbars.push(
                json!({"name": "lightbox-panel", "visible": false, "offset": 0, "maxOffset": 0}),
            );
        }
        json!({
            "view": if settings { "settings" } else { "gallery" },
            "window": {"width": SCREEN_WIDTH, "height": SCREEN_HEIGHT, "active": self.active},
            "focus": focus,
            "layers": {"open": u8::from(self.lightbox || settings || self.mode), "modal": self.lightbox},
            "tooltip": self.tooltip,
            "scrollbars": scrollbars,
            "library": {"results": results, "loading": false, "failed": false, "scanRoots": 1},
            "search": {"text": self.text, "favoritesOnly": false, "invalid": false},
            "selection": {"mode": self.mode, "count": self.count},
            "dialogs": if self.lightbox { vec!["lightbox"] } else { Vec::new() },
            "gallery": if settings { Value::Null } else {
                json!({"tileSize": 188, "scrollTop": 0, "maxScroll": 0, "tiles": results, "thumbnailsPending": 0})
            },
            "settings": if settings {
                json!({"section": self.section, "scrollTop": self.scroll_top, "locked": false})
            } else { Value::Null },
            "lightbox": if self.lightbox {
                json!({"assetId": 4, "index": 1, "fileName": smoke::SECOND_TILE_FILE, "kind": "image", "media": "ready"})
            } else { Value::Null },
        })
    }

    fn key(&mut self, keys: &[String]) {
        let chord = keys.join("+");
        if chord == "Enter" && self.field && !self.faults.search_never_applies {
            self.applied = self.text.clone();
        } else if chord == "Control+a" && self.field {
            self.all_selected = true;
        } else if chord == "Control+a" && self.mode {
            self.count = smoke::SEEDED_FILES;
        } else if chord == "Backspace" && self.field && self.all_selected {
            self.text.clear();
        } else if chord == "Escape" && self.lightbox {
            self.lightbox = false;
        } else if chord == "Escape" && self.view_settings {
            self.view_settings = false;
            self.scroll_top = 0;
            self.bar = false;
        }
        if chord != "Control+a" {
            self.all_selected = false;
        }
    }

    /// `target` is the @name a pointer command aims at, or `None` for a pixel point.
    fn click(&mut self, target: Option<&str>) {
        self.field = false;
        match target {
            Some(smoke::SEARCH_FIELD) => self.field = true,
            Some(smoke::SECOND_TILE) => self.lightbox = true,
            Some(smoke::BULK_ACTIONS_BUTTON) => {
                self.mode = !self.mode;
                self.count = 0;
            }
            Some(smoke::SETTINGS_BUTTON) => {
                self.view_settings = true;
                self.section = "scan".to_owned();
            }
            Some(target) => {
                if let Some(section) = target.strip_prefix("@settings-nav:") {
                    self.section = section.to_owned();
                    self.scroll_top = 0;
                }
            }
            None => {}
        }
    }
}

impl Control for FakeControl {
    fn command(&mut self, name: &str, args: &[String]) -> Result<Value, String> {
        validate_command(name, args)?;
        let mut sent = vec![name.to_owned()];
        sent.extend(args.iter().cloned());
        self.commands.push(sent);
        if name == "probe" {
            return Ok(json!({"idle": true, "busy": [], "snapshot": self.snapshot()}));
        }
        self.active = true;
        let target = args.first().filter(|arg| arg.starts_with('@')).cloned();
        if name == "move" {
            let text = match target.as_deref() {
                Some(smoke::SETTINGS_BUTTON) => Some(smoke::SETTINGS_TOOLTIP),
                Some(smoke::MINIMIZE_BUTTON) => Some(smoke::MINIMIZE_TOOLTIP),
                _ => None,
            };
            let early = self.faults.idle_before_the_next_tooltip && self.tooltip.is_some();
            self.tooltip = if self.faults.no_tooltip || early {
                None
            } else {
                text
            };
        } else {
            self.tooltip = None;
        }
        match name {
            "click" => self.click(target.as_deref()),
            "type" => self.text.push_str(&args[0]),
            "keys" => self.key(args),
            "wheel" if self.view_settings => {
                let steps: i64 = args[2].parse().unwrap_or(0);
                self.scroll_top = (self.scroll_top + steps * 60).max(0);
                self.bar = true;
            }
            _ => {}
        }
        Ok(json!({"command": name, "idle": true, "waitedMs": 1, "snapshot": self.snapshot()}))
    }
}

/// A clock that moves 5 ms each time it is read, and the calls of the hooks.
#[derive(Default)]
struct Recorded {
    ticks: u64,
    step: u64,
    reported: Vec<(usize, bool)>,
    evidence: Vec<(i64, String, String)>,
    evidence_answer: Option<Result<Option<String>, String>>,
}

impl StepHooks for Recorded {
    fn now(&mut self) -> u64 {
        self.ticks += self.step;
        self.ticks
    }

    fn report(&mut self, result: &StepRecord, index: usize) {
        self.reported.push((index, result.ok));
    }

    fn evidence(
        &mut self,
        _control: &mut dyn Control,
        index: i64,
        step: &str,
        error: &str,
    ) -> Result<Option<String>, String> {
        self.evidence
            .push((index, step.to_owned(), error.to_owned()));
        self.evidence_answer.clone().unwrap_or(Ok(None))
    }
}

fn smoke_on(window: &mut FakeControl, hooks: &mut Recorded) -> super::runner::StepsOutcome {
    let directory = Path::new("/synthetic/evidence");
    let mut cx = Cx::new(window, "smoke", directory, Path::new("/synthetic"));
    run_steps(smoke::SMOKE.steps, &mut cx, hooks)
}

#[test]
fn the_arguments_are_list_one_tier_or_spec_names() {
    let parse = |args: &[&str]| parse_arguments(&strings(args));
    assert_eq!(parse(&[]), Ok(Options::default()));
    assert_eq!(
        parse(&["--list"]),
        Ok(Options {
            list: true,
            ..Options::default()
        })
    );
    assert_eq!(
        parse(&["--tier", "core", "--list"]),
        Ok(Options {
            list: true,
            tier: Some(TierChoice::One(Tier::Core)),
            specs: Vec::new()
        })
    );
    assert_eq!(
        parse(&["--spec", "smoke", "--spec", "video", "--spec", "smoke"]),
        Ok(Options {
            list: false,
            tier: None,
            specs: strings(&["smoke", "video"])
        })
    );
    assert_eq!(
        parse(&["--tier", "video"]).map(|o| o.tier),
        Ok(Some(TierChoice::One(Tier::Video)))
    );
    assert_eq!(
        parse(&["--tier", "scale"]).map(|o| o.tier),
        Ok(Some(TierChoice::One(Tier::Scale)))
    );
    assert_eq!(
        parse(&["--tier", "all"]).map(|o| o.tier),
        Ok(Some(TierChoice::All))
    );
    for args in [
        &["--watch"][..],
        &["--list", "--list"],
        &["gallery-default"],
        &["--tier"],
        &["--tier", "fast"],
        &["--tier", "core", "--tier", "video"],
        &["--spec"],
        &["--spec", "--list"],
    ] {
        let error = parse(args).expect_err("refused");
        assert!(
            error.starts_with("Unknown arguments ["),
            "{args:?}: {error}"
        );
        assert!(
            error.contains("]. Usage: cargo xtask test:e2e:gpui"),
            "{args:?}: {error}"
        );
    }
    assert_eq!(
        parse(&["--headed"]).expect_err("refused"),
        "Unknown arguments [\"--headed\"]. Usage: cargo xtask test:e2e:gpui [--tier core|video|scale|all | --spec <name> ...] [--list]"
    );
    assert!(parse(&["--spec", "../x"])
        .expect_err("refused")
        .starts_with("Invalid spec name \"../x\""));
    assert!(parse(&["--tier", "core", "--spec", "smoke"])
        .expect_err("refused")
        .contains("do not go together"));
}

#[test]
fn the_smoke_starts_from_a_scenario_of_the_catalogue_and_points_inside_the_window() {
    let scenario = require_scenario(&load_catalogue().expect("catalogue"), smoke::E2E_SCENARIO)
        .expect("scenario");
    assert_eq!(
        scenario.seed, "control",
        "the seven synthetic files of the control seed"
    );
    assert_eq!(scenario.theme, "dark");
    for target in smoke::TARGETS {
        let name = target.strip_prefix('@').expect("a named target");
        parse_target_name(name).unwrap_or_else(|error| panic!("{target}: {error}"));
    }
    for (x, y) in smoke::PLACES {
        assert!(x < SCREEN_WIDTH && y < SCREEN_HEIGHT, "{x} {y}");
    }
    let names: BTreeSet<&str> = smoke::SMOKE.steps.iter().map(|step| step.name).collect();
    assert_eq!(names.len(), smoke::SMOKE.steps.len());
    assert_eq!(names.len(), 6);
}

#[test]
fn the_smoke_passes_on_a_window_that_behaves_with_valid_commands_only() {
    let mut window = FakeControl::new(Faults::default());
    let mut hooks = Recorded {
        step: 5,
        ..Recorded::default()
    };

    let outcome = smoke_on(&mut window, &mut hooks);

    let failed: Vec<&StepRecord> = outcome.results.iter().filter(|result| !result.ok).collect();
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(outcome.ok);
    assert!(outcome.skipped.is_empty());
    assert!(outcome.results.iter().all(|result| result.ms == 5));
    // What the smoke drives: a tooltip by hover, a typed search, the lightbox by a tile and
    // back by Escape, Ctrl+A in selection mode, settings with a wheel turn and back.
    let used: BTreeSet<&str> = window
        .commands
        .iter()
        .map(|command| command[0].as_str())
        .collect();
    assert_eq!(
        used.into_iter().collect::<Vec<_>>(),
        ["click", "keys", "move", "probe", "type", "wheel"]
    );
    assert!(window
        .commands
        .iter()
        .any(|command| command[..] == strings(&["keys", "Control", "a"])[..]));
    assert!(window
        .commands
        .iter()
        .any(|command| command[..] == strings(&["keys", "Escape"])[..]));
}

#[test]
fn a_wrong_answer_fails_its_step_takes_evidence_once_and_skips_the_rest() {
    let mut window = FakeControl::new(Faults {
        search_never_applies: true,
        ..Faults::default()
    });
    let mut hooks = Recorded {
        evidence_answer: Some(Ok(Some(
            "artifacts/gpui-control/<session>/failed-03.{png,log,json}".to_owned(),
        ))),
        ..Recorded::default()
    };

    let outcome = smoke_on(&mut window, &mut hooks);

    assert!(!outcome.ok);
    assert_eq!(hooks.reported, [(0, true), (1, true), (2, false)]);
    assert_eq!(hooks.evidence.len(), 1);
    assert_eq!(hooks.evidence[0].0, 2);
    assert_eq!(hooks.evidence[0].1, "a search changes the result count");
    let error = outcome.results[2].error.as_deref().expect("an error");
    assert!(error.contains("7 !== 0"), "{error}");
    assert_eq!(hooks.evidence[0].2, error);
    assert_eq!(
        outcome.results[2].evidence.as_deref(),
        Some("artifacts/gpui-control/<session>/failed-03.{png,log,json}")
    );
    let rest: Vec<String> = smoke::SMOKE.steps[3..]
        .iter()
        .map(|step| step.name.to_owned())
        .collect();
    assert_eq!(outcome.skipped, rest);
    // Nothing was sent after the failed check.
    assert_eq!(window.commands.last(), Some(&strings(&["keys", "Enter"])));
}

#[test]
fn a_missing_tooltip_fails_the_hover_step() {
    let mut window = FakeControl::new(Faults {
        no_tooltip: true,
        ..Faults::default()
    });
    let outcome = smoke_on(&mut window, &mut Recorded::default());

    assert_eq!(outcome.results.len(), 2);
    assert!(!outcome.results[1].ok);
    assert!(outcome.results[1]
        .error
        .as_deref()
        .unwrap_or_default()
        .contains(smoke::SETTINGS_TOOLTIP));
}

#[test]
fn an_answer_that_comes_before_the_next_controls_tooltip_fails_the_hover_step() {
    let mut window = FakeControl::new(Faults {
        idle_before_the_next_tooltip: true,
        ..Faults::default()
    });
    let outcome = smoke_on(&mut window, &mut Recorded::default());

    assert_eq!(outcome.results.len(), 2);
    assert!(!outcome.results[1].ok);
    assert!(outcome.results[1]
        .error
        .as_deref()
        .unwrap_or_default()
        .contains("Minimize window"));
    assert_eq!(
        window.commands.last(),
        Some(&strings(&["move", smoke::MINIMIZE_BUTTON]))
    );
}

fn failing_step(_: &mut Cx<'_>) -> Check {
    Err("the step's error".to_owned())
}

fn panicking_step(_: &mut Cx<'_>) -> Check {
    panic!("a value the step relied on");
}

fn passing_step(_: &mut Cx<'_>) -> Check {
    Ok(())
}

#[test]
fn evidence_that_cannot_be_taken_never_hides_the_steps_own_error() {
    let steps = [Step {
        name: "fails",
        run: failing_step,
    }];
    let mut window = FakeControl::new(Faults::default());
    let mut hooks = Recorded {
        evidence_answer: Some(Err("the controller is gone".to_owned())),
        ..Recorded::default()
    };
    let mut cx = Cx::new(&mut window, "x", Path::new("/e"), Path::new("/"));

    let outcome = run_steps(&steps, &mut cx, &mut hooks);

    assert!(!outcome.ok);
    assert_eq!(
        outcome.results[0].error.as_deref(),
        Some("the step's error")
    );
    assert_eq!(
        outcome.results[0].evidence_error.as_deref(),
        Some("the controller is gone")
    );
    assert_eq!(
        format_result(&outcome.results[0], 0),
        "not ok 1 - fails (0 ms)\n  # the step's error\n  # no evidence: the controller is gone"
    );
}

#[test]
fn a_panic_in_a_step_fails_the_step_with_evidence_and_the_run_goes_on() {
    let steps = [
        Step {
            name: "panics",
            run: panicking_step,
        },
        Step {
            name: "later",
            run: passing_step,
        },
    ];
    let mut window = FakeControl::new(Faults::default());
    let mut hooks = Recorded::default();
    let mut cx = Cx::new(&mut window, "x", Path::new("/e"), Path::new("/"));

    let outcome = run_steps(&steps, &mut cx, &mut hooks);

    assert!(!outcome.ok);
    let error = outcome.results[0].error.as_deref().unwrap_or_default();
    assert!(
        error.starts_with("the step panicked: a value the step relied on"),
        "{error}"
    );
    assert_eq!(hooks.evidence.len(), 1);
    assert_eq!(outcome.skipped, ["later"]);
}

#[test]
fn a_result_is_one_line_and_a_failure_names_its_error_and_evidence() {
    let ok = StepRecord {
        name: "opens".to_owned(),
        ok: true,
        ms: 12,
        ..StepRecord::default()
    };
    assert_eq!(format_result(&ok, 3), "ok 4 - opens (12 ms)");
    let failed = StepRecord {
        name: "opens".to_owned(),
        ms: 7,
        error: Some("first\nsecond".to_owned()),
        evidence: Some("artifacts/x".to_owned()),
        ..StepRecord::default()
    };
    assert_eq!(
        format_result(&failed, 0),
        "not ok 1 - opens (7 ms)\n  # first\n  # second\n  # evidence: artifacts/x"
    );
}

#[test]
fn evidence_files_are_named_by_the_spec_the_steps_place_and_words() {
    assert_eq!(
        evidence_stem(0, "opens", Some("library-edits")).as_deref(),
        Ok("failed-library-edits-01-opens")
    );
    assert_eq!(
        evidence_stem(-1, "scenario smoke", Some("smoke")).as_deref(),
        Ok("failed-smoke-00-scenario-smoke")
    );
    assert!(evidence_stem(0, "opens", Some("../x"))
        .expect_err("refused")
        .starts_with("Invalid spec name"));
    assert_eq!(
        evidence_stem(2, "a search changes the result count", None).as_deref(),
        Ok("failed-03-a-search-changes-the-result-count")
    );
    assert_eq!(
        evidence_stem(0, "Ctrl+A / ../../etc", None).as_deref(),
        Ok("failed-01-ctrl-a-etc")
    );
    assert_eq!(
        evidence_stem(11, "!!!", None).as_deref(),
        Ok("failed-12-step")
    );
    assert!(
        evidence_stem(0, &"x".repeat(200), None)
            .expect("stem")
            .len()
            <= 70
    );
    for (index, step) in smoke::SMOKE.steps.iter().enumerate() {
        let stem = evidence_stem(index as i64, step.name, None).expect("stem");
        let rest = stem.strip_prefix("failed-").expect("prefix");
        assert!(
            rest.as_bytes()[..2].iter().all(u8::is_ascii_digit) && rest.as_bytes()[2] == b'-',
            "{stem}"
        );
        assert!(
            rest[3..]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "{stem}"
        );
    }
}

// Specs, their selection and the runner over several of them.

/// A spec of the tests: its steps live as long as the test binary.
fn spec(
    name: &'static str,
    tier: Tier,
    scenario: &'static str,
    steps: &'static [Step],
) -> &'static Spec {
    Box::leak(Box::new(Spec {
        name,
        tier,
        scenario,
        steps,
    }))
}

const ONE: &[Step] = &[Step {
    name: "one",
    run: passing_step,
}];

#[test]
fn every_spec_is_valid_starts_from_a_scenario_of_both_catalogues_and_smoke_comes_first() {
    let catalogue = load_catalogue().expect("catalogue");
    let specs = specs::specs().expect("valid specs");
    assert_eq!(specs[0].name, "smoke");
    assert_eq!(specs[0].tier, Tier::Core);
    assert_eq!(specs[0].scenario, smoke::E2E_SCENARIO);
    let mut names = BTreeSet::new();
    for each in &specs {
        assert!(names.insert(each.name), "{} twice", each.name);
        require_scenario(&catalogue, each.scenario).expect("a scenario of the driver's catalogue");
        assert!(
            media_tagger_client::scenario::find(each.scenario).is_some(),
            "{}: {} is not a scenario of the application",
            each.name,
            each.scenario
        );
    }
}

/// The lines of `--list` of every registered spec are the JavaScript runner's lines of that
/// spec, recorded before the port (`tests/xtask/golden/e2e-list.txt` for the default tiers,
/// `e2e-list-scale.txt` for the scale tier).
#[test]
fn the_list_of_each_spec_is_the_one_the_javascript_runner_printed() {
    let golden = include_str!("../../tests/xtask/golden/e2e-list.txt");
    let scale = include_str!("../../tests/xtask/golden/e2e-list-scale.txt");
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for line in golden.lines().chain(scale.lines()) {
        if line.starts_with("  ") {
            blocks.last_mut().expect("a spec line first").push(line);
        } else {
            blocks.push(vec![line]);
        }
    }
    for each in specs::specs().expect("specs") {
        let lines = list_lines(&[each]);
        let block = blocks
            .iter()
            .find(|block| block[0].split(' ').next() == Some(each.name))
            .unwrap_or_else(|| panic!("{} is not in the recorded list", each.name));
        assert_eq!(lines, *block, "{}", each.name);
    }
    let order: Vec<&str> = blocks
        .iter()
        .map(|block| block[0].split(' ').next().unwrap_or_default())
        .collect();
    let mut ordered: Vec<&'static Spec> = order
        .iter()
        .map(|name| {
            let tier = blocks
                .iter()
                .find(|b| b[0].starts_with(&format!("{name} ")))
                .expect("block")[0]
                .split(' ')
                .nth(1)
                .and_then(Tier::parse)
                .expect("tier");
            spec(
                Box::leak(name.to_string().into_boxed_str()),
                tier,
                "gallery-default",
                ONE,
            )
        })
        .collect();
    ordered.reverse();
    order_specs(&mut ordered);
    assert_eq!(
        ordered.iter().map(|each| each.name).collect::<Vec<_>>(),
        order
    );
}

/// The plan's table (spec-e2e-runner §6.2): eleven specs, 68 steps, 56 of them in the nine specs
/// of the core tier, six in video and six in scale (testing.md counts the first two: 62).
#[test]
fn the_registry_holds_eleven_specs_and_sixty_eight_steps_in_three_tiers() {
    let specs = specs::specs().expect("specs");
    assert_eq!(specs.len(), 11);
    let steps = |tier: Tier| -> (usize, usize) {
        let of_tier: Vec<_> = specs.iter().filter(|spec| spec.tier == tier).collect();
        (
            of_tier.len(),
            of_tier.iter().map(|spec| spec.steps.len()).sum(),
        )
    };
    assert_eq!(steps(Tier::Core), (9, 56));
    assert_eq!(steps(Tier::Video), (1, 6));
    assert_eq!(steps(Tier::Scale), (1, 6));
}

fn twice(_: &mut Cx<'_>) -> Check {
    Ok(())
}

#[test]
fn a_spec_is_refused_for_a_wrong_name_scenario_or_steps() {
    assert_eq!(
        validate_spec(spec("a", Tier::Core, "gallery-default", ONE)),
        Ok(())
    );
    assert!(
        validate_spec(spec("A b", Tier::Core, "gallery-default", ONE))
            .expect_err("name")
            .starts_with("Invalid spec name")
    );
    assert!(validate_spec(spec("a", Tier::Core, "../x", ONE))
        .expect_err("scenario")
        .contains("scenario id"));
    assert_eq!(
        validate_spec(spec("a", Tier::Core, "gallery-default", &[])),
        Err("spec a: steps must be a non-empty array".to_owned())
    );
    assert_eq!(
        validate_spec(spec(
            "a",
            Tier::Core,
            "gallery-default",
            &[Step {
                name: " ",
                run: twice
            }]
        )),
        Err("spec a: every step has a name and a run function".to_owned())
    );
    assert_eq!(
        validate_spec(spec(
            "a",
            Tier::Core,
            "gallery-default",
            &[
                Step {
                    name: "s",
                    run: twice
                },
                Step {
                    name: "s",
                    run: twice
                }
            ]
        )),
        Err("spec a: the step \"s\" is there twice".to_owned())
    );
}

#[test]
fn specs_are_ordered_by_tier_with_smoke_first() {
    let mut specs = vec![
        spec("zeta", Tier::Scale, "gallery-default", ONE),
        spec("video", Tier::Video, "gallery-default", ONE),
        spec("groups", Tier::Core, "gallery-default", ONE),
        spec("smoke", Tier::Core, "gallery-default", ONE),
    ];
    order_specs(&mut specs);
    assert_eq!(
        specs.iter().map(|each| each.name).collect::<Vec<_>>(),
        ["smoke", "groups", "video", "zeta"]
    );
}

#[test]
fn the_default_runs_core_and_video_gates_skip_with_a_reason_and_an_explicit_choice_that_cannot_run_is_refused(
) {
    let specs = vec![
        spec("smoke", Tier::Core, "gallery-default", ONE),
        spec("groups", Tier::Core, "gallery-default", ONE),
        spec("video", Tier::Video, "lightbox-video", ONE),
        spec("scale", Tier::Scale, "gallery-default", ONE),
    ];
    let names = |list: &[&Spec]| list.iter().map(|each| each.name).collect::<Vec<_>>();
    let skipped = |list: &[(&'static Spec, String)]| {
        list.iter().map(|(each, _)| each.name).collect::<Vec<_>>()
    };
    let everything = Some(Gates {
        libmpv: true,
        scale: true,
    });
    let nothing = Some(Gates {
        libmpv: false,
        scale: false,
    });
    let options = |tier: Option<TierChoice>, chosen: &[&str]| Options {
        list: false,
        tier,
        specs: strings(chosen),
    };

    let all = select_specs(&specs, &options(None, &[]), everything).expect("selection");
    assert_eq!(names(&all.run), ["smoke", "groups", "video"]);
    let bare = select_specs(&specs, &options(None, &[]), nothing).expect("selection");
    assert_eq!(names(&bare.run), ["smoke", "groups"]);
    assert_eq!(skipped(&bare.skipped), ["video"]);
    assert!(bare.skipped[0].1.contains("libmpv was not found"));
    assert_eq!(bare.refused, None);

    let tier_all =
        select_specs(&specs, &options(Some(TierChoice::All), &[]), everything).expect("selection");
    assert_eq!(names(&tier_all.run), names(&specs));
    let tier_all =
        select_specs(&specs, &options(Some(TierChoice::All), &[]), nothing).expect("selection");
    assert_eq!(skipped(&tier_all.skipped), ["video", "scale"]);
    assert!(tier_all.skipped[1]
        .1
        .contains("MEDIATAGGER_E2E_SCALE=1 is not set"));
    assert_eq!(tier_all.refused, None);

    let video = select_specs(
        &specs,
        &options(Some(TierChoice::One(Tier::Video)), &[]),
        nothing,
    )
    .expect("selection");
    assert!(video
        .refused
        .as_deref()
        .unwrap_or_default()
        .contains("libmpv"));
    let scale = select_specs(&specs, &options(None, &["scale"]), nothing).expect("selection");
    assert!(scale
        .refused
        .as_deref()
        .unwrap_or_default()
        .contains("MEDIATAGGER_E2E_SCALE"));
    assert_eq!(
        scale.refused.as_deref(),
        Some("nothing of the chosen specs can run here: MEDIATAGGER_E2E_SCALE=1 is not set")
    );
    let chosen =
        select_specs(&specs, &options(None, &["video", "smoke"]), everything).expect("selection");
    assert_eq!(names(&chosen.run), ["smoke", "video"]);
    assert_eq!(
        select_specs(&specs, &options(None, &["nope"]), everything).expect_err("unknown"),
        "Unknown spec \"nope\"; the specs are smoke, groups, video, scale"
    );
    // --list shows the choice without the gates.
    let listed =
        select_specs(&specs, &options(Some(TierChoice::All), &[]), None).expect("selection");
    assert_eq!(names(&listed.run), names(&specs));
    assert_eq!(
        list_lines(&[specs[0]]),
        ["smoke core gallery-default", "  1 one"]
    );
}

#[test]
fn libmpv_is_found_in_ldconfigs_cache_or_in_the_usual_files() {
    assert!(libmpv_listed(
        "\tlibmpv.so.2 (libc6,x86-64) => /usr/lib/libmpv.so.2\n"
    ));
    assert!(libmpv_listed(
        "\tlibmpv.so (libc6,x86-64) => /usr/lib/libmpv.so\n"
    ));
    assert!(!libmpv_listed(
        "\tlibmpvx.so.1 (libc6) => /x\n\tlibc.so.6 (libc6) => /y\n"
    ));
    assert!(libmpv_listed("x\n libmpv.so.2.1 (libc6)"));
    assert!(!libmpv_listed("libmpv.so.2x (libc6)"));
    assert!(libmpv_listed("libmpv.so\n"));
    let listed = || Some("\tlibmpv.so.2 (libc6,x86-64) => /usr/lib/libmpv.so.2\n".to_owned());
    let empty = || Some("\tlibc.so.6 (libc6) => /usr/lib/libc.so.6\n".to_owned());
    let nowhere = |_: &Path| false;
    assert!(find_libmpv(&mut |_| listed(), &nowhere));
    assert!(!find_libmpv(&mut |_| empty(), &nowhere));
    assert!(!find_libmpv(&mut |_| None, &nowhere));
    assert!(find_libmpv(&mut |_| None, &|file: &Path| file
        == Path::new("/usr/lib64/libmpv.so.2")));
    // The first ldconfig that runs decides the cache; the others are not asked.
    let mut asked = Vec::new();
    assert!(!find_libmpv(
        &mut |program| {
            asked.push(program.to_owned());
            (program == "/sbin/ldconfig").then(empty).flatten()
        },
        &nowhere
    ));
    assert_eq!(asked, ["ldconfig", "/sbin/ldconfig"]);
}

/// A session that records the commands and fails the switch to one scenario.
#[derive(Default)]
struct Recording {
    sent: Vec<Vec<String>>,
}

impl Control for Recording {
    fn command(&mut self, name: &str, args: &[String]) -> Result<Value, String> {
        let mut sent = vec![name.to_owned()];
        sent.extend(args.iter().cloned());
        self.sent.push(sent);
        if name == "scenario" && args[0] == "broken-scenario" {
            return Err("no such state".to_owned());
        }
        Ok(json!({}))
    }
}

thread_local! {
    static CONTEXTS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn noted(cx: &mut Cx<'_>) -> Check {
    CONTEXTS.with(|contexts| contexts.borrow_mut().push(cx.spec.clone()));
    cx.cmd("probe", &[])?;
    Ok(())
}

fn noted_and_failed(cx: &mut Cx<'_>) -> Check {
    noted(cx)?;
    Err("b failed".to_owned())
}

/// The hooks of a run over several specs, recorded.
#[derive(Default)]
struct RunRecorded {
    reported: Vec<(usize, String, String, bool)>,
    evidence: Vec<(String, i64, String)>,
    announced: Vec<String>,
}

impl Hooks for RunRecorded {
    fn now(&mut self) -> u64 {
        0
    }

    fn announce(&mut self, spec: &Spec) {
        self.announced.push(spec.name.to_owned());
    }

    fn report(&mut self, result: &StepRecord, number: usize) {
        self.reported.push((
            number,
            result.spec.clone().unwrap_or_default(),
            result.name.clone(),
            result.ok,
        ));
    }

    fn evidence(
        &mut self,
        _control: &mut dyn Control,
        spec: &str,
        index: i64,
        step: &str,
        _error: &str,
    ) -> Result<Option<String>, String> {
        self.evidence
            .push((spec.to_owned(), index, step.to_owned()));
        Ok(Some("evidence".to_owned()))
    }
}

#[test]
fn the_runner_switches_scenarios_between_specs_continues_after_a_failure_and_fails_the_run() {
    CONTEXTS.with(|contexts| contexts.borrow_mut().clear());
    let specs = [
        spec(
            "first",
            Tier::Core,
            "gallery-default",
            &[
                Step {
                    name: "a",
                    run: noted,
                },
                Step {
                    name: "b",
                    run: noted_and_failed,
                },
                Step {
                    name: "c",
                    run: noted,
                },
            ],
        ),
        spec(
            "second",
            Tier::Core,
            "broken-scenario",
            &[Step {
                name: "d",
                run: noted,
            }],
        ),
        spec(
            "third",
            Tier::Core,
            "gallery-default",
            &[Step {
                name: "e",
                run: noted,
            }],
        ),
    ];
    let mut session = Recording::default();
    let mut hooks = RunRecorded::default();

    let outcome = run_specs(
        &specs,
        &mut session,
        Path::new("/"),
        Path::new("/e"),
        Some("gallery-default"),
        &mut hooks,
    );

    assert!(!outcome.ok);
    assert_eq!(outcome.failed, ["first", "second"]);
    assert_eq!(outcome.passed, 2);
    assert_eq!(outcome.total, 5);
    assert_eq!(outcome.outcomes[0].skipped, ["c"]);
    assert_eq!(outcome.outcomes[1].skipped, ["d"]);
    assert_eq!(
        hooks.evidence,
        [
            ("first".to_owned(), 1, "b".to_owned()),
            (
                "second".to_owned(),
                -1,
                "scenario broken-scenario".to_owned()
            )
        ]
    );
    let reported: Vec<(usize, &str, &str, bool)> = hooks
        .reported
        .iter()
        .map(|(n, s, name, ok)| (*n, s.as_str(), name.as_str(), *ok))
        .collect();
    assert_eq!(
        reported,
        [
            (0, "first", "a", true),
            (1, "first", "b", false),
            (3, "second", "scenario broken-scenario", false),
            (4, "third", "e", true)
        ]
    );
    assert_eq!(hooks.announced, ["first", "second", "third"]);
    // The session started in the first spec's scenario; each later spec switches.
    let switches: Vec<&Vec<String>> = session
        .sent
        .iter()
        .filter(|sent| sent[0] == "scenario")
        .collect();
    assert_eq!(
        switches,
        [
            &strings(&["scenario", "broken-scenario"]),
            &strings(&["scenario", "gallery-default"])
        ]
    );
    assert_eq!(
        CONTEXTS.with(|contexts| contexts.borrow().clone()),
        ["first", "first", "third"]
    );
    let third = StepRecord {
        spec: Some("third".to_owned()),
        name: "e".to_owned(),
        ok: true,
        ms: 3,
        ..StepRecord::default()
    };
    assert_eq!(format_result(&third, 4), "ok 5 - third: e (3 ms)");
}

#[test]
fn a_run_whose_specs_all_pass_is_ok_and_the_first_spec_switches_when_the_session_started_elsewhere()
{
    let mut session = Recording::default();
    let outcome = run_specs(
        &[spec("smoke", Tier::Core, "gallery-default", ONE)],
        &mut session,
        Path::new("/"),
        Path::new("/e"),
        Some("settings-scan"),
        &mut RunRecorded::default(),
    );
    assert!(outcome.ok);
    assert!(outcome.failed.is_empty());
    assert_eq!(session.sent, [strings(&["scenario", "gallery-default"])]);
}

#[test]
fn each_spec_gets_a_state_of_its_own_that_starts_empty() {
    fn count(cx: &mut Cx<'_>) -> Check {
        *cx.state::<u32>() += 1;
        CONTEXTS.with(|contexts| contexts.borrow_mut().push(cx.state::<u32>().to_string()));
        Ok(())
    }
    CONTEXTS.with(|contexts| contexts.borrow_mut().clear());
    let steps: &'static [Step] = &[
        Step {
            name: "one",
            run: count,
        },
        Step {
            name: "two",
            run: count,
        },
    ];
    let mut session = Recording::default();
    run_specs(
        &[
            spec("first", Tier::Core, "gallery-default", steps),
            spec("second", Tier::Core, "gallery-default", steps),
        ],
        &mut session,
        Path::new("/"),
        Path::new("/e"),
        Some("gallery-default"),
        &mut RunRecorded::default(),
    );
    assert_eq!(
        CONTEXTS.with(|contexts| contexts.borrow().clone()),
        ["1", "2", "1", "2"]
    );
}

#[test]
fn a_run_of_the_scale_tier_alone_starts_a_measurement_session() {
    let core = spec("smoke", Tier::Core, "gallery-default", &[]);
    let scale = spec("scale", Tier::Scale, "gallery-default", &[]);
    let scale_elsewhere = spec("scale", Tier::Scale, "shell-empty", &[]);
    assert_eq!(
        session_start_arguments(&[core]),
        Ok(strings(&["--scenario", "gallery-default"]))
    );
    let mut measured = strings(&["--scenario", "gallery-default"]);
    measured.extend(strings(&SCALE_START_OPTIONS));
    assert_eq!(session_start_arguments(&[scale]), Ok(measured));
    assert_eq!(
        session_start_arguments(&[core, scale_elsewhere]),
        Ok(strings(&["--scenario", "gallery-default"]))
    );
    assert_eq!(
        session_start_arguments(&[]),
        Err("A run without specs starts no session".to_owned())
    );
    assert_eq!(
        SCALE_START_OPTIONS,
        ["--release", "--frame-log", "--launch-timeout", "120000"]
    );
}

// The launcher.

#[test]
fn the_session_is_read_from_a_controllers_build_and_ready_lines() {
    let id = "a".repeat(32);
    assert_eq!(
        parse_controller_line(&format!("BUILD {id}; output: /synthetic/process.log")),
        Some(ControllerLine::Build(id.clone()))
    );
    assert_eq!(
        parse_controller_line(&format!(
            "READY {{\"id\":\"{id}\",\"title\":\"Tagrove E2E\"}}"
        )),
        Some(ControllerLine::Ready(
            id.clone(),
            json!({"id": id, "title": "Tagrove E2E"})
        ))
    );
    assert_eq!(
        parse_controller_line(&format!("READY {{\"id\":\"{id}\"}}  ")),
        Some(ControllerLine::Ready(id.clone(), json!({"id": id})))
    );
    for line in [
        String::new(),
        "READY".to_owned(),
        "READY {}".to_owned(),
        "READY {\"id\":\"../x\"}".to_owned(),
        "READY {broken".to_owned(),
        format!("BUILD {id}"),
        "building".to_owned(),
    ] {
        assert_eq!(parse_controller_line(&line), None, "{line}");
    }
}

#[test]
fn a_wait_reports_whether_it_settled_in_time() {
    assert_eq!(settles_within(&mut || Ok(true), 60_000), Ok(true));
    let started = std::time::Instant::now();
    assert_eq!(settles_within(&mut || Ok(false), 10), Ok(false));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(
        settles_within(&mut || Err("broken".to_owned()), 60_000),
        Err("broken".to_owned())
    );
    let calls = Cell::new(0);
    assert_eq!(
        settles_within(
            &mut || {
                calls.set(calls.get() + 1);
                Ok(calls.get() == 3)
            },
            60_000
        ),
        Ok(true)
    );
}

// The answers as a spec reads them.

#[test]
fn a_path_that_is_not_there_is_null_and_numbers_compare_as_doubles() {
    let snapshot = Snap(json!({"lightbox": null, "a": {"b": [1, {"c": 2.0}]}, "n": 7}));
    assert_eq!(snapshot.at("lightbox.fileName"), &Value::Null);
    assert_eq!(snapshot.at("missing.deeper"), &Value::Null);
    assert_eq!(snapshot.at("a.b.1.c"), &json!(2.0));
    assert_eq!(snapshot.at("a.b.5"), &Value::Null);
    assert_eq!(at(&json!(3), "x"), &Value::Null);
    assert_eq!(snapshot.i64("a.b.1.c"), Some(2));
    assert!(json_eq(&json!(7), &json!(7.0)));
    assert!(json_eq(
        &json!({"a": [1, 2.0], "b": null}),
        &json!({"b": null, "a": [1.0, 2]})
    ));
    assert!(!json_eq(&json!({"a": 1}), &json!({"a": 1, "b": null})));
    assert!(!json_eq(&json!(null), &json!(false)));
}

fn checked(actual: Value, expected: Value) -> Check {
    super::snap::check_eq!(actual, (expected), "what");
    Ok(())
}

fn closed(actual: f64) -> Check {
    check_close!(actual, 10, 0.5, "the time");
    Ok(())
}

#[test]
fn a_failed_check_returns_both_values_as_javascript_prints_them() {
    assert_eq!(checked(json!(7.0), json!(7)), Ok(()));
    assert_eq!(checked(json!(7), json!(0)), Err("what: 7 !== 0".to_owned()));
    assert_eq!(
        checked(json!(null), json!("Open settings")),
        Err("what: null !== \"Open settings\"".to_owned())
    );
    assert_eq!(closed(10.4), Ok(()));
    assert_eq!(
        closed(11.0),
        Err("the time: 11 is not within 0.5 of 10".to_owned())
    );
}

// The evidence of a failed step.

/// A session for the evidence: a screenshot file, the process log and a snapshot, or errors.
struct EvidenceSession {
    shot: Option<std::path::PathBuf>,
    fail: bool,
}

impl Control for EvidenceSession {
    fn command(&mut self, name: &str, _args: &[String]) -> Result<Value, String> {
        if self.fail {
            return Err(format!("gpui {name}  failed: the controller is gone"));
        }
        Ok(match name {
            "screenshot" => {
                json!({"file": self.shot.as_ref().map(|shot| shot.display().to_string())})
            }
            "logs" => json!({"process": "the log\n", "evidence": "/x"}),
            "probe" => json!({"idle": true, "snapshot": {"view": "gallery"}}),
            other => panic!("{other} is not asked for evidence"),
        })
    }
}

#[test]
fn the_evidence_of_a_failed_step_is_the_screenshot_the_log_and_the_notes_beside_the_session() {
    let root = tempfile::tempdir().expect("temporary directory");
    let directory = root
        .path()
        .join("artifacts/gpui-control")
        .join("a".repeat(32));
    std::fs::create_dir_all(&directory).expect("evidence folder");
    let shot = root.path().join("shot.png");
    std::fs::write(&shot, b"PNG").expect("screenshot");
    let stem = format!(
        "artifacts/gpui-control/{}/failed-smoke-03-a-search-changes",
        "a".repeat(32)
    );

    let mut session = EvidenceSession {
        shot: Some(shot),
        fail: false,
    };
    let place = super::evidence::take_evidence(
        &mut session,
        root.path(),
        &directory,
        "smoke",
        2,
        "a search changes",
        "7 !== 0",
    );

    assert_eq!(place, Ok(format!("{stem}.{{png,log,json}}")));
    let read = |extension: &str| {
        std::fs::read_to_string(root.path().join(format!("{stem}{extension}"))).expect("a file")
    };
    assert_eq!(read(".png"), "PNG");
    assert_eq!(read(".log"), "the log\n");
    assert_eq!(
        read(".json"),
        "{\n  \"spec\": \"smoke\",\n  \"step\": \"a search changes\",\n  \"error\": \"7 !== 0\",\n  \"snapshot\": {\n    \"view\": \"gallery\"\n  }\n}\n"
    );

    let mut gone = EvidenceSession {
        shot: None,
        fail: true,
    };
    let place = super::evidence::take_evidence(
        &mut gone,
        root.path(),
        &directory,
        "smoke",
        -1,
        "scenario x",
        "no such state",
    );
    let stem = format!(
        "artifacts/gpui-control/{}/failed-smoke-00-scenario-x",
        "a".repeat(32)
    );
    assert_eq!(place, Ok(format!("{stem}.{{png,log,json}}")));
    assert!(!root.path().join(format!("{stem}.png")).exists());
    assert!(!root.path().join(format!("{stem}.log")).exists());
    let notes: Value =
        serde_json::from_str(&read_file(&root.path().join(format!("{stem}.json")))).expect("json");
    let keys: Vec<&String> = notes.as_object().expect("an object").keys().collect();
    assert_eq!(
        keys,
        [
            "spec",
            "step",
            "error",
            "screenshotError",
            "logsError",
            "snapshot"
        ]
    );
    assert_eq!(
        notes["screenshotError"],
        "gpui screenshot  failed: the controller is gone"
    );
    assert_eq!(notes["snapshot"], Value::Null);
}

fn read_file(path: &Path) -> String {
    std::fs::read_to_string(path).expect("read")
}

// The launcher, with a stand-in for the daemon.

const ID: &str = "0123456789abcdef0123456789abcdef";

/// A directory with an executable stand-in for xtask: `body` runs as `sh` with the arguments
/// of `gpui:control start`, which it records in `args`.
fn stand_in_daemon(body: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().expect("temporary directory");
    let binary = directory.path().join("xtask");
    std::fs::write(&binary, format!("#!/bin/sh\necho \"$@\" > args\n{body}\n")).expect("write");
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    (directory, binary)
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_daemon_that_ends_before_ready_is_named_with_its_code_and_last_errors() {
    let (directory, binary) =
        stand_in_daemon("for n in 1 2 3 4 5 6; do echo \"line $n\" >&2; done\nexit 3");
    let controller = super::launcher::Controller::new(
        directory.path(),
        &binary,
        strings(&["--scenario", "gallery-default"]),
    );

    let error = controller.start().expect_err("no READY");

    assert_eq!(
        error,
        "gpui start ended before READY (3): line 2 | line 3 | line 4 | line 5 | line 6"
    );
    assert_eq!(
        read_file(&directory.path().join("args")),
        "gpui:control start --exit-with-stdin --scenario gallery-default\n"
    );
    assert_eq!(controller.stop(), Ok(()));
}

/// The stand-in of a ready daemon: `eof` once its standard input ends, `terminated` on
/// SIGTERM.
fn ready_daemon() -> (tempfile::TempDir, std::path::PathBuf) {
    stand_in_daemon(&format!(
        "echo $$ > pid\necho \"BUILD {ID}; output: process.log\"\necho 'READY {{\"id\":\"{ID}\",\"evidence\":\"/synthetic\"}}'\nexec 3<&0\n( cat <&3 > /dev/null; echo eof > eof ) &\nsleep 30 &\nsleeper=$!\ntrap 'kill $sleeper; echo term > terminated; exit 143' TERM\nwait $sleeper"
    ))
}

#[test]
fn a_ready_daemon_keeps_its_standard_input_and_is_terminated_alone_when_stop_is_not_served() {
    assert_eq!(super::launcher::STOP_GRACE_MS, 5_000);
    let (directory, binary) = ready_daemon();
    let controller = super::launcher::Controller::new(directory.path(), &binary, Vec::new())
        .with_stop_grace_ms(150);

    let ready = controller.start().expect("READY");

    assert_eq!(ready, json!({"id": ID, "evidence": "/synthetic"}));
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert!(
        !directory.path().join("eof").exists(),
        "the daemon's standard input ended"
    );
    // No session.json answers `stop`: after the grace the daemon alone gets SIGTERM.
    let started = std::time::Instant::now();
    assert_eq!(controller.stop(), Ok(()));
    assert!(
        started.elapsed() >= std::time::Duration::from_millis(120),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(read_file(&directory.path().join("terminated")), "term\n");
    assert_eq!(
        controller.stop(),
        Ok(()),
        "a second stop is the first one's outcome"
    );
}

#[test]
fn the_daemons_standard_input_ends_with_the_controller() {
    let (directory, binary) = ready_daemon();
    let controller = super::launcher::Controller::new(directory.path(), &binary, Vec::new());
    controller.start().expect("READY");

    drop(controller);

    wait_until("the end of the standard input", || {
        directory.path().join("eof").exists()
    });
    // The stand-in itself still waits: end it as a stop would.
    let text = read_file(&directory.path().join("pid"));
    let pid: libc::pid_t = text
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("a pid: {text:?}"));
    // SAFETY: a signal to the stand-in this test started.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGTERM) }, 0);
    wait_until("the stand-in's end", || {
        directory.path().join("terminated").exists()
    });
}

fn disposition(signal: libc::c_int) -> libc::sighandler_t {
    // SAFETY: reads the current action of a signal into a zeroed struct.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &mut action);
        action.sa_sigaction
    }
}

// The JavaScript runner took its signals with `process.once`: the first one stops the session,
// a second one (Ctrl-C again while that stop hangs) ends the runner with the default action.
#[test]
fn the_first_signal_is_handled_once_and_restores_the_default_action_of_all_three() {
    let _guard = crate::SIGNAL_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (sender, receiver) = std::sync::mpsc::channel();
    on_signals(move |name, code| {
        let _ = sender.send((name, code));
    });
    for (signal, name, _) in SIGNAL_EXIT_CODES {
        assert_ne!(disposition(signal), libc::SIG_DFL, "{name} is handled");
    }
    // SAFETY: the handler installed above runs on this thread and only writes to its pipe.
    unsafe {
        libc::raise(libc::SIGHUP);
    }
    assert_eq!(
        receiver.recv_timeout(std::time::Duration::from_secs(10)),
        Ok(("SIGHUP", 129))
    );
    for (signal, name, _) in SIGNAL_EXIT_CODES {
        assert_eq!(
            disposition(signal),
            libc::SIG_DFL,
            "{name} is back to the default"
        );
    }
}
