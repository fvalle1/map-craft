# Routing test data

The synthetic PBF generator in `crates/osm/tests/it/fixture.rs` and the small graphs in
`crates/route/tests/it/` are original MapCraft test data. Their coordinates, identifiers
and tags are invented. No map extract or external artwork is embedded.

# Reference-app library importer test data (`crates/legacy`)

The byte buffers in `crates/legacy/tests/it/synth.rs` are assembled by the tests themselves, in
the layout described in `docs/spec/formats/legacy-library.md`. Their names, coordinates and
times are invented. No bytes were copied from any real library or from the reference app.

GPSBabel's `gdb.cc`/`gdb.h` (https://github.com/GPSBabel/gpsbabel, GPL-2.0-or-later per the
file headers) were read for orientation on the older MapSource layout. No code was ported or
copied from them.

## MapCraft visual identity

The app mark in `assets/brand/MapCraft.svg`, the toolbar and waypoint drawings
in `assets/icons/`, the symbol catalogue and the contact sheet are original
MapCraft work, licensed with the project under GPL-3.0-or-later. The ICNS
contains PNG renders of that mark. No artwork, screenshots, icon sets or
typefaces were imported. The contact sheet uses live text with local font
fallbacks.

## README artwork

The alpine panorama in `docs/images/alpine-banner.jpg` was generated with
OpenAI ImageGen for the MapCraft README and encoded as a JPEG. It depicts
an imaginary landscape. The four trail markers reuse MapCraft’s original
start, junction, summit and end symbols from `assets/icons/symbols/`.

## Desktop map fixtures

The contours, woodland, water and paths in the two Stage A screenshots under
`apps/mapcraft/tests/snapshots/` are synthetic. MapCraft's test in
`apps/mapcraft/tests/it/main.rs` generates these XYZ tiles from mathematical
functions. The coordinates select tile addresses only. There are no downloaded
map tiles, user data or bundled typefaces in the fixtures. The tile tests in
`crates/tiles/tests/it/` generate their own small raster images locally.

## Desktop library overlays

The Part B screenshots and AccessKit reports in `apps/mapcraft/tests/snapshots/`
use the same synthetic terrain as Stage A. The names, points, track heights,
dates and list structure in `apps/mapcraft/tests/it/main.rs` and
`crates/ui/tests/it/library_ui.rs` are invented for these tests.

## DEM test data

`crates/dem/tests/it/` creates original synthetic height grids and profiles
from constants and mathematical functions. No terrain data was downloaded.

## Online source credit previews

`map-osm.png` and `map-topo.png` under `apps/mapcraft/tests/snapshots/`
show the credits for the built-in online sources. The underlying images use
the same original synthetic terrain and library data as the local previews,
loaded from an isolated cache. No map tiles were downloaded.

## GPX app exchange

The GPX strings in `crates/engine/tests/it/exchange.rs`,
`crates/ui/tests/it/library_ui.rs` and `apps/mapcraft-cli/tests/it/main.rs`
are synthetic MapCraft examples. The coordinates, names and sensor readings
are invented. No GPS logs or personal files were used.

## Local vector map rendering

The synthetic landscape, labels and loose sections under `crates/render/tests/it`
are original test inputs. No map files are distributed. The renderer is original
Rust informed by the public [format overview](https://imgforge.garmin.allfabox.fr/en/reference/garmin-img-format/)
and observations of a [Freizeitkarte download](https://www.freizeitkarte-osm.de/garmin/en/westeuropa.html).
The application displays source credits from the installed product. The OSM
network view uses © OpenStreetMap contributors (ODbL).

## Desktop route planning

The routing graphs in `crates/ui/tests/it/library_ui.rs` and
`apps/mapcraft/tests/it/main.rs` use invented paths. The `map-route` and
`map-route-failed` snapshots and AccessKit reports use MapCraft's original
synthetic terrain. No OSM extract or personal track was used.

## Desktop notification example

The two session messages in the notifications preview are invented for the
synthetic desktop library. The opt-in migration test does not save images or
write the source data to the repository.

## Elevation dock

The profile screenshot and AccessKit report in `apps/mapcraft/tests/snapshots/`
use the same synthetic terrain and an invented walk with generated heights
and times. The HGT grid and track tests in `crates/ui` use synthetic data.

## Track editing
The track tools screenshot and AccessKit report use the desktop test's
invented walk, generated heights and synthetic terrain. The GPX samples in
the engine track tests were generated for MapCraft.

## Mounted device GPX transfer

The device preview and AccessKit report use the synthetic desktop library,
a temporary folder and an invented device name. All GPX transfer samples
are generated from invented data in MapCraft tests.

## Terrain layers

The terrain screenshot and AccessKit report in `apps/mapcraft/tests/snapshots/`
use a synthetic HGT tile generated in `apps/mapcraft/tests/it/main.rs` from
the same mathematical landscape as the MapCraft raster fixtures. No external
elevation data or map files are distributed.
## Desktop route planner

MapCraft generated the planner screenshot with the synthetic map and library
above. Graph preparation tests reuse the invented OSM extract generated in
`crates/osm/tests/it/fixture.rs`.

# `.gmap` / `.img` reader (`crates/gmap`)

- **Ported code.** QMapShack, https://github.com/Maproom/qmapshack, branch `dev`, commit
  6e8a484287f6356d2e7023eee99c3ed387d19016. Licence: GPL-3.0-or-later (checked in each file
  header). © 2006–2014 Oliver Eichler.
  - `CGarminImg.cpp/.h` → `crates/gmap/src/img.rs`, `tre.rs`, `part.rs`, parts of `rgn.rs`
    and `lbl.rs`: the `.img` directory, TRE levels and subdivisions, RGN section offsets,
    LBL/NET header fields.
  - `CGarminPolygon.cpp`, `CGarminPoint.cpp`, `Garmin.h` → `crates/gmap/src/rgn.rs`: point,
    line and area decoding, the delta bitstream, extra-data sizes.
  - `IGarminStrTbl.cpp`, `CGarminStrTbl6.cpp`, `CGarminStrTbl8.cpp`, `CGarminStrTblUtf8.cpp`
    → `crates/gmap/src/lbl.rs`: string tables, 6-bit coding, NET1 and LBL6 indirection.
  - What changed: rewritten in Rust; bounds-checked reads instead of pointer casts; errors
    instead of exceptions; lazy per-subdivision reads instead of whole-subfile reads; code
    pages through `encoding_rs`; QMapShack's drawing, TYP and marine code were not ported.
- **Test tiles.** `crates/gmap/tests/it/fixture.rs` builds tiny tiles in the documented layout.
  Names and coordinates are invented; no bytes come from any real map.
- **Fonts.** None bundled. Labels use a font found on the system at run time.

## Desktop product maps

The render integration tests reuse the synthetic tiles from
`crates/gmap/tests/it/fixture.rs` with an invented source notice. The desktop
uses the shared GPL-3.0-or-later reader credited above.

## Installed-map routing

The two-tile network in `crates/gmap/tests/it/fixture.rs` is original
MapCraft test data. The road records, names and coordinates are synthetic.
The route, engine, desktop and CLI tests share this generator.

## FIT import

The FIT writer in `crates/fit/tests/it/fixture.rs` generates original synthetic
records for the parser, engine, desktop and CLI tests. No device files were
copied. The reader uses [fitparser 0.12.0](https://crates.io/crates/fitparser/0.12.0)
under the [MIT licence](https://github.com/stadelmanma/fitparse-rs/blob/7980f4599e01109aff3d0fc2dee1ae520cb4b6e5/LICENSE).
