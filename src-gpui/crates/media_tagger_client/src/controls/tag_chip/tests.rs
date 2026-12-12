use super::*;
use crate::{
    library::{contrast_ratio, relative_luminance},
    theme::{Theme, ThemeName},
};

fn themes() -> [Theme; 2] {
    [Theme::from(ThemeName::Light), Theme::from(ThemeName::Dark)]
}

#[test]
fn the_size_classes_have_the_planned_heights_and_icons() {
    let sizes: Vec<(f32, f32, f32)> = TagChipSize::ALL
        .iter()
        .map(|size| {
            let metrics = size.metrics();
            (metrics.height, metrics.radius, metrics.icon)
        })
        .collect();
    assert_eq!(
        sizes,
        vec![
            (20.0, 4.0, 12.0),
            (24.0, 5.0, 14.0),
            (27.0, 6.0, 16.0),
            (32.0, 6.0, 18.0),
        ]
    );
    let icons: Vec<f32> = TagChipSize::ALL
        .iter()
        .map(|size| size.metrics().icon_size())
        .collect();
    assert_eq!(icons, vec![12.0, 14.0, 16.0, 18.0]);
}

/// The icon takes its room from the padding: a chip of one line is as tall with an
/// icon as without one, and the icon is centred.
#[test]
fn an_icon_never_makes_a_chip_taller() {
    for size in TagChipSize::ALL {
        let metrics = size.metrics();
        for has_icon in [false, true] {
            let content = if has_icon {
                metrics.line_height.max(metrics.icon)
            } else {
                metrics.line_height
            };
            let outer = content + 2.0 * metrics.padding_y(has_icon) + 2.0 * metrics.border;
            assert_eq!(outer, metrics.height, "{size:?} icon {has_icon}");
            assert_eq!(
                metrics.chip_height(metrics.line_height, has_icon),
                metrics.height
            );
        }
        // The icon sits as far from the left edge as from the top.
        let inset = metrics.padding_left(true) + metrics.border;
        assert_eq!(inset, (metrics.height - metrics.icon) / 2.0);
        // The × fits the height.
        assert!(metrics.remove_size <= metrics.height - 2.0 * metrics.border);
    }
}

#[test]
fn a_wrapped_label_makes_a_taller_chip() {
    let metrics = TagChipSize::List.metrics();
    // 2 lines (32) + 2 * padding_y (9) + 2 * border (2) = 43.
    assert_eq!(metrics.chip_height(2.0 * metrics.line_height, false), 43.0);
    assert_eq!(metrics.chip_height(2.0 * metrics.line_height, true), 43.0);
}

#[test]
fn the_icon_and_the_remove_button_widen_a_chip() {
    for size in TagChipSize::ALL {
        let metrics = size.metrics();
        let plain = metrics.chip_width(50.0, false, false);
        let with_icon = metrics.chip_width(50.0, true, false);
        let removable = metrics.chip_width(50.0, false, true);
        assert!(with_icon > plain - metrics.padding_left, "{size:?}");
        assert_eq!(
            with_icon - plain,
            metrics.icon + metrics.gap + metrics.padding_left(true) - metrics.padding_left
        );
        assert_eq!(
            removable - plain,
            metrics.remove_size + metrics.gap + metrics.padding_right_removable
                - metrics.padding_right
        );
    }
    // The list chip: the text, `px=9` on each side and the 1px border on each side.
    let list = TagChipSize::List.metrics();
    assert_eq!(list.chip_width(40.0, false, false), 40.0 + 18.0 + 2.0);
}

#[test]
fn chip_borders_and_negated_colours_follow_precision_studio() {
    for theme in Theme::ALL {
        let tokens = theme.tokens();
        let roles = &tokens.roles;
        let (default_colors, default_border) = default_tag_chip_colors(roles);
        assert_eq!(
            (
                default_colors.background,
                default_colors.text,
                default_border
            ),
            (roles.bg_elevated, roles.text_primary, roles.border_default)
        );
        let (negated_colors, negated_border) = negated_tag_chip_colors(roles);
        assert_eq!(
            (
                negated_colors.background,
                negated_colors.text,
                negated_border
            ),
            (roles.danger_subtle, roles.danger, roles.danger_border)
        );
        assert_eq!(tag_chip_border(tokens, false), roles.border_default);
        let custom_border = tag_chip_border(tokens, true);
        match tokens.name {
            ThemeName::Dark => assert_eq!(custom_border, CUSTOM_CHIP_BORDER_DARK),
            ThemeName::Light => assert_eq!(custom_border, CUSTOM_CHIP_BORDER_LIGHT),
        }
    }
}

#[test]
fn a_tag_without_colours_keeps_the_look_of_its_place() {
    for theme in themes() {
        let roles = &theme.tokens().roles;
        let themed = (roles.bg_elevated, roles.text_primary);
        let colors = tag_chip_colors(TagStyle::default(), roles, themed, roles.bg_canvas);
        assert_eq!((colors.background, colors.text), themed);
        assert!(!colors.custom_background && !colors.custom_text);
    }
}

#[test]
fn a_tags_own_colours_win_and_a_lone_background_gets_a_readable_ink() {
    for theme in themes() {
        let roles = &theme.tokens().roles;
        let themed = (roles.bg_elevated, roles.text_primary);
        let both = TagStyle {
            text_color: Some(0x11_22_33_ff),
            bg_color: Some(0xaa_bb_cc_ff),
        };
        let colors = tag_chip_colors(both, roles, themed, roles.bg_canvas);
        assert_eq!(colors.background, rgba_of(0xaa_bb_cc_ff));
        assert_eq!(colors.text, rgba_of(0x11_22_33_ff));

        // A text colour alone keeps the theme's fill.
        let text_only = TagStyle {
            text_color: Some(0x11_22_33_ff),
            bg_color: None,
        };
        let colors = tag_chip_colors(text_only, roles, themed, roles.bg_canvas);
        assert_eq!(colors.background, themed.0);
        assert!(!colors.custom_background && colors.custom_text);

        // A background alone: dark ink on a light fill, light ink on a dark one.
        for bg in [
            0xff_ee_aa_ffu32,
            0x10_20_40_ff,
            0xff_00_00_ff,
            0x00_80_00_ff,
        ] {
            let style = TagStyle {
                text_color: None,
                bg_color: Some(bg),
            };
            let colors = tag_chip_colors(style, roles, themed, roles.bg_canvas);
            let ground = relative_luminance([(bg >> 24) as u8, (bg >> 16) as u8, (bg >> 8) as u8]);
            let luminance = |color: Rgba| relative_luminance([color.r, color.g, color.b]);
            let (light, dark) = text_candidates(roles);
            let ratio = |ink: Rgba| contrast_ratio(ground, luminance(ink));
            // The better of the theme's two inks, and readable as large text.
            assert!(colors.text == light || colors.text == dark);
            assert!(ratio(colors.text) >= ratio(light).min(ratio(dark)));
            assert!(
                ratio(colors.text) >= ratio(light).max(ratio(dark)) - 1e-9,
                "{bg:#010x} on {:?}",
                theme.tokens().name
            );
            assert!(ratio(colors.text) >= 3.0, "{bg:#010x}");
            assert!(colors.custom_text);
        }
    }
}

#[test]
fn a_translucent_background_is_read_over_the_surface_it_stands_on() {
    // White at 20 % over the dark theme's surface is still dark, over the light
    // theme's surface it is light: the ink follows.
    let style = TagStyle {
        text_color: None,
        bg_color: Some(0xff_ff_ff_33),
    };
    let dark = Theme::from(ThemeName::Dark);
    let light = Theme::from(ThemeName::Light);
    let on_dark = tag_chip_colors(
        style,
        &dark.tokens().roles,
        (Rgba::TRANSPARENT, Rgba::TRANSPARENT),
        dark.tokens().roles.bg_canvas,
    );
    let on_light = tag_chip_colors(
        style,
        &light.tokens().roles,
        (Rgba::TRANSPARENT, Rgba::TRANSPARENT),
        light.tokens().roles.bg_canvas,
    );
    let luminance = |color: Rgba| relative_luminance([color.r, color.g, color.b]);
    assert!(luminance(on_dark.text) > 0.5);
    assert!(luminance(on_light.text) < 0.5);
}

#[test]
fn the_candidates_are_light_then_dark_in_both_themes() {
    for theme in themes() {
        let (light, dark) = text_candidates(&theme.tokens().roles);
        assert!(
            relative_luminance([light.r, light.g, light.b])
                >= relative_luminance([dark.r, dark.g, dark.b])
        );
    }
}

/// The badge of a tag's category in the tags page's list: its background with its text
/// colour, a tint of its text colour, or the accent tone, in both themes.
#[test]
fn a_category_badge_takes_its_background_its_text_tint_or_the_accent() {
    for theme in themes() {
        let roles = &theme.tokens().roles;
        let surface = roles.bg_surface;
        let accent = roles.accent_text;
        const BACKGROUND: u32 = 0x3366_ccff;
        const TEXT: u32 = 0xcc88_00ff;

        // A background: the fill is it, the ink the category's text colour.
        let (fill, ink) = category_badge_colors((Some(TEXT), Some(BACKGROUND)), roles, surface);
        assert_eq!((fill, ink), (rgba_of(BACKGROUND), rgba_of(TEXT)));
        // A background alone: the ink is computed to read on it.
        let (fill, ink) = category_badge_colors((None, Some(BACKGROUND)), roles, surface);
        assert_eq!(fill, rgba_of(BACKGROUND));
        let (light, dark) = text_candidates(roles);
        assert!([light, dark].contains(&ink));

        // Only a text colour: that colour at the badge's share is the fill.
        let (fill, ink) = category_badge_colors((Some(TEXT), None), roles, surface);
        assert_eq!(
            fill,
            rgba_of(TEXT).with_alpha_percent(CATEGORY_BADGE_TINT_PERCENT)
        );
        assert_eq!(ink, rgba_of(TEXT));

        // No colours: the accent tone.
        let (fill, ink) = category_badge_colors((None, None), roles, surface);
        assert_eq!(
            (fill, ink),
            (
                accent.with_alpha_percent(CATEGORY_BADGE_TINT_PERCENT),
                accent
            )
        );
    }
}
