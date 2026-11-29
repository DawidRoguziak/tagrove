# Lightbox

Implementation entry points: [selection lifecycle](../../src/features/lightbox/createLightbox.ts), [modal composition](../../src/features/lightbox/LightboxModal.tsx), [native session model](../../src/features/lightbox/video/createNativeVideoSession.ts), [native playback](../../src-tauri/src/video/player.rs), [GTK surface](../../src-tauri/src/video/surface.rs).

The lightbox is the selected-asset workspace layered over the gallery. It owns full-media presentation, per-asset editing, deletion confirmation, image transforms, video playback, fullscreen, and keyboard navigation. Selection and mutation state live above the modal in `createLightbox`; `LightboxModal` and its presentation models own transient interaction state.

Original images and GIFs load through the asset protocol with `crossorigin="anonymous"`,
matching thumbnail requests. WebKitGTK requires this CORS mode from the HTTP development
origin. The shared failure message says that the image could not be displayed; it does
not imply that the selected file is a GIF.

Related documentation:

- [Library query and gallery](library-query-and-gallery.md) describes query sessions, summary objects, the global index, and the paged frontend cache used by lightbox navigation.
- [Search, tags, and media groups](search-tags-and-media-groups.md) defines tag normalization, favorites, and group semantics shared with the lightbox editors.
- [IPC contract](../architecture/ipc-contract.md) covers the Tauri command boundary and camel-case request payloads.
- [Frontend architecture and UI conventions](../frontend/architecture-and-ui-conventions.md) defines model, component, platform, modal, and accessibility responsibilities.
- [Database](database.md) covers library revisions changed by lightbox mutations.
- [Thumbnails](thumbnails.md) covers gallery previews; the lightbox itself loads the original media URL rather than a thumbnail.

The tagging panel uses the shared `TagEditor` with chips and input inside one border. It retains the 200px scrolling limit, wraps long names, and keeps the focused input visible. The input has an accessible Add tag name without a separate visible label. Empty editable fields show the existing placeholder; details-loading status and retry controls remain outside the field. Autosave and draft ownership remain in the lightbox model.

## Frontend owners

`src/features/lightbox/createLightbox.ts` owns selection, position recovery, tag-save intents
and group drafts at application lifetime. It consumes the shared library's bounded details
cache and mutation coordinator. Rapid navigation advances a synchronous global target;
query refresh resolves the current ID in the new session without walking intervening pages.
A changed metadata generation causes a current detail read to wait for writes and refetch.
Identity reset closes the selection and discards retained save intents.

`LightboxModal.tsx` owns the mounted image/GIF/video presentation, inline confirmation, tag input,
clipboard feedback, sidebar choice and activity timer. It uses the shared tag editor and
layer manager. The presence owner retains all displayed model values during exit, while
logical close releases keyboard and background locks. Navigation retains the shell and
opening animation; closing and reopening starts a fresh presentation owner. The application
captures the gallery focus target before loading the lazy view.

`image/createImageControls.ts` uses the pure fit, zoom and pan calculations in `lightboxPanZoomService.ts`. It
measures the viewport, coalesces transform writes per frame, and releases pointer capture,
observers, listeners and frames with its owner. Metadata-only updates retain image/GIF DOM
and zoom. `video/createNativeVideoSession.ts` owns native playback through the existing platform
wrappers. Its session identity changes only for asset, activation or container changes;
translated labels and callbacks update without reopening. It buffers the latest early event
per type, accepts the returned session ID, cancels pending opens and closes late sessions
when their presentation owner retires. Bounds requests serialize and retain the latest pending
measurement. The sidebar waits for acknowledged clearance; narrow drawers hide the media
column through their exit before restoring trigger focus. Native fullscreen keeps the same
player node and session, removes the top reservation, and hides DOM action panels.

Logical close disposes native playback before the retained modal fades. The player publishes
explicit string values for boolean snapshot data attributes, preserving their reference
contract. Native controls, persistence and decoding remain owned by the Rust/GTK backend.

## Ownership and composition

`createAppRuntime` creates `createLibrary` and supplies it to `createLightbox`. The model consumes query accessors, shared details/tags and mutation commands, and is exposed as `runtime.lightbox`. `App` activates the lazy `LightboxModal` on first selection and keeps its presence owner mounted so closing fades can finish.

The runtime path is:

1. A gallery tile calls `runtime.lightbox.select(summaryAsset, index)`.
2. `createLightbox` sets its current selection synchronously and publishes reactive state so the modal opens without waiting for IPC.
3. It loads through `library.details.load(asset.id)` and replaces the summary with `AssetDetails` if that request is still current. Until a complete tag list is available from details or the shared authoritative tag state, tag editing is disabled.
4. `LightboxModal` delegates persistent edits back to `createLightbox`; local models and components manage panels, confirmation, clipboard feedback, media transforms, fullscreen, and shortcuts. Detail-load failure and tag-save failure are displayed and retried independently.

At widths of at least 768 px the modal initially shows the media stage beside the action sidebar. Below 768 px the sidebar starts as a closed right drawer. Both layouts allow the sidebar to slide off the right edge in 200 ms, with reduced motion respected. The covered media controls and action island are inert while the drawer is open. An explicit open/closed choice survives asset navigation and resizing until the lightbox closes; without a choice the default follows the breakpoint. Editors remain mounted while collapsed. The sidebar uses shrinkable grid tracks, wraps long tags, scrolls vertically, and keeps actions reachable. Shell height stays within the viewport. Desktop minimum window dimensions remain unchanged.

An open sidebar keeps Close preview beside the collapse arrow in its header.
A collapsed sidebar leaves a reopen button floating at the media column's top
right, alongside Close preview. Images and GIFs sit underneath these controls. Windowed
native video reserves 44px above the surface so GTK cannot cover either button. This
space uses the media background without a divider; video fullscreen removes it and hides
the controls. The filename remains in the dialog's accessible name and sidebar information. The sidebar remains mounted, inert and aria-hidden while hidden. Opening
moves focus into the panel after GTK acknowledges bounds that leave it clear. Keyboard
collapse returns focus to the trigger. In a narrow video layout, restoration waits for
the closing transition to reveal the media column that contains the trigger. Delete confirmation and pending deletion prevent
collapse. `createLightboxSidebar` in `createLightboxPresentation.ts` retains occupied space through
the closing transition. `LightboxModal` owns selection-scoped information and confirmation state.

Group drafts live in `createLightbox`. Selected-ID changes initialize fields; canonical arrivals update untouched fields and preserve dirty ones. The same model owns asynchronous global-index navigation and favorite/group pending state; `library.mutations` owns persistence. Favorite, group and tag writes for one asset share the per-asset write queue, so a write behind another pending write waits instead of failing. A genuine backend rejection still shows the existing failure UI.

Complete detail responses and adjacent prefetches must pass metadata-generation validation. An old favorite, group, path, or tag snapshot cannot enter the details cache by overlaying only its tags. Current selection reads wait for mutation settlement and re-fetch when their generation changed. Detail cache entries carry generation stamps as well as the identity epoch.

## Summary-to-details selection lifecycle

The query cache stores `AssetSummary` objects verbatim. Selecting a tile builds a `SelectedAsset` view: `path` starts as the summary's `preview_path` (a valid source for GIF and video; null for ordinary images), `size_bytes` starts as null, and tags are empty. Kind, dimensions, duration, favorite state, media group, and thumbnail fields come from the summary. The media stage never guesses a source from the file name. It renders a loading placeholder while the view has no verified path, and a failed detail read then renders a failure notice. GIF/video summaries already carry a verified preview path, so the lightbox can present that source before complete details arrive; a later detail failure appears alongside the media. The empty tag list is never authoritative; while the complete tag base is unknown the tag input and chip removal are disabled. A null or rejected `getAssetDetails` result shows the loading error and Retry action; successful Retry, or a canonical mutation published by bulk, unlocks editing. A range-selection write (`enqueueLibraryMutation`) drops every cached tag list when it starts and again when it ends, including one read while it ran. When the selected asset loses its complete tag list while its details are `ready`, `createLightbox` shows the tag-loading notice, waits until no metadata write is admitted, and re-reads details once, so editing unlocks with the post-write tags. A save queued behind that write fails because its base was dropped; it keeps its chips and its Retry rebases onto the re-read tags. The same holds for an edit coalesced behind a pending save when a range write is admitted as that save's turn is released, before its promise settles: the edit was never sent, so it shows the failed state with Retry instead of an idle editor that looks saved, also when the lightbox is reopened on that asset later.

Every `select` call, including close, increments `selectionRequest`. A detail response may replace `selected` only when its captured request ID still equals the current request ID. Consequently, a slow response for A cannot replace B or reopen a closed lightbox. The request is not cancelled at the transport layer.

Successful current details are stored in the library-owned `createDetailsCache`, one 256-entry LRU shared with bulk. Pending reads for the same ID share one promise. Each entry carries the tag-state identity epoch at insertion time: an entry stamped with an older epoch is discarded on lookup, and starting a new asset-query session (`queryEpoch`) clears the whole map so reused IDs cannot serve rows from before a restore or rescan. Their `tags` field is overlaid from shell-owned `createAssetTagState`, which stores the latest complete canonical list plus that identity epoch and per-asset generation. A mutation exclusively acquires the asset before IPC begins, advances the generation, remains an active read barrier while pending, and advances again when it settles. A second lightbox/bulk writer cannot acquire the same asset and therefore sends no IPC. Details started before or during the write cannot publish. Only detail-complete records (real path and byte size) may enter the cache; a cached ID reselects without another details request. After a successful current details fetch or a cached selection, when the selected index is known, the model calculates distinct previous and next global indices with modulo arithmetic, resolves those summaries through `getAssetAtAsync`, and fetches their details into the same map. Prefetch is skipped for a one-item result and for an adjacent ID already in the details map.

Selected-ID changes initialize group drafts. Later canonical arrivals update untouched fields and preserve dirty group drafts; tag intents retain unsaved edits:

- tags remain a normalized `string[]`; whitespace and CSV delimiters are invalid inside a tag;
- a null group key becomes an empty string;
- a null group order becomes an empty string, otherwise it is stringified;
- closing clears all three editors and the selected global index.

## Global navigation and library synchronization

Selection records a global result index supplied by navigation or discovered by `getAssetIndex`. Arrow navigation uses the query's total count, not the currently materialized `assets` array. Previous is `(index - 1 + count) % count`; next is `(index + 1) % count`. Each key press synchronously advances a separate target index before page loading starts, so rapid presses accumulate rather than repeatedly calculating from the last committed selection. Each lookup captures a navigation request ID, and only the latest request may call `select` (`createLightbox.ts`); direct selection, close, deletion, and identity reset invalidate pending navigation. `getAssetAtAsync` returns a cached page entry or loads the page containing the target, so navigation crosses page boundaries and wraps from first to last and last to first. Navigation is inert when the index is unknown or the result count is zero.

When a target page fails or returns no record, navigation rolls its pending index back to the committed selected index (not to an earlier press's uncommitted target), retains the failed target, and shows the localized navigation failure with Retry. This includes a page blocked by an earlier adjacent prefetch failure. Retry clears only that target page's failure and loads it again in the existing query session; another failure remains visible. Cached Previous/Next stays usable. New navigation, direct selection, close, query refresh and disposal retire the retry intent or its response. Position-lookup recovery still refreshes the query and resolves the selected ID. A query refresh invalidates pending navigation immediately and shows a localized “Finding this photo in the results…” notice. Once the new session is ready, selection first checks its sparse cache, then resolves an uncached photo through `getAssetPosition`. The backend searches its ordered ID snapshot; the frontend does not fetch every intervening page.

A resolved index enables Next/Previous in the new order. A missing photo stays open with a notice explaining that it no longer belongs to the results, including when the query has zero matches. A failed lookup or refresh shows Retry, which refreshes the query and resolves the position again. Keys do not navigate while the position is unresolved. Another refresh, selection, close, or unmount invalidates the outstanding position response. A query that no longer contains the selected ID leaves the lightbox open with missing-position feedback.

`createLightbox` also watches the library cache for the selected ID. When a matching summary changes, it merges that summary into the selected details while preserving the current full `path` and `size_bytes`. It preserves current tags when the summary has no tags, because query summaries do not carry tags. An equality check over every displayed field avoids a redundant state update. Absence from cached pages does not close the lightbox. A committed deletion or library identity reset explicitly closes the affected selection.

This synchronization makes the selected object and its editors follow local cache mutations. The mutation helpers additionally use ID-checked selected-state updaters, so a response started for A cannot overwrite B after the user navigates.

## Persistent edits and refresh rules

All lightbox mutations are backend-first: the action awaits its API command before updating frontend state. If the command rejects, local state is not intentionally changed.

| Operation | Backend command | Local update after success | Follow-up |
| --- | --- | --- | --- |
| Add/remove tags | `set_asset_tags` | Publish canonical tags to the shared coordinator, details cache, and still-matching selection | Best-effort mutation-aware known-tag refresh; apply the returned query impact to the filter active at commit |
| Toggle favorite | `set_asset_favorite` | Replace `is_favorite` in both places | Refresh the query only when removing a favorite while the applied favorites-only filter is active |
| Apply media group | `set_asset_media_group` | Patch loaded summaries, matching selection, and cached details | The selection controller starts a fresh query because grouping changes order and adjacency |
| Delete | `delete_asset` | Remove the ID from loaded pages and close the matching selection after a committed structured result | Start best-effort known-tag and query refreshes; refresh failure does not relabel the committed delete |

Accepted tag saves use the shell's shared impact predicate: `none` preserves the query, `all` refreshes, and `tags` refreshes only when changed names intersect included/excluded names or an exact-count filter sees a count change. Same-count replacements preserve count-filter sessions. Obsolete and failed saves do not trigger success-driven refreshes. Stable callbacks read the latest applied filter after pending writes finish.

Tag chips are the draft model: tags are trimmed, lowercased, de-duplicated, and empty values are discarded. `createLightbox` is the only owner of save serialization/coalescing; the mounted tag panel and `TagEditor` manage input interaction and delegation. A replacement is guarded unless the shared complete tag base is known, and its exclusive coordinator mutation token is acquired from the per-asset write queue before calling `set_asset_tags`. A save queued behind another writer stays pending; when it starts, an add/remove intent whose base changed meanwhile is rebased onto the canonical tags and the merged list is sent, without Retry. An invalid tag (whitespace, comma, semicolon or control character) keeps the draft and shows the shared tag-validation alert; nothing is saved. Save failure keeps unsaved chips visible and exposes its own Retry, while success publishes canonical response tags before patching the details cache and passing `vocabulary_changed` to the best-effort known-tag refresh callback. A current vocabulary skips unchanged saves; a failed refresh remains dirty and retries on the next accepted save. Adding a draft or removing a chip immediately updates the editor and starts a save; merely typing a draft does not save. Known-tag suggestions exclude already-selected tags case-insensitively. A successful add clears and refocuses the input.

Media-group apply trims the key and converts an empty key to null. The order uses a text field with a numeric keyboard hint and no native spinner arrows. Empty order becomes null. Nonempty edits must contain only digits and represent a positive safe integer, at most `9007199254740991`. Leading zeros are accepted and saved as the numeric value. Invalid typing or paste is rejected as a whole change without stripping characters. The field and Apply handler share validation; invalid preloaded drafts disable Apply and cannot be submitted. Existing stored orders remain visible and unchanged until explicitly edited or cleared. The generate button uses `crypto.randomUUID()` when available, with a timestamp/random fallback. Applying does not mutate the editor controls directly; the selected-object update rehydrates them.

Delete runs under the scan/thumbnail lock but never waits for a scan: when a scan or another combined workflow holds the scan lock, `delete_asset` rejects at once with the backend text `i18n:common.libraryBusy`, nothing is staged or written, and the confirmation shows the translated message with Cancel, Close and navigation usable; the user retries after the scan ([ADR 0022](../adr/0022-lightbox-delete-fails-fast-during-a-scan.md)). The pending state below therefore lasts only for the delete itself. An existing source is journaled and staged before one database/revision transaction; a missing source explicitly removes stale metadata. The frontend inspects `DeleteAssetSummary`: missing source and post-commit cleanup staging are announced separately, while a pre-commit filesystem rejection remains in the confirmation dialog and states that metadata was preserved.

Favorite pending ownership records the asset ID, identity epoch and number of queued
favorite writes. Closing and reopening within that epoch preserves pending state, which ends
when the last queued favorite write settles. A repeated toggle queues behind the pending one
and reverses its requested value. The heart button stays disabled during its own write as a
double-click guard. A reused ID in a new epoch is available for a new write, and an old
completion cannot publish state or release the newer operation.
After a favorite write succeeds, a Favorites-only refresh runs independently. Its failure
exposes query/navigation recovery while the saved favorite stays changed and the save-error
indicator stays clear. Retrying navigation refreshes the query without another favorite write.
A genuine write rejection still uses the favorite save-error indicator.

A delayed metadata save restores captured full details only within the same details-cache
generation. After Settings rename/rescan refreshes the query, reopening fetches current
path and size while retaining accepted canonical tags.

## Visual treatment

The media frame and inspector use the Obsidian Grove tokens in both themes. The fixed
340px inspector contains group editing, autosaved tags, expandable details and the inline
delete confirmation. Paths and metadata use bundled JetBrains Mono. Only available
size, dimension and duration values are shown.

GTK playback controls remain dark in both themes. Their buttons use 6px corners and
`#10B981` for seek progress and focus. Native session logic, gradient and control bounds
are unchanged.

## Toolbar, sidebar, confirmation, and clipboard

The media column contains the viewport and a centered action island below it, with
reopen and close controls floating at the top right only while the sidebar is collapsed.
Close preview moves into the open sidebar header and is disabled during pending deletion.
Favorite, reset zoom, fullscreen and delete
remain reachable with the inspector collapsed. The island wraps in narrow windows and
stays outside native GTK video bounds. Reset is disabled for video. Both native video and
image fullscreen use the existing fullscreen action. Image fullscreen retains the chrome;
native fullscreen hides it and preserves the prior sidebar choice when returning.

`createLightboxActivity.visible` controls the floating buttons and bottom action row. After
three seconds without activity they fade to zero opacity over 200 ms and stop receiving
pointer input. Reduced motion makes the opacity change immediate. Both stay mounted and
retain their layout space, including the native video's top clearance, so fading does not
resize media. The open sidebar and its header remain visible.

Hovering anywhere inside the bottom action island, including gaps and metadata, keeps
it visible and clickable. Surrounding row space does not hold it open. Top controls
still follow the inactivity timer. Leaving or cancelling the pointer restarts the normal
three-second countdown. Narrow-sidebar coverage and unmounting clear the hover state.

Actual pointer movement, pointer presses, wheel, scroll, keyboard input, and native-video
activity events reveal controls and restart the timer. Repeated movement events at unchanged
coordinates do not reset it. The first action also performs its normal function. Keyboard
input reveals controls before focus navigation; focus alone does not extend visibility.
Touch devices keep controls visible. Closing removes activity listeners and cancels the timer.

Information starts collapsed and its toggle lives only in the sidebar. Group editing precedes tagging and details. Suggestions
use the existing viewport portal. Navigation remains keyboard-driven across global results.

Below 768px the sidebar starts as a closed drawer, with width `min(340px, 100%)`. Scrim
and Escape close the drawer first. The covered media controls and action island are inert while the drawer is open. An explicit open/closed choice survives asset navigation
and resizing until the lightbox closes. Native fullscreen temporarily hides the drawer;
it does not discard that choice. Editors stay mounted while collapsed.

The group input row contains the input, Copy group name, and Generate UUID, in that order,
with 32px icon buttons. Group copy requires a nonempty trimmed editor key and clipboard availability. Success
shows confirmation for 1,600ms; selection/key changes, failure and unmount reset it.

Delete opens the panel and its existing inline confirmation. The input receives focus only
after the panel becomes available, including GTK bounds acknowledgement, and only once per
open, so a same-asset metadata write does not pull focus back from the tag input. Cancel clears
confirmation and restores focus to the bottom delete button on desktop or the drawer collapse control on narrow windows. Confirm is enabled when the typed text matches the localized
confirmation word (`lightbox.deleteConfirm.confirmWord`) after trimming, NFC normalization and
`toLocaleLowerCase` in the active language, so `YES`, `yes` and `Yes` (or `TAK`, `ДА`, `SÍ`) all
match while accents stay significant. The comparison deliberately avoids `localeCompare`, whose
base sensitivity does not fold case in WebKitGTK. The duplicate-submit guard, locked pending
state and error handling are unchanged.
The error text is backend display text and passes through `translateBackendText`
(`src/i18n/backendText.ts`) when it is rendered, so an `i18n:` key such as the busy-library
rejection follows the current language.
Escape dismisses confirmation before the drawer or lightbox, wherever focus is inside the
lightbox: the confirmation's own handler takes it inside the section, and otherwise the
lightbox layer's `onEscape` dismisses the open confirmation instead of the drawer or preview
(the native GTK `escape` intent does the same). While a delete is pending, Escape is ignored. A
committed delete closes the selection; a rejected pre-commit delete retains the confirmation and
error. A committed delete whose source file was missing already, or whose final cleanup
failed, also calls `window.alert` with `lightbox.deleteConfirm.sourceMissing` or
`lightbox.deleteConfirm.cleanupPending` (the recovery path). Tauri's dialog plugin replaces
`window.alert` by a message dialog of the toolkit and does not wait for it
(`tauri-plugin-dialog`, `guest-js/init.ts`): in the E2E build it was seen as a window of
its own with the application window's title, the text and one OK button, while the lightbox
had closed and the gallery showed the new result beneath it. It is not a WebDriver alert. Tag saves, favorite toggles and other metadata writes on the same asset republish the
selection under a new object identity but keep the confirmation, its typed word and the
Information panel open, because `LightboxContent` resets that state only when the selected ID
changes.

## Opening and closing presence

`App` activates the lazy `LightboxModal` on first selection and keeps that presence
owner mounted. It uses the same `createModalPresence` lifecycle as `UiModal`: a 75 ms
opacity entrance, an open state, a 50 ms opacity exit, then hidden. Local
`--modal-entrance` and `--modal-exit` tokens leave other animations unchanged. The backdrop
and DOM controls fade together. Image/GIF pixels also fade; native video pixels and
GTK controls retain their current startup and shutdown behavior. Reduced motion
skips both animations and the closing delay.

Clearing selection releases the layer manager and keyboard shortcuts immediately.
It also unmounts the native video player immediately, cancelling pending opens and
closing the session. The closing frame retains the displayed asset, editor props,
zoom/pan and shell layout. Its content is inert and hidden from accessibility APIs;
the backdrop intercepts pointer input until removal. Image fullscreen shells fade
in the browser top layer without resizing. Closing a native fullscreen video still
restores the window through the existing native session cleanup.

Navigation changes the asset inside the same open presence owner and never restarts
the fade. Closing and reopening cancels stale animation completion and fallback
timers, uses the new selection, and resets the lightbox session's local editor and
sidebar state. After the exit, the retained content unmounts and its references clear.

## Media presentation

Image and GIF source paths pass through `toMediaSrc`.

- `image` and `gif` use the same non-draggable `<img>` stage. GIF animation is browser-native, and both kinds receive the image fit, zoom, and pan behavior.
- The `<img>` is keyed by the asset activation generation. Changing asset ID, kind, or path mounts a fresh image, including on revisits, to prevent accelerated GIF timing after navigation in WebKit. Metadata edits, zoom, and unrelated renders keep the same image element. Only the image is replaced; the stage, sidebar, and modal presence persist.
- On a wide viewport the media stage occupies only the left shell column. `measureNativeVideoBounds` therefore reports a rect inside that column, so the native GTK surface cannot cover the sidebar's DOM controls. Opening the narrow drawer hides the video stage; its resize observer publishes zero bounds, which hides the native GTK surface until the drawer finishes closing. The windowed header and action island occupy rows above and below native bounds, including when the sidebar is collapsed. Sidebar opening waits for acknowledged native bounds that leave the panel clear. Besides the player container, the session observes the media stage as its layout root: the player is centered in the stage, so a sidebar toggle can move a height-limited video by half the 340 px column without changing the player's size, and ResizeObserver never reports such a position-only move on the container itself. A stage resize therefore republishes bounds, which acknowledges the reopened panel and keeps the GTK surface under the DOM player after the panel collapses. Native GTK pointer motion is observed in capture phase without consuming input and forwards session-scoped `pointerActivity` events, throttled to at most ten per second, to the same frontend idle timer. `createNativeVideoSession` reserves an open request before resolving an authorized video by asset ID, accepts events for its returned session, publishes measured bounds, and cancels pending opens and closes playback on unmount. Solid renders a plain container and no `<video>` or hidden control rail. Resize work keeps one outstanding request and only the latest pending measurement. Labels update through a separate command without restarting playback.
- The backend validates the SQLite row, video kind, canonical regular file, assigned roots, and symlink containment before passing the canonical path to libmpv (core use case `usecases::video::open_video_service` over `services::video_source_service`; the player stays in the Tauri adapter). One process-wide player uses `vo=libmpv`, `hwdec=auto-safe`, infinite looping, `video-timing-offset=0`, and `audio-fallback-to-null=yes`; the last two are explained under render scheduling and audio output below. Its remaining options keep it on that one file and are explained under reference blocking below. Each video autoplays from the beginning; volume, mute, and speed survive navigation until app exit. Startup defaults are volume 100, unmuted, and speed 1. GTK positions an input-pass-through `GLArea` above the WebView. The controls are a direct `GtkOverlay` child sized only to the bottom 88 px of the video rectangle, clamped to the video height for shorter surfaces, so they accept input without blocking the rest of the WebView. Both rows overlay the picture in windowed and fullscreen modes. A full-width seek bar sits above a button row with play/pause, mute, a 0–100% volume slider, and elapsed / duration time on the left, then flexible space before playback-rate and fullscreen controls on the right. Raising the volume unmutes playback; mute preserves the selected level. Unmuting at zero restores 100%. The volume slider supports pointer dragging and keyboard increments, and snapshot updates do not move its thumb during a drag. The fitted dimensions describe the complete decoded-video footprint; no separate DOM control rail is reserved below it. The controls use a transparent-to-dark gradient only for contrast rather than a bordered panel. The non-fullscreen video dialog keeps at least 20 px from every window edge, and its shell owns the only visible border, radius, and shadow. GTK receives authoritative playback snapshots from the same session as the Solid frontend. A single worker executes libmpv commands and consumes events. Initial pause/load commands are submitted asynchronously through the session event client; completion errors are consumed there, so initialization does not make synchronous libmpv calls while holding the mutex shared with GTK. The worker blocks on its command channel when there is no session. GTK rendering wakes from the existing bounded callback channel rather than a permanent 8 ms timer, and that wake-up runs at idle priority (render scheduling below); the controls timer is suspended without an active surface. Replacing a file stops the previous decoder and retires its event client before creating the next client. Paused, seeking, and buffering are independent properties. GTK callbacks enqueue commands without blocking the render thread. Seeking stays disabled until duration is known, and progress updates do not move the thumb during a drag. This avoids relying on WebKitGTK alpha compositing, which cannot reliably place DOM controls over a sibling native widget. The render context must be ready before libmpv receives `loadfile`.
- libmpv metadata events supply duration and intrinsic dimensions. Before that, selected dimensions are used; otherwise the aspect-ratio fallback is `16 / 9`. Native control labels follow the active i18next language. Picture-in-picture and remote playback are unavailable.

Image/GIF load failures, native-session open failures, and backend video error events replace the failed media with a localized alert. Every asset ID/kind/path activation receives a new generation, so A→B→A retries A and a late callback from the first A activation cannot fail the new one. Open tokens reject superseded backend work; session IDs filter late events and commands. Original media is independent of thumbnail generation and thumbnail cache state. Video errors expose Retry, which starts a fresh activation. Recoverable control errors leave playback running and show a dismissible localized message above the native bounds. Fatal decoder or rendering errors stop playback and hide the native surface. Bounds can update only an active surface; they cannot reactivate a closed session.

When the current OpenGL renderer identifies itself as llvmpipe, render-context initialization selects libmpv's `gpu-dumb-mode=yes`. This uses basic scaling and disables advanced shader processing. The mpv 0.41/Mesa 26.1 software path produced black video in package tests; the basic path passed decoded-frame, seek, fullscreen and audio checks. Hardware contexts retain `auto`, including after context recreation. GPU X11 and Wayland playback use the regular rendering path.

Render scheduling: the `GLArea` render handler runs on the GTK main thread, the thread that also serves the WebView and Tauri IPC, so it never waits for libmpv's frame timing ([ADR 0012](../adr/0012-non-blocking-native-video-render.md)).

- Every `mpv_render_context_render` call passes `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME=0`. With libmpv's default the call waits until the frame's display time. `video-timing-offset=0` makes libmpv announce a frame at its display time, not up to 50 ms ahead, so frame timing does not depend on that wait.
- The task that turns libmpv's update callback into `queue_render` runs at GLib `DEFAULT_IDLE` priority. GTK paints at a higher priority, and wry delivers custom-protocol responses that a worker thread produces, which includes every async IPC response, from `DEFAULT_IDLE` sources. A wake-up at default priority keeps a redraw pending for as long as frames arrive, and those responses then never run. That was measured under Xvfb, where a timer drives GTK's frame clock; a compositor-paced clock was not measured. At `DEFAULT_IDLE` each redraw is preceded by a drain of the pending responses.

Before this change, async IPC was answered only when playback paused or looped: up to 8 seconds late with the 8-second E2E fixtures, and not at all during a long video, which froze the WebView. Under Xvfb with llvmpipe the main thread spent 84 to 88% of its time inside the render call. Audio made no difference: the freeze was the same without an audio track, with PipeWire reachable, with no reachable audio server, and with `ao=null`. When the main loop is busy, video frames now wait for it, and libmpv drops a frame that the surface has not taken within 200 ms. Pacing and A/V sync on a hardware compositor were not measured.

Reference blocking: the media kind comes from the file extension, so a file named `*.mp4` can contain a playlist, a manifest or a script. The player opens the authorized file and nothing that its content names ([ADR 0028](../adr/0028-media-tools-open-only-the-file-they-are-given.md)):

- `access-references=no` refuses playlist (m3u, pls, HLS), EDL, CUE and archive content, and every file or URL that a libavformat demuxer asks libmpv to open, such as the representations of a DASH manifest.
- `demuxer-lavf-o=protocol_whitelist=data` leaves no usable protocol to the demuxers that open their references themselves (`concat` scripts, SDP descriptions). libmpv reads the opened file through its own stream layer, so playback of that file needs no libavformat protocol.
- `ordered-chapters=no` turns off Matroska segment linking, which scans the folder for sibling files.
- `ytdl=no` and `load-scripts=no` load neither the hook that starts `yt-dlp`/`youtube-dl` from `PATH` nor any script from a configuration folder. A libmpv built without script support, as in the Flatpak, does not have these options; the player skips an option that libmpv reports as unknown.
- `config=no` and `load-unsafe-playlists=no` state libmpv's embedding defaults: no user mpv configuration is read.

A file with such content ends in the video error state with Retry, like a corrupt file, and the player stays usable. libmpv still loads sidecar subtitles and cover art from the video's own folder. Ordered-chapter Matroska sets, CUE and EDL files and archives named as videos do not play.

Audio output: libmpv probes its audio outputs when a file with an audio track starts. If none can be opened, for example because no PipeWire or PulseAudio server is reachable, `audio-fallback-to-null=yes` selects libmpv's null output. The video then plays without sound, the audio track stays selected, volume and mute keep their values, and no error event is sent. The player goes idle between files, which closes the output, so the next opened video probes again. The UI does not indicate that playback is silent.

Playback snapshots and decoder-stop polling read libmpv flags through a private `c_int` adapter. `MPV_FORMAT_FLAG` writes a C integer; the installed libmpv2 6 wrapper's generic Rust `bool` getter allocates only one byte. The adapter converts the initialized integer only after a successful read and preserves each caller's error default. Dependencies and public payloads are unchanged.

The native speed menu offers 0.5, 0.75, 1, 1.25, 1.5 and 2×. Selection queues a worker command; the authoritative playback snapshot updates the speed label. A GTK capture gesture claims the entire outside click, including release, over the picture, native controls, sidebar and backdrop. That click only dismisses the menu. The trigger toggles it, selection closes it, and the GTK window capture handler consumes Escape to dismiss it first. With no menu open, that handler explicitly exits fullscreen for the current video session and consumes the event, including when WebView or native controls have focus. When windowed GTK controls have focus, the same capture handler consumes Escape and sends a session-scoped `escape` intent. With WebView focus it leaves Escape to DOM handlers, including tag suggestions. The session model rejects retired input before calling `LightboxContent`. That owner ignores input while inactive, covered by a higher layer, fullscreen, or deleting. Otherwise it dismisses delete confirmation, then an open narrow drawer, then the preview. Control failures use the existing error report. The popover is nonmodal because capture owns outside dismissal. Its visibility and trigger state are cleared together on close, replacement, focus loss and zero visible bounds. Dismissal runs outside the player mutex and surface borrow, and choice callbacks hold weak popover references.

Normal lightbox close/reopen hides and reuses the renderer. GLArea unrealize makes its owning context current before unregistering the libmpv update callback and freeing the renderer. Callback storage survives renderer destruction. GTK's private GLArea input window also passes input through; setting pass-through only on the parent overlay leaves picture clicks intercepted.

Video bounds clamp against the GTK content allocation in logical pixels. On Wayland, popover configure events can replace Tao's cached window size with the popup dimensions. Using that cache shrinks the video and controls on reopening even though the WebView reports full-size bounds. Session checks still reject stale bounds and close operations.

## Image fit, zoom, and pan

`ResizeObserver` tracks the media viewport. Fit scale is `min(viewportWidth / intrinsicWidth, viewportHeight / intrinsicHeight)`. The `<img>` layout width and height are the fitted dimensions multiplied by `--lightbox-image-zoom`, which defaults to 1. Once dimensions are known, the image has no viewport maximum width or height; the stage clips overflow. Missing dimensions produce fit scale 1 and no explicit display size, with viewport maximums retained until load. Natural image dimensions replace summary/details dimensions only after a load from the current image element under an active controls owner. The stage also checks its keyed asset-ID/kind/path activation and disposal before forwarding a load. Detached images, retired sources and closed or disposed owners cannot replace dimensions or the transform target.

Zoom is a factor relative to the fitted size:

- minimum `1`, maximum `12`;
- discrete click and keyboard multiplier `1.25`;
- single click zooms in one step around the pointer;
- `+` or `=` zooms in and `-` zooms out around viewport center;
- `0` and the reset button restore factor 1 and pan `(0, 0)`;
- the pure `getDoubleClickZoomFactor` helper calculates `clamp(max(2, 1 / fitScale), 1, 12)`, but the rendered stage does not bind a double-click action.

Wheel zoom is cursor-anchored and prevents native scrolling. Delta mode 1 is converted with a 16 px line height; mode 2 uses viewport height; the resulting delta is clamped to `[-100, 100]`. The factor is `current * exp(-delta * 0.002)`, then clamped to `[1, 12]`.

Zoom preserves the source point under the pointer or viewport center. Pan is clamped independently per axis to half the overflow of `(fitted dimension * zoom) - viewport dimension`; an axis with no overflow remains centered. At factor 1, with a `0.001` epsilon in `clampPan`, pan is forced to zero. The DOM transform is `translate(xpx, ypx)`. Zoom changes layout dimensions so the browser paints original-image detail at the requested size. Keep transform scaling, `will-change: transform`, and hidden backface styling off the image: the former composited, fitted-size image lost fine detail when enlarged in WebKitGTK, especially for tall originals.

Primary-button drag starts only above factor 1. Pointer capture is preferred; window pointer listeners provide a fallback and window blur ends the drag. Movement over 3 px marks the gesture as a drag, suppressing the following image click for 120 ms. Selection changes reset zoom, pan, dragging, click suppression, and intrinsic dimensions. Viewport changes re-clamp pan while zoomed.

Zoom-property and translation writes are coalesced to one `requestAnimationFrame`: callers update synchronous local transform state and refuse to queue a second frame, and the frame writes both values. Solid tracks fitted dimensions; the image controls owner writes the zoom custom property and translation, so unrelated renders preserve zoom. The pending frame is cancelled on unmount. Resize measurement and tag-input focus also use their respective observer/animation-frame lifecycles.

## Fullscreen and keyboard behavior

For images and GIFs, fullscreen targets the lightbox shell. If another element is fullscreen, it is exited first. `fullscreenchange` derives `isFullscreen` from whether that exact shell is the fullscreen element; fullscreen CSS removes the shell's bounds, radius, border, and shadow. The sidebar remains part of the fullscreen shell, so its controls stay reachable. The fullscreen button and `F` toggle it. Image DOM fullscreen does not outlive the image: when the selection moves to a video, or the lightbox is deactivated or disposed, the shell exits DOM fullscreen (`document.exitFullscreen`, guarded by `document.fullscreenElement === shell`) and `isFullscreen` becomes false, so `F` and `Escape` then act on the video or the lightbox rather than on a stale image state.

For video, fullscreen delegates through the local `LightboxVideoPlayerHandle` and the session model. Frontend and native GTK controls share the Rust fullscreen operation. It rechecks session identity on the GTK thread, toggles the Tauri window, records the state, and sends a `fullscreen` event. The recorded state also follows the window manager: the GTK toplevel's `window-state-event` is watched, and when its fullscreen bit changes without our request (an i3/sway `$mod+f`, a KDE window menu, a GNOME binding) an idle-priority task reconciles it against the shown session (`reconcile_window_fullscreen`). The session adopts the observed state in both directions and sends the same `fullscreen` event, so the frontend layout follows and the next `F`, `Escape` or button acts on the real window. A change the window manager makes while a video is shown is recorded like one of ours, so `Escape` exits a window-manager fullscreen and closing the video restores the window. Confirmations of our own requests, other state bits, and changes with no shown or a retired session change nothing. Fullscreen entered before a video opened is not adopted. The lightbox keeps the same mounted media stage when entering and leaving fullscreen, preserving the playback session and position. Native fullscreen removes backdrop padding and lightbox chrome and hides the sidebar and trigger. `F` reaches the native action from both WebView and GTK controls; `Escape` exits fullscreen before closing the lightbox. Closing or replacing a fullscreen surface restores the window. The sidebar choice survives fullscreen. Frontend fullscreen failures show a recoverable control error.


The window-level shortcuts while an asset is selected are:

| Key | Behavior |
| --- | --- |
| `Escape` | Dismiss the native speed menu first, then exit image or native video fullscreen; otherwise close the lightbox |
| `ArrowLeft` / `ArrowRight` | Seek video backward/forward 5 seconds when the player or a native playback button has focus; otherwise previous/next global result with wrap |
| `F` | Toggle image-shell or video-player fullscreen |
| `0` | Reset image/GIF zoom |
| `+` / `=` | Zoom image/GIF in by 1.25 |
| `-` | Zoom image/GIF out by 1.25 |

The first key press after three seconds of inactivity both reveals the controls and executes its eligible shortcut. `createImageControls` owns one keyboard listener for its mounted scope. The listener reads current reactive options when handling the event, so activity updates do not replace it. Asset changes and control visibility do not replace the listener. Logical close disables handling through the `active`/`keyboardEnabled` options; disposal removes it.

While delete confirmation is open, the lightbox shortcut listener is disabled and Escape dismisses the confirmation, whether focus is inside it or elsewhere in the lightbox. Otherwise, form controls keep their keys except video fullscreen Escape. The WebView fallback consumes fullscreen Escape before other listeners and ignores repeated keydown events. It remains enabled while fullscreen hides an open narrow sidebar. Native video `F` is handled by the WebView shortcut path or GTK controls; the GTK window captures fullscreen Escape regardless of focus. Global navigation is suppressed when the target is inside `[data-lightbox-video-player]`; image-only zoom keys do nothing for video.

A primary-button click on the video picture focuses its WebView container and toggles pause. The GTK picture passes pointer input through to that container; native controls handle their own clicks. With the picture focused, unmodified Left/Right seek by five seconds and Space/Enter toggle pause. Native play, mute, and fullscreen buttons also handle unmodified Left/Right; sliders and the speed menu retain their keyboard behavior. Seeking preserves pause state and libmpv bounds the position to the media timeline. Pause toggles and relative seeks run on the playback worker, including accumulation of rapid relative seeks against libmpv's pending target. Frontend controls queue in input order and discard queued work for retired sessions; failures use the existing recoverable control-error UI.

## Backdrop-close and nested-overlay safety

Clicking the outer backdrop closes an open narrow sidebar first, otherwise calls the image controls' `tryClose`; clicking the shell stops propagation. A live drag always blocks backdrop close. Zoom/pan gestures additionally set short time gates so the click synthesized after an interaction cannot close the modal:

- wheel or image click: 360 ms;
- drag start: 500 ms;
- drag finish: 240 ms.

The inline delete confirmation is part of the sidebar, so while it is open a lightbox shortcut listener is disabled and Escape (from any focus in the lightbox) targets only the confirmation; its submitting guard prevents backdrop cancellation until deletion settles.

## GPUI port: the lightbox model

Epic E15 ports the selection lifecycle, navigation and edits described above to the client
crate of the GPUI port, without a GUI
([ADR 0037](../adr/0037-gpui-client-backend-port-and-model-convention.md),
[ADR 0045](../adr/0045-gpui-lightbox-model-embedded-with-a-ticket-range-and-tag-saves-as-changes.md)).
The lightbox view and the image stage are epic E16
([the next section](#gpui-port-the-lightbox-view)); the video is epic E21
([GPUI port: the video](#gpui-port-the-video)); animated pictures are epic E20
([ADR 0058](../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md)).
The Tauri path is unchanged.

| Solid (`src/features/lightbox`) | GPUI client (`src-gpui/crates/media_tagger_client/src/lightbox/`) |
| --- | --- |
| `createLightbox.ts`, `types.ts` | `model.rs`: `Lightbox` with `LightboxCommand`, `LightboxInput`, `LightboxEffect`, `LightboxEvent`, the selection `SelectedAsset` and the read view `LightboxView` |
| `TagIntent`, `rebase` and `createPendingWrites` of `createLightbox.ts` | `intents.rs` |
| `createLightboxPresentation.ts` | `presentation.rs`: `Sidebar`, `Activity`, `GroupClipboard` |
| `LightboxDeleteConfirmDialog.tsx` and the delete state of `LightboxModal.tsx` | `delete_confirm.rs`: `DeleteConfirm`, `DeleteNotice` |
| `parseMediaGroupOrder.ts` | `bulk::parse_media_group_order` (ported with the bulk dock) |

- **Model in the runtime.** `Lightbox` is embedded in `AppRuntime` next to the library
  (`RuntimeInput::Lightbox(LightboxCommand)`, `AppRuntime::lightbox`), so the selection
  survives every view. It reads the library through the `LightboxEnv` the runtime lends it
  with every input and changes nothing itself: every effect is an input of the library model
  (a details read, a tag pin, a write, a ticketed query read, a query refresh) that the runtime
  applies in the same turn. Its tickets are `LIGHTBOX_TICKET_BASE` (2^60) up to the bulk
  model's 2^61, for query reads and library commands alike; the runtime hands it the answers
  with such a ticket and every `MetadataCommit`, and they show up in neither
  `take_query_events` nor `take_library_events`. After the answers of a turn the runtime sends
  `LightboxInput::Sync`, which runs what the Solid model's effects run, in their order: the
  identity epoch, the query epoch and its pending flag, the tag revision, the cached row of
  the selected asset.
- **Requests.** Every `Select`, also `Close`, starts a new selection request, and so does every
  details read; navigation and the position lookup count their own requests. An answer is
  applied only for the request it was started as, the asset it was read for and the identity
  and query epochs it was read under, so details of A never replace B and never reopen a
  closed lightbox. The read itself is not cancelled.
- **Details.** A cached record selects without a read. Otherwise the model reads through
  `LibraryInput::LoadDetails`. An answer without details is a failure with Retry only when
  the tag clock, the details generation and the query epoch are the ones the read started
  under; a read that a write or a query refresh discarded waits for the refresh on its way,
  then for the write queue (`waitForIdle`), and reads again. After eight discarded answers in a
  row the read gives up and shows the failure with Retry; the Solid model has no such bound.
  When the selected asset loses its complete tag list while its details are ready (a
  selection-wide write), the model re-reads once the write queue is empty.
- **Navigation.** `Previous` and `Next` step from the target of the last press, modulo the
  query's `total`, through `QueryInput::ReadAsset`; only the answer of the latest press
  selects. A row that cannot be read rolls the target back to the shown asset, keeps the
  failed index and shows `lightbox.navigation.failed`; `RetryNavigation` reads that index again
  with `QueryInput::RetryAsset`, or refreshes the query when the position was lost. Keys do
  nothing while a refresh is pending or the index is unknown. After the details arrived, or
  for a cached selection, the rows before and after the shown index are read and their
  details loaded into the shared cache; a result of one row prefetches nothing.
- **Position.** When the query epoch or its pending flag changes, the selected ID is looked up
  in the cached rows of the new result and then with `QueryInput::ResolvePosition`:
  `resolving`, then `ready`, `missing` (the lightbox stays open) or `failed`. A refresh that
  fails ends in `failed` through the same lookup, which the query answers at once without a
  session.
- **Tags.** The model is the only owner of the lightbox's tag saves: one write per asset at a
  time, and edits made while it runs are saved by one following write. A save is
  `Mutation::SaveTags` with `TagEdit::Change`, the tags the editor added and removed relative
  to the canonical list it was made on, which the library applies to the canonical tags of the
  moment it sends. A writer queued ahead is therefore merged, not undone, and the editor shows
  the same merge as soon as that writer's tags are published. The backend stores tags sorted,
  so the order of the list sent can differ from the Solid request; the stored result is the
  same. A refused or failed write keeps the wanted tags with Retry, also when the lightbox is
  closed and reopened; a queued edit whose base a selection-wide write dropped fails instead of
  looking saved, and its Retry merges it onto the re-read tags. An identity reset closes the
  selection and forgets every intent, and the answer of a write from before publishes
  nothing.
- **Favorite and media group.** Pending state is counted per asset and identity epoch and is
  taken over when the asset is selected again in that epoch; a repeated favorite toggle queues
  behind the pending one and reverses it. Group drafts follow canonical values until the user
  touches them; an order draft that is not a positive safe integer is refused whole.
- **Delete.** `DeleteSelected { request }` sends `Mutation::DeleteAsset` through the library's
  write queue to the core's use case and to nothing else; the model touches no file. A
  committed deletion closes the selection when the library publishes it, and
  `LightboxEvent::DeleteSettled` answers the command after the library's refreshes: the kind
  of source outcome (`DeletedSource`) and the recovery path. A refusal, such as
  `i18n:common.libraryBusy` while a scan holds the scan lock
  ([ADR 0022](../adr/0022-lightbox-delete-fails-fast-during-a-scan.md)), answers with the
  backend's error and leaves the asset selected. Every `DeleteSelected` gets exactly one
  `DeleteSettled`: when the model is disposed with the library, a deletion that still waits is
  answered at that moment with `MutationError::Refused(TagStateError::Unavailable)`, and so
  is a command that comes later, which sends nothing. For the deletion that was already on
  its way this answer does not say what the backend made of it; the Solid promise would still
  resolve with the result, but nothing is left to show it.
- **View-owned machines.** `Sidebar`, `Activity`, `GroupClipboard` and `DeleteConfirm` are
  owned by the lightbox view and go with it, as the Solid owners do. They take the time as an
  argument and name their next deadline, so they have no timers of their own.
  `Sidebar::deadline(now)`, `Activity::deadline(now)` and `GroupClipboard::deadline(now)`
  return a moment after `now` or nothing: once the moment has come the state has changed
  (`occupied(now)`, `visible(now)` and `confirmed(now)` read the same clock) and no deadline
  is left until a call starts a new one, so a view that draws, asks with the time of that
  frame and arms one timer for the earliest answer cannot spin. The panel
  follows the 767 px breakpoint until an explicit choice and keeps its column for 200 ms while
  it closes (0 with reduced motion); the controls hide 3 s after the last pointer movement,
  press, wheel, scroll or key and stay on a touch device; a copy of the group name is confirmed
  for 1600 ms. `DeleteConfirm` compares the typed text with
  `lightbox.deleteConfirm.confirmWord` trimmed and without regard to case; a running deletion
  locks its exits, a refusal keeps it open with
  `lightbox.deleteConfirm.failedMetadataPreserved` and the translated backend text, and
  another selected asset starts it over. Its composition before the comparison covers vowels
  with a grave or acute accent and Hangul syllables, which is what the confirmation words of
  the eleven languages need, not all of NFC.

## GPUI port: the lightbox view

Epic E16 draws the lightbox in the GPUI adapter and ports what the mounted Solid modal
decides to the client crate
([ADR 0046](../adr/0046-gpui-lightbox-reads-and-decodes-the-original-itself-within-a-budget.md);
a picture over the decode budget is shown reduced since
[ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md)).
GIFs, animated WebPs and APNGs play since epic E20 ([ADR 0058](../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md)).
Videos play since epic E21 ([GPUI port: the video](#gpui-port-the-video)). The Tauri path
is unchanged.

| Solid (`src/features/lightbox`) | GPUI |
| --- | --- |
| `LightboxModal.tsx` (`LightboxContent`'s signals and effects) | client `lightbox/session.rs`: `Session`, `Shown`, `Dismissal`, `KeyOutcome`, `AddTag`, `FocusTarget` |
| `image/lightboxPanZoomService.ts` | client `lightbox/pan_zoom.rs` |
| `image/createImageControls.ts` | client `lightbox/image_controls.rs`: `ImageControls`, `Fullscreen` |
| `LightboxMediaStage.tsx` (what the stage shows) | client `lightbox/media.rs`: `StageContent`, `MediaSource`, the decode budget, the border of a small picture; `animation.rs`: the timing, loop counts, clock and frame budget of an animated picture (epic E20); `lightbox/reduce.rs`: what happens to a picture over the budget (`DecodeBudget`, `decode_plan`, `file_plan`, `AreaReducer`) |
| `formatBytes`, `formatDuration`, the rail summary and the Information rows | client `lightbox/info.rs` |
| The Tailwind classes and `.lightbox-*` rules | client `lightbox/layout.rs` |
| `LightboxModal.tsx`, `LightboxMediaStage.tsx`, `LightboxActionRail.tsx` | adapter `views/lightbox.rs`, `views/lightbox/stage.rs` |
| `LightboxToolbar.tsx`, `MediaGroupSetter.tsx`, `LightboxTagPanel.tsx`, `LightboxInfoPanel.tsx`, `LightboxDeleteConfirmDialog.tsx` | adapter `views/lightbox/sidebar.rs` |
| The webview's image loading | adapter `media.rs`: `Originals` |
| `LightboxBoundary.tsx` | none: the adapter loads no view lazily, so there is no load failure to show |
| `video/` | client `lightbox/video/`, adapter `video/` and `views/lightbox/video.rs` ([GPUI port: the video](#gpui-port-the-video)) |

- **Ownership.** `LightboxView` lives as long as the shell, which draws it over whatever view
  is shown and sends `LightboxCommand::Select` for the gallery's `GalleryEvent::OpenAsset`
  (the row at the tile's global index, when it still holds that asset). The view draws
  nothing while nothing is selected. A selected asset makes a `Session` and opens the
  dialog's layer (`ModalState` with the lightbox's motion, 75 ms in and 50 ms out); a
  deselected one deactivates the session and closes the layer, and the view keeps drawing
  the last `Shown` values without taking input until the fade has ended, when the session,
  the values and the picture are dropped. A collapsed side panel stays collapsed during that
  fade. Reopening starts a new session, also before the fade has ended; the stage then
  reports its bounds to the new session's viewer again.
- **Session.** One `Session` holds the side panel, the activity, the copy confirmation, the
  delete confirmation, the viewer and fullscreen, the Information flag and the tag draft.
  Another selected asset resets what belongs to the asset (Information, confirmation, typed
  word, draft, zoom and pan); a republished selection of the same asset resets nothing.
  Escape leaves fullscreen, else closes the confirmation, else the drawer of a narrow window,
  else the lightbox, and does nothing while a deletion runs. A press on the backdrop closes
  the drawer or the lightbox unless a confirmation is open, a deletion runs, another layer
  lies above, or a gesture on the picture has just ended (240 to 500 ms). The focus goes to
  the collapse arrow or the confirmation's field when the panel opens, to the reopen button
  (keyboard collapse) or the dialog when it closes, to the field once per opening of the
  confirmation and again after a refusal, and to the delete button (the collapse arrow in a
  narrow window) when the confirmation closes; the view applies it one frame later.
  A panel that slides out takes no focus, as the closed `LightboxToolbar` is `inert`: its
  controls are drawn until the slide has ended, and a focus that Tab brings into it goes
  on to the reopen button. A lightbox that fades out takes none either: a focus that Tab
  brings into the closing dialog goes back to the window's root. A focused control of the
  dialog that is disabled or removed (the heart while its write runs, Apply, the
  confirmation's field during a deletion) leaves GPUI's frame; the dialog takes the focus
  then, not the window's root, which is outside the dialog's key context.
  Tab follows the order of the DOM of `LightboxModal.tsx`: the floating reopen and close
  buttons, the action rail, then the side panel. The floating buttons are drawn above the
  stage and so after the rail; the stage, the rail and the panel are GPUI tab groups, whose
  stops come after the stops beside them, and the dialog is a group of its own.
- **Layout.** The dialog keeps 20 px to the window's edges up to 1920 x 1280 (`shell::size`).
  At 768 px and wider the side panel is a 340 px column; below, it is a drawer over the
  media with a scrim, closed until asked for. It slides out in 200 ms and keeps its place
  until then; the action rail and the floating reopen and close buttons fade in 200 ms, three
  seconds after the last pointer movement, press, wheel turn or key, and the rail stays
  while the pointer rests on it. A key counts whether or not a binding takes it: the view
  sees every keystroke of its window before it is dispatched (`intercept_keystrokes`).
  Reduced motion makes all of it immediate. A press that GPUI made of a touch keeps the
  controls shown until the lightbox closes, and a touch does not hold the rail as a hover
  does (`Window::last_input_was_touch`; `pointerType === "touch"` in
  `createLightboxActivity` and `LightboxActionRail.tsx`). The pinned GPUI reports a touch on
  no Linux platform, and nothing stands for the media query; both are in
  [Known limitations](#known-limitations-and-maintenance-hazards). The faded floating buttons are out of the
  pointer's reach, as with `pointer-events: none` in the Solid modal: a press that finds
  them faded shows them and its click is not theirs (what lies under them still gets it),
  while Enter and Space activate a focused one whether or not it is shown. The shown
  buttons, the save-failure alerts, the navigation notice and the details notice keep a
  press and a click to themselves (`block_mouse_except_scroll`): GPUI would otherwise give
  them to the zoomed picture under them as well, which the DOM never does for a sibling.
  A wheel turn over the shown buttons, the alerts or the navigation notice counts as
  activity and goes no further, since the stage's wheel listener never hears a sibling;
  over the details notice, which is a child of the stage in `LightboxMediaStage.tsx`, it
  zooms the picture, as in the Solid lightbox.
- **Viewer.** The picture is fitted into the stage (also enlarged) and drawn at
  `ImageControls::image_rect`: zoom 1 to 12, the wheel anchored at the pointer
  (`exp(-delta * 0.002)`, a delta of at most 100, a line counting 16), a click one step of
  1.25 in at the pointer, a drag of a zoomed picture within its bounds, a re-clamped pan when
  the stage is resized. A click right after a drag that moved does not zoom. Zoom and pan
  reset for another asset or other stored dimensions; the decoded picture's own size replaces
  the stored one. No double-click binding exists, as in the Solid modal. The pointer follows
  the classes of `LightboxMediaStage.tsx` (`ImageControls::picture_cursor`,
  `stage_cursor`): the open hand over a zoomed picture and the stage around it, the closed
  hand while it is dragged, and over the fitted picture the pointing hand, which stands for
  `cursor-zoom-in` (the pinned GPUI has no such cursor). A drag holds the pointer of the
  whole window (`ImageControls::window_cursor`), as the stage does with
  `setPointerCapture` in `createImageControls.ts`: the closed hand stays wherever the drag
  goes, over the action rail, the floating buttons and the side panel too, and is the
  window's arrow if `0` resets the zoom under the drag (the stage then asks for no cursor
  of its own). The view asks the window for it in every frame of the drag
  (`Window::set_window_cursor_style` in `pointer_listeners`); GPUI prefers such a request
  to the cursor of what lies under the pointer and forgets it with the frame, so the frame
  after the release, and a lightbox that closed under the drag, leave nothing behind.
- **Keys.** `KeyContext::Lightbox` (inside the shell's, not the gallery's) binds Arrow left
  and right, `f` and `F`, `0`, `+`, `=` and `-`. All but the arrows are bound outside a text
  field only; a focused field binds the arrows itself. The keys are off while the
  confirmation is open, a deletion runs, the drawer of a narrow window is open or another
  layer lies above. `0`, `+`, `=` and `-` are an image's and a GIF's.
- **Fullscreen.** `f` and the rail's button make the window fullscreen and lay the dialog out
  over all of it; the Information panel closes on the way in. Leaving takes the window out
  of fullscreen only when the lightbox put it there. A closed lightbox and Escape leave it;
  an image's fullscreen follows the selection to another image and ends when a video is
  selected. A video's fullscreen is described under [the video](#gpui-port-the-video). A window can
  only be toggled and answers later, and a second toggle before the answer takes the first
  back on X11 but repeats it on Wayland. So the view never toggles a window whose answer is
  still due (`WindowFullscreen`): it keeps what is wanted and toggles once more when the
  window has answered and the other state is wanted by then, also after the lightbox closed.
  A request the window has not answered within three seconds (`WINDOW_ANSWER_TIMEOUT`) was
  not granted and is forgotten: a window the user makes fullscreen later is not taken for
  its late answer and stays fullscreen. A time is all there is to go by: a refusal is no
  event on either platform (an X11 window manager that ignores the `_NET_WM_STATE` message
  sends nothing; a Wayland compositor answers with a configure that changes nothing, which
  GPUI passes on to nobody), and a grant is one round trip to the window manager, seen
  within milliseconds. Three seconds err on the long side on purpose: too short leaves a
  late grant of an abandoned request fullscreen, too long takes a window out once that the
  user made fullscreen right after a refusal. The time is that of the window's answer, so
  the view looks at the window every 50 ms while an answer is due
  (`WindowFullscreen::look_again`, `LightboxView::watch_window`), also after the lightbox
  closed: on X11 GPUI reads the new state when the property changes and calls no callback,
  and the bounds observer belongs to another event that can come first or not at all. GTK,
  under the Tauri window, asks with `_NET_WM_STATE_ADD` and `_REMOVE`, which name the state
  they want and need no such wait; GPUI has the toggle only.
- **Picture.** `Originals` reads the file of `SelectedAsset::path` and decodes it on GPUI's
  background executor, and drops a late answer by its generation. One load runs at a time: a
  decode that has begun cannot be stopped, so a source shown meanwhile waits for it, the
  running load gives up before its next step (reading, decoding) once its source is no longer
  shown, and the sources passed in between (a held arrow key) are never read. A read
  cannot be stopped and may never return (a mount that stopped answering): the read of the
  shown source is waited for, with a spinner on the stage once it has taken a moment
  (`lightbox-media-loading`), while the read of a source that is no longer shown is given up
  after `READ_DEADLINE` (10 s), so the next picture is loaded. The reads given up are
  bounded (`reads_allowed`: one background thread stays free, three reads at most); beyond
  that the shown source waits for one of them to return. The
  format comes from the content, and the size a picture is held against the budget by is
  the one its decoder declares
  ([ADR 0051](../adr/0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md)).
  Only a regular file is opened (a link is followed; a device,
  a pipe or a directory under an indexed path is refused). A file that is read into memory
  has at most 512 MiB, whatever length it reports. An unreadable file, a failed decode and a
  refusal show `lightbox.mediaError.image`. Without a verified path the stage shows the
  spinner, or the details notice with Retry.
- **A picture over the decode budget** (a side over 16,384 px, or more than 192 × 2²⁰ pixels
  over the frames the decoder keeps) is shown reduced
  ([ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md)).
  The rules are in `media_tagger_client::lightbox::reduce`; the adapter's
  `media::reduce` drives the decoders. The picture is never held at its full size:

  | Format | Shown reduced | Still the media error |
  | --- | --- | --- |
  | PNG | Row by row through an area filter to the largest size of its proportions the budget holds (20,000 × 20,000 becomes 14,188 × 14,188) | Adam7 interlacing |
  | JPEG | Decoded at 1/2, 1/4 or 1/8, the smallest reduction that fits (20,000 × 20,000 becomes 10,000 × 10,000) | Progressive, lossless, CMYK, 16 bits |
  | BMP | Row by row from the file, uncompressed 24 and 32 bits | A palette, bit fields, run-length coding, the OS/2 header |
  | GIF | The first frame row by row on its logical screen; a frame that reaches past the screen is cut to it, as GPUI's decoder and the webview cut it, and one that lies beside or below it leaves an empty picture | An interlaced first frame; a first frame of no width or height, or one whose data end before its last row (also a row outside the screen) |
  | WebP | An animation that is over the budget only for its number of frames: its first frame alone | A canvas over the budget |

  Such a picture is decoded as its file is read, so the file is never in memory and may have
  up to 4 GiB; the same holds for a picture within the budget whose file is over 512 MiB, if
  its format has rows. No side over 65,535 px is decoded. The decode runs inside the one load
  `Originals` allows and stops at its next read (64 KiB) or row once another asset is
  selected or the lightbox closes, freeing what it held; the spinner shows meanwhile as for
  any slow picture. The EXIF orientation of the file is applied, as for a picture within the
  budget; a quarter turn copies the reduced picture once, so two copies of it are held for a
  moment (about 1.5 GiB for a picture reduced to the full budget), as GPUI's decoder holds
  two of a turned picture within the budget. A decoder that panics on what a file holds
  does not take the application down: `Originals` catches the panic where it hands the
  read and the decode to the background executor, and the stage shows the media error.
- **The sizes a decode is planned by**
  ([ADR 0051](../adr/0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md)).
  GPUI's decoders allocate by their own reading of a file before they read a pixel. Bytes
  that are about to be decoded are therefore planned by what that decoder declares
  (`media::reduce::declared` builds it as GPUI does and asks it), not by a second reading:
  a header reader of our own and a decoder can find two sizes in one file (GPUI's JPEG
  decoder gives a restart marker a length and skips what follows; a frame header put there
  is read by the one and not by the other). The first frame of a GIF counts with the size
  its own descriptor declares (`gif_plan`): GPUI's decoder would allocate the frame at that
  size, up to 65,535 a side, whatever the screen, so a frame the budget does not hold is
  decoded row by row, cut to the screen, and a file that does not hold the rows it declares
  is the media error. `probe_dimensions` only decides, from the first 64 KiB, whether a
  file is read whole or decoded as it is read. The library's stored dimensions are not
  consulted. The budget counts the pixels that are kept (768 MiB at most), not the bytes a
  whole decode takes for a moment: beside the file's bytes GPUI's decoders take at most
  3.0 GiB for a PNG (16 bits a channel with an EXIF quarter turn; 2.25 GiB without the turn),
  2.44 GiB for a GIF (a first frame that is not exactly its screen), 2.25 GiB for a WebP (an
  animation of one frame), 2.06 GiB for a JPEG (progressive, four components) and 1.5 GiB
  for a BMP and at the end of every still, which GPUI copies once; a crafted WebP takes
  about 0.4 GiB whatever its size. The sources and the measurement are in ADR 0051.
- **The size the viewer uses** is the size of the picture in its file (`Originals::size`),
  not the number of pixels decoded (`Originals::pixel_size`): the fit, the zoom factor (1 to
  12 times the fitted size; no percentage is shown anywhere) and the pan are those of the real
  picture, and the Information panel and the rail show the real dimensions and file size from
  the library. A reduced picture is stretched into the rectangle of the real one, so it is
  magnified past its own pixels at a lower zoom than the real picture would be (a picture of
  20,000 px reduced to 14,188 px once it is drawn wider than 14,188 px). Nothing in the
  interface says that a picture is reduced.
- **The edge of a small picture.** A picture with a side under 1,024 px shares one of GPUI's
  texture pages with thumbnails, and GPUI samples a page with linear filtering and no gap
  between its textures. Such a picture becomes a texture with a border of its own edge
  pixels (`edge_border`, `with_edge_border`), laid out so that the border falls outside the
  picture's rectangle (`bordered_rect`): enlarged on the stage it has a sharp edge all
  round, as in the webview, instead of an edge mixed with its neighbour on the page.
- **Animated pictures** (epic E20,
  [ADR 0058](../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md)).
  `Originals` decodes the first frame of a GIF (through the animation decoder, composed on
  its canvas), of an animated WebP (alone) and of an APNG (its default picture) and marks the
  picture animated. While the lightbox is active the stage asks `crate::animations` to play
  the file (`Owner::Lightbox`, frames reduced to the window's size in device pixels, never
  enlarged) and draws the animation's frame once it has one, with zoom and pan as a picture;
  until then, and when the animation cannot be decoded, it draws the first frame; with no
  first frame the media error shows. The animation holds while the lightbox fades out and is
  dropped with its source, so a new opening and A→B→A start at frame 0. WebKitGTK's timing
  is kept: a delay below 11 ms is 100 ms, the loop count of the file is played and the last
  frame stays. `reduce_motion` does not stop it. While a lightbox is there the gallery's
  tiles pause theirs. The stage has no GIF chip. A video is never decoded here; it plays
  ([the video](#gpui-port-the-video)).
- **Deletion notice.** `deleteMedia` of `LightboxModal.tsx` calls `window.alert` after an
  accepted deletion whose source was missing already (`lightbox.deleteConfirm.sourceMissing`)
  or whose cleanup is pending (`lightbox.deleteConfirm.cleanupPending` with the recovery
  path); a refused deletion shows no alert but the error inside the confirmation, in both
  interfaces. In the Tauri window that alert is a message dialog of the toolkit
  ([the Solid flow](#toolbar-sidebar-confirmation-and-clipboard)): the window's title, the
  text, one OK button, above the application while the lightbox closes beneath it. The GPUI
  notice is a dialog of the layer stack (`ui::modal::Modal`, small) with the product's
  name as its heading, that text and one OK button (`common.ok`), owned by `LightboxView`
  and not by the session, because the lightbox closes with the deletion the notice is
  about. It lies above the closing lightbox as the top layer, OK has the focus, Enter,
  Space and Escape close it, a press beside it does not, and Tab stays on the button. When
  it closes, the focus goes to what had it when the lightbox opened (the tile), which is
  where the closing lightbox would have put it. A second notice that arrives while one is
  shown is shown after it. The heading is the product's name where the toolkit shows the
  window's title, which in a development or E2E build carries the profile's suffix: GPUI
  tells a window's title on macOS only (`crates/gpui/src/platform.rs` of the pinned commit,
  line 1363).
- **Scrollbars.** The panel's upper part (group, tags, file details) and the delete confirmation
  scroll when the window is too low for them and then show the
  [overlay scrollbar](../frontend/architecture-and-ui-conventions.md#gpui-port-theme-controls-and-overlays);
  a press on the bar leaves the focus in the field that has it. Both start at their top when
  the panel is drawn again after it was gone.
- **Tooltips.** The buttons show the texts of their Solid `title` attributes while the pointer
  rests on them, which for several is not the accessible name: the heart
  `lightbox.favorite.on` or `.off`, reset `lightbox.reset`, fullscreen `lightbox.fullscreen` or
  `lightbox.exitFullscreen`, delete `lightbox.deleteMedia`, the panel's collapse and close
  buttons `lightbox.closePanel` and `common.close`, the copy button the text of
  `GroupClipboard::title_key`, the UUID button `bulk.groupModal.generateUuid`, and the
  floating buttons `lightbox.openPanel` and `common.close`. The file name in the panel's
  header shows the whole name. A faded floating button and the action rail under the drawer
  show none, as they take no pointer
  ([tooltips](../frontend/architecture-and-ui-conventions.md#gpui-port-theme-controls-and-overlays)).
- **Scenarios.** `lightbox-image`, `lightbox-image-zoomed`, `lightbox-gif`, `lightbox-video`
  and `lightbox-delete-confirm` (`ScenarioLightbox`): the click on the tile is made once its
  row is loaded, the zoom steps and the drag once the picture is on the stage, the
  confirmation with its word after that. A scenario's controls never fade and the session
  moves the focus nowhere (no field shows a caret; the dialog's first tab stop keeps the
  focus the layer gave it, without a ring), since the Tauri steps park the pointer on the
  rail and a capture shows no caret.

## GPUI port: the video

Epic E21 plays a video in the GPUI lightbox with the libmpv player of the Tauri adapter and
draws its frames as pictures of the window
([ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)).
The Tauri path is unchanged.

| Solid and Tauri | GPUI |
| --- | --- |
| `video/createNativeVideoSession.ts` | client `lightbox/video/model.rs`: `VideoModel`, `VideoInput`, `VideoEffect`, `VideoRunner` |
| `commands/video.rs` (`open_video`'s source) | `Backend::resolve_video_source` (`usecases::video::open_video_service`) |
| `src-tauri/src/video/player.rs` | client `lightbox/video/port.rs` (`VideoPlayer`, `PlayerCommand`, `PlaybackSnapshot`, `PlayerEvent`), adapter `video/player.rs` (`MpvPlayer`) |
| `src-tauri/src/video/mpv_events.rs` | adapter `video/events.rs` (unchanged logic) |
| `src-tauri/src/video/surface.rs` (GL render, GTK controls) | adapter `video/render.rs` (software render), `video/playback.rs` (`VideoPlayback`), `views/lightbox/video.rs`; the rules of the bar in client `lightbox/video/controls.rs` |
| `LightboxVideoPlayer.tsx` | adapter `views/lightbox/video.rs` |

- **Threads.** The UI thread calls no libmpv function: the port's methods only queue. The
  playback worker runs commands and reads properties; the render thread renders with
  `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 0` and calls nothing else of the core. Frames go
  to the UI thread through `FrameSlot` (at most one waits, a newer one replaces it, one
  wake until it is taken), and the video's inbox and the slot share one coalesced wake.
- **Session.** As `createNativeVideoSession`: showing a video is an activation; the player
  reserves a request, the backend resolves the authorized path, the player opens it and
  answers with its session. Late replies and events of an ended activation are dropped (a
  late committed session is closed); events that come before the session is known are
  applied once it is. A→B→A opens A again; navigation, another kind and closing cancel the
  open and close the session. Controls go in input order to the current session only.
- **Stage.** The video's rectangle is fitted into the stage from the player's metadata, else
  the stored dimensions, else 16:9. The thumbnail is its poster until the first frame is
  drawn. Frames are rendered at the rectangle's size in device pixels, never above the
  video's own; a resize renders the current frame again, also when paused.
- **Controls.** The bar of `NATIVE_CONTROLS_CSS`: 88 px over the bottom of the rectangle (cut
  to its height), the gradient to `rgba(8, 9, 10, 0.82)`; the seek bar over
  a row with play/pause, mute, the 0–100 % volume slider and `current / duration`
  (monospace 12 px), then the speed and fullscreen. GTK 3 draws no CSS padding on the bar's
  event box, so the rows reach its edges; `min-width`/`min-height` count the content box, so
  a button is 34 + 2 × 4 = 42 px square with radius 6 px; a scale keeps the theme's 12 px
  padding around its 6 px trough (the seek bar is 32 px high, the 80 px volume slider has a
  56 px trough), the filled part reaches 1 px past the trough and the 13 px knob is centred
  on the trough at the value. The GPUI bar follows these measured sizes. Buttons have the
  hover `rgba(255, 255, 255, 0.14)` and an inset 2 px `#10b981` ring when the focus is
  visible. Raising the volume unmutes, mute keeps the level, unmuting at zero restores
  100 %; seeking waits for a known duration; a snapshot does not move a slider being
  dragged. The sliders keep their own keys (volume ±1 and ±10, the seek bar a thousandth
  and a hundredth of the video, Home and End). The tooltips are the GTK ones
  (`lightbox.videoControls.*`, `lightbox.fullscreen`, `lightbox.exitFullscreen`; the volume
  with its percent) and follow the language without restarting playback. The glyphs are
  drawings of GTK's symbolic icons (`assets/video/`). The bar does not fade.
- **Speed menu.** 0.5, 0.75, 1, 1.25, 1.5 and 2× above the speed button, a non-modal layer of
  the layer stack: Escape closes it first, a press beside it only closes it (the press and
  its release are eaten), a choice sets the speed and closes it, and the focus goes back to
  the button when it was in the menu.
- **Keys and focus.** A left click on the picture focuses the player and toggles the pause.
  On the focused player (`KeyContext::VideoPlayer`) Arrow left and right seek by five seconds
  and Space and Enter toggle the pause (a held key repeats nothing); the play, mute and
  fullscreen buttons (`KeyContext::VideoControl`) take the arrows too, and on the speed
  button the arrows do nothing (they never reach the lightbox). Elsewhere the arrows
  go to the previous or next result; the zoom keys do nothing for a video; `f` and both
  fullscreen buttons toggle the video's fullscreen anywhere in the lightbox but a text field.
  Escape: the speed menu, then the video's fullscreen, then the delete confirmation, then the
  drawer of a narrow window, then the lightbox.
- **Fullscreen.** The window goes fullscreen through `WindowFullscreen`; the backdrop's
  padding, the floating buttons, the top reserve, the action rail and the side panel go
  (the panel keeps its choice); the bar stays on the picture; the drawer's inertness ends.
  Another selection and closing the lightbox end it and restore the window. A change the
  window manager makes while a video is shown is followed both ways
  (`Session::sync_fullscreen` with `adopt`), and Escape then takes the window back out; a
  window that was fullscreen before the video showed is not taken over.
- **Errors.** A fatal error (the resolution refused, the open failed, a decoder error,
  libmpv missing) shows `lightbox.mediaError.video` with Retry (`gallery.retry`), a new
  activation. A control that failed shows `lightbox.videoControls.controlError` over the top
  of the video with Close (`common.close`); playback goes on. Without libmpv the application
  starts with an `UnavailablePlayer` and every video shows the error state.
- **Textures.** A frame becomes a texture without another copy; the frame drawn before is
  dropped with `cx.drop_image` at the next render, and a frame no render reached is dropped
  when the next replaces it. At most three frames live, also while the window draws nothing
  (minimised). A frame small enough to share a texture page carries a border of its own edge
  pixels, laid outside the video's rectangle, for a video smaller than its rectangle.
- **Not applicable.** `nativePanelReady` and hiding the stage under the narrow drawer: nothing
  native lies over the interface, so the panel opens at once and the drawer is drawn over the
  stage (playback goes on, as in Tauri).
- **Scenario.** `lightbox-video` pauses a scripted video on its first frame drawn so the
  window's pixels settle for the capture; its GPUI steps wait for `lightbox.video.firstFrame`.

## Known limitations and maintenance hazards

- The shared details cache (256-entry LRU, identity- and query-guarded) also validate metadata-generation stamps, rejecting cached snapshots made obsolete by favorite/group mutations. Full DB restore and library clear advance the shared identity epoch and clear the shared details cache, requests, and pending tag mutation state. Successful deletion creates a per-ID tombstone generation before refresh work, so an older detail response cannot repopulate a deleted or reused ID.
- Adjacent prefetch deduplicates neighbor indices and shares in-flight details requests. Rejections are caught and ignored. Work can continue after a selection change, but query and metadata generations reject stale cache publication.
- Query changes resolve an uncached selected ID through the backend position command. Navigation stays disabled until resolution or explicit retry succeeds.
- The unused `getDoubleClickZoomFactor` calculation remains in `lightboxPanZoomService.ts`; neither `createImageControls` nor `LightboxMediaStage` binds a double-click action. Rendered images therefore single-click through 1.25x steps; the pixel-perfect double-click toggle is not reachable from the modal.
- The lightbox is a named portal dialog registered with the shared layer manager. Focus restoration depends on the saved trigger still being connected; a virtualized gallery tile can disappear before close.
- Final staged-delete cleanup can fail after DB commit; the UI reports the recovery path and the durable journal retries cleanup at startup.
- Details and media failures have localized error UI; details also has Retry. Clipboard failure clears feedback, and some fullscreen shortcut failures are caught without an alert.
- A video whose audio track cannot be played because no audio device opens plays silently, with no indication in the UI.
- GPUI: a video smaller than its rectangle is rendered at its own size and drawn enlarged. A frame that shares a texture page carries a border of its own edge pixels ([ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md), [ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)); only a frame with a side over the texture limit less two pixels gets none, and its outer edge may be mixed with a neighbour on the page.
- GPUI port: a picture over the decode budget is shown reduced only where a decoder gives its rows or a scale ([ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md)): an interlaced PNG or GIF, a progressive, lossless, CMYK or 16-bit JPEG, a BMP that is not plain 24 or 32 bits and a WebP whose canvas is over the budget still show the media error, where the webview shows them (WebKitGTK 2.54.2 was seen to show JPEG and PNG pictures of 400 megapixels and of 40,000 px a side). A reduced JPEG has up to half the side the budget would hold, because its decoder scales by powers of two. A GIF whose first frame is wider or taller than its logical screen is cut to the screen, over the budget and within it, where the webview was seen to make the picture as large as the frame; and a GIF whose first frame has no width or height, or whose data end early, shows the media error where the webview was seen to show an empty picture. Nothing says that a picture is reduced. A strongly reduced picture is drawn without mipmaps (the webview was seen to drop thin lines at such a reduction too); headings have no letter spacing, so a long heading can wrap where the webview's fits. A GIF whose first frame declares more than the budget and is interlaced shows the media error ([ADR 0051](../adr/0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md)).
- GPUI port, the pointer: the fitted picture shows the pointing hand where the webview shows the magnifying glass. `CursorStyle` of the pinned GPUI has no zoom cursor (`crates/gpui/src/platform.rs`, lines 3041 to 3126) and neither Linux platform is given a name for one (`crates/gpui_linux/src/linux/platform.rs`, line 1364; `wayland.rs`, lines 18 to 41), although cursor themes and `wp_cursor_shape` have `zoom-in`. The closed hand of a drag is asked of the whole window for as long as the drag lasts, which is what pointer capture is expected to show in the webview; neither was looked at on a real display (what WebKitGTK shows over a button while the stage holds the pointer was not observed, and GPUI's test platform lets no test outside its crate read the cursor a window ends up with, so the window tests read the view's request).
- GPUI port, touch: the rule is wired (a press made of a touch keeps the controls shown), and the pinned GPUI never reports a touch on Linux. Its X11 window asks for motion, button, enter and leave events only (`crates/gpui_linux/src/linux/x11/window.rs`, lines 719 to 723), so a touch arrives as the pointer events the X server makes of it and the controls fade as for a mouse; its Wayland client binds the keyboard and the pointer of a seat and not its touch (`wayland/client.rs`, lines 1963 to 1995), so a touch does not reach the window at all. `PlatformInput::Touch` is produced by GPUI's web and iOS platforms only. The media query `(hover: none) and (pointer: coarse)`, which keeps the controls shown on a touch-only device before anything is pressed, has no counterpart: GPUI does not tell which pointing devices a seat has.
- GPUI port, fullscreen: a window manager that grants a fullscreen request more than three seconds late, after the lightbox has left fullscreen, keeps the window fullscreen until the user takes it out; a window the user makes fullscreen within three seconds of a refused request that the lightbox has left behind is taken out once. On X11, a user's own key that reaches the window manager just before the lightbox's toggle is undone by that toggle, because the message can only say "toggle". A fullscreen change the window manager makes on its own with no resize or move of the window (X11) is seen at the lightbox's next event, not at once. Not looked at on a real window manager or compositor (epic E22).

## Change checklist

When changing lightbox behavior:

1. Keep `AssetSummary` usable for immediate display and preserve the request-ID check around current detail replacement.
2. Decide explicitly whether a change must update the query page cache, selected details, editor state, details cache, known tags, result count/order, or query session.
3. Preserve backend-first mutation ordering and ID-check selected updates; add a pending/error policy when introducing a control that can race.
4. Use global indices and `getAssetAtAsync` for navigation; cover first/last wrap and unloaded page boundaries.
5. Reset selection-scoped transient state when selected ID changes and clean up timers, observers, listeners, pointer capture, and queued animation frames.
6. Keep form controls and native video targets isolated from global shortcuts, and define how nested overlays consume backdrop clicks and `Escape`.
7. For transform changes, test fit scale, min/max clamp, anchor preservation, pan bounds, resize re-clamping, drag fallback, and RAF coalescing.
8. Verify image, GIF, and video separately, including metadata fallback and both fullscreen implementations.
9. If details-cache behavior changes, add an invalidation contract for mutations, refresh/import/clear, deletion, query generation, and ID reuse.
10. Keep the GTK render path free of waits on libmpv: no frame-timing wait and no synchronous libmpv call in the `GLArea` render handler, and frame wake-ups stay at idle priority ([ADR 0012](../adr/0012-non-blocking-native-video-render.md)).

## Tests

- [`createLightbox.test.ts`](../../src/features/lightbox/__tests__/createLightbox.test.ts)
  covers summary-to-details loading, A/B and close races, adjacent prefetch/cache reuse
  including sequential navigation through cached selections,
  coalesced saves/retry, contention, dirty group fields, metadata-generation refetch,
  identity reset and ID reuse, deletion, rapid navigation (including a failed page after
  rapid presses), real page boundaries, wrap, query-position recovery, same-turn refresh
  invalidation, the detail re-read after a range-selection write, and a queued edit that a
  range write overtakes failing with Retry instead of being dropped.
- [`mutations.test.ts`](../../src/library/metadata/__tests__/mutations.test.ts) covers the
  shared persistence path, backend-first publication, partial results and query impact.
  [`runtimeIntegration.test.ts`](../../src/app/__tests__/runtimeIntegration.test.ts) composes
  actual models for CSV draining/invalidation, cleared-ID reuse and bidirectional
  lightbox/bulk ownership, with mocked IPC.
- [`LightboxModal.test.tsx`](../../src/features/lightbox/__tests__/LightboxModal.test.tsx)
  covers presence, immediate native-player disposal on logical close, retained closing
  state, tag input/suggestions, favorite/group actions, inline delete confirmation (including
  the translated busy-library rejection with every exit usable, Escape from outside the
  confirmation, the case-insensitive word with `localeCompare` stubbed as in WebKitGTK, and
  the confirmation surviving same-asset tag and favorite writes) and
  image/GIF activation identity. The backend side of that rejection is covered by
  `delete_fails_fast_while_a_scan_holds_the_scan_lock_and_changes_nothing` in
  `src-tauri/crates/media_tagger_core/src/usecases/assets.rs`. [`presentation.test.ts`](../../src/features/lightbox/__tests__/presentation.test.ts)
  covers sidebar, activity and clipboard state. [`keyboard.test.tsx`](../../src/features/lightbox/__tests__/keyboard.test.tsx)
  covers current callbacks, idle reveal, form/fullscreen keys and listener lifetime.
- [`imageControls.test.tsx`](../../src/features/lightbox/__tests__/imageControls.test.tsx)
  covers wheel anchoring, zoom/pan bounds, natural dimensions, navigation reset, detached
  loads across ID and path changes, inactive/disposed owners and frame coalescing/cancellation. It does not establish decoded GIF timing or image sharpness.
- [`video/__tests__`](../../src/features/lightbox/video/__tests__) covers native session
  reservation/cancellation, early and retired events, coalesced bounds acknowledgements,
  layout-root republishing for position-only moves (sidebar toggle with a fixed-size player),
  labels, recoverable/fatal errors, keyboard ownership, native Escape session/layer
  priority, pending deletion locks and fullscreen continuity.
- [`lightboxRecovery.test.tsx`](../../src/app/__tests__/lightboxRecovery.test.tsx) covers
  failed-view reopening and preservation of a healthy view during navigation.
- [`UiModal.test.tsx`](../../src/ui/overlays/__tests__/UiModal.test.tsx) covers nested layers,
  presence, reduced motion, focus and inertness. These tests require the layer provider.
- The Rust unit tests in `src-tauri/src/video/surface.rs` cover the non-blocking render
  parameters and a GLib model in which continuous frame wake-ups must not starve an
  idle-priority source. The real-libmpv tests in
  `src-tauri/src/video/player.rs` cover the player options and silent
  playback of an audio track when no audio device opens. They also open eleven text files
  named `*.mp4` (m3u, pls, HLS, EDL, DASH, `concat`, SDP) that point at a loopback
  listener, at a clip outside the folder and at a sibling clip: each must end in an error
  event with no connection, no open of a named file (inotify) and no loaded metadata, and
  a real clip must then play on the same player. A companion test turns
  `access-references` back on and requires the same files to reach the listener and the
  outside clip. Neither creates a GTK or OpenGL context.
- `e2e/specs/app.workflows.e2e.js` opens a 60-second video with a silent audio track and
  requires ten async IPC round trips to stay under two seconds each while it plays.
- `e2e/specs/native-video-escape.e2e.js` checks XTest Escape after proven GTK play
  and volume keyboard focus, WebView focus, speed-menu/fullscreen priority, inline
  confirmation and the narrow drawer.
- `e2e/specs/lightbox-images.e2e.js` and `e2e/specs/video-speed.e2e.js` exercise the actual
  WebView/native presentation with synthetic media. The latter checks GTK menu dismissal,
  focus/fullscreen ownership and 30 reopen cycles with decoded-frame comparisons. See
  [desktop opt-ins](../development/testing.md#solid-feature-verification) and
  [native setup](../development/testing.md#native-speed-menu-and-repeated-playback).
- GPUI port: `src-gpui/crates/media_tagger_client/src/lightbox/` covers the model through
  `AppRuntime` with the scripted backend on the deterministic executor
  (`model/tests.rs`: late details after another selection and after close, prefetch and
  cached reselection, coalesced saves, a save behind another writer, a save that does not
  follow navigation, favorite queueing, wrap and rapid navigation, a failed page with Retry,
  position recovery, missing and failed lookups, deletion and its refusal, the deletions a
  disposed model answers, identity reset,
  selection-wide writes, group drafts, the cached row), the intents and pending writes
  (`intents.rs`), the presentation machines (`presentation.rs`) and the delete confirmation
  with the confirmation word of every language (`delete_confirm.rs`).
  `src-gpui/crates/media_tagger_client/tests/lightbox_ported.rs` ports the Solid model cases
  on the same fakes: all of `createLightbox.test.ts` and `presentation.test.ts`, the delete
  confirmation and group copy cases of `LightboxModal.test.tsx` and the order draft of
  `MediaGroupSetter.test.tsx`. The DOM, focus and animation cases of those two component
  suites, `keyboard.test.tsx` and `imageControls.test.tsx` are ported with the lightbox view
  (the next entry); the list is in
  [testing.md](../development/testing.md#gpui-workspace).
  `src-gpui/crates/media_tagger_client/tests/lightbox_core.rs` runs the model against the real
  core on a temporary profile: details, tag, favorite and group saves, deleting a file and a
  source that is already missing, and the busy-library refusal with the scan lock held by the
  test (`TempCore::hold_scan_lock`): the answer is `i18n:common.libraryBusy`, the file and
  the selection stay, and the deletion goes through after the lock is released. The core's
  own test of that refusal is named above.
- GPUI port, the view (epic E16): the client modules test themselves without a window:
  `pan_zoom.rs` (fit in both directions, the zoom limits, the pan's bounds),
  `image_controls.rs` (keys, the wheel anchored at the pointer and its clamped delta, the
  drag and its bounds, the click and close pauses after a gesture, another asset and a
  republished one, a resized stage, a video, an inactive and a disposed viewer,
  fullscreen that takes back only what it asked of the window, a window that is not
  toggled again while its answer is due, a request that is forgotten when the window
  does not answer in time, when the window is looked at again, a late grant, a request that
  is never answered and the user toggling the window meanwhile, and the pointer of the
  stage), `media.rs` (what the stage
  shows, formats by content, header sizes of the five formats with both BMP header layouts,
  the decode budget with the
  frames of an animated WebP, the first frame of a GIF and a broken GIF, and the border of
  a picture that may share a texture page), `reduce.rs` (the size a picture over the budget
  is reduced to, the plan of a picture and of a file with both limits on a file's size, the plan of a
  GIF by the size its first frame declares, the
  codings without a bounded decode, and the area filter: whole and fractional reductions,
  every sample layout, transparency, rows that arrive bottom up, the widest row), `info.rs` (bytes,
  durations, the rail summary and the Information rows), `layout.rs` and `session.rs`
  (selection-scoped state, adding and removing tags, Escape, a running deletion and a
  refusal, the backdrop, the viewer's keys, fullscreen, the focus after the panel and the
  confirmation, the rail under the pointer, the fades and the slide).
  `src-gpui/crates/media_tagger_gpui/tests/lightbox_window.rs` opens the lightbox from a
  tile in the main window with the scripted backend and synthetic picture files in a
  temporary directory: the decoded picture fitted to the stage, the zoom and arrow keys, a
  zooming click, fullscreen and the two Escapes, the fade-out that keeps the last values,
  the confirmation with its focus, its Escape, the typed word and exactly one deletion
  (answered by the fake), the notice of a deletion with a missing source or a pending
  cleanup as a dialog with its focus, Escape, Enter and the focus afterwards, a tap that
  keeps the controls shown, the closed hand a drag asks of the whole window over the
  buttons and the side panel (and nothing asked after the release or under a lightbox that
  closed meanwhile), a window that is looked at until it answers a fullscreen
  request or is given up, the drawer of a narrow window with its scrim, and the scripted
  start of the `lightbox-` scenarios (the tile, the zoom and the drag, the confirmation
  with its word typed).
  The Solid suite's remaining cases are ported in two files, each test naming its TS case:
  `src-gpui/crates/media_tagger_client/tests/lightbox_viewer_ported.rs` ports
  `imageControls.test.tsx` (on `ImageControls`) and `keyboard.test.tsx` (on `Session`)
  without a window, and `src-gpui/crates/media_tagger_gpui/tests/lightbox_ported.rs` ports
  the view cases of `LightboxModal.test.tsx` and `MediaGroupSetter.test.tsx`, the window
  halves of the keyboard and image-control cases and the `defaultPrevented` half of
  `presentation.test.ts`; it also checks that `Originals` runs one load at a time, never
  reads a source that was passed by, and gives up a read that does not return once another
  picture waits for it (on a bare `Originals` and in the window, with a reader whose read
  is a timer on the test clock), that a click on the reopen button or on the details
  notice's Retry over a zoomed picture does not zoom it, that a wheel turn over a shown
  floating button or a save-failure alert shows the controls without zooming, that the
  picture and its texture are freed after navigation and after the fade-out
  (`Originals::retired_pictures`), that the arrows stay in the group fields, that a
  sliding drawer and a lightbox that fades out take no focus, and that the dialog keeps
  the viewer's keys when its focused control is disabled, and that a picture over the
  decode budget is on the stage, laid out at the size in its file.
  `src-gpui/crates/media_tagger_gpui/tests/large_pictures.rs` decodes synthetic pictures
  made in the test over the budget: every format that has rows or a scale against GPUI's
  own decode (with room) and against the mean of each block (reduced), a size the budget
  does not divide, the lightbox's own longest side for PNG and JPEG, a file read whole or
  decoded as it is read under both limits, the codings that keep the media error, files
  that end early or are corrupt, a GIF whose first frame lies beside, below, across the
  edges of or all over its screen (cut to the screen as GPUI's decoder cuts one within the
  budget, from memory and from the file) and every combination of limits in a frame's
  descriptor, a BMP header at its limits, an animated WebP whose frames leave the canvas, a
  decode that stops reading once it is no longer wanted, the EXIF orientation, bytes that
  are reduced from memory, the first frame of an animated WebP, `Originals` with a picture
  over the real budget, a read that panics, which is the media error of that picture
  and leaves the next one loading, the sizes the decoders declare, a GIF whose first frame
  declares more than the budget, and a JPEG that holds two sizes.
  `tests/large_picture_memory.rs` counts the process's allocations: a reduced PNG decode
  holds its result and under a mebibyte more, a reduced JPEG the scaled picture, a
  decode that was given up nothing, and the decode of a GIF whose first frame declares
  65,535 × 65,535 a row of it; its ignored measurement decodes 400 and 269 megapixels
  with the lightbox's budget. `tests/lightbox_render.rs` draws a 4 × 4 picture beside
  thumbnails of another colour with GPUI's renderer and checks that its colour reaches
  every edge of its rectangle and that the stage beside it is the stage.

Use deferred IPC for lifecycle changes and the shared query/details owners for cache and
navigation changes. Desktop pixels, GTK focus and playback need the corresponding native
suite; DOM tests alone do not establish those properties.
