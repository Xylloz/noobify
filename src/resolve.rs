//! Songs that come in known only by their names (from Apple Music's library, a CSV
//! another service exported, an `.m3u` of files not on this PC, a shared list naming
//! a song with no link), and how each becomes one noobify can play.
//!
//! Whatever brought them in, they arrive as an `Imported`, and `save` puts them in
//! the listener's own playlists (`own:<ms>`, see `library`) at once, the same with
//! Spotify or without. A song not matched yet is kept in its place as a `named:` row,
//! never left out: it plays as a record does, matched on YouTube by its artist and
//! title when it is played (see `youtube::source_for`), and a gentle background queue
//! (`start`) looks it up meanwhile, one song at a time: (1) what was found for the same
//! artist and title before, here (`resolved.json`: importing again is instant and
//! changes nothing), (2) the open catalogue (`catalog::find`, a `deezer:` record),
//! (3) a YouTube search, its length within three seconds and never another take (a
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
    let mut h = 0xcbf29ce484222325u64;
    text.bytes().for_each(|b| h = (h ^ b as u64).wrapping_mul(0x100000001b3));
    h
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

fn remember(k: &str, answer: &Answer, now: u64) {
    match answer {
        Answer::Found(t) => drop(CACHE.edit(|c| {
            c.missed.remove(k);
            c.found.insert(k.to_owned(), Track { added_at: 0, from: None, ..t.clone() });
        })),
        Answer::NotFound => drop(CACHE.edit(|c| c.missed.insert(k.to_owned(), now))),
        Answer::Unknown => {}
    }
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

/// Looks one song up (see the top of this file), with `look`.
pub fn resolve_with(song: &ImpSong, look: &Lookups, now: u64) -> Answer {
    let k = key(&song.artist, &song.name);
    if let Some(answer) = cached(&k, now) {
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
            let answer = Answer::Found(t.clone());
            remember(&k, &answer, now);
            return answer;
        }
    }
    let answer = match (look.youtube)(&format!("{} {}", song.artist, song.name)) {
        Some(found) if !found.is_empty() => match found.iter().find(|t| fits(song, t)) {
            Some(t) => Answer::Found(t.clone()),
            // (Not found only once the catalogue answered too.)
            None if catalog.is_some() => Answer::NotFound,
            None => Answer::Unknown,
        },
        _ => Answer::Unknown,
    };
    remember(&k, &answer, now);
    answer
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
            said.push_str(". Songs not matched yet play from YouTube by name, and are looked up in the background");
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
    let mut saved = Saved::default();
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
    for id in crate::youtube::added_counts().into_keys() {
        for t in crate::youtube::extras(&id) {
            if is_named(&t.uri) && seen.insert(t.uri.clone()) {
                out.push(song_of(&t));
            }
        }
    }
    out
}

/// Puts what was found for a `named:` row in its place, in every playlist it is in
/// (keeping when it was put there); where that song is in the list already, the row
/// just goes.
pub fn replace(named: &str, found: &Track) {
    for id in crate::youtube::added_counts().into_keys() {
        if !crate::youtube::extras(&id).iter().any(|t| t.uri == named) {
            continue;
        }
        crate::youtube::edit_extras(&id, |list| {
            let there = list.iter().any(|t| t.uri == found.uri);
            if there {
                list.retain(|t| t.uri != named);
            } else if let Some(t) = list.iter_mut().find(|t| t.uri == named) {
                *t = Track { added_at: t.added_at, from: None, ..found.clone() };
            }
        });
        // (Its seams in the list's mix go with it: see `transitions`.)
        crate::transitions::rekey_uri(&id, named, &found.uri);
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
            // YouTube is asked only while it isn't holding noobify back, and never more
            // than once in `YOUTUBE_GAP`: what is playing comes first.
            let youtube = |words: &str| {
                let held = || crate::limits::YOUTUBE.limited() || !crate::net::up() || crate::net::sealed();
                if held() {
                    return None;
                }
                paced(&YOUTUBE_LAST, YOUTUBE_GAP);
                // (Looked at again after the wait: YouTube may have said "enough" meanwhile.)
                if held() {
                    return None;
                }
                Some(crate::youtube::search_songs(words))
            };
            let look = Lookups { catalog: &catalog, youtube: &youtube };
            loop {
                let next = {
                    let mut q = crate::lock(&QUEUE);
                    if q.rescan {
                        q.rescan = false;
                        drop(q);
                        let songs = unmatched();
                        q = crate::lock(&QUEUE);
                        q.songs = songs.into();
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
                let named = named_uri(&song.artist, &song.name);
                match resolve_with(&song, &look, crate::now_secs()) {
                    Answer::Found(t) => {
                        crate::trace(&format!("resolve: {} - {} is {}", song.artist, song.name, t.uri));
                        replace(&named, &t);
                    }
                    // (Kept as it is; asked again at the next start or import.)
                    Answer::NotFound | Answer::Unknown => {}
                }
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
            replace(&named_uri(&a.artist, &a.name), &record);
            let rows = crate::youtube::extras(&id);
            assert_eq!(rows[0].uri, "deezer:99");
            assert_eq!(rows[1].uri, named_uri(&b.artist, &b.name));
            crate::library::delete(&id);
        }
    }
}
