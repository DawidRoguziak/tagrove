//! The repository root: the working directory, checked by marker files (ADR 0082). Nothing
//! overrides it, neither a variable nor a flag, because the guards of the build commands rely
//! on it.

use std::path::{Path, PathBuf};

/// Files that only the root of this repository has.
pub const MARKERS: [&str; 3] = [
    "src-gpui/Cargo.toml",
    "rust-toolchain.toml",
    "src-gpui/crates/media_tagger_gpui/src/identity.rs",
];

/// The working directory when it is the repository root.
pub fn current() -> Result<PathBuf, String> {
    let directory = std::env::current_dir()
        .map_err(|error| format!("cannot read the working directory: {error}"))?;
    check(&directory)?;
    Ok(directory)
}

/// Refuses a directory that lacks one of the [`MARKERS`].
pub fn check(directory: &Path) -> Result<(), String> {
    match MARKERS
        .iter()
        .find(|marker| !directory.join(marker).is_file())
    {
        None => Ok(()),
        Some(marker) => Err(format!(
            "run cargo xtask from the repository root ({marker} is missing in {})",
            directory.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_the_root_only_with_every_marker() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let error = check(directory.path()).expect_err("an empty directory is not the root");
        assert!(
            error.starts_with(
                "run cargo xtask from the repository root (src-gpui/Cargo.toml is missing"
            ),
            "{error}"
        );

        for (index, marker) in MARKERS.iter().enumerate() {
            let path = directory.path().join(marker);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("create the parent");
            std::fs::write(&path, "").expect("write the marker");
            assert_eq!(
                check(directory.path()).is_ok(),
                index == MARKERS.len() - 1,
                "{marker}"
            );
        }
    }

    #[test]
    fn the_checkout_is_the_root() {
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        check(&checkout).expect("the checkout has every marker");
    }
}
