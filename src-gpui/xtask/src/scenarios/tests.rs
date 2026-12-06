use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use media_tagger_client::scenario::{
    self as client, Seed, CONTROL_GIF_TILE, CONTROL_IMAGE_TILE, CONTROL_VIDEO_TILE, SCENARIOS,
    TIMELINE_GROUP,
};

use super::*;
use crate::seed::{
    self,
    timeline::{TIMELINE_GROUP_KEY, TIMELINE_GROUP_TILES},
    CONTROL_DUPLICATE_NAME, CONTROL_SEED_ORDER, SEEDS,
};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn catalogue() -> BTreeMap<String, Scenario> {
    load_catalogue().expect("the catalogue is valid")
}

/// Every `Seed` the client knows; the match makes a new one a compile error here.
fn client_seeds() -> [Seed; 7] {
    let seeds = [
        Seed::Empty,
        Seed::Control,
        Seed::Duplicates,
        Seed::Timeline,
        Seed::StartupRoots,
        Seed::Broken,
        Seed::Tags,
    ];
    for seed in seeds {
        match seed {
            Seed::Empty
            | Seed::Control
            | Seed::Duplicates
            | Seed::Timeline
            | Seed::StartupRoots
            | Seed::Broken
            | Seed::Tags => {}
        }
    }
    seeds
}

#[test]
fn every_scenario_of_the_client_is_in_the_catalogue_with_its_theme_and_seed_and_back() {
    let catalogue = catalogue();
    assert_eq!(catalogue.len(), SCENARIOS.len());
    for scenario in SCENARIOS {
        let entry = catalogue
            .get(scenario.id)
            .unwrap_or_else(|| panic!("{} is missing from data/scenarios.json", scenario.id));
        assert_eq!(
            entry.theme,
            scenario.theme.css_name(),
            "{}: theme",
            scenario.id
        );
        assert_eq!(entry.seed, scenario.seed.name(), "{}: seed", scenario.id);
        assert!(!entry.description.trim().is_empty(), "{}", scenario.id);
    }
    for id in catalogue.keys() {
        assert!(
            client::find(id).is_some(),
            "{id} has no start state in scenario.rs"
        );
    }
}

#[test]
fn the_kit_board_is_no_catalogue_scenario_and_still_starts() {
    assert_eq!(client::find(client::KIT), None);
    assert_eq!(KIT, client::KIT);
    let catalogue = catalogue();
    assert!(!catalogue.contains_key(KIT));
    assert_eq!(
        require_scenario(&catalogue, "kit"),
        Ok(Scenario {
            id: "kit".to_owned(),
            description: String::new(),
            theme: "dark".to_owned(),
            seed: "empty".to_owned(),
        })
    );
}

#[test]
fn the_seeds_of_the_driver_are_the_seeds_of_the_client() {
    let ours: BTreeSet<&str> = SEEDS.into_iter().collect();
    let theirs: BTreeSet<&str> = client_seeds().into_iter().map(Seed::name).collect();
    assert_eq!(ours, theirs);
    // The seed of every scenario is one the driver can write.
    for scenario in catalogue().values() {
        assert!(SEEDS.contains(&scenario.seed.as_str()), "{}", scenario.id);
    }
}

#[test]
fn the_control_tiles_and_the_names_the_client_relies_on_are_the_seed_the_driver_writes() {
    let name = |tile: usize| CONTROL_SEED_ORDER[tile];
    assert!(name(CONTROL_GIF_TILE).ends_with(".gif"));
    assert!(name(CONTROL_IMAGE_TILE).ends_with(".png"));
    assert!(name(CONTROL_VIDEO_TILE).ends_with(".mp4"));
    assert_eq!(
        (CONTROL_GIF_TILE, CONTROL_IMAGE_TILE, CONTROL_VIDEO_TILE),
        (0, 1, 5)
    );
    // The duplicate is a copy of the first PNG, under its name.
    assert_eq!(CONTROL_DUPLICATE_NAME, name(CONTROL_IMAGE_TILE));
    assert_eq!(CONTROL_DUPLICATE_NAME, "control-1.png");
    // The media group of the timeline seed.
    assert_eq!(TIMELINE_GROUP.key, TIMELINE_GROUP_KEY);
    assert_eq!(TIMELINE_GROUP.tiles, TIMELINE_GROUP_TILES);
    assert_eq!(Seed::Timeline.group(), Some(TIMELINE_GROUP));
    // The two roots of the startup seed.
    assert_eq!(client::STARTUP_ROOT_MARKED, seed::STARTUP_ROOT_MARKED);
    assert_eq!(client::STARTUP_ROOT_UNMARKED, seed::STARTUP_ROOT_UNMARKED);
    assert_eq!(
        client::SCENARIO_MEDIA_VARIABLE,
        "MEDIATAGGER_GPUI_SCENARIO_MEDIA"
    );
}

#[test]
fn the_six_timeline_scenarios_share_their_seed() {
    let catalogue = catalogue();
    let mut timeline: Vec<(&str, &str)> = catalogue
        .values()
        .filter(|scenario| scenario.seed == "timeline")
        .map(|scenario| (scenario.id.as_str(), scenario.theme.as_str()))
        .collect();
    timeline.sort_unstable();
    assert_eq!(
        timeline,
        [
            ("gallery-timeline", "dark"),
            ("gallery-timeline-focus", "dark"),
            ("gallery-timeline-hover", "dark"),
            ("gallery-timeline-light", "light"),
            ("gallery-timeline-light-focus", "light"),
            ("gallery-timeline-light-hover", "light"),
        ]
    );
}

#[test]
fn require_scenario_names_the_known_scenarios() {
    let catalogue = catalogue();
    assert_eq!(
        require_scenario(&catalogue, "shell-empty")
            .expect("a scenario")
            .id,
        "shell-empty"
    );
    let error = require_scenario(&catalogue, "no-such").expect_err("unknown");
    assert!(
        error.starts_with("Unknown scenario no-such; known: "),
        "{error}"
    );
    assert!(error.contains("shell-empty"), "{error}");
    assert_eq!(
        require_scenario(&catalogue, "../shell-empty"),
        Err(INVALID_ID.to_owned())
    );
    assert_eq!(
        require_scenario(&BTreeMap::new(), "shell-empty"),
        Err("Unknown scenario shell-empty; known: none".to_owned())
    );
    let ids: Vec<&String> = catalogue.keys().collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
}

#[test]
fn a_scenario_id_is_lower_case_words_joined_by_single_hyphens() {
    for id in ["a", "shell-empty", "a1-b2", &"a".repeat(64)] {
        assert_eq!(validate_scenario_id(id), Ok(id), "{id}");
    }
    for id in [
        "",
        "Shell",
        "a--b",
        "-a",
        "a-",
        "a_b",
        "a b",
        "a\n",
        "../x",
        "zażółć",
        &"a".repeat(65),
    ] {
        assert_eq!(
            validate_scenario_id(id),
            Err(INVALID_ID.to_owned()),
            "{id:?}"
        );
    }
}

#[test]
fn the_catalogue_is_validated_whole() {
    let one = |extra: &str| {
        parse_catalogue(&format!(
            "{{\"a-b\": {{\"description\": \"d\", \"theme\": \"dark\", \"seed\": \"empty\"{extra}}}}}"
        ))
    };
    assert_eq!(one("").expect("valid").len(), 1);
    assert!(one(", \"gpui\": []")
        .expect_err("unknown field")
        .contains("unknown field"));
    for (text, message) in [
        (
            r#"{"A": {"description": "d", "theme": "dark", "seed": "empty"}}"#,
            "scenario id",
        ),
        (
            r#"{"a": {"description": "d", "theme": "sepia", "seed": "empty"}}"#,
            "Scenario a: theme must be one of dark, light",
        ),
        (
            r#"{"a": {"description": "d", "theme": "dark", "seed": "personal"}}"#,
            "Unknown seed",
        ),
        (
            r#"{"a": {"theme": "dark", "seed": "empty"}}"#,
            "missing field",
        ),
        ("[]", "the scenario catalogue"),
    ] {
        let error = parse_catalogue(text).expect_err(text);
        assert!(error.contains(message), "{text}: {error}");
    }
}

#[test]
fn the_pointer_rests_in_the_middle_of_the_screen() {
    assert_eq!(
        POINTER_HOME.map(String::from),
        [
            (SCREEN_WIDTH / 2).to_string(),
            (SCREEN_HEIGHT / 2).to_string()
        ]
    );
}

/// The value of `field: "value"` in a scenario file of `e2e/gpui/scenarios`.
fn js_string_field(source: &str, field: &str) -> Option<String> {
    source.lines().find_map(|line| {
        let rest = line
            .trim()
            .strip_prefix(field)?
            .trim_start()
            .strip_prefix(':')?;
        let value = rest.trim().trim_end_matches(',').trim();
        Some(value.strip_prefix('"')?.strip_suffix('"')?.to_owned())
    })
}

/// Until the JavaScript driver goes (stage 6b of the plan), its scenario files and its catalogue
/// still exist: they say the same as `data/scenarios.json`. Removed with them.
#[test]
fn the_json_catalogue_says_what_the_javascript_files_say() {
    let directory = repository().join("e2e/gpui");
    let descriptions: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
        &fs::read_to_string(directory.join("scenarios.json")).expect("read scenarios.json"),
    )
    .expect("scenarios.json is a JSON object");
    let catalogue = catalogue();
    let mut files: Vec<String> = fs::read_dir(directory.join("scenarios"))
        .expect("read the scenario files")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter_map(|name| name.strip_suffix(".js").map(str::to_owned))
        .collect();
    files.sort();
    assert_eq!(catalogue.keys().cloned().collect::<Vec<_>>(), files);
    assert_eq!(
        descriptions.keys().collect::<BTreeSet<_>>(),
        catalogue.keys().collect::<BTreeSet<_>>()
    );
    for (id, scenario) in &catalogue {
        let source = fs::read_to_string(directory.join("scenarios").join(format!("{id}.js")))
            .expect("read the scenario file");
        assert_eq!(
            js_string_field(&source, "id").as_deref(),
            Some(id.as_str()),
            "{id}"
        );
        assert_eq!(
            js_string_field(&source, "theme").as_deref(),
            Some(scenario.theme.as_str()),
            "{id}"
        );
        assert_eq!(
            js_string_field(&source, "seed").as_deref(),
            Some(scenario.seed.as_str()),
            "{id}"
        );
        assert_eq!(
            descriptions[id].as_str(),
            Some(scenario.description.as_str()),
            "{id}: description"
        );
    }
}
