//! What the overlay is: its five layouts, its five surfaces, its size and what is kept of
//! them. The two are picked apart from each other, so every surface goes with every layout.
//! Nothing here draws or asks the system anything.

use crate::theme::{self, Palette, TEXT_CONTRAST};
use eframe::egui::{Color32, Vec2, vec2};
use serde::{Deserialize, Deserializer, Serialize};

/// How much of its window is round it, clear, in points at every size: room for its shadow.
/// Where it is, is said and kept of it without this.
pub const ROOM: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    PureText,
    MicroPill,
    #[default]
    CompactStrip,
    AlbumCard,
    LyricsBar,
}

impl Layout {
    pub const ALL: [Layout; 5] = [Layout::PureText, Layout::MicroPill, Layout::CompactStrip, Layout::AlbumCard, Layout::LyricsBar];

    pub fn name(self) -> &'static str {
        match self {
            Layout::PureText => "Gaming HUD",
            Layout::MicroPill => "Tiny Pill",
            Layout::CompactStrip => "Compact Strip",
            Layout::AlbumCard => "Floating Art",
            Layout::LyricsBar => "Lyrics Ticker",
        }
    }

    /// The one after it, round to the first.
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|l| *l == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// Its size in points at Medium.
    pub fn size(self) -> Vec2 {
        match self {
            Layout::PureText => vec2(310.0, 60.0),
            Layout::MicroPill => vec2(290.0, 40.0),
            Layout::CompactStrip => vec2(360.0, 68.0),
            Layout::AlbumCard => vec2(216.0, 216.0),
            Layout::LyricsBar => vec2(420.0, 100.0),
        }
    }

    /// The least and the most of its width, where that goes by what is
    /// written on it: none of it is empty with a short name, and a long one has room.
    pub fn snug(self) -> Option<[f32; 2]> {
        match self {
            Layout::PureText => Some([260.0, 400.0]),
            Layout::MicroPill => Some([220.0, 360.0]),
            _ => None,
        }
    }

    /// Whether it has something that moves with the music on it.
    pub fn sounds(self) -> bool {
        !matches!(self, Layout::PureText | Layout::LyricsBar)
    }

    /// How round its corners are, in points at Medium.
    pub fn radius(self) -> f32 {
        match self {
            Layout::MicroPill => 20.0,
            Layout::AlbumCard => 18.0,
            Layout::PureText => 12.0,
            _ => 14.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Surface {
    #[default]
    MatchTheme,
    FrostedGlass,
    ArtBlur,
    Transparent,
    Wireframe,
}

impl Surface {
    pub const ALL: [Surface; 5] = [Surface::MatchTheme, Surface::FrostedGlass, Surface::ArtBlur, Surface::Transparent, Surface::Wireframe];

    pub fn name(self) -> &'static str {
        match self {
            Surface::MatchTheme => "Theme Match",
            Surface::FrostedGlass => "Frosted Glass",
            Surface::ArtBlur => "Album Art Blur",
            Surface::Transparent => "Transparent",
            Surface::Wireframe => "Wireframe",
        }
    }

    /// Whether how solid it is can be picked.
    pub fn has_opacity(self) -> bool {
        matches!(self, Surface::FrostedGlass | Surface::ArtBlur)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Size {
    Compact,
    #[default]
    Medium,
    Large,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Compact, Size::Medium, Size::Large];

    pub fn name(self) -> &'static str {
        match self {
            Size::Compact => "Compact",
            Size::Medium => "Medium",
            Size::Large => "Large",
        }
    }

    pub fn times(self) -> f32 {
        match self {
            Size::Compact => 0.85,
            Size::Medium => 1.0,
            Size::Large => 1.3,
        }
    }
}

/// How solid the overlay may be made, in percent.
pub const OPACITY: std::ops::RangeInclusive<u8> = 25..=100;

/// What a monitor has of its own: how the overlay looks there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Dress {
    #[serde(deserialize_with = "known")]
    pub layout: Layout,
    #[serde(deserialize_with = "known")]
    pub surface: Surface,
    #[serde(deserialize_with = "known")]
    pub size: Size,
    #[serde(deserialize_with = "percent")]
    pub opacity: u8,
}

impl Default for Dress {
    fn default() -> Self {
        Dress { layout: Layout::default(), surface: Surface::default(), size: Size::default(), opacity: 80 }
    }
}

impl Dress {
    /// Its size in points, `wide` (at Medium) where that goes by what is on it.
    pub fn points(self, wide: Option<f32>) -> Vec2 {
        let mut size = self.layout.size();
        if let (Some(_), Some(wide)) = (self.layout.snug(), wide) {
            size.x = wide;
        }
        (size * self.size.times()).round()
    }
}

/// Where it was left on one monitor, in that monitor's own pixels from its corner, and
/// how it looked there.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub monitor: String,
    pub at: [i32; 2],
    /// How wide it was there, in pixels, where that goes by the song.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<i32>,
    #[serde(flatten)]
    pub dress: Dress,
}

/// How many monitors' places are kept, the latest used first.
const PLACES: usize = 12;

/// The overlay as config.json has it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub on: bool,
    /// How it looks where it is now.
    #[serde(flatten)]
    pub dress: Dress,
    /// Its visualizer, by its number in `barviz::BarVizKind::ALL`.
    pub viz: u8,
    /// Its buttons are seen only with the pointer on it (Compact Strip's: `strip_hides`).
    pub hide_controls: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub strip_hides: bool,
    pub snap: bool,
    /// The line being sung, under Gaming HUD's artist.
    pub lyric: bool,
    /// A theme saved now carries its layout and surface with it.
    pub with_themes: bool,
    /// Clicks go through it to what is under it.
    pub click_through: bool,
    /// Each monitor's, the one it was last on first.
    #[serde(deserialize_with = "whole")]
    pub places: Vec<Place>,
}

impl Default for Kept {
    fn default() -> Self {
        Kept { on: false, dress: Dress::default(), viz: 4, hide_controls: true, strip_hides: false, snap: true, lyric: false, with_themes: false, click_through: false, places: Vec::new() }
    }
}

impl Kept {
    pub fn is_default(&self) -> bool {
        *self == Kept::default()
    }

    /// Whether its buttons wait for the pointer: Compact Strip's are there all along unless
    /// that is asked of it.
    pub fn hides(&self) -> bool {
        if self.dress.layout == Layout::CompactStrip { self.strip_hides } else { self.hide_controls }
    }

    pub fn flip_hides(&mut self) {
        let which = if self.dress.layout == Layout::CompactStrip { &mut self.strip_hides } else { &mut self.hide_controls };
        *which = !*which;
    }

    /// It was left `at` on `monitor`, looking as it does, `wide` where that goes by the song.
    pub fn left(&mut self, monitor: &str, at: [i32; 2], wide: Option<i32>) {
        self.places.retain(|p| p.monitor != monitor);
        self.places.insert(0, Place { monitor: monitor.to_owned(), at, wide, dress: self.dress });
        self.places.truncate(PLACES);
    }

    /// It is brought onto `monitor`: it looks as it did there, or, the first time, as it does.
    pub fn arrives(&mut self, monitor: &str) {
        if let Some(p) = self.places.iter().find(|p| p.monitor == monitor) {
            self.dress = p.dress;
        }
    }
}

/// A word this noobify doesn't know (a later one's) is what it starts as, and the settings
/// beside it are left as they are.
fn known<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(from: D) -> Result<T, D::Error> {
    let v = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

fn percent<'de, D: Deserializer<'de>>(from: D) -> Result<u8, D::Error> {
    let v = serde_json::Value::deserialize(from)?;
    Ok(v.as_f64().map_or(Dress::default().opacity, |n| n.clamp(f64::from(*OPACITY.start()), f64::from(*OPACITY.end())) as u8))
}

/// Every place that reads, no more of them than are kept.
fn whole<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Place>, D::Error> {
    let v = serde_json::Value::deserialize(from)?;
    Ok(v.as_array().map(|all| all.iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).take(PLACES).collect()).unwrap_or_default())
}

/// The settings' `overlay`, whatever is there.
pub fn lenient<'de, D: Deserializer<'de>>(from: D) -> Result<Kept, D::Error> {
    known(from)
}

/// The look a saved theme can carry with it. Only this: where the overlay is, its shortcuts
/// and whether clicks go through it are the listener's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub layout: Layout,
    pub surface: Surface,
}

impl Preset {
    pub fn of(kept: &Kept) -> Self {
        Preset { layout: kept.dress.layout, surface: kept.dress.surface }
    }

    pub fn put(self, kept: &mut Kept) {
        (kept.dress.layout, kept.dress.surface) = (self.layout, self.surface);
        // (And where it is now, or it would be gone at the next start.)
        if let Some(here) = kept.places.first_mut() {
            here.dress = kept.dress;
        }
    }
}

// ---- What can be read on it

/// The contrast its words are held to: a little over what is asked of text, for what rounding
/// and the letters' soft edges take.
pub const WANT: f32 = TEXT_CONTRAST + 0.6;

/// How much of the shade round each letter (see `draw::SHADE`) there is right beside it, at
/// the least.
pub const NEAR: f32 = 0.67;
/// How solid the soft scrim behind the words is at its middle, on a surface that doesn't do for
/// them by itself. (With no surface there is none: it would be a box of its own. They are read
/// without it: it is not reckoned with.)
const SCRIM: f32 = 0.14;
/// How much of the words' own ink the quieter ones have, on a surface and on none.
const QUIET: [f32; 2] = [0.86, 0.92];
/// The contrast of what is no word.
const MARK: f32 = 3.1;

/// The colors of what is written, and what they need under them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inks {
    pub text: Color32,
    pub quiet: Color32,
    pub accent: Color32,
    /// The accent where it is no word but a bar, a button or a sign: nearer to its own color.
    pub mark: Color32,
    /// What the shades are of.
    pub under: Color32,
    /// Whether they need a shade round each letter.
    pub shade: bool,
    /// How solid the feathered scrim of `under` behind a block of words is at its middle, or 0.
    pub scrim: f32,
}

/// `c` without what shows through it.
pub fn solid(c: Color32) -> Color32 {
    Color32::from_rgb(c.r(), c.g(), c.b())
}

/// What `fill` comes out as over the brightest and the darkest there can be behind it.
pub fn extremes(fill: Color32) -> [Color32; 2] {
    [theme::over(fill, Color32::WHITE), theme::over(fill, Color32::BLACK)]
}

/// What is written straight on whatever is behind the window: the lighter of the theme's words
/// and background, and the darker one to shade it with. (Light letters with a dark shade are
/// read on anything; dark ones would need a glow.)
pub fn afloat(p: &Palette) -> [Color32; 2] {
    let (text, bg) = (solid(p.text), solid(p.bg));
    let light = |c: Color32| theme::contrast(c, Color32::BLACK);
    let [ink, under] = if light(text) >= light(bg) { [text, bg] } else { [bg, text] };
    // (Two that are near each other, a listener's own gray among them, are no pair.)
    if theme::contrast(ink, under) < 9.0 { [Color32::WHITE, Color32::BLACK] } else { [ink, under.lerp_to_gamma(Color32::BLACK, 0.6)] }
}

/// The inks on a surface that comes out as `grounds`: the theme's own where they read there,
/// or a little nearer to the theme's words; else with a shade round each letter, and a soft
/// scrim behind them all. `afloat`: there is no surface to speak of.
pub fn inks(p: &Palette, grounds: &[Color32], bare: bool) -> Inks {
    let [text, under] = if bare { afloat(p) } else { [solid(p.text), solid(p.bg)] };
    let reads = |ink: Color32, under: Color32, cover: f32| grounds.iter().all(|g| theme::contrast(ink, theme::over(under.gamma_multiply(cover), *g)) >= WANT);
    let toward = |ink: Color32, to: Color32| (0..=20).map(move |i| ink.lerp_to_gamma(to, i as f32 / 20.0));
    let quiet = text.lerp_to_gamma(under, 1.0 - QUIET[usize::from(bare)]);
    let lifted = |ink: Color32, under: Color32, cover: f32| toward(ink, text).find(|c| reads(*c, under, cover));
    let marked = |under: Color32, cover: f32| {
        let seen = |ink: Color32| grounds.iter().all(|g| theme::contrast(ink, theme::over(under.gamma_multiply(cover), *g)) >= MARK);
        toward(solid(p.accent), text).find(|c| seen(*c)).unwrap_or(text)
    };
    let all = |under: Color32, scrim: f32, cover: f32| Some(Inks { text: Some(text).filter(|t| reads(*t, under, cover))?, quiet: lifted(quiet, under, cover)?, accent: lifted(solid(p.accent), under, cover)?, mark: marked(under, cover), under, shade: cover > 0.0, scrim });
    if let Some(own) = all(under, 0.0, 0.0).filter(|_| !bare) {
        return own;
    }
    let scrim = if bare { 0.0 } else { SCRIM };
    if let Some(found) = all(under, scrim, NEAR) {
        return found;
    }
    let (most, under) = if theme::contrast(Color32::WHITE, under) >= theme::contrast(Color32::BLACK, under) { (Color32::WHITE, Color32::BLACK) } else { (Color32::BLACK, Color32::WHITE) };
    let far = |ink: Color32| toward(ink, text).chain(toward(text, most)).find(|c| reads(*c, under, NEAR)).unwrap_or(most);
    Inks { text: far(text), quiet: far(quiet), accent: far(solid(p.accent)), mark: marked(under, NEAR), under, shade: true, scrim }
}

// ---- How often it is drawn

/// How often it is drawn with nothing on it moving, and with something.
pub const IDLE_HZ: f32 = 4.0;
pub const LIVE_HZ: f32 = 60.0;

/// What on it is moving.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Moving {
    /// The visualizer, with sound to show.
    pub viz: bool,
    /// Buttons coming or going, a title passing, something being dragged.
    pub touch: bool,
    /// A line lit word by word.
    pub words: bool,
}

/// How often it is drawn: every quarter of a second at rest, sixty times a second while
/// something moves, and softly from one to the other.
#[derive(Clone, Copy, Default, Debug)]
pub struct Pace {
    heat: f32,
}

impl Pace {
    /// `dt` seconds on: how long until it is drawn again.
    pub fn step(&mut self, moving: Moving, dt: f32) -> std::time::Duration {
        let on = moving != Moving::default();
        let secs = if on { 0.15 } else { 0.5 };
        let by = dt.clamp(0.0, 0.25) / secs;
        self.heat = if on { (self.heat + by).min(1.0) } else { (self.heat - by).max(0.0) };
        std::time::Duration::from_secs_f32(1.0 / self.hz())
    }

    pub fn hz(self) -> f32 {
        let k = self.heat * self.heat * (3.0 - 2.0 * self.heat);
        IDLE_HZ + (LIVE_HZ - IDLE_HZ) * k
    }
}
