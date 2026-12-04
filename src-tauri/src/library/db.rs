//! The saved library index. It records media files; it never changes them.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::media::{Header, Kind};
use super::skip;
use super::streams::{Candidate, Group};

mod removal;
pub use removal::{Renamed, SavedItem, SavedRemoval};

const SCHEMA: &str = "
CREATE TABLE sources (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  path TEXT NOT NULL UNIQUE,
  scanned INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE files (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  path TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  kind INTEGER NOT NULL,
  size INTEGER NOT NULL,
  modified INTEGER NOT NULL,
  taken INTEGER,
  width INTEGER,
  height INTEGER,
  cloud INTEGER NOT NULL DEFAULT 0,
  seen INTEGER NOT NULL
);
CREATE INDEX files_source ON files(source_id);
PRAGMA user_version = 1;
";

/// Version 2 records which drive each source is on, so two drives that use the
/// same letter can both be listed. Rows keep their ids.
const TO_VERSION_2: &str = "
CREATE TABLE new_sources (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  path TEXT NOT NULL,
  volume TEXT NOT NULL DEFAULT '',
  label TEXT NOT NULL DEFAULT '',
  scanned INTEGER NOT NULL DEFAULT 0,
  UNIQUE (volume, path)
);
INSERT INTO new_sources (id, path, scanned) SELECT id, path, scanned FROM sources;
CREATE TABLE new_files (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  volume TEXT NOT NULL DEFAULT '',
  path TEXT NOT NULL,
  name TEXT NOT NULL,
  kind INTEGER NOT NULL,
  size INTEGER NOT NULL,
  modified INTEGER NOT NULL,
  taken INTEGER,
  width INTEGER,
  height INTEGER,
  cloud INTEGER NOT NULL DEFAULT 0,
  seen INTEGER NOT NULL,
  UNIQUE (volume, path)
);
INSERT INTO new_files
  (id, source_id, path, name, kind, size, modified, taken, width, height, cloud, seen)
  SELECT id, source_id, path, name, kind, size, modified, taken, width, height, cloud, seen
  FROM files;
DROP TABLE files;
DROP TABLE sources;
ALTER TABLE new_sources RENAME TO sources;
ALTER TABLE new_files RENAME TO files;
CREATE INDEX files_source ON files(source_id);
PRAGMA user_version = 2;
";

/// Version 3 records video length. Videos and HEIC photos listed earlier have
/// no details yet, so they are read again: their sources count as unscanned,
/// which makes the scan run at the next start.
const TO_VERSION_3: &str = "
ALTER TABLE files ADD COLUMN duration INTEGER;
ALTER TABLE files ADD COLUMN stale INTEGER NOT NULL DEFAULT 0;
UPDATE files SET stale = 1
  WHERE kind = 1 OR lower(name) LIKE '%.heic' OR lower(name) LIKE '%.heif';
UPDATE sources SET scanned = 0
  WHERE id IN (SELECT source_id FROM files WHERE stale = 1);
PRAGMA user_version = 3;
";

/// Version 4 adds sound files and shows each adaptive stream as one item. The
/// item is one of the stream's files; the others point to it with `part_of`.
/// Every source is scanned again to find sound files and stream playlists, and
/// videos are read again to find stream segments among them.
const TO_VERSION_4: &str = "
ALTER TABLE files ADD COLUMN piece INTEGER NOT NULL DEFAULT 0;
ALTER TABLE files ADD COLUMN part_of INTEGER;
ALTER TABLE files ADD COLUMN stream TEXT;
ALTER TABLE files ADD COLUMN title TEXT;
ALTER TABLE files ADD COLUMN incomplete INTEGER NOT NULL DEFAULT 0;
ALTER TABLE files ADD COLUMN stream_width INTEGER;
ALTER TABLE files ADD COLUMN stream_height INTEGER;
ALTER TABLE files ADD COLUMN stream_duration INTEGER;
ALTER TABLE files ADD COLUMN preview TEXT;
CREATE INDEX files_part ON files(part_of);
UPDATE files SET stale = 1 WHERE kind = 1;
UPDATE sources SET scanned = 0;
PRAGMA user_version = 4;
";

/// Version 5 remembers who signs in to each server. Passwords are not kept here.
const TO_VERSION_5: &str = "
CREATE TABLE servers (
  host TEXT PRIMARY KEY,
  user TEXT NOT NULL
);
PRAGMA user_version = 5;
";

/// Version 6 saves fingerprints, so a file is read once while it stays the
/// same, and the user's choices for a migration.
const TO_VERSION_6: &str = "
CREATE TABLE prints (
  volume TEXT NOT NULL,
  path TEXT NOT NULL,
  size INTEGER NOT NULL,
  modified INTEGER NOT NULL,
  sample BLOB NOT NULL,
  whole BLOB,
  PRIMARY KEY (volume, path)
);
CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
PRAGMA user_version = 6;
";

/// Version 7 saves a removal so it can be resumed, and the files renamed just
/// before they are deleted so their names can be given back.
const TO_VERSION_7: &str = "
CREATE TABLE removal_run (id INTEGER PRIMARY KEY CHECK (id = 1), totals TEXT NOT NULL);
CREATE TABLE removal_jobs (id INTEGER PRIMARY KEY, job TEXT NOT NULL);
CREATE TABLE removal_items (
  id INTEGER PRIMARY KEY,
  job INTEGER NOT NULL,
  target TEXT NOT NULL,
  reason TEXT
);
CREATE TABLE removal_renamed (
  original TEXT PRIMARY KEY,
  aside TEXT NOT NULL,
  volume TEXT NOT NULL
);
PRAGMA user_version = 7;
";

/// One file of a library item.
pub struct ItemPart {
    pub item: i64,
    pub source: i64,
    pub stream: bool,
    /// The item's name.
    pub name: String,
    pub path: PathBuf,
    pub volume: String,
    pub size: i64,
    pub modified: i64,
    pub cloud: bool,
}

/// A sample fingerprint and, if the whole file has been read, a full one.
pub type Print = ([u8; 32], Option<[u8; 32]>);

/// Files that are items of their own: not part of a stream, and either a
/// stream's item or something that can be opened by itself.
const SHOWN: &str = "f.part_of IS NULL AND (f.stream IS NOT NULL OR (f.kind != 3 AND f.piece = 0))";

/// What the viewer needs to know about an item.
#[derive(Debug)]
pub struct Item {
    pub stream: bool,
    pub incomplete: bool,
    pub modified: i64,
    /// Each file and whether it is online only. The item's own file is first.
    pub files: Vec<(PathBuf, bool)>,
}

/// A folder to scan, on the drive with the ID `volume`. Network shares, and
/// systems where drives have no ID, leave it empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub path: PathBuf,
    pub volume: String,
    /// A drive's name. Empty for a folder.
    pub label: String,
}

impl From<&Path> for Target {
    fn from(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            volume: String::new(),
            label: String::new(),
        }
    }
}

impl From<&str> for Target {
    fn from(path: &str) -> Self {
        Path::new(path).into()
    }
}

impl From<&Target> for Target {
    fn from(target: &Target) -> Self {
        target.clone()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: i64,
    pub path: String,
    #[serde(skip)]
    pub volume: String,
    pub label: String,
    /// True once a scan of this source has finished.
    pub scanned: bool,
    pub count: i64,
    /// False while the folder cannot be reached. Set by the caller.
    pub online: bool,
    /// Set by the caller when its server needs the user to sign in again.
    pub sign_in: Option<Login>,
}

/// Who signs in to a server.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Login {
    pub host: String,
    pub user: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRow {
    pub id: i64,
    pub source: i64,
    pub name: String,
    /// "photo", "video", "audio" or "stream".
    pub kind: &'static str,
    /// For a stream, the size of all its files together.
    pub size: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// The length of a video, sound or stream in milliseconds.
    pub duration: Option<i64>,
    /// A stream's qualities, such as "1080p", best first.
    pub qualities: Vec<String>,
    /// A stream's pieces that no playlist describes.
    pub incomplete: bool,
    /// How many files the item is made of.
    pub files: i64,
    /// Changes when the file changes, so old thumbnails are not reused.
    pub version: i64,
    /// When a photo or video says it was taken, or else when the file last
    /// changed, in milliseconds. For sorting.
    pub date: i64,
    pub cloud: bool,
}

#[derive(Debug)]
pub struct FileRecord {
    pub path: PathBuf,
    pub kind: Kind,
    pub size: i64,
    pub modified: i64,
    pub cloud: bool,
}

#[derive(Debug, PartialEq)]
pub enum AddSource {
    /// A new source. `replaced` lists sources that were inside it.
    Added { id: i64, replaced: Vec<i64> },
    /// The folder is already a source.
    Existing(i64),
    /// An existing source's scan includes the folder, so its files are listed.
    Inside,
}

/// What changed when the user confirmed which locations to scan.
#[derive(Debug, Default)]
pub struct Scope {
    pub removed_sources: Vec<i64>,
    /// Files of removed sources, whose thumbnails can be deleted.
    pub forgotten_files: Vec<i64>,
    /// Sources to scan now.
    pub scan: Vec<i64>,
}

pub struct Index {
    conn: Connection,
}

impl Index {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // The index can be rebuilt, so do not flush to disk after every write.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version == 0 {
            conn.execute_batch(&format!("BEGIN; {SCHEMA} COMMIT;"))?;
        }
        if version < 2 {
            // Replacing a table must not delete the rows that refer to it.
            conn.pragma_update(None, "foreign_keys", false)?;
            conn.execute_batch(&format!("BEGIN; {TO_VERSION_2} COMMIT;"))?;
        }
        if version < 3 {
            conn.execute_batch(&format!("BEGIN; {TO_VERSION_3} COMMIT;"))?;
        }
        if version < 4 {
            conn.execute_batch(&format!("BEGIN; {TO_VERSION_4} COMMIT;"))?;
        }
        if version < 5 {
            conn.execute_batch(&format!("BEGIN; {TO_VERSION_5} COMMIT;"))?;
        }
        if version < 6 {
            conn.execute_batch(&format!("BEGIN; {TO_VERSION_6} COMMIT;"))?;
        }
        if version < 7 {
            conn.execute_batch(&format!("BEGIN; {TO_VERSION_7} COMMIT;"))?;
        }
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(Self { conn })
    }

    /// Adds a folder, keeping every file under exactly one source.
    pub fn add_source(&mut self, target: impl Into<Target>) -> rusqlite::Result<AddSource> {
        let target = target.into();
        let path = target.path.as_path();
        let tx = self.conn.transaction()?;
        // Only folders on the same drive can include one another.
        let existing: Vec<(i64, String)> = tx
            .prepare("SELECT id, path FROM sources WHERE volume = ?1")?
            .query_map([&target.volume], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;

        for (id, other) in &existing {
            let other_path = Path::new(other);
            if other_path == path {
                if !target.label.is_empty() {
                    tx.execute(
                        "UPDATE sources SET label = ?1 WHERE id = ?2",
                        params![target.label, id],
                    )?;
                    tx.commit()?;
                }
                return Ok(AddSource::Existing(*id));
            }
            if skip::covers(other_path, path) {
                return Ok(AddSource::Inside);
            }
        }

        tx.execute(
            "INSERT INTO sources (path, volume, label) VALUES (?1, ?2, ?3)",
            params![path.to_string_lossy(), target.volume, target.label],
        )?;
        let id = tx.last_insert_rowid();

        // Move files from folders the new one includes, then drop those sources.
        // A folder its scan would skip stays a source of its own.
        let mut replaced = Vec::new();
        for (other_id, other) in &existing {
            if skip::covers(path, Path::new(other)) {
                tx.execute(
                    "UPDATE files SET source_id = ?1 WHERE source_id = ?2",
                    params![id, other_id],
                )?;
                tx.execute("DELETE FROM sources WHERE id = ?1", [other_id])?;
                replaced.push(*other_id);
            }
        }
        tx.commit()?;
        Ok(AddSource::Added { id, replaced })
    }

    /// Removes a source from the index and returns the ids of its files.
    pub fn remove_source(&mut self, id: i64) -> rusqlite::Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        let files = tx
            .prepare("SELECT id FROM files WHERE source_id = ?1")?
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tx.execute("DELETE FROM sources WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(files)
    }

    /// Forgets files that are known to be gone, and returns their ids.
    pub fn forget_files(&mut self, volume: &str, paths: &[String]) -> rusqlite::Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        let mut forgotten = Vec::new();
        for path in paths {
            let ids: Vec<i64> = tx
                .prepare_cached("SELECT id FROM files WHERE volume = ?1 AND path = ?2")?
                .query_map([volume, path], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in ids {
                tx.execute("DELETE FROM files WHERE id = ?1", [id])?;
                // A stream's other files no longer have it to belong to.
                tx.execute("UPDATE files SET part_of = NULL WHERE part_of = ?1", [id])?;
                forgotten.push(id);
            }
        }
        tx.commit()?;
        Ok(forgotten)
    }

    /// Makes the library's sources match the chosen folders. A folder that
    /// another chosen folder includes does not become a source of its own.
    pub fn set_scope(&mut self, chosen: &[Target]) -> rusqlite::Result<Scope> {
        let mut scope = Scope::default();
        for source in self.sources()? {
            let kept = chosen.iter().any(|target| {
                target.volume == source.volume && target.path == Path::new(&source.path)
            });
            if !kept {
                scope.forgotten_files.extend(self.remove_source(source.id)?);
                scope.removed_sources.push(source.id);
            }
        }
        // Outer folders first, so inner ones are found to be included.
        let mut ordered: Vec<&Target> = chosen.iter().collect();
        ordered.sort_by_key(|target| target.path.components().count());
        for target in ordered {
            match self.add_source(target)? {
                AddSource::Added { id, replaced } => {
                    scope.removed_sources.extend(replaced);
                    scope.scan.push(id);
                }
                AddSource::Existing(id) => scope.scan.push(id),
                AddSource::Inside => {}
            }
        }
        scope.scan.retain(|id| !scope.removed_sources.contains(id));
        // An interrupted rescan is then resumed the next time the app starts.
        for id in &scope.scan {
            self.mark_unscanned(*id)?;
        }
        Ok(scope)
    }

    pub fn mark_unscanned(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("UPDATE sources SET scanned = 0 WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Records the drive of a source saved without one. If that drive already
    /// has the same source, this older one is removed instead, and the ids of
    /// its files are returned.
    pub fn set_volume(&mut self, id: i64, volume: &str) -> rusqlite::Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE OR IGNORE sources SET volume = ?1 WHERE id = ?2",
            params![volume, id],
        )?;
        if changed == 0 {
            drop(tx);
            return self.remove_source(id);
        }
        tx.execute(
            "UPDATE OR REPLACE files SET volume = ?1 WHERE source_id = ?2",
            params![volume, id],
        )?;
        tx.commit()?;
        Ok(Vec::new())
    }

    /// Rewrites the saved paths of a drive that now has another letter.
    pub fn move_drive(&mut self, volume: &str, from: char, to: char) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        let values = params![volume, from.to_string(), to.to_string()];
        tx.execute(
            "UPDATE sources SET path = ?3 || substr(path, 2),
               label = replace(label, '(' || ?2 || ':)', '(' || ?3 || ':)')
             WHERE volume = ?1 AND substr(path, 1, 1) = ?2",
            values,
        )?;
        tx.execute(
            "UPDATE files SET path = ?3 || substr(path, 2)
             WHERE volume = ?1 AND substr(path, 1, 1) = ?2",
            values,
        )?;
        tx.commit()
    }

    #[cfg(test)]
    pub fn source(&self, id: i64) -> rusqlite::Result<Option<Source>> {
        Ok(self.sources()?.into_iter().find(|source| source.id == id))
    }

    /// The drive and folder of one source, without counting its files.
    /// Each source's folder and the drive it is on.
    pub fn source_folders(&self) -> rusqlite::Result<Vec<(PathBuf, String)>> {
        self.conn
            .prepare_cached("SELECT path, volume FROM sources")?
            .query_map([], |row| {
                Ok((PathBuf::from(row.get::<_, String>(0)?), row.get(1)?))
            })?
            .collect()
    }

    pub fn source_target(&self, id: i64) -> rusqlite::Result<Option<Target>> {
        self.conn
            .query_row(
                "SELECT path, volume, label FROM sources WHERE id = ?1",
                [id],
                |row| {
                    Ok(Target {
                        path: PathBuf::from(row.get::<_, String>(0)?),
                        volume: row.get(1)?,
                        label: row.get(2)?,
                    })
                },
            )
            .optional()
    }

    pub fn file_source(&self, file_id: i64) -> rusqlite::Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT source_id FROM files WHERE id = ?1",
                [file_id],
                |row| row.get(0),
            )
            .optional()
    }

    /// A source's largest files that are on the drive, largest first.
    pub fn largest_files(&self, source_id: i64, limit: u32) -> rusqlite::Result<Vec<PathBuf>> {
        self.conn
            .prepare_cached(
                "SELECT path FROM files WHERE source_id = ?1 AND cloud = 0
                 ORDER BY size DESC LIMIT ?2",
            )?
            .query_map(params![source_id, limit], |row| {
                row.get::<_, String>(0).map(PathBuf::from)
            })?
            .collect()
    }

    /// A source's items that can have a thumbnail and are on the drive.
    pub fn local_files(&self, source_id: i64) -> rusqlite::Result<Vec<i64>> {
        self.conn
            .prepare(&format!(
                "SELECT f.id FROM files f
                 WHERE f.source_id = ?1 AND f.cloud = 0 AND f.kind != 2 AND {SHOWN}",
            ))?
            .query_map([source_id], |row| row.get(0))?
            .collect()
    }

    pub fn sources(&self) -> rusqlite::Result<Vec<Source>> {
        self.conn
            .prepare(&format!(
                "SELECT s.id, s.path, s.scanned, COUNT(f.id), s.volume, s.label
                 FROM sources s LEFT JOIN files f ON f.source_id = s.id AND {SHOWN}
                 GROUP BY s.id ORDER BY s.id",
            ))?
            .query_map([], |row| {
                Ok(Source {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    scanned: row.get(2)?,
                    count: row.get(3)?,
                    volume: row.get(4)?,
                    label: row.get(5)?,
                    online: true,
                    sign_in: None,
                })
            })?
            .collect()
    }

    /// Every item's files, an item's own file first.
    pub fn library_parts(&self) -> rusqlite::Result<Vec<ItemPart>> {
        self.conn
            .prepare(&format!(
                "SELECT i.id, f.source_id, i.stream IS NOT NULL, COALESCE(i.title, i.name),
                   f.path, f.volume, f.size, f.modified, f.cloud
                 FROM (SELECT * FROM files f WHERE {SHOWN}) i
                 JOIN files f ON f.id = i.id OR f.part_of = i.id
                 ORDER BY i.id, f.id != i.id, f.path",
            ))?
            .query_map([], |row| {
                Ok(ItemPart {
                    item: row.get(0)?,
                    source: row.get(1)?,
                    stream: row.get(2)?,
                    name: row.get(3)?,
                    path: PathBuf::from(row.get::<_, String>(4)?),
                    volume: row.get(5)?,
                    size: row.get(6)?,
                    modified: row.get(7)?,
                    cloud: row.get(8)?,
                })
            })?
            .collect()
    }

    /// The saved fingerprints of a file that still has this size and date.
    pub fn print(
        &self,
        volume: &str,
        path: &str,
        size: u64,
        modified: i64,
    ) -> rusqlite::Result<Option<Print>> {
        self.conn
            .prepare_cached(
                "SELECT sample, whole FROM prints
                 WHERE volume = ?1 AND path = ?2 AND size = ?3 AND modified = ?4",
            )?
            .query_row(params![volume, path, size as i64, modified], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
    }

    pub fn save_print(
        &self,
        volume: &str,
        path: &str,
        size: u64,
        modified: i64,
        (sample, whole): Print,
    ) -> rusqlite::Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO prints (volume, path, size, modified, sample, whole)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![volume, path, size as i64, modified, sample, whole])?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            [key, value],
        )?;
        Ok(())
    }

    pub fn servers(&self) -> rusqlite::Result<Vec<Login>> {
        self.conn
            .prepare("SELECT host, user FROM servers ORDER BY host")?
            .query_map([], |row| {
                Ok(Login {
                    host: row.get(0)?,
                    user: row.get(1)?,
                })
            })?
            .collect()
    }

    pub fn server_user(&self, host: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row("SELECT user FROM servers WHERE host = ?1", [host], |row| {
                row.get(0)
            })
            .optional()
    }

    pub fn save_server(&self, login: &Login) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO servers (host, user) VALUES (?1, ?2)
             ON CONFLICT (host) DO UPDATE SET user = ?2",
            params![login.host, login.user],
        )?;
        Ok(())
    }

    pub fn forget_server(&self, host: &str) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM servers WHERE host = ?1", [host])?;
        Ok(())
    }

    pub fn source_path(&self, id: i64) -> rusqlite::Result<Option<PathBuf>> {
        self.conn
            .query_row("SELECT path FROM sources WHERE id = ?1", [id], |row| {
                row.get::<_, String>(0).map(PathBuf::from)
            })
            .optional()
    }

    /// Largest first.
    pub fn media(&self) -> rusqlite::Result<Vec<MediaRow>> {
        self.conn
            .prepare(&format!(
                "SELECT f.id, COALESCE(f.title, f.name), f.kind,
                   f.size + COALESCE(p.size, 0) AS total,
                   IIF(f.stream IS NULL, f.width, f.stream_width),
                   IIF(f.stream IS NULL, f.height, f.stream_height),
                   f.modified, f.cloud, f.source_id,
                   IIF(f.stream IS NULL, f.duration, f.stream_duration),
                   f.stream, f.incomplete, 1 + COALESCE(p.files, 0),
                   COALESCE(f.taken, f.modified)
                 FROM files f LEFT JOIN
                   (SELECT part_of, SUM(size) AS size, COUNT(*) AS files
                    FROM files WHERE part_of IS NOT NULL GROUP BY part_of) p
                   ON p.part_of = f.id
                 WHERE {SHOWN}
                 ORDER BY total DESC, 2, f.id",
            ))?
            .query_map([], |row| {
                let stream: Option<String> = row.get(10)?;
                let kind = match (&stream, Kind::from_db(row.get(2)?)) {
                    (Some(_), _) => "stream",
                    (None, Kind::Video) => "video",
                    (None, Kind::Audio) => "audio",
                    (None, _) => "photo",
                };
                Ok(MediaRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    kind,
                    size: row.get(3)?,
                    width: row.get(4)?,
                    height: row.get(5)?,
                    version: row.get(6)?,
                    cloud: row.get(7)?,
                    source: row.get(8)?,
                    duration: row.get(9)?,
                    qualities: stream
                        .unwrap_or_default()
                        .split(',')
                        .filter(|quality| !quality.is_empty())
                        .map(str::to_string)
                        .collect(),
                    incomplete: row.get(11)?,
                    files: row.get(12)?,
                    date: row.get(13)?,
                })
            })?
            .collect()
    }

    /// A source's files, for finding the streams among them.
    pub fn stream_candidates(&self, source_id: i64) -> rusqlite::Result<Vec<Candidate>> {
        self.conn
            .prepare("SELECT id, path, piece, cloud FROM files WHERE source_id = ?1")?
            .query_map([source_id], |row| {
                Ok(Candidate {
                    id: row.get(0)?,
                    path: PathBuf::from(row.get::<_, String>(1)?),
                    piece: row.get(2)?,
                    cloud: row.get(3)?,
                })
            })?
            .collect()
    }

    /// Replaces how a source's files are grouped into streams.
    pub fn set_streams(&mut self, source_id: i64, groups: &[Group]) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE files SET part_of = NULL, stream = NULL, title = NULL, incomplete = 0,
               stream_width = NULL, stream_height = NULL, stream_duration = NULL, preview = NULL
             WHERE source_id = ?1",
            [source_id],
        )?;
        {
            let mut head = tx.prepare_cached(
                "UPDATE files SET stream = ?2, title = ?3, incomplete = ?4, stream_width = ?5,
                   stream_height = ?6, stream_duration = ?7, preview = ?8
                 WHERE id = ?1",
            )?;
            let mut part = tx.prepare_cached("UPDATE files SET part_of = ?2 WHERE id = ?1")?;
            for group in groups {
                let preview: Vec<String> = group.preview.iter().map(i64::to_string).collect();
                head.execute(params![
                    group.head,
                    group.qualities.join(","),
                    group.title,
                    group.incomplete,
                    group.width,
                    group.height,
                    group.duration,
                    preview.join(",")
                ])?;
                for id in &group.parts {
                    part.execute([*id, group.head])?;
                }
            }
        }
        tx.commit()
    }

    /// For a stream's item, the files to make its thumbnail from. None for a
    /// file that is not a stream.
    pub fn preview(&self, id: i64) -> rusqlite::Result<Option<Vec<PathBuf>>> {
        let found: Option<Option<String>> = self
            .conn
            .query_row("SELECT preview FROM files WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        let Some(ids) = found.flatten() else {
            return Ok(None);
        };
        let mut paths = Vec::new();
        for id in ids.split(',').filter_map(|id| id.parse::<i64>().ok()) {
            if let Some(file) = self.file(id)? {
                paths.push(file.path);
            }
        }
        Ok(Some(paths))
    }

    /// None if `id` is not an item of its own.
    pub fn item(&self, id: i64) -> rusqlite::Result<Option<Item>> {
        let found = self
            .conn
            .query_row(
                &format!(
                    "SELECT f.stream IS NOT NULL, f.incomplete, f.modified
                     FROM files f WHERE f.id = ?1 AND {SHOWN}"
                ),
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((stream, incomplete, modified)) = found else {
            return Ok(None);
        };
        let files = self
            .conn
            .prepare(
                "SELECT path, cloud FROM files WHERE id = ?1 OR part_of = ?1
                 ORDER BY id != ?1, path",
            )?
            .query_map([id], |row| {
                Ok((PathBuf::from(row.get::<_, String>(0)?), row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(Item {
            stream,
            incomplete,
            modified,
            files,
        }))
    }

    /// The path, type, modified time and cloud state of one indexed file.
    pub fn file(&self, id: i64) -> rusqlite::Result<Option<FileRecord>> {
        self.conn
            .query_row(
                "SELECT path, kind, size, modified, cloud FROM files WHERE id = ?1",
                [id],
                |row| {
                    Ok(FileRecord {
                        path: PathBuf::from(row.get::<_, String>(0)?),
                        kind: Kind::from_db(row.get(1)?),
                        size: row.get(2)?,
                        modified: row.get(3)?,
                        cloud: row.get(4)?,
                    })
                },
            )
            .optional()
    }

    /// Marks an unchanged file as seen. Returns false if it must be read again.
    pub fn touch_unchanged(
        &self,
        source_id: i64,
        file: &FileRecord,
        scan: i64,
    ) -> rusqlite::Result<bool> {
        let changed = self.conn.execute(
            "UPDATE files SET seen = ?1, source_id = ?2
             WHERE volume = (SELECT volume FROM sources WHERE id = ?2)
               AND path = ?3 AND size = ?4 AND modified = ?5 AND cloud = ?6 AND stale = 0",
            params![
                scan,
                source_id,
                file.path.to_string_lossy(),
                file.size,
                file.modified,
                file.cloud
            ],
        )?;
        Ok(changed > 0)
    }

    pub fn upsert_files(
        &mut self,
        source_id: i64,
        files: &[(FileRecord, Header)],
        scan: i64,
    ) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut statement = tx.prepare_cached(
                "INSERT INTO files
                   (source_id, volume, path, name, kind, size, modified, taken, width, height,
                    cloud, seen, duration, piece)
                 VALUES (?1, (SELECT volume FROM sources WHERE id = ?1),
                         ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(volume, path) DO UPDATE SET
                   source_id = ?1, name = ?3, kind = ?4, size = ?5, modified = ?6,
                   taken = ?7, width = ?8, height = ?9, cloud = ?10, seen = ?11,
                   duration = ?12, piece = ?13, stale = 0",
            )?;
            for (file, header) in files {
                let name = file.path.file_name().unwrap_or_default();
                statement.execute(params![
                    source_id,
                    file.path.to_string_lossy(),
                    name.to_string_lossy(),
                    file.kind.to_db(),
                    file.size,
                    file.modified,
                    header.taken,
                    header.width,
                    header.height,
                    file.cloud,
                    scan,
                    header.duration,
                    header.piece
                ])?;
            }
        }
        tx.commit()
    }

    /// Finishes a scan. Files that were not seen are forgotten, except those under
    /// `unreadable`, where we cannot know whether they still exist.
    /// Returns the ids of the forgotten files.
    pub fn finish_scan(
        &mut self,
        source_id: i64,
        scan: i64,
        unreadable: &[PathBuf],
    ) -> rusqlite::Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        let stale: Vec<(i64, String)> = tx
            .prepare("SELECT id, path FROM files WHERE source_id = ?1 AND seen <> ?2")?
            .query_map([source_id, scan], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut removed = Vec::new();
        for (id, path) in stale {
            if unreadable
                .iter()
                .any(|dir| Path::new(&path).starts_with(dir))
            {
                continue;
            }
            tx.execute("DELETE FROM files WHERE id = ?1", [id])?;
            removed.push(id);
        }
        tx.execute("UPDATE sources SET scanned = 1 WHERE id = ?1", [source_id])?;
        tx.commit()?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(path: &str) -> (FileRecord, Header) {
        (
            FileRecord {
                path: PathBuf::from(path),
                kind: Kind::Photo,
                size: 1,
                modified: 1,
                cloud: false,
            },
            Header::default(),
        )
    }

    fn added(result: AddSource) -> i64 {
        match result {
            AddSource::Added { id, .. } => id,
            other => panic!("expected a new source, got {other:?}"),
        }
    }

    #[test]
    fn a_folder_inside_a_source_is_not_added_twice() {
        let mut index = Index::in_memory().unwrap();
        let id = added(index.add_source(Path::new("/media")).unwrap());

        assert_eq!(
            index.add_source(Path::new("/media")).unwrap(),
            AddSource::Existing(id)
        );
        assert_eq!(
            index.add_source(Path::new("/media/day1")).unwrap(),
            AddSource::Inside
        );
        // A shared name prefix is not the same as being inside.
        added(index.add_source(Path::new("/media-old")).unwrap());
    }

    #[test]
    fn a_parent_folder_takes_over_its_sources_without_duplicating_files() {
        let mut index = Index::in_memory().unwrap();
        let child = added(index.add_source(Path::new("/media/day1")).unwrap());
        index
            .upsert_files(child, &[record("/media/day1/a.jpg")], 1)
            .unwrap();

        let result = index.add_source(Path::new("/media")).unwrap();
        let AddSource::Added { id, replaced } = result else {
            panic!("expected a new source");
        };

        assert_eq!(replaced, vec![child]);
        let sources = index.sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!((sources[0].id, sources[0].count), (id, 1));
    }

    #[test]
    fn a_folder_a_parent_would_skip_stays_its_own_source() {
        let mut index = Index::in_memory().unwrap();
        let art = added(
            index
                .add_source(Path::new("/media/node_modules/art"))
                .unwrap(),
        );

        let result = index.add_source(Path::new("/media")).unwrap();

        assert!(matches!(result, AddSource::Added { replaced, .. } if replaced.is_empty()));
        assert_eq!(index.sources().unwrap()[0].id, art);
        assert_eq!(index.sources().unwrap().len(), 2);
    }

    #[test]
    fn confirming_a_scope_adds_removes_and_rescans() {
        let mut index = Index::in_memory().unwrap();
        let old = added(index.add_source(Path::new("/old")).unwrap());
        let kept = added(index.add_source(Path::new("/kept")).unwrap());
        index.upsert_files(old, &[record("/old/a.jpg")], 1).unwrap();
        index.finish_scan(kept, 1, &[]).unwrap();

        let scope = index
            .set_scope(&["/new/day1".into(), "/kept".into(), "/new".into()])
            .unwrap();

        assert_eq!(scope.removed_sources, [old]);
        assert_eq!(scope.forgotten_files.len(), 1);
        let sources = index.sources().unwrap();
        let paths: Vec<_> = sources.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(paths, ["/kept", "/new"]);
        assert_eq!(scope.scan.len(), 2);
        assert!(sources.iter().all(|source| !source.scanned));
    }

    #[test]
    fn finishing_a_scan_keeps_files_under_unreadable_folders() {
        let mut index = Index::in_memory().unwrap();
        let id = added(index.add_source(Path::new("/media")).unwrap());
        index
            .upsert_files(
                id,
                &[record("/media/gone.jpg"), record("/media/locked/kept.jpg")],
                1,
            )
            .unwrap();

        let removed = index
            .finish_scan(id, 2, &[PathBuf::from("/media/locked")])
            .unwrap();

        assert_eq!(removed.len(), 1);
        let names: Vec<_> = index.media().unwrap().into_iter().map(|m| m.name).collect();
        assert_eq!(names, vec!["kept.jpg"]);
    }

    #[test]
    fn removing_a_source_forgets_its_files() {
        let mut index = Index::in_memory().unwrap();
        let id = added(index.add_source(Path::new("/media")).unwrap());
        index
            .upsert_files(id, &[record("/media/a.jpg")], 1)
            .unwrap();

        assert_eq!(index.remove_source(id).unwrap().len(), 1);
        assert!(index.media().unwrap().is_empty());
    }

    fn on(volume: &str, path: &str) -> Target {
        Target {
            volume: volume.into(),
            ..Target::from(path)
        }
    }

    #[test]
    fn two_drives_that_used_the_same_letter_are_both_kept() {
        let mut index = Index::in_memory().unwrap();
        let first = added(index.add_source(on("AAAA", r"F:\DCIM")).unwrap());
        index
            .upsert_files(first, &[record(r"F:\DCIM\a.jpg")], 1)
            .unwrap();

        let second = added(index.add_source(on("BBBB", r"F:\DCIM")).unwrap());
        index
            .upsert_files(second, &[record(r"F:\DCIM\a.jpg")], 2)
            .unwrap();

        let sources = index.sources().unwrap();
        assert_eq!((sources[0].count, sources[1].count), (1, 1));
        assert_eq!(index.media().unwrap().len(), 2);
    }

    #[test]
    fn a_drive_with_a_new_letter_keeps_its_files() {
        let mut index = Index::in_memory().unwrap();
        let target = Target {
            label: "CARD (F:)".into(),
            ..on("AAAA", r"F:\")
        };
        let id = added(index.add_source(&target).unwrap());
        index.upsert_files(id, &[record(r"F:\a.jpg")], 1).unwrap();
        let file = index.media().unwrap()[0].id;

        index.move_drive("AAAA", 'F', 'G').unwrap();

        let source = index.source(id).unwrap().unwrap();
        assert_eq!(
            (source.path.as_str(), source.label.as_str()),
            (r"G:\", "CARD (G:)")
        );
        assert_eq!(
            index.file(file).unwrap().unwrap().path,
            PathBuf::from(r"G:\a.jpg")
        );
    }

    #[test]
    fn an_older_library_is_upgraded_without_losing_anything() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library.db");
        let old = Connection::open(&file).unwrap();
        old.execute_batch(&format!(
            "{SCHEMA}
             INSERT INTO sources (id, path, scanned) VALUES (7, '/media', 1);
             INSERT INTO files (id, source_id, path, name, kind, size, modified, seen)
             VALUES (42, 7, '/media/a.jpg', 'a.jpg', 0, 1, 1, 1);"
        ))
        .unwrap();
        drop(old);

        let mut index = Index::open(&file).unwrap();

        let sources = index.sources().unwrap();
        assert_eq!(
            (sources[0].id, sources[0].count, sources[0].scanned),
            (7, 1, false)
        );
        assert_eq!(index.media().unwrap()[0].id, 42);
        assert!(index.set_volume(7, "AAAA").unwrap().is_empty());
        let unchanged = record("/media/a.jpg").0;
        assert!(index.touch_unchanged(7, &unchanged, 2).unwrap());
        // Removing a source still removes its files.
        assert_eq!(index.remove_source(7).unwrap(), [42]);
        assert!(index.media().unwrap().is_empty());
    }

    #[test]
    fn upgrading_reads_earlier_videos_and_heic_photos_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library.db");
        let old = Connection::open(&file).unwrap();
        old.execute_batch(&format!(
            "{SCHEMA}
             INSERT INTO sources (id, path, scanned) VALUES (1, '/clips', 1), (2, '/stills', 1);
             INSERT INTO files (source_id, path, name, kind, size, modified, seen) VALUES
               (1, '/clips/a.mp4', 'a.mp4', 1, 1, 1, 1),
               (1, '/clips/b.HEIC', 'b.HEIC', 0, 1, 1, 1),
               (2, '/stills/c.jpg', 'c.jpg', 0, 1, 1, 1);"
        ))
        .unwrap();
        drop(old);

        let mut index = Index::open(&file).unwrap();

        let scanned: Vec<bool> = index.sources().unwrap().iter().map(|s| s.scanned).collect();
        // Every source is scanned again, to find sound and stream files.
        assert_eq!(scanned, [false, false]);
        let mut video = record("/clips/a.mp4");
        video.0.kind = Kind::Video;
        video.1.duration = Some(2_000);
        assert!(!index.touch_unchanged(1, &video.0, 2).unwrap());
        index.upsert_files(1, &[video], 2).unwrap();
        // Once read again, it counts as unchanged.
        let unchanged = record("/clips/a.mp4").0;
        assert!(index.touch_unchanged(1, &unchanged, 3).unwrap());
        let durations: Vec<Option<i64>> =
            index.media().unwrap().iter().map(|m| m.duration).collect();
        assert!(durations.contains(&Some(2_000)));
    }

    #[test]
    fn the_index_survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library.db");
        added(
            Index::open(&file)
                .unwrap()
                .add_source(Path::new("/media"))
                .unwrap(),
        );

        assert_eq!(Index::open(&file).unwrap().sources().unwrap().len(), 1);
    }
}