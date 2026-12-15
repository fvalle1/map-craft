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
