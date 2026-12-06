//! The release profile of the cutover (epic E22, ADR 0059 to 0061), checked where the
//! binary meets its packages and the repository after the Tauri application was
//! removed: the window the release opens, the desktop entry that starts it, the version
//! the packages carry, the one Cargo workspace, and the rule that no test reads a file
//! of the removed Solid frontend, `public/` or `node_modules` (acceptance criterion 11).

use std::{
    fs,
    path::{Path, PathBuf},
};

use gpui::{TestAppContext, WindowDecorations};
use media_tagger_gpui::{profile, window::main_window_options};

/// The repository root: `src-gpui/crates/media_tagger_gpui` is three levels below it.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn read(relative: &str) -> String {
    let path = repository_root().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

/// The value of `key=` in a desktop entry's `[Desktop Entry]` group.
fn desktop_value<'a>(entry: &'a str, key: &str) -> Option<&'a str> {
    entry
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
}

/// The release and the publisher's profile open a window titled "Tagrove" whose
/// application id, which the window manager sees as its class, is the profile's
/// identifier: the release's is the Tauri release's, so the user's library opens.
#[gpui::test]
fn the_release_window_is_titled_tagrove_and_named_by_its_identifier(cx: &mut TestAppContext) {
    for release in [profile::RELEASE, profile::PUBLISHER] {
        let options = cx.update(|cx| main_window_options(release, cx));

        let titlebar = options.titlebar.expect("the window has a title");
        assert_eq!(titlebar.title.as_deref(), Some("Tagrove"));
        assert_eq!(options.app_id.as_deref(), Some(release.identifier));
        assert_eq!(options.window_decorations, Some(WindowDecorations::Client));
    }
    assert_eq!(profile::RELEASE.identifier, "com.example.mediatagger");
}

/// The packaged desktop entry starts the installed binary and groups its window by the
/// class the release window sets (its `app_id`), and is named after that identifier.
#[gpui::test]
fn the_desktop_entry_matches_the_release_window(cx: &mut TestAppContext) {
    let name = format!("packaging/linux/{}.desktop", profile::RELEASE.identifier);
    let entry = read(&name);
    let options = cx.update(|cx| main_window_options(profile::RELEASE, cx));

    assert_eq!(
        desktop_value(&entry, "Exec"),
        Some("media_tagger"),
        "{name}"
    );
    assert_eq!(
        desktop_value(&entry, "StartupWMClass"),
        options.app_id.as_deref(),
        "{name}"
    );
    assert_eq!(
        desktop_value(&entry, "Name"),
        Some(profile::RELEASE.window_title)
    );
}

/// The binary's version (`CARGO_PKG_VERSION`) is `[workspace.package].version` of
/// `src-gpui/Cargo.toml`, the one version of the repository, which the packages carry
/// (ADR 0082).
#[test]
fn the_binary_version_is_the_workspace_version() {
    let manifest = read("src-gpui/Cargo.toml");
    let section = manifest
        .split("[workspace.package]")
        .nth(1)
        .expect("a [workspace.package] table");
    let version = section
        .lines()
        .find_map(|line| line.trim().strip_prefix("version = \""))
        .and_then(|value| value.strip_suffix('"'))
        .expect("a version in [workspace.package]");

    assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

/// `src-gpui/` is the one Cargo workspace: its members are the core, the client, the
/// adapter and the developer tool `xtask` (ADR 0082), and the Tauri workspace is gone.
#[test]
fn the_one_workspace_holds_the_core_the_client_the_adapter_and_xtask() {
    let manifest = read("src-gpui/Cargo.toml");
    let members_line = manifest
        .lines()
        .find(|line| line.trim_start().starts_with("members"))
        .expect("a members list");
    let mut members: Vec<&str> = members_line.split('"').skip(1).step_by(2).collect();
    members.sort_unstable();

    assert_eq!(
        members,
        [
            "crates/media_tagger_client",
            "crates/media_tagger_core",
            "crates/media_tagger_gpui",
            "xtask"
        ]
    );
    for member in members {
        assert!(
            repository_root()
                .join("src-gpui")
                .join(member)
                .join("Cargo.toml")
                .is_file(),
            "{member}"
        );
    }
    for removed in ["src-tauri/Cargo.toml", "src-tauri/Cargo.lock"] {
        assert!(
            !repository_root().join(removed).exists(),
            "{removed} is back"
        );
    }
}

/// Every `.rs` file of the workspace's crates (sources, tests, build scripts).
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// The string literals of a Rust source outside line comments (ordinary literals only:
/// enough for paths, which never need a raw string).
fn string_literals(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        let mut chars = line.chars().peekable();
        let mut literal: Option<String> = None;
        let mut previous = ' ';
        while let Some(c) = chars.next() {
            match literal.as_mut() {
                None => {
                    if c == '/' && chars.peek() == Some(&'/') {
                        break;
                    }
                    // A char literal `'"'` is not the start of a string.
                    if c == '"' && previous != '\'' {
                        literal = Some(String::new());
                    }
                }
                Some(text) => match c {
                    '\\' => {
                        if let Some(next) = chars.next() {
                            text.push('\\');
                            text.push(next);
                        }
                    }
                    '"' => found.push((index + 1, literal.take().unwrap())),
                    _ => text.push(c),
                },
            }
            previous = c;
        }
    }
    found
}

/// Whether a literal names a file the cutover removed: the Solid frontend at the
/// repository root (`../../../src/...` from a crate, at least three levels up), the
/// web assets, the Tauri workspace, the Tauri E2E specs or the comparison harness, or a file
/// of the JavaScript tooling removed with Bun (ADR 0082).
fn names_a_removed_file(literal: &str) -> bool {
    let mut rest = literal;
    let mut levels = 0;
    while let Some(next) = rest.strip_prefix("../") {
        rest = next;
        levels += 1;
    }
    let root_frontend = levels >= 3
        && ["src/", "public/", "index.html", "vite.config", "tsconfig"]
            .iter()
            .any(|prefix| rest.starts_with(prefix));
    root_frontend
        || [
            "node_modules",
            "public/fonts",
            "src-tauri/",
            "src/i18n/locales",
            "e2e/compare",
            "e2e/specs",
            "e2e/gpui",
            "package.json",
            "bun.lock",
            ".mjs",
        ]
        .iter()
        .any(|fragment| literal.contains(fragment))
}

#[test]
fn the_literal_scanner_finds_paths_and_skips_comments() {
    let source =
        "// \"../../../src/ui/a.tsx\"\nlet a = include_str!(\"../../../src/ui/a.tsx\"); // \"x\"\n\
                  let c = '\"'; let b = \"esc\\\"aped\";";
    let literals = string_literals(source);
    assert_eq!(
        literals,
        [
            (2, "../../../src/ui/a.tsx".to_owned()),
            (3, "esc\\\"aped".to_owned())
        ]
    );

    for removed in [
        "../../../src/ui/a.tsx",
        "../../../../public/tagrove.svg",
        "../../../node_modules/x",
        "src-tauri/Cargo.lock",
        "src/i18n/locales/en.json",
        "e2e/compare/scenarios/a.js",
        "../../../package.json",
        "../../../e2e/gpui/seed.js",
        "scripts/mutants.mjs",
        "bun.lock",
    ] {
        assert!(names_a_removed_file(removed), "{removed}");
    }
    for kept in [
        "../src/ui/text_input.rs",
        "../../locales/languages.json",
        "/assets/logo/indigo.svg",
        "--surface-solid",
        "src/views",
    ] {
        assert!(!names_a_removed_file(kept), "{kept}");
    }
}

/// No source or test of the workspace reads a file of the Solid frontend, `public/`,
/// `node_modules` or the Tauri workspace, and no test skips itself because such a file
/// is missing (acceptance criterion 11 of E22): what those tests compared is kept as
/// frozen values or fixtures inside the crates.
#[test]
fn no_source_reads_a_file_the_cutover_removed() {
    let crates = repository_root().join("src-gpui/crates");
    let mut files = Vec::new();
    rust_files(&crates, &mut files);
    assert!(files.len() > 100, "found only {} Rust files", files.len());
    // This file sits in `tests/<harness>/`: skip it there, and only there.
    let this_file = Path::new(file!());
    let this_dir = this_file
        .parent()
        .and_then(Path::file_name)
        .expect("this file's directory")
        .to_owned();
    let this_file = this_file.file_name().expect("this file's name").to_owned();

    let mut violations = Vec::new();
    for path in files {
        if path.file_name() == Some(this_file.as_os_str())
            && path.parent().and_then(Path::file_name) == Some(this_dir.as_os_str())
            && path
                .parent()
                .and_then(Path::parent)
                .and_then(Path::file_name)
                == Some("tests".as_ref())
            && path.starts_with(Path::new(env!("CARGO_MANIFEST_DIR")))
        {
            continue;
        }
        let source = fs::read_to_string(&path).expect("read a Rust file");
        for (line, literal) in string_literals(&source) {
            if names_a_removed_file(&literal) || literal.contains("is not installed") {
                violations.push(format!(
                    "{}:{line}: {literal:?}",
                    path.strip_prefix(&crates).unwrap_or(&path).display()
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "sources still name files the cutover removed:\n{}",
        violations.join("\n")
    );
}
