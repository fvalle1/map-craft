# 018 Export computed routes as via points with GPX path extensions
Status: claimed
Owner: Codex
Branch: `task/018-route-gpx`
Depends on: 014 (merged)
Owns: `crates/gpx`, `crates/engine/src/exchange` and `crates/engine/tests/it/exchange.rs` plus the existing `route plan` GPX output in `apps/mapcraft-cli` and its tests

## Goal
Export a computed library route as the user's stops with the detailed path between them.

## Scope
- Write only via points as `rtept` for newly calculated routes. Put the cached path in `gpxx:RoutePointExtension/gpxx:rpt` on the corresponding outgoing legs.
- Keep unmodified GPX imports lossless, including explicit shaping points and foreign extensions.
- Preserve the existing export commands, selection rules and protection for existing files.

## Acceptance
- A calculated route with hundreds of path vertices exports just its via points as stops. On re-import the path remains in travel order, including repeated coordinates.
- Test multiple legs, shaping points, no path and imported extension passthrough with synthetic inputs.
- The GPX writer retains unrelated attributes, unknown extension elements and nested data when the path is unchanged.

## Out of scope
Routing changes, UI controls and device transfer.
