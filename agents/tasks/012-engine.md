# 012 App engine: commands, undo, background tasks
Status: review
Owner: app agent
Branch: task/012-engine (PR #14)
Depends on: 010 (library, PR #5). It may start stacked on `feat/app` while #5 is in review.
Owns: `crates/engine`, `apps/mapcraft-cli` (the `command` subcommand only)

## Goal
The layer through which every change happens, so the UI, `mapcraft-cli`, the command palette and MCP all do the same things in the same way (CLAUDE.md, `docs/design/app-architecture.md`, Engine section).

## Scope
- A `Command` trait with apply and undo, and a registry from command id to a constructor taking serde arguments. The ids come from `docs/spec/menus.md`.
- An undo/redo stack (100 steps). Each command runs in one `Library::transaction`; composite commands are a single step.
- View state: selection, active tool, camera, panel layout. Camera and layout are saved through `Library::set_setting`.
- Background tasks on worker threads, with progress, cancellation and typed errors. Results are applied on the main thread as commands.
- First commands: `library.new_list`, `library.new_folder`, `library.delete` (to Trash), `library.remove_from_list`, `item.rename`, `edit.undo` and `edit.redo`. Then `library.import`, using the `gpx` crate once task 002 lands.
- `mapcraft-cli command list` and `mapcraft-cli command run <id> --args <json> --library <path>`.

## Out of scope
UI (011), parsers (002, 003, 004).

## Acceptance
- Every command satisfies: apply, then undo, gives a library equal to the one before (a property test over random command sequences).
- `library.delete` followed by `edit.undo` restores the item and its exact list positions (ux.md §2).
- Every id in `docs/spec/menus.md` is either registered or listed as not implemented. `command list` shows the not-implemented ones as such, never as working.
- A cancelled background task leaves the library unchanged.
