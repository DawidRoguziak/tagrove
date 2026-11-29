//! What a field tells assistive technology about its text.
//!
//! AccessKit, which GPUI hands the accessibility tree to, describes the text of an
//! input as *text runs*: child nodes that hold a piece of the text, the UTF-8 length
//! of each of its characters and the characters its words start at. The caret and the
//! selection are positions in those runs. A character is "the smallest unit of text
//! that can be selected", which for this field is an extended grapheme cluster, and a
//! word starts where Ctrl+Left stops, so a screen reader reads the text in the steps
//! the keys move in.
//!
//! This module computes the runs and converts between byte offsets of the buffer and
//! positions in them; the element copies the result into the tree
//! (`media_tagger_gpui::ui::text_input`).

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::boundary::{floor_char_boundary, word_starts};

/// AccessKit counts the characters of a run and the bytes of a character in a `u8`.
const LIMIT: usize = u8::MAX as usize;

/// The most characters one run holds; a longer text is split into several runs.
pub const MAX_RUN_CHARACTERS: usize = LIMIT;

/// One text run of a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibleRun {
    /// The bytes of the field's text the run holds.
    pub range: Range<usize>,
    /// The UTF-8 length of each character of the run; their sum is the length of
    /// `range`.
    pub character_lengths: Vec<u8>,
    /// The indices, in `character_lengths`, of the characters a word starts at.
    pub word_starts: Vec<u8>,
}

/// A caret position as AccessKit names it: a character of a run, or the number of the
/// run's characters for the position behind its last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunPosition {
    pub run: usize,
    pub character: usize,
}

/// The UTF-8 lengths of the characters of `text`: one per grapheme cluster. A cluster
/// of more than 255 bytes (a base with a pile of combining marks) does not fit the
/// count and is given as several characters, each ending on a character boundary.
fn character_lengths(text: &str) -> Vec<u8> {
    let mut lengths = Vec::new();
    for cluster in text.graphemes(true) {
        let mut piece = 0;
        for c in cluster.chars() {
            if piece + c.len_utf8() > LIMIT {
                lengths.push(piece as u8);
                piece = 0;
            }
            piece += c.len_utf8();
        }
        lengths.push(piece as u8);
    }
    lengths
}

/// The text runs of a field's text, in order and covering all of it. An empty text is
/// one empty run, which the caret of an empty field stands in.
pub fn accessible_runs(text: &str) -> Vec<AccessibleRun> {
    let lengths = character_lengths(text);
    let mut words = word_starts(text).peekable();
    let mut runs = Vec::with_capacity(lengths.len() / MAX_RUN_CHARACTERS + 1);
    let mut offset = 0;
    for chunk in lengths.chunks(MAX_RUN_CHARACTERS) {
        let start = offset;
        let mut starts = Vec::new();
        for (index, length) in chunk.iter().enumerate() {
            // A word boundary is a cluster boundary; one that fell inside a character
            // (a split cluster) is passed over.
            while words.next_if(|word| *word < offset).is_some() {}
            if words.next_if_eq(&offset).is_some() {
                starts.push(index as u8);
            }
            offset += usize::from(*length);
        }
        runs.push(AccessibleRun {
            range: start..offset,
            character_lengths: chunk.to_vec(),
            word_starts: starts,
        });
    }
    if runs.is_empty() {
        runs.push(AccessibleRun {
            range: 0..0,
            character_lengths: Vec::new(),
            word_starts: Vec::new(),
        });
    }
    runs
}

/// The position of the byte `offset` in `runs`. An offset inside a character counts
/// as the start of that character; one between two runs is the start of the later
/// run, and only the end of the text is the position behind a run's last character.
pub fn run_position(runs: &[AccessibleRun], offset: usize) -> RunPosition {
    let Some(last) = runs.len().checked_sub(1) else {
        return RunPosition {
            run: 0,
            character: 0,
        };
    };
    let run = runs
        .iter()
        .position(|run| offset < run.range.end)
        .unwrap_or(last);
    let mut start = runs[run].range.start;
    let mut character = 0;
    for length in &runs[run].character_lengths {
        if start + usize::from(*length) > offset {
            break;
        }
        start += usize::from(*length);
        character += 1;
    }
    RunPosition { run, character }
}

/// The byte offset of `position` in the text `runs` were made of. A run or a
/// character that does not exist gives the end of the text or of the run: assistive
/// technology can answer with a position of an older tree.
pub fn run_offset(runs: &[AccessibleRun], position: RunPosition) -> usize {
    let Some(run) = runs.get(position.run) else {
        return runs.last().map_or(0, |run| run.range.end);
    };
    run.range.start
        + run
            .character_lengths
            .iter()
            .take(position.character)
            .map(|length| usize::from(*length))
            .sum::<usize>()
}

/// What a field exposes besides its role and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldAccessibility {
    /// The text of the field (`value`).
    pub value: String,
    /// The placeholder, when the field has one.
    pub placeholder: Option<String>,
    /// The field takes no input.
    pub disabled: bool,
    /// The field's text can be read, selected and copied, but not changed
    /// (`readonly`).
    pub read_only: bool,
    pub runs: Vec<AccessibleRun>,
    /// Where the selection started.
    pub anchor: RunPosition,
    /// The caret: the moving end of the selection.
    pub focus: RunPosition,
}

impl FieldAccessibility {
    /// The description of a field holding `text` with a selection from the byte
    /// `anchor` to the byte `head`.
    pub fn new(text: &str, anchor: usize, head: usize, placeholder: &str, disabled: bool) -> Self {
        let runs = accessible_runs(text);
        let anchor = run_position(&runs, floor_char_boundary(text, anchor));
        let focus = run_position(&runs, floor_char_boundary(text, head));
        Self {
            value: text.to_owned(),
            placeholder: (!placeholder.is_empty()).then(|| placeholder.to_owned()),
            disabled,
            read_only: false,
            runs,
            anchor,
            focus,
        }
    }

    /// The same field, read-only or not.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// The byte offsets of a selection from `anchor` to `focus`, in that order: what
    /// assistive technology asks the field to select.
    pub fn selection_offsets(&self, anchor: RunPosition, focus: RunPosition) -> (usize, usize) {
        (
            run_offset(&self.runs, anchor),
            run_offset(&self.runs, focus),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(run: usize, character: usize) -> RunPosition {
        RunPosition { run, character }
    }

    /// The pieces of `text` the characters of `runs` stand for.
    fn characters<'a>(text: &'a str, runs: &[AccessibleRun]) -> Vec<&'a str> {
        let mut characters = Vec::new();
        for run in runs {
            let mut start = run.range.start;
            for length in &run.character_lengths {
                characters.push(&text[start..start + usize::from(*length)]);
                start += usize::from(*length);
            }
            assert_eq!(start, run.range.end, "the lengths cover the run");
        }
        characters
    }

    #[test]
    fn an_empty_field_is_one_empty_run_with_the_caret_in_it() {
        let runs = accessible_runs("");

        assert_eq!(
            runs,
            vec![AccessibleRun {
                range: 0..0,
                character_lengths: vec![],
                word_starts: vec![],
            }]
        );
        assert_eq!(run_position(&runs, 0), position(0, 0));
        assert_eq!(run_offset(&runs, position(0, 0)), 0);
    }

    #[test]
    fn a_character_is_a_grapheme_cluster_as_the_caret_steps() {
        let family = "👨\u{200d}👩\u{200d}👧";
        let text = format!("a{family}🇵🇱e\u{301}한");

        let runs = accessible_runs(&text);

        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].range, 0..text.len());
        assert_eq!(runs[0].character_lengths, vec![1, 18, 8, 3, 3]);
        assert_eq!(
            characters(&text, &runs),
            vec!["a", family, "🇵🇱", "e\u{301}", "한"]
        );
    }

    #[test]
    fn words_start_where_ctrl_left_stops() {
        let text = "foo, bar_baz  -qux";
        //          012345678901234567

        let runs = accessible_runs(text);

        // "foo", "bar_baz" and "qux"; spaces and punctuation belong to the word before.
        assert_eq!(runs[0].word_starts, vec![0, 5, 15]);
        assert_eq!(accessible_runs("  lead").remove(0).word_starts, vec![2]);
        assert_eq!(
            accessible_runs("...").remove(0).word_starts,
            Vec::<u8>::new()
        );
    }

    #[test]
    fn word_starts_count_characters_and_not_bytes() {
        // "é" as two code points, a flag, then a word.
        let text = "e\u{301} 🇵🇱 tag";

        let runs = accessible_runs(text);

        assert_eq!(
            characters(text, &runs),
            vec!["e\u{301}", " ", "🇵🇱", " ", "t", "a", "g"]
        );
        assert_eq!(runs[0].word_starts, vec![0, 2, 4]);
    }

    #[test]
    fn a_long_text_is_split_into_runs_of_at_most_255_characters() {
        let text = "ab ".repeat(200);
        //          600 characters: 255 + 255 + 90

        let runs = accessible_runs(&text);

        assert_eq!(
            runs.iter().map(|run| run.range.clone()).collect::<Vec<_>>(),
            vec![0..255, 255..510, 510..600]
        );
        for run in &runs {
            assert!(run.character_lengths.len() <= MAX_RUN_CHARACTERS);
            assert!(run.character_lengths.iter().all(|length| *length == 1));
        }
        // Words start at every third character, counted from the start of each run.
        assert_eq!(runs[0].word_starts[..3], [0, 3, 6]);
        assert_eq!(runs[1].word_starts[..3], [0, 3, 6]);
        assert_eq!(runs[2].word_starts.len(), 30);
        assert_eq!(
            runs.iter().map(|run| run.word_starts.len()).sum::<usize>(),
            200
        );
    }

    #[test]
    fn runs_of_multibyte_text_split_between_characters() {
        let text = "漢".repeat(300);

        let runs = accessible_runs(&text);

        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].range, 0..255 * 3);
        assert_eq!(runs[1].range, 255 * 3..900);
        assert!(text.is_char_boundary(runs[0].range.end));
    }

    #[test]
    fn a_cluster_longer_than_255_bytes_becomes_several_characters() {
        // "a" with 200 combining acute accents: 401 bytes in one cluster.
        let text = format!("a{}z", "\u{301}".repeat(200));

        let runs = accessible_runs(&text);

        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].character_lengths, vec![255, 146, 1]);
        for piece in characters(&text, &runs) {
            assert!(!piece.is_empty());
        }
        // The word boundary before "z"? There is none: the marks and "z" belong to
        // one word, which starts at the first character.
        assert_eq!(runs[0].word_starts, vec![0]);
    }

    #[test]
    fn positions_and_offsets_convert_both_ways_on_every_cluster_boundary() {
        for text in [
            "",
            "tag",
            "a👨\u{200d}👩\u{200d}👧b",
            "🇵🇱🇩🇪x",
            "e\u{301}e\u{301}\u{323}z",
            &"ab ".repeat(200),
            &"漢字".repeat(200),
        ] {
            let runs = accessible_runs(text);
            let mut boundaries: Vec<usize> =
                text.grapheme_indices(true).map(|(at, _)| at).collect();
            boundaries.push(text.len());
            for offset in boundaries {
                let position = run_position(&runs, offset);
                assert_eq!(run_offset(&runs, position), offset, "{text:?} at {offset}");
                let run = &runs[position.run];
                // Only the end of the text is the position behind a run's characters.
                if position.character == run.character_lengths.len() {
                    assert_eq!(offset, text.len(), "{text:?} at {offset}");
                }
            }
        }
    }

    #[test]
    fn a_position_between_two_runs_is_the_start_of_the_later_run() {
        let text = "a".repeat(300);
        let runs = accessible_runs(&text);

        assert_eq!(run_position(&runs, 254), position(0, 254));
        assert_eq!(run_position(&runs, 255), position(1, 0));
        assert_eq!(run_position(&runs, 300), position(1, 45));
        // Assistive technology may name the same place from the earlier run.
        assert_eq!(run_offset(&runs, position(0, 255)), 255);
    }

    #[test]
    fn an_offset_inside_a_character_is_the_start_of_that_character() {
        let text = "a👍🏽b";
        let runs = accessible_runs(text);

        assert_eq!(run_position(&runs, 5), position(0, 1));
        assert_eq!(run_position(&runs, 9), position(0, 2));
        assert_eq!(run_position(&runs, 99), position(0, 3));
    }

    #[test]
    fn positions_that_do_not_exist_are_clamped() {
        let text = "a".repeat(300);
        let runs = accessible_runs(&text);

        assert_eq!(run_offset(&runs, position(7, 0)), 300);
        assert_eq!(run_offset(&runs, position(1, 999)), 300);
        assert_eq!(run_offset(&runs, position(0, 999)), 255);
        assert_eq!(run_offset(&[], position(0, 0)), 0);
        assert_eq!(run_position(&[], 5), position(0, 0));
    }

    #[test]
    fn a_field_exposes_value_placeholder_state_and_selection() {
        let field = FieldAccessibility::new("cat dog", 4, 7, "Tags", false);
        assert!(!field.read_only);
        assert!(field.clone().read_only(true).read_only);

        assert_eq!(field.value, "cat dog");
        assert_eq!(field.placeholder.as_deref(), Some("Tags"));
        assert!(!field.disabled);
        assert_eq!(field.anchor, position(0, 4));
        assert_eq!(field.focus, position(0, 7));
        assert_eq!(field.selection_offsets(field.anchor, field.focus), (4, 7));
        assert_eq!(field.runs[0].word_starts, vec![0, 4]);
    }

    #[test]
    fn a_reversed_selection_keeps_its_direction() {
        let field = FieldAccessibility::new("cat dog", 7, 0, "", true);

        assert_eq!(field.placeholder, None);
        assert!(field.disabled);
        assert_eq!(field.anchor, position(0, 7));
        assert_eq!(field.focus, position(0, 0));
        assert_eq!(field.selection_offsets(field.anchor, field.focus), (7, 0));
    }

    #[test]
    fn an_empty_field_exposes_an_empty_value_and_a_caret() {
        let field = FieldAccessibility::new("", 0, 0, "Filter tags", false);

        assert_eq!(field.value, "");
        assert_eq!(field.placeholder.as_deref(), Some("Filter tags"));
        assert_eq!(field.runs.len(), 1);
        assert_eq!(
            (field.anchor, field.focus),
            (position(0, 0), position(0, 0))
        );
    }
}
