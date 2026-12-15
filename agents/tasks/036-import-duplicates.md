# 036 Ask what to do with items already imported
Status: done (#106)
Owner: Codex
Branch: task/036-import-duplicates
Depends on: 014, 015, 022, 028 (done)
Owns: duplicate detection and the `on_duplicate` choice in `crates/engine` (GPX exchange, `library.import_legacy`, device receive), `crates/legacy` re-import matching, the duplicate sheet in `crates/ui`, `mapcraft-cli` import flags

## Goal
Re-importing never skips silently: MapCraft asks (`docs/spec/ux.md` §2 "Importing something already in the library", §13 "Re-running"). User decision, 2026-12-15.

## Scope
- **Two phases in the engine.** An import first returns a plan: new items, and duplicates with their match (existing item id, imported-at, state: unchanged / edited in MapCraft / changed in source). Then it applies with `on_duplicate`: `skip`, `copy` ("Name (2)", next free number), `replace` (update geometry and fields from the source, keep id and memberships), with optional per-item overrides. One undo step. Matching stays as today (GPX: file hash + item index; legacy: source record identity) but must also detect "changed in the source" for legacy re-runs and "edited in MapCraft" via `modified_at` vs import time.
- **UI.** The sheet from the spec, for File ▸ Import, drops on lists, device receive and the BaseCamp import: summary line, list with type, import date and state, per-item choice, Skip / Import as copies / Replace / Cancel. Keyboard and AccessKit complete. Skip is the default button only when all duplicates are unchanged.
- **CLI.** `--on-duplicate skip|copy|replace` for `command run library.import`, `import-legacy` and device receive. Without it, a run that meets duplicates writes nothing, exits non-zero and lists them.
- **Report.** "N new, N skipped, N copied, N replaced", in notifications and CLI output.

## Acceptance
- Engine tests: importing the same GPX twice with each choice gives, respectively, no new items; copies named "(2)" with the original untouched; the existing item updated with id and list memberships kept; undo restores the exact prior state in one step. An item edited after import is reported as *edited in MapCraft*.
- Legacy: re-running on the synthetic library after changing one record reports it as *changed in the source*; `replace` updates only that one.
- CLI: a duplicate import without `--on-duplicate` writes nothing and exits non-zero.
- UI test (egui_kittest): the sheet appears on a second import, nothing is written before a choice, Cancel writes nothing, and the choice is reachable by keyboard.

## Out of scope
Fuzzy matching of items from different files (same track exported twice from different apps). Merging two items into one.
