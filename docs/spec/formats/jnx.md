# BirdsEye imagery (`.jnx`): what MapCraft reads

User request, 2026-12-15 (task 040): work with the user's BirdsEye images inside MapCraft. **MapCraft never writes `.jnx` files, and never puts imagery on a device.**

## What the files are (observed read-only, 2026-12-15)
- Three user files from a BirdsEye subscription were checked, reading headers and tile indexes only. No imagery was copied.
- **Header:** format version 4. Bounds are four signed 32-bit values in units of 180°/0x7FFFFFFF. There is a level count, a product id and a z-order.
- **Levels:** three per file, with scale values 76437, 4777 and 1194. Each level entry ends with a UTF-8 copyright string, here a satellite-imagery credit.
  - Coarsest level: 1 to 76 tiles.
  - Finest level: 24 to 1,677 tiles.
- **Tiles:**
  - each tile has its own bounds, pixel width and height (up to 256 × 256), data size and file offset;
  - the data is a JPEG stream without its start-of-image marker (it begins `FF E0`), so a reader adds `FF D8` before decoding;
  - edge tiles are smaller than 256 px.
- **Areas:** each file covers a small area, from about 1 km² to about 12 × 8 km.
- **Where they live:**
  - on a unit, `Garmin/BirdsEye/*.jnx` on internal memory or the SD card;
  - in the reference app's library, a `JnxFiles` folder.

## What MapCraft does
1. **Coverage:** every `.jnx` file found in the chosen folders is outlined on the map, from the header alone. Hovering shows its name, size, zoom levels and copyright.
2. **Imagery layer (opt-in):** Maps ▸ *BirdsEye imagery* shows the user's own files as a raster layer, with the finest level that fits the zoom.
   - **First use:** a sheet says the imagery comes from the user's subscription and may be licensed for particular devices and software only. It asks the user to check their terms. Nothing is shown until the user turns it on.
   - **Credit:** the copyright string of every visible file is added to the map credit.
3. **Read-only everywhere:** `.jnx` files are read in place and never modified, copied, exported or sent to a device. Decoded tiles may be cached in memory only, never on disk.

## Not in scope
- Writing `.jnx` or any image-map format.
- Putting imagery on devices.
- Downloading imagery.
- Version 3 files: read them if the public documentation covers them; otherwise list them as unsupported.

## Sources
- Read-only observation of three of the user's files (headers, level tables, the first tile index entry of each level). No image data, places or names were copied into the repo.
- Public descriptions of the JNX layout, to be found and checked by task 040. Check each source's licence before reading any code: QMapShack is GPL-3.0-or-later, so it may be read and ported with attribution under CLAUDE.md rule 5.
