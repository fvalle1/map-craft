# 023 Editable inspector and track statistics
Status: claimed
Owner: Codex
Branch: `task/023-inspector` (PR #58)
Depends on: 012 and 019
Owns: `crates/engine/src/inspector.rs`, `crates/ui/src/inspector.rs`, inspector registration and keyboard focus, track colour rendering, symbol search metadata, related tests and desktop documentation

## Goal
Inspect the current selection, edit its properties through undoable engine commands and display track statistics from recorded samples (UX §4).

## Scope
- Waypoint name, decimal coordinates, elevation, notes, searchable symbols and item metadata.
- Route properties and via points, track properties, segment information and statistics.
- Multi-select controls for common fields, including a fixed palette for tracks.

## Acceptance
- Changing waypoint coordinates moves the point on the map. Undo restores it.
- A colour change on multiple tracks is a single undo step. Invalid input changes no items.
- Track statistics respect segment boundaries and gaps. Time and speed figures require timestamps.
- Keyboard controls have accessible names. Tests use synthetic data.

## Out of scope
Custom symbol file import, route recalculation, DEM setup, alternative coordinate formats and separate track-editing tools. Show unavailable actions honestly.
