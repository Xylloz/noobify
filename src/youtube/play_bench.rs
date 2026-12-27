//! How long a click waits for its first sound, with a made-up YouTube on this computer:
//! run by hand, `cargo test --release play_bench -- --ignored --nocapture
//! --test-threads 1` (or one kind of file at a time, by its test's name). The extractor
//! is a two-second wait (about what yt-dlp takes), the line is as slow as each case
//! says, the songs are real files (noise, made with ffmpeg) of the kinds YouTube sends.
//! Nothing is asked of anyone, and nothing is heard: what is timed ends as ffmpeg gives
//! the first block of sound.

use super::*;
use std::io::Write;
use std::net::TcpListener;
use std::time::Instant;

/// How long the made-up extractor takes to work out where a song's sound is.
const WORKED_OUT: &str = "wait 2";

/// The line, shared by everything that is downloaded: `rate` bytes a second.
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

/// A server sending `sound` by ranges over a line of `rate`.
fn serve(sound: &Arc<Vec<u8>>, rate: f64) -> String {
    let (sound, size) = (sound.clone(), sound.len());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/sound?expire=4000000000", listener.local_addr().unwrap());
    let line = Arc::new(Line { rate, free_at: Mutex::new(Instant::now()) });
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (line, sound) = (line.clone(), sound.clone());
            std::thread::spawn(move || {
                let (mut head, mut byte) = (Vec::new(), [0u8; 1]);
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let range = head.split("range: bytes=").nth(1).and_then(|r| r.split("\r\n").next()).unwrap_or("0-").to_owned();
                let (from, to) = range.split_once('-').unwrap();
                let (from, to) = (from.parse::<usize>().unwrap(), to.parse::<usize>().unwrap_or(size).min(size - 1));
                let _ = write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{size}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", to - from + 1);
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

/// From the click until the song's first block of sound, in seconds.
fn click(source: &Source) -> f64 {
    let began = Instant::now();
    address::claim(&key_of(source));
    let waited = crate::jobs::song_waited();
    let cache = ensure_for(source.clone(), true, true);
    let mut start = Start::default();
    while !cache.done.load(Ordering::Relaxed) && !start.enough(&cache.path, cache.bytes.load(Ordering::Relaxed)) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(cache.bytes.load(Ordering::Relaxed) > 0, "nothing came");
    let mut child = decoder(&cache.path, 0, !cache.done.load(Ordering::Relaxed), 48_000).unwrap();
    let mut block = vec![0u8; 2048 * 8];
    let sound = read_block(child.stdout.as_mut().unwrap(), &mut block);
    let took = began.elapsed().as_secs_f64();
    let _ = child.kill();
    let _ = child.wait();
    assert!(sound == block.len(), "ffmpeg gave up on it");
    drop(waited);
    cache.cancel.store(true, Ordering::Relaxed);
    let_go(cache);
    took
}

/// What the made-up extractors print, gone with the bench.
static SAID: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());

/// A song of this bench's, its sound at `url`, worked out in two seconds.
fn song(name: &str, url: &str, size: usize) -> Source {
    let id = format!("{:x>11}", format!("{name}{}", crate::hash::fnv1a64(format!("{name}{url}").bytes()) % 100_000));
    let id = id[..11].to_owned();
    // (As yt-dlp sends a song: worked out, then its bytes one after the other.)
    FAKE_PAGES.lock().unwrap().push((id.clone(), slowly(&[WORKED_OUT, &format!("curl -s -N -r 0- \"{url}\"")])));
    let said = std::env::temp_dir().join(format!("noobify-bench-{}-{id}.json", std::process::id()));
    SAID.lock().unwrap().push(said.clone());
    std::fs::write(&said, serde_json::json!({ "id": id, "url": url, "protocol": "https", "filesize": size }).to_string()).unwrap();
    address::FAKE.lock().unwrap().push((id.clone(), slowly(&[WORKED_OUT, &format!("{} \"{}\"", if cfg!(windows) { "type" } else { "cat" }, said.display())])));
    Source::Video(id, None)
}

fn middle(mut took: Vec<f64>) -> f64 {
    took.sort_by(f64::total_cmp);
    took[took.len() / 2]
}

/// YouTube's usual sound, and what noobify takes when a song has it (`AUDIO_FORMAT`):
/// its index at the start too.
const WEBM: &[&str] = &["-c:a", "libopus", "-b:a", "128k", "-cues_to_front", "1"];
/// Its other, with one index of the whole song at the start; or in pieces, each with
/// its own.
const M4A: &[&str] = &["-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"];
const M4A_IN_PIECES: &[&str] = &["-c:a", "aac", "-b:a", "128k", "-movflags", "+frag_keyframe+empty_moov+default_base_moof+global_sidx", "-frag_duration", "5000000"];

#[test]
#[ignore]
fn webm_of_4_minutes() {
    first_sound("webm, 4 min", "bench4.webm", 240, WEBM);
}

#[test]
#[ignore]
fn webm_of_6_minutes() {
    first_sound("webm, 6 min", "bench6.webm", 360, WEBM);
}

#[test]
#[ignore]
fn m4a_of_4_minutes() {
    first_sound("m4a, 4 min", "bench4.m4a", 240, M4A);
}

#[test]
#[ignore]
fn m4a_of_6_minutes() {
    first_sound("m4a, 6 min", "bench6.m4a", 360, M4A);
}

#[test]
#[ignore]
fn m4a_in_pieces_of_4_minutes() {
    first_sound("m4a in pieces, 4 min", "pieces4.m4a", 240, M4A_IN_PIECES);
}

fn first_sound(kind: &str, name: &str, secs: u32, made_with: &[&str]) {
    let _turn = crate::limits::tests::lock();
    crate::store::test_profile();
    make_bank();
    BACKGROUND_GATE.store(true, Ordering::Relaxed);
    // (A test's guard is too short for what yt-dlp takes.)
    *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(60), Duration::from_secs(60)));
    let sound = Arc::new(tests::made(name, secs, made_with).expect("made with ffmpeg"));
    let size = sound.len();
    for (line, rate) in [("slow line, 60 KB/s", 60.0 * 1024.0), ("usual line, 2 MB/s", 2048.0 * 1024.0)] {
        let runs = |what: &str, f: &dyn Fn(usize) -> f64| println!("{kind}, {line}: {what} {:.2} s", middle((0..5).map(f).collect()));
        runs("cold", &|n| click(&song(&format!("c{n}"), &serve(&sound, rate), size)));
        runs("prepared", &|n| {
            let source = song(&format!("p{n}"), &serve(&sound, rate), size);
            assert!(address::prepare(&source, &|| true) && address::ready(&source));
            click(&source)
        });
        runs("cold, another song downloading by itself", &|n| {
            let url = serve(&sound, rate);
            let (other, source) = (song(&format!("o{n}"), &url, size), song(&format!("b{n}"), &url, size));
            // (The queue's next, as it is fetched while a song plays.)
            ASKS.lock().unwrap().clear();
            let key = key_of(&other);
            ahead(None, vec![other]);
            let begun = || ACTIVE.lock().unwrap().iter().any(|(k, c)| *k == key && c.bytes.load(Ordering::Relaxed) > 0);
            while !begun() {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_secs(1));
            let took = click(&source);
            ahead(None, Vec::new());
            took
        });
    }
    *GUARD_WAITS.lock().unwrap() = None;
    BACKGROUND_GATE.store(false, Ordering::Relaxed);
    for said in SAID.lock().unwrap().drain(..) {
        let _ = std::fs::remove_file(said);
    }
}
