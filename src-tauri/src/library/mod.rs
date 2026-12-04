//! Commands the interface uses. The interface cannot name a folder of its own:
//! it chooses among the drives and picked folders listed here, and refers to
//! files by id.

pub mod connections;
mod db;
mod drives;
mod locations;
mod media;
pub mod migrate;
mod prepare;
mod presence;
mod preview;
mod recycle;
mod scan;
pub mod servers;
mod shell;
mod skip;
mod smb;
mod streams;
mod thumbnail;
mod watch;
mod workers;

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use db::{Index, Item, MediaRow, Source, Target};
use locations::Location;
use watch::{SOURCES_EVENT, Which};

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
    picked: Mutex<Vec<Target>>,
    /// Sources that cannot be reached at the moment.
    offline: Mutex<HashSet<i64>>,
    preparing: Mutex<prepare::Preparing>,
    servers: servers::Servers,
    migration: migrate::Migration,
    duplicates: migrate::Migration,
    removal: migrate::removal::Removal,
    tests: connections::Tests,
    /// The item open in the viewer, the only one whose files are served.
    opened: Mutex<Option<Arc<preview::Opened>>>,
    paused_marker: PathBuf,
    thumbnails: PathBuf,
}

impl Library {
    fn check_of(&self, flow: migrate::Flow) -> &migrate::Migration {
        match flow {
            migrate::Flow::Duplicates => &self.duplicates,
            migrate::Flow::Migration => &self.migration,
        }
    }

    /// The library's sources stay as they are while copies are being removed.
    fn refuse_while_removing(&self) -> Result<(), String> {
        if self.removal.is_running() {
            return Err("A removal is running. Stop it or wait for it to finish.".into());
        }
        Ok(())
    }

    /// Both checks' results stop applying when the library changes.
    fn reset_checks(&self) {
        self.duplicates.reset();
        self.migration.reset();
    }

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

    /// Holds back thumbnails being made in the background while scans are
    /// paused, running or waiting: they would compete with a scan for the file
    /// threads and, on a network share, for the connection.
    fn wait_to_prepare(&self) {
        let queue = self.queue.lock().expect("scan queue lock");
        drop(
            self.changed
                .wait_while(queue, |queue| queue.paused || queue.running)
                .expect("scan queue lock"),
        );
    }

    /// True if the source is in the library and its own drive is connected.
    fn is_reachable(&self, source_id: i64) -> bool {
        let offline = self.offline.lock().expect("offline sources lock");
        if offline.contains(&source_id) {
            return false;
        }
        drop(offline);
        let target = self
            .index
            .lock()
            .expect("library index lock")
            .source_target(source_id);
        target
            .ok()
            .flatten()
            .is_some_and(|target| is_on_its_drive(&target))
    }

    /// Drops a source from the queue, stopping it if it is being scanned.
    fn stop_scanning(&self, source_id: i64) {
        let mut queue = self.queue.lock().expect("scan queue lock");
        queue.waiting.retain(|waiting| *waiting != source_id);
        if queue.current == Some(source_id) {
            queue.current = None;
            self.changed.notify_all();
        }
    }
}

/// What the viewer shows about an item, beyond what the grid already knows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    /// Where to play it from, after the protocol's address. None for stream
    /// pieces that no playlist describes.
    url: Option<String>,
    /// "HLS", "DASH", "Stream pieces" or the file's extension.
    format: String,
    folder: String,
    modified: i64,
}

/// Lets the viewer play one item, in place of any opened before.
fn open(item: &Item, id: i64) -> Result<(Details, Option<preview::Opened>), String> {
    let Some((head, cloud)) = item.files.first() else {
        return Err("This item is no longer in the library.".into());
    };
    let extension = head
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default();
    let format = match (item.stream, item.incomplete, extension.as_str()) {
        (true, true, _) => "Stream pieces".to_string(),
        (true, false, "MPD") => "DASH".to_string(),
        (true, false, _) => "HLS".to_string(),
        _ => extension,
    };
    let mut details = Details {
        url: None,
        format,
        folder: head
            .parent()
            .map(|folder| folder.to_string_lossy().into_owned())
            .unwrap_or_default(),
        modified: item.modified,
    };
    if item.incomplete {
        return Ok((details, None));
    }
    // Playing an online-only file would download it.
    if *cloud {
        return Err("This file is online only. Download it to open it here.".into());
    }
    if !head.is_file() {
        return Err("The file is no longer there. Rescan its source.".into());
    }
    let local = item
        .files
        .iter()
        .filter(|(_, cloud)| !cloud)
        .map(|(path, _)| path.as_path());
    let opened = preview::Opened::new(id, local);
    details.url = Some(opened.address(head));
    Ok((details, Some(opened)))
}

#[tauri::command]
pub async fn library_open(library: State<'_, Arc<Library>>, id: i64) -> Result<Details, String> {
    let (item, source) = {
        let index = library.index.lock().expect("library index lock");
        (
            index.item(id).map_err(message)?,
            index.file_source(id).map_err(message)?,
        )
    };
    let (Some(item), Some(source)) = (item, source) else {
        return Err("This item is no longer in the library.".into());
    };
    if !library.is_reachable(source) {
        return Err("Its drive is disconnected. Connect it to open this.".into());
    }
    let (details, opened) = open(&item, id)?;
    *library.opened.lock().expect("opened item lock") = opened.map(Arc::new);
    Ok(details)
}

/// An item's own file, if it can be reached. For a stream, its playlist.
fn find_file(library: &Library, id: i64) -> Result<PathBuf, String> {
    let (item, source) = {
        let index = library.index.lock().expect("library index lock");
        (
            index.item(id).map_err(message)?,
            index.file_source(id).map_err(message)?,
        )
    };
    let head = item.and_then(|item| item.files.into_iter().next());
    let (Some((path, _)), Some(source)) = (head, source) else {
        return Err("This item is no longer in the library.".into());
    };
    if !library.is_reachable(source) {
        return Err("Its drive is disconnected. Connect it first.".into());
    }
    if !path.is_file() {
        return Err("The file is no longer there. Rescan its source.".into());
    }
    Ok(path)
}

/// Opens File Explorer with the item's file selected.
#[tauri::command]
pub async fn library_reveal(library: State<'_, Arc<Library>>, id: i64) -> Result<(), String> {
    let path = find_file(&library, id)?;
    tauri::async_runtime::spawn_blocking(move || shell::reveal(&path))
        .await
        .map_err(|error| error.to_string())?
}

/// Opens the item's file in the app Windows has set for it.
#[tauri::command]
pub async fn library_open_outside(library: State<'_, Arc<Library>>, id: i64) -> Result<(), String> {
    let path = find_file(&library, id)?;
    tauri::async_runtime::spawn_blocking(move || shell::open(&path))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn library_close(library: State<'_, Arc<Library>>) {
    *library.opened.lock().expect("opened item lock") = None;
}

/// Answers the player's requests away from the window's own thread.
pub fn register<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder.register_asynchronous_uri_scheme_protocol(
        preview::PROTOCOL,
        |context, request, responder| {
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let library = app.state::<Arc<Library>>();
                // Not held while reading: a large file must not hold up the others.
                let opened = library.opened.lock().expect("opened item lock").clone();
                responder.respond(preview::answer(opened.as_deref(), &request));
            });
        },
    )
}

/// False if another drive now has the letter the folder was saved under.
fn is_on_its_drive(target: &Target) -> bool {
    target.volume.is_empty() || drives::volume_of(&target.path.to_string_lossy()) == target.volume
}

struct ScanControl<'a> {
    library: &'a Library,
    source_id: i64,
    target: &'a Target,
}

impl scan::Control for ScanControl<'_> {
    fn is_paused(&self) -> bool {
        self.library.queue.lock().expect("scan queue lock").paused
    }

    fn is_present(&self) -> bool {
        is_on_its_drive(self.target)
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
    /// For a scan that reached its end.
    times: Option<scan::Times>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    sources: Vec<Source>,
    media: Vec<MediaRow>,
    /// Sources being scanned or waiting to be.
    scanning: Vec<i64>,
    paused: bool,
    /// Thumbnails being made ahead of time.
    preparing: Option<prepare::Progress>,
}

type Shared<'a> = State<'a, Arc<Library>>;

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The time now, in milliseconds.
fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

/// Opens the saved index and starts watching its sources.
pub fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let data = app.path().app_data_dir()?;
    // tauri.conf.json lets the interface load images from this folder only.
    let thumbnails = app.path().app_cache_dir()?.join("thumbnails");
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&thumbnails)?;

    let index = Index::open(&data.join("library.db"))?;
    let paused_marker = data.join(PAUSED_MARKER);
    app.manage(Arc::new(Library {
        index: Mutex::new(index),
        queue: Mutex::new(Queue {
            paused: paused_marker.exists(),
            ..Queue::default()
        }),
        changed: Condvar::new(),
        picked: Mutex::default(),
        offline: Mutex::default(),
        preparing: Mutex::default(),
        servers: servers::Servers::new(&app.config().identifier),
        migration: migrate::Migration::default(),
        duplicates: migrate::Migration::default(),
        removal: migrate::removal::Removal::default(),
        tests: connections::Tests::default(),
        opened: Mutex::default(),
        paused_marker,
        thumbnails,
    }));
    // Before anything else can start a removal.
    migrate::removal::load(&app.state::<Arc<Library>>());
    watch::start(app);
    Ok(())
}

/// After start-up: finishes interrupted scans and any missing thumbnails.
fn resume(app: &AppHandle, library: &Library, which: Which) {
    let sources = library.index.lock().expect("library index lock").sources();
    for source in sources.unwrap_or_default() {
        let network = presence::letter(&source.path).is_none() && source.volume.is_empty();
        if network != (which == Which::Network) || !library.is_reachable(source.id) {
            continue;
        }
        if source.scanned {
            prepare::enqueue(app, source.id);
        } else {
            enqueue(app, source.id);
        }
    }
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
                    library.changed.notify_all();
                    return;
                }
            }
        };
        let target = library
            .index
            .lock()
            .expect("library index lock")
            .source_target(source_id);
        let Ok(Some(target)) = target else {
            continue;
        };
        let root = target.path.clone();

        let mut found = 0;
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos() as i64);
        let control = ScanControl {
            library,
            source_id,
            target: &target,
        };
        let result = scan::scan_source(
            &library.index,
            source_id,
            &root,
            started,
            &control,
            |count| {
                found = count;
                report(app, ScanEvent::progress(source_id, count));
            },
        );
        library.queue.lock().expect("scan queue lock").current = None;
        match result {
            Ok(outcome) => {
                thumbnail::forget(&library.thumbnails, &outcome.removed);
                report(
                    app,
                    ScanEvent {
                        skipped: outcome.skipped,
                        done: true,
                        times: (!outcome.cancelled).then_some(outcome.times),
                        ..ScanEvent::progress(source_id, outcome.found)
                    },
                );
                if !outcome.cancelled {
                    connections::scanned(library, source_id);
                    prepare::enqueue(app, source_id);
                }
            }
            Err(error) => {
                log::warn!("scan failed: {error}");
                // A disconnected source is shown as offline, not as an error.
                if let Err(error) = watch::check_and_rescan(app, library, Which::All) {
                    log::warn!("could not check sources: {error}");
                }
                let offline = library.offline.lock().expect("offline sources lock");
                let error = (!offline.contains(&source_id)).then_some(error);
                drop(offline);
                report(
                    app,
                    ScanEvent {
                        done: true,
                        error,
                        ..ScanEvent::progress(source_id, found)
                    },
                );
            }
        }
    }
}

impl ScanEvent {
    fn progress(source_id: i64, found: u64) -> Self {
        Self {
            source_id,
            found,
            skipped: 0,
            done: false,
            error: None,
            times: None,
        }
    }
}

fn report(app: &AppHandle, event: ScanEvent) {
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
    let preparing = library
        .preparing
        .lock()
        .expect("thumbnail queue lock")
        .current;
    let offline = library
        .offline
        .lock()
        .expect("offline sources lock")
        .clone();
    let index = library.index.lock().expect("library index lock");
    let mut sources = index.sources().map_err(message)?;
    for source in &mut sources {
        source.online = !offline.contains(&source.id);
        if !source.online {
            source.sign_in = library.servers.sign_in_needed(&index, &source.path);
        }
    }
    Ok(Snapshot {
        sources,
        media: index.media().map_err(message)?,
        scanning,
        paused,
        preparing,
    })
}

/// Every drive and chosen folder. Asking a drive about itself can be slow, so
/// this runs off the interface's thread.
async fn find_locations(app: &AppHandle, library: &Arc<Library>) -> Result<Vec<Location>, String> {
    let (app, library) = (app.clone(), library.clone());
    tauri::async_runtime::spawn_blocking(move || {
        // Sources must be matched to their drives before they are offered.
        watch::check_and_rescan(&app, &library, Which::Local)?;
        let mut drives = drives::list();
        // A mapped network drive is saved by the share it points to, which is
        // also what the folder picker returns for it.
        for drive in &mut drives {
            if let Ok(real) = real_path(&drive.root) {
                drive.root = real;
            }
        }
        let offline = library
            .offline
            .lock()
            .expect("offline sources lock")
            .clone();
        let mut sources = library
            .index
            .lock()
            .expect("library index lock")
            .sources()
            .map_err(message)?;
        for source in &mut sources {
            source.online = !offline.contains(&source.id);
        }
        let picked = library.picked.lock().expect("picked folders lock").clone();
        Ok(locations::assemble(drives, &sources, &picked))
    })
    .await
    .map_err(message)?
}

#[tauri::command]
pub async fn library_locations(
    app: AppHandle,
    library: Shared<'_>,
) -> Result<Vec<Location>, String> {
    find_locations(&app, library.inner()).await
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
    let path = folder.to_string_lossy().into_owned();
    let target = Target {
        volume: drives::volume_of(&path),
        path: folder,
        label: String::new(),
    };
    let mut picked = library.picked.lock().expect("picked folders lock");
    if !picked.contains(&target) {
        picked.push(target);
    }
    Ok(Some(path))
}

/// Makes the library match the chosen locations and scans them. Locations left
/// out are removed from the library; no files are changed.
#[tauri::command]
pub async fn library_scan(
    ids: Vec<String>,
    app: AppHandle,
    library: Shared<'_>,
) -> Result<(), String> {
    library.refuse_while_removing()?;
    let offered = find_locations(&app, library.inner()).await?;
    let chosen = ids
        .iter()
        .map(|id| {
            offered
                .iter()
                .find(|location| location.id == *id)
                .map(Location::target)
                .ok_or_else(|| {
                    let path = id.split_once('|').map_or(id.as_str(), |(_, path)| path);
                    format!("{path} is no longer available. Check that it is connected.")
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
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
    library.servers.remember(&library.index);
    library.reset_checks();
    library.picked.lock().expect("picked folders lock").clear();
    library.set_paused(false);
    for id in scope.scan {
        enqueue(&app, id);
    }
    Ok(())
}

/// Scans one source again, or all of them. Offline sources are left as they
/// are; they are scanned when they come back.
#[tauri::command]
pub async fn library_rescan(
    id: Option<i64>,
    app: AppHandle,
    library: Shared<'_>,
) -> Result<(), String> {
    check_sources(&app, library.inner()).await?;
    let sources = library
        .index
        .lock()
        .expect("library index lock")
        .sources()
        .map_err(message)?;
    library.set_paused(false);
    for source in sources {
        if id.is_none_or(|id| id == source.id) && library.is_reachable(source.id) {
            library
                .index
                .lock()
                .expect("library index lock")
                .mark_unscanned(source.id)
                .map_err(message)?;
            enqueue(&app, source.id);
        }
    }
    Ok(())
}

async fn check_sources(app: &AppHandle, library: &Arc<Library>) -> Result<(), String> {
    let (app, library) = (app.clone(), library.clone());
    tauri::async_runtime::spawn_blocking(move || {
        watch::check_and_rescan(&app, &library, Which::All)
    })
    .await
    .map_err(message)?
}

/// Looks again for offline sources.
#[tauri::command]
pub async fn library_check_sources(app: AppHandle, library: Shared<'_>) -> Result<(), String> {
    check_sources(&app, library.inner()).await
}

#[tauri::command]
pub async fn library_set_paused(paused: bool, library: Shared<'_>) -> Result<(), String> {
    library.set_paused(paused);
    Ok(())
}

/// Removes a folder from the library. The folder and its files are not changed.
#[tauri::command]
pub async fn library_remove_source(id: i64, library: Shared<'_>) -> Result<(), String> {
    library.refuse_while_removing()?;
    library.stop_scanning(id);
    let files = library
        .index
        .lock()
        .expect("library index lock")
        .remove_source(id)
        .map_err(message)?;
    thumbnail::forget(&library.thumbnails, &files);
    library.servers.remember(&library.index);
    library.reset_checks();
    Ok(())
}

/// The cached thumbnail's path, creating it if needed. None means the file has
/// no thumbnail: cloud-only files and those that cannot be decoded.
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
    let target = thumbnail::cache_path(&library.thumbnails, id, record.size, record.modified);
    if target.exists() {
        return Ok(Some(target));
    }
    if record.cloud {
        return Ok(None);
    }
    // Another drive may hold a different file at the same path.
    let source = library
        .index
        .lock()
        .expect("library index lock")
        .file_source(id)
        .map_err(message)?;
    if !source.is_some_and(|source| library.is_reachable(source)) {
        return Ok(None);
    }
    let preview = library
        .index
        .lock()
        .expect("library index lock")
        .preview(id)
        .map_err(message)?;
    if preview.is_none() && record.kind == media::Kind::Audio {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let created = match &preview {
            Some(parts) => thumbnail::create_stream(parts, &target),
            None => thumbnail::create(&record.path, record.kind, &target),
        };
        match created {
            Ok(()) => Some(target),
            Err(error) => {
                log::info!("no thumbnail for {}: {error}", record.path.display());
                None
            }
        }
    })
    .await
    .map_err(message)
}