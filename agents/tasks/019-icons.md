# 019 Toolbar icons and waypoint symbols
Status: claimed
Owner: Codex
Branch: `task/019-icons` (PR #48)
Depends on: 011 and 013 (merged)
Owns: icon loading and display in `crates/ui`, toolbar controls and waypoint rendering, related tests and desktop snapshot updates

## Goal
Use MapCraft's original artwork for tools, panel controls and waypoints.

## Scope
- Embed and render the original SVGs from `assets/icons` in light and dark themes.
- Read `symbols/symbols.json` to resolve waypoint names and ids. Give unknown or missing symbols a visible fallback without modifying library data.
- Keep toolbar names, keyboard operation and AccessKit state. Keep waypoint selection visible.

## Acceptance
- Tool and panel icons use the original SVGs. They remain legible on both themes and have accessible names.
- Known waypoint symbols and the fallback render on the map. Tests exercise catalogue resolution and rendering.
- Review headless snapshots with synthetic map and library data.

## Out of scope
New artwork, editing waypoint symbols, the full inspector, platform app packaging and menu redesign.
