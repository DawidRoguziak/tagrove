//! The values of Design System v3.1 — Precision Studio (`docs/design/tokens.yaml`,
//! ADR 0085): colour roles and structured shadows for all 8 themes (4 palettes ×
//! Light/Dark), plus the shared radii, spacing, layout metrics, control/chip heights,
//! motion timings and type scale.
//!
//! `docs/design/tokens.yaml` is canonical: edit a token there and here together;
//! `design_yaml_tests.rs` fails when the two differ.

use std::time::Duration;

use super::{
    ColorRoles, ControlHeights, CubicBezier, LayoutMetrics, Motion, MotionDelays, MotionDistances,
    MotionDurations, MotionEasings, Palette, Radii, Rgba, Shadow, Shadows, Spacing, TagChipHeights,
    TextStep, ThemeName, ThemeTokens, Typography,
};

// ============================================================================
// 1. INDIGO & AMBER (Default)
// ============================================================================

const INDIGO_LIGHT_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0xf2f4f7),
    bg_sidebar: Rgba::hex(0xe9ecf1),
    bg_input: Rgba::hex(0xeceff4),
    bg_surface: Rgba::hex(0xfafbfd),
    bg_elevated: Rgba::hex(0xffffff),
    bg_hover: Rgba::hex(0xe6e9f0),
    bg_active: Rgba::hex(0xdce0ea),
    border_subtle: Rgba::hex(0xe2e6ee),
    border_default: Rgba::hex(0xcfd5e0),
    border_strong: Rgba::hex(0xb3bccb),
    text_primary: Rgba::hex(0x111318),
    text_secondary: Rgba::hex(0x4b5160),
    text_muted: Rgba::hex(0x62697a),
    accent: Rgba::hex(0x4f46e5),
    accent_hover: Rgba::hex(0x4338ca),
    accent_text: Rgba::hex(0x4338ca),
    accent_subtle: Rgba::rgba(0x4f46e51a),
    accent_border: Rgba::rgba(0x4f46e54d),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0xa14a07),
    favorite_subtle: Rgba::rgba(0xb4530918),
    favorite_border: Rgba::rgba(0xb453094a),
    success: Rgba::hex(0x15803d),
    success_subtle: Rgba::rgba(0x15803d1a),
    warning: Rgba::hex(0xb45309),
    warning_subtle: Rgba::rgba(0xb453091a),
    danger: Rgba::hex(0xc81e1e),
    danger_solid: Rgba::hex(0xdc2626),
    danger_solid_hover: Rgba::hex(0xb91c1c),
    danger_subtle: Rgba::rgba(0xdc262617),
    danger_border: Rgba::rgba(0xdc262642),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x0b0d128a),
    tooltip_bg: Rgba::hex(0x181a20),
    tooltip_border: Rgba::rgba(0xffffff1f),
    tooltip_text: Rgba::hex(0xf4f5f8),
    inset_shine: Rgba::rgba(0xffffff33),
    stage_bg: Rgba::hex(0xe7eaf0),
    stage_control_bg: Rgba::hex(0xffffff),
    stage_control_hover: Rgba::hex(0xeef0f5),
    stage_control_border: Rgba::hex(0xcfd5e0),
    stage_control_text: Rgba::hex(0x111318),
    stage_video_scrim: Rgba::rgba(0x07080ce0),
    stage_video_text: Rgba::hex(0xf4f5f8),
};

const INDIGO_LIGHT_SHADOWS: Shadows = Shadows {
    sm: &[Shadow::new(0.0, 1.0, 2.0, 0.0, Rgba::rgba(0x0f121c10))],
    md: &[
        Shadow::new(0.0, 8.0, 24.0, 0.0, Rgba::rgba(0x0f121c1f)),
        Shadow::new(0.0, 1.0, 3.0, 0.0, Rgba::rgba(0x0f121c10)),
    ],
    lg: &[
        Shadow::new(0.0, 20.0, 48.0, 0.0, Rgba::rgba(0x0f121c2e)),
        Shadow::new(0.0, 2.0, 8.0, 0.0, Rgba::rgba(0x0f121c14)),
    ],
    window: &[
        Shadow::new(0.0, 2.0, 4.0, 0.0, Rgba::rgba(0x0f121c24)),
        Shadow::new(0.0, 0.0, 1.0, 0.0, Rgba::rgba(0x0f121c14)),
    ],
};

const INDIGO_DARK_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0x0e0f13),
    bg_sidebar: Rgba::hex(0x121319),
    bg_input: Rgba::hex(0x101218),
    bg_surface: Rgba::hex(0x161820),
    bg_elevated: Rgba::hex(0x1f222c),
    bg_hover: Rgba::hex(0x272b38),
    bg_active: Rgba::hex(0x313647),
    border_subtle: Rgba::rgba(0xffffff10),
    border_default: Rgba::rgba(0xffffff1a),
    border_strong: Rgba::rgba(0xffffff2b),
    text_primary: Rgba::hex(0xf2f3f7),
    text_secondary: Rgba::hex(0xa5abba),
    text_muted: Rgba::hex(0x878ea0),
    accent: Rgba::hex(0x5558e6),
    accent_hover: Rgba::hex(0x474ad8),
    accent_text: Rgba::hex(0x8b8ff9),
    accent_subtle: Rgba::rgba(0x5558e626),
    accent_border: Rgba::rgba(0x6366f166),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0xf59e0b),
    favorite_subtle: Rgba::rgba(0xf59e0b24),
    favorite_border: Rgba::rgba(0xf59e0b59),
    success: Rgba::hex(0x22c55e),
    success_subtle: Rgba::rgba(0x22c55e1f),
    warning: Rgba::hex(0xf59e0b),
    warning_subtle: Rgba::rgba(0xf59e0b1f),
    danger: Rgba::hex(0xf87171),
    danger_solid: Rgba::hex(0xdc2626),
    danger_solid_hover: Rgba::hex(0xb91c1c),
    danger_subtle: Rgba::rgba(0xef444424),
    danger_border: Rgba::rgba(0xef444452),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x050608b8),
    tooltip_bg: Rgba::hex(0x252936),
    tooltip_border: Rgba::rgba(0xffffff24),
    tooltip_text: Rgba::hex(0xf4f5f8),
    inset_shine: Rgba::rgba(0xffffff24),
    stage_bg: Rgba::hex(0x06070a),
    stage_control_bg: Rgba::hex(0x1c1e26),
    stage_control_hover: Rgba::hex(0x262936),
    stage_control_border: Rgba::rgba(0xffffff24),
    stage_control_text: Rgba::hex(0xf2f3f7),
    stage_video_scrim: Rgba::rgba(0x050609e6),
    stage_video_text: Rgba::hex(0xf4f5f8),
};

const DARK_STANDARD_SHADOWS: Shadows = Shadows {
    sm: &[Shadow::new(0.0, 1.0, 2.0, 0.0, Rgba::rgba(0x00000059))],
    md: &[
        Shadow::new(0.0, 10.0, 28.0, 0.0, Rgba::rgba(0x00000073)),
        Shadow::new(0.0, 1.0, 3.0, 0.0, Rgba::rgba(0x0000004d)),
    ],
    lg: &[
        Shadow::new(0.0, 24.0, 56.0, 0.0, Rgba::rgba(0x00000099)),
        Shadow::new(0.0, 4.0, 12.0, 0.0, Rgba::rgba(0x00000059)),
    ],
    window: &[
        Shadow::new(0.0, 2.0, 4.0, 0.0, Rgba::rgba(0x00000066)),
        Shadow::new(0.0, 0.0, 1.0, 0.0, Rgba::rgba(0x0000004d)),
    ],
};

// ============================================================================
// 2. PRIMER
// ============================================================================

const PRIMER_LIGHT_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0xf3f6f9),
    bg_sidebar: Rgba::hex(0xeaeff4),
    bg_input: Rgba::hex(0xedf1f6),
    bg_surface: Rgba::hex(0xfafcfe),
    bg_elevated: Rgba::hex(0xffffff),
    bg_hover: Rgba::hex(0xe6ecf2),
    bg_active: Rgba::hex(0xdae2ec),
    border_subtle: Rgba::hex(0xe1e7ee),
    border_default: Rgba::hex(0xccd5df),
    border_strong: Rgba::hex(0xb0bcc9),
    text_primary: Rgba::hex(0x1f2328),
    text_secondary: Rgba::hex(0x4d5762),
    text_muted: Rgba::hex(0x5f6a76),
    accent: Rgba::hex(0x0969da),
    accent_hover: Rgba::hex(0x0550ae),
    accent_text: Rgba::hex(0x0550ae),
    accent_subtle: Rgba::rgba(0x0969da18),
    accent_border: Rgba::rgba(0x0969da4d),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0x166e2f),
    favorite_subtle: Rgba::rgba(0x1a7f371a),
    favorite_border: Rgba::rgba(0x1a7f374d),
    success: Rgba::hex(0x1a7f37),
    success_subtle: Rgba::rgba(0x1a7f371a),
    warning: Rgba::hex(0x9a6700),
    warning_subtle: Rgba::rgba(0xbf87001a),
    danger: Rgba::hex(0xcf222e),
    danger_solid: Rgba::hex(0xcf222e),
    danger_solid_hover: Rgba::hex(0xa40e26),
    danger_subtle: Rgba::rgba(0xcf222e17),
    danger_border: Rgba::rgba(0xcf222e42),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x0d11178a),
    tooltip_bg: Rgba::hex(0x1f2328),
    tooltip_border: Rgba::rgba(0xffffff1f),
    tooltip_text: Rgba::hex(0xf6f8fa),
    inset_shine: Rgba::rgba(0xffffff33),
    stage_bg: Rgba::hex(0xe7ecf2),
    stage_control_bg: Rgba::hex(0xffffff),
    stage_control_hover: Rgba::hex(0xeaeff4),
    stage_control_border: Rgba::hex(0xccd5df),
    stage_control_text: Rgba::hex(0x1f2328),
    stage_video_scrim: Rgba::rgba(0x070a0ee0),
    stage_video_text: Rgba::hex(0xf6f8fa),
};

const PRIMER_LIGHT_SHADOWS: Shadows = Shadows {
    sm: &[Shadow::new(0.0, 1.0, 2.0, 0.0, Rgba::rgba(0x1f232810))],
    md: &[
        Shadow::new(0.0, 8.0, 24.0, 0.0, Rgba::rgba(0x1f23281f)),
        Shadow::new(0.0, 1.0, 3.0, 0.0, Rgba::rgba(0x1f232810)),
    ],
    lg: &[
        Shadow::new(0.0, 20.0, 48.0, 0.0, Rgba::rgba(0x1f23282e)),
        Shadow::new(0.0, 2.0, 8.0, 0.0, Rgba::rgba(0x1f232814)),
    ],
    window: &[
        Shadow::new(0.0, 2.0, 4.0, 0.0, Rgba::rgba(0x1f232824)),
        Shadow::new(0.0, 0.0, 1.0, 0.0, Rgba::rgba(0x1f232814)),
    ],
};

const PRIMER_DARK_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0x0d1117),
    bg_sidebar: Rgba::hex(0x11161e),
    bg_input: Rgba::hex(0x0e1319),
    bg_surface: Rgba::hex(0x161b22),
    bg_elevated: Rgba::hex(0x1f2630),
    bg_hover: Rgba::hex(0x27303d),
    bg_active: Rgba::hex(0x313c4b),
    border_subtle: Rgba::rgba(0xffffff10),
    border_default: Rgba::rgba(0xffffff1b),
    border_strong: Rgba::rgba(0xffffff2b),
    text_primary: Rgba::hex(0xebf1f6),
    text_secondary: Rgba::hex(0x9ba4ae),
    text_muted: Rgba::hex(0x86919d),
    accent: Rgba::hex(0x1f6feb),
    accent_hover: Rgba::hex(0x1a60d0),
    accent_text: Rgba::hex(0x58a6ff),
    accent_subtle: Rgba::rgba(0x1f6feb26),
    accent_border: Rgba::rgba(0x388bfd66),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0x3fb950),
    favorite_subtle: Rgba::rgba(0x3fb95022),
    favorite_border: Rgba::rgba(0x3fb95059),
    success: Rgba::hex(0x3fb950),
    success_subtle: Rgba::rgba(0x3fb9501f),
    warning: Rgba::hex(0xd29922),
    warning_subtle: Rgba::rgba(0xd299221f),
    danger: Rgba::hex(0xff7b72),
    danger_solid: Rgba::hex(0xda3633),
    danger_solid_hover: Rgba::hex(0xb62324),
    danger_subtle: Rgba::rgba(0xf8514924),
    danger_border: Rgba::rgba(0xf8514952),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x010409bd),
    tooltip_bg: Rgba::hex(0x252e3a),
    tooltip_border: Rgba::rgba(0xffffff24),
    tooltip_text: Rgba::hex(0xebf1f6),
    inset_shine: Rgba::rgba(0xffffff24),
    stage_bg: Rgba::hex(0x06080c),
    stage_control_bg: Rgba::hex(0x1b212a),
    stage_control_hover: Rgba::hex(0x252e3a),
    stage_control_border: Rgba::rgba(0xffffff24),
    stage_control_text: Rgba::hex(0xebf1f6),
    stage_video_scrim: Rgba::rgba(0x04060ae6),
    stage_video_text: Rgba::hex(0xebf1f6),
};

// ============================================================================
// 3. OBSIDIAN
// ============================================================================

const OBSIDIAN_LIGHT_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0xf4f4f6),
    bg_sidebar: Rgba::hex(0xececf0),
    bg_input: Rgba::hex(0xefeff3),
    bg_surface: Rgba::hex(0xfbfbfd),
    bg_elevated: Rgba::hex(0xffffff),
    bg_hover: Rgba::hex(0xe8e8ee),
    bg_active: Rgba::hex(0xdddde6),
    border_subtle: Rgba::hex(0xe3e3ea),
    border_default: Rgba::hex(0xd1d1dc),
    border_strong: Rgba::hex(0xb6b6c6),
    text_primary: Rgba::hex(0x101014),
    text_secondary: Rgba::hex(0x4b4b58),
    text_muted: Rgba::hex(0x626272),
    accent: Rgba::hex(0x1d4ed8),
    accent_hover: Rgba::hex(0x1e40af),
    accent_text: Rgba::hex(0x1d4ed8),
    accent_subtle: Rgba::rgba(0x1d4ed818),
    accent_border: Rgba::rgba(0x1d4ed84d),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0xbe123c),
    favorite_subtle: Rgba::rgba(0xbe123c1a),
    favorite_border: Rgba::rgba(0xbe123c4d),
    success: Rgba::hex(0x15803d),
    success_subtle: Rgba::rgba(0x15803d1a),
    warning: Rgba::hex(0xb45309),
    warning_subtle: Rgba::rgba(0xb453091a),
    danger: Rgba::hex(0xc81e1e),
    danger_solid: Rgba::hex(0xdc2626),
    danger_solid_hover: Rgba::hex(0xb91c1c),
    danger_subtle: Rgba::rgba(0xdc262617),
    danger_border: Rgba::rgba(0xdc262642),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x09090c8f),
    tooltip_bg: Rgba::hex(0x16161b),
    tooltip_border: Rgba::rgba(0xffffff1f),
    tooltip_text: Rgba::hex(0xf5f5f8),
    inset_shine: Rgba::rgba(0xffffff33),
    stage_bg: Rgba::hex(0xe9e9ee),
    stage_control_bg: Rgba::hex(0xffffff),
    stage_control_hover: Rgba::hex(0xececf0),
    stage_control_border: Rgba::hex(0xd1d1dc),
    stage_control_text: Rgba::hex(0x101014),
    stage_video_scrim: Rgba::rgba(0x06060ae0),
    stage_video_text: Rgba::hex(0xf5f5f8),
};

const OBSIDIAN_LIGHT_SHADOWS: Shadows = Shadows {
    sm: &[Shadow::new(0.0, 1.0, 2.0, 0.0, Rgba::rgba(0x0a0a0f10))],
    md: &[
        Shadow::new(0.0, 8.0, 24.0, 0.0, Rgba::rgba(0x0a0a0f1f)),
        Shadow::new(0.0, 1.0, 3.0, 0.0, Rgba::rgba(0x0a0a0f10)),
    ],
    lg: &[
        Shadow::new(0.0, 20.0, 48.0, 0.0, Rgba::rgba(0x0a0a0f2e)),
        Shadow::new(0.0, 2.0, 8.0, 0.0, Rgba::rgba(0x0a0a0f14)),
    ],
    window: &[
        Shadow::new(0.0, 2.0, 4.0, 0.0, Rgba::rgba(0x0a0a0f24)),
        Shadow::new(0.0, 0.0, 1.0, 0.0, Rgba::rgba(0x0a0a0f14)),
    ],
};

const OBSIDIAN_DARK_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0x08080b),
    bg_sidebar: Rgba::hex(0x0e0e13),
    bg_input: Rgba::hex(0x0b0b10),
    bg_surface: Rgba::hex(0x13131a),
    bg_elevated: Rgba::hex(0x1c1c26),
    bg_hover: Rgba::hex(0x252532),
    bg_active: Rgba::hex(0x2f2f3f),
    border_subtle: Rgba::rgba(0xffffff0f),
    border_default: Rgba::rgba(0xffffff19),
    border_strong: Rgba::rgba(0xffffff29),
    text_primary: Rgba::hex(0xf4f4f8),
    text_secondary: Rgba::hex(0xa5a5b5),
    text_muted: Rgba::hex(0x878799),
    accent: Rgba::hex(0x3b66f5),
    accent_hover: Rgba::hex(0x2d56e2),
    accent_text: Rgba::hex(0x7aa0ff),
    accent_subtle: Rgba::rgba(0x3b66f526),
    accent_border: Rgba::rgba(0x4f7cff66),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0xfb7185),
    favorite_subtle: Rgba::rgba(0xfb718524),
    favorite_border: Rgba::rgba(0xfb718559),
    success: Rgba::hex(0x22c55e),
    success_subtle: Rgba::rgba(0x22c55e1f),
    warning: Rgba::hex(0xf59e0b),
    warning_subtle: Rgba::rgba(0xf59e0b1f),
    danger: Rgba::hex(0xf87171),
    danger_solid: Rgba::hex(0xe11d48),
    danger_solid_hover: Rgba::hex(0xbe123c),
    danger_subtle: Rgba::rgba(0xf43f5e24),
    danger_border: Rgba::rgba(0xf43f5e52),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x020204c7),
    tooltip_bg: Rgba::hex(0x23232f),
    tooltip_border: Rgba::rgba(0xffffff24),
    tooltip_text: Rgba::hex(0xf5f5f8),
    inset_shine: Rgba::rgba(0xffffff24),
    stage_bg: Rgba::hex(0x040406),
    stage_control_bg: Rgba::hex(0x191922),
    stage_control_hover: Rgba::hex(0x242431),
    stage_control_border: Rgba::rgba(0xffffff24),
    stage_control_text: Rgba::hex(0xf4f4f8),
    stage_video_scrim: Rgba::rgba(0x030305eb),
    stage_video_text: Rgba::hex(0xf5f5f8),
};

const OBSIDIAN_DARK_SHADOWS: Shadows = Shadows {
    sm: &[Shadow::new(0.0, 1.0, 2.0, 0.0, Rgba::rgba(0x00000073))],
    md: &[
        Shadow::new(0.0, 10.0, 28.0, 0.0, Rgba::rgba(0x0000008c)),
        Shadow::new(0.0, 1.0, 3.0, 0.0, Rgba::rgba(0x00000059)),
    ],
    lg: &[
        Shadow::new(0.0, 24.0, 56.0, 0.0, Rgba::rgba(0x000000b8)),
        Shadow::new(0.0, 4.0, 12.0, 0.0, Rgba::rgba(0x00000073)),
    ],
    window: &[
        Shadow::new(0.0, 2.0, 4.0, 0.0, Rgba::rgba(0x00000073)),
        Shadow::new(0.0, 0.0, 1.0, 0.0, Rgba::rgba(0x00000059)),
    ],
};

// ============================================================================
// 4. TEAL & CORAL
// ============================================================================

const TEAL_CORAL_LIGHT_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0xf2f6f7),
    bg_sidebar: Rgba::hex(0xe8eff1),
    bg_input: Rgba::hex(0xecf2f4),
    bg_surface: Rgba::hex(0xf9fcfc),
    bg_elevated: Rgba::hex(0xffffff),
    bg_hover: Rgba::hex(0xe3ecef),
    bg_active: Rgba::hex(0xd7e3e7),
    border_subtle: Rgba::hex(0xdce6e8),
    border_default: Rgba::hex(0xc6d5d9),
    border_strong: Rgba::hex(0xa8bdc2),
    text_primary: Rgba::hex(0x101a1e),
    text_secondary: Rgba::hex(0x43545b),
    text_muted: Rgba::hex(0x566970),
    accent: Rgba::hex(0x0f766e),
    accent_hover: Rgba::hex(0x115e59),
    accent_text: Rgba::hex(0x0f766e),
    accent_subtle: Rgba::rgba(0x0f766e18),
    accent_border: Rgba::rgba(0x0f766e4d),
    on_accent: Rgba::hex(0xffffff),
    favorite: Rgba::hex(0xbe123c),
    favorite_subtle: Rgba::rgba(0xbe123c1a),
    favorite_border: Rgba::rgba(0xbe123c4d),
    success: Rgba::hex(0x15803d),
    success_subtle: Rgba::rgba(0x15803d1a),
    warning: Rgba::hex(0xb45309),
    warning_subtle: Rgba::rgba(0xb453091a),
    danger: Rgba::hex(0xc81e1e),
    danger_solid: Rgba::hex(0xdc2626),
    danger_solid_hover: Rgba::hex(0xb91c1c),
    danger_subtle: Rgba::rgba(0xdc262617),
    danger_border: Rgba::rgba(0xdc262642),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x0b12158a),
    tooltip_bg: Rgba::hex(0x152024),
    tooltip_border: Rgba::rgba(0xffffff1f),
    tooltip_text: Rgba::hex(0xf3f7f8),
    inset_shine: Rgba::rgba(0xffffff33),
    stage_bg: Rgba::hex(0xe6eef0),
    stage_control_bg: Rgba::hex(0xffffff),
    stage_control_hover: Rgba::hex(0xe8eff1),
    stage_control_border: Rgba::hex(0xc6d5d9),
    stage_control_text: Rgba::hex(0x101a1e),
    stage_video_scrim: Rgba::rgba(0x060b0de0),
    stage_video_text: Rgba::hex(0xf3f7f8),
};

const TEAL_CORAL_LIGHT_SHADOWS: Shadows = Shadows {
    sm: &[Shadow::new(0.0, 1.0, 2.0, 0.0, Rgba::rgba(0x0f191e10))],
    md: &[
        Shadow::new(0.0, 8.0, 24.0, 0.0, Rgba::rgba(0x0f191e1f)),
        Shadow::new(0.0, 1.0, 3.0, 0.0, Rgba::rgba(0x0f191e10)),
    ],
    lg: &[
        Shadow::new(0.0, 20.0, 48.0, 0.0, Rgba::rgba(0x0f191e2e)),
        Shadow::new(0.0, 2.0, 8.0, 0.0, Rgba::rgba(0x0f191e14)),
    ],
    window: &[
        Shadow::new(0.0, 2.0, 4.0, 0.0, Rgba::rgba(0x0f191e24)),
        Shadow::new(0.0, 0.0, 1.0, 0.0, Rgba::rgba(0x0f191e14)),
    ],
};

const TEAL_CORAL_DARK_ROLES: ColorRoles = ColorRoles {
    bg_canvas: Rgba::hex(0x0c1013),
    bg_sidebar: Rgba::hex(0x10161b),
    bg_input: Rgba::hex(0x0e1418),
    bg_surface: Rgba::hex(0x151d22),
    bg_elevated: Rgba::hex(0x1d272e),
    bg_hover: Rgba::hex(0x25323b),
    bg_active: Rgba::hex(0x2f3e49),
    border_subtle: Rgba::rgba(0xffffff10),
    border_default: Rgba::rgba(0xffffff1a),
    border_strong: Rgba::rgba(0xffffff2b),
    text_primary: Rgba::hex(0xf0f5f7),
    text_secondary: Rgba::hex(0x9baeb8),
    text_muted: Rgba::hex(0x8396a0),
    accent: Rgba::hex(0x14b8a6),
    accent_hover: Rgba::hex(0x2dd4bf),
    accent_text: Rgba::hex(0x2dd4bf),
    accent_subtle: Rgba::rgba(0x14b8a624),
    accent_border: Rgba::rgba(0x14b8a666),
    on_accent: Rgba::hex(0x042220),
    favorite: Rgba::hex(0xfb7185),
    favorite_subtle: Rgba::rgba(0xfb718524),
    favorite_border: Rgba::rgba(0xfb718559),
    success: Rgba::hex(0x22c55e),
    success_subtle: Rgba::rgba(0x22c55e1f),
    warning: Rgba::hex(0xf59e0b),
    warning_subtle: Rgba::rgba(0xf59e0b1f),
    danger: Rgba::hex(0xf87171),
    danger_solid: Rgba::hex(0xdc2626),
    danger_solid_hover: Rgba::hex(0xb91c1c),
    danger_subtle: Rgba::rgba(0xef444424),
    danger_border: Rgba::rgba(0xef444452),
    on_danger: Rgba::hex(0xffffff),
    scrim: Rgba::rgba(0x04080abf),
    tooltip_bg: Rgba::hex(0x212d35),
    tooltip_border: Rgba::rgba(0xffffff24),
    tooltip_text: Rgba::hex(0xf0f5f7),
    inset_shine: Rgba::rgba(0xffffff29),
    stage_bg: Rgba::hex(0x06090b),
    stage_control_bg: Rgba::hex(0x192228),
    stage_control_hover: Rgba::hex(0x233038),
    stage_control_border: Rgba::rgba(0xffffff24),
    stage_control_text: Rgba::hex(0xf0f5f7),
    stage_video_scrim: Rgba::rgba(0x04080ae6),
    stage_video_text: Rgba::hex(0xf0f5f7),
};

/// Indigo, light.
pub const INDIGO_LIGHT: ThemeTokens = ThemeTokens {
    name: ThemeName::Light,
    palette: Palette::Indigo,
    roles: INDIGO_LIGHT_ROLES,
    shadows: INDIGO_LIGHT_SHADOWS,
};

/// Indigo, dark.
pub const INDIGO_DARK: ThemeTokens = ThemeTokens {
    name: ThemeName::Dark,
    palette: Palette::Indigo,
    roles: INDIGO_DARK_ROLES,
    shadows: DARK_STANDARD_SHADOWS,
};

/// Primer, light.
pub const PRIMER_LIGHT: ThemeTokens = ThemeTokens {
    name: ThemeName::Light,
    palette: Palette::Primer,
    roles: PRIMER_LIGHT_ROLES,
    shadows: PRIMER_LIGHT_SHADOWS,
};

/// Primer, dark.
pub const PRIMER_DARK: ThemeTokens = ThemeTokens {
    name: ThemeName::Dark,
    palette: Palette::Primer,
    roles: PRIMER_DARK_ROLES,
    shadows: DARK_STANDARD_SHADOWS,
};

/// Obsidian, light.
pub const OBSIDIAN_LIGHT: ThemeTokens = ThemeTokens {
    name: ThemeName::Light,
    palette: Palette::Obsidian,
    roles: OBSIDIAN_LIGHT_ROLES,
    shadows: OBSIDIAN_LIGHT_SHADOWS,
};

/// Obsidian, dark.
pub const OBSIDIAN_DARK: ThemeTokens = ThemeTokens {
    name: ThemeName::Dark,
    palette: Palette::Obsidian,
    roles: OBSIDIAN_DARK_ROLES,
    shadows: OBSIDIAN_DARK_SHADOWS,
};

/// Teal & Coral, light.
pub const TEAL_CORAL_LIGHT: ThemeTokens = ThemeTokens {
    name: ThemeName::Light,
    palette: Palette::TealCoral,
    roles: TEAL_CORAL_LIGHT_ROLES,
    shadows: TEAL_CORAL_LIGHT_SHADOWS,
};

/// Teal & Coral, dark.
pub const TEAL_CORAL_DARK: ThemeTokens = ThemeTokens {
    name: ThemeName::Dark,
    palette: Palette::TealCoral,
    roles: TEAL_CORAL_DARK_ROLES,
    shadows: DARK_STANDARD_SHADOWS,
};

/// The default palette's light tokens.
pub const LIGHT: ThemeTokens = INDIGO_LIGHT;

/// The default palette's dark tokens.
pub const DARK: ThemeTokens = INDIGO_DARK;

/// `radii` of `docs/design/tokens.yaml`.
pub const RADII: Radii = Radii {
    xs: 4.0,
    sm: 6.0,
    md: 8.0,
    lg: 12.0,
    full: 9999.0,
};

/// `spacing` of `docs/design/tokens.yaml`.
pub const SPACING: Spacing = Spacing {
    space_0: 0.0,
    space_1: 4.0,
    space_2: 8.0,
    space_3: 12.0,
    space_4: 16.0,
    space_5: 20.0,
    space_6: 24.0,
    space_8: 32.0,
    space_10: 40.0,
    space_12: 48.0,
};

/// `layout` of `docs/design/tokens.yaml`.
pub const LAYOUT: LayoutMetrics = LayoutMetrics {
    header_primary_height: 44.0,
    header_toolbar_height: 36.0,
    header_total_height: 80.0,
    header_padding_x: 12.0,
    gallery_inset_x: 12.0,
    gallery_inset_y: 12.0,
    gallery_gutter_default: 8.0,
    gallery_gutter_min: 6.0,
    gallery_gutter_max: 10.0,
    gallery_group_outset: 4.0,
    gallery_tile_aspect: "1:1",
    settings_sidebar_width: 232.0,
    settings_content_max_width: 740.0,
    settings_content_padding_x: 40.0,
    settings_content_padding_top: 12.0,
    settings_content_padding_bottom: 64.0,
    lightbox_sidebar_width: 328.0,
    bulk_dock_bottom_offset: 16.0,
    bulk_dock_max_width: 640.0,
    tag_list_modal_width: 500.0,
    tag_editor_modal_width: 460.0,
    lightbox_delete_popover_width: 280.0,
};

/// `control-heights` of `docs/design/tokens.yaml`.
pub const CONTROL_HEIGHTS: ControlHeights = ControlHeights {
    xs: 24.0,
    sm: 28.0,
    md: 32.0,
    lg: 36.0,
};

/// `tag-chip-heights` of `docs/design/tokens.yaml`.
pub const TAG_CHIP_HEIGHTS: TagChipHeights = TagChipHeights {
    search: 20.0,
    editor: 24.0,
    list: 27.0,
    row: 32.0,
};

/// `motion` of `docs/design/tokens.yaml`.
pub const MOTION: Motion = Motion {
    durations: MotionDurations {
        instant: Duration::from_millis(0),
        press: Duration::from_millis(60),
        micro: Duration::from_millis(80),
        tooltip_enter: Duration::from_millis(90),
        tooltip_exit: Duration::from_millis(70),
        lightbox_enter: Duration::from_millis(90),
        lightbox_exit: Duration::from_millis(70),
        snappy: Duration::from_millis(110),
        popover_enter: Duration::from_millis(130),
        toast_enter: Duration::from_millis(140),
        panel: Duration::from_millis(150),
        disclosure_enter: Duration::from_millis(150),
        disclosure_exit: Duration::from_millis(110),
        idle_reveal: Duration::from_millis(120),
        idle_fade: Duration::from_millis(180),
        spinner: Duration::from_millis(750),
    },
    delays: MotionDelays {
        tooltip_cold: Duration::from_millis(450),
        tooltip_warm: Duration::from_millis(100),
        tooltip_cooldown: Duration::from_millis(600),
        tooltip_focus: Duration::from_millis(200),
        lightbox_idle: Duration::from_millis(3000),
        long_press_preview: Duration::from_millis(500),
    },
    easings: MotionEasings {
        out: CubicBezier::EASE_OUT,
        ease_in: CubicBezier::EASE_IN,
        linear: CubicBezier::LINEAR,
    },
    distances: MotionDistances {
        tooltip_slide_y: 3.0,
        popover_slide_y: 4.0,
        modal_slide_y: 6.0,
        toast_slide_y: 8.0,
        dock_slide_y: 12.0,
        sidebar_slide_x: 16.0,
        press_scale: 0.985,
    },
};

/// `typography` of `docs/design/tokens.yaml`.
pub const TYPOGRAPHY: Typography = Typography {
    sans: &[
        "Inter",
        "-apple-system",
        "BlinkMacSystemFont",
        "Segoe UI",
        "Noto Sans",
        "sans-serif",
    ],
    mono: &[
        "JetBrains Mono",
        "Noto Sans Mono",
        "ui-monospace",
        "monospace",
    ],
    root_size: 16.0,
    root_line_height: 1.5,
    body_size: 13.0,
    page_title: TextStep::px(20.0, 26.0),
    section_title: TextStep::px(15.0, 20.0),
    card_title: TextStep::px(14.0, 20.0),
    body_md: TextStep::px(13.0, 19.0),
    body_sm: TextStep::px(12.0, 17.0),
    label_md: TextStep::px(13.0, 18.0),
    label_sm: TextStep::px(12.0, 16.0),
    label_xs: TextStep::px(11.0, 14.0),
    mono_md: TextStep::px(12.0, 17.0),
    mono_sm: TextStep::px(11.0, 15.0),
    heading_weight: 600.0,
    weight_medium: 500.0,
    weight_semibold: 600.0,
    weight_bold: 700.0,
};
