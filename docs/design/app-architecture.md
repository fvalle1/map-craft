# App architecture: library, engine, UI

Design notes for task 010. They cover the `library`, `engine`, `tiles` and `ui` crates and `apps/mapcraft`. The behaviour they implement is in `docs/spec/ux.md`. This file says *how*.

## Crates and data flow

```
geo ─┬─ gpx ───────┐
     ├─ legacy-import ─┤
     ├─ dem ─┐         ├─► library (SQLite) ─► engine (commands, undo, tasks) ─┬─► ui (egui) ─► apps/mapcraft
     ├─ osm ─┴─ route ─┘                      ▲                                └─► mcp / mapcraft-cli
     └─ tiles ─────────────────────────────────┘
```

- **Parser crates** (`gpx`, `legacy-import`, `osm`, `dem`) return plain value types. They never touch the database.
- **`library`** owns persistence and nothing else: no undo stack, no UI state.
- **`engine`** is the only writer. Every user action is a registered command, so the UI, CLI, palette and MCP all go through the same path.
- **`ui`** reads engine state and sends commands. It never calls `library` directly (CLAUDE.md: panels change state only through commands).

## Library: SQLite schema (v1)

- **Driver:** `rusqlite` with bundled SQLite (MIT and public domain).
- **Storage:** one file, `library.mapcraft`, in WAL mode.
- **Migrations:** `PRAGMA user_version` plus an ordered list of migration SQL in the crate. Opening a newer file with an older app fails with a clear message.

```sql
CREATE TABLE item (
  id          BLOB PRIMARY KEY,          -- UUID v7, so ids sort by creation time
  kind        TEXT NOT NULL CHECK (kind IN ('waypoint','route','track')),
  name        TEXT NOT NULL,
  notes       TEXT NOT NULL DEFAULT '',
  symbol      TEXT,                      -- our symbol id (waypoints)
  color       INTEGER,                   -- 0xRRGGBB (routes, tracks)
  activity    TEXT,                      -- routing profile id
  created_at  INTEGER NOT NULL,          -- Unix ms, UTC (chrono)
  modified_at INTEGER NOT NULL,
  trashed_at  INTEGER,                   -- NULL = live; set = in Trash
  bbox        BLOB,                      -- 4 × f64: min lat, min lon, max lat, max lon (for map queries)
  stats       BLOB,                      -- cached distance/ascent/descent/time, recomputed on edit
  extra       TEXT NOT NULL DEFAULT '{}' -- JSON: links, address, legacy symbol name, unknown fields
);
CREATE INDEX item_live ON item(kind, trashed_at);

-- Geometry is stored as columnar blobs: one row per waypoint, route or track segment.
CREATE TABLE geometry (
  item_id   BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  part      INTEGER NOT NULL,            -- track segment index / 0 for waypoint and route
  role      TEXT NOT NULL,               -- 'point' | 'route_points' | 'route_path' | 'segment'
  coords    BLOB NOT NULL,               -- i32 pairs, lat/lon × 1e7 (≈1 cm), delta + zigzag varint encoded
  elevation BLOB,                        -- f32 metres per point, NaN = missing
  time      BLOB,                        -- i64 Unix ms per point, delta varint; absent if untimed
  flags     BLOB,                        -- per point: via/shaping for route points
  PRIMARY KEY (item_id, part, role)
);

-- Raw XML of GPX extensions we don't model, kept so a round trip is lossless.
CREATE TABLE gpx_extension (
  item_id BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  path    TEXT NOT NULL,                 -- e.g. 'trk' or 'trkseg[0]/trkpt[17]'
  xml     TEXT NOT NULL,
  PRIMARY KEY (item_id, path)
);

CREATE TABLE folder (
  id        BLOB PRIMARY KEY,
  parent_id BLOB REFERENCES folder(id) ON DELETE CASCADE,  -- NULL = top level
  name      TEXT NOT NULL,
  position  INTEGER NOT NULL
);

CREATE TABLE list (
  id        BLOB PRIMARY KEY,
  folder_id BLOB REFERENCES folder(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  position  INTEGER NOT NULL,
  rule      TEXT,                        -- JSON filter for a smart list; NULL = plain list
  note      TEXT NOT NULL DEFAULT ''     -- e.g. the original rule text of an imported smart list
);

CREATE TABLE list_item (                 -- plain lists only; smart lists are computed
  list_id  BLOB NOT NULL REFERENCES list(id) ON DELETE CASCADE,
  item_id  BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  PRIMARY KEY (list_id, item_id)
);

-- Import provenance: makes re-running an import idempotent (ux.md §13).
CREATE TABLE import_source (
  source     TEXT NOT NULL,              -- 'legacy:<library path hash>' | 'gpx:<file hash>' | 'device:<id>'
  source_key TEXT NOT NULL,              -- e.g. 'W:test waypoint' or a GPX element hash
  item_id    BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  imported_at INTEGER NOT NULL,
  PRIMARY KEY (source, source_key)
);

CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);  -- JSON values
```

**Decisions:**

- **Coordinates:** stored as integers at 1e-7°, not `f64`, so that `==` after a round trip is exact and the blobs compress well. Conversion is done only in `geo`.
- **Point data in blobs:** points live in blobs, not one row per point. The user's real library has about 400 tracks with thousands of points each, so loading a track is one row read.
- **Built-in lists are queries, not rows:** *Recently imported*, *From device*, *Unlisted* (live items in no plain list) and *Trash* (`trashed_at IS NOT NULL`).
- **Smart-list `rule`:** a small JSON AST. Each rule is an `and` of clauses: kind, date range, bbox, activity, distance range, text, symbol. It is evaluated in Rust over `item` columns. SQL is never built from user text.
- **Deleting:**
  - "Delete from library" sets `trashed_at`.
  - "Empty Trash" does a real `DELETE`, with geometry cascading.
  - "Remove from list" deletes the `list_item` row.
- **Backups:** the SQLite online backup API writes `library-YYYYMMDD-HHMMSS.mapcraft` in `Backups/`, keeping the last 5. Opening runs `PRAGMA integrity_check` (quick mode). On failure the app offers the newest good backup (ux.md §2).

## Engine: commands, undo, tasks

```rust
pub trait Command: Send {
    fn id(&self) -> CommandId;                         // e.g. "library.new_list" (menus.md)
    fn apply(&mut self, ctx: &mut Ctx) -> Result<Outcome, Error>;
    fn undo(&mut self, ctx: &mut Ctx) -> Result<(), Error>;   // inverse, using state saved in apply
}
```

- **Registry:** `CommandId` → a constructor taking typed, serde-deserialisable args. That one table feeds the palette, `mapcraft-cli command run <id> --args <json>`, MCP and a test that every `menus.md` id exists.
- **Undo:**
  - Each command runs inside one SQLite transaction. `apply` records what it needs to invert, e.g. the previous row values, and the stack keeps the last 100 commands.
  - Composite commands, such as an import or a multi-select edit, are one undo step.
  - Undo isn't persisted across restarts. Trash covers what users expect to survive a restart.
- **State:** the engine holds view state that isn't stored in the library: selection, active tool, map camera, panel layout, the route being drawn. Panel layout and camera are saved to `setting` on quit.
- **Background tasks:**
  - A task (import, graph build, tile fetch, routing) runs on a worker thread pool and reports progress through a channel.
  - It produces a command that the engine applies on the main thread, so all writes stay serial.
  - Tasks can be cancelled. The status bar and the notification toasts read the task list.
- **Errors:** every failure is a typed `Error` carrying a user-facing message (English key for translation) and detail for logs. Nothing is reported as success when it was partial (CLAUDE.md).

## UI (egui / eframe)

- **Window:** eframe with the wgpu backend, so it is Metal on macOS. One window; the layout follows ux.md §1, built with `egui` side and bottom panels.
- **Map widget:**
  - A custom widget renders raster tiles (`tiles` crate: XYZ sources, disk cache with a size cap) plus user data drawn as egui shapes. This is enough for M1; a GPU vector renderer comes with `.img` in M3.
  - Its hit-testing uses an R-tree (`rstar`, MIT/Apache) over item bboxes and simplified lines.
- **Theme tokens:** colours, sizes and fonts come from one `Theme` struct with light and dark variants. No literal colours in panels.
- **Accessibility:** use egui's AccessKit integration. Each panel sets labels and roles. The map widget exposes the summary node from ux.md §12.
- **Debug flags,** for checking changes against the real app (idea from swiftcamp's README):
  - `--library <path>`: a scratch library;
  - `--snapshot <png>`: a headless screenshot once the map settles;
  - `--center lat,lon --zoom z`;
  - `--device-folder <dir>`;
  - `--script <json>`: replays engine commands and synthetic input.

## Dependencies (licence)

| Crate | Licence |
|---|---|
| `rusqlite` + bundled SQLite | MIT, public domain |
| `uuid` | MIT/Apache-2.0 |
| `serde`, `serde_json` | MIT/Apache-2.0 |
| `chrono` | MIT/Apache-2.0 |
| `eframe`, `egui`, `egui_extras` | MIT/Apache-2.0 |
| `rstar` | MIT/Apache-2.0 |
| `ureq` or `reqwest` (tile fetch) | MIT/Apache-2.0 |
| `image` (PNG/JPEG tiles) | MIT/Apache-2.0 |
| `thiserror` | MIT/Apache-2.0 |

## Order of work (task 010)

1. `library`:
   - the schema and migrations;
   - CRUD for items, lists and folders;
   - Trash;
   - smart-list rule evaluation;
   - backup/restore;
   - tests per ux.md §2.
2. `engine`: registry, undo, tasks, and the first commands (`library.*`, `edit.undo/redo`, `library.import` using `gpx` once task 002 lands).
3. `tiles` and the map widget: OSM raster tiles with attribution, plus drawing user data.
4. `ui`: sidebar tree and items pane, status bar, inspector, docked profile.
5. Wiring the legacy importer (task 003) into `library.import_legacy`, with the first-launch banner.
