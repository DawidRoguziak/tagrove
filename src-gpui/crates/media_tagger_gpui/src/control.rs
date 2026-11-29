//! The E2E control surface (ADR 0053): what lets a test of the real window wait
//! until the application is idle and read what the window shows.
//!
//! `media_tagger_gpui --control` reads requests from standard input and answers them
//! on standard output (the grammar: `media_tagger_client::probe`). The surface reads
//! state and never changes it: a request cannot click, type or reach a model. Input
//! comes through the display server, as a user's does. The one exception is the
//! answer of the next file or folder dialog ([`dialogs`], ADR 0063), restricted to
//! paths inside the session's scratch root.
//!
//! It exists in a binary built for the E2E profile and in no other. `build.rs` sets
//! the configuration `e2e_profile` exactly when the identifier it bakes in is the
//! E2E one, and everything that reads a request, answers one, counts frames, times
//! them or collects facts ([`surface`], [`facts`], [`frames`], `state`) is compiled
//! under it. A build of
//! the dev profile does not contain that code: its command line does not know the
//! flag (`cli::parse`), [`compose`] hands the executor back unwrapped, and the
//! [`hooks`] the views call are empty functions. The crate's own unit tests compile
//! the code too (`cfg(test)`), so it is tested without an E2E build; the integration
//! targets and the binary they start do not have it.
//!
//! [`allowed`] is the guard of a start with the flag, and runs where the scenario
//! guard runs: before the display check and before anything touches the disk.

use std::{
    fmt::{Display, Formatter},
    sync::Arc,
};

use media_tagger_client::exec::Executor;

use crate::{
    profile::{self, Profile},
    window::AfterOpen,
};

#[cfg(any(e2e_profile, test))]
pub mod dialogs;
#[cfg(any(e2e_profile, test))]
pub mod facts;
#[cfg(any(e2e_profile, test))]
pub mod frames;
pub mod hooks;
#[cfg(any(e2e_profile, test))]
mod state;
#[cfg(any(e2e_profile, test))]
pub mod surface;

/// Whether this build contains the surface: only a build for the E2E profile does.
pub const BUILT_IN: bool = cfg!(e2e_profile);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlRefused {
    /// The surface was asked of a profile other than the isolated E2E one.
    NotE2e { identifier: &'static str },
    /// This build does not contain the surface.
    NotBuilt,
}

impl Display for ControlRefused {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotE2e { identifier } => write!(
                f,
                "Refusing the control surface on profile {identifier}. It exists only on the \
                 isolated E2E profile {}.",
                profile::E2E.identifier
            ),
            Self::NotBuilt => write!(
                f,
                "this build has no control surface; only a build for the E2E profile {} has",
                profile::E2E.identifier
            ),
        }
    }
}

impl std::error::Error for ControlRefused {}

/// Whether a start with `--control` may go on: only on the E2E profile, and only in a
/// build that has the surface. The profile is checked first, so a build of another
/// profile says the same whatever it was compiled with.
pub fn allowed(profile: Profile, built_in: bool) -> Result<(), ControlRefused> {
    if profile != profile::E2E {
        return Err(ControlRefused::NotE2e {
            identifier: profile.identifier,
        });
    }
    if !built_in {
        return Err(ControlRefused::NotBuilt);
    }
    Ok(())
}

/// What the composition of the application needs for a start with or without the
/// surface: the executor the models get, and what runs once the main window is open.
///
/// Without the surface (always, in a build that has none): `pool` itself and nothing
/// to run. With it: `pool` wrapped so that it counts what the models still owe
/// (`media_tagger_client::exec::Watched`), and the start of the surface.
#[cfg(e2e_profile)]
pub fn compose(control: bool, pool: Arc<dyn Executor>) -> (Arc<dyn Executor>, AfterOpen) {
    if !control {
        return (pool, Box::new(|_, _| {}));
    }
    // Before the window opens, so that the log has the first frame too.
    frames::open_from_environment();
    let watched = Arc::new(media_tagger_client::exec::Watched::new(pool));
    let activity = watched.activity();
    (
        watched,
        Box::new(move |opened, cx| surface::start(opened, activity, cx)),
    )
}

/// See the other definition: a build without the surface composes nothing.
#[cfg(not(e2e_profile))]
pub fn compose(_control: bool, pool: Arc<dyn Executor>) -> (Arc<dyn Executor>, AfterOpen) {
    (pool, Box::new(|_, _| {}))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use media_tagger_client::exec::{Executor, ThreadExecutor};

    use super::{allowed, compose, ControlRefused, BUILT_IN};
    use crate::profile::{self, DEV, E2E};

    #[test]
    fn the_surface_is_allowed_on_the_e2e_profile_of_a_build_that_has_it() {
        assert_eq!(allowed(E2E, true), Ok(()));
        assert_eq!(allowed(E2E, false), Err(ControlRefused::NotBuilt));
        for built_in in [false, true] {
            assert_eq!(
                allowed(DEV, built_in),
                Err(ControlRefused::NotE2e {
                    identifier: DEV.identifier
                }),
                "built in: {built_in}"
            );
        }
    }

    #[test]
    fn a_refusal_names_the_profile_it_was_asked_of_and_the_one_that_has_the_surface() {
        let message = allowed(DEV, true).unwrap_err().to_string();
        assert!(
            message.starts_with(
                "Refusing the control surface on profile com.example.mediatagger.gpui.dev."
            ),
            "{message}"
        );
        assert!(message.contains(E2E.identifier), "{message}");
        assert!(ControlRefused::NotBuilt
            .to_string()
            .contains(E2E.identifier));
    }

    /// The surface is built in exactly when the baked identifier is the E2E one: the
    /// configuration `build.rs` sets and the identifier it bakes are the same value.
    #[test]
    fn the_surface_is_built_in_exactly_when_the_baked_profile_is_e2e() {
        assert_eq!(BUILT_IN, profile::BUILT_IDENTIFIER == E2E.identifier);
        assert_eq!(
            allowed(
                profile::resolve(profile::BUILT_IDENTIFIER).expect("an isolated profile"),
                BUILT_IN
            )
            .is_ok(),
            BUILT_IN
        );
    }

    /// A build without the surface hands the executor back as it is, whatever is
    /// asked: no wrapper counts anything in the dev profile.
    #[cfg(not(e2e_profile))]
    #[test]
    fn a_build_without_the_surface_composes_the_bare_executor() {
        let pool: Arc<dyn Executor> = Arc::new(ThreadExecutor::new());
        for control in [false, true] {
            let (executor, _after_open) = compose(control, pool.clone());
            assert!(Arc::ptr_eq(&executor, &pool), "control: {control}");
        }
    }

    #[cfg(e2e_profile)]
    #[test]
    fn a_build_with_the_surface_wraps_the_executor_only_when_asked() {
        let pool: Arc<dyn Executor> = Arc::new(ThreadExecutor::new());
        let (bare, _) = compose(false, pool.clone());
        assert!(Arc::ptr_eq(&bare, &pool));
        let (watched, _) = compose(true, pool.clone());
        assert!(!Arc::ptr_eq(&watched, &pool));
    }
}
