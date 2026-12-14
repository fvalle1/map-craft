# 005 `.img` map format spec (docs only)
Status: open
Owner: —
Branch: —
Depends on: —
Owns: `docs/spec/formats/img-format.md`

## Goal
A clean-room description of the `.gmap` bundle and `.img` container that is good enough to draw the user's OSM-based topo maps (ROADMAP M3). It is written so that a different agent can implement it.

## Scope
- The `.gmap` bundle layout (`Info.xml`, product folders, tiles), observed on the user's maps in `~/Library/Application Support/Garmin/Maps` (read-only).
- The `.img` container and its subfiles (TRE, RGN, LBL, NET, NOD, DEM, TYP). Sources: public documentation, our own hexdump observation, and the code of open-source `.img` readers whose licence is compatible with GPL-3.0-or-later. QMapShack, GPXSee and HighCamp are candidates; check each licence first (CLAUDE.md rule 5). Record every source with its licence.
- List the open questions and what is enough for a first renderer (points, lines and polygons at one zoom level, with labels).

## Out of scope
Any code. The reader is a later task. Because the project is GPL, that task may port a compatible open-source reader instead of writing one from this spec alone, and this doc then says which parts were ported.

## Acceptance
- Every field in the doc is marked confirmed or hypothesis, and has a source.
- The user's three maps are described: bundle layout and tile counts.
