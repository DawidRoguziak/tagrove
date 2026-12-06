//! The identifier rule shared by `build.rs` and `profile.rs` (epic E22, ADR 0059).
//!
//! `build.rs` includes this file with `#[path]`, because `cargo test` does not test a
//! build script; the crate compiles it as `identity` and tests it there. It depends on
//! nothing but `std`.

/// The release profile: the identifier the Tauri release used, so the GPUI binary opens
/// the same library (`${XDG_DATA_HOME:-~/.local/share}/com.example.mediatagger/`).
pub const RELEASE_IDENTIFIER: &str = "com.example.mediatagger";
/// The dev profile, the default of a build without `MEDIATAGGER_GPUI_IDENTIFIER`.
pub const DEV_IDENTIFIER: &str = "com.example.mediatagger.gpui.dev";
/// The E2E profile; a build with it carries the control surface (ADR 0053).
pub const E2E_IDENTIFIER: &str = "com.example.mediatagger.gpui.e2e";

/// How the binary is built: Cargo's `PROFILE` for the build script,
/// `cfg!(debug_assertions)` at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    Debug,
    Release,
}

impl Build {
    /// The build of the running binary.
    #[allow(dead_code)] // build.rs uses `from_cargo_profile` only
    pub const fn current() -> Self {
        if cfg!(debug_assertions) {
            Self::Debug
        } else {
            Self::Release
        }
    }

    /// The build Cargo's `PROFILE` names to a build script: `release` or anything else.
    #[allow(dead_code)] // the crate uses `current` only
    pub fn from_cargo_profile(profile: &str) -> Self {
        if profile == "release" {
            Self::Release
        } else {
            Self::Debug
        }
    }
}

/// `appId` of `packaging/flatpak/publisher.json`: the identifier of the published
/// Flatpak, which the Tauri Flatpak also used. Read without a JSON parser (the build
/// script has no dependency): the first `"appId"` key and its string value.
#[allow(dead_code)] // build.rs uses it; the crate tests it
pub fn publisher_app_id(publisher_json: &str) -> Option<String> {
    let after_key = &publisher_json[publisher_json.find("\"appId\"")? + "\"appId\"".len()..];
    let value = after_key.trim_start().strip_prefix(':')?.trim_start();
    let value = value.strip_prefix('"')?;
    let id = &value[..value.find('"')?];
    is_well_formed(id).then(|| id.to_owned())
}

/// A reverse-DNS identifier: ASCII letters, digits, `.`, `_` and `-`, not empty.
pub fn is_well_formed(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// True for the identifiers of a release: the local release and the publisher's.
pub fn is_release_identifier(identifier: &str, publisher: &str) -> bool {
    identifier == RELEASE_IDENTIFIER || identifier == publisher
}

/// Whether `build.rs` may bake `identifier` into a build of kind `build`: a
/// well-formed identifier, and a release identifier only in a release build, so no
/// debug build can open the user's library. The binary still checks its allowlist at
/// startup (`profile.rs`).
pub fn check_baked(identifier: &str, publisher: &str, build: Build) -> Result<(), String> {
    if !is_well_formed(identifier) {
        return Err(format!(
            "MEDIATAGGER_GPUI_IDENTIFIER must be a reverse-DNS identifier, got {identifier:?}"
        ));
    }
    if is_release_identifier(identifier, publisher) && build != Build::Release {
        return Err(format!(
            "the release identifier {identifier} is baked only into a release build \
             (cargo build --release; cargo xtask build:release); this build would open the \
             user's library"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUBLISHER: &str = "io.example.publisher.Tagrove";

    #[test]
    fn a_release_identifier_is_baked_only_into_a_release_build() {
        for identifier in [RELEASE_IDENTIFIER, PUBLISHER] {
            assert_eq!(check_baked(identifier, PUBLISHER, Build::Release), Ok(()));
            let refused = check_baked(identifier, PUBLISHER, Build::Debug).unwrap_err();
            assert!(refused.contains(identifier), "{refused}");
            assert!(refused.contains("release build"), "{refused}");
        }
        for identifier in [DEV_IDENTIFIER, E2E_IDENTIFIER] {
            for build in [Build::Debug, Build::Release] {
                assert_eq!(check_baked(identifier, PUBLISHER, build), Ok(()));
            }
        }
    }

    #[test]
    fn a_malformed_identifier_is_refused_in_every_build() {
        for identifier in ["", "com example", "com/example", "ä.b"] {
            for build in [Build::Debug, Build::Release] {
                assert!(
                    check_baked(identifier, PUBLISHER, build).is_err(),
                    "{identifier:?}"
                );
            }
        }
    }

    #[test]
    fn the_cargo_profile_release_is_the_only_release_build() {
        assert_eq!(Build::from_cargo_profile("release"), Build::Release);
        for other in ["debug", "test", "bench", ""] {
            assert_eq!(Build::from_cargo_profile(other), Build::Debug, "{other}");
        }
    }

    #[test]
    fn the_publisher_id_is_read_from_its_json() {
        let json = "{\n  \"appId\": \"io.example.publisher.Tagrove\",\n  \"developerId\": \"x\"\n}";
        assert_eq!(publisher_app_id(json).as_deref(), Some(PUBLISHER));
        assert_eq!(
            publisher_app_id("{\"appId\" : \"a.b\"}").as_deref(),
            Some("a.b")
        );
        assert_eq!(publisher_app_id("{}"), None);
        assert_eq!(publisher_app_id("{\"appId\": null}"), None);
        assert_eq!(publisher_app_id("{\"appId\": \"not an id\"}"), None);
    }

    #[test]
    fn the_repository_s_publisher_file_names_a_well_formed_id() {
        let json = include_str!("../../../../packaging/flatpak/publisher.json");
        let id = publisher_app_id(json).expect("appId of publisher.json");
        assert_ne!(id, RELEASE_IDENTIFIER);
        assert!(!id.starts_with("com.example.mediatagger."), "{id}");
    }
}
