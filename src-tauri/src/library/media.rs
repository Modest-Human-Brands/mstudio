//! Which files are media, and what can be read cheaply from their headers.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use exif::{In, Tag, Value};
use image::ImageReader;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Photo,
    Video,
}

impl Kind {
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "heic" | "heif" => {
                Some(Self::Photo)
            }
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => Some(Self::Video),
            _ => None,
        }
    }

    pub fn to_db(self) -> i64 {
        match self {
            Self::Photo => 0,
            Self::Video => 1,
        }
    }

    pub fn from_db(value: i64) -> Self {
        if value == 1 { Self::Video } else { Self::Photo }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Header {
    /// Size as displayed, after applying the camera's rotation.
    pub width: Option<u32>,
    pub height: Option<u32>,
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
    if date.year == 0 || !(1..=12).contains(&date.month) || !(1..=31).contains(&date.day) {
        return None;
    }
    // Days since 1970-01-01, using Howard Hinnant's civil calendar algorithm.
    let year = i64::from(date.year) - i64::from(date.month <= 2);
    let month = i64::from(date.month);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(date.day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let seconds = days * 86_400
        + i64::from(date.hour) * 3_600
        + i64::from(date.minute) * 60
        + i64::from(date.second);
    Some(seconds * 1_000)
}

/// Reads only the start of a photo. Videos and unsupported formats return nothing.
pub fn read_header(path: &Path, kind: Kind) -> Header {
    if kind != Kind::Photo {
        return Header::default();
    }
    let exif = read_exif(path);
    let size = ImageReader::open(path)
        .and_then(ImageReader::with_guessed_format)
        .ok()
        .and_then(|reader| reader.into_dimensions().ok());
    let (width, height) = match size {
        Some((width, height)) if exif.orientation >= 5 => (Some(height), Some(width)),
        Some((width, height)) => (Some(width), Some(height)),
        None => (None, None),
    };
    Header {
        width,
        height,
        taken: exif.taken,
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