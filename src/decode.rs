//! The one way noobify turns a file's or the network's bytes into a picture: by what
//! the bytes start with, only as large as was asked for, and only when the picture
//! unpacked fits the memory it was given. A small file that unfolds into gigabytes is
//! let go by its header, before any of it is unpacked. (Nothing else in noobify calls
//! the `image` crate's readers: scripts/check-invariants.mjs, raw-image-decode.)

use std::io::Read;
use image::ImageDecoder;
use image::ImageFormat::{self, Gif, Jpeg, Png, WebP};

/// The kinds of picture noobify reads.
pub const ALL: [ImageFormat; 4] = [Jpeg, Png, WebP, Gif];

/// The most a cover is on a side, and the most memory it unpacks to (4096 x 4096 at 4
/// bytes a pixel, exactly).
pub const COVER_MOST: u32 = 4096;
pub const COVER_ALLOC: u64 = 64 << 20;

/// The same for the desktop's own wallpaper: an 8K one (7680 x 4320), or a wide one
/// across several screens, fits.
const WALLPAPER_MOST: u32 = 16_384;
const WALLPAPER_ALLOC: u64 = 160 << 20;

/// The largest picture file read off a disk.
pub const FILE_MOST: u64 = 64 << 20;

/// Why bytes gave no picture.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Unread {
    /// Not one of the kinds asked for, or broken.
    NotOne,
    /// Larger than was asked for, on a side or unpacked.
    TooLarge,
}

/// `bytes` read as a picture of one of `formats` (by what it starts with, not what it
/// says it is), at most `most` px a side, taking at most `alloc` bytes at 8 bits. The header is
/// looked at first and alone, and the picture counted at 4 bytes a pixel whatever it is
/// kept in: one of a byte a pixel would otherwise pass, and be three or four times that
/// once made RGB or RGBA, as every caller does.
pub fn decode_image(bytes: &[u8], formats: &[ImageFormat], most: u32, alloc: u64) -> Result<image::DynamicImage, Unread> {
    let format = image::guess_format(bytes).ok().filter(|f| formats.contains(f)).ok_or(Unread::NotOne)?;
    let mut limits = image::Limits::default();
    // (Twice `alloc` while it is unpacked, and a little to work in: a picture of 16 bits
    // a colour is 8 bytes a pixel until its caller makes it 8.)
    let working = alloc.saturating_mul(2).saturating_add(8 << 20);
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(most), Some(most), Some(working));
    let reader = || {
        let mut r = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
        r.limits(limits.clone());
        r
    };
    let why = |e: image::ImageError| if matches!(e, image::ImageError::Limits(_)) { Unread::TooLarge } else { Unread::NotOne };
    let (w, h) = reader().into_dimensions().map_err(why)?;
    if w == 0 || h == 0 {
        return Err(Unread::NotOne);
    }
    if w.max(h) > most || !fits(w, h, alloc) {
        return Err(Unread::TooLarge);
    }
    reader().decode().map_err(why)
}

/// Whether a picture of `w` by `h`, at 4 bytes a pixel, fits in `alloc` bytes.
fn fits(w: u32, h: u32, alloc: u64) -> bool {
    u64::from(w).checked_mul(u64::from(h)).and_then(|px| px.checked_mul(4)).is_some_and(|size| size <= alloc)
}

/// A cover, from anywhere.
pub fn cover(bytes: &[u8]) -> Result<image::DynamicImage, Unread> {
    decode_image(bytes, &ALL, COVER_MOST, COVER_ALLOC)
}

/// The desktop's wallpaper, the still of a moving one or the listener's own, from its file.
pub fn wallpaper(path: &std::path::Path) -> Option<image::DynamicImage> {
    wallpaper_of(&file(path).ok()?).ok().map(|(img, _)| img)
}

/// A wallpaper from its bytes, within the same bounds, and which kind of picture it is.
/// Upright: a phone's photograph lies on its side and says so, and Windows turns it.
pub fn wallpaper_of(bytes: &[u8]) -> Result<(image::DynamicImage, ImageFormat), Unread> {
    let mut img = decode_image(bytes, &ALL, WALLPAPER_MOST, WALLPAPER_ALLOC)?;
    let kind = image::guess_format(bytes).map_err(|_| Unread::NotOne)?;
    // (Only read once the picture itself has passed; one that can't say is left as it is.)
    let turned = image::ImageReader::with_format(std::io::Cursor::new(bytes), kind).into_decoder().and_then(|mut d| d.orientation());
    if let Ok(turned) = turned {
        img.apply_orientation(turned);
    }
    Ok((img, kind))
}

/// The most a loop's pictures measure on a side, and unpacked: 4K, and a little over.
const LOOP_MOST: u32 = 4096;
const LOOP_ALLOC: u64 = 40 << 20;

/// Whether the GIF or WebP in `bytes` has more than one picture. (Its first is read, so one
/// that is broken, or too large, is neither.)
pub fn moves(bytes: &[u8]) -> Result<bool, Unread> {
    let mut seen = 0;
    animation(bytes, |_, _| {
        seen += 1;
        seen < 2
    })?;
    Ok(seen > 1)
}

/// Every picture of the GIF or WebP in `bytes`, one at a time as it is shown, with how many
/// milliseconds for, until `each` says that is enough. Its size is looked at first, as
/// `decode_image` does.
pub fn animation(bytes: &[u8], mut each: impl FnMut(image::RgbaImage, u32) -> bool) -> Result<(), Unread> {
    use image::AnimationDecoder;
    let format = image::guess_format(bytes).map_err(|_| Unread::NotOne)?;
    let from = || std::io::Cursor::new(bytes);
    let sized = |(w, h): (u32, u32)| if w == 0 || h == 0 { Err(Unread::NotOne) } else if w.max(h) > LOOP_MOST || !fits(w, h, LOOP_ALLOC) { Err(Unread::TooLarge) } else { Ok(()) };
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(LOOP_MOST), Some(LOOP_MOST), Some(LOOP_ALLOC * 3));
    let frames = match format {
        Gif => {
            let mut d = image::codecs::gif::GifDecoder::new(from()).map_err(|_| Unread::NotOne)?;
            sized(d.dimensions())?;
            d.set_limits(limits).map_err(|_| Unread::TooLarge)?;
            d.into_frames()
        }
        WebP => {
            let mut d = image::codecs::webp::WebPDecoder::new(from()).map_err(|_| Unread::NotOne)?;
            sized(d.dimensions())?;
            d.set_limits(limits).map_err(|_| Unread::TooLarge)?;
            if !d.has_animation() {
                return Ok(());
            }
            d.into_frames()
        }
        _ => return Err(Unread::NotOne),
    };
    let mut any = false;
    for frame in frames {
        // (Cut short after the first: what there is of it is shown.)
        let Ok(frame) = frame else { return if any { Ok(()) } else { Err(Unread::NotOne) } };
        any = true;
        let (up, down) = frame.delay().numer_denom_ms();
        // (No time at all, or next to none, is a tenth of a second, as browsers have it.)
        let ms = Some(up / down.max(1)).filter(|ms| *ms > 10).unwrap_or(100);
        if !each(frame.into_buffer(), ms) {
            break;
        }
    }
    Ok(())
}

/// A picture file's bytes, `FILE_MOST` of them at most: a longer one is an error,
/// whatever it says its size is.
pub fn file(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    at_most(std::fs::File::open(path)?, FILE_MOST)
}

/// All of `from`, or an error once it is more than `most` bytes.
pub fn at_most(from: impl std::io::Read, most: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "larger than noobify reads"));
    }
    Ok(bytes)
}

/// What a listener is told of a picture they picked that wasn't read.
pub fn said(why: Unread) -> String {
    match why {
        Unread::NotOne => "That picture couldn't be read. Try a JPEG, PNG, GIF or WebP".to_owned(),
        Unread::TooLarge => format!("That picture is too large. Pick one of at most {COVER_MOST} by {COVER_MOST}"),
    }
}

/// The same of a wallpaper, which may be larger.
pub fn said_wallpaper(why: Unread) -> String {
    match why {
        Unread::NotOne => said(why),
        Unread::TooLarge => format!("That picture is too large. Pick one of at most {} megapixels", (WALLPAPER_ALLOC >> 20) / 4),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn png(picture: image::DynamicImage) -> Vec<u8> {
        let mut out = Vec::new();
        picture.write_to(&mut std::io::Cursor::new(&mut out), Png).unwrap();
        out
    }

    /// The audit's bomb: 6500 x 6500 at a byte a pixel, tiny as a file, 42 MB as it
    /// is unpacked and 169 MB as RGBA.
    pub(crate) fn bomb() -> &'static [u8] {
        static MADE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        MADE.get_or_init(|| png(image::DynamicImage::ImageLuma8(image::GrayImage::new(6500, 6500))))
    }

    #[test]
    fn a_small_file_that_unfolds_into_a_huge_picture_is_let_go_by_its_header() {
        let bomb = bomb();
        assert!(bomb.len() < 300_000, "{} bytes", bomb.len());
        let begun = std::time::Instant::now();
        assert_eq!(cover(bomb).err(), Some(Unread::TooLarge));
        // Counted at 4 bytes a pixel, not the one it is kept in: with room for the 42 MB
        // it unpacks to and no limit on its sides, it is still more than was given.
        assert_eq!(decode_image(bomb, &ALL, 20_000, 64 << 20).err(), Some(Unread::TooLarge));
        assert_eq!(decode_image(bomb, &ALL, 20_000, 168_999_999).err(), Some(Unread::TooLarge));
        assert!(begun.elapsed() < std::time::Duration::from_millis(500), "it was unpacked first: {:?}", begun.elapsed());
        // Exactly enough is enough.
        assert!(decode_image(bomb, &ALL, 6500, 6500 * 6500 * 4).is_ok());
    }

    /// Every place a picture comes in turns the bomb away, not `decode_image` alone.
    #[test]
    fn every_way_a_picture_comes_in_turns_the_bomb_away() {
        let dir = crate::store::test_run().join("bomb");
        std::fs::create_dir_all(&dir).unwrap();
        let at = dir.join("bomb.png");
        std::fs::write(&at, bomb()).unwrap();
        let url = format!("file://{}", at.to_string_lossy().replace('\\', "/"));
        assert!(crate::theme::art_backdrop(bomb(), false).is_none() && crate::theme::art_backdrop(bomb(), true).is_none(), "the backdrop");
        assert!(wallpaper(&at).is_none(), "the wallpaper");
        assert_eq!(crate::library::set_cover("bomb-test", Some(&at)).unwrap_err(), said(Unread::TooLarge));
        assert!(crate::poster::ambient(&[url], eframe::egui::Color32::BLACK, false, &[]).is_none(), "a card's wash");
        assert!(crate::profile::shrunk(bomb(), crate::profile::FRIENDS_MOST).is_none(), "a friend's picture");
    }

    /// The largest covers shops and services give (3000 px, 4096 px), as each kind of
    /// file and pixel they come in, are read by every way in: none is taken for a bomb.
    #[test]
    fn the_largest_covers_there_are_are_read() {
        use image::DynamicImage as D;
        let jpeg = |side: u32| {
            let mut out = Vec::new();
            D::ImageRgb8(image::RgbImage::from_pixel(side, side, image::Rgb([180, 90, 40]))).write_to(&mut std::io::Cursor::new(&mut out), Jpeg).unwrap();
            out
        };
        for side in [3000, 4096] {
            let files = [
                ("jpeg", jpeg(side)),
                ("grey", png(D::ImageLuma8(image::GrayImage::new(side, side)))),
                ("rgb", png(D::ImageRgb8(image::RgbImage::new(side, side)))),
                ("rgba", png(D::ImageRgba8(image::RgbaImage::new(side, side)))),
                ("rgba 16", png(D::ImageRgba16(image::ImageBuffer::new(side, side)))),
            ];
            for (kind, bytes) in files {
                assert_eq!(cover(&bytes).map(|i| (i.width(), i.height())), Ok((side, side)), "{kind} of {side}");
            }
        }
        // By the ways a cover comes in, as `every_way_a_picture_comes_in_turns_the_bomb_away`
        // has them.
        let large = jpeg(4096);
        assert!(crate::theme::art_backdrop(&large, false).is_some() && crate::theme::art_backdrop(&large, true).is_some(), "the backdrop");
        assert!(crate::profile::shrunk(&large, u32::MAX).is_some(), "the listener's own picture");
        let at = crate::store::test_run().join("cover-4096.jpg");
        std::fs::write(&at, &large).unwrap();
        crate::library::set_cover("large-cover-test", Some(&at)).unwrap();
        crate::library::set_cover("large-cover-test", None).unwrap();
    }

    /// Wallpapers as desktops have them are read, up to 8K, several screens wide and a
    /// camera's 40 megapixels; one past any screen is not.
    #[test]
    fn wallpapers_as_large_as_they_come_are_read() {
        let at = crate::store::test_run().join("wallpaper-size.png");
        for (w, h) in [(1920, 1080), (3840, 2160), (5120, 1440), (7680, 4320), (11_520, 2160), (8000, 5000)] {
            std::fs::write(&at, png(image::DynamicImage::ImageRgb8(image::RgbImage::new(w, h)))).unwrap();
            assert_eq!(wallpaper(&at).map(|i| (i.width(), i.height())), Some((w, h)));
        }
        std::fs::write(&at, png(image::DynamicImage::ImageLuma8(image::GrayImage::new(13_000, 13_000)))).unwrap();
        assert!(wallpaper(&at).is_none(), "676 MB as RGBA");
    }

    /// A photograph as phones save it: on its side, with a note (EXIF) of how it is to be
    /// turned. As a wallpaper it stands upright, as Windows shows it.
    #[test]
    fn a_wallpaper_photographed_upright_stands_upright() {
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 32, |x, _| if x < 32 { image::Rgb([250, 0, 0]) } else { image::Rgb([0, 0, 250]) }))
            .write_to(&mut std::io::Cursor::new(&mut jpeg), Jpeg)
            .unwrap();
        // One tag, Orientation, 6: its left edge is the top turned a quarter clockwise.
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut turned = jpeg[..2].to_vec();
        turned.extend([0xff, 0xe1]);
        turned.extend(((exif.len() + 2) as u16).to_be_bytes());
        turned.extend(exif);
        turned.extend(&jpeg[2..]);
        let at = crate::store::test_run().join("wallpaper-turned.jpg");
        std::fs::write(&at, &turned).unwrap();
        let shown = wallpaper(&at).unwrap().to_rgb8();
        assert_eq!(shown.dimensions(), (32, 64));
        assert!(shown.get_pixel(16, 8)[0] > 200 && shown.get_pixel(16, 56)[2] > 200, "the wrong way up");
        std::fs::write(&at, &jpeg).unwrap();
        assert_eq!(wallpaper(&at).map(|i| (i.width(), i.height())), Some((64, 32)), "one that says nothing is as it is");
    }

    #[test]
    fn a_cover_as_covers_come_is_read() {
        let made = image::DynamicImage::ImageRgb8(image::RgbImage::new(640, 640));
        assert_eq!(cover(&png(made)).unwrap().width(), 640);
        assert!(fits(4096, 4096, COVER_ALLOC) && !fits(4097, 4096, COVER_ALLOC) && !fits(u32::MAX, u32::MAX, u64::MAX));
        assert!(fits(7680, 4320, WALLPAPER_ALLOC) && !fits(6500, 6500, WALLPAPER_ALLOC));
        assert_eq!(cover(b"not a picture").err(), Some(Unread::NotOne));
        assert_eq!(cover(&[]).err(), Some(Unread::NotOne));
    }

    #[test]
    fn a_file_longer_than_is_read_is_an_error() {
        assert_eq!(at_most(&b"12345"[..], 5).unwrap(), b"12345");
        assert!(at_most(&b"123456"[..], 5).is_err());
        assert!(at_most(std::io::repeat(0), 1000).is_err());
    }
}
