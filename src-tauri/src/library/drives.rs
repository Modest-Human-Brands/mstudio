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
}

#[cfg(not(windows))]
pub fn list() -> Vec<Drive> {
    Vec::new()
}

#[cfg(windows)]
pub use windows::list;

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BusType1394, BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
        GetVolumeInformationW, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
        STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY,
        StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    };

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

    /// The volume's label and file system. None if no disk is inside the drive.
    fn volume(root: &[u16]) -> Option<(String, String)> {
        let mut label = [0u16; 261];
        let mut system = [0u16; 261];
        // SAFETY: `root` ends in zero and each buffer is passed with its length.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                null_mut(),
                null_mut(),
                null_mut(),
                system.as_mut_ptr(),
                system.len() as u32,
            )
        };
        (ok != 0).then(|| (text(&label), text(&system)))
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
        // SAFETY: takes no arguments and only returns a bit mask.
        let mask = unsafe { GetLogicalDrives() };
        ('A'..='Z')
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .filter_map(|(_, letter)| describe(letter))
            .collect()
    }

    fn describe(letter: char) -> Option<Drive> {
        let root = format!(r"{letter}:\");
        let root_wide = wide(&root);
        // SAFETY: `root_wide` ends in zero.
        let kind = unsafe { GetDriveTypeW(root_wide.as_ptr()) };
        if ![REMOVABLE, FIXED, REMOTE].contains(&kind) {
            return None;
        }
        let volume = volume(&root_wide);
        // An empty card reader has no volume. A network drive that is out of
        // reach has none either, but is still worth showing.
        if volume.is_none() && kind != REMOTE {
            return None;
        }
        let (label, system) = volume.unwrap_or_default();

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
        }
    }
}