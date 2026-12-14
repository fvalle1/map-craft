# 024 Map-linked elevation dock
Status: claimed
Owner: Codex
Branch: task/024-profile (PR #54)
Depends on: 004, 010, 011 milestone B and 012 (merged)
Owns: `crates/ui/src/profile.rs`, the profile dock and keyboard hooks in the desktop shell, the desktop `--dem` option, corresponding tests, snapshots and controls documentation

## Goal

Explore a selected hike on the map and its elevation profile together, including the distance, climb and descent of a chosen section.

## Scope

- Display recorded heights for a selected track and support a local HGT directory for routes and tracks without heights. Preserve gaps and segment boundaries.
- Link the profile cursor and map marker in both directions. Support keyboard navigation and range selection, labelled grade shading, distance and elapsed time axes, and timed replay.
- Show range statistics in the dock. Create a track from a range with a single undoable engine command. Keep the original track intact.

## Acceptance

- Moving along a line on the map and moving across its profile locate the same samples. Dragging a range highlights that part of the track.
- Subrange climbs sum to total ascent. Copying preserves segment breaks. Missing heights and incomplete timestamps do not create elevations, speeds or elapsed times.
- Verify with synthetic inputs, offline snapshots and AccessKit reports. Ask task 006 for UX review.

## Out of scope

Track split and trim commands (task 025), in-place changes to source tracks, automatic terrain downloads and inference of bridge or tunnel flags that the library does not store.
