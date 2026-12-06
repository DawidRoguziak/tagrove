---
name: tauri-test-strategy
description: Entry point for writing, fixing, planning or reviewing tests in Tagrove (Rust workspace src-gpui - core media_tagger_core, client media_tagger_client, GPUI adapter media_tagger_gpui). Picks the lowest test layer that proves the behavior (core unit, core integration test, client port/model test, adapter window test, the gpui:control window session), gives the working loop, the exact cargo xtask/cargo commands and a review checklist. Use for "write tests", "add a regression test", "which layer", "napisz testy", "testy jednostkowe/integracyjne/E2E".
---

# Testing strategy for Tagrove

The owning page is `docs/development/testing.md` (read the section for your layer). CLAUDE.md,
`.claude/rules/` and that page win over this skill.

## Pick the layer

| Change | Layer | Command |
| --- | --- | --- |
| SQL, schema, scan/thumbnail/backup code, a use case's validation | Core unit test | `cargo xtask test:backend` |
| A workflow across core modules | Core integration test (a module of `tests/core/`) | `cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core -E 'test(/^<module>::/)'` (or `cargo test … --test core <module>::`) |
| A use case the interface calls | Port test in `backend/core_tests.rs` | `cargo xtask test:client` |
| A model and the order of its replies | Client test (`FakeBackend`, `ManualExecutor`) | `cargo xtask test:client` |
| A view, keys, focus, layout | Adapter window test | `cargo xtask test:gpui` |
| Only a real window shows it | `test:e2e:gpui` or a `gpui:control` session (`/verify-mediatagger`) | display-bound, one at a time |

Rust tests skill: `tauri-rust-tests`. There is no Vitest, WebdriverIO or Tauri runtime any more.

## Working loop

1. Write the failing test at the chosen layer; keep fixtures in temp dirs.
2. Run the narrowest command (one crate, one target, one filter).
3. Fix, rerun, then run the crate's suite (`cargo xtask test:backend|test:client|test:gpui`, or `cargo xtask test:rust` for all) and `cargo xtask rust:clippy`.
4. Report what ran and what remains unverified (a real desktop: testing.md, "Manual checks on a
   real desktop").

## Review checklist

- The test fails without the fix and passes with it.
- No real app data, no personal media, no fixed paths; destructive tests on fresh temporary roots.
- Models publish only canonical backend results; late replies are dropped by token.
- Display-bound runs never overlap (`artifacts/gpui-control/active.lock`).
