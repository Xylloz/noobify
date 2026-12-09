//! A ten-band equaliser, run on the sound just before it reaches the speakers, so a
//! moved slider is heard at once.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

/// Centre of each band, in Hz: one per octave.
pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
/// The most a band can be raised or lowered, in dB.
pub const RANGE: f32 = 12.0;

pub const PRESETS: [(&str, [f32; 10]); 7] = [
    ("Flat", [0.0; 10]),
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Warm", [3.0, 3.0, 2.0, 1.0, 0.0, 0.0, -1.0, -1.0, -2.0, -2.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 0.0, 2.0, 3.5, 3.5, 2.0, 0.0, -1.0]),
    ("Bright", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.5, 4.5, 5.0]),
    ("Loudness", [5.0, 4.0, 2.0, 0.0, -1.0, -1.0, 0.0, 2.0, 4.0, 4.5]),
    ("Electronic", [5.0, 4.5, 2.0, 0.0, -2.0, 0.0, 1.0, 2.5, 4.0, 4.5]),
];

static ON: AtomicBool = AtomicBool::new(false);
/// Each band's gain in hundredths of a dB.
static GAINS: [AtomicI32; 10] = [const { AtomicI32::new(0) }; 10];
/// Goes up with every change, so the audio thread knows to pick the settings up.
static VERSION: AtomicU32 = AtomicU32::new(1);

/// Applies new settings to whatever is playing.
pub fn set(on: bool, gains: &[f32; 10]) {
    ON.store(on, Ordering::Relaxed);
    for (slot, gain) in GAINS.iter().zip(gains) {
        slot.store((gain.clamp(-RANGE, RANGE) * 100.0) as i32, Ordering::Relaxed);
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// The filters for one output stream. Lives on the audio thread.
pub struct Eq {
    seen: u32,
    /// Bands in use (those left at 0 dB cost nothing): b0, b1, b2, a1, a2.
    bands: Vec<[f32; 5]>,
    /// Filter memory per band, for the left and right channel.
    memory: Vec<[[f32; 2]; 2]>,
    /// Turned down by half as much as the loudest band is turned up. By all of it, a
    /// boost was never heard as one: "Bass boost" left the bass where it was and made
    /// everything else quieter. The peaks the other half lets through are rounded off.
    headroom: f32,
}

impl Eq {
    pub fn new() -> Self {
        Self { seen: 0, bands: Vec::new(), memory: Vec::new(), headroom: 1.0 }
    }

    /// Picks up changed settings. Call once per block of sound, not per sample.
    pub fn sync(&mut self, rate: f32) {
        let version = VERSION.load(Ordering::Relaxed);
        if version == self.seen {
            return;
        }
        self.seen = version;
        let gains: [f32; 10] = std::array::from_fn(|i| GAINS[i].load(Ordering::Relaxed) as f32 / 100.0);
        self.tune(ON.load(Ordering::Relaxed), &gains, rate);
    }

    /// Its bands made for these settings (`gains` in dB), at `rate`.
    fn tune(&mut self, on: bool, gains: &[f32; 10], rate: f32) {
        self.bands.clear();
        let mut most = 0.0f32;
        if on {
            for (hz, db) in BANDS.iter().zip(gains) {
                let db = *db;
                if db.abs() < 0.05 || *hz > rate * 0.45 {
                    continue;
                }
                most = most.max(db);
                // A peaking filter one octave wide (the standard "cookbook" form).
                let a = 10f32.powf(db / 40.0);
                let w = std::f32::consts::TAU * hz / rate;
                let alpha = w.sin() / (2.0 * 1.41);
                let a0 = 1.0 + alpha / a;
                self.bands.push([(1.0 + alpha * a) / a0, -2.0 * w.cos() / a0, (1.0 - alpha * a) / a0, -2.0 * w.cos() / a0, (1.0 - alpha / a) / a0]);
            }
        }
        // Memory is kept where the number of bands is unchanged, so dragging a slider
        // does not click.
        self.memory.resize(self.bands.len(), [[0.0; 2]; 2]);
        self.headroom = 10f32.powf(-most / 40.0);
    }

    /// One stereo sample through every band.
    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.bands.is_empty() {
            return (l, r);
        }
        let mut x = [l * self.headroom, r * self.headroom];
        for (c, m) in self.bands.iter().zip(&mut self.memory) {
            for (x, z) in x.iter_mut().zip(m.iter_mut()) {
                let y = c[0] * *x + z[0];
                z[0] = c[1] * *x - c[3] * y + z[1];
                z[1] = c[2] * *x - c[4] * y;
                *x = y;
            }
        }
        // Sound that isn't a number (a damaged file's) would stay in the filters'
        // memory, and so in every sample after it, for as long as the speakers are
        // open: let go of, with that sample, and the next comes out as it should.
        if !(x[0].is_finite() && x[1].is_finite()) {
            self.memory.fill([[0.0; 2]; 2]);
            return (0.0, 0.0);
        }
        (soft(x[0]), soft(x[1]))
    }
}

/// Leaves a sample alone up to 0.8 of full scale and bends what is above towards 1,
/// so a boosted peak is rounded off, not cut off.
#[inline]
pub(crate) fn soft(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    if x.abs() <= KNEE { x } else { x.signum() * (KNEE + (1.0 - KNEE) * ((x.abs() - KNEE) / (1.0 - KNEE)).tanh()) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// How much louder (dB) a steady tone of `hz` comes out than it went in.
    fn change(eq: &mut Eq, hz: f32) -> f32 {
        let rate = 48000.0;
        let (mut peak_in, mut peak_out) = (0.0f32, 0.0f32);
        for n in 0..48000 {
            // (Quiet enough that no peak reaches where they are rounded off.)
            let x = (std::f32::consts::TAU * hz * n as f32 / rate).sin() * 0.25;
            let (y, _) = eq.run(x, x);
            if n > 24000 {
                (peak_in, peak_out) = (peak_in.max(x.abs()), peak_out.max(y.abs()));
            }
        }
        20.0 * (peak_out / peak_in).log10()
    }

    /// An equaliser set to `gains` (dB) at `rate`, whatever Settings say (for the tests
    /// of other modules: the settings are one for the whole run).
    pub(crate) fn tuned(gains: &[f32; 10], rate: f32) -> Eq {
        let mut eq = Eq::new();
        eq.seen = VERSION.load(Ordering::Relaxed);
        eq.tune(true, gains, rate);
        eq
    }

    /// Whether nothing in its memory is anything but a number.
    pub(crate) fn clean(eq: &Eq) -> bool {
        eq.memory.iter().flatten().flatten().all(|z| z.is_finite())
    }

    #[test]
    fn bands_boost_and_cut_where_they_should() {
        let mut gains = [0.0; 10];
        (gains[1], gains[7]) = (6.0, -6.0); // 62 Hz up, 4 kHz down
        set(true, &gains);
        let mut eq = Eq::new();
        eq.sync(48000.0);
        // Everything is turned down 3 dB (half the boost) for headroom, so the boosted
        // band is heard 3 dB up, and the rest 3 dB down.
        assert!((change(&mut eq, 62.0) - 3.0).abs() < 0.3, "62 Hz: {}", change(&mut eq, 62.0));
        assert!((change(&mut eq, 4000.0) + 9.0).abs() < 0.3, "4 kHz: {}", change(&mut eq, 4000.0));
        assert!((change(&mut eq, 600.0) + 3.0).abs() < 0.5, "600 Hz: {}", change(&mut eq, 600.0));
        set(false, &gains);
        eq.sync(48000.0);
        assert!(change(&mut eq, 62.0).abs() < 0.01);
    }
}
