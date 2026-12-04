use super::{remove_chip, split_draft, unchip_last, Chip, ChipKind, DraftChips};

fn chip(range: std::ops::Range<usize>, label: &str, kind: ChipKind) -> Chip {
    Chip {
        range,
        label: label.to_owned(),
        kind,
    }
}

fn labels(draft: &str) -> Vec<(String, ChipKind)> {
    split_draft(draft)
        .chips
        .into_iter()
        .map(|chip| (chip.label, chip.kind))
        .collect()
}

fn remainder(draft: &str) -> &str {
    split_draft(draft).remainder(draft)
}

use ChipKind::{NegatedTag, Operator, Tag};

#[test]
fn a_token_followed_by_whitespace_is_a_chip() {
    assert_eq!(
        split_draft("cat -dog "),
        DraftChips {
            chips: vec![chip(0..3, "cat", Tag), chip(4..8, "-dog", NegatedTag)],
            remainder_start: 9,
        }
    );
    assert_eq!(remainder("cat -dog "), "");
    // The last token is still being typed.
    assert_eq!(
        split_draft("cat do"),
        DraftChips {
            chips: vec![chip(0..3, "cat", Tag)],
            remainder_start: 4,
        }
    );
    assert_eq!(remainder("cat do"), "do");
    assert_eq!(split_draft(""), DraftChips::default());
    assert_eq!(split_draft("cat"), DraftChips::default());
    // A lone `-` is an included tag to the parser.
    assert_eq!(labels("- "), [("-".to_owned(), Tag)]);
}

#[test]
fn quoted_literals_are_chips_as_written() {
    let draft = r#""tags" -"-x" "a\"b" -"tags:3" "#;
    assert_eq!(
        labels(draft),
        [
            (r#""tags""#.to_owned(), Tag),
            (r#"-"-x""#.to_owned(), NegatedTag),
            (r#""a\"b""#.to_owned(), Tag),
            (r#"-"tags:3""#.to_owned(), NegatedTag),
        ]
    );
    assert_eq!(remainder(draft), "");
}

#[test]
fn an_unfinished_literal_and_everything_after_it_stay_text() {
    // The quote is still open: its space is part of what is being typed.
    let draft = r#"cat "a b c "#;
    assert_eq!(labels(draft), [("cat".to_owned(), Tag)]);
    assert_eq!(remainder(draft), r#""a b c "#);
    // A literal with an unsupported escape or text after its quote is no finished
    // literal either.
    assert_eq!(labels(r#""a\q" dog "#), []);
    assert_eq!(remainder(r#""a\q" dog "#), r#""a\q" dog "#);
    assert_eq!(labels(r#"cat "tags"x dog "#), [("cat".to_owned(), Tag)]);
    assert_eq!(remainder(r#"cat "tags"x dog "#), r#""tags"x dog "#);
    // Closing the quote makes it one.
    assert_eq!(labels(r#""a" "#), [(r#""a""#.to_owned(), Tag)]);
}

#[test]
fn operators_are_chips_of_their_own_kind() {
    assert_eq!(labels("tags "), [("tags".to_owned(), Operator)]);
    assert_eq!(labels("TAGS:3 "), [("TAGS:3".to_owned(), Operator)]);
    // An invalid count is still the operator; the submit refuses it.
    assert_eq!(labels("tags:x "), [("tags:x".to_owned(), Operator)]);
    // Not operators to the parser.
    assert_eq!(labels("-tags "), [("-tags".to_owned(), NegatedTag)]);
    assert_eq!(labels("tagsfoo "), [("tagsfoo".to_owned(), Tag)]);
    assert_eq!(labels("gnn:x "), [("gnn:x".to_owned(), Tag)]);
    assert_eq!(labels(r#""gn:trip" "#), [(r#""gn:trip""#.to_owned(), Tag)]);
    // A `gN:` token after another token is an operator that must stand alone.
    assert_eq!(
        labels("cat gn:x "),
        [("cat".to_owned(), Tag), ("gn:x".to_owned(), Operator)]
    );
    assert_eq!(
        labels("tags cat "),
        [("tags".to_owned(), Operator), ("cat".to_owned(), Tag)]
    );
}

#[test]
fn a_group_name_is_one_chip_once_it_ends_in_whitespace() {
    // The anchored rule takes everything after the colon, spaces too.
    assert_eq!(split_draft("gN:Trip 2026"), DraftChips::default());
    assert_eq!(remainder("gN:Trip 2026"), "gN:Trip 2026");
    assert_eq!(
        split_draft("gN:Trip 2026 "),
        DraftChips {
            chips: vec![chip(0..12, "gN:Trip 2026", Operator)],
            remainder_start: 13,
        }
    );
    assert_eq!(
        split_draft("  gn:x  "),
        DraftChips {
            chips: vec![chip(2..6, "gn:x", Operator)],
            remainder_start: 8,
        }
    );
    // A blank value is a chip too; the submit refuses it.
    assert_eq!(labels("gN: "), [("gN:".to_owned(), Operator)]);
}

#[test]
fn ranges_are_byte_ranges_and_whitespace_is_javascript_whitespace() {
    assert_eq!(
        split_draft("żółw 猫 x"),
        DraftChips {
            chips: vec![chip(0..7, "żółw", Tag), chip(8..11, "猫", Tag)],
            remainder_start: 12,
        }
    );
    // U+3000 and U+FEFF separate tokens; U+0085 does not.
    assert_eq!(
        labels("cat\u{3000}dog\u{FEFF}"),
        [("cat".to_owned(), Tag), ("dog".to_owned(), Tag)]
    );
    assert_eq!(labels("a\u{85}b "), [("a\u{85}b".to_owned(), Tag)]);
}

#[test]
fn leading_and_double_spaces_stay_in_the_draft() {
    assert_eq!(
        split_draft("  cat   dog  x"),
        DraftChips {
            chips: vec![chip(2..5, "cat", Tag), chip(8..11, "dog", Tag)],
            remainder_start: 13,
        }
    );
    // Without a chip the input holds everything, its leading spaces too.
    assert_eq!(split_draft("   "), DraftChips::default());
    assert_eq!(remainder("  ca"), "  ca");
}

#[test]
fn the_chips_and_the_remainder_cover_the_draft() {
    for draft in [
        "",
        " ",
        "cat",
        "cat ",
        "  cat   -dog  x",
        r#"-"a b" c "#,
        r#""a\"b" "c\\" d"#,
        "tags:3  ",
        "gN:Trip  2026  ",
        "żółw\u{3000}\u{3000}猫",
        "a\u{85}b c",
    ] {
        let split = split_draft(draft);
        let mut end = 0;
        for chip in &split.chips {
            assert!(chip.range.start >= end, "{draft:?}");
            assert!(
                draft[end..chip.range.start]
                    .chars()
                    .all(super::is_js_whitespace),
                "{draft:?}"
            );
            assert_eq!(&draft[chip.range.clone()], chip.label, "{draft:?}");
            end = chip.range.end;
        }
        if !split.chips.is_empty() {
            assert!(
                draft[end..split.remainder_start]
                    .chars()
                    .all(super::is_js_whitespace),
                "{draft:?}"
            );
            assert!(
                !split.remainder(draft).starts_with(super::is_js_whitespace),
                "{draft:?}"
            );
        }
        // The chips are a view: the same text parses the same.
        assert_eq!(
            crate::search::parse_search_filter(draft),
            crate::search::parse_search_filter(&format!(
                "{} {}",
                split
                    .chips
                    .iter()
                    .map(|chip| chip.label.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                split.remainder(draft)
            )),
            "{draft:?}"
        );
    }
}

#[test]
fn removing_a_chip_keeps_every_other_byte() {
    let draft = r#"  cat   -"x\"y"  dog x"#;
    assert_eq!(
        remove_chip(draft, 0).as_deref(),
        Some(r#"  -"x\"y"  dog x"#)
    );
    assert_eq!(remove_chip(draft, 1).as_deref(), Some("  cat   dog x"));
    // The last chip takes its whitespace along; the remainder stays.
    assert_eq!(
        remove_chip(draft, 2).as_deref(),
        Some(r#"  cat   -"x\"y"  x"#)
    );
    assert_eq!(remove_chip(draft, 3), None);
    assert_eq!(remove_chip("cat -dog ", 1).as_deref(), Some("cat "));
    assert_eq!(remove_chip("żółw 猫 ", 0).as_deref(), Some("猫 "));
    assert_eq!(remove_chip("gN:Trip 2026 ", 0).as_deref(), Some(""));
    assert_eq!(remove_chip("", 0), None);
}

#[test]
fn the_last_chip_comes_back_as_text_only_when_the_input_is_empty() {
    assert_eq!(unchip_last("cat -dog ").as_deref(), Some("cat -dog"));
    assert_eq!(remainder("cat -dog"), "-dog");
    assert_eq!(unchip_last("cat  \u{3000}").as_deref(), Some("cat"));
    assert_eq!(unchip_last(r#""tags" "#).as_deref(), Some(r#""tags""#));
    assert_eq!(
        unchip_last("gN:Trip 2026 ").as_deref(),
        Some("gN:Trip 2026")
    );
    assert_eq!(remainder("gN:Trip 2026"), "gN:Trip 2026");
    // The input has text, or there is no chip.
    assert_eq!(unchip_last("cat do"), None);
    assert_eq!(unchip_last(""), None);
    assert_eq!(unchip_last("   "), None);
    assert_eq!(unchip_last("cat"), None);
}
