# Where MapCraft fits

A comparison with the desktop trip planners a BaseCamp user is likely to look at, written to help us choose what to build. Each app is good at something different; the aim is to say what each is for, not to rank them. Facts are from each project's own pages on 2026-12-15 (sources below); "—" means the page did not say, not that the feature is missing. Corrections are welcome.

| | Garmin BaseCamp | TrailShelf | QMapShack | MapCraft |
|---|---|---|---|---|
| **In one line** | Garmin's classic planner, the reference most users know | A polished, native Mac successor to BaseCamp, made by one developer | A powerful, long-running open-source GIS for outdoor trips | An open-source, offline successor to BaseCamp, built around the maps you already have |
| **Status** | Discontinued; Intel-only, runs on Apple silicon through Rosetta | Shipping, v1.9.39 (Dec 2026), frequent releases | Mature, actively developed (successor to QLandkarteGT) | Early; core features working, not yet released |
| **Platforms** | macOS (Intel), Windows | macOS 14+, Apple silicon and Intel, signed and notarized | Linux, Windows, macOS (Apple silicon when built there) | macOS on Apple silicon first; Linux and Windows build |
| **Price / licence** | Free, closed | $29 one-time (launch price), 7-day trial, closed | Free, GPL-3.0-or-later | Free, GPL-3.0-or-later |
| **Technology** | — | SwiftUI and MapKit: a real Mac app | C++/Qt, GDAL, PROJ | Rust, egui; single binary |
| **Base maps** | Garmin `.gmap`/`.img` maps, BirdsEye (paid) | Apple Maps; topo with a free MapTiler key | Garmin `.img`, BirdsEye `.jnx`, rasters via GDAL, online TMS/WMTS | Your installed `.gmap`/`.img` maps read in place, OSM tiles, offline vector rendering |
| **Routing** | On Garmin's routable maps, offline; many activities | Apple Maps, or OpenRouteService with a free key (cycling, trails); online | Routino offline, BRouter offline or online | Offline: on your `.gmap` maps, or an OSM extract you have; hiking profiles with SAC grades, cycling, Direct |
| **Elevation** | From the map | Profiles in the inspector; elevation and topo with a MapTiler key | DEM, hillshading, slope colouring | Local DEM files; profile, steep sections, terrain layers |
| **Library** | Folders, lists, smart lists | Folders and lists | Projects stored in databases | Folders, lists, smart lists, Trash and undo (SQLite) |
| **From BaseCamp** | — | *Migrate from BaseCamp*: folder structure plus a GPX export of My Collection | — | Reads the BaseCamp library files directly: lists, routes, tracks, colours, symbols, activities; no export step |
| **File formats** | GPX and Garmin formats | GPX, KML/KMZ import, FIT activities | GPX, FIT, TCX, SLF, SML, LOG, QLB | GPX 1.0/1.1 with device extensions; KML, FIT, TCX planned |
| **Devices** | USB-storage and MTP Garmin devices | USB-storage devices and SD cards; MTP devices in beta; install `.img` maps on devices (beta) | Garmin and TwoNav USB storage; Garmin and generic MTP | Mounted USB-storage folders; MTP planned |
| **Online services needed** | Optional (BirdsEye, updates) | For base maps, routing and elevation (Apple, optional free keys) | Optional (online maps, BRouter HTTP) | None required |
| **Privacy** | — | No account, no in-app analytics; library stays on the Mac | Local data | No account, no telemetry; library stays local |
| **Extras** | Adventures, geocaching, BirdsEye | POIshelf companion, split into days with fuel stops | Geocaching, diary per project, heart rate and cadence | Command palette, steep sections, map-linked profile |

## Our position

- **TrailShelf** is the closest in spirit: a native Mac BaseCamp successor with a strong focus on a smooth everyday experience and device transfer. It suits people happy with Apple Maps and online routing. MapCraft is for people who want the same move away from BaseCamp but **fully offline, on the Garmin maps they already own**, with open-source code.
- **QMapShack** is the most complete open-source tool, and MapCraft's `.img` reader is ported from it (with thanks; see `assets/ATTRIBUTION.md`). It is a general GIS workbench; MapCraft aims at a simpler, BaseCamp-like library and hiking-first planning, plus a direct BaseCamp library import.
- **BaseCamp** is the behaviour reference (clean room: we copy what it does, never its code, assets or wording).

## What this suggests we build next

1. A signed, easy installer (task 031).
2. MTP devices: TrailShelf and QMapShack both support them; many recent Garmins need them.
3. Routing quality on the map itself: one-way and access from NET/NOD (task 035 part B).
4. Everyday polish from the user's feedback (task 033).

## Sources

- TrailShelf: https://trailshelf.com/, /download/, /basecamp-features/, /about/, /privacy/ (read 2026-12-15).
- QMapShack: https://github.com/Maproom/qmapshack and its wiki (read 2026-12-15).
- BaseCamp: our own observation and the clean-room notes in `docs/spec/`.
