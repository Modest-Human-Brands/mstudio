//! Removes the unticked copies Duplicates found.
//!
//! The list is made here from a check's results and the saved ticks. Just
//! before a copy goes, a ticked copy of it and the copy itself are looked at
//! again and the ends of both are read. Anything in doubt stays.
//!
//! Copies go to the Recycle Bin. They are deleted for good only on a network,
//! which has none, and on a USB stick or card where Windows cannot use one.
//! The user is told of both before confirming.
//!
//! The confirmed list is saved. If a drive or share goes away, or MStudio
//! closes, nothing more is removed until the user resumes.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use super::plan::{self, Check, Settings, Unit};
use super::{Flow, REPORT_EVERY, Status as CheckStatus, files, view_settings};
use crate::library::db::{Renamed, SavedItem, SavedRemoval};
use crate::library::drives::{self, Reach};
use crate::library::recycle::{self, Refused};
use crate::library::skip::{self, attributes};
use crate::library::{Library, SOURCES_EVENT, thumbnail};

mod erase;
mod names;

const CHANGED: &str = "removal://changed";
/// How many finished groups are listed while it runs.
const LISTED: usize = 50;

/// A copy to remove, and what the user was told removing it could do.
#[derive(Clone, Serialize, Deserialize)]
struct Target {
    /// Its number on the confirmed list.
    #[serde(skip)]
    id: i64,
    unit: Unit,
    reach: Reach,
}

/// One group's copies to remove, and the ticked copies that stay.
#[derive(Clone)]
struct Job {
    name: String,
    keep: Arc<Vec<Unit>>,
    remove: Vec<Target>,
}

/// What a removal would do now.
#[derive(Default)]
struct Wanted {
    jobs: Vec<Job>,
    /// Unticked copies that cannot safely go.
    held: u64,
    kept: u64,
    /// Ticked copies beyond the one each group needs.
    extra_kept: u64,
}

/// What removing a copy could do. Files in different kinds of place are
/// treated as local, which never deletes.
fn reach_now(unit: &Unit) -> Reach {
    let mut found = unit
        .parts
        .iter()
        .map(|part| drives::reach_of(&part.path.to_string_lossy()));
    let first = found.next().unwrap_or_default();
    if found.all(|other| other == first) {
        first
    } else {
        Reach::Local
    }
}

/// Follows the same rules as the screen: a group with no tick keeps the
/// suggested copy.
fn wanted(check: &Check, settings: &Settings, reach: &dyn Fn(&Unit) -> Reach) -> Wanted {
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
            } else {
                let unit = unit(&copy.key).clone();
                let reach = reach(&unit);
                remove.push(Target { id: 0, unit, reach });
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
    for (id, target) in wanted
        .jobs
        .iter_mut()
        .flat_map(|job| &mut job.remove)
        .enumerate()
    {
        target.id = id as i64;
    }
    wanted
}

/// Changes if anything to be removed or kept for it changes, or what removing
/// it could do.
fn token(jobs: &[Job]) -> String {
    let mut hasher = blake3::Hasher::new();
    let mut add = |mark: u8, unit: &Unit| {
        hasher.update(&[mark]);
        hasher.update(unit.key().as_bytes());
        hasher.update(&[0]);
    };
    for job in jobs {
        job.keep.iter().for_each(|unit| add(b'k', unit));
        for target in &job.remove {
            let mark = match target.reach {
                Reach::Local => b'l',
                Reach::Removable => b'r',
                Reach::Network => b'n',
            };
            add(mark, &target.unit);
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
    bytes: u64,
    /// Only ever to the Recycle Bin.
    recycle: Tally,
    /// Deleted for good if Windows cannot use a Recycle Bin.
    removable: Tally,
    /// Deleted for good.
    network: Tally,
    held: u64,
    kept: u64,
}

fn targets(jobs: &[Job]) -> impl Iterator<Item = &Target> {
    jobs.iter().flat_map(|job| &job.remove)
}

fn preview_of(wanted: &Wanted) -> Preview {
    let on = |reach| {
        tally(
            targets(&wanted.jobs)
                .filter(move |target| target.reach == reach)
                .map(|target| &target.unit),
        )
    };
    Preview {
        token: token(&wanted.jobs),
        groups: wanted.jobs.len() as u64,
        copies: targets(&wanted.jobs).count() as u64,
        bytes: targets(&wanted.jobs).map(|target| target.unit.size()).sum(),
        recycle: on(Reach::Local),
        removable: on(Reach::Removable),
        network: on(Reach::Network),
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
    /// It is not in the kind of place the user was told about.
    Moved,
    /// No source of the library holds it any more.
    NotInLibrary,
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
            Self::Moved => "its drive changed after you confirmed, so it stays".into(),
            Self::NotInLibrary => "its source was removed from the library, so it stays".into(),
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

/// A ticked copy that was just seen to match.
struct Match<'a> {
    kept: &'a Unit,
    samples: Vec<super::Hash>,
}

impl Match<'_> {
    /// Still there and the same.
    fn holds(&self) -> bool {
        unchanged(self.kept).is_ok() && samples(self.kept).is_ok_and(|now| now == self.samples)
    }
}

/// Looks again at a copy and at a ticked copy that stays in its place.
fn verify<'a>(unit: &Unit, keep: &'a [Unit]) -> Result<Match<'a>, Skip> {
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
            Ok(found) if found == own => return Ok(Match { kept, samples: own }),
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
    /// Waits for the user to resume or end it.
    Interrupted,
    Done,
    Stopped,
    Failed,
}

#[derive(Clone, Serialize, Deserialize)]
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

impl Skipped {
    /// A job holding only the copy that was skipped.
    fn new(job: &Job, target: &Target, reason: String) -> Self {
        Self {
            id: target.id as u64,
            name: target.unit.name.clone(),
            folder: target
                .unit
                .path()
                .parent()
                .map(|folder| folder.to_string_lossy().into_owned())
                .unwrap_or_default(),
            reason,
            job: Job {
                name: job.name.clone(),
                keep: job.keep.clone(),
                remove: vec![target.clone()],
            },
        }
    }
}

/// The counts of a removal, saved with its list.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Totals {
    done: u64,
    total: u64,
    done_bytes: u64,
    total_bytes: u64,
    /// Copies wholly in the Recycle Bin.
    recycled: u64,
    recycled_files: u64,
    recycled_bytes: u64,
    /// Copies of which at least one file was deleted for good.
    deleted: u64,
    deleted_files: u64,
    deleted_bytes: u64,
    extra_kept: u64,
    /// The newest first.
    recent: VecDeque<Entry>,
    /// The drive or share that stopped answering. None if MStudio closed.
    lost: Option<String>,
}

impl Totals {
    fn note(&mut self, ok: bool, text: String) {
        self.recent.push_front(Entry { ok, text });
        self.recent.truncate(LISTED);
    }
}

#[derive(Default)]
struct Progress {
    status: Status,
    paused: bool,
    stop: bool,
    /// MStudio is to close once the copy being removed is done.
    quit: bool,
    /// True while a ticked copy is being looked at, not yet removing.
    checking: bool,
    now: String,
    totals: Totals,
    skipped: Vec<Skipped>,
    /// While interrupted: what has not been reached.
    waiting: Vec<Job>,
    /// Copies a removal that was ended never reached.
    not_reached: u64,
    /// Files that got their names back since MStudio started.
    restored: u64,
    /// Files that still wait for their names.
    renamed: u64,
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
    /// Held while files may be waiting under other names on purpose.
    names: Mutex<()>,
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

    pub fn is_interrupted(&self) -> bool {
        self.lock().status == Status::Interrupted
    }

    /// Claims the one removal that may run.
    fn begin(&self, change: impl FnOnce(&mut Progress)) -> Result<(), String> {
        let mut progress = self.lock();
        match progress.status {
            Status::Removing => return Err("A removal is already running.".into()),
            Status::Interrupted => {
                return Err("A removal was interrupted. Resume or end it first.".into());
            }
            _ => {}
        }
        change(&mut progress);
        progress.run();
        Ok(())
    }
}

impl Progress {
    fn run(&mut self) {
        self.status = Status::Removing;
        self.paused = false;
        self.stop = false;
        self.quit = false;
        self.error = None;
        self.started = Some(Instant::now());
    }

    /// Counts the given jobs as everything that is to be done.
    fn expect(&mut self, jobs: &[Job]) {
        self.totals.done = 0;
        self.totals.done_bytes = 0;
        self.totals.total = targets(jobs).count() as u64;
        self.totals.total_bytes = targets(jobs).map(|target| target.unit.size()).sum();
        self.totals.recent.clear();
        self.totals.lost = None;
    }
}

fn text<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| format!("Could not save the removal: {error}"))
}

#[derive(Serialize, Deserialize)]
struct SavedJob {
    name: String,
    keep: Vec<Unit>,
}

/// Puts the whole list on disk before anything is removed: what is to be done,
/// and what was skipped before.
fn save(library: &Library, jobs: &[Job]) -> Result<(), String> {
    let (totals, skipped): (Totals, Vec<(Job, String)>) = {
        let progress = library.removal.lock();
        let skipped = progress
            .skipped
            .iter()
            .map(|skipped| (skipped.job.clone(), skipped.reason.clone()))
            .collect();
        (progress.totals.clone(), skipped)
    };
    let mut saved = SavedRemoval {
        totals: text(&totals)?,
        jobs: Vec::new(),
        items: Vec::new(),
    };
    // Each group's kept copies are saved once, however many copies go.
    let mut known: HashMap<*const Vec<Unit>, i64> = HashMap::new();
    let waiting = jobs.iter().map(|job| (job, None));
    let before = skipped.iter().map(|(job, reason)| (job, Some(reason)));
    for (job, reason) in waiting.chain(before) {
        let next = known.len() as i64;
        let number = match known.get(&Arc::as_ptr(&job.keep)) {
            Some(&number) => number,
            None => {
                let group = SavedJob {
                    name: job.name.clone(),
                    keep: job.keep.as_ref().clone(),
                };
                saved.jobs.push((next, text(&group)?));
                known.insert(Arc::as_ptr(&job.keep), next);
                next
            }
        };
        for target in &job.remove {
            saved.items.push(SavedItem {
                id: target.id,
                job: number,
                target: text(target)?,
                reason: reason.cloned(),
            });
        }
    }
    library
        .index
        .lock()
        .expect("library index lock")
        .save_removal(&saved)
        .map_err(|error| format!("Could not save the removal: {error}"))
}

/// The jobs not yet reached and the copies skipped, as saved.
fn read(saved: SavedRemoval) -> Result<(Totals, Vec<Job>, Vec<Skipped>), serde_json::Error> {
    let totals = serde_json::from_str(&saved.totals)?;
    let mut groups = HashMap::new();
    for (number, group) in saved.jobs {
        let group: SavedJob = serde_json::from_str(&group)?;
        let job = Job {
            name: group.name,
            keep: Arc::new(group.keep),
            remove: Vec::new(),
        };
        groups.insert(number, job);
    }
    let mut waiting: Vec<(i64, Job)> = Vec::new();
    let mut skipped = Vec::new();
    for item in saved.items {
        let mut target: Target = serde_json::from_str(&item.target)?;
        target.id = item.id;
        let Some(group) = groups.get(&item.job) else {
            continue;
        };
        match item.reason {
            Some(reason) => skipped.push(Skipped::new(group, &target, reason)),
            None => match waiting.last_mut() {
                Some((number, job)) if *number == item.job => job.remove.push(target),
                _ => {
                    let mut job = group.clone();
                    job.remove.push(target);
                    waiting.push((item.job, job));
                }
            },
        }
    }
    let jobs = waiting.into_iter().map(|(_, job)| job).collect();
    Ok((totals, jobs, skipped))
}

/// Takes up a removal that was saved and not finished, as interrupted.
pub fn load(library: &Library) {
    let saved = library
        .index
        .lock()
        .expect("library index lock")
        .saved_removal();
    let found = match saved {
        Ok(None) => return,
        Ok(Some(saved)) => read(saved).map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    match found {
        Ok((totals, waiting, skipped)) => {
            let mut progress = library.removal.lock();
            *progress = Progress {
                status: Status::Interrupted,
                totals,
                waiting,
                skipped,
                ..Progress::default()
            };
        }
        // Nothing is removed from a list that cannot be read.
        Err(error) => log::warn!("could not read the interrupted removal: {error}"),
    }
}

fn clear(library: &Library) {
    let result = library
        .index
        .lock()
        .expect("library index lock")
        .clear_removal();
    if let Err(error) = result {
        log::warn!("could not forget the finished removal: {error}");
    }
}

/// Puts on record what became of one copy.
fn record(library: &Library, id: i64, reason: Option<&str>) {
    let totals = text(&library.removal.lock().totals);
    let result = totals.and_then(|totals| {
        library
            .index
            .lock()
            .expect("library index lock")
            .finish_removal_item(id, reason, &totals)
            .map_err(|error| error.to_string())
    });
    if let Err(error) = result {
        log::warn!("could not save the removal's progress: {error}");
    }
}

/// The record of files renamed on one drive.
struct Names<'a> {
    library: &'a Library,
    volume: &'a str,
}

impl erase::Record for Names<'_> {
    fn renaming(&self, files: &[(&Path, &Path)]) -> bool {
        let files: Vec<Renamed> = files
            .iter()
            .filter_map(|(original, aside)| {
                Some(Renamed {
                    original: original.to_str()?.into(),
                    aside: aside.to_str()?.into(),
                    volume: self.volume.into(),
                })
            })
            .collect();
        let result = self
            .library
            .index
            .lock()
            .expect("library index lock")
            .note_renames(&files);
        result.is_ok()
    }

    fn settled(&self, files: &[&Path]) {
        let originals: Vec<String> = files
            .iter()
            .filter_map(|path| Some(path.to_str()?.into()))
            .collect();
        let result = self
            .library
            .index
            .lock()
            .expect("library index lock")
            .settle_renames(&originals);
        if let Err(error) = result {
            log::warn!("could not record the renamed files: {error}");
        }
    }
}

/// True while the drive or share holding a path answers, and is the drive it was.
fn is_connected(path: &Path, volume: &str) -> bool {
    let place = match files::server_of(path) {
        Some(server) => format!(r"\\{}\{}\", server.host, server.share),
        None => {
            let start: String = path.to_string_lossy().chars().take(2).collect();
            format!(r"{start}\")
        }
    };
    if cfg!(windows) && std::fs::metadata(place).is_err() {
        return false;
    }
    // Another disk may now have the letter.
    volume.is_empty() || drives::volume_of(&path.to_string_lossy()) == volume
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

/// What carrying out asks of Windows.
struct System<'a> {
    /// Moves one file to the Recycle Bin.
    bin: &'a dyn Fn(&Path) -> Result<(), Refused>,
    reach: &'a dyn Fn(&Unit) -> Reach,
    /// Whether a copy's drive or share answers. Asked only after a failure.
    connected: &'a dyn Fn(&Unit) -> bool,
}

/// The place that went away, if that is why a copy could not be removed.
fn lost(unit: &Unit, keep: &[Unit], system: &System) -> Option<String> {
    if !(system.connected)(unit) {
        return Some(place_of(unit));
    }
    if keep.iter().any(|kept| (system.connected)(kept)) {
        return None;
    }
    keep.first().map(place_of)
}

/// How many of a copy's files went each way, from the first.
#[derive(Default)]
struct Gone {
    recycled: usize,
    deleted: usize,
}

impl Gone {
    fn files(&self) -> usize {
        self.recycled + self.deleted
    }
}

/// True if a source still holds every file of a copy. A source added around
/// the one it was found on counts.
fn is_in_library(library: &Library, unit: &Unit) -> bool {
    let sources = library
        .index
        .lock()
        .expect("library index lock")
        .source_folders();
    let Ok(sources) = sources else {
        return false;
    };
    // A stream's many files share a few folders, each looked at once.
    let folders: HashSet<&Path> = unit
        .parts
        .iter()
        .filter_map(|part| part.path.parent())
        .collect();
    folders.into_iter().all(|folder| {
        sources
            .iter()
            .any(|(source, volume)| *volume == unit.volume && skip::covers(source, folder))
    })
}

/// Removes one copy the way the user was told, after looking at it again.
fn remove(
    library: &Library,
    target: &Target,
    keep: &[Unit],
    system: &System,
    removing: &dyn Fn(),
) -> (Gone, Result<(), Skip>) {
    let mut gone = Gone::default();
    let unit = &target.unit;
    // A source may have been removed while the removal waited.
    if !is_in_library(library, unit) {
        return (gone, Err(Skip::NotInLibrary));
    }
    let found = match verify(unit, keep) {
        Ok(found) => found,
        Err(skip) => return (gone, Err(skip)),
    };
    if (system.reach)(unit) != target.reach {
        return (gone, Err(Skip::Moved));
    }
    removing();
    if target.reach != Reach::Network {
        for part in &unit.parts {
            match (system.bin)(&part.path) {
                Ok(()) => gone.recycled += 1,
                // Only this refusal, and only here, leads to deleting.
                Err(Refused::NoRecycleBin) if target.reach == Reach::Removable => break,
                Err(refused) => return (gone, Err(Skip::Refused(refused))),
            }
        }
    }
    if gone.recycled == unit.parts.len() {
        return (gone, Ok(()));
    }
    let names = Names {
        library,
        volume: &unit.volume,
    };
    let (deleted, result) = erase::erase(&unit.parts[gone.recycled..], &names, &|| found.holds());
    gone.deleted = deleted;
    let result = result.map_err(|failure| match failure {
        erase::Failure::SameFile => Skip::SameFile,
        erase::Failure::Refused(refused) => Skip::Refused(refused),
    });
    (gone, result)
}

/// True if none of a copy's files is there any more.
fn is_gone(unit: &Unit) -> bool {
    unit.parts.iter().all(|part| {
        matches!(
            std::fs::symlink_metadata(&part.path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        )
    })
}

/// Carries out the jobs. A resumed list may start with a copy that was removed
/// just before the interruption.
fn carry_out(library: &Library, jobs: Vec<Job>, system: &System, resumed: bool, report: &dyn Fn()) {
    let removal = &library.removal;
    let names = removal.names.lock().expect("renamed files lock");
    let mut reported = Instant::now();
    let mut tell = |at_once: bool| {
        if at_once || reported.elapsed() >= REPORT_EVERY {
            reported = Instant::now();
            report();
        }
    };
    let mut ended = Status::Done;
    'jobs: for job in jobs {
        let mut finished = 0;
        for target in &job.remove {
            let unit = &target.unit;
            // While paused, the counts shown must be the latest.
            if removal.lock().paused {
                tell(true);
            }
            if !removal.proceed() {
                ended = if removal.lock().quit {
                    Status::Interrupted
                } else {
                    Status::Stopped
                };
                break 'jobs;
            }
            {
                let mut progress = removal.lock();
                progress.checking = true;
                progress.now = unit.path().to_string_lossy().into_owned();
            }
            tell(false);
            if resumed && is_gone(unit) && (system.connected)(unit) {
                forget(library, unit, unit.parts.len());
                {
                    let mut progress = removal.lock();
                    progress.totals.done += 1;
                    progress.totals.done_bytes += unit.size();
                    let text = format!("{} · already removed before the interruption", unit.name);
                    progress.totals.note(true, text);
                }
                record(library, target.id, None);
                continue;
            }
            let (gone, result) = remove(library, target, &job.keep, system, &|| {
                removal.lock().checking = false;
            });
            // A lost drive stops everything. The copy waits, unless part of it
            // is already gone.
            let away = match &result {
                Err(skip) if *skip != Skip::Refused(Refused::DeletedPermanently) => {
                    lost(unit, &job.keep, system)
                }
                _ => None,
            };
            if away.is_some() && gone.files() == 0 {
                removal.lock().totals.lost = away;
                ended = Status::Interrupted;
                break 'jobs;
            }
            let files = gone.files();
            if files > 0 {
                forget(library, unit, files);
            }
            let size = |parts: &[plan::Part]| parts.iter().map(|part| part.size).sum::<u64>();
            let mut progress = removal.lock();
            let totals = &mut progress.totals;
            totals.done += 1;
            totals.done_bytes += unit.size();
            totals.recycled_files += gone.recycled as u64;
            totals.recycled_bytes += size(&unit.parts[..gone.recycled]);
            totals.deleted_files += gone.deleted as u64;
            totals.deleted_bytes += size(&unit.parts[gone.recycled..files]);
            if gone.deleted > 0 {
                totals.deleted += 1;
            } else if result.is_ok() {
                totals.recycled += 1;
            }
            let mut why = None;
            let mut failed = false;
            match result {
                Ok(()) => finished += 1,
                Err(skip) => {
                    let mut reason = skip.reason();
                    if files > 0 {
                        reason = format!(
                            "{files} of {} files were removed; the rest stay: {reason}",
                            unit.parts.len()
                        );
                    }
                    progress.totals.note(
                        false,
                        format!("{} · skipped: {reason} · it stays", unit.name),
                    );
                    progress
                        .skipped
                        .push(Skipped::new(&job, target, reason.clone()));
                    why = Some(reason);
                    if skip == Skip::Refused(Refused::DeletedPermanently) {
                        failed = true;
                        progress.error = Some(format!(
                            "MStudio stopped: Windows deleted {} without using the Recycle Bin. \
                             Nothing more was removed.",
                            unit.path().display()
                        ));
                    }
                }
            }
            drop(progress);
            record(library, target.id, why.as_deref());
            if failed {
                ended = Status::Failed;
                break 'jobs;
            }
            if away.is_some() {
                removal.lock().totals.lost = away;
                ended = Status::Interrupted;
                break 'jobs;
            }
        }
        if finished > 0 {
            let copies = if finished == 1 { "copy" } else { "copies" };
            let text = format!(
                "{} · kept copy checked · {finished} extra {copies} removed",
                job.name
            );
            removal.lock().totals.note(true, text);
        }
        tell(false);
    }
    // The results list copies that are gone now.
    library.reset_checks();
    if ended == Status::Interrupted {
        // What is still to do is read back from the saved list.
        let totals = text(&removal.lock().totals);
        let saved = {
            let mut index = library.index.lock().expect("library index lock");
            if let Ok(totals) = totals
                && let Err(error) = index.set_removal_totals(&totals)
            {
                log::warn!("could not save the removal's progress: {error}");
            }
            index.saved_removal()
        };
        let waiting = saved
            .ok()
            .flatten()
            .and_then(|saved| read(saved).ok())
            .map(|(_, waiting, _)| waiting);
        removal.lock().waiting = waiting.unwrap_or_default();
    } else {
        clear(library);
    }
    drop(names);
    {
        let mut progress = removal.lock();
        progress.status = ended;
        progress.paused = false;
        progress.now.clear();
        progress.took = progress
            .started
            .map_or(0, |started| started.elapsed().as_millis() as u64);
    }
    tell(true);
}

fn tell(app: &AppHandle) {
    if let Err(error) = app.emit(CHANGED, ()) {
        log::warn!("could not report the removal: {error}");
    }
}

/// Gives names back where it can, and keeps count for the interrupted screen.
pub fn restore_names(app: &AppHandle, library: &Library) {
    if library.removal.is_running() {
        return;
    }
    let settled = names::restore(library, &is_connected);
    let changed = {
        let mut progress = library.removal.lock();
        let changed = settled.restored > 0 || progress.renamed != settled.waiting;
        progress.restored += settled.restored;
        progress.renamed = settled.waiting;
        changed
    };
    if changed {
        tell(app);
    }
}

fn spawn(app: AppHandle, library: Arc<Library>, jobs: Vec<Job>, resumed: bool) {
    std::thread::spawn(move || {
        let report = || tell(&app);
        let system = System {
            bin: &recycle::recycle,
            reach: &reach_now,
            connected: &|unit| is_connected(unit.path(), &unit.volume),
        };
        carry_out(&library, jobs, &system, resumed, &report);
        if library.removal.lock().quit {
            app.exit(0);
            return;
        }
        if library.removal.is_interrupted() {
            restore_names(&app, &library);
        }
        if let Err(error) = app.emit(SOURCES_EVENT, ()) {
            log::warn!("could not report the library change: {error}");
        }
    });
}

/// Closing the window while a removal runs asks the user first. Returns true
/// if the window must stay for now.
pub fn holds_the_window(app: &AppHandle) -> bool {
    let running = app
        .try_state::<Arc<Library>>()
        .is_some_and(|library| library.removal.is_running());
    if running && let Err(error) = app.emit("removal://close-asked", ()) {
        log::warn!("could not ask about closing: {error}");
        return false;
    }
    running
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
    Ok(wanted(check, &settings, &reach_now))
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
    begin(&library, &wanted)?;
    // The viewer may be showing a copy that is about to go.
    *library.opened.lock().expect("opened item lock") = None;
    spawn(app, library.inner().clone(), wanted.jobs, false);
    Ok(())
}

/// Claims the removal and saves its list.
fn begin(library: &Library, wanted: &Wanted) -> Result<(), String> {
    let extra_kept = wanted.extra_kept;
    library.removal.begin(|progress| {
        let restored = progress.restored;
        let renamed = progress.renamed;
        *progress = Progress {
            restored,
            renamed,
            ..Progress::default()
        };
        progress.totals.extra_kept = extra_kept;
        progress.expect(&wanted.jobs);
    })?;
    // Nothing is removed unless it could be resumed or accounted for.
    save(library, &wanted.jobs).inspect_err(|_| {
        library.removal.lock().status = Status::Idle;
    })
}

/// Takes skipped copies out of the report to try them again.
fn take_skipped(library: &Library, ids: Option<Vec<u64>>) -> Result<Vec<Job>, String> {
    refuse_while_checking(library)?;
    let mut progress = library.removal.lock();
    if matches!(progress.status, Status::Removing | Status::Interrupted) {
        return Err("A removal is not finished.".into());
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
    let ended = library.removal.lock().status;
    library.removal.begin(|progress| progress.expect(&jobs))?;
    if let Err(error) = save(library, &jobs) {
        let mut progress = library.removal.lock();
        progress.status = ended;
        // They are still skipped copies.
        for job in &jobs {
            for target in &job.remove {
                let skipped = Skipped::new(job, target, error.clone());
                progress.skipped.push(skipped);
            }
        }
        return Err(error);
    }
    Ok(jobs)
}

/// Takes up what an interrupted removal had not reached.
fn take_waiting(library: &Library) -> Result<Vec<Job>, String> {
    refuse_while_checking(library)?;
    let mut progress = library.removal.lock();
    if progress.status != Status::Interrupted {
        return Err("There is no interrupted removal.".into());
    }
    progress.totals.lost = None;
    progress.run();
    Ok(std::mem::take(&mut progress.waiting))
}

/// Ends an interrupted removal: nothing more is removed.
fn end(library: &Library) -> Result<(), String> {
    let mut progress = library.removal.lock();
    if progress.status != Status::Interrupted {
        return Err("There is no interrupted removal.".into());
    }
    progress.not_reached = targets(&progress.waiting).count() as u64;
    progress.waiting.clear();
    progress.status = Status::Stopped;
    progress.took = 0;
    drop(progress);
    clear(library);
    Ok(())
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
    spawn(app, library.inner().clone(), jobs, false);
    Ok(())
}

#[tauri::command]
pub async fn removal_resume(
    app: AppHandle,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    // Files left under other names must be back before they are looked at.
    restore_names(&app, &library);
    let jobs = take_waiting(&library)?;
    *library.opened.lock().expect("opened item lock") = None;
    spawn(app, library.inner().clone(), jobs, true);
    Ok(())
}

#[tauri::command]
pub async fn removal_end(library: State<'_, Arc<Library>>) -> Result<(), String> {
    end(&library)
}

/// Closes MStudio, after the copy being removed.
#[tauri::command]
pub async fn removal_quit(app: AppHandle, library: State<'_, Arc<Library>>) -> Result<(), String> {
    let running = {
        let mut progress = library.removal.lock();
        let running = progress.status == Status::Removing;
        if running {
            progress.quit = true;
            progress.stop = true;
        }
        running
    };
    if running {
        library.removal.changed.notify_all();
    } else {
        app.exit(0);
    }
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
    if !matches!(progress.status, Status::Removing | Status::Interrupted) {
        *progress = Progress {
            restored: progress.restored,
            renamed: progress.renamed,
            ..Progress::default()
        };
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
    recycled: u64,
    recycled_files: u64,
    recycled_bytes: u64,
    deleted: u64,
    deleted_files: u64,
    deleted_bytes: u64,
    extra_kept: u64,
    skipped_count: u64,
    /// The first of them; all are counted and can be retried together.
    skipped: Vec<SkippedView>,
    recent: Vec<Entry>,
    /// The drive or share that stopped answering, while interrupted.
    lost: Option<String>,
    /// While interrupted: what resuming would still do.
    still: Option<Still>,
    not_reached: u64,
    /// Files that got their names back, and those that still wait for them.
    restored: u64,
    renamed: u64,
    error: Option<String>,
    /// Milliseconds.
    elapsed: u64,
}

#[derive(Serialize)]
pub struct Still {
    copies: u64,
    recycle: Tally,
    removable: Tally,
    network: Tally,
}

/// Only this many skipped copies are listed.
const LISTED_SKIPS: usize = 200;

#[tauri::command]
pub async fn removal_view(library: State<'_, Arc<Library>>) -> Result<View, String> {
    let progress = library.removal.lock();
    let totals = &progress.totals;
    let still = (progress.status == Status::Interrupted).then(|| {
        let preview = preview_of(&Wanted {
            jobs: progress.waiting.clone(),
            ..Wanted::default()
        });
        Still {
            copies: preview.copies,
            recycle: preview.recycle,
            removable: preview.removable,
            network: preview.network,
        }
    });
    Ok(View {
        status: progress.status,
        paused: progress.paused,
        checking: progress.checking,
        now: progress.now.clone(),
        done: totals.done,
        total: totals.total,
        done_bytes: totals.done_bytes,
        total_bytes: totals.total_bytes,
        recycled: totals.recycled,
        recycled_files: totals.recycled_files,
        recycled_bytes: totals.recycled_bytes,
        deleted: totals.deleted,
        deleted_files: totals.deleted_files,
        deleted_bytes: totals.deleted_bytes,
        extra_kept: totals.extra_kept,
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
        recent: totals.recent.iter().cloned().collect(),
        lost: totals.lost.clone(),
        still,
        not_reached: progress.not_reached,
        restored: progress.restored,
        renamed: progress.renamed,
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