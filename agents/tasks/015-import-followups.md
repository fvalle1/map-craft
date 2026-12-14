# 015 Legacy import previews and track metadata
Status: review
Owner: Codex
Branch: `task/015-import-followups`
Depends on: 003 (done)
Owns: `crates/legacy`, `apps/mapcraft-cli/src/import_legacy.rs` and its tests, a read-only preview constructor in `crates/library/src/store.rs` and the synthetic legacy waypoint initializer in `crates/engine/tests/it/main.rs`

## Goal
Preview an import without writing files and keep more of each track's original data.

## Scope
- Read source files into memory for previews. Check the destination for previous imports without creating or migrating a library.
- Keep sparse track point times aligned with their segment and point.
- Investigate track colours. Only decode a colour field when its location and mapping can be verified from clean-room format evidence. Report unknown colours.

## Out of scope
UI changes, changing the track geometry storage format and writing to the source library.

## Acceptance
- A dry run creates no files and counts prior imports correctly for an existing library.
- Missing timestamps leave gaps. Existing times survive a library round trip. Fully timed segments retain their existing representation.
- Verified track colours map to the nearest palette colour. If the encoding is unknown, record the missing evidence in the PR and keep the import report explicit about the limitation.
- Cover the behaviour with synthetic tests.

## Open format question
The colour field and its mapping need two independent, controlled observations. PR #38 requests this evidence. Until then the importer explicitly reports track colours as unsupported.
