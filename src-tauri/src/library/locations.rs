//! What the source picker offers: this computer's drives, folders already in
//! the library and folders picked but not yet scanned. The interface may only
//! ask to scan a path listed here.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::db::Source;
use super::drives::{Drive, Group};
use super::skip;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub path: String,
    pub name: String,
    pub group: Group,
    pub detail: String,
    pub removable: bool,
    pub used: Option<u64>,
    /// Already a source in the library.
    pub added: bool,
    pub available: bool,
    /// Other locations whose scan would include this one.
    pub inside: Vec<String>,
}

pub fn assemble(drives: Vec<Drive>, sources: &[Source], picked: &[PathBuf]) -> Vec<Location> {
    let added = |path: &str| sources.iter().any(|source| source.path == path);
    let mut locations: Vec<Location> = drives
        .into_iter()
        .map(|drive| {
            let path = drive.root.to_string_lossy().into_owned();
            Location {
                added: added(&path),
                available: drive.used.is_some(),
                name: drive.name,
                group: drive.group,
                detail: drive.detail,
                removable: drive.removable,
                used: drive.used,
                inside: Vec::new(),
                path,
            }
        })
        .collect();

    let folders = sources.iter().map(|source| source.path.clone()).chain(
        picked
            .iter()
            .map(|path| path.to_string_lossy().into_owned()),
    );
    for path in folders {
        if locations.iter().any(|location| location.path == path) {
            continue;
        }
        let available = Path::new(&path).is_dir();
        locations.push(Location {
            added: added(&path),
            available,
            name: path.clone(),
            group: Group::Folder,
            detail: if available {
                "Chosen folder".to_string()
            } else {
                "Chosen folder · not available".to_string()
            },
            removable: false,
            used: None,
            inside: Vec::new(),
            path,
        });
    }

    let paths: Vec<String> = locations
        .iter()
        .map(|location| location.path.clone())
        .collect();
    for location in &mut locations {
        if location.group == Group::Folder {
            location.inside = paths
                .iter()
                .filter(|other| {
                    **other != location.path
                        && skip::covers(Path::new(other), Path::new(&location.path))
                })
                .cloned()
                .collect();
        }
    }
    locations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(root: &str) -> Drive {
        Drive {
            root: PathBuf::from(root),
            name: "Disk".to_string(),
            group: Group::Internal,
            detail: "Internal SSD".to_string(),
            removable: false,
            used: Some(1),
        }
    }

    fn source(path: &str) -> Source {
        Source {
            id: 1,
            path: path.to_string(),
            scanned: true,
            count: 0,
        }
    }

    #[test]
    fn lists_each_drive_and_folder_once() {
        let locations = assemble(
            vec![drive("/disk"), drive("/other")],
            &[source("/disk"), source("/disk/trip")],
            &[PathBuf::from("/disk/trip"), PathBuf::from("/photos")],
        );

        let summary: Vec<_> = locations
            .iter()
            .map(|l| (l.path.as_str(), l.group, l.added))
            .collect();
        assert_eq!(
            summary,
            [
                ("/disk", Group::Internal, true),
                ("/other", Group::Internal, false),
                ("/disk/trip", Group::Folder, true),
                ("/photos", Group::Folder, false),
            ]
        );
        assert_eq!(locations[2].inside, ["/disk"]);
        assert!(locations[3].inside.is_empty());
    }
}