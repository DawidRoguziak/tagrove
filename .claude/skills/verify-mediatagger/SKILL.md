---
name: verify-mediatagger
description: Launch and control the real Tagrove GPUI E2E build on a private Xvfb display using disposable seeded media (bun run gpui:control). Use for clicks, typing, keys, screenshots, the state probe and logs, to see a UI change working.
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
bun run gpui:control start [--scenario <id>]
```

In Claude Code, run it with `run_in_background: true`; the controller stays alive for the whole
session. Wait for the `READY {json}` line (use Monitor on the output instead of sleeping). It names
the session ID, the window title and the private display. Every later command is a separate call
with the literal session ID.

## Drive

```sh
bun run gpui:control click <session> <x> <y>          # window pixels; the window fills 1440x900
bun run gpui:control keys <session> Control a          # one chord; X keysym names or aliases
bun run gpui:control type <session> "cat"              # printable ASCII
bun run gpui:control wheel <session> 700 400 3         # positive turns down
bun run gpui:control drag <session> x1 y1 x2 y2
bun run gpui:control probe <session>                   # {idle, busy, snapshot}
bun run gpui:control wait <session> library.results 7  # wait for a fact of the snapshot
bun run gpui:control screenshot <session>              # prints the PNG path; open it with Read
bun run gpui:control logs <session>
bun run gpui:control scenario <session> <id>           # restart the app in another scenario state
bun run gpui:control stop <session>                    # always stop what you started
```

Every input command returns once the application is idle again, with a snapshot; a script of
commands needs no sleeps. The first input activates the window (focus rings and the caret need an
active window). Find coordinates from a screenshot.

## Report

Say what you drove, what the snapshot and screenshot showed, and what remains unverified (a real
window manager, Wayland, a real GPU, IPC-free audio/video sync: `testing.md`, "Manual checks on a
real desktop"). Remove nothing but the session's own artifacts; `stop` cleans its scratch root.
