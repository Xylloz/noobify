//! The rate-limit stress test's lines (see `scripts/stress-ratelimit.mjs`), in e2e builds
//! only: YouTube refusing this PC for real (`yt-refuse <too_many|bot> <secs>`, a hold as
//! a refusal makes one, not a pretended limit) or pretended (`yt-pretend <mins>`, 0
//! ends it), what the probe finds once the hold is over (`yt-probe-result
//! <back|refused>`, sent in place of the real one: nothing is asked of anyone), the
//! test's own SoundCloud (`rl-pool <dir>`: `pools.json`, each key a song's title in lower
//! case to the API's answer for a search that names it, and `sc-<id>.wav` for each
//! track it can send; `yt-<anything>.wav` for what YouTube sends once it answers),
//! songs put in the bank before (`rl-bank <uri>|<artist>|<title>|<secs>|<wav>`), a song
//! played as a click plays it (`rl-play <uri>|<artist>|<title>|<secs>`, said as
//! `picked <uri> <ms>`), everything else that asks YouTube in the background at once
//! (`rl-storm <uri>|<artist>|<title>|<secs>`), and what it all came to
//! (`ratelimit-report`).
//!
//! Sealed as every off-screen run is: the services here are files on this PC.

use crate::api::Track;
use crate::player::PlayerHandle;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// The folder of the test's services (`rl-pool`), and its SoundCloud's answers by key.
static POOL: Mutex<Option<(PathBuf, Vec<(String, Value)>)>> = Mutex::new(None);
static SC_SEARCHES: AtomicUsize = AtomicUsize::new(0);
static SC_FETCHES: AtomicUsize = AtomicUsize::new(0);
static YT_FETCHES: AtomicUsize = AtomicUsize::new(0);
/// What each SoundCloud fetch sent, by track id, in order.
static SERVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static NOTICES: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The songs played (`rl-play`), as their searches are worded, for `youtube::match_name`.
static PLAYED: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());
static STORMS: AtomicU64 = AtomicU64::new(0);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The test's SoundCloud answer to a search, if the test has one: the pool whose key
/// the search names. Nothing while SoundCloud limits noobify (its gate, as ever).
pub fn sound_pool(query: &str) -> Option<Vec<Value>> {
    let pool = lock(&POOL);
    let (_, pools) = pool.as_ref()?;
    if crate::limits::SOUNDCLOUD.limited() {
        return Some(Vec::new());
    }
    SC_SEARCHES.fetch_add(1, Ordering::Relaxed);
    let q = query.to_lowercase();
    let found = pools.iter().filter(|(key, _)| q.contains(key.as_str())).max_by_key(|(key, _)| key.len());
    Some(found.and_then(|(_, v)| v["collection"].as_array().cloned()).unwrap_or_default())
}

/// The test's song for `source`, from its services, written to `file`: `None` when the
/// test has no services, or the service holds noobify off (the real way is taken: its
/// gate turns it away, asking nothing, which is what the test measures), else what
/// sent it (`None`: nothing came).
pub fn fill(source: &crate::youtube::Source, file: &mut impl std::io::Write, bytes: &std::sync::atomic::AtomicU64) -> Option<Option<&'static crate::limits::Limiter>> {
    use crate::youtube::Source;
    let dir = lock(&POOL).as_ref()?.0.clone();
    let (of, wav) = match source {
        Source::File(_) => return None,
        Source::Video(id, _) if id.starts_with("soundcloud:") => {
            let id = id.trim_start_matches("soundcloud:");
            (&crate::limits::SOUNDCLOUD, dir.join(format!("sc-{id}.wav")))
        }
        Source::Video(id, _) => (&crate::limits::YOUTUBE_MEDIA, dir.join(format!("yt-{id}.wav"))),
        Source::Match(_, _, key, _) => (&crate::limits::YOUTUBE_MEDIA, dir.join(format!("yt-{key}.wav"))),
    };
    if of.limited() {
        return None;
    }
    if std::ptr::eq(of, &crate::limits::YOUTUBE_MEDIA) {
        // (As the gate counts what is asked of YouTube.)
        crate::limits::e2e_counts::attempted("YouTube");
        YT_FETCHES.fetch_add(1, Ordering::Relaxed);
    } else {
        SC_FETCHES.fetch_add(1, Ordering::Relaxed);
        crate::limits::e2e_counts::attempted("SoundCloud");
        if let Source::Video(id, _) = source {
            lock(&SERVED).push(id.trim_start_matches("soundcloud:").to_owned());
        }
    }
    let wav = if wav.exists() || std::ptr::eq(of, &crate::limits::SOUNDCLOUD) { wav } else { dir.join("yt-default.wav") };
    let Ok(data) = std::fs::read(&wav) else { return Some(None) };
    if file.write_all(&data).is_err() {
        return Some(None);
    }
    bytes.store(data.len() as u64, Ordering::Relaxed);
    Some(Some(of))
}

/// YouTube's gates, by name.
const GATES: [&str; 2] = ["YouTube", "YouTube browse"];

/// The player told the listener this (see `youtube::notice`).
pub fn noticed(words: &str) {
    lock(&NOTICES).push(words.to_owned());
}

/// `<uri>|<artist>|<title>|<secs>` as a song.
fn song_of(rest: &str) -> Result<Track, String> {
    match rest.split('|').collect::<Vec<_>>()[..] {
        [uri, artist, title, secs, ..] => Ok(Track {
            uri: uri.to_owned(),
            name: title.to_owned(),
            artists: artist.to_owned(),
            credits: artist.split(", ").map(|a| (a.to_owned(), String::new())).collect(),
            album: "e2e".into(),
            album_id: "e2e".into(),
            duration_ms: secs.parse::<u32>().unwrap_or(0) * 1000,
            ..Default::default()
        }),
        _ => Err("<uri>|<artist>|<title>|<secs>".to_owned()),
    }
}

fn unix_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

fn report(player: &PlayerHandle) -> Value {
    let s = player.state.lock().unwrap_or_else(|e| e.into_inner());
    let current = s.current().cloned();
    let (failed, error, sounds) = (s.failed, s.error.clone(), s.playing && !s.loading);
    drop(s);
    let poisoned = lock(&PLAYED).iter().filter(|(q, secs)| crate::youtube::matched_soundcloud(q, *secs)).count();
    serde_json::json!({
        "yt_attempts": GATES.iter().map(|gate| crate::limits::e2e_counts::attempts(gate)).sum::<usize>(),
        "yt_fetches": YT_FETCHES.load(Ordering::Relaxed),
        "yt_limited": crate::youtube::refused(),
        "sc_attempts": crate::limits::e2e_counts::attempts("SoundCloud"),
        "sc_searches": SC_SEARCHES.load(Ordering::Relaxed),
        "sc_fetches": SC_FETCHES.load(Ordering::Relaxed),
        "served": lock(&SERVED).clone(),
        "gated_count": crate::youtube::gated_count(),
        "match3_sc_poisoned": poisoned,
        "notices": lock(&NOTICES).clone(),
        "storms": STORMS.load(Ordering::Relaxed),
        "current": current.as_ref().map(|t| t.uri.clone()),
        "heard_from": current.as_ref().and_then(crate::standin::heard_from),
        "take_kept": current.as_ref().is_some_and(crate::youtube::is_banked),
        "failed": failed,
        "error": error,
        "sounds": sounds,
    })
}

/// A line of the rate-limit stress test's (see the module's notes); `None` for any other.
pub fn line(what: &str, rest: &str, player: &PlayerHandle) -> Option<Result<(), String>> {
    Some(match what {
        "rl-pool" => {
            let dir = PathBuf::from(rest.trim());
            match std::fs::read(dir.join("pools.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Map<String, Value>>(&b).ok()) {
                Some(pools) => {
                    let pools: Vec<(String, Value)> = pools.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();
                    crate::e2e::said(&format!("rl-pool {} pools", pools.len()));
                    *lock(&POOL) = Some((dir, pools));
                    Ok(())
                }
                None => Err(format!("no pools.json in {rest}")),
            }
        }
        "yt-refuse" => {
            let (why, secs) = rest.split_once(' ').unwrap_or((rest, "600"));
            let why = if why == "bot" { crate::limits::Why::Bot } else { crate::limits::Why::TooMany };
            // (Everything of YouTube's: songs and lists, each its own gate.)
            for gate in [&crate::limits::YOUTUBE_MEDIA, &crate::limits::YOUTUBE_BROWSE] {
                gate.e2e_hold(why, secs.trim().parse().unwrap_or(600));
            }
            crate::e2e::said(&format!("yt-refused {}", crate::youtube::refused()));
            Ok(())
        }
        "yt-probe-result" => {
            let found = if rest.trim() == "back" { crate::limits::Probe::Back } else { crate::limits::Probe::Refused(None) };
            for gate in GATES {
                crate::limits::e2e_counts::probe_finds(gate, found);
            }
            Ok(())
        }
        "yt-pretend" => {
            match rest.trim().parse::<u64>() {
                Ok(0) => GATES.iter().for_each(|gate| crate::limits::e2e_unpretend(gate)),
                Ok(mins) => GATES.iter().for_each(|gate| crate::limits::pretend(gate, mins, crate::now_secs())),
                Err(_) => return Some(Err("yt-pretend <mins>".into())),
            }
            Ok(())
        }
        "rl-bank" => {
            let wav = rest.rsplit('|').next().unwrap_or_default();
            song_of(rest).and_then(|t| crate::youtube::e2e_bank(&t, std::path::Path::new(wav)))
        }
        "rl-play" => song_of(rest).map(|t| {
            lock(&PLAYED).push((format!("{} - {}", t.artists, t.name), t.duration_ms / 1000));
            crate::e2e::said(&format!("picked {} {}", t.uri, unix_ms()));
            player.play_tracks(vec![t], 0);
        }),
        // "Play closest take" for the song on now, as the offer's button does it.
        "rl-take" => song_of(rest).and_then(|t| {
            if !crate::youtube::choose_take(&t) {
                return Err("no take is offered".into());
            }
            crate::e2e::said(&format!("picked {} {}", t.uri, unix_ms()));
            player.load_chosen();
            Ok(())
        }),
        "rl-storm" => song_of(rest).map(|t| {
            STORMS.fetch_add(1, Ordering::Relaxed);
            // Everything that asks YouTube in the background, at once: a search as typed,
            // Home's shelves, the Dig's trending, a hover, the songs fetched ahead, a
            // radio's mix, and the stand-ins wanted for a page.
            let words = format!("{} {}", t.artists, t.name);
            let (a, b, c, d) = (t.clone(), t.clone(), t.clone(), t.clone());
            crate::pool::spawn(move || drop(crate::limits::area("search", || crate::youtube::search_songs(&words))));
            crate::pool::spawn(move || drop(crate::youtube::home_shelves(std::slice::from_ref(&a))));
            crate::pool::spawn(move || drop(crate::youtube::trending(&[b.artists.clone()], &["new"], std::slice::from_ref(&b))));
            crate::jobs::later(crate::jobs::Pri::Soon, move || crate::youtube::fetch_for_saving(&c));
            crate::playfirst::in_view(std::slice::from_ref(&d), &[0]);
            crate::pool::spawn(move || drop(crate::youtube::mix("dQw4w9WgXcQ")));
            crate::standin::want(crate::standin::Tier::Page, &[t]);
        }),
        // A stand-in found for the song a while ago, no longer there: what a click on it
        // finds out.
        "rl-found" => {
            crate::standin::found_there(rest.trim());
            Ok(())
        }
        "ratelimit-report" => {
            crate::e2e::said(&format!("ratelimit {}", report(player)));
            Ok(())
        }
        _ => return None,
    })
}
