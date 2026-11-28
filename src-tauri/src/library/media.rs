//! Which files are media, and what can be read cheaply from their headers.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek};
use std::path::Path;

use chrono::NaiveDate;
use exif::{In, Tag, Value};
use image::{ImageFormat, ImageReader};
use serde::Serialize;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{shell, streams};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Photo,
    Video,
    Audio,
    /// A stream's playlist or segment. Shown only as part of a stream.
    Part,
}

impl Kind {
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "heic" | "heif" => {
                Some(Self::Photo)
            }
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => Some(Self::Video),
            "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "opus" => Some(Self::Audio),
            other => streams::EXTENSIONS.contains(&other).then_some(Self::Part),
        }
    }

    pub fn to_db(self) -> i64 {
        match self {
            Self::Photo => 0,
            Self::Video => 1,
            Self::Audio => 2,
            Self::Part => 3,
        }
    }

    pub fn from_db(value: i64) -> Self {
        match value {
            1 => Self::Video,
            2 => Self::Audio,
            3 => Self::Part,
            _ => Self::Photo,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Header {
    /// Size as displayed, after applying the camera's rotation.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A segment that cannot be played on its own.
    pub piece: bool,
    /// The length of a video or sound in milliseconds.
    pub duration: Option<i64>,
    /// When the photo was taken, in milliseconds. EXIF has no time zone, so
    /// the camera's clock time is used as if it were UTC.
    pub taken: Option<i64>,
}

#[derive(Default)]
pub struct Exif {
    pub orientation: u8,
    pub taken: Option<i64>,
}

const NO_EXIF: Exif = Exif {
    orientation: 1,
    taken: None,
};

fn open(path: &Path) -> Option<BufReader<File>> {
    File::open(path).ok().map(BufReader::new)
}

pub fn read_exif(path: &Path) -> Exif {
    open(path).map_or(NO_EXIF, |mut file| exif_from(&mut file))
}

fn exif_from(file: &mut (impl BufRead + Seek)) -> Exif {
    exif::Reader::new()
        .read_from_container(file)
        .map_or(NO_EXIF, |data| details_in(&data))
}

fn details_in(data: &exif::Exif) -> Exif {
    let mut result = NO_EXIF;
    if let Some(value) = data
        .get_field(Tag::Orientation, In::PRIMARY)
        .and_then(|field| field.value.get_uint(0))
        .filter(|value| (1..=8).contains(value))
    {
        result.orientation = value as u8;
    }
    let date = data
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .or_else(|| data.get_field(Tag::DateTime, In::PRIMARY));
    if let Some(Value::Ascii(lines)) = date.map(|field| &field.value) {
        result.taken = lines.first().and_then(|line| parse_exif_date(line));
    }
    result
}

fn parse_exif_date(text: &[u8]) -> Option<i64> {
    let date = exif::DateTime::from_ascii(text).ok()?;
    // Cameras write zeros when their clock was never set.
    if date.year == 0 {
        return None;
    }
    let date = NaiveDate::from_ymd_opt(date.year.into(), date.month.into(), date.day.into())?
        .and_hms_opt(date.hour.into(), date.minute.into(), date.second.into())?;
    Some(date.and_utc().timestamp_millis())
}

/// True for photos only Windows' own codecs can open.
pub fn is_heic(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("heic") || extension.eq_ignore_ascii_case("heif")
    })
}

/// The picture's stored size, from a file that may have been read already.
fn dimensions(path: &Path, mut file: BufReader<File>) -> Option<(u32, u32)> {
    file.rewind().ok()?;
    let mut reader = ImageReader::new(file);
    // The contents decide the format; the name only helps if they do not.
    if let Ok(format) = ImageFormat::from_path(path) {
        reader.set_format(format);
    }
    reader.with_guessed_format().ok()?.into_dimensions().ok()
}

/// A JPEG's EXIF details and stored size, both of which come before its picture
/// data, so only that part is read. The image library would read the whole file
/// to find the size, and the EXIF library would to find that there is none.
fn read_jpeg(file: &mut (impl BufRead + Seek)) -> (Exif, Option<(u32, u32)>) {
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX);
    let mut decoder = JpegDecoder::new_with_options(file, options);
    let complete = decoder.decode_headers().is_ok();
    let size = decoder
        .dimensions()
        .filter(|_| complete)
        .map(|(width, height)| (width as u32, height as u32));
    // The EXIF may have been read even if a later header is broken.
    let exif = decoder
        .exif()
        .and_then(|data| exif::Reader::new().read_raw(data.clone()).ok())
        .map_or(NO_EXIF, |data| details_in(&data));
    (exif, size)
}

fn is_jpeg(file: &mut impl BufRead) -> bool {
    file.fill_buf()
        .is_ok_and(|start| start.starts_with(&[0xff, 0xd8]))
}

/// A photo's EXIF details and stored size. It is opened once, as every opening
/// is a request on a network drive.
fn read_photo(path: &Path) -> (Exif, Option<(u32, u32)>) {
    let file = open(path);
    if is_heic(path) {
        let exif = file.map_or(NO_EXIF, |mut file| exif_from(&mut file));
        let found = shell::details(path, false);
        return (exif, found.width.zip(found.height));
    }
    let Some(mut file) = file else {
        return (NO_EXIF, None);
    };
    if is_jpeg(&mut file) {
        return read_jpeg(&mut file);
    }
    let exif = exif_from(&mut file);
    (exif, dimensions(path, file))
}

/// Reads details without decoding the picture. Unsupported files return nothing.
pub fn read_header(path: &Path, kind: Kind) -> Header {
    // Pieces are often tiny and cannot be read alone.
    if kind != Kind::Photo && streams::is_piece(path) {
        return Header {
            piece: true,
            ..Header::default()
        };
    }
    if kind == Kind::Part {
        return Header::default();
    }
    if kind == Kind::Audio {
        return Header {
            duration: shell::details(path, true).duration,
            ..Header::default()
        };
    }
    if kind == Kind::Video {
        let found = shell::details(path, true);
        let (width, height) = if found.rotation % 180 == 90 {
            (found.height, found.width)
        } else {
            (found.width, found.height)
        };
        return Header {
            width,
            height,
            duration: found.duration,
            taken: found.recorded,
            piece: false,
        };
    }
    let (exif, size) = read_photo(path);
    let (width, height) = match size {
        Some((width, height)) if exif.orientation >= 5 => (Some(height), Some(width)),
        Some((width, height)) => (Some(width), Some(height)),
        None => (None, None),
    };
    Header {
        width,
        height,
        duration: None,
        taken: exif.taken,
        piece: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_supported_types_in_any_case() {
        assert_eq!(Kind::from_path(Path::new("a.JPG")), Some(Kind::Photo));
        assert_eq!(Kind::from_path(Path::new("a.heic")), Some(Kind::Photo));
        assert_eq!(Kind::from_path(Path::new("a.MoV")), Some(Kind::Video));
        assert_eq!(Kind::from_path(Path::new("a.Opus")), Some(Kind::Audio));
        assert_eq!(Kind::from_path(Path::new("a.m3u8")), Some(Kind::Part));
        assert_eq!(Kind::from_path(Path::new("a.arw")), None);
        assert_eq!(Kind::from_path(Path::new("jpg")), None);
    }

    #[test]
    fn reads_a_photos_size_by_its_contents_after_looking_for_exif() {
        let dir = tempfile::tempdir().unwrap();
        for (name, format) in [
            ("a.jpg", ImageFormat::Jpeg),
            ("a.png", ImageFormat::Png),
            // Named for another format than it holds.
            ("png.jpg", ImageFormat::Png),
        ] {
            let path = dir.path().join(name);
            image::RgbImage::new(30, 20)
                .save_with_format(&path, format)
                .unwrap();

            let header = read_header(&path, Kind::Photo);

            assert_eq!(
                (header.width, header.height),
                (Some(30), Some(20)),
                "{name}"
            );
        }
    }

    /// A large noisy JPEG with an EXIF block that turns it on its side, or none.
    fn jpeg(with_exif: bool) -> Vec<u8> {
        let mut seed = 1u32;
        let image = image::RgbImage::from_fn(1200, 800, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            image::Rgb(seed.to_be_bytes()[..3].try_into().unwrap())
        });
        let mut bytes = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Jpeg)
            .unwrap();
        if with_exif {
            // "Exif", then a little-endian TIFF block with one entry:
            // orientation 6.
            let block = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
            let mut segment = vec![0xff, 0xe1];
            segment.extend((block.len() as u16 + 2).to_be_bytes());
            segment.extend(block);
            bytes.splice(2..2, segment);
        }
        bytes
    }

    /// Counts the bytes taken from the file.
    struct Counted(
        std::io::Cursor<Vec<u8>>,
        std::rc::Rc<std::cell::Cell<usize>>,
    );

    impl std::io::Read for Counted {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let read = self.0.read(into)?;
            self.1.set(self.1.get() + read);
            Ok(read)
        }
    }

    impl Seek for Counted {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(to)
        }
    }

    #[test]
    fn reads_only_the_start_of_a_jpeg_with_or_without_exif() {
        for with_exif in [true, false] {
            let bytes = jpeg(with_exif);
            let length = bytes.len();
            assert!(length > 500_000, "{length}");
            let taken = std::rc::Rc::default();
            let mut file = BufReader::new(Counted(
                std::io::Cursor::new(bytes),
                std::rc::Rc::clone(&taken),
            ));

            assert!(is_jpeg(&mut file));
            let (exif, size) = read_jpeg(&mut file);

            assert_eq!(size, Some((1200, 800)));
            assert_eq!(exif.orientation, if with_exif { 6 } else { 1 });
            assert!(taken.get() <= 32 * 1024, "read {} of {length}", taken.get());
        }
    }

    #[test]
    fn a_turned_or_broken_jpeg_is_reported_as_before() {
        let dir = tempfile::tempdir().unwrap();
        let turned = dir.path().join("turned.jpg");
        std::fs::write(&turned, jpeg(true)).unwrap();
        let broken = dir.path().join("broken.jpg");
        std::fs::write(&broken, [0xff, 0xd8, 0xff, 0xe0, 0x00]).unwrap();

        let header = read_header(&turned, Kind::Photo);
        assert_eq!((header.width, header.height), (Some(800), Some(1200)));
        assert_eq!(read_exif(&turned).orientation, 6);
        assert_eq!(read_header(&broken, Kind::Photo), Header::default());
    }

    #[test]
    fn converts_exif_dates() {
        assert_eq!(parse_exif_date(b"1970:01:02 00:00:00"), Some(86_400_000));
        assert_eq!(
            parse_exif_date(b"2024:02:29 12:30:15"),
            Some(1_709_209_815_000)
        );
        assert_eq!(parse_exif_date(b"0000:00:00 00:00:00"), None);
        assert_eq!(parse_exif_date(b"not a date"), None);
    }
}