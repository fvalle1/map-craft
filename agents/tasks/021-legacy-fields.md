# 021 Verify legacy colours, waypoint symbols and route activities
Status: review
Owner: Codex
Branch: task/021-import-details (follow-up to PR #74)
Depends on: 015 (done)
Owns: `crates/legacy` and its synthetic tests, the shared track palette in `crates/library` and `crates/engine`, and the import notice and accessibility test in `crates/ui`

## Goal
Import known track colours, waypoint symbols and route activities without assigning guessed values.

## Scope
- Compare pairs of local throwaway library snapshots in which just one track colour, waypoint symbol or route activity changes. Repeat with independent pairs. Check whether the words after the optional proximity field change with the symbol.
- Record the field boundaries, units and supported values in a separate format proposal before using them. Read only through the opt-in environment variables. Keep private records and values out of the repository.
- Decode confirmed mappings, keep unknown codes where possible and report unsupported details in the import report.

## Acceptance
- Known colours select the nearest palette colour. Confirmed symbols and activities survive library storage. Unknown values never silently select another symbol, colour or activity.
- Synthetic tests cover missing fields, unsupported values, truncation and re-import. Existing geometry, times and list memberships remain intact.
- Reports identify unsupported data even on a successful import.

## Out of scope
Editing the source library, copying artwork, changing the spec in a code PR or inferring meanings solely from a field's frequency.
