//! Canonical token parity tests against `docs/design/tokens.yaml` (Design System v3.1 —
//! Precision Studio, ADR 0085).
//!
//! `docs/design/tokens.yaml` is read with `include_str!` and a small purpose-built line
//! parser (no extra crate in `Cargo.lock`). Every colour role and shadow layer of all 8
//! themes (4 palettes × Light/Dark), every palette's swatches, and the shared `radii`,
//! `spacing`, `layout`, `control-heights`, `tag-chip-heights`, `motion`, and
//! `typography` sections are checked against `theme/tokens.rs`.

use std::time::Duration;

use super::{
    CubicBezier, Palette, Rgba, Shadow, ThemeName, ThemeTokens, CONTROL_HEIGHTS, LAYOUT, MOTION,
    RADII, SPACING, TAG_CHIP_HEIGHTS, TYPOGRAPHY,
};

const TOKENS_YAML: &str = include_str!("../../../../../docs/design/tokens.yaml");

/// One parsed entry from `tokens.yaml`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    /// `key: value` nested under `path`.
    Scalar {
        path: Vec<String>,
        key: String,
        value: String,
    },
    /// `- <item>` nested under `path`.
    ListItem { path: Vec<String>, value: String },
}

/// Strips a YAML `# ...` comment outside double-quoted strings.
fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

/// Parses `tokens.yaml` into a flat stream of path-qualified scalar and list-item
/// entries using indentation nesting.
fn parse_yaml(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut open: Vec<(usize, String)> = Vec::new();
    for raw in text.lines() {
        let uncommented = strip_comment(raw);
        let trimmed = uncommented.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = uncommented.len() - uncommented.trim_start().len();
        while open.last().is_some_and(|(depth, _)| *depth >= indent) {
            open.pop();
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            entries.push(Entry::ListItem {
                path: open.iter().map(|(_, name)| name.clone()).collect(),
                value: item.trim().to_owned(),
            });
            continue;
        }
        let (key, value) = trimmed
            .split_once(':')
            .unwrap_or_else(|| panic!("not a YAML entry: {raw:?}"));
        let value = value.trim();
        if value.is_empty() {
            open.push((indent, key.to_owned()));
        } else {
            entries.push(Entry::Scalar {
                path: open.iter().map(|(_, name)| name.clone()).collect(),
                key: key.to_owned(),
                value: value.trim_matches('"').to_owned(),
            });
        }
    }
    entries
}

fn parse_color(value: &str) -> Rgba {
    let digits = value
        .strip_prefix('#')
        .unwrap_or_else(|| panic!("expected #RRGGBB or #RRGGBBAA: {value:?}"));
    match digits.len() {
        6 => Rgba::hex(u32::from_str_radix(digits, 16).unwrap_or_else(|_| panic!("{value:?}"))),
        8 => Rgba::rgba(u32::from_str_radix(digits, 16).unwrap_or_else(|_| panic!("{value:?}"))),
        _ => panic!("expected 6 or 8 hex digits: {value:?}"),
    }
}

fn parse_inline_list(value: &str) -> Vec<String> {
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_else(|| panic!("expected inline YAML list: {value:?}"));
    inner
        .split(',')
        .map(|part| part.trim().trim_matches('"').to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn parse_shadow(item: &str) -> Shadow {
    let inner = item
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or_else(|| panic!("expected inline shadow map: {item:?}"));
    let mut x = None;
    let mut y = None;
    let mut blur = None;
    let mut spread = None;
    let mut color = None;
    for pair in inner.split(',') {
        let (k, v) = pair
            .trim()
            .split_once(':')
            .unwrap_or_else(|| panic!("not a shadow field: {pair:?}"));
        let v = v.trim().trim_matches('"');
        match k.trim() {
            "x" => x = Some(v.parse::<f32>().unwrap()),
            "y" => y = Some(v.parse::<f32>().unwrap()),
            "blur" => blur = Some(v.parse::<f32>().unwrap()),
            "spread" => spread = Some(v.parse::<f32>().unwrap()),
            "color" => color = Some(parse_color(v)),
            other => panic!("unexpected shadow field {other:?}"),
        }
    }
    Shadow::new(
        x.expect("shadow.x"),
        y.expect("shadow.y"),
        blur.expect("shadow.blur"),
        spread.expect("shadow.spread"),
        color.expect("shadow.color"),
    )
}

fn number_with_unit(value: &str, unit: &str) -> f32 {
    value
        .strip_suffix(unit)
        .and_then(|number| number.parse().ok())
        .unwrap_or_else(|| panic!("not a number of {unit}: {value:?}"))
}

fn millis(value: &str) -> Duration {
    Duration::from_millis(number_with_unit(value, "ms") as u64)
}

fn scalar<'a>(entries: &'a [Entry], path: &[&str], key: &str) -> &'a str {
    entries
        .iter()
        .find_map(|entry| match entry {
            Entry::Scalar {
                path: p,
                key: k,
                value,
            } if p.len() == path.len() && p.iter().zip(path).all(|(a, b)| a == b) && k == key => {
                Some(value.as_str())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing YAML key {:?}.{key}", path))
}

fn scalars_at<'a>(entries: &'a [Entry], path: &[&str]) -> Vec<(&'a str, &'a str)> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Scalar {
                path: p,
                key,
                value,
            } if p.len() == path.len() && p.iter().zip(path).all(|(a, b)| a == b) => {
                Some((key.as_str(), value.as_str()))
            }
            _ => None,
        })
        .collect()
}

fn list_at<'a>(entries: &'a [Entry], path: &[&str]) -> Vec<&'a str> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::ListItem { path: p, value }
                if p.len() == path.len() && p.iter().zip(path).all(|(a, b)| a == b) =>
            {
                Some(value.as_str())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn parser_handles_comments_rrggbbaa_and_shadow_lists() {
    let sample = r##"
# top comment
radii:
  xs: 4px # trailing comment
palettes:
  indigo:
    light:
      accent-subtle: "#4F46E51A" # quoted # stays intact
      shadows:
        md:
          - { x: 0, y: 8, blur: 24, spread: 0, color: "#0F121C1F" }
"##;
    let parsed = parse_yaml(sample);
    assert_eq!(scalar(&parsed, &["radii"], "xs"), "4px");
    assert_eq!(
        parse_color(scalar(
            &parsed,
            &["palettes", "indigo", "light"],
            "accent-subtle"
        )),
        Rgba::rgba(0x4f46e51a)
    );
    let shadows: Vec<Shadow> = list_at(&parsed, &["palettes", "indigo", "light", "shadows", "md"])
        .into_iter()
        .map(parse_shadow)
        .collect();
    assert_eq!(
        shadows,
        [Shadow::new(0.0, 8.0, 24.0, 0.0, Rgba::rgba(0x0f121c1f))]
    );
}

#[test]
fn every_role_and_shadow_of_every_palette_and_mode_matches_tokens_yaml() {
    let parsed = parse_yaml(TOKENS_YAML);
    assert_eq!(
        scalar(&parsed, &[], "default-palette"),
        Palette::default().css_name()
    );
    assert_eq!(
        scalar(&parsed, &[], "default-mode"),
        ThemeName::default().css_name()
    );

    let mut problems = Vec::new();
    for palette in Palette::ALL {
        let palette_name = palette.css_name();
        let yaml_swatches: Vec<Rgba> =
            parse_inline_list(scalar(&parsed, &["palettes", palette_name], "swatches"))
                .into_iter()
                .map(|c| parse_color(&c))
                .collect();
        assert_eq!(
            yaml_swatches,
            palette.swatches(),
            "{palette_name}: swatches"
        );

        for mode in ThemeName::ALL {
            let mode_name = mode.css_name();
            let theme = format!("{palette_name} {mode_name}");
            let tokens = ThemeTokens::of(palette, mode);

            let yaml_roles: Vec<(&str, Rgba)> =
                scalars_at(&parsed, &["palettes", palette_name, mode_name])
                    .into_iter()
                    .map(|(k, v)| (k, parse_color(v)))
                    .collect();
            let ours = tokens.roles.yaml_entries();
            assert_eq!(yaml_roles.len(), ours.len(), "{theme}: number of roles");
            for (name, rust) in ours {
                match yaml_roles.iter().find(|(yaml, _)| *yaml == name) {
                    Some((_, yaml)) if *yaml == rust => {}
                    Some((_, yaml)) => {
                        problems.push(format!("{theme} {name}: YAML {yaml:?}, Rust {rust:?}"))
                    }
                    None => problems.push(format!("{theme} {name}: missing from tokens.yaml")),
                }
            }
            for (name, _) in &yaml_roles {
                if !ours.iter().any(|(rust, _)| rust == name) {
                    problems.push(format!("{theme} {name}: missing from ColorRoles"));
                }
            }

            for (slot, rust_shadows) in [
                ("sm", tokens.shadows.sm),
                ("md", tokens.shadows.md),
                ("lg", tokens.shadows.lg),
            ] {
                let yaml_shadows: Vec<Shadow> = list_at(
                    &parsed,
                    &["palettes", palette_name, mode_name, "shadows", slot],
                )
                .into_iter()
                .map(parse_shadow)
                .collect();
                if yaml_shadows.as_slice() != rust_shadows {
                    problems.push(format!(
                        "{theme} shadows.{slot}: YAML {yaml_shadows:?}, Rust {rust_shadows:?}"
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn radii_spacing_layout_and_heights_match_tokens_yaml() {
    let parsed = parse_yaml(TOKENS_YAML);

    let yaml_radii: Vec<(&str, f32)> = scalars_at(&parsed, &["radii"])
        .into_iter()
        .map(|(k, v)| (k, number_with_unit(v, "px")))
        .collect();
    assert_eq!(
        yaml_radii,
        [
            ("xs", RADII.xs),
            ("sm", RADII.sm),
            ("md", RADII.md),
            ("lg", RADII.lg),
            ("full", RADII.full),
        ]
    );

    let yaml_spacing: Vec<(&str, f32)> = scalars_at(&parsed, &["spacing"])
        .into_iter()
        .map(|(k, v)| (k, number_with_unit(v, "px")))
        .collect();
    assert_eq!(
        yaml_spacing,
        [
            ("space-0", SPACING.space_0),
            ("space-1", SPACING.space_1),
            ("space-2", SPACING.space_2),
            ("space-3", SPACING.space_3),
            ("space-4", SPACING.space_4),
            ("space-5", SPACING.space_5),
            ("space-6", SPACING.space_6),
            ("space-8", SPACING.space_8),
            ("space-10", SPACING.space_10),
            ("space-12", SPACING.space_12),
        ]
    );

    let layout_px = |key| number_with_unit(scalar(&parsed, &["layout"], key), "px");
    assert_eq!(scalars_at(&parsed, &["layout"]).len(), 21);
    assert_eq!(
        layout_px("header-primary-height"),
        LAYOUT.header_primary_height
    );
    assert_eq!(
        layout_px("header-toolbar-height"),
        LAYOUT.header_toolbar_height
    );
    assert_eq!(layout_px("header-total-height"), LAYOUT.header_total_height);
    assert_eq!(layout_px("header-padding-x"), LAYOUT.header_padding_x);
    assert_eq!(layout_px("gallery-inset-x"), LAYOUT.gallery_inset_x);
    assert_eq!(layout_px("gallery-inset-y"), LAYOUT.gallery_inset_y);
    assert_eq!(
        layout_px("gallery-gutter-default"),
        LAYOUT.gallery_gutter_default
    );
    assert_eq!(layout_px("gallery-gutter-min"), LAYOUT.gallery_gutter_min);
    assert_eq!(layout_px("gallery-gutter-max"), LAYOUT.gallery_gutter_max);
    assert_eq!(
        layout_px("gallery-group-outset"),
        LAYOUT.gallery_group_outset
    );
    assert_eq!(
        scalar(&parsed, &["layout"], "gallery-tile-aspect"),
        LAYOUT.gallery_tile_aspect
    );
    assert_eq!(
        layout_px("settings-sidebar-width"),
        LAYOUT.settings_sidebar_width
    );
    assert_eq!(
        layout_px("settings-content-max-width"),
        LAYOUT.settings_content_max_width
    );
    assert_eq!(
        layout_px("settings-content-padding-x"),
        LAYOUT.settings_content_padding_x
    );
    assert_eq!(
        layout_px("settings-content-padding-y"),
        LAYOUT.settings_content_padding_y
    );
    assert_eq!(
        layout_px("lightbox-sidebar-width"),
        LAYOUT.lightbox_sidebar_width
    );
    assert_eq!(
        layout_px("bulk-dock-bottom-offset"),
        LAYOUT.bulk_dock_bottom_offset
    );
    assert_eq!(layout_px("bulk-dock-max-width"), LAYOUT.bulk_dock_max_width);
    assert_eq!(
        layout_px("tag-list-modal-width"),
        LAYOUT.tag_list_modal_width
    );
    assert_eq!(
        layout_px("tag-editor-modal-width"),
        LAYOUT.tag_editor_modal_width
    );
    assert_eq!(
        layout_px("lightbox-delete-popover-width"),
        LAYOUT.lightbox_delete_popover_width
    );

    let yaml_controls: Vec<(&str, f32)> = scalars_at(&parsed, &["control-heights"])
        .into_iter()
        .map(|(k, v)| (k, number_with_unit(v, "px")))
        .collect();
    assert_eq!(
        yaml_controls,
        [
            ("xs", CONTROL_HEIGHTS.xs),
            ("sm", CONTROL_HEIGHTS.sm),
            ("md", CONTROL_HEIGHTS.md),
            ("lg", CONTROL_HEIGHTS.lg),
        ]
    );

    let yaml_chips: Vec<(&str, f32)> = scalars_at(&parsed, &["tag-chip-heights"])
        .into_iter()
        .map(|(k, v)| (k, number_with_unit(v, "px")))
        .collect();
    assert_eq!(
        yaml_chips,
        [
            ("search", TAG_CHIP_HEIGHTS.search),
            ("editor", TAG_CHIP_HEIGHTS.editor),
            ("list", TAG_CHIP_HEIGHTS.list),
            ("row", TAG_CHIP_HEIGHTS.row),
        ]
    );
}

#[test]
fn motion_tokens_match_tokens_yaml() {
    let parsed = parse_yaml(TOKENS_YAML);

    assert_eq!(
        scalar(&parsed, &["motion"], "preference-default"),
        crate::prefs::MotionPreference::default().css_name()
    );

    let yaml_durations: Vec<(&str, Duration)> = scalars_at(&parsed, &["motion", "durations"])
        .into_iter()
        .map(|(k, v)| (k, millis(v)))
        .collect();
    let d = MOTION.durations;
    assert_eq!(
        yaml_durations,
        [
            ("instant", d.instant),
            ("press", d.press),
            ("micro", d.micro),
            ("tooltip-enter", d.tooltip_enter),
            ("tooltip-exit", d.tooltip_exit),
            ("lightbox-enter", d.lightbox_enter),
            ("lightbox-exit", d.lightbox_exit),
            ("snappy", d.snappy),
            ("popover-enter", d.popover_enter),
            ("toast-enter", d.toast_enter),
            ("panel", d.panel),
            ("disclosure-enter", d.disclosure_enter),
            ("disclosure-exit", d.disclosure_exit),
            ("idle-reveal", d.idle_reveal),
            ("idle-fade", d.idle_fade),
            ("spinner", d.spinner),
        ]
    );

    let yaml_delays: Vec<(&str, Duration)> = scalars_at(&parsed, &["motion", "delays"])
        .into_iter()
        .map(|(k, v)| (k, millis(v)))
        .collect();
    let dl = MOTION.delays;
    assert_eq!(
        yaml_delays,
        [
            ("tooltip-cold", dl.tooltip_cold),
            ("tooltip-warm", dl.tooltip_warm),
            ("tooltip-cooldown", dl.tooltip_cooldown),
            ("tooltip-focus", dl.tooltip_focus),
            ("lightbox-idle", dl.lightbox_idle),
            ("long-press-preview", dl.long_press_preview),
        ]
    );

    let parse_curve = |value: &str| match value {
        "cubic-bezier(0.16, 1, 0.3, 1)" => CubicBezier::EASE_OUT,
        "cubic-bezier(0.4, 0, 1, 1)" => CubicBezier::EASE_IN,
        "linear" => CubicBezier::LINEAR,
        other => panic!("unknown easing {other:?}"),
    };
    assert_eq!(
        parse_curve(scalar(&parsed, &["motion", "easings"], "out")),
        MOTION.easings.out
    );
    assert_eq!(
        parse_curve(scalar(&parsed, &["motion", "easings"], "in")),
        MOTION.easings.ease_in
    );
    assert_eq!(
        parse_curve(scalar(&parsed, &["motion", "easings"], "linear")),
        MOTION.easings.linear
    );

    let dist = MOTION.distances;
    let dist_px = |key| number_with_unit(scalar(&parsed, &["motion", "distances"], key), "px");
    assert_eq!(scalars_at(&parsed, &["motion", "distances"]).len(), 7);
    assert_eq!(dist_px("tooltip-slide-y"), dist.tooltip_slide_y);
    assert_eq!(dist_px("popover-slide-y"), dist.popover_slide_y);
    assert_eq!(dist_px("modal-slide-y"), dist.modal_slide_y);
    assert_eq!(dist_px("toast-slide-y"), dist.toast_slide_y);
    assert_eq!(dist_px("dock-slide-y"), dist.dock_slide_y);
    assert_eq!(dist_px("sidebar-slide-x"), dist.sidebar_slide_x);
    assert_eq!(
        scalar(&parsed, &["motion", "distances"], "press-scale")
            .parse::<f32>()
            .unwrap(),
        dist.press_scale
    );
}

#[test]
fn typography_scale_and_mono_family_match_tokens_yaml() {
    let parsed = parse_yaml(TOKENS_YAML);
    let t = TYPOGRAPHY;

    // Mono family already matches tokens.yaml in Stage 1a; `typography.families.ui`
    // switches from Plus Jakarta Sans (and retires Sora) in Stage 1b when Inter.ttf is
    // bundled into `media_tagger_gpui/assets/fonts/`.
    let yaml_mono = parse_inline_list(scalar(&parsed, &["typography", "families"], "mono"));
    assert_eq!(yaml_mono, t.mono);
    let yaml_ui = parse_inline_list(scalar(&parsed, &["typography", "families"], "ui"));
    assert_eq!(yaml_ui[0], "Inter");
    assert_eq!(&yaml_ui[1..], &t.sans[1..]);

    let ours = [
        ("page-title", t.page_title, "ui", t.heading_weight),
        ("section-title", t.section_title, "ui", t.weight_semibold),
        ("card-title", t.card_title, "ui", t.weight_semibold),
        ("body-md", t.body_md, "ui", 400.0),
        ("body-sm", t.body_sm, "ui", 400.0),
        ("label-md", t.label_md, "ui", t.weight_medium),
        ("label-sm", t.label_sm, "ui", t.weight_medium),
        ("label-xs", t.label_xs, "ui", t.weight_semibold),
        ("mono-md", t.mono_md, "mono", 400.0),
        ("mono-sm", t.mono_sm, "mono", t.weight_medium),
    ];

    let mut yaml_steps: Vec<&str> = parsed
        .iter()
        .filter_map(|entry| match entry {
            Entry::Scalar { path, .. }
                if path.len() == 3 && path[0] == "typography" && path[1] == "scale" =>
            {
                Some(path[2].as_str())
            }
            _ => None,
        })
        .collect();
    yaml_steps.dedup();
    assert_eq!(yaml_steps.len(), ours.len());

    for (name, step, family, weight) in ours {
        let path = ["typography", "scale", name];
        assert_eq!(scalar(&parsed, &path, "family"), family, "{name}");
        assert_eq!(
            number_with_unit(scalar(&parsed, &path, "size"), "px"),
            step.size,
            "{name}"
        );
        assert!(
            (number_with_unit(scalar(&parsed, &path, "lineHeight"), "px") - step.line_height_px())
                .abs()
                < 1e-4,
            "{name}: line height {}",
            step.line_height_px()
        );
        let yaml_weight: f32 = scalar(&parsed, &path, "weight").parse().unwrap();
        assert_eq!(yaml_weight, weight, "{name}");
    }
}
