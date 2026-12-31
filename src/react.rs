//! How the listener's own backdrop moves with the music: a still picture breathes with the
//! kick, drifts, and lets the accent glow in at the window's edges; a loop plays quicker as
//! the song swells, or keeps time with its beat.
//!
//! The window hears the music (`hear`, once a frame) and draws the first three; the loop's
//! own thread asks how fast to play (`rate`), so neither waits for the other.

use crate::Locked;
use eframe::egui::{Rect, pos2, vec2};
use std::sync::Mutex;
use std::time::Instant;

/// Which of them are on. Read leniently, as the framing is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Reactions {
    /// Kick Breath: how much closer a kick brings the picture, in percent (0: not at all).
    pub kick: u8,
    /// Edge wash: the accent at the window's edges, with the bass.
    pub wash: bool,
    /// Gentle drift: a slow float across the picture.
    pub drift: bool,
    /// A loop's speed goes with how hard the song plays.
    pub energy: bool,
    pub beats: Beats,
}

pub const KICK_MOST: u8 = 3;

/// How many beats a short loop is kept to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Beats {
    #[default]
    Off,
    /// Whichever is nearest to how it was made.
    Auto,
    One,
    Two,
    Four,
    Eight,
}

impl Beats {
    pub const ALL: [Beats; 6] = [Beats::Off, Beats::Auto, Beats::One, Beats::Two, Beats::Four, Beats::Eight];
    pub const NAMES: [&'static str; 6] = ["Off", "Auto", "1", "2", "4", "8"];

    fn key(self) -> &'static str {
        ["off", "auto", "1", "2", "4", "8"][self as usize]
    }

    fn count(self) -> Option<f64> {
        [None, None, Some(1.0), Some(2.0), Some(4.0), Some(8.0)][self as usize]
    }
}

impl Reactions {
    /// Whether any of them listens to the music, for a loop (`moves`) or a still.
    pub fn listens(&self, moves: bool) -> bool {
        self.kick > 0 || self.wash || moves && (self.energy || self.beats != Beats::Off)
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({ "kick": self.kick, "wash": self.wash, "drift": self.drift, "energy": self.energy, "beats": self.beats.key() })
    }

    pub fn read(v: Option<&serde_json::Value>) -> Self {
        let on = |key: &str| v.and_then(|v| v.get(key)).and_then(|b| b.as_bool()).unwrap_or(false);
        let beats = v.and_then(|v| v.get("beats")).and_then(|b| b.as_str()).and_then(|b| Beats::ALL.into_iter().find(|k| k.key() == b)).unwrap_or_default();
        let kick = v.and_then(|v| v.get("kick")).and_then(|k| k.as_u64()).map_or(0, |k| k.min(KICK_MOST as u64) as u8);
        Self { kick, wash: on("wash"), drift: on("drift"), energy: on("energy"), beats }
    }
}

/// `v`, or nothing at all for what is no number: one of those heard would stay for good in
/// everything smoothed from it.
pub fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

// ---- A still's

/// How the picture is moved now, kept from frame to frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Body {
    /// The kick's spring: how far out it is (1 as far as a full kick brings it) and its speed.
    out: f32,
    speed: f32,
    kick: f32,
    /// Where the drift is.
    at: f32,
    /// How far the drift is in.
    near: f32,
}

/// The spring: how quickly it swings and how soon it settles (under 1 it passes its rest
/// a little, as something springy does).
const SWING: f32 = 24.0;
const DAMPING: f32 = 0.5;
/// How much closer the drift needs the picture, for room to float in.
const DRIFT: f32 = 0.05;

impl Body {
    /// `dt` seconds on, with the music's `beat` (1 as a kick lands, then falling).
    pub fn step(&mut self, dt: f32, beat: f32, on: &Reactions) {
        let (dt, beat) = (finite(dt), finite(beat));
        let kicked = beat > 0.6 && beat > self.kick + 0.2;
        self.kick = beat;
        if kicked && on.kick > 0 {
            // (What brings it to just about 1 from rest.)
            self.speed += SWING * 1.85;
        }
        // (In small steps: a slow frame would send it off.)
        let steps = (dt / 0.004).ceil().clamp(1.0, 50.0);
        let h = dt.min(0.2) / steps;
        for _ in 0..steps as usize {
            self.speed += (-SWING * SWING * self.out - 2.0 * DAMPING * SWING * self.speed) * h;
            self.out += self.speed * h;
        }
        if self.out.abs() < 1e-3 && self.speed.abs() < 1e-2 {
            (self.out, self.speed) = (0.0, 0.0);
        }
        self.near = (self.near + if on.drift { dt / 1.5 } else { -dt / 1.5 }).clamp(0.0, 1.0);
        if self.near > 0.0 {
            self.at += dt;
        }
    }

    /// Whether it is still on its way somewhere.
    pub fn moving(&self) -> bool {
        self.out != 0.0 || self.near > 0.0
    }

    /// The part of the picture drawn, `uv` being what is drawn at rest: closer by what the
    /// kick and the drift ask, and always within `uv`, so no edge of it is ever bare.
    pub fn moved(&self, uv: Rect, on: &Reactions) -> Rect {
        let near = self.near * self.near * (3.0 - 2.0 * self.near);
        let zoom = (1.0 + self.out.clamp(0.0, 1.0) * on.kick.min(KICK_MOST) as f32 / 100.0) * (1.0 + DRIFT * near);
        if zoom <= 1.0 {
            return uv;
        }
        let part = uv.size() / zoom;
        let spare = (uv.size() - part) / 2.0;
        // (Two slow waves that meet again only after an hour or so.)
        let float = vec2((self.at * 0.11).sin(), (self.at * 0.083).sin()) * near * (DRIFT / (1.0 + DRIFT)) / (1.0 - 1.0 / zoom).max(1e-6);
        let at = uv.center() + spare * float.clamp(vec2(-1.0, -1.0), vec2(1.0, 1.0));
        let r = Rect::from_center_size(at, part);
        Rect::from_min_max(pos2(r.min.x.max(uv.min.x), r.min.y.max(uv.min.y)), pos2(r.max.x.min(uv.max.x), r.max.y.min(uv.max.y)))
    }
}

// ---- A loop's

/// The music as a loop goes by it: how hard it plays, and its beat.
#[derive(Clone, Debug)]
struct Conductor {
    energy: f32,
    kick: f32,
    /// When the last kicks landed, in seconds.
    kicks: Vec<f64>,
    /// Seconds to a beat, how sure that is (0 to 1), and whether it is gone by.
    period: f64,
    sure: f32,
    held: bool,
    heard: f64,
}

/// The slowest and the quickest a loop plays with the song's energy.
pub const RATES: std::ops::RangeInclusive<f64> = 0.75..=1.35;
/// How far from its own speed a loop may be played to keep time.
const KEEPS: std::ops::RangeInclusive<f64> = 0.5..=2.0;
/// The loops that can keep time, in seconds.
pub const SHORT: std::ops::RangeInclusive<f64> = 1.0..=8.0;
/// How sure the beat must be to be gone by, and how unsure to be let go of.
const TAKEN: f32 = 0.6;
const DROPPED: f32 = 0.35;

impl Conductor {
    const NEW: Self = Self { energy: 0.42, kick: 0.0, kicks: Vec::new(), period: 0.5, sure: 0.0, held: false, heard: f64::MIN };

    fn hear(&mut self, now: f64, dt: f32, beat: f32, loud: f32) {
        let (dt, beat, loud) = (finite(dt), finite(beat), finite(loud));
        self.heard = now;
        self.energy += (loud.clamp(0.0, 1.0) - self.energy) * (dt * 1.2).min(1.0);
        let kicked = beat > 0.6 && beat > self.kick + 0.2;
        self.kick = beat;
        if kicked {
            self.kicks.push(now);
            let over = self.kicks.len().saturating_sub(16);
            self.kicks.drain(..over);
            self.count();
        }
        if self.kicks.last().is_none_or(|k| now - k > 3.0) {
            self.sure = 0.0;
        }
        self.held = self.sure >= if self.held { DROPPED } else { TAKEN };
    }

    /// Works out the beat: every gap between kicks near each other votes for the tempo it
    /// would be, brought into 75 to 150 a minute.
    fn count(&mut self) {
        let mut votes: Vec<f64> = Vec::new();
        for (i, a) in self.kicks.iter().enumerate() {
            for b in self.kicks.iter().skip(i + 1).take(4) {
                let mut gap = b - a;
                if !(0.15..=4.0).contains(&gap) {
                    continue;
                }
                while gap > 0.8 {
                    gap /= 2.0;
                }
                while gap < 0.4 {
                    gap *= 2.0;
                }
                votes.push(gap);
            }
        }
        if votes.len() < 10 {
            self.sure = 0.0;
            return;
        }
        let near = |of: f64| votes.iter().filter(move |v| (**v / of - 1.0).abs() < 0.035);
        let Some(best) = votes.iter().copied().max_by_key(|v| near(*v).count()) else { return };
        let (n, sum) = near(best).fold((0, 0.0), |(n, sum), v| (n + 1, sum + v));
        self.period = sum / n as f64;
        self.sure = n as f32 / votes.len() as f32;
    }

    /// How fast a loop `lap` seconds long, `at` seconds into it, is to play.
    fn rate(&self, now: f64, lap: f64, at: f64, on: &Reactions) -> f64 {
        // (Motion reduced, nothing playing or no telling where it is: as it was made.)
        if crate::theme::still() || now - self.heard > 1.0 || !lap.is_finite() || !at.is_finite() {
            return 1.0;
        }
        if on.beats != Beats::Off && self.held && SHORT.contains(&lap) {
            let speed = |beats: f64| lap / (beats * self.period);
            let beats = on.beats.count().unwrap_or_else(|| [1.0, 2.0, 4.0, 8.0].into_iter().min_by(|a, b| speed(*a).ln().abs().total_cmp(&speed(*b).ln().abs())).unwrap_or(4.0));
            if KEEPS.contains(&speed(beats)) {
                // The loop's beat brought round to the song's, a little at a time.
                let song = (now - self.kicks.last().copied().unwrap_or(now)) / self.period;
                let off = (song - at / lap * beats).rem_euclid(1.0);
                let off = if off > 0.5 { off - 1.0 } else { off };
                return speed(beats) * (1.0 + (off * 0.4).clamp(-0.12, 0.12));
            }
        }
        if on.energy {
            return RATES.start() + (RATES.end() - RATES.start()) * self.energy as f64;
        }
        1.0
    }
}

static CONDUCTOR: Mutex<Conductor> = Mutex::new(Conductor::NEW);

fn clock() -> f64 {
    static FROM: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    FROM.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// The music this frame: its `beat` and how `loud` it is.
pub fn hear(dt: f32, beat: f32, loud: f32) {
    CONDUCTOR.locked().hear(clock(), dt, beat, loud);
}

/// How fast a loop is to play now (see `Conductor::rate`).
pub fn rate(lap: f64, at: f64, on: &Reactions) -> f64 {
    CONDUCTOR.locked().rate(clock(), lap, at, on)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn beat(n: usize, every: f32) -> f32 {
        (-(n as f32 * DT % every) * 7.0).exp()
    }

    /// The kick brings the picture 1 to 3 % closer and lets it back, and whatever the
    /// kick, the drift and the framing, what is drawn is within what is there.
    #[test]
    fn a_picture_breathes_within_its_edges() {
        for kick in 1..=KICK_MOST {
            for drift in [false, true] {
                let on = Reactions { kick, drift, ..Default::default() };
                let (mut body, mut most) = (Body::default(), 0.0f32);
                let uv = Rect::from_min_max(pos2(0.1, 0.0), pos2(0.9, 1.0));
                for n in 0..60 * 120 {
                    body.step(DT, beat(n, 0.47), &on);
                    let r = body.moved(uv, &on);
                    assert!(uv.contains_rect(r) && r.width() > 0.7, "{r:?}");
                    assert!((r.width() / r.height() - 0.8).abs() < 0.005, "squashed: {r:?}");
                    most = most.max(uv.width() / r.width() - 1.0);
                }
                let asked = (1.0 + kick as f32 / 100.0) * if drift { 1.0 + DRIFT } else { 1.0 } - 1.0;
                assert!(most <= asked + 1e-4 && most > asked * 0.8, "{kick} {drift}: {most} of {asked}");
            }
        }
    }

    #[test]
    fn a_picture_comes_to_rest_exactly_where_it_was() {
        let on = Reactions { kick: 3, ..Default::default() };
        let mut body = Body::default();
        (0..10).for_each(|n| body.step(DT, beat(n, 9.0), &on));
        assert!(body.moving());
        // (Frames as slow as they come don't send it off either.)
        (0..40).for_each(|_| body.step(0.2, 0.0, &on));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        assert!(!body.moving() && body.moved(uv, &on) == uv, "{body:?}");
    }

    fn conductor(every: f32, secs: f32, loud: f32) -> (Conductor, f64) {
        let mut c = Conductor::NEW;
        let n = (secs / DT) as usize;
        (0..n).for_each(|i| c.hear(i as f64 * DT as f64, DT, beat(i, every), loud));
        (c, n as f64 * DT as f64)
    }

    #[test]
    fn energy_moves_the_speed_within_its_bounds() {
        let on = Reactions { energy: true, ..Default::default() };
        let at = |loud: f32| {
            let (c, now) = conductor(100.0, 12.0, loud);
            c.rate(now, 20.0, 3.0, &on)
        };
        assert!((at(0.0) - 0.75).abs() < 0.01 && (at(1.0) - 1.35).abs() < 0.01 && at(9.0) <= 1.3501);
        assert!(at(0.3) < at(0.6));
        let (c, now) = conductor(100.0, 12.0, 1.0);
        assert_eq!(c.rate(now, 20.0, 3.0, &Reactions::default()), 1.0);
        assert_eq!(c.rate(now + 2.0, 20.0, 3.0, &on), 1.0, "the song stopped");
    }

    /// A 3.7 s loop to a 120 BPM song: played so that it comes round every eight beats,
    /// its beat on the song's within a few hundredths.
    #[test]
    fn a_short_loop_locks_to_the_beat() {
        let on = Reactions { beats: Beats::Auto, ..Default::default() };
        let (lap, mut at) = (3.7f64, 1.23f64);
        let mut c = Conductor::NEW;
        let mut off = 1.0;
        for i in 0..60 * 40 {
            let now = i as f64 * DT as f64;
            c.hear(now, DT, beat(i, 0.5), 0.5);
            at = (at + c.rate(now, lap, at, &on) * DT as f64) % lap;
            let d: f64 = (now / 0.5 - at / lap * 8.0).rem_euclid(1.0);
            off = d.min(1.0 - d);
        }
        assert!(c.held && (c.period - 0.5).abs() < 0.01, "{c:?}");
        assert!(off < 0.06, "{off} of a beat off");
        // As many beats as asked for, where that isn't absurd; else as it was made.
        let now = 40.0;
        let rate = |beats, lap| c.rate(now, lap, 0.0, &Reactions { beats, ..Default::default() });
        assert!((rate(Beats::Four, 2.0) - 1.0).abs() < 0.13 && (rate(Beats::Two, 1.5) - 1.5).abs() < 0.2);
        assert_eq!((rate(Beats::One, 6.0), rate(Beats::Auto, 0.4), rate(Beats::Auto, 30.0)), (1.0, 1.0, 1.0));
    }

    /// Kicks without a beat never take hold; one taken is kept through a stumble and let go
    /// of when it is lost.
    #[test]
    fn a_beat_that_is_not_sure_is_not_gone_by() {
        let mut c = Conductor::NEW;
        let mut now = 0.0;
        let mut kick = |c: &mut Conductor, gap: f64| {
            for i in 0..(gap * 60.0) as usize {
                c.hear(now + i as f64 / 60.0, DT, (-(i as f32) * DT * 7.0).exp(), 0.5);
            }
            now += gap;
        };
        for gap in [0.31, 0.77, 0.45, 1.13, 0.52, 0.93, 0.38, 0.69, 1.31, 0.41, 0.83, 0.6] {
            kick(&mut c, gap);
            assert!(!c.held, "{c:?}");
        }
        (0..18).for_each(|_| kick(&mut c, 0.5));
        assert!(c.held, "{c:?}");
        kick(&mut c, 0.66);
        assert!(c.held, "one stumble: {c:?}");
        kick(&mut c, 4.0);
        assert!(!c.held);
    }

    #[test]
    fn reactions_that_make_no_sense_are_none() {
        assert_eq!(Reactions::read(None), Reactions::default());
        for junk in ["7", "[]", r#"{"kick": "x", "wash": 3, "beats": 9}"#] {
            assert_eq!(Reactions::read(serde_json::from_str(junk).ok().as_ref()), Reactions::default(), "{junk}");
        }
        for beats in Beats::ALL {
            let on = Reactions { kick: 2, wash: true, drift: true, energy: true, beats };
            assert_eq!(Reactions::read(Some(&on.json())), on);
        }
        assert_eq!(Reactions::read(Some(&serde_json::json!({ "kick": 90 }))).kick, KICK_MOST);
    }

    /// What is no number is not heard: one would leave the speed none for good.
    #[test]
    fn no_number_stays_in_what_is_heard() {
        let on = Reactions { energy: true, kick: 3, drift: true, ..Default::default() };
        let (mut c, now) = conductor(100.0, 12.0, 0.5);
        let was = c.rate(now, 20.0, 3.0, &on);
        c.hear(now, f32::NAN, f32::NAN, f32::NAN);
        c.hear(now, DT, 0.0, f32::INFINITY);
        c.hear(now, DT, 0.0, 0.5);
        assert!((c.rate(now, 20.0, 3.0, &on) - was).abs() < 0.05, "{}", c.rate(now, 20.0, 3.0, &on));
        assert_eq!((c.rate(now, f64::NAN, 3.0, &on), c.rate(now, 20.0, f64::NAN, &on)), (1.0, 1.0));
        let mut body = Body::default();
        body.step(f32::NAN, f32::NAN, &on);
        body.step(DT, 1.0, &on);
        assert!(body.out.is_finite() && body.speed.is_finite() && body.at.is_finite() && body.near.is_finite(), "{body:?}");
    }

    /// With motion reduced a loop plays as it was made.
    #[test]
    fn with_motion_reduced_a_loop_keeps_its_own_speed() {
        let on = Reactions { energy: true, ..Default::default() };
        let (c, now) = conductor(100.0, 12.0, 1.0);
        crate::theme::tests::STILL_HERE.set(Some(false));
        assert!(c.rate(now, 20.0, 3.0, &on) > 1.3);
        crate::theme::tests::STILL_HERE.set(Some(true));
        assert_eq!(c.rate(now, 20.0, 3.0, &on), 1.0);
    }
}
