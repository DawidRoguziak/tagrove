# 0072: The search field's chips are a view of the draft

- Status: Accepted
- Date: 2026-12-04
- Areas: search, GPUI interface
- Related: [search-tags-and-media-groups.md](../subsystems/search-tags-and-media-groups.md), [plan new-design-v2](../plans/new-design-v2/README.md) (D14–D16), [ADR 0070](0070-gpui-floating-header-and-rounded-window.md)

## Context

Design v2 shows the tokens of a search as chips in the search capsule: a pill per tag, excluded tags in the error container's colours, a × on each. Until now the field was one text input showing the whole draft. The search keeps a draft separate from the applied filters, and only a submit applies the draft (`.claude/rules/search-tags.md`). The draft's grammar is subtle: tokens split on JavaScript's whitespace, quotes make literals with `\"` and `\\` escapes, `tags`, `tags:N` and `gN:` are operators that must stand alone, and an anchored `gN:` takes the rest of the input, spaces included. Everything else that writes the draft writes text: the tag list's Apply, the scenarios, Clear, and the state probe reports it as text. The suggestion session (`search::Combobox`) works on byte offsets of that text.

## Options considered

1. **Chips as state of their own** (a list of tokens plus the text being typed). The view is simple, but there are two sources of truth: every writer of the draft would parse into tokens, the submit would serialize them back, and quoting, escapes and the `gN:` rule would have to round-trip exactly. Rejected.
2. **A × that only edits the draft.** Consistent with "only a submit applies", but removing a filter is the common one-click action, and the user confirmed that it should search at once (D15). Rejected.
3. **Chips as a view of the draft's text, with a × that edits the draft and submits through the one submit.** Chosen.
4. **Chips that wrap, or a chip row that scrolls with a scrollbar.** Wrapping changes the island's height, which the grid's covered band depends on (ADR 0070); a scroller needs the overlay scrollbar every scroller has (ADR 0049), too large for an 18 pixel row. Rejected for a box that clips at its start and shows the last chips.

## Decision

- `search::chips::split_draft` splits the draft into chips and the input's text. A chip is a token followed by whitespace, read with `read_tag_token`; its label is the token as written and its kind `Tag`, `NegatedTag` or `Operator`. A quoted token that is not a finished literal ends the chips. A draft the anchored `gN:` rule consumes is one operator chip once it ends in whitespace. The input's text starts after the whitespace that follows the last chip.
- The draft in `search::Search` stays the only state. `SearchCommand::RemoveChip(i)` removes the token and the whitespace after it, keeping every other byte, and submits through the submit every command uses (one query, the same validation). `SearchCommand::UnchipLast` makes the last chip the input's text again, without a submit, only while the input is empty.
- `views::search::SearchBar` draws `[magnifier][chips][input][Ctrl K][clear][Search]` on one line. The suggestion session keeps working on the whole draft (the chips' tags count as used, the `gN:` rule sees the whole input); the view moves its offsets by where the input's text starts, and the list hangs below the input, at least 240 pixels wide. A tag picked for the last token is followed by a space (`ComboboxConfig::chip_on_pick`, set for the search field only), so it becomes a chip; nothing is submitted.
- Keys and pointer: Backspace in the empty input pulls the last chip back; a press on a chip only focuses the input; arrows never leave the input; Enter, Escape, Ctrl+K and the syntax hint are unchanged.
- Looks (D16): `search::layout::chip`. The × is a 14 pixel button named `search.removeToken` with the token, without a tooltip of its own (`TOOLTIP_SITES` is unchanged); the window driver names it `button:search.removeToken.<n>`.

## Consequences

- The draft, the probe's `search.text`, the tag list's Apply and the scenarios are unchanged text; only the view and two commands are new. `search/chips/tests.rs` and the model's tests pin the split, the byte-exact removal and the pull-back; `tests/views/search_window.rs` pins the window behaviour.
- When a token becomes a chip, the input's text is replaced and its undo history dropped; Backspace is the way back. Ctrl+A selects only the input, so the window driver's specs empty the field with Ctrl+A and BackSpace until the draft is empty.
- Chips that do not fit are cut at their start; the first ones are reached by removing or pulling back the later ones.
