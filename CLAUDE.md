# MapCraft

MapCraft is an open-source, pure-Rust trip planner for hikers. It follows on from a discontinued desktop GPS-planning app, which this file calls "the reference app". That app ships only for Intel and will stop running once Rosetta is gone. MapCraft lets you keep a library of waypoints, routes and tracks. It reads and writes GPX, shows offline maps and calculates hiking routes.

- **Primary target:** native Apple Silicon on macOS 28. Development happens on macOS 27 / arm64.
- **Secondary:** Linux and Windows SHOULD keep building. Platform-specific code goes behind `cfg` and a portable fallback.
- **Model:** a clean-room rebuild, the way LightCraft was rebuilt from a well-known photo app. We copy *behaviour* described in a spec. We never copy code, assets or wording.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119. When you depart from a SHOULD, say so and why.

## Clean room

1. You MAY read the reference app's **resource** files (`/Applications/Garmin BaseCamp.app/Contents/Resources`: `.strings`, `.xsd`, `.json`, `.plist`, nib structure). You MAY also run the app, and read the user's library files. All of this is for learning *what* the app does and *how its data is stored*.
2. You MUST NOT disassemble, decompile or read the reference app's executables or frameworks (`Contents/MacOS`, `Contents/Frameworks`). You MUST NOT copy its code, icons, images, fonts, map data (including the bundled basemap `.gmap`) or verbatim UI text into the repo.
3. What you learn goes into `docs/spec/`, in our own words. A spec says *what* happens, never *how* the reference app implements it. List every source in `docs/spec/README.md` ("Sources").
4. Design our own UI to meet the spec. Don't reproduce the reference app's icons, artwork, colours or layouts.
5. **Open-source code.** MapCraft is licensed **GPL-3.0-or-later** (`LICENSE`). These rules protect that licence. They are separate from the rules about the reference app (1–4), which stay as they are.
   - You MAY read, port and reuse code under licences compatible with GPL-3.0-or-later:
     - GPL-3.0-only, GPL-3.0-or-later and GPL-2.0-or-later;
     - LGPL-2.1+/3.0 and AGPL-3.0;
     - MPL-2.0 and Apache-2.0;
     - MIT, BSD, ISC, Zlib and Unicode.

     Examples of projects worth studying: QMapShack, GPXSee, GPSBabel, `swiftcamp`, `HighCamp`.
   - You MUST check each project's exact licence, from its LICENSE file and file headers, **before** reading its code. Code under incompatible licences MUST NOT be copied or ported: **GPL-2.0-only**, CDDL, EPL-1.0, proprietary or unlicensed code. If unsure, ask in your PR first.
   - Ported or copied code keeps its original copyright and licence notice in the file header. It gets a line in `assets/ATTRIBUTION.md` (project, URL, licence, files, what changed), and the PR says so.
   - Code that is **GPL-3.0-only** (e.g. GPXSee) makes the combined program distributable under GPLv3 only. That is acceptable, but say so in the PR.
   - Ideas and behaviour may always be learned from READMEs and user docs, whatever the licence.
6. **File formats:** we MAY implement the reference app's file formats for interoperability. They are documented from public schemas and from our own observation of the user's files, in `docs/spec/formats/`, each with its sources. The `.img`/`.gmap` reader follows `docs/spec/formats/img-format.md`. The library importer follows `docs/spec/formats/legacy-library.md`.
7. **Trademarks:** crate names, command ids and general UI MUST NOT use "Garmin", "BaseCamp" or other companies' product names; use `legacy` in code. There are two exceptions. User-visible text MAY name the reference app where it identifies an **import source** (e.g. "Import from Garmin BaseCamp library…"). File formats MAY be named by extension (".gmap", ".img", ".fit").
8. Every asset and fixture MUST be our own work or openly licensed, with provenance recorded in `assets/ATTRIBUTION.md`. OSM-derived data needs ODbL attribution.
9. The user's own data stays local:
   - map bundles (default `~/Library/Application Support/Garmin/Maps`);
   - the reference-app library (`~/Library/Application Support/Garmin/BaseCamp`);
   - screenshots in `docs/spec/screens/`, which are gitignored.

   Opt-in local tests MAY read them at runtime through env vars (`MAPCRAFT_TEST_GMAP`, `MAPCRAFT_LEGACY_LIBRARY`). They MUST NOT be committed or copied into fixtures.

## Features (priority order)

The UX source of truth is `docs/spec/ux.md`, with menus and command ids in `docs/spec/menus.md`. Milestones are in `ROADMAP.md`.

1. **Library**: folders, lists and rule-based smart lists of waypoints, routes and tracks, with Trash and undo, stored in SQLite (§2).
2. **GPX 1.0/1.1** import and export. Unknown extensions are preserved, and the device extensions are handled as in `docs/spec/formats/gpx-extensions.md`. KML, FIT, TCX and CSV come later.
3. **Import from the reference app's library**: lists, waypoints, routes, tracks, photos and symbols, read-only and re-runnable (§13).
4. **Map view** with layers: one base map (the user's `.gmap` maps, OSM-rendered, or tile sources), plus overlays: hillshade, contours, grid, coverage, steep sections (§3).
5. **Inspector side panel** and a **docked elevation profile** linked to the map (§4, §5).
6. **Elevation** from DEM tiles (SRTM / Copernicus HGT or GeoTIFF): profiles, ascent and descent, filling in missing elevations.
7. **Hiking routing**:
   - inline click-to-route snapped to trails, plus "Plan route…";
   - profiles with a max SAC grade and avoidances;
   - avoid areas;
   - Tobler time estimates (§6, §7).
8. **Track tools**: statistics, split, join, trim, reverse, simplify and time/speed analysis.
9. **Search**: the library, offline places and POIs, coordinates, find along route (§8).
10. **Devices**: USB-storage GPS units first, MTP later (§9).
11. **Command palette (⌘K)** over every engine command.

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
- Dependencies MUST have a licence compatible with GPL-3.0-or-later (see Clean room, rule 5). Pure-Rust crates are preferred over C libraries. Note a new dependency's licence in the change that adds it.
- Every crate sets `license.workspace = true`.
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


**Version.** The app has one version, in `[workspace.package]` of the root `Cargo.toml`. Every change to the app raises its patch number (0.1.1 → 0.1.2) with `scripts/bump-version.sh`; docs-only changes don't. Releases stay weekly, on Mondays, and ship whatever version `main` has then (user decision, 2026-12-15).

## Working with the user

- The user provides screenshots of the reference app and suggestions. Save screenshots under `docs/spec/screens/`, which is gitignored and never committed. Index each one in `docs/spec/README.md`, and describe its behaviour in `docs/spec/ux.md` in our own words. Screens are a reference for behaviour, not for visual copying.
- Several agents may work in parallel. Stay in the scope you were given, work on a branch, and open a PR. Only the app agent merges, under the conditions in `agents/README.md` §3, and it asks the user when in doubt. Don't edit `docs/spec/` from a code branch: raise spec questions in the PR.
- Ask before anything a new commit cannot undo: publishing, releasing, pushing, deleting branches or spending money.
- Don't commit scratch files or agent-tool files (`.claude/`, `.cursor/`).
