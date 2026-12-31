//! The sound on its way to the phone (see `companion`), beside or in place of this
//! computer's speakers. The speakers' callback hands over what it plays, after the
//! crossfade and the equaliser and before the volume (`Tap`), into a ring of a quarter
//! second; a thread takes it from there, brings it to 48 kHz and makes Opus of it
//! (`encode`).
//!
//! In the callback nothing waits, nothing is allocated and nothing is sent: the ring is
//! numbers read and written whole (`AtomicU64`, one a stereo frame), and one that is
//! full loses what is new, never the speakers' time.
//!
//! While the phone is what plays (`OutputTarget::CompanionOnly`) this computer is
//! silent, and stays so whatever becomes of the phone: gone for `AWAY_MS`, the music
//! pauses (`guard`), and only somebody at this computer brings it back to the speakers
//! (`pressed`).

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Where the music is heard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutputTarget {
    Speakers = 0,
    CompanionOnly = 1,
}

/// The rate sound is sent at, and one Opus packet of it: 20 ms.
pub const RATE: u32 = 48_000;
pub const FRAME: usize = 960;
/// Bits a second.
const BITRATE: i32 = 160_000;
/// The longest Opus packet there is, and room to spare.
const MOST_PACKET: usize = 1500;
/// How long the phone may show no sign of hearing before the music pauses.
pub const AWAY_MS: u64 = 5_000;
/// How often that is looked at.
const LOOK: Duration = Duration::from_millis(100);
/// Frames the ring has: a quarter second at 192 kHz. At a lower rate, a quarter second
/// of it is used.
const SLOTS: usize = 48_000;

/// Where an epoch begins in the ring.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Mark {
    at: u64,
    epoch: u32,
    rate: u32,
}

/// Between the callback that plays and the thread that sends. One for the program
/// (`link`); the tests make their own.
pub struct Link {
    target: AtomicU8,
    slots: Box<[AtomicU64]>,
    /// Frames ever written and ever taken: where each side is, modulo `SLOTS`.
    head: AtomicU64,
    tail: AtomicU64,
    /// The latest mark. Written by the tap alone; `turn` is odd while it is.
    turn: AtomicU32,
    mark_at: AtomicU64,
    mark_epoch: AtomicU32,
    mark_rate: AtomicU32,
    /// Asked by whoever takes: begin an epoch with the next sound.
    renew: AtomicBool,
    /// The tap that may write (the speakers opened last), and whether one is writing.
    owner: AtomicU64,
    writing: AtomicBool,
    /// Whether somebody takes.
    taking: AtomicBool,
    /// When the phone last showed it hears (ms on `now_ms`'s clock); 0: never.
    heard_at: AtomicU64,
    /// Looked after already (see `guard`).
    guarded: AtomicBool,
}

/// Milliseconds since the first ask, from 1.
fn now_ms() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64 + 1
}

/// The program's own link.
pub fn link() -> &'static Arc<Link> {
    static LINK: LazyLock<Arc<Link>> = LazyLock::new(|| Arc::new(Link::new()));
    &LINK
}

impl Link {
    pub fn new() -> Self {
        Self {
            target: AtomicU8::new(OutputTarget::Speakers as u8),
            slots: (0..SLOTS).map(|_| AtomicU64::new(0)).collect(),
            head: AtomicU64::new(0),
            tail: AtomicU64::new(0),
            turn: AtomicU32::new(0),
            mark_at: AtomicU64::new(0),
            mark_epoch: AtomicU32::new(0),
            mark_rate: AtomicU32::new(RATE),
            renew: AtomicBool::new(false),
            owner: AtomicU64::new(0),
            writing: AtomicBool::new(false),
            taking: AtomicBool::new(false),
            heard_at: AtomicU64::new(0),
            guarded: AtomicBool::new(false),
        }
    }

    pub fn target(&self) -> OutputTarget {
        if self.target.load(Ordering::Acquire) == OutputTarget::CompanionOnly as u8 { OutputTarget::CompanionOnly } else { OutputTarget::Speakers }
    }

    pub fn set_target(&self, to: OutputTarget) {
        // (To the phone, which asked just now: it is here.)
        if to == OutputTarget::CompanionOnly {
            self.heard();
        }
        self.target.store(to as u8, Ordering::Release);
    }

    /// The epoch the sound is in now.
    pub fn epoch(&self) -> u32 {
        self.mark_epoch.load(Ordering::Acquire)
    }

    /// The epoch, and how far into it (ms) sound has been taken from the player.
    pub fn captured(&self) -> (u32, u64) {
        let head = self.head.load(Ordering::Acquire);
        let mark = self.mark();
        (mark.epoch, head.saturating_sub(mark.at) * 1000 / mark.rate.max(1) as u64)
    }

    /// The phone showed that it is there and hears.
    pub fn heard(&self) {
        self.heard_at.store(now_ms(), Ordering::Release);
    }

    /// Whether the phone has shown no sign of hearing for `AWAY_MS`.
    pub fn away(&self) -> bool {
        let at = self.heard_at.load(Ordering::Acquire);
        at == 0 || now_ms().saturating_sub(at) >= AWAY_MS
    }

    fn mark(&self) -> Mark {
        loop {
            let turn = self.turn.load(Ordering::Acquire);
            let mark = Mark { at: self.mark_at.load(Ordering::Acquire), epoch: self.mark_epoch.load(Ordering::Acquire), rate: self.mark_rate.load(Ordering::Acquire) };
            if turn & 1 == 0 && self.turn.load(Ordering::Acquire) == turn {
                return mark;
            }
            std::hint::spin_loop();
        }
    }

    /// (By the tap alone, while it holds `writing`.)
    fn set_mark(&self, at: u64, rate: u32) {
        self.turn.fetch_add(1, Ordering::AcqRel);
        self.mark_at.store(at, Ordering::Release);
        self.mark_rate.store(rate, Ordering::Release);
        self.mark_epoch.fetch_add(1, Ordering::AcqRel);
        self.turn.fetch_add(1, Ordering::AcqRel);
    }

    /// The way in for the speakers opened just now, at `rate`: any opened before them
    /// write no more.
    pub fn tap(self: &Arc<Self>, rate: u32) -> Tap {
        static TAPS: AtomicU64 = AtomicU64::new(0);
        let id = TAPS.fetch_add(1, Ordering::Relaxed) + 1;
        self.owner.store(id, Ordering::Release);
        Tap { link: self.clone(), id, rate, room: ((rate / 4) as u64).clamp(1, SLOTS as u64), head: 0, tail: 0, cuts: 0, feeding: false, begun: false, lost: false }
    }

    /// The way out, for one at a time; None while another has it.
    pub fn take(self: &Arc<Self>) -> Option<Taker> {
        if self.taking.swap(true, Ordering::AcqRel) {
            return None;
        }
        let mark = self.mark();
        self.tail.store(self.head.load(Ordering::Acquire), Ordering::Release);
        self.renew.store(true, Ordering::Release);
        Some(Taker { link: self.clone(), mark })
    }
}

/// Where the speakers' callback puts what it plays. Nothing here waits or allocates.
pub struct Tap {
    link: Arc<Link>,
    id: u64,
    rate: u32,
    room: u64,
    /// Where it is in the ring, over one block.
    head: u64,
    tail: u64,
    /// The decks' count of cuts (see `output::Decks::cuts`) as last seen.
    cuts: u64,
    feeding: bool,
    begun: bool,
    /// The ring was full: nothing more goes in until it is half empty, and then in an
    /// epoch of its own.
    lost: bool,
}

impl Tap {
    pub fn target(&self) -> OutputTarget {
        self.link.target()
    }

    /// Before a block: whether its frames are to be put in. `playing`: not paused;
    /// `cuts`: how often the sound was cut (a seek, a skip). Each of the two, and a
    /// switch of output, begins an epoch, there and then.
    pub fn begin(&mut self, playing: bool, cuts: u64) -> bool {
        let link = &*self.link;
        let on = playing && link.target() == OutputTarget::CompanionOnly;
        if !on && !self.feeding {
            return false;
        }
        // (Speakers opened since write now, or these are the last of the ones before:
        // the block is left out, never waited for.)
        if link.owner.load(Ordering::Acquire) != self.id || link.writing.swap(true, Ordering::AcqRel) {
            (self.feeding, self.begun) = (false, false);
            return false;
        }
        self.head = link.head.load(Ordering::Acquire);
        self.tail = link.tail.load(Ordering::Acquire);
        let empty_enough = self.head.saturating_sub(self.tail) <= self.room / 2;
        let found = self.lost && empty_enough;
        let asked = on && link.renew.swap(false, Ordering::AcqRel);
        if !on || !self.begun || cuts != self.cuts || found || asked {
            link.set_mark(self.head, self.rate);
            self.begun = true;
        }
        self.cuts = cuts;
        self.lost &= !found;
        self.feeding = on;
        if !on {
            link.writing.store(false, Ordering::Release);
        }
        on
    }

    /// One stereo frame, full scale.
    #[inline]
    pub fn put(&mut self, l: f32, r: f32) {
        self.lost |= self.head.saturating_sub(self.tail) >= self.room;
        if self.lost {
            return;
        }
        let both = (l.to_bits() as u64) << 32 | r.to_bits() as u64;
        self.link.slots[(self.head % SLOTS as u64) as usize].store(both, Ordering::Relaxed);
        self.head += 1;
    }

    /// After a block `begin` said yes to: its frames are there to take.
    pub fn end(&mut self) {
        self.link.head.store(self.head, Ordering::Release);
        self.link.writing.store(false, Ordering::Release);
    }
}

impl Drop for Tap {
    /// The speakers were let go of with sound going out: the epoch ends with them.
    fn drop(&mut self) {
        self.begin(false, self.cuts);
    }
}

/// Takes what the tap put in.
pub struct Taker {
    link: Arc<Link>,
    mark: Mark,
}

impl Taker {
    /// Fills `out` (left, right, …) as far as there is sound, and says how many samples.
    /// With them, the mark they come after when it is a new one: sound from before it,
    /// not taken yet, is dropped.
    fn pull(&mut self, out: &mut [f32]) -> (usize, Option<Mark>) {
        let link = &*self.link;
        // (In this order: a frame seen is never one from after a mark not seen.)
        let head = link.head.load(Ordering::Acquire);
        let mark = link.mark();
        let mut tail = link.tail.load(Ordering::Relaxed);
        let new = (mark != self.mark).then_some(mark);
        if new.is_some() {
            self.mark = mark;
            tail = tail.max(mark.at);
        }
        let n = (head.saturating_sub(tail) as usize).min(out.len() / 2);
        for (i, frame) in out.chunks_exact_mut(2).take(n).enumerate() {
            let both = link.slots[((tail + i as u64) % SLOTS as u64) as usize].load(Ordering::Relaxed);
            (frame[0], frame[1]) = (f32::from_bits((both >> 32) as u32), f32::from_bits(both as u32));
        }
        link.tail.store(tail + n as u64, Ordering::Release);
        (n * 2, new)
    }

    /// All there is, as many samples as are said.
    #[cfg(test)]
    pub fn pull_all(&mut self, out: &mut [f32]) -> usize {
        let mut n = 0;
        loop {
            let got = self.pull(&mut out[n..]).0;
            if got == 0 {
                return n;
            }
            n += got;
        }
    }

    /// Too much is waiting to be sent: the next sound begins an epoch.
    pub fn renew(&self) {
        self.link.renew.store(true, Ordering::Release);
    }
}

impl Drop for Taker {
    fn drop(&mut self) {
        self.link.taking.store(false, Ordering::Release);
    }
}

/// Brings sound at another rate to 48 kHz: a windowed sinc, 32 frames wide.
struct Resampler {
    /// Frames of the source to one of ours.
    step: f64,
    /// Where the next of ours is, in frames of `held`.
    at: f64,
    held: Vec<[f32; 2]>,
    /// `PHASES + 1` rows of `TAPS`.
    table: Vec<f32>,
}

const TAPS: usize = 32;
const PHASES: usize = 512;

impl Resampler {
    /// None at 48 kHz, which goes as it is.
    fn new(rate: u32) -> Option<Self> {
        if rate == RATE || rate == 0 {
            return None;
        }
        let step = rate as f64 / RATE as f64;
        // (From a higher rate, what 48 kHz can't hold is taken out.)
        let cut = 0.95 * (1.0 / step).min(1.0);
        let half = TAPS as f64 / 2.0;
        let mut table = Vec::with_capacity((PHASES + 1) * TAPS);
        for p in 0..=PHASES {
            let row: Vec<f64> = (0..TAPS)
                .map(|i| {
                    let x = i as f64 - (half - 1.0) - p as f64 / PHASES as f64;
                    let sinc = if x == 0.0 { 1.0 } else { (std::f64::consts::PI * x * cut).sin() / (std::f64::consts::PI * x * cut) };
                    let w = (x / half).clamp(-1.0, 1.0);
                    sinc * (0.42 + 0.5 * (std::f64::consts::PI * w).cos() + 0.08 * (2.0 * std::f64::consts::PI * w).cos())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|v| (v / sum) as f32));
        }
        // (Silence before the first frame, so the first of ours is the first of theirs.)
        Some(Self { step, at: half - 1.0, held: vec![[0.0; 2]; TAPS / 2 - 1], table })
    }

    fn run(&mut self, from: &[f32], to: &mut Vec<f32>) {
        self.held.extend(from.chunks_exact(2).map(|f| [f[0], f[1]]));
        let half = TAPS / 2;
        loop {
            let i = self.at as usize;
            let Some(over) = self.held.get(i + 1 - half..i + 1 + half) else { break };
            let phase = (self.at - i as f64) * PHASES as f64;
            let (p, u) = (phase as usize, (phase - phase.floor()) as f32);
            let (a, b) = (&self.table[p * TAPS..(p + 1) * TAPS], &self.table[(p + 1).min(PHASES) * TAPS..]);
            let mut sum = [0f32; 2];
            for (n, f) in over.iter().enumerate() {
                let k = a[n] + (b[n] - a[n]) * u;
                sum[0] += f[0] * k;
                sum[1] += f[1] * k;
            }
            to.extend(sum);
            self.at += self.step;
        }
        let gone = (self.at as usize + 1).saturating_sub(half).min(self.held.len());
        self.held.drain(..gone);
        self.at -= gone as f64;
    }
}

/// The Opus encoder: 48 kHz, two channels, music, 160 kbit/s as the sound needs it.
/// (`unsafe-libopus` is the reference encoder, libopus 1.3.1, in Rust: nothing to build
/// or ship beside noobify.)
pub struct Opus {
    state: *mut unsafe_libopus::OpusEncoder,
    out: [u8; MOST_PACKET],
}

// SAFETY: the state is memory of its own with no tie to the thread that made it, and is
// reached through `&mut self` alone.
unsafe impl Send for Opus {}

impl Opus {
    pub fn new() -> Option<Self> {
        let mut error = 0;
        // SAFETY: creates a state of its own, or gives null and an error.
        let state = unsafe { unsafe_libopus::opus_encoder_create(RATE as i32, 2, unsafe_libopus::OPUS_APPLICATION_AUDIO, &mut error) };
        if state.is_null() || error != unsafe_libopus::OPUS_OK {
            return None;
        }
        let new = Self { state, out: [0; MOST_PACKET] };
        // SAFETY: a live encoder, and requests that take one integer.
        let set = unsafe {
            [
                unsafe_libopus::opus_encoder_ctl!(state, unsafe_libopus::OPUS_SET_BITRATE_REQUEST, BITRATE),
                unsafe_libopus::opus_encoder_ctl!(state, unsafe_libopus::OPUS_SET_VBR_REQUEST, 1i32),
                unsafe_libopus::opus_encoder_ctl!(state, unsafe_libopus::OPUS_SET_SIGNAL_REQUEST, unsafe_libopus::OPUS_SIGNAL_MUSIC),
            ]
        };
        set.iter().all(|&r| r == unsafe_libopus::OPUS_OK).then_some(new)
    }

    /// As new: what comes has nothing to do with what was.
    fn reset(&mut self) {
        // SAFETY: a live encoder, and a request that takes nothing.
        unsafe { unsafe_libopus::opus_encoder_ctl!(self.state, unsafe_libopus::OPUS_RESET_STATE,) };
    }

    /// One packet of `FRAME` stereo frames.
    pub fn encode(&mut self, pcm: &[f32]) -> Option<&[u8]> {
        if pcm.len() != FRAME * 2 {
            return None;
        }
        // SAFETY: a live encoder; `pcm` holds `FRAME` frames of two samples, and `out`
        // as many bytes as is said.
        let n = unsafe { unsafe_libopus::opus_encode_float(self.state, pcm.as_ptr(), FRAME as i32, self.out.as_mut_ptr(), MOST_PACKET as i32) };
        self.out.get(..usize::try_from(n).ok()?)
    }
}

impl Drop for Opus {
    fn drop(&mut self) {
        // SAFETY: made by `opus_encoder_create`, and let go of once.
        unsafe { unsafe_libopus::opus_encoder_destroy(self.state) }
    }
}

/// 20 ms of sound, ready to send.
#[derive(Clone, PartialEq, Debug)]
pub struct Packet {
    pub epoch: u32,
    pub pts_ms: u64,
    pub first: bool,
    pub opus: Vec<u8>,
}

/// Makes packets of what is played, until `over`: handed to `send`, which says whether
/// it kept up (if not, the next sound begins an epoch).
pub fn encode(mut from: Taker, over: &AtomicBool, mut send: impl FnMut(Packet) -> bool) {
    let Some(mut opus) = Opus::new() else {
        crate::trace("companion: no Opus encoder");
        return;
    };
    let mut raw = vec![0f32; FRAME * 2];
    let mut pcm: Vec<f32> = Vec::with_capacity(FRAME * 8);
    let (mut resampler, mut count, mut epoch) = (None, 0u64, None);
    while !over.load(Ordering::Acquire) {
        let (n, mark) = from.pull(&mut raw);
        if let Some(mark) = mark {
            opus.reset();
            pcm.clear();
            (resampler, count, epoch) = (Resampler::new(mark.rate), 0, Some(mark.epoch));
        }
        let Some(epoch) = epoch else {
            // (Sound from before the first mark is part of an epoch begun unseen.)
            std::thread::sleep(Duration::from_millis(3));
            continue;
        };
        match resampler.as_mut() {
            Some(r) => r.run(&raw[..n], &mut pcm),
            None => pcm.extend_from_slice(&raw[..n]),
        }
        while pcm.len() >= FRAME * 2 {
            // (A sample that is no number would stay in the encoder's memory.)
            pcm[..FRAME * 2].iter_mut().for_each(|s| *s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 });
            if let Some(bytes) = opus.encode(&pcm[..FRAME * 2])
                && !send(Packet { epoch, pts_ms: count * 20, first: count == 0, opus: bytes.to_vec() })
            {
                from.renew();
            }
            count += 1;
            pcm.drain(..FRAME * 2);
        }
        if n == 0 {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

/// What the guard asks of the player.
pub trait Pausable: Send + Sync {
    /// Whether music plays, or is about to.
    fn sounding(&self) -> bool;
    fn pause(&self);
}

/// Watches over `link` for as long as it is there: with the phone what plays, and no
/// sign of it for `AWAY_MS`, the music is paused, and again should anything but a hand
/// at this computer start it. The speakers stay silent throughout.
pub fn guard(link: &Arc<Link>, player: Arc<dyn Pausable>) {
    if link.guarded.swap(true, Ordering::AcqRel) {
        return;
    }
    let of = Arc::downgrade(link);
    let started = std::thread::Builder::new().name("companion-guard".into()).spawn(move || {
        let mut paused_at: Option<Instant> = None;
        while let Some(link) = of.upgrade() {
            if link.target() == OutputTarget::CompanionOnly && link.away() {
                if paused_at.is_none_or(|at| at.elapsed() >= Duration::from_millis(500)) && player.sounding() {
                    crate::trace("companion: the phone is gone; paused");
                    player.pause();
                    paused_at = Some(Instant::now());
                }
            } else {
                paused_at = None;
            }
            drop(link);
            std::thread::sleep(LOOK);
        }
    });
    if started.is_err() {
        link.guarded.store(false, Ordering::Release);
    }
}

thread_local! {
    /// What this thread asks of the player, somebody at this computer asked (see `here`).
    static HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// When somebody last pressed anything in this thread's window (see `touched`).
    static TOUCHED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// How long after a press in the window what its thread asks of the player is taken to
/// be of that press: a list takes a moment to come.
const OF_A_PRESS: Duration = Duration::from_secs(10);

/// Somebody pressed a button or a key in this thread's window. (The window's thread may
/// ask things of the player with nobody there, a list that came in at last, say: that is
/// not a hand here.)
pub fn touched() {
    TOUCHED.set(Some(Instant::now()));
}

fn by_a_hand() -> bool {
    HERE.get() || TOUCHED.get().is_some_and(|at| at.elapsed() < OF_A_PRESS)
}

/// Does `act` as asked by a hand at this computer: a click, a media key.
pub fn here<T>(act: impl FnOnce() -> T) -> T {
    let was = HERE.replace(true);
    let out = act();
    HERE.set(was);
    out
}

/// All this thread ever asks of the player, a hand here asked: the one that holds the
/// media keys. (Not the window's: see `touched`.)
#[cfg_attr(not(windows), allow(dead_code))]
pub fn by_hand_here() {
    HERE.set(true);
}

/// The player was asked to play. From here, with the phone gone, the speakers have the
/// music again; from anywhere else (a listening party, say) they never do.
pub fn pressed() {
    pressed_on(link());
}

fn pressed_on(link: &Link) {
    if by_a_hand() && link.target() == OutputTarget::CompanionOnly && link.away() {
        link.set_target(OutputTarget::Speakers);
    }
}

#[cfg(test)]
#[path = "companion_audio_tests.rs"]
pub(crate) mod tests;
