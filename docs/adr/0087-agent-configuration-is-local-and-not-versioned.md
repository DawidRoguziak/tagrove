# 0087: Agent configuration is local and not versioned

- Status: Accepted; supersedes decision D6 of [0082](0082-developer-tooling-in-rust-cargo-xtask.md) only where it names `CLAUDE.md` as the home of the protected list
- Date: 2026-12-14
- Areas: repository, developer tooling, agent tooling, documentation
- Related: [system overview](../architecture/system-overview.md#protected-guard-files), [audit process](../development/audit/README.md), [testing](../development/testing.md#mutation-testing), [ADR 0011](0011-audit-qa-data-safety.md), [ADR 0074](0074-mutation-pass-in-the-review-opt-in.md), [ADR 0082](0082-developer-tooling-in-rust-cargo-xtask.md)

## Context

The repository is public. Commit `0cce401` untracked `CLAUDE.md` and `.claude/` (skills, agents, rules, workflows and `settings.json`) and ignores them in `.gitignore`: they are one developer's agent configuration, they still exist in the working copy, but a clone of the repository does not have them. Tracked documentation still depended on them: ADR 0082 D6 puts the list of protected guard files in `CLAUDE.md`, and the audit pages, ADR 0011, ADR 0074 and `testing.md` link into `.claude/`. Those links resolve nowhere in a clone, and a rule that lives only in an untracked file cannot be reviewed with the change that breaks it.

## Options considered

1. **Track the agent configuration again.** Rejected: it contains local settings, permissions and prompts that are not part of the product, and the repository is public.
2. **Leave the references as they are.** Rejected: dead links, and the list of protected files would exist only for those who have the local file.
3. **Treat the agent configuration as local tooling and keep every rule the code depends on in tracked documentation.** Chosen.

## Decision

- `CLAUDE.md`, `.claude/` (skills, agents, rules, workflows, `settings.json`, including its deny of git worktrees) are local agent tooling. They are not in the public repository, and no tracked file, test or build step may need them.
- The list of protected guard files moves into a tracked page: [system overview, "Protected guard files"](../architecture/system-overview.md#protected-guard-files). It was taken from the "Hard rules" of the local `CLAUDE.md`. This supersedes the part of ADR 0082 D6 that says new guard files join the protected list "of `CLAUDE.md`": they join the tracked list, in the commit that creates them. Everything else in D6 (guards move one to one) stands. The status line of ADR 0082 says so; the rest of that ADR is not rewritten.
- The review skills of ADR 0074 (`/review-changes`, `/deep-review`) and the `/audit` implementation (ADR 0011, [audit process](../development/audit/README.md)) are local. The tracked pages describe the process and name the paths as plain text; those paths resolve only in a checkout that has the local configuration. The process pages stay in `docs/` because they explain the rules the local tooling follows.
- Accepted ADRs that link into or name `.claude/` (0011, 0023, 0072, 0074) or name the protected list of `CLAUDE.md` (0083) are not rewritten; this ADR is the note that those references are to local files, and that the protected list is now in [system overview, "Protected guard files"](../architecture/system-overview.md#protected-guard-files).
- Code comments and tests do not cite `CLAUDE.md` or `.claude/` as the owner of a rule; they point at the owning `docs/` page.

## Consequences

- A clone of the public repository is self-contained: the guard list, the architecture rules and the commands are in `docs/`. The local files may repeat them, and the source and the tracked docs win when they disagree.
- A change that adds or renames a guard file edits the tracked list in the same commit; reviewers see it in the diff.
- The never-create-a-worktree rule and its `settings.json` deny stay local; they bind the agents on one machine and are no repository contract.
- Follow-up: none. The historical plans in `docs/plans/` still name the local files as they were then; they are records, not links.
