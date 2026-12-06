# 0074: The mutation pass is part of the review, opt-in in /review-changes

- Status: Accepted; its `scripts/mutants.mjs` and `bun run mutants` are `cargo xtask mutants` (`src-gpui/xtask/src/mutants/`) since [0082](0082-developer-tooling-in-rust-cargo-xtask.md), with the same lock and `summary.json`
- Date: 2026-12-04
- Areas: tests, developer tooling, review skills
- Related: [ADR 0073](0073-mutation-testing-only-inside-a-bubblewrap-sandbox.md), [testing](../development/testing.md#mutation-testing), `.claude/skills/review-changes/SKILL.md` (step 4b), `.claude/skills/deep-review/SKILL.md` (step 5)

## Context

ADR 0073 brought cargo-mutants in, only through the sandbox of `scripts/mutants.mjs`, and kept `/review-changes` read-only. Its first runs found real gaps the lens agents had not reported: an export guard in `backup_service.rs`, the format-1 path of `inspect_db_bundle`, design values of the client. The lenses never report "missing tests" alone (signal bar), and they cannot know which changed expression no test pins: only executing the tests against the mutated code shows it. A pass over the changed lines costs minutes (298 mutants of the design-v2 branch in 6.5 minutes on a 16-thread host), and core mutants about four times what client mutants cost.

## Options considered

1. **Always in `/review-changes`.** Every review would build and run tests for minutes and stop being read-only. Rejected.
2. **Only in `/deep-review`.** Right for a heavy audit, but the default review is where a change is checked before it lands. Not enough on its own.
3. **Opt-in `--mutants` in `/review-changes`, on by default in `/deep-review`** (`--no-mutants` to skip). Chosen.
4. **Lens agents run the mutants themselves.** They are read-only by design, and parallel runs would collide in `target-mutants`. Rejected: the coordinator runs one pass.

## Decision

- `/review-changes --mutants` runs `bun run mutants` over the changed core and client lines of the working tree (step 4b), in the background beside the lenses, after a size check (at most 400 mutants, 150 in the core; otherwise a coverage note with the shard command). Without the flag the review stays read-only.
- `/deep-review` runs the same pass by default when core or client Rust is in scope, as a `runtime` assignment of the coordinator whose survivors are records like any finding.
- Each survivor becomes a candidate (`lens: "mutation"`) and goes to a `review-verifier`, which confirms it only with a concrete input whose observable result differs between the original and the mutant and that a caller relies on; equivalent and noise mutants are rejected. Confirmed survivors are reported in their own section ("Untested by mutation"), never mixed with defects.
- `scripts/mutants.mjs` takes a lock (`src-gpui/target-mutants/active.lock`, the owner's PID; a lock of a dead process is taken over) and writes `src-gpui/target-mutants/run/summary.json` for the skills.

## Consequences

- A review with `--mutants` builds and runs tests, only inside the sandbox of ADR 0073; nothing else of the review changes.
- The signal bar keeps "missing tests alone" out of the lenses; the mutation pass is the one source of test-gap findings, and only after verification.
- Equivalent mutants cost verifier time; grouping by file (up to 5 per verifier) bounds it.
- A committed range (`A..B`) cannot be mutated: the pass sees the working tree only.
