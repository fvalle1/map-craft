# 011 Desktop UI: window, map view and panels
Status: claimed
Owner: desktop UI agent
Branch: task/011-accessibility
Depends on: 001, 010 and 012 (done)
Owns: `crates/tiles`, `crates/ui`, `apps/mapcraft`

## Goal
The MapCraft desktop window on Apple Silicon macOS. The UX source of truth is `docs/spec/ux.md`, and the screen-level detail is in `docs/spec/screens.md`, which task 006 keeps up to date. Technical notes are in `docs/design/app-architecture.md` (UI section).

## Scope

**Milestone A: a map you can use. No engine or library needed.**
- **`tiles` crate:**
  - XYZ raster tile sources, configurable, defaulting to OpenStreetMap and OpenTopoMap;
  - a disk cache with a size cap (ux.md §10 Storage);
  - fetching on background threads, with in-flight de-duplication.
  - **Tile servers' usage rules:** send a real `User-Agent` ("MapCraft/<version>", no personal data), respect cache headers, never bulk-download areas, and show each source's attribution on the map.
- **Map widget** in `crates/ui`, reusing `geo` for Web Mercator:
  - Pan by drag, arrow keys and Space-hold. Zoom with the trackpad, the scroll wheel (direction setting), +/−, and double-click / ⌥-double-click (ux.md §3).
  - Shows the tile layers, scale bar, north and compass button, attribution line, and the cursor coordinates in the status bar.
  - Keeps centre and zoom across resizes.
- **Window shell** (ux.md §1): toolbar, left sidebar (two stacked panes), map, docked bottom panel and right inspector. Every panel except the map can be collapsed, the layout is remembered, and the panels start out empty.
- **Theme:** tokens for colours, sizes and fonts (light and dark, following the system). No literal colours in panels.
- **Accessibility:**
  - AccessKit roles and names for every control;
  - keyboard focus order sidebar → map → profile → inspector (ux.md §11, §12);
  - the map exposes a summary node.
- **Debug flags** (design notes): `--snapshot <png>`, `--center lat,lon`, `--zoom z`, and `--tiles <dir>`, which uses a local folder as the tile source so runs need no network.

**Milestone B: real data.** This needs 010 (library, PR #5) and 012 (engine).
- The sidebar tree and items pane read from the library through the engine.
- Waypoints, routes and tracks are drawn on the map, with hit-testing and selection.
- Every action goes through engine commands, never by writing to the library directly.

**Later:** the inspector (§4) and the elevation profile panel (§5). These are separate tasks once B lands.

## Out of scope
- The engine and command registry (012).
- The library (010).
- Routing UI beyond drawing (a later task).
- `.img` rendering (M3).
- Changes to `docs/spec/`: ask task 006 in your PR.

## Acceptance
- **Milestone A:**
  - `mapcraft --tiles <fixture dir> --center 44.39,7.55 --zoom 13 --snapshot out.png` writes an image with the map, scale bar and attribution, with no network access.
  - Collapsing and re-opening a panel keeps the map centre and zoom, and the layout survives a restart (ux.md §1 Accept).
  - Every control is reachable by keyboard, and the accessibility tree names every control. Check it alongside each screenshot.
  - The tile cache never grows past its cap.
  - Tile tests run against a local tile source only.
- **Milestone B:** ux.md §2 and §3 acceptance items that involve the UI.
- **For every UI PR:** attach `--snapshot` images, and ask task 006 to review the UX before marking it ready.

## Part B progress

PR #22 carries forward the window from closed PR #12. It adds library
navigation, map data, selection, editing through the engine, undo and backup
recovery. The branch includes local snapshot fixtures and AccessKit reports.
Task 006 reviewed the merged work in PRs #12 and #22. The engine does not yet expose device-specific
queries, smart-list creation or an independent restore-from-Trash command.


## Accessibility follow-up

The toolbar comes first in keyboard and AccessKit traversal. Active tool,
panel visibility and scroll direction are exposed in the tree. Local light
and dark snapshots and both built-in online source previews use synthetic
tiles. Each image in `apps/mapcraft/tests/snapshots/` has a matching
AccessKit report. Task 006 UX review of these changes is pending.
