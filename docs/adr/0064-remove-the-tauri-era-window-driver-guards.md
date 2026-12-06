# 0064: Remove the Tauri-era guards of the window driver

- Status: Accepted; its `gpui-control.js`, `gpui-control-support.js` and `scripts/gpui-build-e2e.mjs` are `src-gpui/xtask/src/gpui_control/` and `src-gpui/xtask/src/build_e2e.rs` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md) (plan tooling-in-rust, stage 5b), with the same guards, and the tests it names are tests of xtask
- Date: 2026-11-29
- Areas: window driver, E2E tooling, test safety
- Related: [testing](../development/testing.md#gpui-window-driver-and-session-test), [ADR 0053](0053-gpui-e2e-control-surface-on-standard-streams-and-input-through-the-private-display.md), [ADR 0059](0059-release-profile-opens-the-tauri-library-without-migration.md), E2E coverage plan (removed, in git history)

## Context

`bun run gpui:control start` and `bun run test:e2e:gpui` were written beside the Tauri desktop E2E (`wdio`) and `app:control`, which shared the private display, the build and the checkout. They refused to start while any of those was live: the `artifacts/app-control/active.lock` lock, a `wdio` process running this checkout's `e2e/wdio.conf.js`, and a taken driver port (4444, 4446, 4447). Epic E22 (ADR 0059 to 0061) removed the Tauri application, `wdio`, `app:control` and the comparison harness. Nothing can create that lock, start that runner or listen on those ports on behalf of this checkout any more. The checks were dead code with tests that asserted the stale behaviour, and the port probe could make a case `skip` or a start fail because an unrelated program held a port on the developer's machine.

## Options considered

1. **Keep the guards.** Harmless in a checkout without Tauri, but they refuse a start for an unrelated program that holds a port, and the code and tests describe tools that do not exist.
2. **Remove all guards of the driver.** Rejected: the identity, lock and scratch guards protect the user's library and the serial display queue.
3. **Remove only the guards of the removed tools.** Chosen.

## Decision

- `e2e/gpui/gpui-control-support.js` no longer exports `DESKTOP_E2E_PORTS`, `APP_CONTROL_LOCK`, `findDesktopE2eRunner`, `desktopConflict` and `requireFreePort`; `gpui-control.js` no longer probes the ports or refuses on them, and `gpui-e2e.js` checks only the GPUI lock.
- Kept unchanged: the refusal of the Tauri identifiers (`TAURI_IDENTIFIERS`), the exclusive GPUI lock `artifacts/gpui-control/active.lock` (taken once, removed only by its owner), the identifier, window title, target directory, binary and app-data guards, the owned scratch root, the private-display proof before input and capture, and `scripts/gpui-build-e2e.mjs`.
- The tests of the removed guards are removed (`guards.test.js`, `gpui-control-support.test.js`); the remaining guard cases no longer skip for a taken port.

## Consequences

- A session starts on a machine where something else listens on 4444, 4446 or 4447.
- The serial rule is now only the GPUI lock: one `gpui:control` session or `test:e2e:gpui` run per checkout. Anything that again shares the display or build with the driver must bring its own guard in its own ADR.
- Old ADRs and plans that describe these guards stay as history; `docs/development/testing.md` describes the current rule.
