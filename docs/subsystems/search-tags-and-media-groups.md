# Search, tags, and media groups

This page owns search syntax, autocomplete, tag discovery, bulk selection, and tag/favorite/group editing. The code lives in the client crate `media_tagger_client` (models without a GUI) and is drawn by views of the adapter `media_tagger_gpui`:

| Area | Client (`src-gpui/crates/media_tagger_client/src/`) | View (`src-gpui/crates/media_tagger_gpui/src/views/`) |
| --- | --- | --- |
| Search field, grammar, draft and applied filters, suggestions | `search.rs`, `search/` (`grammar.rs`, `tokens.rs`, `text.rs`, `filters.rs`, `model.rs`, `active_token.rs`, `matcher.rs`, `suggestions.rs`, `combobox.rs`, `layout.rs`) | `search.rs` |
| Tag-list browser | `search/tag_list.rs`, `search/tag_list/` | `tag_list.rs` |
| Shared tag editor | `tagging.rs` | `tag_editor.rs` |
| Bulk selection and its gestures | `gallery/selection.rs`, `gallery/selection_gesture.rs`, `gallery/selection_geometry.rs` | `gallery/selection.rs` |
| Bulk dock and group order | `bulk.rs`, `bulk/` | `bulk_dock.rs`, `bulk_dock/` |
| Canonical tags, write queue, details cache, known tags | `library/` (`library_model.rs`, `mutations.rs`, `tag_state.rs`, `details.rs`, `vocabulary.rs`, `tag_style.rs`, `tags.rs`, `query_impact.rs`) | none |
| Tag icons and per-category suggestion indexes | `tag_icons.rs`, `search/category_index.rs`, `controls/tag_chip.rs` (measures and colours of the shared chip) | none; the adapter's `tag_icons.rs` (pictures) and `ui/tag_chip.rs` (the chip) |

All of them are owned by the application runtime (`AppRuntime`, `runtime.rs`), so drafts and selections survive the settings page; backend calls run on the executor through the `Backend` port ([system overview](../architecture/system-overview.md#the-backend-port-and-the-model-convention)).
Query sessions and the sparse gallery cache are described in [library query and gallery](library-query-and-gallery.md), while SQL filtering, normalization, revision bumps, and group ordering are described in [database](database.md). The single-asset editing surface is described in [lightbox](lightbox.md).

## Workspace presentation

The search row holds the search field (its chips and its input) with its Ctrl K hint, Clear and Search. The tools row holds the media kind, favorites, the tag-list launcher, the bulk-actions toggle and the thumbnail size; the result count shows in the grid's status footer. Selected tiles have a 2 px primary ring and a check mark at the top left. Bulk actions live in a dock floating at the bottom centre of the gallery viewport ([ADR 0035](../adr/0035-bulk-actions-floating-dock.md)). With nothing selected it is a 100-pixel chip; once something is selected it grows upward to show the tag input, the favorite heart and a counter that clears the selection, all on one row. Feedback for those controls (invalid tag, tag load failure with Retry, save failures and partial-write counts) sits directly under that row, so it is visible on either tab. Below it come a Tags tab (compact, with the tag-mode description) and a Group & order tab (tall, with the group key, Apply and the inline order grid). In selection mode the result ends 88 pixels above the viewport's bottom, so its last row can scroll out from under the dock. Bulk suggestions open above the input and are drawn over the window, so the dock cannot clip them. Measures and the view are described in [bulk dock and group order](#bulk-dock-and-group-order).

## Draft filters, applied filters, and refreshes

`search::Search` (`search/model.rs`) owns two versions of search state. The draft (the field's text, the media kind and favorites as shown) is what the header edits; the applied `FilterDescriptor` feeds the query. `Search` is owned by `AppRuntime`, so the draft survives the gallery view. Typing (`SearchCommand::Change`) only changes the draft and clears any displayed validation error.

**Chips** ([ADR 0072](../adr/0072-search-field-chips-are-a-view-of-the-draft.md)). The field draws the completed tokens of the draft, those followed by whitespace, as chips before its text input, which holds the rest of the draft (`search::chips::split_draft`). Chips are a view of the draft's text, not state of their own: the grammar, the suggestions, Ctrl+K and the validation see the same text as without them, and the draft stays separate from the applied filters.

- Tokens are split on JavaScript's whitespace and read with `read_tag_token`, so quotes, escapes and `-` mean what they mean to the parser, and a chip's label is the token as written (`-dog`, `"tags"`). A quoted token that is not a finished literal (`"a`, `"a\q"`, `"tags"x`) ends the chips: it and everything after it stay in the input, so the quote can still be closed.
- Kinds: an included tag, an excluded tag, and an operator (`tags`, `tags:N`, an unquoted `gN:` token). An operator is a chip like any other, and the rule that it must stand alone is the submit's, unchanged. A draft the anchored `gN:` rule consumes is one operator chip once it ends in whitespace, and text in the input before that, since its value may hold spaces.
- The input's text starts after the whitespace that follows the last chip; without chips it is the whole draft, leading spaces included.
- A chip's × removes its token and the whitespace after it from the draft, keeping every other byte, and submits once through the same submit as Enter (`SearchCommand::RemoveChip`); a removal that leaves an invalid draft shows its message. Backspace in the empty input pulls the last chip back as the input's text, without its trailing whitespace and without a submit (`SearchCommand::UnchipLast`). A press on a chip only puts the focus in the input, and the arrow keys never leave the input. A tag picked from the suggestions for the last token is followed by a space, so it becomes a chip; nothing is submitted.

Search, Enter, tag-list Apply (`ApplyInput`), media-kind changes, favorites and Clear all go through one submit that parses and validates the draft. Invalid input keeps the applied filters and sets the validation error, which the next change clears. A valid submit hands `LibraryFilters` to the query (`QueryInput::ApplyFilters`) in the same turn and refreshes even when the descriptor is unchanged, including equivalent case and order spellings. Clear submits the default values through the same path. A tag that was renamed, merged or deleted on the tags page clears an applied search that includes or excludes it (its text is submitted empty, the media kind and favourites stay; a draft that names it without being applied only loses its text) and leaves a notice under the field (`Search::notice`, `search.notices.tagRemoved`, `search-notice`) until the next change of the draft.

`search::filters` builds the normalized descriptor: sorted, deduplicated include and exclude tags (sorted by UTF-16 code units, as the former JavaScript `sort` did), the complete meta filter, the media kind and favorites.

## Search grammar and filter semantics

The parser trims the complete input first. Matching of reserved words is case-insensitive.

| Input form | Exact parsing rule | Result |
| --- | --- | --- |
| Empty or whitespace | No tokens | No tag or meta filter. |
| Normal tokens | Split on one or more whitespace characters. Each token is trimmed and lowercased. A token beginning with `-` and containing at least one following character is excluded; every other token is included. Each side is de-duplicated independently in first-seen order. | Included tags are ANDed; any matching excluded tag rejects the asset. Other filter families are also ANDed. |
| `tags` | Must be the only whitespace-delimited token. | Exact tag count `0`. Despite the historical backend variant name `HasNoTags`, this is an exact-count filter. |
| `tags:N` | Must be the only token, and `N` must contain one or more ASCII decimal digits only, with a value no greater than 2^53 − 1 (9007199254740991, JavaScript's `Number.MAX_SAFE_INTEGER`, which the grammar keeps). | Exact non-negative tag count `N`; leading zeroes are accepted. |
| `gN:value` | The whole trimmed input must begin with `gN:`. Everything after the first colon is one value, trimmed at its outer edges; internal spaces are retained. | Exact group-name filter, case-insensitive and outer-whitespace-insensitive in SQLite. |

`tags:`, signed values, decimal values, non-digits, and counts above that bound produce `hasNoTagsInvalidCount`. The upper bound keeps the parsed count exact and inside the backend's `i64` tag count, so an oversized count never reaches the backend. A blank `gN:` value produces `groupNameMissingValue`. A `tags`/`tags:...` token mixed with another whitespace token, or a `gN:` token that occurs after another token, produces `metaTagRequiresSolo`. Because the anchored group rule consumes the remainder, `gN:Trip 2026` is one valid group-name filter rather than a mixed expression.

Double quotes mark a literal tag: `"tags"`, `"tags:3"`, `"gn:trip"`, and `"-holiday"` include those stored names instead of invoking an operator. A minus outside the quotes excludes the literal, for example `-"-holiday"`. Within quotes, `\"` means a literal quote and `\\` means a literal backslash. Quotes must enclose the entire tag; unfinished quotes, unsupported escapes, empty names, and the usual invalid tag characters reject submission. Whitespace inside quotes does not create a valid tag. Unquoted operators keep their existing meaning; quotes embedded in an unquoted tag remain ordinary characters.

Tag-list Apply and search suggestion insertion share `search::tokens::serialize_tag_token`, which quotes names beginning with `-`, reserved-looking names, and names containing quotes or backslashes. Parsed literal names feed the same normalized query descriptor and filter arrays as ordinary tags; resubmitting the displayed text preserves membership. Stored tags are unchanged.

A lone `-` is a normal included token, and the same normalized tag may be present on both the include and exclude sides. Unrecognized strings such as `tagsfoo`, `-tags`, or `gnn:value` are normal tag tokens.


`search::grammar` (`parse_search_filter`, `read_group_name_filter_value`) and `search::tokens` (`read_tag_token`, `serialize_tag_token`) implement these rules. They split and trim with JavaScript's whitespace set (`search::text`: U+FEFF is whitespace, U+0085 is not), match reserved words without ASCII case, and use the core's tag rule through `library::is_valid_tag`. The client sends only applied parsed values. The core's query use case normalizes tag arrays again, accepts only `image`, `gif`, and `video`, rejects negative exact counts and blank group names, and forwards the normalized filters to the session query. The complete SQL membership and group-ordering rules are in [database](database.md).

## Meta-tags in search

A tag's meta-tags ("dana has the meta-tag blond", set with `set_tag_meta_tags`) take part in search, never in what an asset carries ([ADR 0078](../adr/0078-meta-tag-search-semantics.md)):

- Searching `blond` finds the assets tagged `blond` or any tag that has `blond` as meta-tag, transitively: with `dana → blond → light`, `light` finds all three. Each included tag is its own condition, so `blond person` finds an asset tagged only `dana` when `dana` has both meta-tags.
- Excluding `-blond` hides the assets of the same set: `blond` and every tag below it.
- `tags`, `tags:N` and `gN:` are unchanged: an exact count counts the tags an asset carries, never meta-tags.
- The lightbox and the editors show only the tags an asset carries.
- A tag write on `dana` reports `blond` and `light` among its changed tags, so a query filtered on either refreshes; a change of links bumps the library revision, which refreshes every query on the next read.

The SQL and the session rules are in [database](database.md#filter-semantics).

## Search autocomplete

`search::active_token` finds the active token around the caret, scanning left and right to whitespace boundaries. The active query is trimmed, lowercased, and stripped of one leading `-`; a pick replaces the entire token even when the caret is in its middle, keeps the negative prefix, quotes the name when needed (`serialize_tag_token`), and is one undo step. The caret is placed right after the inserted tag; in the search field a tag picked for the last token is followed by a space, which makes it a chip (`ComboboxConfig::chip_on_pick`), and the input then holds only what follows it. Offsets of the active token are UTF-8 byte offsets of the draft: the search field's session works on the whole draft (so the tags of the chips count as used), and the view moves its offsets by where the input's text starts.

- **Matching.** `search::matcher` is an approximate substring match scored as `errors / query length + start / 100` with threshold `0.35` (`THRESHOLD`), ties in vocabulary order. It considers at most 20 eligible matches (`SEARCH_LIMIT`) and shows at most eight (`SUGGESTION_LIMIT`). Hard exclusions (an editor's assigned tags) are removed before that limit; tags already used in the query are omitted unless they equal the active query. Highlights are the byte ranges of the characters the best alignment matched. Unquoted positive metatag tokens suggest nothing. An input that the anchored `gN:` rule consumes (`read_group_name_filter_value`, shared with the parser) has no active token at all, so no word of a multi-word group name such as `gN:Trip 2026` gets suggestions and Enter submits the group filter unchanged. Quoted literals and negative tag tokens remain eligible. Used-tag comparisons decode search syntax but treat vocabulary and hard-exclusion entries as stored names.
- **Off the UI thread.** `SuggestionClient` (`search/suggestions.rs`, one per runtime, shared by the search field and the tag editors) runs one search at a time as a `RuntimeEffect::Suggest` on the executor; each field (`EditorId`) keeps only its latest request, a newer request stops its field's running search between tags, and an answer for an older request or vocabulary is dropped. The runner keeps the search index of the last vocabulary `Arc` and builds it again only for a new one (the known tags keep their `Arc` when unchanged). With 100,000 tags a release build builds the index in about 8 ms and searches in about 20 ms, both on the executor; the UI thread only reads the token. A failed search (a panicked task) fails the client until Retry; ordinary text submission stays available.
- **The field.** `search::Combobox` is the session of one suggesting field: open only while focused with a non-blank value, results shown only for the current request and vocabulary, Up/Down wrap, Enter picks the active item or submits when none is active, Escape closes an open list and is otherwise passed on to the layer stack. The main search selects the first suggestion automatically. The tag editors use `ComboboxConfig { auto_select_first: false, pick_to_owner: true, .. }` (`TAG_EDITOR_COMBOBOX`): their first Enter submits the typed draft unless the user first moves into the list, and a pick goes to the owner, keeps the focus and can keep the list open. A failure keeps its Retry button (`search.suggestionsRetry`) across blur until the token, used tags, exclusions or vocabulary change, and a disabled field shows none; Retry focuses the field, opens its session and searches again. The search field draws it in its frame after the input (`search::RETRY_ID`), each tag editor after its field inside the frame of tags (`tag_editor::RETRY_ID`), so Tab from the field reaches it.
- **Keys and focus.** Ctrl+K and Meta+K are bound in the shell's key context (`shortcuts::ShortcutCommand::FocusSearch`) and focus the gallery's field unless a modal layer is open. The field reports focus with GPUI's focus events, which arrive only while the window is active; deactivating the window closes the list like a blur, and the frame's primary border also needs an active window. A focus scripted by a scenario (`Scenario::search`) opens the session at once even in an inactive window, because the private Xvfb display has no window manager to activate it. Tab or Shift+Tab into the field selects the draft ([text field](../frontend/gpui-architecture.md)); the session's caret is the start of the selection (`TextInput::selection_start`), so the list then shows the suggestions of the first token. The tag editors read it the same way.
- **Measures.** `search::layout` holds the field's measures: the capsule's padding is 12 pixels and the magnifier 16, so the chips, or the input when there are none, start 37 pixels into the field; the Ctrl K hint is a 20 pixel pill. A chip is the shared [tag chip](#the-client-vocabulary) of the Search class: an 18 pixel pill (`pl 8 pr 4 py 2`, `label-sm`, an operator in mono) with a 14 pixel round icon when the tag has one and a 14 pixel ×, 4 pixels from the next chip and from the input. An included tag is drawn in its own colours (`layout::chip::tag_colors`; on `surface_container_high` without any), an excluded tag always on `error_container` whatever colours the tag has, with its icon, an operator on `surface_variant`. The chips never wrap: the input keeps at least 80 pixels, and chips that do not fit are cut at their start so the last ones stay in view (their box clips and is no scroller). The suggestion list hangs below the input, wherever the chips put it, and is at least 240 pixels wide; the divider before the tag list's button is a filled box one pixel wide, since GPUI draws no left border on a box only that wide.
- **Accessibility.** Each chip's × is a button named `search.removeToken` with the token (`Remove -dog`). The suggestion list has the role `ListBox` and the name `search.tagSuggestions`; its options have the role `ListBoxOption`, the active one selected (`views::search::suggestion_list_body`, shared with the tag editor, whose owners name their list through `TagEditorProps::list_label`: `lightbox.taggingSuggestions` and `bulk.tagModal.suggestions`).
- **Scrollbar.** A suggestion list higher than its limit (288 pixels, at most 45 % of the window; a full list of eight is) scrolls and shows the [overlay scrollbar](../frontend/gpui-architecture.md); a press on the bar picks no suggestion and leaves the focus in the field, so the list stays open. A list that closes and opens again starts at its top.
- **Tooltips.** The field shows `search.syntaxHint` (four lines) as its tooltip, also over its input, the Ctrl K hint and the Search button; the clear button shows `search.clear` and the favorites button `search.favoritesOnly.label` or `.enabled` ([tooltips](../frontend/gpui-architecture.md)). The chips' × buttons have no tooltip of their own (the inventory `TOOLTIP_SITES` is unchanged), so the field's hint shows over them too.
- **No fade.** The list is drawn only while it has items and appears without an entrance fade.

Suggestion lists of the tag editors are placed over the window next to their field (`tagging::list_placement`) and keep their requested above/below placement rather than flipping. A below-field list can have zero height when the field sits at the window's bottom; the bulk dock avoids this by opening its suggestions above the field.

## Known tags and the tag-list browser

The known tags (`library::vocabulary`, the model `KnownTags` inside the library model) are the shared in-memory tag source for suggestions, the tag editors and the tag-list fallback. Hydration pages through `list_tags` in pages of 200 (`VOCABULARY_PAGE_SIZE`) until `total` is loaded; then `list_tag_categories`, and publishes both only when the read is complete; the rules for refreshes, joins and failures are in [metadata coordination](#metadata-coordination). CSV import, database restore and clear-library run inside the library's mutation barrier and reset the tag state before it comes down ([settings operations](settings-operations.md)).

The core stores case-insensitively unique tag names, and `list_tags` (`db::list_tags_page`) returns each tag as a `TagInfo` with its definition (see [tag definitions on the port](#tag-definitions-on-the-port)); the known tags keep the `TagInfo`s (see [the client vocabulary](#the-client-vocabulary)); the tag list still keeps only the names (`TagListPage::names`). It:

- trims the query;
- uses a case-insensitive literal-substring `lower(name) LIKE "%query%" ESCAPE '\'` lookup (the query's `\`, `%` and `_` are escaped, so they match themselves);
- sorts by tag name ascending;
- floors offset at zero; and
- clamps every requested limit to 1–200.

`search::TagList` is the model of the tag-list dialog (open, filter, choices, the click timer, Apply). It is embedded in `AppRuntime` (`RuntimeInput::TagList`); its pages (`list_tags`, 100 per page, `TAG_LIST_PAGE_SIZE`) and its 220 ms click timer run on the executor (`RuntimeEffect::TagList`). The runtime hands it the known tags after every library input.

- **Requests.** Every open, filter or vocabulary change starts a new request and resets to a locally derived first page from the known tags, scrolled to the top. A late page, one that a new filter, a new vocabulary or closing overtook, changes nothing. Page merging removes case-insensitive duplicates.
- **Fallback.** While open, the known tags are prepared as a fallback (`dedupe_known_tags`: trimmed, blank and case-insensitive duplicates removed, the first spelling kept, sorted with `compare_tags`); while closed nothing is prepared. A failed first page keeps the fallback; a failed later page is replaced by the fallback's tags at that offset, and when that adds nothing, automatic pagination stops until the next start; a later scroll asks again.
- **Pagination.** The view reports the list's scroll metrics after layout (`ListMetrics`). A scroll within 120 pixels of the end loads the next page; content no more than 120 pixels taller than the list loads on its own. No request runs while closed, while a page is loading, or once every tag is loaded.
- **Choices.** Selections survive filter and page changes while the dialog stays open and are keyed by normalized stored names. A click waits 220 ms; a click on another tag applies the waiting one first. Single click toggles inactive → include → inactive. A double click (GPUI's click count 2), Shift+Enter or Shift+Space cancels the waiting click and toggles exclusion: inactive → exclude, include → exclude, exclude → include (bound in the chip's key context `TagListChip`).
- **Apply.** Apply applies a waiting click, sorts included and then excluded tags with `compare_tags` (an approximation of a base-sensitivity collator: case and the diacritics of Latin letters are ignored, punctuation sorts before digits and digits before letters), emits all includes followed by `-`-prefixed excludes, and replaces the entire search text. It does not merge with or start from the current search; media-kind and favorite drafts stay. The runtime writes the text into the search draft and submits it (`SearchCommand::ApplyInput`) and answers `ApplySettled` once the query it started is no longer pending, `ok` unless the query failed to start. An invalid filter is shown under the header and counts as applied. While Apply runs, the filter, the choices, Escape, the backdrop and both close buttons are refused. Success closes the dialog; closing resets its filter, choices, loading and waiting click.
- **Focus.** The dialog is a `UiModal` layer: its filter takes the focus one frame after it opens, and the launcher gets it back when it closes (`ModalState::set_restore_focus`). The dialog is drawn from the search header, inside the gallery's key context, so the gallery's scroll and select-all keys do nothing while a modal layer is open. On a tag button the list takes those keys itself: the arrows move it 40 pixels, Page Up and Page Down 87.5 % of its height, Home and End to its edges (`layout::key_scroll_top`). A button that gets the keyboard focus is scrolled into view with the least movement (`layout::reveal_scroll_top`); either scroll reports the list's metrics, so reaching the end by keyboard loads the next page. The gallery view drops the dialog with its launcher, so a list left open is closed when the settings page replaces the gallery.
- **Sections.** The window groups the loaded tags by category (`tag_list::sections::group_by_category`): "Without category" (`tagList.uncategorized`) first, then the categories in `position` order, each with its tags in the list's order (by name); a section without tags is not drawn, so a filter that matches nothing of a category hides it. Which category a tag has comes from `KnownTags` (`info_by_name`), not from the page, so a tag the vocabulary does not know yet, or whose category is gone, is uncategorized, and a change of the vocabulary arranges the buttons again. A header is a fixed-height row (a `label-md` line and 2 pixels, 14 pixels of space above it; `layout::section`) with the category's name, selector `tag-list-section-<n>`; headers are drawn only when there is a category to show (`headers_shown`), so a library without categories looks as before. Reading order is section by section, and the buttons are numbered in it (`tag-list-chip-<n>`), so Tab and Shift+Tab walk the sections in order and the choices, Apply and the filter work as without sections. The pages still come from `list_tags` in name order and are not cut by category: a section holds the tags loaded so far and grows with the next pages, and the tags that a page adds above the ones in view do not move them (the view keeps the first button in view where it was, `scroll_anchor`).
- **Drawn rows.** GPUI builds and lays out every drawn element again in every frame (a wheel step, a hover), so the view does not draw every loaded tag. It packs the buttons into wrapped rows (`tag_list::rows::ChipRows`, with a header as a row of its own that no button joins: `pack_items`), from each tag's text width measured once per page and the list's width, and draws only the rows that reach into the visible part with three rows of overscan on each side, plus the row of the focused button and the button rows next to it (a header between is passed over), so the focus, Tab, Shift+Tab and the scroll keys work wherever the list is scrolled. The rows not drawn take their height as margin, so the content height and the 120-pixel pagination are those of the whole list. Before the list's first layout its width is unknown: that frame draws the buttons in one flex-wrap and the next packs them, as does a change of width. Measured on the test platform in a release build, a frame costs about 2 ms with 1,000, 5,000 or 20,000 loaded tags. The loaded tags themselves still grow without bound until a new filter, a new vocabulary or closing, about 330 bytes each with their buttons' state.
- **Filter field.** The filter is a `TextInput` with `FieldChrome::Outlined` (`text/visuals.rs`): a 1px border on the base surface with the surface shadow at rest, a primary border and the focus shadow when focused.
- **Scrollbar.** The list shows the [overlay scrollbar](../frontend/gpui-architecture.md). The list draws only the rows in view, but its content is as high as all loaded rows, so the thumb stands for the whole list; a press at the end of the track scrolls to the end of what is loaded, the list reports its metrics as after any scroll, and the next page loads. The bar leaves the focus in the filter.
- **Texts.** The summary and the accessible chip states use the active language, including the interpolated included/excluded counts and the stored tag name. A tag button is the shared tag chip (colours and icon of its tag; its width and height count the icon, so the rows pack with it) and shows `tagList.tagButtonTitle` (the tag with its state) as its tooltip, worked out with its accessible name once per page and choice; the launcher and the close button show `tagList.open` and `tagList.closeModal`. Search validation translates all four parser errors while keeping the literal `gN` and `tags` grammar tokens. The [locale regressions](../development/localization.md#search-and-tag-list-translations) exercise all eleven languages; translated labels do not change selection or parsing rules.

### The client vocabulary

- **What `KnownTags` holds.** `tags()` is an `Arc<Vec<TagInfo>>` in the backend's order, `known_tags()` the derived `Arc<Vec<String>>` of names that `TagIndex`, `Combobox` and the tag list still take, and `categories()` the `TagCategory` list in `position` order. Each `Arc` is replaced only when its content differs, so a colour or icon change replaces the infos and leaves the names `Arc` (and the suggestion index) alone. `version()` counts the replacements of the infos or the categories. `info_by_name` is ASCII case-insensitive, as the `tags.name` collation is, and unknown names have no info.
- **Which colour a tag shows.** `KnownTags::style_of` resolves the colours in the order tag, category, theme (`None`): the background is the tag's, else the category's; the text colour is the tag's, else the category's, but the category's text colour is used only when the tag has no background of its own (it was chosen for the category's background). A tag with its own background and no text colour resolves to `text_color: None` with a `bg_color` (`TagStyle::text_is_computed`), and its text is computed from contrast. `library::tag_style` holds the pure contrast helpers for it: `readable_text_color` composites the background over the surface the chip sits on and picks, from the two candidates the view passes in, the one with the higher WCAG contrast ratio (a tie keeps the dark one). `has_links` of a `TagInfo` is for the interface only; whether a write refreshes the query is decided by `query_impact` from the changed names the core widened.
- **Suggestions per category.** `search::CategoryIndexCache` builds, lazily and per `TagCategoryFilter` (`Uncategorized`, `Category(id)`, `All`), the `TagIndex` of that subset of the `Arc<Vec<TagInfo>>`, in vocabulary order; it keeps them while the `Arc` is the same and drops all of them for a new one. A field asks for its subset through `Combobox::set_scope` (`SuggestionContext::scope`, a filter over the infos `Arc`); the request is searched on the executor (`run_suggestion_effect` takes the scoped index from `SuggestionIndexCache::scoped_index`, never on the UI thread), and an answer for an older infos `Arc` or another filter is not shown. The lightbox's general "Tags" field and the dock with no category chosen suggest `Uncategorized`, a category's field and the dock with a category chosen that category's tags (decision 2 of the plan); the search field and the meta-tag editor of the tags page keep the whole vocabulary (`scope: None`).
- **The shared tag chip.** One element, `ui::tag_chip::TagChip`, draws a tag in the search field (Search class: 18 px high, 14 px icon), in the tag editors of the lightbox and the bulk dock (Editor: 24 px, 16 px icon, the × keeps its accessible name and selectors), in the tag list window (List: 26 px, 18 px icon; the Row class of 36 px is for the settings page) and, as an icon and a dot in the tag's colour, in the suggestion rows. The icon is round and covers its disc (`object_fit: Cover`); an icon never makes a chip taller, since it takes its room from the padding (`TagChipMetrics::padding_y`), and the place of an icon is reserved before the picture arrives, so the tag list's packing (`ChipRows::pack` fed by `TagChipMetrics::chip_width`) does not change when it does. Colours: `tag_chip_colors` takes the resolved `TagStyle` and the look of the place for a tag without colours; a tag with a background and no text colour gets the more readable of the theme's two inks over the surface the chip is drawn on. In the tag list window a chosen tag with colours of its own keeps its fill and gets an edge in `primary` (include) or `error` (exclude); one without colours keeps the tinted look of its mode. The pictures are the adapter's `tag_icons::TagIcons`: PNG bytes from the client's model below are decoded on the background executor through `media::guarded`, kept up to 16 MiB of decoded pixels (a 64 px icon is 16 KiB; a picture over the budget, or a PNG whose header declares more than 64 pixels a side, is refused and the chip keeps its disc), least recently drawn out first, dropped when the client says the icon is no longer wanted (not when the client merely evicts its bytes), and their textures leave the atlas with `drop_image` in the next frame that draws chips. A picture the adapter evicts is demanded again by the next draw. The search field's chips keep their natural width (a chip wider than the box is cut at its start by the box); the other classes never outgrow their row. A view asks for the icons it draws once (`tag_icons::show`), at most 192 per call, never from every frame.
- **Tag icons.** `tag_icons::TagIcons` (owned by `AppRuntime`, fed with the vocabulary after every input that replaced it) wants the icon of each tag that has an `icon_version`, keyed by `(tag_id, version)`, and fetches the ones it has not asked for through `get_tag_icons` in batches of at most `MAX_TAG_ICON_BATCH`, two batches at a time. A reply is kept only for the version wanted now; a failed batch is asked for again at the next vocabulary change or demand, and `take_failed` lists its keys so the adapter demands them after a delay. The PNG bytes are kept up to 4 MiB (`CACHE_BYTES`), least recently used out first; an evicted icon is fetched again only when a view sends `TagIconsInput::Demand` for it, so a vocabulary with more icons than the bound does not fetch in a loop. `take_released` lists the `(tag_id, version)` pairs that are no longer wanted (another version, no icon, a tag that left, a reset), including ones whose bytes were evicted earlier, for the adapter to drop the pictures and textures it decoded; an eviction alone is not reported. Backup validation requires every stored icon to be a 64 by 64 PNG (`TAG_ICON_SIZE`, read from the IHDR chunk).

## Tag editor

The lightbox and the bulk dock share one tag editor. `tagging::TagEditor` takes `TagEditorProps` from its owner (tags, texts, disabled, loading, remove label, placement) and emits `TagEditorEvent::{DraftChanged, AddTag, RemoveTag}`; it writes nothing itself. Its chips are the shared [tag chip](#the-client-vocabulary) of the Editor class (24 pixels high, with the tag's colours and icon). Long names wrap within chips. In the bulk dock the chips and the input wrap together inside one frame, at most 144 pixels high; in the lightbox's side panel the chips wrap in a row of their own, at most 200 pixels high, above a 36-pixel boxed field (`TagEditorVariant::separate_field`, [lightbox](lightbox.md)). Either scrolls beyond its height with the [overlay scrollbar](../frontend/gpui-architecture.md). Its field is a `Combobox` with `TAG_EDITOR_COMBOBOX` whose exclusions are the assigned tags, and `TagEditorProps::scope` names the subset it suggests from ([suggestions per category](#the-client-vocabulary)). `TagEditorProps::category` marks the field of a category in the lightbox: its debug selectors end in `:<id>` (`tag-editor-input:<id>`, `tag-editor-chip-<n>:<id>`, `lightbox-tag-list:<id>`; `tag_editor::suffixed`) and its E2E name is `field:lightbox-tag-<id>`; the general field keeps the plain names (`field:lightbox-tag`). Only the focused field shows its suggestion list, so the list's selectors stay shared. A press on the frame's blank space focuses the field; a disabled or loading editor refuses focus, typing, Enter and removal and closes its list. The list is drawn over the window next to the field (`tagging::list_placement`), so the frame's scrolling never clips it; while the field has the focus, the frame keeps it in view when it gets the focus, when the tags or the draft change, and when the field's box changes size (the window or the panel narrowed or widened and the chips wrapped anew); an unfocused editor keeps its scroll position. Single-asset owners show removal controls; a multi-asset bulk selection shows the tags added during that selection and stays add-only. Draft normalization, failure recovery and selection resets belong to the owners ([bulk dock](#bulk-dock-and-group-order), [lightbox](lightbox.md)).

## Bulk selection

Bulk selection is a spec ([ADR 0008](../adr/0008-selection-spec-resolved-in-rust.md)): index ranges of the current query session plus two small maps, `excluded` (unselected IDs inside the ranges) and `included` (selected IDs outside them). `is_selected(index, id)` is a binary search over the ranges plus a map lookup, and the selected count is covered positions − excluded + included, so neither needs IDs. Ranges covering at most `MATERIALIZE_LIMIT` (10,000) positions are resolved right away with one binary ID-range read (`get_asset_query_id_range`, [ADR 0005](../adr/0005-binary-id-ranges-and-anchored-refresh.md)) and stored as `included` IDs; larger ranges stay ranges, and the gallery, counter and bulk writes use them without any ID read. IDs held directly (clicks, small ranges) are authoritative independently of gallery-page eviction and current filters. When the query result changes while ranges exist (a new filter, a scan, a reorder; anything that yields another session ID) the ranges are dropped and the dock shows "Selection cleared"; a cached session with the same ID keeps them. While ranges are held, the selection reads one ID of their session at once and then every 60 s, at most one read in flight, so the backend's five-minute idle expiry never drops it: a selection survives any idle time, and the next bulk write applies to it. If the library really changed, a later read is `stale`, the refresh builds a new session, and the selection is cleared with the same notice; a write that races the change is refused as `stale` and writes nothing ([ADR 0029](../adr/0029-range-selection-keeps-its-session-alive.md)). If the read made when the ranges appear is already `stale`, the session was gone before the selection (it expired after five idle minutes, or a change landed just before), so the ranges were never usable: they are dropped at once and the dock says "The selection expired before it could be used" (`bulk.panel.selectionExpiredDescription`). A refresh that fails (the query is left without a session) drops ranges with the same expired notice. A failed page read keeps the session and the ranges. Turning selection mode off clears the selection and the anchor. A new query epoch clears the anchor and cancels a pending range read; a new library identity clears the selection.

In bulk mode, an ordinary click toggles only the clicked tile: an unselected tile is added, and a selected tile is removed while other selected IDs are preserved. Ctrl/Cmd-click does the same. Both set the global-index anchor. Shift-click replaces the selection with the inclusive range from the anchor; Ctrl/Cmd+Shift adds that range. Shift does not move an existing anchor. Without an anchor, Shift-click adds the tile and sets the anchor. Ctrl/Cmd+A in bulk mode selects every result of the query as one range, except while focus is in a text field or a modal layer is above the gallery. A click inside a range toggles the ID in `excluded`; outside it, in `included`. Adding a range re-selects excluded IDs it covers and absorbs included IDs whose position it covers; IDs kept from an earlier query (position unknown) are located with one ID-range read of the new range when that range is large.

A long press on a tile in bulk mode (held 500 ms without Ctrl, Shift, Alt or Meta and without moving 5 px) opens that asset in the lightbox; the selection, anchor and bulk mode stay unchanged and the release click is swallowed. Clicking gallery gaps, padding, or unused space below tiles preserves selection and the anchor. Toolbar, bulk dock, scrollbar, and interactive controls do not clear selection. Escape clears the selection and anchor, cancels any rectangle or pending selection read, and keeps bulk mode on; an open modal layer gets Escape first. When at least one item is selected, the dock shows the selected count as a button with a close mark, which runs the same clear.

A rectangle starts only after the primary button has been held for at least 150 ms and the pointer has moved at least five pixels from a tile or empty gallery space. Releasing sooner is an ordinary click; holding still does not start a rectangle. Tiles with any positive-area overlap are drawn selected as the rectangle grows or shrinks in any direction. A rectangle replaces the selection, or adds to it when Ctrl/Cmd was held at the press. Geometry uses global indices, independent of drawn tiles and cached pages. The rectangle is clipped to the part of the gallery viewport below the floating header, and holding the pointer near the header's bottom edge or the viewport's bottom scrolls the gallery. The click after a rectangle is swallowed. On release the ranges are merged; small ones are resolved with one binary read of their envelope (at most one selection read in flight) and committed once, large ones are committed as ranges at once. The anchor is cleared. Bulk writes are disabled while a gesture or range read is pending. A failed or incomplete read keeps the previous selection and shows the gallery's error banner, whose Retry repeats the full read with the original additive or replacing mode.

The gallery lays out logical offsets itself ([ADR 0042](../adr/0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md)), so rectangles, edge scrolling and Shift ranges work in global indices at any depth of a million results.

### Selection model

In `media_tagger_client::gallery::selection`, `Selection` is a state machine in the convention of the client crate: `SelectionInput` in,
`SelectionEffect` out. It holds the ranges of one query session, the `excluded` and `included` ID
maps (in the order the IDs were selected), the Shift anchor, the pending range read with the ranges
it resolves and their retry, the notice (`RangeCleared`, `RangeExpired`) and the error
(`SelectionError`), and exposes `is_selected(index, id)`, `count`, `ids`, `key`, `busy` and
`capture` with the `SelectionSpec`. The constants are `MATERIALIZE_LIMIT` (10,000) and
`SESSION_KEEPALIVE` (60 s).

- **Embedded in the runtime.** `AppRuntime` owns it next to the library (`RuntimeInput::Selection`,
  `AppRuntime::selection`), so it survives the settings page. It never calls
  the query model: a range read and the keepalive read are effects, which the runtime hands to the
  embedded query model in the same turn as `QueryInput::ReadIdRange` and
  `QueryInput::KeepSessionAlive` with a ticket from the selection's own range
  (`SELECTION_TICKET_BASE` and up; every other caller of ticketed query reads stays below it). The
  answers go back to the selection and never appear in `AppRuntime::take_query_events`.
- **Epochs.** The query state arrives as
  `SelectionInput::Sync(QuerySnapshot)` after every input the library took: the query epoch, the
  session, the total, the page-failure epoch and the identity epoch of the tag state. The runtime
  syncs before it passes on the answers that came with the same input, so a range read that a
  refresh overtook is forgotten, not shown as a failure. A new query epoch cancels the pending read,
  its retry and the anchor; another session drops ranges with `RangeCleared` and keeps IDs held
  directly (without publishing, so `key` stays); the same session keeps the ranges. A failed query
  (the failure epoch moves while the query has no session) drops ranges with `RangeExpired`; a
  failed page keeps them. A new identity epoch clears the selection.
- **Keepalive** ([ADR 0029](../adr/0029-range-selection-keeps-its-session-alive.md)). While ranges
  are held, the model asks for one read of their session at once and re-arms a 60 s timer effect
  (`RuntimeEffect::SelectionKeepAlive`, the only selection effect that reaches the runner), with
  one read in flight at most. `Stale` on the first read drops the ranges with `RangeExpired`; a
  later one is left to the query's own refresh.
- **Writes.** `SelectionCapture::spec_mutation` turns a captured range selection into
  `Mutation::MergeTagsInSelection`, `ToggleFavoritesInSelection` or `SetMediaGroupInSelection`,
  which the library model sends through the port's `apply_selection_mutation` on its library-wide
  turn. A `Stale` answer writes nothing and refreshes the query, whose new session clears the
  selection. It answers `None` while a gesture or a range read is pending and for a selection of
  IDs, which the bulk model writes through the ID commands.
- **Empty additions.** Adding no range at all to a selection that holds a range and an ID whose
  position is unknown (an additive rectangle over empty space) leaves the selection as it is.

### Selection gestures

In `gallery::selection_gesture` and `gallery::selection_geometry`, `SelectionGesture` is the state machine of
the press: the 150 ms hold and 5 px move before a rectangle, the rectangle from the pressed point
(which scrolls with the grid) to the pointer clamped to the viewport below the floating header, its tiles from global indexes
(`intersected_ranges`), edge scrolling per animation frame (`edge_scroll_speed`, at most 32 ms a
frame; frames are asked for only while the pointer is in an edge zone, so a rectangle held still
away from the edges draws nothing), the 500 ms long press that opens the pressed asset, and the one swallowed click after a
rectangle or a long press. The view (`views/gallery/selection.rs`) gives it pointer positions
relative to the part of the viewport below the floating header, the grid's place in it and times on the executor's clock, and runs its
effects: commands for the selection, `GalleryEvent::OpenAsset`, the long-press timer, scrolling
and frames.

- A press starts a gesture on the grid and the space around its tiles: not on the position bar or
  the timeline (their presses stop there), not on the banner's Retry button, not on the status
  footer and not in the empty state.
- Moves and the release are window-wide listeners registered in every frame. The release is taken
  in the capture phase, because GPUI fires the click of the tile under the pointer in the bubble
  phase of the same event and the gesture has to end first. A
  move without the button down ends a held gesture (the release happened outside the window), and
  so does the window losing its activation.
- The preview of a released rectangle stays until the model is no longer busy with its ranges.
- A change of selection mode or of the query epoch ends a held gesture; for a released one only
  the preview goes, since the model cancels its own read on both changes. A change of the grid's
  measures (columns, tile size, count, the error banner, the viewport's size) ends a held gesture
  and hides a released preview without touching the read or its retry.
- A gallery view that goes away (the settings page takes its place) takes its selection work with
  it, held or released: the press, a range read on its way
  and a failed range with its Retry are cancelled. The selection and the mode stay.
- While selection mode is on, the gallery view holds a layer of the window's layer stack that is
  not modal: Escape clears the selection and keeps the mode, unless a modal is above. Ctrl+A (and
  the platform key with A) is bound in the `Gallery` key context and selects every result only in
  selection mode and while that layer is the top one; a text field keeps its own Ctrl+A. As with
  the scroll keys, the binding is not reached while the focus is on the window's root.
- The bulk-actions toggle is in the tools row (`controls.bulkActions`, primary while on, its
  accessible name says what a click does). In selection mode the result ends 88 px above the
  viewport's bottom, the room the dock floats in. A selected tile has the 2 px primary ring over its
  hover edge and the check mark at its top left; a selected slot without a loaded asset has the
  ring only. Tiles under a rectangle are drawn selected while it is dragged; a rectangle with
  Ctrl held at the press keeps what was selected. The rectangle is a primary border with a 20%
  fill, clipped to the viewport below the floating header. The load error banner also shows for a selection range that
  could not be read, and its Retry repeats the failed pages and that range.

## Metadata coordination

`media_tagger_client::library` coordinates every metadata write without a GUI ([ADR 0001](../adr/0001-per-asset-metadata-write-queue.md), [ADR 0037](../adr/0037-gpui-client-backend-port-and-model-convention.md), [ADR 0041](../adr/0041-gpui-library-model-queued-writes-as-data.md)):

| File | Contents |
| --- | --- |
| `library_model.rs` | the model `Library` with `LibraryInput`, `LibraryEffect`, `LibraryEvent` and `LibraryRunner` |
| `mutations.rs` | `Mutation`, `TagEdit`, `WriteRequest`, `WriteReply`, `MetadataPatch`, `MetadataCommit` |
| `tag_state.rs` | `AssetTagState`: canonical tags, the per-asset write queue, identity epochs, tombstones, pins and at most 512 inactive records (`MAX_INACTIVE_RECORDS`) |
| `details.rs` | `DetailsCache`, at most 256 entries (`MAX_CACHED_DETAILS`) |
| `vocabulary.rs` | the model `KnownTags`, tag pages of 200 (`VOCABULARY_PAGE_SIZE`), then the categories |
| `tag_style.rs` | `TagStyle` (a tag's own colour, else its category's, else the theme's; a tag with its own background takes no text colour from its category) and the contrast helpers for readable text |
| `query_impact.rs` | whether a write refreshes the current query |
| `tags.rs` | `normalize_tags` and `is_valid_tag` on the core's `utils/tags.rs` |

`Library` is a state machine that owns the query model ([library query and gallery](library-query-and-gallery.md)), the tag state, the details cache and the known tags. It is embedded in the application runtime: the query's inputs travel as `RuntimeInput::Query` and pass through the library, every other input as `RuntimeInput::Library`, and `RuntimeInput::RefreshLibrary` refreshes the query and runs a pass over the known tags. Its users are the bulk dock, the lightbox and the settings operations.

- **Queue.** A write is admitted behind every earlier write on any of its assets, all assets linked at once, so overlapping bulk writes run in admission order and cannot deadlock. An idle write is sent in the same turn, a queued one when it reaches the head of every queue, and a failed one releases its place, so later writes still run. A second writer for the same asset waits instead of being rejected as busy. A write on several assets waits for all of them and is sent once, for all of them, never for a reduced subset. Favorite and group writes use the same queue, so a heart click while a tag save is pending runs after it. A write on a selection spec takes the library-wide turn: it waits for every earlier write, later writes wait for it, and it drops every cached tag list and detail when it starts and when it ends, because the affected IDs are unknown to the client.
- **Refusals.** Only maintenance, disposal, a deletion of the asset or an identity reset while the write waited refuse a write; none of them reaches the backend.
- **Writes are data.** `LibraryInput::Mutate { ticket, mutation }` is answered exactly once with `LibraryEvent::MutationSettled` (`MutationOutcome` with the backend's summary, or `MutationError::{Refused, TagsNotLoaded, Backend}`). Consumers hear of published values through `LibraryEvent::Committed(MetadataCommit)`. A reply is always applied, also after a reset or the disposal, because it releases the queue turn; it then publishes nothing.
- **Backend first.** Nothing is published when a write is sent. From the backend's answer, only the assets it acknowledges get their canonical values: the tag list (normalized), the cached details as they were read when the write *started* (so a queued write cannot reinsert a predecessor's stale snapshot), and the cached query rows (favorite, group key and order; never tags). A partial bulk answer therefore publishes the acknowledged IDs only and refreshes the query because assets went missing.
- **Tag edits.** `TagEdit::Replace` sends a complete list; `TagEdit::Change { add, remove }` is applied to the canonical tags when the write leaves the queue, so a queued edit merges onto the write before it instead of undoing it. `MutationOutcome::TagsSaved` carries the list that was sent.
- **Editing needs the complete tag list.** Gallery summaries have no tags. `Library::can_edit_tags` is true once a details read or a write published the asset's tags. Until then both forms of a tag edit are refused with `TagsNotLoaded` and nothing is sent; a summary-derived placeholder is never accepted as a complete tag base.
- **Refresh rules.** `query_impact.rs` decides the query refresh after a tag write under the filters applied when the write settles: only changed names that the include/exclude filters name, changed counts under an exact-count filter, or a full repair cause a refresh. The core widens the changed names by the meta-tags above them ([meta-tags in search](#meta-tags-in-search)), so a filter on a meta-tag refreshes after a write on one of its members without the client knowing the links; so canonical no-ops and unrelated edits keep cached pages, thumbnails and the scroll position. Removing a favorite refreshes a favorites-only query; a group write and a deletion always refresh. `vocabulary_changed` in the backend's answer drives the known tags.
- **Clocks.** A details read publishes only under the generation it captured: not after a write on the asset started or ended, a deletion (tombstone), an identity reset, or eviction of the record. Details belong to one query epoch and one cache generation.
- **Ticketed reads.** `LoadDetails` is answered with `LibraryEvent::DetailsLoaded`; readers of one asset share one backend call. A read overtaken by a new query epoch, a reset or the disposal is answered with nothing at that moment. `LibraryInput::Refresh` with a ticket is answered with `Refreshed` once the query's start and the vocabulary pass have ended, `WaitForIdle` with `Idle`. A deletion is answered after the query refresh and the vocabulary pass it started have ended; their failure does not fail it.
- **Known tags.** One pass at a time with complete pagination; a refresh during a pass joins it and makes the read start over; a failed later page publishes nothing and leaves the snapshot dirty, so the next accepted save retries even when its own `vocabulary_changed` is false; refresh failure never fails a successful save; and an unchanged result keeps the published list (the same `Arc`), so the suggestion index is not rebuilt. The pass reads the tag pages and then the categories, and a failed category read fails the pass like a failed page. A tag-definition write (`create_tag`, style, category, icon, meta-tags, the category writes) bumps no revision and may change no name, so its caller sends `VocabularyInput::RefreshAfterDefinitionWrite` (`RuntimeInput::definitions_changed()`), which always reads again, unlike `RefreshAfterMutation { vocabulary_changed: false }`.
- **Pins.** `PinTags` and `UnpinTags`, counted per asset, keep a record out of the inactive-record limit while an editor shows it.
- **Maintenance.** CSV import, database restore, clear-library and a tag rename (merge) or delete run inside the mutation barrier: `BeginMaintenance { ticket }` blocks new writes at once and drains every admitted write, queued or sent; `LibraryEvent::MaintenanceReady` (or `MaintenanceRejected` after disposal) grants the operation; `EndMaintenance { ticket, reset }` applies the reset before the barrier comes down, whether the operation succeeded or not, so reopened editors load canonical tags. `LibraryReset::Identity` starts a new identity epoch with empty queues, `Restored` also drops the query's rows and session (the known tags stay until the next refresh), and `Cleared` also empties the known tags and the gallery's range.
- **Tag rule.** One implementation: `tags.rs` calls the core's `utils/tags.rs` and drops a tag that breaks the rule from a list instead of failing it.

## Tag mutations

One tag cannot contain whitespace (including U+FEFF, which the core matches explicitly), comma, semicolon, or a control character. U+FEFF is trimmed at a tag's edges and splits CSV and legacy tag text. Tags already stored with U+FEFF by earlier versions are not migrated: backup restore still accepts them, CSV import (when it writes the asset's tags) and export, and multi-asset bulk tag merges by ID, split them on U+FEFF into separate tags before validating (other invalid characters still fail on writes that change tags). The tag editors never show a tag with an inner U+FEFF, because `normalize_tags` drops it from the canonical base (an edge U+FEFF is trimmed, the tag shows normally and is saved in the trimmed spelling), so the next single-asset replacement (a lightbox edit or a one-asset bulk edit, both through `set_asset_tags`) removes it. Rationale and rejected alternatives: [ADR 0033](../adr/0033-feff-is-tag-whitespace-in-rust-and-legacy-rows-are-split-on-read.md). A merge over a ranged selection (`apply_selection_mutation`) leaves legacy rows as stored. The editors, the search grammar, CSV and the core's use cases apply this rule; the core remains authoritative. The core normalizes again, validates the asset, replaces mappings when needed, repairs `tag_count`, canonicalizes legacy tag spelling, removes orphan rows, and conditionally bumps the library revision in the same transaction. After backend success the library model publishes the canonical response tags, patches the cached details and refreshes the known tags as best-effort secondary work ([metadata coordination](#metadata-coordination)).

With one bulk-selected asset, the dock pins the asset's tag record and reads its complete tag list through `get_asset_details` unless the library already knows it. Each chip removal or submitted tag is a `TagEdit::Change`, resolved on the canonical tags when the write leaves the queue, and is sent through `set_asset_tags` only while the complete base is known. A tag the asset already has is saved without a write. An invalid submitted tag keeps its draft and shows the shared tag-validation alert without sending anything. If a query refresh or a write discards the details read, the dock reads again, up to three attempts, before it shows the loading error. Loading and save failures are distinct: a loading failure leaves editing disabled and has a Retry, while a save failure keeps the draft and reports a persistence error.

**Categories in the dock** (plan "tags v2"). The dock's category switch under the tag field (`Dock::select_tag_category`) picks the category the field suggests from and creates new names in; `None` (shown as "No category", the default) suggests the tags without one. It is absent without categories, a segmented control for up to four (`CategorySwitch::for_count`, `SEGMENTED_CATEGORIES_MAX`) and a button with a list for more (a nonmodal layer: Escape and a press outside close it; at most ten rows, then it scrolls). The list is drawn deferred, so its tab stops come last in the window's tab order and Tab from the button would skip it: opening the list moves the focus onto the option of the chosen category, Tab and Shift+Tab walk the options, Enter or Space chooses and closing gives the focus back to what had it (`layers::release`). The E2E names are `control:bulk-category-switch` (the segmented control), `control:bulk-category-button` and `control:bulk-category-option-none|<id>`; the snapshot's `dock.tagCategory` is the chosen category. `BulkCommand::AddTag` carries the category; the write stays add-only. One asset gets a new name in the category in the write's own transaction (`Mutation::SaveTags` with `new_tags_category`, `set_asset_tags`). Several assets and a range selection get it created first by `create_tag` in the same queued write (`Mutation::MergeTags` and `MergeTagsInSelection` with `new_tags_category`; `WriteRequest::run`), because `merge_asset_tags_bulk` and `apply_selection_mutation` take no category: a name another tag has is left in its own category (`TAG_EXISTS` is not an error there), a merge that fails afterwards leaves the new tag defined and without media, and a creation marks the reply `vocabulary_changed`, so the known tags are read again; a merge that fails, answers `Stale` or is accepted by no asset still re-reads them (`WriteDone::defined_tags` sends `RefreshAfterDefinitionWrite`). An existing tag of another category is added as it is; the dock has no buckets to refuse it from. A category that disappears from the vocabulary puts the switch back on "No category".

With multiple selected assets, the dock is add-only. Every submitted nonempty trimmed, lowercased tag is sent at once through `merge_asset_tags_bulk`; the core keeps existing tags and merges the new value into every existing target without duplicates. Tags added during the current selection are shown as non-removable confirmation chips. A range selection sends the tag once with its spec (`apply_selection_mutation`, `Mutation::MergeTagsInSelection`): the core resolves the spec on the session vector and, inside one IMMEDIATE transaction, first checks that the session's dependency revision is unchanged. A changed or missing session returns `stale`, nothing is written, the dock shows the save error and the query refreshes (which clears the range selection with its notice). The spec merge is set-based (one insert per tag over a temporary ID table, exact `tag_count` recount for assets that gained a tag); it does not canonicalize legacy tag rows the way the per-asset merge does.

A multi-asset result that processed no asset is not shown as success: the draft is kept and the library refreshes so stale selections can be pruned. Partial results publish only the acknowledged IDs, keep success for the durable processed subset, and also refresh the library. `updated_assets == 0` remains a valid no-op success when at least one asset was processed. After a dock tag submission settles, the tag field regains focus one frame later (unless the selection changed) so another tag can be entered at once; success clears the draft, while a rejection keeps it for correction or retry, patches nothing and shows an inline error.

## Tag definitions on the port

Tags v2 gives a tag a definition: a category, colours, an icon and meta-tags ([ADR 0076](../adr/0076-tag-definitions-schema-version-4-and-the-orphan-rule.md) for the schema, [ADR 0077](../adr/0077-tag-definitions-on-the-backend-port.md) for the port, storage rules in [database](database.md#reads-and-writes-of-definitions)). The `Backend` port carries it in these methods; their use cases are `usecases/tags.rs` of the core, and a refusal carries one of the `i18n:tags.errors.*` texts of `media_tagger_core::models::tag_errors`, which a model may match on.

| Method | What it does |
| --- | --- |
| `list_tags` | Pages of `TagInfo` (`id`, `name`, `category_id`, `text_color`, `bg_color` as `0xRRGGBBAA`, `icon_version`, `has_links`), paged and filtered as above. |
| `list_tag_definitions(query, category, offset, limit)` | Rows of the tags page: `TagInfo`, media count, meta-tag count; `TagCategoryFilter::All`, `Uncategorized` or `Category(id)`; ordered by name, 1–200 per page. |
| `get_tag_definition(tag_id)` | One such row (its media count is what a delete confirmation shows), or `None`. |
| `get_tag_links(tag_id)` | The tag's direct meta-tags and the tags that have it as meta-tag (`TagLinks`). |
| `create_tag(name, category_id)` | A defined tag; the tag rule applies; a taken name is `TAG_EXISTS`. |
| `update_tag_style`, `set_tag_category` | Both colours at once; the category (`None`: none). |
| `set_tag_icon(tag_id, path)`, `clear_tag_icon` | The icon made by the core from a PNG, JPEG, WebP or GIF file (a new `icon_version`); refusals `ICON_FILE_TOO_LARGE`, `ICON_TOO_MANY_PIXELS`, `ICON_UNREADABLE`. |
| `get_tag_icons(tag_ids)` | The PNG bytes and versions of at most `MAX_TAG_ICON_BATCH` (256) tags in one call; tags without an icon are left out. |
| `set_tag_meta_tags(tag_id, names)` | Replaces the meta-tags (new names become defined tags); `SELF_LINK` and `LINK_CYCLE` refuse the whole write; a changed set bumps the library revision. |
| `list_tag_categories`, `create_tag_category`, `update_tag_category`, `delete_tag_category`, `move_tag_category` | Categories in field order with dense positions; a deleted category's tags stay, uncategorized. |
| `find_tag_definition(name)` | The row of the tag that has the name (tag rule, any case), or `None`: the target a rename would merge into. A name the rule refuses is an error. |
| `rename_tag(tag_id, new_name)` | Renames, or merges into the tag that has the name (`RenameTagSummary::merged`, the surviving tag, the assets that carried it). Takes the scan lock and the exclusive thumbnail lock first. |
| `delete_tag(tag_id)` | Removes the tag from every asset and deletes its definition. Locks as `rename_tag` does. |
| `set_asset_tags(asset_id, tags, new_tags_category)` | As before; a tag the write creates is put in `new_tags_category` in the same transaction. Every current caller passes `None`. |

Definition writes (create, colours, category, icon, meta-tags, categories) are ordinary interactive writes on the user write connection. `rename_tag` and `delete_tag` rewrite assignments across the library in one transaction, like CSV import; the core runs them after a running scan and the thumbnail sections (scan lock, then the exclusive thumbnail lock), and the client runs them as settings operations inside the library's mutation barrier ([settings operations](settings-operations.md#tag-rename-merge-and-delete)). Each method has its `FakeBackend` handler and a port test in `backend/core_tests.rs`. The settings' tags page (`settings::tags::TagsPage`, [ADR 0080](../adr/0080-the-tags-page-in-the-settings.md), [settings operations](settings-operations.md#tags-page)) calls the definition methods: it lists and filters every tag, edits categories, and edits one tag's category, colours, icon and meta-tags, one write at a time, publishing each canonical answer and reading the known tags again after it; after a meta-tag write it refreshes the query when the applied filter names tags. Its modal renames (merging after a confirmation that names both tags and their media counts) and deletes (after a confirmation with the media count) through the settings runner; afterwards the editors, the details cache and the known tags are read again (`LibraryReset::Identity`), and a search whose applied filter includes or excludes the old name is cleared with the notice `search.notices.tagRemoved` (`Search::clear_removed_tag`; the media kind and favourites stay, a draft that names it loses its text).

## Favorites and media groups

A single favorite toggle is backend-first: it sends the inverse of the asset's current flag, then patches the cached row and details. Removing a favorite while the applied query is favorites-only also refreshes the library so the item disappears. Other favorite changes rely on the local patch. They advance the library revision while preserving sessions without a favorites dependency. Refresh decisions use the query applied when the write settles.

The bulk dock's input row has a heart toggle. It operates on the complete selected-ID set, including rows evicted from the page cache (`toggle_assets_favorite_bulk`). In one transaction, the core reads the existing selected rows: if all are favorites it removes them from favorites; otherwise it favorites them all. Missing IDs are skipped and left out of the processed IDs; the dock unselects them before the query refreshes. An empty processed set does not bump the revision. The button is disabled for an empty selection and during the write. It is filled only when every selected ID has a loaded summary and every summary is a favorite; mixed or incompletely loaded selections use an outline and a generic toggle label. A range selection toggles through the spec (`ToggleFavoritesInSelection`) with the same rule. Success keeps the selection and refreshes a favorites-only query after either direction, so favoriting selected items outside its loaded results makes them appear again. Rejection keeps the selection and shows an inline error. A selection change during a write does not change its captured targets, and its feedback is not shown against a different selection.

A media group consists of a nullable display key and nullable numeric order:

- Single editing (the lightbox) trims the key and maps blank to `null`. An empty order becomes `null`; a nonempty one accepts only digits representing a positive safe integer (`parse_media_group_order`). Leading zeros are accepted. Signs, zero, decimals, exponent notation, whitespace, and unsafe integers are rejected without stripping characters. Invalid drafts remain visible but disable Apply until corrected or cleared. This editor restriction does not change stored values or the backend's numeric contract. The core trims the key again and maps blank to `null`; a non-finite order becomes `null`.
- The bulk dock pre-fills a shared group key case-insensitively (`derive_bulk_group_selection_state`, once every summary is loaded; a key the user typed meanwhile stays). Items from one group start in numeric group order; ungrouped or conflicting selections start in selected-ID insertion order, independent of the page cache, and conflicts leave the key blank with a warning. Ordering belongs to a media group, so the inline order grid and **Sort in larger view** are shown only for multiple selected items with a nonblank key draft. Apply with a key assigns one-based orders `1..N` (`Mutation::SetMediaGroups`); one asset that stays in its group keeps its order. Blank Apply clears both key and order for every selected item.
- A range selection groups through the spec (`SetMediaGroupInSelection`): orders `1..N` follow gallery order, then the IDs selected outside the ranges; a blank key clears key and order. Grouping reorders the gallery, so the next write on the same spec is refused as stale and the range selection is cleared.
- The bulk command (`set_assets_media_group_bulk`) skips missing assets, replaces both key and order for every existing target in one transaction, and bumps the revision only if a row changed. It returns processed IDs, processed/updated counts, and the normalized key. The client publishes acknowledged IDs only and reports partial results.

Both single and bulk group writes wait for backend success before anything is patched. A bulk failure keeps the dock's draft and shows an inline error; success keeps the dock and selection open with the saved state. In the lightbox, favorite and group controls are disabled while their own write is pending and show failures; a favorite or group write behind a pending tag save queues instead of failing. Group filtering in the core is an exact match on the trimmed lowercase key, while the stored display spelling is kept. Media-group membership affects adjacency and global ordering as detailed in [database](database.md) and [library query and gallery](library-query-and-gallery.md).

Revision behavior for tag, favorite, and group writes is defined in [database persistence](database.md#library-revision-and-query-sessions). Favorite and single-group setters bump even for a missing ID or a no-op, in the same transaction as the update. Tag replacement rejects missing IDs and bumps only for a change or invariant repair.

## Bulk dock and group order

The bulk dock applies the rules of [tag mutations](#tag-mutations) and [favorites and media groups](#favorites-and-media-groups) to the selection ([ADR 0035](../adr/0035-bulk-actions-floating-dock.md), [ADR 0044](../adr/0044-gpui-bulk-model-reads-its-neighbours-and-the-dock-state-belongs-to-the-view.md)). The code lives in `media_tagger_client::bulk`, the views in `media_tagger_gpui::views::bulk_dock`.

| File (`src-gpui/crates/media_tagger_client/src/bulk/`) | Contents |
| --- | --- |
| `tag_merge.rs` | `normalize_bulk_tag`, `normalize_bulk_tag_list`, `merge_tag_lists` |
| `group_order.rs` | `normalize_group_key`, `unique_ordered_asset_ids`, `build_bulk_media_group_assignments`, `derive_bulk_group_selection_state`, `reorder_asset_ids_by_drop`, `parse_media_group_order` |
| `selected_summaries.rs` | `SelectedSummaries` |
| `model.rs` | `Bulk` with `BulkCommand`, `BulkInput`, `BulkEffect`, `BulkEvent` and the read view `BulkView` |
| `dock.rs` | `Dock` with `DockEffect`: the dock's own state and the larger order view |
| `board.rs` | `BoardLayout`, `BoardDrag`: the grid and the drag of the order board |
| `layout.rs` | the dock's measures |

- **Model in the runtime.** `Bulk` is embedded in `AppRuntime` next to the library and the
  selection (`RuntimeInput::Bulk`, `AppRuntime::bulk`), so its drafts survive the settings page.
  It reads both neighbours as they are, through the `BulkEnv` the runtime lends it with every
  input, and changes neither: a write is `LibraryInput::Mutate`, a tag read
  `LibraryInput::LoadDetails`, the pin of the single asset `PinTags`/`UnpinTags`, a pruned ID
  `SelectionInput::Remove`, all applied by the runtime in the same turn. After every input of any
  model the runtime sends `BulkInput::Sync`, which brings the model up to date with its neighbours, and
  hands the model the library's answers to its own tickets (`BULK_TICKET_BASE`, 2^61, up to the
  selection's 2^62) and every `MetadataCommit`. The lightbox model's tickets are the range below it, 2^60 up to
  2^61 ([lightbox](lightbox.md)). Every other library answer stays
  for `AppRuntime::take_library_events`; a new reader of ticketed library commands keeps its
  tickets below 2^60.
- **Selected summaries.** For a selection of IDs the model keeps the summaries of exactly the
  selected assets: from the query's cached rows when the selection changes, else from
  `get_asset_summaries_by_ids` in batches of 256 with at most four reads on the executor
  (`RuntimeEffect::BulkSummaries`). An answer of a replaced selection or another identity epoch
  is dropped; an asset the backend did not return, a failed read and a deleted asset mark the
  selection as failed until Retry. What a write published since is laid over an older answer.
  A range selection is never materialized: no summaries, no order board.
- **Drafts.** A new selection key or identity epoch empties the group draft, the feedback and
  the added-tags list. Once every summary is there, the group key and the order are derived
  once per selection (`derive_bulk_group_selection_state`); a key the user typed meanwhile
  stays.
- **Tags.** One asset held by ID: its tag record is pinned, its complete tag list is read
  (up to three attempts when a write or a query refresh discarded the read; an unchanged read
  that published nothing is a failure with Retry). The library answers a discarded read the
  moment the query epoch changes, at the start of a refresh and again at its end, so the next
  attempt waits for the refresh on its way and then for the writes (`waitForIdle`): the refresh
  costs one attempt. An edit is
  `Mutation::SaveTags` with `TagEdit::Change`, resolved on the canonical list at the head of
  the asset's queue. A tag the asset already has is saved without a write. Several assets:
  `Mutation::MergeTags`, add-only. A range: `MergeTagsInSelection` through
  `SelectionCapture::spec_mutation`, where `Stale` counts as failed.
- **Partial answers.** The library publishes canonical values only for the assets the backend
  acknowledged. The model keeps the counts (`partial_result`: processed of requested), adds the
  tag to the added-tags list when at least one asset took it, and reports a merge that reached
  none as failed. A favorite toggle unselects the IDs the backend did not acknowledge. A group
  write that reached fewer assets answers `GroupSaveResult::Partial`.
- **Obsolete answers.** Every write remembers the selection key and the identity epoch it was
  started for. Feedback (failure flags, counts, the saved order and key) is applied only while
  both are current; the answer to the dock says `saved` only while the identity is.
- **Groups.** `Mutation::SetMediaGroups` with orders 1..n in the model's order, or in the
  explicit order of a board, which must name exactly the selected IDs once each (else
  `Ignored`, nothing sent). One asset that stays in its group keeps its order. An empty key
  clears the groups. A range is grouped in gallery order through its spec and takes no explicit
  order.
- **Dock state.** `Dock` belongs to the view and goes with the gallery view: the tab (back to Tags when the selection becomes empty; a tab picked
  while a notice keeps the dock open with nothing selected stays), the tag draft with
  its validation message, the focus that returns to the tag field one frame after a save unless
  the selection changed, the inline order draft (restarted for every selection, key and saved
  order) and the larger view with its own draft. Apply sends the inline order only when it
  differs from the model's. The larger view starts from the inline draft, closes when everything
  was saved and keeps its draft after a failed or partial save; it closes without saving when
  the selection or the key changes, and the answer to a save of an earlier opening is not its
  own. While it is open the inline board is not drawn. Request ids are unique in the process,
  so a dock made after a visit to the settings page never takes an older dock's answer.
- **Generated key.** "Generate UUID" writes a version 4 UUID into the group draft
  (`dock::uuid_v4` over `dock::random_bits`: the standard library's randomly seeded hasher
  over the time and a counter). It is a key nobody else chose, not a secret.
- **View.** `BulkDock` is made by the gallery view while selection mode is on and floats at the
  bottom centre of its viewport, 16 pixels above the edge: a 100-pixel chip without a
  selection, else up to 760 pixels wide, and on the group tab `min(72 %, 680px)` of the
  viewport tall. A press or the wheel on it never reaches the grid, and with the focus inside
  it the gallery's scroll keys do nothing. A press on a part of the dock that takes no focus
  (blank space, a text, a disabled button) takes the focus out of the dock's field and gives
  it to the gallery's grid, so the gallery's scroll keys and Ctrl+A act again. The window's root would not do, since it is outside the `Gallery` key context. The
  tablist has one tab stop, the selected tab;
  Left and Right wrap, Home and End jump, and the focus follows (key context `BulkDockTab`).
  The key row of the group tab is a grid: the field, a 40-pixel track with the
  36-pixel "Generate UUID" button at its start, and Apply, 8 pixels apart
  (`layout::group::KEY_BUTTON_TRACK`). Escape in the tag field closes its suggestion list
  while that shows items; any other Escape in the tag field or the group key field reaches the
  gallery's selection layer, which clears the selection and keeps selection mode on.
- **Order board.** `BoardLayout` is the grid of the order board: as many columns as fit
  tiles of at least 150 pixels inline and 280 in the larger view, rows of the preview height
  plus 56 pixels, and only the rows that reach into the list plus two on each side are drawn.
  A press on a tile that moves 5 pixels becomes a drag (`BoardDrag`); the drop lands on the
  tile under the pointer or the nearest drawn one, the insertion line lies after a later
  target and before an earlier one, and the list scrolls up to 18 pixels a frame while the
  pointer is within 56 pixels of its top or bottom edge. Moves and the release are window-wide
  listeners, the release in the capture phase; a move without the button, a locked board or a
  window that lost its activation ends the press. The arrow keys on a grip (key context
  `GroupOrderHandle`) move the tile one place sideways or one row up or down and scroll its row
  into view. A grip's focus handle is kept by asset ID, so the focus stays on the grip while
  its tile moves. The board's thumbnails are asked for next to the grid's
  (`Thumbnails::sync_board`) and only for the drawn tiles.
- **Scrollbars.** The expanded dock (when the window is too low for it) and both order
  boards show the
  [overlay scrollbar](../frontend/gpui-architecture.md);
  the strip of a board's bar takes no press, so a tile is not grabbed there.
- **Tooltips.** The heart shows its name, the counter `bulk.dock.clearSelectionAria` with
  the count, the UUID button `bulk.groupModal.generateUuid`, a tile of an order board its
  whole file name, and the line below the larger view's title the whole group key.
- **Missing.** A move is not announced to assistive technology (the key `bulk.orderModal.moved`
  is unused), and an order tile uses the grid's tile loader rather than a dedicated small spinner.

## Known limitations

- Backend ordering and the collator-like fallback ordering of the tag list can differ.
- Quoted literals protect reserved-looking tag names and leading minus signs. They do not permit whitespace or CSV delimiters inside stored tags.
- Tag-list selection is always a new expression. Opening it does not show or preserve the current include/exclude choices, and applying it discards any existing normal or meta-filter search text.
- Selected IDs survive page eviction and filter changes. Range selections larger than 10,000 positions are tied to their query session and are cleared, with a notice, when the session changes, when it was already gone when they were made, or when a refresh fails. A new query drops the Shift anchor rather than guessing its new position.
- A spec write holds the SQLite write lock for its whole duration: about 2–3 s per 1,000,000 assets for tags or favorites, and about 4 s for a group write that changes all of them (about 1 s for a tenth; release build, [ADR 0026](../adr/0026-set-based-ranged-group-write-with-index-rebuild.md)). Background writers wait within their busy timeout. Group submission of an ID selection waits for all required summaries; tag and favorite targets remain the complete selected-ID set.
- Local patches alone do not rebuild session membership or order. The query restarts after group writes and tag changes touching applied include/exclude filters; favorite removal restarts a favorites-only query. Exact tag-count filters also restart after changed tags; see [gallery invalidation](library-query-and-gallery.md#refresh-and-invalidation-paths).
- Gallery summaries have no tag field. Only complete details or canonical mutation responses can establish an authoritative tag base.
- Metadata mutation and revision commit together in the core. Client patches and secondary refreshes remain separate and can fail after a durable write.
- Single tag replacement rejects missing IDs. Bulk tag merge skips missing IDs, returns processed IDs and canonical tags, and triggers a library refresh when processed IDs differ from the submission. Favorite and media-group setters keep their missing-ID behavior described above.
- Bulk grouping can clear both group key and order by applying a blank key. Single editing can clear a key and may keep a non-null order beside it; neither the client nor the database enforces that key and order are both null or both non-null. Differently cased stored group keys match one group search but can form separate ordering buckets; see [database](database.md).

## Safe change checklist

1. Keep the parser (`media_tagger_client::search`), validation messages, autocomplete meta-token suppression, the client's filter types, the core's `AssetMetaFilterInput`, and SQL semantics synchronized. A change at the boundary changes the `Backend` port and its core adapter ([system overview](../architecture/system-overview.md#the-backend-port-and-the-model-convention)).
2. Preserve the draft/applied split. Test initial refresh, changed filters, exact-repeat refresh, invalid-submit non-refresh, clear-at-default refresh, media/favorite immediate apply, and semantically equal spellings.
3. When changing quoting or escaping, keep one tokenizer (`search::tokens`) for parsing, caret replacement, used-tag detection, tag-list serialization, and tag editors. Preserve rejection of whitespace and add round trips for leading `-`, reserved prefixes, `%`, `_`, `|`, Unicode case, and duplicate tags.
4. Keep autocomplete limits, the matcher's threshold and scoring, caret placement, negative-prefix preservation, keyboard wrapping, blur/Escape behavior, and the different auto-select policies explicit and covered by tests.
5. Preserve complete known-tag pagination in backend-sized pages and its request-generation guard. Test more than 200 tags, request races, query changes, failed later pages, duplicate page boundaries, and fallback ordering.
6. Preserve the tag-list single/double-click arbiter when changing event handling. Test a waiting click followed by Apply, different-tag clicks within 220 ms, every include/exclude transition, closing, and deterministic full search replacement.
7. Treat bulk selection indices as global indices of the query session. Test plain, Ctrl/Cmd, Shift, Ctrl/Cmd+Shift, rectangles, filter refresh, page eviction, sparse pages, and selections larger than the page cache.
8. Normalize tags and IDs on both sides of the `Backend` port. For replacement and merge, test blank/case duplicates, stable order, missing IDs, orphan cleanup, `tag_count`, transactional rollback, summary counts, local patches, and known-tag refresh failure.
9. For favorite or group changes, decide whether the visible query must refresh immediately. Test favorites-only removal, exact normalized group search, blank/finite order handling, one-based bulk order, overwrite behavior, missing IDs, no-ops, and group reordering across page boundaries.
10. Keep mutation and revision behavior aligned with [database](database.md) and query invalidation aligned with [library query and gallery](library-query-and-gallery.md). Add an explicit user-visible error/retry policy before changing backend-first sequencing.
11. Choose checks from [the test-level matrix](../development/testing.md#choosing-the-test-level). For pagination or selection changes, exercise more than 200 tags and more assets than the page cache holds.

### Relevant existing tests

What each target proves is listed in [testing](../development/testing.md#gpui-workspace).

- Client crate (`media_tagger_client`): the integration binary `tests/client/` (`search_ported.rs`, `tag_list_core.rs`, `text_editor.rs`, `bulk_ported.rs`, `bulk_core.rs`, `selection_core.rs` and `gallery_selection.rs`); the unit tests of `search/` (grammar, tokens, chips, the search model, matcher, suggestion client, combobox, tag list), `bulk/`, `gallery/selection/tests.rs`, `gallery/selection_geometry.rs` and `gallery/selection_gesture.rs` (including the million-result cases), the `selection` cases of `runtime/tests.rs`, and `library/` (`tag_state/tests.rs`, `vocabulary/tests.rs`, `library_model/tests.rs`, `mutations.rs`, `tags.rs`) on `FakeBackend` and `ManualExecutor` with replies run in a chosen order, plus one case on `ThreadExecutor` against the real core through `TempCore`.
- Adapter (`media_tagger_gpui`): the window tests `tests/views/search_window.rs`, `search_ported.rs`, `tag_editor_window.rs` and `tag_chip_window.rs` (the shared chip and the icon cache), and `tests/gallery/tag_list_window.rs` (also the sections: headers and their order, no header without categories, choosing and Apply across sections, Tab over the headers, a filter that hides empty sections, the view kept in place while tags load above it), `bulk_dock_window.rs`, `bulk_dock_ported.rs` and `gallery_selection.rs` (including `ctrl_a_selects_a_million_results_without_reading_their_ids`).
- Core (`media_tagger_core`): the unit tests of `src/utils/tags.rs` and `src/db.rs` cover normalization, merge order, tag listing/search, exact filters, tag replacement, orphan cleanup, favorites, group mutations, and grouped ordering. `tests/core/backend_integration.rs` covers file-backed tag query/merge and bulk group replacement; `tests/core/backend_e2e.rs` covers combined CSV/tag/group workflows.
- The real window: the specs `library-edits` (favorites, tags in the lightbox and the dock, search and filters, read back from `media.db`), `tags-v2` (a search for a meta-tag finds its members' media and its exclusion hides them, the lightbox's field for each category and its refusal of another category's tag, Next and Previous after the open medium left the results, the dock's category switch and its list with Tab) and `groups` (group key, board order, clear) of `bun run test:e2e:gpui`, and `selection` for selection mode with the real pointer ([testing](../development/testing.md#gpui-window-driver-and-session-test)).
