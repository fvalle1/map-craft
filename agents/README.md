# Agent tasks

Several agents work on MapCraft in parallel. This folder is how they divide the work without colliding.

## Protocol

1. **Pick a task** in `tasks/` whose `Status` is `open` and whose `Depends on` tasks are `done`.
2. **Claim it** before writing code. In your first commit on the task's branch, set `Status: claimed`, `Owner: <your name>` and `Branch: <branch>`. Open a **draft PR** right away, so the claim is visible to everyone.
3. **Stay in scope.** Touch only the paths listed under *Owns*. For anything else, including `docs/spec/` and other tasks' paths, ask in your PR.
4. **Finish:**
   - Meet every *Acceptance* item.
   - Run the checks in `CLAUDE.md` and report in the PR which ran and which passed.
   - Set `Status: review`.
   - Never merge your own PR. The user merges, and then the status becomes `done`.
5. **Blocked?** Set `Status: blocked`, say why in the task file and the PR, and stop.
6. **New work you discover** goes in a new task file (`NNN-short-name.md`, `Status: open`) in your PR. Don't do it on the side.

`CLAUDE.md` rules apply to every task: clean room, licences, no panics, tests.

## Task file template

```markdown
# NNN Title
Status: open | claimed | review | blocked | done
Owner: —
Branch: —
Depends on: —
Owns: paths this task may create or change

## Goal
## Scope
## Out of scope
## Acceptance
```

## Board

| Task | Status | Owner |
|---|---|---|
| [001 Workspace and routing engine](tasks/001-routing.md) | review | routing agent |
| [002 GPX read/write](tasks/002-gpx.md) | open | — |
| [003 Reference-app library importer](tasks/003-legacy-import.md) | claimed | legacy import agent |
| [004 Elevation (DEM)](tasks/004-dem.md) | open | — |
| [005 `.img` map format spec](tasks/005-img-format-spec.md) | open | — |
| [010 Library, engine and desktop app](tasks/010-app.md) | claimed | app agent |

Keep the board in step with the task files.
