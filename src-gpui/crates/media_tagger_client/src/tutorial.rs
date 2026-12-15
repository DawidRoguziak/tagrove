//! First-run onboarding tutorial modal model and static 12-slide catalog.
//!
//! Pure presentation state without GUI dependencies: holds whether the tutorial
//! modal is open, which slide is active, and the static metadata (ID, GIF asset
//! filename, and locale keys) for each slide. Persistence of completion
//! (`tutorialCompleted` in `ui-preferences.json`) lives in [`crate::prefs`] and
//! [`crate::runtime::AppRuntime`].

/// Static metadata for one slide in the onboarding tutorial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TutorialSlide {
    /// Stable lowercase identifier (`folders`, `gallery`, ...).
    pub id: &'static str,
    /// Embedded GIF asset filename under `assets/tutorial/`.
    pub filename: &'static str,
    /// Locale key of the slide's title.
    pub title_key: &'static str,
    /// Locale key of the slide's 1–2 sentence description.
    pub description_key: &'static str,
}

/// The 12 slides of the first-run onboarding tour, in presentation order.
pub const TUTORIAL_SLIDES: &[TutorialSlide] = &[
    TutorialSlide {
        id: "folders",
        filename: "01-folders.gif",
        title_key: "tutorial.slides.folders.title",
        description_key: "tutorial.slides.folders.description",
    },
    TutorialSlide {
        id: "gallery",
        filename: "02-gallery.gif",
        title_key: "tutorial.slides.gallery.title",
        description_key: "tutorial.slides.gallery.description",
    },
    TutorialSlide {
        id: "search",
        filename: "03-search.gif",
        title_key: "tutorial.slides.search.title",
        description_key: "tutorial.slides.search.description",
    },
    TutorialSlide {
        id: "tag-list",
        filename: "04-tag-list.gif",
        title_key: "tutorial.slides.tag-list.title",
        description_key: "tutorial.slides.tag-list.description",
    },
    TutorialSlide {
        id: "lightbox",
        filename: "05-lightbox.gif",
        title_key: "tutorial.slides.lightbox.title",
        description_key: "tutorial.slides.lightbox.description",
    },
    TutorialSlide {
        id: "tagging",
        filename: "06-tagging.gif",
        title_key: "tutorial.slides.tagging.title",
        description_key: "tutorial.slides.tagging.description",
    },
    TutorialSlide {
        id: "favorites",
        filename: "07-favorites.gif",
        title_key: "tutorial.slides.favorites.title",
        description_key: "tutorial.slides.favorites.description",
    },
    TutorialSlide {
        id: "bulk",
        filename: "08-bulk.gif",
        title_key: "tutorial.slides.bulk.title",
        description_key: "tutorial.slides.bulk.description",
    },
    TutorialSlide {
        id: "groups",
        filename: "09-groups.gif",
        title_key: "tutorial.slides.groups.title",
        description_key: "tutorial.slides.groups.description",
    },
    TutorialSlide {
        id: "tags-v2",
        filename: "10-tags-v2.gif",
        title_key: "tutorial.slides.tags-v2.title",
        description_key: "tutorial.slides.tags-v2.description",
    },
    TutorialSlide {
        id: "duplicates",
        filename: "11-duplicates.gif",
        title_key: "tutorial.slides.duplicates.title",
        description_key: "tutorial.slides.duplicates.description",
    },
    TutorialSlide {
        id: "appearance",
        filename: "12-appearance.gif",
        title_key: "tutorial.slides.appearance.title",
        description_key: "tutorial.slides.appearance.description",
    },
];

/// Non-slide locale keys used by the tutorial modal and Settings → About replay card.
pub const TUTORIAL_UI_KEYS: &[&str] = &[
    "tutorial.modalTitle",
    "tutorial.stepCounter",
    "tutorial.previous",
    "tutorial.next",
    "tutorial.skip",
    "tutorial.finish",
    "tutorial.play",
    "tutorial.pause",
    "settings.about.tutorialTitle",
    "settings.about.tutorialDescription",
    "settings.about.replayTutorial",
];

/// Commands handled by the tutorial model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutorialInput {
    /// Opens (or reopens) the tutorial at the first slide.
    Open,
    /// Steps forward one slide; no-op when closed or on the last slide.
    Next,
    /// Steps backward one slide; no-op when closed or on the first slide.
    Prev,
    /// Jumps directly to `index`; no-op when closed or out of bounds.
    GoTo(usize),
    /// Closes the tutorial (Skip, Finish, Close button, Escape, or backdrop).
    Dismiss,
}

/// Pure state of the onboarding tutorial modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tutorial {
    open: bool,
    slide_index: usize,
}

impl Tutorial {
    /// Starts the model open (first launch) or closed (completed / suppressed).
    pub const fn new(open: bool) -> Self {
        Self {
            open,
            slide_index: 0,
        }
    }

    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub const fn slide_index(&self) -> usize {
        self.slide_index
    }

    pub const fn slide_count(&self) -> usize {
        TUTORIAL_SLIDES.len()
    }

    pub const fn current_slide(&self) -> &'static TutorialSlide {
        &TUTORIAL_SLIDES[self.slide_index]
    }

    pub const fn is_first(&self) -> bool {
        self.slide_index == 0
    }

    pub const fn is_last(&self) -> bool {
        self.slide_index + 1 >= TUTORIAL_SLIDES.len()
    }

    /// Applies `input` to the tutorial state.
    pub fn handle(&mut self, input: TutorialInput) {
        match input {
            TutorialInput::Open => {
                self.open = true;
                self.slide_index = 0;
            }
            TutorialInput::Next => {
                if self.open && self.slide_index + 1 < TUTORIAL_SLIDES.len() {
                    self.slide_index += 1;
                }
            }
            TutorialInput::Prev => {
                if self.open && self.slide_index > 0 {
                    self.slide_index -= 1;
                }
            }
            TutorialInput::GoTo(index) => {
                if self.open && index < TUTORIAL_SLIDES.len() {
                    self.slide_index = index;
                }
            }
            TutorialInput::Dismiss => {
                self.open = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Tutorial, TutorialInput, TUTORIAL_SLIDES, TUTORIAL_UI_KEYS};
    use crate::i18n::{I18n, Language, Params};

    #[test]
    fn catalog_has_twelve_distinct_slides_and_gifs() {
        assert_eq!(TUTORIAL_SLIDES.len(), 12);
        let ids: BTreeSet<_> = TUTORIAL_SLIDES.iter().map(|s| s.id).collect();
        let files: BTreeSet<_> = TUTORIAL_SLIDES.iter().map(|s| s.filename).collect();
        assert_eq!(ids.len(), 12);
        assert_eq!(files.len(), 12);
        for (index, slide) in TUTORIAL_SLIDES.iter().enumerate() {
            assert!(
                slide.filename.starts_with(&format!("{:02}-", index + 1))
                    && slide.filename.ends_with(".gif"),
                "{slide:?}"
            );
            assert_eq!(
                slide.title_key,
                format!("tutorial.slides.{}.title", slide.id)
            );
            assert_eq!(
                slide.description_key,
                format!("tutorial.slides.{}.description", slide.id)
            );
        }
    }

    #[test]
    fn navigation_clamps_to_bounds_and_ignores_moves_while_closed() {
        let mut tutorial = Tutorial::new(true);
        assert!(tutorial.is_open());
        assert!(tutorial.is_first());
        assert!(!tutorial.is_last());
        assert_eq!(tutorial.slide_index(), 0);
        assert_eq!(tutorial.slide_count(), 12);
        assert_eq!(tutorial.current_slide().id, "folders");

        tutorial.handle(TutorialInput::Prev);
        assert_eq!(tutorial.slide_index(), 0, "prev at 0 stays at 0");

        tutorial.handle(TutorialInput::Next);
        assert_eq!(tutorial.slide_index(), 1);
        assert_eq!(tutorial.current_slide().id, "gallery");

        tutorial.handle(TutorialInput::GoTo(11));
        assert!(tutorial.is_last());
        assert_eq!(tutorial.current_slide().id, "appearance");

        tutorial.handle(TutorialInput::Next);
        assert_eq!(tutorial.slide_index(), 11, "next at last stays at last");

        tutorial.handle(TutorialInput::GoTo(99));
        assert_eq!(tutorial.slide_index(), 11, "out-of-bounds GoTo ignored");
        tutorial.handle(TutorialInput::Prev);
        tutorial.handle(TutorialInput::GoTo(TUTORIAL_SLIDES.len()));
        assert_eq!(
            tutorial.slide_index(),
            10,
            "GoTo one past the last slide is out of bounds too"
        );
        tutorial.handle(TutorialInput::Next);

        tutorial.handle(TutorialInput::Prev);
        assert_eq!(tutorial.slide_index(), 10);

        tutorial.handle(TutorialInput::Dismiss);
        assert!(!tutorial.is_open());

        // Commands while closed do not move the slide.
        tutorial.handle(TutorialInput::Next);
        tutorial.handle(TutorialInput::Prev);
        tutorial.handle(TutorialInput::GoTo(3));
        assert_eq!(tutorial.slide_index(), 10);

        // Re-opening resets to slide 0.
        tutorial.handle(TutorialInput::Open);
        assert!(tutorial.is_open());
        assert_eq!(tutorial.slide_index(), 0);
        assert!(tutorial.is_first());
    }

    #[test]
    fn is_first_holds_only_on_the_first_slide() {
        let mut tutorial = Tutorial::new(true);
        assert!(tutorial.is_first());

        tutorial.handle(TutorialInput::Next);
        assert_eq!(tutorial.slide_index(), 1);
        assert!(!tutorial.is_first(), "slide 1 is not the first");

        tutorial.handle(TutorialInput::GoTo(11));
        assert!(!tutorial.is_first(), "the last slide is not the first");

        tutorial.handle(TutorialInput::GoTo(0));
        assert!(tutorial.is_first());
    }

    #[test]
    fn every_tutorial_key_resolves_in_every_language() {
        for language in Language::ALL {
            let i18n = I18n::new(language);
            for key in TUTORIAL_UI_KEYS {
                let text = i18n.t(key);
                assert_ne!(text, *key, "{language:?}: missing {key}");
                assert!(!text.trim().is_empty(), "{language:?}: empty {key}");
            }
            for slide in TUTORIAL_SLIDES {
                for key in [slide.title_key, slide.description_key] {
                    let text = i18n.t(key);
                    assert_ne!(text, key, "{language:?}: missing {key}");
                    assert!(!text.trim().is_empty(), "{language:?}: empty {key}");
                }
            }
            let counter = i18n.t_with(
                "tutorial.stepCounter",
                &Params::new().with("current", 1).with("total", 12),
            );
            assert!(
                counter.contains('1') && counter.contains("12") && !counter.contains("{{"),
                "{language:?}: bad stepCounter {counter:?}"
            );
        }
    }
}
