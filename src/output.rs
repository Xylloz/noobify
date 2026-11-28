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

/// The speakers Windows plays through now.
fn default_speakers() -> Option<Speakers> {
    cpal::default_host().default_output_device().map(Speakers::Device)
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
}

impl Watch {
    fn new(opened: Option<Speakers>) -> Self {
        Self { opened, every: Duration::from_secs(1), asked: std::cell::Cell::new(Instant::now()) }
    }

    /// `now` gives the default speakers; it is asked only when a look is due.
    fn moved(&self, now: impl FnOnce() -> Option<Speakers>) -> bool {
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
    Some(cpal::default_host().default_output_device()?.default_output_config().ok()?.sample_rate().0)
}

impl Output {
    pub fn open(volume: Arc<AtomicU32>) -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("No audio output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let (rate, channels) = (config.sample_rate().0, config.channels() as usize);
        let watch = Watch::new(Some(Speakers::Device(device.clone())));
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
                            let (l, r) = eq.run(queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0));
                            heard.push((l + r) * 0.5); // for the visualiser, before the volume
                            (l * gain, r * gain)
                        };
                        place(frame, l, r);
                    }
                    drop(queue);
                    if dry > 0 {
                        shared.dry.fetch_add(dry, Ordering::Relaxed);
                    }
                    if !heard.is_empty() {
                        crate::viz::tap(&heard, rate);
                        heard.clear();
                    }
                },
                on_error,
                None,
            )
        }
        let stream_config: cpal::StreamConfig = config.clone().into();
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &stream_config, channels, fill, on_error),
            cpal::SampleFormat::I16 => build::<i16>(&device, &stream_config, channels, fill, on_error),
            cpal::SampleFormat::I32 => build::<i32>(&device, &stream_config, channels, fill, on_error),
            cpal::SampleFormat::U16 => build::<u16>(&device, &stream_config, channels, fill, on_error),
            other => return Err(format!("Unsupported audio format {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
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

    /// Opens the default speakers as they are now.
    fn open() -> Result<Self, String> {
        let device = cpal::default_host().default_output_device().ok_or("No audio output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let (rate, channels) = (config.sample_rate().0, config.channels() as usize);
        let fed = Fed::new();
        fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig, channels: usize, fed: Arc<Fed>) -> Result<cpal::Stream, cpal::BuildStreamError> {
            let fail = fed.clone();
            device.build_output_stream(
                config,
                move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                    // (A test run plays everything, but silently.)
                    let silent = silent();
                    let mut queue = fed.queue.locked();
                    if !queue.is_empty() {
                        fed.heard.store(true, Ordering::Relaxed);
                    }
                    for frame in out.chunks_mut(channels) {
                        let (l, r) = (queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0));
                        if silent { place(frame, 0.0, 0.0) } else { place(frame, l, r) }
                    }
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
            cpal::SampleFormat::F32 => build::<f32>(&device, &stream_config, channels, fed.clone()),
            cpal::SampleFormat::I16 => build::<i16>(&device, &stream_config, channels, fed.clone()),
            cpal::SampleFormat::I32 => build::<i32>(&device, &stream_config, channels, fed.clone()),
            cpal::SampleFormat::U16 => build::<u16>(&device, &stream_config, channels, fed.clone()),
            other => return Err(format!("Unsupported audio format {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        crate::trace(&format!("spotify: speakers opened at {rate} Hz, {channels} channels"));
        Ok(Self::new(rate, Some(Speakers::Device(device)), Some(stream), fed))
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
