//! The `kit` board (epic E05, updated for Design System v3.1): every shared control in
//! both modes of one palette, with a switcher for the four palettes and vertical scrolling.
//! GPUI's test platform checks the layout and controls; the in-process headless renderer
//! draws it (skipped without a GPU or software driver) and leaves `kit-headless.png`,
//! `kit-<palette>-headless.png` for every palette and `kit-dialog-headless.png` (the board
//! with its small dialog open) in `MEDIATAGGER_GPUI_SCREENSHOT_DIR` when that is set, for
//! review against Design System v3.1.

use crate::support::{renderer_available, screenshot_target};
use std::sync::Arc;

use gpui::{
    div, prelude::*, px, size, Context, HeadlessAppContext, TestAppContext, VisualTestContext,
    Window,
};
use media_tagger_client::{
    controls::{dialog_visuals, ButtonVariant},
    icons::IconName,
    theme::{Palette, Rgba, Theme, ThemeName},
};
use media_tagger_gpui::{
    profile,
    ui::{assets::Assets, button::Button, theme::app_root},
    window::{init_application, open_kit_window, WINDOW_SIZE},
};

#[gpui::test]
fn the_board_opens_in_the_window_size(cx: &mut TestAppContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_kit_window(profile::E2E, cx)
        })
        .expect("open the kit");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    let viewport = cx.update(|window, _| window.viewport_size());
    assert_eq!(
        (f32::from(viewport.width), f32::from(viewport.height)),
        WINDOW_SIZE
    );
}

/// The board shows a picker in each column, on the board's colour, and each one works
/// on its own.
#[gpui::test]
fn each_column_of_the_board_has_a_working_colour_picker(cx: &mut TestAppContext) {
    use gpui::Focusable as _;
    use media_tagger_client::kit::COLOR_PICKER_VALUE;

    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_kit_window(profile::E2E, cx)
        })
        .expect("open the kit");
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    let pickers: Vec<_> = (0..2)
        .map(|column| {
            window
                .read_with(&cx, |kit, _| kit.color_picker(column).cloned())
                .expect("the window is open")
                .expect("a picker in the column")
        })
        .collect();
    for picker in &pickers {
        assert_eq!(
            picker.read_with(&cx, |picker, _| picker.value()),
            Some(COLOR_PICKER_VALUE)
        );
    }

    // A key on the first picker's field changes that picker only.
    let field = pickers[0].read_with(&cx, |picker, cx| picker.focus_handle(cx));
    cx.update(|window, cx| window.focus(&field, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("left");
    let value = |index: usize, cx: &mut VisualTestContext| {
        pickers[index].read_with(cx, |picker, _| picker.value())
    };
    assert_ne!(value(0, &mut cx), Some(COLOR_PICKER_VALUE));
    assert_eq!(value(1, &mut cx), Some(COLOR_PICKER_VALUE));

    // The palette switcher restyles the pickers without changing them.
    window
        .update(&mut cx, |kit, _, cx| kit.set_palette(Palette::Primer, cx))
        .expect("the window is open");
    cx.run_until_parked();
    assert_eq!(value(1, &mut cx), Some(COLOR_PICKER_VALUE));
}

#[gpui::test]
fn the_board_scrolls_vertically_and_disclosures_start_settled(cx: &mut TestAppContext) {
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_kit_window(profile::E2E, cx)
        })
        .expect("open the kit");
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();

    let scroll = window
        .read_with(&cx, |kit, _| kit.scroll_handle().clone())
        .expect("the window is open");
    let max_y = f32::from(scroll.max_offset().y);
    assert!(
        max_y > 0.0,
        "the expanded v3.1 kit catalogue should scroll vertically (max_offset.y={max_y})"
    );
    scroll.set_offset(gpui::point(px(0.), px(-max_y.min(200.0))));
    cx.run_until_parked();
    assert!(
        -f32::from(scroll.offset().y) > 0.0,
        "scrolling moves the board vertically"
    );

    for column in 0..2 {
        let (collapsed, expanded) = window
            .read_with(&cx, |kit, _| {
                let (c, e) = kit.disclosures(column).expect("column disclosures");
                (c.clone(), e.clone())
            })
            .expect("the window is open");
        assert!(!collapsed.read_with(&cx, |d, _| d.is_open()));
        assert!(!collapsed.read_with(&cx, |d, cx| d.is_animating(cx)));
        assert!(expanded.read_with(&cx, |d, _| d.is_open()));
        assert!(!expanded.read_with(&cx, |d, cx| d.is_animating(cx)));
    }
}

#[test]
fn a_dialog_of_the_board_draws_over_the_whole_window() {
    if !renderer_available() {
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_kit_window(profile::E2E, cx)
        })
        .expect("open the kit");
    cx.run_until_parked();
    window
        .update(&mut cx, |kit, window, cx| kit.open_dialog(1, window, cx))
        .expect("the window is open");
    // Past the entrance.
    cx.advance_clock(media_tagger_client::theme::MOTION.durations.panel * 2);
    cx.run_until_parked();
    let image = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    if let Some(target) = screenshot_target("kit-dialog-headless.png") {
        image.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }

    let light = Theme::from(ThemeName::Light).tokens();
    let scale = image.width() as f32 / WINDOW_SIZE.0;
    // Inside the small dialog's left padding (`ModalSize::Small` = 460 px), centred in the window.
    let small_width = media_tagger_client::overlay::ModalSize::Small.width(WINDOW_SIZE.0);
    let x = ((WINDOW_SIZE.0 - small_width) / 2.0 + 10.0) * scale;
    let y = WINDOW_SIZE.1 / 2.0 * scale;
    let surface = dialog_visuals(light).background;
    assert_eq!(
        image.get_pixel(x as u32, y as u32).0,
        [surface.r, surface.g, surface.b, 0xff],
        "the dialog surface"
    );
    // The backdrop dims the light column's background.
    let corner = image.get_pixel(image.width() - 2, image.height() - 2).0;
    let background = light.roles.bg_canvas;
    assert_ne!(corner, [background.r, background.g, background.b, 0xff]);
}

#[test]
fn the_board_renders_through_the_headless_renderer() {
    if !renderer_available() {
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_kit_window(profile::E2E, cx)
        })
        .expect("open the kit");
    cx.run_until_parked();
    let image = cx
        .capture_screenshot(window.into())
        .expect("capture the window");

    // The left half is the dark mode's background, the right half the light one's.
    let dark = Theme::from(ThemeName::Dark).tokens().roles.bg_canvas;
    let light = Theme::from(ThemeName::Light).tokens().roles.bg_canvas;
    let at = |x: u32, y: u32| image.get_pixel(x, y).0;
    assert_eq!(at(2, image.height() - 2), [dark.r, dark.g, dark.b, 0xff]);
    assert_eq!(
        at(image.width() - 2, image.height() - 2),
        [light.r, light.g, light.b, 0xff]
    );

    if let Some(target) = screenshot_target("kit-headless.png") {
        image.save(&target).expect("write the screenshot");
        eprintln!("screenshot: {}", target.display());
    }

    // Scrolling to the bottom must keep both columns stretched so the light column keeps
    // its light `bg_canvas` all the way down without exposing the dark root behind it.
    let scroll = window
        .read_with(&cx, |kit, _| kit.scroll_handle().clone())
        .expect("the window is open");
    let max_y = f32::from(scroll.max_offset().y);
    assert!(max_y > 0.0, "the board must scroll vertically");
    scroll.set_offset(gpui::point(px(0.), px(-max_y)));
    cx.run_until_parked();
    let scrolled = cx
        .capture_screenshot(window.into())
        .expect("capture the scrolled window");
    let scrolled_at = |x: u32, y: u32| scrolled.get_pixel(x, y).0;
    assert_eq!(
        scrolled_at(2, scrolled.height() - 2),
        [dark.r, dark.g, dark.b, 0xff],
        "dark column stays dark at max scroll"
    );
    assert_eq!(
        scrolled_at(scrolled.width() - 2, scrolled.height() - 2),
        [light.r, light.g, light.b, 0xff],
        "light column stays light at max scroll"
    );
}

/// The palette switcher draws both columns in each palette: the left half on the dark
/// mode's `surface`, the right half on the light mode's, for all four palettes.
#[test]
fn the_board_renders_every_palette_in_both_modes() {
    if !renderer_available() {
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    let window = cx
        .update(|cx| {
            init_application(ThemeName::Dark, cx)?;
            open_kit_window(profile::E2E, cx)
        })
        .expect("open the kit");
    cx.run_until_parked();
    assert_eq!(
        window
            .update(&mut cx, |kit, _, _| kit.palette())
            .expect("the window is open"),
        Palette::Indigo,
        "the board opens in the active palette"
    );
    for palette in Palette::ALL {
        window
            .update(&mut cx, |kit, _, cx| kit.set_palette(palette, cx))
            .expect("the window is open");
        cx.run_until_parked();
        // Past the slide of the switcher's highlight.
        cx.advance_clock(media_tagger_client::theme::MOTION.durations.panel * 2);
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(window.into())
            .expect("capture the window");
        if let Some(target) = screenshot_target(&format!("kit-{}-headless.png", palette.css_name()))
        {
            image.save(&target).expect("write the screenshot");
            eprintln!("screenshot: {}", target.display());
        }
        let at = |x: u32, y: u32| image.get_pixel(x, y).0;
        for (mode, x) in [(ThemeName::Dark, 2), (ThemeName::Light, image.width() - 2)] {
            let surface = Theme::new(palette, mode).tokens().roles.bg_canvas;
            assert_eq!(
                at(x, image.height() - 2),
                [surface.r, surface.g, surface.b, 0xff],
                "{palette:?} {mode:?}"
            );
        }
    }
}

/// Two light-theme buttons whose fill lets the background through: an active icon
/// button (`bg-primary/12`) at (20, 20) and a disabled primary button
/// (`disabled:opacity-50`) at (20, 80).
struct SeeThrough;

impl Render for SeeThrough {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        app_root(div(), ThemeName::Light)
            .relative()
            .child(
                div().absolute().left(px(20.)).top(px(20.)).child(
                    Button::icon("bulk", IconName::BulkActions, "Bulk")
                        .active(true)
                        .theme(ThemeName::Light),
                ),
            )
            .child(
                div().absolute().left(px(20.)).top(px(80.)).child(
                    Button::new("confirm", "Confirm")
                        .variant(ButtonVariant::Primary)
                        .disabled(true)
                        .theme(ThemeName::Light),
                ),
            )
    }
}

/// CSS draws an outer `box-shadow` only outside the border box; GPUI draws it beneath
/// the whole element. Inside a translucent button the colour must be its fill over the
/// background alone, as in the browser, without the `--shadow-control` showing through.
#[test]
fn a_translucent_button_shows_the_background_and_not_its_shadow() {
    if !renderer_available() {
        return;
    }
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(text_system, Arc::new(Assets), || {
        gpui_platform::current_headless_renderer()
    });
    cx.update(|cx| init_application(ThemeName::Light, cx))
        .expect("initialise");
    let window = cx
        .open_window(size(px(200.), px(140.)), |_, cx| cx.new(|_| SeeThrough))
        .expect("open the window");
    cx.run_until_parked();
    let scale = cx
        .update_window(window.into(), |_, window, _| window.scale_factor())
        .expect("the window is open");
    let image = cx
        .capture_screenshot(window.into())
        .expect("capture the window");
    let at = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
    let roles = Theme::from(ThemeName::Light).tokens().roles;
    // `fill` at `alpha` (0..=1) over the background.
    let over = |fill: Rgba, alpha: f32| {
        let mix = |top: u8, bottom: u8| {
            (f32::from(bottom) + (f32::from(top) - f32::from(bottom)) * alpha).round() as i32
        };
        let background = roles.bg_canvas;
        [
            mix(fill.r, background.r),
            mix(fill.g, background.g),
            mix(fill.b, background.b),
        ]
    };
    let close = |pixel: [u8; 4], expected: [i32; 3], what: &str| {
        for (channel, want) in pixel.iter().zip(expected) {
            assert!(
                (i32::from(*channel) - want).abs() <= 2,
                "{what}: {pixel:?}, expected {expected:?}"
            );
        }
    };
    // Inside the left border, clear of the icon and of the label.
    close(
        at(24., 34.),
        over(
            roles.accent_subtle,
            f32::from(roles.accent_subtle.a) / 255.0,
        ),
        "the active icon button",
    );
    close(
        at(25., 96.),
        over(
            roles.accent,
            media_tagger_client::controls::BUTTON_DISABLED_OPACITY,
        ),
        "the disabled primary button",
    );
}
