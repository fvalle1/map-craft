# Hiking routes

Build one regional graph from an OSM snapshot and reuse it offline.

```sh
cargo run --release -p mapcraft-cli -- route build-graph region.osm.pbf -o region.graph
cargo run --release -p mapcraft-cli -- route plan --graph region.graph \
    --profile hiking --via 45.01,7.02 --via 45.02,7.03 --json
```

The example positions are illustrative. Supply positions inside the extract.
Omit `--json` for GPX 1.1. JSON geometry contains pairs in latitude, longitude order.
The CLI exits unsuccessfully if any leg fails. JSON retains leg diagnostics and
omits incomplete totals. GPX emits nothing on failure.

## From extract to graph

`osm::read_pbf` reads a seekable OSM snapshot twice. It collects way references
before decoding coordinates, so input order is immaterial. The reader handles
raw and zlib blocks with plain or dense nodes. It limits block sizes, checks
delta arithmetic and rejects unsupported required features. It ignores relations.
It needs node records even when ways also carry locations. This is a snapshot
reader, with no history, change files or relation-based restrictions.

`Graph::build` uses shared OSM ids as junctions. A geometric crossing alone
does not connect two trails. Missing references interrupt a way. Each edge
retains its ordered shape points. Walking edges are bidirectional.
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
a lower bound on walked distance. For time, divide by the maximum Tobler
speed of 6 km/h multiplied by pace. The traffic multiplier is always at least
one. Minimising ascent uses cumulative positive rise as the first ordering
key with a zero remaining-rise bound, then the selected weighted objective.

The estimator samples `ElevationSource` at shape points and snaps. For signed
grade g, speed in km/h is `6 * pace * exp(-3.5 * abs(g + 0.05))`. Missing
heights use the same formula at zero grade. `Stats::flat_fallback_m` records
the affected length. A bridge or tunnel interpolates height between the
ends of the original contiguous way by distance, even across junctions.
The CLI has no DEM source. It labels flat estimates and uses null for
unavailable ascent and descent.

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
leg. It remains labelled and still respects avoid areas.

## Verification

The default suite uses original synthetic data. To exercise the reader
locally with a walking extract, set `MAPCRAFT_TEST_PBF` to its path and run
`cargo test -p osm --test it local_snapshot -- --nocapture`. Keep real
extracts and derived caches outside version control. OpenStreetMap data
is © OpenStreetMap contributors, available under ODbL.
