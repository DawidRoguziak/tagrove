//! The shortcut registry of the application: its key contexts and the shortcuts bound
//! in them (ADR 0038, "GPUI port: keys and text fields").
//!
//! GPUI matches a key binding against the key contexts on the path from the focused
//! element to the window's root. The application nests them like this, outermost
//! first:
//!
//! - `UiLayers` (`ui::layers`): Escape, Tab and Shift+Tab of the overlay layer stack;
//! - [`KeyContext::Shell`]: the main window's content, whatever view it shows;
//! - [`KeyContext::Gallery`] or [`KeyContext::Settings`]: the view shown;
//! - the contexts of controls (`TextInput`, the slider, the segmented control).
//!
//! Rules every entry of [`SHORTCUTS`] keeps (tested): it has a context, never none,
//! and a key that types a character (a letter, a digit or Space, also with Shift) is
//! bound only outside a text field, which the adapter expresses with
//! `text_input::outside_text_input(context)`. There are no context menus: the Tauri
//! application suppresses its webview's, and the GPUI one draws none.
//!
//! The shell itself binds nothing: the Tauri shell has no key of its own besides
//! Escape, which belongs to the layer stack. The gallery binds the keys that scroll
//! its grid, which a webview's scroller handles natively (Home, End, Page Up, Page
//! Down, Up, Down), and Ctrl+A (or the platform key with A), which selects every
//! result while selection mode is on and no layer lies above the gallery; a text
//! field keeps its own Ctrl+A, since its context is deeper. The shell binds Ctrl+K (or
//! the platform key with K), which focuses the search field of the gallery unless a
//! modal layer is open; the field does not use the key, so it works with the focus
//! in a field too.
//!
//! The lightbox ([`KeyContext::Lightbox`]) is drawn by the shell over whatever view is
//! shown, so its context is nested in the shell's and not in the gallery's: the
//! gallery's scroll keys are not on its path. It binds the viewer's keys of
//! `createImageControls.ts`: Arrow left and right for the previous and next asset,
//! `f` (also with Shift) for fullscreen, `0` to reset the zoom, `+` and `=` to zoom
//! in and `-` to zoom out. All but the arrows type a character and are bound outside
//! a text field only; the arrows need no such rule, because a focused field binds
//! them itself, deeper (they move its caret, as in the Tauri interface).
//!
//! The lightbox's video (epic E21) nests two contexts in the lightbox's, so its
//! arrows win over the lightbox's: [`KeyContext::VideoPlayer`], the focused picture
//! of the player, and [`KeyContext::VideoControl`], the buttons of its bar. In both,
//! Arrow left and right without a modifier seek by five seconds
//! (`LightboxVideoPlayer.tsx` and the native buttons of `surface.rs`), except on the
//! speed button, where they do nothing but stop before the lightbox's previous and
//! next (the GTK menu button keeps its arrows); the sliders and the speed menu keep
//! their own keys. Space and Enter, which toggle the pause on
//! the focused picture and ignore a held key, are not bindings: a binding does not
//! know whether its key repeats, so the picture reads them from its key events.

/// A key context of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyContext {
    /// The content of the main window, below the layer stack's root.
    Shell,
    /// The gallery view: header and grid.
    Gallery,
    /// The settings page.
    Settings,
    /// The open lightbox, over either view.
    Lightbox,
    /// The focused picture of the lightbox's video.
    VideoPlayer,
    /// A focused button of the video's controls: play, mute and fullscreen seek with
    /// the arrows, the speed button only keeps them from the lightbox.
    VideoControl,
    /// The open onboarding tutorial modal, over either view.
    Tutorial,
}

impl KeyContext {
    pub const ALL: [Self; 7] = [
        Self::Shell,
        Self::Gallery,
        Self::Settings,
        Self::Lightbox,
        Self::VideoPlayer,
        Self::VideoControl,
        Self::Tutorial,
    ];

    /// The identifier GPUI's key dispatch matches.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shell => "Shell",
            Self::Gallery => "Gallery",
            Self::Settings => "Settings",
            Self::Lightbox => "Lightbox",
            Self::VideoPlayer => "VideoPlayer",
            Self::VideoControl => "VideoControl",
            Self::Tutorial => "Tutorial",
        }
    }

    /// The context this one is nested in; `None` for the outermost of the
    /// application (which sits inside the layer stack's root).
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Shell => None,
            Self::Gallery | Self::Settings | Self::Lightbox | Self::Tutorial => Some(Self::Shell),
            Self::VideoPlayer | Self::VideoControl => Some(Self::Lightbox),
        }
    }
}

/// What a shortcut asks for. Every command is handled in the context it is bound in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutCommand {
    /// Scrolls the gallery grid to its start or end.
    GalleryScrollStart,
    GalleryScrollEnd,
    /// Scrolls the gallery grid by most of a viewport.
    GalleryPageUp,
    GalleryPageDown,
    /// Scrolls the gallery grid by a short step.
    GalleryLineUp,
    GalleryLineDown,
    /// Selects every result of the query, in selection mode only.
    GallerySelectAll,
    /// Focuses the gallery's search field (`SearchTagatorWrapper`'s Ctrl/Meta+K).
    FocusSearch,
    /// Selects the previous or the next asset of the result in the lightbox.
    LightboxPrevious,
    LightboxNext,
    /// Toggles the lightbox's fullscreen.
    LightboxToggleFullscreen,
    /// Resets the zoom of the lightbox's picture, or changes it by one step.
    LightboxResetZoom,
    LightboxZoomIn,
    LightboxZoomOut,
    /// Seeks the lightbox's video five seconds back or forward.
    VideoSeekBackward,
    VideoSeekForward,
    /// Steps backward or forward one slide in the onboarding tutorial modal.
    TutorialPrevious,
    TutorialNext,
}

/// One key binding of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    /// GPUI keystroke notation (`ctrl-k`, `shift-f`).
    pub keystroke: &'static str,
    pub command: ShortcutCommand,
    pub context: KeyContext,
}

/// Every application shortcut.
pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        keystroke: "home",
        command: ShortcutCommand::GalleryScrollStart,
        context: KeyContext::Gallery,
    },
    Shortcut {
        keystroke: "end",
        command: ShortcutCommand::GalleryScrollEnd,
        context: KeyContext::Gallery,
    },
    Shortcut {
        keystroke: "pageup",
        command: ShortcutCommand::GalleryPageUp,
        context: KeyContext::Gallery,
    },
    Shortcut {
        keystroke: "pagedown",
        command: ShortcutCommand::GalleryPageDown,
        context: KeyContext::Gallery,
    },
    Shortcut {
        keystroke: "up",
        command: ShortcutCommand::GalleryLineUp,
        context: KeyContext::Gallery,
    },
    Shortcut {
        keystroke: "down",
        command: ShortcutCommand::GalleryLineDown,
        context: KeyContext::Gallery,
    },
    Shortcut {
        keystroke: "ctrl-a",
        command: ShortcutCommand::GallerySelectAll,
        context: KeyContext::Gallery,
    },
    // `event.ctrlKey || event.metaKey` of the Solid gallery.
    Shortcut {
        keystroke: "cmd-a",
        command: ShortcutCommand::GallerySelectAll,
        context: KeyContext::Gallery,
    },
    // Ctrl or Meta with K and no other modifier; a binding with Shift or Alt does not
    // match, as `focusSearch` ignores those.
    Shortcut {
        keystroke: "ctrl-k",
        command: ShortcutCommand::FocusSearch,
        context: KeyContext::Shell,
    },
    Shortcut {
        keystroke: "cmd-k",
        command: ShortcutCommand::FocusSearch,
        context: KeyContext::Shell,
    },
    Shortcut {
        keystroke: "left",
        command: ShortcutCommand::LightboxPrevious,
        context: KeyContext::Lightbox,
    },
    Shortcut {
        keystroke: "right",
        command: ShortcutCommand::LightboxNext,
        context: KeyContext::Lightbox,
    },
    // `f` and `F` of the Solid key table.
    Shortcut {
        keystroke: "f",
        command: ShortcutCommand::LightboxToggleFullscreen,
        context: KeyContext::Lightbox,
    },
    Shortcut {
        keystroke: "shift-f",
        command: ShortcutCommand::LightboxToggleFullscreen,
        context: KeyContext::Lightbox,
    },
    Shortcut {
        keystroke: "0",
        command: ShortcutCommand::LightboxResetZoom,
        context: KeyContext::Lightbox,
    },
    // A key that types `+` with Shift held (Shift and `=` on a US layout) matches
    // the binding of `+` by the character it types.
    Shortcut {
        keystroke: "+",
        command: ShortcutCommand::LightboxZoomIn,
        context: KeyContext::Lightbox,
    },
    Shortcut {
        keystroke: "=",
        command: ShortcutCommand::LightboxZoomIn,
        context: KeyContext::Lightbox,
    },
    Shortcut {
        keystroke: "-",
        command: ShortcutCommand::LightboxZoomOut,
        context: KeyContext::Lightbox,
    },
    Shortcut {
        keystroke: "left",
        command: ShortcutCommand::VideoSeekBackward,
        context: KeyContext::VideoPlayer,
    },
    Shortcut {
        keystroke: "right",
        command: ShortcutCommand::VideoSeekForward,
        context: KeyContext::VideoPlayer,
    },
    Shortcut {
        keystroke: "left",
        command: ShortcutCommand::VideoSeekBackward,
        context: KeyContext::VideoControl,
    },
    Shortcut {
        keystroke: "right",
        command: ShortcutCommand::VideoSeekForward,
        context: KeyContext::VideoControl,
    },
    Shortcut {
        keystroke: "left",
        command: ShortcutCommand::TutorialPrevious,
        context: KeyContext::Tutorial,
    },
    Shortcut {
        keystroke: "right",
        command: ShortcutCommand::TutorialNext,
        context: KeyContext::Tutorial,
    },
];

/// Whether `keystroke` types a character in a text field: one printable key, or
/// Space, with no modifier other than Shift.
pub fn types_a_character(keystroke: &str) -> bool {
    let mut parts: Vec<&str> = keystroke.split('-').collect();
    // A trailing "-" is the minus key itself: "ctrl--" splits into ["ctrl", "", ""].
    if keystroke.ends_with("--") || keystroke == "-" {
        parts.truncate(parts.len().saturating_sub(2));
        parts.push("-");
    }
    let Some((key, modifiers)) = parts.split_last() else {
        return false;
    };
    let only_shift = modifiers.iter().all(|modifier| *modifier == "shift");
    let printable = *key == "space" || key.chars().count() == 1;
    only_shift && printable
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{types_a_character, KeyContext, SHORTCUTS};

    #[test]
    fn contexts_nest_inside_the_shell_and_have_distinct_names() {
        let names: HashSet<_> = KeyContext::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), KeyContext::ALL.len());
        assert!(!names.contains("UiLayers") && !names.contains("TextInput"));
        for context in KeyContext::ALL {
            let mut depth = 0;
            let mut current = context;
            while let Some(parent) = current.parent() {
                current = parent;
                depth += 1;
                assert!(depth < 8, "the nesting has no cycle");
            }
            assert_eq!(current, KeyContext::Shell);
        }
    }

    #[test]
    fn every_shortcut_is_unique_in_its_context() {
        let mut seen = HashSet::new();
        for shortcut in SHORTCUTS {
            assert!(
                seen.insert((shortcut.keystroke, shortcut.context)),
                "{} is bound twice in {:?}",
                shortcut.keystroke,
                shortcut.context
            );
        }
    }

    #[test]
    fn typing_keys_are_recognised() {
        for key in ["f", "shift-f", "space", "shift-space", "1", "-", "shift--"] {
            assert!(types_a_character(key), "{key}");
        }
        for key in [
            "ctrl-k", "ctrl-a", "escape", "enter", "left", "alt-f", "ctrl--", "f5", "tab",
        ] {
            assert!(!types_a_character(key), "{key}");
        }
    }
}
