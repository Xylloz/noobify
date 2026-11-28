//! Sound output for songs decoded here. Opens the speakers at their own sample rate
//! (48 kHz on most PCs) so audio is decoded straight to it, instead of being squeezed
//! through 44.1 kHz and resampled a second time by Windows.

use crate::Locked;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    _stream: cpal::Stream,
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
                    let target = if shared.paused.load(Ordering::Relaxed) || crate::offscreen() { 0.0 } else { crate::player::loudness(v) };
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
        Ok(Self { shared, rate, room: rate as usize * 2 / 5, _stream: stream })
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

    /// Lets the last queued sound play out, for a song that reached its end.
    pub fn drain(&self, give_up: impl Fn() -> bool) {
        while self.waiting() > 0 && !self.broken() && !give_up() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
