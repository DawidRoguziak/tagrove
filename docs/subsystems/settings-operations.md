# Settings operations

Implementation entry points: [settings composition](../../src/features/settings/createSettings.ts), [operation runner](../../src/features/settings/createSettingsOperationRunner.ts), [import controller](../../src/features/settings/createImportExportSettings.ts), [progress translation](../../src/features/settings/progressService.ts).

This page owns settings state, operation sequencing, progress presentation, confirmations, and cache resets. [IPC](../architecture/ipc-contract.md) owns transport shapes, [scanning](scanning-and-indexing.md) owns indexing, [thumbnails](thumbnails.md) owns rendering/cancellation, and [data safety](data-safety-and-portability.md) owns CSV/bundle validation and recovery.

## Application and view lifetimes

`src/features/settings/createSettings.ts` composes the operation runner and scan,
import/export, duplicate and clear-library models under `createAppRuntime`. Their lifetime
matches the application owner, so closing the settings view preserves operations, progress,
roots and confirmations. `SettingsPanel.tsx` renders all seven sections with the existing
styles and shared modal layers. It takes grouped controllers directly.

The runner uses a synchronous admission lock and reactive section status. It removes
an active progress listener on owner disposal and removes a late registration immediately,
without dispatching its action. Closing only the settings view does not dispose this owner.
Thumbnail cancellation has its own synchronous lock. Confirmed root removal, restore and
mixed duplicate batches consume synchronous pending values before dispatch.

The duplicate resolver uses `ui/dom/createVirtualList.ts` with measured row heights, `thumb://` previews through `ThumbnailImage`,
and one form model. Visible rows carry their group from the same scan snapshot, so an old
virtual index cannot read a removed group during a rescan. Confirmation dialogs retain their
path, counts and disabled state through exit with `createModalSnapshot`.

Rows keep stable identities within a scan snapshot while virtual positions update
reactively, preserving visible editors, focus and preview images during scrolling.
Measurement registration runs in `onSettled`, after attachment and `data-index`
initialization; rows removed before that callback are skipped. A row that grows above the
viewport shifts `scrollTop` by its growth, so visible content stays in place. The duplicate
dialog component tests exercise measured spacing and focus retention with
synthetic DOM dimensions; `createVirtualList.test.ts` covers the list primitive itself.

The operation ordering below uses `platform/tauri`
wrappers and `library.tags.runWithMutationBarrier` for CSV import, restore and clear.
Restore resets identity and query, retaining vocabulary until refresh; clear
also empties vocabulary immediately. The [IPC](../architecture/ipc-contract.md) and [profile](../architecture/system-overview.md#profiles-identifiers-and-data-isolation) contracts remain backend-owned.

## Settings layout

The full-page view keeps all operation sections mounted. A 240px navigation column links to
scan settings, appearance, language, import/export, duplicates, the danger zone and About in that order. At
widths below 1000px navigation wraps above the content. The page grid stays within the
viewport; the page title truncates when space beside the window controls is tight.
Selecting a link scrolls to and
focuses the section; it does not start an operation, change the URL or persist a new setting.
The first-folder route still highlights and scrolls to scanning. Shared controls, compact
folder rows and dialogs follow the [frontend visual system](../frontend/architecture-and-ui-conventions.md#light-and-dark-visual-system).

## Composition and state ownership

`createAppRuntime` constructs `createSettings` even when the gallery is visible. The settings action state therefore has shell lifetime: it survives switching between the gallery and the lazy-loaded `AppSettingsView`, but not a complete app unmount or restart. On shell mount, scan roots are hydrated alongside known tags. The runtime view signal owns whether the full-page settings view is open; Back and the shell's registered settings-layer Escape handler return to the gallery.

`AppSettingsView` supplies the sticky page header and renders `SettingsPanel`. `SettingsPanel` is the rendering/composition boundary for seven sections:

1. `ScanSettingsSection` lists roots and exposes add, remove, per-root/all-root rescan, bulk thumbnail render, retry, and stop controls.
2. `AppearanceSection` changes the theme, preserving the light/dark preview sizes.
3. `LanguageSection` displays the language selector directly below Appearance. Its heading and description precede the selector, whose width is capped at 480px. Both preference sections receive values and callbacks from the existing `appearance` controller and bypass the operation runner.
4. `ImportExportSection` exposes CSV and database-bundle import/export.
5. `DuplicatesSection` starts the duplicate scan and shows the last non-zero result.
6. `DangerZoneSection` opens the clear-library confirmation.
7. `AboutSection` displays version, legal text and repository/contact links.

The panel also mounts the remove-root, clear-library, duplicate resolver, duplicate-delete, and database-import confirmation dialogs. Production composition passes the typed `appearance`, `scan`, `importExport`, `duplicates`, and `dangerZone` controller groups. The panel does not own the operation models.

`createSettings` composes one shared `createSettingsOperationRunner` with four focused models:

| Model | Owned state and responsibility |
| --- | --- |
| `createScanSettings` | Roots, video-tool availability, thumbnail bulk/cancel flags, remove-root candidate, and scan/thumbnail actions. |
| `createImportExportSettings` | File dialogs, bundle inspection/root mapping, and the source/mappings awaiting overwrite confirmation. |
| `createDuplicateSettings` | Resolver visibility, pending delete confirmation, duplicate snapshot/revision, and one backend batch application. |
| `createDangerZoneSettings` | Clear-library confirmation and action. |

Duplicate previews load `thumb://` URLs from each duplicate's `thumb_version`, like gallery tiles; settings keeps no thumbnail state and no second asset cache.

## Exclusive operation runner

The runner serializes settings work within the mounted frontend. A synchronous `operationLock` rejects a second call immediately, before Solid publishes the reactive lock state. Each model exposes the shared lock to its section, so their normal action buttons are disabled together. This is a UI-level lock only; backend concurrency and workflow locks are described in the [system overview](../architecture/system-overview.md).

The lock is global, but operation feedback is per section. Each of `scan`, `importExport`, `duplicates`, and `danger` has an independent `SectionOperationState`:

```ts
{
  loading: boolean;
  message: string;
  progress: ScanProgress | null;
}
```

The runner stores each message untranslated (`SectionStatusState.message`, a `StatusMessage` in `src/features/settings/statusMessage.ts`: a literal string or a function of the reactive translator) and publishes the `SectionOperationState` above as a view whose `message` getter translates on every read. `SectionOperationStatus` reads it in JSX, so the ready line, pending line, live progress line, summary, and error line all follow a language switch in the same session; only text frozen into a thrown `Error` (for example a validation message) keeps the language it was thrown in. Callers pass `() => t(...)` (or a function that formats from captured numbers) instead of a resolved string.

Each starts with a translated section-specific ready message. Running an operation changes only the initiating section to `loading: true`, installs its pending message, and clears its previous progress. Status messages in other sections remain unchanged. `SectionOperationStatus` renders a `role="status"` spinner while `loading` is true. When progress exists it also renders `processed/total`; a zero total produces an indeterminate progress bar with `max=1` and no `value`.

The runner lifecycle is:

1. Return without doing anything if the synchronous lock is already set.
2. Set the synchronous lock and rendered global lock.
3. Unless `setGlobalLoading: false` was requested, set the library browser's global loading state to true.
4. Mark the initiating section loading, set its pending message, and clear progress.
5. If configured, await registration of a `process-progress` listener.
6. Await the supplied action.
7. On any listener/action/follow-up error, replace that section's message with `<translated error prefix>: <translated backend text>` and clear progress. Errors are presented, not rethrown by the runner.
8. In `finally`, unregister the progress listener, clear that section's loading flag, clear global loading when it was set, and release both locks. The final message remains visible.

Folder selection, startup-preference saves, duplicate scans and duplicate change application set `setGlobalLoading: false`; the other runner-backed actions use global loading. Duplicate operations still acquire the shared settings lock and show duplicate-section loading. Thumbnail cancellation deliberately bypasses `runExclusiveOperation`: it must remain callable while the bulk thumbnail operation owns the lock. A synchronous pending token prevents duplicate Stop requests for the active render; `cancelThumbnailRunning` reflects that token in the disabled Stop button.

Closing the settings page does not cancel an operation because the settings models remain owned by the application. Reopening the page exposes the same lock, messages, progress, roots, and duplicate results.

## Progress events and message translation

Operations that report progress subscribe to the single `process-progress` event before invoking their API wrapper. The payload is `ScanProgress`: `phase`, `processed`, `total`, and `message`. Each operation accepts only its own phases:

| Operation | Matcher |
| --- | --- |
| Rescan one root or all roots | Exact `counting`, `scanning`, `cleanup`, `scan-empty`, or `scan-skip`. |
| Render all thumbnails or retry failed thumbnails | `phase.startsWith("thumbs")`. |
| Clear library | `phase.startsWith("library-clear")`. |
| Find duplicates | `phase.startsWith("duplicates-scan")`. |

An irrelevant phase is ignored. Recognized phase names are translated by `progressService` and take precedence over the payload's `message`. The known translations cover scan counting/scanning/cleanup/empty/skip, thumbnail start/work/done and failed-retry variants, library-clear work/done, and duplicate-scan work/done. Progress phases that are accepted by a prefix matcher but do not have a specific mapping fall back to translation of the raw `message`.

Both fallback progress messages and backend error text accept these formats, in order (backend error text through `translateBackendText` in `src/i18n/backendText.ts`, which the lightbox delete confirmation also uses):

1. `i18n:<key>` translates the trimmed key with no parameters.
2. A JSON string shaped like `{"key":"translation.key","params":{"name":"value"}}` translates the key with the provided parameters.
3. A dotted token containing only letters, digits, underscore, period, and hyphen is translated only when i18next resolves it to a different string.
4. Empty, malformed, unknown, or free-form text is shown unchanged.

Successful action summaries use frontend translation keys directly, wrapped in a `StatusMessage` function so they re-translate when the language changes (see above). The runner stores the error line as the translated prefix plus `translateBackendText(<raw error string>)`, also resolved at read time. Setting a summary through `setSectionMessage` clears stored progress by default. An active render's Stop response does this too, although a later accepted progress event can repopulate it before the render returns its final summary. Retired Stop responses leave both message and progress unchanged.

## Scan roots and rescanning

The scanned-folder list initially shows the first three roots in controller order. With more
than three roots, a centered Show more button reveals the full list and changes to Show less.
Expansion belongs to `ScanSettingsSection`: root refreshes preserve it, while closing and
reopening Settings resets it. With three or fewer roots, all rows appear without a toggle.
The toggle remains usable during operations and exposes `aria-expanded` and `aria-controls`.
Collapsing only changes visible rows; per-root actions and full-library operations keep their
existing scope.

Choose Folder opens the native directory picker with multiple selection enabled. A returned string becomes a one-item list; an array is deduplicated by exact string equality; null or an empty array is cancellation. The action snapshots existing roots, calls `addScanRoot` sequentially for every selected path, reloads the root list, and derives its added/skipped summary from the before/after lists. Adding roots does not scan them and does not refresh the asset library.

Remove first stores the exact root path and opens an in-app confirmation. Cancel clears only that candidate. Confirm clears the candidate before starting the exclusive operation, then removes the root and performs the success follow-ups shown below. The root is never removed merely by opening or closing the dialog.

Per-root rescan calls `scanFolder(path)`; Rescan all is disabled when the frontend root list is empty and calls `rescanAllRoots()` otherwise. Both listen for scan progress and display either the normal or partial completion summary returned by the API. Discovery, cleanup, and partial-scan semantics are intentionally not repeated here; see [scanning and indexing](scanning-and-indexing.md).

`createScanSettings` reads `getVideoToolStatus` once on mount. Pending status is null; a rejected check becomes both tools unavailable. The section warns when ffmpeg or ffprobe is unavailable. This does not measure libmpv playback capability and does not automatically recheck after installing tools.

Each folder row includes a localized, accessible **Scan on app startup** checkbox. Its saved value is false for existing and newly added roots. Saving uses the shared runner with `setGlobalLoading: false`, updates the row after backend success, and keeps the previous value on error: the native checkbox has already flipped, so a rejected save republishes the canonical root list (a reload through `listScanRoots`, or fresh row objects when that reload fails too) before the error is shown, which rebinds the row to the saved value. The checkbox is disabled while a settings operation holds the lock. Enabling it takes effect at the next app launch.

The shell invokes `scanOnStartup` at mount, independently of whether Settings is open. Synchronous once-only flags in the runtime and scan model prevent repeated dispatch; the backend process owns the authoritative once-only snapshot and retains its result. A replacement runtime joins an active startup scan or reads its terminal result. The startup action uses the scan progress matcher and ordinary loading/summary behavior. A null response means no roots were enabled at launch and clears the pending message without refreshing the library. A scan result refreshes assets, tags, and roots; rejection attempts both refreshes before reporting the error because scan batches may already have committed. Disposed scan models skip these completion follow-ups. No automatic retry runs during that process.

## Thumbnail bulk actions and cancellation

Render all and Retry failed share the scan section and thumbnail progress matcher. Each assigns a synchronous render token and sets `thumbnailBulkRunning` inside the runner action. Its inner `finally` retires the token and clears both bulk and Stop-pending state. The Stop button exists through the render call and its library refresh. Their final summaries report generated, failed, skipped-failed, processed/total, and whether processing was cancelled.

Stop calls `cancelRenderAllThumbnails` outside the exclusive runner, only while a render token is active. While that render's Stop request is outstanding only the Stop button is disabled. A `true` reply reports that stopping was requested; `false` reports that no bulk render is running; an exception reports a scan-section cancellation error. All three may publish only while the captured render still owns the section and the model is mounted. Replies after render completion cannot overwrite its summary/error or a subsequent scan's progress. A new render may send Stop even if the previous render's reply is still pending; the old request's cleanup cannot clear the new request's pending token. The request is cooperative: it does not release the runner lock or clear `thumbnailBulkRunning`. The original render call remains responsible for returning, refreshing the library, publishing its final summary, and releasing the lock. Backend scheduling, cancellation checkpoints, and retry identity are covered by [thumbnails](thumbnails.md).

Controlled response-order regressions in [`thumbnailStop.test.tsx`](../../src/features/settings/__tests__/thumbnailStop.test.tsx) cover both render modes, terminal success/failure, subsequent scan progress, newer pending Stop ownership, disposal and rendered controls. They mock adapter replies and do not measure native delivery timing. Run them with `bun run test -- src/features/settings`.

## Import and export UI orchestration

The import/export controller only chooses paths, sequences confirmation and API calls, formats summaries, and triggers frontend refreshes. CSV import and confirmed database restore also enter the shared tag-mutation maintenance barrier before invoking their backend command. The barrier denies new per-asset tag writes, drains already-dispatched writes, and remains held through identity/cache invalidation:

- CSV export opens a save dialog with a `CSV` filter and default `tags-export-YYYY-MM-DD_HH-mm.csv` name.
- CSV import opens a single-file picker with a `CSV` filter. It has no additional in-app confirmation.
- Database export opens a save dialog with a `ZIP` filter and default `media-backup-YYYY-MM-DD_HH-mm.zip` name.
- Database import selects a ZIP and calls `inspectDbBundle`. If mapping is required, it asks for one target directory per source root. Cancelling any picker stops before confirmation. It then stores the source/mappings and releases the runner while awaiting overwrite confirmation; Confirm captures and clears both before starting the import phase.

The timestamp uses local date/time and minute precision. Cancelling a native file dialog is a successful UI cancellation: no API call is made, the relevant section gets a cancellation message, and the runner unlocks normally.

Do not infer archive contents, overwrite atomicity, CSV matching, validation, or rollback guarantees from this controller. Those are documented in [data safety and portability](data-safety-and-portability.md), with the crossing API shapes in the [IPC contract](../architecture/ipc-contract.md).

## Clear library

The danger-zone button opens a named confirmation dialog. No clear command runs until Yes is chosen. Yes closes the confirmation first, starts an exclusive danger operation, listens only for `library-clear*` progress, and enters the shared tag-mutation maintenance barrier before calling `clearLibraryData`. The barrier waits for admitted metadata writes, queued or active, blocks new ones, and remains held through the direct frontend reset. Because clear can reject after partial commits, that reset also runs on rejection; scan roots and the library are then refreshed best-effort before the runner publishes the error. On success, roots are reloaded and the removed asset/root/thumbnail counts are reported. No closes the dialog without changing the section message.

## Duplicate resolver

Start opens the resolver before beginning an exclusive duplicate scan. The scan does not set global library loading, but it does lock all settings operations and drives duplicate-section progress. Its result replaces the stored groups and asset count. Rescan performs the same operation without changing dialog visibility.

The resolver virtualizes duplicate groups, so only rows in its current virtual range mount and request `thumb://` previews. Missing previews use a transparent placeholder; a preview load error also falls back to that placeholder. When the dialog is open and either `open` or `groups` changes, its local form is reset:

- rename inputs are seeded from each path's basename;
- staged changes are cleared;
- staged changes are stored by asset ID, so one asset has at most one current rename or delete action.

Generate UUID changes only the input draft and preserves the current extension; Queue rename trims and stages the draft. Editing an already staged rename updates its staged value. Queue delete replaces any staged rename; Unmark delete or Clear action removes the staged action.

Save all is enabled only when the runner is unlocked, at least one change is staged, and validation succeeds. Validation requires positive known asset IDs and portable Windows file names, including control, trailing dot/space, and device-name restrictions. The backend repeats and extends validation across expected paths/versions, indexed and filesystem targets, and newly introduced duplicate names before mutation.

A pure-rename batch runs immediately. If any delete is present, all staged changes—renames and deletes—are captured in `pendingDuplicateDeleteConfirm` and no mutation runs until the second confirmation. Confirm sends one `apply_duplicate_resolution_batch` request containing the scan revision and each expected path/version. The frontend refreshes and rescans for every structured result, then distinguishes committed success (including missing sources), full rollback, and recovery required; recovery feedback retains affected asset IDs and paths.

The controller performs a defensive empty-name check during rename execution, but the complete group/asset validation lives in the resolver UI service. API callers and future alternate views must not assume `onSaveAll` repeats every UI validation.

## Confirmation ordering and close behavior

Remove-root, clear-library, duplicate-delete, and database-import confirmations are `UiModal` dialogs with explicit actions and translated accessible headings. While the global operation lock is true, their buttons are disabled and Escape/backdrop closing is disabled. Each destructive confirmation is cleared before its asynchronous operation begins, so a failed operation leaves an error message rather than reopening the confirmation automatically.

Database import has two non-overlapping runner phases: file selection, then confirmation, then import. Duplicate deletion is the only intentionally nested modal flow: the resolver stays open underneath the later-rendered delete confirmation. Resolve or cancel that confirmation before interacting with the resolver again.

Settings and its dialogs use [the shared UI layer manager](../frontend/architecture-and-ui-conventions.md#modal-and-overlay-conventions). `SettingsView` owns page-level Escape; nested dialogs register above it, so managed dismissal targets the top layer and focus returns to its trigger when available. Keep this registration when adding a confirmation.

## Exact success refresh and reset matrix

In this table, `refreshLibrary` means `Promise.all([asset-query refresh, known-tags refresh])`; `refreshScanRoots` means reload and replace the root list. There is no frontend thumbnail state to reset: tiles address `thumb://` by asset ID and version. Each runner-backed operation also ends its own section loading state, releases the global settings lock, and, unless opted out, clears global library loading in `finally`.

| Operation after API success | Ordered frontend follow-up |
| --- | --- |
| Add selected scan roots | Reload and replace `scanRoots`; derive the added/skipped summary from the pre-add and post-add lists. No asset/tag refresh or thumbnail reset. |
| Remove confirmed scan root | Reload `scanRoots`; refresh assets/query pages and known tags. The pending root was already cleared before the API call. |
| Save startup-scan preference | Update the saved root flag locally. No library refresh or scan. |
| Startup scan | For a scan result, refresh assets/tags, then roots. On rejection, attempt both refreshes; null requires neither. |
| Rescan one root | Refresh assets/query pages and known tags; then reload `scanRoots`. On rejection, attempt both refreshes (batches committed before the failure) and keep the error status. No explicit thumbnail reset. |
| Rescan all roots | Refresh assets/query pages and known tags; then reload `scanRoots`. On rejection, attempt both refreshes (batches committed before the failure) and keep the error status. No explicit thumbnail reset. |
| Render all thumbnails | Refresh assets/query pages and known tags; publish the thumbnail summary. The inner `finally` clears `thumbnailBulkRunning`. No scan-root refresh or explicit thumbnail reset. |
| Retry failed thumbnails | Refresh assets/query pages and known tags; publish the thumbnail summary. The inner `finally` clears `thumbnailBulkRunning`. No scan-root refresh or explicit thumbnail reset. |
| Request thumbnail cancellation | Publish accepted/rejected/error status and clear `cancelThumbnailRunning`. No refresh/reset; the original render later owns its normal success follow-up. |
| Export CSV | Publish row summary only. No refresh/reset. |
| Import CSV | Invalidate authoritative tags and the shared details cache inside the metadata barrier on success or rejection; after release, refresh assets and known tags, best-effort on rejection. Publish the success summary only after a successful refresh. |
| Export database bundle | Publish copied-file/thumbnail summary only. No refresh/reset. |
| Import confirmed database bundle | Reset metadata identity and query; reload `scanRoots`; refresh assets/query pages and known tags; publish restore summary. The pending source was already cleared before the API call. |
| Clear library | Reset metadata identity; replace assets with `[]`, total with `0`, offset with `0`, and known tags with `[]`; reload `scanRoots`; publish clear summary. It does not call `refreshLibrary`. |
| Find/rescan duplicates | Replace duplicate groups and count; publish scan summary. No library/root refresh or thumbnail reset; mounted rows request their previews through `thumb://`. |
| Apply duplicate changes | After the backend batch returns, refresh assets/query pages and known tags; scan duplicates; replace groups/count/revision; publish committed, rolled-back, or recovery-required summary. No root refresh or explicit thumbnail reset. |

Picker or confirmation cancellation, an empty duplicate batch, and a no-op thumbnail stop perform no lifecycle reset. The runner has no generic compensating refresh. CSV import, database restore, and clear-library actions explicitly invalidate their affected caches inside the metadata barrier on both success and rejection, then attempt relevant refreshes before showing an error. CSV database work is transactional, but an IPC rejection alone does not establish what the frontend observed. Other follow-ups remain sequential; a failed refresh prevents later follow-ups and the intended success summary, except for duplicate apply, whose refresh and rescan are deliberately best effort after a committed batch so the committed, rolled-back, or recovery-required summary is always shown.

Settings rename/rescan refreshes clear the shared details-cache generation. A metadata
save held across that refresh can still publish canonical metadata, but cannot reinsert
its captured old path or size. Identity-resetting maintenance also retires lightbox favorite
pending ownership, so reusing an asset ID does not inherit an old disabled control.
`runtimeIntegration.test.ts` exercises the actual Settings controllers with deferred IPC;
`createLightbox.test.ts` covers old favorite completion while a new-epoch write is pending.

## Known limitations

- The exclusive runner is not generally a backend safety boundary and does not coordinate another window, direct IPC caller, or a second frontend instance. Bundle export/restore independently use the backend's process-wide database maintenance gate.
- The runner does not expose cancellation for scans, imports, clear-library, duplicate scans, or duplicate application. Only bulk thumbnail rendering has a stop request.
- A second runner call made while locked returns silently; it does not queue work or publish a message.
- The progress listener has no operation identifier beyond phase filtering. Correct attribution depends on exclusivity plus disjoint phase families.
- The runner unregisters its listener when the action settles or its owner disposes and ignores late progress. It does not cancel an already-dispatched backend operation when the application is destroyed.
- Duplicate rename targets cannot be another source in the same batch, so swaps/cycles require independent temporary names in separate rescanned batches.
- The DB transaction does not make post-commit staged-delete or thumbnail cleanup transactional; those cases are surfaced as recovery-required results.
- Root addition is sequential. A failure after one addition can leave earlier roots added while preventing the final root-list refresh.
- Local lifecycle resets intentionally differ by operation. Duplicate mutations refresh the query; changed rows carry a new `thumb_version`, so their tiles request new URLs.
- Layer-manager focus restoration requires a connected trigger. Native GTK video controls are outside its DOM focus model; see [frontend layer limits](../frontend/architecture-and-ui-conventions.md#keyboard-and-accessibility).

## Change checklist

When changing settings behavior:

1. Keep raw `invoke` and event serialization in `src/platform/tauri`; update the [IPC contract](../architecture/ipc-contract.md) for boundary changes.
2. Decide whether the action belongs to an existing section and whether it must use the shared exclusive runner. Document any intentional exception like thumbnail cancellation.
3. Choose `setGlobalLoading` deliberately. Do not confuse the global settings lock with the per-section loading/progress state or library gallery loading.
4. If the backend emits progress, add a non-overlapping matcher, translated known phases, raw-message fallback coverage, and guaranteed listener cleanup.
5. Define native-picker cancellation, in-app confirmation, locked close behavior, and the point at which pending confirmation state is cleared.
6. For destructive/import work, keep frontend orchestration here and update [data safety and portability](data-safety-and-portability.md) for backend atomicity, rollback, archive, and filesystem guarantees.
7. Update every affected cache deliberately: assets/query pages, known tags, scan roots, duplicate results, and selection state. Amend the refresh/reset matrix when behavior changes.
8. For duplicate actions, preserve staged-action validation, delete confirmation for mixed batches, deterministic execution order, and post-success duplicate rescan; add failure coverage if transactional behavior changes.
9. Preserve localized visible messages, dialog names, disabled states, and progress accessibility. Test Escape/backdrop behavior when adding another nested layer.
10. Run focused helper/model/component tests, the relevant `src/app/__tests__/runtimeIntegration.test.ts` cases, and a build for contract or composition changes.

## GPUI port: settings

The GPUI interface (`src-gpui/`, [ADR 0036](../adr/0036-gpui-second-adapter-in-its-own-workspace.md))
keeps the same contract with its own types:

- **Model.** `media_tagger_client::settings::Settings` is embedded in the runtime
  (`AppRuntime::settings`) and lives as long as the application, like `createSettings`.
  Commands travel as `RuntimeInput::Settings` (`RuntimeInput::settings(SettingsCommand)`).
  The runner's lock is a field of the model: a command that starts an operation while
  another runs is refused in the same turn, without a backend call and without changing a
  status. Statuses are stored untranslated (`StatusMessage`) and resolved with the current
  language each time they are drawn.
- **Progress.** A call that reports progress (`SettingsCall::progress`: rescans, bulk
  thumbnail renders, clear-library, and the startup scan) is subscribed through
  `progress::forward` on the UI thread before the call is spawned; the subscription is
  dropped when the call returns, before its reply is sent. A section accepts only the
  phases of its operation (`PhaseFilter`) and only while that operation runs.
- **Ends of operations.** Each operation ends after the refreshes the matrix below asks for
  (library refreshes are `LibraryInput::Refresh` with a ticket of the settings range,
  `SETTINGS_TICKET_BASE`; root listings are `list_scan_roots` calls whose canonical list
  the runtime publishes). After a success a failed refresh becomes the operation's error;
  after a failure the original error stays. The refreshes run concurrently rather than in
  the Solid `await` order.
- **Startup scan.** `RuntimeInput::Start` begins the startup scan as an operation of the
  scan section (`Settings::begin_startup`): the scan line shows the pending text and the
  scan's progress, and every other operation is refused until the scan and its refreshes
  have answered. The runtime hands the scan's answer to the runner
  (`Settings::startup_scanned`), which ends the operation as it ends a manual rescan: a
  launch without work ends at once with an empty line and refreshes nothing; a scan that
  found work reads the library and the roots again and then shows its summary, or, when
  one of those refreshes failed, the rescan error prefix with the refresh's error; a failed
  scan reads both again as well and keeps its own error whatever they answer
  (`scanOnStartup` of `createScanSettings.ts`).
- **Scan roots.** The runtime lists the roots at launch and publishes every canonical
  list a settings operation read (`SettingsEffect::Roots`). A list an operation published
  supersedes a listing of the runtime that is still on its way, as `rootsGeneration` does
  in `createScanSettings.ts`: a launch without startup work releases the runner while the
  launch's listing may still be out, and that listing, answering after folders were added,
  does not replace their roots.
- **Clear library.** Confirming closes the question, takes the runner's lock and puts up
  the mutation barrier (`LibraryInput::BeginMaintenance`); `clear_library_data` runs once
  the barrier is granted, and `LibraryInput::EndMaintenance` with `LibraryReset::Cleared`
  follows whatever the result, before the roots (and, after a failure, the library) are
  read again.
- **Folder dialog and links.** "Choose folder" takes the lock and asks the adapter for the
  folder dialog (`AppRuntime::take_folder_picker_request`); the GPUI runtime opens
  `App::prompt_for_paths` (the XDG portal on Linux) and answers with
  `SettingsInput::FoldersPicked`. A dialog that closes without an answer counts as
  cancelled. The dialog has GPUI's title, not ours (see "File dialogs" below). The adding
  itself is one background job: the roots before, `add_scan_root` for each chosen path,
  the roots after.
- **Links of the About section.** A click asks the application's opener
  (`media_tagger_gpui::opener`) on a background thread and disables both buttons until it
  answers, as `openLink` of `AboutSection.tsx` does (`settings::about::LinkOpening`, state
  of the page). The opener makes the call the Tauri opener plugin makes,
  `open::that_detached`: it starts `xdg-open`, `gio open`, `gnome-open` or `kde-open`,
  whichever is found first, detached, and fails when none could be started. It takes
  `https` addresses only; the section has two, the repository and its issue tracker, as
  the Tauri capability allows nothing else. A link that could not be opened leaves the
  message `settings.about.openError` (an alert, in the error colour) and its address in a
  read-only text field named `settings.about.linkAddress`, below the buttons, until the
  next link is asked for; the field has the frame of every `input`, takes the focus, a
  selection and a copy, and no change. The button that had the focus gets it back with the
  answer, because a disabled button of the GPUI interface gives the focus up. GPUI's own
  `App::open_url` is not used here: it answers nothing
  ([ADR 0052](../adr/0052-gpui-about-links-open-through-an-opener-that-answers.md)). The
  opener is installed when the application starts (`window::run_until_closed`); a page
  without one, as in a test that installs none, shows the address.
- **File dialogs.** The model asks for every dialog with the title and the file filter of
  the Tauri page (`FolderPickerRequest::title_key`, `PathDialogRequest::title`, the extension
  of `PathDialogKind`): "Select media folder", "Export tags CSV" and "Import tags CSV" with
  `*.csv`, "Export DB backup archive" and "Select DB backup archive" with `*.zip`, and
  "Choose folder: <root>" for a root of a backup. The adapter cannot pass them on: the
  pinned GPUI names its portal dialogs itself ("Open Folder", "Open File", "Save File")
  and sends no filter, and `PathPromptOptions` has only `files`, `directories`,
  `multiple` and `prompt`, which becomes the label of the accept button
  (`crates/gpui/src/platform.rs` lines 2963 to 2972 and
  `crates/gpui_linux/src/linux/platform.rs` lines 819 to 945 of the pinned commit). The
  adapter leaves `prompt` empty, as the Tauri dialogs keep the toolkit's button label, and
  does not call the portal itself ([ADR 0054](../adr/0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md)). So a GPUI dialog shows every file, and what
  it is for is said by the section's line while it is open.
- **Video tools.** Read once when the runtime starts, as the Solid scan settings read them
  when the runtime is made; a failed read shows both tools missing.
- **Import and export.** The four actions are operations of the same runner
  (`settings::model::data`). Each takes the lock and asks the adapter for a file dialog
  (`AppRuntime::take_path_dialog_request`, answered with `SettingsInput::PathPicked`); a
  dialog closed without a file ends the operation with its cancellation line and without
  a backend call, and a dialog that cannot open is the operation's error. An export sends
  the chosen path and shows its summary; nothing is refreshed. A CSV import puts up the
  mutation barrier (`LibraryInput::BeginMaintenance`) once the file is chosen and calls
  `import_tags_csv` only when the barrier is granted, so a tag write already in flight
  ends first and new ones are refused; whatever the import answers,
  `LibraryInput::EndMaintenance` with `LibraryReset::Identity` follows before the library
  is read again, and the summary is shown only after a refresh that succeeded. The
  platform's dialogs (`App::prompt_for_new_path`, `App::prompt_for_paths`; the XDG portal
  on Linux) have GPUI's titles and no file filter (see "File dialogs" above). A save
  dialog starts in the home folder with the default name
  `tags-export-YYYY-MM-DD_HH-mm.csv` or `media-backup-YYYY-MM-DD_HH-mm.zip`, in local
  time as `formatExportTimestamp` writes it. The name is a function of the clock it is
  given (`settings::transfer::export_file_name_at` with an `ExportClock`: seconds since
  1970 and the offset of the time zone); the adapter reads that clock off the UI thread,
  the offset with `chrono`, which reads `TZ` or `/etc/localtime` in this process and no
  other program ([ADR 0055](../adr/0055-gpui-local-time-of-an-export-name-read-in-process-with-chrono.md)). Without a time zone the offset is zero. The name is in UTC when the lookup has no single offset for the moment or panics, which `chrono` 0.4.42 does for an offset of a day or more (a hand-set `TZ` such as `UTC-24` or a crafted zone file; real zone data has none); the lookup runs under `media::guarded`, so the panic does not end the application.
- **Restore.** Two operations with the confirmation between them, as in
  `createImportExportSettings.ts`. The first chooses the archive, calls
  `inspect_db_bundle` and, when the archive needs it, asks for one folder per root in the
  archive's order; because the folder dialog cannot carry a title, the section's line
  reads "Choose folder: <root>" while each of those dialogs is open (the Tauri page keeps
  its pending line and puts the root into the dialog's title). Cancelling any dialog
  stores nothing. When every root has its folder the archive and the mappings are stored
  (`Settings::pending_import_db_source`), the lock is released and the overwrite
  confirmation opens. Confirm takes the stored values before anything runs, so a second
  Confirm finds nothing, puts up the mutation barrier and calls `import_db_bundle` once it
  is granted; `LibraryInput::EndMaintenance` with `LibraryReset::Restored` follows
  whatever the restore answers, then the roots and the library are read again. The stored
  restore is given up by Cancel (Escape and a press beside the dialog are the same
  command, refused while an operation runs), by the start of another choice of an archive
  (`pick_bundle`: the confirmation can only ever restore the archive chosen last, however
  the new choice ends) and when the page is left (`Settings::page_left`, on
  `RuntimeInput::CloseSettings`). The open confirmation covers the page and takes Escape,
  so no input of the user leaves the page with it; the last rule is for any other way out,
  and differs from the Solid controller, whose stored restore would outlive the page.
- **Failures of the worker.** Every backend call of a settings operation runs through
  `Dispatch::call`, which answers the model exactly once: a call that panics, or a task
  the executor dropped, comes back as that call's `WorkerFailed` error. The operation then
  ends on its normal failure path, as a Tauri command whose promise rejects does through
  the `finally` blocks of the Solid controllers: the error line, the lock released, and
  for CSV import, restore and clear-library `LibraryInput::EndMaintenance` with the
  operation's reset and the refreshes.
- **Duplicates.** "Start" opens the resolver and scans (`find_duplicate_assets` with its
  `duplicates-scan` progress; not maintenance of the gallery). The model keeps the scan's
  groups, counts and revision; `Settings::duplicate_scan_generation` advances with every
  result that replaced them. The resolver's form
  (`settings::duplicates::DuplicateResolver`: the rename drafts and one staged change per
  asset) belongs to the page: it starts over when the dialog opens or the generation
  changes, and goes with the page. "Save all" is enabled only while no operation runs,
  something is staged and `validate_changes` passes; the model does not repeat that
  validation, it only refuses an empty name and an asset the scan does not know, and the
  backend validates the whole batch again. A batch without a delete runs at once; one with
  a delete is stored (`Settings::pending_duplicate_delete`) and runs only after its
  confirmation, which lies over the resolver. One `apply_duplicate_resolution_batch`
  request carries the scan's revision and the path and record version the scan saw of
  each asset. After a structured result the library is read again and the duplicates are
  scanned again, both best effort, and the line then says committed (with the count of
  files that were already missing), rolled back, or recovery required with the reported
  paths; a rejected batch is an error without refresh or rescan. The groups are a virtual
  list (GPUI's `list`): only the rows near the visible part are drawn and ask for their
  previews, which are thumbnails of the runtime's pipeline (`Thumbnails::sync_resolver`).
  The open dialog hands the pipeline the previews of each frame it draws, so a frame
  without a card (a rescan that found nothing) asks for none and keeps none pinned, also
  while the resolver stays open.
  A row is a group, or a run of at most eight files (`layout::resolver::ROW_ASSETS`) of a
  larger group (`settings::duplicates::resolver_rows`); the rows of one group join into
  one card, the first with the group's name. So the cards built, the rename fields kept
  and the previews requested and pinned follow what is near the visible part and not the
  size of a group or the files scrolled past: one file name can be in a library thousands
  of times, and the scan lists the largest group first. After each frame the page drops
  the rename field (a `TextInput` entity with its window focus listeners and theme
  observer) of every card the frame did not draw; the draft stays in
  `DuplicateResolver`, and the field is made again from it when its row comes back. A
  focused field whose row scrolled away goes too, after the window took the focus back
  (`on_focus_lost`), as the Tauri list unmounts it. The rename field is a
  `TextInput` without a frame of its own (`FieldChrome::Framed`) in a frame the card draws (`SettingsView::rename_field`,
  `layout::resolver::INPUT_*`), because the card's classes (`input input-sm h-10 border
  border-base-content/20 bg-base-100/70`) replace the frame of the stylesheet's `input`
  with daisyUI's: 12 px text, a 20 % border on a 70 % fill, no shadow, and a 2 px outline
  in the base content colour 2 px off the border while the field has the focus. A disabled
  field is dimmed once, frame and text, by the 0.55 of `input:disabled`, and its text is
  40 % of the base content as daisyUI's `.input:disabled` makes it (0.22 in all). The page is drawn again on every frame while a preview
  shows its loader, so nothing walks all groups per frame: the validation of the staged
  changes, the count of files and whether a group is resolved are worked out once per
  scan generation and per `DuplicateResolver::revision`, which advances with what is
  staged (the `createMemo`s of `createDuplicateResolver.ts`).
  "Generate UUID" writes a version 4 UUID from the standard library's per-process hash
  keys, which is enough for a file name and is not a cryptographic source.
- **Page.** `media_tagger_gpui::views::settings::SettingsView` is made anew each time the
  page opens and keeps only what the Solid page loses on unmount: the scroll position, the
  expanded root list, the open language list, the open legal texts and the address of a
  link that could not be opened. Its scrolled
  container's children are exactly the seven sections, so the scroll handle knows each
  section's top; the navigation is drawn where the Tauri page's sticky navigation stays
  (96 px from the top of the window) and marks the section whose top has passed 120 px, or
  About at the end of the page (`settings::navigation`). A navigation link's icon is
  20 px (`UiIcon` keeps its own `h-5 w-5` over the link's `h-4 w-4`), which makes a link
  40 px high. Activating a link, by pointer or by keyboard, moves the focus to its section
  (`SettingsView::activate_section`; the sections are focusable without being tab stops,
  as `tabindex="-1"` in `SettingsPanel.tsx`) and scrolls the section to 96 px from the top,
  or as far as the page goes. What is marked afterwards follows the two handlers of
  `SettingsNavigation.tsx` (`settings::navigation::NavigationMark`): a click that moved
  the page is followed by the scroll event, which marks by position, so a section the
  page ends before ("Danger zone" in a 900 px window) leaves About marked; a click that
  moved nothing marks its own section until the page scrolls or the window is resized.
  A window that only moves is not resized: GPUI tells a bounds observer of a move as
  well, so the mark compares the size of the viewport and keeps the clicked section
  while it is the same (`NavigationMark::window_bounds_changed`).
  The scroll of a navigation link is a jump in both interfaces: `SettingsNavigation.tsx`
  asks for `behavior: "instant"`, and no rule of the stylesheet makes a scroll smooth.
  The one scroll the Tauri page animates is that of a page opened by "Add first folder":
  `ScanSettingsSection.tsx` brings the highlighted scan section to the middle of the page
  once, when the page is made (`scrollIntoView({ behavior: reduceMotion ? "auto" :
  "smooth", block: "center" })`). The GPUI page does the same in the first frame that
  knows where the section lies (`SettingsView::drive_scroll`,
  `settings::scroll::center_scroll_target`), with WebKit's timing for a scroll made by
  code (`settings::scroll`: the distance at 1,000 px a second, 200 ms at most, the CSS
  `ease` curve; read from `ScrollAnimationSmooth.cpp` and `TimingFunction.h` of WebKit's
  main branch on 2026-11-28, not measured in the WebKitGTK the application runs on), and
  at once with reduced motion or for a scroll of no length. A jump at every distance would
  match most of the distances the page can move (a scroll of 16 px lasts 16 ms) but not a
  low window, and an animated navigation click would make the page differ from the Tauri
  page. `ScrollAnimator` is a function of the time it is told; the page
  asks for a frame only while the scroll runs, and the scroll ends where it is when
  anything else moved the page (a wheel turn, the scrollbar, a click on the navigation).
  The navigation marks by position throughout. The page moves only when the middle of
  the scan section lies below the middle of the window (a low window, long texts);
  otherwise it stays at its top in both interfaces.
  The next Tab reaches the section's first control,
  and the section draws the focus ring as `:focus-visible` does: after a key, kept through
  pointer moves until a press (`ui::focus_visible`, ADR 0056). Tab goes through
  the header, the navigation links and then the sections' controls, the order of the Tauri
  page's DOM: the navigation is drawn before the scrolled sections, and GPUI's tab order
  is the drawing order. Below the last
  section the page keeps 48 px (`pb-4` of the panel and `pb-8` of the page view). The
  import/export and duplicate sections (`views/settings/import_export.rs`,
  `views/settings/duplicates.rs`) lie below the first screen of a 900 px window. The page
  also keeps the form of the duplicate resolver. The five dialogs are `ModalState` dialogs
  that follow the model: the two confirmations of the scan and danger sections
  (`remove_root_confirm`, `clear_confirm_open`), the resolver
  (`duplicate_dialog_open`), the delete confirmation drawn over it
  (`pending_duplicate_delete`) and the overwrite confirmation of a restore
  (`pending_import_db_source`); Escape and the backdrop close them only while no operation
  runs, and their buttons are disabled meanwhile. Escape goes to the dialog on top and to
  nothing under it: the delete confirmation closes and the resolver stays, a dialog closes
  and the page stays, and a dialog that is locked keeps the page as well; with no dialog
  open Escape is the page's, also while an operation runs (`App.tsx` registers
  `closeSettings` without a lock check). A dialog's heading is 18 px on a 27 px line (an
  `h3` without a size class, `layout::dialog`). A dialog that was closed stays drawn and
  takes the pointer until its 100 ms fade has ended.
- **Scrollbars.** The page, each unfolded legal text and the resolver's list show the
  [overlay scrollbar](../frontend/architecture-and-ui-conventions.md#gpui-port-theme-controls-and-overlays)
  after a scroll or a pointer move over them. The page's bar spans the scrolling body below
  the header. The resolver's list is virtual: its thumb stands for all groups, with the rows
  not yet measured at their estimated height, and a press at the end of its track goes to
  the last group. An unfolded text that is folded and unfolded again starts at its top.
- **Tooltips.** The Back button shows `common.back` and the path of a scan root shows the
  whole path while the pointer rests on it, as the Solid `title` attributes do; the row cuts
  a long path short
  ([tooltips](../frontend/architecture-and-ui-conventions.md#gpui-port-theme-controls-and-overlays)).
- **Tests.** `src-gpui/crates/media_tagger_client/tests/settings_core.rs`,
  `settings_ported.rs`, `settings_data.rs` (import/export, restore and duplicates,
  with the scripted backend and, for the destructive flows, the real core on a fresh
  temporary profile and fresh temporary media) and `settings_data_ported.rs` (the
  TypeScript cases of those two sections at the model layer),
  `src-gpui/crates/media_tagger_gpui/tests/settings_window.rs`, `settings_ported.rs`,
  `settings_data_window.rs` and `settings_data_ported.rs` (their view halves), and the
  comparison scenarios `settings-scan`,
  `settings-appearance-language`, `settings-danger-about`, `settings-import-export`,
  `settings-duplicates` and `duplicates-resolver`. A scenario's navigation
  click is made once the launch's work has ended and the page it left is laid out
  (`Runtime::scripted_settings_section`), as the Tauri steps click on a settled page; the
  two duplicate scenarios then make "Start", and `settings-duplicates` closes the resolver
  once the scan has answered (`Runtime::scripted_section_clicked`).

## Test map

- `src/features/settings/__tests__/createSettingsActions.test.tsx` covers root add/remove/rescan, progress updates, cross-section exclusion, thumbnail summaries/cancel errors, clear-library, picker cancellation, duplicate scan/basic validation, CSV import, and bundle export.
- `src/features/settings/__tests__/createSettingsActionsConfirmFlow.test.tsx` covers cancel/confirm ordering for mixed duplicate deletion and database-bundle overwrite.
- `src/features/settings/__tests__/operationStateService.test.ts`, `progressService.test.ts`, and `duplicateValidationService.test.ts` cover ready state, progress formatting/matchers, thumbnail summaries, file-name validation, case-insensitive collisions, unknown assets, and touched-group rules.
- `src/features/settings/__tests__/statusLanguage.test.tsx` covers section status lines (ready, pending, progress, summary, error) following a language switch and the startup-scan toggle returning to the saved value after a failed save.
- `src/features/settings/__tests__/createDuplicateResolver.test.tsx` covers rename draft updates and queue/delete toggling.
- `src/features/settings/__tests__` covers panel wiring, operation-status rendering, destructive-dialog controls, and resolver staging/locking; the same directory covers section callbacks and locked disabled states.
- `src/app/__tests__/shell.test.tsx` covers settings navigation, Back/Escape, the first-folder highlight, themes and ordered language choices. `runtimeIntegration.test.ts` composes real settings/library/lightbox/bulk models for CSV draining/invalidation and cleared-ID reuse. Export names and cross-section locks live in the settings model suites.

`operationSafety.test.tsx` and the settings model tests cover listener-registration failure, late registration/disposal, phase filtering, translated JSON/backend errors, synchronous exclusion, cancellation, root mapping, and uncertain maintenance rejection with the actual metadata barrier. Desktop checks cover nested duplicate confirmations and persistence. Exhaustive focus transitions and every backend partial-failure case remain outside this frontend coverage.

## Language card verification

The focused `src/app/__tests__/shell.test.tsx` and `SettingsPanel` tests cover theme
selection, ordered language options, callbacks, and navigation focus. The opt-in desktop
spec checks both cards in English and Polish at 1440, 600, and 320 pixels, including
responsive placement, preview height, immediate switching, and persistence after reload.
Run it on a private X11 display with temporary XDG directories as described in
[desktop testing](../development/testing.md#real-desktop-e2e):

```sh
unset WAYLAND_DISPLAY; export GDK_BACKEND=x11
dbus-run-session -- xvfb-run -a -s '-screen 0 1440x1100x24 -nolisten tcp' \
  sh -c 'export MEDIATAGGER_NATIVE_DISPLAY="$DISPLAY"; MEDIATAGGER_SETTINGS_LANGUAGE=1 exec bun run test:e2e:tauri --spec e2e/specs/settings-language.e2e.js'
```

Its screenshot guard refuses to run unless `MEDIATAGGER_NATIVE_DISPLAY` names the private Xvfb display.

Screenshots stay under ignored `artifacts/settings-language/`.

## About, legal texts and external links

`sections/AboutSection.tsx` is the last settings section, with the `settings-about`
navigation target and the same focus/scroll behavior as other sections. It reads the
publisher name and repository from `packaging/flatpak/publisher.json`, and the build
version and license identifier from `package.json`. The root `LICENSE` and `PRIVACY.md`
are bundled as raw text in native disclosure blocks, available offline in English.
Short UI text is localized in all supported languages.

Source and contact buttons call the official Tauri Opener `openUrl` after a click.
Only the repository URL and its subpages are allowed by the main-window capability;
there is no general URL/file opening permission or added Flatpak network permission.
Automatic plugin interception of HTML links is disabled. A failed launch displays a
localized message and a read-only address field for manual selection and copying. Opening is local component state and does not acquire the settings
operation lock. Component tests cover metadata, exact document text, navigation and
opener success/failure; desktop verification is needed to prove the native handoff.
