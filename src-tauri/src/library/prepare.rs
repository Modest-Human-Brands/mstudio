//! Makes thumbnails ahead of time for sources that can be disconnected, so
//! their photos and videos can still be seen while they are away. It waits
//! until no scan is running or queued.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::workers::POOL;
use super::{Library, drives, thumbnail};

const THUMBNAILS_EVENT: &str = "library://thumbnails";

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub source_id: i64,
    pub done: usize,
    pub total: usize,
}

#[derive(Default)]
pub struct Preparing {
    waiting: VecDeque<i64>,
    pub current: Option<Progress>,
    running: bool,
}

/// Queues a source if it is on storage that can go away.
pub fn enqueue(app: &AppHandle, source_id: i64) {
    let library = app.state::<Arc<Library>>().inner().clone();
    let target = library
        .index
        .lock()
        .expect("library index lock")
        .source_target(source_id);
    let Ok(Some(target)) = target else {
        return;
    };
    if !drives::can_disconnect(&target.path.to_string_lossy()) {
        return;
    }
    {
        let mut preparing = library.preparing.lock().expect("thumbnail queue lock");
        if preparing.waiting.contains(&source_id) {
            return;
        }
        preparing.waiting.push_back(source_id);
        if preparing.running {
            return;
        }
        preparing.running = true;
    }
    let app = app.clone();
    std::thread::spawn(move || run(&app, &library));
}

fn run(app: &AppHandle, library: &Library) {
    loop {
        let source_id = {
            let mut preparing = library.preparing.lock().expect("thumbnail queue lock");
            preparing.current = None;
            match preparing.waiting.pop_front() {
                Some(id) => id,
                None => {
                    preparing.running = false;
                    return;
                }
            }
        };
        prepare(app, library, source_id);
    }
}

/// The files that still need a thumbnail.
fn missing(library: &Library, source_id: i64) -> Vec<i64> {
    let index = library.index.lock().expect("library index lock");
    let files = index.local_files(source_id).unwrap_or_default();
    files
        .into_iter()
        .filter(|id| {
            index.file(*id).ok().flatten().is_some_and(|file| {
                !thumbnail::cache_path(&library.thumbnails, *id, file.size, file.modified).exists()
            })
        })
        .collect()
}

fn prepare(app: &AppHandle, library: &Library, source_id: i64) {
    let files = missing(library, source_id);
    if files.is_empty() {
        return;
    }
    let mut progress = Progress {
        source_id,
        done: 0,
        total: files.len(),
    };
    let mut reported = Instant::now();
    report(app, library, Some(progress));
    for group in files.chunks(POOL.current_num_threads()) {
        // Waiting here, outside the shared threads, leaves them free to scan.
        library.wait_to_prepare();
        // Stops if the source has been removed or disconnected.
        if !library.is_reachable(source_id) {
            break;
        }
        POOL.install(|| group.par_iter().for_each(|id| make(library, *id)));
        progress.done += group.len();
        if reported.elapsed() >= Duration::from_secs(1) {
            report(app, library, Some(progress));
            reported = Instant::now();
        }
    }
    report(app, library, None);
}

fn make(library: &Library, id: i64) {
    let (record, preview) = {
        let index = library.index.lock().expect("library index lock");
        (index.file(id), index.preview(id).ok().flatten())
    };
    let Ok(Some(record)) = record else {
        return;
    };
    let target = thumbnail::cache_path(&library.thumbnails, id, record.size, record.modified);
    let create = || match &preview {
        Some(parts) => thumbnail::create_stream(parts, &target),
        None => thumbnail::create(&record.path, record.kind, &target),
    };
    if !target.exists()
        && let Err(error) = create()
    {
        log::info!("no thumbnail for {}: {error}", record.path.display());
    }
}

fn report(app: &AppHandle, library: &Library, progress: Option<Progress>) {
    library
        .preparing
        .lock()
        .expect("thumbnail queue lock")
        .current = progress;
    if let Err(error) = app.emit(THUMBNAILS_EVENT, progress) {
        log::warn!("could not report thumbnail progress: {error}");
    }
}