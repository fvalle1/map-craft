# 001 Workspace and routing engine
Status: review
Owner: routing agent
Branch: feat/routing
Depends on: —
Owns: `Cargo.toml` (workspace root, first version), `crates/geo`, `crates/osm`, `crates/route`, `apps/mapcraft-cli` (the `route` subcommands only)

## Goal
The Cargo workspace exists, and hiking routes can be computed offline from an OSM PBF extract.

## Scope
- The workspace, with lints, `#![forbid(unsafe_code)]` and the `geo` crate.
- `osm`: PBF reader for walking-relevant ways and tags.
- `route`:
  - graph build and cache;
  - A*;
  - profiles (ux.md §7);
  - an `ElevationSource` trait;
  - Tobler time;
  - multi-point routes with via and shaping points;
  - per-leg failure reasons;
  - snapping.
- CLI: `route build-graph` and `route plan`.

## Out of scope
UI, library, DEM reader (only the trait), `docs/`.

## Acceptance
- ux.md §6/§7 acceptance items that can be checked without the UI.
- Relation tests: SAC limit, avoid areas, closed paths, loops, local re-routing.
- A hostile-input sweep for the PBF and graph-file readers.

## Review notes

The offline calculator and both CLI commands are ready for review.
[Routing notes](../../crates/route/README.md) cover cache construction, profile
defaults, failure reporting and estimate limits. The CLI uses flat speed until
a DEM source is connected. Tests use synthetic data, including malformed
PBF and graph files. The optional real extract check needs `MAPCRAFT_TEST_PBF`.
