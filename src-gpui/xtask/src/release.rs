//! `cargo xtask build:release`: the release binary of Tagrove (epic E22, ADR 0059), the GPUI
//! adapter with the release identifier, optimized, in the workspace's own target directory.
//! The identifier is the one the Tauri release used, so the binary opens the user's library;
//! `src-gpui/crates/media_tagger_gpui/build.rs` accepts it only in a release build. The
//! packages bake the same identifier (or the publisher's appId for the published Flatpak) with
//! their own cargo call. Plain cargo, never mold (ADR 0065).
//!
//! A guard file (docs/architecture/system-overview.md, "Protected guard files"): the identifier,
//! the target directory and the check of the baked identifier stay as they are.

use std::{ffi::OsString, os::unix::ffi::OsStrExt, path::Path};

use crate::{process, USAGE};

/// The identifier of the release profile, the user's library.
pub const RELEASE_IDENTIFIER: &str = "com.example.mediatagger";

const IDENTITY_FILE: &str = "src-gpui/crates/media_tagger_gpui/src/identity.rs";
const TARGET_DIR: &str = "src-gpui/target";
const E2E_TARGET_DIR: &str = "src-gpui/target-e2e";
const BINARY: &str = "src-gpui/target/release/media_tagger_gpui";

/// `cargo xtask build:release`, which takes no argument.
pub fn main(root: &Path, args: &[OsString]) -> u8 {
    if !args.is_empty() {
        eprintln!("error: Usage: cargo xtask build:release");
        return USAGE;
    }
    match build(root) {
        Ok(()) => {
            println!("Release binary for {RELEASE_IDENTIFIER}: {BINARY}");
            0
        }
        Err(message) => {
            eprintln!("error: {message}");
            1
        }
    }
}

/// Refuses an `identity.rs` that does not spell the release identifier, and a target
/// directory that is the E2E one or not called `target`.
pub fn validate(identity: &str, target_dir: &Path, e2e_target_dir: &Path) -> Result<(), String> {
    if !identity.contains(&format!(
        "pub const RELEASE_IDENTIFIER: &str = \"{RELEASE_IDENTIFIER}\";"
    )) {
        return Err(format!(
            "Refusing release build: identity.rs does not name the release identifier {RELEASE_IDENTIFIER}"
        ));
    }
    if target_dir == e2e_target_dir || !target_dir.as_os_str().as_bytes().ends_with(b"/target") {
        return Err(format!(
            "Refusing release build with an unexpected target directory: {}",
            target_dir.display()
        ));
    }
    Ok(())
}

fn build(root: &Path) -> Result<(), String> {
    let identity = std::fs::read_to_string(root.join(IDENTITY_FILE))
        .map_err(|error| format!("cannot read {IDENTITY_FILE}: {error}"))?;
    let target_dir = root.join(TARGET_DIR);
    validate(&identity, &target_dir, &root.join(E2E_TARGET_DIR))?;
    let binary = root.join(BINARY);
    process::remove_file_if_present(&binary)?;

    let mut cargo = process::command(root, "cargo");
    cargo
        .arg("build")
        .arg("--manifest-path")
        .arg(root.join("src-gpui/Cargo.toml"))
        .args(["--locked", "--release", "-p", "media_tagger_gpui"])
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("MEDIATAGGER_GPUI_IDENTIFIER", RELEASE_IDENTIFIER);
    if !process::status(&mut cargo).is_ok_and(|status| status.success()) {
        return Err("Release build failed".to_owned());
    }
    if !binary.exists() {
        return Err(format!(
            "Release build did not create the binary: {}",
            binary.display()
        ));
    }

    let baked = process::baked_identifier(&binary);
    if baked != RELEASE_IDENTIFIER {
        process::remove_file_if_present(&binary)?;
        return Err(format!(
            "Release build produced a binary for {baked:?} instead of {RELEASE_IDENTIFIER}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkout() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    #[test]
    fn the_checkout_names_the_release_identifier_and_its_target_directory() {
        let identity = std::fs::read_to_string(checkout().join(IDENTITY_FILE)).expect("identity");
        assert_eq!(
            validate(
                &identity,
                Path::new("/r/src-gpui/target"),
                Path::new("/r/src-gpui/target-e2e")
            ),
            Ok(())
        );
    }

    #[test]
    fn an_identity_file_without_the_release_identifier_is_refused() {
        let identity = std::fs::read_to_string(checkout().join(IDENTITY_FILE)).expect("identity");
        let other = identity.replace("\"com.example.mediatagger\"", "\"com.example.other\"");
        let refused = validate(
            &other,
            Path::new("/r/src-gpui/target"),
            Path::new("/r/src-gpui/target-e2e"),
        )
        .expect_err("another identifier");
        assert!(refused.starts_with("Refusing release build"), "{refused}");
    }

    #[test]
    fn a_target_directory_that_is_the_e2e_one_or_not_target_is_refused() {
        let identity = format!("pub const RELEASE_IDENTIFIER: &str = \"{RELEASE_IDENTIFIER}\";");
        for (target, e2e) in [
            ("/r/src-gpui/target", "/r/src-gpui/target"),
            ("/r/src-gpui/target-e2e", "/r/src-gpui/target-e2e2"),
            ("/r/src-gpui/release", "/r/src-gpui/target-e2e"),
        ] {
            let refused = validate(&identity, Path::new(target), Path::new(e2e)).expect_err(target);
            assert_eq!(
                refused,
                format!("Refusing release build with an unexpected target directory: {target}")
            );
        }
    }
}
