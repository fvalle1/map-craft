# 020 Local vector map rendering
Status: claimed
Owner: app agent (Codex)
Branch: task/020-vector-render (PR #40)
Depends on: 001 and 011 stage A (merged)
Owns: `crates/render`, local vector tile sources in `crates/tiles`, desktop vector map activation and its tests

## Goal
Draw decoded geographic features as offline tiles in the desktop app. Provide the rendering side of the .gmap integration without taking over the separately claimed reader.

## Scope
- Define a provider for decoded feature batches and draw land, water, paths, roads, contours, points and labels with Web Mercator placement and the app's map colours.
- Connect the renderer to the existing tile workers, desktop map and offline snapshot path. Provide a working OSM walking network source while the .gmap decoder is pending.
- Keep source attribution visible. Report unsupported formats and absent coverage.

## Acceptance
- Render a synthetic trail, area and point with a label. Check layer order, neighbouring tile alignment, coverage, invalid requests and a desktop screenshot.
- Changing the map preserves the camera. No private map data is required or committed.

## Out of scope
Task 005 owns the .img reader, product discovery and format notes. Loose TRE, RGN and LBL sections in unpacked products can be rendered separately. Packed .img loading needs that reader.
