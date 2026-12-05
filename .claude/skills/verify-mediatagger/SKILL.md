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

`--scenario kit` starts on the board of every shared control (both modes, a palette switcher at
the top left) instead of a catalogue scenario. In Claude Code, run it with `run_in_background: true`; the controller stays alive for the whole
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

Aim at named targets instead of pixels with `@name` (`click <session> @search-field`, `drag <session> @tile:0 @tile:5`);
`locate <session> <name>` prints where a target is drawn. The names are the allowlist of
`testing.md`, "Named targets" (`tile:<n>`, `search-field`, `settings-button`, `bulk-toggle`,
`button:<i18n-key>`, `field:<id>`, `timeline-rail`, ...).

The search field draws each token followed by a space as a chip before its input (ADR 0072):
`type <session> "cat -dog "` gives two chips and an empty input (`search.text` is the whole
draft), `click <session> @button:search.removeToken.<n>` removes chip `n` and searches at once,
and `keys <session> BackSpace` in the empty input pulls the last chip back as text. Ctrl+A selects
only the input, so emptying the field takes Ctrl+A and BackSpace until `search.text` is `""`.

The settings show one page at a time and reopen on the page shown last (ADR 0075): click the
page's link (`@settings-nav:<id>`) before a control of that page; `settings.section` of the
snapshot names the page shown.

```sh
bun run gpui:control click <session> @settings-button
bun run gpui:control click <session> @settings-nav:scan
bun run gpui:control click <session> @button:settings.scan.chooseFolder
bun run gpui:control dialog <session> media/extra     # answer the next folder/file dialog (paths inside the scratch root); "cancel" cancels
```

Theme and palette from the settings page (Appearance): the mode cards are `@theme-card:light` and
`@theme-card:dark`, the palette cards are named by the locale key of their name
(`@button:settings.palette.indigo`, `.primer`, `.obsidian`, `.tealCoral`). The snapshot's
`theme` and `palette` facts say what the window draws in:

```sh
bun run gpui:control click <session> @settings-button
bun run gpui:control click <session> @settings-nav:appearance
bun run gpui:control click <session> @button:settings.palette.tealCoral
bun run gpui:control wait <session> palette teal-coral
```

Every input command returns once the application is idle again, with a snapshot; a script of
commands needs no sleeps. The first input activates the window (focus rings and the caret need an
active window). Find coordinates from a screenshot.

## Check what was written

`halt` stops only the application and keeps the profile, media and display, so the database can be read:

```sh
bun run gpui:control halt <session>
node --input-type=module -e 'const m=await import("./e2e/gpui/session-files.js");const man=await m.readManifest("artifacts/gpui-control/<session>");console.log(await m.queryDb(man,"select count(*) n from assets"))'
bun run gpui:control restart <session>               # the same profile and media again
```

`readDb` and `queryDb` in `e2e/gpui/session-files.js` open `media.db` read-only and only while the
application is not running: after `halt` and before `restart` or `scenario`, never after `stop` (it removes the scratch root, so they refuse). While halted only `restart`, `scenario`,
`halt`, `logs` and `stop` work. Files are changed only through `mediaPath`, `copyMedia`, `corruptMedia` and `touchMedia`.

## The session test

```sh
bun run test:e2e:gpui -- --list                  # specs, tiers, scenarios and steps; no session
bun run test:e2e:gpui -- --spec library-edits    # one spec (repeatable)
bun run test:e2e:gpui -- --tier core|video|scale|all
```

Default is the `core` tier plus `video` when libmpv is found; `scale` needs `MEDIATAGGER_E2E_SCALE=1`.
A failed step leaves `failed-<spec>-NN-<step>.png/.log/.json` in `artifacts/gpui-control/<session>/`.
It is display-bound like `start`.

## Report

Say what you drove, what the snapshot and screenshot showed, and what remains unverified (a real
window manager, Wayland, a real GPU, IPC-free audio/video sync: `testing.md`, "Manual checks on a
real desktop"). Remove nothing but the session's own artifacts; `stop` cleans its scratch root.
