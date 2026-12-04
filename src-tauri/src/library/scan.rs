//! Walks a source folder and records its media. It only reads.

use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Serialize, Serializer};

use super::db::{FileRecord, Index};
use super::media::{self, Header, Kind};
use super::skip::{self, attributes};
use super::streams;
use super::workers::POOL;

const BATCH: usize = 64;

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub found: u64,
    /// Folders or files that could not be read.
    pub skipped: u64,
    pub removed: Vec<i64>,
    /// The source was removed while it was being scanned.
    pub cancelled: bool,
    pub times: Times,
}

fn millis<S: Serializer>(time: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u64(time.as_millis() as u64)
}

/// How many files had their details read, and the time spent on them. Files are
/// read several at once, so these times add up to more than the wait for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Reads {
    pub count: u64,
    #[serde(serialize_with = "millis")]
    pub time: Duration,
}

/// Where a finished scan spent its time, leaving out pauses.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Times {
    #[serde(serialize_with = "millis")]
    pub total: Duration,
    pub folders: u64,
    /// Listing what the folders hold, and leaving out what is skipped.
    #[serde(serialize_with = "millis")]
    pub listing: Duration,
    /// Waiting for the details of new and changed files.
    #[serde(serialize_with = "millis")]
    pub details: Duration,
    pub photos: Reads,
    pub videos: Reads,
    pub sounds: Reads,
    pub stream_files: Reads,
    #[serde(serialize_with = "millis")]
    pub database: Duration,
    #[serde(serialize_with = "millis")]
    pub grouping: Duration,
}

impl Times {
    fn reads(&mut self, kind: Kind) -> &mut Reads {
        match kind {
            Kind::Photo => &mut self.photos,
            Kind::Video => &mut self.videos,
            Kind::Audio => &mut self.sounds,
            Kind::Part => &mut self.stream_files,
        }
    }
}

/// Runs `work`, adding how long it took to `total`.
fn timed<T>(total: &mut Duration, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    *total += start.elapsed();
    result
}

/// Lets a running scan be paused or stopped. `()` never does either.
pub trait Control {
    fn is_paused(&self) -> bool {
        false
    }

    /// False once the source's drive is no longer the one being scanned.
    fn is_present(&self) -> bool {
        true
    }

    /// Waits while the scan is paused. Returns false if it must stop.
    fn proceed(&self) -> bool {
        true
    }
}

impl Control for () {}

pub(super) fn modified_millis(metadata: &Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as i64)
}

/// Reads the new files' details and saves them, unless the source has been
/// removed in the meantime.
fn save(
    index: &Mutex<Index>,
    source_id: i64,
    batch: &mut Vec<FileRecord>,
    scan: i64,
    times: &mut Times,
) -> rusqlite::Result<bool> {
    let read: Vec<(FileRecord, Header, Duration)> = timed(&mut times.details, || {
        POOL.install(|| {
            std::mem::take(batch)
                .into_par_iter()
                .map(|file| {
                    let start = Instant::now();
                    // Reading an online-only file would download it.
                    let header = if file.cloud {
                        Header::default()
                    } else {
                        media::read_header(&file.path, file.kind)
                    };
                    (file, header, start.elapsed())
                })
                .collect()
        })
    });
    let files: Vec<(FileRecord, Header)> = read
        .into_iter()
        .map(|(file, header, took)| {
            if !file.cloud {
                let reads = times.reads(file.kind);
                reads.count += 1;
                reads.time += took;
            }
            (file, header)
        })
        .collect();
    timed(&mut times.database, || {
        let mut index = index.lock().expect("library index lock");
        if index.source_path(source_id)?.is_none() {
            return Ok(false);
        }
        index.upsert_files(source_id, &files, scan)?;
        Ok(true)
    })
}

/// A playlist larger than this is not read.
const LARGEST_PLAYLIST: u64 = 8 * 1024 * 1024;

fn read_playlist(path: &Path) -> Option<String> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > LARGEST_PLAYLIST {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// Gathers each adaptive stream's files into one item. The index is not locked
/// while playlists are read.
fn group_streams(index: &Mutex<Index>, source_id: i64) -> rusqlite::Result<()> {
    let candidates = index
        .lock()
        .expect("library index lock")
        .stream_candidates(source_id)?;
    let groups = streams::group(&candidates, read_playlist);
    index
        .lock()
        .expect("library index lock")
        .set_streams(source_id, &groups)
}

fn gone(root: &Path) -> String {
    format!("{} was disconnected during the scan.", root.display())
}

/// Scans one source. `scan` must differ from every earlier scan of this source.
pub fn scan_source(
    index: &Mutex<Index>,
    source_id: i64,
    root: &Path,
    scan: i64,
    control: &impl Control,
    mut progress: impl FnMut(u64),
) -> Result<Outcome, String> {
    if !control.is_present() {
        return Err(gone(root));
    }
    // If the folder itself cannot be read, keep everything already indexed.
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;

    let database = |error: rusqlite::Error| format!("Library database error: {error}");
    let began = Instant::now();
    let mut paused = Duration::ZERO;
    let mut walking = Duration::ZERO;
    let mut outcome = Outcome::default();
    let mut unreadable: Vec<PathBuf> = Vec::new();
    let mut batch: Vec<FileRecord> = Vec::new();
    let mut saved_at = Instant::now();

    let mut walker = skip::walk(root);
    while let Some(entry) = timed(&mut walking, || walker.next()) {
        if control.is_paused() {
            // Show what was found so far before waiting.
            if !save(index, source_id, &mut batch, scan, &mut outcome.times).map_err(database)? {
                outcome.cancelled = true;
                return Ok(outcome);
            }
            progress(outcome.found);
        }
        if !timed(&mut paused, || control.proceed()) {
            outcome.cancelled = true;
            return Ok(outcome);
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                outcome.skipped += 1;
                unreadable.push(error.path().unwrap_or(root).to_path_buf());
                continue;
            }
        };
        outcome.times.folders += u64::from(entry.file_type().is_dir());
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

        let unchanged = timed(&mut outcome.times.database, || {
            index
                .lock()
                .expect("library index lock")
                .touch_unchanged(source_id, &file, scan)
        })
        .map_err(database)?;
        if !unchanged {
            batch.push(file);
        }

        if batch.len() >= BATCH || saved_at.elapsed().as_millis() >= 750 {
            // Another card may have been put in the same drive.
            if !control.is_present() {
                return Err(gone(root));
            }
            if !save(index, source_id, &mut batch, scan, &mut outcome.times).map_err(database)? {
                outcome.cancelled = true;
                return Ok(outcome);
            }
            progress(outcome.found);
            saved_at = Instant::now();
        }
    }

    if !save(index, source_id, &mut batch, scan, &mut outcome.times).map_err(database)? {
        outcome.cancelled = true;
        return Ok(outcome);
    }
    // The drive may have been disconnected part way through.
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    if !control.is_present() {
        return Err(gone(root));
    }
    outcome.removed = timed(&mut outcome.times.database, || {
        index
            .lock()
            .expect("library index lock")
            .finish_scan(source_id, scan, &unreadable)
    })
    .map_err(database)?;
    timed(&mut outcome.times.grouping, || {
        group_streams(index, source_id)
    })
    .map_err(database)?;
    progress(outcome.found);
    outcome.times.listing = walking;
    outcome.times.total = began.elapsed().saturating_sub(paused);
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
        scan_source(index, id, root, scan, &(), |_| {}).unwrap()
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
    fn a_scan_reports_where_its_time_went() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.jpg");
        write(dir.path(), "nested/b.mp3");
        let (index, id) = setup(dir.path());

        let first = run(&index, id, dir.path(), 1).times;
        let again = run(&index, id, dir.path(), 2).times;

        assert_eq!(first.folders, 2);
        assert_eq!((first.photos.count, first.sounds.count), (1, 1));
        assert!(first.total >= first.details + first.grouping);
        // Unchanged files are not read again.
        assert_eq!((again.photos.count, again.sounds.count), (0, 0));
        let sent = serde_json::to_value(&first).unwrap();
        assert!(sent["listing"].is_u64() && sent["streamFiles"]["time"].is_u64());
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
    fn a_stream_is_listed_once_with_the_size_of_all_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let playlist = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXTINF:4,\na.m4s\n#EXTINF:4,\nb.m4s\n";
        write(dir.path(), "show/a.m4s");
        write(dir.path(), "show/b.m4s");
        write(dir.path(), "notes/types.ts");
        fs::write(dir.path().join("show/index.m3u8"), playlist).unwrap();
        fs::write(dir.path().join("big.mp3"), vec![0u8; 5000]).unwrap();
        let (index, id) = setup(dir.path());

        run(&index, id, dir.path(), 1);
        // Grouping again must give the same result.
        run(&index, id, dir.path(), 2);

        let index = index.lock().unwrap();
        let media = index.media().unwrap();
        let listed: Vec<(&str, &str, i64, i64)> = media
            .iter()
            .map(|m| (m.name.as_str(), m.kind, m.size, m.files))
            .collect();
        let size = playlist.len() as i64 + 8;
        assert_eq!(
            listed,
            [("big.mp3", "audio", 5000, 1), ("show", "stream", size, 3)]
        );
        assert_eq!(index.sources().unwrap()[0].count, 2);
    }

    #[test]
    fn a_missing_source_keeps_its_saved_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("card");
        write(&root, "a.jpg");
        let (index, id) = setup(&root);
        run(&index, id, &root, 1);

        fs::remove_dir_all(&root).unwrap();

        assert!(scan_source(&index, id, &root, 2, &(), |_| {}).is_err());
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

    /// Pauses before the second entry, then stops or goes on.
    struct PauseOnce {
        checks: std::cell::Cell<u32>,
        resume: bool,
    }

    impl Control for PauseOnce {
        fn is_paused(&self) -> bool {
            self.checks.get() == 1
        }

        fn proceed(&self) -> bool {
            self.checks.set(self.checks.get() + 1);
            self.resume || self.checks.get() < 2
        }
    }

    #[test]
    fn a_paused_scan_goes_on_where_it_stopped_or_can_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.jpg");
        write(dir.path(), "b.jpg");

        for resume in [true, false] {
            let (index, id) = setup(dir.path());
            let control = PauseOnce {
                checks: Default::default(),
                resume,
            };

            let outcome = scan_source(&index, id, dir.path(), 1, &control, |_| {}).unwrap();

            assert_eq!(outcome.cancelled, !resume);
            assert_eq!(names(&index).len(), if resume { 2 } else { 0 });
        }
    }

    /// The drive's letter now belongs to another drive.
    struct Swapped;

    impl Control for Swapped {
        fn is_present(&self) -> bool {
            false
        }
    }

    #[test]
    fn another_drive_at_the_same_place_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.jpg");
        let (index, id) = setup(dir.path());
        run(&index, id, dir.path(), 1);
        fs::remove_file(dir.path().join("a.jpg")).unwrap();
        write(dir.path(), "other.jpg");

        assert!(scan_source(&index, id, dir.path(), 2, &Swapped, |_| {}).is_err());

        assert_eq!(names(&index), ["a.jpg"]);
    }

    #[test]
    fn scans_code_projects_but_not_their_build_folders() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.jpg");
        write(dir.path(), "site/package.json");
        write(dir.path(), "site/data/photo.jpg");
        write(dir.path(), "site/dist/logo.png");
        let (index, id) = setup(dir.path());
        run(&index, id, dir.path(), 1);
        assert_eq!(names(&index), ["a.jpg", "photo.jpg"]);

        let built = dir.path().join("site").join("dist");
        let (index, id) = setup(&built);
        run(&index, id, &built, 1);

        assert_eq!(names(&index), ["logo.png"]);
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