//! What a running check is doing right now, so the interface can show the
//! files themselves rather than only a bar.

use std::collections::VecDeque;
use std::path::Path;

use serde::Serialize;

use super::plan::{Part, Unit};

/// How many compared items are remembered.
const RECENT: usize = 6;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    /// Items on the chosen sources, and how many sources.
    pub items: u64,
    pub sources: u64,
    /// Items whose sizes match another's. Only these are read.
    pub shared: u64,
    /// Items whose samples match another's.
    pub matched: u64,
    /// Bytes read from files in this check.
    pub read: u64,
    /// Likely groups to read completely, how many are finished, and the
    /// sources of the one being read.
    pub groups: u64,
    pub groups_done: u64,
    pub group_sources: Vec<Option<i64>>,
    /// The files being read now.
    pub reading: Vec<Reading>,
    /// Items just compared, the newest first.
    pub recent: VecDeque<Compared>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Reading {
    /// Tells apart the files being read at one time.
    pub id: u64,
    pub name: String,
    /// Inside its source.
    pub folder: String,
    pub source: Option<i64>,
    pub size: u64,
    pub done: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// Its samples match another item's.
    Match,
    /// No item compared so far matches it.
    Single,
    /// Known from an earlier check, and matching nothing so far.
    Remembered,
    /// Reading it would download it.
    Online,
    /// On an offline source, and not known from an earlier check.
    Offline,
    /// It changed, went away or could not be read.
    Unreadable,
}

#[derive(Clone, Debug, Serialize)]
pub struct Compared {
    pub name: String,
    pub folder: String,
    pub source: Option<i64>,
    pub outcome: Outcome,
}

/// A part's folder, from the top of its source.
fn folder_of(root: &Path, path: &Path) -> String {
    let folder = path.parent().unwrap_or(path);
    folder
        .strip_prefix(root)
        .unwrap_or(folder)
        .to_string_lossy()
        .into_owned()
}

impl Live {
    pub fn begin(&mut self, id: u64, unit: &Unit, part: &Part) {
        self.reading.push(Reading {
            id,
            name: part
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            folder: folder_of(&unit.root, &part.path),
            source: unit.source,
            size: part.size,
            done: 0,
        });
    }

    pub fn advance(&mut self, id: u64, bytes: u64) {
        self.read += bytes;
        if let Some(reading) = self.reading.iter_mut().find(|reading| reading.id == id) {
            reading.done += bytes;
        }
    }

    pub fn end(&mut self, id: u64) {
        self.reading.retain(|reading| reading.id != id);
    }

    pub fn compared(&mut self, unit: &Unit, outcome: Outcome) {
        self.recent.push_front(Compared {
            name: unit.name.clone(),
            folder: folder_of(&unit.root, unit.path()),
            source: unit.source,
            outcome,
        });
        self.recent.truncate(RECENT);
    }
}