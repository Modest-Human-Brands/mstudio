//! How each source is reached, and a test of that path: the time to reach its
//! top folder and the speed of reading one of its files. A test only reads.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use super::db::{Index, Source};
use super::drives::{self, Reach};
use super::skip::attributes;
use super::watch::{self, Which};
use super::{Library, Shared, message, now_millis};

const PROGRESS_EVENT: &str = "connections://test";
/// The most a test reads.
const SAMPLE: u64 = 64 * 1024 * 1024;
/// Read at a time.
const BLOCK: usize = 1024 * 1024;
/// A read past Windows' cache needs memory that starts on a sector's boundary.
const SECTOR: usize = 4096;
/// Files to try, largest first, in case some have gone since the scan.
const CANDIDATES: u32 = 20;

#[derive(Default)]
pub struct Tests {
    running: AtomicBool,
    cancelled: AtomicBool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Folder,
    Usb,
    Network,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Test {
    pub latency_ms: f64,
    /// None if the source has no file on its drive to read.
    pub bytes_per_second: Option<f64>,
    /// When, in milliseconds.
    pub at: i64,
}

/// What is remembered about a source, also while it is offline.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    kind: Option<Kind>,
    scanned_at: Option<i64>,
    test: Option<Test>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    id: i64,
    kind: Kind,
    scanned_at: Option<i64>,
    test: Option<Test>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    id: i64,
    file: &'a str,
    done: u64,
    total: u64,
}

fn key(id: i64) -> String {
    format!("connection:{id}")
}

fn load(index: &Index, id: i64) -> rusqlite::Result<Record> {
    let saved = index.setting(&key(id))?;
    Ok(saved
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

fn update(index: &Index, id: i64, change: impl FnOnce(&mut Record)) -> rusqlite::Result<()> {
    let mut record = load(index, id)?;
    change(&mut record);
    let text = serde_json::to_string(&record).expect("a record is plain data");
    index.set_setting(&key(id), &text)
}

/// Notes that a scan of the source reached its end now.
pub fn scanned(library: &Library, id: i64) {
    let index = library.index.lock().expect("library index lock");
    if let Err(error) = update(&index, id, |record| record.scanned_at = Some(now_millis())) {
        log::warn!("could not save when a source was scanned: {error}");
    }
}

/// Asks Windows what a connected source is on.
fn kind_of(path: &str) -> Kind {
    if drives::reach_of(path) == Reach::Network {
        Kind::Network
    } else if drives::can_disconnect(path) {
        Kind::Usb
    } else {
        Kind::Folder
    }
}

/// Each source's connection. An offline one keeps what was last seen.
fn view(library: &Library) -> rusqlite::Result<Vec<Connection>> {
    let sources = library
        .index
        .lock()
        .expect("library index lock")
        .sources()?;
    let offline = library
        .offline
        .lock()
        .expect("offline sources lock")
        .clone();
    sources
        .into_iter()
        .map(|Source { id, path, .. }| {
            // Not asked while the index is locked, as a drive can be slow.
            let seen = (!offline.contains(&id)).then(|| kind_of(&path));
            let index = library.index.lock().expect("library index lock");
            let record = load(&index, id)?;
            if seen.is_some() && seen != record.kind {
                update(&index, id, |record| record.kind = seen)?;
            }
            let kind = seen.or(record.kind).unwrap_or_else(|| {
                if path.starts_with(r"\\") {
                    Kind::Network
                } else {
                    Kind::Folder
                }
            });
            Ok(Connection {
                id,
                kind,
                scanned_at: record.scanned_at,
                test: record.test,
            })
        })
        .collect()
}

/// How long the folder takes to answer.
fn latency(root: &Path) -> io::Result<Duration> {
    let started = Instant::now();
    if let Some(entry) = std::fs::read_dir(root)?.next() {
        entry?;
    }
    Ok(started.elapsed())
}

/// The first of the files that is still there and on the drive. Reading an
/// online-only file would download it.
fn readable(files: &[PathBuf]) -> Option<(&Path, u64)> {
    files.iter().find_map(|path| {
        let found = std::fs::metadata(path).ok()?;
        (found.is_file() && found.len() > 0 && !attributes::is_cloud_only(&found))
            .then_some((path.as_path(), found.len()))
    })
}

/// Opens a file so that reading it reaches the drive, not Windows' memory of it.
#[cfg(windows)]
fn open_uncached(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;

    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path)
}

#[cfg(not(windows))]
fn open_uncached(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Reads the start of a file, up to `total` bytes, and returns the bytes read
/// each second. `proceed` is told how much has been read; it returns false to
/// stop, which gives None.
fn read_speed(
    mut file: File,
    total: u64,
    proceed: &mut dyn FnMut(u64) -> bool,
) -> io::Result<Option<f64>> {
    let mut memory = vec![0u8; BLOCK + SECTOR];
    let start = memory.as_ptr().align_offset(SECTOR);
    let block = &mut memory[start..start + BLOCK];
    let mut done = 0;
    let started = Instant::now();
    while done < total {
        if !proceed(done) {
            return Ok(None);
        }
        let read = file.read(block)?;
        if read == 0 {
            break;
        }
        done = (done + read as u64).min(total);
    }
    let seconds = started.elapsed().as_secs_f64().max(1e-6);
    if !proceed(done) {
        return Ok(None);
    }
    Ok(Some(done as f64 / seconds))
}

/// Tests a source. None if it was cancelled.
fn measure(
    root: &Path,
    files: &[PathBuf],
    proceed: &mut dyn FnMut(&str, u64, u64) -> bool,
) -> io::Result<Option<Test>> {
    let latency_ms = latency(root)?.as_secs_f64() * 1000.0;
    let mut bytes_per_second = None;
    if let Some((path, size)) = readable(files) {
        let total = size.min(SAMPLE);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut report = |done| proceed(&name, done, total);
        // Some file systems refuse to be read past the cache.
        let speed = match open_uncached(path).and_then(|file| read_speed(file, total, &mut report))
        {
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                read_speed(File::open(path)?, total, &mut report)?
            }
            other => other?,
        };
        let Some(speed) = speed else {
            return Ok(None);
        };
        bytes_per_second = Some(speed);
    }
    Ok(Some(Test {
        latency_ms,
        bytes_per_second,
        at: now_millis(),
    }))
}

fn test(app: &AppHandle, library: &Library, id: i64) -> Result<Option<Test>, String> {
    const UNREACHABLE: &str =
        "This source cannot be reached. Check that it is connected, then try again.";
    if !library.is_reachable(id) {
        return Err(UNREACHABLE.into());
    }
    let (target, files) = {
        let index = library.index.lock().expect("library index lock");
        (
            index.source_target(id).map_err(message)?,
            index.largest_files(id, CANDIDATES).map_err(message)?,
        )
    };
    let Some(target) = target else {
        return Err("This source is no longer in the library.".into());
    };
    let measured = measure(&target.path, &files, &mut |file, done, total| {
        let progress = Progress {
            id,
            file,
            done,
            total,
        };
        if let Err(error) = app.emit(PROGRESS_EVENT, progress) {
            log::warn!("could not report a test: {error}");
        }
        // A removal comes first: it must not share its drive with a test.
        !library.tests.cancelled.load(Ordering::Relaxed) && !library.removal.is_running()
    });
    match measured {
        Ok(measured) => {
            if let Some(test) = measured {
                let index = library.index.lock().expect("library index lock");
                update(&index, id, |record| record.test = Some(test)).map_err(message)?;
            }
            Ok(measured)
        }
        Err(error) => {
            // A source that has just gone is then shown as offline.
            let library = app.state::<Arc<Library>>();
            if let Err(error) = watch::check_and_rescan(app, &library, Which::All) {
                log::warn!("could not check sources: {error}");
            }
            log::warn!("a test failed: {error}");
            Err(UNREACHABLE.into())
        }
    }
}

#[tauri::command]
pub async fn connections_view(library: Shared<'_>) -> Result<Vec<Connection>, String> {
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || view(&library).map_err(message))
        .await
        .map_err(message)?
}

/// Tests one source at a time. None if it was cancelled.
#[tauri::command]
pub async fn connections_test(
    id: i64,
    app: AppHandle,
    library: Shared<'_>,
) -> Result<Option<Test>, String> {
    library.refuse_while_removing()?;
    if library.tests.running.swap(true, Ordering::SeqCst) {
        return Err("Another test is still running.".into());
    }
    library.tests.cancelled.store(false, Ordering::SeqCst);
    let library = library.inner().clone();
    let running = library.clone();
    let result = tauri::async_runtime::spawn_blocking(move || test(&app, &running, id)).await;
    library.tests.running.store(false, Ordering::SeqCst);
    result.map_err(message)?
}

#[tauri::command]
pub fn connections_cancel(library: Shared<'_>) {
    library.tests.cancelled.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_reads_the_largest_file_and_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let clip = folder.path().join("clip.mp4");
        // Not a whole number of sectors, as most files are not.
        let content = vec![7u8; 3 * BLOCK + 123];
        std::fs::write(&clip, &content).unwrap();
        let files = [folder.path().join("gone.mp4"), clip.clone()];

        let mut seen = Vec::new();
        let test = measure(folder.path(), &files, &mut |file, done, total| {
            seen.push((file.to_string(), done, total));
            true
        })
        .unwrap()
        .unwrap();

        assert!(test.bytes_per_second.unwrap() > 0.0);
        assert!(test.latency_ms >= 0.0);
        let size = content.len() as u64;
        assert_eq!(seen.last(), Some(&("clip.mp4".into(), size, size)));
        assert_eq!(std::fs::read(&clip).unwrap(), content);
    }

    #[test]
    fn a_test_can_be_cancelled() {
        let folder = tempfile::tempdir().unwrap();
        let clip = folder.path().join("clip.mp4");
        std::fs::write(&clip, vec![1u8; 3 * BLOCK]).unwrap();

        let test = measure(folder.path(), &[clip], &mut |_, done, _| done == 0).unwrap();

        assert_eq!(test, None);
    }

    #[test]
    fn a_source_with_no_file_has_no_speed_and_a_missing_one_fails() {
        let folder = tempfile::tempdir().unwrap();
        let test = measure(folder.path(), &[], &mut |_, _, _| true)
            .unwrap()
            .unwrap();
        assert_eq!(test.bytes_per_second, None);

        assert!(measure(&folder.path().join("gone"), &[], &mut |_, _, _| true).is_err());
    }

    #[test]
    fn what_is_known_about_a_source_is_kept() {
        let index = Index::in_memory().unwrap();
        update(&index, 3, |record| record.kind = Some(Kind::Usb)).unwrap();
        update(&index, 3, |record| record.scanned_at = Some(5)).unwrap();

        let record = load(&index, 3).unwrap();
        assert_eq!(record.kind, Some(Kind::Usb));
        assert_eq!(record.scanned_at, Some(5));
        assert_eq!(record.test, None);
    }
}