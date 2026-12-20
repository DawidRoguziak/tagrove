//! The animations of the window (epic E20) on GPUI's test platform: the clock, the
//! frames a view draws, the textures that leave the atlas and the budget.

use crate::support::{command, frame, JPEG};
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{
    canvas, div, point, prelude::*, px, size, Context, Corners, Entity, Modifiers, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, Window, WindowHandle,
};
use media_tagger_client::{
    backend::{FakeBackend, ThumbnailImage, ThumbnailReply},
    exec::{Executor, ManualExecutor},
    i18n::Language,
    lightbox::LightboxCommand,
    overlay::Phase,
    prefs::MemoryPrefsStore,
    runtime::{RuntimeConfig, RuntimeInput},
    theme::ThemeName,
};
use media_tagger_core::models::{
    AssetDetails, AssetQueryPageResult, AssetQueryPositionResult, AssetQuerySectionsResult,
    AssetSummary, ScanRoot, StartAssetQueryResult,
};
use media_tagger_gpui::{
    animations::{Animations, Owner, TileAnimation},
    media::animation::Fit,
    profile,
    runtime::{Runtime, RuntimeParts},
    views::{
        gallery,
        lightbox::{self, LightboxView},
        shell::ShellView,
    },
    window::{init_application, main_window_options, open_main_window},
};

/// Draws the lightbox's animation, as the stage does, and tells the animations that
/// the window drew.
struct Stage {
    animations: Entity<Animations>,
    media_frames: usize,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self
            .animations
            .update(cx, |animations, cx| animations.drawn(window, cx))
        {
            self.media_frames += 1;
        }
        let frame = self.animations.read(cx).frame(Owner::Lightbox);
        div().size_full().child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if let Some(frame) = &frame {
                        window
                            .paint_image(
                                bounds,
                                bounds,
                                Corners::default(),
                                frame.picture.clone(),
                                frame.index,
                                false,
                            )
                            .unwrap();
                    }
                },
            )
            .size_full(),
        )
    }
}

/// A GIF of 4 x 4 pixels with one plain frame per entry of `colors`, 100 ms each,
/// looping forever, written to a fresh directory.
fn gif_file(colors: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let palette = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [9, 9, 9]].concat();
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, 4, 4, &palette).unwrap();
        encoder.set_repeat(gif::Repeat::Infinite).unwrap();
        for color in colors {
            let frame = gif::Frame {
                width: 4,
                height: 4,
                delay: 10,
                buffer: Cow::Owned(vec![*color; 16]),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
    }
    let media = tempfile::tempdir().unwrap();
    let path = media.path().join("animation.gif");
    std::fs::write(&path, bytes).unwrap();
    (media, path)
}

fn open(
    budget: usize,
    cx: &mut TestAppContext,
) -> (Entity<Stage>, Entity<Animations>, VisualTestContext) {
    let animations = cx.new(|cx| Animations::with_budget(budget, cx));
    let window = cx.add_window({
        let animations = animations.clone();
        move |_, cx| {
            cx.observe(&animations, |_, _, cx| cx.notify()).detach();
            Stage {
                animations,
                media_frames: 0,
            }
        }
    });
    let stage = window.root(cx).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| {
        window.resize(size(px(64.), px(64.)));
    });
    (stage, animations, cx)
}

fn shown(animations: &Entity<Animations>, cx: &VisualTestContext) -> Option<usize> {
    animations.read_with(cx, |animations, _| animations.frame_index(Owner::Lightbox))
}

#[gpui::test]
fn the_lightbox_draws_the_next_frame_after_its_delay(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1, 2]);
    let (stage, animations, mut cx) = open(1024 * 1024, cx);
    animations.update(&mut cx, |animations, cx| {
        animations.play(Owner::Lightbox, &path, (64, 64), Fit::Contain, cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    assert_eq!(shown(&animations, &cx), Some(0), "the first frame at once");

    cx.executor().advance_clock(Duration::from_millis(60));
    frame(&mut cx);
    assert_eq!(shown(&animations, &cx), Some(0), "it stays 100 ms");

    cx.executor().advance_clock(Duration::from_millis(50));
    frame(&mut cx);
    assert_eq!(shown(&animations, &cx), Some(1));
    cx.executor().advance_clock(Duration::from_millis(100));
    frame(&mut cx);
    cx.executor().advance_clock(Duration::from_millis(100));
    frame(&mut cx);
    assert_eq!(shown(&animations, &cx), Some(0), "it loops");
    assert!(stage.read_with(&cx, |stage, _| stage.media_frames) >= 3);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 1);
        assert_eq!(
            animations.pictures(),
            3,
            "the whole cycle keeps the pictures of its frames, nothing copied"
        );
        assert_eq!(
            animations.retired_pictures(),
            0,
            "no texture was made again"
        );
    });
}

#[gpui::test]
fn a_streamed_animation_frees_the_textures_of_frames_it_has_shown(cx: &mut TestAppContext) {
    // One frame of 4 x 4 pixels with its border is 144 bytes: the budget holds three,
    // so the cycle of five is streamed.
    let (_media, path) = gif_file(&[0, 1, 2, 0, 1]);
    let (_stage, animations, mut cx) = open(3 * 144, cx);
    animations.update(&mut cx, |animations, cx| {
        animations.play(Owner::Lightbox, &path, (64, 64), Fit::Contain, cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    for step in 1..12 {
        cx.executor().advance_clock(Duration::from_millis(100));
        frame(&mut cx);
        animations.read_with(&cx, |animations, _| {
            assert!(
                animations.frame_bytes() <= animations.budget(),
                "step {step}"
            );
            assert!(animations.pictures() <= 3, "step {step}");
            assert_eq!(animations.retired_pictures(), 0, "step {step}");
        });
        assert_eq!(shown(&animations, &cx), Some(step % 5), "step {step}");
    }
}

#[gpui::test]
fn a_stopped_animation_leaves_no_timer_and_no_texture(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1]);
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    animations.update(&mut cx, |animations, cx| {
        animations.play(Owner::Lightbox, &path, (64, 64), Fit::Contain, cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    assert!(animations.read_with(&cx, |animations, _| animations.has_timer()));
    animations.update(&mut cx, |animations, cx| {
        animations.stop(Owner::Lightbox, cx)
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert!(!animations.has_timer());
        assert_eq!(animations.pictures(), 0);
        assert_eq!(animations.retired_pictures(), 0);
        assert_eq!(animations.frame_bytes(), 0);
    });
}

#[gpui::test]
fn tiles_out_of_view_or_under_the_lightbox_decode_nothing(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1]);
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    let tile = TileAnimation {
        asset_id: 7,
        version: String::new(),
        path,
        area: (32, 32),
    };
    animations.update(&mut cx, |animations, cx| {
        animations.set_covered(true, cx);
        animations.sync_tiles(vec![tile.clone()], cx);
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.decoding(), 0);
        assert_eq!(animations.pictures(), 0, "covered: nothing decoded");
    });
    animations.update(&mut cx, |animations, cx| animations.set_covered(false, cx));
    frame(&mut cx);
    frame(&mut cx);
    assert!(animations.read_with(&cx, |animations, _| animations
        .frame(Owner::Tile(7))
        .is_some()));
    // Scrolled out of view: it pauses and keeps its frames for later.
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(Vec::new(), cx)
    });
    cx.executor().advance_clock(Duration::from_millis(500));
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 0);
        assert!(!animations.has_timer());
        assert_eq!(animations.decoding(), 0);
    });
}

// ----- The engine on its own: what the client's rules make of real files -----

/// A GIF of 4 x 4 pixels with one plain frame per entry of `colors`, each `delay`
/// hundredths of a second, played as `repeat` says.
fn gif_bytes(colors: &[u8], delay: u16, repeat: gif::Repeat) -> Vec<u8> {
    let palette = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [9, 9, 9]].concat();
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, 4, 4, &palette).unwrap();
        encoder.set_repeat(repeat).unwrap();
        for color in colors {
            encoder
                .write_frame(&gif::Frame {
                    width: 4,
                    height: 4,
                    delay,
                    buffer: Cow::Owned(vec![*color; 16]),
                    ..gif::Frame::default()
                })
                .unwrap();
        }
    }
    bytes
}

/// An APNG of 4 x 4 pixels, one plain frame per colour, 100 ms each, looping forever.
fn apng_bytes(colors: &[[u8; 4]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 4, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(colors.len() as u32, 0).unwrap();
        encoder.set_frame_delay(1, 10).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for color in colors {
            writer.write_image_data(&color.repeat(16)).unwrap();
        }
        writer.finish().unwrap();
    }
    bytes
}

/// An animated WebP of 2 x 2 pixels, one lossless frame per colour, 100 ms each,
/// looping forever.
fn webp_bytes(colors: &[[u8; 4]]) -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    let mut vp8x = vec![0x02 | 0x10, 0, 0, 0];
    vp8x.extend_from_slice(&[1, 0, 0, 1, 0, 0]);
    body.extend_from_slice(b"VP8X");
    body.extend_from_slice(&(vp8x.len() as u32).to_le_bytes());
    body.extend(vp8x);
    body.extend_from_slice(b"ANIM");
    body.extend_from_slice(&6u32.to_le_bytes());
    body.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    for color in colors {
        let mut still = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut still)
            .encode(&color.repeat(4), 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        let mut frame = vec![0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 100, 0, 0, 0];
        frame.extend_from_slice(&still[12..]);
        if frame.len() % 2 == 1 {
            frame.push(0);
        }
        body.extend_from_slice(b"ANMF");
        body.extend_from_slice(&(frame.len() as u32).to_le_bytes());
        body.extend(frame);
    }
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend(body);
    bytes
}

const COLORS: [[u8; 4]; 3] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];

fn written(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let media = tempfile::tempdir().unwrap();
    let path = media.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    (media, path)
}

fn play(animations: &Entity<Animations>, path: &Path, cx: &mut VisualTestContext) {
    animations.update(cx, |animations, cx| {
        animations.play(Owner::Lightbox, path, (64, 64), Fit::Contain, cx)
    });
}

fn step(millis: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    frame(cx);
}

/// A window whose view never draws an animation: as a minimised window, it calls
/// no `Animations::drawn` by itself.
struct Quiet;

impl Render for Quiet {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Epic E20, "Zegar": the clock is woken again only after the window has drawn the
/// frame it moved to, so a window that draws nothing (a minimised one) stops it.
#[gpui::test]
fn a_window_that_draws_nothing_stops_the_clock_with_it(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1, 2]);
    let animations = cx.new(|cx| Animations::with_budget(1024 * 1024, cx));
    let window = cx.add_window(|_, _| Quiet);
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    play(&animations, &path, &mut cx);
    cx.run_until_parked();
    assert_eq!(shown(&animations, &cx), Some(0), "the first frame at once");
    assert!(
        !animations.read_with(&cx, |animations, _| animations.has_timer()),
        "no wake before the window has drawn frame 0"
    );
    cx.executor().advance_clock(Duration::from_millis(1000));
    cx.run_until_parked();
    assert_eq!(
        shown(&animations, &cx),
        Some(0),
        "nothing drawn, nothing moves"
    );

    // The window draws again.
    cx.update(|window, cx| {
        animations.update(cx, |animations, cx| animations.drawn(window, cx));
    });
    cx.run_until_parked();
    // Frame 1 was due 900 ms ago: the clock goes on from the frame due now (frame 10
    // of the sequence, frame 1 of its play), and waits for the window again.
    assert_eq!(shown(&animations, &cx), Some(1), "the clock goes on");
    assert!(!animations.read_with(&cx, |animations, _| animations.has_timer()));
}

/// Epic E20, "Pauza": a paused animation keeps its frame and no timer; playing it
/// again goes on with what its frame had left.
#[gpui::test]
fn a_paused_animation_keeps_its_frame_and_resumes_with_what_it_had_left(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1, 2]);
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    play(&animations, &path, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    step(100, &mut cx);
    assert_eq!(shown(&animations, &cx), Some(1));
    step(40, &mut cx);

    animations.update(&mut cx, |animations, cx| {
        animations.pause(Owner::Lightbox, cx)
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 0);
        assert!(!animations.has_timer());
        assert!(
            animations.frame(Owner::Lightbox).is_some(),
            "its frame stays drawn"
        );
    });
    step(1000, &mut cx);
    assert_eq!(shown(&animations, &cx), Some(1), "paused");

    play(&animations, &path, &mut cx);
    frame(&mut cx);
    step(50, &mut cx);
    assert_eq!(
        shown(&animations, &cx),
        Some(1),
        "60 ms were left of frame 1"
    );
    step(20, &mut cx);
    assert_eq!(shown(&animations, &cx), Some(2));
}

/// Epic E20, "Pauza": a new activation, also A→B→A, starts from frame 0.
#[gpui::test]
fn another_file_and_the_first_again_start_from_their_first_frames(cx: &mut TestAppContext) {
    let (_a, first) = gif_file(&[0, 1, 2]);
    let (_b, second) = written("second.gif", &gif_bytes(&[2, 1], 10, gif::Repeat::Infinite));
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    play(&animations, &first, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    step(100, &mut cx);
    assert_eq!(shown(&animations, &cx), Some(1));

    play(&animations, &second, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    assert_eq!(shown(&animations, &cx), Some(0), "B from its first frame");
    step(100, &mut cx);
    assert_eq!(shown(&animations, &cx), Some(1));

    play(&animations, &first, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    assert_eq!(
        shown(&animations, &cx),
        Some(0),
        "A again from its first frame"
    );
    step(100, &mut cx);
    assert_eq!(shown(&animations, &cx), Some(1));
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 1);
        assert_eq!(
            animations.retired_pictures(),
            0,
            "B's frames left the atlas with the next frame drawn"
        );
    });
}

/// Epic E20, "Zegar": the loop count of the file (here NETSCAPE2.0 with one
/// repetition: two plays), after which the last frame stays and nothing wakes.
#[gpui::test]
fn a_counted_gif_rests_on_its_last_frame(cx: &mut TestAppContext) {
    let (_media, path) = written("twice.gif", &gif_bytes(&[0, 1], 10, gif::Repeat::Finite(1)));
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    play(&animations, &path, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    let mut seen = vec![shown(&animations, &cx)];
    for _ in 0..6 {
        step(100, &mut cx);
        seen.push(shown(&animations, &cx));
    }
    assert_eq!(
        seen,
        [
            Some(0),
            Some(1),
            Some(0),
            Some(1),
            Some(1),
            Some(1),
            Some(1)
        ]
    );
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 0, "over");
        assert!(!animations.has_timer());
        assert!(
            animations.frame(Owner::Lightbox).is_some(),
            "the last frame stays"
        );
    });
}

/// Epic E20, "Testy i sprawdzenia" (truncated data): a GIF that breaks off plays the
/// frames before the break, as a browser does.
#[gpui::test]
fn a_gif_that_breaks_off_plays_the_frames_before_the_break(cx: &mut TestAppContext) {
    let mut bytes = gif_bytes(&[0, 1, 2], 10, gif::Repeat::Infinite);
    bytes.truncate(bytes.len() - 6);
    let (_media, path) = written("broken.gif", &bytes);
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    play(&animations, &path, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    let mut seen = vec![shown(&animations, &cx)];
    for _ in 0..3 {
        step(100, &mut cx);
        seen.push(shown(&animations, &cx));
    }
    assert_eq!(seen, [Some(0), Some(1), Some(0), Some(1)]);
}

/// Epic E20, "Lightbox": a file of one frame, or one that is no animation, plays
/// nothing: the owner keeps the picture it has, and no timer or frame is left.
#[gpui::test]
fn a_still_or_broken_file_plays_nothing(cx: &mut TestAppContext) {
    let (_one, one) = written("one.gif", &gif_bytes(&[1], 10, gif::Repeat::Infinite));
    let (_bad, bad) = written("bad.gif", b"GIF89a, and nothing after it");
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    for path in [&one, &bad] {
        play(&animations, path, &mut cx);
        frame(&mut cx);
        frame(&mut cx);
        step(200, &mut cx);
        animations.read_with(&cx, |animations, _| {
            assert!(animations.frame(Owner::Lightbox).is_none(), "{path:?}");
            assert_eq!(animations.playing(), 0, "{path:?}");
            assert!(!animations.has_timer(), "{path:?}");
            assert_eq!(animations.frame_bytes(), 0, "{path:?}");
            assert_eq!(animations.decoding(), 0, "{path:?}");
        });
    }
}

/// Epic E20, "Kryteria akceptacji": an animated WebP and an APNG play as a GIF does.
#[gpui::test]
fn an_animated_webp_and_an_apng_play_their_frames(cx: &mut TestAppContext) {
    let (_webp, webp) = written("animated.webp", &webp_bytes(&COLORS));
    let (_apng, apng) = written("animated.png", &apng_bytes(&COLORS));
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    for path in [&webp, &apng] {
        play(&animations, path, &mut cx);
        frame(&mut cx);
        frame(&mut cx);
        let mut seen = vec![shown(&animations, &cx)];
        for _ in 0..3 {
            step(100, &mut cx);
            seen.push(shown(&animations, &cx));
        }
        assert_eq!(seen, [Some(0), Some(1), Some(2), Some(0)], "{path:?}");
    }
}

/// Epic E20, "Część B": a tile that left the view keeps its frames in the budget
/// until another animation needs their room; the budget never goes over its limit,
/// and the tile that comes back starts from its first frame.
#[gpui::test]
fn a_tile_out_of_view_keeps_its_frames_until_another_animation_needs_them(cx: &mut TestAppContext) {
    // Two frames of 4 x 4 pixels with their border: 2 x 144 bytes, the whole budget.
    let (_media, path) = gif_file(&[0, 1]);
    let (_stage, animations, mut cx) = open(2 * 144, cx);
    let tile = |asset_id| TileAnimation {
        asset_id,
        version: String::new(),
        path: path.clone(),
        area: (32, 32),
    };
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    assert!(animations.read_with(&cx, |animations, _| animations
        .frame(Owner::Tile(7))
        .is_some()));
    assert_eq!(
        animations.read_with(&cx, |animations, _| animations.frame_bytes()),
        2 * 144
    );

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(Vec::new(), cx)
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 0);
        assert_eq!(animations.frame_bytes(), 2 * 144, "its frames stay");
    });

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(8)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert!(animations.frame_bytes() <= animations.budget());
        assert!(animations.frame(Owner::Tile(8)).is_some());
        assert!(
            animations.frame(Owner::Tile(7)).is_none(),
            "its room was given"
        );
    });
    step(100, &mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.frame_index(Owner::Tile(8)), Some(1));
        assert!(animations.frame_bytes() <= animations.budget());
        assert_eq!(
            animations.retired_pictures(),
            0,
            "the given frames left the atlas with the next frame drawn"
        );
    });

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.frame_index(Owner::Tile(7)), Some(0));
        assert!(animations.frame_bytes() <= animations.budget());
    });
}

/// A tile that leaves the view while its frame is being decoded: the frame that comes
/// back is charged as one of an animation that does not play, so it is given to
/// another animation that needs the room, and the paused tile's clock stays stopped.
#[gpui::test]
fn a_frame_decoded_after_its_tile_left_the_view_can_be_given_away(cx: &mut TestAppContext) {
    // Two frames of 4 x 4 pixels with their border: 2 x 144 bytes, the whole budget.
    let (_media, path) = gif_file(&[0, 1]);
    let (_stage, animations, mut cx) = open(2 * 144, cx);
    let tile = |asset_id| TileAnimation {
        asset_id,
        version: String::new(),
        path: path.clone(),
        area: (32, 32),
    };
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7)], cx);
        assert_eq!(animations.decoding(), 1, "its first frame is being decoded");
        animations.sync_tiles(Vec::new(), cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.decoding(), 0);
        assert_eq!(animations.frame_bytes(), 144, "the frame that came back");
        assert_eq!(animations.playing(), 0);
        assert!(!animations.has_timer(), "its clock stays stopped");
    });

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(8)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    step(100, &mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(
            animations.frame_index(Owner::Tile(8)),
            Some(1),
            "the second frame took the paused tile's room"
        );
        assert!(
            animations.frame(Owner::Tile(7)).is_none(),
            "its room was given"
        );
        assert!(animations.frame_bytes() <= animations.budget());
    });
}

/// A tile whose GIF has one frame, or is broken, keeps no animation once it left the
/// view, and its file is not opened again when it comes back.
#[gpui::test]
fn a_still_tile_out_of_view_keeps_no_animation_and_is_not_opened_again(cx: &mut TestAppContext) {
    let (_one, one) = written("one.gif", &gif_bytes(&[1], 10, gif::Repeat::Infinite));
    let (_bad, bad) = written("bad.gif", b"GIF89a, and nothing after it");
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    let tiles = vec![
        TileAnimation {
            asset_id: 7,
            version: String::new(),
            path: one.clone(),
            area: (32, 32),
        },
        TileAnimation {
            asset_id: 8,
            version: String::new(),
            path: bad,
            area: (32, 32),
        },
    ];
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(tiles.clone(), cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.players(), 2, "kept while in view");
        assert_eq!(animations.decoding(), 0);
    });

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(Vec::new(), cx)
    });
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.players(), 0, "nothing kept out of view");
        assert_eq!(animations.settled_tiles(), 2);
    });

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(tiles.clone(), cx);
        assert_eq!(animations.decoding(), 0, "not opened again");
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.players(), 0);
        assert!(animations.frame(Owner::Tile(7)).is_none());
        assert!(animations.frame(Owner::Tile(8)).is_none());
    });

    // Another file at the tile: it is opened.
    let (_two, two) = written("two.gif", &gif_bytes(&[0, 1], 10, gif::Repeat::Infinite));
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(
            vec![TileAnimation {
                asset_id: 7,
                version: String::new(),
                path: two,
                area: (32, 32),
            }],
            cx,
        );
        assert_eq!(animations.decoding(), 1, "another path is opened");
    });
    frame(&mut cx);
    frame(&mut cx);
    assert!(animations.read_with(&cx, |animations, _| animations
        .frame(Owner::Tile(7))
        .is_some()));
}

/// A file rewritten at the same path comes with a new `thumb_version`: a tile that
/// kept the whole cycle of the old file starts again from the new one, and a tile
/// whose old file was still is opened again.
#[gpui::test]
fn a_tile_whose_file_changed_version_reads_the_file_again(cx: &mut TestAppContext) {
    let (_media, path) = written(
        "rewritten.gif",
        &gif_bytes(&[0, 1], 10, gif::Repeat::Infinite),
    );
    let (_still, still) = written("still.gif", &gif_bytes(&[2], 10, gif::Repeat::Infinite));
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    let tile = |asset_id: i64, path: &Path, version: &str| TileAnimation {
        asset_id,
        version: version.to_owned(),
        path: path.to_owned(),
        area: (32, 32),
    };
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7, &path, "a"), tile(8, &still, "a")], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_millis(100));
        frame(&mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.modes(), (1, 0), "the whole cycle is kept");
        assert_eq!(animations.pictures(), 2);
        assert_eq!(animations.decoding(), 0, "the cycle needs the file no more");
    });
    // Tile 8 leaves the view: its still file is remembered with its version.
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7, &path, "a")], cx)
    });
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.settled_tiles(), 1)
    });

    // Both files are rewritten at the same paths; the same version opens nothing.
    std::fs::write(&path, gif_bytes(&[0, 1, 2], 10, gif::Repeat::Infinite)).unwrap();
    std::fs::write(&still, gif_bytes(&[0, 1], 10, gif::Repeat::Infinite)).unwrap();
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7, &path, "a"), tile(8, &still, "a")], cx);
        assert_eq!(
            animations.decoding(),
            0,
            "the same version is not read again"
        );
    });

    // A rescan gave both a new version: both files are read again.
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7, &path, "b"), tile(8, &still, "b")], cx);
        assert_eq!(
            animations.decoding(),
            2,
            "a new version is read from the file"
        );
        assert_eq!(animations.settled_tiles(), 0);
    });
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..4 {
        cx.executor().advance_clock(Duration::from_millis(100));
        frame(&mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.modes(), (2, 0), "both play their new files");
        assert_eq!(animations.pictures(), 5, "three frames and two");
        assert!(
            animations.frame(Owner::Tile(8)).is_some(),
            "the still file animates now"
        );
    });
}

/// A tile that leaves the view before its first frame was decoded keeps no animation:
/// only the decodes that run when it leaves come back to one, and a paused tile whose
/// decode ends without a frame is remembered as still or broken, so that scrolling
/// past many animations leaves nothing behind.
#[gpui::test]
fn tiles_that_leave_the_view_before_their_first_frame_keep_nothing(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1]);
    let (_bad, bad) = written("bad.gif", b"GIF89a, and nothing after it");
    let (_stage, animations, mut cx) = open(1024 * 1024, cx);
    let tiles: Vec<TileAnimation> = (1..=24)
        .map(|asset_id| TileAnimation {
            asset_id,
            version: String::new(),
            path: if asset_id == 1 {
                bad.clone()
            } else {
                path.clone()
            },
            area: (32, 32),
        })
        .collect();
    let running = animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(tiles.clone(), cx);
        let running = animations.decoding();
        assert!(running < tiles.len(), "only a few decodes run at once");
        animations.sync_tiles(Vec::new(), cx);
        assert_eq!(
            animations.players(),
            running,
            "the tiles whose decode had not started are gone"
        );
        running
    });
    frame(&mut cx);
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.decoding(), 0);
        assert_eq!(
            animations.settled_tiles(),
            1,
            "the broken file is remembered"
        );
        assert_eq!(
            animations.players(),
            running - 1,
            "the paused tiles whose first frame came back keep it"
        );
        assert!(animations.frame_bytes() <= animations.budget());
    });
}

/// Epic E20, "Kryteria akceptacji" (none frozen): a whole cycle kept while few
/// animations played becomes a stream once more play and a frame finds no room, so
/// the tiles that came into view meanwhile play too.
#[gpui::test]
fn a_whole_cycle_over_its_share_streams_when_more_animations_play(cx: &mut TestAppContext) {
    // Six frames of 144 bytes: alone, the cycle (864 bytes) fits the budget of ten
    // frames; three tiles have a share of 480 bytes each.
    let (_media, path) = gif_file(&[0, 1, 2, 0, 1, 2]);
    let (_stage, animations, mut cx) = open(10 * 144, cx);
    let tile = |asset_id| TileAnimation {
        asset_id,
        version: String::new(),
        path: path.clone(),
        area: (32, 32),
    };
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..7 {
        step(100, &mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.modes(), (1, 0), "alone it keeps its whole cycle");
        assert_eq!(animations.frame_bytes(), 6 * 144);
    });

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7), tile(8), tile(9)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    let owners = [Owner::Tile(7), Owner::Tile(8), Owner::Tile(9)];
    let mut seen: Vec<Vec<Option<usize>>> = vec![Vec::new(); 3];
    for _ in 0..24 {
        step(100, &mut cx);
        animations.read_with(&cx, |animations, _| {
            assert!(animations.frame_bytes() <= animations.budget());
            for (seen, owner) in seen.iter_mut().zip(owners) {
                seen.push(animations.frame_index(owner));
            }
        });
    }
    for (seen, owner) in seen.iter().zip(owners) {
        let last: Vec<Option<usize>> = seen[seen.len() - 6..].to_vec();
        let mut frames: Vec<usize> = last
            .iter()
            .map(|index| index.expect("it shows a frame"))
            .collect();
        frames.sort_unstable();
        assert_eq!(frames, [0, 1, 2, 3, 4, 5], "{owner:?} plays: {seen:?}");
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.modes(), (0, 3), "every one streams");
        assert_eq!(animations.playing(), 3);
    });
}

/// A still or broken GIF in view takes no share of the budget: the animation beside
/// it keeps its whole cycle, as it would alone, instead of decoding it again on every
/// play.
#[gpui::test]
fn still_and_broken_tiles_take_no_share_of_the_budget(cx: &mut TestAppContext) {
    // Six frames of 144 bytes: the cycle (864 bytes) fits the budget of ten frames,
    // but not a third of it.
    let (_media, path) = gif_file(&[0, 1, 2, 0, 1, 2]);
    let (_one, one) = written("one.gif", &gif_bytes(&[1], 10, gif::Repeat::Infinite));
    let (_bad, bad) = written("bad.gif", b"GIF89a, and nothing after it");
    let (_stage, animations, mut cx) = open(10 * 144, cx);
    let still = vec![
        TileAnimation {
            asset_id: 7,
            version: String::new(),
            path: one,
            area: (32, 32),
        },
        TileAnimation {
            asset_id: 8,
            version: String::new(),
            path: bad,
            area: (32, 32),
        },
    ];
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(still.clone(), cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.players(), 2, "kept while in view");
        assert_eq!(animations.playing(), 0);
    });

    let mut tiles = still;
    tiles.push(TileAnimation {
        asset_id: 9,
        version: String::new(),
        path,
        area: (32, 32),
    });
    animations.update(&mut cx, |animations, cx| animations.sync_tiles(tiles, cx));
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..7 {
        step(100, &mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 1);
        assert_eq!(animations.modes(), (1, 0), "it keeps its whole cycle");
        assert_eq!(animations.frame_bytes(), 6 * 144);
    });
}

/// The tiles' decoders hold their canvases outside the frame budget, so they have a
/// cap of their own: a tile whose decoder finds no room shows its thumbnail, and
/// tries again once it has left the view and comes back.
#[gpui::test]
fn a_tile_whose_decoder_finds_no_room_shows_its_thumbnail(cx: &mut TestAppContext) {
    // Six frames of a 4 x 4 canvas: a decoder holds 128 bytes. The frame budget of
    // ten frames makes three tiles stream, so they keep their decoders; two fit.
    let (_media, path) = gif_file(&[0, 1, 2, 0, 1, 2]);
    let animations = cx.new(|cx| Animations::with_budgets(10 * 144, 2 * 128, cx));
    let window = cx.add_window({
        let animations = animations.clone();
        move |_, cx| {
            cx.observe(&animations, |_, _, cx| cx.notify()).detach();
            Stage {
                animations,
                media_frames: 0,
            }
        }
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let tile = |asset_id| TileAnimation {
        asset_id,
        version: String::new(),
        path: path.clone(),
        area: (32, 32),
    };
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(vec![tile(7), tile(8), tile(9)], cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..12 {
        step(100, &mut cx);
        animations.read_with(&cx, |animations, _| {
            assert!(animations.tile_decoder_bytes() <= 2 * 128);
        });
    }
    let showing = |cx: &VisualTestContext| {
        animations.read_with(cx, |animations, _| {
            [7, 8, 9].map(|asset_id| animations.frame(Owner::Tile(asset_id)).is_some())
        })
    };
    let shown = showing(&cx);
    assert_eq!(
        shown.iter().filter(|shows| **shows).count(),
        2,
        "two tiles play, one shows its thumbnail: {shown:?}"
    );
    let declined = [7, 8, 9][shown.iter().position(|shows| !shows).unwrap()];
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 2);
        assert_eq!(animations.modes(), (0, 2), "the two stream");
    });

    // One that played leaves the view; the declined one leaves and comes back.
    let gone = [7, 8, 9]
        .into_iter()
        .find(|asset_id| *asset_id != declined)
        .unwrap();
    let staying: Vec<i64> = [7, 8, 9]
        .into_iter()
        .filter(|asset_id| *asset_id != declined && *asset_id != gone)
        .collect();
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(staying.iter().map(|asset_id| tile(*asset_id)).collect(), cx)
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(
            animations.settled_tiles(),
            0,
            "the declined file is not settled"
        );
    });
    let mut back: Vec<TileAnimation> = staying.iter().map(|asset_id| tile(*asset_id)).collect();
    back.push(tile(declined));
    animations.update(&mut cx, |animations, cx| animations.sync_tiles(back, cx));
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..3 {
        step(100, &mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert!(
            animations.frame(Owner::Tile(declined)).is_some(),
            "it plays once a decoder has room"
        );
        assert_eq!(animations.playing(), 2);
        assert!(animations.tile_decoder_bytes() <= 2 * 128);
    });
}

/// A GIF that breaks off and streams goes back to its first frame at the break, as
/// one that keeps its whole cycle does.
#[gpui::test]
fn a_streamed_gif_that_breaks_off_loops_the_frames_before_the_break(cx: &mut TestAppContext) {
    let mut bytes = gif_bytes(&[0, 1, 2, 0, 1], 10, gif::Repeat::Infinite);
    bytes.truncate(bytes.len() - 6);
    let (_media, path) = written("broken.gif", &bytes);
    // A budget of three frames: the four frames before the break stream.
    let (_stage, animations, mut cx) = open(3 * 144, cx);
    play(&animations, &path, &mut cx);
    frame(&mut cx);
    frame(&mut cx);
    let mut seen = vec![shown(&animations, &cx)];
    for _ in 0..9 {
        step(100, &mut cx);
        seen.push(shown(&animations, &cx));
    }
    assert_eq!(seen, [0, 1, 2, 3, 0, 1, 2, 3, 0, 1].map(Some), "it loops");
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.modes(), (0, 1));
        assert_eq!(animations.playing(), 1);
    });
}

/// A GIF of `side` x `side` pixels with one plain frame per entry of `colors`.
fn gif_of_side(side: u16, colors: &[u8], delay: u16, repeat: gif::Repeat) -> Vec<u8> {
    let palette = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [9, 9, 9]].concat();
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, side, side, &palette).unwrap();
        encoder.set_repeat(repeat).unwrap();
        for color in colors {
            encoder
                .write_frame(&gif::Frame {
                    width: side,
                    height: side,
                    delay,
                    buffer: Cow::Owned(vec![*color; usize::from(side) * usize::from(side)]),
                    ..gif::Frame::default()
                })
                .unwrap();
        }
    }
    bytes
}

/// A GIF of one frame that loops and streams (its frame is larger than its share of
/// the budget) is a still picture once its decoder has read the file again, as one
/// that keeps its whole cycle is: it is not decoded again on every tick and takes no
/// share.
#[gpui::test]
fn a_streamed_gif_of_one_frame_is_still_and_not_decoded_again(cx: &mut TestAppContext) {
    // Tile 7: one frame of 8 x 8 pixels, 400 bytes with its border. Tiles 8 and 9: two
    // frames reduced to 1 x 1 pixel, 36 bytes each. Three animations share 1000
    // bytes (333 each): tile 7 streams, the other two keep their whole cycles.
    let (_one, one) = written("one.gif", &gif_of_side(8, &[1], 10, gif::Repeat::Infinite));
    let (_two, two) = written("two.gif", &gif_bytes(&[0, 1], 10, gif::Repeat::Infinite));
    let (_stage, animations, mut cx) = open(1000, cx);
    let tiles = vec![
        TileAnimation {
            asset_id: 7,
            version: String::new(),
            path: one,
            area: (32, 32),
        },
        TileAnimation {
            asset_id: 8,
            version: String::new(),
            path: two.clone(),
            area: (1, 1),
        },
        TileAnimation {
            asset_id: 9,
            version: String::new(),
            path: two,
            area: (1, 1),
        },
    ];
    animations.update(&mut cx, |animations, cx| animations.sync_tiles(tiles, cx));
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..3 {
        step(100, &mut cx);
    }
    let decoded = animations.read_with(&cx, |animations, _| {
        assert!(
            animations.frame(Owner::Tile(7)).is_none(),
            "it shows its thumbnail"
        );
        assert_eq!(animations.playing(), 2);
        assert_eq!(animations.modes(), (2, 0));
        assert_eq!(animations.frame_bytes(), 4 * 36, "it holds no frame");
        animations.decode_work().1
    });
    for _ in 0..10 {
        step(100, &mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(
            animations.decode_work().1,
            decoded,
            "nothing is decoded again"
        );
    });
}

/// A tile that grows (a larger tile size, a higher scale factor) plays again with
/// frames of its new size; one that shrinks keeps the frames it has.
#[gpui::test]
fn a_tile_that_grows_plays_again_at_its_new_size(cx: &mut TestAppContext) {
    let (_media, path) = gif_file(&[0, 1, 2]);
    let (_stage, animations, mut cx) = open(64 * 144, cx);
    let tile = |area| {
        vec![TileAnimation {
            asset_id: 7,
            version: String::new(),
            path: path.clone(),
            area,
        }]
    };
    let pixels = |cx: &VisualTestContext| {
        animations.read_with(cx, |animations, _| {
            animations.frame(Owner::Tile(7)).map(|frame| frame.pixels)
        })
    };
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(tile((2, 2)), cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..4 {
        step(100, &mut cx);
    }
    assert_eq!(pixels(&cx), Some((2, 2)));
    animations.read_with(&cx, |animations, _| assert_eq!(animations.modes(), (1, 0)));

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(tile((4, 4)), cx)
    });
    frame(&mut cx);
    frame(&mut cx);
    step(100, &mut cx);
    assert_eq!(pixels(&cx), Some((4, 4)), "it plays at its new size");

    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(tile((2, 2)), cx)
    });
    frame(&mut cx);
    step(100, &mut cx);
    assert_eq!(pixels(&cx), Some((4, 4)), "a smaller tile keeps its frames");
}

/// A GIF of 4 x 4 pixels with no NETSCAPE extension: it plays once.
fn gif_once(colors: &[u8]) -> Vec<u8> {
    let palette = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [9, 9, 9]].concat();
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, 4, 4, &palette).unwrap();
        for color in colors {
            encoder
                .write_frame(&gif::Frame {
                    width: 4,
                    height: 4,
                    delay: 10,
                    buffer: Cow::Owned(vec![*color; 16]),
                    ..gif::Frame::default()
                })
                .unwrap();
        }
    }
    bytes
}

/// A streamed tile that has played its last play rests on its last frame and keeps
/// nothing else: no decoder counted against the tiles' cap (ADR 0058: a decoder is
/// held only while it streams or decodes its first play) and no frame decoded ahead.
#[gpui::test]
fn a_streamed_tile_that_finished_keeps_no_decoder(cx: &mut TestAppContext) {
    let bytes = gif_once(&[0, 1, 2, 3]);
    assert_eq!(
        media_tagger_client::animation::gif_plays(&bytes),
        media_tagger_client::animation::Plays::Times(1)
    );
    let (_media, path) = written("once.gif", &bytes);
    // A frame budget of three frames: the four frames stream.
    let animations = cx.new(|cx| Animations::with_budgets(3 * 144, 4 * 128, cx));
    let window = cx.add_window({
        let animations = animations.clone();
        move |_, cx| {
            cx.observe(&animations, |_, _, cx| cx.notify()).detach();
            Stage {
                animations,
                media_frames: 0,
            }
        }
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(
            vec![TileAnimation {
                asset_id: 7,
                version: String::new(),
                path,
                area: (32, 32),
            }],
            cx,
        )
    });
    frame(&mut cx);
    frame(&mut cx);
    let tile = |cx: &VisualTestContext| {
        animations.read_with(cx, |animations, _| animations.frame_index(Owner::Tile(7)))
    };
    let mut seen = vec![tile(&cx)];
    for _ in 0..3 {
        step(100, &mut cx);
        seen.push(tile(&cx));
        animations.read_with(&cx, |animations, _| {
            assert_eq!(animations.modes(), (0, 1), "it streams");
        });
    }
    assert_eq!(seen, [0, 1, 2, 3].map(Some));
    for _ in 0..5 {
        step(100, &mut cx);
    }
    animations.read_with(&cx, |animations, _| {
        assert_eq!(
            animations.frame_index(Owner::Tile(7)),
            Some(3),
            "the last frame stays"
        );
        assert!(animations.frame(Owner::Tile(7)).is_some());
        assert_eq!(animations.playing(), 0, "over");
        assert_eq!(animations.tile_decoder_bytes(), 0, "no decoder is held");
        assert_eq!(animations.pictures(), 1, "only the shown frame is held");
        assert_eq!(animations.frame_bytes(), 144);
        assert_eq!(animations.decoding(), 0);
        assert!(!animations.has_timer());
    });
}

/// A tile whose decoder would not fit the room left for the tiles' decoders is
/// refused by its canvas before a frame is decoded, and is not remembered as
/// settled.
#[gpui::test]
fn a_tile_whose_decoder_has_no_room_decodes_no_frame(cx: &mut TestAppContext) {
    // A decoder of a 4 x 4 canvas holds 128 bytes.
    let (_media, path) = gif_file(&[0, 1, 2]);
    let animations = cx.new(|cx| Animations::with_budgets(10 * 144, 127, cx));
    let window = cx.add_window({
        let animations = animations.clone();
        move |_, cx| {
            cx.observe(&animations, |_, _, cx| cx.notify()).detach();
            Stage {
                animations,
                media_frames: 0,
            }
        }
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(
            vec![TileAnimation {
                asset_id: 7,
                version: String::new(),
                path,
                area: (32, 32),
            }],
            cx,
        )
    });
    frame(&mut cx);
    frame(&mut cx);
    step(100, &mut cx);
    animations.read_with(&cx, |animations, _| {
        assert!(animations.frame(Owner::Tile(7)).is_none());
        assert_eq!(animations.decode_work().1, 0, "no frame was decoded");
        assert_eq!(animations.playing(), 0);
        assert_eq!(animations.tile_decoder_bytes(), 0);
    });
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(Vec::new(), cx)
    });
    frame(&mut cx);
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.settled_tiles(), 0, "it tries again in view");
        assert_eq!(animations.players(), 0);
    });
}

/// Tiles start in the grid's order, so with room for one decoder the second tile
/// finds none; once the first has decoded its whole cycle and given its decoder
/// back, the second opens again by itself and plays, without leaving the view.
#[gpui::test]
fn a_tile_without_room_plays_once_another_gives_its_decoder_back(cx: &mut TestAppContext) {
    // A decoder of a 4 x 4 canvas holds 128 bytes: room for one.
    let (_first_media, first) = gif_file(&[0, 1, 2]);
    let (_second_media, second) = gif_file(&[2, 1, 0]);
    let animations = cx.new(|cx| Animations::with_budgets(10 * 144, 128, cx));
    let window = cx.add_window({
        let animations = animations.clone();
        move |_, cx| {
            cx.observe(&animations, |_, _, cx| cx.notify()).detach();
            Stage {
                animations,
                media_frames: 0,
            }
        }
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(
            [(1, first), (2, second)]
                .into_iter()
                .map(|(asset_id, path)| TileAnimation {
                    asset_id,
                    version: String::new(),
                    path,
                    area: (32, 32),
                })
                .collect(),
            cx,
        )
    });
    frame(&mut cx);
    frame(&mut cx);
    for _ in 0..12 {
        step(100, &mut cx);
        animations.read_with(&cx, |animations, _| {
            assert!(animations.tile_decoder_bytes() <= 128);
        });
    }
    animations.read_with(&cx, |animations, _| {
        assert!(animations.frame(Owner::Tile(1)).is_some());
        assert!(
            animations.frame(Owner::Tile(2)).is_some(),
            "the second tile plays once the first gave its decoder back"
        );
        assert_eq!(animations.playing(), 2);
    });
}

// ----- The window of the application: the lightbox's stage and the grid's tiles -----

/// A library of synthetic files in a fresh directory, one per asset, answered by the
/// scripted backend: a GIF row carries its preview path, an image row waits for its
/// details, as the core's rows do.
struct Library {
    backend: Arc<FakeBackend>,
    executor: Arc<ManualExecutor>,
    rows: Arc<Vec<AssetSummary>>,
    _media: tempfile::TempDir,
}

const PAGE: usize = 128;

fn extension(kind: &str, bytes: &[u8]) -> &'static str {
    if kind == "gif" {
        "gif"
    } else if bytes.starts_with(b"RIFF") {
        "webp"
    } else if bytes.starts_with(b"\x89PNG") {
        "png"
    } else {
        "jpg"
    }
}

impl Library {
    fn new(files: Vec<(&'static str, Vec<u8>)>) -> Self {
        let media = tempfile::tempdir().unwrap();
        let mut rows = Vec::new();
        let mut paths = Vec::new();
        for (index, (kind, bytes)) in files.iter().enumerate() {
            let id = index as i64 + 1;
            let name = format!("asset-{id}.{}", extension(kind, bytes));
            let path = media.path().join(&name);
            std::fs::write(&path, bytes).unwrap();
            let path = path.to_string_lossy().into_owned();
            rows.push(AssetSummary {
                id,
                file_name: name,
                // `image+`: a picture the index found animated (ADR 0067).
                preview_path: (*kind == "gif" || *kind == "image+").then(|| path.clone()),
                kind: kind.trim_end_matches('+').to_owned(),
                modified_at: 0,
                width: Some(4),
                height: Some(4),
                duration_ms: None,
                thumb_version: format!("{id:016x}"),
                is_favorite: false,
                media_group_key: None,
                media_group_order: None,
            });
            paths.push(path);
        }
        let rows = Arc::new(rows);
        let total = rows.len();
        let page = {
            let rows = rows.clone();
            move |offset: usize| rows[offset.min(total)..(offset + PAGE).min(total)].to_vec()
        };
        let start_page = page.clone();
        let details_rows = rows.clone();
        let backend = Arc::new(FakeBackend::new());
        backend
            .on_start_asset_query(move |request| {
                let offset = request.anchor_offset.unwrap_or(0) / PAGE * PAGE;
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total,
                    offset,
                    items: start_page(offset),
                })
            })
            .on_get_asset_query_page(move |_, offset, _| {
                Ok(AssetQueryPageResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total,
                    offset,
                    items: page(offset),
                })
            })
            .on_get_asset_query_sections(move |_| {
                Ok(AssetQuerySectionsResult::Ready {
                    session_id: 1,
                    total,
                    sections: Vec::new(),
                })
            })
            .on_get_asset_query_position(move |_, asset_id| {
                Ok(usize::try_from(asset_id - 1)
                    .ok()
                    .filter(|index| *index < total)
                    .map_or(AssetQueryPositionResult::Missing, |index| {
                        AssetQueryPositionResult::Resolved { index }
                    }))
            })
            .on_get_asset_details(move |asset_id| {
                let index = usize::try_from(asset_id - 1).unwrap();
                Ok(Some(AssetDetails {
                    summary: details_rows[index].clone(),
                    path: paths[index].clone(),
                    size_bytes: 64,
                    thumb_path: None,
                    tags: Vec::new(),
                }))
            })
            .on_list_tags(|_, _, _| {
                Ok(media_tagger_core::models::TagListPage {
                    items: Vec::new(),
                    total: 0,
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
            rows,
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
}

fn open_shell(
    library: &Library,
    cx: &mut TestAppContext,
) -> (WindowHandle<ShellView>, VisualTestContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_main_window(profile::E2E, library.parts(), cx)
        })
        .expect("open the main window");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(library, &mut cx);
    (window, cx)
}

/// Runs the backend calls and the background decodes and draws the frames that show
/// what they brought.
fn settle(library: &Library, cx: &mut VisualTestContext) {
    for _ in 0..3 {
        loop {
            cx.run_until_parked();
            if library.executor.run_all() == 0 {
                break;
            }
        }
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

/// `millis` of GPUI's clock pass, and what they bring is drawn.
fn pass(millis: u64, library: &Library, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(millis));
    settle(library, cx);
}

fn animations_of(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Entity<Animations> {
    window
        .read_with(cx, |shell, cx| {
            shell.runtime().read(cx).animations().clone()
        })
        .expect("the window is open")
}

fn lightbox_of(window: &WindowHandle<ShellView>, cx: &VisualTestContext) -> Entity<LightboxView> {
    window
        .read_with(cx, |shell, _| shell.lightbox().clone())
        .expect("the window is open")
}

fn index_of(
    owner: Owner,
    animations: &Entity<Animations>,
    cx: &VisualTestContext,
) -> Option<usize> {
    animations.read_with(cx, |animations, _| animations.frame_index(owner))
}

fn drawn(selector: String, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
        .is_some()
}

fn open_tile(library: &Library, index: usize, cx: &mut VisualTestContext) {
    let selector: &'static str = Box::leak(gallery::tile_selector(index).into_boxed_str());
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("tile {index} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    settle(library, cx);
}

fn select(
    library: &Library,
    window: &WindowHandle<ShellView>,
    index: usize,
    cx: &mut VisualTestContext,
) {
    command(
        window,
        LightboxCommand::Select {
            asset: Box::new(library.rows[index].clone()),
            index: Some(index),
        },
        cx,
    );
    settle(library, cx);
}

fn animated_gif() -> Vec<u8> {
    gif_bytes(&[0, 1, 2], 10, gif::Repeat::Infinite)
}

/// Epic E20, "Kryteria akceptacji" and "Część B": a GIF plays on its tile, over its
/// thumbnail and with its chip, and on the lightbox's stage; the tiles pause while
/// the lightbox covers the grid.
#[gpui::test]
fn a_gif_plays_on_its_tile_and_on_the_lightbox_stage(cx: &mut TestAppContext) {
    let library = Library::new(vec![
        ("gif", animated_gif()),
        ("image", JPEG.to_vec()),
        ("image", JPEG.to_vec()),
    ]);
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    assert!(
        drawn(gallery::animation_selector(0), &mut cx),
        "the tile plays"
    );
    assert!(
        drawn(gallery::chip_selector(0), &mut cx),
        "the GIF chip stays"
    );
    assert!(
        !drawn(gallery::picture_selector(0), &mut cx),
        "in place of its thumbnail, which would show through a transparent frame"
    );
    assert!(
        !drawn(gallery::animation_selector(1), &mut cx),
        "a JPEG does not"
    );
    assert_eq!(index_of(Owner::Tile(1), &animations, &cx), Some(0));
    pass(100, &library, &mut cx);
    assert_eq!(index_of(Owner::Tile(1), &animations, &cx), Some(1));

    open_tile(&library, 0, &mut cx);
    assert!(cx.debug_bounds(lightbox::IMAGE_SELECTOR).is_some());
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(0));
    assert_eq!(
        animations.read_with(&cx, |animations, _| animations.playing()),
        1,
        "the tile under the lightbox pauses"
    );
    let tile = index_of(Owner::Tile(1), &animations, &cx);
    pass(100, &library, &mut cx);
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(1));
    pass(100, &library, &mut cx);
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(2));
    assert_eq!(index_of(Owner::Tile(1), &animations, &cx), tile, "paused");
}

/// Epic E20, "Pauza": the stage's animation stops while the lightbox fades out and
/// goes with it; the tiles play again.
#[gpui::test]
fn closing_the_lightbox_pauses_its_animation_until_the_fade_out_drops_it(cx: &mut TestAppContext) {
    // 20 ms a frame: a fade-out of 50 ms would see two frames go by.
    let library = Library::new(vec![
        ("gif", gif_bytes(&[0, 1, 2], 2, gif::Repeat::Infinite)),
        ("image", JPEG.to_vec()),
    ]);
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    open_tile(&library, 0, &mut cx);
    assert!(index_of(Owner::Lightbox, &animations, &cx).is_some());

    command(&window, LightboxCommand::Close, &mut cx);
    frame(&mut cx);
    let modal = lightbox_of(&window, &cx).read_with(&cx, |view, _| view.modal().clone());
    assert_eq!(
        modal.read_with(&cx, |modal, _| modal.phase()),
        Phase::Closing
    );
    let fading = index_of(Owner::Lightbox, &animations, &cx);
    assert!(fading.is_some(), "the fading stage keeps its frame");
    cx.executor().advance_clock(Duration::from_millis(30));
    frame(&mut cx);
    assert_eq!(
        modal.read_with(&cx, |modal, _| modal.phase()),
        Phase::Closing
    );
    assert_eq!(
        index_of(Owner::Lightbox, &animations, &cx),
        fading,
        "paused"
    );

    pass(300, &library, &mut cx);
    animations.read_with(&cx, |animations, _| {
        assert!(animations.frame(Owner::Lightbox).is_none(), "dropped");
        assert!(animations.frame(Owner::Tile(1)).is_some());
        assert_eq!(animations.playing(), 1, "the tile plays again");
    });
}

/// Epic E20, "Pauza": every activation of the lightbox plays from frame 0: A→B→A, and
/// a GIF opened again while the lightbox still fades out with it.
#[gpui::test]
fn every_activation_of_a_gif_starts_from_its_first_frame(cx: &mut TestAppContext) {
    let library = Library::new(vec![("gif", animated_gif()), ("image", JPEG.to_vec())]);
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    open_tile(&library, 0, &mut cx);
    pass(100, &library, &mut cx);
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(1));

    select(&library, &window, 1, &mut cx);
    assert!(
        animations.read_with(&cx, |animations, _| animations
            .frame(Owner::Lightbox)
            .is_none()),
        "a still picture has no animation"
    );
    select(&library, &window, 0, &mut cx);
    assert_eq!(
        index_of(Owner::Lightbox, &animations, &cx),
        Some(0),
        "A→B→A"
    );
    pass(100, &library, &mut cx);
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(1));

    command(&window, LightboxCommand::Close, &mut cx);
    frame(&mut cx);
    select(&library, &window, 0, &mut cx);
    assert_eq!(
        index_of(Owner::Lightbox, &animations, &cx),
        Some(0),
        "opened again over its own fade-out"
    );
}

/// Epic E20, "Pauza": reduced motion does not stop an animation (as in WebKitGTK).
#[gpui::test]
fn reduced_motion_does_not_stop_an_animation(cx: &mut TestAppContext) {
    let library = Library::new(vec![("gif", animated_gif()), ("image", JPEG.to_vec())]);
    let (window, mut cx) = open_shell(&library, cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let animations = animations_of(&window, &cx);
    pass(100, &library, &mut cx);
    assert!(index_of(Owner::Tile(1), &animations, &cx).is_some());
    open_tile(&library, 0, &mut cx);
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(0));
    pass(100, &library, &mut cx);
    assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(1));
}

/// A wheel step over the middle of the gallery; `delta_y` positive scrolls towards
/// the end.
fn wheel(delta_y: f32, cx: &mut VisualTestContext) {
    let window = cx.update(|window, _| window.viewport_size());
    cx.simulate_event(ScrollEvent {
        position: point(window.width / 2.0, window.height * 0.6),
        delta: ScrollDelta::Pixels(point(px(0.0), px(-delta_y))),
        modifiers: Modifiers::none(),
        ..Default::default()
    });
}

/// Epic E20, "Część B" and "Testy i sprawdzenia": fast scrolling asks for no decode
/// and pauses the tiles; they start once scrolling has stopped (`ScrollIdle`).
#[gpui::test]
fn fast_scrolling_decodes_nothing_and_tiles_play_once_it_rests(cx: &mut TestAppContext) {
    let gif = gif_bytes(&[0, 1], 10, gif::Repeat::Infinite);
    let library = Library::new((0..400).map(|_| ("gif", gif.clone())).collect());
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    let paused = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| {
                shell
                    .runtime()
                    .read(cx)
                    .model()
                    .query()
                    .viewport()
                    .map(|viewport| viewport.paused)
            })
            .expect("the window is open")
    };
    assert_eq!(paused(&cx), Some(false));
    let (playing, decoded) = animations.read_with(&cx, |animations, _| {
        (animations.playing(), animations.decode_work().1)
    });
    assert!(playing > 0 && decoded > 0);

    // Half a viewport in one step is fast scrolling.
    wheel(600.0, &mut cx);
    settle(&library, &mut cx);
    assert_eq!(paused(&cx), Some(true));
    animations.read_with(&cx, |animations, _| {
        assert_eq!(animations.playing(), 0, "nothing plays while scrolling");
        assert_eq!(animations.decoding(), 0);
        assert_eq!(animations.decode_work().1, decoded, "no decode was started");
        assert!(!animations.has_timer());
    });

    pass(150, &library, &mut cx);
    assert_eq!(paused(&cx), Some(false));
    animations.read_with(&cx, |animations, _| {
        assert!(animations.playing() > 0, "the tiles in view play");
        assert!(
            animations.decode_work().1 > decoded,
            "the new rows were decoded"
        );
    });
}

/// Epic E20, "Część B": a slow scroll, which does not pause the grid, starts no tile
/// animation either: the tiles that played go on while they stay in view, and those
/// that came into view start once scrolling has stopped.
#[gpui::test]
fn slow_scrolling_starts_no_tile_until_it_rests(cx: &mut TestAppContext) {
    let gif = gif_bytes(&[0, 1], 10, gif::Repeat::Infinite);
    let library = Library::new((0..400).map(|_| ("gif", gif.clone())).collect());
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    let paused = |cx: &VisualTestContext| {
        window
            .read_with(cx, |shell, cx| {
                shell
                    .runtime()
                    .read(cx)
                    .model()
                    .query()
                    .viewport()
                    .map(|viewport| viewport.paused)
            })
            .expect("the window is open")
    };
    let (playing, decoded) = animations.read_with(&cx, |animations, _| {
        (animations.playing(), animations.decode_work().1)
    });
    assert!(playing > 0 && decoded > 0);

    // Small steps, far apart: not fast scrolling.
    for _ in 0..3 {
        wheel(120.0, &mut cx);
        pass(60, &library, &mut cx);
        assert_eq!(paused(&cx), Some(false), "a slow scroll does not pause");
        animations.read_with(&cx, |animations, _| {
            assert_eq!(animations.decoding(), 0, "no tile starts while it goes on");
            assert_eq!(animations.decode_work().1, decoded, "no decode was started");
            assert!(animations.playing() > 0, "the tiles still in view play on");
        });
    }

    pass(150, &library, &mut cx);
    animations.read_with(&cx, |animations, _| {
        assert!(
            animations.decode_work().1 > decoded,
            "the rows that came into view were decoded"
        );
        assert!(animations.playing() >= playing);
    });
}

/// Epic E20, "Część B": an animated WebP or APNG is told by its header when the
/// lightbox first reads its original; its tile plays from then on.
#[gpui::test]
fn an_animated_webp_or_apng_tile_plays_once_the_lightbox_has_read_it(cx: &mut TestAppContext) {
    let library = Library::new(vec![
        ("image", webp_bytes(&COLORS)),
        ("image", apng_bytes(&COLORS)),
        ("image", JPEG.to_vec()),
    ]);
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    for index in 0..3 {
        assert!(
            !drawn(gallery::animation_selector(index), &mut cx),
            "tile {index}"
        );
        assert!(
            drawn(gallery::picture_selector(index), &mut cx),
            "tile {index} shows its thumbnail"
        );
    }

    for index in 0..2 {
        open_tile(&library, index, &mut cx);
        assert_eq!(
            index_of(Owner::Lightbox, &animations, &cx),
            Some(0),
            "the stage plays asset {index}"
        );
        pass(100, &library, &mut cx);
        assert_eq!(index_of(Owner::Lightbox, &animations, &cx), Some(1));
        command(&window, LightboxCommand::Close, &mut cx);
        pass(300, &library, &mut cx);
        assert!(
            drawn(gallery::animation_selector(index), &mut cx),
            "tile {index} plays once its original was read"
        );
        assert!(index_of(Owner::Tile(index as i64 + 1), &animations, &cx).is_some());
    }
    assert!(!drawn(gallery::animation_selector(2), &mut cx));
}

/// ADR 0067: a WebP or an APNG the index found animated has the path to play from in
/// its summary, so its tile plays without the lightbox; a picture without one opens
/// no decoder.
#[gpui::test]
fn an_animated_webp_or_apng_the_index_marked_plays_on_its_tile_at_once(cx: &mut TestAppContext) {
    let library = Library::new(vec![
        ("image+", webp_bytes(&COLORS)),
        ("image+", apng_bytes(&COLORS)),
        ("image", apng_bytes(&COLORS)),
    ]);
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    pass(300, &library, &mut cx);
    for index in 0..2 {
        assert!(
            drawn(gallery::animation_selector(index), &mut cx),
            "tile {index} plays"
        );
        assert!(index_of(Owner::Tile(index as i64 + 1), &animations, &cx).is_some());
    }
    assert!(!drawn(gallery::animation_selector(2), &mut cx));
    assert!(
        index_of(Owner::Tile(3), &animations, &cx).is_none(),
        "no decoder for a picture the index did not mark"
    );
}

/// Epic E20, "Lightbox": a GIF whose animation cannot be decoded shows its first
/// frame, and one without a frame the media error.
#[gpui::test]
fn a_gif_that_cannot_play_shows_its_first_frame_or_the_media_error(cx: &mut TestAppContext) {
    let complete = animated_gif();
    // The header, the screen and its colour table, and the trailer: no frame.
    let mut empty = complete[..13 + 12].to_vec();
    empty.push(0x3b);
    // A first frame, then a second that breaks off.
    let mut broken = gif_bytes(&[0, 1], 10, gif::Repeat::Infinite);
    broken.truncate(broken.len() - 6);
    let library = Library::new(vec![
        ("gif", empty),
        ("gif", broken),
        ("image", JPEG.to_vec()),
    ]);
    let (window, mut cx) = open_shell(&library, cx);
    let animations = animations_of(&window, &cx);
    open_tile(&library, 0, &mut cx);
    assert!(cx.debug_bounds(lightbox::MEDIA_ERROR_SELECTOR).is_some());
    assert!(cx.debug_bounds(lightbox::IMAGE_SELECTOR).is_none());

    select(&library, &window, 1, &mut cx);
    pass(200, &library, &mut cx);
    assert!(cx.debug_bounds(lightbox::MEDIA_ERROR_SELECTOR).is_none());
    assert!(
        cx.debug_bounds(lightbox::IMAGE_SELECTOR).is_some(),
        "its first frame"
    );
    assert!(animations.read_with(&cx, |animations, _| animations
        .frame(Owner::Lightbox)
        .is_none()));
}

/// Evicting a paused animated tile from `FrameBudget` while the lightbox plays its own
/// animation must bump `tile_epoch` and notify observers so the `.cached()`
/// `GridBodyView` rebuilds instead of replaying freed GPU atlas textures.
#[gpui::test]
fn evicting_a_paused_tile_bumps_tile_epoch_and_invalidates_cached_grid_body(
    cx: &mut TestAppContext,
) {
    // Tile 0: 4x4 GIF, 2 frames -> 2 * 144 = 288 bytes.
    // Asset 1: static JPEG so opening the lightbox first proves opening alone keeps
    // `GridBodyView` cached.
    // Asset 2: 8x8 GIF stored as `"image"` (so it plays only in the lightbox); one
    // frame with its 1px border is 10 * 10 * 4 = 400 bytes, so `288 + 400 > 500`
    // evicts the paused tile 0 from the 500-byte frame budget.
    let library = Library::new(vec![
        ("gif", gif_bytes(&[0, 1], 10, gif::Repeat::Infinite)),
        ("image", JPEG.to_vec()),
        (
            "image",
            gif_of_side(8, &[0, 1, 2], 10, gif::Repeat::Infinite),
        ),
    ]);
    let window = cx
        .update(|cx| -> gpui::Result<WindowHandle<ShellView>> {
            init_application(ThemeName::Dark, cx)?;
            let animations = cx.new(|cx| Animations::with_budget(500, cx));
            let runtime = cx.new(|cx| Runtime::with_animations(library.parts(), animations, cx));
            let options = main_window_options(profile::E2E, cx);
            let window = cx.open_window(options, |window, cx| {
                cx.new(|cx| ShellView::new(runtime.clone(), window, cx))
            })?;
            runtime.update(cx, |runtime, cx| runtime.send(RuntimeInput::Start, cx));
            Ok(window)
        })
        .expect("open shell with tight animation budget");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    settle(&library, &mut cx);
    pass(300, &library, &mut cx);

    let animations = animations_of(&window, &cx);
    let gallery = window
        .read_with(&cx, |shell, _| shell.gallery().cloned())
        .expect("window is open")
        .expect("gallery is mounted");
    assert!(
        drawn(gallery::animation_selector(0), &mut cx),
        "tile 0 plays before the lightbox opens"
    );
    assert!(animations.read_with(&cx, |a, _| a.frame(Owner::Tile(1)).is_some()));

    // Opening the lightbox on a static JPEG pauses tile 0 without evicting it and
    // leaves the `.cached()` `GridBodyView` untouched.
    select(&library, &window, 1, &mut cx);
    pass(300, &library, &mut cx);
    let epoch_before = animations.read_with(&cx, |a, _| a.tile_epoch());
    let renders_before = gallery.read_with(&cx, |g, cx| g.grid_renders(cx));
    assert!(
        animations.read_with(&cx, |a, _| a.frame(Owner::Tile(1)).is_some()),
        "tile 0 keeps its paused frames while budget still has room"
    );

    // Switching the lightbox to the 8x8 animated asset exceeds the 500-byte budget and
    // evicts the paused tile 0.
    select(&library, &window, 2, &mut cx);
    pass(300, &library, &mut cx);
    animations.read_with(&cx, |a, _| {
        assert!(
            a.frame(Owner::Tile(1)).is_none(),
            "paused tile 0 was evicted by FrameBudget"
        );
        assert!(
            a.tile_epoch() > epoch_before,
            "evicting a tile animation must bump tile_epoch"
        );
        assert_eq!(
            a.retired_pictures(),
            0,
            "retired textures were released on draw"
        );
    });
    let renders_after = gallery.read_with(&cx, |g, cx| g.grid_renders(cx));
    assert!(
        renders_after > renders_before,
        "cached GridBodyView must rebuild when a paused tile's frames are evicted"
    );
    assert!(
        !drawn(gallery::animation_selector(0), &mut cx),
        "tile 0 no longer paints its evicted animation frame"
    );
    assert!(
        drawn(gallery::picture_selector(0), &mut cx),
        "tile 0 falls back to its thumbnail"
    );
}
