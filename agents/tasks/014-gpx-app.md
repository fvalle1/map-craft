# 014 GPX import and export in the app
Status: claimed
Owner: app agent (Codex)
Branch: task/014-gpx-app (PR #33)
Depends on: 002, 010, 012 and desktop milestone B (merged)
Owns: GPX exchange in `crates/engine`, `apps/mapcraft-cli/src/command.rs`, the GPX File menu in `crates/ui`, and related tests

## Goal

Bring GPX files into the library and write GPX 1.1 from the desktop and CLI.

## Scope

- Implement `library.import` and `library.export` using `gpx` and engine commands.
- Use `PutItems` to import waypoints, routes and segmented tracks in one undo step.
- Export a selection, a list or the live library. Support the menu IDs in `docs/spec/menus.md`.
- Expose the commands through the CLI and the desktop File menu.

## Acceptance

- Import, export and re-import preserve item data, extensions and geometry.
- Malformed input leaves the library unchanged. Export protects existing files.
- Tests use synthetic GPX. The UI PR includes a screenshot and accessibility report.

## Out of scope

Other formats, device transfer and generating new routing extensions for calculated paths.
