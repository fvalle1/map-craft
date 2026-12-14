# 026 Plan hikes and manage graphs on the desktop
Status: claimed
Owner: app agent (Codex)
Branch: task/026-route-planner (PR #60)
Depends on: 001, 004, 016 and 022 (merged)
Owns: desktop hiking profile controls, graph import and route planning sheet in crates/ui and related tests

## Goal
Plan a hike from the app without building a graph in a terminal.

## Scope
- Load an existing graph or build one in the background from a local OSM PBF. Offer to save the resulting graph without overwriting existing files.
- Adjust SAC grade, cost objective, pace, avoidance flags and polygons. Use optional HGT terrain for estimates.
- Start a route with coordinates or waypoints and optionally return to the start. Reuse the existing draft and failure behaviour.

## Acceptance
- Opening the sheet does not silently discard a draft. Invalid input cannot create a route.
- The edited profile is used for the next search and unreachable legs remain explicit. Verify a loop and the offline graph workflow.
- Include a synthetic desktop preview.

## Out of scope
Driving, graph downloads, routing on installed vector maps and changing the map decoder.
