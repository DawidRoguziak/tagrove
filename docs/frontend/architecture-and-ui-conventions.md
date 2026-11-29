# Frontend architecture and UI conventions

Implementation entry points: [app composition](../../src/app/App.tsx), [application runtime](../../src/app/createAppRuntime.ts), [UI layer manager](../../src/ui/overlays/UiLayerProvider.tsx), [styles](../../src/styles.css).

Solid 2 is the only frontend. Source and executable configuration establish current
behavior. The dependency directions and coding rules below are intended conventions;
the tests listed here verify specific behavior, not every architectural rule.

Feature contracts live in [gallery and queries](../subsystems/library-query-and-gallery.md),
[search and editing](../subsystems/search-tags-and-media-groups.md),
[lightbox](../subsystems/lightbox.md), [settings](../subsystems/settings-operations.md),
[IPC](../architecture/ipc-contract.md), [localization](../development/localization.md),
and [testing](../development/testing.md).

## Bootstrap and shell composition

[`main.tsx`](../../src/app/main.tsx) imports global CSS and calls
[`mountApplication`](../../src/app/mountApplication.tsx) for `#root`. Bootstrap applies
the stored theme before rendering and waits for `i18nReady`. Preference storage failures
do not prevent module initialization or mounting. It installs window capture
suppression for native context menus, including editable fields and portals outside the
root. The listener only prevents the default menu; ordinary event propagation and clipboard
shortcuts remain available. `VITE_MEDIATAGGER_PERF=1` enables a PerformanceObserver for
long tasks and measures where supported. Disposal cancels a pending mount, unmounts Solid,
disconnects the observer and removes the listener. Vite HMR uses this disposer.

[`App`](../../src/app/App.tsx) nests `LanguageProvider`, `AppRuntimeProvider` and
`UiLayerProvider`. The runtime provider constructs one
[`createAppRuntime`](../../src/app/createAppRuntime.ts) under the application owner.
Context exposes those models without creating another state owner. `onSettled` calls the
idempotent `runtime.start()`, which refreshes library data,
invokes startup scanning and refreshes scan roots. Backend startup-scan consumption remains
a separate process-wide guarantee.

The gallery header uses `public/tagrove.svg` as its accessible app identity; the adjacent
wordmark is hidden from assistive technology. The same SVG supplies the favicon and native
icon source. See [branding](../development/setup-and-build.md#branding-assets).

### GPUI port: runtime, window and shell

[GPUI interface: architecture](gpui-architecture.md) is the entry point for the GPUI interface as a whole; the sections named "GPUI port" on this page are its contract for the shell, the text field, the controls, the layers and the keys.

The GPUI port has the same split between an application-lifetime runtime and views that
come and go:

- `media_tagger_client::runtime::AppRuntime` is `createAppRuntime` as a model: the view
  (`gallery` or `settings`), the scan-section highlight of "Add first folder", the theme,
  the language, the tile size (`clamp_tile_size`, `next_tile_size_by_wheel`), the
  library model, the bulk selection
  ([selection](../subsystems/search-tags-and-media-groups.md#gpui-port-selection-and-gestures)),
  the lightbox model with the selected asset
  ([lightbox](../subsystems/lightbox.md#gpui-port-the-lightbox-model)),
  the scan roots and the startup scan. `RuntimeInput::Start` runs once
  (later starts are ignored): it refreshes the library (the query and the known tags), joins
  the startup scan and lists the scan roots at once, and stores the start theme and language
  as the Solid bootstrap does. The startup scan is requested once; while it runs,
  `maintenance_loading` is set. When it found work or failed, the library and the roots are
  refreshed again and the scan is finished only after the query, the known tags and the roots
  answered; a launch without work refreshes nothing. The settings runner, whose operation
  the startup scan is, asks for those refreshes and turns a failed one after a successful
  scan into the scan line's error
  ([settings](../subsystems/settings-operations.md#gpui-port-settings)). A failed scan is
  kept as its outcome and never blocks the window. Library refreshes are generations of the
  query model and root listings are request tokens, so a late answer changes nothing; a
  root list a settings operation published also supersedes a listing of the runtime that
  is still on its way.
  Preferences are saved one at a time through the `PrefsStore`: a change while a save
  runs is saved after it with the values current then, and a failed save keeps the change
  for the session. The library is the embedded model
  `media_tagger_client::library::Library`
  ([metadata, mutations and the vocabulary](../subsystems/search-tags-and-media-groups.md#gpui-port-metadata-mutations-and-the-vocabulary),
  [ADR 0041](../adr/0041-gpui-library-model-queued-writes-as-data.md)), which owns the query model
  (`library::AssetQuery`, [library query and gallery](../subsystems/library-query-and-gallery.md#gpui-port-the-query-model)),
  the canonical tags with the metadata write queue, the details cache and the known tags.
  The query's inputs travel as `RuntimeInput::Query` and its effects as
  `RuntimeEffect::Query`; every other library input travels as `RuntimeInput::Library`
  (boxed; `RuntimeInput::library(input)`) and every other effect as
  `RuntimeEffect::Library`. `RuntimeInput::RefreshLibrary` is the library's refresh, the
  header count reads the query's `total()`, and answers to ticketed library commands are
  taken with `take_library_events` (the bulk model and the lightbox model get the answers to
  their own ticket ranges from the runtime). A model added next to it is embedded the same way: a
  wrapping input and effect variant, and a `run_*_effect` function that takes the wrapping
  function.
- `media_tagger_gpui::runtime::Runtime` is the entity around that model. Backend calls
  run on the executor it is given (the application's `ThreadExecutor`); a reply raises a
  `WakeSignal`, and a task on GPUI's foreground executor pumps the model's inbox on the UI
  thread and notifies the observers. The runtime sets the active theme global on every
  change, so a theme switch redraws every window at once; views read the language from
  the runtime (`Runtime::i18n`) and redraw when it notifies.
- `views::shell::ShellView` is `App.tsx`: it owns the runtime, the focus handle of the
  settings button and the settings page's layer, and shows `GalleryView` or
  `SettingsView`, making the view anew whenever the runtime's view changes. A view keeps
  only state it may lose (the tile-size slider entity, a drag gesture). The settings page
  registers a non-modal layer while it is shown, so Escape closes it, and its release
  gives the focus back to the settings button of the new gallery view.
- The window draws its own decorations (plan decision D14) like the frameless Tauri
  window: `WindowDecorations::Client`, the three window buttons in both headers (32 px
  ghost buttons, close turns red under the pointer, the middle one restores a maximised
  window; each is a tab stop with the focus ring that Enter and Space press), eight resize grips while the window is neither maximised nor fullscreen (4 px
  edges, 8 px corners, `start_window_resize`), and a drag surface on each header row: a
  press and a move with the primary button start `start_window_move`, a double click
  maximises or restores, and presses on buttons stop before they reach it. The decisions
  are `media_tagger_client::window_chrome`. The buttons are drawn whatever decorations
  the platform granted; on X11 without a compositor GPUI falls back to server-side
  decorations, and a window manager that keeps its own title bar then shows both.
- The gallery header has the identity (`public/tagrove.svg`, drawn in its own colours,
  and the product name), the settings button, the window buttons, the item count
  (`workspace.itemCount` with the language's plural and digit grouping) and the
  tile-size slider, with the bulk-actions toggle before it, which turns
  [selection mode](../subsystems/search-tags-and-media-groups.md#gpui-port-selection-and-gestures)
  on and off; while it is on, the
  [bulk dock](../subsystems/search-tags-and-media-groups.md#gpui-port-bulk-dock-and-group-order)
  floats at the bottom centre of the gallery's viewport. The first row holds the
  [search field](../subsystems/search-tags-and-media-groups.md#gpui-port-search) between the
  identity and the settings button, and the tools row starts with the media kind, the
  favourites button and the divider before the tag list's place (epic E13); a refused
  submit shows its message under the header. Below the header the gallery shows the
  [virtual grid](../subsystems/library-query-and-gallery.md#gpui-port-the-gallery-grid)
  with its status footer, or the empty state of `GalleryEmptyState` (no folders, or no
  results), each inside the gallery section's paddings (20 px left, 34 px right), and the
  load error banner with Retry above either. The runtime entity also owns the gallery's
  thumbnails (`thumbs::Thumbnails`), so decoded pictures survive a visit to the settings
  page while the grid's scroll position does not, as in the Solid view. The settings
  header has Back, the logo, the heading and the window buttons;
  its seven sections are described in
  [settings operations](../subsystems/settings-operations.md#gpui-port-settings). Measures and texts are in
  `media_tagger_client::shell`.
- Start: the stored theme and language (else dark and the system's language); a
  comparison scenario starts in its own theme and in English, with its own tile size
  and, when it has media, with the seeded directory indexed.

## Directory ownership and dependency direction

| Directory | Responsibility |
| --- | --- |
| `src/app` | Bootstrap, feature composition, view choice, runtime context, lazy boundaries and window controls. |
| `src/platform/tauri` | Typed command payloads, channels, events, native dialogs, media URLs and window operations. Wire types live in `contracts/`. It does not import feature state or UI. |
| `src/library` | Query/page cache, shared details, metadata coordination/mutations and vocabulary. It does not import feature components. |
| `src/features/gallery` | Own virtualizer (`gridGeometry`, `createVirtualGrid`), tiles, gesture geometry and selected IDs. |
| `src/features/search` | Search drafts, applied descriptors, suggestions/worker and tag-list browser. |
| `src/features/tagging` | Shared `TagEditor`, consumed by lightbox and bulk. |
| `src/features/bulk` | Selected metadata, group drafts, the floating bulk dock, the order board and the order dialog. |
| `src/features/lightbox` | Selected asset and navigation model, presentation, image controls and native video session. |
| `src/features/settings` | Operation models, progress, section views and confirmations. |
| `src/ui` | Reusable controls, DOM behavior and overlay ownership. It does not import feature or library code. |
| `src/i18n` | Resources, initialization, persistence and the Solid language binding. |
| `src/utils` | Framework-free helpers: tag normalization (`media.ts`) and search-token quoting (`searchTokens.ts`). |
| `src/test` | Shared DOM/Tauri mocks and owned test helpers. Tests otherwise live beside their owners. |

Feature views consume explicit models and callbacks. Application-wide composition belongs
in `app`; common persistence and cache coordination belong in `library`. Keep deterministic
helpers beside their domain, such as `filterService`, `selectionGeometry` and
`lightboxPanZoomService`. Components may manage local DOM interactions and call platform
adapters for view-owned actions such as clipboard/window behavior, but must not construct
raw invoke payloads. Follow the [IPC contract](../architecture/ipc-contract.md) when a
boundary changes.

## State ownership and lifetime

| State | Owner | Lifetime and reset |
| --- | --- | --- |
| View, scan highlight, theme and tile size | `createAppRuntime` | Application lifetime. Tile size starts at 188; only theme is persisted. Closing settings clears the highlight. |
| Search draft/applied descriptor | `features/search/createSearch` | Application lifetime. Commands keep synchronous drafts and publish reactive state; every valid submission invokes the library once. |
| Sparse query pages and navigation snapshot | `library/query/createAssetQuery` | Application lifetime; 128-item pages and at most 24 pages, mutated in place behind a `version` signal. Generations discard obsolete responses. |
| Complete details | `library/metadata/createDetailsCache` | One shared 256-entry LRU for lightbox and bulk. Query changes clear it; identity/generation checks reject stale metadata. Concurrent reads for one ID share a promise. |
| Canonical tags and metadata write ownership | `library/metadata/createAssetTagState` | Application lifetime; per-ID FIFO write queue with exclusive tokens ([ADR 0001](../adr/0001-per-asset-metadata-write-queue.md)), identity epoch, deletion invalidation and maintenance barrier. Active users pin records; inactive records have a 512-entry retention bound. |
| Known tags and suggestion worker | `createKnownTags` and runtime `SuggestionClient` | Application lifetime. The worker starts lazily, coalesces requests per editor and terminates on disposal. |
| Thumbnail loading | Each `ThumbnailImage` (`thumb://` URL from `thumbnailUrl`) and WebKit's image cache | Per mounted image. No frontend queue or store; load, retry and failure state belong to the current `src`. |
| Selected IDs and range anchor | `features/gallery/createSelection` | Survives view/query changes and page eviction. Query changes cancel ranges and clear the anchor; identity reset clears IDs. |
| Bulk metadata and group drafts | `features/bulk/createBulk` | Application lifetime; drafts reset when the selected-ID set changes. The mounted dock owns tag input/focus, its tab, the inline order draft and the order dialog. |
| Lightbox selection, navigation and save intents | `features/lightbox/createLightbox` | Application lifetime; close resets selection state, identity reset discards pending intents. |
| Lightbox sidebar, activity, confirmation and image controls | `createLightboxPresentation.ts`, `LightboxModal`, `image/createImageControls` | Mounted presentation lifetime; survives asset navigation where appropriate, resets on close/reopen. |
| Native playback | `video/createNativeVideoSession` | Active presentation session; logical close retires playback before the retained modal exits. |
| Settings locks, roots, progress and confirmations | `features/settings/createSettings` and its focused models | Application lifetime, including while the settings view is unmounted. |
| Language | i18next core and `LanguageProvider` | Singleton resources/persistence; one language subscription per provider tree, removed on disposal. |
| Geometry, gestures, popovers and local drafts | Mounted feature/UI owner | Observers, listeners, pointer capture, timers and frames are released with that owner. |

## Reactivity and cleanup

Models expose read-only reactive getters/accessors and explicit commands. Signals publish
independent values; memos derive state without effects copying values between owners.
Read reactive props inside JSX, memos or effect computations. Destructuring a stable model
object is safe; destructuring its current reactive values at component initialization freezes
them. Keep transport DTOs separate from editor drafts and the lightbox `SelectedAsset` view.

Solid 2 effects use compute/apply functions. Track dependencies in the computation and put
external writes or registrations in apply; return registration cleanup or use `onCleanup`
for the owning scope. Use `onSettled` for work that needs attached DOM. Ref callbacks capture
elements; subscriptions and async work still need an owner and disposal path.

Signal publication is batched. Admission locks, request generations, pending registries,
confirmation snapshots and navigation targets use synchronous local state so repeated
commands in one turn cannot dispatch duplicate writes or read an old target. Derive command
inputs before publishing; do not add production `flush()` calls to repair sequencing.
User-visible values still publish through reactive state. Tests use explicit scheduling
boundaries, deferred promises, disposal and reopen checks.

Late async listener registration must remove its listener immediately if the owner has
already disposed. Query/detail replies and video channels use generations or tokens
to prevent stale publication. Disposal does not imply cancellation of already-dispatched
Rust work; document cancellation separately for each operation. Lightbox image load callbacks
also check the keyed source activation, current element and active/disposed controls owner;
a DOM ref must not be reassigned by a late load event.

## Gallery and settings lifecycle

The gallery and settings are mutually exclusive children of `<main>`. View switching
unmounts DOM and local state while runtime models remain alive. Gallery owns a scroll
element below its header; settings scrolls in `<main>`. Neither saves scroll position
across remounts. Grid measurements and observers are recreated on return. Bulk selection
survives even though its dock unmounts.

`SettingsView` in `App.tsx` registers a nonmodal layer for Escape. Back and Escape call
`runtime.closeSettings`. The empty-library first-folder action sets the scan highlight
before opening settings. Settings operations continue while the gallery is visible.

## Lazy loading and delayed prefetch

`AppGalleryView` eagerly imports gallery, search and the bulk dock. Settings view and
`LightboxModal` use Solid `lazy`; their models are already in the runtime. `Loading` provides
a localized status for settings and a named loading dialog for lightbox. `LazyErrorBoundary`
and `LightboxBoundary` use `Errored` for localized failure UI and reload/Back/Close actions.
A new lightbox activation resets a failed view, including reopening the same ID; healthy
navigation retains its presentation owner. Reload remains the explicit recovery for a
rejected module download.

App schedules settings and lightbox imports after 1,500 ms and cancels the timer on disposal.
Opening a view sooner begins its import immediately. The lightbox presence owner stays
mounted after first activation so its closing content can finish the exit animation.

## Successful mutations and local patches

`library/metadata/createMutations.ts` queues each write per asset, starts it once earlier
writes on its IDs settle, awaits the platform command, publishes canonical tag results and patches loaded summaries/shared details.
`queryImpact.ts` evaluates the filter active when the write settles. Known-tag refresh is
best effort; group changes always refresh query order. Favorites refresh when membership
requires it. Feature models retain drafts, pending states and retry intent.

A summary or failed detail request cannot establish a complete tag base. Editors disable
replacement until canonical tags are known. An unsuccessful command makes no success patch.
Partial bulk results publish only acknowledged IDs and trigger missing-ID recovery.

Settings CSV import, restore and clear use `library.tags.runWithMutationBarrier` to deny
new metadata writes and drain admitted writes, both queued and dispatched. They invalidate affected identity/cache
state inside the barrier on both success and rejection, then refresh after release.
Restore resets the query; clear also empties vocabulary. See the exact
[settings reset matrix](../subsystems/settings-operations.md#exact-success-refresh-and-reset-matrix).
These frontend rules do not replace backend transactions or workflow locks.

## Runtime appearance and language effects

Theme and language are the only frontend preferences persisted in local storage:

- `media-tagger.theme` accepts `light` or `dark`, defaulting to `dark`. Bootstrap and
  runtime changes use `ui/dom/theme.ts`, which sets `<html data-theme>`, saves the preference
  and best-effort synchronizes the native window. Unavailable storage or failed reads use
  `dark`. Failed writes do not block DOM, runtime state or native theme changes.
  Native theme errors are ignored.
- `media-tagger.language` uses the supported language registry, then browser language,
  then English. `i18n/core.ts` owns initialization and persistence to storage and `<html lang>`.
  `i18n/solid.tsx` provides the reactive translator and normalized language accessor.
  Unavailable storage or failed reads fall back to browser language, then English.
  Failed writes do not interrupt language listeners, reactive UI updates or `<html lang>`.

Both owners catch storage-property access and storage-method errors at the preference
boundary. A failed write leaves the selected preference active for the current runtime;
it does not guarantee persistence on the next launch. Bootstrap and settings callers
use these same owners without additional storage guards.

Extend these owners for preference changes rather than reading storage in leaf components.
The [localization guide](../development/localization.md) owns resource invariants.

The GPUI port keeps the same two preferences in `ui-preferences.json` in its profile
directory (`{"theme":"light","language":"pl"}`), behind the `PrefsStore` port of
`media_tagger_client::prefs` (plan decision D6). `FilePrefsStore` writes a staging file
`.mediatagger-ui-preferences-<pid>-<n>.pending`, flushes it, renames it over the old file
and flushes the directory. Reading never fails: a missing, unreadable or damaged file
reads as nothing stored, and each member is read on its own like the two storage keys
(a theme other than exactly `light` or `dark` is ignored, a language is normalized).
The defaults are the ones above: dark, then system language, then English.

## UI primitives and styling

Reusable controls live in [`src/ui/controls`](../../src/ui/controls); modal primitives live in [`src/ui/overlays`](../../src/ui/overlays):

- `UiButton` supplies consistent sizing, variants, disabled styling, and `type="button"` by default.
- `UiIconButton` layers active and danger states over `UiButton`; callers still provide an accessible name.
- `UiIcon` centralizes the SVG set. Icons with no title or ARIA metadata are decorative and receive `aria-hidden`; a title or explicit ARIA metadata makes the icon expose image semantics.
- `UiChip`, `UiAlert`, `UiProgressBar`, and `UiSlider` centralize common display/control styling. `UiAlert` always uses `role="alert"`.
- `UiSegmentedControl` owns controlled native radio groups with translated labels, independent names, and content-based wrapping. An accessibility-hidden bold copy reserves each label’s selected width. The media filter uses it; filter submission stays in `SearchTagatorWrapper`.
- `UiModal` is the standard portal dialog primitive described below.
- `TagEditor` composes assigned chips and a borderless `SearchTagator` input inside one wrapping field. Callers supply controlled tags, draft, accessible labels, disabled/loading state, and mutation callbacks. Blank field space focuses the input; input focus highlights the field. The shared suggestion Retry stays mounted when focus leaves the input for the button. Activating it restores input focus and opens a new request; ordinary blur still closes the suggestion list. The field scrolls to keep the focused input visible after chip changes and resizing.
- Exact-token and confirmation inputs disable browser autocorrection in their owning components.

[`src/styles.css`](../../src/styles.css) imports Tailwind CSS, disables DaisyUI's stock theme set, and declares the app's `light` and `dark` DaisyUI themes. Components combine Tailwind utility classes, DaisyUI component classes such as `btn`, `progress`, and `loading`, and app CSS variables.

Prefer semantic DaisyUI colors (`primary`, `base-*`, `error`, and similar) and the app tokens for surfaces, borders, radii, shadows, fields, and window chrome. Reuse `--surface-*`, `--border-*`, `--radius-*`, and `--shadow-*` rather than adding isolated literal values for the same role. Keep theme differences in the theme blocks, not conditional class lists in components. Pass `className` for layout or a deliberate contextual adjustment; shared visual behavior belongs in the primitive.

Global styles establish full-height roots, typography, field treatment, visible keyboard focus for buttons, links, inputs, and selects, and themed scrollbars. Preserve native elements where possible so keyboard and accessibility behavior come for free.

The GPUI port carries the tokens of `src/styles.css` as Rust constants in `media_tagger_client::theme` (`theme/tokens.rs`): the colours of both theme blocks with the `:root` aliases resolved (`--bg-*`, `--surface-*`, `--window-chrome-bg`, the `color-mix()` tokens), radii, shadows, motion timings and the type scale (`text-xs` and `text-xl` and every line height are Tailwind defaults that `styles.css` does not override). `theme/parity_tests.rs` parses the stylesheet and fails when a value differs on either side or when a theme block, `[data-theme]` block or `:root` gains a custom property the constants do not carry; change a token in both places in one change.

### GPUI port: the text field

GPUI has no text field, so the port has one of its own ([ADR 0038](../adr/0038-gpui-text-field-own-element-and-key-context.md); caret, primary selection, Tab focus, drag scrolling and accessibility in [ADR 0048](../adr/0048-gpui-text-field-caret-primary-selection-and-webkit-parity.md)), in two layers:

- `media_tagger_client::text` is the editing model without a GUI. `LineEditor` holds the text, the selection (anchor and head, UTF-8 byte offsets), the text an input method is composing and the undo history. The caret moves by extended grapheme clusters and by words (UAX #29, `text/boundary.rs`); `text/utf16.rs` converts to and from the UTF-16 offsets of the platform's input protocol, and every entry point moves an offset to a character boundary before it is used. `KEYMAP` is the table of keys, `scroll_to_reveal` the horizontal shift that keeps the caret visible, and `field_visuals` the colours, focus ring and padding of the `input` rules of `src/styles.css` (its tests fail when those rules change). Two state machines without a timer of their own take the time as an argument and name their next deadline: `CaretBlink` (when the caret is shown) and `DragAutoscroll` (the beat of a selection dragged past the field's edge). `text::a11y` describes the field for assistive technology.
- `media_tagger_gpui::ui::text_input` draws it. `TextInput` is an entity that owns one `LineEditor`: it shapes the line, paints selection, text and caret clipped to the field, shows the placeholder while the text is empty, and connects keys, pointer (click, Shift+click, drag, double click for a word, triple click for everything), clipboard and GPUI's input handler to the model. `FieldChrome::Bare` drops the frame for a field inside a container that draws its own, as the tag editor does; `FieldChrome::Framed` is the same field inside a frame that stands for a daisyUI `.input` element (the rename field of the duplicate resolver), which leaves the 0.55 of `input:disabled` to that frame and takes the disabled text colour of `.input:disabled`; `FieldChrome::Outlined` replaces the `input` frame with a 1px border on `bg-base-100`, as the tag list's filter does (`border-base-content/12`, focus `border-primary/40` plus `--field-shadow-focus`), and draws the inset shadows inside the border as CSS does. A disabled field is dimmed, takes no input and cannot be focused. A read-only field (`TextInput::set_read_only`, `LineEditor::set_read_only`; `readonly` of a DOM `input`, used for the address of a link the About section could not open, [ADR 0052](../adr/0052-gpui-about-links-open-through-an-opener-that-answers.md)) looks like any field and keeps the focus, the selection by keys and pointer, the copy and the primary selection, and takes no change of its text: not from typing, deleting, paste, a middle click, undo, an input method (`accepts_text_input` is false) or assistive technology; a cut takes and copies nothing; it draws no caret, as WebKit paints one only where the selection can be edited (read from WebKit's source, not observed); its owner sets the text with `set_text`. The line is as high as the line height of the text style around the field and sits in the middle of a field with a fixed height; the element reads that line height while it is prepainted, because GPUI paints a deferred element (every dialog) without the text styles of its ancestors ([traps of the pinned GPUI](gpui-architecture.md#traps-of-the-pinned-gpui)).

The field is the only holder of the text being edited. Its owner listens for `TextInputEvent::Changed` and `SelectionChanged` and reads `text()` and `cursor()`; it writes with `set_text` (caret to the end, history dropped, no change when the text is the same) and `replace_range` (one undo step, caret behind the inserted text: how a suggestion completes a token). `set_accept` restricts what can be entered, which the group order uses for digits.

Inserted text is one line (`text::single_line`): line breaks at the end are dropped, every other line break becomes one space, with `\r\n` counting once, a tab becomes a space, and other control characters are dropped. This applies to typing, paste, composition and `set_text`. WebKit treats pasted line breaks the same way; it keeps a pasted tab.

Undo steps: consecutive typing is one step, a word typed after whitespace starts the next; a run of Backspace presses is one step, and so is a run of Delete presses; paste, cut, word deletion, typing over a selection and a finished composition are steps of their own; moving the caret closes the current step. A field keeps 100 steps.

The behaviour reference for what follows is an `<input type="text">` of WebKitGTK as the Tauri interface shows it; [ADR 0048](../adr/0048-gpui-text-field-caret-primary-selection-and-webkit-parity.md) has what was observed there.

- **Caret.** The caret is drawn only while the field has the focus, its window is the active one and nothing is selected; WebKit draws none in a window without input focus, and a window on a display without a window manager (the comparison harness) is active only once something gave it the input focus, which the harness does for the scenarios that send input and for no other. It blinks: shown for 600 ms and hidden for 600 ms (`CARET_BLINK_PHASE`, half of GTK's default `gtk-cursor-blink-time`, which is what WebKitGTK uses). Every change of the text or the selection, and the focus coming to the field, start the cycle again with the caret shown; a held pointer button keeps it shown, until its release or until the drag ends another way (a middle press, a lost focus, a disabled field). The element tells `CaretBlink` with every frame whether the field blinks and keeps one task that waits for the next change and asks for one frame, so an idle focused field costs a frame every 600 ms, and a field without the focus, with a selection or in an inactive window costs none. The task is dropped with the focus, the window's activity and the field. The user's `gtk-cursor-blink` and `gtk-cursor-blink-time` are not read.
- **Focus by Tab.** Tab and Shift+Tab that bring the focus into a field select its whole text. `ui::layers::move_focus`, the one place that handles Tab, publishes where the focus arrived (`TabArrival`), and the field it names calls `LineEditor::focus_gained(FocusCause::Keyboard)`. A press puts the caret under the pointer; a focus from code (Ctrl+K, the first focus of a dialog, a restored focus, a scripted focus) leaves the selection the field had.
- **Primary selection.** A selection the user makes goes to the primary selection of X11 and Wayland: at once when it is made with keys, a triple click or Tab, and on the release of the button after a drag or a double click. A caret writes nothing, so the last selection stays, and a selection an owner sets (`set_selection`, `select_all`) is not written. A middle press puts the caret under the pointer and focuses the field; the release pastes the primary selection at the pressed position (`LineEditor::paste_at`) unless the focus left the field in between. That paste follows the single-line rule and `set_accept` and is one undo step; a disabled field ignores it. GPUI reads and writes the primary selection synchronously, as it does the clipboard.
- **A drag past the edge.** While a selection is dragged with the pointer beyond the left or right edge of the field, the step of the drag repeats every 50 ms (`DRAG_AUTOSCROLL_INTERVAL`, WebKit's `autoscrollInterval`): the line scrolls, the same pointer position lies over a character further on, and the selection grows, faster the further out the pointer is. It ends when a step changes nothing (the line has ended), the pointer comes back, the button is released or the field loses the focus.

An owner that needs the place being edited reads `TextInput::selection_start()`, the start of the selection (`selectionStart` of a DOM input, which `SearchTagator` reads), not `cursor()`: with a selection made forwards, as Tab makes it, the two differ.

Not built: a multi-line field. A pasted tab becomes a space, which WebKit keeps.

A field made with `TextInput::themed` draws with the active theme and follows it when it changes; `TextInput::new` keeps the theme it is given.

### GPUI port: theme, controls and overlays

The port's counterparts of `src/ui/controls` and `src/ui/overlays` ([ADR 0039](../adr/0039-gpui-overlay-layers-and-controls.md)) are split like the text field:

- `media_tagger_client::controls` resolves each control's looks from the theme tokens and the Tailwind and DaisyUI classes of the Solid control (`button_visuals`, `icon_button_visuals`, `chip_visuals`, `alert_visuals`, `progress_visuals`, `slider_visuals`, `segmented_visuals`, `switch_visuals` for `toggle toggle-sm toggle-primary`, `spinner_visuals`) and holds what needs no GUI: `SliderRange` (step snapping, the keys of a range input: arrows by a step, Page keys by a tenth of the range, Home, End), `SegmentedKey` (arrows wrap), `HighlightTrack` (a port of `measureSegmentedHighlight`: a new selection slides, a changed layout or label snaps) and `DelayedReveal` (`.thumbnail-loader`: 300 ms invisible, then a 150 ms ease-out fade). Their tests read `src/styles.css` and the control sources and fail when a copied class changes. `media_tagger_client::icons` names the 22 icons of `UiIcon`; `media_tagger_client::overlay` holds the layer stack and the modal presence.
- `media_tagger_gpui::ui` draws them. `theme` keeps the active theme as a GPUI global (`set_active` redraws every window) and converts tokens; every control reads the active theme unless given one with `.theme(..)`. `fonts::register` adds Inter and JetBrains Mono: the two variable files of `public/fonts`, which the pinned GPUI draws in their default instance (weight 400), and a static instance for every other weight the interface uses (Inter 500, 600, 650 and 700, JetBrains Mono 500 and 600) from `src-gpui/crates/media_tagger_gpui/assets/fonts/`, cut out of the same files by `scripts/gpui-font-instances.py` ([ADR 0047](../adr/0047-gpui-static-font-instances-for-font-weights.md)). `window::init_application` calls it before the first window, and `ui::theme::app_root` gives every window's root the sans family. GPUI draws a weight with the face of the family whose weight is nearest, so a weight that has no instance yet needs one to be drawn as itself. GPUI has no letter spacing, so `letter-spacing` tokens are not applied. `assets::Assets` serves the icon files in `src-gpui/crates/media_tagger_gpui/assets/icons/` (one SVG per icon, the stroke style of `UiIcon`; the filled variant and the heavy variant, the `[stroke-width:2.4]` of the cross on a tag's remove button and on the dock's counter, are derived on load, and a test compares every file with `UiIcon.tsx`). Controls: `Button` (`Button::new` for `UiButton`, `Button::icon` for `UiIconButton` with `active` and `danger`), `Chip`, `Alert` (role `Alert`), `ProgressBar`, `Slider`, `SegmentedControl`, `Switch`, `Spinner`, `Icon`, the tooltip (`ui::tooltip`) and the overlay scrollbar (`ui::scrollbar`).

The slider and the segmented control are entities and are controlled: they emit `SliderEvent::Input` and `SegmentedEvent::Change` and draw the value their owner sets, so an owner that refuses a value keeps the old one on screen. A segmented group is one tab stop (the selected segment), the arrow keys move the focus around it and ask for the segment they land on, and the highlight slides only by position and size, never by layout. A click or Space asks only for a segment that is not selected. A switch asks with `on_change` and shows `checked` as given. Buttons, switches and segments are tab stops while enabled and draw the `:focus-visible` outline (a ring outside the element at the rule's offset from its border box, `ui::theme::focus_ring` with the element's `RingBorder`) only after keyboard input, and keep it through pointer moves until a press, as WebKit does: every ring asks `ui::focus_visible`, one flag per window over the rule `controls::FocusVisible` of the client crate ([ADR 0056](../adr/0056-gpui-focus-ring-follows-a-focus-visible-rule-of-its-own.md)). Enter and Space activate a focused button or switch (GPUI's keyboard click).

A `title` attribute of the Solid interface is a tooltip in the GPUI interface, with the same text: `Button::tooltip(text)` for `UiButton` and `UiIconButton`, which forward `title` to the button, and `TooltipExt::text_tooltip(text, cx)` for another element (a truncated file name or path, a tag button, the search field, a window button). The tooltip is the application's own, not GTK's: `media_tagger_client::controls::tooltip_visuals` takes `--surface-solid`, `--border-strong`, `--radius-control`, `--shadow-popover` and `text-xs` in the base content colour from the active theme, wraps at 320 px and starts 8 px right of and 18 px below the pointer; GPUI keeps it inside the window. It shows after `TOOLTIP_SHOW_DELAY` (500 ms, GTK's tooltip timeout) of a resting pointer, also on a disabled button, and goes when the pointer leaves, on a press, a wheel turn or a key, and with its element; it has no hitbox and no focus handle, so it takes neither a press nor the focus, and it changes no layout. GPUI itself does less on a press and on a key and keeps the text a tooltip was asked for with, and the primitive adds the rest. GPUI makes a tooltip from the frame in which the pointer came to rest and keeps its view while it shows, so a title that changes in between (the lightbox's heart, whose title follows the reply to the write and not the click; another language; the next file) would show as it was. `text_tooltip` gives its element a child that takes no room and keeps the element's title across frames, in GPUI's state of that element; the tooltip reads it each time it is drawn, so one that waits appears with the title its element has then, one that shows follows it, and an element that loses its title loses its tooltip. On a press GPUI takes away only a tooltip that shows, and not while the pointer is over the tooltip's own area; one that waits for its delay would show afterwards. `text_tooltip(text, cx)` counts the presses on its element, with any button (`controls::TooltipPresses`, a pure state machine in the client crate, one value for the pointer), and the tooltip draws nothing when a press has happened since its element was drawn or while a button is held: a press cancels a waiting tooltip as GTK does, and no tooltip appears during a drag that starts on a titled element. It is back when the pointer has moved with no button held and rested again, and in four cases only after the pointer has left the element and returned, because GPUI still holds the tooltip that draws nothing: the press came while the tooltip was waiting, the press came with the pointer over the tooltip's own area, the delay ran out while a button was held, as after a drag selection in the search field that lasts longer than the delay, or a modifier was pressed and released alone while the tooltip showed ([traps](gpui-architecture.md#traps-of-the-pinned-gpui)). On a key GPUI hides a tooltip only with the next frame, and a modifier pressed and released alone (Shift, Ctrl, Alt, Super) is no key press on X11 or Wayland; the tooltip listens for the next keystroke, which GPUI makes of a lone modifier too, and draws nothing from then on. After a key press it is back once the pointer has moved and rested again; after a lone modifier, once the pointer has left the element and returned. An inert button and an empty text show none. An element without a tooltip inside one that has one shows the outer text, as a `title` is inherited; a button with its own inside such an element takes `owns_pointer(true)`. `controls::TOOLTIP_SITES` is the list of the 29 `title` attributes of the Solid sources with the GPUI view of each; tests of both crates keep the list, the Solid sources and the views in step ([testing](../development/testing.md#gpui-workspace)). The text is not exposed to assistive technology.

A scroller of the Solid interface is an `overflow: auto` element over which WebKitGTK draws its overlay scrollbar. GPUI ships no scrollbar, so the GPUI interface draws one of its own for every scroller besides the gallery's grid, which keeps its position bar ([ADR 0049](../adr/0049-gpui-overlay-scrollbar-shared-primitive.md), [ADR 0042](../adr/0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md)). The rules are `media_tagger_client::controls::scrollbar`, with the values measured on the Tauri E2E build:

- The bar takes no layout space and is drawn only while the content is longer than its viewport. A scroll of the content and a pointer move over the scroller (of two nested scrollers, the inner one) show it: it appears over `OVERLAY_APPEAR` (1 s, most of it at once), stays for `OVERLAY_HOLD` (2 s) after the last scroll or move and fades over `OVERLAY_FADE` (3 s, most of it in the first second). Only its opacity changes. It stays while its thumb is held. `OverlayScrollbar` is that state machine over a clock the caller supplies, with `opacity(now)` and `deadline(now)`.
- The thumb is `--border-strong`, 3 px wide and 3 px from the right edge, with a 1 px line around it; its length is the viewport's share of a track that ends 6 px from the top and the bottom, at least 28 px (`overlay_bar_layout`). The right 21 px of the scroller are the bar's strip: with the pointer there the thumb is 8 px wide, the track gets an outline, and the thumb is WebKit's lighter shade under the pointer and while it is dragged (`overlay_scrollbar_visuals`, `Rgba::lightened`).
- A press in the strip goes to the bar and to nothing under it, and leaves the focus where it is. On the thumb it starts a drag, in which the thumb moves with the pointer; beside the thumb it scrolls so that the thumb's middle is under the pointer, and the drag goes on from there (`ScrollbarMetrics::press`, `ScrollbarDrag`, shared with the gallery's position bar). The wheel scrolls the content under the strip. The bar is no tab stop and has no key.
- `media_tagger_gpui::ui::scrollbar` draws it: `OverlayScrollbar` is kept by the view beside the scroller's `ScrollHandle`, and `bar.element(&handle)` is the scroller's last child (after a `list`, the next child of its parent). `ScrollArea` pairs both for a scroller that is not always drawn, which starts at its top when it comes back. While the bar rests one timer waits; while it appears or fades it asks for frames; hidden, it costs nothing, and its timer goes with the view and with the first frame drawn without the scroller. `OverlayScrollbar::rest` takes a bar back to rest for a scroll that is part of a start state: the navigation click of a comparison scenario scrolls the settings page, and its capture shows no bar.

| Scroller (GPUI view) | Solid element | Scroll state |
| --- | --- | --- |
| Settings page (`views/settings.rs`) | `overflow-y-auto` of the view's root in `App.tsx` (`.gallery-scroll`) | `ScrollHandle`, kept while the page is shown |
| Unfolded licence and privacy texts (`views/settings.rs`) | `max-h-80 overflow-auto` in `AboutSection.tsx` | `ScrollArea` each |
| Resolver's list (`views/settings/duplicates.rs`) | `overflow-auto pr-1` in `DuplicateResolverDialog.tsx` | the `ListState` |
| List of tags (`views/tag_list.rs`) | `overflow-y-auto` in `TagListModal.tsx` | `ScrollHandle`; the content is as high as all loaded rows, drawn or not |
| Suggestion lists (`views/search.rs`, shared with the tag editor) | `overflow-y-auto` in `SearchSuggestionsList.tsx` | `ScrollArea` of the owner |
| Frame of tags (`views/tag_editor.rs`) | `.panel-scroll` with `overflow-auto` in `TagEditor.tsx` | `ScrollHandle` |
| Lightbox panel's upper part and delete confirmation (`views/lightbox/sidebar.rs`) | `.panel-scroll` with `overflow-y-auto` in `LightboxToolbar.tsx` | `ScrollArea` each |
| Expanded dock (`views/bulk_dock.rs`) | `.bulk-dock--expanded { overflow-y: auto }` | `ScrollArea` |
| Order boards (`views/bulk_dock/board.rs`) | `.panel-scroll` with `overflow-y-auto` in `GroupOrderBoard.tsx` | `ScrollHandle` of the board |

Without a bar, as in the Solid interface: the gallery's grid (its own position bar and timeline), a text field's line (an `<input>` scrolls without one), and everything that is `overflow: hidden` there (dialog contents, the lightbox stage, truncated lines). A unit test of `ui::scrollbar` fails when a file below `views/` has a scroller without a bar.

GPUI draws an outer box shadow beneath the whole element, where CSS draws it only outside the border box, so a button whose fill lets the background through (an active icon button, a disabled button) draws without its outer `--shadow-control` (`ui::theme::shadows_beneath`); its colour inside matches the browser's. The segmented highlight is measured while a frame is prepainted, where a notify does not redraw the window, so a new position is drawn with the next frame.

Not built in GPUI: letter spacing (`tracking-[-0.01em]` of buttons), the multi-turn dash animation of DaisyUI's `loading-spinner` (the arc turns at a fixed length), and the virtual list of `ui/dom/createVirtualList` (epic E13).

## Motion

`src/styles.css` owns the shared motion tokens: `--motion-feedback` is 100 ms,
`--motion-entrance` is 150 ms, `--motion-exit` is 100 ms, and `--motion-ease` is a restrained ease-out curve.
Buttons, interactive chips, search options, media segments, settings navigation and
theme choices transition background, border color, text color and shadow. Keyboard
focus indicators remain immediate. DaisyUI button presses do not translate controls.

Use `motion-enter` for an opacity-only entrance after the element's layout is ready.
Positioned suggestion lists, the bulk dock and its tab panels and inline lightbox
information/confirmation use it. Suggestions keep the same mounted
list while typing, hiding it and pausing the fade while worker results are empty.
Their fade starts only once results and viewport positioning are available.
`UiModal` and `LightboxModal` use `createModalPresence` instead. Their backdrop and DOM
content fade together using the shared easing. `UiModal` opens in 150 ms and closes
in 100 ms. The lightbox uses local `--modal-entrance` and `--modal-exit` tokens for
75 ms opening and 50 ms closing, leaving inline entrances and other motion unchanged.
The presence model tracks opening, open, closing and hidden states. Interrupted
animations cancel their completion callbacks and fallback timers, so stale cleanup
cannot remove a reopened dialog. Animations and timers are cleaned on unmount.
A fullscreen image shell receives its own fade because browser top-layer elements
ignore ancestor opacity. Native video playback and GTK controls keep their existing
startup/shutdown behavior, while the WebView backdrop and dialog controls fade.

Keep modal owners mounted when their logical `open` becomes false. The standard
modal (`UiModal`) retains only its presentation props (`ariaLabel`, `labelledBy`, `describedBy`, `size`, `className`, `contentClassName`) until exit completes and renders its children live, so an owner whose content depends on state that changes at close snapshots that content itself with `createModalSnapshot`;
the lightbox retains its asset/editor props. Asset navigation keeps the same presence
owner and does not replay the entrance. On logical close, release the layer, focus
trap, background inertness and body scroll lock immediately. The closing content is
inert and aria-hidden; the backdrop remains a pointer shield until removal. Reduced
motion shows and removes dialogs immediately, including when the preference changes
during a fade. No persistent image compositing hints are added.
Gallery hover/selection shadows and the checkmark opacity use control feedback.
Tiles, thumbnail arrivals, reordering and virtual scrolling have no entrance animation.

Outside the segmented highlight described below, never transition dimensions, spacing,
offsets or grid tracks, or add scale-up, bounce, stagger, delayed layout or automatic scrolling. Preserve scroll containers, gutters,
portal positioning and clipping; do not hide overflow globally to conceal a defect.
Functional layout changes remain immediate. Other decorative motion belongs in CSS. The lightbox's existing clipped 200 ms drawer slide and matching
retention timer remain the exception, including native-video bounds coordination.
Keep media, zoom/pan transforms, fullscreen geometry and native containers outside
decorative motion. DOM controls still receive shared feedback.

`UiSegmentedControl` is a bounded exception. Only its non-interactive, absolute-positioned
highlight transitions translation, width and height over 150 ms with `--motion-ease`.
Labels and adjacent controls keep their geometry when selection changes. Measurement
stays inside the component: the owned `segmentedHighlight` DOM helper places the highlight after attachment, and
`ResizeObserver` snaps it after wrapping, resizing or font changes. Translated-label
changes also snap. Native radio selection and external controlled-value updates slide
from the current highlight position, including during rapid changes. Observers disconnect
on cleanup. No dependency, timer or application state coordinates this animation.

Under `prefers-reduced-motion: reduce`, decorative entrances and transitions stop;
loading spinners and pulses continue. State feedback and existing modal focus,
inertness and keyboard handling remain available. The desktop animation regression
in `e2e/specs/animations.e2e.js` samples live scroll geometry across interactions and
compares layout-changing actions with animations disabled.

## Light and dark visual system

Both themes share geometry and typography. The palette is defined in `src/styles.css`:

| Role | Light | Dark |
| --- | --- | --- |
| Workspace | `#F4F6F5` | `#141618` |
| Toolbar and panels | `#FFFFFF` | `#202224` |
| Raised controls | `#E8EEEB` | `#232528` |
| Dividers | `#CCD7D0` | `#2C2E31` |
| Main text | `#17241E` | `#F4F6F5` |
| Secondary text | `#52635A` | `#A5B0AA` |
| Primary green | `#087F5B` | `#10B981` |
| Favorite heart | `#C64B57` | `#D95D67` |

`UiIconButton` uses `--color-favorite` for active hearts in the favorites filter,
bulk favorites, and lightbox favorite control. The filled heart uses the solid color,
with a 12% background tint and a 40% border. Other active icons keep their primary
color treatment. Disabled opacity and keyboard focus follow the shared button styles.

The root stays at 16px for Tailwind rem sizing; body copy is 13px, utility labels 12px,
and headings 18/24px. Inter and JetBrains Mono are bundled under `public/fonts/` with
SIL OFL licenses. Inter covers the interface; paths and metadata use JetBrains Mono.
System fonts remain fallbacks for other scripts. Tile corners are 4px, controls 6px,
and panels/dialogs 8px. Buttons are 32px high. Green text in the light theme uses
`--color-primary-text: #076C4D` for 4.5:1 contrast on raised controls, while filled
buttons retain the specified `#087F5B` accent and white text. Both themes use the same geometry.

`SearchTagatorWrapper` composes the identity, search field and Settings action in a 52px desktop row.
The second row targets 44px and contains media kind, favorites, tag browsing, the result
count, bulk mode and thumbnail sizing. Media kind is a native radio group styled as a
segmented selector, with localized All, Images, GIF and Video choices. The track uses a muted
background and an inset border; the selected segment has a solid primary-green fill and
primary-content text. Only unselected segments receive the raised hover background. Arrow keys change
kind; the existing parent-commit search semantics are preserved. Both rows belong to a
full-width, non-scrolling header and can grow when controls wrap, with search on its own
row below 700px. The gallery scroll viewport fills the remaining height. Ctrl+K / Cmd+K focuses the existing search input without changing or applying its draft. An open modal or inert search field blocks the shortcut. The placeholder gives one valid query; the field tooltip (`search.syntaxHint`, localized; the `tags` and `gN` grammar tokens stay literal) separates further examples onto individual lines.
The gallery retains square tiles and measured 12px gaps. Bulk selection uses a green
outline plus a checkmark; opaque Video badges use purple `#6D28D9` and GIF badges use blue `#1D4ED8`, both with white text in either theme. Their bottom and right offsets are 4px; selection checkmarks retain their original position.
Group backings retain their dedicated `--gallery-group-bg` and `--gallery-group-edge` tokens.

Desktop windows omit native decorations. `WindowControls` adds localized minimize,
maximize/restore and close buttons to the gallery and settings headers. Only the first gallery header
row and the settings header use Tauri's `data-tauri-drag-region="deep"`: background, gaps,
identity, headings and other non-interactive text can move the window. Native buttons,
selects, labels and interactive roles are excluded by Tauri. The whole search field and window-control
group explicitly set the attribute to `false`. The second gallery toolbar row does not drag
the window. Drag areas use the default cursor without changing control cursors.
Double-clicking a draggable area maximizes/restores the window. No separate move handle is
needed, and descendants retain pointer events so inputs and action icons stay interactive.
Invisible edge/corner handles support native resizing and disappear while maximized or fullscreen.
The controls are omitted in browser previews. Window actions use Tauri's window API; resize
listeners are removed on view changes, including registration that resolves after owner disposal.
Modal overlays keep their existing dismissal controls and keyboard behavior.

Bulk editing uses a dock floating at the bottom centre of the gallery viewport
(`.bulk-dock`, positioned in `.workspace-viewport`; [ADR 0035](../adr/0035-bulk-actions-floating-dock.md)).
The gallery keeps its full width. The dock is a 100px chip until something is selected, then
grows to `min(760px, 100% - 32px)`, and its Group & order tab gets a fixed tall height
(`min(72cqh, 680px)`, from the viewport's CSS size container). The size changes instantly; only
the content fades in (`motion-enter`), per the no-layout-animation rule. The dock is centred
with auto margins rather than a transform. The order board's drag ghost is portaled to
`document.body`, so it stays viewport-relative and the dock's stacking context (z-index 30, below
the workspace header) cannot paint over it. Its tag suggestions open above the input through the existing viewport
portal so dock overflow cannot clip them.

Full-page settings uses 240px navigation beside mounted sections at widths of at least
1000px, and wrapping navigation above the content below that width. Navigation focuses and
scrolls to the corresponding section without changing the URL or unmounting operation UI.
The active marker follows the scroll position; settings section choice is not persisted.
Sections appear in scan, appearance, language, import/export, duplicates, danger-zone and About order.
Operations pair descriptions with actions in compact rows, stacking below 700px.
Language keeps its selector below the description at every viewport width.
Appearance uses native light/dark radio choices with decorative CSS previews. Only the
selected choice is a Tab stop; arrow keys select the adjacent choice. The preference values,
dark default, storage service and native theme synchronization are unchanged.

Keep shared field rules in the CSS base layer so component utilities can make deliberate
adjustments. Avoid adding nested field outlines, panel blur, decorative gradients, or
pill-shaped buttons. Native video controls retain their contrast gradient over the picture.

## Modal and overlay conventions

[UiLayerProvider](../../src/ui/overlays/UiLayerProvider.tsx), mounted by `App`, owns the DOM layer stack. [UiModal](../../src/ui/overlays/UiModal.tsx) and the specialized lightbox register modal layers and portal into `document.body`. `SettingsView` registers a nonmodal layer for page-level Escape. While bulk mode is enabled, the gallery registers a nonmodal layer that clears selection and cancels rectangle work on Escape. A modal above it receives Escape first.

- Only the top registered layer receives managed Escape dismissal. A locked top layer does not select a lower layer as a fallback. UiModal backdrop dismissal also checks top-layer ownership.
- A top modal makes `#root` and lower registered modal elements inert and aria-hidden, and locks body scrolling. Cleanup removes those attributes and restores the previous body overflow.
- Initial focus selects `[data-initial-focus]`, then the first tabbable descendant, then the container. Tab and Shift+Tab wrap inside the top modal.
- Unregistering a layer restores the supplied trigger or the previously focused connected element on the next frame. If unavailable, it tries the next layer's initial focus while that layer is still registered. Nonmodal layers never block the restore: leaving Settings with bulk mode on restores `#open-settings-button` even though the remounted gallery registers its bulk layer first. The restore is skipped only when a modal layer sits above the released layer, or when a modal layer registered after the release, because that modal takes its own initial focus. A layer released below a nonmodal layer restores only focus that was lost (focus on `body` or a disconnected element).
- `UiModal` requires exactly one of `ariaLabel` or `labelledBy` in its props and renders `role="dialog"` with `aria-modal="true"`. It supports four width presets and independently configurable Escape/backdrop closing.

Provide translated names and explicit close actions. Register new overlays with the shared manager instead of adding independent global Escape listeners. Lightbox image/native fullscreen and inline confirmation still have specialized key handling, described in [lightbox](../subsystems/lightbox.md#fullscreen-and-keyboard-behavior).

### GPUI port: layers and modals

`media_tagger_client::overlay::LayerStack` makes the decisions of `UiLayerProvider` above (top layer only for Escape, initial focus of a modal still on top one frame later, the restore rules on release) and `media_tagger_gpui::ui::layers` applies them ([ADR 0039](../adr/0039-gpui-overlay-layers-and-controls.md)):

- Every window's content goes inside `layers::root(cx)`, which binds Escape, Tab and Shift+Tab in the key context `UiLayers` and tracks the root focus handle. The window focuses the root when it opens and from `on_focus_lost` (`layers::focus_root`): GPUI sends keys along the focused element's path, and with nothing focused no binding of the application matches. A click on an empty part of the window focuses the root, as a click on the body does in a browser.
- An overlay registers with `layers::register` (`LayerOptions::modal` or `nonmodal`) and releases with `layers::release`, optionally naming where the focus goes back (`getRestoreFocus`). Escape that closes nothing propagates.
- Tab inside a top modal wraps from its last tab stop to its first and back, and comes back into it from anywhere; a modal without a tab stop keeps the focus on its container. `layers::move_focus` is Tab and Shift+Tab for the whole window; when it moved the focus it sets the global `TabArrival` to the element the focus arrived at, which a [text field](#gpui-port-the-text-field) observes to select its text. The first focus of a modal and a restored focus are set directly and are no arrival.
- `ModalState` plus `Modal` is `UiModal`: the owner keeps the state and renders the element every frame with its content. Escape (top layer, unless `set_close_on_escape(false)`) and a press on the backdrop (open, top layer, unless `set_close_on_overlay_click(false)`) emit `ModalEvent::Dismiss`; the owner closes. The dialog draws over the whole window in the four width presets of `ModalSize`, with role `Dialog` and the given label while open. It fades in over 150 ms and out over 100 ms by opacity only (`ModalMotion::LIGHTBOX` has 75 ms and 50 ms), stays drawn and blocks the pointer while it fades out, and takes no input then (a focus inside it moves to the window's root at once, as a browser moves it off `inert` content, and Tab passes over its tab stops: the layer stack remembers the container of a released modal for as long as it is drawn); `ModalSnapshot` keeps the values it showed open. With GPUI's reduced motion the fades end at once.

Not modelled in GPUI: `inert`/`aria-hidden` on the background and body scroll locking; a modal occludes the pointer and traps Tab instead.

## Keyboard and accessibility

Native controls, translated accessible names, pressed states, listbox suggestions, alerts, and status regions are the normal conventions. Global styles provide immediate focus-visible feedback and a reduced-motion rule that disables decorative motion and smooth scrolling while preserving loading indicators.

The layer manager's tabbable selector excludes disabled controls, hidden elements, and inert ancestors, but it does not perform a complete computed-visibility or browser tab-order calculation. Standalone components rendered without the provider receive only fallback Escape handling. Tests that claim focus trapping or nested dismissal must mount the provider.

When the lightbox panel is collapsed, reopen and close controls float at the top right of the media column. An open panel places Close beside its collapse arrow. Floating controls and the bottom action row fade after three seconds of inactivity; the open panel remains visible. Images and GIFs extend underneath them; windowed native video reserves 44px above its surface. Video fullscreen hides the controls and removes that space. Information controls live in the sidebar only.

GTK video controls are native widgets outside the DOM layer manager. Windowed Escape from those controls reaches `LightboxContent` through the session-checked video channel. The owner checks active/top-layer state and deletion/fullscreen locks, then dismisses confirmation before a narrow drawer or the preview. The event does not synthesize a DOM key or bypass layer ownership. WebView-focus Escape retains its normal DOM handling. Changes to video bounds, fullscreen, or sidebar visibility need desktop verification as well as DOM tests. See [native media presentation](../subsystems/lightbox.md#media-presentation).

Bulk ordering uses one `GroupOrderBoard` in two places: inline in the dock's Group & order tab and in the larger group-order modal. Only one is mounted at a time (the inline board unmounts while the modal is open), and each registers its drag listeners only while active. The dock tabs are a `role="tablist"` with roving `tabindex` and ArrowLeft/ArrowRight/Home/End. Board handles support ArrowLeft/ArrowRight for adjacent positions, with Up/Down moving by grid row. The modal uses the shared modal layer, keeps changes in a local draft until Save order, and restores the triggering button on close. `UiProgressBar` uses its supplied label as its accessible name. Component tests cover selected roles and focus transitions; they do not establish full screen-reader, contrast, zoom, or keyboard-only accessibility.

### GPUI port: keys and text fields

A DOM key handler asks whether the event target is editable. GPUI has no such check: key bindings run before text input, and a binding is chosen by how deep its key context sits in the ancestry of the focused element. The port's [text field](#gpui-port-the-text-field) binds its keys (`media_tagger_client::text::KEYMAP`) in the key context `TextInput`, so with the focus in a field they are the deepest match and a shortcut bound further out does not fire for a key the field handles. That holds only when every shortcut follows two rules ([ADR 0038](../adr/0038-gpui-text-field-own-element-and-key-context.md)):

- A shortcut is never bound without a key context. A binding without one counts as deep as the focused element and, registered after the field's, would take Enter, Escape or Ctrl+A away from it.
- A shortcut on a key that types a character (a letter, a digit, Space, with or without Shift) is bound with `text_input::outside_text_input(context)`, which is `(context) && !TextInput`. The field cannot claim such a key itself.

A shortcut on a key the field does not use, such as Ctrl+K, fires with the focus in a field, as in the Tauri interface.

| Key in a field | What happens |
| --- | --- |
| Left, Right, Home, End, with Shift to select and Ctrl for words | The caret moves by grapheme cluster or word. Left and Right collapse a selection to its end on that side. |
| Up, Down | `actions::Up` and `Down`: the owner may take them in the capture phase (`capture_action`) to walk a list; otherwise the caret goes to the start or the end. Shift+Up and Shift+Down select to there. |
| Backspace, Delete, with Ctrl for a word | Deletes the selection, else one grapheme cluster or word. Backspace removes the whole cluster, also a base with its combining marks, as WebKitGTK does ([ADR 0048](../adr/0048-gpui-text-field-caret-primary-selection-and-webkit-parity.md)). |
| Ctrl+A, Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y | Select all, undo, redo. |
| Tab, Shift+Tab | Not the field's: the layer stack moves the focus, and the field it arrives at selects its text. |
| Ctrl+C, Ctrl+X, Ctrl+V (also Ctrl+Insert, Shift+Delete, Shift+Insert) | Clipboard. Copy and cut do nothing without a selection. |
| Enter, Escape | `actions::Confirm` and `Cancel`, which the field leaves to its owner: an element around the field handles them with `on_action`. An owner that has nothing to do calls `cx.propagate()`, and the keystroke falls through to the next binding further out (the Escape of a dialog). While an input method is composing, they end the composition and go no further. |

Disabling a field that has the focus removes the focus from the window. The application shell has to take it back (`on_focus_lost`), because without a focused element no key context is in the dispatch path and no shortcut matches. The shell does: it focuses the layer stack's root when the window opens and whenever the focus is lost.

The application's key contexts are `media_tagger_client::shortcuts::KeyContext`: `Shell`, which sits on the window's root next to `UiLayers` (the root holds the focus when nothing else does, so a `Shell` binding is always on the path), `Gallery` and `Settings` on the two views, and `Lightbox` on the open lightbox. `SHORTCUTS` is the registry of application shortcuts. The shell binds only Ctrl+K and its platform-key twin (`ShortcutCommand::FocusSearch`, `views::search::key_bindings`), which put the focus in the gallery's search field unless the settings page is shown or a modal layer is open (`ui::layers::has_modal`), as `SearchTagatorWrapper` does; besides that the Tauri shell binds no key but the layer stack's Escape. The gallery binds the keys that scroll its grid, which a webview's scroller handles natively (Home, End, Page Up, Page Down, Up, Down, in `Gallery`; `views::gallery::key_bindings` turns the entries into GPUI bindings and `views::init` registers them), and Ctrl+A with its platform-key twin, which select every result while selection mode is on and the gallery's own layer is the top one (otherwise the key goes on; [selection](../subsystems/search-tags-and-media-groups.md#gpui-port-selection-and-gestures)). They act while the focus is inside the gallery view, where a text field, the slider or the segmented control bind the same keys deeper and win; the gallery's position bar and month timeline bind nothing but handle the same actions themselves while focused (rows and pages, or months and years), since GPUI gives an action to the deepest listener on the focus path; with the focus on the window root no `Gallery` binding is on the path. The tag list's dialog is drawn from the search header, so its focus path runs through the `Gallery` context; the gallery's actions do nothing while a modal layer is open (`ui::layers::has_modal`), as the rest of the page is inert under a Solid dialog. Its tag buttons bind Shift+Enter and Shift+Space in their own context `TagListChip` (`views::tag_list::key_bindings`); Space types a character, so Shift+Space is bound with `outside_text_input`. The bulk dock lies inside the gallery view as well: its tab buttons bind Left, Right, Home and End in `BulkDockTab` and the grips of its order boards bind the four arrows in `GroupOrderHandle` (`views::bulk_dock::key_bindings`), deeper than the gallery's bindings of the same keys, and with the focus anywhere else in the dock the gallery's scroll actions are taken by the dock and do nothing. A press on a part of the dock that cannot be focused gives the focus to the grid's viewport, which stands for the body the webview gives it to, so the gallery's keys act again. The lightbox is drawn by the shell over either view, so its context `Lightbox` (together with `UiModal` on its dialog) is nested in `Shell` and not in `Gallery`: it binds Arrow left and right (previous and next asset), `f` and Shift+`f` (fullscreen), `0` (reset zoom), `+` and `=` (zoom in) and `-` (zoom out) from the registry (`views::lightbox::key_bindings`). All but the arrows type a character and are bound with `outside_text_input` (`types_a_character` tells which keys need it); the arrows need no such rule, because a focused field binds them deeper. Whether a key acts is the session's decision (`Session::key`: not under another layer, an open confirmation, a running deletion or the drawer of a narrow window); a key it does not take goes on to the next binding ([lightbox](../subsystems/lightbox.md#gpui-port-the-lightbox-view)). The settings page binds keys in two contexts of its own inside `Settings` (`views::settings::key_bindings`): the theme cards' group `SettingsThemeChoice` binds the four arrows, which move the focus and the theme to the other card (the checked card is the group's one tab stop, as with native radios), and the language field `SettingsLanguageSelect` binds Up, Down, Home and End, which open its list or mark a language in it; Enter or Space on the field picks the marked language while the list is open and otherwise opens or closes it, and Escape closes the list through its layer. The navigation links and the legal texts' summaries are tab stops that Enter and Space activate (GPUI's keyboard click). The two link buttons of the About section are disabled while a link is being opened; the one that had the focus gets it back when the opener has answered, unless something else took the focus meanwhile (a disabled button of this interface gives the focus up, and the shell puts a lost focus on the layer root). An activated navigation link, by pointer or by keyboard, moves the focus to its section, which is focusable without being a tab stop (`tabindex="-1"` in `SettingsPanel.tsx`): the next Tab reaches the first control of that section, and the section draws the base focus ring only after keyboard input (`ui::focus_visible`). Tab on the page goes through the header's controls, the navigation links and then the sections' controls, as in the Tauri page's DOM; `SettingsView` draws the navigation before the sections for that, since GPUI orders tab stops as they are drawn. There are no context menus, as in Tauri.

The field sets the accessibility role `TextInput` and the label given with `set_label`. While assistive technology is connected (`Window::is_a11y_active`) it also exposes its value (`aria_value`), its placeholder (`aria_placeholder`), its disabled and its read-only state, and its text as AccessKit text runs with the caret and the selection as positions in them (`a11y_synthetic_children`; GPUI re-exports AccessKit as `gpui::accesskit`). A character of a run is a grapheme cluster and a word starts where Ctrl+Left stops, so reading by character and word follows the keys; a run holds at most 255 characters. The field takes the actions `SetValue`, `ReplaceSelectedText` and `SetTextSelection` through the editing model: the single-line rule, the filter and the owner's `Changed` event apply as for typing. A read-only field takes `SetTextSelection` alone. `TextInput::accessibility()` returns the description (`text::a11y::FieldAccessibility`), which is what the tests read, because GPUI's test platform builds no accessibility tree; the field was not checked with a screen reader, and the bounds of single characters are not exposed. A suggestion list has the role `ListBox` with the translated name its owner gives (`listboxAriaLabel`: `search.tagSuggestions`, `lightbox.taggingSuggestions`, `bulk.tagModal.suggestions`) and options with the role `ListBoxOption`, the active one selected. GPUI has no live regions, and a tooltip's text is not exposed as an accessible description; [keyboard and focus](gpui-architecture.md#keyboard-and-focus) lists what differs from the Tauri interface.

The candidate window of an input method is placed from the caret's bounds, and GPUI's Linux backends get them in two ways. Between compositions the field calls `Window::invalidate_character_coordinates` in every frame in which the caret can have moved (the field took the focus, the text or the selection changed, the line moved or scrolled), and GPUI hands the bounds over after that frame; the backends ignore them while a composition runs. During a composition they ask `bounds_for_range` right after changing the text, before the frame with that text is drawn. The field then answers from the line of the last frame: offsets inside the text both have in common are exact, and anything behind it is placed at its end, which is where the composition starts. Composition was tested through GPUI's input handler in that order of calls; a real input method on X11 or Wayland has not been driven.

## Safe change checklist

1. Choose an owner and state whether values survive view switching, close/reopen and restart.
2. Keep application composition in `app`, feature models beside their views and shared cache/mutation behavior in `library`.
3. Construct IPC only in `platform/tauri`; preserve backend-first writes and canonical publication.
4. Clean up registrations, frames and timers; reject late async publication after disposal or identity changes.
5. Preserve loading/error boundaries, modal presence, focus restoration and logical-close cleanup.
6. Reuse controls and theme tokens; localize visible and accessible text in every locale.
7. Verify at the layer that observes the change, adding desktop checks for actual WebView/native behavior.

## Test map

- `src/app/__tests__` covers bootstrap/disposal, runtime composition, view replacement,
  language/theme persistence, lazy loading/failure and lightbox error recovery.
- `src/library/**/__tests__` covers query/cache bounds, races, metadata admission,
  canonical publication, maintenance, and vocabulary.
- `src/features/**/__tests__` covers feature models and DOM behavior. Virtual grid, order and
  duplicate-list tests drive `features/gallery/gridGeometry.ts`, `createVirtualGrid` and
  `ui/dom/createVirtualList.ts` with controlled DOM geometry.
- `src/ui/**/__tests__` covers modal presence, nested dismissal, focus, inertness,
  controls and thumbnail images. Mount `UiLayerProvider` when asserting layer behavior.
- GPUI port: `src-gpui/crates/media_tagger_client/src/runtime/tests.rs` covers the
  application runtime (start once, startup scan outcomes, late replies, preference
  saves, tile size), `window_chrome.rs` and `shell.rs` the decorations and the header,
  and `src-gpui/crates/media_tagger_gpui/tests/shell_window.rs` the shell on GPUI's test
  platform (view switch keeps the runtime and remakes the view, Escape and focus return,
  a failed startup scan, live theme and language, the bundled fonts on the real text
  system) and through the headless renderer.
- GPUI port: `src-gpui/crates/media_tagger_client/src/text/` and
  `src-gpui/crates/media_tagger_client/tests/text_editor.rs` cover the editing model of the
  text field (with the caret's blink cycle, the drag's beat and the accessibility
  description), `src-gpui/crates/media_tagger_gpui/tests/text_input.rs` the field itself
  (caret, primary selection and middle click, a drag past the edge on the executor's
  clock) and `tests/text_input_owner.rs` the field inside an owner (focus by Tab), both
  on GPUI's test platform
  ([GPUI workspace](../development/testing.md#gpui-workspace)).

Use direct inputs/outputs for pure helpers, owned `renderHook` for models and Testing
Library for components. `src/test/renderSolid.tsx` changes props under the same owner;
`settle.ts` provides explicit batch boundaries. Deferred IPC establishes race ordering.
Consult [testing](../development/testing.md) for commands and desktop opt-ins.
