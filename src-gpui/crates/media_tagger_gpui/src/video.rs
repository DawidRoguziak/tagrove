//! Native video in the lightbox (epic E21, ADR 0057): the libmpv player and the GPUI
//! side of its frames.
//!
//! - [`player`]: [`MpvPlayer`], the client's `VideoPlayer` port over libmpv, with the
//!   playback worker and the options of the Tauri player.
//! - [`render`]: the render thread: libmpv's software render API into memory.
//! - [`events`]: the event client of the playback worker.
//! - [`playback`]: [`VideoPlayback`], the entity of the lightbox that runs the
//!   client's `VideoModel`, pumps its inbox and the player's frames on the UI thread
//!   and keeps the frames' textures.
//!
//! The player is made once by the composition of the application ([`start`], from
//! `lib.rs`) and installed as a global ([`install`]); a test installs a
//! `FakePlayer`. Without one installed, or when libmpv could not start, every video
//! opens into its error state ([`installed`]) and the rest of the application is
//! unaffected. libmpv is never called on the UI thread.

pub mod events;
pub mod playback;
pub mod player;
pub mod render;

use std::sync::Arc;

use gpui::{App, Global};
use media_tagger_client::lightbox::video::{UnavailablePlayer, VideoPlayer};

pub use playback::{VideoPlayback, VideoTextures};
pub use player::MpvPlayer;

/// What a video opens into when no player is installed.
pub const NO_PLAYER: &str = "no video player is installed";

struct Installed(Arc<dyn VideoPlayer>);

impl Global for Installed {}

/// The player of the process: libmpv's, or one that fails every open with the
/// reason libmpv could not start. Never panics.
pub fn start() -> Arc<dyn VideoPlayer> {
    match MpvPlayer::start() {
        Ok(player) => Arc::new(player),
        Err(message) => {
            eprintln!("native video is unavailable: {message}");
            Arc::new(UnavailablePlayer::new(message))
        }
    }
}

/// Makes `player` the one the lightbox plays videos with.
pub fn install(player: Arc<dyn VideoPlayer>, cx: &mut App) {
    cx.set_global(Installed(player));
}

/// The installed player, or one that fails every open.
pub fn installed(cx: &App) -> Arc<dyn VideoPlayer> {
    cx.try_global::<Installed>()
        .map(|installed| Arc::clone(&installed.0))
        .unwrap_or_else(|| Arc::new(UnavailablePlayer::new(NO_PLAYER)))
}

/// Sets the numeric locale to "C", which libmpv requires before it starts. `setlocale`
/// is not thread-safe: the application calls this first, before any thread starts
/// (as `src-tauri/src/lib.rs` does).
pub fn set_numeric_locale() {
    // SAFETY: called before any other thread of the process exists; the argument is
    // a static C string.
    unsafe {
        libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
    }
}
