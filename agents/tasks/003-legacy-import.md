# 003 Reference-app library importer
Status: review
Owner: Claude agent (task 003)
Branch: `task/003-legacy-import`
Depends on: 001 (workspace exists on `main`)
Owns: `crates/legacy-import`, `apps/mapcraft-cli` (the `import-legacy` subcommand only)

## Goal
Read a reference-app library folder into plain Rust types: waypoints, routes, tracks, lists, folders. The library crate (task 010) stores them. This task only parses.

## Scope
- Readers for `AllData.gdb`, `FolderData.gfi` and `TrackSegments/*`, following `docs/spec/formats/legacy-library.md`. The spec comes first. GPL-3.0-compatible readers, such as GPSBabel's `.gdb` reader (check its licence first), MAY be studied or ported under CLAUDE.md rule 5, with credit. Anything new you learn goes back into the format doc.
- Fields to read:
  - waypoints: name, position, comment, times;
  - tracks: positions from the `T` blocks, joined by index with segment-file times and elevations;
  - routes: name, cached path geometry, and route points as far as decoded;
  - lists by id, with membership joined on (type, name);
  - smart lists as their stored members;
  - folders as far as decoded.
- Unknown record types are skipped by length. Unparseable records are collected into a report, never dropped silently.
- `mapcraft-cli import-legacy --path DIR --dry-run [--json]` prints counts per type and the list tree.
- The source is read from a temp copy and never written.

## Out of scope
Writing into the library, the UI banner, symbols and photos (later tasks).

## Acceptance
- Parsing the step snapshots gives exactly what the format doc records. Examples:
  - step 1: "test waypoint" at 44.389538, 7.547812;
  - step 3: a track with 142 points, and list membership as documented.
- A dry run on the user's real library is **opt-in** (`MAPCRAFT_LEGACY_LIBRARY`). It shows 26 top-level lists, and track "Cima d…" has ≈ 13.6 km and ≈ 950 m ascent.
- A hostile-input sweep: truncated files, wrong lengths, missing segment files.
- **Fixtures:** only files from the user's throwaway library (`legacy-snapshots/`, local and gitignored). Before committing any fixture, ask the user in the PR. Committed fixtures go in `crates/legacy-import/tests/fixtures/`, with their origin recorded in `assets/ATTRIBUTION.md`.
