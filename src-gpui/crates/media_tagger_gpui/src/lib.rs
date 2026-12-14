//! Tagrove GPUI adapter (ADR 0036): the interface of the application over
//! `media_tagger_core` since the Tauri adapter was removed (epic E22, ADR 0060).
//!
//! Dependency direction: `media_tagger_gpui` → `media_tagger_client` →
//! `media_tagger_core`. This crate holds views and executor glue. It reaches the core
//! only in `boot.rs` (startup composition); everything else goes through the client
//! crate. `src-gpui/crates/media_tagger_core/tests/core/architecture_boundaries.rs` enforces
//! both.

pub mod animations;
pub mod boot;
pub mod cli;
pub mod control;
pub mod identity;
pub mod media;
pub mod memory;
pub mod opener;
pub mod profile;
pub mod runtime;
pub mod scenario;
pub mod tag_icons;
pub mod thumbs;
pub mod ui;
pub mod video;
pub mod views;
pub mod window;

use std::{error::Error, ffi::OsString, sync::Arc};

use media_tagger_client::{
    backend::CoreBackend,
    exec::{Executor, ThreadExecutor},
    i18n::{Language, LocaleEnvironment},
    prefs::{FilePrefsStore, MotionPreference, PrefsStore},
    runtime::RuntimeConfig,
    theme::{Palette, Theme},
};
use runtime::RuntimeParts;
use scenario::StartScreen;
use window::{MainScreen, ShellStart};

/// Starts the application and returns after its last window has closed.
///
/// Order: identifier guard → scenario guard → control guard → display check (a named
/// display server must answer) → app-data directory → `boot::start` (instance lock,
/// storage, ffmpeg, workers) → preferences → backend → video player → window, whose
/// runtime then starts (library, startup scan, scan roots). Nothing touches the disk before the
/// identifier, scenario and control guards have passed, and nothing opens the profile
/// before a display server has answered.
///
/// The start theme, palette and language are the stored preferences (else dark,
/// Indigo, and the system's language). A scenario starts in its own theme, on the
/// default palette and in English, as the
/// Tauri E2E specs start, with its own tile size and, when it has media, with the
/// directory its harness seeded indexed as the one scan root.
///
/// `scenario` is the id given with `--scenario`; see [`scenario::start_state`].
/// `control` asks for the E2E control surface (`--control`); see [`control`].
pub fn run(scenario: Option<&str>, control: bool) -> Result<(), Box<dyn Error>> {
    // libmpv refuses to start with another numeric locale, and `setlocale` is not
    // thread-safe: first, before any thread of the process starts (epic E21).
    video::set_numeric_locale();
    run_started_with(
        profile::BUILT_IDENTIFIER,
        scenario,
        control.then_some(control::BUILT_IN),
        &|name| std::env::var_os(name),
    )
}

/// [`run`] without a scenario, with the identifier and the environment passed in, so
/// tests can drive the startup guards without a baked identifier or the process
/// environment.
pub fn run_with(
    identifier: &str,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), Box<dyn Error>> {
    run_scenario_with(identifier, None, env)
}

/// [`run`] with the identifier and the environment passed in.
pub fn run_scenario_with(
    identifier: &str,
    scenario: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), Box<dyn Error>> {
    run_started_with(identifier, scenario, None, env)
}

/// [`run`] with the identifier and the environment passed in, and with what a start
/// with `--control` finds: `Some(built_in)` when the control surface is asked for, in
/// a build that has it or not. Tests drive the control guard with it; the binary
/// passes [`control::BUILT_IN`].
pub fn run_started_with(
    identifier: &str,
    scenario: Option<&str>,
    control: Option<bool>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<(), Box<dyn Error>> {
    let profile = profile::resolve(identifier)?;
    let start = scenario::start_state(profile, scenario)?;
    if let Some(built_in) = control {
        control::allowed(profile, built_in)?;
    }
    let display = window::require_display(&window::DisplayEnvironment {
        wayland_display: env("WAYLAND_DISPLAY"),
        wayland_socket: env("WAYLAND_SOCKET"),
        xdg_runtime_dir: env("XDG_RUNTIME_DIR"),
        x11_display: env("DISPLAY"),
    })?;
    let data_dir = profile::data_dir(
        profile,
        env("XDG_DATA_HOME").as_deref(),
        env("HOME").as_deref(),
    )?;

    // Held until the event loop has returned; dropping it releases the profile's
    // instance lock. It does not stop the thumbnail workers: the core's scheduler has
    // no shutdown, so its idle threads end with the process.
    let mut boot = boot::start(&data_dir, &boot::resource_dir()?)?;
    // The animations' budgets from the memory the machine has (ADR 0068).
    memory::configure();
    // Backend calls run here, never on the UI thread; replies wake the UI thread.
    let pool = Arc::new(ThreadExecutor::new());
    // With the control surface the models get the pool wrapped, so that it counts
    // what they still owe; a build without the surface always gets the pool itself.
    let (executor, after_open) =
        control::compose(control.is_some(), pool.clone() as Arc<dyn Executor>);
    let (theme, screen) = match start.screen {
        StartScreen::Main => {
            let prefs = Arc::new(FilePrefsStore::new(&data_dir));
            let config = if scenario.is_some() {
                RuntimeConfig {
                    theme: start.theme,
                    palette: Palette::default(),
                    language: Language::En,
                    motion: MotionPreference::default(),
                    tutorial_completed: !start.tutorial,
                }
            } else {
                let stored = prefs.load();
                RuntimeConfig {
                    theme: stored.theme_or_default(),
                    palette: stored.palette_or_default(),
                    language: stored.language_or_system(&LocaleEnvironment::read(env)),
                    motion: stored.motion_or_default(),
                    tutorial_completed: stored.tutorial_completed_or_default(),
                }
            };
            let backend = CoreBackend::new(
                Arc::clone(&boot.state),
                std::mem::take(&mut boot.startup_scan_roots),
            )?;
            // A scenario with media indexes the directory its harness seeded, before
            // any window exists.
            scenario::seed_library(
                start.seed,
                env(media_tagger_client::scenario::SCENARIO_MEDIA_VARIABLE),
                start.tags,
                &backend,
            )?;
            let parts = RuntimeParts {
                config,
                backend: Arc::new(backend),
                prefs,
                executor: executor.clone(),
            };
            (
                Theme::new(config.palette, config.theme),
                MainScreen::Shell(
                    parts,
                    ShellStart {
                        tile_size: start.tile_size,
                        selection: start.selection,
                        search: start.search,
                        tag_list: start.tag_list,
                        dock: start.dock,
                        lightbox: start.lightbox,
                        settings: start.settings,
                        // A scenario's capture needs a window at rest.
                        still_animations: scenario.is_some(),
                    },
                    // One player for the process; without libmpv every video opens
                    // into its error state and nothing else changes.
                    video::start(),
                ),
            )
        }
        StartScreen::Kit => (Theme::from(start.theme), MainScreen::Kit),
    };

    let outcome = window::run_until_closed(profile, theme, screen, display, after_open);
    // Queued backend calls are dropped; one still running ends with the process, as a
    // command of the Tauri application does when its window closes.
    pool.shutdown();
    drop(boot);
    outcome
}
