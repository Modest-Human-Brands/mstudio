//! Folders and files a scan leaves out. The folder the user chose is never
//! skipped; these rules apply only to what is inside it.

use std::fs::Metadata;
use std::path::Path;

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

fn is_code_project(path: &Path) -> bool {
    // A user's own folder often holds a stray project file, so it is never
    // treated as a project: that would hide everything in it.
    let is_profile = path.parent().is_some_and(|dir| lower_name(dir) == "users");
    !is_profile
        && !PERSONAL_FOLDERS.contains(&lower_name(path).as_str())
        && PROJECT_FILES.iter().any(|file| path.join(file).exists())
}

/// Whether a scan leaves out this file or folder found inside a source.
pub fn is_skipped(path: &Path, metadata: Option<&Metadata>, is_dir: bool) -> bool {
    lower_name(path).starts_with('.')
        || metadata.is_some_and(attributes::is_hidden)
        || (is_dir && (is_named_folder(path) || is_code_project(path)))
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
    fn a_folder_behind_a_skipped_folder_is_not_covered() {
        let root = Path::new("/media");

        assert!(covers(root, root));
        assert!(covers(root, Path::new("/media/2024/trip")));
        assert!(!covers(root, Path::new("/media/node_modules/art")));
        assert!(!covers(root, Path::new("/media/.private")));
        assert!(!covers(root, Path::new("/other")));
    }
}