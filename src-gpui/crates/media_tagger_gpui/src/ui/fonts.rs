//! The three fonts of design v2 (plan new-design-v2, D7), built into the binary so the
//! GPUI interface draws the same faces without relying on the system's fonts: Plus
//! Jakarta Sans for the interface, Sora for headings and the product name, JetBrains
//! Mono for paths, dimensions, counts and shortcuts.
//!
//! The pinned GPUI never sets a variation axis, so it draws the variable files in
//! `assets/fonts/` in their default instance, weight 400 for all three. Every other
//! weight the interface uses is a static instance of the same font in `assets/fonts/`,
//! cut by `scripts/gpui-font-instances.py`; GPUI picks the face of a family whose weight
//! is nearest to the one asked for (ADR 0047).

use std::borrow::Cow;

use gpui::App;
use media_tagger_client::theme::TYPOGRAPHY;

/// The family of ordinary text.
pub const SANS: &str = TYPOGRAPHY.sans[0];
/// Headings and the product name.
pub const DISPLAY: &str = TYPOGRAPHY.display[0];
/// Chips, counters, paths.
pub const MONO: &str = TYPOGRAPHY.mono[0];

/// The weight GPUI draws a variable font at: its default instance.
pub const VARIABLE_WEIGHT: f32 = 400.0;

/// A variable source in `assets/fonts/`: the face GPUI draws weight 400 of `family`
/// with.
#[derive(Debug, Clone, Copy)]
pub struct VariableFace {
    pub family: &'static str,
    /// The file in `assets/fonts/`.
    pub file: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! variable_face {
    ($family:expr, $file:literal) => {
        VariableFace {
            family: $family,
            file: $file,
            bytes: include_bytes!(concat!("../../assets/fonts/", $file)),
        }
    };
}

/// The variable files, one for each family.
pub const VARIABLE_FACES: &[VariableFace] = &[
    variable_face!(SANS, "PlusJakartaSans.ttf"),
    variable_face!(DISPLAY, "Sora.ttf"),
    variable_face!(MONO, "JetBrainsMono.ttf"),
];

/// A static instance of one of the fonts: the face GPUI draws `weight` of `family`
/// with.
#[derive(Debug, Clone, Copy)]
pub struct StaticFace {
    pub family: &'static str,
    pub weight: f32,
    /// The file in `assets/fonts/`, as `instances.json` there names it.
    pub file: &'static str,
    pub bytes: &'static [u8],
}

macro_rules! static_face {
    ($family:expr, $weight:literal, $file:literal) => {
        StaticFace {
            family: $family,
            weight: $weight,
            file: $file,
            bytes: include_bytes!(concat!("../../assets/fonts/", $file)),
        }
    };
}

/// Every weight besides 400 that the interface draws: medium, semibold and bold of the
/// interface's family, the heading weight of the display family, and medium and
/// semibold of the mono family (chips, the dock's counter, the labels of the file
/// details).
pub const STATIC_FACES: &[StaticFace] = &[
    static_face!(SANS, 500.0, "PlusJakartaSans-500.ttf"),
    static_face!(SANS, 600.0, "PlusJakartaSans-600.ttf"),
    static_face!(SANS, 700.0, "PlusJakartaSans-700.ttf"),
    static_face!(DISPLAY, 600.0, "Sora-600.ttf"),
    static_face!(MONO, 500.0, "JetBrainsMono-500.ttf"),
    static_face!(MONO, 600.0, "JetBrainsMono-600.ttf"),
];

/// Registers the fonts with the text system. Call once at startup.
pub fn register(cx: &App) -> gpui::Result<()> {
    let fonts = VARIABLE_FACES
        .iter()
        .map(|face| face.bytes)
        .chain(STATIC_FACES.iter().map(|face| face.bytes))
        .map(Cow::Borrowed)
        .collect();
    cx.text_system().add_fonts(fonts)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use media_tagger_client::theme::TYPOGRAPHY;

    use super::{
        StaticFace, VariableFace, DISPLAY, MONO, SANS, STATIC_FACES, VARIABLE_FACES,
        VARIABLE_WEIGHT,
    };

    /// What a TrueType file says about itself, read from its table directory and its
    /// `OS/2` and `name` tables.
    struct FaceInfo {
        variable: bool,
        weight: u16,
        /// The typographic family (name 16) or, without one, the family (name 1): the
        /// name the text system files a face under.
        family: String,
        full_name: String,
        postscript_name: String,
    }

    fn be16(data: &[u8], at: usize) -> usize {
        usize::from(u16::from_be_bytes([data[at], data[at + 1]]))
    }

    fn be32(data: &[u8], at: usize) -> usize {
        u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize
    }

    fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        (0..be16(font, 4))
            .map(|index| 12 + index * 16)
            .find(|record| &font[*record..*record + 4] == tag)
            .map(|record| {
                let offset = be32(font, record + 8);
                &font[offset..offset + be32(font, record + 12)]
            })
    }

    /// The Windows Unicode (platform 3, encoding 1) string of `name_id`.
    fn name(names: &[u8], name_id: usize) -> Option<String> {
        let strings = be16(names, 4);
        (0..be16(names, 2))
            .map(|index| 6 + index * 12)
            .find(|record| {
                be16(names, *record) == 3
                    && be16(names, record + 2) == 1
                    && be16(names, record + 6) == name_id
            })
            .map(|record| {
                let start = strings + be16(names, record + 10);
                let (pairs, _) = names[start..start + be16(names, record + 8)].as_chunks::<2>();
                let units: Vec<u16> = pairs.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
                String::from_utf16(&units).expect("a UTF-16 name")
            })
    }

    fn face_info(font: &[u8]) -> FaceInfo {
        // TrueType outlines (version tag 0x00010000).
        assert_eq!(&font[..4], &[0, 1, 0, 0]);
        let names = table(font, b"name").expect("a name table");
        let text = |name_id| name(names, name_id);
        FaceInfo {
            variable: table(font, b"fvar").is_some(),
            weight: be16(table(font, b"OS/2").expect("an OS/2 table"), 4) as u16,
            family: text(16).or_else(|| text(1)).expect("a family name"),
            full_name: text(4).expect("a full name"),
            postscript_name: text(6).expect("a PostScript name"),
        }
    }

    fn static_weights(family: &str) -> Vec<f32> {
        STATIC_FACES
            .iter()
            .filter(|face| face.family == family)
            .map(|face| face.weight)
            .collect()
    }

    /// The three families of design v2 (D7), the first of each list of the typography
    /// tokens.
    #[test]
    fn the_families_are_those_of_the_design_system() {
        assert_eq!(
            (SANS, DISPLAY, MONO),
            ("Plus Jakarta Sans", "Sora", "JetBrains Mono")
        );
    }

    /// The pinned GPUI draws a variable font at its default instance: each variable file
    /// stands for weight 400 of its family and nothing else, so its default instance
    /// must be 400 (D7).
    #[test]
    fn the_variable_fonts_are_the_faces_of_weight_400() {
        let families: Vec<&str> = VARIABLE_FACES.iter().map(|face| face.family).collect();
        assert_eq!(families, [SANS, DISPLAY, MONO]);
        for VariableFace {
            family,
            file,
            bytes,
        } in VARIABLE_FACES
        {
            let info = face_info(bytes);
            let family = *family;
            assert!(file.starts_with(&family.replace(' ', "")), "{file}");
            assert!(info.variable, "{family}");
            assert_eq!(info.family, family);
            assert_eq!(f32::from(info.weight), VARIABLE_WEIGHT, "{family}");
        }
    }

    /// GPUI files a face under its family and picks it by the weight of its `OS/2`
    /// table, so each file must say the family and the weight it is registered for,
    /// and no two faces may be the same one.
    #[test]
    fn each_static_face_says_the_family_and_the_weight_it_is_registered_for() {
        let mut postscript_names: HashSet<String> = VARIABLE_FACES
            .iter()
            .map(|face| face_info(face.bytes).postscript_name)
            .collect();
        let mut full_names = HashSet::new();
        let mut slots = HashSet::new();
        for StaticFace {
            family,
            weight,
            file,
            bytes,
        } in STATIC_FACES
        {
            let info = face_info(bytes);
            assert!(!info.variable, "{file} is a static instance");
            assert_eq!(info.family, *family, "{file}");
            assert_eq!(f32::from(info.weight), *weight, "{file}");
            assert_ne!(*weight, VARIABLE_WEIGHT, "{file}: 400 is the variable file");
            assert!(
                file.starts_with(&format!("{}-{weight}", family.replace(' ', ""))),
                "{file} is named by its family and weight"
            );
            assert!(
                info.postscript_name
                    .starts_with(&format!("{}-", family.replace(' ', ""))),
                "{file}: {}",
                info.postscript_name
            );
            assert!(
                postscript_names.insert(info.postscript_name.clone()),
                "{file}: the PostScript name {} is taken",
                info.postscript_name
            );
            assert!(
                full_names.insert(info.full_name.clone()),
                "{file}: the full name {} is taken",
                info.full_name
            );
            assert!(
                slots.insert((*family, info.weight)),
                "{file}: a second face of {family} at {weight}"
            );
        }
    }

    /// Every weight the tokens name has a face of the interface's family, the heading
    /// weight has a face of the display family, and the two weights mono text is set in
    /// have a face of JetBrains Mono. A weight without a face would be drawn with the
    /// nearest one.
    #[test]
    fn every_weight_of_the_typography_tokens_has_a_face() {
        let sans = static_weights(SANS);
        for weight in [
            TYPOGRAPHY.weight_medium,
            TYPOGRAPHY.weight_semibold,
            TYPOGRAPHY.heading_weight,
            TYPOGRAPHY.weight_bold,
            gpui::FontWeight::BOLD.0,
        ] {
            assert!(sans.contains(&weight), "{SANS} {weight}");
        }
        assert_eq!(static_weights(DISPLAY), [TYPOGRAPHY.heading_weight]);
        let mono = static_weights(MONO);
        for weight in [TYPOGRAPHY.weight_medium, TYPOGRAPHY.weight_semibold] {
            assert!(mono.contains(&weight), "{MONO} {weight}");
        }
    }

    /// `instances.json` is the record of `scripts/gpui-font-instances.py`: the faces
    /// registered here are exactly the files it lists, each with its family and weight.
    #[test]
    fn the_registered_faces_are_the_instances_of_the_generator() {
        let manifest = include_str!("../../assets/fonts/instances.json");
        assert_eq!(
            manifest.matches(r#""file": "#).count(),
            STATIC_FACES.len(),
            "one registered face for each instance"
        );
        for face in STATIC_FACES {
            let entry = manifest
                .split('{')
                .find(|entry| entry.contains(&format!(r#""file": "{}""#, face.file)))
                .unwrap_or_else(|| panic!("{} is not in instances.json", face.file));
            assert!(
                entry.contains(&format!(r#""family": "{}""#, face.family)),
                "{}: {entry}",
                face.file
            );
            assert!(
                entry.contains(&format!(r#""weight": {}"#, face.weight)),
                "{}: {entry}",
                face.file
            );
        }
    }
}
