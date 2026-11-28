//! Commands the interface uses. The interface cannot name a folder of its own:
//! it chooses among the drives and picked folders listed here, and refers to
//! files by id.

mod db;
mod drives;
mod locations;
mod media;
mod scan;
mod skip;
mod thumbnail;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use db::{Index, MediaRow, Source};
use locations::Location;

const PROGRESS_EVENT: &str = "library://scan";
/// While this file exists, scanning stays paused, even after a restart.
const PAUSED_MARKER: &str = "scan-paused";

#[derive(Default)]
struct Queue {
    waiting: VecDeque<i64>,
    current: Option<i64>,
    running: bool,
    paused: bool,
}

pub struct Library {
    index: Mutex<Index>,
    queue: Mutex<Queue>,
    /// Signalled when scanning is paused, resumed or stopped.
    changed: Condvar,
    /// Folders chosen in the picker and not yet confirmed.
    picked: Mutex<Vec<PathBuf>>,
    paused_marker: PathBuf,
    thumbnails: PathBuf,
}

impl Library {
    fn set_paused(&self, paused: bool) {
        self.queue.lock().expect("scan queue lock").paused = paused;
        self.changed.notify_all();
        let result = if paused {
            std::fs::write(&self.paused_marker, [])
        } else {
            match std::fs::remove_file(&self.paused_marker) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        };
        if let Err(error) = result {
            log::warn!("could not save the paused state: {error}");
        }
    }

    /// Drops a removed source from the queue, stopping it if it is being scanned.
    fn stop_scanning(&self, source_id: i64) {
        let mut queue = self.queue.lock().expect("scan queue lock");
        queue.waiting.retain(|waiting| *waiting != source_id);
        if queue.current == Some(source_id) {
            queue.current = None;
            self.changed.notify_all();
        }
    }
}

struct ScanControl<'a> {
    library: &'a Library,
    source_id: i64,
}

impl scan::Control for ScanControl<'_> {
    fn is_paused(&self) -> bool {
        self.library.queue.lock().expect("scan queue lock").paused
    }

    fn proceed(&self) -> bool {
        let queue = self.library.queue.lock().expect("scan queue lock");
        let queue = self
            .library
            .changed
            .wait_while(queue, |queue| {
                queue.paused && queue.current == Some(self.source_id)
            })
            .expect("scan queue lock");
        queue.current == Some(self.source_id)
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanEvent {
    source_id: i64,
    found: u64,
    skipped: u64,
    done: bool,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    sources: Vec<Source>,
    media: Vec<MediaRow>,
    /// Sources being scanned or waiting to be.
    scanning: Vec<i64>,
    paused: bool,
}

type Shared<'a> = State<'a, Arc<Library>>;

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Opens the saved index and resumes scans that did not finish.
pub fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let data = app.path().app_data_dir()?;
    // tauri.conf.json lets the interface load images from this folder only.
    let thumbnails = app.path().app_cache_dir()?.join("thumbnails");
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&thumbnails)?;

    let index = Index::open(&data.join("library.db"))?;
    let unfinished: Vec<i64> = index
        .sources()?
        .into_iter()
        .filter(|source| !source.scanned)
        .map(|source| source.id)
        .collect();
    let paused_marker = data.join(PAUSED_MARKER);
    app.manage(Arc::new(Library {
        index: Mutex::new(index),
        queue: Mutex::new(Queue {
            paused: paused_marker.exists(),
            ..Queue::default()
        }),
        changed: Condvar::new(),
        picked: Mutex::default(),
        paused_marker,
        thumbnails,
    }));
    for id in unfinished {
        enqueue(app, id);
    }
    Ok(())
}

fn enqueue(app: &AppHandle, source_id: i64) {
    let library = app.state::<Arc<Library>>().inner().clone();
    {
        let mut queue = library.queue.lock().expect("scan queue lock");
        if queue.current == Some(source_id) || queue.waiting.contains(&source_id) {
            return;
        }
        queue.waiting.push_back(source_id);
        if queue.running {
            return;
        }
        queue.running = true;
    }
    let app = app.clone();
    std::thread::spawn(move || run_queue(&app, &library));
}

/// Scans waiting sources one at a time.
fn run_queue(app: &AppHandle, library: &Library) {
    loop {
        let source_id = {
            let mut queue = library.queue.lock().expect("scan queue lock");
            queue.current = queue.waiting.pop_front();
            match queue.current {
                Some(id) => id,
                None => {
                    queue.running = false;
                    return;
                }
            }
        };
        let root = library
            .index
            .lock()
            .expect("library index lock")
            .source_path(source_id);
        let Ok(Some(root)) = root else {
            continue;
        };

        let mut found = 0;
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos() as i64);
        let control = ScanControl { library, source_id };
        let result = scan::scan_source(
            &library.index,
            source_id,
            &root,
            started,
            &control,
            |count| {
                found = count;
                emit(app, source_id, count, 0, false, None);
            },
        );
        library.queue.lock().expect("scan queue lock").current = None;
        match result {
            Ok(outcome) => {
                thumbnail::forget(&library.thumbnails, &outcome.removed);
                emit(app, source_id, outcome.found, outcome.skipped, true, None);
            }
            Err(error) => {
                log::warn!("scan failed: {error}");
                emit(app, source_id, found, 0, true, Some(error));
            }
        }
    }
}

fn emit(
    app: &AppHandle,
    source_id: i64,
    found: u64,
    skipped: u64,
    done: bool,
    error: Option<String>,
) {
    let event = ScanEvent {
        source_id,
        found,
        skipped,
        done,
        error,
    };
    if let Err(error) = app.emit(PROGRESS_EVENT, event) {
        log::warn!("could not report scan progress: {error}");
    }
}

/// The folder's real path, without Windows' `\\?\` prefix.
fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = path.canonicalize()?;
    let Some(text) = real.to_str() else {
        return Ok(real);
    };
    Ok(if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else if let Some(local) = text.strip_prefix(r"\\?\") {
        PathBuf::from(local)
    } else {
        real
    })
}

#[tauri::command]
pub async fn library_snapshot(library: Shared<'_>) -> Result<Snapshot, String> {
    let (scanning, paused) = {
        let queue = library.queue.lock().expect("scan queue lock");
        let scanning = queue
            .current
            .iter()
            .chain(queue.waiting.iter())
            .copied()
            .collect();
        (scanning, queue.paused)
    };
    let index = library.index.lock().expect("library index lock");
    Ok(Snapshot {
        sources: index.sources().map_err(message)?,
        media: index.media().map_err(message)?,
        scanning,
        paused,
    })
}

/// Every drive and chosen folder. Asking a drive about itself can be slow, so
/// this runs off the interface's thread.
async fn find_locations(library: &Arc<Library>) -> Result<Vec<Location>, String> {
    let library = library.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut drives = drives::list();
        // A mapped network drive is saved by the share it points to, which is
        // also what the folder picker returns for it.
        for drive in &mut drives {
            if let Ok(real) = real_path(&drive.root) {
                drive.root = real;
            }
        }
        let sources = library
            .index
            .lock()
            .expect("library index lock")
            .sources()
            .map_err(message)?;
        let picked = library.picked.lock().expect("picked folders lock").clone();
        Ok(locations::assemble(drives, &sources, &picked))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
pub async fn library_locations(library: Shared<'_>) -> Result<Vec<Location>, String> {
    find_locations(library.inner()).await
}

/// Lets the user pick a folder to offer in the picker. Nothing is scanned yet.
/// Returns its path, or None if they cancelled.
#[tauri::command]
pub async fn library_pick_folder(
    app: AppHandle,
    library: Shared<'_>,
) -> Result<Option<String>, String> {
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = real_path(&folder.into_path().map_err(message)?).map_err(message)?;
    let mut picked = library.picked.lock().expect("picked folders lock");
    if !picked.contains(&folder) {
        picked.push(folder.clone());
    }
    Ok(Some(folder.to_string_lossy().into_owned()))
}

/// Makes the library match the chosen locations and scans them. Locations left
/// out are removed from the library; no files are changed.
#[tauri::command]
pub async fn library_scan(
    paths: Vec<String>,
    app: AppHandle,
    library: Shared<'_>,
) -> Result<(), String> {
    let offered = find_locations(library.inner()).await?;
    if let Some(unknown) = paths
        .iter()
        .find(|path| !offered.iter().any(|location| location.path == **path))
    {
        return Err(format!(
            "{unknown} is no longer available. Check that it is connected."
        ));
    }
    let chosen: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let scope = library
        .index
        .lock()
        .expect("library index lock")
        .set_scope(&chosen)
        .map_err(message)?;
    for id in scope.removed_sources {
        library.stop_scanning(id);
    }
    thumbnail::forget(&library.thumbnails, &scope.forgotten_files);
    library.picked.lock().expect("picked folders lock").clear();
    library.set_paused(false);
    for id in scope.scan {
        enqueue(&app, id);
    }
    Ok(())
}

#[tauri::command]
pub async fn library_set_paused(paused: bool, library: Shared<'_>) -> Result<(), String> {
    library.set_paused(paused);
    Ok(())
}

/// Removes a folder from the library. The folder and its files are not changed.
#[tauri::command]
pub async fn library_remove_source(id: i64, library: Shared<'_>) -> Result<(), String> {
    library.stop_scanning(id);
    let files = library
        .index
        .lock()
        .expect("library index lock")
        .remove_source(id)
        .map_err(message)?;
    thumbnail::forget(&library.thumbnails, &files);
    Ok(())
}

/// The cached thumbnail's path, creating it if needed. None means the file has
/// no thumbnail yet: videos, cloud-only files and formats we cannot decode.
#[tauri::command]
pub async fn library_thumbnail(id: i64, library: Shared<'_>) -> Result<Option<PathBuf>, String> {
    let record = library
        .index
        .lock()
        .expect("library index lock")
        .file(id)
        .map_err(message)?;
    let Some(record) = record else {
        return Ok(None);
    };
    if record.kind != media::Kind::Photo {
        return Ok(None);
    }
    let target = thumbnail::cache_path(&library.thumbnails, id, record.size, record.modified);
    if target.exists() {
        return Ok(Some(target));
    }
    if record.cloud {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || match thumbnail::create(&record.path, &target) {
        Ok(()) => Some(target),
        Err(error) => {
            log::info!("no thumbnail for {}: {error}", record.path.display());
            None
        }
    })
    .await
    .map_err(message)
}