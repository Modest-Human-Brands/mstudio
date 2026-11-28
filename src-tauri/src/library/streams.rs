//! Adaptive streams (HLS and DASH). A stream is many files: playlists, one set
//! per quality, and often thousands of small pieces. The library shows it as
//! one item. Playlists are only read from the source being scanned, and no
//! address in them is ever fetched.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use m3u8_rs::Playlist;

mod dash;

/// Extensions that are only ever parts of a stream, or its playlist.
pub const EXTENSIONS: [&str; 8] = ["m3u8", "mpd", "ts", "m4s", "cmfv", "cmfa", "cmft", "vtt"];

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// True for a file that cannot be played on its own. Only a few bytes are read.
pub fn is_piece(path: &Path) -> bool {
    match extension(path).as_str() {
        "m4s" | "cmfv" | "cmfa" => true,
        // `.ts` is also what TypeScript files are called.
        "ts" => is_transport_stream(path).unwrap_or(false),
        "mp4" | "m4v" | "m4a" | "mov" => is_mp4_piece(path).unwrap_or(false),
        _ => false,
    }
}

/// MPEG-TS is made of 188-byte packets that each start with the same byte.
fn is_transport_stream(path: &Path) -> std::io::Result<bool> {
    let mut start = [0u8; 377];
    File::open(path)?.read_exact(&mut start)?;
    Ok([0, 188, 376].iter().all(|at| start[*at] == 0x47))
}

/// Walks the top-level boxes of an MP4, reading only their headers. An initial
/// segment describes fragments but holds none; a media segment is a fragment
/// without that description. A fragmented MP4 that has both is a whole video.
fn is_mp4_piece(path: &Path) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut at = 0u64;
    let mut fragmented = false;
    // A whole file reaches its data within a few boxes.
    for index in 0..32 {
        if at + 8 > length {
            break;
        }
        file.seek(SeekFrom::Start(at))?;
        let mut header = [0u8; 8];
        file.read_exact(&mut header)?;
        let mut size = u64::from(u32::from_be_bytes([
            header[0], header[1], header[2], header[3],
        ]));
        let mut head = 8;
        if size == 1 {
            let mut large = [0u8; 8];
            file.read_exact(&mut large)?;
            size = u64::from_be_bytes(large);
            head = 16;
        }
        match &header[4..] {
            // Only a media segment starts like this.
            b"styp" | b"moof" if index == 0 => return Ok(true),
            b"mdat" | b"moof" => return Ok(false),
            b"moov" => {
                fragmented = has_box(&mut file, at + head, at.saturating_add(size), b"mvex")?
            }
            _ => {}
        }
        if size < head {
            break;
        }
        at = at.saturating_add(size);
    }
    Ok(fragmented)
}

fn has_box(file: &mut File, mut at: u64, end: u64, wanted: &[u8; 4]) -> std::io::Result<bool> {
    for _ in 0..64 {
        if at + 8 > end {
            break;
        }
        file.seek(SeekFrom::Start(at))?;
        let mut header = [0u8; 8];
        file.read_exact(&mut header)?;
        if &header[4..] == wanted {
            return Ok(true);
        }
        let size = u64::from(u32::from_be_bytes([
            header[0], header[1], header[2], header[3],
        ]));
        if size < 8 {
            break;
        }
        at += size;
    }
    Ok(false)
}

/// An indexed file that may belong to a stream.
#[derive(Debug)]
pub struct Candidate {
    pub id: i64,
    pub path: PathBuf,
    pub piece: bool,
    pub cloud: bool,
}

/// One stream, shown as the file `head`.
#[derive(Debug, Default, PartialEq)]
pub struct Group {
    pub head: i64,
    /// Every other file of the stream.
    pub parts: Vec<i64>,
    pub title: String,
    /// Such as "1080p", best first.
    pub qualities: Vec<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<i64>,
    /// No playlist says how these pieces fit together.
    pub incomplete: bool,
    /// Files that together hold a picture to make a thumbnail from: one file,
    /// or an initial segment followed by a media segment.
    pub preview: Vec<i64>,
}

/// What one quality of a stream refers to.
#[derive(Debug, Default)]
pub struct Rendition {
    pub size: Option<(u32, u32)>,
    /// Paths relative to the playlist's folder. `*` stands for digits.
    pub files: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Manifest {
    pub renditions: Vec<Rendition>,
    pub duration: Option<i64>,
    /// An HLS playlist that lists other playlists.
    pub master: bool,
}

/// None for anything that is not a stream's playlist. A list of songs also
/// ends in `.m3u8`, but has none of the tags a stream needs.
pub fn parse(path: &Path, text: &str) -> Option<Manifest> {
    if extension(path) == "mpd" {
        return dash::parse(text);
    }
    if !text.contains("#EXT-X-STREAM-INF") && !text.contains("#EXT-X-TARGETDURATION") {
        return None;
    }
    match m3u8_rs::parse_playlist_res(text.as_bytes()).ok()? {
        Playlist::MasterPlaylist(list) => {
            let mut renditions: Vec<Rendition> = list
                .variants
                .iter()
                .map(|variant| Rendition {
                    size: variant
                        .resolution
                        .filter(|_| !variant.is_i_frame)
                        .and_then(|size| {
                            Some((size.width.try_into().ok()?, size.height.try_into().ok()?))
                        }),
                    files: vec![variant.uri.clone()],
                })
                .collect();
            renditions.extend(list.alternatives.into_iter().filter_map(|media| {
                media.uri.map(|uri| Rendition {
                    size: None,
                    files: vec![uri],
                })
            }));
            Some(Manifest {
                renditions,
                duration: None,
                master: true,
            })
        }
        Playlist::MediaPlaylist(list) => {
            let seconds: f64 = list.segments.iter().map(|s| f64::from(s.duration)).sum();
            let mut files = Vec::new();
            for segment in list.segments {
                if let Some(map) = segment.map {
                    files.push(map.uri);
                }
                files.push(segment.uri);
            }
            Some(Manifest {
                renditions: vec![Rendition { size: None, files }],
                duration: (seconds > 0.0).then_some((seconds * 1000.0) as i64),
                master: false,
            })
        }
    }
}

/// A path in one spelling. Windows ignores letter case.
fn key(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

/// Where a reference in a playlist points, or None if it is not a local file
/// next to or below what the playlist can name.
fn resolve(folder: &str, reference: &str) -> Option<String> {
    let reference = reference.split(['?', '#']).next()?;
    if reference.is_empty()
        || reference.contains("://")
        || reference.starts_with("data:")
        || reference.starts_with('/')
    {
        return None;
    }
    let reference = key(&reference.replace("%20", " "));
    let mut parts: Vec<&str> = folder.split('/').collect();
    for part in reference.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// True if `name` fits `pattern`, where each `*` stands for one or more digits.
fn fits(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((before, after)) => name.strip_prefix(before).is_some_and(|rest| {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            (1..=digits).any(|taken| fits(after, &rest[taken..]))
        }),
    }
}

fn matching(files: &BTreeMap<String, usize>, pattern: &str) -> Vec<usize> {
    let Some(star) = pattern.find('*') else {
        return files.get(pattern).copied().into_iter().collect();
    };
    let prefix = &pattern[..star];
    let mut found: Vec<(&String, usize)> = files
        .range(prefix.to_string()..)
        .take_while(|(name, _)| name.starts_with(prefix))
        .filter(|(name, _)| fits(pattern, name))
        .map(|(name, index)| (name, *index))
        .collect();
    // Segment 9 comes before segment 10.
    found.sort_by_key(|(name, _)| (name.len(), name.as_str()));
    found.into_iter().map(|(_, index)| index).collect()
}

fn root(parents: &mut [usize], mut index: usize) -> usize {
    while parents[index] != index {
        parents[index] = parents[parents[index]];
        index = parents[index];
    }
    index
}

/// "1080p", from the shorter side.
fn quality((width, height): (u32, u32)) -> (u32, String) {
    let side = width.min(height);
    (side, format!("{side}p"))
}

/// A playlist's name often says nothing, so its folder's name is used instead.
fn title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let general = [
        "master",
        "index",
        "playlist",
        "manifest",
        "main",
        "stream",
        "prog_index",
    ];
    let folder = path.parent().and_then(Path::file_name);
    match folder {
        Some(folder) if general.contains(&stem.to_ascii_lowercase().as_str()) => {
            folder.to_string_lossy().into_owned()
        }
        _ => stem.into_owned(),
    }
}

struct Listed {
    index: usize,
    manifest: Manifest,
    /// The files each rendition names, in playlist order.
    found: Vec<Vec<usize>>,
}

/// Up to two files to make a thumbnail from.
fn preview_of(candidates: &[Candidate], files: &[usize]) -> Vec<i64> {
    let local: Vec<usize> = files
        .iter()
        .copied()
        .filter(|index| !candidates[*index].cloud)
        .collect();
    let Some(&first) = local.first() else {
        return Vec::new();
    };
    // An initial segment needs the segment after it; other files stand alone.
    let path = &candidates[first].path;
    let needs_next = candidates[first].piece && extension(path) != "ts";
    let second = local.iter().copied().find(|index| *index != first);
    match second {
        Some(second) if needs_next => vec![candidates[first].id, candidates[second].id],
        _ => vec![candidates[first].id],
    }
}

/// Finds the streams among a source's files. `read` returns a playlist's text.
pub fn group(candidates: &[Candidate], read: impl Fn(&Path) -> Option<String>) -> Vec<Group> {
    let keys: Vec<String> = candidates
        .iter()
        .map(|file| key(&file.path.to_string_lossy()))
        .collect();
    let files: BTreeMap<String, usize> = keys
        .iter()
        .enumerate()
        .map(|(index, key)| (key.clone(), index))
        .collect();

    let mut listed: Vec<Listed> = Vec::new();
    for (index, file) in candidates.iter().enumerate() {
        if file.cloud || !["m3u8", "mpd"].contains(&extension(&file.path).as_str()) {
            continue;
        }
        let Some(manifest) = read(&file.path).and_then(|text| parse(&file.path, &text)) else {
            continue;
        };
        let folder = keys[index]
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        let found = manifest
            .renditions
            .iter()
            .map(|rendition| {
                rendition
                    .files
                    .iter()
                    .filter_map(|reference| resolve(folder, reference))
                    .flat_map(|path| matching(&files, &path))
                    .collect()
            })
            .collect();
        listed.push(Listed {
            index,
            manifest,
            found,
        });
    }

    // Playlists that share any file belong to the same stream.
    let mut parents: Vec<usize> = (0..candidates.len()).collect();
    for list in &listed {
        for &other in list.found.iter().flatten() {
            let (a, b) = (root(&mut parents, list.index), root(&mut parents, other));
            parents[a] = b;
        }
    }
    let by_index: HashMap<usize, &Listed> = listed.iter().map(|list| (list.index, list)).collect();
    let mut components: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for list in &listed {
        for index in std::iter::once(list.index).chain(list.found.iter().flatten().copied()) {
            let top = root(&mut parents, index);
            components.entry(top).or_default().insert(index);
        }
    }

    let mut groups = Vec::new();
    let mut claimed = vec![false; candidates.len()];
    for members in components.into_values() {
        // Playlists naming nothing but each other, or only web addresses.
        if members.iter().all(|index| by_index.contains_key(index)) {
            continue;
        }
        let lists: Vec<&Listed> = members
            .iter()
            .filter_map(|index| by_index.get(index).copied())
            .collect();
        // The item stands for the best playlist: an HLS master, then DASH.
        let Some(head) = lists.iter().min_by_key(|list| {
            let dash = extension(&candidates[list.index].path) == "mpd";
            let rank = match (list.manifest.master, dash) {
                (true, _) => 0,
                (_, true) => 1,
                _ => 2,
            };
            (rank, &keys[list.index])
        }) else {
            continue;
        };

        let mut sizes: Vec<(u32, u32)> = lists
            .iter()
            .flat_map(|list| list.manifest.renditions.iter().filter_map(|r| r.size))
            .collect();
        sizes.sort_by_key(|size| std::cmp::Reverse(quality(*size).0));
        let mut qualities: Vec<String> = sizes.iter().map(|size| quality(*size).1).collect();
        qualities.dedup();

        // The best quality's files, following a master to its media playlist.
        let best = lists
            .iter()
            .flat_map(|list| list.manifest.renditions.iter().zip(&list.found))
            .filter(|(_, found)| !found.is_empty())
            .max_by_key(|(rendition, _)| rendition.size.map_or(0, |size| quality(size).0));
        let mut chosen: Vec<usize> = best.map(|(_, found)| found.clone()).unwrap_or_default();
        if let Some(list) = chosen.first().and_then(|index| by_index.get(index)) {
            chosen = list.found.iter().flatten().copied().collect();
        }
        chosen.retain(|index| {
            !by_index.contains_key(index) && extension(&candidates[*index].path) != "vtt"
        });

        for &index in &members {
            claimed[index] = true;
        }
        groups.push(Group {
            head: candidates[head.index].id,
            parts: members
                .iter()
                .filter(|index| **index != head.index)
                .map(|index| candidates[*index].id)
                .collect(),
            title: title(&candidates[head.index].path),
            qualities,
            width: sizes.first().map(|size| size.0),
            height: sizes.first().map(|size| size.1),
            duration: lists.iter().filter_map(|list| list.manifest.duration).max(),
            incomplete: false,
            preview: preview_of(candidates, &chosen),
        });
    }

    // Pieces no playlist claims: one item for each folder.
    let mut folders: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, file) in candidates.iter().enumerate() {
        if file.piece && !claimed[index] {
            let folder = keys[index]
                .rsplit_once('/')
                .map_or("", |(folder, _)| folder);
            folders.entry(folder).or_default().push(index);
        }
    }
    for mut members in folders.into_values() {
        members.sort_by_key(|index| (keys[*index].len(), &keys[*index]));
        let head = members[0];
        let of = |wanted: &[&str]| {
            members
                .iter()
                .copied()
                .find(|index| wanted.contains(&extension(&candidates[*index].path).as_str()))
        };
        // A whole transport stream segment can be shown; other pieces need
        // an initial segment first.
        let chosen: Vec<usize> = match of(&["ts"]) {
            Some(segment) => vec![segment],
            None => of(&["mp4", "m4v", "m4a", "mov"])
                .into_iter()
                .chain(of(&["m4s", "cmfv"]))
                .collect(),
        };
        let folder = candidates[head].path.parent().and_then(Path::file_name);
        groups.push(Group {
            head: candidates[head].id,
            parts: members[1..]
                .iter()
                .map(|index| candidates[*index].id)
                .collect(),
            title: folder.unwrap_or_default().to_string_lossy().into_owned(),
            incomplete: true,
            preview: preview_of(candidates, &chosen),
            ..Group::default()
        });
    }
    groups
}

#[cfg(test)]
mod tests;