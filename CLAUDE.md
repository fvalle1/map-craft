# MapCraft

MapCraft is an open-source, pure-Rust trip planner for hikers. It follows on from a discontinued desktop GPS-planning app, which this file calls "the reference app". That app ships only for Intel and will stop running once Rosetta is gone. MapCraft lets you keep a library of waypoints, routes and tracks. It reads and writes GPX, shows offline maps and calculates hiking routes.

- **Primary target:** native Apple Silicon on macOS 28. Development happens on macOS 27 / arm64.
- **Secondary:** Linux and Windows SHOULD keep building. Platform-specific code goes behind `cfg` and a portable fallback.
- **Model:** a clean-room rebuild, the way LightCraft was rebuilt from a well-known photo app. We copy *behaviour* described in a spec. We never copy code, assets or wording.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. When you depart from a SHOULD, say so and why.

## Clean room

1. You MUST NOT open, run, disassemble or read any file inside the reference app's install (`/Applications/Garmin BaseCamp.app`). That includes its resources, nibs, icons, XSDs, stylesheets and templates.
2. Behaviour comes only from `docs/spec/`: the user's screenshots and notes, rewritten as behaviour descriptions in our own words. A spec says *what* happens, never *how* the reference app implements it.
3. You MUST NOT copy the reference app's icons, artwork, colours, layouts or text. Design our own UI that meets the spec.
4. You MUST NOT read GPL, LGPL or AGPL source code. Examples: mkgmap, QMapShack, GPSBabel, BRouter, cgpsmapper and their forks. The `.img`/`.gmap` reader is written only from public format *documentation* (prose and tables). Each source used is recorded in `docs/spec/img-format.md`.
5. Trademarks: user-visible text, crate names, commands and UI MUST NOT use "Garmin", "BaseCamp" or other companies' product names. Describe features in our own words. File formats may be named by their file extension (".gmap", ".img", ".fit") where users need them to find their files.
6. Every asset and fixture MUST be our own work or openly licensed, with provenance recorded in `assets/ATTRIBUTION.md`. OSM-derived data needs ODbL attribution.
7. The user's own map bundles (configured via settings; on this machine the default is `~/Library/Application Support/Garmin/Maps`) MAY be read by opt-in local tests at runtime. They MUST NOT be copied into the repo or into fixtures.

## Features (priority order)

1. **Library**: collections and lists that hold waypoints, routes and tracks. Stored in SQLite, with import history and undo.
2. **GPX 1.0/1.1** import and export. Unknown extensions are preserved, so a file survives a round trip intact. Read-only import of `.fit` and `.tcx` comes later.
3. **Map view** with pan/zoom, drawn from OpenStreetMap PBF extracts and offline tile packs.
4. **`.gmap`/`.img` reader** for the user's existing OSM-based topo maps. Vector layers (points, lines, polygons, labels) and their style files are read only from public documentation.
5. **Elevation** from DEM tiles (SRTM / Copernicus HGT or GeoTIFF): elevation profiles, total ascent and descent, and filling in missing elevations.
6. **Hiking routing**: A* over a footpath graph built from OSM. The cost model combines distance, slope via Tobler's hiking function, `sac_scale`, `highway`, `trail_visibility` and `access` tags. Routing works offline, with user-adjustable profiles.
7. **Track tools**: statistics, split, join, trim, reverse, simplify (Douglas–Peucker) and time/speed analysis.
8. **Device transfer**: read and write the `GPX/` folder of a GPS device mounted as USB mass storage.

Unfinished or partial features MUST say so in the GUI and in CLI output. Never present a placeholder as success.

## Layout (proposed; update as crates land)

Layers: a crate depends only on crates in lower layers.

- L0
  - `geo`: coordinates, datums, Web Mercator, geodesic distance and bearing
  - `units`
- L1
  - `gpx`: parse/write, extension passthrough
  - `osm`: PBF reading, tag model
  - `gmap`: `.gmap` bundle and `.img` container reader
  - `dem`: elevation tiles and interpolation
  - `tiles`: offline tile packs and tile cache
- L2
  - `route`: graph build, cost profiles, A*
  - `library`: SQLite store, collections
  - `render`: map rasteriser and styles
- L3
  - `engine`: state, registered commands, undo/redo, background tasks
- L4
  - `ui`: egui/eframe
  - `mcp`: automation server
- Apps
  - `mapcraft`: the desktop app
  - `mapcraft-cli`: import, export, route, stats, render and `mcp`
- Tooling
  - `testkit`: test helpers
  - `xtask`: tooling

Nothing below L4 depends on egui, eframe, winit or rfd. Panels change state only through engine commands. As a result, every feature also works headless, through the CLI and automation interface. `mapcraft-cli mcp` MUST refuse to start without explicit read and write roots, and MUST refuse file access outside them.

## Rules for code

- Rust only: no handwritten JavaScript or TypeScript, no Tauri, Electron or webview.
- Non-test code SHOULD NOT panic: no `unwrap`, `expect` or indexing that can panic on input. Parsers return errors on hostile input.
- Crate roots carry `#![forbid(unsafe_code)]`. The exceptions are modules listed here, each `unsafe` block with a `// SAFETY:` comment. (None yet. Likely candidate: a macOS-only module that calls Apple frameworks through `objc2`.)
- Dates and times use `chrono`; don't hand-roll calendar or UTC math. Geodesy goes in `geo`, not inline.
- Fix what a lint reports. Don't silence it with `allow` or a lint-config edit. Crates use `[lints] workspace = true`.
- Dependencies SHOULD be permissively licensed (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, Unicode). No GPL-family crates. Note a new dependency's licence in the change that adds it.
- Colours, sizes and fonts come from theme tokens.
- The UI works fully by keyboard, using egui focus (`request_focus`). Controls expose accessible names. Colour is never the only signal.
- Keep secrets, personal paths and personal data out of code, logs and fixtures.

## Tests

- A test guards a behaviour that a plausible change could break. Test behaviour, not wiring, constants or library code.
- Assert relations ("route avoids the closed path", "ascent increases", "round trip is identical") rather than exact numbers we chose, or timings.
- A bug fix adds a test that fails without it. A crash fix also adds its input to the crate's hostile-input sweep. GPX, PBF, `.img` and DEM parsers each have one.
- Integration tests: one binary per crate, `tests/it/main.rs`.
- Tests that need the user's local maps are opt-in (an env var pointing at the map folder). They skip with a clear message when it is unset.
- Never delete, weaken, `#[ignore]` or skip a test to make a check pass.

## Commands

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run --release -p mapcraft`: desktop app
- `cargo run --release -p mapcraft-cli -- <command>`: headless use

Replace this list with `cargo xtask ...` entries once they exist. Status and priorities live in `ROADMAP.md`. `plan/` is an optional, gitignored notebook.

## Working with the user

- The user provides screenshots of the reference app and suggestions. Save screenshots under `docs/spec/screens/`, each with a short behaviour note in `docs/spec/`, in our own words. Screens are reference for behaviour, not for visual copying.
- Ask before anything a new commit cannot undo: publishing, releasing, pushing, deleting branches or spending money.
- Don't commit scratch files or agent-tool files (`.claude/`, `.cursor/`).
