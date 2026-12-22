# Superpowers implementation plans

Dated, task-by-task implementation plans. Each references — and never restates — a phase's
frozen specification. A plan is executed with `superpowers:subagent-driven-development` or
`superpowers:executing-plans`.

## Status labels

Steps carry a status label; each task and increment carries a `**Status:**` line rolled up
from its steps **and** its deliverables. Statuses are **re-derived from the tree** when a
plan is touched — fixtures, `ty`/codegen tests, differentials, and the spec's increment
table — never translated from an earlier mark.

| Label | Meaning |
|---|---|
| `Done` | Every step and deliverable landed and verified; no remainder. |
| `Partial` | Some landed and verified; a remainder is recorded. |
| `In progress` | A slice is in flight. |
| `Blocked` | Gated on an external precondition. |
| `Deferred` | A recorded boundary, not a task. |
| `Not started` | No implementation. |

A plan's status board is the **task-level** view. The phase's
`**Implementation status:**` banner remains the phase-level source of truth, and is the only
thing `scripts/check_status.py` reads.

## Committing

Repo rule (`AGENTS.md`): do not commit unless explicitly asked. A plan may therefore end
each task with a verification plus diff review and no `git commit`. A step that says "leave
uncommitted" is satisfied when the work is left uncommitted at execution time; a later
commit does not change any status label.
