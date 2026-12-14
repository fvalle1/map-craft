# 016 Click-to-route on the desktop map
Status: claimed
Owner: Codex
Branch: task/016-click-route (PR #43)
Depends on: 001, 010, 012 and desktop milestone B (merged)
Owns: desktop Route tool in `crates/ui/src/routing.rs`, the related hooks in the map, tools, overlays and desktop shell, `--graph` in `apps/mapcraft`, and the corresponding tests and screenshots

## Goal

Plan a hike directly on the map with the graph built by the CLI and see its computed path before and after saving.

## Scope

- Load a local routing graph with `--graph`. Use the Hiking profile and communicate when elevation is unavailable.
- Use Route (R) to place via points, drag the draft line to shape the path, and explicitly choose straight legs.
- Show a live distance and time estimate. Explain missing graphs and failed legs.
- Finish through the engine so library storage, selection and undo work like other map tools.

## Acceptance

- The path follows a synthetic trail's bends immediately and after reopening the saved route.
- Moving a shaping point changes only adjacent legs. Backspace removes the last point. Enter or double-click finishes a valid route.
- Failed legs have a visible reason. No straight fallback is saved without an explicit user choice.
- Include synthetic snapshots and accessibility reports, and ask task 006 for UX review.

## Out of scope

File exchange, graph construction, routing profile editing and the full route inspector.
