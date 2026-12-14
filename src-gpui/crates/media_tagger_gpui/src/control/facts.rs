//! What the E2E control surface reads of the window: the facts of a snapshot and the
//! work that is pending (ADR 0053). Everything here reads; nothing sends an input,
//! pumps an inbox or moves the focus.

use std::time::Instant;

use gpui::{App, Entity, Window};
use media_tagger_client::{
    bulk::{Dock, DockTab},
    exec::Activity,
    lightbox::media::LoadState,
    lightbox::{DeleteNotice, TagNotice},
    probe::{
        dialog, notice_source, scroller, Busy, ConfirmFacts, DockFacts, GalleryFacts, Look,
        ModelFacts, Notice, PanelFacts, RectangleFacts, RendererFacts, ScrollbarFacts,
        SettingsFacts, Snapshot, TimelineFacts, VideoFacts, WindowFacts, ZoomFacts, TIMER_HORIZON,
    },
};

use super::{dialogs, state};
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
        if runtime.model().tag_icons().is_fetching()
            || runtime.tag_icon_images().read(cx).pending() > 0
        {
            busy.push(Busy::TagIcons);
        }
        let lightbox = shell.lightbox().read(cx);
        if lightbox.originals().read(cx).is_loading() {
            busy.push(Busy::Original);
        }
        if runtime
            .animations()
            .read(cx)
            .is_opening(crate::animations::Owner::Lightbox)
            || shell.tutorial().read(cx).is_opening(cx)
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
        dialog_answers: state::dialog_answers(),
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
    facts.tutorial = shell.tutorial().read(cx).player_facts(cx);
    facts.animations =
        animations.playing() + usize::from(facts.tutorial.is_some_and(|player| player.playing));
    facts.animation_memory = (animations.budget(), animations.decoder_budget());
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
        facts.rectangle = gallery.gesture().preview().map(|preview| RectangleFacts {
            left: preview.rectangle.left,
            top: preview.rectangle.top,
            width: preview.rectangle.width,
            height: preview.rectangle.height,
        });
        if let Some(dock) = gallery.dock() {
            let dock = dock.read(cx).dock();
            let view = runtime.model().bulk();
            let larger = dock.order_modal_open(&view);
            if larger {
                facts.dialogs.push(dialog::ORDER_MODAL);
            }
            if dock.tag_invalid() {
                facts.notices.push(Notice::new(
                    notice_source::DOCK,
                    "error",
                    "search.errors.tagInvalidCharacters",
                ));
            }
            let summaries = view.bulk.summaries();
            let order = if larger {
                dock.modal_order()
            } else {
                dock.inline_order()
            };
            facts.dock = Some(DockFacts {
                tab: match dock.tab() {
                    DockTab::Tags => "tags",
                    DockTab::Group => "group",
                },
                tag_draft: dock.tag_draft().to_owned(),
                tag_category: dock.tag_category(),
                group_key: Dock::normalized_group_key(&view).to_owned(),
                board: order
                    .iter()
                    .map(|id| {
                        summaries
                            .record(*id)
                            .map(|asset| asset.file_name.clone())
                            .unwrap_or_default()
                    })
                    .collect(),
            });
        }
    }
    if let Some(settings) = shell.settings() {
        let settings = settings.read(cx);
        let handle = settings.scroll_handle();
        facts.settings = Some(SettingsFacts {
            section: settings.page(cx).id(),
            scroll_top: ScrollSource::offset(handle),
        });
        facts.scrollbars.push(scrollbar(
            scroller::SETTINGS_PAGE,
            handle,
            settings.scrollbar(),
        ));
    }
    let lightbox = shell.lightbox().read(cx);
    // The notice of an accepted deletion outlives the lightbox it closed.
    if let Some(notice) = lightbox.notice(cx) {
        let (name, level, key) = match notice {
            DeleteNotice::SourceMissing => (
                dialog::MISSING_SOURCE,
                "info",
                "lightbox.deleteConfirm.sourceMissing",
            ),
            DeleteNotice::CleanupPending { .. } => (
                dialog::RECOVERY,
                "warning",
                "lightbox.deleteConfirm.cleanupPending",
            ),
        };
        facts.dialogs.push(name);
        facts
            .notices
            .push(Notice::new(notice_source::LIGHTBOX, level, key));
    }
    if let Some(session) = lightbox.session().filter(|_| lightbox.is_open()) {
        let confirm = session.confirm();
        let word = runtime.i18n().t("lightbox.deleteConfirm.confirmWord");
        facts.lightbox_panel = Some(PanelFacts {
            open: session.sidebar_visible(),
            drawer: session.sidebar().narrow(),
        });
        let controls = session.controls();
        facts.lightbox_zoom = controls.is_image().then(|| ZoomFacts {
            factor: controls.zoom(),
            pan_x: controls.pan().x,
            pan_y: controls.pan().y,
        });
        facts.lightbox_confirm = Some(ConfirmFacts {
            open: confirm.is_open(),
            typed_ok: confirm.can_confirm(&word),
        });
        if confirm.is_open() {
            facts.dialogs.push(dialog::DELETE_ASSET);
        }
        // The notice under one of the tag fields (plan "tags v2": a category's field
        // refuses a tag of another field).
        if let Some((_, notice)) = session.tag_notice() {
            let key = match notice {
                TagNotice::Invalid => "search.errors.tagInvalidCharacters",
                TagNotice::Elsewhere {
                    category: Some(_), ..
                } => "lightbox.tagInOtherCategory",
                TagNotice::Elsewhere { category: None, .. } => "lightbox.tagWithoutCategory",
            };
            facts
                .notices
                .push(Notice::new(notice_source::LIGHTBOX, "error", key));
        }
        if confirm.error().is_some() {
            facts.notices.push(Notice::new(
                notice_source::LIGHTBOX,
                "error",
                "lightbox.deleteConfirm.failedMetadataPreserved",
            ));
        }
        if lightbox.video().read(cx).model().control_error().is_some() {
            facts.notices.push(Notice::new(
                notice_source::VIDEO,
                "error",
                "lightbox.videoControls.controlError",
            ));
        }
    }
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
                speed_menu: lightbox.video_rate_menu_open(),
            });
        }
        let panel = lightbox.sidebar_scroll();
        facts.scrollbars.push(scrollbar(
            scroller::LIGHTBOX_PANEL,
            &panel.handle,
            &panel.bar,
        ));
    }
    let mut model = ModelFacts::of(runtime.model());
    model.roots_base = dialogs::root().map(|root| root.to_string_lossy().into_owned());
    Snapshot {
        model: Some(model),
        window: facts,
    }
}
