//! The position bar and the month timeline drawn by the headless renderer (epic E10)
//! for a result that overflows the window and spans five years, in both themes: the
//! colours, the month label, the year labels on hover and the focus rings, measured
//! against `GalleryScrollbar.tsx` and `GalleryTimelineScrubber.tsx` (behaviour is in
//! `gallery_position.rs`). Skipped without a GPU or software driver, unless
//! `MEDIATAGGER_GPUI_REQUIRE_RENDERER` is set. With `MEDIATAGGER_GPUI_SCREENSHOT_DIR` set it
//! leaves one PNG per state there for review.
//!
//! `measure::frame_and_raster_time_on_the_headless_renderer` is a measurement, not a
//! check: it is built only with the feature `measure`, is ignored and prints the time of a scroll frame on the UI thread and
//! of rasterizing it on the machine's GPU adapter (`docs/development/testing.md`,
//! "GPUI workspace").

use crate::support::{asset, PAGE};
use crate::support::{renderer_available, screenshot_target};
use std::sync::Arc;

use gpui::{
    point, px, AnyWindowHandle, Entity, HeadlessAppContext, Keystroke, Modifiers, MouseMoveEvent,
    Pixels, PlatformInput, Point, WindowHandle,
};
use media_tagger_client::{
    backend::FakeBackend,
    exec::{Executor, ManualExecutor},
    gallery::{
        scrollbar::visuals::scrollbar_visuals,
        timeline::{visuals as rail, TIMELINE_RIGHT, TIMELINE_WIDTH},
    },
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::RuntimeConfig,
    theme::{Rgba, ThemeName},
};
use media_tagger_core::models::{
    AssetQueryPageResult, AssetQuerySection, AssetQuerySectionsResult, AssetSummary, ScanRoot,
    StartAssetQueryResult,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::assets::Assets,
    views::{gallery::GalleryView, shell::ShellView},
    window::{init_application, open_main_window, WINDOW_SIZE},
};

const TOTAL: usize = 100_000;

fn page(offset: usize) -> Vec<AssetSummary> {
    (offset..(offset + PAGE).min(TOTAL)).map(asset).collect()
}

/// Sixty months from December 2024 back to January 2020, 1 600 results each, and a
/// no-date tail of 4 000.
fn sections() -> Vec<AssetQuerySection> {
    let mut sections = Vec::new();
    let mut start = 0;
    for year in (2020..=2024).rev() {
        for month in (1..=12).rev() {
            sections.push(AssetQuerySection {
                t: year * 100 + month,
                start,
                count: 1_600,
            });
            start += 1_600;
        }
    }
    sections.push(AssetQuerySection {
        t: 0,
        start,
        count: TOTAL - start,
    });
    sections
}

fn library() -> Arc<FakeBackend> {
    let backend = Arc::new(FakeBackend::new());
    backend
        .on_start_asset_query(|request| {
            let offset = request.anchor_offset.unwrap_or(0) / PAGE * PAGE;
            Ok(StartAssetQueryResult::Ready {
                session_id: 1,
                revision: 1,
                total: TOTAL,
                offset,
                items: page(offset),
            })
        })
        .on_get_asset_query_page(|_, offset, _| {
            Ok(AssetQueryPageResult::Ready {
                session_id: 1,
                revision: 1,
                total: TOTAL,
                offset,
                items: page(offset),
            })
        })
        .on_get_asset_query_sections(|_| {
            Ok(AssetQuerySectionsResult::Ready {
                session_id: 1,
                total: TOTAL,
                sections: sections(),
            })
        })
        .on_scan_startup_roots(|| Ok(None))
        .on_list_scan_roots(|| {
            Ok(vec![ScanRoot {
                path: "/media".into(),
                auto_scan_on_startup: false,
            }])
        });
    backend
}

fn parts(
    theme: ThemeName,
    executor: Arc<ManualExecutor>,
    backend: Arc<FakeBackend>,
) -> RuntimeParts {
    RuntimeParts {
        config: RuntimeConfig {
            theme,
            palette: Default::default(),
            language: Language::En,
            motion: Default::default(),
        },
        backend,
        prefs: Arc::new(MemoryPrefsStore::default()),
        executor: executor as Arc<dyn Executor>,
    }
}

/// A captured frame: RGBA rows in device pixels, read at window (CSS) coordinates.
struct Shot {
    width: u32,
    scale: f32,
    raw: Vec<u8>,
}

impl Shot {
    /// The device pixel at the centre of the CSS pixel whose top left is (x, y).
    fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let x = ((x + 0.5) * self.scale) as u32;
        let y = ((y + 0.5) * self.scale) as u32;
        let i = ((y * self.width + x) * 4) as usize;
        [self.raw[i], self.raw[i + 1], self.raw[i + 2]]
    }
}

fn rgb(color: Rgba) -> [u8; 3] {
    [color.r, color.g, color.b]
}

/// `fill` at its own alpha over the opaque `under`, as the browser composites it.
fn over(fill: Rgba, under: Rgba) -> [u8; 3] {
    let alpha = f32::from(fill.a) / 255.0;
    let mix = |top: u8, bottom: u8| {
        (f32::from(bottom) + (f32::from(top) - f32::from(bottom)) * alpha).round() as u8
    };
    [
        mix(fill.r, under.r),
        mix(fill.g, under.g),
        mix(fill.b, under.b),
    ]
}

#[track_caller]
fn close(pixel: [u8; 3], expected: [u8; 3], what: &str) {
    for (channel, want) in pixel.iter().zip(expected) {
        assert!(
            (i32::from(*channel) - i32::from(want)).abs() <= 2,
            "{what}: {pixel:?}, expected {expected:?}"
        );
    }
}

struct Headless {
    cx: HeadlessAppContext,
    executor: Arc<ManualExecutor>,
    window: WindowHandle<ShellView>,
}

impl Headless {
    fn open(theme: ThemeName) -> Self {
        Self::open_with(theme, library())
    }

    fn open_with(theme: ThemeName, backend: Arc<FakeBackend>) -> Self {
        let text_system = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
            gpui_platform::current_headless_renderer()
        });
        let executor = Arc::new(ManualExecutor::new());
        let window = cx
            .update(|cx| {
                init_application(theme, cx)?;
                open_main_window(profile::E2E, parts(theme, executor.clone(), backend), cx)
            })
            .expect("open the main window");
        let mut this = Self {
            cx,
            executor,
            window,
        };
        this.settle();
        this
    }

    fn handle(&self) -> AnyWindowHandle {
        self.window.into()
    }

    /// Runs the backend's calls, the frame callbacks and the redraws they ask for.
    fn settle(&mut self) {
        for _ in 0..4 {
            loop {
                self.cx.run_until_parked();
                if self.executor.run_all() == 0 {
                    break;
                }
            }
            self.cx
                .update_window(self.handle(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    window.refresh();
                })
                .expect("the window is open");
        }
        self.cx.run_until_parked();
    }

    fn gallery(&mut self) -> Entity<GalleryView> {
        let window = self.window;
        self.cx.update(|cx| {
            window
                .read(cx)
                .expect("the window is open")
                .gallery()
                .cloned()
                .expect("the gallery is shown")
        })
    }

    fn hover(&mut self, position: Point<Pixels>) {
        let input = PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::none(),
        });
        self.cx
            .update_window(self.handle(), |_, window, cx| {
                window.dispatch_event(input, cx);
            })
            .expect("the window is open");
        self.settle();
    }

    fn key(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("a keystroke");
        self.cx
            .update_window(self.handle(), |_, window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })
            .expect("the window is open");
        self.settle();
    }

    fn capture(&mut self, name: &str) -> Shot {
        let scale = self
            .cx
            .update_window(self.handle(), |_, window, _| window.scale_factor())
            .expect("the window is open");
        let image = self
            .cx
            .capture_screenshot(self.handle())
            .expect("capture the window");
        if let Some(target) = screenshot_target(name) {
            image.save(&target).expect("write the screenshot");
            eprintln!("screenshot: {}", target.display());
        }
        Shot {
            width: image.width(),
            scale,
            raw: image.into_raw(),
        }
    }
}

/// The idle bar and rail, the rail under the pointer with its month label and year
/// labels, and both focus rings after the keyboard, against the roles of design v2: an
/// 8 px track of `on_surface` at 5 % (10 % on hover) with a thumb of at least 32 px, a
/// `primary` marker, ticks of `on_surface_variant` at 40 %, a 26 px pill label on
/// `surface_container_high` with an `outline_variant` border, and a 2 px primary ring
/// 2 px outside.
#[test]
fn the_bar_and_the_timeline_draw_with_the_theme_tokens() {
    if !renderer_available() {
        return;
    }
    for theme in [ThemeName::Dark, ThemeName::Light] {
        let name = |state: &str| format!("gallery-position-{state}-{theme:?}.png").to_lowercase();
        let tokens = media_tagger_client::theme::Theme::from(theme).tokens();
        let background = tokens.roles.bg_canvas;
        let bar_visuals = scrollbar_visuals(tokens);
        let rail_visuals = rail::timeline_visuals(tokens);
        // The thumb is translucent: drawn over the track, which lies over the gallery.
        let [r, g, b] = over(bar_visuals.track, background);
        let thumb_color = over(bar_visuals.thumb, Rgba { r, g, b, a: 0xff });

        let mut app = Headless::open(theme);
        let gallery = app.gallery();
        let (track, ticks, marker_y) = app.cx.update(|cx| {
            let timeline = gallery.read(cx).timeline();
            (
                timeline.track() as f32,
                timeline.ticks(),
                timeline.marker_y() as f32,
            )
        });
        let (width, height) = WINDOW_SIZE;
        // Both run from 4 px below the viewport's top to 4 px above the window's bottom.
        let top = height - 4.0 - track;
        let bar_x = width - 4.0 - 4.0;
        let rail_left = width - TIMELINE_RIGHT - TIMELINE_WIDTH;
        let rail_x = rail_left + 5.0;
        assert!(ticks.len() >= 5, "a tick per year: {ticks:?}");

        app.hover(point(px(400.0), px(400.0)));
        let idle = app.capture(&name("idle"));
        let at = |shot: &Shot, x: f32, y: f32| shot.at(x, y);
        close(
            at(&idle, width - 13.0, 500.0),
            rgb(background),
            "the gap between the bar and the rail",
        );
        close(
            at(&idle, bar_x, top + 40.0),
            over(bar_visuals.track, background),
            "the bar's track",
        );
        close(
            at(&idle, bar_x, top + 2.0),
            thumb_color,
            "the thumb at the top",
        );
        close(
            at(&idle, bar_x, top + 30.0),
            thumb_color,
            "the thumb's 32 px",
        );
        close(
            at(&idle, rail_x, top + 400.0),
            rgb(background),
            "the idle rail is clear",
        );
        assert_eq!(marker_y, 0.0);
        close(
            at(&idle, rail_x, top + 2.0),
            over(rail_visuals.marker, background),
            "the marker",
        );
        let tick = ticks[1];
        let tick_y = top + tick.y as f32;
        close(
            at(&idle, width - TIMELINE_RIGHT - 3.0, tick_y),
            over(rail_visuals.tick, background),
            "a year tick",
        );
        close(
            at(&idle, width - TIMELINE_RIGHT - 9.0, tick_y),
            rgb(background),
            "the tick is 8 px wide",
        );

        // The pointer over the rail at 40 %: the hover fill, the month label centred on
        // it and the year labels beside the ticks.
        let pointer = top + 0.4 * track;
        app.hover(point(px(rail_x), px(pointer)));
        let hover = app.capture(&name("rail-hover"));
        close(
            at(&hover, rail_x, top + 400.0),
            over(rail_visuals.rail_hover, background),
            "the rail under the pointer",
        );
        let label_right = width - TIMELINE_RIGHT - rail::LABEL_RIGHT;
        let label_top = pointer - rail::label_height() / 2.0;
        // Clear of the rounded ends (a pill: the radius is half the label's height) for
        // the borders, inside the right padding for the fill.
        let label_x = label_right - (rail::label_height() / 2.0 + 6.0);
        let label_border = over(rail_visuals.label_border, rail_visuals.label_fill);
        close(
            at(&hover, label_x, label_top),
            label_border,
            "the label's top border",
        );
        close(
            at(&hover, label_x, label_top + rail::label_height() - 1.0),
            label_border,
            "the label's bottom border",
        );
        for y in [
            label_top + 8.0,
            pointer,
            label_top + rail::label_height() - 9.0,
        ] {
            close(
                at(&hover, label_right - 4.0, y),
                rgb(rail_visuals.label_fill),
                "the label's fill",
            );
        }
        // `group-hover:block`: the year's digits appear left of its tick.
        let year_label = |shot: &Shot| {
            let mut pixels = Vec::new();
            for dy in -6..4 {
                for dx in 13..30 {
                    pixels.push(at(
                        shot,
                        width - TIMELINE_RIGHT - dx as f32,
                        tick_y + dy as f32,
                    ));
                }
            }
            pixels
        };
        let changed = year_label(&idle)
            .into_iter()
            .zip(year_label(&hover))
            .filter(|(before, after)| before != after)
            .count();
        assert!(
            changed > 10,
            "the year label is drawn on hover ({changed} pixels)"
        );

        // The keyboard on the bar: End, then its ring; Tab, then the rail's ring and its
        // label at the marker.
        app.hover(point(px(400.0), px(400.0)));
        let bar_focus = app
            .cx
            .update(|cx| gallery.read(cx).scrollbar_focus().clone());
        app.cx
            .update_window(app.handle(), |_, window, cx| window.focus(&bar_focus, cx))
            .expect("the window is open");
        app.key("end");
        let end = app.capture(&name("bar-focus-end"));
        let bottom = top + track;
        close(
            at(&end, bar_x, bottom - 2.0),
            thumb_color,
            "the thumb at the end",
        );
        close(
            at(&end, bar_x, bottom - 40.0),
            over(bar_visuals.track, background),
            "the track above the thumb",
        );
        let ring = bar_visuals.focus_ring;
        close(
            at(&end, width - 4.0 - 8.0 - ring.outset() + 1.0, 500.0),
            rgb(ring.color),
            "the bar's ring",
        );
        close(
            at(&end, width - 4.0 - 8.0 - 1.0, 500.0),
            rgb(background),
            "the ring's offset",
        );

        app.key("tab");
        let rail_focus = app.capture(&name("rail-focus"));
        // Drawn over the tiles' edge (the tile area ends 1 px left of the rail), as the
        // rail's `z-10` outline is.
        let ring = rail_visuals.focus_ring;
        close(
            at(&rail_focus, rail_left - ring.outset() + 1.0, 500.0),
            rgb(ring.color),
            "the rail's ring",
        );

        // Home on the rail: the label at the marker of the first month is centred on the
        // rail's top, 4 px below the viewport's. The Solid scroller cuts the rail's layer
        // there, so only the label's lower 17 px show and nothing of it (the fill, the
        // border, the shadow) lies over the tools row.
        app.key("home");
        let first = app.capture(&name("rail-focus-first-month"));
        let viewport_top = top - 4.0;
        close(
            at(&first, label_right - 4.0, top + 4.0),
            rgb(rail_visuals.label_fill),
            "the label below the viewport's top",
        );
        close(
            at(&first, label_x, top + rail::label_height() / 2.0 - 1.0),
            label_border,
            "the label's bottom border at the first month",
        );
        close(
            at(&first, label_right - 4.0, viewport_top),
            rgb(rail_visuals.label_fill),
            "the label's first row inside the viewport",
        );
        // The viewport starts at the window's top (the floating header lies over
        // it, inside the tiles' columns), so the cut is the window's edge.
        assert_eq!(viewport_top, 0.0);
    }
}

/// Measurements, built only with the feature `measure` (ignored; they print numbers).
#[cfg(feature = "measure")]
mod measure {
    use super::*;

    use std::time::{Duration, Instant};

    use gpui::{ScrollDelta, ScrollEvent};
    use media_tagger_client::{
        backend::{ThumbnailImage, ThumbnailReply},
        runtime::RuntimeInput,
    };

    /// A measurement, not a check: the gallery of 100,000 results with every thumbnail
    /// answered (a 390 px JPEG), scrolled 48 px a frame by the wheel at the default and
    /// the smallest tile size, in the window of 1,440 x 900 at the test platform's scale
    /// factor 2. For each frame it prints two times: the frame on the UI thread (the
    /// wheel event, the model's work, the thumbnails decoded on the test's thread, layout
    /// and paint of `Window::draw`), and the frame's scene rasterized by the headless
    /// renderer on the GPU adapter wgpu picks without a display, read back into memory
    /// (`render_to_image`: 2,880 x 1,800 RGBA, about 20 MiB a frame), which makes the
    /// second an upper bound of the rasterization. A display's presentation is in
    /// neither. Run it on its own:
    /// `MEDIATAGGER_GPUI_REQUIRE_RENDERER=1 cargo test --manifest-path src-gpui/Cargo.toml
    /// --locked --release -p media_tagger_gpui --features measure --test gallery
    /// frame_and_raster_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement; run it on its own with --ignored --nocapture"]
    fn frame_and_raster_time_on_the_headless_renderer() {
        const FRAMES: usize = 300;
        if !renderer_available() {
            return;
        }
        let thumbnail = jpeg(390, [96, 128, 160]);
        let backend = library();
        backend.on_request_thumbnail(move |request, responder| {
            responder.respond(ThumbnailReply::Ready(ThumbnailImage {
                bytes: thumbnail.clone(),
                version: request.version,
            }));
        });
        let mut app = Headless::open_with(ThemeName::Dark, backend);
        let window = app.window;
        let runtime = app.cx.update(|cx| {
            window
                .read(cx)
                .expect("the window is open")
                .runtime()
                .clone()
        });
        let size = app
            .cx
            .update_window(app.handle(), |_, window, _| window.viewport_size())
            .expect("the window is open");
        let position = point(size.width / 2.0, size.height * 0.6);

        for (name, tile_size) in [
            ("default tiles (188 px)", 188.0),
            ("smallest tiles (140 px)", 140.0),
        ] {
            app.cx.update(|cx| {
                runtime.update(cx, |runtime, cx| {
                    runtime.send(RuntimeInput::SetTileSize(tile_size), cx)
                })
            });
            app.settle();
            app.key("home");
            // Warm up the atlas and the pipelines once, outside the sample.
            app.cx
                .capture_screenshot(app.handle())
                .expect("capture the window");

            let mut frames = Vec::with_capacity(FRAMES);
            let mut rasters = Vec::with_capacity(FRAMES);
            for _ in 0..FRAMES {
                let input = PlatformInput::Scroll(ScrollEvent {
                    position,
                    delta: ScrollDelta::Pixels(point(px(0.0), px(-48.0))),
                    modifiers: Modifiers::none(),
                    ..Default::default()
                });
                let started = Instant::now();
                app.cx
                    .update_window(app.handle(), |_, window, cx| {
                        window.dispatch_event(input, cx);
                    })
                    .expect("the window is open");
                loop {
                    app.cx.run_until_parked();
                    if app.executor.run_all() == 0 {
                        break;
                    }
                }
                app.cx
                    .update_window(app.handle(), |_, window, cx| {
                        window.simulate_next_frame(cx);
                    })
                    .expect("the window is open");
                app.cx.run_until_parked();
                frames.push(started.elapsed());

                let started = Instant::now();
                let image = app
                    .cx
                    .capture_screenshot(app.handle())
                    .expect("capture the window");
                rasters.push(started.elapsed());
                assert_eq!(image.width(), (size.width.as_f32() * 2.0) as u32);
            }
            let gallery = app.gallery();
            let tiles = app.cx.update(|cx| {
                gallery
                    .read(cx)
                    .grid()
                    .range()
                    .map(|range| range.end_index - range.start_index + 1)
                    .unwrap_or_default()
            });
            println!(
                "headless renderer, {TOTAL} results, {name}, {tiles} tiles: UI thread {}; \
                 raster and read-back {}",
                spread(frames),
                spread(rasters)
            );
        }
    }

    /// A JPEG of `side` pixels in one colour, the size of a thumbnail the core writes.
    fn jpeg(side: u32, color: [u8; 3]) -> Vec<u8> {
        use image::ImageEncoder as _;
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
            .write_image(
                &color.repeat((side * side) as usize),
                side,
                side,
                image::ExtendedColorType::Rgb8,
            )
            .expect("a JPEG");
        bytes
    }

    /// Mean, median, p95 and max of a sample, in milliseconds.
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
}
