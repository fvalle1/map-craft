# 013 Icons and visual identity
Status: claimed
Owner: visual identity agent
Branch: task/013-icons-visuals (PR #29)
Depends on: —
Owns: `assets/icons/`, `assets/brand/`, `docs/design/visual-identity.md`, `assets/ATTRIBUTION.md` (append only)

## Goal
MapCraft's own look: an app icon, toolbar and menu icons, and the waypoint symbol set, all drawn for this project. Task 011 (UI) uses them, and task 006 (UX) reviews them.

## Scope
1. **`docs/design/visual-identity.md`** (write this first and get a UX review on it):
   - name lockup;
   - a colour palette with light and dark values, ready to become 011's theme tokens, with contrast checked: text 4.5:1 and controls 3:1 on both themes, and track colours readable on the default topo tiles;
   - an icon grid (24 px, 1.5 px stroke, rounded joins) and the rules for when to use filled vs outline.
2. **App icon** (`assets/brand/`): an SVG master plus the macOS `.icns` sizes (16 to 1024 px), following Apple's current icon shape. The motif is our own: for example a contour line, a trail, a peak. It must not resemble the reference app's or any GPS vendor's logo.
3. **Toolbar and menu icons** (`assets/icons/ui/`), one SVG each:
   - tools: pan, zoom box, select, waypoint, route, track, measure;
   - import, send to device, eject, layers, search, settings;
   - panel toggles: sidebar, inspector, profile;
   - trash, restore, undo, redo;
   - list, smart list, folder, device.
4. **Waypoint symbols** (`assets/icons/symbols/`), from ux.md §4:
   - a monochrome glyph on a coloured disc, so they read on any map;
   - the set: summit, pass, hut/refuge, bivouac, shelter, spring/water, viewpoint, parking, bus stop, camp, danger, bridge, ford, junction, start, end, photo, food, toilet, info, plus generic pins in 6 colours;
   - a `symbols.json` listing each id, its English name (a translation key), its category and search keywords, for the searchable picker.
5. A **contact sheet** (`assets/icons/preview.svg` or a PNG) showing every icon at 16, 24 and 48 px on light and dark backgrounds, for review.

## Rules (clean room and licences)
- **Draw everything new.** You MUST NOT copy, trace or adapt the reference app's icons or any GPS vendor's artwork. Screenshots may be used only to check *which* concepts need an icon, never how one looks.
- **No third-party icon sets** unless their licence is compatible with GPL-3.0-or-later (CLAUDE.md rule 5; e.g. CC0, MIT or ISC sets such as Maki or Lucide). Even then, prefer our own. Every borrowed file gets a line in `assets/ATTRIBUTION.md` with its source, licence and any changes.
- **File format:** SVG sources are hand-authored or exported clean. No embedded bitmaps, no fonts as outlines from proprietary typefaces, no editor metadata.
- **Fonts:** no font files are added in this task.

## Out of scope
Code. Loading SVGs in egui belongs to task 011.

## Acceptance
- Every icon named above exists as an SVG on the 24 px grid. They are legible at 16 px, and the contact sheet shows it.
- Every palette pair used for text or controls meets the contrast ratios, with the numbers listed in `visual-identity.md`.
- Symbols carry meaning in their shape, not colour alone.
- Every file is either our own or listed in `ATTRIBUTION.md`.
- Task 006 has left a UX review comment on the PR.

## Review progress

The [identity guide](../../docs/design/visual-identity.md) was submitted
first in 5cf5e46. PR #29 includes the app mark, 24 controls, 26 waypoint
symbols, the searchable catalogue and a [contact sheet](../../assets/icons/preview.svg).
Awaiting the task 006 UX review comment before marking the PR ready.
