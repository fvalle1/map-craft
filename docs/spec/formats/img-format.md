# `.gmap` bundles and `.img` vector map tiles

What MapCraft reads from the user's vector maps, and how. This page describes the layout in our own words. The decoder in `crates/gmap` is ported from QMapShack (GPL-3.0-or-later; see "Sources").

Status of each statement:
- **confirmed**: seen on the user's three maps (`CanadaW_OSM_Topo`, `Freizeitkarte_ALPS_WEST`, `OpenStreetMap Italy Topo`) or exercised by our synthetic test tiles;
- **hypothesis**: taken from the source, not yet seen in data.

All integers are little-endian. "Map units" are 1/2^24 of a full turn (360° / 16 777 216), stored as signed 24-bit numbers.

## 1. Bundle (`*.gmap` folder) — confirmed

```
Name.gmap/
  Info.xml               product description
  *.TYP, *.mdx, *_mdr/   custom style, search index (not read yet)
  Product1/              one folder per SubProduct <Directory>
    <BaseMap>/           the overview map tile (coarse levels only)
    NNNNNNNN/            one folder per tile:
      NNNNNNNN.TRE .RGN .LBL [.NET .NOD .DEM]
    <TDB file>           product index (not read yet)
```

- `Info.xml` (`MapProduct`): `Name`, `ID`, `DataVersion`, `TYP`, `IDX`, `MDR`, and one or more `SubProduct` with `Name`, `ID`, `BaseMap`, `TDB`, `Directory`. Confirmed on all three maps.
- Subfiles are loose files, not packed: each tile folder holds one file per subfile type, named `<tile>.<TYPE>`. The offsets inside each file are relative to that file. Confirmed.
- The `BaseMap` folder holds an overview tile whose levels are coarser than all detail tiles (Alps: 11–16 bits; detail tiles: 17–24). Confirmed.
- A `GMP` subfile instead of TRE/RGN/LBL marks the newer "NT" layout, which we don't read yet. Hypothesis (none of the user's maps use it).
- Default folders: `~/Library/Application Support/Garmin/Maps` and `/Library/Application Support/Garmin/Maps` on macOS. Elsewhere the user adds folders. Maps inside an application bundle (`*.app`) are never used.

## 2. `.img` container — confirmed by our test tiles; source: ported

- Byte 0: XOR mask applied to every byte of the file (0 = none).
- `0x10`: `"DSKIMG\0"`; `0x41`: `"GARMIN\0"`.
- `0x61`, `0x62`: exponents e1, e2; block size = 2^(e1+e2).
- From `0x600`: directory entries of 512 bytes. Leading entries with flag 0 are skipped; the directory runs while the flag is 1.
  - `0x00` flag, `0x01` name (8 chars), `0x09` type (3 chars), `0x0C` size (u32, set only in a part's first entry), `0x10` part number, `0x20` block numbers (u16 each).
  - The first block number × block size is the part's offset. Parts are taken as contiguous.
  - Names `MAPSOURC` and `SENDMAP2` are not map tiles.
- Files over 4 GB are refused (offsets are 32-bit).

## 3. Common subfile header — confirmed

`0x00` header length (u16), `0x02` `"GARMIN XXX"` (XXX = TRE, RGN, LBL, NET, ...), `0x0D` flags: bit 7 = locked map (refused). The common part is 0x15 bytes.

## 4. TRE: bounds, levels, subdivisions — confirmed

- `0x15`, `0x18`, `0x1B`, `0x1E`: north, east, south, west bounds (signed 24-bit map units). If east ≤ west, the tile crosses 180° and east is taken one turn further.
- `0x21`/`0x25`: TRE1 (levels) offset and size; `0x29`/`0x2D`: TRE2 (subdivisions) offset and size.
- TRE1: 4 bytes per level, coarsest first: byte 0 = level number (bits 0–3) and "inherited" (bit 7: the level has no data of its own), byte 1 = resolution in bits (1–24), bytes 2–3 = number of subdivisions. All three maps have an inherited top level. Confirmed.
- TRE2: one record per subdivision, level by level. Records of every level but the last are 16 bytes; those of the last (finest) level are 14:
  - `0` offset into the RGN data (u24), `3` content flags (0x10 points, 0x20 indexed points, 0x40 lines, 0x80 areas), `4` centre longitude (u24), `7` centre latitude (u24), `10` half width (bits 0–14; bit 15 = last of a group), `12` half height, `14` (16-byte records only) next-level index.
  - Width and height are in units of 2^(24 − bits). A subdivision's data runs to the next subdivision's start; the last one runs to the end of the RGN data area.
- When the header is at least 0x9A long and TRE7 (`0x7C` offset, `0x80` size, `0x84` record size ≥ 13) is present, TRE7 gives per subdivision the offsets of its extended areas, lines and points in RGN's extended areas. A record size other than 13 carries no usable point offsets. Confirmed (Alps: extended types present).

## 5. RGN: objects — confirmed

Header: `0x15`/`0x19` classic data offset and length; `0x1D`/`0x21` extended areas; `0x39`/`0x3D` extended lines; `0x55`/`0x59` extended points (each offset/length, if the header is long enough).

A subdivision's classic data starts with one u16 offset for each section after the first (order: points, indexed points, lines, areas). The first section starts right after these offsets.

- **Point** (8 bytes, 9 with subtype): type (1), label (u24: bits 0–21 offset; bit 22 = offset into the POI table LBL6; bit 23 = a subtype byte follows), Δlon (i16), Δlat (i16), [subtype]. Position = centre + (Δ << (24 − bits)).
- **Line / area**: type (1; lines: bits 0–5 type, bit 6 direction; areas: bits 0–6; bit 7 = 2-byte length), label (u24: bit 22 = an extra bit per vertex, bit 23 = offset into NET1), Δlon, Δlat of the first vertex (i16 each), bitstream length (1 or 2 bytes), bitstream info byte (bits 0–3 x base, 4–7 y base), bitstream.
- **Bitstream**: read LSB first. Leading sign bits: bit 0 = all x deltas share one sign, then (if so) that sign (1 = negative); likewise for y. Bits per delta = 2 + base (base ≤ 9) or 2 + 2·base − 9, plus one if the sign is stored per delta. A signed delta equal to the sign bit alone extends the next value (long jumps). Deltas are shifted by (24 − bits) and accumulated.
- **Extended objects** (types 0x10000 + type<<8 + subtype): type, subtype (bit 5 = label follows, bit 7 = extra data follows), Δlon, Δlat, then for lines/areas a length (1 byte if bit 0 set: len = (b >> 1) − 1; else u16 >> 2 − 1), info byte, bitstream with one more leading bit (set = one more bit per delta), then the label (u24) and extra data. Extra-data size from its first byte: < 0x80 → 1, < 0xA0 → 2, < 0xC0 → 3, ≥ 0xE0 → second byte (n << 1 | 1) then n bytes.
- Observed: the Alps map puts trail overlays and many roads in extended lines whose codes differ by level (e.g. "Alpine Trail (T2)" is 0x11F07 at 24 bits, 0x11F0A at 23 bits). Their meaning comes from the map's TYP file. Confirmed.
- Observed type meanings used by the built-in style (common classic codes): areas 0x4B background, 0x50 forest, 0x4D glacier, 0x3C–0x42 lakes, 0x13 buildings; lines 0x16 trail, 0x18 stream, 0x1F river, 0x20–0x22 contours (minor/intermediate/major), 0x14 railway; points 0x0100–0x11xx places, 0x6616 summit. The Alps map reuses some codes in 0x23–0x3A for other things (0x3A covers whole tiles; 0x33 named squares), so those are not drawn as water. Confirmed.

## 6. LBL: labels — confirmed (8-bit); 6-bit confirmed by test tiles

- `0x15`/`0x19` LBL1 (strings) offset and length, `0x1D` address shift (offsets are multiplied by 2^shift), `0x1E` coding: 6 = 6-bit, 9 = 8-bit, 10 = UTF-8. `0x57`/`0x5B` LBL6 (POI records). `0xAA` code page if the header is longer than 0xAA.
- All three maps: 8-bit coding, code page 1252, shift 1. Confirmed.
- A POI label (bit 22) points into LBL6; the record's first 3 bytes (bits 0–21) are the LBL1 offset.
- A road label (bit 23) points into NET1 (`0x15`/`0x19` offset/length, `0x1D` shift): up to four u24 label offsets; bit 23 marks the last one, bit 22 ends the list.
- 6-bit coding: 6-bit codes packed MSB first. 0x00 space, 0x01–0x1A A–Z, 0x20–0x29 0–9, 0x1C = symbol follows, 0x1B = lower case follows, 0x1D–0x1F separators, 0x2A–0x2F shield codes 1–6, > 0x2F end.
- Special bytes: 0x01–0x06 shields (dropped), 0x1B/0x1C abbreviation markers (dropped), 0x1D starts a second name (cut), 0x1E/0x1F shown as a space.
- Contour labels are plain numbers in feet (e.g. "8202" on the 2500 m contour); we show metres. Summit and saddle labels carry their height in metres in the text, e.g. "Dôme du Goûter (4304)". Confirmed on the Alps map.

## 7. Detail levels and scale — ours

At Web Mercator zoom z, we draw with resolution `bits = z + 9`, capped at 24. At `z + 8` bits one map unit is one pixel wide; one level finer brings in the points of interest. Each tile draws its finest non-inherited level not finer than that. The overview tile draws only when no detail tile in view has such a level; otherwise detail tiles at too coarse a scale are left out. Confirmed on the Alps map: zoom 7 and below use the overview tile, zoom 8 and above the detail tiles.

## 8. Routing from the map's own lines — measured 2026-12-15

The user's routable maps (Freizeitkarte Alps West, OpenStreetMap Italy Topo) carry NET and NOD subfiles in every tile; the Canada map's are near-empty (271 and 1 042 bytes in a sampled tile), so it is not routable. The user does not want to download routing data (decision, 2026-12-15), so MapCraft builds its routing graph from the installed map.

**Measured on the user's maps (read in place, counts only).** All line objects at full detail in a 7 × 7 km area (Liechtenstein on the Alps map, near Cuneo on the Italy map) were decoded with `crates/gmap`, and each line end was checked against every vertex of every other line:
- Paths, tracks and roads meet at exactly equal coordinates (map units). For most path and road types, 98–100 % of line ends coincide with a vertex of another line; the rest are real dead ends or lines cut by the test area's edge. Lower values belong to non-routes (fences, ditches, contours) and to service alleys, many of which are dead ends.
- So junctions can be found by equal coordinates; no geometric snapping is needed.
- Freizeitkarte puts the SAC grade in the trail label ("Alpine Trail (T3)"); the Italy map does not.
- The same road can appear twice, as a base line and an overlay line of another type with the same name and vertices (e.g. `0x08` and `0x11f19` on the Alps map). Duplicates must be merged, not doubled.
- Lines whose label goes through NET (RGN label bit 0x800000, already decoded in `rgn.rs`) are the map builder's routable roads. This is the authoritative "routable" flag; line types alone vary between map styles.

**What NET and NOD would add: research result (task 035 part B, PR #113, 2026-12-15).** One-way and access stay **unknown** when routing on a map. The public sources do not agree well enough to enforce anything.
- **Path from a line to its routing record:** an RGN line's NET label leads to a NET1 road record. NET1 records are variable length: up to four labels, a road-data byte, references back into RGN, optional address data, then a two- or three-byte NOD2 offset. NOD2 then leads to NOD1 nodes and their "Table A" rows. There is no fixed stride or absolute pointer to rely on.
- **NOD header:** NOD1 and NOD2 offset/length pairs at `0x15/0x19` and `0x25/0x29`, an alignment field at `0x21` with several observed values, and a 16-bit Table A row size at `0x23`, observed as 5 bytes.
- **Table A, five bytes: candidate meanings, all unverified.**
  - **+0…+2:** a reference into NET. The sources pack 32 bits into 24, so the mask is unresolved.
  - **+3:** speed `0x0F`, one-way `0x10`, class `0x60`. A one-way bit would also need an orientation relative to the line's direction.
  - **+4:** `0x10` = no pedestrians and `0x20` = no bicycles in one source; another reads this byte as a road identifier. A clear bit could never prove access.
- **Before enforcing any flag:**
  - check alignment and row size;
  - require a unique round trip RGN line ↔ NET1 road ↔ Table A row;
  - compare against known pedestrian-only, bicycle-only, shared and one-way roads, in both directions and on each map style, reporting aggregate counts only;
  - keep the line's original orientation through overlay merging and splitting;
  - bump the graph-cache version.

  Ambiguous matches stay unknown.
- mkgmap's source has mixed GPL-2-only and GPL-3 files and MUST NOT be read or ported (CLAUDE.md rule 5).

## 9. Not read yet

TYP styles, NET road records, NOD (see §8), DEM, MDR/MDX search index, TDB product index, NT (GMP) maps, locked maps.

## Sources

- QMapShack, `src/qmapshack/map/garmin/CGarminImg.cpp/.h`, `CGarminPolygon.cpp/.h`, `CGarminPoint.cpp/.h`, `IGarminStrTbl.cpp/.h`, `CGarminStrTbl6.cpp`, `CGarminStrTbl8.cpp`, `CGarminStrTblUtf8.cpp`, `Garmin.h` (https://github.com/Maproom/qmapshack, branch `dev`, commit 6e8a484287f6356d2e7023eee99c3ed387d19016). GPL-3.0-or-later, © 2006–2014 Oliver Eichler. Ported: sections 2, 4, 5 and 6.
- OpenStreetMap wiki, "OSM Map On Garmin/NOD Subfile Format" (revision 698792) and "NET Subfile Format" (revision 1459011), CC BY-SA 2.0: NOD header, NOD1 and Table A candidates (§8). Read for the format only; nothing copied.
- Willink (pinns.co.uk), *Exploring Garmin's IMG Format* (revision 02/03/2015), pp. 20 and 42–47, and the Pinns NET notes (pinns.co.uk/osm): NET1 records, NOD2 references and Table A (§8). Documentation only.
- Herbert Oppmann, *Garmin Image (IMG) Subfiles File Format* (2019-11-16), pp. 21–23: NOD header fields (§8). Documentation only.
- The user's own maps, read in place: header fields, level tables, label coding and type use (sections 1, 4–7). No bytes were copied.
