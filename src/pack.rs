//! A saved theme in one file, `<name>.noobifytheme`, to keep or to give away: a `.zip` of
//!
//! ```text
//! manifest.json   { format, schema, name, author?, media?: { file, sha256 }, motion?, loop?,
//!                   note?, wallpaper?: { workshop_id | default, title } }   (see `wall`)
//! theme.json      the look (see `themes::Look`), its picture not named
//! preview.webp    what it looks like, drawn by noobify
//! backdrop.webp|gif|mp4|webm   its picture or loop, if it has one
//! ```
//!
//! Made: the picture or video is made small enough to send and says nothing but what is
//! seen; nothing of the listener's is in there that they did not write in it themself.
//!
//! Opened: one comes from anyone, so nothing in it is believed. Only those names are looked
//! at, once each; how large each is and unpacks to is bounded before it is; an address or a
//! path anywhere in its words refuses it; and its pictures are told by what they start with,
//! checked against what the manifest says, and taken in as one the listener picks is (see
//! `media::taken`): decoded away from noobify's folder, without sound. Nothing is written
//! there until the listener has seen the preview and said yes.

use crate::decode;
use crate::media::{self, Kind, Taken};
use crate::stats::zip;
use crate::theme::{self, Behind};
use crate::themes::{self, Look, Saved};
use crate::wall::Extras;
use eframe::egui;
use serde_json::{Value, json};
use std::path::Path;

mod card;
pub use card::made as card;
use card::{drawn, seen_of};

pub const EXT: &str = "noobifytheme";
const FORMAT: &str = "noobifytheme";
const SCHEMA: u64 = 1;
/// The most each part unpacks to, and how many times larger than it is packed.
const WORDS_MOST: u64 = 64 * 1024;
const PREVIEW_MOST: u64 = 2 << 20;
const MEDIA_MOST: u64 = 20 << 20;
const PACK_MOST: u64 = 24 << 20;
const UNFOLDS_MOST: u64 = 50;
const FILES_MOST: usize = 4;
/// The preview noobify draws; and the most of one it shows.
const PREVIEW: (u32, u32) = (640, 360);
const PREVIEW_SIDE: u32 = 1280;

/// A theme from a file, looked at and nothing of it kept yet.
#[derive(Clone, Debug)]
pub struct Opened {
    pub name: String,
    pub author: String,
    pub look: Look,
    pub media: Option<Taken>,
    pub preview: image::RgbImage,
    pub extras: Extras,
}

const NOT_ONE: &str = "That isn't a noobify theme";
const DAMAGED: &str = "That theme file is damaged, so it was left alone";
const UNSAFE: &str = "That theme file has something in it a theme has no use for, so it was left alone";
const NEWER_BASE: &str = "That theme is over one this noobify doesn't have. Update to open it";

/// Whether `s` has a drive (`C:`) or a scheme (`vbscript:x`) in it: a letter and what may
/// follow one there, then a colon. A longer word with a colon and a space after it, as in
/// "Night: remix", is only words.
fn has_scheme(s: &str) -> bool {
    s.match_indices(':').any(|(at, _)| {
        let before = &s[..at];
        let from = before.rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8));
        let word = before[from..].trim_start_matches(|c: char| !c.is_ascii_alphabetic());
        word.len() == 1 || !word.is_empty() && s[at + 1..].starts_with(|c: char| !c.is_whitespace())
    })
}

/// Whether any words in `v` lead somewhere: an address, or a path.
pub(crate) fn leads_out(v: &Value) -> bool {
    let said = |s: &str| {
        let s = s.to_lowercase();
        s.contains("://") || s.contains("www.") || s.contains('\\') || s.contains("//") || s.starts_with('/') || s.split('/').any(|part| part.trim() == "..") || s.contains("../") || has_scheme(&s) || ["file:", "data:", "http:", "https:", "ftp:", "javascript:", "mailto:"].iter().any(|p| s.contains(p))
    };
    match v {
        Value::String(s) => said(s),
        Value::Array(a) => a.iter().any(leads_out),
        Value::Object(o) => o.iter().any(|(k, v)| said(k) || leads_out(v)),
        _ => false,
    }
}

const LEADS_OUT: &str = "That theme file has a link or a path in it, which no theme has, so it was left alone";

/// What a theme's file says it is: one of noobify's, of a kind this noobify reads, and
/// nothing in its words that leads out of it.
fn about(manifest: &Value) -> Result<(), String> {
    if manifest.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(NOT_ONE.into());
    }
    if manifest.get("schema").and_then(Value::as_u64) != Some(SCHEMA) {
        return Err("That theme is from a newer noobify. Update to open it".into());
    }
    if leads_out(manifest) { Err(LEADS_OUT.into()) } else { Ok(()) }
}

/// What goes with a theme over `look`, from its words. (A wallpaper is only for one the
/// desktop is seen behind.)
fn extras_of(said: &Value, look: &Look) -> Result<Extras, String> {
    let extras = Extras::read(said).map_err(|()| UNSAFE.to_owned())?;
    Ok(extras.over(look.backdrop))
}

/// What `look` looks like, small. (Its own picture is read from noobify's folder.)
pub fn preview(look: &Look) -> image::RgbImage {
    drawn(look, seen_of(look), look.media.framing, 1.0)
}

/// The theme in the file at `path`, which may be a card's picture. What it can't be is said in
/// one line.
pub fn open(path: &Path) -> Result<Opened, String> {
    let size = std::fs::metadata(path).map_err(|_| "That file couldn't be opened".to_owned())?;
    if !size.is_file() {
        return Err(NOT_ONE.into());
    }
    if size.len() > PACK_MOST {
        return Err("That theme file is too large".into());
    }
    let mut starts = Vec::new();
    std::fs::File::open(path).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 8), &mut starts)).map_err(|_| "That file couldn't be opened".to_owned())?;
    if Kind::of(&starts) == Some(Kind::Png) {
        let bytes = std::fs::File::open(path).and_then(|f| decode::at_most(f, card::CARD_MOST)).map_err(|_| "That picture is too large".to_owned())?;
        return card::read(&bytes);
    }
    let entries = zip::entries(path).map_err(|_| NOT_ONE.to_owned())?;
    if entries.is_empty() || entries.len() > FILES_MOST {
        return Err(if entries.is_empty() { NOT_ONE } else { UNSAFE }.into());
    }
    let mut parts: [Option<&zip::Entry>; 4] = [None; 4];
    let mut film = None;
    for e in &entries {
        let (at, most) = match e.name.as_str() {
            "manifest.json" => (0, WORDS_MOST),
            "theme.json" => (1, WORDS_MOST),
            "preview.webp" => (2, PREVIEW_MOST),
            name => {
                // (A name that leads out of the file is none of these either.)
                film = name.strip_prefix("backdrop.").and_then(|_| Kind::named(name)).filter(|k| matches!(k, Kind::WebP | Kind::Gif | Kind::Mp4 | Kind::WebM) && name == format!("backdrop.{}", k.ending()));
                if film.is_none() || zip::strays(name) {
                    return Err(UNSAFE.into());
                }
                (3, MEDIA_MOST)
            }
        };
        if e.size > most || e.unfolds() > UNFOLDS_MOST {
            return Err("That theme file unpacks to far more than a theme is, so it was left alone".into());
        }
        if parts[at].replace(e).is_some() {
            return Err(UNSAFE.into());
        }
    }
    let part = |at: usize, most: u64| parts[at].map(|e| zip::bytes(path, e, most).map_err(|_| DAMAGED.to_owned())).transpose();
    let words = |at: usize| part(at, WORDS_MOST)?.and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(Value::is_object).ok_or_else(|| NOT_ONE.to_owned());
    let (manifest, look) = (words(0)?, words(1)?);
    about(&manifest)?;
    if leads_out(&look) {
        return Err(LEADS_OUT.into());
    }
    let said = |key: &str| themes::tidy_name(manifest.get(key).and_then(Value::as_str).unwrap_or_default());
    let mut look = Look::read(&look).ok_or(NEWER_BASE)?;
    // (What it says its backdrop is, is the one it has.)
    if manifest.get("media").map(|m| m.get("file").and_then(Value::as_str)) != parts[3].map(|e| Some(e.name.as_str())) {
        return Err(DAMAGED.into());
    }
    let media = match (part(3, MEDIA_MOST)?, film) {
        (Some(bytes), Some(film)) => {
            let sum = manifest.pointer("/media/sha256").and_then(Value::as_str).unwrap_or_default();
            if !media::sha256(&bytes).eq_ignore_ascii_case(sum) || Kind::of(&bytes) != Some(film) {
                return Err(DAMAGED.into());
            }
            let taken = media::taken(bytes)?;
            // (A still is made again from its pixels: nothing else in its file comes with it.)
            Some(if taken.moves { taken } else { Taken { kind: Kind::WebP, moves: false, bytes: media::webp(&decode::wallpaper_of(&taken.bytes).map_err(|_| DAMAGED)?.0.into_rgb8())? } })
        }
        _ => None,
    };
    if (look.backdrop == Behind::Media) != media.is_some() {
        return Err(DAMAGED.into());
    }
    look.media = look.media.unfiled();
    let preview = decode::decode_image(&part(2, PREVIEW_MOST)?.ok_or(NOT_ONE)?, &[image::ImageFormat::WebP], PREVIEW_SIDE, 8 << 20).map_err(|_| DAMAGED)?.into_rgb8();
    let name = Some(said("name")).filter(|n| !n.is_empty()).unwrap_or_else(|| "Untitled".into());
    let extras = extras_of(&manifest, &look)?;
    Ok(Opened { name, author: said("author"), look, media, preview, extras })
}

/// Keeps a theme that was opened, now that the listener said yes: its picture in noobify's
/// folder, then the theme on the shelf.
pub fn accept(opened: &Opened) -> Result<Saved, String> {
    let held = crate::own_wallpaper::one_at_a_time();
    let mut look = opened.look.clone();
    if let Some(taken) = &opened.media {
        look.media = look.media.holding(taken)?;
    }
    let saved = themes::create_with(&opened.name, look, opened.extras.clone());
    // (Not saved, the picture is nobody's.)
    if saved.is_err() {
        crate::own_wallpaper::tidy(&held);
    }
    saved
}

/// `saved` as a file's bytes. `author`: as the listener wrote it, or nothing.
pub fn made(saved: &Saved, author: &str) -> Result<Vec<u8>, String> {
    let mut look = saved.look.clone();
    let mut manifest = json!({ "format": FORMAT, "schema": SCHEMA, "name": saved.name });
    let author = themes::tidy_name(author);
    if !author.is_empty() {
        manifest["author"] = author.into();
    }
    saved.extras.clone().over(look.backdrop).put(&mut manifest);
    let mut film = None;
    let mut seen = None;
    if look.backdrop == Behind::Media {
        let path = look.media.path().ok_or("This theme's picture is gone, so it can't be sent")?;
        let taken = media::sent(&path, look.media.plays())?;
        seen = seen_of(&look);
        // (What is sent of a video begins where the loop does.)
        look.media.start = 0.0;
        let name = format!("backdrop.{}", taken.kind.ending());
        manifest["media"] = json!({ "file": name, "sha256": media::sha256(&taken.bytes) });
        if taken.moves {
            manifest["loop"] = json!({ "hard": look.media.hard });
        }
        film = Some((name, taken.bytes));
    }
    if !look.motion.is_default() {
        manifest["motion"] = json!(look.motion);
    }
    let framing = look.media.framing;
    look.media = look.media.unfiled();
    let preview = media::webp(&drawn(&look, seen, framing, 1.0))?;
    let json = |v: &Value| serde_json::to_vec_pretty(v).map_err(|e| e.to_string());
    let mut files = vec![("manifest.json".to_owned(), json(&manifest)?), ("theme.json".to_owned(), json(&look.json())?), ("preview.webp".to_owned(), preview)];
    files.extend(film);
    if [&manifest, &look.json()].into_iter().any(leads_out) {
        return Err("A theme's name, author and note can't have a link or a path in them".into());
    }
    Ok(zipped(&files))
}

/// `files` as a `.zip`, each as it is: pictures and videos don't pack.
pub(crate) fn zipped(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        let (at, size) = (out.len() as u32, bytes.len() as u32);
        // Version 2.0, no flags, not packed, 1 January 1980: a file says nothing of when it
        // was made.
        let mut common = Vec::new();
        for part in [20u16, 0, 0, 0, 0x21] {
            common.extend_from_slice(&part.to_le_bytes());
        }
        for part in [crc.sum(), size, size] {
            common.extend_from_slice(&part.to_le_bytes());
        }
        common.extend_from_slice(&(name.len() as u16).to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(bytes);
        list.extend_from_slice(b"PK\x01\x02\x14\x00");
        list.extend_from_slice(&common);
        list.extend_from_slice(&[0; 10]);
        list.extend_from_slice(&at.to_le_bytes());
        list.extend_from_slice(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend_from_slice(&list);
    out.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00");
    for _ in 0..2 {
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    }
    out.extend_from_slice(&(list.len() as u32).to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;
