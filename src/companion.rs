//! The phone as a second pair of speakers and a remote for this noobify: what is said
//! between them, without the network. docs/companion-stream-v1.md is the contract, byte
//! for byte, with its test vectors beside it. `companion_live` holds the connection,
//! `companion_audio` the sound.
//!
//! Two things here can't be got wrong elsewhere, by how they are typed:
//! - every frame is sealed: `Sealer::seal` is the one way to bytes for the wire, and
//!   counts by itself, so no number is ever used twice under a key;
//! - nothing says where a song comes from: what is sent is built of `Id` and `Words`
//!   alone, and neither can be made of a song's address as it is.

use crate::api::Track;
use ring::{aead, hkdf, hmac};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// The protocol's version, as the server's hello says it.
pub const VERSION: u8 = 1;
pub const INFO_C2S: &[u8] = b"noobify-companion-v1/c2s";
pub const INFO_S2C: &[u8] = b"noobify-companion-v1/s2c";
/// What a frame's first byte says it is.
pub const HELLO: u8 = 0;
pub const CONTROL: u8 = 1;
pub const AUDIO: u8 = 2;
/// The bytes before the ciphertext: the kind, then the frame's number.
pub const CLEAR: usize = 9;
const TAG: usize = 16;
/// The header of a sound frame, before the Opus packet.
pub const AUDIO_HEAD: usize = 18;
/// `codec`: Opus, 48 kHz, two channels.
pub const OPUS: u8 = 1;
/// `flags`: the first frame of its epoch.
pub const FIRST: u8 = 1;
/// The longest frame taken from the phone.
pub const MOST_ASK: usize = 16 * 1024;
/// The most rows on a page.
pub const PAGE: usize = 100;
/// The largest cover sent.
pub const MOST_ART: usize = 512 * 1024;
/// The longest title, name or line of a lyric, in characters.
const MOST_WORDS: usize = 200;
/// The most songs (and lists, and covers) an id is kept for.
const MOST_KNOWN: usize = 50_000;

struct Len;

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        32
    }
}

/// The two AES-256 keys of one connection, one for each way: from the pairing key and
/// what both sides made up for this connection alone.
pub fn derive(secret: &[u8; 16], client: &[u8; 16], server: &[u8; 16]) -> ([u8; 32], [u8; 32]) {
    let salt = [&client[..], &server[..]].concat();
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(secret);
    let of = |info: &[u8]| {
        let mut out = [0u8; 32];
        prk.expand(&[info], Len).and_then(|okm| okm.fill(&mut out)).expect("HKDF output within its limit");
        out
    };
    (of(INFO_C2S), of(INFO_S2C))
}

fn cipher(key: &[u8; 32]) -> aead::LessSafeKey {
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).expect("a 32-byte key"))
}

/// GCM's nonce for frame `n`: four zero bytes, then the number.
fn nonce(n: u64) -> aead::Nonce {
    let mut out = [0u8; 12];
    out[4..].copy_from_slice(&n.to_be_bytes());
    aead::Nonce::assume_unique_for_key(out)
}

/// Seals what goes one way, each frame under the next number.
pub struct Sealer {
    key: aead::LessSafeKey,
    next: u64,
}

impl Sealer {
    pub fn new(key: &[u8; 32]) -> Self {
        Self { key: cipher(key), next: 0 }
    }

    /// How many frames were sealed: the next one's number.
    pub fn count(&self) -> u64 {
        self.next
    }

    /// The frame `plain` goes as. None once the numbers have run out.
    pub fn seal(&mut self, kind: u8, plain: &[u8]) -> Option<Vec<u8>> {
        let n = self.next;
        self.next = n.checked_add(1)?;
        let mut out = Vec::with_capacity(CLEAR + plain.len() + TAG);
        out.push(kind);
        out.extend_from_slice(&n.to_be_bytes());
        let mut body = plain.to_vec();
        self.key.seal_in_place_append_tag(nonce(n), aead::Aad::from(&out[..]), &mut body).ok()?;
        out.append(&mut body);
        Some(out)
    }
}

/// Why a frame isn't taken. Any of them ends the connection.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Unopened {
    /// Too short, or of no kind there is.
    Shape,
    /// Not the number that comes next: sent before, out of order, or one is missing.
    Number,
    /// Sealed with another key, or changed on the way.
    Forged,
}

/// Opens what comes one way: each frame once, in order, none missing.
pub struct Opener {
    key: aead::LessSafeKey,
    next: u64,
}

impl Opener {
    pub fn new(key: &[u8; 32]) -> Self {
        Self { key: cipher(key), next: 0 }
    }

    /// The kind and the plaintext of `frame`.
    pub fn open(&mut self, frame: &[u8]) -> Result<(u8, Vec<u8>), Unopened> {
        if frame.len() < CLEAR + TAG || !matches!(frame[0], CONTROL | AUDIO) {
            return Err(Unopened::Shape);
        }
        let (clear, sealed) = frame.split_at(CLEAR);
        let n = u64::from_be_bytes(clear[1..].try_into().expect("eight bytes"));
        if n != self.next {
            return Err(Unopened::Number);
        }
        let mut body = sealed.to_vec();
        let len = self.key.open_in_place(nonce(n), aead::Aad::from(clear), &mut body).map_err(|_| Unopened::Forged)?.len();
        body.truncate(len);
        self.next = n.checked_add(1).ok_or(Unopened::Number)?;
        Ok((clear[0], body))
    }
}

/// The one frame sent unsealed, the server's first: its half of the keys. (Changed on
/// the way, the keys differ, and the first sealed frame doesn't open.)
pub fn hello(server: &[u8; 16]) -> Vec<u8> {
    [&[HELLO, VERSION][..], server].concat()
}

/// What stands before each Opus packet. Numbers are big-endian, as everywhere here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioHead {
    /// Goes up at a seek, a skip, a pause or a switch of output: what is still waiting
    /// of an older one is never played.
    pub epoch: u32,
    /// Counts the sound frames of a connection, over all epochs.
    pub seq: u32,
    /// Where the frame begins, from its epoch's first.
    pub pts_ms: u64,
    pub codec: u8,
    pub flags: u8,
}

impl AudioHead {
    pub fn bytes(&self) -> [u8; AUDIO_HEAD] {
        let mut out = [0u8; AUDIO_HEAD];
        out[..4].copy_from_slice(&self.epoch.to_be_bytes());
        out[4..8].copy_from_slice(&self.seq.to_be_bytes());
        out[8..16].copy_from_slice(&self.pts_ms.to_be_bytes());
        (out[16], out[17]) = (self.codec, self.flags);
        out
    }

    /// (As the phone reads it: here, for the tests.)
    #[cfg(test)]
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let b = bytes.get(..AUDIO_HEAD)?;
        Some(Self {
            epoch: u32::from_be_bytes(b[..4].try_into().ok()?),
            seq: u32::from_be_bytes(b[4..8].try_into().ok()?),
            pts_ms: u64::from_be_bytes(b[8..16].try_into().ok()?),
            codec: b[16],
            flags: b[17],
        })
    }
}

// ---- What a song is called on the wire.

/// What a song, a list or a cover goes by: 16 hex characters that say nothing of where
/// it comes from. Made by `Names` alone, from its address and a secret of this run.
#[derive(Serialize, Clone, PartialEq, Eq, Hash, Debug)]
#[serde(transparent)]
pub struct Id(String);

impl Id {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `hex(HMAC-SHA256(salt, address)[0..8])`.
pub fn opaque(salt: &[u8; 32], address: &str) -> Id {
    let tag = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, salt), address.as_bytes());
    Id(crate::lan::hex(&tag.as_ref()[..8]))
}

/// Text for a person to read: a title, a name, a line of a lyric. What in it says where
/// something is (a link, a service's own id, a path) is taken out.
#[derive(Serialize, Clone, PartialEq, Debug, Default)]
#[serde(transparent)]
pub struct Words(String);

/// What each service's own ids, and a file's, begin with. The first `TOLD` of them are
/// never said at all, not even with nothing after them (see `no_scheme`).
const SCHEMES: [&str; 12] = ["youtube:", "soundcloud:", "spotify:", "deezer:", "discogs:", "local:", "file:", "http:", "https:", "data:", "noobify:", "www."];

/// Whether `s` begins as a path does: from a drive, a share or the root.
fn path_like(s: &str) -> bool {
    let b = s.as_bytes();
    s.starts_with("\\\\")
        || s.starts_with("~/")
        || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
        || (s.starts_with('/') && s[1..].contains('/') && s[1..].starts_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '/')))
}

const TOLD: usize = 9;

/// What is never said, wherever it stands in a word: a link, a page or a picture of a
/// service's, a folder of somebody's.
const PLACES: [&str; 8] = ["://", "\\", "www.", "youtu.be", "ytimg", "sndcdn", "dzcdn", "/home/"];

/// The ends of web addresses songs are shared by, as they stand before a path.
const HOSTS: [&str; 9] = [".com", ".net", ".org", ".be", ".link", ".gl", ".fm", ".io", ".co"];

/// Whether a word names a place: `youtube:…`, `https://…`, `youtu.be/…`, `i.ytimg.com`,
/// `C:\…`. (A scheme with nothing after it but marks, as in "Spotify: the story", is only
/// a word: see `Words::of`.)
fn place(word: &str) -> bool {
    let bare = word.trim_start_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '/' | '\\' | '~'));
    let low = word.to_lowercase();
    let goes_on = |rest: &str| rest.contains(|c: char| c.is_alphanumeric() || c == '/');
    PLACES.iter().any(|p| low.contains(p))
        || path_like(bare)
        || SCHEMES.iter().any(|s| low.match_indices(s).any(|(at, _)| goes_on(&low[at + s.len()..])))
        || low.split_once('/').is_some_and(|(host, rest)| !rest.is_empty() && HOSTS.iter().any(|end| host.ends_with(end)))
}

/// A word without the colon that would make a scheme of it: "Spotify:" is "Spotify". So
/// what is never sent is not in a title either, and whoever looks for it can look for it
/// everywhere.
fn no_scheme(word: &str) -> String {
    let mut out = word.to_owned();
    // (Again until there is none: with one colon out, another may stand where it did.)
    while let Some(at) = SCHEMES[..TOLD].iter().find_map(|s| {
        out.match_indices(':').map(|(colon, _)| colon).find(|&colon| out[..=colon].to_lowercase().ends_with(s))
    }) {
        out.remove(at);
    }
    out
}

impl Words {
    pub fn of(text: &str) -> Self {
        let clean = crate::along::clean(text, MOST_WORDS);
        // (A path may have spaces in it: all of it goes.)
        if path_like(&clean) {
            return Self(String::new());
        }
        Self(clean.split(' ').filter(|w| !place(w)).map(no_scheme).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
    }

    /// `of`, or `other` when nothing is left.
    fn or(text: &str, other: &str) -> Self {
        let words = Self::of(text);
        if words.0.is_empty() { Self(other.to_owned()) } else { words }
    }
}

/// A song as the phone is told of it: these seven, and nothing else.
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Song {
    pub id: Id,
    pub title: Words,
    pub artist: Words,
    pub album: Words,
    pub dur_ms: u32,
    /// What its cover is asked for by, and kept by; null when it has none.
    pub art_hash: Option<Id>,
    pub liked: bool,
}

/// What stands behind the ids given out, so the phone can ask for them back: the latest
/// `MOST_KNOWN` of them.
struct Known<T> {
    of: HashMap<Id, T>,
    order: VecDeque<Id>,
}

impl<T> Default for Known<T> {
    fn default() -> Self {
        Self { of: HashMap::new(), order: VecDeque::new() }
    }
}

impl<T> Known<T> {
    fn note(&mut self, id: &Id, what: T) {
        if self.of.insert(id.clone(), what).is_none() {
            self.order.push_back(id.clone());
        }
        while self.order.len() > MOST_KNOWN {
            if let Some(old) = self.order.pop_front() {
                self.of.remove(&old);
            }
        }
    }

    fn get(&self, id: &str) -> Option<&T> {
        self.of.get(&Id(id.to_owned()))
    }
}

/// Names songs, lists and covers for the phone, and knows them again by the names given.
pub struct Names {
    salt: [u8; 32],
    songs: Known<Track>,
    lists: Known<String>,
    covers: Known<String>,
}

impl Names {
    pub fn new(salt: [u8; 32]) -> Self {
        Self { salt, songs: Known::default(), lists: Known::default(), covers: Known::default() }
    }

    /// Says which run's ids these are, so the phone lets go of an earlier run's.
    pub fn run(&self) -> Id {
        opaque(&self.salt, "")
    }

    pub fn song(&mut self, t: &Track, liked: bool) -> Song {
        let id = opaque(&self.salt, &t.uri);
        self.songs.note(&id, t.clone());
        let art_hash = t.art_big.as_ref().or(t.art.as_ref()).filter(|a| !a.is_empty()).map(|art| {
            let id = opaque(&self.salt, &format!("art {art}"));
            self.covers.note(&id, art.clone());
            id
        });
        Song { id, title: Words::or(&t.name, "Untitled"), artist: Words::of(&t.artists), album: Words::of(&t.album), dur_ms: t.duration_ms, art_hash, liked }
    }

    pub fn list(&mut self, list: &str) -> Id {
        let id = opaque(&self.salt, &format!("list {list}"));
        self.lists.note(&id, list.to_owned());
        id
    }

    /// The song an id was given to; None for one never given.
    pub fn song_of(&self, id: &str) -> Option<Track> {
        self.songs.get(id).cloned()
    }

    pub fn list_of(&self, id: &str) -> Option<String> {
        self.lists.get(id).cloned()
    }

    /// Where the cover `id` is from, on this computer or the web. (Never said.)
    pub fn cover_of(&self, id: &str) -> Option<(Id, String)> {
        self.covers.of.get_key_value(&Id(id.to_owned())).map(|(k, v)| (k.clone(), v.clone()))
    }
}

// ---- What is said.

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Where {
    Phone,
    Pc,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Repeats {
    Off,
    All,
    One,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct State {
    pub seq: u64,
    pub epoch: u32,
    pub playing: bool,
    pub loading: bool,
    pub output: Where,
    pub pc_volume: f32,
    pub pos_ms: u32,
    /// The `pts_ms` (of `epoch`) that sounds at `pos_ms`; null while no sound is sent.
    pub pos_pts_ms: Option<u64>,
    pub dur_ms: u32,
    pub repeat: Repeats,
    pub shuffle: bool,
    pub track: Option<Song>,
    pub queue_index: Option<usize>,
    pub queue_len: usize,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Lyric {
    /// When it is sung, in the song; null in words that aren't timed.
    pub ms: Option<u32>,
    pub text: Words,
}

#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct ListRow {
    pub id: Id,
    pub title: Words,
    pub count: usize,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// Not JSON, or nothing the contract knows.
    BadMessage,
    /// An id this run never gave, or a place past the queue's end.
    NotFound,
    /// Nothing can be played yet: noobify is still starting, or signed out.
    NotReady,
}

/// Everything this computer says. (No field of it is a plain string: see the top.)
#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Say {
    Welcome { version: u8, name: Words, run: Id },
    State(State),
    Lyrics { id: Id, synced: bool, lines: Vec<Lyric> },
    Playlists { page: usize, pages: usize, total: usize, items: Vec<ListRow> },
    PlaylistTracks { context_id: Id, page: usize, pages: usize, total: usize, items: Vec<Song> },
    QueuePage { page: usize, pages: usize, total: usize, first_index: usize, items: Vec<Song> },
    Art { art_hash: Id, mime: Mime, data: Base64 },
    /// `art_hash`'s cover can't be had just now.
    ArtMissing { art_hash: Id },
    Pong { n: u64 },
    Error { code: Trouble },
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub enum Mime {
    #[serde(rename = "image/jpeg")]
    Jpeg,
}

/// Bytes, as standard base64 with its padding.
#[derive(Serialize, Clone, PartialEq, Debug)]
#[serde(transparent)]
pub struct Base64(String);

impl Base64 {
    pub fn of(bytes: &[u8]) -> Self {
        const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for c in bytes.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
            }
        }
        Self(out)
    }
}

/// Everything the phone may ask.
#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    Play,
    Pause,
    Next,
    Prev,
    Seek { pos_ms: u64 },
    SetOutput { output: Where },
    SetPcVolume { volume: f32 },
    PlayTrack { id: String, #[serde(default)] context_id: Option<String> },
    PlayQueueIndex { index: usize, #[serde(default)] id: Option<String> },
    QueueNext { id: String },
    ToggleLike { id: String },
    SetRepeat { repeat: Repeats },
    SetShuffle { shuffle: bool },
    /// `seen`: the number of the last frame opened; null before the first. `name`: what
    /// the phone is called, from one that says it.
    Ping { n: u64, #[serde(default)] seen: Option<u64>, #[serde(default)] name: Option<String> },
    GetPlaylists { #[serde(default)] page: usize },
    GetPlaylistTracks { context_id: String, #[serde(default)] page: usize },
    GetQueue { #[serde(default)] page: usize },
    GetArt { art_hash: String },
}

/// How many pages `total` rows make (one, empty, for none).
pub fn pages(total: usize) -> usize {
    total.div_ceil(PAGE).max(1)
}

#[cfg(test)]
#[path = "companion_tests.rs"]
pub(crate) mod tests;
