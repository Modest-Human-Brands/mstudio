//! What the source picker offers: this computer's drives, folders already in
//! the library and folders picked but not yet scanned. The interface may only
//! ask to scan a location listed here.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::db::{Source, Target};
use super::drives::{Drive, Group};
use super::{skip, smb};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    /// Tells apart two drives that have used the same letter.
    pub id: String,
    pub path: String,
    #[serde(skip)]
    volume: String,
    #[serde(skip)]
    label: String,
    pub name: String,
    pub group: Group,
    pub detail: String,
    pub removable: bool,
    pub used: Option<u64>,
    /// Already a source in the library.
    pub added: bool,
    pub available: bool,
    /// Ids of other locations whose scan would include this one.
    pub inside: Vec<String>,
}

impl Location {
    pub fn target(&self) -> Target {
        Target {
            path: PathBuf::from(&self.path),
            volume: self.volume.clone(),
            label: self.label.clone(),
        }
    }
}

fn id(volume: &str, path: &str) -> String {
    format!("{volume}|{path}")
}

pub fn assemble(drives: Vec<Drive>, sources: &[Source], picked: &[Target]) -> Vec<Location> {
    let mut locations: Vec<Location> = drives
        .into_iter()
        .map(|drive| {
            let path = drive.root.to_string_lossy().into_owned();
            Location {
                id: id(&drive.volume, &path),
                added: sources
                    .iter()
                    .any(|source| source.volume == drive.volume && source.path == path),
                available: drive.used.is_some(),
                label: drive.name.clone(),
                name: drive.name,
                group: drive.group,
                detail: drive.detail,
                removable: drive.removable,
                used: drive.used,
                volume: drive.volume,
                inside: Vec::new(),
                path,
            }
        })
        .collect();

    let folder = |path: String, volume: String, label: String, added: bool, online: bool| {
        // A drive that is not connected is listed here under its saved name.
        let share = label.is_empty() && smb::host_of(&path).is_some();
        let kind = if share {
            "Network share"
        } else if label.is_empty() {
            "Chosen folder"
        } else {
            "Drive"
        };
        Location {
            id: id(&volume, &path),
            name: if label.is_empty() {
                path.clone()
            } else {
                label.clone()
            },
            detail: if online {
                kind.to_string()
            } else {
                format!("{kind} · offline")
            },
            group: if share { Group::Network } else { Group::Folder },
            removable: false,
            used: None,
            added,
            available: online,
            inside: Vec::new(),
            path,
            volume,
            label,
        }
    };
    let saved = sources.iter().map(|source| {
        folder(
            source.path.clone(),
            source.volume.clone(),
            source.label.clone(),
            true,
            source.online,
        )
    });
    let new = picked.iter().map(|target| {
        let path = target.path.to_string_lossy().into_owned();
        folder(
            path,
            target.volume.clone(),
            target.label.clone(),
            false,
            true,
        )
    });
    let drive_count = locations.len();
    for location in saved.chain(new) {
        if !locations.iter().any(|other| other.id == location.id) {
            locations.push(location);
        }
    }

    let all: Vec<(String, String, String)> = locations
        .iter()
        .map(|l| (l.id.clone(), l.volume.clone(), l.path.clone()))
        .collect();
    // A whole drive is scanned in its own right, even if a folder is above it.
    for location in locations.iter_mut().skip(drive_count) {
        location.inside = all
            .iter()
            .filter(|(id, volume, path)| {
                *id != location.id
                    && *volume == location.volume
                    && skip::covers(Path::new(path), Path::new(&location.path))
            })
            .map(|(id, ..)| id.clone())
            .collect();
    }
    locations
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(root: &str, volume: &str) -> Drive {
        Drive {
            root: PathBuf::from(root),
            name: "Disk".to_string(),
            group: Group::Internal,
            detail: "Internal SSD".to_string(),
            removable: false,
            used: Some(1),
            volume: volume.to_string(),
        }
    }

    fn source(path: &str, volume: &str, online: bool) -> Source {
        Source {
            id: 1,
            path: path.to_string(),
            volume: volume.to_string(),
            label: String::new(),
            scanned: true,
            count: 0,
            online,
            sign_in: None,
        }
    }

    #[test]
    fn lists_a_servers_shares_with_the_network() {
        let locations = assemble(
            Vec::new(),
            &[source(r"\\nas\photos", "", false)],
            &[Target::from(r"\\nas\music")],
        );

        let summary: Vec<_> = locations
            .iter()
            .map(|l| (l.group, l.detail.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                (Group::Network, "Network share · offline"),
                (Group::Network, "Network share"),
            ]
        );
    }

    #[test]
    fn lists_each_drive_and_folder_once() {
        let locations = assemble(
            vec![drive("/disk", "A"), drive("/other", "B")],
            &[
                source("/disk", "A", true),
                source("/disk/trip", "A", true),
                // A different drive that was once found at the same place.
                source("/other", "C", false),
            ],
            &[
                Target {
                    volume: "A".into(),
                    ..Target::from("/disk/trip")
                },
                Target::from("/photos"),
            ],
        );

        let summary: Vec<_> = locations
            .iter()
            .map(|l| (l.id.as_str(), l.group, l.added, l.available))
            .collect();
        assert_eq!(
            summary,
            [
                ("A|/disk", Group::Internal, true, true),
                ("B|/other", Group::Internal, false, true),
                ("A|/disk/trip", Group::Folder, true, true),
                ("C|/other", Group::Folder, true, false),
                ("|/photos", Group::Folder, false, true),
            ]
        );
        assert_eq!(locations[2].inside, ["A|/disk"]);
        assert_eq!(locations[3].detail, "Chosen folder · offline");
        assert!(locations[4].inside.is_empty());
    }
}