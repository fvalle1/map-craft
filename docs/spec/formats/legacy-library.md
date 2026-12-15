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
| `T`, `R` | Track and route records. See step 3 and "Confirmed by the importer" below | ✅ |
| `C` | 30-byte record seen twice in the user's library. Purpose unknown; skipped | seen |

A reader MUST skip record types it doesn't know by using `length`. It MUST stop at `X`, or with an error at a truncated record.

**Waypoint payload (`W`):**

| Field | Encoding | Status |
|---|---|---|
| name | NUL-terminated UTF-8 | ✅ |
| (4 bytes) | zeros in every sample | seen |
| latitude, longitude | `i32` LE each, semicircles: degrees = v × 180 / 2³¹ | ✅ |
| comment | NUL-terminated UTF-8. It can contain `\n` | ✅ |
| proximity | `01` + `f64` LE when set, a single `00` when not (step 7) | ✅ layout; unit unclear (see step 7) |
| (4 bytes) | `u32` LE: 1 on waypoints the user made, 0 on waypoints made by routing (step 7) | seen |
| symbol | `u16` LE symbol code (step 7) | ✅ position; code → name table partly known |
| … | display mode, elevation, depth, address strings | to do |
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

## Step 7: symbol, activity, route copy (2026-12-15) ✅

Snapshot `legacy-snapshots/step7-colour-symbol-activity/`, compared with step 6. In the reference app the user made three new waypoints that differ only in symbol, renamed the route and changed its activity to driving, and made a copy of the route.

**Waypoint symbol ✅ (position).** The three new waypoints ("greencube", "redcube", "house") are identical apart from the name, one `u16` and their time stamps. Walking each `W` payload as name, `u32`, latitude, longitude, comment, then proximity (`01` + `f64`, or a lone `00`), the next fields are a `u32` and then the `u16` symbol code. This reading parses all 13 distinct waypoints in steps 1–7 the same way.

Symbols were confirmed from the user's screenshot of the list (`screens/legacy-step7-symbols.png`, 2026-12-15). The descriptions are ours and say what the icon shows; they are not the reference app's symbol names. MapCraft maps each code to its own symbol set (`assets/icons/symbols/symbols.json`).

| Code | Waypoint (snapshot) | Symbol in the reference app |
|---|---|---|
| 10 | house (7) | house ✅ |
| 18 | every waypoint the router made (3–7) | small dot ✅ (from the picker) |
| 141 | test waypoint (1), its copy (7) | blue flag, the default for a new waypoint ✅ |
| 146 | redcube (7) | red block ✅ |
| 148 | greencube (7) | green block ✅ |
| 258 | Elevation waypoint (6) | red heart ✅ |

The `u32` before the symbol is 1 on waypoints the user made and 0 on those the router made. It matches the class field after the name (0 for user waypoints, 8 or 12 for router-made ones), so it is probably a "user waypoint" flag.

### Symbol codes: the full picker (2026-12-15) ✅

The user sent screenshots of the reference app's symbol picker (not stored: the images are the vendor's artwork). The picker is a grid eight icons wide, and **a symbol's code is its position in the grid** (row × 8 + column, counting from 0). All six codes confirmed from saved waypoints sit exactly where that rule predicts: 10 house, 18 small dot, 141 blue flag, 146 red cube, 148 green cube, 258 red heart. The screenshots overlap, which fixes every row from 0 to 265.

The descriptions below are ours. They say what each icon shows and are not the reference app's symbol names. Brackets mark icons that were only partly visible. MapCraft maps codes to its own symbols (`assets/icons/symbols/symbols.json`). Any code outside 0–265 or not listed is kept and reported, never guessed.

| Codes | Icons, in order |
|---|---|
| 0–7 | anchor, bell, green diamond, red diamond, diver-down flag, dive flag (white/blue), dollar sign, fish |
| 8–15 | fuel pump, horn, house, knife and fork, light bulb, beer mug, skull, green square |
| 16–23 | red square, white buoy, small dot (the router's default), shipwreck, red/yellow flag, amber ball, black ball, blue ball |
| 24–31 | green ball, green/red ball, green/white ball, orange ball, red ball, red/green ball, red/white ball, violet ball |
| 32–39 | white ball, white/green ball, white/red ball, white square, radio beacon, boat ramp, tent, toilets |
| 40–47 | shower, drinking tap, telephone, H sign, information, parking, tree, picnic table |
| 48–55 | camera (viewpoint), water-skier, swimmer, dam, red square with circle, red diamond, red crossed diamond, baseball |
| 56–63 | car, deer, shopping cart, bed, pick and shovel, hiker, lorry, dark square |
| 64–71 | red flag, crossed circle, mile marker, footprints, golf ball, small dot (town), medium green ball (town), large green ball (city) |
| 72–79 | green star, Ferris wheel, bowling, car with key, car on lift, drink cup, dumbbell, film camera |
| 80–87 | museum, pharmacy bottle, pizza, letter, caravan, school bus, stadium, shopping bag |
| 88–95 | elephant, fuel station with cross, theatre masks, scales, toll barrier, bridge, office tower, gravestone |
| 96–103 | church, flag with star, yellow cross, building with clock, tall building, tank, oil pump, tunnel |
| 104–111 | beach umbrella, forest, mountain summit, aeroplane, helipad, R sign, white disc, radio mast |
| 112–119 | radio mast, hang glider, light aircraft, parachute, gold anchor, closed chest, open chest, face |
| 120–127 | faces (8) |
| 128–135 | faces (5), pig, pirate face, cowboy face |
| 136–143 | smiley, sunglasses face, face, fire hydrant, red flag, blue flag (a new waypoint's default), green flag, red pin |
| 144–151 | blue pin, green pin, red cube, blue cube, green cube, bicycle, (hidden by a tooltip in the screenshot), badge |
| 152–159 | skier, ice skate, tow truck, crossed anchor, glow stick, CG flag, (brown sign), water plants |
| 160–167 | (cliff), (dark bar), (sail), (hook), (dock), red ball, green ball, blue ball |
| 168–175 | blue gem, red oval, green oval, blue oval, red bar, green bar, blue bar, blue square |
| 176–217 | letters A, B, C, D and digits 0–9 in red, green and blue, in that order: A red at 176 … 9 blue at 217 |
| 218–223 | blue triangle, green triangle, red triangle, faces (3) |
| 224–231 | panda, (bricks), envelope, question mark, book, bus stop, building with flag, wine glass |
| 232–239 | quad bike, deer, hunting blind, red tracks, grass, birds, acorn, raccoon |
| 240–247 | cabin, squirrel, paw print, dog at tree, tree stand, pickup truck, pheasant, duck |
| 248–255 | water, dog, dog, dog at tree, sitting dog, question mark, euro note, pound note |
| 256–263 | yen note, sad face, red heart, ferry, rack railway, train, P sign, E sign |
| 264–265 | E sign with €, blue cross (last) |

**Codes in the user's real library** (counts only, read-only): 1 bell, 18 small dot (102 waypoints), 38 tent, 44 information, 45 parking, 48 camera (viewpoint), 59 bed, 69 small dot (town), 70 medium ball (town), 78 dumbbell, 80 museum, 99 building with clock, 117 closed chest, 141 blue flag (82), 229 bus stop, 261 train. All 16 are in the table.

**Route activity ✅.** A `u32` LE that ends 10 bytes before the end of the `R` payload (it starts at `len − 14`, after a `01 00` pair) holds the activity:

All 14 codes ✅ (step 10, 2026-12-15, `legacy-snapshots/step10-activities/`). The user made one route per activity, named after it. The codes do not follow the order of the reference app's activity menu, so no code may be derived from menu position.

| Value | Activity | | Value | Activity |
|---|---|---|---|---|
| 1 | driving | | 8 | mountaineering |
| 2 | motorcycling | | 9 | touring bicycle |
| 3 | walking | | 10 | mountain bike |
| 4 | bicycle | | 11 | quad bike (ATV) |
| 5 | lorry | | 12 | off-road motorcycle |
| 6 | direct (straight lines, no routing) | | 13 | motorhome |
| 7 | hiking (the user's default) | | 14 | off-road vehicle |

Codes 0 and above 14 are unknown: keep them and report them. In the user's real library, 7 routes are hiking (7) and 1 is walking (3).

Changing the activity recalculates the route, so the path, the bounding box and the turn instructions (now "drive" instead of "walk") change with it. Only that tail field identifies the activity. The header between the name and the first point did not change.

**Route name flag.** The byte right after a route's name was `01` while the name was the automatic "A to B" form. After the user renamed the route to "driving" it became `00`. The copy, still named automatically, keeps `01` and its name follows the copied endpoints.

**Check on the user's real library (read-only, counts only).** The same walk parses all 212 waypoints. They use 16 symbol codes: 1, 18 (102 waypoints), 38, 44, 45, 48, 59, 69, 70, 78, 80, 99, 117, 141 (82), 229 and 261. The 8 routes use activity 7 (seven routes) and 3 (one route). An importer needs names for at least these codes. Any other code is kept and reported as unknown, never mapped to a guess.

**Copying a route** copies its endpoint and via waypoints too, with "1" added to their names ("Lighthouse1", …). Apart from the name, each copy is byte-identical to its original, times included. An importer re-running over a library MUST NOT treat these as the same waypoint: they are separate records.

**Track colour:** not saved in step 7; see step 8.

**`FolderData.gfi`** only changed in the membership lists, for the new and renamed items.

## Step 8: track colour (2026-12-15) ✅

Snapshot `legacy-snapshots/step8-track-colour/`. The user changed only the colour of the track "test waypoint renamed to Via Porta Mondovì" and the reference app saved it.

- **Colour field.** In a `T` payload, right after the name come a `u32` (zero so far), a `01` present byte and a `u32` LE colour index. It changed from 9 to 10. The other track, untouched, keeps 9. All tracks in steps 3–7 have 9.
- **Palette ✅ (step 9, same day).** The user reported the track's colours: grey before, red in step 8, green in step 9 (`legacy-snapshots/step9-green-hiking/`). The index went 9 → 10 → 11. So the reference app's index is the public 16-colour device palette that `crates/gpx` uses for `DisplayColor`, **shifted by one**: index = palette position + 1.

  | Index | Colour | | Index | Colour |
  |---|---|---|---|---|
  | 1 | Black | | 9 | DarkGray ✅ (the grey default) |
  | 2 | DarkRed | | 10 | Red ✅ |
  | 3 | DarkGreen | | 11 | Green ✅ |
  | 4 | DarkYellow | | 12 | Yellow |
  | 5 | DarkBlue | | 13 | Blue |
  | 6 | DarkMagenta | | 14 | Magenta |
  | 7 | DarkCyan | | 15 | Cyan |
  | 8 | LightGray | | 16 | White |

  Three points (9, 10, 11) confirm the shift. The other rows follow from it and are not yet observed. Index 0 and anything above 16 are unknown: keep the raw index and report it.
- **Real library (read-only, counts only).** All 89 tracks have the present byte set. Their indices are 3 (1), 6 (1), 9 (43), 10 (7), 11 (1), 12 (2), 13 (33) and 15 (1), all within 1–16: by the table, mostly grey (43) and blue (33).
- **Side change.** The same save also turned an optional field after the bounding box from absent (`00`) into present (`01` + `f64` 0.0), making the record 8 bytes longer. Its meaning is unknown; readers must handle both forms.
- Segment files did not change. `FolderData.gfi` changed only in list membership, unrelated to colour.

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

  The first `u32` of the payload is probably the **parent folder index**: −1 for the root, 0 for "New Folder" (child of the root). Folder indices would then be the folders' order in the file. The `u32` values before the time in "New Folder" (`…, 2, 1`) may name its child lists, or hold flags. *Superseded:* the importer settled this. The first field is the folder's own id and the parent id follows the name; see "Confirmed by the importer" below.
- **Smart list "Last Week" = `I` record with list id 2.** After the name: `u32` 3 (list kind?), `u32` 0, `01`, `u32` 1, `u32` 0x0b, then zeros, `u32` 0x01412275 (unknown), `u32` 0. The rule encoding is **not decoded**. It doesn't need to be for import.
- **Smart-list members are stored ✅:** the file holds ordinary reference records with list id 2 for the route, the track and the waypoint. That's everything created this week. So the importer gets a smart list's **current members** without evaluating its rule, exactly as ux.md §13 requires (a plain list plus a note).
- **The reference record's last byte is not always 0:** one `R` reference ends in `01`. This may be a per-membership flag; still to find out.

Settled: a list's folder is recorded in both the list and the folder (see "Confirmed by the importer"). Still optional: the smart-list rule encoding, which the importer doesn't need.

## Confirmed by the importer (task 003, #20)

Building the reader confirmed the structure below. These facts hold on every record in the throwaway library and in the user's real library (212 waypoints, 8 routes, 89 tracks, 22 lists, 404 segment files) unless a count is given.

- **Header.** Both file kinds start with their magic (`MsRcf\0` or `DifGf\0`), then:
  - a `D` record with a 2-byte body;
  - an `A` record with 2 bytes, a build tag, a date and a time;
  - the creating program's name as a C string.
- **Waypoint elevation and proximity** (step 6: one waypoint saved with elevation 2000 m and proximity 1000):
  - Read backwards from the time stamps, a waypoint ends with six zero bytes, then the elevation, then a `00` that closes an optional field which is empty in every observed record.
  - The elevation is `01` + `f64` metres when it is set, or a single `00` when it isn't.
  - Proximity is the first field after the comment, as `01` + `f64`. It stored 1000.0 for 1000 km, so its unit is unclear, and it isn't imported.
  - On the user's library, 78 of 212 waypoints have an elevation (11–2608 m).
  - An all-zero value can't be told apart from "no elevation", so it is treated as unknown. So are 11 records with a different layout in this area.
- **Splitting a track** (step 6) creates two separate `T` records, each with its own segment file. It doesn't make a track with several segments, so that layout is still unobserved.
- **Waypoint times.** The two times sit at fixed offsets from the end of the record: a `01` flag and the first time, ten zero bytes, a `01` flag and the second time, then 15 more bytes. This held on 204 of 212 waypoints; the reader treats the times as optional.
- **Track `T` record:**
  - After the time come a `u32` that is always 1 (probably the segment count) and a `u32` block count.
  - Each block is a `00` byte, a bounding box (max lat, max lon, min lat, min lon), a `u32` point count and the points.
  - Then come a `u32` total point count and the segment UUID.
  - Each block's box equals its points' extremes exactly, so the reader checks every block against its box.
- **Route `R` record.** It holds a name, one byte and a `u32` point count. Each route point then holds:
  - a name and a `u32` class, which matches the class of the waypoint it refers to;
  - a country code as a C string, 4 bytes, an `i32` of −1 and 10 more bytes;
  - a *link list*: a `u32` count, the points, a `00` byte and a bounding box. The last route point has a count of 0 followed by `01`.

  Turn-instruction steps carry point lists of the same shape. Read in file order, all these lists together form the computed path, which is continuous from the first route point to the last.
- **Folder `F` record** (`FolderData.gfi`):
  - its own `i32` id (−1 for the root), a name, and its parent's `i32` id (−1 means the root);
  - a `u32` child count, then one (`u32` kind: 0 list, 1 folder; `i32` id) pair per child;
  - then a `u32`, a `00` byte, a `u32` time and a `00` byte.
- **List `I` record.** It holds a `u32` id, a name, a `u32` kind and its parent folder's `i32` id.
  - Kinds seen: 0 plain, 3 smart, 8 the "unlisted" bucket, and 4 and 5, which are probably the "recently imported" and "recently downloaded" lists.
  - **A list's folder is recorded twice:** in the list's parent field and in the folder's child list. The two agree.
- **Track segment files.** Each point is 17 optional fields, and each field is led by its own presence byte.
  - Field 0 is an `f64` elevation and field 1 a `u32` time.
  - Field 5 is an `f64`, probably temperature (14.0 seen).
  - Fields 6 and 7 are one byte each, probably heart rate and cadence.
  - With this table, every one of the 404 segment files parses exactly to its end.
- **Unknown records.** Two 30-byte records of type `C` appear in the real library. They are skipped and reported.

### Still open, with the experiment that settles each

| Question | Experiment in the reference app |
|---|---|
| Sizes of segment fields 2–4 and 8–16 | Record a track with a device that logs depth, power or other sensors, then diff |
| Tracks with several segments: is the leading `u32` the segment count, with one (blocks, total, UUID) group per segment? | Not reachable with Split, which makes two tracks. Import a GPX file whose track has two `trkseg`, then diff |
| Track colours other than grey, red and green | Set one track to blue (13), then snapshot |
| List kinds 4 and 5 | Rename the "recently imported" list, then diff |

Until these are settled, the importer reports the affected data as "not imported yet".

## Method (how to extend this doc)

Snapshots are kept in `legacy-snapshots/stepN-*/`, which is gitignored. Steps done: **1 (one waypoint)**, **2 (rename)**, **3 (route, track, list)**, **4 (folder, smart list)**, **5 (shaping point, mountaineering)**, **6 (split track, waypoint with elevation and proximity)**, **7 (symbols, driving, route copy)**, **8 (track colour)**, **9 (green track, route back to hiking)**, **10 (one route per activity)**. The test library sits near Cuneo; every decoded position lies within a few hundred metres of the step-1 waypoint.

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
- The importer's findings (task 003, PR #20), checked against the throwaway library and, read-only, the user's library.
- GPSBabel's `gdb.cc` (GPL-2.0-or-later, compatible under CLAUDE.md rule 5) was read for orientation while building the importer. Nothing was ported, as recorded in `assets/ATTRIBUTION.md`.
- A throwaway library made by the user for this purpose (`*.bclibrary`, gitignored), step 1 on 2026-12-14.
- Nothing else.
