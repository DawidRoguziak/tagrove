# tauri-testing (Tagrove)

Testing skills adapted to this repository. The directory keeps its name from the Tauri era; since
the cutover (epic E22) Tagrove is the GPUI binary over the backend core, and the Solid/Vitest and
WebdriverIO skills were removed with the Tauri application. They route to the existing setup and
do not add tools:

- `tauri-test-strategy`: choosing the lowest test layer (core, client, adapter window tests, the
  window session), working loop, the exact `cargo xtask`/`cargo --locked` commands (nextest by default, `cargo test` as the fallback), review checklist.
- `tauri-rust-tests`: `#[cfg(test)]` unit tests of the core, `tempfile`/in-memory SQLite
  fixtures, the integration binary in `src-gpui/crates/media_tagger_core/tests/core/`, port tests of
  the client.

They load automatically for testing tasks; call one directly with `/tauri-testing:<skill-name>`.
`docs/development/testing.md`, `CLAUDE.md` and `.claude/rules/` take precedence over these skills.
