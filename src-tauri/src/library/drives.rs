//! The drives this computer has, for the source picker. Windows only for now:
//! elsewhere the picker offers folders alone.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Internal,
    External,
    Network,
    Folder,
}

/// What removing a file from where it is can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// Only ever to the Recycle Bin.
    #[default]
    Local,
    /// A USB stick or card: to the Recycle Bin if Windows can, else deleted.
    Removable,
    /// A network has no Recycle Bin.
    Network,
}

pub fn reach_of(path: &str) -> Reach {
    if super::smb::host_of(path).is_some() || is_network(path) {
        Reach::Network
    } else if is_removable(path) {
        Reach::Removable
    } else {
        Reach::Local
    }
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// The drive's top folder, such as `C:\`.
    pub root: PathBuf,
    pub name: String,
    pub group: Group,
    /// A short description, such as "Internal SSD · NTFS".
    pub detail: String,
    pub removable: bool,
    /// Bytes in use. Unknown for a drive that does not report it.
    pub used: Option<u64>,
    /// The drive's own ID, which stays the same if its letter changes. Empty
    /// for network drives.
    pub volume: String,
}

#[cfg(not(windows))]
pub fn list() -> Vec<Drive> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn mounted() -> Vec<super::presence::Mounted> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn volume_of(_: &str) -> String {
    String::new()
}

#[cfg(not(windows))]
pub fn can_disconnect(_: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn is_network(_: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn is_removable(_: &str) -> bool {
    false
}

#[cfg(windows)]
pub use windows::{can_disconnect, is_network, is_removable, list, mounted, volume_of};

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BusType1394, BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
        GetVolumeInformationW, OPEN_EXISTING, QueryDosDeviceW,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
        STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY,
        StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    };

    use super::super::presence::{self, Mounted};
    use super::{Drive, Group};

    // Values returned by GetDriveTypeW.
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const REMOTE: u32 = 4;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn text(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    struct Volume {
        label: String,
        system: String,
        /// Written when the drive was formatted. Empty if it has none.
        id: String,
    }

    /// None if no disk is inside the drive.
    fn volume(root: &[u16]) -> Option<Volume> {
        let mut serial = 0u32;
        let mut label = [0u16; 261];
        let mut system = [0u16; 261];
        // SAFETY: `root` ends in zero and each buffer is passed with its length.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                &mut serial,
                null_mut(),
                null_mut(),
                system.as_mut_ptr(),
                system.len() as u32,
            )
        };
        (ok != 0).then(|| Volume {
            label: text(&label),
            system: text(&system),
            id: if serial == 0 {
                String::new()
            } else {
                format!("{serial:08X}")
            },
        })
    }

    fn drive_type(root: &[u16]) -> u32 {
        // SAFETY: `root` ends in zero.
        unsafe { GetDriveTypeW(root.as_ptr()) }
    }

    fn letters() -> impl Iterator<Item = char> {
        // SAFETY: takes no arguments and only returns a bit mask.
        let mask = unsafe { GetLogicalDrives() };
        ('A'..='Z')
            .enumerate()
            .filter(move |(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, letter)| letter)
    }

    /// Whether a letter is only a shortcut to a folder, as `subst` makes. It
    /// reports the ID of the drive the folder is on, which is not its own.
    fn is_alias(letter: char) -> bool {
        let name = wide(&format!("{letter}:"));
        let mut target = [0u16; 1024];
        // SAFETY: `name` ends in zero and the buffer is passed with its length.
        let length =
            unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
        length > 0 && text(&target).starts_with(r"\??\")
    }

    /// The ID of a connected local drive. Network drives are not asked, as one
    /// that is out of reach can take a long time to answer.
    fn local_volume(letter: char) -> Option<String> {
        let root = wide(&format!(r"{letter}:\"));
        if ![REMOVABLE, FIXED].contains(&drive_type(&root)) || is_alias(letter) {
            return None;
        }
        volume(&root).map(|volume| volume.id)
    }

    /// The local drives connected now, each with its ID.
    pub fn mounted() -> Vec<Mounted> {
        letters()
            .filter_map(|letter| local_volume(letter).map(|id| (letter, id)))
            .collect()
    }

    /// The ID of the local drive a path is on, or an empty string.
    pub fn volume_of(path: &str) -> String {
        presence::letter(path)
            .and_then(local_volume)
            .unwrap_or_default()
    }

    fn is_of_type(path: &str, kind: u32) -> bool {
        presence::letter(path)
            .is_some_and(|letter| drive_type(&wide(&format!(r"{letter}:\"))) == kind)
    }

    /// True for a path on a drive letter that leads to a network.
    pub fn is_network(path: &str) -> bool {
        is_of_type(path, REMOTE)
    }

    /// True for a drive Windows calls removable. Many USB disks are not.
    pub fn is_removable(path: &str) -> bool {
        is_of_type(path, REMOVABLE)
    }

    /// True for network storage, cards and drives that are plugged in.
    pub fn can_disconnect(path: &str) -> bool {
        let Some(letter) = presence::letter(path) else {
            return path.starts_with(r"\\");
        };
        match drive_type(&wide(&format!(r"{letter}:\"))) {
            REMOVABLE | REMOTE => true,
            FIXED => is_plugged_in(letter),
            _ => false,
        }
    }

    fn used_bytes(root: &[u16]) -> Option<u64> {
        let (mut total, mut free) = (0u64, 0u64);
        // SAFETY: `root` ends in zero and both outputs are valid integers.
        let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &mut total, &mut free) };
        (ok != 0).then(|| total.saturating_sub(free))
    }

    /// Asks the drive's hardware about itself. Opening it with no access rights
    /// needs no administrator approval and cannot read or change its contents.
    fn query<T>(letter: char, property: STORAGE_PROPERTY_ID) -> Option<T> {
        let path = wide(&format!(r"\\.\{letter}:"));
        // SAFETY: `path` ends in zero; no security attributes or template file.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let request = STORAGE_PROPERTY_QUERY {
            PropertyId: property,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        // SAFETY: `T` is one of the plain Windows descriptor structs, for which
        // all zeroes is a valid value.
        let mut answer: T = unsafe { std::mem::zeroed() };
        let mut written = 0u32;
        // SAFETY: both buffers are passed with their exact sizes, and `handle`
        // is open until the call returns.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                (&raw const request).cast::<c_void>(),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                (&raw mut answer).cast::<c_void>(),
                size_of::<T>() as u32,
                &mut written,
                null_mut(),
            )
        };
        // SAFETY: `handle` came from CreateFileW and is closed once.
        unsafe { CloseHandle(handle) };
        (ok != 0 && written > 0).then_some(answer)
    }

    /// USB hard drives report themselves as fixed, so the connection decides.
    fn is_plugged_in(letter: char) -> bool {
        query::<STORAGE_DEVICE_DESCRIPTOR>(letter, StorageDeviceProperty).is_some_and(|device| {
            [BusTypeUsb, BusTypeSd, BusTypeMmc, BusType1394].contains(&device.BusType)
                || device.RemovableMedia
        })
    }

    fn disk_kind(letter: char) -> &'static str {
        match query::<DEVICE_SEEK_PENALTY_DESCRIPTOR>(letter, StorageDeviceSeekPenaltyProperty) {
            Some(answer) if answer.IncursSeekPenalty => "HDD",
            Some(_) => "SSD",
            None => "drive",
        }
    }

    pub fn list() -> Vec<Drive> {
        letters().filter_map(describe).collect()
    }

    fn describe(letter: char) -> Option<Drive> {
        let root = format!(r"{letter}:\");
        let root_wide = wide(&root);
        let kind = drive_type(&root_wide);
        if ![REMOVABLE, FIXED, REMOTE].contains(&kind) {
            return None;
        }
        let volume = volume(&root_wide);
        // An empty card reader has no volume. A network drive that is out of
        // reach has none either, but is still worth showing.
        if volume.is_none() && kind != REMOTE {
            return None;
        }
        let (label, system, id) = volume.map_or_else(Default::default, |volume| {
            (volume.label, volume.system, volume.id)
        });

        let group = match kind {
            REMOTE => Group::Network,
            REMOVABLE => Group::External,
            _ if is_plugged_in(letter) => Group::External,
            _ => Group::Internal,
        };
        let removable = kind == REMOVABLE;
        let (description, fallback) = match group {
            Group::Network => ("Network drive".to_string(), "Network drive"),
            Group::External if removable => ("Removable".to_string(), "Removable disk"),
            Group::External => ("External drive".to_string(), "External drive"),
            _ => (format!("Internal {}", disk_kind(letter)), "Local disk"),
        };
        let name = if label.is_empty() { fallback } else { &label };
        let detail = if system.is_empty() || group == Group::Network {
            description
        } else {
            format!("{description} · {system}")
        };

        Some(Drive {
            name: format!("{name} ({letter}:)"),
            root: PathBuf::from(root),
            group,
            detail,
            removable,
            used: used_bytes(&root_wide),
            volume: if group == Group::Network || is_alias(letter) {
                String::new()
            } else {
                id
            },
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn lists_the_drive_windows_runs_from() {
            let system = std::env::var("SystemDrive").unwrap();

            let drives = list();

            let drive = drives
                .iter()
                .find(|drive| drive.root.to_string_lossy().starts_with(&system))
                .expect("the system drive");
            assert!(drive.used.is_some());
            assert!(drive.name.ends_with(&format!("({system})")));
            assert!(!drive.volume.is_empty());
            let root = drive.root.to_string_lossy();
            assert_eq!(volume_of(&root), drive.volume);
            assert!(mounted().iter().any(|(_, id)| *id == drive.volume));
            assert!(!can_disconnect(&root));
            assert_eq!(super::super::reach_of(&root), super::super::Reach::Local);
            assert_eq!(
                super::super::reach_of(r"\\nas\media\a.jpg"),
                super::super::Reach::Network
            );
            assert_eq!(
                super::super::reach_of(&format!(r"\\?\{root}a.jpg")),
                super::super::Reach::Local
            );
            assert!(!is_alias(system.chars().next().unwrap()));
        }
    }
}