use std::{fs, os::unix::fs::symlink, path::Path};

use tempfile::TempDir;

use super::*;

const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn tmp() -> PathBuf {
    real_tmpdir().expect("the temporary directory")
}

/// A scratch root with the given owner mark and name prefix, removed with the guard.
fn scratch_root(owner: &str, prefix: &str) -> TempDir {
    let root = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(tmp())
        .expect("scratch root");
    fs::write(root.path().join("owner"), owner).expect("owner mark");
    root
}

// gpui-control-support.test.js: "removes only its own marked scratch root".
#[test]
fn removes_only_its_own_marked_scratch_root() {
    let tmpdir = tmp();
    let owned = scratch_root(ID, SCRATCH_PREFIX);
    let foreign_owner = scratch_root(&"b".repeat(32), SCRATCH_PREFIX);
    let app_control = scratch_root(ID, "media-tagger-control-");
    let unmarked = tempfile::Builder::new()
        .prefix(SCRATCH_PREFIX)
        .tempdir_in(&tmpdir)
        .expect("unmarked");
    let nested = owned.path().join(format!("{SCRATCH_PREFIX}nested"));
    fs::create_dir(&nested).expect("nested");
    fs::write(nested.join("owner"), ID).expect("nested owner");
    let link = tmpdir.join(format!("{SCRATCH_PREFIX}link-{}", std::process::id()));
    symlink(owned.path(), &link).expect("link");
    let _link_guard = RemoveOnDrop(link.clone());

    for root in [
        foreign_owner.path(),
        app_control.path(),
        unmarked.path(),
        nested.as_path(),
        link.as_path(),
    ] {
        let error = remove_owned_scratch(&tmpdir, root, ID).expect_err(&root.display().to_string());
        assert!(
            error.contains("Refusing unsafe") || error.contains("ENOENT"),
            "{}: {error}",
            root.display()
        );
    }
    assert_eq!(
        remove_owned_scratch(&tmpdir, owned.path(), "../other"),
        Err("Expected a session ID from start.".to_owned())
    );
    for root in [
        foreign_owner.path(),
        app_control.path(),
        unmarked.path(),
        nested.as_path(),
    ] {
        assert!(root.is_dir(), "{}", root.display());
    }

    remove_owned_scratch(&tmpdir, owned.path(), ID).expect("its own root");
    assert!(!owned.path().exists());
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

// gpui-control-support.test.js: "a scenario reset touches the profile and the media directory
// only".
#[test]
fn a_scenario_reset_touches_the_profile_and_the_media_directory_only() {
    let tmpdir = tmp();
    let root = scratch_root(ID, SCRATCH_PREFIX);
    let root = root.path();
    let profile = root.join("data").join(EXPECTED_IDENTIFIER);
    let neighbour = root.join("data").join("com.example.mediatagger.e2e");
    for directory in [
        profile.clone(),
        neighbour.clone(),
        root.join("media"),
        root.join("config"),
    ] {
        fs::create_dir_all(directory).expect("directory");
    }
    for file in [
        profile.join("media.db"),
        neighbour.join("media.db"),
        root.join("media").join("old.png"),
        root.join("config").join("keep"),
    ] {
        fs::write(file, "x").expect("file");
    }

    assert_eq!(
        reset_scenario_state(&tmpdir, root, ID, EXPECTED_IDENTIFIER),
        Ok((profile.clone(), root.join("media")))
    );

    assert!(!profile.exists());
    assert_eq!(fs::read_dir(root.join("media")).expect("media").count(), 0);
    assert_eq!(
        fs::read_to_string(neighbour.join("media.db")).expect("neighbour"),
        "x"
    );
    assert_eq!(
        fs::read_to_string(root.join("config").join("keep")).expect("config"),
        "x"
    );
    assert_eq!(fs::read_to_string(root.join("owner")).expect("owner"), ID);

    for identifier in [
        "com.example.mediatagger",
        "com.example.mediatagger.e2e",
        "..",
        "",
    ] {
        let error = profile_directory(root, identifier).expect_err(identifier);
        assert!(
            error.starts_with("Refusing unsafe GPUI app data cleanup"),
            "{error}"
        );
        let error = reset_scenario_state(&tmpdir, root, ID, identifier).expect_err(identifier);
        assert!(
            error.starts_with("Refusing unsafe GPUI app data cleanup"),
            "{error}"
        );
    }
    let error = reset_scenario_state(&tmpdir, root, &"b".repeat(32), EXPECTED_IDENTIFIER)
        .expect_err("another session");
    assert!(error.starts_with("Refusing unsafe"), "{error}");
    assert_eq!(
        fs::read_to_string(neighbour.join("media.db")).expect("neighbour"),
        "x"
    );
}

#[test]
fn a_scratch_path_is_absolute_and_carries_the_prefix() {
    let good = format!("/tmp/{SCRATCH_PREFIX}abc");
    assert_eq!(assert_scratch_path(Some(&good)), Ok(good.as_str()));
    assert_eq!(
        assert_scratch_path(Some(&format!("{good}/"))),
        Ok(format!("{good}/").as_str())
    );
    for relative in [None, Some(""), Some("relative/root")] {
        assert_eq!(
            assert_scratch_path(relative),
            Err("Refusing: the session scratch path is not absolute.".to_owned())
        );
    }
    assert_eq!(
        assert_scratch_path(Some("/tmp/media-tagger-control-abc")),
        Err("Refusing: the session scratch path is not a GPUI controller root.".to_owned())
    );
}

// Moved from session_files with the function (stage 5a).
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
