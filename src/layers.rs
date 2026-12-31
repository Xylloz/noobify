//! A look is two layers: the theme beneath (one of noobify's own, or a saved one) and, over
//! it, whatever the listener set themselves. Changing the theme changes the one beneath and
//! nothing of theirs; "Reset overrides" lifts theirs off, and can be undone.
//!
//! `Config`'s own fields are the two laid together, as everything draws them (and as an
//! older noobify reads them). Whatever is changed there is the listener's: `settle` finds
//! what changed after every write (see `config::update`) and keeps it in their layer, so
//! no switch in Settings has to know of layers, and none can go round them.
//!
//! Two things don't lie over every theme alike. Colors picked one by one (Custom) go with the
//! theme they were picked on, and are there again when that is: a black picked over Light would
//! leave nothing to read on Dark. And a theme with a backdrop of its own (Clear's glass, a saved
//! theme's picture) shows it: the listener's rests until a theme without one.

use crate::config::Config;
use crate::feel::Own;
use crate::hue::ColorMotion;
use crate::overlay::look::Preset;
use crate::own_wallpaper::OwnBackdrop;
use crate::surface::Surface;
use crate::theme::{self, Behind, ColorMode, Slot, ThemeOverrides};
use crate::themes::Look;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The theme beneath.
#[derive(Clone, PartialEq, Debug)]
pub enum Base {
    /// One of noobify's own, and the one no longer offered whose colours it has (see
    /// `ThemeOverrides::kept`).
    Own(u8, Option<u8>),
    /// A saved one, by its id, as it was when it was put on.
    Saved(String, Box<Look>),
}

impl Base {
    /// What custom colours are kept under.
    fn key(&self) -> String {
        match self {
            Self::Own(n, None) => format!("t{n}"),
            Self::Own(n, Some(k)) => format!("t{n}k{k}"),
            Self::Saved(id, _) => id.clone(),
        }
    }

    pub fn look(&self) -> Look {
        match self {
            Self::Own(n, kept) => Look { theme: *n, colors: ThemeOverrides::default().over_kept(*kept), backdrop: theme::now(*n).backdrop.unwrap_or_default(), ..Look::default() },
            Self::Saved(_, look) => (**look).clone(),
        }
    }
}

/// The listener's own colours over one theme.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Paint {
    colors: ThemeOverrides,
    /// In place of the theme's own rather than over them.
    whole: bool,
}

/// The listener's layer: only what they set.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Mine {
    /// The accents that go with them to every theme, and whether they are asked for.
    accent: ThemeOverrides,
    /// The colours picked on one theme, by its `Base::key`.
    paints: BTreeMap<String, Paint>,
    surface: Surface,
    backdrop: Option<Behind>,
    /// `backdrop` waits: the theme there is has one of its own.
    rests: bool,
    media: OwnBackdrop,
    /// The theme's own picture framed or looped otherwise.
    tuned: OwnBackdrop,
    /// Colours from the picture, asked for (or not) on one theme.
    picture_colors: Option<(String, bool)>,
    motion: Option<ColorMotion>,
    feel: Own,
    font: Option<String>,
}

/// The most themes custom colours are remembered for.
const PAINTS: usize = 64;

/// `c` without its glass and its theme no longer offered.
fn paint_of(c: &ThemeOverrides) -> ThemeOverrides {
    let mut out = *c;
    (out.surface, out.kept) = Default::default();
    out
}

/// The accents of `c`, asked for where there is one.
fn accents_of(c: &ThemeOverrides, mode: ColorMode) -> ThemeOverrides {
    let mut out = ThemeOverrides::none(mode);
    for slot in [Slot::Accent, Slot::Secondary] {
        out.set(slot, c.get(slot));
    }
    out
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layers {
    pub base: Base,
    pub mine: Mine,
}

/// A part of the listener's layer, as Settings names it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Media,
    Backdrop,
    Glass,
    Colors,
    Motion,
    Corners,
    Density,
    Borders,
    Sections,
    Font,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Media => "custom media",
            Self::Backdrop => "backdrop",
            Self::Glass => "glass",
            Self::Colors => "colors",
            Self::Motion => "color motion",
            Self::Corners => "corners",
            Self::Density => "density",
            Self::Borders => "borders",
            Self::Sections => "sections",
            Self::Font => "font",
        }
    }
}

impl Layers {
    /// The colours the two come to: whose, and over what.
    fn colors(&self, base: &Look) -> ThemeOverrides {
        let (own, mine) = (paint_of(&base.colors), &self.mine);
        let painted = mine.paints.get(&self.base.key());
        let mut out = match painted {
            Some(p) if p.whole => p.colors,
            _ if own.mode == ColorMode::Theme => {
                // (Colours resting under the theme's own mode stay there to come back to.)
                let mut out = painted.map(|p| p.colors).unwrap_or(own);
                out.mode = mine.accent.mode;
                for slot in [Slot::Accent, Slot::Secondary] {
                    out.set(slot, mine.accent.get(slot).or(own.get(slot)));
                }
                out
            }
            _ => {
                let mut out = own;
                if mine.accent.mode == ColorMode::Accent {
                    for slot in [Slot::Accent, Slot::Secondary] {
                        out.set(slot, mine.accent.get(slot).or(own.get(slot)));
                    }
                }
                out
            }
        };
        let (s, b) = (&mine.surface, &base.colors.surface);
        out.surface = Surface { frost: s.frost.or(b.frost), tint: s.tint.or(b.tint), gloss: s.gloss.or(b.gloss), guard: s.guard.or(b.guard) };
        out.kept = base.colors.kept;
        out
    }

    /// The picture behind it, the theme's own where that is what shows.
    fn media(&self, base: &Look, backdrop: Behind) -> OwnBackdrop {
        let mine = &self.mine;
        let tuned = || if mine.tuned.picked() && mine.tuned.file() == base.media.file() { mine.tuned.clone() } else { base.media.clone() };
        let own = mine.media.picked() && (backdrop != Behind::Media || mine.backdrop == Some(Behind::Media) && !mine.rests);
        if own || !base.media.picked() { mine.media.clone() } else { tuned() }
    }

    /// The two laid together. (Its overlay is the theme's: the listener's own is `Config`'s.)
    pub fn look(&self) -> Look {
        let (base, mine) = (self.base.look(), &self.mine);
        let backdrop = mine.backdrop.filter(|_| !mine.rests).unwrap_or(base.backdrop);
        let key = self.base.key();
        Look {
            theme: base.theme,
            colors: self.colors(&base),
            backdrop,
            picture_colors: mine.picture_colors.as_ref().filter(|(on, _)| *on == key).map_or(base.picture_colors, |p| p.1),
            media: self.media(&base, backdrop),
            motion: mine.motion.unwrap_or(base.motion),
            feel: mine.feel.over(&base.feel),
            font: mine.font.clone().or(base.font.clone()).filter(|f| f != crate::fonts::USUAL),
            overlay: base.overlay,
        }
    }

    /// What was `was` is now `now`: the difference is the listener's.
    fn took(&mut self, was: &Look, now: &Look) {
        let (base, key) = (self.base.look(), self.base.key());
        let mine = &mut self.mine;
        let (then, paint) = (paint_of(&was.colors), paint_of(&now.colors));
        if paint != then {
            let own = paint_of(&base.colors);
            let accented = [Slot::Accent, Slot::Secondary].iter().any(|s| paint.get(*s).is_some());
            // (Custom's accents go along to other themes as an accent does.)
            mine.accent = match paint.mode {
                ColorMode::Custom if accented => accents_of(&paint, ColorMode::Accent),
                ColorMode::Custom => ThemeOverrides::default(),
                mode => accents_of(&paint, mode),
            };
            let whole = paint.mode == ColorMode::Custom || own.mode != ColorMode::Theme;
            let more = whole || paint != accents_of(&paint, paint.mode);
            mine.paints.remove(&key);
            if paint == own {
                mine.accent = ThemeOverrides::default();
            } else if more {
                while mine.paints.len() >= PAINTS {
                    mine.paints.pop_first();
                }
                mine.paints.insert(key.clone(), Paint { colors: paint, whole });
            }
        }
        let own = base.colors.surface;
        fn one<T: PartialEq + Copy>(mine: &mut Option<T>, base: Option<T>, was: Option<T>, now: Option<T>) {
            if now != was {
                *mine = now.filter(|_| now != base);
            }
        }
        let (then, glass) = (was.colors.surface, now.colors.surface);
        one(&mut mine.surface.frost, own.frost, then.frost, glass.frost);
        one(&mut mine.surface.tint, own.tint, then.tint, glass.tint);
        one(&mut mine.surface.gloss, own.gloss, then.gloss, glass.gloss);
        one(&mut mine.surface.guard, own.guard, then.guard, glass.guard);
        if now.media != was.media {
            if now.media.picked() && now.media.file() == base.media.file() {
                mine.tuned = if now.media == base.media { OwnBackdrop::default() } else { now.media.clone() };
            } else if now.media.picked() || was.media.file() != base.media.file() || !was.media.picked() {
                mine.media = now.media.clone();
                if now.media.picked() && now.backdrop == Behind::Media {
                    (mine.backdrop, mine.rests) = (Some(Behind::Media), false);
                }
            }
        }
        if now.backdrop != was.backdrop {
            (mine.backdrop, mine.rests) = (Some(now.backdrop).filter(|b| *b != base.backdrop), false);
        }
        if now.picture_colors != was.picture_colors {
            mine.picture_colors = (now.picture_colors != base.picture_colors).then(|| (key, now.picture_colors));
        }
        if now.motion != was.motion {
            mine.motion = Some(now.motion).filter(|m| *m != base.motion);
        }
        mine.feel.took(&base.feel, &was.feel, &now.feel);
        if now.font != was.font {
            mine.font = now.font.clone().or_else(|| base.font.is_some().then(|| crate::fonts::USUAL.to_owned())).filter(|f| Some(f) != base.font.as_ref());
        }
    }

    /// What the listener has set that lies over the theme there is, in the order Settings
    /// has it.
    pub fn set(&self) -> Vec<Kind> {
        let (base, now, mine) = (self.base.look(), self.look(), &self.mine);
        let shows = !mine.rests && now.backdrop == Behind::Media && mine.backdrop == Some(Behind::Media);
        let feel = &mine.feel;
        [
            (Kind::Media, shows && mine.media.picked() || mine.tuned.picked() && mine.tuned.file() == base.media.file()),
            (Kind::Backdrop, !shows && !mine.rests && mine.backdrop.is_some()),
            (Kind::Glass, mine.surface != Surface::default()),
            (Kind::Colors, paint_of(&now.colors) != paint_of(&base.colors) || now.picture_colors != base.picture_colors),
            (Kind::Motion, mine.motion.is_some()),
            (Kind::Corners, feel.radius.is_some()),
            (Kind::Density, feel.gap.is_some()),
            (Kind::Borders, feel.edge.is_some() || feel.width.is_some()),
            (Kind::Sections, feel.edges.iter().any(Option::is_some) || feel.solid.iter().any(Option::is_some)),
            (Kind::Font, mine.font.is_some()),
        ]
        .into_iter()
        .filter_map(|(kind, on)| on.then_some(kind))
        .collect()
    }

    /// The copies of pictures either names (see `own_wallpaper::tidy`).
    pub fn files(&self) -> impl Iterator<Item = &str> {
        let base = match &self.base {
            Base::Saved(_, look) => look.media.file(),
            Base::Own(..) => None,
        };
        [base, self.mine.media.file(), self.mine.tuned.file()].into_iter().flatten()
    }

    /// Puts `base` beneath, the listener's layer as it is over it.
    fn onto(&mut self, base: Base) {
        // (The picture worn with a theme is theirs to come back to, if they have no other.)
        if !self.mine.media.picked() {
            self.mine.media = self.base.look().media;
        }
        self.base = base;
        self.mine.rests = self.mine.backdrop.is_some() && self.base.look().backdrop != Behind::Theme;
    }

    fn json(&self) -> Value {
        let mine = &self.mine;
        let mut own = Map::new();
        if !mine.accent.is_default() {
            own.insert("accent".into(), json!(mine.accent));
        }
        if !mine.paints.is_empty() {
            let one = |p: &Paint| {
                let mut v = json!(p.colors);
                if p.whole {
                    v["whole"] = true.into();
                }
                v
            };
            own.insert("colors".into(), Value::Object(mine.paints.iter().map(|(k, p)| (k.clone(), one(p))).collect()));
        }
        let mut glass = Map::new();
        mine.surface.write(&mut glass);
        if !glass.is_empty() {
            own.insert("glass".into(), glass.into());
        }
        if let Some(b) = mine.backdrop {
            own.insert("backdrop".into(), json!(b));
        }
        if mine.rests {
            own.insert("rests".into(), true.into());
        }
        for (key, media) in [("media", &mine.media), ("tuned", &mine.tuned)] {
            if !media.is_default() {
                own.insert(key.into(), json!(media));
            }
        }
        if let Some((on, yes)) = &mine.picture_colors {
            own.insert("picture_colors".into(), json!({ "on": on, "yes": yes }));
        }
        if let Some(motion) = &mine.motion {
            own.insert("motion".into(), json!(motion));
        }
        if !mine.feel.is_none() {
            own.insert("feel".into(), mine.feel.json());
        }
        if let Some(font) = &mine.font {
            own.insert("font".into(), font.clone().into());
        }
        let base = match &self.base {
            Base::Own(n, kept) => json!({ "theme": n, "kept": kept }),
            Base::Saved(id, look) => json!({ "id": id, "look": look }),
        };
        json!({ "base": base, "mine": own })
    }

    /// Read back; None where it isn't one, and it is made again from the look there is.
    fn read(v: &Value) -> Option<Self> {
        let base = v.get("base")?;
        let base = match base.get("look") {
            Some(look) => Base::Saved(base.get("id")?.as_str()?.chars().take(32).collect(), Box::new(Look::read(look)?)),
            None => {
                let number = |key: &str| base.get(key).and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok()).filter(|n| theme::numbered(*n).is_some());
                Base::Own(number("theme")?, number("kept"))
            }
        };
        let own = v.get("mine")?.as_object()?;
        let part = |key: &str| own.get(key).cloned().unwrap_or(Value::Null);
        let paints = part("colors").as_object().into_iter().flatten().take(PAINTS).filter_map(|(k, p)| Some((k.chars().take(32).collect(), Paint { colors: paint_of(&serde_json::from_value(p.clone()).ok()?), whole: p.get("whole").and_then(Value::as_bool).unwrap_or(false) }))).collect();
        let mine = Mine {
            accent: paint_of(&serde_json::from_value(part("accent")).unwrap_or_default()),
            paints,
            surface: part("glass").as_object().map(Surface::read).unwrap_or_default(),
            backdrop: own.get("backdrop").and_then(|b| serde_json::from_value(b.clone()).ok()),
            rests: part("rests").as_bool().unwrap_or(false),
            media: serde_json::from_value(part("media")).unwrap_or_default(),
            tuned: serde_json::from_value(part("tuned")).unwrap_or_default(),
            picture_colors: own.get("picture_colors").and_then(|p| Some((p.get("on")?.as_str()?.chars().take(32).collect(), p.get("yes")?.as_bool()?))),
            motion: own.get("motion").and_then(|m| serde_json::from_value(m.clone()).ok()),
            feel: Own::read(&part("feel")),
            font: own.get("font").and_then(Value::as_str).and_then(crate::fonts::tidy),
        };
        Some(Self { base, mine })
    }
}

impl serde::Serialize for Layers {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.json().serialize(s)
    }
}

pub fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Layers>>, D::Error> {
    Ok(Layers::read(&<Value as serde::Deserialize>::deserialize(d)?).map(Box::new))
}

/// `Look::of` with the picture that waits, which is part of the layers whatever shows.
fn all_of(cfg: &Config) -> Look {
    Look { media: cfg.own_wallpaper.clone(), overlay: None, ..Look::of(cfg) }
}

/// Lays the layers together in `cfg`.
fn lay(cfg: &mut Config, layers: Layers) {
    let look = layers.look();
    let media = look.media.clone();
    Look { overlay: None, ..look }.put(cfg);
    cfg.own_wallpaper = media;
    cfg.layers = Some(Box::new(layers));
}

/// After any change of the settings: what changed of the look is the listener's own, whoever
/// wrote it. Settings from before there were layers (or from an older noobify since) are taken
/// apart into them, and look as they did.
pub fn settle(cfg: &mut Config) {
    if cfg.theme_list < crate::config::THEME_LIST {
        return;
    }
    let now = all_of(cfg);
    let own = Base::Own(now.theme, now.colors.kept);
    let mut layers = match cfg.layers.take() {
        Some(layers) => *layers,
        None if !cfg.saved_theme.is_empty() => {
            let media = now.media.clone();
            let own = if now.backdrop == Behind::Media { media.clone() } else { OwnBackdrop::default() };
            let base = Look { font: None, media: own, ..now.clone() };
            Layers { base: Base::Saved(cfg.saved_theme.clone(), Box::new(base)), mine: Mine { media, ..Mine::default() } }
        }
        None => Layers { base: own.clone(), mine: Mine::default() },
    };
    // (Another theme written there by hand: that is the one beneath.)
    let was = layers.look();
    if (was.theme, was.colors.kept) != (now.theme, now.colors.kept) {
        layers.onto(own);
    }
    let was = all(&layers);
    if was != now {
        layers.took(&was, &now);
    }
    lay(cfg, layers);
}

fn all(layers: &Layers) -> Look {
    Look { overlay: None, ..layers.look() }
}

fn of(cfg: &Config) -> Layers {
    cfg.layers.as_deref().cloned().unwrap_or_else(|| {
        let mut cfg = cfg.clone();
        cfg.theme_list = crate::config::THEME_LIST;
        settle(&mut cfg);
        *cfg.layers.unwrap()
    })
}

/// The layers of `cfg`'s look, taken apart now if it has none yet.
pub fn there(cfg: &Config) -> Layers {
    of(cfg)
}

/// Theme `n` beneath, all of the listener's layer as it was.
pub fn pick_own(cfg: &mut Config, n: u8) {
    let now = theme::now(n);
    let mut layers = of(cfg);
    let base = Base::Own(now.theme, now.kept);
    if layers.base != base {
        layers.onto(base);
    } else {
        layers.mine.rests = layers.mine.backdrop.is_some() && layers.base.look().backdrop != Behind::Theme;
    }
    cfg.saved_theme.clear();
    lay(cfg, layers);
}

/// The saved theme `id` beneath, all of the listener's layer as it was.
pub fn pick_saved(cfg: &mut Config, look: &Look, id: &str) {
    let mut layers = of(cfg);
    layers.onto(Base::Saved(id.to_owned(), Box::new(look.clone())));
    cfg.saved_theme = id.to_owned();
    lay(cfg, layers);
}

/// `look` exactly as it is, with nothing of the listener's over it but what it doesn't say
/// (their font, where it names none). Their picture waits.
pub fn wear(cfg: &mut Config, look: &Look, id: &str) {
    let mut was = of(cfg);
    was.onto(Base::Saved(id.to_owned(), Box::new(look.clone())));
    let mine = Mine { media: was.mine.media, font: was.mine.font.filter(|_| look.font.is_none()), ..Mine::default() };
    cfg.saved_theme = id.to_owned();
    lay(cfg, Layers { base: was.base, mine });
}

/// The look there is, saved as the theme `id`: that is the one beneath now. The listener's
/// layer stays, for the next theme.
pub fn saved_as(cfg: &mut Config, look: &Look, id: &str) {
    let mut layers = of(cfg);
    layers.base = Base::Saved(id.to_owned(), Box::new(look.clone()));
    cfg.saved_theme = id.to_owned();
    lay(cfg, layers);
}

/// "Reset overrides": the theme as it comes. Their picture waits where it was; all of it
/// can be put back with `undo`.
pub fn reset(cfg: &mut Config) {
    let was = of(cfg);
    let media = was.mine.media.clone();
    let base = was.base.clone();
    remember(cfg);
    lay(cfg, Layers { base, mine: Mine { media, ..Mine::default() } });
}

/// What there is now, to go back to.
pub fn snapshot(cfg: &Config) -> Before {
    Before { saved: cfg.saved_theme.clone(), layers: of(cfg), overlay: cfg.overlay.with_themes.then(|| Preset::of(&cfg.overlay)) }
}

pub fn restore(cfg: &mut Config, before: Before) {
    cfg.saved_theme = before.saved;
    if let Some(preset) = before.overlay {
        preset.put(&mut cfg.overlay);
    }
    lay(cfg, before.layers);
}

/// Keeps what there is for `undo`.
pub fn remember(cfg: &mut Config) {
    cfg.layers_before = Some(Box::new(snapshot(cfg)));
}

/// What there was before the last thing that can be undone, back; and what there is now
/// kept in its place, so undoing that is undoing the undo.
pub fn undo(cfg: &mut Config) {
    let Some(before) = cfg.layers_before.take() else { return };
    remember(cfg);
    restore(cfg, *before);
}

#[derive(Clone, PartialEq, Debug)]
pub struct Before {
    saved: String,
    pub layers: Layers,
    overlay: Option<Preset>,
}

impl serde::Serialize for Before {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = self.layers.json();
        out["saved"] = self.saved.clone().into();
        out["overlay"] = json!(self.overlay);
        out.serialize(s)
    }
}

pub fn lenient_before<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Before>>, D::Error> {
    let v = <Value as serde::Deserialize>::deserialize(d)?;
    let saved = v.get("saved").and_then(Value::as_str).unwrap_or_default().chars().take(32).collect();
    Ok(Layers::read(&v).map(|layers| Box::new(Before { saved, layers, overlay: v.get("overlay").and_then(|o| serde_json::from_value(o.clone()).ok()) })))
}

// ---- Taking part of another theme ----

/// The parts of a theme that can be taken apart from the rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Piece {
    Backdrop,
    Colors,
    Feel,
    Font,
    Motion,
}

impl Piece {
    pub const ALL: [Self; 5] = [Self::Backdrop, Self::Colors, Self::Feel, Self::Font, Self::Motion];

    pub fn name(self) -> &'static str {
        ["Backdrop and glass", "Colors", "Corners, spacing and borders", "Font", "Color motion"][self as usize]
    }
}

/// `theirs` with the parts not `taken` as `mine` has them.
pub fn mixed(mine: &Look, theirs: &Look, taken: [bool; 5]) -> Look {
    let of = |p: Piece| if taken[p as usize] { theirs } else { mine };
    let (back, paint) = (of(Piece::Backdrop), of(Piece::Colors));
    let mut colors = paint.colors;
    colors.surface = back.colors.surface;
    Look {
        theme: paint.theme,
        colors,
        backdrop: back.backdrop,
        // (Colours from the picture are of that picture: with another, the theme's own.)
        picture_colors: paint.picture_colors && taken[Piece::Backdrop as usize] == taken[Piece::Colors as usize],
        media: back.media.clone(),
        motion: of(Piece::Motion).motion,
        feel: of(Piece::Feel).feel,
        font: if taken[Piece::Font as usize] { theirs.font.clone().or_else(|| mine.font.clone()) } else { mine.font.clone() },
        overlay: if taken == [true; 5] { theirs.overlay } else { mine.overlay },
    }
}

/// Wears `mixed`: what was taken is of the theme beneath, and the rest stays as it was, the
/// listener's still theirs and still over it. Their own picture waits if another's is taken.
pub fn remix(cfg: &mut Config, theirs: &Look, id: &str, taken: [bool; 5]) {
    remember(cfg);
    let mut layers = of(cfg);
    let took = |p: Piece| taken[p as usize];
    let beneath = Look { overlay: None, ..mixed(&layers.base.look(), theirs, taken) };
    // (Under the same name while the colours are the same, so those picked on them stay.)
    let name = if took(Piece::Colors) { id.to_owned() } else { layers.base.key() };
    let rested = layers.mine.rests;
    layers.onto(Base::Saved(name.clone(), Box::new(beneath)));
    let mine = &mut layers.mine;
    mine.rests = rested;
    if took(Piece::Backdrop) {
        (mine.backdrop, mine.rests, mine.surface, mine.tuned) = Default::default();
    }
    if took(Piece::Colors) {
        (mine.accent, mine.picture_colors) = Default::default();
        mine.paints.remove(&name);
        cfg.saved_theme = id.to_owned();
    }
    if took(Piece::Feel) {
        mine.feel = Own::default();
    }
    if took(Piece::Font) && theirs.font.is_some() {
        mine.font = None;
    }
    if took(Piece::Motion) {
        mine.motion = None;
    }
    lay(cfg, layers);
    if let Some(preset) = theirs.overlay.filter(|_| taken == [true; 5]) {
        preset.put(&mut cfg.overlay);
    }
}

#[cfg(test)]
#[path = "layers_tests.rs"]
mod tests;
