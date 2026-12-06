//! Synthetic media of a scenario (port of `e2e/gpui/seed.js`). `control` is four PNGs, one GIF
//! and two MP4s with fixed file names. `empty` is a library with no scan root. `duplicates` is
//! `control` and one more file with the name of the first PNG in a subfolder of the root, so
//! the library holds one duplicate group of two files. `timeline` is 120 plain-colour PNGs made
//! here ([`timeline`]). `startup-roots` is two media roots in the session's media directory,
//! `root-a` and `root-b`; the application adds both and marks only `root-a` for the scan at
//! startup (`seed_media` of the adapter's `scenario.rs`). `broken` is `control` and two more
//! files: a PNG that is not a picture and a small valid MP4 that a test can corrupt later.
//! `tags` is `control` as it stands: the application makes the tag definitions of the scenario
//! before its window opens. `large:<n>` is a generator for the scale tier, no scenario seed: it
//! is not in [`SEEDS`], but [`validate_seed`] and [`seed_media`] accept it.
//!
//! Every byte except the ffmpeg encodes is the same as the JavaScript wrote (the tests pin the
//! digests recorded from it).

pub mod large;
pub mod png;
pub mod timeline;

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{fixtures, fsx};
use large::{large_seed_count, write_large_seed};
use png::plain_png;
use timeline::{timeline_seed_files, TIMELINE_IMAGE_SIZE};

pub const SEEDS: [&str; 7] = [
    "empty",
    "control",
    "duplicates",
    "timeline",
    "startup-roots",
    "broken",
    "tags",
];

pub const CONTROL_PNG_PREFIX: &str = "control";
pub const CONTROL_PNG_COUNT: usize = 4;
pub const CONTROL_PLAYABLE_PREFIX: &str = "control-playable";

/// The gallery order of the control seed, first tile first. The gallery sorts by modification
/// time in whole seconds (newest first) and then by asset ID, and the seed is written within
/// about a second while a scan gives IDs in the order its workers finish, so both seeding
/// paths pin the order with [`pin_control_seed_order`] before the application scans the root.
/// The GIF comes first so the first tile is not one of the four PNGs, and the first three tiles
/// have names that stay apart on the order board.
pub const CONTROL_SEED_ORDER: [&str; 7] = [
    "control-playable.gif",
    "control-1.png",
    "control-2.png",
    "control-3.png",
    "control-4.png",
    "control-playable-1.mp4",
    "control-playable-2.mp4",
];
/// 2020-01-01T12:30:00Z: fixed and in the past, so the run's clock changes nothing. The files
/// lie one minute apart, newest first, between 12:24 and 12:30 UTC, which is one calendar day
/// in every time zone from UTC-12 to UTC+14.
pub const CONTROL_SEED_BASE_SECONDS: i64 = 1_577_881_800;
pub const CONTROL_SEED_STEP_SECONDS: i64 = 60;

/// The duplicate of the `duplicates` seed: `<root>/copy/control-1.png`. It is older than every
/// control seed file, so the seven control tiles keep their places and it is the last tile.
pub const CONTROL_DUPLICATE_DIRECTORY: &str = "copy";
pub const CONTROL_DUPLICATE_NAME: &str = "control-1.png";
pub const CONTROL_DUPLICATE_SECONDS: i64 =
    CONTROL_SEED_BASE_SECONDS - CONTROL_SEED_ORDER.len() as i64 * CONTROL_SEED_STEP_SECONDS;

pub const STARTUP_ROOT_MARKED: &str = "root-a";
pub const STARTUP_ROOT_UNMARKED: &str = "root-b";
/// The PNGs of each root, marked root first.
pub const STARTUP_ROOT_PNG_COUNTS: [(&str, usize); 2] =
    [(STARTUP_ROOT_MARKED, 3), (STARTUP_ROOT_UNMARKED, 2)];

pub const BROKEN_PNG_NAME: &str = "broken-image.png";
pub const BROKEN_MP4_NAME: &str = "broken-later.mp4";
/// Older than every control file.
pub const BROKEN_PNG_SECONDS: i64 = CONTROL_DUPLICATE_SECONDS - CONTROL_SEED_STEP_SECONDS;
pub const BROKEN_MP4_SECONDS: i64 = BROKEN_PNG_SECONDS - CONTROL_SEED_STEP_SECONDS;

/// The modification time of a control seed file from its name.
pub fn control_seed_modified_seconds(name: &str) -> Result<i64, String> {
    match CONTROL_SEED_ORDER.iter().position(|entry| *entry == name) {
        Some(rank) => Ok(CONTROL_SEED_BASE_SECONDS - rank as i64 * CONTROL_SEED_STEP_SECONDS),
        None => Err(format!(
            "Not a control seed file: {}",
            fsx::json_string(name)
        )),
    }
}

/// `seed` when it names a seed, else the error `validateSeed` threw.
pub fn validate_seed(seed: &str) -> Result<&str, String> {
    if SEEDS.contains(&seed) || large_seed_count(seed)?.is_some() {
        return Ok(seed);
    }
    Err(format!(
        "Unknown seed {}; expected one of {} or large:<n>",
        fsx::json_string(seed),
        SEEDS.join(", ")
    ))
}

fn names(root: &Path) -> Result<Vec<String>, String> {
    fsx::read_names(root).map_err(|error| fsx::node_message(&error, "scandir", root))
}

fn holds_exactly_the_control_seed(root: &Path) -> Result<bool, String> {
    let mut expected: Vec<&str> = CONTROL_SEED_ORDER.to_vec();
    expected.sort_unstable();
    Ok(names(root)? == expected)
}

fn require_the_control_seed(root: &Path, refusal: &str) -> Result<(), String> {
    if holds_exactly_the_control_seed(root)? {
        return Ok(());
    }
    Err(format!(
        "{refusal} a directory that does not hold exactly the control seed: {}",
        root.display()
    ))
}

fn set_times(file: &Path, seconds: i64) -> Result<(), String> {
    fsx::set_times_at(file, seconds as f64)
        .map_err(|error| fsx::node_message(&error, "utime", file))
}

/// Sets the access and modification time of every control seed file in `root` from its name.
/// `root` must hold exactly the control seed, so the rule never touches anything else.
pub fn pin_control_seed_order(root: &Path) -> Result<(), String> {
    require_the_control_seed(root, "Refusing to pin")?;
    for name in CONTROL_SEED_ORDER {
        set_times(&root.join(name), control_seed_modified_seconds(name)?)?;
    }
    Ok(())
}

/// Adds the duplicate of the `duplicates` seed to `root`: a copy of the first PNG under the
/// same name in the subfolder `copy`, with a fixed modification time. `root` must hold exactly
/// the control seed, so nothing is ever written into another directory. Returns the path of the
/// new file relative to `root`.
pub fn add_control_duplicate(root: &Path) -> Result<PathBuf, String> {
    require_the_control_seed(root, "Refusing to add a duplicate to")?;
    let directory = root.join(CONTROL_DUPLICATE_DIRECTORY);
    fs::create_dir(&directory).map_err(|error| fsx::node_message(&error, "mkdir", &directory))?;
    let target = directory.join(CONTROL_DUPLICATE_NAME);
    let source = root.join(CONTROL_DUPLICATE_NAME);
    fs::copy(&source, &target)
        .map_err(|error| fsx::node_message_two(&error, "copyfile", &source, &target))?;
    set_times(&target, CONTROL_DUPLICATE_SECONDS)?;
    Ok(Path::new(CONTROL_DUPLICATE_DIRECTORY).join(CONTROL_DUPLICATE_NAME))
}

fn write_timeline_seed(root: &Path) -> Result<(), String> {
    for file in timeline_seed_files() {
        let path = root.join(&file.name);
        fs::write(&path, plain_png(TIMELINE_IMAGE_SIZE, file.color)?)
            .map_err(|error| fsx::node_message(&error, "open", &path))?;
        // A time before the epoch is a real time here (`fs.utimes` wants a `Date` for one).
        set_times(&path, file.seconds)?;
    }
    Ok(())
}

/// Turns a root holding the control seed into the timeline seed: removes the seven control
/// files by name and writes the timeline files. `root` must hold exactly the control seed, so
/// nothing is ever removed from, or written into, another directory. Returns the names.
pub fn replace_control_seed_with_timeline(root: &Path) -> Result<Vec<String>, String> {
    require_the_control_seed(root, "Refusing to replace the media of")?;
    for name in CONTROL_SEED_ORDER {
        let path = root.join(name);
        fs::remove_file(&path).map_err(|error| fsx::node_message(&error, "unlink", &path))?;
    }
    write_timeline_seed(root)?;
    names(root)
}

/// The two roots of the `startup-roots` seed below the media directory, marked root first.
pub fn startup_roots_seed_directories(media: &Path) -> [PathBuf; 2] {
    [STARTUP_ROOT_MARKED, STARTUP_ROOT_UNMARKED].map(|name| media.join(name))
}

fn write_startup_roots_seed(repo: &Path, media: &Path) -> Result<(), String> {
    for (name, count) in STARTUP_ROOT_PNG_COUNTS {
        let root = media.join(name);
        fs::create_dir(&root).map_err(|error| fsx::node_message(&error, "mkdir", &root))?;
        fixtures::copy_png_fixtures(&fixtures::icons_directory(repo), &root, name, count)?;
    }
    Ok(())
}

/// Adds the two files of the `broken` seed to `root`, which must hold exactly the control
/// seed: a PNG that is not a picture (the PNG signature and then bytes no decoder accepts) and
/// a valid MP4 of one second, both older than every control file. Returns their names.
pub fn add_broken_files(root: &Path) -> Result<[&'static str; 2], String> {
    require_the_control_seed(root, "Refusing to add broken files to")?;
    let png = root.join(BROKEN_PNG_NAME);
    let mut bytes = png::SIGNATURE.to_vec();
    bytes.extend("this is not a picture ".repeat(8).bytes());
    fs::write(&png, bytes).map_err(|error| fsx::node_message(&error, "open", &png))?;
    let mp4 = root.join(BROKEN_MP4_NAME);
    fixtures::run_ffmpeg(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=64x48:rate=8",
        "-t",
        "1",
        "-c:v",
        "mpeg4",
        "-q:v",
        "8",
        "-an",
        "-y",
        &mp4.to_string_lossy(),
    ])?;
    set_times(&png, BROKEN_PNG_SECONDS)?;
    set_times(&mp4, BROKEN_MP4_SECONDS)?;
    Ok([BROKEN_PNG_NAME, BROKEN_MP4_NAME])
}

/// Writes the media of `seed` into `root` and returns the sorted names at its top level.
///
/// Callers own `root`: a fresh, empty temporary directory, removed by them even on failure.
/// `repo` is the repository root (the PNG fixtures are its packaging icons). `template` is a
/// directory the caller owns for the life of the session (the driver passes
/// `<scratch>/seed-template`, which the scratch cleanup removes): the ffmpeg media of the
/// control seeds are encoded into it once and copied from it on every later seeding.
pub fn seed_media(
    repo: &Path,
    root: &Path,
    seed: &str,
    template: Option<&Path>,
) -> Result<Vec<String>, String> {
    validate_seed(seed)?;
    if !names(root)?.is_empty() {
        return Err(format!(
            "Refusing to seed a directory that is not empty: {}",
            root.display()
        ));
    }
    if seed == "empty" {
        return Ok(Vec::new());
    }
    if let Some(count) = large_seed_count(seed)? {
        write_large_seed(root, count)?;
        return names(root);
    }
    if seed == "startup-roots" {
        write_startup_roots_seed(repo, root)?;
        return names(root);
    }
    if seed == "timeline" {
        write_timeline_seed(root)?;
        return names(root);
    }
    fixtures::copy_png_fixtures(
        &fixtures::icons_directory(repo),
        root,
        CONTROL_PNG_PREFIX,
        CONTROL_PNG_COUNT,
    )?;
    fixtures::create_playable_fixtures(root, CONTROL_PLAYABLE_PREFIX, template)?;
    pin_control_seed_order(root)?;
    if seed == "duplicates" {
        add_control_duplicate(root)?;
    }
    if seed == "broken" {
        add_broken_files(root)?;
    }
    names(root)
}

#[cfg(test)]
mod tests;
