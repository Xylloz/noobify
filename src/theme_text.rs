//! The look as text, for whoever wants to type it: all of it said, each part changed as it is
//! typed. Only what was changed in the text changes: what it was made from is kept beside it,
//! so a part changed elsewhere meanwhile stays, and a part taken out of it goes back to the
//! theme's own. A number out of bounds is brought into them, a word that isn't known leaves
//! that part as it was, and both are said; text that doesn't read changes nothing.

use crate::config::Config;
use crate::feel::{self, Feel, Notes};
use crate::fonts;
use crate::hue::{ColorMotion, SPEEDS, Way};
use crate::layers::{self, Layers};
use crate::surface::{Glass, MOST, TINT_MOST};
use crate::theme::{self, Behind, ColorMode, GLOW_MOST, LISTED, Palette, Slot, TILE_ALPHA};
use crate::themes::{Look, tidy_name};
use serde_json::{Map, Value, json};

/// The longest text read.
pub const MOST_LONG: usize = 16 * 1024;
/// The most said of one text.
const NOTES: usize = 4;

type Doc = Map<String, Value>;

/// The parts, in the order they are written.
const ORDER: [&str; 12] = ["theme", "radius", "gap", "border", "border_width", "borders", "opacity", "colors", "font", "glass", "motion", "party_mode"];
const COLORS: [&str; 3] = ["mode", "tile_alpha", "glow"];
const GLASS: [&str; 5] = ["backdrop", "frost", "tint", "gloss", "guard"];

/// All of `cfg`'s look. `own`: the colours the theme has there without the listener's.
pub fn doc(cfg: &Config, own: Palette) -> Doc {
    let look = Look::of(cfg);
    let mut out = look.feel.whole();
    out.insert("theme".into(), theme::theme(look.theme).name.into());
    let shown = look.colors.laid_on(own);
    let mut colors = Map::new();
    colors.insert("mode".into(), look.colors.mode.key().into());
    for slot in Slot::ALL {
        colors.insert(slot.key().into(), theme::hex(look.colors.get(slot).filter(|_| counts(look.colors.mode, slot)).unwrap_or(slot.of(&shown))).into());
    }
    colors.insert("tile_alpha".into(), json!(look.colors.tile_alpha));
    colors.insert("glow".into(), json!(look.colors.glow));
    out.insert("colors".into(), colors.into());
    out.insert("font".into(), look.font.as_deref().unwrap_or(fonts::USUAL).into());
    let glass = Glass::of(look.colors.own_glass(look.backdrop.ground(look.theme)), &look.colors.surface);
    out.insert("glass".into(), json!({ "backdrop": look.backdrop.key(), "frost": glass.frost, "tint": glass.tint, "gloss": glass.gloss, "guard": glass.guarded }));
    out.insert("motion".into(), json!(look.motion));
    out.insert("party_mode".into(), cfg.party_mode.into());
    out
}

fn counts(mode: ColorMode, slot: Slot) -> bool {
    mode == ColorMode::Custom || mode == ColorMode::Accent && matches!(slot, Slot::Accent | Slot::Secondary)
}

/// `doc` written out, its parts in an order that makes sense.
pub fn text(doc: &Doc) -> String {
    let inner = |key: &str, map: &Doc| {
        let known: Vec<&str> = match key {
            "borders" | "opacity" => feel::Part::ALL.map(feel::Part::key).to_vec(),
            "colors" => COLORS[..1].iter().copied().chain(Slot::ALL.map(Slot::key)).chain(COLORS[1..].iter().copied()).collect(),
            "glass" => GLASS.to_vec(),
            _ => vec!["way", "speed", "vivid"],
        };
        let lines: Vec<String> = known.iter().filter_map(|k| Some(format!("    \"{k}\": {}", map.get(*k)?))).collect();
        format!("{{\n{}\n  }}", lines.join(",\n"))
    };
    let lines: Vec<String> = ORDER
        .iter()
        .filter_map(|key| {
            Some(match doc.get(*key)? {
                Value::Object(map) => format!("  \"{key}\": {}", inner(key, map)),
                v => format!("  \"{key}\": {v}"),
            })
        })
        .collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

/// Text that doesn't read, and where.
#[derive(Clone, PartialEq, Debug)]
pub struct Wrong {
    pub line: usize,
    pub why: String,
}

/// `text` as a doc.
pub fn read(text: &str) -> Result<Doc, Wrong> {
    if text.len() > MOST_LONG {
        return Err(Wrong { line: 1, why: "That is far longer than a theme".into() });
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(Wrong { line: 1, why: "A theme starts with { and ends with }".into() }),
        Err(e) => {
            // (Without its own "at line 3 column 7": the line is said beside it.)
            let why = e.to_string();
            let why = why.split(" at line ").next().unwrap_or_default();
            let mut letters = why.chars();
            let why = letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default();
            Err(Wrong { line: e.line().max(1), why })
        }
    }
}

/// The look a text makes of the one there is.
struct Edit {
    look: Look,
    /// Another theme beneath, by its number.
    theme: Option<u8>,
    party: bool,
    notes: Notes,
}

fn object<'a>(doc: &'a Doc, key: &str, notes: &mut Notes) -> Option<&'a Doc> {
    match doc.get(key)? {
        Value::Object(map) => Some(map),
        Value::Null => None,
        _ => {
            notes.push(format!("{key} needs its parts between {{ and }}"));
            None
        }
    }
}

fn unknown(map: &Doc, known: &[&str], of: &str, notes: &mut Notes) {
    for key in map.keys().filter(|k| !known.contains(&k.as_str())).take(2) {
        notes.push(format!("\u{201c}{}\u{201d} is no part of {of}", tidy_name(key)));
    }
}

/// What changed from `from` to `to`, made to the look of `cfg`.
fn edit(cfg: &Config, from: &Doc, to: &Doc) -> Edit {
    let layers: Layers = layers::there(cfg);
    let (now, base) = (Look { media: Default::default(), ..Look::of(cfg) }, layers.base.look());
    let mut notes = Notes::new();
    unknown(to, &ORDER, "a theme", &mut notes);
    let mut look = now.clone();
    let empty = Map::new();
    let changed = |key: &str| to.get(key) != from.get(key);

    // The parts of its feel that changed, and those taken out as the theme has them.
    let (mut feel, mut said) = (now.feel, Map::new());
    for key in ["radius", "gap", "border", "border_width"] {
        match to.get(key).filter(|v| !v.is_null()) {
            Some(v) if changed(key) => drop(said.insert(key.into(), v.clone())),
            Some(_) => {}
            None if changed(key) => match key {
                "radius" => feel.radius = base.feel.radius,
                "gap" => feel.gap = base.feel.gap,
                "border" => feel.edge = base.feel.edge,
                _ => feel.width = base.feel.width,
            },
            None => {}
        }
    }
    for key in ["borders", "opacity"] {
        let was = from.get(key).and_then(Value::as_object).unwrap_or(&empty);
        match to.get(key) {
            Some(Value::Object(parts)) => {
                said.insert(key.into(), Value::Object(parts.iter().filter(|(k, v)| was.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect()));
                for part in feel::Part::ALL.into_iter().filter(|p| was.contains_key(p.key()) && !parts.contains_key(p.key())) {
                    let at = part as usize;
                    if key == "borders" { feel.edges[at] = base.feel.edges[at] } else { feel.solid[at] = base.feel.solid[at] }
                }
            }
            None | Some(Value::Null) if changed(key) => {
                if key == "borders" { feel.edges = base.feel.edges } else { feel.solid = base.feel.solid }
            }
            None | Some(Value::Null) => {}
            Some(v) => drop(said.insert(key.into(), v.clone())),
        }
    }
    look.feel = Feel::read(&said, feel, &mut notes);

    if changed("colors") {
        let was = from.get("colors").and_then(Value::as_object).unwrap_or(&empty);
        match to.get("colors") {
            None | Some(Value::Null) => {
                look.colors = base.colors;
                look.colors.surface = now.colors.surface;
            }
            _ => {
                if let Some(map) = object(to, "colors", &mut notes) {
                    colors(&mut look, &base, was, map, &mut notes);
                }
            }
        }
    }
    if changed("font") {
        match to.get("font") {
            None | Some(Value::Null) => look.font = base.font.clone(),
            Some(v) => match v.as_str().and_then(fonts::tidy) {
                Some(name) => look.font = Some(name).filter(|n| !n.eq_ignore_ascii_case(fonts::USUAL)),
                None => notes.push("font is a font's name between quotes".into()),
            },
        }
    }
    if changed("glass") {
        let was = from.get("glass").and_then(Value::as_object).unwrap_or(&empty);
        if let Some(map) = object(to, "glass", &mut notes) {
            unknown(map, &GLASS, "glass", &mut notes);
            let new = |key: &str| map.get(key) != was.get(key);
            let set = &mut look.colors.surface;
            for (key, most, to, own) in [("frost", MOST, &mut set.frost, base.colors.surface.frost), ("tint", TINT_MOST, &mut set.tint, base.colors.surface.tint), ("gloss", MOST, &mut set.gloss, base.colors.surface.gloss)] {
                if new(key) {
                    match map.get(key) {
                        None | Some(Value::Null) => *to = own,
                        Some(_) => *to = feel::number(map, key, &format!("glass.{key}"), 0.0, most.into(), &mut notes).map(|n| n.round() as u8).or(*to),
                    }
                }
            }
            if new("guard") {
                match map.get("guard") {
                    None | Some(Value::Null) => set.guard = base.colors.surface.guard,
                    Some(Value::Bool(on)) => set.guard = Some(*on),
                    Some(_) => notes.push("glass.guard is true or false".into()),
                }
            }
            if new("backdrop") {
                match map.get("backdrop") {
                    None | Some(Value::Null) => look.backdrop = base.backdrop,
                    Some(v) => match Behind::ALL.into_iter().find(|b| Some(b.key()) == v.as_str()) {
                        Some(b) => look.backdrop = b,
                        None => notes.push(format!("glass.backdrop is one of {}", Behind::ALL.map(Behind::key).join(", "))),
                    },
                }
            }
        } else if !to.contains_key("glass") {
            (look.colors.surface, look.backdrop) = (base.colors.surface, base.backdrop);
        }
    }
    if changed("motion") {
        if let Some(map) = object(to, "motion", &mut notes) {
            unknown(map, &["way", "speed", "vivid"], "motion", &mut notes);
            if let Some(v) = map.get("way").filter(|v| !v.is_null()) {
                match Way::ALL.into_iter().find(|w| Some(w.key()) == v.as_str()) {
                    Some(way) => look.motion.way = way,
                    None => notes.push(format!("motion.way is one of {}", Way::ALL.map(Way::key).join(", "))),
                }
            }
            if let Some(n) = feel::number(map, "speed", "motion.speed", (*SPEEDS.start()).into(), (*SPEEDS.end()).into(), &mut notes) {
                look.motion.speed = n.round() as u8;
            }
            match map.get("vivid") {
                Some(Value::Bool(on)) => look.motion.vivid = *on,
                None | Some(Value::Null) => {}
                Some(_) => notes.push("motion.vivid is true or false".into()),
            }
        } else if !to.contains_key("motion") {
            look.motion = if base.motion.is_default() { ColorMotion::default() } else { base.motion };
        }
    }
    let mut party = cfg.party_mode;
    if changed("party_mode") {
        match to.get("party_mode") {
            Some(Value::Bool(on)) => party = *on,
            None | Some(Value::Null) => party = false,
            Some(_) => notes.push("party_mode is true or false".into()),
        }
    }
    let mut under = None;
    if changed("theme") && let Some(v) = to.get("theme").filter(|v| !v.is_null()) {
        let name = v.as_str().unwrap_or_default().trim().to_lowercase();
        under = LISTED.into_iter().find(|n| theme::theme(*n).name.to_lowercase() == name);
        if under.is_none() {
            notes.push(format!("theme is one of {}", LISTED.map(|n| theme::theme(n).name).join(", ")));
        }
    }
    notes.truncate(NOTES);
    Edit { look, theme: under, party, notes }
}

fn colors(look: &mut Look, base: &Look, was: &Doc, map: &Doc, notes: &mut Notes) {
    let known: Vec<&str> = COLORS.into_iter().chain(Slot::ALL.map(Slot::key)).collect();
    unknown(map, &known, "colors", notes);
    let new = |key: &str| map.get(key) != was.get(key);
    let mode = look.colors.mode;
    let mut asks = mode;
    let ask = |more: ColorMode, asks: &mut ColorMode| {
        if *asks != ColorMode::Custom {
            *asks = more;
        }
    };
    for slot in Slot::ALL.into_iter().filter(|s| new(s.key())) {
        match map.get(slot.key()) {
            None | Some(Value::Null) => look.colors.set(slot, base.colors.get(slot)),
            Some(v) => match v.as_str().and_then(|t| theme::parse_hex(t.trim())) {
                Some(c) => {
                    look.colors.set(slot, Some(c));
                    ask(if matches!(slot, Slot::Accent | Slot::Secondary) { ColorMode::Accent } else { ColorMode::Custom }, &mut asks);
                }
                None => notes.push(format!("colors.{} is a color such as \"#ff80aa\"", slot.key())),
            },
        }
    }
    for (key, least, most) in [("tile_alpha", *TILE_ALPHA.start(), *TILE_ALPHA.end()), ("glow", 0, GLOW_MOST)] {
        if !new(key) {
            continue;
        }
        let own = if key == "glow" { base.colors.glow } else { base.colors.tile_alpha };
        let to = if key == "glow" { &mut look.colors.glow } else { &mut look.colors.tile_alpha };
        match map.get(key) {
            None | Some(Value::Null) => *to = own,
            Some(_) => {
                if let Some(n) = feel::number(map, key, &format!("colors.{key}"), least.into(), most.into(), notes) {
                    *to = Some(n.round() as u8);
                    asks = ColorMode::Custom;
                }
            }
        }
    }
    look.colors.mode = asks;
    if new("mode") {
        match map.get("mode") {
            // (Taken out while colours are typed in, it is the one those ask for.)
            None | Some(Value::Null) => look.colors.mode = if asks == mode { base.colors.mode } else { asks },
            Some(v) => match ColorMode::ALL.into_iter().find(|m| Some(m.key()) == v.as_str()) {
                Some(m) => look.colors.mode = m,
                None => notes.push(format!("colors.mode is one of {}", ColorMode::ALL.map(ColorMode::key).join(", "))),
            },
        }
    }
}

/// Changes the settings as the text went from `from` to `to`, the listener's own over the
/// theme beneath. What of it was brought into bounds, or not known.
pub fn put(cfg: &mut Config, from: &Doc, to: &Doc) -> Notes {
    // (Another theme first, with its own backdrop and colours; the rest is over that.)
    if let Some(n) = edit(cfg, from, to).theme {
        layers::pick_own(cfg, n);
    }
    let Edit { look, party, notes, .. } = edit(cfg, from, to);
    Look { media: cfg.own_wallpaper.clone(), overlay: None, ..look }.put(cfg);
    cfg.party_mode = party;
    notes
}

#[cfg(test)]
#[path = "theme_text_tests.rs"]
mod tests;
