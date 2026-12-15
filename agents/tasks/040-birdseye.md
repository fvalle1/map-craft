# 040 BirdsEye imagery in MapCraft (read-only, never to a device)
Status: open
Owner: —
Branch: —
Depends on: 034 (map folders), 030 (base map in the app)
Owns: a new `crates/jnx` (L1, no egui), the BirdsEye overlay in `crates/render`/`crates/ui` (Maps window), the folder scan in `crates/engine`, `mapcraft-cli jnx info`

## Goal
Show the user's own BirdsEye images (`.jnx`) inside MapCraft: their coverage, and, if the user opts in, the imagery as a map layer (`docs/spec/formats/jnx.md`). User request, 2026-12-15: **work with BirdsEye images, but do not put them on the device.**

## Hard rules
- **Read only:** never write, modify, copy or export a `.jnx` file. Never send imagery to a device, and add no code path that could. No JNX writer, and no KMZ or image-map export of this imagery.
- **Cache:** decoded tiles live in memory only, with no disk cache.
- **Devices:** reading `.jnx` from a mounted unit is allowed (read only). Tests never touch a real unit.
- **Fixtures:** no real imagery in fixtures. Tests build synthetic `.jnx` files with small JPEGs the test draws itself.

## Scope
- **`crates/jnx`:**
  - parse the header, level table and tile index (`jnx.md`);
  - `tile(level, index) -> jpeg bytes`, with the missing start marker restored;
  - bounds via `geo`;
  - typed errors, and every offset and size checked against the file length.
- **Discovery:**
  - folders: the map folders from task 034, the reference app's library `JnxFiles` folder if it exists, and any mounted unit's `Garmin/BirdsEye` (read only);
  - list them in the Maps window under *BirdsEye imagery*, with name, area, levels and copyright.
- **Coverage outlines:** on by default. Draw outlines only, never imagery.
- **Imagery layer:**
  - off by default, behind the one-time licence sheet in `jnx.md`;
  - pick the level whose scale best fits the zoom, and decode only the visible tiles, in the background;
  - draw above the base map and below overlays;
  - the opacity slider uses theme tokens;
  - add the copyright strings to the map credit.
- **CLI:** `mapcraft-cli jnx info <file>` prints bounds, levels, tile counts and the copyright. There is no command that extracts or exports tiles.

## Acceptance
- A synthetic `.jnx` with three levels: the parsed bounds and tile counts match what the test wrote. A decoded tile has the size the index declares.
- Choosing a level: zooming in never picks a coarser level.
- Hostile-input sweep (`crates/jnx/tests/it/hostile.rs`): truncated files, offsets past the end, huge tile counts and a bad JPEG cause no panic and no unbounded allocation.
- UI test: the imagery layer stays hidden until the licence sheet is accepted, and the credit includes the file's copyright once it is shown.
- A test asserts that nothing is written: after scanning and rendering, every scanned folder's files have unchanged hashes and modification times, and no new files exist.
- Opt-in test: with `MAPCRAFT_TEST_JNX_DIR` pointing at a **copy** of the user's files on the Mac, every file parses. Report counts in the PR, with no places, names or imagery.

## Out of scope
Writing or sending imagery, downloading imagery, and building image maps from our own maps (a possible later task, decided separately).
