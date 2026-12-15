# 038 Send a map to a device
Status: open
Owner: —
Branch: —
Depends on: 005, 034 (done). Works on disk-mode units without 037.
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

## Device safety (user requirement, 2026-12-15: a unit must never be damaged)
- **Allowed paths:** read the unit's `Garmin/GarminDevice.xml`. Write a map only where that file declares maps may go: the `.img` data types with direction `InputToUnit` or `InputOutput`, usually `Garmin/`. If the file is missing or unreadable, refuse and say why.
- **Files never touched:** the unit's own map files (`gmapbmap`, `gmapprom`, `gmapdem`, `gmaptz` and their `.sum` files), and any file MapCraft did not write. The one exception is `gmapsupp.img`, after an explicit confirmation naming what is in it.
- **Confirm first:** before writing, the sheet shows the exact path, the size and the free space after the write. Nothing is written until the user confirms.
- **Free space:** at least the file size plus 10 % must be free.
- **No macOS side files:** write with no extended attributes, so no `._` AppleDouble files appear on the unit.
- **Existing GPX sending:** apply the same checks (declared path, confirmation, no side files) to the GPX send from task 028, in this task.
- **Tests:** tests and agents NEVER write to a real unit. Use stand-in folders, or copies of a unit's folder tree on the Mac.

## What a unit's installed map looks like (observed read-only, 2026-12-15)
The maps the reference app installed on a disk-mode handheld are **whole copies** of the user's `.gmap` bundles (every tile). Each is one `.img` file named after the product, e.g. `<Product>.img` in `Garmin/` on the SD card.
- **Container:** `DSKIMG`/`GARMIN` signature, no XOR, block size 32 KiB or 64 KiB. The directory starts at 0x1000, after empty entries.
- **Subfiles:**
  - per tile: TRE, RGN, LBL, NET, NOD and, where the bundle has heights, DEM;
  - one TYP;
  - one `MAPSOURC.MPS`;
  - MDR, MD2 and SRT: the on-device search index and sort table.
- **MPS records:**
  - one `L` record per tile: product and family ids, tile id, and the map, tile and area names;
  - one `P` (product), one `F` (family name) and one `V` (version and description).

For a **cut area**:
- write `L` records only for the included tiles;
- keep TYP and SRT;
- leave out MDR and MD2, because they index the whole map. Say in the sheet that searching this map on the unit is not available for a partial map.

Sending the **whole map** may copy MDR and MD2 as well.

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
  - With `MAPCRAFT_TEST_DEVICE_DIR` pointing at a **copy** of a unit's folder tree on the Mac (never a mounted unit), the full send flow writes only the new file, and every other file in the tree is unchanged, compared by hash.
  - No agent ever writes to a real unit. Whether the result is ever tried on a device is the user's own decision.
- The GUI labels the feature "preview" until it has been checked on a device.

## Out of scope
Merging tiles from several products into one file (one product per send for now). Building maps from OSM. Map unlocking of any kind.
