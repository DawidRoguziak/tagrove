//! session_files on a fake session scratch root in a temporary directory: nothing here starts
//! a session, and every write lands in that disposable root.

use std::{fs, os::unix::fs::MetadataExt, process::Command};

use serde_json::json;

use super::*;

const ID: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn dead(_: i64) -> bool {
    false
}

struct Session {
    /// The temporary directory the scratch root lies in (its real path).
    tmp: PathBuf,
    scratch: PathBuf,
    media: PathBuf,
    app_data: PathBuf,
    manifest: Value,
    _directory: tempfile::TempDir,
}

fn session(extra: Value) -> Session {
    let directory = tempfile::tempdir().expect("temporary directory");
    let tmp = fs::canonicalize(directory.path()).expect("real path");
    let scratch = tmp.join(format!("{SCRATCH_PREFIX}test"));
    let media = scratch.join("media");
    let app_data = scratch.join("data").join(EXPECTED_IDENTIFIER);
    fs::create_dir_all(&media).expect("create media");
    fs::create_dir_all(&app_data).expect("create the profile");
    fs::write(scratch.join("owner"), ID).expect("write owner");
    fs::write(media.join("a.png"), vec![7u8; 200]).expect("write a.png");
    let mut manifest = json!({
        "id": ID, "status": "ready", "scratch": scratch, "media": media, "appData": app_data
    });
    for (key, value) in extra.as_object().expect("an object") {
        manifest[key] = value.clone();
    }
    Session {
        tmp,
        scratch,
        media,
        app_data,
        manifest,
        _directory: directory,
    }
}

impl Session {
    fn media_path(&self, relative: &str) -> Result<PathBuf, String> {
        media_path(&self.manifest, relative, Some(&self.tmp))
    }

    fn with(&self, key: &str, value: Value) -> Value {
        let mut manifest = self.manifest.clone();
        manifest[key] = value;
        manifest
    }
}

#[test]
fn a_media_path_stays_inside_the_session_scratch_also_through_symbolic_links() {
    let session = session(json!({}));
    assert_eq!(session.media_path("a.png"), Ok(session.media.join("a.png")));
    assert_eq!(
        session.media_path("sub/new.mp4"),
        Ok(session.media.join("sub").join("new.mp4"))
    );
    assert_eq!(
        session.media_path("../stash/a.png"),
        Ok(session.scratch.join("stash").join("a.png"))
    );
    for relative in [
        "",
        "/etc/passwd",
        "..",
        "../..",
        "../../x",
        "a\0b",
        "../owner",
        "../control.sock",
    ] {
        let error = session.media_path(relative).expect_err(relative);
        assert!(
            error.starts_with("Refusing a session file"),
            "{relative:?}: {error}"
        );
    }
    let outside = tempfile::tempdir().expect("temporary directory");
    std::os::unix::fs::symlink(outside.path(), session.media.join("link")).expect("symlink");
    for relative in ["link/x.png", "link"] {
        let error = session.media_path(relative).expect_err(relative);
        assert!(
            error.contains("outside the session scratch"),
            "{relative}: {error}"
        );
    }
    // The control files are refused, but "." is the media directory.
    assert_eq!(session.media_path("."), Ok(session.media.clone()));
}

#[test]
fn a_manifest_that_is_not_this_sessions_own_scratch_is_refused() {
    let session = session(json!({}));
    let roots = |manifest: &Value| session_roots(manifest, Some(&session.tmp));
    assert_eq!(
        roots(&session.manifest),
        Ok(Roots {
            scratch: session.scratch.clone(),
            media: session.media.clone(),
            app_data: session.app_data.clone()
        })
    );
    for (manifest, message) in [
        (session.with("id", json!("c".repeat(32))), "another session"),
        (session.with("status", json!("stopped")), "was stopped"),
        (session.with("scratch", json!("relative")), "absolute"),
        (
            session.with("scratch", json!("/usr")),
            "not a gpui:control scratch",
        ),
        (session.with("media", json!("/tmp")), "media directory"),
        (session.with("appData", json!("/tmp")), "profile"),
        (Value::Null, "no absolute scratch root"),
        (
            session.with(
                "scratch",
                json!(session.tmp.join(format!("{SCRATCH_PREFIX}gone"))),
            ),
            "no owner mark (ENOENT)",
        ),
    ] {
        let error = roots(&manifest).expect_err(message);
        assert!(error.starts_with("Refusing a session file: "), "{error}");
        assert!(error.contains(message), "{message}: {error}");
    }
    // A symbolic link in place of the scratch root.
    let link = session.tmp.join(format!("{SCRATCH_PREFIX}link"));
    std::os::unix::fs::symlink(&session.scratch, &link).expect("symlink");
    let error = roots(&session.with("scratch", json!(link))).expect_err("a link");
    assert!(error.contains("is a symbolic link"), "{error}");
}

#[test]
fn the_profile_is_the_one_of_the_e2e_identifier_in_the_scratch_root_only() {
    let scratch = Path::new("/tmp/media-tagger-gpui-control-x");
    assert_eq!(
        profile_directory(scratch, EXPECTED_IDENTIFIER),
        Ok(scratch.join("data").join(EXPECTED_IDENTIFIER))
    );
    for identifier in [
        "com.example.mediatagger",
        "../x",
        "com.example.mediatagger.gpui.dev",
    ] {
        let error = profile_directory(scratch, identifier).expect_err(identifier);
        assert!(
            error.starts_with("Refusing unsafe GPUI app data cleanup: "),
            "{error}"
        );
    }
    assert_eq!(
        profile_directory(Path::new("relative"), EXPECTED_IDENTIFIER),
        Err("Refusing: the session scratch path is not absolute.".to_owned())
    );
    assert_eq!(
        profile_directory(Path::new("/tmp/other"), EXPECTED_IDENTIFIER),
        Err("Refusing: the session scratch path is not a GPUI controller root.".to_owned())
    );
}

#[test]
fn copy_corrupt_and_touch_change_files_of_the_session_only() {
    let session = session(json!({}));
    let tmp = Some(session.tmp.as_path());
    let m = &session.manifest;

    let stash = copy_media(m, "a.png", "../stash/a.png", false, tmp).expect("copy");
    assert_eq!(stash, session.scratch.join("stash").join("a.png"));
    let error = copy_media(m, "a.png", "../stash/a.png", false, tmp).expect_err("EEXIST");
    assert!(error.contains("EEXIST"), "{error}");
    copy_media(m, "a.png", "../stash/a.png", true, tmp).expect("overwrite");

    let damage = Corruption {
        offset: 10,
        length: 5,
        fill: 0xff,
        truncate: None,
    };
    corrupt_media(m, "a.png", damage, tmp).expect("corrupt");
    let bytes = fs::read(session.media.join("a.png")).expect("read");
    assert_eq!(bytes.len(), 200);
    assert_eq!(bytes[8..17], [7, 7, 255, 255, 255, 255, 255, 7, 7]);
    let cut = Corruption {
        truncate: Some(50),
        ..Corruption::default()
    };
    corrupt_media(m, "a.png", cut, tmp).expect("truncate");
    assert_eq!(
        fs::metadata(session.media.join("a.png"))
            .expect("metadata")
            .len(),
        50
    );
    for (corruption, message) in [
        (cut, "below the size"),
        (
            Corruption {
                offset: 60,
                ..Corruption::default()
            },
            "past the end",
        ),
        (
            Corruption {
                length: 0,
                ..Corruption::default()
            },
            "length at least 1",
        ),
    ] {
        let error = corrupt_media(m, "a.png", corruption, tmp).expect_err(message);
        assert!(error.contains(message), "{error}");
    }
    let error = corrupt_media(m, "../owner", Corruption::default(), tmp).expect_err("owner");
    assert!(error.contains("control file"), "{error}");

    copy_media(m, "../stash/a.png", "a.png", true, tmp).expect("copy back");
    assert_eq!(
        fs::metadata(session.media.join("a.png"))
            .expect("metadata")
            .len(),
        200
    );

    touch_media(m, "a.png", 1_577_881_800.0, tmp).expect("touch");
    assert_eq!(
        fs::metadata(session.media.join("a.png"))
            .expect("metadata")
            .mtime(),
        1_577_881_800
    );
    let error = touch_media(m, "a.png", f64::NAN, tmp).expect_err("NaN");
    assert!(error.contains("seconds"), "{error}");
    fs::create_dir(session.media.join("dir")).expect("create dir");
    let error = touch_media(m, "dir", 1.0, tmp).expect_err("a directory");
    assert!(error.contains("not a regular file"), "{error}");
}

#[test]
fn the_database_is_read_only_and_only_while_the_application_is_not_running() {
    let session = session(json!({ "appPid": 4242 }));
    let tmp = Some(session.tmp.as_path());
    let m = &session.manifest;
    let error = read_db(m, &dead, tmp).expect_err("no database yet");
    assert!(error.contains("ENOENT"), "{error}");

    let writer = Connection::open(session.app_data.join("media.db")).expect("create the database");
    writer
        .execute_batch(
            "CREATE TABLE assets (id INTEGER PRIMARY KEY, file_name TEXT, size REAL, data BLOB);
             INSERT INTO assets (file_name, size, data) VALUES ('a.png', 1.5, x'0102'), ('b.png', NULL, NULL);",
        )
        .expect("fill");
    drop(writer);

    let error = read_db(m, &|_| true, tmp).expect_err("running");
    assert!(error.contains("(pid 4242) is running"), "{error}");
    let own = session.with("appPid", json!(std::process::id()));
    let error = read_db(&own, &process_alive_i64, tmp).expect_err("this process");
    assert!(error.contains("is running"), "{error}");

    let rows = query_db(
        m,
        "SELECT file_name, size, data FROM assets WHERE id > ? ORDER BY id",
        &[json!(0)],
        &dead,
        tmp,
    )
    .expect("query");
    assert_eq!(
        Value::from(rows),
        json!([
            { "file_name": "a.png", "size": 1.5, "data": [1, 2] },
            { "file_name": "b.png", "size": null, "data": null }
        ])
    );
    let connection = read_db(m, &dead, tmp).expect("open");
    let error = connection
        .execute("DELETE FROM assets", [])
        .expect_err("read only");
    assert!(error.to_string().contains("readonly"), "{error}");
    drop(connection);
    let error =
        read_db(&session.with("status", json!("stopped")), &dead, tmp).expect_err("stopped");
    assert!(error.contains("was stopped"), "{error}");
}

fn process_alive_i64(pid: i64) -> bool {
    process_alive(pid)
}

#[test]
fn a_process_that_has_exited_is_not_alive_this_one_is() {
    let mut child = Command::new("sh")
        .args(["-c", "exit 0"])
        .spawn()
        .expect("spawn");
    let pid = i64::from(child.id());
    child.wait().expect("wait");
    assert!(!process_alive(pid));
    assert!(process_alive(i64::from(std::process::id())));
}

#[test]
fn the_manifest_is_read_from_the_evidence_folder() {
    let folder = tempfile::tempdir().expect("temporary directory");
    fs::write(
        folder.path().join("session.json"),
        json!({ "id": ID, "status": "ready" }).to_string(),
    )
    .expect("write");
    assert_eq!(
        read_manifest(folder.path()),
        Ok(json!({ "id": ID, "status": "ready" }))
    );
    assert!(read_manifest(&folder.path().join("missing"))
        .expect_err("missing")
        .contains("ENOENT"));
}

#[test]
fn a_large_seed_is_written_into_an_empty_media_directory_of_the_session_only() {
    let session = session(json!({}));
    let tmp = Some(session.tmp.as_path());
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let m = &session.manifest;
    let error = seed_session_media(&repo, m, "control", tmp).expect_err("not large");
    assert!(error.contains("only a large:<n> seed"), "{error}");
    let error = seed_session_media(&repo, m, "large:3", tmp).expect_err("not empty");
    assert!(error.contains("not empty"), "{error}");
    fs::remove_file(session.media.join("a.png")).expect("remove");
    let error = seed_session_media(
        &repo,
        &session.with("id", json!("c".repeat(32))),
        "large:3",
        tmp,
    )
    .expect_err("another session");
    assert!(error.contains("another session"), "{error}");
    assert_eq!(seed_session_media(&repo, m, "large:3", tmp), Ok(3));
    assert_eq!(
        fsx::read_names(&session.media.join("part-00")).expect("read"),
        ["large-000001.png", "large-000002.png", "large-000003.png"]
    );
}

#[test]
fn the_thumbnail_count_reads_the_profiles_finished_jpegs_only() {
    let session = session(json!({}));
    let tmp = Some(session.tmp.as_path());
    assert_eq!(thumbnail_file_count(&session.manifest, tmp), Ok(0));
    let thumbs = session.app_data.join("thumbs");
    fs::create_dir(&thumbs).expect("create thumbs");
    for name in ["a.jpg", "b.jpg", "c.tmp.jpg", "notes.txt"] {
        fs::write(thumbs.join(name), "x").expect("write");
    }
    assert_eq!(thumbnail_file_count(&session.manifest, tmp), Ok(2));
    let error =
        thumbnail_file_count(&session.with("status", json!("stopped")), tmp).expect_err("stopped");
    assert!(error.contains("was stopped"), "{error}");
}
