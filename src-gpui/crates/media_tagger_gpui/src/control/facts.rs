//! What the E2E control surface reads of the window: the facts of a snapshot and the
//! work that is pending (ADR 0053). Everything here reads; nothing sends an input,
//! pumps an inbox or moves the focus.

use std::time::Instant;

use gpui::{App, Entity, Window};
use media_tagger_client::{
    exec::Activity,
    lightbox::media::LoadState,
    probe::{
        scroller, Busy, GalleryFacts, Look, ModelFacts, RendererFacts, ScrollbarFacts,
        SettingsFacts, Snapshot, TimelineFacts, VideoFacts, WindowFacts, TIMER_HORIZON,
    },
};

use super::state;
use crate::{
    ui::{
        layers,
        scrollbar::{OverlayScrollbar, ScrollSource},
    },
    views::shell::ShellView,
};

/// The shell of the window, unless the window shows the kit board.
pub fn shell(window: &Window) -> Option<Entity<ShellView>> {
    window.root::<ShellView>().flatten()
}

/// The frames drawn and the work that is pending now.
pub fn look(window: &Window, activity: &Activity, cx: &App) -> Look {
    let now = Instant::now();
    let mut busy = Vec::new();
    if activity.tasks() > 0 {
        busy.push(Busy::Backend);
    }
    if activity.timer_due_within(now, TIMER_HORIZON) {
        busy.push(Busy::Timers);
    }
    if let Some(shell) = shell(window) {
        let shell = shell.read(cx);
        let runtime = shell.runtime().read(cx);
        let thumbnails = runtime.thumbnails().read(cx);
        if runtime.has_waiting() || thumbnails.has_waiting() {
            busy.push(Busy::Replies);
        }
        if thumbnails.pending() > 0 {
            busy.push(Busy::Thumbnails);
        }
        let lightbox = shell.lightbox().read(cx);
        if lightbox.originals().read(cx).is_loading() {
            busy.push(Busy::Original);
        }
        if runtime
            .animations()
            .read(cx)
            .is_opening(crate::animations::Owner::Lightbox)
        {
            busy.push(Busy::Animation);
        }
        let video = lightbox.video().read(cx);
        if video.has_waiting() {
            busy.push(Busy::Replies);
        }
        if video.model().busy() {
            busy.push(Busy::Video);
        }
    }
    busy.extend(state::pending(now));
    Look {
        draws: state::draws(),
        media_draws: state::media_draws(),
        busy,
    }
}

fn load_state(state: LoadState) -> &'static str {
    match state {
        LoadState::Loading => "loading",
        LoadState::Ready => "ready",
        LoadState::Failed => "failed",
    }
}

fn scrollbar(
    name: &'static str,
    source: &impl ScrollSource,
    bar: &OverlayScrollbar,
) -> ScrollbarFacts {
    ScrollbarFacts {
        name,
        visible: bar.is_visible(),
        offset: source.offset(),
        max_offset: source.max_offset(),
    }
}

/// The facts of the window as its last frame drew it.
pub fn snapshot(window: &Window, cx: &App) -> Snapshot {
    let viewport = window.viewport_size();
    let mut facts = WindowFacts {
        width: f32::from(viewport.width).round() as u32,
        height: f32::from(viewport.height).round() as u32,
        active: window.is_window_active(),
        focus: window
            .context_stack()
            .iter()
            .map(|context| format!("{context:?}"))
            .collect(),
        layers: layers::layer_ids(cx).len(),
        modal: layers::has_modal(cx),
        tooltip: state::tooltip(),
        frames: state::draws(),
        renderer: window.gpu_specs().map(|specs| RendererFacts {
            device: specs.device_name,
            driver: specs.driver_name,
            software: specs.is_software_emulated,
        }),
        ..WindowFacts::default()
    };
    let Some(shell) = shell(window) else {
        return Snapshot {
            model: None,
            window: facts,
        };
    };
    let shell = shell.read(cx);
    let runtime = shell.runtime().read(cx);
    let animations = runtime.animations().read(cx);
    facts.animations = animations.playing();
    if let Some(gallery) = shell.gallery() {
        let gallery = gallery.read(cx);
        let grid = gallery.grid();
        let thumbnails = runtime.thumbnails().read(cx);
        let timeline = gallery.timeline();
        let rail_focused = gallery.timeline_focus().is_focused(window);
        facts.gallery = Some(GalleryFacts {
            scroll_top: grid.scroll_top(),
            max_scroll: grid.max_offset() - grid.min_offset(),
            tiles: thumbnails.tiles_in_range(),
            thumbnails_pending: thumbnails.pending(),
            pictures: thumbnails.cached_pictures(),
            picture_bytes: thumbnails.cached_bytes(),
            // The rail as `views::gallery::position` draws it.
            timeline: timeline.visible().then(|| {
                let i18n = runtime.i18n();
                let no_date = i18n.t("gallery.timelineNoDate");
                TimelineFacts {
                    months: timeline.value_max(),
                    label: timeline
                        .label(rail_focused)
                        .map(|label| timeline.month_text(label.month, i18n.language(), &no_date)),
                    focused: rail_focused,
                }
            }),
        });
    }
    if let Some(settings) = shell.settings() {
        let settings = settings.read(cx);
        let handle = settings.scroll_handle();
        facts.settings = Some(SettingsFacts {
            section: settings.active_section().id(),
            scroll_top: ScrollSource::offset(handle),
        });
        facts.scrollbars.push(scrollbar(
            scroller::SETTINGS_PAGE,
            handle,
            settings.scrollbar(),
        ));
    }
    let lightbox = shell.lightbox().read(cx);
    if lightbox.is_open() {
        facts.lightbox_media = Some(load_state(lightbox.originals().read(cx).state()));
        facts.lightbox_frame = animations.frame_index(crate::animations::Owner::Lightbox);
        let video = lightbox.video().read(cx).model();
        if lightbox
            .shown()
            .is_some_and(|shown| shown.kind().is_video())
        {
            let snapshot = video.snapshot();
            facts.video = Some(VideoFacts {
                state: video.state_name(),
                session: video.session(),
                time: snapshot.map_or(0.0, |snapshot| snapshot.current_time),
                duration: snapshot.map_or(0.0, |snapshot| snapshot.duration),
                muted: snapshot.is_some_and(|snapshot| snapshot.muted),
                volume: snapshot.map_or(1.0, |snapshot| snapshot.volume),
                rate: snapshot.map_or(1.0, |snapshot| snapshot.rate),
                fullscreen: lightbox
                    .session()
                    .is_some_and(|session| session.video_fullscreen()),
                first_frame: video.first_frame_shown(),
            });
        }
        let panel = lightbox.sidebar_scroll();
        facts.scrollbars.push(scrollbar(
            scroller::LIGHTBOX_PANEL,
            &panel.handle,
            &panel.bar,
        ));
    }
    Snapshot {
        model: Some(ModelFacts::of(runtime.model())),
        window: facts,
    }
}
