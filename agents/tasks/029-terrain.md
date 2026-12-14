# 029 Terrain and coordinate layers
Status: claimed
Owner: Codex
Branch: task/029-terrain (PR #62)
Depends on: 004 and 011 (merged), 024 (merged)
Owns: `crates/ui/src/terrain.rs`, terrain hooks in the map, desktop shell and Layers controls, related tests, desktop controls documentation and snapshots

## Goal
Read terrain and locate steep stretches directly on the desktop map without changing the base map.

## Scope
- Add independent hillshade, contours, steep sections and WGS84 grid controls to Layers. Use the same local HGT terrain as the elevation dock.
- Highlight grades above a user-selected threshold on visible routes and tracks. Use recorded track heights when available. Keep gaps and segment breaks intact.
- Keep terrain sampling off the UI thread. Report missing coverage and include layer credits.

## Acceptance
- Synthetic terrain shows predictable contour crossings and distinct shading on opposing slopes. Missing samples leave gaps.
- A higher grade threshold highlights fewer or equal stretches. Hidden routes and tracks have no steep overlay.
- The grid follows camera rotation, pan and zoom. Layers have labelled keyboard controls, a synthetic offline snapshot and an AccessKit report for task 006 UX review.

## Out of scope
Downloading terrain, reading heights from map bundles, grids other than WGS84 and 3D terrain.
