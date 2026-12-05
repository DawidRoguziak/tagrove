# 0080: The tags page in the settings

- Status: Accepted
- Date: 2026-12-05
- Areas: settings, interface, client models, tags
- Related: [settings operations](../subsystems/settings-operations.md#tags-page), [search, tags and media groups](../subsystems/search-tags-and-media-groups.md#tag-definitions-on-the-port), plan tags v2 (`docs/plans/tags-v2/README.md`, stage 7), [ADR 0075](0075-settings-show-one-page-at-a-time.md), [ADR 0077](0077-tag-definitions-on-the-backend-port.md), [ADR 0054](0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md)

## Context

Tags v2 gives a tag a definition (category, colours, icon, meta-tags; ADR 0076, 0077), and the user needs one place to see every tag and edit those definitions: a library can hold tens of thousands of tags. The settings show one page at a time (ADR 0075), so the place is a page. The definition writes are ordinary interactive writes through the port that bump no revision the vocabulary could see; renaming, merging and deleting a tag rewrite assignments across the library and belong to the settings runner behind the mutation barrier (stage 8). The colour picker (stage 6) reports a change on every pointer move of a drag.

## Options considered

1. **A separate window or a modal over the gallery.** Another layer with its own focus and lifetime, and the tag list window already exists for searching. Rejected.
2. **A page of the settings, its state a model of its own embedded in the runtime (`TagsPage`), separate from the operation runner.** The definition writes are not maintenance; putting them in the runner would lock every other settings operation for a colour change. Chosen.
3. **Definition writes through the settings runner.** One write at a time comes for free, but every colour drag would take the runner's lock and show in the section status. Rejected.
4. **Read the list from the vocabulary (`KnownTags`).** It has every `TagInfo` but no media or meta-tag counts and no filter by category. Rejected: the page pages `list_tag_definitions` itself.
5. **Write each colour change.** A drag would send a write per pointer move. Rejected: a change is a draft and is written after a delay or on commit.

## Decision

- `SettingsSection::Tags` (id `tags`, link `settings-nav:tags`, between Duplicates and Danger zone) is the eighth page. ADR 0075's rules hold for it; its Tab round has eight links.
- `media_tagger_client::settings::tags::TagsPage` is a model embedded in `AppRuntime` (`RuntimeInput::TagsPage`, `RuntimeEffect::TagsCall`/`TagsTimer`). The runtime tells it when it is shown and hidden and of every library reset; it reads nothing while hidden.
- **List.** Rows of 36 px; pages of 100 rows of `list_tag_definitions` for the rows in view and 20 rows of overscan, cached under `(filter, page)` up to 24 pages over every filter; one request per page, a reply taken only with that page's token. The name filter waits 250 ms; the category filter (All, Uncategorized, one) applies at once.
- **Writes.** Every definition write of the page runs one at a time, in the order asked, and a waiting write is coalesced with a newer one of the same kind and target. State is published only from the backend's answer; each success sends `definitions_changed` (the vocabulary reads again), a tag's canonical `TagInfo` replaces it in the cached rows and the modal, and a write that can move rows marks the list stale. A meta-tag write also refreshes the gallery's query at once when its filter names tags.
- **Colours.** A picker change is a draft at once (pickers and live preview) and is written after 400 ms without a further change, or at once on commit (end of a drag, Enter, a swatch), on closing the modal and on hiding the page.
- **Icon.** "Choose image…" asks for the settings' injectable file dialog (`PathDialogKind::OpenFile`) through `AppRuntime::take_path_dialog_request`; its answer comes back as `SettingsInput::PathPicked` with an operation ID from `TAGS_DIALOG_BASE` (2⁶²), which the runtime routes to the page. The adapter and the E2E driver's `dialog` answers are unchanged. The adapter keeps one file dialog, so the page asks for none while a settings operation waits for its dialog, and an import or export waits for none while the icon dialog is open.
- **Modal.** The name is read-only and "Delete tag" disabled until stage 8 (`TagEditor::can_rename`, `can_delete`). "Belongs here" opens the modal of a member; "Show in gallery" applies the tag as the search and closes the settings.
- **Refusals** are `StatusMessage::Failed` lines whose detail is the core's `i18n:tags.errors.*` text, plus the interface's own `tags.errors.emptyName` and `invalidName`; every key is in the 11 locales.

## Consequences

- The settings have eight pages; the navigation box ends 490 px from the top of the window (`settings_window.rs`).
- New invariants, tested in `settings/tags/tests.rs` and `runtime/tests.rs` of the client: no call while hidden; a page reply of a left filter, an evicted page or an invalidated request changes nothing; writes one at a time; a drag writes once; a refusal publishes nothing and drops its draft; a cancelled icon dialog writes nothing.
- The view (stage 7, part B) draws the list with a GPUI `list` of 36 px rows and the shared scrollbar, and the modal with the shared colour picker, which gained one event, `ColorPickerCommit` (the end of a drag of the field, Enter in the hex field, a swatch, the default button); the page sends the model's `Commit*` commands on it, and the model's delay writes what a key or a slider changed.
- Tooltips: the category buttons (up, down, delete, colours) of `views/settings/tags.rs` carry their name as a tooltip. The Solid interface has no tags page and so no `title` attribute for them, which is why the view is exempt from the inventory guard of `ui/tooltip.rs` (`ADDED_TOOLTIP_VIEWS`) and absent from `TOOLTIP_SITES`.
- The edit modal draws at most 50 members of a tag (`MEMBERS_SHOWN`) and counts the rest (`settings.tags.editor.membersMore`); the view keeps the focus handles of the rows and chips it drew in the last frame, and the one that has the focus, and builds no dialog once its fade-out has settled. The icon dialog waits while a settings operation may still ask for a file or folder (`Settings::may_ask_for_path`), and the adapter tells the owner of a file dialog that a newer request closed that its dialog was cancelled.
- No schema, port or profile change. The probe gains no fact; `settings.section` can be `tags`.
- Follow-up: rename, merge and delete as runner operations (stage 8), E2E (stage 11).
