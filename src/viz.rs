//! Spectrum visualiser, in the spirit of `cava`: turns the sound noobify itself is
//! playing into bars. Its way out to the speakers hands it what it plays (`tap`:
//! songs decoded here, from `output::Output`), so nothing is opened on any sound device
//! for it: it has no device to follow when the default one changes, and none to be
//! left open on.

use crate::Locked;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Samples analysed at a time: long enough to tell bass notes apart. A fresh
/// analysis runs for every frame drawn, so the picture still follows within a frame.
const WINDOW: usize = 4096;

/// How long after it was last added to the tapped sound still counts as playing now.
const FRESH: Duration = Duration::from_millis(250);

pub struct Viz {
    bars: Vec<f32>,
    /// A marker above each bar that hangs for a moment, then drops.
    peaks: Vec<(f32, f32)>,
    /// Running loudness, so quiet and loud music both fill the height.
    peak: f32,
    /// How fast each bar is falling.
    fall: Vec<f32>,
    /// Last frame's levels, to notice sudden rises.
    last: Vec<f32>,
    /// Typical size of those rises lately, and the accent a beat leaves behind (0 to 1).
    flux: f32,
    beat: f32,
    hann: Vec<f32>,
}

/// Which of noobify's ways out to the speakers some sound came by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// Songs decoded here (`output::Output`).
    Output,
}

/// What became of a block handed to the tap.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fed {
    /// Added after what the same source gave before.
    Added,
    /// Another source than last time, or the same at another rate: begun afresh.
    Begun,
    /// Left out: the other source is the one feeding now.
    LeftOut,
}

/// The sound noobify itself is sending to the speakers right now (left and right), its
/// sample rate, when it was last added to and by which source. Drawing from this keeps the
/// picture in step with the music and deaf to other apps.
pub struct Tap {
    samples: VecDeque<(f32, f32)>,
    rate: f32,
    at: Option<Instant>,
    from: Option<Source>,
}

impl Tap {
    pub const fn new() -> Self {
        Self { samples: VecDeque::new(), rate: 48000.0, at: None, from: None }
    }

    /// Takes a block `from` one source, as of `now`. One source at a time: while one
    /// has fed within `FRESH`, the other's blocks are left out, so two streams open at
    /// once never have their samples woven together; and what one left is dropped
    /// when the other (or another rate) takes over.
    pub(crate) fn feed(&mut self, from: Source, block: &[(f32, f32)], rate: f32, now: Instant) -> Fed {
        let other = self.from != Some(from);
        if other && self.at.is_some_and(|at| now.saturating_duration_since(at) < FRESH) {
            return Fed::LeftOut;
        }
        let begun = other || rate != self.rate;
        if begun {
            self.samples.clear();
        }
        let clean = |v: f32| if v.is_finite() { v.clamp(-16.0, 16.0) } else { 0.0 };
        self.samples.extend(block.iter().map(|&(l, r)| (clean(l), clean(r))));
        let extra = self.samples.len().saturating_sub(WINDOW);
        self.samples.drain(..extra);
        (self.rate, self.at, self.from) = (rate, Some(now), Some(from));
        if begun { Fed::Begun } else { Fed::Added }
    }

    /// The sound (both sides as one) and its rate, if it was added to within `FRESH` of `now`.
    pub(crate) fn fresh_at(&self, now: Instant) -> Option<(Vec<f32>, f32)> {
        self.at.is_some_and(|at| now.saturating_duration_since(at) < FRESH).then(|| (self.samples.iter().map(|(l, r)| (l + r) * 0.5).collect(), self.rate))
    }

    /// The last of the sound playing now, its left and its right, as many samples as they
    /// hold, and its rate. None while nothing sounds or too little has yet.
    pub fn latest(&self, left: &mut [f32], right: &mut [f32]) -> Option<f32> {
        let from = self.samples.len().checked_sub(left.len())?;
        self.at.filter(|at| at.elapsed() < FRESH)?;
        for (n, (l, r)) in self.samples.range(from..).enumerate() {
            (left[n], right[n]) = (*l, *r);
        }
        Some(self.rate)
    }

    /// The sound playing now and its rate (none: nothing of noobify's is sounding).
    pub fn fresh(&self) -> Option<(Vec<f32>, f32)> {
        self.fresh_at(Instant::now())
    }
}

pub static TAP: Mutex<Tap> = Mutex::new(Tap::new());

/// Called by each sound output with every block it plays (left and right, at the
/// device's rate).
pub fn tap(from: Source, block: &[(f32, f32)], rate: f32) {
    let fed = TAP.locked().feed(from, block, rate, Instant::now());
    // (Once a change of source or rate, not once a block; and only with `--trace`.)
    if fed == Fed::Begun {
        crate::trace(&format!("viz: fed by {from:?} at {rate} Hz"));
    }
}

/// For a test's `status`: which output feeds the visualiser now, and at what rate
/// ("spotify 48000"); none while nothing of noobify's is sounding.
#[cfg(feature = "e2e")]
pub fn fed_now() -> Option<String> {
    let tap = TAP.locked();
    tap.fresh().and(tap.from).map(|from| format!("{} {}", format!("{from:?}").to_lowercase(), tap.rate))
}

impl Viz {
    /// Opens nothing: the bars are drawn from what the outputs hand to `tap`.
    pub fn new() -> Self {
        Self { bars: Vec::new(), peaks: Vec::new(), peak: 0.05, fall: Vec::new(), last: Vec::new(), flux: 0.0, beat: 0.0, hann: (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect() }
    }

    /// The reference level follows the loudest band: up to it soon and down from it over
    /// seconds, so quiet and loud music both fill the height without pumping, and what
    /// strikes stands over it meanwhile, by `OVER` at the most. (Where a song begins, or is
    /// far louder than what was heard before it, that is its level.)
    fn reach(&mut self, loudest: f32, dt: f32) {
        crate::ear::follow(&mut self.peak, loudest, dt, 0.3, 4.0);
        // (A broken number, which `follow` leaves alone too, says nothing about the level.)
        if loudest.is_finite() {
            self.peak = self.peak.max(loudest / OVER);
        }
        self.peak = self.peak.max(0.002);
    }

    /// 1 on a beat (a sudden rise in the bass), fading out over a fraction of a second.
    pub fn beat(&self) -> f32 {
        self.beat
    }

    /// Heights between 0 and 1 for `count` bars. `dt` is the time since the last call.
    /// Also returns the falling peak marker of each bar.
    pub fn bars(&mut self, count: usize, dt: f32, playing: bool) -> (&[f32], Vec<f32>) {
        self.bars.resize(count, 0.0);
        self.peaks.resize(count, (0.0, 0.0));
        // Our own sound, while any is playing: otherwise nothing, and the bars fall.
        let (mut re, rate) = TAP.locked().fresh().unwrap_or_default();
        self.fall.resize(count, 0.0);
        self.last.resize(count, 0.0);
        let mut target = vec![0.0f32; count];
        if playing && re.len() == WINDOW {
            for (s, w) in re.iter_mut().zip(&self.hann) {
                *s *= w;
            }
            let mut im = vec![0.0f32; WINDOW];
            fft(&mut re, &mut im);
            let mags: Vec<f32> = (0..WINDOW / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() / (WINDOW as f32 / 4.0)).collect();
            // The strength at a fractional position between two analysis bins.
            let at = |pos: f32| {
                let pos = pos.clamp(1.0, (WINDOW / 2 - 2) as f32);
                let (k, f) = (pos as usize, pos.fract());
                mags[k] * (1.0 - f) + mags[k + 1] * f
            };
            // Bars are spaced evenly in pitch (logarithmically in frequency), 40 Hz to 16 kHz.
            let edge = |i: usize| 40.0 * (16000.0f32 / 40.0).powf(i as f32 / count as f32);
            let mut loudest = 0.0f32;
            for (i, t) in target.iter_mut().enumerate() {
                let (lo, hi) = (edge(i) * WINDOW as f32 / rate, edge(i + 1) * WINDOW as f32 / rate);
                // Bass bars are narrower than one bin: read between the bins, so each
                // gets its own value instead of sharing a neighbour's. Wider bars take
                // the strongest bin they cover.
                let mut mag = at(lo).max(at((lo + hi) / 2.0)).max(at(hi));
                for k in lo.ceil() as usize..(hi as usize).min(WINDOW / 2 - 1) {
                    mag = mag.max(mags[k]);
                }
                // Music carries less energy the higher it goes (about 3 dB an octave);
                // tilting it back keeps the treble from lying flat.
                *t = mag * ((edge(i) * edge(i + 1)).sqrt() / 200.0).powf(0.5);
                loudest = loudest.max(*t);
            }
            self.reach(loudest, dt);
            target.iter_mut().for_each(|t| *t = height(*t, self.peak));
            // A beat is a sudden rise across the bass bars, well above the usual.
            let low = (count / 7).max(1);
            let rise: f32 = target.iter().zip(&self.last).take(low).map(|(t, l)| (t - l).max(0.0)).sum::<f32>() / low as f32;
            // (and not again until the last one has mostly faded)
            if rise > self.flux * 1.7 + 0.04 && self.beat < 0.25 {
                self.beat = 1.0;
            }
            self.flux += (rise - self.flux) * (dt * 3.0).min(1.0);
            self.last.copy_from_slice(&target);
        }
        self.beat *= (-dt * 7.0).exp();
        // Blend each bar with its neighbours so the shape flows instead of flickering.
        let raw = target.clone();
        for (i, t) in target.iter_mut().enumerate() {
            let (a, b) = (raw[i.saturating_sub(1)], raw[(i + 1).min(count - 1)]);
            *t = *t * 0.76 + (a + b) * 0.12;
        }
        for ((bar, fall), t) in self.bars.iter_mut().zip(&mut self.fall).zip(target) {
            if t >= *bar {
                // Up almost at once (the same speed whatever the frame rate).
                *bar += (t - *bar) * (1.0 - (-dt * 55.0).exp());
                *fall = 0.0;
            } else {
                // Down like something dropped: slowly at first, then faster.
                *fall += dt * 5.5;
                *bar = (*bar - *fall * dt).max(t);
            }
        }
        for (bar, (peak, hold)) in self.bars.iter().zip(&mut self.peaks) {
            if *bar >= *peak {
                (*peak, *hold) = (*bar, 0.22);
            } else if *hold > 0.0 {
                *hold -= dt;
            } else {
                // Falls faster the longer it has been dropping, like something let go.
                *hold -= dt;
                *peak = (*peak - dt * (0.5 - *hold * 2.5).min(2.2)).max(*bar);
            }
        }
        (&self.bars, self.peaks.iter().map(|p| p.0).collect())
    }
}

/// How many times as strong as the reference level what strikes may be drawn: 6 dB.
const OVER: f32 = 2.0;

/// How high a band as strong as `mag` stands, `peak` being the reference level: decibels, as
/// the ear hears it, 42 dB down on the floor, with room for `OVER` at the top. The curve keeps quiet bands low, so peaks
/// stand out; near the top it bends (see `ear::knee`), so of two loud bands the louder is
/// always the higher.
fn height(mag: f32, peak: f32) -> f32 {
    let db = 20.0 * (mag / peak).max(1e-6).log10();
    crate::ear::knee(((db + 42.0) / 46.0).max(0.0).powf(1.5))
}

/// In-place radix-2 FFT; the length must be a power of two.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                (re[b], im[b]) = (re[a] - xr, im[a] - xi);
                (re[a], im[a]) = (re[a] + xr, im[a] + xi);
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// Speakers opened at another rate (the default device changed) begin the tap
    /// afresh at once: sound at two rates is never analysed as one.
    #[test]
    fn another_rate_begins_the_tap_afresh() {
        let (mut tap, t) = (Tap::new(), Instant::now());
        tap.feed(Source::Output, &[(0.5, 0.5); 300], 48000.0, t);
        assert_eq!(tap.feed(Source::Output, &[(0.1, 0.1); 50], 44100.0, t + MS), Fed::Begun);
        assert_eq!(tap.fresh_at(t + MS), Some((vec![0.1; 50], 44100.0)));
    }

    /// The tap keeps the last `WINDOW` samples and no more.
    #[test]
    fn the_tap_keeps_one_window() {
        let (mut tap, t) = (Tap::new(), Instant::now());
        tap.feed(Source::Output, &[(0.1, 0.1); WINDOW], 48000.0, t);
        tap.feed(Source::Output, &[(0.9, 0.5); 10], 48000.0, t);
        let (sound, _) = tap.fresh_at(t).unwrap();
        assert_eq!((sound.len(), sound[WINDOW - 11], sound[WINDOW - 10]), (WINDOW, 0.1, 0.7));
    }

    /// Both sides are kept apart for what asks for them, the last of them only.
    #[test]
    fn the_tap_keeps_both_sides() {
        let (mut tap, t) = (Tap::new(), Instant::now());
        let (mut left, mut right) = ([0.0; 4], [0.0; 4]);
        tap.feed(Source::Output, &[(0.9, 0.9); 2], 48000.0, t);
        assert_eq!(tap.latest(&mut left, &mut right), None, "too little yet");
        tap.feed(Source::Output, &[(0.25, -0.5); 4], 48000.0, t);
        assert_eq!(tap.latest(&mut left, &mut right), Some(48000.0));
        assert_eq!((left, right), ([0.25; 4], [-0.5; 4]));
    }

    /// Broken samples (NaN, infinite, or far past full scale) are cleaned before they enter
    /// the tap, so a damaged file never spoils what reads from it.
    #[test]
    fn the_tap_cleans_broken_samples() {
        let (mut tap, t) = (Tap::new(), Instant::now());
        tap.feed(Source::Output, &[(f32::NAN, f32::INFINITY), (f32::NEG_INFINITY, f32::MAX), (-f32::MAX, 0.5), (-0.25, 20.0)], 48000.0, t);
        let (mut left, mut right) = ([0.0; 4], [0.0; 4]);
        assert_eq!(tap.latest(&mut left, &mut right), Some(48000.0));
        assert_eq!(left, [0.0, 0.0, -16.0, -0.25]);
        assert_eq!(right, [0.0, 16.0, 0.5, 16.0]);
        let (mixed, _) = tap.fresh_at(t).unwrap();
        assert!(mixed.iter().all(|v| v.is_finite() && v.abs() <= 16.0), "{mixed:?}");
    }

    /// Near the top, and over it, the louder is still the higher, and none is cut off there.
    #[test]
    fn a_louder_band_always_stands_higher() {
        let at: Vec<f32> = (0..=60).map(|i| height(10f32.powf((i as f32 * 0.5 - 24.0) / 20.0), 1.0)).collect();
        assert!(at.windows(2).all(|w| w[1] > w[0]) && at[60] < 1.0, "{at:?}");
        let [loud, louder, loudest] = [0.8, 1.0, 1.4].map(crate::ear::knee);
        assert!(loud < louder - 0.05 && louder < loudest - 0.02 && loudest <= 1.0, "{loud} {louder} {loudest}");
        assert_eq!((height(1.0, 1.0) * 100.0).round(), 86.0, "room is left over the reference");
        assert!(height(0.0, 1.0) == 0.0 && height(f32::NAN, 1.0).is_finite());
    }

    /// A master as loud as they come (its bass a few dB apart, a kick over it twice a second):
    /// the kick is seen over what goes on, and the bands beside each other are not one height.
    #[test]
    fn a_loud_master_keeps_its_peaks_apart() {
        let mut viz = Viz::new();
        let steady = [0.80f32, 0.72, 0.64, 0.70, 0.58, 0.45, 0.30, 0.20];
        let mut last = (0.0f32, f32::MAX);
        for n in 0..600 {
            let kick = (-((n as f32 / 30.0).fract()) * 6.0).exp();
            let now = steady.map(|s| s * (1.0 + 0.6 * kick));
            viz.reach(now.iter().copied().fold(0.0, f32::max), 1.0 / 60.0);
            let high = now.map(|m| height(m, viz.peak));
            if n > 300 {
                assert!(high[0] > high[1] && high[1] > high[3] && high[3] > high[2] && high[2] > high[4], "{high:?}");
                assert!(high[0] - high[4] > 0.06 && high[0] - high[1] > 0.015 && high[0] < 1.0, "{high:?}");
                last = (last.0.max(high[0]), last.1.min(high[0]));
            }
        }
        assert!(last.0 > last.1 + 0.04, "a kick stands over the rest: {last:?}");
        assert!(last.0 > height(1.0, 1.0) + 0.02, "and over what it is measured by: {last:?}");
        // What was loud is let go of over seconds, not at once.
        let was = viz.peak;
        for _ in 0..60 {
            viz.reach(0.1, 1.0 / 60.0);
        }
        assert!(viz.peak > was * 0.6 && viz.peak < was, "{} of {was}", viz.peak);
    }

    /// One broken frame says nothing about how loud the music is: what is drawn in it and
    /// after it is as high as before.
    #[test]
    fn a_broken_frame_does_not_black_out_the_picture() {
        for broken in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            let mut viz = Viz::new();
            (0..120).for_each(|_| viz.reach(0.8, 1.0 / 60.0));
            let (level, high) = (viz.peak, height(0.8, viz.peak));
            viz.reach(broken, 1.0 / 60.0);
            assert_eq!(viz.peak, level, "{broken}");
            assert!(height(0.8, viz.peak) == high && high > 0.8, "{broken}: {high}");
            viz.reach(0.8, 1.0 / 60.0);
            assert!((viz.peak - level).abs() < 0.01, "{broken}: {} after {level}", viz.peak);
        }
    }

    /// The visualiser opens nothing on any sound device: it is made without one, and
    /// this file has no stream and no device in it, so there is none to be left open
    /// on speakers that are no longer the default, and none to open again and again.
    #[test]
    fn the_visualiser_opens_no_sound_device() {
        let mut viz = Viz::new();
        let (bars, peaks) = viz.bars(8, 0.016, true);
        assert_eq!((bars.len(), peaks.len()), (8, 8));
        let source = include_str!("viz.rs");
        for word in [concat!("cp", "al"), concat!("build_", "input_stream"), concat!("build_", "output_stream"), concat!("default_", "output_device")] {
            assert!(!source.contains(word), "{word}");
        }
    }
}
