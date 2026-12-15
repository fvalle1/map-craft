use crate::codec;
use crate::model::*;
use crate::rule::Rule;
use crate::{Error, schema};
use geo::{Bounds, Coord};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use std::path::Path;
use uuid::Uuid;

/// Which items to show in the items pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Every live item.
    All,
    /// A plain list's members in list order, or a smart list's matches.
    List(ListId),
    /// Live items that are in no plain list.
    Unlisted,
    /// Items moved to the Trash.
    Trash,
    /// Live items imported at or after this Unix ms.
    ImportedSince(i64),
}

/// An item's place in a plain list, kept so undo can put it back exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Membership {
    pub list: ListId,
    pub position: i64,
}

pub struct Library {
    conn: Connection,
    has_sensors: bool,
}

fn uuid_of(row: &Row<'_>, idx: usize) -> rusqlite::Result<Uuid> {
    let bytes: Vec<u8> = row.get(idx)?;
    Uuid::from_slice(&bytes).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Blob, Box::new(e))
    })
}

fn bounds_to_blob(b: Option<Bounds>) -> Option<Vec<u8>> {
    b.map(|b| {
        [b.min().lat(), b.min().lon(), b.max().lat(), b.max().lon()]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect()
    })
}

fn bounds_from_blob(blob: Option<Vec<u8>>) -> Result<Option<Bounds>, Error> {
    let Some(blob) = blob else { return Ok(None) };
    if blob.len() != 32 {
        return Err(Error::Corrupt("bounds blob length"));
    }
    let mut v = [0f64; 4];
    for (slot, chunk) in v.iter_mut().zip(blob.as_chunks::<8>().0) {
        *slot = f64::from_le_bytes(*chunk);
    }
    let a = Coord::new(v[0], v[1]).ok_or(Error::Corrupt("bounds out of range"))?;
    let c = Coord::new(v[2], v[3]).ok_or(Error::Corrupt("bounds out of range"))?;
    Ok(Some(Bounds::new(a, c)))
}

const SUMMARY_COLS: &str =
    "i.id, i.kind, i.name, i.notes, i.symbol, i.activity, i.created_at, i.modified_at, i.bbox";

fn summary_of(row: &Row<'_>) -> rusqlite::Result<(Summary, Option<Vec<u8>>)> {
    let kind: String = row.get(1)?;
    Ok((
        Summary {
            id: ItemId(uuid_of(row, 0)?),
            kind: Kind::parse(&kind).unwrap_or(Kind::Waypoint),
            name: row.get(2)?,
            notes: row.get(3)?,
            symbol: row.get(4)?,
            activity: row.get(5)?,
            created_at: row.get(6)?,
            modified_at: row.get(7)?,
            bounds: None,
        },
        row.get(8)?,
    ))
}

impl Library {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        schema::migrate(&mut conn)?;
        Ok(Self {
            conn,
            has_sensors: true,
        })
    }

    pub fn open_in_memory() -> Result<Self, Error> {
        let mut conn = Connection::open_in_memory()?;
        schema::migrate(&mut conn)?;
        Ok(Self {
            conn,
            has_sensors: true,
        })
    }

    /// Preview imports without creating a database, running migrations or
    /// creating SQLite's WAL and shared-memory files.
    pub fn open_for_preview(path: &Path) -> Result<Self, Error> {
        let exists = |p: &Path| {
            p.try_exists()
                .map_err(|_| Error::Invalid("cannot inspect library files"))
        };
        if !exists(path)? {
            return Self::open_in_memory();
        }
        let path = path
            .canonicalize()
            .map_err(|_| Error::Invalid("cannot locate library"))?;
        let sidecar = |suffix: &str| {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            exists(Path::new(&file))
        };
        let read_only = OpenFlags::SQLITE_OPEN_READ_ONLY;
        let conn = match (sidecar("-wal")?, sidecar("-shm")?) {
            // Use SQLite locking and read committed changes still in the WAL.
            (true, true) => Connection::open_with_flags(&path, read_only)?,
            (false, false) if !sidecar("-journal")? => {
                // Even a read-only connection can create both sidecars for a
                // closed WAL database. immutable=1 prevents that, but ignores
                // journals, so only use it on a cleanly closed library.
                let name = path
                    .to_str()
                    .ok_or(Error::Invalid("invalid library path"))?;
                #[cfg(windows)]
                let name = name.trim_start_matches(r"\\?\").replace('\\', "/");
                let escaped = name
                    .replace('%', "%25")
                    .replace('?', "%3F")
                    .replace('#', "%23");
                let uri = format!("file:{escaped}?immutable=1");
                Connection::open_with_flags(uri, read_only | OpenFlags::SQLITE_OPEN_URI)?
            }
            _ => {
                return Err(Error::Invalid(
                    "close or recover the library before previewing",
                ));
            }
        };
        let found: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if found > schema::VERSION {
            return Err(Error::NewerSchema {
                found,
                known: schema::VERSION,
            });
        }
        Ok(Self {
            conn,
            has_sensors: found >= 2,
        })
    }

    /// Runs `f` atomically: everything it writes is kept together or not at all.
    /// Uses savepoints, so calls nest (the engine wraps each command in one).
    pub fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T, Error>) -> Result<T, Error> {
        self.conn.execute_batch("SAVEPOINT lib")?;
        match f(self) {
            Ok(v) => {
                self.conn.execute_batch("RELEASE lib")?;
                Ok(v)
            }
            Err(e) => {
                // Roll back this level only; report the original error, not a rollback failure.
                let _ = self.conn.execute_batch("ROLLBACK TO lib; RELEASE lib");
                Err(e)
            }
        }
    }

    /// Quick structural check, run when a library is opened.
    pub fn is_intact(&self) -> Result<bool, Error> {
        let result: String = self
            .conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        Ok(result == "ok")
    }

    /// Writes a consistent copy of the whole library to `dest`.
    pub fn backup_to(&self, dest: &Path) -> Result<(), Error> {
        self.conn
            .backup(
                rusqlite::MAIN_DB,
                dest,
                None::<fn(rusqlite::backup::Progress)>,
            )
            .map_err(Error::from)
    }

    // ---- items ---------------------------------------------------------------------------

    /// Inserts or replaces an item and its geometry.
    pub fn put_item(&self, item: &Item) -> Result<(), Error> {
        let id = item.id.0.as_bytes().to_vec();
        self.transaction(|lib| {
            lib.conn.execute(
                "INSERT INTO item (id, kind, name, notes, symbol, color, activity, created_at,
                                   modified_at, trashed_at, bbox, extra)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET kind=?2, name=?3, notes=?4, symbol=?5, color=?6,
                   activity=?7, created_at=?8, modified_at=?9, trashed_at=?10, bbox=?11, extra=?12",
                params![
                    id,
                    item.kind().as_str(),
                    item.name,
                    item.notes,
                    item.symbol,
                    item.color,
                    item.activity,
                    item.created_at,
                    item.modified_at,
                    item.trashed_at,
                    bounds_to_blob(item.geometry.bounds()),
                    item.extra.to_string(),
                ],
            )?;
            lib.conn
                .execute("DELETE FROM geometry WHERE item_id = ?1", [&id])?;
            let mut ins = lib.conn.prepare(
                "INSERT INTO geometry (item_id, part, role, coords, elevation, time, flags)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            if !item.sensors.is_empty()
                && !matches!(&item.geometry, Geometry::Track { segments }
                    if item.sensors.keys().all(|i| *i < segments.len()))
            {
                return Err(Error::Invalid("sensor readings require a matching track segment"));
            }
            match &item.geometry {
                Geometry::Waypoint { at, elevation } => {
                    ins.execute(params![
                        id,
                        0,
                        "point",
                        codec::encode_coords(&[*at]),
                        codec::encode_elevation(&[*elevation]),
                        None::<Vec<u8>>,
                        None::<Vec<u8>>
                    ])?;
                }
                Geometry::Route { points, path } => {
                    let coords: Vec<Coord> = points.iter().map(|p| p.at).collect();
                    let flags: Vec<u8> = points.iter().map(|p| u8::from(p.shaping)).collect();
                    ins.execute(params![
                        id,
                        0,
                        "route_points",
                        codec::encode_coords(&coords),
                        None::<Vec<u8>>,
                        None::<Vec<u8>>,
                        flags
                    ])?;
                    ins.execute(params![
                        id,
                        0,
                        "route_path",
                        codec::encode_coords(path),
                        None::<Vec<u8>>,
                        None::<Vec<u8>>,
                        None::<Vec<u8>>
                    ])?;
                }
                Geometry::Track { segments } => {
                    for (part, seg) in segments.iter().enumerate() {
                        let n = seg.points.len();
                        if !(seg.elevation.is_empty() || seg.elevation.len() == n)
                            || !(seg.times.is_empty() || seg.times.len() == n)
                        {
                            return Err(Error::Invalid(
                                "segment attributes must match the number of points",
                            ));
                        }
                        ins.execute(params![
                            id,
                            part as i64,
                            "segment",
                            codec::encode_coords(&seg.points),
                            (!seg.elevation.is_empty())
                                .then(|| codec::encode_elevation(&seg.elevation)),
                            (!seg.times.is_empty()).then(|| codec::encode_times(&seg.times)),
                            None::<Vec<u8>>
                        ])?;
                        if let Some(samples) = item.sensors.get(&part) {
                            if samples.len() != n {
                                return Err(Error::Invalid("sensor readings must match the number of points"));
                            }
                            lib.conn.execute(
                                "UPDATE geometry SET sensors=?1 WHERE item_id=?2 AND role='segment' AND part=?3",
                                params![serde_json::to_string(samples)?, id, part as i64],
                            )?;
                        }
                    }
                }
            }
            Ok(())
        })
    }

    pub fn get_item(&self, id: ItemId) -> Result<Item, Error> {
        let key = id.0.as_bytes().to_vec();
        type Head = (
            String,
            String,
            String,
            Option<String>,
            Option<u32>,
            Option<String>,
            i64,
            i64,
            Option<i64>,
            String,
        );
        let head: Option<Head> = self
            .conn
            .query_row(
                "SELECT kind, name, notes, symbol, color, activity, created_at, modified_at,
                        trashed_at, extra FROM item WHERE id = ?1",
                [&key],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                    ))
                },
            )
            .optional()?;
        let (
            kind,
            name,
            notes,
            symbol,
            color,
            activity,
            created_at,
            modified_at,
            trashed_at,
            extra,
        ) = head.ok_or(Error::NotFound)?;
        let kind = Kind::parse(&kind).ok_or(Error::Corrupt("unknown item kind"))?;

        let mut stmt = self.conn.prepare(
            "SELECT part, role, coords, elevation, time, flags FROM geometry
             WHERE item_id = ?1 ORDER BY role, part",
        )?;
        type Row6 = (
            i64,
            String,
            Vec<u8>,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
        );
        let rows: Vec<Row6> = stmt
            .query_map([&key], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<Result<_, _>>()?;

        let geometry = match kind {
            Kind::Waypoint => {
                let (_, _, coords, elev, _, _) = rows
                    .iter()
                    .find(|r| r.1 == "point")
                    .ok_or(Error::Corrupt("waypoint without position"))?;
                let at = *codec::decode_coords(coords)?
                    .first()
                    .ok_or(Error::Corrupt("waypoint without position"))?;
                let elevation = match elev {
                    Some(b) => codec::decode_elevation(b)?.first().copied().flatten(),
                    None => None,
                };
                Geometry::Waypoint { at, elevation }
            }
            Kind::Route => {
                let mut points = Vec::new();
                let mut path = Vec::new();
                for (_, role, coords, _, _, flags) in &rows {
                    match role.as_str() {
                        "route_points" => {
                            let cs = codec::decode_coords(coords)?;
                            let flags = flags.clone().unwrap_or_default();
                            if flags.len() != cs.len() {
                                return Err(Error::Corrupt("route point flags length"));
                            }
                            points = cs
                                .into_iter()
                                .zip(flags)
                                .map(|(at, f)| RoutePoint {
                                    at,
                                    shaping: f != 0,
                                })
                                .collect();
                        }
                        "route_path" => path = codec::decode_coords(coords)?,
                        _ => {}
                    }
                }
                Geometry::Route { points, path }
            }
            Kind::Track => {
                let mut segments = Vec::new();
                for (_, role, coords, elev, time, _) in &rows {
                    if role != "segment" {
                        continue;
                    }
                    let points = codec::decode_coords(coords)?;
                    let elevation = match elev {
                        Some(b) => codec::decode_elevation(b)?,
                        None => Vec::new(),
                    };
                    let times = match time {
                        Some(b) => codec::decode_times(b)?,
                        None => Vec::new(),
                    };
                    if !(elevation.is_empty() || elevation.len() == points.len())
                        || !(times.is_empty() || times.len() == points.len())
                    {
                        return Err(Error::Corrupt("segment attribute length"));
                    }
                    segments.push(Segment {
                        points,
                        elevation,
                        times,
                    });
                }
                Geometry::Track { segments }
            }
        };

        let mut sensors = std::collections::BTreeMap::new();
        if self.has_sensors
            && let Geometry::Track { segments } = &geometry
        {
            let mut query = self.conn.prepare("SELECT part, sensors FROM geometry WHERE item_id=?1 AND role='segment' AND sensors IS NOT NULL")?;
            let mut data = query.query([&key])?;
            while let Some(row) = data.next()? {
                let part = usize::try_from(row.get::<_, i64>(0)?)
                    .map_err(|_| Error::Corrupt("invalid segment number"))?;
                let samples: Vec<SensorSample> = serde_json::from_str(&row.get::<_, String>(1)?)
                    .map_err(|_| Error::Corrupt("invalid track sensor readings"))?;
                if segments.get(part).map(|s| s.points.len()) != Some(samples.len()) {
                    return Err(Error::Corrupt("segment sensor count"));
                }
                sensors.insert(part, samples);
            }
        }
        Ok(Item {
            sensors,
            id,
            name,
            notes,
            symbol,
            color,
            activity,
            created_at,
            modified_at,
            trashed_at,
            extra: serde_json::from_str(&extra).map_err(|_| Error::Corrupt("item extra JSON"))?,
            geometry,
        })
    }

    fn summaries_where(&self, sql_tail: &str, arg: Option<Vec<u8>>) -> Result<Vec<Summary>, Error> {
        let sql = format!("SELECT {SUMMARY_COLS} FROM item i {sql_tail}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = match arg {
            Some(a) => stmt
                .query_map([a], summary_of)?
                .collect::<Result<Vec<_>, _>>()?,
            None => stmt
                .query_map([], summary_of)?
                .collect::<Result<Vec<_>, _>>()?,
        };
        rows.into_iter()
            .map(|(mut s, bbox)| {
                s.bounds = bounds_from_blob(bbox)?;
                Ok(s)
            })
            .collect()
    }

    pub fn summaries(&self, view: View) -> Result<Vec<Summary>, Error> {
        match view {
            View::All => self.summaries_where(
                "WHERE i.trashed_at IS NULL ORDER BY i.created_at DESC",
                None,
            ),
            View::Trash => self.summaries_where(
                "WHERE i.trashed_at IS NOT NULL ORDER BY i.trashed_at DESC",
                None,
            ),
            View::Unlisted => self.summaries_where(
                "WHERE i.trashed_at IS NULL AND NOT EXISTS (
                   SELECT 1 FROM list_item li JOIN list l ON l.id = li.list_id
                   WHERE li.item_id = i.id AND l.rule IS NULL)
                 ORDER BY i.created_at DESC",
                None,
            ),
            View::ImportedSince(since) => {
                let sql = format!(
                    "SELECT {SUMMARY_COLS} FROM item i
                     WHERE i.trashed_at IS NULL AND EXISTS (
                       SELECT 1 FROM import_source s WHERE s.item_id = i.id AND s.imported_at >= ?1)
                     ORDER BY i.created_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt
                    .query_map([since], summary_of)?
                    .collect::<Result<Vec<_>, _>>()?;
                rows.into_iter()
                    .map(|(mut s, bbox)| {
                        s.bounds = bounds_from_blob(bbox)?;
                        Ok(s)
                    })
                    .collect()
            }
            View::List(id) => {
                let list = self.list(id)?;
                match list.rule {
                    Some(rule) => Ok(self
                        .summaries(View::All)?
                        .into_iter()
                        .filter(|s| rule.matches(s))
                        .collect()),
                    None => self.summaries_where(
                        "JOIN list_item li ON li.item_id = i.id
                         WHERE li.list_id = ?1 AND i.trashed_at IS NULL ORDER BY li.position",
                        Some(id.0.as_bytes().to_vec()),
                    ),
                }
            }
        }
    }

    /// Moves items to the Trash. Their list memberships are kept, so restoring puts them back.
    pub fn trash(&self, ids: &[ItemId], now_ms: i64) -> Result<(), Error> {
        self.transaction(|lib| {
            for id in ids {
                lib.conn.execute(
                    "UPDATE item SET trashed_at = ?2 WHERE id = ?1 AND trashed_at IS NULL",
                    params![id.0.as_bytes().to_vec(), now_ms],
                )?;
            }
            Ok(())
        })
    }

    pub fn restore(&self, ids: &[ItemId]) -> Result<(), Error> {
        self.transaction(|lib| {
            for id in ids {
                lib.conn.execute(
                    "UPDATE item SET trashed_at = NULL WHERE id = ?1",
                    [id.0.as_bytes().to_vec()],
                )?;
            }
            Ok(())
        })
    }

    /// Permanently deletes everything in the Trash; returns how many items went.
    pub fn empty_trash(&self) -> Result<usize, Error> {
        Ok(self
            .conn
            .execute("DELETE FROM item WHERE trashed_at IS NOT NULL", [])?)
    }

    /// Permanently deletes one item (used to undo its creation).
    pub fn delete_item(&self, id: ItemId) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM item WHERE id = ?1", [id.0.as_bytes().to_vec()])?;
        Ok(())
    }

    // ---- folders and lists ---------------------------------------------------------------

    fn next_position(
        &self,
        table: &str,
        parent_col: &str,
        parent: Option<Uuid>,
    ) -> Result<i64, Error> {
        let sql =
            format!("SELECT COALESCE(MAX(position), -1) + 1 FROM {table} WHERE {parent_col} IS ?1");
        Ok(self
            .conn
            .query_row(&sql, [parent.map(|u| u.as_bytes().to_vec())], |r| r.get(0))?)
    }

    pub fn new_folder(&self, name: &str, parent: Option<FolderId>) -> Result<Folder, Error> {
        let folder = Folder {
            id: FolderId::new(),
            parent,
            name: name.to_owned(),
            position: self.next_position("folder", "parent_id", parent.map(|p| p.0))?,
        };
        self.put_folder(&folder)?;
        Ok(folder)
    }

    /// Inserts or replaces a folder (also used by undo).
    pub fn put_folder(&self, f: &Folder) -> Result<(), Error> {
        if let Some(p) = f.parent
            && (p == f.id || self.folder_ancestors(p)?.contains(&f.id))
        {
            return Err(Error::Invalid("a folder cannot be inside itself"));
        }
        self.conn.execute(
            "INSERT INTO folder (id, parent_id, name, position) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET parent_id=?2, name=?3, position=?4",
            params![
                f.id.0.as_bytes().to_vec(),
                f.parent.map(|p| p.0.as_bytes().to_vec()),
                f.name,
                f.position
            ],
        )?;
        Ok(())
    }

    fn folder_ancestors(&self, start: FolderId) -> Result<Vec<FolderId>, Error> {
        let mut out = vec![start];
        let mut cur = start;
        while let Some(p) = self.folder(cur)?.parent {
            if out.contains(&p) {
                return Err(Error::Corrupt("folder cycle"));
            }
            out.push(p);
            cur = p;
        }
        Ok(out)
    }

    pub fn folder(&self, id: FolderId) -> Result<Folder, Error> {
        self.folders()?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(Error::NotFound)
    }

    pub fn folders(&self) -> Result<Vec<Folder>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, parent_id, name, position FROM folder ORDER BY position")?;
        let rows = stmt
            .query_map([], |r| {
                let parent: Option<Vec<u8>> = r.get(1)?;
                Ok((uuid_of(r, 0)?, parent, r.get(2)?, r.get(3)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(id, parent, name, position)| {
                Ok(Folder {
                    id: FolderId(id),
                    parent: match parent {
                        Some(b) => Some(FolderId(
                            Uuid::from_slice(&b).map_err(|_| Error::Corrupt("folder parent id"))?,
                        )),
                        None => None,
                    },
                    name,
                    position,
                })
            })
            .collect()
    }

    /// Moves a folder to the end of the destination's folders and returns its old position.
    pub fn move_folder(
        &self,
        id: FolderId,
        parent: Option<FolderId>,
    ) -> Result<Option<Folder>, Error> {
        let before = self.folder(id)?;
        if before.parent == parent {
            return Ok(None);
        }
        let mut moved = before.clone();
        moved.parent = parent;
        moved.position = self.next_position("folder", "parent_id", parent.map(|id| id.0))?;
        self.put_folder(&moved)?;
        Ok(Some(before))
    }

    /// Deletes a folder with its subfolders and lists. Items stay in the library.
    pub fn delete_folder(&self, id: FolderId) -> Result<(), Error> {
        self.conn.execute(
            "DELETE FROM folder WHERE id = ?1",
            [id.0.as_bytes().to_vec()],
        )?;
        Ok(())
    }

    pub fn new_list(
        &self,
        name: &str,
        folder: Option<FolderId>,
        rule: Option<Rule>,
    ) -> Result<List, Error> {
        let list = List {
            id: ListId::new(),
            folder,
            name: name.to_owned(),
            position: self.next_position("list", "folder_id", folder.map(|f| f.0))?,
            rule,
            note: String::new(),
        };
        self.put_list(&list)?;
        Ok(list)
    }

    /// Inserts or replaces a list's own fields (not its members).
    pub fn put_list(&self, l: &List) -> Result<(), Error> {
        let rule = match &l.rule {
            Some(r) => Some(serde_json::to_string(r)?),
            None => None,
        };
        self.conn.execute(
            "INSERT INTO list (id, folder_id, name, position, rule, note) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET folder_id=?2, name=?3, position=?4, rule=?5, note=?6",
            params![
                l.id.0.as_bytes().to_vec(),
                l.folder.map(|f| f.0.as_bytes().to_vec()),
                l.name,
                l.position,
                rule,
                l.note
            ],
        )?;
        Ok(())
    }

    pub fn list(&self, id: ListId) -> Result<List, Error> {
        self.lists()?
            .into_iter()
            .find(|l| l.id == id)
            .ok_or(Error::NotFound)
    }

    pub fn lists(&self) -> Result<Vec<List>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT id, folder_id, name, position, rule, note FROM list ORDER BY position",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let folder: Option<Vec<u8>> = r.get(1)?;
                let rule: Option<String> = r.get(4)?;
                Ok((
                    uuid_of(r, 0)?,
                    folder,
                    r.get(2)?,
                    r.get(3)?,
                    rule,
                    r.get(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(id, folder, name, position, rule, note)| {
                Ok(List {
                    id: ListId(id),
                    folder: match folder {
                        Some(b) => Some(FolderId(
                            Uuid::from_slice(&b).map_err(|_| Error::Corrupt("list folder id"))?,
                        )),
                        None => None,
                    },
                    name,
                    position,
                    rule: match rule {
                        Some(r) => Some(serde_json::from_str(&r)?),
                        None => None,
                    },
                    note,
                })
            })
            .collect()
    }

    /// Moves a list to the end of the destination's lists and returns its old position.
    pub fn move_list(&self, id: ListId, folder: Option<FolderId>) -> Result<Option<List>, Error> {
        let before = self.list(id)?;
        if before.folder == folder {
            return Ok(None);
        }
        let mut moved = before.clone();
        moved.folder = folder;
        moved.position = self.next_position("list", "folder_id", folder.map(|id| id.0))?;
        self.put_list(&moved)?;
        Ok(Some(before))
    }

    pub fn delete_list(&self, id: ListId) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM list WHERE id = ?1", [id.0.as_bytes().to_vec()])?;
        Ok(())
    }

    /// Appends items to a plain list; items already in it keep their place.
    pub fn add_to_list(&self, list: ListId, ids: &[ItemId]) -> Result<(), Error> {
        if self.list(list)?.rule.is_some() {
            return Err(Error::Invalid("items cannot be added to a smart list"));
        }
        self.transaction(|lib| {
            let lkey = list.0.as_bytes().to_vec();
            for id in ids {
                lib.conn.execute(
                    "INSERT OR IGNORE INTO list_item (list_id, item_id, position)
                     VALUES (?1, ?2, (SELECT COALESCE(MAX(position), -1) + 1 FROM list_item WHERE list_id = ?1))",
                    params![lkey, id.0.as_bytes().to_vec()],
                )?;
            }
            Ok(())
        })
    }

    pub fn remove_from_list(&self, list: ListId, ids: &[ItemId]) -> Result<(), Error> {
        self.transaction(|lib| {
            for id in ids {
                lib.conn.execute(
                    "DELETE FROM list_item WHERE list_id = ?1 AND item_id = ?2",
                    params![list.0.as_bytes().to_vec(), id.0.as_bytes().to_vec()],
                )?;
            }
            Ok(())
        })
    }

    /// Counts live items in each nonempty plain list in one read.
    pub fn list_member_counts(&self) -> Result<Vec<(ListId, i64)>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT li.list_id, COUNT(*) FROM list_item li JOIN item i ON i.id = li.item_id
             WHERE i.trashed_at IS NULL GROUP BY li.list_id",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((ListId(uuid_of(r, 0)?), r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Exact list membership for undo, including members currently in the Trash.
    pub fn list_members(&self, id: ListId) -> Result<Vec<(ItemId, Membership)>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, position FROM list_item WHERE list_id = ?1 ORDER BY position",
        )?;
        let rows = stmt
            .query_map([id.0.as_bytes().to_vec()], |r| {
                Ok((
                    ItemId(uuid_of(r, 0)?),
                    Membership {
                        list: id,
                        position: r.get(1)?,
                    },
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The plain lists an item is in, with its position in each.
    pub fn memberships(&self, id: ItemId) -> Result<Vec<Membership>, Error> {
        let mut stmt = self.conn.prepare(
            "SELECT list_id, position FROM list_item WHERE item_id = ?1 ORDER BY list_id",
        )?;
        let rows = stmt
            .query_map([id.0.as_bytes().to_vec()], |r| {
                Ok(Membership {
                    list: ListId(uuid_of(r, 0)?),
                    position: r.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Puts an item back at an exact position (used by undo).
    pub fn set_membership(&self, id: ItemId, m: Membership) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO list_item (list_id, item_id, position) VALUES (?1, ?2, ?3)
             ON CONFLICT(list_id, item_id) DO UPDATE SET position = ?3",
            params![
                m.list.0.as_bytes().to_vec(),
                id.0.as_bytes().to_vec(),
                m.position
            ],
        )?;
        Ok(())
    }

    // ---- imports and settings ------------------------------------------------------------

    /// Remembers that `key` from `source` became `item`, so a re-import can skip it.
    pub fn record_import(
        &self,
        source: &str,
        key: &str,
        item: ItemId,
        now_ms: i64,
    ) -> Result<(), Error> {
        self.conn.execute(
            "INSERT OR REPLACE INTO import_source (source, source_key, item_id, imported_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![source, key, item.0.as_bytes().to_vec(), now_ms],
        )?;
        Ok(())
    }

    pub fn imported_item(&self, source: &str, key: &str) -> Result<Option<ItemId>, Error> {
        Ok(self.import_record(source, key)?.map(|(id, _)| id))
    }

    /// The original destination and Unix millisecond timestamp for a source record.
    pub fn import_record(&self, source: &str, key: &str) -> Result<Option<(ItemId, i64)>, Error> {
        Ok(self.conn.query_row(
            "SELECT item_id, imported_at FROM import_source WHERE source = ?1 AND source_key = ?2",
            params![source, key],
            |r| Ok((ItemId(uuid_of(r, 0)?), r.get(1)?)),
        ).optional()?)
    }

    pub fn setting(&self, key: &str) -> Result<Option<serde_json::Value>, Error> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        match raw {
            Some(r) => Ok(Some(serde_json::from_str(&r)?)),
            None => Ok(None),
        }
    }

    pub fn set_setting(&self, key: &str, value: &serde_json::Value) -> Result<(), Error> {
        self.conn.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![key, value.to_string()],
        )?;
        Ok(())
    }
}
