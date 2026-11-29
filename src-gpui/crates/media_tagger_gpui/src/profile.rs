//! Application profiles (decision D5, ADR 0036; the release profile since the cutover,
//! epic E22, ADR 0059).
//!
//! The dev and E2E profiles run in every build. The release profile
//! (`com.example.mediatagger`, the identifier of the Tauri release, so the binary opens
//! the user's library) and the publisher's (`appId` of
//! `packaging/flatpak/publisher.json`, the published Flatpak's) run only in a release
//! build. The Tauri dev and E2E identifiers (`.dev`, `.e2e`) stay refused: those
//! profiles never share `media.db`, `thumbs/` or `instance.lock` with this binary.

use std::{
    ffi::OsStr,
    fmt::{Display, Formatter},
    path::{Path, PathBuf},
};

pub use crate::identity::Build;
use crate::identity::{DEV_IDENTIFIER, E2E_IDENTIFIER, RELEASE_IDENTIFIER};

/// The identifier baked in by `build.rs` (`MEDIATAGGER_GPUI_IDENTIFIER`, default: dev).
pub const BUILT_IDENTIFIER: &str = env!("MEDIATAGGER_GPUI_IDENTIFIER");
/// `appId` of `packaging/flatpak/publisher.json`, read by `build.rs`.
pub const PUBLISHER_IDENTIFIER: &str = env!("MEDIATAGGER_GPUI_PUBLISHER_ID");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    /// Names the app-data directory and the desktop application id.
    pub identifier: &'static str,
    pub window_title: &'static str,
}

pub const DEV: Profile = Profile {
    identifier: DEV_IDENTIFIER,
    window_title: "Tagrove GPUI Dev",
};

pub const E2E: Profile = Profile {
    identifier: E2E_IDENTIFIER,
    window_title: "Tagrove GPUI E2E",
};

/// The release: the identifier and window title of the Tauri release (ADR 0059).
pub const RELEASE: Profile = Profile {
    identifier: RELEASE_IDENTIFIER,
    window_title: "Tagrove",
};

/// The published Flatpak's release, whose data the Tauri Flatpak kept under its `appId`.
pub const PUBLISHER: Profile = Profile {
    identifier: PUBLISHER_IDENTIFIER,
    window_title: "Tagrove",
};

/// The profiles a build of kind `build` runs.
pub const fn allowed(build: Build) -> &'static [Profile] {
    match build {
        Build::Debug => &[DEV, E2E],
        Build::Release => &[DEV, E2E, RELEASE, PUBLISHER],
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// The identifier is not one of the profiles this build runs.
    NotIsolated(String, Build),
    /// Neither `XDG_DATA_HOME` nor `HOME` names an absolute directory.
    NoDataHome,
}

impl Display for ProfileError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotIsolated(identifier, build) => {
                let names: Vec<&str> = allowed(*build)
                    .iter()
                    .map(|profile| profile.identifier)
                    .collect();
                let kind = match build {
                    Build::Debug => "a debug build",
                    Build::Release => "a release build",
                };
                write!(
                    f,
                    "Refusing to start with identifier {identifier}. {kind} runs only on the \
                     profiles {}.",
                    names.join(", ")
                )
            }
            Self::NoDataHome => write!(
                f,
                "cannot resolve the app-data directory: set XDG_DATA_HOME or HOME to an absolute path"
            ),
        }
    }
}

impl std::error::Error for ProfileError {}

/// The profile of an identifier in the running binary's build, or a refusal for
/// anything off its allowlist.
pub fn resolve(identifier: &str) -> Result<Profile, ProfileError> {
    resolve_for(identifier, Build::current())
}

/// The profile of an identifier in a build of kind `build`.
pub fn resolve_for(identifier: &str, build: Build) -> Result<Profile, ProfileError> {
    allowed(build)
        .iter()
        .copied()
        .find(|profile| profile.identifier == identifier)
        .ok_or_else(|| ProfileError::NotIsolated(identifier.to_owned(), build))
}

/// `${XDG_DATA_HOME:-$HOME/.local/share}/<identifier>`, the directory layout of the
/// Tauri profiles. A relative or empty `XDG_DATA_HOME` is ignored (XDG base directory
/// specification).
pub fn data_dir(
    profile: Profile,
    xdg_data_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<PathBuf, ProfileError> {
    let absolute = |value: Option<&OsStr>| {
        value
            .map(Path::new)
            .filter(|path| path.is_absolute())
            .map(Path::to_path_buf)
    };
    let data_home = absolute(xdg_data_home)
        .or_else(|| absolute(home).map(|home| home.join(".local").join("share")))
        .ok_or(ProfileError::NoDataHome)?;
    Ok(data_home.join(profile.identifier))
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, path::PathBuf};

    use super::{
        data_dir, resolve, resolve_for, Build, ProfileError, BUILT_IDENTIFIER, DEV, E2E, PUBLISHER,
        RELEASE,
    };

    const REFUSED_EVERYWHERE: [&str; 6] = [
        "com.example.mediatagger.dev",
        "com.example.mediatagger.e2e",
        "com.example.mediatagger.gpui",
        "com.example.mediatagger.gpui.dev.extra",
        "io.github.someone.else",
        "",
    ];

    #[test]
    fn dev_and_e2e_run_in_every_build() {
        for build in [Build::Debug, Build::Release] {
            assert_eq!(
                resolve_for("com.example.mediatagger.gpui.dev", build),
                Ok(DEV)
            );
            assert_eq!(
                resolve_for("com.example.mediatagger.gpui.e2e", build),
                Ok(E2E)
            );
        }
    }

    #[test]
    fn the_release_and_the_publisher_run_only_in_a_release_build() {
        assert_eq!(
            resolve_for("com.example.mediatagger", Build::Release),
            Ok(RELEASE)
        );
        assert_eq!(
            resolve_for(PUBLISHER.identifier, Build::Release),
            Ok(PUBLISHER)
        );
        for identifier in ["com.example.mediatagger", PUBLISHER.identifier] {
            assert_eq!(
                resolve_for(identifier, Build::Debug),
                Err(ProfileError::NotIsolated(
                    identifier.to_owned(),
                    Build::Debug
                )),
                "{identifier}"
            );
        }
    }

    #[test]
    fn the_tauri_dev_and_e2e_identifiers_and_strangers_are_refused_in_every_build() {
        for build in [Build::Debug, Build::Release] {
            for refused in REFUSED_EVERYWHERE {
                assert_eq!(
                    resolve_for(refused, build),
                    Err(ProfileError::NotIsolated(refused.to_owned(), build)),
                    "{refused:?} in {build:?}"
                );
            }
        }
    }

    #[test]
    fn the_publisher_is_the_published_flatpak_s_app_id() {
        let json = include_str!("../../../../packaging/flatpak/publisher.json");
        assert_eq!(
            crate::identity::publisher_app_id(json).as_deref(),
            Some(PUBLISHER.identifier)
        );
        assert_ne!(PUBLISHER.identifier, RELEASE.identifier);
    }

    #[test]
    fn refusal_names_the_identifier_and_the_profiles_of_the_build() {
        let debug = resolve_for("com.example.mediatagger", Build::Debug)
            .unwrap_err()
            .to_string();
        assert!(
            debug.starts_with("Refusing to start with identifier com.example.mediatagger."),
            "{debug}"
        );
        assert!(debug.contains("a debug build"), "{debug}");
        assert!(
            debug.contains(DEV.identifier) && debug.contains(E2E.identifier),
            "{debug}"
        );
        assert!(
            !debug.contains(&format!("{},", RELEASE.identifier)),
            "{debug}"
        );
        assert!(!debug.contains(PUBLISHER.identifier), "{debug}");

        let release = resolve_for("com.example.mediatagger.dev", Build::Release)
            .unwrap_err()
            .to_string();
        assert!(release.contains("a release build"), "{release}");
        for profile in [DEV, E2E, RELEASE, PUBLISHER] {
            assert!(release.contains(profile.identifier), "{release}");
        }
    }

    #[test]
    fn profiles_have_their_own_titles() {
        assert_eq!(DEV.window_title, "Tagrove GPUI Dev");
        assert_eq!(E2E.window_title, "Tagrove GPUI E2E");
        assert_eq!(RELEASE.window_title, "Tagrove");
        assert_eq!(PUBLISHER.window_title, "Tagrove");
        assert_eq!(RELEASE.identifier, "com.example.mediatagger");
    }

    #[test]
    fn the_built_identifier_is_a_profile_of_this_build() {
        assert!(resolve(BUILT_IDENTIFIER).is_ok(), "{BUILT_IDENTIFIER}");
    }

    /// The release opens the directory the Tauri release used: the same library.
    #[test]
    fn the_release_data_dir_is_the_tauri_release_s() {
        assert_eq!(
            data_dir(RELEASE, Some(OsStr::new("/synthetic/data")), None),
            Ok(PathBuf::from("/synthetic/data/com.example.mediatagger"))
        );
        assert_eq!(
            data_dir(RELEASE, None, Some(OsStr::new("/synthetic/user"))),
            Ok(PathBuf::from(
                "/synthetic/user/.local/share/com.example.mediatagger"
            ))
        );
    }

    #[test]
    fn data_dir_prefers_an_absolute_xdg_data_home() {
        let dir = data_dir(
            DEV,
            Some(OsStr::new("/synthetic/data")),
            Some(OsStr::new("/synthetic/user")),
        );

        assert_eq!(
            dir,
            Ok(PathBuf::from(
                "/synthetic/data/com.example.mediatagger.gpui.dev"
            ))
        );
    }

    #[test]
    fn data_dir_falls_back_to_the_home_directory() {
        let expected =
            PathBuf::from("/synthetic/user/.local/share/com.example.mediatagger.gpui.e2e");

        for xdg_data_home in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("relative/data")),
        ] {
            assert_eq!(
                data_dir(E2E, xdg_data_home, Some(OsStr::new("/synthetic/user"))),
                Ok(expected.clone()),
                "{xdg_data_home:?}"
            );
        }
    }

    #[test]
    fn data_dir_needs_an_absolute_base() {
        for home in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("relative/home")),
        ] {
            assert_eq!(
                data_dir(DEV, None, home),
                Err(ProfileError::NoDataHome),
                "{home:?}"
            );
        }
    }
}
