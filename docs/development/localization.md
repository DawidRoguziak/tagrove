# Localization

Implementation entry points: [language list](../../src-gpui/crates/media_tagger_client/locales/languages.json), [English resource](../../src-gpui/crates/media_tagger_client/locales/en.json), [runtime engine](../../src-gpui/crates/media_tagger_client/src/i18n.rs), [locale contract](../../src-gpui/crates/media_tagger_client/src/i18n/contract.rs), [`locale:check` and `locale:generate`](../../src-gpui/xtask/src/locale/mod.rs), [generator](../../src-gpui/xtask/src/locale/generate.rs).

Tagrove resolves its texts in `media_tagger_client::i18n` from JSON resources built into the binary. English is the fallback language and the canonical translation tree. Changing language does not require a network request.

## Supported languages and sources of truth

| Code | Native label | Resource | Confirmation word |
| --- | --- | --- | --- |
| `en` | English | `src-gpui/crates/media_tagger_client/locales/en.json` | `Yes` |
| `pl` | Polski | `src-gpui/crates/media_tagger_client/locales/pl.json` | `Tak` |
| `fr` | Français | `src-gpui/crates/media_tagger_client/locales/fr.json` | `Oui` |
| `de` | Deutsch | `src-gpui/crates/media_tagger_client/locales/de.json` | `Ja` |
| `it` | Italiano | `src-gpui/crates/media_tagger_client/locales/it.json` | `Sì` |
| `es` | Español | `src-gpui/crates/media_tagger_client/locales/es.json` | `Sí` |
| `ru` | Русский | `src-gpui/crates/media_tagger_client/locales/ru.json` | `Да` |
| `zh` | 中文（简体） | `src-gpui/crates/media_tagger_client/locales/zh.json` | `是` |
| `ja` | 日本語 | `src-gpui/crates/media_tagger_client/locales/ja.json` | `はい` |
| `ko` | 한국어 | `src-gpui/crates/media_tagger_client/locales/ko.json` | `예` |
| `cs` | Čeština | `src-gpui/crates/media_tagger_client/locales/cs.json` | `Ano` |

The resources belong to the crate that builds them in: `media_tagger_client` embeds each with `include_str!` (`locale_source` in `i18n.rs`). A `locales/` directory at the repository root was rejected, because `include_str!` would reach outside the crate for no reason.

The one list of languages is [`src-gpui/crates/media_tagger_client/locales/languages.json`](../../src-gpui/crates/media_tagger_client/locales/languages.json): the codes in the order the language setting lists them, English first, each with its native label. Two readers keep the rest in step with it:

- the locale contract (`i18n/contract.rs` of the client, which `cargo xtask locale:check` and `locale:generate` include through `#[path]`, ADR 0082) takes the codes from it and require exactly one `<code>.json` per code next to it;
- `media_tagger_client` checks `Language::ALL` (order, codes and `native_label`) against it, and the set of embedded files against the directory (`i18n/language.rs`, `i18n/tests.rs`).

`en.json` defines the canonical keys, value shapes, and interpolation placeholders.

## Runtime engine

`media_tagger_client::i18n` (`i18n.rs` and `i18n/`) resolves the resources with its own engine for the part of i18next the resources are written for: nested JSON resources addressed by dotted keys, fallback to English for a key the active language lacks and to the key itself when no language has it, `{{name}}` interpolation, plural suffixes chosen by each language's rule (`i18n/plural.rs`), digit grouping (`i18n/number.rs`) and month names (`i18n/date.rs`). `Language::normalize` matches a prefix of a trimmed lower-case value. The starting language is the stored preference, then the system locale in POSIX precedence (`LC_ALL`, `LC_MESSAGES`, `LANG`; the first one that is set and not empty decides, and an unsupported value such as `C` gives English rather than falling through), then English. The preference is stored in `ui-preferences.json` of the profile directory (`FilePrefsStore`); a library of the Tauri release starts in that rule once, because Tauri kept the language in WebKit's localStorage ([ADR 0059](../adr/0059-release-profile-opens-the-tauri-library-without-migration.md)).

## Translation contract

Treat `src-gpui/crates/media_tagger_client/locales/en.json` as the canonical tree. For every other resource:

- Every English leaf key must exist at exactly the same object path, with the same value type. Extra or relocated keys are errors, even if the visible wording looks correct.
- Every translated string must contain the same multiset of i18next placeholders as English. Preserve each token exactly, including braces and identifier, for example `{{count}}`, `{{path}}`, or `{{assetId}}`. Translators may move tokens to suit grammar but must not translate, add, remove, or rename them.
- Text around a placeholder may be translated normally. HTML escaping is disabled for interpolation, so do not introduce user-authored markup into translations.
- Counts that appear in a sentence use i18next plural keys: `<key>_one`, `<key>_few`, `<key>_many` and `<key>_other`, resolved from the `count` option. Every locale carries all four leaves so the path set stays identical to English, even where the language uses fewer categories (English `few`/`many` repeat `other`; `ja`, `zh` and `ko` repeat one value). Two counts in one sentence are split into two plural keys joined by the view (`confirmDuplicateChanges` and `confirmDuplicateDeletes`); `settings.duplicates.lastResult` instead takes two pre-pluralized fragments (`lastResultGroups_*`, `lastResultAssets_*`) as its `{{groups}}`/`{{assets}}` placeholders. Where a count is a label (`Queued changes: {{count}}`) no plural is needed. Counts shown to the user are digit-grouped by `I18n::format_count` (`i18n/number.rs`, pinned against `Intl.NumberFormat`) and passed as `formattedCount` (`gallery.resultCount`). Plural behavior is pinned by the plural vectors of `i18n/plural.rs` and the plural tests of `tests/client/i18n_contract.rs` in the client.
- Do not rely on English fallback to prove completeness. It prevents a missing key from appearing blank, but it also makes partial translations easy to overlook.

### Destructive confirmation words

`lightbox.deleteConfirm.confirmWord` is functional data, not merely copy. The lightbox view interpolates it into `typeYesLabel` and `typeYesPlaceholder`, and `DeleteConfirm` (`lightbox/delete_confirm.rs` of the client) enables deletion only when the input equals the word after both are trimmed, composed and lowercased. Composition covers the part of NFC the shipped words need (vowels with a grave or acute accent, Hangul syllables); the lowercase is the plain Unicode one, because no shipped language has locale-specific case rules. The match ignores case but not accents (`si` does not match `Sí`). Each language therefore needs a deliberate, tested confirmation word as well as the `{{value}}` placeholder in both prompt strings. `common.yes` is unrelated to this gate.

Changing these words changes what a user must type. Verify the displayed prompt and the accepted input in the corresponding language; do not assume machine-generated wording is safe for a destructive control.

### Keys of the GPUI interface

Epic E20 removed `lightbox.placeholder` (the GIF still described by `gifStill` plays now). `the_locale_keys_of_the_lightbox_exist_in_every_language` in `src-gpui/crates/media_tagger_client/src/lightbox.rs` checks every key the GPUI lightbox names. The colour picker's texts are the eleven keys of `controls.colorPicker` (`media_tagger_client::controls::color_picker::KEYS`; `ColorPickerTexts` fills the swatch names from `swatch` with the hex as `{{hex}}` and the field's position from `fieldValue` with `{{saturation}}` and `{{brightness}}`); a test resolves each in every language.

## Adding translations

### Add or change a key

1. Add or change the leaf in `src-gpui/crates/media_tagger_client/locales/en.json` first. Choose the final object path and placeholder identifiers there.
2. Make the same structural edit in all ten non-English resource files. Translate prose, but keep the key path, leaf type, and placeholder multiset identical to English.
3. If the string is a destructive confirmation word or prompt, review the confirmation behavior described above rather than translating it mechanically.
4. Run the read-only parity check below and the client tests (`cargo xtask test:client`). Manually inspect the affected UI in at least English and the changed locale.

### Add a language

1. Add the code and its native label at the intended position of `src-gpui/crates/media_tagger_client/locales/languages.json`.
2. Create `src-gpui/crates/media_tagger_client/locales/<code>.json` by copying the complete English tree, then translate every leaf while preserving placeholders and types.
3. Choose and test `lightbox.deleteConfirm.confirmWord`, `typeYesLabel`, and `typeYesPlaceholder` explicitly.
4. Register it in the client: a `Language` variant in `i18n/language.rs` (code and label), its file in `locale_source` (`i18n.rs`), its plural rule in `i18n/plural.rs`, its digit grouping in `i18n/number.rs` and its month names and pattern in `i18n/date.rs`, each pinned with vectors taken from `Intl.PluralRules`, `Intl.NumberFormat` and `Intl.DateTimeFormat`. `cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client i18n` fails until the list, the labels and the locale files agree.
5. Run `cargo xtask locale:check`, the client tests and the language setting of the window (`cargo xtask gpui:control`). Updating the tables of `src-gpui/xtask/src/locale/generate.rs` (API language and reviewed confirmation word per code) is a separate decision and does not replace any of the preceding registration steps.

## Automated locale contract

`cargo xtask locale:check` counts the current English leaves and treats `en.json` as canonical. It fails when any locale has:

- a missing, extra, or relocated leaf path;
- a different primitive value type; or
- a different multiset of complete i18next placeholder tokens; or
- a non-English value that contains `??` or a `?` between two letters when the English value has no `?` (a lost non-ASCII character, as in `hinzugef?gt`). Legitimate question marks at the end of a word, and any value whose English text also has a `?`, are not flagged.

The gate also rejects missing or unexpected locale JSON files, duplicate language codes, and a language list that does not start with English. It is read-only and needs no network access. The rules are one Rust file, `src-gpui/crates/media_tagger_client/src/i18n/contract.rs` (only `std` and `serde_json`), which the client compiles under `cfg(test)` and checks against the real locale files (`i18n/contract_tests.rs`, so `test:client` fails on a broken locale too) and xtask includes for the command and for the check after generation. Its errors come per English leaf in path order (missing, type, placeholders), then the lost-character errors, then the extra leaves in path order, whatever the `preserve_order` feature of `serde_json` is. The tests of the generator's preservation policy are in `src-gpui/xtask/src/locale/generate.rs`, the failure modes of the command in `src-gpui/xtask/tests/xtask/main.rs`.

Runtime tests for initial language resolution and persistence remain separate from resource parity: `i18n/language.rs` and `prefs/` of the client, and the settings window tests of the adapter.

## Search and tag-list translations

All eleven resources provide the tag-list filter, selection summary, include/exclude
states, loading/empty/applying messages and four search validation errors. The grammar
identifiers `gN` and `tags` stay literal in translated errors. `tagButtonTitle` may remain
`{{tag}} ({{state}})` across locales because both values are interpolated; equality with
English alone is not evidence of a missing translation.

The client checks that every key the tag list and the search name resolves in every language (`search/`, `tests/client/i18n_contract.rs`); the parser's errors keep `gN` and `tags` literal. These checks establish resource wording and interpolation, not linguistic quality, screen-reader pronunciation or layout in every locale.

## Locale generator

`cargo xtask locale:generate` reads `en.json` directly and processes every non-English code of `languages.json` (`load_language_codes` of `i18n/contract.rs`), including Polish and Czech. By default it translates only canonical leaves that are absent from a locale and preserves every existing value. A complete locale therefore causes no network calls and no file write.

Pass `--overwrite` only for an intentional full machine-translation draft:

```bash
cargo xtask locale:generate --overwrite
```

Both modes preserve the reviewed destructive confirmation words, including `Sì` and `Sí`, and run the offline locale contract after generation. Missing strings still use the unofficial Google Translate endpoint (through `curl -fsS --max-time 30`; xtask has no HTTP client) with up to five attempts and an in-memory cache. A language of `languages.json` without an entry in the API-language and confirmation-word tables is refused before anything is written. Network output is only a draft. Review wording, accessibility labels, interpolation, layout, and destructive prompts before committing it.

The generator protects placeholders and newlines with sentinel values. The placeholder contract detects changed or missing interpolation tokens, but does not separately compare newline counts or judge translation quality. Review both in the generated diff. Do not use `--overwrite` as a routine update command.

## Safe validation

### Read-only parity check

```bash
cargo xtask locale:check
```

Run the client tests after localization changes:

```bash
cargo xtask test:client
```

### Manual checklist

1. With no `ui-preferences.json` in a disposable profile, start with `LANG` set to a supported language and to an unsupported one; the first starts in that language, the second in English.
2. Select every language in Settings. Confirm the interface changes at once and the selector keeps the code.
3. Restart after selecting a language and confirm `ui-preferences.json` kept it.
4. In each language, open the delete confirmation and check its confirmation word.
