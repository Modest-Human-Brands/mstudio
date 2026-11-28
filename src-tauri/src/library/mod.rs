//! Commands the interface uses. The interface never sends file paths: folders
//! come from the system's folder picker, and files are referred to by id.

mod db;
mod media;
mod scan;
mod thumbnail;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use db::{AddSource, Index, MediaRow, Source};

const PROGRESS_EVENT: &str = "library://scan";

#[derive(Default)]
struct Queue {
    waiting: VecDeque<i64>,
    current: Option<i64>,
    running: bool,
}

pub struct Library {
    index: Mutex<Index>,
    queue: Mutex<Queue>,
    thumbnails: PathBuf,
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
    app.manage(Arc::new(Library {
        index: Mutex::new(index),
        queue: Mutex::default(),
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
        let result = scan::scan_source(&library.index, source_id, &root, started, |count| {
            found = count;
            emit(app, source_id, count, 0, false, None);
        });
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
    let scanning = {
        let queue = library.queue.lock().expect("scan queue lock");
        queue
            .current
            .iter()
            .chain(queue.waiting.iter())
            .copied()
            .collect()
    };
    let index = library.index.lock().expect("library index lock");
    Ok(Snapshot {
        sources: index.sources().map_err(message)?,
        media: index.media().map_err(message)?,
        scanning,
    })
}

/// Lets the user pick a folder, then scans it. Returns false if they cancelled.
#[tauri::command]
pub async fn library_add_folder(app: AppHandle, library: Shared<'_>) -> Result<bool, String> {
    let Some(picked) = app.dialog().file().blocking_pick_folder() else {
        return Ok(false);
    };
    let folder = real_path(&picked.into_path().map_err(message)?).map_err(message)?;
    let added = library
        .index
        .lock()
        .expect("library index lock")
        .add_source(&folder)
        .map_err(message)?;
    match added {
        // Choosing a folder again scans it again.
        AddSource::Added { id, .. } | AddSource::Existing(id) => enqueue(&app, id),
        AddSource::Inside(parent) => {
            return Err(format!(
                "That folder is already in your library, inside {parent}."
            ));
        }
    }
    Ok(true)
}

/// Removes a folder from the library. The folder and its files are not changed.
#[tauri::command]
pub async fn library_remove_source(id: i64, library: Shared<'_>) -> Result<(), String> {
    library
        .queue
        .lock()
        .expect("scan queue lock")
        .waiting
        .retain(|waiting| *waiting != id);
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