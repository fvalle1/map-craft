# 025 Edit tracks from the desktop and command line
Status: review
Owner: Codex
Branch: `task/025-track-tools`
Depends on: 014 and 015 (merged). 024 (review).
Owns: `crates/engine/src/tracks.rs`, `crates/ui/src/track_tools.rs`, the shared track conversion helper in `crates/engine/src/exchange`, related module and command registrations, the item context menu and keyboard integrations, the profile range copy action, track controls documentation, tests and a synthetic desktop snapshot.

## Goal
Reverse, join, split, trim and simplify tracks with a single undo step per action.

## Scope
- Implement `item.reverse`, `item.join`, `item.split`, `track.trim` and `track.simplify` for tracks. Join selected tracks in order as separate segments. Make a new track from a range on request.
- Expose the actions from the item context menu and keyboard. Use the profile cursor and range when available, with explicit point fields as a keyboard alternative.
- Preserve segment boundaries, sensor extensions, elevations and dense or sparse timestamps. Keep original IDs on undo and stable output IDs on redo.

## Acceptance
- Splitting at a point preserves total distance. Trimming keeps an inclusive range. Simplifying keeps endpoints within the point budget or rejects an impossible request.
- Invalid edits leave the library and undo history intact. GPX round trips verify per-point metadata after edits.
- Include a synthetic screenshot and accessibility tree for UX review.

## Out of scope
Route edits, the profile chart, track replay and inspector metadata fields.
