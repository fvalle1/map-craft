# MapCraft

MapCraft is an open-source, pure-Rust trip planner for hikers, built to run natively on Apple Silicon macOS (macOS 28 is the target).

> **Status: early development.** The design is written down, the routing engine and CLI are in progress, and the desktop app is not usable yet. Nothing here should be read as a working release.

## Why it exists

Garmin BaseCamp, a popular desktop app for planning trips with GPS data, has been discontinued. Its Intel-only Mac version stops running once Rosetta is withdrawn, which leaves Apple Silicon users without a supported planner.

MapCraft is a clean-room successor focused on hiking. It does not reuse BaseCamp's code, assets or wording. It is built from our own specification of the behaviour that matters to hikers.

*MapCraft is not affiliated with or endorsed by Garmin. Garmin and BaseCamp are trademarks of Garmin Ltd. or its subsidiaries.*

## Planned features

- A library of waypoints, routes and tracks
- Lossless GPX import and export
- Import from a BaseCamp library
- Offline maps, including existing `.gmap` maps
- Elevation profiles
- Offline hiking routing with SAC-grade limits
- Support for GPS devices

The full list, with priorities, is in [`CLAUDE.md`](CLAUDE.md) and [`ROADMAP.md`](ROADMAP.md).

## Status

- **Done:** the specification and design docs in [`docs/spec/`](docs/spec/).
- **In progress:** the routing engine and the `mapcraft-cli` command-line tool, on the `feat/routing` branch.
- **Not yet usable:** the desktop app.

Milestone-by-milestone progress is tracked in [`ROADMAP.md`](ROADMAP.md).

## Building

The Cargo workspace is not on `main` yet, so these commands will work once it lands:

```sh
cargo build --workspace
cargo test --workspace
cargo run -p mapcraft-cli -- route ...   # planned; the route subcommands are still being finalised
```

The desktop app will be started with `cargo run --release -p mapcraft`, once it exists.

## Project layout and docs

- [`CLAUDE.md`](CLAUDE.md): project purpose, rules, features and coding conventions
- [`ROADMAP.md`](ROADMAP.md): milestones and their status
- [`docs/spec/`](docs/spec/): the behaviour specification (UX, menus, file formats)
- [`agents/`](agents/): the task board and protocol for parallel work

## Contributing

MapCraft is developed clean-room. Please follow these rules:

- Do not copy code, icons, images, fonts, map data or wording from the reference app.
- Code from other open-source projects may be reused only if its licence is compatible with GPL-3.0-or-later (not GPL-2.0-only), with its copyright notice kept and its source credited in `assets/ATTRIBUTION.md`.
- Dependencies must have GPL-3.0-compatible licences; pure-Rust crates are preferred.
- Build behaviour from [`docs/spec/`](docs/spec/). If the spec is missing something, raise it in your pull request.

Work on a branch and open a pull request. Do not merge your own pull request. See [`agents/README.md`](agents/README.md) for how parallel work is divided.

## License

MapCraft is free software, licensed under the GNU General Public License v3.0 or later. See [`LICENSE`](LICENSE).

Copyright (C) 2026 MapCraft contributors
