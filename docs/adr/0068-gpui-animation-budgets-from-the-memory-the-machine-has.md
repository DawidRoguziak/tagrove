# 0068: The animations' budgets come from the memory the machine has

- Status: Accepted
- Date: 2026-12-01
- Areas: GPUI interface, animated pictures, memory
- Related: [GPUI architecture](../frontend/gpui-architecture.md#animated-pictures), [plan animation-detection](../plans/animation-detection/README.md), [ADR 0058](0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md), [ADR 0066](0066-gpui-tiles-compose-large-gifs-on-a-compact-canvas.md)

## Context

ADR 0058 fixed the frames of every animation at 256 MiB (`FRAME_BUDGET`) and the tiles' decoders at 128 MiB (`TILE_DECODER_BUDGET`). The goal is about 120 animations at once on the grid, large GIFs included, without freezing any; a machine with 16 GB of memory has room for far more than 384 MiB, a small one not.

## Options considered

1. **Larger fixed constants**: too much for a small machine, too little for a large one. Rejected.
2. **Budgets that follow the free memory while the application runs**: a risk (budgets that shrink under frames already held) without a measured need. Rejected.
3. **Budgets taken once at start from the available memory** (chosen).

## Decision

At start (`media_tagger_gpui::memory::configure`, called by `run` after `boot::start`): `A` is the smaller of `MemAvailable` of `/proc/meminfo` and, under a cgroup v2 with a limit, `memory.max − memory.current`; a file that is missing or does not parse leaves it unknown. `AnimationMemory::from_available` (`media_tagger_client::animation`) takes a pool of 35 % of `A`, at least 384 MiB (the budgets of ADR 0058) and at most 4 GiB; what lies above 384 MiB goes 60 % to the tiles' decoders and 40 % to the frames. `MEDIATAGGER_ANIMATION_MEMORY_MIB` replaces the pool (never below the floor). The constants are named in one place. One line on stderr says `A`, the pool and both budgets; the E2E state probe reports them (`animationMemory`). Nothing is computed again while the application runs.

This supersedes the part of the consequences of ADR 0058 that fixes the tiles' decoders at 128 MiB, and, with ADR 0067, its note that a WebP or APNG tile plays only after the lightbox read it.

## Consequences

- An unknown machine and a small one behave as after ADR 0058. With 10 GiB available the decoders get about 2 GiB and the frames about 1.4 GiB.
- Measured (`tests/measure/animation_measure.rs`, 120 GIFs of 1920 × 1080 and 12 frames on tiles of 224 device pixels, 3 s of the test clock, 2026-12-01): with the floor, 57 play and 63 wait for a decoder's room (compact canvases of ADR 0066; through `image` about seven would play); with 4, 8 and 16 GiB available all 120 play, each keeps its whole cycle after its first play (498 MiB of frames), and no tile waits.
- A tile whose decoder found no room no longer waits until it leaves the view: it remembers the bytes it needed and opens again once that much room is free (`Animations::retry_declined`). Tiles start in the grid's order, and the decoders of the first ones are given back after their first play when they keep their cycle, so before this the tiles further down stayed on their thumbnails while the room stood empty. Window test: `a_tile_without_room_plays_once_another_gives_its_decoder_back`.
- The values are a start; tuning them is later work, with the variable for experiments.
