//! When an element with the keyboard focus draws its focus ring: WebKit's
//! `:focus-visible`, for one window, without a GUI.
//!
//! WebKit decides it per focus change and per key (`Element::focus`,
//! `EventHandler::internalKeyEvent`, `setHasFocusVisibleIfNeeded`):
//!
//! - a key that is an interaction with the page gives the focused element the ring, and a
//!   focus that code moves afterwards keeps showing it (the latest focus trigger is no
//!   longer a click);
//! - a press that moves the focus gives the new element no ring, and a focus that code
//!   moves after that shows none either (`wasLastFocusByClick`); a press elsewhere moves
//!   the focus to the page, where no ring is drawn;
//! - a pointer move changes nothing;
//! - a press on a scrollbar leaves the focus, and its ring, where they are.
//!
//! The GPUI interface has one focused element per window, so one flag per window stands
//! for both: [`FocusVisible`]. The pinned GPUI's own `last_input_was_keyboard` ends with
//! every pointer move, which is why the interface keeps this one (ADR 0056).
//!
//! Text fields are not ruled by this: WebKit draws their ring whenever they have the focus
//! (`shouldAlwaysHaveFocusVisibleWhenFocused`), and so does the GPUI text field.

/// A key press as [`FocusVisible::key`] reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusKey<'a> {
    /// The key's name as GPUI writes it (`"tab"`, `"a"`, `"shift"`).
    pub key: &'a str,
    /// The key types a character.
    pub types_text: bool,
    /// Shift is held.
    pub shift: bool,
    /// Control, Alt, Super or Fn is held.
    pub other_modifier: bool,
}

impl FocusKey<'_> {
    /// The keys that are modifiers alone. GPUI makes a keystroke of the release of a lone
    /// modifier, with no modifiers held.
    const MODIFIERS: [&'static str; 5] = ["shift", "control", "alt", "platform", "function"];

    /// Whether WebKit counts the key as an interaction with the page: no modifier held,
    /// or Shift with a key that types a character (`userHasInteractedViaKeyword`). A
    /// modifier alone is none. Tab and Shift+Tab always are: WebKit moves the focus for
    /// them with a trigger that shows the ring, whatever the key event's text.
    pub fn is_interaction(&self) -> bool {
        if Self::MODIFIERS.contains(&self.key) || self.other_modifier {
            return false;
        }
        !self.shift || self.types_text || self.key == "tab"
    }
}

/// Whether the focused element of a window shows its focus ring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FocusVisible {
    visible: bool,
    /// What [`Self::visible`] was before the latest press, for a press that turns out to
    /// leave the focus alone.
    before_press: bool,
}

impl FocusVisible {
    /// A window starts without a ring: nothing shows one before the first key. (WebKit
    /// would show one for a focus that code moves before any input; the interface moves
    /// none to an element with a ring before input.)
    pub const fn new() -> Self {
        Self {
            visible: false,
            before_press: false,
        }
    }

    /// The focused element draws its ring.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// A key was pressed. Returns whether the ring changed.
    pub fn key(&mut self, key: FocusKey<'_>) -> bool {
        if !key.is_interaction() || self.visible {
            return false;
        }
        self.visible = true;
        true
    }

    /// A button of the pointer, any of them, went down anywhere in the window. Returns
    /// whether the ring changed.
    pub fn press(&mut self) -> bool {
        self.before_press = self.visible;
        let changed = self.visible;
        self.visible = false;
        changed
    }

    /// The press last reported went to a scrollbar, which keeps the focus where it is:
    /// the ring is what it was before the press. Returns whether the ring changed.
    pub fn press_kept_focus(&mut self) -> bool {
        let changed = self.visible != self.before_press;
        self.visible = self.before_press;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(key: &str) -> FocusKey<'_> {
        FocusKey {
            key,
            types_text: key.chars().count() == 1,
            shift: false,
            other_modifier: false,
        }
    }

    #[test]
    fn a_window_starts_without_a_ring() {
        assert!(!FocusVisible::new().is_visible());
        assert_eq!(FocusVisible::new(), FocusVisible::default());
    }

    #[test]
    fn a_key_without_a_modifier_shows_the_ring_and_a_press_takes_it_away() {
        for key in [
            "tab", "right", "home", "pagedown", "enter", "escape", "space", "a", "0",
        ] {
            let mut focus = FocusVisible::new();
            assert!(focus.key(plain(key)), "{key}");
            assert!(focus.is_visible(), "{key}");
            assert!(!focus.key(plain(key)), "{key}: already shown");
            assert!(focus.press(), "{key}");
            assert!(!focus.is_visible(), "{key}");
            assert!(!focus.press(), "{key}: already gone");
        }
    }

    #[test]
    fn shift_counts_with_a_key_that_types_and_with_tab_only() {
        let shifted = |key, types_text| FocusKey {
            key,
            types_text,
            shift: true,
            other_modifier: false,
        };
        assert!(shifted("tab", false).is_interaction(), "Shift+Tab");
        assert!(shifted("a", true).is_interaction(), "Shift+A types A");
        assert!(!shifted("right", false).is_interaction(), "Shift+Right");
        assert!(!shifted("end", false).is_interaction(), "Shift+End");
    }

    #[test]
    fn a_shortcut_with_another_modifier_and_a_lone_modifier_show_nothing() {
        let mut focus = FocusVisible::new();
        for key in ["k", "a", "tab"] {
            let shortcut = FocusKey {
                key,
                types_text: true,
                shift: false,
                other_modifier: true,
            };
            assert!(!focus.key(shortcut), "Ctrl+{key}");
        }
        for key in ["shift", "control", "alt", "platform", "function"] {
            let lone = FocusKey {
                key,
                types_text: false,
                shift: false,
                other_modifier: false,
            };
            assert!(!focus.key(lone), "{key} alone");
        }
        assert!(!focus.is_visible());
    }

    #[test]
    fn a_shortcut_after_a_key_keeps_the_ring() {
        // The focus Ctrl+K (or any code) moves after a Tab is still a keyboard focus.
        let mut focus = FocusVisible::new();
        focus.key(plain("tab"));
        let shortcut = FocusKey {
            key: "k",
            types_text: true,
            shift: false,
            other_modifier: true,
        };
        assert!(!focus.key(shortcut));
        assert!(focus.is_visible());
    }

    #[test]
    fn a_press_on_a_scrollbar_leaves_the_ring_as_it_was() {
        let mut focus = FocusVisible::new();
        focus.key(plain("tab"));
        assert!(focus.press());
        assert!(focus.press_kept_focus(), "the ring is back");
        assert!(focus.is_visible());

        // Without a ring before the press there is none after it.
        let mut focus = FocusVisible::new();
        focus.key(plain("tab"));
        focus.press();
        assert!(!focus.press(), "a second press, on the page");
        assert!(!focus.press_kept_focus(), "nothing to bring back");
        assert!(!focus.is_visible());
    }
}
