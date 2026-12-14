//! The settings page drawn by the headless renderer in both themes: the scan section
//! with one root, the appearance and language sections, and the end of the page with
//! the danger zone and About (epic E17); the import/export section, the duplicate
//! section after a scan that found a group, and the duplicate resolver with that group
//! of two files, at rest and with a rename field focused (epic E18); the About section
//! with the address of a link that could not be opened. Skipped without a
//! GPU or software driver, unless `MEDIATAGGER_GPUI_REQUIRE_RENDERER` is set. With
//! `MEDIATAGGER_GPUI_SCREENSHOT_DIR` set it leaves one PNG per state there for review.

use crate::support::renderer_available;
use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui::{AnyWindowHandle, Focusable as _, HeadlessAppContext, WindowHandle};
use media_tagger_client::{
    backend::{FakeBackend, ThumbnailImage, ThumbnailReply},
    controls::dialog_visuals,
    exec::{Executor, ManualExecutor},
    i18n::Language,
    prefs::MemoryPrefsStore,
    runtime::{RuntimeConfig, RuntimeInput},
    settings::{about::AboutLink, layout, navigation, SettingsCommand, SettingsSection},
    text::{field_visuals, FieldChrome, FieldState},
    theme::{Rgba, ThemeName},
};
use media_tagger_core::models::{
    DuplicateAsset, DuplicateGroup, DuplicateScanSummary, ScanRoot, StartAssetQueryResult,
    VideoToolStatus,
};
use media_tagger_gpui::{
    profile,
    runtime::RuntimeParts,
    ui::assets::Assets,
    views::{settings::SettingsView, shell::ShellView},
    window::{init_application, open_main_window, WINDOW_SIZE},
};

/// An 8 x 8 JPEG: 256 bytes once decoded.
const JPEG: [u8; 285] = [
    0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x0d, 0x09, 0x0a, 0x0b, 0x0a, 0x08, 0x0d,
    0x0b, 0x0a, 0x0b, 0x0e, 0x0e, 0x0d, 0x0f, 0x13, 0x20, 0x15, 0x13, 0x12, 0x12, 0x13, 0x27, 0x1c,
    0x1e, 0x17, 0x20, 0x2e, 0x29, 0x31, 0x30, 0x2e, 0x29, 0x2d, 0x2c, 0x33, 0x3a, 0x4a, 0x3e, 0x33,
    0x36, 0x46, 0x37, 0x2c, 0x2d, 0x40, 0x57, 0x41, 0x46, 0x4c, 0x4e, 0x52, 0x53, 0x52, 0x32, 0x3e,
    0x5a, 0x61, 0x5a, 0x50, 0x60, 0x4a, 0x51, 0x52, 0x4f, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x0e, 0x0e,
    0x0e, 0x13, 0x11, 0x13, 0x26, 0x15, 0x15, 0x26, 0x4f, 0x35, 0x2d, 0x35, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f,
    0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0x4f, 0xff, 0xc0,
    0x00, 0x11, 0x08, 0x00, 0x08, 0x00, 0x08, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xff, 0xc4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0xff, 0xc4, 0x00, 0x14, 0x10, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xc4, 0x00,
    0x15, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x05, 0x06, 0xff, 0xc4, 0x00, 0x14, 0x11, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
    0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0x32, 0x80, 0x43, 0xff, 0xd9,
];

/// One group of two files with the same name, as the `duplicates` seed of the comparison
/// harness has it.
fn one_group() -> DuplicateScanSummary {
    let asset = |id: i64, path: &str| DuplicateAsset {
        id,
        path: path.to_owned(),
        record_version: 1,
        size_bytes: 10,
        thumb_version: format!("{id:016x}"),
    };
    DuplicateScanSummary {
        groups: vec![DuplicateGroup {
            file_name: "control-1.png".into(),
            assets: vec![
                asset(1, "/tmp/synthetic-media/control-1.png"),
                asset(2, "/tmp/synthetic-media/copy/control-1.png"),
            ],
        }],
        duplicate_groups: 1,
        duplicate_assets: 2,
        revision: 1,
    }
}

/// The runtime's parts with what `script` adds to the scripted backend.
fn parts_with(
    theme: ThemeName,
    executor: Arc<ManualExecutor>,
    script: impl FnOnce(&FakeBackend),
) -> RuntimeParts {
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
        .on_list_scan_roots(|| {
            Ok(vec![ScanRoot {
                path: "/tmp/synthetic-media".into(),
                auto_scan_on_startup: false,
            }])
        })
        .on_get_video_tool_status(|| {
            Ok(VideoToolStatus {
                ffmpeg_available: true,
                ffprobe_available: true,
            })
        })
        .on_find_duplicate_assets(|| Ok(one_group()))
        .on_request_thumbnail(|request, responder| {
            responder.respond(ThumbnailReply::Ready(ThumbnailImage {
                bytes: JPEG.to_vec(),
                version: request.version,
            }));
        });
    script(&backend);
    RuntimeParts {
        config: RuntimeConfig {
            theme,
            palette: Default::default(),
            language: Language::En,
            motion: Default::default(),
            tutorial_completed: true,
        },
        backend,
        prefs: Arc::new(MemoryPrefsStore::default()),
        executor: executor as Arc<dyn Executor>,
    }
}

struct Headless {
    cx: HeadlessAppContext,
    executor: Arc<ManualExecutor>,
    window: WindowHandle<ShellView>,
}

impl Headless {
    fn open(theme: ThemeName) -> Self {
        Self::open_with(theme, |_| {})
    }

    fn open_with(theme: ThemeName, script: impl FnOnce(&FakeBackend)) -> Self {
        let text_system = gpui_platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
            gpui_platform::current_headless_renderer()
        });
        let executor = Arc::new(ManualExecutor::new());
        let window = cx
            .update(|cx| {
                init_application(theme, cx)?;
                open_main_window(
                    profile::E2E,
                    parts_with(theme, executor.clone(), script),
                    cx,
                )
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

    fn send(&mut self, input: RuntimeInput) {
        let window = self.window;
        self.cx.update(|cx| {
            let runtime = window.read(cx).expect("open").runtime().clone();
            runtime.update(cx, |runtime, cx| runtime.send(input, cx));
        });
        self.settle();
    }

    fn show_page(&mut self, section: SettingsSection) {
        let window = self.window;
        self.cx.update(|cx| {
            let view = window
                .read(cx)
                .expect("open")
                .settings()
                .cloned()
                .expect("the settings page is shown");
            view.update(cx, |view, cx| view.show_page(section, cx));
        });
        self.cx.advance_clock(Duration::from_millis(150));
        self.settle();
    }

    fn active(&mut self) -> SettingsSection {
        let window = self.window;
        self.cx.update(|cx| {
            let view = window
                .read(cx)
                .expect("open")
                .settings()
                .cloned()
                .expect("the settings page is shown");
            view.read(cx).page(cx)
        })
    }

    /// The pixel at the CSS pixel (x, y), and saves the frame when asked to.
    fn pixel(&mut self, name: &str, x: f32, y: f32) -> [u8; 3] {
        self.frame(name).at(x, y)
    }

    /// The window as it is drawn now, saved as `name` when asked to.
    fn frame(&mut self, name: &str) -> Frame {
        self.capture(Some(name))
    }

    fn capture(&mut self, name: Option<&str>) -> Frame {
        let scale = self
            .cx
            .update_window(self.handle(), |_, window, _| window.scale_factor())
            .expect("the window is open");
        let image = self
            .cx
            .capture_screenshot(self.handle())
            .expect("capture the window");
        if let (Some(dir), Some(name)) = (std::env::var_os("MEDIATAGGER_GPUI_SCREENSHOT_DIR"), name)
        {
            let target = PathBuf::from(dir).join(name);
            image.save(&target).expect("write the screenshot");
            eprintln!("screenshot: {}", target.display());
        }
        Frame {
            width: image.width() as usize,
            pixels: image.into_raw(),
            scale,
        }
    }

    fn command(&mut self, command: SettingsCommand) {
        self.send(RuntimeInput::settings(command));
    }

    /// Lets a dialog finish fading in or out.
    fn fade(&mut self) {
        self.cx.advance_clock(Duration::from_millis(500));
        self.settle();
    }

    fn view(&mut self) -> gpui::Entity<SettingsView> {
        let window = self.window;
        self.cx.update(|cx| {
            window
                .read(cx)
                .expect("open")
                .settings()
                .cloned()
                .expect("the settings page is shown")
        })
    }
}

/// A captured frame (RGBA rows), read in CSS pixels.
struct Frame {
    pixels: Vec<u8>,
    width: usize,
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

/// `over` drawn on the opaque `under`, as the renderer and a browser mix them.
fn mix(over: Rgba, under: [u8; 3]) -> [u8; 3] {
    let alpha = f32::from(over.a) / 255.0;
    let channel = |over: u8, under: u8| {
        (f32::from(over) * alpha + f32::from(under) * (1.0 - alpha)).round() as u8
    };
    [
        channel(over.r, under[0]),
        channel(over.g, under[1]),
        channel(over.b, under[2]),
    ]
}

fn opaque(colour: Rgba) -> [u8; 3] {
    [colour.r, colour.g, colour.b]
}

fn near(got: [u8; 3], want: [u8; 3]) -> bool {
    got.iter()
        .zip(want)
        .all(|(got, want)| (i32::from(*got) - i32::from(want)).abs() <= 3)
}

/// Y coordinate of the first link (`Scan`) in the left `232px` Split-Pane rail:
/// `44px` topbar + `12px` nav top padding + `2px` first group label top + `15px` label_xs
/// line height + `5px` group label bottom = `78px`.
const FIRST_NAV_LINK_TOP: f32 = layout::nav::TOPBAR_HEIGHT
    + layout::nav::PADDING_TOP
    + layout::nav::GROUP_LABEL_TOP_FIRST
    + layout::nav::GROUP_LABEL.size * layout::nav::GROUP_LABEL.line_height
    + layout::nav::GROUP_LABEL_BOTTOM;

#[test]
fn the_settings_draw_the_page_shown_and_mark_its_link() {
    if !renderer_available() {
        return;
    }
    for theme in [ThemeName::Dark, ThemeName::Light] {
        let mut headless = Headless::open(theme);
        headless.send(RuntimeInput::OpenSettings);
        assert_eq!(headless.active(), SettingsSection::Scan);
        let name = theme.css_name();
        let tokens = media_tagger_client::theme::Theme::from(theme).tokens();
        let link = headless.pixel(
            &format!("settings-scan-{name}.png"),
            layout::SIDEBAR_WIDTH - 24.0,
            FIRST_NAV_LINK_TOP + 10.0,
        );
        let want = opaque(tokens.roles.bg_elevated);
        assert!(near(link, want), "{name}: {link:?}, wanted {want:?}");

        headless.show_page(SettingsSection::Appearance);
        assert_eq!(headless.active(), SettingsSection::Appearance);
        headless.pixel(&format!("settings-appearance-{name}.png"), 0.0, 0.0);

        headless.show_page(SettingsSection::About);
        assert_eq!(headless.active(), SettingsSection::About);
        headless.pixel(&format!("settings-about-{name}.png"), 0.0, 0.0);
    }
}

/// A palette chosen on the page draws the whole window in its colours: sidebar, canvas,
/// active navigation link (`bg_elevated`), and grouped cards (`bg_surface`), in both
/// modes, for every palette.
#[test]
fn a_palette_draws_the_whole_page_in_its_colours() {
    use media_tagger_client::theme::{Palette, Theme};

    if !renderer_available() {
        return;
    }
    for mode in [ThemeName::Dark, ThemeName::Light] {
        let mut headless = Headless::open(mode);
        headless.send(RuntimeInput::OpenSettings);
        for palette in [
            Palette::TealCoral,
            Palette::Obsidian,
            Palette::Primer,
            Palette::Indigo,
        ] {
            headless.send(RuntimeInput::SetPalette(palette));
            headless.show_page(SettingsSection::Appearance);
            let tokens = Theme::new(palette, mode).tokens();
            let name = format!("{}-{}", palette.css_name(), mode.css_name());
            let frame = headless.frame(&format!("settings-appearance-{name}.png"));
            let sidebar_corner = frame.at(8.0, WINDOW_SIZE.1 - 8.0);
            assert!(
                near(sidebar_corner, opaque(tokens.roles.bg_sidebar)),
                "{name}: the sidebar is {sidebar_corner:?}"
            );
            let canvas_corner = frame.at(WINDOW_SIZE.0 - 8.0, WINDOW_SIZE.1 - 8.0);
            assert!(
                near(canvas_corner, opaque(tokens.roles.bg_canvas)),
                "{name}: the canvas is {canvas_corner:?}"
            );
            // Second link (Appearance): `LINK_HEIGHT + GAP` below Scan.
            let link_top = FIRST_NAV_LINK_TOP + layout::nav::LINK_HEIGHT + layout::nav::GAP;
            let link = frame.at(layout::SIDEBAR_WIDTH - 24.0, link_top + 10.0);
            let want = opaque(tokens.roles.bg_elevated);
            assert!(
                near(link, want),
                "{name}: the active link is {link:?}, wanted {want:?}"
            );
        }
    }
}

/// About link open fallback: the Alert with the error message in `roles.danger` and,
/// below it, the read-only address field.
#[test]
fn the_about_section_draws_the_address_of_a_link_it_could_not_open() {
    if !renderer_available() {
        return;
    }
    for theme in [ThemeName::Dark, ThemeName::Light] {
        let tokens = media_tagger_client::theme::Theme::from(theme).tokens();
        let colors = &tokens.roles;
        let name = theme.css_name();
        let mut headless = Headless::open(theme);
        headless.send(RuntimeInput::OpenSettings);
        headless.show_page(SettingsSection::About);
        let before = headless.capture(None);

        // No opener is installed here, so the link counts as not opened.
        let view = headless.view();
        let handle = headless.handle();
        headless
            .cx
            .update_window(handle, |_, window, cx| {
                view.update(cx, |view, cx| view.open_link(AboutLink::Source, window, cx));
            })
            .expect("the window is open");
        headless.cx.advance_clock(Duration::from_millis(150));
        headless.settle();
        let text = headless.cx.update(|cx| {
            view.read(cx)
                .link_address()
                .read(cx)
                .text_bounds()
                .expect("the address is drawn")
        });
        let frame = headless.frame(&format!("settings-about-open-error-{name}.png"));
        let (left, top, right, bottom) = (
            f32::from(text.left()),
            f32::from(text.top()),
            f32::from(text.right()),
            f32::from(text.bottom()),
        );
        let middle = (top + bottom) / 2.0;

        let alert_bg = opaque(colors.bg_elevated);
        let fill = mix(
            field_visuals(
                media_tagger_client::theme::Theme::from(theme).tokens(),
                FieldChrome::Boxed,
                FieldState::default(),
            )
            .background,
            alert_bg,
        );
        assert!(
            near(frame.at(left - 5.0, middle), fill),
            "{name}: the field's fill left of its text is {:?}, wanted {fill:?}",
            frame.at(left - 5.0, middle)
        );
        assert!(
            near(frame.at(right - 4.0, middle), fill),
            "{name}: the field's fill at the end of its line"
        );
        assert!(
            right - left > 500.0,
            "{name}: the field is {} px wide",
            right - left
        );
        let ink = |src: &Frame, from: f32, to: f32, y: f32, ground: [u8; 3]| {
            (0..((to - from) as usize))
                .map(|step| src.at(from + step as f32, y))
                .filter(|pixel| !near(*pixel, ground))
                .collect::<Vec<_>>()
        };
        let address = ink(&frame, left, left + 200.0, middle, fill);
        assert!(!address.is_empty(), "{name}: the address is drawn");
        let message_y = top - 8.0 - layout::about::FALLBACK_GAP - 9.0;
        assert!(
            !near(before.at(left - 5.0, message_y), alert_bg),
            "{name}: no error alert was there before"
        );
        let message = ink(&frame, left - 6.0, left + 300.0, message_y, alert_bg);
        assert!(!message.is_empty(), "{name}: the message is drawn");
        let redness = |pixel: &[u8; 3]| i32::from(pixel[0]) - i32::from(pixel[1]);
        let wanted = redness(&opaque(colors.danger));
        let reddest = message.iter().map(redness).max().unwrap_or(0);
        assert!(
            reddest > wanted / 2,
            "{name}: the message's ink is {reddest} redder than green, the error colour {wanted}"
        );
        let address_redness = address.iter().map(redness).max().unwrap_or(0);
        assert!(
            address_redness < wanted / 2,
            "{name}: the address is not written in the error colour"
        );
    }
}

/// Centered 740 px column bounds inside the right canvas of `WINDOW_SIZE`.
fn col_left() -> f32 {
    let canvas_w = WINDOW_SIZE.0 - layout::SIDEBAR_WIDTH;
    let col_w = (canvas_w - 2.0 * layout::CONTENT_PADDING_X).min(layout::CONTENT_MAX_WIDTH);
    layout::SIDEBAR_WIDTH + (canvas_w - col_w) / 2.0
}
fn col_right() -> f32 {
    let canvas_w = WINDOW_SIZE.0 - layout::SIDEBAR_WIDTH;
    let col_w = (canvas_w - 2.0 * layout::CONTENT_PADDING_X).min(layout::CONTENT_MAX_WIDTH);
    col_left() + col_w
}

/// Import/Export, Duplicates, and the 780 px Duplicate Resolver in both themes.
#[test]
fn the_data_sections_and_the_resolver_draw_in_both_themes() {
    if !renderer_available() {
        return;
    }
    for theme in [ThemeName::Dark, ThemeName::Light] {
        let tokens = media_tagger_client::theme::Theme::from(theme).tokens();
        let colors = &tokens.roles;
        let name = theme.css_name();
        let mut headless = Headless::open(theme);
        headless.send(RuntimeInput::OpenSettings);

        // Import/Export page: grouped card sits below page_head + section title.
        headless.show_page(SettingsSection::ImportExport);
        assert_eq!(headless.active(), SettingsSection::ImportExport);
        let frame = headless.frame(&format!("settings-import-export-{name}.png"));
        let card_x = col_left() + 8.0;
        let card_y = navigation::PAGE_TOP + 110.0;
        assert!(
            near(frame.at(card_x, card_y), opaque(layout::card_fill(tokens))),
            "{name}: the grouped card is drawn on bg_surface: {:?}",
            frame.at(card_x, card_y)
        );

        // The resolver on the scan's one group.
        headless.show_page(SettingsSection::Duplicates);
        let page_corner = headless
            .capture(None)
            .at(WINDOW_SIZE.0 - 8.0, WINDOW_SIZE.1 - 8.0);
        headless.command(SettingsCommand::StartDuplicates);
        headless.fade();
        let frame = headless.frame(&format!("settings-duplicates-resolver-{name}.png"));
        check_resolver(&frame, theme, page_corner, None);

        // A rename field with the focus shows the accent outline.
        let view = headless.view();
        let handle = headless.handle();
        headless
            .cx
            .update_window(handle, |_, window, cx| {
                let field = view
                    .read(cx)
                    .duplicate_name_input(1)
                    .expect("the first card is drawn")
                    .focus_handle(cx);
                window.focus(&field, cx);
            })
            .expect("the window is open");
        headless.settle();
        let frame = headless.frame(&format!("settings-duplicates-resolver-focus-{name}.png"));
        check_resolver(&frame, theme, page_corner, Some(opaque(colors.accent)));

        // The duplicate page after the scan: Primary Start button in page_head top-right.
        headless.command(SettingsCommand::CloseDuplicateDialog);
        headless.fade();
        assert_eq!(headless.active(), SettingsSection::Duplicates);
        let frame = headless.frame(&format!("settings-duplicates-{name}.png"));
        let y = navigation::PAGE_TOP + 14.0;
        let right = col_right();
        let primary: Vec<f32> = (0..200)
            .map(|step| right - step as f32)
            .filter(|x| near(frame.at(*x, y), opaque(colors.accent)))
            .collect();
        let (Some(button_right), Some(button_left)) = (primary.first(), primary.last()) else {
            panic!("{name}: no Primary Start button in the duplicate page header");
        };
        assert!(
            button_right - button_left > 30.0,
            "{name}: Start is {} px wide",
            button_right - button_left
        );
    }
}

fn check_resolver(frame: &Frame, theme: ThemeName, page_corner: [u8; 3], outline: Option<[u8; 3]>) {
    use layout::resolver;
    let tokens = media_tagger_client::theme::Theme::from(theme).tokens();
    let name = theme.css_name();
    let dialog_top = (WINDOW_SIZE.1 - resolver::height(WINDOW_SIZE.1)) / 2.0;
    let surface =
        opaque(dialog_visuals(media_tagger_client::theme::Theme::from(theme).tokens()).background);
    assert!(
        near(frame.at(WINDOW_SIZE.0 / 2.0, dialog_top + 8.0), surface),
        "{name}: the dialog"
    );
    assert_ne!(
        frame.at(WINDOW_SIZE.0 - 8.0, WINDOW_SIZE.1 - 8.0),
        page_corner,
        "{name}: the page beside the dialog is dimmed"
    );

    let card = opaque(resolver::asset_fill(tokens));
    let fill = opaque(resolver::input_fill(tokens));
    let border = mix(tokens.roles.border_default, fill);
    // Column through the right half of the first rename field inside the 780 px modal.
    let x = WINDOW_SIZE.0 / 2.0 + 100.0;
    let from = dialog_top + 130.0;
    let top = (0..120)
        .map(|step| from + step as f32)
        .find(|y| {
            near(frame.at(x, *y), border)
                && near(frame.at(x, *y + resolver::INPUT_HEIGHT / 2.0), fill)
                && near(frame.at(x, *y + resolver::INPUT_HEIGHT - 1.0), border)
        })
        .unwrap_or_else(|| panic!("{name}: no rename field below y {from}"));
    let middle = top + resolver::INPUT_HEIGHT / 2.0;
    assert!(
        near(frame.at(x, middle), fill),
        "{name}: the field's fill {:?}, wanted {fill:?}",
        frame.at(x, middle)
    );
    let outset = resolver::INPUT_OUTLINE_OFFSET + resolver::INPUT_OUTLINE_WIDTH;
    let bottom = top + resolver::INPUT_HEIGHT;
    for (around, edge) in [
        (frame.at(x, top - outset + 0.5), "above"),
        (frame.at(x, bottom - 1.0 + outset - 0.5), "below"),
    ] {
        match outline {
            Some(colour) => assert!(
                near(around, colour),
                "{name}: the outline {edge} the field is {around:?}"
            ),
            None => assert!(near(around, card), "{name}: nothing {edge} the field"),
        }
    }
    let ink = (0..160).any(|step| {
        let got = frame.at(WINDOW_SIZE.0 / 2.0 - 240.0 + step as f32, middle);
        !near(got, fill)
    });
    assert!(ink, "{name}: the field shows the file's name");
}

/// The tags page and its modal in both themes (plan "tags v2", stage 7): the list of rows
/// with a coloured tag, the categories card, and the modal over the dimmed page with the
/// preview on a light and on a dark surface. The colours a chip is drawn in are the
/// shared chip's (`tag_chip_colors`): the tag's background and a computed ink.
#[test]
fn the_tags_page_and_its_modal_draw_in_both_themes() {
    use media_tagger_core::models::{
        TagCategory, TagDefinitionPage, TagDefinitionRow, TagInfo, TagLinks,
    };

    if !renderer_available() {
        return;
    }
    const ORANGE: u32 = 0xff66_00ff;
    let row = |id: i64, name: &str| TagDefinitionRow {
        tag: TagInfo {
            category_id: match id {
                2 => Some(2),
                id if id % 2 == 1 => Some(1),
                _ => None,
            },
            bg_color: (id == 1).then_some(ORANGE),
            ..TagInfo::plain(id, name)
        },
        media_count: id * 3,
        meta_tag_count: i64::from(id == 2),
    };
    for theme in [ThemeName::Dark, ThemeName::Light] {
        let name = theme.css_name();
        let mut headless = Headless::open_with(theme, |backend| {
            backend
                .on_list_tag_categories(|| {
                    Ok(vec![
                        TagCategory {
                            id: 1,
                            name: "people".to_owned(),
                            position: 0,
                            text_color: None,
                            bg_color: Some(0x3366_ccff),
                        },
                        // Only a text colour: its dot and its badge take it.
                        TagCategory {
                            id: 2,
                            name: "places".to_owned(),
                            position: 1,
                            text_color: Some(0xcc88_00ff),
                            bg_color: None,
                        },
                    ])
                })
                .on_list_tag_definitions(move |_, _, offset, limit| {
                    let all: Vec<TagDefinitionRow> = ["dana", "cat", "blond", "kit"]
                        .iter()
                        .enumerate()
                        .map(|(index, name)| row(index as i64 + 1, name))
                        .collect();
                    Ok(TagDefinitionPage {
                        total: all.len() as i64,
                        items: all
                            .into_iter()
                            .skip(offset as usize)
                            .take(limit as usize)
                            .collect(),
                    })
                })
                .on_get_tag_definition(move |id| Ok(Some(row(id, "dana"))))
                .on_get_tag_links(|_| {
                    Ok(TagLinks {
                        meta_tags: vec![TagInfo::plain(2, "cat")],
                        members: vec![TagInfo::plain(4, "kit")],
                    })
                })
                .on_get_tag_icons(|_| Ok(Vec::new()));
        });
        headless.send(RuntimeInput::OpenSettings);
        headless.show_page(SettingsSection::Tags);
        assert_eq!(headless.active(), SettingsSection::Tags);
        let before = headless.frame(&format!("settings-tags-{name}.png"));
        // The category colours are drawn: the people badge and dot on their background,
        // the places dot in the text colour.
        for (colour, what) in [
            ([0x33, 0x66, 0xcc], "people"),
            ([0xcc, 0x88, 0x00], "places"),
        ] {
            assert!(
                before
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| near([pixel[0], pixel[1], pixel[2]], colour)),
                "{name}: the colour of {what} is drawn"
            );
        }

        // The modal dims the page and draws its content over it.
        headless.send(RuntimeInput::TagsPage(
            media_tagger_client::settings::tags::TagsInput::Command(
                media_tagger_client::settings::tags::TagsCommand::OpenEditor(1),
            ),
        ));
        headless.fade();
        let after = headless.frame(&format!("settings-tags-editor-{name}.png"));
        let corner = (8.0, WINDOW_SIZE.1 - 8.0);
        assert_ne!(
            before.at(corner.0, corner.1),
            after.at(corner.0, corner.1),
            "{name}: the scrim dims the page"
        );
    }
}

/// Under `WindowShape::ROUNDED`, `SettingsView` must not paint an unrounded root background
/// over the frame's four rounded corners (`overflow_hidden` clips rectangularly in GPUI).
#[test]
fn the_settings_rounded_window_does_not_overpaint_corners() {
    if !renderer_available() {
        return;
    }
    use media_tagger_client::window_chrome::{WindowShape, CLIENT_INSET};
    use media_tagger_gpui::ui::window_frame;

    for (theme, name) in [(ThemeName::Dark, "dark"), (ThemeName::Light, "light")] {
        let mut headless = Headless::open(theme);
        headless
            .cx
            .update(|cx| window_frame::force_shape(Some(WindowShape::ROUNDED), cx));
        headless.send(RuntimeInput::OpenSettings);
        let frame = headless.frame(&format!("settings-rounded-corners-{name}.png"));
        headless.cx.update(|cx| window_frame::force_shape(None, cx));

        let roles = &media_tagger_client::theme::Theme::from(theme)
            .tokens()
            .roles;
        let inset = CLIENT_INSET;
        let corners = [
            ("top-left", inset + 1.0, inset + 1.0),
            ("top-right", WINDOW_SIZE.0 - inset - 2.0, inset + 1.0),
            ("bottom-left", inset + 1.0, WINDOW_SIZE.1 - inset - 2.0),
            (
                "bottom-right",
                WINDOW_SIZE.0 - inset - 2.0,
                WINDOW_SIZE.1 - inset - 2.0,
            ),
        ];
        let sidebar_bg = opaque(roles.bg_sidebar);
        let canvas_bg = opaque(roles.bg_canvas);
        for (corner_name, x, y) in corners {
            let pixel = frame.at(x, y);
            assert!(
                !near(pixel, sidebar_bg) && !near(pixel, canvas_bg),
                "{name}: {corner_name} corner ({x}, {y}) was overpainted square: {pixel:?} \
                 (sidebar={sidebar_bg:?}, canvas={canvas_bg:?})"
            );
        }
        assert!(
            near(
                frame.at(inset + 24.0, inset + 60.0),
                opaque(roles.bg_sidebar)
            ),
            "{name}: sidebar interior uses bg_sidebar"
        );
        assert!(
            near(
                frame.at(WINDOW_SIZE.0 - inset - 24.0, WINDOW_SIZE.1 - inset - 24.0),
                opaque(roles.bg_canvas)
            ),
            "{name}: canvas interior uses bg_canvas"
        );
    }
}
