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

struct Shared {
    /// Stereo samples waiting to be played, left then right.
    queue: Mutex<VecDeque<f32>>,
    paused: AtomicBool,
    /// Set when the device goes away (unplugged, or the default device changed).
    broken: AtomicBool,
    /// Bits of an `f32` between 0 and 1.
    volume: Arc<AtomicU32>,
    /// Frames the device asked for while playing and the queue had none, once sound
    /// had begun: the sound broke up (`dry_ms`).
    dry: AtomicU64,
    begun: AtomicBool,
}

pub struct Output {
    shared: Arc<Shared>,
    /// Samples per second the device runs at; decode to exactly this.
    pub rate: u32,
    /// How many samples the queue may hold: about a fifth of a second.
    room: usize,
    watch: Watch,
    _stream: cpal::Stream,
}

/// Some speakers, told apart by Windows' own id for them. (Not by name: two can share
/// one, and cpal's reading of it can panic while a device is being plugged in or out.)
enum Speakers {
    Device(cpal::Device),
    #[cfg(test)]
    Named(&'static str),
}

impl Speakers {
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
            (Self::Device(_), Self::Device(_)) => true,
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
    output_device().map(Speakers::Device)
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
}

impl Watch {
    fn new(opened: Option<Speakers>) -> Self {
        Self { opened, every: Duration::from_secs(1), asked: std::cell::Cell::new(Instant::now()), hooks: fault::Hooks::now() }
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
    /// Windows' default if the one picked won't open.
    pub fn open(volume: Arc<AtomicU32>) -> Result<Self, String> {
        open_on(|device| Self::open_device(volume.clone(), device))
    }

    fn open_device(volume: Arc<AtomicU32>, device: cpal::Device) -> Result<Self, String> {
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let channels = config.channels() as usize;
        let watch = Watch::new(Some(Speakers::Device(device.clone())));
        // (The device's own rate, but for a test's `device-switch`: see `fault`.)
        let hooks = watch.hooks;
        let rate = hooks.rate(config.sample_rate().0);
        let pace = hooks.pace(config.sample_rate().0);
        let shared = Arc::new(Shared { queue: Mutex::new(VecDeque::new()), paused: AtomicBool::new(false), broken: AtomicBool::new(false), volume, dry: AtomicU64::new(0), begun: AtomicBool::new(false) });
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
            mut pace: fault::Pace,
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
                    // (A test run plays everything, but silently.)
                    let target = if shared.paused.load(Ordering::Relaxed) || silent() { 0.0 } else { crate::player::loudness(v) };
                    eq.sync(rate);
                    let mut queue = shared.queue.locked();
                    let (mut dry, begun) = (0, shared.begun.load(Ordering::Relaxed));
                    if !queue.is_empty() {
                        crate::speed::sounding();
                    }
                    for frame in out.chunks_mut(channels) {
                        gain += (target - gain) * 0.002;
                        let (l, r) = if shared.paused.load(Ordering::Relaxed) && gain < 0.0005 {
                            (0.0, 0.0) // paused and faded out: hold the queue as it is
                        } else {
                            dry += (begun && queue.is_empty() && !shared.paused.load(Ordering::Relaxed)) as u64;
                            let (l, r) = pace.frame(&mut queue);
                            let (l, r) = eq.run(l, r);
                            heard.push((l + r) * 0.5); // for the visualiser, before the volume
                            (l * gain, r * gain)
                        };
                        place(frame, l, r);
                    }
                    drop(queue);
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
            cpal::SampleFormat::F32 => build::<f32>(&device, &stream_config, channels, fill, on_error, hooks, pace),
            cpal::SampleFormat::I16 => build::<i16>(&device, &stream_config, channels, fill, on_error, hooks, pace),
            cpal::SampleFormat::I32 => build::<i32>(&device, &stream_config, channels, fill, on_error, hooks, pace),
            cpal::SampleFormat::U16 => build::<u16>(&device, &stream_config, channels, fill, on_error, hooks, pace),
            other => return Err(format!("Unsupported audio format {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        fault::opened("output", rate);
        Ok(Self { shared, rate, room: rate as usize * 2 / 5, watch, _stream: stream })
    }

    /// Queues stereo samples, waiting while the queue is full. Returns false if the
    /// device went away or `give_up` said to stop waiting.
    pub fn write(&self, samples: &[f32], give_up: impl Fn() -> bool) -> bool {
        loop {
            if self.broken() {
                return false;
            }
            {
                let mut queue = self.shared.queue.locked();
                if queue.len() < self.room {
                    queue.extend(samples.iter().copied());
                    self.shared.begun.store(true, Ordering::Relaxed);
                    return true;
                }
            }
            if give_up() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    /// Frames queued but not yet heard.
    pub fn waiting(&self) -> u64 {
        (self.shared.queue.locked().len() / 2) as u64
    }

    /// Drops what is queued, so a seek or skip is heard at once. (The silence until
    /// the sound from there comes is not the sound breaking up.)
    pub fn clear(&self) {
        self.shared.queue.locked().clear();
        self.shared.begun.store(false, Ordering::Relaxed);
        crate::speed::cleared();
    }

    /// How long, in all, the sound has broken up since the speakers opened (ms): the
    /// device asked for more while nothing was queued, as when what feeds it stalled.
    pub fn dry_ms(&self) -> u64 {
        self.shared.dry.load(Ordering::Relaxed) * 1000 / self.rate as u64
    }

    pub fn pause(&self, on: bool) {
        self.shared.paused.store(on, Ordering::Relaxed);
    }

    pub fn broken(&self) -> bool {
        self.shared.broken.load(Ordering::Relaxed)
    }

    /// Counts the speakers as gone once Windows plays through others (looked at about
    /// once a second), so they are opened again just as after a stream error.
    pub fn watch(&self) {
        if self.watch.moved(default_speakers) {
            crate::trace("audio: the default speakers changed");
            self.shared.broken.store(true, Ordering::Relaxed);
        }
    }

    /// Lets the last queued sound play out, for a song that reached its end.
    pub fn drain(&self, give_up: impl Fn() -> bool) {
        while self.waiting() > 0 && !self.broken() && !give_up() {
            std::thread::sleep(Duration::from_millis(10));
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
        let mut line = Self::new(rate, Some(Speakers::Device(device)), Some(stream), fed);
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
}
