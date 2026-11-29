//! The Duplicates and Migration checks. Both compare the chosen sources with
//! each other; a migration also compares them with its destination and reports
//! what a move would do. Checks only read. Only `removal` moves copies, to the
//! Recycle Bin.

mod files;
mod live;
mod matching;
mod plan;
pub mod removal;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use super::db::{Index, Source};
use super::{Library, drives, find_locations, shell, smb};
use live::{Live, Outcome};
use matching::{Hash, Signature};
use plan::{Check, Found, Part, Plan, Settings, Unit};

/// The stage whose progress is counted in bytes rather than files.
const FULL_STAGE: &str = "Checking matches completely";
const CHANGED: &str = "migrate://changed";
/// The interface is not told of progress more often than this.
const REPORT_EVERY: Duration = Duration::from_secs(1);

/// Its own threads, as a paused check waits on them. A few reads at once hide a
/// network's delay without making a hard disk jump about.
static READERS: LazyLock<ThreadPool> = LazyLock::new(|| {
    ThreadPoolBuilder::new()
        .num_threads(4)
        .thread_name(|index| format!("compare-{index}"))
        .build()
        .expect("comparison threads")
});

/// The two uses of a check. Each keeps its own choices and results.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flow {
    /// Copies among the chosen sources, which stay where they are.
    Duplicates,
    /// A move of the chosen sources into one destination.
    Migration,
}

impl Flow {
    /// The name of its saved choices.
    fn setting(self) -> &'static str {
        match self {
            Self::Duplicates => "duplicates",
            Self::Migration => "migration",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Duplicates => Self::Migration,
            Self::Migration => Self::Duplicates,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    #[default]
    Idle,
    Checking,
    Done,
    Stopped,
    Failed,
}

#[derive(Default)]
struct Progress {
    /// Changes to stop the check that is running.
    run: u64,
    status: Status,
    paused: bool,
    stage: &'static str,
    done: u64,
    total: u64,
    error: Option<String>,
    /// Present once there are results worth showing.
    check: Option<Check>,
    started: Option<Instant>,
    live: Live,
}

#[derive(Default)]
pub struct Migration {
    progress: Mutex<Progress>,
    /// Signalled when a check is resumed or stopped.
    changed: Condvar,
}

impl Migration {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().expect("migration lock")
    }

    /// Stops any check and forgets its results, which no longer apply.
    pub fn reset(&self) {
        let mut progress = self.lock();
        let run = progress.run + 1;
        *progress = Progress {
            run,
            ..Progress::default()
        };
        self.changed.notify_all();
    }
}

/// One run of a check.
struct Run<'a> {
    library: &'a Library,
    flow: Flow,
    number: u64,
    report: &'a (dyn Fn() + Sync),
    reported: Mutex<Instant>,
}

impl Run<'_> {
    fn state(&self) -> &Migration {
        self.library.check_of(self.flow)
    }

    /// Counts work done, waits while paused, and returns false once stopped.
    fn proceed(&self, done: u64) -> bool {
        let migration = self.state();
        let mut progress = migration.lock();
        if progress.run == self.number {
            progress.done += done;
        }
        let progress = migration
            .changed
            .wait_while(progress, |progress| {
                progress.paused && progress.run == self.number
            })
            .expect("migration lock");
        let going = progress.run == self.number;
        drop(progress);
        let mut reported = self.reported.lock().expect("report time lock");
        if reported.elapsed() >= REPORT_EVERY {
            *reported = Instant::now();
            (self.report)();
        }
        going
    }

    /// Changes what is shown as being worked on. It is sent with the next
    /// report.
    fn note(&self, change: impl FnOnce(&mut Live)) {
        let mut progress = self.state().lock();
        if progress.run == self.number {
            change(&mut progress.live);
        }
    }

    /// Changes the progress of this run, unless it has been stopped.
    fn update(&self, change: impl FnOnce(&mut Progress)) -> bool {
        let mut progress = self.state().lock();
        let going = progress.run == self.number;
        if going {
            change(&mut progress);
        }
        drop(progress);
        (self.report)();
        going
    }

    fn stage(&self, stage: &'static str, total: u64) -> bool {
        self.update(|progress| {
            progress.stage = stage;
            progress.done = 0;
            progress.total = total;
            progress.live.reading.clear();
        })
    }
}

fn load_settings(index: &Index, flow: Flow) -> Settings {
    index
        .setting(flow.setting())
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_settings(index: &Index, flow: Flow, settings: &Settings) -> Result<(), String> {
    let text = serde_json::to_string(settings).map_err(|error| error.to_string())?;
    index
        .set_setting(flow.setting(), &text)
        .map_err(|error| error.to_string())
}

/// The saved destination folder.
pub(super) fn destination_of(index: &Index) -> Option<PathBuf> {
    load_settings(index, Flow::Migration).destination
}

/// True if `path` is the folder or inside it, in any letter case.
fn is_within(folder: &Path, path: &Path) -> bool {
    let mut parts = path.components();
    folder.components().all(|wanted| {
        parts.next().is_some_and(|part| {
            part.as_os_str().to_string_lossy().to_lowercase()
                == wanted.as_os_str().to_string_lossy().to_lowercase()
        })
    })
}

/// This computer, then USB drives and cards, then the network.
fn kind_of(source: &Source) -> u8 {
    if smb::host_of(&source.path).is_some() {
        2
    } else {
        u8::from(drives::can_disconnect(&source.path))
    }
}

/// The sources in the user's order. Ones not yet placed follow in the usual one.
fn ordered(mut sources: Vec<Source>, order: &[i64]) -> Vec<Source> {
    sources.sort_by_cached_key(|source| {
        let place = order.iter().position(|id| *id == source.id);
        (place.unwrap_or(usize::MAX), kind_of(source), source.id)
    });
    sources
}

/// The chosen sources' items. Anything inside a destination is left to it.
fn source_units(
    index: &Index,
    sources: &[Source],
    offline: &HashSet<i64>,
    destination: Option<&Path>,
) -> rusqlite::Result<Vec<Unit>> {
    let roots: HashMap<i64, &Source> = sources.iter().map(|s| (s.id, s)).collect();
    let mut units: Vec<Unit> = Vec::new();
    let mut last = None;
    let mut skipping = false;
    for row in index.library_parts()? {
        let Some(source) = roots.get(&row.source) else {
            continue;
        };
        let part = Part {
            path: row.path,
            size: row.size.max(0) as u64,
            modified: row.modified,
            cloud: row.cloud,
        };
        if last != Some(row.item) {
            last = Some(row.item);
            skipping = destination.is_some_and(|folder| is_within(folder, &part.path));
            if !skipping {
                units.push(Unit {
                    parts: vec![part],
                    stream: row.stream,
                    name: row.name,
                    source: Some(source.id),
                    root: PathBuf::from(&source.path),
                    volume: row.volume,
                    online: !offline.contains(&source.id),
                    item: Some(row.item),
                });
            }
        } else if !skipping && let Some(unit) = units.last_mut() {
            unit.parts.push(part);
        }
    }
    Ok(units)
}

fn destination_units(walk: &files::Walk, destination: &Path, volume: &str) -> Vec<Unit> {
    files::items(&walk.media)
        .into_iter()
        .map(|(stream, members)| {
            let parts: Vec<Part> = members
                .iter()
                .map(|&at| {
                    let file = &walk.media[at];
                    Part {
                        path: file.path.clone(),
                        size: file.size,
                        modified: file.modified,
                        cloud: file.cloud,
                    }
                })
                .collect();
            let name = parts[0]
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            Unit {
                parts,
                stream,
                name,
                source: None,
                root: destination.to_path_buf(),
                volume: volume.to_string(),
                online: true,
                item: None,
            }
        })
        .collect()
}

/// A file's fingerprints, and whether an earlier check already knew them.
type Sampled = Result<((Hash, Option<Hash>), bool), Outcome>;

/// One file's sample and, if known, full fingerprint: from an earlier check
/// while the file is unchanged, otherwise by reading it.
fn sample_part(run: &Run, unit: &Unit, part: &Part, id: u64) -> Sampled {
    // Reading an online-only file would download it.
    if part.cloud {
        return Err(Outcome::Online);
    }
    if unit.online && !files::is_unchanged(&part.path, part.size, part.modified) {
        return Err(Outcome::Unreadable);
    }
    let path = part.path.to_string_lossy();
    let saved = run.library.index.lock().expect("library index lock").print(
        &unit.volume,
        &path,
        part.size,
        part.modified,
    );
    if let Ok(Some(saved)) = saved {
        return Ok((saved, true));
    }
    // An offline copy can only be known from an earlier check.
    if !unit.online {
        return Err(Outcome::Offline);
    }
    run.note(|live| live.begin(id, unit, part));
    run.proceed(0);
    let found = files::sample(&part.path, part.size);
    run.note(|live| {
        if found.is_ok() {
            live.advance(id, files::sample_length(part.size));
        }
        live.end(id);
    });
    let found = found.map_err(|_| Outcome::Unreadable)?;
    save_print(run, unit, part, found);
    Ok((found, false))
}

/// A number for one file of one unit.
fn read_id(unit: usize, part: usize) -> u64 {
    ((unit as u64) << 24) | part as u64
}

fn save_print(run: &Run, unit: &Unit, part: &Part, found: (Hash, Option<Hash>)) {
    let result = run
        .library
        .index
        .lock()
        .expect("library index lock")
        .save_print(
            &unit.volume,
            &part.path.to_string_lossy(),
            part.size,
            part.modified,
            found,
        );
    if let Err(error) = result {
        log::warn!("could not save a fingerprint: {error}");
    }
}

fn sizes(unit: &Unit) -> Vec<u64> {
    unit.parts.iter().map(|part| part.size).collect()
}

type Prints = Vec<(Hash, Option<Hash>)>;

fn sample_signature(unit: &Unit, prints: &Prints) -> Signature {
    let samples: Vec<Hash> = prints.iter().map(|print| print.0).collect();
    matching::signature(&sizes(unit), &samples)
}

/// Sets aside addresses of a file already in a group, and marks pairs that may
/// be one file reached two ways.
fn tell_files_apart(check: &mut Check, groups: &mut [Vec<usize>]) {
    let mut resolved: HashMap<String, Vec<std::net::IpAddr>> = HashMap::new();
    let this_computer = std::env::var("COMPUTERNAME")
        .unwrap_or_default()
        .to_lowercase();
    for members in groups {
        // The destination's address of a file is the one that is kept.
        members.sort_by_key(|&at| (check.units[at].source.is_some(), at));
        let mut seen: HashMap<(u64, [u8; 16]), usize> = HashMap::new();
        members.retain(|&at| {
            let unit = &check.units[at];
            let Some(id) = unit.online.then(|| files::identity(unit.path())).flatten() else {
                return true;
            };
            let Some(&first) = seen.get(&id) else {
                seen.insert(id, at);
                return true;
            };
            let address = unit.path().to_string_lossy().into_owned();
            check.also.entry(first).or_default().push(address);
            check.aliases.insert(at);
            false
        });

        // Two addresses on one server that Windows could not match.
        let mut addresses = |host: &str| {
            let local = host == this_computer || host == "localhost" || host.starts_with("127.");
            if local {
                return vec![std::net::Ipv4Addr::LOCALHOST.into()];
            }
            resolved
                .entry(host.to_string())
                .or_insert_with(|| files::addresses(host))
                .clone()
        };
        for (position, &first) in members.iter().enumerate() {
            for &second in &members[position + 1..] {
                let (a, b) = (&check.units[first], &check.units[second]);
                if a.path().file_name() != b.path().file_name()
                    || a.parts[0].modified != b.parts[0].modified
                {
                    continue;
                }
                let doubtful = match (files::server_of(a.path()), files::server_of(b.path())) {
                    (Some(x), Some(y)) => {
                        x != y && {
                            let others = addresses(&y.host);
                            x.host == y.host
                                || addresses(&x.host).iter().any(|ip| others.contains(ip))
                        }
                    }
                    // A drive here, and a share of this computer.
                    (Some(x), None) | (None, Some(x)) => {
                        addresses(&x.host).iter().any(std::net::IpAddr::is_loopback)
                    }
                    (None, None) => false,
                };
                if doubtful {
                    check.doubtful.extend([first, second]);
                }
            }
        }
    }
}

/// Bytes a group would save if it is confirmed.
fn saving(check: &Check, members: &[usize]) -> u64 {
    members
        .first()
        .map_or(0, |&at| check.units[at].size() * (members.len() as u64 - 1))
}

/// Compares every unit. Results appear as "likely" once samples match, and
/// become confirmed one group at a time.
fn compare(run: &Run, mut check: Check) -> bool {
    let mut candidates = matching::by_size_of(&check.units);
    let wanted: Vec<(usize, usize)> = candidates
        .iter()
        .enumerate()
        .flat_map(|(size, members)| members.iter().map(move |&at| (size, at)))
        .collect();
    let files: usize = wanted
        .iter()
        .map(|&(_, at)| check.units[at].parts.len())
        .sum();
    run.note(|live| live.shared = wanted.len() as u64);
    if !run.stage("Comparing samples", files as u64) {
        return false;
    }
    // How many items have each sample so far, to count matches as they appear.
    let seen: Mutex<HashMap<(usize, Signature), u64>> = Mutex::default();
    let sampled: Vec<(usize, Option<Prints>)> = READERS.install(|| {
        wanted
            .par_iter()
            .map(|&(size, at)| {
                let unit = &check.units[at];
                let mut prints = Prints::new();
                let mut skipped = None;
                let mut remembered = true;
                for (position, part) in unit.parts.iter().enumerate() {
                    if !run.proceed(0) {
                        return (at, None);
                    }
                    match sample_part(run, unit, part, read_id(at, position)) {
                        Ok((found, known)) => {
                            prints.push(found);
                            remembered &= known;
                        }
                        Err(outcome) => skipped = Some(outcome),
                    }
                    run.proceed(1);
                }
                if let Some(outcome) = skipped {
                    run.note(|live| live.compared(unit, outcome));
                    return (at, None);
                }
                let alike = {
                    let mut seen = seen.lock().expect("sample counts lock");
                    let count = seen
                        .entry((size, sample_signature(unit, &prints)))
                        .or_default();
                    *count += 1;
                    *count
                };
                run.note(|live| {
                    // The second of a kind makes the first a match too.
                    live.matched += match alike {
                        1 => 0,
                        2 => 2,
                        _ => 1,
                    };
                    let outcome = if alike > 1 {
                        Outcome::Match
                    } else if remembered {
                        Outcome::Remembered
                    } else {
                        Outcome::Single
                    };
                    live.compared(unit, outcome);
                });
                (at, Some(prints))
            })
            .collect()
    });
    if !run.proceed(0) {
        return false;
    }
    let mut prints: HashMap<usize, Prints> = HashMap::new();
    for (at, found) in sampled {
        match found {
            Some(found) => {
                prints.insert(at, found);
            }
            None => {
                check.unchecked.insert(at);
            }
        }
    }

    let mut likely: Vec<Vec<usize>> = candidates
        .drain(..)
        .flat_map(|members| {
            matching::split(&members, |at| {
                prints
                    .get(&at)
                    .map(|found| sample_signature(&check.units[at], found))
            })
        })
        .map(|(_, members)| members)
        .collect();
    tell_files_apart(&mut check, &mut likely);
    likely.retain(|members| members.len() > 1);
    likely.sort_by_key(|members| std::cmp::Reverse(saving(&check, members)));

    let mut unread = 0;
    for &at in likely.iter().flatten() {
        let parts = &check.units[at].parts;
        for (part, found) in parts.iter().zip(&prints[&at]) {
            if found.1.is_none() && check.units[at].online {
                unread += part.size;
            }
        }
    }
    check.found = likely
        .iter()
        .map(|members| {
            let unit = &check.units[members[0]];
            let signature = sample_signature(unit, &prints[&members[0]]);
            Found {
                name: format!("likely-{}", matching::name_of(unit.stream, &signature)),
                confirmed: false,
                units: members.clone(),
            }
        })
        .collect();
    let pending: Vec<(String, Vec<usize>)> = check
        .found
        .iter()
        .map(|found| (found.name.clone(), found.units.clone()))
        .collect();
    run.note(|live| {
        live.groups = pending.len() as u64;
        // Now without second addresses of one file.
        live.matched = pending.iter().map(|(_, units)| units.len() as u64).sum();
    });
    if !run.update(|progress| progress.check = Some(check)) {
        return false;
    }
    if !run.stage(FULL_STAGE, unread) {
        return false;
    }

    for (name, members) in pending {
        // A copy of the units, so the results can be shown while files are read.
        let units: Vec<(usize, Unit)> = {
            let progress = run.state().lock();
            let Some(check) = &progress.check else {
                return false;
            };
            members
                .iter()
                .map(|&at| (at, check.units[at].clone()))
                .collect()
        };
        let sources: Vec<Option<i64>> = units.iter().map(|(_, unit)| unit.source).collect();
        run.note(|live| live.group_sources = sources);
        let whole: HashMap<usize, Option<Vec<Hash>>> = READERS.install(|| {
            units
                .par_iter()
                .map(|(at, unit)| {
                    let hashes = unit
                        .parts
                        .iter()
                        .zip(&prints[at])
                        .enumerate()
                        .map(|(position, (part, found))| {
                            complete(run, unit, part, *found, read_id(*at, position))
                        })
                        .collect();
                    (*at, hashes)
                })
                .collect()
        });
        if !run.proceed(0) {
            return false;
        }
        let stream = units[0].1.stream;
        let confirmed = matching::split(&members, |at| {
            let unit = &units.iter().find(|(other, _)| *other == at)?.1;
            let hashes = whole.get(&at)?.as_ref()?;
            Some(matching::signature(&sizes(unit), hashes))
        });
        let going = run.update(|progress| {
            let Some(check) = &mut progress.check else {
                return;
            };
            check.unchecked.extend(
                whole
                    .iter()
                    .filter(|(_, hashes)| hashes.is_none())
                    .map(|(at, _)| *at),
            );
            let Some(position) = check.found.iter().position(|found| found.name == name) else {
                return;
            };
            let exact = confirmed.into_iter().map(|(signature, units)| Found {
                name: matching::name_of(stream, &signature),
                confirmed: true,
                units,
            });
            check.found.splice(position..=position, exact);
            progress.live.groups_done += 1;
        });
        if !going {
            return false;
        }
    }
    true
}

/// A file's full fingerprint.
fn complete(
    run: &Run,
    unit: &Unit,
    part: &Part,
    found: (Hash, Option<Hash>),
    id: u64,
) -> Option<Hash> {
    if let Some(whole) = found.1 {
        return Some(whole);
    }
    if !unit.online {
        return None;
    }
    run.note(|live| live.begin(id, unit, part));
    let whole = files::full(&part.path, part.size, &|read| {
        run.note(|live| live.advance(id, read));
        run.proceed(read)
    });
    run.note(|live| live.end(id));
    let whole = whole.ok()?;
    // It must not have changed while it was read.
    if !files::is_unchanged(&part.path, part.size, part.modified) {
        return None;
    }
    save_print(run, unit, part, (found.0, Some(whole)));
    Some(whole)
}

/// The saved destination, signed in to and found where it was.
fn ready_destination(library: &Library, settings: &Settings) -> Result<PathBuf, String> {
    let Some(destination) = settings.destination.clone() else {
        return Err("Choose a destination folder first.".into());
    };
    let address = destination.to_string_lossy().into_owned();
    // No source may be on the destination's server, so it is signed in here.
    library.servers.reconnect(&library.index, &address);
    if !destination.is_dir() || drives::volume_of(&address) != settings.volume {
        let index = library.index.lock().expect("library index lock");
        if let Some(login) = library.servers.sign_in_needed(&index, &address) {
            return Err(format!(
                "Sign in to {} again: choose the destination, then Connect to a server.",
                login.host
            ));
        }
        return Err(format!(
            "{} cannot be reached. Connect it, or choose another destination.",
            destination.display()
        ));
    }
    Ok(destination)
}

/// Gathers what there is to compare, then compares it.
fn check_all(run: &Run, scanning: &HashSet<i64>) -> Result<bool, String> {
    let message = |error: rusqlite::Error| format!("Library database error: {error}");
    let (settings, sources) = {
        let index = run.library.index.lock().expect("library index lock");
        (
            load_settings(&index, run.flow),
            index.sources().map_err(message)?,
        )
    };
    let destination = match run.flow {
        Flow::Duplicates => None,
        Flow::Migration => Some(ready_destination(run.library, &settings)?),
    };
    let sources: Vec<Source> = sources
        .into_iter()
        .filter(|source| {
            !settings.excluded.contains(&source.id)
                && !destination
                    .as_deref()
                    .is_some_and(|folder| is_within(folder, Path::new(&source.path)))
        })
        .collect();
    if sources.is_empty() {
        return Err(if destination.is_some() {
            "Tick at least one source outside the destination.".into()
        } else {
            "Tick at least one source.".into()
        });
    }
    let offline = run
        .library
        .offline
        .lock()
        .expect("offline sources lock")
        .clone();
    let unfinished = sources.iter().any(|source| {
        !offline.contains(&source.id) && (!source.scanned || scanning.contains(&source.id))
    });
    if unfinished {
        return Err("A chosen source has not finished scanning. Wait, then check again.".into());
    }
    let units = {
        let index = run.library.index.lock().expect("library index lock");
        source_units(&index, &sources, &offline, destination.as_deref()).map_err(message)?
    };
    run.note(|live| {
        live.items = units.len() as u64;
        live.sources = sources.len() as u64;
    });
    let mut check = Check {
        units,
        ..Check::default()
    };

    if let Some(destination) = destination {
        if !run.stage("Reading the destination", 0) {
            return Ok(false);
        }
        let walk = files::walk(&destination, &|done| run.proceed(done))?;
        if !run.proceed(0) {
            return Ok(false);
        }
        check.free = files::free_space(&destination);
        check
            .units
            .extend(destination_units(&walk, &destination, &settings.volume));
        check.taken = walk.taken;
    }
    Ok(compare(run, check))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupSource {
    id: i64,
    included: bool,
    inside_destination: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    destination: Option<String>,
    /// In the user's order of preference.
    sources: Vec<SetupSource>,
}

#[tauri::command]
pub async fn migrate_setup(flow: Flow, library: State<'_, Arc<Library>>) -> Result<Setup, String> {
    let index = library.index.lock().expect("library index lock");
    let settings = load_settings(&index, flow);
    let sources = index.sources().map_err(|error| error.to_string())?;
    let sources = ordered(sources, &settings.order)
        .into_iter()
        .map(|source| SetupSource {
            id: source.id,
            included: !settings.excluded.contains(&source.id),
            inside_destination: settings
                .destination
                .as_deref()
                .is_some_and(|folder| is_within(folder, Path::new(&source.path))),
        })
        .collect();
    Ok(Setup {
        destination: settings
            .destination
            .map(|folder| folder.to_string_lossy().into_owned()),
        sources,
    })
}

/// Changes the saved choices.
fn change_settings(
    library: &Library,
    flow: Flow,
    change: impl FnOnce(&mut Settings),
) -> Result<(), String> {
    let index = library.index.lock().expect("library index lock");
    let mut settings = load_settings(&index, flow);
    change(&mut settings);
    save_settings(&index, flow, &settings)
}

/// Saves the destination. Returns true if it is a different one.
fn set_destination(library: &Library, folder: PathBuf, volume: String) -> Result<bool, String> {
    let mut changed = false;
    change_settings(library, Flow::Migration, |settings| {
        changed = settings.destination.as_ref() != Some(&folder) || settings.volume != volume;
        settings.destination = Some(folder);
        settings.volume = volume;
    })?;
    Ok(changed)
}

/// Takes one of the offered locations as the destination: a drive or share
/// means its top level. The interface never names a folder itself.
#[tauri::command]
pub async fn migrate_set_destination(
    id: String,
    app: AppHandle,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    let offered = find_locations(&app, library.inner()).await?;
    let folder = offered
        .iter()
        .find(|location| location.id == id && location.available)
        .map(|location| location.target().path)
        .ok_or("This location is not available. Check that it is connected.")?;
    let volume = drives::volume_of(&folder.to_string_lossy());
    let changed = set_destination(&library, folder, volume)?;
    // Keeps the password of the destination's server.
    library.servers.remember(&library.index);
    if changed {
        library.migration.reset();
    }
    Ok(())
}

#[tauri::command]
pub async fn migrate_set_sources(
    flow: Flow,
    order: Vec<i64>,
    excluded: Vec<i64>,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    let mut changed = false;
    change_settings(&library, flow, |settings| {
        let excluded: HashSet<i64> = excluded.into_iter().collect();
        // A new order only changes the suggestions.
        changed = settings.excluded != excluded;
        settings.order = order;
        settings.excluded = excluded;
    })?;
    if changed {
        library.check_of(flow).reset();
    }
    Ok(())
}

#[tauri::command]
pub async fn migrate_start(
    flow: Flow,
    app: AppHandle,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    if library.removal.is_running() {
        return Err("A removal is running. Stop it or wait for it to finish.".into());
    }
    // Two checks at once would fight over the same disks and network.
    if library.check_of(flow.other()).lock().status == Status::Checking {
        return Err(match flow {
            Flow::Duplicates => {
                "A Migration check is running. Stop it or wait for it to finish.".into()
            }
            Flow::Migration => {
                "A Duplicates check is running. Stop it or wait for it to finish.".into()
            }
        });
    }
    let scanning: HashSet<i64> = {
        let queue = library.queue.lock().expect("scan queue lock");
        queue
            .current
            .iter()
            .chain(queue.waiting.iter())
            .copied()
            .collect()
    };
    library.check_of(flow).reset();
    let number = {
        let mut progress = library.check_of(flow).lock();
        progress.status = Status::Checking;
        progress.stage = "Getting ready";
        progress.started = Some(Instant::now());
        progress.run
    };
    let library = library.inner().clone();
    std::thread::spawn(move || {
        let report = || {
            if let Err(error) = app.emit(CHANGED, flow) {
                log::warn!("could not report the comparison: {error}");
            }
        };
        let run = Run {
            library: &library,
            flow,
            number,
            report: &report,
            reported: Mutex::new(Instant::now()),
        };
        let result = check_all(&run, &scanning);
        run.update(|progress| match result {
            Ok(true) => progress.status = Status::Done,
            Ok(false) => {}
            Err(error) => {
                progress.status = Status::Failed;
                progress.error = Some(error);
            }
        });
    });
    Ok(())
}

/// Stops the check. What it has found stays on screen, and the fingerprints are
/// saved, so checking again carries on from there.
#[tauri::command]
pub async fn migrate_stop(flow: Flow, library: State<'_, Arc<Library>>) -> Result<(), String> {
    let state = library.check_of(flow);
    let mut progress = state.lock();
    if progress.status == Status::Checking {
        progress.run += 1;
        progress.paused = false;
        progress.status = Status::Stopped;
        state.changed.notify_all();
    }
    Ok(())
}

#[tauri::command]
pub async fn migrate_pause(
    flow: Flow,
    paused: bool,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    library.check_of(flow).lock().paused = paused;
    library.check_of(flow).changed.notify_all();
    Ok(())
}

/// The saved choices, with every source placed in the order the setup shows, so
/// suggestions follow it before the user has reordered anything.
fn view_settings(library: &Library, flow: Flow) -> Result<Settings, String> {
    let index = library.index.lock().expect("library index lock");
    let mut settings = load_settings(&index, flow);
    let sources = index.sources().map_err(|error| error.to_string())?;
    settings.order = ordered(sources, &settings.order)
        .into_iter()
        .map(|source| source.id)
        .collect();
    Ok(settings)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    status: Status,
    paused: bool,
    stage: &'static str,
    done: u64,
    total: u64,
    /// True when `done` and `total` count bytes.
    bytes: bool,
    error: Option<String>,
    plan: Option<Plan>,
    /// Files reached by two addresses, counted once.
    same_file: usize,
    live: Live,
    /// Milliseconds since the check started.
    elapsed: u64,
}

/// The progress, and the results if asked for. They are large, so the interface
/// asks for them less often than for progress.
#[tauri::command]
pub async fn migrate_view(
    flow: Flow,
    with_plan: bool,
    library: State<'_, Arc<Library>>,
) -> Result<View, String> {
    let settings = view_settings(&library, flow)?;
    let progress = library.check_of(flow).lock();
    let mut plan = progress
        .check
        .as_ref()
        .filter(|_| with_plan)
        .map(|check| plan::plan(check, &settings));
    if let Some(plan) = plan.as_mut().filter(|_| flow == Flow::Duplicates) {
        mark_reach(plan);
    }
    Ok(View {
        status: progress.status,
        paused: progress.paused,
        stage: progress.stage,
        done: progress.done,
        total: progress.total,
        bytes: progress.stage == FULL_STAGE,
        error: progress.error.clone(),
        plan,
        same_file: progress
            .check
            .as_ref()
            .map_or(0, |check| check.aliases.len()),
        live: progress.live.clone(),
        elapsed: progress
            .started
            .map_or(0, |started| started.elapsed().as_millis() as u64),
    })
}

/// Says for each copy what removing it could do, asking once per drive.
fn mark_reach(plan: &mut plan::Plan) {
    let mut known = std::collections::HashMap::new();
    for copy in plan.groups.iter_mut().flat_map(|group| &mut group.copies) {
        // A drive letter is enough; each network address is told by its start.
        let start: String = copy.folder.chars().take(2).collect();
        copy.reach = *known
            .entry(start)
            .or_insert_with(|| drives::reach_of(&copy.folder));
    }
}

/// The copy's group, as every copy's key, and its path.
fn find_copy(library: &Library, flow: Flow, key: &str) -> Result<(Vec<String>, PathBuf), String> {
    let progress = library.check_of(flow).lock();
    let gone = || "This copy is no longer in the results. Check again.".to_string();
    let check = progress.check.as_ref().ok_or_else(gone)?;
    for found in &check.found {
        let keys: Vec<String> = found
            .units
            .iter()
            .map(|&at| check.units[at].key())
            .collect();
        if let Some(at) = keys.iter().position(|other| other == key) {
            let path = check.units[found.units[at]].path().to_path_buf();
            return Ok((keys, path));
        }
    }
    Err(gone())
}

/// Takes these copies, rather than the suggested ones, to the destination, and
/// forgets the choices made for `cleared`.
#[tauri::command]
pub async fn migrate_choose(
    chosen: Vec<String>,
    cleared: Vec<String>,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    choose_copies(&library, chosen, cleared)
}

fn choose_copies(
    library: &Library,
    chosen: Vec<String>,
    cleared: Vec<String>,
) -> Result<(), String> {
    let picks = chosen.into_iter().map(|key| vec![key]).collect();
    let changes = with_groups(library, Flow::Migration, picks)?;
    change_settings(library, Flow::Migration, |settings| {
        for key in &cleared {
            settings.chosen.remove(key);
        }
        for (group, taken) in changes {
            for key in &group {
                settings.chosen.remove(key);
            }
            settings.chosen.extend(taken);
        }
    })
}

/// Leaves this copy's original where it is when the others are moved.
#[tauri::command]
pub async fn migrate_keep(
    key: String,
    kept: bool,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    find_copy(&library, Flow::Migration, &key)?;
    change_settings(&library, Flow::Migration, |settings| {
        if kept {
            settings.kept.insert(key);
        } else {
            settings.kept.remove(&key);
        }
    })
}

/// Saves which copies Duplicates keeps: for each group given, its kept copies.
/// A group whose copies were never given keeps the suggested one.
#[tauri::command]
pub async fn duplicates_keep(
    groups: Vec<Vec<String>>,
    cleared: Vec<String>,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    keep_copies(&library, groups, cleared)
}

/// Saves each group's kept copies, and forgets what was ticked for `cleared`.
fn keep_copies(
    library: &Library,
    groups: Vec<Vec<String>>,
    cleared: Vec<String>,
) -> Result<(), String> {
    let changes = with_groups(library, Flow::Duplicates, groups)?;
    change_settings(library, Flow::Duplicates, |settings| {
        for key in &cleared {
            settings.kept.remove(key);
        }
        for (group, kept) in changes {
            for key in &group {
                settings.kept.remove(key);
            }
            settings.kept.extend(kept);
        }
    })
}

/// The keys of a whole group, and those picked from it.
type Picked = (Vec<String>, Vec<String>);

/// Pairs each pick of copies with its group, which must hold all of them. Many
/// can come at once, so their keys are looked up from one table.
fn with_groups(
    library: &Library,
    flow: Flow,
    picks: Vec<Vec<String>>,
) -> Result<Vec<Picked>, String> {
    let progress = library.check_of(flow).lock();
    let gone = || "This copy is no longer in the results. Check again.".to_string();
    let check = progress.check.as_ref().ok_or_else(gone)?;
    let keys: Vec<Vec<String>> = check
        .found
        .iter()
        .map(|found| {
            found
                .units
                .iter()
                .map(|&at| check.units[at].key())
                .collect()
        })
        .collect();
    let at: HashMap<&str, usize> = keys
        .iter()
        .enumerate()
        .flat_map(|(group, keys)| keys.iter().map(move |key| (key.as_str(), group)))
        .collect();
    let mut found = Vec::new();
    for picked in picks {
        let Some(first) = picked.first() else {
            return Err("At least one copy of each group is kept.".into());
        };
        let group = &keys[*at.get(first.as_str()).ok_or_else(gone)?];
        if !picked.iter().all(|key| group.contains(key)) {
            return Err("These copies are not in one group. Check again.".into());
        }
        found.push((group.clone(), picked));
    }
    Ok(found)
}

/// Opens File Explorer with the copy selected.
#[tauri::command]
pub async fn migrate_reveal(
    flow: Flow,
    key: String,
    library: State<'_, Arc<Library>>,
) -> Result<(), String> {
    let (_, path) = find_copy(&library, flow, &key)?;
    tauri::async_runtime::spawn_blocking(move || shell::reveal(&path))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests;