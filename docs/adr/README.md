# Architecture Decision Records

This folder holds Tagrove's Architecture Decision Records (ADRs). An ADR captures one significant decision: the context it was made in, the options that were considered, what was chosen, and the consequences. The owning pages in `docs/` describe how the system works now; ADRs explain why it works that way.

## When to write an ADR

Write an ADR in the same change that introduces the decision when it:

- changes an architecture invariant from `docs/architecture/` (module boundaries, import direction, state ownership, lock order, startup order);
- changes the SQLite schema, query semantics, ordering, or library-revision rules;
- adds, changes, or removes a method of the client's `Backend` port, its request or reply types, or the E2E control-surface contract (control requests, replies and probe facts) in a way that is not purely additive;
- adds or replaces a significant dependency, runtime, or toolchain (for example the video backend, the virtualizer, the search engine, or the package manager);
- affects data safety: deletion, restore, backup format, or the file-mutation journal;
- affects profiles, app-data isolation, packaging, or the security surface;
- deliberately rejects a reasonable alternative that someone is likely to propose again.

Do not write an ADR for bug fixes, refactors that keep behavior and boundaries, UI copy, or test-only changes. When in doubt, write a short one.

## How to write one

1. Copy `template.md` to `NNNN-short-kebab-title.md`, using the next free four-digit number. Numbers are never reused.
2. Fill in every section. Keep it short: usually one screen. Link to code (`path:line`), the owning `docs/` page, and the plan in `docs/plans/` if one exists.
3. Set the status to `Proposed` while the change is under review and to `Accepted` when it lands.
4. Update the owning `docs/` page in the same change, so the current behavior is documented there and not only in the ADR.
5. Add a row to the index below.

The same public-repository rules apply as everywhere else: no secrets, private paths, personal media, or private data in examples.

## Lifecycle

An accepted ADR is not rewritten. To change a decision, write a new ADR and set the old one's status to `Superseded by NNNN`, linking both ways. The only edits allowed to an accepted ADR are its status line, links to related ADRs, and fixes to typos or broken links.

Statuses: `Proposed`, `Accepted`, `Rejected`, `Deprecated`, `Superseded by NNNN`.

Plans in `docs/plans/` describe staged work. When a plan stage makes a decision that meets the criteria above, record it as an ADR and link the ADR from the plan.

## Index

| ADR | Title | Status | Date |
| --- | --- | --- | --- |
| [0001](0001-per-asset-metadata-write-queue.md) | Queue metadata writes per asset instead of rejecting busy writers | Accepted; its Solid implementation (`createAssetTagState`) superseded by [0041](0041-gpui-library-model-queued-writes-as-data.md) (the same per-asset queue lives in the client's `AssetTagState`) | 2026-11-06 |
| [0002](0002-backend-write-priority-and-scan-revisions.md) | Prioritize user metadata writes and throttle scan revision bumps | Accepted | 2026-11-07 |
| [0003](0003-custom-gallery-virtualizer.md) | Own row-pool virtualizer with a windowed native scroll, without TanStack virtual-core | Superseded by [0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md) (the Solid grid was removed; the GPUI grid scrolls one logical offset without a physical window) | 2026-11-07 |
| [0004](0004-trigger-maintained-gallery-sort-keys.md) | Trigger-maintained gallery sort keys with an exact filtered order | Accepted; its tag filter statement superseded by [0078](0078-meta-tag-search-semantics.md) | 2026-11-07 |
| [0005](0005-binary-id-ranges-and-anchored-refresh.md) | Binary ID ranges and anchored query refresh | Accepted; its Tauri command and Solid decoding superseded by [0040](0040-gpui-query-model-tickets-and-timer-throttle.md) (the client's query model reads the same binary ranges and anchored starts through the `Backend` port) | 2026-11-07 |
| [0006](0006-thumb-uri-scheme.md) | Gallery thumbnails through a `thumb://` URI scheme | Accepted; its Tauri scheme handler, CORS, asset-protocol scope and Solid `ThumbnailImage` superseded by [0037](0037-gpui-client-backend-port-and-model-convention.md) (the client asks `Backend::request_thumbnail` with the same ID, version, cached-only and prefetch rules) | 2026-11-07 |
| [0007](0007-session-timeline-sections.md) | Timeline sections of query sessions | Accepted; its Solid timeline superseded by [0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md) (the timeline lives in the client's `gallery/timeline.rs` over the GPUI grid) | 2026-11-07 |
| [0008](0008-selection-spec-resolved-in-rust.md) | Bulk selection as a spec resolved by the backend | Accepted; the Solid `createSelection` superseded by [0043](0043-gpui-selection-synced-by-the-runtime-and-gestures-as-a-state-machine.md) (the same spec and `MATERIALIZE_LIMIT` live in the client's `gallery/selection.rs`) | 2026-11-07 |
| [0009](0009-remove-list-assets-command.md) | Remove the legacy `list_assets` command | Accepted | 2026-11-07 |
| [0010](0010-zip-9-deflate-only.md) | `zip` 9 with the Deflate backend only | Accepted | 2026-11-07 |
| [0011](0011-audit-qa-data-safety.md) | Audit QA runs on a reflink copy inside a sandbox | Accepted; its `app:control` input commands superseded by [0053](0053-gpui-e2e-control-surface-on-standard-streams-and-input-through-the-private-display.md) (`app:control` was removed in E22; the QA stages must move to `gpui:control` before they run again) | 2026-11-08 |
| [0012](0012-non-blocking-native-video-render.md) | Native video rendering never waits on the GTK main thread | Accepted; its GTK `GLArea` and GLib wake-up priority superseded by [0057](0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md) (the non-blocking render and the player options carry over to the software renderer) | 2026-11-10 |
| [0013](0013-committed-delete-cleanup-never-blocks-startup.md) | Committed-delete cleanup never blocks startup and keeps its journal row until the file is verifiably gone | Accepted | 2026-11-10 |
| [0014](0014-single-asset-file-mutations-guarded-by-row-cas.md) | Single-asset file mutations are guarded by the row compare-and-set, not by the library revision | Accepted | 2026-11-10 |
| [0015](0015-restore-tolerates-unresolved-thumbnails-and-nullable-file-name.md) | Restore drops unresolved thumbnail references and accepts the nullable `file_name` column of an earlier migration | Accepted | 2026-11-10 |
| [0016](0016-startup-sweep-of-abandoned-backup-temporaries.md) | Startup removes abandoned backup temporaries by exact name, and a failed pre-swap restore removes its staging | Accepted | 2026-11-11 |
| [0017](0017-export-target-validated-before-creating-folders.md) | Export targets are validated before any folder is created, and the indexed-asset check reads assets only for an existing target | Accepted | 2026-11-11 |
| [0018](0018-render-all-keeps-thumbnails-of-unreachable-sources.md) | Render all keeps the cached thumbnail of an unreachable source and writes only rows that change | Accepted | 2026-11-11 |
| [0019](0019-clear-epoch-keeps-current-version-targets.md) | A result dropped by the clear epoch keeps a target whose source version is still current | Accepted | 2026-11-11 |
| [0020](0020-exif-orientation-and-legacy-thumbnail-adoption.md) | Image thumbnails apply EXIF orientation, and cache version 3 adopts a legacy thumbnail only when the picture is unchanged | Accepted | 2026-11-11 |
| [0021](0021-visible-tiles-drop-a-pending-prefetch.md) | A tile that scrolls into view before its prefetched thumbnail arrives drops `p=1`, and High stays FIFO | Accepted; the Solid `GalleryTile` and `ThumbnailImage` part superseded by [0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md) (the promotion lives in the client's `gallery/thumbnail_demand.rs`) | 2026-11-11 |
| [0022](0022-lightbox-delete-fails-fast-during-a-scan.md) | Lightbox delete fails fast while a scan holds the scan lock instead of waiting for it | Accepted | 2026-11-11 |
| [0023](0023-app-control-unresponsive-state-and-out-of-queue-stop.md) | app:control reports an unresponsive app instead of failing, allows only native Escape there, and runs stop outside the command queue | Superseded by [0053](0053-gpui-e2e-control-surface-on-standard-streams-and-input-through-the-private-display.md) (`app:control` was removed with the Tauri application in E22; `gpui:control` drives the GPUI E2E build) | 2026-11-11 |
| [0024](0024-thumbnail-retries-continue-while-the-tile-is-mounted.md) | A failed thumbnail keeps retrying with a capped backoff while its tile is mounted, and a returning source is requested again | Accepted; the Solid `ThumbnailImage` superseded by [0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md) (the same backoff lives in the client's `thumbs.rs`) | 2026-11-11 |
| [0025](0025-non-utf8-paths-skip-and-prune-sweeps-gated-on-stale-mappings.md) | Discovery skips non-UTF-8 paths without making the root partial, and prune runs the orphan sweeps only after deleting a stale mapping | Accepted | 2026-11-11 |
| [0026](0026-set-based-ranged-group-write-with-index-rebuild.md) | A ranged media-group write is set-based, writes the new bucket's ordering keys itself, and rebuilds the group indexes when it changes a large part of the library | Accepted | 2026-11-11 |
| [0027](0027-unfiltered-sections-unavailable-instead-of-stale.md) | A row-count mismatch of lazy unfiltered sections returns no sections and keeps the session | Accepted | 2026-11-11 |
| [0028](0028-media-tools-open-only-the-file-they-are-given.md) | libmpv, ffmpeg and ffprobe open only the file they are given | Accepted | 2026-11-11 |
| [0029](0029-range-selection-keeps-its-session-alive.md) | A held range selection keeps its query session alive with a one-ID read per minute | Accepted; the Solid `createSelection` and `createAssetQuery` part superseded by [0043](0043-gpui-selection-synced-by-the-runtime-and-gestures-as-a-state-machine.md) (the keepalive lives in the client's `gallery/` selection) | 2026-11-11 |
| [0030](0030-restore-carries-the-live-file-mutation-journal.md) | Bundle restore carries the live file-mutation journal into the restored generation | Accepted | 2026-11-11 |
| [0031](0031-restore-reports-success-from-the-committed-journal.md) | A bundle restore is a success from the `committed` journal rename on | Accepted | 2026-11-11 |
| [0032](0032-rusqlite-0-41-for-bundled-sqlite-3-54.md) | rusqlite 0.41 with bundled SQLite 3.54 for RUSTSEC-2026-0459 | Accepted | 2026-11-13 |
| [0033](0033-feff-is-tag-whitespace-in-rust-and-legacy-rows-are-split-on-read.md) | U+FEFF is tag whitespace in Rust, and legacy rows that contain it are split on read, not migrated | Accepted | 2026-11-13 |
| [0034](0034-tauri-independent-backend-core.md) | The backend core does not depend on Tauri; Tauri is an adapter | Accepted; its Tauri adapter part superseded by [0060](0060-one-cargo-workspace-with-the-core-in-src-gpui.md) | 2026-11-14 |
| [0035](0035-bulk-actions-floating-dock.md) | Bulk actions in a floating dock, and no startup popular tags | Accepted; the Solid `BulkDock` and `GroupOrderBoard` superseded by [0044](0044-gpui-bulk-model-reads-its-neighbours-and-the-dock-state-belongs-to-the-view.md) (the dock is a GPUI view over the client's `bulk/` model) | 2026-11-15 |
| [0036](0036-gpui-second-adapter-in-its-own-workspace.md) | GPUI is a second UI adapter in its own Cargo workspace, taken from the Zed repository | Accepted; its two workspaces and the core in `src-tauri` superseded by [0060](0060-one-cargo-workspace-with-the-core-in-src-gpui.md) | 2026-11-20 |
| [0037](0037-gpui-client-backend-port-and-model-convention.md) | The GPUI client reaches the core through a blocking `Backend` port run on an executor, and models are state machines | Accepted | 2026-11-20 |
| [0038](0038-gpui-text-field-own-element-and-key-context.md) | The GPUI port has its own text field over a GUI-free editing model, and its keys live in a key context | Accepted; its list of known differences from a WebKit field and its minimal accessibility are superseded by [0048](0048-gpui-text-field-caret-primary-selection-and-webkit-parity.md) | 2026-11-21 |
| [0039](0039-gpui-overlay-layers-and-controls.md) | GPUI overlays route Escape and Tab through a layer stack at the window root, and controls are controlled | Accepted | 2026-11-21 |
| [0040](0040-gpui-query-model-tickets-and-timer-throttle.md) | The GPUI query model answers reads by ticket, throttles stale refreshes with two timers, and is embedded in the runtime | Accepted | 2026-11-21 |
| [0041](0041-gpui-library-model-queued-writes-as-data.md) | The GPUI library model sends metadata writes as queued data, puts maintenance behind a begin/end barrier, and refuses a tag edit without the complete tag list | Accepted | 2026-11-21 |
| [0042](0042-gpui-gallery-grid-logical-offset-and-bounded-pictures.md) | The GPUI gallery grid scrolls one logical `f64` offset, draws only the rows in range, and bounds its decoded pictures in bytes | Accepted | 2026-11-21 |
| [0043](0043-gpui-selection-synced-by-the-runtime-and-gestures-as-a-state-machine.md) | The GPUI selection is told the query's state by the runtime, reads through a ticket range of its own, and takes its gestures from a state machine without a window | Accepted | 2026-11-22 |
| [0044](0044-gpui-bulk-model-reads-its-neighbours-and-the-dock-state-belongs-to-the-view.md) | The GPUI bulk model reads the library and the selection through a borrowed environment, takes its library answers by a ticket range, and the dock's local state belongs to the view | Accepted | 2026-11-22 |
| [0045](0045-gpui-lightbox-model-embedded-with-a-ticket-range-and-tag-saves-as-changes.md) | The GPUI lightbox model is embedded in the runtime with a ticket range of its own, saves tags as changes, and its presentation state belongs to the view | Accepted | 2026-11-22 |
| [0046](0046-gpui-lightbox-reads-and-decodes-the-original-itself-within-a-budget.md) | The GPUI lightbox reads and decodes the original itself, within a budget, and one session of the client crate decides what its view does | Accepted; the refusal of a picture over the budget and the single limit of 512 MiB on a file are superseded by [0050](0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md), where the size of a picture comes from by [0051](0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md), and the GIF's first frame and the animated WebP by [0058](0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md) | 2026-11-22 |
| [0047](0047-gpui-static-font-instances-for-font-weights.md) | The GPUI interface draws font weights with static instances of the bundled fonts | Accepted; [0071](0071-design-v2-visual-system.md) replaced Inter with Plus Jakarta Sans and Sora, and [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md) returned to Inter alongside JetBrains Mono (five static instances cut the same way) | 2026-11-25 |
| [0048](0048-gpui-text-field-caret-primary-selection-and-webkit-parity.md) | The GPUI text field blinks its caret in the active window only, uses the primary selection, selects on Tab, and keeps Backspace by grapheme cluster | Accepted | 2026-11-25 |
| [0049](0049-gpui-overlay-scrollbar-shared-primitive.md) | The GPUI scrollers besides the gallery share one overlay scrollbar, modelled on the bar WebKitGTK was seen to draw | Accepted; measures and colours superseded by [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md) | 2026-11-27 |
| [0050](0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md) | The GPUI lightbox shows a picture over its decode budget reduced, decoding it in rows or at a scale without ever holding it at full size | Accepted | 2026-11-27 |
| [0051](0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md) | The GPUI lightbox plans a decode by what its decoder declares, the first frame of a GIF included | Accepted | 2026-11-28 |
| [0052](0052-gpui-about-links-open-through-an-opener-that-answers.md) | The GPUI About section opens links through an injectable opener that answers, and shows an address it could not open in a read-only field | Accepted | 2026-11-28 |
| [0053](0053-gpui-e2e-control-surface-on-standard-streams-and-input-through-the-private-display.md) | The GPUI E2E build says on its standard streams when it is idle and what its window shows, and tests drive the window through its private X display | Accepted; its read-only surface and 512-byte line limit superseded by [0063](0063-gpui-e2e-control-surface-facts-locate-and-dialog-answers.md); its JavaScript driver, `e2e/display.js` and session runner are `cargo xtask gpui:control`, `display.rs` and `cargo xtask test:e2e:gpui` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md) | 2026-11-28 |
| [0054](0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md) | The GPUI file dialogs keep the pinned GPUI's titles and no filter, and the client keeps the Tauri titles and filters for a later GPUI | Accepted | 2026-11-28 |
| [0055](0055-gpui-local-time-of-an-export-name-read-in-process-with-chrono.md) | The GPUI interface reads the local time of an export's default name in-process with `chrono`, not from the `date` program | Accepted | 2026-11-28 |
| [0056](0056-gpui-focus-ring-follows-a-focus-visible-rule-of-its-own.md) | The GPUI interface decides when a focus ring shows with a rule of its own, kept per window, as WebKit's `:focus-visible` | Accepted | 2026-11-29 |
| [0057](0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md) | The GPUI lightbox plays a video with libmpv's software renderer and draws its frames as pictures of the window | Accepted | 2026-11-29 |
| [0058](0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md) | The GPUI interface plays animated pictures as a stream of reduced frames within one frame budget | Accepted; its fixed room of 128 MiB for the tiles' decoders superseded by [0068](0068-gpui-animation-budgets-from-the-memory-the-machine-has.md), and its WebP and APNG tiles that wait for the lightbox by [0067](0067-animated-webp-and-png-told-by-their-header-at-indexing.md) | 2026-11-29 |
| [0059](0059-release-profile-opens-the-tauri-library-without-migration.md) | The GPUI binary takes the release identifier and opens the Tauri library without a migration | Accepted | 2026-11-29 |
| [0060](0060-one-cargo-workspace-with-the-core-in-src-gpui.md) | One Cargo workspace, `src-gpui/`, with the core as a member | Accepted | 2026-11-29 |
| [0061](0061-packages-ship-the-gpui-binary-with-git-sources-in-the-flatpak.md) | The three Linux packages ship the GPUI binary; the Flatpak builds Git sources offline | Accepted; its "`package.json` carries the same value" superseded by [0082](0082-developer-tooling-in-rust-cargo-xtask.md) | 2026-11-29 |
| [0062](0062-flatpak-uses-the-freedesktop-runtime.md) | The Flatpak uses the Freedesktop runtime, not GNOME | Accepted | 2026-11-29 |
| [0063](0063-gpui-e2e-control-surface-facts-locate-and-dialog-answers.md) | The GPUI E2E control surface reports more facts, locates named targets, and answers file dialogs from a queue in the E2E build | Accepted; its `e2e/gpui/gpui-control.js` is `cargo xtask gpui:control` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md) | 2026-11-29 |
| [0064](0064-remove-the-tauri-era-window-driver-guards.md) | The window driver drops the guards of the removed Tauri runner, its lock and its driver ports | Accepted; its `gpui-control.js`, `gpui-control-support.js` and `scripts/gpui-build-e2e.mjs` are `src-gpui/xtask/src/gpui_control/` and `build_e2e.rs` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md) | 2026-11-29 |
| [0065](0065-test-build-profile-consolidated-test-binaries-and-nextest.md) | Test build profile, consolidated test binaries and nextest as the default runner; mold only through a wrapper of the development commands | Accepted; its "there is no `.cargo/config.toml`" superseded by [0082](0082-developer-tooling-in-rust-cargo-xtask.md) | 2026-11-30 |
| [0066](0066-gpui-tiles-compose-large-gifs-on-a-compact-canvas.md) | A tile composes a large GIF or APNG on a compact canvas of its own | Accepted | 2026-12-01 |
| [0067](0067-animated-webp-and-png-told-by-their-header-at-indexing.md) | Animated WebP and PNG files are told by their header when they are indexed | Accepted | 2026-12-01 |
| [0068](0068-gpui-animation-budgets-from-the-memory-the-machine-has.md) | The animations' budgets come from the memory the machine has | Accepted | 2026-12-01 |
| [0069](0069-gpui-lightbox-pointer-leaves-the-arrows-to-the-results.md) | In the lightbox a pointer leaves the arrows to the results | Accepted | 2026-12-01 |
| [0070](0070-gpui-floating-header-and-rounded-window.md) | A floating header over the gallery and a rounded window with its own shadow | Partially superseded by [0086](0086-docked-header-split-settings-and-lightbox-popover.md) (floating header); rounded window shape remains accepted | 2026-12-01 |
| [0071](0071-design-v2-visual-system.md) | Design v2: Material-3 colour roles in four palettes, and Sora with Plus Jakarta Sans | Accepted; superseded by [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md) | 2026-12-04 |
| [0072](0072-search-field-chips-are-a-view-of-the-draft.md) | The search field's chips are a view of the draft, and a chip's × submits | Accepted | 2026-12-04 |
| [0073](0073-mutation-testing-only-inside-a-bubblewrap-sandbox.md) | Mutation testing with cargo-mutants, only inside a bubblewrap sandbox | Accepted; its "`/review-changes` stays read-only" superseded by [0074](0074-mutation-pass-in-the-review-opt-in.md); its scope gets `OOMPolicy=continue` from [0083](0083-a-mutant-killed-for-memory-does-not-end-the-run.md) | 2026-12-04 |
| [0074](0074-mutation-pass-in-the-review-opt-in.md) | The mutation pass is part of the review, opt-in in /review-changes | Accepted | 2026-12-04 |
| [0075](0075-settings-show-one-page-at-a-time.md) | The settings show one page at a time | Accepted; an eighth page (Tags) added by [0080](0080-the-tags-page-in-the-settings.md) | 2026-12-05 |
| [0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md) | Tag definitions, schema version 4 and the orphan rule | Accepted; its icon size rule narrowed by [0079](0079-tag-icons-are-exactly-64-px.md) | 2026-12-05 |
| [0077](0077-tag-definitions-on-the-backend-port.md) | Tag definitions on the Backend port | Accepted | 2026-12-05 |
| [0078](0078-meta-tag-search-semantics.md) | Meta-tag search: closures in the query and the widened tag impact | Accepted | 2026-12-05 |
| [0079](0079-tag-icons-are-exactly-64-px.md) | Tag icons are exactly 64 px | Accepted; its size superseded by [0081](0081-tag-icons-are-32-px.md) | 2026-12-05 |
| [0080](0080-the-tags-page-in-the-settings.md) | The tags page in the settings | Accepted | 2026-12-05 |
| [0081](0081-tag-icons-are-32-px.md) | Tag icons are 32 px | Accepted | 2026-12-05 |
| [0082](0082-developer-tooling-in-rust-cargo-xtask.md) | Developer tooling in Rust (`cargo xtask`), without Bun and Node | Accepted; carried out to the end (plan tooling-in-rust, stage 7: Bun, `package.json`, Biome and the last JavaScript removed); its D6 "protected list of `CLAUDE.md`" superseded by [0087](0087-agent-configuration-is-local-and-not-versioned.md) | 2026-12-06 |
| [0083](0083-a-mutant-killed-for-memory-does-not-end-the-run.md) | A mutant killed for memory does not end the mutation run (`OOMPolicy=continue`, the scratch TMPDIR unlocked before removal) | Accepted | 2026-12-09 |
| [0084](0084-metadata-export-is-a-zip-of-csv-files.md) | The metadata export is a ZIP of CSV files with the tag definitions | Accepted; supersedes the tags-v2 plan decision "CSV format unchanged" | 2026-12-09 |
| [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md) | Design v3: Precision Studio tokens, Inter, motion preference and UI transition quiescence | Accepted; supersedes [0071](0071-design-v2-visual-system.md), partially supersedes [0049](0049-gpui-overlay-scrollbar-shared-primitive.md) (measures and colours) | 2026-12-12 |
| [0086](0086-docked-header-split-settings-and-lightbox-popover.md) | Docked 2-row gallery header, split settings, and lightbox popover inspector | Accepted; partially supersedes [0070](0070-gpui-floating-header-and-rounded-window.md) | 2026-12-12 |
| [0087](0087-agent-configuration-is-local-and-not-versioned.md) | Agent configuration (`CLAUDE.md`, `.claude/`) is local and not versioned; the protected guard-file list lives in `docs/architecture/system-overview.md` | Accepted; partially supersedes [0082](0082-developer-tooling-in-rust-cargo-xtask.md) (D6) | 2026-12-14 |
| [0089](0089-flat-video-and-gif-thumbnails-search-a-later-frame.md) | A flat video or GIF thumbnail is replaced by a later frame; existing thumbnails change only through a manual re-render (no cache version bump) | Accepted | 2026-12-17 |
