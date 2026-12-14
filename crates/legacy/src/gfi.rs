//! `FolderData.gfi`: the folder and list tree, and which items each list holds.
//!
//! Records: `F` folder, `I` list, and one `W`/`R`/`T` record per list membership.
//! Folder and list ids are their own numbering, unrelated to file order. The root folder
//! has id −1, and an id of −1 in a parent field means "the root".

use crate::bytes::Reader;
use crate::container::{self, End, MAGIC_FOLDERS};
use crate::{Error, Issue, ItemType, Severity};

const MAX_NAME: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: i32,
    pub name: String,
    /// `None` for the root folder.
    pub parent: Option<i32>,
    /// Children as stored in the folder: (is a folder, id).
    pub children: Vec<(bool, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Plain,
    Smart,
    /// The built-in list of items that are in no other list.
    Unlisted,
    Other(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub id: u32,
    pub name: String,
    pub kind: ListKind,
    /// The folder holding the list: −1 is the root; `None` if it could not be read.
    pub folder: Option<i32>,
    /// Items by (type, name), in file order. The file refers to items only by name.
    pub members: Vec<(ItemType, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct FolderData {
    pub folders: Vec<Folder>,
    pub lists: Vec<List>,
    pub issues: Vec<Issue>,
}

pub fn parse(buf: &[u8]) -> Result<FolderData, Error> {
    let start = container::header(buf, MAGIC_FOLDERS, "FolderData.gfi")?;
    let (records, end) = container::records(buf, start);
    let mut out = FolderData::default();
    let mut refs: Vec<(u32, ItemType, String)> = Vec::new();
    for rec in &records {
        let bad = |what: &str| Issue {
            severity: Severity::Skipped,
            subject: format!("{what} at byte {} of FolderData.gfi", rec.offset),
            reason: "the record could not be read".into(),
        };
        let mut r = Reader::new(rec.payload);
        match rec.ty {
            b'F' => match folder(&mut r) {
                Some(f) => out.folders.push(f),
                None => out.issues.push(bad("folder")),
            },
            b'I' => match list(&mut r) {
                Some(l) => out.lists.push(l),
                None => out.issues.push(bad("list")),
            },
            b'W' | b'R' | b'T' => {
                let ty = match rec.ty {
                    b'W' => ItemType::Waypoint,
                    b'R' => ItemType::Route,
                    _ => ItemType::Track,
                };
                match (r.u32(), r.cstr(MAX_NAME)) {
                    (Some(list), Some(name)) => refs.push((list, ty, name)),
                    _ => out.issues.push(bad("list entry")),
                }
            }
            other => out.issues.push(Issue {
                severity: Severity::Note,
                subject: format!("record at byte {} of FolderData.gfi", rec.offset),
                reason: format!("unknown record type {:?} was skipped", char::from(other)),
            }),
        }
    }
    for (list, ty, name) in refs {
        match out.lists.iter_mut().find(|l| l.id == list) {
            Some(l) => l.members.push((ty, name)),
            None => out.issues.push(Issue {
                severity: Severity::Partial,
                subject: format!("{} \u{201c}{name}\u{201d}", ty.as_str()),
                reason: format!("it is listed in list #{list}, which does not exist"),
            }),
        }
    }
    if let End::Truncated { offset, unread } = end {
        out.issues.push(Issue {
            severity: Severity::Skipped,
            subject: "FolderData.gfi".into(),
            reason: format!(
                "the file is damaged at byte {offset}: the last {unread} bytes could not be read, \
                 so some lists or list entries are missing"
            ),
        });
    }
    Ok(out)
}

fn folder(r: &mut Reader<'_>) -> Option<Folder> {
    let id = r.i32()?;
    let name = r.cstr(MAX_NAME)?;
    let parent = r.i32()?;
    let count = r.u32()? as usize;
    if count.checked_mul(8)? > r.remaining() {
        return None;
    }
    let mut children = Vec::with_capacity(count);
    for _ in 0..count {
        let kind = r.u32()?;
        let child = r.i32()?;
        children.push((kind == 1, child));
    }
    Some(Folder {
        id,
        name,
        parent: (id != -1).then_some(parent),
        children,
    })
}

fn list(r: &mut Reader<'_>) -> Option<List> {
    let id = r.u32()?;
    let name = r.cstr(MAX_NAME)?;
    let kind = r.u32().map(|k| match k {
        0 => ListKind::Plain,
        3 => ListKind::Smart,
        8 => ListKind::Unlisted,
        k => ListKind::Other(k),
    });
    Some(List {
        id,
        name,
        kind: kind.unwrap_or(ListKind::Other(u32::MAX)),
        folder: r.i32(),
        members: Vec::new(),
    })
}
