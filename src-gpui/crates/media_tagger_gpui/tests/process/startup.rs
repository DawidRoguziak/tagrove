//! Startup guards of the GPUI adapter, in the order `run` promises: identifier guard →
//! display check → app-data directory → instance lock → window. Every case here stops
//! before a window would open, so none of them needs or touches a display: where the
//! display check has to pass, a socket in a temporary directory stands in for the
//! compositor. All app data lives in temporary directories.

use crate::support::{env_of, error_of, is_empty_dir, BINARY};
use std::{
    ffi::OsString,
    os::unix::net::UnixListener,
    path::Path,
    process::{Command, Stdio},
};

use media_tagger_client::{
    i18n::Language,
    prefs::{FilePrefsStore, PrefsStore, PREFS_FILE_NAME},
    theme::ThemeName,
};
use media_tagger_core::{db, models::NewAsset};
use media_tagger_gpui::{boot, profile, run_with};
use tempfile::{tempdir, TempDir};

/// A local X display that no server owns: its number has no TCP port (6000 + N does
/// not fit) and no socket in `/tmp/.X11-unix`.
const DEAD_X11_DISPLAY: &str = ":65000";

/// A stand-in for a Wayland compositor: a socket that accepts every connection and
/// closes it at once. The display check finds it answering; a startup that wrongly went
/// on to open a window would fail on it instead of waiting for a reply.
struct FakeCompositor {
    _dir: TempDir,
    /// The absolute socket path, as a `WAYLAND_DISPLAY` value.
    wayland_display: OsString,
}

impl FakeCompositor {
    fn start() -> Self {
        let dir = tempdir().expect("tempdir");
        let socket = dir.path().join("wayland-fake");
        let listener = UnixListener::bind(&socket).expect("bind the compositor socket");
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                drop(stream);
            }
        });
        Self {
            _dir: dir,
            wayland_display: socket.into(),
        }
    }
}

#[test]
fn an_identifier_off_the_allowlist_is_refused_before_anything_touches_the_disk() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path().join("data"));
    let home = OsString::from(tmp.path().join("home"));

    // The release identifier runs only in a release build (ADR 0059).
    let release = cfg!(debug_assertions).then_some("com.example.mediatagger");
    for identifier in release.into_iter().chain([
        "com.example.mediatagger.dev",
        "com.example.mediatagger.e2e",
        "com.example.mediatagger.gpui",
        "",
    ]) {
        // No display either: the refusal must come from the identifier guard, which
        // runs before the display check.
        let env = env_of(&[("XDG_DATA_HOME", &data_home), ("HOME", &home)]);

        let error = error_of(run_with(identifier, &env));

        assert!(
            error.starts_with(&format!("Refusing to start with identifier {identifier}.")),
            "{identifier:?}: {error}"
        );
    }
    assert!(
        is_empty_dir(tmp.path()),
        "a refused identifier created app data"
    );
}

#[test]
fn an_isolated_profile_without_a_display_stops_before_its_data_directory() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path());
    let empty = OsString::new();

    for identifier in [profile::DEV.identifier, profile::E2E.identifier] {
        let env = env_of(&[
            ("XDG_DATA_HOME", &data_home),
            ("WAYLAND_DISPLAY", &empty),
            ("DISPLAY", &empty),
        ]);

        let error = error_of(run_with(identifier, &env));

        assert_eq!(
            error, "no display server: neither WAYLAND_DISPLAY nor DISPLAY is set",
            "{identifier}"
        );
    }
    assert!(is_empty_dir(tmp.path()), "no app data without a display");
}

#[test]
fn a_display_that_does_not_answer_stops_before_the_profile_is_opened() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path().join("data"));
    let dead_wayland = OsString::from(tmp.path().join("no-compositor"));
    let dead_wayland_name = OsString::from("no-compositor");
    let runtime_dir = OsString::from(tmp.path());
    let dead_x11 = OsString::from(DEAD_X11_DISPLAY);

    for display in [
        vec![("WAYLAND_DISPLAY", &dead_wayland)],
        vec![
            ("WAYLAND_DISPLAY", &dead_wayland_name),
            ("XDG_RUNTIME_DIR", &runtime_dir),
        ],
        vec![("DISPLAY", &dead_x11)],
        vec![("WAYLAND_DISPLAY", &dead_wayland), ("DISPLAY", &dead_x11)],
    ] {
        let mut vars = vec![("XDG_DATA_HOME", &data_home)];
        vars.extend(display.iter().copied());

        let error = error_of(run_with(profile::DEV.identifier, &env_of(&vars)));

        assert_eq!(
            error, "no display server: the one WAYLAND_DISPLAY or DISPLAY names does not answer",
            "{display:?}"
        );
    }
    assert!(
        is_empty_dir(tmp.path()),
        "an unreachable display must not open the profile"
    );
}

#[test]
fn an_isolated_profile_needs_an_absolute_data_home() {
    let compositor = FakeCompositor::start();
    let display = &compositor.wayland_display;
    let relative = OsString::from("relative/data");

    let env = env_of(&[
        ("WAYLAND_DISPLAY", display),
        ("XDG_DATA_HOME", &relative),
        ("HOME", &relative),
    ]);

    let error = error_of(run_with(profile::DEV.identifier, &env));

    assert!(
        error.starts_with("cannot resolve the app-data directory"),
        "{error}"
    );
}

#[test]
fn a_profile_held_by_another_instance_stops_before_the_window() {
    let tmp = tempdir().expect("tempdir");
    let data_home = OsString::from(tmp.path());
    let compositor = FakeCompositor::start();
    let data_dir = tmp.path().join(profile::DEV.identifier);
    let running = boot::start(&data_dir, tmp.path()).expect("the first instance starts");

    let env = env_of(&[
        ("XDG_DATA_HOME", &data_home),
        ("WAYLAND_DISPLAY", &compositor.wayland_display),
    ]);
    let error = error_of(run_with(profile::DEV.identifier, &env));

    assert_eq!(
        error,
        "another Tagrove instance is already using this data profile"
    );
    drop(running);
}

#[test]
fn the_binary_reports_its_baked_isolated_identifier() {
    let output = Command::new(BINARY)
        .arg("--identifier")
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .expect("run the binary");

    assert!(output.status.success(), "{output:?}");
    let identifier = String::from_utf8(output.stdout).expect("utf-8");
    assert_eq!(identifier, format!("{}\n", profile::BUILT_IDENTIFIER));
    assert!(profile::resolve(identifier.trim()).is_ok(), "{identifier}");
}

#[test]
fn the_binary_exits_with_failure_and_no_app_data_without_a_display() {
    let tmp = tempdir().expect("tempdir");

    let output = Command::new(BINARY)
        .env_clear()
        .env("XDG_DATA_HOME", tmp.path().join("data"))
        .env("HOME", tmp.path().join("home"))
        .stdin(Stdio::null())
        .output()
        .expect("run the binary");

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Tagrove GPUI cannot start: no display server"),
        "{stderr}"
    );
    assert!(is_empty_dir(tmp.path()), "no app data without a display");
}

#[test]
fn the_binary_exits_with_failure_and_no_app_data_when_its_display_does_not_answer() {
    let tmp = tempdir().expect("tempdir");

    let output = Command::new(BINARY)
        .env_clear()
        .env("XDG_DATA_HOME", tmp.path().join("data"))
        .env("HOME", tmp.path().join("home"))
        .env("WAYLAND_DISPLAY", tmp.path().join("no-compositor"))
        .env("DISPLAY", DEAD_X11_DISPLAY)
        .stdin(Stdio::null())
        .output()
        .expect("run the binary");

    // A panic inside GPUI would exit with 101 after the profile had been opened.
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "Tagrove GPUI cannot start: no display server: the one WAYLAND_DISPLAY or DISPLAY \
             names does not answer"
        ),
        "{stderr}"
    );
    assert!(
        is_empty_dir(tmp.path()),
        "an unreachable display must not open the profile"
    );
}

/// Rows, tags and media groups of a library, one line per asset, for comparing a
/// library before and after a start.
fn library_rows(db_path: &Path) -> String {
    let conn = db::open_connection(db_path).expect("open media.db");
    conn.query_row(
        "SELECT group_concat(line, char(10)) FROM (
           SELECT a.path || '|' || a.kind || '|' || ifnull(a.thumb_path, '') || '|'
             || a.is_favorite || '|' || ifnull(a.media_group_key, '') || '|'
             || ifnull(a.media_group_order, '') || '|'
             || ifnull((SELECT group_concat(name, ',') FROM (
                  SELECT t.name AS name FROM asset_tags at JOIN tags t ON t.id = at.tag_id
                  WHERE at.asset_id = a.id ORDER BY t.name)), '') AS line
           FROM assets a ORDER BY a.id)",
        [],
        |row| row.get::<_, String>(0),
    )
    .expect("read the library")
}

/// Every file below `dir` with its bytes, sorted by path.
fn files_below(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("read a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                found.push((relative, std::fs::read(&path).expect("read a file")));
            }
        }
    }
    found.sort();
    found
}

/// The release profile opens the library the Tauri release left behind as it is (ADR
/// 0059): the same directory, `media.db` of schema version 3 and `thumbs/`. Its data is
/// read without a migration; `init_schema` only adds the tables of tag definitions and
/// raises the schema version to 4 (ADR 0076). What WebKitGTK kept in the profile directory stays untouched, and
/// the preferences file appears only when a preference is first saved. The library is
/// prepared by the core, as the Tauri application did, in a temporary directory.
#[test]
fn a_library_of_the_tauri_release_opens_unchanged() {
    let tmp = tempdir().expect("tempdir");
    let data_dir = profile::data_dir(profile::RELEASE, Some(tmp.path().as_os_str()), None)
        .expect("the release data directory");
    assert_eq!(data_dir, tmp.path().join("com.example.mediatagger"));

    // The library of the Tauri release: assets with tags, favourites and a media group,
    // thumbnails, and what the web view kept next to them.
    std::fs::create_dir_all(data_dir.join("thumbs/ab")).expect("thumbs");
    std::fs::write(data_dir.join("thumbs/ab/1.jpg"), b"synthetic thumbnail 1").unwrap();
    std::fs::write(data_dir.join("thumbs/ab/2.jpg"), b"synthetic thumbnail 2").unwrap();
    std::fs::create_dir_all(data_dir.join("localstorage")).expect("localstorage");
    std::fs::write(
        data_dir.join("localstorage/file__0.localstorage"),
        b"web view data",
    )
    .unwrap();
    std::fs::write(data_dir.join("foreign-file"), b"left by another program").unwrap();
    let media = tmp.path().join("media");
    std::fs::create_dir_all(&media).expect("media");
    {
        let conn = db::open_connection(&data_dir.join("media.db")).expect("open");
        db::init_schema(&conn).expect("schema");
        for (index, name) in ["a.jpg", "b.png", "c.gif"].into_iter().enumerate() {
            let path = media.join(name);
            std::fs::write(&path, name.as_bytes()).unwrap();
            db::upsert_asset(
                &conn,
                &NewAsset {
                    path: path.to_string_lossy().into_owned(),
                    kind: if name.ends_with(".gif") {
                        "gif"
                    } else {
                        "image"
                    }
                    .to_owned(),
                    size_bytes: 10,
                    modified_at: 100 + index as i64,
                    width: Some(8),
                    height: Some(8),
                    duration_ms: None,
                    thumb_path: Some(format!("ab/{}.jpg", index + 1)),
                },
            )
            .expect("an asset");
        }
        db::set_asset_tags(&conn, 1, &["cat".to_owned(), "holiday".to_owned()]).unwrap();
        db::set_asset_tags(&conn, 2, &["cat".to_owned()]).unwrap();
        db::set_asset_media_group(&conn, 1, Some("trip"), Some(1.0)).unwrap();
        db::set_asset_media_group(&conn, 3, Some("trip"), Some(2.0)).unwrap();
        // The Tauri release wrote schema version 3, before the tag definitions.
        conn.execute_batch(
            "DROP TABLE tag_links; DROP TABLE tag_icons; DROP TABLE tag_meta;
             DROP TABLE tag_categories; PRAGMA user_version = 3;",
        )
        .expect("a library of schema version 3");
    }
    let rows = library_rows(&data_dir.join("media.db"));
    assert_eq!(rows.lines().count(), 3, "{rows}");
    assert!(rows.contains("|trip|1.0|cat,holiday"), "{rows}");
    let thumbs = files_below(&data_dir.join("thumbs"));
    let web_view = files_below(&data_dir.join("localstorage"));

    // A start of the release binary, as `run` composes it before the window: the
    // profile's startup phases, then the stored preferences.
    let running = boot::start(&data_dir, tmp.path()).expect("the release profile opens");
    let prefs = FilePrefsStore::new(&data_dir);
    let stored = prefs.load();
    assert_eq!(stored.theme_or_default(), ThemeName::Dark);
    assert_eq!(
        stored.palette_or_default(),
        media_tagger_client::theme::Palette::Indigo,
        "a library from before design v2 opens on the default palette"
    );
    assert_eq!(
        stored.language_or_system(&media_tagger_client::i18n::LocaleEnvironment::read(
            &|name| (name == "LANG").then(|| "pl_PL.UTF-8".into())
        )),
        Language::Pl,
        "nothing stored: the system's language"
    );
    assert!(
        !data_dir.join(PREFS_FILE_NAME).exists(),
        "a start writes no preferences"
    );

    // A second instance of the same profile is refused while the first one runs.
    let second = boot::start(&data_dir, tmp.path());
    assert!(second.is_err(), "a second instance opened the profile");
    drop(running);

    assert_eq!(library_rows(&data_dir.join("media.db")), rows);
    {
        let conn = db::open_connection(&data_dir.join("media.db")).expect("open");
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            db::SCHEMA_VERSION
        );
        let defined: i64 = conn
            .query_row("SELECT COUNT(*) FROM tag_meta", [], |row| row.get(0))
            .expect("the tag definitions exist");
        assert_eq!(
            defined, 0,
            "every existing tag stays a tag without a definition"
        );
    }
    assert_eq!(files_below(&data_dir.join("thumbs")), thumbs);
    assert_eq!(files_below(&data_dir.join("localstorage")), web_view);
    assert_eq!(
        std::fs::read(data_dir.join("foreign-file")).unwrap(),
        b"left by another program"
    );

    // The first saved preference creates the file next to the library.
    prefs
        .save(&stored.with_theme(ThemeName::Light))
        .expect("save the preferences");
    assert!(data_dir.join(PREFS_FILE_NAME).is_file());
    assert_eq!(prefs.load().theme_or_default(), ThemeName::Light);
    prefs
        .save(
            &prefs
                .load()
                .with_palette(media_tagger_client::theme::Palette::Obsidian),
        )
        .expect("save the palette");
    assert_eq!(
        prefs.load().palette_or_default(),
        media_tagger_client::theme::Palette::Obsidian
    );
    assert_eq!(prefs.load().theme_or_default(), ThemeName::Light);
}
