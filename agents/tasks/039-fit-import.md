# 039 Import FIT files
Status: done (#110)
Owner: Codex
Branch: task/039-fit-import
Depends on: 014 (GPX import), 036 (duplicate choice; if 036 is not merged yet, use its plan/apply API once it lands, or the current skip behaviour, and say which in the PR)
Owns: a new `crates/fit` (L1, wraps `fitparser`, no egui), the FIT path in `crates/engine` import (`library.import` accepting `.fit`), sensor-data storage in `crates/library`, GPX export of sensor data in `crates/engine/src/exchange`, the FIT filter in File ▸ Import and drops in `crates/ui`, device receive reading `Garmin/Activities` and `Garmin/Courses`, `mapcraft-cli import`

## Goal
Import recorded activities and courses from `.fit` files, as tracks and waypoints, following `docs/spec/formats/fit.md`. User request, 2026-12-15.

## Scope
- **`crates/fit`:** `read(bytes) -> FitFile`, with the file type, records, timer events, sessions, course and course points. Positions in degrees via `geo`, times via `chrono`. Errors are typed, so the report can say "damaged at 01:42:10". Pin `fitparser`; note its licence (MIT) in the PR.
- **Mapping:** follow the tables in `fit.md`: activity → one track with segments split at timer pauses; course → a track plus course-point waypoints in one list; other types → named in the report, nothing imported.
- **Sensor data:** store heart rate, cadence, temperature and power aligned with track points, in a form that round-trips. Prefer a per-segment column in the library over JSON in `extra` if the schema allows a migration; say which you chose. Export them through GPX TrackPointExtension (v2); GPX imports with those fields store them the same way.
- **Import paths:**
  - File ▸ Import accepts `.fit` with its own filter;
  - drops on a list;
  - several files at once;
  - `mapcraft-cli import <files…>`;
  - device receive lists `Garmin/Activities` and `Garmin/Courses`, **reading only**.
- **Report:** per file: what it became, or why nothing. A damaged file shows what was kept.

## Device safety
Receiving reads files only. No code path in this task writes, renames or deletes anything on a device. Tests never touch a real unit.

## Acceptance
- **Synthetic FIT files:** a small FIT writer in test code (`crates/fit/tests/it/`) builds the files: header, definitions, data and CRC. No real files are committed.
  - An activity with a pause gives two segments with the right times and elevations.
  - A course gives a track and its course points as waypoints in one list.
  - A settings file imports nothing and is named in the report.
- **Round trip:** FIT → library → GPX → library keeps positions, times, elevation and heart rate.
- **Hostile-input sweep** in `crates/fit/tests/it/hostile.rs`: truncated files, flipped bytes, a wrong CRC and huge field sizes cause no panic and no unbounded allocation. A damaged file keeps the messages before the damage.
- **Relations, not constants:** the number of points equals the number of records with a position; segment times increase; the ascent from the imported track is close to the session's recorded ascent (report the difference, don't assert a value).
- **Opt-in test:** with `MAPCRAFT_TEST_FIT_DIR` pointing at a folder of FIT files the user copied to the Mac (never a mounted unit), every file imports or is reported, and nothing panics. Report counts per file type in the PR, with no names or places.

## Out of scope
Exporting FIT courses (separate backlog item). Workouts, health and monitoring data. Laps as separate items.
