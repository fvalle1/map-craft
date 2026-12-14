# 027 Offline library search, smart lists and command palette
Status: claimed
Owner: Codex
Branch: `task/027-find` (PR #66)
Depends on: 010, 011, 012 and 019 (merged)
Owns: `crates/ui/src/search.rs`, Find menu, search shortcuts and pins, smart list creation command in the engine, coordinate parsing in geo, related tests and desktop documentation

## Goal
Find an item or position, save reusable library filters and browse commands without requiring network access (UX §8 and §11).

## Scope
- One field for library names, notes and typed WGS84 positions. Select results, show them on the map or add a waypoint at a coordinate.
- Save supported search filters as live smart lists with undo.
- Search engine command IDs and show shortcuts and implementation status. Expose both search and the palette through Find and the keyboard.

## Acceptance
- Find a library item by a word in its notes while offline. Coordinate formats resolve consistently and reject invalid positions.
- Smart lists follow library changes and support undo. The palette lists every catalogue entry and keeps unavailable commands explicit.
- Verify with synthetic keyboard, accessibility and engine tests.

## Out of scope
External geocoding, new map indexes, device search and route planning.
