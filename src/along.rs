//! Listening along with a friend on Discord, for real: their noobify keeps sending
//! what it plays to a small relay (relay/ in this repository, on Cloudflare), into a
//! room only those they share it with know of, and each friend who clicks Join on
//! Discord follows it there, song after song, through pauses and jumps, until they
//! play something themselves or leave.
//!
//! Listening along is opt-in on both sides: a friend comes in by knocking (the song's
//! title on the host's Discord status, or an invite link, leads to a page whose "Ask to
//! listen along" button, the friend's own say, has their noobify knock, see `knock`),
//! by the name their noobify goes by, and the host lets them in or not. A name
//! is only what a knock says, and the host is shown it as that. A room has a public
//! door (its name on the relay, in that link); a knock let in is handed a token of its
//! own, which the host can take back, putting them out (see `remove`). (An older host's
//! room has a token of the room's too, which its Discord Join secrets carried.) Its host
//! holds a key besides, so only they say what plays; a friend who presses play,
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
//! the same room, so invites still work. A host that only dropped takes its room back
//! when it returns, and the one standing in listens along again (`Moved::Back`); only
//! Leave gives it away. Only "End party" ends it for everyone.
//!
//! A room is over the moment its party is: ended, or left by the last one in it (Leave,
//! or noobify closed, which says goodbye to the room on its way out: see `closing`).
//! Only a connection that drops is waited for by the relay, a minute or so, when there
//! is nobody else in the room. See relay/src/index.js.

use crate::Locked;
use crate::api::Track;
use crate::link::SongId;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

/// Where the relay runs: under noobify's own name, whose site hands the relay's paths
/// (its pages and rooms, a room's WebSocket too) to the relay worker (site/src/index.js).
/// Rooms are kept by their door alone, whatever name a connection came by, so a noobify
/// that still asks the relay's workers.dev name meets this one in the same room.
/// `NOOBIFY_RELAY` in the environment points a build at another (a local `wrangler dev`,
/// for testing).
const RELAY: &str = "https://noobify.xyz";

fn relay() -> String {
    site().replacen("http", "ws", 1)
}

/// The relay's web address, which also serves the "Play on noobify" page.
pub fn site() -> String {
    crate::args::var("NOOBIFY_RELAY").unwrap_or_else(|| RELAY.to_owned()).trim_end_matches('/').to_owned()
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

/// The party's own name, where the Discord status says it in place of "a listening
/// party" ("In Friday mix (3/10)"), the party's view heads it, and its recap is called:
/// as its host named it (see `set_party_title`), heard from the host listening along.
/// `None` for a party with no name (and outside one).
pub fn room_name() -> Option<String> {
    party().and_then(|p| p.title)
}

/// The most a party's name holds, in characters (the relay holds it to the same: see
/// relay/src/index.js).
pub const MOST_TITLE: usize = 48;

/// A party's name as it may be: one line, trimmed, `MOST_TITLE` characters at most,
/// with nothing invisible or out of place in it (see `clean`); `None` when nothing is
/// left of it (a blank name is "Listening party").
pub fn clean_title(s: &str) -> Option<String> {
    let title = clean(s, MOST_TITLE);
    (!title.is_empty()).then_some(title)
}

/// The name this noobify's own party goes by, as its host gave it, cleaned; empty for
/// none. Gone with the party (see `party_over`).
static TITLE: Mutex<String> = Mutex::new(String::new());

/// The name of this noobify's own party (`None`: it has none).
pub fn party_title() -> Option<String> {
    clean_title(&TITLE.lock().unwrap())
}

/// Names this noobify's own party (blank: no name). The room hears it with the next
/// song it is told of, and the relay at once (see `Hosting::run`), for the party's page.
pub fn set_party_title(title: &str) {
    let title = clean_title(title).unwrap_or_default();
    let mut was = TITLE.lock().unwrap();
    if *was != title {
        *was = title;
        drop(was);
        crate::remote::repaint();
    }
}

/// What listening along does, for the log; and on the console of a test run that
/// follows a room from the command line (`from_args`).
fn note(what: &str) {
    log::info!("along: {what}");
    if TESTING.load(Ordering::Relaxed) {
        eprintln!("along: {what}");
    }
    #[cfg(feature = "e2e")]
    crate::e2e::said(&format!("along: {what}"));
}

static TESTING: AtomicBool = AtomicBool::new(false);

/// `--offscreen --along <room>`: a test run follows that room as if a friend's Join
/// had been clicked on Discord (relay/test-host.mjs plays the friend).
/// `--offscreen --share <video id>`: it plays that video and shares it as if Discord
/// showed it, printing its room for relay/test-listen.mjs to follow.
pub fn from_args() {
    rejoin_go();
    if let Some(id) = crate::args::all().skip_while(|a| a != "--share").nth(1).filter(|_| crate::offscreen()) {
        TESTING.store(true, Ordering::Relaxed);
        crate::pool::spawn(move || {
            let player = loop {
                match crate::remote::player() {
                    Some(p) => break p,
                    None => std::thread::sleep(Duration::from_millis(200)),
                }
            };
            let r = own_room().0;
            note(&format!("room {} {}", r.door, r.token));
            // (Held as a party started here is: the test run's settings don't show
            // anything on Discord.)
            start_party();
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
            }
        });
        return;
    }
    // `--along <door> [<token>]`.
    let mut args = crate::args::all().skip_while(|a| a != "--along").skip(1);
    let Some(door) = args.next().filter(|_| crate::offscreen()) else { return };
    let token = args.next().filter(|t| !t.starts_with("--")).unwrap_or_default();
    TESTING.store(true, Ordering::Relaxed);
    crate::pool::spawn(move || {
        while crate::remote::player().is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
        follow(Room { door, token });
    });
}

/// Says something to the listener where the player says it couldn't play.
fn say(msg: &str) {
    if let Some(player) = crate::remote::player() {
        player.state.locked().error = Some(msg.to_owned());
    }
}

/// Takes back what `say` said, if the player still says it.
fn unsay(msg: &str) {
    if let Some(player) = crate::remote::player() {
        let mut s = player.state.locked();
        if s.error.as_deref() == Some(msg) {
            s.error = None;
        }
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
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The host's next songs, as the room last said (`None`: not listening along). Each
/// only as much as a row shows of it.
static ROOM_QUEUE: Mutex<Option<Vec<(Track, String)>>> = Mutex::new(None);

/// What plays next in the room this noobify listens along in, by its host's queue:
/// each song with who in the party added it (see `added_by`).
pub fn room_queue() -> Option<Vec<(Track, String)>> {
    ROOM_QUEUE.lock().unwrap().clone()
}

/// The songs coming up, shared with the room as small as a queue's row needs them (as
/// many as fit one message with the rest of it are sent: see `fit_now`).
fn next_shared(next: &[Track]) -> Vec<Value> {
    next.iter().take(15).map(|t| {
        let t = shareable(t);
        json!({"uri": t.uri, "name": t.name, "artists": t.artists, "art": t.art, "duration_ms": t.duration_ms, "by": added_by(&t.uri)})
    }).collect()
}

/// A song as the room may see it. One only this PC has (a file of the host's own) goes
/// by its title, artist and length alone: its file's place (the host's user name in
/// it) never leaves here, nor its cover, which is a file here too. The file itself is
/// never sent anywhere; listeners are told only this host can hear it.
/// (A song this noobify plays as the same song as one of someone's own files, found
/// here, goes by that file's name in the party: see `look_for`.)
fn shareable(t: &Track) -> Track {
    if let Some(stands) = standing_for(&t.uri) {
        return stands;
    }
    if crate::link::playable(&t.uri) || is_private(&t.uri) {
        return t.clone();
    }
    let known = |art: &Option<String>| art.clone().filter(|a| cover_from_known_place(a));
    let shared = Track { uri: format!("{PRIVATE}{}", private_id(&t.uri)), name: t.name.clone(), artists: t.artists.clone(), album: t.album.clone(), art: known(&t.art), art_big: known(&t.art_big), duration_ms: t.duration_ms, ..Default::default() };
    // Here, that name is this very file.
    keep_found(&shared, Some(t.clone()));
    shared
}

/// How a song of someone's own files is named to the room (see `shareable`).
pub const PRIVATE: &str = "private:";

/// Whether this is a song of someone's own files as the room names it: `PRIVATE` and
/// its id (see `private_id`), nothing else.
pub fn is_private(uri: &str) -> bool {
    matches!(SongId::of(uri), Some(SongId::Private(_)))
}

/// The name the room knows the song playing here by (`uri`, as the player has it): its
/// own, or for a file of this PC's, or a song found here for someone's file, that file's
/// (see `shareable`).
fn shared_uri(uri: &str) -> String {
    if let Some(stands) = standing_for(uri) {
        return stands.uri;
    }
    if crate::link::playable(uri) || is_private(uri) || uri.is_empty() {
        return uri.to_owned();
    }
    format!("{PRIVATE}{}", private_id(uri))
}

// ---- Songs of someone's own files, in a party ----
//
// A file of anyone's own in a party (the host's, or a member's who picked it) goes by
// its title, artist and length alone (see `shareable`): never the file, nor where it
// is. Everyone else plays their own copy of the same song: a file of theirs that is
// that very song (the same title and lead artist, and as long within a few seconds),
// or else the record the catalogue knows by them, which plays the way any record does
// (from the bank, Spotify, SoundCloud or YouTube, with the stand-ins while YouTube
// limits this PC). Found nowhere, it isn't heard here: the party plays on, in time,
// and the next song is heard as ever. The player looks for it as it starts the song
// (see `PlayerHandle`'s `load`), and plays what it found in its place.

/// What was found here for each song of someone's own files, the newest last: the song
/// as the room names it, and what plays for it here (`None`: nothing), and when a
/// "nothing" was found (looked for again after a while: the catalogue may have been
/// out of reach).
static FOUND: Mutex<Vec<(Track, Option<Track>, Instant)>> = Mutex::new(Vec::new());

/// How long a song found nowhere is taken to be nowhere before it is looked for again.
const NOT_FOUND_FOR: Duration = Duration::from_secs(120);

fn keep_found(shared: &Track, here: Option<Track>) {
    let mut found = FOUND.lock().unwrap();
    if found.iter().any(|(s, h, _)| s.uri == shared.uri && h.as_ref().map(|h| &h.uri) == here.as_ref().map(|h| &h.uri)) {
        return;
    }
    found.retain(|(s, ..)| s.uri != shared.uri);
    found.push((shared.clone(), here, Instant::now()));
    let extra = found.len().saturating_sub(300);
    found.drain(..extra);
}

/// The song of someone's own files that the song `uri` here plays for, if it does.
fn standing_for(uri: &str) -> Option<Track> {
    FOUND.lock().unwrap().iter().rev().find(|(_, h, _)| h.as_ref().is_some_and(|h| h.uri == uri)).map(|(s, ..)| s.clone())
}

/// What plays here for a song of someone's own files, if it was looked for yet (and
/// not too long ago, when it was found nowhere): `Some(None)` for nothing.
pub fn found(t: &Track) -> Option<Option<Track>> {
    FOUND.lock().unwrap().iter().rev().find(|(s, ..)| s.uri == t.uri).filter(|(_, h, at)| h.is_some() || at.elapsed() < NOT_FOUND_FOR).map(|(_, h, _)| h.clone())
}

/// Looks for what plays here for a song of someone's own files (see above), and keeps
/// what it found. Blocks (it may ask the catalogue): not on the window's thread.
pub fn look_for(t: &Track) -> Option<Track> {
    if let Some(found) = found(t) {
        return found;
    }
    let here = find_here(t, &crate::local::all(), |uri| !crate::local::missing(uri));
    note(&match &here {
        Some(h) if crate::local::is_local(&h.uri) => format!("{} plays here from a file of this PC's", t.name),
        Some(h) => format!("{} plays here as {}", t.name, h.uri),
        None => format!("{} isn't anywhere here", t.name),
    });
    keep_found(t, here.clone());
    here
}

/// `look_for`'s finding, among the files of this PC's (`files`): the very file (this
/// noobify's own song), else a file that is the same song and still `there`, else the
/// catalogue's record.
fn find_here(t: &Track, files: &[Track], there: impl Fn(&str) -> bool) -> Option<Track> {
    if !is_private(&t.uri) {
        return None;
    }
    if let Some(mine) = files.iter().find(|f| crate::local::is_local(&f.uri) && format!("{PRIVATE}{}", private_id(&f.uri)) == t.uri) {
        return Some(mine.clone());
    }
    if let Some(copy) = files.iter().find(|f| very_song(t, f) && there(&f.uri)) {
        return Some(copy.clone());
    }
    // (A test of the party asks no catalogue: it says which records there are.)
    #[cfg(feature = "e2e")]
    return crate::e2e::releases().into_iter().find(|r| very_song(t, r));
    #[cfg(not(feature = "e2e"))]
    crate::catalog::find(&t.artists, &t.name).filter(|r| very_song(t, r))
}

/// Whether `c` is the very song `want` is, strictly: the same title (case, marks and
/// what is in brackets aside, but never another take of it: a remix, a live one), by
/// the same lead artist, and as long within 3 s (both lengths known).
pub fn very_song(want: &Track, c: &Track) -> bool {
    let (a, b) = (crate::lyrics::norm(&want.name), crate::lyrics::norm(&c.name));
    want.duration_ms > 0
        && c.duration_ms > 0
        && want.duration_ms.abs_diff(c.duration_ms) <= 3000
        && !a.is_empty()
        && a == b
        && !crate::standin::another_take(&want.name, &c.name)
        && crate::catalog::one_artist(&crate::catalog::by(want), &crate::catalog::by(c))
}

/// The name the room knows a file of this PC's by: the same for the same file, and
/// nothing anyone could work back to its place. A hash of the place alone could be:
/// whoever guesses a place (a user name, a usual folder, a file name the song's title
/// gives away) hashes it and compares. So it is keyed with this install's own secret,
/// random, kept beside its settings and never sent anywhere.
fn private_id(uri: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::new().chain_update(salt()).chain_update(b"noobify private file ").chain_update(uri.as_bytes()).finalize();
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// This install's secret for `private_id`: made once, from the system's own random
/// numbers. (A test run's is its own, and kept nowhere.)
fn salt() -> &'static [u8; 32] {
    static SALT: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    SALT.get_or_init(|| {
        let path = crate::config::dir().join("party-salt");
        if !cfg!(test)
            && let Some(kept) = std::fs::read(&path).ok().and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok())
        {
            return kept;
        }
        let mut made = [0u8; 32];
        getrandom::getrandom(&mut made).expect("the system's random numbers");
        if !cfg!(test) {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let _ = crate::config::save(path, &made);
        }
        made
    })
}

/// Tells the room what this noobify plays (`None`: nothing shared): the song, where in
/// it, and whether it plays. Called each second; only a change is sent on. The
/// connection to the relay is held while something is shared, or a party is on (see
/// `holds_room`).
/// A song held at its start for the party (`cue` is `Some`, see `Cue`) is said as not
/// playing yet, with `cue` (everyone gets it ready, and holds it), until its start is
/// named, from when it is said to play from then.
fn share(now: Option<(&Track, u32, bool)>, next: &[Track], cue: Option<Option<i64>>) {
    share_at(now_ms(), now, next, cue)
}

/// `share` with the moment (`at`, ms since 1970 on this clock) given, so a test can say
/// what time it is instead of waiting for it.
fn share_at(at: i64, now: Option<(&Track, u32, bool)>, next: &[Track], cue: Option<Option<i64>>) {
    if following().is_some() {
        return; // the room is someone else's
    }
    let mut shared = SHARED.lock().unwrap();
    let said = now.map(|(track, pos, playing)| {
        let track = shareable(track);
        let playing = cue.map_or(playing, |start| start.is_some());
        let mut start = at - pos as i64;
        if let Some(was) = shared.as_ref().filter(|was| was["track"]["uri"] == track.uri.as_str() && was["playing"] == playing) {
            let before = was["start"].as_i64().unwrap_or(0);
            // Paused, the start holds still; playing, it stays put but for a jump.
            if !playing || (start - before).abs() < 1500 {
                start = before;
            }
        }
        if let Some(Some(at)) = cue {
            start = at;
        }
        // A song blended into from the one before: begun where the hand-over the room
        // was told of began it (see `handed_over`), but for a jump since.
        if cue.is_none()
            && let Some((_, began)) = BLENDED.lock().unwrap().as_ref().filter(|(uri, began)| *uri == track.uri && (start - began).abs() < 1500)
        {
            start = *began;
        }
        // `ctl`: this host carries out what its listeners ask (older ones don't).
        // `next`: the host's queue, which its listeners see as the room's.
        // `party`: who is in it, and whether everyone steers it (see `Party`).
        // `list`: who played the list the party plays from, and by which ask (see `LIST`).
        let list = LIST.lock().unwrap().clone();
        // `by`: who in the party picked the song (see `added_by`).
        let mut now = json!({"track": track, "start": start, "playing": playing, "ctl": true, "next": next_shared(next), "party": party_shared(), "list": {"by": list.0, "n": list.1}, "by": added_by(&track.uri)});
        if cue == Some(None) {
            now["cue"] = json!(true);
        }
        // `mix`: how the song playing hands over to the next, once planned (see
        // `PartyMixCue`); never while paused or held.
        if playing
            && cue.is_none()
            && let Some(mix) = mix_shared(&track.uri, at)
        {
            now["mix"] = mix;
        }
        now
    });
    if *shared != said {
        *shared = said;
    }
    drop(shared);
    if holds_room() {
        keep_hosting();
    }
}

/// Whether this noobify holds its room as its host: while it shares something, while
/// its Discord status offers the room's door, and for as long as a party is on, music
/// or none (its host is in it, and a room is over only once the last one in it leaves:
/// see relay/src/index.js).
fn holds_room() -> bool {
    SHARED.lock().unwrap().is_some() || OFFERED.load(Ordering::Relaxed) || started()
}

/// Whether Discord may show the room's door just now: a song is on here (loading too:
/// under a YouTube limit a song can take a minute to come), and the status is on. The
/// door is held from then, not once the song plays: a friend knocking at it meanwhile
/// would otherwise find no room there.
static OFFERED: AtomicBool = AtomicBool::new(false);

/// Hands the song playing here to the room (see `share`), with every detail of it: its
/// cover as well, which a friend's noobify would otherwise have to look up. While
/// Discord shows it (paused songs too, so friends pause with them), and in a party
/// started here, whether Discord shows the song or not. Read from the player itself,
/// each second (see `start`) and by the room's own thread (see `host`), never by way of
/// Discord: one that stops answering held up every change the party heard.
pub fn share_playing() {
    start_when_ready();
    let Some(player) = crate::remote::player() else { return };
    // Discord's status only while Discord is there to show it: with it closed, nothing
    // goes to the room unless a party is on.
    let discord = discord_shows(crate::config::load().discord, crate::discord::LINKED.load(Ordering::Relaxed));
    // (Asked before the player's state is locked, which is never locked around it.)
    let (party, hosting) = (started(), following().is_none());
    if share_from(&player.state, party, discord, hosting, &share) {
        player.end_bridge();
    }
}

/// What `share_from` hands the room: the song, where it is and whether it plays; the
/// songs to come; and the start it is held for (see `share`).
type Hand<'a> = &'a dyn Fn(Option<(&Track, u32, bool)>, &[Track], Option<Option<i64>>);

/// `share_playing`, of the player whose state is `state`: `party`, one was started
/// here; `discord`, Discord shows the song; `hosting`, this noobify follows no one.
///
/// A song of this PC's playing while the queue waits for its services (see
/// `player::State::bridging`) is never the queue's, and is never handed to the room:
/// nothing is shared while it plays, the room keeping what it had, with a party on or
/// with Discord's status alone. Whether a party is on while one plays (it began
/// meanwhile): true, and the player is to end it (`PlayerHandle::end_bridge`), as
/// everyone in a party hears the host's queue. (`hand`: `share`, or a test's own.)
pub(crate) fn share_from(state: &Mutex<crate::player::State>, party: bool, discord: bool, hosting: bool, hand: Hand) -> bool {
    let on = party || discord;
    let s = state.locked();
    if s.bridging() {
        drop(s);
        // (Discord's status alone: it shows no song for as long as this lasts, not the
        // one before, still, and never the song of this PC's.)
        if discord && !party && hosting {
            hand(None, &[], None);
        }
        if on && hosting && holds_room() {
            keep_hosting();
        }
        return party && hosting;
    }
    // The song held for the party to start together, while it is (see `Cue`).
    let cue = {
        let mut cue = CUE.lock().unwrap();
        if cue.as_ref().is_some_and(|c| !s.loading || s.current().is_none_or(|t| t.uri != c.uri)) {
            *cue = None;
        }
        cue.as_ref().map(|c| c.start)
    };
    OFFERED.store(discord && hosting && s.current().is_some(), Ordering::Relaxed);
    // Any other song on its way isn't shared until it plays: where it is isn't known
    // yet, and the room keeps the last song meanwhile. (Its place is read with it,
    // under one lock, so it is always this song's.) The room is held meanwhile all the
    // same, for whoever is offered its door.
    if on && s.loading && cue.is_none() {
        drop(s);
        if hosting && holds_room() {
            keep_hosting();
        }
        return false;
    }
    let track = s.current().filter(|_| on).cloned();
    let (pos, playing) = (s.position_ms(), s.playing);
    let next = if on { s.coming(15) } else { Vec::new() };
    drop(s);
    hand(track.as_ref().map(|t| (t, pos, playing)), &next, cue);
    false
}

/// Whether the song here goes to the room for Discord's status: the status is on in
/// Settings (`setting`) and Discord is running (`running`). Either alone sends nothing.
fn discord_shows(setting: bool, running: bool) -> bool {
    setting && running
}

// ---- Starting a song together ----
//
// A new song in a party starts for everyone in it at once, after the same wait. The
// host's player gets it ready and holds it at its start (see `hold_start`), and the
// room is told of it at once, as not playing yet (`cue`): every listener gets it ready
// too, at the same time, and holds it. Each says when theirs is ready (its hello's
// `ready`), and once all have (or `CUE_MOST` has gone by: one that is slow, or can't
// play it, isn't waited for longer), the host names the moment it starts, `START_LEAD`
// ahead, for the word to reach everyone; each player lets it go then. A listener who
// asked for the song has it at once, before the host's word (see `Listening::cue_mine`).
// An older noobify in the party isn't waited for: it plays the song once it has it,
// from where the host is.

/// The longest the party waits for everyone to have a new song ready.
const CUE_MOST: Duration = Duration::from_secs(4);
/// How far ahead the host names a song's start: time for the word to reach everyone.
const START_LEAD: i64 = 350;

/// A song the host holds at its start for its party to start together.
struct Cue {
    /// The song as the player has it, and as the room names it (see `shared_uri`).
    uri: String,
    shared: String,
    began: Instant,
    /// When it starts (ms since 1970, on the host's clock), once that is named.
    start: Option<i64>,
}

static CUE: Mutex<Option<Cue>> = Mutex::new(None);

/// The song this player holds at its start for the party, and whether it is ready
/// there (`primed`). Never locked with the player's state but inside it.
static HOLDING: Mutex<String> = Mutex::new(String::new());
static PRIMED: Mutex<String> = Mutex::new(String::new());

/// Listening along: the room's song about to be played here, to be held at its start.
static HOLD_NEXT: Mutex<String> = Mutex::new(String::new());

/// The host's listeners that start songs together with it (an older noobify doesn't),
/// by the id they ask by, each with the song it said it has ready.
static SYNCED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Wakes the thread holding the room, or following one, for a song held or ready.
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Asked by the player as it starts a song: whether to get it ready and hold it at its
/// start (see `primed`), for its party to start it together. A host holds a new song
/// while any of its listeners can start songs with it; a listener, the room's song it
/// was told to (see `carry_out`).
pub fn hold_start(uri: &str) -> bool {
    let shared = shared_uri(uri);
    let hold = if following().is_some() {
        let mut next = HOLD_NEXT.lock().unwrap();
        let hold = !next.is_empty() && (*next == uri || *next == shared);
        if hold {
            next.clear();
        }
        hold
    } else {
        let synced = {
            let (roster, synced) = roster_and_synced();
            roster.iter().any(|(by, _)| synced.iter().any(|(b, _)| b == by))
        };
        // (Not the song the room has already: that one starting over.)
        let again = SHARED.lock().unwrap().as_ref().is_some_and(|s| s["track"]["uri"] == shared.as_str());
        // (A file of this PC's too: everyone else plays their own copy of its song.)
        let hold = synced && !again && !DEMO.load(Ordering::Relaxed) && HOST_IN.load(Ordering::Relaxed) && (crate::link::playable(uri) || crate::local::is_local(uri));
        *CUE.lock().unwrap() = hold.then(|| Cue { uri: uri.to_owned(), shared, began: Instant::now(), start: None });
        // (Started as songs are, not blended into: placed by where it is.)
        let mut handed = BLENDED.lock().unwrap();
        if handed.as_ref().is_some_and(|(was, _)| *was == shared_uri(uri)) {
            *handed = None;
        }
        drop(handed);
        hold
    };
    *HOLDING.lock().unwrap() = if hold { uri.to_owned() } else { String::new() };
    PRIMED.lock().unwrap().clear();
    WAKE.notify_one();
    hold
}

/// Told by the player (inside its state's lock) that a song stands ready at its start:
/// whether it is one held for the party (see `hold_start`), which then waits there.
pub fn primed(uri: &str) -> bool {
    let held = *HOLDING.lock().unwrap() == uri;
    if held {
        *PRIMED.lock().unwrap() = uri.to_owned();
        WAKE.notify_one();
    }
    held
}

/// Whether `held`, the song held here (as the player has it), is the song `uri`, as the
/// player or the room names it (see `shared_uri`).
fn held_is(held: &str, uri: &str) -> bool {
    !uri.is_empty() && !held.is_empty() && (held == uri || shared_uri(held) == uri)
}

/// Whether the song is held here, ready (see `primed`).
fn is_primed(uri: &str) -> bool {
    let primed = PRIMED.lock().unwrap().clone();
    held_is(&primed, uri)
}

/// Starts the song held here for the party, if it still is.
fn let_go(uri: &str) {
    {
        let mut holding = HOLDING.lock().unwrap();
        if !held_is(&holding, uri) {
            return;
        }
        holding.clear();
    }
    PRIMED.lock().unwrap().clear();
    if let Some(player) = crate::remote::player() {
        player.play_held();
    }
}

/// Starts whatever is held here: this noobify is done waiting for a room.
fn let_go_any() {
    let held = HOLDING.lock().unwrap().clone();
    HOLD_NEXT.lock().unwrap().clear();
    let_go(&held);
}

/// The host's part: names the held song's start once everyone has it ready (see
/// `Cue`), and lets it go here then.
fn start_when_ready() {
    let Some((uri, shared, began)) = CUE.lock().unwrap().as_ref().filter(|c| c.start.is_none()).map(|c| (c.uri.clone(), c.shared.clone(), c.began)) else { return };
    // (The host's own player not waited for once it can't play the song.)
    let here = is_primed(&uri)
        || crate::remote::player().is_some_and(|p| {
            let s = p.state.locked();
            s.failed && s.current().is_some_and(|t| t.uri == uri)
        });
    let everyone = {
        let (roster, synced) = roster_and_synced();
        all_ready(&roster, &synced, &shared)
    };
    let waited = began.elapsed();
    if !(here && everyone) && waited < CUE_MOST {
        return;
    }
    let start = now_ms() + START_LEAD;
    match CUE.lock().unwrap().as_mut().filter(|c| c.uri == uri && c.start.is_none()) {
        Some(c) => c.start = Some(start),
        None => return,
    }
    // (Who it didn't wait for any longer, by name.)
    let late: Vec<String> = {
        let (roster, synced) = roster_and_synced();
        let mut late: Vec<String> = roster.iter().filter(|(by, _)| !all_ready(&[(by.clone(), Member::default())], &synced, &shared)).map(|(_, m)| m.name.clone()).collect();
        if !here {
            late.insert(0, "this noobify".into());
        }
        late
    };
    note(&format!("the party starts the song together, {} ms after it was chosen{}", waited.as_millis() + START_LEAD as u128, if here && everyone { String::new() } else { format!(" (not waiting for {} any longer)", late.join(", ")) }));
    WAKE.notify_one();
    crate::pool::spawn(move || {
        std::thread::sleep(Duration::from_millis(START_LEAD as u64));
        let_go(&uri);
    });
}

/// Starts (once) what shares the song playing here each second (see `share_playing`),
/// which begins holding the room when there is something to share.
pub fn start() {
    static STARTED_SHARING: std::sync::Once = std::sync::Once::new();
    STARTED_SHARING.call_once(|| {
        // (A panic in one round doesn't end them all: this is what holds the room again
        // once the thread holding it is gone, see `keep_hosting`.)
        crate::pool::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(1));
            let _ = std::panic::catch_unwind(|| {
                share_playing();
                crate::party_log::tick();
            });
        });
    });
}

// ---- Handing over to the next song together ----
//
// A host's player blends one song into the next (Settings' crossfade, Repeat one's, or
// a playlist's mix: see `player::seam_plan`) in a party too. Some seconds before it
// does, the room is told how (`now`'s `mix`: from which song into which, when on the
// host's clock, which way, how long, and where in the next it comes in), and each
// listener whose copy of the next song is here already blends at that moment too (see
// `Listening::mix_heard`, `PlayerHandle::party_mix`). Once the host's next song plays,
// the room is told of it as ever, begun where the blend began it: a listener who blended
// is there already, and goes on as it is; one who couldn't (the song not here yet, or
// it joined too late) plays it from there, as any song. An older listener knows nothing
// of `mix` and does just that; an older host never says it, and every song starts
// together as before (see `Cue`).

/// The longest blend, and start into the next song, a listener takes from the room (ms):
/// as long as this noobify's own may be.
const MIX_MOST_MS: u32 = crate::player::CROSSFADE_MAX_SECS as u32 * 1000;
const MIX_IN_MOST_MS: u32 = crate::transitions::MAX_TRIM_MS;
/// How late a listener may still begin a blend the room named (ms): any later, the
/// next song is joined where the room is in it instead.
pub const MIX_GRACE_MS: i64 = 500;
/// How far ahead a blend named is taken up (ms): one further off is no blend's.
const MIX_FURTHEST_MS: i64 = 60_000;

/// A hand-over from one song into the next, as the room is told of it: the songs as the
/// room names them (see `shareable`), when it begins (ms since 1970, on the host's
/// clock), which way, how long the two blend (ms), and where the next comes in (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct PartyMixCue {
    pub from_uri: String,
    pub to_uri: String,
    pub at_ms: i64,
    pub mode: crate::transitions::TransitionMode,
    pub fade_ms: u32,
    pub in_ms: u32,
    /// How long before its end the first song is left (ms; said, for a guest to see).
    pub out_ms: u32,
    /// Beat-locked: the next song glides in at this many times its speed (see
    /// `output::TransitionSpec::tempo_glide`); an older guest blends at its own speed.
    pub glide: Option<f32>,
}

impl PartyMixCue {
    /// As the room is told of it (`now`'s `mix`): always a way every guest knows, the one
    /// Auto (DJ) picked, never Auto itself (an older noobify would take it as a fade).
    fn wire(&self) -> Value {
        let mut v = json!({"from": self.from_uri, "to": self.to_uri, "at": self.at_ms, "mode": self.mode.heard().key(), "ms": self.fade_ms, "in_ms": self.in_ms});
        if self.out_ms > 0 {
            v["out"] = json!(self.out_ms);
        }
        if let Some(r) = self.glide {
            v["glide"] = json!(r);
        }
        v
    }

    /// From the room's word, which anyone could have sent: both songs named, a sane
    /// time, a way this noobify knows (another is a fade), and no longer than its own.
    fn heard(v: &Value) -> Option<PartyMixCue> {
        use crate::transitions::TransitionMode;
        let uri = |key: &str| v[key].as_str().filter(|u| SongId::of(u).is_some()).map(str::to_owned);
        let (from_uri, to_uri) = (uri("from")?, uri("to")?);
        // (Between 2001 and 2286, on any clock.)
        let at_ms = v["at"].as_i64().filter(|at| (1_000_000_000_000..10_000_000_000_000).contains(at))?;
        let mode = TransitionMode::from_key(v["mode"].as_str().unwrap_or_default());
        let fade_ms = if mode == TransitionMode::HardCut { 0 } else { v["ms"].as_u64().unwrap_or(0).min(MIX_MOST_MS as u64) as u32 };
        let in_ms = v["in_ms"].as_u64().unwrap_or(0).min(MIX_IN_MOST_MS as u64) as u32;
        let out_ms = v["out"].as_u64().unwrap_or(0).min(MIX_IN_MOST_MS as u64) as u32;
        // (Only a glide the player can make: else at its own speed.)
        let glide = v["glide"].as_f64().map(|r| r as f32).filter(|r| (crate::output::GLIDE_MIN..=crate::output::GLIDE_MAX).contains(r) && fade_ms > 0);
        Some(PartyMixCue { from_uri, to_uri, at_ms, mode: mode.heard(), fade_ms, in_ms, out_ms, glide })
    }
}

/// The host's next hand-over, as its player has it planned (see `plan_mix`).
static MIX: Mutex<Option<PartyMixCue>> = Mutex::new(None);

/// The song the host's player last blended into (as the room names it), and where it
/// began on this clock by the hand-over named (see `handed_over`).
static BLENDED: Mutex<Option<(String, i64)>> = Mutex::new(None);

/// Told by the player as it plans the song playing (`from`) blending into `to`, in
/// `until_ms`, `mode`'s way over `fade_ms`, the next coming in at `in_ms`: said to the
/// room with the song (see `share_at`). Planned again with the moment moved less than
/// the room's start is (see `share_at`), it stays as it was.
#[cfg(test)]
pub fn plan_mix(from: &Track, to: &Track, until_ms: u32, mode: crate::transitions::TransitionMode, fade_ms: u32, in_ms: u32) {
    plan_mix_at(now_ms(), from, to, until_ms, mode, fade_ms, in_ms)
}

/// `plan_mix` as the player planned it (`plan`, out of a song `len_ms` long): the way
/// it resolved to (Auto (DJ)'s pick, never Auto), its length, where each song is left
/// and started, and its glide.
pub fn plan_seam(from: &Track, to: &Track, until_ms: u32, plan: &crate::player::SeamPlan, len_ms: u32) {
    plan_mix_with(now_ms(), from, to, until_ms, plan.mode, plan.fade_ms, plan.in_ms, len_ms.saturating_sub(plan.end_ms), plan.tempo_glide)
}

/// `plan_mix` with the moment given (see `share_at`).
#[cfg(test)]
fn plan_mix_at(at: i64, from: &Track, to: &Track, until_ms: u32, mode: crate::transitions::TransitionMode, fade_ms: u32, in_ms: u32) {
    plan_mix_with(at, from, to, until_ms, mode, fade_ms, in_ms, 0, None)
}

#[allow(clippy::too_many_arguments)]
fn plan_mix_with(at: i64, from: &Track, to: &Track, until_ms: u32, mode: crate::transitions::TransitionMode, fade_ms: u32, in_ms: u32, out_ms: u32, glide: Option<f32>) {
    if following().is_some() {
        return; // the room is someone else's
    }
    let mode = mode.heard();
    let fade_ms = if mode == crate::transitions::TransitionMode::HardCut { 0 } else { fade_ms.min(MIX_MOST_MS) };
    let glide = glide.filter(|_| fade_ms > 0);
    let cue = PartyMixCue { from_uri: shareable(from).uri, to_uri: shareable(to).uri, at_ms: at + until_ms as i64, mode, fade_ms, in_ms: in_ms.min(MIX_IN_MOST_MS), out_ms: out_ms.min(MIX_IN_MOST_MS), glide };
    let mut mix = MIX.lock().unwrap();
    let same = mix.as_ref().is_some_and(|was| PartyMixCue { at_ms: was.at_ms, ..cue.clone() } == *was && (was.at_ms - cue.at_ms).abs() < 1500);
    if !same {
        *mix = Some(cue);
        drop(mix);
        // (Said to the room at once, not at the next second's share: see `share_at`.)
        WAKE.notify_one();
    }
}

/// The host's player let go of the hand-over it planned (a pause, a jump, a skip, a
/// change of crossfade or mix, or nothing to blend into): the room hears no more of it.
pub fn clear_mix() {
    if MIX.lock().unwrap().take().is_some() {
        WAKE.notify_one();
    }
}

/// Nothing of a hand-over is kept from a party this noobify no longer listens along in
/// as it was, or hosts no more: neither one made with the room (`FIRED`), nor one this
/// host's player planned or blended by (`MIX`, `BLENDED`). Another party, or this one
/// hosted from here, starts with none.
fn forget_mix() {
    *FIRED.lock().unwrap() = None;
    clear_mix();
    *BLENDED.lock().unwrap() = None;
}

/// The host's next hand-over as the room is told of it (see `plan_mix`).
#[cfg(test)]
pub(crate) fn mix_planned() -> Option<PartyMixCue> {
    MIX.lock().unwrap().clone()
}

/// The hand-over the room is told of with the song `uri` (as the room names it), at
/// `at`: only while that song plays, and until a moment after the blend was due.
fn mix_shared(uri: &str, at: i64) -> Option<Value> {
    MIX.lock().unwrap().as_ref().filter(|m| m.from_uri == uri && m.at_ms + MIX_GRACE_MS >= at).map(PartyMixCue::wire)
}

/// Told by the player as a song (`uri`, as it has it) starts by blending in from the
/// one before (see `PlayerHandle::party_mix`, `Engine::crossfade_begin`): not held at
/// its start for the room (see `hold_start`), as it plays already. A host names its start
/// as where the hand-over the room was told of began it (see `share_at`): everyone that
/// blended is there with it.
pub fn handed_over(uri: &str) {
    handed_over_at(now_ms(), uri)
}

/// `handed_over` at the moment given (see `share_at`).
fn handed_over_at(at: i64, uri: &str) {
    *CUE.lock().unwrap() = None;
    HOLDING.lock().unwrap().clear();
    PRIMED.lock().unwrap().clear();
    HOLD_NEXT.lock().unwrap().clear();
    if following().is_some() {
        return;
    }
    let shared = shared_uri(uri);
    let mix = MIX.lock().unwrap().take();
    // (Begun more than a moment off the time named, it is placed by where it is.)
    let start = mix.filter(|m| m.to_uri == shared && (at - m.at_ms).abs() <= 1500).map(|m| m.at_ms - m.in_ms as i64);
    *BLENDED.lock().unwrap() = start.map(|s| (shared, s));
    WAKE.notify_one();
}

/// Listening along: the hand-over the room's host named, as taken up here (see
/// `Listening::mix_heard`): the songs, and when it is due on this PC's clock.
#[derive(Clone)]
pub struct PartyMixGo {
    pub cue: PartyMixCue,
    pub from: Track,
    pub to: Track,
    pub local_at: i64,
}

/// Listening along: the hand-over this player made of the room's (see
/// `PlayerHandle::party_mix`), till the room's next song is the one it blended into.
static FIRED: Mutex<Option<PartyMixGo>> = Mutex::new(None);

/// Told by the player as it blends into the room's next song before the room says it
/// plays (see `FIRED`).
pub fn mix_fired(go: &PartyMixGo) {
    *FIRED.lock().unwrap() = Some(go.clone());
}

/// How long a listener that blended waits for the room's word of the next song before
/// it goes back to the room's song (ms past the blend).
const FIRED_WAIT_MS: i64 = 8_000;

/// Listening along: whether this player blended into `uri` by the room's word, which is
/// the room's song now (taken: it plays on as it is, where it is).
fn took_fired(uri: &str) -> bool {
    FIRED.lock().unwrap().take().is_some_and(|f| f.cue.to_uri == uri)
}

/// Listening along: whether this player has blended into `uri` by the room's word, the
/// room's song already (see `Listening::room_song`). Taken, if so.
fn fired_into(uri: &str) -> bool {
    let mut fired = FIRED.lock().unwrap();
    let into = fired.as_ref().is_some_and(|f| f.cue.to_uri == uri);
    if into {
        *fired = None;
    }
    into
}

/// Listening along: whether this player has blended out of the room's song `uri` into
/// another by the room's word (see `Listening::room_song`). Let go of, if so.
fn fired_from(uri: &str) -> bool {
    let mut fired = FIRED.lock().unwrap();
    let from = fired.as_ref().is_some_and(|f| f.cue.from_uri == uri && f.cue.to_uri != uri);
    if from {
        *fired = None;
    }
    from
}

/// Listening along: whether what plays here (`current`) is the song blended into from
/// the room's song `from` (by the room's word), still waiting at `now` for the room to
/// say it plays it too. Waited for too long, it is let go of.
pub(crate) fn fired_onto(from: &str, current: Option<&str>, now: i64) -> bool {
    let mut fired = FIRED.lock().unwrap();
    let waits = fired.as_ref().is_some_and(|f| f.cue.from_uri == from && current.is_some_and(|c| c == f.cue.to_uri || shared_uri(c) == f.cue.to_uri) && now < f.local_at + FIRED_WAIT_MS);
    if !waits {
        *fired = None;
    }
    waits
}

/// When a blend the room's host named (`cue`) is due here (ms since 1970 on this clock;
/// `ahead`: how far the host's clock is ahead of this one's, see `Clock`): only from the
/// room's song (`room_uri`) while it plays, and only while there is still time for it
/// (at `now`, no later than `MIX_GRACE_MS` past it, nor absurdly far ahead). A listener
/// in too late for it plays the next song from where the room is in it.
fn mix_due(cue: &PartyMixCue, room_uri: &str, room_playing: bool, ahead: i64, now: i64) -> Option<i64> {
    if !room_playing || cue.from_uri != room_uri {
        return None;
    }
    let local_at = cue.at_ms - ahead;
    (now <= local_at + MIX_GRACE_MS && local_at - now <= MIX_FURTHEST_MS).then_some(local_at)
}

/// The song a blend the room named goes into, as the room has it: the next in its
/// queue, or the room's song again (Repeat one). Only songs anyone may play: one of
/// someone's own files is played here as another (see `look_for`), and isn't blended.
fn mix_target(cue: &PartyMixCue, room: &Track, queue: &[(Track, String)]) -> Option<Track> {
    if !crate::link::playable(&cue.from_uri) || !crate::link::playable(&cue.to_uri) {
        return None;
    }
    if cue.to_uri == room.uri {
        return Some(room.clone());
    }
    queue.first().filter(|(t, _)| t.uri == cue.to_uri).map(|(t, _)| t.clone())
}

/// How long before a blend it named a host may say its next song plays, for a listener
/// to make its own blend still (ms): the moment a host's player hands over ahead of the
/// blend (`player::CROSSFADE_ARM_MS`), and what either clock may be off by. And how long
/// after the last moment for it (`MIX_GRACE_MS` past due) the player's blend is waited
/// for before the song is played as any (ms).
const MIX_EARLY_MS: i64 = 1_500;
const MIX_EARLY_SLACK_MS: i64 = 300;

/// How far a hand-over the player was told of may move here, as the host's clock is
/// known better, before it is told again (ms).
const MIX_MOVED_MS: i64 = 250;

/// Listening along: whether the player is told of the room's hand-over (`now_told`: the
/// cue, and when it is due here) when it was last told `was`: a new one, or none now;
/// or the same, moved more than `MIX_MOVED_MS` by the host's clock being known better,
/// while neither moment has come (at `now`; begun already, it plays on as it is).
fn mix_retold(was: Option<&(PartyMixCue, i64)>, now_told: Option<&(PartyMixCue, i64)>, now: i64) -> bool {
    match (was, now_told) {
        (None, None) => false,
        (Some((a, a_at)), Some((b, b_at))) if a == b => (a_at - b_at).abs() > MIX_MOVED_MS && now < *a_at.min(b_at),
        _ => true,
    }
}

/// Held by the tests of a blend with the room (here and the player's), one at a time:
/// what the room is told of it, and what was made of it here, are this process's.
#[cfg(test)]
pub(crate) static MIX_HELD: Mutex<()> = Mutex::new(());

/// Whether a thread holds this noobify's room as its host (see `host`).
static HOSTING: AtomicBool = AtomicBool::new(false);

/// Whether this noobify is connected to its room as its host now, to tell the relay
/// what becomes of it (see `close_room`).
static HOST_IN: AtomicBool = AtomicBool::new(false);

/// Starts the thread that holds the room, unless one does. As it ends, having found
/// nothing to hold the room for, it looks once more: a song shared just then found it
/// still running, and started none, so nobody would hold the room. (Tests, and the
/// demo's party, stay off the relay.)
fn keep_hosting() {
    if cfg!(test) || DEMO.load(Ordering::Relaxed) || HOSTING.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::pool::spawn(|| {
        // Should this thread fall over, the next share starts another: one that never
        // let go of `HOSTING` would leave the room unheld for good, every knock at its
        // door turned away.
        struct LetGo;
        impl Drop for LetGo {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    HOST_IN.store(false, Ordering::Relaxed);
                    HOSTING.store(false, Ordering::Release);
                }
            }
        }
        let _let_go = LetGo;
        loop {
            host();
            HOSTING.store(false, Ordering::Release);
            if !holds_room() || HOSTING.swap(true, Ordering::AcqRel) {
                break;
            }
        }
    });
}

/// A connection to the relay.
type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Connects to the relay at `url`, saying who this noobify is there in `said` (headers:
/// the host's key, a listener's token, a knock's name), never in the address, which
/// logs and proxies keep. Gives up after a while (a network that only seems to be
/// there, after a sleep, would otherwise be waited on for good): the relay's answer
/// when it said no (its HTTP status), or `None` when it couldn't be reached.
async fn connect(url: &str, said: &[(&'static str, String)]) -> Result<Ws, Option<u16>> {
    connect_why(url, said).await.map_err(|no| no.map(|(status, _)| status))
}

/// `connect`, with why the relay said no as well as its status: what its
/// `X-Noobify-Why` says (empty from a relay that says nothing of it).
async fn connect_why(url: &str, said: &[(&'static str, String)]) -> Result<Ws, Option<(u16, String)>> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    // Offline (see `net`), the relay isn't tried: it couldn't be reached. (Whatever its
    // address: a relay on this PC is a test's, standing in for the real one.)
    if !crate::net::up() {
        return Err(None);
    }
    let Ok(mut request) = url.into_client_request() else { return Err(None) };
    for (name, value) in said {
        let Ok(value) = value.parse() else { return Err(None) };
        request.headers_mut().insert(*name, value);
    }
    let host = request.uri().host().unwrap_or_default().to_owned();
    match tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(request)).await {
        Ok(Ok((ws, _))) => {
            crate::net::reached(&host);
            Ok(ws)
        }
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(r))) => {
            let why = r.headers().get("x-noobify-why").and_then(|v| v.to_str().ok()).unwrap_or_default();
            Err(Some((r.status().as_u16(), why.to_owned())))
        }
        // (Couldn't reach it at all: one more sign of a PC gone offline.)
        Ok(Err(tokio_tungstenite::tungstenite::Error::Io(e))) => {
            if let Some(how) = crate::net::io_failure(&e) {
                crate::net::failed(&host, how);
            }
            Err(None)
        }
        Err(_) => {
            crate::net::failed(&host, crate::net::Failure::Unreachable);
            Err(None)
        }
        _ => Err(None),
    }
}

/// Sends `msg` to the relay: false when the connection is gone, or stuck.
async fn put(ws: &mut Ws, msg: Message) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(5), ws.send(msg)).await, Ok(Ok(())))
}

/// The most noobify says to the relay in one message: within its 8 KB (all an older
/// relay takes), with room to spare.
const MOST_SENT: usize = 7680;

/// Whether a connection to the relay is still there. Nothing says so when it goes
/// with a PC's sleep or a change of Wi-Fi; it just falls silent, and the music with it.
/// So the relay is pinged when it has said nothing for a while (it answers at once),
/// and a connection silent for longer than that and the host's own word every 10 s is
/// taken for gone.
struct Live {
    heard: Instant,
    pinged: Instant,
}

#[derive(Debug, PartialEq)]
enum Pulse {
    Fine,
    Ping,
    Gone,
}

impl Live {
    const PING: Duration = Duration::from_secs(10);
    const SILENCE: Duration = Duration::from_secs(25);

    fn new(now: Instant) -> Live {
        Live { heard: now, pinged: now }
    }

    fn heard(&mut self, now: Instant) {
        self.heard = now;
    }

    fn check(&mut self, now: Instant) -> Pulse {
        let quiet = now.saturating_duration_since(self.heard);
        if quiet > Self::SILENCE {
            Pulse::Gone
        } else if quiet >= Self::PING && now.saturating_duration_since(self.pinged) >= Self::PING {
            self.pinged = now;
            Pulse::Ping
        } else {
            Pulse::Fine
        }
    }

    /// Pings the relay when it is time to; false when the connection is gone.
    async fn keep(&mut self, ws: &mut Ws) -> bool {
        // Offline (see `net`): gone, whatever it hasn't noticed yet.
        if !crate::net::up() {
            note("this PC is offline: the room waits until it is back");
            return false;
        }
        match self.check(Instant::now()) {
            Pulse::Fine => true,
            Pulse::Ping => put(ws, Message::Ping(Default::default())).await,
            Pulse::Gone => {
                note("the relay went quiet: connecting again");
                false
            }
        }
    }
}

/// When to try a connection to the relay again, after one dropped or never came.
#[derive(Default)]
struct Retry {
    tries: u32,
    since: Option<Instant>,
}

impl Retry {
    /// A connection that lasted this long held: the next drop counts afresh.
    const HELD: Duration = Duration::from_secs(30);
    /// Trying this long without one that held, a listener gives up.
    const GIVE_UP: Duration = Duration::from_secs(120);

    /// The connection ended (or never came) after `lasted`: how long to wait before the
    /// next try, longer each time (one the relay closes as soon as it opens, say for a
    /// message too big, isn't tried again and again at once); `None` once it is time to
    /// give up. Within the relay's 20 s wait for a host that dropped, a few tries.
    fn after(&mut self, lasted: Duration, now: Instant) -> Option<Duration> {
        if lasted >= Self::HELD {
            *self = Retry::default();
        }
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) > Self::GIVE_UP {
            return None;
        }
        self.tries += 1;
        Some(Duration::from_millis(500 << (self.tries - 1).min(5)))
    }
}

/// What the host says that only tells how things are now (the song, who is next in
/// line, the pictures), kept within what the relay lets through (30 messages in 10 s),
/// since past that it drops them: a song change in a full party has every member say
/// hello and the song said again. A few are left over for answers to knocks and the
/// party's end, which always go at once (the relay never drops them now; an older one
/// counts them).
#[derive(Default)]
struct Pace {
    sent: std::collections::VecDeque<Instant>,
    /// The relay said it dropped something: quiet until then.
    until: Option<Instant>,
}

impl Pace {
    const MOST: usize = 24;
    const WINDOW: Duration = Duration::from_secs(10);

    fn may(&mut self, now: Instant) -> bool {
        while self.sent.front().is_some_and(|t| now.saturating_duration_since(*t) >= Self::WINDOW) {
            self.sent.pop_front();
        }
        self.until.is_none_or(|t| now >= t) && self.sent.len() < Self::MOST
    }

    fn sent(&mut self, now: Instant) {
        self.sent.push_back(now);
    }

    /// The relay dropped something: what it was is said again, after a moment.
    fn slowed(&mut self, now: Instant) {
        self.until = Some(now + Duration::from_secs(3));
    }
}

/// Whether a message to the relay is one it always lets through (see `Pace`).
fn always_goes(msg: &Value) -> bool {
    msg["end"] == true || msg["hand"] == true || msg["let"].is_string() || msg["no"].is_string() || msg["remove"].is_string()
}

/// Sends what waits in `outbox`, oldest first, each taken out only once it went: one
/// that couldn't go is the first to on the next connection, and the party is ended or
/// left only once the relay has been told. Whether it was ended or left (nothing after
/// that is for this room); `None` when the connection failed.
async fn drain(outbox: &Mutex<Vec<Value>>, pace: &mut Pace, mut send: impl AsyncFnMut(String) -> bool) -> Option<(bool, bool)> {
    loop {
        let Some(msg) = outbox.lock().unwrap().first().cloned() else { return Some((false, false)) };
        let now = Instant::now();
        if !always_goes(&msg) && !pace.may(now) {
            return Some((false, false));
        }
        if !send(msg.to_string()).await {
            return None;
        }
        pace.sent(now);
        let mut out = outbox.lock().unwrap();
        if out.first() == Some(&msg) {
            out.remove(0);
        }
        if msg["end"] == true || msg["hand"] == true {
            out.clear();
            return Some((msg["end"] == true, msg["hand"] == true));
        }
    }
}

/// Whether the song is to be said to the room (`sent` what was last, `since` ago): at
/// once when it changed (another song, a pause, a jump, the queue), when a friend just
/// in or the relay slowing this host calls for it (`again`), and every 10 s so friends
/// keep their reckoning of this PC's clock (see `Clock`). But a change only to the
/// party (someone's state under their name) waits 2 s from the last: a song change has
/// everyone in a full party say theirs at once, twice.
fn now_due(sent: Option<&Value>, now: &Value, since: Duration, again: bool) -> bool {
    let Some(sent) = sent else { return true };
    fn song(v: &Value) -> Option<Vec<(&String, &Value)>> {
        v.as_object().map(|o| o.iter().filter(|(k, _)| *k != "party").collect())
    }
    // (Who steers the party is said at once too: a listener who still thinks they do
    // plays a song the host only queues.)
    let steers = sent["party"]["open"] != now["party"]["open"];
    again || steers || since >= Duration::from_secs(10) || song(sent) != song(now) || (sent != now && since >= Duration::from_secs(2))
}

/// The song as one message to the room, its time (`at`) with it, within `MOST_SENT`:
/// songs to come are left off the end of the queue until it fits (long titles, a full
/// party), and failing that the song is said in fewer words, then without the party's
/// list. `None` when not even that fits: the song isn't said, rather than the relay
/// closing the room's connection for it, again on every reconnect.
fn fit_now(now: &Value, at: i64) -> Option<String> {
    let mut out = now.clone();
    out["at"] = json!(at);
    let short = |v: &Value| v.as_str().map(|s| s.chars().take(200).collect::<String>());
    loop {
        let text = json!({"now": out}).to_string();
        if text.len() <= MOST_SENT {
            return Some(text);
        }
        if let Some(next) = out["next"].as_array_mut().filter(|n| !n.is_empty()) {
            next.pop();
        } else if out["track"].get("credits").is_some() {
            let t = &out["track"];
            let art = t["art"].as_str().filter(|a| a.len() <= 300);
            out["track"] = json!({"uri": t["uri"], "name": short(&t["name"]), "artists": short(&t["artists"]), "album": short(&t["album"]), "art": art, "duration_ms": t["duration_ms"]});
        } else if out["party"]["members"].as_array().is_some_and(|m| !m.is_empty()) {
            out["party"]["members"] = json!([]);
        } else {
            return None;
        }
    }
}

/// Holds the room as its host (see `holds_room`), sending each change and hearing how
/// many listen. Comes back after a dropped connection.
fn host() {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    rt.block_on(async {
        let mut retry = Retry::default();
        while holds_room() {
            // (Asked each time: a party ended moves this noobify to a new room.)
            let (room, key) = own_room();
            // (No token of the room's: those this host lets in are each handed their own,
            // which it can take back. `acks`: it says it heard each knock, for the relay
            // to tell one that this noobify can't be reached when it doesn't. See
            // relay/src/index.js.)
            let url = format!("{}/room/{}?as=host", relay(), room.door);
            let began = Instant::now();
            match connect(&url, &[("x-noobify-key", key), ("x-noobify-members", "1".into()), ("x-noobify-acks", "1".into())]).await {
                Ok(ws) => {
                    note("sharing in the room");
                    HOST_IN.store(true, Ordering::Relaxed);
                    let done = Hosting::new().run(ws).await;
                    HOST_IN.store(false, Ordering::Relaxed);
                    LISTENERS.store(0, Ordering::Relaxed);
                    // Knocks at a room the host isn't in can't be answered.
                    REQUESTS.lock().unwrap().retain(|r| r.discord);
                    crate::remote::repaint();
                    match done {
                        // Left on purpose, the room is over at the relay: a door friends
                        // are offered from now on is a new room's, never that one's.
                        Hosted::Stopped => {
                            let mut own = OWN.lock().unwrap();
                            if own.as_ref().is_some_and(|(r, _)| *r == room) {
                                *own = None;
                            }
                            return;
                        }
                        // On to a new room at once.
                        Hosted::Over => continue,
                        Hosted::Back => {
                            moved_on(room, Moved::Back);
                            continue;
                        }
                        Hosted::Lost => {}
                    }
                }
                // Away too long: the party carried on with another host, whose key this
                // one no longer is (403: one this noobify stood in for, back meanwhile,
                // or one it left the party to), or it has ended since (410).
                Err(Some(status @ (403 | 410))) => {
                    moved_on(room, if status == 403 { Moved::Elsewhere } else { Moved::Ended });
                    continue;
                }
                Err(_) => {}
            }
            // Offline, the room is tried again once this PC is back (see `net`), not on a
            // timer that would find it still gone. (In steps, to stop when the party does.)
            if !crate::net::may(crate::net::Turn::Party) {
                note("this PC is offline: the room is tried again once it is back");
                while !crate::net::may(crate::net::Turn::Party) && holds_room() {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                retry = Retry::default();
                continue;
            }
            // (A host never gives up: its listeners wait for it.)
            tokio::time::sleep(retry.after(began.elapsed(), Instant::now()).unwrap_or(Duration::from_secs(30))).await;
        }
    });
}

/// Tells the room what is said in the party's chat, once all there was to say of the song has
/// gone. False when the connection is lost.
async fn tell_chat(ws: &mut Ws) -> bool {
    for text in crate::party_chat::outgoing() {
        if !put(ws, Message::text(text)).await {
            return false;
        }
    }
    true
}

/// Has the room told at once of what waits to be said.
pub(crate) fn wake() {
    WAKE.notify_one();
}

/// How a host's connection to its room ended.
enum Hosted {
    /// Dropped: connected again.
    Lost,
    /// The party was ended, or left to its next host: a new room for this noobify.
    Over,
    /// Nothing is shared any more, and no party is on.
    Stopped,
    /// This noobify was made host when the room's own went, and that one is back: the
    /// room is theirs again.
    Back,
}

/// The host's side of one connection to its room.
struct Hosting {
    /// The song as last said to the room, and when.
    sent: Option<Value>,
    sent_at: Instant,
    /// To be said again though nothing changed: a friend just in heard the relay's copy
    /// of the last message, sent who knows when, and hears it afresh, the time it is
    /// sent and all (see `Clock`); or the relay dropped something.
    again: bool,
    /// The newest ask heard from each listener (see `newer`).
    seqs: std::collections::HashMap<String, u64>,
    /// Who is next in line, as last told the relay on this connection (see `heirs`).
    heirs_told: Option<Vec<String>>,
    /// The party's name, as last told the relay on this connection (see `TITLE`).
    title_told: Option<String>,
    pace: Pace,
    live: Live,
    /// The relay said the room's own host is back (see `Hosted::Back`).
    back: bool,
}

impl Hosting {
    fn new() -> Hosting {
        let now = Instant::now();
        Hosting { sent: None, sent_at: now, again: false, seqs: Default::default(), heirs_told: None, title_told: None, pace: Pace::default(), live: Live::new(now), back: false }
    }

    async fn run(mut self, mut ws: Ws) -> Hosted {
        crate::party_chat::came_in(true);
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                got = ws.next() => {
                    self.live.heard(Instant::now());
                    match got {
                        Some(Ok(Message::Text(text))) => {
                            self.heard(&text);
                            if self.back {
                                return Hosted::Back;
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => return Hosted::Lost,
                    }
                }
                _ = tick.tick() => {
                    if let Some(done) = self.tick(&mut ws).await {
                        return done;
                    }
                    if !tell_chat(&mut ws).await {
                        return Hosted::Lost;
                    }
                }
                // A song held for the party, or its start named: said at once.
                _ = WAKE.notified() => {
                    if let Some(done) = self.tick(&mut ws).await {
                        return done;
                    }
                    if !tell_chat(&mut ws).await {
                        return Hosted::Lost;
                    }
                }
            }
        }
    }

    /// What the relay said: who came and went, knocks, and the listeners' asks.
    fn heard(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        crate::reactions::heard(&v);
        crate::party_chat::heard(&v);
        if let Some(n) = v["listeners"].as_u64()
            && LISTENERS.swap(n as usize, Ordering::Relaxed) < n as usize
        {
            self.again = true;
        }
        if v["slow"] == true {
            note("the relay is slowing this host down: saying it all again in a moment");
            self.again = true;
            self.heirs_told = None;
            self.title_told = None;
            self.pace.slowed(Instant::now());
        }
        if let (Some(id), Some(name)) = (v["knock"]["id"].as_str(), v["knock"]["name"].as_str()) {
            // Heard, as the relay asks (else it tells the knock this noobify is out of reach).
            if v["knock"]["ack"] == true {
                OUTBOX.lock().unwrap().push(json!({"heard": id}));
            }
            let r = Request::new(id, &clean_name(name), false);
            // (One by a name the host blocked in this party, one that brought the party's
            // pass, or any while a test run shares: answered at once. The pass is only
            // what the relay handed on: it is checked here, and kept nowhere.)
            let lower = r.name.to_lowercase();
            let blocked = BLOCKED.lock().unwrap().contains(&lower);
            let put_out = PUT_OUT.lock().unwrap().contains(&lower);
            let pass = is_our_pass(v["knock"]["pass"].as_str());
            let straight = link_joins_straight();
            let knocked = on_knock(blocked, put_out, pass, straight, pass && !straight && !blocked && !put_out && take_grant());
            if knocked == Knocked::No {
                note("a knock by a name blocked in this party: turned down");
                answer(&r, false);
            } else if knocked == Knocked::In {
                note("a friend with the invite link: let in");
                answer(&r, true);
            } else if TESTING.load(Ordering::Relaxed) {
                note("a friend knocked: let in (a test run)");
                answer(&r, true);
            } else {
                note("a friend knocked");
                asked_to_join(r);
            }
        }
        // The room's own host is back, and this noobify only stood in for it: it listens
        // along again (see `host`).
        if v["back"] == true {
            self.back = true;
        }
        if let Some(id) = v["gone"].as_str() {
            REQUESTS.lock().unwrap().retain(|r| r.discord || r.id != id);
            crate::remote::repaint();
        }
        if v["left"].is_string() || v["here"].is_array() {
            gone(v["left"].as_str(), v["here"].as_array().map(|h| h.as_slice()));
        }
        // A member's word to this noobify alone (see `pass`).
        if let Some(from) = v["from"].as_str().filter(|_| v["pass"].is_object()) {
            crate::member_stats::heard(&v["pass"], from);
        }
        // (Nothing of one blocked in this party is heard: a hello they sent as they were
        // put out, still on its way, would put them back in it. See `BLOCKED_IDS`.)
        if from_blocked(&v["ask"]) {
            note("a word from someone blocked in this party: paid no mind");
        } else if v["ask"]["do"] == "hello" && newer(&mut self.seqs, &v["ask"]) {
            let by = v["ask"]["by"].as_str().unwrap_or_default();
            // A listener's first hello on a connection carries their picture (or none):
            // the relay knows that connection by it, and their place in line is said
            // again for it. (Their hellos that only say how the song plays for them
            // change nothing of the line.)
            if v["ask"].get("pic").is_some() {
                self.heirs_told = None;
            }
            let (new, _) = hello(&v["ask"]);
            let mut out = OUTBOX.lock().unwrap();
            if new {
                note("a friend said who they are");
                // Everyone's pictures to them.
                out.extend(faces_for(Some(by), None));
            }
            // (And theirs to everyone, once it is read: see `face_later`.)
            drop(out);
            share_playing();
        } else if v["ask"].is_object() && newer(&mut self.seqs, &v["ask"]) {
            obey(&v["ask"]);
            // Told to the room at once, not at the next tick: a jump is in the player's
            // place already; what the engine does (play, pause) a moment later. (Not
            // waited for here, which held up the asks behind this one.)
            share_playing();
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                share_playing();
            });
        }
    }

    /// Says what is to be said: answers to knocks and the end of a party first, who is
    /// next in line, and the song. `Some` when the connection is done with.
    async fn tick(&mut self, ws: &mut Ws) -> Option<Hosted> {
        if !self.live.keep(ws).await {
            return Some(Hosted::Lost);
        }
        match drain(&OUTBOX, &mut self.pace, async |text| put(ws, Message::text(text)).await).await {
            None => return Some(Hosted::Lost),
            Some((ended, handed)) if ended || handed => {
                // Asked to stay in (see `closing`): the relay's token for that, said as it
                // lets go of this connection.
                if handed && STAY.load(Ordering::Relaxed) {
                    let until = tokio::time::Instant::now() + Duration::from_millis(2000);
                    while let Ok(Some(Ok(msg))) = tokio::time::timeout_at(until, ws.next()).await {
                        let Message::Text(text) = msg else { continue };
                        let token = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["handed"]["token"].as_str().filter(|t| fits_relay(t)).map(str::to_owned));
                        if token.is_some() {
                            *HANDED_TOKEN.lock().unwrap() = token;
                            break;
                        }
                    }
                }
                // A new room: the old one's door, token and invites are done with here
                // (handed on, they are the new host's).
                note(if ended { "ended the party" } else { "left the party to its next host" });
                *OWN.lock().unwrap() = None;
                LISTENERS.store(0, Ordering::Relaxed);
                REQUESTS.lock().unwrap().retain(|r| r.discord);
                party_over();
                let _ = ws.close(None).await;
                HANDED.store(true, Ordering::Relaxed);
                crate::discord::wake();
                // (A new room only while something is still to be shared: not after a
                // party that was all there was, which would open one just to close it.)
                share_playing();
                return Some(Hosted::Over);
            }
            Some(_) => {}
        }
        // Reactions sent here, a half second's in one for each song (see `reactions`).
        for text in crate::reactions::outgoing() {
            if !put(ws, Message::text(text)).await {
                return Some(Hosted::Lost);
            }
        }
        let now = Instant::now();
        // Who would carry the party on, should this noobify go: said when that changes.
        let line = heirs();
        if self.heirs_told.as_ref() != Some(&line) && self.pace.may(now) {
            if !put(ws, Message::text(json!({"heirs": line}).to_string())).await {
                return Some(Hosted::Lost);
            }
            self.pace.sent(now);
            self.heirs_told = Some(line);
        }
        // The party's name, for its page (`{"title": ""}`: it has none now). Said once it
        // has one, and again whenever it changes.
        let title = party_title().unwrap_or_default();
        // (Blank said too, after a reconnect: the relay may still hold a name from before.)
        if self.title_told.as_deref() != Some(title.as_str()) && self.pace.may(now) {
            if !put(ws, Message::text(json!({"title": title}).to_string())).await {
                return Some(Hosted::Lost);
            }
            self.pace.sent(now);
            self.title_told = Some(title);
        }
        share_playing();
        let shared = SHARED.lock().unwrap().clone();
        // Nothing playing in a party that is on: the host stays in its room, saying nothing.
        let Some(shared) = shared else {
            if holds_room() {
                return None;
            }
            let _ = ws.close(None).await;
            return Some(Hosted::Stopped);
        };
        if now_due(self.sent.as_ref(), &shared, self.sent_at.elapsed(), self.again) && self.pace.may(now) {
            // `at`: when this went, on this PC's clock.
            match fit_now(&shared, now_ms()) {
                Some(text) => {
                    if !put(ws, Message::text(text)).await {
                        return Some(Hosted::Lost);
                    }
                    self.pace.sent(now);
                    crate::party_chat::playing(shared["track"]["uri"].as_str().unwrap_or_default(), shared["track"]["name"].as_str().unwrap_or_default());
                }
                None => note("the song is too much to tell the room"),
            }
            (self.sent, self.sent_at, self.again) = (Some(shared), now, false);
        }
        None
    }
}

/// Someone asking to listen along, for the host to let in or not: a knock at the
/// room's door (`id` the relay's), or Discord's Ask to Join (`id` the Discord user's).
#[derive(Clone, Debug)]
pub struct Request {
    pub id: String,
    pub name: String,
    discord: bool,
    /// Its place among every ask made while noobify runs, later ones higher: an ask
    /// made again is a new one (see `asked_to_join`), for the host to be told of again.
    pub seq: u64,
    /// When it came.
    pub at: Instant,
}

impl Request {
    fn new(id: &str, name: &str, discord: bool) -> Request {
        Request { id: id.to_owned(), name: name.to_owned(), discord, seq: 0, at: Instant::now() }
    }

    /// Whether Discord asked (by the name it knows them by), not a knock.
    pub fn by_discord(&self) -> bool {
        self.discord
    }

    /// Whether `other` is the same person's ask.
    fn same(&self, other: &Request) -> bool {
        self.discord == other.discord && self.id == other.id
    }

    /// Who is asking, as the host is shown it: Discord's ask is by the name Discord
    /// knows them by; a knock's name is only what their noobify says, which anyone can.
    pub fn who(&self) -> String {
        if self.discord { self.name.clone() } else { format!("Someone who says they are {}", self.name) }
    }
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

/// What the host's noobify tells the relay next: answers to knocks, an ended party.
static OUTBOX: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// Those asking to listen along, oldest first.
pub fn requests() -> Vec<Request> {
    REQUESTS.lock().unwrap().clone()
}

/// The `seq` the next ask gets.
static NEXT_ASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn asked_to_join(mut r: Request) {
    r.seq = NEXT_ASK.fetch_add(1, Ordering::Relaxed);
    r.at = Instant::now();
    let mut all = REQUESTS.lock().unwrap();
    all.retain(|o| !o.same(&r));
    all.push(r);
    // A handful at most; the oldest go unanswered.
    let extra = all.len().saturating_sub(5);
    all.drain(..extra);
    drop(all);
    // The host may be looking at something else: noobify's taskbar button flashes,
    // the window left where it is.
    crate::attention::flash();
    crate::remote::repaint();
}

/// The asks in `asks` the host hasn't been shown yet, `seen` being the last `seq`
/// shown (and made the newest's).
pub fn new_asks<'a>(seen: &mut u64, asks: &'a [Request]) -> Vec<&'a Request> {
    let fresh = asks.iter().filter(|r| r.seq > *seen).collect();
    *seen = asks.iter().map(|r| r.seq).fold(*seen, u64::max);
    fresh
}

/// Discord's Ask to Join from the user `id` (named `name`), for the host to answer.
pub fn asked_on_discord(id: &str, name: &str) {
    asked_to_join(Request::new(id, name, true));
}

/// The host lets `r` in, or not.
pub fn answer(r: &Request, yes: bool) {
    REQUESTS.lock().unwrap().retain(|o| !o.same(r));
    note(if yes { "let a friend in" } else { "turned a friend down" });
    if r.discord {
        // (Discord sends the friend its Join on the accept, which knocks with the pass:
        // let in then, not asked about again. See `GRANTED`.)
        if yes && !link_joins_straight() {
            GRANTED.lock().unwrap().push(Instant::now());
        }
        crate::discord::answer(&r.id, yes);
    } else {
        OUTBOX.lock().unwrap().push(json!({ if yes { "let" } else { "no" }: r.id }));
    }
}

/// Who was let in and who turned down, of the answers yet to go to the room.
#[cfg(test)]
pub fn answers() -> Vec<(String, bool)> {
    let told = |m: &Value, how: &str| m[how].as_str().map(|id| (id.to_owned(), how == "let"));
    OUTBOX.lock().unwrap().iter().filter_map(|m| told(m, "let").or_else(|| told(m, "no"))).collect()
}

/// Names the host blocked in this party (as `clean_name` has them, in lower case): a
/// knock by one is turned down without asking. A name is only what a knock says, so
/// this keeps out only someone who knocks by it again; their token, taken back, is what
/// keeps them out (see `remove`).
static BLOCKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Names the host put out of this party, not blocked (as `BLOCKED` has them): a knock
/// by one is asked about, though it brings the invite link's pass.
static PUT_OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Those the host blocked in this party, by their id in it (as `remove` has them): what
/// they said is paid no mind from then on. The relay may hand on an ask of theirs after
/// it said they left (sent as they were put out), or before it hears of the block at all;
/// a hello among them would put them back in the party (see `hello`). (Their id is their
/// noobify's own for the party, which the relay keeps out from then on too.)
static BLOCKED_IDS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether a listener's ask (as the relay hands it on, `by` the id they ask by) is from
/// someone blocked in this party.
/// `ROSTER` and `SYNCED` both, always taken in this order: one place taking them the
/// other way round would wait on another forever (each holding what the other wants).
fn roster_and_synced() -> (std::sync::MutexGuard<'static, Vec<(String, Member)>>, std::sync::MutexGuard<'static, Vec<(String, String)>>) {
    let roster = ROSTER.lock().unwrap();
    let synced = SYNCED.lock().unwrap();
    (roster, synced)
}

fn from_blocked(ask: &Value) -> bool {
    ask["by"].as_str().is_some_and(|by| BLOCKED_IDS.lock().unwrap().contains(&public_id(by)))
}

/// The host puts the member `id` (their id in the party) out of it: the relay takes back
/// the token they came in with and lets them go, and they are told. `block`: knocks by
/// their name are turned down for the rest of the party too.
pub fn remove(id: &str, block: bool) {
    if following().is_some() {
        return;
    }
    let mut roster = ROSTER.lock().unwrap();
    let Some(i) = roster.iter().position(|(_, m)| m.id == id) else { return };
    let (by, m) = roster.remove(i);
    drop(roster);
    if block {
        BLOCKED.lock().unwrap().push(m.name.to_lowercase());
        BLOCKED_IDS.lock().unwrap().push(id.to_owned());
        // They have the invite link: by another name, its pass would let them straight
        // back in. A new pass, so knocks with the old link are asked about from now on.
        *PASS.lock().unwrap() = None;
        GRANTED.lock().unwrap().clear();
    } else {
        PUT_OUT.lock().unwrap().push(m.name.to_lowercase());
    }
    // (One in a party taken over, not yet known by the id they ask by, is put out once
    // the relay names them: see `gone`.)
    if by.is_empty() {
        REMOVING.lock().unwrap().push((id.to_owned(), block));
    } else {
        OUTBOX.lock().unwrap().push(json!({"remove": by, "block": block}));
    }
    keep_face(id, None);
    note(if block { "blocked someone in the party" } else { "put someone out of the party" });
    crate::remote::repaint();
}

/// Members put out before the relay named them (see `remove`), by their id in the party.
static REMOVING: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

/// Ends this noobify's listening party for everyone in it: they are told and go back
/// to their own music, and the room is closed for good (a new one takes its place,
/// so old invites lead nowhere).
pub fn end_party() {
    if following().is_some() {
        return;
    }
    crate::party_log::party_ended();
    close_room();
    crate::remote::repaint();
}

/// This noobify's room is done with (its party ended, or left with nobody in it): the
/// relay is told, which closes it at once rather than waiting for a host that might
/// only have dropped; and a new room takes its place here. Away from the room just now,
/// there is nothing to tell: the relay closes it in a moment of its own accord.
fn close_room() {
    if HOST_IN.load(Ordering::Relaxed) {
        OUTBOX.lock().unwrap().push(json!({"end": true}));
    } else {
        *OWN.lock().unwrap() = None;
        LISTENERS.store(0, Ordering::Relaxed);
        party_over();
    }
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
    if LISTENERS.load(Ordering::Relaxed) > 0 && HOST_IN.load(Ordering::Relaxed) {
        let (hand, ends) = hand_message(STAY.load(Ordering::Relaxed), heir().is_some());
        if ends {
            crate::party_log::party_ended();
        }
        OUTBOX.lock().unwrap().push(hand);
    } else {
        // Nobody to carry it on: the last one in it leaves, and it is over.
        close_room();
    }
    crate::remote::repaint();
}

/// noobify is closing: it says goodbye to the room it is in, rather than leave the
/// relay to wait for a connection that only dropped. A party it hosts is handed on at
/// once (or, with nobody in it, closed); one it listens along in is left. Waits a
/// moment for that to be said.
///
/// Closing to be updated (or to go back to another version), it goes back into the
/// party once started again (see `rejoin`): a listener on the token it has, a host with
/// others in its party, which hands it on all the same, on one the relay hands it as it
/// goes. A host alone closes its room as ever; and closing any other way, nobody goes back.
pub fn closing() {
    if DEMO.load(Ordering::Relaxed) {
        return;
    }
    let updating = crate::update::applying();
    let mut most = Duration::from_millis(1500);
    let mut door = None;
    let said: &AtomicBool = if let Some(f) = following() {
        if updating {
            write_rejoin(&f.room);
        }
        leave();
        &LISTENING_GONE
    } else if HOST_IN.load(Ordering::Relaxed) {
        HANDED.store(false, Ordering::Relaxed);
        *HANDED_TOKEN.lock().unwrap() = None;
        let stay = updating && LISTENERS.load(Ordering::Relaxed) > 0;
        STAY.store(stay, Ordering::Relaxed);
        if stay {
            door = Some(own_room().0.door);
            // (The relay's token, said as it lets go, is waited for too.)
            most = Duration::from_millis(3000);
        }
        hand_over();
        &HANDED
    } else {
        return;
    };
    let began = Instant::now();
    while !said.load(Ordering::Relaxed) && began.elapsed() < most {
        std::thread::sleep(Duration::from_millis(50));
    }
    if let (Some(door), Some(token)) = (door, HANDED_TOKEN.lock().unwrap().take()) {
        write_rejoin(&Room { door, token });
    }
}

/// A host handing its party on asks the relay to stay in it, as a member (see `closing`).
static STAY: AtomicBool = AtomicBool::new(false);

/// The token the relay handed a host that asked to stay in (see `STAY`).
static HANDED_TOKEN: Mutex<Option<String>> = Mutex::new(None);

/// Writes down the party `room` (this noobify's way in as a member) to go back into once
/// started again as another version (see `rejoin`).
fn write_rejoin(room: &Room) {
    if cfg!(test) || !fits_relay(&room.door) || !fits_relay(&room.token) {
        return;
    }
    // (`seq`: it comes back asking by the same id, see `my_by`, and the host does only
    // asks numbered after the last it heard from that id, see `newer`.)
    let r = crate::rejoin::Rejoin { door: room.door.clone(), token: room.token.clone(), from: crate::rejoin::current(), at: crate::rejoin::now_ms(), seq: ASKED.load(Ordering::Relaxed) };
    note(if crate::rejoin::write(&crate::config::dir(), &r) { "closing for an update: back into the party once started again" } else { "closing for an update: couldn't write down the party to go back to" });
}

/// The party to go back into, read as noobify starts (see `rejoin_read`), until the
/// player is there to follow it (`rejoin_go`).
static REJOIN: Mutex<Option<Room>> = Mutex::new(None);

/// Whether noobify started again to go back into a party (see `rejoin`), and isn't in it
/// yet: its recap holds on meanwhile (see `party_log::tick`).
static REJOINING: AtomicBool = AtomicBool::new(false);

pub fn rejoining() -> bool {
    REJOINING.load(Ordering::Relaxed)
}

/// Whether noobify started again to go back into a party (see `rejoin_read`), whether
/// or not it is in it yet: the party's stretch, as noobify left it, isn't over.
static REJOINED: AtomicBool = AtomicBool::new(false);

pub fn rejoined() -> bool {
    REJOINED.load(Ordering::Relaxed)
}

/// As noobify starts, before anything of the party's recap is read: whether it was
/// closed a moment ago to be updated, in a party, and is another version now (see
/// `rejoin`). The file is gone after, whatever it said.
pub fn rejoin_read() {
    let Some(r) = crate::rejoin::take(&crate::config::dir(), &crate::rejoin::current(), crate::rejoin::now_ms()) else { return };
    if !fits_relay(&r.door) || !fits_relay(&r.token) {
        return;
    }
    note(&format!("updated from {}: going back into the party", r.from));
    ASKED.fetch_max(r.seq, Ordering::Relaxed);
    *REJOIN.lock().unwrap() = Some(Room { door: r.door, token: r.token });
    REJOINING.store(true, Ordering::Relaxed);
    REJOINED.store(true, Ordering::Relaxed);
}

/// The player is there: back into the party `rejoin_read` found, on its token, with no
/// knock. A party gone meanwhile (or that won't have this noobify) is let be, unsaid.
fn rejoin_go() {
    if let Some(room) = REJOIN.lock().unwrap().take() {
        follow_as(room, true, crate::remote::player());
    }
}

/// Whether this noobify, listening along, has closed its connection to the room (or has
/// none), for `closing` to wait on.
static LISTENING_GONE: AtomicBool = AtomicBool::new(true);

/// The ids those next in line for host ask by, in the order they came: the members
/// whose noobify can carry a party on, and whom the relay knows by that id.
fn heirs() -> Vec<String> {
    ROSTER.lock().unwrap().iter().filter(|(by, m)| m.lead && !by.is_empty()).map(|(by, _)| by.clone()).collect()
}

/// How a room this noobify hosted isn't its any more.
#[derive(PartialEq)]
enum Moved {
    /// It stood in for the room's own host, who is back.
    Back,
    /// Its key no longer opens the room.
    Elsewhere,
    /// The party ended while it was away.
    Ended,
}

/// This noobify no longer hosts the room it did (see `Moved`). Its own music plays on.
/// Only one that stood in for the room's host, which the relay says is back, listens
/// along again, on the token it came in with: a room this noobify's key no longer
/// opens is not one to follow on its own say (whoever holds it now may be anyone).
fn moved_on(room: Room, how: Moved) {
    note(match how {
        Moved::Back => "the party's own host is back: listening along again",
        Moved::Elsewhere => "the party has another host now",
        Moved::Ended => "the party ended while this one was away",
    });
    if how == Moved::Ended {
        crate::party_log::party_ended();
    }
    let mut own = OWN.lock().unwrap();
    // A room this noobify had already moved on from (a party started on its new one
    // meanwhile, the invite out at its door) leaves that party be.
    let was_own = own.as_ref().is_none_or(|(r, _)| *r == room);
    if was_own {
        *own = None;
    }
    drop(own);
    if was_own {
        LISTENERS.store(0, Ordering::Relaxed);
        REQUESTS.lock().unwrap().retain(|r| r.discord);
        party_over();
    }
    match how {
        Moved::Back if fits_relay(&room.token) => {
            say("The party's host is back, so you're listening along again");
            follow(room);
        }
        Moved::Back | Moved::Elsewhere => say("Your party carried on with another host while you were away"),
        Moved::Ended => {}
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
    /// Who they are in this party whatever its role or connection: the same as its host,
    /// as a member, and back after a restart (see `who_secret`); empty from an older
    /// noobify, which says nothing of it. Can't be used to speak as them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub who: String,
}

// What a member says of how the room's song plays for them, under their name.
pub const PLAYING: &str = "Playing";
pub const GETTING_READY: &str = "Getting the song ready";
/// (In these words since 0.4.5, which older noobifys say too.)
pub const STOOD_IN: &str = "Playing from SoundCloud";
pub const CANT: &str = "Can't play this one";
/// An older listener's word for a song from the host's own files, which it couldn't
/// hear (a song of someone's files is now played from each one's own copy, or is `CANT`).
pub const HOST_ONLY: &str = "A song from the host's PC, which only they can hear";

/// A member's state as short as a row of the party's view has room for at its narrowest.
/// (What is sent stays as it is: other noobifys know those words.)
pub fn status_short(status: &str) -> &str {
    match status {
        GETTING_READY => "Getting ready",
        STOOD_IN => "On SoundCloud",
        CANT => "Can't play this",
        HOST_ONLY => "Host's own file",
        said => said,
    }
}

/// A member's state in a few more words, for when the pointer rests on them.
pub fn status_in_full(status: &str) -> Option<&'static str> {
    match status {
        PLAYING => Some("the song is playing for them, in time with the party"),
        GETTING_READY => Some("their noobify is getting the song ready: it plays for them in a moment"),
        STOOD_IN => Some("YouTube is limiting their PC for a while, so the song plays for them from SoundCloud"),
        CANT => Some("the song won't play on their PC (no copy of it found there, or YouTube limiting it); they hear the next one"),
        HOST_ONLY => Some("the song is a file on the host's PC, which only the host can hear"),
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
    // A showcase plays nothing but looks as if it does (its visualiser moves), so its
    // demo party's host is playing too, as everyone else in it is.
    if crate::showcase() && DEMO.load(Ordering::Relaxed) {
        return PLAYING.into();
    }
    let Some(player) = crate::remote::player() else { return String::new() };
    let s = player.state.locked();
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
    /// Its own name, if its host gave it one (see `room_name`).
    pub title: Option<String>,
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

/// This noobify's secret for who it is in the party at `door`: the same whenever it is
/// in that party (its host, a member, back after a restart), another in each party, and
/// known to nobody but the party's host, who is told it in a hello and keeps only
/// `public_id` of it. Made with this install's own secret (see `salt`), which never
/// leaves this PC.
fn who_secret(door: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::new().chain_update(salt()).chain_update(b"noobify who ").chain_update(door.as_bytes()).finalize();
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The id this noobify asks by, listening along in `room` on its token: the same every
/// time it comes in on that token (having left and come back, as the room's host that
/// stood in and listens along again, started again after an update), since the relay
/// lets a member's token in only as the one who first came in on it; another for each
/// room and each token. Made with this install's own secret (see `salt`), so the token
/// alone, in someone else's hands, doesn't give it.
fn my_by(room: &Room) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::new().chain_update(salt()).chain_update(b"noobify by ").chain_update(room.door.as_bytes()).chain_update(b" ").chain_update(room.token.as_bytes()).finalize();
    hash[..12].iter().map(|b| format!("{b:02x}")).collect()
}

/// A `who` from the room: what `public_id` makes, or nothing.
fn clean_who(s: &str) -> String {
    if s.len() == 12 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) { s.to_owned() } else { String::new() }
}

/// Who this noobify is in the party it is in now (see `who_secret`), as the party knows it.
pub fn my_who() -> String {
    public_id(&who_secret(&room().door))
}

/// Who someone is in the party this noobify is in, whatever their role and connection
/// (see `Member::who`), from the id the party knows them by now (`HOST`, a member's id,
/// this noobify's own): what a recap keeps them by. Someone this noobify can't tell (on
/// an older noobify, or no longer in the party) goes by that id as it is.
pub fn who_of(id: &str) -> String {
    let following = following();
    let me = following.as_ref().map_or_else(|| HOST.to_owned(), |f| public_id(&f.by));
    if id == me {
        return my_who();
    }
    let found = if following.is_some() {
        let party = ROOM_PARTY.lock().unwrap();
        party.as_ref().and_then(|p| std::iter::once(&p.host).chain(&p.members).find(|m| m.id == id).map(|m| m.who.clone()))
    } else {
        ROSTER.lock().unwrap().iter().find(|(_, m)| m.id == id).map(|(_, m)| m.who.clone())
    };
    found.filter(|w| !w.is_empty()).unwrap_or_else(|| id.to_owned())
}

/// Who this noobify is to the party it listens along in (see `public_id`), if it does.
#[cfg(feature = "e2e")]
pub fn my_public_id() -> Option<String> {
    following().map(|f| public_id(&f.by))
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

/// The name the listener chose, if they chose one (not the "A friend" a party says of
/// one who didn't).
pub(crate) fn my_chosen_name() -> Option<String> {
    let me = ME.lock().unwrap().clone();
    (!me.trim().is_empty()).then_some(me)
}

pub(crate) fn my_name() -> String {
    let me = ME.lock().unwrap().clone();
    if me.trim().is_empty() { "A friend".to_owned() } else { me }
}

/// A name as a party shows it: one line, not too long.
fn clean_name(s: &str) -> String {
    clean(s, 32)
}

/// Text from the room (a name, a song's title, what someone says of their playing), as
/// one line a person can read, `most` characters at most: nothing invisible that would
/// hide or turn around what is around it (right-to-left overrides and isolates,
/// zero-width spaces and joiners, word joiners: Unicode's format characters), nothing
/// drawn as nothing at all, and none of the private characters, which noobify's own
/// font draws as its icons (the host's crown among them). A joiner between two emoji,
/// which makes them one, stays. The relay cleans names the same way (relay/src/clean.js).
pub fn clean(s: &str, most: usize) -> String {
    let chars: Vec<char> = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '\u{200d}' {
            // Kept only between emoji (and what is drawn on them, as a colour).
            let before = chars[..i].iter().rev().find(|c| !is_mark(**c));
            if before.is_some_and(|c| pictograph(*c)) && chars.get(i + 1).is_some_and(|c| pictograph(*c)) {
                out.push(c);
            }
            continue;
        }
        if invisible(c) || c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(c);
    }
    out.trim_end().chars().take(most).collect::<String>().trim_end().to_owned()
}

/// Whether `c` is one `clean` takes out: a control or format character, a private one,
/// or one drawn as nothing.
fn invisible(c: char) -> bool {
    let n = c as u32;
    c.is_control()
        // Unicode's format characters (Cf), all of them.
        || matches!(n, 0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x890..=0x891 | 0x8e2 | 0x180e | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2064 | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb | 0x110bd | 0x110cd | 0x13430..=0x1343f | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0001 | 0xe0020..=0xe007f)
        // Lines and paragraphs apart, and what draws as nothing.
        || matches!(n, 0x2028 | 0x2029 | 0x34f | 0x115f | 0x1160 | 0x17b4 | 0x17b5 | 0x3164 | 0xffa0)
        // Private use.
        || matches!(n, 0xe000..=0xf8ff | 0xf0000..=0xffffd | 0x100000..=0x10fffd)
}

/// Whether `c` is drawn on the one before it (an accent, an emoji's colour or style).
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0xfe00..=0xfe0f | 0x1f3fb..=0x1f3ff | 0x20d0..=0x20ff)
}

/// Whether `c` is an emoji's picture, roughly as Unicode's pictographs are.
fn pictograph(c: char) -> bool {
    matches!(c as u32, 0x2600..=0x27bf | 0x2b00..=0x2bff | 0x1f000..=0x1faff | 0x2190..=0x21ff | 0x2300..=0x23ff | 0xa9 | 0xae | 0x203c | 0x2049 | 0x2122 | 0x2139)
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

/// Whether everyone in this noobify's own party may skip, pause, jump and change the
/// queue's order, not only its host (anyone may add songs either way). On in each new
/// party; its host can turn it off for that party.
static OPEN: AtomicBool = AtomicBool::new(true);

/// Whether everyone steers this noobify's own party (see `OPEN`).
pub fn party_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// Lets everyone in this noobify's own party steer it, or only its host.
pub fn set_party_open(open: bool) {
    OPEN.store(open, Ordering::Relaxed);
    // (Said to the room at once: see `now_due`.)
    WAKE.notify_one();
    crate::remote::repaint();
}

// ---- The party's invite link: who comes straight in ----
//
// The invite link this noobify hands out for its own party (`invite_link`) carries a
// pass besides the room's door: random, made here, and kept only in memory and only for
// the party's life (a new room has a new one). A knock that brings it (the link opened,
// or an older noobify's Discord Join, whose secret carries it: see `read_join_secret`) is let in at once while
// the party's settings say so ("Who your invite link lets in") (`STRAIGHT_IN`, the default), with nobody
// asked; set to ask first, it is asked about as any other. A knock without it (a door
// read off someone's public status, an older noobify's) is always asked about. The relay
// only hands the pass on to the host with the knock, and keeps nothing of it: this
// noobify alone says whether it is the party's. "Make a new link" makes a new one, and links
// with the old one are asked about from then on.

/// This noobify's party's pass, with the door of the room it is for.
static PASS: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Whether a knock with the pass comes straight in ("Anyone with the link"), or is asked
/// about ("Ask me first"). Straight in in each new party.
static STRAIGHT_IN: AtomicBool = AtomicBool::new(true);

/// Accepts given on Discord to an Ask to Join while the party asks first, each to be
/// used once, a little while, by the knock that follows it: the friend's Join, which
/// Discord sends on the accept, carries the pass, and isn't asked about a second time.
static GRANTED: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

/// How long an accept on Discord waits for the friend's Join to knock.
const GRANT_FOR: Duration = Duration::from_secs(120);

/// What the passes look like: as a URL takes them, and as the relay hands them on.
fn fits_pass(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The pass for this noobify's own room, made now if it has none (or one for an older
/// room). `None` while it listens along in someone else's party: their pass is theirs.
pub fn invite_pass() -> Option<String> {
    if following().is_some() {
        return None;
    }
    let door = own_room().0.door;
    let mut pass = PASS.lock().unwrap();
    Some(match &*pass {
        Some((d, p)) if *d == door => p.clone(),
        _ => pass.insert((door, random_id(24))).1.clone(),
    })
}

/// "Make a new link": a new pass for this noobify's party, so links with the old one are
/// asked about from now on (and its Discord Join carries the new one).
pub fn reset_link() {
    if following().is_some() {
        return;
    }
    *PASS.lock().unwrap() = None;
    GRANTED.lock().unwrap().clear();
    note("made a new invite link");
    crate::remote::repaint();
}

/// Whether a knock with this party's pass comes straight in (see `STRAIGHT_IN`).
pub fn link_joins_straight() -> bool {
    STRAIGHT_IN.load(Ordering::Relaxed)
}

/// "Who your invite link lets in": anyone with the link, or ask first.
pub fn set_link_joins_straight(on: bool) {
    STRAIGHT_IN.store(on, Ordering::Relaxed);
    if on {
        GRANTED.lock().unwrap().clear();
    }
    crate::remote::repaint();
}

/// Whether `pass` is this noobify's party's, as it stands (one never made is nobody's).
fn is_our_pass(pass: Option<&str>) -> bool {
    let Some(pass) = pass.filter(|p| fits_pass(p)) else { return false };
    let door = own_room().0.door;
    PASS.lock().unwrap().as_ref().is_some_and(|(d, p)| *d == door && same_secret(p, pass))
}

/// `a == b`, in the same time whatever of them is alike.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// A Join secret, as an older noobify's status carries one: the door and the pass.
#[cfg(test)]
fn secret_for(door: &str, pass: &str) -> String {
    format!("{door}.{pass}")
}

/// The door and pass in a Join secret `join_secret` made; `None` for anything else.
pub fn read_join_secret(secret: &str) -> Option<(String, String)> {
    let (door, pass) = secret.split_once('.')?;
    (fits_relay(door) && fits_pass(pass)).then(|| (door.to_owned(), pass.to_owned()))
}

/// What becomes of a knock at this noobify's own party.
#[derive(Debug, PartialEq)]
enum Knocked {
    /// Turned down unasked: by someone blocked in this party.
    No,
    /// The host is asked.
    Ask,
    /// Let in at once: it brought the party's pass.
    In,
}

/// What becomes of a knock: by a name blocked in this party (`blocked`), turned down
/// whatever it brings; by one put out of it (`put_out`), asked about though it brings
/// the pass; with the pass (`pass`), let in while the party lets the link in straight
/// (`straight`), or the host just accepted the friend on Discord (`granted`); else asked.
fn on_knock(blocked: bool, put_out: bool, pass: bool, straight: bool, granted: bool) -> Knocked {
    if blocked {
        Knocked::No
    } else if pass && !put_out && (straight || granted) {
        Knocked::In
    } else {
        Knocked::Ask
    }
}

/// Takes one accept given on Discord lately (see `GRANTED`), if there is one.
fn take_grant() -> bool {
    let mut granted = GRANTED.lock().unwrap();
    granted.retain(|at| at.elapsed() < GRANT_FOR);
    granted.pop().is_some()
}

/// Starts a party: this noobify holds its room for friends to join, though it isn't
/// sharing on Discord, whether anything plays or not.
pub fn start_party() {
    STARTED.store(true, Ordering::Relaxed);
    keep_hosting();
    crate::remote::repaint();
}

/// What a host leaving its party tells the relay (`stay`: asking to be back in it as a
/// member, going for an update, see `closing`), and whether the party ends with it:
/// with no `heir` to carry it on it does, and its recap offers no way back to it.
fn hand_message(stay: bool, heir: bool) -> (Value, bool) {
    (if stay { json!({"hand": true, "rejoin": true}) } else { json!({"hand": true}) }, !heir)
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
    let who = public_id(&who_secret(&own_room().0.door));
    Party { host: Member { id: HOST.into(), name: my_name(), status: own_status(), lead: true, who }, members, unnamed, open: party_open(), me: HOST.into(), title: party_title() }
}

/// The party as the room is told it with each song.
/// (`title`: its name, only when it has one: an older noobify pays it no mind.)
fn party_shared() -> Value {
    party_json(&own_party())
}

fn party_json(p: &Party) -> Value {
    let mut shared = json!({"host": p.host, "members": p.members, "open": p.open});
    if let Some(title) = &p.title {
        shared["title"] = json!(title);
    }
    shared
}

/// The party as a listener reads it from its host's word (`None`: an older host).
/// Everyone may steer unless the host says only they do (`"open": false`): a host that
/// says nothing of it lets everyone, as an older host does (see `may_steer`).
fn party_heard(v: &Value, listeners: usize, me: &str) -> Option<Party> {
    let host = serde_json::from_value::<Member>(v["host"].clone()).ok()?;
    let mut members: Vec<Member> = v["members"].as_array()?.iter().filter_map(|m| serde_json::from_value(m.clone()).ok()).take(MOST_IN_A_PARTY).collect();
    for m in &mut members {
        (m.name, m.status, m.who) = (clean_name(&m.name), clean(&m.status, 60), clean_who(&m.who));
    }
    let host = Member { id: HOST.into(), name: clean_name(&host.name), status: clean(&host.status, 60), lead: false, who: clean_who(&host.who) };
    let unnamed = listeners.saturating_sub(members.len());
    let title = v["title"].as_str().and_then(clean_title);
    Some(Party { host, members, unnamed, open: v["open"].as_bool().unwrap_or(true), me: me.to_owned(), title })
}

/// Discord's parties, and the relay's rooms, hold ten: the host and nine.
pub const MOST_IN_A_PARTY: usize = 9;

/// A listener's hello, heard by the host: they are in the party (or say something new
/// of their playing). Whether they are new to it, and so to be handed the pictures; and
/// whether they sent a picture, for the room to see.
fn hello(ask: &Value) -> (bool, bool) {
    let Some(by) = ask["by"].as_str() else { return (false, false) };
    let name = clean_name(ask["name"].as_str().unwrap_or_default());
    let status = clean(ask["st"].as_str().unwrap_or_default(), 60);
    let id = public_id(by);
    // (A picture of null: they took theirs away.)
    let pictured = ask.get("pic").is_some();
    if pictured {
        face_later(&id, ask["pic"].as_str(), true);
    }
    // One that starts songs together with the host, and the song it has ready to.
    if ask["sync"] == true {
        let ready: String = ask["ready"].as_str().unwrap_or_default().chars().take(300).collect();
        let mut synced = SYNCED.lock().unwrap();
        match synced.iter_mut().find(|(b, _)| b == by) {
            Some((_, was)) => *was = ready,
            None => synced.push((by.to_owned(), ready)),
        }
        drop(synced);
        WAKE.notify_one();
    }
    let mut roster = ROSTER.lock().unwrap();
    // (Who they are in the party, from the secret only their noobify has for it: see
    // `who_secret`. An older noobify says nothing of it.)
    let who = ask["who"].as_str().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(public_id).unwrap_or_default();
    let member = Member { id: id.clone(), name: if name.is_empty() { "A friend".into() } else { name }, status, lead: ask["lead"] == true, who: who.clone() };
    let full = roster.len() >= MOST_IN_A_PARTY;
    // (Someone in a party this noobify took over, known so far by the id the room
    // knows them by: in their place, now by the id they ask by too. And someone back
    // on a new connection (noobify started again, or a connection the relay hasn't seen
    // go yet): the same one, in their place, not a second of them.)
    let new = match roster.iter_mut().find(|(b, m)| b == by || (b.is_empty() && m.id == id) || (!who.is_empty() && m.who == who)) {
        Some((b, m)) => {
            let was = std::mem::take(&mut m.id);
            (*b, *m) = (by.to_owned(), member);
            // What they added is still theirs, under the id they go by now.
            if was != id {
                ADDED.lock().unwrap().iter_mut().filter(|(_, a)| *a == was).for_each(|(_, a)| a.clone_from(&id));
                let mut list = LIST.lock().unwrap();
                if list.0 == was {
                    list.0.clone_from(&id);
                }
            }
            false
        }
        None if !full => {
            roster.push((by.to_owned(), member));
            true
        }
        None => false,
    };
    drop(roster);
    crate::party_chat::hello(&id, &who);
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
        // One put out before they were named: now they can be.
        let mut removing = REMOVING.lock().unwrap();
        if let Some(i) = removing.iter().position(|(r, _)| *r == id) {
            let (_, block) = removing.remove(i);
            OUTBOX.lock().unwrap().push(json!({"remove": by, "block": block}));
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

/// Whether this noobify's party is the demo's, whose friends aren't really there.
pub(crate) fn demo() -> bool {
    DEMO.load(Ordering::Relaxed)
}

/// Says `msg` to one member of the party (`to`, their id in it) through the room: the
/// relay hands it to them alone, saying who it is from (see "pass" in
/// relay/src/index.js). An older noobify, or relay, pays it no mind. False when this
/// noobify is in no party, or not in its room just now.
pub(crate) fn pass(to: &str, msg: Value) -> bool {
    let out = json!({"pass": msg, "to": to});
    if let Some(f) = following() {
        return !LISTENING_GONE.load(Ordering::Relaxed) && f.asks.send(out).is_ok();
    }
    if !started() || !HOST_IN.load(Ordering::Relaxed) {
        return false;
    }
    OUTBOX.lock().unwrap().push(out);
    true
}

/// `--demo --party`: a party hosted here to look at, with friends in it who aren't
/// really there: three who said who they are (two with pictures; one playing from
/// SoundCloud, one getting the song ready), one on an older noobify, someone knocking,
/// and songs in the queue (`coming`, by uri) added by them. A showcase set with a
/// `party` has its own made-up friends instead, every one named and with their picture
/// (see `ShowSet`).
pub fn demo_party(coming: Vec<String>) {
    DEMO.store(true, Ordering::Relaxed);
    STARTED.store(true, Ordering::Relaxed);
    let set = crate::show_set().filter(|s| !s.party.is_empty());
    let mut friends: Vec<(String, String, &str, Option<Vec<u8>>)> = match set {
        Some(set) => set.party.iter().enumerate().map(|(i, f)| (format!("demofriend{i:04}"), f.name.clone(), show_status(&f.status), crate::show_bytes(&f.picture).and_then(|b| crate::profile::shrunk(&b, u32::MAX)))).collect(),
        None => demo_friends(),
    };
    // (`--party arrive`: they come in one by one instead, see `demo_tick`. `--party
    // member`: the party is the first friend's, listened along in here. `--party calm`:
    // nobody knocks. `--party three`: nor is there anyone but the host and two friends.)
    let how = crate::args::all().skip_while(|a| a != "--party").nth(1).unwrap_or_default();
    let arrive = how == "arrive";
    let three = how == "three";
    if three {
        friends.truncate(2);
    }
    if how == "member" {
        demo_member(friends);
        return;
    }
    // The demo's own party has one more, on an older noobify, who says no name.
    LISTENERS.store(if arrive { 0 } else { friends.len() + usize::from(set.is_none() && !three) }, Ordering::Relaxed);
    let mut members = Vec::new();
    for (by, name, status, picture) in &friends {
        let id = public_id(by);
        keep_face(&id, picture.clone());
        members.push((by.clone(), Member { id, name: name.clone(), status: (*status).into(), lead: true, ..Default::default() }));
    }
    for (uri, (by, ..)) in coming.iter().skip(1).step_by(2).zip(friends.iter().cycle()) {
        added(uri, &public_id(by));
    }
    let knock = set.map(|s| s.knock.clone()).filter(|k| !k.is_empty()).unwrap_or_else(|| "M1LO".into());
    let mut roster = ROSTER.lock().unwrap();
    roster.clear();
    if arrive {
        *DEMO_COMING.lock().unwrap() = Some((members, knock));
        return;
    }
    roster.extend(members);
    drop(roster);
    if how != "calm" && !three {
        asked_to_join(Request::new("demo-knock", &knock, false));
    }
}

/// `--demo --party member`: listening along in the first of `friends`' party, the
/// others in it too and only its host steering it. Nobody is really there: the room is
/// followed by no connection, and what is asked of its host goes nowhere.
fn demo_member(friends: Vec<(String, String, &'static str, Option<Vec<u8>>)>) {
    STARTED.store(false, Ordering::Relaxed);
    let mut named = Vec::new();
    for (by, name, status, picture) in &friends {
        let id = public_id(by);
        keep_face(&id, picture.clone());
        named.push(Member { id, name: name.clone(), status: (*status).into(), lead: true, ..Default::default() });
    }
    let by = "demome000000".to_owned();
    let me = Member { id: public_id(&by), name: my_name(), status: PLAYING.into(), lead: true, ..Default::default() };
    *MY_STATUS.lock().unwrap() = PLAYING.into();
    let mut members = named.split_off(1.min(named.len()));
    let host = named.pop().unwrap_or_default();
    members.insert(0, me.clone());
    let listeners = Arc::new(AtomicUsize::new(members.len()));
    let title = crate::args::all().skip_while(|a| a != "--party-title").nth(1).and_then(|t| clean_title(&t));
    *ROOM_PARTY.lock().unwrap() = Some(Party { host, members, unnamed: 0, open: false, me: me.id, title });
    let room = Room { door: "demodoor0000000000".into(), token: "demotoken000000000".into() };
    let follow = Follow { room, listeners, stop: Default::default(), ctl: Arc::new(AtomicBool::new(true)), playing: Default::default(), song: Default::default(), by, asks: tokio::sync::mpsc::unbounded_channel().0, rejoin: false };
    *FOLLOWING.lock().unwrap() = Some(follow);
}

/// `--party arrive`'s friends still to come in, and who knocks once they're all in.
static DEMO_COMING: Mutex<Option<(Vec<(String, Member)>, String)>> = Mutex::new(None);

/// `--party arrive`, each frame (`t`: the second of the recording, see `record`): from
/// second 1 a friend comes in every second and a half, and after them someone knocks.
pub fn demo_tick(t: f32) {
    let mut coming = DEMO_COMING.lock().unwrap();
    let Some((members, knock)) = coming.as_mut() else { return };
    let mut roster = ROSTER.lock().unwrap();
    let due = ((t - 1.0) / 1.5).floor();
    if due < roster.len() as f32 {
        return;
    }
    if members.is_empty() {
        asked_to_join(Request::new("demo-knock", knock, false));
        *coming = None;
        return;
    }
    roster.push(members.remove(0));
    LISTENERS.store(roster.len(), Ordering::Relaxed);
    crate::remote::repaint();
}

/// `--offscreen --fake-ask <name>`: a test run is asked to let `name` listen along, as
/// a knock would, beside `--party`'s own.
pub fn fake_ask(name: &str) {
    if crate::offscreen() {
        asked_to_join(Request::new(&format!("fake-{}", clean_name(name)), &clean_name(name), false));
    }
}

/// `--offscreen --fake-knock <song>`: a test run waits to be let into a party playing
/// `song`, as a link's knock does, knocking nowhere.
pub fn fake_knock(song: &str) {
    if crate::offscreen() {
        *KNOCKING.lock().unwrap() = Some(("fake-knock".into(), clean(song, 80), Arc::new(AtomicBool::new(false))));
    }
}

/// How the song plays for a showcase friend, from the word their entry has for it.
fn show_status(word: &str) -> &'static str {
    match word {
        "soundcloud" => STOOD_IN,
        "ready" => GETTING_READY,
        _ => PLAYING,
    }
}

/// The demo party's own friends: by, name, how it plays for them, picture.
fn demo_friends() -> Vec<(String, String, &'static str, Option<Vec<u8>>)> {
    let picture = |a: [u8; 3], b: [u8; 3]| {
        let img = image::RgbImage::from_fn(64, 64, |x, y| {
            let t = (x + y) as f32 / 126.0;
            image::Rgb([0, 1, 2].map(|i| (a[i] as f32 * (1.0 - t) + b[i] as f32 * t) as u8))
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        crate::profile::shrunk(&png, 128)
    };
    // (Names as people pick them, in the order they came in: never real people's.)
    let friends = [("demojas000001", "jas \u{1f319}", PLAYING, Some(([255, 120, 90], [120, 40, 200]))), ("demotobi00002", "tobiii", STOOD_IN, Some(([40, 200, 160], [20, 60, 140]))), ("demonood00003", "noodle", GETTING_READY, None)];
    friends.into_iter().map(|(by, name, status, colours)| (by.to_owned(), name.to_owned(), status, colours.and_then(|(a, b)| picture(a, b)))).collect()
}

/// The party is over for this host: nobody is in it, nothing was added by anyone.
fn party_over() {
    crate::party_chat::over();
    ROSTER.lock().unwrap().clear();
    ADDED.lock().unwrap().clear();
    BLOCKED.lock().unwrap().clear();
    BLOCKED_IDS.lock().unwrap().clear();
    PUT_OUT.lock().unwrap().clear();
    REMOVING.lock().unwrap().clear();
    ADDS.lock().unwrap().clear();
    FACES_FOR.fetch_add(1, Ordering::Relaxed);
    *FACES.lock().unwrap() = None;
    SYNCED.lock().unwrap().clear();
    STARTED.store(false, Ordering::Relaxed);
    OPEN.store(true, Ordering::Relaxed);
    TITLE.lock().unwrap().clear();
    // (The pass goes with the party: a new room has a new one.)
    *PASS.lock().unwrap() = None;
    STRAIGHT_IN.store(true, Ordering::Relaxed);
    GRANTED.lock().unwrap().clear();
    // (Nor is a hand-over of this party's told to, or placed by, the next.)
    forget_mix();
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
        face_later(id, f["pic"].as_str(), false);
    }
}

/// Which party the pictures being read are for: a new one once the party is over, so
/// a picture read after it isn't kept for the next.
static FACES_FOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A picture from the room (`pic`, as text; `None`: they have none), read and kept for
/// the member `id` on a thread of its own, never on the room's: whatever was sent, the
/// connection isn't held up reading it (see `profile::shrunk`, which reads only small
/// JPEGs and PNGs, and only once their size is known). `hand_on`: the host then hands
/// it on to the room. Pictures sent faster than they are read are let go.
fn face_later(id: &str, pic: Option<&str>, hand_on: bool) {
    type Job = (String, Option<String>, bool, u64);
    static JOBS: std::sync::OnceLock<std::sync::mpsc::SyncSender<Job>> = std::sync::OnceLock::new();
    let jobs = JOBS.get_or_init(|| {
        let (jobs, todo) = std::sync::mpsc::sync_channel::<Job>(2 * (MOST_IN_A_PARTY + 1));
        crate::pool::spawn(move || {
            for (id, pic, hand_on, party) in todo {
                let pic = pic.as_deref().and_then(unbase64).and_then(|b| crate::profile::shrunk(&b, 128));
                if FACES_FOR.load(Ordering::Relaxed) != party {
                    continue;
                }
                keep_face(&id, pic);
                if hand_on {
                    OUTBOX.lock().unwrap().extend(faces_for(None, Some(&id)));
                }
                crate::remote::repaint();
            }
        });
        jobs
    });
    // (Only what could be a picture is passed on at all.)
    let pic = pic.filter(|p| p.len() <= crate::profile::MOST_BYTES * 2).map(str::to_owned);
    if jobs.try_send((id.to_owned(), pic, hand_on, FACES_FOR.load(Ordering::Relaxed))).is_err() {
        note("pictures came faster than they could be read: one let go");
    }
}

/// Who added each song to the host's queue that a member of the party added (a song
/// not here is the host's own), newest last: the songs' uris, as the queue knows its
/// songs by. A few hundred at most.
static ADDED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Who played the list the host's party plays from (a member's id, or the host's),
/// and the number of the ask they played it by (the host's own: 0). A member sends
/// more of their list only while it is still the party's (see `Listening::list_more`).
static LIST: Mutex<(String, u64)> = Mutex::new((String::new(), 0));

/// The host played a list itself, in its party: the party plays from the host's list.
pub fn host_listed(tracks: &[Track]) {
    *LIST.lock().unwrap() = (HOST.to_owned(), 0);
    let mut all = ADDED.lock().unwrap();
    all.retain(|(u, _)| !tracks.iter().any(|t| t.uri == *u));
}

fn added(uri: &str, by: &str) {
    let mut all = ADDED.lock().unwrap();
    all.retain(|(u, _)| u != uri);
    all.push((uri.to_owned(), by.to_owned()));
    let extra = all.len().saturating_sub(300);
    all.drain(..extra);
}

/// Who in the party added the song `uri` to its queue: a member's id, or the host's.
/// For the host's own queue; a listener's comes with the room's (`room_queue`).
/// (Someone's file goes by its name in the party: see `shared_uri`.)
pub fn added_by(uri: &str) -> String {
    let shared = shared_uri(uri);
    ADDED.lock().unwrap().iter().rev().find(|(u, _)| *u == uri || *u == shared).map_or_else(|| HOST.to_owned(), |(_, by)| by.clone())
}

/// Who in the party picked its song playing here (`uri`, as the player has it): a
/// member's id, or the host's. Listening along, as the host last said (an older host
/// doesn't: its own, then).
pub fn picked_by(uri: &str) -> String {
    if following().is_none() {
        return added_by(uri);
    }
    let now = NOW_BY.lock().unwrap().clone();
    picked(&shared_uri(uri), (&now.0, &now.1), room_queue().as_deref())
}

/// `picked_by`, listening along: who picked the song `uri` (as the room names it) by
/// the room's word of its song (`now`: the song, and who picked it), or, for a song
/// blended into here a moment before the room says it plays (see `PartyMixCue`), by the
/// room's queue, where it is still the next to come with who added it. Else the host's.
fn picked(uri: &str, now: (&str, &str), queue: Option<&[(Track, String)]>) -> String {
    if now.0 == uri {
        return if now.1.is_empty() { HOST.to_owned() } else { now.1.to_owned() };
    }
    queue.and_then(|q| q.first()).filter(|(t, by)| t.uri == uri && !by.is_empty()).map_or_else(|| HOST.to_owned(), |(_, by)| by.clone())
}

/// The room's song as the host last said it, and who picked it (see `picked_by`).
static NOW_BY: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// The party's song playing here (`t`, as the player has it), as the room knows it: a
/// file of this PC's, or one found here for someone's file, goes by that file's name in
/// the party (see `shareable`).
pub fn room_song(t: &Track) -> Track {
    if let Some(stands) = standing_for(&t.uri) {
        return stands;
    }
    if crate::link::playable(&t.uri) || is_private(&t.uri) || t.uri.is_empty() {
        return t.clone();
    }
    Track { uri: shared_uri(&t.uri), ..t.clone() }
}

/// Whether the party is the demo's, made up (see `demo_party`).
pub fn is_demo() -> bool {
    DEMO.load(Ordering::Relaxed)
}

/// Whether an ask is one that steers the party (rather than adding to it): only the
/// host's to make unless they let everyone.
fn steers(what: &str) -> bool {
    matches!(what, "play" | "pause" | "seek" | "next" | "prev" | "song" | "move" | "drop")
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes written as text, for a picture in a message (standard base64).
pub(crate) fn base64(bytes: &[u8]) -> String {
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
pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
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

/// The door knocked at while waiting for an answer, what the link said plays there,
/// and how to stop waiting.
static KNOCKING: Mutex<Option<(String, String, Arc<AtomicBool>)>> = Mutex::new(None);

/// Why the last knock didn't get in, and when that was said (see `knock_said`).
static KNOCK_SAID: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Whether this noobify is waiting to be let in somewhere.
pub fn knocking() -> bool {
    KNOCKING.lock().unwrap().is_some()
}

/// While waiting to be let in: what the link said plays in that party (empty if it
/// didn't say).
pub fn knocking_for() -> Option<String> {
    KNOCKING.lock().unwrap().as_ref().map(|(_, song, _)| song.clone())
}

/// Stops waiting to be let in.
pub fn stop_knocking() {
    if let Some((.., stop)) = KNOCKING.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Why the last knock didn't get in (turned down, no answer, the party gone), for a
/// little while after.
pub fn knock_said() -> Option<String> {
    KNOCK_SAID.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(15)).map(|(why, _)| why.clone())
}

/// The listener has read `knock_said`.
pub fn forget_knock_said() {
    *KNOCK_SAID.lock().unwrap() = None;
}

/// Asks the host of the room at `door` to let this noobify listen along, by the name
/// it goes by, and follows the room once let in: a `noobify://along` link opened,
/// from the "Ask to listen along" button on a friend's page, which is the listener's
/// say. `song`: what the link says plays there, to say which party it is. `pass`: the
/// invite link's (see `PASS`), or empty, handed to the host with the knock, which lets
/// it in at once if it is the party's. A link for the door already knocked at is that
/// same knock (a page clicked twice). From a party of this noobify's own, by way of
/// `enter`.
pub fn knock(door: &str, song: &str, pass: &str) {
    enter(Into::Knock { door: door.to_owned(), song: clean(song, 80), pass: pass.to_owned() });
}

/// Whether a knock at `door` would knock (see `knock`): not at a door that isn't one,
/// this noobify's own, one it is in, or one it is knocking at already.
fn knocks_at(door: &str) -> bool {
    fits_relay(door) && door != own_room().0.door && !following().is_some_and(|f| f.room.door == door) && !KNOCKING.lock().unwrap().as_ref().is_some_and(|(d, ..)| d == door)
}

fn knock_now(door: &str, song: &str, pass: &str) {
    if !knocks_at(door) {
        return;
    }
    stop_knocking();
    forget_knock_said();
    let stop = Arc::new(AtomicBool::new(false));
    *KNOCKING.lock().unwrap() = Some((door.to_owned(), clean(song, 80), stop.clone()));
    crate::remote::repaint();
    // (A test asks no relay.)
    if cfg!(test) {
        return;
    }
    let door = door.to_owned();
    let pass = if fits_pass(pass) { pass.to_owned() } else { String::new() };
    crate::pool::spawn(move || {
        let said = knock_at(&door, &pass, &stop);
        let mut k = KNOCKING.lock().unwrap();
        if k.as_ref().is_some_and(|(d, ..)| *d == door) {
            *k = None;
        }
        drop(k);
        match said {
            Ok(token) if !stop.load(Ordering::Relaxed) => follow(Room { door, token }),
            Ok(_) => {}
            Err(why) if !stop.load(Ordering::Relaxed) => *KNOCK_SAID.lock().unwrap() = Some((why.to_owned(), Instant::now())),
            Err(_) => {}
        }
        crate::remote::repaint();
    });
}

/// The door and pass (empty when it has none) of a party's invite link, as pasted in
/// the search box: `<site>/p/<door>?k=<pass>`, on noobify's site (or a local relay's, `NOOBIFY_RELAY`).
/// `None` for anything else.
pub fn party_link(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let site = site();
    let rest = [site.as_str(), "https://noobify.xyz", "https://www.noobify.xyz"].iter().find_map(|s| text.strip_prefix(s))?;
    let rest = rest.strip_prefix("/p/")?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let door = path.split('#').next().unwrap_or_default().trim_end_matches('/');
    if !fits_relay(door) {
        return None;
    }
    let query = query.split('#').next().unwrap_or_default();
    let pass = query.split('&').find_map(|p| p.strip_prefix("k=")).filter(|k| fits_pass(k)).unwrap_or_default();
    Some((door.to_owned(), pass.to_owned()))
}

// ---- Into another party, from one's own ----
//
// Every way into someone else's party (a link opened, one pasted in the search box,
// Discord's Join) comes through `enter`. From a party this noobify hosts, alone in it,
// that party ends first; with others in it, the host is asked first whether to hand it
// on (see `join_asked`), and nothing changes until they say yes.

/// A way into someone else's party: a knock at its door, or (an older host's Discord
/// Join) its room, followed straight in.
#[derive(Clone, Debug, PartialEq)]
pub enum Into {
    Knock { door: String, song: String, pass: String },
    Follow(Room),
}

/// What going into another party does to the party this noobify hosts.
#[derive(Debug, PartialEq)]
enum WayIn {
    /// None hosted: straight in.
    Straight,
    /// Alone in it: it ends, then in.
    EndOwn,
    /// Others in it: the host is asked first.
    AskFirst,
}

/// `hosting`: whether this noobify has a party of its own on; `listeners`, how many are
/// in it with it.
fn way_in(hosting: bool, listeners: usize) -> WayIn {
    match (hosting, listeners) {
        (false, _) => WayIn::Straight,
        (true, 0) => WayIn::EndOwn,
        (true, _) => WayIn::AskFirst,
    }
}

/// The way in waiting on the host's say (see `join_asked`).
static JOIN_ASKED: Mutex<Option<Into>> = Mutex::new(None);

/// Into another party, by `way` (see `Into`), from wherever this noobify is.
fn enter(way: Into) {
    let goes = match &way {
        Into::Knock { door, .. } => knocks_at(door),
        Into::Follow(room) => room.door != own_room().0.door && fits_relay(&room.door) && fits_relay(&room.token),
    };
    if !goes {
        return;
    }
    match way_in(started() && !is_demo(), LISTENERS.load(Ordering::Relaxed)) {
        WayIn::Straight => go_in(way),
        WayIn::EndOwn => {
            note("into another party: this one, with nobody else in it, ends");
            end_party();
            go_in(way);
        }
        WayIn::AskFirst => {
            note("into another party: asking the host first, its party has others in it");
            *JOIN_ASKED.lock().unwrap() = Some(way);
            crate::attention::flash();
            crate::remote::repaint();
        }
    }
}

fn go_in(way: Into) {
    match way {
        Into::Knock { door, song, pass } => knock_now(&door, &song, &pass),
        Into::Follow(room) => follow(room),
    }
}

/// Discord's Join from an older host, whose secret is its room: followed, by way of `enter`.
pub fn join_room(room: Room) {
    enter(Into::Follow(room));
}

/// Going into another party waits on the host's say, its own having others in it: who
/// would host it on (empty: nobody could, and it ends), and what the way in said plays
/// there (empty if it didn't say).
pub fn join_asked() -> Option<(String, String)> {
    let way = JOIN_ASKED.lock().unwrap().clone()?;
    let song = match way {
        Into::Knock { song, .. } => song,
        Into::Follow(_) => String::new(),
    };
    Some((heir().map(|m| m.name).unwrap_or_default(), song))
}

/// The host's say on `join_asked`: yes, their party is handed on (see `hand_over`) and
/// this noobify goes into the other; no, everything stays as it is.
pub fn answer_join(yes: bool) {
    let Some(way) = JOIN_ASKED.lock().unwrap().take() else { return };
    if yes {
        note("handing the party on, into another");
        hand_over();
        go_in(way);
    } else {
        note("staying in this party");
    }
    crate::remote::repaint();
}

/// A party's invite link pasted in the search box: this noobify knocks there, with the
/// link's pass, as opening the link does. Whether it was one.
pub fn join_link(text: &str) -> bool {
    let Some((door, pass)) = party_link(text) else { return false };
    knock(&door, "", &pass);
    true
}

/// Knocks and waits for the host's answer: the room's token, or why not.
/// A knock's host isn't in its room (it dropped, froze, or lost its power), or didn't
/// say it heard the knock.
const UNREACHABLE: &str = "Your friend's noobify isn't reachable right now, so their listening party can't let you in";

/// What the listener is told of a knock the relay turned away, by its status and what
/// it says of why (see relay/src/index.js; an older relay says nothing, and a 404 from
/// it is either of the first two).
fn turned_away(status: u16, why: &str) -> &'static str {
    match (status, why) {
        (410, _) => "That listening party has ended",
        (404, "no party") => "There's no listening party at that link: it's from an older one, or one not open yet",
        (404, _) => UNREACHABLE,
        (429, "too many knocks") => "Too many asks to listen along from here just now: try again in a minute",
        (429, _) => "Your friend's listening party is full",
        _ => "Couldn't ask to join your friend's listening party",
    }
}

fn knock_at(door: &str, pass: &str, stop: &AtomicBool) -> Result<String, &'static str> {
    // By the name their noobify goes by, as the party will show them.
    let name = my_name();
    let url = format!("{}/room/{door}?as=knock", relay());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| "Couldn't ask to listen along")?;
    rt.block_on(async {
        // (The pass in a header, never the address, which logs keep.)
        let mut said = vec![("x-noobify-name", crate::api::encode(&name))];
        if !pass.is_empty() {
            said.push(("x-noobify-pass", pass.to_owned()));
        }
        let mut ws = match connect_why(&url, &said).await {
            Ok(ws) => ws,
            Err(Some((status, why))) => return Err(turned_away(status, &why)),
            Err(None) => return Err("Couldn't reach the listening-along service"),
        };
        note("knocked; waiting to be let in");
        let began = Instant::now();
        let mut live = Live::new(began);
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
                        if v["unreachable"] == true {
                            return Err(UNREACHABLE);
                        }
                        if v["gone"] == true || v["ended"] == true {
                            return Err("Your friend's listening party closed before they answered");
                        }
                        live.heard(Instant::now());
                    }
                    Some(Ok(_)) => live.heard(Instant::now()),
                    _ => return Err("Your friend's listening party closed before they answered"),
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
                    if !live.keep(&mut ws).await {
                        return Err("Lost the connection while waiting for your friend to answer");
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
    // A song from a listener: only one any noobify can play or find (someone's file goes
    // by its name, title and length alone: see `shareable`), and its cover only from the
    // places covers come from (this noobify fetches it).
    let song = heard_track;
    // A listener's own file to play now: played only once a copy of its song is found
    // here, to keep the party's time by (looked for first, away from the room's thread).
    if ask["do"] == "song"
        && let Some(t) = song(&ask["track"]).filter(|t| is_private(&t.uri))
    {
        match found(&t) {
            None => {
                let ask = ask.clone();
                crate::pool::spawn(move || {
                    look_for(&t);
                    obey(&ask);
                });
                return;
            }
            Some(None) => {
                note(&format!("a listener's {} isn't played: no copy of it was found here", t.name));
                return;
            }
            Some(Some(_)) => {}
        }
    }
    let (playing, ended, there, current) = {
        let s = player.state.locked();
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
    let open = party_open();
    // How many more songs they may add now: while only the host steers, so many a
    // minute and so many waiting at once, each (one can't bury the queue in theirs).
    let room = || {
        if open {
            return MOST_ASKED;
        }
        let who = by.clone().unwrap_or_default();
        let s = player.state.locked();
        let waiting = s.upcoming().iter().filter(|&&i| s.queue.get(i).is_some_and(|t| added_by(&t.uri) == who)).count();
        drop(s);
        may_add(adds_lately(&who, Instant::now()), waiting)
    };
    let adding = |n: usize| {
        if !open {
            let mut adds = ADDS.lock().unwrap();
            adds.extend(std::iter::repeat_n((by.clone().unwrap_or_default(), Instant::now()), n));
        }
    };
    if steers(what) && !open {
        if what == "song"
            && let Some(t) = song(&ask["track"])
        {
            if room() == 0 {
                note("a listener's song isn't added: they have added as many as they may for now");
                return;
            }
            adding(1);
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
        let s = player.state.locked();
        s.upcoming().get(at as usize).copied().filter(|&i| s.queue.get(i).is_some_and(|t| told_as(&t.uri, uri)))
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
            // Played from a list (a newer member's always says, if only with none): the
            // rest of it is what the party plays next, after what anyone queued
            // themselves, as a list played here is (see `PlayerHandle::play_tracks`).
            if let Some(list) = ask["list"].as_array() {
                let list: Vec<Track> = list.iter().filter_map(song).take(LIST_WINDOW).collect();
                if let Some(by) = &by {
                    for t in &list {
                        added(&t.uri, by);
                    }
                }
                note(&format!("the party plays on from their list ({} more of it)", list.len()));
                *LIST.lock().unwrap() = (by.clone().unwrap_or_default(), ask["seq"].as_u64().unwrap_or(0));
                player.play_list_now(t, list);
                return;
            }
            if there {
                // Played now, ahead of the host's own queue, which carries on after it.
                player.enqueue(t, true);
                player.next();
            } else {
                player.play_tracks(vec![t], 0);
            }
        }
        // More of the list a member played, while the party still plays from it: it
        // goes on after the rest of it.
        "more" => {
            let list = LIST.lock().unwrap().clone();
            if by.as_ref().is_none_or(|b| *b != list.0) || ask["list"].as_u64() != Some(list.1) {
                note("more of a list the party no longer plays from isn't added");
                return;
            }
            let tracks: Vec<Track> = ask["tracks"].as_array().into_iter().flatten().take(LIST_WINDOW).filter_map(song).collect();
            if let Some(by) = &by {
                for t in &tracks {
                    added(&t.uri, by);
                }
            }
            note(&format!("more of their list: {} songs", tracks.len()));
            player.append_list(tracks);
        }
        "queue" => {
            let tracks: Vec<Track> = ask["tracks"].as_array().into_iter().flatten().take(MOST_ASKED).filter_map(song).take(room()).collect();
            if tracks.is_empty() {
                note("a listener's songs aren't added: they have added as many as they may for now");
                return;
            }
            adding(tracks.len());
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

/// Whether the song the host's player has as `here` is the one a listener's ask names
/// (`told`, as the room was told it: see `shared_uri`): a file of the host's own goes
/// by another name there than here, in the queue as when it plays (see `for_this_song`).
fn told_as(here: &str, told: &str) -> bool {
    shared_uri(here) == told
}

/// Whether an ask still fits the song playing: a jump, next or back says which song it
/// was made in (`uri`), and one for a song the room has since left (a skip crossing it
/// on the way) is not carried out in this one. Play and pause fit any song, and so
/// does an ask from an older noobify, which doesn't say. `current` is the song as the
/// host's player has it; the ask names it as the room was told it (see `shared_uri`: a
/// file of the host's own goes by another name there).
fn for_this_song(ask: &Value, current: Option<&str>) -> bool {
    let song_s_own = matches!(ask["do"].as_str(), Some("seek" | "next" | "prev"));
    !song_s_own || ask["uri"].as_str().is_none_or(|uri| current.is_some_and(|c| told_as(c, uri)))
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

/// A song as it comes over the wire, before anything in it is believed: only what a
/// party needs of one is read at all (see `heard_track`).
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct WireTrack {
    uri: String,
    name: String,
    artists: String,
    artist_id: String,
    credits: Vec<(String, String)>,
    uploader: String,
    channel: String,
    album: String,
    album_id: String,
    art: Option<String>,
    art_big: Option<String>,
    duration_ms: u32,
    explicit: bool,
    clean: bool,
}

impl WireTrack {
    /// The song, with only what is as it should be: its words with nothing hidden in
    /// them (see `clean`), its ids as ids are, its channel a page of YouTube's or
    /// SoundCloud's and nowhere else's (see `youtube::ChannelLink`), its covers from the
    /// places covers come from. Whether its uri names a song is for the caller.
    fn believed(self) -> Track {
        let words = |s: &str| clean(s, 200);
        let id = |s: String| if s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_')) { s } else { String::new() };
        let cover = |a: Option<String>| a.filter(|a| a.len() <= 1024 && cover_from_known_place(a));
        Track {
            name: words(&self.name),
            artists: words(&self.artists),
            artist_id: id(self.artist_id),
            credits: self.credits.into_iter().take(20).map(|(name, of)| (words(&name), id(of))).filter(|(name, _)| !name.is_empty()).collect(),
            uploader: words(&self.uploader),
            channel: crate::youtube::ChannelLink::of(&self.channel).map(|c| c.to_string()).unwrap_or_default(),
            album: words(&self.album),
            album_id: id(self.album_id),
            art: cover(self.art),
            art_big: cover(self.art_big),
            duration_ms: self.duration_ms,
            explicit: self.explicit,
            clean: self.clean,
            uri: self.uri,
            ..Default::default()
        }
    }
}

/// A song as heard from the room, from a host or a listener alike: whoever sent it may
/// mean harm. None for one that is no song any noobify knows how to find (see
/// `link::SongId`). Its covers are kept only from the places covers come from, so no one
/// in a party can make this noobify fetch an address of theirs (which tells them this
/// PC's address) or open a file by a network path (which hands Windows' sign-in to
/// whoever is at the other end).
fn heard_track(v: &Value) -> Option<Track> {
    use serde::Deserialize;
    let sent = WireTrack::deserialize(v).ok()?;
    if !crate::link::playable(&sent.uri) && !is_private(&sent.uri) {
        return None;
    }
    Some(sent.believed())
}

/// A song someone named in the party's chat, by its uri and what they called it, as a track
/// to play: with no address in it for anything to be fetched from.
pub(crate) fn song_named(uri: &str, title: &str, artist: &str) -> Option<Track> {
    heard_track(&json!({"uri": uri, "name": title, "artists": artist})).filter(|t| !is_private(&t.uri))
}

/// The song the room plays now. One that can't be found by its uri (an older host's
/// file of its own, which it named some other way, or one made up) is still the
/// room's song: known here by a name of its own that nothing can play or fetch, so the
/// listener waits, quiet, for the next (see `carry_out`).
fn heard_now(v: &Value) -> Option<Track> {
    use serde::Deserialize;
    heard_track(v).or_else(|| {
        let sent = WireTrack::deserialize(v).ok()?;
        let uri = format!("unknown:{:016x}", crate::hash::fnv1a64(sent.uri.bytes()));
        Some(Track { uri, ..sent.believed() })
    })
}

/// Covers are only taken from the image servers of the places songs come from.
pub(crate) fn cover_from_known_place(url: &str) -> bool {
    // Read as a URL is: `https://i.scdn.co:x@evil.com` is evil.com's, with a name and
    // password before it. Any such is turned down.
    let Ok(uri) = url.parse::<::http::Uri>() else { return false };
    let Some(auth) = uri.authority().filter(|a| !a.as_str().contains('@')) else { return false };
    if uri.scheme_str() != Some("https") {
        return false;
    }
    let host = auth.host().to_ascii_lowercase();
    ["scdn.co", "spotifycdn.com", "ytimg.com", "ggpht.com", "lh3.googleusercontent.com", "lh4.googleusercontent.com", "lh5.googleusercontent.com", "lh6.googleusercontent.com", "yt3.googleusercontent.com", "sndcdn.com", "dzcdn.net"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// The most songs one ask adds to the host's queue.
const MOST_ASKED: usize = 25;

/// While only the host steers, the most songs one member adds in a minute, and has
/// waiting in the queue at once.
const MOST_ADDED_A_MINUTE: usize = 10;
const MOST_WAITING: usize = 25;

/// When each song added by a member (by their id in the party) went in, over the last
/// minute.
static ADDS: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

/// How many songs the member `by` added in the last minute.
fn adds_lately(by: &str, now: Instant) -> usize {
    let mut adds = ADDS.lock().unwrap();
    adds.retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(60));
    adds.iter().filter(|(b, _)| b == by).count()
}

/// How many more songs a member may add, with `lately` added in the last minute and
/// `waiting` of theirs in the queue.
fn may_add(lately: usize, waiting: usize) -> usize {
    MOST_ADDED_A_MINUTE.saturating_sub(lately).min(MOST_WAITING.saturating_sub(waiting))
}

/// When this listener added each song to the party's queue while only its host steers,
/// over the last minute: what the host counts of them (see `ADDS`), kept here too, to
/// say when a song wouldn't be added (see `room_to_add`).
static MY_ADDS: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

/// What a listener is told when the host would add no more of their songs for now.
const ADDED_MOST: &str = "You have added as many songs as you may for now. Try again in a minute";

/// How many more songs this listener may add to the party's queue now, by what its
/// host allows each member while only they steer (see `may_add`; the host has the last
/// word, in `obey`). `None`: as many as they like (alone, everyone steers, or an older
/// host).
pub fn room_to_add() -> Option<usize> {
    let f = following().filter(|f| f.ctl.load(Ordering::Relaxed))?;
    let me = public_id(&f.by);
    let waiting = room_queue().unwrap_or_default().iter().filter(|(_, by)| *by == me).count();
    let now = Instant::now();
    let mut adds = MY_ADDS.lock().unwrap();
    // (A moment longer than the host counts them for: it heard of each a moment later.)
    adds.retain(|at| now.duration_since(*at) < Duration::from_secs(62));
    room_for(may_steer(), adds.len(), waiting)
}

/// See `room_to_add`: `steers`, whether this listener may steer the party.
fn room_for(steers: bool, lately: usize, waiting: usize) -> Option<usize> {
    (!steers).then(|| may_add(lately, waiting))
}

/// Who this noobify is to the party it is in, as far as what it may do goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PartyRole {
    /// In no party.
    Solo,
    /// Its own party: it holds the room.
    Host,
    /// Listening along where the host lets everyone steer.
    GuestOpen,
    /// Listening along where only the host steers.
    GuestListenOnly,
}

impl PartyRole {
    #[cfg(test)]
    pub const ALL: [PartyRole; 4] = [PartyRole::Solo, PartyRole::Host, PartyRole::GuestOpen, PartyRole::GuestListenOnly];

    pub fn guest(self) -> bool {
        matches!(self, PartyRole::GuestOpen | PartyRole::GuestListenOnly)
    }
}

/// What a party has a say over, of what a listener does to what plays.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Shuffle,
    Repeat,
    PlayNext,
    /// A song of the queue's picked to play now.
    QueueClick,
    /// A song of For You's picked to play now.
    ForYou,
}

impl Action {
    #[cfg(test)]
    pub const ALL: [Action; 5] = [Action::Shuffle, Action::Repeat, Action::PlayNext, Action::QueueClick, Action::ForYou];
}

/// What becomes of an `Action` asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Done here, as the listener's own.
    Own,
    /// Done for the whole party: asked of its host.
    Party,
    /// (Play next only.) Added at the end of the party's queue instead.
    AtEnd,
    /// The listener is asked about leaving the party to play it (see `leave_asked`).
    Leave,
    /// Nothing: it is the host's. The listener's own stays as it was, for after.
    Hosts,
}

/// What this noobify may do to what plays, by the party it is in: the one answer for
/// shuffle, repeat, Play next, a song picked from the queue or For You, and the words
/// said of a song queued (see `capability`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Capability {
    pub role: PartyRole,
    /// A guest's host (and relay) takes asks; an older host takes none, and what the
    /// guest does to their queue is their own.
    pub asks: bool,
}

impl Capability {
    /// See `capability`: `along`, listening along; `hosting`, holding a room of one's
    /// own; `asks`, the followed host takes asks; `open`, it lets everyone steer.
    pub fn of(along: bool, hosting: bool, asks: bool, open: bool) -> Capability {
        let role = match (along, open) {
            (true, true) => PartyRole::GuestOpen,
            (true, false) => PartyRole::GuestListenOnly,
            (false, _) if hosting => PartyRole::Host,
            (false, _) => PartyRole::Solo,
        };
        Capability { role, asks: along && asks }
    }

    /// Whether a song a guest picks to play is the party's to play: they steer it, and
    /// its host takes asks. Otherwise they are asked about leaving it first (see `ask`).
    pub fn steers(&self) -> bool {
        self.role == PartyRole::GuestOpen && self.asks
    }

    pub fn outcome(&self, a: Action) -> Outcome {
        let guest = self.role.guest();
        match a {
            // A guest's shuffle and repeat stay their own, as they were: the party
            // plays in its host's order.
            Action::Shuffle | Action::Repeat if guest => Outcome::Hosts,
            Action::Shuffle | Action::Repeat => Outcome::Own,
            // Where only the host steers, Play next is added at the end (see `ask`).
            Action::PlayNext if self.role == PartyRole::GuestListenOnly => Outcome::AtEnd,
            Action::PlayNext if self.asks => Outcome::Party,
            Action::PlayNext => Outcome::Own,
            Action::QueueClick | Action::ForYou if !guest => Outcome::Own,
            Action::QueueClick | Action::ForYou if self.steers() => Outcome::Party,
            Action::QueueClick | Action::ForYou => Outcome::Leave,
        }
    }

    /// Whether the listener's own control does it (shuffle, repeat): not for a guest.
    pub fn can(&self, a: Action) -> bool {
        self.outcome(a) != Outcome::Hosts
    }

    /// Whether Play next plays next (its toast says so), not at the end.
    pub fn plays_next(&self) -> bool {
        self.outcome(Action::PlayNext) != Outcome::AtEnd
    }
}

/// What this noobify may do now (see `Capability`). Asked before the player's state is
/// locked (see `share_playing`).
pub fn capability() -> Capability {
    let along = listening_along();
    let asks = along && following().is_some_and(|f| f.ctl.load(Ordering::Relaxed));
    Capability::of(along, !along && started(), asks, !along || may_steer())
}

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
    /// Back in a party after an update (see `rejoin_read`): a room that can't be got
    /// into is let be without a word.
    rejoin: bool,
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
    /// A list played from the song at `at` (a playlist, an album, a page's songs): as
    /// alone, that song now, and the rest of the list after it.
    Play(Vec<Track>, usize),
    /// More of the list playing, come since it was played (see `Ask::Play`).
    More(Vec<Track>),
    Queue(Vec<Track>, bool),
    /// The song `uri` at place `at` among the room's songs to come: taken out, or moved to `to`.
    Drop(String, usize),
    Move(String, usize, usize),
}

/// The most of a list played in a party that goes with its first song: as many as fit
/// one message, and no more than this. The rest goes as the party gets to it (see
/// `Listening::list_more`).
const LIST_WINDOW: usize = 50;

/// A song as it is sent to the host, small (a queue's row's worth: see `next_shared`),
/// and only one any noobify can play or find (see `shareable`). `None` for any other.
fn sendable(t: &Track) -> Option<Value> {
    // (Someone's own file: one of this PC's, or one in a Spotify playlist.)
    let file = crate::local::is_local(&t.uri) || t.uri.starts_with("spotify:local:");
    if t.unloaded() || !(crate::link::playable(&t.uri) || is_private(&t.uri) || file) {
        return None;
    }
    let t = shareable(t);
    let v = json!({"uri": t.uri, "name": t.name, "artists": t.artists, "album": t.album, "art": t.art, "duration_ms": t.duration_ms});
    (v.to_string().len() < 1000).then_some(v)
}

/// Whether a song can be asked of the host (see `sendable`): a song from the web any
/// noobify plays, or someone's own file as the party knows it; not a song known only by
/// its name (`named:`), which no host can find.
pub(crate) fn can_ask(t: &Track) -> bool {
    sendable(t).is_some()
}

/// Listening along: whether the host takes songs asked of it (an older one doesn't).
/// `None` when not listening along.
pub(crate) fn host_takes_songs() -> Option<bool> {
    following().map(|f| f.ctl.load(Ordering::Relaxed))
}

/// As many of these songs as fit one message to the relay (`most` at most), sendable
/// (see `sendable`), and how many of them were gone through to find those.
fn window(tracks: &[Track], most: usize) -> (Vec<Value>, usize) {
    let (mut size, mut out, mut used) = (0, Vec::new(), 0);
    for t in tracks {
        if out.len() >= most {
            break;
        }
        if let Some(v) = sendable(t) {
            let len = v.to_string().len() + 1;
            if size + len >= 6000 {
                break;
            }
            size += len;
            out.push(v);
        }
        used += 1;
    }
    (out, used)
}

/// The rest of the list this listener played in the party, not sent yet (see
/// `Listening::list_more`): the number of the ask that played it, and its songs.
static LIST_REST: Mutex<Option<(u64, Vec<Track>)>> = Mutex::new(None);

/// Whose list the room's party plays from, as its host last said (see `LIST`).
static ROOM_LIST: Mutex<(String, u64)> = Mutex::new((String::new(), 0));

/// A song (with its list: see `Ask::Play`) the listener picked while only the host
/// steers their party, waiting for them to say whether to leave the party to play it.
static LEAVE_ASKED: Mutex<Option<(Vec<Track>, usize)>> = Mutex::new(None);

fn offer_leave(tracks: Vec<Track>, at: usize) {
    if tracks.get(at).is_none() {
        return;
    }
    note("asking whether to leave the party to play a song");
    *LEAVE_ASKED.lock().unwrap() = Some((tracks, at));
    crate::remote::repaint();
}

/// The song the listener is being asked about: "Leave the party to play this?".
pub fn leave_asked() -> Option<Track> {
    LEAVE_ASKED.lock().unwrap().as_ref().and_then(|(tracks, at)| tracks.get(*at).cloned())
}

/// Their answer: leave the party, and play it (with its list, as alone); or stay, and
/// it isn't played.
pub fn answer_leave(leave_party: bool) {
    let Some((tracks, at)) = LEAVE_ASKED.lock().unwrap().take() else { return };
    if !leave_party {
        note("staying in the party");
        return;
    }
    leave();
    if let Some(player) = crate::remote::player() {
        player.play_tracks(tracks, at);
    }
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
    let Some(f) = following() else { return false };
    let ctl = f.ctl.load(Ordering::Relaxed);
    // A song picked to play now is the party's next song, when this listener steers the
    // party (one of their own files too: everyone else plays their own copy of it). When
    // only the host does (or an older host, which takes no asks), it would be the
    // listener's alone, out of the party: they're asked first, and nothing leaves
    // without their yes (see `leave_asked`).
    match what {
        Ask::Play(tracks, at) if !ctl || !may_steer() => {
            offer_leave(tracks, at);
            return true;
        }
        // (More of a list asked about: it goes with it.)
        Ask::More(tracks) if !ctl || !may_steer() => {
            if let Some((list, _)) = LEAVE_ASKED.lock().unwrap().as_mut() {
                list.extend(tracks);
            }
            return true;
        }
        Ask::More(tracks) => {
            if let Some((_, rest)) = LIST_REST.lock().unwrap().as_mut() {
                rest.extend(tracks);
            }
            return true;
        }
        _ if !ctl => return false,
        _ => {}
    }
    // Skipping, pausing and jumping are the host's, unless they let everyone.
    let what = match what {
        Ask::Queue(tracks, true) if !may_steer() => Ask::Queue(tracks, false),
        Ask::Toggle | Ask::Seek(_) | Ask::Next | Ask::Prev | Ask::Drop(..) | Ask::Move(..) if !may_steer() => {
            say("Only the host can skip, pause or change the queue in this party");
            return true;
        }
        what => what,
    };
    let seq = ASKED.fetch_add(1, Ordering::Relaxed);
    let mut msg = match what {
        Ask::Toggle => json!({"do": if f.playing.load(Ordering::Relaxed) { "pause" } else { "play" }}),
        Ask::Seek(ms) => json!({"do": "seek", "ms": ms}),
        Ask::Next => json!({"do": "next"}),
        Ask::Prev => json!({"do": "prev"}),
        // The song, and as much of the rest of its list as goes with it (`list`: it
        // replaces what the party plays next of the last list played, not what anyone
        // queued themselves); the rest is kept here for later.
        Ask::Play(tracks, at) => {
            let Some(song) = tracks.get(at).and_then(sendable) else {
                say("That song can't be played in the party");
                return true;
            };
            let rest = tracks.get(at + 1..).unwrap_or_default();
            let (list, used) = window(rest, LIST_WINDOW);
            *LIST_REST.lock().unwrap() = Some((seq, rest[used..].to_vec()));
            json!({"do": "song", "track": song, "list": list})
        }
        Ask::Queue(tracks, next) => {
            // No more of theirs for now, the host would say (see `obey`): said here,
            // where the listener is, not left to go unanswered.
            let room = room_to_add();
            if room == Some(0) {
                say(ADDED_MOST);
                return true;
            }
            // As many as fit in one message to the relay.
            let (tracks, _) = window(&tracks, MOST_ASKED);
            if tracks.is_empty() {
                return true;
            }
            if let Some(room) = room {
                MY_ADDS.lock().unwrap().extend(std::iter::repeat_n(Instant::now(), tracks.len().min(room)));
            }
            json!({"do": "queue", "tracks": tracks, "next": next})
        }
        Ask::Drop(uri, at) => json!({"do": "drop", "uri": uri, "at": at}),
        Ask::Move(uri, at, to) => json!({"do": "move", "uri": uri, "at": at, "to": to}),
        Ask::More(_) => return true,
    };
    let song = f.song.lock().unwrap().clone();
    if !song.is_empty() {
        msg["uri"] = json!(song);
    }
    msg["by"] = json!(f.by);
    msg["seq"] = json!(seq);
    note(&format!("asking the host: {}", msg["do"]));
    f.asks.send(json!({"ask": msg})).is_ok()
}

static FOLLOWING: Mutex<Option<Follow>> = Mutex::new(None);

/// The room this noobify is listening along in, if any.
pub fn following() -> Option<Follow> {
    FOLLOWING.lock().unwrap().clone()
}

/// Whether this noobify listens along in someone's room (see `following`). (A test
/// of the player's says so for its own thread alone.)
pub fn listening_along() -> bool {
    #[cfg(test)]
    if let Some(along) = LISTENING_ALONG_HERE.with(|l| l.get()) {
        return along;
    }
    FOLLOWING.lock().unwrap().is_some()
}

#[cfg(test)]
thread_local! {
    pub(crate) static LISTENING_ALONG_HERE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(crate) static HOSTING_HERE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether a party was started here, or anyone listens along with this noobify (see
/// `started`). (A test of the player's says so for its own thread alone.)
pub fn party_on() -> bool {
    #[cfg(test)]
    if let Some(hosting) = HOSTING_HERE.with(|h| h.get()) {
        return hosting;
    }
    started()
}

/// Stops listening along (the song playing carries on, as the listener's own).
pub fn leave() {
    if let Some(f) = FOLLOWING.lock().unwrap().take() {
        crate::party_chat::over();
        *ROOM_QUEUE.lock().unwrap() = None;
        *ROOM_PARTY.lock().unwrap() = None;
        // (Nothing is asked of the party now: not whether to leave it.)
        *LEAVE_ASKED.lock().unwrap() = None;
        *LIST_REST.lock().unwrap() = None;
        MY_ADDS.lock().unwrap().clear();
        FACES_FOR.fetch_add(1, Ordering::Relaxed);
        *FACES.lock().unwrap() = None;
        f.stop.store(true, Ordering::Relaxed);
        // A song held for the room plays on, as the listener's own; a blend with the
        // room not made yet is off.
        let_go_any();
        *FIRED.lock().unwrap() = None;
        if let Some(player) = crate::remote::player() {
            player.party_mix(None);
        }
        note("left the room");
    }
}

/// Starts listening along in `room` (a friend's Join or invite on Discord, or a knock
/// let in), leaving any other.
pub fn follow(room: Room) {
    follow_as(room, false, crate::remote::player());
}

/// `follow`; `rejoin`: back in a party after an update (see `rejoin_read`). `player`:
/// this noobify's (`remote::player`, or a test's own).
///
/// A song of this PC's playing while the queue waited for its services ends here, and
/// a trial out behind it is given back (`PlayerHandle::end_bridge_as_guest`): a guest
/// hears the room, or nothing while the room is paused or empty, and never moves by
/// itself.
pub(crate) fn follow_as(room: Room, rejoin: bool, player: Option<crate::player::PlayerHandle>) {
    // (A room with no token, the oldest noobifys', which let in anyone who knew of it,
    // isn't followed: the relay no longer opens one.)
    if room.door == own_room().0.door || !fits_relay(&room.door) || !fits_relay(&room.token) {
        REJOINING.store(false, Ordering::Relaxed);
        return;
    }
    stop_knocking();
    leave();
    if let Some(player) = player.as_ref() {
        player.end_bridge_as_guest();
    }
    // (A test with a player of its own goes no further: the room is the relay's, and
    // no test speaks to it.)
    #[cfg(test)]
    if player.is_some() {
        return;
    }
    // (A party of its own, if it had one, isn't talked with any more.)
    crate::party_chat::over();
    let (asks, asked) = tokio::sync::mpsc::unbounded_channel();
    let f = Follow { listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), song: Default::default(), by: my_by(&room), room, asks, rejoin };
    *FOLLOWING.lock().unwrap() = Some(f.clone());
    // (In the party from here on, as its recap sees it: see `rejoining`.)
    REJOINING.store(false, Ordering::Relaxed);
    // Nothing of its own is shared while it follows.
    *SHARED.lock().unwrap() = None;
    // (A thread of its own, not a kept one: `CARRYING` marks it for good.)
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
    /// When this last told the player to play the song on, the player not seen playing
    /// since: what it was told is still on its way to it (see `listener_paused`).
    told: Option<Instant>,
    /// Whether it was found not to play here (the listener was told why).
    cant: bool,
    /// How long the audio playing here is, when not the host's song's length (another
    /// upload standing in, from SoundCloud while YouTube limits this PC); and when that
    /// was last looked at.
    length: Option<u32>,
    measured: Option<Instant>,
    /// Whether it is held at its start here, for the room to start it together (see
    /// `Cue`); and when that start is due, once named.
    cue: bool,
    due: Option<Instant>,
}

impl Along {
    fn new(track: Track, start: i64, playing: bool, cue: bool) -> Along {
        Along { track, start, playing, asked: None, placed: false, made: None, told: None, cant: false, length: None, measured: None, cue, due: None }
    }
}

/// How long a song a listener asked for is waited for from the room: not taken up in
/// that time (turned down, lost on the way), the room's own is back.
const CUED_MOST: Duration = Duration::from_secs(8);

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

    /// Whether the room's host as it is now has said what its clock is: something heard
    /// live from it (not the relay's copy on coming in, nor the host before's).
    fn known(&self) -> bool {
        !self.heard.is_empty() && !self.another
    }
}

/// What the listener is told while its connection to the room is made again.
const RECONNECTING: &str = "Reconnecting to the party…";

fn listen(f: Follow, mut asked: tokio::sync::mpsc::UnboundedReceiver<Value>) {
    CARRYING.with(|c| c.set(true));
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    rt.block_on(async {
        // (`by`: who this listener is, so a connection it left behind, which the relay
        // may not have seen go, gives way to this one in a full room.)
        let url = format!("{}/room/{}?as=listener", relay(), f.room.door);
        let said = [("x-noobify-token", f.room.token.clone()), ("x-noobify-by", f.by.clone())];
        let mut room = Listening::new(f.clone());
        let mut retry = Retry::default();
        // Whether this noobify has been in the room yet.
        let mut been_in = false;
        while !f.stop.load(Ordering::Relaxed) {
            let began = Instant::now();
            // Whether the room turned this noobify away as full.
            let mut full = false;
            match connect(&url, &said).await {
                Ok(ws) => {
                    if been_in {
                        unsay(RECONNECTING);
                    }
                    note(if been_in { "back in the room" } else { "listening along" });
                    been_in = true;
                    LISTENING_GONE.store(false, Ordering::Relaxed);
                    let done = room.run(ws, &mut asked).await;
                    LISTENING_GONE.store(true, Ordering::Relaxed);
                    if done == Listened::Done || f.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    note("lost the room: connecting again");
                    say(RECONNECTING);
                }
                Err(_) if f.stop.load(Ordering::Relaxed) => break,
                // (Back after an update, to a party gone or that won't have this noobify
                // back: nothing to tell the listener, who didn't ask for it.)
                Err(Some(410)) => {
                    note("the room is closed");
                    if !(f.rejoin && !been_in) {
                        say("Your friend ended the listening party");
                    }
                    break;
                }
                Err(Some(403)) => {
                    note("not let into the room");
                    if !(f.rejoin && !been_in) {
                        say("Couldn't get into your friend's listening party");
                    }
                    break;
                }
                Err(status) => full = status == Some(429),
            }
            let Some(wait) = retry.after(began.elapsed(), Instant::now()) else {
                if f.rejoin && !been_in {
                    break;
                }
                say(if full {
                    "Your friend's listening party is full"
                } else if been_in {
                    "Lost the connection to your friend's listening party"
                } else {
                    "Couldn't reach your friend's listening-along room"
                });
                break;
            };
            // (Waited in steps, to stop at once when the listener leaves.)
            let until = Instant::now() + wait;
            while Instant::now() < until && !f.stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
        if FOLLOWING.lock().unwrap().as_ref().is_some_and(|now| now.room == f.room) {
            leave();
        }
    });
}

/// How a listener's connection to the room ended.
#[derive(PartialEq)]
enum Listened {
    /// Dropped: connected again.
    Lost,
    /// Done with the room: left, ended, or this noobify its host now.
    Done,
}

/// What a listener keeps of the room it follows, from one connection to the next.
struct Listening {
    f: Follow,
    along: Option<Along>,
    clock: Clock,
    /// How long the room has had no host, to give up on it in the end.
    alone_since: Option<Instant>,
    /// The host's name before it went, to say who carries the party on.
    host_was: Option<String>,
    /// The party's next songs, as last fetched ahead for (see `PlayerHandle::fetch_ahead`).
    readied: Vec<String>,
    /// When more of the listener's list was last sent (see `list_more`).
    more_at: Option<Instant>,
    /// The songs the listener asked to play, here at once, as the room hasn't yet said
    /// it plays them (see `cue_mine`): the newest last; when the first was; and the
    /// room's own song as it was then, to go back to.
    cued: Vec<String>,
    cued_at: Option<Instant>,
    before: Option<Along>,
    /// The room's hand-over last passed to the player, and when it was due here then
    /// (see `mix_heard`).
    mix_told: Option<(PartyMixCue, i64)>,
    /// The room's next song, said to play a moment before the blend into it that the
    /// player was told of is due, and until when that blend is waited for (see
    /// `room_song`).
    mix_early: Option<(String, i64)>,
}

/// What a listener keeps of one connection to the room.
struct Heard {
    /// The first word on coming in is the relay's copy of the host's last, sent who
    /// knows how long ago: its time says nothing of the host's clock.
    first: bool,
    /// What this listener last said of its playing on this connection, and when it last
    /// said hello (see `hello_due`).
    told: Option<String>,
    hello_at: Option<Instant>,
    /// The song it last said it has ready (see `Cue`).
    ready_told: Option<String>,
    live: Live,
}

/// How often a listener says hello at most, but for its first on a connection: a song
/// change has a whole party say how it plays for them at once, some twice, all through
/// the host.
const HELLO_EVERY: Duration = Duration::from_secs(2);

/// Whether a listener is to say hello to the host (see `hello_msg`): on each new
/// connection (`since`, how long since it last did on this one, is `None`), since the
/// relay knows a connection by it; and when what it says of its playing has changed
/// from `told`, or its picture has (`again`), but not sooner than `HELLO_EVERY` after the
/// last, which then says the latest.
fn hello_due(told: Option<&str>, status: &str, again: bool, since: Option<Duration>) -> bool {
    since.is_none_or(|since| (again || told != Some(status)) && since >= HELLO_EVERY)
}

/// A listener's hello: who it is, its name, what it says of its playing (`status`),
/// its picture when `pic` is `Some` (`Some(None)`: it has none any more), and the song
/// it has ready to start with the party (`ready`, see `Cue`). Always within
/// `MOST_SENT`, the largest picture and longest name included.
fn hello_msg(by: &str, who: &str, name: &str, status: &str, pic: Option<Option<Arc<Vec<u8>>>>, seq: u64, ready: &str) -> Value {
    // `lead`: this noobify could carry the party on as its host. `sync`: it starts
    // songs together with the party. `who`: its secret for who it is in this party (see
    // `who_secret`), for the host alone.
    let mut msg = json!({"do": "hello", "by": by, "who": who, "name": clean_name(name), "lead": true, "sync": true, "seq": seq});
    if !ready.is_empty() && ready.len() <= 300 {
        msg["ready"] = json!(ready);
    }
    if !status.is_empty() {
        msg["st"] = json!(status.chars().take(60).collect::<String>());
    }
    if let Some(pic) = pic {
        msg["pic"] = json!(pic.filter(|p| p.len() <= crate::profile::MOST_BYTES).map(|p| base64(&p)));
    }
    json!({"ask": msg})
}

impl Listening {
    fn new(f: Follow) -> Listening {
        Listening { f, along: None, clock: Clock::default(), alone_since: None, host_was: None, readied: Vec::new(), more_at: None, cued: Vec::new(), cued_at: None, before: None, mix_told: None, mix_early: None }
    }

    async fn run(&mut self, mut ws: Ws, asked: &mut tokio::sync::mpsc::UnboundedReceiver<Value>) -> Listened {
        let mut heard = Heard { first: true, told: None, hello_at: None, ready_told: None, live: Live::new(Instant::now()) };
        crate::party_chat::came_in(false);
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            // When the song held here is due to start (see `Cue`).
            let due = self.along.as_ref().and_then(|a| a.due);
            let due = async move {
                match due {
                    Some(at) => tokio::time::sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                got = ws.next() => {
                    heard.live.heard(Instant::now());
                    match got {
                        Some(Ok(Message::Text(text))) => {
                            if let Some(done) = self.heard(&text, &mut heard, &mut ws).await {
                                return done;
                            }
                        }
                        Some(Ok(_)) => {}
                        _ => return Listened::Lost,
                    }
                }
                Some(ask) = asked.recv() => {
                    let mut waiting = vec![ask];
                    while let Ok(more) = asked.try_recv() {
                        waiting.push(more);
                    }
                    for ask in coalesce(waiting) {
                        if !put(&mut ws, Message::text(ask.to_string())).await {
                            return Listened::Lost;
                        }
                        self.cue_mine(&ask["ask"]);
                    }
                    if !self.carry() {
                        return Listened::Done;
                    }
                }
                _ = tick.tick() => {
                    if let Some(done) = self.tick(&mut ws, &mut heard).await {
                        return done;
                    }
                    if !tell_chat(&mut ws).await {
                        return Listened::Lost;
                    }
                }
                // The song held here ready, or due to start: carried out, and said, at once.
                _ = WAKE.notified() => {
                    if let Some(done) = self.tick(&mut ws, &mut heard).await {
                        return done;
                    }
                    if !tell_chat(&mut ws).await {
                        return Listened::Lost;
                    }
                }
                _ = due => {
                    if let Some(a) = self.along.as_mut() {
                        a.due = None;
                    }
                    if let Some(done) = self.tick(&mut ws, &mut heard).await {
                        return done;
                    }
                    if !tell_chat(&mut ws).await {
                        return Listened::Lost;
                    }
                }
            }
        }
    }

    /// What the room said: the song, who is in the party, a host gone or this noobify
    /// made host, the end. `Some` when the room is done with.
    async fn heard(&mut self, text: &str, heard: &mut Heard, ws: &mut Ws) -> Option<Listened> {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return None };
        crate::reactions::heard(&v);
        crate::party_chat::heard(&v);
        if let Some(n) = v["listeners"].as_u64() {
            self.f.listeners.store(n as usize, Ordering::Relaxed);
        }
        if v["host"] == false {
            self.host_gone();
        }
        let f = &self.f;
        // The relay dropped a hello of this listener's (too many asks at once): said
        // again in a moment.
        if v["slow"] == true {
            (heard.told, heard.hello_at) = (None, Some(Instant::now()));
        }
        // The host went, and the relay makes this noobify the room's host in its place:
        // it carries the party on from here.
        if let Some(key) = v["lead"]["key"].as_str().filter(|k| (16..=64).contains(&k.len()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            let _ = ws.close(None).await;
            take_over(f, key, self.along.as_ref());
            return Some(Listened::Done);
        }
        if v["ended"] == true {
            crate::party_log::party_ended();
            note("the party ended");
            say("Your friend ended the listening party");
            leave();
            return Some(Listened::Done);
        }
        if v["removed"] == true {
            note("the host took this noobify out of the party");
            say("The host took you out of their listening party");
            leave();
            return Some(Listened::Done);
        }
        if let Some(faces) = v["faces"].as_array() {
            faces_heard(faces);
        }
        // A member's word to this noobify alone (see `pass`).
        if let Some(from) = v["from"].as_str().filter(|_| v["pass"].is_object()) {
            crate::member_stats::heard(&v["pass"], from);
        }
        let now = v.get("now").filter(|n| n.is_object())?;
        self.alone_since = None;
        if let Some(sent) = now["at"].as_i64().filter(|_| !heard.first) {
            self.clock.heard(sent, now_ms(), Instant::now());
        }
        heard.first = false;
        let track = heard_now(&now["track"])?;
        crate::party_chat::playing(&track.uri, &track.name);
        *NOW_BY.lock().unwrap() = (track.uri.clone(), now["by"].as_str().unwrap_or(HOST).chars().take(16).collect());
        // (An older host shares no queue: none is shown rather than an empty one.)
        *ROOM_QUEUE.lock().unwrap() = Some(queue_heard(&now["next"])).filter(|_| now.get("next").is_some());
        // Whose list the party plays from, and by which ask (see `LIST`): another's now,
        // what was left of this listener's goes.
        let list = (now["list"]["by"].as_str().unwrap_or_default().chars().take(16).collect::<String>(), now["list"]["n"].as_u64().unwrap_or(0));
        let mine = list.0 == public_id(&f.by);
        // (Not while a list just played isn't taken up by the host yet.)
        if self.cued.is_empty() && now.get("list").is_some() && LIST_REST.lock().unwrap().as_ref().is_some_and(|(n, _)| !mine || *n != list.1) {
            *LIST_REST.lock().unwrap() = None;
        }
        *ROOM_LIST.lock().unwrap() = list;
        // (Nor who is in the party: only how many.)
        let party = party_heard(&now["party"], f.listeners.load(Ordering::Relaxed), &public_id(&f.by));
        // Another host now: who.
        if let (Some(was), Some(p)) = (self.host_was.take(), party.as_ref())
            && p.host.name != was
        {
            say(&format!("{} is the party's host now", p.host.name));
            crate::party_chat::new_host();
        }
        *ROOM_PARTY.lock().unwrap() = party;
        let (start, playing) = (now["start"].as_i64().unwrap_or(0), now["playing"] == true);
        // A song the listener asked for, playing here already: the room taking it up
        // (the newest asked), still on its way to it (an earlier one asked, or the
        // room's song before), or gone on to another (followed: it was turned down, or
        // someone else's came after).
        // (Not waited for once the host says only they steer: it was queued, or not done.)
        match cued_heard(&self.cued, self.before.as_ref().map(|b| b.track.uri.as_str()), &track.uri, may_steer()) {
            Cued::None => {}
            Cued::Taken => (self.cued, self.cued_at, self.before) = (Vec::new(), None, None),
            Cued::Coming => {
                if let Some(b) = self.before.as_mut().filter(|b| b.track.uri == track.uri) {
                    (b.start, b.playing) = (start, playing);
                }
                return None;
            }
            Cued::Passed => {
                note("the room went on to another song than the one asked for");
                (self.cued, self.cued_at, self.before) = (Vec::new(), None, None);
            }
        }
        let same = self.along.as_ref().is_some_and(|a| a.track.uri == track.uri);
        // The party's next songs, got ready here before they are due (as the player does
        // for its own queue when a song starts; this is for a change to them while one
        // plays).
        let next: Vec<String> = room_queue().unwrap_or_default().iter().take(2).map(|(t, _)| t.uri.clone()).collect();
        if same
            && next != self.readied
            && let Some(player) = crate::remote::player()
        {
            player.fetch_ahead();
        }
        self.readied = next;
        f.ctl.store(now["ctl"] == true && v["asks"] == true, Ordering::Relaxed);
        f.playing.store(playing, Ordering::Relaxed);
        *f.song.lock().unwrap() = track.uri.clone();
        // (And how it hands over to the next, if the host said: see `PartyMixCue`.)
        self.room_song(track, start, playing, now["cue"] == true, now.get("mix").and_then(PartyMixCue::heard), now_ms());
        // Carried out at once: a new song is got ready here as soon as the room says.
        if !self.carry() {
            return Some(Listened::Done);
        }
        None
    }

    /// The relay said the room's host is gone (no song with it: nothing is said of the
    /// music until another host is). A blend that host named, not begun here yet, is off
    /// at once, the player told: nobody blends with a host that isn't there, and the
    /// next host plays its own way from where the music is (see `take_over`).
    fn host_gone(&mut self) {
        self.alone_since.get_or_insert_with(Instant::now);
        self.clock.another = true;
        if self.host_was.is_none() {
            self.host_was = ROOM_PARTY.lock().unwrap().as_ref().map(|p| p.host.name.clone());
        }
        let waited = self.mix_early.is_some();
        self.mix_early_off();
        if self.mix_told.take().is_some() && !waited {
            note("the host is gone: its blend isn't made here");
            if let Some(player) = crate::remote::player() {
                player.party_mix(None);
            }
        }
    }

    /// The room's song as its host says it now (see `along_heard`), and how it hands
    /// over to the next, if the host said (`mix`, see `mix_heard`).
    ///
    /// A host's player hands over to the next song a moment before the blend it named
    /// is due (`player::CROSSFADE_ARM_MS`: armed, the speakers begin it on its frame), and
    /// the room hears of the next song from then. Heard here before this listener's own
    /// blend into that song is due (any listener nearer the host than that moment is
    /// long), it is not the room going on without the blend: the blend the player was
    /// told of stays, made when due, and the song is waited for as one blended into
    /// (see `mix_waited`), never started here over it. Only that song, playing, and
    /// only within `MIX_EARLY_MS` of the blend: a skip to it earlier, or to another
    /// song, is played as any.
    fn room_song(&mut self, track: Track, start: i64, playing: bool, cue: bool, mix: Option<PartyMixCue>, now: i64) {
        self.mix_waited(now);
        let waited = playing && self.mix_early.as_ref().is_some_and(|(uri, _)| *uri == track.uri);
        // (Waited for, and the room is on another song, or paused: as any from here.)
        if !waited {
            self.mix_early_off();
        }
        let due = self.mix_told.as_ref().filter(|(c, at)| {
            let from_here = self.along.as_ref().is_some_and(|a| a.track.uri == c.from_uri);
            playing && c.to_uri == track.uri && c.from_uri != c.to_uri && from_here && now <= at + MIX_GRACE_MS && at - now <= MIX_EARLY_MS
        });
        // This player blended into the next song by the room's word, a moment before the
        // room would have, and the room is still on the song before with no blend to
        // come: paused, or the blend called off (or never made there). Back with the
        // room at once, not after `FIRED_WAIT_MS` of the next song played here alone.
        // (A jump of the room's in it is placed already: see `along_heard`.)
        let stays = self.along.as_ref().is_some_and(|a| a.track.uri == track.uri);
        if stays && (!playing || mix.as_ref().is_none_or(|m| m.from_uri != track.uri)) && fired_from(&track.uri) {
            note("the room isn't blending after all: back to its song");
            if let Some(a) = self.along.as_mut() {
                (a.asked, a.placed, a.made) = (None, false, None);
            }
        }
        // (Made already: the room's word of it, as ever.)
        let early = due.map(|(_, at)| *at).filter(|_| !waited && !FIRED.lock().unwrap().as_ref().is_some_and(|f| f.cue.to_uri == track.uri));
        along_heard(&mut self.along, track, start, playing, cue);
        // (Waited for, and the host jumped in it meanwhile: to be placed there, as any,
        // never blended into where the blend named.)
        if waited && self.along.as_ref().is_some_and(|a| !a.placed) {
            self.mix_early_off();
        }
        if let Some(at) = early
            && let Some(a) = self.along.as_mut()
        {
            note(&format!("the room is on {} {} ms before the blend into it: blending as told", a.track.name, at - now));
            (a.asked, a.placed, a.made, a.cue) = (Some(Instant::now()), true, Some(true), false);
            self.mix_early = Some((a.track.uri.clone(), at + MIX_GRACE_MS + MIX_EARLY_SLACK_MS));
        }
        if self.mix_early.is_some() {
            return;
        }
        let room = self.along.as_ref().map(|a| a.track.clone());
        if let Some(room) = room {
            self.mix_heard(mix, &room, playing);
        }
    }

    /// The blend waited for into the room's song said a moment early (see `room_song`):
    /// made by the player, the song plays on as it is, as one blended into before the
    /// room said so; not made by a moment after it was due (the next song wasn't ready,
    /// or isn't what plays here), the song is played here as any, from where the room is.
    fn mix_waited(&mut self, now: i64) {
        let Some((uri, until)) = self.mix_early.clone() else { return };
        if fired_into(&uri) {
            (self.mix_early, self.mix_told) = (None, None);
        } else if now > until {
            self.mix_early_off();
        }
    }

    /// The blend waited for (see `mix_waited`) is off: the player is told, and the
    /// room's song is to be played here as any.
    fn mix_early_off(&mut self) {
        let Some((uri, _)) = self.mix_early.take() else { return };
        self.mix_told = None;
        if let Some(player) = crate::remote::player() {
            player.party_mix(None);
        }
        if let Some(a) = self.along.as_mut().filter(|a| a.track.uri == uri) {
            (a.asked, a.placed, a.made) = (None, false, None);
        }
    }

    /// The room's host said how its song (`room`, `playing` or not) hands over to the
    /// next (`cue`; `None`: it said nothing of it, or no longer does): the player is
    /// told of a blend to make with the room, or that the one it was told of is off, as
    /// that changes. Whether it can (the song here, the next one's audio too, in time)
    /// is the player's to find (see `PlayerHandle::party_mix`): one that can't plays the
    /// next song once the room says, as any.
    /// Never before the host's clock is known here (see `Clock::known`): placed by a
    /// guess, it would be off by as much as the two clocks are. Placed better as more is
    /// heard of it, the player is told again (see `mix_retold`).
    fn mix_heard(&mut self, cue: Option<PartyMixCue>, room: &Track, playing: bool) {
        let now = now_ms();
        let go = cue.as_ref().filter(|_| self.clock.known()).and_then(|c| {
            let local_at = mix_due(c, &room.uri, playing, self.clock.ahead(), now)?;
            let to = mix_target(c, room, &room_queue().unwrap_or_default())?;
            Some(PartyMixGo { cue: c.clone(), from: room.clone(), to, local_at })
        });
        let told = go.as_ref().map(|g| (g.cue.clone(), g.local_at));
        if !mix_retold(self.mix_told.as_ref(), told.as_ref(), now) {
            return;
        }
        self.mix_told = told;
        if let Some(player) = crate::remote::player() {
            player.party_mix(go);
        }
    }

    /// Makes the player do what the room says (see `carry_out`). False once the
    /// listener has gone their own way, and left the room.
    fn carry(&mut self) -> bool {
        self.mix_waited(now_ms());
        let ahead = self.clock.ahead();
        if let Some(a) = self.along.as_mut()
            && !carry_out(a, ahead)
        {
            leave();
            return false;
        }
        true
    }

    /// The listener asked the room to play a song (now, or the next in its queue): it
    /// plays here at once, held at its start for the room to start it with everyone,
    /// without waiting for the host's word (see `Cue`). Not taken up in time, the room's
    /// own song is back (see `tick`).
    fn cue_mine(&mut self, ask: &Value) {
        if !may_steer() {
            return;
        }
        let track = match ask["do"].as_str() {
            Some("song") => heard_track(&ask["track"]),
            Some("next") => room_queue().and_then(|q| q.into_iter().next()).map(|(t, _)| t),
            _ => None,
        };
        let Some(track) = track else { return };
        self.cued.retain(|u| *u != track.uri);
        self.cued.push(track.uri.clone());
        self.cued_at.get_or_insert_with(Instant::now);
        let was = self.along.replace(Along::new(track, 0, false, true));
        if self.before.is_none() {
            self.before = was;
        }
    }

    /// More of the list this listener played in the party, for the host, once the party
    /// is near the end of what it was sent of it (fewer than `LIST_LOW` songs to come),
    /// while it still plays from it (see `LIST`). A few seconds apart at most, for the
    /// host's word of the last to come back.
    fn list_more(&mut self) -> Option<Value> {
        const LIST_LOW: usize = 10;
        if self.more_at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) || room_queue().is_none_or(|q| q.len() >= LIST_LOW) {
            return None;
        }
        let mut rest = LIST_REST.lock().unwrap();
        let (n, songs) = rest.as_mut().filter(|(n, s)| !s.is_empty() && *ROOM_LIST.lock().unwrap() == (public_id(&self.f.by), *n))?;
        let (tracks, used) = window(songs, LIST_WINDOW);
        songs.drain(..used);
        let n = *n;
        drop(rest);
        self.more_at = Some(Instant::now());
        if tracks.is_empty() {
            return None;
        }
        note(&format!("sending more of the list: {} songs", tracks.len()));
        Some(json!({"ask": {"do": "more", "list": n, "tracks": tracks, "by": self.f.by, "seq": ASKED.fetch_add(1, Ordering::Relaxed)}}))
    }

    /// Keeps the player with the room, and says hello. `Some` when the room is done with.
    async fn tick(&mut self, ws: &mut Ws, heard: &mut Heard) -> Option<Listened> {
        let f = &self.f;
        if f.stop.load(Ordering::Relaxed) {
            let _ = ws.close(None).await;
            return Some(Listened::Done);
        }
        if !heard.live.keep(ws).await {
            return Some(Listened::Lost);
        }
        for text in crate::reactions::outgoing() {
            if !put(ws, Message::text(text)).await {
                return Some(Listened::Lost);
            }
        }
        if self.alone_since.is_some_and(|at| at.elapsed() > Duration::from_secs(120)) {
            say("Your friend left the listening party, so listening along ended");
            leave();
            return Some(Listened::Done);
        }
        // A song asked for that the room didn't take up: back to the room's own.
        if self.cued_at.is_some_and(|at| at.elapsed() > CUED_MOST) {
            note("the room didn't play the song asked for: back to its own");
            if let Some(a) = &self.along {
                let_go(&a.track.uri);
                // (A file of the listener's own is played only once the host has a copy
                // of its song to keep the party's time by: see `obey`.)
                if is_private(&a.track.uri) {
                    say(&format!("{} wasn't played in the party: the host has no copy of it", a.track.name));
                }
            }
            self.along = self.before.take().map(|b| Along::new(b.track, b.start, b.playing, false));
            (self.cued, self.cued_at) = (Vec::new(), None);
        }
        if !self.carry() {
            // The listener paused an older host's song (see `carry_out`).
            return Some(Listened::Done);
        }
        if let Some(more) = self.list_more()
            && !put(ws, Message::text(more.to_string())).await
        {
            return Some(Listened::Lost);
        }
        let f = &self.f;
        // Said once the host is known to take asks (an older one has nothing to do with
        // a hello). A song got ready to start with the party is said at once.
        let status = self.along.as_ref().map(status_of).unwrap_or_default();
        MY_STATUS.lock().unwrap().clone_from(&status);
        let ready = self.along.as_ref().map(|a| a.track.uri.clone()).filter(|uri| is_primed(uri)).unwrap_or_default();
        let ready_new = !ready.is_empty() && heard.ready_told.as_deref() != Some(ready.as_str());
        let since = heard.hello_at.map(|at| at.elapsed());
        if f.ctl.load(Ordering::Relaxed) && (ready_new || hello_due(heard.told.as_deref(), &status, SAY_HELLO.load(Ordering::Relaxed), since)) {
            // With the picture the first time on each connection, and again when it changes.
            let again = SAY_HELLO.swap(false, Ordering::Relaxed);
            let pic = (since.is_none() || again).then(crate::profile::picture);
            let msg = hello_msg(&f.by, &who_secret(&f.room.door), &my_name(), &status, pic, ASKED.fetch_add(1, Ordering::Relaxed), &ready);
            if !put(ws, Message::text(msg.to_string())).await {
                return Some(Listened::Lost);
            }
            (heard.told, heard.hello_at, heard.ready_told) = (Some(status), Some(Instant::now()), Some(ready));
        }
        None
    }
}

/// What the room's song (`uri`) says of the songs a listener asked for, playing here
/// already (`cued`, the newest last; `before`, the room's song when they asked).
#[derive(Debug, PartialEq)]
enum Cued {
    /// None asked for.
    None,
    /// The room plays the newest asked for.
    Taken,
    /// The room is still on its way to it: on an earlier one asked for, or its song
    /// from before.
    Coming,
    /// The room went on to another: someone else's came after, or it was turned down
    /// (only the host steers now: `open` false).
    Passed,
}

fn cued_heard(cued: &[String], before: Option<&str>, uri: &str, open: bool) -> Cued {
    match cued.last() {
        None => Cued::None,
        Some(newest) if newest == uri => Cued::Taken,
        _ if !open => Cued::Passed,
        _ if cued.iter().any(|u| u == uri) || before == Some(uri) => Cued::Coming,
        _ => Cued::Passed,
    }
}

/// Whether everyone in the host's party has the song `uri` ready to start together:
/// each that starts songs with the host (`synced`, with the song each has ready), but
/// one that can't play it. An older noobify isn't waited for.
fn all_ready(roster: &[(String, Member)], synced: &[(String, String)], uri: &str) -> bool {
    roster.iter().all(|(by, m)| m.status == CANT || m.status == HOST_ONLY || synced.iter().find(|(b, _)| b == by).is_none_or(|(_, ready)| ready == uri))
}

/// What a listener says of how the room's song plays for them, for the party's list.
fn status_of(a: &Along) -> String {
    if a.cant {
        return CANT.into();
    }
    let Some(player) = crate::remote::player() else { return String::new() };
    let s = player.state.locked();
    let current = s.current().cloned();
    let (loading, failed, playing) = (s.loading, s.failed, s.playing);
    drop(s);
    let ours = a.asked.is_some() && current.as_ref().is_some_and(|t| t.uri == a.track.uri || shared_uri(&t.uri) == a.track.uri);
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
    crate::party_chat::new_host();
    let me = public_id(&f.by);
    let party = ROOM_PARTY.lock().unwrap().take();
    // Who the host that went is in the party (an older one says nothing of it).
    let was_host = party.as_ref().map(|p| p.host.who.clone()).filter(|w| !w.is_empty()).unwrap_or_else(|| WAS_HOST.to_owned());
    // (Steered as it was: an older host's lets everyone. And named as it was.)
    OPEN.store(party.as_ref().is_none_or(|p| p.open), Ordering::Relaxed);
    *TITLE.lock().unwrap() = party.as_ref().and_then(|p| p.title.clone()).unwrap_or_default();
    // A song held here for the room to start goes on now: this noobify starts them.
    let_go_any();
    let mut queue = ROOM_QUEUE.lock().unwrap().take().unwrap_or_default();
    // The party played on from this noobify's own list: what wasn't sent of it yet goes
    // on after the rest, and the list is the host's now.
    let list = std::mem::take(&mut *ROOM_LIST.lock().unwrap());
    let rest = LIST_REST.lock().unwrap().take();
    *LIST.lock().unwrap() = match rest {
        Some((n, rest)) if list == (me.clone(), n) => {
            queue.extend(rest.into_iter().map(|t| (t, me.clone())));
            (HOST.to_owned(), 0)
        }
        _ => list,
    };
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
    *ADDED.lock().unwrap() = credits_taken_over(&queue, &me, &was_host);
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
    // A hand-over with the old host's room, made or not yet, is over (see `forget_mix`):
    // this player plans its own from here. (One made already is where the music is:
    // see `carried_on`.)
    let fired = FIRED.lock().unwrap().clone();
    forget_mix();
    if let Some(player) = crate::remote::player() {
        // (One not begun yet is let go of before the party's queue is taken up, never
        // to put the room's next song in its place: see `PlayerHandle::party_step`.)
        player.party_mix(None);
        // (The party's song as it plays here: someone's file, as the copy found here.)
        let here = player.state.locked().current().map(|t| t.uri.clone());
        let (song, tracks) = carried_on(along.map(|a| a.track.uri.as_str()), here.as_deref(), fired.as_ref(), queue.into_iter().map(|(t, _)| t).collect());
        player.carry_on(song.as_deref(), tracks);
        // The song had run out here, waiting for the old host's next: this one plays it.
        let ended = player.state.locked().ended;
        if ended {
            player.next();
        }
    }
    note("the host left: this noobify hosts the party now");
    say("The host left, so you're the party's host now: what you play, everyone hears");
    // Shared from now on, as a host's song is (and at once, to keep the room waiting
    // as little as can be).
    share_playing();
    crate::remote::repaint();
}

/// Where a party taken over is carried on from (see `take_over`): the song that plays on
/// here (as the player has it; `None`: whatever plays), and the songs after it. The
/// room's song as its host last said it (`room`), which is what plays here (`here`: a
/// file of someone's, as the copy found here), with the room's queue after it. But this
/// player may have blended into the room's next song already, by that host's word
/// (`fired`), the host gone before saying it plays it: then that song is where the
/// music is. It plays on, and the queue goes on after it, never from it again.
fn carried_on(room: Option<&str>, here: Option<&str>, fired: Option<&PartyMixGo>, mut queue: Vec<Track>) -> (Option<String>, Vec<Track>) {
    let plays = |uri: &str| here.is_some_and(|h| h == uri || shared_uri(h) == uri);
    if let Some(f) = fired.filter(|f| room == Some(f.cue.from_uri.as_str()) && f.cue.to_uri != f.cue.from_uri && plays(&f.cue.to_uri)) {
        if queue.first().is_some_and(|t| t.uri == f.cue.to_uri) {
            queue.remove(0);
        }
        return (here.map(str::to_owned), queue);
    }
    let song = room.map(|uri| here.filter(|h| shared_uri(h) == uri).unwrap_or(uri).to_owned());
    (song, queue)
}

/// Who added the songs of a party taken over (`queue`, as its host that went shared it):
/// each stays theirs. That host's own go by who it is in the party (`was_host`), not as
/// the host's, which this noobify (`me`, its id as a member) is now; and this noobify's
/// own are the host's. (As `ADDED` keeps them: the host's own aren't in it.)
fn credits_taken_over(queue: &[(Track, String)], me: &str, was_host: &str) -> Vec<(String, String)> {
    queue
        .iter()
        .map(|(t, by)| (t.uri.clone(), if by == HOST { was_host.to_owned() } else if by == me { HOST.to_owned() } else { by.clone() }))
        .filter(|(_, by)| by != HOST)
        .collect()
}

/// Who added a song of a party taken over from an older host, which says nothing of
/// who it is (see `credits_taken_over`): someone no longer its host, never the new one.
const WAS_HOST: &str = "washost";

/// The room's song as its host says it (`track`, begun at `start` on the host's clock,
/// `playing` or not, `cue`d to start together or not), kept as `along`, the room's song
/// as this listener had it: the same song, moved (a jump to be placed again); or
/// another, to be played here (see `carry_out`) but for the one this player blended
/// into already with the room (see `PartyMixCue`), which plays on as it is, where it is.
fn along_heard(along: &mut Option<Along>, track: Track, start: i64, playing: bool, cue: bool) {
    match along.as_mut().filter(|a| a.track.uri == track.uri) {
        Some(a) => {
            // The host jumped: to be placed again (but for the song started over by
            // the blend this player made with the room: see `took_fired`).
            if (a.start - start).abs() > 1500 && !took_fired(&a.track.uri) {
                a.placed = false;
            }
            (a.start, a.playing) = (start, playing);
        }
        None => {
            let mut a = Along::new(track, start, playing, cue);
            // Blended into here already, with the room: it plays on as it is.
            if took_fired(&a.track.uri) {
                note(&format!("blended into {} with the room", a.track.name));
                (a.asked, a.placed, a.made, a.cue) = (Some(Instant::now()), true, Some(true), false);
            }
            *along = Some(a);
        }
    }
}

/// The most of a room's queue that is listened to: well past what any host shares of
/// its own (see `next_shared`), so no made up one fills this PC's memory.
const MOST_HEARD: usize = 200;

/// The room's queue as its host shares it, each song with who added it.
fn queue_heard(next: &Value) -> Vec<(Track, String)> {
    next.as_array().into_iter().flatten().take(MOST_HEARD).filter_map(|v| Some((heard_track(v)?, v["by"].as_str().unwrap_or(HOST).chars().take(16).collect()))).collect()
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

/// How long a player told to play on is waited for before it is told again.
const PLAY_ON_WAIT: Duration = Duration::from_secs(5);

/// Whether a player found not playing while the room plays (`room_plays`, and its song
/// not `over` here) was paused by the listener: only one this last made play (`made`)
/// and has seen playing since. One `told` to play on and not playing yet (the room
/// paused and played on; what the player is told reaches it a moment later, and the
/// room's next word may be here before that) is the room's doing, never the listener's:
/// nobody is put out of a party by a pause the party made.
fn listener_paused(made: Option<bool>, told: bool, room_plays: bool, playing: bool, over: bool) -> bool {
    made == Some(true) && !told && room_plays && !playing && !over
}

/// Makes the player do what the room says: the song, from where the host is in it,
/// playing or paused. False once the listener has gone their own way (another song
/// than the room's, that this didn't start). `ahead`: how far the host's clock is
/// ahead of this one's (see `Clock`).
fn carry_out(a: &mut Along, ahead: i64) -> bool {
    let Some(player) = crate::remote::player() else { return true };
    let (current, playing, loading, pos, done, failed, error) = {
        let s = player.state.locked();
        (s.current().map(|t| t.uri.clone()), s.playing, s.loading, s.position_ms(), s.ended, s.failed, s.error.clone())
    };
    // (Someone's own file plays here as the same song found here: see `look_for`.)
    let ours = current.as_deref().is_some_and(|c| c == a.track.uri || shared_uri(c) == a.track.uri);
    // A song nobody can play (an older host's file of its own, which it names some other
    // way): the listener waits, quiet, in the room for the host's next song (what was
    // playing here is paused, not left on).
    if !crate::link::playable(&a.track.uri) && !is_private(&a.track.uri) {
        if !a.cant {
            note(&format!("{} can't be played here: waiting for the next song", a.track.name));
            if playing {
                player.toggle();
            }
            a.cant = true;
        }
        return true;
    }
    match a.asked {
        None => {
            // A song the room is to start together (or has named a start for still to
            // come): got ready here, and held at its start till then.
            a.cue = a.cue || (a.playing && a.start > now_ms() + ahead);
            if a.cue {
                a.track.uri.clone_into(&mut HOLD_NEXT.lock().unwrap());
            }
            note(&format!("playing {} by {}", a.track.name, a.track.artists));
            player.play_tracks(vec![a.track.clone()], 0);
            (a.asked, a.placed, a.made, a.told, a.cant, a.length, a.measured) = (Some(Instant::now()), false, None, None, false, None, None);
            return true;
        }
        // Asked, and still on its way (or the player hasn't moved to it yet).
        Some(at) if !ours && at.elapsed() < Duration::from_secs(20) => return true,
        // Nothing plays (the song ran out before the host's next one came): wait.
        Some(_) if current.is_none() => return true,
        // The next song, blended into here with the room (see `PartyMixCue`): the room
        // says it plays it in a moment.
        Some(_) if !ours && fired_onto(&a.track.uri, current.as_deref(), now_ms()) => return true,
        // Something else plays, which the room didn't say to (whatever the listener
        // picks is asked of the room, or of them, first: see `ask`): the room's song
        // again. Nobody is ever taken out of a party for it.
        Some(_) if !ours => {
            note("something else played here: back to the party's song");
            a.asked = None;
            return carry_out(a, ahead);
        }
        Some(_) => {}
    }
    let held = ours && loading && is_primed(&a.track.uri);
    if loading && !held {
        return true;
    }
    // Ready, and held at its start: let go as the room starts it (from where the room
    // is, for one ready only after that).
    if held {
        if !a.playing {
            return true;
        }
        let late = now_ms() + ahead - a.start;
        if late < 0 {
            a.due = Some(Instant::now() + Duration::from_millis(late.unsigned_abs()));
            return true;
        }
        if late > 300 {
            player.seek(late.min(u32::MAX as i64) as u32);
        }
        note(&format!("starting with the room ({late} ms after it)"));
        let_go(&a.track.uri);
        (a.placed, a.made, a.told, a.due) = (true, Some(true), Some(Instant::now()), None);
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
    // (Playing: what the player was told has reached it.)
    if playing {
        a.told = None;
    }
    // The listener paused while the room played on: they went their own way.
    if listener_paused(a.made, a.told.is_some(), a.playing, playing, ended || done) {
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
        // (Told to a moment ago, and not playing yet: it is on its way there. Told
        // again, it might be told to pause instead: see `PlayerHandle::toggle`.)
        if !playing && a.told.is_none_or(|at| at.elapsed() >= PLAY_ON_WAIT) {
            note("playing on");
            player.toggle();
            a.told = Some(Instant::now());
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
    /// Where a song says its artist's page is, is taken only as a YouTube channel or a
    /// SoundCloud profile by its host: anything else would be opened by yt-dlp at one
    /// press of the artist's name, wherever whoever sent it likes.
    #[test]
    fn a_song_from_the_room_leads_nowhere_of_its_senders() {
        for evil in [
            "https://evil.example/videos",
            "https://evil.example//soundcloud.com/x",
            "https://evil.example/?u=//soundcloud.com/x",
            "https://soundcloud.com.evil.example/x",
            "https://soundcloud.com@evil.example/x",
            "https://www.youtube.com@evil.example/channel/UCuAXFkgsw1L7xaCfnd5JJOw",
            "https://evil.example/www.youtube.com/channel/UCuAXFkgsw1L7xaCfnd5JJOw",
            "http://127.0.0.1:47886/soundcloud.com/x",
            "http://169.254.169.254/latest/meta-data",
            "file:///etc/passwd",
            "--exec=calc",
        ] {
            let t = super::heard_track(&serde_json::json!({"uri": "youtube:dQw4w9WgXcQ", "name": "One", "artists": "A", "channel": evil})).expect("the song itself is fine");
            assert_eq!(t.channel, "", "{evil}");
            assert_ne!(crate::youtube::channel_of(&t).as_deref(), Some(evil));
        }
        for good in ["https://www.youtube.com/channel/UCuAXFkgsw1L7xaCfnd5JJOw", "https://soundcloud.com/someone"] {
            let t = super::heard_track(&serde_json::json!({"uri": "youtube:dQw4w9WgXcQ", "name": "One", "artists": "A", "channel": good})).unwrap();
            assert_eq!(t.channel, good);
        }
    }

    /// A song's uri from the room is a whole song's or it is no song: it ends up in file
    /// names, addresses and yt-dlp's arguments.
    #[test]
    fn a_made_up_uri_from_the_room_is_no_song() {
        for evil in ["youtube:CON", "youtube:NUL", "youtube:../../etc/x", "youtube:dQw4w9WgXcQ?x=1", "youtube:dQw4w9WgXcQ&list=x", "youtube:", "soundcloud:../users/1", "soundcloud:1?x", "spotify:track:../../me/player", "deezer:1/../2", "file:///etc/passwd", ""] {
            assert!(super::heard_track(&serde_json::json!({"uri": evil, "name": "One", "artists": "A"})).is_none(), "{evil}");
        }
    }

    /// However long a queue a host sends, only so much of it is kept.
    #[test]
    fn a_rooms_queue_is_only_so_long() {
        let next: Vec<_> = (0..5000).map(|n| serde_json::json!({"uri": format!("youtube:{n:011}"), "name": "One", "artists": "A"})).collect();
        assert_eq!(super::queue_heard(&serde_json::Value::Array(next)).len(), 200);
    }

    use crate::api::Track;

    /// The room paused and played on: the player, told to play on, isn't playing yet
    /// when the room's next word comes. That is no pause of the listener's, and nobody
    /// leaves the party for it; a pause found once the player was seen playing is.
    #[test]
    fn a_pause_the_party_made_is_not_the_listeners() {
        use super::listener_paused;
        // Told to play on, not playing yet: the room's doing.
        assert!(!listener_paused(Some(true), true, true, false, false));
        // Seen playing since, and paused now while the room plays: the listener's.
        assert!(listener_paused(Some(true), false, true, false, false));
        // Never one this didn't make play, nor with the room paused, the song over
        // here, or the player playing.
        assert!(!listener_paused(Some(false), false, true, false, false));
        assert!(!listener_paused(None, false, true, false, false));
        assert!(!listener_paused(Some(true), false, false, false, false));
        assert!(!listener_paused(Some(true), false, true, false, true));
        assert!(!listener_paused(Some(true), false, true, true, false));
    }

    fn song(uri: &str, artist: &str, name: &str, secs: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artist.into(), duration_ms: secs * 1000, ..Default::default() }
    }

    #[test]
    fn a_room_moved_on_from_leaves_the_party_on_the_newer_one_be() {
        use super::*;
        let now = own_room().0;
        STARTED.store(true, Ordering::Relaxed);
        moved_on(Room { door: "olderroom0123456789".into(), token: String::new() }, Moved::Ended);
        assert!(STARTED.load(Ordering::Relaxed), "the party started since goes on");
        assert_eq!(own_room().0, now, "in its own room");
        STARTED.store(false, Ordering::Relaxed);
    }

    #[test]
    fn a_knock_turned_away_is_told_why_and_never_that_nothing_is_shared() {
        use super::turned_away;
        assert_eq!(turned_away(410, ""), "That listening party has ended");
        assert!(turned_away(404, "no party").contains("older one"));
        assert!(turned_away(404, "host away").contains("isn't reachable"));
        // An older relay says only 404: no party there, or its host away just now.
        assert!(turned_away(404, "").contains("isn't reachable"));
        assert_eq!(turned_away(429, "full"), "Your friend's listening party is full");
        assert_eq!(turned_away(429, ""), "Your friend's listening party is full");
        assert!(turned_away(429, "too many knocks").contains("try again"));
        for (status, why) in [(400, ""), (404, ""), (404, "no party"), (404, "host away"), (403, ""), (500, "")] {
            assert!(!turned_away(status, why).contains("sharing"));
        }
    }

    #[test]
    fn someone_s_file_is_played_only_as_the_very_same_song() {
        use super::very_song;
        let want = song("private:0123456789abcdef", "Burial", "Archangel", 239);
        assert!(very_song(&want, &song("deezer:1", "Burial", "Archangel", 241)));
        assert!(very_song(&want, &song("local:2", "burial", "ARCHANGEL", 237)));
        // Its title in brackets aside ("Remastered") is the same song.
        assert!(very_song(&want, &song("deezer:3", "Burial", "Archangel (Remastered)", 239)));
        // More than 3 s longer or shorter, another artist, another title, another take,
        // or a length not known: not it.
        assert!(!very_song(&want, &song("deezer:4", "Burial", "Archangel", 243)));
        assert!(!very_song(&want, &song("deezer:5", "Someone Else", "Archangel", 239)));
        assert!(!very_song(&want, &song("deezer:6", "Burial", "Archangel Two", 239)));
        assert!(!very_song(&want, &song("deezer:7", "Burial", "Archangel (Live)", 239)));
        assert!(!very_song(&want, &song("deezer:8", "Burial", "Archangel", 0)));
        // A song with others on it is its lead artist's.
        assert!(very_song(&song("private:0123456789abcdef", "Burial, Four Tet", "Moth", 425), &song("deezer:9", "Burial", "Moth", 424)));
    }

    #[test]
    fn a_file_goes_by_its_name_alone_and_each_finds_their_own_copy() {
        use super::{find_here, is_private, shareable, shared_uri};
        let file = Track { uri: "local:00000000000000aa".into(), name: "Lonely Tune".into(), artists: "Nobody Known".into(), duration_ms: 140_000, art: Some("file://C:/Users/someone/cover.jpg".into()), ..Default::default() };
        let shared = shareable(&file);
        // Its title, artist and length; never where it is, nor its cover there.
        assert!(is_private(&shared.uri) && !shared.uri.contains("local:"));
        assert_eq!((shared.name.as_str(), shared.artists.as_str(), shared.duration_ms, shared.art.as_deref()), ("Lonely Tune", "Nobody Known", 140_000, None));
        assert_eq!(shared_uri(&file.uri), shared.uri);
        assert!(!serde_json::to_string(&shared).unwrap().contains("someone"));
        // The noobify it is from finds that very file; another, a file of the same song.
        // (One without asks the catalogue, which the party's e2e test covers.)
        let copy = song("local:00000000000000bb", "Nobody Known", "Lonely Tune", 141);
        let other = song("local:00000000000000cc", "Nobody Known", "Another Tune", 140);
        assert_eq!(find_here(&shared, &[other.clone(), file.clone()], |_| true).map(|t| t.uri), Some(file.uri.clone()));
        assert_eq!(find_here(&shared, &[other.clone(), copy.clone()], |_| true).map(|t| t.uri), Some(copy.uri.clone()));
        // A song found here for it is named to the room as that file is.
        super::keep_found(&shared, Some(copy.clone()));
        assert_eq!(shared_uri(&copy.uri), shared.uri);
        assert_eq!(shareable(&copy).uri, shared.uri);
        // Only `private:` and its id is one.
        assert!(!is_private("private:C:/Users/x.mp3") && !is_private("private:0123") && !is_private("youtube:abc"));
    }

    #[test]
    fn a_list_sent_to_the_host_fits_one_message() {
        let long = "x".repeat(150);
        let list: Vec<Track> = (0..200).map(|i| song(&format!("youtube:e2eSon{i:05}"), &long, &long, 200)).collect();
        let (sent, used) = super::window(&list, super::LIST_WINDOW);
        assert!(!sent.is_empty() && sent.len() < 50 && used == sent.len());
        assert!(serde_json::to_string(&sent).unwrap().len() < 6000);
        // Short ones: fifty at most.
        let list: Vec<Track> = (0..200).map(|i| song(&format!("youtube:s{i:010}"), "A", "B", 200)).collect();
        assert_eq!(super::window(&list, super::LIST_WINDOW).0.len(), 50);
        // A song nobody else can find is passed over.
        let list = vec![song("spotify:episode:x", "A", "B", 1), song("youtube:ok000000000", "A", "B", 1)];
        let (sent, used) = super::window(&list, 50);
        assert_eq!((sent.len(), used, sent[0]["uri"].as_str()), (1, 2, Some("youtube:ok000000000")));
    }

    #[test]
    fn showcase_friends_say_how_it_plays_for_them() {
        assert_eq!(super::show_status("soundcloud"), super::STOOD_IN);
        assert_eq!(super::show_status("ready"), super::GETTING_READY);
        assert_eq!(super::show_status(""), super::PLAYING);
        assert_eq!(super::show_status("playing"), super::PLAYING);
        // A set from before parties had friends of its own still reads, with none.
        let set: crate::ShowSet = serde_json::from_str(r#"{"songs": [], "artists": [], "playlists": [], "lyrics": []}"#).unwrap();
        assert!(set.party.is_empty() && set.knock.is_empty());
        let set: crate::ShowSet = serde_json::from_str(r#"{"songs": [], "artists": [], "playlists": [], "lyrics": [], "party": [{"name": "Juno", "picture": "friend-1.jpg"}, {"name": "Rafa", "status": "ready"}]}"#).unwrap();
        assert_eq!((set.party[0].picture.as_str(), set.party[1].status.as_str()), ("friend-1.jpg", "ready"));
    }

    #[test]
    fn rooms_and_keys_are_random_and_fit_the_relay() {
        let (a, b) = (super::random_id(22), super::random_id(22));
        assert_ne!(a, b);
        assert_eq!(a.len(), 22);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn a_song_shared_each_second_only_changes_when_it_does() {
        // (What is shared names the party's members: none joins from another test meanwhile.)
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let t = crate::api::Track { uri: "youtube:abc00000000".into(), name: "One".into(), ..Default::default() };
        let start = || super::SHARED.lock().unwrap().as_ref().unwrap()["start"].as_i64().unwrap();
        let t0 = 1_000_000_000_000i64; // a clock the test sets, so no wait can skew it
        super::share_at(t0, Some((&t, 10_000, true)), &[], None);
        let first = start();
        // A second on, a second further in: the same start.
        super::share_at(t0 + 1000, Some((&t, 11_000, true)), &[], None);
        assert_eq!(start(), first);
        // Paused, it holds still however long it rests.
        super::share_at(t0 + 1000, Some((&t, 11_000, false)), &[], None);
        let paused = start();
        super::share_at(t0 + 301_000, Some((&t, 11_000, false)), &[], None);
        assert_eq!(start(), paused);
        // A jump moves it.
        super::share_at(t0 + 302_000, Some((&t, 60_000, true)), &[], None);
        assert_eq!(start(), t0 + 302_000 - 60_000);
        // A new song held for the party to start together: said at once, not playing
        // and cued, its start held still; then from the start the host names, which
        // holds once it plays.
        let shared = || super::SHARED.lock().unwrap().clone().unwrap();
        let u = crate::api::Track { uri: "youtube:def00000000".into(), name: "Two".into(), ..Default::default() };
        super::share_at(t0, Some((&u, 0, false)), &[], Some(None));
        let cued = shared();
        assert!(cued["track"]["uri"] == "youtube:def00000000" && cued["playing"] == false && cued["cue"] == true);
        super::share_at(t0 + 50, Some((&u, 0, false)), &[], Some(None));
        assert_eq!(shared(), cued);
        let at = t0 + super::START_LEAD;
        super::share_at(t0, Some((&u, 0, false)), &[], Some(Some(at)));
        assert!(shared()["playing"] == true && shared()["start"] == at && shared().get("cue").is_none());
        super::share_at(t0 + 20, Some((&u, 20, true)), &[], None);
        assert_eq!(shared()["start"], at);
        super::share_at(t0 + 21, None, &[], None);
        assert!(super::SHARED.lock().unwrap().is_none());
    }

    #[test]
    fn a_song_a_listener_asked_for_is_kept_until_the_room_plays_it_or_another() {
        use super::{Cued, cued_heard};
        let cued = ["youtube:a".to_owned(), "youtube:b".to_owned()];
        assert_eq!(cued_heard(&[], Some("youtube:old"), "youtube:x", true), Cued::None);
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:b", true), Cued::Taken);
        // The room's song from before, and an earlier one asked for: on its way still.
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:old", true), Cued::Coming);
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:a", true), Cued::Coming);
        // Another: turned down, or someone else's came after.
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:x", true), Cued::Passed);
        // Only the host steers now (they turned that off as it was asked): the host
        // queued it or didn't do it, so it isn't waited for, and the room's song is back.
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:old", false), Cued::Passed);
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:a", false), Cued::Passed);
        // (One the room took up before that still is.)
        assert_eq!(cued_heard(&cued, Some("youtube:old"), "youtube:b", false), Cued::Taken);
        assert_eq!(cued_heard(&[], Some("youtube:old"), "youtube:x", false), Cued::None);
    }

    #[test]
    fn the_party_starts_a_song_once_all_who_start_together_have_it_ready() {
        use super::{CANT, Member, all_ready};
        let m = |status: &str| Member { id: "x".into(), name: "A".into(), status: status.into(), lead: true, ..Default::default() };
        let roster = vec![("ana".to_owned(), m("")), ("bo".to_owned(), m("")), ("older".to_owned(), m(""))];
        let mut synced = vec![("ana".to_owned(), "youtube:a".to_owned()), ("bo".to_owned(), String::new())];
        // Bo isn't ready yet; an older noobify, which doesn't say, isn't waited for.
        assert!(!all_ready(&roster, &synced, "youtube:a"));
        synced[1].1 = "youtube:a".into();
        assert!(all_ready(&roster, &synced, "youtube:a"));
        // Ready for another song is not ready for this one; one that can't play it isn't waited for.
        assert!(!all_ready(&roster, &synced, "youtube:b"));
        let roster = vec![("ana".to_owned(), m(CANT)), ("bo".to_owned(), m(CANT))];
        assert!(all_ready(&roster, &synced, "youtube:b"));
    }

    #[test]
    fn a_new_party_lets_everyone_steer_it() {
        assert!(super::party_open());
        assert!(super::own_party().open);
    }

    #[test]
    fn a_listener_s_song_must_be_playable_and_its_cover_from_a_known_place() {
        assert!(crate::link::playable("youtube:dQw4w9WgXcQ"));
        assert!(crate::link::playable("spotify:track:4uLU6hMCjMI75M1A2tKUQC"));
        assert!(!crate::link::playable("local:C:/Users/x/song.mp3"));
    }

    #[test]
    fn covers_heard_from_the_room_come_only_from_known_places() {
        for (art, kept) in [("https://i.ytimg.com/vi/x/hq.jpg", true), ("file://\\\\evil\\share\\x.jpg", false), ("file:///C:/Users/me/x.jpg", false), ("http://i.ytimg.com/x", false), ("https://evil.example/x.jpg", false), ("https://i.ytimg.com@evil.example/x", false), ("https://ytimg.com.evil.example/x", false)] {
            let heard = super::heard_track(&serde_json::json!({"uri": "youtube:dQw4w9WgXcQ", "name": "x", "art": art, "art_big": art})).unwrap();
            assert_eq!(heard.art.is_some(), kept, "{art}");
            assert_eq!(heard.art_big.is_some(), kept, "{art}");
        }
    }

    #[test]
    fn a_file_of_the_hosts_never_shows_where_it_is() {
        let file = crate::api::Track { uri: "local:C:/Users/listener/Music/demo.mp3".into(), name: "Demo".into(), artists: "Me".into(), art: Some("file:///C:/Users/listener/Music/cover.jpg".into()), duration_ms: 1000, ..Default::default() };
        let said = serde_json::to_string(&(super::shareable(&file), super::next_shared(std::slice::from_ref(&file)))).unwrap();
        assert!(!said.contains("Users") && !said.contains("listener") && !said.contains("file:"), "{said}");
        let shared = super::shareable(&file);
        assert!(shared.uri.starts_with(super::PRIVATE) && shared.name == "Demo" && !crate::link::playable(&shared.uri));
        // The same file is the same song to the room, song after song.
        assert_eq!(super::shareable(&file).uri, shared.uri);
        let yt = crate::api::Track { uri: "youtube:dQw4w9WgXcQ".into(), ..Default::default() };
        assert_eq!(super::shareable(&yt).uri, yt.uri);
        assert!(!crate::link::playable("youtube:a b"));
        assert!(super::cover_from_known_place("https://i.scdn.co/image/ab67616d"));
        assert!(super::cover_from_known_place("https://i.ytimg.com/vi/x/hqdefault.jpg"));
        assert!(!super::cover_from_known_place("http://i.scdn.co/image/x"));
        assert!(!super::cover_from_known_place("https://evil.example/i.scdn.co/x"));
        assert!(!super::cover_from_known_place("https://notscdn.co/x"));
        assert!(!super::cover_from_known_place("https://i.scdn.co.evil.example/x"));
        // A name and password before the host: the host is what comes after them.
        // (Here too: nothing of what plays goes to the room for a Discord status that
        // can't show, with Discord closed.)
        assert!(super::discord_shows(true, true));
        assert!(!super::discord_shows(true, false) && !super::discord_shows(false, true));
        assert!(!super::cover_from_known_place("https://i.scdn.co:x@evil.com/x"));
        assert!(!super::cover_from_known_place("https://i.scdn.co@evil.com/x"));
        assert!(!super::cover_from_known_place("https://evil.com@i.scdn.co/x"));
        assert!(super::cover_from_known_place("https://I.SCDN.CO/image/x"));
    }

    #[test]
    fn a_jump_meant_for_an_earlier_song_is_not_made_in_this_one() {
        use serde_json::json;
        // The host's queue goes with the song (made small enough for the relay as it
        // goes: see `fit_now`).
        let long = super::Track { uri: "youtube:".to_owned() + &"x".repeat(11), name: "N".repeat(200), artists: "A".repeat(200), art: Some("https://".to_owned() + &"i".repeat(200)), ..Default::default() };
        let next = super::next_shared(&vec![long; 40]);
        assert!(!next.is_empty() && next.len() <= 15);
        let back: Vec<super::Track> = serde_json::from_value(serde_json::Value::Array(next)).unwrap();
        assert_eq!(back[0].name.len(), 200);
        let seek = |uri: &str| json!({"do": "seek", "ms": 1000, "uri": uri});
        assert!(super::for_this_song(&seek("youtube:a0000000000"), Some("youtube:a0000000000")));
        assert!(!super::for_this_song(&seek("youtube:a0000000000"), Some("youtube:b0000000000")));
        assert!(!super::for_this_song(&json!({"do": "next", "uri": "youtube:a0000000000"}), Some("youtube:b0000000000")));
        // Pausing fits any song; an older listener's asks say no song.
        assert!(super::for_this_song(&json!({"do": "pause", "uri": "youtube:a0000000000"}), Some("youtube:b0000000000")));
        assert!(super::for_this_song(&json!({"do": "seek", "ms": 1000}), Some("youtube:b0000000000")));
        // A file of the host's own: the room knows it by another name than the player
        // here does, and a listener's jump, next or back names it that way.
        let file = super::Track { uri: "local:/music/song.mp3".into(), name: "Song".into(), ..Default::default() };
        let told = super::shareable(&file).uri;
        assert!(super::is_private(&told) && told != file.uri);
        for what in ["seek", "next", "prev"] {
            assert!(super::for_this_song(&json!({"do": what, "ms": 1000, "uri": told}), Some(&file.uri)), "{what}");
            assert!(!super::for_this_song(&json!({"do": what, "ms": 1000, "uri": told}), Some("local:/music/other.mp3")), "{what}");
        }
        assert!(!super::for_this_song(&seek("youtube:a0000000000"), None));
    }

    /// A song in the host's queue is taken out or moved by the name the room was told:
    /// a file of the host's own too, which the queue shared names another way than the
    /// player here does (the listener's "drop" and "move" found no such song).
    #[test]
    fn a_host_s_file_in_the_queue_is_found_by_the_name_the_room_was_told() {
        let file = super::Track { uri: "local:/music/queued.mp3".into(), name: "Queued".into(), ..Default::default() };
        let told = super::next_shared(std::slice::from_ref(&file))[0]["uri"].as_str().unwrap().to_owned();
        assert!(super::is_private(&told) && told != file.uri);
        assert!(super::told_as(&file.uri, &told));
        assert!(!super::told_as("local:/music/another.mp3", &told));
        // (A song any noobify can find goes by its own name, there and here.)
        assert!(super::told_as("youtube:abc00000000", "youtube:abc00000000") && !super::told_as("youtube:abc00000000", "youtube:abd00000000"));
        // As `obey` looks one up for "drop" and "move".
        let code = include_str!("along.rs");
        let obey = &code[code.find("fn obey(ask: &Value)").unwrap()..code.find("fn told_as").unwrap()];
        assert!(obey.contains("s.queue.get(i).is_some_and(|t| told_as(&t.uri, uri))") && !obey.contains("|t| t.uri == uri"));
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
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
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
            assert!(m.to_string().len() <= super::MOST_SENT);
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

        // The host says who is next in line when that changes, and for a listener's new
        // connection (their first hello on it carries their picture), not for each hello
        // that only says how the song plays for them.
        let mut hosting = super::Hosting::new();
        hosting.heirs_told = Some(super::heirs());
        hosting.heard(&json!({"ask": {"do": "hello", "by": c, "name": "Cy", "lead": true, "st": super::GETTING_READY}}).to_string());
        assert_eq!(hosting.heirs_told, Some(super::heirs()));
        hosting.heard(&json!({"ask": {"do": "hello", "by": c, "name": "Cy", "lead": true, "pic": null}}).to_string());
        assert!(hosting.heirs_told.is_none());
        hosting.heirs_told = Some(super::heirs());
        super::gone(Some(c), None);
        assert_ne!(hosting.heirs_told, Some(super::heirs()));
        // The relay slowed the host: all of it is said again, in a moment.
        hosting.heirs_told = Some(super::heirs());
        hosting.heard(r#"{"slow": true}"#);
        assert!(hosting.again && hosting.heirs_told.is_none() && !hosting.pace.may(std::time::Instant::now()));

        // The host puts someone out: the relay is told who (by the id they ask by), to
        // take back the token they came in with, at once whatever the pace.
        let link = super::invite_pass().unwrap();
        super::remove(&super::public_id(old), true);
        assert!(super::OUTBOX.lock().unwrap().iter().any(|m| m["remove"] == old && m["block"] == true));
        // Blocked, the invite link they have no longer lets them straight back in by
        // another name: the party's pass is a new one.
        assert!(!super::is_our_pass(Some(&link)), "the old link still lets in");
        let link = super::invite_pass().unwrap();
        assert!(super::always_goes(&json!({"remove": old})));
        assert!(!super::ROSTER.lock().unwrap().iter().any(|(b, _)| b == old));
        // Blocked, their words still on the way never put them back: a hello sent as they
        // were put out, handed on before the relay heard of the block, or after it said
        // they left (as an e2e run saw, 1.6 s on); with their picture, as a first hello
        // on a connection has it; or from the same noobify on another connection.
        let seq = std::cell::Cell::new(100);
        let late = |extra: serde_json::Value| {
            seq.set(seq.get() + 1);
            let mut ask = json!({"do": "hello", "by": old, "name": "Old", "seq": seq.get()});
            ask.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            json!({"ask": ask}).to_string()
        };
        let in_it = || super::ROSTER.lock().unwrap().iter().any(|(b, m)| b == old || m.id == super::public_id(old));
        hosting.heard(&late(json!({"st": super::PLAYING})));
        assert!(!in_it(), "a hello on its way as they were blocked");
        hosting.heard(&json!({"left": old}).to_string());
        hosting.heard(&late(json!({"pic": null})));
        assert!(!in_it(), "a hello the relay hands on after it said they left");
        hosting.heard(&late(json!({"lead": true, "sync": true, "ready": "youtube:x"})));
        assert!(!in_it() && !super::SYNCED.lock().unwrap().iter().any(|(b, _)| b == old), "nor counted as one to start songs with");
        assert!(super::from_blocked(&json!({"do": "song", "by": old})) && !super::from_blocked(&json!({"do": "song", "by": c})), "nor is anything else they ask done");
        // Blocked: a knock by their name (whatever is hidden in it) is turned down unasked.
        hosting.heard(&json!({"knock": {"id": "k1", "name": "OLD\u{202e}"}}).to_string());
        assert!(super::OUTBOX.lock().unwrap().iter().any(|m| m["no"] == "k1"));
        assert!(!super::requests().iter().any(|r| r.id == "k1"));
        // Anyone else's is the host's to answer, by the name it says, as said, never vouched for.
        hosting.heard(&json!({"knock": {"id": "k2", "name": "Dee\u{200b}\u{2066}"}}).to_string());
        let r = super::requests().into_iter().find(|r| r.id == "k2").unwrap();
        assert_eq!(r.who(), "Someone who says they are Dee");
        // One put out before the relay named them (a party taken over) is put out once it does.
        super::hello(&json!({"by": "late00000001", "name": "Late"}));
        let late = super::public_id("late00000001");
        super::ROSTER.lock().unwrap().iter_mut().filter(|(_, m)| m.id == late).for_each(|(b, _)| b.clear());
        super::remove(&late, false);
        // (Only put out, not blocked: the link stays as it was.)
        assert!(super::is_our_pass(Some(&link)));
        assert!(!super::OUTBOX.lock().unwrap().iter().any(|m| m["remove"] == "late00000001"));
        super::gone(None, Some(&[json!("late00000001")]));
        assert!(super::OUTBOX.lock().unwrap().iter().any(|m| m["remove"] == "late00000001" && m["block"] == false));
        super::REQUESTS.lock().unwrap().clear();
        super::BLOCKED.lock().unwrap().clear();
        super::ROSTER.lock().unwrap().clear();
        super::OUTBOX.lock().unwrap().clear();
    }

    #[test]
    fn what_the_room_says_comes_clean_of_anything_hidden() {
        use super::clean;
        // Turned around, hidden, joined, or drawn as an icon (the host's crown): gone.
        assert_eq!(clean("Ana\u{202e}gnp.exe", 64), "Anagnp.exe");
        assert_eq!(clean("A\u{200b}n\u{200c}a\u{2066}\u{2069}\u{feff}\u{ad}", 64), "Ana");
        assert_eq!(clean("Host \u{f01a5}\u{e000}", 64), "Host");
        assert_eq!(clean("\u{3164}\u{115f}", 64), "");
        assert_eq!(clean("tab\there\nnow\u{2028}too", 64), "tab here now too");
        assert_eq!(clean("  lots   of   room  ", 64), "lots of room");
        // A joiner between emoji makes one of them, and stays; any other goes.
        assert_eq!(clean("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} a\u{200d}b", 64), "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} ab");
        assert_eq!(clean("\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}", 64), "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}");
        // Accents and other scripts are words like any.
        assert_eq!(clean("Zo\u{eb} \u{5e9}\u{5dc}\u{5d5}\u{5dd} Bj\u{f6}rk", 64), "Zo\u{eb} \u{5e9}\u{5dc}\u{5d5}\u{5dd} Bj\u{f6}rk");
        assert_eq!(clean("abcdef", 3), "abc");
        // A song heard from the room too.
        let t = super::heard_track(&serde_json::json!({"uri": "youtube:abc00000000", "name": "One\u{202e}", "artists": "\u{200b}A", "album": "B\u{2067}"})).unwrap();
        assert_eq!((t.name.as_str(), t.artists.as_str(), t.album.as_str()), ("One", "A", "B"));
    }

    #[test]
    fn a_new_ask_is_told_of_once_and_an_ask_again_anew() {
        let ask = |id: &str, seq| super::Request { seq, ..super::Request::new(id, "Dee", false) };
        let mut seen = 0;
        let asks = vec![ask("a", 3), ask("b", 4)];
        assert_eq!(super::new_asks(&mut seen, &asks).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(seen, 4);
        // Shown, they aren't new on the next frame, nor once one is answered.
        assert!(super::new_asks(&mut seen, &asks).is_empty());
        assert!(super::new_asks(&mut seen, &asks[1..]).is_empty());
        // Nor is anything once all are answered: what was seen stays seen.
        assert!(super::new_asks(&mut seen, &[]).is_empty() && seen == 4);
        // The same friend asking again is a new ask (`asked_to_join` numbers it anew).
        assert_eq!(super::new_asks(&mut seen, &[ask("b", 4), ask("a", 5)]).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn a_join_secret_is_the_door_and_pass_and_nothing_else() {
        use super::*;
        // (The pass is the party's, as a block changes it: see the test of putting out.)
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let door = "joindoor0123456789abcd";
        let pass = random_id(24);
        let secret = secret_for(door, &pass);
        assert_eq!(secret, format!("{door}.{pass}"));
        assert_eq!(read_join_secret(&secret), Some((door.to_owned(), pass.clone())));
        // Within Discord's 128 characters, the longest door and pass the relay takes too.
        assert!(secret_for(&"d".repeat(40), &"p".repeat(64)).len() <= 128);
        // Anything else isn't one: an older noobify's ("3", a door and a token), a song's,
        // a door or pass the relay wouldn't take, or something more besides.
        for not in [format!("3\t{door}\ttok0123456789abcdefgh"), "1\t0\tyoutube:abc\t1000\tX\tA".into(), format!("{door}."), format!(".{pass}"), format!("short.{pass}"), format!("{door}.short"), format!("{door}.{pass}.more"), format!("{door}.{pass}&x=1"), format!("{door}/x.{pass}")] {
            assert_eq!(read_join_secret(&not), None, "{not}");
        }
        // The pass is random, the same for the party until reset, and one never made
        // (or another) isn't it.
        let first = invite_pass().unwrap();
        assert!(fits_pass(&first) && first.len() == 24);
        assert_eq!(invite_pass().unwrap(), first);
        assert!(is_our_pass(Some(&first)) && !is_our_pass(None) && !is_our_pass(Some(&pass)) && !is_our_pass(Some("")));
        reset_link();
        let second = invite_pass().unwrap();
        assert_ne!(second, first);
        assert!(!is_our_pass(Some(&first)) && is_our_pass(Some(&second)));
        assert!(same_secret("abc", "abc") && !same_secret("abc", "abd") && !same_secret("abc", "abcd"));
    }

    #[test]
    fn a_knock_with_the_link_comes_straight_in_unless_the_host_says_otherwise() {
        use super::{Knocked, on_knock};
        // (blocked, put out, pass, straight in, accepted on Discord)
        assert_eq!(on_knock(false, false, true, true, false), Knocked::In, "the link, joining straight in: in at once");
        assert_eq!(on_knock(false, false, true, false, false), Knocked::Ask, "the party asks first: asked");
        assert_eq!(on_knock(false, false, true, false, true), Knocked::In, "unless just accepted on Discord");
        assert_eq!(on_knock(false, false, false, true, false), Knocked::Ask, "no pass (a door off a public status, an older noobify): asked");
        assert_eq!(on_knock(false, false, false, true, true), Knocked::Ask, "and an accept on Discord is no pass");
        assert_eq!(on_knock(false, true, true, true, false), Knocked::Ask, "put out of the party: asked, pass or not");
        assert_eq!(on_knock(true, false, true, true, false), Knocked::No, "blocked: turned down, pass or not");
        assert_eq!(on_knock(true, false, false, false, true), Knocked::No);
    }

    #[test]
    fn a_party_link_pasted_is_its_door_and_pass() {
        let door = "pastedoor0123456789abc";
        let pass = "pass0123456789abcdefghij";
        let site = super::site();
        for link in [format!("{site}/p/{door}?k={pass}"), format!("  https://noobify.xyz/p/{door}/?k={pass}#x "), format!("https://www.noobify.xyz/p/{door}?x=1&k={pass}")] {
            assert_eq!(super::party_link(&link), Some((door.to_owned(), pass.to_owned())), "{link}");
        }
        // Without a pass (a listener's invite), or a pass that isn't one: the door alone.
        assert_eq!(super::party_link(&format!("https://noobify.xyz/p/{door}")), Some((door.to_owned(), String::new())));
        assert_eq!(super::party_link(&format!("https://noobify.xyz/p/{door}?k=a%20b")), Some((door.to_owned(), String::new())));
        // Anything else is searched for as before: another site, a song's page, a door
        // the relay wouldn't take.
        for not in [format!("https://example.com/p/{door}?k={pass}"), format!("https://noobify.xyz.example.com/p/{door}"), format!("https://noobify.xyz/play?d={door}"), "https://noobify.xyz/p/short".into(), format!("https://noobify.xyz/p/{door}/more"), "never gonna give you up".into()] {
            assert_eq!(super::party_link(&not), None, "{not}");
        }
    }

    #[test]
    fn a_link_knocks_at_once_and_once() {
        let door = "linkdoor0123456789abcd";
        // The page's button was the listener's say: the link knocks straight away,
        // naming the song (without what is hidden in its words).
        crate::link::open(&format!("noobify://along?d={door}&t=Mellow%20My%20Man&a=The%20Roots%E2%80%AE"));
        assert_eq!(super::knocking_for().as_deref(), Some("Mellow My Man by The Roots"));
        // The same link again (the button clicked twice) is that same knock.
        let first = super::KNOCKING.lock().unwrap().as_ref().map(|(.., stop)| stop.clone()).unwrap();
        crate::link::open(&format!("noobify://along?d={door}"));
        assert!(!first.load(std::sync::atomic::Ordering::Relaxed));
        assert_eq!(super::knocking_for().as_deref(), Some("Mellow My Man by The Roots"));
        super::stop_knocking();
        assert!(first.load(std::sync::atomic::Ordering::Relaxed) && !super::knocking());
        // An older page's link, the door alone: knocks all the same.
        crate::link::open(&format!("noobify://along?d={door}"));
        assert_eq!(super::knocking_for(), Some(String::new()));
        super::stop_knocking();
        // Never at a door that isn't one, nor at this noobify's own.
        crate::link::open("noobify://along?d=no%20door");
        crate::link::open(&format!("noobify://along?d={}", super::own_room().0.door));
        assert!(!super::knocking());
        // Nor is a room without a token followed (the oldest noobifys'): nothing lets
        // anyone in there but knowing of it.
        super::follow(super::Room { door: door.into(), token: String::new() });
        assert!(super::following().is_none());
    }

    #[test]
    fn a_file_s_name_in_the_room_is_keyed_to_this_install() {
        let path = "file:C:/Users/listener/Music/song.mp3";
        let id = super::private_id(path);
        assert_eq!(id, super::private_id(path));
        assert_ne!(id, super::private_id("file:C:/Users/listener/Music/other.mp3"));
        // Not what anyone guessing the place could make of it: the old unkeyed hash, or
        // a plain one.
        let mut fnv = 0xcbf29ce484222325u64;
        path.bytes().for_each(|b| fnv = (fnv ^ b as u64).wrapping_mul(0x100000001b3));
        assert_ne!(id, format!("{fnv:016x}"));
        use sha2::Digest;
        let plain: String = sha2::Sha256::digest(format!("noobify private file {path}").as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
        assert_ne!(id, plain);
    }

    #[test]
    fn a_member_adds_only_so_many_songs_while_the_host_steers() {
        use super::*;
        assert_eq!(may_add(0, 0), MOST_ADDED_A_MINUTE);
        assert_eq!(may_add(MOST_ADDED_A_MINUTE, 0), 0);
        assert_eq!(may_add(3, MOST_WAITING - 2), 2);
        assert_eq!(may_add(0, MOST_WAITING + 5), 0);
        let now = std::time::Instant::now();
        ADDS.lock().unwrap().extend(std::iter::repeat_n(("flooder0001".to_owned(), now), 12));
        assert_eq!(adds_lately("flooder0001", now), 12);
        assert_eq!(may_add(adds_lately("flooder0001", now), 0), 0);
        assert_eq!(adds_lately("flooder0001", now + std::time::Duration::from_secs(61)), 0);
    }

    /// One policy says what a party lets this noobify do, as the Track 3 fixes had it
    /// each in its own place: a guest's shuffle and repeat are the host's (their own
    /// kept), Play next goes to the end where only the host steers, and a song picked
    /// from the queue or For You is the party's when the guest steers, else they are
    /// asked about leaving. Alone and hosting, everything is one's own.
    #[test]
    fn one_policy_says_what_a_party_lets_a_listener_do() {
        use super::{Action as A, Capability, Outcome as O, PartyRole as R};
        let solo = Capability::of(false, false, false, true);
        let host = Capability::of(false, true, true, false);
        let open = Capability::of(true, false, true, true);
        let only = Capability::of(true, false, true, false);
        // (An older host: it takes no asks, and says nothing of who steers.)
        let old = Capability::of(true, false, false, true);
        assert_eq!([solo.role, host.role, open.role, only.role, old.role], [R::Solo, R::Host, R::GuestOpen, R::GuestListenOnly, R::GuestOpen]);
        assert_eq!(R::ALL.map(R::guest), [false, false, true, true]);
        for c in [solo, host] {
            assert!(A::ALL.iter().all(|a| c.outcome(*a) == O::Own), "{c:?}");
            assert!(c.plays_next() && !c.steers() && !c.asks);
        }
        for c in [open, only, old] {
            assert!(!c.can(A::Shuffle) && !c.can(A::Repeat), "{c:?}");
            assert_eq!((c.outcome(A::Shuffle), c.outcome(A::Repeat)), (O::Hosts, O::Hosts));
        }
        assert_eq!([open.outcome(A::PlayNext), open.outcome(A::QueueClick), open.outcome(A::ForYou)], [O::Party, O::Party, O::Party]);
        assert_eq!([only.outcome(A::PlayNext), only.outcome(A::QueueClick), only.outcome(A::ForYou)], [O::AtEnd, O::Leave, O::Leave]);
        assert_eq!([old.outcome(A::PlayNext), old.outcome(A::QueueClick), old.outcome(A::ForYou)], [O::Own, O::Leave, O::Leave]);
        assert!(open.steers() && !only.steers() && !old.steers());
        assert!(open.plays_next() && !only.plays_next() && old.plays_next());
        // Not along, whether a followed host would take asks is nothing.
        assert!(!Capability::of(false, false, true, false).asks);
        // Here and now, in no party; and listening along (said for this thread alone).
        assert_eq!(super::capability(), solo);
        super::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        let c = super::capability();
        super::LISTENING_ALONG_HERE.with(|l| l.set(None));
        assert!(c.role.guest() && !c.can(A::Shuffle) && !c.steers());
        // The player's own shuffle and the pages ask it, and nothing else decides.
        let player = include_str!("player.rs");
        assert_eq!(player.matches("crate::along::capability().can(crate::along::Action::Shuffle)").count(), 2);
        let views = include_str!("views.rs");
        let code = &views[..views.find("#[cfg(test)]").unwrap()];
        assert!(!code.contains("crate::along::steering()") && !code.contains("crate::along::may_steer()"));
        assert_eq!(code.matches("queued_words(").count(), 2);
        assert_eq!(code.matches("crate::along::capability().plays_next(), crate::along::room_to_add())").count(), 2);
    }

    /// The listener's own noobify reckons the same, to say so when a song of theirs
    /// wouldn't be added (the host says nothing of it): only while the host alone steers.
    #[test]
    fn a_listener_is_told_when_the_host_would_add_no_more_of_theirs() {
        use super::*;
        assert_eq!(room_for(true, MOST_ADDED_A_MINUTE, MOST_WAITING), None);
        assert_eq!(room_for(false, 0, 0), Some(MOST_ADDED_A_MINUTE));
        assert_eq!(room_for(false, MOST_ADDED_A_MINUTE, 0), Some(0));
        assert_eq!(room_for(false, 0, MOST_WAITING), Some(0));
        // (Outside a party, any number; and never unsaid: the ask says why.)
        assert_eq!(room_to_add(), None);
        let code = include_str!("along.rs");
        let ask = &code[code.find("pub fn ask(what: Ask) -> bool").unwrap()..code.find("static FOLLOWING").unwrap()];
        assert!(ask.contains("if room == Some(0) {\n                say(ADDED_MOST);\n                return true;"));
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

    /// Only a host that says so keeps the steering to itself: one that says nothing of
    /// it (or nothing that reads as yes or no) lets everyone, as an older host does.
    #[test]
    fn a_party_whose_host_does_not_say_who_steers_lets_everyone() {
        use serde_json::json;
        let party = |open: Option<serde_json::Value>| {
            let mut said = json!({"host": {"id": "host", "name": "Kim"}, "members": [{"id": "abc", "name": "Ana"}]});
            if let Some(open) = open {
                said["open"] = open;
            }
            super::party_heard(&said, 1, "abc").unwrap().open
        };
        assert!(party(None));
        assert!(party(Some(json!(true))));
        assert!(!party(Some(json!(false))));
        assert!(party(Some(serde_json::Value::Null)));
        assert!(party(Some(json!("no"))));
    }

    #[test]
    fn a_party_s_name_is_one_clean_line_of_48_characters_at_most() {
        use super::{MOST_TITLE, clean_title};
        assert_eq!(clean_title("  Friday mix  "), Some("Friday mix".into()));
        // Blank, or nothing but what isn't drawn: no name ("Listening party").
        for blank in ["", "   ", "\n\t", "\u{200b}\u{202e}", "\u{7}\u{1b}"] {
            assert_eq!(clean_title(blank), None, "{blank:?}");
        }
        // Control characters and line breaks go; what is around them stays, one line.
        assert_eq!(clean_title("Late\u{7}\nnight\r\u{1b}[31m vibes").as_deref(), Some("Late night [31m vibes"));
        // Right-to-left overrides and zero-width spaces, which hide what is around them.
        assert_eq!(clean_title("a\u{202e}b\u{200b}c").as_deref(), Some("abc"));
        // Held to 48 characters (as people see them counted: not bytes), then trimmed.
        let long = "\u{1f525}".repeat(60);
        assert_eq!(clean_title(&long).unwrap().chars().count(), MOST_TITLE);
        let spaced = format!("{} tail", "x".repeat(47));
        assert_eq!(clean_title(&spaced).unwrap(), "x".repeat(47), "no space left at the end");
        // Emoji joined into one keep their joiner.
        assert_eq!(clean_title("\u{1f469}\u{200d}\u{1f3a4} night").as_deref(), Some("\u{1f469}\u{200d}\u{1f3a4} night"));
    }

    #[test]
    fn a_party_s_name_goes_to_its_listeners_and_comes_back_clean() {
        use super::{HOST, Member, Party, party_heard, party_json};
        let host = Member { id: HOST.into(), name: "Kim".into(), ..Default::default() };
        let party = |title: Option<&str>| Party { host: host.clone(), members: Vec::new(), unnamed: 0, open: true, me: HOST.into(), title: title.map(str::to_owned) };
        // Said as it is, and read back the same.
        let said = party_json(&party(Some("Friday mix \u{1f319}")));
        assert_eq!(said["title"], "Friday mix \u{1f319}");
        assert_eq!(party_heard(&said, 0, "abc").unwrap().title.as_deref(), Some("Friday mix \u{1f319}"));
        // None: nothing said of it, and none heard (an older host says none either).
        let said = party_json(&party(None));
        assert!(said.get("title").is_none());
        assert_eq!(party_heard(&said, 0, "abc").unwrap().title, None);
        // A host that says more than it may, or what isn't a line, is held to one.
        let mut said = party_json(&party(None));
        said["title"] = serde_json::json!(format!("  Bad\u{202e}\n{}", "y".repeat(100)));
        let heard = party_heard(&said, 0, "abc").unwrap().title.unwrap();
        assert!(heard.starts_with("Bad y") && heard.chars().count() == super::MOST_TITLE);
        for odd in [serde_json::json!(7), serde_json::json!(""), serde_json::json!(" \u{200b} "), serde_json::Value::Null] {
            said["title"] = odd;
            assert_eq!(party_heard(&said, 0, "abc").unwrap().title, None);
        }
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
        let q = super::queue_heard(&json!([{"uri": "youtube:a0000000000", "name": "A", "by": "abc"}, {"uri": "youtube:b0000000000", "name": "B"}]));
        assert_eq!((q[0].1.as_str(), q[1].1.as_str()), ("abc", super::HOST));
    }

    #[test]
    fn a_room_has_one_party_that_does_not_give_the_room_away() {
        let room = "Rm0123456789abcdefghij";
        assert_eq!(super::party_id(room), super::party_id(room));
        assert_ne!(super::party_id(room), super::party_id("Rm0123456789abcdefghiX"));
        assert!(!super::party_id(room).contains(room));
    }

    #[test]
    fn the_song_always_fits_one_message_to_the_relay() {
        use serde_json::json;
        let long = |n: usize| super::Track { uri: format!("youtube:{n:011}"), name: "N".repeat(200), artists: "A".repeat(200), album: "L".repeat(200), art: Some("https://".to_owned() + &"i".repeat(200)), ..Default::default() };
        let next: Vec<super::Track> = (0..15).map(long).collect();
        let members: Vec<super::Member> = (0..9).map(|i| super::Member { id: format!("{i:012}"), name: "M".repeat(32), status: "S".repeat(60), lead: true, who: "f".repeat(12) }).collect();
        let party = json!({"host": {"id": "host", "name": "H".repeat(32), "status": "S".repeat(60)}, "members": members, "open": true});
        let now = json!({"track": long(99), "start": 1, "playing": true, "ctl": true, "next": super::next_shared(&next), "party": party});
        let text = super::fit_now(&now, 1_700_000_000_000).unwrap();
        assert!(text.len() <= super::MOST_SENT);
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        // Songs to come left off the end, and no more than that.
        let kept = back["now"]["next"].as_array().unwrap().len();
        assert!(kept > 0 && kept < 15);
        assert_eq!(back["now"]["party"]["members"].as_array().unwrap().len(), 9);
        assert_eq!(back["now"]["at"], 1_700_000_000_000i64);
        // A song with a great deal to say of itself is said in fewer words.
        let mut huge = long(1);
        huge.credits = (0..300).map(|i| (format!("Artist {i}"), format!("id{i}"))).collect();
        huge.name = "N".repeat(9000);
        let text = super::fit_now(&json!({"track": huge, "start": 1, "playing": true, "next": [], "party": party}), 1).unwrap();
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(text.len() <= super::MOST_SENT);
        assert_eq!(back["now"]["track"]["uri"], "youtube:00000000001");
        assert_eq!(back["now"]["track"]["name"].as_str().unwrap().len(), 200);
        // One that can't fit at all isn't sent.
        let bad = super::Track { uri: "youtube:".to_owned() + &"x".repeat(9000), ..Default::default() };
        assert!(super::fit_now(&json!({"track": bad, "next": []}), 1).is_none());
    }

    #[test]
    fn a_hello_and_a_picture_always_fit_one_message_to_the_relay() {
        let pic = std::sync::Arc::new(vec![0xffu8; crate::profile::MOST_BYTES]);
        let name = "😀".repeat(100);
        let msg = super::hello_msg("abcdefghijkl", &"e".repeat(64), &name, &"S".repeat(200), Some(Some(pic.clone())), u64::MAX, &"y".repeat(300));
        assert!(msg.to_string().len() <= super::MOST_SENT, "{}", msg.to_string().len());
        assert_eq!(msg["ask"]["name"].as_str().unwrap().chars().count(), 32);
        assert_eq!(super::unbase64(msg["ask"]["pic"].as_str().unwrap()).unwrap(), *pic);
        // Without one, or with none any more.
        assert!(super::hello_msg("abcdefghijkl", &"e".repeat(64), "Ana", "", None, 1, "")["ask"].get("pic").is_none());
        // It says it starts songs together with the party, and the song it has ready.
        let hello = super::hello_msg("abcdefghijkl", &"e".repeat(64), "Ana", "", None, 1, "youtube:abc");
        assert!(hello["ask"]["sync"] == true && hello["ask"]["ready"] == "youtube:abc");
        assert!(super::hello_msg("abcdefghijkl", &"e".repeat(64), "Ana", "", None, 1, "")["ask"].get("ready").is_none());
        assert!(super::hello_msg("abcdefghijkl", &"e".repeat(64), "Ana", "", Some(None), 1, "")["ask"]["pic"].is_null());
        // The host hands the largest picture on whole.
        let text = super::base64(&pic);
        let faces = serde_json::json!({"faces": [{"id": "0123456789ab", "pic": text}], "to": "abcdefghijkl"});
        assert!(faces.to_string().len() <= super::MOST_SENT);
    }

    #[test]
    fn a_listener_says_hello_on_each_connection_and_then_only_now_and_then() {
        use std::time::Duration;
        // The first on a connection, at once.
        assert!(super::hello_due(None, "", false, None));
        assert!(super::hello_due(Some("Playing"), "Playing", false, None));
        // Nothing new to say: nothing said.
        assert!(!super::hello_due(Some("Playing"), "Playing", false, Some(Duration::from_secs(60))));
        // Something new, but just after the last: the latest, in a moment.
        assert!(!super::hello_due(Some("Getting the song ready"), "Playing", false, Some(Duration::from_millis(500))));
        assert!(super::hello_due(Some("Getting the song ready"), "Playing", false, Some(Duration::from_secs(2))));
        assert!(super::hello_due(Some("Playing"), "Playing", true, Some(Duration::from_secs(3))));
    }

    #[test]
    fn the_song_is_said_at_once_when_it_changes_and_the_party_now_and_then() {
        use serde_json::json;
        use std::time::Duration;
        let at = |start: i64, status: &str| json!({"track": {"uri": "youtube:a"}, "start": start, "playing": true, "party": {"members": [{"id": "m", "status": status}]}});
        let sent = at(1, "Getting the song ready");
        let (soon, later) = (Duration::from_millis(500), Duration::from_secs(2));
        assert!(super::now_due(None, &sent, soon, false));
        assert!(!super::now_due(Some(&sent), &sent, soon, false));
        // A jump: at once.
        assert!(super::now_due(Some(&sent), &at(90_000, "Getting the song ready"), soon, false));
        // Only someone's state: not before 2 s from the last.
        assert!(!super::now_due(Some(&sent), &at(1, "Playing"), soon, false));
        assert!(super::now_due(Some(&sent), &at(1, "Playing"), later, false));
        // A friend just in, or the relay slowed this host; and every 10 s regardless.
        assert!(super::now_due(Some(&sent), &sent, soon, true));
        assert!(super::now_due(Some(&sent), &sent, Duration::from_secs(10), false));
        // Who steers the party, turned off or on: at once, as the song is.
        let steered = |open: bool| {
            let mut v = sent.clone();
            v["party"]["open"] = json!(open);
            v
        };
        assert!(super::now_due(Some(&steered(true)), &steered(false), soon, false));
        assert!(super::now_due(Some(&steered(false)), &steered(true), soon, false));
        assert!(!super::now_due(Some(&steered(false)), &steered(false), soon, false));
    }

    #[test]
    fn the_host_s_messages_leave_its_outbox_only_once_sent() {
        use serde_json::json;
        use std::sync::Mutex;
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let outbox = Mutex::new(vec![json!({"faces": []}), json!({"let": "k1"}), json!({"end": true}), json!({"faces": [1]})]);
        let mut pace = super::Pace::default();
        // The connection fails on the second: it and all after it wait for the next.
        let mut said = Vec::new();
        let got = rt.block_on(super::drain(&outbox, &mut pace, async |text| {
            said.push(text);
            said.len() < 2
        }));
        assert_eq!(got, None);
        assert_eq!(outbox.lock().unwrap().len(), 3);
        assert_eq!(outbox.lock().unwrap()[0], json!({"let": "k1"}));
        // The relay's rate taken up: what only says how things are waits; the answer
        // and the end go, and nothing after the end (it was for that room).
        let now = std::time::Instant::now();
        for _ in 0..super::Pace::MOST {
            pace.sent(now);
        }
        outbox.lock().unwrap().insert(0, json!({"faces": [2]}));
        let got = rt.block_on(super::drain(&outbox, &mut pace, async |_| true));
        assert_eq!(got, Some((false, false)));
        assert_eq!(outbox.lock().unwrap().len(), 4);
        outbox.lock().unwrap().remove(0);
        let mut said = Vec::new();
        let got = rt.block_on(super::drain(&outbox, &mut pace, async |text| {
            said.push(text);
            true
        }));
        assert_eq!(got, Some((true, false)));
        assert_eq!(said, [json!({"let": "k1"}).to_string(), json!({"end": true}).to_string()]);
        assert!(outbox.lock().unwrap().is_empty());
    }

    #[test]
    fn the_host_keeps_within_the_relay_s_rate() {
        use std::time::{Duration, Instant};
        let mut pace = super::Pace::default();
        let t = Instant::now();
        for _ in 0..super::Pace::MOST {
            assert!(pace.may(t));
            pace.sent(t);
        }
        assert!(!pace.may(t + Duration::from_secs(9)));
        assert!(pace.may(t + Duration::from_secs(10)));
        // Slowed by the relay: quiet a moment, whatever was sent.
        let mut pace = super::Pace::default();
        pace.slowed(t);
        assert!(!pace.may(t + Duration::from_secs(1)));
        assert!(pace.may(t + Duration::from_secs(3)));
        assert!(super::always_goes(&serde_json::json!({"end": true})) && super::always_goes(&serde_json::json!({"no": "k"})));
        assert!(!super::always_goes(&serde_json::json!({"faces": []})) && !super::always_goes(&serde_json::json!({"heirs": []})));
    }

    #[test]
    fn a_connection_gone_quiet_is_pinged_then_given_up_on() {
        use super::Pulse;
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let s = Duration::from_secs;
        let mut live = super::Live::new(t);
        assert_eq!(live.check(t + s(5)), Pulse::Fine);
        assert_eq!(live.check(t + s(10)), Pulse::Ping);
        // Pinged once, not each tick.
        assert_eq!(live.check(t + s(11)), Pulse::Fine);
        // The relay answered.
        live.heard(t + s(11));
        assert_eq!(live.check(t + s(20)), Pulse::Fine);
        assert_eq!(live.check(t + s(21)), Pulse::Ping);
        assert_eq!(live.check(t + s(31)), Pulse::Ping);
        // Nothing for longer than the host's word every 10 s and a ping's answer take.
        assert_eq!(live.check(t + s(37)), Pulse::Gone);
    }

    #[test]
    fn a_connection_closed_at_once_is_tried_again_more_and_more_slowly() {
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let mut retry = super::Retry::default();
        let waits: Vec<Duration> = (0..7).map(|n| retry.after(Duration::ZERO, t + Duration::from_secs(n)).unwrap()).collect();
        assert_eq!(waits[0], Duration::from_millis(500));
        assert!(waits.windows(2).all(|w| w[1] >= w[0]));
        assert_eq!(waits[6], Duration::from_secs(16));
        // One that held: afresh.
        assert_eq!(retry.after(Duration::from_secs(60), t + Duration::from_secs(100)), Some(Duration::from_millis(500)));
        // Trying for minutes with none that held: given up.
        assert_eq!(retry.after(Duration::ZERO, t + Duration::from_secs(300)), None);
    }

    /// Held by the tests that fill the party's list, one at a time.
    static ROSTER_HELD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn who_one_is_in_a_party_is_the_same_each_time_and_another_in_each_party() {
        use super::*;
        let (a, b) = ("doorAAAA0123456789", "doorBBBB0123456789");
        assert_eq!(who_secret(a), who_secret(a));
        assert_ne!(who_secret(a), who_secret(b));
        assert_eq!(who_secret(a).len(), 64);
        // What the party is told is what the host keeps, never the secret itself.
        assert_eq!(clean_who(&public_id(&who_secret(a))), public_id(&who_secret(a)));
        assert_eq!(clean_who(&who_secret(a)), "");
        assert_eq!(clean_who("NOT-HEX-0000"), "");
        let hello = hello_msg("by0123456789", &who_secret(a), "Ana", "", None, 1, "");
        assert_eq!(hello["ask"]["who"], who_secret(a));
    }

    #[test]
    fn a_listener_asks_by_the_same_id_each_time_on_a_token_and_another_on_each() {
        use super::{Room, my_by};
        let room = |door: &str, token: &str| Room { door: door.into(), token: token.into() };
        let (d1, d2, t1, t2) = ("door0123456789abcdef01", "door0123456789abcdef02", "token0123456789abcdef1", "token0123456789abcdef2");
        // The relay lets a member's token in only as the one first heard on it (`bind`,
        // relay/src/index.js): left and back, or started again (nothing kept but the
        // install's own secret), it is the same.
        let by = my_by(&room(d1, t1));
        assert_eq!(by, my_by(&room(d1, t1)), "the same on the same token, in the same room");
        // (What the relay takes for one: its `BY`.)
        assert!((6..=40).contains(&by.len()) && by.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_ne!(by, my_by(&room(d1, t2)), "another token (let in again by a knock): another");
        assert_ne!(by, my_by(&room(d2, t1)), "another room: another");
        assert_ne!(my_by(&room("ab", "c")), my_by(&room("a", "bc")), "door and token apart");
        // Not to be made from the token by someone without this install's secret.
        use sha2::Digest;
        let bare = sha2::Sha256::new().chain_update(b"noobify by ").chain_update(d1.as_bytes()).chain_update(b" ").chain_update(t1.as_bytes()).finalize();
        assert_ne!(by, bare[..12].iter().map(|b| format!("{b:02x}")).collect::<String>());
    }

    #[test]
    fn someone_back_on_a_new_connection_is_the_one_they_were_in_their_place() {
        use super::*;
        use serde_json::json;
        // (Ids of this test's own: the list is shared with the test beside it.)
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (w1, w2) = ("1".repeat(64), "2".repeat(64));
        let (old, new, other) = ("rejoinold0001", "rejoinnew0002", "rejoinoth0003");
        let mine = |roster: &[(String, Member)]| roster.iter().filter(|(_, m)| m.who == public_id(&w1) || m.who == public_id(&w2)).map(|(b, m)| (b.clone(), m.name.clone())).collect::<Vec<_>>();
        ROSTER.lock().unwrap().retain(|(_, m)| m.who != public_id(&w1) && m.who != public_id(&w2));
        assert_eq!(hello(&json!({"by": old, "who": w1, "name": "Ana"})).0, true);
        assert_eq!(hello(&json!({"by": other, "who": w2, "name": "Bo"})).0, true);
        ADDED.lock().unwrap().push(("e2e:rejoin-song".into(), public_id(old)));
        // Ana's noobify starts again (an update): a new connection, the same Ana.
        assert_eq!(hello(&json!({"by": new, "who": w1, "name": "Ana"})).0, false, "not someone new");
        let list = mine(&ROSTER.lock().unwrap());
        assert_eq!(list, vec![(new.to_owned(), "Ana".to_owned()), (other.to_owned(), "Bo".to_owned())], "in her place, once");
        assert!(ADDED.lock().unwrap().iter().any(|(u, by)| u == "e2e:rejoin-song" && *by == public_id(new)), "what she added is still hers");
        ADDED.lock().unwrap().retain(|(u, _)| u != "e2e:rejoin-song");
        ROSTER.lock().unwrap().retain(|(_, m)| m.who != public_id(&w1) && m.who != public_id(&w2));
    }

    #[test]
    fn a_party_taken_over_never_credits_the_old_host_s_songs_to_the_new_one() {
        use super::*;
        let q = vec![(song("e2e:a", "x", "a", 100), HOST.to_owned()), (song("e2e:b", "x", "b", 100), "meme12345678".to_owned()), (song("e2e:c", "x", "c", 100), "bobo12345678".to_owned())];
        let credits = credits_taken_over(&q, "meme12345678", "oldhostwho12");
        // The old host's song is theirs still (by who they are); this noobify's own,
        // now the host's, goes by `HOST` as a host's always does (not kept); the rest as they were.
        assert_eq!(credits, vec![("e2e:a".to_owned(), "oldhostwho12".to_owned()), ("e2e:c".to_owned(), "bobo12345678".to_owned())]);
        // An older host, who said nothing of who it is: someone no longer its host.
        assert_eq!(credits_taken_over(&q[..1], "meme12345678", WAS_HOST)[0].1, WAS_HOST);
        assert_ne!(WAS_HOST, HOST);
    }

    #[test]
    fn going_into_another_party_ends_one_s_own_alone_and_asks_first_with_others_in_it() {
        use super::*;
        assert_eq!(way_in(false, 0), WayIn::Straight);
        assert_eq!(way_in(false, 3), WayIn::Straight, "following, not hosting: straight on");
        assert_eq!(way_in(true, 0), WayIn::EndOwn);
        assert_eq!(way_in(true, 2), WayIn::AskFirst);
        // Asked, and the host says no: nothing changes, nothing is knocked at.
        let way = Into::Knock { door: "otherdoor0123456789".into(), song: "A song".into(), pass: String::new() };
        *JOIN_ASKED.lock().unwrap() = Some(way);
        assert_eq!(join_asked().map(|(_, song)| song), Some("A song".to_owned()));
        answer_join(false);
        assert!(join_asked().is_none());
        assert!(!KNOCKING.lock().unwrap().as_ref().is_some_and(|(d, ..)| d == "otherdoor0123456789"));
        assert!(OUTBOX.lock().unwrap().iter().all(|m| m["hand"] != true), "the party isn't handed on");
    }

    #[test]
    fn a_host_leaving_with_nobody_to_carry_on_ends_the_party_and_its_recap_has_no_link() {
        use super::*;
        assert_eq!(hand_message(false, true), (serde_json::json!({"hand": true}), false));
        assert_eq!(hand_message(false, false).1, true, "no heir: it ends");
        // Going for an update asks to be let back in; that's all it changes.
        assert_eq!(hand_message(true, true), (serde_json::json!({"hand": true, "rejoin": true}), false));
        assert_eq!(hand_message(true, false).1, true);
    }

    fn mix_song(uri: &str) -> crate::api::Track {
        crate::api::Track { uri: uri.into(), name: uri.into(), artists: "Mix".into(), duration_ms: 200_000, ..Default::default() }
    }

    fn mix_cue(from: &str, to: &str, at_ms: i64) -> super::PartyMixCue {
        super::PartyMixCue { from_uri: from.into(), to_uri: to.into(), at_ms, mode: crate::transitions::TransitionMode::BassSwap, fade_ms: 6_000, in_ms: 12_000, out_ms: 0, glide: None }
    }

    /// A blend goes to the room in a few words, read back as sent; read back warily
    /// too, as anyone could have sent it: a way unknown here is a fade, nothing longer
    /// than this noobify's own, and nothing at all without both songs and a sane time.
    #[test]
    fn a_blend_is_told_to_the_room_in_few_words_and_read_back_warily() {
        use super::PartyMixCue;
        use crate::transitions::TransitionMode;
        use serde_json::json;
        let cue = mix_cue("youtube:aaaaaaaaaaa", "youtube:bbbbbbbbbbb", 1_796_512_345_000);
        let wire = cue.wire();
        assert_eq!(wire, json!({"from": "youtube:aaaaaaaaaaa", "to": "youtube:bbbbbbbbbbb", "at": 1_796_512_345_000i64, "mode": "bass_swap", "ms": 6000, "in_ms": 12_000}));
        assert_eq!(PartyMixCue::heard(&wire), Some(cue.clone()));
        let keys: Vec<String> = TransitionMode::ALL.iter().map(|m| PartyMixCue { mode: *m, ..cue.clone() }.wire()["mode"].as_str().unwrap().to_owned()).collect();
        assert_eq!(keys, ["fade", "bass_swap", "overlap", "rise", "hard_cut"]);
        for mode in TransitionMode::ALL {
            let c = PartyMixCue { mode, fade_ms: if mode == TransitionMode::HardCut { 0 } else { 6_000 }, ..cue.clone() };
            assert_eq!(PartyMixCue::heard(&c.wire()), Some(c), "{mode:?} wasn't read back as sent");
        }
        let with = |key: &str, v: serde_json::Value| {
            let mut w = wire.clone();
            w[key] = v;
            PartyMixCue::heard(&w)
        };
        // A way of a later noobify's: a fade.
        assert_eq!(with("mode", json!("spin_back")).unwrap().mode, TransitionMode::Fade);
        assert_eq!(with("mode", json!(7)).unwrap().mode, TransitionMode::Fade);
        // Too long a blend, or too far into the next: as far as this noobify goes.
        assert_eq!(with("ms", json!(600_000)).unwrap().fade_ms, 12_000);
        assert_eq!(with("in_ms", json!(9_999_999)).unwrap().in_ms, 30_000);
        assert_eq!(with("ms", json!(-5)).unwrap().fade_ms, 0);
        // A cut blends for no time, whatever it says.
        assert_eq!(with("mode", json!("hard_cut")).unwrap().fade_ms, 0);
        // Without both songs, or a sane time: nothing.
        for (key, v) in [("from", json!("")), ("to", json!(null)), ("to", json!("x".repeat(300))), ("at", json!(0)), ("at", json!("soon")), ("at", json!(-1_796_512_345_000i64)), ("at", json!(99_999_999_999_999i64))] {
            assert_eq!(with(key, v.clone()), None, "{key}: {v} was taken");
        }
        for v in [json!(null), json!("mix"), json!({}), json!([1, 2])] {
            assert_eq!(PartyMixCue::heard(&v), None);
        }
        // Auto (DJ)'s pick goes as the way it picked, never "auto"; a tempo glide and
        // where the song going is left go too, read back only within what plays.
        let auto = PartyMixCue { mode: TransitionMode::Auto, ..cue.clone() };
        assert_eq!(auto.wire()["mode"], "fade");
        let glide = PartyMixCue { out_ms: 4_000, glide: Some(0.953), ..cue.clone() };
        let w = glide.wire();
        assert_eq!((w["out"].as_u64(), w["glide"].as_f64().map(|r| (r * 1000.0).round())), (Some(4_000), Some(953.0)));
        assert_eq!(PartyMixCue::heard(&w), Some(glide.clone()));
        let mut far = w.clone();
        far["glide"] = json!(1.4);
        assert_eq!(PartyMixCue::heard(&far).unwrap().glide, None, "past what a glide goes to");
        far["glide"] = json!(1.03);
        far["mode"] = json!("hard_cut");
        assert_eq!(PartyMixCue::heard(&far).unwrap().glide, None, "a cut glides for no time");
    }

    /// The room hears of the host's next blend with the song playing toward it: once
    /// planned, at the moment first planned (not moved each second by a moment's
    /// difference), and never while paused, held for a start together, for another
    /// song, once past, or once let go of. An older host says none: nothing changes.
    /// A host blending by Settings' crossfade (no Mix) tells the room the style picked,
    /// so a guest blends by the same, and reads it back as that style.
    #[test]
    fn the_room_hears_the_hosts_crossfade_style() {
        use super::*;
        use crate::player::{seam_plan, CrossfadeBars, CROSSFADE_MODES};
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = (mix_song("youtube:styleAAAAAA"), mix_song("youtube:styleBBBBBB"));
        let shared = || SHARED.lock().unwrap().clone().unwrap();
        let t0 = 1_200_000_000_000i64;
        for mode in CROSSFADE_MODES {
            clear_mix();
            let plan = seam_plan(6_000, mode, 200_000, 200_000, CrossfadeBars::default(), None).unwrap();
            plan_mix_at(t0, &a, &b, plan.due_ms - 150_000, plan.mode, plan.fade_ms, plan.in_ms);
            share_at(t0, Some((&a, 150_000, true)), std::slice::from_ref(&b), None);
            let mix = shared()["mix"].clone();
            // (Auto, with no seam read, is a fade: the room hears the way played.)
            assert_eq!(mix, serde_json::json!({"from": a.uri, "to": b.uri, "at": t0 + 44_000, "mode": mode.heard().key(), "ms": 6000, "in_ms": 0}), "{mode:?}");
            let heard = PartyMixCue::heard(&mix).unwrap();
            assert_eq!((heard.mode, heard.fade_ms), (mode.heard(), 6_000));
        }
        clear_mix();
    }

    #[test]
    fn the_room_hears_of_a_blend_only_while_the_song_plays_toward_it() {
        use super::*;
        use crate::transitions::TransitionMode;
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = (mix_song("youtube:mixAAAAAAAA"), mix_song("youtube:mixBBBBBBBB"));
        let shared = || SHARED.lock().unwrap().clone().unwrap();
        let t0 = 1_100_000_000_000i64;
        clear_mix();
        share_at(t0, Some((&a, 100_000, true)), std::slice::from_ref(&b), None);
        assert!(shared().get("mix").is_none(), "a blend said with none planned");
        plan_mix_at(t0, &a, &b, 12_000, TransitionMode::BassSwap, 6_000, 20_000);
        share_at(t0, Some((&a, 100_000, true)), std::slice::from_ref(&b), None);
        let mix = shared()["mix"].clone();
        assert_eq!(mix, serde_json::json!({"from": a.uri, "to": b.uri, "at": t0 + 12_000, "mode": "bass_swap", "ms": 6000, "in_ms": 20_000}));
        // Planned again a second on, a moment off: the same moment.
        plan_mix_at(t0 + 1_000, &a, &b, 11_400, TransitionMode::BassSwap, 6_000, 20_000);
        share_at(t0 + 1_000, Some((&a, 101_000, true)), std::slice::from_ref(&b), None);
        assert_eq!(shared()["mix"]["at"], t0 + 12_000);
        // Paused: not said.
        share_at(t0 + 1_000, Some((&a, 101_000, false)), &[], None);
        assert!(shared().get("mix").is_none(), "said while paused");
        // Held at its start for the party, or named to start: not said.
        share_at(t0 + 1_000, Some((&a, 0, false)), &[], Some(Some(t0 + 1_350)));
        assert!(shared()["playing"] == true && shared().get("mix").is_none(), "said with a start together");
        // Another song: not said with it.
        share_at(t0 + 1_000, Some((&b, 1_000, true)), &[], None);
        assert!(shared().get("mix").is_none(), "said with another song");
        // A moment past the blend: still; past its grace: no longer.
        share_at(t0 + 12_000 + MIX_GRACE_MS, Some((&a, 112_000, true)), &[], None);
        assert!(shared().get("mix").is_some());
        share_at(t0 + 12_001 + MIX_GRACE_MS, Some((&a, 112_001, true)), &[], None);
        assert!(shared().get("mix").is_none(), "said past the blend");
        // Let go of (a pause, a jump, a skip, the mix or crossfade changed): not said.
        plan_mix_at(t0 + 2_000, &a, &b, 10_000, TransitionMode::Fade, 6_000, 0);
        share_at(t0 + 2_000, Some((&a, 102_000, true)), &[], None);
        assert_eq!(shared()["mix"]["mode"], "fade");
        clear_mix();
        share_at(t0 + 2_001, Some((&a, 102_001, true)), &[], None);
        assert!(shared().get("mix").is_none(), "said once let go of");
        share_at(t0 + 2_002, None, &[], None);
    }

    /// A song the host's player blends into isn't held at its start for the party (it
    /// plays already), and is said to begin where the blend the room was told of began
    /// it, so that `pos` there is where it came in, and on; but for a jump since, or a
    /// blend begun far off the moment named, placed by where it is. Started as any song
    /// (a skip, a pick), it is placed as ever.
    #[test]
    fn a_song_blended_into_is_said_to_begin_where_the_blend_began_it() {
        use super::*;
        use crate::transitions::TransitionMode;
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = (mix_song("youtube:mixCCCCCCCC"), mix_song("youtube:mixDDDDDDDD"));
        let shared = || SHARED.lock().unwrap().clone().unwrap();
        let t0 = 1_200_000_000_000i64;
        plan_mix_at(t0, &a, &b, 10_000, TransitionMode::Fade, 6_000, 20_000);
        // Blended 120 ms late.
        handed_over_at(t0 + 10_120, &b.uri);
        assert!(MIX.lock().unwrap().is_none(), "the blend's word outlived it");
        assert!(CUE.lock().unwrap().is_none() && HOLDING.lock().unwrap().is_empty(), "held at its start");
        // Playing, a moment in: begun where the blend began it.
        share_at(t0 + 10_900, Some((&b, 20_700, true)), &[], None);
        let now = shared();
        assert!(now["playing"] == true && now.get("cue").is_none() && now.get("mix").is_none());
        assert_eq!(now["start"], t0 + 10_000 - 20_000);
        share_at(t0 + 11_900, Some((&b, 21_650, true)), &[], None);
        assert_eq!(shared()["start"], t0 + 10_000 - 20_000);
        // A jump: from where it is.
        share_at(t0 + 12_000, Some((&b, 60_000, true)), &[], None);
        assert_eq!(shared()["start"], t0 + 12_000 - 60_000);
        // Blended far off the moment named: placed by where it is.
        plan_mix_at(t0, &b, &a, 5_000, TransitionMode::Fade, 6_000, 0);
        handed_over_at(t0 + 9_000, &a.uri);
        assert!(BLENDED.lock().unwrap().is_none());
        // Started as songs are, after one blended into: placed as ever.
        plan_mix_at(t0, &a, &b, 10_000, TransitionMode::Fade, 6_000, 20_000);
        handed_over_at(t0 + 10_000, &b.uri);
        assert!(BLENDED.lock().unwrap().is_some());
        hold_start(&b.uri);
        assert!(BLENDED.lock().unwrap().is_none(), "a song started by hand kept the blend's start");
        *CUE.lock().unwrap() = None;
        HOLDING.lock().unwrap().clear();
        share_at(t0 + 12_001, None, &[], None);
    }

    /// A listener blends with the room only from the room's song as it plays, and only
    /// while there is time: a moment late still, later not (a listener who joins as the
    /// room blends plays the next song from where the room is in it). The moment is on
    /// this PC's clock, the host's being ahead or behind.
    #[test]
    fn a_listener_blends_with_the_room_only_while_there_is_time() {
        use super::*;
        let from = "youtube:mixEEEEEEEE";
        let at = 1_300_000_000_000i64;
        let cue = mix_cue(from, "youtube:mixFFFFFFFF", at);
        // The host's clock 3 s ahead: due 3 s sooner by this one's.
        let here = at - 3_000;
        assert_eq!(mix_due(&cue, from, true, 3_000, here - 12_000), Some(here));
        assert_eq!(mix_due(&cue, from, true, -2_000, at - 12_000), Some(at + 2_000));
        assert_eq!(mix_due(&cue, from, true, 3_000, here + MIX_GRACE_MS), Some(here));
        // In too late.
        assert_eq!(mix_due(&cue, from, true, 3_000, here + MIX_GRACE_MS + 1), None);
        // Paused, another song, or absurdly far ahead: none.
        assert_eq!(mix_due(&cue, from, false, 3_000, here - 5_000), None);
        assert_eq!(mix_due(&cue, "youtube:mixOTHER000", true, 3_000, here - 5_000), None);
        assert_eq!(mix_due(&cue, from, true, 3_000, here - 61_000), None);
    }

    /// A blend goes into the room's next song, or its song again (Repeat one): never
    /// another, and never from or into a song of someone's own files.
    #[test]
    fn a_blend_goes_into_the_rooms_next_song_or_the_same_again() {
        use super::*;
        let (a, b, c) = (mix_song("youtube:mixGGGGGGGG"), mix_song("youtube:mixHHHHHHHH"), mix_song("youtube:mixIIIIIIII"));
        let queue = vec![(b.clone(), HOST.to_owned()), (c.clone(), HOST.to_owned())];
        assert_eq!(mix_target(&mix_cue(&a.uri, &b.uri, 1), &a, &queue).map(|t| t.uri), Some(b.uri.clone()));
        assert_eq!(mix_target(&mix_cue(&a.uri, &a.uri, 1), &a, &queue).map(|t| t.uri), Some(a.uri.clone()));
        assert!(mix_target(&mix_cue(&a.uri, &c.uri, 1), &a, &queue).is_none(), "into a song not next");
        assert!(mix_target(&mix_cue(&a.uri, &b.uri, 1), &a, &[]).is_none());
        let private = format!("{PRIVATE}0123456789abcdef");
        assert!(mix_target(&mix_cue(&a.uri, &private, 1), &a, &[(mix_song(&private), HOST.to_owned())]).is_none());
        assert!(mix_target(&mix_cue(&private, &b.uri, 1), &mix_song(&private), &queue).is_none());
    }

    /// A listener that blended into the room's next song waits a moment for the room to
    /// say it plays it (not taken back to the song before meanwhile), then goes on as it
    /// is: not played again, nor moved there unless it is well off. Without a blend
    /// (too slow, too late, an older host), or the room going on to another song (a
    /// skip mid-blend), the room's song is played from where the room is in it, as ever.
    #[test]
    fn a_listener_that_blended_goes_on_as_it_is_when_the_room_says_so() {
        use super::*;
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b, c) = (mix_song("youtube:mixJJJJJJJJ"), mix_song("youtube:mixKKKKKKKK"), mix_song("youtube:mixLLLLLLLL"));
        let t0 = 1_400_000_000_000i64;
        let playing = |t: &crate::api::Track, start: i64| {
            let mut a = Along::new(t.clone(), start, true, false);
            (a.asked, a.placed, a.made) = (Some(Instant::now()), true, Some(true));
            Some(a)
        };
        let fired = |from: &crate::api::Track, to: &crate::api::Track| PartyMixGo { cue: mix_cue(&from.uri, &to.uri, t0), from: from.clone(), to: to.clone(), local_at: t0 };
        *FIRED.lock().unwrap() = None;
        // No blend: the next song is played here, from where the room is.
        let mut along = playing(&a, t0 - 190_000);
        along_heard(&mut along, b.clone(), t0 - 12_000, true, false);
        let n = along.as_ref().unwrap();
        assert!(n.track.uri == b.uri && n.asked.is_none() && !n.placed);
        // Blended: waits for the room's word, then goes on as it is.
        let mut along = playing(&a, t0 - 190_000);
        mix_fired(&fired(&a, &b));
        assert!(fired_onto(&a.uri, Some(&b.uri), t0 + 900), "taken back to the song before");
        along_heard(&mut along, b.clone(), t0 - 12_000, true, false);
        let n = along.as_ref().unwrap();
        assert!(n.track.uri == b.uri && n.asked.is_some() && n.placed && n.made == Some(true) && !n.cue);
        assert!(FIRED.lock().unwrap().is_none(), "kept after the room said so");
        // The room's word never came: let go of in the end.
        mix_fired(&fired(&a, &b));
        assert!(!fired_onto(&a.uri, Some(&b.uri), t0 + FIRED_WAIT_MS));
        assert!(FIRED.lock().unwrap().is_none());
        // Something else plays here: not a blend's.
        mix_fired(&fired(&a, &b));
        assert!(!fired_onto(&a.uri, Some(&c.uri), t0 + 100));
        // The room went on to another song meanwhile (a skip): played as any.
        let mut along = playing(&a, t0 - 190_000);
        mix_fired(&fired(&a, &b));
        along_heard(&mut along, c.clone(), t0 + 2_000, true, false);
        let n = along.as_ref().unwrap();
        assert!(n.track.uri == c.uri && n.asked.is_none());
        assert!(FIRED.lock().unwrap().is_none());
        // Repeat one: the song started over by the blend isn't placed again; by a jump,
        // it is.
        let mut along = playing(&a, t0 - 190_000);
        mix_fired(&fired(&a, &a));
        along_heard(&mut along, a.clone(), t0 - 12_000, true, false);
        assert!(along.as_ref().unwrap().placed);
        along_heard(&mut along, a.clone(), t0 - 60_000, true, false);
        assert!(!along.as_ref().unwrap().placed);
        // Paused by the room once blended: kept, paused (see `carry_out`).
        let mut along = playing(&a, t0 - 190_000);
        mix_fired(&fired(&a, &b));
        along_heard(&mut along, b.clone(), t0 - 12_000, false, false);
        assert!(along.as_ref().is_some_and(|n| n.placed && !n.playing));
    }

    /// The host's player hands over 200 ms before the blend it named, and the room says
    /// its next song from then: a listener that hears it before its own blend is due (at
    /// no latency, all 200 ms before) keeps the blend it was told of, and waits for the
    /// song as one blended into; made, it plays on as it is; not made in time, it is
    /// played as any. A skip to that song well before the blend, or to another, is a skip.
    #[test]
    fn a_guest_at_no_latency_blends_when_the_host_hands_over_a_moment_early() {
        use super::*;
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b, c) = (mix_song("youtube:mixQQQQQQQQ"), mix_song("youtube:mixRRRRRRRR"), mix_song("youtube:mixSSSSSSSS"));
        *FIRED.lock().unwrap() = None;
        *ROOM_QUEUE.lock().unwrap() = Some(vec![(b.clone(), HOST.to_owned())]);
        // Listening to A with the room, its blend into B told to the player, due at `at`
        // here (the host's clock is this one's).
        let armed = |until: i64| {
            let f = Follow { room: Room { door: "d".repeat(22), token: "t".repeat(22) }, listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), song: Default::default(), by: String::new(), asks: tokio::sync::mpsc::unbounded_channel().0, rejoin: false };
            let mut room = Listening::new(f);
            let here = now_ms();
            room.clock.heard(here, here, Instant::now());
            let mut along = Along::new(a.clone(), here - 190_000, true, false);
            (along.asked, along.placed, along.made) = (Some(Instant::now()), true, Some(true));
            room.along = Some(along);
            let cue = mix_cue(&a.uri, &b.uri, here + until);
            room.mix_heard(Some(cue.clone()), &a, true);
            assert_eq!(room.mix_told.as_ref().map(|t| t.1), Some(cue.at_ms), "not told of the blend");
            (room, cue, here)
        };
        let waits = |room: &Listening| room.along.as_ref().is_some_and(|n| n.track.uri == b.uri && n.asked.is_some() && n.placed && n.made == Some(true));
        // The host hands over 200 ms before the blend, and is heard at once (no mix said
        // with the next song): the blend told stays, and the song is waited for.
        let (mut room, cue, here) = armed(200);
        room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, here);
        assert!(room.mix_told.is_some(), "the blend with the room was called off 200 ms before it");
        assert!(waits(&room), "the room's next song is started here over the blend");
        // (Said again meanwhile, as the host's song comes in: still waited for.)
        room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, here + 50);
        assert!(room.mix_told.is_some() && waits(&room));
        // The player made it: the song plays on as it is, and nothing of the blend is kept.
        mix_fired(&PartyMixGo { cue: cue.clone(), from: a.clone(), to: b.clone(), local_at: cue.at_ms });
        room.mix_waited(cue.at_ms + 10);
        assert!(room.mix_early.is_none() && room.mix_told.is_none() && FIRED.lock().unwrap().is_none());
        assert!(waits(&room));
        // (And a jump of the host's in it later is one: nothing of the blend hides it.)
        room.room_song(b.clone(), cue.at_ms - 60_000, true, false, None, cue.at_ms + 5_000);
        assert!(room.along.as_ref().is_some_and(|n| !n.placed), "a jump after the blend wasn't placed");
        // Not made in time (the next song not ready here): played as any, the player told.
        let (mut room, cue, here) = armed(200);
        room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, here);
        room.mix_waited(cue.at_ms + MIX_GRACE_MS);
        assert!(waits(&room), "given up before the last moment for it");
        room.mix_waited(cue.at_ms + MIX_GRACE_MS + MIX_EARLY_SLACK_MS + 1);
        assert!(room.mix_early.is_none() && room.mix_told.is_none());
        assert!(room.along.as_ref().is_some_and(|n| n.track.uri == b.uri && n.asked.is_none() && !n.placed), "never played here");
        // Paused by the room meanwhile, or on to another song: as any.
        for (track, playing) in [(b.clone(), false), (c.clone(), true)] {
            let (mut room, cue, here) = armed(200);
            room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, here);
            room.room_song(track.clone(), cue.at_ms - 12_000, playing, false, None, here + 50);
            assert!(room.mix_early.is_none() && room.mix_told.is_none());
            assert!(room.along.as_ref().is_some_and(|n| n.track.uri == track.uri && n.asked.is_none()));
        }
        // The host jumps in the next song meanwhile (a minute in): placed there, as any,
        // the blend off (it would bring the song in where the blend named).
        let (mut room, cue, here) = armed(200);
        room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, here);
        room.room_song(b.clone(), cue.at_ms - 72_000, true, false, None, here + 50);
        assert!(room.mix_early.is_none() && room.mix_told.is_none(), "a blend waited for outlived the host's jump");
        assert!(room.along.as_ref().is_some_and(|n| n.track.uri == b.uri && n.asked.is_none() && !n.placed));
        // A skip to the next song well before the blend (5 s), or to another song: a skip.
        for (track, until) in [(b.clone(), 5_000), (c.clone(), 200)] {
            let (mut room, _, here) = armed(until);
            room.room_song(track.clone(), here, true, false, None, here);
            assert!(room.mix_told.is_none() && room.mix_early.is_none(), "{}: the blend kept", track.uri);
            assert!(room.along.as_ref().is_some_and(|n| n.track.uri == track.uri && n.asked.is_none()));
        }
        // Blended already as the room says so: as ever (see `along_heard`).
        let (mut room, cue, _) = armed(200);
        mix_fired(&PartyMixGo { cue: cue.clone(), from: a.clone(), to: b.clone(), local_at: cue.at_ms });
        room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, cue.at_ms + 100);
        assert!(room.mix_early.is_none() && room.mix_told.is_none() && waits(&room) && FIRED.lock().unwrap().is_none());
        *ROOM_QUEUE.lock().unwrap() = None;
    }

    /// A listener blends into a song a guest queued before the room says that song
    /// plays: it is that guest's pick from its first moment here (as the room's queue
    /// has it), not the host's until the room's word, which the recap would keep.
    #[test]
    fn blended_guest_preserves_guest_picker_attribution() {
        use super::*;
        let (a, b, c) = (mix_song("youtube:mixaaaaaaaa"), mix_song("youtube:mixbbbbbbbb"), mix_song("youtube:mixcccccccc"));
        let queue = vec![(b.clone(), "guest7".to_owned()), (c.clone(), "guest9".to_owned())];
        // Blended into B, the room's word still A (the host's own pick).
        assert_eq!(picked(&b.uri, (&a.uri, HOST), Some(&queue)), "guest7", "a guest's song is the host's until the room says it plays");
        // The room's word of B: as it says.
        assert_eq!(picked(&b.uri, (&b.uri, "guest7"), Some(&queue[1..])), "guest7");
        // The song the room says, whoever queued one like it after: as the room says.
        assert_eq!(picked(&a.uri, (&a.uri, HOST), Some(&[(a.clone(), "guest9".to_owned())])), HOST);
        assert_eq!(picked(&a.uri, (&a.uri, ""), Some(&queue)), HOST, "an older host says nothing of it");
        // Only the next to come can be what was blended into; anything else, the host's.
        assert_eq!(picked(&c.uri, (&a.uri, HOST), Some(&queue)), HOST);
        assert_eq!(picked(&b.uri, (&a.uri, HOST), None), HOST, "no queue shared (an older host)");
        assert_eq!(picked(&b.uri, (&a.uri, HOST), Some(&[(b.clone(), String::new())])), HOST);
    }

    /// A listener that blended a moment before the room would have, the room then not
    /// blending after all: paused on the song before, or its blend called off (the word
    /// of that song with no blend named). It goes back to the room's song at once (the
    /// song is asked for again, and placed), not after waiting out the next song for the
    /// room's word. While the room still names the blend, playing, it waits as ever.
    #[test]
    fn early_fired_guest_reverts_immediately_when_host_pauses_or_clears_mix() {
        use super::*;
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = (mix_song("youtube:mixYYYYYYYY"), mix_song("youtube:mixZZZZZZZZ"));
        *ROOM_QUEUE.lock().unwrap() = Some(vec![(b.clone(), HOST.to_owned())]);
        let f = || Follow { room: Room { door: "d".repeat(22), token: "t".repeat(22) }, listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), song: Default::default(), by: String::new(), asks: tokio::sync::mpsc::unbounded_channel().0, rejoin: false };
        // Blended into B here at `cue.at_ms`, 300 ms ago; the room's last word, A.
        let blended = || {
            let mut room = Listening::new(f());
            let here = now_ms();
            room.clock.heard(here, here, Instant::now());
            let mut along = Along::new(a.clone(), here - 190_000, true, false);
            (along.asked, along.placed, along.made) = (Some(Instant::now()), true, Some(true));
            room.along = Some(along);
            let cue = mix_cue(&a.uri, &b.uri, here - 300);
            room.mix_told = Some((cue.clone(), cue.at_ms));
            mix_fired(&PartyMixGo { cue: cue.clone(), from: a.clone(), to: b.clone(), local_at: cue.at_ms });
            (room, cue, here)
        };
        let back = |room: &Listening| room.along.as_ref().is_some_and(|n| n.track.uri == a.uri && n.asked.is_none() && !n.placed);
        // (Waited for meanwhile, as `carry_out` asks: the next song plays here.)
        let (_room, cue, here) = blended();
        assert!(fired_onto(&a.uri, Some(&b.uri), here));
        // The room still names the blend, playing: waited for as ever.
        let (mut room, cue2, here) = blended();
        room.room_song(a.clone(), here - 190_000, true, false, Some(cue2.clone()), here);
        assert!(!back(&room) && FIRED.lock().unwrap().is_some(), "let go of while the room still blends");
        // The host paused on A (no blend is named while paused).
        let (mut room, _, here) = blended();
        room.room_song(a.clone(), here - 190_000, false, false, None, here);
        assert!(back(&room), "the next song plays on here while the room is paused on the one before");
        assert!(FIRED.lock().unwrap().is_none() && !fired_onto(&a.uri, Some(&b.uri), here));
        assert!(room.along.as_ref().is_some_and(|n| !n.playing));
        // The host's blend called off: A plays on there, no blend named.
        let (mut room, _, here) = blended();
        room.room_song(a.clone(), here - 190_000, true, false, None, here);
        assert!(back(&room) && FIRED.lock().unwrap().is_none(), "the next song plays on here while the room plays the one before");
        // The host jumped in A: placed again, and the blend let go of (see `along_heard`).
        let (mut room, _, here) = blended();
        room.room_song(a.clone(), here - 60_000, true, false, Some(cue.clone()), here);
        assert!(room.along.as_ref().is_some_and(|n| !n.placed) && FIRED.lock().unwrap().is_none());
        // Not blended: the room's word of its song changes nothing here.
        let (mut room, _, here) = blended();
        *FIRED.lock().unwrap() = None;
        room.room_song(a.clone(), here - 190_000, false, false, None, here);
        assert!(room.along.as_ref().is_some_and(|n| n.asked.is_some() && n.placed));
        *ROOM_QUEUE.lock().unwrap() = None;
    }

    /// The relay's word that the host is gone says nothing of the music, so nothing after
    /// it would call a blend off: a blend that host named, armed here, is off at once
    /// (with one waited for a moment early), not made a second later with nobody.
    #[test]
    fn host_gone_message_cancels_armed_party_mix_immediately() {
        use super::*;
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = (mix_song("youtube:mixTTTTTTTT"), mix_song("youtube:mixUUUUUUUU"));
        *FIRED.lock().unwrap() = None;
        *ROOM_QUEUE.lock().unwrap() = Some(vec![(b.clone(), HOST.to_owned())]);
        let f = || Follow { room: Room { door: "d".repeat(22), token: "t".repeat(22) }, listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), song: Default::default(), by: String::new(), asks: tokio::sync::mpsc::unbounded_channel().0, rejoin: false };
        let armed = || {
            let mut room = Listening::new(f());
            let here = now_ms();
            room.clock.heard(here, here, Instant::now());
            let mut along = Along::new(a.clone(), here - 190_000, true, false);
            (along.asked, along.placed, along.made) = (Some(Instant::now()), true, Some(true));
            room.along = Some(along);
            let cue = mix_cue(&a.uri, &b.uri, here + 1_000);
            room.mix_heard(Some(cue.clone()), &a, true);
            assert!(room.mix_told.is_some());
            (room, cue, here)
        };
        // The host dies a second before the blend.
        let (mut room, _, _) = armed();
        room.host_gone();
        assert!(room.mix_told.is_none(), "the blend of a host gone is still armed");
        assert!(room.alone_since.is_some() && room.clock.another);
        assert!(room.along.as_ref().is_some_and(|n| n.track.uri == a.uri && n.asked.is_some()), "the song playing was touched");
        // (Said again, as the relay may: nothing more.)
        room.host_gone();
        assert!(room.mix_told.is_none());
        // Gone in the moment between its hand-over and the blend (see `room_song`).
        let (mut room, cue, here) = armed();
        room.room_song(b.clone(), cue.at_ms - 12_000, true, false, None, here + 900);
        assert!(room.mix_early.is_some());
        room.host_gone();
        assert!(room.mix_told.is_none() && room.mix_early.is_none());
        *ROOM_QUEUE.lock().unwrap() = None;
    }

    /// A listener made host that had blended into the room's next song already (the
    /// host gone before saying it plays it) carries the party on from that song, where
    /// it is, with the rest of the queue after it: never from that song's start again.
    /// Not blended, as ever: the room's song, and all of its queue.
    #[test]
    fn take_over_after_fired_blend_does_not_restart_next_track() {
        use super::*;
        let (a, b, c) = (mix_song("youtube:mixVVVVVVVV"), mix_song("youtube:mixWWWWWWWW"), mix_song("youtube:mixXXXXXXXX"));
        let fired = PartyMixGo { cue: mix_cue(&a.uri, &b.uri, 1_700_000_000_000), from: a.clone(), to: b.clone(), local_at: 1_700_000_000_000 };
        let queue = || vec![b.clone(), c.clone()];
        let uris = |tracks: &[Track]| tracks.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
        // Blended into B, the room's last word still A: B plays on, C after it.
        let (song, rest) = carried_on(Some(&a.uri), Some(&b.uri), Some(&fired), queue());
        assert_eq!((song.as_deref(), uris(&rest)), (Some(b.uri.as_str()), vec![c.uri.clone()]), "the song blended into starts again");
        // Not blended (or the blend let go of since): A, then B and C.
        for fired in [None, Some(&fired)] {
            let (song, rest) = carried_on(Some(&a.uri), Some(&a.uri), fired, queue());
            assert_eq!((song.as_deref(), uris(&rest)), (Some(a.uri.as_str()), vec![b.uri.clone(), c.uri.clone()]));
        }
        // The room said B already: B, then what it said comes after.
        let (song, rest) = carried_on(Some(&b.uri), Some(&b.uri), Some(&fired), vec![c.clone()]);
        assert_eq!((song.as_deref(), uris(&rest)), (Some(b.uri.as_str()), vec![c.uri.clone()]));
        // Something else plays here than either: the room's song is asked for, as ever.
        let (song, rest) = carried_on(Some(&a.uri), Some(&c.uri), Some(&fired), queue());
        assert_eq!((song.as_deref(), rest.len()), (Some(a.uri.as_str()), 2));
        // No song of the room's known: whatever plays.
        assert_eq!(carried_on(None, Some(&c.uri), None, queue()).0, None);
        // (The player, told the song that plays here, keeps it where it is: see
        // `PlayerHandle::carry_on`, and its own test.)
    }

    /// A party over, or one taken over by this noobify as its host, keeps nothing of a
    /// hand-over: neither the one the host planned (said to the room), nor the one it
    /// blended by (where the next song is said to begin), nor one made with the room.
    #[test]
    fn nothing_of_a_hand_over_outlives_the_party_or_its_host() {
        use super::*;
        use crate::transitions::TransitionMode;
        let _held = ROSTER_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let _mix = MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let (a, b) = (mix_song("youtube:mixMMMMMMMM"), mix_song("youtube:mixNNNNNNNN"));
        let t0 = 1_500_000_000_000i64;
        let leftover = || {
            plan_mix_at(t0, &a, &b, 10_000, TransitionMode::Fade, 6_000, 20_000);
            *BLENDED.lock().unwrap() = Some((b.uri.clone(), t0));
            mix_fired(&PartyMixGo { cue: mix_cue(&a.uri, &b.uri, t0), from: a.clone(), to: b.clone(), local_at: t0 });
            assert!(MIX.lock().unwrap().is_some() && BLENDED.lock().unwrap().is_some() && FIRED.lock().unwrap().is_some());
        };
        let none_left = |when: &str| {
            assert!(MIX.lock().unwrap().is_none(), "{when}: the room is still told of the blend");
            assert!(BLENDED.lock().unwrap().is_none(), "{when}: the next song is still placed by the blend");
            assert!(FIRED.lock().unwrap().is_none(), "{when}: the blend made with the room is kept");
        };
        // Taken over (see `take_over`).
        leftover();
        forget_mix();
        none_left("taken over");
        // Over.
        leftover();
        party_over();
        none_left("over");
    }

    /// A listener takes up the room's blend only once the host's clock is known here:
    /// never by the relay's copy on coming in (nor after the host went), which would
    /// place it as far off as the two clocks are. Once known, it is placed by it, and
    /// placed again, the player told, as the clock is known better by more than a
    /// moment; a moment's difference, or once its moment has come, it stays as it was.
    #[test]
    fn a_listener_takes_up_the_rooms_blend_by_the_hosts_clock_once_known() {
        use super::*;
        use std::time::Instant;
        let song = mix_song("youtube:mixOOOOOOOO");
        let f = Follow { room: Room { door: "d".repeat(22), token: "t".repeat(22) }, listeners: Default::default(), stop: Default::default(), ctl: Default::default(), playing: Default::default(), song: Default::default(), by: String::new(), asks: tokio::sync::mpsc::unbounded_channel().0, rejoin: false };
        let mut room = Listening::new(f);
        // The host's clock is 5 s ahead of this one's; its blend (Repeat one) 20 s off.
        let here = now_ms();
        let cue = mix_cue(&song.uri, &song.uri, here + 5_000 + 20_000);
        // Come in: nothing live heard from the host yet.
        room.mix_heard(Some(cue.clone()), &song, true);
        assert!(room.mix_told.is_none(), "taken up by an unknown clock, 5 s off");
        // The host's next word: its clock known.
        room.clock.heard(here + 5_000, here, Instant::now());
        room.mix_heard(Some(cue.clone()), &song, true);
        let (told, at) = room.mix_told.clone().expect("not taken up once the clock was known");
        assert_eq!(told, cue);
        assert_eq!(at, cue.at_ms - 5_000);
        // Known better, 400 ms off what it was: placed again.
        room.clock.heard(here + 5_400, here, Instant::now());
        room.mix_heard(Some(cue.clone()), &song, true);
        assert_eq!(room.mix_told.as_ref().map(|t| t.1), Some(cue.at_ms - 5_400), "not placed again");
        // A moment's difference: as it was.
        room.clock.heard(here + 5_500, here, Instant::now());
        room.mix_heard(Some(cue.clone()), &song, true);
        assert_eq!(room.mix_told.as_ref().map(|t| t.1), Some(cue.at_ms - 5_400), "placed again by a moment");
        // The host went: its clock no longer known, the blend is off.
        room.clock.another = true;
        room.mix_heard(Some(cue.clone()), &song, true);
        assert!(room.mix_told.is_none(), "kept by the clock of a host gone");
        // Once its moment has come, a better clock doesn't place it again.
        let (at, now) = (1_600_000_000_000i64, 1_600_000_000_000i64 + 100);
        let was = (mix_cue(&song.uri, &song.uri, at), at);
        assert!(!mix_retold(Some(&was), Some(&(was.0.clone(), at + 900)), now));
        assert!(mix_retold(Some(&was), Some(&(was.0.clone(), at + 900)), at - 1_000));
        assert!(!mix_retold(Some(&was), Some(&(was.0.clone(), at + 200)), at - 1_000));
        assert!(mix_retold(Some(&was), Some(&(mix_cue(&song.uri, "youtube:mixPPPPPPPP", at), at)), now), "another blend wasn't told");
        assert!(mix_retold(Some(&was), None, now) && !mix_retold(None, None, now));
    }
}
