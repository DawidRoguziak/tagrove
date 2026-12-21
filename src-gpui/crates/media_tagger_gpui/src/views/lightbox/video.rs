//! The video of the lightbox's stage (epic E21; `LightboxVideoPlayer.tsx` and the
//! native controls of the Tauri player): the frame in the video's
//! rectangle, the thumbnail as its poster until the first frame, the control bar over
//! the bottom of the rectangle, the speed menu, the notice of a control that failed
//! and the error state with Retry.
//!
//! The frames are pictures of the window (ADR 0057): what the GTK surface drew above
//! the webview is drawn here like everything else, so the controls, the menu and the
//! tooltips are ordinary elements and nothing native lies over the interface. The
//! rules of the controls are the client's (`lightbox::video::controls`); this file
//! draws them and forwards what the user does to the session model
//! (`VideoPlayback`).

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    canvas, deferred, div, img, point, prelude::*, px, AnyElement, App, Bounds, ClickEvent,
    Context, Corners, DispatchPhase, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Role, SharedString, Stateful, Task, Window,
};
use media_tagger_client::{
    controls::{alert_visuals, AlertTone, SliderKey, TooltipContent, TooltipPlacement},
    gallery::layout::thumbnail_key,
    i18n::Params,
    icons::IconName,
    lightbox::{
        layout::stage,
        video::{
            controls::{
                display_dimensions, format_time, seek_to, style, time_text, volume_percent,
                SEEK_STEP,
            },
            controls_bounds, format_rate, mute_toggle, render_size, video_rect, volume_change,
            ControlLabels, PlayerCommand, VideoInput, VideoPhase, PLAYBACK_RATES,
        },
        ImageRect,
    },
    overlay::{LayerId, ModalMotion, ModalPresence},
    probe::Busy,
    shortcuts::KeyContext,
    theme::{Theme, ThemeName, TYPOGRAPHY},
};

use super::{Frame, LightboxView, MEDIA_ERROR_SELECTOR, VIDEO_POSTER_SELECTOR};
use crate::{
    control::hooks::{self, Target},
    thumbs::TilePicture,
    ui::{
        button::Button,
        focus_visible, fonts,
        icon::Icon,
        layers,
        layers::LayerOptions,
        motion, slider,
        theme::{self, color, fading_shadows, weight},
        tooltip::{TooltipExt, TooltipOptions},
    },
    video::VideoPlayback,
};

/// Debug selectors and element ids of the video.
pub const VIDEO_PLAYER_SELECTOR: &str = "lightbox-video-player";
pub const VIDEO_FRAME_SELECTOR: &str = "lightbox-video-frame";
pub const VIDEO_CONTROLS_SELECTOR: &str = "lightbox-video-controls";
pub const VIDEO_SEEK_SELECTOR: &str = "lightbox-video-seek";
pub const VIDEO_PLAY_ID: &str = "lightbox-video-play";
pub const VIDEO_MUTE_ID: &str = "lightbox-video-mute";
pub const VIDEO_VOLUME_SELECTOR: &str = "lightbox-video-volume";
pub const VIDEO_TIME_SELECTOR: &str = "lightbox-video-time";
pub const VIDEO_RATE_ID: &str = "lightbox-video-rate";
pub const VIDEO_RATE_MENU_SELECTOR: &str = "lightbox-video-rate-menu";
pub const VIDEO_RATE_SCRIM_SELECTOR: &str = "lightbox-video-rate-scrim";
pub const VIDEO_FULLSCREEN_ID: &str = "lightbox-video-fullscreen";
pub const VIDEO_CONTROL_ERROR_SELECTOR: &str = "lightbox-video-control-error";
pub const VIDEO_CONTROL_ERROR_CLOSE_ID: &str = "lightbox-video-control-error-close";
pub const VIDEO_RETRY_ID: &str = "lightbox-video-retry";

/// The debug selector of the speed menu's entry for `rate`.
pub fn rate_option_selector(rate: f64) -> String {
    format!("lightbox-video-rate-{rate}")
}

/// The glyphs of the controls (GTK's symbolic icons of the native bar), served by
/// `ui::assets` under `video/`.
pub mod glyph {
    pub const PLAY: &str = "video/play.svg";
    pub const PAUSE: &str = "video/pause.svg";
    pub const VOLUME_HIGH: &str = "video/volume-high.svg";
    pub const VOLUME_LOW: &str = "video/volume-low.svg";
    pub const VOLUME_MUTED: &str = "video/volume-muted.svg";
    pub const FULLSCREEN: &str = "video/fullscreen.svg";
    pub const EXIT_FULLSCREEN: &str = "video/exit-fullscreen.svg";
}

/// The size of a glyph in a button (GTK's `IconSize::Button`).
const GLYPH_SIZE: f32 = 16.0;
/// The steps of the sliders' keys: the volume by 1 % and 10 % (`set_increments(1.0,
/// 10.0)`), the seek bar's Page Up and Page Down by a hundredth of the video (its arrows
/// seek by `SEEK_STEP`, ADR 0088; the first value is unused for it).
const VOLUME_STEP: (f64, f64) = (1.0, 10.0);
const SEEK_KEY_STEP: (f64, f64) = (0.001, 0.01);

/// What the video part of the lightbox view keeps.
pub struct VideoParts {
    pub playback: gpui::Entity<VideoPlayback>,
    pub player_focus: FocusHandle,
    pub seek_focus: FocusHandle,
    pub play_focus: FocusHandle,
    pub mute_focus: FocusHandle,
    pub volume_focus: FocusHandle,
    pub rate_focus: FocusHandle,
    pub fullscreen_focus: FocusHandle,
    /// Container focus handle for the open speed menu (keeps Tab contained inside).
    pub rate_menu_focus: FocusHandle,
    pub rate_entries: Vec<FocusHandle>,
    pub seek_drag: media_tagger_client::lightbox::video::SliderDrag,
    /// Pointer hover fraction (`0.0..=1.0`) along the seekbar track so the seekbar
    /// tooltip previews the timestamp under the cursor rather than the current playback time.
    pub seek_hover: Option<f64>,
    pub volume_drag: media_tagger_client::lightbox::video::SliderDrag,
    /// The tracks of the sliders and the speed button, as the last frame laid them
    /// out in the window.
    pub seek_track: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub volume_track: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub rate_button: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The layer of the open speed menu.
    pub rate_menu: Option<LayerId>,
    /// Popover open/close animation (`130ms`/`90ms`, `+4px -> 0`, `Busy::UiTransition`).
    pub rate_presence: ModalPresence,
    pub rate_timer: Option<Task<()>>,
    /// The open speed menu was opened by a pointer press: a focus inside it goes to
    /// the player when it closes, not back to the speed button.
    pub rate_menu_by_pointer: bool,
    /// The left press that the dialog sees next began on the video's picture: the
    /// dialog leaves the focus on the player (ADR 0088).
    pub player_pressed: bool,
    /// The render size last sent.
    pub render_size: Option<(u32, u32)>,
    /// A comparison scenario's video was paused on its first frame.
    pub scripted_pause: bool,
}

impl VideoParts {
    pub fn new(playback: gpui::Entity<VideoPlayback>, cx: &mut App) -> Self {
        let stop = |cx: &mut App| cx.focus_handle().tab_stop(true);
        Self {
            playback,
            player_focus: stop(cx),
            seek_focus: stop(cx),
            play_focus: stop(cx),
            mute_focus: stop(cx),
            volume_focus: stop(cx),
            rate_focus: stop(cx),
            fullscreen_focus: stop(cx),
            rate_menu_focus: cx.focus_handle(),
            rate_entries: PLAYBACK_RATES.iter().map(|_| stop(cx)).collect(),
            seek_drag: Default::default(),
            seek_hover: None,
            volume_drag: Default::default(),
            seek_track: Rc::default(),
            volume_track: Rc::default(),
            rate_button: Rc::default(),
            rate_menu: None,
            rate_presence: ModalPresence::new(false, false, ModalMotion::POPOVER, Duration::ZERO),
            rate_timer: None,
            rate_menu_by_pointer: false,
            player_pressed: false,
            render_size: None,
            scripted_pause: false,
        }
    }
}

/// Which slider of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Track {
    Seek,
    Volume,
}

impl LightboxView {
    /// The video model shows what the lightbox shows: the selected video while the
    /// lightbox is active, nothing otherwise. Then the size frames are rendered at.
    pub(super) fn sync_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self
            .shown
            .as_ref()
            .filter(|shown| shown.kind().is_video())
            // As the stage: without its path (details on their way or failed) a
            // video shows the details spinner or notice, and the player is not opened
            // (Solid mounts `LightboxVideoPlayer` only with a path).
            .filter(|shown| shown.selected.path.is_some())
            .filter(|_| {
                self.session
                    .as_ref()
                    .is_some_and(|session| session.is_active())
            })
            .map(|shown| shown.selected.id());
        let playback = self.video.playback.clone();
        let (asset, phase) = {
            let model = playback.read(cx).model();
            (model.asset_id(), model.phase())
        };
        match wanted {
            Some(asset_id) if asset != Some(asset_id) || phase == VideoPhase::None => {
                self.snap_rate_menu_closed(window, cx);
                self.video.seek_drag.release();
                self.video.seek_hover = None;
                self.video.volume_drag.release();
                playback.update(cx, |playback, cx| {
                    playback.send(VideoInput::Activate { asset_id }, cx)
                });
            }
            None if asset.is_some() || phase != VideoPhase::None => {
                self.snap_rate_menu_closed(window, cx);
                self.video.seek_hover = None;
                playback.update(cx, |playback, cx| playback.send(VideoInput::Deactivate, cx));
            }
            _ => {}
        }
        if phase == VideoPhase::Failed {
            self.snap_rate_menu_closed(window, cx);
        }
        self.sync_render_size(window, cx);
        self.pause_scripted_video(cx);
    }

    /// A comparison scenario captures the window once its pixels stop changing: its
    /// video is paused on the first frame drawn, so the capture shows a frame and the
    /// control bar at rest (the E2E profile only; nothing else opens a scripted
    /// lightbox).
    fn pause_scripted_video(&mut self, cx: &mut Context<Self>) {
        if !self.scripted || self.video.scripted_pause {
            return;
        }
        let ready = {
            let model = self.video.playback.read(cx).model();
            model.phase() == VideoPhase::Playing && model.first_frame_shown()
        };
        if ready {
            self.video.scripted_pause = true;
            self.video_control(vec![PlayerCommand::Pause], cx);
        }
    }

    /// The video's rectangle in the stage, relative to the stage.
    fn video_rect(&self, cx: &App) -> Option<ImageRect> {
        let shown = self.shown.as_ref()?;
        let bounds = self.stage_bounds.get()?;
        let metadata = self.video.playback.read(cx).model().metadata();
        let summary = &shown.selected.summary;
        let rect = video_rect(
            display_dimensions(metadata, (summary.width, summary.height)),
            f64::from(f32::from(bounds.size.width)),
            f64::from(f32::from(bounds.size.height)),
        );
        (rect.width > 0.0 && rect.height > 0.0).then_some(rect)
    }

    /// Frames are rendered at the rectangle's size in device pixels, never above the
    /// video's own (as the player reports it, else as the library stored it).
    fn sync_render_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rect) = self.video_rect(cx) else {
            return;
        };
        let stored = self.shown.as_ref().and_then(|shown| {
            let summary = &shown.selected.summary;
            let width = u32::try_from(summary.width?).ok()?;
            let height = u32::try_from(summary.height?).ok()?;
            Some((width, height))
        });
        let metadata = self.video.playback.read(cx).model().metadata().or(stored);
        let Some((width, height)) = render_size(
            rect.width,
            rect.height,
            f64::from(window.scale_factor()),
            metadata,
        ) else {
            return;
        };
        if self.video.render_size == Some((width, height)) {
            return;
        }
        self.video.render_size = Some((width, height));
        self.video.playback.update(cx, |playback, cx| {
            playback.send(VideoInput::RenderSize { width, height }, cx)
        });
    }

    /// Sends the commands of a control to the session, in order.
    fn video_control(&mut self, commands: Vec<PlayerCommand>, cx: &mut Context<Self>) {
        self.video.playback.update(cx, |playback, cx| {
            for command in commands {
                playback.send(VideoInput::Control(command), cx);
            }
        });
    }

    /// Flips the pause of the video.
    pub(super) fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        self.video_control(vec![PlayerCommand::TogglePause], cx);
    }

    fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) {
        self.video_control(vec![PlayerCommand::SeekRelative(seconds)], cx);
    }

    /// A left click on the picture flips the pause and gives the focus to the player,
    /// whose arrows seek (ADR 0088).
    fn player_clicked(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, ClickEvent::Keyboard(_)) {
            return;
        }
        self.focus_video_player(window, cx);
        self.video_control(vec![PlayerCommand::TogglePause], cx);
    }

    /// Gives the focus to the video's player: a pointer press anywhere on the video
    /// (the picture, a slider, a button of the bar) leaves it there, so Arrow left and
    /// right seek by five seconds and Space and Enter flip the pause (ADR 0088). A
    /// press beside the video or Escape gives it to the dialog again.
    pub(super) fn focus_video_player(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.video.player_focus, cx);
    }

    /// Whether a control of the video has the focus: the picture, a slider or a
    /// button of the bar. A pointer press on one of them gives the focus to the
    /// player (`focus_video_player`); Tab reaches each of them.
    pub(super) fn video_control_focused(&self, window: &Window) -> bool {
        let parts = &self.video;
        [
            &parts.player_focus,
            &parts.seek_focus,
            &parts.play_focus,
            &parts.mute_focus,
            &parts.volume_focus,
            &parts.rate_focus,
            &parts.fullscreen_focus,
        ]
        .into_iter()
        .any(|focus| focus.is_focused(window))
    }

    /// Space and Enter on the focused picture flip the pause; a held key repeats
    /// nothing. Modifiers leave the key alone.
    fn player_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        if !matches!(keystroke.key.as_str(), "space" | "enter") {
            return;
        }
        cx.stop_propagation();
        if !event.is_held {
            self.video_control(vec![PlayerCommand::TogglePause], cx);
        }
    }

    /// The fullscreen button of the bar.
    fn video_fullscreen_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_fullscreen(window, cx);
    }

    /// The value of `track` at the pointer's `x`, from 0 to 1.
    fn track_fraction(&self, track: Track, x: Pixels) -> Option<f64> {
        let bounds = match track {
            Track::Seek => self.video.seek_track.get(),
            Track::Volume => self.video.volume_track.get(),
        }?;
        let width = f32::from(bounds.size.width);
        if width <= 0.0 {
            return None;
        }
        Some(f64::from(f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0))
    }

    /// The slider asks for `fraction` of its range.
    fn track_input(&mut self, track: Track, fraction: f64, cx: &mut Context<Self>) {
        let snapshot = self.video.playback.read(cx).model().snapshot().copied();
        match track {
            Track::Seek => {
                if let Some(command) = snapshot.and_then(|snapshot| seek_to(fraction, &snapshot)) {
                    self.video.seek_drag.drag(fraction);
                    self.video_control(vec![command], cx);
                }
            }
            Track::Volume => {
                self.video.volume_drag.drag(fraction);
                self.video_control(volume_change(fraction * 100.0), cx);
            }
        }
        cx.notify();
    }

    fn track_pressed(
        &mut self,
        track: Track,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(fraction) = self.track_fraction(track, event.position.x) else {
            return;
        };
        let can_seek = self
            .video
            .playback
            .read(cx)
            .model()
            .snapshot()
            .is_some_and(|snapshot| snapshot.can_seek());
        if track == Track::Seek && !can_seek {
            return;
        }
        // The player takes the focus: after a press or a drag the arrows seek by five
        // seconds (ADR 0088). Tab still focuses the slider and its own keys.
        self.focus_video_player(window, cx);
        match track {
            Track::Seek => self.video.seek_drag.press(fraction),
            Track::Volume => self.video.volume_drag.press(fraction),
        }
        self.track_input(track, fraction, cx);
        cx.stop_propagation();
    }

    fn track_released(&mut self, cx: &mut Context<Self>) {
        self.video.seek_drag.release();
        self.video.volume_drag.release();
        cx.notify();
    }

    /// A key of a focused slider (its own keys, as a GTK scale has them).
    fn track_key(&mut self, track: Track, key: SliderKey, cx: &mut Context<Self>) {
        let Some(snapshot) = self.video.playback.read(cx).model().snapshot().copied() else {
            return;
        };
        let (value, (step, page)) = match track {
            Track::Seek => (snapshot.progress(), SEEK_KEY_STEP),
            Track::Volume => (snapshot.volume * 100.0, VOLUME_STEP),
        };
        let max = if track == Track::Seek { 1.0 } else { 100.0 };
        // The seek bar's arrows seek by five seconds, as the player's do and as its
        // tooltip says (ADR 0088).
        if track == Track::Seek {
            match key {
                SliderKey::Increase => return self.seek_by(SEEK_STEP, cx),
                SliderKey::Decrease => return self.seek_by(-SEEK_STEP, cx),
                _ => {}
            }
        }
        let next = match key {
            SliderKey::Increase => value + step,
            SliderKey::Decrease => value - step,
            SliderKey::PageUp => value + page,
            SliderKey::PageDown => value - page,
            SliderKey::Home => 0.0,
            SliderKey::End => max,
        }
        .clamp(0.0, max);
        match track {
            Track::Seek => {
                if let Some(command) = seek_to(next, &snapshot) {
                    self.video_control(vec![command], cx);
                }
            }
            Track::Volume => self.video_control(volume_change(next), cx),
        }
    }

    // ----- the speed menu -----

    pub(super) fn rate_menu_open(&self) -> bool {
        self.video.rate_menu.is_some()
    }

    fn open_rate_menu(&mut self, pointer: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.video.rate_menu.is_some() {
            return;
        }
        self.video.rate_menu_by_pointer = pointer;
        // The entry of the rate that plays has the focus, as the popover takes it.
        let rate = self
            .video
            .playback
            .read(cx)
            .model()
            .snapshot()
            .map_or(1.0, |snapshot| snapshot.rate);
        let index = PLAYBACK_RATES
            .iter()
            .position(|choice| (choice - rate).abs() < 0.001)
            .unwrap_or(2);
        let entry = self.video.rate_entries[index].clone();
        let view = cx.entity().downgrade();
        let mut options =
            LayerOptions::modal(self.video.rate_menu_focus.clone(), move |window, cx| {
                view.update(cx, |view, cx| view.close_rate_menu(window, cx))
                    .ok();
            });
        options.initial_focus = Some(entry.clone());
        self.video.rate_menu = Some(layers::register(options, window, cx));
        self.drive_rate_presence(true, window, cx);
        window.focus(&entry, cx);
        cx.notify();
    }

    /// ArrowUp / ArrowDown / Home / End navigate the open speed menu's options
    /// (wrapping at both ends for arrows), Enter / Space pick the focused option and
    /// close the menu, Escape is handled by the layer stack, and Tab / Shift+Tab stay
    /// trapped inside the modal menu container.
    fn rate_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rate_menu_open() || event.keystroke.modifiers.modified() {
            return;
        }
        let len = self.video.rate_entries.len();
        if len == 0 {
            return;
        }
        let current = self
            .video
            .rate_entries
            .iter()
            .position(|entry| entry.is_focused(window));
        match event.keystroke.key.as_str() {
            "down" => {
                let next = current.map_or(0, |index| (index + 1) % len);
                cx.stop_propagation();
                let target = self.video.rate_entries[next].clone();
                window.focus(&target, cx);
                cx.notify();
            }
            "up" => {
                let next = current.map_or(len - 1, |index| (index + len - 1) % len);
                cx.stop_propagation();
                let target = self.video.rate_entries[next].clone();
                window.focus(&target, cx);
                cx.notify();
            }
            "home" => {
                cx.stop_propagation();
                let target = self.video.rate_entries[0].clone();
                window.focus(&target, cx);
                cx.notify();
            }
            "end" => {
                cx.stop_propagation();
                let target = self.video.rate_entries[len - 1].clone();
                window.focus(&target, cx);
                cx.notify();
            }
            "enter" | "space" => {
                if let Some(index) = current {
                    cx.stop_propagation();
                    if !event.is_held {
                        self.video_control(vec![PlayerCommand::SetRate(PLAYBACK_RATES[index])], cx);
                        self.close_rate_menu_by(false, window, cx);
                    }
                }
            }
            _ => {}
        }
    }

    /// Closes the speed menu; the focus goes back to its button if it was inside.
    pub(super) fn close_rate_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_rate_menu_by(false, window, cx);
    }

    /// Closes the speed menu immediately without an exit fade (used on video switch,
    /// failure, or deactivation) and without registering a spurious `Busy::UiTransition`.
    fn snap_rate_menu_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.release_rate_menu_layer(false, window, cx);
        self.video.rate_timer = None;
        let now = self.now(cx);
        self.video.rate_presence = ModalPresence::new(
            false,
            motion::effective_reduce_motion(cx),
            ModalMotion::POPOVER,
            now,
        );
    }

    /// Releases the speed menu's layer and restores focus if it was inside.
    fn release_rate_menu_layer(
        &mut self,
        pointer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(layer) = self.video.rate_menu.take() else {
            return false;
        };
        let active = self.is_open();
        let pointer = pointer || std::mem::take(&mut self.video.rate_menu_by_pointer);
        let inside = self.video.rate_menu_focus.contains_focused(window, cx);
        let restore = (active && inside).then(|| {
            if pointer {
                self.video.player_focus.clone()
            } else {
                self.video.rate_focus.clone()
            }
        });
        if let Some(target) = &restore {
            window.focus(target, cx);
        } else if inside {
            layers::focus_root(window, cx);
        }
        layers::release(layer, restore, window, cx);
        true
    }

    /// Closes the speed menu. A focus that was inside goes back to the speed button
    /// after a key, and to the player after a pointer press, whose arrows then seek
    /// (ADR 0088).
    fn close_rate_menu_by(&mut self, pointer: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.release_rate_menu_layer(pointer, window, cx) {
            return;
        }
        self.drive_rate_presence(false, window, cx);
        cx.notify();
    }

    fn drive_rate_presence(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.video
            .rate_presence
            .set_reduced_motion(motion::effective_reduce_motion(cx));
        self.video.rate_timer =
            self.video
                .rate_presence
                .set_open(open, now)
                .map(|(generation, duration)| {
                    hooks::busy_for(Busy::UiTransition, duration);
                    cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(duration).await;
                        this.update_in(cx, |this, window, cx| {
                            if this.video.rate_presence.finish(generation) {
                                cx.notify();
                                window.refresh();
                            }
                        })
                        .ok();
                    })
                });
    }

    fn rate_chosen(
        &mut self,
        rate: f64,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.video_control(vec![PlayerCommand::SetRate(rate)], cx);
        let pointer = !matches!(event, ClickEvent::Keyboard(_));
        self.close_rate_menu_by(pointer, window, cx);
    }

    // ----- drawing -----

    /// The stage of a video: the error state, or the frame (or poster) with its
    /// controls.
    pub(super) fn video_stage(
        &mut self,
        frame: &Frame,
        stage_element: Stateful<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let i18n = &frame.i18n;
        let tokens = frame.theme.tokens();
        let roles = &tokens.roles;
        let (phase, session, snapshot, control_error) = {
            let model = self.video.playback.read(cx).model();
            (
                model.phase(),
                model.session(),
                model.snapshot().copied(),
                model.control_error().map(str::to_owned),
            )
        };
        if phase == VideoPhase::Failed {
            let dark_theme = Theme::new(frame.theme.palette, ThemeName::Dark);
            let dark_tokens = dark_theme.tokens();
            let alert = alert_visuals(dark_tokens, AlertTone::Error);
            return stage_element.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(stage::NOTICE_MARGIN))
                    .child(
                        div()
                            .rounded(px(alert.radius))
                            .bg(color(dark_tokens.roles.bg_surface))
                            .child(
                                div()
                                    .id(MEDIA_ERROR_SELECTOR)
                                    .debug_selector(|| MEDIA_ERROR_SELECTOR.to_owned())
                                    .role(Role::Alert)
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(stage::NOTICE_GAP))
                                    .rounded(px(alert.radius))
                                    .border_1()
                                    .border_color(color(alert.border))
                                    .bg(color(alert.background))
                                    .px(px(stage::NOTICE_PADDING_X))
                                    .py(px(stage::NOTICE_PADDING_Y))
                                    .text_size(px(TYPOGRAPHY.body_md.size))
                                    .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                                    .text_color(color(alert.body))
                                    .child(i18n.t("lightbox.mediaError.video"))
                                    .child(hooks::target(
                                        Target::Button("gallery.retry"),
                                        Button::new(VIDEO_RETRY_ID, i18n.t("gallery.retry"))
                                            .debug_selector(VIDEO_RETRY_ID)
                                            .theme(dark_theme)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.video.playback.update(cx, |playback, cx| {
                                                    playback.send(VideoInput::Retry, cx)
                                                })
                                            })),
                                    )),
                            ),
                    ),
            );
        }
        let Some(rect) = self.video_rect(cx) else {
            return stage_element;
        };
        let shown_frame = self
            .video
            .playback
            .read(cx)
            .shown()
            .filter(|shown| Some(shown.session) == session)
            .map(|shown| {
                (
                    shown.picture.clone(),
                    (shown.width, shown.height),
                    shown.border,
                )
            });
        let summary = &frame.shown.selected.summary;
        let title = SharedString::from(frame.shown.selected.path.clone().unwrap_or_default());

        let picture: AnyElement = match shown_frame {
            Some((picture, pixels, border)) => div()
                .debug_selector(|| VIDEO_FRAME_SELECTOR.to_owned())
                .size_full()
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            // Rendered at the rectangle's size in device pixels, but
                            // never above the video's own: a smaller video, and one
                            // frame between a resize and the next, is drawn larger
                            // than its pixels. The frame's border of its own edge
                            // (ADR 0050) lies outside the rectangle and is cut off, so
                            // the edge is sampled against itself, not a neighbour on
                            // the texture page.
                            let texture = super::stage::texture_bounds(bounds, pixels, border);
                            let _ = window.paint_image(
                                bounds,
                                texture,
                                Corners::default(),
                                picture.clone(),
                                0,
                                false,
                            );
                        },
                    )
                    .size_full(),
                )
                .into_any_element(),
            None => {
                let poster = div()
                    .debug_selector(|| VIDEO_POSTER_SELECTOR.to_owned())
                    .size_full();
                match self.thumbnails.read(cx).picture(&thumbnail_key(summary)) {
                    TilePicture::Ready(picture) => poster
                        .child(img(picture).size_full().object_fit(ObjectFit::Contain))
                        .into_any_element(),
                    TilePicture::Loading | TilePicture::Empty => poster.into_any_element(),
                }
            }
        };
        let player_ring = focus_visible::ring_shows(&self.video.player_focus, window, cx);
        let player = div()
            .id(VIDEO_PLAYER_SELECTOR)
            .debug_selector(|| VIDEO_PLAYER_SELECTOR.to_owned())
            .aria_label(title)
            .absolute()
            .left(px(rect.left as f32))
            .top(px(rect.top as f32))
            .w(px(rect.width as f32))
            .h(px(rect.height as f32))
            .overflow_hidden()
            .child(picture)
            .when(player_ring, |player| {
                player.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_2()
                        .border_color(color(style::highlight(theme::active(cx)))),
                )
            })
            .when(frame.active, |player| {
                player
                    .track_focus(&self.video.player_focus)
                    .key_context(KeyContext::VideoPlayer.name())
                    .on_action(cx.listener(|this, _: &super::VideoSeekBackward, _, cx| {
                        this.seek_by(-SEEK_STEP, cx)
                    }))
                    .on_action(cx.listener(|this, _: &super::VideoSeekForward, _, cx| {
                        this.seek_by(SEEK_STEP, cx)
                    }))
                    .on_key_down(cx.listener(Self::player_key))
                    // Marks the press for the dialog's own press, which comes next.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.video.player_pressed = true),
                    )
                    .on_click(cx.listener(Self::player_clicked))
            });
        let mut stage_element = stage_element.child(player);

        if let (Some(_), true) = (session, frame.active) {
            let labels = ControlLabels::of(i18n);
            stage_element = stage_element
                .child(self.video_controls(frame, rect, snapshot, &labels, window, cx));
            if let Some(_message) = control_error {
                stage_element = stage_element.child(
                    div()
                        .id(VIDEO_CONTROL_ERROR_SELECTOR)
                        .debug_selector(|| VIDEO_CONTROL_ERROR_SELECTOR.to_owned())
                        .role(Role::Alert)
                        .block_mouse_except_scroll()
                        .absolute()
                        .left(px(rect.left as f32))
                        .top(px(rect.top as f32))
                        .w(px(rect.width as f32))
                        .flex()
                        .items_center()
                        .gap(px(style::ERROR_PADDING))
                        .p(px(style::ERROR_PADDING))
                        .bg(color(roles.bg_elevated))
                        .text_size(px(TYPOGRAPHY.body_md.size))
                        .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                        .text_color(color(roles.text_primary))
                        .child(div().flex_1().min_w_0().child(labels.control_error.clone()))
                        .child(
                            Button::new(VIDEO_CONTROL_ERROR_CLOSE_ID, labels.close.clone())
                                .debug_selector(VIDEO_CONTROL_ERROR_CLOSE_ID)
                                .theme(frame.theme)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.video.playback.update(cx, |playback, cx| {
                                        playback.send(VideoInput::DismissControlError, cx)
                                    })
                                })),
                        ),
                );
            }
        }
        stage_element
    }

    /// A button of the video bar (`30px` square by default), with its glyph, hover
    /// fill, focus ring, Precision Studio tooltip, and arrow-key seek binding
    /// (`KeyContext::VideoControl`).
    #[allow(clippy::too_many_arguments)]
    fn video_button(
        &self,
        id: &'static str,
        focus: &FocusHandle,
        content: AnyElement,
        aria_label: String,
        tooltip: TooltipContent,
        seeks: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ring = focus_visible::ring_shows(focus, window, cx);
        let theme = theme::active(cx);
        let hover = style::hover(theme);
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .role(Role::Button)
            .aria_label(SharedString::from(aria_label))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_w(px(style::BUTTON_OUTER))
            .h(px(style::BUTTON_OUTER))
            .p(px(style::BUTTON_PADDING))
            .rounded(px(style::BUTTON_RADIUS))
            .text_color(color(style::foreground(theme)))
            .cursor_pointer()
            .hover(move |button| button.bg(color(hover)))
            .track_focus(focus)
            .key_context(KeyContext::VideoControl.name())
            .on_action(
                cx.listener(move |this, _: &super::VideoSeekBackward, _, cx| {
                    if seeks {
                        this.seek_by(-SEEK_STEP, cx)
                    }
                }),
            )
            .on_action(
                cx.listener(move |this, _: &super::VideoSeekForward, _, cx| {
                    if seeks {
                        this.seek_by(SEEK_STEP, cx)
                    }
                }),
            )
            .child(content)
            .when(ring, |button| {
                button.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(style::BUTTON_RADIUS))
                        .border_2()
                        .border_color(color(style::highlight(theme))),
                )
            })
            .tooltip_with_options(
                tooltip,
                TooltipOptions::new(TooltipPlacement::Top).focus_handle(focus.clone()),
                cx,
            )
    }

    fn glyph(path: &'static str, theme: Theme) -> AnyElement {
        gpui::svg()
            .path(path)
            .size(px(GLYPH_SIZE))
            .flex_none()
            .text_color(color(style::foreground(theme)))
            .into_any_element()
    }

    /// A slider of the bar: the trough inset by `SLIDER_PADDING`, `accent` fill,
    /// centered thumb knob, and Tier 3 live-drag tooltip (`TooltipPlacement::Top`).
    #[allow(clippy::too_many_arguments)]
    fn video_slider(
        &self,
        track: Track,
        fraction: f64,
        enabled: bool,
        tooltip: TooltipContent,
        label: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, focus, bounds) = match track {
            Track::Seek => (
                VIDEO_SEEK_SELECTOR,
                &self.video.seek_focus,
                self.video.seek_track.clone(),
            ),
            Track::Volume => (
                VIDEO_VOLUME_SELECTOR,
                &self.video.volume_focus,
                self.video.volume_track.clone(),
            ),
        };
        let fraction = fraction.clamp(0.0, 1.0) as f32;
        let ring = enabled && focus_visible::ring_shows(focus, window, cx);
        let dragging = match track {
            Track::Seek => self.video.seek_drag.is_dragging(),
            Track::Volume => self.video.volume_drag.is_dragging(),
        };
        let theme = theme::active(cx);
        let looks = style::slider(theme);
        let knob = px(looks.thumb_size);
        let trough = px(looks.track_height);
        let inset = px(style::SLIDER_PADDING);
        let lane = div()
            .absolute()
            .left(inset)
            .right(inset)
            .top_0()
            .bottom_0()
            .child(canvas(move |laid, _, _| bounds.set(Some(laid)), |_, _, _, _| {}).size_full())
            .child(
                div()
                    .absolute()
                    .left(gpui::relative(fraction))
                    .top(gpui::relative(0.5))
                    .ml(-knob / 2.)
                    .mt(-knob / 2.)
                    .size(knob)
                    .rounded_full()
                    .border(px(looks.thumb_border_width))
                    .border_color(color(looks.thumb_border))
                    .bg(color(looks.thumb)),
            );
        let view = cx.entity().downgrade();
        let slider = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .role(Role::Slider)
            .aria_label(SharedString::from(label))
            .aria_numeric_value(f64::from(fraction))
            .relative()
            .h(knob)
            .flex()
            .items_center()
            .opacity(if enabled { 1.0 } else { 0.5 })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .mx(inset)
                    .h(trough)
                    .rounded_full()
                    .bg(color(looks.track))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(gpui::relative(fraction))
                            .rounded_full()
                            .bg(color(looks.fill)),
                    ),
            )
            .child(lane)
            .when(ring, |slider| {
                slider.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .border_2()
                        .border_color(color(style::highlight(theme))),
                )
            })
            .tooltip_with_options(
                tooltip,
                TooltipOptions::new(TooltipPlacement::Top)
                    .focus_handle(focus.clone())
                    .live_drag(dragging),
                cx,
            );
        if !enabled {
            return slider;
        }
        slider
            .track_focus(focus)
            .key_context(slider::KEY_CONTEXT)
            .cursor_pointer()
            .on_action(cx.listener(move |this, _: &slider::Increase, _, cx| {
                this.track_key(track, SliderKey::Increase, cx)
            }))
            .on_action(cx.listener(move |this, _: &slider::Decrease, _, cx| {
                this.track_key(track, SliderKey::Decrease, cx)
            }))
            .on_action(cx.listener(move |this, _: &slider::PageUp, _, cx| {
                this.track_key(track, SliderKey::PageUp, cx)
            }))
            .on_action(cx.listener(move |this, _: &slider::PageDown, _, cx| {
                this.track_key(track, SliderKey::PageDown, cx)
            }))
            .on_action(cx.listener(move |this, _: &slider::Home, _, cx| {
                this.track_key(track, SliderKey::Home, cx)
            }))
            .on_action(cx.listener(move |this, _: &slider::End, _, cx| {
                this.track_key(track, SliderKey::End, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.track_pressed(track, event, window, cx)
                }),
            )
            .when(track == Track::Seek, |slider| {
                slider
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        let next = this.track_fraction(Track::Seek, event.position.x);
                        let changed = match (this.video.seek_hover, next) {
                            (Some(prev), Some(curr)) => (prev - curr).abs() > 1e-4,
                            (None, None) => false,
                            _ => true,
                        };
                        if changed {
                            this.video.seek_hover = next;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered && this.video.seek_hover.take().is_some() {
                            cx.notify();
                        }
                    }))
            })
            // Register window-wide drag listeners on every frame while enabled so a fast
            // click whose MouseUp arrives before the next render still releases the drag.
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moved = view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            let is_dragging = moved
                                .read_with(cx, |this, _| match track {
                                    Track::Seek => this.video.seek_drag.is_dragging(),
                                    Track::Volume => this.video.volume_drag.is_dragging(),
                                })
                                .unwrap_or(false);
                            if !is_dragging {
                                return;
                            }
                            if event.dragging() {
                                moved
                                    .update(cx, |this, cx| {
                                        if let Some(fraction) =
                                            this.track_fraction(track, event.position.x)
                                        {
                                            this.track_input(track, fraction, cx);
                                        }
                                    })
                                    .ok();
                            } else {
                                moved.update(cx, |this, cx| this.track_released(cx)).ok();
                            }
                        });
                        let released = view.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left
                            {
                                return;
                            }
                            let is_dragging = released
                                .read_with(cx, |this, _| match track {
                                    Track::Seek => this.video.seek_drag.is_dragging(),
                                    Track::Volume => this.video.volume_drag.is_dragging(),
                                })
                                .unwrap_or(false);
                            if is_dragging {
                                released.update(cx, |this, cx| this.track_released(cx)).ok();
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            )
    }

    /// The bar over the bottom of the video's rectangle.
    fn video_controls(
        &mut self,
        frame: &Frame,
        rect: ImageRect,
        snapshot: Option<media_tagger_client::lightbox::video::PlaybackSnapshot>,
        labels: &ControlLabels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bar = controls_bounds(rect);
        let theme = frame.theme;
        let paused = snapshot.as_ref().is_none_or(|snapshot| snapshot.paused);
        let sounds_muted = snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.sounds_muted());
        let volume = snapshot.as_ref().map_or(1.0, |snapshot| snapshot.volume);
        let mute_glyph = if sounds_muted {
            glyph::VOLUME_MUTED
        } else if volume < 0.5 {
            glyph::VOLUME_LOW
        } else {
            glyph::VOLUME_HIGH
        };
        let can_seek = snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.can_seek());
        let progress = self.video.seek_drag.shown(
            snapshot
                .as_ref()
                .map_or(0.0, |snapshot| snapshot.progress()),
        );
        let volume_shown = volume_percent(snapshot.as_ref(), &self.video.volume_drag);
        let fullscreen = frame.fullscreen;
        let rate = snapshot.as_ref().map_or(1.0, |snapshot| snapshot.rate);

        let i18n = &frame.i18n;
        let seek_fraction = if self.video.seek_drag.is_dragging() {
            progress
        } else {
            self.video.seek_hover.unwrap_or(progress)
        };
        let seek_seconds = snapshot
            .as_ref()
            .filter(|snapshot| snapshot.can_seek())
            .map(|snapshot| seek_fraction * snapshot.duration);
        let seek_label = match seek_seconds {
            Some(seconds) => i18n.t_with(
                "tooltips.seekValue",
                &Params::new().with("time", format_time(seconds)),
            ),
            None => labels.seek.clone(),
        };
        let seek_tooltip =
            TooltipContent::tier2(seek_label, i18n.t("tooltips.seekHint")).shortcut("← / →");
        let seek = self.video_slider(
            Track::Seek,
            progress,
            can_seek,
            seek_tooltip,
            labels.seek.clone(),
            window,
            cx,
        );
        let play_label = labels.play_pause(snapshot.as_ref()).to_owned();
        let play = self
            .video_button(
                VIDEO_PLAY_ID,
                &self.video.play_focus,
                Self::glyph(if paused { glyph::PLAY } else { glyph::PAUSE }, theme),
                play_label.clone(),
                TooltipContent::tier1(play_label).shortcut("Space"),
                true,
                window,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.video_control(vec![PlayerCommand::TogglePause], cx)
            }));
        let mute_label = labels.mute_unmute(snapshot.as_ref()).to_owned();
        let mute = self
            .video_button(
                VIDEO_MUTE_ID,
                &self.video.mute_focus,
                Self::glyph(mute_glyph, theme),
                mute_label.clone(),
                TooltipContent::tier1(mute_label),
                true,
                window,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let snapshot = this.video.playback.read(cx).model().snapshot().copied();
                if let Some(snapshot) = snapshot {
                    this.video_control(mute_toggle(&snapshot), cx);
                }
            }));
        let volume_tooltip = TooltipContent::tier1(i18n.t_with(
            "tooltips.volumeValue",
            &Params::new().with("percent", format!("{volume_shown:.0}")),
        ));
        let volume_slider = self
            .video_slider(
                Track::Volume,
                volume_shown / 100.0,
                true,
                volume_tooltip,
                labels.volume.clone(),
                window,
                cx,
            )
            .w(px(style::VOLUME_WIDTH))
            .flex_none();
        let time = div()
            .debug_selector(|| VIDEO_TIME_SELECTOR.to_owned())
            .mx(px(style::TIME_MARGIN))
            .min_w(px(style::TIME_SIZE * 0.6 * style::TIME_WIDTH_CHARS as f32))
            .flex()
            .justify_center()
            .font_family(fonts::MONO)
            .text_size(px(style::TIME_SIZE))
            .font_weight(weight(TYPOGRAPHY.weight_medium))
            .text_color(color(style::time(theme)))
            .child(time_text(snapshot.as_ref()));
        let rate_bounds = self.video.rate_button.clone();
        let rate_tooltip = TooltipContent::tier2(
            i18n.t("tooltips.playbackSpeed"),
            i18n.t("tooltips.playbackSpeedHint"),
        );
        let rate_button = self
            .video_button(
                VIDEO_RATE_ID,
                &self.video.rate_focus,
                div()
                    .px(px(6.))
                    .h(px(style::SPEED_BUTTON_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(fonts::MONO)
                    .text_size(px(TYPOGRAPHY.mono_sm.size))
                    .font_weight(weight(TYPOGRAPHY.weight_semibold))
                    .child(format_rate(rate))
                    .child(
                        canvas(
                            move |laid, _, _| rate_bounds.set(Some(laid)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .into_any_element(),
                labels.playback_rate.clone(),
                rate_tooltip,
                false,
                window,
                cx,
            )
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                let pointer = !matches!(event, ClickEvent::Keyboard(_));
                if this.rate_menu_open() {
                    this.close_rate_menu_by(pointer, window, cx);
                } else {
                    this.open_rate_menu(pointer, window, cx);
                }
            }));
        let fullscreen_tip = if fullscreen {
            i18n.t("tooltips.exitFullscreen")
        } else {
            i18n.t("tooltips.videoFullscreen")
        };
        let fullscreen_button = self
            .video_button(
                VIDEO_FULLSCREEN_ID,
                &self.video.fullscreen_focus,
                Self::glyph(
                    if fullscreen {
                        glyph::EXIT_FULLSCREEN
                    } else {
                        glyph::FULLSCREEN
                    },
                    theme,
                ),
                labels.fullscreen(fullscreen).to_owned(),
                TooltipContent::tier1(fullscreen_tip).shortcut("F"),
                true,
                window,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.video_fullscreen_clicked(window, cx)));

        // The E2E control surface names each button by the locale key of the label it
        // shows now (ADR 0063): `button:lightbox.videoControls.pause` while it plays.
        let play_key = if paused {
            "lightbox.videoControls.play"
        } else {
            "lightbox.videoControls.pause"
        };
        let mute_key = if sounds_muted {
            "lightbox.videoControls.unmute"
        } else {
            "lightbox.videoControls.mute"
        };
        let fullscreen_key = if fullscreen {
            "lightbox.exitFullscreen"
        } else {
            "lightbox.fullscreen"
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(style::ROW_GAP))
            .child(hooks::target(Target::Button(play_key), play))
            .child(hooks::target(Target::Button(mute_key), mute))
            .child(volume_slider)
            .child(time)
            .child(div().flex_1())
            .child(hooks::target(
                Target::Button("lightbox.videoControls.playbackRate"),
                rate_button,
            ))
            .child(hooks::target(
                Target::Button(fullscreen_key),
                fullscreen_button,
            ));
        let controls = div()
            .id(VIDEO_CONTROLS_SELECTOR)
            .debug_selector(|| VIDEO_CONTROLS_SELECTOR.to_owned())
            .absolute()
            .left(px(bar.left as f32))
            .top(px(bar.top as f32))
            .w(px(bar.width as f32))
            .h(px(bar.height as f32))
            .overflow_hidden()
            // Over the picture: a press on the bar is not a click on the video. It goes
            // no further; the player takes the focus, also from a button of the bar
            // that took it on the press, so the arrows seek (ADR 0088).
            .block_mouse_except_scroll()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_video_player(window, cx);
                    cx.stop_propagation();
                }),
            )
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(
                    color(style::gradient_end(theme).with_alpha_percent(0)),
                    0.,
                ),
                gpui::linear_color_stop(color(style::gradient_end(theme)), 1.),
            ))
            .px(px(style::PADDING_X))
            .pb(px(style::PADDING_Y))
            .flex()
            .flex_col()
            .justify_end()
            .gap(px(2.))
            .child(seek.w_full().h(px(style::SEEK_HEIGHT)))
            .child(row);
        let mut element = div().child(controls);
        if self.video.rate_presence.is_present() {
            element = element.child(self.rate_menu(rate, window, cx));
        }
        element.into_any_element()
    }

    /// The speed menu above its button (`130ms`/`90ms` + `+4px -> 0` on
    /// `LIGHTBOX_POPOVER`), and the scrim that takes a press beside it.
    fn rate_menu(&mut self, rate: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = self.now(cx);
        let opacity = self.video.rate_presence.opacity(now);
        let offset_y = self.video.rate_presence.translate_y(now);
        let open = self.rate_menu_open();
        let viewport = window.viewport_size();
        let theme = theme::active(cx);
        let hover = style::hover(theme);
        let anchor = self
            .video
            .rate_button
            .get()
            .map(|bounds| {
                point(
                    bounds.origin.x + bounds.size.width,
                    bounds.origin.y - px(style::MENU_GAP_ANCHOR) + px(offset_y),
                )
            })
            .unwrap_or_else(|| point(px(0.), px(offset_y)));
        let entries = PLAYBACK_RATES.iter().enumerate().map(|(index, choice)| {
            let choice = *choice;
            let active = (choice - rate).abs() < 0.001;
            let focus = self.video.rate_entries[index].clone();
            let ring = open && focus_visible::ring_shows(&focus, window, cx);
            let selector = rate_option_selector(choice);
            div()
                .id(SharedString::from(selector.clone()))
                .when(open, |entry| entry.debug_selector(move || selector.clone()))
                .role(Role::MenuItem)
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .w(px(style::MENU_ENTRY_WIDTH))
                .h(px(style::MENU_ENTRY_HEIGHT))
                .rounded(px(style::MENU_ENTRY_RADIUS))
                .font_family(fonts::MONO)
                .text_color(color(style::foreground(theme)))
                .text_size(px(TYPOGRAPHY.mono_sm.size))
                // The current speed: `accent_text` on `accent_subtle`, with check mark.
                .when(active, |entry| {
                    entry
                        .font_weight(weight(TYPOGRAPHY.weight_semibold))
                        .text_color(color(style::menu_active_text(theme)))
                        .bg(color(style::menu_active_background(theme)))
                })
                .child(format_rate(choice))
                .when(active, |entry| {
                    entry.child(
                        Icon::new(IconName::Check)
                            .size(12.0)
                            .color(color(style::menu_active_text(theme))),
                    )
                })
                .when(ring, |entry| {
                    entry.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(style::MENU_ENTRY_RADIUS))
                            .border_2()
                            .border_color(color(style::highlight(theme))),
                    )
                })
                .when(open, |entry| {
                    entry
                        .cursor_pointer()
                        .hover(move |entry| entry.bg(color(hover)))
                        .track_focus(&focus)
                        .on_click(cx.listener(move |this, event, window, cx| {
                            this.rate_chosen(choice, event, window, cx)
                        }))
                })
        });
        let menu_bg = style::menu_background(theme);
        let menu = div()
            .id(VIDEO_RATE_MENU_SELECTOR)
            .when(open, |menu| {
                menu.debug_selector(|| VIDEO_RATE_MENU_SELECTOR.to_owned())
                    .track_focus(&self.video.rate_menu_focus)
                    .on_key_down(cx.listener(Self::rate_menu_key))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .occlude()
            })
            .role(Role::Menu)
            .flex()
            .flex_col()
            .gap(px(style::MENU_GAP))
            .p(px(style::MENU_PADDING))
            .rounded(px(style::MENU_RADIUS))
            .border_1()
            .border_color(color(style::menu_border(theme)))
            .bg(color(menu_bg))
            .shadow(fading_shadows(style::menu_shadow(theme), menu_bg, opacity))
            .opacity(opacity)
            // A deferred menu is painted with the window's defaults: the font is set
            // here.
            .font_family(fonts::SANS)
            .children(entries);
        let mut layer = div();
        if open {
            let scrim = div()
                .id(VIDEO_RATE_SCRIM_SELECTOR)
                .debug_selector(|| VIDEO_RATE_SCRIM_SELECTOR.to_owned())
                .occlude()
                .w(viewport.width)
                .h(viewport.height)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_rate_menu_by(true, window, cx);
                    }),
                )
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            layer = layer.child(
                gpui::anchored()
                    .position(point(px(0.), px(0.)))
                    .child(scrim),
            );
        }
        deferred(
            layer.child(
                gpui::anchored()
                    .position(anchor)
                    .anchor(gpui::Anchor::BottomRight)
                    .snap_to_window()
                    .child(menu),
            ),
        )
        .with_priority(crate::ui::layers::priority::LIGHTBOX_POPOVER)
        .into_any_element()
    }
}
