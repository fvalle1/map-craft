# 028 GPX transfer through a mounted device folder
Status: review
Owner: Codex
Branch: `task/028-usb-gpx`
Depends on: 014, 018 and 025 (merged)
Owns: `crates/engine/src/devices.rs`, the transfer hooks in the registry and GPX exchange, exposing the track simplifier within the engine, `crates/ui/src/devices.rs`, File menu and keyboard integrations, the device sidebar entry, the desktop and command runner device-folder options, tests, documentation and synthetic snapshots.

## Goal
Preview and transfer GPX with a mounted folder in the desktop and CLI, following UX §9.

## Scope
- Select the mount with `--device-folder DIR`. Recognise GPX and Garmin/GPX layouts. List files read-only, then import into a From device list in a single undo step.
- Preview a send with a maximum track point count and optional routes as tracks. Write valid GPX to one new dated file per transfer. Never replace an existing file.
- Expose send and receive from File. Show the limits of folder transfer, including MTP and FIT.

## Acceptance
- Test only with synthetic temporary directories. Sending and reimporting preserves geometry. Simplification respects the point budget and keeps segment endpoints. Preview writes nothing.
- Reject invalid folders and unsafe file names. Existing device files and source library items remain unchanged.
- Include a synthetic desktop preview, an AccessKit report and a UX review request.

## Out of scope
Automatic device discovery, native eject, MTP, FIT, device-specific map matching and tests on real hardware.
