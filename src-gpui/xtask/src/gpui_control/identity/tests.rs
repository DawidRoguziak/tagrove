use std::path::Path;

use super::*;

// The identity the build script (build_e2e.rs) and the adapter (identity.rs of
// media_tagger_gpui, which build.rs and profile.rs share) use. The driver's literals must be
// the same text, or a change of the profile would go unnoticed.
#[allow(dead_code)]
#[path = "../../../../crates/media_tagger_gpui/src/identity.rs"]
mod app_identity;

fn good() -> Identity<'static> {
    Identity {
        identifier: Some("com.example.mediatagger.gpui.e2e"),
        window_title: Some("Tagrove GPUI E2E"),
        target_dir: Some(Path::new("/synthetic/checkout/src-gpui/target-e2e")),
        binary_path: Some(Path::new(
            "/synthetic/checkout/src-gpui/target-e2e/debug/media_tagger_gpui",
        )),
    }
}

const ROOT: &str = "/synthetic/checkout";

fn refuse(identity: &Identity, release: bool, pattern: &str) {
    let error = validate_gpui_identity(identity, Path::new(ROOT), release)
        .expect_err(&format!("{identity:?}"));
    assert!(error.contains(pattern), "{identity:?}: {error}");
}

// gpui-control-support.test.js: "the build script's E2E identity is the one the controller
// launches".
#[test]
fn the_build_scripts_e2e_identity_is_the_one_the_controller_launches() {
    assert_eq!(EXPECTED_IDENTIFIER, crate::build_e2e::E2E_IDENTIFIER);
    assert_eq!(EXPECTED_WINDOW_TITLE, crate::build_e2e::E2E_WINDOW_TITLE);
    assert_eq!(EXPECTED_IDENTIFIER, app_identity::E2E_IDENTIFIER);
    let root = Path::new("/synthetic/checkout");
    let target = crate::build_e2e::target_dir(root);
    let binary = crate::build_e2e::binary(root, false);
    let release = crate::build_e2e::binary(root, true);
    let identity = Identity {
        target_dir: Some(&target),
        binary_path: Some(&binary),
        ..good()
    };
    assert_eq!(validate_gpui_identity(&identity, root, false), Ok(()));
    let identity = Identity {
        binary_path: Some(&release),
        ..identity
    };
    assert_eq!(validate_gpui_identity(&identity, root, true), Ok(()));
    // The Tauri identifiers are refused by name as well.
    for tauri in TAURI_IDENTIFIERS {
        assert_ne!(tauri, EXPECTED_IDENTIFIER);
    }
}

// gpui-control-support.test.js: "a release session launches the optimized binary of the same
// target and no other".
#[test]
fn a_release_session_launches_the_optimized_binary_of_the_same_target_and_no_other() {
    let release_binary =
        Path::new("/synthetic/checkout/src-gpui/target-e2e/release/media_tagger_gpui");
    let release = Identity {
        binary_path: Some(release_binary),
        ..good()
    };
    assert_eq!(
        validate_gpui_identity(&release, Path::new(ROOT), true),
        Ok(())
    );
    // Without the option that binary is refused, as before; with it the debug one is.
    refuse(&release, false, "binary outside the E2E target");
    refuse(&good(), true, "binary outside the E2E target");
    for binary in [
        Some("/synthetic/checkout/src-gpui/target-e2e/debug/media_tagger_gpui"),
        Some("/synthetic/checkout/src-gpui/target/release/media_tagger_gpui"),
        Some("/synthetic/checkout/src-tauri/target-e2e/release/media_tagger"),
        None,
    ] {
        let identity = Identity {
            binary_path: binary.map(Path::new),
            ..good()
        };
        refuse(&identity, true, "binary outside the E2E target");
    }
    // The other three guards are the same for both binaries.
    refuse(
        &Identity {
            identifier: Some("com.example.mediatagger.gpui.dev"),
            ..release.clone()
        },
        true,
        "expected isolated identifier",
    );
    refuse(
        &Identity {
            window_title: Some("Tagrove GPUI Dev"),
            ..release.clone()
        },
        true,
        "expected isolated window title",
    );
    refuse(
        &Identity {
            target_dir: Some(Path::new("/synthetic/checkout/src-gpui/target")),
            ..release
        },
        true,
        "unsafe target directory",
    );
}

// gpui-control-support.test.js: "refuses another identifier, title, target directory or
// binary".
#[test]
fn refuses_another_identifier_title_target_directory_or_binary() {
    assert_eq!(
        validate_gpui_identity(&good(), Path::new(ROOT), false),
        Ok(())
    );
    for identifier in [
        Some("com.example.mediatagger"),
        Some("com.example.mediatagger.dev"),
        Some("com.example.mediatagger.e2e"),
        Some("com.example.mediatagger.gpui.dev"),
        Some("com.example.mediatagger.gpui"),
        Some(""),
        None,
    ] {
        refuse(
            &Identity {
                identifier,
                ..good()
            },
            false,
            "expected isolated identifier",
        );
    }
    assert_eq!(
        validate_gpui_identity(
            &Identity {
                identifier: None,
                ..good()
            },
            Path::new(ROOT),
            false
        ),
        Err("Refusing GPUI control: expected isolated identifier com.example.mediatagger.gpui.e2e, received undefined".to_owned())
    );
    for window_title in [
        Some("Tagrove"),
        Some("Tagrove E2E"),
        Some("Tagrove GPUI Dev"),
        Some(""),
        None,
    ] {
        refuse(
            &Identity {
                window_title,
                ..good()
            },
            false,
            "expected isolated window title",
        );
    }
    for target in [
        Some("/synthetic/checkout/src-gpui/target"),
        Some("/synthetic/checkout/src-tauri/target-e2e"),
        Some("/synthetic/other/src-gpui/target-e2e"),
        Some("/synthetic/checkout/src-gpui/target-e2e/debug"),
        None,
    ] {
        refuse(
            &Identity {
                target_dir: target.map(Path::new),
                ..good()
            },
            false,
            "unsafe target directory",
        );
    }
    for binary in [
        Some("/synthetic/checkout/src-gpui/target/debug/media_tagger_gpui"),
        Some("/synthetic/checkout/src-tauri/target-e2e/debug/media_tagger"),
        Some("/synthetic/checkout/src-gpui/target-e2e/release/media_tagger_gpui"),
        None,
    ] {
        refuse(
            &Identity {
                binary_path: binary.map(Path::new),
                ..good()
            },
            false,
            "binary outside the E2E target",
        );
    }
    // The paths are compared as paths, not as text: a spelling that reaches the same place
    // is accepted, one that leaves it is not.
    let roundabout = Identity {
        target_dir: Some(Path::new(
            "/synthetic/checkout/src-gpui/../src-gpui/./target-e2e/",
        )),
        ..good()
    };
    assert_eq!(
        validate_gpui_identity(&roundabout, Path::new(ROOT), false),
        Ok(())
    );
}

// gpui-control-support.test.js: "a binary baked for another profile is not launched".
#[test]
fn a_binary_baked_for_another_profile_is_not_launched() {
    assert_eq!(
        assert_baked_identifier(Some("com.example.mediatagger.gpui.e2e\n")),
        Ok(EXPECTED_IDENTIFIER.to_owned())
    );
    for output in [
        Some("com.example.mediatagger.gpui.dev\n"),
        Some("com.example.mediatagger.e2e"),
        Some(""),
        None,
    ] {
        let error = assert_baked_identifier(output).expect_err(&format!("{output:?}"));
        assert!(error.starts_with("Refusing to launch a binary"), "{error}");
    }
    assert_eq!(
        assert_baked_identifier(Some("com.example.mediatagger\n")),
        Err("Refusing to launch a binary built for \"com.example.mediatagger\" instead of com.example.mediatagger.gpui.e2e".to_owned())
    );
}

// gpui-control-support.test.js: "reads the window identity from xprop output".
#[test]
fn reads_the_window_identity_from_xprop_output() {
    let output = [
        "WM_NAME(STRING) = \"Tagrove GPUI E2E\"",
        "_NET_WM_NAME(UTF8_STRING) = \"Tagrove GPUI E2E\"",
        "WM_CLASS(STRING) = \"com.example.mediatagger.gpui.e2e\", \"com.example.mediatagger.gpui.e2e\"",
        "_NET_WM_PID(CARDINAL) = 4242",
        "",
    ]
    .join("\n");
    let properties = parse_window_properties(&output);
    assert_eq!(
        properties,
        WindowProperties {
            title: Some("Tagrove GPUI E2E".to_owned()),
            wm_class: vec![
                "com.example.mediatagger.gpui.e2e".to_owned(),
                "com.example.mediatagger.gpui.e2e".to_owned()
            ],
            pid: Some(4242),
        }
    );
    assert_eq!(assert_window_identity(&properties, 4242), Ok(()));

    // The class is set after the title; an incomplete identity is not accepted.
    let early = parse_window_properties(
        "WM_NAME(STRING) = \"Tagrove GPUI E2E\"\nWM_CLASS:  not found.\n_NET_WM_PID(CARDINAL) = 4242\n",
    );
    assert_eq!(
        early,
        WindowProperties {
            title: Some("Tagrove GPUI E2E".to_owned()),
            wm_class: vec![],
            pid: Some(4242),
        }
    );
    let error = assert_window_identity(&early, 4242).expect_err("no class");
    assert!(error.contains("unexpected window class"), "{error}");
    assert_eq!(
        parse_window_properties(""),
        WindowProperties {
            title: None,
            wm_class: vec![],
            pid: None,
        }
    );

    let error = assert_window_identity(&properties, 4243).expect_err("another process");
    assert_eq!(
        error,
        "Refusing a window of process 4242; the session owns 4243"
    );
    let wrong_title = |title: &str| WindowProperties {
        title: Some(title.to_owned()),
        ..properties.clone()
    };
    for title in ["Tagrove E2E", "Tagrove GPUI Dev"] {
        let error = assert_window_identity(&wrong_title(title), 4242).expect_err(title);
        assert!(error.contains("unexpected window title"), "{error}");
    }
    let dev = "com.example.mediatagger.gpui.dev".to_owned();
    let error = assert_window_identity(
        &WindowProperties {
            wm_class: vec![dev.clone(), dev],
            ..properties.clone()
        },
        4242,
    )
    .expect_err("another class");
    assert!(error.contains("unexpected window class"), "{error}");
    assert_eq!(
        assert_window_identity(
            &WindowProperties {
                title: None,
                ..properties
            },
            4242
        ),
        Err("Refusing unexpected window title: null".to_owned())
    );
}

#[test]
fn the_properties_are_read_the_way_the_regular_expressions_read_them() {
    // _NET_WM_NAME wins over WM_NAME, also when it holds no quoted string.
    assert_eq!(
        parse_window_properties("WM_NAME(STRING) = \"a\"\n_NET_WM_NAME(UTF8_STRING) = \"b\"\n")
            .title,
        Some("b".to_owned())
    );
    assert_eq!(
        parse_window_properties("WM_NAME(STRING) = \"a\"\n_NET_WM_NAME(UTF8_STRING) = nothing\n")
            .title,
        None
    );
    // A property name only counts at the start of a line, and an escaped quote stays inside.
    assert_eq!(
        parse_window_properties("x_NET_WM_PID(CARDINAL) = 7\n").pid,
        None
    );
    assert_eq!(
        parse_window_properties("WM_NAME(STRING) = \"a\\\"b\"\n").title,
        Some("a\\\"b".to_owned())
    );
    // A quote that never closes holds nothing; the ones before it do.
    assert_eq!(
        parse_window_properties("WM_CLASS(STRING) = \"x\", \"y\n").wm_class,
        vec!["x".to_owned()]
    );
    assert!(parse_window_properties("WM_CLASS(STRING) = \"open\n")
        .wm_class
        .is_empty());
    assert_eq!(
        parse_window_properties("_NET_WM_PID(CARDINAL) = 12 \n").pid,
        Some(12)
    );
    assert_eq!(
        parse_window_properties("_NET_WM_PID(CARDINAL) = x\n").pid,
        None
    );
}
