//! The locale contract (`contract.rs`) on synthetic trees and on the real locale files.

use std::path::Path;

use serde_json::json;

use super::contract::{
    flatten, load_language_codes, placeholder_spans, placeholders, validate_all_locales,
    validate_locale_tree, LANGUAGES_FILE,
};

fn sorted(mut errors: Vec<String>) -> Vec<String> {
    errors.sort();
    errors
}

fn directory(files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("temporary directory");
    for (name, text) in files {
        std::fs::write(directory.path().join(name), text).expect("write a locale file");
    }
    directory
}

#[test]
fn locale_validation_rejects_missing_extra_type_and_placeholder_mismatches() {
    let errors = validate_locale_tree(
        &json!({ "greeting": "Hello {{name}}", "count": 1, "nested": { "value": "ok" } }),
        &json!({ "greeting": "Bonjour {{user}}", "count": "1", "extra": "no" }),
        "fr",
    );

    assert_eq!(
        sorted(errors),
        sorted(vec![
            r#"fr: greeting placeholders ["{{user}}"], expected ["{{name}}"]"#.to_owned(),
            "fr: count has type string, expected number".to_owned(),
            "fr: missing nested.value".to_owned(),
            "fr: extra extra".to_owned(),
        ])
    );
}

#[test]
fn the_errors_come_in_the_order_of_the_rules() {
    let errors = validate_locale_tree(
        &json!({ "a": "Added", "b": "Hello {{x}}", "c": "ok" }),
        &json!({ "a": "hinzugef?gt", "b": "Hallo", "extra": "no" }),
        "de",
    );

    assert_eq!(
        errors,
        [
            r#"de: b placeholders [], expected ["{{x}}"]"#,
            "de: missing c",
            r#"de: a has a literal "?" inside a word (lost non-ASCII character)"#,
            "de: extra extra",
        ]
    );
}

#[test]
fn locale_validation_flags_lost_non_ascii_characters_but_not_real_question_marks() {
    assert_eq!(
        validate_locale_tree(
            &json!({ "a": "Added", "b": "Really?" }),
            &json!({ "a": "hinzugef?gt", "b": "Wirklich?" }),
            "de"
        ),
        [r#"de: a has a literal "?" inside a word (lost non-ASCII character)"#]
    );
    assert_eq!(
        validate_locale_tree(&json!({ "a": "Added" }), &json!({ "a": "????" }), "ja").len(),
        1
    );
    assert_eq!(
        validate_locale_tree(&json!({ "a": "Added" }), &json!({ "a": "Added" }), "en").len(),
        0
    );
    // A question mark the English text has too is not a lost character.
    assert!(validate_locale_tree(
        &json!({ "a": "Why?? Really" }),
        &json!({ "a": "Que?? si" }),
        "fr"
    )
    .is_empty());
}

#[test]
fn a_placeholder_is_a_whole_token_with_its_spaces() {
    assert_eq!(placeholders("{{ a }} {{a}}"), ["{{ a }}", "{{a}}"]);
    assert!(placeholders("{{}} {{ }} {{a b}} {{a} }").is_empty());
    assert_eq!(
        placeholders("{{asset.path}} {{n_1}}"),
        ["{{asset.path}}", "{{n_1}}"]
    );
    assert!(!validate_locale_tree(
        &json!({ "a": "{{ count }}" }),
        &json!({ "a": "{{count}}" }),
        "fr"
    )
    .is_empty());
    // Only ASCII letters, digits, "_" and "." name a placeholder; a non-breaking space is
    // white space, as the \s of the JavaScript tool read it.
    assert!(placeholders("{{é}}").is_empty());
    assert_eq!(placeholders("{{\u{a0}a\u{3000}}}"), ["{{\u{a0}a\u{3000}}}"]);
}

#[test]
fn a_third_brace_starts_the_placeholder_from_the_second() {
    let text = "{{{a}}}";
    assert_eq!(placeholder_spans(text), [(1, 6)]);
    assert_eq!(placeholders(text), ["{{a}}"]);
    assert_eq!(placeholder_spans("{{a}}{{b}}"), [(0, 5), (5, 10)]);
}

#[test]
fn leaves_are_named_by_their_path_and_type() {
    let leaves = flatten(&json!({
        "a": { "b": [ "x", 2, null, true ], "empty": {}, "none": [] },
        "top": "t"
    }));

    let listed: Vec<(&str, &str)> = leaves
        .iter()
        .map(|(path, leaf)| (path.as_str(), leaf.kind))
        .collect();
    assert_eq!(
        listed,
        [
            ("a.b[0]", "string"),
            ("a.b[1]", "number"),
            ("a.b[2]", "null"),
            ("a.b[3]", "boolean"),
            ("top", "string"),
        ]
    );
}

#[test]
fn the_language_list_must_be_unique_and_start_with_english() {
    let message = "src-gpui/crates/media_tagger_client/locales/languages.json: languages must be a non-empty list of unique codes starting with en";
    for text in [
        r#"{"languages":[]}"#,
        r#"{}"#,
        r#"{"languages":[{"code":"pl"},{"code":"en"}]}"#,
        r#"{"languages":[{"code":"en"},{"code":"pl"},{"code":"pl"}]}"#,
        r#"{"languages":[{"code":"en"},{"code":3}]}"#,
        r#"{"languages":[{"code":"en"},{"label":"x"}]}"#,
    ] {
        let dir = directory(&[(LANGUAGES_FILE, text)]);
        assert_eq!(
            load_language_codes(dir.path()),
            Err(message.to_owned()),
            "{text}"
        );
    }
    let dir = directory(&[(
        LANGUAGES_FILE,
        r#"{"languages":[{"code":"en"},{"code":"pl"}]}"#,
    )]);
    assert_eq!(
        load_language_codes(dir.path()),
        Ok(vec!["en".to_owned(), "pl".to_owned()])
    );

    let broken = directory(&[(LANGUAGES_FILE, "{")]);
    assert!(load_language_codes(broken.path()).is_err());
    let missing = directory(&[]);
    assert!(load_language_codes(missing.path()).is_err());
}

#[test]
fn the_file_set_must_be_one_file_per_language() {
    let dir = directory(&[
        (
            LANGUAGES_FILE,
            r#"{"languages":[{"code":"en"},{"code":"pl"}]}"#,
        ),
        ("en.json", r#"{"a":"x"}"#),
        ("pl.json", r#"{"a":"y"}"#),
        ("fr.json", r#"{"a":"z"}"#),
        ("notes.txt", ""),
    ]);

    let (codes, errors) = validate_all_locales(dir.path()).expect("validated");

    assert_eq!(codes, ["en", "pl"]);
    assert_eq!(
        errors,
        [r#"locale files ["en.json","fr.json","pl.json"], expected ["en.json","pl.json"]"#]
    );

    std::fs::remove_file(dir.path().join("fr.json")).expect("remove");
    let (_, errors) = validate_all_locales(dir.path()).expect("validated");
    assert!(errors.is_empty(), "{errors:?}");

    std::fs::remove_file(dir.path().join("pl.json")).expect("remove");
    assert!(
        validate_all_locales(dir.path()).is_err(),
        "a missing file is an error"
    );
}

/// The real files: every language file has the keys, types and placeholders of `en.json`.
#[test]
fn the_locale_files_of_the_repository_keep_the_contract() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");

    let (codes, errors) = validate_all_locales(&directory).expect("the locale files load");

    assert_eq!(codes.len(), 11, "{codes:?}");
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
