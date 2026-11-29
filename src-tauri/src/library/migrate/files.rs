//! What a migration check asks of the disk. Everything here only reads.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};

use super::matching::Hash;
use crate::library::media::Kind;
use crate::library::scan::modified_millis;
use crate::library::skip::{self, attributes};
use crate::library::streams;

/// Compared from each end of a file before it is read completely.
const SAMPLE: u64 = 64 * 1024;
/// Read at a time. Large reads suit network drives.
const BLOCK: usize = 1024 * 1024;

/// How many bytes a sample of a file this long reads.
pub fn sample_length(size: u64) -> u64 {
    size.min(2 * SAMPLE)
}

/// A file's fingerprints. A small file's sample covers all of it, so its full
/// fingerprint is known at once.
pub fn sample(path: &Path, size: u64) -> io::Result<(Hash, Option<Hash>)> {
    let mut file = File::open(path)?;
    if size <= 2 * SAMPLE {
        let mut all = Vec::with_capacity(size as usize);
        file.read_to_end(&mut all)?;
        if all.len() as u64 != size {
            return Err(io::Error::other("the file changed while it was read"));
        }
        let hash = *blake3::hash(&all).as_bytes();
        return Ok((hash, Some(hash)));
    }
    let mut part = vec![0; SAMPLE as usize];
    let mut hasher = blake3::Hasher::new();
    file.read_exact(&mut part)?;
    hasher.update(&part);
    file.seek(SeekFrom::Start(size - SAMPLE))?;
    file.read_exact(&mut part)?;
    hasher.update(&part);
    Ok((*hasher.finalize().as_bytes(), None))
}

/// The fingerprint of the whole file. `proceed` is told how much was just read;
/// it waits while the check is paused and returns false to stop it.
pub fn full(path: &Path, size: u64, proceed: &dyn Fn(u64) -> bool) -> io::Result<Hash> {
    let mut file = File::open(path)?;
    let mut block = vec![0; BLOCK];
    let mut hasher = blake3::Hasher::new();
    let mut total = 0u64;
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        hasher.update(&block[..read]);
        total += read as u64;
        if !proceed(read as u64) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
    }
    if total != size {
        return Err(io::Error::other("the file changed while it was read"));
    }
    Ok(*hasher.finalize().as_bytes())
}

/// True if the file still has this size and date.
pub fn is_unchanged(path: &Path, size: u64, modified: i64) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|found| found.len() == size && modified_millis(&found) == modified)
}

/// The same for two addresses of one file, such as hard links or two paths to a
/// shared folder. None where Windows cannot say.
#[cfg(windows)]
pub fn identity(path: &Path) -> Option<(u64, [u8; 16])> {
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
    };

    let file = File::open(path).ok()?;
    // SAFETY: the structure is plain numbers, so all zeros is a valid value.
    let mut info: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open, and the output is passed with its exact size.
    let done = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    let id = info.FileId.Identifier;
    // Some servers give no ID, or the same placeholder for every file.
    (done != 0 && id != [0; 16] && id != [0xff; 16]).then_some((info.VolumeSerialNumber, id))
}

#[cfg(not(windows))]
pub fn identity(_: &Path) -> Option<(u64, [u8; 16])> {
    None
}

/// Free bytes for this user in the folder.
#[cfg(windows)]
pub fn free_space(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    // A share's path must end with a separator.
    let name: Vec<u16> = folder
        .join("")
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut free = 0u64;
    // SAFETY: `name` ends in zero; the other outputs may be null.
    let done = unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (done != 0).then_some(free)
}

#[cfg(not(windows))]
pub fn free_space(_: &Path) -> Option<u64> {
    None
}

/// The addresses of a path's server. Empty for a path on this computer.
pub fn server_of(path: &Path) -> Option<Server> {
    let text = path.to_str()?.strip_prefix(r"\\")?;
    let mut parts = text.split('\\');
    let (host, share) = (parts.next()?.to_lowercase(), parts.next()?.to_lowercase());
    Some(Server { host, share })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub host: String,
    pub share: String,
}

pub fn addresses(host: &str) -> Vec<std::net::IpAddr> {
    (host, 445)
        .to_socket_addrs()
        .map(|found| found.map(|address| address.ip()).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct Walked {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
    pub cloud: bool,
    pub kind: Kind,
}

#[derive(Debug, Default)]
pub struct Walk {
    pub media: Vec<Walked>,
    /// Every file's path inside the folder, in lower case, media or not, so
    /// that new names do not collide with them.
    pub taken: std::collections::HashSet<String>,
    pub unreadable: u64,
}

/// A path inside `root`, in the one letter case Windows compares.
pub fn inside(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_lowercase()
}

/// Lists the media already in a destination, by the same rules as a scan.
pub fn walk(root: &Path, proceed: &dyn Fn(u64) -> bool) -> Result<Walk, String> {
    std::fs::read_dir(root).map_err(|error| format!("Cannot read {}: {error}", root.display()))?;
    let mut walk = Walk::default();
    for entry in skip::walk(root) {
        let Ok(entry) = entry else {
            walk.unreadable += 1;
            continue;
        };
        if entry.file_type().is_dir() {
            if !proceed(0) {
                break;
            }
            continue;
        }
        walk.taken.insert(inside(root, entry.path()));
        let Some(kind) = Kind::from_path(entry.path()) else {
            continue;
        };
        let Ok(metadata) = entry.metadata() else {
            walk.unreadable += 1;
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        walk.media.push(Walked {
            path: entry.path().to_path_buf(),
            size: metadata.len(),
            modified: modified_millis(&metadata),
            cloud: attributes::is_cloud_only(&metadata),
            kind,
        });
    }
    Ok(walk)
}

/// Gathers walked files into items, each stream's files as one. Every item
/// lists indexes into `media`, its own file first.
pub fn items(media: &[Walked]) -> Vec<(bool, Vec<usize>)> {
    use rayon::prelude::*;

    let candidates: Vec<streams::Candidate> = crate::library::workers::POOL.install(|| {
        media
            .par_iter()
            .enumerate()
            .map(|(index, file)| streams::Candidate {
                id: index as i64,
                path: file.path.clone(),
                piece: !file.cloud && file.kind != Kind::Photo && streams::is_piece(&file.path),
                cloud: file.cloud,
            })
            .collect()
    });
    let groups = streams::group(&candidates, |path| {
        let small = std::fs::metadata(path).is_ok_and(|found| found.len() <= 8 * 1024 * 1024);
        small.then(|| std::fs::read_to_string(path).ok()).flatten()
    });

    let mut grouped = vec![false; media.len()];
    let mut found = Vec::new();
    for group in groups {
        let members: Vec<usize> = std::iter::once(group.head)
            .chain(group.parts)
            .map(|id| id as usize)
            .collect();
        for &member in &members {
            grouped[member] = true;
        }
        found.push((true, members));
    }
    for (index, file) in media.iter().enumerate() {
        // As in the library: lone playlists and pieces are not items.
        if !grouped[index] && file.kind != Kind::Part && !candidates[index].piece {
            found.push((false, vec![index]));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, name: &str, contents: &[u8]) -> PathBuf {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn a_sample_misses_a_change_in_the_middle_which_the_full_read_finds() {
        let folder = tempfile::tempdir().unwrap();
        let mut contents = vec![7u8; 3 * 1024 * 1024];
        let first = write(folder.path(), "a", &contents);
        contents[1_500_000] = 8;
        let second = write(folder.path(), "b", &contents);
        let size = contents.len() as u64;

        assert_eq!(
            sample(&first, size).unwrap(),
            sample(&second, size).unwrap()
        );
        assert_eq!(sample(&first, size).unwrap().1, None);
        assert_ne!(
            full(&first, size, &|_| true).unwrap(),
            full(&second, size, &|_| true).unwrap()
        );
    }

    #[test]
    fn a_small_files_sample_is_its_full_fingerprint() {
        let folder = tempfile::tempdir().unwrap();
        let path = write(folder.path(), "a", b"small");

        let (taken, whole) = sample(&path, 5).unwrap();

        assert_eq!(whole, Some(taken));
        assert_eq!(full(&path, 5, &|_| true).unwrap(), taken);
        assert!(full(&path, 6, &|_| true).is_err(), "the size changed");
        assert!(full(&path, 5, &|_| false).is_err(), "stopped");
    }

    #[cfg(windows)]
    #[test]
    fn two_names_of_one_file_are_told_from_two_copies() {
        let folder = tempfile::tempdir().unwrap();
        let first = write(folder.path(), "a", b"same");
        let copy = write(folder.path(), "b", b"same");
        let link = folder.path().join("c");
        std::fs::hard_link(&first, &link).unwrap();

        assert!(identity(&first).is_some());
        assert_eq!(identity(&first), identity(&link));
        assert_ne!(identity(&first), identity(&copy));
        assert!(free_space(folder.path()).unwrap() > 0);
    }

    #[test]
    fn lists_a_destinations_media_and_every_name_in_it() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "Trips/A.jpg", b"1");
        write(folder.path(), "Trips/notes.txt", b"2");
        write(folder.path(), ".hidden/b.jpg", b"3");

        let found = walk(folder.path(), &|_| true).unwrap();

        assert_eq!(found.media.len(), 1);
        let notes = Path::new("trips").join("notes.txt");
        assert!(found.taken.contains(notes.to_str().unwrap()));
        assert_eq!(items(&found.media), [(false, vec![0])]);
    }

    #[test]
    fn names_the_server_and_share_of_a_network_path() {
        assert_eq!(
            server_of(Path::new(r"\\NAS\Media\a.jpg")),
            Some(Server {
                host: "nas".into(),
                share: "media".into()
            })
        );
        assert_eq!(server_of(Path::new(r"C:\a.jpg")), None);
    }
}