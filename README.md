# MapCraft

**Pick a trail. Check the climb. Take it offline.**

MapCraft is an open-source hiking planner built in Rust for Apple Silicon Macs. Your waypoints, routes and tracks live in a local library.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/mapcraft/tests/snapshots/map-dark.png">
  <img src="apps/mapcraft/tests/snapshots/map-light.png" alt="MapCraft’s library beside a contour map with two waypoints, a dashed ridge route and a valley track.">
</picture>

*Desktop preview with sample trails and synthetic terrain.*

- **Plan a hike.** Follow trails from local OpenStreetMap data, limit difficulty and mark areas to avoid.
- **See where it gets steep.** Trace a climb on the elevation profile to find it on the map.
- **Bring your maps and tracks.** Open supported `.gmap` and `.img` maps, import a Garmin BaseCamp library or exchange GPX files with a mounted GPS device.

## Why MapCraft?

We started MapCraft so [BaseCamp users on Mac](https://forums.garmin.com/apps-software/mac-windows-software/f/basecamp-mac/437690/base-camp-for-mac-support-ending?pifragment-1303=1) could plan new hikes without leaving years of routes and tracks behind.

The Intel version of BaseCamp relies on Rosetta to run on Apple silicon. It won’t run on macOS 28, when [Apple limits Rosetta to certain older games](https://support.apple.com/en-us/102527). [Garmin says it has no further updates planned](https://forums.garmin.com/apps-software/mac-windows-software/f/basecamp-mac/444467/basecamp-upgrade-for-apple-silicon).

MapCraft works fully offline, on the Garmin maps you already have, and is free and open source. To see how it compares with BaseCamp, [TrailShelf](https://trailshelf.com/) and [QMapShack](https://github.com/Maproom/qmapshack), read [Where MapCraft fits](docs/positioning.md).

## Try MapCraft

MapCraft is in early development. With stable Rust installed, run this from the repository root.

```sh
cargo run --locked --release -p mapcraft
```

Open **File → Plan route…** and load a local `.osm.pbf` file to start routing offline.

[Desktop guide](apps/mapcraft/README.md) · [Build a Mac DMG](packaging/macos/README.md) · [Roadmap](ROADMAP.md)

## Contribute

Start with the [clean-room rules](CLAUDE.md), [specification](docs/spec/) and [task board](agents/README.md).

© 2026 MapCraft contributors · [GPL-3.0-or-later](LICENSE) · [Credits](assets/ATTRIBUTION.md)

*MapCraft is independent of Garmin. Garmin and BaseCamp are trademarks of Garmin Ltd. or its subsidiaries.*
