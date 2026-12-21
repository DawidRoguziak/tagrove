//! The lightbox in the main window (epic E16) on GPUI's test platform with the scripted
//! backend and the deterministic executor: a tile opens it, the picture is decoded
//! from a file of a temporary directory, the viewer's keys zoom and navigate, Escape
//! closes the innermost thing, the delete confirmation sends one deletion, and a
//! narrow window has a drawer. The picture files are synthetic and live in a
//! temporary directory; deletions are answered by the fake and touch no file.

use crate::support::{
    lightbox_helpers::click_selector, lightbox_helpers::lightbox_view, selected_id, JPEG, TOTAL,
};
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use gpui::{
    point, px, size, CursorStyle, Entity, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    TestAppContext, TouchEvent, TouchId, TouchPhase, VisualTestContext, WindowHandle,
};
use media_tagger_client::{
    backend::{fake::Call, FakeBackend, ThumbnailImage, ThumbnailReply},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    lightbox::{DeleteNotice, FocusTarget, LoadState, WINDOW_ANSWER_POLL, WINDOW_ANSWER_TIMEOUT},
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    scenario::{ScenarioLightbox, LIGHTBOX_DELETE_CONFIRM, LIGHTBOX_IMAGE_ZOOMED},
    theme::{ThemeName, TYPOGRAPHY},
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQueryPositionResult, AssetQuerySectionsResult,
    AssetSummary, DeleteAssetSummary, DeleteSourceStatus, ScanRoot, StartAssetQueryResult,
    TagListPage,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui,
    views::{
        gallery,
        lightbox::{self, LightboxView},
        shell::ShellView,
    },
    window::{init_application, open_main_window, open_main_window_started, ShellStart},
};
use tempfile::TempDir;

fn asset(index: usize) -> AssetSummary {
    let id = index as i64 + 1;
    AssetSummary {
        id,
        file_name: format!("asset-{id}.jpg"),
        preview_path: None,
        kind: "image".to_owned(),
        modified_at: 0,
        width: Some(8),
        height: Some(8),
        duration_ms: None,
        thumb_version: format!("{id:016x}"),
        is_favorite: false,
        media_group_key: None,
        media_group_order: None,
    }
}

struct Fixture {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    /// Holds the synthetic picture files.
    _media: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let media = tempfile::tempdir().expect("a temporary media directory");
        for index in 0..TOTAL {
            std::fs::write(media.path().join(asset(index).file_name), JPEG)
                .expect("write a synthetic picture");
        }
        let root = media.path().to_path_buf();
        let rows = || (0..TOTAL).map(asset).collect::<Vec<_>>();
        let backend = Arc::new(FakeBackend::new());
        backend
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: TOTAL,
                    offset: 0,
                    items: rows(),
                })
            })
            .on_get_asset_query_page(move |_, offset, _| {
                Ok(AssetQueryPageResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: TOTAL,
                    offset,
                    items: rows().split_off(offset.min(TOTAL)),
                })
            })
            .on_get_asset_query_sections(|_| {
                Ok(AssetQuerySectionsResult::Ready {
                    session_id: 1,
                    total: TOTAL,
                    sections: Vec::new(),
                })
            })
            .on_get_asset_query_position(|_, asset_id| {
                Ok(usize::try_from(asset_id - 1)
                    .ok()
                    .filter(|index| *index < TOTAL)
                    .map_or(AssetQueryPositionResult::Missing, |index| {
                        AssetQueryPositionResult::Resolved { index }
                    }))
            })
            .on_get_asset_details(move |asset_id| {
                let summary =
                    asset(usize::try_from(asset_id - 1).expect("an asset of the library"));
                let path = root.join(&summary.file_name);
                Ok(Some(AssetDetails {
                    summary,
                    path: path.to_string_lossy().into_owned(),
                    size_bytes: JPEG.len() as i64,
                    thumb_path: None,
                    tags: vec!["cat".to_owned()],
                }))
            })
            .on_list_tags(|_, _, _| Ok(TagListPage::of_names(["cat"], 1)))
            .on_delete_asset(|_| {
                Ok(DeleteAssetSummary {
                    removed_assets: 1,
                    removed_thumbnails: 0,
                    source_status: DeleteSourceStatus::Deleted,
                    revision: 2,
                    recovery_path: None,
                })
            })
            .on_request_thumbnail(|request, responder| {
                responder.respond(ThumbnailReply::Ready(ThumbnailImage {
                    bytes: JPEG.to_vec(),
                    version: request.version,
                }));
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| {
                Ok(vec![ScanRoot {
                    path: "/media".into(),
                    auto_scan_on_startup: false,
                }])
            });
        Self {
            backend,
            executor: Arc::new(ManualExecutor::new()),
            _media: media,
        }
    }

    fn parts(&self) -> RuntimeParts {
        RuntimeParts {
            config: RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            },
            backend: self.backend.clone(),
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: self.executor.clone() as Arc<dyn Executor>,
        }
    }

    fn deletions(&self) -> Vec<i64> {
        self.backend
            .take_calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::DeleteAsset { asset_id } => Some(asset_id),
                _ => None,
            })
            .collect()
    }
}

fn open(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, fixture.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    settle(fixture, &mut cx);
    (window, cx)
}

/// Runs the backend calls and the background decodes, lets the answers reach the UI
/// thread and draws the next frame, in which the focus the lightbox asked for moves.
fn settle(fixture: &Fixture, cx: &mut VisualTestContext) {
    for _ in 0..2 {
        loop {
            cx.run_until_parked();
            if fixture.executor.run_all() == 0 {
                break;
            }
        }
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

/// Lets a fade or a slide end.
fn rest(fixture: &Fixture, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(300));
    settle(fixture, cx);
}

fn open_tile(fixture: &Fixture, index: usize, cx: &mut VisualTestContext) {
    let tile = cx
        .debug_bounds(Box::leak(gallery::tile_selector(index).into_boxed_str()))
        .expect("the tile is drawn");
    cx.simulate_click(tile.center(), Modifiers::none());
    settle(fixture, cx);
}

#[gpui::test]
fn a_tile_opens_the_lightbox_with_its_decoded_picture_and_the_keys_zoom_and_navigate(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    assert!(cx.debug_bounds(lightbox::DIALOG_SELECTOR).is_none());

    open_tile(&fixture, 1, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    let dialog = cx
        .debug_bounds(lightbox::DIALOG_SELECTOR)
        .expect("the dialog is drawn");
    let sidebar = cx
        .debug_bounds(lightbox::SIDEBAR_SELECTOR)
        .expect("the side panel is open in a wide window");
    assert_eq!(
        sidebar.right(),
        dialog.right() - px(1.0),
        "inside the border"
    );
    assert_eq!(sidebar.size.width, px(328.0));

    // The picture was read from its file and decoded in the background.
    let (state, size) = view.read_with(&cx, |view, cx| {
        let originals = view.originals().read(cx);
        (originals.state(), originals.size())
    });
    assert_eq!((state, size), (LoadState::Ready, Some((8, 8))));
    let stage = cx
        .debug_bounds(lightbox::STAGE_SELECTOR)
        .expect("the stage is drawn");
    let image = cx
        .debug_bounds(lightbox::IMAGE_SELECTOR)
        .expect("the picture is drawn");
    // A square picture is fitted to the stage's height and centred.
    assert_eq!(image.size.height, stage.size.height);
    assert_eq!(image.size.width, stage.size.height);
    assert_eq!(image.center().x, stage.center().x);

    // The viewer's keys.
    cx.simulate_keystrokes("+");
    cx.simulate_keystrokes("=");
    let zoom = view.read_with(&cx, |view, _| view.session().map(|s| s.controls().zoom()));
    assert_eq!(zoom, Some(1.5625));
    let zoomed = cx.debug_bounds(lightbox::IMAGE_SELECTOR).expect("zoomed");
    assert!(zoomed.size.width > image.size.width);
    cx.simulate_keystrokes("-");
    cx.simulate_keystrokes("0");
    let zoom = view.read_with(&cx, |view, _| view.session().map(|s| s.controls().zoom()));
    assert_eq!(zoom, Some(1.0));

    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(3));
    cx.simulate_keystrokes("left");
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(1));

    // A click on the picture zooms in at the pointer; the wheel zooms out again.
    let image = cx
        .debug_bounds(lightbox::IMAGE_SELECTOR)
        .expect("the picture");
    cx.simulate_click(image.center(), Modifiers::none());
    let zoom = view.read_with(&cx, |view, _| view.session().map(|s| s.controls().zoom()));
    assert_eq!(zoom, Some(1.25));

    // F makes the window fullscreen and the dialog fills it; Escape leaves
    // fullscreen first and closes the lightbox second.
    cx.simulate_keystrokes("f");
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_fullscreen()));
    let viewport = cx.update(|window, _| window.viewport_size());
    let dialog = cx.debug_bounds(lightbox::DIALOG_SELECTOR).expect("dialog");
    assert_eq!(dialog.size, viewport);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!cx.update(|window, _| window.is_fullscreen()));
    assert_eq!(selected_id(&window, &cx), Some(1));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
    assert!(!view.read_with(&cx, |view, _| view.is_open()));
    // It fades out showing what it showed, then it is gone.
    assert!(view.read_with(&cx, |view, _| view.shown().is_some()));
    rest(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| view.shown().is_none()));
    assert!(cx.debug_bounds(lightbox::DIALOG_SELECTOR).is_none());
}

#[gpui::test]
fn the_delete_confirmation_takes_the_typed_word_and_sends_one_deletion(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none());

    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    // The confirmation's field has the focus.
    let focused = view.read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::ConfirmInput, cx)
    });
    assert!(cx.update(|window, _| focused.is_focused(window)));

    // Escape closes the confirmation and keeps the lightbox.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none());
    assert_eq!(selected_id(&window, &cx), Some(1));

    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    // Confirm is disabled until the word is typed, in any case.
    click_selector(lightbox::CONFIRM_SUBMIT_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(fixture.deletions().is_empty());
    cx.simulate_input("yes");
    settle(&fixture, &mut cx);
    assert_eq!(
        view.read_with(&cx, |view, _| view
            .session()
            .map(|session| session.confirm().text().to_owned())),
        Some("yes".to_owned())
    );
    click_selector(lightbox::CONFIRM_SUBMIT_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(fixture.deletions(), [1]);
    assert_eq!(selected_id(&window, &cx), None, "the deleted asset closes");
    // A plain deletion has nothing more to tell.
    assert!(view.read_with(&cx, |view, cx| view.notice(cx).is_none()));
    assert!(cx.debug_bounds(lightbox::NOTICE_TEXT_SELECTOR).is_none());
}

/// Opens the lightbox on the first tile and has its deletion confirmed, answered by
/// the backend with `status`. Returns what had the focus when the lightbox opened.
fn delete_first(
    fixture: &Fixture,
    status: fn() -> DeleteSourceStatus,
    recovery_path: Option<&'static str>,
    cx: &mut VisualTestContext,
) -> Option<gpui::FocusHandle> {
    fixture.backend.on_delete_asset(move |_| {
        Ok(DeleteAssetSummary {
            removed_assets: 1,
            removed_thumbnails: 0,
            source_status: status(),
            revision: 2,
            recovery_path: recovery_path.map(str::to_owned),
        })
    });
    let tile = cx
        .debug_bounds(Box::leak(gallery::tile_selector(0).into_boxed_str()))
        .expect("the tile is drawn");
    cx.simulate_click(tile.center(), Modifiers::none());
    // The lightbox takes the focus with the next frame.
    let opener = cx.update(|window, cx| window.focused(cx));
    settle(fixture, cx);
    click_selector(lightbox::DELETE_ID, cx);
    settle(fixture, cx);
    cx.simulate_input("yes");
    settle(fixture, cx);
    click_selector(lightbox::CONFIRM_SUBMIT_ID, cx);
    settle(fixture, cx);
    opener
}

/// `deleteMedia` of `LightboxModal.tsx` shows `window.alert` with
/// `lightbox.deleteConfirm.sourceMissing` when the deleted file was gone already:
/// in the Tauri window a message dialog with the window's title, the text and OK,
/// above the application, while the lightbox closes. Here it is a dialog of the
/// layer stack above the closing lightbox: the product's name, the text and OK, OK with
/// the focus, Escape closes it, a press beside it does not, and the focus then goes
/// where the closed lightbox would have put it.
#[gpui::test]
fn a_deletion_of_a_missing_source_is_told_in_a_dialog_that_escape_closes(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    assert!(cx.debug_bounds(lightbox::NOTICE_TEXT_SELECTOR).is_none());

    let opener = delete_first(&fixture, || DeleteSourceStatus::Missing, None, &mut cx);
    assert_eq!(fixture.deletions(), [1]);
    assert_eq!(selected_id(&window, &cx), None, "the lightbox closes");
    assert!(!cx.did_prompt_for_paths(), "no dialog of the platform");

    let (notice, text) = view.read_with(&cx, |view, cx| {
        let notice = view.notice(cx).cloned();
        let i18n = window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).i18n())
            .expect("the window is open");
        let text = notice.as_ref().map(|notice| notice.text(&i18n));
        (notice, text)
    });
    assert_eq!(notice, Some(DeleteNotice::SourceMissing));
    assert_eq!(
        text.as_deref(),
        Some("The source file was already missing. Its stale library entry was removed.")
    );
    let dialog_text = cx
        .debug_bounds(lightbox::NOTICE_TEXT_SELECTOR)
        .expect("the notice is drawn");
    let title = cx
        .debug_bounds(lightbox::NOTICE_TITLE_SELECTOR)
        .expect("its title is drawn");
    let ok = cx
        .debug_bounds(lightbox::NOTICE_OK_ID)
        .expect("its button is drawn");
    assert!(title.bottom() <= dialog_text.top());
    assert!(ok.top() >= dialog_text.bottom());
    // The button has the focus, and the notice is the top layer.
    let ok_focus = view.read_with(&cx, |view, _| view.notice_ok_focus().clone());
    assert!(cx.update(|window, _| ok_focus.is_focused(window)));
    assert!(view.read_with(&cx, |view, cx| {
        let layer = view.notice_modal().read(cx).layer();
        layer.is_some_and(|layer| ui::layers::is_top(layer, cx))
    }));

    // A press beside the dialog leaves it open; Escape closes it.
    cx.simulate_click(point(px(4.0), px(4.0)), Modifiers::none());
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| view.notice(cx).is_some()));
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| view.notice(cx).is_none()));
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::NOTICE_TEXT_SELECTOR).is_none());
    assert!(cx.debug_bounds(lightbox::DIALOG_SELECTOR).is_none());
    // The focus is back where it was when the lightbox opened.
    let opener = opener.expect("the tile had the focus");
    assert!(cx.update(|window, _| opener.is_focused(window)));
}

/// The other alert of `deleteMedia`: `lightbox.deleteConfirm.cleanupPending` with
/// the recovery path. Enter on the focused button closes it.
#[gpui::test]
fn a_deletion_with_a_pending_cleanup_names_the_recovery_file_and_enter_closes_it(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);

    let recovery = "/media/.mediatagger-delete-1.pending";
    delete_first(
        &fixture,
        || DeleteSourceStatus::CleanupPending,
        Some(recovery),
        &mut cx,
    );
    let text = view.read_with(&cx, |view, cx| {
        let i18n = window
            .read_with(cx, |shell, cx| shell.runtime().read(cx).i18n())
            .expect("the window is open");
        view.notice(cx).map(|notice| notice.text(&i18n))
    });
    assert_eq!(
        text,
        Some(format!(
            "The library entry was removed, but final file cleanup failed. Recovery file: {recovery}"
        ))
    );
    assert!(cx.debug_bounds(lightbox::NOTICE_TEXT_SELECTOR).is_some());

    // GPUI's keyboard click fires on the key's release.
    cx.simulate_keystrokes("enter");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").expect("a key"),
    });
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| view.notice(cx).is_none()));
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::NOTICE_TEXT_SELECTOR).is_none());
}

/// `createLightboxActivity` keeps the controls shown once a pointer press came from
/// a touch. GPUI makes a press and a release of a tap; the window knows that its
/// last input was a touch. A press of the mouse lets the controls fade as before.
#[gpui::test]
fn a_touch_keeps_the_controls_shown_and_a_mouse_press_lets_them_fade(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    let shown = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let now = view.now(cx);
            view.session()
                .is_some_and(|session| session.controls_visible(now))
        })
    };

    open_tile(&fixture, 0, &mut cx);
    let stage = cx
        .debug_bounds(lightbox::STAGE_SELECTOR)
        .expect("the stage is drawn");
    let corner = stage.origin + point(px(6.0), px(6.0));
    cx.simulate_click(corner, Modifiers::none());
    assert!(shown(&cx));
    cx.executor().advance_clock(Duration::from_millis(3100));
    settle(&fixture, &mut cx);
    assert!(!shown(&cx), "three seconds after a press of the mouse");

    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        cx.simulate_event(TouchEvent {
            id: TouchId(1),
            phase,
            position: corner,
            ..TouchEvent::default()
        });
    }
    settle(&fixture, &mut cx);
    assert!(shown(&cx), "the tap shows them");
    cx.executor().advance_clock(Duration::from_secs(60));
    settle(&fixture, &mut cx);
    assert!(shown(&cx), "and they stay");

    // The next opening starts over, as the Solid effect reads the device anew.
    cx.simulate_keystrokes("escape");
    rest(&fixture, &mut cx);
    open_tile(&fixture, 1, &mut cx);
    cx.simulate_mouse_move(corner + point(px(3.0), px(0.0)), None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(3100));
    settle(&fixture, &mut cx);
    assert!(!shown(&cx));
}

/// Nothing tells the view that the window turned fullscreen: on X11 GPUI reads the
/// new state when the window manager changes the property and calls nobody. A
/// request the lightbox left behind is still taken back when the window grants it,
/// also with the lightbox closed and nothing else going on, because the view looks
/// at the window while it owes an answer. And a request that is never granted is
/// forgotten: the user's own fullscreen afterwards stays.
///
/// GPUI's test window turns fullscreen within the call, so the view is given a
/// window manager that only counts what it is asked; the test grants a request by
/// toggling the window itself, with no event for the view.
#[gpui::test]
fn a_window_that_owes_an_answer_is_looked_at_until_it_answers_or_is_given_up(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    let asked = Rc::new(Cell::new(0u32));
    view.update(&mut cx, |view, _| {
        let asked = asked.clone();
        view.set_window_toggle(move |_| asked.set(asked.get() + 1));
    });
    let fullscreen = |cx: &mut VisualTestContext| cx.update(|window, _| window.is_fullscreen());
    let grant = |cx: &mut VisualTestContext| cx.update(|window, _| window.toggle_fullscreen());
    let tick = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(WINDOW_ANSWER_POLL);
        cx.run_until_parked();
    };
    let laid_out_fullscreen = |cx: &VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.session()
                .is_some_and(|session| session.is_fullscreen())
        })
    };

    // A late grant.
    open_tile(&fixture, 0, &mut cx);
    cx.simulate_keystrokes("f");
    cx.run_until_parked();
    assert_eq!(asked.get(), 1, "the lightbox asked");
    assert!(laid_out_fullscreen(&cx) && !fullscreen(&mut cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!laid_out_fullscreen(&cx));
    assert_eq!(asked.get(), 1, "no second toggle while the answer is due");
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::DIALOG_SELECTOR).is_none());
    // The window manager grants the first request now.
    grant(&mut cx);
    tick(&mut cx);
    assert_eq!(asked.get(), 2, "asked to take the window back out");
    grant(&mut cx);
    assert!(!fullscreen(&mut cx));
    for _ in 0..4 {
        tick(&mut cx);
    }
    assert_eq!(asked.get(), 2, "once");

    // No answer.
    open_tile(&fixture, 1, &mut cx);
    cx.simulate_keystrokes("f");
    cx.run_until_parked();
    assert_eq!(asked.get(), 3);
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    let mut waited = Duration::ZERO;
    while waited <= WINDOW_ANSWER_TIMEOUT {
        tick(&mut cx);
        waited += WINDOW_ANSWER_POLL;
    }
    assert_eq!(asked.get(), 3);
    // The user makes the window fullscreen themselves.
    grant(&mut cx);
    cx.update(|window, cx| window.bounds_changed(cx));
    for _ in 0..4 {
        tick(&mut cx);
    }
    assert_eq!(asked.get(), 3, "theirs, and left alone");
    assert!(fullscreen(&mut cx));
}

#[gpui::test]
fn a_narrow_window_has_a_drawer_that_escape_closes_before_the_lightbox(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    cx.simulate_resize(size(px(700.0), px(720.0)));
    settle(&fixture, &mut cx);
    open_tile(&fixture, 0, &mut cx);

    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());
    assert!(cx.debug_bounds(lightbox::TRIGGER_ID).is_some());
    click_selector(lightbox::TRIGGER_ID, &mut cx);
    rest(&fixture, &mut cx);
    let dialog = cx.debug_bounds(lightbox::DIALOG_SELECTOR).expect("dialog");
    let sidebar = cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).expect("drawer");
    assert_eq!(sidebar.size.width, px(328.0));
    assert!(sidebar.right() <= dialog.right());
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SCRIM_SELECTOR).is_some());
    // The drawer covers the media: the viewer's keys are off.
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(1));

    cx.simulate_keystrokes("escape");
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());
    assert_eq!(selected_id(&window, &cx), Some(1));
    assert!(view.read_with(&cx, |view, _| view.is_open()));

    // A press on the scrim closes the drawer as well.
    click_selector(lightbox::TRIGGER_ID, &mut cx);
    rest(&fixture, &mut cx);
    let scrim = cx
        .debug_bounds(lightbox::SIDEBAR_SCRIM_SELECTOR)
        .expect("the scrim");
    cx.simulate_click(scrim.origin + point(px(8.0), px(8.0)), Modifiers::none());
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
}

/// tag-editor (T-TAG-8): the side panel's tag editor with 24 chips and a long wrapped
/// tag keeps its chips within 200 px above its focused field at 1100 and at 600 px (the
/// drawer) in the light theme, and a tag typed and entered is written and keeps the
/// field in view.
#[gpui::test]
fn a_side_panel_editor_with_many_chips_keeps_its_focused_field_in_view_at_1100_and_600(
    cx: &mut TestAppContext,
) {
    use media_tagger_client::runtime::RuntimeInput;
    use media_tagger_core::models::{SetAssetTagsSummary, TagQueryImpact};

    let fixture = Fixture::new();
    let mut tags: Vec<String> = (0..24)
        .map(|index| format!("synthetic-tag-{index:02}"))
        .collect();
    tags.push(format!("long-{}", "x".repeat(150)));
    let root = fixture._media.path().to_path_buf();
    let stored = tags.clone();
    fixture.backend.on_get_asset_details(move |asset_id| {
        let summary = asset(usize::try_from(asset_id - 1).expect("an asset of the library"));
        let path = root.join(&summary.file_name);
        Ok(Some(AssetDetails {
            summary,
            path: path.to_string_lossy().into_owned(),
            size_bytes: JPEG.len() as i64,
            thumb_path: None,
            tags: stored.clone(),
        }))
    });
    fixture.backend.on_set_asset_tags(|asset_id, tags, _| {
        Ok(SetAssetTagsSummary {
            vocabulary_changed: true,
            query_impact: TagQueryImpact::None,
            asset_id,
            changed: true,
            tags,
            revision: 2,
        })
    });
    let (window, mut cx) = open(&fixture, cx);
    // A test window starts inactive and gets no focus events, which reveal the field.
    cx.update(|window, _| window.activate_window());
    window
        .read_with(&cx, |shell, _| shell.runtime().clone())
        .unwrap()
        .update(&mut cx, |runtime, cx| {
            runtime.send(RuntimeInput::SetTheme(ThemeName::Light), cx)
        });
    settle(&fixture, &mut cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);

    for width in [1100.0_f32, 600.0] {
        cx.simulate_resize(size(px(width), px(900.0)));
        settle(&fixture, &mut cx);
        rest(&fixture, &mut cx);
        if cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none() {
            click_selector(lightbox::TRIGGER_ID, &mut cx);
            rest(&fixture, &mut cx);
        }
        assert!(
            cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_some(),
            "{width}: the panel is open"
        );
        let editor = view.read_with(&cx, |view, _| view.editor().clone());
        assert!(editor.read_with(&cx, |editor, _| editor.props().tags.len()) >= 25);
        let handle = view.read_with(&cx, |view, cx| {
            view.focus_handle_of(FocusTarget::TagInput, cx)
        });
        cx.update(|window, cx| window.blur(cx));
        settle(&fixture, &mut cx);
        cx.update(|window, cx| window.focus(&handle, cx));
        settle(&fixture, &mut cx);
        cx.update(|window, cx| window.blur(cx));
        settle(&fixture, &mut cx);
        cx.update(|window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx)));
        settle(&fixture, &mut cx);
        assert!(
            cx.update(|window, _| handle.is_focused(window)),
            "{width}: the field has the focus"
        );

        let in_view = |cx: &mut VisualTestContext| {
            let frame = cx.debug_bounds("lightbox-tag-list").expect("the frame");
            let input = cx.debug_bounds(tag_editor_input()).expect("the field");
            assert!(
                input.top() >= frame.top() - px(1.0) && input.bottom() <= frame.bottom() + px(1.0),
                "{width}: the field {input:?} lies in the frame {frame:?}"
            );
            assert!(
                input.left() >= frame.left() - px(1.0) && input.right() <= frame.right() + px(1.0),
                "{width}: the field is inside the frame's width"
            );
            frame
        };
        let frame = in_view(&mut cx);
        let chips = cx
            .debug_bounds(media_tagger_gpui::views::tag_editor::CHIPS_SELECTOR)
            .expect("the chips' row");
        assert!(
            chips.size.height <= px(201.0),
            "{width}: the chips at most 200 px high: {chips:?}"
        );
        let input = cx.debug_bounds(tag_editor_input()).expect("the field");
        assert!(
            input.top() >= chips.bottom(),
            "{width}: the field {input:?} stands under the chips {chips:?}"
        );
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(
            frame.right() <= viewport.width,
            "{width}: no horizontal overflow"
        );
        let mut wrapped = false;
        for index in 0..25 {
            let selector: &'static str = Box::leak(
                media_tagger_gpui::views::tag_editor::chip_selector(index).into_boxed_str(),
            );
            if let Some(chip) = cx.debug_bounds(selector) {
                assert!(
                    chip.left() >= frame.left() - px(1.0)
                        && chip.right() <= frame.right() + px(1.0),
                    "{width}: chip {index} {chip:?} stays inside the frame {frame:?}"
                );
                wrapped |= chip.size.height > px(40.0);
            }
        }
        assert!(wrapped, "{width}: the long tag wraps to more than 40 px");

        let added = format!("added-lightbox-light-{}", width as u32);
        fixture.backend.take_calls();
        cx.simulate_input(&added);
        cx.simulate_keystrokes("enter");
        settle(&fixture, &mut cx);
        let writes: Vec<_> = fixture
            .backend
            .take_calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::SetAssetTags { tags, .. } => Some(tags),
                _ => None,
            })
            .collect();
        assert_eq!(writes.len(), 1, "{width}: one write");
        assert!(writes[0].contains(&added), "{width}: {:?}", writes[0]);
        in_view(&mut cx);
        assert!(
            cx.update(|window, _| handle.is_focused(window)),
            "{width}: focus kept after Enter"
        );
    }
}

fn tag_editor_input() -> &'static str {
    media_tagger_gpui::views::tag_editor::INPUT_SELECTOR
}

/// The side panel of `docs/design/layouts.md`: the media group, then the
/// tagging section with the chips on their own row above a boxed field as wide as the
/// section, and Information at the foot of the panel, opened or not.
#[gpui::test]
fn the_side_panel_keeps_information_at_its_foot_and_the_tag_field_under_the_chips(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let _ = window;
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    settle(&fixture, &mut cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    };
    let foot = |cx: &mut VisualTestContext| {
        let sidebar = bounds(lightbox::SIDEBAR_SELECTOR, cx);
        let upper = bounds(lightbox::SIDEBAR_UPPER_SELECTOR, cx);
        let section = bounds(lightbox::INFO_SECTION_SELECTOR, cx);
        assert!(
            (section.bottom() - sidebar.bottom()).abs() <= px(1.0),
            "Information {section:?} ends at the sidebar's foot {sidebar:?}"
        );
        assert!(
            (section.top() - upper.bottom()).abs() <= px(1.0),
            "Information {section:?} sits directly below the scrollable upper workspace {upper:?}"
        );
        section
    };
    let closed = foot(&mut cx);
    let tags = bounds("lightbox-tag-list", &mut cx);
    assert!(
        closed.top() > tags.bottom() + px(100.0),
        "room between the tags {tags:?} and Information {closed:?}"
    );
    assert!(bounds(lightbox::GROUP_PANEL_SELECTOR, &mut cx).bottom() <= tags.top());

    // The fixture's first asset has tags: chips above, then the field across the section.
    let chips = bounds(
        media_tagger_gpui::views::tag_editor::CHIPS_SELECTOR,
        &mut cx,
    );
    let input = bounds(tag_editor_input(), &mut cx);
    assert!(
        input.top() >= chips.bottom() + px(11.0),
        "{chips:?} {input:?}"
    );
    assert_eq!(input.size.height, px(36.0));
    assert!((input.size.width - tags.size.width).abs() <= px(1.0));

    // Opened, the rows push the toggle up and the section still ends at the foot.
    click_selector(lightbox::INFO_TOGGLE_ID, &mut cx);
    cx.executor().advance_clock(Duration::from_millis(160));
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::INFO_PANEL_SELECTOR).is_some());
    let opened = foot(&mut cx);
    assert!(opened.top() < closed.top());
}

/// ui.redesign (T-LB-14; T-LB-15 is its theme repeat): at 600x400 and 320x360 the
/// anchored Delete Confirmation popover lies inside the window without forcing the
/// collapsed drawer open (ADR 0086); Escape closes the confirmation first, then opening
/// the drawer and pressing Escape closes the drawer before the lightbox.
#[gpui::test]
fn a_narrow_drawer_with_the_delete_confirmation_closes_layer_by_layer_at_600_and_320(
    cx: &mut TestAppContext,
) {
    for (width, height) in [(600.0_f32, 400.0_f32), (320.0, 360.0)] {
        let fixture = Fixture::new();
        let script = ScenarioLightbox {
            index: 0,
            ..LIGHTBOX_DELETE_CONFIRM
        };
        let (window, mut cx) = open_scripted(&fixture, script, cx);
        let view = lightbox_view(&window, &cx);
        cx.simulate_resize(size(px(width), px(height)));
        settle(&fixture, &mut cx);
        rest(&fixture, &mut cx);
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(
            cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none(),
            "{width}: Delete popover must not force the collapsed narrow drawer open"
        );
        let confirm = cx
            .debug_bounds(lightbox::CONFIRM_SELECTOR)
            .expect("the confirmation");
        assert!(
            confirm.left() >= px(0.0)
                && confirm.right() <= viewport.width
                && confirm.bottom() <= viewport.height,
            "{width}: the confirmation {confirm:?} fits the window {viewport:?}"
        );
        // The scripted start leaves every field unfocused; a press on the field focuses it.
        let field = cx
            .debug_bounds("lightbox-delete-confirm-input")
            .expect("the field");
        cx.simulate_click(field.center(), Modifiers::none());
        settle(&fixture, &mut cx);
        let focus = view.read_with(&cx, |view, cx| {
            view.focus_handle_of(FocusTarget::ConfirmInput, cx)
        });
        assert!(
            cx.update(|window, _| focus.is_focused(window)),
            "{width}: the field has the focus"
        );

        cx.simulate_keystrokes("escape");
        rest(&fixture, &mut cx);
        assert!(
            cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none(),
            "{width}: confirmation closed"
        );
        assert!(view.read_with(&cx, |view, _| view.is_open()));

        click_selector(lightbox::TRIGGER_ID, &mut cx);
        rest(&fixture, &mut cx);
        let drawer = cx
            .debug_bounds(lightbox::SIDEBAR_SELECTOR)
            .expect("the drawer");
        assert!(
            drawer.left() >= px(0.0)
                && drawer.right() <= viewport.width
                && drawer.bottom() <= viewport.height,
            "{width}: the drawer {drawer:?} lies in the window {viewport:?}"
        );

        cx.simulate_keystrokes("escape");
        rest(&fixture, &mut cx);
        assert!(
            cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none(),
            "{width}: drawer closed"
        );
        assert!(
            view.read_with(&cx, |view, _| view.is_open()),
            "{width}: the lightbox stays"
        );

        cx.simulate_keystrokes("escape");
        settle(&fixture, &mut cx);
        assert_eq!(
            selected_id(&window, &cx),
            None,
            "{width}: the lightbox closed"
        );
    }
}

/// app.workflows and lightbox-images (T-LB-1, T-LB-8): the panels stay inside the window
/// for a tall, a wide and an ordinary picture with a 270-character tag, at 1440, 1000,
/// 600 and 320 px, in English and in Polish. A wide window has the side panel right of
/// the stage; a narrow one has a drawer that opens by its trigger and closes with
/// Escape.
#[gpui::test]
fn the_panels_stay_inside_the_window_for_every_size_language_and_odd_picture(
    cx: &mut TestAppContext,
) {
    use media_tagger_client::{lightbox::LightboxCommand, runtime::RuntimeInput};

    let fixture = Fixture::new();
    let media = fixture._media.path().to_path_buf();
    let tall = media.join("odd-tall.png");
    let wide = media.join("odd-wide.png");
    image::RgbImage::from_pixel(40, 400, image::Rgb([200, 40, 40]))
        .save(&tall)
        .expect("write a tall picture");
    image::RgbImage::from_pixel(400, 40, image::Rgb([40, 40, 200]))
        .save(&wide)
        .expect("write a wide picture");
    let long_tag = "l".repeat(270);
    let files = [tall, wide, media.join(asset(2).file_name)];
    let stored = files.clone();
    let tags = vec!["synthetic-tag".to_owned(), long_tag];
    fixture.backend.on_get_asset_details(move |asset_id| {
        let index = usize::try_from(asset_id - 1).expect("an asset of the library");
        Ok(Some(AssetDetails {
            summary: asset(index),
            path: stored[index.min(2)].to_string_lossy().into_owned(),
            size_bytes: 1,
            thumb_path: None,
            tags: tags.clone(),
        }))
    });
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    let runtime = window
        .read_with(&cx, |shell, _| shell.runtime().clone())
        .unwrap();
    for language in [Language::En, Language::Pl] {
        runtime.update(&mut cx, |runtime, cx| {
            runtime.send(RuntimeInput::SetLanguage(language), cx)
        });
        for (width, height) in [
            (1440.0_f32, 900.0_f32),
            (1000.0, 720.0),
            (600.0, 400.0),
            (320.0, 360.0),
        ] {
            cx.simulate_resize(size(px(width), px(height)));
            settle(&fixture, &mut cx);
            for index in 0..3 {
                let label = format!("{language:?} {width}x{height} picture {index}");
                runtime.update(&mut cx, |runtime, cx| {
                    runtime.send(
                        RuntimeInput::lightbox(LightboxCommand::Select {
                            asset: Box::new(asset(index)),
                            index: Some(index),
                        }),
                        cx,
                    )
                });
                settle(&fixture, &mut cx);
                rest(&fixture, &mut cx);
                let narrow = width < 768.0;
                // The collapse is remembered while browsing: a panel closed in a narrow
                // window stays closed when the window grows.
                if cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none() {
                    click_selector(lightbox::TRIGGER_ID, &mut cx);
                    rest(&fixture, &mut cx);
                }
                assert!(
                    cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_some(),
                    "{label}: panel"
                );
                let window_size = cx.update(|window, _| window.viewport_size());
                let inside = |inner: gpui::Bounds<gpui::Pixels>,
                              outer: gpui::Bounds<gpui::Pixels>| {
                    inner.left() >= outer.left() - px(1.0)
                        && inner.right() <= outer.right() + px(1.0)
                        && inner.top() >= outer.top() - px(1.0)
                        && inner.bottom() <= outer.bottom() + px(1.0)
                };
                let screen = gpui::Bounds::new(point(px(0.0), px(0.0)), window_size);
                let dialog = cx.debug_bounds(lightbox::DIALOG_SELECTOR).expect("dialog");
                assert!(inside(dialog, screen), "{label}: dialog {dialog:?}");
                let sidebar = cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).expect("panel");
                assert!(
                    inside(sidebar, screen),
                    "{label}: panel {sidebar:?} in {window_size:?}"
                );
                let stage = cx.debug_bounds(lightbox::STAGE_SELECTOR).expect("stage");
                assert!(inside(stage, dialog), "{label}: stage {stage:?}");
                if !narrow {
                    assert!(
                        sidebar.left() >= stage.right() - px(1.0),
                        "{label}: panel right of the stage"
                    );
                }
                let picture = cx.debug_bounds(lightbox::IMAGE_SELECTOR).expect("picture");
                assert!(
                    picture.size.width > px(0.0) && inside(picture, stage),
                    "{label}: picture {picture:?} in {stage:?}"
                );
                if let Some(rail) = cx.debug_bounds(lightbox::RAIL_SELECTOR) {
                    assert!(inside(rail, dialog), "{label}: rail {rail:?}");
                }
                if let Some(tags) = cx.debug_bounds(lightbox::TAG_PANEL_SELECTOR) {
                    // The panel's upper part scrolls: only its width is bounded.
                    assert!(
                        tags.left() >= sidebar.left() - px(1.0)
                            && tags.right() <= sidebar.right() + px(1.0),
                        "{label}: tags {tags:?} in {sidebar:?}"
                    );
                }
                if narrow {
                    cx.simulate_keystrokes("escape");
                    rest(&fixture, &mut cx);
                    assert!(
                        cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none(),
                        "{label}: drawer closed"
                    );
                    assert!(
                        view.read_with(&cx, |view, _| view.is_open()),
                        "{label}: still open"
                    );
                }
            }
        }
    }
}

/// The control with the keyboard focus, by its debug selector: the one the focus ring
/// is drawn around.
fn ringed(stops: &[&'static str], cx: &mut VisualTestContext) -> Option<&'static str> {
    let ring = cx.debug_bounds(ui::theme::FOCUS_RING_SELECTOR)?;
    stops.iter().copied().find(|stop| {
        cx.debug_bounds(stop).is_some_and(|control| {
            ring.left() <= control.left()
                && ring.top() <= control.top()
                && ring.right() >= control.right()
                && ring.bottom() >= control.bottom()
                && ring.size.width - control.size.width <= px(12.0)
                && ring.size.height - control.size.height <= px(12.0)
        })
    })
}

/// Tab goes through the dialog in a fixed order (that of the removed Solid lightbox). With the
/// panel closed the floating buttons (open the panel, close) come first, although they
/// are drawn above the stage and so after the action rail; then the rail. With the
/// panel open the rail comes before the panel. Shift+Tab goes the same way back.
#[gpui::test]
fn tab_goes_round_the_dialog_floating_buttons_first_then_the_rail_and_the_panel(
    cx: &mut TestAppContext,
) {
    const CLOSED: [&str; 7] = [
        lightbox::TRIGGER_ID,
        lightbox::FLOATING_CLOSE_ID,
        lightbox::FAVORITE_ID,
        lightbox::PREV_ID,
        lightbox::NEXT_ID,
        lightbox::FULLSCREEN_ID,
        lightbox::DELETE_ID,
    ];
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    // A narrow window opens the lightbox with the panel closed.
    cx.simulate_resize(size(px(700.0), px(720.0)));
    settle(&fixture, &mut cx);
    open_tile(&fixture, 0, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());
    // The lightbox opened by a click: the focus is on the reopen button, without a ring.
    assert_eq!(ringed(&CLOSED, &mut cx), None);

    let press = |keys: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(keys);
        settle(&fixture, cx);
        ringed(&CLOSED, cx)
    };
    // A whole round from the reopen button, and one stop more.
    let forward: Vec<_> = (0..=CLOSED.len()).map(|_| press("tab", &mut cx)).collect();
    let expected: Vec<_> = (1..=CLOSED.len() + 1)
        .map(|index| Some(CLOSED[index % CLOSED.len()]))
        .collect();
    assert_eq!(forward, expected, "Tab");
    assert_eq!(forward.last(), Some(&Some(lightbox::FLOATING_CLOSE_ID)));
    // The same way back, past the first stop to the last.
    let backward: Vec<_> = (0..CLOSED.len())
        .map(|_| press("shift-tab", &mut cx))
        .collect();
    let expected: Vec<_> = [0, 6, 5, 4, 3, 2, 1]
        .map(|index| Some(CLOSED[index]))
        .to_vec();
    assert_eq!(backward, expected, "Shift+Tab");
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    assert_eq!(selected_id(&window, &cx), Some(1), "Tab moved no picture");

    // The panel open: the rail's last button is followed by the panel's first, and
    // Shift+Tab from the rail's first button wraps to the panel's last.
    const OPEN: [&str; 4] = [
        lightbox::FAVORITE_ID,
        lightbox::DELETE_ID,
        lightbox::SIDEBAR_CLOSE_ID,
        lightbox::INFO_TOGGLE_ID,
    ];
    cx.simulate_keystrokes("escape");
    rest(&fixture, &mut cx);
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    settle(&fixture, &mut cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_some());
    assert!(cx.debug_bounds(lightbox::TRIGGER_ID).is_none());
    let press = |keys: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(keys);
        settle(&fixture, cx);
        ringed(&OPEN, cx)
    };
    let until = |stop: &'static str, cx: &mut VisualTestContext| {
        for _ in 0..24 {
            if press("tab", cx) == Some(stop) {
                return;
            }
        }
        panic!("Tab never reaches {stop}");
    };
    until(lightbox::FAVORITE_ID, &mut cx);
    assert_eq!(
        press("shift-tab", &mut cx),
        Some(lightbox::INFO_TOGGLE_ID),
        "before the rail's first button: the panel's last stop"
    );
    assert_eq!(press("tab", &mut cx), Some(lightbox::FAVORITE_ID));
    until(lightbox::DELETE_ID, &mut cx);
    assert_eq!(
        press("tab", &mut cx),
        Some(lightbox::SIDEBAR_CLOSE_ID),
        "after the rail's last button: the panel's first stop"
    );
}

/// The main window in a start state that opens the lightbox, as
/// `media_tagger_gpui --scenario lightbox-*` starts it, over the scripted library.
fn open_scripted(
    fixture: &Fixture,
    lightbox: ScenarioLightbox,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window_started(
                profile::E2E,
                fixture.parts(),
                ShellStart {
                    lightbox: Some(lightbox),
                    settings: None,
                    ..ShellStart::default()
                },
                cx,
            )
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    settle(fixture, &mut cx);
    (window, cx)
}

/// The start of `lightbox-image-zoomed` on another tile (`Runtime::script_lightbox`,
/// `Runtime::take_scripted_lightbox`, the view's scripted steps): the tile is clicked
/// once its row is loaded, and the picture is zoomed and dragged once it is on the
/// stage. The controls of a scripted lightbox never fade and none of its fields has
/// the focus, as a capture of the Tauri window shows it.
#[gpui::test]
fn a_scripted_start_opens_the_lightbox_on_its_tile_zoomed_and_dragged(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let script = ScenarioLightbox {
        index: 2,
        ..LIGHTBOX_IMAGE_ZOOMED
    };
    let (window, mut cx) = open_scripted(&fixture, script, cx);
    let view = lightbox_view(&window, &cx);

    assert_eq!(selected_id(&window, &cx), Some(3), "the tile at index 2");
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    let state = view.read_with(&cx, |view, cx| view.originals().read(cx).state());
    assert_eq!(state, LoadState::Ready);
    let (zoom, pan, confirm) = view.read_with(&cx, |view, _| {
        let session = view.session().expect("the session of the open lightbox");
        (
            session.controls().zoom(),
            session.controls().pan(),
            session.confirm().is_open(),
        )
    });
    assert_eq!(zoom, 1.25_f64.powi(i32::from(script.zoom_in)));
    assert_eq!(
        (pan.x, pan.y),
        (f64::from(script.drag.0), f64::from(script.drag.1)),
        "dragged from the centre, within the picture's bounds"
    );
    assert!(!confirm);
    // The picture is drawn where the zoom and the drag put it, to the pixel the
    // layout rounds to.
    let stage = cx.debug_bounds(lightbox::STAGE_SELECTOR).expect("stage");
    let image = cx.debug_bounds(lightbox::IMAGE_SELECTOR).expect("picture");
    assert!(image.size.width > stage.size.width);
    let offset = image.center() - stage.center();
    assert!(
        (f32::from(offset.x) - script.drag.0 as f32).abs() < 1.0
            && (f32::from(offset.y) - script.drag.1 as f32).abs() < 1.0,
        "{offset:?}"
    );

    // No field has the focus (a capture shows no caret), and the controls do not
    // fade.
    let fields = view.read_with(&cx, |view, cx| {
        [
            view.focus_handle_of(FocusTarget::TagInput, cx),
            view.focus_handle_of(FocusTarget::ConfirmInput, cx),
            gpui::Focusable::focus_handle(view.group_key_input().read(cx), cx),
            gpui::Focusable::focus_handle(view.group_order_input().read(cx), cx),
        ]
    });
    assert!(!cx.update(|window, _| fields.iter().any(|field| field.is_focused(window))));
    cx.executor().advance_clock(Duration::from_secs(10));
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        view.session().unwrap().controls_visible(now)
    }));
    assert_eq!(selected_id(&window, &cx), Some(3), "opened once");
}

/// The start of `lightbox-delete-confirm`: the confirmation is open in the side
/// panel with the scenario's word typed, Confirm is enabled, the field has no focus
/// and nothing is deleted.
#[gpui::test]
fn a_scripted_start_opens_the_delete_confirmation_with_its_word_typed(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let script = ScenarioLightbox {
        index: 4,
        ..LIGHTBOX_DELETE_CONFIRM
    };
    let word = script.delete_confirm.expect("the scenario types a word");
    let (window, mut cx) = open_scripted(&fixture, script, cx);
    let view = lightbox_view(&window, &cx);

    assert_eq!(selected_id(&window, &cx), Some(5), "the tile at index 4");
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_some());
    let (open, text, can_confirm, zoom) = view.read_with(&cx, |view, _| {
        let session = view.session().expect("the session of the open lightbox");
        (
            session.confirm().is_open(),
            session.confirm().text().to_owned(),
            session.confirm().can_confirm("Yes"),
            session.controls().zoom(),
        )
    });
    assert!(open);
    assert_eq!(text, word);
    assert!(can_confirm, "the typed word is the confirmation word");
    assert_eq!(zoom, 1.0);
    let field = view.read_with(&cx, |view, _| view.confirm_input().clone());
    assert_eq!(
        field.read_with(&cx, |field, _| field.text().to_owned()),
        word
    );
    let focus = view.read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::ConfirmInput, cx)
    });
    assert!(!cx.update(|window, _| focus.is_focused(window)));
    assert!(fixture.deletions().is_empty(), "nothing is deleted");

    // The enabled Confirm deletes the asset the scenario opened.
    click_selector(lightbox::CONFIRM_SUBMIT_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(fixture.deletions(), [5]);
}

/// BUG-03 regression: opening the Delete Popover immediately focuses the confirmation
/// input (so typing `"  yEs  "` enables Confirm without an extra click), and closing
/// via Escape or Cancel restores focus cleanly to `dialog_focus` before reopening.
#[gpui::test]
fn clicking_delete_focuses_the_confirm_input_and_reopening_after_escape_or_cancel_keeps_focus(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    let confirm_focus = view.read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::ConfirmInput, cx)
    });
    let dialog_focus = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));

    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    assert!(
        cx.update(|window, _| confirm_focus.is_focused(window)),
        "initial open must focus confirmation TextInput"
    );
    cx.simulate_input("  yEs  ");
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| {
        view.session()
            .is_some_and(|session| session.confirm().can_confirm("Yes"))
    }));

    // Escape closes the popover and restores focus cleanly to dialog_focus.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none());
    assert!(
        cx.update(|window, _| dialog_focus.is_focused(window)),
        "Escape must restore focus to dialog_focus"
    );

    // Reopening after Escape immediately focuses ConfirmInput again.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(
        cx.update(|window, _| confirm_focus.is_focused(window)),
        "reopening after Escape must focus confirmation TextInput"
    );
    cx.simulate_input("Yes");
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| {
        view.session()
            .is_some_and(|session| session.confirm().can_confirm("Yes"))
    }));

    // Cancel closes the popover and restores focus cleanly to dialog_focus.
    click_selector(lightbox::CONFIRM_CANCEL_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none());
    assert!(
        cx.update(|window, _| dialog_focus.is_focused(window)),
        "Cancel must restore focus to dialog_focus"
    );

    // Reopening after Cancel also immediately focuses ConfirmInput.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(
        cx.update(|window, _| confirm_focus.is_focused(window)),
        "reopening after Cancel must focus confirmation TextInput"
    );
}

/// BUG-03 (E2E S26) regression: after launching the `lightbox-delete-confirm` scenario
/// and dismissing the initial scripted popover with Escape, clicking `@button:lightbox.deleteMedia`
/// must immediately focus the confirmation TextInput (not drop focus to `UiLayers Shell`)
/// so typing `"  yEs  "` enables Confirm without clicking inside the field.
#[gpui::test]
fn reopening_delete_confirmation_after_scripted_start_focuses_the_input(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let script = ScenarioLightbox {
        index: 4,
        ..LIGHTBOX_DELETE_CONFIRM
    };
    let (window, mut cx) = open_scripted(&fixture, script, cx);
    let view = lightbox_view(&window, &cx);
    let confirm_focus = view.read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::ConfirmInput, cx)
    });
    let dialog_focus = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));

    // Initial scripted start leaves ConfirmInput unfocused for caret-free captures.
    assert!(!cx.update(|window, _| confirm_focus.is_focused(window)));

    // Escape closes the scripted popover and restores focus to dialog_focus.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none());
    assert!(cx.update(|window, _| dialog_focus.is_focused(window)));

    // Clicking the Action Rail delete button reopens the popover and immediately focuses TextInput.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    assert!(
        cx.update(|window, _| confirm_focus.is_focused(window)),
        "clicking deleteMedia after scripted start must focus confirmation TextInput"
    );
    let last_context = cx.update(|window, _| {
        window
            .context_stack()
            .last()
            .map(|ctx| format!("{ctx:?}"))
            .unwrap_or_default()
    });
    assert!(
        last_context.contains("TextInput"),
        "focus context stack should end in TextInput, got {last_context:?}"
    );

    // Typing immediately without clicking the input sets typedOk == true.
    cx.simulate_input("  yEs  ");
    settle(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| {
        view.session()
            .is_some_and(|session| session.confirm().can_confirm("Yes"))
    }));
}

/// GPUI paints a deferred element, which every dialog is, without the text styles of
/// the ancestors outside it. The field reads its line height while it is prepainted,
/// so its text sits in the middle of the field and not 3 px below it (the window's
/// default line height is 26 px, the application's 19.5 px).
#[gpui::test]
fn the_fields_of_the_dialog_draw_their_text_in_the_line_height_around_them(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 1, &mut cx);
    rest(&fixture, &mut cx);
    click_selector(lightbox::GROUP_TOGGLE_ID, &mut cx);
    rest(&fixture, &mut cx);
    let view = lightbox_view(&window, &cx);

    // `Window::line_height` rounds to whole pixels.
    let expected = px((TYPOGRAPHY.body_size * TYPOGRAPHY.root_line_height).round());
    for (name, selector, drawn) in [
        (
            "group key",
            lightbox::GROUP_KEY_SELECTOR,
            view.read_with(&cx, |view, cx| {
                let input = view.group_key_input().read(cx);
                (input.text_bounds(), input.painted_line_height())
            }),
        ),
        (
            "group order",
            lightbox::GROUP_ORDER_SELECTOR,
            view.read_with(&cx, |view, cx| {
                let input = view.group_order_input().read(cx);
                (input.text_bounds(), input.painted_line_height())
            }),
        ),
    ] {
        let field = cx.debug_bounds(selector).expect(name);
        let (text, line_height) = drawn;
        let text = text.expect("the line was drawn");
        assert_eq!(line_height, Some(expected), "{name}");
        // The line is in the middle of the field, to the pixel the layout rounds to.
        let above = text.top() - field.top();
        let below = field.bottom() - text.bottom();
        assert!(
            (above - below).abs() <= px(1.),
            "{name}: {above:?} {below:?}"
        );
    }
}

/// `listboxAriaLabel={t("lightbox.taggingSuggestions")}` of `LightboxTagPanel`: the tag
/// editor of the side panel names its suggestion list (epic E19).
#[gpui::test]
fn the_tag_editor_of_the_side_panel_names_its_suggestion_list(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 0, &mut cx);
    let view = lightbox_view(&window, &cx);
    let editor = view.read_with(&cx, |view, _| view.editor().clone());
    let (list, field) = editor.read_with(&cx, |editor, _| {
        (
            editor.props().list_label.clone(),
            editor.props().input_label.clone(),
        )
    });
    assert_eq!(list.as_ref(), "Tagging suggestions");
    assert_eq!(field.as_ref(), "Add tag");
}

/// The field of the delete confirmation is drawn inside the deferred dialog as well:
/// its text sits in the middle of the field in the line height around it, not in the
/// window's default 26 px (the comparison scenario `lightbox-delete-confirm`, epic E19).
#[gpui::test]
fn the_confirmation_field_draws_its_text_in_the_line_height_around_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    cx.simulate_input("yes");
    settle(&fixture, &mut cx);
    rest(&fixture, &mut cx);
    let view = lightbox_view(&window, &cx);

    let expected = px((TYPOGRAPHY.body_size * TYPOGRAPHY.root_line_height).round());
    let (text, line_height) = view.read_with(&cx, |view, cx| {
        let input = view.confirm_input().read(cx);
        (input.text_bounds(), input.painted_line_height())
    });
    let field = cx
        .debug_bounds(lightbox::CONFIRM_INPUT_SELECTOR)
        .expect("the confirmation field");
    let text = text.expect("the line was drawn");
    assert_eq!(line_height, Some(expected));
    assert_ne!(line_height, Some(px(26.)), "not the window's default");
    let above = text.top() - field.top();
    let below = field.bottom() - text.bottom();
    assert!((above - below).abs() <= px(1.), "{above:?} {below:?}");
}

/// Rests the pointer on `selector` for the delay of a tooltip and says whether the
/// tooltip that shows then has `text`.
fn tooltip_on(selector: &str, text: &str, fixture: &Fixture, cx: &mut VisualTestContext) -> bool {
    use media_tagger_gpui::ui::tooltip::tooltip_selector;
    let leak = |text: String| -> &'static str { Box::leak(text.into_boxed_str()) };
    let at = cx
        .debug_bounds(leak(selector.to_owned()))
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    // Off the window first: the tooltip before goes and this one starts anew.
    let outside = gpui::point(gpui::px(-10.0), gpui::px(-10.0));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    settle(fixture, cx);
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.executor()
        .advance_clock(media_tagger_client::controls::TOOLTIP_SHOW_DELAY);
    settle(fixture, cx);
    cx.debug_bounds(leak(tooltip_selector(text))).is_some()
}

/// The `title` attributes of `LightboxActionRail`, `LightboxToolbar`, `MediaGroupSetter` and
/// the floating buttons of `LightboxModal` as tooltips. Several differ from the
/// accessible name of their button.
#[gpui::test]
fn the_lightbox_buttons_and_the_file_name_show_their_tooltips(cx: &mut TestAppContext) {
    use media_tagger_client::i18n::I18n;

    let fixture = Fixture::new();
    let (_window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);
    // Expand Media Group disclosure so its Copy and Generate UUID buttons are visible.
    click_selector(lightbox::GROUP_TOGGLE_ID, &mut cx);
    rest(&fixture, &mut cx);
    let en = I18n::new(Language::En);

    for (selector, key) in [
        (lightbox::FAVORITE_ID, "lightbox.favorite.add"),
        (lightbox::RESET_ZOOM_ID, "lightbox.resetZoom"),
        (lightbox::PREV_ID, "tooltips.previousItem"),
        (lightbox::NEXT_ID, "tooltips.nextItem"),
        (lightbox::FULLSCREEN_ID, "tooltips.fullscreen"),
        (lightbox::DELETE_ID, "tooltips.deleteFromDisk"),
        (lightbox::SIDEBAR_CLOSE_ID, "tooltips.hideInspector"),
        (lightbox::CLOSE_ID, "tooltips.closePreview"),
        // No group to copy: the button is disabled and says why.
        (
            lightbox::COPY_GROUP_ID,
            "lightbox.copyMediaGroup.unavailable",
        ),
        (lightbox::GENERATE_GROUP_ID, "tooltips.generateGroupKey"),
    ] {
        assert!(
            tooltip_on(selector, &en.t(key), &fixture, &mut cx),
            "{selector} shows {key}"
        );
    }
    // The whole file name.
    assert!(tooltip_on(
        lightbox::FILE_NAME_SELECTOR,
        &asset(0).file_name,
        &fixture,
        &mut cx
    ));

    // The floating buttons of the collapsed panel.
    click_selector(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());
    assert!(tooltip_on(
        lightbox::TRIGGER_ID,
        &en.t("tooltips.showInspector"),
        &fixture,
        &mut cx
    ));
    assert!(tooltip_on(
        lightbox::FLOATING_CLOSE_ID,
        &en.t("tooltips.closePreview"),
        &fixture,
        &mut cx
    ));

    // The pointer rests on: the buttons fade after three seconds, and a faded button
    // takes no pointer (`pointer-events: none`), so its tooltip goes with it.
    let selector = media_tagger_gpui::ui::tooltip::TOOLTIP_SELECTOR;
    assert!(cx.debug_bounds(selector).is_some());
    cx.executor().advance_clock(Duration::from_millis(3001));
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(selector).is_none());
    cx.executor()
        .advance_clock(media_tagger_client::controls::TOOLTIP_SHOW_DELAY * 2);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(selector).is_none());
}

// The side panel's upper part is `panel-scroll ... overflow-y-auto` in
// `LightboxToolbar.tsx`: an overlay scrollbar once the window is too low for it. A press
// on the bar scrolls the panel and leaves the focus in the field that has it.
#[gpui::test]
fn the_side_panel_has_an_overlay_scrollbar_only_when_it_scrolls_and_it_takes_no_focus(
    cx: &mut TestAppContext,
) {
    use gpui::Focusable as _;
    use media_tagger_client::controls::scrollbar::OVERLAY_APPEAR;

    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    cx.update(|window, _| window.activate_window());
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);
    let bar = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.sidebar_scroll().bar.frame())
    };
    // The panel fits a window of the usual height: no bar and no strip.
    assert_eq!(bar(&mut cx), None);

    click_selector(lightbox::GROUP_TOGGLE_ID, &mut cx);
    rest(&fixture, &mut cx);
    cx.simulate_resize(size(px(1200.0), px(320.0)));
    settle(&fixture, &mut cx);
    rest(&fixture, &mut cx);
    let upper = cx
        .debug_bounds(lightbox::SIDEBAR_UPPER_SELECTOR)
        .expect("the panel's upper part");
    let frame = bar(&mut cx).expect("the panel scrolls in a low window");
    assert_eq!(frame.viewport, upper);

    // The group key field has the focus; the press on the bar's track leaves it there.
    let field = view.read_with(&cx, |view, cx| view.group_key_input().focus_handle(cx));
    cx.update(|window, cx| window.focus(&field, cx));
    settle(&fixture, &mut cx);
    let end = point(frame.zone.center().x, frame.track.bottom() - px(1.0));
    cx.simulate_mouse_move(end, None, Modifiers::none());
    cx.simulate_click(end, Modifiers::none());
    settle(&fixture, &mut cx);
    let (offset, max) = view.read_with(&cx, |view, _| {
        let handle = &view.sidebar_scroll().handle;
        (
            -f32::from(handle.offset().y),
            f32::from(handle.max_offset().y),
        )
    });
    assert!(max > 0.0);
    assert_eq!(offset, max);
    cx.update(|window, _| assert!(field.is_focused(window)));
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    cx.executor().advance_clock(OVERLAY_APPEAR);
    settle(&fixture, &mut cx);
    assert_eq!(bar(&mut cx).expect("the panel scrolls").opacity, 1.0);

    // Closed and opened again, the panel starts at its top without a bar.
    cx.simulate_keystrokes("escape");
    rest(&fixture, &mut cx);
    rest(&fixture, &mut cx);
    if view.read_with(&cx, |view, _| view.is_open()) {
        cx.simulate_keystrokes("escape");
        rest(&fixture, &mut cx);
        rest(&fixture, &mut cx);
    }
    assert!(!view.read_with(&cx, |view, _| view.is_open()));
    assert_eq!(bar(&mut cx), None);
    assert_eq!(
        view.read_with(&cx, |view, _| view.sidebar_scroll().handle.offset().y),
        px(0.0)
    );
}

/// What the frame last drawn asked the whole window's cursor to be, and whether the
/// picture is being dragged.
///
/// GPUI's test platform keeps the cursor a window ends up with, but a test outside
/// the `gpui` crate cannot read it (`TestPlatform::cursor_style` and
/// `TestAppContext::test_platform` are `#[cfg(test)] pub(crate)`,
/// `crates/gpui/src/platform/test/platform.rs`, lines 129 to 132, and
/// `crates/gpui/src/app/test_context.rs`, lines 490 to 493, of the pinned commit). So
/// these tests read what the view asked of the window in its last paint; that GPUI
/// prefers such a request to the cursor of whatever lies under the pointer, and
/// forgets it with the frame, is GPUI's (`crates/gpui/src/window.rs`, lines 1134
/// and 1154 to 1167).
fn held_pointer(
    view: &Entity<LightboxView>,
    cx: &VisualTestContext,
) -> (Option<CursorStyle>, bool) {
    view.read_with(cx, |view, _| {
        (
            view.window_cursor(),
            view.session()
                .is_some_and(|session| session.controls().is_dragging()),
        )
    })
}

fn center_of(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center()
}

/// No TS counterpart (jsdom has neither pointer capture nor a cursor): the stage
/// captures the pointer for a drag (`setPointerCapture` in `createImageControls.ts`),
/// so the grabbing hand of `LightboxMediaStage.tsx` stays wherever the drag goes.
/// Here the window is asked for the closed hand in every frame of the drag: over the
/// action rail's island, the side panel and its buttons, and the floating buttons
/// over the media. After the release nothing is asked, so the button under the
/// pointer shows its own cursor again, and the release clicks nothing.
#[gpui::test]
fn a_drag_keeps_the_closed_hand_over_the_buttons_and_the_side_panel(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    assert_eq!(held_pointer(&view, &cx), (None, false), "fitted");
    for _ in 0..4 {
        cx.simulate_keystrokes("=");
    }
    settle(&fixture, &mut cx);
    let zoom = view.read_with(&cx, |view, _| view.session().unwrap().controls().zoom());
    assert!(zoom > 1.0);
    assert_eq!(
        held_pointer(&view, &cx),
        (None, false),
        "zoomed, not dragged"
    );

    // The side panel is open: the rail's island and the panel.
    let stage = center_of(lightbox::STAGE_SELECTOR, &mut cx);
    let island = center_of(lightbox::RESET_ZOOM_ID, &mut cx);
    let panel = center_of(lightbox::SIDEBAR_SELECTOR, &mut cx);
    let panel_button = center_of(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    cx.simulate_mouse_down(stage, MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        held_pointer(&view, &cx),
        (Some(CursorStyle::ClosedHand), true),
        "pressed on the stage"
    );
    for (name, at) in [
        ("the rail's island", island),
        ("the side panel", panel),
        ("a button of the side panel", panel_button),
        ("outside the dialog", point(px(2.0), px(2.0))),
        ("the rail's island again", island),
    ] {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        settle(&fixture, &mut cx);
        assert_eq!(
            held_pointer(&view, &cx),
            (Some(CursorStyle::ClosedHand), true),
            "over {name}"
        );
        // A frame in which nothing changed asks again: the request is a frame's.
        cx.update(|window, _| window.refresh());
        settle(&fixture, &mut cx);
        assert_eq!(
            held_pointer(&view, &cx).0,
            Some(CursorStyle::ClosedHand),
            "over {name}, the next frame"
        );
    }
    cx.simulate_mouse_up(island, MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        held_pointer(&view, &cx),
        (None, false),
        "released over the island: its own cursor again"
    );
    assert_eq!(
        view.read_with(&cx, |view, _| view.session().unwrap().controls().zoom()),
        zoom,
        "the release did not click the reset button under it"
    );
    cx.simulate_mouse_move(panel, None, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        held_pointer(&view, &cx),
        (None, false),
        "a move without a drag"
    );

    // The side panel is closed: the floating arrow and close buttons over the media.
    click_selector(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());
    let stage = center_of(lightbox::STAGE_SELECTOR, &mut cx);
    let arrow = center_of(lightbox::TRIGGER_ID, &mut cx);
    let close = center_of(lightbox::FLOATING_CLOSE_ID, &mut cx);
    cx.simulate_mouse_down(stage, MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    for (name, at) in [("the floating arrow", arrow), ("the floating close", close)] {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
        settle(&fixture, &mut cx);
        assert_eq!(
            held_pointer(&view, &cx),
            (Some(CursorStyle::ClosedHand), true),
            "over {name}"
        );
    }

    // The zoom is reset under the drag: the stage asks for no cursor of its own and
    // still holds the pointer, so the window shows its arrow over the button too.
    cx.simulate_keystrokes("0");
    settle(&fixture, &mut cx);
    assert_eq!(held_pointer(&view, &cx), (Some(CursorStyle::Arrow), true));

    cx.simulate_mouse_up(close, MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(held_pointer(&view, &cx), (None, false));
    assert!(
        view.read_with(&cx, |view, _| view.is_open()),
        "the release did not click the close button under it"
    );
    assert!(
        cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none(),
        "nor the arrow"
    );
}

/// The lightbox closes while the picture is dragged (Escape with the button held):
/// the drag ends with it and no frame asks the window for a cursor any more, while
/// the dialog fades out, after it is gone, when the button is released over the
/// gallery, and in the lightbox opened next.
#[gpui::test]
fn closing_the_lightbox_during_a_drag_leaves_no_cursor_behind(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    for _ in 0..4 {
        cx.simulate_keystrokes("=");
    }
    settle(&fixture, &mut cx);
    let stage = center_of(lightbox::STAGE_SELECTOR, &mut cx);
    let island = center_of(lightbox::RESET_ZOOM_ID, &mut cx);
    cx.simulate_mouse_down(stage, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(island, MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(
        held_pointer(&view, &cx),
        (Some(CursorStyle::ClosedHand), true)
    );

    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), None);
    assert!(!view.read_with(&cx, |view, _| view.is_open()));
    assert_eq!(held_pointer(&view, &cx), (None, false), "fading out");

    rest(&fixture, &mut cx);
    rest(&fixture, &mut cx);
    assert!(view.read_with(&cx, |view, _| view.session().is_none()));
    assert!(cx.debug_bounds(lightbox::DIALOG_SELECTOR).is_none());
    assert_eq!(held_pointer(&view, &cx), (None, false), "gone");

    // The button is still held: its movement and its release reach a window
    // without a lightbox.
    cx.simulate_mouse_move(stage, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(stage, MouseButton::Left, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(held_pointer(&view, &cx), (None, false), "released");

    open_tile(&fixture, 1, &mut cx);
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    assert_eq!(held_pointer(&view, &cx), (None, false), "the next lightbox");
    cx.simulate_mouse_move(stage, None, Modifiers::none());
    settle(&fixture, &mut cx);
    assert_eq!(held_pointer(&view, &cx), (None, false));
}

/// Design v3.1 Stage 4 (ADR 0069): clicking `<` / `>` in the consolidated Action Rail
/// navigates between items AND preserves focus on `dialog_focus`, so `←` / `→` keyboard
/// shortcuts continue working immediately without clicking the stage.
#[gpui::test]
fn clicking_rail_prev_and_next_navigates_and_preserves_dialog_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(1));

    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));

    click_selector(lightbox::NEXT_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    assert!(
        cx.update(|window, _| dialog.is_focused(window)),
        "clicking Next in the Action Rail must keep dialog_focus (ADR 0069)"
    );
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(
        selected_id(&window, &cx),
        Some(3),
        "ArrowRight works immediately after clicking Next"
    );

    click_selector(lightbox::PREV_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    assert!(
        cx.update(|window, _| dialog.is_focused(window)),
        "clicking Prev in the Action Rail must keep dialog_focus (ADR 0069)"
    );
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "ArrowLeft works immediately after clicking Prev"
    );
}

/// Design v3.1 Stage 4 (ADR 0086): opening the anchored Delete Confirmation popover
/// does NOT open a collapsed sidebar, and pressing Escape closes ONLY the popover and
/// restores focus to `dialog_focus` so arrow keys work immediately.
#[gpui::test]
fn opening_delete_popover_does_not_open_collapsed_sidebar_and_escape_restores_dialog_focus(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    // Collapse the inspector sidebar first.
    click_selector(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    rest(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());

    // Open the anchored Delete Popover.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    assert!(
        cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none(),
        "Delete Popover must not re-open a collapsed sidebar"
    );
    let confirm_input = view.read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::ConfirmInput, cx)
    });
    assert!(cx.update(|window, _| confirm_input.is_focused(window)));

    // Escape closes ONLY the popover and restores `dialog_focus`.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none());
    assert!(view.read_with(&cx, |view, _| view.is_open()));
    let dialog = view.read_with(&cx, |view, cx| view.focus_handle_of(FocusTarget::Shell, cx));
    assert!(
        cx.update(|window, _| dialog.is_focused(window)),
        "Escape from Delete Popover must restore dialog_focus"
    );

    // ArrowRight immediately navigates to the next item.
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
}

/// Design v3.1 Stage 4: Media Group Disclosure starts collapsed for an unassigned asset
/// and automatically expands when switching to a grouped asset (and collapses again on
/// an unassigned asset).
#[gpui::test]
fn media_group_disclosure_collapses_for_unassigned_and_expands_for_grouped_assets(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let grouped_rows: Vec<_> = (0..5)
        .map(|index| {
            let mut row = asset(index);
            if index == 1 {
                row.media_group_key = Some("trip-2026".to_owned());
                row.media_group_order = Some(1.0);
            }
            row
        })
        .collect();
    let rows_for_start = grouped_rows.clone();
    fixture
        .backend
        .on_start_asset_query(move |_| {
            Ok(StartAssetQueryResult::Ready {
                session_id: 1,
                revision: 1,
                total: rows_for_start.len(),
                offset: 0,
                items: rows_for_start.clone(),
            })
        })
        .on_get_asset_query_page(move |_, offset, _| {
            let mut items = grouped_rows.clone();
            let items = items.split_off(offset.min(items.len()));
            Ok(AssetQueryPageResult::Ready {
                session_id: 1,
                revision: 1,
                total: grouped_rows.len(),
                offset,
                items,
            })
        });
    let (window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    // Unassigned asset 1: Disclosure collapsed by default.
    assert!(cx.debug_bounds(lightbox::GROUP_TOGGLE_ID).is_some());
    assert!(
        cx.debug_bounds(lightbox::GROUP_PANEL_BODY_SELECTOR)
            .is_none(),
        "unassigned asset starts with Media Group collapsed"
    );
    assert!(cx.debug_bounds(lightbox::GROUP_KEY_SELECTOR).is_none());

    // Switch to grouped asset 2: Disclosure automatically expands.
    cx.simulate_keystrokes("right");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(2));
    assert!(
        cx.debug_bounds(lightbox::GROUP_PANEL_BODY_SELECTOR)
            .is_some(),
        "grouped asset expands Media Group automatically"
    );
    assert!(cx.debug_bounds(lightbox::GROUP_KEY_SELECTOR).is_some());

    // Switch back to unassigned asset 1: Disclosure collapses again.
    cx.simulate_keystrokes("left");
    settle(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(1));
    assert!(
        cx.debug_bounds(lightbox::GROUP_PANEL_BODY_SELECTOR)
            .is_none(),
        "returning to unassigned asset collapses Media Group"
    );
}

/// Design v3.1 Stage 4: hovering the Action Rail or opening the Delete Confirmation
/// popover pauses the 3000ms auto-fade countdown.
#[gpui::test]
fn hovering_action_rail_and_opening_delete_popover_pause_auto_fade(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    // Collapse sidebar so both floating controls and Action Rail are subject to auto-fade.
    click_selector(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    rest(&fixture, &mut cx);

    // Hover the Action Rail and advance past 3000ms: rail stays visible.
    let rail_center = center_of(lightbox::RAIL_SELECTOR, &mut cx);
    cx.simulate_mouse_move(rail_center, None, Modifiers::none());
    settle(&fixture, &mut cx);
    cx.executor().advance_clock(Duration::from_millis(3500));
    settle(&fixture, &mut cx);
    let rail_visible = view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        view.session().unwrap().rail_visible(now)
    });
    assert!(rail_visible, "hovering Action Rail pauses rail auto-fade");

    // Move pointer onto stage, open Delete Popover, advance past 3000ms: both stay visible.
    let stage_center = center_of(lightbox::STAGE_SELECTOR, &mut cx);
    cx.simulate_mouse_move(stage_center, None, Modifiers::none());
    settle(&fixture, &mut cx);
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    cx.executor().advance_clock(Duration::from_millis(3500));
    settle(&fixture, &mut cx);
    let (controls_vis, rail_vis) = view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        let session = view.session().unwrap();
        (session.controls_visible(now), session.rail_visible(now))
    });
    assert!(
        controls_vis && rail_vis,
        "open Delete Popover pauses auto-fade for both stage controls and Action Rail"
    );

    // Closing the popover restarts the 3000ms countdown.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    cx.executor().advance_clock(Duration::from_millis(3500));
    settle(&fixture, &mut cx);
    let (controls_vis, rail_vis) = view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        let session = view.session().unwrap();
        (session.controls_visible(now), session.rail_visible(now))
    });
    assert!(
        !controls_vis && !rail_vis,
        "closing Delete Popover resumes auto-fade"
    );
}

/// Regression (gpui-1 + Priority 1): Delete Confirmation popover mounts a full-viewport
/// scrim that closes the popover on outside clicks without leaking to Action Rail
/// (`Next`, `Prev`, `Favorite`), toggles closed on a second click of `🗑`, auto-focuses
/// the confirmation input, keeps controls locked while deletion is running, and restores
/// focus to `Gallery` (not `Shell`) when deletion closes the Lightbox.
#[gpui::test]
fn rail_prev_and_next_are_locked_while_delete_popover_is_open_or_deletion_is_running(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);
    assert_eq!(selected_id(&window, &cx), Some(1));

    // Open Delete Popover: scrim is drawn and input is immediately focused.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    assert!(cx.debug_bounds(lightbox::CONFIRM_SCRIM_SELECTOR).is_some());
    let confirm_input = lightbox_view(&window, &cx).read_with(&cx, |view, cx| {
        view.focus_handle_of(FocusTarget::ConfirmInput, cx)
    });
    assert!(
        cx.update(|window, _| confirm_input.is_focused(window)),
        "opening Delete Popover auto-focuses Type \"Yes\" input"
    );

    // Clicking outside (on Next) hits the scrim: closes popover without navigating.
    click_selector(lightbox::NEXT_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none(),
        "outside click on scrim closes Delete Popover"
    );
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "click on Next through scrim must not navigate"
    );

    // Re-open Delete Popover and click `🗑` again: toggles closed.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_some());
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(
        cx.debug_bounds(lightbox::CONFIRM_SELECTOR).is_none(),
        "second click on Delete button toggles popover closed"
    );

    // Re-open Delete Popover, type confirmation word immediately, and submit without
    // draining the executor so deletion is in flight.
    click_selector(lightbox::DELETE_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(cx.update(|window, _| confirm_input.is_focused(window)));
    cx.simulate_input("Yes");
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    click_selector(lightbox::CONFIRM_SUBMIT_ID, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    let deleting = lightbox_view(&window, &cx).read_with(&cx, |view, _| {
        view.session().is_some_and(|s| s.confirm().deleting())
    });
    assert!(deleting, "deletion is in flight");
    click_selector(lightbox::NEXT_ID, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(
        selected_id(&window, &cx),
        Some(1),
        "Next stays locked while deletion is running"
    );

    settle(&fixture, &mut cx);
    assert_eq!(fixture.deletions(), [1]);
    let gallery_focus = window
        .read_with(&cx, |shell, cx| {
            shell.gallery().unwrap().read(cx).grid_focus().clone()
        })
        .unwrap();
    assert!(
        cx.update(|window, _| gallery_focus.is_focused(window)),
        "closing Lightbox after deletion must restore focus to Gallery rather than Shell"
    );
}

/// Regression (Priority 1): collapsed Media group disclosure keeps its label unshrunk and
/// ellipsizes a long UUID inside the trigger row without wrapping or overflowing.
#[gpui::test]
fn collapsed_media_group_disclosure_keeps_label_width_and_truncates_long_uuid(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new();
    let uuid = "12345678-90ab-cdef-1234-567890abcdef".to_owned();
    let uuid_for_query = uuid.clone();
    let uuid_for_details = uuid.clone();
    let root = fixture._media.path().to_path_buf();
    let rows = move || {
        (0..TOTAL)
            .map(|index| {
                let mut row = asset(index);
                if index == 0 {
                    row.media_group_key = Some(uuid_for_query.clone());
                    row.media_group_order = Some(1.0);
                }
                row
            })
            .collect::<Vec<_>>()
    };
    let rows_start = rows.clone();
    fixture.backend.on_start_asset_query(move |_| {
        Ok(StartAssetQueryResult::Ready {
            session_id: 1,
            revision: 1,
            total: TOTAL,
            offset: 0,
            items: rows_start(),
        })
    });
    fixture.backend.on_get_asset_details(move |asset_id| {
        let mut summary = asset(usize::try_from(asset_id - 1).unwrap());
        if asset_id == 1 {
            summary.media_group_key = Some(uuid_for_details.clone());
            summary.media_group_order = Some(1.0);
        }
        let path = root.join(&summary.file_name);
        Ok(Some(AssetDetails {
            summary,
            path: path.to_string_lossy().into_owned(),
            size_bytes: JPEG.len() as i64,
            thumb_path: None,
            tags: vec!["cat".to_owned()],
        }))
    });
    let (_window, mut cx) = open(&fixture, cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    // Assigned asset opens Media group by default; collapse it to inspect the summary row.
    click_selector(lightbox::GROUP_TOGGLE_ID, &mut cx);
    rest(&fixture, &mut cx);
    let sidebar = cx
        .debug_bounds(lightbox::SIDEBAR_SELECTOR)
        .expect("sidebar is drawn");
    let toggle = cx
        .debug_bounds(lightbox::GROUP_TOGGLE_ID)
        .expect("media group disclosure trigger is drawn");
    assert!(
        toggle.right() <= sidebar.right(),
        "collapsed Media group trigger ({toggle:?}) stays inside sidebar ({sidebar:?})"
    );
    assert!(
        f32::from(toggle.size.height) <= 36.0,
        "collapsed Media group trigger stays single-row (got {:?})",
        toggle.size.height
    );
}

/// Regression (gpui-3): in compact `< 640px` 2-row Action Rail mode, the anchored Delete
/// Confirmation popover sits above the top edge of the Action Rail card so it clears Row 1
/// (`[ ‹ 3 / 30 › ]`).
#[gpui::test]
fn compact_delete_popover_clears_action_rail_row_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let (_window, mut cx) = open(&fixture, cx);
    cx.simulate_resize(size(px(560.0), px(500.0)));
    settle(&fixture, &mut cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    click_selector(lightbox::DELETE_ID, &mut cx);
    rest(&fixture, &mut cx);
    let rail = cx
        .debug_bounds(lightbox::RAIL_SELECTOR)
        .expect("compact Action Rail is drawn");
    let confirm = cx
        .debug_bounds(lightbox::CONFIRM_SELECTOR)
        .expect("Delete Popover is drawn");
    assert!(
        confirm.bottom() <= rail.top() - px(7.0),
        "Delete Popover ({confirm:?}) must clear compact Action Rail Row 1 ({rail:?}) by ANCHOR_GAP"
    );
}

/// Regression: in docked mode (`>= 768px`), the Lightbox Inspector sidebar slides out
/// (`110ms ease-in`) and back in (`150ms ease-out`) at full opacity over a fixed `328px`
/// inner panel (zero text reflow), settles to zero idle animation frames, and snaps in
/// `0ms` under reduced motion.
#[gpui::test]
fn docked_sidebar_slides_smoothly_in_and_out_with_fixed_inner_width_and_zero_idle_frames(
    cx: &mut TestAppContext,
) {
    use media_tagger_client::{prefs::MotionPreference, runtime::RuntimeInput};

    let fixture = Fixture::new();
    let (window, mut cx) = open(&fixture, cx);
    let view = lightbox_view(&window, &cx);
    open_tile(&fixture, 0, &mut cx);
    rest(&fixture, &mut cx);

    let open_sidebar = cx
        .debug_bounds(lightbox::SIDEBAR_SELECTOR)
        .expect("open sidebar");
    let open_media = cx
        .debug_bounds(lightbox::MEDIA_COLUMN_SELECTOR)
        .expect("open media");
    assert_eq!(open_sidebar.size.width, px(328.0));

    // Collapse in docked mode -> slides out over 110ms with fixed 328px inner width.
    click_selector(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.executor().advance_clock(Duration::from_millis(55));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));

    let mid_out = cx
        .debug_bounds(lightbox::SIDEBAR_SELECTOR)
        .expect("mid-out sidebar");
    let mid_media = cx
        .debug_bounds(lightbox::MEDIA_COLUMN_SELECTOR)
        .expect("mid-out media");
    assert_eq!(
        mid_out.size.width,
        px(328.0),
        "inner panel stays 328px wide mid-slide so text never wraps"
    );
    assert!(
        mid_out.left() > open_sidebar.left(),
        "sidebar slides right during close ({mid_out:?} vs {open_sidebar:?})"
    );
    assert!(
        mid_media.right() > open_media.right(),
        "media column expands smoothly as sidebar slides out ({mid_media:?} vs {open_media:?})"
    );
    let (mid_opacity, mid_animating) = view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        let mut session = view.session().unwrap().clone();
        (session.sidebar_opacity(now), session.animate(now))
    });
    assert_eq!(mid_opacity, 1.0, "docked sidebar stays at full opacity");
    assert!(mid_animating, "slide is still running at 55ms / 110ms");

    // Past 110ms: sidebar unmounts and animation settles to zero idle frames.
    cx.executor().advance_clock(Duration::from_millis(65));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none());
    let settled_out = view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        let mut session = view.session().unwrap().clone();
        !session.animate(now) && !session.sidebar().occupied(now)
    });
    assert!(settled_out, "docked close settles with zero idle frames");

    // Reopen in docked mode -> slides in over 150ms with fixed 328px inner width.
    click_selector(lightbox::TRIGGER_ID, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.executor().advance_clock(Duration::from_millis(75));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));

    let mid_in = cx
        .debug_bounds(lightbox::SIDEBAR_SELECTOR)
        .expect("mid-in sidebar");
    assert_eq!(mid_in.size.width, px(328.0));
    assert!(
        mid_in.left() > open_sidebar.left(),
        "sidebar is mid-slide at 75ms / 150ms ({mid_in:?} vs {open_sidebar:?})"
    );

    // Past 150ms: back in place, zero idle frames.
    cx.executor().advance_clock(Duration::from_millis(85));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    let reopened = cx
        .debug_bounds(lightbox::SIDEBAR_SELECTOR)
        .expect("reopened sidebar");
    assert_eq!(reopened.left(), open_sidebar.left());
    let settled_in = view.read_with(&cx, |view, cx| {
        let now = view.now(cx);
        let mut session = view.session().unwrap().clone();
        !session.animate(now)
    });
    assert!(settled_in, "docked open settles with zero idle frames");

    // Reduced motion: 0ms snap in both directions.
    let runtime = window
        .read_with(&cx, |shell, _| shell.runtime().clone())
        .expect("shell");
    runtime.update(&mut cx, |rt, cx| {
        rt.send(
            RuntimeInput::SetMotionPreference(MotionPreference::Reduce),
            cx,
        )
    });
    settle(&fixture, &mut cx);
    click_selector(lightbox::SIDEBAR_CLOSE_ID, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(
        cx.debug_bounds(lightbox::SIDEBAR_SELECTOR).is_none(),
        "reduced motion unmounts docked sidebar in 0ms"
    );
    click_selector(lightbox::TRIGGER_ID, &mut cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(
        cx.debug_bounds(lightbox::SIDEBAR_SELECTOR)
            .expect("reduced motion reopened sidebar")
            .left(),
        open_sidebar.left(),
        "reduced motion reopens docked sidebar in 0ms"
    );
}
