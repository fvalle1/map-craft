# Contributing to MapCraft

## Run the desktop app

Install [stable Rust and Cargo](https://www.rust-lang.org/tools/install). From the repository root, build and run the desktop app with the versions in `Cargo.lock`.

```sh
cargo run --locked --release -p mapcraft
```

To try changes with a separate library, append `-- --library /path/to/test.mapcraft` to that command. See the [desktop guide](apps/mapcraft/README.md) for map, terrain and routing options.

## Build a Mac DMG

Follow the [Mac packaging guide](packaging/macos/README.md) to create an Apple silicon disk image with GitHub Actions. Preview builds need no signing secrets. The guide also covers distribution signing, notarization and checksum verification.

## Send a change

Read the [project rules](CLAUDE.md) and [task board](agents/README.md) before starting. Use synthetic data for tests and keep personal maps, GPS tracks and libraries out of commits.

Run the workspace checks before pushing.

```sh
cargo fmt --all
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Open a pull request describing the change and how you tested it.
