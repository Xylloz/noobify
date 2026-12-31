//! A theme as a picture for a chat: what it looks like, and in the picture's own text (one
//! `iTXt` chunk, see the PNG format) the theme itself, so dropping it on noobify puts it on.
//!
//! The text is `{ format, schema, name, author?, note?, wallpaper?, look, picture?: { sha256,
//! data } }`: the look as
//! a `.noobifytheme` has it (a font by name alone), and its own backdrop small, as a still.
//!
//! One from anyone is believed no more than such a file is: its size, its parts and their
//! sums are checked before a word of it is read, no address or path is let through, and the
//! preview is drawn here from the theme itself. What the picture shows is never decoded: it
//! could be of anything.

use super::*;
use crate::companion::Base64;
use crate::feel::{self, Feel};

/// The most the whole picture is, the text in it, and the backdrop's still as a file and across.
pub(super) const CARD_MOST: u64 = 12 << 20;
const TEXT_MOST: usize = 2 << 20;
const STILL_MOST: usize = 1 << 20;
const STILL_SIDE: u32 = 1280;
const SIDE_MOST: u32 = 4096;
const CHUNKS_MOST: usize = 8192;
const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const KEY: &[u8] = b"noobifytheme";
/// The picture: the preview at twice its size, and a strip under it.
const SCALE: f32 = 2.0;
const STRIP: u32 = 104;
/// A line of a note in it.
const LINE: u32 = 26;

const NO_THEME: &str = "There's no theme in that picture";
const DAMAGED: &str = "That picture is damaged, so it was left alone";

/// The sum a PNG has after each of its parts.
fn sum(parts: &[&[u8]]) -> u32 {
    let mut crc = flate2::Crc::new();
    parts.iter().for_each(|p| crc.update(p));
    crc.sum()
}

/// The theme's text in the PNG `bytes`: None where it has none.
fn text_in(bytes: &[u8]) -> Result<Option<&[u8]>, &'static str> {
    let mut rest = bytes.strip_prefix(SIGNATURE).ok_or(NO_THEME)?;
    let mut found = None;
    for n in 0..CHUNKS_MOST {
        let long = |at: usize| rest.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        let size = long(0).ok_or(DAMAGED)? as usize;
        if size > bytes.len() {
            return Err(DAMAGED);
        }
        let (kind, data) = (&rest.get(4..8).ok_or(DAMAGED)?, rest.get(8..8 + size).ok_or(DAMAGED)?);
        if long(8 + size) != Some(sum(&[kind, data])) {
            return Err(DAMAGED);
        }
        rest = &rest[12 + size..];
        match *kind {
            b"IHDR" if n == 0 && size == 13 => {
                let side = |at: usize| u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
                if [side(0), side(4)].iter().any(|s| !(1..=SIDE_MOST).contains(s)) {
                    return Err("That picture is too large");
                }
            }
            _ if n == 0 => return Err(DAMAGED),
            // (Nothing comes after the end of one of noobify's.)
            b"IEND" => return if rest.is_empty() || found.is_none() { Ok(found) } else { Err(UNSAFE) },
            b"iTXt" => {
                let Some(text) = data.strip_prefix(KEY).and_then(|d| d.strip_prefix(b"\0")) else { continue };
                // (Not packed, and in no language: as noobify writes it.)
                let text = text.strip_prefix(b"\0\0\0\0").ok_or(UNSAFE)?;
                if text.len() > TEXT_MOST {
                    return Err("That theme is too large");
                }
                if found.replace(text).is_some() {
                    return Err(UNSAFE);
                }
            }
            _ => {}
        }
    }
    Err(DAMAGED)
}

/// `png` with `text` in it, after its first part.
fn with_text(png: &[u8], text: &str) -> Option<Vec<u8>> {
    let after = SIGNATURE.len() + 25;
    let data = [KEY, b"\0\0\0\0\0", text.as_bytes()].concat();
    let mut out = png.get(..after)?.to_vec();
    out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_be_bytes());
    out.extend_from_slice(b"iTXt");
    out.extend_from_slice(&data);
    out.extend_from_slice(&sum(&[b"iTXt", &data]).to_be_bytes());
    out.extend_from_slice(&png[after..]);
    Some(out)
}

/// Standard base64 with its padding, and nothing else.
fn unbase64(s: &str) -> Option<Vec<u8>> {
    let bytes = s.trim_end_matches('=');
    if !s.len().is_multiple_of(4) || s.len() - bytes.len() > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for group in bytes.as_bytes().chunks(4) {
        let mut n = 0u32;
        for i in 0..4 {
            let six = match group.get(i) {
                Some(b @ b'A'..=b'Z') => b - b'A',
                Some(b @ b'a'..=b'z') => b - b'a' + 26,
                Some(b @ b'0'..=b'9') => b - b'0' + 52,
                Some(b'+') => 62,
                Some(b'/') => 63,
                Some(_) => return None,
                None => 0,
            };
            n = n << 6 | u32::from(six);
        }
        out.extend_from_slice(&n.to_be_bytes()[1..group.len()]);
    }
    Some(out)
}

/// The theme in the picture `bytes`.
pub(super) fn read(bytes: &[u8]) -> Result<Opened, String> {
    let text = text_in(bytes)?.ok_or(NO_THEME)?;
    let mut said: Value = serde_json::from_slice(text).ok().filter(Value::is_object).ok_or(DAMAGED)?;
    // (The picture's letters are no words: they are read as what they are.)
    let picture = said.as_object_mut().and_then(|o| o.remove("picture"));
    if said.to_string().len() as u64 > WORDS_MOST {
        return Err("That theme is too large".into());
    }
    about(&said)?;
    let look = said.get("look").filter(|l| l.is_object()).ok_or(DAMAGED)?;
    let mut look = Look::read(look).ok_or(NEWER_BASE)?;
    look.media = look.media.stilled();
    let seen = match &picture {
        Some(p) => {
            let of = |key: &str| p.get(key).and_then(Value::as_str).ok_or(DAMAGED);
            let still = unbase64(of("data")?).filter(|b| b.len() <= STILL_MOST).ok_or(DAMAGED)?;
            if !media::sha256(&still).eq_ignore_ascii_case(of("sha256")?) {
                return Err(DAMAGED.into());
            }
            Some(decode::decode_image(&still, &[image::ImageFormat::Jpeg], STILL_SIDE, 8 << 20).map_err(|_| DAMAGED)?.into_rgb8())
        }
        None => None,
    };
    if (look.backdrop == Behind::Media) != seen.is_some() {
        return Err(DAMAGED.into());
    }
    let media = seen.as_ref().map(|img| Ok::<_, String>(Taken { kind: Kind::WebP, moves: false, bytes: media::webp(img)? })).transpose()?;
    let preview = drawn(&look, seen, look.media.framing, 1.0);
    let word = |key: &str| themes::tidy_name(said.get(key).and_then(Value::as_str).unwrap_or_default());
    let name = Some(word("name")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Untitled".into());
    let extras = extras_of(&said, &look)?;
    Ok(Opened { name, author: word("author"), look, media, preview, extras })
}

/// The still of a look's own backdrop as a card has it: a JPEG, and that decoded again, so
/// what is drawn here is what is drawn there.
fn still_of(look: &Look) -> Result<(Vec<u8>, image::RgbImage), String> {
    let seen = seen_of(look).ok_or("This theme's picture is gone, so it can't be sent")?;
    for (side, quality) in [(STILL_SIDE, 86), (STILL_SIDE, 72), (960, 72), (640, 60)] {
        let small = if seen.width().max(seen.height()) > side { image::DynamicImage::ImageRgb8(seen.clone()).resize(side, side, image::imageops::FilterType::Lanczos3).into_rgb8() } else { seen.clone() };
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&small).map_err(|e| e.to_string())?;
        if out.len() <= STILL_MOST {
            let again = decode::decode_image(&out, &[image::ImageFormat::Jpeg], STILL_SIDE, 8 << 20).map_err(|_| "The picture couldn't be read again".to_owned())?;
            return Ok((out, again.into_rgb8()));
        }
    }
    Err("This theme's picture doesn't fit in a card. Export it as a file instead".into())
}

/// `look` as a card's bytes. `author`: as the listener wrote it, or nothing.
pub fn made(look: &Look, name: &str, author: &str, extras: &Extras) -> Result<Vec<u8>, String> {
    let mut look = look.clone();
    let name = Some(themes::tidy_name(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "My theme".into());
    let author = themes::tidy_name(author);
    let mut said = json!({ "format": FORMAT, "schema": SCHEMA, "name": name });
    if !author.is_empty() {
        said["author"] = author.clone().into();
    }
    let extras = extras.clone().over(look.backdrop);
    extras.put(&mut said);
    let (mut picture, mut seen) = (None, None);
    if look.backdrop == Behind::Media {
        let (bytes, img) = still_of(&look)?;
        picture = Some(json!({ "sha256": media::sha256(&bytes), "data": Base64::of(&bytes) }));
        seen = Some(img);
    }
    look.media = look.media.stilled();
    said["look"] = look.json();
    if leads_out(&said) {
        return Err("A theme's name, author and note can't have a link or a path in them".into());
    }
    if let Some(picture) = picture {
        said["picture"] = picture;
    }
    let img = painted(&look, seen, &name, &author, &extras);
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let card = with_text(&png.into_inner(), &said.to_string()).ok_or("The card couldn't be made")?;
    if card.len() as u64 > CARD_MOST {
        return Err("This theme doesn't fit in a card. Export it as a file instead".into());
    }
    Ok(card)
}

/// The card's picture: the preview, and under it the theme's name and its colours.
fn painted(look: &Look, seen: Option<image::RgbImage>, name: &str, author: &str, extras: &Extras) -> image::RgbImage {
    use egui::{Rect, pos2, vec2};
    let p = theme::at_rest(&palette(look, seen.as_ref()));
    let top = drawn(look, seen, look.media.framing, SCALE);
    let (w, h) = top.dimensions();
    let ground = p.bg.to_opaque();
    let note = crate::wall::tidy_note(&extras.note);
    let wall = extras.wall.as_ref().map(|w| format!("Wallpaper Engine: {}", w.title));
    // (Room for all there can be under the name: what isn't used is cut off at the end.)
    let mut out = image::RgbImage::from_pixel(w, h + STRIP + 3 * LINE + 14, image::Rgb([ground.r(), ground.g(), ground.b()]));
    image::imageops::replace(&mut out, &top, 0, 0);
    fill(&mut out, Rect::from_min_size(pos2(0.0, h as f32), vec2(w as f32, 2.0)), 0.0, None, p.border);
    let inks = [theme::reads_on(p.text, ground, theme::TEXT_CONTRAST), theme::reads_on(p.dim, ground, theme::TEXT_CONTRAST)];
    let under = if author.is_empty() { "Drop this picture on noobify to wear it".to_owned() } else { format!("by {author}  \u{b7}  Drop this picture on noobify to wear it") };
    let at = (w - 330) as f32;
    write(&mut out, &[(pos2(36.0, h as f32 + 18.0), name, 30.0, inks[0]), (pos2(36.0, h as f32 + 60.0), &under, 18.0, inks[1])], at - 60.0, 1);
    // (Its note on up to two lines, and the wallpaper it goes with, right across.)
    let mut high = h + STRIP;
    for (words, ink, rows) in [(note.as_str(), inks[0], 2), (wall.as_deref().unwrap_or_default(), inks[1], 1)] {
        if !words.is_empty() {
            let shown = write(&mut out, &[(pos2(36.0, high as f32 - 4.0), words, 18.0, ink)], w as f32 - 72.0, rows);
            high += shown as u32 * LINE;
        }
    }
    let high = if high > h + STRIP { high + 14 } else { high };
    let slots = [p.bg, p.tile.to_opaque(), p.text, p.accent, p.accent2];
    for (i, c) in slots.into_iter().enumerate() {
        let dot = Rect::from_center_size(pos2(at + 40.0 + 56.0 * i as f32, h as f32 + STRIP as f32 / 2.0), vec2(44.0, 44.0));
        fill(&mut out, dot.expand(2.0), 24.0, None, p.border);
        fill(&mut out, dot, 22.0, None, c);
    }
    image::imageops::crop_imm(&out, 0, 0, w, high).to_image()
}

/// Words on a picture, in the font built into noobify: each cut to `rows` of `wide`. How
/// many rows the last came to.
fn write(out: &mut image::RgbImage, lines: &[(egui::Pos2, &str, f32, egui::Color32)], wide: f32, rows: usize) -> usize {
    use egui::epaint::text::{Fonts, LayoutJob, TextFormat, TextOptions};
    let mut all = Fonts::new(TextOptions { max_texture_side: 2048, ..TextOptions::default() }, theme::fonts_with(1, None).0);
    let mut fonts = all.with_pixels_per_point(1.0);
    let galleys: Vec<_> = lines
        .iter()
        .map(|(at, words, size, ink)| {
            let mut job = LayoutJob::single_section((*words).to_owned(), TextFormat::simple(egui::FontId::proportional(*size), *ink));
            job.wrap = egui::text::TextWrapping { max_rows: rows, ..egui::text::TextWrapping::truncate_at_width(wide) };
            (*at, *ink, fonts.layout_job(job))
        })
        .collect();
    let atlas = all.image();
    let came_to = galleys.last().map_or(0, |(_, _, galley)| galley.rows.len());
    for (at, ink, galley) in galleys {
        for row in &galley.rows {
            for glyph in &row.glyphs {
                let uv = glyph.uv_rect;
                let from = (at + row.pos.to_vec2() + glyph.pos.to_vec2() + uv.offset).round();
                for (y, sy) in (uv.min[1]..uv.max[1]).enumerate() {
                    for (x, sx) in (uv.min[0]..uv.max[0]).enumerate() {
                        let k = f32::from(atlas.pixels[sy as usize * atlas.width() + sx as usize].a()) / 255.0;
                        over(out, from.x as i64 + x as i64, from.y as i64 + y as i64, ink, k);
                    }
                }
            }
        }
    }
    came_to
}

/// `c` over one pixel, as far as `k`.
fn over(out: &mut image::RgbImage, x: i64, y: i64, c: egui::Color32, k: f32) {
    let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else { return };
    let Some(px) = out.get_pixel_mut_checked(x, y) else { return };
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let k = k * f32::from(a) / 255.0;
    for (at, v) in px.0.iter_mut().zip([r, g, b]) {
        *at = (f32::from(*at) + (f32::from(v) - f32::from(*at)) * k).round() as u8;
    }
}

/// How much of the pixel at `x`, `y` a rounded box covers.
fn covers(r: egui::Rect, round: f32, x: u32, y: u32) -> f32 {
    let round = round.min(r.width().min(r.height()) / 2.0);
    let at = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
    let d = (at - r.center()).abs() - r.size() / 2.0 + egui::vec2(round, round);
    let past = egui::vec2(d.x.max(0.0), d.y.max(0.0)).length() + d.x.max(d.y).min(0.0) - round;
    (0.5 - past).clamp(0.0, 1.0)
}

/// `c` over the picture in a rounded box, its edge soft over a pixel, but not in `hole`: a
/// tile's line and its light are round it, and never seen through it.
fn fill(out: &mut image::RgbImage, r: egui::Rect, round: f32, hole: Option<(egui::Rect, f32)>, c: egui::Color32) {
    for y in (r.min.y.max(0.0) as u32)..(r.max.y.ceil() as u32).min(out.height()) {
        for x in (r.min.x.max(0.0) as u32)..(r.max.x.ceil() as u32).min(out.width()) {
            let left = 1.0 - hole.map_or(0.0, |(r, round)| covers(r, round, x, y));
            over(out, x.into(), y.into(), c, covers(r, round, x, y) * left);
        }
    }
}

/// The colours `look` has over `seen`.
fn palette(look: &Look, seen: Option<&image::RgbImage>) -> theme::Palette {
    match seen {
        Some(img) if look.picture_colors => theme::shown_over(look.theme, look.backdrop, &look.colors, img),
        _ => theme::shown_in(look.theme, look.backdrop, &look.colors),
    }
}

/// The picture behind `look`, where it has one of its own that is here.
pub(super) fn seen_of(look: &Look) -> Option<image::RgbImage> {
    let path = look.media.path().filter(|_| look.backdrop == Behind::Media)?;
    match look.media.plays() {
        Some(own) => crate::wallpaper::still(&crate::wallpaper::Source { video: path, since: std::time::SystemTime::UNIX_EPOCH, own: Some(own) }),
        None => decode::wallpaper(&path).map(|i| i.into_rgb8()),
    }
}

/// What the look is like, in miniature: what is behind the tiles, and noobify's tiles over
/// it with lines for words and its accents, as round, as far apart and edged as it has them.
/// The desktop's wallpaper is the listener's and not the theme's, so the theme's own background
/// is drawn for that. `scale` times `PREVIEW` large.
pub(super) fn drawn(look: &Look, seen: Option<image::RgbImage>, framing: crate::own_wallpaper::Framing, scale: f32) -> image::RgbImage {
    use egui::{Color32, Rect, pos2, vec2};
    let (w, h) = ((PREVIEW.0 as f32 * scale) as u32, (PREVIEW.1 as f32 * scale) as u32);
    let p = palette(look, seen.as_ref());
    let area = vec2(w as f32, h as f32);
    let mut out = match seen {
        Some(img) => {
            let size = vec2(img.width() as f32, img.height() as f32);
            let uv = framing.uv(size, area, None, None);
            let part = image::imageops::crop_imm(&img, (uv.min.x * size.x) as u32, (uv.min.y * size.y) as u32, ((uv.width() * size.x) as u32).max(1), ((uv.height() * size.y) as u32).max(1)).to_image();
            image::DynamicImage::ImageRgb8(part).resize_exact(w, h, image::imageops::FilterType::Triangle).into_rgb8()
        }
        None => {
            let glow = theme::glow_at(p, 1.0).img;
            let [gw, gh] = glow.size;
            image::RgbImage::from_fn(w, h, |x, y| {
                let c = glow.pixels[(y as usize * gh / h as usize) * gw + x as usize * gw / w as usize];
                image::Rgb([c.r(), c.g(), c.b()])
            })
        }
    };
    let feel = &look.feel;
    let usual = Feel::default();
    let gap = 12.0 * f32::from(feel.gap) / f32::from(usual.gap);
    let round = 8.0 * f32::from(feel.radius) / f32::from(usual.radius);
    let scaled = |r: Rect| Rect::from_min_max((r.min.to_vec2() * scale).to_pos2(), (r.max.to_vec2() * scale).to_pos2());
    let mut boxed = |r: Rect, round: f32, hole: Option<(Rect, f32)>, c: Color32| fill(&mut out, scaled(r), round * scale, hole.map(|(r, round)| (scaled(r), round * scale)), c);
    let rect = |x: f32, y: f32, wide: f32, high: f32| Rect::from_min_size(pos2(x, y), vec2(wide, high));
    let (left, right) = (rect(gap, 32.0 + gap, 142.0, 286.0 - 3.0 * gap), rect(496.0 - gap, 32.0 + gap, 144.0, 286.0 - 3.0 * gap));
    let middle = Rect::from_min_max(pos2(left.right() + gap, left.top()), pos2(right.left() - gap, left.bottom()));
    let bar = rect(gap, 318.0 - gap, 640.0 - 2.0 * gap, 42.0);
    let top = rect(gap, gap * 2.0 / 3.0, 640.0 - 2.0 * gap, 28.0);
    for (part, r) in feel::Part::ALL.into_iter().zip([top, left, middle, right, bar]) {
        let tile = feel.solid[part as usize].map_or(p.tile, |s| {
            let [r, g, b, _] = p.tile.to_srgba_unmultiplied();
            Color32::from_rgba_unmultiplied(r, g, b, (f32::from(s) * 2.55).round() as u8)
        });
        let wide = f32::from(feel.width) / 10.0;
        let line = match feel.edge_of(part) {
            feel::Edge::Crisp => Some(p.border),
            feel::Edge::Subtle => Some(p.border.gamma_multiply(0.45)),
            feel::Edge::Off => None,
            feel::Edge::Glow => {
                for out in 1..=4 {
                    boxed(r.expand(wide + out as f32), round + out as f32, Some((r, round)), p.accent.gamma_multiply(0.09));
                }
                Some(p.accent)
            }
        };
        if let Some(line) = line {
            boxed(r.expand(wide), round + wide, Some((r, round)), line);
        }
        boxed(r, round, None, tile);
    }
    let mut fill = |r: Rect, round: f32, c: Color32| boxed(r, round, None, c);
    fill(rect(top.left() + 7.0, top.top() + 5.0, 18.0, 18.0), 5.0_f32.min(round), p.accent);
    fill(rect(top.left() + 33.0, top.top() + 10.0, 60.0, 8.0), 4.0, p.text);
    fill(rect(220.0, top.top() + 4.0, 200.0, 20.0), 10.0_f32.min(round * 1.4), p.border);
    let small = round * 0.7;
    for n in 0..6 {
        let y = left.top() + 14.0 + n as f32 * 38.0;
        if y + 30.0 > left.bottom() {
            break;
        }
        let x = left.left();
        fill(rect(x + 12.0, y, 26.0, 26.0), small, if n % 2 == 0 { p.accent.gamma_multiply(0.55) } else { p.accent2.gamma_multiply(0.55) });
        fill(rect(x + 46.0, y + 4.0, 74.0 - (n % 3) as f32 * 12.0, 6.0), 3.0, p.text);
        fill(rect(x + 46.0, y + 16.0, 50.0, 5.0), 2.5, p.dim);
    }
    let (x, y, wide) = (middle.left() + 16.0, middle.top() + 16.0, middle.width() - 32.0);
    fill(rect(x, y, 120.0, 10.0), 5.0, p.text);
    fill(rect(x, y + 18.0, 180.0, 6.0), 3.0, p.dim);
    for n in 0..4 {
        fill(rect(x + n as f32 * (wide + 6.0) / 4.0, y + 38.0, (wide + 6.0) / 4.0 - 8.0, 62.0), small, theme::mix(p.accent, p.accent2, n as f32 / 3.0));
    }
    for n in 0..24 {
        let k = n as f32 / 23.0;
        let high = 20.0 + 70.0 * (0.5 + 0.5 * (n as f32 * 0.9).sin()) * (1.0 - (k - 0.45).abs());
        fill(rect(x + n as f32 * wide / 23.6, middle.bottom() - 14.0 - high, 7.0, high), 3.0, theme::mix(p.accent, p.accent2, k));
    }
    let (x, y) = (right.left() + 12.0, right.top() + 12.0);
    fill(rect(x, y, 120.0, 120.0), small, theme::mix(p.accent, p.bg, 0.35));
    fill(rect(x, y + 132.0, 92.0, 8.0), 4.0, p.text);
    fill(rect(x, y + 148.0, 60.0, 6.0), 3.0, p.dim);
    fill(rect(308.0, bar.top() + 6.0, 24.0, 24.0), 12.0, p.accent);
    fill(rect(170.0, bar.top() + 35.0, 300.0, 3.0), 1.5, p.border);
    fill(rect(170.0, bar.top() + 35.0, 120.0, 3.0), 1.5, p.accent);
    out
}
