# 033 Split on the map, system file dialogs, folders and lists (rename, delete, drag feel)
Status: review
Owner: Sol (Codex)
Branch: task/033-library-ux-fixes
Depends on: 011, 014, 022, 025 (done)
Owns: `crates/ui` (sidebar, track tools, file dialogs, map interaction for split mode), `apps/mapcraft`; in `crates/engine` and `crates/library` only the new `library.move_to_folder`, `library.rename_collection` and `library.delete_collection` commands and the store calls they need

## Goal
Fix three problems the user hit while using the desktop app (2026-12-15). Behaviour is specified in `docs/spec/ux.md` (§1 "System file dialogs", §2 "Folders hold lists; lists hold items", §5 "Split on the map") and `docs/spec/menus.md`.

## Scope
1. **Split on the map.** A split mode for the selected track or route: the pointer snaps to the nearest line point, marker and profile cursor follow, a label shows distances; click splits, Esc cancels; ←/→ (⇧ for 10) and ↩ for the keyboard. *Split here* in the line's context menu and in the profile. Reuse `item.split` (point index); the map only chooses the index. Keep the number field as the accessible fallback, labelled with the distance.
2. **System file dialogs.** Add `rfd` (MIT) to `crates/ui` only (CLAUDE.md: nothing below L4 depends on rfd). On Linux use its XDG-portal backend (pure Rust), not GTK; keep the path field when no portal is available. Use the panel for every file or folder choice listed in `ux.md` §1: GPX import/export (with type filters and a proposed export name), the reference-app library folder (start at its default location; accept `.bclibrary` packages), maps (`.gmap`/`.img`), device folder, library location, backups/restore, `.osm.pbf` extracts, DEM folders. Panels must not block the UI thread's repaint (use rfd's async API or a background task) and Cancel changes nothing. Typed paths and window drops keep working.
3. **Folders and lists.** In the sidebar:
   - folder selected → items pane explains "Folders hold lists…" with *New List in this folder*;
   - *Add to List ▸* (context menu + Edit menu) and ⌘L searchable list picker, for the whole selection;
   - drop items on a folder → new list in that folder with the items, name field focused; one undo step;
   - drag lists/folders onto folders (or *Library* to unparent), and *Move to Folder ▸*; refuse cycles;
   - New List / New Folder go into the selected folder;
   - drop-target highlight and a label describing the result; announce results to AccessKit.
   - **rename and delete lists and folders** (`ux.md` §2): context menu, ⌫ and ↩ in the tree, confirmation for a folder with lists, items never deleted;
   - **drag feel** (`ux.md` §2): a drag card with icon, name, count and shadow; target highlight; shrink-into-row on drop, slide-back on reject; no movement under Reduce motion.
   Add the engine commands `library.move_to_folder`, `library.rename_collection` and `library.delete_collection`, all undoable; `library.move_to_folder` takes `{"list"|"folder": id, "folder": id|null}`. All are registered from `menus.md`, and available in `mapcraft-cli command run`.

4. **Menus** (`menus.md`, user decision 2026-12-15): move *New smart list* (⌥⌘N) and *Command palette* (⌘K) from the toolbar's Find menu to the File menu. Find keeps *Library or coordinates* only. Shortcuts unchanged.

## Acceptance
- Engine tests: deleting a list keeps its items in the library and in their other lists, and undo restores the list with its members in order; deleting a folder removes its lists and subfolders and undo restores them all; renaming is undoable; moving a list into a folder and back is undoable; moving a folder into its own descendant is refused with an error; dropping items on a folder creates exactly one list containing them, undone in one step.
- UI tests (egui_kittest, like the existing snapshot tests): split mode splits at the point nearest a simulated click, and the two parts' distances add up to the original; the folder hint appears for an empty folder; keyboard-only paths exist for Add to List, Move to Folder and Split (Tab/arrow navigation and AccessKit names).
- The file panel itself is not unit-tested; the code path that applies a chosen path is shared with the typed-path field and tested through it. Report in the PR a manual check on macOS of import, export and the reference-app folder.
- Workspace checks pass. New snapshots are synthetic and listed in `assets/ATTRIBUTION.md`.

## Out of scope
Split on routes recalculates nothing (the halves keep their lines). Multi-window drag between apps. Finder tags.
