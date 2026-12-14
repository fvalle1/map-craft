# MapCraft roadmap

The UX source of truth is `docs/spec/ux.md`; section numbers below refer to it. A milestone is done when its acceptance criteria pass headless, through engine commands or `mapcraft-cli`.

| Milestone | Scope | Status |
|---|---|---|
| **M0 Foundations** | Cargo workspace, `geo`, CLI skeleton, CI (fmt, clippy, test) | in progress (`feat/routing`) |
| **M1 Migrate and see** | Library (SQLite, lists, folders, Trash, undo) §2; GPX import/export with device extensions (`formats/gpx-extensions.md`); **import from the reference app** §13 (waypoints, lists and tracks first, then routes, photos, symbols); map view with OSM tile layers §3; status bar and search over the library §8 | not started |
| **M2 Inspect and edit** | Inspector §4; docked elevation profile §5; track tools (split, join, trim, simplify, reverse); our own symbol set; settings window §10; menus and palette (`menus.md`) | not started |
| **M3 Your maps** | `.gmap` / `.img` reader (clean room, `formats/img-format.md`), several maps at once, map info sheet; hillshade from map heights | not started |
| **M4 Hiking routing** | Routing graph from OSM PBF; profiles with SAC limit and avoidances §7; inline planning and Plan Route… §6; DEM elevation, Tobler time estimate, steep sections; find along route | engine started early (`feat/routing`) |
| **M5 Devices** | USB-storage devices, send/receive, per-device options §9; FIT courses; MTP devices (pure Rust) | not started |
| **M6 Extras** | Geotag photos; map pictures and printed reports; multi-day plans; 3D terrain | not started |

## Open questions

- The library formats need more differential observation before the importer can do routes and the folder tree (`formats/legacy-library.md`).
- Vector OSM rendering vs raster tiles for M1: start with raster tiles (simplest), and move to our own vector renderer in M3 alongside `.img` rendering.
