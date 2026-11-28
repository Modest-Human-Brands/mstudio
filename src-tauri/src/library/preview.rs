//! Serves the files of the item open in the viewer, at `media://` addresses
//! (`http://media.localhost` on Windows). An address spells out a file's whole
//! path, so the relative references in a stream's playlists lead to the right
//! files. Only the open item's own files are ever sent.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use http_range::HttpRange;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use tauri::http::{Method, Request, Response, StatusCode, header};

pub const PROTOCOL: &str = "media";

/// Left as they are in an address.
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// A player asking for "everything from here" gets this much, then asks again.
const OPEN_ENDED: u64 = 4 * 1024 * 1024;
/// The most sent in one reply.
const LARGEST: u64 = 256 * 1024 * 1024;

/// A path as the parts of an address.
fn parts(path: &Path) -> Vec<String> {
    path.components()
        .filter(|part| !matches!(part, Component::RootDir))
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect()
}

/// The item open in the viewer.
#[derive(Default)]
pub struct Opened {
    id: i64,
    /// Each file by its address, in one letter case, as Windows ignores it.
    files: HashMap<String, PathBuf>,
}

impl Opened {
    pub fn new<'a>(id: i64, files: impl IntoIterator<Item = &'a Path>) -> Self {
        Self {
            id,
            files: files
                .into_iter()
                .map(|path| (parts(path).join("/").to_lowercase(), path.to_path_buf()))
                .collect(),
        }
    }

    /// The address of one of the files, after the protocol's own.
    pub fn address(&self, path: &Path) -> String {
        let encoded: Vec<String> = parts(path)
            .iter()
            .map(|part| utf8_percent_encode(part, SEGMENT).to_string())
            .collect();
        format!("{}/{}", self.id, encoded.join("/"))
    }

    fn find(&self, address: &str) -> Option<&Path> {
        let (id, rest) = address.trim_start_matches('/').split_once('/')?;
        if id.parse() != Ok(self.id) {
            return None;
        }
        let wanted = percent_decode_str(rest).decode_utf8().ok()?.to_lowercase();
        self.files.get(&wanted).map(PathBuf::as_path)
    }
}

fn content_type(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    // `mime_guess` has no type for some of these, or one players do not know.
    let known = match extension.as_str() {
        "m3u8" => "application/vnd.apple.mpegurl",
        "ts" => "video/mp2t",
        "m4s" | "cmfv" => "video/iso.segment",
        "m4a" | "cmfa" => "audio/mp4",
        "cmft" => "application/mp4",
        // Chromium plays these when they are not called QuickTime.
        "mov" | "m4v" => "video/mp4",
        _ => {
            return mime_guess::from_ext(&extension)
                .first_or_octet_stream()
                .to_string();
        }
    };
    known.to_string()
}

fn reply(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        // Only this app's own window can reach the protocol.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "range")
        .header(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "content-length, content-range, accept-ranges",
        )
        .header(header::CACHE_CONTROL, "no-store")
}

fn empty(status: StatusCode) -> Response<Vec<u8>> {
    reply(status).body(Vec::new()).expect("a valid reply")
}

fn read(path: &Path, start: u64, count: u64) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut body = Vec::with_capacity(count as usize);
    file.take(count).read_to_end(&mut body)?;
    Ok(body)
}

/// The reply to one request. Files are only read.
pub fn answer<T>(opened: Option<&Opened>, request: &Request<T>) -> Response<Vec<u8>> {
    if request.method() == Method::OPTIONS {
        return empty(StatusCode::NO_CONTENT);
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return empty(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Some(path) = opened.and_then(|opened| opened.find(request.uri().path())) else {
        return empty(StatusCode::NOT_FOUND);
    };
    let Ok(length) = std::fs::metadata(path).map(|metadata| metadata.len()) else {
        return empty(StatusCode::NOT_FOUND);
    };
    let base = |status| {
        reply(status)
            .header(header::CONTENT_TYPE, content_type(path))
            .header(header::ACCEPT_RANGES, "bytes")
    };
    if request.method() == Method::HEAD {
        return base(StatusCode::OK)
            .header(header::CONTENT_LENGTH, length)
            .body(Vec::new())
            .expect("a valid reply");
    }

    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    let (status, start, count) = match range {
        None if length > LARGEST => return empty(StatusCode::PAYLOAD_TOO_LARGE),
        None => (StatusCode::OK, 0, length),
        Some(range) => {
            let first = HttpRange::parse(range, length)
                .ok()
                .and_then(|ranges| ranges.first().copied());
            let Some(first) = first else {
                return reply(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{length}"))
                    .body(Vec::new())
                    .expect("a valid reply");
            };
            let limit = if range.trim_end().ends_with('-') {
                OPEN_ENDED
            } else {
                LARGEST
            };
            (
                StatusCode::PARTIAL_CONTENT,
                first.start,
                first.length.min(limit),
            )
        }
    };
    let Ok(body) = read(path, start, count) else {
        return empty(StatusCode::NOT_FOUND);
    };
    let mut response = base(status).header(header::CONTENT_LENGTH, body.len());
    if status == StatusCode::PARTIAL_CONTENT {
        let last = start + (body.len() as u64).saturating_sub(1);
        response = response.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{last}/{length}"),
        );
    }
    response.body(body).expect("a valid reply")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn get(opened: &Opened, address: &str, range: Option<&str>) -> Response<Vec<u8>> {
        let mut request = Request::builder().uri(format!("http://media.localhost/{address}"));
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        answer(Some(opened), &request.body(()).unwrap())
    }

    #[test]
    fn serves_the_open_items_files_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("My show #1");
        fs::create_dir_all(folder.join("720")).unwrap();
        let master = folder.join("master.m3u8");
        let segment = folder.join("720").join("Seg 1.ts");
        let other = folder.join("secret.txt");
        fs::write(&master, "#EXTM3U").unwrap();
        fs::write(&segment, "0123456789").unwrap();
        fs::write(&other, "private").unwrap();
        let opened = Opened::new(7, [master.as_path(), segment.as_path()]);

        let head = opened.address(&master);
        let reply = get(&opened, &head, None);
        assert_eq!(reply.status(), StatusCode::OK);
        assert_eq!(reply.body(), b"#EXTM3U");
        assert_eq!(
            reply.headers()[header::CONTENT_TYPE],
            "application/vnd.apple.mpegurl"
        );

        // A player resolves a playlist's references against its address, and
        // the letter case may differ from the file's.
        let base = head.rsplit_once('/').unwrap().0;
        let reply = get(&opened, &format!("{base}/720/seg%201.ts"), None);
        assert_eq!(reply.body(), b"0123456789");

        for address in [
            opened.address(&other),
            format!("{base}/720/../secret.txt"),
            format!("{base}/%2E%2E/secret.txt"),
            head.replacen('7', "8", 1),
        ] {
            assert_eq!(
                get(&opened, &address, None).status(),
                StatusCode::NOT_FOUND,
                "{address}"
            );
        }
        let closed = Request::builder()
            .uri(format!("http://media.localhost/{head}"))
            .body(())
            .unwrap();
        assert_eq!(answer(None, &closed).status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn sends_the_part_of_a_file_that_is_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        fs::write(&path, "0123456789").unwrap();
        let opened = Opened::new(1, [path.as_path()]);
        let address = opened.address(&path);

        let reply = get(&opened, &address, Some("bytes=2-4"));
        assert_eq!(reply.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(reply.body(), b"234");
        assert_eq!(reply.headers()[header::CONTENT_RANGE], "bytes 2-4/10");

        let rest = get(&opened, &address, Some("bytes=7-"));
        assert_eq!(rest.body(), b"789");

        let past = get(&opened, &address, Some("bytes=20-30"));
        assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    }
}