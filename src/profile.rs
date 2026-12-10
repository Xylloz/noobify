//! The listener's picture: one they picked in Settings, kept beside the settings as a
//! small square JPEG. It is their mark in the top-right corner, and what friends in a
//! listening party see beside their name (see `along`), so it is kept small enough to
//! send once in a message to the relay: 64 px, a few KB.

use std::sync::{Arc, Mutex};

/// How large a picture is kept and sent, on each side.
pub const SIDE: u32 = 64;

/// The most a picture may take, as a file. One this size, written as text (base64, a
/// third more), still fits a relay message beside its words with room to spare (see
/// `along::MOST_SENT`); a 64 px JPEG is two or three KB.
pub const MOST_BYTES: usize = 4608;

fn path() -> std::path::PathBuf {
    crate::config::dir().join("picture.jpg")
}

/// The picture as last read or set, and whether the file has been read yet.
static PICTURE: Mutex<(bool, Option<Arc<Vec<u8>>>)> = Mutex::new((false, None));

/// The listener's picture (a JPEG), if they picked one.
pub fn picture() -> Option<Arc<Vec<u8>>> {
    let mut p = PICTURE.lock().unwrap();
    if !p.0 {
        let mut kept = std::fs::read(path()).ok();
        // One kept by an older noobify, when a picture could be larger: made small enough
        // again, rather than lost.
        if let Some(big) = kept.take_if(|b| b.len() > MOST_BYTES) {
            kept = shrunk(&big, u32::MAX);
            if let Some(small) = &kept {
                let _ = crate::config::save(path(), small);
            }
        }
        *p = (true, kept.map(Arc::new));
    }
    p.1.clone()
}

/// Makes the picture at `from` the listener's (`None`: no picture, the first letter of
/// their name again). Says why not when it can't be read as a picture.
pub fn set(from: Option<&std::path::Path>) -> Result<(), String> {
    let Some(from) = from else {
        let _ = std::fs::remove_file(path());
        *PICTURE.lock().unwrap() = (true, None);
        return Ok(());
    };
    let bytes = std::fs::read(from).map_err(|e| format!("Couldn't read that file ({e})"))?;
    let small = shrunk(&bytes, u32::MAX).ok_or("That file isn't a picture noobify can read")?;
    let _ = std::fs::create_dir_all(crate::config::dir());
    // (Whole or not at all: a picture half written reads as none, see `config::save`.)
    crate::config::save(path(), &small).map_err(|e| format!("Couldn't keep the picture ({e})"))?;
    *PICTURE.lock().unwrap() = (true, Some(Arc::new(small)));
    Ok(())
}

/// `bytes` as a picture of `SIDE` px a side (the middle of it, cut square), as a JPEG
/// small enough to send; `None` when it isn't a picture, or one more than `most` px on
/// a side. A friend's picture goes through this too before it is shown or handed on,
/// so only a small, plain JPEG ever leaves this noobify, whatever it was sent; and one
/// from a friend (`most` within `FRIENDS_MOST`) is only read at all when it is a JPEG
/// or PNG its header says is that small (see `read`).
pub fn shrunk(bytes: &[u8], most: u32) -> Option<Vec<u8>> {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    let pic = if most <= FRIENDS_MOST {
        read(bytes, &[Jpeg, Png], most, 4 << 20)?
    } else {
        // (The listener's own, from their files: a photo, as large as cameras make them.)
        read(bytes, &[Jpeg, Png, Gif, WebP], 20_000, 512 << 20)?
    };
    let square = pic.resize_to_fill(SIDE, SIDE, image::imageops::FilterType::Triangle).to_rgb8();
    // The best quality that still fits.
    for quality in [85, 70, 50, 30] {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&square).ok()?;
        if out.len() <= MOST_BYTES {
            return Some(out);
        }
    }
    None
}

/// The most a picture from a friend may be on a side, as sent: noobify sends 64 px.
pub const FRIENDS_MOST: u32 = 512;

/// `bytes` read as a picture, if it is one of `formats` (by what it starts with, not
/// what it says it is) at most `most` px a side, as its header says before anything
/// else of it is read, and its reading takes at most `alloc` bytes: a small file that
/// says it is huge, or makes a reader ask for more and more, is let go at once.
pub fn read(bytes: &[u8], formats: &[image::ImageFormat], most: u32, alloc: u64) -> Option<image::DynamicImage> {
    let format = image::guess_format(bytes).ok().filter(|f| formats.contains(f))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(most);
    limits.max_image_height = Some(most);
    limits.max_alloc = Some(alloc);
    let reader = |limits: image::Limits| {
        let mut r = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
        r.limits(limits);
        r
    };
    let (w, h) = reader(limits.clone()).into_dimensions().ok()?;
    if w == 0 || h == 0 || w.max(h) > most {
        return None;
    }
    reader(limits).decode().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picture_is_kept_small_and_square() {
        let big = image::RgbImage::from_fn(900, 400, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(big).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let small = super::shrunk(&png, u32::MAX).unwrap();
        assert!(small.len() <= super::MOST_BYTES);
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (super::SIDE, super::SIDE));
        // A friend's is only taken when it is small already.
        assert!(super::shrunk(&png, 128).is_none());
        assert!(super::shrunk(&small, 128).is_some());
        assert!(super::shrunk(b"not a picture", 128).is_none());
    }

    #[test]
    fn a_friend_s_picture_is_only_read_when_small_and_plain() {
        // A PNG whose header says it is 60000 px a side, in a few dozen bytes: let go
        // before anything is read, not decoded into gigabytes.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(60000u32.to_be_bytes());
        png.extend(60000u32.to_be_bytes());
        png.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
        assert!(super::shrunk(&png, 128).is_none());
        assert!(super::read(&png, &[image::ImageFormat::Png], 20_000, 512 << 20).is_none());
        // A GIF or WebP from a friend isn't read at all, though it would be from the
        // listener's own files.
        let small = image::RgbImage::from_fn(32, 32, |x, _| image::Rgb([x as u8 * 8, 0, 0]));
        let mut gif = Vec::new();
        image::DynamicImage::ImageRgb8(small).write_to(&mut std::io::Cursor::new(&mut gif), image::ImageFormat::Gif).unwrap();
        assert!(super::shrunk(&gif, 128).is_none());
        assert!(super::shrunk(&gif, u32::MAX).is_some());
        // Nor one that takes more to read than a picture that size should.
        let big = image::RgbImage::from_fn(500, 500, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(big).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(super::read(&png, &[image::ImageFormat::Png], 512, 64 << 10).is_none());
        assert!(super::read(&png, &[image::ImageFormat::Png], 512, 4 << 20).is_some());
    }
}
