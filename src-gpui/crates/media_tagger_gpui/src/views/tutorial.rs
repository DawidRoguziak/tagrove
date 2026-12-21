//! First-run onboarding tutorial modal (`TutorialView`) and embedded GIF player
//! (`TutorialPlayer`, Precision Studio v3.1).
//!
//! Mounted in [`super::shell::ShellView`] beside [`super::lightbox::LightboxView`] so it
//! works identically on genuine first launch over the gallery and when replayed from
//! Settings → About.
//!
//! - **Modal chrome:** uses [`crate::ui::modal::Modal`] (`flush(true)`, `max_width: 680px`,
//!   `layers::priority::MODAL`), with Escape handled solely by `ui::layers` →
//!   [`ModalEvent::Dismiss`], Tab trapped inside the modal, and focus restored on close.
//! - **GIF playback (`TutorialPlayer`):** lazily decodes embedded `&'static [u8]` GIFs off
//!   the UI thread through [`crate::media::animation::FrameSource::from_reader`] and
//!   [`crate::media::guarded`], advances frames on [`media_tagger_client::animation::Schedule`],
//!   paints via `canvas` + `Window::paint_image` with repeated-edge `edge_border` padding and
//!   rounded corners, releases all textures via `cx.drop_image` on slide switch/close, and
//!   reports timer-driven ticks via [`crate::control::hooks::media_frame_drawn`] so E2E
//!   `IdleWatch` settles cleanly.
//! - **Motion preference:** under [`crate::ui::motion::effective_reduce_motion`], modal
//!   transitions collapse to `0ms` and `TutorialPlayer` starts paused on frame `0` with an
//!   explicit Play/Pause toggle (`control:tutorial-play`).

use std::{
    io::Cursor,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    actions, canvas, div, point, prelude::*, px, size, App, Bounds, Context, Corners, Entity,
    FocusHandle, Focusable as _, KeyBinding, Pixels, RenderImage, Role, SharedString, Subscription,
    Task, Window,
};
use media_tagger_client::{
    animation::{AnimationId, Plays, Schedule},
    controls::{
        dialog_visuals, ButtonSize, ButtonVariant, FocusRing, SpinnerSize, TooltipContent,
        TooltipPlacement,
    },
    i18n::Params,
    icons::IconName,
    lightbox::{bordered_rect, ImageRect, PictureFormat},
    overlay::{ModalSize, ModalSnapshot},
    probe::TutorialPlayerFacts,
    runtime::RuntimeInput,
    shortcuts::{KeyContext, ShortcutCommand, SHORTCUTS},
    theme::{RADII, TYPOGRAPHY},
    tutorial::{TutorialInput, TUTORIAL_SLIDES},
};

use crate::{
    animations::{DrawFrame, Picture},
    control::hooks::{self, Target},
    media::{
        animation::{AnimationFrame, Fit, FrameSource, Step},
        guarded,
        reduce::Bitmap,
    },
    runtime::Runtime,
    ui::{
        badge::Badge,
        button::Button,
        focus_visible, fonts, layers,
        logo::logo,
        modal::{self, Modal, ModalEvent, ModalState},
        motion,
        spinner::Spinner,
        theme::{self, color, focus_ring, weight, RingBorder},
        tooltip::{TooltipExt, TooltipOptions},
        tutorial_assets, window_frame,
    },
};

/// Element id and debug selector of the tutorial modal.
pub const TUTORIAL_DIALOG_ID: &str = "tutorial-modal";
pub const TUTORIAL_CLOSE_ID: &str = "tutorial-close";
pub const TUTORIAL_PLAY_ID: &str = "tutorial-play";
pub const TUTORIAL_SKIP_ID: &str = "tutorial-skip";
pub const TUTORIAL_PREV_ID: &str = "tutorial-prev";
pub const TUTORIAL_NEXT_ID: &str = "tutorial-next";
pub const TUTORIAL_FINISH_ID: &str = "tutorial-finish";
pub const TUTORIAL_STAGE_SELECTOR: &str = "tutorial-stage";
pub const TUTORIAL_STEP_BADGE_SELECTOR: &str = "tutorial-step-badge";
pub const TUTORIAL_SLIDE_TITLE_SELECTOR: &str = "tutorial-slide-title";
pub const TUTORIAL_SLIDE_DESC_SELECTOR: &str = "tutorial-slide-description";

/// Maximum dialog width in CSS pixels (clamped to the viewport by `Modal::max_width`).
const MODAL_MAX_WIDTH: f32 = 680.0;
/// Horizontal padding around the framed 16:10 GIF viewport and copy block.
const CONTENT_PADDING_X: f32 = 18.0;
/// Native decode target matching the recorded 720×450 (16:10) demo GIFs.
const GIF_DECODE_AREA: (u32, u32) = (720, 450);
/// Size of the floating Play/Pause stage control (`28×28` px) and its SVG glyph (`14×14` px).
const PLAY_BUTTON_SIZE: f32 = 28.0;
const PLAY_GLYPH_SIZE: f32 = 14.0;
const PLAY_GLYPH_PATH: &str = "video/play.svg";
const PAUSE_GLYPH_PATH: &str = "video/pause.svg";

actions!(
    tutorial_modal,
    [
        /// Left arrow: previous tutorial slide.
        PrevSlide,
        /// Right arrow: next tutorial slide.
        NextSlide,
    ]
);

/// Debug selector / element id for step dot `index` (`0..TUTORIAL_SLIDES.len()`).
pub fn dot_id(index: usize) -> SharedString {
    format!("tutorial-dot-{index}").into()
}

/// The tutorial's entries of the shortcut registry as GPUI bindings (`Left` / `Right` in
/// [`KeyContext::Tutorial`]).
pub fn key_bindings() -> Vec<KeyBinding> {
    SHORTCUTS
        .iter()
        .filter(|shortcut| shortcut.context == KeyContext::Tutorial)
        .filter_map(|shortcut| {
            let context = Some(shortcut.context.name());
            Some(match shortcut.command {
                ShortcutCommand::TutorialPrevious => {
                    KeyBinding::new(shortcut.keystroke, PrevSlide, context)
                }
                ShortcutCommand::TutorialNext => {
                    KeyBinding::new(shortcut.keystroke, NextSlide, context)
                }
                _ => return None,
            })
        })
        .collect()
}

/// Binds the tutorial modal's keyboard shortcuts. Part of [`super::init`].
pub fn init(cx: &mut App) {
    cx.bind_keys(key_bindings());
}

/// Converts a reduced BGRA [`Bitmap`] into a single-frame GPUI [`RenderImage`].
fn picture_of(bitmap: Bitmap) -> Option<Picture> {
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Computes the texture bounds for `Window::paint_image` so the `edge_border` repeated-edge
/// padding sits just outside `bounds`, preventing atlas linear-filter bleed.
fn texture_bounds(bounds: Bounds<Pixels>, pixels: (u32, u32), border: u32) -> Bounds<Pixels> {
    let laid = bordered_rect(
        ImageRect {
            left: f64::from(f32::from(bounds.origin.x)),
            top: f64::from(f32::from(bounds.origin.y)),
            width: f64::from(f32::from(bounds.size.width)),
            height: f64::from(f32::from(bounds.size.height)),
        },
        pixels,
        border,
    );
    Bounds {
        origin: point(px(laid.left as f32), px(laid.top as f32)),
        size: size(px(laid.width as f32), px(laid.height as f32)),
    }
}

enum DecodeOutcome {
    Frame {
        source: FrameSource,
        frame: AnimationFrame,
    },
    End,
    Failed,
}

fn step_source(mut source: FrameSource) -> DecodeOutcome {
    match source.decode_next() {
        Step::Frame(frame) => DecodeOutcome::Frame { source, frame },
        Step::End => DecodeOutcome::End,
        Step::Failed => DecodeOutcome::Failed,
    }
}

/// Dedicated animated GIF player for the active tutorial slide.
///
/// Decodes only the active slide lazily on GPUI's background executor (via [`guarded`]),
/// holds its frames in memory for smooth looping, and retires every frame into
/// `cx.drop_image(picture, Some(window))` as soon as the slide changes or the modal closes.
pub struct TutorialPlayer {
    slide_index: Option<usize>,
    generation: u64,
    id: AnimationId,
    schedule: Schedule,
    started: Instant,
    source: Option<FrameSource>,
    busy: bool,
    frames: Vec<Picture>,
    pixels: (u32, u32),
    border: u32,
    cycle_complete: bool,
    playing: bool,
    failed: bool,
    retired: Vec<Picture>,
    timer: Option<Task<()>>,
    timer_at: Option<Duration>,
    drawn: bool,
    changed: bool,
}

impl TutorialPlayer {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            slide_index: None,
            generation: 0,
            id: AnimationId(0),
            schedule: Schedule::new(),
            started: cx.background_executor().now(),
            source: None,
            busy: false,
            frames: Vec::new(),
            pixels: (0, 0),
            border: 0,
            cycle_complete: false,
            playing: false,
            failed: false,
            retired: Vec::new(),
            timer: None,
            timer_at: None,
            drawn: true,
            changed: false,
        }
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor()
            .now()
            .saturating_duration_since(self.started)
    }

    fn clear_active(&mut self) {
        self.timer = None;
        self.timer_at = None;
        self.source = None;
        self.busy = false;
        self.cycle_complete = false;
        self.failed = false;
        self.pixels = (0, 0);
        self.border = 0;
        self.drawn = true;
        self.changed = false;
        self.schedule.remove(self.id);
        self.retired.append(&mut self.frames);
    }

    /// Loads `bytes` for slide `index`. Always decodes frame `0` so the slide has a still
    /// poster immediately; when `auto_play` is `false` (reduced motion), playback pauses on
    /// frame `0` until [`Self::toggle_playback`] is called.
    pub fn load_slide(
        &mut self,
        index: usize,
        bytes: &'static [u8],
        auto_play: bool,
        cx: &mut Context<Self>,
    ) {
        self.clear_active();
        self.generation += 1;
        self.id = AnimationId(self.generation);
        self.slide_index = Some(index);
        self.playing = auto_play;
        self.busy = true;

        let generation = self.generation;
        let task = cx.background_spawn(async move {
            guarded(move || {
                let source = FrameSource::from_reader(
                    Cursor::new(bytes),
                    PictureFormat::Gif,
                    Plays::Forever,
                    GIF_DECODE_AREA,
                    Fit::Contain,
                )?;
                Some(step_source(source))
            })
            .unwrap_or(DecodeOutcome::Failed)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |player, cx| player.stepped(generation, outcome, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// Stops playback and retires all decoded textures for the next window draw.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.slide_index.is_none() && self.frames.is_empty() && !self.busy {
            return;
        }
        self.generation += 1;
        self.clear_active();
        self.slide_index = None;
        self.playing = false;
        cx.notify();
    }

    /// Toggles playback between playing and paused on the current slide.
    pub fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        self.set_playing(!self.playing, cx);
    }

    /// Sets whether the active slide animates (`true`) or rests paused (`false`).
    pub fn set_playing(&mut self, playing: bool, cx: &mut Context<Self>) {
        if self.playing == playing || self.slide_index.is_none() {
            return;
        }
        self.playing = playing;
        let now = self.now(cx);
        if playing {
            if self.schedule.contains(self.id) {
                self.schedule.resume(self.id, now);
            }
            self.pump(cx);
            self.arm(cx);
        } else {
            if self.schedule.contains(self.id) {
                self.schedule.pause(self.id, now);
            }
            self.timer = None;
            self.timer_at = None;
        }
        cx.notify();
    }

    /// Releases retired textures from the window's atlas and re-arms the clock after a draw.
    /// Returns `true` when a timer tick changed the displayed frame since the last draw.
    pub fn drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        for picture in self.retired.drain(..) {
            cx.drop_image(picture, Some(window));
        }
        let changed = std::mem::take(&mut self.changed);
        if !self.drawn {
            self.drawn = true;
            self.pump(cx);
            self.arm(cx);
        }
        changed
    }

    /// Waiting for frame `0` of the active slide to finish decoding.
    pub fn is_opening(&self) -> bool {
        self.slide_index.is_some() && self.frames.is_empty() && !self.failed
    }

    /// Whether playback is currently running (not paused and not failed).
    pub fn is_playing(&self) -> bool {
        self.playing && self.slide_index.is_some() && !self.failed
    }

    /// The frame index currently displayed (`0` before multi-frame playback advances).
    pub fn frame_index(&self) -> usize {
        self.schedule.frame(self.id).unwrap_or(0)
    }

    /// The frame to paint on the current render pass, if frame `0` has arrived.
    pub fn current_frame(&self) -> Option<DrawFrame> {
        let index = self.frame_index();
        let picture = self
            .frames
            .get(index)
            .or_else(|| self.frames.first())?
            .clone();
        Some(DrawFrame {
            picture,
            index: 0,
            pixels: self.pixels,
            border: self.border,
        })
    }

    /// Number of decoded frames currently retained for the active slide (used by tests).
    pub fn cached_frames(&self) -> usize {
        self.frames.len()
    }

    /// Number of retired textures awaiting [`Self::drawn`] (used by tests).
    pub fn retired_pictures(&self) -> usize {
        self.retired.len()
    }

    fn stepped(&mut self, generation: u64, outcome: DecodeOutcome, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        self.busy = false;
        match outcome {
            DecodeOutcome::Frame { source, frame } => {
                let Some(picture) = picture_of(frame.bitmap) else {
                    self.mark_end_or_failed(cx);
                    return;
                };
                let now = self.now(cx);
                let first = self.frames.is_empty();
                if first {
                    self.pixels = frame.pixels;
                    self.border = frame.border;
                    self.schedule.add(self.id, Plays::Forever, now);
                    if !self.playing {
                        self.schedule.pause(self.id, now);
                    }
                }
                self.frames.push(picture);
                self.schedule.push_frame(self.id, frame.delay);
                self.source = Some(source);
                if first {
                    self.drawn = true;
                    cx.notify();
                } else if self.playing {
                    let changes = self.schedule.advance(now);
                    if !changes.is_empty() {
                        self.changed = true;
                        self.drawn = false;
                        cx.notify();
                    }
                }
                self.pump(cx);
                self.arm(cx);
            }
            DecodeOutcome::End | DecodeOutcome::Failed => {
                self.mark_end_or_failed(cx);
            }
        }
    }

    fn mark_end_or_failed(&mut self, cx: &mut Context<Self>) {
        self.source = None;
        if self.frames.is_empty() {
            self.failed = true;
            cx.notify();
            return;
        }
        self.cycle_complete = true;
        let count = self.schedule.end_of_play(self.id);
        if count > 1 {
            self.schedule.hold_cycle(self.id);
        }
        self.arm(cx);
    }

    fn pump(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.playing || self.cycle_complete {
            return;
        }
        let Some(source) = self.source.take() else {
            return;
        };
        self.busy = true;
        let generation = self.generation;
        let task = cx.background_spawn(async move {
            guarded(move || Some(step_source(source))).unwrap_or(DecodeOutcome::Failed)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |player, cx| player.stepped(generation, outcome, cx))
                .ok();
        })
        .detach();
    }

    fn arm(&mut self, cx: &mut Context<Self>) {
        if !self.drawn || !self.playing {
            self.timer = None;
            self.timer_at = None;
            return;
        }
        let now = self.now(cx);
        let Some(at) = self.schedule.next_wake(now) else {
            self.timer = None;
            self.timer_at = None;
            return;
        };
        if self.timer.is_some() && self.timer_at == Some(at) {
            return;
        }
        self.timer_at = Some(at);
        let delay = at.saturating_sub(now);
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |player, cx| player.tick(cx)).ok();
        }));
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.timer_at = None;
        if !self.playing {
            return;
        }
        let now = self.now(cx);
        let changes = self.schedule.advance(now);
        if !changes.is_empty() {
            self.changed = true;
            self.drawn = false;
            cx.notify();
        }
        self.pump(cx);
        self.arm(cx);
    }
}

#[derive(Clone)]
struct SlideSnapshot {
    slide_index: usize,
    is_first: bool,
    is_last: bool,
    modal_title: SharedString,
    step_counter: SharedString,
    title: SharedString,
    description: SharedString,
}

/// First-run onboarding tutorial modal view owned by [`super::shell::ShellView`].
pub struct TutorialView {
    runtime: Entity<Runtime>,
    modal: Entity<ModalState>,
    player: Entity<TutorialPlayer>,
    snapshot: ModalSnapshot<SlideSnapshot>,
    prev_focus: FocusHandle,
    next_focus: FocusHandle,
    play_focus: FocusHandle,
    dot_focus: [FocusHandle; TUTORIAL_SLIDES.len()],
    was_open: bool,
    last_slide: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl TutorialView {
    pub fn new(runtime: Entity<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let player = cx.new(TutorialPlayer::new);
        let modal = cx.new(ModalState::new);
        let prev_focus = cx.focus_handle().tab_stop(true);
        let next_focus = cx.focus_handle().tab_stop(true);
        let play_focus = cx.focus_handle().tab_stop(true);
        let dot_focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        modal.update(cx, |state, _| {
            state.set_initial_focus(Some(next_focus.clone()));
        });
        let subscriptions = vec![
            cx.observe_in(&runtime, window, |view, _, window, cx| {
                view.sync(window, cx);
            }),
            cx.observe(&player, |_, _, cx| cx.notify()),
            cx.subscribe(&modal, |view, _, event: &ModalEvent, cx| match event {
                ModalEvent::Dismiss => view.dismiss(cx),
            }),
        ];
        let mut view = Self {
            runtime,
            modal,
            player,
            snapshot: ModalSnapshot::new(),
            prev_focus,
            next_focus,
            play_focus,
            dot_focus,
            was_open: false,
            last_slide: None,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    pub fn is_open(&self, cx: &App) -> bool {
        self.modal.read(cx).is_open()
    }

    pub fn is_present(&self, cx: &App) -> bool {
        self.modal.read(cx).is_present()
    }

    pub fn player(&self) -> &Entity<TutorialPlayer> {
        &self.player
    }

    pub fn modal(&self) -> &Entity<ModalState> {
        &self.modal
    }

    /// Waiting for the active slide's first GIF frame to decode (read by `control::facts`).
    pub fn is_opening(&self, cx: &App) -> bool {
        self.is_open(cx) && self.player.read(cx).is_opening()
    }

    /// Player state reported to the E2E control surface (`None` while closed).
    pub fn player_facts(&self, cx: &App) -> Option<TutorialPlayerFacts> {
        if !self.is_open(cx) {
            return None;
        }
        let player = self.player.read(cx);
        Some(TutorialPlayerFacts {
            playing: player.is_playing(),
            frame: player.frame_index(),
        })
    }

    /// Keeps focus inside the dialog when a focused button becomes disabled (for example,
    /// stepping backward to slide `0` where `Previous` disables itself) so Left/Right and
    /// Escape continue to work.
    pub fn focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_top = self
            .modal
            .read(cx)
            .layer()
            .is_some_and(|layer| layers::is_top(layer, cx));
        if self.is_open(cx) && is_top {
            let dialog = self.modal.focus_handle(cx);
            window.focus(&dialog, cx);
        }
    }

    fn send(&self, input: TutorialInput, cx: &mut Context<Self>) {
        self.runtime.update(cx, |runtime, cx| {
            runtime.send(RuntimeInput::Tutorial(input), cx);
        });
    }

    fn dismiss(&self, cx: &mut Context<Self>) {
        self.send(TutorialInput::Dismiss, cx);
    }

    fn prev(&self, window: &mut Window, cx: &mut Context<Self>) {
        let slide = self.runtime.read(cx).model().tutorial().slide_index();
        if slide == 1 && self.prev_focus.is_focused(window) {
            window.focus(&self.next_focus, cx);
        }
        self.send(TutorialInput::Prev, cx);
    }

    fn next(&self, _window: &mut Window, cx: &mut Context<Self>) {
        self.send(TutorialInput::Next, cx);
    }

    fn go_to(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index == 0 && self.prev_focus.is_focused(window) {
            window.focus(&self.next_focus, cx);
        }
        self.send(TutorialInput::GoTo(index), cx);
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (open, slide_index, still) = {
            let runtime = self.runtime.read(cx);
            let tutorial = runtime.model().tutorial();
            (
                tutorial.is_open(),
                tutorial.slide_index(),
                runtime.animations().read(cx).is_still(),
            )
        };
        if !open && !self.was_open && !self.modal.read(cx).is_present() {
            return;
        }
        self.modal
            .update(cx, |state, cx| state.set_open(open, window, cx));
        if open {
            let needs_load = !self.was_open || self.last_slide != Some(slide_index);
            if needs_load {
                if let Some(bytes) = tutorial_assets::slide_gif(slide_index) {
                    let auto_play = !motion::effective_reduce_motion(cx) && !still;
                    self.player.update(cx, |player, cx| {
                        player.load_slide(slide_index, bytes, auto_play, cx);
                    });
                }
                self.last_slide = Some(slide_index);
            }
        } else if self.was_open {
            // Freeze on the last displayed frame while the modal fades out; textures
            // are dropped in `render` once `!self.modal.is_present()`.
            self.player
                .update(cx, |player, cx| player.set_playing(false, cx));
            self.last_slide = None;
        }
        self.was_open = open;
        cx.notify();
    }
}

impl Render for TutorialView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.modal.read(cx).is_present() {
            self.player.update(cx, |player, cx| player.stop(cx));
        }
        let frame_changed = self
            .player
            .update(cx, |player, cx| player.drawn(window, cx));
        if frame_changed {
            hooks::media_frame_drawn();
        }
        if !self.modal.read(cx).is_present() {
            return div().into_any_element();
        }

        let theme = theme::active(cx);
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let visuals = dialog_visuals(tokens);

        let (open, current_snapshot, texts) = {
            let runtime = self.runtime.read(cx);
            let i18n = runtime.i18n();
            let tutorial = runtime.model().tutorial();
            let slide = tutorial.current_slide();
            let step_counter: SharedString = i18n
                .t_with(
                    "tutorial.stepCounter",
                    &Params::new()
                        .with("current", tutorial.slide_index() + 1)
                        .with("total", tutorial.slide_count()),
                )
                .into();
            let snap = SlideSnapshot {
                slide_index: tutorial.slide_index(),
                is_first: tutorial.is_first(),
                is_last: tutorial.is_last(),
                modal_title: i18n.t("tutorial.modalTitle").into(),
                step_counter,
                title: i18n.t(slide.title_key).into(),
                description: i18n.t(slide.description_key).into(),
            };
            let dot_labels: Vec<SharedString> = TUTORIAL_SLIDES
                .iter()
                .map(|s| i18n.t(s.title_key).into())
                .collect();
            (
                tutorial.is_open(),
                snap,
                (
                    SharedString::from(i18n.t("common.close")),
                    SharedString::from(i18n.t("tutorial.skip")),
                    SharedString::from(i18n.t("tutorial.previous")),
                    SharedString::from(i18n.t("tutorial.next")),
                    SharedString::from(i18n.t("tutorial.finish")),
                    SharedString::from(i18n.t("tutorial.play")),
                    SharedString::from(i18n.t("tutorial.pause")),
                    dot_labels,
                ),
            )
        };
        let (
            close_label,
            skip_label,
            prev_label,
            next_label,
            finish_label,
            play_label,
            pause_label,
            dot_labels,
        ) = texts;
        let shown = self.snapshot.update(open, || current_snapshot).clone();

        // Compute the 16:10 stage height from the effective dialog width so narrow windows
        // preserve the exact aspect ratio without scrolling.
        let viewport_width = f32::from(window_frame::content_bounds(window, cx).size.width);
        let dialog_width = MODAL_MAX_WIDTH
            .min(viewport_width - 2.0 * ModalSize::overlay_padding(viewport_width))
            .max(0.0);
        let stage_width = (dialog_width - 2.0 * CONTENT_PADDING_X).max(0.0);
        let stage_height = (stage_width * 10.0 / 16.0).round();

        // Header band: palette mini logo + Quick Tour title left; mono step badge + close X right.
        let header = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(visuals.header_padding_x))
            .py(px(visuals.header_padding_y))
            .border_b_1()
            .border_color(color(visuals.header_border))
            .child(logo(theme.palette, 18.0))
            .child(modal::title(theme, shown.modal_title.clone()))
            .child(div().flex_1())
            .child(
                Badge::new(shown.step_counter.clone())
                    .debug_selector(TUTORIAL_STEP_BADGE_SELECTOR)
                    .theme(theme),
            )
            .child(hooks::target(
                Target::Button("common.close"),
                modal::close_button(TUTORIAL_CLOSE_ID, theme, close_label)
                    .on_click(cx.listener(|view, _, _, cx| view.dismiss(cx))),
            ));

        // Framed 16:10 GIF viewport + bottom-right Play/Pause stage control.
        let (frame, is_playing, is_opening) = {
            let player = self.player.read(cx);
            (
                player.current_frame(),
                player.is_playing(),
                player.is_opening(),
            )
        };
        let play_tooltip = if is_playing {
            pause_label.clone()
        } else {
            play_label.clone()
        };
        let play_glyph_path = if is_playing {
            PAUSE_GLYPH_PATH
        } else {
            PLAY_GLYPH_PATH
        };
        let play_focused = focus_visible::ring_shows(&self.play_focus, window, cx);
        let play_bg = color(roles.stage_control_bg);
        let play_hover = color(roles.stage_control_hover);
        let play_border = color(roles.stage_control_border);
        let play_border_hover = color(roles.border_strong);
        let play_ink = color(roles.stage_control_text);
        let play_button = hooks::target(
            Target::Control("tutorial-play"),
            div()
                .id(TUTORIAL_PLAY_ID)
                .debug_selector(|| TUTORIAL_PLAY_ID.to_owned())
                .role(Role::Button)
                .aria_label(play_tooltip.clone())
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(PLAY_BUTTON_SIZE))
                .rounded(px(RADII.sm))
                .border_1()
                .border_color(play_border)
                .bg(play_bg)
                .cursor_pointer()
                .track_focus(&self.play_focus)
                .block_mouse_except_scroll()
                .hover(move |style| style.bg(play_hover).border_color(play_border_hover))
                .when(play_focused, |el| {
                    el.child(focus_ring(
                        FocusRing::base(tokens),
                        RADII.sm,
                        RingBorder::all(1.0),
                    ))
                })
                .tooltip_with_options(
                    TooltipContent::tier1(play_tooltip.to_string()),
                    TooltipOptions::new(TooltipPlacement::Top)
                        .focus_handle(self.play_focus.clone()),
                    cx,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.player.update(cx, |player, cx| {
                        player.toggle_playback(cx);
                    });
                }))
                .child(
                    gpui::svg()
                        .path(play_glyph_path)
                        .size(px(PLAY_GLYPH_SIZE))
                        .flex_none()
                        .text_color(play_ink),
                ),
        );

        let image_corners = Corners::all(px((RADII.md - 1.0).max(0.0)));
        let stage_inner = if let Some(draw_frame) = frame {
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let texture = texture_bounds(bounds, draw_frame.pixels, draw_frame.border);
                    let _ = window.paint_image(
                        bounds,
                        texture,
                        image_corners,
                        draw_frame.picture.clone(),
                        draw_frame.index,
                        false,
                    );
                },
            )
            .size_full()
            .into_any_element()
        } else if is_opening {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new("tutorial-stage-spinner", SpinnerSize::Tile).theme(theme))
                .into_any_element()
        } else {
            div().size_full().into_any_element()
        };

        let stage = div().px(px(CONTENT_PADDING_X)).pt(px(16.0)).child(
            div()
                .debug_selector(|| TUTORIAL_STAGE_SELECTOR.to_owned())
                .relative()
                .w_full()
                .h(px(stage_height))
                .rounded(px(RADII.md))
                .border_1()
                .border_color(color(roles.border_default))
                .bg(color(roles.stage_bg))
                .child(stage_inner)
                .child(
                    div()
                        .absolute()
                        .right(px(10.0))
                        .bottom(px(10.0))
                        .child(play_button),
                ),
        );

        // Concise copy block with fixed minimum height to avoid vertical jump across slides.
        let copy = div()
            .px(px(CONTENT_PADDING_X))
            .pt(px(14.0))
            .pb(px(16.0))
            .child(
                div()
                    .min_h(px(68.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .debug_selector(|| TUTORIAL_SLIDE_TITLE_SELECTOR.to_owned())
                            .font_family(fonts::SANS)
                            .text_size(px(TYPOGRAPHY.card_title.size))
                            .line_height(px(TYPOGRAPHY.card_title.line_height_px()))
                            .font_weight(weight(TYPOGRAPHY.weight_semibold))
                            .text_color(color(roles.text_primary))
                            .child(shown.title.clone()),
                    )
                    .child(
                        div()
                            .debug_selector(|| TUTORIAL_SLIDE_DESC_SELECTOR.to_owned())
                            .font_family(fonts::SANS)
                            .text_size(px(TYPOGRAPHY.body_md.size))
                            .line_height(px(TYPOGRAPHY.body_md.line_height_px()))
                            .text_color(color(roles.text_secondary))
                            .child(shown.description.clone()),
                    ),
            );

        // Footer band: Skip left (hidden on last slide), 12 step dots centered, Prev + Next/Finish right.
        let skip_button = (!shown.is_last).then(|| {
            hooks::target(
                Target::Control("tutorial-skip"),
                Button::new(TUTORIAL_SKIP_ID, skip_label)
                    .debug_selector(TUTORIAL_SKIP_ID)
                    .variant(ButtonVariant::Ghost)
                    .button_size(ButtonSize::Sm)
                    .theme(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.dismiss(cx))),
            )
        });

        let dots = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .children((0..TUTORIAL_SLIDES.len()).map(|index| {
                let active = index == shown.slide_index;
                let handle = self.dot_focus[index].clone();
                let focused = focus_visible::ring_shows(&handle, window, cx);
                let pill_w = if active { 16.0 } else { 6.0 };
                let fill = if active {
                    color(roles.accent)
                } else {
                    color(roles.bg_active)
                };
                let hover_fill = if active {
                    color(roles.accent)
                } else {
                    color(roles.text_muted)
                };
                let target_id = format!("tutorial-dot-{index}");
                let elem_id = dot_id(index);
                let label = dot_labels
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| SharedString::from(format!("{}", index + 1)));
                hooks::target(
                    Target::Control(&target_id),
                    div()
                        .id(elem_id.clone())
                        .debug_selector(move || elem_id.to_string())
                        .role(Role::Button)
                        .aria_label(label)
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(20.0))
                        .px(px(3.0))
                        .rounded(px(RADII.full))
                        .cursor_pointer()
                        .track_focus(&handle)
                        .when(focused, |el| {
                            el.child(focus_ring(
                                FocusRing::base(tokens),
                                RADII.full,
                                RingBorder::NONE,
                            ))
                        })
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.go_to(index, window, cx);
                        }))
                        .child(
                            div()
                                .w(px(pill_w))
                                .h(px(6.0))
                                .rounded(px(RADII.full))
                                .bg(fill)
                                .hover(move |style| style.bg(hover_fill)),
                        ),
                )
            }));

        let prev_button = hooks::target(
            Target::Control("tutorial-prev"),
            Button::new(TUTORIAL_PREV_ID, prev_label)
                .debug_selector(TUTORIAL_PREV_ID)
                .variant(ButtonVariant::Secondary)
                .button_size(ButtonSize::Sm)
                .leading_icon(IconName::ChevronLeft, 14.0)
                .disabled(shown.is_first)
                .track_focus(&self.prev_focus)
                .theme(theme)
                .on_click(cx.listener(|view, _, window, cx| view.prev(window, cx))),
        );

        let primary_button = if shown.is_last {
            hooks::target(
                Target::Control("tutorial-finish"),
                Button::new(TUTORIAL_FINISH_ID, finish_label)
                    .debug_selector(TUTORIAL_FINISH_ID)
                    .variant(ButtonVariant::Primary)
                    .button_size(ButtonSize::Sm)
                    .leading_icon(IconName::Check, 14.0)
                    .track_focus(&self.next_focus)
                    .theme(theme)
                    .on_click(cx.listener(|view, _, _, cx| view.dismiss(cx))),
            )
            .into_any_element()
        } else {
            hooks::target(
                Target::Control("tutorial-next"),
                Button::new(TUTORIAL_NEXT_ID, next_label)
                    .debug_selector(TUTORIAL_NEXT_ID)
                    .variant(ButtonVariant::Primary)
                    .button_size(ButtonSize::Sm)
                    .trailing_icon(IconName::ChevronRight, 14.0)
                    .track_focus(&self.next_focus)
                    .theme(theme)
                    .on_click(cx.listener(|view, _, window, cx| view.next(window, cx))),
            )
            .into_any_element()
        };

        // Equal `flex_1()` side slots keep the step dots horizontally centered and
        // stationary across all 12 slides regardless of Skip/Next/Get started widths.
        let footer = modal::footer_band(theme)
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_start()
                    .children(skip_button),
            )
            .child(dots)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(prev_button)
                    .child(primary_button),
            );

        Modal::new(TUTORIAL_DIALOG_ID, &self.modal)
            .label(shown.modal_title)
            .flush(true)
            .max_width(MODAL_MAX_WIDTH)
            .theme(theme)
            .key_context(KeyContext::Tutorial.name())
            .on_action(cx.listener(|view, _: &PrevSlide, window, cx| view.prev(window, cx)))
            .on_action(cx.listener(|view, _: &NextSlide, window, cx| view.next(window, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(stage)
                    .child(copy)
                    .child(footer),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{TestAppContext, VisualTestContext};
    use media_tagger_client::{
        backend::FakeBackend,
        exec::{Executor, ManualExecutor},
        i18n::Language,
        prefs::{MemoryPrefsStore, MotionPreference},
        probe::dialog,
        runtime::RuntimeConfig,
        theme::ThemeName,
        tutorial::TUTORIAL_SLIDES,
    };
    use media_tagger_core::models::StartAssetQueryResult;

    use crate::{
        control::{facts, hooks},
        profile,
        runtime::RuntimeParts,
        window::{init_application, open_main_window, open_main_window_started},
        ShellStart,
    };

    #[gpui::test]
    fn control_surface_reports_tutorial_snapshot_and_named_targets(cx: &mut TestAppContext) {
        let backend = Arc::new(FakeBackend::new());
        backend
            .on_start_asset_query(|_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 0,
                    offset: 0,
                    items: Vec::new(),
                })
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| Ok(Vec::new()));
        let executor = Arc::new(ManualExecutor::new());
        let parts = RuntimeParts {
            config: RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: MotionPreference::Reduce,
                tutorial_completed: false,
            },
            backend,
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: executor.clone() as Arc<dyn Executor>,
        };
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                open_main_window(profile::E2E, parts, cx)
            })
            .expect("open window");
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, _| window.activate_window());
        loop {
            cx.run_until_parked();
            if executor.run_all() == 0 {
                break;
            }
        }
        cx.background_executor.run_until_parked();
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();

        let snapshot = cx.update(|window, cx| facts::snapshot(window, cx));
        let json = snapshot.to_json();
        let dialogs = json["dialogs"].as_array().expect("dialogs");
        assert!(dialogs.iter().any(|d| d.as_str() == Some(dialog::TUTORIAL)));
        assert_eq!(json["tutorial"]["open"], true);
        assert_eq!(json["tutorial"]["completed"], false);
        assert_eq!(json["tutorial"]["slide"], 0);
        assert_eq!(json["tutorial"]["slides"], TUTORIAL_SLIDES.len());
        assert_eq!(json["tutorial"]["playing"], false);
        assert_eq!(json["tutorial"]["frame"], 0);

        for name in [
            "control:tutorial-prev",
            "control:tutorial-next",
            "control:tutorial-skip",
            "control:tutorial-play",
            "control:tutorial-dot-0",
            "control:tutorial-dot-11",
            "button:common.close",
        ] {
            let located = hooks::located(name).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(
                located.width > 0.0 && located.height > 0.0,
                "{name}: {located:?}"
            );
        }
    }

    #[gpui::test]
    fn still_animations_holds_tutorial_on_frame_zero_and_live_tutorial_counts_in_animations_fact(
        cx: &mut TestAppContext,
    ) {
        let make_parts = || {
            let backend = Arc::new(FakeBackend::new());
            backend
                .on_start_asset_query(|_| {
                    Ok(StartAssetQueryResult::Ready {
                        session_id: 1,
                        revision: 1,
                        total: 0,
                        offset: 0,
                        items: Vec::new(),
                    })
                })
                .on_scan_startup_roots(|| Ok(None))
                .on_list_scan_roots(|| Ok(Vec::new()));
            let executor = Arc::new(ManualExecutor::new());
            (
                RuntimeParts {
                    config: RuntimeConfig {
                        theme: ThemeName::Dark,
                        palette: Default::default(),
                        language: Language::En,
                        motion: MotionPreference::Full,
                        tutorial_completed: false,
                    },
                    backend,
                    prefs: Arc::new(MemoryPrefsStore::default()),
                    executor: executor.clone() as Arc<dyn Executor>,
                },
                executor,
            )
        };

        // 1. Scenario start (`still_animations = true`) holds the tutorial GIF on frame 0
        //    even under `MotionPreference::Full`, and reports `animations == 0`.
        let (parts, executor) = make_parts();
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                open_main_window_started(
                    profile::E2E,
                    parts,
                    ShellStart {
                        still_animations: true,
                        ..ShellStart::default()
                    },
                    cx,
                )
            })
            .expect("open still window");
        let mut still_cx = VisualTestContext::from_window(window.into(), cx);
        still_cx.update(|window, _| window.activate_window());
        loop {
            still_cx.run_until_parked();
            if executor.run_all() == 0 {
                break;
            }
        }
        still_cx.background_executor.run_until_parked();
        still_cx.run_until_parked();
        still_cx.update(|window, cx| window.simulate_next_frame(cx));
        still_cx.run_until_parked();

        let still_snap = still_cx
            .update(|window, cx| facts::snapshot(window, cx))
            .to_json();
        assert_eq!(still_snap["tutorial"]["open"], true);
        assert_eq!(still_snap["tutorial"]["playing"], false);
        assert_eq!(still_snap["tutorial"]["frame"], 0);
        assert_eq!(still_snap["animations"], 0);
        let cached = window
            .read_with(&still_cx, |shell, cx| {
                shell.tutorial().read(cx).player().read(cx).cached_frames()
            })
            .unwrap();
        assert_eq!(
            cached, 1,
            "still_animations decodes only frame 0 as a poster"
        );

        // 2. Live start (`still_animations = false`) plays under `MotionPreference::Full`
        //    and counts in `snapshot.animations` so `gpui:control` SettleTracker settles.
        let (parts, executor) = make_parts();
        let window = cx
            .update(|cx| open_main_window(profile::E2E, parts, cx))
            .expect("open live window");
        let mut live_cx = VisualTestContext::from_window(window.into(), cx);
        live_cx.update(|window, _| window.activate_window());
        loop {
            live_cx.run_until_parked();
            if executor.run_all() == 0 {
                break;
            }
        }
        live_cx.background_executor.run_until_parked();
        live_cx.run_until_parked();
        live_cx.update(|window, cx| window.simulate_next_frame(cx));
        live_cx.run_until_parked();

        let live_snap = live_cx
            .update(|window, cx| facts::snapshot(window, cx))
            .to_json();
        assert_eq!(live_snap["tutorial"]["open"], true);
        assert_eq!(live_snap["tutorial"]["playing"], true);
        assert_eq!(live_snap["animations"], 1);
    }
}
