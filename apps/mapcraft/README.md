# Stage A desktop map

Run the window with `cargo run -p mapcraft`. The app uses eframe and wgpu,
a system typeface and the system light or dark preference. The panels start
empty. This stage displays raster maps and has no library or engine wiring.

## Controls

| Action | Input |
| --- | --- |
| Pan | Drag, arrow keys with the map focused, or hold Space while dragging |
| Select pan or zoom box | H or Z |
| Zoom at the pointer | Pinch, scroll, double-click or Option-double-click |
| Zoom at the centre | + or − |
| Reverse scroll direction | ⇅ in the toolbar |
| Turn the map and return to north | [ or ], then N or the compass button |
| Toggle sidebar, inspector and elevation | Command-Option-S, I or P respectively |
| Step through controls and activate | Tab, Shift-Tab and Enter |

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

## Headless review

```sh
cargo run -p mapcraft -- --tiles ./xyz --center 44.39,7.55 --zoom 13 --snapshot out.png
```

The command creates a PNG and an adjacent `out.accesskit.txt`. It waits for the
visible tiles and exits unsuccessfully if the map has no coverage. It uses
a clean layout, ignores saved user preferences and accepts `--dark`. It needs
a wgpu adapter, which may be a software renderer. No display server is required.

To reproduce both snapshots and reports with original synthetic data, run
the following from the workspace root.

```sh
MAPCRAFT_SNAPSHOT_DIR="$PWD/apps/mapcraft/tests/snapshots" cargo test -p mapcraft --test it offline_snapshot
```
