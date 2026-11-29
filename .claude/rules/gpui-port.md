---
paths:
  - "docs/plans/gpui-port/**"
  - ".claude/workflows/gpui-port-epic.js"
  - ".claude/skills/gpui-port/**"
  - "src-gpui/Cargo.toml"
  - "src-gpui/crates/media_tagger_client/**"
  - "src-gpui/crates/media_tagger_gpui/**"
  - "scripts/gpui-build-e2e.mjs"
  - "scripts/gpui-font-instances.py"
  - "scripts/test_gpui_font_instances.py"
  - "scripts/lock-sources.py"
  - "scripts/build-release.mjs"
  - "e2e/gpui/**"
---

# GPUI port

Read `docs/plans/gpui-port/README.md` (decisions D1 to D15, agent rules, epic flow). For work on the interface itself (composition, state ownership, rules for a view, traps of the pinned GPUI, keyboard and focus, known differences from Tauri) start from `docs/frontend/gpui-architecture.md`.

- The port ended with the cutover (epic E22): the GPUI binary is the application, and the Tauri application, its Solid frontend and the comparison harness are gone (ADR 0059–0061). `bun run test:all` stays green.
- `src-gpui/` is the one Cargo workspace (members `media_tagger_core`, `media_tagger_client`, `media_tagger_gpui`; one `Cargo.lock`; ADR 0060).
- GPUI comes only from the `zed-industries/zed` repository at one pinned `rev` (decision D1). No `gpui-pre`, no `gpui-component`.
- Dependency direction: `media_tagger_gpui` → `media_tagger_client` → `media_tagger_core`. The client crate has no GUI dependency and reaches the core only through its `Backend` port.
- The `Backend` port (`media_tagger_client/src/backend.rs`, ADR 0037) is synchronous: no async and no tokio. A model never calls it on its own thread; its runner calls it on the `Executor` (`Dispatch::call`) and the reply comes back through the model's inbox. A new command for the GPUI interface needs a port method, a `CoreBackend` implementation, a line in the `fake_backend!` macro and a test in `backend/core_tests.rs`. `FakeBackend`, `ManualExecutor` and `TempCore` sit behind the feature `test-support`, which no normal build enables.
- `docs/plans/gpui-port/epics.json` is the source of truth for epics. Change statuses only with `port_state.py set-status`, and run `port_state.py validate` and `render` after editing the manifest.
- The workflow `gpui-port-epic` never commits and never names a model: roles come from `.claude/skills/gpui-port/references/models.json`. Agents that write run one at a time; no worktrees.
- Long or display-bound commands go through `.claude/skills/gpui-port/scripts/job.py`. Check commands must pass `command_problem` in `port_state.py` (cargo with `--locked`, no shell syntax, no `test:all`).
- Window driver (`e2e/gpui/`): `bun run gpui:control` and `bun run test:e2e:gpui` are display-bound and serial; never start one while `artifacts/gpui-control/active.lock` exists, and never delete that lock. `bun run test:e2e-tools` needs no display.
- A scenario lives in three places that tests keep in step: `e2e/gpui/scenarios/<id>.js`, `SCENARIOS` in `media_tagger_client/src/scenario.rs`, and `scenarios` in `epics.json`. `media_tagger_gpui --scenario <id>` is accepted by the E2E profile only. Details: `docs/development/testing.md` ("Scenarios").
- Run state lives in the ignored `docs/review/gpui-port/`. Tracked notes and reports carry no private paths.
- Cargo commands take `--manifest-path src-gpui/Cargo.toml --locked`. `src-gpui/Cargo.lock` changes only with an intended dependency change; `bun run lock:sources` keeps it to reviewed sources. A Zed rev bump follows `docs/development/setup-and-build.md` ("Updating the pinned Zed commit").
- Profiles (`src-gpui/crates/media_tagger_gpui/src/profile.rs`, rule in `src/identity.rs`, baked in by `build.rs`): `.gpui.dev` and `.gpui.e2e` in every build; the release identifier `com.example.mediatagger` and the publisher's `appId` only in a release build (ADR 0059). Never add the Tauri identifiers `.dev` or `.e2e`.
- Layer rules are enforced by `src-gpui/crates/media_tagger_core/tests/architecture_boundaries.rs`: the client imports `media_tagger_core::{models, error}` only, outside `backend/core_backend.rs`; the adapter reaches the core only in `boot.rs` and never `db::`, lock helpers, `Connection` or `admit`. Architecture and tests: `docs/architecture/system-overview.md` ("GPUI port"), `docs/development/testing.md` ("GPUI workspace"), ADR 0036, ADR 0037.
- An element of our own reads the text style (`window.text_style()`, `window.line_height()`) in `request_layout` or `prepaint` and keeps the value; it never reads it in `paint`. A `deferred(...)` subtree (every dialog, the lightbox, a suggestion list) is painted with the window's defaults, not the text styles of its ancestors (`ui/text_input.rs`, `PrepaintState::line_height`). The other traps: `docs/frontend/gpui-architecture.md` ("Traps of the pinned GPUI").
- Tooltips: set with `Button::tooltip` or `TooltipExt::text_tooltip(text, cx)` only, never GPUI's own `.tooltip(..)`. `media_tagger_client::controls::TOOLTIP_SITES` is the inventory of the Solid `title` attributes frozen at the cutover; the adapter checks every listed site against its views. The primitive cancels a tooltip on a press and on a lone modifier, which GPUI does not, and keeps the element's title in element state through a zero-room child: the element must take children, a tooltip never holds a text of its own, and a titled element is never itself a scroller and never relies on child indexes (`track_scroll`, `on_children_prepainted`). A button with a tooltip inside a titled element takes `owns_pointer(true)`.
- Scrollers: every scroller besides the gallery attaches `ui::scrollbar` (ADR 0049); an absolute overlay inside a scroller takes no inset (GPUI counts it in the content size).
- Off the UI thread: a decode on the background executor goes through `media::guarded` (a background panic ends the app through the awaiting task). A texture drawn larger than its pixels needs a border of its own edge pixels (shared atlas pages, ADR 0050).
- Links are opened through `media_tagger_gpui::opener`, never `App::open_url` (which reports nothing); a test that clicks a link installs its own opener (ADR 0052).
- E2E control surface (ADR 0053): a view timer that completes an interaction calls `control::hooks::busy_for`; a new snapshot fact changes `probe.rs`, the "State probe" table in testing.md and the pinning test `a_snapshot_has_the_documented_members` together.
- Window tests: a test window starts inactive; call `window.activate_window()` before expecting focus events, a blur or a caret. A text-field owner reads `TextInput::selection_start()` (`selectionStart`), not `cursor()`.
- Focus rings: an element draws its ring when `ui::focus_visible::ring_shows` (or `is_visible`) says so, never from `window.last_input_was_keyboard()` or GPUI's `focus_visible` style, which end with every pointer move (ADR 0056; a unit test guards it).
- Known trap without a fix: a tile under the pointer when the window opens stays drawn hovered after the pointer leaves.
- Navigate Rust with the `LSP` tool (rust-analyzer: goToDefinition, findReferences, hover, goToImplementation) before grep; run findReferences before changing a signature (CLAUDE.md "Code intelligence (LSP)").
- Every glob in this rule must match a file.
- After changing the scripts or the workflow: `python3 -m unittest discover -s .claude/skills/gpui-port/scripts`.
