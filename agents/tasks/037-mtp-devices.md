# 037 MTP devices
Status: open
Owner: —
Branch: —
Depends on: 028 (devices over USB storage, done)
Owns: a new MTP module or crate under `crates/` (L1, no egui), device listing and transfer in `crates/engine/src/devices.rs`, the device section and send sheet in `crates/ui`, `mapcraft-cli device` commands

## Goal
Note (2026-12-15): the user's current handheld is a disk-mode unit, so it does not need MTP. That is why this task comes after 038.

Recent Garmin handhelds, watches and bike computers connect over MTP, not as a disk, and macOS has no MTP support of its own. MapCraft talks MTP itself, so those units appear under *Devices* and work exactly like USB-storage units: list, receive, send (`docs/spec/ux.md` §9 "MTP devices"). User request, 2026-12-15.

## Library
Use **`mtp-rs`** (crates.io, MIT OR Apache-2.0, pure Rust on `nusb`, Apache-2.0 OR MIT). Note both licences in the PR. Pin the version: it is pre-1.0. Do not use `libmtp` or `libmtp-rs` unless `mtp-rs` cannot work with a Garmin unit; if so, stop and say why in the PR first.
OpenMTP (MIT) may be studied for behaviour only (how it handles macOS taking the device, storage choice, progress). It wraps C/Go code, so nothing is ported from it.

## Scope
- **Discovery:** list MTP devices and their storages (internal, SD card) next to mounted disks. Name, model and free space per storage. Poll at most every 2 s, and only while the app is focused. A device without a `Garmin/` folder is still listed, marked "not a GPS unit?".
- **Busy device (macOS):** if another app holds the device (Image Capture, Android File Transfer, OpenMTP), say which kind of app it might be and how to close it. Never kill other processes.
- **Receive:** read `Garmin/GPX/` (and `Current/`, `Archive/` subfolders) into *From device* through the existing GPX import, which includes task 036's duplicate question.
- **Send:** write GPX into `Garmin/GPX/` with the same naming and never-overwrite rule as USB storage. Write to a temporary name, then rename, so an unplugged cable leaves no half file the device would try to read.
- **One device interface:** USB storage and MTP implement the same engine trait (list storages, list folder, read file, write file, free space), so send, receive and the map transfer in task 038 do not care which one it is. The `--device-folder` stand-in keeps working.
- **Progress and cancel** for transfers over 1 s, in the notifications area. Cancelling deletes the partial file.
- **CLI:** `mapcraft-cli device list`, `device receive <id>`, `device send <id> <items…>`.

## Acceptance
- Unit tests against a fake MTP transport (in-memory object tree): send writes one new file, a name clash adds a suffix and never overwrites, cancel leaves no file, receive imports what was sent.
- A hostile-input sweep over object listings and file data from the fake transport: no panic.
- **Real devices:** tests and agents never write to a real device. An opt-in test with `MAPCRAFT_TEST_MTP=1` may only **list** storages and **read** files. It must not call any write, rename or delete.
- **Write safety:** writes follow the same rules as task 038 "Device safety": only the paths the unit's `GarminDevice.xml` declares, a confirmation first, and never touching files MapCraft did not write.
- Unsupported features are labelled: if a unit lists no usable storage, the GUI says so; it never pretends to succeed.

## Out of scope
FIT activity import (separate). Firmware updates, device settings, Garmin Connect or any vendor protocol.
