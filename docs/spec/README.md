# Behaviour specification

This folder is the only source of truth for how MapCraft behaves. Screenshots in `screens/` (gitignored: local only, not in the repository) were supplied by the user from the discontinued reference app. They are a **behaviour reference only**: we do not copy their icons, layout, colours or wording. Each spec describes the behaviour in our own words and says where MapCraft deliberately differs.

| Document | Contents |
|---|---|
| [ux.md](ux.md) | UX spec by area: reference behaviour, MapCraft behaviour, acceptance criteria |
| [menus.md](menus.md) | MapCraft menu bar, shortcuts and engine command ids |
| [formats/gpx-extensions.md](formats/gpx-extensions.md) | GPX extension namespaces read and written for device compatibility |
| [formats/legacy-library.md](formats/legacy-library.md) | Clean-room notes on the reference app's library files, for the importer (§13) |
| [formats/img-format.md](formats/img-format.md) | Clean-room notes on the `.gmap`/`.img` map format, with sources |
| [formats/fit.md](formats/fit.md) | What MapCraft imports from FIT activity and course files |
| [formats/jnx.md](formats/jnx.md) | BirdsEye imagery: what MapCraft reads (read only, never sent to devices) |

## Screenshot index

| File | Shows | Used in |
|---|---|---|
| `screens/main-window.png` | Main window: sidebar, map, toolbar, map controls overlay | ux.md §1, §2, §3 |
| `screens/main-window-track-menu.png` | Item context menu on a track; status bar with track stats | ux.md §2, §4, §5 |
| `screens/menu-file.png` | File menu: lists, import/export, eject, backup, print | ux.md §2, §11; menus.md |
| `screens/menu-edit.png` | Edit menu: undo, clipboard, create waypoint/route, join tracks | ux.md §6, §11; menus.md |
| `screens/menu-tools.png` | Tool modes and their shortcuts | ux.md §3, §11 |
| `screens/menu-maps.png` | Installed-map picker and map info | ux.md §3 |
| `screens/menu-trip-planner.png` | Multi-day trip planner menu (dropped for now) | ux.md §0 |
| `screens/route-assistant.png` | Start/destination route dialog | ux.md §6 |
| `screens/symbol-picker.png` | Waypoint inspector with symbol grid | ux.md §4 |
| `screens/prefs-general.png`, `screens/prefs-general-2.png` | Units, heading, position format, datum (duplicate shot) | ux.md §10 |
| `screens/prefs-display.png` | Tooltips, icon size, labels, line widths, 3D | ux.md §3, §10 |
| `screens/prefs-routing.png` | Per-activity routing preferences and avoidances | ux.md §7 |
| `screens/prefs-transfer.png` | Per-device transfer options | ux.md §9 |
| `screens/prefs-find.png` | Search radius | ux.md §8 |
| `screens/prefs-controls.png` | Scroll/zoom and hand-tool controls | ux.md §3, §10 |
| `screens/prefs-advanced.png` | Cache size, library location, track→route via points | ux.md §2, §10 |
| `screens/birdseye-download-no-device.png` | Imagery download dialog: asks for a connected, supported device; refuses with none | Not planned (paid vendor service); see ROADMAP "Imagery" note |
| `screens/legacy-step7-symbols.png` | Step 7 test library: each waypoint's symbol and the driving route's activity icon | formats/legacy-library.md, step 7 |

New screenshots: add them under `screens/` with a descriptive name and a row here.

## Sources

All consulted read-only; nothing was copied into the repo.

- **Screenshots** supplied by the user (`screens/`).
- **The reference app's resource files**: English `.strings` tables (feature inventory, messages), `CategoryDictionary.json`, and the GPX extension `.xsd` schemas (namespaces and element names only). We did not disassemble or decompile any executables or frameworks.
- **The user's own library files** (`~/Library/Application Support/Garmin/BaseCamp/Database/4.8/`): file magics and headers observed with `xxd` for `formats/legacy-library.md`.
- **`.img` format** (`formats/img-format.md`): QMapShack's Garmin map reader (GPL-3.0-or-later, ported in `crates/gmap`, see `assets/ATTRIBUTION.md`); the public [IMG format overview](https://imgforge.garmin.allfabox.fr/en/reference/garmin-img-format/) and observations of a Freizeitkarte download, used for `crates/render`'s first reader (task 020).
  - **Routing records** (§8, task 035 part B, PR #113), documentation only:
    - the OpenStreetMap wiki NOD and NET pages (CC BY-SA 2.0);
    - Willink's *Exploring Garmin's IMG Format* (pinns.co.uk, 2015) and the Pinns NET notes;
    - Herbert Oppmann's *Garmin Image (IMG) Subfiles File Format* (2019).
- **FIT** (`formats/fit.md`, 2026-12-15): the protocol owner's public FIT SDK documentation, for message meanings only; the `fitparser` crate's README (MIT).
- **Devices and maps on devices** (§9, tasks 037–038, 2026-12-15):
  - the [`mtp-rs`](https://crates.io/crates/mtp-rs) crate page (MIT OR Apache-2.0, pure Rust on `nusb`);
  - [OpenMTP](https://github.com/ganeshrvel/openmtp) (MIT), its README only, for behaviour;
  - the OpenStreetMap wiki's [OSM Map On Garmin](https://wiki.openstreetmap.org/wiki/OSM_Map_On_Garmin) (CC BY-SA), and its help-forum answers on where units look for `.img` files (`Garmin/` folder; older units read only `gmapsupp.img`).
- **The READMEs** of two similar open-source Mac projects, both **GPL-3.0**. Their source code was not read for this spec. Since MapCraft is now GPL-3.0-or-later, it MAY be read and reused under CLAUDE.md rule 5:
  - `mattackerman808/swiftcamp` (Swift, touring-focused). Ideas taken: import from the reference app's backups; testable stand-in device folder; scripted UI actions for tests; find along route; MTP device support.
  - `jjdejong/HighCamp` (Swift, rides and hikes). Ideas taken: several `.img` maps shown at once; relief from the maps' own heights; steep sections marked on the map; bridges and tunnels levelled in profiles; explicit straight legs where routing fails; a list exported as one GPX; map pictures and printed reports; FIT courses.
