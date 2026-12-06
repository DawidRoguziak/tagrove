# Feature map for a gpui:control session

The scenarios of `src-gpui/xtask/data/scenarios.json` (the catalogue of the driver; `e2e/gpui/scenarios/` keeps the JavaScript copies until stage 6b of the plan `tooling-in-rust`) start the window in a named state with seeded media
(`gpui:control start --scenario <id>`): the empty shell, the gallery at its tile sizes and with the
month timeline, selection and the bulk dock, search with suggestions, the tag list, the lightbox on
an image, a GIF and a video, the delete confirmation, and the settings pages (scan, import/export,
duplicates, appearance, About, and Tags with its categories, tags and a meta-tag link:
`settings-tags`). `cargo xtask gpui:control` without a
scenario starts on the `control` seed (four PNGs, one GIF, two MP4s) in the gallery.

Useful facts of the state probe (`docs/development/testing.md`, "State probe"): `view`, `theme`,
`language`, `focus`, `layers`, `dialogs`, `library.results`, `search.text`, `selection.count`,
`gallery.timeline`, `lightbox` (with `asset`, `panel`, `zoom`, `confirm`, `video`), `dock` (with `tagCategory`), `lightbox.asset.buckets`, `notices`, `operation`, `settings.section`, `settings.roots`, `search.applied`, `tooltip`, `scrollbars`.

Recipes: aim with `@name` targets (`locate`), answer file dialogs with `dialog`, read the database after `halt` (`cargo xtask gpui:control db <session> "<sql>"`), and run the same flows as specs with `bun run test:e2e:gpui -- --spec <name>`; the specs are the working examples (`e2e/gpui/specs/`).
