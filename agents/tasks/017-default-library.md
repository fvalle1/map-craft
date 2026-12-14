# 017 Default library location
Status: claimed
Owner: Codex
Branch: `task/017-default-library` (PR #44)
Depends on: 010 and desktop milestone B (merged)
Owns: default library resolution shared by the two apps, the desktop startup path, the CLI destination path and usage for `command run` and `import-legacy`, and related tests and app documentation

## Goal
Use the same library in the desktop app and CLI when the user omits `--library`.

## Scope
- Use `~/Library/Application Support/MapCraft/library.mapcraft` on macOS and the corresponding platform data directory elsewhere. Keep desktop backups in the adjacent `Backups` directory.
- Make the CLI destination optional while keeping explicit library paths authoritative.
- Preserve in-memory snapshots and preview behaviour. Coordinate with 014 for GPX help and 015 for dry runs.

## Acceptance
- A first command can create the default library and the next invocation reopens it.
- An explicit path bypasses the default location. Help, catalogue listing and legacy previews leave the default destination untouched.
- Tests use isolated synthetic paths, with no access to the user's library.

## Out of scope
Moving existing files, changing the backup policy, GPX exchange, and legacy preview internals.
