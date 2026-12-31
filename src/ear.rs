//! What the visualisers hear: one analysis of the sound for all of them, worked out once
//! a frame from both sides of what noobify plays (see `viz::Tap`).
//!
//! The spectrum is shared out into 24 bands as wide as the ear's own (Glasberg and
//! Moore's equivalent rectangular bandwidths), its natural fall towards the treble
//! levelled out, and measured against a ceiling that follows the song slowly, so a quiet
//! piano fills the picture as a loud master does. What strikes (a drum, a pluck: the
//! spectrum rising at once across the bands) is told apart from what is held (a pad, a
//! voice). Every easing goes by the clock, not by frames, so a picture moves the same at
//! 60 frames a second and at 144. Nothing is allocated once it is made.
//!
//! The shape of it (levelling, a slow ceiling, rising at once and falling slowly) is
//! well-trodden: cava (MIT) does the first two; the code here is noobify's own.

use crate::viz::{TAP, fft};
use crate::Locked;

pub const BANDS: usize = 24;
/// Samples analysed at a time: 43 ms at 48 kHz, half as long as the bars' own, so what
/// strikes is seen sooner.
const WINDOW: usize = 2048;
/// The lowest and highest notes heard (Hz).
const LOWEST: f32 = 28.0;
const HIGHEST: f32 = 16_000.0;
/// The last moments of the sound itself, for what draws it as it is.
pub const TRACE: usize = 2048;
/// How many of both sides' bands make the song's ceiling.
const LOUDEST: usize = 10;
/// From here on what is heard is bent, not cut off, under the top of its picture.
const SHOULDER: f32 = 0.75;
/// Quieter than this (about -55 dB) is silence.
const SILENT: f32 = 0.0018;
/// What is struck is measured against what was heard this long before (seconds).
const BEFORE: f32 = 0.02;
const PAST: usize = 16;

/// What is heard now. Everything runs from 0 to 1 unless it says otherwise.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    /// Each side's bands, bass first.
    pub left: [f32; BANDS],
    pub right: [f32; BANDS],
    /// How hard something struck just now, fading in a fifth of a second: anything, the
    /// low end of it (a kick) and the high end (a hat).
    pub hit: f32,
    pub low_hit: f32,
    pub high_hit: f32,
    /// A drum at the very bottom, as hard as it strikes and as heavy as it lies there: a
    /// voice or a plucked string strikes low too, and is none.
    pub kick: f32,
    /// How heavy the very bottom lies there, kick after kick: what makes a drop one.
    pub heavy: f32,
    /// The weight of the bass, and how full the sound is as a whole, both slow.
    pub bass: f32,
    pub body: f32,
    /// Where the sound's weight lies: 0 dark, 1 bright.
    pub bright: f32,
    /// How wide the stereo picture is: 0 one sound in the middle, 1 as much beside it.
    pub width: f32,
    /// How much there is to hear at all: 0 in silence.
    pub alive: f32,
    /// The length of the strongest note's wave, in samples.
    pub period: f32,
    /// How loud the sound itself is against the song's own ceiling (its peaks near 1).
    pub gain: f32,
}

impl Heard {
    pub const SILENCE: Self = Self { left: [0.0; BANDS], right: [0.0; BANDS], hit: 0.0, low_hit: 0.0, high_hit: 0.0, kick: 0.0, heavy: 0.0, bass: 0.0, body: 0.0, bright: 0.4, width: 0.0, alive: 0.0, period: 200.0, gain: 0.0 };

    /// Band `at` (between bands too) of the left or right side, smoothly from band to band.
    pub fn band(&self, right: bool, at: f32) -> f32 {
        let side = if right { &self.right } else { &self.left };
        between(side, at)
    }
}

/// `values` read between two of them, rounding the corners (Catmull and Rom's curve).
pub fn between(values: &[f32], at: f32) -> f32 {
    let last = values.len() - 1;
    let at = at.clamp(0.0, last as f32);
    let (i, f) = (at as usize, at.fract());
    let v = |k: isize| values[(i as isize + k).clamp(0, last as isize) as usize];
    let (a, b, c, d) = (v(-1), v(0), v(1), v(2));
    (b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))).max(0.0)
}

/// How long a frame moves things on: `dt` seconds, never back, never far, a broken one not.
pub fn moment(dt: f32) -> f32 {
    if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 }
}

/// `v` from 0 to 1, a broken one as 0.
pub fn level(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

/// 0 below `a`, 1 above `b`, and gently between.
pub fn soft(a: f32, b: f32, v: f32) -> f32 {
    let k = ((v - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// `at`, `dt` seconds on its way to `to`: the time it takes rising and falling are its own.
pub fn follow(at: &mut f32, to: f32, dt: f32, rise: f32, fall: f32) {
    if !to.is_finite() || !dt.is_finite() || dt <= 0.0 {
        if !at.is_finite() {
            *at = if to.is_finite() { to } else { 0.0 };
        }
        return;
    }
    if !at.is_finite() {
        *at = to;
        return;
    }
    let secs = if to > *at { rise } else { fall };
    *at += (to - *at) * (1.0 - (-dt / secs).exp());
}

/// One band: the first of the spectrum's bins it takes from, how much of each, and what
/// levels it against the bass.
#[derive(Clone)]
struct Band {
    from: usize,
    shares: Vec<f32>,
}

#[derive(Clone)]
pub struct Ear {
    rate: f32,
    bands: Vec<Band>,
    hann: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// The song's own ceiling, and how long it has been silent.
    ceiling: f32,
    loudest: f32,
    silent: f32,
    /// The bands of the last moments (both sides as one) and how long ago each was.
    past: [([f32; BANDS], f32); PAST],
    next: usize,
    /// What strikes as a rule lately: low, high and at the very bottom; how hard it last
    /// struck down there, and how heavy it lies.
    usual: [f32; 3],
    thud: f32,
    heavy: f32,
    heard: Heard,
}

/// Where `hz` lies on the ear's own scale (Glasberg and Moore, 1990), and back.
fn erbs(hz: f32) -> f32 {
    21.4 * (1.0 + 0.00437 * hz).log10()
}
fn hertz(erbs: f32) -> f32 {
    (10f32.powf(erbs / 21.4) - 1.0) / 0.00437
}

fn bands_for(rate: f32) -> Vec<Band> {
    let (low, high) = (erbs(LOWEST), erbs(HIGHEST.min(rate * 0.48)));
    let bin = rate / WINDOW as f32;
    (0..BANDS)
        .map(|b| {
            let at = |k: f32| hertz(low + (high - low) * k / BANDS as f32);
            // Each band fades into the ones beside it, and is no narrower than a bin can tell.
            let middle = at(b as f32 + 0.5);
            let below = (middle - at(b as f32 - 0.5)).max(bin * 1.01);
            let above = (at(b as f32 + 1.5) - middle).max(bin * 1.01);
            let from = (((middle - below) / bin).ceil() as usize).max(1);
            let to = (((middle + above) / bin).floor() as usize).min(WINDOW / 2 - 1).max(from);
            let mut shares: Vec<f32> = (from..=to)
                .map(|k| {
                    let off = k as f32 * bin - middle;
                    (1.0 - if off < 0.0 { -off / below } else { off / above }).max(0.0)
                })
                .collect();
            // (The louder the bins of a band, the less they are thinned by the rest: the
            // sum is squared. Levelled by about 2.5 dB an octave.)
            let sum: f32 = shares.iter().sum::<f32>().max(1e-6);
            let level = (middle / 250.0).powf(0.42) / sum.sqrt();
            shares.iter_mut().for_each(|s| *s = *s * level * level);
            Band { from, shares }
        })
        .collect()
}

/// As it is up to `SHOULDER`, and from there on ever closer to 1, never quite there: what is
/// louder than loud still stands over it. (A broken number is nothing.)
pub fn knee(v: f32) -> f32 {
    let v = if v.is_nan() { 0.0 } else { v.max(0.0) };
    if v < SHOULDER { v } else { SHOULDER + (1.0 - SHOULDER) * ((v - SHOULDER) / (1.0 - SHOULDER)).tanh() }
}

impl Default for Ear {
    fn default() -> Self {
        Self {
            rate: 0.0,
            bands: Vec::new(),
            hann: (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect(),
            left: vec![0.0; TRACE],
            right: vec![0.0; TRACE],
            re: vec![0.0; WINDOW],
            im: vec![0.0; WINDOW],
            ceiling: 0.0,
            loudest: 0.0,
            silent: f32::MAX,
            past: [([0.0; BANDS], f32::MAX); PAST],
            next: 0,
            usual: [0.0; 3],
            thud: 0.0,
            heavy: 0.0,
            heard: Heard::SILENCE,
        }
    }
}

impl Ear {
    /// Listens to what is sounding now, `dt` seconds after it last did.
    pub fn listen(&mut self, dt: f32) -> Heard {
        let rate = TAP.locked().latest(&mut self.left, &mut self.right);
        self.work(rate, dt)
    }

    /// Hears made-up music instead (`bars` from bass to treble, the kick `beat`), `now`
    /// seconds in: a silent showcase, the settings' preview.
    pub fn imagine(&mut self, bars: &[f32], beat: f32, now: f64, dt: f32) -> Heard {
        let (dt, beat) = (moment(dt), level(beat));
        self.rate = 0.0; // (the bands are worked out again for the next real sound)
        let side = |lean: f32| -> [f32; BANDS] {
            std::array::from_fn(|b| {
                let at = b as f32 / BANDS as f32 * bars.len() as f32 * 0.85;
                let sway = 1.0 + lean * 0.22 * (now as f32 * 0.7 + b as f32 * 0.5).sin();
                if bars.is_empty() { 0.0 } else { (between(bars, at) * sway).clamp(0.0, 1.0) }
            })
        };
        let (left, right) = (side(1.0), side(-1.0));
        let loud = (left.iter().sum::<f32>() / BANDS as f32).min(1.0);
        for i in 0..TRACE {
            let t = now as f32 % 60.0 + i as f32 / 48_000.0;
            let tone = |hz: f32, b: usize, lag: f32| ((t * hz + lag).fract() * std::f32::consts::TAU).sin() * left[b];
            self.left[i] = (tone(110.0, 3, 0.0) + 0.5 * tone(220.0, 7, 0.1) + 0.3 * tone(440.0, 11, 0.0)) * 0.5;
            self.right[i] = (tone(110.0, 3, 0.06) + 0.5 * tone(220.0, 7, 0.3) + 0.3 * tone(440.0, 11, 0.2)) * 0.5;
        }
        self.heard.gain = 1.0;
        follow(&mut self.heard.period, 48_000.0 / 110.0, dt, 0.18, 0.18);
        follow(&mut self.heard.width, 0.4, dt, 0.35, 0.35);
        let heard = self.ease(left, right, loud * 0.2, dt);
        Heard { hit: beat.max(heard.hit), low_hit: beat, kick: beat, heavy: beat.max(heard.heavy), ..heard }
    }

    /// How many samples the sound has a second (0: none was heard, or it is made up).
    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// The sound itself, the oldest first: its left and right.
    pub fn trace(&self) -> (&[f32], &[f32]) {
        (&self.left, &self.right)
    }

    /// What is heard in `left` and `right`, at `rate` (None: nothing sounds).
    fn work(&mut self, rate: Option<f32>, dt: f32) -> Heard {
        let dt = moment(dt);
        let Some(rate) = rate else {
            self.left.fill(0.0);
            self.right.fill(0.0);
            return self.ease([0.0; BANDS], [0.0; BANDS], 0.0, dt);
        };
        if rate != self.rate {
            (self.rate, self.bands) = (rate, bands_for(rate));
        }
        let from = TRACE - WINDOW;
        let (mut middle, mut side, mut top) = (0.0, 0.0, 0.0f32);
        for i in 0..WINDOW {
            let (l, r) = (self.left[from + i], self.right[from + i]);
            middle += (l + r) * (l + r);
            side += (l - r) * (l - r);
            top = top.max(l.abs()).max(r.abs());
            // Both sides in one go: one as the real part, the other as the imaginary.
            (self.re[i], self.im[i]) = (l * self.hann[i], r * self.hann[i]);
        }
        let loud = ((middle + side) / (4.0 * WINDOW as f32)).sqrt();
        fft(&mut self.re, &mut self.im);
        let (re, im) = (&self.re, &self.im);
        // Each side's strength at bin `k` (squared), taken apart again.
        let power = |k: usize| {
            let (a, b, c, d) = (re[k], im[k], re[WINDOW - k], im[WINDOW - k]);
            let scale = 1.0 / (WINDOW as f32 / 2.0).powi(2);
            (((a + c) * (a + c) + (b - d) * (b - d)) * scale, ((b + d) * (b + d) + (c - a) * (c - a)) * scale)
        };
        let (mut left, mut right) = ([0.0; BANDS], [0.0; BANDS]);
        for (b, band) in self.bands.iter().enumerate() {
            let (mut l, mut r) = (0.0, 0.0);
            for (k, share) in band.shares.iter().enumerate() {
                let (pl, pr) = power(band.from + k);
                l += pl * share;
                r += pr * share;
            }
            (left[b], right[b]) = (l.sqrt(), r.sqrt());
        }
        // The strongest note, between 60 and 900 Hz: how long its wave is.
        let bin = rate / WINDOW as f32;
        let strong = ((60.0 / bin) as usize + 1..(900.0 / bin) as usize).map(|k| (k, { let p = power(k); p.0 + p.1 })).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, p)) = strong.filter(|s| s.1 > 1e-7) {
            // (Between two bins, by how strong the ones beside it are.)
            let near = |k: usize| { let p = power(k); (p.0 + p.1).max(1e-12).ln() };
            let (a, b, c) = (near(k - 1), p.ln(), near(k + 1));
            let off = (0.5 * (a - c) / (a - 2.0 * b + c).min(-1e-6)).clamp(-0.5, 0.5);
            follow(&mut self.heard.period, rate / ((k as f32 + off) * bin), dt, 0.18, 0.18);
        }
        let width = (side / middle.max(1e-9)).sqrt().min(1.0);
        follow(&mut self.heard.width, width, dt, 0.35, 0.35);
        // The song's ceiling: up to a louder stretch soon, down from it over seconds.
        // (Measured by the loudest few together: a bass drum alone would hold all the
        // rest of the band down.)
        let mut order = [0.0; BANDS * 2];
        order[..BANDS].copy_from_slice(&left);
        order[BANDS..].copy_from_slice(&right);
        order.sort_unstable_by(|a, b| b.total_cmp(a));
        let loudest = (order[..LOUDEST].iter().sum::<f32>() / LOUDEST as f32 * 1.2).max(order[0] * 0.45);
        if self.silent > 1.0 {
            (self.ceiling, self.loudest) = (loudest, top); // a song begins: from its own first sound
        }
        follow(&mut self.ceiling, loudest, dt, 0.25, 3.5);
        follow(&mut self.loudest, top, dt, 0.05, 2.5);
        let ceiling = self.ceiling.max(0.006);
        // As the ear hears it: ten times the strength is four times as loud.
        for v in left.iter_mut().chain(&mut right) {
            *v = knee((*v / ceiling).powf(0.55));
        }
        self.heard.gain = 1.0 / self.loudest.max(0.012);
        self.ease(left, right, loud, dt)
    }

    /// Everything on its way to what was just heard.
    fn ease(&mut self, left: [f32; BANDS], right: [f32; BANDS], loud: f32, dt: f32) -> Heard {
        let both: [f32; BANDS] = std::array::from_fn(|b| (left[b] + right[b]) / 2.0);
        self.silent = if loud > SILENT { 0.0 } else { self.silent + dt };
        // What rose since a moment ago, in each band on its own: the lows and the highs.
        // (Nothing did if it only now begins to listen, in the middle of a song.)
        self.past.iter_mut().for_each(|p| p.1 += dt);
        let before = self.past.iter().filter(|p| p.1 >= BEFORE).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|p| p.1 < 0.2).map_or(both, |p| p.0);
        const LOW: usize = 8;
        let rose = |bands: std::ops::Range<usize>| bands.clone().map(|b| (both[b] - before[b]).max(0.0)).sum::<f32>() / bands.len() as f32;
        let mut hits = [rose(0..LOW), rose(LOW..BANDS), rose(0..1)];
        for (rise, usual) in hits.iter_mut().zip(&mut self.usual) {
            let over = *rise - 1.35 * *usual;
            follow(usual, *rise, dt, 1.2, 1.2);
            *rise = (over / (2.2 * *usual).max(0.1)).clamp(0.0, 1.0);
        }
        self.past[self.next] = (both, 0.0);
        self.next = (self.next + 1) % PAST;

        let h = &mut self.heard;
        for (side, now) in [(&mut h.left, &left), (&mut h.right, &right)] {
            for (b, (at, to)) in side.iter_mut().zip(now).enumerate() {
                let k = b as f32 / BANDS as f32;
                follow(at, *to, dt, 0.022 + 0.014 * k, 0.24 + 0.05 * k);
            }
        }
        follow(&mut h.low_hit, hits[0], dt, 0.012, 0.24);
        follow(&mut h.high_hit, hits[1], dt, 0.012, 0.16);
        follow(&mut self.thud, hits[2], dt, 0.012, 0.2);
        follow(&mut self.heavy, both[0], dt, 0.03, 0.3);
        h.heavy = soft(0.6, 0.9, self.heavy);
        h.kick = self.thud * h.heavy;
        h.hit = h.low_hit.max(h.high_hit * 0.8);
        let bass = both[..6].iter().sum::<f32>() / 6.0;
        let body = both.iter().sum::<f32>() / BANDS as f32;
        follow(&mut h.bass, bass, dt, 0.06, 0.3);
        follow(&mut h.body, body, dt, 0.18, 0.65);
        let (mut sum, mut weight) = (0.0, 0.0);
        for (b, v) in both.iter().enumerate() {
            sum += v * v;
            weight += v * v * b as f32 / (BANDS - 1) as f32;
        }
        if sum > 0.01 {
            follow(&mut h.bright, ((weight / sum - 0.18) / 0.5).clamp(0.0, 1.0), dt, 0.22, 0.4);
        }
        // Silence is settled into, and left at once.
        let quiet = self.silent > 1.2 || loud <= 0.0;
        follow(&mut h.alive, if quiet { 0.0 } else { (loud / SILENT - 1.0).clamp(0.0, 1.0) }, dt, 0.12, 0.7);
        *h
    }
}

#[cfg(test)]
#[path = "ear_tests.rs"]
mod tests;
