# Lightbox

The lightbox is the selected-asset workspace layered over the gallery. It owns full-media presentation, per-asset editing, deletion confirmation, image transforms, video playback, fullscreen, and keyboard navigation. Its logic lives in the client crate without a GUI (`src-gpui/crates/media_tagger_client/src/lightbox/`): the model of the selected asset in the application runtime and what one opening of the view decides. The GPUI adapter draws it (`src-gpui/crates/media_tagger_gpui/src/views/lightbox.rs` and `views/lightbox/`), reads and decodes originals (`media.rs`, `media/`) and plays videos with libmpv (`video/`).

Related documentation:

- [Library query and gallery](library-query-and-gallery.md) describes query sessions, summary objects, the global index, and the page cache used by lightbox navigation.
- [Search, tags, and media groups](search-tags-and-media-groups.md) defines tag normalization, favorites, group semantics, the per-asset write queue and the details cache shared with the lightbox.
- [System overview](../architecture/system-overview.md#the-backend-port-and-the-model-convention) covers the `Backend` port the lightbox's reads and writes go through.
- [GPUI architecture](../frontend/gpui-architecture.md) defines model, view, layer, focus and tooltip conventions.
- [Database](database.md) covers library revisions changed by lightbox mutations.
- [Thumbnails](thumbnails.md) covers gallery previews; the lightbox itself decodes the original file rather than a thumbnail.

## The lightbox model

Epic E15 put the selection lifecycle, navigation and edits in the client crate
([ADR 0037](../adr/0037-gpui-client-backend-port-and-model-convention.md),
[ADR 0045](../adr/0045-gpui-lightbox-model-embedded-with-a-ticket-range-and-tag-saves-as-changes.md)).
The view and the image stage are described in [the next section](#the-lightbox-view), the
video in [the video](#the-video); animated pictures follow
[ADR 0058](../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md).

| Client module (`media_tagger_client::lightbox`) | Owns |
| --- | --- |
| `model.rs` | `Lightbox` with `LightboxCommand`, `LightboxInput`, `LightboxEffect`, `LightboxEvent`, the selection `SelectedAsset` and the read view `LightboxView` |
| `intents.rs` | tag intents, their rebase, and the pending writes |
| `presentation.rs` | `Sidebar`, `Activity`, `GroupClipboard`, `PathClipboard` |
| `delete_confirm.rs` | `DeleteConfirm`, `DeleteNotice` |
| `bulk::parse_media_group_order` | the order draft, shared with the bulk dock |

- **Model in the runtime.** `Lightbox` is embedded in `AppRuntime` next to the library
  (`RuntimeInput::Lightbox(LightboxCommand)`, `AppRuntime::lightbox`), so the selection
  survives every view. It reads the library through the `LightboxEnv` the runtime lends it
  with every input and changes nothing itself: every effect is an input of the library model
  (a details read, a tag pin, a write, a ticketed query read, a query refresh) that the runtime
  applies in the same turn. Its tickets are `LIGHTBOX_TICKET_BASE` (2^60) up to the bulk
  model's 2^61, for query reads and library commands alike; the runtime hands it the answers
  with such a ticket and every `MetadataCommit`, and they show up in neither
  `take_query_events` nor `take_library_events`. After the answers of a turn the runtime sends
  `LightboxInput::Sync`, which follows, in this order, the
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
  row the read gives up and shows the failure with Retry.
  When the selected asset loses its complete tag list while its details are ready (a
  selection-wide write), the model re-reads once the write queue is empty.
- **Navigation.** `Previous` and `Next` step from the target of the last press, modulo the
  query's `total`, through `QueryInput::ReadAsset`; only the answer of the latest press
  selects. A row that cannot be read rolls the target back to the shown asset, keeps the
  failed index and shows `lightbox.navigation.failed`; `RetryNavigation` reads that index again
  with `QueryInput::RetryAsset`, or refreshes the query when the position was lost. Keys do
  nothing while a refresh is pending or the index is unknown, except when the shown asset has
  left the result (status `missing`, see Position): the model then keeps the index the asset
  had in the result it left, `Next` reads the row that now sits at that index (the one that
  followed it) and `Previous` the row before it, both modulo the new `total`, and the answer
  selects that row like any navigation. After the details arrived, or
  for a cached selection, the rows before and after the shown index are read and their
  details loaded into the shared cache; a result of one row prefetches nothing.
- **Position.** When the query epoch or its pending flag changes, the selected ID is looked up
  in the cached rows of the new result and then with `QueryInput::ResolvePosition`:
  `resolving`, then `ready`, `missing` (the lightbox stays open; the former index stays the anchor of the
  keys until the asset is found again or another one is selected) or `failed`. A refresh that
  fails ends in `failed` through the same lookup, which the query answers at once without a
  session.
- **Tags.** The model is the only owner of the lightbox's tag saves: one write per asset at a
  time, and edits made while it runs are saved by one following write. A save is
  `Mutation::SaveTags` with `TagEdit::Change`, the tags the editor added and removed relative
  to the canonical list it was made on, which the library applies to the canonical tags of the
  moment it sends. A writer queued ahead is therefore merged, not undone, and the editor shows
  the same merge as soon as that writer's tags are published. The backend stores tags sorted. A save into a category deleted meanwhile (`CATEGORY_NOT_FOUND`) drops that category from the pending write (`TagIntent::failed_without_category`) and re-reads the known tags, so Retry sends the tags without it and the field disappears. A refused or failed write keeps the wanted tags with Retry, also when the lightbox is
  closed and reopened; a queued edit whose base a selection-wide write dropped fails instead of
  looking saved, and its Retry merges it onto the re-read tags. An identity reset closes the
  selection and forgets every intent, and the answer of a write from before publishes
  nothing.
- **Favorite and media group.** Pending state is counted per asset and identity epoch and is
  taken over when the asset is selected again in that epoch; a repeated favorite toggle queues
  behind the pending one and reverses it. Group drafts follow canonical values until the user
  touches them; an invalid order draft stays visible and disables Apply until corrected or
  cleared.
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
  its way this answer does not say what the backend made of it; nothing is left to show it.
- **View-owned machines.** `Sidebar`, `Activity`, `GroupClipboard` and `DeleteConfirm` are
  owned by the lightbox view and go with it. They take the time as an
  argument and name their next deadline, so they have no timers of their own.
  `Sidebar::deadline(now)`, `Activity::deadline(now)` and `GroupClipboard::deadline(now)`
  return a moment after `now` or nothing: once the moment has come the state has changed
  (`occupied(now)`, `visible(now)` and `confirmed(now)` read the same clock) and no deadline
  is left until a call starts a new one, so a view that draws, asks with the time of that
  frame and arms one timer for the earliest answer cannot spin. The panel follows the
  767 px breakpoint until an explicit choice (150 ms enter / 110 ms exit slide at full
  opacity over a fixed 328 px inner width when docked, and slide + opacity as a narrow
  drawer; 0 with reduced motion); the controls hide 3 s after the last pointer movement,
  press, wheel, scroll or
  key (120 ms ease-out reveal / 180 ms ease-in fade-out, paused while hovering the Action
  Rail or while the Delete Popover is open, and staying on a touch device); copies of the
  group name or file path are confirmed for 1600 ms. `DeleteConfirm` compares the typed text with
  `lightbox.deleteConfirm.confirmWord` trimmed and without regard to case; a running deletion
  locks its exits, a refusal keeps it open with
  `lightbox.deleteConfirm.failedMetadataPreserved` and the translated backend text, and
  another selected asset starts it over. Its composition before the comparison covers vowels
  with a grave or acute accent and Hangul syllables, which is what the confirmation words of
  the eleven languages need, not all of NFC.

### Persistent edits and refresh rules

Every lightbox write goes through the library's per-asset write queue to the `Backend` port and is published only from the backend's canonical answer. What follows an accepted write is decided by the library model (`library/library_model.rs`, `library/query_impact.rs`):

| Operation | Backend method | Follow-up after success |
| --- | --- | --- |
| Add/remove tags | `set_asset_tags` | Canonical tags are published to the shared tag state and the details cache; the query is refreshed when the returned query impact touches the applied filters (`tag_mutation_requires_refresh`); the known tags are refreshed as the write asks |
| Toggle favorite | `set_asset_favorite` | The query is refreshed only when a favorite is removed under the applied favorites-only filter |
| Apply media group | `set_asset_media_group` | The query is refreshed, because grouping changes order and adjacency |
| Delete | `delete_asset` | The ID is removed from the cached pages, its tags and details are dropped, `MetadataCommit::Deleted` closes the selection, and the query is refreshed |

The media-group key is trimmed and an empty key becomes null; an empty order becomes null, and a non-empty order must be a positive integer of at most `9007199254740991` (`parse_media_group_order`). The UUID button fills the key draft with a random version-4 UUID.

Delete runs in the core under the scan and thumbnail locks but never waits for a scan: when a scan or another combined workflow holds the scan lock, `delete_asset_service` rejects at once with `i18n:common.libraryBusy`, nothing is staged or written, and the confirmation shows the translated message with its exits usable ([ADR 0022](../adr/0022-lightbox-delete-fails-fast-during-a-scan.md)). An existing source is journaled and staged before one database and revision transaction; a missing source removes the stale metadata. `DeleteAssetSummary` keeps a missing source and pending cleanup distinct from a plain deletion, and a pre-commit filesystem rejection leaves the metadata in place ([data safety](data-safety-and-portability.md)).

## The lightbox view

Epic E16 draws the lightbox in the GPUI adapter
([ADR 0046](../adr/0046-gpui-lightbox-reads-and-decodes-the-original-itself-within-a-budget.md);
a picture over the decode budget is shown reduced since
[ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md)).
GIFs, animated WebPs and APNGs play since epic E20 ([ADR 0058](../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md)),
videos since epic E21 ([the video](#the-video)).

| Module | Owns |
| --- | --- |
| client `lightbox/session.rs` | `Session`, `Shown`, `Dismissal`, `KeyOutcome`, `AddTag`, `FocusTarget` |
| client `lightbox/pan_zoom.rs` | fit, zoom and pan arithmetic |
| client `lightbox/image_controls.rs` | `ImageControls`, `Fullscreen` |
| client `lightbox/media.rs`, `lightbox/reduce.rs`, `animation.rs` | what the stage shows (`StageContent`, `MediaSource`), the decode budget, the border of a small picture; a picture over the budget (`DecodeBudget`, `decode_plan`, `file_plan`, `AreaReducer`); the timing, loop counts, clock and frame budget of an animated picture |
| client `lightbox/info.rs` | byte and duration formatting, the rail summary and the Information rows |
| client `lightbox/layout.rs` | the measures and colours of the dialog (design v3.1 Precision Studio, [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md): `RADII.lg` 12 px shell over `stage_bg`, `328 px` inspector sidebar, `38 px` bottom action rail, `280 px` anchored delete popover, compact layout below `640 px`) |
| adapter `views/lightbox.rs`, `views/lightbox/stage.rs` | the dialog, the darkroom media stage, the consolidated action rail, and the anchored delete confirmation popover |
| adapter `views/lightbox/sidebar.rs` | the `328 px` inspector sidebar: `46 px` header, Media Group `Disclosure`, Tagging with bucket filter/collapse, and pinned Information `Disclosure` |
| adapter `media.rs` (`Originals`), `media/reduce.rs` | reading and decoding the original off the UI thread |
| client `lightbox/video/`, adapter `video/` and `views/lightbox/video.rs` | the video ([the video](#the-video)) |

- **Ownership.** `LightboxView` lives as long as the shell, which draws it over whatever view
  is shown and sends `LightboxCommand::Select` for the gallery's `GalleryEvent::OpenAsset`
  (the row at the tile's global index, when it still holds that asset). The view draws
  nothing while nothing is selected. A selected asset makes a `Session` and opens the
  dialog's layer (`ModalState` with the lightbox's motion, 90 ms ease-out in and 70 ms ease-in out, 0 ms prev/next switches); a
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
  the collapse arrow when the panel opens, to the reopen button
  (keyboard collapse) or the dialog when it closes, to the confirmation input once per opening
  of the Delete Popover and again after a refusal, and back to `dialog_focus` (`FocusTarget::Shell`)
  when the Delete Popover closes ([ADR 0069](../adr/0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md),
  [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md)); the view applies it one frame later.
  A panel that slides out takes no focus: its
  controls are drawn until the slide has ended, and a focus that Tab brings into it goes
  on to the reopen button. A lightbox that fades out takes none either: a focus that Tab
  brings into the closing dialog goes back to the window's root. A focused control of the
  dialog that is disabled or removed (the heart while its write runs, Apply, the
  confirmation's field during a deletion) leaves GPUI's frame; the dialog takes the focus
  then, not the window's root, which is outside the dialog's key context.
  Tab goes through the floating reopen and close
  buttons, the action rail, then the side panel. The floating buttons are drawn above the
  stage and so after the rail; the stage, the rail and the panel are GPUI tab groups, whose
  stops come after the stops beside them, and the dialog is a group of its own.
- **Look (design v3.1 Precision Studio, [ADR 0085](../adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md), [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md)).**
  The dialog has `RADII.lg` (`12 px`) and is filled with `stage_bg` (high-contrast darkroom in
  both Light and Dark modes); floating reopen/close buttons use `stage_control_*` tokens, and
  the `328 px` inspector sidebar (`bg_surface`, with the pinned Information footer on
  `bg_sidebar`) rounds the corners it lies against, so no square
  corner covers the round ones (ADR 0070). A picture zoomed into a corner is still clipped to a
  rectangle. The backdrop and the drawer's scrim are `ThemeTokens::scrim`. The sidebar header is
  `46 px` high (truncated filename with Tier 3 mono tooltip + `[→]` collapse + `[×]` close).
  Media Group sits on the shared `ui::disclosure::Disclosure` (`@control:lightbox-media-group-toggle`),
  collapsed by default (`Media group · Unassigned`) when unassigned and expanded automatically
  for grouped assets; inside are `30 px` key/order fields, `Copy` (`✓` `1600 ms`), `Generate UUID`
  (`IconName::Sparkles`), and Primary `Apply`. Tagging renders a header with pluralized `N tags`
  count and `Collapse all`/`Expand all` toggle (`>= 1` category), a `28 px` quick category filter
  (`>= 2` categories), and collapsible buckets using `TagChipSize::Editor` (`24 px`). Information
  is pinned at the sidebar foot (outside the scrollable workspace) on `DisclosureStyle::Flush`
  (collapsed by default), opening into a 2-column mono table (`82 px` label column, Tier 3 mono
  path tooltip) plus a `Copy full path` button (`1600 ms` confirmation). The consolidated bottom
  Action Rail (`38 px`, `RADII.md: 8 px`, `bg_elevated`, `border_default`, `shadows.lg` via
  `shadows_beneath`) holds `[Favorite, Reset zoom (disabled at 100% or on video), transient zoom badge]`
  | `[‹, 3 / 30 (Tier 3 metadata tooltip), ›]` (pointer clicks preserve `dialog_focus`, ADR 0069)
  | `[Fullscreen (hidden in video mode), Delete (DangerSubtle)]`, wrapping to a 2-row `RADII.lg`
  card below `640 px`. Delete confirmation renders as an anchored `280 px` popover `8 px` above
  `🗑` on `layers::priority::LIGHTBOX_POPOVER` (`130 ms`/`90 ms` + `Busy::UiTransition`), never
  inside or forcing open the sidebar. The integrated `88 px` video bar sits at the bottom of the
  video frame over `stage_video_scrim` + `stage_video_text` strictly above the `72 px` bottom
  stage clearance reserved for the Action Rail, with an upward `130 ms`/`90 ms` Speed menu on
  `layers::priority::LIGHTBOX_POPOVER` and the single `Video Fullscreen` button.
- **Tag fields by category** (plan "tags v2", decisions 1 to 3). The general "Tags" field
  comes first and shows the chips of the tags without a category (and of a tag the
  vocabulary does not know yet); under it each category has a field in `position` order, with
  the category's name over it (`lightbox-tag-field:<id>`, `lightbox-tag-field-heading:<id>`),
  the chips of its tags and suggestions from its tags only. The general field suggests the
  tags without a category only, but the exact name of a categorized tag typed into it is
  assigned, and its chip shows in its category's field. A new name typed into a category's
  field is created in that category with the write (`LightboxCommand::SaveTagsIn`,
  `set_asset_tags` with `new_tags_category`); the name of a tag of another category, or of
  one without a category, is refused there with a notice under the field
  (`lightbox-tag-elsewhere:<id>`, `lightbox.tagInOtherCategory` or
  `lightbox.tagWithoutCategory`) and the draft stays. The fields are views of one list:
  `lightbox::tag_buckets_of` sorts the medium's tags into them (`Shown::buckets`), and every
  save still sends the medium's complete list through the model's write queue, which
  publishes the canonical result as before. The tags added in fields of different categories
  before a save answered go in one write per category, each creating its new names in its
  own category (`TagIntent::start`, `TagWrite`); the removals go with the first. Each field
  keeps its own draft and notice in the session (`Session::draft_in`, `tag_notice_in`), which
  another asset clears. Meta-tags are never shown. The view keeps one `TagEditor` per
  category and makes or drops them as the categories change; a field that stays keeps its
  editor, its focus and its draft. Tab goes through the fields in their order (each field's
  chip buttons, then its input), and after Enter the field that took the tag keeps the focus.
- **Layout.** The dialog keeps 20 px to the window's edges up to 1920 x 1280 (`shell::size`),
  with `20 px` (`16 px` compact) horizontal stage margins, `18 px` top margin, and `72 px`
  bottom clearance above the Action Rail. At 768 px and wider the inspector sidebar is a fixed
  `328 px` column whose outer slot slides `328 px ↔ 0 px` (`150 ms` enter / `110 ms` exit,
  `Busy::UiTransition`, full opacity, fixed `328 px` inner width so text never reflows); below,
  it is an overlay drawer over
  the media with a scrim (`150 ms` enter / `110 ms` exit slide + opacity, `Busy::UiTransition`),
  closed until asked for. The action rail and the floating reopen and close buttons fade
  (`120 ms` reveal / `180 ms` fade-out, without `busy_for`) three seconds after the last pointer
  movement, press, wheel turn or key; auto-fade pauses while hovering the Action Rail or while
  the Delete Popover is open. A key counts whether or not a binding takes it: the view
  sees every keystroke of its window before it is dispatched (`intercept_keystrokes`).
  Reduced motion makes all of it immediate. A press that GPUI made of a touch keeps the
  controls shown until the lightbox closes, and a touch does not hold the rail as a hover
  does (`Window::last_input_was_touch`). The pinned GPUI reports a touch on
  no Linux platform, and it cannot tell whether a seat is touch-only; both are in
  [Known limitations](#known-limitations-and-maintenance-hazards). The faded floating buttons are out of the
  pointer's reach: a press that finds
  them faded shows them and its click is not theirs (what lies under them still gets it),
  while Enter and Space activate a focused one whether or not it is shown. The shown
  buttons, the save-failure alerts, the navigation notice and the details notice keep a
  press and a click to themselves (`block_mouse_except_scroll`): GPUI would otherwise give
  them to the zoomed picture under them as well.
  A wheel turn over the shown buttons, the alerts or the navigation notice counts as
  activity and goes no further; over the details notice, which lies inside the stage, it
  zooms the picture.
- **Viewer.** The picture is fitted into the stage (also enlarged) and drawn at
  `ImageControls::image_rect`: zoom 1 to 12, the wheel anchored at the pointer
  (`exp(-delta * 0.002)`, a delta of at most 100, a line counting 16), a click one step of
  1.25 in at the pointer, a drag of a zoomed picture within its bounds, a re-clamped pan when
  the stage is resized. A click right after a drag that moved does not zoom. Zoom and pan
  reset for another asset or other stored dimensions; the decoded picture's own size replaces
  the stored one. No double-click binding exists. The pointer
  (`ImageControls::picture_cursor`, `stage_cursor`) is the open hand over a zoomed picture and the stage around it, the closed
  hand while it is dragged, and over the fitted picture the pointing hand (the pinned GPUI has no zoom cursor). A drag holds the pointer of the
  whole window (`ImageControls::window_cursor`): the closed hand stays wherever the drag
  goes, over the action rail, the floating buttons and the side panel too, and is the
  window's arrow if `0` resets the zoom under the drag (the stage then asks for no cursor
  of its own). The view asks the window for it in every frame of the drag
  (`Window::set_window_cursor_style` in `pointer_listeners`); GPUI prefers such a request
  to the cursor of what lies under the pointer and forgets it with the frame, so the frame
  after the release, and a lightbox that closed under the drag, leave nothing behind.
- **Keys.** `KeyContext::Lightbox` (inside the shell's, not the gallery's) binds Arrow left
  and right, `f` and `F`, `0`, `+`, `=` and `-`. All but the arrows are bound outside a text
  field only; a focused field binds the arrows itself. Escape in a field of the side panel
  (any tag field's, the media group's) takes the focus out of it to the dialog first, unless
  a confirmation is open or the lightbox is fullscreen; a press on a part of the dialog that
  no control takes (the stage, the picture, a text, a blank part of the panel, a disabled
  button) does the same, so the arrows go to the previous and next result again
  (`LightboxView::dialog_pressed`, [ADR 0069](../adr/0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md)).
  Escape on the video's player or a control of its bar, and a press beside the video, do the
  same; a press on the video gives the arrows to the video
  ([the video](#the-video), [ADR 0088](../adr/0088-gpui-lightbox-pointer-on-the-video-gives-the-arrows-to-the-video.md)).
  After Enter adds a tag the field keeps the focus for the next one. The keys are off while the
  confirmation is open, a deletion runs, the drawer of a narrow window is open or another
  layer lies above. `0`, `+`, `=` and `-` are an image's and a GIF's.
- **Fullscreen.** `f` and the rail's button make the window fullscreen and lay the dialog out
  over all of it; the Information panel closes on the way in. Leaving takes the window out
  of fullscreen only when the lightbox put it there. A closed lightbox and Escape leave it;
  an image's fullscreen follows the selection to another image and ends when a video is
  selected. A video's fullscreen is described under [the video](#the-video). A window can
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
  and the bounds observer belongs to another event that can come first or not at all. GPUI offers only the
  toggle, not a request that names the state wanted (`_NET_WM_STATE_ADD` and `_REMOVE`).
- **Picture.** `Originals` reads the file of `SelectedAsset::path` and decodes it on GPUI's
  background executor, and drops a late answer by its generation. One load runs at a time: a
  decode that has begun cannot be stopped, so a source shown meanwhile waits for it, the
  running load gives up before its next step (reading, decoding) once its source is no longer
  shown, and the sources passed in between (a held arrow key) are never read. A read
  cannot be stopped and may never return (a mount that stopped answering): the read of the
  shown source is waited for—during `StageContent::Pending`, non-video assets immediately
  render the already-cached gallery thumbnail (when present in `Thumbnails`, without
  `lightbox-image`, using `lightbox-pending-preview`) underneath the delayed spinner
  (`lightbox-media-loading`) until the decoded original is ready, except that cropped tall
  images (`height / width >= 1.6`, or EXIF 90°/270°-rotated tall images whose tile
  thumbnail is a `390 × 390` square crop) skip the preview to avoid a framing jump when the
  full original arrives, and eligible previews are capped to `floor(thumb_pixels / scale_factor)`
  logical pixels (`pending_preview_size`) so the borderless shared-atlas thumbnail texture
  is never upscaled past its own device pixels ([ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md))—while the read of a source that is no longer shown is given up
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
  | GIF | The first frame row by row on its logical screen; a frame that reaches past the screen is cut to it, as GPUI's decoder cuts it, and one that lies beside or below it leaves an empty picture | An interlaced first frame; a first frame of no width or height, or one whose data end before its last row (also a row outside the screen) |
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
- **The sizes a decode is planned by and direct JPEG decoding**
  ([ADR 0051](../adr/0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md),
  [ADR 0093](../adr/0093-direct-zune-jpeg-decoding-in-gpui-lightbox.md)).
  Decoders allocate by their own reading of a file before they read a pixel. Bytes
  that are about to be decoded are therefore planned by what that decoder declares
  (`media::reduce::declared`), not by a second reading:
  a header reader of our own and a decoder can find two sizes in one file (the JPEG
  decoder gives a restart marker a length and skips what follows; a frame header put there
  is read by the one and not by the other). For PNG, BMP, WebP, and GIF, `declared` builds
  the decoder as GPUI does and asks it; for JPEG, `declared` asks `zune-jpeg` directly
  without copying the compressed buffer, with lenient parsing (`set_strict_mode(false)`) and
  raised dimension limits (`usize::MAX`) so sequential JPEGs larger than 16,384 px (up to
  `MAX_STREAMED_SIDE = 65,535`) whose SOF marker lies past `HEAD_BYTES` still reach
  `DecodePlan::Reduce(Reduction::Scaled)`. On `DecodePlan::Whole`, common JPEGs (`YCbCr`,
  `RGB`, `Luma`) also decode directly via `reduce::decode_whole_jpeg` (`zune-jpeg` SIMD
  with in-place RGBA R↔B swap or 32×32 cache-blocked RGB→BGRA EXIF quarter-turns, avoiding
  `image`'s buffer copy and GPUI's `SmallVec` frame clone), falling back to GPUI's decoder
  only for uncommon color spaces such as CMYK/YCCK. The first frame of a GIF counts with the size
  its own descriptor declares (`gif_plan`): GPUI's decoder would allocate the frame at that
  size, up to 65,535 a side, whatever the screen, so a frame the budget does not hold is
  decoded row by row, cut to the screen, and a file that does not hold the rows it declares
  is the media error. `probe_dimensions` only decides, from the first 64 KiB, whether a
  file is read whole or decoded as it is read. The library's stored dimensions are not
  consulted. The budget counts the pixels that are kept (768 MiB at most), not the bytes a
  whole decode takes for a moment: beside the file's bytes GPUI's decoders take at most
  3.0 GiB for a PNG (16 bits a channel with an EXIF quarter turn; 2.25 GiB without the turn),
  2.44 GiB for a GIF (a first frame that is not exactly its screen), 2.25 GiB for a WebP (an
  animation of one frame), 2.06 GiB for a JPEG on GPUI's fallback path (progressive, four
  components) and 1.5 GiB for a BMP and at the end of every GPUI-decoded still, which GPUI
  copies once; a crafted WebP takes about 0.4 GiB whatever its size. The sources and the
  measurement are in ADR 0051 and ADR 0093.
- **The size the viewer uses** is the size of the picture in its file (`Originals::size`),
  not the number of pixels decoded (`Originals::pixel_size`): the fit, the zoom factor (1 to
  12 times the fitted size; a transient `mono_sm` percentage badge appears in the Action Rail
  only while `zoom > 100%`) and the pan are those of the real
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
  round instead of an edge mixed with its neighbour on the page.
- **Animated pictures** (epic E20,
  [ADR 0058](../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md)).
  `Originals` decodes the first frame of a GIF (through the animation decoder, composed on
  its canvas), of an animated WebP (alone) and of an APNG (its default picture) and marks the
  picture animated. While the lightbox is active the stage asks `crate::animations` to play
  the file (`Owner::Lightbox`, frames reduced to the window's size in device pixels, never
  enlarged) and draws the animation's frame once it has one, with zoom and pan as a picture;
  until then, and when the animation cannot be decoded, it draws the first frame; with no
  first frame the media error shows. The animation holds while the lightbox fades out and is
  dropped with its source, so a new opening and A→B→A start at frame 0. The timing follows
  the browsers' convention: a delay below 11 ms is 100 ms, the loop count of the file is played and the last
  frame stays. `reduce_motion` does not stop it. While a lightbox is there the gallery's
  tiles pause theirs. The stage has no GIF chip. A video is never decoded here; it plays
  ([the video](#the-video)).
- **Deletion notice.** An accepted deletion whose source was missing already
  (`lightbox.deleteConfirm.sourceMissing`) or whose cleanup is pending
  (`lightbox.deleteConfirm.cleanupPending` with the recovery path) shows a notice; a refused
  deletion shows no notice but the error inside the confirmation. The notice is a dialog of
  the layer stack (`ui::modal::Modal`, small) with the product's name as its heading, that
  text and one OK button (`common.ok`), owned by `LightboxView` and not by the session,
  because the lightbox closes with the deletion the notice is about. It lies above the
  closing lightbox as the top layer, OK has the focus, Enter, Space and Escape close it, a
  press beside it does not, and Tab stays on the button. When it closes, the focus goes to
  what had it when the lightbox opened (the tile), which is where the closing lightbox would
  have put it. A second notice that arrives while one is shown is shown after it. The
  heading is the product's name, not the window's title (which carries the profile's suffix
  in a development or E2E build): GPUI tells a window's title on macOS only
  (`crates/gpui/src/platform.rs` of the pinned commit, line 1363).
- **Scrollbars.** The inspector sidebar's scrollable workspace (`SIDEBAR_UPPER_SELECTOR`: Media
  Group and Tagging) scrolls when the window is too low and then shows the
  [overlay scrollbar](../frontend/gpui-architecture.md); a press on the bar leaves the focus in
  the field that has it, and reopening the panel starts at the top. Information stays pinned at
  the sidebar foot outside the scroll area, and Delete Confirmation lives in a compact
  non-scrolling anchored popover over the Action Rail's `🗑` button (`stage.rs`,
  [ADR 0086](../adr/0086-docked-header-split-settings-and-lightbox-popover.md)).
- **Tooltips.** The controls show Precision Studio tooltips (`docs/design/tooltips.md` §6.4;
  inventory in `controls::TOOLTIP_SITES`): the heart `lightbox.favorite.add`/`remove`, reset
  zoom `lightbox.resetZoom` + `tooltips.resetZoomHint` (`0`), prev/next `tooltips.previousItem`/
  `nextItem` (`←`/`→`), position counter Tier 3 metadata (`W×H · size · KIND`) +
  `tooltips.positionHint`, fullscreen `tooltips.fullscreen`/`exitFullscreen` (`F`), delete
  `tooltips.deleteFromDisk` + `tooltips.deleteFromDiskHint`, sidebar collapse/close
  `tooltips.hideInspector` and `tooltips.closePreview` (`Esc`), floating reopen/close
  `tooltips.showInspector` and `tooltips.closePreview` (`Esc`), group copy/generate/order
  `tooltips.copyGroupKey`/`copied`/`lightbox.copyMediaGroup.unavailable`,
  `tooltips.generateGroupKey`, `tooltips.groupPosition`, category toggle
  `tooltips.collapseAllCategories`/`expandAllCategories`, tag remove `tooltips.removeTag`,
  filename and Information path Tier 3 mono overflow tooltips, and `Copy full path`
  `tooltips.copyFilePath`/`copied`. Faded floating buttons, faded Action Rail controls, and
  controls under a drawer omit tooltips and take no pointer
  ([tooltips](../frontend/gpui-architecture.md)).
- **Scenarios.** `lightbox-image`, `lightbox-image-zoomed`, `lightbox-gif`, `lightbox-video`
  and `lightbox-delete-confirm` (`ScenarioLightbox`): the click on the tile is made once its
  row is loaded, the zoom steps and the drag once the picture is on the stage, the
  confirmation with its word after that. A scenario's controls never fade and the session
  moves the focus nowhere (no field shows a caret; the dialog's first tab stop keeps the
  focus the layer gave it, without a ring), so a capture is stable.

## The video

Epic E21 plays a video in the lightbox with libmpv and draws its frames as pictures of the window
([ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)).

| Module | Owns |
| --- | --- |
| client `lightbox/video/model.rs` | `VideoModel`, `VideoInput`, `VideoEffect`, `VideoRunner`: the session of one activation |
| `Backend::resolve_video_source` | the authorized path (core `usecases::video::open_video_service` over `services::video_source_service`) |
| client `lightbox/video/port.rs` | the port `VideoPlayer`, `PlayerCommand`, `PlaybackSnapshot`, `PlayerEvent` |
| adapter `video/player.rs` | `MpvPlayer`, the one libmpv player of the process, and its playback worker |
| adapter `video/events.rs` | libmpv events and observed properties |
| adapter `video/render.rs`, `video/playback.rs` | the software render thread; `VideoPlayback` on the UI thread |
| adapter `views/lightbox/video.rs`, client `lightbox/video/controls.rs` | the stage of a video and its control bar |

- **Threads.** The UI thread calls no libmpv function: the port's methods only queue. The
  playback worker runs commands and reads properties; the render thread renders with
  `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 0` and calls nothing else of the core. Frames go
  to the UI thread through `FrameSlot` (at most one waits, a newer one replaces it, one
  wake until it is taken), and the video's inbox and the slot share one coalesced wake.
- **Session.** Showing a video is an activation; the player
  reserves a request, the backend resolves the authorized path, the player opens it and
  answers with its session. Late replies and events of an ended activation are dropped (a
  late committed session is closed); events that come before the session is known are
  applied once it is. A→B→A opens A again; navigation, another kind and closing cancel the
  open and close the session. Controls go in input order to the current session only.
- **Stage.** The video's rectangle is fitted into the stage from the player's metadata, else
  the stored dimensions, else 16:9. The thumbnail is its poster until the first frame is
  drawn. Frames are rendered at the rectangle's size in device pixels, never above the
  video's own; a resize renders the current frame again, also when paused.
- **Controls** (`lightbox/video/controls.rs`, design v3.1 Precision Studio D12): the bar is
  88 px over the bottom of the video rectangle (cut to its height), positioned strictly above
  the 72 px bottom stage clearance reserved for the Action Rail, with a gradient over
  `stage_video_scrim`; Row 1 holds the full-width seek slider (`24 px` high, `accent` fill) and
  Row 2 holds play/pause, mute, the inline `64 px` volume slider (0–100 %), `current / duration`
  (`mono-sm`, 11 px), the `26 px` mono speed pill (`1×`), and the single video fullscreen
  button. A bar button is a `30 × 30 px` circle (`RADII.full`), sliders inset their tracks by `6 px`
  (`SLIDER_PADDING`), and foreground/scrim tokens (`stage_video_text`, `stage_video_scrim`,
  `accent` fill and focus ring) keep high contrast over the dark gradient in both Light and
  Dark modes. Raising the volume unmutes, mute keeps the level, unmuting at zero restores
  100 %; seeking waits for a known duration; a snapshot does not move a slider being dragged.
  The sliders keep their own keys (volume ±1 and ±10; the seek bar's arrows five seconds
  back and on, Page Up and Page Down a hundredth of the video; Home and End). Tooltips (`lightbox.videoControls.*`,
  `tooltips.volumeValue`, `tooltips.seekValue` + `seekHint`, `tooltips.playbackSpeed` +
  `playbackSpeedHint`, `tooltips.videoFullscreen` / `exitFullscreen`, with Tier 3 `live_drag`
  during active seek/volume drags) follow the language without restarting playback. The glyphs
  are in `assets/video/`. The bar does not fade.
- **Speed menu.** 0.5, 0.75, 1, 1.25, 1.5 and 2× above the speed button, a modal popover layer
  of the layer stack (`layers::priority::LIGHTBOX_POPOVER`): Arrow Up/Down (wrapping), Home/End,
  and Tab/Shift+Tab (contained inside the menu) move across speed options, Enter/Space or a
  click picks the speed and closes it, Escape closes it first, and a press beside it only closes
  it (the press and its release are eaten). A focus that was in the menu goes back to the button
  when the menu was opened and closed by keys, and to the player when a pointer press opened or
  closed it.
- **Keys and focus.** A pointer press on the video gives the focus to the player
  ([ADR 0088](../adr/0088-gpui-lightbox-pointer-on-the-video-gives-the-arrows-to-the-video.md)):
  a left click on the picture toggles the pause, and it, a press on a button of the bar and a
  press or drag on a slider leave the focus on the player (`player_pressed`,
  `focus_video_player`), not on the pressed control. On the focused player
  (`KeyContext::VideoPlayer`) Arrow left and right seek by five seconds and Space and Enter
  toggle the pause (a held key repeats nothing). Tab reaches the player and each control: the
  play, mute and fullscreen buttons (`KeyContext::VideoControl`) take the arrows too, on the
  speed button the arrows do nothing (they never reach the lightbox), and the sliders keep
  their own keys. A press beside the video (the stage around the picture, a text, a blank part
  of the panel) or Escape gives the focus to the dialog, where the arrows go to the previous
  or next result and Space toggles the pause (`dialog_pressed`, `dialog_key`; ADR 0069). The
  zoom keys do nothing for a video; `f` and the video bar's single fullscreen button toggle
  video fullscreen anywhere in the lightbox except a text field (the Action Rail hides its
  fullscreen button in video mode). Escape: the speed menu, then the video's fullscreen, then
  the delete confirmation, then the focus out of a focused video control, then the drawer of
  a narrow window, then the lightbox.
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
- **Nothing native over the interface.** The player draws pictures of the window, so the
  side panel opens at once and the drawer of a narrow window is drawn over the stage while
  playback goes on.
- **Scenario.** `lightbox-video` pauses a scripted video on its first frame drawn so the
  window's pixels settle for the capture; its GPUI steps wait for `lightbox.video.firstFrame`.

### Source authorization and player options

The core resolves the path from the asset ID: it validates the SQLite row and the video kind, canonicalizes the file, requires a regular file, and requires it to lie under one of the asset's assigned scan roots after symlinks are resolved. Only that canonical path reaches libmpv.

The player's startup options are `PLAYER_OPTIONS` and `SCRIPT_OPTIONS` in `video/player.rs`: `vo=libmpv`, `hwdec=auto-copy-safe` (the software render API takes frames in memory, so decoder frames are copied back), `loop-file=inf`, volume 100, unmuted, `video-timing-offset=0` and `audio-fallback-to-null=yes`. Each video plays from its start; volume, mute and speed carry over to the next file until the application exits.

Reference blocking: the media kind comes from the file extension, so a file named `*.mp4` can contain a playlist, a manifest or a script. The player opens the authorized file and nothing that its content names ([ADR 0028](../adr/0028-media-tools-open-only-the-file-they-are-given.md)):

- `access-references=no` refuses playlist (m3u, pls, HLS), EDL, CUE and archive content, and every file or URL that a libavformat demuxer asks libmpv to open, such as the representations of a DASH manifest.
- `demuxer-lavf-o=protocol_whitelist=data` leaves no usable protocol to the demuxers that open their references themselves (`concat` scripts, SDP descriptions). libmpv reads the opened file through its own stream layer, so playback of that file needs no libavformat protocol.
- `ordered-chapters=no` turns off Matroska segment linking, which scans the folder for sibling files.
- `ytdl=no` and `load-scripts=no` load neither the hook that starts `yt-dlp`/`youtube-dl` from `PATH` nor any script from a configuration folder. A libmpv built without script support, as in the Flatpak, does not have these options; the player skips an option that libmpv reports as unknown.
- `config=no` and `load-unsafe-playlists=no` state libmpv's embedding defaults: no user mpv configuration is read.

A file with such content ends in the video error state with Retry, like a corrupt file, and the player stays usable. libmpv still loads sidecar subtitles and cover art from the video's own folder. Ordered-chapter Matroska sets, CUE and EDL files and archives named as videos do not play.

Render rules ([ADR 0012](../adr/0012-non-blocking-native-video-render.md), carried over by ADR 0057): every `mpv_render_context_render` call passes `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 0`, so the render thread never waits for a frame's display time, and `video-timing-offset=0` makes libmpv announce a frame at its display time. The render thread calls no synchronous function of libmpv's core, and libmpv's update callback only raises a flag and wakes it.

Audio output: if no audio output can be opened (no PipeWire or PulseAudio server reachable), `audio-fallback-to-null=yes` selects libmpv's null output. The video plays without sound, the audio track stays selected, volume and mute keep their values, and no error event is sent. The player goes idle between files, so the next opened video probes again.

Snapshots read libmpv flags through a private `c_int` adapter (`boolean_property`): `MPV_FORMAT_FLAG` writes a C integer, while libmpv2's generic `bool` getter supplies only one byte.

## Known limitations and maintenance hazards

- The shared details cache (256 entries, identity- and query-guarded) also checks metadata-generation stamps, rejecting snapshots made obsolete by writes. Full restore and library clear advance the identity epoch and clear the cache, requests and pending tag state. A successful deletion drops the asset's tags and details before the next queued write starts, so an older detail answer cannot repopulate a deleted or reused ID.
- Final staged-delete cleanup can fail after the database commit; the notice gives the recovery path and the durable journal retries cleanup at startup.
- `pan_zoom::double_click_zoom_factor` is kept and tested, but no double click is bound: a click zooms in 1.25 steps and the pixel-perfect toggle is not reachable.
- A video whose audio track cannot be played because no audio device opens plays silently, with no indication in the UI.
- A video smaller than its rectangle is rendered at its own size and drawn enlarged. A frame that shares a texture page carries a border of its own edge pixels ([ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md), [ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)); only a frame with a side over the texture limit less two pixels gets none, and its outer edge may be mixed with a neighbour on the page.
- A picture over the decode budget is shown reduced only where a decoder gives its rows or a scale ([ADR 0050](../adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md)): an interlaced PNG or GIF, a progressive, lossless, CMYK or 16-bit JPEG, a BMP that is not plain 24 or 32 bits and a WebP whose canvas is over the budget show the media error. A reduced JPEG has up to half the side the budget would hold, because its decoder scales by powers of two. A GIF whose first frame is wider or taller than its logical screen is cut to the screen, and one whose first frame has no width or height, or whose data end early, shows the media error. Nothing says that a picture is reduced. A strongly reduced picture is drawn without mipmaps. A GIF whose first frame declares more than the budget and is interlaced shows the media error ([ADR 0051](../adr/0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md)).
- The pointer: the fitted picture shows the pointing hand, not a zoom cursor. `CursorStyle` of the pinned GPUI has no zoom cursor (`crates/gpui/src/platform.rs`, lines 3041 to 3126) and neither Linux platform is given a name for one (`crates/gpui_linux/src/linux/platform.rs`, line 1364; `wayland.rs`, lines 18 to 41), although cursor themes and `wp_cursor_shape` have `zoom-in`. The closed hand of a drag is asked of the whole window for as long as the drag lasts; this was not looked at on a real display (GPUI's test platform lets no test outside its crate read the cursor a window ends up with, so the window tests read the view's request).
- Touch: the rule is wired (a press made of a touch keeps the controls shown), and the pinned GPUI never reports a touch on Linux. Its X11 window asks for motion, button, enter and leave events only (`crates/gpui_linux/src/linux/x11/window.rs`, lines 719 to 723), so a touch arrives as the pointer events the X server makes of it and the controls fade as for a mouse; its Wayland client binds the keyboard and the pointer of a seat and not its touch (`wayland/client.rs`, lines 1963 to 1995), so a touch does not reach the window at all. `PlatformInput::Touch` is produced by GPUI's web and iOS platforms only. Keeping the controls shown on a touch-only device before anything is pressed has no counterpart: GPUI does not tell which pointing devices a seat has.
- Fullscreen: a window manager that grants a fullscreen request more than three seconds late, after the lightbox has left fullscreen, keeps the window fullscreen until the user takes it out; a window the user makes fullscreen within three seconds of a refused request that the lightbox has left behind is taken out once. On X11, a user's own key that reaches the window manager just before the lightbox's toggle is undone by that toggle, because the message can only say "toggle". A fullscreen change the window manager makes on its own with no resize or move of the window (X11) is seen at the lightbox's next event, not at once. Not looked at on a real window manager or compositor.

## Change checklist

When changing lightbox behavior:

1. Keep `AssetSummary` usable for immediate display and preserve the request check around replacing the selection with details.
2. Decide explicitly whether a change must update the query page cache, the selection, editor state, the details cache, known tags, result count/order, or the query session.
3. Keep writes backend-first through the library's write queue, and add a pending/error policy when introducing a control that can race.
4. Use global indices and the query model's position reads for navigation; cover first/last wrap and unloaded page boundaries.
5. Reset selection-scoped state in `Session` when the selected ID changes, and give view timers a deadline from the client machines rather than a timer of their own.
6. Keep text fields and the video player's keys isolated from the lightbox's shortcuts, and define how nested layers consume backdrop presses and Escape.
7. For transform changes, test fit scale, min/max clamp, anchor preservation, pan bounds, resize re-clamping and the drag.
8. Verify image, animated picture and video separately, including dimension fallback and fullscreen of each.
9. If details-cache behavior changes, add an invalidation contract for mutations, refresh/import/clear, deletion, query generation, and ID reuse.
10. Keep the UI thread free of libmpv: the video port's methods only queue, the playback worker runs commands, and the render thread renders without waiting for a target time ([the video](#the-video), [ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)).
11. Do not loosen `PLAYER_OPTIONS` or `SCRIPT_OPTIONS` without a new ADR ([ADR 0028](../adr/0028-media-tools-open-only-the-file-they-are-given.md)).

## Tests

- `src-gpui/crates/media_tagger_client/src/lightbox/` covers the model through
  `AppRuntime` with the scripted backend on the deterministic executor
  (`model/tests.rs`: late details after another selection and after close, prefetch and
  cached reselection, coalesced saves, a save behind another writer, a save that does not
  follow navigation, favorite queueing, wrap and rapid navigation, a failed page with Retry,
  position recovery, missing and failed lookups, deletion and its refusal, the deletions a
  disposed model answers, identity reset, a save from a category's field and tags of two
  fields in one write per category,
  selection-wide writes, group drafts, the cached row), the intents and pending writes
  (`intents.rs`), the presentation machines (`presentation.rs`) and the delete confirmation
  with the confirmation word of every language (`delete_confirm.rs`).
  `src-gpui/crates/media_tagger_client/tests/client/lightbox_ported.rs` ports the cases of the
  former TypeScript suites of the lightbox model on the same fakes (each test names its
  original case); the list is in
  [testing.md](../development/testing.md#gpui-workspace).
  `src-gpui/crates/media_tagger_client/tests/client/lightbox_core.rs` runs the model against the real
  core on a temporary profile: details, tag, favorite and group saves, deleting a file and a
  source that is already missing, and the busy-library refusal with the scan lock held by the
  test (`TempCore::hold_scan_lock`): the answer is `i18n:common.libraryBusy`, the file and
  the selection stay, and the deletion goes through after the lock is released. The core's
  own test of that refusal is
  `delete_fails_fast_while_a_scan_holds_the_scan_lock_and_changes_nothing` in
  `src-gpui/crates/media_tagger_core/src/usecases/assets.rs`.
- The view: the client modules test themselves without a window:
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
  (selection-scoped state, adding and removing tags, a category's field with its own draft,
  its save with the category and its refusal of another field's tag, Escape, a running deletion and a
  refusal, the backdrop, the viewer's keys, fullscreen, the focus after the panel and the
  confirmation, the rail under the pointer, the fades and the slide).
  `src-gpui/crates/media_tagger_gpui/tests/lightbox/tag_fields_window.rs` covers the tag fields by
  category: one field per category in position order with its own chips and selectors, Tab
  through them in that order, suggestions only from each field's tags, a categorized tag
  typed into the general field landing in its category's field, a new name created in the
  field's category, and the refusal of another field's tag with its notice.
  `src-gpui/crates/media_tagger_gpui/tests/lightbox/lightbox_window.rs` opens the lightbox from a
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
  The remaining cases of the former TypeScript suites are ported in two files, each test
  naming its original case: `src-gpui/crates/media_tagger_client/tests/client/lightbox_viewer_ported.rs`
  ports the image-control cases (on `ImageControls`) and the keyboard cases (on `Session`)
  without a window, and `src-gpui/crates/media_tagger_gpui/tests/lightbox/lightbox_ported.rs` ports
  the view cases of the modal and the media-group setter, the window halves of the keyboard
  and image-control cases and the window half of the presentation cases; it also checks that `Originals` runs one load at a time, never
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
  `src-gpui/crates/media_tagger_gpui/tests/lightbox/large_pictures.rs` decodes synthetic pictures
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
  with the lightbox's budget. `tests/lightbox/lightbox_render.rs` draws a 4 × 4 picture beside
  thumbnails of another colour with GPUI's renderer and checks that its colour reaches
  every edge of its rectangle and that the stage beside it is the stage.
- The video: `src-gpui/crates/media_tagger_client/src/lightbox/video/model/tests.rs` and
  `src-gpui/crates/media_tagger_client/tests/client/lightbox_video_ported.rs` run the session model
  with a `FakePlayer`; `src-gpui/crates/media_tagger_gpui/tests/lightbox/video_window.rs` and
  `tests/lightbox/video_ported.rs` drive the video in a window with the scripted backend and a
  `FakePlayer` (opening, cancelling and closing with the lightbox, Retry, metadata reshaping
  the picture, the seek bar before the duration, mute at zero volume, the Escape order,
  window-manager fullscreen, a frame of a retired session, another language). The ignored
  `tests/measure/video_mpv.rs` runs the real libmpv: the player options with the chosen `hwdec`,
  frames at the size asked for, looping with volume, mute and speed carried to the next
  file, and the refusal of reference content in a file.

Use the client's model tests for lifecycle and cache changes and the window tests for keys,
focus and layout. Desktop pixels, frame pacing and audio/video sync need a real desktop
([testing](../development/testing.md#manual-checks-on-a-real-desktop)).
