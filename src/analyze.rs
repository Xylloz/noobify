//! What a song sounds like at its two edges, read once from its file and kept: its
//! real length, where its music starts and where it dies away, its tempo and beat grid
//! (with the bar's downbeat) at its start and at its end, how much bass and energy each
//! edge has, and its key on the Camelot wheel. From two such readings, `auto_plan`
//! picks how the one hands over to the other (see `transitions::TransitionMode`), and
//! times the blend so both songs' downbeats meet where the blend's shape asks them to
//! (see `output::shape`); `flow_score` says how well one song follows another.
//!
//! Only the edges are decoded (the first `INTRO_SECS` and the last `OUTRO_SECS`, mono at
//! `SR`), each read down to a few compact envelopes and let go of before the next, so a
//! song is never held whole in memory. Everything is local: the song's own file, by
//! noobify's own ffmpeg, with no window and nothing asked of the network.
//!
//! The readings are kept in `analysis.json` (one small entry a song), by the song's
//! cache key, with the file's size and `SCHEMA_VERSION`: a song changed on disk, or
//! read by an older way of reading, is read again; any other is read once ever.

use crate::transitions::{TransitionEdge, TransitionMode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// How songs are read: a reading kept by an older one is read again.
pub const SCHEMA_VERSION: u32 = 1;

/// The rate the edges are decoded at (Hz, mono).
pub const SR: u32 = 11_025;
/// How much of a song's start is read (s).
const INTRO_SECS: u32 = 35;
/// How much of a song's end is read (s).
const OUTRO_SECS: u32 = 45;

/// The loudness envelope's step (samples: ≈20 ms).
const RMS_HOP: usize = 220;
/// The spectra's length and step (samples: ≈93 ms, ≈11.6 ms).
const FFT_N: usize = 1024;
const FFT_HOP: usize = 128;
/// The fine onset envelope's step (samples: ≈2.9 ms), for beat phase.
const FINE_HOP: usize = 32;
/// What the fine envelope's onsets are read over (samples: ≈32 ms).
const RISE_WINDOW: usize = 352;
/// The chromagram's spectra (samples: ≈186 ms long, every ≈93 ms).
const CHROMA_N: usize = 2048;
const CHROMA_HOP: usize = 1024;

const MIN_BPM: f32 = 60.0;
const MAX_BPM: f32 = 180.0;
/// Tempo confidence two songs both need to have their beats locked together.
pub const LOCK_CONF: f32 = 0.35;
/// Key confidence two songs both need for their keys to count.
const KEY_CONF: f32 = 0.3;

/// Below this (−60 dBFS) is silence, however quiet the song.
const ABS_FLOOR: f32 = 0.001;
/// Dead air at the start: under −40 dB of the song's body (a quiet intro is not).
const DEAD_IN: f32 = 0.01;
/// The dying tail at the end: under −28 dB of the song's body.
const DEAD_OUT: f32 = 0.0398;
/// The most of a song's tail ever called dead (ms).
const MAX_TAIL_MS: u32 = 25_000;
/// How much of each edge counts for its bass and energy (ms).
const EDGE_WINDOW_MS: f64 = 16_000.0;
/// An edge whose share of power under 180 Hz is at least this has strong bass...
const STRONG_BASS: f32 = 0.35;
/// ...and under this, little.
const WEAK_BASS: f32 = 0.2;

fn ms(samples: f64) -> f64 {
    samples * 1000.0 / SR as f64
}

#[cfg(test)]
fn samples(ms: f64) -> f64 {
    ms * SR as f64 / 1000.0
}

/// A decoded sample as the reading takes it: nothing where it isn't a number, and kept
/// within ±16 (far past full scale), so no sum of its squares can overflow.
fn sample(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-16.0, 16.0) } else { 0.0 }
}

/// To three places, so the reading stays small in the file.
fn r3(x: f32) -> f32 {
    (x * 1000.0).round() / 1000.0
}

/// One song's reading (see the module's notes). Times are from the song's start (ms).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackAnalysis {
    /// How it was read (`SCHEMA_VERSION`).
    #[serde(rename = "v")]
    pub schema: u32,
    #[serde(rename = "len")]
    pub length_ms: u32,
    /// How loud its music is, as a rule (the 75th percentile of its 20 ms loudness).
    #[serde(rename = "rms")]
    pub body_rms: f32,
    /// The dead air before its music.
    #[serde(rename = "ti")]
    pub trim_in_ms: u32,
    /// The dead (or dying) tail after its music, back from its end.
    #[serde(rename = "to")]
    pub trim_out_ms: u32,
    #[serde(rename = "bpm", skip_serializing_if = "Option::is_none")]
    pub bpm: Option<f32>,
    /// How sure that tempo is (0 to 1).
    #[serde(rename = "bc")]
    pub bpm_conf: f32,
    /// Its first downbeat (or strong beat) once its music starts.
    #[serde(rename = "ib", skip_serializing_if = "Option::is_none")]
    pub intro_beat_ms: Option<u32>,
    /// Its last downbeat (or strong beat) before its tail.
    #[serde(rename = "ob", skip_serializing_if = "Option::is_none")]
    pub outro_beat_ms: Option<u32>,
    /// The downbeat its bass comes in on, after a build; its first downbeat where it
    /// comes in whole at once.
    #[serde(rename = "dr", skip_serializing_if = "Option::is_none")]
    pub intro_drop_ms: Option<u32>,
    /// How clear its bars' downbeats are (0 to 1).
    #[serde(rename = "dc")]
    pub bar_conf: f32,
    /// Its share of power under 180 Hz, over its last `EDGE_WINDOW_MS` of music...
    #[serde(rename = "obs")]
    pub outro_bass: f32,
    /// ...and its first.
    #[serde(rename = "ibs")]
    pub intro_bass: f32,
    /// How loud its last `EDGE_WINDOW_MS` of music are, against its body...
    #[serde(rename = "oe")]
    pub outro_energy: f32,
    /// ...and its first.
    #[serde(rename = "ie")]
    pub intro_energy: f32,
    /// It starts at full at once, with no soft lead-in.
    #[serde(rename = "co")]
    pub intro_cold_open: bool,
    /// It ends at full, on a hit, rather than dying away.
    #[serde(rename = "ab")]
    pub outro_abrupt: bool,
    /// Its key on the Camelot wheel: 0..12 are 1A..12A (minor), 12..24 are 1B..12B.
    #[serde(rename = "key", skip_serializing_if = "Option::is_none")]
    pub camelot: Option<u8>,
    #[serde(rename = "kc")]
    pub key_conf: f32,
}

impl TrackAnalysis {
    /// Its tempo, where it is known: a number above none (a reading kept in a damaged
    /// file may say anything, and nothing is planned by what isn't a number).
    fn tempo(&self) -> Option<f64> {
        self.bpm.filter(|b| b.is_finite() && *b > 0.0).map(|b| b as f64)
    }

    /// One beat (ms), where its tempo is known.
    pub fn beat_ms(&self) -> Option<f64> {
        self.tempo().map(|b| 60_000.0 / b)
    }
}

/// How many Camelot keys there are: 0..12 are 1A..12A, 12..24 are 1B..12B.
const CAMELOT_KEYS: u8 = 24;

/// A Camelot key as read, or none for a number that is no key (a damaged reading's).
fn camelot(c: Option<u8>) -> Option<u8> {
    c.filter(|c| *c < CAMELOT_KEYS)
}

/// A Camelot key's name (`8A`, `12B`). (A number past the wheel: taken round it.)
#[cfg(test)]
pub fn camelot_name(c: u8) -> String {
    let c = c % CAMELOT_KEYS;
    format!("{}{}", c % 12 + 1, if c < 12 { 'A' } else { 'B' })
}

/// How far apart two Camelot keys are: 0 the same, 1 a step round the wheel or the
/// relative major/minor, 2 two steps, up to 6 (a tritone away: they clash).
pub fn camelot_distance(a: u8, b: u8) -> u8 {
    let (a, b) = (a % CAMELOT_KEYS, b % CAMELOT_KEYS);
    let (na, la, nb, lb) = (a % 12, a / 12, b % 12, b / 12);
    let d = (na as i32 - nb as i32).rem_euclid(12);
    let wheel = d.min(12 - d) as u8;
    if la == lb {
        wheel
    } else if wheel == 0 {
        1
    } else {
        (wheel + 1).min(6)
    }
}

/// The Camelot key of a major (or minor) key on pitch class `tonic` (C = 0).
fn camelot_of(tonic: u8, minor: bool) -> u8 {
    let major_tonic = if minor { (tonic + 3) % 12 } else { tonic % 12 };
    let n = (7 * major_tonic as u32 + 7) % 12;
    n as u8 + if minor { 0 } else { 12 }
}

// ---------------------------------------------------------------------------------
// Reading an edge

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect()
}

fn bin(hz: f32, n: usize) -> usize {
    (hz * n as f32 / SR as f32).round() as usize
}

fn percentile(mut v: Vec<f32>, q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * q).round() as usize]
}

fn smooth(x: &[f32], k: &[f32]) -> Vec<f32> {
    let h = (k.len() / 2) as isize;
    let norm: f32 = k.iter().sum();
    (0..x.len() as isize)
        .map(|i| k.iter().enumerate().map(|(j, w)| x.get((i + j as isize - h) as usize).map_or(0.0, |v| v * w)).sum::<f32>() / norm)
        .collect()
}

/// Less its moving mean (±`w`), no lower than nothing.
fn detrend(x: &[f32], w: usize) -> Vec<f32> {
    let mut pre = vec![0f64; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        pre[i + 1] = pre[i] + *v as f64;
    }
    (0..x.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(w), (i + w + 1).min(x.len()));
            (x[i] as f64 - (pre[hi] - pre[lo]) / (hi - lo) as f64).max(0.0) as f32
        })
        .collect()
}

fn interp(x: &[f32], pos: f64) -> f32 {
    if pos < 0.0 {
        return 0.0;
    }
    let i = pos.floor() as usize;
    if i + 1 >= x.len() {
        return x.get(i).copied().unwrap_or(0.0);
    }
    let f = (pos - i as f64) as f32;
    x[i] * (1.0 - f) + x[i + 1] * f
}

/// One edge of a song, read down to what the reading needs of it.
struct Edge {
    /// Where in the song its first sample is (ms).
    start_ms: f64,
    /// How long it is (samples).
    len: usize,
    /// Loudness, every `RMS_HOP`.
    rms: Vec<f32>,
    /// The onsets of its kick, percussion and highs (each against its own mean),
    /// every `FFT_HOP` (the frame's middle).
    flux: Vec<f32>,
    /// Power under 180 Hz, and over 40..5000 Hz, every `FFT_HOP`.
    low: Vec<f32>,
    total: Vec<f32>,
    /// How sharply its loudness rises, every `FINE_HOP` (a block's start).
    fine: Vec<f32>,
    /// Its pitch classes, every `CHROMA_HOP`.
    chroma: Vec<[f32; 12]>,
}

impl Edge {
    fn of(pcm: &[f32], start_ms: f64) -> Edge {
        // (Never a NaN or an infinity read on into the reading, however broken the file.)
        let clean: std::borrow::Cow<[f32]> = if pcm.iter().all(|v| sample(*v) == *v) { pcm.into() } else { pcm.iter().map(|v| sample(*v)).collect::<Vec<_>>().into() };
        let pcm: &[f32] = &clean;
        let rms = pcm.chunks(RMS_HOP).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect();
        // How many times louder the `RISE_WINDOW` from each block on is than the one
        // just before it (in nats): sharpest where an onset starts, and long enough
        // that a held tone's own wobble (a bass note's cycle) is nothing beside a kick
        // or a click, however loud the song.
        let mut pre = vec![0f64; pcm.len() + 1];
        for (i, x) in pcm.iter().enumerate() {
            pre[i + 1] = pre[i] + (*x as f64) * (*x as f64);
        }
        let floor = RISE_WINDOW as f64 * 1e-6;
        let rises: Vec<f32> = (0..pcm.len().div_ceil(FINE_HOP))
            .map(|m| {
                let at = m * FINE_HOP;
                if at < RISE_WINDOW {
                    return 0.0;
                }
                let (now, before) = (pre[(at + RISE_WINDOW).min(pcm.len())] - pre[at], pre[at] - pre[at - RISE_WINDOW]);
                ((now + floor) / (before + floor)).ln().max(0.0) as f32
            })
            .collect();
        let fine = smooth(&rises, &[1.0, 2.0, 3.0, 2.0, 1.0]);
        let (flux, low, total) = spectra(pcm);
        Edge { start_ms, len: pcm.len(), rms, flux, low, total, fine, chroma: chroma_frames(pcm) }
    }

    /// Where sample `at` of it is in the song (ms).
    fn ms_at(&self, at: f64) -> f64 {
        self.start_ms + ms(at)
    }

    /// The song's time of spectral frame `j`'s middle (ms).
    fn frame_ms(&self, j: usize) -> f64 {
        self.ms_at((j * FFT_HOP + FFT_N / 2) as f64)
    }

    /// Its power under 180 Hz, as a share of all of it, between two times of the song.
    fn bass_share(&self, from_ms: f64, to_ms: f64) -> Option<f32> {
        let (mut low, mut total) = (0f64, 0f64);
        for j in 0..self.low.len() {
            let t = self.frame_ms(j);
            if t >= from_ms && t < to_ms {
                low += self.low[j] as f64;
                total += self.total[j] as f64;
            }
        }
        (total > 1e-9).then(|| (low / total) as f32)
    }

    /// How loud it is (RMS) between two times of the song, and at its loudest.
    fn loudness(&self, from_ms: f64, to_ms: f64) -> Option<(f32, f32)> {
        let (mut sum, mut n, mut peak) = (0f64, 0u32, 0f32);
        for (i, r) in self.rms.iter().enumerate() {
            let t = self.ms_at((i * RMS_HOP) as f64);
            if t >= from_ms && t < to_ms {
                sum += (*r as f64).powi(2);
                n += 1;
                peak = peak.max(*r);
            }
        }
        (n > 0).then(|| ((sum / n as f64).sqrt() as f32, peak))
    }
}

/// Multi-band spectral flux (sub-bass 40..180 Hz for the kick, 180..2500 Hz for snare
/// and percussion, 2500..5000 Hz for hats, each against its own mean, weighted toward
/// the kick), with the power under 180 Hz and in all.
fn spectra(pcm: &[f32]) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let win = hann(FFT_N);
    let bands = [(bin(40.0, FFT_N), bin(180.0, FFT_N)), (bin(180.0, FFT_N), bin(2500.0, FFT_N)), (bin(2500.0, FFT_N), bin(5000.0, FFT_N))];
    const WEIGHTS: [f32; 3] = [1.0, 0.4, 0.15];
    let frames = if pcm.len() >= FFT_N { (pcm.len() - FFT_N) / FFT_HOP + 1 } else { 0 };
    let mut band_flux = vec![vec![0f32; frames]; 3];
    let (mut low, mut total) = (vec![0f32; frames], vec![0f32; frames]);
    let (mut re, mut im) = (vec![0f32; FFT_N], vec![0f32; FFT_N]);
    let (mut prev, mut cur) = (vec![0f32; FFT_N / 2], vec![0f32; FFT_N / 2]);
    for j in 0..frames {
        let s = j * FFT_HOP;
        for i in 0..FFT_N {
            re[i] = pcm[s + i] * win[i];
            im[i] = 0.0;
        }
        crate::viz::fft(&mut re, &mut im);
        for k in 0..FFT_N / 2 {
            let p = re[k] * re[k] + im[k] * im[k];
            cur[k] = p.sqrt().ln_1p();
            if (bands[0].0..bands[2].1).contains(&k) {
                total[j] += p;
                if k < bands[0].1 {
                    low[j] += p;
                }
            }
        }
        if j > 0 {
            for (b, (lo, hi)) in bands.iter().enumerate() {
                band_flux[b][j] = (*lo..*hi).map(|k| (cur[k] - prev[k]).max(0.0)).sum::<f32>() / (hi - lo) as f32;
            }
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    let means: Vec<f32> = band_flux.iter().map(|f| f.iter().sum::<f32>() / frames.max(1) as f32).collect();
    // (Never against less than a real onset's rise: a held tone's leakage, wobbling
    // from frame to frame, is not a beat however regular.)
    let eps = (0.1 * means.iter().fold(0f32, |m, v| m.max(*v))).max(0.02);
    let flux = (0..frames).map(|j| (0..3).map(|b| WEIGHTS[b] * band_flux[b][j] / (means[b] + eps)).sum()).collect();
    (flux, low, total)
}

/// A 12-bin chromagram, every `CHROMA_HOP`: the spectral peaks over 130..2000 Hz, each
/// to its pitch class.
fn chroma_frames(pcm: &[f32]) -> Vec<[f32; 12]> {
    let win = hann(CHROMA_N);
    let (lo, hi) = (bin(130.0, CHROMA_N), bin(2000.0, CHROMA_N));
    let frames = if pcm.len() >= CHROMA_N { (pcm.len() - CHROMA_N) / CHROMA_HOP + 1 } else { 0 };
    let (mut re, mut im) = (vec![0f32; CHROMA_N], vec![0f32; CHROMA_N]);
    let mut mag = vec![0f32; CHROMA_N / 2];
    (0..frames)
        .map(|j| {
            let s = j * CHROMA_HOP;
            for i in 0..CHROMA_N {
                re[i] = pcm[s + i] * win[i];
                im[i] = 0.0;
            }
            crate::viz::fft(&mut re, &mut im);
            for k in 0..CHROMA_N / 2 {
                mag[k] = (re[k] * re[k] + im[k] * im[k]).sqrt();
            }
            let top = mag[lo..hi].iter().fold(0f32, |m, v| m.max(*v));
            let mut ch = [0f32; 12];
            if top <= 1e-6 {
                return ch;
            }
            for k in lo.max(1)..hi {
                let (a, b, c) = (mag[k - 1], mag[k], mag[k + 1]);
                if b < 0.05 * top || b <= a || b < c {
                    continue;
                }
                let den = a - 2.0 * b + c;
                let d = if den < 0.0 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
                let hz = (k as f32 + d) * SR as f32 / CHROMA_N as f32;
                let midi = 69.0 + 12.0 * (hz / 440.0).log2();
                ch[(midi.round() as i32).rem_euclid(12) as usize] += b;
            }
            ch
        })
        .collect()
}

// ---------------------------------------------------------------------------------
// Tempo and beats

/// An edge's tempo, roughly, and how sure of it.
#[derive(Clone, Copy, Debug)]
struct Coarse {
    bpm: f32,
    conf: f32,
}

/// The tempo (60..=180 BPM, every 0.1) whose beats line up with the onsets best, less
/// what lies halfway between them: so a song in 70 with its hats on the eighths reads
/// 70, not 140, and one in 140 never reads 70 (its every other beat would be as strong
/// as the ones counted).
fn coarse_tempo(flux: &[f32]) -> Option<Coarse> {
    let fr = SR as f64 / FFT_HOP as f64;
    let n = flux.len();
    if (n as f64) < fr * 6.0 {
        return None;
    }
    let o = detrend(flux, (fr * 0.25) as usize);
    let mean = o.iter().sum::<f32>() / n as f32;
    if mean <= 1e-6 {
        return None;
    }
    let od: Vec<f32> = (0..n).map(|i| o[i.saturating_sub(1)..(i + 2).min(n)].iter().fold(0f32, |m, v| m.max(*v))).collect();
    let mut best: Option<(f32, f32, f64, f64)> = None;
    let steps = ((MAX_BPM - MIN_BPM) / 0.1).round() as usize;
    for s in 0..=steps {
        let bpm = MIN_BPM + s as f32 * 0.1;
        let p = 60.0 * fr / bpm as f64;
        for phi in 0..p.ceil() as usize {
            let (mut on, mut half, mut c) = (0f32, 0f32, 0u32);
            let mut x = phi as f64;
            while x + p * 0.5 < (n - 1) as f64 {
                on += od[x.round() as usize];
                half += od[(x + p * 0.5).round() as usize];
                c += 1;
                x += p;
            }
            if c < 4 {
                continue;
            }
            let score = (on - half) / c as f32;
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, bpm, p, phi as f64));
            }
        }
    }
    let (score, bpm, p, phi) = best?;
    if score <= 0.0 {
        return Some(Coarse { bpm, conf: 0.0 });
    }
    // Sure as far as its beats stand out (none halfway between) and are all there.
    let (mut on, mut hits, mut c) = (0f32, 0u32, 0u32);
    let mut x = phi;
    while x < (n - 1) as f64 {
        let v = od[x.round() as usize];
        on += v;
        hits += (v >= 2.5 * mean) as u32;
        c += 1;
        x += p;
    }
    let on = on / c as f32;
    let contrast = (score / on.max(1e-9)).clamp(0.0, 1.0);
    // (And as far as they are onsets at all: see `spectra`.)
    let salience = (on / 2.0).clamp(0.0, 1.0);
    Some(Coarse { bpm, conf: (contrast * salience * hits as f32 / c as f32).clamp(0.0, 1.0) })
}

/// A beat grid: beat `k` at `phase + k * period` (samples of its edge).
#[derive(Clone, Copy, Debug)]
struct Grid {
    bpm: f64,
    period: f64,
    phase: f64,
}

/// The grid near `around` BPM (±1.5%, every 0.01 BPM) whose beats fall on the sharpest
/// rises in loudness, its phase to within a fraction of `FINE_HOP`.
fn refine(fine: &[f32], around: f32) -> Option<Grid> {
    let br = SR as f64 / FINE_HOP as f64;
    let n = fine.len();
    if n < 64 {
        return None;
    }
    let fold = |p: f64, phi: f64| {
        let (mut s, mut c) = (0f32, 0u32);
        let mut x = phi;
        while x < (n - 1) as f64 {
            s += interp(fine, x);
            c += 1;
            x += p;
        }
        if c == 0 { 0.0 } else { s / c as f32 }
    };
    let (lo, hi) = (around as f64 * 0.985, around as f64 * 1.015);
    let mut best = (f32::MIN, around as f64, 0.0, 0.0);
    let mut bpm = lo;
    while bpm <= hi {
        let p = 60.0 * br / bpm;
        for phi in 0..p.ceil() as usize {
            let v = fold(p, phi as f64);
            if v > best.0 {
                best = (v, bpm, p, phi as f64);
            }
        }
        bpm += 0.01;
    }
    let (v0, bpm, p, phi) = best;
    if v0 <= 0.0 {
        return None;
    }
    let (vm, vp) = (fold(p, (phi - 1.0).rem_euclid(p)), fold(p, (phi + 1.0).rem_euclid(p)));
    let den = vm - 2.0 * v0 + vp;
    let d = if den < 0.0 { (0.5 * (vm - vp) / den).clamp(-0.5, 0.5) as f64 } else { 0.0 };
    Some(Grid { bpm, period: p * FINE_HOP as f64, phase: (phi + d) * FINE_HOP as f64 })
}

#[derive(Clone, Copy, Debug)]
struct Beat {
    k: usize,
    /// Its sample in its edge.
    at: f64,
    /// How sharp the rise on it is.
    strength: f32,
    /// How strong its onsets are (a downbeat's are, as a rule, the strongest).
    accent: f32,
}

fn beats_of(e: &Edge, g: &Grid) -> Vec<Beat> {
    let mut out = Vec::new();
    let mut k = 0;
    loop {
        let at = g.phase + k as f64 * g.period;
        if at >= e.len as f64 {
            break;
        }
        let m = (at / FINE_HOP as f64).round() as isize;
        let strength = (m - 3..=m + 3).filter_map(|i| usize::try_from(i).ok().and_then(|i| e.fine.get(i))).fold(0f32, |a, b| a.max(*b));
        let j = ((at - (FFT_N / 2) as f64) / FFT_HOP as f64).round() as isize;
        let accent = (j - 2..=j + 2).filter_map(|i| usize::try_from(i).ok().and_then(|i| e.flux.get(i))).fold(0f32, |a, b| a.max(*b));
        out.push(Beat { k, at, strength, accent });
        k += 1;
    }
    out
}

/// Which beat of four is the bar's first (by `k % 4`), and how clearly.
fn bar_phase<'a>(beats: impl Iterator<Item = &'a Beat>) -> (usize, f32) {
    let (mut sum, mut cnt) = ([0f32; 4], [0u32; 4]);
    for b in beats {
        sum[b.k % 4] += b.accent;
        cnt[b.k % 4] += 1;
    }
    let mean: Vec<f32> = (0..4).map(|i| if cnt[i] == 0 { 0.0 } else { sum[i] / cnt[i] as f32 }).collect();
    let best = (0..4).max_by(|a, b| mean[*a].total_cmp(&mean[*b])).unwrap_or(0);
    let second = (0..4).filter(|i| *i != best).map(|i| mean[i]).fold(0f32, f32::max);
    let conf = if mean[best] > 0.0 { (mean[best] - second) / mean[best] } else { 0.0 };
    (best, conf.clamp(0.0, 1.0))
}

/// A bar's downbeat is taken from its accents only as clearly as this.
const BAR_CONF: f32 = 0.08;

// ---------------------------------------------------------------------------------
// Key

const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

fn pearson(x: &[f32; 12], y: impl Fn(usize) -> f32) -> f32 {
    let mx = x.iter().sum::<f32>() / 12.0;
    let my = (0..12).map(&y).sum::<f32>() / 12.0;
    let (mut sxy, mut sxx, mut syy) = (0f32, 0f32, 0f32);
    for (i, xi) in x.iter().enumerate() {
        let (dx, dy) = (xi - mx, y(i) - my);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    if sxx <= 1e-12 || syy <= 1e-12 { 0.0 } else { sxy / (sxx * syy).sqrt() }
}

/// The key (Krumhansl–Schmuckler) of a chromagram, on the Camelot wheel, and how sure.
fn key_of(chroma: &[f32; 12]) -> (Option<u8>, f32) {
    if chroma.iter().sum::<f32>() <= 1e-6 {
        return (None, 0.0);
    }
    let mut rs: Vec<(f32, u8)> = Vec::with_capacity(24);
    for tonic in 0..12u8 {
        rs.push((pearson(chroma, |i| MAJOR[(i + 12 - tonic as usize) % 12]), camelot_of(tonic, false)));
        rs.push((pearson(chroma, |i| MINOR[(i + 12 - tonic as usize) % 12]), camelot_of(tonic, true)));
    }
    rs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (r1, r2) = (rs[0].0, rs[1].0);
    let conf = r1.clamp(0.0, 1.0) * (0.5 + 5.0 * (r1 - r2)).clamp(0.0, 1.0);
    (Some(rs[0].1), conf)
}

// ---------------------------------------------------------------------------------
// The reading

/// A song's reading from its two edges' (`intro` from its start, `outro` up to its
/// end), the song `length_ms` long.
#[cfg(test)]
pub(crate) fn analyze_edges(intro: &[f32], outro: &[f32], length_ms: u32) -> Option<TrackAnalysis> {
    let ie = Edge::of(intro, 0.0);
    let oe = Edge::of(outro, (length_ms as f64 - ms(outro.len() as f64)).max(0.0));
    analyze(&ie, &oe, length_ms)
}

fn analyze(ie: &Edge, oe: &Edge, length_ms: u32) -> Option<TrackAnalysis> {
    let len = length_ms as f64;
    // Its body, and where its music starts and dies away.
    let body = percentile(ie.rms.iter().chain(&oe.rms).copied().filter(|r| *r >= ABS_FLOOR).collect(), 0.75);
    if body < ABS_FLOOR {
        return None;
    }
    let first = ie.rms.iter().position(|r| *r >= (body * DEAD_IN).max(ABS_FLOOR)).unwrap_or(0);
    let trim_in = ie.ms_at((first * RMS_HOP) as f64).min(len);
    let last = oe.rms.iter().rposition(|r| *r >= (body * DEAD_OUT).max(ABS_FLOOR));
    let music_end = last.map_or(len, |i| oe.ms_at((((i + 1) * RMS_HOP).min(oe.len)) as f64)).min(len);
    let trim_out = (len - music_end).clamp(0.0, MAX_TAIL_MS as f64);
    let end = len - trim_out;

    // Its tempo, from whichever edge is surer of it.
    let (ci, co) = (coarse_tempo(&ie.flux), coarse_tempo(&oe.flux));
    let main = match (ci, co) {
        (Some(i), Some(o)) => Some(if o.conf >= i.conf { o } else { i }),
        (i, o) => i.or(o),
    };
    let mut grids = (None, None);
    let (mut bpm, mut bpm_conf) = (None, 0.0);
    if let Some(main) = main {
        let (gi, go) = (refine(&ie.fine, main.bpm), refine(&oe.fine, main.bpm));
        let other = match (ci, co) {
            (Some(i), Some(o)) => Some(if o.conf >= i.conf { i } else { o }),
            _ => None,
        };
        bpm_conf = main.conf;
        // (Edges sure of different tempos: less sure of either.)
        if other.is_some_and(|o| o.conf >= LOCK_CONF && (o.bpm - main.bpm).abs() / main.bpm > 0.03) {
            bpm_conf *= 0.8;
        }
        let (gm, gx) = if co.is_some_and(|o| o.conf >= ci.map_or(0.0, |i| i.conf)) { (go, gi) } else { (gi, go) };
        bpm = gm.or(gx).map(|g| match (gm, gx) {
            (Some(a), Some(b)) if (a.bpm - b.bpm).abs() / a.bpm < 0.005 => ((a.bpm + b.bpm) * 0.5) as f32,
            _ => g.bpm as f32,
        });
        grids = (gi, go);
    }

    // Its beats at either edge: the strong ones, the bar's downbeat, the drop.
    let bi = grids.0.map(|g| beats_of(ie, &g)).unwrap_or_default();
    let bo = grids.1.map(|g| beats_of(oe, &g)).unwrap_or_default();
    let strong_at = 0.3 * percentile(bi.iter().chain(&bo).map(|b| b.strength).collect(), 0.95);
    let strong = |b: &Beat| b.strength >= strong_at && b.strength > 1e-6;
    let (mut intro_beat, mut outro_beat, mut intro_drop) = (None, None, None);
    let mut bar_confs = Vec::new();
    // The intro's first downbeat once its music starts.
    let after: Vec<&Beat> = bi.iter().filter(|b| ie.ms_at(b.at) >= trim_in - 25.0 && strong(b)).collect();
    if let (Some(first), Some(g)) = (after.first(), grids.0) {
        let (ph, conf) = bar_phase(after.iter().copied());
        bar_confs.push(conf);
        let k = if conf >= BAR_CONF { first.k + (ph + 4 - first.k % 4) % 4 } else { first.k };
        let at = g.phase + k as f64 * g.period;
        if at < ie.len as f64 {
            intro_beat = Some(ie.ms_at(at));
            intro_drop = Some(drop_of(ie, &g, k).unwrap_or(ie.ms_at(at)));
        }
    }
    // The outro's last downbeat before its tail.
    let before: Vec<&Beat> = bo.iter().filter(|b| oe.ms_at(b.at) <= end + 25.0 && strong(b)).collect();
    if let (Some(last), Some(g)) = (before.last(), grids.1) {
        let (ph, conf) = bar_phase(before.iter().copied());
        bar_confs.push(conf);
        let k = if conf >= BAR_CONF { last.k.checked_sub((last.k + 4 - ph) % 4) } else { Some(last.k) };
        outro_beat = k.map(|k| oe.ms_at(g.phase + k as f64 * g.period));
    }

    // Bass and energy at either edge.
    let (intro_from, outro_to) = (trim_in, end);
    let intro_bass = ie.bass_share(intro_from, intro_from + EDGE_WINDOW_MS).unwrap_or(0.0);
    let outro_bass = oe.bass_share(outro_to - EDGE_WINDOW_MS, outro_to).unwrap_or(0.0);
    let intro_energy = ie.loudness(intro_from, intro_from + EDGE_WINDOW_MS).map_or(0.0, |l| l.0) / body;
    let outro_energy = oe.loudness(outro_to - EDGE_WINDOW_MS, outro_to).map_or(0.0, |l| l.0) / body;
    let intro_cold_open = ie.loudness(intro_from, intro_from + 400.0).is_some_and(|l| l.1 >= 0.5 * body);
    let outro_abrupt = oe.loudness(outro_to - 500.0, outro_to).is_some_and(|l| l.0 >= 0.6 * body);

    // Its key, from its music at either edge.
    let mut chroma = [0f32; 12];
    for e in [ie, oe] {
        for (j, ch) in e.chroma.iter().enumerate() {
            let t = e.ms_at((j * CHROMA_HOP + CHROMA_N / 2) as f64);
            if t >= trim_in && t <= end {
                let sum: f32 = ch.iter().sum();
                if sum > 0.0 {
                    chroma.iter_mut().zip(ch).for_each(|(c, v)| *c += v / sum);
                }
            }
        }
    }
    let (camelot, key_conf) = key_of(&chroma);

    let at = |t: f64| t.round().clamp(0.0, len) as u32;
    Some(TrackAnalysis {
        schema: SCHEMA_VERSION,
        length_ms,
        body_rms: r3(body),
        trim_in_ms: at(trim_in),
        trim_out_ms: at(trim_out),
        bpm: bpm.map(|b| (b * 100.0).round() / 100.0),
        bpm_conf: r3(bpm_conf),
        intro_beat_ms: intro_beat.map(at),
        outro_beat_ms: outro_beat.map(at),
        intro_drop_ms: intro_drop.map(at),
        bar_conf: r3(if bar_confs.is_empty() { 0.0 } else { bar_confs.iter().sum::<f32>() / bar_confs.len() as f32 }),
        outro_bass: r3(outro_bass),
        intro_bass: r3(intro_bass),
        outro_energy: r3(outro_energy),
        intro_energy: r3(intro_energy),
        intro_cold_open,
        outro_abrupt,
        camelot,
        key_conf: r3(key_conf),
    })
}

/// Where the bass comes in, after a build from the downbeat `k` on: the first bar with
/// it at half its fullest or more, after a bar with it at under 40% of that. None where
/// the intro has no real bass, or has it from the first bar.
fn drop_of(e: &Edge, g: &Grid, k: usize) -> Option<f64> {
    let bar = 4.0 * g.period;
    let mut shares = Vec::new();
    let mut start = g.phase + k as f64 * g.period;
    while start + bar <= e.len as f64 {
        let (from, to) = (e.ms_at(start), e.ms_at(start + bar));
        shares.push((from, e.bass_share(from, to).unwrap_or(0.0)));
        start += bar;
    }
    let full = shares.iter().fold(0f32, |m, s| m.max(s.1));
    if full < 0.25 {
        return None;
    }
    let f = shares.iter().position(|s| s.1 >= 0.5 * full)?;
    (f > 0 && shares[..f].iter().any(|s| s.1 < 0.4 * full)).then(|| shares[f].0)
}

// ---------------------------------------------------------------------------------
// From a file

/// `Duration: 00:03:21.45` from ffmpeg's account of its input (ms).
fn duration_of(stderr: &str) -> Option<u32> {
    let rest = stderr.split("Duration:").nth(1)?.trim_start();
    let stamp = rest.split(',').next()?.trim();
    let mut parts = stamp.split(':');
    let (h, m, s) = (parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?);
    if [h, m, s].iter().any(|v| v.is_sign_negative()) {
        return None;
    }
    let total = (h * 3600.0 + m * 60.0 + s) * 1000.0;
    (total.is_finite() && total > 0.0 && total < u32::MAX as f64).then(|| total.round() as u32)
}

/// The most a decoded edge may be (bytes): `OUTRO_SECS` and a little over, mono `f32`.
/// A broken or looping file that would give more is stopped there.
const MAX_PCM_BYTES: usize = (OUTRO_SECS as usize + 5) * SR as usize * 4;
/// How much of ffmpeg's account of itself is kept (bytes): its input's length is near
/// the start; the rest is read and let go of, so it never stops on a full pipe.
const MAX_STDERR_BYTES: usize = 64 * 1024;
/// The longest an edge may take to decode.
const DECODE_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

/// `secs` of a file, decoded mono at `SR` by noobify's own ffmpeg (no window), from
/// its start or from where `before_input` seeks it to, with the file's length as
/// ffmpeg reads it. None, with ffmpeg ended, where it fails, takes longer than
/// `DECODE_WITHIN` or gives more than `MAX_PCM_BYTES`.
fn decode(path: &Path, before_input: &[&str], secs: u32) -> Option<(Vec<f32>, Option<u32>)> {
    use std::io::Read;
    use std::process::Stdio;
    let mut cmd = crate::youtube::tool("ffmpeg");
    cmd.args(["-hide_banner", "-nostdin", "-nostats"]).args(before_input).arg("-i").arg(path);
    cmd.args(["-t", &secs.to_string(), "-vn", "-sn", "-dn", "-ac", "1", "-ar", &SR.to_string(), "-f", "f32le", "pipe:1"]);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let (Some(stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        crate::procs::kill(&mut child);
        let _ = child.wait();
        return None;
    };
    // Its output, no more than one byte past the most taken (that byte says it was too
    // much); its account of itself read to its end, only its start kept.
    let (out_tx, out_rx) = std::sync::mpsc::channel();
    crate::pool::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(MAX_PCM_BYTES as u64 + 1).read_to_end(&mut bytes);
        let _ = out_tx.send(bytes);
    });
    let (err_tx, err_rx) = std::sync::mpsc::channel();
    crate::pool::spawn(move || {
        let (mut kept, mut buf) = (Vec::new(), [0u8; 4096]);
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            let room = MAX_STDERR_BYTES.saturating_sub(kept.len());
            kept.extend_from_slice(&buf[..n.min(room)]);
        }
        let _ = err_tx.send(kept);
    });
    let stop = |child: &mut std::process::Child, why: &str| {
        crate::procs::kill(child);
        let _ = child.wait();
        crate::trace(&format!("analyze: stopped reading {}: {why}", path.display()));
        None
    };
    let begun = std::time::Instant::now();
    let mut bytes: Option<Vec<u8>> = None;
    let status = loop {
        if bytes.is_none() {
            bytes = out_rx.try_recv().ok();
        }
        if bytes.as_ref().is_some_and(|b| b.len() > MAX_PCM_BYTES) {
            return stop(&mut child, "it gave more sound than asked for");
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return stop(&mut child, &e.to_string()),
        }
        if begun.elapsed() > DECODE_WITHIN {
            return stop(&mut child, "it took too long");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    // (Ended: its pipes close with it, unless something it started still holds them.)
    let bytes = match bytes {
        Some(b) => b,
        None => out_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default(),
    };
    let stderr = String::from_utf8_lossy(&err_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default()).into_owned();
    if !status.success() {
        crate::trace(&format!("analyze: ffmpeg could not read {}: {}", path.display(), stderr.lines().last().unwrap_or_default()));
        return None;
    }
    if bytes.len() > MAX_PCM_BYTES {
        return None;
    }
    let pcm = bytes.chunks_exact(4).map(|c| sample(f32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect();
    Some((pcm, duration_of(&stderr)))
}

/// Reads the song in `path` (`length_hint_ms` long, where known: else as ffmpeg reads
/// it). Only its edges are decoded, one after the other, each let go of once read; a
/// song shorter than the intro read is read once, as both its edges.
pub fn analyze_file(path: &Path, length_hint_ms: Option<u32>) -> Option<TrackAnalysis> {
    let (intro, read_len) = decode(path, &[], INTRO_SECS)?;
    if intro.is_empty() {
        return None;
    }
    let intro_ms = ms(intro.len() as f64);
    let ie = Edge::of(&intro, 0.0);
    drop(intro);
    // (Shorter than the intro read: all of it was decoded, and its length is that.)
    if intro_ms < (INTRO_SECS * 1000) as f64 - 100.0 {
        return analyze(&ie, &ie, intro_ms.round() as u32);
    }
    let (outro, _) = decode(path, &["-sseof", &format!("-{OUTRO_SECS}")], OUTRO_SECS + 1)?;
    if outro.is_empty() {
        return None;
    }
    let outro_ms = ms(outro.len() as f64);
    let length = length_hint_ms.filter(|l| *l > 0).or(read_len)?.max(outro_ms.round() as u32);
    let oe = Edge::of(&outro, (length as f64 - outro_ms).max(0.0));
    drop(outro);
    analyze(&ie, &oe, length)
}

// ---------------------------------------------------------------------------------
// Kept

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// The file's size when it was read.
    #[serde(rename = "b")]
    bytes: u64,
    #[serde(rename = "a")]
    analysis: TrackAnalysis,
    /// The songs (by uri) the player found this file for (see `ensure_soon`): what a
    /// shuffle finds their readings by in a later run (see `by_uri`).
    #[serde(rename = "u", skip_serializing_if = "Vec::is_empty")]
    uris: Vec<String>,
}

type Readings = HashMap<String, Kept>;

fn file() -> PathBuf {
    crate::config::dir().join("analysis.json")
}

static READINGS: crate::store::Store<Readings> = crate::store::Store::new(file, "your songs' readings");

/// The readings of songs the bank keeps under another name now, kept under it too
/// (see `bank_place::rename_old`).
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn rename_keys(new: impl Fn(&str) -> Option<String>) {
    READINGS.edit_if(|all| {
        let old: Vec<(String, String)> = all.keys().filter_map(|k| Some((k.clone(), new(k)?))).collect();
        for (was, now) in &old {
            if let Some(reading) = all.remove(was) {
                all.entry(now.clone()).or_insert(reading);
            }
        }
        ((), !old.is_empty())
    });
}

/// The song `key`'s reading, if it has one by this way of reading.
pub fn get(key: &str) -> Option<TrackAnalysis> {
    READINGS.read(|r| r.get(key).filter(|k| k.analysis.schema == SCHEMA_VERSION).map(|k| k.analysis.clone()))
}

/// Songs' keys by their uri, as the player found their audio (see `ensure_soon`): what
/// a playlist's seams look their readings up by (see `of_uri`).
static KEYS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(Default::default);

/// Songs being read beside the player now, by key, and those that couldn't be (not read
/// again this run).
static READING: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::LazyLock::new(Default::default);

/// The reading of the song `uri`, if the player has read it.
pub fn of_uri(uri: &str) -> Option<TrackAnalysis> {
    let key = KEYS.lock().unwrap().get(uri).cloned()?;
    get(&key)
}

/// The song `uri` (`key`, its audio at `path`) read beside the player (see `ensure_with`),
/// unless it is read already, or being read: never twice at once, nor again after it
/// couldn't be. `ready` once a reading is kept. Whether it was started.
pub fn ensure_soon(uri: &str, key: String, path: PathBuf, ready: impl FnOnce() + Send + 'static) -> bool {
    ensure_soon_with(uri, key, path, |p| analyze_file(p, None), ready)
}

fn ensure_soon_with(uri: &str, key: String, path: PathBuf, read: impl FnOnce(&Path) -> Option<TrackAnalysis> + Send + 'static, ready: impl FnOnce() + Send + 'static) -> bool {
    KEYS.lock().unwrap().insert(uri.to_owned(), key.clone());
    // (Kept only while its file is as it was read: a version chosen in its place under
    // the same key is read again, as `ensure_with` would.)
    let bytes = std::fs::metadata(&path).map(|m| m.len()).ok();
    if bytes.is_some_and(|b| fresh(&key, b)) {
        remember_uri(&key, uri);
        return false;
    }
    if !READING.lock().unwrap().insert(key.clone()) {
        return false;
    }
    let uri = uri.to_owned();
    crate::pool::spawn(move || {
        if ensure_with(&key, &path, read).is_some() {
            remember_uri(&key, &uri);
            READING.lock().unwrap().remove(&key);
            ready();
        }
    });
    true
}

/// Whether the song `key` has a reading of its file at `bytes` long, by this way of reading.
fn fresh(key: &str, bytes: u64) -> bool {
    READINGS.read(|r| r.get(key).is_some_and(|k| k.bytes == bytes && k.analysis.schema == SCHEMA_VERSION))
}

/// Keeps that the song `uri` sounds by the file `key` (see `by_uri`); written only when new.
fn remember_uri(key: &str, uri: &str) {
    READINGS.edit_if(|r| match r.get_mut(key) {
        Some(k) if !k.uris.iter().any(|u| u == uri) => {
            k.uris.push(uri.to_owned());
            ((), true)
        }
        _ => ((), false),
    });
}

/// Keeps `analysis` as the song `uri`'s reading, as if its file had been read (tests elsewhere).
#[cfg(test)]
pub fn keep_for_uri(uri: &str, analysis: TrackAnalysis) {
    READINGS.edit(|r| r.insert(format!("test:uri:{uri}"), Kept { bytes: 1, analysis, uris: vec![uri.to_owned()] }));
}

/// Every reading kept, by the uris of the songs it was found for: this run's (see
/// `of_uri`) and those kept from earlier ones. Only what is kept: nothing is read or
/// fetched. One pass, for looking up a whole queue at once (see `player::flow_order`).
pub fn by_uri() -> HashMap<String, TrackAnalysis> {
    let keys = KEYS.lock().unwrap().clone();
    READINGS.read(|r| {
        let mut out = HashMap::new();
        for k in r.values().filter(|k| k.analysis.schema == SCHEMA_VERSION) {
            for u in &k.uris {
                out.insert(u.clone(), k.analysis.clone());
            }
        }
        for (uri, key) in keys {
            if let Some(k) = r.get(&key).filter(|k| k.analysis.schema == SCHEMA_VERSION) {
                out.insert(uri, k.analysis.clone());
            }
        }
        out
    })
}

fn ensure_with(key: &str, path: &Path, read: impl FnOnce(&Path) -> Option<TrackAnalysis>) -> Option<TrackAnalysis> {
    let bytes = std::fs::metadata(path).ok()?.len();
    let kept = READINGS.read(|r| r.get(key).filter(|k| k.bytes == bytes && k.analysis.schema == SCHEMA_VERSION).map(|k| k.analysis.clone()));
    if kept.is_some() {
        return kept;
    }
    let analysis = read(path)?;
    READINGS.edit(|r| {
        let uris = r.remove(key).map(|k| k.uris).unwrap_or_default();
        r.insert(key.to_owned(), Kept { bytes, analysis: analysis.clone(), uris })
    });
    Some(analysis)
}

// ---------------------------------------------------------------------------------
// Auto DJ

/// How `auto_plan` would hand one song over to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoDecision {
    pub mode: TransitionMode,
    /// How long they blend (ms; none for a cut).
    pub fade_ms: u32,
    /// The first song left this long before its end (ms).
    pub out_trim_ms: u32,
    /// The next started this far in (ms).
    pub in_offset_ms: u32,
    /// How far apart their tempos are (%, at the nearest of 1x, 2x and 0.5x).
    pub bpm_delta_pct: Option<f32>,
    /// Their keys sit well together (or either key isn't known well enough to say).
    pub harmonic_ok: bool,
    /// Beat-locked within 6%: the next song comes in at this many times its speed (the
    /// first's tempo over its own, `0.94..=1.06`), both gliding to its own over the
    /// blend, so their beats stay together all through it (see `output::Glide`). Then
    /// `fade_ms` is how long the blend sounds, which the first song's beats it spans
    /// last a little more or less than (see `to_seam_plan`).
    pub tempo_glide: Option<f32>,
}

/// Two tempos, at the nearest of 1x, 2x and ½x: the next song's tempo times `ratio`
/// is `delta` (a share of the first's) from the first's.
#[derive(Clone, Copy, Debug)]
struct Match {
    ratio: f64,
    delta: f64,
    /// The next song's speed for its beat to be the first's (the first's tempo over
    /// the next's times `ratio`).
    speed: f64,
}

impl Match {
    /// Whether the two can be beat-locked: their tempos no more than `GLIDE_DELTA` of
    /// the first's apart, and the next song's speed for its beat to be the first's
    /// within what the player glides (`output::GLIDE_MIN..=GLIDE_MAX`). Both, as one
    /// measure for every beat-locked way and for the glide itself: each alone lets
    /// through what the other turns away (a next song 6% slower by the first, which
    /// can't glide; one 6.4% faster by the second), and nothing locks that either
    /// would not have.
    fn locks(&self) -> bool {
        self.delta <= GLIDE_DELTA && (crate::output::GLIDE_MIN as f64..=crate::output::GLIDE_MAX as f64).contains(&self.speed)
    }
}

fn tempo_match(a: &TrackAnalysis, b: &TrackAnalysis) -> Option<Match> {
    let (x, y) = (a.tempo()?, b.tempo()?);
    [1.0, 2.0, 0.5].into_iter().map(|ratio| Match { ratio, delta: (x - y * ratio).abs() / x, speed: x / (y * ratio) }).min_by(|p, q| p.delta.total_cmp(&q.delta))
}

/// Whether a reading is sure enough (`conf` at least `least`), by a number: one that
/// isn't (a damaged reading's) is sure of nothing.
fn sure(conf: f32, least: f32) -> bool {
    conf.is_finite() && conf >= least
}

fn key_distance(a: &TrackAnalysis, b: &TrackAnalysis) -> Option<u8> {
    if !(sure(a.key_conf, KEY_CONF) && sure(b.key_conf, KEY_CONF)) {
        return None;
    }
    Some(camelot_distance(camelot(a.camelot)?, camelot(b.camelot)?))
}

/// The most two beat-locked songs' beats may drift apart by the blend's midpoint (ms):
/// both decks play at their own speed, so the drift is split either side of t = 0.25
/// (half of this at t = 0, half at the bass swap).
const LOCK_DRIFT_MS: f64 = 24.0;

/// A beat-locked blend (`Overlap`, `BassSwap`): `n` of the first song's beats (an even
/// number of its bars, and of the next's, so t = 0, 0.5 and 1 all fall on both songs'
/// downbeats), `lo..=hi` long (ms), 16 beats where that is no more than `long_upto`.
/// The first song is left on its last downbeat (t = 1); the next comes in on its first
/// (t = 0), nudged by what their tempos drift apart (zero at t = 0.25). `(fade, out,
/// in)`, none where no bar count fits or their tempos drift too far apart for one.
fn locked(a: &TrackAnalysis, b: &TrackAnalysis, m: Match, lo: f64, hi: f64, long_upto: f64) -> Option<(u32, u32, u32)> {
    let pa = a.beat_ms()?;
    let pb_eff = 60_000.0 / (b.bpm? as f64 * m.ratio);
    // (Half the blend a whole number of both songs' bars: the next's bar is 4·ratio of
    // the first's beats.)
    let half_unit = (4.0 * m.ratio.max(1.0)).round() as u32;
    let fits = |n: u32| {
        let fade = n as f64 * pa;
        fade >= lo * 0.99 && fade <= hi && (n / 2) % half_unit == 0 && (n / 2) as f64 * (pb_eff - pa).abs() <= LOCK_DRIFT_MS
    };
    let n = if fits(16) && 16.0 * pa <= long_upto {
        16
    } else if fits(8) {
        8
    } else if fits(16) {
        16
    } else {
        return None;
    };
    let (a0, b0) = (a.outro_beat_ms? as f64, b.intro_beat_ms? as f64);
    let fade = (n as f64 * pa).round();
    if a0 < fade || a0 > a.length_ms as f64 {
        return None;
    }
    // Beat j of the blend: the next's comes `s + j·(pb_eff − pa)` after the first's.
    let s = -(n as f64 / 4.0) * (pb_eff - pa);
    let in_ms = (b0 - s).round().max(0.0);
    Some((fade as u32, a.length_ms - a0.round() as u32, in_ms as u32))
}

/// How far apart two songs' tempos may be (a share of the first's) to be beat-locked,
/// the next gliding in at the first's (6%, and within the player's own
/// `output::GLIDE_MIN..=GLIDE_MAX`: see `Match::locks`), and for a `Rise` at all (14%).
pub const GLIDE_DELTA: f64 = 0.06;
pub const RISE_DELTA: f64 = 0.14;

/// The next song's speed as it glides in (the first's tempo over the next's, at the
/// nearest of 1x, 2x, ½x), where it is within the player's ±6% and far enough from one
/// to be worth it.
fn glide_of(m: Match) -> Option<f64> {
    (m.locks() && (m.speed - 1.0).abs() > crate::output::GLIDE_EPS as f64).then_some(m.speed)
}

/// A beat-locked blend over a tempo glide (see `output::Glide`): `n` beats of both songs
/// (16 where the blend is no longer than `long_upto`, else 8; for `Overlap` and
/// `BassSwap` an even number of both songs' bars, so t = 0, 0.5 and 1 fall on both
/// downbeats), as long (ms, `lo..=hi`) as the glide makes them: `n` of the next's beats
/// at its own tempo, times `output::glide_stretch`. Both songs play the same tempo at
/// every frame, so their beats, together at t = 0, stay so (none of `locked`'s drift):
/// the next comes in on its first downbeat (or, for a `Rise`, so its drop lands on
/// t = 1), the first is left on its last. `((fade, out, in), glide)`.
#[allow(clippy::too_many_arguments)]
fn glided(a: &TrackAnalysis, b: &TrackAnalysis, m: Match, r: f64, mode: TransitionMode, lo: f64, hi: f64, long_upto: f64) -> Option<((u32, u32, u32), Option<f32>)> {
    let pa = a.beat_ms()?;
    let pb_eff = 60_000.0 / (b.bpm? as f64 * m.ratio);
    let stretch = crate::output::glide_stretch(r);
    let sounds = |n: u32| n as f64 * pb_eff * stretch;
    let half_unit = if mode == TransitionMode::Rise { 1 } else { (4.0 * m.ratio.max(1.0)).round() as u32 };
    let fits = |n: u32| (n / 2) % half_unit == 0 && sounds(n) >= lo * 0.99 && sounds(n) <= hi;
    let n = if fits(16) && sounds(16) <= long_upto {
        16
    } else if fits(8) {
        8
    } else if fits(16) {
        16
    } else {
        return None;
    };
    let (a0, b0) = (a.outro_beat_ms? as f64, b.intro_beat_ms? as f64);
    // (The first song's beats the blend spans, and the next's own sound it plays.)
    let (span_a, span_b) = (n as f64 * pa, n as f64 * pb_eff);
    if a0 < span_a || a0 > a.length_ms as f64 {
        return None;
    }
    let in_ms = match (mode, b.intro_drop_ms) {
        (TransitionMode::Rise, Some(drop)) if drop as f64 > b0 + pb_eff && drop as f64 >= span_b => drop as f64 - span_b,
        _ => b0,
    };
    Some(((sounds(n).round() as u32, a.length_ms - a0.round() as u32, in_ms.round() as u32), Some(r as f32)))
}

/// A `Rise`: 16 (or 8) of the next song's beats, 4..9 s, its drop landing on t = 1
/// (where the sweep has let it go: `output::shape`), or with none, it comes in on its
/// first downbeat (so t = 1 is a downbeat too). The first song is left on its last
/// downbeat, washed out by then.
fn rise(a: &TrackAnalysis, b: &TrackAnalysis) -> Option<(u32, u32, u32)> {
    let pb = b.beat_ms()?;
    let n = if (4_000.0..=9_000.0).contains(&(16.0 * pb)) { 16.0 } else { 8.0 };
    let fade = (n * pb).round();
    if !(3_960.0..=9_000.0).contains(&fade) {
        return None;
    }
    let (a0, b0) = (a.outro_beat_ms? as f64, b.intro_beat_ms? as f64);
    if a0 < fade || a0 > a.length_ms as f64 {
        return None;
    }
    let drop = b.intro_drop_ms.map_or(b0, |d| d as f64);
    let in_ms = if drop > b0 + pb && drop >= fade { drop - fade } else { b0 };
    Some((fade as u32, a.length_ms - a0.round() as u32, in_ms.round() as u32))
}

/// Within what the player can do, leaving both songs at least 15 s.
fn sane(d: &AutoDecision, a: &TrackAnalysis, b: &TrackAnalysis) -> bool {
    d.fade_ms <= crate::transitions::MAX_FADE_SECS as u32 * 1000
        && d.out_trim_ms <= crate::transitions::MAX_TRIM_MS
        && d.in_offset_ms <= crate::transitions::MAX_TRIM_MS
        && a.length_ms.saturating_sub(d.out_trim_ms) >= 15_000
        && b.length_ms.saturating_sub(d.in_offset_ms) >= 15_000
}

/// How song `a` should hand over to song `b`, by their readings:
/// - beat-locked (both sure of their tempo, within 6% at 1x/2x/½x, keys sitting well
///   together), `BassSwap` where both edges have strong bass, `Overlap` where the next
///   comes in soft over the first's steady groove, each timed downbeat to downbeat, the
///   next gliding in at the first's tempo (`tempo_glide`, see `glided`), or at its own
///   where the two are as good as the same (see `locked`);
/// - a `Rise` where the next builds into a drop, or their keys or bass would clash
///   (gliding in too, within 6%), or where their tempos are 6..14% apart (each at its
///   own speed, so no voice is stretched: see `rise`);
/// - otherwise (tempos further apart or not known) a `Fade` over the first's tail, or a
///   cut where the next starts cold or the first ends on a hit.
pub fn auto_plan(a: &TrackAnalysis, b: &TrackAnalysis) -> AutoDecision {
    let m = tempo_match(a, b);
    let bpm_delta_pct = m.map(|m| (m.delta * 1000.0).round() as f32 / 10.0);
    let harmonic_ok = key_distance(a, b).is_none_or(|d| d <= 2);
    let decide = |mode, (fade_ms, out_trim_ms, in_offset_ms): (u32, u32, u32)| AutoDecision { mode, fade_ms, out_trim_ms, in_offset_ms, bpm_delta_pct, harmonic_ok, tempo_glide: None };
    let sure = sure(a.bpm_conf, LOCK_CONF) && sure(b.bpm_conf, LOCK_CONF);
    if let Some(m) = m.filter(|_| sure && a.outro_beat_ms.is_some() && b.intro_beat_ms.is_some()) {
        let builds = b.intro_drop_ms.zip(b.intro_beat_ms).is_some_and(|(d, i)| d as f64 > i as f64 + b.beat_ms().unwrap_or(0.0));
        let mut tries = Vec::new();
        if m.locks() && harmonic_ok && !builds && b.intro_bass < WEAK_BASS && a.outro_energy >= 0.5 {
            tries.push(TransitionMode::Overlap);
        }
        if m.locks() && harmonic_ok && !builds && a.outro_bass >= STRONG_BASS && b.intro_bass >= STRONG_BASS {
            tries.push(TransitionMode::BassSwap);
        }
        if m.delta <= RISE_DELTA {
            tries.push(TransitionMode::Rise);
        }
        // Within 6%, the next song glides in at the first's tempo (see `glided`); too
        // near it to be worth one, both play at their own speed, beat on beat.
        let glide = glide_of(m);
        for mode in tries {
            let timing = match (mode, glide) {
                (TransitionMode::Overlap, Some(r)) => glided(a, b, m, r, mode, 4_000.0, 10_000.0, 10_000.0),
                (TransitionMode::BassSwap, Some(r)) => glided(a, b, m, r, mode, 3_000.0, 12_000.0, 10_000.0),
                (_, Some(r)) => glided(a, b, m, r, mode, 3_960.0, 9_000.0, 9_000.0),
                (TransitionMode::Overlap, None) => locked(a, b, m, 4_000.0, 10_000.0, 10_000.0).map(|t| (t, None)),
                (TransitionMode::BassSwap, None) => locked(a, b, m, 3_000.0, 12_000.0, 10_000.0).map(|t| (t, None)),
                // (Rise apart by more than 6%: each song at its own speed, no voice stretched.)
                _ => rise(a, b).map(|t| (t, None)),
            };
            if let Some(d) = timing.map(|(t, r)| AutoDecision { tempo_glide: r, ..decide(mode, t) }).filter(|d| sane(d, a, b)) {
                return d;
            }
        }
    }
    let diverged = sure && m.is_some_and(|m| m.delta > RISE_DELTA);
    if diverged && (b.intro_cold_open || a.outro_abrupt) {
        let d = decide(TransitionMode::HardCut, (0, a.trim_out_ms, b.trim_in_ms));
        if sane(&d, a, b) {
            return d;
        }
    }
    let fade = if b.intro_cold_open {
        3_000
    } else if a.outro_energy < 0.6 {
        6_000
    } else {
        4_500
    };
    let d = decide(TransitionMode::Fade, (fade, a.trim_out_ms, b.trim_in_ms));
    if sane(&d, a, b) { d } else { decide(TransitionMode::Fade, (3_000, 0, 0)) }
}

/// The plan the player hands over by (see `player::seam_plan`), to the millisecond: for
/// the song playing (`cur_ms` long, as the player reads it) into the next (`next_ms`;
/// 0: not known). Its blend is kept to a third of what the next song has (as
/// `player::seam_plan`'s is: a short interlude is never mostly a blend), and one left
/// too short to be made (`player::CROSSFADE_LEAST_MS`) isn't: a cut where the seam
/// trims either song, else none (the song plays out, and the next starts as usual).
pub(crate) fn to_seam_plan(d: &AutoDecision, cur_ms: u32, next_ms: u32) -> Option<crate::player::SeamPlan> {
    let end = cur_ms.saturating_sub(d.out_trim_ms.min(cur_ms / 2));
    let in_ms = if next_ms > 0 { d.in_offset_ms.min(next_ms / 2) } else { d.in_offset_ms };
    let trims = end < cur_ms || in_ms > 0;
    let mut fade = if d.mode == TransitionMode::HardCut { 0 } else { d.fade_ms.min(end / 3) };
    if next_ms > 0 {
        fade = fade.min((next_ms - in_ms) / 3);
    }
    if d.mode != TransitionMode::HardCut && fade < crate::player::CROSSFADE_LEAST_MS {
        if !trims {
            return None;
        }
        fade = 0;
    }
    let mode = if fade == 0 { TransitionMode::HardCut } else { d.mode };
    // Over a glide, the first song's beats the blend spans (its frames read faster or
    // slower than it sounds): begun that much before its end. (Cut short, the beats it
    // was timed by no longer fit: each plays at its own speed.)
    let glide = d.tempo_glide.filter(|r| r.is_finite() && *r > 0.0 && fade == d.fade_ms && mode != TransitionMode::HardCut);
    let span = glide.map_or(fade, |r| (fade as f64 / (r as f64 * crate::output::glide_stretch(r as f64))).round() as u32).min(end);
    Some(crate::player::SeamPlan { mode, fade_ms: fade, due_ms: end - span, end_ms: end, in_ms, trims, tempo_glide: glide })
}

/// As a seam kept in a playlist's mix. Its blend is kept in whole seconds, so this is
/// near the beat but not on it: the player times an Auto seam by `to_seam_plan`.
pub fn to_edge(d: &AutoDecision, from_uri: &str, to_uri: &str) -> TransitionEdge {
    TransitionEdge {
        from_uri: from_uri.to_owned(),
        to_uri: to_uri.to_owned(),
        from_slot: None,
        mode: d.mode,
        fade_secs: ((d.fade_ms + 500) / 1000).min(255) as u8,
        out_trim_ms: d.out_trim_ms,
        in_offset_ms: d.in_offset_ms,
    }
    .sane()
}

/// How well song `b` follows song `a` (0 to 1): their tempos (at 1x, 2x or ½x), their
/// keys on the Camelot wheel, and the first's end's energy against the next's start's.
pub fn flow_score(a: &TrackAnalysis, b: &TrackAnalysis) -> f32 {
    let tempo = match tempo_match(a, b) {
        Some(m) if sure(a.bpm_conf, LOCK_CONF) && sure(b.bpm_conf, LOCK_CONF) => (1.0 - m.delta / 0.12).clamp(0.0, 1.0) as f32 * if m.ratio == 1.0 { 1.0 } else { 0.9 },
        _ => 0.5,
    };
    let key = key_distance(a, b).map_or(0.5, |d| [1.0, 0.85, 0.6, 0.3, 0.15, 0.05, 0.0][d.min(6) as usize]);
    // (An energy that isn't a number says nothing either way.)
    let apart = (a.outro_energy - b.intro_energy).abs();
    let energy = if apart.is_finite() { 1.0 - apart.min(1.0) } else { 0.5 };
    (0.45 * tempo + 0.35 * key + 0.2 * energy).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------------
// Flow shuffle

/// Flow shuffle: how many of the songs still to place are weighed for each place (the
/// first so many of them in the shuffle's own order), so a list of thousands is
/// ordered at once.
pub const FLOW_WINDOW: usize = 64;

/// Flow shuffle: how many places from the start are ordered by flow; the read songs
/// after them keep the shuffle's own order (a list that long is dealt again before it
/// is heard through, as a rule).
pub const FLOW_RUN: usize = 256;

/// Flow shuffle picks among this many of the best followers...
const FLOW_TOP: usize = 3;

/// ...each no more than this below the best (`flow_score`), so a shuffle still varies.
const FLOW_NEAR: f32 = 0.08;

/// A shuffled order (`rest`, after `start`) leaned on how well each song follows the
/// one before (`flow_score`), as far as their readings are kept (`lookup`: only what is
/// kept, read nothing). Every song stays, once. The places of the songs not read are
/// kept as the shuffle dealt them; the read songs fill the others, each the one that
/// follows the song before it best among the next `FLOW_WINDOW` of them, picked by
/// `seed` among the few nearly as good. With `start` not read, or fewer than two read
/// songs to follow it, the order is as dealt.
pub fn order_by_flow<T>(start: &T, rest: Vec<T>, seed: u64, lookup: impl Fn(&T) -> Option<TrackAnalysis>) -> Vec<T> {
    let Some(first) = lookup(start) else { return rest };
    let readings: Vec<Option<TrackAnalysis>> = rest.iter().map(&lookup).collect();
    // (The places the read songs fill, and those songs, in the shuffle's order.)
    let places: Vec<usize> = (0..rest.len()).filter(|&i| readings[i].is_some()).collect();
    if places.len() < 2 {
        return rest;
    }
    let mut rng = seed | 1;
    let mut roll = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut pool: Vec<usize> = places.clone();
    let mut chain: Vec<usize> = Vec::with_capacity(places.len());
    let mut cur = &first;
    while !pool.is_empty() && chain.len() < FLOW_RUN {
        let window = pool.len().min(FLOW_WINDOW);
        let mut scored: Vec<(usize, f32)> = (0..window).map(|w| (w, readings[pool[w]].as_ref().map_or(0.0, |r| flow_score(cur, r)))).collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let best = scored[0].1;
        let near = scored.iter().take(FLOW_TOP).take_while(|(_, s)| best - s <= FLOW_NEAR).count().max(1);
        let w = scored[(roll() % near as u64) as usize].0;
        let i = pool.remove(w);
        chain.push(i);
        cur = readings[i].as_ref().unwrap_or(&first);
    }
    chain.extend(pool);
    let mut slots: Vec<Option<T>> = rest.into_iter().map(Some).collect();
    let mut out: Vec<Option<T>> = (0..slots.len()).map(|_| None).collect();
    for (at, i) in places.iter().zip(&chain) {
        out[*at] = slots[*i].take();
    }
    for (at, slot) in slots.into_iter().enumerate() {
        if slot.is_some() {
            out[at] = slot;
        }
    }
    out.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song made up here, sample by sample (none read from a file).
    #[derive(Clone, Debug)]
    struct Song {
        bpm: f64,
        tonic: u8,
        minor: bool,
        /// Silence before anything (ms).
        lead_ms: f64,
        /// A quiet pad before the beats (ms), at `pad_amp` a voice.
        pad_ms: f64,
        pad_amp: f32,
        /// Bars once the beats start with no kick or bass (a build: clicks and chords).
        build_bars: u32,
        kick: bool,
        bass: f32,
        clicks: bool,
        /// Faded out over this long before its music ends (ms).
        fade_out_ms: f64,
        /// Silence after its music (ms).
        tail_ms: f64,
        length_ms: f64,
    }

    impl Song {
        fn new(bpm: f64) -> Song {
            Song { bpm, tonic: 0, minor: false, lead_ms: 1_000.0, pad_ms: 0.0, pad_amp: 0.015, build_bars: 0, kick: true, bass: 0.3, clicks: false, fade_out_ms: 0.0, tail_ms: 3_000.0, length_ms: 100_000.0 }
        }
        fn beat(&self) -> f64 {
            60_000.0 / self.bpm
        }
        fn first_beat(&self) -> f64 {
            self.lead_ms + self.pad_ms
        }
        fn bars(&self) -> u32 {
            ((self.length_ms - self.tail_ms - self.first_beat()) / (4.0 * self.beat())).floor() as u32
        }
        fn music_end(&self) -> f64 {
            self.first_beat() + self.bars() as f64 * 4.0 * self.beat()
        }
        fn last_downbeat(&self) -> f64 {
            self.music_end() - 4.0 * self.beat()
        }
        /// The bar's chord: its root's pitch class and whether it is minor.
        fn chord(&self, bar: i64) -> (u8, bool) {
            let (deg, minor) = match bar.rem_euclid(4) {
                0 | 3 => (0, self.minor),
                1 => (5, self.minor),
                _ => (7, false),
            };
            ((self.tonic + deg) % 12, minor)
        }

        fn render(&self) -> Vec<f32> {
            let n = samples(self.length_ms) as usize;
            let (fb, pb, end) = (self.first_beat(), self.beat(), self.music_end());
            let tau = std::f64::consts::TAU;
            let mut noise = 0x2545_f491_u32;
            let mut rand = move || {
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                (noise as f64 / u32::MAX as f64) * 2.0 - 1.0
            };
            let triad = |root: u8, minor: bool| -> [f64; 3] {
                let midi = 60.0 + root as f64;
                [0.0, if minor { 3.0 } else { 4.0 }, 7.0].map(|i| 440.0 * 2f64.powf((midi + i - 69.0) / 12.0))
            };
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let t = ms(i as f64);
                let s = t / 1000.0;
                let mut x = 0.0f64;
                if t >= self.lead_ms && t < fb {
                    // The quiet pad, coming in over 300 ms.
                    let env = ((t - self.lead_ms) / 300.0).min(1.0);
                    x += triad(self.tonic, self.minor).iter().map(|f| (tau * f * s).sin()).sum::<f64>() * self.pad_amp as f64 * env;
                } else if t >= fb && t < end {
                    let k = ((t - fb) / pb).floor() as i64;
                    let tb = (t - fb) - k as f64 * pb;
                    let bar = k / 4;
                    let down = k % 4 == 0;
                    let tbar = (t - fb) - bar as f64 * 4.0 * pb;
                    let ramp = (tbar / 5.0).min(1.0).min((4.0 * pb - tbar) / 5.0).max(0.0);
                    let (root, minor) = self.chord(bar);
                    let full = bar >= self.build_bars as i64;
                    let mut m = 0.0;
                    // Chords, held through the bar.
                    m += triad(root, minor).iter().map(|f| (tau * f * s).sin()).sum::<f64>() * 0.07 * ramp;
                    if full && self.kick && tb < 400.0 {
                        let u = tb / 1000.0;
                        let phase = tau * (50.0 * u + 70.0 * 0.03 * (1.0 - (-u / 0.03).exp()));
                        m += phase.sin() * (-u / 0.15).exp() * 0.7 * if down { 1.5 } else { 1.0 };
                    }
                    if full && self.bass > 0.0 {
                        let f = 55.0 * 2f64.powf(((root as i32 - 9).rem_euclid(12)) as f64 / 12.0);
                        m += (tau * f * s).sin() * self.bass as f64 * ramp;
                    }
                    if (self.clicks || !full) && tb < 40.0 {
                        m += rand() * (-tb / 8.0).exp() * 0.25 * if down { 1.5 } else { 1.0 };
                    }
                    // Hats on the off-beats, a crash on each bar.
                    let off = tb - pb * 0.5;
                    if (0.0..30.0).contains(&off) {
                        m += rand() * (-off / 5.0).exp() * 0.06;
                    }
                    if down && tb < 300.0 {
                        m += rand() * (-tb / 60.0).exp() * 0.1;
                    }
                    if self.fade_out_ms > 0.0 {
                        m *= ((end - t) / self.fade_out_ms).min(1.0);
                    }
                    x += m;
                }
                out.push(x as f32);
            }
            out
        }

        /// Read as `analyze_file` reads a file: its first `INTRO_SECS` and last `OUTRO_SECS`.
        fn read(&self) -> TrackAnalysis {
            let pcm = self.render();
            let intro = &pcm[..pcm.len().min(samples((INTRO_SECS * 1000) as f64) as usize)];
            let outro = &pcm[pcm.len().saturating_sub(samples((OUTRO_SECS * 1000) as f64) as usize)..];
            analyze_edges(intro, outro, ms(pcm.len() as f64).round() as u32).expect("read")
        }
    }

    fn near(a: f64, b: f64, within: f64) -> bool {
        (a - b).abs() <= within
    }

    #[test]
    fn tempo_is_read_to_within_a_bpm() {
        for bpm in [70.0, 92.0, 124.0, 128.0, 140.0] {
            let a = Song::new(bpm).read();
            let got = a.bpm.expect("a tempo") as f64;
            assert!(near(got, bpm, 1.0), "{bpm} BPM read as {got}");
            assert!(a.bpm_conf >= LOCK_CONF, "{bpm} BPM only {} sure", a.bpm_conf);
        }
    }

    #[test]
    fn half_and_double_time_match() {
        let (slow, fast) = (Song::new(70.0).read(), Song::new(140.0).read());
        let m = tempo_match(&slow, &fast).unwrap();
        assert_eq!(m.ratio, 0.5);
        assert!(m.delta < 0.01, "{m:?}");
        let m = tempo_match(&fast, &slow).unwrap();
        assert_eq!(m.ratio, 2.0);
        assert!(m.delta < 0.01, "{m:?}");
    }

    #[test]
    fn the_first_and_last_downbeats_are_found() {
        for bpm in [92.0, 124.0, 140.0] {
            let mut song = Song::new(bpm);
            song.lead_ms = 1_537.0;
            let a = song.read();
            let (ib, ob) = (a.intro_beat_ms.unwrap() as f64, a.outro_beat_ms.unwrap() as f64);
            assert!(near(ib, song.first_beat(), 12.0), "{bpm}: first downbeat at {ib}, not {}", song.first_beat());
            assert!(near(ob, song.last_downbeat(), 12.0), "{bpm}: last downbeat at {ob}, not {}", song.last_downbeat());
            assert_eq!(a.intro_drop_ms, a.intro_beat_ms, "{bpm}: comes in whole at once");
        }
    }

    #[test]
    fn dead_air_is_trimmed_but_a_quiet_intro_is_not() {
        let mut song = Song::new(124.0);
        (song.lead_ms, song.pad_ms, song.tail_ms) = (2_000.0, 8_000.0, 4_000.0);
        let a = song.read();
        assert!(near(a.trim_in_ms as f64, 2_000.0, 100.0), "trimmed in to {}", a.trim_in_ms);
        let dead = song.length_ms - song.music_end();
        assert!(near(a.trim_out_ms as f64, dead, 150.0), "trimmed out {} of {dead}", a.trim_out_ms);
        // The pad sits ≈24 dB under the song's body.
        let pad_rms = song.pad_amp as f64 * (1.5f64).sqrt();
        let db = 20.0 * (pad_rms / a.body_rms as f64).log10();
        assert!((-28.0..=-20.0).contains(&db), "the pad is {db:.1} dB under the body");
        assert!(!a.intro_cold_open);
        assert!(near(a.intro_beat_ms.unwrap() as f64, song.first_beat(), 12.0));
    }

    #[test]
    fn bass_tells_a_heavy_intro_from_a_soft_one() {
        let heavy = Song::new(124.0).read();
        let mut soft = Song::new(124.0);
        (soft.kick, soft.bass, soft.clicks) = (false, 0.0, true);
        let soft = soft.read();
        assert!(heavy.intro_bass >= STRONG_BASS && heavy.outro_bass >= STRONG_BASS, "{heavy:?}");
        assert!(soft.intro_bass < WEAK_BASS, "{soft:?}");
    }

    #[test]
    fn keys_are_read_on_the_camelot_wheel() {
        let key = |tonic, minor| {
            let mut s = Song::new(124.0);
            (s.tonic, s.minor) = (tonic, minor);
            let a = s.read();
            assert!(a.key_conf >= KEY_CONF, "{tonic} {minor}: {}", a.key_conf);
            a.camelot.unwrap()
        };
        let (c, am, g, fs) = (key(0, false), key(9, true), key(7, false), key(6, false));
        assert_eq!((camelot_name(c), camelot_name(am), camelot_name(g), camelot_name(fs)), ("8B".into(), "8A".into(), "9B".into(), "2B".into()));
        assert_eq!(camelot_distance(c, c), 0);
        assert_eq!(camelot_distance(c, am), 1);
        assert_eq!(camelot_distance(c, g), 1);
        assert!(camelot_distance(c, fs) >= 4);
        assert_eq!(camelot_distance(camelot_of(0, false), camelot_of(2, false)), 2);
    }

    /// How far apart the two songs' beats are `t` of the way through the blend (ms),
    /// by their real beats, and which beat of its bar each is on.
    /// Where each song is (ms into it) at `t` through the blend `d` makes: over a glide,
    /// `t` goes as both songs' beats do (see `output::Glide`), each through its own span.
    fn spans(d: &AutoDecision) -> (f64, f64) {
        match d.tempo_glide {
            Some(r) => {
                let span_a = d.fade_ms as f64 / (r as f64 * crate::output::glide_stretch(r as f64));
                (span_a, span_a * r as f64)
            }
            None => (d.fade_ms as f64, d.fade_ms as f64),
        }
    }

    fn apart(d: &AutoDecision, a: &Song, b: &Song, t: f64) -> (f64, i64, i64) {
        let end = a.length_ms.round() - d.out_trim_ms as f64;
        let (pa, pb) = (a.beat(), b.beat());
        let (span_a, span_b) = spans(d);
        let pos_a = end - span_a + t * span_a;
        let pos_b = d.in_offset_ms as f64 + t * span_b;
        let ka = ((pos_a - a.first_beat()) / pa).round();
        let kb = ((pos_b - b.first_beat()) / pb).round();
        let (ea, eb) = (a.first_beat() + ka * pa - pos_a, b.first_beat() + kb * pb - pos_b);
        ((ea - eb).abs(), ka as i64 % 4, kb as i64 % 4)
    }

    #[test]
    fn a_bass_swap_meets_downbeat_to_downbeat() {
        let a = Song::new(124.0);
        let mut b = Song::new(125.0);
        b.tonic = 7;
        let d = auto_plan(&a.read(), &b.read());
        assert_eq!(d.mode, TransitionMode::BassSwap, "{d:?}");
        let beats = spans(&d).0 / a.beat();
        assert!(near(beats, 8.0, 0.05) || near(beats, 16.0, 0.05), "{beats} beats");
        let (at0, ka, kb) = apart(&d, &a, &b, 0.0);
        assert!(at0 <= 15.0 && ka == 0 && kb == 0, "t = 0: {at0} ms apart, beats {ka} and {kb}");
        let (at_half, ka, kb) = apart(&d, &a, &b, 0.5);
        assert!(at_half <= 20.0 && ka == 0 && kb == 0, "t = 0.5: {at_half} ms apart, beats {ka} and {kb}");
        let (_, ka, _) = apart(&d, &a, &b, 1.0);
        assert_eq!(ka, 0, "left on a downbeat");
        assert!(d.harmonic_ok && d.bpm_delta_pct.unwrap() < 1.0);
    }

    #[test]
    fn a_bass_swap_locks_half_and_double_time() {
        for (x, y) in [(70.0, 140.0), (140.0, 70.0)] {
            let (a, b) = (Song::new(x), Song::new(y));
            let d = auto_plan(&a.read(), &b.read());
            assert_eq!(d.mode, TransitionMode::BassSwap, "{x} -> {y}: {d:?}");
            for t in [0.0, 0.5] {
                let (gap, ka, kb) = apart(&d, &a, &b, t);
                assert!(gap <= 20.0 && ka == 0 && kb == 0, "{x} -> {y}, t = {t}: {gap} ms apart, beats {ka} and {kb}");
            }
        }
    }

    #[test]
    fn a_soft_intro_overlaps_in_the_pocket() {
        let a = Song::new(120.0);
        let mut b = Song::new(121.0);
        (b.kick, b.bass, b.clicks, b.tonic, b.minor) = (false, 0.0, true, 9, true);
        let d = auto_plan(&a.read(), &b.read());
        assert_eq!(d.mode, TransitionMode::Overlap, "{d:?}");
        assert!((4_000..=10_000).contains(&d.fade_ms));
        for t in [0.0, 0.35, 0.5, 0.65] {
            let (gap, _, _) = apart(&d, &a, &b, t);
            assert!(gap <= 20.0, "t = {t}: {gap} ms apart");
        }
        let (_, ka, kb) = apart(&d, &a, &b, 0.0);
        assert!(ka == 0 && kb == 0);
    }

    #[test]
    fn a_rise_bridges_a_tempo_gap() {
        let (a, b) = (Song::new(118.0), Song::new(126.0));
        let d = auto_plan(&a.read(), &b.read());
        assert_eq!(d.mode, TransitionMode::Rise, "{d:?}");
        assert!((4_000..=9_000).contains(&d.fade_ms));
        assert!(near(d.in_offset_ms as f64, b.first_beat(), 12.0), "comes in on its first downbeat: {d:?}");
        let (_, ka, _) = apart(&d, &a, &b, 1.0);
        assert_eq!(ka, 0);
    }

    #[test]
    fn a_rise_lands_a_build_on_its_drop() {
        let a = Song::new(124.0);
        let mut b = Song::new(124.0);
        b.build_bars = 4;
        let rb = b.read();
        let drop = b.first_beat() + 16.0 * b.beat();
        assert!(near(rb.intro_drop_ms.unwrap() as f64, drop, 12.0), "drop read at {:?}, not {drop}", rb.intro_drop_ms);
        let d = auto_plan(&a.read(), &rb);
        assert_eq!(d.mode, TransitionMode::Rise, "{d:?}");
        // The drop lands where the sweep lets go (t = 1), on a bar line of the next.
        assert!(near((d.in_offset_ms + d.fade_ms) as f64, drop, 15.0), "{d:?}");
        let (_, _, kb) = apart(&d, &a, &b, 0.0);
        assert_eq!(kb, 0);
    }

    #[test]
    fn far_tempos_fade_or_cut() {
        let mut a = Song::new(90.0);
        a.fade_out_ms = 8_000.0;
        let mut b = Song::new(128.0);
        (b.pad_ms, b.lead_ms) = (6_000.0, 1_000.0);
        let (ra, rb) = (a.read(), b.read());
        assert!(!ra.outro_abrupt && !rb.intro_cold_open);
        let d = auto_plan(&ra, &rb);
        assert_eq!(d.mode, TransitionMode::Fade, "{d:?}");
        assert!((3_000..=6_000).contains(&d.fade_ms));
        assert_eq!((d.out_trim_ms, d.in_offset_ms), (ra.trim_out_ms, rb.trim_in_ms));
        assert!(near(d.in_offset_ms as f64, 1_000.0, 100.0) && d.out_trim_ms >= 2_500, "{d:?}");

        let mut cold = Song::new(128.0);
        cold.lead_ms = 500.0;
        let rc = cold.read();
        assert!(rc.intro_cold_open);
        let d = auto_plan(&ra, &rc);
        assert_eq!(d.mode, TransitionMode::HardCut, "{d:?}");
        assert_eq!(d.fade_ms, 0);
        assert!(near(d.in_offset_ms as f64, 500.0, 60.0) && d.out_trim_ms == ra.trim_out_ms);
    }

    #[test]
    fn an_ambient_song_without_a_beat_fades() {
        let mut pad = Song::new(100.0);
        (pad.pad_ms, pad.pad_amp, pad.length_ms, pad.tail_ms) = (96_000.0, 0.1, 100_000.0, 1_000.0);
        let rp = pad.read();
        assert!(rp.bpm_conf < LOCK_CONF, "{rp:?}");
        let d = auto_plan(&Song::new(124.0).read(), &rp);
        assert_eq!(d.mode, TransitionMode::Fade, "{d:?}");
        assert!((3_000..=6_000).contains(&d.fade_ms));
    }

    #[test]
    fn flow_prefers_a_matching_next_song() {
        let a = Song::new(124.0).read();
        let mut good = Song::new(125.0);
        good.tonic = 7;
        let mut clash = Song::new(100.0);
        clash.tonic = 6;
        let (good, clash) = (good.read(), clash.read());
        let (g, c) = (flow_score(&a, &good), flow_score(&a, &clash));
        assert!(g > c && g > 0.8 && (0.0..=1.0).contains(&c), "{g} vs {c}");
    }

    /// Beat-locked within 6%, the next glides in at the first's tempo: 122 into 128 BPM
    /// (4.9% apart) bass-swaps over 8 or 16 beats of both, downbeat on downbeat at
    /// t = 0, 0.5 and 1, its blend as long as the glide makes them; the plan begins it
    /// that many of the first's beats before its last downbeat.
    #[test]
    fn a_glide_locks_tempos_within_six_percent() {
        let (a, b) = (Song::new(122.0), Song::new(128.0));
        let (ra, rb) = (a.read(), b.read());
        let d = auto_plan(&ra, &rb);
        assert_eq!(d.mode, TransitionMode::BassSwap, "{d:?}");
        let r = d.tempo_glide.expect("a glide");
        assert!((crate::output::GLIDE_MIN..=crate::output::GLIDE_MAX).contains(&r) && (r as f64 - ra.bpm.unwrap() as f64 / rb.bpm.unwrap() as f64).abs() < 1e-4, "{d:?}");
        let (span_a, span_b) = spans(&d);
        let beats = span_a / a.beat();
        assert!(near(beats, 8.0, 0.05) || near(beats, 16.0, 0.05), "{beats} beats of the first");
        assert!(near(span_b / b.beat(), beats, 0.05), "as many of the next's");
        for t in [0.0, 0.5, 1.0] {
            let (gap, ka, kb) = apart(&d, &a, &b, t);
            assert!(gap <= 15.0 && ka == 0 && kb == 0, "t = {t}: {gap} ms apart, beats {ka} and {kb}");
        }
        // (Played: begun the first's span before its end, sounding `fade_ms`.)
        let plan = to_seam_plan(&d, ra.length_ms, rb.length_ms).unwrap();
        assert_eq!(plan.tempo_glide, Some(r));
        assert!(near((plan.end_ms - plan.due_ms) as f64, span_a, 1.0) && plan.fade_ms == d.fade_ms, "{plan:?}");
        // Overlap glides too.
        let mut soft = Song::new(126.0);
        (soft.kick, soft.bass, soft.clicks, soft.tonic, soft.minor) = (false, 0.0, true, 9, true);
        let d = auto_plan(&Song::new(121.0).read(), &soft.read());
        assert_eq!(d.mode, TransitionMode::Overlap, "{d:?}");
        assert!(d.tempo_glide.is_some(), "{d:?}");
    }

    /// Whether two songs lock beat to beat and whether the next can glide in are asked
    /// by one measure: their tempos within 6% of the first's, and the next's speed
    /// within what the player glides. Whatever locks can glide, and nothing locks past
    /// either edge. The edges are where they were: from 120, a next song down to 113.3
    /// (its speed 1.06) and up to 127.2 (6% of 120), never the 127.66 that the speed
    /// alone (0.94) would let through.
    #[test]
    fn tempo_match_and_glide_eligibility_are_symmetric_at_six_percent() {
        let a = Song::new(120.0).read();
        let x = a.bpm.unwrap() as f64;
        // (The next song read as the first, at the tempo that has it come in at `r`.)
        let at = |r: f64, ratio: f64| TrackAnalysis { bpm: Some((x / (r * ratio)) as f32), ..a.clone() };
        let locked = |d: &AutoDecision| matches!(d.mode, TransitionMode::BassSwap | TransitionMode::Overlap);
        for ratio in [1.0, 2.0, 0.5] {
            for r in [0.945, 0.96, 0.98, 0.998, 1.002, 1.02, 1.04, 1.059] {
                let b = at(r, ratio);
                let m = tempo_match(&a, &b).unwrap();
                assert!(m.ratio == ratio && near(m.speed, r, 1e-4), "{r} at {ratio}x: {m:?}");
                assert!(m.locks(), "{r} at {ratio}x doesn't lock: {m:?}");
                assert!(glide_of(m).is_some_and(|g| near(g, r, 1e-4)), "{r} at {ratio}x locks and can't glide");
                let d = auto_plan(&a, &b);
                assert!(locked(&d) && d.tempo_glide.is_some_and(|g| near(g as f64, r, 1e-4)), "{r} at {ratio}x: {d:?}");
            }
            // Past either edge: no lock, no glide. (0.941 and 0.9425: a speed the player
            // glides, the tempos more than 6% of the first's apart. 1.061 and 1.0625:
            // tempos within 6%, a speed it doesn't glide.)
            for r in [0.941, 0.9425, 1.061, 1.0625, 0.939, 0.92, 1.08] {
                let b = at(r, ratio);
                let m = tempo_match(&a, &b).unwrap();
                assert!(m.ratio == ratio && !m.locks() && glide_of(m).is_none(), "{r} at {ratio}x: {m:?}");
                let d = auto_plan(&a, &b);
                assert!(!locked(&d) && d.tempo_glide.is_none(), "{r} at {ratio}x: {d:?}");
            }
            // (Each measure alone would have let one of those through.)
            let (fast, slow) = (tempo_match(&a, &at(0.9425, ratio)).unwrap(), tempo_match(&a, &at(1.0625, ratio)).unwrap());
            assert!(fast.delta > GLIDE_DELTA && fast.speed >= crate::output::GLIDE_MIN as f64, "{fast:?}");
            assert!(slow.delta <= GLIDE_DELTA && slow.speed > crate::output::GLIDE_MAX as f64, "{slow:?}");
        }
        // As the tempos read, the edges as they were: from 120, 113.3 to 127.2.
        let bpm = |y: f32| TrackAnalysis { bpm: Some(y), ..a.clone() };
        let from = TrackAnalysis { bpm: Some(120.0), ..a.clone() };
        for (y, locks) in [(113.3, true), (113.5, true), (127.0, true), (127.1, true), (127.3, false), (127.5, false), (127.66, false), (113.1, false), (113.0, false), (128.0, false)] {
            let d = auto_plan(&from, &bpm(y));
            assert_eq!((locked(&d), d.tempo_glide.is_some()), (locks, locks), "120 into {y}: {d:?}");
        }
        // The same tempo: locked, with no glide to make.
        let d = auto_plan(&a, &a);
        assert!(locked(&d) && d.tempo_glide.is_none(), "{d:?}");
    }

    /// A reading with a tempo, a sureness or an energy that isn't a number (a damaged
    /// file's) never makes a score, a decision or a plan that isn't one: its tempo is
    /// not known, its key not sure, and what is planned of it stays within the songs.
    #[test]
    fn non_finite_bpm_or_energy_never_produces_nan_flow_or_decision() {
        let good = Song::new(124.0).read();
        let hurt: [fn(&mut TrackAnalysis, f32); 9] = [
            |t, x| t.bpm = Some(x),
            |t, x| t.bpm_conf = x,
            |t, x| t.outro_energy = x,
            |t, x| t.intro_energy = x,
            |t, x| t.outro_bass = x,
            |t, x| t.intro_bass = x,
            |t, x| t.key_conf = x,
            |t, x| t.body_rms = x,
            |t, x| (t.bpm, t.bpm_conf, t.outro_energy, t.intro_energy, t.outro_bass, t.intro_bass, t.key_conf) = (Some(x), x, x, x, x, x, x),
        ];
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut no_tempo = good.clone();
            no_tempo.bpm = Some(bad);
            assert_eq!(no_tempo.beat_ms(), None, "{bad}");
            assert!(tempo_match(&no_tempo, &good).is_none() && tempo_match(&good, &no_tempo).is_none(), "{bad}");
            let mut unsure = good.clone();
            unsure.key_conf = bad;
            assert_eq!(key_distance(&unsure, &good), None, "a key sure by {bad}");
            for (i, hurt) in hurt.iter().enumerate() {
                let mut broken = good.clone();
                hurt(&mut broken, bad);
                for (a, b) in [(&broken, &good), (&good, &broken), (&broken, &broken)] {
                    let flow = flow_score(a, b);
                    assert!(flow.is_finite() && (0.0..=1.0).contains(&flow), "{bad} in {i}: flow {flow}");
                    let d = auto_plan(a, b);
                    assert!(d.bpm_delta_pct.is_none_or(f32::is_finite), "{bad} in {i}: {d:?}");
                    assert!(d.tempo_glide.is_none_or(|r| (crate::output::GLIDE_MIN..=crate::output::GLIDE_MAX).contains(&r)), "{bad} in {i}: {d:?}");
                    assert!(sane(&d, a, b) || d == AutoDecision { mode: TransitionMode::Fade, fade_ms: 3_000, out_trim_ms: 0, in_offset_ms: 0, ..d }, "{bad} in {i}: {d:?}");
                    let plan = to_seam_plan(&d, a.length_ms, b.length_ms).unwrap();
                    assert!(plan.due_ms <= plan.end_ms && plan.end_ms <= a.length_ms && plan.tempo_glide.is_none_or(f32::is_finite), "{bad} in {i}: {plan:?}");
                }
            }
            // Flow shuffle orders by the score: every song still there, once.
            let mut songs: Vec<(String, TrackAnalysis)> = (0..6).map(|i| (format!("s{i}"), flow_song(100.0 + 4.0 * i as f32, i))).collect();
            (songs[2].1.bpm, songs[4].1.outro_energy, songs[5].1.intro_energy) = (Some(bad), bad, bad);
            for (a, _) in &songs {
                for (b, _) in &songs {
                    let of = |uri: &str| songs.iter().find(|(u, _)| u == uri).map(|(_, t)| t).unwrap();
                    assert!(flow_score(of(a), of(b)).is_finite(), "{bad}: {a} into {b}");
                }
            }
            // A decision whose glide isn't a number (or is none at all) is played without.
            for r in [bad, 0.0, -0.97] {
                let d = AutoDecision { mode: TransitionMode::BassSwap, fade_ms: 7_500, out_trim_ms: 4_000, in_offset_ms: 300, bpm_delta_pct: Some(3.0), harmonic_ok: true, tempo_glide: Some(r) };
                let plan = to_seam_plan(&d, 200_000, 200_000).unwrap();
                assert_eq!((plan.tempo_glide, plan.fade_ms, plan.due_ms, plan.end_ms), (None, 7_500, 188_500, 196_000), "a glide at {r}");
            }
        }
    }

    /// A key's number past the wheel's 24 (a damaged reading's) is no key to go by: two
    /// songs' keys are then not known, rather than a step apart or the same by chance.
    /// Named or measured all the same, it is taken round the wheel, never past it.
    #[test]
    fn camelot_codes_out_of_range_are_normalized_or_rejected() {
        let song = |key: u8| TrackAnalysis { camelot: Some(key), key_conf: 1.0, ..Default::default() };
        for bad in [24u8, 25, 36, 47, 48, 100, 200, 255] {
            for ok in 0..24u8 {
                assert_eq!(key_distance(&song(bad), &song(ok)), None, "{bad} against {ok}");
                assert_eq!(key_distance(&song(ok), &song(bad)), None, "{ok} against {bad}");
                assert_eq!(camelot_distance(bad, ok), camelot_distance(bad % 24, ok));
                assert_eq!(camelot_distance(ok, bad), camelot_distance(ok, bad % 24));
                assert!(camelot_distance(bad, ok) <= 6);
            }
            assert_eq!(key_distance(&song(bad), &song(bad)), None);
            assert_eq!(camelot_name(bad), camelot_name(bad % 24));
            // (Not known: neither clashing nor in key, as a song with no key read.)
            assert!(auto_plan(&song(bad), &song(6)).harmonic_ok);
            assert_eq!(flow_score(&song(bad), &song(6)), flow_score(&TrackAnalysis { camelot: None, ..song(0) }, &song(6)));
        }
        // Every key on the wheel is as it was.
        for a in 0..24u8 {
            assert_eq!(key_distance(&song(a), &song(a)), Some(0));
            let name = camelot_name(a);
            assert!(name.ends_with(if a < 12 { 'A' } else { 'B' }) && name[..name.len() - 1].parse::<u8>().is_ok_and(|n| n == a % 12 + 1), "{name}");
            for b in 0..24u8 {
                assert_eq!(camelot_distance(a, b), camelot_distance(b, a));
            }
        }
        assert_eq!((camelot_name(7), camelot_name(23), camelot_name(24), camelot_name(47)), ("8A".into(), "12B".into(), "1A".into(), "12B".into()));
    }

    /// 6..14% apart, a `Rise` at each song's own speed (no voice stretched); further, or
    /// not sure of either tempo, a fade (or a cut into a cold open), never a glide.
    #[test]
    fn past_six_percent_nothing_glides() {
        let d = auto_plan(&Song::new(120.0).read(), &Song::new(131.0).read());
        assert_eq!((d.mode, d.tempo_glide), (TransitionMode::Rise, None), "{d:?}");
        assert!(d.bpm_delta_pct.unwrap() > 6.0 && d.bpm_delta_pct.unwrap() <= 14.0);
        let d = auto_plan(&Song::new(100.0).read(), &Song::new(120.0).read());
        assert!(matches!(d.mode, TransitionMode::Fade | TransitionMode::HardCut) && d.tempo_glide.is_none(), "{d:?}");
        let mut cold = Song::new(128.0);
        cold.lead_ms = 500.0;
        let d = auto_plan(&Song::new(100.0).read(), &cold.read());
        assert_eq!((d.mode, d.tempo_glide), (TransitionMode::HardCut, None), "{d:?}");
        let unsure = TrackAnalysis { bpm_conf: LOCK_CONF - 0.01, ..Song::new(124.0).read() };
        let d = auto_plan(&unsure, &Song::new(125.0).read());
        assert!(d.mode == TransitionMode::Fade && d.tempo_glide.is_none(), "{d:?}");
        // (The same tempo: beat on beat at their own speed.)
        let d = auto_plan(&Song::new(124.0).read(), &Song::new(124.0).read());
        assert!(d.tempo_glide.is_none(), "{d:?}");
    }

    /// Read beside the player once: a song asked for while it is being read (or once it
    /// couldn't be) isn't read again, and its uri finds its reading.
    #[test]
    fn a_song_is_read_once_at_a_time() {
        let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let dir = std::env::temp_dir().join(format!("noobify-ensure-soon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.audio");
        std::fs::write(&path, b"not audio").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let go_rx = std::sync::Mutex::new(go_rx);
        let key = format!("ensure-soon-{}", std::process::id());
        let counted = reads.clone();
        let started = ensure_soon_with("spotify:track:soon", key.clone(), path.clone(), move |_| {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            go_rx.lock().unwrap().recv().ok();
            None
        }, move || tx.send(()).unwrap());
        assert!(started);
        assert!(!ensure_soon_with("spotify:track:soon", key.clone(), path.clone(), |_| panic!("read twice at once"), || ()), "read twice at once");
        go_tx.send(()).unwrap();
        // (It couldn't be read: not again this run, nor said ready.)
        for _ in 0..200 {
            if reads.load(std::sync::atomic::Ordering::SeqCst) == 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(rx.try_recv().is_err());
        assert!(!ensure_soon_with("spotify:track:soon", key, path, |_| panic!("read again"), || ()));
        assert!(of_uri("spotify:track:soon").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A reading for flow shuffle's tests: `bpm`, Camelot `key` (`8A` is 7, `2B` 13),
    /// sure of both.
    fn flow_song(bpm: f32, key: u8) -> TrackAnalysis {
        TrackAnalysis { schema: SCHEMA_VERSION, bpm: Some(bpm), bpm_conf: 1.0, camelot: Some(key), key_conf: 1.0, outro_energy: 0.5, intro_energy: 0.5, ..Default::default() }
    }

    fn flow_of<'a>(songs: &'a HashMap<String, TrackAnalysis>) -> impl Fn(&String) -> Option<TrackAnalysis> + 'a {
        |t: &String| songs.get(t).cloned()
    }

    fn sorted(mut v: Vec<String>) -> Vec<String> {
        v.sort();
        v
    }

    /// From 124 BPM in 8A, songs that mix (125 in 8A, 126 in 9A) come before one that
    /// clashes (90 in 2B), whatever the deal and the seed.
    #[test]
    fn flow_shuffle_queues_what_mixes_before_what_clashes() {
        let songs: HashMap<String, TrackAnalysis> = [("start", flow_song(124.0, 7)), ("near", flow_song(125.0, 7)), ("step", flow_song(126.0, 8)), ("clash", flow_song(90.0, 13))].into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        for seed in 0..50u64 {
            let dealt: Vec<String> = if seed % 2 == 0 { vec!["clash".into(), "near".into(), "step".into()] } else { vec!["step".into(), "clash".into(), "near".into()] };
            let out = order_by_flow(&"start".to_owned(), dealt.clone(), seed, flow_of(&songs));
            assert_eq!(out.last().map(String::as_str), Some("clash"), "seed {seed}: {out:?}");
            assert_eq!(sorted(out), sorted(dealt));
        }
    }

    /// Every song stays, once: read or not, a few or hundreds; the songs not read keep
    /// the places the shuffle dealt them.
    #[test]
    fn flow_shuffle_keeps_every_song_once() {
        let mut songs = HashMap::new();
        songs.insert("start".to_owned(), flow_song(124.0, 7));
        let dealt: Vec<String> = (0..600).map(|i| format!("s{i}")).collect();
        for (i, t) in dealt.iter().enumerate() {
            // (Two in three read, at tempos and keys all round.)
            if i % 3 != 0 {
                songs.insert(t.clone(), flow_song(80.0 + (i * 7 % 90) as f32, (i * 5 % 24) as u8));
            }
        }
        for n in [0, 1, 2, 3, 10, 150, 600] {
            let part = dealt[..n].to_vec();
            let out = order_by_flow(&"start".to_owned(), part.clone(), 7, flow_of(&songs));
            assert_eq!(out.len(), part.len());
            assert_eq!(sorted(out.clone()), sorted(part.clone()), "{n}");
            for (i, t) in part.iter().enumerate().filter(|(_, t)| !songs.contains_key(*t)) {
                assert_eq!(&out[i], t, "{n}: a song not read moved");
            }
        }
        // (Nothing read past the start, or the start not read: as dealt.)
        let none: Vec<String> = (0..20).map(|i| format!("x{i}")).collect();
        assert_eq!(order_by_flow(&"start".to_owned(), none.clone(), 1, flow_of(&songs)), none);
        assert_eq!(order_by_flow(&"unread".to_owned(), dealt[..50].to_vec(), 1, flow_of(&songs)), dealt[..50].to_vec());
        // (A list of thousands, at once.)
        let big: Vec<String> = (0..5000).map(|i| format!("b{i}")).collect();
        let many: HashMap<String, TrackAnalysis> = big.iter().enumerate().map(|(i, t)| (t.clone(), flow_song(70.0 + (i * 13 % 110) as f32, (i * 7 % 24) as u8))).chain([("start".to_owned(), flow_song(124.0, 7))]).collect();
        let at = std::time::Instant::now();
        let out = order_by_flow(&"start".to_owned(), big.clone(), 3, flow_of(&many));
        assert!(at.elapsed() < std::time::Duration::from_secs(2), "{:?}", at.elapsed());
        assert_eq!(sorted(out), sorted(big));
    }

    /// Among songs that mix about as well, each seed picks its own order; one that
    /// clashes still comes last.
    #[test]
    fn flow_shuffle_varies_by_seed_among_close_matches() {
        let mut songs: HashMap<String, TrackAnalysis> = (0..8).map(|i| (format!("m{i}"), flow_song(124.0 + (i % 3) as f32 * 0.5, 7))).collect();
        songs.insert("start".into(), flow_song(124.0, 7));
        songs.insert("clash".into(), flow_song(90.0, 13));
        let dealt: Vec<String> = std::iter::once("clash".to_owned()).chain((0..8).map(|i| format!("m{i}"))).collect();
        let orders: std::collections::HashSet<Vec<String>> = (0..20u64)
            .map(|seed| {
                let out = order_by_flow(&"start".to_owned(), dealt.clone(), seed * 7919 + 1, flow_of(&songs));
                assert_eq!(out.last().map(String::as_str), Some("clash"), "{out:?}");
                out
            })
            .collect();
        assert!(orders.len() > 3, "only {} orders", orders.len());
    }

    /// A file changed under the same key (another version chosen in its place) is read
    /// again beside the player, not taken as read; its song still finds the reading,
    /// in a later run too (`by_uri`).
    #[test]
    fn a_song_read_soon_is_read_again_when_its_file_changes() {
        let a = Song::new(124.0).read();
        let b = TrackAnalysis { bpm: Some(90.0), ..a.clone() };
        let dir = crate::config::dir().join("analyze-soon-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.opus");
        std::fs::write(&path, [0u8; 100]).unwrap();
        let key = format!("test:soon-changed-{}", std::process::id());
        let uri = "spotify:track:soon-changed";
        READINGS.edit(|r| r.insert(key.clone(), Kept { bytes: 100, analysis: a.clone(), uris: Vec::new() }));
        assert!(!ensure_soon_with(uri, key.clone(), path.clone(), |_| panic!("read again unchanged"), || ()));
        assert_eq!(by_uri().get(uri), Some(&a));
        std::fs::write(&path, [0u8; 101]).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let again = b.clone();
        assert!(ensure_soon_with(uri, key.clone(), path.clone(), move |_| Some(again), move || tx.send(()).unwrap()));
        rx.recv_timeout(std::time::Duration::from_secs(5)).expect("read again");
        assert_eq!(get(&key), Some(b.clone()));
        assert!(fresh(&key, 101));
        assert_eq!(by_uri().get(uri), Some(&b));
        // (Remembered on file, not only this run.)
        assert!(READINGS.read(|r| r[&key].uris.iter().any(|u| u == uri)));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Into a short next song (an interlude, a skit), Auto's blend is kept to a third of
    /// what the next has, as a seam made by hand is; too short to be made at all, it
    /// isn't planned (the song plays out and the next starts as usual), or is a cut
    /// where the seam trims either song. Cut short, it no longer glides.
    #[test]
    fn to_seam_plan_clamps_fade_to_one_third_of_short_next_track() {
        let fade = |fade_ms, out_trim_ms, in_offset_ms| AutoDecision { mode: TransitionMode::Fade, fade_ms, out_trim_ms, in_offset_ms, bpm_delta_pct: None, harmonic_ok: true, tempo_glide: None };
        // (What `auto_plan` falls back to where the next is under 15 s: 3 s, no trims.)
        let d = fade(3_000, 0, 0);
        let plan = to_seam_plan(&d, 200_000, 6_000).unwrap();
        assert_eq!((plan.mode, plan.fade_ms, plan.due_ms, plan.end_ms, plan.in_ms, plan.trims), (TransitionMode::Fade, 2_000, 198_000, 200_000, 0, false));
        assert_eq!(to_seam_plan(&d, 200_000, 4_500).unwrap().fade_ms, 1_500);
        assert_eq!(to_seam_plan(&d, 200_000, 3_000).unwrap().fade_ms, 1_000);
        for next_ms in [500, 1_000, 2_400, 2_999] {
            assert_eq!(to_seam_plan(&d, 200_000, next_ms), None, "a blend of {} ms into a song of {next_ms}", next_ms / 3);
        }
        // The next long enough, or its length not known: as decided.
        assert_eq!(to_seam_plan(&d, 200_000, 9_000).unwrap().fade_ms, 3_000);
        assert_eq!(to_seam_plan(&d, 200_000, 0).unwrap().fade_ms, 3_000);
        // A third of what the next has left from where it starts.
        let plan = to_seam_plan(&fade(6_000, 5_000, 2_000), 200_000, 14_000).unwrap();
        assert_eq!((plan.fade_ms, plan.due_ms, plan.end_ms, plan.in_ms, plan.trims), (4_000, 191_000, 195_000, 2_000, true));
        // Too short to be made, the seam trimming: a cut, where it leaves the first.
        let plan = to_seam_plan(&fade(4_500, 5_000, 2_000), 200_000, 4_000).unwrap();
        assert_eq!((plan.mode, plan.fade_ms, plan.due_ms, plan.end_ms, plan.in_ms, plan.trims), (TransitionMode::HardCut, 0, 195_000, 195_000, 2_000, true));
        // (The song playing's own third, too short: the same.)
        assert_eq!(to_seam_plan(&fade(3_000, 0, 0), 2_700, 200_000), None);
        // A glide's beats no longer fit a blend cut short: each at its own speed.
        let glided = AutoDecision { mode: TransitionMode::BassSwap, tempo_glide: Some(0.96), ..fade(7_500, 4_000, 300) };
        assert_eq!(to_seam_plan(&glided, 200_000, 200_000).unwrap().tempo_glide, Some(0.96));
        let plan = to_seam_plan(&glided, 200_000, 12_300).unwrap();
        assert_eq!((plan.mode, plan.fade_ms, plan.tempo_glide), (TransitionMode::BassSwap, 4_000, None));
        assert_eq!(plan.due_ms + plan.fade_ms, plan.end_ms);
        // A cut decided stays a cut.
        let cut = AutoDecision { mode: TransitionMode::HardCut, ..fade(0, 0, 0) };
        assert_eq!(to_seam_plan(&cut, 200_000, 2_000).map(|p| (p.mode, p.fade_ms, p.due_ms)), Some((TransitionMode::HardCut, 0, 200_000)));
    }

    #[test]
    fn plans_stay_within_the_players_limits() {
        let a = Song::new(124.0).read();
        let d = auto_plan(&a, &a);
        assert!(sane(&d, &a, &a));
        let plan = to_seam_plan(&d, a.length_ms, a.length_ms).unwrap();
        assert_eq!((plan.fade_ms, plan.end_ms, plan.in_ms), (d.fade_ms, a.length_ms - d.out_trim_ms, d.in_offset_ms));
        assert_eq!(plan.due_ms + plan.fade_ms, plan.end_ms);
        let edge = to_edge(&d, "a", "b");
        assert_eq!((edge.mode, edge.out_trim_ms, edge.in_offset_ms), (d.mode, d.out_trim_ms, d.in_offset_ms));
        // A song too short to trim is never trimmed into nothing.
        let short = TrackAnalysis { length_ms: 20_000, trim_out_ms: 9_000, trim_in_ms: 9_000, ..a.clone() };
        assert!(sane(&auto_plan(&short, &short), &short, &short));
    }

    #[test]
    fn a_reading_is_small_and_kept_until_its_file_changes() {
        let a = Song::new(124.0).read();
        let json = serde_json::to_string(&a).unwrap();
        assert!(json.len() <= 300, "{} bytes: {json}", json.len());
        assert_eq!(serde_json::from_str::<TrackAnalysis>(&json).unwrap(), a);

        let dir = crate::config::dir().join("analyze-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.opus");
        std::fs::write(&path, [0u8; 100]).unwrap();
        let key = "test:analyze-kept";
        let reads = std::cell::Cell::new(0);
        let read = |_: &Path| {
            reads.set(reads.get() + 1);
            Some(a.clone())
        };
        assert_eq!(ensure_with(key, &path, read), Some(a.clone()));
        assert_eq!(ensure_with(key, &path, read), Some(a.clone()));
        assert_eq!(reads.get(), 1, "read once ever");
        assert_eq!(get(key), Some(a.clone()));
        // Changed on disk: read again.
        std::fs::write(&path, [0u8; 101]).unwrap();
        ensure_with(key, &path, read);
        assert_eq!(reads.get(), 2);
        // Kept by an older way of reading: read again.
        READINGS.edit(|r| r.get_mut(key).unwrap().analysis.schema = 0);
        assert_eq!(get(key), None);
        ensure_with(key, &path, read);
        assert_eq!(reads.get(), 3);
        assert_eq!(get(key), Some(a));
    }

    #[test]
    fn ffmpegs_length_is_read() {
        let err = "Input #0, ogg, from 'x.opus':\n  Duration: 00:03:21.45, start: 0.000000, bitrate: 128 kb/s\n";
        assert_eq!(duration_of(err), Some(201_450));
        assert_eq!(duration_of("nothing"), None);
        assert_eq!(duration_of("  Duration: 00:00:00.00, start: 0"), None);
        assert_eq!(duration_of("  Duration: -00:00:05.00, start: 0"), None);
        assert_eq!(duration_of("  Duration: NaN:00:05.00, start: 0"), None);
        assert_eq!(duration_of("  Duration: N/A, start: 0"), None);
    }

    /// Every number in a reading is a number, and it comes back from its file as it went.
    fn round_trips(a: &TrackAnalysis) {
        let floats = [a.body_rms, a.bpm.unwrap_or(0.0), a.bpm_conf, a.bar_conf, a.outro_bass, a.intro_bass, a.outro_energy, a.intro_energy, a.key_conf];
        assert!(floats.iter().all(|f| f.is_finite()), "{a:?}");
        let json = serde_json::to_string(a).unwrap();
        assert!(!json.contains("null"), "{json}");
        assert_eq!(&serde_json::from_str::<TrackAnalysis>(&json).unwrap(), a);
    }

    #[test]
    fn broken_samples_never_reach_the_reading() {
        let mut pcm = Song::new(124.0).render();
        let n = pcm.len();
        // (A few hundred, here and there: spread out evenly they would be a beat of their own.)
        let mut at = 12_345usize;
        for i in 0..400 {
            at = (at * 1_103_515_245 + 12_345) % n;
            pcm[at] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30][i % 4];
        }
        let intro = &pcm[..samples((INTRO_SECS * 1000) as f64) as usize];
        let outro = &pcm[n - samples((OUTRO_SECS * 1000) as f64) as usize..];
        let a = analyze_edges(intro, outro, ms(n as f64).round() as u32).expect("read");
        round_trips(&a);
        assert!(near(a.bpm.unwrap() as f64, 124.0, 1.0), "{a:?}");
        // All of it broken: nothing to read, rather than a reading of nonsense.
        let broken = vec![f32::NAN; samples(40_000.0) as usize];
        assert_eq!(analyze_edges(&broken, &broken, 40_000), None);
    }

    #[test]
    fn a_song_shorter_than_the_intro_read_is_read_once() {
        let mut song = Song::new(124.0);
        song.length_ms = 20_000.0;
        let pcm = song.render();
        // (As `analyze_file` reads it: one edge, both ends.)
        let ie = Edge::of(&pcm, 0.0);
        let a = analyze(&ie, &ie, ms(pcm.len() as f64).round() as u32).expect("read");
        round_trips(&a);
        assert_eq!(a.length_ms, 20_000);
        assert!(near(a.bpm.unwrap() as f64, 124.0, 1.0), "{a:?}");
        assert!(near(a.intro_beat_ms.unwrap() as f64, song.first_beat(), 12.0), "{a:?}");
        assert!(near(a.outro_beat_ms.unwrap() as f64, song.last_downbeat(), 12.0), "{a:?}");
        assert!(a.trim_in_ms < a.length_ms && a.trim_out_ms < a.length_ms);
    }
}
