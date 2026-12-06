---
paths:
  - "e2e/**"
  - "src-gpui/crates/media_tagger_core/tests/**"
  - "src-gpui/crates/media_tagger_core/src/test_support.rs"
  - "src-gpui/crates/media_tagger_gpui/tests/**"
  - "src-gpui/xtask/src/display.rs"
  - "src-gpui/xtask/src/session_files.rs"
  - "src-gpui/xtask/src/gpui_control/**"
  - "src-gpui/xtask/src/fixtures.rs"
  - "src-gpui/xtask/src/scenarios.rs"
  - "src-gpui/xtask/src/seed/**"
  - "src-gpui/xtask/src/measure/**"
  - "src-gpui/xtask/data/**"
---

# Tests and the GPUI window driver

Read `docs/development/testing.md` (layer matrix, the window driver, manual checks on a real desktop, troubleshooting).

- Never weaken the guards in `src-gpui/xtask/src/build_e2e.rs`, `src-gpui/xtask/src/release.rs` and `scripts/gpui-build-e2e.mjs` (identifier, title, target directory), `src-gpui/xtask/src/display.rs` (the private display a capture may read) and `src-gpui/xtask/src/session_files.rs` (the scratch root and media paths a spec may touch), `src-gpui/xtask/src/gpui_control/{identity,env,scratch,lock,dialog,xtool,launch}.rs` (the Rust port of the driver's guards, not yet in use: identity, environments, the owned scratch root, the lock, dialog paths, the display proof before every X tool, the order of a launch), or `e2e/gpui/gpui-control-support.js` (GPUI identity, Tauri identifier refusal, lock, owned scratch root; the Tauri-era desktop-conflict checks were removed by ADR 0064).
- One `gpui:control` session or `test:e2e:gpui` run at a time per checkout (`src-gpui/target-e2e`, lock `artifacts/gpui-control/active.lock`). Never start one while that lock exists, and never delete a lock you did not create.
- Destructive tests index only fresh temporary roots. Scenarios start in English in their own theme.
- Core and client tests use `tempfile` or in-memory SQLite; window tests use GPUI's test platform and the headless renderer, never a real display.
- A scenario lives in four places that tests keep in step until the JavaScript driver goes (plan tooling-in-rust, stage 6b): `e2e/gpui/scenarios/<id>.js`, `e2e/gpui/scenarios.json` (id and description), `SCENARIOS` in `media_tagger_client/src/scenario.rs`, and `src-gpui/xtask/data/scenarios.json` (description, theme, seed; the Rust driver's catalogue). After 6b: the last two.
