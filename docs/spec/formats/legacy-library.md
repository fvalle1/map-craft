# Reference-app library format (clean-room notes)

Used by the importer in ux.md §13. Everything here comes from **our own observation** of the user's library files, which were read read-only with `xxd` and small throwaway probes. No GPL source was consulted: GPSBabel has a `.gdb` reader, so it is off-limits, as are QMapShack and others. If any public, non-GPL description of the format is used later, list it under *Sources*.

Status: **early.** The confirmed facts are marked ✅. Everything else is a hypothesis to test by differential observation (see *Method*).

## Files

Under `~/Library/Application Support/Garmin/BaseCamp/`:

| Path | Magic | Role |
|---|---|---|
| `Database/<ver>/AllData.gdb` | `MsRcf` | Waypoints, routes, track headers |
| `Database/<ver>/FolderData.gfi` | `DifGf` | List / folder tree |
| `Database/<ver>/TrackSegments/<UUID>` | `MsRcf` | Points of one track segment, no extension |
| `*.bak` next to the two main files | same | Previous version, written by the app |
| `Database/<ver>/Adventures/*.adb` | directory | Not imported |
| `Database/<ver>/GeocacheLogs/<UUID>` | ? | Not imported |
| `GeotaggedPhotos/*.jpeg` | JPEG | Imported as photo waypoints |
| `JnxFiles/` | — | Raster imagery, not imported |

The observed `<ver>` is `4.8` (app 4.8.13).

## Common header ✅

Every file starts with the same layout (offsets in hex):

| Offset | Bytes | Meaning |
|---|---|---|
| 0x00 | 5 ASCII + NUL | Magic: `MsRcf` or `DifGf` |
| 0x06 | `02 00 00 00` | Probably a format version |
| 0x0a | ... | Sub-header: `44` (`'D'`), version-ish bytes, then `'A'` |
| 0x14 | `"buildy\0"`, date string NUL, time string NUL | Build stamp, e.g. `Mar 29 2023`, `16:05:41` |
| ~0x30 | `"BaseCamp\0"` | Creator application name |

Records start right after the creator string. Don't hard-code 0x39: scan past the third NUL-terminated string after `buildy`.

## Records in `AllData.gdb`

Hypothesis, consistent with the first record seen:

- `u32` little-endian record length, then a `u8` record type, then the payload.
  - Example: length `0xd0`, type `'W'` (0x57) = waypoint. Other expected types (`R` route, `T` track, `L` link, `V` end marker) are unconfirmed.
- **Waypoint payload, start:**
  - NUL-terminated UTF-8 name ✅ (e.g. accented characters decode correctly as UTF-8);
  - 4 zero bytes;
  - then **latitude and longitude as `i32` LE "semicircles"** (degrees = value × 180 / 2³¹) ✅. Checked: the first waypoint decodes to 44.52 N, 8.60 E, which matches its comment "Tiglieto, Liguria, Italia".
- Then, unconfirmed:
  - the comment string (NUL-terminated; it can contain `\n`);
  - address parts as several NUL-terminated strings (city, region, country seen);
  - flags, elevation and depth;
  - a symbol id (`u16`?);
  - display mode;
  - time;
  - a link / URL list.

## Track segments (`TrackSegments/<UUID>`)

- After the common header comes a `u32` LE that is probably the **point count** (`0x060c` = 1548 in a 44 953-byte file, so about 29 bytes per point).
- Points look like a repeated structure. Each is roughly 28–29 bytes, so fields may be optional. Seen in each point:
  - `01` + `f64` LE: plausibly **elevation in metres** (1327.96 in the sample);
  - `01` + `u32` LE: **Unix time** (2023-06-28, increasing by a few seconds per point) ✅ for time;
  - zero padding.
- **Open question:** where latitude and longitude sit in each point. They weren't found as non-zero `i32` semicircles in the first points; the next probe should test whether the leading 8 bytes are lat/lon and the elevation lies elsewhere.
- **Open question:** how a segment file is linked to its track record in `AllData.gdb`. The UUID file name presumably appears in the track record.

## `FolderData.gfi`

After the common header:

- a record holding `ffff ffff` (no parent?) followed by `"My Collection\0"` (the root) ✅;
- then arrays of small `u32` values, probably child folder/list ids and item references into `AllData.gdb`.

To determine: list names, nesting, smart-list rules, and how items are referenced (index or id).

## Method (how to extend this doc)

1. **Use the free before/after pair:** `AllData.gdb` and `.bak` are the same size in the current library and differ in a few bytes. `cmp -l` shows which fields change on an ordinary save.
2. **Differential observation**, which the user does in the reference app on a throwaway library (Settings ▸ Library ▸ New Library):
   - create one waypoint at known coordinates;
   - change one field at a time (name, symbol, elevation, comment);
   - make one 3-point route and a 3-point track;
   - create a list and a folder; move items between them.

   Copy the files after each step and diff them.
3. **Write a field down here only once two independent observations agree.** Mark it ✅.
4. **Fixtures:** only the synthetic throwaway library from step 2, never the user's real library. The fixtures go in `crates/legacy-import/tests/fixtures/`, with their origin recorded in `assets/ATTRIBUTION.md`.

## Sources

- The user's own library files, observed 2026-12-14 (read-only).
- Nothing else.
