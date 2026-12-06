---
paths:
  - "src-gpui/xtask/src/locale/**"
  - "src-gpui/crates/media_tagger_client/locales/**"
  - "src-gpui/crates/media_tagger_client/src/i18n/**"
---

# Localization

Read `docs/development/localization.md`.

- 11 languages: en, pl, fr, de, it, es, ru, zh, ja, ko, cs. `src-gpui/crates/media_tagger_client/locales/en.json` is canonical.
- `locales/languages.json` is the one list of languages (order, codes, native labels). `Language` of `media_tagger_client::i18n` and the locale contract are checked against it; a new language also needs its file in `locale_source` and its plural, number and date rules.
- New key: add it to `en.json`, then make the same structural edit in all 10 other files, with the same path, value type, and exact `{{placeholder}}` set. Extra keys are errors. Don't rely on the English fallback.
- `lightbox.deleteConfirm.confirmWord` is the word users type to confirm a delete. Each language has a reviewed word, so don't machine-translate it.
- Validate: `cargo xtask locale:check`, `cargo xtask test:client` (the contract is `i18n/contract.rs`, also run over the real files there) and, for the generator, `cargo xtask test:tools`. `cargo xtask locale:generate` uses the network and fills only missing keys.
