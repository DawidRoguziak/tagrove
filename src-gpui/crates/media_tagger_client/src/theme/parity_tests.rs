//! The token constants against the Solid stylesheet (`src/styles.css`), as its values
//! stood when the Solid interface was removed (epic E22). Until then this module parsed
//! the stylesheet and failed when a value differed on either side; the tables below are
//! what that parse gave on its last green run (resolved `var()`, `color-mix()` and
//! `rgb()`), so a token changed in Rust alone still fails here.

use std::{collections::BTreeSet, time::Duration};

use super::{
    CubicBezier, Rgba, Shadow, ThemeName, ThemeTokens, DARK, LIGHT, MOTION, RADII, TYPOGRAPHY,
};

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba { r, g, b, a }
}

const LIGHT_COLORS: [(&str, Rgba); 40] = [
    ("--color-favorite", rgba(198, 75, 87, 255)),
    ("--color-primary", rgba(8, 127, 91, 255)),
    ("--color-primary-text", rgba(7, 108, 77, 255)),
    ("--color-primary-content", rgba(255, 255, 255, 255)),
    ("--color-secondary", rgba(8, 127, 91, 255)),
    ("--color-secondary-content", rgba(255, 255, 255, 255)),
    ("--color-accent", rgba(8, 127, 91, 255)),
    ("--color-accent-content", rgba(255, 255, 255, 255)),
    ("--color-neutral", rgba(23, 36, 30, 255)),
    ("--color-neutral-content", rgba(255, 255, 255, 255)),
    ("--color-base-100", rgba(255, 255, 255, 255)),
    ("--color-base-200", rgba(244, 246, 245, 255)),
    ("--color-base-300", rgba(232, 238, 235, 255)),
    ("--color-base-content", rgba(23, 36, 30, 255)),
    ("--color-info", rgba(40, 98, 126, 255)),
    ("--color-info-content", rgba(255, 255, 255, 255)),
    ("--color-success", rgba(40, 98, 59, 255)),
    ("--color-success-content", rgba(255, 255, 255, 255)),
    ("--color-warning", rgba(128, 90, 18, 255)),
    ("--color-warning-content", rgba(255, 255, 255, 255)),
    ("--color-error", rgba(177, 60, 56, 255)),
    ("--color-error-content", rgba(255, 255, 255, 255)),
    ("--media-gif-bg", rgba(29, 78, 216, 255)),
    ("--media-gif-content", rgba(255, 255, 255, 255)),
    ("--media-video-bg", rgba(109, 40, 217, 255)),
    ("--media-video-content", rgba(255, 255, 255, 255)),
    ("--text-muted", rgba(82, 99, 90, 255)),
    ("--border-soft", rgba(204, 215, 208, 255)),
    ("--border-strong", rgba(204, 215, 208, 255)),
    ("--gallery-group-bg", rgba(8, 127, 91, 41)),
    ("--gallery-group-edge", rgba(0, 0, 0, 0)),
    ("--bg-0", rgba(244, 246, 245, 255)),
    ("--bg-1", rgba(244, 246, 245, 255)),
    ("--bg-2", rgba(255, 255, 255, 255)),
    ("--surface-solid", rgba(255, 255, 255, 255)),
    ("--surface-muted", rgba(244, 246, 245, 255)),
    ("--surface-raised", rgba(232, 238, 235, 255)),
    ("--window-chrome-bg", rgba(255, 255, 255, 255)),
    ("--tagator-suggestion-active-bg", rgba(220, 237, 232, 255)),
    ("--tagator-suggestion-active-ring", rgba(8, 127, 91, 255)),
];
const LIGHT_SHADOWS: [(&str, &[Shadow]); 11] = [
    (
        "--field-shadow",
        &[Shadow {
            inset: true,
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 1.0,
            color: rgba(204, 215, 208, 255),
        }],
    ),
    (
        "--field-shadow-focus",
        &[
            Shadow {
                inset: true,
                offset_x: 0.0,
                offset_y: 0.0,
                blur: 0.0,
                spread: 1.0,
                color: rgba(8, 127, 91, 255),
            },
            Shadow {
                inset: false,
                offset_x: 0.0,
                offset_y: 0.0,
                blur: 0.0,
                spread: 2.0,
                color: rgba(8, 127, 91, 64),
            },
        ],
    ),
    (
        "--shadow-topbar",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 0.0,
            spread: 0.0,
            color: rgba(204, 215, 208, 255),
        }],
    ),
    ("--shadow-surface", &[]),
    (
        "--shadow-floating",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 4.0,
            blur: 16.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 31),
        }],
    ),
    (
        "--shadow-popover",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 8.0,
            blur: 24.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 51),
        }],
    ),
    (
        "--shadow-modal",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 16.0,
            blur: 48.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 71),
        }],
    ),
    (
        "--shadow-control",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 20),
        }],
    ),
    ("--shadow-tile", &[]),
    (
        "--shadow-tile-hover",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 1.0,
            color: rgba(204, 215, 208, 255),
        }],
    ),
    ("--shadow-chip", &[]),
];
const DARK_COLORS: [(&str, Rgba); 40] = [
    ("--color-favorite", rgba(217, 93, 103, 255)),
    ("--color-primary", rgba(16, 185, 129, 255)),
    ("--color-primary-text", rgba(16, 185, 129, 255)),
    ("--color-primary-content", rgba(6, 37, 27, 255)),
    ("--color-secondary", rgba(52, 211, 153, 255)),
    ("--color-secondary-content", rgba(16, 24, 18, 255)),
    ("--color-accent", rgba(16, 185, 129, 255)),
    ("--color-accent-content", rgba(6, 37, 27, 255)),
    ("--color-neutral", rgba(16, 18, 20, 255)),
    ("--color-neutral-content", rgba(244, 246, 245, 255)),
    ("--color-base-100", rgba(32, 34, 36, 255)),
    ("--color-base-200", rgba(20, 22, 24, 255)),
    ("--color-base-300", rgba(35, 37, 40, 255)),
    ("--color-base-content", rgba(244, 246, 245, 255)),
    ("--color-info", rgba(137, 190, 215, 255)),
    ("--color-info-content", rgba(16, 32, 43, 255)),
    ("--color-success", rgba(131, 201, 148, 255)),
    ("--color-success-content", rgba(16, 32, 23, 255)),
    ("--color-warning", rgba(224, 184, 108, 255)),
    ("--color-warning-content", rgba(36, 27, 12, 255)),
    ("--color-error", rgba(238, 151, 144, 255)),
    ("--color-error-content", rgba(43, 17, 16, 255)),
    ("--media-gif-bg", rgba(29, 78, 216, 255)),
    ("--media-gif-content", rgba(255, 255, 255, 255)),
    ("--media-video-bg", rgba(109, 40, 217, 255)),
    ("--media-video-content", rgba(255, 255, 255, 255)),
    ("--text-muted", rgba(165, 176, 170, 255)),
    ("--border-soft", rgba(44, 46, 49, 255)),
    ("--border-strong", rgba(44, 46, 49, 255)),
    ("--gallery-group-bg", rgba(32, 56, 43, 255)),
    ("--gallery-group-edge", rgba(82, 115, 92, 255)),
    ("--bg-0", rgba(20, 22, 24, 255)),
    ("--bg-1", rgba(20, 22, 24, 255)),
    ("--bg-2", rgba(32, 34, 36, 255)),
    ("--surface-solid", rgba(32, 34, 36, 255)),
    ("--surface-muted", rgba(20, 22, 24, 255)),
    ("--surface-raised", rgba(35, 37, 40, 255)),
    ("--window-chrome-bg", rgba(32, 34, 36, 255)),
    ("--tagator-suggestion-active-bg", rgba(30, 55, 49, 255)),
    ("--tagator-suggestion-active-ring", rgba(16, 185, 129, 255)),
];
const DARK_SHADOWS: [(&str, &[Shadow]); 11] = [
    (
        "--field-shadow",
        &[Shadow {
            inset: true,
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 1.0,
            color: rgba(44, 46, 49, 255),
        }],
    ),
    (
        "--field-shadow-focus",
        &[
            Shadow {
                inset: true,
                offset_x: 0.0,
                offset_y: 0.0,
                blur: 0.0,
                spread: 1.0,
                color: rgba(16, 185, 129, 255),
            },
            Shadow {
                inset: false,
                offset_x: 0.0,
                offset_y: 0.0,
                blur: 0.0,
                spread: 2.0,
                color: rgba(16, 185, 129, 64),
            },
        ],
    ),
    (
        "--shadow-topbar",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 0.0,
            spread: 0.0,
            color: rgba(44, 46, 49, 255),
        }],
    ),
    ("--shadow-surface", &[]),
    (
        "--shadow-floating",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 4.0,
            blur: 16.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 31),
        }],
    ),
    (
        "--shadow-popover",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 8.0,
            blur: 24.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 51),
        }],
    ),
    (
        "--shadow-modal",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 16.0,
            blur: 48.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 71),
        }],
    ),
    (
        "--shadow-control",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 2.0,
            spread: 0.0,
            color: rgba(0, 0, 0, 20),
        }],
    ),
    ("--shadow-tile", &[]),
    (
        "--shadow-tile-hover",
        &[Shadow {
            inset: false,
            offset_x: 0.0,
            offset_y: 0.0,
            blur: 0.0,
            spread: 1.0,
            color: rgba(44, 46, 49, 255),
        }],
    ),
    ("--shadow-chip", &[]),
];

/// `--radius-*`, the same in both themes.
const RADII_PX: [(&str, f32); 7] = [
    ("--radius-selector", 6.0),
    ("--radius-field", 6.0),
    ("--radius-box", 8.0),
    ("--radius-tile", 4.0),
    ("--radius-control", 6.0),
    ("--radius-surface", 8.0),
    ("--radius-panel", 8.0),
];

/// Every custom property the theme blocks, `:root` and `[data-theme]` declared, the same
/// names in both themes.
const DECLARED: [&str; 74] = [
    "--color-favorite",
    "--color-primary",
    "--color-primary-text",
    "--color-primary-content",
    "--color-secondary",
    "--color-secondary-content",
    "--color-accent",
    "--color-accent-content",
    "--color-neutral",
    "--color-neutral-content",
    "--color-base-100",
    "--color-base-200",
    "--color-base-300",
    "--color-base-content",
    "--color-info",
    "--color-info-content",
    "--color-success",
    "--color-success-content",
    "--color-warning",
    "--color-warning-content",
    "--color-error",
    "--color-error-content",
    "--media-gif-bg",
    "--media-gif-content",
    "--media-video-bg",
    "--media-video-content",
    "--radius-selector",
    "--radius-field",
    "--radius-box",
    "--depth",
    "--noise",
    "--p",
    "--pc",
    "--s",
    "--bc",
    "--b1",
    "--b2",
    "--b3",
    "--su",
    "--radius-tile",
    "--radius-control",
    "--radius-surface",
    "--radius-panel",
    "--motion-feedback",
    "--motion-entrance",
    "--motion-exit",
    "--motion-ease",
    "--bg-0",
    "--bg-1",
    "--bg-2",
    "--surface-solid",
    "--surface-muted",
    "--surface-raised",
    "--window-chrome-bg",
    "--field-shadow",
    "--field-shadow-focus",
    "--tagator-suggestion-active-bg",
    "--tagator-suggestion-active-ring",
    "--shadow-topbar",
    "--shadow-surface",
    "--shadow-floating",
    "--shadow-popover",
    "--shadow-modal",
    "--shadow-control",
    "--shadow-tile",
    "--shadow-tile-hover",
    "--shadow-chip",
    "--text-muted",
    "--color-primary-text",
    "--gallery-group-bg",
    "--gallery-group-edge",
    "--border-soft",
    "--border-strong",
    "--select-chevron",
];

/// Custom properties of the stylesheet that are not tokens of this module, and why.
const NOT_CARRIED: [(&str, &str); 11] = [
    (
        "--p",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--pc",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--s",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--bc",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--b1",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--b2",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--b3",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--su",
        "oklch channels for the native video player bridge (E21)",
    ),
    (
        "--select-chevron",
        "an icon, drawn by the select control (E05)",
    ),
    ("--depth", "DaisyUI depth effect, off (it was 0)"),
    ("--noise", "DaisyUI noise effect, off (it was 0)"),
];

const MOTION_TOKENS: [&str; 4] = [
    "--motion-feedback",
    "--motion-entrance",
    "--motion-exit",
    "--motion-ease",
];

/// The colours and the shadows of one theme, by custom property.
type Frozen = (
    &'static [(&'static str, Rgba)],
    &'static [(&'static str, &'static [Shadow])],
);

fn frozen(theme: ThemeName) -> Frozen {
    match theme {
        ThemeName::Light => (&LIGHT_COLORS, &LIGHT_SHADOWS),
        ThemeName::Dark => (&DARK_COLORS, &DARK_SHADOWS),
    }
}

/// Every difference between the frozen tables and the constants `themes`, `RADII` and
/// `MOTION`.
fn parity_problems(themes: [&ThemeTokens; 2]) -> Vec<String> {
    let mut problems = Vec::new();
    for tokens in themes {
        let theme = tokens.name.css_name();
        let (colors, shadows) = frozen(tokens.name);
        let mut carried = BTreeSet::new();
        let colour_entries = tokens.colors.css_entries();
        if colour_entries.len() != colors.len() {
            problems.push(format!(
                "{theme}: {} colours, the stylesheet had {}",
                colour_entries.len(),
                colors.len()
            ));
        }
        for (name, expected) in colour_entries {
            carried.insert(name);
            match colors.iter().find(|(css, _)| *css == name) {
                Some((_, actual)) if *actual == expected => {}
                Some((_, actual)) => problems.push(format!(
                    "{theme} {name}: styles.css {actual:?}, Rust {expected:?}"
                )),
                None => problems.push(format!("{theme} {name}: not in the stylesheet")),
            }
        }
        for (name, expected) in tokens.shadows.css_entries() {
            carried.insert(name);
            match shadows.iter().find(|(css, _)| *css == name) {
                Some((_, actual)) if *actual == expected => {}
                Some((_, actual)) => problems.push(format!(
                    "{theme} {name}: styles.css {actual:?}, Rust {expected:?}"
                )),
                None => problems.push(format!("{theme} {name}: not in the stylesheet")),
            }
        }
        for (name, expected) in RADII.css_entries() {
            carried.insert(name);
            match RADII_PX.iter().find(|(css, _)| *css == name) {
                Some((_, actual)) if *actual == expected => {}
                Some((_, actual)) => problems.push(format!(
                    "{theme} {name}: styles.css {actual}px, Rust {expected}px"
                )),
                None => problems.push(format!("{theme} {name}: not in the stylesheet")),
            }
        }
        carried.extend(MOTION_TOKENS);
        let ignored: BTreeSet<&str> = NOT_CARRIED.iter().map(|(name, _)| *name).collect();
        for name in DECLARED {
            if !carried.contains(name) && !ignored.contains(name) {
                problems.push(format!(
                    "{theme} {name} is in styles.css but not in media_tagger_client::theme"
                ));
            }
        }
    }
    let durations: [(&str, Duration, Duration); 5] = [
        (
            "--motion-feedback",
            Duration::from_millis(100),
            MOTION.feedback,
        ),
        (
            "--motion-entrance",
            Duration::from_millis(150),
            MOTION.entrance,
        ),
        ("--motion-exit", Duration::from_millis(100), MOTION.exit),
        (
            "--modal-entrance",
            Duration::from_millis(75),
            MOTION.lightbox_entrance,
        ),
        (
            "--modal-exit",
            Duration::from_millis(50),
            MOTION.lightbox_exit,
        ),
    ];
    for (name, actual, expected) in durations {
        if actual != expected {
            problems.push(format!("{name}: styles.css {actual:?}, Rust {expected:?}"));
        }
    }
    let ease = CubicBezier {
        x1: 0.2,
        y1: 0.0,
        x2: 0.0,
        y2: 1.0,
    };
    if MOTION.ease != ease {
        problems.push(format!(
            "--motion-ease: styles.css {ease:?}, Rust {:?}",
            MOTION.ease
        ));
    }
    problems
}

#[test]
fn the_constants_match_the_frozen_stylesheet() {
    let problems = parity_problems([&LIGHT, &DARK]);

    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn a_colour_changed_only_in_rust_fails() {
    let mut light = LIGHT;
    light.colors.error = Rgba::hex(0xb13c39);

    let problems = parity_problems([&light, &DARK]);

    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(
        problems[0].starts_with("light --color-error:"),
        "{problems:#?}"
    );
}

#[test]
fn every_declared_token_is_carried_or_named_as_not_carried() {
    let carried: BTreeSet<&str> = LIGHT
        .colors
        .css_entries()
        .iter()
        .map(|(name, _)| *name)
        .chain(LIGHT.shadows.css_entries().iter().map(|(name, _)| *name))
        .chain(RADII.css_entries().iter().map(|(name, _)| *name))
        .chain(MOTION_TOKENS)
        .chain(NOT_CARRIED.iter().map(|(name, _)| *name))
        .collect();
    // `--color-primary-text` is declared by the theme block and again by `[data-theme]`.
    let declared: BTreeSet<&str> = DECLARED.into_iter().collect();
    let missing: Vec<_> = declared.difference(&carried).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn the_light_and_dark_themes_differ_where_the_stylesheet_does() {
    assert_ne!(LIGHT.colors.base_200, DARK.colors.base_200);
    assert_eq!(LIGHT.colors.media_gif_bg, DARK.colors.media_gif_bg);
    assert_eq!(
        DARK.colors.bg_1, DARK.colors.base_200,
        "the application background"
    );
    assert!(!LIGHT.colors.gallery_group_bg.is_opaque());
    assert!(DARK.colors.gallery_group_bg.is_opaque());
}

/// The type scale of the stylesheet: `@theme` (`--text-sm: 13px`, `--text-base: 13px`,
/// `--text-lg: 18px`, `--text-2xl: 24px`, `--font-mono`), `:root` (`font-family`,
/// `font-size: 16px`, `line-height: 1.5`), `body { font-size: 13px }`, `h1 { font-size:
/// 24px }`, `h2, h3 { font-size: 18px }` and `h1, h2, h3 { font-weight: 650; letter-spacing:
/// -0.025em }`.
#[test]
fn the_type_scale_matches_the_frozen_stylesheet() {
    assert_eq!(
        (
            TYPOGRAPHY.sm.size,
            TYPOGRAPHY.base.size,
            TYPOGRAPHY.lg.size,
            TYPOGRAPHY.xxl.size
        ),
        (13.0, 13.0, 18.0, 24.0)
    );
    assert_eq!(
        TYPOGRAPHY.mono,
        ["JetBrains Mono", "Noto Sans Mono", "monospace"]
    );
    assert_eq!(
        TYPOGRAPHY.sans,
        [
            "Inter",
            "-apple-system",
            "BlinkMacSystemFont",
            "SF Pro Text",
            "Segoe UI Variable Text",
            "Segoe UI",
            "Noto Sans",
            "sans-serif",
        ]
    );
    assert_eq!(
        (TYPOGRAPHY.root_size, TYPOGRAPHY.root_line_height),
        (16.0, 1.5)
    );
    assert_eq!(TYPOGRAPHY.body_size, 13.0);
    assert_eq!((TYPOGRAPHY.h1_size, TYPOGRAPHY.h2_size), (24.0, 18.0));
    assert_eq!(TYPOGRAPHY.heading_weight, 650.0);
    assert_eq!(TYPOGRAPHY.heading_letter_spacing, -0.025);
}

/// `text-xs`, `text-xl`, every line height and the font weights are Tailwind's defaults
/// (`node_modules/tailwindcss/theme.css`, as installed when the Solid interface was
/// removed): `--text-xs: 0.75rem`, `--text-xl: 1.25rem`, line heights `calc(1 / 0.75)`,
/// `calc(1.25 / 0.875)`, `calc(1.5 / 1)`, `calc(1.75 / 1.125)`, `calc(1.75 / 1.25)`,
/// `calc(2 / 1.5)` and weights 500, 600 and 700.
#[test]
fn tailwind_defaults_match_the_frozen_tailwind_theme() {
    assert_eq!(TYPOGRAPHY.xs.size, 0.75 * TYPOGRAPHY.root_size);
    assert_eq!(TYPOGRAPHY.xl.size, 1.25 * TYPOGRAPHY.root_size);
    for (name, step, line_height) in [
        ("--text-xs", TYPOGRAPHY.xs, 1.0 / 0.75),
        ("--text-sm", TYPOGRAPHY.sm, 1.25 / 0.875),
        ("--text-base", TYPOGRAPHY.base, 1.5 / 1.0),
        ("--text-lg", TYPOGRAPHY.lg, 1.75 / 1.125),
        ("--text-xl", TYPOGRAPHY.xl, 1.75 / 1.25),
        ("--text-2xl", TYPOGRAPHY.xxl, 2.0 / 1.5),
    ] {
        assert!(
            (step.line_height - line_height).abs() < 1e-6,
            "{name}: Tailwind {line_height}, Rust {}",
            step.line_height
        );
    }
    assert_eq!(
        (
            TYPOGRAPHY.weight_medium,
            TYPOGRAPHY.weight_semibold,
            TYPOGRAPHY.weight_bold
        ),
        (500.0, 600.0, 700.0)
    );
}
