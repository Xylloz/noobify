//! Listening along with a friend on Discord, for real: their noobify keeps sending
//! what it plays to a small relay (relay/ in this repository, on Cloudflare), into a
//! room only those they share it with know of, and each friend who clicks Join on
//! Discord follows it there, song after song, through pauses and jumps, until they
//! play something themselves or leave.
//!
//! The room's id travels in Discord's Join secret (see `discord::secret`). Its host
//! holds a key besides, so only they say what plays; a friend who presses play,
//! pause, next or back, jumps in the song or picks another asks the host's noobify,
//! which does it and tells the whole room (see `ask`). The relay tells everyone
//! how many are in the room, which both sides show on Discord as the party's size,
//! with every member's picture. Nothing passes through it but songs: no names, no
//! accounts; and nothing is kept.

use crate::api::Track;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

/// Where the relay runs. `NOOBIFY_RELAY` in the environment points a build at
/// another (a local `wrangler dev`, for testing).
const RELAY: &str = "https://relay.example.invalid";

fn relay() -> String {
    site().replacen("http", "ws", 1)
}

/// The relay's web address, which also serves the "Play on noobify" page.
pub fn site() -> String {
    std::env::var("NOOBIFY_RELAY").unwrap_or_else(|_| RELAY.to_owned()).trim_end_matches('/').to_owned()
}

/// A random id of `len` characters a URL takes as it is, from the system's own
/// random numbers.
fn random_id(len: usize) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = vec![0u8; len];
    getrandom::getrandom(&mut bytes).expect("the system's random numbers");
    bytes.iter().map(|b| LETTERS[(b & 63) as usize] as char).collect()
}

/// Discord's party id for a room: the same for everyone in it, so Discord shows them
/// together, but not the room itself (which lets anyone in).
pub fn party_id(room: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(format!("noobify party {room}").as_bytes());
    format!("noobify-{}", hash[..9].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// What listening along does, for the log; and on the console of a test run that
/// follows a room from the command line (`from_args`).
fn note(what: &str) {
    log::info!("along: {what}");
    if TESTING.load(Ordering::Relaxed) {
        eprintln!("along: {what}");
    }
}

static TESTING: AtomicBool = AtomicBool::new(false);

/// `--offscreen --along <room>`: a test run follows that room as if a friend's Join
/// had been clicked on Discord (relay/test-host.mjs plays the friend).
/// `--offscreen --share <video id>`: it plays that video and shares it as if Discord
/// showed it, printing its room for relay/test-listen.mjs to follow.
pub fn from_args() {
    if let Some(id) = std::env::args().skip_while(|a| a != "--share").nth(1).filter(|_| crate::offscreen()) {
        TESTING.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            let player = loop {
                match crate::remote::player() {
                    Some(p) => break p,
                    None => std::thread::sleep(Duration::from_millis(200)),
                }
            };
            note(&format!("room {}", own_room().0));
            player.play_tracks(vec![Track { uri: format!("youtube:{id}"), name: "Shared".into(), ..Default::default() }], 0);
            let mut n = 0;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                n += 1;
                // A pause at 12 s, playing on at 16 s, a jump at 20 s.
                match n {
                    12 | 16 => player.toggle(),
                    20 => player.seek(90_000),
                    _ => {}
                }
                crate::discord::share(true);
            }
        });
        return;
    }
    let Some(room) = std::env::args().skip_while(|a| a != "--along").nth(1).filter(|_| crate::offscreen()) else { return };
    TESTING.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        while crate::remote::player().is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
        follow(&room);
    });
}

/// Says something to the listener where the player says it couldn't play.
fn say(msg: &str) {
    if let Some(player) = crate::remote::player() {
        player.state.lock().unwrap().error = Some(msg.to_owned());
    }
}

/// This noobify's own room while it runs, and its key as the room's host.
fn own_room() -> &'static (String, String) {
    static ROOM: OnceLock<(String, String)> = OnceLock::new();
    ROOM.get_or_init(|| (random_id(22), random_id(32)))
}

/// The room friends join to listen along: this noobify's own, or, while it listens
/// along itself, the one it follows (so a friend of a friend joins the same room).
pub fn room() -> String {
    following().map(|f| f.room).unwrap_or_else(|| own_room().0.clone())
}

/// How many are in the room `room()` names, the host included.
pub fn party_size() -> usize {
    1 + match following() {
        Some(f) => f.listeners.load(Ordering::Relaxed),
        None => LISTENERS.load(Ordering::Relaxed),
    }
}

/// How many follow this noobify's own room.
static LISTENERS: AtomicUsize = AtomicUsize::new(0);

// ---- Sharing: this noobify as the room's host ----

/// What is sent to the room: the song, when it began (ms since 1970, on this clock),
/// and whether it plays. `None` when nothing is shared.
static SHARED: Mutex<Option<Value>> = Mutex::new(None);

/// Now, in ms since 1970: the clock both ends of a room go by (Windows keeps it to
/// within a fraction of a second of the world's).
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Tells the room what this noobify plays (`None`: nothing shared): the song, where in
/// it, and whether it plays. Called each second; only a change is sent on. The
/// connection to the relay is only held while something is shared.
pub fn share(now: Option<(&Track, u32, bool)>) {
    if following().is_some() {
        return; // the room is someone else's
    }
    let mut shared = SHARED.lock().unwrap();
    let said = now.map(|(track, pos, playing)| {
        let mut start = now_ms() - pos as i64;
        if let Some(was) = shared.as_ref().filter(|was| was["track"]["uri"] == track.uri.as_str() && was["playing"] == playing) {
            let before = was["start"].as_i64().unwrap_or(0);
            // Paused, the start holds still; playing, it stays put but for a jump.
            if !playing || (start - before).abs() < 1500 {
                start = before;
            }
        }
        // `ctl`: this host carries out what its listeners ask (older ones don't).
        json!({"track": track, "start": start, "playing": playing, "ctl": true})
    });
    if *shared == said {
        return;
    }
    *shared = said;
    drop(shared);
    static HOSTING: AtomicBool = AtomicBool::new(false);
    // (Tests stay off the relay.)
    if !cfg!(test) && SHARED.lock().unwrap().is_some() && !HOSTING.swap(true, Ordering::Relaxed) {
        std::thread::spawn(|| {
            host();
            HOSTING.store(false, Ordering::Relaxed);
        });
    }
}

/// Holds the room as its host while something is shared, sending each change and
/// hearing how many listen. Comes back after a dropped connection.
fn host() {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    rt.block_on(async {
        let (room, key) = own_room();
        let url = format!("{}/room/{room}?as=host&key={key}", relay());
        let mut wait = Duration::from_secs(2);
        while SHARED.lock().unwrap().is_some() {
            let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await else {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(60));
                continue;
            };
            wait = Duration::from_secs(2);
            note("sharing in the room");
            let mut sent: Option<Value> = None;
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    got = ws.next() => match got {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                            if let Some(n) = v["listeners"].as_u64() {
                                LISTENERS.store(n as usize, Ordering::Relaxed);
                            }
                            if v["ask"].is_object() {
                                obey(&v["ask"]);
                                // Told to the room at once, not at the next second.
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                crate::discord::share(true);
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    },
                    _ = tick.tick() => {
                        let now = SHARED.lock().unwrap().clone();
                        let Some(now) = now else {
                            let _ = ws.close(None).await;
                            LISTENERS.store(0, Ordering::Relaxed);
                            return;
                        };
                        if sent.as_ref() != Some(&now) {
                            if ws.send(Message::text(json!({"now": now}).to_string())).await.is_err() {
                                break;
                            }
                            sent = Some(now);
                        }
                    }
                }
            }
            LISTENERS.store(0, Ordering::Relaxed);
        }
    });
}

// ---- Following: listening along in someone else's room ----

/// Carries out on the host's player what a listener asked (see `ask`), if it is
/// something a listener may ask.
fn obey(ask: &Value) {
    let Some(player) = crate::remote::player() else { return };
    // A song from a listener: only one any noobify can play, and its cover only from
    // the places covers come from (this noobify fetches it).
    let song = |v: &Value| {
        let mut t = serde_json::from_value::<Track>(v.clone()).ok().filter(|t| crate::link::playable(&t.uri))?;
        for art in [&mut t.art, &mut t.art_big] {
            if art.as_deref().is_some_and(|a| !cover_from_known_place(a)) {
                *art = None;
            }
        }
        Some(t)
    };
    let (playing, ended, there) = {
        let s = player.state.lock().unwrap();
        (s.playing, s.ended, s.current().is_some())
    };
    match ask["do"].as_str().unwrap_or("") {
        "play" if !playing || ended => player.toggle(),
        "pause" if playing && !ended => player.toggle(),
        "seek" => {
            if let Some(ms) = ask["ms"].as_u64() {
                player.seek(ms.min(u32::MAX as u64) as u32);
            }
        }
        "next" => player.next(),
        "prev" => player.prev(),
        "song" => {
            let Some(t) = song(&ask["track"]) else { return };
            note(&format!("a listener played {} by {}", t.name, t.artists));
            if there {
                // Played now, ahead of the host's own queue, which carries on after it.
                player.enqueue(t, true);
                player.next();
            } else {
                player.play_tracks(vec![t], 0);
            }
        }
        "queue" => {
            let tracks: Vec<Track> = ask["tracks"].as_array().into_iter().flatten().take(MOST_ASKED).filter_map(song).collect();
            if ask["next"] == true {
                for t in tracks.into_iter().rev() {
                    player.enqueue(t, true);
                }
            } else {
                player.enqueue_all(tracks);
            }
        }
        _ => {}
    }
}

/// Covers are only taken from the image servers of the places songs come from.
fn cover_from_known_place(url: &str) -> bool {
    let Some(host) = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#', ':']).next()) else { return false };
    ["scdn.co", "spotifycdn.com", "ytimg.com", "ggpht.com", "googleusercontent.com", "sndcdn.com", "dzcdn.net"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// The most songs one ask adds to the host's queue.
const MOST_ASKED: usize = 25;

/// The room being followed, while listening along.
#[derive(Clone)]
pub struct Follow {
    pub room: String,
    listeners: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    /// Whether the room's host (and relay) take asks, and whether the room plays.
    ctl: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    asks: tokio::sync::mpsc::UnboundedSender<Value>,
}

thread_local! {
    /// Set on the thread that follows a room: what it does to the player is the room's
    /// doing, not the listener's, so it isn't asked of the host.
    static CARRYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Something the listener did to their player while listening along.
pub enum Ask {
    Toggle,
    Seek(u32),
    Next,
    Prev,
    Song(Track),
    Queue(Vec<Track>, bool),
}

/// While listening along in a room whose host takes asks, sends what the listener did
/// to the host, who does it for the whole room (this player follows a moment later);
/// true when it went there instead of being done here. Otherwise (not along, or an
/// older host) false, and the player does it itself, as the listener's own.
pub fn ask(what: Ask) -> bool {
    if CARRYING.with(|c| c.get()) {
        return false;
    }
    let Some(f) = following().filter(|f| f.ctl.load(Ordering::Relaxed)) else { return false };
    let fits = |t: &Track| serde_json::to_string(t).map_or(0, |s| s.len()) < 2000;
    let msg = match what {
        Ask::Toggle => json!({"do": if f.playing.load(Ordering::Relaxed) { "pause" } else { "play" }}),
        Ask::Seek(ms) => json!({"do": "seek", "ms": ms}),
        Ask::Next => json!({"do": "next"}),
        Ask::Prev => json!({"do": "prev"}),
        Ask::Song(t) if fits(&t) && crate::link::playable(&t.uri) => json!({"do": "song", "track": t}),
        Ask::Queue(tracks, next) => {
            // As many as fit in one message to the relay.
            let mut size = 0;
            let tracks: Vec<Track> = tracks
                .into_iter()
                .filter(|t| fits(t) && crate::link::playable(&t.uri))
                .take(MOST_ASKED)
                .take_while(|t| {
                    size += serde_json::to_string(t).map_or(0, |s| s.len()) + 1;
                    size < 6000
                })
                .collect();
            if tracks.is_empty() {
                return true;
            }
            json!({"do": "queue", "tracks": tracks, "next": next})
        }
        // A song that can't be sent: played here, which leaves the room.
        Ask::Song(_) => return false,
    };
    note(&format!("asking the host: {}", msg["do"]));
    f.asks.send(json!({"ask": msg})).is_ok()
}

static FOLLOWING: Mutex<Option<Follow>> = Mutex::new(None);

/// The room this noobify is listening along in, if any.
pub fn following() -> Option<Follow> {
    FOLLOWING.lock().unwrap().clone()
}

/// Stops listening along (the song playing carries on, as the listener's own).
pub fn leave() {
    if let Some(f) = FOLLOWING.lock().unwrap().take() {
        f.stop.store(true, Ordering::Relaxed);
        note("left the room");
    }
}

/// Starts listening along in `room` (a friend's Join on Discord), leaving any other.
pub fn follow(room: &str) {
    if room == own_room().0 || !room.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || !(16..=40).contains(&room.len()) {
        return;
    }
    leave();
    let (asks, asked) = tokio::sync::mpsc::unbounded_channel();
    let f = Follow { room: room.to_owned(), listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), asks };
    *FOLLOWING.lock().unwrap() = Some(f.clone());
    // Nothing of its own is shared while it follows.
    *SHARED.lock().unwrap() = None;
    std::thread::spawn(move || listen(f, asked));
}

/// What the room last said is playing, as this noobify has carried it out so far.
struct Along {
    track: Track,
    start: i64,
    playing: bool,
    /// When the song was asked to play here, and whether it was moved to the host's
    /// place in it since.
    asked: Option<Instant>,
    placed: bool,
    /// Whether this last made the song play (true) or pause, to tell the listener
    /// pausing it themselves from the room doing so.
    made: Option<bool>,
}

fn listen(f: Follow, mut asked: tokio::sync::mpsc::UnboundedReceiver<Value>) {
    CARRYING.with(|c| c.set(true));
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    rt.block_on(async {
        let url = format!("{}/room/{}?as=listener", relay(), f.room);
        let mut along: Option<Along> = None;
        // How long the room has had no host, to give up on it in the end.
        let mut alone_since: Option<Instant> = None;
        let mut failures = 0;
        while !f.stop.load(Ordering::Relaxed) {
            let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await else {
                failures += 1;
                if failures >= 5 {
                    say("Couldn't reach your friend's listening-along room");
                    break;
                }
                tokio::time::sleep(Duration::from_secs(2 * failures)).await;
                continue;
            };
            failures = 0;
            note("listening along");
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    got = ws.next() => match got {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                            if let Some(n) = v["listeners"].as_u64() {
                                f.listeners.store(n as usize, Ordering::Relaxed);
                            }
                            if v["host"] == false {
                                alone_since.get_or_insert_with(Instant::now);
                            }
                            if let Some(now) = v.get("now").filter(|n| n.is_object()) {
                                alone_since = None;
                                let Ok(track) = serde_json::from_value::<Track>(now["track"].clone()) else { continue };
                                let same = along.as_ref().is_some_and(|a| a.track.uri == track.uri);
                                let (start, playing) = (now["start"].as_i64().unwrap_or(0), now["playing"] == true);
                                f.ctl.store(now["ctl"] == true && v["asks"] == true, Ordering::Relaxed);
                                f.playing.store(playing, Ordering::Relaxed);
                                match along.as_mut().filter(|_| same) {
                                    Some(a) => {
                                        // The host jumped: to be placed again.
                                        if (a.start - start).abs() > 1500 {
                                            a.placed = false;
                                        }
                                        (a.start, a.playing) = (start, playing);
                                    }
                                    None => along = Some(Along { track, start, playing, asked: None, placed: false, made: None }),
                                }
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    },
                    Some(ask) = asked.recv() => {
                        if ws.send(Message::text(ask.to_string())).await.is_err() {
                            break;
                        }
                    }
                    _ = tick.tick() => {
                        if f.stop.load(Ordering::Relaxed) {
                            let _ = ws.close(None).await;
                            return;
                        }
                        if alone_since.is_some_and(|at| at.elapsed() > Duration::from_secs(120)) {
                            say("Your friend stopped sharing; listening along ended");
                            leave();
                            return;
                        }
                        if let Some(a) = along.as_mut() {
                            if !carry_out(a) {
                                // The listener played something of their own.
                                leave();
                                return;
                            }
                        }
                    }
                }
            }
        }
        if FOLLOWING.lock().unwrap().as_ref().is_some_and(|now| now.room == f.room) {
            leave();
        }
    });
}

/// Makes the player do what the room says: the song, from where the host is in it,
/// playing or paused. False once the listener has gone their own way (another song
/// than the room's, that this didn't start).
fn carry_out(a: &mut Along) -> bool {
    let Some(player) = crate::remote::player() else { return true };
    let (current, playing, loading, pos, done) = {
        let s = player.state.lock().unwrap();
        (s.current().map(|t| t.uri.clone()), s.playing, s.loading, s.position_ms(), s.ended)
    };
    let ours = current.as_deref() == Some(a.track.uri.as_str());
    match a.asked {
        None => {
            note(&format!("playing {} by {}", a.track.name, a.track.artists));
            player.play_tracks(vec![a.track.clone()], 0);
            (a.asked, a.placed, a.made) = (Some(Instant::now()), false, None);
            return true;
        }
        // Asked, and still on its way (or the player hasn't moved to it yet).
        Some(at) if !ours && at.elapsed() < Duration::from_secs(20) => return true,
        // Nothing plays (the song ran out before the host's next one came): wait.
        Some(_) if current.is_none() => return true,
        // Something else plays: the listener chose it.
        Some(_) if !ours => {
            note("the listener played something else: leaving");
            return false;
        }
        Some(_) => {}
    }
    if loading {
        return true;
    }
    let there = (now_ms() - a.start).max(0) as u32;
    // The song is over here, or nearly over in the room: the host's next one is on its
    // way. (The copy here can run out first, being a different upload of it, or a
    // moment ahead; the player then stops at the start, which isn't the listener
    // pausing.)
    let near_end = |ms: u32| a.track.duration_ms > 0 && ms + 3000 >= a.track.duration_ms;
    // (Over here and the host jumped since: it starts again, from where the host is.)
    let ended = near_end(pos) || (a.playing && near_end(there)) || (done && a.placed);
    // The listener paused while the room played on: they went their own way.
    if a.made == Some(true) && a.playing && !playing && !ended && !done {
        note("the listener paused: leaving");
        return false;
    }
    if a.playing {
        if ended {
            return true; // the host's next song is on its way
        }
        if !a.placed || there.abs_diff(pos) > 2500 {
            note(&format!("to {:.1} s (was at {:.1} s)", there as f32 / 1000.0, pos as f32 / 1000.0));
            player.seek(there);
            a.placed = true;
        }
        if !playing {
            note("playing on");
            player.toggle();
        }
    } else if playing {
        note("paused");
        player.toggle();
    }
    a.made = Some(a.playing);
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn rooms_and_keys_are_random_and_fit_the_relay() {
        let (a, b) = (super::random_id(22), super::random_id(22));
        assert_ne!(a, b);
        assert_eq!(a.len(), 22);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn a_song_shared_each_second_only_changes_when_it_does() {
        let t = crate::api::Track { uri: "youtube:abc".into(), name: "One".into(), ..Default::default() };
        let start = || super::SHARED.lock().unwrap().as_ref().unwrap()["start"].as_i64().unwrap();
        super::share(Some((&t, 10_000, true)));
        let first = start();
        // A second on, a second further in: the same start.
        std::thread::sleep(std::time::Duration::from_millis(300));
        super::share(Some((&t, 10_300, true)));
        assert_eq!(start(), first);
        // Paused, it holds still however long it rests.
        super::share(Some((&t, 10_300, false)));
        let paused = start();
        std::thread::sleep(std::time::Duration::from_millis(300));
        super::share(Some((&t, 10_300, false)));
        assert_eq!(start(), paused);
        // A jump moves it.
        super::share(Some((&t, 60_000, true)));
        assert!((first - start() - 50_000).abs() < 1000);
        super::share(None);
        assert!(super::SHARED.lock().unwrap().is_none());
    }

    #[test]
    fn a_listener_s_song_must_be_playable_and_its_cover_from_a_known_place() {
        assert!(crate::link::playable("youtube:dQw4w9WgXcQ"));
        assert!(crate::link::playable("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert!(!crate::link::playable("local:C:/Users/x/song.mp3"));
        assert!(!crate::link::playable("youtube:a b"));
        assert!(super::cover_from_known_place("https://i.scdn.co/image/ab67616d"));
        assert!(super::cover_from_known_place("https://i.ytimg.com/vi/x/hqdefault.jpg"));
        assert!(!super::cover_from_known_place("http://i.scdn.co/image/x"));
        assert!(!super::cover_from_known_place("https://evil.example/i.scdn.co/x"));
        assert!(!super::cover_from_known_place("https://notscdn.co/x"));
        assert!(!super::cover_from_known_place("https://i.scdn.co.evil.example/x"));
    }

    #[test]
    fn a_room_has_one_party_that_does_not_give_the_room_away() {
        let room = "Rm0123456789abcdefghij";
        assert_eq!(super::party_id(room), super::party_id(room));
        assert_ne!(super::party_id(room), super::party_id("Rm0123456789abcdefghiX"));
        assert!(!super::party_id(room).contains(room));
    }
}
