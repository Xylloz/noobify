//! How the window is put together, whatever its colours: how round its corners are, how
//! much room there is between its five parts, and what edge each of them has. Settings
//! offers three plain choices of each; the numbers under them are what is kept, so a theme
//! (or the theme's text, see `theme_text`) can say any in between.

use crate::theme::{GAP, Palette, RADIUS};
use eframe::egui::{self, Color32, Rect, Stroke, StrokeKind};
use serde_json::{Map, Value, json};
use std::cell::Cell;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The edge round a part of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    Subtle,
    #[default]
    Crisp,
    Glow,
    Off,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::Subtle, Self::Crisp, Self::Glow, Self::Off];

    pub fn key(self) -> &'static str {
        ["subtle", "crisp", "glow", "off"][self as usize]
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.key() == key.trim().to_ascii_lowercase())
    }
}

/// The five parts of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Top,
    Left,
    Center,
    Right,
    Bar,
}

impl Part {
    pub const ALL: [Self; 5] = [Self::Top, Self::Left, Self::Center, Self::Right, Self::Bar];

    pub fn name(self) -> &'static str {
        ["Top bar", "Library", "Center", "Queue and party", "Player bar"][self as usize]
    }

    pub fn key(self) -> &'static str {
        ["top", "left", "center", "right", "bar"][self as usize]
    }
}

/// All of it. The default is noobify as it always was.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Feel {
    pub radius: u8,
    /// Always even: half of it is on either side.
    pub gap: u8,
    pub edge: Edge,
    /// In tenths of a point.
    pub width: u8,
    /// A part's own edge, where it has one.
    pub edges: [Option<Edge>; 5],
    /// How solid a part's own ground is, in percent, where it isn't the theme's.
    pub solid: [Option<u8>; 5],
}

pub const RADIUS_MOST: u8 = 24;
pub const GAP_MOST: u8 = 20;
/// In tenths of a point, as `Feel::width` is.
pub const WIDTH: std::ops::RangeInclusive<u8> = 5..=40;
pub const SOLID: std::ops::RangeInclusive<u8> = 25..=100;

impl Default for Feel {
    fn default() -> Self {
        Self { radius: RADIUS, gap: GAP as u8, edge: Edge::Crisp, width: 10, edges: [None; 5], solid: [None; 5] }
    }
}

pub const CORNERS: [(&str, u8, &str); 3] = [("Sharp", 2, "Nearly square"), ("Soft", RADIUS, "A little rounded, as noobify comes"), ("Pill", 16, "Very round")];
pub const DENSITY: [(&str, u8, &str); 3] = [("Compact", 4, "Panels close together, more room for music"), ("Cozy", GAP as u8, "As noobify comes"), ("Airy", 14, "More room around everything")];
pub const EDGES: [(&str, Edge, &str); 4] = [
    ("Subtle", Edge::Subtle, "A faint line"),
    ("Crisp", Edge::Crisp, "A clear line that lights up as music plays, like the player bar"),
    ("Glow", Edge::Glow, "The accent, shining softly around each panel"),
    ("Off", Edge::Off, "No lines at all"),
];
/// What a part's ground can be, in plain words: None is the theme's own.
pub const GROUNDS: [(&str, Option<u8>, &str); 3] = [("As theme", None, "As solid as the theme has it"), ("Glassy", Some(45), "More of what is behind shows through"), ("Solid", Some(100), "Nothing shows through")];

/// Said of a number brought into its bounds, or a word not known.
pub type Notes = Vec<String>;

/// A number at `key` within `least..=most` (None where there is none), and a note where it
/// wasn't.
pub fn number(map: &Map<String, Value>, key: &str, said: &str, least: f64, most: f64, notes: &mut Notes) -> Option<f64> {
    let v = map.get(key).filter(|v| !v.is_null())?;
    let Some(n) = v.as_f64().filter(|n| n.is_finite()) else {
        notes.push(format!("{said} needs a number"));
        return None;
    };
    let held = n.clamp(least, most);
    if held != n {
        notes.push(format!("{said} goes from {least} to {most}: {held} is used"));
    }
    Some(held)
}

impl Feel {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The edge `part` has.
    pub fn edge_of(&self, part: Part) -> Edge {
        self.edges[part as usize].unwrap_or(self.edge)
    }

    /// Whether any part has something of its own.
    pub fn parted(&self) -> bool {
        self.edges.iter().any(Option::is_some) || self.solid.iter().any(Option::is_some)
    }

    /// Every one of them said, as `theme_text` shows them.
    pub fn whole(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("radius".into(), self.radius.into());
        out.insert("gap".into(), self.gap.into());
        out.insert("border".into(), self.edge.key().into());
        out.insert("border_width".into(), tenths(self.width));
        out.insert("borders".into(), Value::Object(Part::ALL.map(|p| (p.key().to_owned(), json!(self.edges[p as usize].map(Edge::key)))).into_iter().collect()));
        out.insert("opacity".into(), Value::Object(Part::ALL.map(|p| (p.key().to_owned(), json!(self.solid[p as usize]))).into_iter().collect()));
        out
    }

    /// Only what isn't as it comes, for a file.
    pub fn json(&self) -> Value {
        let own = Self::default();
        let mut out = self.whole();
        for (key, same) in [("radius", self.radius == own.radius), ("gap", self.gap == own.gap), ("border", self.edge == own.edge), ("border_width", self.width == own.width)] {
            if same {
                out.remove(key);
            }
        }
        for key in ["borders", "opacity"] {
            if let Some(Value::Object(parts)) = out.get_mut(key) {
                parts.retain(|_, v| !v.is_null());
                if parts.is_empty() {
                    out.remove(key);
                }
            }
        }
        Value::Object(out)
    }

    /// Read back over `from`, whatever is there: out of bounds is brought into them, and what
    /// isn't there or makes no sense is as it was; `notes` says which.
    pub fn read(map: &Map<String, Value>, from: Self, notes: &mut Notes) -> Self {
        let mut out = from;
        if let Some(n) = number(map, "radius", "radius", 0.0, RADIUS_MOST.into(), notes) {
            out.radius = n.round() as u8;
        }
        if let Some(n) = number(map, "gap", "gap", 0.0, GAP_MOST.into(), notes) {
            out.gap = (n / 2.0).round() as u8 * 2;
        }
        if let Some(n) = number(map, "border_width", "border_width", f64::from(*WIDTH.start()) / 10.0, f64::from(*WIDTH.end()) / 10.0, notes) {
            out.width = (n * 10.0).round() as u8;
        }
        let edge = |v: &Value, said: &str, notes: &mut Notes| {
            let known = v.as_str().and_then(Edge::from_key);
            if known.is_none() {
                notes.push(format!("{said} is one of subtle, crisp, glow, off"));
            }
            known
        };
        if let Some(all) = map.get("border").filter(|v| !v.is_null()).and_then(|v| edge(v, "border", notes)) {
            out.edge = all;
        }
        let parts = |key: &str, notes: &mut Notes| match map.get(key) {
            Some(Value::Object(parts)) => {
                notes.extend(parts.keys().filter(|k| !Part::ALL.iter().any(|p| p.key() == *k)).take(3).map(|k| format!("{key} has no part called \u{201c}{}\u{201d}", crate::themes::tidy_name(k))));
                parts.clone()
            }
            None | Some(Value::Null) => Map::new(),
            Some(_) => {
                notes.push(format!("{key} needs its parts between {{ and }}"));
                Map::new()
            }
        };
        // (null for a part is the theme-wide edge, or the theme's own ground.)
        for (key, v) in &parts("borders", notes) {
            let Some(part) = Part::ALL.into_iter().find(|p| p.key() == key) else { continue };
            if v.is_null() {
                out.edges[part as usize] = None;
            } else if let Some(own) = edge(v, &format!("borders.{key}"), notes) {
                out.edges[part as usize] = Some(own);
            }
        }
        let own = parts("opacity", notes);
        for part in Part::ALL {
            match own.get(part.key()) {
                None => {}
                Some(Value::Null) => out.solid[part as usize] = None,
                Some(_) => {
                    if let Some(n) = number(&own, part.key(), &format!("opacity.{}", part.key()), (*SOLID.start()).into(), (*SOLID.end()).into(), notes) {
                        out.solid[part as usize] = Some(n.round() as u8);
                    }
                }
            }
        }
        out
    }
}

fn tenths(n: u8) -> Value {
    json!((f64::from(n) / 10.0 * 10.0).round() / 10.0)
}

impl serde::Serialize for Feel {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.json().serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Feel {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = <Value as serde::Deserialize>::deserialize(d)?;
        Ok(read.as_object().map(|m| Self::read(m, Self::default(), &mut Vec::new())).unwrap_or_default())
    }
}

/// What of it the listener set over a theme's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Own {
    pub radius: Option<u8>,
    pub gap: Option<u8>,
    pub edge: Option<Edge>,
    pub width: Option<u8>,
    /// (The inner None is the theme-wide edge or ground, asked for over a theme's own part.)
    pub edges: [Option<Option<Edge>>; 5],
    pub solid: [Option<Option<u8>>; 5],
}

impl Own {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    pub fn over(&self, base: &Feel) -> Feel {
        Feel {
            radius: self.radius.unwrap_or(base.radius),
            gap: self.gap.unwrap_or(base.gap),
            edge: self.edge.unwrap_or(base.edge),
            width: self.width.unwrap_or(base.width),
            edges: std::array::from_fn(|i| self.edges[i].unwrap_or(base.edges[i])),
            solid: std::array::from_fn(|i| self.solid[i].unwrap_or(base.solid[i])),
        }
    }

    /// `now` where it was `was`, over `base`: what changed is the listener's, but where that
    /// is what the theme has anyway.
    pub fn took(&mut self, base: &Feel, was: &Feel, now: &Feel) {
        fn one<T: PartialEq + Copy>(own: &mut Option<T>, base: T, was: T, now: T) {
            if now != was {
                *own = (now != base).then_some(now);
            }
        }
        one(&mut self.radius, base.radius, was.radius, now.radius);
        one(&mut self.gap, base.gap, was.gap, now.gap);
        one(&mut self.edge, base.edge, was.edge, now.edge);
        one(&mut self.width, base.width, was.width, now.width);
        for i in 0..5 {
            one(&mut self.edges[i], base.edges[i], was.edges[i], now.edges[i]);
            one(&mut self.solid[i], base.solid[i], was.solid[i], now.solid[i]);
        }
    }

    pub fn json(&self) -> Value {
        let mut out = Map::new();
        let mut put = |key: &str, v: Option<Value>| v.map(|v| out.insert(key.into(), v));
        put("radius", self.radius.map(Value::from));
        put("gap", self.gap.map(Value::from));
        put("border", self.edge.map(|e| e.key().into()));
        put("border_width", self.width.map(tenths));
        let parts = |own: [Option<Value>; 5]| {
            let map: Map<String, Value> = Part::ALL.into_iter().zip(own).filter_map(|(p, v)| Some((p.key().to_owned(), v?))).collect();
            (!map.is_empty()).then_some(Value::Object(map))
        };
        put("borders", parts(self.edges.map(|e| e.map(|e| json!(e.map(Edge::key))))));
        put("opacity", parts(self.solid.map(|s| s.map(|s| json!(s)))));
        Value::Object(out)
    }

    pub fn read(v: &Value) -> Self {
        let Some(map) = v.as_object() else { return Self::default() };
        let read = Feel::read(map, Feel::default(), &mut Vec::new());
        let said = |key: &str| map.get(key).is_some_and(|v| !v.is_null());
        let part = |of: &str, i: usize| map.get(of).and_then(|p| p.get(Part::ALL[i].key())).is_some();
        Self {
            radius: said("radius").then_some(read.radius),
            gap: said("gap").then_some(read.gap),
            edge: said("border").then_some(read.edge),
            width: said("border_width").then_some(read.width),
            edges: std::array::from_fn(|i| part("borders", i).then_some(read.edges[i])),
            solid: std::array::from_fn(|i| part("opacity", i).then_some(read.solid[i])),
        }
    }
}

// ---- As it is drawn ----

static NOW: RwLock<Option<Feel>> = RwLock::new(None);
/// Whether the window is too narrow to give any more of itself to the gaps.
static TIGHT: AtomicBool = AtomicBool::new(false);

thread_local! {
    #[cfg(test)]
    static LENT: Cell<Option<Feel>> = const { Cell::new(None) };
    /// The part being drawn, for its own ground (see `theme::tile_fill`).
    static HERE: Cell<Option<Part>> = const { Cell::new(None) };
}

/// Shows it so from the next frame on.
pub fn show(feel: Feel) {
    *NOW.write().unwrap() = Some(feel);
}

pub fn now() -> Feel {
    #[cfg(test)]
    if let Some(lent) = LENT.get() {
        return lent;
    }
    if let Some(feel) = *NOW.read().unwrap() {
        return feel;
    }
    let feel = crate::config::load().feel;
    show(feel);
    feel
}

/// Lent to what this thread draws while it is kept (see `theme::lend`).
#[cfg(test)]
pub struct Lent(Option<Feel>);

#[cfg(test)]
pub fn lend(feel: Feel) -> Lent {
    Lent(LENT.replace(Some(feel)))
}

#[cfg(test)]
impl Drop for Lent {
    fn drop(&mut self) {
        LENT.set(self.0);
    }
}

/// Said once a frame, before anything is laid out in it.
pub fn fits(window: f32) {
    TIGHT.store(window < 900.0, Ordering::Relaxed);
}

pub fn radius() -> u8 {
    now().radius
}

/// A corner `r` round as noobify comes, as round as the corners are now: no more than half
/// of what is `high`.
pub fn rounded(r: f32, high: f32) -> f32 {
    (r * f32::from(radius()) / f32::from(RADIUS)).min(high / 2.0)
}

/// The room between two parts.
pub fn gap() -> f32 {
    let gap = f32::from(now().gap);
    if TIGHT.load(Ordering::Relaxed) { gap.min(GAP.into()) } else { gap }
}

/// Draws `part` with its own ground while it is kept.
pub struct Here(Option<Part>);

pub fn drawing(part: Part) -> Here {
    Here(HERE.replace(Some(part)))
}

impl Drop for Here {
    fn drop(&mut self) {
        HERE.set(self.0);
    }
}

/// How solid the ground of the part being drawn is (0 to 255), where it has its own.
pub fn solid_here() -> Option<u8> {
    let part = HERE.get()?;
    now().solid[part as usize].map(|s| (f32::from(s) * 2.55).round() as u8)
}

/// How much of its strength a line that is only there faintly has.
const FAINT: f32 = 0.45;
/// How wide a crisp edge is where it is lit, for each point of it at rest.
pub const LIT: f32 = 1.5;
/// How strong a glowing edge's line and its light are at rest, and lit.
const GLOWS: [f32; 2] = [0.6, 1.0];
const HALO: f32 = 0.34;
const HALO_REACH: f32 = 9.0;

/// The line in a tile's own frame: only one of a single point fits it (a frame counts its
/// line into its margins, so another would move all that is in it). The rest is `finish`'s.
pub fn frame_line(p: &Palette, feel: &Feel, part: Part) -> Color32 {
    if feel.width != 10 {
        return Color32::TRANSPARENT;
    }
    rest_line(p, feel, part)
}

fn rest_line(p: &Palette, feel: &Feel, part: Part) -> Color32 {
    match feel.edge_of(part) {
        Edge::Crisp => p.border,
        Edge::Subtle => p.border.gamma_multiply(FAINT),
        Edge::Glow | Edge::Off => Color32::TRANSPARENT,
    }
}

/// `part`'s edge over what is in it, on the inside of `rect` (its outer edge) so nothing
/// moves, `lit` as far as music plays (0 to 1). Glow's light alone is outside it, in the gap.
pub fn finish(painter: &egui::Painter, rect: Rect, p: &Palette, feel: &Feel, part: Part, lit: f32) {
    if feel.edge_of(part) == Edge::Glow && rect.width() > 2.0 && rect.height() > 2.0 {
        for step in 0..HALO_REACH as u8 {
            let out = f32::from(step) + 0.5;
            let fades = (1.0 - out / HALO_REACH).powi(2);
            let round = f32::from(feel.radius) + out;
            painter.rect_stroke(rect.expand(out), round, Stroke::new(1.0, p.accent.gamma_multiply(HALO * glows(lit) * fades)), StrokeKind::Middle);
        }
    }
    outline(painter, rect, p, feel, part, lit);
}

fn glows(lit: f32) -> f32 {
    egui::lerp(GLOWS[0]..=GLOWS[1], lit)
}

/// `finish` without the light a glow has round it, for what fills its window: there is room
/// for it only in the corners, which it made square.
pub fn outline(painter: &egui::Painter, rect: Rect, p: &Palette, feel: &Feel, part: Part, lit: f32) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let (edge, wide) = (feel.edge_of(part), f32::from(feel.width) / 10.0);
    let line = |wide: f32, color: Color32| {
        painter.rect_stroke(rect, feel.radius, Stroke::new(wide, color), StrokeKind::Inside);
    };
    if feel.width != 10 && matches!(edge, Edge::Crisp | Edge::Subtle) {
        line(wide, rest_line(p, feel, part));
    }
    match edge {
        Edge::Crisp if lit > 0.0 => line(LIT * wide, p.accent.gamma_multiply(lit)),
        Edge::Subtle if lit > 0.0 => line(wide, p.accent.gamma_multiply(lit * FAINT)),
        Edge::Glow => line(LIT * wide, p.accent.gamma_multiply(glows(lit))),
        Edge::Off | Edge::Crisp | Edge::Subtle => {}
    }
}

#[cfg(test)]
#[path = "feel_tests.rs"]
mod tests;
