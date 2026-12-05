//! The edit modal of one tag: what it shows and the drafts it keeps until a write is
//! sent. The commands and the writes are the page's ([`super::TagsPage`]); this is
//! the state the modal renders from.
//!
//! - The definition (`get_tag_definition`) and the links (`get_tag_links`) are read
//!   when the modal opens; both must answer before the modal is ready.
//! - Colours: a picker change becomes a *draft* at once (the live preview shows it)
//!   and is written after [`super::COLOR_WRITE_DELAY`] without another change, or at
//!   once on [`super::TagsCommand::CommitTagColors`]. The stored colours change only
//!   from the backend's answer.
//! - Meta-tags: an added or removed chip is a draft until its write answers; a
//!   refusal (a self-link, a cycle) drops the draft and shows the error.

use std::sync::Arc;

use media_tagger_core::models::{TagCategory, TagDefinitionRow, TagInfo, TagLinks};

use super::super::status::StatusMessage;
use crate::library::TagStyle;

/// How many members of a tag the modal draws; the rest is counted, not drawn.
pub const MEMBERS_SHOWN: usize = 50;

/// Which colour of a tag or a category a picker edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorSlot {
    Text,
    Background,
}

/// A pair of colours, `0xRRGGBBAA`; `None` is the theme's look.
pub type ColorPair = (Option<u32>, Option<u32>);

/// Replaces the colour of `slot` in `pair`.
pub fn with_slot(pair: ColorPair, slot: ColorSlot, value: Option<u32>) -> ColorPair {
    match slot {
        ColorSlot::Text => (value, pair.1),
        ColorSlot::Background => (pair.0, value),
    }
}

/// The edit modal of one tag.
#[derive(Debug, Clone)]
pub struct TagEditor {
    pub(super) tag_id: i64,
    pub(super) row: Option<TagDefinitionRow>,
    /// Shared: the editor is cloned on every sync of the view, and a tag can have any
    /// number of members.
    pub(super) links: Option<Arc<TagLinks>>,
    pub(super) load_error: Option<StatusMessage>,
    pub(super) notice: Option<StatusMessage>,
    pub(super) color_draft: Option<ColorPair>,
    pub(super) meta_draft: Option<Vec<String>>,
}

impl TagEditor {
    pub(super) fn loading(tag_id: i64) -> Self {
        Self {
            tag_id,
            row: None,
            links: None,
            load_error: None,
            notice: None,
            color_draft: None,
            meta_draft: None,
        }
    }

    /// The ID of the tag being edited.
    pub fn tag_id(&self) -> i64 {
        self.tag_id
    }

    /// Whether the definition or the links are still on their way.
    pub fn is_loading(&self) -> bool {
        self.load_error.is_none() && (self.row.is_none() || self.links.is_none())
    }

    /// Why the modal could not load (the tag is gone, a read failed).
    pub fn load_error(&self) -> Option<&StatusMessage> {
        self.load_error.as_ref()
    }

    /// The outcome of the last write that failed, shown in the modal until the next
    /// write is sent.
    pub fn notice(&self) -> Option<&StatusMessage> {
        self.notice.as_ref()
    }

    /// The row as the backend last answered it (the tag, its media and meta-tag
    /// counts).
    pub fn row(&self) -> Option<&TagDefinitionRow> {
        self.row.as_ref()
    }

    /// The stored tag.
    pub fn tag(&self) -> Option<&TagInfo> {
        self.row.as_ref().map(|row| &row.tag)
    }

    /// The tag's stored name.
    pub fn name(&self) -> Option<&str> {
        self.tag().map(|tag| tag.name.as_str())
    }

    /// Whether the tag is loaded, so its name can be changed: a rename (a merge) is an
    /// operation of the settings runner ([`super::TagsCommand::RenameTag`]), and the
    /// page offers it only while no other one is prepared or runs
    /// ([`super::TagsPage::tag_operation_busy`]).
    pub fn can_rename(&self) -> bool {
        self.tag().is_some() && !self.is_loading() && self.load_error.is_none()
    }

    /// Whether "Delete tag" is offered, under the same conditions as a rename.
    pub fn can_delete(&self) -> bool {
        self.can_rename()
    }

    /// How many assets carry the tag.
    pub fn media_count(&self) -> Option<i64> {
        self.row.as_ref().map(|row| row.media_count)
    }

    /// The stored colours.
    pub fn stored_colors(&self) -> ColorPair {
        self.tag()
            .map_or((None, None), |tag| (tag.text_color, tag.bg_color))
    }

    /// The colours the pickers show: the draft, else the stored ones.
    pub fn colors(&self) -> ColorPair {
        self.color_draft.unwrap_or_else(|| self.stored_colors())
    }

    /// Whether a colour change waits for its write.
    pub fn colors_pending(&self) -> bool {
        self.color_draft.is_some()
    }

    /// The tag as the preview draws it: the stored tag with the colours of the pickers.
    pub fn preview_tag(&self) -> Option<TagInfo> {
        let (text_color, bg_color) = self.colors();
        self.tag().map(|tag| TagInfo {
            text_color,
            bg_color,
            ..tag.clone()
        })
    }

    /// The style of the live preview: the pickers' colours over the category's. The
    /// view draws it on a light and on a dark surface ([`TagStyle::text_over`]).
    pub fn preview_style(&self, categories: &[TagCategory]) -> TagStyle {
        let Some(tag) = self.preview_tag() else {
            return TagStyle::default();
        };
        let category = tag
            .category_id
            .and_then(|id| categories.iter().find(|category| category.id == id));
        TagStyle::resolve(&tag, category)
    }

    /// The stored meta-tags, by name.
    pub fn stored_meta_tags(&self) -> Vec<String> {
        self.links.as_ref().map_or_else(Vec::new, |links| {
            links.meta_tags.iter().map(|tag| tag.name.clone()).collect()
        })
    }

    /// The meta-tag chips: the draft, else the stored meta-tags.
    pub fn meta_tags(&self) -> Vec<String> {
        self.meta_draft
            .clone()
            .unwrap_or_else(|| self.stored_meta_tags())
    }

    /// Whether a meta-tag change waits for its write.
    pub fn meta_tags_pending(&self) -> bool {
        self.meta_draft.is_some()
    }

    /// The stored meta-tags with their definitions.
    pub fn meta_tag_infos(&self) -> &[TagInfo] {
        self.links.as_ref().map_or(&[], |links| &links.meta_tags)
    }

    /// "Belongs here": the tags that have this tag as a meta-tag, by name; each opens
    /// its own modal ([`super::TagsCommand::OpenEditor`]).
    pub fn members(&self) -> &[TagInfo] {
        self.links.as_ref().map_or(&[], |links| &links.members)
    }

    /// The members the modal draws: the first [`MEMBERS_SHOWN`] by name. A tag can have
    /// any number of members, and each is a chip with a focus handle.
    pub fn members_shown(&self) -> &[TagInfo] {
        let members = self.members();
        &members[..members.len().min(MEMBERS_SHOWN)]
    }

    /// How many members [`Self::members_shown`] leaves out.
    pub fn members_hidden(&self) -> usize {
        self.members().len().saturating_sub(MEMBERS_SHOWN)
    }

    /// Puts `tag` wherever this modal shows it.
    pub(super) fn patch(&mut self, tag: &TagInfo) {
        if let Some(row) = &mut self.row {
            if row.tag.id == tag.id {
                row.tag = tag.clone();
            }
        }
        if let Some(links) = &mut self.links {
            let links = Arc::make_mut(links);
            for shown in links.meta_tags.iter_mut().chain(links.members.iter_mut()) {
                if shown.id == tag.id {
                    *shown = tag.clone();
                }
            }
        }
    }
}
