# 0063: The GPUI E2E control surface reports more facts, locates named targets, and answers file dialogs from a queue in the E2E build

- Status: Accepted; its `e2e/gpui/gpui-control.js` is `cargo xtask gpui:control` (`src-gpui/xtask/src/gpui_control/`) since [0082](0082-developer-tooling-in-rust-cargo-xtask.md) (plan tooling-in-rust, stage 5b), with the same session environment and dialog guards
- Date: 2026-11-29
- Areas: E2E control surface, window driver, settings, security surface
- Related: [testing](../development/testing.md#gpui-window-driver-and-session-test) ("State probe", "File and folder dialogs"), [ADR 0053](0053-gpui-e2e-control-surface-on-standard-streams-and-input-through-the-private-display.md), [ADR 0054](0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md), E2E coverage plan (removed, in git history) ("Driver, probe and control surface")

## Context

The removed Tauri WDIO suite asserted on the DOM: the chips of the lightbox, the dock's draft, the status line of a settings operation, which dialog was open. The GPUI window has no DOM, and the snapshot of ADR 0053 tells only the coarse state (the view, the result count, the selection count, the open dialogs of the models). The specs that bring the real-window coverage back (the E2E coverage plan, decision c) need to read what the window shows after an input, without screenshots.

Two more gaps:

- **Where to click.** A spec gives the driver pixels. Every pixel is a guess that breaks with a layout change, and nothing tells the driver where an element is drawn.
- **File dialogs.** The settings page's pickers (add a folder, CSV export and import, backup and restore) open the desktop portal's dialog through GPUI (`prompt_for_paths`, `prompt_for_new_path`, ADR 0054). On the session's private display there is no portal (the session points D-Bus at a socket that does not exist), so the dialog fails, and even with one, no XTEST input can be relied on to drive a dialog of another process. The flows behind those pickers (IMPEX-1, RESTORE-1) are covered only at the client layer.

ADR 0053 made the surface read-only: a request cannot click, type or change a model.

## Options considered

1. **Facts.** (a) Screenshots and pixel comparison: brittle across fonts and renderers, and Xvfb renders with llvmpipe. (b) GPUI's test-support inspector in the E2E binary: changes the shipped code path and the binary's dependencies. (c) **More facts in the snapshot (chosen):** read where the models and views already keep them, named by locale key rather than translated text, additive to protocol version 1.
2. **Locating targets.** (a) Fixed pixel tables in the specs: what the specs have to do today. (b) GPUI test-support's `debug_bounds` in the E2E binary: rejected for the reason above. (c) **An E2E-only registry the views fill during prepaint for an allowlist of names (chosen).**
3. **File dialogs.** (a) A portal stand-in on the session's bus: a D-Bus service of our own in the harness, and a different path from the real one all the same. (b) Inject paths through an environment variable read at start: fixed for the whole launch, cannot answer a second dialog differently, cannot cancel. (c) **A control request that queues the answer of the next dialog, restricted to the session's scratch root (chosen).**

## Decision

**Snapshot facts** (`media_tagger_client::probe`, wired in `media_tagger_gpui::control::facts`; protocol stays version 1, every member is additive):

- `lightbox.asset {tags, favorite, group {key, order} | null}` from the model's published state; `lightbox.panel {open, drawer}`, `lightbox.zoom {factor, panX, panY}` (pictures only), `lightbox.confirm {open, typedOk}` and `lightbox.video.speedMenu` from the view's session.
- `search.kind` (the draft's media kind) and `search.applied` (the applied descriptor).
- `dock {tab, tagDraft, groupKey, board}` with the order board's file names; `selection.rectangle`.
- `notices [{source, level, key}]` by locale key, the models' then the views'.
- `operation {name, running, processed, total, summaryKey, errorKey}`: the settings operation that runs, or the one that ran last (`Settings::last_operation`, `StatusMessage::summary_key` and `error_key`).
- `settings.roots [{name, autoScan}]`, a name relative to the session's scratch root or the root's last component: a snapshot never carries an absolute path.
- `dialogs` also lists `restore-confirm` (model), `order-modal`, `delete-asset`, `missing-source` and `recovery` (views).
- `dialogAnswers`: the queued dialog answers that still wait.

**`locate <name>`:**

- The allowlist is `media_tagger_client::probe::Target`: `tile:<index>` (the gallery tile of a result index), `search-field`, `settings-button`, `bulk-toggle`, `theme-card:<id>` (the theme's stored name), `language-field`, `settings-nav:<section>` (the section's id), `button:<i18n-key>` (the locale key of the button's label), `field:<id>` (a text field without a label key of its own, such as a tag editor's field) and `timeline-rail`. `Target::parse` takes exactly these names (a decimal index without leading zeros, an id of lowercase letters, digits and dashes, a key of letters, digits, `.`, `-` and `_`, at most 160 bytes) and `Target::name` writes them.
- A view names an element with one call around it, last in its builder chain: `control::hooks::target(Target::…, element)`. In a build without the surface the function hands the element back as it is, so the element tree, the layout and the cost are those without the call. In the E2E build (and the adapter's unit tests) it wraps the element in one that returns the child's own layout node and, in prepaint, notes the child's bounds cut to the content mask (what scrollers and clips let show), in window pixels (logical pixels times the window's scale), under the name; then it prepaints and paints the child. The notes (`control::state`) are forgotten when the next frame starts; a target drawn twice in one frame at different places is ambiguous.
- `{"id":N,"request":"locate","name":"search-field"}` is answered at once from the last frame: `{"id":N,"ok":true,"name":…,"bounds":{"x","y","width","height"}}` (rounded to hundredths), or `ok: false` when the last frame did not draw the target where it can be seen, or drew it in two places. Like `probe`, it reads and changes nothing.
- The driver: `locate <session> <name>`, and `@<name>` in place of an `<x> <y>` pair in `move`, `click`, `dblclick` and `drag` (`drag @a @b`, or one endpoint named and one in pixels). The controller locates each name before the input and aims at the middle of the bounds, clamped to the window. A target is located, not hit-tested: what is drawn over it (a dialog) still takes the input.
- Named so far: the tiles, the search field, the settings button, the bulk toggle, the theme cards, the language field, the settings navigation links, the timeline rail, and the buttons `settings.scan.chooseFolder`, `settings.scan.rescanAll`, `settings.scan.renderAllThumbnails`, `settings.danger.clearLibrary`, `settings.duplicates.start`, the import/export section's four actions, and the confirmations' `common.remove`/`common.cancel` (remove a folder) and `common.yes`/`common.no` (clear the library). A spec that needs another button adds one call in its view.

**`halt <session>`** (a driver command, no request of the surface): it stops the application alone and keeps the display, the scratch root, the profile and the media, and sets the manifest's `appPid` to `null`. `e2e/gpui/session-files.js` `readDb` refuses while the manifest's process lives and after `stop` (which removes the scratch root), so a spec reads `media.db` between `halt` and `restart`; the runner's step context has `halt()` beside `restart()`.

**File-dialog answers:**

- A request `{"id":N,"request":"dialog","paths":[...]}` (1 to 8 absolute paths) or `{"id":N,"request":"dialog","cancel":true}` queues the answer of the next folder or file picker; the answer is `{"id":N,"ok":true,"queued":n}`. At most 4 answers wait; a request line may be 4,096 bytes.
- The allowed root comes from the environment variable `MEDIATAGGER_E2E_DIALOG_ROOT`, which `e2e/gpui/gpui-control.js` sets to the session's scratch root (`sessionEnvironment`). Without it every `dialog` request is refused. A path is refused unless it is absolute, has no `.` or `..` segment, and lies strictly inside the resolved root once its existing part is resolved, so a link inside the root cannot lead out (`control::dialogs`). The driver's `dialog` command takes paths relative to the scratch root and makes them absolute there; the application checks again.
- `Runtime::open_folder_picker` and `Runtime::open_path_dialog` ask `control::hooks::dialog_answer()` first; a queued answer is handed to the settings model on a turn of its own, as the dialog's would be, and the platform dialog does not open. A picker that takes one path takes the first. The hook returns `None` in every build but the E2E profile's, where it is compiled under `e2e_profile` like the rest of the surface.
- This is the one exception to ADR 0053's read-only surface. It changes only the answer of a dialog the user's own input opened, never starts an operation, and only with paths in the session's disposable scratch root.

## Consequences

- Specs can assert on what the window shows by key and name instead of pixels and text, and survive a language switch. A new fact still changes `probe.rs`, the "State probe" table and `a_snapshot_has_the_documented_members` together.
- IMPEX-1 and RESTORE-1 can run through the real window once their specs are written; the real portal dialog stays covered only on a real desktop (testing.md, "Manual checks on a real desktop").
- The E2E build's dialogs behave differently from a release build's while answers are queued; with none queued they behave the same. The dev and release builds do not contain the queue.
- Snapshots and their evidence carry no absolute paths of the user: scan roots are named relative to the scratch root.
- Tests: `probe` unit tests in the client (the grammar of `dialog`, root names, the pinned member names, the model facts of a refused submit and a running operation); `control::dialogs` and `control::surface` unit tests in the adapter (path checks, the queue, a folder picker answered from the queue without a platform dialog, the lightbox's facts); the driver's `gpui-control-support.test.js` and `gpui-input.test.js`.
- `locate` is tested in the client's `probe` unit tests (the allowlist both ways, the answer line), the adapter's `control::state` (forgotten by the next frame, ambiguous in two places) and `control::surface` (bounds of the search field and the tiles on the main window, refusals), and the driver's `gpui-input.test.js` (names, `@name` expansion and arity, the middle of a target, the `locate` request).
- Rejected for `halt`: reading `media.db` beside the running application (the WAL is the application's; a read must see only what it left behind), and a `stop` that keeps the scratch root (`stop` ends the session and releases the lock, and a stopped session's root is not the session's any more).
