# Desktop map and library

Run `cargo run -p mapcraft` to open or create the same library used by
`mapcraft-cli command run` and `mapcraft-cli import-legacy`.
Pass `--library ./walks.mapcraft` to either app to use another file.

| Platform | Default file |
| --- | --- |
| macOS | `~/Library/Application Support/MapCraft/library.mapcraft` |
| Linux | `$XDG_DATA_HOME/MapCraft/library.mapcraft` or `~/.local/share/MapCraft/library.mapcraft` |
| Windows | `%LOCALAPPDATA%\MapCraft\library.mapcraft` |

Camera and panel visibility follow the library. On launch the desktop app
makes a timestamped backup of an existing library. The newest
five are kept in the adjacent `Backups` directory. If the file fails its
integrity check, the app opens a separate recovery copy of the newest usable
backup and displays its filename. Open that copy with `--library` next time.
A newer schema is refused.

Select a collection to see its items on the map. The tree includes folders,
plain lists, existing smart lists, recent imports, Unlisted and Trash. The
items pane sorts by name, type, date, distance and ascent. A route without
a calculated path shows only its control points.

## Find

Open Find with Command-F (Control-F on Linux and Windows). Search library
names or notes and filter by item type. Press Enter to select the first
match across all lists. The map shows pins for the first 100 filtered
results. Spatial filters use each item's bounding-box centre. The radius
is in kilometres and can start at the map centre or the first selected item.

Enter coordinates such as `44.5, 7.25`, `44°30′N 7°15′E` or
`44°30′00″N, 7°15′00″E` to jump to a position or save a waypoint.
Command-L opens the same field. Search works offline. An external
address or place index is unavailable.

Choose **Save filters as a smart list** or press Option-Command-N to save
text and type filters. Use the Anywhere scope for these live lists.
Undo removes the list and keeps its items.

Open the command palette with Command-K. Type part of a command ID or
an abbreviation and press Enter to choose the first result. Some commands
ask for JSON arguments before they run. Escape closes either window.

## Inspector

Select an item on the map or in the sidebar. Edit its details on the right
and choose Save. Command-Z reverts the entire change, including a colour
or symbol applied to several selected items. Cancel discards unsaved edits.
Waypoints use decimal degrees and metres. Expand Symbol to search by name,
category or keyword. For a track, expand its segment and select a point to
edit its position or elevation.

Track statistics count successive samples within one segment. Time and
speed use adjacent samples with increasing timestamps. Moving time excludes
stationary intervals. Missing elevations break climbs and descents. Route
leg distances in the inspector are straight lines between via points.
With a local `--dem` folder, Elevation from DEM fills the waypoint's draft
height. Save to commit it. Custom symbols are unavailable. For a route, choose **Edit via**
and enter its new coordinates. Keep the line with straight joins or choose
an activity to recalculate. Each change can be undone in one step. Import
preserves the original line, including for motor activities.

## Controls

| Action | Input |
| --- | --- |
| Pan | Drag, arrow keys with the map focused, or hold Space while dragging |
| Select, pan or zoom box | V, H or Z |
| Add a waypoint | W, then click |
| Draw a track | T, then click points and press Enter or Finish |
| Plan a route | R, then click via points or press A at the map centre |
| Shape a route | Drag the line or a point, or press Shift-A to shape the last leg at the map centre |
| Add a straight leg | Option-click (Alt-click) or Option-A |
| Remove the last route point | Backspace |
| Save the route | Enter, double-click the destination or choose Finish |
| Measure distance and bearing | M, then click points |
| Cancel drawing and return to Select | Escape |
| Select multiple items | Shift for a range or Command to toggle |
| Jump to an item | Type its name while an item row has focus |
| Centre the map on an item | Double-click its row |
| Rename | F2 or the row context menu |
| Add items to another plain list | Drag the items to the list |
| Remove from the active plain list | Delete |
| Move to Trash | Command-Delete, or Delete outside a plain list |
| Undo or redo | Command-Z or Command-Shift-Z |
| Zoom at the pointer | Pinch, scroll, double-click or Option-double-click |
| Zoom at the centre | + or − |
| Reverse scroll direction | ⇅ in the toolbar |
| Turn the map and return to north | [ or ], then N or the compass button |
| Toggle sidebar, inspector and elevation | Command-Option-S, I or P respectively |
| Step through controls and activate | Tab, Shift-Tab and Enter |

## Planning a route

Choose **File → Plan route…** (Cmd/Ctrl+Shift+R). Choose **Direct** for straight lines between stops without a graph. For walking and cycling, drop a local graph or
`.osm.pbf` into the sheet, or enter its path. Select **Open graph** or
**Build graph**. A PBF can optionally be cached in a new graph file. Existing
files are kept. Rebuild graphs saved before cycling support from the original extract.

Use **Apply to map** for click-to-route or to recalculate an open draft.
For **Preview route**, select start and destination waypoints or enter
decimal latitude and longitude. **Return to start** adds the return leg.
Adjust the draft on the map and press Enter to save. Routing options last
for this session. **Terrain and avoidances** accepts an HGT folder and one
polygon with a latitude, longitude pair on each line.

You can also prepare the graph from the command line.

```sh
cargo run -p mapcraft-cli -- route build-graph region.osm.pbf -o trails.graph
cargo run -p mapcraft -- --graph trails.graph
cargo run -p mapcraft-cli -- route plan --profile cycling --graph trails.graph --via 0,0 --via 0,0.002 --json
cargo run -p mapcraft-cli -- route plan --profile direct --via 0,0 --via 0,0.002 --json
```

Cycling (touring) favours cycleways and signed routes. Adjust unpaved
tolerance or choose Mountain bike and set the maximum MTB scale. The models
assume 18 and 14 km/h on level ground respectively, with slower climbs and
downhill caps of 45 and 35 km/h. Hiking, Walking, Alpine and Direct estimate
walking time with Tobler's function. Use `--dem` with an HGT folder in the CLI. Uncovered sections
use flat speed and the estimate indicates partial or missing coverage.
If a leg fails, move a point, remove it, or choose **Keep straight** to accept
that leg explicitly. The saved route retains every bend even when you reopen
the library without a graph.

## Elevation and replay

Select one track to see its recorded heights. Move across the plot or the
track to locate a point on both. Use Left and Right when the plot has focus.
Drag across the profile or hold Shift while using the arrow keys to select
a range. Click the plot to clear it. **New track** copies the range as a
track with its segment boundaries, elevations and complete segment times.
The source stays intact. The copy omits sensor fields and sparse timestamps.

The dock reports distance, ascent, descent and mean grade. Height gaps
break the graph and exclude those intervals from climb totals. **Grade**
highlights slopes of at least 10% in either direction. On a track with
complete, ordered timestamps, switch between distance and elapsed time,
start or pause replay, and cycle through speeds from 1× to 100×.

For computed routes and tracks without recorded heights, pass
`--dem ./terrain` with a directory of local HGT tiles. The dock uses the
terrain surface along the path. Library paths lack bridge and tunnel flags,
so terrain heights can differ from the actual crossing. The routing tool's
time estimate still uses flat terrain.

## Map sources and storage

Switch between OpenStreetMap and OpenTopoMap with the source button. Requests
are limited to the viewport. The disk cache defaults to 256 MiB. Use
`--cache-mib` to change the limit. The layout and cache use the user config
and cache directories, respecting `XDG_CONFIG_HOME` and `XDG_CACHE_HOME`.

For a custom HTTPS source set `MAPCRAFT_TILE_URL` to a template containing
`{z}`, `{x}` and `{y}`, and set `MAPCRAFT_TILE_ATTRIBUTION` to the required
credit. For offline use pass `--tiles` with a directory containing
`z/x/y.png` or JPEG files. Local mode never falls back to web sources.
Set the attribution variable for local tiles that require credit.

### Terrain layers

Open **Layers** to display the WGS84 grid, hillshade, contours or steep
sections. Hillshade and contours use the HGT folder supplied with `--dem`.
The map credit shows the contour interval in metres and notes missing coverage.
The grid also works without terrain data.

**Steep sections** marks uphill and downhill stretches at or above the
chosen grade with a wider, outlined line. It uses recorded heights on
track segments where available. Computed route paths and track segments
without heights use the local terrain sampled at the current map scale.
Data gaps interrupt the highlights. Hiding a layer also hides its highlights.

## Headless review

```sh
cargo run -p mapcraft -- --tiles ./xyz --center 44.39,7.55 --zoom 13 --snapshot out.png
```

The command creates a PNG and an adjacent `out.accesskit.txt`. It waits for the
visible tiles and exits unsuccessfully if the map has no coverage. It uses
an in-memory library unless you supply an existing `--library` path. It accepts `--dark`. It needs
a wgpu adapter, which may be a software renderer. No display server is required.

The snapshot option `--cached-map osm` or `--cached-map topo` shows the
corresponding online source and its credits using only the local tile cache.
Missing tiles stay unavailable. This option requires `--snapshot` and cannot
be combined with `--tiles`.

To reproduce the snapshots and AccessKit reports, run the following
from the workspace root. The test generates synthetic local tiles, seeds an
isolated temporary cache for both online sources, and makes no web requests.

```sh
MAPCRAFT_SNAPSHOT_DIR="$PWD/apps/mapcraft/tests/snapshots" cargo test -p mapcraft --test it offline_snapshot
```

### Offline vector maps

Open **Layers → Base map** to see installed `.gmap` products and their coverage.
MapCraft checks the `Maps` folder beside the default library and the standard
map folders on macOS and Windows. Use **Add map folder…** to paste or drop
another folder. Reopen Layers to refresh the list. **Remove** stops scanning
a folder and leaves its files and the active map alone.

Choose a map to keep your current view. For a map marked **Not here**,
choose **Go to map** to open it and centre the view on a tile. An unavailable
map shows the reason. You can also paste or drop a `.gmap` folder or `.img`
file and choose **Open map**, then **Show coverage** to jump to it.
You can also start the desktop with `--gmap /path/to/region.gmap` or
`--vector-map /path/to/region.img`. Use
`--vector-map /path/to/network.osm.pbf` for the walking network only.

The desktop and CLI use the same reader for loose sections and packed IMG
tiles. Both use built-in styles and markers. Custom TYP styles, product
symbols, NT maps and locked products are unsupported. Some features or names
may be missing or styled differently. The map is independent of the routing
graph. No source map is copied into the library.

For local reader and renderer tests, set `MAPCRAFT_TEST_GMAP` to a single
`.gmap` bundle or a folder containing bundles. Tests read each bundle in place.

### Track tools

Select a track in the library and press **Shift+F10**, or choose **Track tools**
from its context menu. A profile selection fills in the range. The split point
uses an interior cursor or the beginning of a range. You can also enter point
numbers starting at one. Both endpoints
are included when you trim or copy a range. A split keeps the chosen point in
both halves. Simplification keeps the endpoints of every segment. Reversing
also reverses timestamps, so recorded times stay attached to their points.

Select several tracks and press **⌘J** (Ctrl+J on Linux and Windows) to create a
joined track in selection order. The originals stay in the library. Each edit
is one undo step.

The CLI command runner uses zero-based point indices across segments.
`item.reverse` takes `item`, `item.split` takes `item` and `point`, and
`item.join` takes an ordered `items` array. Use `track.trim` with `item`,
`start`, `end` and optional `copy`. Use `track.simplify` with `item` and
`max_points`. These commands currently support tracks only.

### Mounted USB storage

Start MapCraft with `--device-folder DIR` or enter the mounted folder in
**File → Receive from device**. Choose the root containing `GPX/` or
`Garmin/GPX/`. A new volume with just `Garmin/` gets a GPX directory on its
first send. Choose a file to import into **From device**. Undo removes the
import from the library and leaves the original file alone.

Select items and choose **File → Send to device** (Shift+⌘E, or Ctrl+Shift+E)
or drop them onto the Devices entry. The preview shows the point counts
before and after simplification. You can convert routes to tracks and
change the default cap of 500 points per track. Options are kept per folder
for this session. Sending writes a new dated GPX file and keeps existing files.

The same commands are available in the CLI. Replace `ITEM_UUID` with a
library item ID, and change `device.preview` to `device.send` to write the file.

```sh
mapcraft-cli command run device.preview --device-folder DIR --args '{"items":["ITEM_UUID"],"max_points":500,"routes_as_tracks":false}'
mapcraft-cli command run device.receive --device-folder DIR --args '{"file":"walk.gpx"}'
```

Only mounted GPX folders are supported. Automatic detection, MTP, FIT and
native eject are unavailable. Wait for the send to complete and eject the
volume using your operating system.
