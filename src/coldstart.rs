//! The e2e stress test of a cold start with a large Spotify library
//! (scripts/stress-coldstart.mjs), in a build made for tests alone (`--features e2e`)
//! and an off-screen run with no network. No Spotify account is used and nothing leaves
//! the PC: Spotify is simulated here, and what is measured is noobify's own scheduling
//! under it.
//!
//! Simulated: the library (2,000 liked songs, 40 playlists of 50–300), each song's
//! lookup (150 ms, 10% answered 429), librespot's allowance of asks shared by the
//! lookups and the music (300 at once, 10 more a second, the rest turned away at once:
//! `player::Bucket`), the song's own metadata asks (a probe every 250 ms), Spotify
//! slow to connect (3 s, and then failing: `player::CONNECT_HANGS`), the session going
//! invalid mid-import (connecting again), and what Spotify says of a refused song
//! (`player::PROBE_SAYS`). Real: the pace lookups go at and their hold while a song
//! gets ready (`player::lookup_turn`), the player's two lanes and its connecting, the
//! songs clicked (the test's own, see `e2e::song`), YouTube's `warm` and `fetch_ahead`,
//! the background downloads' places (`jobs::background_slot`), and the 500 covers
//! fetched (through `http`, as covers are) from the test's own loopback server.
//!
//! The lines: `stress <cover port>` (begins it all), `hover <n>` (a row of the library
//! rested on: `fetch_ahead` of its song), `search <words>` (a search of the library,
//! then `warm` of what it found, as the search page does), `searchplay <words>` (the
//! first song of the test's own among what a search found, clicked: its list played
//! from it), `stressrefuse <n>` (Spotify's player refuses `n` songs while its allowance
//! is spent), `stressreport` (said back as `stress {json}`).

use crate::api::Track;
use crate::player::{self, Bucket, PlayerHandle};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a simulated lookup takes.
const LOOKUP_MS: u64 = 150;
/// How many songs are looked up at once (as `player::LOOKUPS`).
const AT_ONCE: usize = 16;
/// The liked songs, and the playlists' sizes.
const LIKED: usize = 2000;
const PLAYLISTS: usize = 40;
/// How long Spotify takes to connect (and then fails) in the simulation.
const CONNECT_MS: u64 = 3000;
/// When the session goes invalid, into the run. (The whole import takes about 25
/// minutes at the lookups' pace; the test watches its first minutes, the storm.)
const INVALIDATED_AFTER: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Run {
    began: Option<Instant>,
    total: usize,
    looked_up: AtomicUsize,
    turned_away: AtomicUsize,
    said_429: AtomicUsize,
    /// Lookups that got past their turn while a song was getting ready.
    while_loading: AtomicUsize,
    probes: AtomicUsize,
    probes_turned_away: AtomicUsize,
    /// The fewest of the allowance's asks ever left (×1000).
    least_left: AtomicU64,
    sessions: Mutex<Vec<u32>>,
    covers: AtomicUsize,
    covers_failed: AtomicUsize,
    searches: Mutex<Vec<u32>>,
    hovers: AtomicUsize,
    import_done_ms: AtomicU64,
    done: AtomicBool,
}

static RUN: Mutex<Option<Arc<Run>>> = Mutex::new(None);
/// librespot's allowance, simulated (see the module's notes).
static SHARED: Mutex<Option<Bucket>> = Mutex::new(None);
/// The simulated library, and its search catalogue.
static LIBRARY: Mutex<Vec<Track>> = Mutex::new(Vec::new());

fn run() -> Option<Arc<Run>> {
    RUN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Takes one ask from the simulated allowance; whether it got through.
fn take(run: &Run) -> bool {
    let now = Instant::now();
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    let bucket = shared.get_or_insert_with(|| Bucket::new(player::SPOTIFY_BUCKET, player::SPOTIFY_REFILL_PER_SEC, now));
    let ok = bucket.take(now).is_ok();
    let left = (bucket.left(now) * 1000.0) as u64;
    run.least_left.fetch_min(left, Ordering::Relaxed);
    ok
}

/// A small seeded generator, so each run is the same run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

/// Song names for the simulated catalogue: well-known public songs, mixed through it.
const NAMES: [&str; 12] = ["Out of My Mind", "Bohemian Rhapsody", "Blinding Lights", "Hey Jude", "Billie Jean", "Smells Like Teen Spirit", "Rolling in the Deep", "Take On Me", "Africa", "Dancing Queen", "Wonderwall", "Levitating"];

fn library(seed: u64) -> (Vec<Track>, Vec<Vec<String>>) {
    let mut rng = Lcg(seed);
    let song = |n: usize| Track { uri: format!("spotify:track:sim{n:018}"), name: format!("{} ({n})", NAMES[n % NAMES.len()]), artists: "Various".into(), duration_ms: 200_000, ..Default::default() };
    let mut all: Vec<Track> = (0..LIKED).map(song).collect();
    let mut lists = vec![all.iter().map(|t| t.uri.clone()).collect::<Vec<_>>()];
    for _ in 0..PLAYLISTS {
        let size = 50 + (rng.next() % 251) as usize;
        let from = all.len();
        all.extend((from..from + size).map(song));
        lists.push(all[from..].iter().map(|t| t.uri.clone()).collect());
    }
    (all, lists)
}

/// Looks up a list's songs as `player::tracks_or_gaps` does: `AT_ONCE` at a time, each
/// in its turn (`player::lookup_turn`), three passes, the ones turned away asked again.
async fn look_up(run: Arc<Run>, uris: Vec<String>, rng: Arc<Mutex<Lcg>>) {
    let turns = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    let mut missing: Vec<String> = uris;
    for pause in [0u64, 1500, 5000] {
        if missing.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(pause)).await;
        let mut jobs = tokio::task::JoinSet::new();
        for uri in std::mem::take(&mut missing) {
            let (run, turns, rng) = (run.clone(), turns.clone(), rng.clone());
            jobs.spawn(async move {
                let _turn = turns.acquire().await;
                player::lookup_turn().await;
                if crate::jobs::foreground_loading() {
                    run.while_loading.fetch_add(1, Ordering::Relaxed);
                }
                tokio::time::sleep(Duration::from_millis(LOOKUP_MS)).await;
                if !take(&run) {
                    run.turned_away.fetch_add(1, Ordering::Relaxed);
                    return Some(uri);
                }
                if rng.lock().unwrap_or_else(|e| e.into_inner()).next() % 10 == 0 {
                    run.said_429.fetch_add(1, Ordering::Relaxed);
                    return Some(uri);
                }
                run.looked_up.fetch_add(1, Ordering::Relaxed);
                None
            });
        }
        missing = jobs.join_all().await.into_iter().flatten().collect();
    }
    // (Left as gaps after the third pass, as `tracks_or_gaps` leaves them.)
    run.looked_up.fetch_add(missing.len(), Ordering::Relaxed);
}

/// A flood of reads through the session (`PlayerHandle::through`), each from a thread
/// of its own as pages and the sidebar read: how long each took to be answered.
fn flood(run: &Arc<Run>, player: &PlayerHandle, count: usize) {
    for _ in 0..count {
        let (run, player) = (run.clone(), player.clone());
        crate::pool::spawn(move || {
            let began = Instant::now();
            let _ = player.through(|_session| async {});
            run.sessions.lock().unwrap_or_else(|e| e.into_inner()).push(began.elapsed().as_millis() as u32);
        });
    }
}

fn start(player: &PlayerHandle, rest: &str) -> Result<(), String> {
    let port: u16 = rest.trim().parse().map_err(|_| "stress <cover port>".to_owned())?;
    let (all, lists) = library(0x5eed);
    let total = lists.iter().map(Vec::len).sum();
    let run = Arc::new(Run { began: Some(Instant::now()), total, least_left: AtomicU64::new(u64::MAX), ..Default::default() });
    *RUN.lock().unwrap_or_else(|e| e.into_inner()) = Some(run.clone());
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = all;
    // A Premium account streaming the old way (`legacy_spotify_stream`, which goes on
    // with it), as far as YouTube's fetching ahead goes; Spotify slow to
    // connect; and what it says of refused songs (see `stressrefuse`).
    player::pretend_premium(true);
    *player::CONNECT_HANGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Duration::from_millis(CONNECT_MS));
    *player::PROBE_SAYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(refused_for_a_while);
    // Reads through the session as the sidebar and pages begin.
    flood(&run, player, 200);
    // The import: the liked songs in chunks of 100 as the Liked Songs page asks, and
    // beside them the playlists, one after another, all sharing the lookups' pace.
    let mut lists = lists.into_iter();
    let liked = lists.next().unwrap_or_default();
    let playlists: Vec<String> = lists.flatten().collect();
    for (n, songs) in [liked, playlists].into_iter().enumerate() {
        let run = run.clone();
        crate::pool::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a runtime");
            let rng = Arc::new(Mutex::new(Lcg(7 + n as u64)));
            for chunk in songs.chunks(100) {
                if run.done.load(Ordering::Relaxed) {
                    return;
                }
                rt.block_on(look_up(run.clone(), chunk.to_vec(), rng.clone()));
            }
            if n == 0 {
                run.import_done_ms.store(run.began.map_or(0, |b| b.elapsed().as_millis() as u64), Ordering::Relaxed);
                crate::e2e::said("stress imported liked");
            }
        });
    }
    // Mid-import, the session goes invalid and is connected again, with another flood
    // of reads.
    {
        let (run, player) = (run.clone(), player.clone());
        crate::pool::spawn(move || {
            std::thread::sleep(INVALIDATED_AFTER);
            if !run.done.load(Ordering::Relaxed) {
                crate::e2e::said("stress session invalidated");
                player.e2e_reconnect();
                flood(&run, &player, 200);
            }
        });
    }
    // The song's own metadata asks, throughout.
    {
        let run = run.clone();
        crate::pool::spawn(move || {
            while !run.done.load(Ordering::Relaxed) {
                run.probes.fetch_add(1, Ordering::Relaxed);
                if !take(&run) {
                    run.probes_turned_away.fetch_add(1, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }
    // 500 covers from the test's own slow server, six at a time (as `art` fetches).
    let next = Arc::new(AtomicUsize::new(0));
    for _ in 0..6 {
        let (run, next) = (run.clone(), next.clone());
        crate::pool::spawn(move || {
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= 500 {
                    break;
                }
                let got = crate::http::get(&format!("http://127.0.0.1:{port}/cover/{n}.jpg")).call().ok().and_then(|mut r| r.body_mut().read_to_vec().ok());
                if got.is_some_and(|b| !b.is_empty()) {
                    run.covers.fetch_add(1, Ordering::Relaxed);
                } else {
                    run.covers_failed.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
    }
    crate::e2e::said(&format!("stress started {total} songs"));
    Ok(())
}

/// What Spotify says of a song asked for again while its allowance is spent (or just
/// after): for a while only, and the account's kind not said yet (`ProductInfo` 3 s
/// late, past the player's 2 s wait for it).
fn refused_for_a_while(_song: &str) -> (Option<bool>, player::Probe) {
    let spent = run().is_some_and(|run| !take(&run));
    let said = if spent { "resource_exhausted: rate limited" } else { "HTTP 429 Too Many Requests" };
    (None, player::Probe::Transient(said.to_owned()))
}

fn search(words: &str) -> (Vec<Track>, u32) {
    let began = Instant::now();
    // (As Spotify's search answers: a moment, then the songs that match.)
    std::thread::sleep(Duration::from_millis(LOOKUP_MS));
    let words = words.to_lowercase();
    let mut found: Vec<Track> = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|t| t.name.to_lowercase().contains(&words)).take(20).cloned().collect();
    // The test's own songs that match, among them (see `e2e::song`).
    for (uri, name) in [("youtube:e2eA", "Out of My Mind"), ("youtube:e2eB", "Blinding Lights"), ("youtube:e2eC", "Take On Me")] {
        if name.to_lowercase().contains(&words) {
            found.insert(1.min(found.len()), Track { uri: uri.into(), name: name.into(), artists: "e2e".into(), album: "e2e".into(), album_id: "e2e".into(), duration_ms: 200_000, ..Default::default() });
        }
    }
    // As the search page does with what it found.
    crate::youtube::warm(&found);
    let ms = began.elapsed().as_millis() as u32;
    if let Some(run) = run() {
        run.searches.lock().unwrap_or_else(|e| e.into_inner()).push(ms);
    }
    (found, ms)
}

fn percentile(sorted: &[u32], p: f64) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[((sorted.len() as f64 - 1.0) * p).round() as usize]
}

fn spread(mut v: Vec<u32>) -> serde_json::Value {
    v.sort_unstable();
    serde_json::json!({ "n": v.len(), "p50": percentile(&v, 0.5), "p95": percentile(&v, 0.95), "p99": percentile(&v, 0.99), "max": v.last().copied().unwrap_or(0) })
}

fn report() -> serde_json::Value {
    let Some(run) = run() else { return serde_json::json!({ "error": "not started" }) };
    let dispatch = player::take_dispatch();
    let kinds = ["LoadCurrent", "Play", "Pause", "Overdue", "Seek", "Yt", "Connected", "Refused"];
    let mut by_kind = serde_json::Map::new();
    for kind in kinds {
        by_kind.insert(kind.into(), spread(dispatch.iter().filter(|(k, _)| *k == kind).map(|(_, us)| *us / 1000).collect()));
    }
    let fg_us: Vec<u32> = dispatch.iter().filter(|(k, _)| ["LoadCurrent", "Play", "Pause", "Overdue", "Seek"].contains(k)).map(|(_, us)| *us).collect();
    let (passed_over, refused, retrying) = *player::REFUSALS.lock().unwrap_or_else(|e| e.into_inner());
    let (bg_now, bg_peak_loading) = crate::jobs::background_counts();
    let least = run.least_left.load(Ordering::Relaxed);
    let least = if least == u64::MAX { player::SPOTIFY_BUCKET } else { least as f64 / 1000.0 };
    let elapsed = run.began.map_or(0, |b| b.elapsed().as_millis() as u64);
    serde_json::json!({
        "elapsed_ms": elapsed,
        "songs": run.total,
        "looked_up": run.looked_up.load(Ordering::Relaxed),
        "import_done_ms": run.import_done_ms.load(Ordering::Relaxed),
        "lookups_turned_away": run.turned_away.load(Ordering::Relaxed),
        "lookups_429": run.said_429.load(Ordering::Relaxed),
        "lookups_while_loading": run.while_loading.load(Ordering::Relaxed),
        "probes": run.probes.load(Ordering::Relaxed),
        "probes_turned_away": run.probes_turned_away.load(Ordering::Relaxed),
        "bucket_least_left": least,
        "bucket_reserve_pct": (least / player::SPOTIFY_BUCKET * 100.0).round(),
        "bucket_reserve_floor_pct": (player::PLAYBACK_RESERVE * 100.0).round(),
        "sessions": spread(run.sessions.lock().unwrap_or_else(|e| e.into_inner()).clone()),
        "covers": run.covers.load(Ordering::Relaxed),
        "covers_failed": run.covers_failed.load(Ordering::Relaxed),
        "searches_ms": spread(run.searches.lock().unwrap_or_else(|e| e.into_inner()).clone()),
        "hovers": run.hovers.load(Ordering::Relaxed),
        "dispatch_ms": by_kind,
        "foreground_dispatch_us": spread(fg_us),
        "passed_over": passed_over,
        "refused": refused,
        "retrying": retrying,
        "background_downloads_now": bg_now,
        "background_peak_while_loading": bg_peak_loading,
        "background_cap": crate::jobs::BACKGROUND_DOWNLOADS,
        "streamed_ensures": crate::youtube::ensured_of(&LIBRARY.lock().unwrap_or_else(|e| e.into_inner())),
        "audio_asks": crate::youtube::asks_of(&["audio"], Duration::from_secs(3600)),
        "page_asks": crate::youtube::asks_of(&["page"], Duration::from_secs(3600)),
        "pace": format!("{:?}", crate::youtube::pace()),
    })
}

/// A line of the stress test's (see the module's notes); `None` for any other.
pub fn line(what: &str, rest: &str, player: &PlayerHandle) -> Option<Result<(), String>> {
    Some(match what {
        "stress" => start(player, rest),
        "hover" => {
            let n: usize = rest.trim().parse().unwrap_or(0);
            let track = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).get(n).cloned();
            match track {
                Some(t) => {
                    if let Some(run) = run() {
                        run.hovers.fetch_add(1, Ordering::Relaxed);
                    }
                    // (As `rest_on_song` asks, on its own worker.)
                    crate::jobs::later(crate::jobs::Pri::Soon, move || crate::youtube::fetch_ahead(&t));
                    Ok(())
                }
                None => Err("hover <n> of the library".to_owned()),
            }
        }
        "search" => {
            let words = rest.to_owned();
            crate::pool::spawn(move || {
                let (found, ms) = search(&words);
                crate::e2e::said(&format!("searched {} {ms} {words}", found.len()));
            });
            Ok(())
        }
        "searchplay" => {
            let (found, ms) = search(rest);
            match found.iter().position(|t| t.uri.starts_with("youtube:e2e")) {
                Some(i) => {
                    crate::e2e::said(&format!("searched {} {ms} {rest}", found.len()));
                    crate::e2e::said(&format!("picked {} {}", found[i].uri, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())));
                    player.play_tracks(found, i);
                    Ok(())
                }
                None => Err(format!("nothing of the test's found for {rest}")),
            }
        }
        "stressrefuse" => {
            let n: usize = rest.trim().parse().unwrap_or(1);
            let songs: Vec<String> = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).iter().take(n).map(|t| t.uri.clone()).collect();
            for song in songs {
                player.e2e_unavailable(song);
            }
            Ok(())
        }
        "stressreport" => {
            crate::e2e::said(&format!("stress {}", report()));
            Ok(())
        }
        "stressstop" => {
            if let Some(run) = run() {
                run.done.store(true, Ordering::Relaxed);
            }
            *player::CONNECT_HANGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *player::PROBE_SAYS.lock().unwrap_or_else(|e| e.into_inner()) = None;
            player::pretend_premium(false);
            Ok(())
        }
        _ => return None,
    })
}
