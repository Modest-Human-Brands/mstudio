//! Which files are media, and what can be read cheaply from their headers.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use chrono::NaiveDate;
use exif::{In, Tag, Value};
use image::ImageReader;
use serde::Serialize;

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

pub fn read_exif(path: &Path) -> Exif {
    let mut result = Exif {
        orientation: 1,
        taken: None,
    };
    let Ok(file) = File::open(path) else {
        return result;
    };
    let Ok(data) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) else {
        return result;
    };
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
    let exif = read_exif(path);
    let size = if is_heic(path) {
        let found = shell::details(path, false);
        found.width.zip(found.height)
    } else {
        ImageReader::open(path)
            .and_then(ImageReader::with_guessed_format)
            .ok()
            .and_then(|reader| reader.into_dimensions().ok())
    };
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