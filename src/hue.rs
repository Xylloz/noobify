//! The accents in motion (Settings, Color motion, and Party Mode): their hue goes round
//! while how light they look stays where it is.
//!
//! All of it is worked out in OKLCH, where a hue turned at one lightness looks as light as
//! before. That is close to what a contrast is counted by, and not the same: so a turned
//! colour that would come out darker than its own on a dark theme (or lighter on Light) is
//! moved on by as little as puts it back. No contrast the theme's accent has with anything
//! it is drawn on is then ever lost, at any angle (see `turned`).

use crate::Locked;
use crate::react::finite;
use eframe::egui::Color32;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// How the accents move.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Way {
    /// They don't.
    #[default]
    Static,
    /// They sway round their own hue as the song swells.
    Breathe,
    /// Round every hue, evenly.
    Cycle,
    /// A step on with each beat.
    Step,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Static, Way::Breathe, Way::Cycle, Way::Step];

    pub fn name(self) -> &'static str {
        ["Static", "Song Breathe", "Spectrum Cycle", "Beat Step"][self as usize]
    }

    pub fn key(self) -> &'static str {
        ["static", "breathe", "cycle", "step"][self as usize]
    }
}

/// The setting: how they move, how fast and how strongly.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ColorMotion {
    pub way: Way,
    /// Within `SPEEDS`, `USUAL` being as each way comes.
    pub speed: u8,
    pub vivid: bool,
}

pub const SPEEDS: std::ops::RangeInclusive<u8> = 10..=100;
const USUAL: u8 = 40;

impl Default for ColorMotion {
    fn default() -> Self {
        Self { way: Way::Static, speed: USUAL, vivid: false }
    }
}

impl ColorMotion {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl serde::Serialize for ColorMotion {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        serde_json::json!({ "way": self.way.key(), "speed": self.speed, "vivid": self.vivid }).serialize(s)
    }
}

/// Read leniently, as a theme's colours are: settings are never refused for it.
impl<'de> serde::Deserialize<'de> for ColorMotion {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = <serde_json::Value as serde::Deserialize>::deserialize(d)?;
        let way = read.get("way").and_then(|w| w.as_str()).and_then(|w| Way::ALL.into_iter().find(|k| k.key() == w)).unwrap_or_default();
        let speed = read.get("speed").and_then(|s| s.as_u64()).map_or(USUAL, |s| s.clamp(*SPEEDS.start() as u64, *SPEEDS.end() as u64) as u8);
        Ok(Self { way, speed, vivid: read.get("vivid").and_then(|v| v.as_bool()).unwrap_or(false) })
    }
}

// ---- OKLCH

fn linear(v: u8) -> f32 {
    let v = v as f32 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn encoded(v: f32) -> u8 {
    let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A colour's lightness (0 to 1), chroma, and hue in degrees.
pub fn to_oklch(c: Color32) -> [f32; 3] {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let light = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    [light, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

/// The red, green and blue light of an OKLCH colour, outside 0 to 1 where no screen has it.
fn light_of([l, c, h]: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = h.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let x = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let y = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let z = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z, -1.268_438 * x + 2.609_757_4 * y - 0.341_319_38 * z, -0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z]
}

/// The colour at that lightness and hue with as much of that chroma as a screen has there.
pub fn from_oklch([l, c, h]: [f32; 3]) -> Color32 {
    let shows = |c: f32| light_of([l, c, h]).iter().all(|v| (-1e-4..=1.0001).contains(v));
    let (mut held, mut past) = (0.0, c.max(0.0));
    if shows(past) {
        held = past;
    } else {
        for _ in 0..14 {
            let mid = (held + past) / 2.0;
            if shows(mid) { held = mid } else { past = mid }
        }
    }
    let [r, g, b] = light_of([l, held, h]).map(encoded);
    Color32::from_rgb(r, g, b)
}

/// The most chroma a turned colour has: past it the hues a screen shows strongly (blue,
/// red) would swell and the ones it can't would not.
const CHROMA_MOST: f32 = 0.19;
/// The least one going round the whole circle has: a grey has no hue to turn.
const CHROMA_LEAST: f32 = 0.09;

/// `c` with its hue `by` degrees on and `k` of its chroma, as light as it was; never closer
/// to what it is drawn on than `c` is, on a dark theme (`light` false) or a light one.
pub fn turned(c: Color32, by: f32, k: f32, around: bool, light: bool) -> Color32 {
    if !by.is_finite() || !k.is_finite() {
        return c;
    }
    let [l, chroma, h] = to_oklch(c);
    let least = if around { CHROMA_LEAST } else { 0.0 };
    let chroma = (chroma * k).max(least).min(CHROMA_MOST.max(chroma));
    let was = crate::theme::luminance(c);
    let holds = |t: Color32| if light { crate::theme::luminance(t) <= was } else { crate::theme::luminance(t) >= was };
    let step = if light { -0.002 } else { 0.002 };
    (0..=250).map(|n| from_oklch([(l + step * n as f32).clamp(0.0, 1.0), chroma, h + by])).find(|t| holds(*t)).unwrap_or(c)
}

// ---- As it goes

/// How far the accents are turned now, in degrees, and how much of their chroma they have.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Turn {
    by: f32,
    chroma: f32,
    around: bool,
}

impl Turn {
    pub const NONE: Self = Self { by: 0.0, chroma: 1.0, around: false };

    pub fn of(&self, c: Color32, light: bool) -> Color32 {
        if *self == Self::NONE { c } else { turned(c, self.by, self.chroma, self.around, light) }
    }
}

/// What moves them: kept from frame to frame.
#[derive(Clone, Copy, Debug)]
struct Going {
    /// Where the hue is, and where the beats have asked it to be.
    at: f32,
    to: f32,
    /// How strongly the music swells, smoothed (0 to 1).
    swell: f32,
    /// The kick last seen, so each is counted once.
    kick: f32,
    /// How far in the motion is: it eases in from the theme's own colours and back out.
    near: f32,
    last: Turn,
}

impl Going {
    const START: Self = Self { at: 0.0, to: 0.0, swell: 0.0, kick: 0.0, near: 0.0, last: Turn::NONE };

    /// `dt` seconds on, with the music's `beat` (1 as a kick lands, then falling) and `bass`.
    fn step(&mut self, dt: f32, beat: f32, bass: f32, motion: ColorMotion, party: bool) -> Turn {
        let (dt, beat, bass) = (finite(dt), finite(beat), finite(bass));
        let on = party || motion.way != Way::Static;
        self.near = (self.near + if on { dt / 0.5 } else { -dt / 0.5 }).clamp(0.0, 1.0);
        self.swell += (bass - self.swell) * (dt * 2.5).min(1.0);
        let kicked = beat > 0.6 && beat > self.kick + 0.2;
        self.kick = beat;
        if self.near <= 0.0 {
            (self.at, self.to) = (0.0, 0.0);
            return Turn::NONE;
        }
        let speed = motion.speed as f32 / USUAL as f32;
        let vivid = motion.vivid;
        let turn = if party {
            // (Round the circle in some six seconds, and a surge on every kick.)
            self.to += 60.0 * dt + if kicked { 38.0 } else { 0.0 };
            self.at += (self.to - self.at) * (1.0 - (-dt * 9.0).exp());
            Turn { by: self.at, chroma: 1.15, around: true }
        } else {
            match motion.way {
                Way::Breathe => {
                    self.at += dt * speed * 0.9;
                    let far = if vivid { 46.0 } else { 20.0 };
                    let by = self.at.sin() * far * (0.35 + 0.65 * self.swell);
                    Turn { by, chroma: 1.0 + if vivid { 0.25 } else { 0.1 } * self.swell, around: false }
                }
                Way::Cycle => {
                    self.at += dt * speed * 14.0;
                    Turn { by: self.at, chroma: if vivid { 1.15 } else { 0.72 }, around: true }
                }
                Way::Step => {
                    if kicked {
                        self.to += speed * if vivid { 42.0 } else { 18.0 };
                    }
                    self.at += (self.to - self.at) * (1.0 - (-dt * 10.0).exp());
                    Turn { by: self.at, chroma: if vivid { 1.1 } else { 0.85 }, around: true }
                }
                // (Going out: from where it was left.)
                Way::Static => self.last,
            }
        };
        if self.at.abs() > 3600.0 && turn.around {
            (self.at, self.to) = (self.at % 360.0, self.to - (self.at - self.at % 360.0));
        }
        if on {
            self.last = turn;
        }
        if self.near >= 1.0 {
            return turn;
        }
        // (The short way round, from the theme's own hue.)
        let by = (turn.by + 180.0).rem_euclid(360.0) - 180.0;
        Turn { by: by * self.near, chroma: 1.0 + (turn.chroma - 1.0) * self.near, around: turn.around }
    }
}

static MOTION: RwLock<ColorMotion> = RwLock::new(ColorMotion { way: Way::Static, speed: USUAL, vivid: false });
static PARTY: AtomicBool = AtomicBool::new(false);
static GOING: std::sync::Mutex<(Going, Option<std::time::Instant>)> = std::sync::Mutex::new((Going::START, None));
/// The music as the visualiser last heard it: the beat and the bass.
static HEARD: RwLock<(f32, f32)> = RwLock::new((0.0, 0.0));

pub fn set(motion: ColorMotion) {
    *MOTION.write().unwrap() = motion;
}

pub fn party() -> bool {
    PARTY.load(Ordering::Relaxed)
}

pub fn set_party(on: bool) {
    PARTY.store(on, Ordering::Relaxed);
}

/// Until when a party's chat has the accents go round (see `party_chat`): for a moment, as
/// Party Mode has them, and nothing of it kept.
static PULSE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Party Mode for `long`; `None`: no more of it. (One that is on anyway stays on.)
pub fn pulse(long: Option<std::time::Duration>) {
    *PULSE.locked() = long.map(|l| std::time::Instant::now() + l);
}

/// Whether they go round now: Party Mode, or a moment of it.
fn partying() -> bool {
    party() || PULSE.locked().is_some_and(|until| std::time::Instant::now() < until)
}

pub fn hear(beat: f32, bass: f32) {
    *HEARD.write().unwrap() = (beat, bass);
}

/// Whether the accents are to move: asked for, and motion not reduced.
pub fn wanted() -> bool {
    may_move(partying(), MOTION.read().unwrap().way)
}

fn may_move(party: bool, way: Way) -> bool {
    !crate::theme::still() && (party || way != Way::Static)
}

/// Whether they move to the music, so it is to be listened to.
pub fn listens() -> bool {
    wanted() && (partying() || MOTION.read().unwrap().way != Way::Cycle)
}

/// How they are turned at this frame. None at all, at once, with motion reduced.
pub fn step() -> Turn {
    step_of(&mut GOING.locked())
}

/// `--hue-still 140`: the accents that far round and staying there, for pictures of several
/// windows that show the same moment.
#[cfg(feature = "dev")]
fn held() -> Option<f32> {
    static AT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *AT.get_or_init(|| crate::args::all().skip_while(|a| a != "--hue-still").nth(1).and_then(|n| n.parse().ok()))
}

fn step_of(going: &mut (Going, Option<std::time::Instant>)) -> Turn {
    if crate::theme::still() {
        *going = (Going::START, None);
        return Turn::NONE;
    }
    #[cfg(feature = "dev")]
    if let Some(by) = held().filter(|_| partying() || MOTION.read().unwrap().way != Way::Static) {
        return Turn { by, chroma: 1.15, around: true };
    }
    let now = std::time::Instant::now();
    // (After a while unseen it goes on from where it was, not from where it would be.)
    let dt = going.1.replace(now).map_or(0.0, |was| now.duration_since(was).as_secs_f32()).min(0.1);
    let (beat, bass) = *HEARD.read().unwrap();
    going.0.step(dt, beat, bass, *MOTION.read().unwrap(), partying())
}

/// The logo clicked `CLICKS` times running turns Party Mode on or off.
pub const CLICKS: usize = 5;
/// The most between the first of them and the last.
const RUN: std::time::Duration = std::time::Duration::from_millis(1800);

/// The clicks on the logo lately.
#[derive(Default)]
pub struct Clicks(Vec<std::time::Instant>);

impl Clicks {
    /// One more, `now`: whether that makes a run of them.
    pub fn click(&mut self, now: std::time::Instant) -> bool {
        self.0.retain(|t| now.saturating_duration_since(*t) <= RUN);
        self.0.push(now);
        let run = self.0.len() >= CLICKS;
        if run {
            self.0.clear();
        }
        run
    }
}

#[cfg(test)]
#[path = "hue_tests.rs"]
mod tests;
