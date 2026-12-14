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

**Record chain ✅.** After the common header, the file is a sequence of records:

```
u32 LE  length   // payload length; it excludes these 4 bytes and the type byte
u8      type     // ASCII letter
[length] payload
```

Walking the chain from the end of the header lands exactly on the end of the file. This holds for both the user's library and the step-1 snapshot.

| Type | Meaning | Status |
|---|---|---|
| `W` | Waypoint | ✅ |
| `V` | 2-byte record after the data (`00 01`). Purpose unknown; possibly a version or flags | seen |
| `E` | 8 zero bytes. Purpose unknown | seen |
| `X` | End of file. Payload `"EndOfFile\0"` | ✅ |
| `T`, `R`, … | Track and route records. Not yet observed | — |

A reader MUST skip record types it doesn't know by using `length`. It MUST stop at `X`, or with an error at a truncated record.

**Waypoint payload (`W`):**

| Field | Encoding | Status |
|---|---|---|
| name | NUL-terminated UTF-8 | ✅ |
| (4 bytes) | zeros in every sample | seen |
| latitude, longitude | `i32` LE each, semicircles: degrees = v × 180 / 2³¹ | ✅ |
| comment | NUL-terminated UTF-8. It can contain `\n` | ✅ |
| … | flags, symbol, display mode, elevation, depth, address strings | to do |
| two timestamps | `u32` LE Unix seconds (UTC), each preceded by a `01` "present" byte | ✅ encoding. In step 1 both equal the creation moment, and **a rename (step 2) changes neither**. So the second one is not a "last edited" time; it may be a display or "last used" time, still to find out |

**Step 2 (rename) ✅:** only the name bytes and the record length changed. The length grew by exactly the added characters. Every other byte, times included, is identical. A rename doesn't rewrite the record's identity, because the record has no id field.

**Step 1 check:** a waypoint "test waypoint" at N44° 23.372′ E7° 32.869′, as shown in the reference app. It decodes to 44.389538, 7.547812: exact to the displayed 0.001′. Its comment was filled automatically with the nearest address. Its times decode to the moment it was created (2026-12-14 21:04:51 UTC).

## Track segments (`TrackSegments/<UUID>`)

- After the common header comes a `u32` LE that is probably the **point count** (`0x060c` = 1548 in a 44 953-byte file, so about 29 bytes per point).
- Points look like a repeated structure. Each is roughly 28–29 bytes, so fields may be optional. Seen in each point:
  - `01` + `f64` LE: plausibly **elevation in metres** (1327.96 in the sample);
  - `01` + `u32` LE: **Unix time** (2023-06-28, increasing by a few seconds per point) ✅ for time;
  - zero padding.
- **Open question:** where latitude and longitude sit in each point. They weren't found as non-zero `i32` semicircles in the first points; the next probe should test whether the leading 8 bytes are lat/lon and the elevation lies elsewhere.
- **Open question:** how a segment file is linked to its track record in `AllData.gdb`. The UUID file name presumably appears in the track record.

## `FolderData.gfi`

The common header is followed by the same record chain as `AllData.gdb` (`u32` length, `u8` type). Step 1 (one waypoint, no lists) holds:

- **Record `F` (folder):**
  - `i32` parent = −1;
  - name `"My Collection\0"`;
  - `i32` −1;
  - child counts or ids (`01 00 00 00`, …);
  - a `u32` Unix time (2026-12-14 21:04:12 UTC, when the library was created).
- **Record `I` (list):**
  - payload length 35;
  - name `"Unlisted Data\0"`;
  - `i32` −1;
  - counts and flags (still to decode).
- **Item references ✅:** separate records follow their list, with the same chain layout. A reference record has type `W` (the item type) and this payload:
  - `u32` 0;
  - the item name, NUL-terminated;
  - `u32` 0.

  Items are referenced **by (type, name)**, not by an id. The rename in step 2 rewrote the reference's name and length to match. The gfi file has **no** `EndOfFile` record: the chain simply ends at the end of the file.

**Importer consequence:** list membership has to be resolved by joining on (type, name) against `AllData.gdb`. If two items of a type share a name, the importer reports the clash and doesn't guess.

To determine from steps 3–4: track references; list records with items; nesting; smart-list rules.

## Method (how to extend this doc)

Snapshots are kept in `legacy-snapshots/stepN-*/`, which is gitignored. Steps done: **1 (one waypoint)**, **2 (rename)**.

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
- A throwaway library made by the user for this purpose (`*.bclibrary`, gitignored), step 1 on 2026-12-14.
- Nothing else.
