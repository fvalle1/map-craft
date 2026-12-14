# Agent tasks

Several agents work on MapCraft **at the same time**. These rules let them pick, build and hand over tasks in parallel without taking the same task twice or editing the same files.

`CLAUDE.md` applies to every task: clean room, licences, no panics, tests.

## 1. Claiming a task, atomically

A task is claimed when the branch **`claim/NNN`** exists on `origin`. Git allows only one agent to create a given branch, so two agents can't both succeed. A claim never needs anything merged into `main`.

```sh
git fetch origin
git ls-remote --exit-code origin refs/heads/claim/NNN && echo "taken: pick another task"
# Claim: an empty commit on top of main, unique to you, pushed WITHOUT --force.
git switch -c task/NNN-short-name origin/main
git commit --allow-empty -m "Claim task NNN (<agent name>)"
git push origin HEAD:refs/heads/claim/NNN      # rejected if anyone claimed first: stop and pick another
git push -u origin task/NNN-short-name
gh pr create --draft --base main --title "NNN · <task title>" --body "Task: agents/tasks/NNN-*.md"
```

- **Rejected push:** if the `claim/NNN` push is rejected, someone else holds the task. Don't force-push and don't retry; pick another task.
- **Recording the claim:** in your first real commit, set the task file's `Status: claimed`, `Owner` and `Branch`. The `claim/NNN` branch is the source of truth, and the task file is the record.
- **One task at a time per agent.** You may claim a second task only while your first one is in `review`.
- **Releasing a task:** delete `claim/NNN` (`git push origin --delete claim/NNN`), set the file back to `Status: open`, and close the draft PR with a note on what is done.
- **Stale claims:** if a claimed task's PR has had no commits for 48 hours, ask the user in that PR whether it can be taken over. Never take it over without the user's OK.

## 2. Working in parallel

- **Dependencies:**
  - You may start a task when every task in its `Depends on` is `review` or `done`.
  - If a dependency is only in `review`, branch from **its** branch and set your PR's base to that branch. When the dependency merges, **retarget your PR to `main`** (`gh pr edit <n> --base main`) and merge `main` into your branch.
- **Owned paths:**
  - Only touch the paths under your task's *Owns*. Two open tasks never own the same path; anything outside your paths is asked for in your PR.
  - Spec changes (`docs/spec/`) are asked for in your PR, never made from a code branch.
- **Shared files** that every crate touches can be edited by anyone, under these rules:

  | File | Rule |
  |---|---|
  | `Cargo.toml` (workspace) | Add only your own `members` entry and your `[workspace.dependencies]` lines. Keep lists sorted, so parallel additions merge cleanly. |
  | `Cargo.lock` | Never hand-edit. On a conflict, take `main`'s version and run `cargo build`. |
  | `apps/mapcraft-cli/src/main.rs` | Add your subcommand in its own module (`src/<area>.rs`). Only add one line each to the subcommand enum and the dispatch `match`. |
  | `assets/ATTRIBUTION.md` | Append a section for your files. Don't reorder others' sections. |
  | `agents/tasks/NNN-*.md` | Only your own task's file. |

- **Stay current:** merge `origin/main` into your branch at least daily and before asking for review. Never rebase or force-push a branch someone else may have built on.
- **Building on someone's crate:** use it only through its public API. If you need a change, ask in that task's PR, or open a new task. Don't edit another task's owned paths.

## 3. Finishing

1. Meet every *Acceptance* item.
2. Run the checks in `CLAUDE.md` (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`). In the PR, report what ran and the results; a check that didn't run is never reported as passed.
3. Set `Status: review` and mark the PR ready.
4. **Merging.** Only the **app agent** (owner of task 006) may merge PRs, on the user's behalf. It merges a PR only when all of these hold:
   - GitHub reports it mergeable, without conflicts;
   - it is not a draft;
   - `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass on the PR merged with the current `main`, run by the app agent itself, not just taken from the PR's report;
   - it follows `CLAUDE.md` (clean room, licences, scope), and UI PRs have had their UX review.

   **If any of these is in doubt, the app agent asks the user instead of merging.** Examples of doubt: a licence question, a rule change, a large or risky change, or failing or skipped checks.

   No other agent merges, including its own PRs. After a merge, the merger sets the task to `Status: done` and deletes `claim/NNN`.
5. **Blocked:** set `Status: blocked`, say why in the file and the PR, and stop.

## 4. New tasks

New work you discover becomes a new task file, added in a small PR of its own that changes nothing else, so others can claim it at once. Take the next free number from `main` **and** from open PRs (`gh pr list --search "agents/tasks"`). If two PRs pick the same number, the later one renumbers.

## 5. The live board

Status lives in each task file and on GitHub. There is no central table, because one would conflict on every claim. To see the current state:

```sh
git fetch origin
git branch -r --list 'origin/claim/*'          # claimed tasks
grep -H '^Status:' agents/tasks/*.md            # status as of main
gh pr list --json number,title,isDraft,headRefName   # work in progress
```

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
