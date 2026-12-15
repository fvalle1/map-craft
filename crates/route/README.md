# Walking, cycling and Direct routes

Select an installed routable `.gmap` in Layers, or supply a local bundle on the command line.

```sh
cargo run --release -p mapcraft-cli -- route plan --map region.gmap \
    --profile hiking --via 45.01,7.02 --via 45.02,7.03 --json
```

The planner reads the most detailed NET-backed lines around the stops.
It expands the margin from 2 km to 8 km once if a connection is missing.
Graphs are cached under MapCraft's cache directory by map file metadata,
area and format version. No download is needed. An explicit graph takes
precedence over the selected map. Direct bypasses both sources.

The map style determines the approximate road and trail classes. Walking
penalises unknown types. Cycling only uses eligible roads, tracks and paths.
Map access and one-way restrictions are unknown. Labels such as `(T4)`
set the SAC grade. Unlabelled grades default to T1, or T2 on alpine paths.
The source note reports how many grades and types were unknown across
the area and how many border endpoints had no matching tile.

Build one regional graph from an OSM snapshot and reuse it offline.

```sh
cargo run --release -p mapcraft-cli -- route build-graph region.osm.pbf -o region.graph
cargo run --release -p mapcraft-cli -- route plan --graph region.graph \
    --profile hiking --via 45.01,7.02 --via 45.02,7.03 --json
```

Use `--profile cycling --unpaved-tolerance 0.5` for touring or
`--profile mtb --max-mtb 2` for mountain biking. Tolerance ranges from 0
(strong avoidance) to 1 (no extra cost for unpaved distance). MTB scale
ranges from 0 to 6. Both profiles support `--traffic 0.0` through `1.0`.
Use `--profile direct` without `--graph` for geodesic legs anywhere.

The example positions are illustrative. Supply positions inside the extract.
Omit `--json` for GPX 1.1. JSON geometry contains pairs in latitude, longitude order.
The CLI exits unsuccessfully if any leg fails. JSON retains leg diagnostics and
omits incomplete totals. GPX emits nothing on failure.

## From extract to graph

`osm::read_pbf` reads a seekable OSM snapshot twice. It collects way references
before decoding coordinates, so input order is immaterial. The reader handles
raw and zlib blocks with plain or dense nodes. It limits block sizes, checks
delta arithmetic and rejects unsupported required features. It keeps way
members of bicycle routes on the icn, ncn, rcn and lcn networks.
It needs node records even when ways also carry locations. This is a snapshot
reader, with no history, change files or relation-based restrictions.

`Graph::build` uses shared OSM ids as junctions. A geometric crossing alone
does not connect two trails. Missing references interrupt a way. Each edge
retains its ordered shape points. Walking edges are bidirectional. Cycling honours
bicycle-specific access and direction, including contraflow exceptions.
Rebuild walking-only graphs from the original PBF before using this version.
The file contains a version marker, an Adler-32 checksum and little-endian
edge records with endpoint ids, compact flags, grade, optional structure span
and counted WGS84 positions. Load reconstructs adjacency and a balanced tree
of bounding boxes for snapping. Rebuild a cache when its extract changes.
The checksum detects accidental damage and provides no authentication.

## Costs and snapping

A click projects onto nearby eligible segments in local equirectangular
coordinates. WGS84 geodesic distance ranks the projections and enforces the
radius. Virtual endpoints let the search use either part of a split edge,
including a direct subsegment between two clicks on one edge.

A* uses the WGS84 distance to the goal. The triangle inequality makes this
a lower bound on distance. For time, divide by the activity's maximum
speed. Walking uses 6 km/h multiplied by pace. The traffic weight can only
increase the cost. Minimising ascent uses cumulative positive rise as the first ordering
key with a zero remaining-rise bound, then the selected weighted objective.

The estimator samples `ElevationSource` at shape points and snaps. For walkers on
signed grade g, speed in km/h is `6 * pace * exp(-3.5 * abs(g + 0.05))`. Missing
heights use the same formula at zero grade. `Stats::flat_fallback_m` records
the affected length. A bridge or tunnel interpolates height between the
ends of the original contiguous way by distance, even across junctions.
The CLI accepts `--dem <HGT directory>`, labels flat estimates and uses null
for unavailable ascent and descent.

Cycling starts at 18 km/h for touring and 14 km/h for MTB. Uphill speed
is divided by `1 + 20 * grade`. Downhill speed is multiplied by
`1 - 10 * grade`. After applying pace, speeds are capped at 45 and 35 km/h
respectively. Touring adds a cost per unpaved metre, independent of other
weights. Both profiles prefer cycle infrastructure and signed routes.

Direct uses walking time and samples terrain along each geodesic at 50 m
intervals or less, up to 16,384 intervals per leg. It ignores graph and
avoidance settings and stores just the endpoints.

The provisional Hiking profile optimises time at pace 1 with a 200 m radius
and a T1 ceiling. It enables the hard avoidances and applies no traffic
penalty. Untagged trails remain eligible. The traffic slider multiplies
search cost by 1 through 10 and leaves the reported time and length intact.
Explicit foot access takes precedence over general access. Seasonal avoidance
filters tagged restrictions conservatively without evaluating dates. Glacier
avoidance uses way tags. There is no spatial join with glacier outlines.
Lift and ferry travel, when enabled, have no timetable or special speed model.

## Editing and failures

`Plan` retains ordered via and shaping points and an independent mode per leg.
Moving a point replaces at most two adjacent legs. A repeated start at the
end closes a loop. Consecutive duplicates are errors. Reversing recalculates
directional costs. `from_track` samples by travelled distance for a preview.
`geometry` returns the complete line for conversion to a track, or `None`
if any leg failed.

Enabled local polygons block boundary contact, interior points and crossings.
After failure the router retries without polygons solely to distinguish
a blocked leg from missing connectivity. Only a caller can select a straight
leg in a network profile. It remains labelled and respects avoid areas.

The engine command `route.plan` accepts e.g.
`{"profile":"cycling","graph":"region.graph","via":[[45.01,7.02],[45.02,7.03]]}`.
Both route commands also accept `"map":"region.gmap"` as the graph source.
For `route.recalculate`, supply `item` (route UUID) and optionally a zero-based
`point` index and `location` pair. Omit `profile` to use a supported stored
activity. For motor activities, explicitly choose `keep` with a moved via,
`direct` or a supported routing profile. Each edit is one undoable command.

## Verification

The default suite uses original synthetic data. To exercise the reader
locally with a walking extract, set `MAPCRAFT_TEST_PBF` to its path and run
`cargo test -p osm --test it local_snapshot -- --nocapture`. Keep real
extracts and derived caches outside version control. OpenStreetMap data
is © OpenStreetMap contributors, available under ODbL.
