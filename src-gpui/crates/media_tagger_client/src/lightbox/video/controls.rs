//! The rules of the video's control bar (`NativeVideoControls` of the Tauri player)
//! and where the frame is drawn.
//!
//! The bar lies over the bottom of the video's rectangle, [`CONTROLS_HEIGHT`] high and
//! never higher than the video ([`controls_bounds`]): the seek slider across its whole
//! width above a row with play/pause, mute, the volume slider and the time on the
//! left, and the playback rate and fullscreen on the right. The measures and colours
//! are in [`style`].

use crate::{
    i18n::{I18n, Params},
    lightbox::{
        image_controls::ImageRect,
        pan_zoom::{calculate_fitted_media_size, MediaDimensions},
    },
};

use super::port::{PlaybackSnapshot, PlayerCommand};

/// The height of the bar (`NATIVE_CONTROLS_HEIGHT`).
pub const CONTROLS_HEIGHT: f32 = 88.0;

/// The rates of the speed menu, in its order.
pub const PLAYBACK_RATES: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// How far the arrow keys seek, in seconds.
pub const SEEK_STEP: f64 = 5.0;

/// The measures and colours of the bar (design v2, D19): the layout of
/// `NATIVE_CONTROLS_CSS` with round buttons, the slider of `controls::slider_visuals`
/// and the speed menu as a popover. The bar always lies on a dark gradient over the
/// video, so every colour is a role of the palette's dark mode, whatever the mode.
pub mod style {
    use crate::controls::{slider_visuals, SliderVisuals};
    use crate::theme::{Rgba, Shadow, Theme, ThemeName, ThemeTokens, RADII};

    /// Integrated video overlay padding (`px: 14px`, `pb: 10px`).
    pub const PADDING_Y: f32 = 10.0;
    pub const PADDING_X: f32 = 14.0;
    /// Buttons: `30×30px` circles (`RADII.full`), `RADII.sm` pill for speed text.
    pub const BUTTON_SIZE: f32 = 30.0;
    pub const BUTTON_PADDING: f32 = 0.0;
    pub const BUTTON_OUTER: f32 = BUTTON_SIZE + 2.0 * BUTTON_PADDING;
    pub const BUTTON_RADIUS: f32 = RADII.full;
    pub const SPEED_BUTTON_HEIGHT: f32 = 26.0;
    pub const SPEED_BUTTON_PADDING_X: f32 = 8.0;
    pub const SPEED_BUTTON_RADIUS: f32 = RADII.sm;
    /// The fill of a button under the pointer: the foreground at 14 %.
    pub const HOVER_PERCENT: u8 = 14;
    /// The row's spacing and the time's margin.
    pub const ROW_GAP: f32 = 6.0;
    pub const TIME_MARGIN: f32 = 4.0;
    /// The time: `mono-sm` (11 px), eleven characters wide.
    pub const TIME_SIZE: f32 = 11.0;
    pub const TIME_WIDTH_CHARS: usize = 11;
    /// Sliders: `6px` inset around track; seek row `24px` high; inline volume slider `64px` wide.
    pub const SLIDER_PADDING: f32 = 6.0;
    pub const SEEK_HEIGHT: f32 = 24.0;
    pub const VOLUME_WIDTH: f32 = 64.0;
    /// The speed menu: upward anchored popover (`RADII.md = 8px`, `padding: 4px`,
    /// `border_default`, `shadows.md`), entries `84×28` with `RADII.xs (4px)`.
    pub const MENU_PADDING: f32 = 4.0;
    pub const MENU_RADIUS: f32 = RADII.md;
    pub const MENU_GAP_ANCHOR: f32 = 8.0;
    pub const MENU_ENTRY_WIDTH: f32 = 84.0;
    pub const MENU_ENTRY_HEIGHT: f32 = 28.0;
    pub const MENU_ENTRY_RADIUS: f32 = RADII.xs;
    pub const MENU_GAP: f32 = 2.0;
    /// The control error over the video: `p-2`.
    pub const ERROR_PADDING: f32 = 8.0;

    /// The tokens the bar is drawn with: the palette's dark mode.
    pub const fn tokens(theme: Theme) -> &'static ThemeTokens {
        theme.palette.tokens(ThemeName::Dark)
    }

    /// The glyphs and the speed's text: `stage_video_text`.
    pub const fn foreground(theme: Theme) -> Rgba {
        tokens(theme).roles.stage_video_text
    }

    /// A button under the pointer.
    pub const fn hover(theme: Theme) -> Rgba {
        foreground(theme).with_alpha_percent(HOVER_PERCENT)
    }

    /// The time: `text_secondary` of the dark palette.
    pub const fn time(theme: Theme) -> Rgba {
        tokens(theme).roles.text_secondary
    }

    /// The end of the gradient behind the bar: `stage_video_scrim`.
    pub const fn gradient_end(theme: Theme) -> Rgba {
        tokens(theme).roles.stage_video_scrim
    }

    /// The focus rings: `accent`.
    pub const fn highlight(theme: Theme) -> Rgba {
        tokens(theme).roles.accent
    }

    /// The current speed option's label in the dark menu: `accent_text`.
    pub const fn menu_active_text(theme: Theme) -> Rgba {
        tokens(theme).roles.accent_text
    }

    /// The current speed option's fill in the dark menu: `accent_subtle`.
    pub const fn menu_active_background(theme: Theme) -> Rgba {
        tokens(theme).roles.accent_subtle
    }

    /// The sliders: the shared slider's track, fill and thumb.
    pub fn slider(theme: Theme) -> SliderVisuals {
        slider_visuals(tokens(theme))
    }

    /// The speed menu's fill and edge (`bg_elevated` / `border_default`).
    pub const fn menu_background(theme: Theme) -> Rgba {
        tokens(theme).roles.bg_elevated
    }

    pub const fn menu_border(theme: Theme) -> Rgba {
        tokens(theme).roles.border_default
    }

    pub const fn menu_shadow(theme: Theme) -> &'static [Shadow] {
        tokens(theme).shadows.md
    }
}

/// The texts of the bar in the active language (`labels` of `LightboxVideoPlayer.tsx`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlLabels {
    pub play: String,
    pub pause: String,
    pub mute: String,
    pub unmute: String,
    pub volume: String,
    pub seek: String,
    pub playback_rate: String,
    pub fullscreen: String,
    pub exit_fullscreen: String,
    /// The notice of a control that failed, and its close button.
    pub control_error: String,
    pub close: String,
}

impl ControlLabels {
    /// The locale keys of the labels, in field order.
    pub const KEYS: [&'static str; 11] = [
        "lightbox.videoControls.play",
        "lightbox.videoControls.pause",
        "lightbox.videoControls.mute",
        "lightbox.videoControls.unmute",
        "lightbox.videoControls.volume",
        "lightbox.videoControls.seek",
        "lightbox.videoControls.playbackRate",
        "lightbox.fullscreen",
        "lightbox.exitFullscreen",
        "lightbox.videoControls.controlError",
        "common.close",
    ];

    pub fn of(i18n: &I18n<'_>) -> Self {
        let [play, pause, mute, unmute, volume, seek, playback_rate, fullscreen, exit_fullscreen, control_error, close] =
            Self::KEYS.map(|key| i18n.t(key));
        Self {
            play,
            pause,
            mute,
            unmute,
            volume,
            seek,
            playback_rate,
            fullscreen,
            exit_fullscreen,
            control_error,
            close,
        }
    }

    /// The play button's tooltip: Play while paused (or before any snapshot).
    pub fn play_pause(&self, snapshot: Option<&PlaybackSnapshot>) -> &str {
        if snapshot.is_none_or(|snapshot| snapshot.paused) {
            &self.play
        } else {
            &self.pause
        }
    }

    /// The mute button's tooltip: Unmute while it sounds muted.
    pub fn mute_unmute(&self, snapshot: Option<&PlaybackSnapshot>) -> &str {
        if snapshot.is_some_and(PlaybackSnapshot::sounds_muted) {
            &self.unmute
        } else {
            &self.mute
        }
    }

    /// The fullscreen button's tooltip.
    pub fn fullscreen(&self, fullscreen: bool) -> &str {
        if fullscreen {
            &self.exit_fullscreen
        } else {
            &self.fullscreen
        }
    }

    /// The volume slider's live Tier 3 tooltip (`Volume · 40%`).
    pub fn volume_tooltip(&self, percent: f64) -> String {
        format!("{} · {:.0}%", self.volume, percent)
    }

    /// The seek slider's live Tier 3 tooltip (`Seek · 0:14`).
    pub fn seek_tooltip(&self, seconds: f64) -> String {
        format!("{} · {}", self.seek, format_time(seconds))
    }
}

/// `format_time`: `m:ss`, or `h:mm:ss` from an hour on; whole seconds, rounded.
pub fn format_time(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0).round() as u64
    } else {
        0
    };
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The time of the bar: `current / duration`.
pub fn time_text(snapshot: Option<&PlaybackSnapshot>) -> String {
    let (current, duration) = snapshot.map_or((0.0, 0.0), |snapshot| {
        (snapshot.current_time, snapshot.duration)
    });
    format!("{} / {}", format_time(current), format_time(duration))
}

/// `format_rate`: `1×`, `0.75×`, `1.5×`.
pub fn format_rate(rate: f64) -> String {
    if (rate - rate.round()).abs() < 0.001 {
        format!("{}×", rate.round() as i64)
    } else {
        let value = format!("{rate:.2}");
        format!("{}×", value.trim_end_matches('0').trim_end_matches('.'))
    }
}

/// The mute button: at zero volume it brings the volume back to 100 % and unmutes,
/// else it toggles mute and keeps the level.
pub fn mute_toggle(snapshot: &PlaybackSnapshot) -> Vec<PlayerCommand> {
    if snapshot.volume <= 0.0 {
        vec![
            PlayerCommand::SetVolume(1.0),
            PlayerCommand::SetMuted(false),
        ]
    } else {
        vec![PlayerCommand::SetMuted(!snapshot.muted)]
    }
}

/// The volume slider moved to `percent` (0 to 100): the volume is set, and a volume
/// above zero unmutes.
pub fn volume_change(percent: f64) -> Vec<PlayerCommand> {
    let volume = if percent.is_finite() {
        percent.clamp(0.0, 100.0) / 100.0
    } else {
        0.0
    };
    let mut commands = vec![PlayerCommand::SetVolume(volume)];
    if volume > 0.0 {
        commands.push(PlayerCommand::SetMuted(false));
    }
    commands
}

/// The seek slider moved to `fraction` (0 to 1): a seek to that share of the
/// duration; nothing while the duration is unknown.
pub fn seek_to(fraction: f64, snapshot: &PlaybackSnapshot) -> Option<PlayerCommand> {
    if !snapshot.can_seek() || !fraction.is_finite() {
        return None;
    }
    Some(PlayerCommand::Seek(
        fraction.clamp(0.0, 1.0) * snapshot.duration,
    ))
}

/// A slider the user may be dragging (`track_slider_drag`): while the button is held,
/// a snapshot does not move it, so it does not jump back under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SliderDrag {
    held: Option<f64>,
}

impl SliderDrag {
    /// The button went down on the slider at `value`.
    pub fn press(&mut self, value: f64) {
        self.held = Some(value);
    }

    /// The pointer moved with the button held.
    pub fn drag(&mut self, value: f64) {
        if self.held.is_some() {
            self.held = Some(value);
        }
    }

    /// The button was released, or the grab was lost.
    pub fn release(&mut self) {
        self.held = None;
    }

    pub fn is_dragging(&self) -> bool {
        self.held.is_some()
    }

    /// What the slider shows: the dragged value while dragging, else the snapshot's.
    pub fn shown(&self, snapshot_value: f64) -> f64 {
        self.held.unwrap_or(snapshot_value)
    }
}

/// `native_controls_bounds`: the bar over the bottom of the video's rectangle,
/// [`CONTROLS_HEIGHT`] high and cut to the video's height, in whole pixels.
pub fn controls_bounds(video: ImageRect) -> ImageRect {
    let height = video.height.round();
    let controls = f64::from(CONTROLS_HEIGHT).min(height);
    ImageRect {
        left: video.left.round(),
        top: video.top.round() + height - controls,
        width: video.width.round(),
        height: controls,
    }
}

/// The size the video is shown at before the player reports its own: the asset's
/// stored dimensions, else 16:9 (`aspectRatio` of `LightboxMediaStage.tsx`).
pub fn display_dimensions(
    metadata: Option<(u32, u32)>,
    stored: (Option<i64>, Option<i64>),
) -> MediaDimensions {
    if let Some((width, height)) = metadata.filter(|(width, height)| *width > 0 && *height > 0) {
        return MediaDimensions::new(f64::from(width), f64::from(height));
    }
    match stored {
        (Some(width), Some(height)) if width > 0 && height > 0 => {
            MediaDimensions::new(width as f64, height as f64)
        }
        _ => MediaDimensions::new(16.0, 9.0),
    }
}

/// The video's rectangle in a stage `stage_width` x `stage_height`: its dimensions
/// fitted into the stage and centred, relative to the stage's top left corner. Empty
/// while the stage has no size.
pub fn video_rect(dimensions: MediaDimensions, stage_width: f64, stage_height: f64) -> ImageRect {
    let fitted =
        calculate_fitted_media_size(dimensions, MediaDimensions::new(stage_width, stage_height));
    if fitted.width <= 0.0 || fitted.height <= 0.0 {
        return ImageRect::default();
    }
    ImageRect {
        left: (stage_width - fitted.width) / 2.0,
        top: (stage_height - fitted.height) / 2.0,
        width: fitted.width,
        height: fitted.height,
    }
}

/// The size frames are rendered at: the rectangle in device pixels (`scale` device
/// pixels to one logical pixel), never larger than the video itself when its size is
/// known, keeping its shape. At least one pixel each way.
pub fn render_size(
    rect_width: f64,
    rect_height: f64,
    scale: f64,
    source: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if !(rect_width > 0.0 && rect_height > 0.0 && scale > 0.0) {
        return None;
    }
    let mut width = rect_width * scale;
    let mut height = rect_height * scale;
    if let Some((source_width, source_height)) =
        source.filter(|(width, height)| *width > 0 && *height > 0)
    {
        let shrink = (f64::from(source_width) / width)
            .min(f64::from(source_height) / height)
            .min(1.0);
        width *= shrink;
        height *= shrink;
    }
    Some((
        (width.round() as u32).max(1),
        (height.round() as u32).max(1),
    ))
}

/// The parameters of the volume tooltip: the percent the slider shows.
pub fn volume_percent(snapshot: Option<&PlaybackSnapshot>, drag: &SliderDrag) -> f64 {
    drag.shown(snapshot.map_or(1.0, |snapshot| snapshot.volume)) * 100.0
}

/// A label with a parameter, for the dialog's accessible name of the player.
pub fn player_label(i18n: &I18n<'_>, name: &str) -> String {
    i18n.t_with("lightbox.previewDialog", &Params::new().with("name", name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(volume: f64, muted: bool) -> PlaybackSnapshot {
        PlaybackSnapshot {
            volume,
            muted,
            paused: false,
            duration: 10.0,
            ..PlaybackSnapshot::new(1)
        }
    }

    /// `formats_native_control_time_and_rate_labels` of `surface.rs`.
    #[test]
    fn formats_time_and_rate_labels() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.0), "1:05");
        assert_eq!(format_time(3661.0), "1:01:01");
        assert_eq!(format_time(f64::NAN), "0:00");
        assert_eq!(format_time(-3.0), "0:00");
        assert_eq!(format_rate(1.0), "1×");
        assert_eq!(format_rate(0.75), "0.75×");
        assert_eq!(format_rate(1.5), "1.5×");
        assert_eq!(format_rate(2.0), "2×");
        assert_eq!(
            PLAYBACK_RATES.map(format_rate),
            ["0.5×", "0.75×", "1×", "1.25×", "1.5×", "2×"]
        );
        assert_eq!(time_text(None), "0:00 / 0:00");
        let mut snapshot = playing(1.0, false);
        snapshot.current_time = 4.4;
        assert_eq!(time_text(Some(&snapshot)), "0:04 / 0:10");
    }

    /// `limits_the_input_receiving_overlay_to_the_bottom_of_the_video`.
    #[test]
    fn the_bar_lies_over_the_bottom_of_the_video_and_never_above_it() {
        let rect = |left, top, width, height| ImageRect {
            left,
            top,
            width,
            height,
        };
        assert_eq!(
            controls_bounds(rect(20.0, 30.0, 640.0, 360.0)),
            rect(20.0, 302.0, 640.0, 88.0)
        );
        assert_eq!(
            controls_bounds(rect(20.0, 30.0, 200.0, 40.0)),
            rect(20.0, 30.0, 200.0, 40.0)
        );
    }

    #[test]
    fn mute_keeps_the_level_and_unmuting_at_zero_brings_back_full_volume() {
        assert_eq!(
            mute_toggle(&playing(0.4, false)),
            [PlayerCommand::SetMuted(true)]
        );
        assert_eq!(
            mute_toggle(&playing(0.4, true)),
            [PlayerCommand::SetMuted(false)]
        );
        assert_eq!(
            mute_toggle(&playing(0.0, true)),
            [
                PlayerCommand::SetVolume(1.0),
                PlayerCommand::SetMuted(false)
            ]
        );
        assert_eq!(
            mute_toggle(&playing(0.0, false)),
            [
                PlayerCommand::SetVolume(1.0),
                PlayerCommand::SetMuted(false)
            ]
        );
    }

    #[test]
    fn raising_the_volume_unmutes_and_zero_does_not() {
        assert_eq!(
            volume_change(40.0),
            [
                PlayerCommand::SetVolume(0.4),
                PlayerCommand::SetMuted(false)
            ]
        );
        assert_eq!(volume_change(0.0), [PlayerCommand::SetVolume(0.0)]);
        assert_eq!(
            volume_change(250.0),
            [
                PlayerCommand::SetVolume(1.0),
                PlayerCommand::SetMuted(false)
            ]
        );
        assert_eq!(volume_change(f64::NAN), [PlayerCommand::SetVolume(0.0)]);
    }

    #[test]
    fn seeking_waits_for_a_known_duration() {
        let unknown = PlaybackSnapshot::new(1);
        assert_eq!(seek_to(0.5, &unknown), None);
        let known = playing(1.0, false);
        assert_eq!(seek_to(0.5, &known), Some(PlayerCommand::Seek(5.0)));
        assert_eq!(seek_to(1.5, &known), Some(PlayerCommand::Seek(10.0)));
        assert_eq!(seek_to(f64::NAN, &known), None);
    }

    #[test]
    fn a_snapshot_does_not_move_a_slider_under_the_pointer() {
        let mut drag = SliderDrag::default();
        assert_eq!(drag.shown(0.3), 0.3);
        drag.drag(0.9);
        assert!(!drag.is_dragging(), "a move without a press drags nothing");
        drag.press(0.5);
        drag.drag(0.7);
        assert!(drag.is_dragging());
        assert_eq!(drag.shown(0.3), 0.7);
        drag.release();
        assert_eq!(drag.shown(0.3), 0.3);
        assert_eq!(volume_percent(None, &drag), 100.0);
    }

    #[test]
    fn the_video_is_fitted_and_centred_in_the_stage() {
        let dimensions = display_dimensions(None, (Some(160), Some(90)));
        let rect = video_rect(dimensions, 1000.0, 1000.0);
        assert_eq!(rect.width, 1000.0);
        assert_eq!(rect.height, 562.5);
        assert_eq!(rect.left, 0.0);
        assert_eq!(rect.top, 218.75);
        assert_eq!(video_rect(dimensions, 0.0, 400.0), ImageRect::default());
        // Metadata first, then the stored size, then 16:9.
        assert_eq!(
            display_dimensions(Some((90, 160)), (Some(160), Some(90))),
            MediaDimensions::new(90.0, 160.0)
        );
        assert_eq!(
            display_dimensions(Some((0, 0)), (None, Some(90))),
            MediaDimensions::new(16.0, 9.0)
        );
    }

    #[test]
    fn frames_are_rendered_at_the_shown_size_and_never_above_the_source() {
        assert_eq!(render_size(640.0, 360.0, 1.0, None), Some((640, 360)));
        assert_eq!(render_size(640.0, 360.0, 2.0, None), Some((1280, 720)));
        assert_eq!(
            render_size(640.0, 360.0, 2.0, Some((320, 180))),
            Some((320, 180))
        );
        assert_eq!(
            render_size(640.0, 360.0, 1.0, Some((1920, 1080))),
            Some((640, 360))
        );
        // A cap whose shape differs from the shown box keeps the source's shape.
        let (width, height) = render_size(400.0, 400.0, 1.0, Some((200, 100))).unwrap();
        assert!(width <= 200 && height <= 100, "{width} x {height}");
        assert_eq!(render_size(0.0, 360.0, 1.0, None), None);
        assert_eq!(render_size(0.2, 0.2, 1.0, None), Some((1, 1)));
    }

    /// The bar lies on the video in either mode: its colours are the dark mode's roles
    /// of the palette (design v2, D19), never a colour written into the code.
    #[test]
    fn the_bar_takes_the_dark_roles_of_the_palette_in_both_modes() {
        use crate::theme::{Theme, ThemeName};

        for theme in Theme::ALL {
            let dark = theme.palette.tokens(ThemeName::Dark);
            assert_eq!(style::foreground(theme), dark.roles.stage_video_text);
            assert_eq!(style::time(theme), dark.roles.text_secondary);
            assert_eq!(style::highlight(theme), dark.roles.accent);
            assert_eq!(style::slider(theme).fill, dark.roles.accent);
            assert_eq!(style::menu_background(theme), dark.roles.bg_elevated);
            assert_eq!(style::gradient_end(theme), dark.roles.stage_video_scrim);
        }
        assert_eq!(style::BUTTON_OUTER, 30.0);
        assert_eq!(style::VOLUME_WIDTH, 64.0);
        assert_eq!(style::BUTTON_RADIUS, crate::theme::RADII.full, "a circle");
    }

    #[test]
    fn the_labels_follow_the_snapshot() {
        let labels = ControlLabels {
            play: "Play".into(),
            pause: "Pause".into(),
            mute: "Mute".into(),
            unmute: "Unmute".into(),
            volume: "Volume".into(),
            seek: "Seek".into(),
            playback_rate: "Playback speed".into(),
            fullscreen: "Fullscreen".into(),
            exit_fullscreen: "Exit fullscreen".into(),
            control_error: "Could not update playback.".into(),
            close: "Close".into(),
        };
        assert_eq!(labels.play_pause(None), "Play");
        assert_eq!(labels.play_pause(Some(&playing(1.0, false))), "Pause");
        assert_eq!(labels.mute_unmute(None), "Mute");
        assert_eq!(labels.mute_unmute(Some(&playing(0.0, false))), "Unmute");
        assert_eq!(labels.fullscreen(true), "Exit fullscreen");
        assert_eq!(labels.volume_tooltip(40.0), "Volume · 40%");
        assert_eq!(labels.seek_tooltip(14.0), "Seek · 0:14");
    }

    #[test]
    fn the_shown_size_comes_from_the_first_size_with_two_positive_sides() {
        let stored = (Some(640), Some(360));
        let sixteen_nine = MediaDimensions::new(16.0, 9.0);
        // Metadata with a side of zero is no size: the stored one is used.
        for metadata in [(0, 10), (10, 0), (0, 0)] {
            assert_eq!(
                display_dimensions(Some(metadata), stored),
                MediaDimensions::new(640.0, 360.0),
                "{metadata:?}"
            );
        }
        // A stored size with a side that is not positive is no size either.
        for stored in [
            (Some(0), Some(5)),
            (Some(5), Some(0)),
            (Some(-1), Some(5)),
            (Some(5), Some(-1)),
            (Some(0), Some(0)),
            (None, Some(5)),
            (Some(5), None),
            (None, None),
        ] {
            assert_eq!(display_dimensions(None, stored), sixteen_nine, "{stored:?}");
            assert_eq!(
                display_dimensions(Some((0, 10)), stored),
                sixteen_nine,
                "{stored:?}"
            );
        }
        // The smallest size there is is a size.
        assert_eq!(
            display_dimensions(None, (Some(1), Some(1))),
            MediaDimensions::new(1.0, 1.0)
        );
        assert_eq!(
            display_dimensions(Some((1, 1)), (Some(640), Some(360))),
            MediaDimensions::new(1.0, 1.0)
        );
    }

    #[test]
    fn a_video_in_a_stage_wider_than_its_shape_is_centred_across() {
        // 16:9 fitted into 1600 x 450 is 800 x 450, with 400 free on each side.
        let rect = video_rect(MediaDimensions::new(16.0, 9.0), 1600.0, 450.0);
        assert_eq!(
            rect,
            ImageRect {
                left: 400.0,
                top: 0.0,
                width: 800.0,
                height: 450.0,
            }
        );
        // And in a stage taller than its shape, down.
        let rect = video_rect(MediaDimensions::new(16.0, 9.0), 800.0, 900.0);
        assert_eq!(
            rect,
            ImageRect {
                left: 0.0,
                top: 225.0,
                width: 800.0,
                height: 450.0,
            }
        );
    }

    #[test]
    fn nothing_is_rendered_for_a_rectangle_or_a_scale_without_size() {
        assert_eq!(render_size(640.0, 0.0, 1.0, None), None);
        assert_eq!(render_size(0.0, 360.0, 1.0, None), None);
        assert_eq!(render_size(640.0, 360.0, 0.0, None), None);
        assert_eq!(render_size(640.0, 360.0, -1.0, None), None);
    }

    #[test]
    fn a_source_without_a_size_does_not_shrink_the_frames() {
        for source in [(0, 360), (640, 0), (0, 0)] {
            assert_eq!(
                render_size(640.0, 360.0, 1.0, Some(source)),
                Some((640, 360)),
                "{source:?}"
            );
        }
        assert_eq!(
            render_size(640.0, 360.0, 1.0, Some((1, 1))),
            Some((1, 1)),
            "the smallest source there is"
        );
    }

    #[test]
    fn a_rectangle_larger_than_the_source_is_shrunk_to_it_keeping_its_shape() {
        // 800 x 450 at scale 2 is 1600 x 900 device pixels.
        assert_eq!(
            render_size(800.0, 450.0, 2.0, Some((640, 360))),
            Some((640, 360))
        );
        // The narrower side of the source decides, whichever it is.
        assert_eq!(
            render_size(800.0, 450.0, 2.0, Some((320, 360))),
            Some((320, 180))
        );
        assert_eq!(
            render_size(800.0, 450.0, 2.0, Some((640, 180))),
            Some((320, 180))
        );
    }

    #[test]
    fn the_player_is_named_for_the_asset_it_shows() {
        let i18n = I18n::new(crate::i18n::Language::En);
        assert_eq!(player_label(&i18n, "clip.mp4"), "Preview clip.mp4");
    }

    #[test]
    fn speed_menu_active_option_uses_dark_accent_text_and_subtle_fill() {
        use crate::theme::{Theme, ThemeName};

        for theme in Theme::ALL {
            let dark_roles = &Theme::new(theme.palette, ThemeName::Dark).tokens().roles;
            assert_eq!(style::highlight(theme), dark_roles.accent);
            assert_eq!(style::menu_active_text(theme), dark_roles.accent_text);
            assert_eq!(
                style::menu_active_background(theme),
                dark_roles.accent_subtle
            );
        }
    }
}
