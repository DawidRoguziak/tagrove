# 0055: The GPUI interface reads the local time of an export's default name in-process with `chrono`, not from the `date` program

- Status: Accepted
- Date: 2026-11-28
- Areas: GPUI port, settings, dependencies, security surface
- Related: [settings operations](../subsystems/settings-operations.md#gpui-port-settings), [setup and build](../development/setup-and-build.md#gpui-adapter), [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md), [ADR 0052](0052-gpui-about-links-open-through-an-opener-that-answers.md) (decided in the same change)

## Context

An export's default name carries the local time (`tags-export-YYYY-MM-DD_HH-mm.csv`, `media-backup-YYYY-MM-DD_HH-mm.zip`). `formatExportTimestamp` of the Solid interface reads the fields of a JavaScript `Date`. The GPUI adapter ran the system's `date` program for them, because the standard library knows no time zone.

`src-gpui/Cargo.lock` already holds `chrono` 0.4.42 with its `clock` feature (used by `gpui`) and `time` 0.3.47 without its `local-offset` feature.

## Options considered

1. **Keep running `date`.** A process for a file name, and a program the application depends on without saying so.
2. **`time` with `local-offset`.** It asks `localtime_r`, which it refuses in a process with more than one thread, and the feature is not built today.
3. **`chrono::Local` (chosen).** It reads `TZ`, else `/etc/localtime`, else the zone `iana-time-zone` names, and uses UTC when it finds none (`src/offset/local/unix.rs`, `current_zone`), all in this process, and is built with `clock` already.

## Decision

- `media_tagger_client::settings::transfer::ExportClock` (seconds since 1970 and the zone's offset, or none) makes the timestamp (`export_file_name_at`); the adapter fills it from the system time and `chrono::Local`, off the UI thread (`runtime::export_clock`). No program is run.
- Without an offset the name is in UTC. There is none where `chrono` has no single offset for the moment, and none when its lookup panics: `chrono` 0.4.42 does for an offset of a day or more, which only a hand-set `TZ` such as `UTC-24` or a crafted zone file gives (real zone data has none). The lookup runs under `media::guarded`, so such a panic does not end the application. A system without a time zone gives an offset of zero.
- `media_tagger_gpui` names `chrono` 0.4.42 with `default-features = false` and the feature `clock`. `src-gpui/Cargo.lock` gains this edge and no package; `src-tauri/Cargo.lock` is untouched.

## Consequences

- The adapter no longer starts `date`; the time zone is read from files in this process.
- `chrono` keeps the zone it read for a second and reads it again when `TZ` or the modification time of `/etc/localtime` changes, so a zone changed while the application runs is used by the next export.
- `media_tagger_client` gains no dependency. `bun run gpui:lock-parity` and `bun run audit:gpui` pass.
- Tests: `settings::transfer` of the client (the timestamp of a moment at an offset from UTC on both sides of midnight, a year's end, a leap day, a zone off the hour, and a clock without an offset naming the export in UTC); `runtime::tests` of the adapter (the clock is read in this process, with an offset of less than a day; a panicking lookup gives no offset and the UTC name; under `TZ=UTC-24`, in a child run of the test binary, the clock has no offset instead of a panic).
