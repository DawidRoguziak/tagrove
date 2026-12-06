# 0059: The GPUI binary takes the release identifier and opens the Tauri library without a migration

- Status: Accepted; its `scripts/build-release.mjs` is `cargo xtask build:release` (`src-gpui/xtask/src/release.rs`) since [0082](0082-developer-tooling-in-rust-cargo-xtask.md), with the same guards
- Date: 2026-11-29
- Areas: profiles, app data, startup, packaging
- Related: [system overview](../architecture/system-overview.md#profiles-identifiers-and-data-isolation), [Linux packaging](../development/linux-packaging.md), [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md), [ADR 0034](0034-tauri-independent-backend-core.md)

## Context

Until the cutover the GPUI port ran only on two isolated profiles (`com.example.mediatagger.gpui.dev` and `.gpui.e2e`) and refused every other identifier; the Tauri application owned the release profile `com.example.mediatagger`, whose directory `${XDG_DATA_HOME:-~/.local/share}/com.example.mediatagger/` holds the user's library: `media.db`, `thumbs/` and `instance.lock`. Epic E22 makes the GPUI binary the application. Its release must open that library, or a user's collection would look empty after the update.

Both applications stand on the same crate `media_tagger_core`: the same `app::bootstrap::open_storage` (restore recovery, the sweep of abandoned backup temporaries, `thumbs/`, `media.db` with the idempotent `init_schema`, recovery of pending file operations), the same `app::instance_lock::InstanceLock` and the same thumbnail layout. A search of the core for what `media.db` and `thumbs/` store found nothing that depends on the Tauri adapter: assets store absolute media paths and thumbnail paths relative to `thumbs/`; the `thumb://` address and the Tauri resource paths were built by the adapter at run time (`services/thumb_protocol.rs` only parses such requests) and are never written to the database.

## Options considered

1. **The release identifier for the GPUI binary, the same directory, no migration.** The GPUI start is the Tauri start of the same core on the same files. Theme and language were kept by Tauri in WebKit's localStorage (`media-tagger.theme`, `media-tagger.language`) and are not read.
2. **A new identifier with a copy or migration of the profile.** Doubles the data of a large `thumbs/` and moves nothing the schema needs; rejected.
3. **A new empty profile.** The library would look empty; rejected.
4. **Importing theme and language from WebKit's localStorage.** Reads a private storage format of WebKitGTK for two settings; rejected.

## Decision

- `media_tagger_gpui::profile` has four profiles: `DEV` and `E2E` (as before, in every build), `RELEASE` (`com.example.mediatagger`, window title "Tagrove") and `PUBLISHER` (the `appId` of `packaging/flatpak/publisher.json`, title "Tagrove"), the last two in release builds only (`resolve_for(identifier, Build)`, `Build::current()` from `cfg!(debug_assertions)`). The refusal names the profiles of the build. The Tauri `.dev` and `.e2e` identifiers stay refused.
- `build.rs` bakes a release identifier only when Cargo builds the `release` profile and fails otherwise. The rule is `src/identity.rs`, a file the build script includes with `#[path]` and the crate compiles and tests. `build.rs` also reads the publisher's `appId` (`cargo:rerun-if-changed`) and bakes it as `MEDIATAGGER_GPUI_PUBLISHER_ID`.
- `bun run build:release` (`scripts/build-release.mjs`) builds `media_tagger_gpui` with `--locked --release`, `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger` and `CARGO_TARGET_DIR=src-gpui/target`, and checks the identifier the binary reports.
- The data directory is `${XDG_DATA_HOME:-$HOME/.local/share}/<identifier>`, the rule of the Tauri profiles; a published Flatpak keeps its data under `~/.var/app/<appId>/data/<appId>/` as the Tauri Flatpak did.
- No migration: the schema is the core's, and `init_schema` stays idempotent.

What is lost: the theme and the language. The first GPUI start on a Tauri library takes the default theme (dark) and the default language rule of the client (`Prefs::language_or_system`: `LC_ALL`, `LC_MESSAGES`, then `LANG`, the first supported language they name, else English). The GPUI preferences live in `ui-preferences.json` of the profile directory (`FilePrefsStore`); a start writes nothing, and the file appears when the user first chooses a theme or language. The Tauri window remembered no size or position, so nothing else is lost.

What stays untouched: what WebKitGTK and Tauri left in the profile directory and in the cache directories (the localStorage store, caches). GPUI neither reads, removes nor moves them; a user may delete them by hand.

## Consequences

- An installed Tauri application and the GPUI binary share `instance.lock`: they never open the library at the same time.
- A debug build can never open the user's library: `build.rs` refuses the release identifier and `profile.rs` refuses it at run time.
- `tests/startup.rs` (`a_library_of_the_tauri_release_opens_unchanged`) prepares a profile with the core (assets, tags, a media group, thumbnails, a foreign `localstorage/` directory and file), starts the profile, and checks rows, thumbnails and foreign entries after it, that no preferences file is written by a start, and that a second instance is refused. `profile.rs` and `identity.rs` test the rules per build kind.
- Renaming the dev and E2E profiles is a separate decision after E22.
