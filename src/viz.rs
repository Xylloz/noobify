//! Spectrum visualiser, in the spirit of `cava`: listens to whatever this PC is
//! playing (so it works for Spotify and YouTube alike) and turns it into bars.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Samples analysed at a time: long enough to tell bass notes apart. A fresh
/// analysis runs for every frame drawn, so the picture still follows within a frame.
const WINDOW: usize = 4096;

pub struct Viz {
    samples: Arc<Mutex<VecDeque<f32>>>,
    rate: f32,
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
    _stream: cpal::Stream,
}

/// The sound noobify itself is sending to the speakers right now (mono), its sample
/// rate, and when it was last added to. Drawing from this instead of listening to
/// the speakers keeps the picture in step with the music and deaf to other apps.
pub static TAP: Mutex<(VecDeque<f32>, f32, Option<std::time::Instant>)> = Mutex::new((VecDeque::new(), 48000.0, None));

/// Called by the sound output with each block it plays.
pub fn tap(block: &[f32], rate: f32) {
    let mut tap = TAP.lock().unwrap();
    tap.0.extend(block.iter().copied());
    let extra = tap.0.len().saturating_sub(WINDOW);
    tap.0.drain(..extra);
    (tap.1, tap.2) = (rate, Some(std::time::Instant::now()));
}

impl Viz {
    /// Starts listening to the default output device.
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("no audio output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        if config.sample_format() != cpal::SampleFormat::F32 {
            return Err("unsupported audio format".into());
        }
        let (rate, channels) = (config.sample_rate().0 as f32, config.channels() as usize);
        let samples = Arc::new(Mutex::new(VecDeque::with_capacity(WINDOW * 2)));
        let sink = samples.clone();
        // An input stream on an output device captures what is being played.
        let stream = device
            .build_input_stream(
                &config.into(),
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    let mut buf = sink.lock().unwrap();
                    for frame in data.chunks(channels.max(1)) {
                        buf.push_back(frame.iter().sum::<f32>() / frame.len() as f32);
                    }
                    let extra = buf.len().saturating_sub(WINDOW);
                    buf.drain(..extra);
                },
                |_| {},
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { samples, rate, bars: Vec::new(), peaks: Vec::new(), peak: 0.05, fall: Vec::new(), last: Vec::new(), flux: 0.0, beat: 0.0, hann: (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect(), _stream: stream })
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
        // Our own output when it is the one playing; otherwise whatever the speakers carry.
        let own = {
            let tap = TAP.lock().unwrap();
            tap.2.is_some_and(|at| at.elapsed().as_millis() < 250).then(|| (tap.0.iter().copied().collect::<Vec<f32>>(), tap.1))
        };
        let (mut re, rate) = match own {
            Some(own) => own,
            None => (self.samples.lock().unwrap().iter().copied().collect(), self.rate),
        };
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
            // The reference level follows the loudest band up at once and sinks slowly,
            // so quiet and loud music both fill the height without pumping.
            self.peak = (self.peak * (-dt * 0.6).exp()).max(loudest).max(0.002);
            for t in &mut target {
                // Decibels below the reference, as the ear hears it: 0 dB is the top,
                // 40 dB down is the floor. The curve keeps quiet bands low, so peaks stand out.
                let db = 20.0 * (*t / self.peak).max(1e-6).log10();
                *t = ((db + 40.0) / 38.0).clamp(0.0, 1.0).powf(1.5);
            }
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
