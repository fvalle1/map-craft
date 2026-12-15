# MapCraft roadmap

The UX source of truth is `docs/spec/ux.md`; section numbers below refer to it. A milestone is done when its acceptance criteria pass headless, through engine commands or `mapcraft-cli`.

Status checked 2026-12-15 against `agents/tasks/`; numbers are task files.

| Milestone | Scope | Status |
|---|---|---|
| **M0 Foundations** | Cargo workspace, `geo`, CLI skeleton, CI (fmt, clippy, test) | done; CI in `.github/workflows/ci.yml` (#72) |
| **M1 Migrate and see** | Library (SQLite, lists, folders, Trash, undo) §2; GPX import/export with device extensions (`formats/gpx-extensions.md`); **import from the reference app** §13 (waypoints, lists and tracks first, then routes, photos, symbols); map view with OSM tile layers §3; status bar and search over the library §8 | mostly done (tasks 002, 003, 011, 014, 015, 017, 022, 027). Open: legacy photos, symbols, track colours and route activities (021) |
| **M2 Inspect and edit** | Inspector §4; docked elevation profile §5; track tools (split, join, trim, simplify, reverse); our own symbol set; settings window §10; menus and palette (`menus.md`) | mostly done (013, 019, 023, 024, 025, 027). Open: settings window §10 |
| **M3 Your maps** | `.gmap` / `.img` reader (clean room, `formats/img-format.md`), several maps at once, map info sheet; hillshade from map heights | in progress: one reader for desktop and CLI, packed and unpacked maps (005, 030). Open: several maps at once, map info sheet, TYP styles, hillshade |
| **M4 Hiking routing** | Routing graph from OSM PBF; profiles with SAC limit and avoidances §7; cycling profiles and Direct mode (032); inline planning and Plan Route… §6; DEM elevation, Tobler time estimate, steep sections; find along route | mostly done (001, 004, 016, 018, 026, 029): SAC limit, inline and Plan Route…, DEM, steep sections. Cycling profiles and Direct mode done (032). Open: find along route; routing data download |
| **M5 Devices** | USB-storage devices, send/receive, per-device options §9; FIT courses; MTP devices (pure Rust) | started: mounted GPX folders (028). Open: FIT courses, MTP |
| **M6 Extras** | Geotag photos; map pictures and printed reports; multi-day plans; 3D terrain | not started |

## Open questions

- The library formats still need differential observation for colours, symbols and activities (task 021, `formats/legacy-library.md`).
- **Imagery for devices (later, not scheduled).** The reference app's paid imagery service needs a subscription tied to one device. Connecting a device lets the app check that subscription; it doesn't make the imagery free. MapCraft won't use that service. Possible later features:
  - show `.jnx` files the user already owns as a local overlay;
  - export openly licensed aerial imagery (e.g. swisstopo, IGN BD ORTHO, basemap.at, CC BY regional orthophotos) as KMZ Custom Maps, with attribution and the source's rate limits respected.

  Still to check: bulk-download terms for each source, and the official per-device Custom Maps limits.
