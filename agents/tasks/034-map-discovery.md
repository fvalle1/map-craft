# 034 Propose installed .gmap maps in the Layers menu
Status: claimed
Owner: Codex
Branch: task/034-map-discovery
Depends on: 005, 030 (done)
Owns: map discovery wiring in `crates/ui` (Layers / base map menu) and `apps/mapcraft`; a discovery helper in `crates/gmap` if `bundle::discover` needs one (product name, coverage, readable or not); the map-folder setting

## Goal
The user's installed maps appear in Layers ▸ Base map without choosing files (`docs/spec/ux.md` §3, "Installed maps are found automatically"). Requested by the user, 2026-12-15.

## Scope
- Map folders: the reference app's default (`~/Library/Application Support/Garmin/Maps` on macOS, `%APPDATA%\Garmin\Maps` on Windows, none on Linux by default), MapCraft's `Maps/` beside the default library, plus user-added folders (stored with the app settings; a minimal *Add map folder…* / *Remove* in the Layers menu until the settings window exists).
- Discover with `gmap::bundle::discover` (excludes app bundles), off the UI thread, at launch and when the menu opens; cache the result per folder by modification time.
- Menu entries: product name, coverage, "not here" + *Go to map* when the view is outside coverage, greyed entries with the reason for unreadable maps. Picking one opens it through the existing shared reader path (030) and keeps the camera.
- Keep *Open map…* for maps elsewhere.

## Acceptance
- Synthetic tests (reuse `crates/gmap/tests/it/fixture.rs`): a temp folder with two synthetic bundles, one inside a fake `.app`, and one damaged bundle → the menu model lists two entries (one greyed with a reason) and never the one in the `.app`; adding a bundle to the folder shows it on the next refresh; removing the folder leaves the current map usable.
- Discovery never runs on the UI thread (test the model, not the timing).
- Opt-in: with `MAPCRAFT_TEST_GMAP` set to the Maps folder, discovery lists every bundle `mapcraft-cli map list` lists. Report the time in the PR; don't assert it.
- No private paths in code or fixtures beyond the documented default folder names.

## Out of scope
Stacking several maps (§3 "several maps at once"), the full Maps… sheet, TYP styles.
