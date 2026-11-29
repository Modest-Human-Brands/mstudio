//! Gives back the names of files that were renamed to be deleted and are still
//! there, after a crash or a lost drive.

use std::io;
use std::path::Path;

use crate::library::Library;
use crate::library::db::Renamed;

/// What still waits for its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settled {
    pub restored: u64,
    pub waiting: u64,
}

/// Restores every recorded name that can be. `reachable` says whether the drive
/// or share a record is on is connected, and is the same one.
///
/// Only files MStudio recorded renaming are touched, and never over a file that
/// has the original name.
pub fn restore(library: &Library, reachable: &dyn Fn(&Path, &str) -> bool) -> Settled {
    // Not while a removal runs: its renamed files are waiting to be deleted.
    let Ok(_names) = library.removal.names.try_lock() else {
        return Settled::default();
    };
    let records = library.index.lock().expect("library index lock").renames();
    let records = match records {
        Ok(records) => records,
        Err(error) => {
            log::warn!("could not read the renamed files: {error}");
            return Settled::default();
        }
    };
    let mut settled = Vec::new();
    let mut result = Settled::default();
    for record in &records {
        // The index is not locked here: a share can take long to answer.
        match give_back(record, reachable) {
            Outcome::Restored => {
                result.restored += 1;
                settled.push(record.original.clone());
            }
            Outcome::NothingToDo => settled.push(record.original.clone()),
            Outcome::Waits => result.waiting += 1,
        }
    }
    if !settled.is_empty() {
        let done = library
            .index
            .lock()
            .expect("library index lock")
            .settle_renames(&settled);
        if let Err(error) = done {
            log::warn!("could not record the restored names: {error}");
        }
    }
    result
}

enum Outcome {
    Restored,
    /// The renamed file is gone: it was deleted, or never renamed.
    NothingToDo,
    Waits,
}

fn give_back(record: &Renamed, reachable: &dyn Fn(&Path, &str) -> bool) -> Outcome {
    let (original, aside) = (Path::new(&record.original), Path::new(&record.aside));
    if !reachable(original, &record.volume) {
        return Outcome::Waits;
    }
    let missing = |path: &Path| matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound);
    if missing(aside) {
        return Outcome::NothingToDo;
    }
    if missing(original) && std::fs::rename(aside, original).is_ok() {
        return Outcome::Restored;
    }
    Outcome::Waits
}