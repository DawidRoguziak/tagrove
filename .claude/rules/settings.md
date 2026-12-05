---
paths:
  - "src-gpui/crates/media_tagger_client/src/settings/**"
  - "src-gpui/crates/media_tagger_gpui/src/views/settings.rs"
---

# Settings operations

Read `docs/subsystems/settings-operations.md` (its refresh/reset table defines what each operation invalidates).

- The settings model's operation runner (`media_tagger_client::settings`) serializes settings work. It is UI-only, not a backend guarantee.
- Progress: subscribe through the backend's `ProgressHub` before starting the operation and accept only the operation's own phases. Translated phase names take precedence over `message`.
- Destructive actions use in-app confirmations. Clear-library, CSV import, restore, and tag rename, merge and delete enter the tag-mutation barrier.
- Thumbnail Stop cancels outside the runner; a late cancellation answer never replaces a final result.
