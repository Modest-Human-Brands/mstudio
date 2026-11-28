//! Walks a source folder and records its media. It only reads.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, UNIX_EPOCH};

use walkdir::{DirEntry, WalkDir};

use super::db::{FileRecord, Index};
use super::media::{self, Header, Kind};

const BATCH: usize = 200;

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub found: u64,
    /// Folders or files that could not be read.
    pub skipped: u64,
    pub removed: Vec<i64>,
    /// The source was removed while it was being scanned.
    pub cancelled: bool,
}

#[cfg(windows)]
mod attributes {
    use std::fs::Metadata;
    use std::os::windows::fs::MetadataExt;

    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

    pub fn is_hidden(metadata: &Metadata) -> bool {
        metadata.file_attributes() & (HIDDEN | SYSTEM) != 0
    }

    /// Reading such a file would download it from a cloud service.
    pub fn is_cloud_only(metadata: &Metadata) -> bool {
        metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
}

#[cfg(not(windows))]
mod attributes {
    use std::fs::Metadata;

    pub fn is_hidden(_: &Metadata) -> bool {
        false
    }

    pub fn is_cloud_only(_: &Metadata) -> bool {
        false
    }
}

/// Hidden and system entries are skipped, except the folder the user chose.
fn is_wanted(entry: &DirEntry) -> bool {
    entry.depth() == 0
        || (!entry.file_name().to_string_lossy().starts_with('.')
            && !entry
                .metadata()
                .is_ok_and(|metadata| attributes::is_hidden(&metadata)))
}

fn modified_millis(metadata: &Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as i64)
}

/// Saves a batch, unless the source has been removed in the meantime.
fn save(
    index: &Mutex<Index>,
    source_id: i64,
    batch: &mut Vec<(FileRecord, Header)>,
    scan: i64,
) -> rusqlite::Result<bool> {
    let mut index = index.lock().expect("library index lock");
    if index.source_path(source_id)?.is_none() {
        return Ok(false);
    }
    index.upsert_files(source_id, batch, scan)?;
    batch.clear();
    Ok(true)
}

/// Scans one source. `scan` must differ from every earlier scan of this source.
pub fn scan_source(
    index: &Mutex<Index>,
    source_id: i64,
    root: &Path,
    scan: i64,
    mut progress: impl FnMut(u64),
) -> Result<Outcome, String> {
    // If the folder itself cannot be read, keep everything already indexed.
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;

    let database = |error: rusqlite::Error| format!("Library database error: {error}");
    let mut outcome = Outcome::default();
    let mut unreadable: Vec<PathBuf> = Vec::new();
    let mut batch: Vec<(FileRecord, Header)> = Vec::new();
    let mut saved_at = Instant::now();

    let walker = WalkDir::new(root).follow_links(false).into_iter();
    for entry in walker.filter_entry(is_wanted) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                outcome.skipped += 1;
                unreadable.push(error.path().unwrap_or(root).to_path_buf());
                continue;
            }
        };
        // Links are neither followed nor listed.
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(kind) = Kind::from_path(entry.path()) else {
            continue;
        };
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => {
                outcome.skipped += 1;
                unreadable.push(entry.path().to_path_buf());
                continue;
            }
        };
        let file = FileRecord {
            path: entry.path().to_path_buf(),
            kind,
            size: metadata.len() as i64,
            modified: modified_millis(&metadata),
            cloud: attributes::is_cloud_only(&metadata),
        };
        outcome.found += 1;

        let unchanged = index
            .lock()
            .expect("library index lock")
            .touch_unchanged(source_id, &file, scan)
            .map_err(database)?;
        if !unchanged {
            let header = if file.cloud {
                Header::default()
            } else {
                media::read_header(&file.path, kind)
            };
            batch.push((file, header));
        }

        if batch.len() >= BATCH || saved_at.elapsed().as_millis() >= 750 {
            if !save(index, source_id, &mut batch, scan).map_err(database)? {
                outcome.cancelled = true;
                return Ok(outcome);
            }
            progress(outcome.found);
            saved_at = Instant::now();
        }
    }

    if !save(index, source_id, &mut batch, scan).map_err(database)? {
        outcome.cancelled = true;
        return Ok(outcome);
    }
    // The drive may have been disconnected part way through.
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    outcome.removed = index
        .lock()
        .expect("library index lock")
        .finish_scan(source_id, scan, &unreadable)
        .map_err(database)?;
    progress(outcome.found);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::db::AddSource;
    use super::*;

    fn setup(root: &Path) -> (Mutex<Index>, i64) {
        let mut index = Index::in_memory().unwrap();
        let AddSource::Added { id, .. } = index.add_source(root).unwrap() else {
            panic!("expected a new source");
        };
        (Mutex::new(index), id)
    }

    fn write(root: &Path, name: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"test").unwrap();
    }

    fn names(index: &Mutex<Index>) -> Vec<String> {
        let mut names: Vec<_> = index
            .lock()
            .unwrap()
            .media()
            .unwrap()
            .into_iter()
            .map(|media| media.name)
            .collect();
        names.sort();
        names
    }

    fn run(index: &Mutex<Index>, id: i64, root: &Path, scan: i64) -> Outcome {
        scan_source(index, id, root, scan, |_| {}).unwrap()
    }

    #[test]
    fn lists_media_in_subfolders_and_leaves_the_files_alone() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.jpg");
        write(dir.path(), "nested/b.mp4");
        write(dir.path(), "notes.txt");
        write(dir.path(), ".cache/c.jpg");
        let (index, id) = setup(dir.path());

        let outcome = run(&index, id, dir.path(), 1);

        assert_eq!(outcome.found, 2);
        assert_eq!(names(&index), ["a.jpg", "b.mp4"]);
        assert_eq!(fs::read(dir.path().join("a.jpg")).unwrap(), b"test");
    }

    #[test]
    fn a_rescan_updates_changes_and_forgets_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "keep.jpg");
        write(dir.path(), "delete.jpg");
        let (index, id) = setup(dir.path());
        run(&index, id, dir.path(), 1);

        fs::remove_file(dir.path().join("delete.jpg")).unwrap();
        fs::write(dir.path().join("keep.jpg"), b"longer content").unwrap();
        let outcome = run(&index, id, dir.path(), 2);

        assert_eq!(outcome.removed.len(), 1);
        let media = index.lock().unwrap().media().unwrap();
        assert_eq!(media.len(), 1);
        assert_eq!(media[0].size, 14);
    }

    #[test]
    fn a_missing_source_keeps_its_saved_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("card");
        write(&root, "a.jpg");
        let (index, id) = setup(&root);
        run(&index, id, &root, 1);

        fs::remove_dir_all(&root).unwrap();

        assert!(scan_source(&index, id, &root, 2, |_| {}).is_err());
        assert_eq!(names(&index), ["a.jpg"]);
    }

    #[test]
    fn a_removed_source_cancels_its_scan() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.jpg");
        let (index, id) = setup(dir.path());
        index.lock().unwrap().remove_source(id).unwrap();

        assert!(run(&index, id, dir.path(), 1).cancelled);
        assert!(names(&index).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn skips_hidden_folders_and_does_not_follow_folder_links() {
        use std::process::Command;

        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write(outside.path(), "outside.jpg");
        write(dir.path(), "a.jpg");
        write(dir.path(), "secret/hidden.jpg");
        let hidden = Command::new("attrib")
            .arg("+h")
            .arg(dir.path().join("secret"))
            .status()
            .unwrap();
        assert!(hidden.success());
        let junction = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(dir.path().join("link"))
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(junction.status.success());
        let (index, id) = setup(dir.path());

        run(&index, id, dir.path(), 1);

        assert_eq!(names(&index), ["a.jpg"]);
        // Remove the link itself so cleanup cannot reach its target.
        fs::remove_dir(dir.path().join("link")).unwrap();
    }
}