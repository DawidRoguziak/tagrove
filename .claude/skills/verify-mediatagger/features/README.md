# Feature map for a gpui:control session

The scenarios of `e2e/gpui/scenarios/` start the window in a named state with seeded media
(`gpui:control start --scenario <id>`): the empty shell, the gallery at its tile sizes and with the
month timeline, selection and the bulk dock, search with suggestions, the tag list, the lightbox on
an image, a GIF and a video, the delete confirmation, and the settings sections (scan, import/export,
duplicates, appearance and language, danger zone and About). `bun run gpui:control` without a
scenario starts on the `control` seed (four PNGs, one GIF, two MP4s) in the gallery.

Useful facts of the state probe (`docs/development/testing.md`, "State probe"): `view`, `theme`,
`language`, `focus`, `layers`, `dialogs`, `library.results`, `search.text`, `selection.count`,
`gallery.timeline`, `lightbox`, `tooltip`, `scrollbars`.

The Tauri-era recipes (CSS selectors through `app:control`) were removed with the Tauri
application in epic E22.
