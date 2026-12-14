# Routing test data

The synthetic PBF generator in `crates/osm/tests/it/fixture.rs` and the small graphs in
`crates/route/tests/it/` are original MapCraft test data. Their coordinates, identifiers
and tags are invented. No map extract or external artwork is embedded.

## Desktop map fixtures

The contours, woodland, water and paths in the two Stage A screenshots under
`apps/mapcraft/tests/snapshots/` are synthetic. MapCraft's test in
`apps/mapcraft/tests/it/main.rs` generates these XYZ tiles from mathematical
functions. The coordinates select tile addresses only. There are no downloaded
map tiles, user data or bundled typefaces in the fixtures. The tile tests in
`crates/tiles/tests/it/` generate their own small raster images locally.
