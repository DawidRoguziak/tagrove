//! `ColorPicker`: the state and the arithmetic of the colour picker, without a GUI (plan
//! "tags v2", stage 6). A tag's text and background colours are chosen with it (stage
//! 7). The adapter (`media_tagger_gpui::ui::color_picker`) draws the parts and routes
//! input to this state.
//!
//! # The value
//!
//! A colour is `0xRRGGBBAA` (`u32`), the form the core stores and
//! [`rgba_of`](super::rgba_of) reads. The picker's value is `Option<u32>`: `None` is
//! the choice "Default (theme)", the look the theme gives. The state keeps a working
//! colour next to that choice as hue, saturation, brightness and alpha, so the controls
//! still show something while the default is chosen, and the first edit starts from it.
//!
//! - Hue is 0..=360 degrees (360 is red again), saturation and brightness 0..=1,
//!   alpha 0..=255 (the 8 bits stored).
//! - Converting an 8-bit colour to hue, saturation and brightness and back is exact for
//!   every colour (a test walks a grid of the RGB cube). A colour that is grey or black
//!   has no hue of its own; the state keeps the hue it had, so a drag across the
//!   pure-grey edge of the field does not throw the hue away.
//!
//! # Keys
//!
//! The field of saturation (left to right) and brightness (bottom to top) is moved by
//! [`FieldKey`]: arrows by 1 %, Page keys by 10 % of brightness, Home and End to the
//! ends of saturation. The hue and alpha sliders are the shared slider with
//! [`hue_range`] and [`alpha_range`].
//!
//! # Hex
//!
//! [`parse_hex`] reads `#RRGGBB` and `#RRGGBBAA`, with or without the `#`, in either case;
//! six digits are opaque. [`format_hex`] writes `#rrggbbaa`. The hex field applies on
//! Enter ([`ColorPicker::apply_hex`]; an empty field is the default) and a failed
//! apply leaves the state as it was.

use super::SliderRange;
use crate::{
    i18n::{I18n, Params},
    theme::Rgba,
};

/// Hue goes up to 360 degrees, where it is red again.
pub const HUE_MAX: f64 = 360.0;
/// Alpha is one byte.
pub const ALPHA_MAX: f64 = 255.0;
/// An arrow key moves saturation or brightness by this much (1 %).
pub const FIELD_STEP: f64 = 0.01;
/// A Page key moves brightness by this much (10 %).
pub const FIELD_PAGE: f64 = 0.1;

/// The ready swatches, opaque `0xRRGGBBAA`: eight saturated hues, then four more
/// and the neutrals. Two rows of eight.
pub const PRESETS: [u32; 16] = [
    0xef44_44ff, // red
    0xf973_16ff, // orange
    0xeab3_08ff, // yellow
    0x84cc_16ff, // lime
    0x22c5_5eff, // green
    0x14b8_a6ff, // teal
    0x06b6_d4ff, // cyan
    0x3b82_f6ff, // blue
    0x6366_f1ff, // indigo
    0xa855_f7ff, // purple
    0xec48_99ff, // pink
    0x9240_0eff, // brown
    0xffff_ffff, // white
    0xd1d5_dbff, // light grey
    0x6b72_80ff, // grey
    0x0000_00ff, // black
];

/// The two greys of the checkerboard a translucent colour is drawn over, the light one
/// first. They are the same in every theme: the board shows what the colour lets
/// through, not a surface of the theme.
pub const CHECKER_LIGHT: Rgba = Rgba::hex(0xffffff);
pub const CHECKER_DARK: Rgba = Rgba::hex(0xcccccc);
/// The edge of a checker square, in pixels.
pub const CHECKER_CELL: f32 = 6.0;

/// Precision Studio colour picker layout metrics (`docs/design-v3/components.md` §5).
pub const FIELD_HEIGHT: f32 = 112.0;
pub const TRACK_HEIGHT: f32 = 10.0;
pub const SWATCH_SIZE: f32 = 22.0;
pub const SWATCH_GAP: f32 = 5.0;
pub const SWATCHES_PER_ROW: usize = 8;

/// Hue 0..=360, saturation and brightness 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
}

impl Hsv {
    /// The hue, saturation and brightness of an 8-bit colour. A grey has hue 0.
    pub fn from_rgb([r, g, b]: [u8; 3]) -> Self {
        let (r, g, b) = (
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let hue = if delta == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        Self {
            hue,
            saturation: if max == 0.0 { 0.0 } else { delta / max },
            value: max,
        }
    }

    /// The 8-bit colour, rounded. A hue of 360 is the hue of 0.
    pub fn to_rgb(self) -> [u8; 3] {
        let hue = self.hue.clamp(0.0, HUE_MAX) % HUE_MAX / 60.0;
        let saturation = self.saturation.clamp(0.0, 1.0);
        let value = self.value.clamp(0.0, 1.0);
        let chroma = value * saturation;
        let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
        let (r, g, b) = match hue as u8 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        let offset = value - chroma;
        let byte = |channel: f64| ((channel + offset) * 255.0).round().clamp(0.0, 255.0) as u8;
        [byte(r), byte(g), byte(b)]
    }
}

/// `0xRRGGBBAA` of a colour and its alpha.
pub fn pack(rgb: [u8; 3], alpha: u8) -> u32 {
    u32::from_be_bytes([rgb[0], rgb[1], rgb[2], alpha])
}

/// The channels of `0xRRGGBBAA`.
pub fn unpack(value: u32) -> ([u8; 3], u8) {
    let [r, g, b, a] = value.to_be_bytes();
    ([r, g, b], a)
}

/// `#rrggbbaa`, lower case, always with the alpha.
pub fn format_hex(value: u32) -> String {
    format!("#{value:08x}")
}

/// Why a text is not a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HexError {
    /// Not 6 or 8 digits.
    Length,
    /// A character that is not a hex digit.
    NotHex,
}

/// `#RRGGBB` or `#RRGGBBAA` (the `#` optional, either case, surrounding space
/// ignored) as `0xRRGGBBAA`; six digits are opaque.
pub fn parse_hex(text: &str) -> Result<u32, HexError> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !matches!(digits.len(), 6 | 8) {
        return Err(HexError::Length);
    }
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(HexError::NotHex);
    }
    let value = u32::from_str_radix(digits, 16).map_err(|_| HexError::NotHex)?;
    Ok(if digits.len() == 6 {
        value << 8 | 0xff
    } else {
        value
    })
}

/// The hue slider: whole degrees.
pub fn hue_range() -> SliderRange {
    SliderRange::new(0.0, HUE_MAX)
}

/// The alpha slider: whole steps of the stored byte.
pub fn alpha_range() -> SliderRange {
    SliderRange::new(0.0, ALPHA_MAX)
}

/// The colours of the hue track, from 0 to 360 degrees: the six pure hues and red
/// again. Between two neighbours the colour changes linearly in sRGB, so six two-stop
/// gradients draw the hue slider exactly.
pub fn hue_stops() -> [Rgba; 7] {
    std::array::from_fn(|index| {
        let [r, g, b] = Hsv {
            hue: index as f64 * 60.0,
            saturation: 1.0,
            value: 1.0,
        }
        .to_rgb();
        Rgba { r, g, b, a: 0xff }
    })
}

/// A key the saturation and brightness field answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldKey {
    /// Less saturation.
    Left,
    /// More saturation.
    Right,
    /// More brightness.
    Up,
    /// Less brightness.
    Down,
    /// Brightness by a tenth up.
    PageUp,
    /// Brightness by a tenth down.
    PageDown,
    /// No saturation.
    Home,
    /// Full saturation.
    End,
}

/// The state of one picker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorPicker {
    hsv: Hsv,
    alpha: u8,
    default: bool,
}

impl ColorPicker {
    /// A picker showing `value`; `None` is the default choice, with the controls resting
    /// on the first swatch.
    pub fn new(value: Option<u32>) -> Self {
        let mut picker = Self {
            hsv: Hsv::from_rgb(unpack(PRESETS[7]).0),
            alpha: 0xff,
            default: true,
        };
        picker.set_value(value);
        picker
    }

    /// The choice: the colour, or `None` for the theme's look.
    pub fn value(&self) -> Option<u32> {
        (!self.default).then(|| self.color())
    }

    /// The working colour as `0xRRGGBBAA`, also while the default is chosen.
    pub fn color(&self) -> u32 {
        pack(self.hsv.to_rgb(), self.alpha)
    }

    pub fn is_default(&self) -> bool {
        self.default
    }

    pub fn hue(&self) -> f64 {
        self.hsv.hue
    }

    pub fn saturation(&self) -> f64 {
        self.hsv.saturation
    }

    /// The brightness (HSV's value).
    pub fn brightness(&self) -> f64 {
        self.hsv.value
    }

    pub fn alpha(&self) -> u8 {
        self.alpha
    }

    /// The pure colour of the current hue, the field's background.
    pub fn hue_color(&self) -> Rgba {
        let [r, g, b] = Hsv {
            hue: self.hsv.hue,
            saturation: 1.0,
            value: 1.0,
        }
        .to_rgb();
        Rgba { r, g, b, a: 0xff }
    }

    /// The working colour without its alpha.
    pub fn opaque(&self) -> Rgba {
        let [r, g, b] = self.hsv.to_rgb();
        Rgba { r, g, b, a: 0xff }
    }

    /// The hex field's text: the colour, or nothing while the default is chosen.
    pub fn hex_text(&self) -> String {
        self.value().map(format_hex).unwrap_or_default()
    }

    /// The index in [`PRESETS`] of the swatch that is the chosen colour.
    pub fn preset(&self) -> Option<usize> {
        let value = self.value()?;
        PRESETS.iter().position(|preset| *preset == value)
    }

    /// Shows an outside value. A colour without a hue (grey, black) keeps the current
    /// hue. Whether the choice changed.
    pub fn set_value(&mut self, value: Option<u32>) -> bool {
        let before = self.value();
        match value {
            None => self.default = true,
            Some(value) => {
                let (rgb, alpha) = unpack(value);
                let derived = Hsv::from_rgb(rgb);
                let hue = if derived.saturation == 0.0 || derived.value == 0.0 {
                    self.hsv.hue
                } else {
                    derived.hue
                };
                self.hsv = Hsv { hue, ..derived };
                self.alpha = alpha;
                self.default = false;
            }
        }
        self.value() != before
    }

    /// Chooses the theme's look. Whether the choice changed.
    pub fn choose_default(&mut self) -> bool {
        self.set_value(None)
    }

    /// Chooses swatch `index` of [`PRESETS`], keeping the alpha the picker has: a
    /// swatch is a colour, not an opacity.
    pub fn choose_preset(&mut self, index: usize) -> bool {
        let Some(preset) = PRESETS.get(index) else {
            return false;
        };
        let alpha = self.alpha;
        self.set_value(Some(pack(unpack(*preset).0, alpha)))
    }

    /// A hue in degrees, clamped to 0..=360. Whether the choice changed.
    pub fn set_hue(&mut self, hue: f64) -> bool {
        let hue = if hue.is_finite() {
            hue.clamp(0.0, HUE_MAX)
        } else {
            0.0
        };
        self.edit(|picker| picker.hsv.hue = hue)
    }

    /// Saturation and brightness, each clamped to 0..=1, as a press or a drag on the
    /// field sets them. Whether the choice changed.
    pub fn set_saturation_brightness(&mut self, saturation: f64, brightness: f64) -> bool {
        let clamp = |value: f64| {
            if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let (saturation, brightness) = (clamp(saturation), clamp(brightness));
        self.edit(|picker| {
            picker.hsv.saturation = saturation;
            picker.hsv.value = brightness;
        })
    }

    /// The alpha byte, clamped to 0..=255 and rounded. Whether the choice changed.
    pub fn set_alpha(&mut self, alpha: f64) -> bool {
        let alpha = if alpha.is_finite() {
            alpha.round().clamp(0.0, ALPHA_MAX) as u8
        } else {
            0
        };
        self.edit(|picker| picker.alpha = alpha)
    }

    /// A key on the field. Whether the choice changed: a key at an end of the field
    /// changes nothing, but one pressed while the default is chosen still leaves it.
    pub fn field_key(&mut self, key: FieldKey) -> bool {
        // Whole percent, so repeated keys do not drift.
        let percent = |value: f64| (value * 100.0).round();
        let (saturation, brightness) = (percent(self.hsv.saturation), percent(self.hsv.value));
        let (step, page) = (FIELD_STEP * 100.0, FIELD_PAGE * 100.0);
        let (saturation, brightness) = match key {
            FieldKey::Left => (saturation - step, brightness),
            FieldKey::Right => (saturation + step, brightness),
            FieldKey::Up => (saturation, brightness + step),
            FieldKey::Down => (saturation, brightness - step),
            FieldKey::PageUp => (saturation, brightness + page),
            FieldKey::PageDown => (saturation, brightness - page),
            FieldKey::Home => (0.0, brightness),
            FieldKey::End => (100.0, brightness),
        };
        self.set_saturation_brightness(saturation / 100.0, brightness / 100.0)
    }

    /// Applies the hex field's text: a colour, or the default for an empty text. A text
    /// that is no colour changes nothing. Whether the choice changed.
    pub fn apply_hex(&mut self, text: &str) -> Result<bool, HexError> {
        if text.trim().is_empty() {
            return Ok(self.choose_default());
        }
        parse_hex(text).map(|value| self.set_value(Some(value)))
    }

    /// Runs an edit of the working colour; an edit leaves the default choice.
    fn edit(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let before = self.value();
        change(self);
        self.default = false;
        self.value() != before
    }
}

/// Every locale key of the picker.
pub const KEYS: [&str; 11] = [
    "controls.colorPicker.label",
    "controls.colorPicker.field",
    "controls.colorPicker.fieldValue",
    "controls.colorPicker.hue",
    "controls.colorPicker.alpha",
    "controls.colorPicker.hex",
    "controls.colorPicker.hexInvalid",
    "controls.colorPicker.swatches",
    "controls.colorPicker.swatch",
    "controls.colorPicker.preview",
    "controls.colorPicker.default",
];

/// The placeholder of the hex field while no colour is chosen. It is a format, not a
/// sentence, so it is the same in every language.
pub const HEX_PLACEHOLDER: &str = "#RRGGBBAA";

/// Every text of the picker, in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorPickerTexts {
    /// The name of the whole picker.
    pub label: String,
    /// The name of the saturation and brightness field.
    pub field: String,
    /// What the field says about its position, with `{{saturation}}` and
    /// `{{brightness}}` (see [`Self::field_value`]).
    field_value: String,
    pub hue: String,
    /// Opacity: the alpha slider.
    pub alpha: String,
    /// The name of the hex field.
    pub hex: String,
    /// Shown under the hex field when its text is no colour.
    pub hex_invalid: String,
    /// The name of the group of swatches.
    pub swatches: String,
    /// The name of each swatch of [`PRESETS`], in order.
    pub swatch: Vec<String>,
    pub preview: String,
    /// The button that chooses the theme's look.
    pub default_choice: String,
}

impl ColorPickerTexts {
    pub fn new(i18n: &I18n) -> Self {
        let t = |key: &str| i18n.t(&format!("controls.colorPicker.{key}"));
        Self {
            label: t("label"),
            field: t("field"),
            field_value: t("fieldValue"),
            hue: t("hue"),
            alpha: t("alpha"),
            hex: t("hex"),
            hex_invalid: t("hexInvalid"),
            swatches: t("swatches"),
            swatch: PRESETS
                .iter()
                .map(|preset| {
                    i18n.t_with(
                        "controls.colorPicker.swatch",
                        &Params::new().with("hex", format_hex(*preset)),
                    )
                })
                .collect(),
            preview: t("preview"),
            default_choice: t("default"),
        }
    }

    /// The field's position in words, from saturation and brightness (0..=1) in whole
    /// percents.
    pub fn field_value(&self, saturation: f64, brightness: f64) -> String {
        let percent = |value: f64| format!("{}", (value * 100.0).round());
        self.field_value
            .replace("{{saturation}}", &percent(saturation))
            .replace("{{brightness}}", &percent(brightness))
    }
}

#[cfg(test)]
mod tests;
