---
name: verify-mediatagger
description: Launch and control the real Tagrove GPUI E2E build on a private Xvfb display using disposable seeded media (cargo xtask gpui:control). Use for clicks, typing, keys, screenshots, the state probe and logs, to see a UI change working.
---

# Verify Tagrove

Read [the feature map](features/README.md) before driving the app. This controls the real GPUI
E2E build (`com.example.mediatagger.gpui.e2e`) with SQLite, the real core and native media
decoding on a private Xvfb display. The owning documentation is `docs/development/testing.md`,
"GPUI window driver and session test"; it wins over this skill.

## Before you start

- Run from the repository root on Linux. Required tools: the Rust toolchain and the GPUI build
  dependencies, Xvfb, `xauth`, `xprop`, ImageMagick (`import`, `magick`), ffmpeg and `xdotool`.
  `start` checks each one before it builds and installs nothing.
- One display-bound session per checkout. Do not start while `artifacts/gpui-control/active.lock`
  exists, never delete a lock you did not create, and never kill processes by name.
- Media are synthetic seeds in a temporary directory; never point the session at personal folders.

## Launch

```sh
cargo xtask gpui:control start [--scenario <id>]
```

`--scenario kit` starts on the board of every shared control (both modes, a palette switcher at
the top left) instead of a catalogue scenario. In Claude Code, run it with `run_in_background: true`; `start` is the daemon of the session and stays alive for the whole
session (the first `cargo xtask` also compiles xtask). Wait for the `READY {json}` line (use Monitor on the output instead of sleeping). It names
the session ID, the window title and the private display. Every later command is a separate call
with the literal session ID.

## Drive

```sh
cargo xtask gpui:control click <session> <x> <y>      # window pixels; the window fills 1440x900
cargo xtask gpui:control keys <session> Control a      # one chord; X keysym names or aliases
cargo xtask gpui:control type <session> "cat"          # printable ASCII
cargo xtask gpui:control wheel <session> 700 400 3     # positive turns down
cargo xtask gpui:control drag <session> x1 y1 x2 y2
cargo xtask gpui:control probe <session>               # {idle, busy, snapshot}
cargo xtask gpui:control wait <session> library.results 7  # wait for a fact of the snapshot
cargo xtask gpui:control screenshot <session>          # prints the PNG path; open it with Read
cargo xtask gpui:control logs <session>
cargo xtask gpui:control db <session> "select count(*) n from assets"   # only after halt, see below
cargo xtask gpui:control scenario <session> <id>       # restart the app in another scenario state
cargo xtask gpui:control stop <session>                # always stop what you started
```

Aim at named targets instead of pixels with `@name` (`click <session> @search-field`, `drag <session> @tile:0 @tile:5`);
`locate <session> <name>` prints where a target is drawn. The names are the allowlist of
`testing.md`, "Named targets" (`tile:<n>`, `search-field`, `settings-button`, `bulk-toggle`,
`button:<i18n-key>`, `field:<id>`, `control:<id>`, `timeline-rail`, ...).

The search field draws each token followed by a space as a chip before its input (ADR 0072):
`type <session> "cat -dog "` gives two chips and an empty input (`search.text` is the whole
draft), `click <session> @button:search.removeToken.<n>` removes chip `n` and searches at once,
and `keys <session> BackSpace` in the empty input pulls the last chip back as text. Ctrl+A selects
only the input, so emptying the field takes Ctrl+A and BackSpace until `search.text` is `""`.

The settings show one page at a time and reopen on the page shown last (ADR 0075): click the
page's link (`@settings-nav:<id>`) before a control of that page; `settings.section` of the
snapshot names the page shown.

```sh
cargo xtask gpui:control click <session> @settings-button
cargo xtask gpui:control click <session> @settings-nav:scan
cargo xtask gpui:control click <session> @button:settings.scan.chooseFolder
cargo xtask gpui:control dialog <session> media/extra     # answer the next folder/file dialog (paths inside the scratch root); "cancel" cancels
```

Theme, palette, motion and language from the settings Split-Pane (ADR 0085, ADR 0086):
- **Appearance (`@settings-nav:appearance`):** mode cards `@theme-card:light` / `@theme-card:dark`, palette cards `@button:settings.palette.{indigo,primer,obsidian,tealCoral}`, and Motion preference segments `@control:settings-motion-{system,reduce,full}` (probe facts: `theme`, `palette`, `motion`).
- **Language (`@settings-nav:language`):** 2-column grid of all 11 languages via `@control:settings-language-<code>` (e.g. `@control:settings-language-pl`; probe fact: `language`).

```sh
cargo xtask gpui:control click <session> @settings-button
cargo xtask gpui:control click <session> @settings-nav:appearance
cargo xtask gpui:control click <session> @button:settings.palette.tealCoral
cargo xtask gpui:control wait <session> palette teal-coral
cargo xtask gpui:control click <session> @control:settings-motion-reduce
cargo xtask gpui:control wait <session> motion reduce
cargo xtask gpui:control click <session> @settings-nav:language
cargo xtask gpui:control click <session> @control:settings-language-pl
cargo xtask gpui:control wait <session> language pl
```

Lightbox (Design v3.1 darkroom, ADR 0069, ADR 0086):
- Bottom Action Rail prev/next buttons are `@button:tooltips.previousItem` and `@button:tooltips.nextItem` (clicks keep `dialog_focus` so `←`/`→` keep working).
- Inspector sidebar collapse/reopen buttons are `@button:lightbox.closePanel` and `@button:lightbox.openPanel`.
- Media Group is a `Disclosure` (`@control:lightbox-media-group-toggle`): collapsed by default for unassigned assets and auto-expanded for grouped assets. Click `@control:lightbox-media-group-toggle` before typing into `@field:lightbox-group-key` or `@field:lightbox-group-order` on an unassigned asset.
- `@button:lightbox.deleteMedia` opens the anchored `280 px` Delete Popover above the Action Rail without opening a collapsed sidebar; type `"Yes"` and click `@button:lightbox.deleteConfirm.confirm`.

Tags (`--scenario settings-tags`, compact `460 px` Basic + Advanced Tag Editor): opens the Tags page on the control seed with the
categories People (id 1) and Traits (id 2), the tags `dana` and `eli` (People), `blond` (Traits) and
`cat` (no definition), and the link dana -> blond. A tag's row is `@control:tags-row-<name>`; its modal
opens with a click and Escape closes it. A row also has two icon buttons: `@control:tags-row-<name>-edit`
(the same modal) and `@control:tags-row-<name>-gallery` (searches the tag and closes the settings, with no
modal). A category is a full-width row: its pencil `@control:tags-category-<id>-rename` turns the name into a field
(`@control:tags-category-<id>-rename-field`, focused with the text selected); type the new name and press
Enter to write it, Escape or a click elsewhere cancels. The recipes, each on the page or window it names:

```sh
# an icon through the file dialog (a PNG, JPEG, WebP or GIF inside the scratch root, e.g. icons/dana.png)
cargo xtask gpui:control dialog <session> icons/dana.png
cargo xtask gpui:control click <session> @control:tags-row-dana
cargo xtask gpui:control click <session> @button:settings.tags.editor.chooseIcon
# Basic quick colour swatches (sets background colour; reset clears it back to theme default)
cargo xtask gpui:control click <session> @control:tag-swatch-0
cargo xtask gpui:control click <session> @control:tag-swatch-reset
# Advanced disclosure (collapsed by default): expand before precision RGBA pickers or meta-tags
cargo xtask gpui:control click <session> @control:tag-editor-advanced
# Precision RGBA Studio starts on Background; switch to Text colour for tag-text-hex
cargo xtask gpui:control click <session> @control:tag-background-hex   # keys Control a, type "#336699ff", keys Enter
cargo xtask gpui:control click <session> @control:tag-color-slot-text  # the text picker is drawn only now
cargo xtask gpui:control click <session> @control:tag-text-hex         # keys Control a, type "#ff0000ff", keys Enter
cargo xtask gpui:control click <session> @control:tag-color-default    # "Default (theme)" for the slot shown
# the modal closes with the × of its header (@button:common.close), Escape or the footer's @control:tag-editor-close
# a category of the modal (Basic mode: none or the category's ID) and a meta-tag (inside Advanced: field:lightbox-tag)
cargo xtask gpui:control click <session> @control:tag-category-1
cargo xtask gpui:control click <session> @field:lightbox-tag           # type "eli", keys Enter
# a row's actions: the pencil opens the modal, the arrow-out icon shows the tag in the gallery
cargo xtask gpui:control click <session> @control:tags-row-dana-gallery
# a category's name is edited in place: pencil first, then type (the text is selected) and Enter
cargo xtask gpui:control click <session> @control:tags-category-1-rename
cargo xtask gpui:control type <session> "Folks"    # then keys Enter
# rename, merge and delete: the name field, then the button; merge opens a modal, delete opens an anchored popover
cargo xtask gpui:control click <session> @field:tag-name               # keys Control a, type "kit"
cargo xtask gpui:control click <session> @button:settings.tags.editor.rename
cargo xtask gpui:control click <session> @button:settings.tags.operations.merge   # or .delete after settings.tags.editor.deleteTag
```

A modal's body scrolls: a target it clips is refused by `locate`, so `wheel <session> 720 450 4` until it
is drawn. Category buckets: the lightbox has one tag field a category, `@field:lightbox-tag` for the
tags without one and `@field:lightbox-tag-<id>` for a category; `probe` shows them as
`lightbox.asset.buckets` (`[{category, name, tags}]`) and `notices` carries a refused name (a tag of
another category). A chip's × is `@control:lightbox-tag-<id>-remove-<n>`. The dock's tag field works in
the category its switch shows (`dock.tagCategory`): with up to four categories the switch is the segmented
group `@control:bulk-category-switch` (click its first option, then the arrow keys), with more a button
`@control:bulk-category-button` that opens a list whose options are
`@control:bulk-category-option-none` and `-<id>`; the focus goes into the list, and Tab and Shift+Tab walk
its options. After `halt`, `tag_categories`, `tag_meta`, `tag_icons` and `tag_links` hold the writes
(`src-gpui/xtask/src/e2e/specs/tags_v2.rs` has the queries).

Every input command returns once the application is idle again, with a snapshot; a script of
commands needs no sleeps. The first input activates the window (focus rings and the caret need an
active window). Find coordinates from a screenshot.

## Check what was written

`halt` stops only the application and keeps the profile, media and display, so the database can be read with `db`:

```sh
cargo xtask gpui:control halt <session>
cargo xtask gpui:control db <session> "select count(*) n from assets"   # the rows as pretty JSON
cargo xtask gpui:control restart <session>           # the same profile and media again
```

`db <session> "<sql>"` runs one SQL query on `media.db` of the session, opened read-only, and prints the
rows as a JSON array of objects. It is refused while the application runs and after `stop` (`stop` removes
the scratch root), so it works after `halt` and before `restart` or `scenario`. It has the guards of
`src-gpui/xtask/src/session_files.rs` (`read_db`): the scratch root must be the session's own marked
root. While halted only `restart`, `scenario`, `halt`, `logs`, `db` and `stop` work. A spec
changes files only through `media_path`, `copy_media`, `corrupt_media` and `touch_media` of
`src-gpui/xtask/src/session_files.rs`; a session you drive by hand needs none of them.

## The session test

```sh
cargo xtask test:e2e:gpui --list                      # specs, tiers, scenarios and steps; no session
cargo xtask test:e2e:gpui --spec library-edits        # one spec (repeatable)
cargo xtask test:e2e:gpui --tier core|video|scale|all
```

Default is the `core` tier plus `video` when libmpv is found; `scale` needs `MEDIATAGGER_E2E_SCALE=1`.
A failed step leaves `failed-<spec>-NN-<step>.png/.log/.json` in `artifacts/gpui-control/<session>/`.
It is display-bound like `start`.

## Report

Say what you drove, what the snapshot and screenshot showed, and what remains unverified (a real
window manager, Wayland, a real GPU, IPC-free audio/video sync: `testing.md`, "Manual checks on a
real desktop"). Remove nothing but the session's own artifacts; `stop` cleans its scratch root.
