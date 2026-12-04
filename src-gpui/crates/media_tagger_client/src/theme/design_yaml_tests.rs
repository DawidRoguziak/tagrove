//! The tokens against the design files of design v2 (`docs/design/`, plan
//! new-design-v2, D3). The colour YAML of each `design-system-*.md` is canonical: every
//! role of every palette and mode in `tokens.rs` must equal it, and every role there
//! must be one of [`ColorRoles`]. The radii and motion of the files are pinned too;
//! the type scale is pinned to its values until the fonts change (E2).
//!
//! The files are read with `include_str!` and a small line parser of the three blocks
//! used here, not a YAML library: the blocks are flat maps of quoted colours, numbers
//! with `px` and `ms`, and curve names.

use std::time::Duration;

use super::{
    ColorRoles, CubicBezier, Palette, Rgba, Shadow, ThemeName, ThemeTokens, MOTION, RADII,
    TYPOGRAPHY,
};

const DESIGN_FILES: [(Palette, &str); 4] = [
    (
        Palette::Indigo,
        include_str!("../../../../../docs/design/design-system-indigo.md"),
    ),
    (
        Palette::Primer,
        include_str!("../../../../../docs/design/design-system-primer.md"),
    ),
    (
        Palette::Obsidian,
        include_str!("../../../../../docs/design/design-system-obsidian.md"),
    ),
    (
        Palette::TealCoral,
        include_str!("../../../../../docs/design/design-system-teal-coral.md"),
    ),
];

/// One `key: value` line of a YAML block, with the names of the maps it lies in
/// (`["colors", "light"]` for `colors.light.primary`).
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    path: Vec<String>,
    key: String,
    value: String,
}

/// The entries of the fenced ```yaml block of `text` that starts with `top:`. Nesting
/// is read from the indentation; a line `name:` with nothing after it opens a map.
fn yaml_block(text: &str, top: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut found = false;
    let mut in_block = false;
    // Indentation and name of each open map.
    let mut open: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        if !in_block {
            in_block = line.trim() == "```yaml";
            continue;
        }
        if line.trim() == "```" {
            if found {
                break;
            }
            // Another block: look for the next one.
            in_block = false;
            open.clear();
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let (key, value) = line
            .trim()
            .split_once(':')
            .unwrap_or_else(|| panic!("not a YAML entry: {line:?}"));
        while open.last().is_some_and(|(depth, _)| *depth >= indent) {
            open.pop();
        }
        if open.is_empty() {
            found = key == top;
        }
        let value = value.trim();
        if value.is_empty() {
            open.push((indent, key.to_owned()));
        } else if found {
            entries.push(Entry {
                path: open.iter().map(|(_, name)| name.clone()).collect(),
                key: key.to_owned(),
                value: value.trim_matches('"').to_owned(),
            });
        }
    }
    assert!(found, "no `{top}:` block");
    entries
}

fn hex(value: &str) -> Rgba {
    let digits = value
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6)
        .unwrap_or_else(|| panic!("not #RRGGBB: {value:?}"));
    Rgba::hex(u32::from_str_radix(digits, 16).unwrap_or_else(|_| panic!("{value:?}")))
}

fn number_with_unit(value: &str, unit: &str) -> f32 {
    value
        .strip_suffix(unit)
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("not a number of {unit}: {value:?}"))
}

#[test]
fn the_parser_reads_nested_maps_and_skips_other_blocks() {
    let text = "intro\n```yaml\nrounded:\n  sm: 6px\n```\n\n```yaml\ncolors:\n  accent: \"#F59E0B\"\n  light:\n    primary: \"#3525CD\"\n  dark:\n    primary: \"#C3C0FF\"\n```\n";
    let entry = |path: &[&str], key: &str, value: &str| Entry {
        path: path.iter().map(|name| name.to_string()).collect(),
        key: key.to_owned(),
        value: value.to_owned(),
    };
    assert_eq!(
        yaml_block(text, "colors"),
        [
            entry(&["colors"], "accent", "#F59E0B"),
            entry(&["colors", "light"], "primary", "#3525CD"),
            entry(&["colors", "dark"], "primary", "#C3C0FF"),
        ]
    );
    assert_eq!(
        yaml_block(text, "rounded"),
        [entry(&["rounded"], "sm", "6px")]
    );
    assert_eq!(hex("#0e0D16"), Rgba::hex(0x0e0d16));
}

/// Named colours read from a design file.
type NamedColours = Vec<(String, Rgba)>;

/// The roles of the YAML of one palette and mode, and the palette's shared colours.
fn yaml_roles(text: &str, mode: ThemeName) -> (NamedColours, NamedColours) {
    let mut roles = Vec::new();
    let mut shared = Vec::new();
    for entry in yaml_block(text, "colors") {
        match entry.path.as_slice() {
            [_] => shared.push((entry.key, hex(&entry.value))),
            [_, map] if map == mode.css_name() => roles.push((entry.key, hex(&entry.value))),
            [_, map] if map == "light" || map == "dark" => {}
            path => panic!("unexpected colours map {path:?}"),
        }
    }
    (roles, shared)
}

#[test]
fn every_role_of_every_palette_and_mode_is_the_design_file_s() {
    let mut problems = Vec::new();
    for (palette, text) in DESIGN_FILES {
        for mode in ThemeName::ALL {
            let tokens = ThemeTokens::of(palette, mode);
            let theme = format!("{} {}", palette.css_name(), mode.css_name());
            let (roles, shared) = yaml_roles(text, mode);
            let ours = tokens.roles.yaml_entries();
            assert_eq!(roles.len(), ours.len(), "{theme}: number of roles");
            for (name, rust) in ours {
                match roles.iter().find(|(yaml, _)| yaml == name) {
                    Some((_, yaml)) if *yaml == rust => {}
                    Some((_, yaml)) => {
                        problems.push(format!("{theme} {name}: YAML {yaml:?}, Rust {rust:?}"))
                    }
                    None => problems.push(format!("{theme} {name}: not in the YAML")),
                }
            }
            for (name, _) in &roles {
                if !ours.iter().any(|(rust, _)| rust == name) {
                    problems.push(format!("{theme} {name}: no field of ColorRoles"));
                }
            }
            assert_eq!(shared.len(), 3, "{theme}: shared colours");
            for (name, rust) in tokens.roles.shared_entries() {
                match shared.iter().find(|(yaml, _)| yaml == name) {
                    Some((_, yaml)) if *yaml == rust => {}
                    other => {
                        problems.push(format!("{theme} {name}: YAML {other:?}, Rust {rust:?}"))
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_older_colour_names_are_derived_from_the_roles() {
    for tokens in ThemeTokens::ALL {
        let ColorRoles {
            primary,
            surface,
            on_surface,
            on_surface_variant,
            outline_variant,
            ..
        } = tokens.roles;
        let colors = &tokens.colors;
        let card = match tokens.name {
            ThemeName::Light => tokens.roles.surface_container_lowest,
            ThemeName::Dark => tokens.roles.surface_container,
        };
        assert_eq!(*colors, super::derive_colors(&tokens.roles, tokens.name));
        assert_eq!((colors.primary, colors.primary_text), (primary, primary));
        assert_eq!((colors.bg_1, colors.base_200), (surface, surface));
        assert_eq!(
            (
                colors.base_100,
                colors.surface_solid,
                colors.window_chrome_bg
            ),
            (card, card, card)
        );
        assert_eq!(colors.base_content, on_surface);
        assert_eq!(colors.text_muted, on_surface_variant);
        assert_eq!(
            (colors.border_soft, colors.border_strong),
            (outline_variant, outline_variant)
        );
        assert_eq!(colors.favorite, tokens.roles.accent);
        // The backdrop colour stays dark in both modes.
        let neutral = match tokens.name {
            ThemeName::Light => tokens.roles.inverse_surface,
            ThemeName::Dark => tokens.roles.surface_container_lowest,
        };
        assert_eq!(colors.neutral, neutral);
        assert_eq!(colors.gallery_group_bg, primary.with_alpha_percent(16));
        assert_eq!(
            colors.tagator_suggestion_active_bg,
            primary.mix_srgb(14, card)
        );
    }
}

#[test]
fn radii_are_the_design_system_s() {
    let mut expected: Vec<(String, f32)> = Vec::new();
    for (_, text) in DESIGN_FILES {
        let rounded: Vec<(String, f32)> = yaml_block(text, "rounded")
            .into_iter()
            .map(|entry| (entry.key, number_with_unit(&entry.value, "px")))
            .collect();
        if expected.is_empty() {
            expected = rounded;
        } else {
            assert_eq!(rounded, expected, "every design file has the same radii");
        }
    }
    let ours = [
        ("sm", RADII.sm),
        ("DEFAULT", RADII.md),
        ("md", RADII.md),
        ("lg", RADII.lg),
        ("xl", RADII.xl),
        ("full", RADII.full),
    ];
    assert_eq!(
        expected,
        ours.map(|(name, radius)| (name.to_owned(), radius))
            .to_vec()
    );
    // The older names until E9.
    assert_eq!(
        (RADII.selector, RADII.field, RADII.control),
        (RADII.sm, RADII.sm, RADII.sm)
    );
    assert_eq!(
        (RADII.box_, RADII.tile, RADII.surface, RADII.panel),
        (RADII.lg, RADII.lg, RADII.lg, RADII.lg)
    );
}

#[test]
fn motion_is_the_design_system_s_and_the_lightbox_keeps_its_own() {
    const EASE_ENTRANCE: CubicBezier = CubicBezier {
        x1: 0.2,
        y1: 0.0,
        x2: 0.0,
        y2: 1.0,
    };
    const EASE_EXIT: CubicBezier = CubicBezier {
        x1: 0.3,
        y1: 0.0,
        x2: 1.0,
        y2: 1.0,
    };
    let curve = |value: &str| match value {
        "ease-out" => CubicBezier::EASE_OUT,
        "cubic-bezier(0.2, 0, 0, 1)" => EASE_ENTRANCE,
        "cubic-bezier(0.3, 0, 1, 1)" => EASE_EXIT,
        other => panic!("unknown timing function {other:?}"),
    };
    for (palette, text) in DESIGN_FILES {
        let motion = yaml_block(text, "motion");
        let value = |state: &str, key: &str| {
            motion
                .iter()
                .find(|entry| {
                    entry.path.last().map(String::as_str) == Some(state) && entry.key == key
                })
                .map(|entry| entry.value.clone())
                .unwrap_or_else(|| panic!("{}: no motion.{state}.{key}", palette.css_name()))
        };
        let duration = |state: &str| {
            Duration::from_millis(number_with_unit(&value(state, "duration"), "ms") as u64)
        };
        for state in ["state-change", "surface-enter", "surface-exit"] {
            assert_eq!(value(state, "delay"), "0ms");
        }
        assert_eq!(duration("state-change"), MOTION.feedback);
        assert_eq!(duration("surface-enter"), MOTION.entrance);
        assert_eq!(duration("surface-exit"), MOTION.exit);
        assert_eq!(
            curve(&value("state-change", "timingFunction")),
            MOTION.feedback_ease
        );
        assert_eq!(
            curve(&value("surface-enter", "timingFunction")),
            MOTION.ease
        );
        assert_eq!(
            curve(&value("surface-exit", "timingFunction")),
            MOTION.exit_ease
        );
    }
    assert_eq!(
        (MOTION.feedback, MOTION.entrance, MOTION.exit),
        (
            Duration::from_millis(120),
            Duration::from_millis(220),
            Duration::from_millis(150)
        )
    );
    // The lightbox's backdrop keeps its timings (plan new-design-v2, D19).
    assert_eq!(
        (MOTION.lightbox_entrance, MOTION.lightbox_exit),
        (Duration::from_millis(75), Duration::from_millis(50))
    );
}

/// "Elevation & Depth": in the light mode floating toolbars and menus take a soft
/// ambient shadow of the palette's ink, `0 8px 24px -4px` at 8 %; the dark mode keeps
/// modest drop shadows. Fields and hovered tiles are outlined with `outline_variant`.
#[test]
fn shadows_follow_the_design_system() {
    for tokens in ThemeTokens::ALL {
        let shadows = &tokens.shadows;
        let border = tokens.roles.outline_variant;
        assert_eq!(shadows.field, [Shadow::ring(true, 1.0, border)]);
        assert_eq!(shadows.tile_hover, [Shadow::ring(false, 1.0, border)]);
        assert_eq!(shadows.field_focus[0].color, tokens.roles.primary);
        match tokens.name {
            ThemeName::Light => {
                let ambient = [Shadow::ambient(
                    8.0,
                    24.0,
                    -4.0,
                    tokens.roles.on_surface.with_alpha_percent(8),
                )];
                assert_eq!(
                    (shadows.floating, shadows.popover),
                    (&ambient[..], &ambient[..])
                );
            }
            ThemeName::Dark => {
                for shadow in shadows.floating.iter().chain(shadows.popover) {
                    assert!(!shadow.inset && shadow.color.a <= 51, "{shadow:?}");
                }
            }
        }
    }
    // The Indigo light ink is the design system's rgba(27, 27, 36, 0.08).
    assert_eq!(
        ThemeTokens::of(Palette::Indigo, ThemeName::Light)
            .shadows
            .floating[0]
            .color,
        Rgba {
            r: 27,
            g: 27,
            b: 36,
            a: 20
        }
    );
}

/// The type scale of the removed stylesheet, kept until the fonts of design v2 (E2): `@theme` (`--text-sm: 13px`, `--text-base: 13px`,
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
