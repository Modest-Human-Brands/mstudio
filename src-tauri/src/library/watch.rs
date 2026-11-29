//! Notices drives being unplugged and coming back.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use super::presence::{self, Status};
use super::{Library, drives, enqueue, migrate, thumbnail};

pub const SOURCES_EVENT: &str = "library://sources";
const LOCAL_EVERY: Duration = Duration::from_secs(5);
/// A server out of reach is slow to answer, so it is asked less often.
const NETWORK_EVERY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq)]
pub enum Which {
    Local,
    Network,
    All,
}

/// Updates which sources are offline. Returns those that have just come back,
/// including drives found under another letter.
pub fn check(app: &AppHandle, library: &Library, which: Which) -> Result<Vec<i64>, String> {
    let message = |error: rusqlite::Error| format!("Library database error: {error}");
    let sources = library
        .index
        .lock()
        .expect("library index lock")
        .sources()
        .map_err(message)?;
    let mounted = drives::mounted();
    let mut back = Vec::new();
    let mut changed = false;
    for source in sources {
        let network = presence::letter(&source.path).is_none() && source.volume.is_empty();
        if (which == Which::Local && network) || (which == Which::Network && !network) {
            continue;
        }
        // The index is not locked here: asking about a folder can take long.
        if network && library.servers.reconnect(&library.index, &source.path) {
            changed = true;
        }
        let status = presence::status(&source.path, &source.volume, &mounted, Path::is_dir);
        let online = status != Status::Offline;
        {
            let mut index = library.index.lock().expect("library index lock");
            // It may have been removed or moved in the meantime.
            let current = index.source_target(source.id).map_err(message)?;
            if current.is_none_or(|target| target.path != Path::new(&source.path)) {
                continue;
            }
            match &status {
                Status::Moved(to) => {
                    let from = presence::letter(&source.path).unwrap_or(*to);
                    index
                        .move_drive(&source.volume, from, *to)
                        .map_err(message)?;
                }
                Status::Adopt(volume) => {
                    let dropped = index.set_volume(source.id, volume).map_err(message)?;
                    thumbnail::forget(&library.thumbnails, &dropped);
                }
                Status::Online | Status::Offline => {}
            }
        }
        let mut offline = library.offline.lock().expect("offline sources lock");
        if online {
            let returned = offline.remove(&source.id);
            if returned || matches!(status, Status::Moved(_)) {
                changed = true;
                back.push(source.id);
            }
        } else if offline.insert(source.id) {
            changed = true;
            drop(offline);
            library.stop_scanning(source.id);
        }
    }
    if changed && let Err(error) = app.emit(SOURCES_EVENT, ()) {
        log::warn!("could not report a drive change: {error}");
    }
    Ok(back)
}

/// Checks, then rescans whatever has come back.
pub fn check_and_rescan(app: &AppHandle, library: &Library, which: Which) -> Result<(), String> {
    for id in check(app, library, which)? {
        enqueue(app, id);
    }
    Ok(())
}

/// Resumes unfinished scans, then watches for drive changes.
pub fn start(app: &AppHandle) {
    for (which, every) in [(Which::Local, LOCAL_EVERY), (Which::Network, NETWORK_EVERY)] {
        let app = app.clone();
        let library = app.state::<Arc<Library>>().inner().clone();
        std::thread::spawn(move || {
            // What is found at start-up has not "come back".
            if let Err(error) = check(&app, &library, which) {
                log::warn!("could not check sources: {error}");
            }
            super::resume(&app, &library, which);
            // A crash may have left files under other names.
            migrate::removal::restore_names(&app, &library);
            loop {
                std::thread::sleep(every);
                if let Err(error) = check_and_rescan(&app, &library, which) {
                    log::warn!("could not check sources: {error}");
                }
                // Does nothing unless files still wait for their names.
                migrate::removal::restore_names(&app, &library);
            }
        });
    }
}