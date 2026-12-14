# 022 Desktop library migration and notifications
Status: claimed
Owner: app agent (Codex)
Branch: task/022-desktop-migration (PR #51)
Depends on: 003, 011, 014 (merged)
Owns: legacy import entry points and task notifications in crates/ui, import options in crates/engine, desktop startup hook and tests

## Goal
Bring an existing library into the desktop app and review the results in a dedicated notifications panel.

## Scope
- Offer detected data once on first launch and from File → Import. Allow choosing an alternate folder and preview counts before confirming.
- Run the existing undoable import in the background. Offer list preservation and disclose unsupported features.
- Replace the single blocking notice with an accessible non-modal history panel. Show ongoing tasks and support cancellation.

## Acceptance
- Cancellation before confirmation leaves the library unchanged. The importer can skip duplicate items and undo an import in one step.
- Messages remain available after the panel is closed and can be cleared. Test keyboard interaction, a synthetic preview and opt-in real data without publishing private details.

## Out of scope
Decoding new metadata fields, photos and custom symbols.
