//! Folders and files a scan leaves out. The folder the user chose is never
//! skipped; these rules apply only to what is inside it.

use std::fs::Metadata;
use std::path::Path;

use walkdir::{DirEntry, WalkDir};

#[cfg(windows)]
pub mod attributes {
    use std::fs::Metadata;
    use std::os::windows::fs::MetadataExt;

    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

    pub fn is_hidden(metadata: &Metadata) -> bool {
        metadata.file_attributes() & (HIDDEN | SYSTEM) != 0
    }

    /// Reading such a file would download it from a cloud service.
    pub fn is_cloud_only(metadata: &Metadata) -> bool {
        metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
}

#[cfg(not(windows))]
pub mod attributes {
    use std::fs::Metadata;

    pub fn is_hidden(_: &Metadata) -> bool {
        false
    }

    pub fn is_cloud_only(_: &Metadata) -> bool {
        false
    }
}

/// Windows keeps these at the top of a drive.
const SYSTEM_FOLDERS: [&str; 8] = [
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "programdata",
    "perflogs",
    "recovery",
    "msocache",
];

/// Folders that hold no personal media wherever they are.
const APP_FOLDERS: [&str; 4] = [
    "$recycle.bin",
    "system volume information",
    "node_modules",
    "windowsapps",
];

const GAME_LIBRARIES: [&str; 7] = [
    "steamapps",
    "steamlibrary",
    "xboxgames",
    "epic games",
    "gog games",
    "gog galaxy",
    "riot games",
];

/// A folder holding one of these is a code project.
const PROJECT_FILES: [&str; 8] = [
    ".git",
    "package.json",
    "cargo.toml",
    "go.mod",
    "pyproject.toml",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
];

/// Personal folders are scanned even if a stray project file is inside them.
const PERSONAL_FOLDERS: [&str; 7] = [
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "videos",
    "dcim",
    "onedrive",
];

fn lower_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// True for system, app and game folders, judged by name and place alone.
fn is_named_folder(path: &Path) -> bool {
    let name = lower_name(path);
    let name = name.as_str();
    if APP_FOLDERS.contains(&name) || GAME_LIBRARIES.contains(&name) {
        return true;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    // `D:\Windows`: the parent is the drive itself.
    if parent.parent().is_none() {
        return SYSTEM_FOLDERS.contains(&name);
    }
    // `C:\Users\name\AppData`
    name == "appdata"
        && parent
            .parent()
            .is_some_and(|dir| lower_name(dir) == "users")
}

/// A user's own folder often holds a stray project file, so it is never treated
/// as a project: that would hide everything in it.
fn may_be_project(folder: &Path) -> bool {
    let is_profile = folder
        .parent()
        .is_some_and(|dir| lower_name(dir) == "users");
    !is_profile && !PERSONAL_FOLDERS.contains(&lower_name(folder).as_str())
}

/// Looks for each project file in turn. For single folders; a walk reads its
/// own listings instead.
fn is_code_project(path: &Path) -> bool {
    may_be_project(path) && PROJECT_FILES.iter().any(|file| path.join(file).exists())
}

fn has_project_name(entry: &DirEntry) -> bool {
    let name = entry.file_name();
    PROJECT_FILES
        .iter()
        .any(|file| name.eq_ignore_ascii_case(file))
}

/// Left out whatever it holds.
fn is_left_out(path: &Path, metadata: Option<&Metadata>, is_dir: bool) -> bool {
    lower_name(path).starts_with('.')
        || metadata.is_some_and(attributes::is_hidden)
        || (is_dir && is_named_folder(path))
}

/// Whether a scan leaves out this file or folder found inside a source.
pub fn is_skipped(path: &Path, metadata: Option<&Metadata>, is_dir: bool) -> bool {
    is_left_out(path, metadata, is_dir) || (is_dir && is_code_project(path))
}

/// Walks a folder, leaving out what a scan skips and never following links. The
/// folder given is always walked.
///
/// Each folder is listed once. Project files come first in each listing, so a
/// code project is left before anything else in it is returned. Asking for each
/// project file by name would take a request each on a network drive.
pub struct Walk {
    entries: walkdir::IntoIter,
}

pub fn walk(root: &Path) -> Walk {
    let entries = WalkDir::new(root)
        .follow_links(false)
        .sort_by_key(|entry| !has_project_name(entry))
        .into_iter();
    Walk { entries }
}

impl Iterator for Walk {
    type Item = walkdir::Result<DirEntry>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let entry = match self.entries.next()? {
                Ok(entry) => entry,
                Err(error) => return Some(Err(error)),
            };
            if entry.depth() == 0 {
                return Some(Ok(entry));
            }
            let is_dir = entry.file_type().is_dir();
            let in_project = entry.depth() > 1
                && has_project_name(&entry)
                && entry.path().parent().is_some_and(may_be_project);
            if in_project {
                // The first leaves a folder that was just returned; the next
                // leaves the folder holding it.
                if is_dir {
                    self.entries.skip_current_dir();
                }
                self.entries.skip_current_dir();
            } else if is_left_out(entry.path(), entry.metadata().ok().as_ref(), is_dir) {
                if is_dir {
                    self.entries.skip_current_dir();
                }
            } else {
                return Some(Ok(entry));
            }
        }
    }
}

/// Whether scanning `parent` also scans `child`.
pub fn covers(parent: &Path, child: &Path) -> bool {
    child.starts_with(parent)
        && !child
            .ancestors()
            .take_while(|dir| *dir != parent)
            .any(|dir| is_skipped(dir, std::fs::metadata(dir).ok().as_ref(), true))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn recognises_app_and_game_folders() {
        for path in [
            "/media/node_modules",
            "/media/Games/SteamLibrary",
            "/media/$RECYCLE.BIN",
            "/Windows",
            "/Program Files",
            "/Users/sam/AppData",
        ] {
            assert!(is_named_folder(Path::new(path)), "{path}");
        }
        for path in ["/media/Windows", "/media/AppData", "/Users/sam/Pictures"] {
            assert!(!is_named_folder(Path::new(path)), "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn system_folders_are_judged_at_the_top_of_a_windows_drive() {
        assert!(is_named_folder(Path::new(r"D:\Windows")));
        assert!(!is_named_folder(Path::new(r"D:\Trips\Windows")));
    }

    #[test]
    fn code_projects_are_skipped_but_personal_folders_are_not() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["website", "Pictures", "Users/sam", "photos"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        for folder in ["website", "Pictures", "Users/sam"] {
            fs::write(dir.path().join(folder).join("package.json"), "{}").unwrap();
        }

        assert!(is_code_project(&dir.path().join("website")));
        assert!(!is_code_project(&dir.path().join("Pictures")));
        assert!(!is_code_project(&dir.path().join("Users").join("sam")));
        assert!(!is_code_project(&dir.path().join("photos")));
    }

    #[test]
    fn a_walk_leaves_out_whole_code_projects_and_nothing_beside_them() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            // The chosen folder is walked even with a project file in it.
            "package.json",
            "top.jpg",
            // Files listed both before and after the project file.
            "site/a.jpg",
            "site/Package.json",
            "site/z.jpg",
            "site/deeper/b.jpg",
            // A folder marks this project.
            "repo/.git/config",
            "repo/c.jpg",
            "repo/src/d.jpg",
            "repo-after/e.jpg",
            "Pictures/package.json",
            "Pictures/f.jpg",
            "Pictures/.git/g.jpg",
            ".hidden/h.jpg",
            "trip/node_modules/i.jpg",
            "trip/j.jpg",
            "zoo/k.jpg",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }

        let mut found: Vec<String> = walk(dir.path())
            .map(Result::unwrap)
            .filter(|entry| entry.path().extension().is_some_and(|e| e == "jpg"))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        found.sort();

        assert_eq!(found, ["e.jpg", "f.jpg", "j.jpg", "k.jpg", "top.jpg"]);
    }

    #[test]
    fn a_folder_behind_a_skipped_folder_is_not_covered() {
        let root = Path::new("/media");

        assert!(covers(root, root));
        assert!(covers(root, Path::new("/media/2024/trip")));
        assert!(!covers(root, Path::new("/media/node_modules/art")));
        assert!(!covers(root, Path::new("/media/.private")));
        assert!(!covers(root, Path::new("/other")));
    }
}