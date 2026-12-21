//! Window tests of the first-run onboarding tutorial modal, embedded GIF player,
//! keyboard/focus handling, reduced-motion behavior, Settings → About replay, and E2E
//! control surface facts/targets.

use std::time::Duration;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use media_tagger_client::{
    exec::Executor,
    i18n::Language,
    prefs::{MotionPreference, PrefsStore as _},
    probe::TutorialPlayerFacts,
    runtime::{RuntimeConfig, RuntimeInput, View},
    settings::SettingsSection,
    theme::ThemeName,
    tutorial::TUTORIAL_SLIDES,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::modal,
    views::{
        settings,
        shell::ShellView,
        tutorial::{
            self, dot_id, TUTORIAL_DIALOG_ID, TUTORIAL_FINISH_ID, TUTORIAL_NEXT_ID,
            TUTORIAL_PLAY_ID, TUTORIAL_PREV_ID, TUTORIAL_SKIP_ID, TUTORIAL_SLIDE_DESC_SELECTOR,
            TUTORIAL_SLIDE_TITLE_SELECTOR, TUTORIAL_STAGE_SELECTOR, TUTORIAL_STEP_BADGE_SELECTOR,
        },
    },
    window::{init_application, open_main_window},
};

use crate::support::{bounds, drawn, shell_helpers::settle, shell_helpers::Fixture};

fn next_frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

fn open_with(
    fixture: &Fixture,
    tutorial_completed: bool,
    motion: MotionPreference,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let parts = RuntimeParts {
        config: RuntimeConfig {
            theme: ThemeName::Dark,
            palette: Default::default(),
            language: Language::En,
            motion,
            tutorial_completed,
        },
        backend: fixture.backend.clone(),
        prefs: fixture.prefs.clone(),
        executor: fixture.executor.clone() as std::sync::Arc<dyn Executor>,
    };
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, parts, cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(fixture, &mut cx);
    next_frame(&mut cx);
    (window, cx)
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let center = bounds(selector, cx).center();
    cx.simulate_click(center, Modifiers::none());
    cx.run_until_parked();
    next_frame(cx);
}

#[gpui::test]
fn first_run_opens_tutorial_modal_and_escape_persists_completion(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_with(&fixture, false, MotionPreference::Reduce, cx);

    let open = window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).is_open(cx))
        .unwrap();
    assert!(open, "first launch opens the tutorial modal");
    assert!(drawn(TUTORIAL_STAGE_SELECTOR, &mut cx));
    assert!(drawn(TUTORIAL_STEP_BADGE_SELECTOR, &mut cx));
    assert!(drawn(TUTORIAL_SLIDE_TITLE_SELECTOR, &mut cx));
    assert!(drawn(TUTORIAL_SLIDE_DESC_SELECTOR, &mut cx));
    assert!(drawn(TUTORIAL_SKIP_ID, &mut cx));
    assert!(drawn(TUTORIAL_PREV_ID, &mut cx));
    assert!(drawn(TUTORIAL_NEXT_ID, &mut cx));
    assert!(drawn(modal::HEADER_CLOSE_SELECTOR, &mut cx));
    assert!(drawn(TUTORIAL_PLAY_ID, &mut cx));
    assert!(!drawn(TUTORIAL_FINISH_ID, &mut cx));
    for index in 0..TUTORIAL_SLIDES.len() {
        assert!(drawn(&dot_id(index), &mut cx), "dot {index} drawn");
    }

    // Booting without dismissing must NOT mark tutorial completed.
    assert_eq!(fixture.prefs.load().tutorial_completed, None);

    // Escape closes the modal and persists completion.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    next_frame(&mut cx);

    let open_after = window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).is_open(cx))
        .unwrap();
    assert!(!open_after, "Escape dismisses the tutorial modal");
    assert_eq!(fixture.prefs.load().tutorial_completed, Some(true));
}

#[gpui::test]
fn navigation_dots_arrows_and_disabled_previous_preserve_keyboard_focus(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_with(&fixture, false, MotionPreference::Reduce, cx);

    let slide = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| {
                shell.runtime().read(cx).model().tutorial().slide_index()
            })
            .unwrap()
    };

    assert_eq!(slide(&cx), 0);

    // Click Next -> slide 1.
    click(TUTORIAL_NEXT_ID, &mut cx);
    assert_eq!(slide(&cx), 1);

    // Right arrow -> slide 2.
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    next_frame(&mut cx);
    assert_eq!(slide(&cx), 2);

    // Left arrow -> slide 1.
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    next_frame(&mut cx);
    assert_eq!(slide(&cx), 1);

    // Click Previous -> slide 0 (Previous disables itself; focus stays inside modal so Right still works).
    click(TUTORIAL_PREV_ID, &mut cx);
    assert_eq!(slide(&cx), 0);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    next_frame(&mut cx);
    assert_eq!(
        slide(&cx),
        1,
        "Right arrow keeps working after Previous becomes disabled"
    );

    // Click last step dot -> slide 11 (Skip disappears, Finish replaces Next).
    let last_dot: &'static str = Box::leak(
        dot_id(TUTORIAL_SLIDES.len() - 1)
            .to_string()
            .into_boxed_str(),
    );
    click(last_dot, &mut cx);
    assert_eq!(slide(&cx), TUTORIAL_SLIDES.len() - 1);
    assert!(!drawn(TUTORIAL_SKIP_ID, &mut cx));
    assert!(!drawn(TUTORIAL_NEXT_ID, &mut cx));
    assert!(drawn(TUTORIAL_FINISH_ID, &mut cx));

    // Clicking Finish dismisses and persists completion.
    click(TUTORIAL_FINISH_ID, &mut cx);
    settle(&fixture, &mut cx);
    assert!(!window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).is_open(cx))
        .unwrap());
    assert_eq!(fixture.prefs.load().tutorial_completed, Some(true));
}

#[gpui::test]
fn completed_profile_starts_closed_and_settings_about_replays_tutorial(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_with(&fixture, true, MotionPreference::Reduce, cx);

    assert!(!window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).is_open(cx))
        .unwrap());
    assert!(!drawn(TUTORIAL_DIALOG_ID, &mut cx));

    // Open Settings -> About.
    window
        .read_with(&cx, |shell, _| shell.runtime().clone())
        .unwrap()
        .update(&mut cx, |runtime, cx| {
            runtime.send(RuntimeInput::OpenSettings, cx);
            runtime.send(RuntimeInput::ShowSettingsPage(SettingsSection::About), cx);
        });
    settle(&fixture, &mut cx);
    next_frame(&mut cx);

    assert!(drawn(settings::REPLAY_TUTORIAL_ID, &mut cx));

    // Click Replay tutorial.
    click(settings::REPLAY_TUTORIAL_ID, &mut cx);
    settle(&fixture, &mut cx);
    next_frame(&mut cx);

    let (open, slide, completed) = window
        .read_with(&cx, |shell, cx| {
            let model = shell.runtime().read(cx).model();
            (
                shell.tutorial().read(cx).is_open(cx),
                model.tutorial().slide_index(),
                model.tutorial_completed(),
            )
        })
        .unwrap();
    assert!(open, "Replay button opens tutorial");
    assert_eq!(slide, 0, "Replay always starts at slide 0");
    assert!(completed, "Replay does not reset tutorial_completed");

    // Escape closes only the tutorial modal, keeping Settings open underneath.
    cx.simulate_keystrokes("escape");
    settle(&fixture, &mut cx);
    next_frame(&mut cx);
    let (open_after, view) = window
        .read_with(&cx, |shell, cx| {
            (shell.tutorial().read(cx).is_open(cx), shell.view())
        })
        .unwrap();
    assert!(!open_after);
    assert_eq!(view, View::Settings);
}

#[gpui::test]
fn reduced_motion_starts_paused_and_play_toggle_advances_and_releases_textures(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_with(&fixture, false, MotionPreference::Reduce, cx);

    // Wait for frame 0 background decode.
    cx.background_executor.run_until_parked();
    cx.run_until_parked();
    next_frame(&mut cx);

    let player = window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).player().clone())
        .unwrap();

    assert!(
        !player.read_with(&cx, |p, _| p.is_playing()),
        "reduced motion starts paused"
    );
    assert_eq!(
        player.read_with(&cx, |p, _| p.cached_frames()),
        1,
        "frame 0 decoded as static poster"
    );
    assert_eq!(player.read_with(&cx, |p, _| p.frame_index()), 0);

    // Toggle Play -> resumes decoding and advances frame on fake clock.
    click(TUTORIAL_PLAY_ID, &mut cx);
    assert!(player.read_with(&cx, |p, _| p.is_playing()));
    cx.background_executor.advance_clock(Duration::from_secs(2));
    cx.background_executor.run_until_parked();
    cx.run_until_parked();
    next_frame(&mut cx);

    assert!(
        player.read_with(&cx, |p, _| p.cached_frames()) > 1,
        "resuming playback decodes subsequent GIF frames"
    );

    // Pause again -> stays paused.
    click(TUTORIAL_PLAY_ID, &mut cx);
    assert!(!player.read_with(&cx, |p, _| p.is_playing()));

    // Switching slides retires previous textures and releases them on the next frame.
    click(TUTORIAL_NEXT_ID, &mut cx);
    cx.background_executor.run_until_parked();
    cx.run_until_parked();
    next_frame(&mut cx);
    assert_eq!(
        player.read_with(&cx, |p, _| p.retired_pictures()),
        0,
        "retired textures are dropped on draw"
    );

    // Dismissing releases all frames.
    click(TUTORIAL_SKIP_ID, &mut cx);
    settle(&fixture, &mut cx);
    next_frame(&mut cx);
    assert_eq!(player.read_with(&cx, |p, _| p.cached_frames()), 0);
    assert_eq!(player.read_with(&cx, |p, _| p.retired_pictures()), 0);
}

#[gpui::test]
fn player_facts_and_key_bindings_reflect_open_and_closed_state(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_with(&fixture, false, MotionPreference::Full, cx);

    cx.background_executor.run_until_parked();
    cx.run_until_parked();
    next_frame(&mut cx);

    let facts = window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).player_facts(cx))
        .unwrap();
    assert_eq!(
        facts,
        Some(TutorialPlayerFacts {
            playing: true,
            frame: 0,
        })
    );

    click(TUTORIAL_SKIP_ID, &mut cx);
    settle(&fixture, &mut cx);
    next_frame(&mut cx);
    let facts_closed = window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).player_facts(cx))
        .unwrap();
    assert_eq!(facts_closed, None);

    // Key bindings registry exposes Left/Right for Tutorial.
    assert_eq!(tutorial::key_bindings().len(), 2);
}

#[gpui::test]
fn dismissing_retains_frozen_frame_during_fade_out_and_drops_textures_after(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::empty();
    let (window, mut cx) = open_with(&fixture, false, MotionPreference::Full, cx);

    // Wait for frame 0 background decode and complete modal entrance fade.
    cx.background_executor
        .advance_clock(Duration::from_millis(200));
    cx.background_executor.run_until_parked();
    cx.run_until_parked();
    next_frame(&mut cx);

    let player = window
        .read_with(&cx, |shell, cx| shell.tutorial().read(cx).player().clone())
        .unwrap();
    assert!(player.read_with(&cx, |p, _| p.is_playing()));
    assert!(player.read_with(&cx, |p, _| p.current_frame().is_some()));

    // Dismiss under full motion: modal enters the 110ms fade-out, playback pauses,
    // and the last decoded frame remains available for painting so the stage does not blank.
    click(TUTORIAL_SKIP_ID, &mut cx);
    let (is_open, is_present) = window
        .read_with(&cx, |shell, cx| {
            let view = shell.tutorial().read(cx);
            (view.is_open(cx), view.is_present(cx))
        })
        .unwrap();
    assert!(!is_open, "modal is logically closed immediately on dismiss");
    assert!(is_present, "modal stays present during the 110ms fade-out");
    assert!(
        !player.read_with(&cx, |p, _| p.is_playing()),
        "playback pauses immediately on dismiss"
    );
    assert!(
        player.read_with(&cx, |p, _| p.current_frame().is_some()),
        "frozen frame stays available while the modal fades out"
    );
    assert!(player.read_with(&cx, |p, _| p.cached_frames()) >= 1);

    // Once the 110ms fade-out completes, `TutorialView::render` stops the player and
    // drops all textures from the window atlas.
    cx.background_executor
        .advance_clock(Duration::from_millis(200));
    cx.background_executor.run_until_parked();
    cx.run_until_parked();
    next_frame(&mut cx);

    assert!(
        !window
            .read_with(&cx, |shell, cx| shell.tutorial().read(cx).is_present(cx))
            .unwrap(),
        "modal is no longer present after fade-out"
    );
    assert!(
        player.read_with(&cx, |p, _| p.current_frame().is_none()),
        "frames cleared once modal unmounts"
    );
    assert_eq!(player.read_with(&cx, |p, _| p.cached_frames()), 0);
    assert_eq!(player.read_with(&cx, |p, _| p.retired_pictures()), 0);
}

#[gpui::test]
fn step_dots_stay_centered_and_stationary_across_slide_11_and_slide_12(cx: &mut TestAppContext) {
    let fixture = Fixture::empty();
    let (_window, mut cx) = open_with(&fixture, false, MotionPreference::Reduce, cx);

    let dot_0_id: &'static str = Box::leak(dot_id(0).to_string().into_boxed_str());
    let dot_10_id: &'static str = Box::leak(dot_id(10).to_string().into_boxed_str());
    let dot_11_id: &'static str = Box::leak(dot_id(11).to_string().into_boxed_str());

    let dot_0_slide_1 = bounds(dot_0_id, &mut cx);

    // Jump to Slide 11 (index 10).
    click(dot_10_id, &mut cx);
    let stage_11 = bounds(TUTORIAL_STAGE_SELECTOR, &mut cx);
    let dot_0_slide_11 = bounds(dot_0_id, &mut cx);
    let dot_11_slide_11 = bounds(dot_11_id, &mut cx);
    let dots_center_11 =
        (f32::from(dot_0_slide_11.left()) + f32::from(dot_11_slide_11.right())) / 2.0;

    // Step Right to Slide 12 (index 11 — Skip disappears, Next becomes Get started).
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    next_frame(&mut cx);
    assert!(!drawn(TUTORIAL_SKIP_ID, &mut cx));
    assert!(drawn(TUTORIAL_FINISH_ID, &mut cx));

    let stage_12 = bounds(TUTORIAL_STAGE_SELECTOR, &mut cx);
    let dot_0_slide_12 = bounds(dot_0_id, &mut cx);
    let dot_11_slide_12 = bounds(dot_11_id, &mut cx);
    let dots_center_12 =
        (f32::from(dot_0_slide_12.left()) + f32::from(dot_11_slide_12.right())) / 2.0;

    assert_eq!(
        f32::from(dot_0_slide_11.origin.x),
        f32::from(dot_0_slide_12.origin.x),
        "tutorial-dot-0 x-position must not shift between slide 11 and slide 12"
    );
    assert_eq!(
        f32::from(dot_0_slide_1.origin.x),
        f32::from(dot_0_slide_12.origin.x),
        "tutorial-dot-0 x-position stays identical from slide 1 to slide 12"
    );
    assert!(
        (dots_center_11 - f32::from(stage_11.center().x)).abs() <= 1.0,
        "dots strip is centered on slide 11 ({dots_center_11} vs {})",
        f32::from(stage_11.center().x)
    );
    assert!(
        (dots_center_12 - f32::from(stage_12.center().x)).abs() <= 1.0,
        "dots strip is centered on slide 12 ({dots_center_12} vs {})",
        f32::from(stage_12.center().x)
    );
}
