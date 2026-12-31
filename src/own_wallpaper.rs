//! The listener's own backdrop: a copy of the picture, GIF or video they picked, kept with
//! the settings (so moving or deleting theirs changes nothing), how they framed it, how it
//! loops and how it moves with the music.
//!
//! The copy's name is made from what is in it and is the only part config.json holds, and
//! it is looked at strictly as it is read (see `ours`): whatever config.json says, nothing
//! outside noobify's own folder is opened or removed. A copy is kept for as long as the
//! settings or any saved theme (see `themes`) names it, and no longer (see `tidy`).

use crate::config;
use crate::media::{self, Taken};
use crate::react::Reactions;
use eframe::egui::{Rect, Vec2, pos2, vec2};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, RwLock};

/// As config.json holds it. Read leniently, as the theme's colours are: what makes no
/// sense is as it starts, and settings are never refused for it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct OwnBackdrop {
    /// The copy's name in `folder`; empty for none.
    file: String,
    /// It is a loop, not a still.
    moves: bool,
    pub framing: Framing,
    /// Hard Loop: from its last picture straight to its first, as a GIF made to join itself
    /// is; otherwise the one fades into the other.
    pub hard: bool,
    /// Where in a video the loop begins, in seconds.
    pub start: f32,
    pub react: Reactions,
}

/// How a loop is played.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Loop {
    pub kind: media::Kind,
    pub hard: bool,
    pub start: f32,
}

/// How it lies behind the window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Framing {
    /// "Follow window": it fills the monitor and stays put there, as a wallpaper does, so
    /// a moving window shows another part of it. Otherwise ("Fill & frame") it fills the
    /// window and goes with it.
    pub follow: bool,
    /// How much closer than filling, within `ZOOM`.
    pub zoom: f32,
    /// The point of the picture kept nearest the middle, each way from 0 to 1.
    pub focal: [f32; 2],
}

pub const ZOOM: std::ops::RangeInclusive<f32> = 1.0..=2.5;

impl Default for Framing {
    fn default() -> Self {
        Self { follow: false, zoom: 1.0, focal: [0.5, 0.5] }
    }
}

impl Framing {
    /// The desktop's own wallpaper: as the desktop has it.
    pub const DESKTOP: Self = Self { follow: true, zoom: 1.0, focal: [0.5, 0.5] };

    /// Within bounds, whatever it was.
    fn settled(self) -> Self {
        let within = |v: f32, least: f32, most: f32, or: f32| if v.is_finite() { v.clamp(least, most) } else { or };
        Self { follow: self.follow, zoom: within(self.zoom, *ZOOM.start(), *ZOOM.end(), 1.0), focal: self.focal.map(|f| within(f, 0.0, 1.0, 0.5)) }
    }

    /// The part of a picture `size` big that is behind the window: `area` big, at `window`
    /// on the monitor at `monitor`, where those are known (see `wallpaper::screen`).
    pub fn uv(&self, size: Vec2, area: Vec2, window: Option<Rect>, monitor: Option<Rect>) -> Rect {
        match (window, monitor) {
            (Some(w), Some(m)) if self.follow => crate::surface::behind(crate::surface::view(size, m.size(), self.zoom, self.focal), w, m),
            _ => crate::surface::view(size, area, self.zoom, self.focal),
        }
    }

    /// Dragged by `by` in a preview `shown` big of a picture `size` big: the picture goes
    /// with the pointer, and stops where its edge would show.
    pub fn dragged(self, by: Vec2, size: Vec2, shown: Vec2) -> Self {
        let view = crate::surface::view(size, shown, self.zoom, self.focal);
        // (From where it is drawn: a point kept beyond an edge would first have to come back.)
        let at = view.center() - by / shown.max(vec2(1.0, 1.0)) * view.size();
        let half = view.size() / 2.0;
        let at = pos2(at.x.clamp(half.x, 1.0 - half.x), at.y.clamp(half.y, 1.0 - half.y));
        Self { focal: [at.x, at.y], ..self }.settled()
    }
}

impl serde::Serialize for OwnBackdrop {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let f = &self.framing;
        let mut out = serde_json::json!({ "file": self.file, "follow": f.follow, "zoom": f.zoom, "focal": f.focal });
        if self.moves {
            (out["moves"], out["hard"], out["start"]) = (true.into(), self.hard.into(), self.start.into());
        }
        if self.react != Reactions::default() {
            out["react"] = self.react.json();
        }
        out.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for OwnBackdrop {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
        let number = |v: Option<&serde_json::Value>, or: f32| v.and_then(|v| v.as_f64()).map_or(or, |v| v as f32);
        let yes = |key: &str| read.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
        let focal = read.get("focal");
        let framing = Framing {
            follow: yes("follow"),
            zoom: number(read.get("zoom"), 1.0),
            focal: [0, 1].map(|i| number(focal.and_then(|f| f.get(i)), 0.5)),
        };
        let file = read.get("file").and_then(|v| v.as_str()).filter(|f| ours(f)).unwrap_or_default().to_owned();
        // (A video is nothing but a loop, whatever is written beside it.)
        let kind = media::Kind::named(&file);
        let moves = kind.is_some_and(|k| k.video()) || kind == Some(media::Kind::Gif) && yes("moves");
        let start = Some(number(read.get("start"), 0.0)).filter(|s| s.is_finite()).map_or(0.0, |s| s.clamp(0.0, media::LONGEST as f32));
        Ok(Self { file, moves, framing: framing.settled(), hard: yes("hard"), start, react: Reactions::read(read.get("react")) })
    }
}

/// Whether `name` is one a copy is given: 32 hex digits (up to 0.5.8, `wallpaper-` and 16)
/// and a kind noobify shows, and so no path to anywhere.
fn ours(name: &str) -> bool {
    let Some((digits, kind)) = name.split_once('.') else { return false };
    let (digits, many) = digits.strip_prefix("wallpaper-").map_or((digits, 32), |d| (d, 16));
    digits.len() == many && digits.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && media::Kind::ALL.iter().any(|k| k.ending() == kind)
}

impl OwnBackdrop {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn picked(&self) -> bool {
        !self.file.is_empty()
    }

    /// The copy's name, for what counts who still needs it.
    pub fn file(&self) -> Option<&str> {
        Some(self.file.as_str()).filter(|f| ours(f))
    }

    /// The copy, while there is one.
    pub fn path(&self) -> Option<PathBuf> {
        self.file().map(|f| folder().join(f)).filter(|p| p.is_file())
    }

    /// How it plays, for a loop.
    pub fn plays(&self) -> Option<Loop> {
        let kind = media::Kind::named(&self.file).filter(|_| self.moves)?;
        Some(Loop { kind, hard: self.hard, start: if kind == media::Kind::Gif { 0.0 } else { self.start } })
    }

    /// `taken`, kept in the folder: framed and looped afresh, but following the window or
    /// not, and moving with the music, as this did.
    fn with(&self, taken: &Taken, folder: &Path) -> Result<Self, String> {
        let file = keep(taken, folder)?;
        // (A GIF is made to join itself; a video seldom is.)
        Ok(Self { file, moves: taken.moves, framing: Framing { follow: self.framing.follow, ..Default::default() }, hard: taken.kind == media::Kind::Gif, start: 0.0, react: self.react })
    }

    /// This, with `taken` for its file and all else of it as it is: a theme's from a file.
    pub fn holding(&self, taken: &Taken) -> Result<Self, String> {
        Ok(Self { file: keep(taken, &folder())?, moves: taken.moves, ..self.clone() })
    }

    /// This without its file, as a theme's own file says it.
    pub fn unfiled(&self) -> Self {
        Self { file: String::new(), ..self.clone() }
    }

    /// The same as a still, for a card (see `pack`).
    pub fn stilled(&self) -> Self {
        Self { moves: false, start: 0.0, ..self.unfiled() }
    }
}

pub fn folder() -> PathBuf {
    config::dir().join("backdrop")
}

/// Puts `taken` in `folder` under the name its bytes give it; written beside its place and
/// then put there, so a full disk leaves no half of one.
fn keep(taken: &Taken, folder: &Path) -> Result<String, String> {
    let name = format!("{}.{}", &media::sha256(&taken.bytes)[..32], taken.kind.ending());
    // (There already, picked again: written over, one that can't be would be said to be a
    // full disk.)
    let at = folder.join(&name);
    let there = std::fs::metadata(&at).is_ok_and(|m| m.len() == taken.bytes.len() as u64) && media::file(&at).is_ok_and(|there| there == taken.bytes);
    if !there {
        std::fs::create_dir_all(folder).and_then(|()| config::save(at, &taken.bytes)).map_err(|_| "That couldn't be saved: is the disk full?".to_owned())?;
    }
    Ok(name)
}

/// Whether `name` is a copy half written when noobify was stopped (see `config::save`).
fn left_over(name: &str) -> bool {
    name.strip_suffix(".tmp").and_then(|n| n.rsplit_once('.')).is_some_and(|(copy, _)| ours(copy))
}

/// Removes the copies in `folder` nobody in `needed` names, and any left half written;
/// anything else there is let be.
fn sweep(folder: &Path, needed: &HashSet<String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_str().is_some_and(|n| ours(n) && !needed.contains(n) || left_over(n)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Held while a copy is made and until something names it, and while they are swept: one
/// would otherwise take away what the other is still writing.
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Removes the copies neither the settings nor any saved theme names. A saved theme that
/// can't be read might name one: then none goes. (`_held`: see `one_at_a_time`.)
pub fn tidy(_held: &MutexGuard<'static, ()>) {
    let Some(mut needed) = crate::themes::files_named() else { return };
    let cfg = config::load();
    needed.extend([Some(&cfg.own_wallpaper), cfg.look_before.as_ref().map(|l| &l.media)].into_iter().flatten().filter_map(|b| b.file()).map(str::to_owned));
    let layers = cfg.layers.iter().map(|l| &**l).chain(cfg.layers_before.iter().map(|b| &b.layers));
    needed.extend(layers.flat_map(|l| l.files()).map(str::to_owned));
    sweep(&folder(), &needed);
}

/// Takes the picture, GIF or video at `from` for the backdrop (None: none any more).
pub fn set(from: Option<&Path>) -> Result<(), String> {
    let taken = from.map(media::take).transpose()?;
    let held = one_at_a_time();
    let was = live();
    let now = taken.map_or_else(|| Ok(OwnBackdrop { react: was.react, ..Default::default() }), |t| was.with(&t, &folder()))?;
    // (Picked, it is what is behind the tiles; taken away, the theme's own is.)
    config::update(|c| {
        c.own_wallpaper = now.clone();
        c.backdrop = if now.picked() { crate::theme::Behind::Media } else if c.backdrop == crate::theme::Behind::Media { crate::theme::Behind::Theme } else { c.backdrop };
    });
    show(now);
    tidy(&held);
    Ok(())
}

/// It as drawn now: the saved one, or as it is being changed in Settings.
static LIVE: RwLock<Option<OwnBackdrop>> = RwLock::new(None);

pub fn live() -> OwnBackdrop {
    if let Some(b) = LIVE.read().unwrap().clone() {
        return b;
    }
    let saved = config::load().own_wallpaper;
    show(saved.clone());
    saved
}

/// Its framing alone, asked for with every picture drawn.
pub fn framing() -> Framing {
    LIVE.read().unwrap().as_ref().map(|b| b.framing).unwrap_or_else(|| live().framing)
}

/// How it moves with the music, asked for as often.
pub fn reactions() -> Reactions {
    LIVE.read().unwrap().as_ref().map(|b| b.react).unwrap_or_else(|| live().react)
}

/// Shows it so from the next frame on. (Settings saves it once the pointer lets go.)
pub fn show(now: OwnBackdrop) {
    *LIVE.write().unwrap() = Some(OwnBackdrop { framing: now.framing.settled(), ..now });
}

#[cfg(test)]
#[path = "own_wallpaper_tests.rs"]
mod tests;
