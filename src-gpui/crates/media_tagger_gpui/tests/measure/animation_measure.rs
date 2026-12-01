//! A measurement, not a check (epic E20): 120 animated GIFs played at once on tiles,
//! as the gallery shows them, with the default frame budget. Ignored by default; run
//! it on its own, in release mode:
//! `cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui
//! --features measure --test measure animation_measure -- --ignored --nocapture`.
//!
//! It prints the time of a step of 16 ms of the test clock on the UI thread: the
//! clock's wake, the window frame it asks for, and the decodes, which GPUI's test
//! executor runs on the test's thread and which are therefore also counted apart; the CPU
//! time of the decodes, the bytes of frames held against the budget, the pictures
//! (textures) held, the process's peak resident memory, and how many animations keep
//! their whole cycle or stream. The result is recorded in
//! `docs/frontend/gpui-architecture.md` ("Animated pictures").
//!
//! The second case (ADR 0066, ADR 0068) plays 120 GIFs of 1920 x 1080 pixels with
//! the budgets [`AnimationMemory::from_available`] gives a machine with 4, 8 and 16 GiB
//! available, and says how many tiles play and how many wait for a decoder's room.

use std::{
    borrow::Cow,
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui::{
    canvas, div, prelude::*, px, size, Context, Corners, Entity, TestAppContext, VisualTestContext,
    Window,
};
use media_tagger_client::animation::AnimationMemory;
use media_tagger_gpui::animations::{Animations, Owner, TileAnimation};

const ANIMATIONS: usize = 120;
const COLUMNS: usize = 12;
const TILE: f32 = 112.0;
const WIDTH: u16 = 320;
const HEIGHT: u16 = 240;
const FRAMES: usize = 24;
const STEP: Duration = Duration::from_millis(16);
const SECONDS: u64 = 10;

/// Draws the 120 tiles.
struct Grid {
    animations: Entity<Animations>,
}

impl Render for Grid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.animations
            .update(cx, |animations, cx| animations.drawn(window, cx));
        let animations = self.animations.read(cx);
        div().size_full().children((0..ANIMATIONS).map(|index| {
            let frame = animations.frame(Owner::Tile(index as i64));
            let (column, row) = (index % COLUMNS, index / COLUMNS);
            div()
                .absolute()
                .left(px(column as f32 * TILE))
                .top(px(row as f32 * TILE))
                .size(px(TILE))
                .child(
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
                                    .ok();
                            }
                        },
                    )
                    .size_full(),
                )
        }))
    }
}

/// A GIF of 320 x 240 pixels and 24 frames of moving stripes, looping forever, with
/// a delay of its own.
fn gif(index: usize) -> Vec<u8> {
    gif_of(WIDTH, HEIGHT, FRAMES, index)
}

/// A GIF of `width` x `height` pixels and `frames` frames of moving stripes.
fn gif_of(width: u16, height: u16, frames: usize, index: usize) -> Vec<u8> {
    let palette: Vec<u8> = (0..=255u8)
        .flat_map(|value| [value, value.wrapping_mul(3), 255 - value])
        .collect();
    let delay = [4, 5, 6, 7, 8, 10][index % 6];
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, width, height, &palette).unwrap();
        encoder.set_repeat(gif::Repeat::Infinite).unwrap();
        for frame in 0..frames {
            let buffer: Vec<u8> = (0..usize::from(height))
                .flat_map(|y| {
                    (0..usize::from(width))
                        .map(move |x| ((x + y / 2 + frame * 9 + index) % 256) as u8)
                })
                .collect();
            let frame = gif::Frame {
                width,
                height,
                delay,
                buffer: Cow::Owned(buffer),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
    }
    bytes
}

/// The process's peak resident memory, in MiB.
fn peak_mib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find(|line| line.starts_with("VmHWM:"))
                .and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
        })
        .map_or(0, |kib| kib / 1024)
}

fn spread(mut samples: Vec<Duration>) -> String {
    samples.sort_unstable();
    let count = samples.len();
    let ms = |duration: Duration| duration.as_secs_f64() * 1_000.0;
    let total: Duration = samples.iter().sum();
    format!(
        "mean {:.2} ms, median {:.2} ms, p95 {:.2} ms, max {:.2} ms over {count} frames",
        ms(total) / count as f64,
        ms(samples[count / 2]),
        ms(samples[count * 95 / 100]),
        ms(samples[count - 1]),
    )
}

#[gpui::test]
#[ignore = "a measurement; run it on its own with --release --ignored --nocapture"]
fn a_hundred_and_twenty_gifs_on_tiles(cx: &mut TestAppContext) {
    let media = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = (0..ANIMATIONS)
        .map(|index| {
            let path = media.path().join(format!("animation-{index}.gif"));
            std::fs::write(&path, gif(index)).unwrap();
            path
        })
        .collect();
    let label = format!("{ANIMATIONS} GIFs of {WIDTH} x {HEIGHT} px and {FRAMES} frames");
    let playing = measure(cx, &paths, &label, AnimationMemory::FLOOR, SECONDS);
    assert_eq!(playing, ANIMATIONS);
}

/// 120 tiles of GIFs of 1920 x 1080 pixels (a few files, each on several tiles) with
/// the budgets of a machine with `gib` GiB available.
fn large_gifs(cx: &mut TestAppContext, gib: Option<u64>) {
    const FILES: usize = 4;
    let media = tempfile::tempdir().unwrap();
    let files: Vec<PathBuf> = (0..FILES)
        .map(|index| {
            let path = media.path().join(format!("large-{index}.gif"));
            std::fs::write(&path, gif_of(1920, 1080, 12, index)).unwrap();
            path
        })
        .collect();
    let paths: Vec<PathBuf> = (0..ANIMATIONS)
        .map(|index| {
            let path = media.path().join(format!("animation-{index}.gif"));
            std::fs::hard_link(&files[index % FILES], &path).unwrap();
            path
        })
        .collect();
    let memory = AnimationMemory::from_available(gib.map(|gib| gib * 1024 * 1024 * 1024), None);
    let available = gib.map_or("the budgets of E20".to_owned(), |gib| {
        format!("{gib} GiB available")
    });
    let label = format!("{ANIMATIONS} GIFs of 1920 x 1080 px and 12 frames, {available}");
    measure(cx, &paths, &label, memory, 3);
}

#[gpui::test]
#[ignore = "a measurement; run it on its own with --release --ignored --nocapture"]
fn large_gifs_with_4_gib_available(cx: &mut TestAppContext) {
    large_gifs(cx, Some(4));
}

#[gpui::test]
#[ignore = "a measurement; run it on its own with --release --ignored --nocapture"]
fn large_gifs_at_the_floor(cx: &mut TestAppContext) {
    large_gifs(cx, None);
}

#[gpui::test]
#[ignore = "a measurement; run it on its own with --release --ignored --nocapture"]
fn large_gifs_with_8_gib_available(cx: &mut TestAppContext) {
    large_gifs(cx, Some(8));
}

#[gpui::test]
#[ignore = "a measurement; run it on its own with --release --ignored --nocapture"]
fn large_gifs_with_16_gib_available(cx: &mut TestAppContext) {
    large_gifs(cx, Some(16));
}

/// Plays the GIFs at `paths` on tiles for `seconds` of the test clock within
/// `memory` and prints what it took.
fn measure(
    cx: &mut TestAppContext,
    paths: &[PathBuf],
    label: &str,
    memory: AnimationMemory,
    seconds: u64,
) -> usize {
    let animations = cx.new(|cx| Animations::with_budgets(memory.frames, memory.tile_decoders, cx));
    let window = cx.add_window({
        let animations = animations.clone();
        move |_, cx| {
            cx.observe(&animations, |_, _, cx| cx.notify()).detach();
            Grid { animations }
        }
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.resize(size(px(COLUMNS as f32 * TILE), px(10.0 * TILE))));
    let scale = cx.update(|window, _| window.scale_factor());
    let side = (TILE * scale).round() as u32;
    let started = peak_mib();
    animations.update(&mut cx, |animations, cx| {
        animations.sync_tiles(
            paths
                .iter()
                .enumerate()
                .map(|(index, path)| TileAnimation {
                    asset_id: index as i64,
                    version: String::new(),
                    path: path.clone(),
                    area: (side, side),
                })
                .collect(),
            cx,
        )
    });

    let mut frames = Vec::new();
    let mut ui = Vec::new();
    let mut most_bytes = 0;
    let mut most_pictures = 0;
    let (mut drawn_changes, mut last_frames) = (0, Vec::new());
    let steps = (seconds * 1000 / STEP.as_millis() as u64) as usize;
    let mut most_decoders = 0;
    for _ in 0..steps {
        let (decode_before, _) =
            animations.read_with(&cx, |animations, _| animations.decode_work());
        let begun = Instant::now();
        cx.executor().advance_clock(STEP);
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let elapsed = begun.elapsed();
        let (decode_after, _) = animations.read_with(&cx, |animations, _| animations.decode_work());
        frames.push(elapsed);
        ui.push(elapsed.saturating_sub(decode_after - decode_before));
        let shown: Vec<Option<usize>> = animations.read_with(&cx, |animations, _| {
            most_bytes = most_bytes.max(animations.frame_bytes());
            most_decoders = most_decoders.max(animations.tile_decoder_bytes());
            most_pictures = most_pictures.max(animations.pictures());
            (0..ANIMATIONS)
                .map(|index| animations.frame_index(Owner::Tile(index as i64)))
                .collect()
        });
        if shown != last_frames {
            drawn_changes += 1;
            last_frames = shown;
        }
    }
    let (decode, decoded) = animations.read_with(&cx, |animations, _| animations.decode_work());
    let (playing, (whole, stream), budget) = animations.read_with(&cx, |animations, _| {
        (
            animations.playing(),
            animations.modes(),
            animations.budget(),
        )
    });
    println!(
        "{label} on tiles of {side} device px, {seconds} s at a frame every {} ms:",
        STEP.as_millis()
    );
    println!("  window frame with decodes: {}", spread(frames));
    println!("  window frame without decodes (UI thread): {}", spread(ui));
    println!(
        "  decodes: {decoded} frames, {:.0} ms of CPU in all, {:.1} % of one core, {:.2} ms a frame",
        decode.as_secs_f64() * 1000.0,
        decode.as_secs_f64() * 100.0 / seconds as f64,
        decode.as_secs_f64() * 1000.0 / decoded.max(1) as f64
    );
    println!(
        "  frames held: at most {:.1} MiB of the budget of {:.0} MiB; pictures (textures) at most {most_pictures}",
        most_bytes as f64 / 1_048_576.0,
        budget as f64 / 1_048_576.0
    );
    println!(
        "  tile decoders: at most {:.1} MiB of their room of {:.0} MiB",
        most_decoders as f64 / 1_048_576.0,
        memory.tile_decoders as f64 / 1_048_576.0
    );
    println!(
        "  playing {playing}, waiting for a decoder's room {}: {whole} keep their cycle, {stream} stream; \
         window frames that changed a tile: {drawn_changes}",
        ANIMATIONS - playing
    );
    println!(
        "  peak resident memory: {} MiB (before: {started} MiB)",
        peak_mib()
    );
    assert!(most_bytes <= budget);
    assert!(most_decoders <= memory.tile_decoders);
    playing
}
