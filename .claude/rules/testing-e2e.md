---
paths:
  - "e2e/**"
  - "src-gpui/crates/media_tagger_core/tests/**"
  - "src-gpui/crates/media_tagger_core/src/test_support.rs"
  - "src-gpui/crates/media_tagger_gpui/tests/**"
---

# Tests and the GPUI window driver

Read `docs/development/testing.md` (layer matrix, the window driver, manual checks on a real desktop, troubleshooting).

- Never weaken the guards in `src-gpui/xtask/src/build_e2e.rs`, `src-gpui/xtask/src/release.rs` and `scripts/gpui-build-e2e.mjs` (identifier, title, target directory) or `e2e/gpui/gpui-control-support.js` (GPUI identity, Tauri identifier refusal, lock, owned scratch root; the Tauri-era desktop-conflict checks were removed by ADR 0064).
- One `gpui:control` session or `test:e2e:gpui` run at a time per checkout (`src-gpui/target-e2e`, lock `artifacts/gpui-control/active.lock`). Never start one while that lock exists, and never delete a lock you did not create.
- Destructive tests index only fresh temporary roots. Scenarios start in English in their own theme.
- Core and client tests use `tempfile` or in-memory SQLite; window tests use GPUI's test platform and the headless renderer, never a real display.
- A scenario lives in three places that tests keep in step: `e2e/gpui/scenarios/<id>.js`, `SCENARIOS` in `media_tagger_client/src/scenario.rs`, and `e2e/gpui/scenarios.json` (id and description).
