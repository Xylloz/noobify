//! Listening along with a friend on Discord, for real: their noobify keeps sending
//! what it plays to a small relay (relay/ in this repository, on Cloudflare), into a
//! room only those they share it with know of, and each friend who clicks Join on
//! Discord follows it there, song after song, through pauses and jumps, until they
//! play something themselves or leave.
//!
//! Listening along is opt-in on both sides: a friend comes in by the host's Discord
//! invite (or by Join, which Discord has the host accept), or by knocking: the song's
//! title on the host's Discord status leads to a page that asks the host's noobify,
//! by the name their noobify goes by, and the host lets them in or not (see `knock`).
//! A room has a public door (its name on the relay, in that link) and a token that
//! lets a listener in, which travels only in Discord's Join secret (see
//! `discord::secret`) and to a knock that was let in. Its host holds a key besides,
//! so only they say what plays; a friend who presses play,
//! pause, next or back, jumps in the song or picks another asks the host's noobify,
//! which does it and tells the whole room (see `ask`). The relay tells everyone
//! how many are in the room, which both sides show on Discord as the party's size,
//! with every member's picture. Nothing passes through it but songs and who is in
//! the party (each member's name and small picture, as their own noobify has them):
//! no accounts; and nothing is kept.
//!
//! A party outlives its host. The host leaving (Leave, closing noobify, or its
//! connection gone longer than a reconnect takes) hands it to whoever has been in it
//! longest: the relay gives their noobify the room's new key (see `take_over`), and it
//! carries on from where the music is, with the party's queue and everyone in it, in
//! the same room, so invites still work. Only "End party" ends it for everyone.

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
static ROOM_QUEUE: Mutex<Option<Vec<(Track, String)>>> = Mutex::new(None);

/// What plays next in the room this noobify listens along in, by its host's queue:
/// each song with who in the party added it (see `added_by`).
pub fn room_queue() -> Option<Vec<(Track, String)>> {
    ROOM_QUEUE.lock().unwrap().clone()
}

/// The songs coming up, shared with the room as small as a queue's row needs them, as
/// many as fit the relay's 8 KB for a message beside the song playing.
fn next_shared(next: &[Track]) -> Vec<Value> {
    let mut out: Vec<Value> = next.iter().take(15).map(|t| json!({"uri": t.uri, "name": t.name, "artists": t.artists, "art": t.art, "duration_ms": t.duration_ms, "by": added_by(&t.uri)})).collect();
    while !out.is_empty() && serde_json::to_string(&out).map_or(0, |s| s.len()) > 4000 {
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
        // `party`: who is in it, and whether everyone steers it (see `Party`).
        json!({"track": track, "start": start, "playing": playing, "ctl": true, "next": next_shared(next), "party": party_shared()})
    });
    if *shared == said {
        return;
    }
    *shared = said;
    drop(shared);
    static HOSTING: AtomicBool = AtomicBool::new(false);
    // (Tests, and the demo's party, stay off the relay.)
    if !cfg!(test) && !DEMO.load(Ordering::Relaxed) && SHARED.lock().unwrap().is_some() && !HOSTING.swap(true, Ordering::Relaxed) {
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
            let mut ws = match tokio_tungstenite::connect_async(&url).await {
                Ok((ws, _)) => ws,
                // Away too long: the party carried on with another host, whose key this
                // one no longer is (403), or it has ended since (410).
                Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 403 || r.status() == 410 => {
                    moved_on(room, r.status() == 403);
                    continue;
                }
                Err(_) => {
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(Duration::from_secs(60));
                    continue;
                }
            };
            wait = Duration::from_secs(2);
            note("sharing in the room");
            let mut sent: Option<Value> = None;
            // The newest ask heard from each listener (see `newer`).
            let mut seqs = std::collections::HashMap::new();
            // Said again now and then though nothing changed, so friends keep their
            // reckoning of this PC's clock (see `Clock`), and at once to a friend just in.
            let (mut sent_at, mut resend) = (Instant::now(), false);
            // Who is next in line, as last told the relay on this connection (see `heirs`).
            let mut heirs_told: Option<Vec<String>> = None;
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
                                // (Someone came or went: each listener's place in line
                                // is said again, on whatever connection they are now.)
                                heirs_told = None;
                            }
                            if let (Some(id), Some(name)) = (v["knock"]["id"].as_str(), v["knock"]["name"].as_str()) {
                                note("a friend knocked");
                                asked_to_join(Request { id: id.to_owned(), name: name.to_owned(), discord: false });
                            }
                            if let Some(id) = v["gone"].as_str() {
                                REQUESTS.lock().unwrap().retain(|r| r.discord || r.id != id);
                                crate::remote::repaint();
                            }
                            if v["left"].is_string() || v["here"].is_array() {
                                gone(v["left"].as_str(), v["here"].as_array().map(|h| h.as_slice()));
                            }
                            if v["ask"]["do"] == "hello" && newer(&mut seqs, &v["ask"]) {
                                heirs_told = None;
                                let by = v["ask"]["by"].as_str().unwrap_or_default();
                                let (new, pictured) = hello(&v["ask"]);
                                let mut out = OUTBOX.lock().unwrap();
                                if new {
                                    note("a friend said who they are");
                                    // Everyone's pictures to them.
                                    out.extend(faces_for(Some(by), None));
                                }
                                if pictured {
                                    // And theirs to everyone.
                                    out.extend(faces_for(None, Some(&public_id(by))));
                                }
                                drop(out);
                                crate::discord::share(true);
                            } else if v["ask"].is_object() && newer(&mut seqs, &v["ask"]) {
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
                        let (mut ended, mut handed) = (false, false);
                        for msg in out {
                            ended |= msg["end"] == true;
                            handed |= msg["hand"] == true;
                            if ws.send(Message::text(msg.to_string())).await.is_err() {
                                break;
                            }
                        }
                        if ended || handed {
                            // A new room: the old one's door, token and invites are done
                            // with here (handed on, they are the new host's).
                            note(if ended { "ended the party" } else { "left the party to its next host" });
                            *OWN.lock().unwrap() = None;
                            LISTENERS.store(0, Ordering::Relaxed);
                            REQUESTS.lock().unwrap().retain(|r| r.discord);
                            party_over();
                            let _ = ws.close(None).await;
                            HANDED.store(true, Ordering::Relaxed);
                            crate::discord::wake();
                            break;
                        }
                        // Who would carry the party on, should this noobify go.
                        let line = heirs();
                        if heirs_told.as_ref() != Some(&line) {
                            if ws.send(Message::text(json!({"heirs": line}).to_string())).await.is_err() {
                                break;
                            }
                            heirs_told = Some(line);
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
    if following().is_some() {
        return;
    }
    if LISTENERS.load(Ordering::Relaxed) > 0 {
        OUTBOX.lock().unwrap().push(json!({"end": true}));
    } else {
        // Started, and nobody came: there is no one to tell.
        party_over();
    }
    crate::remote::repaint();
}

/// Whether this noobify has told the relay it is leaving its party (or ending it), for
/// `closing` to wait on.
static HANDED: AtomicBool = AtomicBool::new(false);

/// Who in this noobify's party would carry it on as its host, were it to leave: the
/// one in it longest whose noobify can (an older one can't).
pub fn heir() -> Option<Member> {
    if following().is_some() {
        return None;
    }
    ROSTER.lock().unwrap().iter().find(|(_, m)| m.lead).map(|(_, m)| m.clone())
}

/// The host leaves its party: it carries on for everyone else, with the one in it
/// longest as its host (see `heir`); with nobody who could, it ends. The song playing
/// here carries on as this noobify's own.
pub fn hand_over() {
    if following().is_some() {
        return;
    }
    if LISTENERS.load(Ordering::Relaxed) > 0 {
        OUTBOX.lock().unwrap().push(json!({"hand": true}));
    } else {
        party_over();
    }
    crate::remote::repaint();
}

/// noobify is closing: a party it hosts is handed on at once, rather than after the
/// relay's wait for a host that only dropped. Waits a moment for that to be said.
pub fn closing() {
    if hosting() == 0 || DEMO.load(Ordering::Relaxed) {
        return;
    }
    HANDED.store(false, Ordering::Relaxed);
    hand_over();
    let began = Instant::now();
    while !HANDED.load(Ordering::Relaxed) && began.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The ids those next in line for host ask by, in the order they came: the members
/// whose noobify can carry a party on, and whom the relay knows by that id.
fn heirs() -> Vec<String> {
    ROSTER.lock().unwrap().iter().filter(|(by, m)| m.lead && !by.is_empty()).map(|(by, _)| by.clone()).collect()
}

/// This noobify, away from the room it hosted for longer than the relay waits, finds
/// it carried on with another host (`handed`), or ended since. Its own music plays on;
/// a party handed on is joined again, as a listener.
fn moved_on(room: Room, handed: bool) {
    note(if handed { "the party carried on with another host while this one was away" } else { "the party ended while this one was away" });
    let mut own = OWN.lock().unwrap();
    if own.as_ref().is_some_and(|(r, _)| *r == room) {
        *own = None;
    }
    drop(own);
    LISTENERS.store(0, Ordering::Relaxed);
    REQUESTS.lock().unwrap().retain(|r| r.discord);
    party_over();
    if handed {
        say("You were away a while, so the party carried on with another host. You're listening along now");
        follow(room);
    }
    crate::remote::repaint();
}

/// The listener's picture changed: the party sees the new one.
pub fn picture_changed() {
    if following().is_some() {
        SAY_HELLO.store(true, Ordering::Relaxed);
    } else if LISTENERS.load(Ordering::Relaxed) > 0 {
        OUTBOX.lock().unwrap().extend(faces_for(None, Some(HOST)));
    }
}

/// Whether a listener is to say hello to its host again (its picture changed).
static SAY_HELLO: AtomicBool = AtomicBool::new(false);

/// How many friends listen along with this noobify, as their host.
pub fn hosting() -> usize {
    if following().is_some() { 0 } else { LISTENERS.load(Ordering::Relaxed) }
}

// ---- Who is in the party ----
//
// No accounts: each member is who their own noobify says, its name and picture as set
// there. A listener says hello to the host once on coming in (and again when what they
// say of their playing changes); the host keeps the list, in the order they came, and
// tells the room it with each song (`now`'s "party"). The relay says who left. The
// pictures go once, apart from the songs (see `faces_for`). An older noobify on either
// side says nothing of this: the party is then only counted, as before.

/// Someone in a listening party.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Member {
    /// Who they are to the room: "host" for the host, else a hash of the id their
    /// noobify asks by (see `public_id`), which can't be used to speak as them.
    pub id: String,
    pub name: String,
    /// What they say of how the song plays for them ("Playing from SoundCloud"), or nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// Whether their noobify can carry the party on as its host (an older one can't).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lead: bool,
}

// What a member says of how the room's song plays for them, under their name.
pub const PLAYING: &str = "Playing";
pub const GETTING_READY: &str = "Getting the song ready";
/// (In these words since 0.4.5, which older noobifys say too.)
pub const STOOD_IN: &str = "Playing from SoundCloud";
pub const CANT: &str = "Can't play this one";

/// A member's state in a few more words, for when the pointer rests on them.
pub fn status_in_full(status: &str) -> Option<&'static str> {
    match status {
        PLAYING => Some("the song is playing for them, in time with the party"),
        GETTING_READY => Some("their noobify is getting the song ready: it plays for them in a moment"),
        STOOD_IN => Some("YouTube is limiting their PC for a while, so the song plays for them from SoundCloud"),
        CANT => Some("the song won't play on their PC (YouTube may be limiting it); they hear the next one"),
        _ => None,
    }
}

/// How a song plays on this PC, as a member says it: `ours` whether the song here is
/// the party's (it may not have started yet), `current` the one playing.
fn status_here(ours: bool, loading: bool, failed: bool, playing: bool, current: Option<&Track>) -> String {
    match current {
        _ if failed && ours => CANT.into(),
        _ if loading || !ours => GETTING_READY.into(),
        Some(t) if crate::youtube::stood_in(t) => STOOD_IN.into(),
        _ if playing => PLAYING.into(),
        // (Paused for everyone: nothing to say.)
        _ => String::new(),
    }
}

/// How the song plays here for the host, as its party is told.
fn own_status() -> String {
    let Some(player) = crate::remote::player() else { return String::new() };
    let s = player.state.lock().unwrap();
    let current = s.current().cloned();
    let (loading, failed, playing) = (s.loading, s.failed, s.playing);
    drop(s);
    if current.is_none() {
        return String::new();
    }
    status_here(true, loading, failed, playing, current.as_ref())
}

/// What this noobify, listening along, last said of its playing (see `status_of`).
static MY_STATUS: Mutex<String> = Mutex::new(String::new());

/// The party as this noobify knows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Party {
    pub host: Member,
    /// Everyone else, in the order they came.
    pub members: Vec<Member>,
    /// How many more are in it than are named (older noobifys, which say no hello).
    pub unnamed: usize,
    /// Whether everyone may skip, pause, jump and change the queue, or only the host.
    pub open: bool,
    /// This noobify's own id in it.
    pub me: String,
}

/// The host's own id in its party.
pub const HOST: &str = "host";

/// Who a listener is to the room, from the id it asks by (which only it and the relay
/// see): the same for everyone, and no use for asking as them.
fn public_id(by: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(format!("noobify member {by}").as_bytes());
    hash[..6].iter().map(|b| format!("{b:02x}")).collect()
}

/// The listener's name and picture, as their noobify has them (see `set_me`).
static ME: Mutex<String> = Mutex::new(String::new());

/// The name this noobify goes by in a party (the one its top-right corner shows). Its
/// picture is the profile's (see `profile::picture`).
pub fn set_me(name: &str) {
    let mut me = ME.lock().unwrap();
    if *me != name {
        *me = name.to_owned();
    }
}

fn my_name() -> String {
    let me = ME.lock().unwrap().clone();
    if me.trim().is_empty() { "A friend".to_owned() } else { me }
}

/// A name as a party shows it: one line, not too long.
fn clean_name(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(32).collect()
}

/// The host's list of who listens along, in the order they came, by the id each asks by.
static ROSTER: Mutex<Vec<(String, Member)>> = Mutex::new(Vec::new());

/// The party in the room this noobify follows, as its host last said (`None`: an older
/// host, which doesn't say).
static ROOM_PARTY: Mutex<Option<Party>> = Mutex::new(None);

/// The members' pictures (small JPEGs), by their id in the party.
static FACES: Mutex<Option<std::collections::HashMap<String, Arc<Vec<u8>>>>> = Mutex::new(None);

/// A member's picture, if they have one: this noobify's own for its own id.
pub fn face(id: &str) -> Option<Arc<Vec<u8>>> {
    let me = party().map(|p| p.me);
    if me.as_deref() == Some(id) {
        return crate::profile::picture();
    }
    FACES.lock().unwrap().as_ref()?.get(id).cloned()
}

fn keep_face(id: &str, pic: Option<Vec<u8>>) {
    let mut faces = FACES.lock().unwrap();
    let faces = faces.get_or_insert_with(Default::default);
    match pic {
        Some(p) => faces.insert(id.to_owned(), Arc::new(p)),
        None => faces.remove(id),
    };
}

/// Whether a party was started here though nobody is in it yet (see `start_party`).
static STARTED: AtomicBool = AtomicBool::new(false);

/// Starts a party: this noobify holds its room (while something plays) for friends to
/// join, though it isn't sharing on Discord.
pub fn start_party() {
    STARTED.store(true, Ordering::Relaxed);
    crate::remote::repaint();
}

/// Whether this noobify holds a room for a party it started, or one friends are in.
pub fn started() -> bool {
    following().is_none() && (STARTED.load(Ordering::Relaxed) || LISTENERS.load(Ordering::Relaxed) > 0)
}

/// The party this noobify is in: its own (hosting, or started), or the one it follows,
/// when that room's host says who is in it. `None` outside a party, and listening
/// along with an older host.
pub fn party() -> Option<Party> {
    if following().is_some() {
        // This noobify's own state as it is now, not as the host last passed it on.
        let mut party = ROOM_PARTY.lock().unwrap().clone()?;
        let mine = MY_STATUS.lock().unwrap().clone();
        let me = party.me.clone();
        party.members.iter_mut().filter(|m| m.id == me).for_each(|m| m.status = mine.clone());
        return Some(party);
    }
    if !started() {
        return None;
    }
    Some(own_party())
}

/// This noobify's party as its host.
fn own_party() -> Party {
    let members: Vec<Member> = ROSTER.lock().unwrap().iter().map(|(_, m)| m.clone()).collect();
    let unnamed = LISTENERS.load(Ordering::Relaxed).saturating_sub(members.len());
    Party { host: Member { id: HOST.into(), name: my_name(), status: own_status(), lead: true }, members, unnamed, open: crate::config::load().party_control, me: HOST.into() }
}

/// The party as the room is told it with each song.
fn party_shared() -> Value {
    let p = own_party();
    json!({"host": p.host, "members": p.members, "open": p.open})
}

/// The party as a listener reads it from its host's word (`None`: an older host).
fn party_heard(v: &Value, listeners: usize, me: &str) -> Option<Party> {
    let host = serde_json::from_value::<Member>(v["host"].clone()).ok()?;
    let mut members: Vec<Member> = v["members"].as_array()?.iter().filter_map(|m| serde_json::from_value(m.clone()).ok()).take(MOST_IN_A_PARTY).collect();
    for m in &mut members {
        (m.name, m.status) = (clean_name(&m.name), m.status.chars().take(60).collect());
    }
    let host = Member { id: HOST.into(), name: clean_name(&host.name), status: host.status.chars().take(60).collect(), lead: false };
    let unnamed = listeners.saturating_sub(members.len());
    Some(Party { host, members, unnamed, open: v["open"] == true, me: me.to_owned() })
}

/// Discord's parties, and the relay's rooms, hold ten: the host and nine.
pub const MOST_IN_A_PARTY: usize = 9;

/// A listener's hello, heard by the host: they are in the party (or say something new
/// of their playing). Whether they are new to it, and so to be handed the pictures; and
/// whether they sent a picture, for the room to see.
fn hello(ask: &Value) -> (bool, bool) {
    let Some(by) = ask["by"].as_str() else { return (false, false) };
    let name = clean_name(ask["name"].as_str().unwrap_or_default());
    let status: String = ask["st"].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(60).collect();
    let id = public_id(by);
    // (A picture of null: they took theirs away.)
    let pictured = ask.get("pic").is_some();
    if pictured {
        keep_face(&id, ask["pic"].as_str().and_then(unbase64).and_then(|b| crate::profile::shrunk(&b, 128)));
    }
    let mut roster = ROSTER.lock().unwrap();
    let member = Member { id: id.clone(), name: if name.is_empty() { "A friend".into() } else { name }, status, lead: ask["lead"] == true };
    let full = roster.len() >= MOST_IN_A_PARTY;
    // (Someone in a party this noobify took over, known so far by the id the room
    // knows them by: in their place, now by the id they ask by too.)
    let new = match roster.iter_mut().find(|(b, m)| b == by || (b.is_empty() && m.id == id)) {
        Some((b, m)) => {
            (*b, *m) = (by.to_owned(), member);
            false
        }
        None if !full => {
            roster.push((by.to_owned(), member));
            true
        }
        None => false,
    };
    drop(roster);
    crate::remote::repaint();
    (new, pictured)
}

/// Someone left the room (`by`, the id they asked by), or the relay says who is still
/// in it (`here`): the list keeps only them.
fn gone(left: Option<&str>, here: Option<&[Value]>) {
    let mut roster = ROSTER.lock().unwrap();
    // Those in a party taken over, known by the id the room knows them by: matched to
    // the ids they ask by, which the relay names.
    for by in here.into_iter().flatten().filter_map(|v| v.as_str()) {
        let id = public_id(by);
        if let Some((b, _)) = roster.iter_mut().find(|(b, m)| b.is_empty() && m.id == id) {
            *b = by.to_owned();
        }
    }
    let before = roster.len();
    roster.retain(|(by, _)| Some(by.as_str()) != left && here.is_none_or(|h| h.iter().any(|v| v.as_str() == Some(by))));
    if roster.len() != before {
        let ids: Vec<String> = roster.iter().map(|(_, m)| m.id.clone()).collect();
        drop(roster);
        if let Some(faces) = FACES.lock().unwrap().as_mut() {
            faces.retain(|id, _| ids.contains(id));
        }
        crate::remote::repaint();
    }
}

/// Whether the party is the demo's (see `demo_party`): nothing goes to the relay.
static DEMO: AtomicBool = AtomicBool::new(false);

/// `--demo --party`: a party hosted here to look at, with friends in it who aren't
/// really there: three who said who they are (two with pictures; one playing from
/// SoundCloud, one getting the song ready), one on an older noobify, someone knocking,
/// and songs in the queue (`coming`, by uri) added by them.
pub fn demo_party(coming: Vec<String>) {
    DEMO.store(true, Ordering::Relaxed);
    STARTED.store(true, Ordering::Relaxed);
    LISTENERS.store(4, Ordering::Relaxed);
    let picture = |a: [u8; 3], b: [u8; 3]| {
        let img = image::RgbImage::from_fn(64, 64, |x, y| {
            let t = (x + y) as f32 / 126.0;
            image::Rgb([0, 1, 2].map(|i| (a[i] as f32 * (1.0 - t) + b[i] as f32 * t) as u8))
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        crate::profile::shrunk(&png, 128)
    };
    let friends = [("demoana000001", "Ana", PLAYING, Some(([255, 120, 90], [120, 40, 200]))), ("demobo0000002", "Bo", STOOD_IN, Some(([40, 200, 160], [20, 60, 140]))), ("democy0000003", "Cy", GETTING_READY, None)];
    let mut roster = ROSTER.lock().unwrap();
    roster.clear();
    for (by, name, status, colours) in friends {
        let id = public_id(by);
        keep_face(&id, colours.and_then(|(a, b)| picture(a, b)));
        roster.push((by.to_owned(), Member { id, name: name.into(), status: status.into(), lead: true }));
    }
    for (uri, (by, ..)) in coming.iter().skip(1).step_by(2).zip(friends.iter().cycle()) {
        added(uri, &public_id(by));
    }
    drop(roster);
    asked_to_join(Request { id: "demo-knock".into(), name: "Dee".into(), discord: false });
}

/// The party is over for this host: nobody is in it, nothing was added by anyone.
fn party_over() {
    ROSTER.lock().unwrap().clear();
    ADDED.lock().unwrap().clear();
    *FACES.lock().unwrap() = None;
    STARTED.store(false, Ordering::Relaxed);
}

/// The pictures for the room, as messages to the relay, each within its 8 KB: every
/// member's (the host's own among them) to `to`, one just in; or else only the member
/// `only`'s, to everyone.
fn faces_for(to: Option<&str>, only: Option<&str>) -> Vec<Value> {
    let mut all: Vec<(String, Arc<Vec<u8>>)> = FACES.lock().unwrap().iter().flatten().map(|(id, p)| (id.clone(), p.clone())).collect();
    if let Some(mine) = crate::profile::picture() {
        all.push((HOST.into(), mine));
    }
    all.retain(|(id, _)| only.is_none_or(|o| o == id));
    if let Some(only) = only.filter(|_| all.is_empty()) {
        // No picture (any more): the first letter of their name again.
        return vec![json!({"faces": [{"id": only, "pic": null}]})];
    }
    let mut out = Vec::new();
    let mut batch: Vec<Value> = Vec::new();
    let mut size = 0;
    for (id, pic) in all {
        let text = base64(&pic);
        if size + text.len() > 6500 && !batch.is_empty() {
            out.push(std::mem::take(&mut batch));
            size = 0;
        }
        size += text.len() + 40;
        batch.push(json!({"id": id, "pic": text}));
    }
    if !batch.is_empty() {
        out.push(batch);
    }
    out.into_iter().map(|faces| if let Some(to) = to { json!({"faces": faces, "to": to}) } else { json!({"faces": faces}) }).collect()
}

/// Pictures from the host, kept for the party's list (only small ones that are pictures).
fn faces_heard(faces: &[Value]) {
    for f in faces.iter().take(MOST_IN_A_PARTY + 1) {
        let Some(id) = f["id"].as_str().filter(|id| id.len() <= 16) else { continue };
        let pic = f["pic"].as_str().and_then(unbase64).and_then(|b| crate::profile::shrunk(&b, 128));
        keep_face(id, pic);
    }
    crate::remote::repaint();
}

/// Who added each song to the host's queue that a member of the party added (a song
/// not here is the host's own), newest last: the songs' uris, as the queue knows its
/// songs by. A few hundred at most.
static ADDED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn added(uri: &str, by: &str) {
    let mut all = ADDED.lock().unwrap();
    all.retain(|(u, _)| u != uri);
    all.push((uri.to_owned(), by.to_owned()));
    let extra = all.len().saturating_sub(300);
    all.drain(..extra);
}

/// Who in the party added the song `uri` to its queue: a member's id, or the host's.
/// For the host's own queue; a listener's comes with the room's (`room_queue`).
pub fn added_by(uri: &str) -> String {
    ADDED.lock().unwrap().iter().rev().find(|(u, _)| u == uri).map_or_else(|| HOST.to_owned(), |(_, by)| by.clone())
}

/// Whether an ask is one that steers the party (rather than adding to it): only the
/// host's to make unless they let everyone.
fn steers(what: &str) -> bool {
    matches!(what, "play" | "pause" | "seek" | "next" | "prev" | "song" | "move" | "drop")
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes written as text, for a picture in a message (standard base64).
fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// The bytes `base64` wrote; `None` for anything else.
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    if text.len() > crate::profile::MOST_BYTES * 2 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut n, mut bits) = (0u32, 0);
    for c in text.bytes() {
        n = n << 6 | B64.iter().position(|b| *b == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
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
/// this noobify listen along, by the name it goes by, and follows the room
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
    // By the name their noobify goes by, as the party will show them.
    let name = my_name();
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
    // Who asked, as the party knows them: what they add is said to be theirs.
    let by = ask["by"].as_str().map(public_id);
    let what = ask["do"].as_str().unwrap_or("");
    // Unless the host lets everyone, only they steer the party: a listener's song to
    // play now joins the queue instead, as anyone's may; the rest isn't done.
    let open = crate::config::load().party_control;
    if steers(what) && !open {
        if what == "song"
            && let Some(t) = song(&ask["track"])
        {
            note("a listener's song joins the queue (only the host skips)");
            if let Some(by) = &by {
                added(&t.uri, by);
            }
            player.enqueue(t, false);
        } else {
            note(&format!("a listener's {what} isn't done: only the host steers this party"));
        }
        return;
    }
    let upcoming = |uri: &str, at: u64| {
        let s = player.state.lock().unwrap();
        s.upcoming().get(at as usize).copied().filter(|&i| s.queue.get(i).is_some_and(|t| t.uri == uri))
    };
    match what {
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
            if let Some(by) = &by {
                added(&t.uri, by);
            }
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
            if let Some(by) = &by {
                for t in &tracks {
                    added(&t.uri, by);
                }
            }
            // Play next puts a song ahead of what others added: that steers the party.
            if ask["next"] == true && open {
                for t in tracks.into_iter().rev() {
                    player.enqueue(t, true);
                }
            } else {
                player.enqueue_all(tracks);
            }
        }
        // A song in the queue taken out, or moved, as the listener saw it there: the
        // song at its place (`at`, among those to come) only if it is still that one.
        "drop" => {
            if let Some(i) = ask["uri"].as_str().zip(ask["at"].as_u64()).and_then(|(uri, at)| upcoming(uri, at)) {
                player.remove(i);
            }
        }
        "move" => {
            if let (Some(uri), Some(at), Some(to)) = (ask["uri"].as_str(), ask["at"].as_u64(), ask["to"].as_u64())
                && upcoming(uri, at).is_some()
            {
                player.move_upcoming(at as usize, to as usize);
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
    /// The song `uri` at place `at` among the room's songs to come: taken out, or moved to `to`.
    Drop(String, usize),
    Move(String, usize, usize),
}

/// Whether this listener may steer the party it is in: skip, pause, jump, change the
/// queue's order. Only its host may, unless they let everyone (an older host lets
/// everyone).
pub fn may_steer() -> bool {
    following().is_none() || ROOM_PARTY.lock().unwrap().as_ref().is_none_or(|p| p.open)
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
    // Only the host steers (unless they let everyone): a song to play now joins the
    // queue, as anyone's may; skipping, pausing and jumping are the host's.
    let what = match what {
        Ask::Song(t) if !may_steer() => {
            say("Added to the party's queue: only the host skips songs in this party");
            Ask::Queue(vec![t], false)
        }
        Ask::Queue(tracks, true) if !may_steer() => Ask::Queue(tracks, false),
        Ask::Toggle | Ask::Seek(_) | Ask::Next | Ask::Prev | Ask::Drop(..) | Ask::Move(..) if !may_steer() => {
            say("Only the host can skip, pause or change the queue in this party");
            return true;
        }
        what => what,
    };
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
        Ask::Drop(uri, at) => json!({"do": "drop", "uri": uri, "at": at}),
        Ask::Move(uri, at, to) => json!({"do": "move", "uri": uri, "at": at, "to": to}),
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
        *ROOM_PARTY.lock().unwrap() = None;
        *FACES.lock().unwrap() = None;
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
    /// The room's host went: the next message may be from another, on its own clock,
    /// and what was heard before it is forgotten then (not before, to have something
    /// to go by meanwhile).
    another: bool,
}

impl Clock {
    const KEPT: Duration = Duration::from_secs(180);

    /// A message sent at `sent` (the host's clock) heard at `here` (this one's).
    fn heard(&mut self, sent: i64, here: i64, now: Instant) {
        if std::mem::take(&mut self.another) {
            self.heard.clear();
        }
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
        // The host's name before it went, to say who carries the party on.
        let mut host_was: Option<String> = None;
        // The party's next songs, as last fetched ahead for (see `PlayerHandle::fetch_ahead`).
        let mut readied: Vec<String> = Vec::new();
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
            // Who this listener is, said to the host on each connection (the relay
            // knows a connection by its hello): with the picture the first time, and
            // again when it changes; what it says of its playing, whenever that changes.
            let mut told: Option<String> = None;
            let mut pictured = false;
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
                                clock.another = true;
                                if host_was.is_none() {
                                    host_was = ROOM_PARTY.lock().unwrap().as_ref().map(|p| p.host.name.clone());
                                }
                            }
                            // The host went, and the relay makes this noobify the room's
                            // host in its place: it carries the party on from here.
                            if let Some(key) = v["lead"]["key"].as_str().filter(|k| (16..=64).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
                                let _ = ws.close(None).await;
                                take_over(&f, key, along.as_ref());
                                return;
                            }
                            if v["ended"] == true {
                                say("Your friend ended the listening party");
                                leave();
                                return;
                            }
                            if let Some(faces) = v["faces"].as_array() {
                                faces_heard(faces);
                            }
                            if let Some(now) = v.get("now").filter(|n| n.is_object()) {
                                alone_since = None;
                                if let Some(sent) = now["at"].as_i64().filter(|_| !first) {
                                    clock.heard(sent, now_ms(), Instant::now());
                                }
                                first = false;
                                let Ok(track) = serde_json::from_value::<Track>(now["track"].clone()) else { continue };
                                // (An older host shares no queue: none is shown rather than an empty one.)
                                *ROOM_QUEUE.lock().unwrap() = Some(queue_heard(&now["next"])).filter(|_| now.get("next").is_some());
                                // (Nor who is in the party: only how many.)
                                let party = party_heard(&now["party"], f.listeners.load(Ordering::Relaxed), &public_id(&f.by));
                                // Another host now: who.
                                if let (Some(was), Some(p)) = (host_was.take(), party.as_ref())
                                    && p.host.name != was
                                {
                                    say(&format!("{} is the party's host now", p.host.name));
                                }
                                *ROOM_PARTY.lock().unwrap() = party;
                                let same = along.as_ref().is_some_and(|a| a.track.uri == track.uri);
                                // The party's next songs, got ready here before they are due (as
                                // the player does for its own queue when a song starts; this is
                                // for a change to them while one plays).
                                let next: Vec<String> = room_queue().unwrap_or_default().iter().take(2).map(|(t, _)| t.uri.clone()).collect();
                                if same && next != readied
                                    && let Some(player) = crate::remote::player()
                                {
                                    player.fetch_ahead();
                                }
                                readied = next;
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
                        // Said once the host is known to take asks (an older one has
                        // nothing to do with a hello). `lead`: this noobify could carry
                        // the party on as its host.
                        let status = along.as_ref().map(status_of).unwrap_or_default();
                        MY_STATUS.lock().unwrap().clone_from(&status);
                        let again = SAY_HELLO.swap(false, Ordering::Relaxed);
                        if f.ctl.load(Ordering::Relaxed) && (told.as_ref() != Some(&status) || again) {
                            let mut msg = json!({"do": "hello", "by": f.by, "name": my_name(), "lead": true, "seq": ASKED.fetch_add(1, Ordering::Relaxed)});
                            if !status.is_empty() {
                                msg["st"] = json!(status);
                            }
                            if !pictured || again {
                                msg["pic"] = json!(crate::profile::picture().map(|p| base64(&p)));
                            }
                            if ws.send(Message::text(json!({"ask": msg}).to_string())).await.is_err() {
                                break;
                            }
                            (told, pictured) = (Some(status), true);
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

/// What a listener says of how the room's song plays for them, for the party's list.
fn status_of(a: &Along) -> String {
    if a.cant {
        return CANT.into();
    }
    let Some(player) = crate::remote::player() else { return String::new() };
    let s = player.state.lock().unwrap();
    let current = s.current().cloned();
    let (loading, failed, playing) = (s.loading, s.failed, s.playing);
    drop(s);
    let ours = a.asked.is_some() && current.as_ref().is_some_and(|t| t.uri == a.track.uri);
    // (The room's song is over here, and the host's next on its way: nothing to say.)
    if a.asked.is_some() && current.is_none() {
        return String::new();
    }
    status_here(ours, loading, failed, playing && a.playing, current.as_ref())
}

/// The relay made this noobify the host of the room it listened along in (`key`, the
/// room's new key), its host having gone: it carries the party on from where the
/// music is (`along`, the room's song as played here), with the room's queue, which
/// this noobify was told, as its own, and everyone in it, in the order they came (as
/// the room's host said, the old host aside). It keeps the room, so everyone stays in
/// and the invites still work; the song playing here plays on.
fn take_over(f: &Follow, key: &str, along: Option<&Along>) {
    let me = public_id(&f.by);
    let party = ROOM_PARTY.lock().unwrap().take();
    let queue = ROOM_QUEUE.lock().unwrap().take().unwrap_or_default();
    // Not following any more (without `leave`'s forgetting the pictures).
    if FOLLOWING.lock().unwrap().take().is_some() {
        f.stop.store(true, Ordering::Relaxed);
    }
    *OWN.lock().unwrap() = Some((f.room.clone(), key.to_owned()));
    // Everyone else in it. Their ids they ask by aren't known yet: the relay names
    // them as this noobify comes in as host, and they are matched then (see `gone`).
    let members: Vec<(String, Member)> = party.map(|p| p.members).unwrap_or_default().into_iter().filter(|m| m.id != me).take(MOST_IN_A_PARTY).map(|m| (String::new(), m)).collect();
    *ROSTER.lock().unwrap() = members;
    // Who added each song to come; this noobify's own are the host's now.
    let mut added = ADDED.lock().unwrap();
    added.clear();
    for (t, by) in &queue {
        if by != HOST {
            added.push((t.uri.clone(), if *by == me { HOST.to_owned() } else { by.clone() }));
        }
    }
    drop(added);
    // The old host's picture and this one's as a member give way to this one's as the
    // host, which everyone is sent once in.
    if let Some(faces) = FACES.lock().unwrap().as_mut() {
        faces.remove(HOST);
        faces.remove(&me);
    }
    OUTBOX.lock().unwrap().extend(faces_for(None, Some(HOST)));
    LISTENERS.store(f.listeners.load(Ordering::Relaxed).saturating_sub(1), Ordering::Relaxed);
    STARTED.store(true, Ordering::Relaxed);
    *MY_STATUS.lock().unwrap() = String::new();
    if let Some(player) = crate::remote::player() {
        let song = along.map(|a| a.track.uri.clone());
        player.carry_on(song.as_deref(), queue.into_iter().map(|(t, _)| t).collect());
        // The song had run out here, waiting for the old host's next: this one plays it.
        let ended = player.state.lock().unwrap().ended;
        if ended {
            player.next();
        }
    }
    note("the host left: this noobify hosts the party now");
    say("The host left, so you're the party's host now: what you play, everyone hears");
    // Shared from now on, as a host's song is (and at once, to keep the room waiting
    // as little as can be).
    crate::discord::share(true);
    // (A test run has no Discord thread to share each second, as `--share` does itself.)
    if TESTING.load(Ordering::Relaxed) && crate::offscreen() {
        std::thread::spawn(|| {
            while started() {
                std::thread::sleep(Duration::from_secs(1));
                crate::discord::share(true);
            }
        });
    }
    crate::remote::repaint();
}

/// The room's queue as its host shares it, each song with who added it.
fn queue_heard(next: &Value) -> Vec<(Track, String)> {
    next.as_array().into_iter().flatten().filter_map(|v| Some((serde_json::from_value::<Track>(v.clone()).ok()?, v["by"].as_str().unwrap_or(HOST).chars().take(16).collect()))).collect()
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
        assert!(serde_json::to_string(&next).unwrap().len() <= 4000);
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
    fn a_picture_goes_as_text_and_comes_back_the_same() {
        for bytes in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0, 255, 128, 7, 9]] {
            let text = super::base64(bytes);
            assert_eq!(text.len() % 4, 0);
            assert_eq!(super::unbase64(&text).as_deref(), Some(bytes));
        }
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert!(super::unbase64("not base64!").is_none());
    }

    #[test]
    fn the_party_s_list_keeps_who_came_in_order_until_they_leave() {
        use serde_json::json;
        super::ROSTER.lock().unwrap().clear();
        let (a, b) = ("aaaaaa111111", "bbbbbb222222");
        assert_eq!(super::hello(&json!({"by": a, "name": "  Ana\n"})), (true, false));
        assert_eq!(super::hello(&json!({"by": b, "name": "Bo".repeat(40), "pic": "bm90IGEgcGljdHVyZQ=="})), (true, true));
        // Saying hello again changes what they say, not their place.
        assert_eq!(super::hello(&json!({"by": a, "name": "Ana", "st": "Can't play this one"})), (false, false));
        let list: Vec<super::Member> = super::ROSTER.lock().unwrap().iter().map(|(_, m)| m.clone()).collect();
        assert_eq!(list[0].name, "Ana");
        assert_eq!(list[0].status, "Can't play this one");
        assert_eq!(list[1].name.chars().count(), 32);
        // The room knows them by an id that isn't the one they ask by.
        assert_eq!(list[0].id, super::public_id(a));
        assert!(!list[0].id.contains(a));
        // What isn't a picture isn't kept as one.
        assert!(super::FACES.lock().unwrap().as_ref().is_none_or(|f| !f.contains_key(&list[1].id)));
        // (The pictures here, where nothing else changes them meanwhile.)
        let pic = std::sync::Arc::new(vec![7u8; 4000]);
        {
            let mut faces = super::FACES.lock().unwrap();
            let faces = faces.get_or_insert_with(Default::default);
            for id in ["p1", "p2", "p3"] {
                faces.insert(id.into(), pic.clone());
            }
        }
        let out = super::faces_for(Some("someone"), None);
        assert!(out.len() >= 2);
        for m in &out {
            assert!(m.to_string().len() < 8 * 1024);
            assert_eq!(m["to"], "someone");
        }
        let one = super::faces_for(None, Some("p2"));
        assert_eq!(one.len(), 1);
        assert!(one[0].get("to").is_none());
        assert_eq!(one[0]["faces"][0]["id"], "p2");
        // Someone without a picture: said so, for the room to forget the old one.
        assert!(super::faces_for(None, Some("nobody"))[0]["faces"][0]["pic"].is_null());
        // Only steering waits on the host's word; adding never does.
        assert!(super::steers("next") && super::steers("drop") && !super::steers("queue") && !super::steers("hello"));
        super::gone(Some(a), None);
        assert_eq!(super::ROSTER.lock().unwrap().len(), 1);
        super::gone(None, Some(&[]));
        assert!(super::ROSTER.lock().unwrap().is_empty());

        // Next in line: only those whose noobify can carry a party on, in the order they came.
        let (c, old) = ("cccccc333333", "oldold444444");
        super::hello(&json!({"by": a, "name": "Ana", "lead": true}));
        super::hello(&json!({"by": old, "name": "Old"}));
        super::hello(&json!({"by": c, "name": "Cy", "lead": true}));
        assert_eq!(super::heirs(), [a, c]);
        assert_eq!(super::heir().unwrap().name, "Ana");

        // A party taken over: everyone in it, known first by the room's ids alone, as
        // the old host listed them (see `take_over`).
        let listed: Vec<super::Member> = super::ROSTER.lock().unwrap().iter().map(|(_, m)| m.clone()).collect();
        *super::ROSTER.lock().unwrap() = listed.into_iter().map(|m| (String::new(), m)).collect();
        // Nobody to hand on to until the relay says who is who.
        assert!(super::heirs().is_empty());
        // It names those still here: they are matched, in their places, and the one gone
        // is left out.
        super::gone(None, Some(&[json!(c), json!(old)]));
        let roster = super::ROSTER.lock().unwrap().clone();
        assert_eq!(roster.iter().map(|(b, m)| (b.as_str(), m.name.as_str())).collect::<Vec<_>>(), [(old, "Old"), (c, "Cy")]);
        assert_eq!(super::heirs(), [c]);
        // A hello from one matched keeps their place; someone new comes after.
        assert_eq!(super::hello(&json!({"by": c, "name": "Cy", "lead": true, "st": super::PLAYING})), (false, false));
        assert_eq!(super::hello(&json!({"by": a, "name": "Ana", "lead": true})), (true, false));
        let names: Vec<String> = super::ROSTER.lock().unwrap().iter().map(|(_, m)| m.name.clone()).collect();
        assert_eq!(names, ["Old", "Cy", "Ana"]);
        super::ROSTER.lock().unwrap().clear();
    }

    #[test]
    fn each_member_says_how_the_song_plays_for_them() {
        use super::*;
        let t = Track { uri: "youtube:dQw4w9WgXcQ".into(), ..Default::default() };
        assert_eq!(status_here(true, false, false, true, Some(&t)), PLAYING);
        assert_eq!(status_here(true, true, false, false, Some(&t)), GETTING_READY);
        // The room's song not started here yet.
        assert_eq!(status_here(false, false, false, true, Some(&t)), GETTING_READY);
        assert_eq!(status_here(true, false, true, false, Some(&t)), CANT);
        // Paused for everyone: nothing.
        assert_eq!(status_here(true, false, false, false, Some(&t)), "");
        for s in [PLAYING, GETTING_READY, STOOD_IN, CANT] {
            assert!(status_in_full(s).is_some());
            assert!(s.chars().count() <= 30, "kept short: {s}");
        }
        // The host says its own, which its listeners read.
        let said = serde_json::json!({"host": {"id": "host", "name": "Kim", "status": STOOD_IN, "lead": true}, "members": [{"id": "abc", "name": "Ana", "status": GETTING_READY, "lead": true}], "open": true});
        let p = party_heard(&said, 1, "abc").unwrap();
        assert_eq!((p.host.status.as_str(), p.members[0].status.as_str()), (STOOD_IN, GETTING_READY));
        assert!(p.members[0].lead);
    }

    #[test]
    fn a_new_host_s_clock_replaces_the_old_one_s() {
        use std::time::{Duration, Instant};
        let mut clock = super::Clock::default();
        let t = Instant::now();
        clock.heard(1_000_000, 1_040_000, t);
        assert_eq!(clock.ahead(), -40_000);
        // The host went: the old reckoning holds until the next one says what its clock is.
        clock.another = true;
        assert_eq!(clock.ahead(), -40_000);
        clock.heard(2_000_000, 2_000_100, t + Duration::from_secs(5));
        assert_eq!(clock.ahead(), -100);
    }

    #[test]
    fn a_listener_reads_the_party_from_its_host_or_only_counts_it() {
        use serde_json::json;
        // An older host says nothing of who is in its party.
        assert!(super::party_heard(&serde_json::Value::Null, 3, "me").is_none());
        let said = json!({"host": {"id": "host", "name": "Kim"}, "members": [{"id": "abc", "name": "Ana", "status": "Playing from SoundCloud"}], "open": false});
        let p = super::party_heard(&said, 3, "abc").unwrap();
        assert_eq!(p.host.name, "Kim");
        assert_eq!(p.members.len(), 1);
        // Two older listeners, who say no hello, are counted.
        assert_eq!(p.unnamed, 2);
        assert!(!p.open);
        // Each song in the room's queue says who added it; an older host's, nobody (the host).
        let q = super::queue_heard(&json!([{"uri": "youtube:a", "name": "A", "by": "abc"}, {"uri": "youtube:b", "name": "B"}]));
        assert_eq!((q[0].1.as_str(), q[1].1.as_str()), ("abc", super::HOST));
    }

    #[test]
    fn a_room_has_one_party_that_does_not_give_the_room_away() {
        let room = "Rm0123456789abcdefghij";
        assert_eq!(super::party_id(room), super::party_id(room));
        assert_ne!(super::party_id(room), super::party_id("Rm0123456789abcdefghiX"));
        assert!(!super::party_id(room).contains(room));
    }
}
