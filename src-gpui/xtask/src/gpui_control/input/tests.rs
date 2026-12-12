use serde_json::{json, Value};

use super::*;
use crate::gpui_control::args::{
    validate_command, validate_request, COMMAND_ARITIES, INPUT_COMMANDS,
};

// The input driver of gpui:control without a display: what a command may look like, the
// xdotool command line built for it, and where input may go (ADR 0053). Port of
// gpui-input.test.js.

const GOLDEN: &str = include_str!("xdotool.golden.jsonl");

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn action(command: &str, args: &[&str]) -> Action {
    parse_input(command, &strings(args))
        .unwrap_or_else(|error| panic!("{command} {args:?}: {error}"))
}

fn line(command: &str, args: &[&str]) -> String {
    xdotool_arguments(&action(command, args), "2097153")
        .expect("window")
        .join(" ")
}

fn refused(command: &str, args: &[&str]) {
    let error = validate_command(command, &strings(args))
        .expect_err(&format!("{command} {args:?} must be refused"));
    assert!(
        error.starts_with("Invalid control command or arguments"),
        "{command} {args:?}: {error}"
    );
}

fn refused_with(command: &str, args: &[&str], pattern: &str) {
    let error = validate_command(command, &strings(args))
        .expect_err(&format!("{command} {args:?} must be refused"));
    assert!(error.contains(pattern), "{command} {args:?}: {error}");
}

fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

#[test]
fn every_input_command_is_a_documented_command_with_an_arity() {
    for command in INPUT_COMMANDS {
        assert!(
            COMMAND_ARITIES.iter().any(|(name, _, _)| *name == command),
            "{command}"
        );
    }
    let mut sorted = INPUT_COMMANDS;
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        [
            "click", "dblclick", "drag", "keys", "modclick", "move", "press", "release", "type",
            "wheel"
        ]
    );
}

#[test]
fn pointer_commands_take_window_pixels_of_the_1440x900_capture_and_nothing_outside_it() {
    assert_eq!(action("move", &["0", "0"]), Action::Move(at(0, 0)));
    assert_eq!(
        action(
            "move",
            &[
                &(SCREEN_WIDTH - 1).to_string(),
                &(SCREEN_HEIGHT - 1).to_string()
            ]
        ),
        Action::Move(at(1439, 899))
    );
    for args in [
        &["1440", "10"][..],
        &["10", "900"],
        &["-1", "10"],
        &["10.5", "10"],
        &["1e2", "10"],
        &["0x10", "10"],
        &[" 10", "10"],
        &["10", ""],
        &["ten", "10"],
        &["10"],
        &["10", "10", "10"],
    ] {
        refused("move", args);
    }
}

#[test]
fn a_click_takes_a_button_a_count_and_modifiers_in_any_order_each_once() {
    assert_eq!(
        action("click", &["10", "20"]),
        Action::Click {
            at: at(10, 20),
            button: 1,
            count: 1,
            modifiers: vec![],
        }
    );
    let full = Action::Click {
        at: at(10, 20),
        button: 3,
        count: 2,
        modifiers: vec!["ctrl", "shift"],
    };
    assert_eq!(
        action("click", &["10", "20", "right", "2", "Control+Shift"]),
        full
    );
    assert_eq!(
        action("click", &["10", "20", "Control+Shift", "right", "2"]),
        full
    );
    assert!(matches!(
        action("click", &["10", "20", "middle", "3", "Alt"]),
        Action::Click { button: 2, .. }
    ));
    for extra in [
        &["4"][..],
        &["0"],
        &["left", "right"],
        &["2", "3"],
        &["Shift", "Control"],
        &["Shift+Shift"],
        &["shift"],
        &["Meta"],
        &["Control+"],
        &["double"],
        &["1", "2", "left", "Shift"],
    ] {
        let mut args = vec!["10", "20"];
        args.extend(extra);
        refused("click", &args);
    }
}

#[test]
fn dblclick_and_modclick_are_clicks_with_a_count_and_with_modifiers() {
    assert_eq!(
        action("dblclick", &["5", "6"]),
        action("click", &["5", "6", "2"])
    );
    assert_eq!(
        action("dblclick", &["5", "6", "middle"]),
        action("click", &["5", "6", "2", "middle"])
    );
    assert_eq!(
        action("modclick", &["Shift", "5", "6"]),
        action("click", &["5", "6", "Shift"])
    );
    assert_eq!(
        action("modclick", &["Control+Shift", "5", "6", "right"]),
        action("click", &["5", "6", "Control+Shift", "right"])
    );
    refused("dblclick", &["5", "6", "2"]);
    refused("dblclick", &["5", "6", "left", "left"]);
    refused("modclick", &["5", "6", "Shift"]);
    refused("modclick", &["Ctrl", "5", "6"]);
    refused("modclick", &["Shift", "5", "6", "2"]);
}

#[test]
fn press_release_drag_wheel_keys_and_type_have_their_own_forms() {
    assert_eq!(
        action("press", &["5", "6", "right"]),
        Action::Press {
            at: at(5, 6),
            button: 3
        }
    );
    assert_eq!(action("release", &[]), Action::Release { button: 1 });
    assert_eq!(
        action("release", &["middle"]),
        Action::Release { button: 2 }
    );
    assert_eq!(
        action("drag", &["1", "2", "30", "40"]),
        Action::Drag {
            from: at(1, 2),
            to: at(30, 40),
            button: 1,
            modifiers: vec![],
            hold_ms: 200,
        }
    );
    assert!(matches!(
        action("drag", &["1", "2", "30", "40", "Control", "0", "right"]),
        Action::Drag {
            hold_ms: 0,
            button: 3,
            ..
        }
    ));
    assert!(matches!(
        action("drag", &["1", "2", "30", "40", "3000"]),
        Action::Drag { hold_ms: 3000, .. }
    ));
    assert_eq!(
        action("wheel", &["7", "8", "-3", "Control"]),
        Action::Wheel {
            at: at(7, 8),
            steps: -3,
            modifiers: vec!["ctrl"],
        }
    );
    assert_eq!(
        action("keys", &["Enter"]),
        Action::Keys(strings(&["Return"]))
    );
    assert_eq!(
        action("keys", &["Control", "Shift", "ArrowLeft"]),
        Action::Keys(strings(&["ctrl", "shift", "Left"]))
    );
    assert_eq!(action("keys", &["F5"]), Action::Keys(strings(&["F5"])));
    assert_eq!(
        action("type", &["cat -dog \"x y\""]),
        Action::Type("cat -dog \"x y\"".to_owned())
    );

    refused("press", &["5", "6", "up"]);
    refused("release", &["1"]);
    refused("release", &["left", "left"]);
    refused("drag", &["1", "2", "30"]);
    refused("drag", &["1", "2", "30", "40", "3001"]);
    refused("drag", &["1", "2", "30", "40", "100", "200"]);
    refused("drag", &["1", "2", "30", "1440"]);
    refused("wheel", &["7", "8", "0"]);
    refused("wheel", &["7", "8", "51"]);
    refused("wheel", &["7", "8", "1.5"]);
    refused("wheel", &["7", "8", "2", "ctrl"]);
    refused("keys", &[]);
    refused("keys", &["a", "b", "c", "d", "e", "f", "g"]);
    let long = "x".repeat(33);
    for key in [
        "", "a b", "a+b", "ctrl+a", "--window", "a;b", "$(id)", &long, "é",
    ] {
        refused("keys", &[key]);
    }
    let long = "x".repeat(257);
    for text in ["", "line\nbreak", "tab\there", "żółw", &long, "\u{1b}[A"] {
        refused("type", &[text]);
    }
    refused("type", &["a", "b"]);
}

#[test]
fn each_input_is_one_xdotool_call_on_the_sessions_window() {
    assert_eq!(
        line("move", &["100", "200"]),
        "mousemove --window 2097153 --sync 100 200"
    );
    assert_eq!(
        line("click", &["100", "200"]),
        "mousemove --window 2097153 --sync 100 200 click --repeat 1 --delay 5 1"
    );
    assert_eq!(
        line("click", &["100", "200", "right", "2", "Control+Shift"]),
        "keydown ctrl keydown shift mousemove --window 2097153 --sync 100 200 click --repeat 2 --delay 5 3 keyup shift keyup ctrl"
    );
    assert_eq!(
        line("dblclick", &["363", "227"]),
        "mousemove --window 2097153 --sync 363 227 click --repeat 2 --delay 5 1"
    );
    assert_eq!(
        line("modclick", &["Shift", "363", "227"]),
        "keydown shift mousemove --window 2097153 --sync 363 227 click --repeat 1 --delay 5 1 keyup shift"
    );
    assert_eq!(
        line("press", &["10", "20", "middle"]),
        "mousemove --window 2097153 --sync 10 20 mousedown 2"
    );
    assert_eq!(line("release", &[]), "mouseup 1");
    assert_eq!(
        line("wheel", &["720", "500", "3"]),
        "mousemove --window 2097153 --sync 720 500 click --repeat 3 --delay 5 5"
    );
    assert_eq!(
        line("wheel", &["720", "500", "-2", "Control"]),
        "keydown ctrl mousemove --window 2097153 --sync 720 500 click --repeat 2 --delay 5 4 keyup ctrl"
    );
    assert_eq!(line("keys", &["Escape"]), "key --delay 1 Escape");
    assert_eq!(line("keys", &["Control", "a"]), "key --delay 1 ctrl+a");
    // The text is one argument after "--", so it is never read as an option or split.
    assert_eq!(
        xdotool_arguments(&action("type", &["--window 7 -x"]), "9").expect("window"),
        strings(&["type", "--delay", "1", "--", "--window 7 -x"])
    );
}

#[test]
fn a_drag_presses_holds_passes_the_drag_threshold_and_releases_where_it_was_told() {
    let args = xdotool_arguments(
        &action("drag", &["100", "100", "300", "100", "Control", "150"]),
        "42",
    )
    .expect("window");
    assert_eq!(
        args[..11],
        strings(&[
            "keydown",
            "ctrl",
            "mousemove",
            "--window",
            "42",
            "--sync",
            "100",
            "100",
            "mousedown",
            "1",
            "sleep"
        ])[..]
    );
    assert_eq!(args[11], "0.150");
    assert_eq!(
        args[args.len() - 4..],
        strings(&["mouseup", "1", "keyup", "ctrl"])[..]
    );
    let path = drag_path(at(100, 100), at(300, 100), DRAG_STEPS);
    assert_eq!(
        path[0],
        at(106, 100),
        "the first move is 6 px towards the end"
    );
    assert_eq!(path[path.len() - 1], at(300, 100));
    assert_eq!(path.len(), 9);
    assert!(path.windows(2).all(|pair| pair[1].x > pair[0].x));
    // A drag that ends where it starts still moves, and never leaves the window.
    assert_eq!(
        drag_path(at(1439, 5), at(1439, 5), DRAG_STEPS)[0],
        at(1439, 5)
    );
    assert_eq!(
        args.iter()
            .filter(|argument| *argument == "mousemove")
            .count(),
        10
    );
}

#[test]
fn what_a_failed_call_may_have_left_pressed_is_released() {
    let release = |command: &str, args: &[&str]| release_arguments(&action(command, args));
    assert_eq!(
        release("click", &["1", "2", "Control+Shift", "right"]),
        strings(&["keyup", "shift", "keyup", "ctrl", "mouseup", "3"])
    );
    assert_eq!(
        release("drag", &["1", "2", "3", "4"]),
        strings(&["mouseup", "1"])
    );
    assert_eq!(
        release("keys", &["Control", "a"]),
        strings(&["keyup", "a", "keyup", "ctrl"])
    );
    assert_eq!(
        release("wheel", &["1", "2", "3", "Alt"]),
        strings(&["keyup", "alt"])
    );
    assert_eq!(release("move", &["1", "2"]), Vec::<String>::new());
    assert_eq!(release("type", &["abc"]), Vec::<String>::new());
}

#[test]
fn an_input_call_gets_time_for_its_own_pauses() {
    assert_eq!(input_budget_ms(&action("move", &["1", "2"])), 10_000);
    assert_eq!(
        input_budget_ms(&action("drag", &["1", "2", "3", "4", "3000"])),
        13_090
    );
    assert_eq!(
        input_budget_ms(&action("type", &[&"x".repeat(256)])),
        10_512
    );
}

#[test]
fn the_application_window_is_found_by_its_exact_title_and_named_by_one_numeric_id() {
    assert_eq!(
        window_search_arguments("Tagrove GPUI E2E"),
        strings(&["search", "--name", "^Tagrove GPUI E2E$"])
    );
    assert_eq!(
        window_search_arguments("A.B (C)"),
        strings(&["search", "--name", "^A\\.B \\(C\\)$"])
    );
    assert_eq!(
        window_search_arguments("a$b{1}|[x]\\"),
        strings(&["search", "--name", "^a\\$b\\{1\\}\\|\\[x\\]\\\\$"])
    );
    assert_eq!(parse_window_id("2097153\n"), Ok("2097153".to_owned()));
    assert_eq!(
        window_focus_arguments("2097153"),
        Ok(strings(&["windowfocus", "--sync", "2097153"]))
    );
    for output in ["", "1\n2\n", "0x200001", "window", "-5", "12345678901"] {
        let error = parse_window_id(output).expect_err(output);
        assert!(
            error.starts_with("Expected one application window"),
            "{output:?}: {error}"
        );
    }
    assert_eq!(
        parse_window_id("1\n2\n"),
        Err("Expected one application window, xdotool found [\"1\",\"2\"]".to_owned())
    );
    let error = xdotool_arguments(&action("move", &["1", "2"]), "--window").expect_err("id");
    assert!(error.contains("one application window"), "{error}");
}

#[test]
fn the_doctor_reports_the_xdotool_it_found() {
    assert_eq!(
        parse_xdotool_version("xdotool version 4.20260303.1\n"),
        Ok("4.20260303.1".to_owned())
    );
    for output in ["", "xdotool: command not found", "version 3"] {
        let error = parse_xdotool_version(output).expect_err(output);
        assert!(
            error.starts_with("Unexpected answer of xdotool version"),
            "{error}"
        );
    }
    // The first 80 characters of the answer are quoted.
    let error = parse_xdotool_version(&"x".repeat(100)).expect_err("long");
    assert_eq!(
        error,
        format!(
            "Unexpected answer of xdotool version: \"{}\"",
            "x".repeat(80)
        )
    );
}

#[test]
fn a_pointer_command_may_name_a_target_instead_of_a_point() {
    for name in [
        "tile:0",
        "tile:120000",
        "search-field",
        "settings-button",
        "bulk-toggle",
        "theme-card:light",
        "language-field",
        "settings-nav:import-export",
        "button:settings.scan.rescanAll",
        "field:lightbox-tag",
        "field:lightbox-tag-7",
        "control:tags-row-dana",
        "control:tags-row-dana-gallery",
        "control:tags-category-2-rename-field",
        "timeline-rail",
    ] {
        assert_eq!(parse_target_name(name), Ok(name.to_owned()));
        assert_eq!(parse_target_name(&format!("@{name}")), Ok(name.to_owned()));
    }
    let long = format!("button:{}", "a".repeat(160));
    for odd in [
        "",
        "@",
        "tile:",
        "tile:01",
        "tile:-1",
        "tile:1234567890",
        "Search-field",
        "theme-card:Dark",
        "settings-nav:../x",
        "button:a b",
        "field:Lightbox",
        "control:",
        "control:Tags-row",
        "lightbox:close",
        "@@tile:1",
        &long,
    ] {
        let error = parse_target_name(odd).expect_err(odd);
        assert!(
            error.contains("a target is tile:<index>"),
            "{odd:?}: {error}"
        );
    }

    assert_eq!(TARGET_COMMANDS, ["move", "click", "dblclick", "drag"]);
    let mut locate = |name: &str| match name {
        "search-field" => at(700, 40),
        "tile:0" => at(100, 200),
        other => panic!("unexpected target {other}"),
    };
    let names =
        |command: &str, args: &[&str]| target_names(command, &strings(args)).expect("names");
    assert_eq!(
        names("click", &["@search-field", "right"]),
        ["search-field"]
    );
    let expand = |command: &str, args: &[&str], at: &mut dyn FnMut(&str) -> Point| {
        expand_targets(command, &strings(args), at).expect("expansion")
    };
    assert_eq!(
        expand("click", &["@search-field", "right", "2"], &mut locate),
        ["700", "40", "right", "2"]
    );
    assert_eq!(expand("move", &["@tile:0"], &mut locate), ["100", "200"]);
    assert_eq!(
        names("drag", &["@tile:0", "@search-field", "0"]),
        ["tile:0", "search-field"]
    );
    assert_eq!(
        expand("drag", &["@tile:0", "5", "6", "Control"], &mut locate),
        ["100", "200", "5", "6", "Control"]
    );
    assert_eq!(
        expand("drag", &["1", "2", "@tile:0"], &mut locate),
        ["1", "2", "100", "200"]
    );
    assert!(names("keys", &["@tile:0"]).is_empty());
    assert!(names("click", &["10", "20"]).is_empty());

    for (command, args) in [
        ("click", &["@search-field"][..]),
        ("click", &["@tile:3", "right", "2", "Shift"]),
        ("dblclick", &["@tile:3"]),
        ("move", &["@settings-button"]),
        ("drag", &["@tile:0", "@tile:5"]),
        ("drag", &["@tile:0", "300", "400", "Control", "0"]),
        ("locate", &["search-field"]),
        ("locate", &["@button:common.yes"]),
    ] {
        let value = json!({ "command": command, "args": args });
        let request = validate_request(&value).unwrap_or_else(|error| panic!("{args:?}: {error}"));
        assert_eq!(request.command, command);
    }
    refused_with("click", &["@nope"], "a target is");
    refused("click", &["@search-field", "@tile:0"]);
    refused("drag", &["@tile:0"]);
    refused("move", &["@tile:0", "5"]);
    refused("locate", &[]);
    refused_with("locate", &["tile:01"], "a target is");
    refused("press", &["@tile:0"]);
}

#[test]
fn a_located_target_is_aimed_at_in_its_middle_inside_the_window() {
    assert_eq!(
        target_center(
            &json!({"name": "tile:0", "bounds": {"x": 10, "y": 20, "width": 41, "height": 10.5}})
        ),
        Ok(at(30, 25))
    );
    assert_eq!(
        target_center(&json!({"bounds": {"x": 1400, "y": 880, "width": 200, "height": 100}})),
        Ok(at(
            i64::from(SCREEN_WIDTH) - 1,
            i64::from(SCREEN_HEIGHT) - 1
        ))
    );
    for odd in [
        json!({}),
        json!({"bounds": {"x": 1, "y": 2, "width": 0, "height": 3}}),
        json!({"bounds": {"x": "1"}}),
    ] {
        let error = target_center(&odd).expect_err(&odd.to_string());
        assert!(error.ends_with("without bounds."), "{error}");
    }
    assert_eq!(
        target_center(&json!({"name": "tile:2"})),
        Err("The application located tile:2 without bounds.".to_owned())
    );
    assert_eq!(
        target_center(&json!({})),
        Err("The application located a target without bounds.".to_owned())
    );
}

#[test]
fn the_pointer_rests_at_a_point_of_the_screen_with_an_absolute_move() {
    // No --window: the move is sent while no application window exists.
    assert_eq!(
        pointer_rest_arguments(&["720", "450"]),
        Ok(strings(&["mousemove", "720", "450"]))
    );
    for point in [
        &["1440", "450"][..],
        &["720", "900"],
        &["-1", "0"],
        &["720"],
        &[],
        &["1e2", "3"],
        &["7 ", "3"],
    ] {
        let error = pointer_rest_arguments(point).expect_err(&format!("{point:?}"));
        assert!(
            error.starts_with("Invalid control command or arguments"),
            "{error}"
        );
    }
}

// What the JavaScript driver built, recorded: every line of the golden file is a command, the
// xdotool arguments, what a failure releases and the time budget of its call, or a drag path.
#[test]
fn the_xdotool_lines_are_what_the_javascript_driver_built() {
    let mut commands = 0;
    let mut paths = 0;
    for record in GOLDEN.lines() {
        let record: Value = serde_json::from_str(record).expect("a golden record");
        if let Some(command) = record["command"].as_str() {
            let args: Vec<String> = serde_json::from_value(record["args"].clone()).expect("args");
            let parsed = parse_input(command, &args).expect(command);
            let expected = |key: &str| -> Vec<String> {
                serde_json::from_value(record[key].clone()).expect(key)
            };
            assert_eq!(
                xdotool_arguments(&parsed, "2097153").expect("window"),
                expected("xdotool"),
                "{command} {args:?}"
            );
            assert_eq!(
                release_arguments(&parsed),
                expected("release"),
                "{command} {args:?}"
            );
            assert_eq!(
                Some(input_budget_ms(&parsed)),
                record["budget"].as_i64(),
                "{command} {args:?}"
            );
            commands += 1;
        } else {
            let [from, to]: [Value; 2] =
                serde_json::from_value(record["dragPath"].clone()).expect("ends");
            let point = |value: &Value| {
                at(
                    value["x"].as_i64().expect("x"),
                    value["y"].as_i64().expect("y"),
                )
            };
            let expected: Vec<Point> = record["points"]
                .as_array()
                .expect("points")
                .iter()
                .map(point)
                .collect();
            assert_eq!(
                drag_path(point(&from), point(&to), DRAG_STEPS),
                expected,
                "{record}"
            );
            paths += 1;
        }
    }
    assert_eq!((commands, paths), (37, 8));
}
