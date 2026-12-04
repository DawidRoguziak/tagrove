//! The shared tag editor (`src/features/tagging/TagEditor.tsx`): the assigned tags as
//! chips and a field for a new one, with the suggestions of the search field. The bulk
//! dock keeps chips and a borderless field in one frame; the lightbox's side panel shows
//! the chips on their own above a boxed field (`TagEditorVariant::separate_field`,
//! `docs/design/mockups/media-detail.html`).
//!
//! The lightbox (epic E16) and the bulk dock (epic E14) use it. The session of its field
//! is a [`Combobox`](crate::search::Combobox) with [`TAG_EDITOR_COMBOBOX`]: no item is
//! active until an arrow key, a pick goes to the owner and the list stays open, and the
//! assigned tags are never suggested. This module holds what the editor decides without a
//! GUI: what the frame shows, when editing is disabled, the measures and colours of both
//! variants and where the suggestion list goes in the window.

use crate::{
    search::ComboboxConfig,
    text::{field_visuals, FieldChrome, FieldState},
    theme::{Rgba, ThemeName, ThemeTokens},
};

/// The two places the editor is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TagEditorVariant {
    /// The lightbox's side panel (`lightbox-tag-list`).
    Lightbox,
    /// The bulk dock (`bulk-tag-list`).
    #[default]
    Bulk,
}

impl TagEditorVariant {
    /// `data-testid` of the frame.
    pub const fn test_id(self) -> &'static str {
        match self {
            Self::Lightbox => "lightbox-tag-list",
            Self::Bulk => "bulk-tag-list",
        }
    }

    /// Whether the field stands apart from the chips: the side panel of the lightbox
    /// draws the chips as a wrapping row of their own and a boxed field under them (the
    /// mockup's "Tagging" section, without its counters); the dock keeps the field
    /// inline after the last chip in one frame.
    pub const fn separate_field(self) -> bool {
        matches!(self, Self::Lightbox)
    }
}

/// How the field of a tag editor suggests: picks go to the owner, the list stays open
/// after one, and no item is active before an arrow key.
pub const TAG_EDITOR_COMBOBOX: ComboboxConfig = ComboboxConfig {
    auto_select_first: false,
    pick_to_owner: true,
    keep_open_on_pick: true,
    chip_on_pick: false,
};

/// Where the suggestion list opens (`suggestionsPlacement`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SuggestionPlacement {
    Above,
    #[default]
    Below,
}

/// What the frame shows before the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorContent {
    /// `loadingText`: only the text, no chip.
    Loading,
    /// The chips of the assigned tags.
    Tags,
    /// `emptyText` without tags.
    Empty,
    /// Nothing but the field.
    Nothing,
}

/// The content of the frame: the loading text wins, then the tags, then the empty
/// text.
pub fn editor_content(loading: bool, tag_count: usize, has_empty_text: bool) -> EditorContent {
    if loading {
        EditorContent::Loading
    } else if tag_count > 0 {
        EditorContent::Tags
    } else if has_empty_text {
        EditorContent::Empty
    } else {
        EditorContent::Nothing
    }
}

/// `editingDisabled`: disabled, or loading.
pub fn editing_disabled(disabled: bool, loading: bool) -> bool {
    disabled || loading
}

/// Measures of the editor, in CSS pixels.
pub mod layout {
    use crate::theme::{TextStep, RADII, TYPOGRAPHY};

    /// The frame: `flex flex-wrap items-start gap-1.5 p-2`, a field's radius (12).
    pub const GAP: f32 = 6.0;
    pub const PADDING: f32 = 8.0;
    pub const RADIUS: f32 = RADII.md;
    /// Lightbox: the chips scroll after 200 px; the field under them is a boxed field
    /// as high as the panel's other fields, `gap-gutter-md` below the chips.
    pub const LIGHTBOX_MAX_HEIGHT: f32 = 200.0;
    pub const LIGHTBOX_FIELD_HEIGHT: f32 = 36.0;
    pub const LIGHTBOX_FIELD_GAP: f32 = 12.0;
    /// Bulk dock: `max-h-36`.
    pub const BULK_MAX_HEIGHT: f32 = 144.0;
    /// A chip (design v2, D19; `chip-input` of the mockups): a pill, `gap-1 pl-2.5
    /// pr-1.5 py-1`, the tag in Plus Jakarta Sans `label-md` (12/16, 600).
    pub const CHIP_GAP: f32 = 4.0;
    pub const CHIP_PADDING_LEFT: f32 = 10.0;
    pub const CHIP_PADDING_RIGHT: f32 = 6.0;
    pub const CHIP_PADDING_Y: f32 = 4.0;
    pub const CHIP_RADIUS: f32 = RADII.full;
    pub const CHIP_TEXT: TextStep = TYPOGRAPHY.label_md;
    pub const CHIP_LINE_HEIGHT: f32 = 16.0;
    /// The remove button: a 16 px circle (`w-4 h-4 rounded-full`) with a 12 px cross.
    pub const REMOVE_SIZE: f32 = 16.0;
    pub const REMOVE_ICON_SIZE: f32 = 12.0;
    /// The field's box: `flex-[1_1_9rem] max-w-full`; the input `h-8`.
    pub const INPUT_BASIS: f32 = 144.0;
    pub const INPUT_HEIGHT: f32 = 32.0;
    /// The status text of the lightbox variant: `px-1`.
    pub const LIGHTBOX_STATUS_PADDING_X: f32 = 4.0;
}

/// The frame's and the chips' colours of a variant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorVisuals {
    pub background: Rgba,
    pub border: Rgba,
    /// A chip: `surface_variant` in the light mode, `surface_container_high` in the
    /// dark one, its text `on_surface`.
    pub chip_background: Rgba,
    pub chip_text: Rgba,
    /// The status texts (loading, no tags).
    pub status_text: Rgba,
    pub max_height: f32,
    pub min_height: f32,
    pub status_padding_x: f32,
}

pub fn editor_visuals(tokens: &ThemeTokens, variant: TagEditorVariant) -> EditorVisuals {
    let roles = &tokens.roles;
    let chip_background = match tokens.name {
        ThemeName::Light => roles.surface_variant,
        ThemeName::Dark => roles.surface_container_high,
    };
    let shared = EditorVisuals {
        background: roles.surface_container_low,
        border: roles.outline_variant,
        chip_background,
        chip_text: roles.on_surface,
        status_text: roles.on_surface_variant,
        max_height: layout::BULK_MAX_HEIGHT,
        min_height: 0.0,
        status_padding_x: 0.0,
    };
    match variant {
        // The side panel: the chips lie on the panel and the boxed field draws its own
        // frame with the fill of the panel's other fields.
        TagEditorVariant::Lightbox => EditorVisuals {
            background: field_visuals(tokens, FieldChrome::Boxed, FieldState::default()).background,
            max_height: layout::LIGHTBOX_MAX_HEIGHT,
            min_height: 0.0,
            status_padding_x: layout::LIGHTBOX_STATUS_PADDING_X,
            ..shared
        },
        // On the dock's island: `surface_container_low`.
        TagEditorVariant::Bulk => shared,
    }
}

/// The suggestion list of an editor (`SearchSuggestionsList`, `viewport` strategy):
/// fixed in the window, as wide as the field, kept 12 pixels from the window's edges
/// and 8 from the field.
pub mod list {
    pub const VIEWPORT_EDGE_GAP: f32 = 12.0;
    pub const INPUT_LIST_GAP: f32 = 8.0;
    pub const MAX_HEIGHT: f32 = 288.0;
}

/// A rectangle in window coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// Where the list goes: its left edge, width and the most it may be high; its top edge
/// below the field, or its bottom edge above it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ListPlacement {
    pub left: f32,
    pub width: f32,
    pub max_height: f32,
    /// `Below`: the top edge. `Above`: the bottom edge. Window coordinates.
    pub edge: f32,
    pub placement: SuggestionPlacement,
}

/// `updatePosition` of `SearchSuggestionsList` for the field at `anchor` in a window
/// `viewport_width` by `viewport_height`.
pub fn list_placement(
    anchor: Rect,
    viewport_width: f32,
    viewport_height: f32,
    placement: SuggestionPlacement,
) -> ListPlacement {
    let width = anchor
        .width
        .min(viewport_width - list::VIEWPORT_EDGE_GAP * 2.0)
        .max(0.0);
    let left = anchor
        .left
        .max(list::VIEWPORT_EDGE_GAP)
        .min(list::VIEWPORT_EDGE_GAP.max(viewport_width - list::VIEWPORT_EDGE_GAP - width));
    let (available, edge) = match placement {
        SuggestionPlacement::Above => (
            anchor.top - list::INPUT_LIST_GAP - list::VIEWPORT_EDGE_GAP,
            anchor.top - list::INPUT_LIST_GAP,
        ),
        SuggestionPlacement::Below => (
            viewport_height - anchor.bottom() - list::INPUT_LIST_GAP - list::VIEWPORT_EDGE_GAP,
            anchor.bottom() + list::INPUT_LIST_GAP,
        ),
    };
    ListPlacement {
        left,
        width,
        max_height: available.clamp(0.0, list::MAX_HEIGHT),
        edge,
        placement,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, ThemeName};

    /// The classes of the Solid `TagEditor.tsx` this module copies, as they stood at the cutover (E22):
    /// - `flex max-h-[200px] min-h-[48px] flex-wrap items-start gap-1.5 overflow-auto rounded-[var(--radius-control)] border border-[var(--border-soft)] bg-base-200/38 p-2`
    /// - `flex min-h-0 max-h-36 flex-wrap items-start gap-1.5 overflow-y-auto overscroll-contain rounded-[var(--radius-control)] border border-[var(--border-soft)] bg-[var(--surface-muted)] p-2`
    /// - `px-2 py-1 font-mono text-xs font-medium leading-4 text-primary-text shadow-[var(--shadow-chip)]`
    /// - `inline-flex h-5 w-5 shrink-0`
    /// - `h-3 w-3`
    /// - `flex-[1_1_9rem] max-w-full`
    /// - `h-8 w-full min-w-0 border-0 bg-transparent px-1`
    /// - `keepSuggestionsOpenOnPick`
    /// - `autoSelectFirstSuggestion={false}`
    #[test]
    fn the_content_prefers_loading_then_tags_then_the_empty_text() {
        assert_eq!(editor_content(true, 3, true), EditorContent::Loading);
        assert_eq!(editor_content(false, 3, true), EditorContent::Tags);
        assert_eq!(editor_content(false, 0, true), EditorContent::Empty);
        assert_eq!(editor_content(false, 0, false), EditorContent::Nothing);
        assert!(editing_disabled(true, false) && editing_disabled(false, true));
        assert!(!editing_disabled(false, false));
    }

    #[test]
    fn the_variants_differ_in_height_and_background() {
        let tokens = Theme::from(ThemeName::Dark).tokens();
        let lightbox = editor_visuals(tokens, TagEditorVariant::Lightbox);
        let bulk = editor_visuals(tokens, TagEditorVariant::Bulk);
        assert_eq!((lightbox.max_height, lightbox.min_height), (200.0, 0.0));
        assert!(TagEditorVariant::Lightbox.separate_field());
        assert!(!TagEditorVariant::Bulk.separate_field());
        assert_eq!((bulk.max_height, bulk.min_height), (144.0, 0.0));
        // The lightbox's status text (loading, no tags) keeps `px-1` from the panel's
        // edge; the dock's sits flush on its island.
        assert_eq!(
            (lightbox.status_padding_x, bulk.status_padding_x),
            (4.0, 0.0)
        );
        assert_eq!(bulk.background, tokens.roles.surface_container_low);
        assert_eq!(TagEditorVariant::Bulk.test_id(), "bulk-tag-list");
        assert_eq!(
            TAG_EDITOR_COMBOBOX,
            ComboboxConfig {
                auto_select_first: false,
                pick_to_owner: true,
                keep_open_on_pick: true,
                chip_on_pick: false,
            }
        );
    }

    /// The chips of design v2 (D19): pills on `surface_variant` (light) or
    /// `surface_container_high` (dark) in `label-md`, the same in both variants, and
    /// the lightbox's frame has a field's fill.
    #[test]
    fn chips_are_pills_of_the_surface_variant_in_both_variants() {
        for theme in Theme::ALL {
            let tokens = theme.tokens();
            let roles = &tokens.roles;
            let lightbox = editor_visuals(tokens, TagEditorVariant::Lightbox);
            let bulk = editor_visuals(tokens, TagEditorVariant::Bulk);
            let chip = match theme.mode {
                ThemeName::Light => roles.surface_variant,
                ThemeName::Dark => roles.surface_container_high,
            };
            for visuals in [lightbox, bulk] {
                assert_eq!(visuals.chip_background, chip);
                assert_eq!(visuals.chip_text, roles.on_surface);
                assert_eq!(visuals.border, roles.outline_variant);
            }
            let fill = match theme.mode {
                ThemeName::Light => roles.surface_container_lowest,
                ThemeName::Dark => roles.surface_container,
            };
            assert_eq!(lightbox.background, fill);
        }
        assert_eq!(layout::CHIP_RADIUS, crate::theme::RADII.full);
        assert_eq!(
            (layout::CHIP_TEXT.size, layout::CHIP_LINE_HEIGHT),
            (12.0, 16.0)
        );
        assert_eq!(layout::REMOVE_SIZE, 16.0);
        assert_eq!(layout::RADIUS, 12.0);
    }

    #[test]
    fn the_list_keeps_to_the_window() {
        let anchor = Rect {
            left: 100.0,
            top: 500.0,
            width: 300.0,
            height: 32.0,
        };
        let below = list_placement(anchor, 1440.0, 900.0, SuggestionPlacement::Below);
        assert_eq!((below.left, below.width, below.edge), (100.0, 300.0, 540.0));
        assert_eq!(below.max_height, 288.0);
        let above = list_placement(anchor, 1440.0, 600.0, SuggestionPlacement::Above);
        assert_eq!(above.edge, 492.0);
        assert_eq!(above.max_height, 288.0);
        let low = list_placement(anchor, 1440.0, 600.0, SuggestionPlacement::Below);
        assert_eq!(low.max_height, 600.0 - 532.0 - 8.0 - 12.0);
        let narrow = list_placement(
            Rect {
                left: 0.0,
                ..anchor
            },
            200.0,
            900.0,
            SuggestionPlacement::Below,
        );
        assert_eq!((narrow.left, narrow.width), (12.0, 176.0));
        let cramped = list_placement(
            Rect {
                top: 10.0,
                ..anchor
            },
            1440.0,
            900.0,
            SuggestionPlacement::Above,
        );
        assert_eq!(cramped.max_height, 0.0);
    }
}
