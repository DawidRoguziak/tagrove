//! The chips of the search field (plan new-design-v2, D14 and D15; ADR 0072).
//!
//! A chip is a completed token of the draft: a token followed by whitespace. Chips are
//! a view of the draft's text, not state of their own, so the grammar, the
//! suggestions, Ctrl+K and the validation see the same text as before. The field
//! draws the chips and holds the rest of the draft, [`DraftChips::remainder`], in its
//! text input.
//!
//! - Tokens are split on JavaScript's whitespace ([`super::text`]) and read with
//!   [`read_tag_token`], so quotes, escapes and the `-` sign mean what they mean to the
//!   parser. A quoted token that is not a finished literal (`"a`, `"a\q"`, `"tags"x`)
//!   ends the chips: it and everything after it stay text, so the quote can still be
//!   closed.
//! - Operators (`tags`, `tags:N`, an unquoted `gN:…` token) are chips of their own
//!   kind; the rule that an operator stands alone is the parser's, unchanged.
//! - A draft the anchored `gN:` rule consumes ([`read_group_name_filter_value`]) is one
//!   group name with spaces in it: it is one operator chip once it ends in whitespace,
//!   and text before that.
//! - The remainder starts after the whitespace that follows the last chip; with no
//!   chips it is the whole draft. Removing or pulling back a chip keeps every other
//!   byte of the draft as it was.

use std::ops::Range;

use super::{
    grammar::{is_tags_operator, read_group_name_filter_value},
    text::{is_js_whitespace, starts_with_ignore_ascii_case},
    tokens::read_tag_token,
};

/// What a chip stands for, which decides its look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChipKind {
    /// An included tag (also a quoted literal such as `"tags"`).
    Tag,
    /// An excluded tag: `-dog`, `-"-x"`.
    NegatedTag,
    /// `tags`, `tags:N` or `gN:…`.
    Operator,
}

/// One completed token of the draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    /// The token's bytes in the draft, without the whitespace around it.
    pub range: Range<usize>,
    /// The token as written (`-dog`, `"tags"`); for a group filter its whole text.
    pub label: String,
    pub kind: ChipKind,
}

/// The draft as the field shows it: its chips, then the text of the input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftChips {
    pub chips: Vec<Chip>,
    /// Where the input's text starts in the draft (a character boundary).
    pub remainder_start: usize,
}

impl DraftChips {
    /// The text of the input: the draft from [`Self::remainder_start`] on.
    pub fn remainder<'a>(&self, draft: &'a str) -> &'a str {
        &draft[self.remainder_start.min(draft.len())..]
    }
}

/// The byte ranges of the whitespace-separated tokens of `text`.
fn token_ranges(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = None;
    text.char_indices()
        .map(Some)
        .chain(std::iter::once(None))
        .filter_map(move |entry| match entry {
            Some((at, c)) if is_js_whitespace(c) => start.take().map(|start| start..at),
            Some((at, _)) => {
                start.get_or_insert(at);
                None
            }
            None => start.take().map(|start| start..text.len()),
        })
}

/// The end of the whitespace that starts at `at`.
fn skip_whitespace(text: &str, at: usize) -> usize {
    text[at..]
        .char_indices()
        .find(|(_, c)| !is_js_whitespace(*c))
        .map_or(text.len(), |(offset, _)| at + offset)
}

fn kind_of(raw: &str) -> ChipKind {
    let token = read_tag_token(raw);
    // The parser's own tests: an unquoted `tags`/`tags:…` token, an unquoted
    // `gN:` token anywhere.
    if !token.quoted && (is_tags_operator(raw) || starts_with_ignore_ascii_case(raw, "gn:")) {
        ChipKind::Operator
    } else if token.negative {
        ChipKind::NegatedTag
    } else {
        ChipKind::Tag
    }
}

/// Splits `draft` into its chips and the remainder.
pub fn split_draft(draft: &str) -> DraftChips {
    if read_group_name_filter_value(draft).is_some() {
        let start = draft.len() - draft.trim_start_matches(is_js_whitespace).len();
        let end = draft.trim_end_matches(is_js_whitespace).len();
        if end == draft.len() {
            return DraftChips::default();
        }
        return DraftChips {
            chips: vec![Chip {
                range: start..end,
                label: draft[start..end].to_owned(),
                kind: ChipKind::Operator,
            }],
            remainder_start: draft.len(),
        };
    }
    let mut split = DraftChips::default();
    for range in token_ranges(draft) {
        if range.end == draft.len() {
            break;
        }
        let raw = &draft[range.clone()];
        let token = read_tag_token(raw);
        if token.quoted && !token.complete {
            break;
        }
        split.remainder_start = skip_whitespace(draft, range.end);
        split.chips.push(Chip {
            label: raw.to_owned(),
            kind: kind_of(raw),
            range,
        });
    }
    split
}

/// The draft without the chip at `index` and the whitespace after it (`None` for no
/// such chip). Every other byte stays.
pub fn remove_chip(draft: &str, index: usize) -> Option<String> {
    let split = split_draft(draft);
    let chip = split.chips.get(index)?;
    let end = split
        .chips
        .get(index + 1)
        .map_or(split.remainder_start, |next| next.range.start);
    let mut next = String::with_capacity(draft.len());
    next.push_str(&draft[..chip.range.start]);
    next.push_str(&draft[end..]);
    Some(next)
}

/// The draft with its last chip made text again: the whitespace after it goes, so the
/// token is the input's text. `None` while the input has text of its own or there is
/// no chip.
pub fn unchip_last(draft: &str) -> Option<String> {
    let split = split_draft(draft);
    if split.remainder_start != draft.len() {
        return None;
    }
    let last = split.chips.last()?;
    Some(draft[..last.range.end].to_owned())
}

#[cfg(test)]
mod tests;
