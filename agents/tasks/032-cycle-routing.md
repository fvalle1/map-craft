# 032 Cycle routing engine and Direct mode
Status: review
Owner: Codex
Branch: task/032-cycle-routing
Depends on: 001, 026 (done); 021 for imported activities (done, #74 and #83)
Owns: `crates/route` (graph attributes, cycling profiles, Direct mode, speed model, graph cache version), the routing commands in `crates/engine`, `mapcraft-cli route`, and the profile picker in the desktop planner

## Goal
Route bicycles as well as walkers, and add Direct (straight-line) routes, as specified in `docs/spec/ux.md` §7. Hikers often plan the approach by bike; imported routes from the reference app use cycling and Direct activities (codes in `docs/spec/formats/legacy-library.md`, step 10).

## Scope
- **Graph.** Today `Graph::build` keeps only ways open on foot (`Attributes::from_tags`). Keep every way legal for walking *or* cycling, and record per-mode access on each edge: `bicycle=*`, `access=*`, `highway=cycleway`, `cycleway*=*`, `oneway:bicycle`, `oneway` with bicycle exceptions, `highway=steps` (bicycles excluded unless `bicycle=yes` / a ramp), `surface`, `smoothness`, `mtb:scale`, and membership in signed cycle route relations (`route=bicycle`, `network=icn|ncn|rcn|lcn`). Walking results MUST NOT change: the existing route tests stay as they are.
- **Graph cache.** Bump the cache version so old cached graphs are rebuilt, not misread.
- **Profiles.** *Cycling (touring)*: prefers cycle infrastructure and signed routes, avoids unpaved and rough surfaces with a tolerance setting, avoids busy roads by the existing traffic weight. *Mountain bike*: accepts unpaved ways, with a max `mtb:scale`. Both obey bicycle access and one-way rules. Walking a bike is out of scope.
- **Time.** A cycling speed model with climbing and descent (flat speed per profile, slower uphill by gradient from the DEM, capped downhill speed). Tobler stays for walking profiles. The readout says which model was used.
- **Direct mode.** Straight geodesic segments between via points, no graph needed; elevation and time from the DEM when present.
- **Commands and CLI.** The engine's route commands accept `cycling`, `mtb` and `direct`. `mapcraft-cli route plan --profile cycling|mtb|direct`. The desktop planner's profile picker lists them.
- **Imported activities.** With 021 merged: map legacy activity codes to MapCraft profiles as in `ux.md` §7, and implement the "cannot route this activity" choice for motor activities (keep line + straight joins / Direct / pick a profile), each one undoable step. Never recalculate on import.

## Acceptance
- On a synthetic OSM extract (extend `crates/osm/tests/it/fixture.rs`; no real extracts committed):
  - a cycling route never uses a way where bicycles are not allowed (`bicycle=no`, footway without `bicycle=yes`, steps) and respects bicycle one-way rules, including contraflow exceptions;
  - with a cycleway beside a parallel busy road, touring prefers the cycleway;
  - lowering the unpaved tolerance never increases the unpaved length;
  - a Direct route between two points is one geodesic segment, even where the graph has no path.
- Existing walking route tests pass unchanged. Graph build time and memory on the user's opt-in extract are reported in the PR (not asserted).
- Unsupported cases say so in the GUI and CLI (e.g. "No cycling route: the extract has no bicycle-legal path between these points").

## Out of scope
Motor routing (dropped, `ux.md` §0), e-bike battery models, turn-by-turn instructions, public transport.
