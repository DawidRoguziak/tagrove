---
name: review-changes
description: High-signal, read-only review of Tagrove changes. Specialist agents (Rust, GPUI, performance, project rules) review independently, a fresh verifier tries to falsify each finding, and only confirmed issues are reported. Use when the user asks to review changes, a branch, a commit range, staged work, or a path's changes. Reports in the terminal; writes a file only with --save. With --mutants it also runs the sandboxed mutation pass (cargo-mutants) over the changed core and client lines and reports the verified test gaps.
argument-hint: "[<base> | <A..B> | <path>...] [--staged] [--base <rev>] [--save] [--mutants]"
---

# Review changes

Arguments: `$ARGUMENTS`

Find the defects in this change that a maintainer would act on, and nothing else. This
review is **read-only**: no edits, builds, tests or app launches. The single exception is
the report file under `--save`, and the mutation pass under `--mutants` (step 4b), which builds and
runs tests only inside the sandbox of `cargo xtask mutants` and writes only the ignored
`src-gpui/target-mutants/` (ADR 0074). Use `/deep-review` instead when the user wants a saved,
multi-perspective audit with test execution.

Reply in the user's language. Agent prompts and the saved report stay in English.

Copy this checklist and track it:

```
- [ ] 1 Scope    - [ ] 2 Triage   - [ ] 3 Brief
- [ ] 4 Review   - [ ] 4b Mutants (--mutants only)
- [ ] 5 Filter   - [ ] 6 Verify   - [ ] 7 Report
```

## 1. Scope

From the repository root, pass the arguments through unchanged, apart from `--save` and `--mutants`:

```sh
python3 .claude/skills/review-changes/scripts/collect_scope.py [<A..B> | <path>...] [--staged] [--base <rev>]
```

- The default is `merge-base(main)..HEAD` plus staged, unstaged and untracked work. On
  `main`, the default is uncommitted work only.
- A single bare revision such as `/review-changes origin/main` means `--base origin/main`.
- If `empty` is true, report "no changes in scope" with the base and mode, and stop. When a
  path filter emptied the scope, suggest `/deep-review <path>` for a whole-module audit.
- Show the scope to the user in one line: mode, base..target, the number of files and lines,
  and the commit subjects.

## 2. Triage

Use `suggested_lenses` from the scope JSON as the default:

| Lens agent | Runs when |
| --- | --- |
| `review-conventions` | always (unless solo) |
| `review-rust` | the core `media_tagger_core`, the port's adapter `backend/` of the client, the adapter's `boot.rs`, `video/`, `build.rs`, `identity.rs`, `profile.rs`, or a `Cargo.toml` changed |
| `review-gpui` | `media_tagger_client` or `media_tagger_gpui` changed (models, views, executor glue, decodes) |
| `review-tooling` | `src-gpui/xtask/` (the developer commands, the window driver, the session runner and its specs), `.cargo/`, `scripts/`, `packaging/`, `package.json` or the nextest config changed |
| `review-performance` | a hot path changed (query, page cache, grid, thumbnails, decodes, animations, SQL), or more than 300 Rust source lines |

You may add a lens when the diff warrants it. Write down why. Typical additions:
`review-stability` for executor, inbox, lock, worker-thread, ffmpeg or libmpv lifetime
changes (`exec/`, `model.rs`, `app/locks.rs`, `services/db_pool.rs`, `thumb_scheduler.rs`,
`video/`); `review-gpui` for a core change that alters what a model receives.

An empty list means solo mode: a small docs- or config-only
change that matches no rule. Review it yourself against `references/signal-bar.md`, then
skip to step 7.

For more than about 40 files or 3,000 changed lines, split each lens across 2 agents by
directory, so that no agent skims. Lockfiles and locale JSON never count toward the split.

## 3. Brief

Write one neutral brief that every agent receives verbatim. Give facts and leave out
hypotheses:

```
Repository root: <root>. Read-only review; do not edit, build or run tests.
Intent: <one or two sentences from commit subjects, branch name and user's words>
Scope: <mode>, base <sha12>, target <target>; <n> files.
Diff: `<diff_command>` (plus untracked: <list or none>)
Your files: <all, or the subset for this split>
Rules to read: <scope.rules[*].rule>   Docs to read: <scope.docs>
Navigation: use the LSP tool (rust-analyzer) for Rust definitions, references and callers before grep.
User concerns: <verbatim, or none>
```

When the user named a concern, list it under "User concerns" and make sure it gets a
verdict in the report, even if it turns out to be harmless.

## 4. Independent review

Launch every selected lens in **one message** with the Agent tool, using
`subagent_type: "<lens>"` and the brief as the prompt. The agents don't see each other's
work. Don't use `fork` and don't add your own suspicions to the prompts. Fresh agents with no
anchoring are the point.

## 4b. Mutation pass (only with `--mutants`)

A surviving mutant is a change to the code (`>` into `>=`, a body into `Default::default()`)
that every test of its crate still passes: the behaviour it decides is not pinned. The pass
runs only through `cargo xtask mutants` (ADR 0073); never call `cargo mutants` directly.

1. **Applies when** the scope's `target` is the working tree (the default mode or
   `--staged`; the pass always sees the whole working tree, so say so under Coverage for
   `--staged`) and a changed file is Rust under `src-gpui/crates/media_tagger_core/src/` or
   `src-gpui/crates/media_tagger_client/src/`. A committed range (`A..B`), or a change with
   no such file, gets "Mutation: not applicable (<reason>)" under Coverage.
2. **Arguments**: `--base <scope.base>`, plus `--crate core` and/or `--crate client` for the
   crates that changed. A path filter becomes `--file` globs relative to `src-gpui` (a
   directory `src-gpui/crates/x/src/dir` becomes `--file 'crates/x/src/dir/**'`).
3. **Size check** first: `cargo xtask mutants <arguments> --list` (seconds). Over 400 mutants, or
   over 150 in the core (about 6 s each with 4 jobs), skip the run and write under Coverage
   "Mutation: <n> mutants, too many for one review; run `cargo xtask mutants ... --shard k/n`".
4. **Run** `cargo xtask mutants <arguments>` in the background, started before the lens agents of
   step 4, so it overlaps them (a few minutes per hundred client mutants). Exit code 0 (no
   survivors) and 2 (survivors) are results; anything else, or "another mutants run holds
   the lock", is a coverage gap with its message. Never delete the lock.
5. **Read** `src-gpui/target-mutants/run/summary.json`: `caught`, `missed`, `timeout`,
   `unviable` and `survivors` (`path`, `line`, `column`, `mutation`).
6. **Turn each survivor into a candidate** in the signal-bar format, filled in by you from
   the code (no lens agent sees it): `id` `mut-<n>`, `lens` `"mutation"`, `origin`
   `introduced` (the pass covers only changed lines), `title` "No test fails when
   `<mutation>`", `trigger` the mutation at `path:line:column`, `impact` what the original
   expression decides for a caller or user, `evidence` the quoted line and "cargo-mutants in
   the sandbox: the mutant builds and every test of <crate> passes", `fix` the test to add
   at the lowest layer (CLAUDE.md "Verification"). `priority`: P2 when the code is data
   safety, a `Backend` port method, a reply token or concurrency, otherwise P3.
   `confidence` 70. Group survivors of one expression (`>` into `==` and into `>=`) into one
   candidate.

Survivors skip the confidence and exclusion filter of step 5 ("missing tests alone" is the
point of this pass); they go to step 6 like any candidate.

## 5. Merge and filter

Parse each agent's JSON array. Then:

1. **Drop** candidates with confidence below 60, those that hit an exclusion in
   `references/signal-bar.md`, and those with no concrete trigger.
2. **Merge** candidates only when they share a cause, trigger and impact. Keep every
   original ID and the evidence from each source.
3. **Separate** `pre-existing` candidates. They are verified like the others but reported in
   their own section, and only at P0/P1.
4. Collect the agents' cross-lens questions. If one points to a concrete unchecked path,
   turn it into a candidate. Otherwise list it under coverage gaps.

If nothing survives, go to step 7 and report a clean result. Don't go looking for something
to say.

## 6. Verify

For each surviving candidate, launch one `review-verifier`, all in **one message**. Its
prompt contains the brief, then the candidate JSON as written, including its
counterevidence, and nothing about which verdict you expect.

- Use `effort: "max"` for P0/P1 candidates, for candidates that two lenses disagreed on, and
  for user concerns. This skill explicitly requests that effort.
- With more than 8 candidates, keep one verifier per P0/P1 candidate and group the rest into
  verifiers of up to 3 candidates from the same file or subsystem.
- A verifier's `new_issue` goes to a second, fresh verifier, at most once per issue. Never
  report a `new_issue` unverified.

Use the verifier's priority and origin when it corrected them.

For a `mut-*` candidate, add to the verifier's prompt: "This candidate is a surviving mutant.
Confirm it only if you can name a concrete input or state whose observable result (a return
value, a stored row, a file, a drawn size, a reply) differs between the original and the
mutated code, and that a caller or user relies on. Reject it as equivalent when no input
tells them apart, and as noise when the difference only moves a value nothing depends on
(a log line, a constant no contract fixes). Read-only: do not apply the mutation." Group up to
5 survivors of one file per verifier.

## 7. Report

Print in the terminal, in the user's language and in this order:

```
## Review: <branch or range> (<n> files, base <sha12>)

### Findings (<count>)
**P1** `path:line` Title
  Trigger → impact, in one or two sentences.
  Fix: smallest correction.   [lens → verified]

### Untested by mutation (<count>)                   (only with --mutants; omit when none confirmed)
**P3** `path:line` No test fails when `<mutation>`
  What the expression decides, and the input that would tell the mutant apart.
  Test: the case to add, at its layer.   [mutation → verified]

### Pre-existing, made reachable by this change   (omit when empty)
### Needs a runtime check                        (verdict uncertain; name the missing fact)
### Coverage
Lenses: … · Rejected: n (one line each: id, reason) · Not checked: native rendering, tests not run, …
Mutation: <caught> caught, <missed> missed (<confirmed> confirmed, <rejected> equivalent or noise), <unviable> unviable · or "not run" / "not applicable (<reason>)"
Suggested checks: `cargo xtask rust:clippy`, `<targeted nextest command>`, `cargo xtask locale:check` (locales), `cargo xtask test:tools` (xtask: the driver, the runner and the specs)
```

- Sort by priority. Keep each finding to 4 lines or fewer, and put the long evidence behind
  `path:line` references.
- The report contains only verdicts of `confirmed`. Nothing else appears as a finding.
- In the coverage line, say what was not reviewed. Don't call an unverified area clean.
- Suggested checks name the lowest test layer for each risk, using the CLAUDE.md
  "Verification" list and `docs/development/testing.md`. You don't run them.

**With `--save`:** write the same report in English to
`raports/<UTC yyyymmddTHHMMSSZ>-review-<branch-or-range-slug>.md`, adding the brief and each
verifier's evidence for the confirmed findings. Check first that `git check-ignore -q raports/x`
succeeds. This is the only file the review creates.

## Boundaries

- Never edit source, stage, commit, or create worktrees. Never run builds, tests, E2E,
  `gpui:control`, `bun install`, or `cargo`. The LSP tool is reading, not building. The one
  exception is `cargo xtask mutants` under `--mutants` (step 4b), which builds and tests only
  inside its sandbox.
- Never paste secrets, private paths or media names from the diff into the report. Refer to
  them by `path:line`.
- If an agent fails or hits `maxTurns`, rerun it once with a narrower file subset. If it
  fails again, record the gap under Coverage. Never simulate an agent's result.
