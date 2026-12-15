# 030 Use the shared map reader for desktop vector maps
Status: claimed
Owner: Codex
Branch: task/030-gmap-render (PR #71)
Depends on: 005 and 020 (done)
Owns: `crates/render`, reader support and tests in `crates/gmap`, vector map controls in `crates/ui/src/vectors.rs`, desktop vector map usage and tests in `apps/mapcraft`

## Goal
Use the same map reader in the desktop app and CLI. Make both local test suites accept a Maps folder or a single bundle.

## Scope
- Replace the loose section decoder in render with the gmap crate. Preserve attribution, coverage, labels and the OSM walking network.
- Use shared discovery for opt-in tests and keep application bundles excluded.
- Describe available offline formats and limitations in the desktop app.

## Acceptance
- Synthetic tests cover folder and single-bundle discovery, labelled features, visible tiles, missing coverage and malformed inputs.
- The desktop can render a product containing packed IMG data through the existing offline vector path.
- Workspace checks pass with local map variables unset. No private maps or images are committed.

## Out of scope
Custom TYP styles, product-specific symbols, locked maps and automatic library scanning.
