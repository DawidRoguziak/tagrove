# 0083: A mutant killed for memory does not end the mutation run

- Status: Accepted
- Date: 2026-12-09
- Areas: developer tooling, tests
- Related: [ADR 0073](0073-mutation-testing-only-inside-a-bubblewrap-sandbox.md) (its scope properties extended), [testing](../development/testing.md#mutation-testing), [plan mutation-coverage](../plans/mutation-coverage/README.md), `src-gpui/xtask/src/mutants/sandbox.rs` (`scope_args`), `src-gpui/xtask/src/mutants/mod.rs` (`clear_scratch_tmp`)

## Context

`cargo xtask mutants` runs cargo-mutants in a systemd user scope with `MemoryMax=16G` (ADR 0073). Some mutants make a test allocate without bound: `&&` to `||` in `KnownTags::on_page_loaded` (`vocabulary.rs:366`) reads pages forever, `+` to `*` or `==` to `!=` in `resolver_rows` (`duplicates.rs:338–339`) never reaches the last row of a group. Such a test reaches 16 GiB in a few seconds, before the 10 s `slow-timeout` of the nextest profile `mutants`. The kernel log of both incidents (K2 on 2026-12-08, K9 on 2026-12-09) shows that the cgroup's OOM killer then ended exactly the runaway test processes (`media_tagger_cl`, 11 GiB and 5.7 GiB); systemd's default `OOMPolicy=stop` for the unit then stopped the whole scope, and the run ended with exit 143. Each time the rest of the stage had to be run again with `--re`, and the guilty mutants were left untested so as not to stop the next run too.

A second leftover of an ended test: a test that takes the write permission from its temporary directory (`a_failed_save_keeps_the_old_file_and_leaves_no_staging_file`, `0o500`) and is ended by nextest before it gives it back (`terminate = "immediate"` once another test caught the mutant) leaves the directory in the sandbox's TMPDIR, `target-mutants/tmp`. The next run then refused to start with `cannot remove …/tmp: Permission denied`.

## Options considered

1. **`OOMPolicy=continue` on the scope.** The kernel already ends the right process (the one with the most memory in the cgroup); systemd just stops taking the rest of the scope with it. The killed test fails, nextest ends the mutant's run, and the mutant counts as caught. `MemoryMax`, `MemorySwapMax` and the other limits stay as they are, so the desktop is protected as before. Checked with a scope of 200 MB: with `stop` the shell beside an allocating process ends with 143, with `continue` only the allocating process ends (137) and the shell goes on. Chosen.
2. **A per-test address-space limit** (a nextest wrapper with `prlimit --as`). Stops a runaway test earlier and leaves the memory to its neighbours, but virtual address space is not resident memory (allocator arenas, thread stacks), so a fixed limit risks failing honest tests, and it adds a wrapper script to the nextest configuration. Not now; it can come on top of option 1 if two runaways side by side starve the others.
3. **A shorter `slow-timeout`.** Rejected: growth of gigabytes per second outruns any timeout that leaves the honest tests room under load.
4. **For the leftover directory, only fix the test** (restore the permission in a `Drop` guard). Covers a panic, not a test that is killed (SIGKILL runs no destructor), and any other test with the same pattern would bring the error back.

## Decision

- `scope_args` passes `-p OOMPolicy=continue` after `MemorySwapMax=0`; the golden scope line and `the_systemd_scope_carries_the_memory_task_cpu_and_io_limits_and_survives_an_oom_kill` pin it.
- Before each run the runner gives the owner's `rwx` back to every directory below `target-mutants/tmp` (never following a symbolic link, files untouched) and then removes it (`clear_scratch_tmp`, tested by `the_scratch_tmp_is_cleared_also_with_a_directory_left_without_write_permission`).
- The test that takes the write permission away gives it back in a `Drop` guard.

## Consequences

- A mutant that makes a test allocate without bound is reported as caught, and the run goes on; the kernel log and the scope's journal still say `The kernel OOM killer killed some processes in this unit`. First run: the 8 mutants of `vocabulary.rs:366` and `duplicates.rs:338–339` with `--jobs 2`, 8 caught in 2 min, one test killed at 16 GiB, exit 0.
- Two runaways at once can still briefly hold the scope at its limit and slow the tests beside them; option 2 stays open for that.
- A run whose scope is out of memory for another reason (cargo-mutants or rustc itself) loses that process instead of the whole run; cargo-mutants reports the failure of its build or child as usual.
- `scope_args` and the sandbox's paths stay protected files (CLAUDE.md); this change adds a property and weakens no limit.
