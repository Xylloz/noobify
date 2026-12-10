//! Sound output for songs decoded here. Opens the speakers at their own sample rate
//! (48 kHz on most PCs) so audio is decoded straight to it, instead of being squeezed
//! through 44.1 kHz and resampled a second time by Windows.

use crate::Locked;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long after it leaves the queue a sample is heard, as the sound device reports
/// it (ms). The song's clock allows for this.
pub static DEVICE_DELAY_MS: AtomicU32 = AtomicU32::new(0);
/// A further delay the device cannot know about (a mixer such as Voicemeeter, wireless
/// headphones), set by the listener, in ms. Lyrics and video wait this long.
pub static EXTRA_DELAY_MS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Faults a test asks of the speakers (`e2e`'s `device-switch` and `device-wedge`), in a
/// build made for a test alone (`--features e2e`, which no release is built with). They
/// pretend what Windows would report, and nothing else: the speakers are found gone and
/// opened again by the same code as for a real change (`Watch::moved`, `Output::watch`,
/// `Line::gone`, `SpotifySink::put`). No device of the PC's is touched.
#[cfg(feature = "e2e")]
pub mod fault {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

    /// The rates a test may have the speakers pretend to run at.
    pub const RATES: [u32; 3] = [48_000, 44_100, 16_000];

    /// What a test asked for.
    pub struct Faults {
        /// How many times the default device was said to have changed.
        switches: AtomicU64,
        /// The rate speakers opened from now on pretend to run at (0: their own).
        rate: AtomicU32,
        /// Whether the speakers take no sound.
        wedged: AtomicBool,
    }

    impl Faults {
        pub const fn new() -> Self {
            Self { switches: AtomicU64::new(0), rate: AtomicU32::new(0), wedged: AtomicBool::new(false) }
        }

        /// The default device changed, to one running at `rate` (0: the real one's own).
        /// (The rate first: speakers opened in between are at worst opened once more.)
        pub fn switch(&self, rate: u32) {
            self.rate.store(rate, Ordering::SeqCst);
            self.switches.fetch_add(1, Ordering::SeqCst);
        }

        /// The speakers stop (or go back to) taking sound.
        pub fn wedge(&self, on: bool) {
            self.wedged.store(on, Ordering::SeqCst);
        }
    }

    /// What the test driving this noobify asked for.
    static ASKED: Faults = Faults::new();

    /// `device-switch <rate>`.
    pub fn switch(rate: u32) {
        ASKED.switch(rate);
    }

    /// `device-wedge on|off`.
    pub fn wedge(on: bool) {
        ASKED.wedge(on);
    }

    /// The rate pretended (none: the device's own) and whether the speakers are wedged,
    /// for `status`.
    pub fn asked() -> (Option<u32>, bool) {
        (Some(ASKED.rate.load(Ordering::SeqCst)).filter(|r| *r > 0), ASKED.wedged.load(Ordering::SeqCst))
    }

    /// Says to the test that speakers were opened (`output`: songs decoded here;
    /// `spotify`), and the rate they are fed at.
    pub fn opened(what: &str, rate: u32) {
        crate::e2e::said(&format!("speakers opened {what} {rate}"));
    }

    /// Says to the test that speakers opened again went away unheard, and no more are tried.
    pub fn gave_up(what: &str) {
        crate::e2e::said(&format!("speakers gave-up {what}"));
    }

    /// The faults as some opened speakers see them: asked of them each time, and whether
    /// the default device was said to change since they were opened.
    #[derive(Clone, Copy)]
    pub struct Hooks {
        of: &'static Faults,
        at: u64,
    }

    impl Hooks {
        pub fn now() -> Self {
            Self::of(&ASKED)
        }

        pub fn of(of: &'static Faults) -> Self {
            Self { of, at: of.switches.load(Ordering::SeqCst) }
        }

        /// Whether the default device was said to have changed since.
        pub fn switched(&self) -> bool {
            self.of.switches.load(Ordering::SeqCst) != self.at
        }

        /// Whether the speakers take no sound now.
        pub fn wedged(&self) -> bool {
            self.of.wedged.load(Ordering::SeqCst)
        }

        /// The rate speakers really running at `real` are fed at.
        pub fn rate(&self, real: u32) -> u32 {
            match self.of.rate.load(Ordering::SeqCst) {
                0 => real,
                pretended => pretended,
            }
        }

        /// What takes the queue's sound, fed at `rate`, to a device really running at `real`.
        pub fn pace(&self, real: u32) -> Pace {
            Pace::new(self.rate(real), real)
        }
    }

    /// Takes frames from a queue fed at one rate for a device running at another, on
    /// straight lines between them, so a song fed at the pretended rate still plays at
    /// its own speed. The same rate: each frame as it is.
    pub struct Pace {
        /// How far one frame out moves through the queue's frames.
        step: f64,
        /// Where the next frame out lies between `last` (0) and `cur` (1).
        at: f64,
        last: [f32; 2],
        cur: [f32; 2],
    }

    impl Pace {
        /// Each frame as it is (for a few read outside the speakers' callback).
        pub fn own() -> Self {
            Self::new(1, 1)
        }

        pub fn new(queued: u32, device: u32) -> Self {
            Self { step: queued.max(1) as f64 / device.max(1) as f64, at: 1.0, last: [0.0; 2], cur: [0.0; 2] }
        }

        /// The next stereo frame for the device (silence once the queue is empty).
        pub fn frame(&mut self, queue: &mut VecDeque<f32>) -> (f32, f32) {
            if self.step == 1.0 {
                return (queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0));
            }
            while self.at >= 1.0 {
                self.last = self.cur;
                self.cur = [queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0)];
                self.at -= 1.0;
            }
            let t = self.at as f32;
            self.at += self.step;
            (self.last[0] + (self.cur[0] - self.last[0]) * t, self.last[1] + (self.cur[1] - self.last[1]) * t)
        }
    }
}

/// A build no test drives has no faults: nothing here holds or reads anything, each
/// answer is a constant (as `args::audible` is), and a frame is taken from the queue
/// just as it was before there were any.
#[cfg(not(feature = "e2e"))]
mod fault {
    use std::collections::VecDeque;

    pub const fn opened(_what: &str, _rate: u32) {}

    pub const fn gave_up(_what: &str) {}

    #[derive(Clone, Copy)]
    pub struct Hooks;

    impl Hooks {
        pub const fn now() -> Self {
            Self
        }

        pub const fn switched(&self) -> bool {
            false
        }

        pub const fn wedged(&self) -> bool {
            false
        }

        pub const fn rate(&self, real: u32) -> u32 {
            real
        }

        pub const fn pace(&self, _real: u32) -> Pace {
            Pace
        }
    }

    pub struct Pace;

    impl Pace {
        pub const fn own() -> Self {
            Pace
        }

        #[inline(always)]
        pub fn frame(&mut self, queue: &mut VecDeque<f32>) -> (f32, f32) {
            (queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0))
        }
    }
}

/// Whether the speakers take no sound, as a test asked (`fault`): then `out` is given
/// silence and the queue is left as it is. Never, in a build no test drives.
fn held<T: cpal::SizedSample + cpal::FromSample<f32>>(hooks: fault::Hooks, out: &mut [T]) -> bool {
    if !hooks.wedged() {
        return false;
    }
    for sample in out.iter_mut() {
        *sample = T::from_sample(0.0);
    }
    true
}

/// How two songs trade places over a crossfade (see `TransitionSpec`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FadeCurve {
    /// A quarter of a cosine out and a quarter of a sine in: the two gains' squares
    /// always add up to one, so the blend keeps the loudness of either song (no dip of
    /// 3 dB halfway, as straight lines give), and each starts and ends flat (no click).
    /// Taken along an S-curve (half a straight line, half `ease`), so it leaves and
    /// lands more gently still, and power stays whole all the way.
    #[default]
    EqualPower,
}

impl FadeCurve {
    /// The (outgoing, incoming) gains at `t` through the fade (0: its start, 1: its end).
    pub fn gains(self, t: f32) -> (f32, f32) {
        let t = t.clamp(0.0, 1.0);
        match self {
            FadeCurve::EqualPower => {
                let a = (0.5 * t + 0.5 * ease(t)) * std::f32::consts::FRAC_PI_2;
                (a.cos().max(0.0), a.sin().max(0.0))
            }
        }
    }
}

pub use crate::transitions::TransitionMode;

/// The slowest and fastest a song is ever played to meet another's tempo (±6%).
pub const GLIDE_MIN: f32 = 0.94;
pub const GLIDE_MAX: f32 = 1.06;
/// Nearer one than this, a song plays at its own speed (no glide).
pub const GLIDE_EPS: f32 = 0.0005;

/// Over a tempo glide that starts the next song at `r` times its speed (see `Glide`),
/// `∫₀¹ dt / (r + (1 − r)·ease(t))`: how many times longer the blend lasts than the
/// next song's own sound it plays through (its beats, at its speed). Simpson's rule,
/// 64 steps (the curve is smooth: far closer than a sample over any blend).
pub fn glide_stretch(r: f64) -> f64 {
    const N: usize = 64;
    let f = |t: f64| 1.0 / (r + (1.0 - r) * (t * t * (3.0 - 2.0 * t)));
    let h = 1.0 / N as f64;
    let mut sum = f(0.0) + f(1.0);
    for i in 1..N {
        sum += f(i as f64 * h) * if i % 2 == 1 { 4.0 } else { 2.0 };
    }
    sum * h / 3.0
}

/// How one song gives way to the next: how long the two sound together, along which
/// curve, and in which way (see `Deck::claim` and `shape`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitionSpec {
    pub fade_secs: f32,
    pub curve: FadeCurve,
    pub mode: TransitionMode,
    /// Beat-locked: the next song's speed as it comes in (the first's tempo over its
    /// own, within `GLIDE_MIN..=GLIDE_MAX`), both decks gliding over the blend so their
    /// beats stay on top of each other, the next landing on its own speed at the end
    /// (see `Glide`). `None`: both play at their own speed.
    pub tempo_glide: Option<f32>,
    /// Where in the song going the blend begins (ms into it): the speakers start it on
    /// that very frame (see `Decks::frame`). `None`: as soon as it is let go.
    pub at_ms: Option<u32>,
}

impl TransitionSpec {
    /// The listener's crossfade of `ms`, as songs blend into the next.
    #[cfg(test)]
    pub fn crossfade(ms: u32) -> Self {
        Self::of(TransitionMode::Fade, ms)
    }

    /// A hand-over of `ms` in the way `mode` (a hard cut is no blend, whatever its length).
    pub fn of(mode: TransitionMode, ms: u32) -> Self {
        // (Auto (DJ) is resolved before it is heard: else, a fade.)
        let mode = mode.heard();
        let ms = if mode == TransitionMode::HardCut { 0 } else { ms };
        Self { fade_secs: ms as f32 / 1000.0, curve: FadeCurve::EqualPower, mode, tempo_glide: None, at_ms: None }
    }

    /// The same, the next song gliding in at `r` times its speed (see `tempo_glide`);
    /// none for a cut, or a ratio too near one to be worth it.
    pub fn glide(self, r: Option<f32>) -> Self {
        let r = r.filter(|_| self.mode != TransitionMode::HardCut && self.fade_secs > 0.0).map(|r| r.clamp(GLIDE_MIN, GLIDE_MAX)).filter(|r| (r - 1.0).abs() > GLIDE_EPS);
        Self { tempo_glide: r, ..self }
    }

    /// The same, begun on the frame `ms` into the song going (see `at_ms`).
    pub fn starting_at(self, ms: Option<u32>) -> Self {
        Self { at_ms: ms, ..self }
    }

    /// The fade's length in frames at `rate`.
    fn frames(&self, rate: u32) -> u64 {
        (self.fade_secs.max(0.0) as f64 * rate as f64).round() as u64
    }
}

/// One deck's sound over a hand-over: its gain, and how each of the filters it goes
/// through is set. A filter left at rest (`lows` 1, `sweep` 0, `mid` 1) passes the
/// sound exactly as it is, so a deck shaped so is bit for bit the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeckMix {
    /// Its gain, all told.
    pub gain: f32,
    /// Bass Swap: how much of its lows below `LOW_KILL_HZ` are left (1: all, 0: none).
    pub lows: f32,
    /// Rise: how far into its high-pass it is (0: none of it, 1: all of it)...
    pub sweep: f32,
    /// ...that high-pass's corner (Hz)...
    pub hz: f32,
    /// ...and its resonance (`BUTTERWORTH_Q`: none).
    pub q: f32,
    /// Overlap: its low-mids around `CARVE_HZ`, as a gain (1: untouched).
    pub mid: f32,
}

impl DeckMix {
    fn dry(g: f32) -> Self {
        Self { gain: g, lows: 1.0, sweep: 0.0, hz: RISE_TO_HZ, q: BUTTERWORTH_Q, mid: 1.0 }
    }

    /// Its filters all at rest: what comes out is the sound times its gain.
    #[cfg(test)]
    pub fn whole(&self) -> bool {
        self.lows == 1.0 && self.sweep == 0.0 && self.mid == 1.0
    }

    /// About how loud its lows and its highs are, all told.
    pub fn bands(&self) -> (f32, f32) {
        (self.gain * self.lows * (1.0 - self.sweep), self.gain)
    }

    /// About how loud it is (for sound let go of at once).
    fn level(&self) -> f32 {
        let (lo, hi) = self.bands();
        lo.max(hi).clamp(0.0, 1.0)
    }
}

/// No resonance: a Butterworth's Q.
pub const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Where Bass Swap's low kill turns (Hz): two stages, so 24 dB an octave below it.
pub const LOW_KILL_HZ: f32 = 180.0;

/// Rise: the next song's high-pass sweeps down from here...
pub const RISE_FROM_HZ: f32 = 2_800.0;
/// ...to here, where it is let go of into the song as it is.
pub const RISE_TO_HZ: f32 = 22.0;
/// Rise: the song going's high-pass sweeps up to here as it washes out (from `RISE_TO_HZ`).
pub const WASH_TO_HZ: f32 = 1_500.0;
/// ...with a little resonance.
pub const WASH_Q: f32 = 1.1;

/// Overlap: the song going's low-mids are carved out around here (Hz)...
pub const CARVE_HZ: f32 = 280.0;
/// ...this wide...
pub const CARVE_Q: f32 = 0.9;
/// ...by this much (-2.5 dB) over the plateau, where both songs are whole.
pub const CARVE: f32 = 0.749_894;

/// Both decks turned down by this (-1.5 dB) where they pile up most (Overlap's plateau,
/// Bass Swap's swap), so voices and hats don't stack up 6 dB louder.
pub const TUCK: f32 = 0.841_395;

/// How far `t` is from `a` to `b`, from 0 to 1.
fn span(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

/// An S-curve from 0 to 1, flat at both ends.
fn ease(u: f32) -> f32 {
    u * u * (3.0 - 2.0 * u)
}

fn power_out(u: f32) -> f32 {
    (u.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).cos().max(0.0)
}

fn power_in(u: f32) -> f32 {
    (u.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin().max(0.0)
}

/// From `from` Hz at `u` 0 to `to` Hz at 1, evenly in pitch (octaves, not Hz).
fn sweep(from: f32, to: f32, u: f32) -> f32 {
    from * (to / from).powf(u.clamp(0.0, 1.0))
}

/// The (outgoing, incoming) decks' parts at `t` through a hand-over in the way `mode`.
/// Each starts where the songs are (the one going all there, as it is; the one coming
/// silent) and ends so (the one coming all there, as it is), and moves smoothly between,
/// so a hand-over never clicks at its start, its end, or anywhere in it.
pub fn shape(mode: TransitionMode, t: f32) -> (DeckMix, DeckMix) {
    // (Asked where isn't a number: at its start, the songs as they are.)
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    match mode {
        // (A hard cut has no blend to shape.)
        TransitionMode::Fade | TransitionMode::HardCut | TransitionMode::Auto => {
            let (out, rise) = FadeCurve::EqualPower.gains(t);
            (DeckMix::dry(out), DeckMix::dry(rise))
        }
        // The one going holds on at full until two thirds through, then fades; the one
        // coming is all there a third of the way in. Over the plateau between, where both
        // are whole, both are tucked down a little and the one going's low-mids are
        // carved out, so the two don't turn to mud.
        TransitionMode::Overlap => {
            let plateau = ease(span(t, 0.0, 0.25)) * (1.0 - ease(span(t, 0.75, 1.0)));
            let tuck = 1.0 - (1.0 - TUCK) * plateau;
            let out = DeckMix { gain: power_out(ease(span(t, 0.65, 1.0))) * tuck, mid: 1.0 - (1.0 - CARVE) * plateau, ..DeckMix::dry(1.0) };
            (out, DeckMix::dry(power_in(ease(span(t, 0.0, 0.35))) * tuck))
        }
        // Up to 0.45 the next song comes in with its lows killed; the lows swap over to
        // 0.55 (equal power, so two kicks are never both there); then the one going,
        // its lows killed, fades. The kill is a shelf that at rest is the sound exactly
        // (no crossover to come back from, so nothing to cancel), and both decks are
        // tucked down a little around the swap, where both are loudest.
        TransitionMode::BassSwap => {
            let tuck = 1.0 - (1.0 - TUCK) * ease(span(t, 0.42, 0.50)) * (1.0 - ease(span(t, 0.50, 0.62)));
            let swap = ease(span(t, 0.45, 0.55));
            let out = DeckMix { gain: power_out(span(t, 0.55, 1.0)) * tuck, lows: power_out(swap), ..DeckMix::dry(1.0) };
            let rise = DeckMix { gain: power_in(span(t, 0.0, 0.45)) * tuck, lows: power_in(swap), ..DeckMix::dry(1.0) };
            (out, rise)
        }
        // A DJ's filter sweep: the next song comes in through a high-pass that sweeps
        // down from the highs to below hearing (held high at first, then faster; most
        // resonant halfway), let go of into the song as it is at the drop. Under it the
        // one going is washed out by a high-pass sweeping up, its bass gone before the
        // next song's lands.
        TransitionMode::Rise => {
            let out = DeckMix {
                gain: power_out(t),
                sweep: ease(span(t, 0.0, 0.12)),
                hz: sweep(RISE_TO_HZ, WASH_TO_HZ, span(t, 0.12, 0.92)),
                q: WASH_Q,
                ..DeckMix::dry(1.0)
            };
            let rise = DeckMix {
                gain: power_in(span(t, 0.0, 0.65)),
                sweep: 1.0 - ease(span(t, 0.88, 1.0)),
                hz: sweep(RISE_FROM_HZ, RISE_TO_HZ, t.powf(1.4)),
                q: BUTTERWORTH_Q + 1.15 * (std::f32::consts::PI * t).sin().powi(2),
                ..DeckMix::dry(1.0)
            };
            (out, rise)
        }
    }
}

/// A state-variable filter's settings (Andrew Simper's, of Cytomic: zero-delay
/// feedback, so it stays true and stable however fast it is swept).
#[derive(Clone, Copy, Debug)]
struct SvfCoefs {
    a1: f64,
    a2: f64,
    a3: f64,
    k: f64,
}

impl SvfCoefs {
    /// Its corner at `hz` (kept under 0.45 of `rate`), resonance `q`.
    fn new(hz: f32, q: f32, rate: u32) -> Self {
        Self::of(Self::g(hz, rate), 1.0 / (q as f64).max(0.1))
    }

    /// A corner at `hz` as the filter takes it, kept under 0.45 of `rate`: past half of
    /// it the filter no longer holds (it rings for ever, or louder and louder).
    fn g(hz: f32, rate: u32) -> f64 {
        let rate = rate.max(1) as f64;
        // (Not `clamp`: at a rate of 1 or 2 its ends cross, and it panics.)
        let hz = (hz as f64).max(1.0).min(0.45 * rate);
        (std::f64::consts::PI * hz / rate).tan()
    }

    fn of(g: f64, k: f64) -> Self {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self { a1, a2, a3: g * a2, k }
    }
}

/// One channel's state-variable filter memory.
#[derive(Clone, Copy, Debug, Default)]
struct Svf {
    ic1eq: f64,
    ic2eq: f64,
}

/// What one run of an `Svf` gives: its band-pass and its high-pass.
struct Parts {
    band: f64,
    high: f64,
}

impl Svf {
    #[inline]
    fn run(&mut self, c: &SvfCoefs, x: f64) -> Parts {
        let v3 = x - self.ic2eq;
        let v1 = c.a1 * self.ic1eq + c.a2 * v3;
        let v2 = self.ic2eq + c.a2 * self.ic1eq + c.a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        // (Sound that isn't a number would stay in its memory, and in all it gives
        // after: let go of, with that sample.)
        if !(self.ic1eq.is_finite() && self.ic2eq.is_finite()) {
            *self = Self::default();
            return Parts { band: 0.0, high: 0.0 };
        }
        Parts { band: v1, high: x - c.k * v1 - v2 }
    }
}

/// The filters a hand-over's way needs, and no others. Index 0 is the deck going, 1
/// the one coming; within, a channel (left, right).
enum Filters {
    /// Bass Swap: each deck's low kill, in two stages.
    LowKill { coefs: SvfCoefs, f: [[[Svf; 2]; 2]; 2] },
    /// Overlap: the deck going's low-mid carve.
    Carve { g: f64, f: [Svf; 2] },
    /// Rise: each deck's swept high-pass.
    Sweep([[Svf; 2]; 2]),
}

/// What shapes both decks over a hand-over in any way but a plain fade (see `shape`):
/// the filters each deck's sound goes through, run every frame of it so they never
/// start in the middle of being heard.
struct Shaper {
    mode: TransitionMode,
    rate: u32,
    filters: Filters,
    /// The shape last asked for, and where (both decks and the rounding-off ask at
    /// the same `t` each frame).
    last: Option<(f32, (DeckMix, DeckMix))>,
}

impl Shaper {
    fn new(mode: TransitionMode, rate: u32) -> Option<Box<Self>> {
        let filters = match mode {
            TransitionMode::Fade | TransitionMode::HardCut | TransitionMode::Auto => return None,
            TransitionMode::BassSwap => Filters::LowKill { coefs: SvfCoefs::new(LOW_KILL_HZ, BUTTERWORTH_Q, rate), f: Default::default() },
            TransitionMode::Overlap => Filters::Carve { g: SvfCoefs::g(CARVE_HZ, rate), f: Default::default() },
            TransitionMode::Rise => Filters::Sweep(Default::default()),
        };
        Some(Box::new(Self { mode, rate, filters, last: None }))
    }

    fn at(&mut self, t: f32) -> (DeckMix, DeckMix) {
        match self.last {
            Some((at, mix)) if at == t => mix,
            _ => {
                let mix = shape(self.mode, t);
                self.last = Some((t, mix));
                mix
            }
        }
    }

    /// Deck `deck`'s frame (0: going, 1: coming), through its filters as `mix` sets
    /// them, at its gain.
    #[inline]
    fn run(&mut self, deck: usize, mix: DeckMix, l: f32, r: f32) -> (f32, f32) {
        let mut y = [l as f64, r as f64];
        match &mut self.filters {
            // Each stage: the sound, and its high-pass where its lows are let go of. At
            // rest that is the sound exactly; between, never a notch (a high-pass turns
            // its phase at most a quarter round a stage at the corner, never against it).
            Filters::LowKill { coefs, f } => {
                let keep = (mix.lows.clamp(0.0, 1.0) as f64).sqrt();
                for (c, x) in y.iter_mut().enumerate() {
                    for stage in &mut f[deck] {
                        let hp = stage[c].run(coefs, *x).high;
                        *x = keep * *x + (1.0 - keep) * hp;
                    }
                }
            }
            // A bell (`mid` its gain at `CARVE_HZ`): its band-pass, scaled, taken away.
            Filters::Carve { g, f } => {
                if deck == 0 {
                    let a2 = (mix.mid.clamp(0.01, 1.0)) as f64;
                    let coefs = SvfCoefs::of(*g, 1.0 / (CARVE_Q as f64 * a2.sqrt()));
                    for (c, x) in y.iter_mut().enumerate() {
                        let band = f[c].run(&coefs, *x).band;
                        *x += coefs.k * (a2 - 1.0) * band;
                    }
                }
            }
            Filters::Sweep(f) => {
                let coefs = SvfCoefs::new(mix.hz, mix.q, self.rate);
                let wet = mix.sweep.clamp(0.0, 1.0) as f64;
                for (c, x) in y.iter_mut().enumerate() {
                    let hp = f[deck][c].run(&coefs, *x).high;
                    *x = (1.0 - wet) * *x + wet * hp;
                }
            }
        }
        ((y[0] * mix.gain as f64) as f32, (y[1] * mix.gain as f64) as f32)
    }

    fn outgoing(&mut self, l: f32, r: f32, t: f32) -> (f32, f32) {
        let mix = self.at(t).0;
        self.run(0, mix, l, r)
    }

    fn incoming(&mut self, l: f32, r: f32, t: f32) -> (f32, f32) {
        let mix = self.at(t).1;
        self.run(1, mix, l, r)
    }

    /// How far the sum's peaks are rounded off at `t`: fully once either band of the
    /// two decks adds up to a little over one (see `Decks::frame`), and all through the
    /// middle of the hand-over, where filters ring (a resonant sweep, a carve) and might
    /// push a peak past full scale. At its very start and end, not at all.
    fn overlap(&mut self, t: f32) -> f32 {
        let (out, rise) = self.at(t);
        let ((ol, oh), (il, ih)) = (out.bands(), rise.bands());
        let summed = (((ol + il).max(oh + ih) - 1.0) / 0.02).clamp(0.0, 1.0);
        summed.max(ease(span(t, 0.0, 0.05)) * (1.0 - ease(span(t, 0.95, 1.0))))
    }
}

/// A hand-over as the decks take it: its length in frames, its curve and way, and the
/// speakers' rate (for its filters).
#[derive(Clone, Copy, Debug)]
struct Blend {
    frames: u64,
    curve: FadeCurve,
    mode: TransitionMode,
    rate: u32,
    /// The next song's speed as it comes in (see `TransitionSpec::tempo_glide`).
    glide: Option<f64>,
    /// The song going's frame the blend begins on (see `TransitionSpec::at_ms`).
    at: Option<u64>,
}

impl Blend {
    fn of(spec: TransitionSpec, rate: u32) -> Self {
        let glide = spec.tempo_glide.filter(|r| (r - 1.0).abs() > GLIDE_EPS).map(|r| r.clamp(GLIDE_MIN, GLIDE_MAX) as f64);
        let at = spec.at_ms.map(|ms| (ms as f64 * rate as f64 / 1000.0).round() as u64);
        Self { frames: spec.frames(rate), curve: spec.curve, mode: spec.mode, rate, glide, at }
    }
}

/// One deck read faster or slower than its own speed: Catmull-Rom (cubic Hermite)
/// between the four frames about where it is, so a glide's sound stays smooth. All in
/// place: nothing is allocated as the speakers play.
#[derive(Clone, Copy, Debug)]
struct Resampler {
    /// The frames before, at, and the two after where it is (`h[1]`).
    h: [[f32; 2]; 4],
    /// How far it is from `h[1]` towards `h[2]`.
    frac: f64,
}

impl Resampler {
    /// Starting on the next frame of `queue`.
    fn primed(queue: &mut VecDeque<f32>, pace: &mut fault::Pace) -> Self {
        let mut take = || {
            let (l, r) = pace.frame(queue);
            [l, r]
        };
        let x0 = take();
        let x1 = take();
        let x2 = take();
        Self { h: [x0, x0, x1, x2], frac: 0.0 }
    }

    /// The frame where it is, then on by `rate` of the queue's frames.
    #[inline]
    fn next(&mut self, rate: f64, queue: &mut VecDeque<f32>, pace: &mut fault::Pace) -> (f32, f32) {
        let f = self.frac as f32;
        let at = |c: usize| {
            let [p0, p1, p2, p3] = [self.h[0][c], self.h[1][c], self.h[2][c], self.h[3][c]];
            p1 + 0.5 * f * (p2 - p0 + f * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + f * (3.0 * (p1 - p2) + p3 - p0)))
        };
        let out = (at(0), at(1));
        self.frac += rate.max(0.0);
        while self.frac >= 1.0 {
            self.h = [self.h[1], self.h[2], self.h[3], {
                let (l, r) = pace.frame(queue);
                [l, r]
            }];
            self.frac -= 1.0;
        }
        out
    }

    /// Its speed for this frame so that, `left` frames on (this one among them), it is
    /// on a frame of the queue, where it is handed back to be read frame for frame (see
    /// `left`): eased there over its last frames, by under half a frame in all, rather
    /// than set on the nearest frame at the hand-back (a step of up to half a frame in
    /// where the song is: a tick, on anything bright).
    fn landing(&self, left: u64) -> f64 {
        let off = if self.frac < 0.5 { -self.frac } else { 1.0 - self.frac };
        1.0 + off / left.max(1) as f64
    }

    /// The frames it has read and not yet passed, from the nearest to where it is: read
    /// from as they are, before the queue, as it plays at its own speed again.
    fn left(&self) -> ([[f32; 2]; 3], u8) {
        if self.frac < 0.5 { ([self.h[1], self.h[2], self.h[3]], 3) } else { ([self.h[2], self.h[3], [0.0; 2]], 2) }
    }
}

/// A tempo glide over a beat-locked blend: the next song comes in at `r` times its
/// speed (its beat on the first's), and both glide on one S-curve, `u = ease(t)`, the
/// next to its own speed (`r + (1 − r)·u`), the first to the next's tempo
/// (`1 + (1/r − 1)·u`): at every frame both play the same tempo, so beats that start
/// together stay together. `t` goes as the beats do (each frame by the next's speed, so
/// halfway through is half its beats in), and the blend's shape is taken at it.
#[derive(Clone, Copy, Debug)]
struct Glide {
    r: f64,
    /// How far `t` goes for each of the next song's own frames played.
    k: f64,
    t: f64,
    /// The song going (none once it is let go of) and the one coming.
    a: Option<Resampler>,
    /// (Read from its first frame queued.)
    b: Option<Resampler>,
}

impl Glide {
    /// The next song's speed now.
    fn rate_b(&self) -> f64 {
        let t = self.t;
        self.r + (1.0 - self.r) * (t * t * (3.0 - 2.0 * t))
    }
}

/// A song armed to take over on a frame of the one playing (see `Decks::frame`): its
/// sound, queued meanwhile, and its blend's shaping, made ready beforehand so nothing
/// is allocated as the speakers start it.
struct Pending {
    id: u64,
    queue: VecDeque<f32>,
    at: u64,
    blend: Blend,
    shaper: Option<Box<Shaper>>,
    /// Its song's frame just after what it has queued (see `Deck::origin`).
    end: Option<u64>,
}

/// Frames of sound let go of at once (a skip, a seek) that still play, fading out,
/// and frames of the sound after a cut that fade in: about 5 ms, so a cut never clicks.
const RAMP: usize = 256;

/// The last frames of a tempo glide, over which the song coming is eased onto a frame
/// of its own (see `Resampler::landing`): about 5 ms.
const GLIDE_LANDING: u64 = 256;

/// The song giving way in a crossfade: what it still has queued, and how far through
/// its fade it is.
struct FadingDeck {
    id: u64,
    queue: VecDeque<f32>,
    /// Its song has come to its end: once its queue is empty it is over, fade or not.
    done: bool,
    fade_pos: u64,
    fade_total: u64,
    curve: FadeCurve,
}

/// The two decks the speakers play from: the song playing (`primary`), and the one
/// it took over from while that fades out (`fading`).
struct Decks {
    /// The deck playing (0: none).
    primary_id: u64,
    /// Its stereo samples waiting to be played, left then right.
    primary: VecDeque<f32>,
    /// The primary's rise over a crossfade: where it is, how long, along what. `None`
    /// for a song started, sought or let go on as usual.
    primary_fade: Option<(u64, u64, FadeCurve)>,
    fading: Option<FadingDeck>,
    /// The deck last made to fade out: it says so when it finds itself over.
    last_faded: u64,
    /// Sound let go of at once, faded out already, played over what comes.
    tail: VecDeque<f32>,
    /// How far the primary's fade-in after a cut has got (`RAMP`: all the way).
    ramp: usize,
    /// Over a hand-over in any way but a plain fade: what shapes both decks (see `shape`).
    shaper: Option<Box<Shaper>>,
    /// The primary's song's frame just after what it has queued, when it said where it
    /// writes from (see `Deck::origin`): so where it is, to the frame, is known.
    end: Option<u64>,
    /// The primary's song has come to its end (all it has is queued).
    done: bool,
    /// The next song, armed to take over on a frame of the primary (see `Pending`).
    pending: Option<Pending>,
    /// Over a beat-locked blend: both decks' tempo glide (see `Glide`).
    glide: Option<Glide>,
    /// Frames a glide's end had read ahead, played before the primary's queue (see
    /// `Resampler::left`): how many are left, from the back of `carry`.
    carry: [[f32; 2]; 3],
    carry_n: u8,
    /// (Each deck's frame as read, before its gain and shaping, for the tests: the
    /// primary's, then the fading deck's.)
    #[cfg(test)]
    read: [(f32, f32); 2],
}

impl Decks {
    fn new() -> Self {
        Self {
            primary_id: 0,
            primary: VecDeque::new(),
            primary_fade: None,
            fading: None,
            last_faded: 0,
            tail: VecDeque::new(),
            ramp: RAMP,
            shaper: None,
            end: None,
            done: false,
            pending: None,
            glide: None,
            carry: [[0.0; 2]; 3],
            carry_n: 0,
            #[cfg(test)]
            read: [(0.0, 0.0); 2],
        }
    }

    /// Where a blend's shape is, `pos` frames of `total` in: as its beats go, over a
    /// tempo glide; else as the frames do.
    fn blend_t(&self, pos: u64, total: u64) -> f32 {
        self.glide.as_ref().map_or(pos as f32 / total.max(1) as f32, |g| g.t as f32)
    }

    /// The primary's gain over its rise (1 when not rising).
    fn rise(&self) -> f32 {
        self.primary_fade.map_or(1.0, |(pos, total, curve)| {
            let t = self.blend_t(pos, total);
            match &self.shaper {
                Some(sh) => shape(sh.mode, t).1.level(),
                None => curve.gains(t).1,
            }
        })
    }

    /// The fading deck's gain where its fade has got.
    fn fading_gain(&self) -> f32 {
        self.fading.as_ref().map_or(0.0, |f| {
            let t = self.blend_t(f.fade_pos, f.fade_total);
            match &self.shaper {
                Some(sh) => shape(sh.mode, t).0.level(),
                None => f.curve.gains(t).0,
            }
        })
    }

    /// Fades the first `RAMP` frames of `queue` out (from `gain`) into `tail`, under
    /// what is there already, and drops the rest.
    fn let_go(tail: &mut VecDeque<f32>, queue: &mut VecDeque<f32>, gain: f32) {
        let frames = (queue.len() / 2).min(RAMP);
        for i in 0..frames {
            let g = gain * (1.0 - (i + 1) as f32 / frames as f32);
            let (l, r) = (queue[2 * i] * g, queue[2 * i + 1] * g);
            if tail.len() >= 2 * i + 2 {
                tail[2 * i] += l;
                tail[2 * i + 1] += r;
            } else {
                tail.push_back(l);
                tail.push_back(r);
            }
        }
        queue.clear();
    }

    /// Lets the primary go (faded out), and the next sound queued fades in.
    fn drop_primary(&mut self) {
        let gain = self.rise();
        Self::let_go(&mut self.tail, &mut self.primary, gain);
        self.primary_fade = None;
        self.ramp = 0;
        self.end = None;
        self.done = false;
        self.glide = None;
        self.carry_n = 0;
        self.settle();
    }

    /// Lets the fading deck go at once (faded out).
    fn drop_fading(&mut self) {
        let gain = self.fading_gain();
        if let Some(mut f) = self.fading.take() {
            Self::let_go(&mut self.tail, &mut f.queue, gain);
        }
        if let Some(g) = self.glide.as_mut() {
            g.a = None;
        }
        self.settle();
    }

    /// The hand-over's shaping is let go of once neither deck is in it any more.
    fn settle(&mut self) {
        if self.primary_fade.is_none() && self.fading.is_none() {
            self.shaper = None;
            self.end_glide();
        }
    }

    /// The next song plays at its own speed from here: what its glide had read ahead is
    /// played first, as it is (see `Resampler::left`).
    fn end_glide(&mut self) {
        if let Some(b) = self.glide.take().and_then(|g| g.b) {
            let (frames, n) = b.left();
            // (Kept back to front: the nearest is taken first, from the back.)
            for i in 0..n as usize {
                self.carry[n as usize - 1 - i] = frames[i];
            }
            self.carry_n = n;
        }
    }

    /// A blend under way is brought to its end over the next `frames` (crossfade turned
    /// off as it plays): both decks go on from the gains they have now, with no step,
    /// and a tempo glide reaches the next song's own speed by then too. One with less
    /// than that left is left as it is.
    fn hurry(&mut self, frames: u64) {
        let frames = frames.max(1);
        let short = |pos: &mut u64, total: &mut u64| {
            if total.saturating_sub(*pos) > frames {
                let t = *pos as f64 / (*total).max(1) as f64;
                *pos = (t * frames as f64 / (1.0 - t)).round() as u64;
                *total = *pos + frames;
            }
        };
        if let Some((pos, total, _)) = self.primary_fade.as_mut() {
            short(pos, total);
        }
        if let Some(f) = self.fading.as_mut() {
            short(&mut f.fade_pos, &mut f.fade_total);
        }
        // (`t` goes by the next song's speed each frame, never under the lesser of its
        // two: so it is there within `frames`.)
        if let Some(g) = self.glide.as_mut() {
            g.k = g.k.max((1.0 - g.t) / (frames as f64 * g.r.min(1.0)));
        }
    }

    /// Both decks let go of (a seek, a skip): faded out in a moment, never cut.
    fn clear(&mut self) {
        self.drop_primary();
        self.drop_fading();
    }

    /// Deck `id` takes over as the one playing. With a fade (`frames` long, along
    /// `curve`), the one playing now fades out under it as it rises; without one (or
    /// with nothing playing), whatever was playing is let go of. A blend to begin on a
    /// frame of the one playing still to come is armed, and begun on it (`frame`).
    fn claim(&mut self, id: u64, fade: Option<Blend>) {
        // (Whatever was armed to take over is taken over from too.)
        self.pending = None;
        // (A cut too: made on its frame, as a blend is begun on it.)
        if let Some(blend) = fade.filter(|_| self.primary_id != 0) {
            if let (Some(at), Some(here)) = (blend.at, self.playhead()) {
                if here < at {
                    self.pending = Some(Pending { id, queue: VecDeque::new(), at, blend, shaper: Shaper::new(blend.mode, blend.rate), end: None });
                    return;
                }
            }
        }
        let shaper = fade.and_then(|b| Shaper::new(b.mode, b.rate));
        self.take_over(id, fade, shaper);
    }

    /// Deck `id` takes over as the one playing (see `claim`), its blend's shaping made
    /// already (so nothing is allocated here as the speakers start an armed one).
    fn take_over(&mut self, id: u64, fade: Option<Blend>, shaper: Option<Box<Shaper>>) {
        match fade.filter(|b| b.frames > 0 && self.primary_id != 0) {
            Some(Blend { frames: total, curve, glide, .. }) => {
                self.drop_fading();
                self.end_glide();
                self.carry_n = 0;
                let mut queue = std::mem::take(&mut self.primary);
                self.glide = glide.map(|r| {
                    // (A glide only from songs at their own speed: one still gliding in
                    // as the next comes is read from where it is.)
                    Glide { r, k: glide_stretch(r) / total.max(1) as f64, t: 0.0, a: Some(Resampler::primed(&mut queue, &mut fault::Pace::own())), b: None }
                });
                self.fading = Some(FadingDeck { id: self.primary_id, queue, done: self.done, fade_pos: 0, fade_total: total, curve });
                self.last_faded = self.primary_id;
                self.primary_fade = Some((0, total, curve));
                self.ramp = RAMP;
                self.shaper = shaper;
            }
            // (A hard cut, too: what was playing fades out over a few ms, never cut.)
            None => self.clear(),
        }
        self.primary_id = id;
        self.end = None;
        self.done = false;
    }

    /// Where the primary is in its song (frames), if it said where it writes from.
    fn playhead(&self) -> Option<u64> {
        let queued = (self.primary.len() / 2) as u64 + self.carry_n as u64;
        self.end.map(|end| end.saturating_sub(queued))
    }

    /// The armed song takes over now, if its frame has come (or the one playing has
    /// nothing more to reach it with: its song ended first, or it went). Starts on the
    /// very frame: the hand-over is exactly where it was planned, whenever the threads
    /// feeding the speakers last woke.
    fn start_due(&mut self) {
        let Some(p) = &self.pending else { return };
        let over = self.primary_id == 0 || (self.done && self.primary.is_empty() && self.carry_n == 0);
        if over {
            self.start_pending(false);
        } else if self.playhead().is_none_or(|here| here >= p.at) {
            self.start_pending(true);
        }
    }

    /// The armed song takes over at once: blending in as planned (`blend`), or, with
    /// nothing left of the one playing to blend with (or its start called off by a
    /// pause, a seek or a skip of it), as a song started (the one before let go of,
    /// faded out in a moment).
    fn start_pending(&mut self, blend: bool) {
        let Some(mut p) = self.pending.take() else { return };
        let (fade, shaper) = if blend { (Some(p.blend), p.shaper.take()) } else { (None, None) };
        self.take_over(p.id, fade, shaper);
        std::mem::swap(&mut self.primary, &mut p.queue);
        self.end = p.end;
        // (Its first frames, over a glide, read through it from here; with none here
        // yet, primed as they come, in `frame`: never on frames of silence.)
        if !self.primary.is_empty()
            && let Some(g) = self.glide.as_mut()
        {
            g.b = Some(Resampler::primed(&mut self.primary, &mut fault::Pace::own()));
        }
    }

    /// The queue deck `id` writes to, if it still plays (or is armed to).
    fn queue_of(&mut self, id: u64) -> Option<&mut VecDeque<f32>> {
        if self.primary_id == id {
            return Some(&mut self.primary);
        }
        if self.pending.as_ref().is_some_and(|p| p.id == id) {
            return self.pending.as_mut().map(|p| &mut p.queue);
        }
        self.fading.as_mut().filter(|f| f.id == id).map(|f| &mut f.queue)
    }

    /// Deck `id` queued `frames` more of its song (see `end`).
    fn wrote(&mut self, id: u64, frames: u64) {
        if self.primary_id == id {
            self.end = self.end.map(|e| e + frames);
        } else if let Some(p) = self.pending.as_mut().filter(|p| p.id == id) {
            p.end = p.end.map(|e| e + frames);
        }
    }

    /// Deck `id` writes its song from `frame` on (see `Deck::origin`). What it has
    /// queued already (a decoder swapped in, the sound before still to play) keeps the
    /// count it has.
    fn origin(&mut self, id: u64, frame: u64) {
        if self.primary_id == id {
            if self.end.is_none() || (self.primary.is_empty() && self.carry_n == 0) {
                self.end = Some(frame);
            }
        } else if let Some(p) = self.pending.as_mut().filter(|p| p.id == id) {
            if p.end.is_none() || p.queue.is_empty() {
                p.end = Some(frame);
            }
        }
    }

    /// The next stereo frame: the primary (risen as far as it has got), the fading
    /// deck under it, and what was let go of. Where the two decks overlap, the sum's
    /// peaks are rounded off (`eq::soft`), coming in smoothly as the overlap begins,
    /// so two loud songs never clip, and one alone is left exactly as it is. A song
    /// armed to take over does so on its frame first (`start_due`); over a tempo glide,
    /// both decks are read at its speeds (`Glide`). Nothing is allocated here.
    fn frame(&mut self, primary: &mut fault::Pace, fading: &mut fault::Pace) -> (f32, f32) {
        self.start_due();
        let had = self.carry_n > 0 || !self.primary.is_empty();
        let glide = self.glide.as_ref().map(|g| (g.t as f32, g.rate_b(), g.r));
        let (mut l, mut r) = match (self.glide.as_mut(), self.carry_n) {
            (Some(g), _) => {
                let rate = g.rate_b();
                let queue = &mut self.primary;
                let b = g.b.get_or_insert_with(|| Resampler::primed(queue, primary));
                // (Its speed is its own by now, all but: eased onto a frame for the end.)
                let rate = match self.primary_fade {
                    Some((pos, total, _)) if total - pos <= GLIDE_LANDING => b.landing(total - pos),
                    _ => rate,
                };
                b.next(rate, queue, primary)
            }
            (None, 0) => primary.frame(&mut self.primary),
            (None, n) => {
                self.carry_n = n - 1;
                let [l, r] = self.carry[n as usize - 1];
                (l, r)
            }
        };
        #[cfg(test)]
        {
            self.read = [(l, r), (0.0, 0.0)];
        }
        let mut overlap = 0.0;
        // Shaped over a hand-over in another way than a plain fade (see `shape`).
        let mut g = match (self.shaper.as_mut(), self.primary_fade) {
            (Some(sh), Some((pos, total, _))) => {
                let t = glide.map_or(pos as f32 / total.max(1) as f32, |g| g.0);
                (l, r) = sh.incoming(l, r, t);
                // (Rounded off for as long as it is shaped, the song going still there
                // or not: ended early, the next still rings through its filters.)
                overlap = sh.overlap(t);
                1.0
            }
            _ => self.rise(),
        };
        let mut ended = false;
        if let Some((pos, total, _)) = self.primary_fade.as_mut() {
            *pos += 1;
            if *pos >= *total {
                self.primary_fade = None;
                ended = true;
            }
        }
        if self.ramp < RAMP {
            self.ramp += had as usize;
            g *= self.ramp as f32 / RAMP as f32;
        }
        (l, r) = (l * g, r * g);
        if let Some(f) = self.fading.as_mut() {
            let t = glide.map_or(f.fade_pos as f32 / f.fade_total.max(1) as f32, |g| g.0);
            let (fl, fr) = match (self.glide.as_mut().and_then(|g| g.a.as_mut()), glide) {
                (Some(a), Some((_, rate_b, ratio))) => a.next(rate_b / ratio, &mut f.queue, fading),
                _ => fading.frame(&mut f.queue),
            };
            #[cfg(test)]
            {
                self.read[1] = (fl, fr);
            }
            match self.shaper.as_mut() {
                Some(sh) => {
                    let (ol, or) = sh.outgoing(fl, fr, t);
                    (l, r) = (l + ol, r + or);
                    overlap = sh.overlap(t);
                }
                None => {
                    let (out, rise) = f.curve.gains(t);
                    (l, r) = (l + fl * out, r + fr * out);
                    // (Fully rounded off once the two gains add up to a little over one:
                    // two songs each within full scale then stay within it, see `soft`.)
                    overlap = ((out + rise - 1.0) / 0.02).clamp(0.0, 1.0);
                }
            }
            f.fade_pos += 1;
            if f.fade_pos >= f.fade_total || (f.done && f.queue.is_empty()) {
                self.fading = None;
            }
        }
        // (Over a glide, rounded off all through: read between its frames, a song at
        // full scale overshoots it, at the blend's ends too, where it is all but alone.)
        if glide.is_some() {
            overlap = 1.0;
        }
        // The glide on a beat, as the next song's frames are: halfway is half its beats.
        if let Some(g) = self.glide.as_mut() {
            g.t = (g.t + g.k * g.rate_b()).min(1.0);
        }
        if ended {
            self.end_glide();
        }
        self.settle();
        if self.tail.len() >= 2 {
            l += self.tail.pop_front().unwrap_or(0.0);
            r += self.tail.pop_front().unwrap_or(0.0);
        }
        if overlap > 0.0 {
            l += (crate::eq::soft(l) - l) * overlap;
            r += (crate::eq::soft(r) - r) * overlap;
        }
        (l, r)
    }
}

/// One frame of the speakers' callback: the gain glides a step towards `target`, and
/// both decks give their next frame, summed (see `Decks::frame`). None while paused and
/// faded out: both are held where they are, their fades too, until played on.
fn tick(decks: &mut Decks, paused: bool, gain: &mut f32, target: f32, primary: &mut fault::Pace, fading: &mut fault::Pace) -> Option<(f32, f32)> {
    *gain += (target - *gain) * 0.002;
    if paused && *gain < 0.0005 {
        return None;
    }
    Some(decks.frame(primary, fading))
}

/// `tick`, counting into `dry` a frame the device asked for that the primary deck had
/// none for, once sound had begun (see `Shared::dry`). Looked at before the frame is
/// taken: the last frame queued, played, is no break in the sound.
#[allow(clippy::too_many_arguments)]
fn tick_counted(decks: &mut Decks, paused: bool, begun: bool, dry: &mut u64, gain: &mut f32, target: f32, primary: &mut fault::Pace, fading: &mut fault::Pace) -> Option<(f32, f32)> {
    let starved = begun && !paused && decks.primary.is_empty();
    let frame = tick(decks, paused, gain, target, primary, fading);
    if frame.is_some() {
        *dry += starved as u64;
    }
    frame
}

struct Shared {
    decks: Mutex<Decks>,
    paused: AtomicBool,
    /// Set when the device goes away (unplugged, or the default device changed).
    broken: AtomicBool,
    /// Bits of an `f32` between 0 and 1.
    volume: Arc<AtomicU32>,
    /// Frames the device asked for while playing and the primary deck had none, once
    /// sound had begun: the sound broke up (`dry_ms`).
    dry: AtomicU64,
    begun: AtomicBool,
}

/// The speakers, open: one stream for every song played through them, kept open while
/// any deck plays (see `Deck`), so one song can blend into the next. (cpal's stream
/// can't leave the thread that opened it: it is held by a thread of its own, which
/// lets it go as this is dropped.)
struct Output {
    shared: Arc<Shared>,
    /// Samples per second the device runs at; decode to exactly this.
    rate: u32,
    /// How many samples a deck's queue may hold: about a fifth of a second.
    room: usize,
    watch: Mutex<Watch>,
    /// Dropped, the thread holding the stream lets it go.
    close: Option<std::sync::mpsc::Sender<()>>,
    holder: Option<std::thread::JoinHandle<()>>,
}

/// Some speakers, told apart by Windows' own id for them. (Not by name: two can share
/// one, and cpal's reading of it can panic while a device is being plugged in or out.)
/// On macOS and Linux, where cpal has no such id, by what was asked for (`Asked`).
enum Speakers {
    #[cfg(windows)]
    Device(cpal::Device),
    #[cfg(not(windows))]
    Asked(Asked),
    #[cfg(test)]
    Named(&'static str),
}

/// What speakers were asked for, where the system has no id to tell them by (macOS,
/// Linux): the device picked by name (empty: the system's default), and the name of
/// the system's default, where it could be read.
#[cfg(any(not(windows), test))]
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    picked: String,
    default: Option<String>,
}

#[cfg(any(not(windows), test))]
impl Asked {
    /// Whether the sound would still go where it goes: the same pick, and with none,
    /// the same default. (A default whose name can't be read says nothing either way.)
    fn same(&self, other: &Self) -> bool {
        if self.picked != other.picked {
            return false;
        }
        !self.picked.is_empty() || !matches!((&self.default, &other.default), (Some(a), Some(b)) if a != b)
    }
}

impl Speakers {
    /// The speakers `device` is, just opened (or about to be) as the ones to play
    /// through now (`output_device`).
    fn of(device: &cpal::Device) -> Self {
        #[cfg(windows)]
        return Self::Device(device.clone());
        // (With a device picked the default's name is not looked at: see `Asked::same`.)
        #[cfg(not(windows))]
        return {
            let picked = chosen_device();
            let default = if picked.is_empty() { device_name(device) } else { None };
            Self::Asked(Asked { picked, default })
        };
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            #[cfg(windows)]
            (Self::Device(a), Self::Device(b)) => match (a.as_inner(), b.as_inner()) {
                (cpal::platform::DeviceInner::Wasapi(a), cpal::platform::DeviceInner::Wasapi(b)) => a == b,
                // (Told apart only under WASAPI; elsewhere no change is seen.)
                #[allow(unreachable_patterns)]
                _ => true,
            },
            #[cfg(not(windows))]
            (Self::Asked(a), Self::Asked(b)) => a.same(b),
            #[cfg(test)]
            (Self::Named(a), Self::Named(b)) => a == b,
            #[cfg(test)]
            _ => true,
        }
    }
}

/// The sound device picked by name in the player bar's Audio popover (empty: the one
/// Windows plays through). Kept in `Config::output_device`, set here at start and as
/// picked (`choose_device`).
static CHOSEN: Mutex<String> = Mutex::new(String::new());

/// Plays through the device called `name` from now on, or (empty) through whichever
/// Windows plays through. The streams open now notice within a second (as when
/// Windows' default changes: see `Watch`) and open again on it, where the song is.
pub fn choose_device(name: &str) {
    *CHOSEN.locked() = name.to_owned();
}

/// The device picked by name, as asked of it (empty: Windows' default).
pub fn chosen_device() -> String {
    CHOSEN.locked().clone()
}

/// A device's name, or none where cpal can't say (its reading can panic while a
/// device is being plugged in or out).
fn device_name(d: &cpal::Device) -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.name().ok())).ok().flatten()
}

/// The names of the PC's sound output devices, each once, in Windows' order. None
/// (an empty list), never a panic, where they can't be listed.
pub fn output_devices() -> Vec<String> {
    let listed = std::panic::catch_unwind(|| cpal::default_host().output_devices().map(|all| all.filter_map(|d| device_name(&d)).collect::<Vec<_>>()).unwrap_or_default());
    let mut names = listed.unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| !n.trim().is_empty() && seen.insert(n.clone()));
    names
}

/// Which device to play through, of `listed` (by name) for the one picked
/// (`chosen`): it, if it's there; else (empty, unplugged, renamed) none, for
/// Windows' default.
fn pick_device<'a>(chosen: &str, listed: impl IntoIterator<Item = (&'a str, usize)>) -> Option<usize> {
    if chosen.is_empty() {
        return None;
    }
    listed.into_iter().find(|(name, _)| *name == chosen).map(|(_, i)| i)
}

/// The device to play through now: the one picked, while it's plugged in, else the
/// one Windows plays through.
fn output_device() -> Option<cpal::Device> {
    let host = cpal::default_host();
    let chosen = chosen_device();
    if !chosen.is_empty() {
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let all: Vec<cpal::Device> = host.output_devices().map(|d| d.collect()).unwrap_or_default();
            let names: Vec<Option<String>> = all.iter().map(device_name).collect();
            pick_device(&chosen, names.iter().enumerate().filter_map(|(i, n)| n.as_deref().map(|n| (n, i)))).and_then(|i| all.into_iter().nth(i))
        }));
        if let Ok(Some(device)) = found {
            return Some(device);
        }
    }
    host.default_output_device()
}

/// Opens with `open` on the device to play through (`output_device`); the one picked
/// failing to open, on Windows' default instead, the pick let go of for this run
/// (so the streams aren't opened again and again on it). Config keeps it.
fn open_on<T>(open: impl Fn(cpal::Device) -> Result<T, String>) -> Result<T, String> {
    let device = output_device().ok_or("No audio output device")?;
    match open(device) {
        Err(e) if !chosen_device().is_empty() => {
            crate::trace(&format!("the sound device picked couldn't be opened ({e}): Windows' default instead"));
            choose_device("");
            open(cpal::default_host().default_output_device().ok_or("No audio output device")?)
        }
        done => done,
    }
}

/// The speakers to play through now: the device picked while it's there, else the
/// ones Windows plays through.
fn default_speakers() -> Option<Speakers> {
    #[cfg(windows)]
    return output_device().map(|device| Speakers::of(&device));
    // (Not `output_device`: listing the devices opens each of them under ALSA, which
    // is too much to do every second. The pick is known by its name without it.)
    #[cfg(not(windows))]
    return {
        let picked = chosen_device();
        let default = if picked.is_empty() { cpal::default_host().default_output_device().as_ref().and_then(device_name) } else { None };
        Some(Speakers::Asked(Asked { picked, default }))
    };
}

/// Whether sound now goes to other speakers than the ones opened. (With either not
/// known, nothing is said either way.)
fn moved(opened: Option<&Speakers>, now: Option<&Speakers>) -> bool {
    matches!((opened, now), (Some(a), Some(b)) if !a.same(b))
}

/// Looks, about once a second, whether the default speakers are still the ones
/// opened: Windows reports no stream error when only the default changes, and the old
/// ones would go on being played to.
struct Watch {
    opened: Option<Speakers>,
    every: Duration,
    asked: std::cell::Cell<Instant>,
    /// What a test asks of these speakers (nothing, in a build no test drives).
    hooks: fault::Hooks,
    /// (A test's own word of what the speakers are now, in place of the system's.)
    #[cfg(test)]
    now: Option<Arc<Mutex<&'static str>>>,
}

impl Watch {
    fn new(opened: Option<Speakers>) -> Self {
        Self {
            opened,
            every: Duration::from_secs(1),
            asked: std::cell::Cell::new(Instant::now()),
            hooks: fault::Hooks::now(),
            #[cfg(test)]
            now: None,
        }
    }

    /// `now` gives the default speakers; it is asked only when a look is due.
    fn moved(&self, now: impl FnOnce() -> Option<Speakers>) -> bool {
        // (A test's `device-switch`: seen at once. Never, in a build no test drives.)
        if self.hooks.switched() {
            return true;
        }
        if self.asked.get().elapsed() < self.every {
            return false;
        }
        self.asked.set(Instant::now());
        moved(self.opened.as_ref(), now().as_ref())
    }
}

/// Whether the speakers are given silence in place of the sound: in a test run, which
/// plays everything but silently, unless the test asked to hear it (`args::audible`,
/// which only a build a test drives can be told).
fn silent() -> bool {
    silenced(crate::offscreen(), crate::args::audible())
}

/// `silent`, of a run that is (or isn't) a test run, told (or not) to be heard.
fn silenced(offscreen: bool, audible: bool) -> bool {
    offscreen && !audible
}

/// One stereo frame, fitted to the device's channels: one channel gets the mix, any
/// beyond two stay silent.
fn place<T: cpal::SizedSample + cpal::FromSample<f32>>(frame: &mut [T], l: f32, r: f32) {
    let channels = frame.len();
    for (i, sample) in frame.iter_mut().enumerate() {
        let value = match (channels, i) {
            (1, _) => (l + r) * 0.5,
            (_, 0) => l,
            (_, 1) => r,
            _ => 0.0,
        };
        *sample = T::from_sample(value);
    }
}

/// The rate the speakers play at, as `Output::open` would open them now.
pub fn device_rate() -> Option<u32> {
    Some(fault::Hooks::now().rate(output_device()?.default_output_config().ok()?.sample_rate().0))
}

impl Output {
    /// Opens the device to play through (see `output_device`), falling back to
    /// Windows' default if the one picked won't open: on a thread of its own, which
    /// holds the stream until this is dropped.
    fn open(volume: Arc<AtomicU32>) -> Result<Self, String> {
        let (said, told) = std::sync::mpsc::channel();
        let (close, closed) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::Builder::new()
            .name("speakers".into())
            .spawn(move || match open_on(|device| Self::open_device(volume.clone(), device)) {
                Ok((stream, opened)) => {
                    let _ = said.send(Ok(opened));
                    // (Until `close` is dropped.)
                    let _ = closed.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = said.send(Err(e));
                }
            })
            .map_err(|e| e.to_string())?;
        let opened = told.recv().map_err(|_| "The speakers couldn't be opened".to_owned()).and_then(|got| got);
        match opened {
            Ok((shared, rate, watch)) => Ok(Self { shared, rate, room: rate as usize * 2 / 5, watch: Mutex::new(watch), close: Some(close), holder: Some(holder) }),
            Err(e) => {
                let _ = holder.join();
                Err(e)
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn open_device(volume: Arc<AtomicU32>, device: cpal::Device) -> Result<(cpal::Stream, (Arc<Shared>, u32, Watch)), String> {
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let channels = config.channels() as usize;
        let watch = Watch::new(Some(Speakers::of(&device)));
        // (The device's own rate, but for a test's `device-switch`: see `fault`.)
        let hooks = watch.hooks;
        let rate = hooks.rate(config.sample_rate().0);
        let paces = (hooks.pace(config.sample_rate().0), hooks.pace(config.sample_rate().0));
        let shared = Arc::new(Shared { decks: Mutex::new(Decks::new()), paused: AtomicBool::new(false), broken: AtomicBool::new(false), volume, dry: AtomicU64::new(0), begun: AtomicBool::new(false) });
        let (fill, fail) = (shared.clone(), shared.clone());
        let on_error = move |_| fail.broken.store(true, Ordering::Relaxed);
        // One callback for every sample format: it produces floats, `convert` fits them.
        fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
            device: &cpal::Device,
            config: &cpal::StreamConfig,
            channels: usize,
            shared: Arc<Shared>,
            on_error: impl FnMut(cpal::StreamError) + Send + 'static,
            hooks: fault::Hooks,
            (mut pace, mut fading_pace): (fault::Pace, fault::Pace),
        ) -> Result<cpal::Stream, cpal::BuildStreamError> {
            // The gain glides to the volume setting, so moving the slider never clicks.
            let mut gain = 0.0f32;
            let mut heard: Vec<f32> = Vec::new();
            let mut eq = crate::eq::Eq::new();
            let rate = config.sample_rate.0 as f32;
            device.build_output_stream(
                config,
                move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
                    let stamp = info.timestamp();
                    if let Some(ahead) = stamp.playback.duration_since(&stamp.callback) {
                        DEVICE_DELAY_MS.store(ahead.as_millis().min(2000) as u32, Ordering::Relaxed);
                    }
                    if held(hooks, out) {
                        return;
                    }
                    let v = f32::from_bits(shared.volume.load(Ordering::Relaxed));
                    let paused = shared.paused.load(Ordering::Relaxed);
                    // (A test run plays everything, but silently.)
                    let target = if paused || silent() { 0.0 } else { crate::player::loudness(v) };
                    eq.sync(rate);
                    let mut decks = shared.decks.locked();
                    let (mut dry, begun) = (0, shared.begun.load(Ordering::Relaxed));
                    if !decks.primary.is_empty() {
                        crate::speed::sounding();
                    }
                    for frame in out.chunks_mut(channels) {
                        let (l, r) = match tick_counted(&mut decks, paused, begun, &mut dry, &mut gain, target, &mut pace, &mut fading_pace) {
                            // The equaliser and the visualiser, then the volume, as for one song.
                            Some((l, r)) => {
                                let (l, r) = eq.run(l, r);
                                heard.push((l + r) * 0.5); // for the visualiser, before the volume
                                (l * gain, r * gain)
                            }
                            None => (0.0, 0.0),
                        };
                        place(frame, l, r);
                    }
                    drop(decks);
                    if dry > 0 {
                        shared.dry.fetch_add(dry, Ordering::Relaxed);
                    }
                    show(crate::viz::Source::Output, &mut heard, rate);
                },
                on_error,
                None,
            )
        }
        let stream_config: cpal::StreamConfig = config.clone().into();
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &stream_config, channels, fill, on_error, hooks, paces),
            cpal::SampleFormat::I16 => build::<i16>(&device, &stream_config, channels, fill, on_error, hooks, paces),
            cpal::SampleFormat::I32 => build::<i32>(&device, &stream_config, channels, fill, on_error, hooks, paces),
            cpal::SampleFormat::U16 => build::<u16>(&device, &stream_config, channels, fill, on_error, hooks, paces),
            other => return Err(format!("Unsupported audio format {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        fault::opened("output", rate);
        Ok((stream, (shared, rate, watch)))
    }

    fn broken(&self) -> bool {
        self.shared.broken.load(Ordering::Relaxed)
    }

    /// Counts the speakers as gone once Windows plays through others (looked at about
    /// once a second), so they are opened again just as after a stream error.
    fn watch(&self) {
        let watch = self.watch.locked();
        #[cfg(not(test))]
        let moved = watch.moved(default_speakers);
        #[cfg(test)]
        let moved = match &watch.now {
            Some(now) => watch.moved(|| Some(Speakers::Named(*now.locked()))),
            None => watch.moved(default_speakers),
        };
        drop(watch);
        if moved {
            crate::trace("audio: the default speakers changed");
            self.shared.broken.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Output {
    /// The stream is let go of, and the speakers with it, before this returns.
    fn drop(&mut self) {
        drop(self.close.take());
        if let Some(holder) = self.holder.take() {
            let _ = holder.join();
        }
    }
}

/// The speakers open now, if any deck still plays through them (see `Deck`): opened by
/// the first deck to claim them, let go of with the last.
static MIXER: Mutex<std::sync::Weak<Output>> = Mutex::new(std::sync::Weak::new());

/// The speakers a seam's preview plays through (see `Lane::Preview`), as `MIXER`.
static PREVIEW_MIXER: Mutex<std::sync::Weak<Output>> = Mutex::new(std::sync::Weak::new());

/// Which speakers a deck plays through: the songs played (`Main`), or a seam being
/// tried out in a playlist's mix (`Preview`), on a stream of its own, so nothing of it
/// ever takes the place of the song playing, which stays as it was, paused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lane {
    #[default]
    Main,
    Preview,
}

impl Lane {
    fn mixer(self) -> &'static Mutex<std::sync::Weak<Output>> {
        match self {
            Lane::Main => &MIXER,
            Lane::Preview => &PREVIEW_MIXER,
        }
    }
}

/// How many decks were claimed: each has the next number.
static DECKS: AtomicU64 = AtomicU64::new(0);

/// One song's place in the speakers (see `Decks`): what it writes is heard while it is
/// the one playing, or the one fading out under the next. Taken over by another (a
/// song started, or the sound of the same song switched), it is let go of.
pub struct Deck {
    out: Arc<Output>,
    id: u64,
    /// Samples per second the speakers run at; decode to exactly this.
    pub rate: u32,
    lane: Lane,
}

impl Deck {
    /// Takes over the speakers (opening them, if none are open or those are gone) as
    /// the song playing. With `fade`, the song playing until now fades out under this
    /// one as it rises (see `Decks::claim`); without, it is let go of at once.
    /// None once `stop` says the song was let go of (skipped past): looked at while the
    /// speakers are held, so a song let go of never takes them over from the one after
    /// it, nor opens them.
    /// On the speakers of `lane` (the songs played, or a seam's preview).
    pub fn claim(lane: Lane, volume: &Arc<AtomicU32>, fade: Option<TransitionSpec>, stop: &AtomicBool) -> Result<Option<Deck>, String> {
        let id = DECKS.fetch_add(1, Ordering::Relaxed) + 1;
        let mut mixer = lane.mixer().locked();
        if stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let out = match mixer.upgrade().filter(|out| !out.broken()) {
            Some(out) => out,
            None => {
                let out = Arc::new(Output::open(volume.clone())?);
                *mixer = Arc::downgrade(&out);
                out
            }
        };
        Ok(Self::take_unless(out, id, fade, stop).map(|mut deck| {
            deck.lane = lane;
            deck
        }))
    }

    /// Deck `id` takes over `out` (see `take`), unless `stop` says its song was let go of.
    fn take_unless(out: Arc<Output>, id: u64, fade: Option<TransitionSpec>, stop: &AtomicBool) -> Option<Deck> {
        (!stop.load(Ordering::SeqCst)).then(|| Self::take(out, id, fade))
    }

    /// Deck `id` takes over `out` (see `claim`).
    fn take(out: Arc<Output>, id: u64, fade: Option<TransitionSpec>) -> Deck {
        out.shared.decks.locked().claim(id, fade.map(|f| Blend::of(f, out.rate)));
        out.shared.begun.store(false, Ordering::Relaxed);
        Deck { rate: out.rate, out, id, lane: Lane::Main }
    }

    /// Queues stereo samples, waiting while the queue is full. Returns false if the
    /// device went away, this deck plays no more, or `give_up` said to stop waiting.
    pub fn write(&self, samples: &[f32], give_up: impl Fn() -> bool) -> bool {
        loop {
            // (Looked at here too, not only between writes: speakers that take nothing
            // more, or a song armed with its queue full, wait here, and other speakers
            // chosen meanwhile were never seen, the song silent until sought or skipped.)
            self.watch();
            if self.broken() {
                return false;
            }
            {
                let mut decks = self.out.shared.decks.locked();
                let primary = decks.primary_id == self.id;
                let Some(queue) = decks.queue_of(self.id) else { return false };
                if queue.len() < self.out.room {
                    queue.extend(samples.iter().copied());
                    decks.wrote(self.id, (samples.len() / 2) as u64);
                    if primary {
                        self.out.shared.begun.store(true, Ordering::Relaxed);
                    }
                    return true;
                }
            }
            if give_up() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// What this deck writes next is its song from `ms` in (a song started, sought, or
    /// gone on with from where it was): from it, where it is is known to the frame, for
    /// the next song to take over on (see `TransitionSpec::at_ms`).
    pub fn origin(&self, ms: u32) {
        let frame = (ms as f64 * self.out.rate as f64 / 1000.0).round() as u64;
        self.out.shared.decks.locked().origin(self.id, frame);
    }

    /// Frames queued but not yet heard.
    pub fn waiting(&self) -> u64 {
        self.out.shared.decks.locked().queue_of(self.id).map_or(0, |q| (q.len() / 2) as u64)
    }

    /// Whether this deck plays no more: faded out all the way, or taken over from.
    pub fn gone(&self) -> bool {
        let mut decks = self.out.shared.decks.locked();
        decks.queue_of(self.id).is_none()
    }

    /// Whether this deck was made to fade out under the next song (it may be over).
    pub fn faded(&self) -> bool {
        self.out.shared.decks.locked().last_faded == self.id
    }

    /// Whether the next song is armed to take over from this one, still the one playing
    /// (see `Decks::claim`): the player has moved on to the next already.
    pub fn superseded(&self) -> bool {
        let decks = self.out.shared.decks.locked();
        decks.primary_id == self.id && decks.pending.is_some()
    }

    /// Drops what is queued, so a seek or skip is heard at once (the deck fading out
    /// under this one too). (The silence until the sound from there comes is not the
    /// sound breaking up.)
    pub fn clear(&self) {
        let mut decks = self.out.shared.decks.locked();
        // (Armed to take over: a seek of it calls its start off, and it takes over now.)
        if decks.pending.as_ref().is_some_and(|p| p.id == self.id) {
            decks.start_pending(false);
        }
        if decks.primary_id == self.id {
            decks.clear();
            drop(decks);
            self.out.shared.begun.store(false, Ordering::Relaxed);
            crate::speed::cleared();
        } else if decks.fading.as_ref().is_some_and(|f| f.id == self.id) {
            decks.drop_fading();
        }
    }

    /// How long, in all, the sound has broken up since the speakers opened (ms): the
    /// device asked for more while nothing was queued, as when what feeds it stalled.
    pub fn dry_ms(&self) -> u64 {
        self.out.shared.dry.load(Ordering::Relaxed) * 1000 / self.out.rate as u64
    }

    /// Pauses (or plays on) both decks together; only the song playing can.
    /// Armed to take over (see `TransitionSpec::at_ms`), a pause calls its start off:
    /// it takes over now (blending in as planned), and both are held where they are.
    pub fn pause(&self, on: bool) {
        let mut decks = self.out.shared.decks.locked();
        if on && decks.pending.as_ref().is_some_and(|p| p.id == self.id) {
            decks.start_pending(true);
        }
        if decks.primary_id == self.id {
            self.out.shared.paused.store(on, Ordering::Relaxed);
        }
    }

    /// Ends the blend this deck is coming in over within a tenth of a second (see
    /// `Decks::hurry`); armed to take over still, it does so with a blend that short.
    pub fn hurry(&self) {
        let frames = self.out.rate as u64 / 10;
        let mut decks = self.out.shared.decks.locked();
        if let Some(p) = decks.pending.as_mut().filter(|p| p.id == self.id) {
            p.blend.frames = p.blend.frames.min(frames);
        } else if decks.primary_id == self.id {
            decks.hurry(frames);
        }
    }

    pub fn broken(&self) -> bool {
        self.out.broken()
    }

    /// See `Output::watch`.
    pub fn watch(&self) {
        self.out.watch();
    }

    /// Lets the last queued sound play out, for a song that reached its end. (Fading
    /// out, it is over once that has played, however far its fade had got.)
    pub fn drain(&self, give_up: impl Fn() -> bool) {
        {
            let mut decks = self.out.shared.decks.locked();
            if decks.primary_id == self.id {
                decks.done = true;
            }
            if let Some(f) = decks.fading.as_mut().filter(|f| f.id == self.id) {
                f.done = true;
            }
        }
        while self.waiting() > 0 && !self.broken() && !self.gone() && !give_up() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The speakers went away while this was the song playing: they are opened again
    /// (as found now) and it plays on, at their rate. False if another song has taken
    /// them over since (it plays no more).
    pub fn reopen(&mut self, volume: &Arc<AtomicU32>) -> Result<bool, String> {
        let mut mixer = self.lane.mixer().locked();
        // The next song was armed to take over from this one (see `Decks::claim`): the
        // queue has moved on to it, so the new speakers are its own, never this one's.
        // (Asked while the speakers are held: whichever of the two asks first, it is
        // the next that plays on, and this one is over, as one fading out is.)
        if self.superseded() {
            return Ok(false);
        }
        let out = match mixer.upgrade().filter(|out| !out.broken()) {
            Some(out) if Arc::ptr_eq(&out, &self.out) => out,
            // Opened again by another deck since: this plays on through them, unless
            // one plays through them already.
            Some(out) if out.shared.decks.locked().primary_id != 0 => return Ok(false),
            Some(out) => out,
            None => {
                let out = Arc::new(Output::open(volume.clone())?);
                *mixer = Arc::downgrade(&out);
                out
            }
        };
        if !Arc::ptr_eq(&out, &self.out) {
            out.shared.decks.locked().claim(self.id, None);
            out.shared.begun.store(false, Ordering::Relaxed);
            self.rate = out.rate;
            self.out = out;
        }
        Ok(true)
    }
}

impl Drop for Deck {
    /// What it still has queued is let go of (faded out); the deck fading out under it
    /// plays on. The last deck gone, the speakers are let go of.
    fn drop(&mut self) {
        let mut decks = self.out.shared.decks.locked();
        if decks.pending.as_ref().is_some_and(|p| p.id == self.id) {
            decks.pending = None;
        } else if decks.primary_id == self.id && decks.pending.is_some() {
            // (The song armed to take over from it does so now: nothing is left to
            // blend with.)
            decks.start_pending(false);
        } else if decks.primary_id == self.id {
            decks.drop_primary();
            decks.primary_id = 0;
        } else if decks.fading.as_ref().is_some_and(|f| f.id == self.id) {
            decks.drop_fading();
        }
    }
}
/// Hands the visualiser what a device's callback just played (and empties `heard`).
fn show(from: crate::viz::Source, heard: &mut Vec<f32>, rate: f32) {
    if !heard.is_empty() {
        crate::viz::tap(from, heard, rate);
        heard.clear();
    }
}

/// `show`, into a tap of the test's own, as of `now`.
#[cfg(test)]
fn hand(tap: &mut crate::viz::Tap, from: crate::viz::Source, heard: &mut Vec<f32>, rate: f32, now: Instant) -> Option<crate::viz::Fed> {
    let fed = (!heard.is_empty()).then(|| tap.feed(from, heard, rate, now));
    heard.clear();
    fed
}

/// What the device's callback and `SpotifySink` share.
struct Fed {
    /// Stereo samples at the device's rate, left then right.
    queue: Mutex<VecDeque<f32>>,
    /// Set when the device goes away, the default device changed, or it stopped taking sound.
    broken: AtomicBool,
    /// Set once the device has taken queued sound: these speakers do play.
    heard: AtomicBool,
}

impl Fed {
    fn new() -> Arc<Self> {
        Arc::new(Self { queue: Mutex::new(VecDeque::new()), broken: AtomicBool::new(false), heard: AtomicBool::new(false) })
    }
}

/// What the device's callback does for Spotify's sound: `out` filled from the queue
/// (silence once it is empty), and the speakers noted as heard once they take any.
/// `heard` is given what was played, in mono, for the visualiser: as `Output` gives
/// it, at the device's rate and whether or not the run is silent. Only sound that was
/// queued, though: speakers open with nothing to play say nothing, so they never
/// stand in the way of a song `Output` is playing (`viz::Tap::feed`).
fn play<T: cpal::SizedSample + cpal::FromSample<f32>>(fed: &Fed, pace: &mut fault::Pace, hooks: fault::Hooks, out: &mut [T], channels: usize, silent: bool, heard: &mut Vec<f32>) {
    if held(hooks, out) {
        return;
    }
    let mut queue = fed.queue.locked();
    if !queue.is_empty() {
        fed.heard.store(true, Ordering::Relaxed);
    }
    for frame in out.chunks_mut(channels) {
        let queued = !queue.is_empty();
        let (l, r) = pace.frame(&mut queue);
        if queued {
            heard.push((l + r) * 0.5);
        }
        if silent { place(frame, 0.0, 0.0) } else { place(frame, l, r) }
    }
}

/// Spotify's stereo sound (44.1 kHz) brought to the device's rate, on straight lines
/// between samples, as rodio did it.
struct Resample {
    /// How far one frame out moves through the frames in.
    step: f64,
    /// Where the next frame out lies between `last` (0) and the frame in hand (1).
    at: f64,
    last: [f32; 2],
}

impl Resample {
    fn new(to: u32) -> Self {
        Self { step: librespot_playback::SAMPLE_RATE as f64 / to.max(1) as f64, at: 0.0, last: [0.0; 2] }
    }

    fn run(&mut self, input: &[f32], out: &mut Vec<f32>) {
        for cur in input.chunks_exact(2) {
            while self.at < 1.0 {
                let t = self.at as f32;
                out.push(self.last[0] + (cur[0] - self.last[0]) * t);
                out.push(self.last[1] + (cur[1] - self.last[1]) * t);
                self.at += self.step;
            }
            self.at -= 1.0;
            self.last = [cur[0], cur[1]];
        }
    }
}

/// Speakers opened for Spotify's sound.
struct Line {
    fed: Arc<Fed>,
    resample: Resample,
    /// How many samples the queue may hold: half a second, as rodio's did.
    room: usize,
    watch: Watch,
    /// (None only for a test's line.)
    _stream: Option<cpal::Stream>,
}

impl Line {
    fn new(rate: u32, speakers: Option<Speakers>, stream: Option<cpal::Stream>, fed: Arc<Fed>) -> Self {
        Self { fed, resample: Resample::new(rate), room: rate as usize, watch: Watch::new(speakers), _stream: stream }
    }

    /// Opens the speakers to play through as they are now (the device picked, else
    /// Windows' default: see `open_on`).
    fn open() -> Result<Self, String> {
        open_on(Self::open_device)
    }

    fn open_device(device: cpal::Device) -> Result<Self, String> {
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let channels = config.channels() as usize;
        // (The device's own rate, but for a test's `device-switch`: see `fault`.)
        let hooks = fault::Hooks::now();
        let rate = hooks.rate(config.sample_rate().0);
        let pace = hooks.pace(config.sample_rate().0);
        let fed = Fed::new();
        fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, channels: usize, fed: Arc<Fed>, hooks: fault::Hooks, mut pace: fault::Pace) -> Result<cpal::Stream, cpal::BuildStreamError> {
            let fail = fed.clone();
            let mut heard: Vec<f32> = Vec::new();
            let rate = config.sample_rate.0 as f32;
            device.build_output_stream(
                config,
                // (A test run plays everything, but silently.)
                move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                    play(&fed, &mut pace, hooks, out, channels, silent(), &mut heard);
                    show(crate::viz::Source::Spotify, &mut heard, rate);
                },
                move |e| {
                    fail.broken.store(true, Ordering::Relaxed);
                    crate::trace(&format!("spotify: stream error: {e}"));
                },
                None,
            )
        }
        let stream_config: cpal::StreamConfig = config.clone().into();
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &stream_config, channels, fed.clone(), hooks, pace),
            cpal::SampleFormat::I16 => build::<i16>(&device, &stream_config, channels, fed.clone(), hooks, pace),
            cpal::SampleFormat::I32 => build::<i32>(&device, &stream_config, channels, fed.clone(), hooks, pace),
            cpal::SampleFormat::U16 => build::<u16>(&device, &stream_config, channels, fed.clone(), hooks, pace),
            other => return Err(format!("Unsupported audio format {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        crate::trace(&format!("spotify: speakers opened at {rate} Hz, {channels} channels"));
        fault::opened("spotify", rate);
        let mut line = Self::new(rate, Some(Speakers::of(&device)), Some(stream), fed);
        // (As these were opened: a change said since then is still seen.)
        line.watch.hooks = hooks;
        Ok(line)
    }

    /// Whether these speakers can no longer be played to: a stream error, or the
    /// default device is another now.
    fn gone(&self, now: &dyn Fn() -> Option<Speakers>) -> bool {
        if self.fed.broken.load(Ordering::Relaxed) {
            return true;
        }
        let moved = self.watch.moved(now);
        if moved {
            self.fed.broken.store(true, Ordering::Relaxed);
            crate::trace("spotify: the default speakers changed");
        }
        moved
    }
}

/// Where librespot puts Spotify's sound: our own stream on the default speakers, not
/// rodio's, which was opened once and never again, so that after the speakers changed
/// or went away songs played on unheard. No equaliser here.
pub struct SpotifySink {
    line: Option<Line>,
    open: Box<dyn FnMut() -> Result<Line, String>>,
    /// Gives the default speakers.
    now: Box<dyn Fn() -> Option<Speakers>>,
    /// Speakers that take nothing for this long while sound waits count as gone.
    stall: Duration,
    /// The speakers in `line` were opened because the ones before went away, and have
    /// not been heard yet. If these go away unheard too, opening more would go on for
    /// ever (each takes half a second of sound before it shows): the write fails instead.
    reopened_unheard: bool,
}

impl SpotifySink {
    pub fn new() -> Self {
        Self { line: None, open: Box::new(Line::open), now: Box::new(default_speakers), stall: Duration::from_secs(2), reopened_unheard: false }
    }

    fn reopen(&mut self, why: &str) -> Result<(), String> {
        crate::trace(&format!("spotify: opening the speakers ({why})"));
        self.line = None; // the old stream is let go of first
        self.line = Some((self.open)().inspect_err(|e| crate::trace(&format!("spotify: the speakers could not be opened: {e}")))?);
        Ok(())
    }

    /// Queues stereo samples at Spotify's rate, waiting while the queue is full. Speakers
    /// that went away are opened again, but not a second time before any were heard:
    /// then it fails (and librespot pauses). It never waits on ones that take nothing.
    fn put(&mut self, samples: &[f32]) -> Result<(), String> {
        'line: loop {
            match &self.line {
                Some(line) if line.gone(&*self.now) => {
                    if line.fed.heard.load(Ordering::Relaxed) {
                        self.reopened_unheard = false;
                    }
                    if self.reopened_unheard {
                        crate::trace("spotify: the speakers opened again went away unheard too");
                        fault::gave_up("spotify");
                        return Err("the speakers went away again before any sound was heard".into());
                    }
                    self.reopen("they went away")?;
                    self.reopened_unheard = true;
                }
                Some(_) => {}
                None => self.reopen("none were open")?,
            }
            let Some(line) = self.line.as_mut() else { return Err("no speakers".into()) };
            let mut block = Vec::with_capacity(samples.len() * 2);
            line.resample.run(samples, &mut block);
            // (The queue only shrinks while the device takes sound.)
            let (mut least, mut since) = (usize::MAX, Instant::now());
            loop {
                if line.gone(&*self.now) {
                    continue 'line;
                }
                {
                    let mut queue = line.fed.queue.locked();
                    if queue.len() < line.room {
                        queue.extend(block);
                        return Ok(());
                    }
                    if queue.len() < least {
                        (least, since) = (queue.len(), Instant::now());
                    }
                }
                if since.elapsed() >= self.stall {
                    crate::trace("spotify: the speakers stopped taking sound");
                    line.fed.broken.store(true, Ordering::Relaxed);
                    continue 'line;
                }
                std::thread::sleep(Duration::from_millis(4));
            }
        }
    }
}

impl librespot_playback::audio_backend::Sink for SpotifySink {
    /// Each start (a song begun, or carried on after a pause) opens whatever the
    /// default speakers are by then.
    fn start(&mut self) -> librespot_playback::audio_backend::SinkResult<()> {
        self.reopened_unheard = false;
        self.reopen("starting").map_err(librespot_playback::audio_backend::SinkError::ConnectionRefused)
    }

    /// Lets what is queued play out, as rodio's sink did, then lets go of the speakers.
    fn stop(&mut self) -> librespot_playback::audio_backend::SinkResult<()> {
        self.reopened_unheard = false;
        if let Some(line) = self.line.take() {
            let since = Instant::now();
            while !line.fed.queue.locked().is_empty() && !line.gone(&*self.now) && since.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(10));
            }
            crate::trace("spotify: speakers closed");
        }
        Ok(())
    }

    fn write(&mut self, packet: librespot_playback::decoder::AudioPacket, converter: &mut librespot_playback::convert::Converter) -> librespot_playback::audio_backend::SinkResult<()> {
        use librespot_playback::audio_backend::SinkError;
        let samples = packet.samples().map_err(|e| SinkError::OnWrite(e.to_string()))?;
        self.put(&converter.f64_to_f32(samples)).map_err(SinkError::OnWrite)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librespot_playback::audio_backend::{Sink, SinkResult};
    use std::sync::mpsc;

    /// The device picked is played through only while it's there: none picked, or one
    /// unplugged (or renamed), is Windows' default, whatever is listed, never a panic.
    #[test]
    fn a_device_picked_but_not_there_falls_back_to_the_default() {
        let listed = [("Speakers", 0), ("Headphones", 1)];
        assert_eq!(pick_device("Headphones", listed), Some(1));
        assert_eq!(pick_device("", listed), None);
        assert_eq!(pick_device("USB DAC", listed), None);
        assert_eq!(pick_device("Headphones", []), None);
        assert_eq!(pick_device("", []), None);
        // (Names are matched whole: "Head" is no device.)
        assert_eq!(pick_device("Head", listed), None);
        // Listing the PC's devices never panics, with or without any.
        let _ = output_devices();
    }

    fn fed() -> Arc<Fed> {
        Fed::new()
    }

    type Name = Arc<Mutex<Option<&'static str>>>;

    fn named(name: &'static str) -> Name {
        Arc::new(Mutex::new(Some(name)))
    }

    /// A sink whose speakers are the `lines` given, in turn (none left: opening fails),
    /// and whose default device is the one named in `now`. It looks for a change of
    /// device every time, not once a second.
    fn sink(lines: Vec<Arc<Fed>>, now: Name, stall: Duration) -> (SpotifySink, Arc<AtomicU32>) {
        let opened = Arc::new(AtomicU32::new(0));
        let (count, mut lines, at_open) = (opened.clone(), lines.into_iter(), now.clone());
        let open = move || -> Result<Line, String> {
            count.fetch_add(1, Ordering::Relaxed);
            let mut line = Line::new(44_100, at_open.locked().map(Speakers::Named), None, lines.next().ok_or("No audio output device")?);
            line.watch.every = Duration::ZERO;
            Ok(line)
        };
        (SpotifySink { line: None, open: Box::new(open), now: Box::new(move || now.locked().map(Speakers::Named)), stall, reopened_unheard: false }, opened)
    }

    /// (A test's sink holds no real stream, so it may cross to another thread.)
    struct Sent(SpotifySink);
    unsafe impl Send for Sent {}

    /// Writes 441 frames on a thread of its own: an answer must come, whatever it is.
    fn write(sink: SpotifySink) -> (SinkResult<()>, SpotifySink) {
        let (tx, rx) = mpsc::channel();
        let sent = Sent(sink);
        std::thread::spawn(move || {
            let mut sent = sent;
            let packet = librespot_playback::decoder::AudioPacket::Samples(vec![0.25; 882]);
            let result = sent.0.write(packet, &mut librespot_playback::convert::Converter::new(None));
            let _ = tx.send((result.map_err(|e| e.to_string()), sent));
        });
        let (result, sent) = rx.recv_timeout(Duration::from_secs(10)).expect("the write hung");
        (result.map_err(librespot_playback::audio_backend::SinkError::OnWrite), sent.0)
    }

    fn fill(fed: &Fed) {
        fed.queue.locked().extend(std::iter::repeat(0.0).take(44_100));
    }

    #[test]
    fn a_stream_that_breaks_mid_write_is_opened_again() {
        let (first, second) = (fed(), fed());
        let (mut sink, opened) = sink(vec![first.clone(), second.clone()], named("Speakers"), Duration::from_secs(60));
        sink.start().unwrap();
        // The first speakers take nothing more, and a moment into the write they break.
        fill(&first);
        let breaking = first.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            breaking.broken.store(true, Ordering::Relaxed);
        });
        let (result, _sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        assert_eq!(second.queue.locked().len(), 882);
        assert_eq!(first.queue.locked().len(), 44_100);
    }

    #[test]
    fn a_write_fails_when_no_speakers_can_be_opened_again() {
        let first = fed();
        let (mut sink, opened) = sink(vec![first.clone()], named("Speakers"), Duration::from_secs(60));
        sink.start().unwrap();
        fill(&first);
        first.broken.store(true, Ordering::Relaxed);
        let (result, _sink) = write(sink);
        assert!(result.is_err());
        assert_eq!(opened.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn speakers_that_take_nothing_are_not_opened_again_for_ever() {
        // No speakers here ever take a sample or report an error, and each starts
        // empty, as really opened ones do: writes fill the first, which is given up
        // on; they fill the second, and then a write fails. A third is never opened.
        let lines = vec![fed(), fed(), fed(), fed()];
        let (mut sink, opened) = sink(lines.clone(), named("Speakers"), Duration::from_millis(50));
        sink.start().unwrap();
        let mut written = 0;
        let failed = loop {
            let (result, back) = write(sink);
            sink = back;
            if result.is_err() {
                break true;
            }
            written += 1;
            if written > 1000 {
                break false;
            }
        };
        assert!(failed, "writes went on being taken");
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        assert!(lines[2].queue.locked().is_empty());
        // Asked again, it fails again, still without opening more.
        let (result, mut sink) = write(sink);
        assert!(result.is_err());
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        // A stop and a start (as after librespot's pause) try afresh.
        sink.stop().unwrap();
        sink.start().unwrap();
        let (result, _sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!((opened.load(Ordering::Relaxed), lines[2].queue.locked().len()), (3, 882));
    }

    #[test]
    fn speakers_that_break_right_after_opening_unheard_end_the_write() {
        let lines = vec![fed(), fed(), fed()];
        let (mut sink, opened) = sink(lines.clone(), named("Speakers"), Duration::from_secs(60));
        sink.start().unwrap();
        lines[0].broken.store(true, Ordering::Relaxed);
        let (result, sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        // The ones opened in their place break before a sample of theirs was heard
        // (a start that fails a moment after it seemed to work).
        lines[1].broken.store(true, Ordering::Relaxed);
        let (result, _sink) = write(sink);
        assert!(result.is_err());
        assert_eq!(opened.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn speakers_that_were_heard_and_then_break_are_opened_again_each_time() {
        let lines = vec![fed(), fed(), fed()];
        let (mut sink, opened) = sink(lines.clone(), named("Speakers"), Duration::from_secs(60));
        sink.start().unwrap();
        lines[0].broken.store(true, Ordering::Relaxed);
        let (result, sink) = write(sink);
        assert!(result.is_ok());
        // The second played (its device took sound) before it broke in turn.
        lines[1].heard.store(true, Ordering::Relaxed);
        lines[1].broken.store(true, Ordering::Relaxed);
        let (result, _sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!((opened.load(Ordering::Relaxed), lines[2].queue.locked().len()), (3, 882));
    }

    #[test]
    fn a_new_default_device_is_opened_at_the_next_write() {
        let (first, second) = (fed(), fed());
        let now = named("Speakers");
        let (mut sink, opened) = sink(vec![first.clone(), second.clone()], now.clone(), Duration::from_secs(60));
        sink.start().unwrap();
        let (result, sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!((opened.load(Ordering::Relaxed), first.queue.locked().len()), (1, 882));
        // No stream error comes when only the default changes.
        *now.locked() = Some("Headphones");
        let (result, _sink) = write(sink);
        assert!(result.is_ok());
        assert!(first.broken.load(Ordering::Relaxed));
        assert_eq!((opened.load(Ordering::Relaxed), second.queue.locked().len()), (2, 882));
    }

    #[test]
    fn each_start_opens_the_speakers_afresh() {
        let (mut sink, opened) = sink(vec![fed(), fed()], Arc::new(Mutex::new(None)), Duration::from_secs(60));
        sink.start().unwrap();
        sink.stop().unwrap();
        assert!(sink.line.is_none());
        sink.start().unwrap();
        assert_eq!(opened.load(Ordering::Relaxed), 2);
        // With none left to open, a start says so.
        sink.stop().unwrap();
        assert!(sink.start().is_err());
    }

    #[test]
    fn only_another_name_counts_as_moved() {
        let (speakers, headphones) = (Speakers::Named("Speakers"), Speakers::Named("Headphones"));
        assert!(moved(Some(&speakers), Some(&headphones)));
        assert!(!moved(Some(&speakers), Some(&Speakers::Named("Speakers"))));
        // Speakers not known (then or now) are no change.
        assert!(!moved(None, Some(&headphones)));
        assert!(!moved(Some(&speakers), None));
        assert!(!moved(None, None));
    }

    /// macOS and Linux, where the system has no id for a device: picking another
    /// device, or going back to the system's, is other speakers; so is the system's
    /// default becoming another while none is picked.
    #[test]
    fn another_pick_or_another_default_is_other_speakers_without_an_id() {
        let asked = |picked: &str, default: Option<&str>| Asked { picked: picked.to_owned(), default: default.map(str::to_owned) };
        // Nothing picked: the system's default is followed, by its name.
        assert!(asked("", Some("MacBook Pro Speakers")).same(&asked("", Some("MacBook Pro Speakers"))));
        assert!(!asked("", Some("MacBook Pro Speakers")).same(&asked("", Some("AirPods"))));
        // (A name that can't be read just now is no change, as with speakers not known.)
        assert!(asked("", Some("MacBook Pro Speakers")).same(&asked("", None)));
        assert!(asked("", None).same(&asked("", Some("AirPods"))));
        // Another device picked, one picked for the first time, the pick let go of.
        assert!(!asked("USB DAC", None).same(&asked("AirPods", None)));
        assert!(!asked("", Some("default")).same(&asked("USB DAC", None)));
        assert!(!asked("USB DAC", None).same(&asked("", Some("default"))));
        // The same pick: the same speakers, whatever the system's default does meanwhile.
        assert!(asked("USB DAC", None).same(&asked("USB DAC", None)));
        assert!(asked("USB DAC", Some("default")).same(&asked("USB DAC", Some("AirPods"))));
    }

    /// The streams open again once the pick is another (`Watch::moved`, which they ask
    /// every second), on macOS and Linux as on Windows.
    #[cfg(not(windows))]
    #[test]
    fn the_watch_sees_another_device_picked() {
        let asked = |picked: &str, default: Option<&str>| Some(Speakers::Asked(Asked { picked: picked.to_owned(), default: default.map(str::to_owned) }));
        let mut watch = Watch::new(asked("", Some("default")));
        watch.every = Duration::ZERO;
        assert!(!watch.moved(|| asked("", Some("default"))));
        assert!(watch.moved(|| asked("USB DAC", None)));
        assert!(watch.moved(|| asked("", Some("Headphones"))));
        let mut picked = Watch::new(asked("USB DAC", None));
        picked.every = Duration::ZERO;
        assert!(!picked.moved(|| asked("USB DAC", None)));
        assert!(picked.moved(|| asked("", Some("default"))));
    }

    #[test]
    fn the_default_device_is_asked_about_once_a_second() {
        let mut watch = Watch::new(Some(Speakers::Named("Speakers")));
        watch.every = Duration::from_millis(150);
        // Just opened: not asked yet, whatever the answer would be.
        assert!(!watch.moved(|| panic!("asked too soon")));
        std::thread::sleep(Duration::from_millis(170));
        assert!(watch.moved(|| Some(Speakers::Named("Headphones"))));
        // Asked a moment ago: not again.
        assert!(!watch.moved(|| panic!("asked too soon")));
        std::thread::sleep(Duration::from_millis(170));
        assert!(!watch.moved(|| Some(Speakers::Named("Speakers"))));
        assert_eq!(Watch::new(None).every, Duration::from_secs(1));
    }

    #[test]
    fn resampling_keeps_the_length_and_the_level() {
        let mut out = Vec::new();
        let mut resample = Resample::new(48_000);
        // One second in two uneven blocks: the seam loses and adds nothing.
        resample.run(&vec![0.5; 2 * 30_000], &mut out);
        resample.run(&vec![0.5; 2 * 14_100], &mut out);
        assert!((out.len() as i64 - 2 * 48_000).abs() <= 4, "{}", out.len());
        assert!(out[4..].iter().all(|s| (s - 0.5).abs() < 1e-6));
        // The device's rate the same as Spotify's: every frame through, as it was.
        let (mut same, mut out) = (Resample::new(44_100), Vec::new());
        same.run(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6], &mut out);
        assert_eq!(out, [0.0, 0.0, 0.1, 0.2, 0.3, 0.4]);
    }

    /// A build no test drives has no faults to ask about: each answer is a constant,
    /// worked out when noobify is built, with nothing held or read behind it, and a
    /// frame is taken from the queue as it always was.
    #[cfg(not(feature = "e2e"))]
    #[test]
    fn a_build_no_test_drives_has_no_faults() {
        const HOOKS: fault::Hooks = fault::Hooks::now();
        const NEVER: bool = HOOKS.switched() || HOOKS.wedged();
        const OWN: u32 = HOOKS.rate(48_000);
        const _: () = { fault::opened("output", 48_000); fault::gave_up("spotify") };
        assert!(!NEVER);
        assert_eq!(OWN, 48_000);
        assert_eq!((std::mem::size_of::<fault::Hooks>(), std::mem::size_of::<fault::Pace>()), (0, 0));
        let mut queue: VecDeque<f32> = [0.1, 0.2, 0.3].into();
        let mut pace = HOOKS.pace(48_000);
        assert_eq!((pace.frame(&mut queue), pace.frame(&mut queue), pace.frame(&mut queue)), ((0.1, 0.2), (0.3, 0.0), (0.0, 0.0)));
        let mut out = [0.5f32; 4];
        assert!(!held(HOOKS, &mut out));
        assert_eq!(out, [0.5; 4]);
    }

    /// Faults of a test's own, so that no other test's speakers see them.
    #[cfg(feature = "e2e")]
    fn faults() -> &'static fault::Faults {
        Box::leak(Box::new(fault::Faults::new()))
    }

    /// A sink as `sink` makes, whose speakers see `faults` and are fed at the rate
    /// `faults` pretends (their own is 48 kHz), as `Line::open` opens them. With `device`,
    /// each has a device taking its sound (see `play`) until it is let go of. Gives the
    /// rates opened at, and each speakers' queue.
    #[cfg(feature = "e2e")]
    fn faulty(faults: &'static fault::Faults, device: bool, stall: Duration) -> (SpotifySink, Arc<Mutex<Vec<u32>>>, Arc<Mutex<Vec<Arc<Fed>>>>) {
        let (rates, lines) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
        let (opened, made) = (rates.clone(), lines.clone());
        let open = move || -> Result<Line, String> {
            let hooks = fault::Hooks::of(faults);
            let rate = hooks.rate(48_000);
            let fed = Fed::new();
            opened.locked().push(rate);
            made.locked().push(fed.clone());
            let mut line = Line::new(rate, Some(Speakers::Named("Speakers")), None, fed.clone());
            (line.watch.every, line.watch.hooks) = (Duration::ZERO, hooks);
            if device {
                let mut pace = hooks.pace(48_000);
                let fed = Arc::downgrade(&fed);
                std::thread::spawn(move || {
                    // (A tenth of a second each time: faster than a real device, so that
                    // only a wedged one ever keeps a write waiting.)
                    let mut out = [0.0f32; 9600];
                    while let Some(fed) = fed.upgrade().filter(|f| Arc::strong_count(f) > 2) {
                        play(&fed, &mut pace, hooks, &mut out, 2, false, &mut Vec::new());
                        drop(fed);
                        std::thread::sleep(Duration::from_millis(2));
                    }
                });
            }
            Ok(line)
        };
        (SpotifySink { line: None, open: Box::new(open), now: Box::new(|| Some(Speakers::Named("Speakers"))), stall, reopened_unheard: false }, rates, lines)
    }

    /// Writes until one fails (true) or `most` were taken (false).
    #[cfg(feature = "e2e")]
    fn write_until_failed(mut sink: SpotifySink, most: usize) -> (bool, SpotifySink) {
        for _ in 0..most {
            let (result, back) = write(sink);
            sink = back;
            if result.is_err() {
                return (true, sink);
            }
        }
        (false, sink)
    }

    /// `device-switch`: the speakers count as moved at once (as `Output::watch` asks, and
    /// `Line::gone`), whatever Windows says and without asking it; ones opened after it
    /// don't.
    #[cfg(feature = "e2e")]
    #[test]
    fn a_switch_a_test_asks_for_counts_as_the_default_device_changed() {
        let faults = faults();
        let mut watch = Watch::new(Some(Speakers::Named("Speakers")));
        watch.hooks = fault::Hooks::of(faults);
        assert!(!watch.moved(|| panic!("asked too soon")));
        assert_eq!(watch.hooks.rate(48_000), 48_000);
        faults.switch(16_000);
        assert!(watch.moved(|| panic!("Windows was asked")));
        assert_eq!(watch.hooks.rate(48_000), 16_000);
        let mut after = Watch::new(Some(Speakers::Named("Speakers")));
        after.hooks = fault::Hooks::of(faults);
        assert!(!after.moved(|| panic!("asked too soon")));
        // Back to the device's own rate: a change again.
        faults.switch(0);
        assert!(after.moved(|| panic!("Windows was asked")));
        assert_eq!(after.hooks.rate(44_100), 44_100);
    }

    /// `device-switch 16000` under Spotify's sound: the speakers are opened again, once,
    /// at the new rate, and the sound is brought to it.
    #[cfg(feature = "e2e")]
    #[test]
    fn a_switch_opens_spotifys_speakers_again_at_the_new_rate() {
        let faults = faults();
        let (mut sink, rates, lines) = faulty(faults, false, Duration::from_secs(60));
        sink.start().unwrap();
        let (result, sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(*rates.locked(), [48_000]);
        faults.switch(16_000);
        let (result, sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(*rates.locked(), [48_000, 16_000]);
        let lines = lines.locked().clone();
        assert!(lines[0].broken.load(Ordering::Relaxed));
        // 441 frames at 44.1 kHz are 160 at 16 kHz.
        let queued = lines[1].queue.locked().len() as i64;
        assert!((queued - 320).abs() <= 4, "{queued}");
        // Nothing more changed: the same speakers take the next write.
        let (result, _sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(*rates.locked(), [48_000, 16_000]);
        for rate in fault::RATES {
            faults.switch(rate);
            assert_eq!(fault::Hooks::of(faults).rate(48_000), rate);
        }
    }

    /// `device-wedge on`: speakers that played stop taking sound. They are opened again
    /// once; those take nothing either, and the write fails. No third is opened, however
    /// often it is asked. `device-wedge off`, and a stop and a start (as after librespot's
    /// pause): the sound is taken again.
    #[cfg(feature = "e2e")]
    #[test]
    fn wedged_speakers_end_the_write_after_one_more_try_and_come_back_unwedged() {
        let faults = faults();
        let (mut sink, rates, lines) = faulty(faults, true, Duration::from_millis(300));
        sink.start().unwrap();
        // Three seconds of sound, all taken by the device.
        let (failed, sink) = write_until_failed(sink, 300);
        assert!(!failed);
        assert_eq!(rates.locked().len(), 1);
        assert!(lines.locked()[0].heard.load(Ordering::Relaxed));
        faults.wedge(true);
        let (failed, sink) = write_until_failed(sink, 1000);
        assert!(failed, "writes went on being taken");
        assert_eq!(rates.locked().len(), 2);
        assert!(!lines.locked()[1].heard.load(Ordering::Relaxed));
        let (result, mut sink) = write(sink);
        assert!(result.is_err());
        assert_eq!(rates.locked().len(), 2);
        faults.wedge(false);
        sink.stop().unwrap();
        sink.start().unwrap();
        let (failed, _sink) = write_until_failed(sink, 300);
        assert!(!failed);
        assert_eq!(rates.locked().len(), 3);
        assert!(lines.locked()[2].heard.load(Ordering::Relaxed));
    }

    /// Unwedged before the speakers opened again were given up on: they play, and
    /// nothing fails.
    #[cfg(feature = "e2e")]
    #[test]
    fn speakers_unwedged_in_time_carry_on() {
        let faults = faults();
        let (mut sink, rates, lines) = faulty(faults, true, Duration::from_millis(300));
        sink.start().unwrap();
        faults.wedge(true);
        // The first take nothing: given up on, and others opened in their place.
        while rates.locked().len() < 2 {
            let (result, back) = write(sink);
            assert!(result.is_ok());
            sink = back;
        }
        faults.wedge(false);
        let (failed, _sink) = write_until_failed(sink, 300);
        assert!(!failed);
        assert_eq!(rates.locked().len(), 2);
        assert!(lines.locked()[1].heard.load(Ordering::Relaxed));
    }

    /// A wedged device is given silence and the queue is left as it is; unwedged, the
    /// queue is played.
    #[cfg(feature = "e2e")]
    #[test]
    fn a_wedged_device_takes_nothing_from_the_queue() {
        let faults = faults();
        let (hooks, fed) = (fault::Hooks::of(faults), fed());
        fed.queue.locked().extend([0.5; 8]);
        let mut pace = hooks.pace(48_000);
        faults.wedge(true);
        let mut out = [0.25f32; 4];
        assert!(held(hooks, &mut out));
        play(&fed, &mut pace, hooks, &mut out, 2, false, &mut Vec::new());
        assert_eq!((out, fed.queue.locked().len(), fed.heard.load(Ordering::Relaxed)), ([0.0; 4], 8, false));
        faults.wedge(false);
        assert!(!held(hooks, &mut out));
        play(&fed, &mut pace, hooks, &mut out, 2, false, &mut Vec::new());
        assert_eq!((out, fed.queue.locked().len(), fed.heard.load(Ordering::Relaxed)), ([0.5; 4], 4, true));
    }

    /// A song fed at the pretended rate plays at its own speed on the real device: a
    /// second of sound at 16 kHz lasts a second of a 48 kHz device's frames, at the
    /// level it had; at the device's own rate each frame passes as it is.
    #[cfg(feature = "e2e")]
    #[test]
    fn sound_at_a_pretended_rate_lasts_as_long_on_the_real_device() {
        for pretended in fault::RATES {
            let mut queue: VecDeque<f32> = std::iter::repeat(0.5).take(2 * pretended as usize).collect();
            let mut pace = fault::Pace::new(pretended, 48_000);
            let mut frames = Vec::new();
            while !queue.is_empty() {
                frames.push(pace.frame(&mut queue));
            }
            assert!((frames.len() as i64 - 48_000).abs() <= 4, "{pretended}: {}", frames.len());
            assert!(frames[4..].iter().all(|(l, r)| (l - 0.5).abs() < 1e-6 && (r - 0.5).abs() < 1e-6), "{pretended}");
        }
        let mut queue: VecDeque<f32> = [0.1, 0.2, 0.3, 0.4].into();
        let mut same = fault::Pace::new(48_000, 48_000);
        assert_eq!((same.frame(&mut queue), same.frame(&mut queue), same.frame(&mut queue)), ((0.1, 0.2), (0.3, 0.4), (0.0, 0.0)));
    }

    /// What Spotify's speakers play is given to the visualiser as `Output` gives its
    /// own: each frame in mono, also in a silent run; and nothing once the queue is
    /// empty.
    #[test]
    fn spotifys_sound_is_given_to_the_visualiser() {
        let (fed, hooks) = (fed(), fault::Hooks::now());
        let mut pace = hooks.pace(48_000);
        fed.queue.locked().extend([0.2, 0.4, -0.5, 0.1]);
        let (mut out, mut heard) = ([1.0f32; 8], Vec::new());
        play(&fed, &mut pace, hooks, &mut out, 2, true, &mut heard);
        assert_eq!(out, [0.0; 8]);
        assert_eq!(heard.len(), 2, "{heard:?}");
        assert!((heard[0] - 0.3).abs() < 1e-6 && (heard[1] + 0.2).abs() < 1e-6, "{heard:?}");
        // Nothing queued: nothing said.
        heard.clear();
        play(&fed, &mut pace, hooks, &mut out, 2, false, &mut heard);
        assert!(heard.is_empty());
    }

    /// What was played reaches the visualiser's tap as Spotify's, at the device's rate,
    /// and is taken from `heard`; with nothing played the tap is left as it was.
    #[test]
    fn what_was_played_is_handed_to_the_tap_and_cleared() {
        let mut tap = crate::viz::Tap::new();
        let now = Instant::now();
        let mut heard = vec![0.25f32; 16];
        hand(&mut tap, crate::viz::Source::Spotify, &mut heard, 44_100.0, now);
        assert!(heard.is_empty());
        assert_eq!(tap.fresh_at(now), Some((vec![0.25; 16], 44_100.0)));
        assert_eq!(tap.from(), Some(crate::viz::Source::Spotify));
        hand(&mut tap, crate::viz::Source::Output, &mut heard, 48_000.0, now + Duration::from_secs(1));
        assert_eq!(tap.from(), Some(crate::viz::Source::Spotify));
    }

    /// After the default device changes mid-song, the visualiser is fed by the speakers
    /// opened in its place, at their rate, and the ones before are let go of (with them
    /// their stream, so nothing of noobify's stays open on the old device).
    #[cfg(feature = "e2e")]
    #[test]
    fn after_a_switch_the_visualiser_is_fed_by_the_new_speakers_alone() {
        let faults = faults();
        let (mut sink, rates, lines) = faulty(faults, false, Duration::from_secs(60));
        sink.start().unwrap();
        let (mut tap, mut heard, mut out) = (crate::viz::Tap::new(), Vec::new(), [0.0f32; 64]);
        let begun = Instant::now();
        let mut device = |n: usize, rate: u32, at: Instant, tap: &mut crate::viz::Tap| {
            let (fed, hooks) = (lines.locked()[n].clone(), fault::Hooks::of(faults));
            play(&fed, &mut hooks.pace(rate), hooks, &mut out, 2, false, &mut heard);
            hand(tap, crate::viz::Source::Spotify, &mut heard, rate as f32, at)
        };
        let (result, sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(device(0, 48_000, begun, &mut tap), Some(crate::viz::Fed::Begun));
        assert_eq!(tap.fresh_at(begun).map(|(_, rate)| rate), Some(48_000.0));
        faults.switch(44_100);
        let (result, _sink) = write(sink);
        assert!(result.is_ok());
        assert_eq!(*rates.locked(), [48_000, 44_100]);
        // The old speakers are held by nothing but this test's own list of them.
        assert_eq!(Arc::strong_count(&lines.locked()[0]), 1);
        // The new ones feed the picture at once (no wait for the old to go stale), afresh.
        let at = begun + Duration::from_millis(10);
        assert_eq!(device(1, 44_100, at, &mut tap), Some(crate::viz::Fed::Begun));
        let (sound, rate) = tap.fresh_at(at).unwrap();
        assert_eq!((rate, sound.len()), (44_100.0, 32));
    }

    /// A test run is silent, unless it was told to be heard; a run that is no test
    /// run is never silenced, told or not.
    #[test]
    fn only_a_test_run_not_told_to_be_heard_is_silenced() {
        assert!(silenced(true, false));
        assert!(!silenced(true, true));
        assert!(!silenced(false, false));
        assert!(!silenced(false, true));
    }

    // ---- The two decks (crossfade) ----

    /// A song let go of (skipped past) before it took the speakers never takes them
    /// over from the one playing, nor opens them; one still wanted does.
    #[test]
    fn a_song_let_go_of_never_takes_the_speakers_over() {
        let stop = AtomicBool::new(true);
        assert!(Deck::claim(Lane::Main, &Arc::new(AtomicU32::new(0)), None, &stop).unwrap().is_none());
        let out = speakers();
        let a = deck(&out, 1, None);
        out.shared.decks.locked().primary.extend(level(10, 0.5));
        assert!(Deck::take_unless(out.clone(), 2, None, &stop).is_none());
        assert!(!a.gone() && a.waiting() == 10, "the song playing was let go of");
        assert_eq!(out.shared.decks.locked().primary_id, 1);
        let b = Deck::take_unless(out.clone(), 3, None, &AtomicBool::new(false)).expect("a song still wanted takes over");
        assert!(a.gone() && !b.gone());
    }

    /// The last frame queued, played, is no break in the sound; a frame asked for once
    /// nothing is queued is (and none while paused).
    #[test]
    fn the_last_frame_queued_is_no_break_in_the_sound() {
        let mut decks = Decks::new();
        decks.claim(1, None);
        decks.primary.extend(level(2, 0.5));
        let (mut pa, mut pb) = paces();
        let (mut gain, mut dry) = (1.0, 0);
        for _ in 0..2 {
            tick_counted(&mut decks, false, true, &mut dry, &mut gain, 1.0, &mut pa, &mut pb);
        }
        assert_eq!(dry, 0, "the chunk's last frame was counted as a break");
        tick_counted(&mut decks, false, true, &mut dry, &mut gain, 1.0, &mut pa, &mut pb);
        assert_eq!(dry, 1);
        tick_counted(&mut decks, false, false, &mut dry, &mut gain, 1.0, &mut pa, &mut pb);
        tick_counted(&mut decks, true, true, &mut dry, &mut gain, 0.0, &mut pa, &mut pb);
        assert_eq!(dry, 1, "counted before sound began, or while paused");
    }

    /// Song A playing (said to write from `from_ms` in), `frames` of it queued, each
    /// frame's left its own number (from `from_ms`'s frame) and its right one tenth.
    fn playing_from(decks: &mut Decks, from_ms: u32, frames: usize, rate: u32) {
        decks.claim(1, None);
        decks.ramp = RAMP;
        let first = (from_ms as u64 * rate as u64 / 1000) as usize;
        decks.origin(1, first as u64);
        for i in 0..frames {
            decks.primary.extend([(first + i) as f32, 0.1]);
        }
        decks.wrote(1, frames as u64);
    }

    /// A blend armed for a frame of the song playing begins on that very frame: the
    /// song coming is heard from its first frame the moment the one going reaches it,
    /// however many frames were asked for at a time, or when its sound was queued.
    #[test]
    fn an_armed_blend_begins_on_its_frame() {
        for mode in [TransitionMode::Fade, TransitionMode::BassSwap, TransitionMode::HardCut] {
            let rate = 48_000;
            let mut decks = Decks::new();
            let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
            playing_from(&mut decks, 10_000, rate as usize, rate);
            // Due 10.25 s into A (frame 492 000): armed 50 ms before.
            for _ in 0..(rate / 5) {
                decks.frame(&mut pa, &mut pb);
            }
            let spec = TransitionSpec::of(mode, 4_000).starting_at(Some(10_250));
            decks.claim(2, Some(Blend::of(spec, rate)));
            assert!(decks.pending.is_some() && decks.primary_id == 1, "{mode:?}: not armed");
            // Its sound queued (and said where from) after it was armed.
            decks.origin(2, 0);
            decks.queue_of(2).unwrap().extend(level(rate as usize, -0.5));
            decks.wrote(2, rate as u64);
            let mut n = 0;
            while decks.primary_id == 1 {
                assert!(decks.playhead().unwrap() <= 492_000, "{mode:?}: A played past its frame");
                decks.frame(&mut pa, &mut pb);
                n += 1;
                assert!(n < rate, "{mode:?}: never begun");
            }
            // Begun on A's frame 492 000, to the frame: 2 400 more of A's, then B's first
            // over A's 492 000 (A's next, 492 001, is the first it didn't play).
            assert_eq!(decks.read[0], (-0.5, -0.5), "{mode:?}: B's first frame");
            assert_eq!(n, 2_401, "{mode:?}: begun {} frames off", n as i64 - 2_401);
            match mode {
                TransitionMode::HardCut => assert!(decks.fading.is_none() && decks.primary_fade.is_none()),
                _ => assert_eq!(decks.fading.as_ref().unwrap().queue.front(), Some(&492_001.0), "{mode:?}"),
            }
            assert_eq!(decks.playhead(), Some(1), "{mode:?}: B's own count");
        }
    }

    /// Due already (or the song playing never said where it is), a blend begins at once.
    #[test]
    fn a_blend_due_already_begins_at_once() {
        let rate = 48_000;
        let mut decks = Decks::new();
        playing_from(&mut decks, 10_000, 1_000, rate);
        decks.claim(2, Some(Blend::of(TransitionSpec::of(TransitionMode::Fade, 4_000).starting_at(Some(9_000)), rate)));
        assert!(decks.pending.is_none() && decks.primary_id == 2);
        let mut decks = Decks::new();
        decks.claim(1, None);
        decks.primary.extend(level(1_000, 0.2));
        decks.claim(2, Some(Blend::of(TransitionSpec::of(TransitionMode::Fade, 4_000).starting_at(Some(60_000)), rate)));
        assert!(decks.pending.is_none() && decks.primary_id == 2, "nothing known of where A is: at once");
    }

    /// An armed start is called off cleanly: paused, it begins at once (both held where
    /// they are); sought, it takes over at once as a song started, the one before let go
    /// of; skipped, the song playing plays on as it was; the song playing ending first,
    /// the next takes over as it runs out, nothing left to blend with.
    #[test]
    fn an_armed_start_is_called_off_cleanly() {
        let rate = 48_000;
        let spec = || Some(TransitionSpec::of(TransitionMode::BassSwap, 4_000).starting_at(Some(60_000)));
        // Paused.
        let out = speakers();
        let a = deck(&out, 1, None);
        a.origin(1_000);
        assert!(a.write(&level(4_000, 0.3), || true));
        let b = deck(&out, 2, spec());
        assert!(b.write(&level(4_000, 0.4), || true) && !b.gone() && b.waiting() == 4_000);
        assert_eq!(out.shared.decks.locked().primary_id, 1, "not armed");
        b.pause(false);
        assert!(out.shared.decks.locked().pending.is_some(), "played on: still armed");
        b.pause(true);
        {
            let d = out.shared.decks.locked();
            assert!(d.pending.is_none() && d.primary_id == 2 && d.fading.as_ref().is_some_and(|f| f.id == 1) && d.shaper.is_some());
        }
        assert!(out.shared.paused.load(Ordering::Relaxed) && a.faded());
        // Sought.
        let out = speakers();
        let a = deck(&out, 1, None);
        a.origin(1_000);
        assert!(a.write(&level(4_000, 0.3), || true));
        let b = deck(&out, 2, spec());
        assert!(b.write(&level(4_000, 0.4), || true));
        b.clear();
        {
            let d = out.shared.decks.locked();
            assert!(d.pending.is_none() && d.primary_id == 2 && d.fading.is_none() && d.primary.is_empty() && !d.tail.is_empty());
        }
        assert!(a.gone() && !b.gone());
        // Skipped (the next let go of): A plays on, as it was.
        let out = speakers();
        let a = deck(&out, 1, None);
        a.origin(1_000);
        assert!(a.write(&level(4_000, 0.3), || true));
        let b = deck(&out, 2, spec());
        drop(b);
        {
            let d = out.shared.decks.locked();
            assert!(d.pending.is_none() && d.primary_id == 1 && d.primary.len() == 8_000 && d.fading.is_none());
        }
        // A ends first (all it had played): the next takes over as it runs dry.
        let out = speakers();
        let a = deck(&out, 1, None);
        a.origin(1_000);
        assert!(a.write(&level(100, 0.3), || true));
        let b = deck(&out, 2, spec());
        assert!(b.write(&level(4_000, 0.4), || true));
        out.shared.decks.locked().done = true;
        let (mut pa, mut pb) = paces();
        for _ in 0..101 {
            out.shared.decks.locked().frame(&mut pa, &mut pb);
        }
        {
            let d = out.shared.decks.locked();
            assert!(d.pending.is_none() && d.primary_id == 2 && d.primary_fade.is_none(), "taken over as A ran dry");
        }
        assert!(a.gone());
        // A let go of (its song ended, or the player let it go) before the frame.
        let out = speakers();
        let a = deck(&out, 1, None);
        a.origin(1_000);
        assert!(a.write(&level(4_000, 0.3), || true));
        let b = deck(&out, 2, spec());
        assert!(b.write(&level(4_000, 0.4), || true));
        drop(a);
        let d = out.shared.decks.locked();
        assert!(d.pending.is_none() && d.primary_id == 2 && d.primary.len() == 8_000);
        drop(d);
        let _ = rate;
    }

    /// Asked where in a blend isn't a number, every way gives the blend's start (numbers
    /// all, the songs as they are), never gains and corners that aren't. And Overlap's
    /// carve keeps under half the speakers' rate, as the other ways' filters do: at a
    /// rate so low that its corner is past it, it stays a filter that holds, and what
    /// it gives stays sound.
    #[test]
    fn shape_and_overlap_carve_stay_finite_on_nan_and_low_sample_rates() {
        for mode in TransitionMode::ALL {
            let (out, rise) = shape(mode, f32::NAN);
            for mix in [out, rise] {
                assert!([mix.gain, mix.lows, mix.sweep, mix.hz, mix.q, mix.mid].iter().all(|x| x.is_finite()), "{mode:?}: {mix:?}");
            }
            let (out0, rise0) = shape(mode, 0.0);
            assert_eq!((out.bands(), rise.bands(), out.whole()), (out0.bands(), rise0.bands(), true), "{mode:?}");
            assert_eq!((shape(mode, f32::INFINITY).1.bands(), shape(mode, f32::NEG_INFINITY).0.bands()), ((1.0, 1.0), (1.0, 1.0)), "{mode:?}");
        }
        for rate in [0u32, 1, 2, 8, 100, 280, 500, 559, 560, 561, 600, 623, 1_000, 8_000, 44_100, 48_000] {
            let mut sh = Shaper::new(TransitionMode::Overlap, rate).unwrap();
            let Filters::Carve { g, .. } = &sh.filters else { panic!("no carve") };
            let most = (std::f64::consts::PI * 0.45).tan();
            assert!(g.is_finite() && *g > 0.0 && *g <= most + 1e-9, "at {rate} Hz: g = {g}");
            if rate >= 623 {
                assert!((g - (std::f64::consts::PI * CARVE_HZ as f64 / rate as f64).tan()).abs() < 1e-12, "at {rate} Hz: the carve moved");
            }
            // A second of a song through the blend, both decks: sound, and no louder.
            let n = rate.max(200) as usize;
            let mut peak = 0.0f32;
            for i in 0..n {
                let t = i as f32 / n as f32;
                let x = if (i / 3) % 2 == 0 { 0.5 } else { -0.5 };
                let (ol, or) = sh.outgoing(x, -x, t);
                let (il, ir) = sh.incoming(x, -x, t);
                assert!([ol, or, il, ir].iter().all(|y| y.is_finite()), "at {rate} Hz, frame {i}");
                peak = [ol, or, il, ir].iter().fold(peak, |p, y| p.max(y.abs()));
            }
            assert!(peak <= 1.0, "at {rate} Hz: the carve rang up to {peak}");
        }
    }

    /// The loudest frame of a `Rise` over `ms` into a song at full scale, a tone where
    /// the sweep rings most (its corner halfway), the song going ending `a_secs` in.
    fn rise_peak(rate: u32, ms: u32, a_secs: f32) -> f32 {
        let mut decks = Decks::new();
        let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
        decks.claim(1, None);
        decks.ramp = RAMP;
        decks.primary.extend(sine(a_secs, 440.0, rate, 1.0));
        // (All of the song going is queued: its end.)
        decks.done = true;
        decks.claim(2, Some(Blend::of(TransitionSpec::of(TransitionMode::Rise, ms), rate)));
        decks.primary.extend(sine(ms as f32 / 1000.0 + 0.5, shape(TransitionMode::Rise, 0.5).1.hz, rate, 1.0));
        let mut peak = 0.0f32;
        let mut alone = false;
        for _ in 0..(rate as u64 * (ms as u64 + 200) / 1000) {
            let (l, r) = decks.frame(&mut pa, &mut pb);
            assert!(l.is_finite() && r.is_finite());
            alone |= decks.fading.is_none() && decks.primary_fade.is_some();
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert_eq!(alone, a_secs * 1000.0 < ms as f32, "the song going ended {a_secs} s in, of {ms} ms");
        assert!(decks.fading.is_none() && decks.primary_fade.is_none() && decks.shaper.is_none());
        peak
    }

    /// The song going ending before its `Rise` is through (its tail shorter than the
    /// blend), the next still comes in through its ringing sweep: its peaks are rounded
    /// off all the same, as while both play, never past full scale.
    #[test]
    fn early_deck_a_eof_during_rise_never_clips() {
        let mut worst = (0.0f32, 0, 0.0);
        for rate in [44_100, 48_000] {
            for a_secs in [0.05, 0.5, 1.5, 2.5] {
                let peak = rise_peak(rate, 4_000, a_secs);
                assert!(peak > 0.9, "at {rate}, {a_secs} s: rounded off too far ({peak})");
                if peak > worst.0 {
                    worst = (peak, rate, a_secs);
                }
            }
            // (As with both there all through.)
            let whole = rise_peak(rate, 4_000, 5.0);
            assert!(whole <= 1.0 && whole > 0.9, "at {rate}: {whole}");
        }
        assert!(worst.0 <= 1.0, "at {}, the song going ending {} s into its Rise: clipped at {:.4}", worst.1, worst.2, worst.0);
    }

    /// Two songs at full scale, their sound all edges (two frames up, two down), blended
    /// over a tempo glide: read between their frames, the curve through them overshoots
    /// them by up to a quarter, at the blend's ends too, where one song is all but alone
    /// and nothing else rounds the sum off. Never past full scale, either way it glides.
    #[test]
    fn glided_fade_catmull_rom_never_exceeds_full_scale() {
        let mut worst = (0.0f32, TransitionMode::Fade, 0, 0.0);
        for rate in [44_100u32, 48_000] {
            for r in [GLIDE_MIN, 0.97, 1.03, GLIDE_MAX] {
                for mode in [TransitionMode::Fade, TransitionMode::BassSwap] {
                    let edges = |frames: usize| (0..frames).flat_map(|i| { let x = if i % 4 < 2 { 1.0 } else { -1.0 }; [x, -x] }).collect::<Vec<f32>>();
                    let mut decks = Decks::new();
                    let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
                    decks.claim(1, None);
                    decks.ramp = RAMP;
                    decks.primary.extend(edges(4 * rate as usize));
                    let blend = Blend::of(TransitionSpec::of(mode, 2_000).glide(Some(r)), rate);
                    assert!(blend.glide.is_some());
                    decks.claim(2, Some(blend));
                    decks.primary.extend(edges(4 * rate as usize));
                    let (mut peak, mut read) = (0.0f32, 0.0f32);
                    for n in 0..blend.frames + rate as u64 / 10 {
                        let (l, rr) = decks.frame(&mut pa, &mut pb);
                        assert!(l.is_finite() && rr.is_finite(), "frame {n}");
                        read = read.max(decks.read[0].0.abs()).max(decks.read[1].0.abs());
                        peak = peak.max(l.abs()).max(rr.abs());
                    }
                    assert!(decks.glide.is_none() && decks.primary_fade.is_none());
                    assert!(read > 1.2, "{mode:?} at {rate}, {r}: the curve never overshot ({read})");
                    if peak > worst.0 {
                        worst = (peak, mode, rate, r);
                    }
                }
            }
        }
        assert!(worst.0 <= 1.0, "{:?} at {}, gliding at {}: clipped at {:.4}", worst.1, worst.2, worst.3, worst.0);
    }

    /// A sample that isn't a number (a damaged file's, as the decoder gives it) never
    /// reaches the decks: the decoder's sound is taken as silence there. And one that
    /// did get into a blend's filters or the equaliser is gone with its frame: the
    /// sound after it comes out as it would have, not as silence (or noise) until the
    /// speakers are opened again.
    #[test]
    fn nan_decoded_sample_never_poisons_shaper_or_eq_permanently() {
        // The decoder: not a number, nothing.
        let bytes: Vec<u8> = [0.25f32, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 1e30].iter().flat_map(|x| x.to_le_bytes()).collect();
        let mut got = [9.0f32; 6];
        crate::youtube::pcm_samples(&bytes, &mut got);
        assert_eq!(got, [0.25, 0.0, 0.0, 0.0, -1.0, 1e30]);
        let rate = 48_000u32;
        let mut gains = [0.0; 10];
        (gains[1], gains[5], gains[8]) = (6.0, -4.0, 3.0);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
            for mode in [TransitionMode::BassSwap, TransitionMode::Overlap, TransitionMode::Rise] {
                // The same blend twice, one with a bad frame in each song a quarter in.
                let run = |poison: bool| {
                    let mut decks = Decks::new();
                    let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
                    let mut eq = crate::eq::tests::tuned(&gains, rate as f32);
                    decks.claim(1, None);
                    decks.ramp = RAMP;
                    let mut a = sine(2.0, 440.0, rate, 0.4);
                    let mut b = sine(2.0, 554.0, rate, 0.4);
                    if poison {
                        (a[2 * 12_000], b[2 * 12_000 + 1]) = (bad, bad);
                    }
                    decks.primary.extend(a);
                    decks.claim(2, Some(Blend::of(TransitionSpec::of(mode, 1_000), rate)));
                    decks.primary.extend(b);
                    let heard: Vec<(f32, f32)> = (0..rate as usize + 4_800).map(|_| {
                        let (l, r) = decks.frame(&mut pa, &mut pb);
                        eq.run(l, r)
                    }).collect();
                    assert!(crate::eq::tests::clean(&eq), "{mode:?}, {bad}: the equaliser's memory kept it");
                    heard
                };
                let (clean, hurt) = (run(false), run(true));
                // Half a second on (the filters rung out), the sound is as it would be.
                for (n, (c, h)) in clean.iter().zip(&hurt).enumerate().skip(36_000) {
                    assert!(h.0.is_finite() && h.1.is_finite(), "{mode:?}, {bad}: frame {n} is {h:?}");
                    assert!((c.0 - h.0).abs() < 1e-3 && (c.1 - h.1).abs() < 1e-3, "{mode:?}, {bad}: frame {n} is {h:?}, not {c:?}");
                }
                assert!(hurt[36_000..].iter().any(|h| h.0.abs() > 0.1), "{mode:?}, {bad}: silent after it");
            }
        }
        // The equaliser alone (no blend): the same.
        let mut eq = crate::eq::tests::tuned(&gains, rate as f32);
        eq.run(f32::NAN, f32::INFINITY);
        assert!(crate::eq::tests::clean(&eq));
        let (l, r) = eq.run(0.25, -0.25);
        assert!(l.is_finite() && r.is_finite() && l != 0.0 && r != 0.0);
    }

    /// A deck waiting for room in a full queue (speakers that take nothing more, or a
    /// song armed to take over, its queue full until its frame comes) still sees the
    /// speakers change: its wait ends at once, for it to open the new ones, rather than
    /// going on until a seek or a skip.
    #[test]
    fn write_polls_watch_while_buffer_full_so_device_switch_unblocks_wedged_deck() {
        for armed in [false, true] {
            let out = speakers();
            let now = Arc::new(Mutex::new("Speakers"));
            {
                let mut watch = out.watch.locked();
                (watch.opened, watch.every, watch.now) = (Some(Speakers::Named("Speakers")), Duration::from_millis(20), Some(now.clone()));
            }
            let a = deck(&out, 1, None);
            a.origin(1_000);
            let b = armed.then(|| deck(&out, 2, Some(TransitionSpec::of(TransitionMode::Fade, 4_000).starting_at(Some(60_000)))));
            let waiting = b.as_ref().unwrap_or(&a);
            // Its queue full (nothing takes from it: no device behind these speakers).
            while waiting.waiting() < out.room as u64 / 2 {
                assert!(waiting.write(&level(2_048, 0.2), || true));
            }
            let began = Instant::now();
            assert!(!waiting.write(&level(2_048, 0.2), || began.elapsed() > Duration::from_millis(60)), "written to a full queue");
            assert!(!waiting.broken());
            let (said, heard) = std::sync::mpsc::channel();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let began = Instant::now();
                    let wrote = waiting.write(&level(2_048, 0.2), || began.elapsed() > Duration::from_secs(20));
                    let _ = said.send((wrote, began.elapsed()));
                });
                std::thread::sleep(Duration::from_millis(100));
                assert!(heard.try_recv().is_err(), "armed: {armed}: not waiting for room");
                *now.locked() = "Headphones";
                let (wrote, _) = heard.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("armed: {armed}: still waiting 5 s after the speakers changed"));
                assert!(!wrote);
            });
            assert!(waiting.broken(), "armed: {armed}: the change wasn't seen");
        }
    }

    /// The speakers go away while the next song is armed to take over (the queue moved on
    /// to it already, see `player::Engine::crossfade_begin`): whichever of the two asks
    /// for the new ones first, the next song gets them, and the one it was to take over
    /// from never does (it played on alone, unheard of by the player, the next silent
    /// for good). With no song armed (the next let go of), the one playing plays on.
    #[test]
    fn pending_deck_device_switch_does_not_let_superseded_deck_steal_reopen() {
        let volume = Arc::new(AtomicU32::new(1f32.to_bits()));
        let spec = || Some(TransitionSpec::of(TransitionMode::BassSwap, 4_000).starting_at(Some(60_000)));
        let on = |out: &Arc<Output>, id: u64, fade: Option<TransitionSpec>| {
            let mut d = deck(out, id, fade);
            d.lane = Lane::Preview;
            d
        };
        // (The new speakers, found open: no device is opened by a test.)
        let fresh = || {
            let new = speakers();
            *PREVIEW_MIXER.locked() = Arc::downgrade(&new);
            new
        };
        for a_first in [true, false] {
            let old = speakers();
            let mut a = on(&old, 1, None);
            a.origin(1_000);
            assert!(a.write(&level(4_000, 0.3), || true));
            let mut b = on(&old, 2, spec());
            assert!(b.write(&level(4_000, 0.4), || true));
            assert!(old.shared.decks.locked().pending.is_some() && old.shared.decks.locked().primary_id == 1, "not armed");
            old.shared.broken.store(true, Ordering::Relaxed);
            let new = fresh();
            assert!(a.broken() && b.broken() && !a.faded() && !b.faded() && a.superseded() && !b.superseded());
            if a_first {
                assert_eq!(a.reopen(&volume), Ok(false), "the song taken over from took the new speakers");
                assert_eq!(new.shared.decks.locked().primary_id, 0);
            }
            assert_eq!(b.reopen(&volume), Ok(true), "the next song didn't get the new speakers");
            assert_eq!(new.shared.decks.locked().primary_id, 2);
            assert_eq!(a.reopen(&volume), Ok(false), "the song taken over from took the new speakers back");
            assert_eq!(new.shared.decks.locked().primary_id, 2);
            assert!(!b.gone() && b.write(&level(100, 0.4), || true), "the next song doesn't play on the new speakers");
            drop((a, b));
        }
        // The next song let go of (skipped) before the speakers went: the one playing is
        // taken over from by none, and plays on through the new ones.
        let old = speakers();
        let mut a = on(&old, 1, None);
        a.origin(1_000);
        assert!(a.write(&level(4_000, 0.3), || true));
        drop(on(&old, 2, spec()));
        old.shared.broken.store(true, Ordering::Relaxed);
        let new = fresh();
        assert!(!a.superseded());
        assert_eq!(a.reopen(&volume), Ok(true));
        assert_eq!(new.shared.decks.locked().primary_id, 1);
        drop(a);
        *PREVIEW_MIXER.locked() = std::sync::Weak::new();
    }

    /// A kick drum's thump, as a test hears it: a smooth bump `0.6` high, 33 frames wide.
    fn kicks(frames: usize, every: f64, lead: f64) -> Vec<f32> {
        let mut v = vec![0.0f32; frames];
        let mut c = lead;
        while c < frames as f64 + 16.0 {
            let lo = (c - 16.0).ceil().max(0.0) as usize;
            let hi = ((c + 16.0).floor() as usize).min(frames.saturating_sub(1));
            for (i, x) in v.iter_mut().enumerate().take(hi + 1).skip(lo) {
                *x += 0.6 * 0.5 * (1.0 + (std::f64::consts::PI * (i as f64 - c) / 16.0).cos()) as f32;
            }
            c += every;
        }
        v
    }

    /// Where the thumps are in `x` (frames, to a fraction: each peak's parabola).
    fn thumps(x: &[f32]) -> Vec<f64> {
        let mut at = Vec::new();
        for i in 1..x.len().saturating_sub(1) {
            if x[i] > 0.3 && x[i] >= x[i - 1] && x[i] > x[i + 1] {
                let (a, b, c) = (x[i - 1] as f64, x[i] as f64, x[i + 1] as f64);
                let d = a - 2.0 * b + c;
                at.push(i as f64 + if d.abs() > 1e-12 { 0.5 * (a - c) / d } else { 0.0 });
            }
        }
        at
    }

    /// 122 into 128 BPM, beat-locked over 16 beats by a glide (the next song in at
    /// 122/128 of its speed): every kick of each lands with the other's, within 2 ms, at
    /// t = 0, through t = 0.5 (the eighth) to t = 1 (the sixteenth, the blend's last
    /// frame); after it, the next plays at its own speed, frame for frame; and nothing is
    /// past full scale or not a number.
    #[test]
    fn a_tempo_glide_keeps_two_songs_kicks_together() {
        let rate = 44_100u32;
        let (pa_f, pb_f) = (rate as f64 * 60.0 / 122.0, rate as f64 * 60.0 / 128.0);
        let r = 122.0f64 / 128.0;
        let stretch = glide_stretch(r);
        let fade_ms = (16.0 * pb_f * stretch / rate as f64 * 1000.0).round() as u32;
        let spec = TransitionSpec::of(TransitionMode::Fade, fade_ms).glide(Some(r as f32));
        assert_eq!(spec.tempo_glide, Some(r as f32));
        let blend = Blend::of(spec, rate);
        let lead = 40.0;
        let mut decks = Decks::new();
        let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
        decks.claim(1, None);
        decks.ramp = RAMP;
        let a = kicks(30 * rate as usize, pa_f, lead);
        decks.primary.extend(a.iter().flat_map(|&k| [k, 0.0]));
        decks.claim(2, Some(blend));
        let b = kicks(30 * rate as usize, pb_f, lead);
        // (Its right: its frame's own number, to tell it is read frame for frame after.)
        decks.primary.extend(b.iter().enumerate().flat_map(|(i, &k)| [k, i as f32 * 1e-6]));
        let total = blend.frames as usize;
        let (mut heard_a, mut heard_b, mut half, mut out) = (Vec::new(), Vec::new(), None, Vec::new());
        for n in 0..total + rate as usize {
            let before = decks.glide.as_ref().map(|g| g.t);
            let (l, rr) = decks.frame(&mut pa, &mut pb);
            assert!(l.is_finite() && rr.is_finite() && l.abs() <= 1.0 && rr.abs() <= 1.0, "frame {n}: {l}, {rr}");
            out.push((l, rr));
            if n < total {
                heard_b.push(decks.read[0].0);
                heard_a.push(decks.read[1].0);
            }
            if before.is_some_and(|t| t < 0.5) && decks.glide.as_ref().is_some_and(|g| g.t >= 0.5) {
                half = Some(n as f64);
            }
        }
        let ms = |frames: f64| frames * 1000.0 / rate as f64;
        let (ka, kb) = (thumps(&heard_a), thumps(&heard_b));
        assert!(ka.len() >= 16 && kb.len() >= 16, "{} and {} kicks heard", ka.len(), kb.len());
        for k in 0..16 {
            assert!(ms((ka[k] - kb[k]).abs()) <= 2.0, "kick {k}: {:.2} ms apart", ms(ka[k] - kb[k]));
        }
        // t = 0: the first kicks where they were queued; t = 0.5: the eighth; t = 1: the
        // sixteenth, at the blend's end (each `lead` frames of the next's in).
        assert!(ms((kb[0] - lead / r).abs()) <= 2.0, "t = 0: {:.2} ms off", ms(kb[0] - lead / r));
        let half = half.expect("halfway");
        for k in [&ka, &kb] {
            assert!(ms((k[8] - half).abs()) <= 2.0, "t = 0.5: the eighth kick {:.2} ms off", ms(k[8] - half));
        }
        let kb_all = thumps(&out[..].iter().map(|f| f.0).collect::<Vec<_>>());
        let end = kb_all.iter().find(|&&f| f > total as f64 - 200.0).copied().unwrap();
        assert!(ms((end - (total as f64 + lead)).abs()) <= 2.0, "t = 1: the sixteenth kick {:.2} ms off", ms(end - total as f64 - lead));
        // After the blend: its own speed, every frame its next.
        assert!(decks.glide.is_none() && decks.primary_fade.is_none());
        let after: Vec<f64> = out[total + 10..].iter().map(|f| f.1 as f64 * 1e6).collect();
        for w in after.windows(2) {
            assert!((w[1] - w[0] - 1.0).abs() < 0.2 && (w[1] - w[1].round()).abs() < 0.2, "not frame for frame after the glide: {w:?}");
        }
    }

    /// Crossfade turned off a second into a 12 s blend (plain, shaped, beat-locked): the
    /// blend is over within a tenth of a second, the song going gone and the next at its
    /// own speed and full, and the sound never steps on the way.
    #[test]
    fn set_crossfade_zero_mid_blend_cancels_active_fading_deck() {
        let rate = 48_000u32;
        for (mode, glide) in [(TransitionMode::Fade, None), (TransitionMode::Fade, Some(0.95f32)), (TransitionMode::Fade, Some(1.05)), (TransitionMode::BassSwap, None)] {
            let blend = Blend::of(TransitionSpec::of(mode, 12_000).glide(glide), rate);
            let mut decks = Decks::new();
            let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
            decks.claim(1, None);
            decks.ramp = RAMP;
            decks.primary.extend(level(14 * rate as usize, 0.5));
            decks.claim(2, Some(blend));
            decks.primary.extend(level(14 * rate as usize, 0.5));
            let mut last = 0.0;
            for _ in 0..rate {
                last = decks.frame(&mut pa, &mut pb).0;
            }
            // Left alone, it is still blending 9 s on (the defect: that, with crossfade off).
            assert!(decks.fading.is_some() && decks.primary_fade.is_some() && decks.glide.is_some() == glide.is_some());
            decks.hurry(rate as u64 / 10);
            let mut step = 0.0f32;
            for n in 0..rate as usize / 10 + 2 {
                let l = decks.frame(&mut pa, &mut pb).0;
                // (The filters of a shaped blend settle as fast as they sweep: a little more.)
                step = step.max((l - last).abs());
                last = l;
                assert!(l.is_finite() && l.abs() <= 1.0, "{mode:?} {glide:?}: frame {n}: {l}");
            }
            assert!(decks.fading.is_none() && decks.primary_fade.is_none() && decks.glide.is_none() && decks.shaper.is_none(), "{mode:?} {glide:?}: still blending a tenth of a second on");
            assert!(step < 0.02, "{mode:?} {glide:?}: stepped by {step}");
            let alone = decks.frame(&mut pa, &mut pb).0;
            assert!((alone - 0.5).abs() < 1e-3, "{mode:?} {glide:?}: the next song at {alone}");
            // (One whose place is past its length, which nothing leaves it at: left as it
            // is too, not taken for one with frames beyond counting left.)
            let mut odd = Decks::new();
            odd.primary_fade = Some((10, 5, FadeCurve::default()));
            odd.hurry(rate as u64 / 10);
            assert_eq!(odd.primary_fade.map(|(pos, total, _)| (pos, total)), Some((10, 5)));
            // (One nearly over already is left as it is.)
            let mut decks = Decks::new();
            decks.claim(1, None);
            decks.primary.extend(level(rate as usize, 0.5));
            decks.claim(2, Some(Blend::of(TransitionSpec::of(mode, 50).glide(glide), rate)));
            let held = (decks.primary_fade, decks.glide.as_ref().map(|g| g.k));
            decks.hurry(rate as u64 / 10);
            assert_eq!((decks.primary_fade, decks.glide.as_ref().map(|g| g.k)), held);
        }
    }

    /// As a tempo glide ends and the next song is read frame for frame again, where it
    /// is in its sound never steps (by up to half a frame, set on the nearest: a tick):
    /// through the hand-back a bright tone bends no more than it does anywhere.
    #[test]
    fn tempo_glide_handoff_has_no_half_sample_click() {
        let rate = 48_000u32;
        let mut worst = (0.0f64, 0.0, 0);
        for r in [0.94f32, 0.953, 0.97, 1.02, 1.047, 1.06] {
            for ms in [1_000u32, 1_337, 2_000] {
                let blend = Blend::of(TransitionSpec::of(TransitionMode::Fade, ms).glide(Some(r)), rate);
                let total = blend.frames as usize;
                let mut decks = Decks::new();
                let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
                decks.claim(1, None);
                decks.ramp = RAMP;
                // (The song going silent: only the one coming is heard.)
                decks.primary.extend(level(total + rate as usize, 0.0));
                decks.claim(2, Some(blend));
                decks.primary.extend(sine(ms as f32 / 1000.0 + 1.0, 3_000.0, rate, 0.5));
                let heard: Vec<f64> = (0..total + 4_800).map(|_| decks.frame(&mut pa, &mut pb).0 as f64).collect();
                assert!(decks.glide.is_none() && decks.primary_fade.is_none() && decks.carry_n == 0);
                let bend = |x: &[f64]| x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f64::max);
                // (At its own speed, well after: as much as the tone itself bends.)
                let smooth = bend(&heard[total + 2_400..]);
                let across = bend(&heard[total - 64..total + 64]);
                assert!(smooth > 0.01, "nothing heard");
                if across / smooth > worst.0 {
                    worst = (across / smooth, r, ms);
                }
            }
        }
        assert!(worst.0 <= 1.15, "gliding at {} over {} ms: {:.3} times a smooth tone's bend at the hand-back", worst.1, worst.2, worst.0);
    }

    /// The glide's length: none for no glide, and the next song's own sound stretched
    /// by as much as its slower (or faster) start makes it.
    #[test]
    fn a_glide_stretches_its_blend_as_its_tempos_say() {
        assert!((glide_stretch(1.0) - 1.0).abs() < 1e-12);
        // (∫ dt / (r + (1 − r)·ease) by many small steps.)
        for r in [0.94, 0.953_125, 1.03, 1.06] {
            let n = 200_000;
            let sum: f64 = (0..n).map(|i| {
                let t = (i as f64 + 0.5) / n as f64;
                1.0 / (r + (1.0 - r) * t * t * (3.0 - 2.0 * t))
            }).sum::<f64>() / n as f64;
            assert!((glide_stretch(r) - sum).abs() < 1e-9, "{r}");
        }
        // Kept within ±6%, and none so near one it's no glide.
        let spec = TransitionSpec::of(TransitionMode::BassSwap, 6_000);
        assert_eq!(spec.glide(Some(0.9)).tempo_glide, Some(GLIDE_MIN));
        assert_eq!(spec.glide(Some(1.2)).tempo_glide, Some(GLIDE_MAX));
        assert_eq!(spec.glide(Some(1.0002)).tempo_glide, None);
        assert_eq!(TransitionSpec::of(TransitionMode::HardCut, 0).glide(Some(0.97)).tempo_glide, None);
        assert_eq!(TransitionSpec::of(TransitionMode::Auto, 6_000).mode, TransitionMode::Fade);
    }

    fn paces() -> (fault::Pace, fault::Pace) {
        (fault::Hooks::now().pace(48_000), fault::Hooks::now().pace(48_000))
    }

    /// Speakers with no device behind them, for what the decks do (no stream: the
    /// callback is `tick`, driven by the test).
    fn speakers() -> Arc<Output> {
        let shared = Arc::new(Shared { decks: Mutex::new(Decks::new()), paused: AtomicBool::new(false), broken: AtomicBool::new(false), volume: Arc::new(AtomicU32::new(1f32.to_bits())), dry: AtomicU64::new(0), begun: AtomicBool::new(false) });
        Arc::new(Output { shared, rate: 48_000, room: 48_000 * 2 / 5, watch: Mutex::new(Watch::new(None)), close: None, holder: None })
    }

    fn deck(out: &Arc<Output>, id: u64, fade: Option<TransitionSpec>) -> Deck {
        Deck::take(out.clone(), id, fade)
    }

    /// `frames` stereo frames of a steady level.
    fn level(frames: usize, at: f32) -> Vec<f32> {
        vec![at; frames * 2]
    }

    /// The equal-power curve keeps the blend's power whole all the way through (no dip
    /// halfway), and starts and ends where the songs are, without a jump.
    #[test]
    fn an_equal_power_fade_keeps_its_power_and_never_jumps() {
        let curve = FadeCurve::EqualPower;
        assert_eq!(curve.gains(0.0), (1.0, 0.0));
        let (out, rise) = curve.gains(1.0);
        assert!(out.abs() < 1e-6 && (rise - 1.0).abs() < 1e-6);
        let steps = 48_000;
        let mut last = curve.gains(0.0);
        for i in 0..=steps {
            let (out, rise) = curve.gains(i as f32 / steps as f32);
            assert!((out * out + rise * rise - 1.0).abs() < 1e-6, "power {} at {i}", out * out + rise * rise);
            // (A step a frame never more than the slope of a quarter sine allows.)
            assert!((out - last.0).abs() < 1e-4 && (rise - last.1).abs() < 1e-4, "a jump at {i}");
            last = (out, rise);
        }
        // Flat where each song is alone: the outgoing at the start, the incoming at the end.
        assert!(1.0 - curve.gains(0.001).0 < 1e-5 && 1.0 - curve.gains(0.999).1 < 1e-5);
        // (Outside 0..1 it holds at its ends.)
        assert_eq!(curve.gains(-1.0), curve.gains(0.0));
        assert_eq!(curve.gains(2.0), curve.gains(1.0));
        assert_eq!(TransitionSpec::crossfade(6_000).frames(48_000), 288_000);
    }

    /// Two songs at full scale blended never go past full scale: where they overlap,
    /// the sum's peaks are rounded off; a song alone is left exactly as it is.
    #[test]
    fn two_loud_songs_blended_never_clip() {
        let out = speakers();
        let a = deck(&out, 1, None);
        let fade = TransitionSpec::crossfade(100); // 4800 frames
        let wave = |n: usize, hz: f32| (0..n).flat_map(|i| { let x = (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin(); [x, x] }).collect::<Vec<f32>>();
        out.shared.decks.locked().primary.extend(wave(6_000, 440.0));
        let b = deck(&out, 2, Some(fade));
        out.shared.decks.locked().primary.extend(wave(6_000, 554.0));
        let (mut pa, mut pb) = paces();
        let mut decks = out.shared.decks.locked();
        let mut peak = 0.0f32;
        for _ in 0..4_800 {
            let (l, r) = decks.frame(&mut pa, &mut pb);
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak <= 1.0, "clipped at {peak}");
        assert!(peak > 0.9, "rounded off too far ({peak})");
        assert!(decks.fading.is_none(), "still fading after its fade");
        // The song alone again: untouched.
        let x = decks.primary[0];
        assert_eq!(decks.frame(&mut pa, &mut pb).0, x);
        drop(decks);
        drop((a, b));
    }

    /// Paused (and faded out), both decks are held where they are, fades too; played
    /// on, they carry on from there together.
    #[test]
    fn a_pause_holds_both_decks_together() {
        let out = speakers();
        let a = deck(&out, 1, None);
        assert!(a.write(&level(20_000, 0.5), || true));
        let b = deck(&out, 2, Some(TransitionSpec::crossfade(1_000)));
        assert!(b.write(&level(20_000, 0.5), || true));
        assert!(a.faded() && !a.gone() && !b.gone());
        let (mut pa, mut pb) = paces();
        let mut decks = out.shared.decks.locked();
        let mut gain = 1.0;
        for _ in 0..100 {
            assert!(tick(&mut decks, false, &mut gain, 1.0, &mut pa, &mut pb).is_some());
        }
        // Paused: the gain glides down, then nothing moves.
        while tick(&mut decks, true, &mut gain, 0.0, &mut pa, &mut pb).is_some() {}
        let held = (decks.primary.len(), decks.fading.as_ref().map(|f| (f.queue.len(), f.fade_pos)), decks.primary_fade);
        for _ in 0..10_000 {
            assert!(tick(&mut decks, true, &mut gain, 0.0, &mut pa, &mut pb).is_none());
        }
        assert_eq!((decks.primary.len(), decks.fading.as_ref().map(|f| (f.queue.len(), f.fade_pos)), decks.primary_fade), held, "a deck moved while paused");
        // Played on: both move again, in step.
        assert!(tick(&mut decks, false, &mut gain, 1.0, &mut pa, &mut pb).is_some());
        assert_eq!(decks.primary.len(), held.0 - 2);
        assert_eq!(decks.fading.as_ref().map(|f| f.fade_pos), held.1.map(|(_, at)| at + 1));
        drop(decks);
        drop((a, b));
    }

    /// A seek or skip (`clear`) lets go of both decks at once, faded out over a few ms
    /// rather than cut, and the sound after it fades in.
    #[test]
    fn a_clear_lets_go_of_both_decks_without_a_click() {
        let out = speakers();
        let a = deck(&out, 1, None);
        assert!(a.write(&level(4_000, 0.8), || true));
        let b = deck(&out, 2, Some(TransitionSpec::crossfade(1_000)));
        assert!(b.write(&level(4_000, 0.8), || true));
        let (mut pa, mut pb) = paces();
        for _ in 0..1_000 {
            out.shared.decks.locked().frame(&mut pa, &mut pb);
        }
        b.clear();
        assert!(a.gone() && a.faded(), "the song fading out still plays");
        assert_eq!((b.waiting(), a.waiting()), (0, 0));
        let mut decks = out.shared.decks.locked();
        assert!(decks.fading.is_none() && decks.primary_fade.is_none());
        assert!(decks.tail.len() <= RAMP * 2);
        // What was let go of fades down to nothing, a small step at a time.
        let mut last = decks.frame(&mut pa, &mut pb).0;
        while !decks.tail.is_empty() {
            let (l, _) = decks.frame(&mut pa, &mut pb);
            assert!((l - last).abs() < 0.02, "a click: {last} to {l}");
            last = l;
        }
        assert!(last.abs() < 0.02);
        // The sound after the cut rises from silence.
        decks.primary.extend(level(RAMP * 2, 0.8));
        let first = decks.frame(&mut pa, &mut pb).0;
        assert!(first < 0.01, "the sound after a cut came in at {first}");
        drop(decks);
        // Written to once let go of, a deck takes nothing.
        assert!(!a.write(&level(10, 0.5), || true));
        drop((a, b));
    }

    /// The song fading out that comes to its end empties and is over, its fade or not,
    /// while the song playing plays on without a break.
    #[test]
    fn a_song_fading_out_that_ends_drains_without_holding_the_next_up() {
        let out = speakers();
        let a = deck(&out, 1, None);
        assert!(a.write(&level(500, 0.3), || true));
        let b = deck(&out, 2, Some(TransitionSpec::crossfade(1_000)));
        assert!(b.write(&level(4_000, 0.3), || true));
        out.shared.decks.locked().fading.as_mut().unwrap().done = true;
        let (mut pa, mut pb) = paces();
        for _ in 0..500 {
            out.shared.decks.locked().frame(&mut pa, &mut pb);
        }
        assert!(a.gone() && a.faded(), "a song ended and emptied still fades");
        assert!(!b.gone());
        assert_eq!(b.waiting(), 3_500, "the song playing held up");
        // Its fade-in goes on to the end.
        assert!(out.shared.decks.locked().primary_fade.is_some());
        a.drain(|| false);
        drop((a, b));
    }

    /// A deck that takes over without a fade lets the one before go at once (it is
    /// gone, not fading); one let go of (dropped) gives its place up, leaving the
    /// deck fading under it alone.
    #[test]
    fn a_deck_taken_over_from_plays_no_more() {
        let out = speakers();
        let a = deck(&out, 1, None);
        assert!(a.write(&level(100, 0.3), || true));
        let b = deck(&out, 2, None);
        assert!(a.gone() && !a.faded());
        assert!(!a.write(&level(10, 0.3), || true));
        assert!(b.write(&level(100, 0.3), || true));
        // B blended into by C, then C let go of: B fades on alone.
        let c = deck(&out, 3, Some(TransitionSpec::crossfade(500)));
        assert!(b.faded() && !b.gone());
        drop(c);
        assert!(!b.gone());
        assert_eq!(out.shared.decks.locked().primary_id, 0);
        // A fade into nothing (no song playing) is no fade.
        drop(b);
        let d = deck(&out, 4, Some(TransitionSpec::crossfade(500)));
        assert!(out.shared.decks.locked().primary_fade.is_none() && out.shared.decks.locked().fading.is_none());
        // Only the song playing pauses the speakers.
        let e = deck(&out, 5, Some(TransitionSpec::crossfade(500)));
        d.pause(true);
        assert!(!out.shared.paused.load(Ordering::Relaxed));
        e.pause(true);
        assert!(out.shared.paused.load(Ordering::Relaxed));
        drop((d, e));
    }

    /// `secs` of a stereo sine at `hz`, `amp` high, from its zero.
    fn sine(secs: f32, hz: f32, rate: u32, amp: f32) -> Vec<f32> {
        (0..(secs * rate as f32) as usize).flat_map(|i| {
            let x = (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin() * amp;
            [x, x]
        }).collect()
    }

    /// Song A (`a_hz`) playing a moment, then song B (`b_hz`) taking over in the way
    /// `mode` over `ms`, played through to after the hand-over: every frame heard.
    fn hand_over(mode: TransitionMode, rate: u32, ms: u32, (a_hz, b_hz): (f32, f32), amp: f32) -> Vec<(f32, f32)> {
        let mut decks = Decks::new();
        let (mut pa, mut pb) = (fault::Hooks::now().pace(rate), fault::Hooks::now().pace(rate));
        decks.claim(1, None);
        decks.ramp = RAMP;
        decks.primary.extend(sine(2.0, a_hz, rate, amp));
        let mut heard = Vec::new();
        for _ in 0..rate / 10 {
            heard.push(decks.frame(&mut pa, &mut pb));
        }
        decks.claim(2, Some(Blend::of(TransitionSpec::of(mode, ms), rate)));
        decks.primary.extend(sine(2.0, b_hz, rate, amp));
        for _ in 0..(rate as u64 * (ms as u64 + 200) / 1000) {
            heard.push(decks.frame(&mut pa, &mut pb));
        }
        assert!(decks.fading.is_none() && decks.primary_fade.is_none() && decks.shaper.is_none(), "{mode:?}: still handing over after it");
        heard
    }

    /// Every way, at either usual rate, gives sound (never a NaN or an infinity), and two
    /// songs at full scale handed over never go past it.
    #[test]
    fn every_way_stays_finite_and_within_full_scale() {
        for rate in [44_100, 48_000] {
            for mode in TransitionMode::ALL {
                let heard = hand_over(mode, rate, 1_000, (440.0, 554.0), 1.0);
                assert!(heard.iter().all(|(l, r)| l.is_finite() && r.is_finite()), "{mode:?} at {rate}");
                let peak = heard.iter().fold(0.0f32, |p, (l, r)| p.max(l.abs()).max(r.abs()));
                assert!(peak <= 1.0, "{mode:?} at {rate} clipped at {peak}");
                assert!(peak > 0.85, "{mode:?} at {rate} rounded off too far ({peak})");
            }
        }
    }

    /// Each way moves from one song to the other smoothly: its gains have no jump
    /// anywhere (at its start, between its stages, at its end), and start and end where
    /// the songs alone are; heard, slow waves through it never step.
    #[test]
    fn every_way_moves_without_a_step() {
        for mode in TransitionMode::ALL {
            let (out, rise) = shape(mode, 0.0);
            assert_eq!(out.bands(), (1.0, 1.0), "{mode:?} doesn't start with the song going whole");
            assert_eq!(rise.bands(), (0.0, 0.0), "{mode:?} doesn't start silent");
            let (out, rise) = shape(mode, 1.0);
            assert!(out.bands().0.abs() < 1e-6 && out.bands().1.abs() < 1e-6, "{mode:?} doesn't end with the song gone");
            assert!(rise.gain == 1.0 && rise.whole(), "{mode:?} doesn't end on the next song as it is: {rise:?}");
            assert!(shape(mode, 0.0).0.whole() && shape(mode, 0.0).0.gain == 1.0, "{mode:?} doesn't start on the song going as it is");
            let steps = 10_000;
            let mut last = shape(mode, 0.0);
            for i in 1..=steps {
                let now = shape(mode, i as f32 / steps as f32);
                for (a, b) in [(last.0, now.0), (last.1, now.1)] {
                    let d = [a.gain - b.gain, a.lows - b.lows, a.sweep - b.sweep, a.q - b.q, a.mid - b.mid, (a.hz / b.hz).ln()].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                    assert!(d < 0.003, "{mode:?} jumps by {d} at {}", i as f32 / steps as f32);
                }
                last = now;
            }
            // Heard: waves slow enough that any step in the gains would show.
            for rate in [44_100, 48_000] {
                let heard = hand_over(mode, rate, 500, (5.0, 7.0), 0.5);
                let most = heard.windows(2).map(|w| (w[1].0 - w[0].0).abs()).fold(0.0f32, f32::max);
                assert!(most < 0.004, "{mode:?} at {rate} steps by {most}");
            }
        }
    }

    /// The loudest a tone of `hz` comes out of a deck shaped at `t` (once its filters
    /// have settled).
    fn through(mode: TransitionMode, incoming: bool, t: f32, hz: f32) -> f32 {
        let rate = 48_000;
        let mut sh = Shaper::new(mode, rate).unwrap();
        let wave = sine(1.0, hz, rate, 1.0);
        let mut peak = 0.0f32;
        for (i, x) in wave.chunks(2).enumerate() {
            let (l, _) = if incoming { sh.incoming(x[0], x[1], t) } else { sh.outgoing(x[0], x[1], t) };
            if i > rate as usize / 2 {
                peak = peak.max(l.abs());
            }
        }
        peak
    }

    /// Bass Swap keeps the lows apart: before the swap only the next song's highs come
    /// in, after it only the song going's highs are left; at the swap the lows trade.
    #[test]
    fn bass_swap_keeps_the_lows_apart() {
        let bass = |incoming, t| through(TransitionMode::BassSwap, incoming, t, 80.0);
        let highs = |incoming, t| through(TransitionMode::BassSwap, incoming, t, 2_000.0);
        assert!(bass(true, 0.40) < 0.05, "the next song's bass came in early: {}", bass(true, 0.40));
        assert!(highs(true, 0.40) > 0.9, "the next song's highs held back: {}", highs(true, 0.40));
        assert!(bass(false, 0.70) < 0.05, "the bass going stayed: {}", bass(false, 0.70));
        assert!(highs(false, 0.70) > 0.8, "the highs going left early: {}", highs(false, 0.70));
        // Before the swap the song going's bass is whole; after it, the next song's.
        // (Just past the swap, the next song is still a touch tucked down.)
        assert!(bass(false, 0.44) > 0.95 && bass(true, 0.56) > 0.9, "{} {}", bass(false, 0.44), bass(true, 0.56));
        // Halfway through the swap each has about half its power (of both tucked down).
        let (o, i) = (bass(false, 0.50), bass(true, 0.50));
        let power = (o * o + i * i) / (TUCK * TUCK);
        assert!((power - 1.0).abs() < 0.15, "the swap's power {power}");
        // Around the swap both are tucked down, but not before or after it.
        assert!(highs(false, 0.50) < 0.86 && highs(false, 0.50) > 0.8, "no tuck: {}", highs(false, 0.50));
        assert!(highs(true, 0.40) > 0.92 && highs(true, 0.70) > 0.85);
    }

    /// Bass Swap never notches a tone near its corner: where a deck's lows are whole
    /// it is exactly its gain (no crossover mixed against the sound as it is, so nothing
    /// cancels), and between the two decks the lows are always there.
    #[test]
    fn bass_swap_has_no_notch_at_its_corner() {
        for hz in [180.0, 220.0] {
            for i in 0..=40 {
                let t = i as f32 / 40.0;
                let (o, n) = (through(TransitionMode::BassSwap, false, t, hz), through(TransitionMode::BassSwap, true, t, hz));
                let both = (o * o + n * n).sqrt();
                assert!(both > 0.70, "a notch at {hz} Hz, t {t}: {o} going, {n} coming");
                let (out, rise) = shape(TransitionMode::BassSwap, t);
                for (deck, heard) in [(out, o), (rise, n)] {
                    if deck.lows == 1.0 {
                        assert!((heard - deck.gain).abs() < 0.01, "a whole deck at {hz} Hz, t {t}: {heard} not {}", deck.gain);
                    }
                }
            }
        }
        // Halfway in a stage's kill, its lows are lower but never gone (the old
        // crossover cancelled to nothing there).
        let rate = 48_000;
        for lows in [0.1, 0.25, 0.5, 0.75, 0.9] {
            let mut sh = Shaper::new(TransitionMode::BassSwap, rate).unwrap();
            let mix = DeckMix { lows, ..DeckMix::dry(1.0) };
            let wave = sine(1.0, 220.0, rate, 1.0);
            let peak = wave.chunks(2).enumerate().map(|(i, x)| (i, sh.run(0, mix, x[0], x[1]).0)).filter(|(i, _)| *i > rate as usize / 2).fold(0.0f32, |p, (_, y)| p.max(y.abs()));
            assert!(peak > 0.45, "a notch with lows at {lows}: {peak}");
        }
    }

    /// Each shaped way is the sound exactly where the songs are alone: the one going at
    /// the start, the one coming at the end, whatever its filters went through between.
    #[test]
    fn every_shaped_way_is_bit_for_bit_at_its_ends() {
        let wave = sine(0.2, 330.0, 48_000, 0.9);
        for mode in [TransitionMode::BassSwap, TransitionMode::Overlap, TransitionMode::Rise] {
            let mut sh = Shaper::new(mode, 48_000).unwrap();
            for x in wave.chunks(2) {
                assert_eq!(sh.outgoing(x[0], x[1], 0.0), (x[0], x[1]), "{mode:?}");
            }
            for x in wave.chunks(2) {
                sh.incoming(x[0], x[1], 0.5);
            }
            for x in wave.chunks(2) {
                assert_eq!(sh.incoming(x[0], x[1], 1.0), (x[0], x[1]), "{mode:?}");
            }
            assert_eq!(sh.overlap(0.0), 0.0, "{mode:?} rounds off the song going alone");
        }
        // Only the filters a way needs.
        assert!(Shaper::new(TransitionMode::Fade, 48_000).is_none() && Shaper::new(TransitionMode::HardCut, 48_000).is_none());
        assert!(matches!(Shaper::new(TransitionMode::BassSwap, 48_000).unwrap().filters, Filters::LowKill { .. }));
        assert!(matches!(Shaper::new(TransitionMode::Overlap, 48_000).unwrap().filters, Filters::Carve { .. }));
        assert!(matches!(Shaper::new(TransitionMode::Rise, 48_000).unwrap().filters, Filters::Sweep(_)));
    }

    /// Rise sweeps the next song's high-pass down evenly in pitch (held high at first),
    /// resonant halfway and plain at both ends; the song going's sweeps up, its bass
    /// gone before the drop; and two songs at full scale through it never clip.
    #[test]
    fn rise_sweeps_down_in_pitch_and_washes_the_song_going_out() {
        let at = |t: f32| shape(TransitionMode::Rise, t);
        assert!((at(0.0).1.hz - RISE_FROM_HZ).abs() < 0.5 && (at(1.0).1.hz - RISE_TO_HZ).abs() < 0.01);
        let mut last = at(0.0);
        for i in 1..=100 {
            let t = i as f32 / 100.0;
            let now = at(t);
            assert!(now.1.hz < last.1.hz, "the sweep down turned back at {t}");
            assert!(now.0.hz >= last.0.hz, "the wash up turned back at {t}");
            // Evenly in pitch along t^1.4.
            let octaves = (RISE_FROM_HZ / now.1.hz).log2() / (RISE_FROM_HZ / RISE_TO_HZ).log2();
            assert!((octaves - t.powf(1.4)).abs() < 1e-3, "off its curve at {t}");
            last = now;
        }
        // Held high at first: under a fifth of the way down in pitch at 30%.
        assert!(at(0.3).1.hz > 1_000.0, "{}", at(0.3).1.hz);
        assert!((at(0.5).1.q - (BUTTERWORTH_Q + 1.15)).abs() < 1e-3 && at(0.0).1.q == BUTTERWORTH_Q);
        assert!((at(0.92).0.hz - WASH_TO_HZ).abs() < 0.5 && at(0.12).0.hz == RISE_TO_HZ);
        // Heard: resonant halfway, at its corner.
        let (mid, hz) = (at(0.5).1, at(0.5).1.hz);
        assert!(through(TransitionMode::Rise, true, 0.5, hz) > mid.gain * 1.5, "no resonance");
        // The song going loses its bass long before it is gone.
        let (lo, hi) = (through(TransitionMode::Rise, false, 0.8, 60.0), through(TransitionMode::Rise, false, 0.8, 4_000.0));
        assert!(lo < hi * 0.05 && hi > at(0.8).0.gain * 0.9, "the bass going stayed: {lo} against {hi}");
        assert!(through(TransitionMode::Rise, false, 0.05, 60.0) > 0.95, "the song going thinned at once");
        for rate in [44_100, 48_000] {
            for pair in [(440.0, 450.0), (110.0, 450.0), (60.0, 2_000.0)] {
                let heard = hand_over(TransitionMode::Rise, rate, 2_000, pair, 1.0);
                let peak = heard.iter().fold(0.0f32, |p, (l, r)| p.max(l.abs()).max(r.abs()));
                assert!(peak <= 1.0, "Rise at {rate} with {pair:?} clipped at {peak}");
            }
        }
    }

    /// The fade, taken along its S-curve, leaves and lands more gently than a plain
    /// quarter sine, its power whole all the way.
    #[test]
    fn a_fade_leaves_and_lands_gently() {
        let curve = FadeCurve::EqualPower;
        for t in [0.02, 0.05, 0.1] {
            let plain = t * std::f32::consts::FRAC_PI_2;
            assert!(curve.gains(t).0 > plain.cos(), "left as fast as a plain fade at {t}");
            assert!(curve.gains(1.0 - t).1 > plain.cos(), "landed as fast as a plain fade at {t}");
        }
        assert!((curve.gains(0.5).0 - curve.gains(0.5).1).abs() < 1e-6, "not even halfway");
    }

    /// Overlap keeps both songs whole across its plateau, a touch tucked down (fuller
    /// than a fade's halfway), the song going's low-mids carved out under the next.
    #[test]
    fn overlap_is_full_and_carves_out_the_mud() {
        let (going, coming) = (through(TransitionMode::Overlap, false, 0.6, 4_000.0), through(TransitionMode::Overlap, true, 0.4, 440.0));
        for g in [going, coming] {
            assert!((0.80..=0.92).contains(&g), "the plateau at {g}");
            assert!(g > std::f32::consts::FRAC_1_SQRT_2 + 0.05, "no fuller than a fade: {g}");
        }
        let carved = through(TransitionMode::Overlap, false, 0.6, CARVE_HZ) / going;
        assert!((0.70..=0.82).contains(&carved), "the low-mids at {carved}");
        // The next song's low-mids are left alone.
        assert!((through(TransitionMode::Overlap, true, 0.4, CARVE_HZ) - coming).abs() < 0.01);
        // No carve or tuck before the plateau begins to come in.
        assert!((through(TransitionMode::Overlap, false, 0.0, CARVE_HZ) - 1.0).abs() < 1e-3);
    }

    /// Rise brings the next song in thin (its lows held off), filling out to the whole
    /// of it by the end.
    #[test]
    fn rise_comes_in_thin_and_fills_out() {
        let at = |t, hz| through(TransitionMode::Rise, true, t, hz);
        assert!(at(0.1, 80.0) < at(0.1, 4_000.0) * 0.2, "lows {} against highs {}", at(0.1, 80.0), at(0.1, 4_000.0));
        assert!(at(0.3, 80.0) < at(0.3, 4_000.0) * 0.5);
        assert!((at(1.0, 80.0) - 1.0).abs() < 0.01 && (at(1.0, 4_000.0) - 1.0).abs() < 0.01, "not whole at the end");
        // Overlap keeps the song going there most of the way (a touch tucked down over
        // its plateau, see `overlap_is_full_and_carves_out_the_mud`).
        let held = |incoming, t| through(TransitionMode::Overlap, incoming, t, 4_000.0);
        assert!((0.80..=0.92).contains(&held(false, 0.6)) && (0.80..=0.92).contains(&held(true, 0.4)), "{} {}", held(false, 0.6), held(true, 0.4));
    }

    /// A hard cut is no blend, however long it was asked to be: the song going fades out
    /// over a few ms, the next is there at once.
    #[test]
    fn a_hard_cut_is_no_blend() {
        let spec = TransitionSpec::of(TransitionMode::HardCut, 8_000);
        assert_eq!(spec.fade_secs, 0.0);
        assert_eq!(TransitionSpec::crossfade(6_000), TransitionSpec::of(TransitionMode::Fade, 6_000));
        let out = speakers();
        let a = deck(&out, 1, None);
        assert!(a.write(&level(4_000, 0.8), || true));
        let b = deck(&out, 2, Some(spec));
        assert!(a.gone() && !a.faded());
        let decks = out.shared.decks.locked();
        assert!(decks.fading.is_none() && decks.shaper.is_none() && decks.tail.len() <= RAMP * 2);
        drop(decks);
        drop((a, b));
    }
}
