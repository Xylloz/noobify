//! The listener's library on their phone: end-to-end encrypted sync, protocol v:2
//! (docs/mobile-sync-v2-protocol.md says it byte by byte, for the phone apps).
//!
//! Linking (Settings > Connections > Phone, "Link Phone") makes a pairing key: 128
//! random bits from the system, kept sealed with the sign-ins (see `secrets`), never in
//! config.json. The phone is handed the same key, as a QR code or a code of 8 groups to
//! type. Everything else comes from the key, by HKDF-SHA256:
//!
//!   - the library's id at the relay (16 bytes, as 32 lower-case hex characters);
//!   - the write token the relay asks of whoever writes it (32 bytes, 64 hex);
//!   - the AES-256-GCM key it is sealed with (32 bytes).
//!
//! What goes up is the library as JSON (`payload`), sealed: a random 96-bit nonce,
//! then the ciphertext and its 16-byte tag, with the id and "v:2" bound in as the AAD.
//! The relay (relay/src/sync.js) keeps only that, the id, the write token's SHA-256
//! and a revision number: it can read nothing of the library, and knows nobody by it.
//!
//! What is sent of each song is what a shared list sends (see `share::list_share`):
//! where it plays from when any noobify can find it there (`link::linkable`), its
//! title, artists and length. Never one of the listener's own files (a `local:` or
//! `file:` uri names a place on their PC), never a cover's address, never a token.
//!
//! Off until Link Phone is clicked. Once linked, a change to the library (see
//! `store::library_edits`) is sent a little after the last of a run of them.

use crate::api::Track;
use crate::lan::Endpoint;
use ring::{aead, hkdf};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The protocol's version, in the payload and the AAD.
pub const VERSION: u64 = 2;
/// HKDF-SHA256's salt: these 15 ASCII bytes, fixed, the same for everyone. (The key
/// itself is uniformly random, so the salt adds nothing secret; fixing it keeps every
/// implementation's derivation the same byte for byte.)
pub const SALT: &[u8] = b"noobify-sync-v2";
pub const INFO_ID: &[u8] = b"noobify-sync-v2-id";
pub const INFO_WRITE: &[u8] = b"noobify-sync-v2-write";
pub const INFO_ENC: &[u8] = b"noobify-sync-v2-enc";
/// Output lengths, in bytes.
pub const ID_LEN: usize = 16;
pub const WRITE_LEN: usize = 32;
pub const ENC_LEN: usize = 32;
pub const NONCE_LEN: usize = 12;
pub const TAG_LEN: usize = 16;
/// The most a sealed library may be, as the relay takes it.
pub const MOST_BYTES: usize = 1024 * 1024;
/// What the QR code's text starts with, before the key in upper-case hex.
pub const QR_PREFIX: &str = "NOOBIFY:SYNC2:";
/// The longest titles, artists and names are cut to (as a shared list's).
const MOST: usize = 200;
/// How long after the last change to the library it is sent.
const SETTLE_SECS: u64 = 8;
/// The most turns of the background watch the song copy's start is waited for.
const HOLD_TURNS: u32 = 5;
/// How long after a failed send it is tried again.
const RETRY_SECS: u64 = 120;

/// What is worked out from the pairing key.
#[derive(Clone, PartialEq)]
pub struct Keys {
    pub id: String,
    pub write_token: String,
    pub aes_key: [u8; ENC_LEN],
}

// (Never the token or the key, wherever it is printed.)
impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keys").field("id", &self.id).field("write_token", &"<hidden>").field("aes_key", &"<hidden>").finish()
    }
}

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[u8], out: &mut [u8]) {
    // (Only fails for more than 255 hash lengths of output.)
    prk.expand(&[info], Len(out.len())).and_then(|okm| okm.fill(out)).expect("HKDF output within its limit");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The id, write token and AES key of a pairing key.
pub fn derive(key: &[u8; 16]) -> Keys {
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, SALT).extract(key);
    let (mut id, mut write, mut aes_key) = ([0u8; ID_LEN], [0u8; WRITE_LEN], [0u8; ENC_LEN]);
    expand(&prk, INFO_ID, &mut id);
    expand(&prk, INFO_WRITE, &mut write);
    expand(&prk, INFO_ENC, &mut aes_key);
    Keys { id: hex(&id), write_token: hex(&write), aes_key }
}

/// The AAD: the id's 32 ASCII characters, then "|v:2".
pub fn aad(id: &str) -> Vec<u8> {
    format!("{id}|v:{VERSION}").into_bytes()
}

fn sealer(keys: &Keys) -> aead::LessSafeKey {
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, &keys.aes_key).expect("a 32-byte key"))
}

/// `plain` sealed under `nonce`, as the relay keeps it: nonce || ciphertext || tag.
pub fn seal_with(keys: &Keys, nonce: [u8; NONCE_LEN], plain: &[u8]) -> Vec<u8> {
    let mut body = plain.to_vec();
    sealer(keys).seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(aad(&keys.id)), &mut body).expect("within AES-GCM's length limit");
    let mut wire = nonce.to_vec();
    wire.extend(body);
    wire
}

/// The same with a fresh random nonce, as every write must have.
pub fn seal(keys: &Keys, plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce).expect("the system's random numbers");
    seal_with(keys, nonce, plain)
}

/// What a sealed library holds, or None when it isn't one sealed by these keys (or is
/// longer than any relay keeps, which a phone refuses unopened too).
pub fn open(keys: &Keys, wire: &[u8]) -> Option<Vec<u8>> {
    if wire.len() < NONCE_LEN + TAG_LEN || wire.len() > MOST_BYTES {
        return None;
    }
    let (nonce, sealed) = wire.split_at(NONCE_LEN);
    let mut body = sealed.to_vec();
    let nonce = aead::Nonce::try_assume_unique_for_key(nonce).ok()?;
    let plain = sealer(keys).open_in_place(nonce, aead::Aad::from(aad(&keys.id)), &mut body).ok()?;
    Some(plain.to_vec())
}

/// The pairing code as typed: 32 upper-case hex characters in 8 groups of 4.
pub fn code(key: &[u8; 16]) -> String {
    key.chunks(2).map(|g| format!("{:02X}{:02X}", g[0], g[1])).collect::<Vec<_>>().join("-")
}

/// The QR code's text: `NOOBIFY:SYNC2:` and the key in upper-case hex (all in the QR
/// alphanumeric set, which makes it a version 3 symbol).
pub fn qr_text(key: &[u8; 16]) -> String {
    format!("{QR_PREFIX}{}", hex(key).to_uppercase())
}

/// A pairing code or QR text back to its key: any case, the prefix optional, and
/// spaces and dashes anywhere ignored. None unless exactly 32 hex digits are left.
pub fn parse(text: &str) -> Option<[u8; 16]> {
    let text = text.trim();
    let text = if text.get(..QR_PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(QR_PREFIX)) { &text[QR_PREFIX.len()..] } else { text };
    let digits: Vec<u8> = text.bytes().filter(|b| !matches!(b, b' ' | b'-')).collect();
    if digits.len() != 32 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut key = [0u8; 16];
    for (i, pair) in digits.chunks(2).enumerate() {
        key[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

/// The pairing key kept for this PC, if linked.
fn kept_key() -> Option<[u8; 16]> {
    parse(&crate::config::load().sync_key)
}

/// The linked phone's pairing key, for the song copy's keys (see `lan`). Never shown.
pub(crate) fn pairing_key() -> Option<[u8; 16]> {
    kept_key()
}

/// Whether a phone is linked.
pub fn linked() -> bool {
    shown_key().is_some()
}

/// The key as Settings shows it: a test run's pretend phone (`--fake-phone`) has a
/// pretend one, which nothing is ever sent by.
fn shown_key() -> Option<[u8; 16]> {
    kept_key().or_else(|| crate::companion_live::fake_phone().map(|_| [7; 16]))
}

/// Bumped by every link, unlink and rotation: a send begun under another key gives up
/// rather than write for it, or write over what the new one keeps.
static KEY_TURN: AtomicU64 = AtomicU64::new(0);
/// Held for the whole of a send, so the old library's delete waits for one in flight
/// (which would otherwise put it back at the relay just after it was deleted).
static SENDING: Mutex<()> = Mutex::new(());
/// Whether a phone is linked, as the background turn reads it without loading the
/// settings every two seconds (see `start`).
static LINKED: AtomicBool = AtomicBool::new(false);

/// The pairing code and QR text of the linked phone's key, for Settings to show.
pub fn pairing() -> Option<(String, String)> {
    shown_key().map(|k| (code(&k), qr_text(&k)))
}

// ---- What is sent.

/// A song as the payload carries it (the relay lists' shape, as `share::list_share`
/// makes it): None for one of the listener's own files or one without a name.
pub fn song(t: &Track) -> Option<Value> {
    if crate::share::own_file(&t.uri) {
        return None;
    }
    let name = crate::along::clean(&t.name, MOST);
    if name.is_empty() {
        return None;
    }
    let mut song = json!({ "t": name });
    if crate::link::linkable(&t.uri) {
        song["u"] = t.uri.clone().into();
    }
    let artists = crate::along::clean(&t.artists, MOST);
    if !artists.is_empty() {
        song["a"] = artists.into();
    }
    if t.duration_ms > 0 && t.duration_ms < 86_400_000 {
        song["d"] = t.duration_ms.into();
    }
    Some(song)
}

/// Something followed or saved, by its id and name: never one that names a place on
/// this PC.
fn followed(kind: &str, c: &crate::api::Card) -> Option<Value> {
    let name = crate::along::clean(&c.name, MOST);
    let id = c.id.trim();
    if id.is_empty() || name.is_empty() || crate::share::own_file(id) || id.len() > 256 || id.chars().any(|ch| ch.is_control() || ch == '\\') || id.starts_with('/') {
        return None;
    }
    Some(json!({ "kind": kind, "id": id, "name": name }))
}

/// What the library holds, gathered for `payload`.
pub struct Library {
    /// The playlists made here: id, name and songs.
    pub lists: Vec<(String, String, Vec<Track>)>,
    /// The liked songs, newest first, each with when it was liked.
    pub liked: Vec<(Track, u64)>,
    pub artists: Vec<crate::api::Card>,
    pub albums: Vec<crate::api::Card>,
    pub dig: crate::dig::Filter,
    /// Songs saved from a dig, by uri.
    pub dug: Vec<String>,
    /// Lyrics offsets as (song uri, audio heard, ms).
    pub offsets: Vec<(String, String, i32)>,
}

impl Library {
    /// The library on this PC now.
    pub fn now() -> Library {
        let catch_all = crate::library::catch_all_id();
        let lists = crate::library::own_lists().into_iter().filter(|(id, _)| Some(id) != catch_all.as_ref()).map(|(id, name)| {
            let songs = crate::youtube::extras(&id);
            (id, name, songs)
        });
        let liked = crate::youtube::saved();
        let times = crate::youtube::saved_times(&liked);
        let dug: std::collections::HashSet<String> = crate::dig::dug().into_iter().collect();
        let dug = liked.iter().filter(|t| dug.contains(&t.uri) && crate::link::linkable(&t.uri)).map(|t| t.uri.clone()).collect();
        Library {
            lists: lists.collect(),
            liked: liked.into_iter().zip(times.into_iter().chain(std::iter::repeat(0))).collect(),
            artists: crate::library::artists(&[]),
            albums: crate::library::albums(&[]),
            dig: crate::config::load().dig,
            dug,
            offsets: crate::lyrics::offsets(),
        }
    }
}

/// What this noobify is, as the payload's `device` says: never a name or an id.
fn device() -> Value {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    json!({ "kind": "desktop", "os": os, "app": crate::update::CURRENT })
}

/// The v:2 payload, its fields in the order they are written: `endpoint` last.
#[derive(serde::Serialize)]
pub struct Payload {
    v: u64,
    rev: u64,
    updated_at: u64,
    device: Value,
    lists: Vec<Value>,
    liked: Vec<Value>,
    follows: Vec<Value>,
    crates: Value,
    lyrics_offsets: Vec<Value>,
    /// Where the phone finds this computer (see `lan`): said only in here, encrypted.
    endpoint: Endpoint,
}

/// The library as the v:2 payload: written as revision `rev` at `now` (unix seconds) by
/// the computer the phone finds at `endpoint`.
pub fn payload(lib: &Library, rev: u64, now: u64, endpoint: Endpoint) -> Payload {
    let lists: Vec<Value> = lib
        .lists
        .iter()
        .map(|(id, name, songs)| {
            let title = crate::along::clean(name.trim_matches('"'), MOST);
            json!({ "id": id, "title": title, "tracks": songs.iter().filter_map(song).collect::<Vec<_>>() })
        })
        .collect();
    let liked: Vec<Value> = lib
        .liked
        .iter()
        .filter_map(|(t, at)| {
            let mut s = song(t)?;
            if *at > 0 {
                s["at"] = (*at).into();
            }
            Some(s)
        })
        .collect();
    let follows: Vec<Value> = lib.artists.iter().filter_map(|c| followed("artist", c)).chain(lib.albums.iter().filter_map(|c| followed("album", c))).collect();
    let d = &lib.dig;
    let offsets: Vec<Value> = lib
        .offsets
        .iter()
        .filter(|(uri, audio, ms)| crate::link::linkable(uri) && *ms != 0 && audio.len() <= 64 && audio.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)))
        .map(|(uri, audio, ms)| json!({ "u": uri, "audio": audio, "ms": ms }))
        .collect();
    let crates = json!({ "dig": { "mode": d.mode, "sounds": d.sounds, "places": d.places, "eras": d.eras, "depth": d.depth }, "saved": lib.dug.iter().filter(|u| crate::link::linkable(u)).collect::<Vec<_>>() });
    Payload { v: VERSION, rev, updated_at: now, device: device(), lists, liked, follows, crates, lyrics_offsets: offsets, endpoint }
}

/// The playlists a payload holds, read back as a shared list is read (see
/// `share::opened`): what a phone's own edits will come back to this PC through, once
/// phones write (v:2 has the desktop as its only writer).
#[cfg_attr(not(test), allow(dead_code))]
pub fn lists_of(payload: &Value) -> Vec<(String, crate::share::Opened)> {
    if payload["v"].as_u64() != Some(VERSION) {
        return Vec::new();
    }
    payload["lists"].as_array().into_iter().flatten().filter_map(|l| Some((l["id"].as_str()?.to_owned(), crate::share::opened(l)))).collect()
}

// ---- Sending it.

/// How the last send went, for Settings to say.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Status {
    pub busy: bool,
    /// What went wrong last, until a send goes through.
    pub trouble: Option<String>,
}

static STATUS: Mutex<Status> = Mutex::new(Status { busy: false, trouble: None });
/// Asked for now (Sync now, a link just made), whatever the wait.
static NOW: AtomicBool = AtomicBool::new(false);

pub fn status() -> Status {
    crate::lock(&STATUS).clone()
}

/// The revision an ETag names (`"7"`, or `W/"7"`), if it names one: quoted once, and
/// nothing but decimal digits inside, as the phones read it too.
fn revision(etag: &str) -> Option<u64> {
    let tag = etag.trim();
    let tag = tag.strip_prefix("W/").unwrap_or(tag);
    let digits = tag.strip_prefix('"')?.strip_suffix('"')?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn etag_of(answer: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    answer.headers().get("etag").and_then(|v| v.to_str().ok()).and_then(revision)
}

/// The revision the relay holds now: 0 when it holds none. What it holds is opened,
/// and the payload's own `rev` counts too: the relay can't forge a payload, but could
/// hand back an older one under a newer ETag, and a revision is never written twice.
fn current(site: &str, keys: &Keys) -> Result<u64, String> {
    let mut answer = crate::http::get(&format!("{site}/api/sync/{}", keys.id)).config().http_status_as_error(false).build().call().map_err(|e| unanswered(&e))?;
    match answer.status().as_u16() {
        200 => {
            let tag = etag_of(&answer).ok_or_else(|| "The server's answer was incomplete".to_owned())?;
            let wire = answer.body_mut().with_config().limit(MOST_BYTES as u64 + 1).read_to_vec().map_err(|e| unanswered(&e))?;
            Ok(tag.max(written_rev(keys, &wire).unwrap_or(0)))
        }
        404 => Ok(0),
        status => Err(refused(status)),
    }
}

/// The revision a sealed library says it was written as, if it opens as a v:2 payload.
fn written_rev(keys: &Keys, wire: &[u8]) -> Option<u64> {
    let payload: Value = serde_json::from_slice(&open(keys, wire)?).ok()?;
    if payload["v"].as_u64() != Some(VERSION) {
        return None;
    }
    payload["rev"].as_u64()
}

fn unanswered(e: &ureq::Error) -> String {
    crate::trace(&format!("sync: {e}"));
    if e.to_string().contains(crate::net::OFFLINE) { "noobify is offline, so your phone wasn't synced".to_owned() } else { "Couldn't reach noobify.xyz, so your phone wasn't synced. Trying again shortly".to_owned() }
}

fn refused(status: u16) -> String {
    crate::trace(&format!("sync: answered {status}"));
    match status {
        403 => "The server didn't accept this PC's code. Get a new code and link your phone again".to_owned(),
        413 => "Your library is too big to sync in one piece yet".to_owned(),
        429 => "Synced too often just now. Trying again shortly".to_owned(),
        500..=599 => format!("noobify's sync service is having trouble (error {status}). Trying again shortly"),
        _ => format!("noobify.xyz refused the sync (error {status})"),
    }
}

/// Seals the library and puts it at the relay over the revision this PC last wrote;
/// a stale one (another device wrote since, or it expired) is read again and written
/// over once. Blocks: call from a worker thread.
pub fn push() -> Result<u64, String> {
    let _sending = crate::lock(&SENDING);
    let turn = KEY_TURN.load(Ordering::SeqCst);
    let key = kept_key().ok_or("No phone is linked")?;
    let keys = derive(&key);
    let site = crate::along::site();
    let lib = Library::now();
    let mut over = crate::config::load().sync_rev;
    let moved_on = || KEY_TURN.load(Ordering::SeqCst) != turn;
    for _ in 0..2 {
        if moved_on() {
            return Err(STALE.to_owned());
        }
        let body = serde_json::to_vec(&payload(&lib, over + 1, crate::now_secs(), crate::lan_server::endpoint())).map_err(|e| e.to_string())?;
        let wire = seal(&keys, &body);
        if wire.len() > MOST_BYTES {
            return Err(refused(413));
        }
        let mut ask = crate::http::put(&format!("{site}/api/sync/{}", keys.id)).config().http_status_as_error(false).build().header("X-Sync-Write-Token", &keys.write_token).header("content-type", "application/octet-stream");
        if over > 0 {
            ask = ask.header("If-Match", &format!("\"{over}\""));
        }
        let answer = ask.send(&wire[..]).map_err(|e| unanswered(&e))?;
        match answer.status().as_u16() {
            200 | 201 => {
                let rev = etag_of(&answer).unwrap_or(over + 1);
                // (Only for the key it was sent under: never onto a new one.)
                crate::config::update(|c| {
                    if parse(&c.sync_key) == Some(key) {
                        (c.sync_rev, c.sync_at) = (rev, crate::now_secs());
                    }
                });
                return Ok(rev);
            }
            409 | 428 => over = current(&site, &keys)?,
            status => return Err(refused(status)),
        }
    }
    Err("Your phone's library kept changing while this PC synced. Trying again shortly".to_owned())
}

/// What a send begun under a key since let go of ends with.
const STALE: &str = "The key changed while syncing";

/// Forgets the library at the relay (with its write token), once any send in flight
/// is over. Blocks.
fn delete_remote(key: &[u8; 16]) -> Result<(), String> {
    let _sending = crate::lock(&SENDING);
    let keys = derive(key);
    let answer = crate::http::delete(&format!("{}/api/sync/{}", crate::along::site(), keys.id)).config().http_status_as_error(false).build().header("X-Sync-Write-Token", &keys.write_token).call().map_err(|e| unanswered(&e))?;
    match answer.status().as_u16() {
        200..=299 | 404 => Ok(()),
        status => Err(refused(status)),
    }
}

fn new_key() -> [u8; 16] {
    let mut key = [0u8; 16];
    getrandom::getrandom(&mut key).expect("the system's random numbers");
    key
}

/// Links a phone: a new pairing key, kept sealed, and the library sent at once. The
/// phone may copy the listener's own songs from here too, with nothing more to turn on
/// (see `lan`; Settings, where the code is shown, says so and turns it off).
pub fn link() {
    let key = new_key();
    KEY_TURN.fetch_add(1, Ordering::SeqCst);
    crate::config::update(|c| {
        (c.sync_key, c.sync_rev, c.sync_at) = (hex(&key), 0, 0);
        c.lan_on = true;
    });
    LINKED.store(true, Ordering::Relaxed);
    crate::lan_server::apply_soon();
    *crate::lock(&STATUS) = Status::default();
    sync_now();
}

/// The settings under a new code `next`, or with no phone linked. Unlinked, the song copy
/// is off; a new code leaves it as the listener had it.
fn rekey(c: &mut crate::config::Config, next: Option<[u8; 16]>) {
    (c.sync_key, c.sync_rev, c.sync_at) = (next.map(|k| hex(&k)).unwrap_or_default(), 0, 0);
    c.lan_on &= next.is_some();
}

/// Unlinks the phone, or (`rotate`) gives it a new key: the library kept under the old
/// one is deleted from the relay, best effort, in the background.
pub fn unlink(rotate: bool) {
    let old = kept_key();
    let next = rotate.then(new_key);
    KEY_TURN.fetch_add(1, Ordering::SeqCst);
    crate::config::update(|c| rekey(c, next));
    LINKED.store(rotate, Ordering::Relaxed);
    // Rotated: started again under the new key's keys. Unlinked: stopped.
    crate::lan_server::apply_soon();
    *crate::lock(&STATUS) = Status::default();
    crate::pool::spawn(move || {
        if let Some(old) = old
            && let Err(e) = delete_remote(&old)
        {
            crate::trace(&format!("sync: the old library wasn't deleted: {e}"));
        }
    });
    if rotate {
        sync_now();
    }
}

/// Sends the library as soon as the background turn comes round (see `start`).
pub fn sync_now() {
    NOW.store(true, Ordering::Relaxed);
}

/// Watches the library, and where the phone finds this computer, while a phone is
/// linked: a run of changes is sent once it has
/// settled for `SETTLE_SECS`, a failed send tried again after `RETRY_SECS`, and Sync
/// now at once. Nothing at all happens until Link Phone is clicked.
pub fn start() {
    LINKED.store(kept_key().is_some(), Ordering::Relaxed);
    crate::pool::spawn(|| {
        let mut seen = (crate::store::library_edits(), crate::lan_server::endpoint());
        // (Once linked, the first turn sends what changed while noobify was closed.)
        let mut due: Option<u64> = Some(0);
        let mut held = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            // (The song copy starting or stopping is waited for, though not for ever: the
            // phone is told where it is with the first library it reads.)
            held = if crate::lan_server::applying() { held + 1 } else { 0 };
            if (1..=HOLD_TURNS).contains(&held) {
                continue;
            }
            let current = (crate::store::library_edits(), crate::lan_server::endpoint());
            let now = crate::now_secs();
            if current != seen {
                seen = current;
                due = Some(now + SETTLE_SECS);
            }
            let asked = NOW.swap(false, Ordering::Relaxed);
            if !LINKED.load(Ordering::Relaxed) || !(asked || due.is_some_and(|at| now >= at)) {
                continue;
            }
            let turn = KEY_TURN.load(Ordering::SeqCst);
            crate::lock(&STATUS).busy = true;
            let result = push();
            let mut status = crate::lock(&STATUS);
            status.busy = false;
            // (Linked, unlinked or rotated meanwhile: what it came to was for another
            // key, and the new one is sent on its own, asked for by `sync_now`.)
            if KEY_TURN.load(Ordering::SeqCst) != turn {
                continue;
            }
            match result {
                Ok(_) => {
                    status.trouble = None;
                    due = None;
                }
                Err(e) => {
                    status.trouble = Some(e);
                    due = Some(now + RETRY_SECS);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Linking a phone is all there is to turn on: the song copy is on with it. A new
    /// code leaves it as the listener had it, unlinking turns it off, and settings from
    /// before there was a song copy, a phone linked already, start with it off.
    #[test]
    fn linking_turns_the_song_copy_on_and_unlinking_off() {
        let on = || crate::config::load().lan_on;
        assert!(!serde_json::from_str::<crate::config::Config>(r#"{"sync_at": 5}"#).unwrap().lan_on);
        link();
        let linked = on();
        // (What `unlink` does to the settings; it would ask the relay too.)
        let after = |lan_on: bool, rotate: bool| {
            crate::config::update(|c| c.lan_on = lan_on);
            crate::config::update(|c| rekey(c, rotate.then_some([3; 16])));
            on()
        };
        let kept = (after(true, true), after(false, true), after(true, false));
        crate::config::update(|c| (c.sync_key, c.lan_on) = (String::new(), false));
        LINKED.store(false, Ordering::Relaxed);
        assert!(linked);
        assert_eq!(kept, (true, false, false));
    }

    fn endpoint_vectors() -> Value {
        serde_json::from_str(include_str!("../docs/mobile-sync-v2-endpoint.vectors.json")).unwrap()
    }

    /// The endpoint a vector says, made as this noobify makes its own.
    fn made(e: &Value) -> Endpoint {
        let ips = |v: &Value| v.as_array().into_iter().flatten().map(|ip| ip.as_str().unwrap().parse().unwrap()).collect::<Vec<_>>();
        match e["port"].as_u64() {
            Some(port) => Endpoint::on(port.try_into().unwrap(), &ips(&e["lanIps"]), &e["tailscaleIp"].as_str().map(|ip| ip.parse().unwrap()).into_iter().collect::<Vec<_>>()),
            None => Endpoint::off(),
        }
    }

    /// Each sealed library of the vectors (Node's crypto, and the iPhone app's own test)
    /// is sealed and opened here to the same bytes, and its endpoint is written by this
    /// noobify letter for letter, as the payload's last field.
    #[test]
    fn the_endpoint_vectors_seal_open_and_are_written_letter_for_letter() {
        let v = endpoint_vectors();
        let keys = derive(&unhex(v["K"].as_str().unwrap()).try_into().unwrap());
        assert_eq!(keys.id, v["id"].as_str().unwrap());
        let sealed = v["sealed"].as_array().unwrap();
        assert_eq!(sealed.len(), 4);
        for case in sealed {
            let name = case["name"].as_str().unwrap();
            let (plain, wire) = (case["plaintext"].as_str().unwrap(), unhex(case["wire"].as_str().unwrap()));
            assert_eq!(seal_with(&keys, unhex(case["nonce"].as_str().unwrap()).try_into().unwrap(), plain.as_bytes()), wire, "{name}");
            assert_eq!(open(&keys, &wire).unwrap(), plain.as_bytes(), "{name}");
            assert_eq!(written_rev(&keys, &wire), case["rev"].as_u64(), "{name}");
            if case["endpoint"].is_null() {
                assert!(!plain.contains("endpoint"), "{name}: from before there was one");
                continue;
            }
            let lib = Library { lists: vec![], liked: vec![], artists: vec![], albums: vec![], dig: Default::default(), dug: vec![], offsets: vec![] };
            let ours = serde_json::to_string(&payload(&lib, 1, 1_767_225_600, made(&case["endpoint"]))).unwrap();
            let last = |text: &str| text[text.find(r#","endpoint":"#).expect("an endpoint")..].to_owned();
            assert_eq!(last(&ours), last(plain), "{name}");
            assert!(!ours.contains("null"), "{name}: {ours}");
            let order: Vec<usize> = [r#"{"v":2,"#, r#""rev":"#, r#""updated_at":"#, r#""device":"#, r#""lists":"#, r#""liked":"#, r#""follows":"#, r#""crates":"#, r#""lyrics_offsets":"#, r#""endpoint":"#].iter().map(|k| ours.find(k).unwrap()).collect();
            assert!(order.is_sorted(), "{order:?} in {ours}");
        }
        // What a reader keeps of an odd one is what this noobify would write itself.
        for case in v["reads"].as_array().unwrap().iter().filter(|c| c["keeps"]["port"].is_u64()) {
            assert_eq!(serde_json::to_value(made(&case["keeps"])).unwrap(), case["keeps"], "{}", case["name"]);
        }
    }

    /// Addresses are told to the phone alone: what goes to the relay has none in it.
    #[test]
    fn the_relay_sees_no_address() {
        let keys = derive(&[5; 16]);
        let lib = Library { lists: vec![], liked: vec![], artists: vec![], albums: vec![], dig: Default::default(), dug: vec![], offsets: vec![] };
        let at = Endpoint::on(47823, &["192.168.1.20".parse().unwrap()], &["100.64.0.7".parse().unwrap()]);
        let body = serde_json::to_vec(&payload(&lib, 1, 1, at)).unwrap();
        let has = |hay: &[u8], what: &str| hay.windows(what.len()).any(|w| w == what.as_bytes());
        let wire = seal(&keys, &body);
        for what in ["192.168.1.20", "100.64.0.7", "47823", "endpoint", "lanIps"] {
            assert!(has(&body, what) && !has(&wire, what), "{what}");
        }
    }

    /// The cross-language test vectors (docs/mobile-sync-v2-vectors.json), which
    /// relay/test-sync-vectors.mjs checks with Node's own crypto too.
    fn vectors() -> Value {
        serde_json::from_str(include_str!("../docs/mobile-sync-v2-vectors.json")).unwrap()
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn the_test_vectors_derive_seal_and_open_byte_for_byte() {
        let v = vectors();
        let key: [u8; 16] = unhex(v["key"].as_str().unwrap()).try_into().unwrap();
        assert_eq!(v["hkdf"]["salt"].as_str().unwrap().as_bytes(), SALT);
        assert_eq!(v["hkdf"]["info_id"].as_str().unwrap().as_bytes(), INFO_ID);
        assert_eq!(v["hkdf"]["info_write"].as_str().unwrap().as_bytes(), INFO_WRITE);
        assert_eq!(v["hkdf"]["info_enc"].as_str().unwrap().as_bytes(), INFO_ENC);
        let keys = derive(&key);
        assert_eq!(keys.id, v["id"].as_str().unwrap());
        assert_eq!(keys.write_token, v["write_token"].as_str().unwrap());
        assert_eq!(hex(&keys.aes_key), v["aes_key"].as_str().unwrap());
        {
            use sha2::Digest;
            assert_eq!(hex(&sha2::Sha256::digest(keys.write_token.as_bytes())), v["write_token_sha256"].as_str().unwrap());
        }
        assert_eq!(String::from_utf8(aad(&keys.id)).unwrap(), v["aad"].as_str().unwrap());
        let nonce: [u8; 12] = unhex(v["nonce"].as_str().unwrap()).try_into().unwrap();
        let plain = v["plaintext"].as_str().unwrap();
        let wire = seal_with(&keys, nonce, plain.as_bytes());
        assert_eq!(hex(&wire), v["wire"].as_str().unwrap());
        assert_eq!(open(&keys, &wire).unwrap(), plain.as_bytes());
        assert_eq!(written_rev(&keys, &wire), Some(1));
        assert_eq!(written_rev(&derive(&[1; 16]), &wire), None, "another key opens nothing");
        assert_eq!(code(&key), v["pairing_code"].as_str().unwrap());
        assert_eq!(qr_text(&key), v["qr_text"].as_str().unwrap());
        // The plaintext is a payload as this noobify reads one.
        let payload: Value = serde_json::from_str(plain).unwrap();
        let lists = lists_of(&payload);
        assert_eq!(lists.len(), 1);
        assert_eq!((lists[0].0.as_str(), lists[0].1.title.as_str(), lists[0].1.tracks[0].uri.as_str()), ("own:1767225600000", "Friday", "youtube:dQw4w9WgXcQ"));
    }

    #[test]
    fn anything_changed_or_sealed_for_another_id_does_not_open() {
        let keys = derive(&[7; 16]);
        let wire = seal(&keys, b"{\"v\":2}");
        assert_eq!(wire.len(), NONCE_LEN + 7 + TAG_LEN);
        for at in [0, NONCE_LEN, wire.len() - 1] {
            let mut bent = wire.clone();
            bent[at] ^= 1;
            assert!(open(&keys, &bent).is_none(), "byte {at}");
        }
        let other = Keys { id: "0".repeat(32), ..keys.clone() };
        assert!(open(&other, &wire).is_none(), "the AAD binds the id");
        assert!(open(&keys, &wire[..NONCE_LEN + TAG_LEN - 1]).is_none());
        // Two seals of the same are never the same (a fresh nonce each).
        assert_ne!(seal(&keys, b"x"), seal(&keys, b"x"));
    }

    #[test]
    fn a_pairing_code_reads_back_however_it_is_typed() {
        let key: [u8; 16] = core::array::from_fn(|i| (i * 17) as u8);
        let c = code(&key);
        assert_eq!(c.split('-').count(), 8);
        assert!(c.split('-').all(|g| g.len() == 4));
        for typed in [c.clone(), c.to_lowercase(), c.replace('-', " "), c.replace('-', ""), qr_text(&key), qr_text(&key).to_lowercase()] {
            assert_eq!(parse(&typed), Some(key), "{typed}");
        }
        for bad in ["", "0011", &c[1..], &format!("{c}0"), &c.replace('A', "G"), "NOOBIFY:SYNC2:", "a\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}", "NOOBIFY:SYNC\u{e9}0001", "\u{1f3b5}\u{1f3b5}\u{1f3b5}\u{1f3b5}"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert!(crate::qr::Qr::encode(&qr_text(&key)).is_some_and(|q| q.size == 29));
    }

    fn track(uri: &str, name: &str) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: "Someone".into(), duration_ms: 1000, art: Some("https://i.scdn.co/image/abc?token=x".into()), ..Default::default() }
    }

    #[test]
    fn the_payload_never_carries_a_file_of_the_listeners_own_nor_a_cover_nor_a_token() {
        let lib = Library {
            lists: vec![("own:1".into(), "Mine".into(), vec![track("youtube:dQw4w9WgXcQ", "Never"), track("local:C:/Users/me/song.mp3", "Mine"), track("file:///home/me/a.flac", "A"), track("spotify:local:x:y:z:1", "L"), track("discogs:9", "A record")])],
            liked: vec![(track("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Groove"), 1_700_000_000), (track("local:/home/me/b.mp3", "B"), 5)],
            artists: vec![crate::api::Card { id: "spotify:artist:1".into(), name: "One".into(), ..Default::default() }, crate::api::Card { id: "local:/home/me".into(), name: "Me".into(), ..Default::default() }],
            albums: vec![crate::api::Card { id: "spotify:album:2".into(), name: "Two".into(), ..Default::default() }],
            dig: Default::default(),
            dug: vec!["spotify:track:4uLU6hMCjMI75M1A2tKUQC".into(), "local:/home/me/c.mp3".into()],
            offsets: vec![("youtube:dQw4w9WgXcQ".into(), "dQw4w9WgXcQ".into(), -400), ("local:/x.mp3".into(), "-".into(), 300)],
        };
        let p = serde_json::to_value(payload(&lib, 3, 1_767_225_600, Endpoint::off())).unwrap();
        let text = p.to_string();
        for never in ["local:", "file:", "/home/me", "C:/Users", "scdn", "token", "spotify:local"] {
            assert!(!text.contains(never), "{never} in {text}");
        }
        assert_eq!((p["v"].as_u64(), p["rev"].as_u64(), p["updated_at"].as_u64()), (Some(2), Some(3), Some(1_767_225_600)));
        let tracks = p["lists"][0]["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0], json!({ "u": "youtube:dQw4w9WgXcQ", "t": "Never", "a": "Someone", "d": 1000 }));
        assert_eq!(tracks[1], json!({ "t": "A record", "a": "Someone", "d": 1000 }), "by its name alone");
        assert_eq!(p["liked"].as_array().unwrap().len(), 1);
        assert_eq!(p["liked"][0]["at"], 1_700_000_000);
        assert_eq!(p["follows"], json!([{ "kind": "artist", "id": "spotify:artist:1", "name": "One" }, { "kind": "album", "id": "spotify:album:2", "name": "Two" }]));
        assert_eq!(p["crates"]["saved"], json!(["spotify:track:4uLU6hMCjMI75M1A2tKUQC"]));
        assert_eq!(p["lyrics_offsets"], json!([{ "u": "youtube:dQw4w9WgXcQ", "audio": "dQw4w9WgXcQ", "ms": -400 }]));
        assert_eq!(p["device"]["kind"], "desktop");
        // Only the keys the protocol names.
        let keys: Vec<&String> = p.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 10, "{keys:?}");
    }

    #[test]
    fn keys_never_print_their_token_or_key() {
        let keys = derive(&[3; 16]);
        let shown = format!("{keys:?}");
        assert!(shown.contains(&keys.id) && !shown.contains(&keys.write_token) && !shown.contains(&hex(&keys.aes_key)), "{shown}");
    }

    #[test]
    fn an_etag_names_its_revision() {
        assert_eq!(revision("\"7\""), Some(7));
        assert_eq!(revision("W/\"12\""), Some(12));
        assert_eq!(revision("nope"), None);
    }

    /// What the phone app's own tests hold a reader to (docs/mobile-sync-v2-parity.json),
    /// held here too, so the desktop and the phones read a code, a tag and an ETag alike.
    fn parity() -> Value {
        serde_json::from_str(include_str!("../docs/mobile-sync-v2-parity.json")).unwrap()
    }

    #[test]
    fn pairing_codes_read_as_the_phones_read_them() {
        let p = parity();
        for case in p["pairing"]["valid"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            let key = parse(text).unwrap_or_else(|| panic!("{text:?} should pair"));
            assert_eq!(hex(&key), case["key"].as_str().unwrap(), "{text:?}");
            assert_eq!(derive(&key).id, case["id"].as_str().unwrap(), "{text:?}");
        }
        for bad in p["pairing"]["invalid"].as_array().unwrap() {
            assert_eq!(parse(bad.as_str().unwrap()), None, "{bad}");
        }
        // And what this PC shows reads back as the phones read it.
        let key = unhex(p["pairing"]["valid"][0]["key"].as_str().unwrap()).try_into().unwrap();
        assert_eq!(parse(&code(&key)), Some(key));
        assert_eq!(parse(&qr_text(&key)), Some(key));
    }

    #[test]
    fn a_forged_tag_an_etag_and_the_size_caps_are_read_as_the_phones_read_them() {
        let (p, v) = (parity(), vectors());
        let keys = derive(&unhex(v["key"].as_str().unwrap()).try_into().unwrap());
        let mut wire = unhex(v["wire"].as_str().unwrap());
        assert!(open(&keys, &wire).is_some());
        *wire.last_mut().unwrap() ^= 0x80;
        assert_eq!(open(&keys, &wire).is_some(), p["forged_tag"]["opens"].as_bool().unwrap());
        for case in p["etag"].as_array().unwrap() {
            let header = case["header"].as_str().unwrap();
            assert_eq!(revision(header), case["rev"].as_u64(), "{header:?}");
        }
        assert_eq!(p["max_wire"].as_u64(), Some(MOST_BYTES as u64));
        assert_eq!(p["min_wire"].as_u64(), Some((NONCE_LEN + TAG_LEN) as u64));
        // Past the cap, nothing is opened, even sealed by these keys.
        let big = seal(&keys, &vec![b' '; MOST_BYTES - NONCE_LEN - TAG_LEN + 1]);
        assert_eq!(big.len(), MOST_BYTES + 1);
        assert!(open(&keys, &big).is_none());
        let edge = seal(&keys, &vec![b' '; MOST_BYTES - NONCE_LEN - TAG_LEN]);
        assert_eq!(open(&keys, &edge).map(|b| b.len()), Some(MOST_BYTES - NONCE_LEN - TAG_LEN), "exactly 1 MiB opens");
        // The vector's payload names the revision its ETag will: rev 1, the first write.
        assert_eq!(written_rev(&keys, &unhex(v["wire"].as_str().unwrap())), revision("\"1\""));
    }

    #[test]
    fn a_library_node_sealed_opens_here() {
        let n = &parity()["node_sealed"];
        let keys = derive(&unhex(n["key"].as_str().unwrap()).try_into().unwrap());
        assert_eq!(keys.id, n["id"].as_str().unwrap());
        assert_eq!(keys.write_token, n["write_token"].as_str().unwrap());
        let plain = open(&keys, &unhex(n["wire"].as_str().unwrap())).expect("Node's seal opens with ring");
        assert_eq!(std::str::from_utf8(&plain).unwrap(), n["plaintext"].as_str().unwrap());
        assert_eq!(written_rev(&keys, &unhex(n["wire"].as_str().unwrap())), Some(4));
    }

    /// Rust and Node, live: a fresh random key, a library sealed here under a random nonce
    /// opened by Node's crypto (relay/sync-peer.mjs), and one Node sealed opened here.
    #[test]
    fn rust_and_node_open_each_others_libraries() {
        use std::io::Write;
        let key = new_key();
        let keys = derive(&key);
        let lib = Library { lists: vec![("own:1".into(), "Fr\u{e9}d\u{e9}ric's \u{1f3b5}".into(), vec![track("youtube:dQw4w9WgXcQ", "Never")])], liked: vec![], artists: vec![], albums: vec![], dig: Default::default(), dug: vec![], offsets: vec![] };
        let plain = serde_json::to_string(&payload(&lib, 1, 1_767_225_600, Endpoint::off())).unwrap();
        let wire = seal(&keys, plain.as_bytes());
        let relay = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("relay");
        // (The relay is a repository of its own: checked where it is checked out at relay/.)
        if !relay.is_dir() {
            return eprintln!("skipped: no relay/");
        }
        let peer = relay.join("sync-peer.mjs");
        let mut node = std::process::Command::new("node");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            node.creation_flags(0x0800_0000);
        }
        let child = node.arg(peer).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn();
        // (Without node on this machine there is no other side to check against.)
        let mut child = match child {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return eprintln!("skipped: no node"),
            child => child.expect("node, to check the round trip"),
        };
        let ask = json!({ "key": hex(&key), "wire": hex(&wire), "plaintext": plain });
        child.stdin.take().unwrap().write_all(ask.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let got: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(got["id"].as_str(), Some(keys.id.as_str()));
        assert_eq!(got["write_token"].as_str(), Some(keys.write_token.as_str()));
        assert_eq!(got["aes_key"].as_str(), Some(hex(&keys.aes_key).as_str()));
        assert_eq!(got["opened"].as_str(), Some(plain.as_str()), "Node opens what Rust sealed");
        let back = unhex(got["wire"].as_str().unwrap());
        assert_ne!(back[..NONCE_LEN], wire[..NONCE_LEN], "a fresh nonce on each side");
        assert_eq!(open(&keys, &back).as_deref(), Some(plain.as_bytes()), "Rust opens what Node sealed");
        assert!(open(&derive(&[9; 16]), &back).is_none());
    }
}
