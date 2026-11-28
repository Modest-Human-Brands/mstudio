//! Photo thumbnails, cached as JPEG outside the user's folders.

use std::fs;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageReader, Rgb, RgbImage};

use super::media;

const MAX_WIDTH: u32 = 480;
const MAX_HEIGHT: u32 = 720;
const QUALITY: u8 = 80;
/// Shown behind transparent pixels. Matches the card background.
const BACKGROUND: [u8; 3] = [0x14, 0x12, 0x1a];

pub fn cache_path(cache: &Path, id: i64, size: i64, modified: i64) -> PathBuf {
    cache.join(format!("{id}-{modified}-{size}.jpg"))
}

/// Writes the thumbnail of `source` to `target`.
pub fn create(source: &Path, target: &Path) -> Result<(), String> {
    let reader = ImageReader::open(source)
        .and_then(ImageReader::with_guessed_format)
        .map_err(|error| error.to_string())?;
    let mut image = reader.decode().map_err(|error| error.to_string())?;
    if let Some(orientation) = Orientation::from_exif(media::read_exif(source).orientation) {
        image.apply_orientation(orientation);
    }
    if image.width() > MAX_WIDTH || image.height() > MAX_HEIGHT {
        image = image.thumbnail(MAX_WIDTH, MAX_HEIGHT);
    }

    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, QUALITY)
        .encode_image(&flatten(&image))
        .map_err(|error| error.to_string())?;

    // Write elsewhere first, so a half-written file is never shown.
    let partial = target.with_extension("part");
    fs::write(&partial, bytes).map_err(|error| error.to_string())?;
    fs::rename(&partial, target).map_err(|error| error.to_string())
}

fn flatten(image: &DynamicImage) -> RgbImage {
    let rgba = image.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let pixel = rgba.get_pixel(x, y);
        let alpha = u16::from(pixel[3]);
        Rgb(std::array::from_fn(|channel| {
            let front = u16::from(pixel[channel]) * alpha;
            let back = u16::from(BACKGROUND[channel]) * (255 - alpha);
            ((front + back) / 255) as u8
        }))
    })
}

/// Deletes the cached thumbnails of files that have left the index.
/// Only files inside `cache` are touched.
pub fn forget(cache: &Path, ids: &[i64]) {
    if ids.is_empty() {
        return;
    }
    let ids: std::collections::HashSet<i64> = ids.iter().copied().collect();
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let id = name
            .to_str()
            .and_then(|name| name.split_once('-'))
            .and_then(|(id, _)| id.parse().ok());
        if id.is_some_and(|id| ids.contains(&id)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    #[test]
    fn shrinks_large_photos_and_flattens_transparency() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("large.png");
        RgbaImage::from_pixel(2000, 1000, Rgba([255, 0, 0, 0]))
            .save(&source)
            .unwrap();
        let target = cache_path(dir.path(), 1, 2, 3);

        create(&source, &target).unwrap();

        let thumbnail = image::open(&target).unwrap().to_rgb8();
        assert_eq!(thumbnail.dimensions(), (480, 240));
        let pixel = thumbnail.get_pixel(10, 10);
        assert!(
            pixel[0] < 40,
            "transparent pixels use the background: {pixel:?}"
        );
    }

    #[test]
    fn does_not_enlarge_small_photos() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("small.png");
        RgbImage::new(20, 10).save(&source).unwrap();
        let target = dir.path().join("small.jpg");

        create(&source, &target).unwrap();

        assert_eq!(
            image::open(&target).unwrap().to_rgb8().dimensions(),
            (20, 10)
        );
    }

    #[test]
    fn reports_broken_files() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("broken.jpg");
        fs::write(&source, b"not a photo").unwrap();

        assert!(create(&source, &dir.path().join("out.jpg")).is_err());
    }

    #[test]
    fn forgets_only_the_given_thumbnails() {
        let dir = tempfile::tempdir().unwrap();
        let gone = cache_path(dir.path(), 1, 1, 1);
        let kept = cache_path(dir.path(), 11, 1, 1);
        fs::write(&gone, b"a").unwrap();
        fs::write(&kept, b"b").unwrap();

        forget(dir.path(), &[1]);

        assert!(!gone.exists() && kept.exists());
    }
}