//! `large:<n>`: n distinct 8x8 PNGs `large-000001.png` ... in subfolders of 5,000 files, one
//! second apart in modification time from 2020-01-01T12:30:00Z back, so the gallery order is
//! the order of the numbers. Each file has its own colour (the number as red, green and blue
//! bytes), so no two files are duplicates and a scan indexes n assets. Nothing is checked in.
//! A generator for the scale tier, no scenario seed (`LARGE_SEED` of `seed.js`).

use std::{fs, path::Path};

use super::{png::plain_png, CONTROL_SEED_BASE_SECONDS};
use crate::fsx;

pub const LARGE_SEED_MAX: usize = 100_000;
pub const LARGE_SEED_FILES_PER_DIRECTORY: usize = 5_000;

/// n of `large:<n>` (1 to 999,999 by the pattern; at most [`LARGE_SEED_MAX`]), `None` for any
/// other seed name.
pub fn large_seed_count(seed: &str) -> Result<Option<usize>, String> {
    let Some(digits) = seed.strip_prefix("large:") else {
        return Ok(None);
    };
    let well_formed = (1..=6).contains(&digits.len())
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && !digits.starts_with('0');
    if !well_formed {
        return Ok(None);
    }
    let count: usize = digits.parse().map_err(|_| format!("Unknown seed {seed}"))?;
    if count > LARGE_SEED_MAX {
        return Err(format!(
            "The large seed holds at most {LARGE_SEED_MAX} files: {seed}"
        ));
    }
    Ok(Some(count))
}

/// One file of the seed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LargeFile {
    /// Relative to the seeded directory: `part-NN/large-NNNNNN.png`.
    pub path: String,
    pub seconds: i64,
    pub color: [u8; 3],
}

pub fn large_seed_file(index: usize) -> LargeFile {
    let directory = format!("part-{:02}", index / LARGE_SEED_FILES_PER_DIRECTORY);
    LargeFile {
        path: format!("{directory}/large-{:06}.png", index + 1),
        seconds: CONTROL_SEED_BASE_SECONDS - index as i64,
        color: [
            (index & 0xff) as u8,
            ((index >> 8) & 0xff) as u8,
            ((index >> 16) & 0xff) as u8,
        ],
    }
}

fn write_file(root: &Path, index: usize) -> Result<(), String> {
    let LargeFile {
        path,
        seconds,
        color,
    } = large_seed_file(index);
    let file = root.join(path);
    fs::write(&file, plain_png(8, color)?)
        .map_err(|error| fsx::node_message(&error, "open", &file))?;
    fsx::set_times_at(&file, seconds as f64)
        .map_err(|error| fsx::node_message(&error, "utime", &file))
}

/// Writes the files of the seed into `root` (empty), a few threads at a time.
pub fn write_large_seed(root: &Path, count: usize) -> Result<(), String> {
    for part in 0..count.div_ceil(LARGE_SEED_FILES_PER_DIRECTORY) {
        let directory = root.join(format!("part-{part:02}"));
        fs::create_dir_all(&directory)
            .map_err(|error| fsx::node_message(&error, "mkdir", &directory))?;
    }
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 8);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|worker| {
                scope.spawn(move || {
                    (worker..count)
                        .step_by(workers)
                        .try_for_each(|index| write_file(root, index))
                })
            })
            .collect();
        let mut result = Ok(());
        for handle in handles {
            let outcome = handle
                .join()
                .unwrap_or_else(|_| Err("a seed writer panicked".to_owned()));
            if result.is_ok() {
                result = outcome;
            }
        }
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_n_with_n_from_1_to_999999_is_a_large_seed_and_n_is_capped() {
        assert_eq!(large_seed_count("control"), Ok(None));
        assert_eq!(large_seed_count("large:12"), Ok(Some(12)));
        assert_eq!(large_seed_count("large:100000"), Ok(Some(100_000)));
        for seed in [
            "large:",
            "large:0",
            "large:007",
            "large:x",
            "large:1234567",
            "Large:1",
            "large:1 ",
        ] {
            assert_eq!(large_seed_count(seed), Ok(None), "{seed}");
        }
        assert_eq!(
            large_seed_count("large:100001"),
            Err("The large seed holds at most 100000 files: large:100001".to_owned())
        );
    }

    #[test]
    fn a_file_has_a_folder_a_number_a_time_and_a_colour_of_its_own() {
        let first = large_seed_file(0);
        assert_eq!(first.path, "part-00/large-000001.png");
        assert_eq!(first.seconds, 1_577_881_800);
        assert_eq!(first.color, [0, 0, 0]);
        assert_eq!(large_seed_file(5_000).path, "part-01/large-005001.png");
        assert_eq!(large_seed_file(70_000).color, [0x70, 0x11, 0x01]);
        assert_eq!(large_seed_file(99_999).path, "part-19/large-100000.png");
    }

    #[test]
    fn the_seed_writes_n_distinct_files_with_distinct_times() {
        let root = tempfile::tempdir().expect("temporary directory");
        write_large_seed(root.path(), 12).expect("write the seed");
        let mut seen = std::collections::BTreeSet::new();
        for index in 0..12 {
            let LargeFile { path, seconds, .. } = large_seed_file(index);
            let file = root.path().join(path);
            seen.insert(fs::read(&file).expect("read the file"));
            let modified = fs::metadata(&file).expect("metadata");
            assert_eq!(
                std::os::unix::fs::MetadataExt::mtime(&modified),
                seconds,
                "{}",
                file.display()
            );
        }
        assert_eq!(seen.len(), 12);
    }
}
