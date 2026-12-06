use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use super::{
    add_broken_files, add_control_duplicate, control_seed_modified_seconds, large::LARGE_SEED_MAX,
    pin_control_seed_order, png::plain_png, replace_control_seed_with_timeline, seed_media,
    startup_roots_seed_directories, timeline::timeline_seed_files, validate_seed, BROKEN_MP4_NAME,
    BROKEN_PNG_NAME, CONTROL_DUPLICATE_DIRECTORY, CONTROL_DUPLICATE_NAME,
    CONTROL_DUPLICATE_SECONDS, CONTROL_SEED_BASE_SECONDS, CONTROL_SEED_ORDER, SEEDS,
    STARTUP_ROOT_MARKED, STARTUP_ROOT_PNG_COUNTS, STARTUP_ROOT_UNMARKED,
};
use crate::fsx;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fresh() -> tempfile::TempDir {
    tempfile::tempdir().expect("temporary directory")
}

fn seed(root: &Path, seed: &str) -> Result<Vec<String>, String> {
    seed_media(&repository(), root, seed, None)
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One line a file, in the order the JavaScript walked a tree (each directory's names sorted,
/// directories entered in place): `relative, size, whole seconds of the modification time,
/// sha256`. The files ffmpeg encodes (`.gif`, `.mp4`) depend on its version: their size and
/// hash are `-`.
fn listing(root: &Path, relative: &str, pinned: bool, lines: &mut Vec<String>) {
    let directory = root.join(relative);
    for name in fsx::read_names(&directory).expect("read the directory") {
        let path = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        let full = root.join(&path);
        let metadata = fs::metadata(&full).expect("metadata");
        if metadata.is_dir() {
            listing(root, &path, pinned, lines);
            continue;
        }
        let encoded = path.ends_with(".gif") || path.ends_with(".mp4");
        lines.push(format!(
            "{path}\t{}\t{}\t{}",
            if encoded {
                "-".to_owned()
            } else {
                metadata.len().to_string()
            },
            if pinned {
                metadata.mtime().to_string()
            } else {
                "-".to_owned()
            },
            if encoded {
                "-".to_owned()
            } else {
                sha256(&fs::read(&full).expect("read"))
            },
        ));
    }
}

/// The digest of the listing and the number of files. The times of the files of the
/// §startup-roots§ seed are not pinned (they are the time of the copy), so the listing leaves
/// them out.
fn digest(root: &Path, pinned: bool) -> (String, usize) {
    let mut lines = Vec::new();
    listing(root, "", pinned, &mut lines);
    // §lines.join("\n") + "\n"§, which for no file at all is one newline.
    let text = format!("{}\n", lines.join("\n"));
    (sha256(text.as_bytes()), lines.len())
}

// Recorded from `seedMedia` of seed.js (node v26, two runs on two fresh directories gave the
// same values) before it was ported.
const GOLDEN: [(&str, &str, usize); 8] = [
    (
        "empty",
        "01ba4719c80b6fe911b091a7c05124b64eeece964e09c058ef8f9805daca546b",
        0,
    ),
    (
        "control",
        "f92c7f02f26535accd9afe9ec1078f671a1c597761b24495a04ced103e075c44",
        7,
    ),
    (
        "duplicates",
        "1e9621d152586d909edfa75154f3e0fa7423f8b05a3a3cc69216d892290d342d",
        8,
    ),
    (
        "timeline",
        "e81f7e86ec76b40c178fac0fe902a8eb703a9fe21f6d3893ec95e3aa763eb7cf",
        120,
    ),
    (
        "startup-roots",
        "a4205fc8e907964576861b6b6b1bccf72c349525a52a07d9f6bb76223295d4fd",
        5,
    ),
    (
        "broken",
        "106e86e882934b115755113eea2275374cab1eff0047f0ecd6272662ad784ab1",
        9,
    ),
    (
        "tags",
        "f92c7f02f26535accd9afe9ec1078f671a1c597761b24495a04ced103e075c44",
        7,
    ),
    (
        "large:12",
        "d19dc936b8f4d3c6c89d0f8723dcb0dbcfad0def1cc16d051954c28e1db1dfeb",
        12,
    ),
];

fn golden(name: &str) -> (&'static str, usize) {
    let (_, digest, files) = GOLDEN
        .iter()
        .find(|entry| entry.0 == name)
        .expect("a golden");
    (digest, *files)
}

fn assert_golden(root: &Path, name: &str) {
    let (expected, files) = golden(name);
    assert_eq!(
        digest(root, name != "startup-roots"),
        (expected.to_owned(), files),
        "the {name} seed"
    );
}

/// The order the gallery shows: modification time in whole seconds, newest first. Ties would
/// fall to the asset ID, which the scan hands out in no fixed order, so any tie fails.
fn gallery_order(root: &Path) -> Vec<String> {
    let mut entries: Vec<(String, i64)> = fsx::read_names(root)
        .expect("read the root")
        .into_iter()
        .map(|name| {
            let seconds = fs::metadata(root.join(&name)).expect("metadata").mtime();
            (name, seconds)
        })
        .collect();
    let seconds: BTreeSet<i64> = entries.iter().map(|entry| entry.1).collect();
    assert_eq!(seconds.len(), entries.len(), "tied seconds: {entries:?}");
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    entries.into_iter().map(|entry| entry.0).collect()
}

fn write_the_control_names(root: &Path) {
    for name in CONTROL_SEED_ORDER {
        fs::write(root.join(name), name).expect("write a control file");
    }
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    names.sort();
    names
}

#[test]
fn it_knows_the_named_seeds_and_the_large_generator() {
    assert_eq!(
        SEEDS,
        [
            "empty",
            "control",
            "duplicates",
            "timeline",
            "startup-roots",
            "broken",
            "tags"
        ]
    );
    for name in SEEDS {
        assert_eq!(validate_seed(name), Ok(name));
    }
    for name in ["large:1", "large:100000"] {
        assert_eq!(validate_seed(name), Ok(name));
    }
    for name in [
        "",
        "personal",
        "Empty",
        "large:",
        "large:0",
        "large:007",
        "large:x",
    ] {
        let error = validate_seed(name).expect_err(name);
        assert!(error.starts_with("Unknown seed "), "{name}: {error}");
    }
    assert_eq!(
        validate_seed("personal"),
        Err("Unknown seed \"personal\"; expected one of empty, control, duplicates, timeline, startup-roots, broken, tags or large:<n>".to_owned())
    );
    assert_eq!(
        validate_seed(&format!("large:{}", LARGE_SEED_MAX + 1)),
        Err("The large seed holds at most 100000 files: large:100001".to_owned())
    );
}

#[test]
fn the_empty_seed_leaves_the_directory_empty() {
    let root = fresh();
    assert_eq!(seed(root.path(), "empty"), Ok(Vec::new()));
    assert!(fsx::read_names(root.path()).expect("read").is_empty());
    assert_golden(root.path(), "empty");
}

// Needs ffmpeg for the playable fixtures.
#[test]
fn the_control_seed_is_the_media_a_control_session_indexes() {
    let root = fresh();
    let files = seed(root.path(), "control").expect("seed the control media");
    assert_eq!(
        files,
        [
            "control-1.png",
            "control-2.png",
            "control-3.png",
            "control-4.png",
            "control-playable-1.mp4",
            "control-playable-2.mp4",
            "control-playable.gif"
        ]
    );
    for file in &files {
        assert!(
            fs::metadata(root.path().join(file))
                .expect("metadata")
                .len()
                > 0,
            "{file}"
        );
    }
    assert_eq!(gallery_order(root.path()), CONTROL_SEED_ORDER);
    assert_golden(root.path(), "control");
}

// Needs ffmpeg, as the control seed does.
#[test]
fn the_tags_seed_is_the_control_seed_as_it_stands() {
    let root = fresh();
    assert_eq!(
        seed(root.path(), "tags").expect("seed"),
        seed_media_names_of_control()
    );
    assert_golden(root.path(), "tags");
}

fn seed_media_names_of_control() -> Vec<String> {
    sorted(&CONTROL_SEED_ORDER)
}

// Needs ffmpeg, as the control seed does.
#[test]
fn the_duplicates_seed_is_the_control_seed_and_one_more_file_of_the_same_name() {
    let root = fresh();
    let entries = seed(root.path(), "duplicates").expect("seed the duplicates");
    let mut expected: Vec<&str> = CONTROL_SEED_ORDER.to_vec();
    expected.push(CONTROL_DUPLICATE_DIRECTORY);
    assert_eq!(entries, sorted(&expected));
    let directory = root.path().join(CONTROL_DUPLICATE_DIRECTORY);
    assert_eq!(
        fsx::read_names(&directory).expect("read"),
        [CONTROL_DUPLICATE_NAME]
    );
    assert!(CONTROL_SEED_ORDER.contains(&CONTROL_DUPLICATE_NAME));
    assert_eq!(
        fs::read(directory.join(CONTROL_DUPLICATE_NAME)).expect("read the copy"),
        fs::read(root.path().join(CONTROL_DUPLICATE_NAME)).expect("read the original")
    );
    // Older than every control file: the seven control tiles keep their places.
    assert_eq!(
        fs::metadata(directory.join(CONTROL_DUPLICATE_NAME))
            .expect("metadata")
            .mtime(),
        CONTROL_DUPLICATE_SECONDS
    );
    let oldest = CONTROL_SEED_ORDER
        .iter()
        .map(|name| control_seed_modified_seconds(name).expect("a control file"))
        .min()
        .expect("files");
    assert!(CONTROL_DUPLICATE_SECONDS < oldest);
    assert_golden(root.path(), "duplicates");
}

#[test]
fn a_duplicate_is_added_only_to_a_directory_that_holds_exactly_the_control_seed() {
    let root = fresh();
    let refusal = "exactly the control seed";
    assert!(add_control_duplicate(root.path())
        .expect_err("empty")
        .contains(refusal));
    write_the_control_names(root.path());
    fs::write(root.path().join("keep.png"), "x").expect("write");
    assert!(add_control_duplicate(root.path())
        .expect_err("extra")
        .contains(refusal));
    let mut expected: Vec<&str> = CONTROL_SEED_ORDER.to_vec();
    expected.push("keep.png");
    assert_eq!(
        fsx::read_names(root.path()).expect("read"),
        sorted(&expected)
    );
    fs::remove_file(root.path().join("keep.png")).expect("remove");
    assert_eq!(
        add_control_duplicate(root.path()),
        Ok(Path::new(CONTROL_DUPLICATE_DIRECTORY).join(CONTROL_DUPLICATE_NAME))
    );
    // A second call finds more than the control seed and writes nothing.
    assert!(add_control_duplicate(root.path())
        .expect_err("twice")
        .contains(refusal));
}

#[test]
fn the_control_seed_order_is_a_fixed_rule_over_the_file_names() {
    assert_eq!(
        CONTROL_SEED_ORDER,
        [
            "control-playable.gif",
            "control-1.png",
            "control-2.png",
            "control-3.png",
            "control-4.png",
            "control-playable-1.mp4",
            "control-playable-2.mp4"
        ]
    );
    let seconds: Vec<i64> = CONTROL_SEED_ORDER
        .iter()
        .map(|name| control_seed_modified_seconds(name).expect("a control file"))
        .collect();
    assert_eq!(seconds[0], CONTROL_SEED_BASE_SECONDS);
    // Strictly older along the gallery order.
    assert!(seconds.windows(2).all(|pair| pair[1] < pair[0]));
    // A fixed instant in the past, not the time of the run.
    const { assert!(CONTROL_SEED_BASE_SECONDS < 1_700_000_000) };
    for name in ["control-5.png", "keep.png", "", "../control-1.png"] {
        assert_eq!(
            control_seed_modified_seconds(name),
            Err(format!(
                "Not a control seed file: {}",
                fsx::json_string(name)
            ))
        );
    }
}

#[test]
fn pinning_gives_the_same_order_whatever_order_and_time_the_files_were_written_in() {
    let forward = fresh();
    let backward = fresh();
    write_the_control_names(forward.path());
    for (index, name) in CONTROL_SEED_ORDER.iter().enumerate().rev() {
        let path = backward.path().join(name);
        fs::write(&path, name).expect("write");
        // A newer write would otherwise come first: fake a spread of write times.
        fsx::set_times_at(&path, 1_900_000_000.0 + index as f64).expect("set times");
    }
    pin_control_seed_order(forward.path()).expect("pin forward");
    pin_control_seed_order(backward.path()).expect("pin backward");
    assert_eq!(gallery_order(forward.path()), CONTROL_SEED_ORDER);
    assert_eq!(gallery_order(backward.path()), CONTROL_SEED_ORDER);
    for name in CONTROL_SEED_ORDER {
        let expected = control_seed_modified_seconds(name).expect("a control file");
        for root in [&forward, &backward] {
            let metadata = fs::metadata(root.path().join(name)).expect("metadata");
            assert_eq!(
                (metadata.mtime(), metadata.atime()),
                (expected, expected),
                "{name}"
            );
        }
    }
}

#[test]
fn pinning_refuses_a_directory_that_does_not_hold_exactly_the_control_seed() {
    let root = fresh();
    let refusal = "exactly the control seed";
    assert!(pin_control_seed_order(root.path())
        .expect_err("empty")
        .contains(refusal));
    for name in &CONTROL_SEED_ORDER[1..] {
        fs::write(root.path().join(name), name).expect("write");
    }
    assert!(pin_control_seed_order(root.path())
        .expect_err("short")
        .contains(refusal));
    fs::write(root.path().join(CONTROL_SEED_ORDER[0]), "x").expect("write");
    fs::write(root.path().join("keep.png"), "x").expect("write");
    let before = fs::metadata(root.path().join("keep.png"))
        .expect("metadata")
        .mtime();
    let error = pin_control_seed_order(root.path()).expect_err("extra");
    assert_eq!(
        error,
        format!(
            "Refusing to pin a directory that does not hold exactly the control seed: {}",
            root.path().display()
        )
    );
    let first = control_seed_modified_seconds(CONTROL_SEED_ORDER[0]).expect("a control file");
    for name in CONTROL_SEED_ORDER.iter().chain(&["keep.png"]) {
        let seconds = fs::metadata(root.path().join(name))
            .expect("metadata")
            .mtime();
        assert_ne!(seconds, first, "{name}");
    }
    assert_eq!(
        fs::metadata(root.path().join("keep.png"))
            .expect("metadata")
            .mtime(),
        before
    );
}

#[test]
fn it_refuses_a_directory_that_already_holds_files_and_an_unknown_seed() {
    let root = fresh();
    fs::write(root.path().join("keep.png"), "x").expect("write");
    for name in SEEDS {
        let error = seed(root.path(), name).expect_err(name);
        assert!(error.contains("not empty"), "{name}: {error}");
    }
    fs::remove_file(root.path().join("keep.png")).expect("remove");
    assert!(seed(root.path(), "personal")
        .expect_err("unknown")
        .contains("Unknown seed"));
    assert!(fsx::read_names(root.path()).expect("read").is_empty());
}

#[test]
fn the_timeline_seed_writes_its_files_with_their_times_the_same_in_every_run() {
    let first = fresh();
    let second = fresh();
    let files = timeline_seed_files();
    let mut names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    names.sort();
    assert_eq!(seed(first.path(), "timeline"), Ok(names.clone()));
    assert_eq!(seed(second.path(), "timeline"), Ok(names));
    for file in &files {
        let bytes = plain_png(64, file.color).expect("a PNG");
        for root in [&first, &second] {
            let path = root.path().join(&file.name);
            assert_eq!(fs::read(&path).expect("read"), bytes, "{}", file.name);
            assert_eq!(
                fs::metadata(&path).expect("metadata").mtime(),
                file.seconds,
                "{}",
                file.name
            );
        }
    }
    // The order the gallery shows the dated files in is the order of the list.
    let dated: Vec<&str> = files
        .iter()
        .filter(|file| file.month != 0)
        .map(|file| file.name.as_str())
        .collect();
    let mut by_time: Vec<(&str, i64)> = dated
        .iter()
        .map(|name| {
            (
                *name,
                fs::metadata(first.path().join(name))
                    .expect("metadata")
                    .mtime(),
            )
        })
        .collect();
    by_time.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    assert_eq!(
        by_time.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        dated
    );
    // The bytes and the times are the ones the JavaScript wrote.
    assert_golden(first.path(), "timeline");
    assert_golden(second.path(), "timeline");
}

#[test]
fn the_timeline_seed_replaces_only_a_directory_that_holds_exactly_the_control_seed() {
    let root = fresh();
    let refusal = "exactly the control seed";
    assert!(replace_control_seed_with_timeline(root.path())
        .expect_err("empty")
        .contains(refusal));
    write_the_control_names(root.path());
    fs::write(root.path().join("keep.png"), "x").expect("write");
    assert!(replace_control_seed_with_timeline(root.path())
        .expect_err("extra")
        .contains(refusal));
    // A refusal removes and writes nothing.
    let mut expected: Vec<&str> = CONTROL_SEED_ORDER.to_vec();
    expected.push("keep.png");
    assert_eq!(
        fsx::read_names(root.path()).expect("read"),
        sorted(&expected)
    );
    fs::remove_file(root.path().join("keep.png")).expect("remove");

    let mut names: Vec<String> = timeline_seed_files()
        .into_iter()
        .map(|file| file.name)
        .collect();
    names.sort();
    assert_eq!(
        replace_control_seed_with_timeline(root.path()),
        Ok(names.clone())
    );
    assert_eq!(fsx::read_names(root.path()).expect("read"), names);
    // A second call finds no control seed and touches nothing.
    assert!(replace_control_seed_with_timeline(root.path())
        .expect_err("twice")
        .contains(refusal));
    assert_eq!(fsx::read_names(root.path()).expect("read"), names);
}

#[test]
fn the_startup_roots_seed_is_two_roots_with_their_own_pngs() {
    let root = fresh();
    assert_eq!(
        seed(root.path(), "startup-roots"),
        Ok(vec![
            STARTUP_ROOT_MARKED.to_owned(),
            STARTUP_ROOT_UNMARKED.to_owned()
        ])
    );
    for (name, count) in STARTUP_ROOT_PNG_COUNTS {
        let files = fsx::read_names(&root.path().join(name)).expect("read the root");
        assert_eq!(files.len(), count, "{name}");
        assert!(files.iter().all(|file| file.ends_with(".png")), "{name}");
    }
    assert_eq!(
        startup_roots_seed_directories(root.path()),
        [root.path().join("root-a"), root.path().join("root-b")]
    );
    assert_golden(root.path(), "startup-roots");
}

// Needs ffmpeg, as the control seed does.
#[test]
fn the_broken_seed_is_the_control_seed_a_corrupt_png_and_a_valid_mp4() {
    let root = fresh();
    let files = seed(root.path(), "broken").expect("seed the broken media");
    let mut expected: Vec<&str> = CONTROL_SEED_ORDER.to_vec();
    expected.extend([BROKEN_PNG_NAME, BROKEN_MP4_NAME]);
    assert_eq!(files, sorted(&expected));
    let png = fs::read(root.path().join(BROKEN_PNG_NAME)).expect("read the PNG");
    assert_eq!(png[..8], super::png::SIGNATURE);
    assert!(image::load_from_memory_with_format(&png, image::ImageFormat::Png).is_err());
    let mp4 = fs::read(root.path().join(BROKEN_MP4_NAME)).expect("read the MP4");
    assert_eq!(&mp4[4..8], b"ftyp");
    // The control tiles keep their places: both extra files are older than all of them.
    let oldest = control_seed_modified_seconds(CONTROL_SEED_ORDER[6]).expect("a control file");
    for name in [BROKEN_PNG_NAME, BROKEN_MP4_NAME] {
        assert!(
            fs::metadata(root.path().join(name))
                .expect("metadata")
                .mtime()
                < oldest,
            "{name}"
        );
    }
    assert!(add_broken_files(root.path())
        .expect_err("twice")
        .contains("exactly the control seed"));
    assert_golden(root.path(), "broken");
}

#[test]
fn the_large_seed_is_n_files_and_the_same_bytes_as_the_javascript_wrote() {
    let root = fresh();
    let names = seed(root.path(), "large:12").expect("seed");
    assert_eq!(names, ["part-00"]);
    assert_golden(root.path(), "large:12");
}
