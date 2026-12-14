//! `cargo xtask gpui:build:e2e [--release]`: the GPUI adapter for the isolated E2E profile
//! (ADR 0036). The identifier is baked in at build time
//! (`src-gpui/crates/media_tagger_gpui/build.rs`) and the build has its own target directory, so
//! the binary of `gpui:dev` is never replaced and never opens the E2E profile. `--release`
//! builds the same profile optimized beside it, for measurements. Plain cargo, never mold
//! (ADR 0065).
//!
//! A guard file (docs/architecture/system-overview.md, "Protected guard files"): the identifier,
//! the window title, the target directory and the check of the baked identifier stay as they are.

use std::{
    ffi::OsString,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use crate::{process, USAGE};

/// The identifier of the E2E profile.
pub const E2E_IDENTIFIER: &str = "com.example.mediatagger.gpui.e2e";
/// The window title of the E2E profile.
pub const E2E_WINDOW_TITLE: &str = "Tagrove GPUI E2E";

const SOURCE_DIR: &str = "src-gpui/crates/media_tagger_gpui/src";

/// The target directory of the E2E profile.
pub fn target_dir(root: &Path) -> PathBuf {
    root.join("src-gpui/target-e2e")
}

/// The E2E binary: `debug/`, or `release/` for a measurement build.
pub fn binary(root: &Path, release: bool) -> PathBuf {
    target_dir(root)
        .join(if release { "release" } else { "debug" })
        .join("media_tagger_gpui")
}

/// `cargo xtask gpui:build:e2e [--release]`.
pub fn main(root: &Path, args: &[OsString]) -> u8 {
    let Ok(release) = parse_args(args) else {
        eprintln!("error: Usage: cargo xtask gpui:build:e2e [--release]");
        return USAGE;
    };
    match build(root, release) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("error: {message}");
            1
        }
    }
}

/// Nothing, or `--release` alone: whether to build the release binary.
pub fn parse_args(args: &[OsString]) -> Result<bool, ()> {
    match args {
        [] => Ok(false),
        [only] if only == "--release" => Ok(true),
        _ => Err(()),
    }
}

/// Refuses an identifier that is not an E2E one or that `profile_source` (`profile.rs` and
/// `identity.rs`) does not name, a source without the E2E window title, and a target directory
/// that is the development one or not called `target-e2e`.
pub fn validate(
    identifier: &str,
    profile_source: &str,
    target_dir: &Path,
    dev_target_dir: &Path,
) -> Result<(), String> {
    if !identifier.ends_with(".gpui.e2e") || !profile_source.contains(&format!("\"{identifier}\""))
    {
        return Err(format!(
            "Refusing GPUI E2E build: profile.rs does not allow the isolated identifier {identifier}"
        ));
    }
    if !profile_source.contains(&format!("\"{E2E_WINDOW_TITLE}\"")) {
        return Err(format!(
            "Refusing GPUI E2E build without isolated window title: {E2E_WINDOW_TITLE}"
        ));
    }
    if target_dir == dev_target_dir || !target_dir.as_os_str().as_bytes().ends_with(b"/target-e2e")
    {
        return Err(format!(
            "Refusing GPUI E2E build with unsafe target directory: {}",
            target_dir.display()
        ));
    }
    Ok(())
}

/// `profile.rs` (the profiles) and `identity.rs` (their identifiers, shared with `build.rs`)
/// of `root`, joined.
pub fn profile_source(root: &Path) -> Result<String, String> {
    let mut texts = Vec::new();
    for file in ["profile.rs", "identity.rs"] {
        let path = root.join(SOURCE_DIR).join(file);
        texts.push(
            std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?,
        );
    }
    Ok(texts.join("\n"))
}

/// Builds the E2E binary after the guards and checks the identifier it reports.
pub fn build(root: &Path, release: bool) -> Result<(), String> {
    let target_dir = target_dir(root);
    validate(
        E2E_IDENTIFIER,
        &profile_source(root)?,
        &target_dir,
        &root.join("src-gpui/target"),
    )?;
    let binary = binary(root, release);
    process::remove_file_if_present(&binary)?;

    let mut cargo = process::command(root, "cargo");
    cargo
        .arg("build")
        .arg("--manifest-path")
        .arg(root.join("src-gpui/Cargo.toml"))
        .args(["--locked", "-p", "media_tagger_gpui"])
        .args(release.then_some("--release"))
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("MEDIATAGGER_GPUI_IDENTIFIER", E2E_IDENTIFIER);
    if !process::status(&mut cargo).is_ok_and(|status| status.success()) {
        return Err("GPUI E2E build failed".to_owned());
    }
    if !binary.exists() {
        return Err(format!(
            "GPUI E2E build did not create the isolated binary: {}",
            binary.display()
        ));
    }

    let baked = process::baked_identifier(&binary);
    if baked != E2E_IDENTIFIER {
        process::remove_file_if_present(&binary)?;
        return Err(format!(
            "GPUI E2E build produced a binary for {baked:?} instead of {E2E_IDENTIFIER}"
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

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    const TARGET: &str = "/r/src-gpui/target-e2e";
    const DEV: &str = "/r/src-gpui/target";

    #[test]
    fn nothing_or_release_alone_is_accepted() {
        assert_eq!(parse_args(&[]), Ok(false));
        assert_eq!(parse_args(&os(&["--release"])), Ok(true));
        for args in [&["--debug"][..], &["--release", "--release"], &["release"]] {
            assert_eq!(parse_args(&os(args)), Err(()), "{args:?}");
        }
    }

    #[test]
    fn the_checkout_names_the_e2e_identifier_and_title() {
        let source = profile_source(checkout()).expect("the profile source");
        assert_eq!(
            validate(E2E_IDENTIFIER, &source, Path::new(TARGET), Path::new(DEV)),
            Ok(())
        );
    }

    #[test]
    fn an_identifier_that_is_not_e2e_or_not_named_is_refused() {
        let source = profile_source(checkout()).expect("the profile source");
        for identifier in [
            "com.example.mediatagger.gpui.dev",
            "com.example.other.gpui.e2e",
        ] {
            let refused = validate(identifier, &source, Path::new(TARGET), Path::new(DEV))
                .expect_err(identifier);
            assert_eq!(
                refused,
                format!(
                    "Refusing GPUI E2E build: profile.rs does not allow the isolated identifier {identifier}"
                )
            );
        }
    }

    #[test]
    fn a_source_without_the_window_title_is_refused() {
        let source = profile_source(checkout())
            .expect("the profile source")
            .replace(E2E_WINDOW_TITLE, "removed");
        assert_eq!(
            validate(E2E_IDENTIFIER, &source, Path::new(TARGET), Path::new(DEV)),
            Err(
                "Refusing GPUI E2E build without isolated window title: Tagrove GPUI E2E"
                    .to_owned()
            )
        );
    }

    #[test]
    fn the_development_target_or_another_name_is_refused() {
        let source = profile_source(checkout()).expect("the profile source");
        for (target, dev) in [(DEV, DEV), ("/r/src-gpui/target-e2e2", DEV), (DEV, "/r/x")] {
            let refused = validate(E2E_IDENTIFIER, &source, Path::new(target), Path::new(dev))
                .expect_err(target);
            assert_eq!(
                refused,
                format!("Refusing GPUI E2E build with unsafe target directory: {target}")
            );
        }
    }

    #[test]
    fn the_binaries_live_in_the_e2e_target_directory() {
        let root = Path::new("/r");
        assert_eq!(
            binary(root, false),
            Path::new("/r/src-gpui/target-e2e/debug/media_tagger_gpui")
        );
        assert_eq!(
            binary(root, true),
            Path::new("/r/src-gpui/target-e2e/release/media_tagger_gpui")
        );
    }
}
