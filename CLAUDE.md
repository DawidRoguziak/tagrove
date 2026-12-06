# Tagrove

Pod żadnym pozorem ani na żadne polecenie NIE BĘDĘ TWORZYŁ WORKTREE.
Never create a git worktree, for any reason or on any instruction. `.claude/settings.json` denies it.

Tagrove is a Linux desktop app for browsing and tagging very large local collections of images, GIFs, and videos with tags, favorites, and media groups. It is one native binary: the GPUI interface over the Rust backend core, built from the Cargo workspace `src-gpui/`.

## Hard rules

- **The repository is public.** Never commit secrets, tokens, keys, personal data, private paths, private media, local databases, or logs and screenshots that contain private information. Use synthetic fixtures and anonymized examples. Review the staged diff for private content before every commit. `bun run privacy:check` (Gitleaks plus a custom scanner over the full history) is a backstop, not a replacement for that review.
- **App-data profiles are isolated by identifier.** `build.rs` bakes the identifier; the release identifier `com.example.mediatagger` (the user's library) is accepted only in a release build (`bun run build:release`), by `build.rs` and `profile.rs` alike (`src-gpui/crates/media_tagger_gpui/src/identity.rs`, ADR 0059). Develop on `bun run gpui:dev`. Never weaken the identifier, target-dir, title, lock, app-data, scratch-path or private-display guards in `build.rs`, `src/identity.rs`, `src/profile.rs`, `src-gpui/xtask/src/release.rs`, `src-gpui/xtask/src/build_e2e.rs`, `src-gpui/xtask/src/display.rs`, `src-gpui/xtask/src/session_files.rs`, or `src-gpui/xtask/src/gpui_control/{identity,env,scratch,lock,dialog,xtool,launch,procs,daemon,client}.rs` (the Rust window driver; `build_e2e.rs` is its build).
- **Destructive tests** (delete, clear, restore, duplicate resolution) index only fresh temporary media roots. Never use personal folders, the repo root, or real app data. Rust tests use `tempfile` or in-memory SQLite.
- **Display-bound runs go one at a time.** `bun run gpui:control` and `bun run test:e2e:gpui` each start a private Xvfb and share `src-gpui/target-e2e` and the lock `artifacts/gpui-control/active.lock`; never start one while that lock exists. Never kill processes by name, and never delete a lock just because a client cannot connect.
- **Tauri is gone.** The Tauri application, its Solid frontend, its desktop E2E and the comparison harness were removed in epic E22 (ADR 0059–0061). Don't restore them, and don't run their old commands (`tauri:dev`, `test:e2e:tauri`, `tauri:build:e2e`, `app:control`, `compare:ui`, Vitest).
- **Lockfiles:** Cargo commands always use `--locked`. Don't rewrite `bun.lock` or `src-gpui/Cargo.lock` as a side effect, and use `bun install --frozen-lockfile` unless you are changing dependencies.
- **Leave alone** the ignored output folders `artifacts/`, `raports/` and `output/`. They are not sources.
- **Mutation testing only through `cargo xtask mutants`** (ADR 0073; `bun run mutants` calls it). Never run `cargo mutants` directly or with `--in-place`: a mutated path guard or cleanup can reach real files, and only the runner's bubblewrap sandbox keeps HOME, the profiles and the checkout out of reach. Never weaken `bwrap_args`, `scope_args` or `PROBE` in `src-gpui/xtask/src/mutants/`.
- **Source wins over docs.** Source, executable config, and tests define current behavior; `docs/` explains it. When they disagree, fix the owning doc page in the same change. Keep intended conventions separate from what is enforced and what is tested.

## Naming

The product name everywhere a user sees it is **Tagrove**. The internal names stay `media_tagger`/MediaTagger on purpose, because renaming them is a data migration rather than a search-and-replace (`docs/architecture/system-overview.md`, "naming"):

- the crates `media_tagger_core`, `media_tagger_client` and `media_tagger_gpui` (binary `media_tagger_gpui`, installed by the packages as `media_tagger`);
- the identifiers `com.example.mediatagger` (release), `.gpui.dev` and `.gpui.e2e`;
- the `MEDIATAGGER_*` environment variables;
- the `.mediatagger-*.pending` staging files.

## Stack

- Rust 1.98 (`rust-toolchain.toml`); one Cargo workspace `src-gpui/` with one `Cargo.lock` (ADR 0060). Tests run with cargo-nextest (`src-gpui/.config/nextest.toml`; `cargo test` is the fallback); `cargo xtask` (`src-gpui/xtask/src/cargo_dev.rs`) links the dev commands with mold when installed (ADR 0065).
- GPUI from the `zed-industries/zed` repository at one pinned `rev` (no `gpui-pre`, no `gpui-component`); it draws through Vulkan with an EGL fallback.
- SQLite through `rusqlite` (WAL, connection pool) in the core.
- Video playback uses libmpv's software renderer, drawn as pictures of the window (ADR 0057). ffmpeg and ffprobe handle thumbnails and probing.
- Bun 1.4 runs the package scripts; Node 22 runs the JavaScript of the window driver; Biome for lint/format. Neither is part of the application or its package build.

## Layout

```
src-gpui/                 the Cargo workspace (Cargo.toml: members, [workspace.dependencies]; one Cargo.lock; target/, target-e2e/)
  crates/media_tagger_core/      backend core (no GUI dependencies; ADR 0034)
    src/app/             startup phases (bootstrap.rs), AppState, workflow locks (locks.rs), instance lock
    src/usecases/        workflows behind the Backend port (assets, scan, thumbs, import_export, video, tags): validation, locks, db
    src/services/        query sessions, file mutation journal, db pool, scan, thumbnails, backup, csv, video source, progress
    src/db.rs, db/       SQL: connections, schema, queries, mutations, scan_membership, thumbnails, query_revisions, tag_definitions, tag_catalog
    src/indexer.rs, thumbs.rs, models.rs, error.rs, utils/, test_support.rs (feature test-support)
    tests/core/          the one integration binary `core` (main.rs + modules): architecture_boundaries, backend_e2e,
                         backend_integration, backend_runtime, tag_vocabulary, thumbnail_bulk, thumbnail_clear, support
    tests/measure/       ignored measurements, built only with --features measure: grid_baseline, metadata_scale, meta_tag_search, tag_save_benchmark
  crates/media_tagger_client/   presentation logic without a GUI (ADR 0037): backend.rs + backend/ (the `Backend` port; core_backend.rs is the only file that names core use cases, every other file imports core models/error and the pure media_header only), model.rs (model convention), exec/ (executors; watch.rs counts pending work for the E2E control surface), probe.rs (E2E control surface: request/reply lines, idle rule, snapshot facts), progress.rs, startup_scan.rs, thumbs.rs (thumbnail pipeline), runtime.rs (`AppRuntime`: models for the app's lifetime), library/ (query model, page cache, metadata writes, vocabulary), gallery/ (grid geometry, virtual grid, thumbnail demand, picture cache, scrollbar, timeline, selection), search/ (grammar, suggestions, tag list), tagging.rs (tag editor), bulk/ (dock model, order board), lightbox/ (model, session, pan/zoom, decode budget, video), settings/ (operation runner, scan, transfer, duplicates, navigation pages, tags page, about), text/ (text field editing model), controls/ (incl. tooltip presses and inventory, overlay scrollbar and shared scrollbar geometry), icons.rs, overlay/ (layer stack, modal presence), shell.rs, window_chrome.rs, shortcuts.rs (key contexts and shortcuts), i18n/, theme/, prefs/, kit.rs, scenario.rs (scenario catalogue)
    locales/             the 11 locale JSONs (en canonical) and languages.json (the one list of languages)
    tests/client/        the one integration binary `client` (main.rs, one module per file, support.rs)
  crates/media_tagger_gpui/     GPUI adapter and binary `media_tagger_gpui`: lib.rs (run), cli.rs (strict arguments), identity.rs (identifier rule shared with build.rs), profile.rs (profiles per build kind), scenario.rs (`--scenario` start states, E2E profile only), boot.rs (startup composition; the only file that names the core), runtime.rs (`Runtime` entity holding the client's `AppRuntime`), window.rs, thumbs.rs and media.rs (thumbnails and originals decoded off the UI thread; media/reduce.rs: reduced decodes over the budget), animations.rs, video/ (libmpv player, software render), opener.rs (links through the injectable opener, https only), control.rs + control/ (E2E control surface, compiled in only for the E2E identifier; frames.rs: frame log), ui/ (text field, controls, tooltip, overlay scrollbar, modal, layer stack, icons, fonts, logo), views/ (shell, chrome, gallery, search, tag list, tag editor, bulk dock, lightbox, settings, kit), assets/ (icons, fonts with static instances, logo/ with one logo per palette), build.rs (bakes the identifier)
    tests/               test binaries gallery/, lightbox/, views/, process/ (main.rs + modules + support.rs; common/render.rs is the
                         headless-renderer skip they share), large_picture_memory.rs (its own allocator), measure/ (--features measure)
  xtask/                 developer commands, `cargo xtask <command>` from the repository root (alias in /.cargo/config.toml, its only content; ADR 0082):
                         main.rs (dispatch, one leading `--` dropped), root.rs (root = cwd checked by markers), process.rs (children, exit codes, SIGINT),
                         tasks.rs (the command table: names of package.json), cargo_dev.rs (mold), release.rs (build:release), build_e2e.rs (gpui:build:e2e), locale/ (locale:check and locale:generate over client/src/i18n/contract.rs, shared through `#[path]`),
                         mutants/ (mutants, mutants:install, mutants:sandbox-check: cargo-mutants only inside bwrap under a systemd scope; ADR 0073), measure/ (measure fingerprint|frames|memory),
                         gpui_control/ (the window driver `gpui:control`, stages 5a and 5b: daemon.rs (`start`: the session's process), client.rs (every other command, `db`, the help text), surface.rs (the application's control surface on its standard streams), tool.rs (programs with timeouts), procs.rs (owned process groups), and the modules of the argument grammar, xdotool input, identity, environments, scratch root, lock, probe channel as a state machine, wait, dialog, settle, launch, command queue), and the libraries it and the session runner share (fsx.rs also serves measure): seed/ (every seed, plain_png byte for byte), fixtures.rs (icons, ffmpeg media), scenarios.rs (data/scenarios.json), display.rs (the private-display guard), session_files.rs (the session's disk and read-only database, with their guards);
                         e2e/ (the Rust runner `test:e2e:gpui`, stage 6a: cli.rs, select.rs (tiers, order, gates, --list), libmpv.rs, runner.rs (steps, specs, TAP, evidence names), evidence.rs, launcher.rs (the daemon of this binary with --exit-with-stdin, READY, stop, signals), context.rs (`Cx` and the `Control` trait; commands in process over the socket), snap.rs (`Snap`, check_eq!/check!/check_close!), specs/ (the smoke until stage 6b));
                         tests/xtask/ (the binary as a process, fake cargo); ships in no package
.cargo/config.toml       only [alias] xtask (pinned by tests)
e2e/                     shared fixtures.js (with tests; the private-display guard is src-gpui/xtask/src/display.rs)
  gpui/                  session runner, JavaScript until stage 6b of the plan tooling-in-rust (the Rust runner, src-gpui/xtask/src/e2e/, holds the smoke so far) (the window driver itself is src-gpui/xtask/src/gpui_control/): controller.js (launcher of the Rust daemon), gpui-e2e.js (test:e2e:gpui), scenarios/, seed.js, session-files.js, specs/ (testing.md "GPUI window driver and session test")
packaging/               Flatpak (generate.py, vendor_git.py, install.sh), AppImage and native (linux/: desktop entry, icons/, notices.py), tests/
scripts/                 lock-sources.py, font instance generator, privacy tooling
docs/                    owning documentation per subsystem (see index below)
  adr/                   Architecture Decision Records (NNNN-title.md, template.md)
```

## Architecture invariants (summary; details load from `.claude/rules/`)

- Dependency direction: `media_tagger_gpui` → `media_tagger_client` → `media_tagger_core`. The client has no GUI dependency and reaches the core only through its `Backend` port (`backend/core_backend.rs`); the adapter reaches the core only in `boot.rs` and never `db::`, lock helpers, `Connection` or `admit`. `architecture_boundaries` of the core enforces it.
- `AppRuntime` owns the models for the app's whole lifetime. Never block the UI thread on a backend call: a model's runner calls the port on the executor and the reply comes back through the model's inbox.
- Models publish state only after the backend succeeds, using the backend's canonical result; a late reply is dropped by its request or generation token.
- Lock order is maintenance gate → `scan_lock` → exclusive `thumb_lock`, always through the helpers in `app/locks.rs`. Locks are taken inside the blocking task and never held across a wait on another task.
- A write that changes query results bumps the library revision in the same SQLite transaction.
- Schema changes go through the idempotent `init_schema`; there is no migration runner.

## Architecture Decision Records

From now on, significant decisions are recorded as ADRs in `docs/adr/`, in the same change that introduces them. The criteria, numbering, and lifecycle are in `docs/adr/README.md`; start from `docs/adr/template.md`. In short: write one for changes to architecture invariants, schema or query semantics, non-additive IPC contract changes, significant dependencies, data safety, profiles/packaging/security, or a deliberately rejected alternative. Accepted ADRs are not rewritten; a new ADR supersedes the old one. The owning `docs/` page is still updated in the same change, and the ADR is added to the index in `docs/adr/README.md`.

## Commands

```bash
bun install --frozen-lockfile     # Biome only
cargo xtask help                  # the commands ported to Rust so far (same names; bun run <name> forwards to them; ADR 0082)
bun run gpui:dev                  # the application on its dev profile ("Tagrove GPUI Dev")
bun run build:release             # release binary for com.example.mediatagger (the user's library) in src-gpui/target/release
bun run gpui:build:e2e            # E2E-profile binary in src-gpui/target-e2e (guards identifier and target dir); --release for a measurement build
bun run gpui:fonts                # rebuild the static font instances in assets/fonts/ (needs fontTools 4.67.0; setup-and-build.md)
bun run gpui:fonts:check          # instances match instances.json and the sources; part of test:gpui-tools
bun run lint                      # biome lint .
bun run format:check              # check only; there is no format-write script
bun run rust:fmt && bun run rust:clippy   # the whole workspace; clippy runs with -D warnings
bun run lock:sources              # every package of src-gpui/Cargo.lock comes from a reviewed source
bun run quality                   # locales, lint, format, rustfmt, clippy, lock sources, audit, script/driver/packaging/privacy tests (no Rust tests besides xtask's, through test:tools)
bun run test:all                  # quality, then test:rust and test:e2e:gpui (display-bound)

# Rust tests (nextest; test:*, rust:check and gpui:dev link with mold when it is on PATH, TAGROVE_LINKER=default opts out)
bun run test:rust                 # the whole workspace in one nextest run
cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p <crate> -E 'test(<name>)'   # one test; cargo test below is the fallback
bun run test:backend              # media_tagger_core: unit tests and the integration binary `core` (one module per former target)
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core --test core backend_integration::<name>
cargo tree --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core -e normal    # must list no gpui/wgpu/tauri/gtk/webkit/libmpv
bun run test:client               # media_tagger_client (no GUI stack)
bun run test:gpui                 # media_tagger_gpui: unit tests + the test binaries gallery, lightbox, views, process and large_picture_memory: the window tests of every screen area (`*_window`, `*_ported`, controls, overlays, gallery, text input, tooltips, scrollbars, fonts, large_pictures, lightbox_render, control; TestAppContext, headless renderer) + scenario + startup (guards, profiles, the Tauri library opened unchanged, binary exit); targets listed in testing.md "Package scripts"
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui <name>
cargo tree --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client -e normal  # must list no gpui/wgpu/blade/tauri/gtk/webkit/libmpv
# ignored diagnostics: add -- --ignored --nocapture --test-threads=1
# measurements, not checks (ignored; built only with --features measure; run alone, release mode, TMPDIR on a disk-backed file system)
TMPDIR=/var/tmp cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui --features measure --test measure million -- --ignored --nocapture
cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui --test large_picture_memory -- --ignored --nocapture
cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui --features measure --test gallery frame_and_raster_time_on_the_headless_renderer -- --ignored --nocapture
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui --features measure --test measure video_mpv -- --ignored --nocapture --test-threads=1   # the real libmpv (needs ffmpeg)
bun run test:tools && bun run test:gpui-tools && bun run test:e2e-tools && bun run test:packaging && bun run audit:rust

# Mutation testing (on demand; cargo-mutants inside a bubblewrap sandbox, core and client only; testing.md "Mutation testing")
cargo xtask mutants:install       # once: cargo-mutants into src-gpui/target-mutants/tools, built in the sandbox
cargo xtask mutants               # mutants in lines changed against merge-base(main); --all, --crate core|client, --file <glob>, --shard k/n, --list

# Window driver (display-bound and serial; needs Xvfb, xauth, xprop, ImageMagick, ffmpeg, xdotool; testing.md "GPUI window driver and session test")
bun run gpui:control start [--scenario <id>]   # E2E binary on a private Xvfb; prints READY with the session ID
bun run gpui:control scenario|restart|screenshot|doctor|logs|stop <session>
bun run gpui:control move|click|dblclick|modclick|press|release|drag|wheel|keys|type <session> ...   # xdotool input; answers once the app is idle; click/drag take @name targets
bun run gpui:control halt|locate|dialog|db <session> ...   # halt: stop the app, keep the profile; db "<sql>" then reads media.db read-only; locate <name>; dialog cancel|<path>
bun run gpui:control probe|wait <session> ...   # state probe; wait idle or for a fact
bun run test:e2e:gpui             # specs through the real window (one gpui:control session); -- --tier core|video|scale|all, -- --spec <name>, -- --list
cargo xtask test:e2e:gpui --spec smoke   # the Rust runner (same options); holds the smoke alone until stage 6b of the plan tooling-in-rust
cargo xtask measure fingerprint|frames|memory ...   # read-only tools of a measurement session (gpui:control start --release --frame-log)

# Packages (Docker; testing.md "Manual checks on a real desktop")
./scripts/build-linux-docker.sh --format flatpak|appimage|native

bun run privacy:check && bun run test:privacy   # the only checks CI runs
bun run locale:check              # offline locale validation
```

## Profiles

| Profile | Identifier | Window title | Build |
| --- | --- | --- | --- |
| Release | `com.example.mediatagger` | Tagrove | `bun run build:release` and the packages; Cargo release profile only |
| Published Flatpak | `appId` of `packaging/flatpak/publisher.json` | Tagrove | `packaging/flatpak/generate.py --publication`; Cargo release profile only |
| GPUI dev | `com.example.mediatagger.gpui.dev` | Tagrove GPUI Dev | default of `build.rs` (`bun run gpui:dev`) |
| GPUI E2E | `com.example.mediatagger.gpui.e2e` | Tagrove GPUI E2E | `bun run gpui:build:e2e` (target `src-gpui/target-e2e`) |

The release profile opens the library the Tauri release used, without a migration (ADR 0059). Each profile's data lives in `${XDG_DATA_HOME:-~/.local/share}/<identifier>/`: `media.db`, `thumbs/`, `ui-preferences.json` and `instance.lock`. The lock is per profile. The Tauri identifiers `.dev` and `.e2e` are refused.

## Code intelligence (LSP)

rust-analyzer runs as an LSP server for this repository. Use the `LSP` tool (from a REPL script: `tools.LSP({operation, filePath, line, character})`, 1-based) for Rust navigation instead of grep where it fits: `goToDefinition` and `hover` for types and signatures, `findReferences` before changing a signature, field or variant so every caller changes in the same edit, `workspaceSymbol` to locate a type, `goToImplementation` for trait implementations (the `Backend` port and its fakes), `incomingCalls` to trace who reaches a function. This holds for subagents and workflow agents too (implementers, fixers, reviewers, verifiers). Diagnostics after edits are a hint; `cargo check --locked` / clippy stay the authority.

## Verification

Use the lowest test layer that proves the behavior (matrix in [testing.md](docs/development/testing.md#choosing-the-test-level)):

- Rust helper, SQL, or scan/thumbnail/backup code → core unit test;
- workflows that cross core modules → a module of the core's integration binary (`tests/core/backend_integration.rs`);
- a use case the interface calls → a port test in `backend/core_tests.rs` of the client;
- a model and the order of its replies → client test with `FakeBackend` and `ManualExecutor`;
- a view, keys, focus, layout → window test of the adapter;
- what only a real window shows → `bun run test:e2e:gpui` or a `gpui:control` session;
- destructive filesystem flows → core edge cases on fresh temporary roots, then a session on a disposable profile.

If you change UI copy or accessible names, update the window tests, the driver's steps and the `verify-mediatagger` recipes in the same change. For docs-only changes, check links and commands and run `git diff --check`. Always report what ran and what remains unverified.

## Skills

- `/verify-mediatagger`: launch and drive the real GPUI E2E build on a private Xvfb display (`cargo xtask gpui:control`: input, screenshots, state probe, logs) using disposable media. Use it to see a UI change working.
- `/review-changes [base|A..B|path] [--staged] [--save] [--mutants]`: the default review for ordinary review requests. It is read-only (no edits, builds or tests); `--mutants` adds the sandboxed mutation pass over the changed core and client lines and reports verified survivors as "Untested by mutation" (ADR 0074). By default it reviews the branch against `merge-base(main)` plus uncommitted work. It picks specialist lenses from `.claude/agents/` by path (`review-rust` for the core, the port adapter, `boot.rs` and `video/`; `review-gpui` for the client and the adapter; `review-tooling` for `e2e/`, `scripts/` and `packaging/`; `review-performance` for hot paths; `review-conventions` always; `review-stability` on demand), and each finding gets an independent `review-verifier`. Results go to the terminal; `--save` also writes them to `raports/`. The shared bar and finding format are in `.claude/skills/review-changes/references/signal-bar.md`, and the seeded-defect evals are in its `evals/`.
- `/audit --dataset <path>`: the whole-project audit, run end to end without user input (single stages `init`, `static`, `static-verify`, `qa-prep`, `qa-run [S1-S4]`, `qa-verify`, `report`, `status` remain for debugging; it stops only when a dataset guard halts the run). Static finders with exactly one refuter and one judge per finding, then a real-app QA click-through on a sandboxed reflink copy of a large dataset. The QA stages still drive the removed Tauri build through `app:control` and are unavailable until they move to `gpui:control`. Each stage runs one saved workflow in `.claude/workflows/audit-*.js`, and a hook smoke gates the QA stages; results go to the ignored `docs/review/<run>/`. Run it only when the user invokes it, and never write the dataset path into tracked files. Process: `docs/development/audit/README.md`.
- `/deep-review [scope]`: an evidence-based, saved audit using the same specialists. It requires two lenses per area and an independent verifier per finding, runs the mutation pass on core and client Rust by default (`--no-mutants`), may run tests and E2E as proof, and writes validated records (schema 2) to the ignored `raports/`. Run it only when the user explicitly asks for it.

## Documentation index

Read only the pages relevant to the task. For work that crosses subsystems, also read the contract sections the primary page links to; for example, a restore change needs data safety, database, settings operations, and testing. When you open files under the matching paths, the path-scoped rules in `.claude/rules/` load a short summary and point back here.

| Topic | Page |
| --- | --- |
| Architecture, startup order, module boundaries, the Backend port, profiles, app-data isolation, locking, security surface, naming | `docs/architecture/system-overview.md` |
| Architecture decisions: why things are the way they are, rejected alternatives, when to write an ADR | `docs/adr/README.md` |
| The interface: composition of the two crates, state ownership, rules for a view, traps of the pinned GPUI, keyboard and focus, differences recorded against Tauri, million-result measurement | `docs/frontend/gpui-architecture.md` |
| SQLite schema, migrations, pooling, derived fields, query semantics, ordering, library revisions | `docs/subsystems/database.md` |
| Scan roots, discovery, fingerprints, incremental indexing, partial scans, cleanup | `docs/subsystems/scanning-and-indexing.md` |
| Query sessions, page cache, summary/details boundary, virtual gallery, invalidation | `docs/subsystems/library-query-and-gallery.md` |
| Thumbnail identity, rendering, ffmpeg discovery, scheduler, cleanup | `docs/subsystems/thumbnails.md` |
| Search grammar, tag discovery, tag list, bulk selection, tag mutations, favorites, media groups | `docs/subsystems/search-tags-and-media-groups.md` |
| Lightbox selection/details, navigation, editing, deletion, image controls, video, fullscreen, keys | `docs/subsystems/lightbox.md` |
| Settings controllers, operation runner, progress, scan/thumbnail actions, duplicates, confirmations | `docs/subsystems/settings-operations.md` |
| Destructive FS/DB operations, duplicates, CSV, backup format, restore staging, rollback | `docs/subsystems/data-safety-and-portability.md` |
| Setup, dependencies, profiles, builds, the pinned Zed commit, diagnostics | `docs/development/setup-and-build.md` |
| Test layers, commands, fixtures, the window driver, manual checks on a real desktop, troubleshooting | `docs/development/testing.md` |
| Staged multi-agent audit: stages, roles and models, QA safety, scenario catalog | `docs/development/audit/README.md` |
| Languages, locale key/placeholder invariants, adding translations | `docs/development/localization.md` |
| Flatpak/AppImage/native packaging of the GPUI binary, licences, data continuity | `docs/development/linux-packaging.md` |
