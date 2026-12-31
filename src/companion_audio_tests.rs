use super::*;
use crate::bundle::fuzz::heap;

/// What a decoder makes of packets: the same reference code's, the other way. (Checked
/// against the C library too, see the report of the change that brought this.)
pub(crate) struct Heard(*mut unsafe_libopus::OpusDecoder);

impl Heard {
    pub(crate) fn new() -> Self {
        let mut error = 0;
        // SAFETY: creates a state of its own, or gives null and an error.
        let state = unsafe { unsafe_libopus::opus_decoder_create(RATE as i32, 2, &mut error) };
        assert!(!state.is_null() && error == unsafe_libopus::OPUS_OK);
        Self(state)
    }

    pub(crate) fn frame(&mut self, packet: &[u8]) -> Vec<f32> {
        let mut out = vec![0f32; FRAME * 2];
        // SAFETY: a live decoder, a packet of the length said, and room for `FRAME`
        // frames of two samples.
        let n = unsafe { unsafe_libopus::opus_decode_float(&mut *self.0, packet.as_ptr(), packet.len() as i32, out.as_mut_ptr(), FRAME as i32, 0) };
        assert_eq!(n, FRAME as i32);
        out
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        // SAFETY: made by `opus_decoder_create`, and let go of once.
        unsafe { unsafe_libopus::opus_decoder_destroy(self.0) }
    }
}

/// How alike two sounds are, 1 for the same but for how loud.
pub(crate) fn alike(a: &[f32], b: &[f32]) -> f64 {
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(&x, &y)| x as f64 * y as f64).sum::<f64>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
}

pub(crate) fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

pub(crate) fn sine(hz: f64, amp: f64, rate: u32, from: i64, n: usize) -> Vec<f32> {
    (0..n as i64).map(|i| (amp * (std::f64::consts::TAU * hz * (from + i) as f64 / rate as f64).sin()) as f32).collect()
}

/// The left channel's best likeness to a tone, over a cycle's worth of delays.
pub(crate) fn like_a_tone(left: &[f32], hz: f64) -> f64 {
    (0..(RATE as f64 / hz).ceil() as i64).map(|d| alike(left, &sine(hz, 1.0, RATE, -d, left.len()))).fold(f64::MIN, f64::max)
}

fn put(tap: &mut Tap, cuts: u64, frames: impl Iterator<Item = (f32, f32)>) -> bool {
    let on = tap.begin(true, cuts);
    if on {
        frames.for_each(|(l, r)| tap.put(l, r));
        tap.end();
    }
    on
}

/// 10,000 frames and more go in with nothing asked of the heap, whether anyone takes
/// them or not; and with every lock of the companion's there is held by somebody else,
/// they still go in: there is none on the way.
#[test]
fn the_tap_neither_allocates_nor_waits() {
    let link = Arc::new(Link::new());
    link.set_target(OutputTarget::CompanionOnly);
    let mut tap = link.tap(48_000);
    let (_, asked) = heap::asked(|| {
        for block in 0..50u64 {
            put(&mut tap, block / 10, (0..480).map(|i| (i as f32, -(i as f32))));
        }
    });
    assert_eq!(asked, 0);
    let mut taker = link.take().unwrap();
    let mut out = vec![0f32; 960];
    let begun = Instant::now();
    let (_, asked) = heap::asked(|| {
        for _ in 0..1_000 {
            put(&mut tap, 9, (0..480).map(|i| (i as f32, -(i as f32))));
            taker.pull(&mut out);
        }
    });
    assert_eq!(asked, 0, "in 480,000 frames");
    // (Ten seconds of sound: a wait of any kind would show in it.)
    assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
    // Whoever holds the right to write (a tap being let go of): left out, not waited for.
    link.writing.store(true, Ordering::Release);
    let begun = Instant::now();
    assert!(!put(&mut tap, 9, (0..480).map(|_| (0.0, 0.0))));
    assert!(begun.elapsed() < Duration::from_millis(50));
    link.writing.store(false, Ordering::Release);
}

/// Nothing here but numbers that are read and written whole: what is shared with the
/// callback holds no lock, by the look of its fields.
#[test]
fn what_the_callback_shares_holds_no_lock() {
    // (Checked out with CRLF line ends, it reads the same.)
    let text = include_str!("companion_audio.rs").replace('\r', "");
    let of = |start: &str| {
        let from = text.find(start).unwrap();
        &text[from..from + text[from..].find("\n}\n").unwrap()]
    };
    for part in [of("pub struct Link {"), of("pub struct Tap {"), of("impl Tap {")] {
        for word in ["Mutex", "RwLock", "Condvar", "channel", "lock(", "sleep", "Vec::", "format!", "Box::new", "trace("] {
            assert!(!part.contains(word), "{word} in {}", part.lines().next().unwrap());
        }
    }
}

/// On two threads, every frame taken is whole, in order and of the epoch it is said to
/// be; a full ring loses the newest and begins an epoch after.
#[test]
fn frames_cross_threads_whole_and_in_order() {
    let link = Arc::new(Link::new());
    link.set_target(OutputTarget::CompanionOnly);
    let mut tap = link.tap(48_000);
    let mut taker = link.take().unwrap();
    let over = Arc::new(AtomicBool::new(false));
    let writer = {
        let over = over.clone();
        std::thread::spawn(move || {
            let mut n = 0u32;
            for block in 0..4_000u64 {
                // (Each frame says its number, twice.)
                put(&mut tap, block / 500, (0..97).map(|i| ((n + i) as f32, -((n + i) as f32))));
                n += 97;
                if block % 16 == 0 {
                    std::thread::yield_now();
                }
            }
            over.store(true, Ordering::Release);
            n
        })
    };
    let (mut last, mut epochs, mut taken) = (-1f32, 0, 0);
    let mut out = vec![0f32; 1024];
    // (A mark may be seen just before the first of its frames.)
    let mut new = false;
    loop {
        let done = over.load(Ordering::Acquire);
        let (n, mark) = taker.pull(&mut out);
        new |= mark.is_some();
        epochs += u32::from(mark.is_some());
        for (i, f) in out[..n].chunks(2).enumerate() {
            assert_eq!(f[0], -f[1], "a frame torn in two");
            assert!(f[0] > last, "{} after {last}", f[0]);
            assert!(f[0] == last + 1.0 || (i == 0 && new), "{} after {last} in one epoch", f[0]);
            last = f[0];
        }
        new &= n == 0;
        taken += n / 2;
        if done && n == 0 {
            break;
        }
    }
    assert_eq!(writer.join().unwrap(), 4_000 * 97);
    assert!(epochs >= 1 && taken > 1_000, "{epochs} epochs, {taken} frames");
}

#[test]
fn a_full_ring_loses_the_newest_and_begins_an_epoch_once_there_is_room() {
    let link = Arc::new(Link::new());
    link.set_target(OutputTarget::CompanionOnly);
    let mut tap = link.tap(48_000);
    let mut taker = link.take().unwrap();
    for _ in 0..100 {
        put(&mut tap, 0, (0..480).map(|_| (0.25, 0.25)));
    }
    let epoch = link.epoch();
    let mut out = vec![0f32; 96_000];
    assert_eq!(taker.pull(&mut out).0 / 2, 12_000, "a quarter second");
    put(&mut tap, 0, (0..480).map(|_| (0.25, 0.25)));
    assert_eq!(link.epoch(), epoch + 1);
    assert_eq!(taker.pull(&mut out).0 / 2, 480);
    // With the speakers what plays, nothing goes in, and that begins an epoch once.
    link.set_target(OutputTarget::Speakers);
    for _ in 0..3 {
        assert!(!put(&mut tap, 0, (0..480).map(|_| (0.25, 0.25))));
    }
    assert_eq!((link.epoch(), taker.pull(&mut out).0), (epoch + 2, 0));
}

/// Speakers opened later write; the ones before them no longer do.
#[test]
fn only_the_speakers_opened_last_write() {
    let link = Arc::new(Link::new());
    link.set_target(OutputTarget::CompanionOnly);
    let mut old = link.tap(44_100);
    assert!(put(&mut old, 0, std::iter::once((0.0, 0.0))));
    let mut new = link.tap(48_000);
    assert!(!put(&mut old, 0, std::iter::once((0.0, 0.0))));
    let epoch = link.epoch();
    assert!(put(&mut new, 0, std::iter::once((0.0, 0.0))));
    assert_eq!(link.epoch(), epoch + 1);
    drop(old);
    assert_eq!(link.epoch(), epoch + 1, "let go of late, it ends nothing");
    drop(new);
    assert_eq!(link.epoch(), epoch + 2, "let go of with sound going out");
}

/// A tone at each rate speakers run at comes out as that tone at 48 kHz: the same
/// pitch, as loud, and nothing beside it.
#[test]
fn every_rate_comes_to_48_khz_as_it_was() {
    for rate in [44_100u32, 96_000, 88_200, 192_000, 16_000] {
        let mut r = Resampler::new(rate).unwrap();
        let from: Vec<f32> = sine(1_000.0, 0.5, rate, 0, rate as usize).into_iter().flat_map(|v| [v, v * 0.5]).collect();
        let mut to = Vec::new();
        for part in from.chunks(882) {
            r.run(part, &mut to);
        }
        let left: Vec<f32> = to.chunks(2).map(|f| f[0]).collect();
        assert!((left.len() as i64 - 48_000).abs() < 100, "{rate}: {} frames", left.len());
        let mid = &left[1_000..47_000];
        let want = sine(1_000.0, 0.5, 48_000, 1_000, mid.len());
        let off = rms(&mid.iter().zip(&want).map(|(a, b)| a - b).collect::<Vec<_>>());
        assert!(20.0 * (rms(&want) / off).log10() > 60.0, "{rate}: {:.1} dB", 20.0 * (rms(&want) / off).log10());
    }
    assert!(Resampler::new(48_000).is_none());
    // (What 48 kHz can't hold is not folded back into what is heard.)
    let mut r = Resampler::new(96_000).unwrap();
    let mut to = Vec::new();
    r.run(&sine(40_000.0, 0.5, 96_000, 0, 96_000).into_iter().flat_map(|v| [v, v]).collect::<Vec<_>>(), &mut to);
    assert!(rms(&to[4_000..90_000]) < 0.001, "{}", rms(&to[4_000..90_000]));
}

/// What is played comes out of the encoder's thread as Opus that sounds the same, 20 ms
/// a packet, each epoch counted from nought.
#[test]
fn what_plays_comes_out_as_opus() {
    for rate in [48_000u32, 44_100] {
        let link = Arc::new(Link::new());
        link.set_target(OutputTarget::CompanionOnly);
        let mut tap = link.tap(rate);
        let taker = link.take().unwrap();
        let over = Arc::new(AtomicBool::new(false));
        let (said, heard) = std::sync::mpsc::channel();
        let (o, block) = (over.clone(), rate as usize / 100);
        let encoder = std::thread::spawn(move || encode(taker, &o, |p| said.send(p).is_ok()));
        for i in 0..100usize {
            let x = sine(440.0, 0.5, rate, (i * block) as i64, block);
            put(&mut tap, (i / 60) as u64, x.iter().map(|&v| (v, v * 0.5)));
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(100));
        over.store(true, Ordering::Release);
        encoder.join().unwrap();
        let packets: Vec<Packet> = heard.iter().collect();
        let first = packets[0].epoch;
        let (a, b): (Vec<_>, Vec<_>) = packets.iter().partition(|p| p.epoch == first);
        assert!(a.len() >= 28 && b.len() >= 18, "{} and {}", a.len(), b.len());
        for part in [&a, &b] {
            assert!(part.iter().enumerate().all(|(i, p)| p.pts_ms == i as u64 * 20 && p.first == (i == 0)));
            let mut d = Heard::new();
            let pcm: Vec<f32> = part.iter().flat_map(|p| d.frame(&p.opus)).collect();
            let left: Vec<f32> = pcm.chunks(2).skip(FRAME * 3).map(|f| f[0]).collect();
            let right: Vec<f32> = pcm.chunks(2).skip(FRAME * 3).map(|f| f[1]).collect();
            assert!(like_a_tone(&left, 440.0) > 0.995, "{}", like_a_tone(&left, 440.0));
            assert!((rms(&left) / rms(&right) - 2.0).abs() < 0.05, "left is left");
        }
    }
}

/// With the phone gone, only a hand at this computer gives the speakers the music back.
#[test]
fn only_a_hand_here_brings_the_speakers_back() {
    let link = Link::new();
    link.set_target(OutputTarget::CompanionOnly);
    let gone = |link: &Link| {
        now_ms();
        link.heard_at.store(0, Ordering::Release);
    };
    here(|| pressed_on(&link));
    assert_eq!(link.target(), OutputTarget::CompanionOnly, "the phone is there: it plays on there");
    gone(&link);
    pressed_on(&link);
    assert_eq!(link.target(), OutputTarget::CompanionOnly, "a listening party's play");
    here(|| pressed_on(&link));
    assert_eq!(link.target(), OutputTarget::Speakers);
    pressed_on(&link);
    std::thread::spawn(|| assert!(!by_a_hand())).join().unwrap();
    assert!(!by_a_hand());
    // The window's thread: just after a press in it, and not once that is a while ago (a
    // list that came in late, at night).
    let plays_at = |pressed_ago: Option<Duration>| {
        link.set_target(OutputTarget::CompanionOnly);
        gone(&link);
        TOUCHED.set(pressed_ago.map(|ago| Instant::now().checked_sub(ago).unwrap()));
        pressed_on(&link);
        link.target()
    };
    assert_eq!(plays_at(None), OutputTarget::CompanionOnly);
    assert_eq!(plays_at(Some(OF_A_PRESS + Duration::from_millis(1))), OutputTarget::CompanionOnly);
    assert_eq!(plays_at(Some(Duration::from_secs(1))), OutputTarget::Speakers);
    touched();
    assert!(by_a_hand());
    TOUCHED.set(None);
}

/// The window's thread is a hand here by its presses alone, never all the time.
#[test]
fn the_window_counts_as_a_hand_only_when_pressed() {
    let main = include_str!("main.rs");
    assert!(!main.contains("by_hand_here") && !main.contains("companion_audio::here("));
    let views = include_str!("views.rs");
    let hook = &views[views.find("fn raw_input_hook(").unwrap()..];
    let hook = &hook[..hook.find("companion_audio::touched()").unwrap()];
    assert!(hook.contains("PointerButton") && hook.contains("Key {") && !hook.contains("PointerMoved"));
}

/// Opus is in the program, so its licence goes wherever the program does: its own words,
/// whole, into the packaged folder, named in the list of licences, and nothing keeps it
/// out of the installer.
#[test]
fn opus_licence_goes_with_the_program() {
    let read = |name: &str| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name)).unwrap_or_default().replace('\r', "");
    let licence = read("assets/unsafe-libopus-BSD3.txt");
    for part in ["Copyright 2001-2011 Xiph.Org, Skype Limited, Octasic,", "- Redistributions of source code must retain", "- Redistributions in binary form must reproduce", "- Neither the name of Internet Society", "``AS IS''", "EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."] {
        assert!(licence.contains(part), "{part}");
    }
    let package = read("package.sh");
    assert!(package.contains("\ncp assets/unsafe-libopus-BSD3.txt \"$out/opus-LICENSE.txt\"\n"));
    let list = package.split_once("cat > \"$out/LICENSES.txt\" <<'EOF'\n").unwrap().1.split_once("\nEOF\n").unwrap().0;
    assert!(list.contains("unsafe-libopus") && list.contains("BSD 3-Clause") && list.contains("opus-LICENSE.txt"), "{list}");
    assert!(read("installer.iss").contains("\nSource: \"{#SourceDir}\\*\"; DestDir: \"{app}\"; Excludes: \"README.txt\"; Flags: recursesubdirs ignoreversion\n"));
}
