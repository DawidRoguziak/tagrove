# 0054: The GPUI file dialogs keep the pinned GPUI's titles and no filter, and the client keeps the Tauri titles and filters for a later GPUI

- Status: Accepted
- Date: 2026-11-28
- Areas: GPUI port, settings, security surface
- Related: [settings operations](../subsystems/settings-operations.md#gpui-port-settings), [GPUI interface](../frontend/gpui-architecture.md#traps-of-the-pinned-gpui), [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md), [ADR 0052](0052-gpui-about-links-open-through-an-opener-that-answers.md) (decided in the same change), [GPUI port plan](../plans/gpui-port/README.md) (notes of E22)

## Context

The Tauri dialogs of the settings page carry a title each and a `CSV` or `ZIP` filter (`createScanSettings.ts`, `createImportExportSettings.ts`): "Select media folder", "Export tags CSV" and "Import tags CSV" with `*.csv`, "Export DB backup archive" and "Select DB backup archive" with `*.zip`, and "Choose folder: <root>" for a root of a backup. The client model of the GPUI interface already asks for them (`FolderPickerRequest::title_key`, `PathDialogRequest`).

The pinned GPUI cannot carry them. `PathPromptOptions` has `files`, `directories`, `multiple` and `prompt` (`crates/gpui/src/platform.rs`, lines 2963 to 2972); `prompt_for_paths` sets the title to "Open Folder" or "Open File", gives `prompt` to the portal as the label of the accept button and names no filter (`crates/gpui_linux/src/linux/platform.rs`, lines 831 to 846); `prompt_for_new_path` takes a directory and a suggested name and sets the title "Save File" (lines 879 to 908). `src-gpui/Cargo.lock` holds `ashpd` 0.13.5, used by `gpui_linux`.

This record is the part of the settings work that is expected to change: with a GPUI whose `PathPromptOptions` takes a title and filters, or with a decision to carry a portal call of our own.

## Options considered

1. **Give the title as `prompt`.** It would label the accept button, where the Tauri dialog keeps the toolkit's label, and still set no title.
2. **Call the portal with `ashpd` from the adapter.** The request itself is short, but the dialog must be given its parent window. GPUI finds it inside the platform (`window_identifier` of the X11 and Wayland clients); from outside it takes the raw window handle and, on Wayland, an `unsafe` export of the surface (`WindowIdentifier::from_wayland_raw`). It adds three dependency edges (`ashpd`, `raw-window-handle`, `url`), a D-Bus surface of our own, and a second code path, because the tests answer dialogs through GPUI's test platform; the real path could then be exercised by no test and, on a private display, by no run.
3. **Keep GPUI's dialogs and document the limit (chosen).**

## Decision

- The adapter passes `files`, `directories` and `multiple`, leaves `prompt` empty and makes no portal call of its own (`Runtime::open_folder_picker`, `Runtime::open_path_dialog`).
- The titles and filters stay in the client's requests, where a later GPUI can take them.
- While a dialog is open, the section's status line says what it is for; for the folders of a restore it reads "Choose folder: <root>", which the Tauri page puts into the dialog's title.

## Consequences

- A GPUI file dialog is titled "Open Folder", "Open File" or "Save File" in English and lists every file.
- This ends with a GPUI whose `PathPromptOptions` takes a title and filters, or with a decision to carry a portal call of our own; either needs a look at the dialogs on a real desktop, which no run on a private display gives. A new record then supersedes this one.
- No dependency and no D-Bus call of our own are added.
- Tests: the requests with their titles and filters in `tests/settings_data.rs` and `tests/settings_ported.rs` of the client; `tests/settings_ported.rs`, `tests/settings_data_ported.rs` and `tests/settings_data_window.rs` of the adapter answer the dialogs through GPUI's test platform ([testing](../development/testing.md#gpui-workspace)).
