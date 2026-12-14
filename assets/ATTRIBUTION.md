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
