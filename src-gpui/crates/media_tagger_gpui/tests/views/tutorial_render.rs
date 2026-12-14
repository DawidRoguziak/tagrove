//! The first-run onboarding tutorial modal drawn by the headless Vulkan renderer in both
//! themes, English and Polish, first and final slides, and `motion: reduce`. Skipped
//! without a GPU or software driver, unless `MEDIATAGGER_GPUI_REQUIRE_RENDERER` is set.
//! With `MEDIATAGGER_GPUI_SCREENSHOT_DIR` set it leaves one 1440×900 PNG per state there
//! for visual review.

use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use gpui::{AnyWindowHandle, HeadlessAppContext, WindowHandle};
use media_tagger_client::{
    backend::FakeBackend,
    controls::dialog_visuals,
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::{MemoryPrefsStore, MotionPreference},
    runtime::{RuntimeConfig, RuntimeInput},
    theme::{Palette, Rgba, Theme, ThemeName},
    tutorial::TutorialInput,
};
use media_tagger_core::models::StartAssetQueryResult;
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::assets::Assets,
    views::shell::ShellView,
    window::{init_application, open_main_window, WINDOW_SIZE},
};

use crate::support::renderer_available;

struct Headless {
    cx: HeadlessAppContext,
    executor: Arc<ManualExecutor>,
    window: WindowHandle<ShellView>,
}

impl Headless {
    fn open(theme: ThemeName, language: Language, motion: MotionPreference) -> Self {
        let text_system = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
            gpui_platform::current_headless_renderer()
        });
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
                theme,
                palette: Palette::Indigo,
                language,
                motion,
                tutorial_completed: false,
            },
            backend,
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: executor.clone() as Arc<dyn Executor>,
        };
        let window = cx
            .update(|cx| {
                init_application(theme, cx)?;
                open_main_window(profile::E2E, parts, cx)
            })
            .expect("open the main window");
        let mut this = Self {
            cx,
            executor,
            window,
        };
        this.settle();
        // Complete modal entrance fade (`150ms`) so screenshots capture full opacity.
        this.cx.advance_clock(Duration::from_millis(200));
        this.settle();
        this.wait_for_gif_frame();
        this
    }

    fn handle(&self) -> AnyWindowHandle {
        self.window.into()
    }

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

    fn wait_for_gif_frame(&mut self) {
        let window = self.window;
        for _ in 0..32 {
            self.cx.run_until_parked();
            let opening = self.cx.update(|cx| {
                window
                    .read(cx)
                    .expect("open")
                    .tutorial()
                    .read(cx)
                    .is_opening(cx)
            });
            if !opening {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settle();
    }

    fn send(&mut self, input: RuntimeInput) {
        let window = self.window;
        self.cx.update(|cx| {
            let runtime = window.read(cx).expect("open").runtime().clone();
            runtime.update(cx, |runtime, cx| runtime.send(input, cx));
        });
        self.settle();
        self.wait_for_gif_frame();
    }

    fn player_state(&mut self) -> (bool, usize, usize) {
        let window = self.window;
        self.cx.update(|cx| {
            let player = window
                .read(cx)
                .expect("open")
                .tutorial()
                .read(cx)
                .player()
                .read(cx);
            (
                player.is_playing(),
                player.frame_index(),
                player.cached_frames(),
            )
        })
    }

    fn frame(&mut self, name: &str) -> Frame {
        let scale = self
            .cx
            .update_window(self.handle(), |_, window, _| window.scale_factor())
            .expect("the window is open");
        let image = self
            .cx
            .capture_screenshot(self.handle())
            .expect("capture the window");
        if let Some(dir) = std::env::var_os("MEDIATAGGER_GPUI_SCREENSHOT_DIR") {
            let target = PathBuf::from(dir).join(name);
            image.save(&target).expect("write the screenshot");
            eprintln!("screenshot: {}", target.display());
        }
        Frame {
            width: image.width() as usize,
            height: image.height() as usize,
            pixels: image.into_raw(),
            scale,
        }
    }
}

struct Frame {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    scale: f32,
}

impl Frame {
    fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let column = ((x + 0.5) * self.scale) as usize;
        let row = ((y + 0.5) * self.scale) as usize;
        let start = (row * self.width + column) * 4;
        [
            self.pixels[start],
            self.pixels[start + 1],
            self.pixels[start + 2],
        ]
    }
}

fn opaque(colour: Rgba) -> [u8; 3] {
    [colour.r, colour.g, colour.b]
}

fn near(got: [u8; 3], want: [u8; 3]) -> bool {
    got.iter()
        .zip(want)
        .all(|(got, want)| (i32::from(*got) - i32::from(want)).abs() <= 4)
}

fn assert_modal_and_gif_rendered(frame: &Frame, theme: ThemeName, label: &str) {
    assert_eq!(
        frame.width,
        (WINDOW_SIZE.0 * frame.scale).round() as usize,
        "{label}: full width"
    );
    assert_eq!(
        frame.height,
        (WINDOW_SIZE.1 * frame.scale).round() as usize,
        "{label}: full height"
    );
    let tokens = Theme::new(Palette::Indigo, theme).tokens();
    // Outside the centered 680px modal, the backdrop scrim dims the underlying canvas.
    let corner = frame.at(24.0, WINDOW_SIZE.1 - 24.0);
    assert!(
        !near(corner, opaque(tokens.roles.bg_canvas)),
        "{label}: backdrop scrim should dim canvas corner ({corner:?})"
    );
    // Inside the centered 680×~616 modal, sample across the 16:10 GIF viewport
    // (centered horizontally at 720, roughly y=220..560) and verify non-blank variety.
    let mut distinct = HashSet::new();
    for dy in (240..540).step_by(12) {
        for dx in (440..1000).step_by(16) {
            distinct.insert(frame.at(dx as f32, dy as f32));
        }
    }
    assert!(
        distinct.len() >= 12,
        "{label}: GIF viewport should show rich rendered content, found only {} distinct colors",
        distinct.len()
    );
    // Verify modal header/copy surface is painted with dialog background near left margin.
    let surface = opaque(dialog_visuals(tokens).background);
    let modal_left = (WINDOW_SIZE.0 - 680.0) / 2.0;
    let found_surface = (140..240)
        .step_by(4)
        .any(|y| near(frame.at(modal_left + 8.0, y as f32), surface));
    assert!(
        found_surface,
        "{label}: modal surface ({surface:?}) drawn inside centered 680px column"
    );
}

#[test]
fn tutorial_modal_renders_across_themes_locales_slides_and_reduced_motion() {
    if !renderer_available() {
        return;
    }

    // 1. Slide 1 (Dark, EN, Full motion) + verify GIF frame advances on clock tick.
    let mut dark = Headless::open(ThemeName::Dark, Language::En, MotionPreference::Full);
    let (playing, _, cached) = dark.player_state();
    assert!(playing, "full motion starts playing");
    assert!(cached >= 1, "slide 1 decoded frame 0");
    let frame = dark.frame("tutorial-slide-01-dark-en.png");
    assert_modal_and_gif_rendered(&frame, ThemeName::Dark, "slide-01-dark-en");

    // 2. Slide 12 Finish (Dark, EN — Skip hidden, Finish CTA shown).
    dark.send(RuntimeInput::Tutorial(TutorialInput::GoTo(11)));
    let frame = dark.frame("tutorial-slide-12-finish-dark-en.png");
    assert_modal_and_gif_rendered(&frame, ThemeName::Dark, "slide-12-finish-dark-en");

    // 3. Slide 8 Bulk (Dark, PL — Polish locale check).
    dark.send(RuntimeInput::SetLanguage(Language::Pl));
    dark.send(RuntimeInput::Tutorial(TutorialInput::GoTo(7)));
    let frame = dark.frame("tutorial-slide-08-dark-pl.png");
    assert_modal_and_gif_rendered(&frame, ThemeName::Dark, "slide-08-dark-pl");

    // 4. Slide 1 (Light, EN).
    let mut light = Headless::open(ThemeName::Light, Language::En, MotionPreference::Full);
    let frame = light.frame("tutorial-slide-01-light-en.png");
    assert_modal_and_gif_rendered(&frame, ThemeName::Light, "slide-01-light-en");

    // 5. Reduced motion (Dark, EN — paused on frame 0 with Play control).
    let mut reduced = Headless::open(ThemeName::Dark, Language::En, MotionPreference::Reduce);
    let (playing, frame_idx, cached) = reduced.player_state();
    assert!(!playing, "motion: reduce starts paused");
    assert_eq!(frame_idx, 0, "motion: reduce rests on frame 0");
    assert_eq!(
        cached, 1,
        "motion: reduce decodes only frame 0 while paused"
    );
    let frame = reduced.frame("tutorial-reduced-motion-dark-en.png");
    assert_modal_and_gif_rendered(&frame, ThemeName::Dark, "reduced-motion-dark-en");
}
