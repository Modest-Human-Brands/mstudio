//! Videos and HEIC photos, read with the codecs Windows has installed. Windows
//! decides whether a video is decoded by the graphics card. Files are only read,
//! and nothing is added to Windows' own thumbnail cache or to the user's folders.

#[cfg(not(windows))]
use std::path::Path;

#[cfg(not(windows))]
use image::RgbaImage;

/// What Windows knows about a file without decoding its picture.
#[derive(Debug, Default, PartialEq)]
pub struct Details {
    /// As stored, before any rotation.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A video's rotation in degrees.
    pub rotation: u32,
    /// A video's length in milliseconds.
    pub duration: Option<i64>,
    /// When a video was recorded, as local clock time in milliseconds.
    pub recorded: Option<i64>,
}

#[cfg(not(windows))]
pub fn details(_: &Path, _video: bool) -> Details {
    Details::default()
}

#[cfg(not(windows))]
pub fn thumbnail(_: &Path, _size: u32) -> Result<RgbaImage, String> {
    Err("videos and HEIC photos need Windows".into())
}

#[cfg(not(windows))]
pub fn reveal(_: &Path) -> Result<(), String> {
    Err("showing a file in its folder needs Windows".into())
}

#[cfg(not(windows))]
pub fn open(_: &Path) -> Result<(), String> {
    Err("opening a file in another app needs Windows".into())
}

#[cfg(windows)]
pub use windows_codecs::{details, open, reveal, thumbnail};

#[cfg(windows)]
mod windows_codecs {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use image::RgbaImage;
    use windows::Win32::Foundation::{FILETIME, PROPERTYKEY};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetDIBits, GetObjectW,
        HBITMAP, ReleaseDC,
    };
    use windows::Win32::Storage::EnhancedStorage::{
        PKEY_Image_HorizontalSize, PKEY_Image_VerticalSize, PKEY_Media_DateEncoded,
        PKEY_Media_Duration, PKEY_Video_FrameHeight, PKEY_Video_FrameWidth, PKEY_Video_Orientation,
    };
    use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    use windows::Win32::System::Com::StructuredStorage::{
        PropVariantToFileTime, PropVariantToUInt64,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    };
    use windows::Win32::System::Variant::PSTF_UTC;
    use windows::Win32::UI::Shell::PropertiesSystem::{
        GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName,
    };
    use windows::Win32::UI::Shell::{
        ISharedBitmap, IShellItem, IThumbnailCache, LocalThumbnailCache,
        SHCreateItemFromParsingName, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
        WTS_ALPHATYPE, WTS_EXTRACTDONOTCACHE, WTSAT_ARGB,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    use super::Details;

    /// Difference between Windows' epoch (1601) and 1970, in 100 ns units.
    const EPOCH: i64 = 116_444_736_000_000_000;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    /// Each thread must start COM once before using it. It stays started for as
    /// long as the thread lives.
    fn start_com() {
        thread_local! {
            static STARTED: () = {
                // SAFETY: no pointer is passed. A failure here only means COM
                // was already started, or the calls below will report it.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            };
        }
        STARTED.with(|()| {});
    }

    fn number(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<u64> {
        // SAFETY: `store` is a live object and `key` points to a constant.
        let value = unsafe { store.GetValue(key) }.ok()?;
        // SAFETY: `value` was filled in by the call above. An empty value fails.
        unsafe { PropVariantToUInt64(&value) }
            .ok()
            .filter(|number| *number > 0)
    }

    fn local_time(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<i64> {
        // SAFETY: as in `number`.
        let value = unsafe { store.GetValue(key) }.ok()?;
        // SAFETY: `value` was filled in by the call above.
        let utc = unsafe { PropVariantToFileTime(&value, PSTF_UTC) }.ok()?;
        let mut local = FILETIME::default();
        // SAFETY: both point to valid FILETIME values.
        unsafe { FileTimeToLocalFileTime(&utc, &mut local) }.ok()?;
        let ticks = (i64::from(local.dwHighDateTime) << 32) | i64::from(local.dwLowDateTime);
        // Cameras that never had their clock set report 1904 or earlier.
        (ticks > EPOCH).then(|| (ticks - EPOCH) / 10_000)
    }

    /// Opens File Explorer on the file's folder with the file selected.
    pub fn reveal(path: &Path) -> Result<(), String> {
        start_com();
        let name = wide(path);
        let mut list = std::ptr::null_mut();
        // SAFETY: `name` ends in zero; `list` receives memory that is freed below.
        unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut list, 0, None) }
            .map_err(|_| "The file could not be found. Is its drive connected?".to_string())?;
        // SAFETY: `list` came from the call above and names one file.
        let opened = unsafe { SHOpenFolderAndSelectItems(list, None, 0) };
        // SAFETY: Windows allocated `list`, and nothing uses it after this.
        unsafe { CoTaskMemFree(Some(list.cast_const().cast())) };
        opened.map_err(|error| error.message())
    }

    /// Opens the file in the app Windows has set for its kind. Only call this
    /// with an indexed media file: Windows would run a program.
    pub fn open(path: &Path) -> Result<(), String> {
        start_com();
        let name = wide(path);
        // SAFETY: `name` ends in zero and outlives the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR::null(),
                PCWSTR(name.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // Windows reports success as a number above 32.
        if result.0 as usize > 32 {
            Ok(())
        } else {
            Err("Windows could not open this file in another app.".into())
        }
    }

    pub fn details(path: &Path, video: bool) -> Details {
        start_com();
        let name = wide(path);
        // SAFETY: `name` ends in zero and outlives the call.
        let store: windows::core::Result<IPropertyStore> =
            unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(name.as_ptr()), None, GPS_DEFAULT) };
        let Ok(store) = store else {
            return Details::default();
        };
        let size = |key| number(&store, key).and_then(|value| u32::try_from(value).ok());
        if !video {
            return Details {
                width: size(&PKEY_Image_HorizontalSize),
                height: size(&PKEY_Image_VerticalSize),
                ..Details::default()
            };
        }
        Details {
            width: size(&PKEY_Video_FrameWidth),
            height: size(&PKEY_Video_FrameHeight),
            rotation: size(&PKEY_Video_Orientation).unwrap_or(0),
            // Windows counts in units of 100 ns.
            duration: number(&store, &PKEY_Media_Duration).map(|ticks| (ticks / 10_000) as i64),
            recorded: local_time(&store, &PKEY_Media_DateEncoded),
        }
    }

    /// A picture of the file, already turned the right way up, no larger than
    /// `size` on its longer side.
    pub fn thumbnail(path: &Path, size: u32) -> Result<RgbaImage, String> {
        start_com();
        let name = wide(path);
        let message = |error: windows::core::Error| error.message();
        // SAFETY: `name` ends in zero and outlives the call.
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.map_err(message)?;
        // SAFETY: asks Windows for its own thumbnail service.
        let cache: IThumbnailCache =
            unsafe { CoCreateInstance(&LocalThumbnailCache, None, CLSCTX_INPROC_SERVER) }
                .map_err(message)?;
        let mut shared: Option<ISharedBitmap> = None;
        // SAFETY: the output pointer is valid for the length of the call.
        unsafe {
            cache.GetThumbnail(
                &item,
                size,
                WTS_EXTRACTDONOTCACHE,
                Some(&mut shared),
                None,
                None,
            )
        }
        .map_err(message)?;
        let shared = shared.ok_or("Windows returned no thumbnail")?;
        // SAFETY: `shared` is live; the bitmap belongs to it and is not freed here.
        let bitmap = unsafe { shared.GetSharedBitmap() }.map_err(message)?;
        // SAFETY: as above.
        let alpha: WTS_ALPHATYPE = unsafe { shared.GetFormat() }.map_err(message)?;
        pixels(bitmap, alpha == WTSAT_ARGB)
    }

    fn pixels(bitmap: HBITMAP, has_alpha: bool) -> Result<RgbaImage, String> {
        let mut shape = BITMAP::default();
        // SAFETY: the output is passed with its exact size.
        let read = unsafe {
            GetObjectW(
                bitmap.into(),
                size_of::<BITMAP>() as i32,
                Some((&raw mut shape).cast()),
            )
        };
        let (width, height) = (shape.bmWidth, shape.bmHeight.abs());
        if read == 0 || width <= 0 || height == 0 || width > 4096 || height > 4096 {
            return Err("Windows returned an unusable thumbnail".into());
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative asks for the top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; width as usize * height as usize * 4];
        // SAFETY: a screen context is only used to describe the pixel format.
        let screen = unsafe { GetDC(None) };
        // SAFETY: `data` holds `height` rows of `width` 32-bit pixels, as asked.
        let rows = unsafe {
            GetDIBits(
                screen,
                bitmap,
                0,
                height as u32,
                Some(data.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            )
        };
        // SAFETY: releases the context obtained above.
        unsafe { ReleaseDC(None, screen) };
        if rows != height {
            return Err("Windows could not copy the thumbnail".into());
        }
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            if !has_alpha {
                pixel[3] = 255;
            }
        }
        RgbaImage::from_raw(width as u32, height as u32, data)
            .ok_or_else(|| "thumbnail size mismatch".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Needs real files and the codecs to read them, which build servers may
    /// lack. Run with `cargo test -- --ignored` after setting both variables.
    #[test]
    #[ignore = "needs MSTUDIO_VIDEO (2 s, 640x360) and MSTUDIO_HEIC (800x600) samples"]
    fn reads_real_videos_and_heic_photos() {
        let video = std::path::PathBuf::from(std::env::var("MSTUDIO_VIDEO").unwrap());
        let heic = std::path::PathBuf::from(std::env::var("MSTUDIO_HEIC").unwrap());

        let found = details(&video, true);
        assert_eq!((found.width, found.height), (Some(640), Some(360)));
        assert!(
            (1_900..=2_100).contains(&found.duration.unwrap()),
            "{found:?}"
        );
        let frame = thumbnail(&video, 720).unwrap();
        assert!(frame.width() > frame.height());

        let found = details(&heic, false);
        assert_eq!((found.width, found.height), (Some(800), Some(600)));
        let picture = thumbnail(&heic, 720).unwrap();
        assert!(picture.width() > picture.height() && picture.width() <= 720);
    }
}