# 038 Send a map to a device
Status: open
Owner: —
Branch: —
Depends on: 005, 034 (done); 037 for MTP units (USB storage works without it)
Owns: an `.img` writer in `crates/gmap` (container and MPS only; map subfiles are copied unchanged), tile selection and the send-map command in `crates/engine`, the map send sheet in `crates/ui`, `mapcraft-cli map send`

## Goal
Put part of an installed `.gmap` map on a GPS unit, so the map used to plan a trip is the one on the trail (`docs/spec/ux.md` §9 "Send a map to a device"). User request, 2026-12-15.

## Scope
- **Choose the area:**
  - **Tiles for the selection:** a route or track, plus a margin (default 5 km), picks every tile it touches.
  - **Tiles in a box:** drag a box on the map.
  - **The whole map.**

  The sheet shows the chosen tiles on the map, the size in MB and the free space on the device storage.
- **Write one `.img` file:**
  - The file holds the chosen tiles' subfiles (TRE, RGN, LBL, NET, NOD, DEM; the TYP style if the bundle has one), copied byte for byte.
  - It also holds an MPS subfile naming the product and the maps, so the unit lists the map by its name.
  - Never re-encode map data.
  - Locked or encrypted maps are refused, with a plain reason. Never try to unlock them.
- **File name and place:** `Garmin/<Map name> (MapCraft).img` on the chosen storage (internal or SD card).
  - Older units read only `Garmin/gmapsupp.img`. The sheet offers that name as an option. If the file exists, it asks before replacing it, naming what is inside (read with the existing reader).
  - Never delete other map files.
- **Write safely:** write to a temporary name, then rename. Check free space before starting. Progress and cancel as in task 037.
- **Licence:** show the map's own credit in the sheet, so the user sees the terms. Free maps from the bundle the user installed only. No download.
- **CLI:** `mapcraft-cli map send --map <bundle.gmap> (--around <item id> [--margin-km N] | --bbox s,w,n,e | --all) --to <device id or folder> [--name gmapsupp]`.

## Format
- Document the writing side in a new section of `docs/spec/formats/img-format.md` (raise text in the PR; the app agent edits the spec):
  - container header, block size and FAT directory entries;
  - MPS records.
- Use public documentation only: the OSM wiki IMG pages (CC BY-SA), John Mechalas' IMG format notes, Herbert Oppmann's subfile PDF, and our own reader (`crates/gmap`, ported from QMapShack, GPL-3.0).
- Do NOT read mkgmap, gmt or cGPSmapper source, or any code under an incompatible licence. Check every licence first (CLAUDE.md rule 5).

## Acceptance
- **Round trip:**
  - A synthetic bundle (`crates/gmap/tests/it/fixture.rs`) written as `.img` reads back with our reader: the same tiles, the same objects and labels, and byte-identical subfiles.
  - A box selection includes exactly the tiles that intersect it.
- **Hostile-input sweep:** the writer rejects inconsistent inputs, such as a subfile larger than the container allows or a duplicate tile name, with an error, not a panic.
- **Never overwrite silently:** a send to a `--device-folder` stand-in never overwrites without the confirmation flag, and an existing `gmapsupp.img` survives a cancelled send.
- **Opt-in tests:**
  - With `MAPCRAFT_TEST_GMAP`: cut the area around a 10 km route from each installed map, read it back, and report tile count and size in the PR.
  - With `MAPCRAFT_TEST_DEVICE_DIR`: the user copies such a file to a real unit and confirms in the PR that it shows up and draws. Until then the PR says "not yet checked on a device".
- The GUI labels the feature "preview" until it has been checked on a device.

## Out of scope
Merging tiles from several products into one file (one product per send for now). Building maps from OSM. Map unlocking of any kind.
