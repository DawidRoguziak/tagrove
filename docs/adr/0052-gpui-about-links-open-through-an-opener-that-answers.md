# 0052: The GPUI About section opens links through an injectable opener that answers, and shows an address it could not open in a read-only field

- Status: Accepted
- Date: 2026-11-28
- Areas: GPUI port, settings, text field, dependencies, security surface
- Related: [settings operations](../subsystems/settings-operations.md#gpui-port-settings), [GPUI interface](../frontend/gpui-architecture.md#parity-with-the-tauri-interface), [frontend conventions](../frontend/architecture-and-ui-conventions.md#gpui-port-the-text-field), [testing](../development/testing.md#gpui-workspace), [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md), [ADR 0038](0038-gpui-text-field-own-element-and-key-context.md), [ADR 0054](0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md) and [ADR 0055](0055-gpui-local-time-of-an-export-name-read-in-process-with-chrono.md) (decided in the same change and recorded apart), [GPUI port plan](../plans/gpui-port/README.md) (notes of E22)

## Context

A link of the About section that cannot be opened was handed over as an open difference between the settings page of the GPUI interface and the Tauri page.

`AboutSection.tsx` awaits `openUrl` of the Tauri opener plugin, disables both buttons meanwhile and, when the call rejects, shows `settings.about.openError` with the address in a read-only `input` named `settings.about.linkAddress`. The plugin calls `open::that_detached` (`tauri-plugin-opener` 2.5.5, `src/open.rs`), which starts the first of `xdg-open`, `gio open`, `gnome-open` and `kde-open` it can and fails when it can start none; the capability allows only the repository and its subpages. The GPUI page called `App::open_url`, which answers nothing: `crates/gpui_linux/src/linux/platform.rs` of the pinned commit, lines 811 to 813 (the call), 1182 to 1203 (the launchers, their failures written to the log) and 1206 to 1238 (the portal as a second try, its failure written to the log). The GPUI text field had no read-only state.

`src-gpui/Cargo.lock` already holds `open` 5.3.2 (used by `gpui_linux`).

## Options considered

1. **Keep `App::open_url` and show nothing.** No failure is ever known.
2. **Call `open::that_detached` through an opener the composition installs (chosen).** The same call as the Tauri plugin, so the same failure. Loses what GPUI adds around the same launchers: the wait for the launcher's exit status, the portal as a second try, and the activation token on Wayland; the Tauri interface has none of them either.
3. **Call the launchers and the portal ourselves, as GPUI does, and report.** More than the reference does, with a D-Bus call of our own.

## Decision

- **Links.** `media_tagger_gpui::opener` holds the `UrlOpener` port, the `SystemOpener` (`open::that_detached`) and the installed opener as a GPUI global. `window::run_until_closed` installs the system opener; nothing else does, so a test starts no launcher, and a page without an opener treats a link as not opened. `SystemOpener` hands over `https` addresses only. The state of `openLink` is `media_tagger_client::settings::about::LinkOpening`; the page asks the opener on a background thread, disables both buttons until the answer, and shows the message and the address as the Solid section does. The request is detached from the page, so a link clicked just before the page is left is still opened.
- **Read-only field.** `LineEditor::set_read_only` and `TextInput::set_read_only`: the selection, the focus and the copy of a field, and no change of the text from keys, the clipboard, the primary selection, an input method or assistive technology; a cut takes and copies nothing; no caret is drawn (WebKit paints a caret only where the selection can be edited); AccessKit is told `read_only` and offered the selection action alone.
- **Dependency.** `media_tagger_gpui` names `open` 5.3.2. `src-gpui/Cargo.lock` gains this edge and no package; `src-tauri/Cargo.lock` is untouched.

## Consequences

- The adapter starts a process for a link itself now (through `open`), where GPUI did before. What is started is a launcher found on `PATH` with one argument, an `https` address that comes from `packaging/flatpak/publisher.json` at build time; `opener::tests` hold both. The launcher inherits the environment of the application's process, as the Tauri plugin's does: a stale `WAYLAND_DISPLAY` or `DISPLAY` the application was started with reaches the launcher unchanged.
- `open::that_detached` forks twice and does not wait for the first child, so every link that is opened leaves one exited child of the application until the application ends, as the Tauri interface does with the same call.
- A launcher that starts and then finds no browser is a success for both interfaces: neither waits for it. On Wayland the browser gets no activation token from the GPUI interface any more, as it gets none from the Tauri interface.
- Not observed in the running Tauri application, only read from sources: the fallback of the About section (it needs a system without a launcher), and that a read-only field draws no caret and that a cut on it copies nothing.
- `media_tagger_client` gains no dependency. `bun run gpui:lock-parity` and `bun run audit:gpui` pass.
- Tests: `settings::about` and `text` of the client; `opener` unit tests, `tests/settings_ported.rs` and `tests/text_input.rs` of the adapter ([testing](../development/testing.md#gpui-workspace)).
