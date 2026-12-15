use crate::Error;
use rusqlite::Connection;

/// Ordered migrations; index + 1 is the schema version it produces.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE item (
  id          BLOB PRIMARY KEY,
  kind        TEXT NOT NULL CHECK (kind IN ('waypoint','route','track')),
  name        TEXT NOT NULL,
  notes       TEXT NOT NULL DEFAULT '',
  symbol      TEXT,
  color       INTEGER,
  activity    TEXT,
  created_at  INTEGER NOT NULL,
  modified_at INTEGER NOT NULL,
  trashed_at  INTEGER,
  bbox        BLOB,
  extra       TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX item_live ON item(kind, trashed_at);

CREATE TABLE geometry (
  item_id   BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  part      INTEGER NOT NULL,
  role      TEXT NOT NULL,
  coords    BLOB NOT NULL,
  elevation BLOB,
  time      BLOB,
  flags     BLOB,
  PRIMARY KEY (item_id, part, role)
);

CREATE TABLE gpx_extension (
  item_id BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  path    TEXT NOT NULL,
  xml     TEXT NOT NULL,
  PRIMARY KEY (item_id, path)
);

CREATE TABLE folder (
  id        BLOB PRIMARY KEY,
  parent_id BLOB REFERENCES folder(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  position  INTEGER NOT NULL
);

CREATE TABLE list (
  id        BLOB PRIMARY KEY,
  folder_id BLOB REFERENCES folder(id) ON DELETE CASCADE,
  name      TEXT NOT NULL,
  position  INTEGER NOT NULL,
  rule      TEXT,
  note      TEXT NOT NULL DEFAULT ''
);

CREATE TABLE list_item (
  list_id  BLOB NOT NULL REFERENCES list(id) ON DELETE CASCADE,
  item_id  BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  PRIMARY KEY (list_id, item_id)
);

CREATE TABLE import_source (
  source      TEXT NOT NULL,
  source_key  TEXT NOT NULL,
  item_id     BLOB NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  imported_at INTEGER NOT NULL,
  PRIMARY KEY (source, source_key)
);

CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
"#,
    "ALTER TABLE geometry ADD COLUMN sensors TEXT;",
];

pub const VERSION: i64 = MIGRATIONS.len() as i64;

pub fn migrate(conn: &mut Connection) -> Result<(), Error> {
    conn.pragma_update(None, "foreign_keys", true)?;
    let found: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if found > VERSION {
        return Err(Error::NewerSchema {
            found,
            known: VERSION,
        });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(found.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}
