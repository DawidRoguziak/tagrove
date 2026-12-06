use std::cell::Cell;

use serde_json::json;

use super::*;

// Port of the wait tests of gpui-input.test.js.

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn refused(args: &[&str]) {
    let error = parse_wait(&strings(args)).expect_err(&format!("wait {args:?}"));
    assert!(
        error.starts_with("Invalid control command or arguments"),
        "{args:?}: {error}"
    );
}

// gpui-input.test.js: "an input command is an error unless the application became idle".
#[test]
fn an_input_command_is_an_error_unless_the_application_became_idle() {
    let snapshot = json!({"view": "gallery"});
    assert_eq!(
        require_idle(
            &json!({"idle": true, "busy": [], "waitedMs": 33, "snapshot": snapshot}),
            "after click"
        ),
        Ok(json!({"idle": true, "waitedMs": 33, "snapshot": {"view": "gallery"}}))
    );
    assert_eq!(
        require_idle(
            &json!({"idle": false, "busy": ["backend", "drawing"], "waitedMs": 20_000, "snapshot": snapshot}),
            "after click"
        ),
        Err(
            "The application was not idle after click (waited 20000 ms); busy: backend, drawing."
                .to_owned()
        )
    );
    let error = require_idle(&json!({"idle": false, "waitedMs": 5}), "in time").expect_err("busy");
    assert!(error.ends_with("busy: unknown."), "{error}");
    // Only the boolean true is idle.
    assert!(require_idle(&json!({"idle": "yes"}), "x").is_err());
}

// gpui-input.test.js: "wait takes idle with a timeout, or a fact with its value".
#[test]
fn wait_takes_idle_with_a_timeout_or_a_fact_with_its_value() {
    assert_eq!(
        parse_wait(&strings(&["idle"])),
        Ok(Wait::Idle { timeout_ms: 20_000 })
    );
    assert_eq!(
        parse_wait(&strings(&["idle", "120000"])),
        Ok(Wait::Idle {
            timeout_ms: 120_000
        })
    );
    assert_eq!(
        parse_wait(&strings(&["library.results", "7"])),
        Ok(Wait::Fact {
            path: "library.results".to_owned(),
            expected: json!(7),
            timeout_ms: 15_000,
        })
    );
    let expected = |args: &[&str]| match parse_wait(&strings(args)).expect("a fact") {
        Wait::Fact { expected, .. } => expected,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        expected(&["tooltip", "Open settings"]),
        json!("Open settings")
    );
    assert_eq!(expected(&["tooltip", "null"]), json!(null));
    assert!(matches!(
        parse_wait(&strings(&["selection.mode", "true", "90000"])),
        Ok(Wait::Fact {
            timeout_ms: 90_000,
            ..
        })
    ));
    assert_eq!(
        expected(&["dialogs", "[\"lightbox\"]"]),
        json!(["lightbox"])
    );
    assert!(matches!(
        parse_wait(&strings(&["scrollbars.0.visible", "true"])),
        Ok(Wait::Fact { path, .. }) if path == "scrollbars.0.visible"
    ));
    assert_eq!(expected(&["search.text", "\"7\""]), json!("7"));

    refused(&["idle", "0"]);
    refused(&["idle", "120001"]);
    refused(&["idle", "10", "extra"]);
    refused(&["library.results"]);
    refused(&["library.results", "7", "90001"]);
    for path in [
        "",
        "library..results",
        ".library",
        "library.",
        "a b",
        "__proto__",
        "a.constructor",
        "a.prototype.b",
        "library[0]",
        "a.1234",
        "1a",
        "a.b1",
    ] {
        refused(&[path, "1"]);
    }
    assert!(crate::gpui_control::args::validate_command("wait", &strings(&["idle", "5"])).is_ok());
}

// gpui-input.test.js: "a fact is read by its path and never from a prototype".
#[test]
fn a_fact_is_read_by_its_path_and_never_from_a_prototype() {
    let snapshot = json!({
        "library": {"results": 7},
        "tooltip": null,
        "scrollbars": [{"visible": true}],
        "dialogs": []
    });
    let at = |path: &str| fact_at(&snapshot, path).map(std::borrow::Cow::into_owned);
    assert_eq!(at("library.results"), Some(json!(7)));
    assert_eq!(at("tooltip"), Some(json!(null)));
    assert_eq!(at("scrollbars.0.visible"), Some(json!(true)));
    assert_eq!(at("scrollbars.1.visible"), None);
    assert_eq!(at("library.missing"), None);
    assert_eq!(at("tooltip.length"), None);
    assert_eq!(at("dialogs.length"), Some(json!(0)));
    assert_eq!(at("library.toString"), None);
    assert_eq!(
        at("scrollbars.00.visible"),
        None,
        "an index is written canonically"
    );
    assert_eq!(fact_at(&json!(null), "view"), None);

    assert!(fact_equals(Some(&json!(7)), &json!(7)));
    assert!(!fact_equals(Some(&json!("7")), &json!(7)));
    assert!(fact_equals(Some(&json!(null)), &json!(null)));
    assert!(
        !fact_equals(None, &json!(null)),
        "a path that leads nowhere equals nothing"
    );
    assert!(fact_equals(
        Some(&json!(["lightbox"])),
        &json!(["lightbox"])
    ));
    // A number is its value: 1 and 1.0 are one number, and the order of keys does not count.
    assert!(fact_equals(Some(&json!(1)), &json!(1.0)));
    assert!(fact_equals(
        Some(&json!({"a": 1, "b": [2.0]})),
        &json!({"b": [2], "a": 1.0})
    ));
    assert!(!fact_equals(
        Some(&json!({"a": 1})),
        &json!({"a": 1, "b": 2})
    ));
    assert!(!fact_equals(Some(&json!([1, 2])), &json!([2, 1])));
}

/// A clock that moves only when somebody sleeps.
struct FakeClock {
    now: Cell<u64>,
    sleeps: std::cell::RefCell<Vec<u64>>,
}

impl crate::gpui_control::Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }

    fn sleep_ms(&self, ms: u64) {
        self.sleeps.borrow_mut().push(ms);
        self.now.set(self.now.get() + ms);
    }
}

// gpui-input.test.js: "waiting for a fact polls the snapshot on its own clock".
#[test]
fn waiting_for_a_fact_polls_the_snapshot_on_its_own_clock() {
    let clock = FakeClock {
        now: Cell::new(0),
        sleeps: Default::default(),
    };
    let results = [7, 7, 0];
    let probes = Cell::new(0_usize);
    let mut probe = || {
        probes.set(probes.get() + 1);
        let result = results[(probes.get() - 1).min(results.len() - 1)];
        Ok(json!({"snapshot": {"library": {"results": result}}}))
    };

    let found =
        wait_for_fact(&mut probe, "library.results", &json!(0), 1000, &clock).expect("found");

    assert_eq!(
        found,
        Found {
            path: "library.results".to_owned(),
            value: json!(0),
            waited_ms: 100,
            snapshot: json!({"library": {"results": 0}}),
        }
    );
    assert_eq!(*clock.sleeps.borrow(), [50, 50]);
    assert_eq!(probes.get(), 3);

    assert_eq!(
        wait_for_fact(&mut probe, "library.results", &json!(9), 120, &clock),
        Err("library.results did not become 9 within 120 ms; it is 0.".to_owned())
    );
    assert_eq!(
        wait_for_fact(
            &mut || Ok(json!({"snapshot": {}})),
            "missing",
            &json!(null),
            50,
            &clock
        ),
        Err("missing did not become null within 50 ms; it is null.".to_owned())
    );
    // A probe that fails ends the wait with its error.
    assert_eq!(
        wait_for_fact(
            &mut || Err("The application exited.".to_owned()),
            "a",
            &json!(1),
            50,
            &clock
        ),
        Err("The application exited.".to_owned())
    );
}
