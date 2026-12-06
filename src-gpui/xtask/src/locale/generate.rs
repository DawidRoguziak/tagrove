//! The locale generator: fills the locale files with machine translations of the English
//! one (port of `scripts/generate-locales.mjs`). By default it translates only the leaves a
//! locale lacks and keeps every existing value, so a complete locale causes no network call and
//! no write. The word that confirms a delete is never translated: each language has a reviewed
//! one. The network is `curl` (no HTTP client in xtask, ADR 0082).

use std::{collections::HashMap, fs, path::Path, process::Command, time::Duration};

use serde_json::{Map, Value};

use super::contract;

/// The language each code is translated to by the API.
const API_LANGUAGES: [(&str, &str); 10] = [
    ("pl", "pl"),
    ("fr", "fr"),
    ("de", "de"),
    ("it", "it"),
    ("es", "es"),
    ("ru", "ru"),
    ("zh", "zh-CN"),
    ("ja", "ja"),
    ("ko", "ko"),
    ("cs", "cs"),
];
/// The reviewed word of `lightbox.deleteConfirm.confirmWord` per language.
const REVIEWED_CONFIRM_WORDS: [(&str, &str); 10] = [
    ("pl", "Tak"),
    ("fr", "Oui"),
    ("de", "Ja"),
    ("it", "Sì"),
    ("es", "Sí"),
    ("ru", "Да"),
    ("zh", "是"),
    ("ja", "はい"),
    ("ko", "예"),
    ("cs", "Ano"),
];
const CONFIRM_WORD_PATH: &str = "lightbox.deleteConfirm.confirmWord";
const NEWLINE_TOKEN: &str = "__MEDIATAGGER_NEWLINE__";
const ATTEMPTS: u32 = 5;

fn lookup(table: &[(&'static str, &'static str)], code: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(key, _)| *key == code)
        .map(|(_, value)| *value)
}

/// One request of the translation API: the URL goes in, the parsed JSON comes back.
pub type Fetch<'a> = dyn FnMut(&str) -> Result<Value, String> + 'a;

/// The text with every placeholder replaced by a token the translator keeps, and every new
/// line by another; with the tokens to put back.
pub fn protect_template_tokens(text: &str) -> (String, Vec<(String, String)>) {
    let mut protected = String::new();
    let mut tokens = Vec::new();
    let mut from = 0;
    for (start, end) in contract::placeholder_spans(text) {
        protected.push_str(&text[from..start]);
        let token = format!("__MEDIATAGGER_PLACEHOLDER_{}__", tokens.len());
        protected.push_str(&token);
        tokens.push((token, text[start..end].to_owned()));
        from = end;
    }
    protected.push_str(&text[from..]);
    (protected.replace('\n', NEWLINE_TOKEN), tokens)
}

pub fn restore_template_tokens(text: &str, tokens: &[(String, String)]) -> String {
    let mut restored = text.to_owned();
    for (token, value) in tokens {
        restored = restored.replace(token, value);
    }
    restored.replace(NEWLINE_TOKEN, "\n")
}

/// `encodeURIComponent`: everything but `A-Za-z0-9-_.!~*'()` as `%XX` of its UTF-8 bytes.
pub fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn parse_translate_response(payload: &Value) -> Result<String, String> {
    let chunks = payload
        .as_array()
        .and_then(|outer| outer.first())
        .and_then(Value::as_array)
        .ok_or("Unexpected translation response format")?;
    Ok(chunks
        .iter()
        .map(|chunk| {
            chunk
                .as_array()
                .and_then(|parts| parts.first())
                .and_then(Value::as_str)
                .unwrap_or("")
        })
        .collect())
}

/// `curl -fsS --max-time 30 <url>`, its output parsed as JSON.
pub fn curl_fetch(url: &str) -> Result<Value, String> {
    let output = Command::new("curl")
        .args(["-fsS", "--max-time", "30", url])
        .output()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Translation HTTP error ({}): {}",
            output.status,
            detail.trim()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

/// The translation of `text` to `target`: from the cache, or from up to five requests with a
/// pause of 300 ms times the attempt after a failure and 40 ms after a success.
pub fn translate_text(
    text: &str,
    target: &str,
    cache: &mut HashMap<String, String>,
    fetch: &mut Fetch,
    sleep: &dyn Fn(Duration),
) -> Result<String, String> {
    let key = format!("{target}\0{text}");
    if let Some(cached) = cache.get(&key) {
        return Ok(cached.clone());
    }
    let (protected, tokens) = protect_template_tokens(text);
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&dt=t&tl={}&q={}",
        encode_uri_component(target),
        encode_uri_component(&protected)
    );
    let mut last_error = String::new();
    for attempt in 1..=ATTEMPTS {
        match fetch(&url).and_then(|payload| parse_translate_response(&payload)) {
            Ok(translated) => {
                let restored = restore_template_tokens(&translated, &tokens);
                cache.insert(key, restored.clone());
                sleep(Duration::from_millis(40));
                return Ok(restored);
            }
            Err(message) => {
                last_error = message;
                sleep(Duration::from_millis(300 * u64::from(attempt)));
            }
        }
    }
    Err(format!(
        "Failed to translate text after retries: {text}\nError: {last_error}"
    ))
}

/// The tree of `canonical` with the values of `existing` where it has them: a text that is
/// missing (or every text with `overwrite`) comes from `translate(text, path)`, other leaves
/// from `canonical` when `existing` has another type (or with `overwrite`). Keys in the order
/// of `canonical`; keys only `existing` has are dropped.
pub fn merge_locale_tree(
    canonical: &Value,
    existing: Option<&Value>,
    translate: &mut dyn FnMut(&str, &str) -> Result<String, String>,
    overwrite: bool,
    path: &str,
) -> Result<Value, String> {
    match canonical {
        Value::String(text) => match existing {
            Some(Value::String(kept)) if !overwrite => Ok(Value::String(kept.clone())),
            _ => translate(text, path).map(Value::String),
        },
        Value::Array(entries) => entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let kept = existing
                    .and_then(Value::as_array)
                    .and_then(|list| list.get(index));
                merge_locale_tree(
                    entry,
                    kept,
                    translate,
                    overwrite,
                    &format!("{path}[{index}]"),
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(entries) => {
            let mut output = Map::new();
            for (key, entry) in entries {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                let kept = existing
                    .and_then(Value::as_object)
                    .and_then(|map| map.get(key));
                output.insert(
                    key.clone(),
                    merge_locale_tree(entry, kept, translate, overwrite, &child)?,
                );
            }
            Ok(Value::Object(output))
        }
        _ => Ok(match existing {
            Some(kept)
                if !overwrite
                    && std::mem::discriminant(kept) == std::mem::discriminant(canonical) =>
            {
                kept.clone()
            }
            _ => canonical.clone(),
        }),
    }
}

/// Generates every language of `languages.json` but English in `locales_dir`, writes a file
/// only when its content changed, then validates all of them. `log` gets one line per language.
pub fn generate_locales(
    locales_dir: &Path,
    overwrite: bool,
    fetch: &mut Fetch,
    sleep: &dyn Fn(Duration),
    log: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let codes = contract::load_language_codes(locales_dir)?;
    let canonical = contract::read_locale(locales_dir, "en")?;
    // A language without its entries is refused before anything is written.
    for code in codes.iter().filter(|code| code.as_str() != "en") {
        if lookup(&API_LANGUAGES, code).is_none() || lookup(&REVIEWED_CONFIRM_WORDS, code).is_none()
        {
            return Err(format!(
                "no translation language or reviewed confirmation word for {code}"
            ));
        }
    }
    let mut cache = HashMap::new();

    for code in codes.iter().filter(|code| code.as_str() != "en") {
        let (Some(target), Some(confirm)) = (
            lookup(&API_LANGUAGES, code),
            lookup(&REVIEWED_CONFIRM_WORDS, code),
        ) else {
            continue;
        };
        let locale_path = locales_dir.join(format!("{code}.json"));
        let existing = contract::read_locale(locales_dir, code)?;
        let mut translated = 0usize;
        let mut merged = merge_locale_tree(
            &canonical,
            Some(&existing),
            &mut |text, path| {
                if path == CONFIRM_WORD_PATH {
                    return Ok(confirm.to_owned());
                }
                translated += 1;
                translate_text(text, target, &mut cache, fetch, sleep)
            },
            overwrite,
            "",
        )?;
        merged
            .get_mut("lightbox")
            .and_then(|lightbox| lightbox.get_mut("deleteConfirm"))
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("{code}: lightbox.deleteConfirm is missing"))?
            .insert("confirmWord".to_owned(), Value::String(confirm.to_owned()));
        if existing != merged {
            let mut text =
                serde_json::to_string_pretty(&merged).map_err(|error| error.to_string())?;
            text.push('\n');
            fs::write(&locale_path, text)
                .map_err(|error| format!("cannot write {}: {error}", locale_path.display()))?;
        }
        log(&format!("{code}: {translated} translated value(s)"));
    }

    let (_, errors) = contract::validate_all_locales(locales_dir)?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Generated locales failed validation:\n{}",
            errors.join("\n")
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;

    fn never(url: &str) -> Result<Value, String> {
        panic!("unexpected request: {url}")
    }

    fn translate_with(text: &str, path: &str) -> Result<String, String> {
        let _ = path;
        Ok(format!("translated:{text}"))
    }

    #[test]
    fn placeholder_protection_is_reversible() {
        let input = "Processed {{count}}\nPath: {{asset.path}}";

        let (protected, tokens) = protect_template_tokens(input);

        assert_eq!(
            protected,
            "Processed __MEDIATAGGER_PLACEHOLDER_0____MEDIATAGGER_NEWLINE__Path: __MEDIATAGGER_PLACEHOLDER_1__"
        );
        assert_eq!(restore_template_tokens(&protected, &tokens), input);
    }

    #[test]
    fn encode_uri_component_keeps_what_javascript_keeps() {
        assert_eq!(
            encode_uri_component("Az09-_.!~*'() &=?/é\n"),
            "Az09-_.!~*'()%20%26%3D%3F%2F%C3%A9%0A"
        );
    }

    #[test]
    fn the_response_is_the_first_parts_of_the_chunks_joined() {
        assert_eq!(
            parse_translate_response(&json!([[["Hola ", "Hello "], ["mundo", "world"], 3, [7]]])),
            Ok("Hola mundo".to_owned())
        );
        for payload in [json!({}), json!([]), json!(["x"]), json!(null)] {
            assert_eq!(
                parse_translate_response(&payload),
                Err("Unexpected translation response format".to_owned()),
                "{payload}"
            );
        }
    }

    #[test]
    fn the_merge_keeps_reviewed_values_unless_overwrite_is_explicit() {
        let canonical = json!({ "title": "Title", "nested": { "missing": "Missing" } });
        let existing = json!({ "title": "Titre", "nested": {} });
        let mut translated = Vec::new();
        let mut translate = |text: &str, _: &str| {
            translated.push(text.to_owned());
            Ok(format!("translated:{text}"))
        };

        let merged = merge_locale_tree(&canonical, Some(&existing), &mut translate, false, "");
        assert_eq!(
            merged,
            Ok(json!({ "title": "Titre", "nested": { "missing": "translated:Missing" } }))
        );
        let merged = merge_locale_tree(&canonical, Some(&existing), &mut translate, true, "");
        assert_eq!(
            merged,
            Ok(
                json!({ "title": "translated:Title", "nested": { "missing": "translated:Missing" } })
            )
        );
        assert_eq!(translated, ["Missing", "Title", "Missing"]);
    }

    #[test]
    fn the_merge_follows_the_canonical_tree_and_its_paths() {
        let canonical = json!({
            "b": ["x", { "c": 1 }], "a": true, "n": null, "kept": 5, "s": "text"
        });
        let existing = json!({
            "extra": "gone", "a": false, "n": "text", "kept": 9, "s": 4, "b": ["y"]
        });
        let paths = RefCell::new(Vec::new());
        let mut translate = |text: &str, path: &str| {
            paths.borrow_mut().push(path.to_owned());
            Ok(format!("t:{text}"))
        };

        let merged = merge_locale_tree(&canonical, Some(&existing), &mut translate, false, "")
            .expect("merged");

        // A leaf of another type is the canonical one; a leaf of the same type is kept.
        assert_eq!(
            merged,
            json!({ "b": ["y", { "c": 1 }], "a": false, "n": null, "kept": 9, "s": "t:text" })
        );
        let keys: Vec<&str> = merged
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            ["b", "a", "n", "kept", "s"],
            "the order of the canonical file"
        );
        assert_eq!(*paths.borrow(), ["s"]);

        let merged = merge_locale_tree(&canonical, Some(&existing), &mut translate, true, "")
            .expect("merged");
        assert_eq!(
            merged,
            json!({ "b": ["t:x", { "c": 1 }], "a": true, "n": null, "kept": 5, "s": "t:text" })
        );
        assert_eq!(*paths.borrow(), ["s", "b[0]", "s"]);
    }

    #[test]
    fn a_failed_translation_ends_the_merge() {
        let mut translate = |_: &str, _: &str| Err("offline".to_owned());
        assert_eq!(
            merge_locale_tree(&json!({ "a": "x" }), None, &mut translate, false, ""),
            Err("offline".to_owned())
        );
        let mut translate = translate_with;
        assert!(merge_locale_tree(&json!({ "a": "x" }), None, &mut translate, false, "").is_ok());
    }

    #[test]
    fn a_corrected_confirmation_word_is_a_change_and_a_new_key_order_is_not() {
        assert_ne!(
            json!({ "lightbox": { "deleteConfirm": { "confirmWord": "Si" } } }),
            json!({ "lightbox": { "deleteConfirm": { "confirmWord": "Sí" } } })
        );
        let first: Value = serde_json::from_str(r#"{"first":"one","second":"two"}"#).expect("json");
        let second: Value =
            serde_json::from_str(r#"{"second":"two","first":"one"}"#).expect("json");
        assert_eq!(first, second);
    }

    #[test]
    fn a_translation_is_cached_retried_and_given_up_on() {
        let sleeps = RefCell::new(Vec::new());
        let sleep = |duration: Duration| sleeps.borrow_mut().push(duration.as_millis());
        let calls = RefCell::new(Vec::new());
        let mut cache = HashMap::new();
        let mut fetch = |url: &str| {
            calls.borrow_mut().push(url.to_owned());
            if calls.borrow().len() < 3 {
                Err("Translation HTTP error 503".to_owned())
            } else {
                Ok(json!([[["Hola __MEDIATAGGER_PLACEHOLDER_0__", "Hello"]]]))
            }
        };

        let first = translate_text("Hello {{name}}", "es", &mut cache, &mut fetch, &sleep);
        let again = translate_text("Hello {{name}}", "es", &mut cache, &mut fetch, &sleep);

        assert_eq!(first, Ok("Hola {{name}}".to_owned()));
        assert_eq!(again, first, "from the cache");
        assert_eq!(calls.borrow().len(), 3);
        assert_eq!(
            calls.borrow()[0],
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&dt=t&tl=es&q=Hello%20__MEDIATAGGER_PLACEHOLDER_0__"
        );
        assert_eq!(*sleeps.borrow(), [300, 600, 40]);

        sleeps.borrow_mut().clear();
        let mut broken = |_: &str| Err::<Value, _>("down".to_owned());
        let failed = translate_text("Bye", "es", &mut cache, &mut broken, &sleep);
        assert_eq!(
            failed,
            Err("Failed to translate text after retries: Bye\nError: down".to_owned())
        );
        assert_eq!(*sleeps.borrow(), [300, 600, 900, 1200, 1500]);
    }

    const LIST: &str = r#"{"languages":[{"code":"en"},{"code":"es"}]}"#;
    const ENGLISH: &str = r#"{"lightbox":{"deleteConfirm":{"confirmWord":"Yes","title":"Delete {{name}}"}},"hello":"Hello"}"#;

    fn locales(spanish: &str) -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("temporary directory");
        for (name, text) in [
            ("languages.json", LIST),
            ("en.json", ENGLISH),
            ("es.json", spanish),
        ] {
            fs::write(directory.path().join(name), text).expect("write");
        }
        directory
    }

    fn generate(
        directory: &Path,
        overwrite: bool,
        fetch: &mut Fetch,
    ) -> (Result<(), String>, Vec<String>) {
        let mut lines = Vec::new();
        let result = generate_locales(directory, overwrite, fetch, &|_| {}, &mut |line| {
            lines.push(line.to_owned());
        });
        (result, lines)
    }

    #[test]
    fn the_reviewed_confirmation_word_is_written_without_a_translation() {
        let directory = locales(
            r#"{"lightbox":{"deleteConfirm":{"confirmWord":"Si","title":"Borrar {{name}}"}},"hello":"Hola"}"#,
        );

        let (result, lines) = generate(directory.path(), false, &mut never);

        assert_eq!(result, Ok(()));
        assert_eq!(lines, ["es: 0 translated value(s)"]);
        let written = fs::read_to_string(directory.path().join("es.json")).expect("read");
        assert_eq!(
            written,
            "{\n  \"lightbox\": {\n    \"deleteConfirm\": {\n      \"confirmWord\": \"Sí\",\n      \"title\": \"Borrar {{name}}\"\n    }\n  },\n  \"hello\": \"Hola\"\n}\n"
        );
    }

    #[test]
    fn a_complete_locale_is_not_rewritten() {
        // The same tree in another layout: equal as a value, so left as it is.
        let compact = r#"{"hello":"Hola","lightbox":{"deleteConfirm":{"title":"Borrar {{name}}","confirmWord":"Sí"}}}"#;
        let directory = locales(compact);

        let (result, lines) = generate(directory.path(), false, &mut never);

        assert_eq!(result, Ok(()));
        assert_eq!(lines, ["es: 0 translated value(s)"]);
        assert_eq!(
            fs::read_to_string(directory.path().join("es.json")).expect("read"),
            compact
        );
    }

    #[test]
    fn a_missing_text_is_translated_with_its_placeholders_kept() {
        let directory = locales(r#"{"lightbox":{"deleteConfirm":{"confirmWord":"Sí"}}}"#);
        let urls = RefCell::new(Vec::new());
        let mut fetch = |url: &str| {
            urls.borrow_mut().push(url.to_owned());
            if url.contains("Hello") {
                Ok(json!([[["Hola", "Hello"]]]))
            } else {
                Ok(json!([[["Borrar __MEDIATAGGER_PLACEHOLDER_0__", "x"]]]))
            }
        };

        let (result, lines) = generate(directory.path(), false, &mut fetch);

        assert_eq!(result, Ok(()));
        assert_eq!(lines, ["es: 2 translated value(s)"]);
        let written: Value = serde_json::from_str(
            &fs::read_to_string(directory.path().join("es.json")).expect("read"),
        )
        .expect("json");
        assert_eq!(
            written,
            json!({ "lightbox": { "deleteConfirm": { "confirmWord": "Sí", "title": "Borrar {{name}}" } }, "hello": "Hola" })
        );
        assert_eq!(urls.borrow().len(), 2);
    }

    #[test]
    fn a_result_that_breaks_the_contract_is_an_error() {
        let directory = locales(r#"{"lightbox":{"deleteConfirm":{"confirmWord":"Sí"}}}"#);
        let mut fetch = |_: &str| Ok(json!([[["Borrar sin nombre", "x"]]]));

        let (result, _) = generate(directory.path(), false, &mut fetch);

        let message = result.expect_err("the placeholder was lost");
        assert!(
            message.starts_with("Generated locales failed validation:\n"),
            "{message}"
        );
        assert!(message.contains("es: lightbox.deleteConfirm.title placeholders [], expected"));
    }

    #[test]
    fn a_language_without_a_reviewed_word_is_refused_before_anything_is_written() {
        let directory = locales(r#"{}"#);
        fs::write(
            directory.path().join("languages.json"),
            r#"{"languages":[{"code":"en"},{"code":"es"},{"code":"xx"}]}"#,
        )
        .expect("write");
        fs::write(directory.path().join("xx.json"), "{}").expect("write");

        let (result, lines) = generate(directory.path(), false, &mut never);

        assert_eq!(
            result,
            Err("no translation language or reviewed confirmation word for xx".to_owned())
        );
        assert!(lines.is_empty());
        assert_eq!(
            fs::read_to_string(directory.path().join("es.json")).expect("read"),
            "{}"
        );
    }

    #[test]
    fn the_tables_cover_every_language_but_english() {
        let list = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join(contract::LOCALES_DIR)
                .join(contract::LANGUAGES_FILE),
        )
        .expect("languages.json");
        let list: Value = serde_json::from_str(&list).expect("json");
        for entry in list["languages"].as_array().expect("languages") {
            let code = entry["code"].as_str().expect("code");
            if code != "en" {
                assert!(lookup(&API_LANGUAGES, code).is_some(), "{code}");
                assert!(lookup(&REVIEWED_CONFIRM_WORDS, code).is_some(), "{code}");
            }
        }
    }
}
