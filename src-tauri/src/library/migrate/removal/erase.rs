//! Deletes a copy's files for good, where there is no Recycle Bin.
//!
//! Two addresses can lead to one file without Windows being able to say so,
//! such as two names of a server or a link on it. So the files are first
//! renamed. The kept copy must still be there then, which proves it is not
//! made of the same files. Otherwise they get their names back. Each rename is
//! put on record first, so the name can also be given back after a crash.

use std::io;
use std::path::{Path, PathBuf};

use super::super::plan::Part;
use crate::library::recycle::Refused;

/// Added to a file's name just before it is deleted.
const ASIDE: &str = ".mstudio-removing";

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The kept copy was gone while these files had other names.
    SameFile,
    Refused(Refused),
}

fn refused(error: &io::Error) -> Failure {
    // Windows' number for a file another program holds open.
    Failure::Refused(match error.raw_os_error() {
        Some(32) if cfg!(windows) => Refused::InUse,
        _ if error.kind() == io::ErrorKind::PermissionDenied => Refused::Denied,
        _ => Refused::Other(error.to_string()),
    })
}

/// The name a file waits under. None for a name that cannot safely be changed.
fn aside(path: &Path) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_os_string();
    // Windows drops a final space or dot, which then means another file.
    if name.to_string_lossy().ends_with([' ', '.']) {
        return None;
    }
    name.push(ASIDE);
    Some(path.with_file_name(name))
}

/// Keeps the record of renamed files.
pub trait Record {
    /// Saves each file and the name it will wait under. False if it could not,
    /// and then nothing may be renamed.
    fn renaming(&self, files: &[(&Path, &Path)]) -> bool;
    /// These files are deleted or have their names.
    fn settled(&self, files: &[&Path]);
}

/// The name a file may be renamed to, after checking that it can be.
fn check(path: &Path) -> Result<PathBuf, Failure> {
    let other = |text: &str| Failure::Refused(Refused::Other(text.into()));
    let metadata = std::fs::symlink_metadata(path).map_err(|error| refused(&error))?;
    if !metadata.is_file() {
        return Err(other("it is not a plain file"));
    }
    let to = aside(path).ok_or_else(|| other("Windows cannot name this file safely"))?;
    // A rename would replace a file that is there already.
    match std::fs::symlink_metadata(&to) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(other("a file ending in .mstudio-removing is in the way")),
    }
    Ok(to)
}

/// Gives files their names back. Says which could not get them, and adds them
/// to `stuck`, so they stay on record.
fn restore<'a>(moved: &[(&'a Path, PathBuf)], stuck: &mut Vec<&'a Path>) -> Option<Failure> {
    let mut first = None;
    for (path, to) in moved {
        if path.exists() || std::fs::rename(to, path).is_err() {
            first.get_or_insert_with(|| to.display().to_string());
            stuck.push(path);
        }
    }
    let first = first?;
    Some(Failure::Refused(Refused::Other(format!(
        "{} could not get their names back, the first is now {first}",
        if stuck.len() == 1 {
            "1 file".to_string()
        } else {
            format!("{} files", stuck.len())
        }
    ))))
}

/// Deletes the files if `kept_is_there` still holds once they are renamed.
/// Returns how many are gone, from the first.
pub fn erase(
    parts: &[Part],
    record: &dyn Record,
    kept_is_there: &dyn Fn() -> bool,
) -> (usize, Result<(), Failure>) {
    let mut names = Vec::with_capacity(parts.len());
    for part in parts {
        match check(&part.path) {
            Ok(to) => names.push((part.path.as_path(), to)),
            Err(failure) => return (0, Err(failure)),
        }
    }
    let pairs: Vec<(&Path, &Path)> = names
        .iter()
        .map(|(path, to)| (*path, to.as_path()))
        .collect();
    if !record.renaming(&pairs) {
        let problem = "the library could not note the new name, so nothing was renamed";
        return (0, Err(Failure::Refused(Refused::Other(problem.into()))));
    }
    let mut stuck = Vec::new();
    let (gone, result) = delete(&names, kept_is_there, &mut stuck);
    let settled: Vec<&Path> = names
        .iter()
        .map(|(path, _)| *path)
        .filter(|path| !stuck.contains(path))
        .collect();
    record.settled(&settled);
    (gone, result)
}

fn delete<'a>(
    names: &[(&'a Path, PathBuf)],
    kept_is_there: &dyn Fn() -> bool,
    stuck: &mut Vec<&'a Path>,
) -> (usize, Result<(), Failure>) {
    let mut problem = None;
    let mut moved = 0;
    for (path, to) in names {
        if let Err(error) = std::fs::rename(path, to) {
            problem = Some(refused(&error));
            break;
        }
        moved += 1;
    }
    if problem.is_none() && !kept_is_there() {
        problem = Some(Failure::SameFile);
    }
    if let Some(problem) = problem {
        return (0, Err(restore(&names[..moved], stuck).unwrap_or(problem)));
    }
    for (gone, (_, to)) in names.iter().enumerate() {
        if let Err(error) = std::fs::remove_file(to) {
            let problem = refused(&error);
            return (gone, Err(restore(&names[gone..], stuck).unwrap_or(problem)));
        }
    }
    (names.len(), Ok(()))
}