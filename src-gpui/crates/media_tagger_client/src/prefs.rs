//! UI preferences: the theme (light or dark), the palette (design v2) and the language,
//! the settings kept outside the database. The first two and the language were the
//! Solid frontend's `localStorage` keys `media-tagger.theme` and `media-tagger.language`;
//! the palette came with design v2 (plan new-design-v2, D5). The GPUI application keeps
//! them in a file of the profile directory behind the [`PrefsStore`] port.
//!
//! Like `localStorage` in the Solid frontend, the store is best effort: reading never
//! fails (an unreadable or damaged file reads as "nothing stored"), and a failed save
//! must not stop the change of theme or language for the running session.

mod file_store;
#[cfg(any(test, feature = "test-support"))]
mod memory;

use std::{
    fmt::{Display, Formatter},
    io,
};

use serde_json::{Map, Value};

pub use file_store::{FilePrefsStore, PREFS_FILE_NAME};
#[cfg(any(test, feature = "test-support"))]
pub use memory::MemoryPrefsStore;

use crate::{
    i18n::{initial_language, Language, LocaleEnvironment},
    theme::{Palette, ThemeName},
};

/// User override for UI motion (`ui-preferences.json` key `"motion"`, ADR 0085).
/// `System` (default) follows GPUI's `cx.reduce_motion()`; `Reduce` forces zero-duration
/// transitions; `Full` forces animations on regardless of OS setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MotionPreference {
    #[default]
    System,
    Reduce,
    Full,
}

impl MotionPreference {
    pub const ALL: [Self; 3] = [Self::System, Self::Reduce, Self::Full];

    /// The value of the stored preference (`"system" | "reduce" | "full"`).
    pub const fn css_name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Reduce => "reduce",
            Self::Full => "full",
        }
    }

    /// The motion preference named exactly `name`.
    pub fn from_css_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|pref| pref.css_name() == name)
    }

    /// Resolves whether UI motion should be reduced given the OS/GPUI preference.
    pub const fn effective_reduce_motion(self, os_reduce_motion: bool) -> bool {
        match self {
            Self::System => os_reduce_motion,
            Self::Reduce => true,
            Self::Full => false,
        }
    }
}

/// The stored preferences; `None` is "not stored", which falls back to the default
/// theme, the default palette, the system language, the system motion preference, or
/// an incomplete onboarding tutorial.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Prefs {
    pub theme: Option<ThemeName>,
    pub palette: Option<Palette>,
    pub language: Option<Language>,
    pub motion: Option<MotionPreference>,
    pub tutorial_completed: Option<bool>,
}

/// The member names of the preferences file.
const THEME_KEY: &str = "theme";
const PALETTE_KEY: &str = "palette";
const LANGUAGE_KEY: &str = "language";
const MOTION_KEY: &str = "motion";
const TUTORIAL_COMPLETED_KEY: &str = "tutorialCompleted";

impl Prefs {
    /// `readInitialTheme`: the stored theme, else dark.
    pub fn theme_or_default(&self) -> ThemeName {
        self.theme.unwrap_or_default()
    }

    /// The stored palette, else Indigo. A file written before design v2 has none.
    pub fn palette_or_default(&self) -> Palette {
        self.palette.unwrap_or_default()
    }

    /// `resolveInitialLanguage`: the stored language, else the system locale, else
    /// English.
    pub fn language_or_system(&self, environment: &LocaleEnvironment) -> Language {
        initial_language(self.language, environment)
    }

    /// The stored motion preference, else [`MotionPreference::System`].
    pub fn motion_or_default(&self) -> MotionPreference {
        self.motion.unwrap_or_default()
    }

    /// Whether the user has dismissed/completed the first-run onboarding tutorial
    /// (`false` when absent).
    pub fn tutorial_completed_or_default(&self) -> bool {
        self.tutorial_completed.unwrap_or(false)
    }

    pub fn with_theme(self, theme: ThemeName) -> Self {
        Self {
            theme: Some(theme),
            ..self
        }
    }

    pub fn with_palette(self, palette: Palette) -> Self {
        Self {
            palette: Some(palette),
            ..self
        }
    }

    pub fn with_language(self, language: Language) -> Self {
        Self {
            language: Some(language),
            ..self
        }
    }

    pub fn with_motion(self, motion: MotionPreference) -> Self {
        Self {
            motion: Some(motion),
            ..self
        }
    }

    pub fn with_tutorial_completed(self, completed: bool) -> Self {
        Self {
            tutorial_completed: Some(completed),
            ..self
        }
    }

    /// The preferences of a file's text. Each member is read on its own, as the two
    /// `localStorage` keys are: a theme other than exactly `light` or `dark` is not
    /// stored, nor is a palette other than exactly one of [`Palette::css_name`], nor is a
    /// motion value other than one of [`MotionPreference::css_name`], a language is
    /// normalized like a stored one in `core.ts`, unknown members are ignored, and text
    /// that is not a JSON object stores nothing.
    pub fn parse(text: &str) -> Self {
        let Ok(Value::Object(members)) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let text_of = |key| members.get(key).and_then(Value::as_str);
        Self {
            theme: text_of(THEME_KEY).and_then(ThemeName::from_css_name),
            palette: text_of(PALETTE_KEY).and_then(Palette::from_css_name),
            language: text_of(LANGUAGE_KEY).and_then(Language::normalize),
            motion: text_of(MOTION_KEY).and_then(MotionPreference::from_css_name),
            tutorial_completed: members.get(TUTORIAL_COMPLETED_KEY).and_then(Value::as_bool),
        }
    }

    /// The file text of these preferences; only stored values are written.
    pub fn to_json(&self) -> String {
        let mut members = Map::new();
        if let Some(theme) = self.theme {
            members.insert(THEME_KEY.to_owned(), theme.css_name().into());
        }
        if let Some(palette) = self.palette {
            members.insert(PALETTE_KEY.to_owned(), palette.css_name().into());
        }
        if let Some(language) = self.language {
            members.insert(LANGUAGE_KEY.to_owned(), language.code().into());
        }
        if let Some(motion) = self.motion {
            members.insert(MOTION_KEY.to_owned(), motion.css_name().into());
        }
        if let Some(tutorial_completed) = self.tutorial_completed {
            members.insert(TUTORIAL_COMPLETED_KEY.to_owned(), tutorial_completed.into());
        }
        let mut text = Value::Object(members).to_string();
        text.push('\n');
        text
    }
}

/// Why preferences could not be saved.
#[derive(Debug)]
pub struct PrefsError {
    operation: &'static str,
    source: io::Error,
}

impl PrefsError {
    pub(crate) fn new(operation: &'static str, source: io::Error) -> Self {
        Self { operation, source }
    }

    /// The I/O error behind the failure.
    pub fn io(&self) -> &io::Error {
        &self.source
    }
}

impl Display for PrefsError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "cannot {} the UI preferences: {}",
            self.operation, self.source
        )
    }
}

impl std::error::Error for PrefsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Where the UI preferences live. The application uses [`FilePrefsStore`]; tests use
/// [`MemoryPrefsStore`] (feature `test-support`).
///
/// Both methods touch storage, so a view never calls them on the UI thread: the
/// adapter loads once during startup and saves on its executor.
pub trait PrefsStore: Send + Sync {
    /// The stored preferences; nothing stored, unreadable or damaged storage reads as
    /// [`Prefs::default`]. Never fails and never panics.
    fn load(&self) -> Prefs;

    /// Replaces the stored preferences with `prefs`.
    fn save(&self, prefs: &Prefs) -> Result<(), PrefsError>;
}

#[cfg(test)]
mod tests {
    use super::{MotionPreference, Prefs};
    use crate::{
        i18n::{Language, LocaleEnvironment},
        theme::{Palette, ThemeName},
    };

    #[test]
    fn preferences_round_trip_through_their_text() {
        for prefs in [
            Prefs::default(),
            Prefs::default().with_theme(ThemeName::Light),
            Prefs::default().with_palette(Palette::TealCoral),
            Prefs::default()
                .with_theme(ThemeName::Light)
                .with_palette(Palette::Obsidian)
                .with_language(Language::De),
            Prefs::default().with_language(Language::Cs),
            Prefs::default()
                .with_theme(ThemeName::Dark)
                .with_language(Language::Zh),
        ] {
            assert_eq!(Prefs::parse(&prefs.to_json()), prefs, "{prefs:?}");
        }
        // Compared as JSON values, not bytes: when the whole src-gpui workspace is
        // built, gpui turns on serde_json's `preserve_order`, which changes the order
        // in which `Map` writes its members.
        let text = Prefs::default()
            .with_theme(ThemeName::Light)
            .with_palette(Palette::Primer)
            .with_language(Language::Pl)
            .to_json();
        assert!(text.ends_with('\n'), "{text:?}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            serde_json::json!({"language": "pl", "palette": "primer", "theme": "light"})
        );
        for palette in Palette::ALL {
            assert_eq!(
                Prefs::parse(&Prefs::default().with_palette(palette).to_json()).palette,
                Some(palette)
            );
        }
        for motion in MotionPreference::ALL {
            assert_eq!(
                Prefs::parse(&Prefs::default().with_motion(motion).to_json()).motion,
                Some(motion)
            );
        }
        let with_motion = Prefs::default()
            .with_theme(ThemeName::Dark)
            .with_motion(MotionPreference::Reduce)
            .to_json();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&with_motion).unwrap(),
            serde_json::json!({"theme": "dark", "motion": "reduce"})
        );
        for completed in [false, true] {
            assert_eq!(
                Prefs::parse(
                    &Prefs::default()
                        .with_tutorial_completed(completed)
                        .to_json()
                )
                .tutorial_completed,
                Some(completed)
            );
        }
        let with_tutorial = Prefs::default()
            .with_theme(ThemeName::Dark)
            .with_tutorial_completed(true)
            .to_json();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&with_tutorial).unwrap(),
            serde_json::json!({"theme": "dark", "tutorialCompleted": true})
        );
        assert_eq!(Prefs::default().to_json(), "{}\n");
    }

    #[test]
    fn a_prefs_error_names_its_io_error_as_its_source() {
        use std::error::Error;

        let error = super::PrefsError::new(
            "save",
            std::io::Error::new(std::io::ErrorKind::StorageFull, "synthetic failure"),
        );

        let source = error.source().expect("the I/O error is the source");
        let io = source
            .downcast_ref::<std::io::Error>()
            .expect("the source is an io::Error");
        assert_eq!(io.kind(), std::io::ErrorKind::StorageFull);
        assert_eq!(error.io().kind(), io.kind());
    }

    #[test]
    fn damaged_text_stores_nothing() {
        for text in [
            "",
            "{",
            "null",
            "[\"light\"]",
            "\"dark\"",
            "{\"theme\": \"dark\"",
            "\u{0}\u{1}garbage",
        ] {
            assert_eq!(Prefs::parse(text), Prefs::default(), "{text:?}");
        }
    }

    #[test]
    fn each_member_is_read_on_its_own() {
        assert_eq!(
            Prefs::parse(r#"{"theme": "solarized", "language": "pl"}"#),
            Prefs::default().with_language(Language::Pl),
            "an unknown theme does not discard the language"
        );
        assert_eq!(
            Prefs::parse(r#"{"theme": "light", "language": "sv"}"#),
            Prefs::default().with_theme(ThemeName::Light)
        );
        assert_eq!(
            Prefs::parse(r#"{"theme": "Dark", "language": 3}"#),
            Prefs::default(),
            "the theme is matched exactly; a language must be text"
        );
        assert_eq!(
            Prefs::parse(r#"{"palette": "solarized", "theme": "light"}"#),
            Prefs::default().with_theme(ThemeName::Light),
            "an unknown palette does not discard the theme"
        );
        assert_eq!(
            Prefs::parse(r#"{"palette": "Teal-Coral", "language": "pl"}"#),
            Prefs::default().with_language(Language::Pl),
            "the palette is matched exactly"
        );
        assert_eq!(
            Prefs::parse(r#"{"palette": 2, "theme": "dark"}"#),
            Prefs::default().with_theme(ThemeName::Dark),
            "a palette must be text"
        );
        assert_eq!(
            Prefs::parse(r#"{"palette": "obsidian", "theme": "solarized"}"#),
            Prefs::default().with_palette(Palette::Obsidian),
            "an unknown theme does not discard the palette"
        );
        assert_eq!(
            Prefs::parse(r#"{"language": " fr-FR ", "extra": true}"#),
            Prefs::default().with_language(Language::Fr),
            "a stored language is normalized like the one in localStorage"
        );
        assert_eq!(
            Prefs::parse(r#"{"motion": "instant", "theme": "light"}"#),
            Prefs::default().with_theme(ThemeName::Light),
            "an unknown motion value is ignored and keeps other prefs"
        );
        assert_eq!(
            Prefs::parse(r#"{"motion": "Reduce", "theme": "dark"}"#),
            Prefs::default().with_theme(ThemeName::Dark),
            "motion is matched case-sensitively"
        );
        assert_eq!(
            Prefs::parse(r#"{"motion": true, "palette": "primer"}"#),
            Prefs::default().with_palette(Palette::Primer),
            "motion must be text"
        );
        assert_eq!(
            Prefs::parse(r#"{"tutorialCompleted": "true", "theme": "light"}"#),
            Prefs::default().with_theme(ThemeName::Light),
            "tutorialCompleted must be a JSON boolean"
        );
        assert_eq!(
            Prefs::parse(r#"{"tutorialCompleted": 1, "palette": "obsidian"}"#),
            Prefs::default().with_palette(Palette::Obsidian),
            "numeric tutorialCompleted is ignored and keeps other prefs"
        );
        assert!(!Prefs::default().tutorial_completed_or_default());
        assert!(!Prefs::parse(r#"{"theme": "light"}"#).tutorial_completed_or_default());
        assert!(Prefs::default()
            .with_tutorial_completed(true)
            .tutorial_completed_or_default());
        assert!(!Prefs::default()
            .with_tutorial_completed(false)
            .tutorial_completed_or_default());
    }

    #[test]
    fn motion_defaults_to_system_and_resolves_against_os_setting() {
        assert_eq!(MotionPreference::default(), MotionPreference::System);
        assert_eq!(
            MotionPreference::ALL.map(MotionPreference::css_name),
            ["system", "reduce", "full"]
        );
        assert_eq!(
            Prefs::default().motion_or_default(),
            MotionPreference::System
        );
        assert_eq!(
            Prefs::parse(r#"{"theme": "light"}"#).motion_or_default(),
            MotionPreference::System,
            "missing motion key defaults to System"
        );
        assert_eq!(
            Prefs::parse(r#"{"motion": "unknown"}"#).motion_or_default(),
            MotionPreference::System,
            "unknown motion string defaults to System"
        );
        assert_eq!(
            Prefs::default()
                .with_motion(MotionPreference::Full)
                .motion_or_default(),
            MotionPreference::Full
        );

        assert!(!MotionPreference::System.effective_reduce_motion(false));
        assert!(MotionPreference::System.effective_reduce_motion(true));
        assert!(MotionPreference::Reduce.effective_reduce_motion(false));
        assert!(MotionPreference::Reduce.effective_reduce_motion(true));
        assert!(!MotionPreference::Full.effective_reduce_motion(false));
        assert!(!MotionPreference::Full.effective_reduce_motion(true));
    }

    #[test]
    fn defaults_follow_the_solid_frontend() {
        let polish = LocaleEnvironment {
            lang: Some("pl_PL.UTF-8".into()),
            ..Default::default()
        };

        assert_eq!(Prefs::default().theme_or_default(), ThemeName::Dark);
        assert_eq!(Prefs::default().palette_or_default(), Palette::Indigo);
        assert_eq!(
            Prefs::parse(r#"{"theme": "light"}"#).palette_or_default(),
            Palette::Indigo,
            "a file from before design v2 opens on Indigo"
        );
        assert_eq!(
            Prefs::default()
                .with_palette(Palette::Primer)
                .palette_or_default(),
            Palette::Primer
        );
        assert_eq!(Prefs::default().language_or_system(&polish), Language::Pl);
        assert_eq!(
            Prefs::default()
                .with_language(Language::Ja)
                .language_or_system(&polish),
            Language::Ja
        );
        assert_eq!(
            Prefs::default().language_or_system(&LocaleEnvironment::default()),
            Language::En
        );
    }
}
