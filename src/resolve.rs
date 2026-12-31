//! Songs that come in known only by their names (from Apple Music's library, a CSV
//! another service exported, an `.m3u` of files not on this PC, a shared list naming
//! a song with no link), and how each becomes one noobify can play.
//!
//! Whatever brought them in, they arrive as an `Imported`, and `save` puts them in
//! the listener's own playlists (`own:<ms>`, see `library`) at once, the same with
//! Spotify or without. A song not matched yet is kept in its place as a `named:` row,
//! never left out: it plays as a record does, matched on YouTube by its artist and
//! title when it is played (see `youtube::source_for`), and a gentle background queue
//! (`start`) looks it up meanwhile, one song at a time, unless the listener wants
//! nothing done ahead (`playfirst::Mode::Strict`): (1) what was found for the same
//! artist and title before, here (`resolved.json`: importing again is instant and
//! changes nothing), (2) the open catalogue (`catalog::find`, a `deezer:` record),
//! (3) under Background Trickle only, a YouTube search, its length within three seconds and never another take (a
//! remix, a live one, a cover…) unless the song itself is one. Found, the row becomes
//! that song in every playlist it is in. "Couldn't tell" (offline, a service holding
//! noobify back) is never taken for "not found": it is asked again later.

use crate::api::Track;
use std::collections::{HashMap, VecDeque};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// One song as an import names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImpSong {
    pub name: String,
    pub artist: String,
    pub album: String,
    /// Its length in ms; 0 when not known.
    pub dur_ms: u32,
    /// Carried through for when the catalogue can be asked by it (Apple's own API,
    /// some CSVs give it); not used to match yet.
    pub isrc: Option<String>,
    /// When it was put in its list there, in unix seconds; 0 when not known.
    pub added: u64,
}

/// One playlist as an import has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImpList {
    pub name: String,
    pub songs: Vec<ImpSong>,
    /// What it came from, in a few words ("Apple Music library", "CSV").
    pub source: String,
}

/// Everything one import brought: playlists, songs liked there, and listens.
#[derive(Default)]
pub struct Imported {
    pub playlists: Vec<ImpList>,
    pub liked: Vec<ImpSong>,
    pub plays: Vec<crate::stats::Play>,
    /// The files among them that couldn't be read (cut short, say), by name.
    pub unread: Vec<String>,
}

impl Imported {
    pub fn is_empty(&self) -> bool {
        self.playlists.iter().all(|l| l.songs.is_empty()) && self.liked.is_empty() && self.plays.is_empty()
    }
}

/// The name the songs liked in an import are kept under: a playlist of their own,
/// beside Liked Songs rather than in it.
pub const LIKED_LIST: &str = "Liked (imported)";

/// How a song is known whatever spelling of its case: "artist\ntitle", lowercased.
pub fn key(artist: &str, title: &str) -> String {
    format!("{}\n{}", artist.trim().to_lowercase(), title.trim().to_lowercase())
}

fn hash(text: &str) -> u64 {
    crate::hash::fnv1a64(text.bytes())
}

/// The uri of a song known only by its name: `named:` and 16 hex digits of its `key`,
/// so the same song named in two imports is one row.
pub fn named_uri(artist: &str, title: &str) -> String {
    format!("named:{:016x}", hash(&key(artist, title)))
}

/// The hex digits of a `named:` uri, if it is one.
pub fn named_id(uri: &str) -> Option<&str> {
    // (Lowercase only, as `named_uri` writes it: one song, one bank key.)
    uri.strip_prefix("named:").filter(|id| id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

pub fn is_named(uri: &str) -> bool {
    named_id(uri).is_some()
}

/// The row a song not matched yet is kept as.
pub fn named_track(song: &ImpSong) -> Track {
    Track { uri: named_uri(&song.artist, &song.name), name: song.name.clone(), artists: song.artist.clone(), album: song.album.clone(), duration_ms: song.dur_ms, added_at: song.added, ..Default::default() }
}

fn song_of(t: &Track) -> ImpSong {
    ImpSong { name: t.name.clone(), artist: t.artists.clone(), album: t.album.clone(), dur_ms: t.duration_ms, isrc: None, added: t.added_at }
}

/// What was found for each song looked up, by `key`.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Cache {
    found: HashMap<String, Track>,
    /// Songs both services answered had no match, with when: asked again after `MISS_DAYS`.
    missed: HashMap<String, u64>,
}

/// How long a song nothing matched is left before it is looked for again.
const MISS_DAYS: u64 = 30;

fn file() -> std::path::PathBuf {
    crate::config::dir().join("resolved.json")
}

static CACHE: crate::store::Store<Cache> = crate::store::Store::new(file, "the songs matched by name");

/// What a lookup came to.
#[derive(Clone)]
pub enum Answer {
    Found(Track),
    /// Every service answered, and none has it.
    NotFound,
    /// A service couldn't be asked or didn't answer: asked again later.
    Unknown,
}

/// (A song found is the same answer as another by its uri.)
impl PartialEq for Answer {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Answer::Found(a), Answer::Found(b)) => a.uri == b.uri,
            (Answer::NotFound, Answer::NotFound) | (Answer::Unknown, Answer::Unknown) => true,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Answer::Found(t) => write!(f, "Found({})", t.uri),
            Answer::NotFound => f.write_str("NotFound"),
            Answer::Unknown => f.write_str("Unknown"),
        }
    }
}

/// The services a song is looked up with: the catalogue (`Some(None)`: it answered,
/// no such song; `None`: it couldn't be asked) and a YouTube search (`None`: not
/// asked now, or nothing came back, which may be a moment offline).
pub struct Lookups<'a> {
    pub catalog: &'a dyn Fn(&str, &str) -> Option<Option<Track>>,
    pub youtube: &'a dyn Fn(&str) -> Option<Vec<Track>>,
}

/// What was found here before for this song, if anything was: `Some(NotFound)` for
/// a song nothing matched within `MISS_DAYS`.
fn cached(k: &str, now: u64) -> Option<Answer> {
    CACHE.read(|c| match c.found.get(k) {
        Some(t) => Some(Answer::Found(t.clone())),
        None => c.missed.get(k).filter(|at| now.saturating_sub(**at) < MISS_DAYS * 86_400).map(|_| Answer::NotFound),
    })
}

/// Keeps what was found for some songs, by `key` (the file written once for them all).
fn remember(answers: &[(String, Answer)], now: u64) {
    if answers.iter().all(|(_, answer)| matches!(answer, Answer::Unknown)) {
        return;
    }
    CACHE.edit(|c| {
        for (k, answer) in answers {
            match answer {
                Answer::Found(t) => {
                    c.missed.remove(k);
                    c.found.insert(k.clone(), Track { added_at: 0, from: None, ..t.clone() });
                }
                Answer::NotFound => drop(c.missed.insert(k.clone(), now)),
                Answer::Unknown => {}
            }
        }
    });
}

/// The song already found for this one here, if any: instant, nothing asked.
pub fn known(song: &ImpSong) -> Option<Track> {
    match cached(&key(&song.artist, &song.name), u64::MAX / 2) {
        Some(Answer::Found(t)) => Some(t),
        _ => None,
    }
}

/// The row a song goes in as now: what was found for it before, or its `named:` row.
pub fn track_for(song: &ImpSong) -> Track {
    match known(song) {
        Some(t) => Track { added_at: song.added, ..t },
        None => named_track(song),
    }
}

/// Whether `candidate` is the song `want` names: the title (without what is in
/// brackets) and the artist both said, its length within three seconds when both are
/// known, and no other take of it (a remix, a live one, a cover…) unless `want` is.
pub fn fits(want: &ImpSong, candidate: &Track) -> bool {
    let norm = crate::lyrics::norm;
    let (title, artist) = (norm(&want.name), norm(&want.artist));
    if title.is_empty() || artist.is_empty() {
        return false;
    }
    if want.dur_ms > 0 && candidate.duration_ms > 0 && want.dur_ms.abs_diff(candidate.duration_ms) > 3_000 {
        return false;
    }
    if crate::standin::another_take(&want.name, &candidate.name) {
        return false;
    }
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let by = if candidate.credits.is_empty() { candidate.artists.clone() } else { candidate.credits.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ") };
    let named = plain(&norm(want.artist.split([',', '&']).next().unwrap_or_default()));
    let (cand_title, cand_by) = (plain(&norm(&candidate.name)), plain(&norm(&by)));
    // (An upload's title often says the artist too: "Artist - Song".)
    !named.is_empty() && (cand_by.contains(&named) || cand_title.contains(&named)) && cand_title.contains(&plain(&title)) && !plain(&title).is_empty()
}

/// Looks one song up (see the top of this file), with `look`, and keeps the answer.
pub fn resolve_with(song: &ImpSong, look: &Lookups, now: u64) -> Answer {
    let answer = look_up(song, look, now);
    remember(&[(key(&song.artist, &song.name), answer.clone())], now);
    answer
}

/// Looks one song up, with `look`: what was found before, else by asking.
fn look_up(song: &ImpSong, look: &Lookups, now: u64) -> Answer {
    if let Some(answer) = cached(&key(&song.artist, &song.name), now) {
        return answer;
    }
    if song.name.trim().is_empty() || song.artist.trim().is_empty() {
        return Answer::NotFound;
    }
    let catalog = (look.catalog)(&song.artist, &song.name);
    if let Some(Some(t)) = &catalog {
        // (The catalogue matched its title and artist itself: see `catalog::find`.)
        let length_fits = song.dur_ms == 0 || t.duration_ms == 0 || song.dur_ms.abs_diff(t.duration_ms) <= 3_000;
        if length_fits && !crate::standin::another_take(&song.name, &t.name) {
            return Answer::Found(t.clone());
        }
    }
    match (look.youtube)(&format!("{} {}", song.artist, song.name)) {
        Some(found) if !found.is_empty() => match crate::youtube::best_upload(&song.artist, &song.name, found.iter().filter(|t| fits(song, t))) {
            Some(t) => Answer::Found(t.clone()),
            // (Not found only once the catalogue answered too.)
            None if catalog.is_some() => Answer::NotFound,
            None => Answer::Unknown,
        },
        _ => Answer::Unknown,
    }
}

/// What one `save` did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub lists: usize,
    pub songs: usize,
    /// Of `songs`, how many were matched already (found here before).
    pub matched: usize,
    pub plays_added: usize,
    pub plays_there: usize,
    /// See `Imported::unread`.
    pub unread: Vec<String>,
}

/// Said of files of an import that couldn't be read.
pub fn unread_words(files: &[String]) -> String {
    format!("{} couldn't be read: {} damaged or cut short", files.join(" and "), if files.len() == 1 { "it is" } else { "they are" })
}

impl Saved {
    /// In a few words, for a toast.
    pub fn said(&self) -> String {
        let n = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let mut parts = Vec::new();
        if self.lists > 0 {
            parts.push(format!("{} ({})", n(self.lists, "playlist"), n(self.songs, "song")));
        }
        if self.plays_added > 0 || self.plays_there > 0 {
            parts.push(n(self.plays_added, "listen"));
        }
        if parts.is_empty() {
            return "Nothing to import there".to_owned();
        }
        let mut said = format!("Imported {}", parts.join(" and "));
        if self.songs > self.matched {
            said.push_str(". Songs not matched yet play from YouTube by name");
            if crate::playfirst::mode() != crate::playfirst::Mode::Strict {
                said.push_str(", and are looked up in the background");
            }
        }
        if !self.unread.is_empty() {
            said.push_str(&format!(". {}", unread_words(&self.unread)));
        }
        said
    }
}

/// The playlist made here with this name, if there is one.
fn own_named(name: &str) -> Option<String> {
    crate::library::playlists(&[]).into_iter().find(|c| crate::library::is_own(&c.id) && c.name == name).map(|c| c.id)
}

/// Puts what was imported in the library (each playlist as one of the listener's
/// own: the same one as before when one of that name is here, so importing again
/// adds nothing twice) and the listens in the stats, and wakes the background queue
/// for whatever is not matched yet. Nothing is asked of any service here.
pub fn save(imported: Imported) -> Result<Saved, String> {
    let mut saved = Saved { unread: imported.unread, ..Default::default() };
    let mut lists = imported.playlists;
    if !imported.liked.is_empty() {
        lists.push(ImpList { name: LIKED_LIST.to_owned(), songs: imported.liked, source: String::new() });
    }
    for list in lists.into_iter().filter(|l| !l.songs.is_empty()) {
        let name = if list.name.trim().is_empty() { "Imported playlist".to_owned() } else { list.name.trim().to_owned() };
        let id = own_named(&name).unwrap_or_else(|| crate::library::create(&name).id);
        crate::library::mark_imported(&id);
        let tracks: Vec<Track> = list.songs.iter().map(track_for).collect();
        saved.matched += tracks.iter().filter(|t| !is_named(&t.uri)).count();
        saved.songs += tracks.len();
        crate::library::add(&id, tracks);
        saved.lists += 1;
    }
    if !imported.plays.is_empty() {
        let mut plays = imported.plays;
        for p in &mut plays {
            if p.uri.is_empty() {
                p.uri = track_for(&ImpSong { name: p.name.clone(), artist: p.artist.clone(), ..Default::default() }).uri;
            }
        }
        (saved.plays_added, saved.plays_there) = crate::stats::import_plays(plays)?;
    }
    wake();
    Ok(saved)
}

// ---- The background queue: one song at a time, gently.

struct Queue {
    songs: VecDeque<ImpSong>,
    /// Asked to look through the playlists again (`wake`).
    rescan: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { songs: VecDeque::new(), rescan: true });
static READY: Condvar = Condvar::new();

/// At least this long between two questions of the catalogue…
const CATALOG_GAP: Duration = Duration::from_millis(1500);
/// …and of YouTube's search, which the songs played now need more.
const YOUTUBE_GAP: Duration = Duration::from_secs(30);

/// Has the queue look through the playlists for songs not matched yet.
pub fn wake() {
    crate::lock(&QUEUE).rescan = true;
    READY.notify_all();
}

/// Every `named:` row in the listener's own playlists, each once.
fn unmatched() -> Vec<ImpSong> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    // (In the order they were made, each from its top: the same every time.)
    let mut lists: Vec<String> = crate::youtube::added_counts().into_keys().collect();
    lists.sort();
    for id in lists {
        for t in crate::youtube::extras(&id) {
            if is_named(&t.uri) && seen.insert(t.uri.clone()) {
                out.push(song_of(&t));
            }
        }
    }
    out
}

/// Puts what was found for some `named:` rows in their places, in every playlist they
/// are in (keeping when each was put there); where that song is in the list already, the
/// row just goes. Each list is written once for them all: the file holds every song of
/// every playlist made here, megabytes of it in a large library.
pub fn replace(found: &[(String, Track)]) {
    let mut lists: std::collections::BTreeMap<String, Vec<&(String, Track)>> = Default::default();
    for one in found {
        for id in crate::youtube::added_to(&one.0) {
            lists.entry(id).or_default().push(one);
        }
    }
    for (id, found) in lists {
        crate::youtube::edit_extras(&id, |list| put_in_place(list, &found));
        // (Their seams in the list's mix go with them: see `transitions`.)
        for (named, found) in found {
            crate::transitions::rekey_uri(&id, named, &found.uri);
        }
    }
}

/// `replace`, in one playlist's songs. (A row deleted since it was looked for stays so.)
fn put_in_place(list: &mut Vec<Track>, found: &[&(String, Track)]) {
    for (named, found) in found {
        let there = list.iter().any(|t| t.uri == found.uri);
        if there {
            list.retain(|t| t.uri != *named);
        } else if let Some(t) = list.iter_mut().find(|t| t.uri == *named) {
            *t = Track { added_at: t.added_at, from: None, ..found.clone() };
        }
    }
}

/// What the queue has found and not put in place yet: written together, every
/// `TOGETHER` songs or `SETTLE`, and when there is nothing more to look up. (One
/// written at a time, a library of 20,000 had every file of it written 20,000 times.
/// Closed in between, at most that minute's songs are looked up again.)
#[derive(Default)]
struct Batch {
    answers: Vec<(String, Answer)>,
    named: Vec<(String, Track)>,
    since: Option<Instant>,
}

const TOGETHER: usize = 40;
const SETTLE: Duration = Duration::from_secs(60);

impl Batch {
    fn put(&mut self, song: &ImpSong, answer: Answer, at: Instant) {
        if let Answer::Found(t) = &answer {
            self.named.push((named_uri(&song.artist, &song.name), t.clone()));
        }
        self.answers.push((key(&song.artist, &song.name), answer));
        self.since.get_or_insert(at);
    }

    fn due(&self, at: Instant) -> bool {
        self.answers.len() >= TOGETHER || self.since.is_some_and(|since| at.duration_since(since) >= SETTLE)
    }

    fn settle(&mut self) {
        let Batch { answers, named, .. } = std::mem::take(self);
        remember(&answers, crate::now_secs());
        replace(&named);
    }
}

/// Starts the background queue (once).
pub fn start() {
    if cfg!(test) {
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        crate::pool::spawn(|| {
            static CATALOG_LAST: Mutex<Option<Instant>> = Mutex::new(None);
            static YOUTUBE_LAST: Mutex<Option<Instant>> = Mutex::new(None);
            let paced = |last: &Mutex<Option<Instant>>, gap: Duration| {
                let mut last = crate::lock(last);
                if let Some(wait) = last.map(|at| gap.saturating_sub(at.elapsed())) {
                    std::thread::sleep(wait);
                }
                *last = Some(Instant::now());
            };
            let catalog = |artist: &str, title: &str| {
                paced(&CATALOG_LAST, CATALOG_GAP);
                crate::catalog::find_answered(artist, title)
            };
            // YouTube is asked only where the listener chose that (Background Trickle: a
            // song plays by its name without), while it isn't holding noobify back, never
            // more than once in `YOUTUBE_GAP`, and as one of the hour's few for what goes
            // on by itself (see `playfirst`): what is playing comes first.
            let youtube = |words: &str| {
                let held = || crate::playfirst::mode() != crate::playfirst::Mode::Trickle || crate::limits::YOUTUBE_MEDIA.limited() || !crate::net::up() || crate::net::sealed();
                if held() {
                    return None;
                }
                paced(&YOUTUBE_LAST, YOUTUBE_GAP);
                // (Looked at again after the wait: YouTube may have said "enough" meanwhile.)
                if held() {
                    return None;
                }
                crate::playfirst::take(crate::playfirst::Lane::Trickle, words).then(|| crate::youtube::search_songs_only(words))
            };
            let look = Lookups { catalog: &catalog, youtube: &youtube };
            let mut batch = Batch::default();
            loop {
                let idle = {
                    let q = crate::lock(&QUEUE);
                    q.rescan || q.songs.is_empty()
                };
                if idle || batch.due(Instant::now()) || crate::playfirst::mode() == crate::playfirst::Mode::Strict {
                    batch.settle();
                }
                let next = {
                    let mut q = crate::lock(&QUEUE);
                    if q.rescan {
                        q.rescan = false;
                        drop(q);
                        let songs = unmatched();
                        q = crate::lock(&QUEUE);
                        q.songs = songs.into();
                    }
                    // (Strict Play-Only: nothing is looked up until that changes, which wakes this.)
                    if crate::playfirst::mode() == crate::playfirst::Mode::Strict {
                        drop(READY.wait_timeout(q, Duration::from_secs(600)));
                        continue;
                    }
                    match q.songs.pop_front() {
                        Some(song) if crate::net::up() => Some(song),
                        Some(song) => {
                            q.songs.push_front(song);
                            let _ = READY.wait_timeout(q, Duration::from_secs(60));
                            None
                        }
                        None => {
                            let _ = READY.wait_timeout(q, Duration::from_secs(600));
                            None
                        }
                    }
                };
                let Some(song) = next else { continue };
                let answer = look_up(&song, &look, crate::now_secs());
                if let Answer::Found(t) = &answer {
                    crate::trace(&format!("resolve: {} - {} is {}", song.artist, song.name, t.uri));
                }
                // (Not found: kept as it is; asked again at the next start or import.)
                batch.put(&song, answer, Instant::now());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn song(artist: &str, name: &str, dur_ms: u32) -> ImpSong {
        ImpSong { name: name.into(), artist: artist.into(), dur_ms, ..Default::default() }
    }

    fn found(uri: &str, artists: &str, name: &str, ms: u32) -> Track {
        Track { uri: uri.into(), artists: artists.into(), name: name.into(), duration_ms: ms, ..Default::default() }
    }

    /// Each test its own songs: the cache is one file for the whole run.
    fn unique(name: &str) -> String {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        format!("{name} {}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + std::process::id() as u64 * 1000)
    }

    #[test]
    fn a_named_uri_is_the_same_song_whatever_its_case_and_nothing_else() {
        assert_eq!(named_uri("Daft Punk", "One More Time"), named_uri(" daft punk", "ONE MORE TIME "));
        assert_ne!(named_uri("Daft Punk", "One More Time"), named_uri("Daft Punk", "Aerodynamic"));
        let uri = named_uri("A", "B");
        assert!(is_named(&uri) && uri.len() == "named:".len() + 16);
        assert!(!is_named("named:xyz") && !is_named("deezer:1") && !is_named("named:0123456789abcdefg"));
        // (Lowercase alone, as it is written: one song is one bank key.)
        assert!(is_named("named:0123456789abcdef") && !is_named("named:0123456789ABCDEF"));
        assert_eq!(key("Daft Punk", "One More Time"), "daft punk\none more time");
    }

    #[test]
    fn a_match_needs_its_title_artist_and_length_and_no_other_take() {
        let want = song("Daft Punk", "One More Time", 320_000);
        assert!(fits(&want, &found("youtube:aaaaaaaaaaa", "Daft Punk", "One More Time", 321_500)));
        // (Its length within three seconds: not four.)
        assert!(!fits(&want, &found("youtube:aaaaaaaaaaa", "Daft Punk", "One More Time", 324_100)));
        // (Not known: not held against it.)
        assert!(fits(&song("Daft Punk", "One More Time", 0), &found("youtube:aaaaaaaaaaa", "Daft Punk", "One More Time", 600_000)));
        // Another take, unless the song is one.
        for other in ["One More Time (Live)", "One More Time - Remix", "One More Time (Cover)"] {
            assert!(!fits(&want, &found("youtube:aaaaaaaaaaa", "Daft Punk", other, 320_000)), "{other}");
        }
        assert!(fits(&song("Daft Punk", "One More Time (Live)", 0), &found("youtube:aaaaaaaaaaa", "Daft Punk", "One More Time (Live)", 320_000)));
        // Someone else's song of the same name; the artist said in an upload's title.
        assert!(!fits(&want, &found("youtube:aaaaaaaaaaa", "Someone Else", "One More Time", 320_000)));
        assert!(fits(&want, &found("youtube:aaaaaaaaaaa", "Some Uploader", "Daft Punk - One More Time", 320_000)));
    }

    #[test]
    fn a_song_found_once_is_found_again_without_asking() {
        let name = unique("Cache Hit");
        let want = song("Cache Artist", &name, 200_000);
        let asked = Cell::new(0);
        let record = found("deezer:42", "Cache Artist", &name, 201_000);
        let catalog = |_: &str, _: &str| {
            asked.set(asked.get() + 1);
            Some(Some(record.clone()))
        };
        let youtube = |_: &str| -> Option<Vec<Track>> { panic!("the catalogue had it") };
        let look = Lookups { catalog: &catalog, youtube: &youtube };
        assert!(known(&want).is_none());
        assert_eq!(track_for(&want).uri, named_uri("Cache Artist", &name));
        assert_eq!(resolve_with(&want, &look, 1_000), Answer::Found(record.clone()));
        assert_eq!(resolve_with(&want, &look, 2_000), Answer::Found(record.clone()));
        assert_eq!(asked.get(), 1, "the second time is the cache's");
        // (And imported again, it goes in as what was found, at once.)
        assert_eq!(track_for(&ImpSong { added: 7, ..want.clone() }).uri, "deezer:42");
        assert_eq!(track_for(&ImpSong { added: 7, ..want }).added_at, 7);
    }

    #[test]
    fn youtube_is_asked_only_when_the_catalogue_has_no_fit_and_couldnt_tell_is_not_a_miss() {
        let name = unique("Fallback");
        let want = song("Fallback Artist", &name, 180_000);
        let wrong_length = found("deezer:7", "Fallback Artist", &name, 260_000);
        let catalog = |_: &str, _: &str| Some(Some(wrong_length.clone()));
        let upload = found("youtube:bbbbbbbbbbb", "Fallback Artist", &name, 181_000);
        let remix = found("youtube:ccccccccccc", "Fallback Artist", &format!("{name} (Remix)"), 180_000);
        let youtube = |_: &str| Some(vec![remix.clone(), upload.clone()]);
        assert_eq!(resolve_with(&want, &Lookups { catalog: &catalog, youtube: &youtube }, 1), Answer::Found(upload.clone()));

        // Offline: neither answered, so nothing is remembered.
        let other = song("Fallback Artist", &unique("Unknown"), 0);
        let nothing = |_: &str, _: &str| None;
        let silent = |_: &str| None;
        assert_eq!(resolve_with(&other, &Lookups { catalog: &nothing, youtube: &silent }, 1), Answer::Unknown);
        assert_eq!(cached(&key(&other.artist, &other.name), 1), None);
        // Both answered, neither has it: remembered as not found, for a while.
        let none = |_: &str, _: &str| Some(None);
        let only_remix = |_: &str| Some(vec![remix.clone()]);
        assert_eq!(resolve_with(&other, &Lookups { catalog: &none, youtube: &only_remix }, 1), Answer::NotFound);
        assert_eq!(cached(&key(&other.artist, &other.name), 2), Some(Answer::NotFound));
        assert_eq!(cached(&key(&other.artist, &other.name), 1 + MISS_DAYS * 86_400), None, "asked again after a while");
    }

    #[test]
    fn imported_songs_not_matched_are_kept_and_importing_again_adds_nothing() {
        {
            let list = unique("Road Trip");
            let a = song("Kept Artist", &unique("Song A"), 0);
            let b = song("Kept Artist", &unique("Song B"), 0);
            let imported = || Imported { playlists: vec![ImpList { name: list.clone(), songs: vec![a.clone(), b.clone()], source: "CSV".into() }], ..Default::default() };
            let saved = save(imported()).unwrap();
            assert_eq!((saved.lists, saved.songs, saved.matched), (1, 2, 0));
            let id = own_named(&list).unwrap();
            let rows = crate::youtube::extras(&id);
            assert_eq!(rows.iter().map(|t| t.uri.clone()).collect::<Vec<_>>(), [named_uri(&a.artist, &a.name), named_uri(&b.artist, &b.name)]);
            assert_eq!(rows[0].name, a.name);
            assert!(unmatched().iter().any(|s| s.name == a.name));
            // Again: the same playlist, nothing twice.
            save(imported()).unwrap();
            assert_eq!(own_named(&list), Some(id.clone()));
            assert_eq!(crate::youtube::extras(&id).len(), 2);
            // Found: the row becomes the song, in its place.
            let record = found("deezer:99", "Kept Artist", &a.name, 200_000);
            replace(&[(named_uri(&a.artist, &a.name), record)]);
            let rows = crate::youtube::extras(&id);
            assert_eq!(rows[0].uri, "deezer:99");
            assert_eq!(rows[1].uri, named_uri(&b.artist, &b.name));
            crate::library::delete(&id);
        }
    }

    /// A song, or a whole playlist, deleted while its match waits to be written doesn't
    /// come back with it.
    #[test]
    fn a_song_deleted_meanwhile_does_not_come_back() {
        let [list, gone] = ["Deleted Song", "Deleted List"].map(unique);
        let songs: Vec<ImpSong> = (0..3).map(|i| song("Deleted Artist", &unique(&format!("Deleted {i}")), 0)).collect();
        for name in [&list, &gone] {
            save(Imported { playlists: vec![ImpList { name: name.clone(), songs: songs.clone(), source: "CSV".into() }], ..Default::default() }).unwrap();
        }
        let (id, gone) = (own_named(&list).unwrap(), own_named(&gone).unwrap());
        let mut batch = Batch::default();
        for (i, s) in songs.iter().enumerate() {
            batch.put(s, Answer::Found(found(&format!("deezer:deleted{i}"), &s.artist, &s.name, 200_000)), Instant::now());
        }
        crate::youtube::edit_extras(&id, |list| {
            list.remove(1);
        });
        crate::library::delete(&gone);
        // (Deleted in the very moment between the playlist being found and written, too.)
        let named: Vec<&(String, Track)> = batch.named.iter().collect();
        let mut without = crate::youtube::extras(&id);
        put_in_place(&mut without, &named);
        assert_eq!(without.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["deezer:deleted0", "deezer:deleted2"]);
        let mut empty = Vec::new();
        put_in_place(&mut empty, &named);
        assert!(empty.is_empty());
        batch.settle();
        let rows = |id: &str| crate::youtube::extras(id).into_iter().map(|t| t.uri).collect::<Vec<_>>();
        assert_eq!(rows(&id), ["deezer:deleted0", "deezer:deleted2"]);
        assert!(rows(&gone).is_empty() && !crate::youtube::added_counts().contains_key(&gone));
        crate::library::delete(&id);
    }

    /// What the queue finds waits to be written together; a minute, or forty songs, at
    /// most. Put in place, every song found is in its own row, and known from then on.
    #[test]
    fn songs_found_are_put_in_place_together() {
        let list = unique("Batch List");
        let songs: Vec<ImpSong> = (0..TOGETHER).map(|i| song("Batch Artist", &unique(&format!("Batch {i}")), 0)).collect();
        save(Imported { playlists: vec![ImpList { name: list.clone(), songs: songs.clone(), source: "CSV".into() }], ..Default::default() }).unwrap();
        let id = own_named(&list).unwrap();
        let (mut batch, began) = (Batch::default(), Instant::now());
        for (i, s) in songs.iter().enumerate() {
            assert!(!batch.due(began), "{i}");
            batch.put(s, Answer::Found(found(&format!("deezer:batch{i}"), &s.artist, &s.name, 200_000)), began);
        }
        assert!(batch.due(began));
        assert!(crate::youtube::extras(&id).iter().all(|t| is_named(&t.uri)), "written before it was due");
        batch.settle();
        assert!(!batch.due(began + SETTLE), "nothing waits any more");
        let rows: Vec<String> = crate::youtube::extras(&id).into_iter().map(|t| t.uri).collect();
        assert_eq!(rows, (0..TOGETHER).map(|i| format!("deezer:batch{i}")).collect::<Vec<_>>());
        assert_eq!(known(&songs[3]).map(|t| t.uri).as_deref(), Some("deezer:batch3"));
        // One alone is put in place a minute later.
        batch.put(&songs[0], Answer::NotFound, began);
        assert!(!batch.due(began + Duration::from_secs(59)) && batch.due(began + SETTLE));
        crate::library::delete(&id);
    }
}
