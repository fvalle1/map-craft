# Reference-app library format (clean-room notes)

Used by the importer in ux.md §13. Everything here comes from **our own observation** of the user's library files, which were read read-only with `xxd` and small throwaway probes. So far no other project's code was consulted. Since MapCraft is GPL-3.0-or-later, readers such as GPSBabel's `.gdb` reader MAY be studied under CLAUDE.md rule 5, after checking their licence. Any source used goes under *Sources*.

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

## Routes (`R`) and tracks (`T`): step 3

Step 3 made a 3-point route through the reference app's router, a track created alongside it, and a list holding the route and the waypoint.

- **Waypoints made by routing:** the route's end and via points that didn't already exist became `W` records of their own ("Lighthouse", "Via Porta Mondovì"). The 4-byte field after a waypoint's name is not always 0: values 0, 8 and 12 were seen. It is probably a waypoint class or flags.
- **`R` route record (10 542 bytes for 3 route points):**
  - starts with the route name (NUL-terminated);
  - contains the **computed geometry**: about 570 `i32` semicircle pairs, i.e. the router's path between route points;
  - contains turn instructions as text ("Turn left onto …").

  The importer keeps the route points, and keeps the geometry as the route's cached path, so the route draws without re-routing. The instructions are dropped. The exact layout of route points vs geometry is **to do**.
- **`T` track record ✅ (layout of the point list):**
  - name (NUL-terminated), then flags;
  - an overall bounding box (`i32` max lat, max lon, min lat, min lon);
  - an `f64` LE that is probably the track length in metres (2888.75);
  - a `01` + `u32` Unix time;
  - then the **coordinates in blocks**. Each block is `u32` count (≤ 100), then `count` × (`i32` lat, `i32` lon) semicircles, then that block's bounding box. Blocks of 100 + 43 points were seen; adjacent blocks seem to share their boundary point.
  - then `u32` **total point count** (142), then the **segment file name**: a NUL-terminated UUID string that matches `TrackSegments/<UUID>`.
- **`TrackSegments/<UUID>`, the per-point attributes ✅:**
  - after the common header, `u32` point count (142, matching the `T` record);
  - then one entry per point, in the same order, with optional fields each prefixed by a `00`/`01` presence byte: elevation as `f64`, time as `u32` Unix. The rest is still to decode (depth? temperature?).
  - **The file holds no coordinates.** Positions come from the `T` record, and the two are joined by index.

  This explains why the user's real segment files showed times and elevations but no positions.

## `FolderData.gfi`

After the common header comes the same record chain as `AllData.gdb` (`u32` length, `u8` type). There is **no** `EndOfFile` record.

- **Record `F` (folder):**
  - `i32` parent (−1 for the root);
  - name (`"My Collection"`);
  - `i32` −1;
  - a `u32` list count (1 → 2 after a list was added);
  - more fields still to decode;
  - a `u32` Unix creation time.
- **Record `I` (list):** `u32` **list id**, then the name, then fields still to decode. Id 0 is "Unlisted Data", and user lists are numbered from 1 ("test list").
- **Item references ✅:** one record per membership. The record type is the item's type letter (`W`, `R`, `T`), and the payload is:
  - `u32` **list id**;
  - the item name, NUL-terminated;
  - `u32` 0.

  In step 3 the route and the waypoint point to list 1, and the track points to list 0 (Unlisted). This matches what the user did. The new route waypoints have **no** reference at all: they are in the collection but aren't listed under "Unlisted Data". "Unlisted" is therefore not "every item outside a user list", and the importer must handle unreferenced items itself, e.g. as "Not in any list".
- **Reference by name ✅:** a rename (step 2) rewrites the reference's name. Membership must be resolved by joining on (type, name) against `AllData.gdb`. If two items of a type share a name, the importer reports the clash and doesn't guess.

**Step 4: folder and smart list.** A list folder "New Folder" was created and "test list" moved into it. A smart list "Last Week" was created. `AllData.gdb` was byte-identical to step 3: folders and lists live only in the `.gfi` file.

- **Folders are `F` records,** in file order: the root first, then "New Folder". After the name, a folder carries:
  - `i32` −1;
  - `u32` 2;
  - several `u32` fields;
  - a `00` byte;
  - a `u32` Unix creation time;
  - a `00` byte.

  The first `u32` of the payload is probably the **parent folder index**: −1 for the root, 0 for "New Folder" (child of the root). Folder indices would then be the folders' order in the file. The `u32` values before the time in "New Folder" (`…, 2, 1`) may name its child lists, or hold flags. **Hypothesis:** confirm with a second folder holding a different list.
- **Smart list "Last Week" = `I` record with list id 2.** After the name: `u32` 3 (list kind?), `u32` 0, `01`, `u32` 1, `u32` 0x0b, then zeros, `u32` 0x01412275 (unknown), `u32` 0. The rule encoding is **not decoded**. It doesn't need to be for import.
- **Smart-list members are stored ✅:** the file holds ordinary reference records with list id 2 for the route, the track and the waypoint. That's everything created this week. So the importer gets a smart list's **current members** without evaluating its rule, exactly as ux.md §13 requires (a plain list plus a note).
- **The reference record's last byte is not always 0:** one `R` reference ends in `01`. This may be a per-membership flag; still to find out.

To do: which bytes link a list to its folder; the smart-list rule encoding (optional).

## Method (how to extend this doc)

Snapshots are kept in `legacy-snapshots/stepN-*/`, which is gitignored. Steps done: **1 (one waypoint)**, **2 (rename)**, **3 (route, track, list)**, **4 (folder, smart list)**. The test library sits near Cuneo; every decoded position lies within a few hundred metres of the step-1 waypoint.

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
