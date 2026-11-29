//! What a migration would do, worked out from a check's results and the user's
//! choices. Nothing here touches a file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::drives::Reach;

/// What the user has chosen. Saved between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub destination: Option<PathBuf>,
    pub volume: String,
    /// Source ids, the most preferred first.
    pub order: Vec<i64>,
    /// Source ids left out of the migration.
    pub excluded: HashSet<i64>,
    /// Copies to take instead of their group's suggested one.
    pub chosen: HashSet<String>,
    /// Copies whose originals stay where they are.
    pub kept: HashSet<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
    pub cloud: bool,
}

/// One item: a file, or all of a stream's files.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    /// Its own file first.
    pub parts: Vec<Part>,
    pub stream: bool,
    pub name: String,
    /// The source it is on, or None for the destination.
    pub source: Option<i64>,
    /// The top folder of its source or of the destination.
    pub root: PathBuf,
    /// The drive its files are on.
    pub volume: String,
    pub online: bool,
    /// Its id in the library, for its thumbnail.
    pub item: Option<i64>,
}

impl Unit {
    pub fn size(&self) -> u64 {
        self.parts.iter().map(|part| part.size).sum()
    }

    pub fn path(&self) -> &Path {
        &self.parts[0].path
    }

    pub fn key(&self) -> String {
        format!("{}|{}", self.volume, self.path().to_string_lossy())
    }
}

/// Items with the same contents.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    /// False while only samples have been compared.
    pub confirmed: bool,
    pub units: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Check {
    pub units: Vec<Unit>,
    pub found: Vec<Found>,
    /// Other addresses of the same file, which are not copies.
    pub also: HashMap<usize, Vec<String>>,
    /// Units that are another address of a unit above.
    pub aliases: HashSet<usize>,
    /// Pairs that may be one file seen two ways.
    pub doubtful: HashSet<usize>,
    /// Units that might match something but could not be read.
    pub unchecked: HashSet<usize>,
    /// Names in use in the destination.
    pub taken: HashSet<String>,
    pub free: Option<u64>,
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Amount {
    pub count: u64,
    pub bytes: u64,
}

impl Amount {
    fn add(&mut self, unit: &Unit) {
        self.count += 1;
        self.bytes += unit.size();
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// Items on the chosen sources.
    pub items: Amount,
    pub to_copy: Amount,
    /// Items whose contents the destination already has.
    pub already: Amount,
    /// Copies that need not be sent.
    pub avoided: Amount,
    pub kept: Amount,
    pub free: Option<u64>,
    pub confirmed: u64,
    pub likely: u64,
    pub unchecked: u64,
    pub doubtful: u64,
    pub offline: u64,
    pub renamed: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyView {
    pub key: String,
    pub name: String,
    pub folder: String,
    pub source: Option<i64>,
    pub online: bool,
    pub modified: i64,
    pub item: Option<i64>,
    /// The copy that would be sent to the destination.
    pub chosen: bool,
    pub suggested: bool,
    pub kept: bool,
    pub also: Vec<String>,
    pub doubtful: bool,
    /// What put the suggested copy first.
    pub reason: Option<&'static str>,
    /// What removing it could do. Filled in where it is shown.
    pub reach: Reach,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupView {
    pub key: String,
    pub confirmed: bool,
    pub name: String,
    pub stream: bool,
    /// One copy's size.
    pub size: u64,
    pub files: usize,
    /// Bytes that need not be sent.
    pub saves: u64,
    pub in_destination: bool,
    pub copies: Vec<CopyView>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Plan {
    pub summary: Summary,
    pub groups: Vec<GroupView>,
    pub renames: Vec<Rename>,
}

/// Only this many renamed items are listed; all are counted.
const LISTED_RENAMES: usize = 500;

/// True for names such as "a (1)", "a - Copy" and "Copy of a".
fn is_copy_name(path: &Path) -> bool {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let numbered = stem.strip_suffix(')').and_then(|rest| {
        let (_, number) = rest.rsplit_once(" (")?;
        number.parse::<u16>().ok()
    });
    numbered.is_some() || stem.starts_with("copy of ") || {
        let mut words = stem.split([' ', '-', '_', '(', ')']);
        words.any(|word| word == "copy")
    }
}

/// Lower is preferred: location rank, then cleanest name, then oldest date.
fn preference<'a>(
    unit: &'a Unit,
    rank: &HashMap<i64, usize>,
) -> (bool, usize, bool, usize, i64, &'a Path) {
    let place = unit
        .source
        .and_then(|source| rank.get(&source).copied())
        .unwrap_or(usize::MAX);
    let length = unit.path().file_name().map_or(0, |name| name.len());
    (
        // A copy that can be read now comes before one that cannot.
        !unit.online,
        place,
        is_copy_name(unit.path()),
        length,
        unit.parts[0].modified,
        unit.path(),
    )
}

/// The first rule on which the best copy beats the next one.
fn reason(best: &Unit, next: &Unit, rank: &HashMap<i64, usize>) -> &'static str {
    let (a, b) = (preference(best, rank), preference(next, rank));
    if a.0 != b.0 {
        "the one online now"
    } else if a.1 != b.1 {
        "first source"
    } else if a.2 != b.2 {
        "clearest name"
    } else if a.3 != b.3 {
        "shortest name"
    } else if a.4 != b.4 {
        "oldest"
    } else {
        "first by folder"
    }
}

/// `name (2)`, before the extension of a file.
fn numbered(name: &str, number: u32, is_folder: bool) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !is_folder && !stem.is_empty() => {
            format!("{stem} ({number}).{extension}")
        }
        _ => format!("{name} ({number})"),
    }
}

fn relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(path)
}

/// A path as Windows compares it: one kind of separator, one letter case.
fn lower(path: &Path) -> String {
    let path: PathBuf = path.components().collect();
    path.to_string_lossy().to_lowercase()
}

/// Where an item would go in the destination, keeping folders that sources
/// share merged. Returns its path there before and after any numbering, and
/// claims every name it uses.
fn place(unit: &Unit, taken: &mut HashSet<String>) -> (PathBuf, PathBuf) {
    let files: Vec<&Path> = unit
        .parts
        .iter()
        .map(|part| relative(&unit.root, &part.path))
        .collect();
    if !unit.stream {
        let wanted = files[0].to_path_buf();
        let name = wanted
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut chosen = wanted.clone();
        let mut number = 2;
        while !taken.insert(lower(&chosen)) {
            chosen = wanted.with_file_name(numbered(&name, number, false));
            number += 1;
        }
        return (wanted, chosen);
    }

    // A stream's playlists name its files, so those keep their names. Only the
    // folder around them is numbered.
    let mut folder = files[0].parent().unwrap_or(Path::new("")).to_path_buf();
    while !files.iter().all(|file| file.starts_with(&folder)) {
        folder.pop();
    }
    let own = folder.as_os_str().is_empty();
    if own {
        folder = PathBuf::from(&unit.name);
    }
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut chosen = folder.clone();
    let mut number = 2;
    loop {
        let targets: Vec<String> = files
            .iter()
            .map(|file| {
                let rest = if own {
                    *file
                } else {
                    file.strip_prefix(&folder).unwrap_or(file)
                };
                lower(&chosen.join(rest))
            })
            .collect();
        if targets.iter().all(|target| !taken.contains(target)) {
            taken.extend(targets);
            return (folder, chosen);
        }
        chosen = folder.with_file_name(numbered(&name, number, true));
        number += 1;
    }
}

pub fn plan(check: &Check, settings: &Settings) -> Plan {
    let rank: HashMap<i64, usize> = settings
        .order
        .iter()
        .enumerate()
        .map(|(at, source)| (*source, at))
        .collect();
    let mut summary = Summary {
        free: check.free,
        unchecked: check.unchecked.len() as u64,
        doubtful: check.doubtful.len() as u64,
        ..Summary::default()
    };
    let mut grouped = HashSet::new();
    let mut to_copy = Vec::new();
    let mut groups = Vec::new();

    for found in &check.found {
        let units = &found.units;
        grouped.extend(units.iter().copied());
        let in_destination = units.iter().any(|&at| check.units[at].source.is_none());
        let mut on_sources: Vec<usize> = units
            .iter()
            .copied()
            .filter(|&at| check.units[at].source.is_some())
            .collect();
        on_sources.sort_by_key(|&at| preference(&check.units[at], &rank));
        let Some(&suggested) = on_sources.first() else {
            continue;
        };
        let chosen = on_sources
            .iter()
            .copied()
            .find(|&at| settings.chosen.contains(&check.units[at].key()))
            .unwrap_or(suggested);
        if found.confirmed {
            summary.confirmed += 1;
        } else {
            summary.likely += 1;
        }
        if !in_destination {
            to_copy.push(chosen);
        }
        let unit = &check.units[suggested];
        let why = on_sources
            .get(1)
            .map(|&next| reason(unit, &check.units[next], &rank));
        let sent = usize::from(!in_destination);
        for &at in &on_sources {
            if in_destination {
                summary.already.add(&check.units[at]);
            } else if at != chosen {
                summary.avoided.add(&check.units[at]);
            }
        }
        // The destination's copy is listed first.
        let order = units
            .iter()
            .copied()
            .filter(|&at| check.units[at].source.is_none())
            .chain(on_sources.iter().copied());
        let copies = order
            .map(|at| {
                let unit = &check.units[at];
                let key = unit.key();
                CopyView {
                    name: unit.name.clone(),
                    folder: unit
                        .path()
                        .parent()
                        .map(|folder| folder.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    source: unit.source,
                    online: unit.online,
                    modified: unit.parts[0].modified,
                    item: unit.item,
                    chosen: !in_destination && at == chosen,
                    suggested: !in_destination && at == suggested,
                    kept: unit.source.is_some() && settings.kept.contains(&key),
                    also: check.also.get(&at).cloned().unwrap_or_default(),
                    doubtful: check.doubtful.contains(&at),
                    reason: why.filter(|_| !in_destination && at == suggested),
                    reach: Reach::default(),
                    key,
                }
            })
            .collect();
        groups.push(GroupView {
            key: found.name.clone(),
            confirmed: found.confirmed,
            name: unit.name.clone(),
            stream: unit.stream,
            size: unit.size(),
            files: unit.parts.len(),
            saves: unit.size() * (on_sources.len() - sent) as u64,
            in_destination,
            copies,
        });
    }
    // The groups that save the most come first.
    groups.sort_by(|a, b| (b.saves, &a.name, &a.key).cmp(&(a.saves, &b.name, &b.key)));

    for (at, unit) in check.units.iter().enumerate() {
        if unit.source.is_none() || check.aliases.contains(&at) {
            continue;
        }
        summary.items.add(unit);
        summary.offline += u64::from(!unit.online);
        if settings.kept.contains(&unit.key()) {
            summary.kept.add(unit);
        }
        if !grouped.contains(&at) {
            to_copy.push(at);
        }
    }

    to_copy.sort_by_key(|&at| preference(&check.units[at], &rank));
    let mut taken = check.taken.clone();
    let mut renames = Vec::new();
    for at in to_copy {
        let unit = &check.units[at];
        summary.to_copy.add(unit);
        let (wanted, chosen) = place(unit, &mut taken);
        if wanted != chosen {
            summary.renamed += 1;
            if renames.len() < LISTED_RENAMES {
                renames.push(Rename {
                    from: unit.path().to_string_lossy().into_owned(),
                    to: chosen.to_string_lossy().into_owned(),
                });
            }
        }
    }
    Plan {
        summary,
        groups,
        renames,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(source: Option<i64>, root: &str, path: &str, size: u64) -> Unit {
        let path = Path::new(root).join(path);
        Unit {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            parts: vec![Part {
                path,
                size,
                modified: 5,
                cloud: false,
            }],
            stream: false,
            source,
            root: PathBuf::from(root),
            volume: String::new(),
            online: true,
            item: None,
        }
    }

    fn found(units: &[usize]) -> Found {
        Found {
            name: format!("group {}", units[0]),
            confirmed: true,
            units: units.to_vec(),
        }
    }

    fn settings() -> Settings {
        Settings {
            order: vec![1, 2],
            ..Settings::default()
        }
    }

    #[test]
    fn copies_one_of_each_group_and_nothing_the_destination_has() {
        let check = Check {
            units: vec![
                unit(Some(2), "/b", "x.mp4", 100),
                unit(Some(1), "/a", "x.mp4", 100),
                unit(Some(1), "/a", "y.jpg", 10),
                unit(Some(2), "/b", "y.jpg", 10),
                unit(None, "/to", "old/y.jpg", 10),
                unit(Some(1), "/a", "only.jpg", 1),
            ],
            found: vec![found(&[2, 3, 4]), found(&[0, 1])],
            ..Check::default()
        };

        let plan = plan(&check, &settings());

        let summary = &plan.summary;
        assert_eq!(
            summary.items,
            Amount {
                count: 5,
                bytes: 221
            }
        );
        // x from the preferred source, and the file without a match.
        assert_eq!(
            summary.to_copy,
            Amount {
                count: 2,
                bytes: 101
            }
        );
        assert_eq!(
            summary.already,
            Amount {
                count: 2,
                bytes: 20
            }
        );
        assert_eq!(
            summary.avoided,
            Amount {
                count: 1,
                bytes: 100
            }
        );
        let saves: Vec<u64> = plan.groups.iter().map(|group| group.saves).collect();
        assert_eq!(saves, [100, 20]);
        let sources: Vec<_> = plan.groups[0]
            .copies
            .iter()
            .map(|copy| (copy.source, copy.chosen))
            .collect();
        assert_eq!(sources, [(Some(1), true), (Some(2), false)]);
        assert_eq!(plan.groups[1].copies[0].source, None);
        assert!(plan.renames.is_empty());
    }

    #[test]
    fn a_changed_choice_and_a_kept_original_are_followed() {
        let check = Check {
            units: vec![
                unit(Some(1), "/a", "x.mp4", 100),
                unit(Some(2), "/b", "x.mp4", 100),
            ],
            found: vec![found(&[0, 1])],
            ..Check::default()
        };
        let mut settings = settings();
        let other = check.units[1].key();
        settings.chosen.insert(other.clone());
        settings.kept.insert(other.clone());

        let plan = plan(&check, &settings);

        let copy = &plan.groups[0].copies[1];
        assert!(copy.chosen && copy.kept && !copy.suggested && copy.key == other);
        assert_eq!(plan.summary.kept.count, 1);
    }

    #[test]
    fn suggests_the_cleanest_name_then_the_oldest_date() {
        let mut older = unit(Some(1), "/a", "b/photo.jpg", 1);
        older.parts[0].modified = 1;
        let check = Check {
            units: vec![
                unit(Some(1), "/a", "p (1).jpg", 1),
                unit(Some(1), "/a", "photo.jpg", 1),
                older,
            ],
            found: vec![found(&[0, 1, 2])],
            ..Check::default()
        };

        let plan = plan(&check, &settings());

        assert!(plan.groups[0].copies[0].folder.ends_with('b'));
        for name in ["a - Copy.jpg", "Copy of a.jpg", "a (12).jpg", "a_copy.jpg"] {
            assert!(is_copy_name(Path::new(name)), "{name}");
        }
        for name in ["photocopy.jpg", "(2024).jpg", "trip (june).jpg"] {
            assert!(!is_copy_name(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn merges_folders_and_numbers_different_files_with_one_name() {
        let check = Check {
            units: vec![
                unit(Some(1), "/a", "Trips/one.jpg", 1),
                unit(Some(2), "/b", "trips/ONE.jpg", 2),
                unit(Some(2), "/b", "Trips/two.jpg", 3),
            ],
            taken: HashSet::from([lower(&Path::new("Trips").join("two.jpg"))]),
            ..Check::default()
        };

        let plan = plan(&check, &settings());

        let to: Vec<_> = plan.renames.iter().map(|r| PathBuf::from(&r.to)).collect();
        assert_eq!(
            to,
            [
                Path::new("Trips").join("two (2).jpg"),
                Path::new("trips").join("ONE (2).jpg")
            ]
        );
        assert_eq!(plan.summary.renamed, 2);
    }

    #[test]
    fn numbers_a_streams_folder_and_never_the_files_in_it() {
        let stream = |source, root: &str| {
            let mut unit = unit(Some(source), root, "show/master.m3u8", 1);
            unit.stream = true;
            unit.name = "show".into();
            let mut part = unit.parts[0].clone();
            part.path = Path::new(root).join("show/low/0.ts");
            unit.parts.push(part);
            unit
        };
        let check = Check {
            units: vec![stream(1, "/a"), stream(2, "/b")],
            ..Check::default()
        };

        let plan = plan(&check, &settings());

        assert_eq!(plan.renames.len(), 1);
        assert_eq!(plan.renames[0].to, "show (2)");
    }

    #[test]
    fn a_stream_at_the_top_of_a_source_gets_a_folder_of_its_own() {
        let mut stream = unit(Some(1), "/a", "film.mpd", 1);
        stream.stream = true;
        stream.name = "film".into();
        let mut taken = HashSet::new();

        let (wanted, chosen) = place(&stream, &mut taken);

        assert_eq!(wanted, chosen);
        assert!(taken.contains(&lower(&Path::new("film").join("film.mpd"))));
    }
}