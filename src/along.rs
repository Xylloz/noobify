//! Listening along with a friend on Discord, for real: their noobify keeps sending
//! what it plays to a small relay (relay/ in this repository, on Cloudflare), into a
//! room only those they share it with know of, and each friend who clicks Join on
//! Discord follows it there, song after song, through pauses and jumps, until they
//! play something themselves or leave.
//!
//! Listening along is opt-in on both sides: a friend comes in by the host's Discord
//! invite (or by Join, which Discord has the host accept), or by knocking: the song's
//! title on the host's Discord status leads to a page that asks the host's noobify,
//! by the friend's Discord name, and the host lets them in or not (see `knock`).
//! A room has a public door (its name on the relay, in that link) and a token that
//! lets a listener in, which travels only in Discord's Join secret (see
//! `discord::secret`) and to a knock that was let in. Its host holds a key besides,
//! so only they say what plays; a friend who presses play,
//! pause, next or back, jumps in the song or picks another asks the host's noobify,
//! which does it and tells the whole room (see `ask`). The relay tells everyone
//! how many are in the room, which both sides show on Discord as the party's size,
//! with every member's picture. Nothing passes through it but songs: no names, no
//! accounts; and nothing is kept.

use crate::api::Track;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
            let r = own_room().0;
            note(&format!("room {} {}", r.door, r.token));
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
    // `--along <door> [<token>]`.
    let mut args = std::env::args().skip_while(|a| a != "--along").skip(1);
    let Some(door) = args.next().filter(|_| crate::offscreen()) else { return };
    let token = args.next().filter(|t| !t.starts_with("--")).unwrap_or_default();
    TESTING.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        while crate::remote::player().is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
        follow(Room { door, token });
    });
}

/// Says something to the listener where the player says it couldn't play.
fn say(msg: &str) {
    if let Some(player) = crate::remote::player() {
        player.state.lock().unwrap().error = Some(msg.to_owned());
    }
}

/// A listening-along room: its door, public (the room's name on the relay, where
/// friends knock), and the token that lets a listener in. An older host's room has
/// no token: its id was its only secret.
#[derive(Clone, PartialEq, Debug)]
pub struct Room {
    pub door: String,
    pub token: String,
}

/// This noobify's own room, and its key as the room's host: the same while it runs,
/// and a new one after it ends a party.
static OWN: Mutex<Option<(Room, String)>> = Mutex::new(None);

fn own_room() -> (Room, String) {
    OWN.lock().unwrap().get_or_insert_with(|| (Room { door: random_id(22), token: random_id(22) }, random_id(32))).clone()
}

/// The room friends join to listen along: this noobify's own, or, while it listens
/// along itself, the one it follows (so a friend of a friend joins the same room).
pub fn room() -> Room {
    following().map(|f| f.room).unwrap_or_else(|| own_room().0)
}

/// Whether `s` could be a door or token: what the relay takes.
fn fits_relay(s: &str) -> bool {
    (16..=40).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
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

/// Now, in ms since 1970, on this PC's clock. A host's times are on its own clock,
/// which may be off from a friend's by seconds or more; the friend reckons by how
/// much (see `Clock`).
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Tells the room what this noobify plays (`None`: nothing shared): the song, where in
/// it, and whether it plays. Called each second; only a change is sent on. The
/// connection to the relay is only held while something is shared.
/// The host's next songs, as the room last said (`None`: not listening along). Each
/// only as much as a row shows of it.
static ROOM_QUEUE: Mutex<Option<Vec<Track>>> = Mutex::new(None);

/// What plays next in the room this noobify listens along in, by its host's queue.
pub fn room_queue() -> Option<Vec<Track>> {
    ROOM_QUEUE.lock().unwrap().clone()
}

/// The songs coming up, shared with the room as small as a queue's row needs them, as
/// many as fit the relay's 8 KB for a message beside the song playing.
fn next_shared(next: &[Track]) -> Vec<Value> {
    let mut out: Vec<Value> = next.iter().take(15).map(|t| json!({"uri": t.uri, "name": t.name, "artists": t.artists, "art": t.art, "duration_ms": t.duration_ms})).collect();
    while !out.is_empty() && serde_json::to_string(&out).map_or(0, |s| s.len()) > 4500 {
        out.pop();
    }
    out
}

pub fn share(now: Option<(&Track, u32, bool)>, next: &[Track]) {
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
        // `next`: the host's queue, which its listeners see as the room's.
        json!({"track": track, "start": start, "playing": playing, "ctl": true, "next": next_shared(next)})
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
        let mut wait = Duration::from_secs(2);
        while SHARED.lock().unwrap().is_some() {
            // (Asked each time: a party ended moves this noobify to a new room.)
            let (room, key) = own_room();
            let url = format!("{}/room/{}?as=host&key={key}&token={}", relay(), room.door, room.token);
            let Ok((mut ws, _)) = tokio_tungstenite::connect_async(&url).await else {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(60));
                continue;
            };
            wait = Duration::from_secs(2);
            note("sharing in the room");
            let mut sent: Option<Value> = None;
            // The newest ask heard from each listener (see `newer`).
            let mut seqs = std::collections::HashMap::new();
            // Said again now and then though nothing changed, so friends keep their
            // reckoning of this PC's clock (see `Clock`), and at once to a friend just in.
            let (mut sent_at, mut resend) = (Instant::now(), false);
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    got = ws.next() => match got {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                            if let Some(n) = v["listeners"].as_u64() {
                                // A friend just in heard the relay's copy of the last
                                // message, sent who knows when: they hear it afresh, the
                                // time it is sent and all (see `Clock`).
                                if LISTENERS.swap(n as usize, Ordering::Relaxed) < n as usize {
                                    resend = true;
                                }
                            }
                            if let (Some(id), Some(name)) = (v["knock"]["id"].as_str(), v["knock"]["name"].as_str()) {
                                note("a friend knocked");
                                asked_to_join(Request { id: id.to_owned(), name: name.to_owned(), discord: false });
                            }
                            if let Some(id) = v["gone"].as_str() {
                                REQUESTS.lock().unwrap().retain(|r| r.discord || r.id != id);
                                crate::remote::repaint();
                            }
                            if v["ask"].is_object() && newer(&mut seqs, &v["ask"]) {
                                obey(&v["ask"]);
                                // Told to the room at once, not at the next second: a
                                // jump is in the player's place already; what the engine
                                // does (play, pause) a moment later. (Not waited for here,
                                // which held up the asks behind this one.)
                                crate::discord::share(true);
                                tokio::spawn(async {
                                    tokio::time::sleep(Duration::from_millis(300)).await;
                                    crate::discord::share(true);
                                });
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    },
                    _ = tick.tick() => {
                        // The host's answers to knocks, and the end of a party.
                        let out = std::mem::take(&mut *OUTBOX.lock().unwrap());
                        let mut ended = false;
                        for msg in out {
                            ended |= msg["end"] == true;
                            if ws.send(Message::text(msg.to_string())).await.is_err() {
                                break;
                            }
                        }
                        if ended {
                            // A new room: the old one's door, token and invites are done with.
                            note("ended the party");
                            *OWN.lock().unwrap() = None;
                            LISTENERS.store(0, Ordering::Relaxed);
                            REQUESTS.lock().unwrap().retain(|r| r.discord);
                            let _ = ws.close(None).await;
                            crate::discord::wake();
                            break;
                        }
                        let now = SHARED.lock().unwrap().clone();
                        let Some(now) = now else {
                            let _ = ws.close(None).await;
                            LISTENERS.store(0, Ordering::Relaxed);
                            REQUESTS.lock().unwrap().retain(|r| r.discord);
                            return;
                        };
                        if sent.as_ref() != Some(&now) || resend || sent_at.elapsed() > Duration::from_secs(10) {
                            // `at`: when this went, on this PC's clock.
                            let mut out = now.clone();
                            out["at"] = json!(now_ms());
                            if ws.send(Message::text(json!({"now": out}).to_string())).await.is_err() {
                                break;
                            }
                            (sent, sent_at, resend) = (Some(now), Instant::now(), false);
                        }
                    }
                }
            }
            LISTENERS.store(0, Ordering::Relaxed);
            // Knocks at a room the host isn't in can't be answered.
            REQUESTS.lock().unwrap().retain(|r| r.discord);
            crate::remote::repaint();
        }
    });
}

/// Someone asking to listen along, for the host to let in or not: a knock at the
/// room's door (`id` the relay's), or Discord's Ask to Join (`id` the Discord user's).
#[derive(Clone, Debug)]
pub struct Request {
    pub id: String,
    pub name: String,
    discord: bool,
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// What the host's noobify tells the relay next: answers to knocks, an ended party.
static OUTBOX: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// Those asking to listen along, oldest first.
pub fn requests() -> Vec<Request> {
    REQUESTS.lock().unwrap().clone()
}

fn asked_to_join(r: Request) {
    let mut all = REQUESTS.lock().unwrap();
    all.retain(|o| !(o.discord == r.discord && o.id == r.id));
    all.push(r);
    // A handful at most; the oldest go unanswered.
    let extra = all.len().saturating_sub(5);
    all.drain(..extra);
    drop(all);
    crate::remote::repaint();
}

/// Discord's Ask to Join from the user `id` (named `name`), for the host to answer.
pub fn asked_on_discord(id: &str, name: &str) {
    asked_to_join(Request { id: id.to_owned(), name: name.to_owned(), discord: true });
}

/// The host lets `r` in, or not.
pub fn answer(r: &Request, yes: bool) {
    REQUESTS.lock().unwrap().retain(|o| !(o.discord == r.discord && o.id == r.id));
    note(if yes { "let a friend in" } else { "turned a friend down" });
    if r.discord {
        crate::discord::answer(&r.id, yes);
    } else {
        OUTBOX.lock().unwrap().push(json!({ if yes { "let" } else { "no" }: r.id }));
    }
}

/// Ends this noobify's listening party for everyone in it: they are told and go back
/// to their own music, and the room is closed for good (a new one takes its place,
/// so old invites lead nowhere).
pub fn end_party() {
    if following().is_none() && LISTENERS.load(Ordering::Relaxed) > 0 {
        OUTBOX.lock().unwrap().push(json!({"end": true}));
    }
}

/// How many friends listen along with this noobify, as their host.
pub fn hosting() -> usize {
    if following().is_some() { 0 } else { LISTENERS.load(Ordering::Relaxed) }
}

// ---- Knocking: asking a friend to let this noobify listen along ----

/// The door knocked at while waiting for an answer, and how to stop waiting.
static KNOCKING: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);

/// Whether this noobify is waiting to be let in somewhere.
pub fn knocking() -> bool {
    KNOCKING.lock().unwrap().is_some()
}

/// Stops waiting to be let in.
pub fn stop_knocking() {
    if let Some((_, stop)) = KNOCKING.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Asks the host of the room at `door` (from the "Ask to listen along" page) to let
/// this noobify listen along, by the listener's Discord name, and follows the room
/// once let in.
pub fn knock(door: &str) {
    if !fits_relay(door) || door == own_room().0.door || following().is_some_and(|f| f.room.door == door) {
        return;
    }
    stop_knocking();
    let stop = Arc::new(AtomicBool::new(false));
    *KNOCKING.lock().unwrap() = Some((door.to_owned(), stop.clone()));
    crate::remote::repaint();
    let door = door.to_owned();
    std::thread::spawn(move || {
        let said = knock_at(&door, &stop);
        let mut k = KNOCKING.lock().unwrap();
        if k.as_ref().is_some_and(|(d, _)| *d == door) {
            *k = None;
        }
        drop(k);
        match said {
            Ok(token) if !stop.load(Ordering::Relaxed) => follow(Room { door, token }),
            Ok(_) => {}
            Err(why) if !stop.load(Ordering::Relaxed) => say(why),
            Err(_) => {}
        }
        crate::remote::repaint();
    });
}

/// Knocks and waits for the host's answer: the room's token, or why not.
fn knock_at(door: &str, stop: &AtomicBool) -> Result<String, &'static str> {
    let name = crate::discord::my_name().unwrap_or_else(|| "A friend (not signed in to Discord)".into());
    let url = format!("{}/room/{door}?as=knock&name={}", relay(), crate::api::encode(&name));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| "Couldn't ask to listen along")?;
    rt.block_on(async {
        let (mut ws, _) = match tokio_tungstenite::connect_async(&url).await {
            Ok(ws) => ws,
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 429 => return Err("Your friend's listening party is full"),
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 410 => return Err("That listening party has ended"),
            Err(tokio_tungstenite::tungstenite::Error::Http(_)) => return Err("Your friend isn't sharing what they play right now"),
            Err(_) => return Err("Couldn't reach the listening-along service"),
        };
        note("knocked; waiting to be let in");
        let began = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                got = ws.next() => match got {
                    Some(Ok(Message::Text(text))) => {
                        let v: Value = serde_json::from_str(&text).unwrap_or_default();
                        if let Some(token) = v["token"].as_str().filter(|t| fits_relay(t)) {
                            return Ok(token.to_owned());
                        }
                        if v["no"] == true {
                            return Err("Your friend didn't let you in this time");
                        }
                        if v["gone"] == true || v["ended"] == true {
                            return Err("Your friend stopped sharing before answering");
                        }
                    }
                    Some(Ok(_)) => {}
                    _ => return Err("Your friend stopped sharing before answering"),
                },
                _ = tick.tick() => {
                    if stop.load(Ordering::Relaxed) {
                        let _ = ws.close(None).await;
                        return Err("");
                    }
                    if began.elapsed() > Duration::from_secs(180) {
                        let _ = ws.close(None).await;
                        return Err("Your friend didn't answer");
                    }
                }
            }
        }
    })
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
    let (playing, ended, there, current) = {
        let s = player.state.lock().unwrap();
        (s.playing, s.ended, s.current().is_some(), s.current().map(|t| t.uri.clone()))
    };
    if !for_this_song(ask, current.as_deref()) {
        note(&format!("a listener's {} was for a song before this one", ask["do"]));
        return;
    }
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

/// Whether an ask still fits the song playing: a jump, next or back says which song it
/// was made in (`uri`), and one for a song the room has since left (a skip crossing it
/// on the way) is not carried out in this one. Play and pause fit any song, and so
/// does an ask from an older noobify, which doesn't say.
fn for_this_song(ask: &Value, current: Option<&str>) -> bool {
    let song_s_own = matches!(ask["do"].as_str(), Some("seek" | "next" | "prev"));
    !song_s_own || ask["uri"].as_str().is_none_or(|uri| Some(uri) == current)
}

/// Whether this ask is newer than the last one heard from its listener (`by`, with
/// `seq` counting up from each): one heard again or out of turn isn't done twice.
fn newer(seqs: &mut std::collections::HashMap<String, u64>, ask: &Value) -> bool {
    let (Some(by), Some(seq)) = (ask["by"].as_str(), ask["seq"].as_u64()) else { return true };
    if seqs.get(by).is_some_and(|last| *last >= seq) {
        return false;
    }
    // Ten at most: the room holds nine listeners.
    if seqs.len() >= 10 && !seqs.contains_key(by) {
        seqs.clear();
    }
    seqs.insert(by.to_owned(), seq);
    true
}

/// Of the asks waiting to go to the host, only the last jump: a drag across the bar,
/// or several jumps while the connection was busy, go as one, the place let go at.
fn coalesce(asks: Vec<Value>) -> Vec<Value> {
    let last = asks.iter().rposition(|a| a["ask"]["do"] == "seek");
    asks.into_iter().enumerate().filter(|(i, a)| a["ask"]["do"] != "seek" || Some(*i) == last).map(|(_, a)| a).collect()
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
    pub room: Room,
    listeners: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    /// Whether the room's host (and relay) take asks, and whether the room plays.
    ctl: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    /// The song the room last said it plays, which each ask names (see `for_this_song`).
    song: Arc<Mutex<String>>,
    /// Who this listener is to the host, for the order of its asks (see `newer`).
    by: String,
    asks: tokio::sync::mpsc::UnboundedSender<Value>,
}

/// The number of the next ask this noobify makes of a host.
static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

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
    let mut msg = match what {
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
    let song = f.song.lock().unwrap().clone();
    if !song.is_empty() {
        msg["uri"] = json!(song);
    }
    msg["by"] = json!(f.by);
    msg["seq"] = json!(ASKED.fetch_add(1, Ordering::Relaxed));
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
        *ROOM_QUEUE.lock().unwrap() = None;
        f.stop.store(true, Ordering::Relaxed);
        note("left the room");
    }
}

/// Starts listening along in `room` (a friend's Join or invite on Discord, or a knock
/// let in), leaving any other.
pub fn follow(room: Room) {
    if room.door == own_room().0.door || !fits_relay(&room.door) || !(room.token.is_empty() || fits_relay(&room.token)) {
        return;
    }
    stop_knocking();
    leave();
    let (asks, asked) = tokio::sync::mpsc::unbounded_channel();
    let f = Follow { room, listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), song: Default::default(), by: random_id(12), asks };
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
    /// Whether it was found not to play here (the listener was told why).
    cant: bool,
    /// How long the audio playing here is, when not the host's song's length (another
    /// upload standing in, from SoundCloud while YouTube limits this PC); and when that
    /// was last looked at.
    length: Option<u32>,
    measured: Option<Instant>,
}

/// How far the host's clock is ahead of this PC's. Each message from the host says when
/// it went, on the host's clock; less when it was heard here, that is how far ahead
/// the host's clock is, less the time the message took on the way (never under
/// nothing). So the largest of the last few minutes' is the nearest, and keeps up
/// with either clock being set right meanwhile.
#[derive(Default)]
struct Clock {
    heard: Vec<(Instant, i64)>,
}

impl Clock {
    const KEPT: Duration = Duration::from_secs(180);

    /// A message sent at `sent` (the host's clock) heard at `here` (this one's).
    fn heard(&mut self, sent: i64, here: i64, now: Instant) {
        self.heard.retain(|(at, _)| now.duration_since(*at) < Self::KEPT);
        self.heard.push((now, sent - here));
    }

    /// The host's clock less this one's; 0 before the host has said (and from an
    /// older host, which doesn't).
    fn ahead(&self) -> i64 {
        self.heard.iter().map(|h| h.1).max().unwrap_or(0)
    }
}

fn listen(f: Follow, mut asked: tokio::sync::mpsc::UnboundedReceiver<Value>) {
    CARRYING.with(|c| c.set(true));
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    rt.block_on(async {
        let url = match f.room.token.as_str() {
            "" => format!("{}/room/{}?as=listener", relay(), f.room.door),
            token => format!("{}/room/{}?as=listener&token={token}", relay(), f.room.door),
        };
        let mut along: Option<Along> = None;
        let mut clock = Clock::default();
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
            // The first word on coming in is the relay's copy of the host's last, sent
            // who knows how long ago: its time says nothing of the host's clock.
            let mut first = true;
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
                            if v["ended"] == true {
                                say("Your friend ended the listening party");
                                leave();
                                return;
                            }
                            if let Some(now) = v.get("now").filter(|n| n.is_object()) {
                                alone_since = None;
                                if let Some(sent) = now["at"].as_i64().filter(|_| !first) {
                                    clock.heard(sent, now_ms(), Instant::now());
                                }
                                first = false;
                                let Ok(track) = serde_json::from_value::<Track>(now["track"].clone()) else { continue };
                                // (An older host shares no queue: none is shown rather than an empty one.)
                                *ROOM_QUEUE.lock().unwrap() = Some(serde_json::from_value::<Vec<Track>>(now["next"].clone()).unwrap_or_default()).filter(|_| now.get("next").is_some());
                                let same = along.as_ref().is_some_and(|a| a.track.uri == track.uri);
                                let (start, playing) = (now["start"].as_i64().unwrap_or(0), now["playing"] == true);
                                f.ctl.store(now["ctl"] == true && v["asks"] == true, Ordering::Relaxed);
                                f.playing.store(playing, Ordering::Relaxed);
                                *f.song.lock().unwrap() = track.uri.clone();
                                match along.as_mut().filter(|_| same) {
                                    Some(a) => {
                                        // The host jumped: to be placed again.
                                        if (a.start - start).abs() > 1500 {
                                            a.placed = false;
                                        }
                                        (a.start, a.playing) = (start, playing);
                                    }
                                    None => along = Some(Along { track, start, playing, asked: None, placed: false, made: None, cant: false, length: None, measured: None }),
                                }
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => break,
                    },
                    Some(ask) = asked.recv() => {
                        let mut waiting = vec![ask];
                        while let Ok(more) = asked.try_recv() {
                            waiting.push(more);
                        }
                        let mut lost = false;
                        for ask in coalesce(waiting) {
                            if ws.send(Message::text(ask.to_string())).await.is_err() {
                                lost = true;
                                break;
                            }
                        }
                        if lost {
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
                            if !carry_out(a, clock.ahead()) {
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

/// Whether the song is over here (at `pos`, of audio `here` long), or nearly over in
/// the room (`there`, where the host is while it plays, in a song `host` long): the
/// host's next one is on its way, and nothing is to be done till it comes. (The copy
/// here can run out first, being another upload of it, or a moment ahead; the player
/// then stops at the start, which isn't the listener pausing. Nor is it jumped to
/// past its own end.)
fn over(pos: u32, there: Option<u32>, host: u32, here: u32) -> bool {
    let near_end = |ms: u32, len: u32| len > 0 && ms + 3000 >= len;
    near_end(pos, here) || there.is_some_and(|t| near_end(t, host) || near_end(t, here))
}

/// Makes the player do what the room says: the song, from where the host is in it,
/// playing or paused. False once the listener has gone their own way (another song
/// than the room's, that this didn't start). `ahead`: how far the host's clock is
/// ahead of this one's (see `Clock`).
fn carry_out(a: &mut Along, ahead: i64) -> bool {
    let Some(player) = crate::remote::player() else { return true };
    let (current, playing, loading, pos, done, failed, error) = {
        let s = player.state.lock().unwrap();
        (s.current().map(|t| t.uri.clone()), s.playing, s.loading, s.position_ms(), s.ended, s.failed, s.error.clone())
    };
    let ours = current.as_deref() == Some(a.track.uri.as_str());
    match a.asked {
        None => {
            note(&format!("playing {} by {}", a.track.name, a.track.artists));
            player.play_tracks(vec![a.track.clone()], 0);
            (a.asked, a.placed, a.made, a.cant, a.length, a.measured) = (Some(Instant::now()), false, None, false, None, None);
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
    // It can't play here (YouTube limiting this PC, say): the listener stays in the
    // room, the player saying why, until the host's next song. Not a pause of theirs,
    // and nothing to jump in or play on.
    if failed {
        if !a.cant {
            note(&format!("can't play {} here ({}): waiting for the next song", a.track.name, error.unwrap_or_default()));
            a.cant = true;
        }
        return true;
    }
    // Another upload standing in runs its own length, which places it, not the host's.
    if a.length.is_none() && a.measured.is_none_or(|at| at.elapsed() > Duration::from_secs(5)) {
        a.measured = Some(Instant::now());
        if crate::youtube::stood_in(&a.track) {
            a.length = crate::youtube::length_of(&a.track).filter(|ms| ms.abs_diff(a.track.duration_ms) > 1500);
        }
    }
    let here = a.length.unwrap_or(a.track.duration_ms);
    // (The start is on the host's clock.)
    let there = (now_ms() + ahead - a.start).max(0) as u32;
    // (Over here and the host jumped since: it starts again, from where the host is.)
    let ended = over(pos, a.playing.then_some(there), a.track.duration_ms, here) || (done && a.placed);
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
        super::share(Some((&t, 10_000, true)), &[]);
        let first = start();
        // A second on, a second further in: the same start.
        std::thread::sleep(std::time::Duration::from_millis(300));
        super::share(Some((&t, 10_300, true)), &[]);
        assert_eq!(start(), first);
        // Paused, it holds still however long it rests.
        super::share(Some((&t, 10_300, false)), &[]);
        let paused = start();
        std::thread::sleep(std::time::Duration::from_millis(300));
        super::share(Some((&t, 10_300, false)), &[]);
        assert_eq!(start(), paused);
        // A jump moves it.
        super::share(Some((&t, 60_000, true)), &[]);
        assert!((first - start() - 50_000).abs() < 1000);
        super::share(None, &[]);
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
    fn a_jump_meant_for_an_earlier_song_is_not_made_in_this_one() {
        use serde_json::json;
        // The host's queue goes with the song, kept small enough for the relay.
        let long = super::Track { uri: "youtube:".to_owned() + &"x".repeat(11), name: "N".repeat(200), artists: "A".repeat(200), art: Some("https://".to_owned() + &"i".repeat(200)), ..Default::default() };
        let next = super::next_shared(&vec![long; 40]);
        assert!(!next.is_empty() && next.len() <= 15);
        assert!(serde_json::to_string(&next).unwrap().len() <= 4500);
        let back: Vec<super::Track> = serde_json::from_value(serde_json::Value::Array(next)).unwrap();
        assert_eq!(back[0].name.len(), 200);
        let seek = |uri: &str| json!({"do": "seek", "ms": 1000, "uri": uri});
        assert!(super::for_this_song(&seek("youtube:a"), Some("youtube:a")));
        assert!(!super::for_this_song(&seek("youtube:a"), Some("youtube:b")));
        assert!(!super::for_this_song(&json!({"do": "next", "uri": "youtube:a"}), Some("youtube:b")));
        // Pausing fits any song; an older listener's asks say no song.
        assert!(super::for_this_song(&json!({"do": "pause", "uri": "youtube:a"}), Some("youtube:b")));
        assert!(super::for_this_song(&json!({"do": "seek", "ms": 1000}), Some("youtube:b")));
    }

    #[test]
    fn a_host_s_clock_is_reckoned_by_its_quickest_message() {
        use std::time::{Duration, Instant};
        let mut clock = super::Clock::default();
        assert_eq!(clock.ahead(), 0);
        // The host's clock is 40 s behind; messages take 30 to 400 ms on the way.
        let t = Instant::now();
        for (n, took) in [400, 30, 120].into_iter().enumerate() {
            let sent = 1_000_000 + n as i64 * 10_000;
            clock.heard(sent, sent + 40_000 + took, t + Duration::from_secs(n as u64 * 10));
        }
        assert_eq!(clock.ahead(), -40_030);
        // Minutes later, the host's clock set right: the old reckoning goes.
        clock.heard(5_000_000, 5_000_050, t + Duration::from_secs(400));
        assert_eq!(clock.ahead(), -50);
    }

    #[test]
    fn a_shorter_upload_standing_in_is_placed_by_its_own_length() {
        // The host's song runs 4 min; the upload here 3.
        let (host, here) = (240_000, 180_000);
        assert!(!super::over(60_000, Some(60_000), host, here));
        // The room is 3 min 30 in: past the end here, so not jumped to.
        assert!(super::over(60_000, Some(210_000), host, here));
        assert!(super::over(178_000, None, host, here));
        // Paused in the room, only the copy here can be over.
        assert!(!super::over(60_000, None, host, here));
        assert!(!super::over(60_000, Some(60_000), 0, 0));
    }

    #[test]
    fn asks_waiting_to_go_keep_only_the_last_jump() {
        use serde_json::json;
        let ask = |what: &str, ms: u64| json!({"ask": {"do": what, "ms": ms}});
        let out = super::coalesce(vec![ask("seek", 1), ask("seek", 2), ask("next", 0), ask("seek", 3), ask("pause", 0)]);
        assert_eq!(out, vec![ask("next", 0), ask("seek", 3), ask("pause", 0)]);
    }

    #[test]
    fn an_ask_heard_again_or_out_of_turn_is_not_done_twice() {
        use serde_json::json;
        let mut seqs = std::collections::HashMap::new();
        let ask = |by: &str, seq: u64| json!({"do": "next", "by": by, "seq": seq});
        assert!(super::newer(&mut seqs, &ask("a", 1)));
        assert!(!super::newer(&mut seqs, &ask("a", 1)));
        assert!(super::newer(&mut seqs, &ask("b", 1)));
        assert!(super::newer(&mut seqs, &ask("a", 3)));
        assert!(!super::newer(&mut seqs, &ask("a", 2)));
        assert!(super::newer(&mut seqs, &json!({"do": "next"})));
    }

    #[test]
    fn a_room_has_one_party_that_does_not_give_the_room_away() {
        let room = "Rm0123456789abcdefghij";
        assert_eq!(super::party_id(room), super::party_id(room));
        assert_ne!(super::party_id(room), super::party_id("Rm0123456789abcdefghiX"));
        assert!(!super::party_id(room).contains(room));
    }
}
