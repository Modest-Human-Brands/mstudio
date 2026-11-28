//! The saved library index. It records media files; it never changes them.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::media::{Header, Kind};
use super::skip;

const SCHEMA_VERSION: i64 = 1;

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
";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: i64,
    pub path: String,
    /// True once a scan of this source has finished.
    pub scanned: bool,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRow {
    pub id: i64,
    pub name: String,
    pub kind: Kind,
    pub size: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Changes when the file changes, so old thumbnails are not reused.
    pub version: i64,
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
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // The index can be rebuilt, so do not flush to disk after every write.
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version == 0 {
            conn.execute_batch(&format!(
                "BEGIN; {SCHEMA} PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"
            ))?;
        }
        Ok(Self { conn })
    }

    /// Adds a folder, keeping every file under exactly one source.
    pub fn add_source(&mut self, path: &Path) -> rusqlite::Result<AddSource> {
        let tx = self.conn.transaction()?;
        let existing: Vec<(i64, String)> = tx
            .prepare("SELECT id, path FROM sources")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;

        for (id, other) in &existing {
            let other_path = Path::new(other);
            if other_path == path {
                return Ok(AddSource::Existing(*id));
            }
            if skip::covers(other_path, path) {
                return Ok(AddSource::Inside);
            }
        }

        tx.execute(
            "INSERT INTO sources (path) VALUES (?1)",
            [path.to_string_lossy()],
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

    /// Makes the library's sources match the chosen folders. A folder that
    /// another chosen folder includes does not become a source of its own.
    pub fn set_scope(&mut self, chosen: &[PathBuf]) -> rusqlite::Result<Scope> {
        let mut scope = Scope::default();
        for source in self.sources()? {
            if !chosen.iter().any(|path| path == Path::new(&source.path)) {
                scope.forgotten_files.extend(self.remove_source(source.id)?);
                scope.removed_sources.push(source.id);
            }
        }
        // Outer folders first, so inner ones are found to be included.
        let mut ordered: Vec<&PathBuf> = chosen.iter().collect();
        ordered.sort_by_key(|path| path.components().count());
        for path in ordered {
            match self.add_source(path)? {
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
            self.conn
                .execute("UPDATE sources SET scanned = 0 WHERE id = ?1", [id])?;
        }
        Ok(scope)
    }

    pub fn sources(&self) -> rusqlite::Result<Vec<Source>> {
        self.conn
            .prepare(
                "SELECT s.id, s.path, s.scanned, COUNT(f.id)
                 FROM sources s LEFT JOIN files f ON f.source_id = s.id
                 GROUP BY s.id ORDER BY s.id",
            )?
            .query_map([], |row| {
                Ok(Source {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    scanned: row.get(2)?,
                    count: row.get(3)?,
                })
            })?
            .collect()
    }

    pub fn source_path(&self, id: i64) -> rusqlite::Result<Option<PathBuf>> {
        self.conn
            .query_row("SELECT path FROM sources WHERE id = ?1", [id], |row| {
                row.get::<_, String>(0).map(PathBuf::from)
            })
            .optional()
    }

    /// Newest first, by the date taken or else the date modified.
    pub fn media(&self) -> rusqlite::Result<Vec<MediaRow>> {
        self.conn
            .prepare(
                "SELECT id, name, kind, size, width, height, modified, cloud FROM files
                 ORDER BY COALESCE(taken, modified) DESC, name, id",
            )?
            .query_map([], |row| {
                Ok(MediaRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    kind: Kind::from_db(row.get(2)?),
                    size: row.get(3)?,
                    width: row.get(4)?,
                    height: row.get(5)?,
                    version: row.get(6)?,
                    cloud: row.get(7)?,
                })
            })?
            .collect()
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
             WHERE path = ?3 AND size = ?4 AND modified = ?5 AND cloud = ?6",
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
                   (source_id, path, name, kind, size, modified, taken, width, height, cloud, seen)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(path) DO UPDATE SET
                   source_id = ?1, name = ?3, kind = ?4, size = ?5, modified = ?6,
                   taken = ?7, width = ?8, height = ?9, cloud = ?10, seen = ?11",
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
                    scan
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