//! The genres of the songs heard in a party, for its recap: Discogs' styles (the fine
//! ones, "Deep House") of the record a song is, or its broad genre ("Electronic") when
//! no style is sure. Found quietly in the background, a song at a time, and kept on
//! this PC (`genres.json`, beside the settings), so the recap only reads them (`of`).
//!
//! - Only songs heard in a party, once 30 seconds of them were heard (`heard`).
//! - Each song is looked up as itself: the releases Discogs has it on, by its artist.
//!   An artist is never one genre: what their releases are filed under, spread and
//!   weighted, stands in for a song only when Discogs has nothing for the song itself,
//!   and is marked as weaker (`Basis::Artist`).
//! - An upload (YouTube, SoundCloud) is named for whoever put it up. It is looked up
//!   by the record it carries when that is known (`Track::uploader`) or its title
//!   says whose it is ("Artist - Song", see `versions::release_of`), or when the
//!   channel is the artist's own ("Artist - Topic", VEVO); otherwise it is left out.
//! - A mix is the songs of its chapters that were heard, from the chapters already
//!   kept here (`youtube::chapters_kept`; never asked for), else a style named in its
//!   title, else nothing.
//! - Nothing is asked of YouTube or SoundCloud and no player check is spent: only
//!   Discogs, at most one question every `GAP`, and only with a turn to spare from
//!   the Dig (see `discogs::spare_turn`): never while a dig draw is under way, nor
//!   right after Discogs asked for a pause.

use crate::api::Track;
use crate::lyrics::norm;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

/// How long (s) a song is heard before its genre is looked for.
pub const ENOUGH: u64 = 30;
/// The least time (ms) between two of the background's questions to Discogs: four a
/// minute at most, whatever else is spare.
pub const GAP: u64 = 15_000;
/// How long (s) before a question that failed (Discogs not answering, a pause asked
/// for) is asked again: an hour, twice that after each further failure, a day at most.
const FAILED_RETRY: u64 = 3600;
const FAILED_RETRY_MOST: u64 = 86_400;
/// How long (s) before a song Discogs had nothing sure for is asked about again.
const NOTHING_RETRY: u64 = 30 * 86_400;
/// A song this long (ms) with no chapters kept is a mix all the same.
pub const MIX_MS: u32 = 20 * 60_000;
/// The share of a song's releases a style (or genre) must be on to be sure.
const SURE: f32 = 0.5;
/// An artist's spread needs this many of their releases, and keeps the styles on at
/// least `SPREAD_SHARE` of them.
const SPREAD_AT_LEAST: usize = 3;
const SPREAD_SHARE: f32 = 0.15;
/// A mix keeps the styles of at least this share of its songs heard that have one.
const MIX_SHARE: f32 = 0.25;

/// What genres were told from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Basis {
    /// The releases the song itself is on: the surest.
    #[default]
    Release,
    /// The songs of a mix's chapters that were heard.
    Mix,
    /// A style named in a mix's title.
    Title,
    /// The spread of the artist's releases, Discogs having nothing for the song: weaker.
    Artist,
}

/// A song's genres: each name with its share (0 to 1) of what it was told from, the
/// largest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Genres {
    /// Discogs' styles ("Deep House").
    pub styles: Vec<(String, f32)>,
    /// Its broad genres ("Electronic"): for a song or a mix, only when no style is sure.
    pub genres: Vec<(String, f32)>,
    pub basis: Basis,
}

impl Genres {
    /// Told from the artist rather than the song: to be said less surely, if at all.
    pub fn weak(&self) -> bool {
        self.basis == Basis::Artist
    }

    /// The names to show: the styles, or the genres when there are none. (What the
    /// tests read a guess by.)
    #[cfg(test)]
    pub fn names(&self) -> Vec<&str> {
        let list = if self.styles.is_empty() { &self.genres } else { &self.styles };
        list.iter().map(|(n, _)| n.as_str()).collect()
    }
}

/// What Discogs said of a song or an artist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Answer {
    Found(Genres),
    /// Nothing there, or nothing sure.
    Nothing,
    /// No answer: asked again later.
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    /// When it was answered (s since 1970).
    at: u64,
    /// How many failures in a row.
    #[serde(default)]
    tries: u32,
    answer: Answer,
}

impl Entry {
    fn due(&self, now: u64) -> bool {
        match self.answer {
            Answer::Found(_) => false,
            Answer::Nothing => now >= self.at + NOTHING_RETRY,
            Answer::Failed => now >= self.at + (FAILED_RETRY << self.tries.saturating_sub(1).min(8)).min(FAILED_RETRY_MOST),
        }
    }
}

fn due(e: Option<&Entry>, now: u64) -> bool {
    e.is_none_or(|e| e.due(now))
}

/// What is kept in `genres.json`.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Cache {
    /// By song (`Want::key`).
    songs: HashMap<String, Entry>,
    /// Spreads, by artist (`Want::artist_key`).
    artists: HashMap<String, Entry>,
    /// The chapters of each mix heard (by its uri), by their place in it.
    mixes: HashMap<String, Vec<usize>>,
}

/// A song to look up: its lead artist and its title.
#[derive(Clone, Debug, PartialEq)]
struct Want {
    artist: String,
    title: String,
}

impl Want {
    fn key(&self) -> String {
        format!("{}\u{1f}{}", norm(&self.artist), norm(&self.title))
    }

    fn artist_key(&self) -> String {
        norm(&self.artist)
    }

    /// The releases this song is on, by this artist.
    fn song_query(&self) -> String {
        format!("database/search?type=release&artist={}&track={}&per_page=25", crate::discogs::encode(&self.artist), crate::discogs::encode(&self.title))
    }

    /// The artist's releases.
    fn artist_query(&self) -> String {
        format!("database/search?type=release&artist={}&per_page=50", crate::discogs::encode(&self.artist))
    }
}

/// Who a song is by and what it is called, as a record, when that is sure; `None` for
/// an upload that says only who put it up (see the module's notes). Nothing is asked.
fn who(t: &Track) -> Option<Want> {
    let r = crate::versions::release_of(t);
    let artist = r.artists.first()?.trim().to_owned();
    let title = r.title.trim().to_owned();
    if norm(&artist).is_empty() || norm(&title).is_empty() {
        return None;
    }
    let upload = (crate::youtube::is_video(&t.uri) || crate::youtube::is_sound(&t.uri)) && t.uploader.is_empty();
    if upload {
        let by = t.artists.trim();
        let channel_says = by.ends_with(" - Topic") || by.to_lowercase().ends_with("vevo");
        let title_says = norm(&t.name).contains(&norm(&artist));
        if !channel_says && !title_says {
            return None;
        }
    }
    Some(Want { artist, title })
}

/// A chapter of a mix as a song of its own: its title is all there is ("Artist - Song").
fn chapter_song(title: &str) -> Track {
    Track { uri: "youtube:chapter".into(), name: title.to_owned(), ..Default::default() }
}

/// The chapters kept for a song (a mix), when there are at least two.
fn chapters_of(t: &Track) -> Option<Vec<(u32, String)>> {
    if !crate::youtube::is_video(&t.uri) && !crate::youtube::is_sound(&t.uri) {
        return None;
    }
    crate::youtube::chapters_kept(t.uri.trim_start_matches("youtube:")).filter(|list| list.len() >= 2)
}

/// The chapters (by place) heard enough of: the one playing at `position_ms` once 30
/// seconds of it are past, or, the position not known, those whose first 30 seconds
/// fit in the `seconds` heard from the start.
fn chapters_heard(list: &[(u32, String)], seconds: u64, position_ms: Option<u32>) -> Vec<usize> {
    let enough = ENOUGH as u32 * 1000;
    match position_ms {
        Some(at) => {
            let playing = list.iter().rposition(|(start, _)| *start <= at);
            playing.filter(|&i| at >= list[i].0.saturating_add(enough)).into_iter().collect()
        }
        None => (0..list.len()).filter(|&i| (list[i].0 as u64 + enough as u64) <= seconds * 1000).collect(),
    }
}

/// Each name among `field` of these releases, with the share of them it is on, the
/// largest first.
fn shares(hits: &[&Value], field: &str) -> Vec<(String, f32)> {
    let mut count: Vec<(String, usize)> = Vec::new();
    for hit in hits {
        let mut on: Vec<&str> = hit[field].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| !s.trim().is_empty()).collect();
        on.dedup();
        for name in on {
            match count.iter_mut().find(|(n, _)| n == name) {
                Some(c) => c.1 += 1,
                None => count.push((name.to_owned(), 1)),
            }
        }
    }
    let all = hits.len().max(1) as f32;
    let mut out: Vec<(String, f32)> = count.into_iter().map(|(n, c)| (n, c as f32 / all)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Whether two artists' names are the same artist.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && !b.is_empty() && (a == b || crate::catalog::same_artist(&a, &b))
}

/// The releases of a search answer that are by `artist` (one of those Discogs names
/// before the " - " of its title).
fn by_artist<'a>(v: &'a Value, artist: &str) -> Vec<&'a Value> {
    let ours = |hit: &&Value| {
        let title = hit["title"].as_str().unwrap_or_default();
        let Some((names, _)) = title.split_once(" - ") else { return false };
        let mut parts = vec![names.to_owned()];
        for sep in [", ", " & ", " / ", " And ", " and ", " Feat. ", " feat. ", " Featuring "] {
            parts = parts.iter().flat_map(|p| p.split(sep).map(str::to_owned).collect::<Vec<_>>()).collect();
        }
        parts.iter().any(|p| same(&crate::discogs::plain(p), artist))
    };
    v["results"].as_array().into_iter().flatten().filter(ours).collect()
}

/// What the releases a song is on say: the styles on at least half of them (three at
/// most), else the genres that are, else nothing sure.
fn judged(v: &Value, artist: &str) -> Answer {
    let hits = by_artist(v, artist);
    if hits.is_empty() {
        return Answer::Nothing;
    }
    let sure = |field| shares(&hits, field).into_iter().filter(|s| s.1 >= SURE).take(3).collect::<Vec<_>>();
    let styles = sure("style");
    if !styles.is_empty() {
        return Answer::Found(Genres { styles, genres: Vec::new(), basis: Basis::Release });
    }
    let genres = sure("genre");
    if !genres.is_empty() {
        return Answer::Found(Genres { styles: Vec::new(), genres, basis: Basis::Release });
    }
    Answer::Nothing
}

/// An artist's spread: the styles (and genres) of their releases, each weighted by the
/// share of them it is on, five at most. Never one name for the artist: it is what
/// their records are filed under, as a whole, and marked as weaker than a song's own.
fn spread(v: &Value, artist: &str) -> Answer {
    let hits = by_artist(v, artist);
    if hits.len() < SPREAD_AT_LEAST {
        return Answer::Nothing;
    }
    let kept = |field| shares(&hits, field).into_iter().filter(|s| s.1 >= SPREAD_SHARE).take(5).collect::<Vec<_>>();
    let (styles, genres) = (kept("style"), kept("genre"));
    if styles.is_empty() && genres.is_empty() {
        return Answer::Nothing;
    }
    Answer::Found(Genres { styles, genres, basis: Basis::Artist })
}

/// A style (or else a broad genre) of Discogs' named in a mix's title, as a word of
/// its own, the longest found ("Deep House" over "House"). Words that mean other
/// things in a title ("Story", "Theme") are not taken.
fn named_in(title: &str) -> Option<Genres> {
    const NOT: [&str; 10] = ["Story", "Theme", "Score", "Vocal", "Modern", "Contemporary", "Educational", "Instrumental", "Conscious", "Experimental"];
    let low = title.to_lowercase();
    let has = |name: &str| {
        let want = name.to_lowercase();
        low.match_indices(&want).any(|(i, m)| {
            let before = low[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let after = low[i + m.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            before && after
        })
    };
    let styles = crate::discogs::GENRES.iter().flat_map(|g| g.1.iter().copied());
    if let Some(style) = styles.filter(|s| !NOT.contains(s) && has(s)).max_by_key(|s| s.len()) {
        return Some(Genres { styles: vec![(style.to_owned(), 1.0)], genres: Vec::new(), basis: Basis::Title });
    }
    let genre = crate::discogs::GENRES.iter().map(|g| g.0).filter(|g| has(g)).max_by_key(|g| g.len())?;
    Some(Genres { styles: Vec::new(), genres: vec![(genre.to_owned(), 1.0)], basis: Basis::Title })
}

/// A mix's genres from those of its songs heard: the styles at least a quarter of
/// them have (five at most), else their genres the same way.
fn mixed(songs: &[&Genres]) -> Option<Genres> {
    let count = |pick: &dyn Fn(&Genres) -> &Vec<(String, f32)>| {
        let with: Vec<&&Genres> = songs.iter().filter(|g| !pick(g).is_empty()).collect();
        let mut n: Vec<(String, usize)> = Vec::new();
        for g in &with {
            for (name, _) in pick(g) {
                match n.iter_mut().find(|(m, _)| m == name) {
                    Some(c) => c.1 += 1,
                    None => n.push((name.clone(), 1)),
                }
            }
        }
        let all = with.len().max(1) as f32;
        let mut out: Vec<(String, f32)> = n.into_iter().map(|(m, c)| (m, c as f32 / all)).filter(|s| s.1 >= MIX_SHARE).collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.truncate(5);
        out
    };
    let styles = count(&|g| &g.styles);
    let genres = if styles.is_empty() { count(&|g| &g.genres) } else { Vec::new() };
    (!styles.is_empty() || !genres.is_empty()).then_some(Genres { styles, genres, basis: Basis::Mix })
}

/// A song's genres from what is kept (`chapters`: the mix's, as `chapters_of` gives).
fn of_in(c: &Cache, t: &Track, chapters: Option<&[(u32, String)]>) -> Option<Genres> {
    if let Some(list) = chapters {
        let heard = c.mixes.get(&t.uri).map(Vec::as_slice).unwrap_or_default();
        let found: Vec<&Genres> = heard
            .iter()
            .filter_map(|&i| who(&chapter_song(&list.get(i)?.1)))
            .filter_map(|w| match c.songs.get(&w.key()).map(|e| &e.answer) {
                Some(Answer::Found(g)) => Some(g),
                _ => None,
            })
            .collect();
        return mixed(&found).or_else(|| named_in(&t.name));
    }
    if t.duration_ms >= MIX_MS {
        return named_in(&t.name);
    }
    let want = who(t)?;
    match c.songs.get(&want.key()).map(|e| &e.answer) {
        Some(Answer::Found(g)) => Some(g.clone()),
        // Only when Discogs has nothing sure for the song: the artist's spread, weaker.
        Some(Answer::Nothing) => match c.artists.get(&want.artist_key()).map(|e| &e.answer) {
            Some(Answer::Found(g)) => Some(g.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The next question to ask for `want`, when one is due: the song's own, then, only
/// when Discogs had nothing sure for the song, its artist's spread. `true` with the
/// artist's.
fn next_question(c: &Cache, want: &Want, now: u64) -> Option<(bool, String)> {
    if due(c.songs.get(&want.key()), now) {
        return Some((false, want.song_query()));
    }
    let nothing = c.songs.get(&want.key()).is_some_and(|e| e.answer == Answer::Nothing);
    (nothing && due(c.artists.get(&want.artist_key()), now)).then(|| (true, want.artist_query()))
}

/// Keeps Discogs' answer to `next_question` (or that there was none).
fn answered(c: &mut Cache, want: &Want, artist: bool, got: Result<Value, String>, now: u64) {
    let (map, key) = if artist { (&mut c.artists, want.artist_key()) } else { (&mut c.songs, want.key()) };
    let entry = match got {
        Ok(v) => Entry { at: now, tries: 0, answer: if artist { spread(&v, &want.artist) } else { judged(&v, &want.artist) } },
        Err(_) => Entry { at: now, tries: map.get(&key).filter(|e| e.answer == Answer::Failed).map_or(0, |e| e.tries) + 1, answer: Answer::Failed },
    };
    map.insert(key, entry);
}

/// Waits for the background's turn to ask: `GAP` after its last question (`last`, ms)
/// and a turn to spare (`spare`, which takes the turn when it says yes; asked only
/// once the gap is past, so no turn is taken and left unused). `wait` lets a moment pass.
fn pace(last: &mut u64, now: &mut dyn FnMut() -> u64, spare: &mut dyn FnMut() -> bool, wait: &mut dyn FnMut()) {
    loop {
        let at = now();
        if at >= *last + GAP && spare() {
            *last = at;
            return;
        }
        wait();
    }
}

fn file() -> PathBuf {
    crate::config::dir().join("genres.json")
}

/// The cache (with the file it is from: the tests give each run its own), the songs
/// waiting to be looked up, those put in the queue this run, the chapters last read
/// for a mix, and whether the background is at work.
#[derive(Default)]
struct State {
    cache: Option<(PathBuf, Cache)>,
    queue: VecDeque<Want>,
    queued: HashSet<String>,
    chapters: Option<(String, Option<Vec<(u32, String)>>)>,
    /// The last song heard that is no mix, once it has been seen to.
    done: Option<String>,
    working: bool,
}

impl State {
    /// The cache, read now unless it was. One that can't be read starts empty: it only
    /// holds what can be asked again.
    fn cache(&mut self) -> &mut Cache {
        let path = file();
        if self.cache.as_ref().is_none_or(|(at, _)| *at != path) {
            let read = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            self.cache = Some((path, read));
        }
        &mut self.cache.as_mut().expect("read").1
    }

    fn save(&mut self) {
        let path = file();
        let json = serde_json::to_vec(self.cache());
        if let (Ok(json), Some(dir)) = (json, path.parent()) {
            let _ = std::fs::create_dir_all(dir);
            let _ = crate::config::save(&path, json);
        }
    }

    /// The chapters kept for `t`, read once while it is the song heard.
    fn chapters(&mut self, t: &Track) -> Option<Vec<(u32, String)>> {
        if self.chapters.as_ref().is_none_or(|(uri, _)| *uri != t.uri) {
            self.chapters = Some((t.uri.clone(), chapters_of(t)));
        }
        self.chapters.as_ref().and_then(|(_, c)| c.clone())
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(crate::lock(&STATE).get_or_insert_with(State::default))
}

/// A song's genres, from what is kept here: never asks anything, so a recap can call
/// it for every song it shows. `None` while they aren't known (or can't be told).
pub fn of(track: &Track) -> Option<Genres> {
    let chapters = chapters_of(track);
    with(|s| of_in(s.cache(), track, chapters.as_deref()))
}

/// What is kept of an artist's genres: never asks anything, and never puts anything
/// in the queue (the Crates work the listener's taste out from it, see `dig::listened`).
/// `None` while nothing is known of them.
pub fn of_artist(artist: &str) -> Option<Genres> {
    with(|s| artist_in(s.cache(), artist))
}

/// An artist's genres from what is kept: the spread of their releases when Discogs was
/// asked for it, else what their songs looked up so far have between them, each genre
/// and style by its share of those songs.
fn artist_in(c: &Cache, artist: &str) -> Option<Genres> {
    let key = norm(artist);
    if key.is_empty() {
        return None;
    }
    if let Some(Answer::Found(g)) = c.artists.get(&key).map(|e| &e.answer) {
        return Some(g.clone());
    }
    let theirs = format!("{key}\u{1f}");
    let songs: Vec<&Genres> = c
        .songs
        .iter()
        .filter(|(k, _)| k.starts_with(&theirs))
        .filter_map(|(_, e)| match &e.answer {
            Answer::Found(g) => Some(g),
            _ => None,
        })
        .collect();
    if songs.is_empty() {
        return None;
    }
    let share = |pick: &dyn Fn(&Genres) -> &Vec<(String, f32)>| {
        let mut out: Vec<(String, f32)> = Vec::new();
        for g in &songs {
            for (name, part) in pick(g) {
                match out.iter_mut().find(|(n, _)| n == name) {
                    Some(o) => o.1 += part / songs.len() as f32,
                    None => out.push((name.clone(), part / songs.len() as f32)),
                }
            }
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    };
    let (styles, genres) = (share(&|g| &g.styles), share(&|g| &g.genres));
    (!styles.is_empty() || !genres.is_empty()).then_some(Genres { styles, genres, basis: Basis::Artist })
}

/// `track` has been heard in a party for `seconds` so far, and is at `position_ms`
/// when that is known. Once 30 seconds are heard its genres are looked for, in the
/// background and paced (see the module's notes); for a mix, those of each chapter
/// heard. Called again and again as it plays (each second): it asks for each song
/// only once.
pub fn heard(track: &Track, seconds: u64, position_ms: Option<u32>) {
    if seconds < ENOUGH {
        return;
    }
    let (start, grew) = with(|s| {
        // (A song that isn't a mix is done with once it is in the queue.)
        if s.done.as_deref() == Some(track.uri.as_str()) {
            return (false, false);
        }
        let mut grew = false;
        let wants: Vec<Want> = match s.chapters(track) {
            Some(list) => {
                let heard = chapters_heard(&list, seconds, position_ms);
                let mix = s.cache().mixes.entry(track.uri.clone()).or_default();
                let new: Vec<usize> = heard.into_iter().filter(|i| !mix.contains(i)).collect();
                if !new.is_empty() {
                    mix.extend(&new);
                    mix.sort_unstable();
                    s.save();
                    grew = true;
                }
                new.iter().filter_map(|&i| who(&chapter_song(&list[i].1))).collect()
            }
            None if track.duration_ms >= MIX_MS => Vec::new(),
            None => {
                s.done = Some(track.uri.clone());
                who(track).into_iter().collect()
            }
        };
        let now = crate::now_secs();
        for want in wants {
            if s.queued.insert(want.key()) && next_question(s.cache(), &want, now).is_some() {
                s.queue.push_back(want);
            }
        }
        let start = !s.working && !s.queue.is_empty() && !cfg!(test);
        if start {
            s.working = true;
        }
        (start, grew)
    });
    // A chapter heard whose genres were kept already: the mix's may have changed.
    if grew {
        crate::vibe::regenre();
    }
    if start {
        std::thread::spawn(work);
    }
}

/// The background: each song waiting, a question at a time, paced (see `pace`).
fn work() {
    let mut last = 0u64;
    let ms = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    loop {
        let next = with(|s| {
            let next = s.queue.pop_front();
            if next.is_none() {
                s.working = false;
            }
            next
        });
        let Some(want) = next else { return };
        while let Some((artist, path)) = with(|s| next_question(s.cache(), &want, crate::now_secs())) {
            let token = crate::config::load().discogs_token.trim().to_owned();
            pace(&mut last, &mut || ms(), &mut || crate::discogs::spare_turn(!token.is_empty()), &mut || std::thread::sleep(std::time::Duration::from_secs(1)));
            let got = crate::discogs::ask_taken(&path, &token);
            with(|s| {
                answered(s.cache(), &want, artist, got, crate::now_secs());
                s.save();
            });
            // The song playing is told its genres at once, if these were its own.
            crate::vibe::regenre();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is kept of an artist, for the Crates to tell the listener's taste by: the
    /// spread Discogs gave of them, else what their songs looked up so far share.
    /// Nothing of an artist never looked up, of one Discogs had nothing for, nor from
    /// another artist's songs.
    #[test]
    fn an_artists_genres_are_told_from_what_is_kept() {
        let found = |styles: &[(&str, f32)], genres: &[(&str, f32)]| Entry { at: 1, tries: 0, answer: Answer::Found(Genres { styles: styles.iter().map(|(n, s)| (n.to_string(), *s)).collect(), genres: genres.iter().map(|(n, s)| (n.to_string(), *s)).collect(), ..Default::default() }) };
        let mut c = Cache::default();
        let song = |artist: &str, title: &str| Want { artist: artist.into(), title: title.into() }.key();
        c.songs.insert(song("Burna Boy", "Ye"), found(&[("Afrobeats", 1.0)], &[]));
        c.songs.insert(song("Burna Boy", "Anybody"), found(&[("Afrobeats", 0.5), ("Dancehall", 0.5)], &[]));
        c.songs.insert(song("Burna Boy", "Gone"), Entry { at: 1, tries: 0, answer: Answer::Nothing });
        c.songs.insert(song("Burna Boyz", "Other"), found(&[("Techno", 1.0)], &[]));
        c.artists.insert(norm("Tems"), found(&[("Contemporary R&B", 0.6), ("Afrobeats", 0.4)], &[("Funk / Soul", 1.0)]));
        c.artists.insert(norm("Nobody"), Entry { at: 1, tries: 0, answer: Answer::Nothing });
        let burna = artist_in(&c, "burna boy").expect("from their songs");
        assert_eq!(burna.styles, vec![("Afrobeats".to_owned(), 0.75), ("Dancehall".to_owned(), 0.25)]);
        assert!(burna.weak() && burna.genres.is_empty());
        let tems = artist_in(&c, "Tems").expect("their spread");
        assert_eq!(tems.names(), ["Contemporary R&B", "Afrobeats"]);
        assert_eq!(artist_in(&c, "Nobody"), None);
        assert_eq!(artist_in(&c, "Rema"), None);
        assert_eq!(artist_in(&c, ""), None);
    }

    fn record(name: &str, by: &str) -> Track {
        Track { uri: format!("spotify:track:{}", norm(name)), name: name.into(), artists: by.into(), duration_ms: 240_000, ..Default::default() }
    }

    fn upload(id: &str, name: &str, channel: &str, ms: u32) -> Track {
        Track { uri: format!("youtube:{id}"), name: name.into(), artists: channel.into(), duration_ms: ms, ..Default::default() }
    }

    fn hit(title: &str, genres: &[&str], styles: &[&str]) -> String {
        format!(r#"{{"type":"release","id":1,"title":{},"genre":{},"style":{}}}"#, serde_json::to_string(title).unwrap(), serde_json::to_string(genres).unwrap(), serde_json::to_string(styles).unwrap())
    }

    fn answer(hits: &[String]) -> Value {
        serde_json::from_str(&format!(r#"{{"pagination":{{"pages":1}},"results":[{}]}}"#, hits.join(","))).unwrap()
    }

    fn found(a: Answer) -> Genres {
        match a {
            Answer::Found(g) => g,
            other => panic!("expected genres, got {other:?}"),
        }
    }

    #[test]
    fn a_sure_style_comes_first_and_the_broad_genre_only_without_one() {
        // Three of four releases say Deep House: sure. Tech House on one only: not.
        let v = answer(&[
            hit("Kerri Chandler - Rain", &["Electronic"], &["Deep House", "House"]),
            hit("Kerri Chandler - Rain (Remixes)", &["Electronic"], &["Deep House"]),
            hit("Kerri Chandler* - Rain EP", &["Electronic"], &["Deep House", "Tech House"]),
            hit("Kerri Chandler - Best Of", &["Electronic"], &[]),
            // Another artist's release with the same track name doesn't count.
            hit("Someone Else - Rain", &["Rock"], &["Punk", "Punk", "Punk"]),
        ]);
        let g = found(judged(&v, "Kerri Chandler"));
        assert_eq!(g.basis, Basis::Release);
        assert_eq!(g.names(), ["Deep House"]);
        assert!(g.genres.is_empty(), "the broad genre is left out when a style is sure");
        assert!(!g.weak());
        // No style on half of them: the genre they share stands in.
        let v = answer(&[
            hit("Band - Song", &["Rock"], &["Punk"]),
            hit("Band - Song Live", &["Rock"], &["Indie Rock"]),
            hit("Band - Collection", &["Rock", "Pop"], &["Pop Rock"]),
        ]);
        let g = found(judged(&v, "Band"));
        assert!(g.styles.is_empty());
        assert_eq!(g.names(), ["Rock"]);
        // Neither sure: nothing, not a guess.
        let v = answer(&[hit("Band - Song", &["Rock"], &["Punk"]), hit("Band - Song", &["Jazz"], &["Bop"]), hit("Band - Song", &["Pop"], &["Ballad"])]);
        assert_eq!(judged(&v, "Band"), Answer::Nothing);
        // No release by this artist at all: nothing.
        assert_eq!(judged(&answer(&[hit("Other - Song", &["Rock"], &["Punk"])]), "Band"), Answer::Nothing);
    }

    #[test]
    fn an_artists_spread_is_weighted_weaker_and_never_stands_for_a_song_with_its_own() {
        let a = Want { artist: "Four Tet".into(), title: "Lush".into() };
        let b = Want { artist: "Four Tet".into(), title: "Baby".into() };
        let spread_v = answer(&[
            hit("Four Tet - Rounds", &["Electronic"], &["IDM", "Downtempo"]),
            hit("Four Tet - There Is Love In You", &["Electronic"], &["IDM", "House"]),
            hit("Four Tet - Pink", &["Electronic"], &["House", "Techno"]),
            hit("Four Tet - Sixteen Oceans", &["Electronic"], &["Ambient", "IDM"]),
        ]);
        let spread_g = found(spread(&spread_v, "Four Tet"));
        assert!(spread_g.weak() && spread_g.basis == Basis::Artist);
        // A spread of several, each with its weight: never one name for the artist.
        assert!(spread_g.styles.len() > 1, "{spread_g:?}");
        assert_eq!(spread_g.styles[0], ("IDM".to_owned(), 0.75));
        assert!(spread_g.styles.iter().any(|s| s.0 == "House" && (s.1 - 0.5).abs() < 1e-6));
        // Too few releases for a spread: none.
        assert_eq!(spread(&answer(&[hit("Four Tet - Rounds", &["Electronic"], &["IDM"])]), "Four Tet"), Answer::Nothing);

        let mut c = Cache::default();
        // Song a has its own release (House); b has nothing on Discogs.
        answered(&mut c, &a, false, Ok(answer(&[hit("Four Tet - Lush", &["Electronic"], &["House"])])), 100);
        answered(&mut c, &b, false, Ok(answer(&[])), 100);
        // b's next question is the artist's spread; a needs no more.
        assert_eq!(next_question(&c, &a, 200), None);
        assert_eq!(next_question(&c, &b, 200).map(|q| q.0), Some(true));
        answered(&mut c, &b, true, Ok(spread_v.clone()), 200);
        let lush = of_in(&c, &record("Lush", "Four Tet"), None).unwrap();
        assert_eq!((lush.names(), lush.basis), (vec!["House"], Basis::Release), "a song's own release wins over the artist's spread");
        let baby = of_in(&c, &record("Baby", "Four Tet"), None).unwrap();
        assert!(baby.weak(), "only a song with nothing of its own takes the spread, marked weaker");
        assert_eq!(baby, spread_g);
        // A song never looked up gets nothing from its artist: no artist→genre mapping.
        assert!(of_in(&c, &record("Morning Side", "Four Tet"), None).is_none());
    }

    #[test]
    fn an_upload_is_looked_up_only_when_whose_record_it_is_is_sure() {
        // The title names the artist: looked up as theirs, not the channel's.
        let w = who(&upload("aaaaaaaaaaa", "Burial - Archangel (Official Audio)", "Hyperdub", 240_000)).unwrap();
        assert_eq!((w.artist.as_str(), w.title.as_str()), ("Burial", "Archangel"));
        // The artist's own channel.
        assert_eq!(who(&upload("bbbbbbbbbbb", "Archangel", "Burial - Topic", 240_000)).unwrap().artist, "Burial");
        // Only the uploader to go on: left out rather than guessed.
        assert!(who(&upload("ccccccccccc", "Archangel", "best tunes 4 u", 240_000)).is_none());
        // Its record known: that record's artist.
        let known = Track { uploader: "best tunes 4 u".into(), ..upload("ddddddddddd", "Archangel", "Burial", 240_000) };
        assert_eq!(who(&known).unwrap().artist, "Burial");
    }

    #[test]
    fn a_mix_is_the_songs_of_its_chapters_heard_else_a_style_in_its_title() {
        crate::store::test_profile();
        let list: Vec<(u32, String)> = vec![(0, "Burial - Archangel".into()), (240_000, "Four Tet - Lush".into()), (480_000, "Untitled".into()), (600_000, "DJ Koze - Pick Up".into())];
        crate::youtube::keep_chapters("genremix001", &list);
        let mix = upload("genremix001", "Deep House Night Mix", "some channel", 3_600_000);
        assert_eq!(chapters_of(&mix).as_deref(), Some(list.as_slice()), "read from the chapters already kept");
        // Heard from the start for 5 minutes: the first two chapters (30 s into the second).
        assert_eq!(chapters_heard(&list, 300, None), [0, 1]);
        assert_eq!(chapters_heard(&list, 269, None), [0]);
        // At a position: only the chapter playing, once 30 s of it are past.
        assert_eq!(chapters_heard(&list, 999, Some(620_000)), Vec::<usize>::new());
        assert_eq!(chapters_heard(&list, 999, Some(640_000)), [3]);

        let mut c = Cache::default();
        // Nothing of its songs known yet: the style its title names.
        c.mixes.insert(mix.uri.clone(), vec![0, 1, 2]);
        let g = of_in(&c, &mix, Some(&list)).unwrap();
        assert_eq!((g.names(), g.basis), (vec!["Deep House"], Basis::Title));
        // Its heard songs' styles, once known; the untitled chapter is no song.
        for (artist, title, style) in [("Burial", "Archangel", "Dubstep"), ("Four Tet", "Lush", "House"), ("DJ Koze", "Pick Up", "Disco")] {
            let w = Want { artist: artist.into(), title: title.into() };
            answered(&mut c, &w, false, Ok(answer(&[hit(&format!("{artist} - {title}"), &["Electronic"], &[style])])), 100);
        }
        let g = of_in(&c, &mix, Some(&list)).unwrap();
        assert_eq!(g.basis, Basis::Mix);
        assert_eq!(g.names(), ["Dubstep", "House"], "only the chapters heard (not DJ Koze's)");
        // No chapters and no style named: nothing.
        assert!(of_in(&c, &upload("genremix002", "Friday stream", "x", 3_600_000), None).is_none());
        assert_eq!(named_in("Late night jazz session").unwrap().names(), ["Jazz"]);
        assert!(named_in("A love story").is_none(), "words that mean other things aren't styles");
        assert!(named_in("Housework playlist").is_none(), "whole words only");
    }

    #[test]
    fn answers_and_nothing_are_kept_and_failures_asked_again_later() {
        crate::store::test_profile();
        let w = Want { artist: "Kerri Chandler".into(), title: "Rain".into() };
        let none = Want { artist: "Nobody Known".into(), title: "Nothing".into() };
        let failed = Want { artist: "Flaky".into(), title: "Song".into() };
        with(|s| {
            let c = s.cache();
            answered(c, &w, false, Ok(answer(&[hit("Kerri Chandler - Rain", &["Electronic"], &["Deep House"])])), 1_000);
            answered(c, &none, false, Ok(answer(&[])), 1_000);
            answered(c, &none, true, Ok(answer(&[])), 1_000);
            answered(c, &failed, false, Err("Discogs is not answering.".into()), 1_000);
            s.save();
            // Read again from the file, as on the next start.
            s.cache = None;
        });
        assert!(file().exists());
        let read: Cache = serde_json::from_slice(&std::fs::read(file()).unwrap()).unwrap();
        assert_eq!(of_in(&read, &record("Rain", "Kerri Chandler"), None).unwrap().names(), ["Deep House"]);
        assert_eq!(of(&record("Rain", "Kerri Chandler")).unwrap().names(), ["Deep House"], "`of` reads what is kept");
        // Found: never asked again. Nothing: after a month. Failed: after an hour, longer each time.
        assert_eq!(next_question(&read, &w, u64::MAX / 2), None);
        assert!(next_question(&read, &none, 1_000 + NOTHING_RETRY - 1).is_none());
        assert!(next_question(&read, &none, 1_000 + NOTHING_RETRY).is_some());
        assert!(next_question(&read, &failed, 1_000 + FAILED_RETRY - 1).is_none());
        assert!(next_question(&read, &failed, 1_000 + FAILED_RETRY).is_some());
        let mut again = read;
        answered(&mut again, &failed, false, Err("again".into()), 5_000);
        assert!(next_question(&again, &failed, 5_000 + FAILED_RETRY).is_none());
        assert!(next_question(&again, &failed, 5_000 + 2 * FAILED_RETRY).is_some());
    }

    #[test]
    fn questions_are_paced_and_wait_for_the_digs_turns() {
        use std::cell::Cell;
        let clock = Cell::new(0u64);
        // The dig is drawing from 20 s to 80 s in: nothing is spare then.
        let digging = |at: u64| (20_000..80_000).contains(&at);
        let asked: std::cell::RefCell<Vec<u64>> = Default::default();
        let mut last = 0u64;
        for _ in 0..6 {
            pace(&mut last, &mut || clock.get(), &mut || !digging(clock.get()), &mut || clock.set(clock.get() + 1_000));
            asked.borrow_mut().push(clock.get());
        }
        let asked = asked.into_inner();
        assert!(asked.windows(2).all(|w| w[1] - w[0] >= GAP), "{asked:?}");
        assert!(asked.iter().all(|at| !digging(*at)), "none while the dig draws: {asked:?}");
        assert_eq!(asked, [15_000, 80_000, 95_000, 110_000, 125_000, 140_000]);
        // At most four a minute.
        assert!(asked.iter().filter(|at| (80_000..140_000).contains(*at)).count() <= 4);
    }

    #[test]
    fn heard_waits_for_thirty_seconds_and_asks_each_song_once() {
        crate::store::test_profile();
        let t = record("Pick Up", "DJ Koze");
        let key = who(&t).unwrap().key();
        heard(&t, 29, None);
        assert!(with(|s| !s.queued.contains(&key)));
        for secs in 30..40 {
            heard(&t, secs, None);
        }
        with(|s| {
            assert!(s.queued.contains(&key));
            assert_eq!(s.queue.iter().filter(|w| w.key() == key).count(), 1);
            // (The tests never start the background: nothing is asked of anyone.)
            assert!(!s.working);
        });
    }

    #[test]
    fn nothing_here_asks_youtube_or_spends_a_check() {
        // Everything it asks goes through `discogs`; of YouTube it reads only what is kept.
        let source = include_str!("genres.rs");
        let code = &source[..source.find("mod tests {").unwrap()];
        for (i, _) in code.match_indices("crate::youtube::") {
            let call: String = code[i + "crate::youtube::".len()..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            assert!(["is_video", "is_sound", "chapters_kept"].contains(&call.as_str()), "genres calls youtube::{call}");
        }
        for never in ["crate::limits", "crate::http", "ureq", "crate::video", "crate::steady", "crate::catalog::find", "crate::versions::canonical", "crate::youtube::chapters("] {
            assert!(!code.contains(never), "genres uses {never}");
        }
        let asks: Vec<&str> = code.match_indices("crate::discogs::").map(|(i, _)| &code[i..]).collect();
        assert!(asks.iter().all(|a| ["crate::discogs::encode", "crate::discogs::plain", "crate::discogs::GENRES", "crate::discogs::spare_turn", "crate::discogs::ask_taken"].iter().any(|ok| a.starts_with(ok))));
        // Every question for an upload and a mix's chapters is a Discogs search.
        let w = who(&upload("aaaaaaaaaaa", "Burial - Archangel", "Hyperdub", 240_000)).unwrap();
        let c = Cache::default();
        let (_, q) = next_question(&c, &w, 0).unwrap();
        assert!(q.starts_with("database/search?type=release&artist=Burial&track=Archangel"), "{q}");
        // `chapters_kept` reads only: a video with none kept stays without, and no file appears.
        assert!(crate::youtube::chapters_kept("genrenone01").is_none());
        assert!(crate::youtube::chapters_kept("genrenone01").is_none());
    }
}
