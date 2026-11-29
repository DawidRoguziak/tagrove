//! Native video in the lightbox without a GUI (epic E21, ADR 0057): the player port,
//! the frames it hands over, the session machine and the rules of its controls.
//!
//! The Tauri interface plays a video with one process-wide libmpv player drawn on a
//! GTK surface above the webview (`src-tauri/src/video`); its Solid side is
//! `src/features/lightbox/video`. The GPUI adapter keeps the same player and draws
//! its frames itself, as pictures of the window (ADR 0057). What is the same in both
//! lives here:
//!
//! - [`port`]: [`VideoPlayer`], the port the adapter implements over libmpv (and
//!   [`FakePlayer`] in tests). Every method only queues work; nothing waits for
//!   libmpv. What the player reports comes back as [`PlayerEvent`]s through the sink
//!   given with [`VideoPlayer::open`].
//! - [`frames`]: [`VideoFrame`] and [`FrameSlot`], the "latest wins" hand-over of
//!   rendered frames to the UI thread with one coalesced wake.
//! - [`model`]: [`VideoModel`], the port of `createNativeVideoSession.ts`: one video
//!   shown, its source resolved through the `Backend`, its open, its session, its
//!   controls and its errors, each guarded by the request or session it belongs to.
//! - [`controls`]: the rules of the control bar of `surface.rs` (time and rate
//!   texts, volume and mute, the seek slider while dragged, the bar's geometry) and
//!   where the frame is drawn and at what size it is rendered.

pub mod controls;
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
pub mod frames;
pub mod model;
pub mod port;

pub use controls::{
    controls_bounds, format_rate, format_time, mute_toggle, render_size, video_rect, volume_change,
    ControlLabels, SliderDrag, CONTROLS_HEIGHT, PLAYBACK_RATES,
};
#[cfg(any(test, feature = "test-support"))]
pub use fake::{FakePlayer, PlayerCall};
pub use frames::{FrameSlot, VideoFrame};
pub use model::{VideoEffect, VideoInput, VideoModel, VideoPhase, VideoRunner};
pub use port::{
    PlaybackSnapshot, PlayerCommand, PlayerEvent, PlayerEvents, UnavailablePlayer, VideoPlayer,
};
