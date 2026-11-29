//! Removes the unticked copies Duplicates found, only ever to the Recycle Bin.
//!
//! The list is made here from a check's results and the saved ticks. Just
//! before a copy goes, a ticked copy of it and the copy itself are looked at
//! again and the ends of both are read. Anything in doubt stays.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use super::plan::{self, Check, Settings, Unit};
use super::{Flow, REPORT_EVERY, Status as CheckStatus, files, view_settings};
use crate::library::recycle::{self, Refused};
use crate::library::skip::attributes;
use crate::library::{Library, SOURCES_EVENT, drives, smb, thumbnail};

const CHANGED: &str = "removal://changed";
/// How many finished groups are listed while it runs.
const LISTED: usize = 50;

/// One group's copies to remove, and the ticked copies that stay.
#[derive(Clone)]
struct Job {
    name: String,
    keep: Arc<Vec<Unit>>,
    remove: Vec<Unit>,
}

/// What a removal would do now.
#[derive(Default)]
struct Wanted {
    jobs: Vec<Job>,
    /// Unticked copies on a network, which has no Recycle Bin.
    network: Vec<Unit>,
    /// Other unticked copies that cannot safely go.
    held: u64,
    kept: u64,
    /// Ticked copies beyond the one each group needs.
    extra_kept: u64,
}

/// A network has no Recycle Bin, so Windows is not even asked about one.
fn is_network(unit: &Unit) -> bool {
    unit.parts.iter().any(|part| {
        let path = part.path.to_string_lossy();
        smb::host_of(&path).is_some() || drives::is_network(&path)
    })
}

/// Follows the same rules as the screen: a group with no tick keeps the
/// suggested copy.
fn wanted(check: &Check, settings: &Settings, network: &dyn Fn(&Unit) -> bool) -> Wanted {
    let units: HashMap<String, usize> = check
        .found
        .iter()
        .flat_map(|found| &found.units)
        .map(|&at| (check.units[at].key(), at))
        .collect();
    let mut wanted = Wanted::default();
    for group in plan::plan(check, settings).groups {
        if !group.confirmed {
            continue;
        }
        let mut ticked: HashSet<&str> = group
            .copies
            .iter()
            .filter(|copy| copy.kept)
            .map(|copy| copy.key.as_str())
            .collect();
        if ticked.is_empty() {
            let first = group.copies.iter().find(|copy| copy.suggested);
            ticked.extend(first.or(group.copies.first()).map(|copy| copy.key.as_str()));
        }
        wanted.kept += ticked.len() as u64;
        wanted.extra_kept += ticked.len().saturating_sub(1) as u64;
        let unit = |key: &str| &check.units[units[key]];
        let keep: Vec<Unit> = group
            .copies
            .iter()
            .filter(|copy| ticked.contains(copy.key.as_str()) && copy.online && !copy.doubtful)
            .map(|copy| unit(&copy.key).clone())
            .collect();
        let mut remove = Vec::new();
        for copy in &group.copies {
            if ticked.contains(copy.key.as_str()) {
                continue;
            }
            if keep.is_empty() || !copy.online || copy.doubtful {
                wanted.held += 1;
            } else if network(unit(&copy.key)) {
                wanted.network.push(unit(&copy.key).clone());
            } else {
                remove.push(unit(&copy.key).clone());
            }
        }
        if !remove.is_empty() {
            wanted.jobs.push(Job {
                name: group.name,
                keep: Arc::new(keep),
                remove,
            });
        }
    }
    wanted
}

/// Changes if anything to be removed or kept for it changes.
fn token(jobs: &[Job]) -> String {
    let mut hasher = blake3::Hasher::new();
    for job in jobs {
        for (mark, units) in [(b'k', job.keep.as_slice()), (b'r', &job.remove)] {
            for unit in units {
                hasher.update(&[mark]);
                hasher.update(unit.key().as_bytes());
                hasher.update(&[0]);
            }
        }
    }
    hasher.finalize().to_hex().to_string()
}

/// The drive or share a copy is on.
fn place_of(unit: &Unit) -> String {
    let path = unit.path().to_string_lossy();
    match files::server_of(unit.path()) {
        Some(server) => format!(r"\\{}\{}", server.host, server.share),
        None => path.chars().take(2).collect(),
    }
}

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Tally {
    files: u64,
    bytes: u64,
    places: Vec<String>,
}

fn tally<'a>(units: impl Iterator<Item = &'a Unit>) -> Tally {
    let mut part = Tally::default();
    let mut places = BTreeSet::new();
    for unit in units {
        part.files += unit.parts.len() as u64;
        part.bytes += unit.size();
        places.insert(place_of(unit));
    }
    part.places = places.into_iter().collect();
    part
}

/// What the user is asked to confirm.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    token: String,
    groups: u64,
    copies: u64,
    recycle: Tally,
    network: Tally,
    held: u64,
    kept: u64,
}

fn preview_of(wanted: &Wanted) -> Preview {
    Preview {
        token: token(&wanted.jobs),
        groups: wanted.jobs.len() as u64,
        copies: wanted.jobs.iter().map(|job| job.remove.len() as u64).sum(),
        recycle: tally(wanted.jobs.iter().flat_map(|job| &job.remove)),
        network: tally(wanted.network.iter()),
        held: wanted.held,
        kept: wanted.kept,
    }
}

/// Why a copy was left where it is.
#[derive(Debug, PartialEq)]
enum Skip {
    Gone,
    Changed,
    Online,
    NoKept,
    SameFile,
    Different,
    Unreadable,
    Refused(Refused),
}

impl Skip {
    fn reason(&self) -> String {
        match self {
            Self::Gone => "it is no longer there".into(),
            Self::Changed => "the file changed after the check".into(),
            Self::Online => "it is now online-only".into(),
            Self::NoKept => "the kept copy is gone or changed, so nothing was removed".into(),
            Self::SameFile => "it is the same file as the kept copy".into(),
            Self::Different => "it no longer matches the kept copy".into(),
            Self::Unreadable => "it could not be read".into(),
            Self::Refused(Refused::NoRecycleBin) => {
                "Windows can’t put it in the Recycle Bin (there is none, or it is too big)".into()
            }
            Self::Refused(Refused::InUse) => "another program is using the file".into(),
            Self::Refused(Refused::Denied) => "access was denied".into(),
            Self::Refused(Refused::DeletedPermanently) => {
                "Windows deleted it without using the Recycle Bin".into()
            }
            Self::Refused(Refused::Other(error)) => error.clone(),
        }
    }
}

/// Every file of a copy is still the one that was compared.
fn unchanged(unit: &Unit) -> Result<(), Skip> {
    for part in &unit.parts {
        let found = std::fs::symlink_metadata(&part.path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Skip::Gone
            } else {
                Skip::Unreadable
            }
        })?;
        if attributes::is_cloud_only(&found) {
            return Err(Skip::Online);
        }
        if !found.is_file() || !files::is_unchanged(&part.path, part.size, part.modified) {
            return Err(Skip::Changed);
        }
    }
    Ok(())
}

/// Both ends of every file, read now.
fn samples(unit: &Unit) -> Result<Vec<super::Hash>, Skip> {
    unit.parts
        .iter()
        .map(|part| files::sample(&part.path, part.size).map(|found| found.0))
        .collect::<std::io::Result<_>>()
        .map_err(|_| Skip::Unreadable)
}

/// Looks again at a copy and at a ticked copy that stays in its place.
fn verify(unit: &Unit, keep: &[Unit]) -> Result<(), Skip> {
    unchanged(unit)?;
    // None of its files may be one of a ticked copy's, by any address.
    let identities: HashSet<_> = keep
        .iter()
        .flat_map(|kept| &kept.parts)
        .filter_map(|part| files::identity(&part.path))
        .collect();
    let paths: HashSet<String> = keep
        .iter()
        .flat_map(|kept| &kept.parts)
        .map(|part| part.path.to_string_lossy().to_lowercase())
        .collect();
    for part in &unit.parts {
        if paths.contains(&part.path.to_string_lossy().to_lowercase())
            || files::identity(&part.path).is_some_and(|id| identities.contains(&id))
        {
            return Err(Skip::SameFile);
        }
    }
    let mut problem = Skip::NoKept;
    let own = samples(unit)?;
    for kept in keep {
        if super::sizes(kept) != super::sizes(unit) || unchanged(kept).is_err() {
            continue;
        }
        match samples(kept) {
            Ok(found) if found == own => return Ok(()),
            Ok(_) => problem = Skip::Different,
            Err(_) => {}
        }
    }
    Err(problem)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    #[default]
    Idle,
    Removing,
    Done,
    Stopped,
    Failed,
}

#[derive(Clone, Serialize)]
struct Entry {
    ok: bool,
    text: String,
}

struct Skipped {
    id: u64,
    name: String,
    folder: String,
    reason: String,
    job: Job,
}

#[derive(Default)]
struct Progress {
    status: Status,
    paused: bool,
    stop: bool,
    /// True while a ticked copy is being looked at, not yet removing.
    checking: bool,
    now: String,
    done: u64,
    total: u64,
    done_bytes: u64,
    total_bytes: u64,
    removed: u64,
    removed_files: u64,
    removed_bytes: u64,
    network: u64,
    extra_kept: u64,
    skipped: Vec<Skipped>,
    next_id: u64,
    recent: VecDeque<Entry>,
    error: Option<String>,
    started: Option<Instant>,
    /// Milliseconds it ran, once it has ended.
    took: u64,
}

#[derive(Default)]
pub struct Removal {
    progress: Mutex<Progress>,
    /// Signalled when it is resumed or stopped.
    changed: Condvar,
}

impl Removal {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().expect("removal lock")
    }

    pub fn is_running(&self) -> bool {
        self.lock().status == Status::Removing
    }

    /// Waits while paused, and returns false once it is to stop.
    fn proceed(&self) -> bool {
        let progress = self
            .changed
            .wait_while(self.lock(), |progress| progress.paused && !progress.stop)
            .expect("removal lock");
        !progress.stop
    }

    /// Claims the one removal that may run.
    fn begin(&self, jobs: &[Job], change: impl FnOnce(&mut Progress)) -> Result<(), String> {
        let mut progress = self.lock();
        if progress.status == Status::Removing {
            return Err("A removal is already running.".into());
        }
        change(&mut progress);
        progress.status = Status::Removing;
        progress.paused = false;
        progress.stop = false;
        progress.error = None;
        progress.recent.clear();
        progress.done = 0;
        progress.done_bytes = 0;
        progress.total = jobs.iter().map(|job| job.remove.len() as u64).sum();
        progress.total_bytes = jobs
            .iter()
            .flat_map(|job| &job.remove)
            .map(Unit::size)
            .sum();
        progress.started = Some(Instant::now());
        Ok(())
    }
}

/// Forgets removed files, so the library stops showing them.
fn forget(library: &Library, unit: &Unit, files: usize) {
    let paths: Vec<String> = unit.parts[..files]
        .iter()
        .map(|part| part.path.to_string_lossy().into_owned())
        .collect();
    let result = library
        .index
        .lock()
        .expect("library index lock")
        .forget_files(&unit.volume, &paths);
    match result {
        Ok(ids) => thumbnail::forget(&library.thumbnails, &ids),
        Err(error) => log::warn!("could not update the library: {error}"),
    }
}

/// Carries out the jobs. `bin` moves one file to the Recycle Bin.
fn carry_out(
    library: &Library,
    jobs: Vec<Job>,
    bin: &dyn Fn(&Path) -> Result<(), Refused>,
    report: &dyn Fn(),
) {
    let removal = &library.removal;
    let mut reported = Instant::now();
    let mut tell = |at_once: bool| {
        if at_once || reported.elapsed() >= REPORT_EVERY {
            reported = Instant::now();
            report();
        }
    };
    let mut ended = Status::Done;
    'jobs: for job in jobs {
        let mut gone = 0;
        for unit in &job.remove {
            if !removal.proceed() {
                ended = Status::Stopped;
                break 'jobs;
            }
            {
                let mut progress = removal.lock();
                progress.checking = true;
                progress.now = unit.path().to_string_lossy().into_owned();
            }
            tell(false);
            let mut files = 0;
            let result = verify(unit, &job.keep).and_then(|()| {
                removal.lock().checking = false;
                for part in &unit.parts {
                    bin(&part.path).map_err(Skip::Refused)?;
                    files += 1;
                }
                Ok(())
            });
            if files > 0 {
                forget(library, unit, files);
            }
            let mut progress = removal.lock();
            progress.done += 1;
            progress.done_bytes += unit.size();
            progress.removed_files += files as u64;
            progress.removed_bytes += unit.parts[..files]
                .iter()
                .map(|part| part.size)
                .sum::<u64>();
            match result {
                Ok(()) => {
                    progress.removed += 1;
                    gone += 1;
                }
                Err(skip) => {
                    let mut reason = skip.reason();
                    if files > 0 {
                        reason = format!(
                            "{files} of {} files went to the Recycle Bin; the rest stay: {reason}",
                            unit.parts.len()
                        );
                    }
                    progress.recent.push_front(Entry {
                        ok: false,
                        text: format!("{} · skipped: {reason} · it stays", unit.name),
                    });
                    let id = progress.next_id;
                    progress.next_id += 1;
                    progress.skipped.push(Skipped {
                        id,
                        name: unit.name.clone(),
                        folder: unit
                            .path()
                            .parent()
                            .map(|folder| folder.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        reason,
                        job: Job {
                            name: job.name.clone(),
                            keep: job.keep.clone(),
                            remove: vec![unit.clone()],
                        },
                    });
                    if skip == Skip::Refused(Refused::DeletedPermanently) {
                        ended = Status::Failed;
                        progress.error = Some(format!(
                            "MStudio stopped: Windows deleted {} without using the Recycle Bin. \
                             Nothing more was removed.",
                            unit.path().display()
                        ));
                        break 'jobs;
                    }
                }
            }
            progress.recent.truncate(LISTED);
        }
        if gone > 0 {
            let copies = if gone == 1 { "copy" } else { "copies" };
            let mut progress = removal.lock();
            progress.recent.push_front(Entry {
                ok: true,
                text: format!(
                    "{} · kept copy checked · {gone} extra {copies} removed",
                    job.name
                ),
            });
            progress.recent.truncate(LISTED);
        }
        tell(false);
    }
    // The results list copies that are gone now.
    library.reset_checks();
    {
        let mut progress = removal.lock();
        progress.status = ended;
        progress.now.clear();
        progress.took = progress
            .started
            .map_or(0, |started| started.elapsed().as_millis() as u64);
    }
    tell(true);
}

fn spawn(app: AppHandle, library: Arc<Library>, jobs: Vec<Job>) {
    std::thread::spawn(move || {
        let report = || {
            if let Err(error) = app.emit(CHANGED, ()) {
                log::warn!("could not report the removal: {error}");
            }
        };
        carry_out(&library, jobs, &recycle::recycle, &report);
        if let Err(error) = app.emit(SOURCES_EVENT, ()) {
            log::warn!("could not report the library change: {error}");
        }
    });
}

/// One long task at a time.
fn refuse_while_checking(library: &Library) -> Result<(), String> {
    let checking = [Flow::Duplicates, Flow::Migration]
        .into_iter()
        .any(|flow| library.check_of(flow).lock().status == CheckStatus::Checking);
    if checking {
        return Err("A check is running. Stop it or wait for it to finish.".into());
    }
    Ok(())
}

/// What a removal would do, from the finished or stopped Duplicates check.
fn find_wanted(library: &Library) -> Result<Wanted, String> {
    refuse_while_checking(library)?;
    let settings = view_settings(library, Flow::Duplicates)?;
    let progress = library.check_of(Flow::Duplicates).lock();
    let check = progress
        .check
        .as_ref()
        .ok_or("There are no results to remove from. Check again.")?;
    Ok(wanted(check, &settings, &is_network))
}

#[tauri::command]
pub async fn removal_preview(library: State<'_, Arc<Library>>) -> Result<Preview, String> {
    Ok(preview_of(&find_wanted(&library)?))
}

/// Starts removing, if it would still do what the user confirmed.
#[tauri::command]
pub async fn removal_start(
    token: String,
    app: AppHandle,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    let wanted = find_wanted(&library)?;
    if self::token(&wanted.jobs) != token {
        return Err("The results or your ticks changed. Review the removal again.".into());
    }
    if wanted.jobs.is_empty() {
        return Err("There is nothing that can be removed.".into());
    }
    let network = wanted.network.len() as u64;
    let extra_kept = wanted.extra_kept;
    library.removal.begin(&wanted.jobs, |progress| {
        *progress = Progress {
            network,
            extra_kept,
            ..Progress::default()
        };
    })?;
    // The viewer may be showing a copy that is about to go.
    *library.opened.lock().expect("opened item lock") = None;
    spawn(app, library.inner().clone(), wanted.jobs);
    Ok(())
}

/// Takes skipped copies out of the report to try them again.
fn take_skipped(library: &Library, ids: Option<Vec<u64>>) -> Result<Vec<Job>, String> {
    refuse_while_checking(library)?;
    let mut progress = library.removal.lock();
    if progress.status == Status::Removing {
        return Err("A removal is already running.".into());
    }
    let (again, rest): (Vec<Skipped>, Vec<Skipped>) = std::mem::take(&mut progress.skipped)
        .into_iter()
        .partition(|skipped| ids.as_ref().is_none_or(|ids| ids.contains(&skipped.id)));
    progress.skipped = rest;
    drop(progress);
    if again.is_empty() {
        return Err("There is nothing to try again.".into());
    }
    let jobs: Vec<Job> = again.into_iter().map(|skipped| skipped.job).collect();
    library.removal.begin(&jobs, |_| {})?;
    Ok(jobs)
}

/// Tries skipped copies again, all of them or the ones given. They are checked
/// as strictly as before.
#[tauri::command]
pub async fn removal_retry(
    ids: Option<Vec<u64>>,
    app: AppHandle,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    let jobs = take_skipped(&library, ids)?;
    spawn(app, library.inner().clone(), jobs);
    Ok(())
}

#[tauri::command]
pub async fn removal_pause(paused: bool, library: State<'_, Arc<Library>>) -> Result<(), String> {
    library.removal.lock().paused = paused;
    library.removal.changed.notify_all();
    Ok(())
}

/// Stops after the copy being removed. What is gone stays gone.
#[tauri::command]
pub async fn removal_stop(library: State<'_, Arc<Library>>) -> Result<(), String> {
    library.removal.lock().stop = true;
    library.removal.changed.notify_all();
    Ok(())
}

/// Dismisses the report.
#[tauri::command]
pub async fn removal_close(library: State<'_, Arc<Library>>) -> Result<(), String> {
    let mut progress = library.removal.lock();
    if progress.status != Status::Removing {
        *progress = Progress::default();
    }
    Ok(())
}

#[derive(Serialize)]
pub struct SkippedView {
    id: u64,
    name: String,
    folder: String,
    reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    status: Status,
    paused: bool,
    checking: bool,
    now: String,
    done: u64,
    total: u64,
    done_bytes: u64,
    total_bytes: u64,
    removed: u64,
    removed_files: u64,
    removed_bytes: u64,
    network: u64,
    extra_kept: u64,
    skipped_count: u64,
    /// The first of them; all are counted and can be retried together.
    skipped: Vec<SkippedView>,
    recent: Vec<Entry>,
    error: Option<String>,
    /// Milliseconds.
    elapsed: u64,
}

/// Only this many skipped copies are listed.
const LISTED_SKIPS: usize = 200;

#[tauri::command]
pub async fn removal_view(library: State<'_, Arc<Library>>) -> Result<View, String> {
    let progress = library.removal.lock();
    Ok(View {
        status: progress.status,
        paused: progress.paused,
        checking: progress.checking,
        now: progress.now.clone(),
        done: progress.done,
        total: progress.total,
        done_bytes: progress.done_bytes,
        total_bytes: progress.total_bytes,
        removed: progress.removed,
        removed_files: progress.removed_files,
        removed_bytes: progress.removed_bytes,
        network: progress.network,
        extra_kept: progress.extra_kept,
        skipped_count: progress.skipped.len() as u64,
        skipped: progress
            .skipped
            .iter()
            .take(LISTED_SKIPS)
            .map(|skipped| SkippedView {
                id: skipped.id,
                name: skipped.name.clone(),
                folder: skipped.folder.clone(),
                reason: skipped.reason.clone(),
            })
            .collect(),
        recent: progress.recent.iter().cloned().collect(),
        error: progress.error.clone(),
        elapsed: match progress.status {
            Status::Removing => progress
                .started
                .map_or(0, |started| started.elapsed().as_millis() as u64),
            _ => progress.took,
        },
    })
}

#[cfg(test)]
mod tests;