//! How long another version of a song takes to be heard once picked in "Choose a
//! version", with the real yt-dlp against a made-up YouTube on this computer. Run by
//! hand: `NOOBIFY_SWITCH_BENCH=<a file for the table>` and `--features dev`, with yt-dlp and
//! ffmpeg on PATH (`NOOBIFY_SWITCH_ONLY`: the cases whose name has these words).
//!
//! Real here: starting yt-dlp, its own work, the pipes, the files, ffmpeg. Made up:
//! YouTube, a server on this PC that answers a video's first request after `ANSWERS_IN`
//! (what its page, player and first bytes were traced to take together) and sends sound
//! over one line shared by everything. Nothing is asked of anyone and nothing is heard.

use super::*;
use std::io::Write;
use std::net::TcpListener;
use std::time::Instant;

const ANSWERS_IN: Duration = Duration::from_millis(1040);

struct Line {
    rate: f64,
    free_at: Mutex<Instant>,
}

impl Line {
    fn send(&self, bytes: usize) {
        let until = {
            let mut free_at = self.free_at.lock().unwrap();
            *free_at = (*free_at).max(Instant::now()) + Duration::from_secs_f64(bytes as f64 / self.rate);
            *free_at
        };
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    }
}

/// Serves `sound` as every video, over a line of `rate` bytes a second.
fn serve(sound: Arc<Vec<u8>>, rate: f64) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v/", listener.local_addr().unwrap());
    let line = Arc::new(Line { rate, free_at: Mutex::new(Instant::now()) });
    let met: Arc<Mutex<std::collections::HashSet<String>>> = Arc::default();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (line, sound, met) = (line.clone(), sound.clone(), met.clone());
            std::thread::spawn(move || {
                let (mut head, mut byte) = (Vec::new(), [0u8; 1]);
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                if met.lock().unwrap().insert(path) {
                    std::thread::sleep(ANSWERS_IN);
                }
                if head.contains("/forbidden/") {
                    let _ = write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                }
                let size = sound.len();
                let range = head.to_lowercase().split("range: bytes=").nth(1).and_then(|r| r.split("\r\n").next()).map(str::to_owned);
                let (from, to) = range.as_deref().and_then(|r| r.split_once('-')).map_or((0, size - 1), |(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(size - 1).min(size - 1)));
                let status = if range.is_some() { format!("206 Partial Content\r\nContent-Range: bytes {from}-{to}/{size}") } else { "200 OK".into() };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: audio/webm\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", to - from + 1);
                if head.starts_with("HEAD") {
                    return;
                }
                for part in sound[from..=to].chunks(4096) {
                    line.send(part.len());
                    if stream.write_all(part).is_err() {
                        return;
                    }
                }
            });
        }
    });
    address
}

/// yt-dlp as `download` and `address::ask` start it, for `page`.
fn real(ask: bool, page: &str) -> String {
    let what = if ask { format!("--print '{}'", address::PRINT) } else { "-o -".to_owned() };
    format!("exec yt-dlp --no-js-runtimes -f bestaudio/best --no-playlist --no-warnings --quiet {what} {page}")
}

fn name(kind: &str, n: usize, what: &str) -> String {
    let all = format!("{what}{:x}", crate::hash::fnv1a64(format!("{kind}{n}{what}{}", std::process::id()).bytes()));
    all[..11].to_owned()
}

/// The upload `id`, to be had from `at`.
/// The same while the quick way is turned away: its sound's address answers 403, and the
/// thorough way takes `THOROUGH_MORE` longer to work one out.
fn turned_away(ask: bool, page: &str) -> String {
    let way = |quick: bool| {
        let command = real(ask, page).replace("exec ", "");
        match (ask, quick) {
            (true, true) => format!("{command} | sed s,/v/,/forbidden/,"),
            (false, true) => command.replace("/v/", "/forbidden/"),
            _ => format!("sleep {THOROUGH_MORE}; {command}"),
        }
    };
    format!("if [ \"$NOOBIFY_WAY\" = quick ]; then {}; else {}; fi", way(true), way(false))
}

/// What the thorough way takes over the quick one, in seconds (see `FIRST_BYTES`: about
/// 8.5 against 2.5).
const THOROUGH_MORE: u32 = 6;
static TURNED_AWAY: AtomicBool = AtomicBool::new(false);

fn put_up(id: &str, at: &str) {
    if TURNED_AWAY.load(Ordering::Relaxed) {
        let page = format!("{at}{id}.webm");
        FAKE_PAGES.lock().unwrap().push((id.to_owned(), turned_away(false, &format!("-- {page}"))));
        address::FAKE.lock().unwrap().push((id.to_owned(), turned_away(true, &format!("-- {page}"))));
        return;
    }
    let page = format!("{at}{id}.webm");
    FAKE_PAGES.lock().unwrap().push((id.to_owned(), real(false, &format!("-- {page}"))));
    address::FAKE.lock().unwrap().push((id.to_owned(), real(true, &format!("-- {page}"))));
}

#[derive(Clone, Copy, PartialEq)]
enum Before {
    /// None of the song is here, and nothing is asked of it.
    Nothing,
    /// Its old version is coming in, and is cancelled for the new one.
    Coming,
    /// Its old version is in the middle of a search, which can't be cut short.
    Searching,
    /// All of the old version is here: it plays on until the new one is whole.
    Whole,
    /// `Whole`, with two songs coming in for the bank on the same line.
    WholeAndBusy,
}

/// The seconds from picking a version, the picker open for `open`, to its first sound.
fn switched(kind: &str, n: usize, before: Before, open: Duration, at: &str) -> f64 {
    let (old, new, third) = (name(kind, n, "old"), name(kind, n, "new"), name(kind, n, "alt"));
    let track = Track { uri: format!("spotify:track:{}", name(kind, n, "trk")), name: format!("Song {n}"), artists: "Someone".into(), duration_ms: 240_000, ..Default::default() };
    let source = source_for(&track, true).unwrap();
    let key = key_of(&source);
    let base = bank().join(&key);
    [&old, &new, &third].iter().for_each(|id| put_up(id, at));
    let mut others = Vec::new();
    match before {
        Before::Nothing => {}
        Before::Coming => {
            std::fs::write(base.with_extension("pick"), &old).unwrap();
            others.push(ensure_for(source.clone(), true, true));
            while others[0].bytes.load(Ordering::Relaxed) == 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Before::Searching => {
            // (As one is that `use_version` finds: listed until its search has ended.)
            let stuck = Arc::new(Cache { path: base.with_extension("audio"), ..Default::default() });
            ACTIVE.lock().unwrap().push((key.clone(), stuck.clone()));
            let ends = open + Duration::from_secs(4);
            std::thread::spawn(move || {
                std::thread::sleep(ends);
                ACTIVE.lock().unwrap().retain(|(_, c)| !Arc::ptr_eq(c, &stuck));
            });
        }
        Before::Whole | Before::WholeAndBusy => {
            std::fs::write(base.with_extension("audio"), "the old version").unwrap();
            std::fs::write(base.with_extension("ok"), "").unwrap();
            std::fs::write(base.with_extension("id"), &old).unwrap();
            banked(|set| set.insert(key.clone()));
        }
    }
    picker(&track, &[&new, &third]);
    std::thread::sleep(open);
    if before == Before::WholeAndBusy {
        for other in ["one", "two"] {
            let id = name(kind, n, other);
            put_up(&id, at);
            others.push(ensure(Source::Video(id, None)));
        }
        while others.iter().any(|c| c.bytes.load(Ordering::Relaxed) == 0) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let began = Instant::now();
    pick_now(&track, Some(new)).unwrap();
    let cache = ensure_for(source, true, true);
    let mut start = Start::default();
    while !cache.done.load(Ordering::Relaxed) && !start.enough(&cache.path, cache.bytes.load(Ordering::Relaxed)) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(cache.bytes.load(Ordering::Relaxed) > 1000, "the new version didn't come: {}", cache.why.lock().unwrap());
    let mut child = decoder(&cache.path, 0, !cache.done.load(Ordering::Relaxed), 48_000).unwrap();
    let mut block = vec![0u8; 2048 * 8];
    assert!(read_block(child.stdout.as_mut().unwrap(), &mut block) == block.len(), "ffmpeg gave up on it");
    let took = began.elapsed().as_secs_f64();
    let _ = child.kill();
    let _ = child.wait();
    closed();
    others.push(cache);
    for cache in others {
        cache.cancel.store(true, Ordering::Relaxed);
        if let Some(child) = cache.proc.lock().unwrap().as_mut() {
            crate::procs::kill(child);
        }
    }
    while !ACTIVE.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(20));
    }
    for ext in ["audio", "ok", "id", "pick", "loud"] {
        let _ = std::fs::remove_file(base.with_extension(ext));
    }
    took
}

#[test]
fn another_version_picked() {
    let Some(out) = crate::args::var_os("NOOBIFY_SWITCH_BENCH") else { return };
    let _turn = crate::limits::tests::lock();
    crate::store::test_profile();
    crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
    make_bank();
    BACKGROUND_GATE.store(true, Ordering::Relaxed);
    *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(60), Duration::from_secs(60)));
    let sound = Arc::new(tests::made("bench4.webm", 240, &["-c:a", "libopus", "-b:a", "128k", "-cues_to_front", "1"]).expect("made with ffmpeg"));
    let mut table = String::from("case\tn\tp50\tp95\tp99\tover_8s\traw\n");
    let runs = if cfg!(debug_assertions) { 5 } else { 25 };
    for (kind, before, open, rate) in [
        ("cold, picked in 0.3 s", Before::Nothing, 300, 2048),
        ("cold, picked in 1.5 s", Before::Nothing, 1500, 2048),
        ("cold, picked in 5 s", Before::Nothing, 5000, 2048),
        ("old one still coming, 1.5 s", Before::Coming, 1500, 2048),
        ("old one still coming, 5 s, slow line", Before::Coming, 5000, 200),
        ("old one still searching, 1.5 s", Before::Searching, 1500, 2048),
        ("old one whole, 1.5 s", Before::Whole, 1500, 2048),
        ("old one whole, 5 s", Before::Whole, 5000, 2048),
        ("old one whole, 2 downloads, 5 s", Before::WholeAndBusy, 5000, 1024),
        ("quick way forbidden, 1.5 s", Before::Nothing, 1500, 2048),
        ("quick way forbidden, 10 s", Before::Nothing, 10_000, 2048),
    ] {
        if crate::args::var("NOOBIFY_SWITCH_ONLY").is_some_and(|only| !kind.contains(&only)) {
            continue;
        }
        let forbidden = kind.contains("forbidden");
        TURNED_AWAY.store(forbidden, Ordering::Relaxed);
        let at = serve(sound.clone(), f64::from(rate) * 1024.0);
        // (Each case as a session of its own, whose first song learns of the 403.)
        quick::again();
        // (No spare where the way matters: it takes its page only as it is told its way.)
        *spare::FAKE.lock().unwrap() = (!forbidden).then(|| (real(false, "-a -"), at.clone(), ".webm".into()));
        let mut took: Vec<f64> = (0..runs).map(|n| {
            ASKS.lock().unwrap().clear();
            switched(kind, n, before, Duration::from_millis(open), &at)
        }).collect();
        took.sort_by(f64::total_cmp);
        let of = |p: f64| took[((took.len() as f64 * p).ceil() as usize).clamp(1, took.len()) - 1];
        let raw: Vec<String> = took.iter().map(|t| format!("{t:.2}")).collect();
        table += &format!("{kind}\t{}\t{:.2}\t{:.2}\t{:.2}\t{}\t{}\n", took.len(), of(0.5), of(0.95), of(0.99), took.iter().filter(|t| **t > 8.0).count(), raw.join(" "));
        std::fs::write(&out, &table).unwrap();
    }
    *GUARD_WAITS.lock().unwrap() = None;
    *spare::FAKE.lock().unwrap() = None;
    quick::again();
    BACKGROUND_GATE.store(false, Ordering::Relaxed);
}

/// "Choose a version" open for `track`, `ids` first in its list; and closed.
fn picker(track: &Track, ids: &[&str]) {
    *PICKER.lock().unwrap() = picker::open(track);
    picker::likely(ids.iter().map(|id| (*id).to_owned()).collect());
}

fn closed() {
    *PICKER.lock().unwrap() = None;
}

static PICKER: Mutex<Option<picker::Picker>> = Mutex::new(None);
