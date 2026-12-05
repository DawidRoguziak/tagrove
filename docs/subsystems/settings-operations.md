# Settings operations

Implementation entry points: the settings model and its operation runner (`src-gpui/crates/media_tagger_client/src/settings/model.rs`, import/export and duplicates in `settings/model/data.rs`), status lines (`settings/status.rs`), progress phases (`settings/progress.rs`), the duplicate resolver's form and validation (`settings/duplicates.rs`), file dialogs and export names (`settings/transfer.rs`), the page view (`src-gpui/crates/media_tagger_gpui/src/views/settings.rs` and `views/settings/`).

This page owns settings state, operation sequencing, progress presentation, confirmations, and cache resets. The [Backend port](../architecture/system-overview.md#the-backend-port-and-the-model-convention) owns the call shapes, [scanning](scanning-and-indexing.md) owns indexing, [thumbnails](thumbnails.md) owns rendering/cancellation, and [data safety](data-safety-and-portability.md) owns CSV/bundle validation and recovery.

## Application and view lifetimes

`media_tagger_client::settings::Settings` is embedded in the runtime (`AppRuntime::settings`) and lives as long as the application. Commands travel as `RuntimeInput::Settings` (`RuntimeInput::settings(SettingsCommand)`); backend calls are `SettingsEffect::Call`s that the runtime's runner makes on the executor, and their answers come back through the runtime's inbox as `SettingsInput::Reply`. Closing the settings page therefore preserves operations, progress, roots, duplicate results and confirmations; reopening it shows the same lock, lines and progress. The one exception is a restore waiting for its overwrite confirmation, which leaving the page gives up (see [import and export](#import-and-export-ui-orchestration)).

The page view, `media_tagger_gpui::views::settings::SettingsView`, is made anew each time the page opens. It keeps only what belongs to one opening: the scroll position, the expanded root list, the open language list, the open legal texts, the address of a link that could not be opened, and the duplicate resolver's form.

The scan roots belong to the runtime. It lists them at launch, and a settings operation hands it every canonical list it read (`SettingsEffect::Roots`). A list an operation published supersedes a launch listing that is still on its way: a launch without startup work releases the runner while that listing may still be out, and its late answer does not replace the roots of folders added meanwhile.

## Settings layout

The full-page view draws all seven sections in one scrolled container: scan settings, appearance, language, import/export, duplicates, the danger zone and About, in that order (`settings::navigation::SettingsSection::ALL`). A 240 px navigation column links to them; below a header card the page is at most 1152 px wide and centred, the navigation beside the sections (`settings::layout`, design v2 D17). Selecting a link scrolls to and focuses the section; it does not start an operation or persist a setting. A page opened by "Add first folder" highlights and scrolls to the scan section. Appearance (a mode and a palette, two radio groups; design v2 D6) and language change the theme, the palette and the language of the runtime directly and bypass the operation runner. Shared controls and dialogs follow the [GPUI interface conventions](../frontend/gpui-architecture.md).

The scan section lists the roots and offers add, remove, per-root and all-root rescan, bulk thumbnail render, retry and stop. With more than three roots (`settings::scan::COLLAPSED_ROOTS`) only the first three are shown, with a Show more button that turns into Show less; expansion belongs to the page view, so root refreshes keep it and reopening the page resets it. Collapsing only changes the visible rows.

## Exclusive operation runner

The runner serializes settings work. Its lock is a field of the model (`Settings::is_locked`): a command that starts an operation while another runs is refused in the same turn, without a backend call and without changing a status or publishing a message. Every section's normal action buttons are disabled together while it is held. This is a UI-level lock only; backend concurrency and workflow locks are described in the [system overview](../architecture/system-overview.md#in-process-locking-policy).

The lock is global, but feedback is per section. Each of the four sections with operations (`OperationSection`: scan, import/export, danger, duplicates) has a `SectionStatus` with `loading`, a message and an optional progress event. Messages are stored untranslated (`StatusMessage`: a locale key with parameters, a summary built from counts, a progress event, an error prefix with backend text) and resolved with the current language each time they are drawn, so the ready line, pending line, progress line, summary and error line all follow a language switch.

An operation:

1. is refused if another runs;
2. takes the lock, marks its section loading with its pending line and clears its progress; other sections keep their lines;
3. sets the runtime's maintenance loading unless it is one of the operations that opt out (choosing folders, saving a startup-scan switch, duplicate scans and duplicate batches);
4. for the long operations, is subscribed to the progress stream before its call is made (see [progress](#progress-events-and-message-translation));
5. waits for its folder or file dialog, its mutation barrier, its backend call, and then the refreshes its result calls for;
6. ends by showing its summary or error and releasing the lock.

After a success a failed refresh becomes the operation's error; after a failure the refreshes still run, for what may already have been committed, and the original error stays. A failure shows `<translated error prefix>: <translated backend text>`. Every backend call of a settings operation runs through `Dispatch::call`, which answers the model exactly once: a call that panics, or a task the executor dropped, comes back as that call's `WorkerFailed` error, and the operation ends on its normal failure path (error line, lock released, and for CSV import, restore and clear-library the end of the mutation barrier with the operation's reset and refreshes).

Thumbnail cancellation deliberately bypasses the runner: it must stay possible while the bulk render holds the lock (see [below](#thumbnail-bulk-actions-and-cancellation)).

## Progress events and message translation

Operations that report progress (`SettingsCall::progress`: rescans, bulk thumbnail renders, clear-library, duplicate scans, and the startup scan) are subscribed through `progress::forward` before the call is spawned; the subscription is dropped when the call returns, before its reply is sent. A section accepts only the phases of its operation (`PhaseFilter`) and only while that operation runs; progress of another operation identifier is dropped. Success is decided from the call's result alone, never from a phase.

| Operation | Accepted phases |
| --- | --- |
| Rescan one root, rescan all, startup scan | Exactly `counting`, `scanning`, `cleanup`, `scan-empty`, or `scan-skip`. |
| Render all thumbnails or retry failed thumbnails | Every phase starting with `thumbs`. |
| Clear library | Every phase starting with `library-clear`. |
| Find duplicates | Every phase starting with `duplicates-scan`. |

Known phase names are translated (`settings::progress::phase_key`) with `processed` and `total` and take precedence over the event's `message`; an accepted phase without a key of its own (for example `thumbs-warn`) shows the event's message as backend text. The progress bar is labelled `processed/total`; a zero total draws an indeterminate bar.

Backend text, in progress fallbacks and in error lines alike, goes through `translate_backend_text` of `media_tagger_client::i18n`, which the lightbox delete confirmation uses as well. It accepts, in order:

1. `i18n:<key>` translates the trimmed key with no parameters.
2. A JSON object shaped like `{"key":"translation.key","params":{"name":"value"}}` translates the key with the parameters.
3. A dotted token of letters, digits, underscore, period and hyphen is translated only when the catalogue resolves it to a different string.
4. Empty, malformed, unknown, or free-form text is shown unchanged.

Setting a new line through the model clears the section's stored progress. A Stop answer of an active render does this too, although a later accepted progress event can repopulate it before the render returns its final summary.

## Scan roots and rescanning

"Choose folder" takes the lock (without maintenance loading) and asks the adapter for the folder dialog (`Settings::take_folder_picker_request`); the adapter opens `App::prompt_for_paths` with multiple selection and answers with `SettingsInput::FoldersPicked`. A dialog that closes without an answer, or with an empty selection, counts as cancelled; the selection is deduplicated (`settings::scan::normalize_folder_selection`). The adding is one background job: the roots before, `add_scan_root` for each chosen path in order, the roots after; the added/skipped summary is derived from the two lists. Adding roots does not scan them and does not refresh the library.

Remove first stores the exact root path and opens an in-app confirmation. Cancel clears only that candidate. Confirm takes the candidate before the operation starts, then removes the root and performs the follow-ups in the [matrix](#refresh-and-reset-matrix). Opening or closing the dialog never removes a root.

Per-root rescan calls `scan_folder(path)`; Rescan all calls `rescan_all_roots`. Both show the normal or partial completion summary of the result. Discovery, cleanup and partial-scan semantics are described in [scanning and indexing](scanning-and-indexing.md).

The video tools (`get_video_tool_status`) are read once, when the runtime starts; a failed read shows both tools missing. The section warns when ffmpeg or ffprobe is unavailable. This does not measure libmpv playback and is not rechecked after installing tools.

Each root row has a **Scan on app startup** checkbox, false for existing and newly added roots. Saving uses the runner without maintenance loading; after success the runtime updates the row (`SettingsEffect::RootAutoScanSaved`). After a failure the canonical roots are listed again, which shows the saved value, before the error is shown. Enabling it takes effect at the next launch.

### Startup scan

`RuntimeInput::Start` begins the startup scan as an operation of the scan section (`Settings::begin_startup`), whether or not the page is open: the scan line shows the pending text and the scan's progress, and every other operation is refused until the scan and its refreshes have answered. The scan itself is single-flight in the backend (`Backend::scan_startup_roots`, `media_tagger_client::startup_scan`). The runtime hands its answer to the runner (`Settings::startup_scanned`), which ends the operation as a manual rescan ends: a launch without work ends at once with an empty line and refreshes nothing; a scan that found work reads the library and the roots again and then shows its summary, or, when one of those refreshes failed, the rescan error prefix with the refresh's error; a failed scan reads both again as well and keeps its own error. Nothing retries automatically.

## Thumbnail bulk actions and cancellation

Render all and Retry failed are scan-section operations with the thumbnail phase filter. Each records its operation as the running render (`Settings::thumbnail_render_running`), which shows the Stop button until the render's call and its library refresh have answered. Their summaries report generated, failed, skipped-failed, processed/total, and whether processing was cancelled.

Stop (`SettingsCommand::CancelThumbnailRender`) calls `cancel_render_all_thumbnails` outside the runner, only while a render runs and only once per render: while its answer is pending (`Settings::cancel_thumbnail_pending`) the Stop button is disabled. `true` reports that stopping was requested; `false` that no bulk render is running; an error shows the cancellation error prefix. The answer names the render it was made for and is shown only while that render still runs, so an answer after the render ended cannot overwrite its summary or error or a later operation's progress, and the pending flag of an old render cannot clear a newer one's. The request is cooperative: it does not release the lock; the render call still returns, refreshes the library, shows its summary and releases the lock. Backend scheduling, cancellation checkpoints and retry identity are covered by [thumbnails](thumbnails.md).

## Import and export UI orchestration

The four actions are operations of the import/export section. Each takes the lock and asks the adapter for a file dialog (`Settings::take_path_dialog_request`, answered with `SettingsInput::PathPicked`); a dialog closed without a file ends the operation with its cancellation line and without a backend call, and a dialog that cannot open is the operation's error.

- **CSV export** opens a save dialog with the default name `tags-export-YYYY-MM-DD_HH-mm.csv`, calls `export_tags_csv` and shows the row count. Nothing is refreshed.
- **CSV import** opens a file dialog. Once a file is chosen it puts up the library's mutation barrier (`LibraryInput::BeginMaintenance`) and calls `import_tags_csv` only when the barrier is granted, so a tag write already in flight ends first and new ones are refused. Whatever the import answers, `LibraryInput::EndMaintenance` with `LibraryReset::Identity` follows before the library is read again; the summary is shown only after a refresh that succeeded. There is no in-app confirmation.
- **Database export** opens a save dialog with the default name `media-backup-YYYY-MM-DD_HH-mm.zip`, calls `export_db_bundle` and shows the copied-file and thumbnail counts. Nothing is refreshed.
- **Restore** is two operations with the confirmation between them. The first chooses the archive, calls `inspect_db_bundle` and, when the archive needs it, asks for one folder per root in the archive's order; the section's line reads "Choose folder: <root>" while each of those dialogs is open. Cancelling any dialog stores nothing. When every root has its folder, the archive and mappings are stored (`Settings::pending_import_db_source`), the lock is released and the overwrite confirmation opens. Confirm takes the stored values before anything runs, so a second Confirm finds nothing, puts up the mutation barrier and calls `import_db_bundle` once it is granted; `LibraryInput::EndMaintenance` with `LibraryReset::Restored` follows whatever the restore answers, then the roots and the library are read again. The stored restore is given up by Cancel (Escape and a press beside the dialog are the same command, refused while an operation runs), by the start of another choice of an archive (`pick_bundle`: the confirmation can only ever restore the archive chosen last) and when the page is left (`Settings::page_left`, on `RuntimeInput::CloseSettings`).

A save dialog starts in the home folder. The default name is in local time with minute precision and is a function of the clock it is given (`settings::transfer::export_file_name_at` with an `ExportClock`: seconds since 1970 and the offset of the time zone). The adapter reads that clock off the UI thread, the offset with `chrono`, which reads `TZ` or `/etc/localtime` in this process ([ADR 0055](../adr/0055-gpui-local-time-of-an-export-name-read-in-process-with-chrono.md)). Without a time zone the offset is zero. The name is in UTC when the lookup has no single offset for the moment or panics, which `chrono` 0.4.42 does for an offset of a day or more (a hand-set `TZ` such as `UTC-24` or a crafted zone file); the lookup runs under `media::guarded`, so the panic does not end the application.

Do not infer archive contents, overwrite atomicity, CSV matching, validation, or rollback guarantees from this controller. Those are documented in [data safety and portability](data-safety-and-portability.md).

### File dialogs

The model asks for every dialog with a title and a file filter (`FolderPickerRequest::title_key`, `PathDialogRequest::title`, the extension of `PathDialogKind`): "Select media folder", "Export tags CSV" and "Import tags CSV" with `*.csv`, "Export DB backup archive" and "Select DB backup archive" with `*.zip`, and "Choose folder: <root>" for a root of a backup. The adapter cannot pass them on: the pinned GPUI names its portal dialogs itself ("Open Folder", "Open File", "Save File") and sends no filter, and `PathPromptOptions` has only `files`, `directories`, `multiple` and `prompt`, which becomes the label of the accept button (`crates/gpui/src/platform.rs` lines 2963 to 2972 and `crates/gpui_linux/src/linux/platform.rs` lines 819 to 945 of the pinned commit). The adapter leaves `prompt` empty and does not call the portal itself ([ADR 0054](../adr/0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md)). So a dialog shows every file, and what it is for is said by the section's line while it is open.

## Clear library

The danger-zone button opens a named confirmation. No clear runs until YES is chosen. YES closes the confirmation, starts a danger-section operation with the `library-clear` phase filter and puts up the mutation barrier (`LibraryInput::BeginMaintenance`); `clear_library_data` runs once the barrier is granted. `LibraryInput::EndMaintenance` with `LibraryReset::Cleared` follows whatever the result, because a failed clear may have committed part of its work; then the roots are read again, and after a failure the library as well, before the error is shown. On success the removed asset, root and thumbnail counts are reported. No closes the dialog without changing the section line.

If the barrier itself is refused, the operation never ran: the library (and, except for CSV import, the roots) is read again all the same and the refusal is shown as the operation's error. This holds for CSV import and restore as well.

## Tag rename, merge and delete

The core has the use cases (`rename_tag`, `delete_tag` of the `Backend` port, `usecases/tags.rs`); no settings operation calls them yet. Each rewrites the assignments of one tag across the library in one immediate SQLite transaction on an ordinary admitted connection and bumps the library revision in it, as CSV import does; neither takes a workflow lock, because neither touches files or thumbnails. Like CSV import, they are meant to run as operations of the runner inside the library's mutation barrier, ending with `LibraryReset::Identity` (plan tags v2, stage 8); until then that is a convention, not something the core enforces. The answers carry what a confirmation and a summary need: `get_tag_definition` gives the media count before a delete, `RenameTagSummary` says whether the rename merged and how many assets carried the tag, `DeleteTagSummary` how many assets lost it. Storage rules: [database](database.md#reads-and-writes-of-definitions).

## Duplicate resolver

"Start" opens the resolver and scans (`find_duplicate_assets` with its `duplicates-scan` progress, without maintenance loading). "Rescan" scans without changing dialog visibility. The model keeps the scan's groups, counts and revision; `Settings::duplicate_scan_generation` advances with every result that replaced them.

The resolver's form (`settings::duplicates::DuplicateResolver`) belongs to the page. It starts over when the dialog opens or the scan generation changes: every rename draft is the file's current name and nothing is staged. Staged changes are kept by asset ID, so one asset has at most one rename or delete:

- "Generate UUID" writes a version 4 UUID with the file's current extension into the draft only; it is made from the standard library's per-process hash keys, which is enough for a file name and is not a cryptographic source.
- "Queue rename" stages the trimmed draft unless it is empty; editing a staged rename updates its staged value.
- "Queue delete" replaces a staged rename; Unmark delete and Clear action remove the staged action.

"Save all" is enabled only while no operation runs, something is staged and `validate_changes` passes: positive asset IDs, portable file names (control characters, trailing dot or space, reserved device names), known assets, and every touched group left without two equal case-insensitive names. The model does not repeat that validation; when it builds the batch (`build_batch`) it only refuses an empty name and an asset the scan does not know. The backend validates the whole batch again across expected paths and versions, indexed and filesystem targets and new duplicate names before any mutation.

A batch without a delete runs at once. A batch with a delete is stored (`Settings::pending_duplicate_delete`) and runs only after its confirmation, which lies over the resolver. One `apply_duplicate_resolution_batch` request carries the scan's revision and the path and record version the scan saw of each asset. After a structured result the library is read again and the duplicates are scanned again, both best effort, and the line then says committed (with the count of files that were already missing), rolled back, or recovery required with the reported paths. A rejected batch is an error without refresh or rescan. An empty "Save all" only shows a line.

The groups are a virtual list (GPUI's `list`): only the rows near the visible part are drawn and ask for their previews, which are thumbnails of the runtime's pipeline (`Thumbnails::sync_resolver`). The open dialog hands the pipeline the previews of each frame it draws, so a frame without a card (a rescan that found nothing) asks for none and keeps none pinned. A row is a group, or a run of at most eight files (`layout::resolver::ROW_ASSETS`) of a larger group (`settings::duplicates::resolver_rows`); the rows of one group join into one card, the first with the group's name. So the cards built, the rename fields kept and the previews requested follow what is near the visible part and not the size of a group: one file name can be in a library thousands of times, and the scan lists the largest group first. After each frame the page drops the rename field (a `TextInput` entity with its focus listeners and theme observer) of every card the frame did not draw; the draft stays in `DuplicateResolver` and the field is made again from it when its row comes back. A focused field whose row scrolled away goes too, after the window took the focus back (`on_focus_lost`). The rename field is a `TextInput` without a frame of its own in a frame the card draws (`SettingsView::rename_field`, `layout::resolver::INPUT_*`): 12 px text, a 20 % border on a 70 % fill, and a 2 px focus outline 2 px off the border; a disabled field is dimmed once. The page is drawn again on every frame while a preview shows its loader, so nothing walks all groups per frame: the validation, the count of files and whether a group is resolved are worked out once per scan generation and per `DuplicateResolver::revision`, which advances with what is staged.

## Confirmation ordering and close behavior

The five dialogs are `ModalState` dialogs that follow the model: the remove-root and clear-library confirmations (`remove_root_confirm`, `clear_confirm_open`), the resolver (`duplicate_dialog_open`), the delete confirmation drawn over it (`pending_duplicate_delete`) and the overwrite confirmation of a restore (`pending_import_db_source`). Escape and the backdrop close them only while no operation runs, and their buttons are disabled meanwhile. Each destructive confirmation is cleared before its operation begins, so a failed operation leaves an error line rather than reopening the confirmation.

Escape goes to the dialog on top and to nothing under it: the delete confirmation closes and the resolver stays, a dialog closes and the page stays, and a locked dialog keeps the page as well. With no dialog open Escape closes the page, also while an operation runs. Restore has two non-overlapping runner phases: choosing, then confirmation, then the restore. Duplicate deletion is the only nested flow: the resolver stays open under the delete confirmation. A dialog's heading is 18 px on a 27 px line (`layout::dialog`). A dialog that was closed stays drawn and takes the pointer until its 100 ms fade has ended. Layering follows the overlay layer stack ([ADR 0039](../adr/0039-gpui-overlay-layers-and-controls.md)).

## Refresh and reset matrix

"Library refresh" means `LibraryInput::Refresh` with a ticket of the settings range (`SETTINGS_TICKET_BASE`): the query and the known tags. "Roots" means a `list_scan_roots` call whose canonical list the runtime publishes. The refreshes of one operation run concurrently; the operation ends when all have answered. There is no thumbnail state to reset: tiles ask the pipeline by asset ID and `thumb_version`.

| Operation after backend success | Follow-up |
| --- | --- |
| Add selected scan roots | Publish the roots listed after adding; derive the added/skipped summary. No library refresh. |
| Remove confirmed scan root | Library refresh and roots. The candidate was already cleared. |
| Save startup-scan preference | Update the saved flag of the row. No refresh. After a failure: roots. |
| Startup scan | With work: library refresh and roots; also after a failure. Without work: nothing. |
| Rescan one root / Rescan all | Library refresh and roots; also after a failure (batches may have committed), keeping the error. |
| Render all / Retry failed thumbnails | Library refresh; publish the thumbnail summary. No roots. |
| Request thumbnail cancellation | Publish the accepted/rejected/error line. No refresh; the render owns its own follow-up. |
| Export CSV | Summary only. |
| Import CSV | `LibraryReset::Identity` inside the barrier on success or failure; then library refresh, best effort after a failure. The summary only after a successful refresh. No roots. |
| Export database bundle | Summary only. |
| Import confirmed database bundle | `LibraryReset::Restored` (identity, query rows and session; known tags stay until the refresh) inside the barrier on success or failure; then roots and library refresh. |
| Clear library | `LibraryReset::Cleared` (as restored, plus the known tags and the gallery's range) inside the barrier on success or failure; then roots, and after a failure the library refresh. |
| Find/rescan duplicates | Replace groups, counts and revision; advance the scan generation. No library or root refresh. |
| Apply duplicate changes | Library refresh and a new duplicate scan, both best effort; then the committed, rolled-back or recovery-required line. No roots. |

Picker or confirmation cancellation, an empty duplicate batch and a no-op Stop reset nothing. The runner has no generic compensating refresh. Other than for duplicate apply, a failed refresh after a success replaces the intended summary with the error.

An identity reset advances the epoch of the library's tag state; the lightbox model then drops its pending favorite and group intents and its selection, so a reused asset ID does not inherit an old disabled control.

## Known limitations

- The runner is not a backend safety boundary and coordinates nothing outside this process's settings model. Bundle export and restore use the core's process-wide database maintenance gate independently.
- Only bulk thumbnail rendering can be stopped; scans, imports, clear-library, duplicate scans and duplicate batches cannot.
- A command refused while locked returns silently; it does not queue work or publish a line.
- Progress carries no operation identifier from the core; attribution depends on exclusivity plus disjoint phase families.
- Dropping the subscription does not cancel a backend call already running when the application ends.
- Duplicate rename targets cannot be another source in the same batch, so swaps and cycles need independent temporary names in separate rescanned batches.
- The database transaction does not make post-commit staged-delete or thumbnail cleanup transactional; those cases are surfaced as recovery-required results.
- Root addition is sequential. A failure after one addition leaves earlier roots added and ends the operation with an error, without the final listing.
- The pinned GPUI's file dialogs have their own titles and no filter (see [file dialogs](#file-dialogs)).

## Change checklist

When changing settings behavior:

1. Keep backend calls behind the `Backend` port (`media_tagger_client::backend`; `CoreBackend` is the one file that names core use cases); update the [Backend port contract](../architecture/system-overview.md#the-backend-port-and-the-model-convention) for boundary changes.
2. Decide whether the action belongs to an existing section and whether it must use the runner. Document any exception like thumbnail cancellation.
3. Decide deliberately whether the action sets maintenance loading. Do not confuse the runner's lock with a section's loading/progress state.
4. If the backend reports progress, add a non-overlapping `PhaseFilter`, translated known phases and raw-message fallback coverage, and subscribe through `SettingsCall::progress` so the subscription ends with the call.
5. Define dialog cancellation, in-app confirmation, locked close behavior, and the point at which pending confirmation state is cleared.
6. For destructive or import work, keep orchestration here and update [data safety and portability](data-safety-and-portability.md) for backend atomicity, rollback, archive, and filesystem guarantees.
7. Update every affected cache deliberately: query, known tags, scan roots, duplicate results, identity epoch. Amend the [refresh and reset matrix](#refresh-and-reset-matrix).
8. For duplicate actions, preserve staged-action validation, delete confirmation for mixed batches and the post-batch rescan; add failure coverage if transactional behavior changes.
9. Preserve localized lines, dialog names, disabled states and progress. Test Escape and backdrop behavior when adding another nested layer.
10. Run the client's settings tests (`bun run test:client`) and the adapter's settings window tests (see [tests](#tests)), plus `bun run rust:clippy` for contract or composition changes.

## The settings page

- **Pages.** The settings show one page at a time ([ADR 0075](../adr/0075-settings-show-one-page-at-a-time.md)): each link of the navigation shows the section of its name alone and marks it, and only that page is drawn. The pages are `settings::navigation::SettingsSection` (Scan, Appearance, Language, Import/export, Duplicates, Danger zone, About); the ids of the former single page's anchors stay (`settings-<id>`, and `settings-nav:<id>` for the window driver). The runtime keeps the page shown (`AppRuntime::settings_page`, `RuntimeInput::ShowSettingsPage`), so the settings open on the page they were left on while the application runs; the first opening, and every opening by "Add first folder", shows the scan page. Nothing of it is stored in `ui-preferences.json`.
- **Navigation.** The navigation is drawn beside the page, 124 px from the top of the window (the 84 px header card 16 px from the top and the page's 24 px padding), where every page starts. A navigation link is its `label-lg` line between 10 px paddings, 40 px high, with an 18 px icon. Activating a link, by pointer or keyboard (`SettingsView::activate_section`), closes an open language list, shows its page from its top, and moves the focus to the page, which is focusable without being a tab stop; the link of the page shown leaves the page where it is. A link whose page has an operation running while another page is shown carries a spinner and the name `settings.page.busy` (`Settings::page_busy`, from `OperationSection::page`), so a scan started on the scan page stays visible from the others.
- **Scrolls made by code.** The settings make none besides the jump to the top of a page shown anew. A page opened by "Add first folder" highlights the scan section, which is at the top of its page; there is no animated scroll.
- **Focus.** The next Tab after a link reaches the page's first control, and the page draws its focus ring by the focus-visible rule (`ui::focus_visible`, [ADR 0056](../adr/0056-gpui-focus-ring-follows-a-focus-visible-rule-of-its-own.md)). Tab goes through the header, the navigation links and then the controls of the page shown: GPUI's tab order is the drawing order, and the navigation is drawn before the page. Below a page's card the page keeps 48 px.
- **Scrollbars.** A page that does not fit, each unfolded legal text and the resolver's list show the overlay scrollbar ([ADR 0049](../adr/0049-gpui-overlay-scrollbar-shared-primitive.md)) after a scroll or a pointer move over them. The page's bar spans the scrolling body below the header. The resolver's list is virtual: its thumb stands for all groups, with the rows not yet measured at their estimated height, and a press at the end of its track goes to the last group. An unfolded text that is folded and unfolded again starts at its top.
- **Tooltips.** The Back button shows `common.back` and the path of a scan root shows the whole path while the pointer rests on it; the row cuts a long path short.

## About, legal texts and external links

The About section (`settings::about`) is the last section. It shows the version and licence of the workspace (`[workspace.package]` of `src-gpui/Cargo.toml`), and the publisher and repository from `packaging/flatpak/publisher.json`. The root `LICENSE` and `PRIVACY.md` are embedded and shown as folding texts, available offline in English; the short UI text is localized.

A click on a link asks the application's opener (`media_tagger_gpui::opener`) on a background thread and disables both buttons until it answers (`settings::about::LinkOpening`, state of the page; it does not take the runner's lock). The opener calls `open::that_detached`: it starts `xdg-open`, `gio open`, `gnome-open` or `kde-open`, whichever is found first, detached, and fails when none could be started. It takes `https` addresses only; the section has two, the repository and its issue tracker. A link that could not be opened leaves the message `settings.about.openError` (an alert, in the error colour) and its address in a read-only text field named `settings.about.linkAddress` below the buttons, until the next link is asked for; the field takes the focus, a selection and a copy. The button that had the focus gets it back with the answer, because a disabled button gives the focus up. GPUI's own `App::open_url` is not used: it answers nothing ([ADR 0052](../adr/0052-gpui-about-links-open-through-an-opener-that-answers.md)). The opener is installed when the application starts (`window::run_until_closed`); a page without one, as in a test that installs none, shows the address.

## Progress of long operations

Longer core workflows report progress through the `ProgressSink` port (`media_tagger_core::services::progress`). The client's backend keeps one `ProgressHub` and hands `subscribe_progress` subscriptions to its models. The payload is `ScanProgress { phase, processed, total, message }`; the phase families are:

- scanning: `counting`, `scanning`, `cleanup`, `scan-empty`, `scan-skip`;
- bulk thumbnails: `thumbs-start`, `thumbs`, `thumbs-warn`, `thumbs-done`, `thumbs-failed-start`, `thumbs-failed`, `thumbs-failed-done`;
- thumbnail clear: `thumbs-clear`;
- library clear: `library-clear`, `library-clear-done`;
- duplicates: `duplicates-scan`, `duplicates-scan-done`.

Progress is shared by every subscriber, best effort and not correlated with a call, so a consumer filters by phase. A model subscribes before it starts the operation and drops the subscription when the call returns; the call's result is authoritative for completion, and messages are display text, not machine-readable error data. A cancellation of "render all thumbnails" answers on its own; the runner remembers which render asked, so a late answer never replaces a final result or clears a newer operation's state.

## Tests

- `src-gpui/crates/media_tagger_client/tests/client/settings_core.rs` and `settings_ported.rs`: the runner, the scan, thumbnail and danger-zone operations, progress filtering, translated lines, refusal while locked, Stop ownership and the startup scan, with `FakeBackend` on `ManualExecutor`.
- `settings_data.rs` (import/export, restore and duplicates, with the scripted backend and, for the destructive flows, the real core on a fresh temporary profile and fresh temporary media) and `settings_data_ported.rs` (the cases of those two sections carried over from the previous interface's suites).
- The unit tests of `media_tagger_client::settings` (`about.rs`, `navigation.rs`, `transfer.rs`, `duplicates.rs`, `progress.rs`, `status.rs`) and the settings cases of `media_tagger_client/src/runtime/tests.rs`.
- `src-gpui/crates/media_tagger_gpui/tests/views/settings_window.rs`, `settings_ported.rs`, `settings_data_window.rs`, `settings_data_ported.rs` and `settings_render.rs`: the pages, their navigation and its spinners, focus, dialogs, scrollbars, tooltips, theme and palette cards and language list in a window on GPUI's test platform.
- The scenarios `settings-scan`, `settings-appearance-language`, `settings-danger-about`, `settings-import-export`, `settings-duplicates` and `duplicates-resolver` in a `gpui:control` session ([GPUI window driver](../development/testing.md#gpui-window-driver-and-session-test)). A scenario opens the settings on its page at once (`Runtime::script_settings`); the two duplicate scenarios press "Start" once the launch's work has ended, and `settings-duplicates` closes the resolver once the scan has answered.

Exhaustive focus transitions and every backend partial-failure case remain outside this coverage; desktop verification is needed to prove the native handoff of a link and the portal dialogs.
