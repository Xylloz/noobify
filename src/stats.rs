//! Listening stats: a log of what was played and for how long, and the page that
//! adds it up. Kept on this computer only.

use crate::api::Track;
use crate::views::{chip, cover, font_in, text_in};
use crate::{App, Kind, Nav, config, theme};
use eframe::egui::{self, Align, Align2, CursorIcon, FontId, Label, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;

/// One listen: when it began (seconds since 1970) and how long it was heard for.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Play {
    pub at: u64,
    pub ms: u32,
    pub uri: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    pub art: Option<String>,
    /// The song's own length, so it can be played again from here.
    pub dur: u32,
    /// Where the line came from when not from noobify itself: "spotify-export" (Spotify's
    /// data export), "spotify-recent" (the account's recently played), "apple-library"
    /// (a song's last play in Apple Music's library) or "apple-privacy" (Apple's privacy
    /// export).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// The whole credit when the song gave its artists as one line, not one by one (an
    /// upload, a file on this PC, SoundCloud): "Tyler, The Creator" or "A, B", which
    /// `load` reads against the artists this log knows (see `leads`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub credit: String,
}

impl Play {
    pub(crate) fn track(&self) -> Track {
        Track { uri: self.uri.clone(), name: self.name.clone(), artists: self.artist.clone(), album: self.album.clone(), art: self.art.clone(), art_big: self.art.clone(), duration_ms: self.dur, ..Default::default() }
    }

    /// What makes two listens the same song, wherever each was played from.
    fn song(&self) -> String {
        format!("{}\n{}", self.name.to_lowercase(), self.artist.to_lowercase())
    }

    /// The recording's length: its own, or what was heard of it when that is not known.
    fn span(&self) -> u32 {
        if self.dur > 0 { self.dur } else { self.ms }
    }

    /// A mix, a set or a whole album in one video, rather than a song.
    fn long(&self) -> bool {
        self.span() >= LONG_MS
    }

    /// What this listen counts for in a ranking: one for a song heard through, less
    /// for part of it. A longer recording counts for more, up to three for anything
    /// from twelve minutes, so an hour-long mix played once does not outrank a song
    /// played ten times, nor count for nothing next to it.
    pub(crate) fn weight(&self) -> f32 {
        let heard = if self.dur > 0 { self.ms as f32 / self.dur as f32 } else { self.ms as f32 / 90_000.0 };
        heard.min(1.0) * (self.span() as f32 / 240_000.0).clamp(1.0, 3.0)
    }

    /// Where it was played from, as `SOURCES` names them: a file of this PC's and a
    /// record from the catalogue (the open one's, or Discogs') are their own, not
    /// Spotify's, which is a song of Spotify's and one read from its history. None for
    /// a listen that says neither (one read from Apple Music's history, a song known
    /// only by its name): it is nobody's, and never Spotify's for want of a better guess.
    fn source(&self) -> Option<usize> {
        if self.uri.starts_with("youtube:") {
            Some(1)
        } else if self.uri.starts_with("soundcloud:") {
            Some(2)
        } else if crate::local::is_local(&self.uri) {
            Some(3)
        } else if crate::youtube::is_record(&self.uri) {
            Some(4)
        } else if self.uri.starts_with("spotify:") || self.from.starts_with("spotify-") {
            Some(0)
        } else {
            None
        }
    }
}

/// Where a listen was played from (see `Play::source`), as "Played from" names each.
const SOURCES: [&str; 5] = ["Spotify", "YouTube", "SoundCloud", "Local", "Catalogue"];

/// Whether "Played from" has a row for source `i`: YouTube and SoundCloud always, the
/// others once anything was ever played from them (`ever`).
fn source_shown(i: usize, ever: &[bool; SOURCES.len()]) -> bool {
    matches!(i, 1 | 2) || ever[i]
}

fn file() -> std::path::PathBuf {
    // (A test run of its own keeps its plays apart from every other's: see
    // `limits::Tag::run`. One without plays the shared log, as before.)
    #[cfg(test)]
    if crate::limits::tag().run != 0 {
        return config::dir().join(format!("plays-{}.jsonl", crate::limits::tag().run));
    }
    config::dir().join("plays.jsonl")
}

/// Where this run's plays are logged (see `file`), for the tests.
#[cfg(test)]
pub(crate) fn file_for_tests() -> std::path::PathBuf {
    // (Asked for to write the log some other way: what was read of it is let go of.)
    changed();
    file()
}

/// Notes that the log was written here, so it is read again (see `Stamp`).
fn changed() {
    *crate::lock(&WRITES).get_or_insert_default().entry(file()).or_default() += 1;
}

/// How many times each log was written here since noobify started (see `Stamp`): the
/// one log, but in the tests, whose runs each have their own (see `file`).
static WRITES: std::sync::Mutex<Option<HashMap<std::path::PathBuf, u64>>> = std::sync::Mutex::new(None);

/// The artist a listen is logged under: the first credited. A song that gives its
/// artists as one line is cut at its first "," or "&", unless what follows starts
/// with "The": "Tyler, The Creator" and "Bob Marley & The Wailers" are one artist each.
/// (A name like "Earth, Wind & Fire" is still cut here; `load` mends it from the log.)
pub(crate) fn first_artist(t: &Track) -> String {
    t.credits.first().map(|c| c.0.clone()).unwrap_or_else(|| lead(&t.artists))
}

/// The lead artist of a credit written as one line (see `first_artist`).
fn lead(credit: &str) -> String {
    for (at, sep) in credit.match_indices([',', '&']) {
        let rest = credit[at + sep.len()..].trim_start();
        if !rest.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("the ")) {
            return credit[..at].trim().to_owned();
        }
    }
    credit.trim().to_owned()
}

/// Whether a listen's artist came from the song's own list of artists (a Spotify or
/// catalogue record), so is one artist's whole name.
fn credited_alone(p: &Play) -> bool {
    p.uri.starts_with("spotify:") || p.from == "spotify-export" || crate::youtube::is_record(&p.uri)
}

/// Mends the artist of listens whose song gave its artists as one line, from the
/// artists the log knows whole (`credited_alone`): a credit is read as the longest
/// known artist it starts with, so "Tyler, The Creator" and "Earth, Wind & Fire" are
/// themselves once any of their records was played. Lines logged before the credit
/// was kept say only the cut name ("Tyler"): one is taken for the longer known artist
/// it starts (then "," or "&") only when that artist's record of the same song was
/// played too, so an artist really called "Tyler" stays Tyler.
fn leads(plays: &mut [Play]) {
    let mut known: HashMap<String, String> = HashMap::new();
    let mut songs: HashMap<String, HashSet<String>> = HashMap::new();
    for p in plays.iter().filter(|p| credited_alone(p) && !p.artist.is_empty()) {
        known.entry(p.artist.to_lowercase()).or_insert_with(|| p.artist.clone());
        songs.entry(p.name.to_lowercase()).or_default().insert(p.artist.to_lowercase());
    }
    if known.is_empty() {
        return;
    }
    for p in plays.iter_mut().filter(|p| !credited_alone(p)) {
        if !p.credit.is_empty() {
            if let Some(name) = crate::catalog::credited(&p.credit).iter().find_map(|r| known.get(&r.to_lowercase())) {
                p.artist = name.clone();
            }
            continue;
        }
        let cut = p.artist.to_lowercase();
        if cut.is_empty() || known.contains_key(&cut) {
            continue;
        }
        let whole = songs.get(&p.name.to_lowercase()).and_then(|by| {
            by.iter().find(|k| k.strip_prefix(cut.as_str()).is_some_and(|rest| rest.trim_start().starts_with([',', '&'])))
        });
        if let Some(name) = whole.and_then(|k| known.get(k)) {
            p.artist = name.clone();
        }
    }
}

/// Adds one listen to the log: a line of its own, so nothing already there is rewritten.
pub fn note(t: &Track, began: u64, ms: u32) {
    // A video's "album" is a guess unless the song was found in a catalogue.
    let known = !crate::youtube::is_track(&t.uri) || crate::youtube::is_record(&t.uri);
    let artist = first_artist(t);
    let credit = if t.credits.is_empty() && artist != t.artists.trim() { t.artists.trim().to_owned() } else { String::new() };
    let play = Play { at: began, ms, uri: t.uri.clone(), name: t.name.clone(), artist, album: if known { t.album.clone() } else { String::new() }, art: t.art.clone(), dur: t.duration_ms, from: String::new(), credit };
    let Ok(line) = serde_json::to_string(&play) else { return };
    let _ = std::fs::create_dir_all(config::dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file()) {
        let _ = writeln!(f, "{line}");
    }
    changed();
}

/// The log, oldest first: a copy of `shared`.
pub fn load() -> Vec<Play> {
    (*shared()).clone()
}

/// Which log is read and how it stands: its length, when it last changed, and how many
/// times noobify wrote it (`WRITES`: a file's time of change moves in steps of up to
/// 16 ms on Windows, so a write in the same step at the same length would not show
/// otherwise). The log read is kept until any of them changes.
type Stamp = (std::path::PathBuf, u64, Option<std::time::SystemTime>, u64);

fn stamp() -> Stamp {
    let path = file();
    let writes = crate::lock(&WRITES).as_ref().and_then(|w| w.get(&path).copied()).unwrap_or(0);
    let meta = std::fs::metadata(&path).ok();
    (path, meta.as_ref().map_or(0, |m| m.len()), meta.and_then(|m| m.modified().ok()), writes)
}

/// The log as last read, and the taste worked out from it (see `taste_seed`), by
/// where the log is (one but in the tests, whose runs each have their own: see `file`).
type Read = (Stamp, std::sync::Arc<Vec<Play>>, Option<std::sync::Arc<Vec<(String, f32)>>>);
static READ: std::sync::Mutex<Option<HashMap<std::path::PathBuf, Read>>> = std::sync::Mutex::new(None);

/// Works on what `READ` holds of this run's log: of the log as read into `plays`,
/// when given, else as last read.
fn held(plays: Option<&std::sync::Arc<Vec<Play>>>, f: impl FnOnce(&mut Read)) {
    let mut read = crate::lock(&READ);
    if let Some(r) = read.as_mut().and_then(|all| all.get_mut(&file())).filter(|r| plays.is_none_or(|p| std::sync::Arc::ptr_eq(&r.1, p))) {
        f(r);
    }
}

/// The log, oldest first, read once and again only once it changed (by its length or
/// when it was last written): years of an imported export are a few hundred thousand
/// lines, too many to read again on every call.
pub fn shared() -> std::sync::Arc<Vec<Play>> {
    let now = stamp();
    let mut kept = None;
    held(None, |r| kept = (r.0 == now).then(|| r.1.clone()));
    if let Some(plays) = kept {
        return plays;
    }
    let mut plays: Vec<Play> = std::fs::read_to_string(&now.0).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    plays.sort_by_key(|p| p.at);
    plays.iter_mut().for_each(tidy);
    leads(&mut plays);
    let plays = std::sync::Arc::new(plays);
    let mut read = crate::lock(&READ);
    let all = read.get_or_insert_default();
    // (Only the tests read more than one log; theirs are let go of.)
    if all.len() >= 8 {
        all.clear();
    }
    all.insert(now.0.clone(), (now, plays.clone(), None));
    plays
}

/// The artists listened to most over the whole log, the most first, each with its say
/// (1 for the most, by the square root of how much each was heard: see `Play::weight`).
/// An artist counts once heard twice or more, for five minutes in all. Worked out once
/// for each read of the log (see `shared`), so years of imported history give Dig and
/// the radios a taste to go by without being added up again each time.
pub fn taste_seed(limit: usize) -> Vec<(String, f32)> {
    let plays = shared();
    let mut seed = None;
    held(Some(&plays), |r| seed = r.2.clone());
    let seed = seed.unwrap_or_else(|| {
        let seed = std::sync::Arc::new(seed_of(&plays));
        held(Some(&plays), |r| r.2 = Some(seed.clone()));
        seed
    });
    seed.iter().take(limit).cloned().collect()
}

/// `taste_seed` for these plays, all of them.
fn seed_of(plays: &[Play]) -> Vec<(String, f32)> {
    // By the artist's name in lower case: (name as written, times, ms, weight).
    let mut sums: HashMap<String, (String, u32, u64, f32)> = HashMap::new();
    for p in plays.iter().filter(|p| p.ms >= IMPORT_MIN_MS && p.artist.trim().len() > 2) {
        let e = sums.entry(p.artist.to_lowercase()).or_insert_with(|| (p.artist.clone(), 0, 0, 0.0));
        (e.1, e.2, e.3) = (e.1 + 1, e.2 + p.ms as u64, e.3 + p.weight());
    }
    let mut all: Vec<(String, f32)> = sums.into_values().filter(|(_, times, ms, _)| *times >= 2 && *ms >= 300_000).map(|(name, _, _, w)| (name, w)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let most = all.first().map_or(1.0, |e| e.1).max(f32::EPSILON);
    all.into_iter().map(|(name, w)| (name, (w / most).sqrt())).collect()
}

/// How far back Home's "On repeat" looks: the last four weeks, six months, or all of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Window {
    Weeks4,
    #[default]
    Months6,
    All,
}

impl Window {
    pub const ALL: [Window; 3] = [Window::Weeks4, Window::Months6, Window::All];

    /// What its pill says.
    pub fn label(self) -> &'static str {
        match self {
            Window::Weeks4 => "4 Weeks",
            Window::Months6 => "6 Months",
            Window::All => "All Time",
        }
    }

    /// Spotify's name for the same stretch (`Api::top_tracks_in`).
    pub fn spotify_range(self) -> &'static str {
        match self {
            Window::Weeks4 => "short_term",
            Window::Months6 => "medium_term",
            Window::All => "long_term",
        }
    }

    /// The first second it takes in, for a clock at `now`.
    fn since(self, now: u64) -> u64 {
        match self {
            Window::Weeks4 => now.saturating_sub(28 * 86_400),
            Window::Months6 => now.saturating_sub(180 * 86_400),
            Window::All => 0,
        }
    }
}

/// The listens a ranking counts: those heard 30 s or more, by an artist with a name.
fn counted(p: &Play) -> bool {
    p.ms >= IMPORT_MIN_MS && p.artist.trim().len() > 2
}

/// The songs played most within `w` of `now`, the most first (ties by name), each with
/// what its listens count for (`Play::weight`). One song played from YouTube and from
/// Spotify is one song (`Play::song`), shown as its latest listen has it. A line Apple's
/// library gave counts its last play only.
pub fn top_tracks_in(plays: &[Play], now: u64, w: Window, limit: usize) -> Vec<(Track, f32)> {
    let since = w.since(now);
    // By the song: (its latest listen, the weight so far).
    let mut sums: HashMap<String, (&Play, f32)> = HashMap::new();
    for p in plays.iter().filter(|p| p.at >= since && counted(p)) {
        let e = sums.entry(p.song()).or_insert((p, 0.0));
        if p.at >= e.0.at {
            e.0 = p;
        }
        e.1 += p.weight();
    }
    let mut all: Vec<(&Play, f32)> = sums.into_values().collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.song().cmp(&b.0.song())));
    all.into_iter().take(limit).map(|(p, w)| (p.track(), w)).collect()
}

/// When each song was last played, by uri and by its name and artist (so a song played
/// from YouTube counts for the same song on Spotify): read from the log once, and again
/// only once the log has grown.
pub fn last_played() -> std::sync::Arc<std::collections::HashMap<String, u64>> {
    use std::sync::{Arc, Mutex};
    static READ: Mutex<Option<(u64, Arc<std::collections::HashMap<String, u64>>)>> = Mutex::new(None);
    let size = std::fs::metadata(file()).map(|m| m.len()).unwrap_or(0);
    let mut read = crate::lock(&READ);
    if let Some((_, last)) = read.as_ref().filter(|(was, _)| *was == size) {
        return last.clone();
    }
    let mut last = std::collections::HashMap::new();
    for play in shared().iter() {
        let at = play.at;
        for key in [play.uri.clone(), play.song()] {
            let known = last.entry(key).or_insert(at);
            *known = (*known).max(at);
        }
    }
    let last = Arc::new(last);
    *read = Some((size, last.clone()));
    last
}

/// When `t` was last played, from `last_played`.
pub fn played_at(last: &std::collections::HashMap<String, u64>, t: &Track) -> Option<u64> {
    let song = Play { name: t.name.clone(), artist: first_artist(t), ..Default::default() }.song();
    last.get(&t.uri).or_else(|| last.get(&song)).copied()
}

/// A time written out in UTC, "2023-05-01T12:34:56Z" or "2023-05-01 12:34", in unix
/// seconds: `None` when it isn't one (it needs the minutes at least).
pub(crate) fn unix_of(stamp: &str) -> Option<u64> {
    let n: Vec<i64> = stamp.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    if n.len() < 5 {
        return None;
    }
    let at = from_civil(n[0], n[1] as u32, n[2] as u32) * 86_400 + n[3] * 3600 + n[4] * 60 + n.get(5).copied().unwrap_or(0);
    u64::try_from(at).ok()
}

/// A listen shorter than this, in milliseconds, is left out of an import: Spotify's
/// own measure of a stream.
pub(crate) const IMPORT_MIN_MS: u32 = 30_000;

/// How big one file in a `.zip` of Spotify's export may be once unpacked, and all of
/// them together: far above any real export, and a stop to a `.zip` built to unpack
/// into more than this PC can hold.
const ZIP_ENTRY_MAX: u64 = 200 * 1024 * 1024;
const ZIP_TOTAL_MAX: u64 = 1024 * 1024 * 1024;

/// One row of either kind of export, with only the fields read here. Everything else
/// in it (the IP address, the country, the device…) is passed over unread.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Row {
    ts: Option<String>,
    #[serde(rename = "endTime")]
    end_time: Option<String>,
    ms_played: Option<u64>,
    #[serde(rename = "msPlayed")]
    ms_played_basic: Option<u64>,
    master_metadata_track_name: Option<String>,
    #[serde(rename = "trackName")]
    track_name: Option<String>,
    master_metadata_album_artist_name: Option<String>,
    #[serde(rename = "artistName")]
    artist_name: Option<String>,
    master_metadata_album_album_name: Option<String>,
    #[serde(rename = "albumName")]
    album_name: Option<String>,
    spotify_track_uri: Option<String>,
    incognito_mode: Option<bool>,
}

/// The listens in one file of Spotify's "Download your data" export, either kind:
/// the extended history (`Streaming_History_Audio_*.json`) or the account data's
/// shorter one (`StreamingHistory_music_*.json`). Podcasts, audiobooks and videos (no
/// song or artist), listens under thirty seconds and listens in a private session are
/// left out.
fn parse_export(text: &str) -> Vec<Play> {
    let Ok(rows) = serde_json::from_str::<Vec<Row>>(text) else { return Vec::new() };
    let word = |a: &Option<String>, b: &Option<String>| a.as_deref().or(b.as_deref()).unwrap_or_default().trim().to_owned();
    rows.iter()
        .filter_map(|r| {
            let (name, artist) = (word(&r.master_metadata_track_name, &r.track_name), word(&r.master_metadata_album_artist_name, &r.artist_name));
            let ms = r.ms_played.or(r.ms_played_basic)?;
            if name.is_empty() || artist.is_empty() || ms < IMPORT_MIN_MS as u64 || r.incognito_mode == Some(true) {
                return None;
            }
            // The time given is when the listen ended, in UTC: "2023-05-01T12:34:56Z" or "2023-05-01 12:34".
            let ended = unix_of(&word(&r.ts, &r.end_time))?;
            let uri = r.spotify_track_uri.as_deref().map(str::trim).filter(|u| u.starts_with("spotify:track:")).map(str::to_owned).unwrap_or_else(|| format!("import:{}:{}", artist.to_lowercase(), name.to_lowercase()));
            let album = word(&r.master_metadata_album_album_name, &r.album_name);
            Some(Play { at: ended.saturating_sub(ms / 1000), ms: ms.min(u32::MAX as u64) as u32, uri, name, artist, album, art: None, dur: 0, from: "spotify-export".into(), credit: String::new() })
        })
        .collect()
}

/// Whether a file's own name (not its folder's) is one of the export's listening
/// history files: `Streaming_History_Audio_*.json`, `StreamingHistory*.json`, `endsong*.json`.
fn history_name(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    name.ends_with(".json") && (name.starts_with("streaming_history_audio") || name.starts_with("streaminghistory") || name.starts_with("endsong"))
}

fn is_zip(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))
}

/// What a file held over the window looks like it is, told by its name alone: nothing
/// is opened, nor even looked up, so holding files from a slow or network drive over
/// the window never waits on it. Letting go tells for sure (see `is_history_drop`,
/// `importers::is_library_drop`), so this only words what dropping would do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HoverKind {
    /// Spotify's listening history: its `.json` files, or a `.zip` named as its export.
    History,
    /// A library from elsewhere: Apple Music's `Library.xml`, a CSV, Apple's export.
    Library,
    /// A `.zip` or `.xml` whose name doesn't say: dropped, its contents tell.
    Either,
}

pub fn hover_kind(path: &std::path::Path) -> Option<HoverKind> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if history_name(&name) {
        return Some(HoverKind::History);
    }
    match name.rsplit_once('.').map_or("", |(_, x)| x) {
        "zip" if name.contains("spotify") => Some(HoverKind::History),
        "zip" if name.contains("apple") => Some(HoverKind::Library),
        "xml" if name.contains("library") => Some(HoverKind::Library),
        "csv" => Some(HoverKind::Library),
        "zip" | "xml" => Some(HoverKind::Either),
        _ => None,
    }
}

/// Whether something dropped on the window is Spotify listening history to import: a
/// `.json` file of it (see `history_name`), or a `.zip` with one in it at any depth
/// (only the `.zip`'s list of files is read, nothing is unpacked), or the export's folder
/// unpacked (see `is_export_folder`). Asked when files
/// are let go of (held, only their names are looked at: see `hover_kind`); what a
/// `.zip` holds is remembered.
pub fn is_history_drop(path: &std::path::Path) -> bool {
    if path.is_file() && history_name(&path.to_string_lossy()) {
        return true;
    }
    if is_export_folder(path, history_name) {
        return true;
    }
    if !is_zip(path) || !path.is_file() {
        return false;
    }
    static ZIPS: std::sync::Mutex<Option<HashMap<std::path::PathBuf, (u64, bool)>>> = std::sync::Mutex::new(None);
    let len = std::fs::metadata(path).map_or(0, |m| m.len());
    let mut zips = crate::lock(&ZIPS);
    let zips = zips.get_or_insert_default();
    if let Some((_, has)) = zips.get(path).filter(|(was, _)| *was == len) {
        return *has;
    }
    let has = zip::entries(path).is_ok_and(|all| all.iter().any(|e| history_name(&e.name)));
    // (Only what is held over the window now is worth remembering.)
    if zips.len() >= 64 {
        zips.clear();
    }
    zips.insert(path.to_path_buf(), (len, has));
    has
}

/// Reading a `.zip` without unpacking it anywhere: its list of files, and one file's
/// bytes into memory. Only "stored" and "deflated" files, not split or locked ones nor
/// ZIP64 (a Spotify export is none of those).
pub(crate) mod zip {
    use std::io::{Read, Seek, SeekFrom};

    pub struct Entry {
        pub name: String,
        method: u16,
        flags: u16,
        crc: u32,
        packed: u64,
        pub size: u64,
        at: u64,
    }

    /// The most a `.zip`'s list of files may take: a Spotify export's is a few KB, and
    /// a list claiming more is not read into memory at all.
    pub const DIR_MAX: u64 = 16 * 1024 * 1024;

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }

    /// Whether a name inside the `.zip` would step outside it if it were unpacked:
    /// from the root or a drive, or up through "..", or cut short by a NUL.
    pub fn strays(name: &str) -> bool {
        name.starts_with(['/', '\\']) || name.contains([':', '\0']) || name.split(['/', '\\']).any(|part| part == "..")
    }

    /// The files listed in the `.zip`'s central directory.
    pub fn entries(path: &std::path::Path) -> Result<Vec<Entry>, String> {
        let bad = || "That .zip couldn't be read".to_owned();
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let len = f.metadata().map_err(|e| e.to_string())?.len();
        // The end record is in the last 22 bytes, or up to 64 KB before them with a comment.
        let tail = len.min(22 + 65_535);
        f.seek(SeekFrom::Start(len - tail)).map_err(|e| e.to_string())?;
        let mut end = vec![0; tail as usize];
        f.read_exact(&mut end).map_err(|e| e.to_string())?;
        // The end record is the one whose comment runs to the very end of the file, so
        // its signature written inside a comment is not taken for it.
        let at = (0..end.len().saturating_sub(21)).rev().find(|&i| u32_at(&end, i) == 0x0605_4b50 && i + 22 + u16_at(&end, i + 20) as usize == end.len()).ok_or_else(bad)?;
        let (count, size, start) = (u16_at(&end, at + 10), u32_at(&end, at + 12) as u64, u32_at(&end, at + 16) as u64);
        if count == 0xffff || size == 0xffff_ffff || start == 0xffff_ffff {
            return Err("That .zip is too big a kind to read (ZIP64)".into());
        }
        // One part only: not split over several disks.
        if u16_at(&end, at + 4) != 0 || u16_at(&end, at + 6) != 0 || u16_at(&end, at + 8) != count {
            return Err("That .zip is split in parts, which noobify doesn't read".into());
        }
        if size > DIR_MAX || start + size > len {
            return Err(bad());
        }
        let mut dir = vec![0; size as usize];
        f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        f.read_exact(&mut dir).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let mut i: usize = 0;
        while out.len() < count as usize {
            if i.checked_add(46).is_none_or(|head| head > dir.len()) || u32_at(&dir, i) != 0x0201_4b50 {
                return Err(bad());
            }
            let (name_len, extra, note) = (u16_at(&dir, i + 28) as usize, u16_at(&dir, i + 30) as usize, u16_at(&dir, i + 32) as usize);
            let name = dir.get(i + 46..i + 46 + name_len).ok_or_else(bad)?;
            let (packed, size, local) = (u32_at(&dir, i + 20), u32_at(&dir, i + 24), u32_at(&dir, i + 42));
            // (A file given in ZIP64's extra field: a Spotify export has none.)
            if [packed, size, local].contains(&0xffff_ffff) {
                return Err("That .zip is too big a kind to read (ZIP64)".into());
            }
            out.push(Entry {
                name: String::from_utf8_lossy(name).into_owned(),
                flags: u16_at(&dir, i + 8),
                method: u16_at(&dir, i + 10),
                crc: u32_at(&dir, i + 16),
                packed: packed as u64,
                size: size as u64,
                at: local as u64,
            });
            i = i.checked_add(46 + name_len + extra + note).ok_or_else(bad)?;
        }
        Ok(out)
    }

    impl Entry {
        /// How many times larger it says it unpacks to than it is.
        pub fn unfolds(&self) -> u64 {
            self.size / self.packed.max(1)
        }
    }

    /// One file's text (see `bytes`).
    pub fn read(path: &std::path::Path, e: &Entry, max: u64) -> Result<String, String> {
        String::from_utf8(bytes(path, e, max)?).map_err(|_| format!("{} in that .zip couldn't be read", e.name))
    }

    /// One file, read into memory and checked against its checksum. At most `max` bytes are
    /// unpacked, whatever the `.zip` says its size is.
    pub fn bytes(path: &std::path::Path, e: &Entry, max: u64) -> Result<Vec<u8>, String> {
        let bad = || format!("{} in that .zip couldn't be read", e.name);
        if e.flags & 1 != 0 {
            return Err(format!("{} in that .zip is locked with a password", e.name));
        }
        if e.size > max {
            return Err(format!("{} in that .zip is too big to be listening history", e.name));
        }
        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut head = [0u8; 30];
        f.seek(SeekFrom::Start(e.at)).map_err(|e| e.to_string())?;
        f.read_exact(&mut head).map_err(|_| bad())?;
        if u32_at(&head, 0) != 0x0403_4b50 {
            return Err(bad());
        }
        f.seek(SeekFrom::Current((u16_at(&head, 26) as u64 + u16_at(&head, 28) as u64) as i64)).map_err(|e| e.to_string())?;
        let packed = f.take(e.packed);
        let mut bytes = Vec::new();
        match e.method {
            0 => packed.take(max.saturating_add(1)).read_to_end(&mut bytes),
            8 => flate2::read::DeflateDecoder::new(packed).take(max.saturating_add(1)).read_to_end(&mut bytes),
            _ => return Err(format!("{} in that .zip is packed in a way noobify doesn't read", e.name)),
        }
        .map_err(|_| bad())?;
        if bytes.len() as u64 > max {
            return Err(format!("{} in that .zip is too big to be listening history", e.name));
        }
        let mut crc = flate2::Crc::new();
        crc.update(&bytes);
        if bytes.len() as u64 != e.size || crc.sum() != e.crc {
            return Err(bad());
        }
        Ok(bytes)
    }
}

/// Each file of listening history in what was picked or dropped, handed to `each`
/// as its name and its text, one at a time: `.json` files of it, `.zip`s of the
/// export (read in memory, never unpacked to disk), and folders with either in them,
/// one or two folders down. Any history that can't be read stops it all, so nothing
/// is imported from half an export. A `.zip` found in a folder that isn't Spotify's
/// export (it can't be read, or has no listening history in it) is passed over; one
/// picked or dropped itself is not.
fn open_inputs(paths: &[std::path::PathBuf], each: impl FnMut(&str, String)) -> Result<usize, String> {
    open_within(paths, ZIP_ENTRY_MAX, ZIP_TOTAL_MAX, each)
}

/// What was picked or dropped, and whether it is that itself: a file, or in a folder,
/// one or two folders down, the files `wanted` names and the `.zip`s.
pub(crate) fn files_in(path: &std::path::Path, wanted: impl Fn(&str) -> bool) -> Result<Vec<(std::path::PathBuf, bool)>, String> {
    if !path.is_dir() {
        return Ok(vec![(path.to_path_buf(), true)]);
    }
    let mut files = Vec::new();
    let mut look = vec![(path.to_path_buf(), 0)];
    while let Some((at, depth)) = look.pop() {
        for entry in std::fs::read_dir(&at).map_err(|e| e.to_string())?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 2 {
                    look.push((path, depth + 1));
                }
            } else if wanted(&entry.file_name().to_string_lossy()) || is_zip(&path) {
                files.push((path, false));
            }
        }
    }
    // (In the order of their names, `Playlist1` before `Playlist2`: a folder has none.)
    files.sort();
    Ok(files)
}

/// Whether a folder dropped is Spotify's export unpacked, with a file `wanted` names in
/// it: only one with Spotify's name on it is looked into ("Spotify Account Data",
/// "my_spotify_data"), as any other is a folder of music.
pub(crate) fn is_export_folder(path: &std::path::Path, wanted: impl Fn(&str) -> bool) -> bool {
    let named = path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("spotify"));
    named && path.is_dir() && files_in(path, &wanted).is_ok_and(|files| files.iter().any(|(f, _)| wanted(&f.to_string_lossy())))
}

/// `open_inputs`, unpacking at most `entry_max` bytes of any one file in a `.zip` and
/// `total_max` of all of them, in every `.zip`, whatever they say their sizes are.
fn open_within(paths: &[std::path::PathBuf], entry_max: u64, total_max: u64, mut each: impl FnMut(&str, String)) -> Result<usize, String> {
    // (Each with whether it was picked or dropped itself.)
    let mut files = Vec::new();
    for path in paths {
        files.extend(files_in(path, history_name)?);
    }
    let (mut found, mut unpacked) = (0, 0u64);
    let too_big = || "That .zip is too big to be Spotify's export".to_owned();
    for (path, picked) in files {
        if is_zip(&path) {
            let entries = match zip::entries(&path) {
                Ok(entries) => entries,
                Err(_) if !picked => continue,
                Err(e) => return Err(e),
            };
            if !picked && !entries.iter().any(|e| history_name(&e.name)) {
                continue;
            }
            found += unpack(&path, &entries, history_name, (entry_max, total_max, &mut unpacked), &too_big, &mut each)?;
        } else if history_name(&path.to_string_lossy()) {
            each(&path.to_string_lossy(), std::fs::read_to_string(&path).map_err(|e| e.to_string())?);
            found += 1;
        }
    }
    Ok(found)
}

/// Unpacks the files of one `.zip` that `wanted` names, in memory, handing each to
/// `each`: none if any name in it would step outside it, and at most `entry_max` bytes
/// of any one file and `total_max` of all (counted in `unpacked`, which goes on
/// across `.zip`s), whatever the `.zip` says their sizes are. Gives how many there were.
fn unpack(path: &std::path::Path, entries: &[zip::Entry], wanted: impl Fn(&str) -> bool, (entry_max, total_max, unpacked): (u64, u64, &mut u64), too_big: &dyn Fn() -> String, each: &mut impl FnMut(&str, String)) -> Result<usize, String> {
    let wanted: Vec<&zip::Entry> = entries.iter().filter(|e| wanted(&e.name)).collect();
    if let Some(e) = entries.iter().find(|e| zip::strays(&e.name)) {
        return Err(format!("That .zip names a file outside itself ({}), so it was left alone", e.name.replace('\0', "\\0")));
    }
    if wanted.iter().map(|e| e.size).sum::<u64>() > total_max.saturating_sub(*unpacked) {
        return Err(too_big());
    }
    for e in &wanted {
        let left = total_max.saturating_sub(*unpacked);
        let text = zip::read(path, e, entry_max.min(left)).map_err(|err| if e.size <= entry_max && e.size > left { too_big() } else { err })?;
        *unpacked += text.len() as u64;
        each(&e.name, text);
    }
    Ok(wanted.len())
}

/// The names of the files in a `.zip` (only its list of files is read).
pub(crate) fn zip_names(path: &std::path::Path) -> Result<Vec<String>, String> {
    Ok(zip::entries(path)?.into_iter().map(|e| e.name).collect())
}

/// The text files of a `.zip` that `wanted` names, read in memory with the same checks
/// and bounds as Spotify's export (see `unpack`), each handed to `each`. Gives how many.
pub(crate) fn zip_texts(path: &std::path::Path, wanted: impl Fn(&str) -> bool, mut each: impl FnMut(&str, String)) -> Result<usize, String> {
    zip_texts_within(path, wanted, ZIP_ENTRY_MAX, ZIP_TOTAL_MAX, &mut each)
}

/// `zip_texts`, with bounds of its own (the tests').
pub(crate) fn zip_texts_within(path: &std::path::Path, wanted: impl Fn(&str) -> bool, entry_max: u64, total_max: u64, each: &mut impl FnMut(&str, String)) -> Result<usize, String> {
    let entries = zip::entries(path)?;
    unpack(path, &entries, wanted, (entry_max, total_max, &mut 0), &|| "That .zip is too big to read".to_owned(), each)
}

/// Every listen already in the log, to tell a listen coming in from one already here.
/// A listen from Spotify's export carries its song's link and the second it began, so
/// the same listen exported again is the same link within five seconds (and a song
/// played twice in a row is two listens). Any other line (noobify's own record of a
/// listen, Spotify's recently played, an export line without a link) began at a time
/// counted another way, so is the same song within ten minutes, by name and artist.
#[derive(Default)]
struct Seen {
    /// Export lines with a link: by link, and by song.
    exact: HashMap<String, Vec<u64>>,
    exact_songs: HashMap<String, Vec<u64>>,
    /// Spotify's recently played: by link, and by song.
    recent: HashMap<String, Vec<u64>>,
    recent_songs: HashMap<String, Vec<u64>>,
    /// Every other line, by song.
    own: HashMap<String, Vec<u64>>,
}

impl Seen {
    fn of(plays: &[Play]) -> Self {
        let mut seen = Seen::default();
        plays.iter().for_each(|p| seen.add(p));
        seen
    }

    fn linked(p: &Play) -> bool {
        p.uri.starts_with("spotify:track:")
    }

    fn add(&mut self, p: &Play) {
        let (by_link, by_song) = match p.from.as_str() {
            "spotify-export" if Self::linked(p) => (Some(&mut self.exact), &mut self.exact_songs),
            "spotify-recent" => (Some(&mut self.recent), &mut self.recent_songs),
            _ => (None, &mut self.own),
        };
        if let Some(by_link) = by_link {
            by_link.entry(p.uri.clone()).or_default().push(p.at);
        }
        by_song.entry(p.song()).or_default().push(p.at);
    }

    fn near(times: Option<&Vec<u64>>, at: u64, within: u64) -> bool {
        times.is_some_and(|t| t.iter().any(|t| t.abs_diff(at) <= within))
    }

    /// Whether a line from Spotify's export is a listen already here.
    fn has_export(&self, p: &Play) -> bool {
        let song = p.song();
        let exported = if Self::linked(p) { Self::near(self.exact.get(&p.uri), p.at, 5) } else { Self::near(self.exact_songs.get(&song), p.at, 600) };
        exported || Self::near(self.own.get(&song), p.at, 600) || Self::near(self.recent_songs.get(&song), p.at, 600)
    }

    /// Whether a song from Spotify's recently played is a listen already here.
    fn has_recent(&self, p: &Play) -> bool {
        let song = p.song();
        Self::near(self.recent.get(&p.uri), p.at, 5) || Self::near(self.own.get(&song), p.at, 600) || Self::near(self.exact_songs.get(&song), p.at, 600)
    }
}

/// One import or keeping of Spotify's recently played at a time, each reading the log
/// and adding to it whole.
static ADDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Adds lines to the log in one write, after the end of what is there.
fn append(plays: &[Play]) -> Result<(), String> {
    if plays.is_empty() {
        return Ok(());
    }
    let mut out = String::new();
    for play in plays {
        out.push_str(&serde_json::to_string(play).map_err(|e| e.to_string())?);
        out.push('\n');
    }
    let _ = std::fs::create_dir_all(config::dir());
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(file()).map_err(|e| e.to_string())?;
    let wrote = log.write_all(out.as_bytes()).map_err(|e| e.to_string());
    changed();
    wrote
}

/// Adds the listening history in Spotify's data export to the log: its `.zip`, its
/// `.json` files, or a folder with either in it (see `open_inputs`). Read on this PC
/// only; nothing of it is sent anywhere. Gives how many listens were added and how
/// many were already there (see `Seen`). Every file is read before anything is
/// written, and all that is new is written at once, so importing the same export
/// twice adds nothing the second time and a file that can't be read adds nothing.
pub fn import_spotify(paths: &[std::path::PathBuf]) -> Result<(usize, usize), String> {
    let mut plays = Vec::new();
    let found = open_inputs(paths, |_, text| plays.extend(parse_export(&text)))?;
    if found == 0 {
        return Err("No Spotify listening history there. Pick Spotify's data export: its .zip, or the Streaming_History_Audio or StreamingHistory files in it.".into());
    }
    // The extended history first: where both kinds have the same listen, its line
    // (with the song's link) is the one kept.
    plays.sort_by_key(|p| (!p.uri.starts_with("spotify:track:"), p.at));
    let _one = crate::lock(&ADDING);
    let mut seen = Seen::of(&shared());
    let (mut new, mut dupes) = (Vec::new(), 0);
    for play in plays {
        if seen.has_export(&play) {
            dupes += 1;
            continue;
        }
        seen.add(&play);
        new.push(play);
    }
    append(&new)?;
    Ok((new.len(), dupes))
}

/// Adds listens imported from elsewhere (Apple Music's library or its privacy export:
/// see `importers`) to the log, each once: a listen already here (the same song within
/// ten minutes, see `Seen`) is not added again, so importing the same file twice adds
/// nothing the second time. Gives how many were added and how many were already there.
pub(crate) fn import_plays(mut plays: Vec<Play>) -> Result<(usize, usize), String> {
    plays.sort_by_key(|p| p.at);
    let _one = crate::lock(&ADDING);
    let mut seen = Seen::of(&shared());
    let (mut new, mut dupes) = (Vec::new(), 0);
    for play in plays {
        if play.name.is_empty() || play.artist.is_empty() || seen.has_export(&play) {
            dupes += 1;
            continue;
        }
        seen.add(&play);
        new.push(play);
    }
    append(&new)?;
    Ok((new.len(), dupes))
}

/// Keeps Spotify's recently played (songs with when each was played, unix seconds) in
/// the log, so listening on the account between exports builds up here too. A song
/// already in the log (see `Seen`) is not added again. Spotify gives no time heard, so
/// each counts as heard through; and as it gives when each was played to the end (as
/// the export does), each began that song's length before (as `Play::at` is). Gives
/// how many were added.
pub fn keep_recent(played: &[(Track, u64)]) -> usize {
    let _one = crate::lock(&ADDING);
    let mut seen = Seen::of(&shared());
    let mut new = Vec::new();
    for (t, at) in played.iter().filter(|(t, at)| t.uri.starts_with("spotify:track:") && *at > 0 && !t.name.is_empty()) {
        let play = Play { at: at.saturating_sub(u64::from(t.duration_ms) / 1000), ms: t.duration_ms, uri: t.uri.clone(), name: t.name.clone(), artist: first_artist(t), album: t.album.clone(), art: t.art.clone(), dur: t.duration_ms, from: "spotify-recent".into(), credit: String::new() };
        if seen.has_recent(&play) {
            continue;
        }
        seen.add(&play);
        new.push(play);
    }
    match append(&new) {
        Ok(()) => new.len(),
        Err(_) => 0,
    }
}

/// `keep_recent`, when the listener keeps plays from other Spotify devices (see
/// `Config::keep_spotify_recent`); nothing is added otherwise.
pub fn keep_recent_if(keep: bool, played: &[(Track, u64)]) -> usize {
    if keep { keep_recent(played) } else { 0 }
}

/// A video titled "Artist - Song (Official Video)" is that song by that artist, not a
/// song of that whole name by the channel that posted it.
fn tidy(p: &mut Play) {
    if crate::youtube::is_video(&p.uri) && [" - ", " – ", " — "].iter().any(|dash| p.name.contains(dash)) {
        let (artist, title, sure) = crate::lyrics::wanted(&p.track());
        if sure && !artist.is_empty() && !title.is_empty() {
            (p.artist, p.name) = (artist, title);
        }
    }
}

/// What the catalogue knows that the log does not: each artist's name as it is
/// written and their portrait, and each song's cover and album.
#[derive(Default, Clone)]
pub struct Looks {
    faces: HashMap<String, (String, Option<String>)>,
    songs: HashMap<String, (Option<String>, String)>,
}

impl Looks {
    pub fn len(&self) -> usize {
        self.faces.len() + self.songs.len()
    }

    /// Fills in what the log left out. A video nothing is known about keeps its own picture.
    fn dress(&self, p: &mut Play) {
        if let Some((art, album)) = self.songs.get(&p.song()) {
            if art.is_some() && (p.art.is_none() || crate::youtube::is_video(&p.uri)) {
                p.art = art.clone();
            }
            if p.album.is_empty() {
                p.album = album.clone();
            }
        }
        if let (None, Some(id)) = (&p.art, p.uri.strip_prefix("youtube:")) {
            p.art = Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        }
        if let Some((name, _)) = self.faces.get(&p.artist.to_lowercase()) {
            p.artist = name.clone();
        }
    }
}

/// What `look_up` found of each artist (by their name in lower case) and song (see
/// `Play::song`), or that nothing was, so neither is asked about again.
type Known = (HashMap<String, Option<(String, Option<String>)>>, HashMap<String, Option<(Option<String>, String)>>);
static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);

/// An artist's portrait, when `look_up` found one already.
pub(crate) fn known_face(artist: &str) -> Option<String> {
    KNOWN.lock().unwrap().as_ref()?.0.get(&artist.to_lowercase())?.as_ref()?.1.clone()
}

/// Dresses `plays` with what `look_up` already found, asking nothing: so one's own stats
/// card names the same artists and albums, with the same covers, as the Stats page does
/// (see `Looks::dress`). Before the page has looked anything up, they are left as logged.
pub(crate) fn dress_known(plays: &mut [Play]) {
    let looks = {
        let known = KNOWN.lock().unwrap();
        let Some((faces, songs)) = known.as_ref() else { return };
        Looks {
            faces: faces.iter().filter_map(|(k, v)| Some((k.clone(), v.clone()?))).collect(),
            songs: songs.iter().filter_map(|(k, v)| Some((k.clone(), v.clone()?))).collect(),
        }
    };
    plays.iter_mut().for_each(|p| looks.dress(p));
}

/// Looks up the artists and songs in the log, the most listened to first. Slow the
/// first time (it asks the catalogue about each); answers are remembered, so asking
/// again after a new listen only looks up what is new. Run it off the main thread.
pub fn look_up(plays: &[Play]) -> Looks {
    let ranked = |key: &dyn Fn(&Play) -> Option<String>| {
        let mut sums: HashMap<String, (u64, &Play)> = HashMap::new();
        for p in plays {
            if let Some(k) = key(p) {
                sums.entry(k).or_insert((0, p)).0 += p.ms as u64;
            }
        }
        let mut all: Vec<(String, (u64, &Play))> = sums.into_iter().collect();
        all.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
        all
    };
    let known = || KNOWN.lock().unwrap().clone().unwrap_or_default();
    for (key, (_, p)) in ranked(&|p| (!p.artist.is_empty()).then(|| p.artist.to_lowercase())).into_iter().take(80) {
        if !known().0.contains_key(&key) {
            let found = crate::catalog::artist(&p.artist).map(|card| (card.name, card.art));
            KNOWN.lock().unwrap().get_or_insert_default().0.insert(key, found);
        }
    }
    for (key, (_, p)) in ranked(&|p| (p.art.is_none() || p.album.is_empty() || crate::youtube::is_video(&p.uri)).then(|| p.song())).into_iter().take(300) {
        if !known().1.contains_key(&key) {
            let found = crate::catalog::find(&p.artist, &p.name).map(|t| (t.art_big.or(t.art), t.album));
            KNOWN.lock().unwrap().get_or_insert_default().1.insert(key, found);
        }
    }
    let (faces, songs) = known();
    Looks { faces: faces.into_iter().filter_map(|(k, v)| Some((k, v?))).collect(), songs: songs.into_iter().filter_map(|(k, v)| Some((k, v?))).collect() }
}

/// Prints what the look-up finds for the real log, for checking it by hand.
pub fn probe() {
    let plays = load();
    let begun = std::time::Instant::now();
    let looks = look_up(&plays);
    println!("{} plays, {} artists and {} songs found in {:.1}s", plays.len(), looks.faces.len(), looks.songs.len(), begun.elapsed().as_secs_f32());
    let mut done = HashSet::new();
    for mut p in plays {
        let was = p.artist.clone();
        looks.dress(&mut p);
        if done.insert(p.song()) {
            println!("  {} | {} (was {was}) | album={:?} | art={} | face={}", p.name, p.artist, p.album, p.art.as_deref().unwrap_or("-").chars().take(48).collect::<String>(), looks.faces.get(&p.artist.to_lowercase()).is_some_and(|f| f.1.is_some()));
        }
    }
}

/// Made-up listening for looking at the page in the demo: most of a year, with gaps.
pub(crate) fn demo() -> Vec<Play> {
    let now = crate::now_secs();
    let artists = ["Vela", "Mono Harbor", "The Lamplighters", "Quiet Engines", "Harbor Lights", "Soft Machines", "Paper Kites Club", "Nightjar"];
    let songs = ["Low Tide", "Night Drive", "Paper Lanterns", "Static Bloom", "Glass Hours", "Ember Line", "Slow Orbit", "Kite Season"];
    let albums = ["Tidewater", "After Hours", "Small Rooms"];
    let from = ["spotify:track", "youtube", "youtube", "soundcloud"];
    let mut plays: Vec<Play> = (0..1500u64)
        .filter_map(|i| {
            let at = now.checked_sub(i * 17_000 + (i % 11) * 1_700 + 600)?;
            // Some days off, so streaks have ends.
            if day_of(at) % 9 == 3 {
                return None;
            }
            let (a, s) = ((i * i / 7) as usize % artists.len(), (i * 5 / 3) as usize % songs.len());
            let a = if i % 3 == 0 { a.min(2) } else { a };
            if let Some(set) = crate::show_set() {
                // Real songs: a few played far more than the rest, as people do.
                let n = set.songs.len() as u64;
                let k = if i % 3 == 0 { (i * i / 7) % 4 } else { (i * i / 7 + i * 5 / 3) % n };
                let song = &set.songs[k as usize];
                return Some(Play { at, ms: 120_000 + (i % 7) as u32 * 21_000, uri: format!("{}:demo{k}", from[(k % 4) as usize]), name: song.name.clone(), artist: song.artist.clone(), album: song.album.clone(), art: crate::show_pic(&song.cover), dur: song.secs * 1000, from: String::new(), credit: String::new() });
            }
            let name = if i < 5 { format!("Fresh Cut {}", i + 1) } else if i % 23 < 4 && i < 400 { "On A Loop".to_owned() } else { songs[s].to_owned() };
            Some(Play { at, ms: 120_000 + (i % 7) as u32 * 21_000, uri: format!("{}:demo{a}{s}", from[(i % 4) as usize]), name, artist: artists[a].into(), album: albums[(a + s) % albums.len()].into(), art: crate::App::demo_art(s), dur: 260_000, from: String::new(), credit: String::new() })
        })
        .collect();
    plays.sort_by_key(|p| p.at);
    plays
}

// ── Days and dates ──────────────────────────────────────────────────────────

/// How far this computer's clock is from UTC, in seconds, as it is now.
pub(crate) fn offset() -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::SYSTEMTIME;
            use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
            let (mut here, mut utc): (SYSTEMTIME, SYSTEMTIME) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
            unsafe {
                GetLocalTime(&mut here);
                GetSystemTime(&mut utc);
            }
            let minutes = |t: &SYSTEMTIME| t.wHour as i64 * 60 + t.wMinute as i64;
            let date = |t: &SYSTEMTIME| (t.wYear, t.wMonth, t.wDay);
            let days = match date(&here).cmp(&date(&utc)) {
                std::cmp::Ordering::Greater => 1,
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
            };
            // Time zones sit on quarter hours; rounding hides the two clocks being read a moment apart.
            let off = minutes(&here) - minutes(&utc) + days * 1440;
            (off as f64 / 15.0).round() as i64 * 15 * 60
        }
        // (The C library's own reckoning of the local zone, summer time and all: as UTC,
        // every listen on Linux and macOS fell on the wrong hour and, near midnight, day.)
        #[cfg(unix)]
        {
            local_offset_now()
        }
        #[cfg(not(any(windows, unix)))]
        0
    })
}

/// How far the local zone (`TZ`, else the system's) is from UTC now, in seconds.
#[cfg(unix)]
fn local_offset_now() -> i64 {
    // SAFETY: `time` with no pointer only answers.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    if now == -1 {
        return 0;
    }
    local_offset_of(now)
}

/// How far the local zone was from UTC at the moment `at` (s since 1970): its summer
/// time then, not now. (A listen of July's, read in December, is at its own hour.)
#[cfg(unix)]
fn local_offset_of(at: libc::time_t) -> i64 {
    // SAFETY: `localtime_r` writes the one `tm` it is given (zeroed: a plain C struct)
    // and nothing shared.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&at, &mut tm) }.is_null() {
        return 0;
    }
    // (Within 14 hours of UTC, on quarter hours: anything else is not a zone.)
    let off = tm.tm_gmtoff as i64;
    if off.abs() <= 14 * 3600 { (off as f64 / 900.0).round() as i64 * 900 } else { 0 }
}

/// How far this computer's clock was from UTC at the moment `at`, summer time and all
/// (see `local_offset_of`); off Unix, as it is now (`offset`).
pub(crate) fn offset_at(at: u64) -> i64 {
    #[cfg(unix)]
    {
        local_offset_of(at.min(i64::MAX as u64) as libc::time_t)
    }
    #[cfg(not(unix))]
    {
        let _ = at;
        offset()
    }
}

/// The local day a moment falls on (days since 1970).
pub(crate) fn day_of(at: u64) -> i64 {
    (at as i64 + offset()).div_euclid(86_400)
}

/// When a moment was, as said in a sentence: "at 23:35", "yesterday at 23:35", or
/// "3 days ago".
pub(crate) fn when_said(at: u64, now: u64) -> String {
    let local = (at as i64 + offset()).rem_euclid(86_400);
    let clock = format!("{:02}:{:02}", local / 3600, local % 3600 / 60);
    match day_of(now) - day_of(at) {
        ..=0 => format!("at {clock}"),
        1 => format!("yesterday at {clock}"),
        days => format!("{days} days ago"),
    }
}

fn hour_of(at: u64) -> usize {
    ((at as i64 + offset()).rem_euclid(86_400) / 3600) as usize
}

/// (year, month 1-12, day 1-31) of a day counted from 1970.
pub fn civil(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = ((doy - (153 * mp + 2) / 5 + 1) as u32, (if mp < 10 { mp + 3 } else { mp - 9 }) as u32);
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// The day (counted from 1970) of a date.
pub(crate) fn from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m as i64 - 3 } else { m as i64 + 9 }) + 2) / 5 + d as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 0 Monday … 6 Sunday.
pub(crate) fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// "Oct 11", with the year when it is not this one.
pub(crate) fn short_day(day: i64, today: i64) -> String {
    let ((y, m, d), (this, ..)) = (civil(day), civil(today));
    if y == this { format!("{} {d}", MONTHS[m as usize - 1]) } else { format!("{} {d}, {y}", MONTHS[m as usize - 1]) }
}

/// "Fri Nov 26", with the year when it is not this one.
pub(crate) fn weekday_day(day: i64, today: i64) -> String {
    format!("{} {}", WEEKDAYS[weekday(day)], short_day(day, today))
}

/// The time of day a moment (s since 1970) was, here: "22:14", or "10:14 PM".
pub(crate) fn time_of_day(at: u64) -> String {
    time_name((at as i64 + offset()).rem_euclid(86_400))
}

/// "Today", "Yesterday" or "Sat, Oct 11".
fn day_title(day: i64, today: i64) -> String {
    match today - day {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ => format!("{}, {}", WEEKDAYS[weekday(day)], short_day(day, today)),
    }
}

/// "3 h 20 min", "2 h", or "45 min" under an hour. A listen is never "0 min".
pub(crate) fn length(ms: u64) -> String {
    if ms == 0 {
        return "0 min".to_owned();
    }
    let min = ((ms + 30_000) / 60_000).max(1);
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Whether this PC writes times with AM and PM (its Windows setting) rather than 0 to 24.
fn twelve_hour() -> bool {
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(|| {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_ITIME};
            let mut said = [0u16; 4];
            // "0" for AM and PM, "1" for 24 hours.
            unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_ITIME, said.as_mut_ptr(), said.len() as i32) > 0 && said[0] == '0' as u16 }
        }
        #[cfg(not(windows))]
        false
    })
}

/// An hour of the day: "2 PM", or "14:00" (`short`: "14") on a 24-hour PC.
pub(crate) fn hour_name(hour: usize, short: bool) -> String {
    match (twelve_hour(), short) {
        (true, _) => format!("{} {}", (hour + 11) % 12 + 1, if hour % 24 < 12 { "AM" } else { "PM" }),
        (false, true) => format!("{:02}", hour % 24),
        (false, false) => format!("{:02}:00", hour % 24),
    }
}

/// A time of day from seconds since midnight: "2:05 PM" or "14:05".
fn time_name(secs: i64) -> String {
    let (hour, min) = (secs / 3600, secs % 3600 / 60);
    if twelve_hour() { format!("{}:{min:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" }) } else { format!("{hour:02}:{min:02}") }
}

/// "1 play", "12,480 plays": thousands set apart, as everywhere stats are said.
fn count(n: u32, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {one}s", crate::catalog::grouped(n as u64)) }
}

// ── Adding it up ────────────────────────────────────────────────────────────

/// The spans the chips offer: a name and its length in days (0 for everything).
const SPANS: [(&str, i64); 5] = [("7 days", 7), ("30 days", 30), ("3 months", 91), ("12 months", 365), ("All time", 0)];

/// A recording this long is a mix or a set, ranked apart from songs.
const LONG_MS: u32 = 600_000;

/// Fewer listens than this in a span: just the total and one line, not half-empty charts.
const COLD_START: u32 = 10;

/// One name in a ranking, with its time, its listens, what they add up to (see
/// `Play::weight`) and a listen to show or play it by.
struct Top {
    name: String,
    sub: String,
    art: Option<String>,
    ms: u64,
    plays: u32,
    score: f32,
    sample: Play,
}

/// One bar of the chart: the days it covers and what was heard in them.
struct Bucket {
    from: i64,
    to: i64,
    ms: u64,
    plays: u32,
}

/// Everything the page shows for one span.
pub(crate) struct Summary {
    from: i64,
    to: i64,
    today: i64,
    time: u64,
    plays: u32,
    songs: u32,
    artist_count: u32,
    days_listened: u32,
    /// Change in listening time against the same length of time before, in percent.
    delta: Option<i32>,
    buckets: Vec<Bucket>,
    /// What one bar is: "day", "week" or "month".
    unit: &'static str,
    artists: Vec<Top>,
    tracks: Vec<Top>,
    /// Mixes and other long recordings, by time listened.
    mixes: Vec<Top>,
    albums: Vec<Top>,
    hours: [u32; 24],
    /// Time listened on each day of the week, Monday first, and from each source.
    weekdays: [u64; 7],
    sources: [u64; SOURCES.len()],
    /// Whether anything in the whole log came from each source.
    ever: [bool; SOURCES.len()],
    streak: u32,
    best_streak: u32,
    /// The day with the most listens: (day, listens, time).
    busiest: Option<(i64, u32, u64)>,
    /// Listens and time on every day there was any, across all of the log.
    days: BTreeMap<i64, (u32, u64)>,
    /// The song played most often in one day: (it, how often, the day).
    on_repeat: Option<(Play, u32, i64)>,
    /// Songs first heard in this span, and the one of them played most.
    new_songs: u32,
    best_find: Option<Play>,
}

/// Names ranked by what their listens add up to, then by time listened.
fn top(plays: &[&Play], limit: usize, key: impl Fn(&Play) -> Option<(String, String)>) -> Vec<Top> {
    let mut sums: HashMap<String, Top> = HashMap::new();
    for p in plays {
        let Some((name, sub)) = key(p) else { continue };
        let entry = sums.entry(format!("{}\n{}", name.to_lowercase(), sub.to_lowercase())).or_insert_with(|| Top { name, sub, art: None, ms: 0, plays: 0, score: 0.0, sample: (*p).clone() });
        entry.score += p.weight();
        entry.ms += p.ms as u64;
        entry.plays += 1;
        if p.art.is_some() {
            entry.art = p.art.clone();
        }
    }
    let mut all: Vec<Top> = sums.into_values().collect();
    all.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.ms.cmp(&a.ms)).then(b.plays.cmp(&a.plays)).then(a.name.cmp(&b.name)));
    all.truncate(limit);
    all
}

/// The most played artist, song (mixes and sets left out, as Stats has them) and album
/// among `plays`, ranked as Stats ranks them: each as (name, its artist, a cover).
pub(crate) fn favourites(plays: &[&Play]) -> [Option<(String, String, Option<String>)>; 3] {
    let first = |ranked: Vec<Top>| ranked.into_iter().next().map(|t| (t.name, t.sub, t.art));
    let songs: Vec<&Play> = plays.iter().copied().filter(|p| !p.long()).collect();
    [
        first(top(plays, 1, |p| (!p.artist.is_empty()).then(|| (p.artist.clone(), String::new())))),
        first(top(&songs, 1, |p| Some((p.name.clone(), p.artist.clone())))),
        first(top(plays, 1, |p| (!p.album.is_empty()).then(|| (p.album.clone(), p.artist.clone())))),
    ]
}

/// The `most` most played artists, songs and albums among `plays`, ranked as
/// `favourites` ranks them: each as (name, its artist, a cover). An artist's cover is
/// their portrait when the Stats page has looked it up already (nothing is asked for
/// here), else a cover of theirs.
pub(crate) fn tops(plays: &[&Play], most: usize) -> [Vec<(String, String, Option<String>)>; 3] {
    let named = |ranked: Vec<Top>| ranked.into_iter().map(|t| (t.name, t.sub, t.art)).collect::<Vec<_>>();
    let songs: Vec<&Play> = plays.iter().copied().filter(|p| !p.long()).collect();
    let mut artists = named(top(plays, most, |p| (!p.artist.is_empty()).then(|| (p.artist.clone(), String::new()))));
    for (name, _, art) in &mut artists {
        if let Some(face) = known_face(name) {
            *art = Some(face);
        }
    }
    [artists, named(top(&songs, most, |p| Some((p.name.clone(), p.artist.clone())))), named(top(plays, most, |p| (!p.album.is_empty()).then(|| (p.album.clone(), p.artist.clone()))))]
}

/// The run of listening days ending today (or yesterday, while today is still
/// going), and the longest run there has been.
pub(crate) fn streaks(days: &BTreeMap<i64, (u32, u64)>, today: i64) -> (u32, u32) {
    let (mut best, mut run, mut last) = (0u32, 0u32, i64::MIN);
    for &day in days.keys() {
        run = if last != i64::MIN && day == last + 1 { run + 1 } else { 1 };
        (best, last) = (best.max(run), day);
    }
    let mut end = if days.contains_key(&today) { today } else { today - 1 };
    let mut now = 0;
    while days.contains_key(&end) {
        (now, end) = (now + 1, end - 1);
    }
    (now, best)
}

/// The change in listening from one same-length stretch to the next, in percent.
/// Whole days only, ending yesterday: today is still going, and counting it would
/// read as a drop every morning. Nothing when the log does not reach back over all
/// of the earlier stretch, which would read as a rise that is only the log starting.
fn delta(days: &BTreeMap<i64, (u32, u64)>, len: i64, today: i64) -> Option<i32> {
    let first = *days.keys().next()?;
    if len == 0 || first > today - 2 * len {
        return None;
    }
    let sum = |from: i64, to: i64| days.range(from..=to).map(|(_, d)| d.1).sum::<u64>();
    let (now, before) = (sum(today - len, today - 1), sum(today - 2 * len, today - len - 1));
    (before > 0).then(|| ((now as f64 - before as f64) * 100.0 / before as f64).round() as i32)
}

/// `span` is a place in `SPANS`, or a year (2024) for that calendar year.
fn summarise(all: &[Play], looks: &Looks, span: u16, today: i64) -> Summary {
    let year = (span >= 1000).then_some(span as i64);
    let len = if year.is_some() { 0 } else { SPANS[(span as usize).min(SPANS.len() - 1)].1 };
    let mut days: BTreeMap<i64, (u32, u64)> = BTreeMap::new();
    for p in all {
        let d = days.entry(day_of(p.at)).or_default();
        (d.0, d.1) = (d.0 + 1, d.1 + p.ms as u64);
    }
    let first = days.keys().next().copied().unwrap_or(today).min(today);
    let (from, to) = match year {
        Some(y) => (from_civil(y, 1, 1), from_civil(y, 12, 31).min(today)),
        None => (if len == 0 { first } else { today - len + 1 }, today),
    };
    let plays: Vec<&Play> = all.iter().filter(|p| (from..=to).contains(&day_of(p.at))).collect();

    // One bar a day up to a month, a week up to a year, a calendar month beyond.
    let total = to - from + 1;
    let (mut buckets, unit) = (Vec::new(), if total <= 31 { "day" } else if total <= 366 && year.is_none() { "week" } else { "month" });
    if unit == "month" {
        let mut start = from;
        while start <= to {
            let (y, m, _) = civil(start);
            let mut end = start;
            while end < to && (civil(end + 1).0, civil(end + 1).1) == (y, m) {
                end += 1;
            }
            buckets.push(Bucket { from: start, to: end, ms: 0, plays: 0 });
            start = end + 1;
        }
    } else {
        let step = if unit == "day" { 1 } else { 7 };
        let mut end = to;
        while end >= from {
            buckets.push(Bucket { from: (end - step + 1).max(from), to: end, ms: 0, plays: 0 });
            end -= step;
        }
        buckets.reverse();
    }
    for b in &mut buckets {
        for (_, d) in days.range(b.from..=b.to) {
            (b.plays, b.ms) = (b.plays + d.0, b.ms + d.1);
        }
    }

    let (mut hours, mut weekdays, mut sources) = ([0u32; 24], [0u64; 7], [0u64; SOURCES.len()]);
    for p in &plays {
        hours[hour_of(p.at)] += 1;
        weekdays[weekday(day_of(p.at))] += p.ms as u64;
        if let Some(from) = p.source() {
            sources[from] += p.ms as u64;
        }
    }
    let in_span = || days.range(from..=to);
    let busiest = in_span().max_by_key(|(day, d)| (d.0, d.1, **day)).map(|(day, d)| (*day, d.0, d.1));
    // A past year's streaks are that year's own.
    let (streak, best_streak) = match year {
        Some(_) => streaks(&in_span().map(|(d, v)| (*d, *v)).collect(), to),
        None => streaks(&days, today),
    };

    // The song played most in a single day, when that was at least three times.
    let mut per_day: HashMap<(i64, String), (u32, &Play)> = HashMap::new();
    for p in &plays {
        per_day.entry((day_of(p.at), p.song())).or_insert((0, p)).0 += 1;
    }
    let on_repeat = per_day.into_iter().filter(|(_, v)| v.0 >= 3).max_by_key(|((day, _), v)| (v.0, *day)).map(|((day, _), v)| (v.1.clone(), v.0, day));

    // Songs first heard in this span: only told apart when the log began before it.
    let (mut new_songs, mut best_find) = (0, None);
    if first < from {
        let old: HashSet<String> = all.iter().filter(|p| day_of(p.at) < from).map(Play::song).collect();
        let fresh: Vec<&Play> = plays.iter().copied().filter(|p| !old.contains(&p.song())).collect();
        let found = top(&fresh, usize::MAX, |p| Some((p.name.clone(), p.artist.clone())));
        new_songs = found.len() as u32;
        best_find = found.into_iter().max_by_key(|t| (t.plays, t.ms)).map(|t| t.sample);
    }

    let (long, songs): (Vec<&Play>, Vec<&Play>) = plays.iter().copied().partition(|p| p.long());
    let mut mixes = top(&long, 50, |p| Some((p.name.clone(), p.artist.clone())));
    mixes.sort_by(|a, b| b.ms.cmp(&a.ms).then(a.name.cmp(&b.name)));
    let mut ever = [false; SOURCES.len()];
    all.iter().filter_map(Play::source).for_each(|from| ever[from] = true);

    // An artist is shown by their portrait; failing that, by a cover of theirs.
    let mut artists = top(&plays, 48, |p| (!p.artist.is_empty()).then(|| (p.artist.clone(), String::new())));
    for a in &mut artists {
        if let Some((_, Some(face))) = looks.faces.get(&a.name.to_lowercase()) {
            a.art = Some(face.clone());
        }
    }
    Summary {
        from,
        to,
        today,
        time: plays.iter().map(|p| p.ms as u64).sum(),
        plays: plays.len() as u32,
        songs: plays.iter().map(|p| p.song()).collect::<HashSet<_>>().len() as u32,
        artist_count: plays.iter().map(|p| p.artist.to_lowercase()).collect::<HashSet<_>>().len() as u32,
        days_listened: in_span().count() as u32,
        delta: delta(&days, len, today),
        buckets,
        unit,
        artists,
        tracks: top(&songs, 200, |p| Some((p.name.clone(), p.artist.clone()))),
        mixes,
        albums: top(&plays, 48, |p| (!p.album.is_empty()).then(|| (p.album.clone(), p.artist.clone()))),
        hours,
        weekdays,
        sources,
        ever,
        streak,
        best_streak,
        busiest,
        days,
        on_repeat,
        new_songs,
        best_find,
    }
}

// ── A card's rich parts ─────────────────────────────────────────────────────

/// What `rich` reads besides the listens, each kept here and never asked of anyone
/// (so a test gives its own): how far the clock was from UTC at a moment (`offset_at`),
/// the families of sound a listen is known to be of (see `sound_of`), and the fine
/// styles kept of an artist (`genres::of_artist`).
pub(crate) struct Lookups<'a> {
    pub offset_at: &'a dyn Fn(u64) -> i64,
    pub kinds: &'a dyn Fn(&Play) -> Option<[f32; 7]>,
    pub styles: &'a dyn Fn(&str) -> Vec<(String, f32)>,
}

impl Lookups<'static> {
    /// What this PC keeps: its own clock and zone, the families of sound and styles
    /// worked out here already. Nothing is looked up for it.
    pub(crate) fn kept() -> Lookups<'static> {
        Lookups { offset_at: &offset_at, kinds: &sound_of, styles: &styles_kept }
    }
}

/// The families of sound a listen is known to be of here, never looked up: its
/// artist's as worked out already (`dig::artist_families_known`, which noobify works
/// out for each artist as their songs play), else from the styles and genres kept of
/// the artist (Discogs', looked up for party songs alone), else from a file's own
/// genre tag. `None` when nothing here says.
pub(crate) fn sound_of(p: &Play) -> Option<[f32; 7]> {
    let known = |k: [f32; 7]| (k.iter().sum::<f32>() > 0.0).then_some(k);
    if let Some(k) = crate::dig::artist_families_known(&p.artist).and_then(known) {
        return Some(k);
    }
    if let Some(g) = crate::genres::of_artist(&p.artist) {
        let words: Vec<&str> = g.styles.iter().chain(&g.genres).map(|(n, _)| n.as_str()).collect();
        if let Some(k) = known(crate::dig::families_in(&words.join(" \u{b7} "))) {
            return Some(k);
        }
    }
    // (A file's own genre tag: read here, and only its words go anywhere.)
    let tag = crate::local::is_local(&p.uri).then(|| crate::local::entry(&p.uri)).flatten().map(|e| e.genre).unwrap_or_default();
    known(crate::dig::families_in(&tag))
}

fn styles_kept(artist: &str) -> Vec<(String, f32)> {
    crate::genres::of_artist(artist).map(|g| g.styles).unwrap_or_default()
}

/// The local day and hour a moment is at, `off` seconds from UTC.
fn local_day(at: u64, off: i64) -> i64 {
    (at as i64 + off).div_euclid(86_400)
}

fn local_hour(at: u64, off: i64) -> usize {
    ((at as i64 + off).rem_euclid(86_400) / 3600) as usize
}

/// The listens of `all` on the local days `from` to `to`, each day and hour told by
/// the zone's offset at its own moment (`look.offset_at`): a listen that began before
/// midnight is of the day and hour it began in.
pub(crate) fn in_days<'a>(all: &'a [Play], from: i64, to: i64, look: &Lookups) -> Vec<&'a Play> {
    all.iter().filter(|p| (from..=to).contains(&local_day(p.at, (look.offset_at)(p.at)))).collect()
}

/// Where each listen was played from, as a card says it (`Play::source`): a file of
/// the listener's own is "Local files", and nothing more of it.
const SOURCES_SAID: [&str; SOURCES.len()] = ["Spotify", "YouTube", "SoundCloud", "Local files", "Catalogue"];

/// The least listening where it was played from is told of: ten minutes, five plays.
const SOURCES_MS: u64 = 600_000;
const SOURCES_PLAYS: u32 = 5;
/// The least listening whose sound is known for the card to tell its sound: ten
/// listens, and this share of the time.
const SOUND_PLAYS: u32 = 10;
const SOUND_KNOWN: f32 = 0.3;
/// The round counts of plays and hours a card says were reached.
const PLAYS_REACHED: [u64; 8] = [100, 500, 1_000, 5_000, 10_000, 25_000, 50_000, 100_000];
const HOURS_REACHED: [u64; 8] = [10, 50, 100, 250, 500, 1_000, 2_500, 5_000];

/// The most of `parts` by their share, as whole percents adding up to 100 over all of
/// them (`stats_card::percents`), three at most, each 1% or more and the most first.
fn shares(parts: &[(&'static str, u64)]) -> Vec<(&'static str, u8)> {
    let pct = crate::stats_card::percents(&parts.iter().map(|(_, n)| *n).collect::<Vec<_>>());
    let mut out: Vec<(&'static str, u8)> = parts.iter().zip(pct).map(|((name, _), p)| (*name, p)).filter(|(_, p)| *p >= 1).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out.truncate(3);
    out
}

/// What one's own card tells besides its figures, of the listens of `all` on the local
/// days `from` to `to` (`today` among them, or before), each only where there is
/// enough for it to be true (see `stats_card::Rich`).
pub(crate) fn rich(all: &[Play], from: i64, to: i64, today: i64, look: &Lookups) -> crate::stats_card::Rich {
    use crate::stats_card::{Pick, Rhythm, Rich};
    let day = |p: &Play| local_day(p.at, (look.offset_at)(p.at));
    let plays = in_days(all, from, to, look);
    if plays.is_empty() {
        return Rich::default();
    }
    let pick = |p: &Play| Pick { name: p.name.clone(), by: p.artist.clone(), art: p.art.clone() };

    // When in the day: each listen at the hour it began, in the zone as it was then.
    let mut hours = [0u32; 24];
    let mut days: BTreeMap<i64, (u32, u64)> = BTreeMap::new();
    for p in &plays {
        hours[local_hour(p.at, (look.offset_at)(p.at))] += 1;
        let d = days.entry(day(p)).or_default();
        (d.0, d.1) = (d.0 + 1, d.1 + p.ms as u64);
    }
    let rhythm = Rhythm::of(hours, days.len() as u32);

    // Where from, by time, of the listens that say where they are from.
    let mut from_ms = [0u64; SOURCES.len()];
    let mut said = 0;
    for p in &plays {
        if let Some(i) = p.source() {
            from_ms[i] += p.ms as u64;
            said += 1;
        }
    }
    let sources = if said >= SOURCES_PLAYS && from_ms.iter().sum::<u64>() >= SOURCES_MS { shares(&SOURCES_SAID.iter().copied().zip(from_ms).collect::<Vec<_>>()) } else { Vec::new() };

    // The song played most in one day, three times or more (of those tied, the latest).
    let mut per_day: HashMap<(i64, String), (u32, &Play)> = HashMap::new();
    for p in &plays {
        per_day.entry((day(p), p.song())).or_insert((0, p)).0 += 1;
    }
    let on_repeat = per_day.into_iter().filter(|(_, v)| v.0 >= 3).max_by(|(ka, a), (kb, b)| (a.0, ka.0).cmp(&(b.0, kb.0)).then(kb.1.cmp(&ka.1))).map(|((d, _), (n, p))| (pick(p), n, d));

    // A find: a song first heard in the span, played most there, twice or more. Only
    // where the log reaches back before the span: else everything would be new.
    let first = all.iter().map(day).min().unwrap_or(from);
    let find = (first < from)
        .then(|| {
            let old: HashSet<String> = all.iter().filter(|p| day(p) < from).map(Play::song).collect();
            let fresh: Vec<&Play> = plays.iter().copied().filter(|p| !old.contains(&p.song())).collect();
            let found = top(&fresh, usize::MAX, |p| Some((p.name.clone(), p.artist.clone())));
            let new = found.len() as u32;
            let best = found.into_iter().filter(|t| t.plays >= 2).max_by(|a, b| (a.plays, a.ms).cmp(&(b.plays, b.ms)).then(b.name.cmp(&a.name)))?;
            Some((pick(&best.sample), new))
        })
        .flatten();

    // The longest run of days in the span, said when longer than the one now.
    let (now, best) = streaks(&days, today);
    let best_streak = (best >= 3 && best > now).then_some(best);

    // The round counts reached.
    let played = plays.len() as u64;
    let heard_h = plays.iter().map(|p| p.ms as u64).sum::<u64>() / 3_600_000;
    let mut milestones = Vec::new();
    if let Some(n) = PLAYS_REACHED.iter().rev().find(|n| played >= **n) {
        milestones.push(format!("{} plays", crate::catalog::grouped(*n)));
    }
    if let Some(n) = HOURS_REACHED.iter().rev().find(|n| heard_h >= **n) {
        milestones.push(format!("{} hours", crate::catalog::grouped(*n)));
    }

    // The sound: each listen's families (as kept here), by its time, an artist read once.
    let mut kinds_of: HashMap<String, Option<[f32; 7]>> = HashMap::new();
    let (mut family_ms, mut known_ms, mut known_plays, mut all_ms) = ([0f64; 7], 0u64, 0u32, 0u64);
    for p in &plays {
        all_ms += p.ms as u64;
        let key = if crate::local::is_local(&p.uri) { p.uri.clone() } else { p.artist.to_lowercase() };
        let Some(kinds) = *kinds_of.entry(key).or_insert_with(|| (look.kinds)(p)) else { continue };
        let sum: f32 = kinds.iter().map(|k| k.max(0.0)).sum();
        if sum <= 0.0 {
            continue;
        }
        for (f, k) in family_ms.iter_mut().zip(kinds) {
            *f += p.ms as f64 * (k.max(0.0) / sum) as f64;
        }
        known_ms += p.ms as u64;
        known_plays += 1;
    }
    let known = all_ms > 0 && known_plays >= SOUND_PLAYS && known_ms as f32 >= SOUND_KNOWN * all_ms as f32;
    let (dna, coverage) = if known {
        let parts: Vec<(&'static str, u64)> = crate::dig::FAMILIES.iter().copied().zip(family_ms.map(|ms| ms.round() as u64)).collect();
        (shares(&parts).into_iter().filter(|(_, p)| *p >= 5).collect(), ((known_ms * 100) / all_ms) as u8)
    } else {
        (Vec::new(), 0)
    };
    // The fine styles of the artists played most, from what is kept of them, by time.
    let mut styles: Vec<(String, f64)> = Vec::new();
    if known {
        for a in top(&plays, 10, |p| (!p.artist.is_empty()).then(|| (p.artist.clone(), String::new()))) {
            for (name, share) in (look.styles)(&a.name) {
                match styles.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                    Some(s) => s.1 += a.ms as f64 * share as f64,
                    None => styles.push((name, a.ms as f64 * share as f64)),
                }
            }
        }
        styles.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    Rich { rhythm, sources, on_repeat, find, best_streak, milestones, dna, styles: styles.into_iter().take(3).map(|(n, _)| n).collect(), coverage }
}

// ── The page's pieces ───────────────────────────────────────────────────────

/// What a click on the page asks for, done once the page is drawn.
enum Todo {
    Play(Vec<Track>, usize),
    /// An artist's page, found by their name (see `App::stats_find`).
    Artist(String),
    /// An album's page, found by its artist and title.
    Album(String, String),
    /// A day's listens opened or closed; `true` when clicked below where they are
    /// listed, which then scrolls up to them.
    Day(i64, bool),
    /// One of the four figures, to list what it counts (see `App::stats_open`).
    Open(u8),
}

/// A ranked artist's click: their page.
fn artist_todo(t: &Top) -> Todo {
    Todo::Artist(t.name.clone())
}

/// A ranked album's click: its page (an album's `sub` is its artist, see `summarise`).
fn album_todo(t: &Top) -> Todo {
    Todo::Album(t.sub.clone(), t.name.clone())
}

/// What the change in time listened is against, for `span` (see `summarise`).
fn compared_with(span: u16) -> String {
    if span >= 1000 {
        return format!("vs {}", span - 1);
    }
    match SPANS[(span as usize).min(SPANS.len() - 1)] {
        (_, 7) => "vs the week before".to_owned(),
        (_, 365) => "vs the year before".to_owned(),
        (_, 0) => "vs before".to_owned(),
        (name, _) => format!("vs the {name} before"),
    }
}

/// `tracks` without the listens imported with no link to their song (`import:`), which
/// can't be played, and where the clicked one, `at`, is among the rest: None when it is
/// one of those. (By place, not by song: a song heard twice is clicked where it was.)
fn playable(tracks: Vec<Track>, at: usize) -> (Vec<Track>, Option<usize>) {
    let mut from = None;
    let kept: Vec<Track> = tracks
        .into_iter()
        .enumerate()
        .filter(|(_, t)| !t.uri.starts_with("import:"))
        .enumerate()
        .map(|(n, (i, t))| {
            if i == at {
                from = Some(n);
            }
            t
        })
        .collect();
    (kept, from)
}

/// What a click on a ranked name is looked up as (see `App::stats_find`).
enum Look {
    Artist(String),
    /// An album by its artist and title.
    Album(String, String),
}

/// The page `look` opens: the artist's or album's own, when `found` is it (an artist's
/// card, an album's id); else a search for it.
fn page_of(look: Look, found: Option<crate::api::Card>) -> Nav {
    match (look, found) {
        (Look::Artist(_), Some(card)) => Nav::artist(card),
        (Look::Album(..), Some(card)) => Nav::Album(card.id),
        (Look::Artist(name), None) => Nav::Search(name),
        (Look::Album(artist, album), None) => Nav::Search(format!("{artist} {album}")),
    }
}

/// Whether a page looked up for a click on the stats page (`visit`, `find`) is still
/// wanted: Stats is on screen, in the same visit, and nothing was clicked since.
pub(crate) fn still_wanted(nav: Option<&Nav>, now_visit: u64, now_find: u64, visit: u64, find: u64) -> bool {
    matches!(nav, Some(Nav::Stats)) && visit == now_visit && find == now_find
}

/// What plays for a song known by its name (`named`): the catalogue's record of it
/// (`found`), or the song by its name (see `App::play_named`).
fn named_play(named: Track, found: Option<Track>) -> crate::Msg {
    crate::Msg::PlayAll(vec![found.unwrap_or(named)])
}

/// Runs a ranked artist/album lookup for `(visit, find)` and sends the resulting
/// `Msg::StatsGo` navigation message without emitting any toast.
fn send_stats_find(visit: u64, find: u64, look: Look, lookup: impl FnOnce(&Look) -> Option<crate::api::Card>, tx: &std::sync::mpsc::Sender<crate::Msg>) {
    let found = lookup(&look);
    let _ = tx.send(crate::Msg::StatsGo(visit, find, page_of(look, found)));
}

/// The album `artist` put out as `album`: on Spotify when signed in to it, else in the
/// open catalogue; as a search for both names finds it (see `catalog::meant_album`).
fn album_named(api: &crate::api::Api, spotify: bool, artist: &str, album: &str) -> Option<crate::api::Card> {
    let query = format!("{artist} {album}");
    if spotify {
        if let Some(a) = api.search(&query).ok().and_then(|r| crate::catalog::meant_album(&query, &r.albums).cloned()) {
            return Some(a);
        }
    }
    crate::catalog::meant_album(&query, &crate::catalog::albums_found(&query)).cloned()
}

/// A panel that one section sits in.
fn card<R>(ui: &mut Ui, pad: i8, add: impl FnOnce(&mut Ui) -> R) -> R {
    let fill = theme::pal().hover.gamma_multiply(0.55);
    egui::Frame::new()
        .fill(fill)
        .corner_radius(10)
        .inner_margin(egui::Margin::same(pad))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.0).family(theme::bold()).color(theme::pal().text));
}

/// A link at the right end of a row. True when clicked.
fn link(ui: &mut Ui, text: &str) -> bool {
    let mut clicked = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let resp = ui.add(Label::new(RichText::new(text).size(12.5).color(theme::pal().accent)).selectable(false).sense(Sense::click()));
        clicked = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    });
    clicked
}

/// The gap kept between the page's title and a link beside it, and between two links.
const HEADER_GAP: f32 = 16.0;

/// The page's own links, together at the right end of a row in the order given (the
/// last one outermost), a gap between them; where the row is too narrow for both, one
/// goes under the other. They are laid out as one run: each asked for the row's right
/// end on its own (`link`, twice in one row), the second was written over the first.
fn header_links(ui: &mut Ui, texts: [&str; 2]) -> [egui::Response; 2] {
    ui.with_layout(Layout::right_to_left(Align::Center).with_main_wrap(true), |ui| {
        ui.spacing_mut().item_spacing.x = HEADER_GAP;
        let mut one = |text: &str| ui.add(Label::new(RichText::new(text).size(12.5).color(theme::pal().accent)).selectable(false).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand);
        let last = one(texts[1]);
        [one(texts[0]), last]
    })
    .inner
}

/// A section's title, with a link at its right end when there is more to show.
/// True when the link was clicked.
fn title(ui: &mut Ui, text: &str, more: Option<&str>) -> bool {
    let mut clicked = false;
    ui.add_space(24.0);
    ui.horizontal(|ui| {
        heading(ui, text);
        clicked = more.is_some_and(|more| link(ui, more));
    });
    ui.add_space(8.0);
    clicked
}

/// The small label over a figure, and the figure.
fn fact(ui: &Ui, rect: Rect, label: &str, value: &str) {
    let p = theme::pal();
    // (Both in the room given, ending in "…" where it is too narrow: "Longest streak"
    // ran into the next one in a narrow pane.)
    font_in(ui, Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 15.0)), label, FontId::proportional(11.5), p.dim);
    font_in(ui, Rect::from_min_max(pos2(rect.left(), rect.top() + 17.0), rect.max), value, FontId::new(16.0, theme::bold()), p.text);
}

/// What the page's rows need to draw a song's heart, ⋯ and menu (`views::song_chrome`:
/// the same as anywhere a song is listed) and an artist's or an album's short one, and
/// what was picked from them.
struct Rows<'a> {
    liked: &'a dyn Fn(&str) -> bool,
    playlists: &'a [crate::Card],
    /// What was picked for a song.
    picked: Option<crate::views::Picked>,
    /// A page picked from an artist's or an album's menu.
    go: Option<Todo>,
    /// How many lists were drawn before this one: tells one list's rows from another's.
    list: u32,
}

/// What a ranking's rows are, which says what each one's menu has.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ranked {
    Artists,
    Albums,
}

/// The room a song's heart and ⋯ take at the end of its row.
const CHROME: f32 = 60.0;

/// Where a row's ⋯ and, before it, its heart are: at its right end.
fn chrome_spots(row: Rect) -> [Rect; 2] {
    let spot = |back: f32| Rect::from_center_size(pos2(row.right() - back, row.center().y), vec2(28.0, 28.0));
    [spot(20.0), spot(48.0)]
}

/// Whether a listen has a song's heart, ⋯ and menu: not one imported without a link to
/// its song, which nothing can be done with (see `playable`).
fn has_chrome(play: &Play) -> bool {
    !play.uri.starts_with("import:")
}

/// The lines of an artist's or an album's menu on this page, and where each goes. (By
/// name: the listens know no page's id, see `App::stats_find`.)
fn thing_lines(of: Ranked, item: &Top) -> Vec<(crate::songs::SongAction, Todo)> {
    use crate::songs::SongAction as A;
    match of {
        Ranked::Artists => vec![(A::GoToArtist, artist_todo(item))],
        Ranked::Albums => {
            let mut lines = vec![(A::GoToAlbum, album_todo(item))];
            if !item.sub.is_empty() {
                lines.push((A::GoToArtist, Todo::Artist(item.sub.clone())));
            }
            lines
        }
    }
}

impl Rows<'_> {
    /// The next list's number (see `list`).
    fn next(&mut self) -> u32 {
        self.list += 1;
        self.list
    }

    /// A listen's heart and ⋯ at the end of its `row`, and its menu on a right-click.
    fn song(&mut self, ui: &Ui, play: &Play, id: (u32, usize), resp: &egui::Response) {
        if !has_chrome(play) {
            return;
        }
        let t = play.track();
        let [more, heart] = chrome_spots(resp.rect);
        let at = crate::views::Chrome { on: Some(resp), heart: Some(heart), more: Some(more), ..Default::default() };
        if let Some(picked) = crate::views::song_chrome(ui, &crate::entity_menu::Site::on(crate::entity_menu::Surface::Stats), &t, (self.liked)(&t.uri), self.playlists, id, at) {
            self.picked = Some(picked);
        }
    }

    /// An artist's or an album's short menu, on a right-click and on its ⋯ at `more`
    /// (there while the pointer is on it).
    fn thing(&mut self, ui: &Ui, of: Ranked, item: &Top, id: (u32, usize), resp: &egui::Response, more: Rect) {
        let menu = |ui: &mut Ui, go: &mut Option<Todo>| {
            for (a, todo) in thing_lines(of, item) {
                if crate::songs::item(ui, a).clicked() {
                    *go = Some(todo);
                    ui.close();
                }
            }
        };
        let hot = ui.rect_contains_pointer(resp.rect) || resp.context_menu_opened();
        crate::songs::more_of(ui, more, id, hot, "More", |ui| menu(ui, &mut self.go));
        crate::entity_menu::context(resp, |ui| menu(ui, &mut self.go));
    }
}

/// Covers in rows, each with its place, a name and a line under it; as many to a row
/// as fit, and only one row unless `all`. Gives the one that was clicked.
fn tiles(ui: &mut Ui, items: &[Top], round: bool, all: bool, rows: &mut Rows) -> Option<usize> {
    let p = theme::pal();
    let (list, of) = (rows.next(), if round { Ranked::Artists } else { Ranked::Albums });
    let (width, gap) = (ui.available_width(), 14.0);
    let per = (((width + gap) / (124.0 + gap)).floor() as usize).max(2);
    let side = ((width - gap * (per - 1) as f32) / per as f32).floor();
    let shown = items.len().min(if all { 48 } else { per });
    let (tall, deep) = (side + 44.0, shown.div_ceil(per));
    let (area, _) = ui.allocate_exact_size(vec2(width, deep as f32 * tall + (deep.max(1) - 1) as f32 * gap), Sense::hover());
    let mut clicked = None;
    for (i, item) in items.iter().take(shown).enumerate() {
        let at = area.min + vec2((i % per) as f32 * (side + gap), (i / per) as f32 * (tall + gap));
        let cell = Rect::from_min_size(at, vec2(side, tall));
        if !ui.is_rect_visible(cell) {
            continue;
        }
        let resp = ui.interact(cell, ui.scope_id().with(("tile", round, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let art = Rect::from_min_size(cell.min, vec2(side, side)).shrink(if resp.hovered() { 0.0 } else { 2.0 });
        cover(ui, art, item.art.as_deref(), if round { side / 2.0 } else { 8.0 }, &item.name, if round { Kind::Artist } else { Kind::Album });
        // Its place, on a disc at the cover's corner.
        let inset = if round { side * 0.15 } else { 14.0 };
        let badge = art.left_top() + vec2(inset, inset);
        ui.painter().circle_filled(badge, 11.0, p.bg.gamma_multiply(0.92));
        ui.painter().text(badge, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::monospace(11.0), p.text);
        let words = Rect::from_min_max(pos2(cell.left() + 2.0, cell.top() + side + 7.0), cell.max);
        text_in(ui, words.with_max_y(words.top() + 18.0), &item.name, 13.0, p.text);
        let under = if item.sub.is_empty() { count(item.plays, "play") } else { item.sub.clone() };
        text_in(ui, words.with_min_y(words.top() + 19.0), &under, 11.5, p.dim);
        let resp = resp.on_hover_text(format!("{} · {}", count(item.plays, "play"), length(item.ms)));
        // Its ⋯, on a disc at the cover's other corner.
        let corner = Rect::from_center_size(pos2(art.right() - inset, art.top() + inset), vec2(24.0, 24.0));
        if ui.rect_contains_pointer(cell) || crate::songs::more_open(ui, (list, i)) {
            ui.painter().circle_filled(corner.center(), 12.0, p.bg.gamma_multiply(0.92));
        }
        rows.thing(ui, of, item, (list, i), &resp, corner);
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Ranked rows, `first` being the place of the first one. Each row's tint is as wide
/// as its share of `most`: of time listened when `by_time`, else of the ranking's
/// score. `round` is for artists. Gives the place (from 0) clicked.
fn ranked_rows(ui: &mut Ui, items: &[Top], first: usize, most: f32, by_time: bool, round: bool, rows: &mut Rows) -> Option<usize> {
    let p = theme::pal();
    let mut clicked = None;
    let list = rows.next();
    // Each row's plays and time, at its end: as wide as the widest of them says, and
    // only where the names keep `TITLE_LEAST` beside it (they were written over by it,
    // a fixed 150 short of the widest, and starved to a few letters in two columns).
    // Without the room, they are said on hover.
    let stat = |item: &Top| format!("{} · {}", count(item.plays, "play"), length(item.ms));
    let stat_w = items.iter().map(|item| ui.painter().layout_no_wrap(stat(item), FontId::monospace(11.5), p.dim).size().x).fold(0.0, f32::max);
    let chrome = if round { CHROME / 2.0 } else { CHROME };
    let room = ranked_stat_room(ui.available_width(), stat_w, chrome);
    for (i, item) in items.iter().enumerate() {
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        if !ui.is_rect_visible(row) {
            continue;
        }
        let part = if by_time { item.ms as f32 } else { item.score } / most.max(f32::EPSILON);
        let share = Rect::from_min_size(row.min, vec2(row.width() * part.min(1.0), row.height())).shrink2(vec2(0.0, 2.0));
        ui.painter().rect_filled(row.shrink2(vec2(0.0, 2.0)), 6.0, p.text.gamma_multiply(if resp.hovered() { 0.09 } else { 0.04 }));
        ui.painter().rect_filled(share, 6.0, p.accent.gamma_multiply(0.12));
        let inner = row.shrink2(vec2(8.0, 6.0));
        ui.painter().text(pos2(inner.left() + 10.0, inner.center().y), Align2::CENTER_CENTER, (first + i).to_string(), FontId::monospace(12.0), p.dim);
        let art = Rect::from_min_size(pos2(inner.left() + 26.0, inner.top()), vec2(inner.height(), inner.height()));
        cover(ui, art, item.art.as_deref(), if round { inner.height() / 2.0 } else { 5.0 }, &item.name, if round { Kind::Artist } else { Kind::Album });
        // (A song's heart and ⋯, or an artist's ⋯, end the row: see `Rows`.)
        let words = Rect::from_min_max(pos2(art.right() + 10.0, inner.top()), pos2(inner.right() - room - chrome, inner.bottom()));
        if item.sub.is_empty() {
            text_in(ui, words.shrink2(vec2(0.0, 9.0)), &item.name, 13.5, p.text);
        } else {
            text_in(ui, words.with_max_y(inner.center().y), &item.name, 13.5, p.text);
            text_in(ui, words.with_min_y(inner.center().y), &item.sub, 11.5, p.dim);
        }
        let resp = if room > 0.0 {
            ui.painter().text(inner.right_center() - vec2(chrome, 0.0), Align2::RIGHT_CENTER, stat(item), FontId::monospace(11.5), p.dim);
            resp
        } else {
            resp.on_hover_text(stat(item))
        };
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        if round {
            rows.thing(ui, Ranked::Artists, item, (list, i), &resp, chrome_spots(row)[0]);
        } else {
            rows.song(ui, &item.sample, (list, i), &resp);
        }
        if resp.clicked() {
            clicked = Some(first + i - 1);
        }
    }
    clicked
}

/// The least a ranked row's names keep beside its plays and time.
const TITLE_LEAST: f32 = 120.0;
/// The gap between a ranked row's names and its plays and time.
const STAT_GAP: f32 = 12.0;

/// How much of a ranked row `width` wide its plays and time take (`stat_w` the widest
/// of them, `chrome` the heart and ⋯ after them): all they need and a gap, where the
/// names keep `TITLE_LEAST` beside them; else none, and they are not written.
fn ranked_stat_room(width: f32, stat_w: f32, chrome: f32) -> f32 {
    // (The row's padding, its place and its cover before the names: see `ranked_rows`.)
    let names = width - 16.0 - 26.0 - 38.0 - 10.0 - chrome;
    if names - stat_w - STAT_GAP >= TITLE_LEAST { stat_w + STAT_GAP } else { 0.0 }
}

/// Ranked rows in two columns when there is room for them.
fn ranked(ui: &mut Ui, items: &[Top], by_time: bool, round: bool, rows: &mut Rows) -> Option<usize> {
    let most = items.iter().map(|t| if by_time { t.ms as f32 } else { t.score }).fold(0.0, f32::max);
    if ui.available_width() >= 720.0 && items.len() > 1 {
        let half = items.len().div_ceil(2);
        let mut clicked = None;
        ui.columns(2, |cols| {
            clicked = ranked_rows(&mut cols[0], &items[..half], 1, most, by_time, round, rows);
            clicked = clicked.or(ranked_rows(&mut cols[1], &items[half..], half + 1, most, by_time, round, rows));
        });
        clicked
    } else {
        ranked_rows(ui, items, 1, most, by_time, round, rows)
    }
}

/// Listens one to a row: when, the cover, the song, how long it was heard for. With
/// `dated` the day is named too. Gives the row clicked.
fn listen_rows(ui: &mut Ui, heard: &[&Play], today: i64, dated: bool, rows: &mut Rows) -> Option<usize> {
    let p = theme::pal();
    let list = rows.next();
    let when_of = |play: &Play| {
        let time = time_name((play.at as i64 + offset()).rem_euclid(86_400));
        if dated { format!("{}  {time}", match today - day_of(play.at) { 0 => "Today".to_owned(), 1 => "Yesterday".to_owned(), _ => short_day(day_of(play.at), today) }) } else { time }
    };
    // The times' column as wide as its widest ("Yesterday  11:45 PM" ran into the
    // covers in a fixed one), and each listen's length after the song where the song
    // keeps `TITLE_LEAST` beside it: else said on hover.
    let wide = |text: String| ui.painter().layout_no_wrap(text, FontId::monospace(11.5), p.dim).size().x;
    let gutter = heard.iter().map(|play| wide(when_of(play))).fold(0.0, f32::max) + 14.0;
    let long_w = heard.iter().map(|play| wide(length(play.ms as u64))).fold(0.0, f32::max) + STAT_GAP;
    let mut clicked = None;
    for (i, play) in heard.iter().enumerate() {
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        if !ui.is_rect_visible(row) {
            continue;
        }
        if resp.hovered() {
            ui.painter().rect_filled(row, 6.0, p.text.gamma_multiply(0.06));
        }
        let inner = row.shrink2(vec2(8.0, 5.0));
        let art = Rect::from_min_size(pos2(inner.left() + gutter, inner.top()), vec2(inner.height(), inner.height()));
        font_in(ui, inner.with_max_x(art.left() - 6.0), &when_of(play), FontId::monospace(11.5), p.dim);
        cover(ui, art, play.art.as_deref(), 4.0, &play.name, Kind::Album);
        let names = inner.right() - CHROME - art.right() - 10.0;
        let long_room = if names - long_w >= TITLE_LEAST { long_w } else { 0.0 };
        let words = Rect::from_min_max(pos2(art.right() + 10.0, inner.top()), pos2(inner.right() - long_room - CHROME, inner.bottom()));
        text_in(ui, words.with_max_y(inner.center().y), &play.name, 13.0, p.text);
        text_in(ui, words.with_min_y(inner.center().y), &play.artist, 11.5, p.dim);
        let resp = if long_room > 0.0 {
            ui.painter().text(inner.right_center() - vec2(CHROME, 0.0), Align2::RIGHT_CENTER, length(play.ms as u64), FontId::monospace(11.5), p.dim);
            resp
        } else {
            resp.on_hover_text(length(play.ms as u64))
        };
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        rows.song(ui, play, (list, i), &resp);
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// The days there was listening on, newest first: each with its listens, its time and
/// a bar for its share of the busiest. Gives the day clicked.
fn day_rows(ui: &mut Ui, s: &Summary) -> Option<i64> {
    let p = theme::pal();
    let most = s.days.range(s.from..=s.to).map(|(_, d)| d.1).max().unwrap_or(0).max(1);
    let mut clicked = None;
    for (day, (plays, ms)) in s.days.range(s.from..=s.to).rev().take(366) {
        let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        if !ui.is_rect_visible(row) {
            continue;
        }
        if resp.hovered() {
            ui.painter().rect_filled(row, 6.0, p.text.gamma_multiply(0.06));
        }
        let inner = row.shrink2(vec2(8.0, 0.0));
        ui.painter().text(inner.left_center(), Align2::LEFT_CENTER, day_title(*day, s.today), FontId::proportional(13.0), p.text);
        ui.painter().text(inner.right_center(), Align2::RIGHT_CENTER, format!("{} · {}", count(*plays, "play"), length(*ms)), FontId::monospace(11.5), p.dim);
        let track = Rect::from_min_max(pos2(inner.left() + 130.0, inner.center().y - 2.5), pos2(inner.right() - 170.0, inner.center().y + 2.5));
        if track.width() > 40.0 {
            ui.painter().rect_filled(track, 2.5, p.text.gamma_multiply(0.08));
            ui.painter().rect_filled(track.with_max_x(track.left() + track.width() * (*ms as f32 / most as f32)), 2.5, p.accent.gamma_multiply(0.7));
        }
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            clicked = Some(*day);
        }
    }
    clicked
}

/// Listening over the span: one bar for each day, week or month, against a scale of
/// hours, with the average of the days (weeks, months) there was listening marked.
/// Pointing at a bar names it; a day's bar opens that day.
fn bars(ui: &mut Ui, s: &Summary, open: Option<i64>, todo: &mut Option<Todo>) {
    let p = theme::pal();
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 176.0), Sense::hover());
    // Room for the scale at the left, the caption above and the dates below.
    let chart = Rect::from_min_max(pos2(area.left() + 44.0, area.top() + 24.0), pos2(area.right(), area.bottom() - 20.0));
    let mut caption = Rect::from_min_max(area.left_top(), pos2(area.right(), chart.top()));
    let most = s.buckets.iter().map(|b| b.ms).max().unwrap_or(0).max(1);
    // The scale's step: the smallest round one that needs no more than four lines.
    const STEPS: [u64; 12] = [5, 10, 15, 30, 60, 120, 180, 240, 360, 720, 1440, 2880];
    let step_ms = STEPS.iter().map(|min| min * 60_000).find(|ms| most.div_ceil(*ms) <= 4).unwrap_or(most.div_ceil(4));
    let top = most.div_ceil(step_ms) * step_ms;
    let y_of = |ms: u64| chart.bottom() - chart.height() * (ms as f32 / top as f32);
    for line in 0..=top / step_ms {
        let (ms, y) = (line * step_ms, y_of(line * step_ms));
        ui.painter().hline(chart.x_range(), y, Stroke::new(1.0, p.border.gamma_multiply(if line == 0 { 1.0 } else { 0.35 })));
        if line > 0 {
            ui.painter().text(pos2(chart.left() - 8.0, y), Align2::RIGHT_CENTER, length(ms).replace(" min", "m").replace(" h", "h"), FontId::monospace(10.5), p.dim);
        }
    }
    let step = chart.width() / s.buckets.len().max(1) as f32;
    let inset = (step * 0.18).clamp(0.5, 5.0);
    let named = |b: &Bucket| if b.from == b.to { day_title(b.from, s.today) } else { format!("{} – {}", short_day(b.from, s.today), short_day(b.to, s.today)) };
    let (mut said, mut label_end) = (None, f32::MIN);
    let mut drawn = Vec::new();
    for (i, b) in s.buckets.iter().enumerate() {
        let x = chart.left() + step * i as f32;
        let column = Rect::from_min_max(pos2(x, chart.top()), pos2(x + step, chart.bottom()));
        let resp = ui.interact(column, ui.scope_id().with(("bar", i)), if s.unit == "day" { Sense::click() } else { Sense::hover() });
        let lit = resp.hovered() || (b.from == b.to && open == Some(b.from));
        if resp.hovered() {
            ui.painter().rect_filled(column, 3.0, p.text.gamma_multiply(0.05));
            said = Some(format!("{}  ·  {}  ·  {}", named(b), length(b.ms), count(b.plays, "play")));
        }
        if b.ms > 0 {
            let bar = Rect::from_min_max(pos2(x + inset, y_of(b.ms).min(chart.bottom() - 2.0)), pos2(x + step - inset, chart.bottom()));
            let round = (bar.width() * 0.3).min(4.0) as u8;
            drawn.push(bar);
            ui.painter().rect_filled(bar, egui::CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, if lit { p.accent } else { p.accent.gamma_multiply(0.72) });
        } else {
            // A day with nothing played still has its place on the line.
            ui.painter().circle_filled(pos2(column.center().x, chart.bottom() - 4.0), 1.2, p.text.gamma_multiply(0.18));
        }
        // Under the bars: each day of a week, each Monday of a month, each month beyond.
        let (y, m, _) = civil(b.from);
        let label = match s.unit {
            "day" if s.buckets.len() <= 7 => Some(if b.from == s.today { "Today".to_owned() } else { WEEKDAYS[weekday(b.from)].to_owned() }),
            "day" => (weekday(b.from) == 0).then(|| short_day(b.from, s.today)),
            "week" => (i == 0 || civil(s.buckets[i - 1].from).1 != m).then(|| MONTHS[m as usize - 1].to_owned()),
            _ => Some(if m == 1 || i == 0 { format!("{} {y}", MONTHS[m as usize - 1]) } else { MONTHS[m as usize - 1].to_owned() }),
        };
        if let Some(label) = label {
            let at = pos2(column.center().x, area.bottom());
            let wide = label.len() as f32 * 6.2;
            if at.x - wide / 2.0 > label_end + 8.0 && at.x + wide / 2.0 <= area.right() {
                ui.painter().text(at, Align2::CENTER_BOTTOM, &label, FontId::proportional(10.5), if lit { p.text } else { p.dim });
                label_end = at.x + wide / 2.0;
            }
        }
        if s.unit == "day" && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && b.plays > 0 {
            *todo = Some(Todo::Day(b.from, false));
        }
    }
    // The average, where it says something: over more than one bar with listening.
    let heard: Vec<u64> = s.buckets.iter().map(|b| b.ms).filter(|ms| *ms > 0).collect();
    if heard.len() > 1 {
        let mean = heard.iter().sum::<u64>() / heard.len() as u64;
        let y = y_of(mean);
        ui.painter().add(egui::Shape::dashed_line(&[pos2(chart.left(), y), pos2(chart.right(), y)], Stroke::new(1.0, p.accent2.gamma_multiply(0.8)), 4.0, 4.0));
        // Its label on the line at the right, or, where a bar stands there, above
        // the chart beside the caption (which then ends short of it).
        let words = ui.painter().layout_no_wrap(format!("Average {}", length(mean)), FontId::proportional(10.5), p.accent2);
        let at = average_label(area, chart, y, words.size(), &drawn);
        caption.set_right(caption_end(at, chart, caption.right()));
        ui.painter().galley(at.min, words, p.accent2);
    }
    // (Its hint only where all of it fits in the caption's room, which ends short of
    // the "Average …" label when that is beside it: see `chart_caption`.)
    let said = said.unwrap_or_else(|| chart_caption(s.unit, |words| ui.painter().layout_no_wrap(words.to_owned(), FontId::proportional(11.5), p.dim).size().x <= caption.width()));
    ui.painter().with_clip_rect(caption).text(area.left_top(), Align2::LEFT_TOP, said, FontId::proportional(11.5), p.dim);
}

/// Whether the page's title has its links beside it, at the row's right end: when all
/// fit in the page's `width` with a gap before each. Else the links have a row of
/// their own.
fn header_beside(width: f32, title: f32, links: &[f32]) -> bool {
    title + links.iter().map(|link| HEADER_GAP + link).sum::<f32>() <= width
}

/// What the chart says above itself while no bar is pointed at: what its bars are,
/// and for days the hint that one can be clicked, where all of it `fits`. Without the
/// room the hint goes, whole: it was cut off mid-word ("click a") right against the
/// "Average …" label, the two reading as one line.
fn chart_caption(unit: &str, fits: impl Fn(&str) -> bool) -> String {
    let what = format!("Listening time per {unit}");
    let hinted = format!("{what}  ·  click a day to see what you played");
    if unit == "day" && fits(&hinted) { hinted } else { what }
}

/// Where the chart's caption ends, the "Average …" label written at `at`: short of
/// the label wherever any of it is in the caption's band above the chart (above the
/// chart beside the caption, or on a line so near the chart's top that the label
/// over it reaches up into the band), else at `right`.
fn caption_end(at: Rect, chart: Rect, right: f32) -> f32 {
    if at.top() < chart.top() { right.min(at.left() - 12.0) } else { right }
}

/// Where the chart's "Average …" label (`size`) is written: on the average's line
/// (at `y`) at the chart's right end, as long as no bar stands there; else above the
/// chart at the right, level with the caption, clear of every bar. (On the line it
/// was written across the bars of a chart whose last days were its busiest.)
fn average_label(area: Rect, chart: Rect, y: f32, size: egui::Vec2, bars: &[Rect]) -> Rect {
    let on_line = Rect::from_min_max(pos2(chart.right() - size.x, y - 3.0 - size.y), pos2(chart.right(), y - 3.0));
    if bars.iter().any(|bar| bar.intersects(on_line.expand(2.0))) { Rect::from_min_size(pos2(chart.right() - size.x, area.top()), size) } else { on_line }
}

/// The room a share's percentage takes at the end of its row.
const SHARE_PCT: f32 = 44.0;

/// Whether a share's row `width` wide has its note (`note_w` wide) beside its name
/// (`name_w`), a gap between and the percentage after.
fn share_row_noted(width: f32, name_w: f32, note_w: f32) -> bool {
    name_w + 10.0 + note_w + SHARE_PCT <= width
}

/// Whether the listening clock has the day's parts beside its dial, in a card `width`
/// wide: on a 12-hour clock, where the dial and the parts' notes ("12 PM – 5 PM") are
/// wider, only from 475.
fn clock_beside(width: f32, twelve: bool) -> bool {
    width >= if twelve { 475.0 } else { 400.0 }
}

/// A named share of the whole: its name, a note, a percentage and a bar.
fn share_row(ui: &mut Ui, name: &str, note: &str, share: f32, lead: bool) {
    let p = theme::pal();
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    // The note only where it and the name both fit, the name never under it ("Afternoon"
    // ran into "12 PM – 5 PM" on a 12-hour clock): else the note is said on hover.
    let wide = |text: &str, font: FontId| ui.painter().layout_no_wrap(text.to_owned(), font, p.dim).size().x;
    let note_w = wide(note, FontId::monospace(10.5));
    let noted = share_row_noted(row.width(), wide(name, FontId::proportional(13.0)), note_w);
    let name_end = if noted { row.right() - SHARE_PCT - note_w - 10.0 } else { row.right() - SHARE_PCT };
    text_in(ui, Rect::from_min_max(pos2(row.left(), row.top() + 2.0), pos2(name_end, row.top() + 20.0)), name, 13.0, p.text);
    ui.painter().text(row.right_top() + vec2(0.0, 5.0), Align2::RIGHT_TOP, format!("{}%", (share * 100.0).round()), FontId::monospace(12.0), p.text);
    if noted {
        ui.painter().text(pos2(row.right() - SHARE_PCT, row.top() + 6.0), Align2::RIGHT_TOP, note, FontId::monospace(10.5), p.dim);
    } else {
        resp.on_hover_text(note);
    }
    let track = Rect::from_min_max(pos2(row.left(), row.top() + 26.0), pos2(row.right(), row.top() + 31.0));
    ui.painter().rect_filled(track, 2.5, p.text.gamma_multiply(0.10));
    ui.painter().rect_filled(track.with_max_x(track.left() + track.width() * share), 2.5, if lead { p.accent } else { p.accent.gamma_multiply(0.55) });
}

/// The listening clock: a bar for each hour around a dial, midnight at the top, with
/// the busiest hour named in the middle; then how the day splits into its four parts.
fn clock(ui: &mut Ui, hours: &[u32; 24]) {
    let p = theme::pal();
    let most = hours.iter().copied().max().unwrap_or(0).max(1);
    let peak = hours.iter().position(|h| *h == most).unwrap_or(0);
    let turn = |h: usize| {
        let a = h as f32 / 24.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        vec2(a.cos(), a.sin())
    };
    let dial = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(if twelve_hour() { 236.0 } else { 208.0 }, 208.0), Sense::hover());
        let (c, inner, outer) = (rect.center(), 44.0, 86.0);
        ui.painter().circle_stroke(c, inner - 5.0, Stroke::new(1.0, p.border));
        for (h, heard) in hours.iter().enumerate() {
            let dir = turn(h);
            let reach = inner + ((outer - inner) * (*heard as f32 / most as f32)).max(3.0);
            let ink = if *heard == 0 { p.text.gamma_multiply(0.12) } else if h == peak { p.accent } else { p.accent.gamma_multiply(0.5) };
            ui.painter().line_segment([c + dir * inner, c + dir * if *heard == 0 { inner + 2.0 } else { reach }], Stroke::new(5.0, ink));
        }
        for (h, side) in [(0, Align2::CENTER_BOTTOM), (6, Align2::LEFT_CENTER), (12, Align2::CENTER_TOP), (18, Align2::RIGHT_CENTER)] {
            ui.painter().text(c + turn(h) * (outer + 5.0), side, hour_name(h, true), FontId::monospace(10.5), p.dim);
        }
        ui.painter().text(c - vec2(0.0, 9.0), Align2::CENTER_CENTER, "Peak", FontId::proportional(11.0), p.dim);
        ui.painter().text(c + vec2(0.0, 8.0), Align2::CENTER_CENTER, hour_name(peak, false), FontId::new(16.0, theme::bold()), p.text);
    };
    let part = |h: usize| match h {
        5..=11 => 0,
        12..=16 => 1,
        17..=21 => 2,
        _ => 3,
    };
    let split = |ui: &mut Ui| {
        let total = hours.iter().sum::<u32>().max(1);
        let mut sums = [0u32; 4];
        for (h, heard) in hours.iter().enumerate() {
            sums[part(h)] += heard;
        }
        for (i, (name, from, to)) in [("Morning", 5, 12), ("Afternoon", 12, 17), ("Evening", 17, 22), ("Night", 22, 5)].iter().enumerate() {
            share_row(ui, name, &format!("{} – {}", hour_name(*from, true), hour_name(*to, true)), sums[i] as f32 / total as f32, part(peak) == i);
        }
    };
    if clock_beside(ui.available_width(), twelve_hour()) {
        ui.horizontal(|ui| {
            dial(ui);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.add_space(22.0);
                split(ui);
            });
        });
    } else {
        ui.vertical_centered(dial);
        split(ui);
    }
}

/// Time listened on each day of the week, as seven bars.
fn week(ui: &mut Ui, weekdays: &[u64; 7]) {
    let p = theme::pal();
    let most = weekdays.iter().copied().max().unwrap_or(0).max(1);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
    let step = area.width() / 7.0;
    for (i, ms) in weekdays.iter().enumerate() {
        let column = Rect::from_min_max(pos2(area.left() + step * i as f32, area.top()), pos2(area.left() + step * (i + 1) as f32, area.bottom()));
        let resp = ui.interact(column, ui.scope_id().with(("weekday", i)), Sense::hover());
        let floor = area.bottom() - 16.0;
        let tall = ((floor - area.top()) * (*ms as f32 / most as f32)).max(2.0);
        let bar = Rect::from_min_max(pos2(column.left() + 3.0, floor - tall), pos2(column.right() - 3.0, floor));
        ui.painter().rect_filled(bar, 3.0, if *ms == most { p.accent } else { p.accent.gamma_multiply(if resp.hovered() { 0.8 } else { 0.5 }) });
        ui.painter().text(pos2(column.center().x, area.bottom()), Align2::CENTER_BOTTOM, WEEKDAYS[i], FontId::proportional(11.0), if *ms == most { p.text } else { p.dim });
        resp.on_hover_text(format!("{}s: {}", ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][i], length(*ms)));
    }
}

/// A square for each day, a column a week, darker the more was played that day.
/// Pointing at one names it, clicking opens it.
fn calendar(ui: &mut Ui, s: &Summary, todo: &mut Option<Todo>) {
    let p = theme::pal();
    let (width, gap) = (ui.available_width(), 3.0);
    // No more weeks than fit at a size a square can still be pointed at.
    let fit = ((width + gap) / (8.0 + gap)).floor() as i64;
    let monday = |day: i64| day - weekday(day) as i64;
    let weeks = ((monday(s.to) - monday(s.from)) / 7 + 1).min(53).min(fit).max(1);
    let size = ((width + gap) / weeks as f32 - gap).min(15.0).floor();
    let start = monday(s.to) - (weeks - 1) * 7;
    let most = s.days.range(start.max(s.from)..=s.to).map(|(_, d)| d.0).max().unwrap_or(0).max(1);
    let (area, _) = ui.allocate_exact_size(vec2(width, 7.0 * (size + gap) - gap + 16.0), Sense::hover());
    for day in start.max(s.from)..=s.to {
        let cell = Rect::from_min_size(area.min + vec2(((day - start) / 7) as f32 * (size + gap), weekday(day) as f32 * (size + gap)), vec2(size, size));
        let heard = s.days.get(&day).copied().unwrap_or_default();
        let level = (heard.0 as f32 * 4.0 / most as f32).ceil() as usize;
        let ink = if heard.0 == 0 { p.text.gamma_multiply(0.07) } else { p.accent.gamma_multiply([0.3, 0.3, 0.5, 0.75, 1.0][level.min(4)]) };
        ui.painter().rect_filled(cell, 2.5, ink);
        let resp = ui.interact(cell.expand(gap / 2.0), ui.scope_id().with(("day", day)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_stroke(cell, 2.5, Stroke::new(1.0, p.text), egui::StrokeKind::Outside);
        }
        let about = if heard.0 == 0 { format!("{}: nothing played", day_title(day, s.today)) } else { format!("{}: {} · {}", day_title(day, s.today), count(heard.0, "play"), length(heard.1)) };
        if resp.on_hover_text(about).clicked() && heard.0 > 0 {
            *todo = Some(Todo::Day(day, true));
        }
    }
    ui.painter().text(area.left_bottom(), Align2::LEFT_BOTTOM, short_day(start.max(s.from), s.today), FontId::proportional(11.0), p.dim);
    ui.painter().text(pos2(area.left() + weeks as f32 * (size + gap) - gap, area.bottom()), Align2::RIGHT_BOTTOM, if s.to == s.today { "Today".to_owned() } else { short_day(s.to, s.today) }, FontId::proportional(11.0), p.dim);
}

/// One highlight: a cover, a small label, what it is and a line about it.
fn highlight(ui: &mut Ui, label: &str, play: Option<&Play>, name: &str, line: &str) -> bool {
    let p = theme::pal();
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(row, 8.0, p.text.gamma_multiply(0.06));
    }
    let inner = row.shrink(8.0);
    let art = Rect::from_min_size(inner.min, vec2(inner.height(), inner.height()));
    cover(ui, art, play.and_then(|p| p.art.as_deref()), 6.0, name, Kind::Album);
    let words = Rect::from_min_max(pos2(art.right() + 12.0, inner.top()), inner.max);
    ui.painter().text(words.left_top(), Align2::LEFT_TOP, label.to_uppercase(), FontId::monospace(10.5), p.accent);
    text_in(ui, Rect::from_min_max(pos2(words.left(), words.top() + 15.0), pos2(words.right(), words.top() + 35.0)), name, 14.0, p.text);
    text_in(ui, words.with_min_y(words.top() + 35.0), line, 11.5, p.dim);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Whether a song `dur_ms` long, heard for `heard_ms`, that starts over has come round
/// on Repeat one: heard nine tenths of it, or (blended into itself over the crossfade
/// asked for, `crossfade_ms`, never more than a third of it: see
/// `player::effective_crossfade_ms`) all but that and a moment more.
pub(crate) fn came_round(heard_ms: u32, dur_ms: u32, crossfade_ms: u32) -> bool {
    if dur_ms == 0 {
        return false;
    }
    let blended = dur_ms.saturating_sub(crossfade_ms.min(dur_ms / 3) + 2_000);
    heard_ms >= (dur_ms * 9 / 10).min(if crossfade_ms > 0 { blended } else { u32::MAX })
}

/// The span and the day a summary is of.
type Of = (u16, i64);

/// What the stats page shows, and the reading of the log asked of a worker to show
/// next: the log is read, dressed and added up off the window's thread (years of
/// listening take a third of a second), and what was last added up stays on screen
/// until the new summary is in.
#[derive(Default)]
pub(crate) struct Board {
    /// The summary on screen: what it is of, and the listening it was made from.
    shown: Option<(Of, Rc<Summary>, Rc<Vec<Play>>)>,
    /// The reading not yet answered: its number, and what it is of. One at a time.
    asked: Option<(u64, Of)>,
    asks: u64,
}

impl Board {
    /// Whether to read the log now for a summary of `of`: `due` (the log changed, or
    /// was never read) or `of` is not what is shown, and no reading is still out. The
    /// reading's number, to answer it by.
    fn ask(&mut self, due: bool, of: Of) -> Option<u64> {
        if self.asked.is_some() || !(due || self.shown.as_ref().is_none_or(|(shown, ..)| *shown != of)) {
            return None;
        }
        self.asks += 1;
        self.asked = Some((self.asks, of));
        Some(self.asks)
    }

    /// A reading's answer: shown from now on, unless it is not the one waited for.
    pub(crate) fn answer(&mut self, n: u64, of: Of, plays: Vec<Play>, sum: Summary) -> bool {
        if self.asked != Some((n, of)) {
            return false;
        }
        self.asked = None;
        self.shown = Some((of, Rc::new(sum), Rc::new(plays)));
        true
    }

    /// The listening the summary on screen was made from (none before the first).
    pub(crate) fn plays(&self) -> Rc<Vec<Play>> {
        self.shown.as_ref().map(|(_, _, plays)| plays.clone()).unwrap_or_default()
    }
}

/// The log as the page shows it for one span and day: each listen dressed with what
/// the catalogue knows (see `Looks::dress`), and added up (see `summarise`). The slow
/// part of the page, run on a worker (see `Board`).
fn read_for(mut plays: Vec<Play>, looks: &Looks, dress: bool, span: u16, today: i64) -> (Vec<Play>, Summary) {
    if dress {
        plays.iter_mut().for_each(|p| looks.dress(p));
    }
    let sum = summarise(&plays, looks, span, today);
    (plays, sum)
}

/// The span of one's own stats card that a span of the page (`App::stats_span`) is,
/// where the card has it: the last 30 days, or all time. (Others leave it as it was.)
fn card_span(span: u16) -> Option<crate::stats_card::Span> {
    match SPANS.get(span as usize).map(|(_, days)| *days) {
        Some(30) => Some(crate::stats_card::Span::Month),
        Some(0) => Some(crate::stats_card::Span::AllTime),
        _ => None,
    }
}

/// What the page is drawn from: the summary for its span (`span`, as `App::stats_span`
/// has it) and day, the listens it was added up from, the years there is listening
/// from, and what is open on it (see the `App::stats_*` fields).
struct PageIn<'a> {
    s: &'a Summary,
    all: &'a [Play],
    today: i64,
    span: u16,
    years: &'a [u16],
    open_day: Option<i64>,
    more: u8,
    opened: u8,
    jump: bool,
}

/// The page, `width` wide: its header, its figures and everything under them. What was
/// done on it: a thing to do, a span picked, a ranking's "See all" flipped, Import.
fn page(ui: &mut Ui, width: f32, v: &PageIn, rows: &mut Rows) -> (Option<Todo>, Option<u16>, Option<u8>, Option<()>) {
    let p = theme::pal();
    let PageIn { s, all, today, span, years, open_day, more, opened, jump } = *v;
    let (mut todo, mut pick, mut flip, mut import) = (None, None, None, None);
    'page: {
        ui.set_width(width);
        ui.add_space(6.0);
        let name = if span >= 1000 { format!("Your {span}") } else { "Your listening".to_owned() };
        // (Import: the same picker as Settings' Import, Spotify's export, its
        // .zip or its listening history files, among what it takes. Share:
        // their stats card, to copy or save as a picture.)
        const LINKS: [&str; 2] = ["Import history…", "Share my stats card"];
        // In a narrow pane (the library and the queue both open in a small
        // window) the links go on a row of their own under the title: at the
        // row's right end they were written over the title's last letters.
        let wide = |words: &str, font: FontId| ui.painter().layout_no_wrap(words.to_owned(), font, p.text).size().x;
        let beside = header_beside(width, wide(&name, FontId::new(26.0, theme::bold())), &LINKS.map(|l| wide(l, FontId::proportional(12.5))));
        let mut links = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).size(26.0).family(theme::bold()).color(p.text));
            if beside {
                links = Some(header_links(ui, LINKS));
            }
        });
        let [wants_import, wants_share] = links.unwrap_or_else(|| ui.horizontal(|ui| header_links(ui, LINKS)).inner);
        if wants_import.clicked() {
            import = Some(());
        }
        if wants_share.clicked() {
            // (Over the span picked here, where the card has it: the last 30 days, or all.)
            crate::member_stats::open_own(ui.ctx(), card_span(span));
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (i, (name, _)) in SPANS.iter().enumerate() {
                if chip(ui, name, span as usize == i) {
                    pick = Some(i as u16);
                }
            }
            // A year of its own for each one there is listening from.
            if years.len() > 1 || years.first().is_some_and(|y| *y as i64 != civil(today).0) {
                ui.add_space(8.0);
                for year in years {
                    if chip(ui, &year.to_string(), span == *year) {
                        pick = Some(*year);
                    }
                }
            }
        });
        ui.add_space(12.0);

        // The total, how it compares with the time before, and the chart.
        let cold = s.plays < COLD_START;
        card(ui, 16, |ui| {
            // The span's days at the right; under it in a pane too narrow for both,
            // where the two were written over each other.
            let days = format!("{} – {}", short_day(s.from, today), short_day(s.to, today));
            let both = ui.painter().layout_no_wrap("Time listened".to_owned(), FontId::proportional(12.0), p.dim).size().x + 12.0 + ui.painter().layout_no_wrap(days.clone(), FontId::monospace(11.5), p.dim).size().x;
            let beside = both <= ui.available_width();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Time listened").size(12.0).color(p.dim));
                if beside {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(days.clone()).size(11.5).monospace().color(p.dim));
                    });
                }
            });
            if !beside {
                ui.label(RichText::new(days).size(11.5).monospace().color(p.dim));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(length(s.time)).size(34.0).family(theme::bold()).color(p.text));
                if let Some(change) = s.delta {
                    let ink = if change >= 0 { p.accent2 } else { p.dim };
                    let words = format!("{} {}%  {}", if change >= 0 { "▲" } else { "▼" }, change.abs(), compared_with(span));
                    ui.add(egui::Label::new(RichText::new(format!(" {words} ")).size(11.5).background_color(ink.gamma_multiply(0.16)).color(if p.light() { p.text } else { ink })).extend());
                }
                if !cold && s.days_listened > 0 {
                    // (Whole, on the next line when it doesn't fit: never broken in two.)
                    ui.add(egui::Label::new(RichText::new(format!("{} on a day you listen", length(s.time / s.days_listened as u64))).size(12.0).color(p.dim)).extend());
                }
            });
            if cold {
                ui.add_space(4.0);
                let why = if all.len() < COLD_START as usize { format!("Your top songs, artists and listening habits show up here after {COLD_START} listens.") } else { "Not many listens in this time yet. Try a longer one.".to_owned() };
                ui.label(RichText::new(why).size(12.5).color(p.dim));
            } else {
                ui.add_space(8.0);
                bars(ui, &s, open_day, &mut todo);
            }
        });
        if cold {
            break 'page;
        }

        // The four figures, in one row or two.
        ui.add_space(10.0);
        card(ui, 0, |ui| {
            let figures = [(s.plays, "plays", "Every listen, newest first"), (s.songs, "songs", "Every song, most played first"), (s.artist_count, "artists", "Every artist, most played first"), (s.streak, "day streak", "The days you listened")];
            let per = if width >= 560.0 { 4 } else { 2 };
            let (cell_w, cell_h) = (width / per as f32, 74.0);
            let (area, _) = ui.allocate_exact_size(vec2(width, cell_h * (4 / per) as f32), Sense::hover());
            for (i, (figure, what, hint)) in figures.iter().enumerate() {
                let cell = Rect::from_min_size(area.min + vec2((i % per) as f32 * cell_w, (i / per) as f32 * cell_h), vec2(cell_w, cell_h));
                let resp = ui.interact(cell, ui.scope_id().with(("figure", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*hint);
                let lit = opened == i as u8 + 1;
                if resp.hovered() || lit {
                    ui.painter().rect_filled(cell.shrink(3.0), 8.0, p.text.gamma_multiply(if lit { 0.08 } else { 0.05 }));
                }
                if i % per > 0 {
                    ui.painter().vline(cell.left(), cell.y_range().shrink(14.0), Stroke::new(1.0, p.border));
                }
                if i >= per {
                    ui.painter().hline(cell.x_range().shrink(14.0), cell.top(), Stroke::new(1.0, p.border));
                }
                let inner = cell.shrink2(vec2(16.0, 13.0));
                // The figure short of "See all", never under it (a count of five or six
                // figures ran into it); its thousands set apart, as the card's picture says it.
                let see = if lit { "Close" } else { "See all" };
                let see_w = ui.painter().layout_no_wrap(see.to_owned(), FontId::proportional(11.0), p.dim).size().x;
                font_in(ui, inner.with_max_y(inner.top() + 26.0).with_max_x(inner.right() - see_w - 8.0), &crate::catalog::grouped(*figure as u64), FontId::new(21.0, theme::bold()), if lit { p.accent } else { p.text });
                let what = if *figure == 1 && *what != "day streak" { what.trim_end_matches('s') } else { what };
                ui.painter().text(inner.left_bottom(), Align2::LEFT_BOTTOM, what, FontId::proportional(12.0), p.dim);
                // Says there is a list behind the figure: level with the figure, where
                // it has room beside even the longest word under it ("day streak").
                ui.painter().text(pos2(inner.right(), inner.top() + 13.0), Align2::RIGHT_CENTER, see, FontId::proportional(11.0), if resp.hovered() || lit { p.accent } else { theme::quiet(0.6) });
                if resp.clicked() {
                    todo = Some(Todo::Open(i as u8 + 1));
                }
            }
        });

        // What one of the figures counts, opened by clicking it.
        if opened > 0 {
            let name = ["Every listen", "Every song", "Every artist", "The days you listened"][(opened as usize - 1).min(3)];
            if title(ui, name, Some("Close")) {
                todo = Some(Todo::Open(opened));
            }
            match opened {
                1 => {
                    let heard: Vec<&Play> = all.iter().rev().filter(|p| (s.from..=s.to).contains(&day_of(p.at))).take(300).collect();
                    card(ui, 6, |ui| {
                        if let Some(i) = listen_rows(ui, &heard, today, true, rows) {
                            todo = Some(Todo::Play(heard.iter().map(|p| p.track()).collect(), i));
                        }
                    });
                    if s.plays > 300 {
                        ui.label(RichText::new(format!("The newest 300 of {}.", crate::catalog::grouped(s.plays as u64))).size(11.5).color(p.dim));
                    }
                }
                2 => {
                    if let Some(i) = ranked(ui, &s.tracks, false, false, rows) {
                        todo = Some(Todo::Play(s.tracks.iter().map(|t| t.sample.track()).collect(), i));
                    }
                }
                3 => {
                    if let Some(i) = ranked(ui, &s.artists, false, true, rows) {
                        todo = Some(artist_todo(&s.artists[i]));
                    }
                }
                _ => card(ui, 6, |ui| {
                    if let Some(day) = day_rows(ui, &s) {
                        todo = Some(Todo::Day(day, false));
                    }
                }),
            }
        }

        // One day's listens, opened from the chart or the calendar.
        if let Some(day) = open_day {
            let heard: Vec<&Play> = all.iter().filter(|p| day_of(p.at) == day).collect();
            let total: u64 = heard.iter().map(|p| p.ms as u64).sum();
            // Opened from below (the busiest day, the calendar): its list is
            // up here, out of sight, so the page is taken up to it.
            if jump {
                ui.scroll_to_cursor(Some(Align::TOP));
            }
            if title(ui, &format!("{}  ·  {} · {}", day_title(day, today), count(heard.len() as u32, "play"), length(total)), Some("Close")) {
                todo = Some(Todo::Day(day, false));
            }
            card(ui, 6, |ui| {
                let shown = &heard[..heard.len().min(200)];
                if let Some(i) = listen_rows(ui, shown, today, false, rows) {
                    todo = Some(Todo::Play(heard.iter().map(|p| p.track()).collect(), i));
                }
            });
        }

        // Rankings. Bit 1 of `more` opens all artists, 2 all songs, 4 all albums, 8 all mixes.
        let see = |bit: u8, many: bool| many.then_some(if more & bit != 0 { "Show less" } else { "See all" });
        let per = (((width + 14.0) / 138.0).floor() as usize).max(2);
        if !s.artists.is_empty() {
            if title(ui, "Top artists", see(1, s.artists.len() > per)) {
                flip = Some(1);
            }
            if let Some(i) = tiles(ui, &s.artists, true, more & 1 != 0, rows) {
                todo = Some(artist_todo(&s.artists[i]));
            }
        }
        if !s.tracks.is_empty() {
            let few = if width >= 720.0 { 10 } else { 5 };
            let mut play_all = false;
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                heading(ui, "Top songs");
                ui.add_space(4.0);
                play_all = chip(ui, "Play", false);
                if see(2, s.tracks.len() > few).is_some_and(|more| link(ui, more)) {
                    flip = Some(2);
                }
            });
            ui.add_space(8.0);
            let shown = &s.tracks[..s.tracks.len().min(if more & 2 != 0 { 50 } else { few })];
            if let Some(i) = ranked(ui, shown, false, false, rows).or(play_all.then_some(0)) {
                todo = Some(Todo::Play(s.tracks.iter().map(|t| t.sample.track()).collect(), i));
            }
        }
        if !s.mixes.is_empty() {
            let few = if width >= 720.0 { 4 } else { 3 };
            if title(ui, "Top mixes and long listens", see(8, s.mixes.len() > few)) {
                flip = Some(8);
            }
            let shown = &s.mixes[..s.mixes.len().min(if more & 8 != 0 { 50 } else { few })];
            if let Some(i) = ranked(ui, shown, true, false, rows) {
                todo = Some(Todo::Play(s.mixes.iter().map(|t| t.sample.track()).collect(), i));
            }
        }
        if !s.albums.is_empty() {
            if title(ui, "Top albums", see(4, s.albums.len() > per)) {
                flip = Some(4);
            }
            if let Some(i) = tiles(ui, &s.albums, false, more & 4 != 0, rows) {
                todo = Some(album_todo(&s.albums[i]));
            }
        }

        // When in the day, and on which days: side by side when there is room.
        let when = |ui: &mut Ui| {
            card(ui, 16, |ui| {
                clock(ui, &s.hours);
                ui.add_space(10.0);
                ui.label(RichText::new("By day of the week").size(11.5).color(p.dim));
                ui.add_space(4.0);
                week(ui, &s.weekdays);
            });
        };
        let days = |ui: &mut Ui, todo: &mut Option<Todo>| {
            card(ui, 16, |ui| {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
                let third = row.width() / 3.0;
                let facts = [("Current streak", count(s.streak, "day")), ("Longest streak", count(s.best_streak, "day")), ("Days listened", crate::catalog::grouped(s.days_listened as u64))];
                for (i, (label, value)) in facts.iter().enumerate() {
                    fact(ui, Rect::from_min_size(row.min + vec2(third * i as f32, 0.0), vec2(third - 8.0, row.height())), label, value);
                }
                if let Some((day, plays, ms)) = s.busiest {
                    ui.add_space(12.0);
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                    fact(ui, row, "Busiest day", &format!("{}  ·  {} · {}", day_title(day, today), count(plays, "play"), length(ms)));
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        *todo = Some(Todo::Day(day, true));
                    }
                }
                // The calendar needs a few months to be more than a row of blanks.
                if s.to - s.from + 1 >= 84 {
                    ui.add_space(14.0);
                    calendar(ui, &s, todo);
                }
                // Where the listening came from. YouTube and SoundCloud always
                // have their row; the others once anything was played from them.
                let total: u64 = s.sources.iter().sum::<u64>().max(1);
                ui.add_space(14.0);
                ui.label(RichText::new("Played from").size(11.5).color(p.dim));
                let most = s.sources.iter().copied().max().unwrap_or(0);
                for (i, name) in SOURCES.iter().enumerate().filter(|(i, _)| source_shown(*i, &s.ever)) {
                    let ms = s.sources[i];
                    share_row(ui, name, &if ms > 0 { length(ms) } else { "Nothing yet".to_owned() }, ms as f32 / total as f32, ms > 0 && ms == most);
                }
            });
        };
        if width >= 760.0 {
            ui.add_space(24.0);
            ui.columns(2, |cols| {
                heading(&mut cols[0], "When you listen");
                cols[0].add_space(8.0);
                when(&mut cols[0]);
                heading(&mut cols[1], "Your days");
                cols[1].add_space(8.0);
                days(&mut cols[1], &mut todo);
            });
        } else {
            title(ui, "When you listen", None);
            when(ui);
            title(ui, "Your days", None);
            days(ui, &mut todo);
        }

        if s.on_repeat.is_some() || s.new_songs > 0 {
            title(ui, "Highlights", None);
            card(ui, 6, |ui| {
                if let Some((play, times, day)) = &s.on_repeat {
                    let line = format!("{} · {} times on {}", play.artist, times, short_day(*day, today));
                    if highlight(ui, "On repeat", Some(play), &play.name, &line) {
                        todo = Some(Todo::Play(vec![play.track()], 0));
                    }
                }
                if s.new_songs > 0 {
                    let line = s.best_find.as_ref().map_or("First heard in this time".to_owned(), |b| format!("Best find: {} · {}", b.name, b.artist));
                    if highlight(ui, "New to you", s.best_find.as_ref(), &count(s.new_songs, "new song"), &line) {
                        todo = s.best_find.as_ref().map(|best| Todo::Play(vec![best.track()], 0));
                    }
                }
            });
        }
        ui.add_space(28.0);
    }
    (todo, pick, flip, import)
}

impl App {
    /// Opens the page of an artist or album clicked in the rankings, looked up by name
    /// in the background as a song's artist link is (see `crate::artist_named`); a
    /// search for it when there is no such page.
    fn stats_find(&mut self, ctx: &egui::Context, look: Look) {
        let Some(api) = self.api.clone() else {
            self.open(ctx, page_of(look, None));
            return;
        };
        // Only the latest click, in this visit to the page, is gone to once found.
        self.stats_find = self.stats_find.wrapping_add(1);
        let (visit, find) = (self.visit, self.stats_find);
        let (tx, ctx, spotify) = (self.tx.clone(), ctx.clone(), !self.no_spotify);
        crate::pool::spawn(move || {
            send_stats_find(
                visit,
                find,
                look,
                |look| match look {
                    Look::Artist(name) => crate::artist_named(&api, spotify, name),
                    Look::Album(artist, album) => album_named(&api, spotify, artist, album),
                },
                &tx,
            );
            ctx.request_repaint();
        });
    }

    /// Opens the page of the album a friend's stats card names (see `stats_card::Did`),
    /// looked up by name in the background as a ranked album's is here (`stats_find`);
    /// from whatever page is on screen, if the listener went nowhere since (`Msg::Open`).
    pub(crate) fn open_album_named(&mut self, ctx: &egui::Context, artist: String, album: String) {
        let Some(api) = self.api.clone() else {
            self.open(ctx, page_of(Look::Album(artist, album), None));
            return;
        };
        let (visit, tx, ctx, spotify) = (self.visit, self.tx.clone(), ctx.clone(), !self.no_spotify);
        crate::pool::spawn(move || {
            let found = album_named(&api, spotify, &artist, &album);
            let _ = tx.send(crate::Msg::Open(visit, page_of(Look::Album(artist, album), found)));
            ctx.request_repaint();
        });
    }

    /// Plays a song a friend's stats card names (`song`, known by its name alone: see
    /// `stats_card::song_of`): the catalogue's record of it when it has one (a song any
    /// noobify can find, so one a listening party can play), else by its name.
    pub(crate) fn play_named(&mut self, ctx: &egui::Context, song: Track) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let found = crate::catalog::find(&song.artists, &song.name);
            let _ = tx.send(named_play(song, found));
            ctx.request_repaint();
        });
    }

    /// A listen has ended: into the log, and to Last.fm, when it was long enough to
    /// count (half the song, or four minutes; never under thirty seconds).
    pub(crate) fn listened(t: &Track, began: u64, ms: u32) {
        let enough = ms >= 30_000 && (t.duration_ms == 0 || ms >= t.duration_ms / 2 || ms >= 240_000);
        if enough {
            note(t, began, ms);
            crate::lastfm::scrobble(t, began);
        }
    }

    /// Call every frame with the song playing and where it is. Adds up how long each
    /// song is really heard for: time moving forward at the speed of the clock counts,
    /// a jump (a seek) does not.
    pub(crate) fn note_listening(&mut self, cur: Option<(&Track, u32)>) {
        if self.demo {
            return;
        }
        let now = std::time::Instant::now();
        let same = matches!((&self.hearing, cur), (Some(h), Some((t, _))) if h.track.uri == t.uri);
        if let (true, Some(h), Some((_, pos))) = (same, &mut self.hearing, cur) {
            let (moved, passed) = (pos as i64 - h.pos as i64, now.duration_since(h.seen).as_millis() as i64);
            if moved > 0 && (moved - passed).abs() < 1500 {
                let was = h.ms / 1000;
                h.ms += moved as u32;
                // Heard in a party with someone else: its genres are looked for, for the
                // party's recap (once a second at most, see `genres::heard`).
                if h.ms / 1000 != was && crate::along::party_size() > 1 {
                    crate::genres::heard(&h.track, (h.ms / 1000) as u64, Some(pos));
                }
            }
            // On repeat, the song starting over is a listen of its own (blended into
            // itself, a crossfade's length before its end).
            let again = moved < -5000 && pos < 5000 && came_round(h.ms, h.track.duration_ms, crate::player::crossfade_ms());
            (h.pos, h.seen) = (pos, now);
            if !again {
                return;
            }
        } else if same {
            return;
        }
        if let Some(h) = self.hearing.take() {
            Self::listened(&h.track, h.began, h.ms);
            // The page reads the log again the next time it is drawn.
            self.stats = None;
        }
        if let Some((t, pos)) = cur {
            crate::lastfm::now_playing(t);
            self.hearing = Some(crate::Hearing { track: t.clone(), began: crate::now_secs(), ms: 0, pos, seen: now });
        }
    }

    pub(crate) fn stats_ui(&mut self, ui: &mut Ui) {
        let p = theme::pal();
        let today = day_of(crate::now_secs());
        let span = if self.stats_span >= 1000 { self.stats_span } else { self.stats_span.min(SPANS.len() as u16 - 1) };
        // The log is read when the page opens and after each listen, and added up once
        // for a span and a day: on a worker, the summary last made staying up until the
        // new one is in (see `Board` and `Msg::Stats`).
        if let Some(n) = self.stats_sum.ask(self.stats.is_none(), (span, today)) {
            // (Read as of now: a listen ending from here on asks again.)
            self.stats = Some(self.stats_sum.plays());
            if self.demo {
                // The showcase set's artists come with their portraits.
                if let Some(set) = crate::show_set().filter(|_| self.stats_looks.faces.is_empty()) {
                    self.stats_looks.faces = set.artists.iter().map(|a| (a.name.to_lowercase(), (a.name.clone(), crate::show_pic(&a.cover)))).collect();
                }
                // (A made-up log, small and in memory: added up here, as it always was.)
                let (plays, sum) = read_for(demo(), &self.stats_looks, false, span, today);
                self.stats_sum.answer(n, (span, today), plays, sum);
                self.stats = Some(self.stats_sum.plays());
            } else {
                // Portraits, covers and albums are looked up after it; the page is
                // drawn without them first and again once they are in.
                let look = !std::mem::replace(&mut self.stats_looking, true);
                let (tx, wake, looks) = (self.tx.clone(), ui.ctx().clone(), self.stats_looks.clone());
                crate::pool::spawn(move || {
                    let plays = load();
                    let bare = look.then(|| plays.clone());
                    let (plays, sum) = read_for(plays, &looks, true, span, today);
                    let _ = tx.send(crate::Msg::Stats(n, (span, today), plays, Box::new(sum)));
                    wake.request_repaint();
                    if let Some(bare) = bare {
                        let _ = tx.send(crate::Msg::StatsLooks(look_up(&bare)));
                        wake.request_repaint();
                    }
                });
            }
        }
        let Some((s, all)) = self.stats_sum.shown.as_ref().map(|(_, s, all)| (s.clone(), all.clone())) else {
            // The first reading is still out: said, lightly, where the page will be.
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(crate::spinner::Spinner::new());
                ui.label(RichText::new("Adding up your listening\u{2026}").color(p.dim));
            });
            return;
        };
        let (open_day, more, opened, jump) = (self.stats_day, self.stats_more, self.stats_open, self.stats_jump);
        let (mut todo, mut pick, mut flip, mut import) = (None, None, None, None);
        let liked = |uri: &str| self.is_liked(uri);
        let mut rows = Rows { liked: &liked, playlists: &self.playlists, picked: None, go: None, list: 0 };
        // Every calendar year there is listening from, the newest first.
        let years: Vec<u16> = match (all.first(), all.last()) {
            (Some(a), Some(b)) => (civil(day_of(a.at)).0..=civil(day_of(b.at)).0).rev().take(8).map(|y| y as u16).collect(),
            _ => Vec::new(),
        };

        // `--stats-at 600` in the demo starts the page scrolled down, for looking at it.
        let mut area = self.page_scroll.area(egui::ScrollArea::vertical().id_salt(("stats", self.visit)).auto_shrink([false, false]), self.visit);
        if let Some(at) = crate::args::all().skip_while(|a| a != "--stats-at").nth(1).and_then(|n| n.parse().ok()).filter(|_| self.demo && ui.input(|i| i.time) < 3.0) {
            area = area.vertical_scroll_offset(at);
        }
        let lead = self.page_scroll.lead(ui.ctx());
        let shown = area.show(ui, |ui| {
            lead.apply(ui);
            let width = 980f32.min(ui.available_width() - 24.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    let v = PageIn { s: &s, all: &all, today, span, years: &years, open_day, more, opened, jump };
                    (todo, pick, flip, import) = page(ui, width, &v, &mut rows);
                });
            });
        });

        // What was picked from a row's heart, ⋯ or menu.
        let (picked, go) = (rows.picked, rows.go);
        self.page_scroll.shown(ui, self.visit, &shown);
        if let Some(picked) = picked {
            self.carry_out(&ui.ctx().clone(), picked);
        }
        let todo = go.or(todo);
        if import.is_some() {
            let ctx = ui.ctx().clone();
            self.import_library(&ctx, None);
        }
        if let Some(span) = pick {
            (self.stats_span, self.stats_day, self.stats_open, self.stats_jump) = (span, None, 0, false);
        }
        if let Some(bit) = flip {
            self.stats_more ^= bit;
        }
        // The opened day has been scrolled to (it is drawn by now, when it is open).
        if open_day.is_some() {
            self.stats_jump = false;
        }
        match todo {
            // From below, the day is always opened and gone to: closing a list that is out
            // of sight would look like nothing happened.
            Some(Todo::Day(day, up)) => {
                self.stats_day = (up || self.stats_day != Some(day)).then_some(day);
                self.stats_jump = up;
                // (Drawn now, not at the next input, to open and scroll to it.)
                ui.ctx().request_repaint();
            }
            Some(Todo::Open(which)) => self.stats_open = if self.stats_open == which { 0 } else { which },
            Some(Todo::Artist(name)) => self.stats_find(ui.ctx(), Look::Artist(name)),
            Some(Todo::Album(artist, album)) => self.stats_find(ui.ctx(), Look::Album(artist, album)),
            Some(Todo::Play(tracks, at)) => {
                // A listen imported without a link to its song cannot be played from here.
                let (tracks, at) = playable(tracks, at);
                match (&self.player, at) {
                    (Some(player), Some(at)) => player.play_tracks(tracks, at),
                    (Some(_), None) => self.toast = Some((std::time::Instant::now(), "That listen was imported without a link to the song. Search for it to play it".into())),
                    _ => {}
                }
            }
            None => {}
        }
    }
}

/// Imports Spotify's data export from `paths` (see `import_spotify`), and says how it went.
pub(crate) fn import_said(paths: &[std::path::PathBuf]) -> String {
    match import_spotify(paths) {
        Ok((0, 0)) => "No songs were found in those files".to_owned(),
        Ok((0, dupes)) => format!("All {dupes} listens from Spotify were already here"),
        Ok((added, 0)) => format!("Imported {added} listens from Spotify"),
        Ok((added, dupes)) => format!("Imported {added} listens from Spotify; {dupes} were already here"),
        Err(e) => e,
    }
}

impl App {
    /// Imports Spotify's own record of past years, from its "Download your data"
    /// export dropped on the window (see `is_history_drop`), off the main thread, and
    /// says how it went.
    pub(crate) fn import_history(&self, ctx: &egui::Context, paths: Vec<std::path::PathBuf>) {
        if self.demo {
            return;
        }
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            // (Its playlists and saved songs too: see `importers::spotify_said`.)
            let _ = tx.send(crate::Msg::LibraryImported(crate::importers::spotify_said(&paths)));
            wake.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every song the page lists has the heart, the ⋯ and the menu a song has anywhere
    /// (a listen imported without a link to its song has none: nothing can be done
    /// with it), and an artist or an album a short menu to its pages.
    #[test]
    fn the_stats_page_s_rows_have_their_menus() {
        let play = |uri: &str| Play { uri: uri.into(), name: "Song".into(), artist: "Artist".into(), album: "Album".into(), ..Default::default() };
        assert!(has_chrome(&play("spotify:track:1")) && has_chrome(&play("yt:abc")) && has_chrome(&play("local:1")));
        assert!(!has_chrome(&play("import:1")));
        // The heart before the ⋯, both inside the room kept for them at the row's end.
        let row = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 50.0));
        let [more, heart] = chrome_spots(row);
        assert!(heart.right() <= more.left() && more.right() <= row.right() && heart.left() >= row.right() - CHROME - 8.0);
        assert!(row.contains_rect(more) && row.contains_rect(heart));
        // An artist goes to their page; an album to its own and its artist's.
        let top = |name: &str, sub: &str| Top { name: name.into(), sub: sub.into(), art: None, ms: 0, plays: 0, score: 0.0, sample: play("yt:abc") };
        let said = |of, item: &Top| -> Vec<String> {
            thing_lines(of, item).into_iter().map(|(a, todo)| match todo {
                Todo::Artist(name) => format!("{}: artist {name}", a.label()),
                Todo::Album(artist, album) => format!("{}: album {album} by {artist}", a.label()),
                _ => unreachable!(),
            }).collect()
        };
        use crate::songs::SongAction as A;
        assert_eq!(said(Ranked::Artists, &top("Burial", "")), [format!("{}: artist Burial", A::GoToArtist.label())]);
        assert_eq!(said(Ranked::Albums, &top("Untrue", "Burial")), [format!("{}: album Untrue by Burial", A::GoToAlbum.label()), format!("{}: artist Burial", A::GoToArtist.label())]);
        assert_eq!(said(Ranked::Albums, &top("Untrue", "")).len(), 1);
        // Every list of songs on the page is drawn with a song's chrome, on the Stats
        // surface, and what is picked is carried out.
        let src = include_str!("stats.rs");
        let code = &src[..src.find("#[cfg(test)]\nmod tests").unwrap()];
        assert_eq!(code.matches("rows.song(ui, ").count(), 2, "ranked songs and listens");
        assert_eq!(code.matches("rows.thing(ui, ").count(), 2, "tiles and ranked artists");
        assert!(code.contains("crate::views::song_chrome(ui, &crate::entity_menu::Site::on(crate::entity_menu::Surface::Stats), &t, (self.liked)(&t.uri), self.playlists, id, at)"));
        assert!(code.contains("self.carry_out(&ui.ctx().clone(), picked);"));
        // (In `page`, which is handed the page's `rows`.)
        for list in ["listen_rows(ui, &heard, today, true, rows)", "listen_rows(ui, shown, today, false, rows)", "ranked(ui, &s.tracks, false, false, rows)", "ranked(ui, shown, false, false, rows)", "ranked(ui, shown, true, false, rows)", "tiles(ui, &s.artists, true, more & 1 != 0, rows)", "tiles(ui, &s.albums, false, more & 4 != 0, rows)"] {
            assert!(code.contains(list), "{list}");
        }
    }

    /// The stats page's log is read and added up off the window's thread: what was
    /// last added up stays on screen meanwhile, one reading is out at a time, and an
    /// answer nobody waits for is dropped.
    #[test]
    fn the_summary_shown_stays_up_while_the_log_is_read_again() {
        let looks = Looks::default();
        let today = day_of(1_700_000_000);
        let log = |n: u64| (0..n).map(|i| heard_at(&format!("spotify:track:{i}"), "Song", "Artist", 1_700_000_000 - i * 3600)).collect::<Vec<Play>>();
        let read = |n: u64, span: u16| read_for(log(n), &looks, true, span, today);
        let mut board = Board::default();
        // The first visit: asked for once, nothing to show until it answers.
        let first = board.ask(true, (0, today)).expect("the first reading");
        assert!(board.shown.is_none() && board.plays().is_empty());
        assert_eq!(board.ask(true, (0, today)), None, "one reading at a time");
        let (plays, sum) = read(3, 0);
        assert!(board.answer(first, (0, today), plays, sum));
        assert_eq!(board.plays().len(), 3);
        // Up to date: nothing is read again, frame after frame.
        assert_eq!(board.ask(false, (0, today)), None);
        // A listen ended (the log is due): read again, the last summary still shown.
        let second = board.ask(true, (0, today)).expect("read again once due");
        assert_eq!(board.plays().len(), 3, "what was added up last stays up meanwhile");
        assert!(board.shown.as_ref().is_some_and(|(of, ..)| *of == (0, today)));
        let (plays, sum) = read(4, 0);
        // (An answer to an earlier reading, or of another span, is not this one's.)
        assert!(!board.answer(first, (0, today), log(9), read(9, 0).1));
        assert!(!board.answer(second, (1, today), log(9), read(9, 1).1));
        assert_eq!(board.plays().len(), 3);
        assert!(board.answer(second, (0, today), plays, sum));
        assert_eq!(board.plays().len(), 4);
        // Another span picked, or the day turned: asked for though the log did not change.
        assert!(board.ask(false, (1, today)).is_some());
        assert_eq!(board.ask(false, (1, today + 1)), None, "still one at a time");
    }

    /// Reading for the page on a worker adds up what the page added up itself before:
    /// each listen dressed, then the same summary of them.
    #[test]
    fn the_worker_adds_up_what_the_page_did() {
        let mut looks = Looks::default();
        looks.faces.insert("artist".into(), ("ARTIST".into(), None));
        looks.songs.insert(heard_at("spotify:track:0", "Song", "artist", 0).song(), (Some("cover".into()), "Album".into()));
        let today = day_of(1_700_000_000);
        let log: Vec<Play> = (0..40).map(|i| heard_at(&format!("spotify:track:{}", i % 4), "Song", "artist", 1_700_000_000 - i * 5000)).collect();
        // As `stats_ui` did it on the window's thread.
        let mut before = log.clone();
        before.iter_mut().for_each(|p| looks.dress(p));
        let was = summarise(&before, &looks, 0, today);
        let (plays, sum) = read_for(log.clone(), &looks, true, 0, today);
        assert!(plays.iter().all(|p| p.artist == "ARTIST"));
        assert_eq!(plays.iter().map(|p| (&p.uri, &p.artist, &p.album, &p.art, p.at, p.ms)).collect::<Vec<_>>(), before.iter().map(|p| (&p.uri, &p.artist, &p.album, &p.art, p.at, p.ms)).collect::<Vec<_>>());
        assert_eq!((sum.from, sum.to, sum.today, sum.time), (was.from, was.to, was.today, was.time));
        // (The demo's made-up log is shown as it is.)
        assert!(read_for(log, &looks, false, 0, today).0.iter().all(|p| p.artist == "artist"));
    }

    /// The page's two links ("Import Spotify history…", "Share my stats card") each
    /// have a place of their own: side by side at the row's right end in the order
    /// given, one under the other where the row is too narrow for both. (Each asked for
    /// the row's right end by itself, and one was written over the other.)
    #[test]
    fn the_stats_headers_two_links_are_never_written_over_each_other() {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        const LINKS: [&str; 2] = ["Import Spotify history…", "Share my stats card"];
        for width in [980.0f32, 400.0, 200.0] {
            let mut seen = None;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.scope(|ui| {
                    ui.set_max_width(width);
                    let row = ui.max_rect();
                    let [import, share] = ui.horizontal(|ui| header_links(ui, LINKS)).inner;
                    seen = Some((row, import.rect, share.rect));
                });
            });
            out.textures_delta.clear();
            let (row, import, share) = seen.unwrap();
            assert!(import.width() > 40.0 && share.width() > 40.0, "{width}: both are written");
            assert!(!import.intersects(share), "{width}: {import:?} over {share:?}");
            for at in [import, share] {
                assert!(at.left() >= row.left() - 0.5 && at.right() <= row.right() + 0.5, "{width}: {at:?} outside {row:?}");
            }
            assert!((share.right() - row.right()).abs() < 0.5, "{width}: the last one is at the row's right end");
            if width >= 400.0 {
                assert!((import.right() + HEADER_GAP - share.left()).abs() < 0.5 && (import.center().y - share.center().y).abs() < 0.5, "{width}: side by side, a gap between");
            } else {
                assert!(import.top() >= share.bottom() - 0.5, "{width}: one under the other");
            }
        }
    }

    /// The page as the demo has it over a year, its figures as a heavy listener's
    /// (five and six figures, a streak of 1101 days), its rankings' names long.
    fn heavy_summary(today: i64) -> (Vec<Play>, Summary) {
        let all = demo();
        let mut s = summarise(&all, &Looks::default(), 4, today);
        (s.plays, s.songs, s.artist_count, s.days_listened) = (142_819, 12_480, 4_210, 1_101);
        (s.streak, s.best_streak) = (1_101, 1_101);
        for (i, t) in s.tracks.iter_mut().chain(s.artists.iter_mut()).chain(s.albums.iter_mut()).enumerate() {
            (t.plays, t.ms) = (3_220 + i as u32, 611_640_000);
            if i % 2 == 0 {
                t.name = format!("Nunca Es Suficiente (En Vivo Desde El Auditorio Nacional) {i}");
                t.sub = "Los Ángeles Azules & Natalia Lafourcade".to_owned();
            }
        }
        (all, s)
    }

    /// The page's texts at 1024 by 680, 1280 by 800 and 1920 by 1080 (and in the panes
    /// those windows give it with the library, and the queue, open), every list behind
    /// its figures opened in turn: no two are written over each other. (A ranking's
    /// "3220 plays · 169 h 54 min" struck through its songs' names at 1920; a five or
    /// six figure count ran into "See all"; the header's two links were one over the
    /// other.)
    #[test]
    fn no_text_on_the_stats_page_is_written_over_another_at_any_window_size() {
        let today = day_of(crate::now_secs());
        let (all, s) = heavy_summary(today);
        let years = [2026u16, 2025];
        for window in [1024.0f32, 1280.0, 1920.0] {
            // (The page's pane: the whole window, less the library, less the queue too.)
            for pane in [window, window - 260.0, window - 260.0 - 330.0] {
                let width = 980f32.min(pane - 24.0);
                for opened in 0..=4u8 {
                    let v = PageIn { s: &s, all: &all, today, span: 4, years: &years, open_day: s.busiest.map(|b| b.0), more: 0xF, opened, jump: false };
                    let texts = crate::poster::guard::drawn_whole(pane, |ui| {
                        let liked = |_: &str| false;
                        let mut rows = Rows { liked: &liked, playlists: &[], picked: None, go: None, list: 0 };
                        page(ui, width, &v, &mut rows);
                    });
                    assert!(texts.len() > 40, "{window} {pane}: the page was drawn");
                    let over = crate::poster::guard::overlaps(&texts);
                    assert!(over.is_empty(), "{window} wide, a pane of {pane}, list {opened} open: {over:#?}");
                }
            }
        }
    }

    /// A ranking's plays and time are as wide as they say and the names keep at least
    /// `TITLE_LEAST` beside them, or they are left to the row's hover: never 150 points
    /// for 186 of words, nor a song's name starved to 56 in two columns of 356.
    #[test]
    fn a_rankings_plays_and_time_have_their_room_or_none() {
        let wide = ranked_stat_room(470.0, 186.0, CHROME);
        assert_eq!(wide, 186.0 + STAT_GAP);
        assert!(470.0 - 90.0 - CHROME - wide >= TITLE_LEAST);
        // Two columns at 720 to 860: the names keep their room, the figures go to hover.
        for col in [356.0, 380.0, 420.0] {
            assert_eq!(ranked_stat_room(col, 186.0, CHROME), 0.0, "{col}");
        }
        assert!(ranked_stat_room(490.0, 186.0, CHROME / 2.0) > 0.0);
    }

    /// On a 12-hour clock the day's parts go under the dial below 475 points, and a
    /// part's note ("12 PM – 5 PM") is written only where its name ("Afternoon") keeps
    /// clear of it: they ran into each other at a page of 870 to 940.
    #[test]
    fn the_clocks_parts_never_write_their_names_over_their_hours() {
        assert!(!clock_beside(474.0, true) && clock_beside(475.0, true));
        assert!(clock_beside(400.0, false) && !clock_beside(399.0, false));
        for width in [120.0f32, 150.0, 184.0, 220.0, 300.0, 420.0] {
            let texts = crate::poster::guard::drawn(vec2(width, 200.0), |ui| {
                for (name, note) in [("Morning", "5 AM – 12 PM"), ("Afternoon", "12 PM – 5 PM"), ("Evening", "5 PM – 10 PM"), ("Night", "10 PM – 5 AM")] {
                    share_row(ui, name, note, 0.25, false);
                }
            });
            let over = crate::poster::guard::overlaps(&texts);
            assert!(over.is_empty(), "{width}: {over:#?}");
            assert!(texts.iter().any(|t| t.text.starts_with("Aftern")), "{width}: the name is always there");
        }
        assert!(share_row_noted(300.0, 62.0, 78.0) && !share_row_noted(184.0, 62.0, 78.0));
    }

    /// A day starts at local midnight on Linux and macOS too, not UTC's: the offset is
    /// the C library's for the zone (`TZ=Asia/Kolkata cargo test` checks the half hour).
    #[cfg(unix)]
    #[test]
    fn the_local_offset_is_the_zones_off_windows_too() {
        let want = match std::env::var("TZ").as_deref() {
            Ok("Asia/Kolkata" | ":Asia/Kolkata") => Some(19_800),
            Ok("UTC" | "UTC0" | ":UTC") => Some(0),
            Ok("Etc/GMT+5") => Some(-18_000),
            _ => None,
        };
        let got = offset();
        assert_eq!(got, local_offset_now(), "the offset is the zone's");
        if let Some(want) = want {
            assert_eq!(got, want);
        }
        assert!(got % 900 == 0 && got.abs() <= 14 * 3600);
    }

    /// In a narrow pane (1024 by 680 with the library and the queue open) the page's
    /// title and its link don't share a row, and the chart's caption drops its hint
    /// rather than being cut against the "Average …" label.
    #[test]
    fn a_narrow_stats_page_stacks_its_header_and_shortens_the_charts_caption() {
        // "Your listening" at 26 is about 180 wide, the link about 150.
        assert!(header_beside(980.0, 180.0, &[150.0]));
        assert!(header_beside(346.0, 180.0, &[150.0]));
        assert!(!header_beside(345.0, 180.0, &[150.0]), "no room for the gap between them");
        assert!(!header_beside(300.0, 180.0, &[150.0]));
        // Both links count, each with its gap: the second is about 125 wide.
        assert!(header_beside(487.0, 180.0, &[150.0, 125.0]));
        assert!(!header_beside(486.0, 180.0, &[150.0, 125.0]), "room for one link is not room for two");
        // The caption: whole where it fits, else without its hint, never part of it.
        let chars = |room: usize| move |words: &str| words.chars().count() <= room;
        assert_eq!(chart_caption("day", chars(100)), "Listening time per day  ·  click a day to see what you played");
        assert_eq!(chart_caption("day", chars(40)), "Listening time per day");
        assert_eq!(chart_caption("day", chars(0)), "Listening time per day");
        // (Weeks and months have no day to click.)
        assert_eq!(chart_caption("week", chars(100)), "Listening time per week");
        let src = include_str!("stats.rs");
        let code = &src[..src.find("fn a_narrow_stats_page_stacks_its_header_and_shortens_the_charts_caption()").unwrap()];
        assert!(code.contains("links = Some(header_links(ui, LINKS));") && code.contains("links.unwrap_or_else(|| ui.horizontal(|ui| header_links(ui, LINKS)).inner);"));
        assert!(code.contains("<= caption.width()));"));
    }

    #[test]
    fn the_charts_average_label_is_clear_of_the_bars() {
        // The chart as `bars` lays it out, 700 wide, and a label of "Average 15 min".
        let area = Rect::from_min_size(pos2(20.0, 100.0), vec2(700.0, 176.0));
        let chart = Rect::from_min_max(pos2(area.left() + 44.0, area.top() + 24.0), pos2(area.right(), area.bottom() - 20.0));
        let size = vec2(78.0, 13.0);
        // Bars of these heights (shares of the chart's), one for each day.
        let bars = |heights: &[f32]| -> Vec<Rect> {
            let step = chart.width() / heights.len() as f32;
            heights.iter().enumerate().filter(|(_, h)| **h > 0.0).map(|(i, h)| Rect::from_min_max(pos2(chart.left() + step * i as f32 + 3.0, chart.bottom() - chart.height() * h), pos2(chart.left() + step * (i + 1) as f32 - 3.0, chart.bottom()))).collect()
        };
        let line = |heights: &[f32]| {
            let heard: Vec<f32> = heights.iter().copied().filter(|h| *h > 0.0).collect();
            chart.bottom() - chart.height() * heard.iter().sum::<f32>() / heard.len() as f32
        };
        // A week whose last day is its busiest: on the line, the label was written
        // across that day's bar.
        let week = [0.1, 0.15, 0.1, 0.2, 0.1, 0.15, 0.95];
        let y = line(&week);
        let was = Rect::from_min_max(pos2(chart.right() - size.x, y - 3.0 - size.y), pos2(chart.right(), y - 3.0));
        assert!(bars(&week).iter().any(|b| b.intersects(was)));
        let at = average_label(area, chart, y, size, &bars(&week));
        assert!(bars(&week).iter().all(|b| !b.intersects(at)), "{at:?}");
        // Above the chart, inside the stats' own area: not over the scale or the dates.
        assert!(at.bottom() <= chart.top() && at.top() >= area.top() && at.right() <= area.right());
        // A week whose last days are quiet keeps it on the line, where it was.
        let quiet = [0.9, 0.8, 0.95, 0.7, 0.1, 0.1, 0.1];
        let y = line(&quiet);
        assert_eq!(average_label(area, chart, y, size, &bars(&quiet)).right_bottom(), pos2(chart.right(), y - 3.0));
        // The caption ends short of the label whenever any of the label is in the band
        // above the chart: beside the caption, or on a line near the chart's top (the
        // label over it reaching 6 into the band was not counted, and the caption ran
        // under it).
        let beside = average_label(area, chart, line(&week), size, &bars(&week));
        assert_eq!(caption_end(beside, chart, area.right()), beside.left() - 12.0);
        let near_top = Rect::from_min_max(pos2(chart.right() - size.x, chart.top() - 6.0), pos2(chart.right(), chart.top() + 7.0));
        assert!(near_top.top() >= chart.top() - size.y, "the old test passed this one over");
        assert_eq!(caption_end(near_top, chart, area.right()), near_top.left() - 12.0);
        let on_line = average_label(area, chart, line(&quiet), size, &bars(&quiet));
        assert!(on_line.top() >= chart.top());
        assert_eq!(caption_end(on_line, chart, area.right()), area.right());
        // Whatever the days, it never lies on a bar.
        let mut seed = 0x2545F491u32;
        for _ in 0..500 {
            let days: Vec<f32> = (0..[7, 30, 52, 12][seed as usize % 4])
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    if seed % 5 == 0 { 0.0 } else { (seed % 1000) as f32 / 1000.0 }
                })
                .collect();
            if days.iter().filter(|h| **h > 0.0).count() < 2 {
                continue;
            }
            let at = average_label(area, chart, line(&days), size, &bars(&days));
            assert!(bars(&days).iter().all(|b| !b.intersects(at)), "{days:?}: {at:?}");
        }
    }

    /// On Repeat one, a song that blended into itself a crossfade before its end still
    /// came round (a listen of its own, scrobbled); one jumped back to early didn't.
    #[test]
    fn a_song_blended_into_itself_on_repeat_one_is_a_listen_of_its_own() {
        // 60 s, a 12 s crossfade: it starts over 12 s before its end, 48 s heard.
        assert!(came_round(48_000, 60_000, 12_000));
        assert!(!came_round(48_000, 60_000, 0), "without a crossfade, nine tenths are needed");
        assert!(came_round(54_000, 60_000, 0));
        // A long song: the crossfade asked for, less a moment.
        assert!(came_round(190_000, 200_000, 8_000));
        // Never for a jump back from early on, crossfade or not.
        assert!(!came_round(20_000, 60_000, 12_000));
        assert!(!came_round(100_000, 200_000, 12_000));
        // (A third of it at most, as the blend itself is.)
        assert!(!came_round(10_000, 30_000, 12_000));
        assert!(!came_round(5_000, 0, 12_000), "a song of no known length");
    }

    fn listen(uri: &str, name: &str, artist: &str, credit: &str) -> Play {
        Play { uri: uri.into(), name: name.into(), artist: artist.into(), credit: credit.into(), ..Default::default() }
    }

    /// A song heard through (`dur` 200 s) at `at`.
    fn heard_at(uri: &str, name: &str, artist: &str, at: u64) -> Play {
        Play { at, ms: 200_000, dur: 200_000, ..listen(uri, name, artist, "") }
    }

    /// A song heard twice is played from the listen clicked, not its first; imported
    /// listens without a link are left out, and clicking one plays nothing.
    #[test]
    fn playing_a_listen_keeps_its_own_place_past_imported_ones() {
        let t = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let listens = || vec![t("spotify:track:a"), t("import:x"), t("spotify:track:b"), t("spotify:track:a"), t("import:y"), t("spotify:track:a")];
        let uris = |v: &[Track]| v.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
        let (kept, at) = playable(listens(), 3);
        assert_eq!(uris(&kept), ["spotify:track:a", "spotify:track:b", "spotify:track:a", "spotify:track:a"]);
        assert_eq!(at, Some(2), "the second listen of a, not the first");
        assert_eq!(playable(listens(), 5).1, Some(3));
        assert_eq!(playable(listens(), 0).1, Some(0));
        assert_eq!(playable(listens(), 2).1, Some(1));
        assert_eq!(playable(listens(), 1).1, None, "an imported listen can't be played");
        assert_eq!(playable(listens(), 4).1, None);
        assert_eq!(playable(listens(), 9).1, None);
    }

    /// The change in time listened says what it is against: never "All time" for a year.
    #[test]
    fn year_and_span_deltas_read_naturally() {
        assert_eq!(compared_with(2025), "vs 2024");
        assert_eq!(compared_with(1000), "vs 999");
        assert!(!compared_with(2025).contains("All time"));
        assert_eq!(compared_with(0), "vs the week before");
        assert_eq!(compared_with(1), "vs the 30 days before");
        assert_eq!(compared_with(2), "vs the 3 months before");
        assert_eq!(compared_with(3), "vs the year before");
        assert!(!compared_with(4).contains("All time"));
    }

    /// A looked-up page opens only for the latest click, in the same visit to Stats,
    /// while Stats is still on screen.
    #[test]
    fn a_looked_up_page_opens_only_for_the_latest_click_on_stats() {
        let stats = Some(&Nav::Stats);
        assert!(still_wanted(stats, 5, 2, 5, 2));
        assert!(!still_wanted(stats, 6, 2, 5, 2), "left Stats and came back");
        assert!(!still_wanted(stats, 5, 3, 5, 2), "another click since");
        assert!(!still_wanted(Some(&Nav::Settings), 5, 2, 5, 2), "Stats left");
        assert!(!still_wanted(None, 5, 2, 5, 2));
    }

    /// A ranked artist or album opens its own page when there is one, a search only
    /// when there isn't.
    #[test]
    fn ranked_artists_and_albums_open_their_pages() {
        let day = 86_400;
        let plays: Vec<Play> = (0..12).map(|i| Play { album: "Tidewater".into(), ..heard_at("spotify:track:a", "Alpha", "Vela", 500 * day + i * 60) }).collect();
        let s = summarise(&plays, &Looks::default(), 4, 510);
        assert!(matches!(artist_todo(&s.artists[0]), Todo::Artist(name) if name == "Vela"));
        assert!(matches!(album_todo(&s.albums[0]), Todo::Album(artist, album) if artist == "Vela" && album == "Tidewater"));

        let card = |id: &str, name: &str| crate::api::Card { id: id.into(), name: name.into(), ..Default::default() };
        assert!(matches!(page_of(Look::Artist("Vela".into()), Some(card("ar1", "Vela"))), Nav::Artist(c) if c.id == "ar1"));
        assert!(matches!(page_of(Look::Album("Vela".into(), "Tidewater".into()), Some(card("al1", "Tidewater"))), Nav::Album(id) if id == "al1"));
        assert!(matches!(page_of(Look::Artist("Vela".into()), None), Nav::Search(q) if q == "Vela"));
        assert!(matches!(page_of(Look::Album("Vela".into(), "Tidewater".into()), None), Nav::Search(q) if q == "Vela Tidewater"));
    }

    /// Looking up a ranked artist or album from Stats delivers only `Msg::StatsGo`
    /// (to the artist/album page, or a search fallback when missing) with no toast.
    #[test]
    fn stats_find_navigates_without_toast() {
        let card = |id: &str, name: &str| crate::api::Card { id: id.into(), name: name.into(), ..Default::default() };
        let (tx, rx) = std::sync::mpsc::channel();

        send_stats_find(3, 1, Look::Artist("Ye".into()), |_| Some(card("ar-ye", "Ye")), &tx);
        send_stats_find(3, 2, Look::Artist("Unknown Artist".into()), |_| None, &tx);
        send_stats_find(3, 3, Look::Album("Ye".into(), "Graduation".into()), |_| Some(card("al-grad", "Graduation")), &tx);
        send_stats_find(3, 4, Look::Album("Ye".into(), "Missing Album".into()), |_| None, &tx);

        let msgs: Vec<crate::Msg> = rx.try_iter().collect();
        assert_eq!(msgs.len(), 4);
        assert!(msgs.iter().all(|m| !matches!(m, crate::Msg::Toast(_))), "stats lookup must not emit a toast");
        assert!(matches!(&msgs[0], crate::Msg::StatsGo(3, 1, Nav::Artist(c)) if c.id == "ar-ye" && c.name == "Ye"));
        assert!(matches!(&msgs[1], crate::Msg::StatsGo(3, 2, Nav::Search(q)) if q == "Unknown Artist"));
        assert!(matches!(&msgs[2], crate::Msg::StatsGo(3, 3, Nav::Album(id)) if id == "al-grad"));
        assert!(matches!(&msgs[3], crate::Msg::StatsGo(3, 4, Nav::Search(q)) if q == "Ye Missing Album"));
    }

    /// A song clicked on a friend's stats card plays the catalogue's record of it when
    /// there is one, else the song by its name: never a search.
    #[test]
    fn a_named_song_plays_the_catalogues_record_or_by_its_name() {
        let named = Track { uri: crate::resolve::named_uri("Ye", "Stronger"), name: "Stronger".into(), artists: "Ye".into(), ..Default::default() };
        let record = Track { uri: "deezer:1".into(), name: "Stronger".into(), artists: "Ye".into(), ..Default::default() };
        assert!(matches!(named_play(named.clone(), Some(record)), crate::Msg::PlayAll(t) if t.len() == 1 && t[0].uri == "deezer:1"));
        assert!(matches!(named_play(named.clone(), None), crate::Msg::PlayAll(t) if t.len() == 1 && t[0].uri == named.uri));
    }

    /// Home's "On repeat" from this PC's log: four weeks, six months and all time each
    /// take in only their stretch; one song played from YouTube and Spotify is one song
    /// (its listens added up); too short a listen and a nameless artist don't count.
    #[test]
    fn top_in_windows_28_180_all_use_weight_and_merge_same_song_across_sources() {
        let day = 86_400;
        let now = 1_000 * day;
        let plays = vec![
            heard_at("spotify:track:a", "Alpha", "Artist One", now - 400 * day),
            heard_at("spotify:track:a", "Alpha", "Artist One", now - 390 * day),
            heard_at("spotify:track:a", "Alpha", "Artist One", now - 380 * day),
            heard_at("spotify:track:b", "Beta", "Artist Two", now - 100 * day),
            heard_at("youtube:bbb", "beta", "artist two", now - 90 * day),
            heard_at("spotify:track:c", "Gamma", "Artist Three", now - 3 * day),
            Play { ms: 10_000, ..heard_at("spotify:track:d", "Delta", "Artist Four", now - day) },
            heard_at("spotify:track:e", "Epsilon", "Xy", now - day),
        ];
        let names = |w: Window| top_tracks_in(&plays, now, w, 10).into_iter().map(|(t, _)| t.name).collect::<Vec<_>>();
        assert_eq!(names(Window::Weeks4), ["Gamma"]);
        // Beta twice (once from YouTube) outranks Gamma once.
        assert_eq!(names(Window::Months6), ["beta", "Gamma"]);
        assert_eq!(names(Window::All), ["Alpha", "beta", "Gamma"]);
        let beta = top_tracks_in(&plays, now, Window::Months6, 10);
        assert!((beta[0].1 - 2.0).abs() < 1e-4, "two listens heard through: {}", beta[0].1);
        // Shown as its latest listen has it.
        assert_eq!(beta[0].0.uri, "youtube:bbb");
        assert_eq!(top_tracks_in(&plays, now, Window::All, 1).len(), 1);
        // The ties go by name, the same every time.
        let tie = vec![heard_at("u:2", "Zed", "Artist A", now), heard_at("u:1", "Abe", "Artist B", now)];
        assert_eq!(top_tracks_in(&tie, now, Window::Weeks4, 5).into_iter().map(|t| t.0.name).collect::<Vec<_>>(), ["Abe", "Zed"]);
    }

    /// "Played from" says where each listen came from: a file of this PC's and a record
    /// from the catalogue (the open one's, Discogs') are their own, not Spotify's.
    #[test]
    fn played_from_counts_files_and_catalogue_records_as_their_own() {
        let day = 86_400;
        let from = |uri: &str| heard_at(uri, "Song", "Artist", 500 * day).source().unwrap();
        assert_eq!(SOURCES[from("spotify:track:a")], "Spotify");
        assert_eq!(SOURCES[from("youtube:abc")], "YouTube");
        assert_eq!(SOURCES[from("soundcloud:1")], "SoundCloud");
        assert_eq!(SOURCES[from("local:/music/a.mp3")], "Local");
        assert_eq!(SOURCES[from("deezer:1")], "Catalogue");
        assert_eq!(SOURCES[from("discogs:1:2")], "Catalogue");
        // Summed apart, and Spotify's row not there for them.
        let plays = vec![heard_at("local:/music/a.mp3", "A", "Artist", 500 * day), heard_at("deezer:1", "B", "Artist", 500 * day), heard_at("discogs:1:2", "C", "Artist", 500 * day)];
        let s = summarise(&plays, &Looks::default(), 0, 500);
        assert_eq!(s.sources, [0, 0, 0, 200_000, 400_000]);
        assert_eq!(s.ever, [false, false, false, true, true]);
        let shown: Vec<&str> = SOURCES.iter().enumerate().filter(|(i, _)| source_shown(*i, &s.ever)).map(|(_, n)| *n).collect();
        assert_eq!(shown, ["YouTube", "SoundCloud", "Local", "Catalogue"]);
        // A listen that says nothing of where it is from is nobody's: one read from Apple
        // Music's history (a song known by its name) was counted as Spotify's. One read
        // from Spotify's own history is Spotify's, whatever it is known by.
        let apple = Play { uri: crate::resolve::named_uri("Daft Punk", "One More Time"), from: "apple-privacy".into(), ..heard_at("", "One More Time", "Daft Punk", 500 * day) };
        let export = Play { uri: "import:daft punk:one more time".into(), from: "spotify-export".into(), ..apple.clone() };
        assert_eq!((apple.source(), export.source(), heard_at("", "A", "B", 500 * day).source(), heard_at("spotify:local:a:b:c:1", "A", "B", 500 * day).source()), (None, Some(0), None, Some(0)));
        let s = summarise(&[apple, heard_at("youtube:abc", "B", "Artist", 500 * day)], &Looks::default(), 0, 500);
        assert_eq!((s.sources, s.ever), ([0, 200_000, 0, 0, 0], [false, true, false, false, false]));
        // As before for the rest: YouTube and SoundCloud always, Spotify once played from.
        assert!(!source_shown(0, &[false; 5]) && source_shown(1, &[false; 5]) && source_shown(2, &[false; 5]) && !source_shown(3, &[false; 5]));
        assert!(source_shown(0, &[true, false, false, false, false]));
    }

    /// An empty log, or a clock before every listen, gives nothing and never panics.
    #[test]
    fn top_in_empty_log_gives_nothing_and_never_panics() {
        for w in Window::ALL {
            assert!(top_tracks_in(&[], 0, w, 10).is_empty());
            assert!(top_tracks_in(&[], u64::MAX, w, 10).is_empty());
        }
        let plays = vec![heard_at("spotify:track:a", "Alpha", "Artist One", 5)];
        assert_eq!(top_tracks_in(&plays, 0, Window::Weeks4, 10).len(), 1);
        assert!(top_tracks_in(&plays, 0, Window::All, 0).is_empty());
        assert_eq!(Window::default(), Window::Months6);
        assert_eq!(Window::Weeks4.spotify_range(), "short_term");
        assert_eq!(Window::All.spotify_range(), "long_term");
    }

    /// "Tyler, The Creator" is one artist wherever the song came from, while two
    /// artists in one line are still the first of them.
    #[test]
    fn a_name_with_a_comma_is_one_artist() {
        let one_line = |artists: &str| first_artist(&Track { uri: "youtube:x".into(), artists: artists.into(), ..Default::default() });
        assert_eq!(one_line("Tyler, The Creator"), "Tyler, The Creator");
        assert_eq!(one_line("Tyler, The Creator, Kali Uchis"), "Tyler, The Creator");
        assert_eq!(one_line("Bob Marley & The Wailers"), "Bob Marley & The Wailers");
        assert_eq!(one_line("Kid Francescoli, Julia Minkin"), "Kid Francescoli");
        assert_eq!(one_line("Simon & Garfunkel"), "Simon");
        assert_eq!(one_line("Frank Ocean"), "Frank Ocean");
        // A song with its own list of artists keeps the first of them, as it always did.
        let record = Track { uri: "spotify:track:1".into(), artists: "Tyler, The Creator, Kali Uchis".into(), credits: vec![("Tyler, The Creator".into(), String::new()), ("Kali Uchis".into(), String::new())], ..Default::default() };
        assert_eq!(first_artist(&record), "Tyler, The Creator");
    }

    /// The log mends what was cut before: from the whole credit when it was kept, and
    /// for older lines only where that artist's record of the same song was played.
    #[test]
    fn listens_cut_short_are_mended_from_the_artists_known() {
        let mut plays = vec![
            listen("spotify:track:1", "September", "Earth, Wind & Fire", ""),
            listen("spotify:track:2", "EARFQUAKE", "Tyler, The Creator", ""),
            listen("youtube:a", "Boogie Wonderland", "Earth", "Earth, Wind & Fire"),
            listen("youtube:b", "EARFQUAKE", "Tyler", ""),
            listen("youtube:c", "See You Again", "Tyler", ""),
            listen("soundcloud:d", "Moon", "Kid Francescoli", "Kid Francescoli, Julia Minkin"),
        ];
        leads(&mut plays);
        let by: Vec<&str> = plays.iter().map(|p| p.artist.as_str()).collect();
        assert_eq!(by, ["Earth, Wind & Fire", "Tyler, The Creator", "Earth, Wind & Fire", "Tyler, The Creator", "Tyler", "Kid Francescoli"]);
        // An artist really called Tyler, whose record was played, stays Tyler.
        let mut plays = vec![listen("spotify:track:1", "EARFQUAKE", "Tyler, The Creator", ""), listen("spotify:track:9", "Wake Up", "Tyler", ""), listen("youtube:b", "EARFQUAKE", "Tyler", "")];
        leads(&mut plays);
        assert_eq!(plays[2].artist, "Tyler");
    }

    fn heard(days: &[i64]) -> BTreeMap<i64, (u32, u64)> {
        days.iter().map(|d| (*d, (1, 60_000))).collect()
    }

    #[test]
    fn both_kinds_of_spotify_export_are_read() {
        let extended = r#"[{"ts":"2023-05-01T12:34:56Z","ms_played":200000,"master_metadata_track_name":"Say So","master_metadata_album_artist_name":"Doja Cat","master_metadata_album_album_name":"Hot Pink","spotify_track_uri":"spotify:track:abc"},
            {"ts":"2023-05-01T13:00:00Z","ms_played":900000,"master_metadata_track_name":null,"episode_name":"A podcast"},
            {"ts":"2023-05-01T13:10:00Z","ms_played":2000,"master_metadata_track_name":"Skipped","master_metadata_album_artist_name":"X"}]"#;
        let plays = parse_export(extended);
        assert_eq!(plays.len(), 1);
        assert_eq!((plays[0].name.as_str(), plays[0].artist.as_str(), plays[0].album.as_str(), plays[0].uri.as_str()), ("Say So", "Doja Cat", "Hot Pink", "spotify:track:abc"));
        // It ended at 12:34:56 after 200 seconds, so it began at 12:31:36.
        assert_eq!(plays[0].at, 1_682_944_296);
        let basic = parse_export(r#"[{"endTime":"2021-12-31 23:59","artistName":"Common","trackName":"GO!","msPlayed":180000}]"#);
        assert_eq!(basic.len(), 1);
        assert_eq!(basic[0].at, 1_640_995_140 - 180);
        assert_eq!(civil(from_civil(2024, 2, 29)), (2024, 2, 29));
    }

    #[test]
    fn dates_come_out_right() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
        assert_eq!(civil(20_775), (2026, 11, 18));
        assert_eq!(weekday(0), 3); // 1 January 1970 was a Thursday
        assert_eq!(weekday(20_775), 2); // 18 November 2026 is a Wednesday
    }

    #[test]
    fn a_streak_survives_until_today_is_over() {
        assert_eq!(streaks(&heard(&[1, 2, 3, 7, 8]), 9), (2, 3));
        assert_eq!(streaks(&heard(&[1, 2, 3, 7, 8]), 8), (2, 3));
        assert_eq!(streaks(&heard(&[1, 2, 3, 7, 8]), 10), (0, 3));
        assert_eq!(streaks(&heard(&[]), 10), (0, 0));
    }

    #[test]
    fn change_is_only_given_over_whole_stretches() {
        // Seven days against the seven before, today (20) left out.
        let mut days = heard(&(0..=20).collect::<Vec<_>>());
        for d in 13..=19 {
            days.insert(d, (2, 120_000));
        }
        assert_eq!(delta(&days, 7, 20), Some(100));
        // The log starts inside the earlier stretch: no comparison.
        assert_eq!(delta(&heard(&[10, 15, 19]), 7, 20), None);
        assert_eq!(delta(&days, 0, 20), None);
    }

    #[test]
    fn times_read_plainly() {
        assert_eq!(length(0), "0 min");
        assert_eq!(length(20_000), "1 min");
        assert_eq!(length(7_200_000), "2 h");
        assert_eq!(length(7_500_000), "2 h 5 min");
    }

    /// A run of its own (see `limits::Tag::run`), so its log is its own.
    fn own_run<R>(f: impl FnOnce(&std::path::Path) -> R) -> R {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let run = (nanos & 0xffff_ffff_0000) | 0x8000 | NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let dir = config::dir().join(format!("import-test-{run}"));
            std::fs::create_dir_all(&dir).unwrap();
            let out = f(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::remove_file(file());
            out
        })
    }

    fn lines() -> usize {
        std::fs::read_to_string(file()).unwrap_or_default().lines().count()
    }

    /// A `.zip` of these files: (name, bytes, deflated, the size it claims when not its own).
    fn zip_of(files: &[(&str, &[u8], bool, Option<u32>)]) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, bytes, deflated, claims) in files {
            let packed = if *deflated {
                let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(bytes).unwrap();
                e.finish().unwrap()
            } else {
                bytes.to_vec()
            };
            let mut crc = flate2::Crc::new();
            crc.update(bytes);
            let (method, size, at) = (if *deflated { 8u16 } else { 0 }, claims.unwrap_or(bytes.len() as u32), out.len() as u32);
            let common = |b: &mut Vec<u8>| {
                for x in [&20u16.to_le_bytes()[..], &0u16.to_le_bytes(), &method.to_le_bytes(), &0u32.to_le_bytes(), &crc.sum().to_le_bytes(), &(packed.len() as u32).to_le_bytes(), &size.to_le_bytes(), &(name.len() as u16).to_le_bytes(), &0u16.to_le_bytes()] {
                    b.extend_from_slice(x);
                }
            };
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            common(&mut out);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);
            dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            dir.extend_from_slice(&20u16.to_le_bytes());
            common(&mut dir);
            for x in [&0u16.to_le_bytes()[..], &0u16.to_le_bytes(), &0u16.to_le_bytes(), &0u32.to_le_bytes(), &at.to_le_bytes()] {
                dir.extend_from_slice(x);
            }
            dir.extend_from_slice(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend_from_slice(&dir);
        for x in [&0x0605_4b50u32.to_le_bytes()[..], &0u16.to_le_bytes(), &0u16.to_le_bytes(), &(files.len() as u16).to_le_bytes(), &(files.len() as u16).to_le_bytes(), &(dir.len() as u32).to_le_bytes(), &start.to_le_bytes(), &0u16.to_le_bytes()] {
            out.extend_from_slice(x);
        }
        out
    }

    const EXTENDED: &str = r#"[
        {"ts":"2023-05-01T12:34:56Z","platform":"windows","ms_played":200000,"conn_country":"NL","ip_addr":"203.0.113.7","master_metadata_track_name":"Say So","master_metadata_album_artist_name":"Doja Cat","master_metadata_album_album_name":"Hot Pink","spotify_track_uri":"spotify:track:3Dv1eDb0MEgF93GpLXlucZ","incognito_mode":false},
        {"ts":"2023-05-01T12:38:20Z","platform":"windows","ms_played":200000,"conn_country":"NL","ip_addr":"203.0.113.7","master_metadata_track_name":"Say So","master_metadata_album_artist_name":"Doja Cat","master_metadata_album_album_name":"Hot Pink","spotify_track_uri":"spotify:track:3Dv1eDb0MEgF93GpLXlucZ","incognito_mode":false},
        {"ts":"2023-05-01T13:00:00Z","ms_played":900000,"master_metadata_track_name":null,"master_metadata_album_artist_name":null,"episode_name":"A podcast","spotify_episode_uri":"spotify:episode:x"},
        {"ts":"2023-05-01T13:05:00Z","ms_played":240000,"master_metadata_track_name":"Blinding Lights","master_metadata_album_artist_name":"The Weeknd","spotify_track_uri":"spotify:track:0VjIjW4GlUZAMYd2vXMi3b","incognito_mode":true},
        {"ts":"2023-05-01T13:10:00Z","ms_played":29999,"master_metadata_track_name":"Levitating","master_metadata_album_artist_name":"Dua Lipa","spotify_track_uri":"spotify:track:39LLxExYz6ewLAcYrzQQyP"},
        {"ts":"2023-05-01T13:20:00Z","ms_played":30000,"master_metadata_track_name":"Levitating","master_metadata_album_artist_name":"Dua Lipa","spotify_track_uri":"spotify:track:39LLxExYz6ewLAcYrzQQyP"}
    ]"#;

    /// The same afternoon in the account data's shorter history: no links, to the minute.
    const ACCOUNT: &str = r#"[
        {"endTime":"2023-05-01 12:34","artistName":"Doja Cat","trackName":"Say So","msPlayed":200000},
        {"endTime":"2023-05-02 09:00","artistName":"Common","trackName":"GO!","msPlayed":180000},
        {"endTime":"2023-05-02 10:00","artistName":"","trackName":"","msPlayed":180000}
    ]"#;

    /// What each kind of export holds is read by its own rules: a private session, a
    /// podcast and a listen under thirty seconds are left out (29 999 ms is, 30 000 ms
    /// isn't), and nothing of where it was played from is kept.
    #[test]
    fn extended_and_account_exports_are_read_by_the_rules() {
        let plays = parse_export(EXTENDED);
        let got: Vec<(&str, u32)> = plays.iter().map(|p| (p.name.as_str(), p.ms)).collect();
        assert_eq!(got, [("Say So", 200_000), ("Say So", 200_000), ("Levitating", 30_000)]);
        assert!(plays.iter().all(|p| p.from == "spotify-export" && p.uri.starts_with("spotify:track:")));
        let kept: String = plays.iter().map(|p| serde_json::to_string(p).unwrap()).collect();
        assert!(!kept.contains("203.0.113.7") && !kept.contains("NL") && !kept.contains("windows"), "{kept}");
        let basic = parse_export(ACCOUNT);
        assert_eq!(basic.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Say So", "GO!"]);
        assert!(basic[0].uri.starts_with("import:"));
        assert!(parse_export("not json").is_empty());
    }

    /// Listens imported from Apple Music (its library's last plays, its privacy export)
    /// go in the log once: importing the same file again adds nothing, and a listen
    /// noobify itself logged of the same song at the same time is not counted twice.
    #[test]
    fn listens_imported_from_apple_are_added_once() {
        own_run(|_| {
            let play = |name: &str, at: u64| Play { at, ms: 200_000, dur: 200_000, name: name.into(), artist: "Daft Punk".into(), uri: crate::resolve::named_uri("Daft Punk", name), from: "apple-privacy".into(), ..Default::default() };
            append(&[Play { from: String::new(), ..play("Aerodynamic", 1_000_120) }]).unwrap();
            let plays = vec![play("One More Time", 1_000_000), play("Aerodynamic", 1_000_000), play("One More Time", 2_000_000), Play { artist: String::new(), ..play("No artist", 3_000_000) }];
            assert_eq!(import_plays(plays.clone()).unwrap(), (2, 2));
            assert_eq!(import_plays(plays).unwrap(), (0, 4));
            assert_eq!(lines(), 3);
            assert!(load().iter().filter(|p| p.from == "apple-privacy").all(|p| crate::resolve::is_named(&p.uri)));
        });
    }

    /// A `.zip` straight from Spotify is read in memory at any depth, only its
    /// listening history; importing it again adds nothing; and where both kinds hold
    /// the same listen, it is kept once.
    #[test]
    fn a_zip_of_the_export_is_imported_once_whatever_its_depth() {
        own_run(|dir| {
            let zip = dir.join("my_spotify_data.zip");
            let profile = br#"{"username":"someone","country":"NL"}"#;
            std::fs::write(
                &zip,
                zip_of(&[
                    ("Spotify Extended Streaming History/Streaming_History_Audio_2023.json", EXTENDED.as_bytes(), true, None),
                    ("Spotify Account Data/deeper/StreamingHistory_music_0.json", ACCOUNT.as_bytes(), false, None),
                    ("Spotify Account Data/Userdata.json", profile, true, None),
                ]),
            )
            .unwrap();
            assert!(is_history_drop(&zip));
            // Say So twice (two real listens three minutes apart), Levitating, and GO!:
            // the account data's Say So is the extended history's first.
            assert_eq!(import_spotify(std::slice::from_ref(&zip)).unwrap(), (4, 1));
            assert_eq!(lines(), 4);
            assert_eq!(import_spotify(std::slice::from_ref(&zip)).unwrap(), (0, 5));
            assert_eq!(lines(), 4);
            // The same files unzipped, dropped as `.json` or picked as a folder: already here.
            let json = dir.join("Streaming_History_Audio_2023.json");
            std::fs::write(&json, EXTENDED).unwrap();
            assert!(is_history_drop(&json));
            assert_eq!(import_spotify(&[json]).unwrap(), (0, 3));
            assert_eq!(import_spotify(&[dir.to_path_buf()]).unwrap(), (0, 8));
            // Nothing else is taken for it.
            let other = dir.join("noobify-playlist.json");
            std::fs::write(&other, "[]").unwrap();
            assert!(!is_history_drop(&other));
            let plain = dir.join("photos.zip");
            std::fs::write(&plain, zip_of(&[("Userdata.json", profile, false, None)])).unwrap();
            assert!(!is_history_drop(&plain));
            assert!(import_spotify(&[plain, other]).is_err());
        });
    }

    /// A `.zip` naming a file outside itself, one too big, or one that can't be read
    /// whole is refused, and nothing of it is imported, not even its good files.
    #[test]
    fn a_zip_that_reaches_outside_or_is_too_big_imports_nothing() {
        own_run(|dir| {
            let good = ("Spotify Extended Streaming History/Streaming_History_Audio_2023.json", EXTENDED.as_bytes(), true, None);
            // The list of files claims to be 17 MB: not read into memory.
            let mut huge_list = zip_of(&[good]);
            let end = huge_list.len() - 22;
            huge_list[end + 12..end + 16].copy_from_slice(&(zip::DIR_MAX as u32 + 1).to_le_bytes());
            // Split over two disks.
            let mut split = zip_of(&[good]);
            let end = split.len() - 22;
            split[end + 4..end + 6].copy_from_slice(&1u16.to_le_bytes());
            // A file whose size is given in ZIP64's extra field.
            let mut zip64 = zip_of(&[good]);
            let end = zip64.len() - 22;
            let list = u32::from_le_bytes(zip64[end + 16..end + 20].try_into().unwrap()) as usize;
            zip64[list + 24..list + 28].copy_from_slice(&u32::MAX.to_le_bytes());
            let cases: [(&str, Vec<u8>); 9] = [
                ("slip", zip_of(&[good, ("../../Streaming_History_Audio_2024.json", EXTENDED.as_bytes(), true, None)])),
                ("nul", zip_of(&[good, ("Streaming_History_Audio_2024.json\0../../x", EXTENDED.as_bytes(), true, None)])),
                ("huge list", huge_list),
                ("split", split),
                ("zip64", zip64),
                ("rooted", zip_of(&[good, ("/Windows/Streaming_History_Audio_2024.json", EXTENDED.as_bytes(), true, None)])),
                ("huge", zip_of(&[good, ("Streaming_History_Audio_2024.json", EXTENDED.as_bytes(), true, Some(ZIP_ENTRY_MAX as u32 + 1))])),
                ("lying", zip_of(&[good, ("Streaming_History_Audio_2024.json", EXTENDED.as_bytes(), true, Some(10))])),
                ("all too big", zip_of(&(0..6).map(|_| ("x/StreamingHistory_music_0.json", ACCOUNT.as_bytes(), false, Some(190 * 1024 * 1024))).collect::<Vec<_>>())),
            ];
            for (what, bytes) in cases {
                let zip = dir.join(format!("{}.zip", what.replace(' ', "-")));
                std::fs::write(&zip, bytes).unwrap();
                assert!(import_spotify(&[zip]).is_err(), "{what}");
                assert_eq!(lines(), 0, "{what}");
            }
            assert!(zip::strays("a/../b.json") && zip::strays("C:/x.json") && zip::strays("\\x.json") && zip::strays("Streaming_History_Audio_1.json\0.txt"));
            assert!(!zip::strays("Spotify Account Data/StreamingHistory_music_0.json"));
            // Unpacked, a file is never let grow past its limit.
            let zip = dir.join("big.zip");
            std::fs::write(&zip, zip_of(&[good])).unwrap();
            let entries = zip::entries(&zip).unwrap();
            assert!(zip::read(&zip, &entries[0], 100).is_err());
            assert!(zip::read(&zip, &entries[0], ZIP_ENTRY_MAX).is_ok_and(|text| text == EXTENDED));
        });
    }

    /// What is unpacked of every `.zip` in one import is counted up as it is unpacked,
    /// so neither a size a `.zip` lies about nor several `.zip`s together get past the
    /// limit for all of them.
    #[test]
    fn what_is_unpacked_in_all_is_counted_whatever_the_zips_say() {
        own_run(|dir| {
            let len = EXTENDED.len() as u64;
            let one = |name: &str, claims: Option<u32>| {
                let zip = dir.join(name);
                std::fs::write(&zip, zip_of(&[("Streaming_History_Audio_2023.json", EXTENDED.as_bytes(), true, claims)])).unwrap();
                zip
            };
            let (a, b) = (one("a.zip", None), one("b.zip", None));
            let count = |paths: &[std::path::PathBuf], total: u64| open_within(paths, ZIP_ENTRY_MAX, total, |_, _| {});
            assert_eq!(count(&[a.clone(), b.clone()], 2 * len), Ok(2));
            assert_eq!(count(&[a.clone(), b.clone()], len + len / 2), Err("That .zip is too big to be Spotify's export".to_owned()));
            // Says it is 10 bytes: unpacked only as far as the limit, then refused.
            let lying = one("lying.zip", Some(10));
            assert!(count(&[lying.clone()], len / 2).is_err());
            assert!(count(&[lying], 10 * len).is_err());
        });
    }

    /// The end of a `.zip` is found where it really is, not at its signature written
    /// in the `.zip`'s comment.
    #[test]
    fn a_zip_s_comment_is_not_taken_for_its_end() {
        own_run(|dir| {
            let mut bytes = zip_of(&[("Streaming_History_Audio_2023.json", EXTENDED.as_bytes(), true, None)]);
            let mut comment = b"see PK\x05\x06".to_vec();
            comment.extend_from_slice(&[0xff; 18]);
            let end = bytes.len() - 22;
            bytes[end + 20..end + 22].copy_from_slice(&(comment.len() as u16).to_le_bytes());
            bytes.extend_from_slice(&comment);
            let zip = dir.join("commented.zip");
            std::fs::write(&zip, bytes).unwrap();
            assert_eq!(zip::entries(&zip).unwrap().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Streaming_History_Audio_2023.json"]);
            assert_eq!(import_spotify(&[zip]).unwrap(), (3, 0));
        });
    }

    /// Picking a folder passes over `.zip`s in it that aren't Spotify's export (broken,
    /// or with no listening history), but one picked itself that can't be read is refused.
    #[test]
    fn a_folder_s_other_zips_are_passed_over() {
        own_run(|dir| {
            let folder = dir.join("Downloads");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("broken.zip"), b"not a zip at all").unwrap();
            std::fs::write(folder.join("photos.zip"), zip_of(&[("Userdata.json", b"{}", false, None)])).unwrap();
            std::fs::write(folder.join("Streaming_History_Audio_2023.json"), EXTENDED).unwrap();
            assert_eq!(import_spotify(std::slice::from_ref(&folder)).unwrap(), (3, 0));
            assert!(import_spotify(&[folder.join("broken.zip")]).is_err());
            assert_eq!(lines(), 3);
        });
    }

    /// A listen exported with its song's link is the same listen within five seconds
    /// of that link; any other line, noobify's own or one without a link, is the same
    /// song within ten minutes.
    #[test]
    fn the_same_listen_is_told_from_another_one() {
        let at = 1_700_000_000;
        let exported = |uri: &str, at: u64| Play { at, ms: 200_000, uri: uri.into(), name: "Say So".into(), artist: "Doja Cat".into(), from: "spotify-export".into(), ..Default::default() };
        let seen = Seen::of(&[exported("spotify:track:a", at)]);
        assert!(seen.has_export(&exported("spotify:track:a", at + 5)));
        assert!(!seen.has_export(&exported("spotify:track:a", at + 6)));
        assert!(!seen.has_export(&exported("spotify:track:a", at - 200)));
        // No link: by song.
        assert!(seen.has_export(&exported("import:doja cat:say so", at + 590)));
        // Played in noobify, from YouTube: by song.
        let own = Play { at, ms: 200_000, uri: "youtube:pok8H_KF1FA".into(), name: "Say So".into(), artist: "Doja Cat".into(), ..Default::default() };
        let seen = Seen::of(&[own]);
        assert!(seen.has_export(&exported("spotify:track:a", at + 590)));
        assert!(!seen.has_export(&exported("spotify:track:a", at + 700)));
    }

    /// The log is read once, kept while it stands, and read again once it changes.
    #[test]
    fn the_log_is_read_again_only_once_it_changes() {
        own_run(|_| {
            assert!(shared().is_empty());
            note(&Track { uri: "spotify:track:3Dv1eDb0MEgF93GpLXlucZ".into(), name: "Say So".into(), artists: "Doja Cat".into(), duration_ms: 200_000, ..Default::default() }, 1_700_000_000, 200_000);
            let (a, b) = (shared(), shared());
            assert!(std::sync::Arc::ptr_eq(&a, &b) && a.len() == 1);
            note(&Track { uri: "youtube:fHI8X4OXluQ".into(), name: "Blinding Lights".into(), artists: "The Weeknd".into(), duration_ms: 200_000, ..Default::default() }, 1_700_000_300, 200_000);
            let c = shared();
            assert!(!std::sync::Arc::ptr_eq(&a, &c));
            assert_eq!(c.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Say So", "Blinding Lights"]);
            assert_eq!(load().len(), 2);
            // Rewritten to the same length: still read again.
            let text = std::fs::read_to_string(file()).unwrap().replace("Say So", "Say No");
            // (At once, in the same tick of the file's time of change.)
            std::fs::write(file_for_tests(), text).unwrap();
            assert_eq!(shared()[0].name, "Say No");
        });
    }

    /// The taste of the whole log: by how much each artist was heard, not how lately;
    /// an artist heard once, or for less than five minutes in all, is not taste.
    #[test]
    fn the_whole_log_gives_a_taste() {
        own_run(|_| {
            let mut log = Vec::new();
            let mut play = |name: &str, artist: &str, at: u64, ms: u32| log.push(Play { at, ms, uri: format!("import:{artist}:{name}"), name: name.into(), artist: artist.into(), from: "spotify-export".into(), ..Default::default() });
            for i in 0..30 {
                play("Smooth Operator", "Sade", 1_500_000_000 + i * 600, 240_000);
            }
            for i in 0..5 {
                play("Get Lucky", "Daft Punk", 1_600_000_000 + i * 600, 240_000);
            }
            play("Hello", "Adele", 1_600_100_000, 290_000);
            play("Shake It Off", "Taylor Swift", 1_600_200_000, 20_000);
            play("Shake It Off", "Taylor Swift", 1_600_300_000, 20_000);
            append(&log).unwrap();
            let seed = taste_seed(10);
            assert_eq!(seed.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), ["Sade", "Daft Punk"]);
            assert_eq!(seed[0].1, 1.0);
            assert!((seed[1].1 - (5.0f32 / 30.0).sqrt()).abs() < 1e-4);
            assert_eq!(taste_seed(1).len(), 1);
        });
    }

    /// A song from Spotify's recently played began its length before the time Spotify
    /// gives, so a twenty-minute one is the listen noobify logged when it began.
    #[test]
    fn a_long_song_from_recently_played_is_the_listen_noobify_logged() {
        own_run(|_| {
            // Twenty minutes long, begun at `began`: Spotify says it was played at its end.
            let mix = Track { uri: "spotify:track:4u7EnebtmKWzUH433cf5Qv".into(), name: "Bohemian Rhapsody".into(), artists: "Queen".into(), duration_ms: 1_200_000, ..Default::default() };
            let began = 1_700_000_000;
            note(&mix, began, 1_200_000);
            assert_eq!(keep_recent(&[(mix.clone(), began + 1_200)]), 0);
            // And the export's line of it, which gives its end too.
            let exported = Play { at: began, ms: 1_200_000, uri: mix.uri.clone(), name: mix.name.clone(), artist: "Queen".into(), from: "spotify-export".into(), ..Default::default() };
            append(&[exported]).unwrap();
            assert_eq!(keep_recent(&[(mix, began + 1_200 + 3)]), 0);
            assert_eq!(lines(), 2);
        });
    }

    /// Spotify's recently played is kept once, however often it is asked for, and a
    /// song noobify itself logged is not added again.
    #[test]
    fn spotify_s_recently_played_is_kept_once() {
        own_run(|_| {
            let song = |uri: &str, name: &str, artist: &str| Track { uri: uri.into(), name: name.into(), artists: artist.into(), duration_ms: 200_000, ..Default::default() };
            let (say_so, lights) = (song("spotify:track:3Dv1eDb0MEgF93GpLXlucZ", "Say So", "Doja Cat"), song("spotify:track:0VjIjW4GlUZAMYd2vXMi3b", "Blinding Lights", "The Weeknd"));
            note(&lights, 1_700_000_000, 200_000);
            let recent = vec![(say_so.clone(), 1_700_001_000), (say_so.clone(), 1_700_000_800), (lights.clone(), 1_700_000_200), (song("youtube:x", "Elsewhere", "X"), 1_700_000_100), (say_so.clone(), 0)];
            assert_eq!(keep_recent(&recent), 2);
            assert_eq!(keep_recent(&recent), 0);
            let kept: Vec<(String, u64)> = shared().iter().filter(|p| p.from == "spotify-recent").map(|p| (p.name.clone(), p.at)).collect();
            // Each as begun its length (200 s) before Spotify says it was played.
            assert_eq!(kept, [("Say So".to_owned(), 1_700_000_600), ("Say So".to_owned(), 1_700_000_800)]);
            assert_eq!(lines(), 3);
        });
    }

    /// Turned off in Settings, plays from other Spotify devices are not added to the
    /// stats; turned back on, they are, once.
    #[test]
    fn plays_from_other_spotify_devices_are_left_out_when_turned_off() {
        own_run(|_| {
            let say_so = Track { uri: "spotify:track:3Dv1eDb0MEgF93GpLXlucZ".into(), name: "Say So".into(), artists: "Doja Cat".into(), duration_ms: 200_000, ..Default::default() };
            let recent = vec![(say_so, 1_700_001_000)];
            assert_eq!(keep_recent_if(false, &recent), 0);
            assert_eq!(lines(), 0);
            assert!(shared().iter().all(|p| p.from != "spotify-recent"));
            assert_eq!(keep_recent_if(true, &recent), 1);
            assert_eq!(keep_recent_if(true, &recent), 0);
            assert_eq!(lines(), 1);
        });
    }

    /// Held over the window, a file is told by its name alone: none of these exist, so
    /// any read would come up empty, and a `.zip` named as Spotify's export that is not
    /// one still words as history. Letting go reads what is really in it.
    #[test]
    fn files_held_over_the_window_are_told_by_name_and_dropped_ones_by_contents() {
        own_run(|dir| {
            let gone = dir.join("not-there");
            let kind = |name: &str| hover_kind(&gone.join(name));
            assert_eq!(kind("my_spotify_data.zip"), Some(HoverKind::History));
            assert_eq!(kind("Streaming_History_Audio_2019-2021_0.json"), Some(HoverKind::History));
            assert_eq!(kind("StreamingHistory_music_0.json"), Some(HoverKind::History));
            assert_eq!(kind("endsong_3.json"), Some(HoverKind::History));
            assert_eq!(kind("Library.xml"), Some(HoverKind::Library));
            assert_eq!(kind("iTunes Music Library.xml"), Some(HoverKind::Library));
            assert_eq!(kind("songs.csv"), Some(HoverKind::Library));
            assert_eq!(kind("Apple Media Services information.zip"), Some(HoverKind::Library));
            assert_eq!(kind("download.zip"), Some(HoverKind::Either));
            assert_eq!(kind("feed.xml"), Some(HoverKind::Either));
            assert_eq!(kind("noobify-playlist.json"), None);
            assert_eq!(kind("song.mp3"), None);
            assert!(!gone.exists());
            // Named as the export, but not a `.zip` at all: dropped, it is not history.
            let fake = dir.join("my_spotify_data.zip");
            std::fs::write(&fake, b"not a zip").unwrap();
            assert_eq!(hover_kind(&fake), Some(HoverKind::History));
            assert!(!is_history_drop(&fake));
            // The export under a name that says nothing: held, either; dropped, history.
            let real = dir.join("download.zip");
            std::fs::write(&real, zip_of(&[("Spotify Extended Streaming History/Streaming_History_Audio_2023.json", EXTENDED.as_bytes(), true, None)])).unwrap();
            assert_eq!(hover_kind(&real), Some(HoverKind::Either));
            assert!(is_history_drop(&real));
        });
    }

    /// How long a few years of imported history take to read: 300,000 lines. Run by
    /// hand: `cargo test bench_300k -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_300k_plays_cold_warm_and_taste() {
        own_run(|_| {
            const ROWS: usize = 300_000;
            let path = file_for_tests();
            let start = std::time::Instant::now();
            let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
            // About 3,000 artists of 12 songs each, heard unevenly (some far more than
            // others), a tenth of them YouTube videos titled "Artist - Song".
            let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
            let mut next = || {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed
            };
            for i in 0..ROWS {
                let r = next();
                let artist = ((r % 3000) * (r % 3000) / 3000) as usize;
                let song = (r >> 20) as usize % 12;
                let video = (r >> 40) % 10 == 0;
                let at = 1_500_000_000 + i as u64 * 300;
                let play = if video {
                    Play { at, ms: 180_000, uri: format!("youtube:{:011x}", r & 0xfff_ffff_ffff), name: format!("Artist {artist} - Song {song} (Official Video)"), artist: format!("Channel {artist}"), dur: 200_000, ..Default::default() }
                } else {
                    let from = if i % 2 == 0 { "spotify-export".to_owned() } else { String::new() };
                    Play { at, ms: (r >> 8) as u32 % 240_000, uri: format!("spotify:track:{:022x}", (artist * 12 + song) as u64 * 0x9e37_79b9), name: format!("Song {song}"), artist: format!("Artist {artist}"), album: format!("Album {}", song / 4), art: Some(format!("https://i.scdn.co/image/ab67616d0000b273{artist:024x}")), dur: 240_000, from, ..Default::default() }
                };
                writeln!(out, "{}", serde_json::to_string(&play).unwrap()).unwrap();
            }
            drop(out);
            let bytes = std::fs::metadata(&path).unwrap().len();
            let made = start.elapsed();
            changed();
            let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            let cold = shared();
            let cold_ms = ms(t);
            assert_eq!(cold.len(), ROWS);
            let t = std::time::Instant::now();
            let warm = shared();
            let warm_shared_ms = ms(t);
            assert!(std::sync::Arc::ptr_eq(&cold, &warm));
            let t = std::time::Instant::now();
            let copy = load();
            let warm_load_ms = ms(t);
            assert_eq!(copy.len(), ROWS);
            drop(copy);
            let t = std::time::Instant::now();
            let taste = taste_seed(30);
            let taste_cold_ms = ms(t);
            let t = std::time::Instant::now();
            let again = taste_seed(30);
            let taste_warm_ms = ms(t);
            assert_eq!(taste, again);
            assert!(!taste.is_empty());
            // Where the cold read goes: reading the file, parsing, sorting, tidying.
            let t = std::time::Instant::now();
            let text = std::fs::read_to_string(&path).unwrap();
            let read_ms = ms(t);
            let t = std::time::Instant::now();
            let mut plays: Vec<Play> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
            let parse_ms = ms(t);
            let t = std::time::Instant::now();
            plays.sort_by_key(|p| p.at);
            let sort_ms = ms(t);
            let t = std::time::Instant::now();
            plays.iter_mut().for_each(tidy);
            let tidy_ms = ms(t);
            let t = std::time::Instant::now();
            leads(&mut plays);
            let leads_ms = ms(t);
            let held: usize = cold.iter().map(|p| std::mem::size_of::<Play>() + p.uri.len() + p.name.len() + p.artist.len() + p.album.len() + p.art.as_ref().map_or(0, String::len) + p.from.len() + p.credit.len()).sum();
            println!("bench_300k: {ROWS} rows, {:.1} MB on disk, ~{:.1} MB held (structs and string bytes, not allocator overhead); written in {} ms", bytes as f64 / 1e6, held as f64 / 1e6, made.as_millis());
            println!("bench_300k: cold shared() {cold_ms:.1} ms; warm shared() {warm_shared_ms:.3} ms; warm load() (a copy) {warm_load_ms:.1} ms");
            println!("bench_300k: taste_seed first {taste_cold_ms:.1} ms; again {taste_warm_ms:.3} ms");
            println!("bench_300k: cold read split: read {read_ms:.1} ms, parse {parse_ms:.1} ms, sort {sort_ms:.1} ms, tidy {tidy_ms:.1} ms, leads {leads_ms:.1} ms");
        });
    }
}

/// A card's rich parts (`rich`): each only where there is enough listening for it, a
/// listen's day and hour its own (summer time and all), nothing looked up.
#[cfg(test)]
mod rich_tests {
    use super::*;
    use crate::stats_card::{Personality, Pick};

    /// Thursday 10 December 2026, and the moment `h` hours into it, local time `off`
    /// seconds from UTC.
    fn today() -> i64 {
        from_civil(2026, 12, 10)
    }
    fn at(day: i64, h: f64, off: i64) -> u64 {
        (day * 86_400 + (h * 3600.0) as i64 - off) as u64
    }
    fn play(at: u64, name: &str, artist: &str, uri: &str) -> Play {
        Play { at, ms: 200_000, dur: 200_000, uri: uri.into(), name: name.into(), artist: artist.into(), album: format!("{artist} LP"), ..Default::default() }
    }
    fn utc() -> Lookups<'static> {
        Lookups { offset_at: &|_| 0, kinds: &|_| None, styles: &|_| Vec::new() }
    }

    #[test]
    fn a_brand_new_listener_and_one_play_claim_nothing() {
        let r = rich(&[], today() - 29, today(), today(), &utc());
        assert_eq!(r, crate::stats_card::Rich::default());
        let one = [play(at(today(), 2.0, 0), "Song", "Ana", "youtube:abcdefghijk")];
        let r = rich(&one, today() - 29, today(), today(), &utc());
        assert!(r.rhythm.is_none() && r.sources.is_empty() && r.on_repeat.is_none() && r.find.is_none());
        assert!(r.best_streak.is_none() && r.milestones.is_empty() && r.dna.is_empty() && r.styles.is_empty());
    }

    #[test]
    fn a_listen_that_began_before_midnight_is_of_that_day_and_hour() {
        // 23:58 on Sunday the 13th, heard on past midnight into Monday.
        let sunday = from_civil(2026, 12, 13);
        let late = Play { ms: 600_000, ..play(at(sunday, 23.0 + 58.0 / 60.0, 0), "Late", "Ana", "youtube:abcdefghijk") };
        let look = utc();
        assert_eq!(in_days(std::slice::from_ref(&late), sunday, sunday, &look).len(), 1);
        assert!(in_days(std::slice::from_ref(&late), sunday + 1, sunday + 1, &look).is_empty());
        // So Monday's week has none of it, and Sunday's has it.
        let (from, to) = crate::stats_card::Span::Week.days(sunday + 1, None);
        assert!(in_days(std::slice::from_ref(&late), from, to, &look).is_empty());
        let (from, to) = crate::stats_card::Span::Week.days(sunday, None);
        assert_eq!(in_days(std::slice::from_ref(&late), from, to, &look).len(), 1);
    }

    #[test]
    fn each_listen_is_at_its_own_hour_across_summer_time_and_zones() {
        // A zone an hour ahead in summer (before day `switch`), on UTC after: 30 nights
        // at 23:30 local, half in summer, half in winter, all at 23 local.
        let switch = today() - 15;
        let dst = move |at: u64| if (at as i64).div_euclid(86_400) < switch { 3600 } else { 0 };
        let look = Lookups { offset_at: &dst, kinds: &|_| None, styles: &|_| Vec::new() };
        let plays: Vec<Play> = (0..30).map(|k| today() - 29 + k).map(|d| play(at(d, 23.5, dst((d * 86_400) as u64)), "Night", "Ana", "youtube:abcdefghijk")).collect();
        let r = rich(&plays, today() - 29, today(), today(), &look);
        let rhythm = r.rhythm.expect("30 plays over 30 days");
        assert_eq!(rhythm.hours[23], 30, "{:?}", rhythm.hours);
        assert_eq!((rhythm.peak, rhythm.who), (23, Personality::NightOwl));
        // Read with UTC alone, the summer ones would fall on the hour after, 00:30
        // of the next day: the rhythm is the zone's own.
        let as_utc = rich(&plays, today() - 29, today(), today(), &utc());
        assert_ne!(as_utc.rhythm.unwrap().hours[23], 30);
        // Far east and far west: the same listening at 8 AM local is an early bird.
        for off in [14 * 3600, -12 * 3600, 5 * 3600 + 1800] {
            let o = move |_: u64| off;
            let look = Lookups { offset_at: &o, kinds: &|_| None, styles: &|_| Vec::new() };
            let plays: Vec<Play> = (0..25).map(|k| play(at(today() - (k % 5), 8.25, off), "Up", "Bo", "youtube:abcdefghijk")).collect();
            let r = rich(&plays, today() - 29, today(), today(), &look);
            assert_eq!(r.rhythm.map(|r| (r.peak, r.who)), Some((8, Personality::EarlyBird)), "{off}");
        }
    }

    #[test]
    fn where_it_was_played_from_is_by_time_and_a_local_file_is_never_named() {
        let mut plays = Vec::new();
        for k in 0..58 {
            plays.push(play(at(today() - (k % 20), 12.0, 0), &format!("Y{k}"), "Ana", "youtube:abcdefghijk"));
        }
        for k in 0..24 {
            plays.push(play(at(today() - (k % 20), 13.0, 0), &format!("L{k}"), "Bo", "local:C:/Users/me/Music/Secret Folder/track.flac"));
        }
        for k in 0..18 {
            plays.push(play(at(today() - (k % 20), 14.0, 0), &format!("S{k}"), "Cy", "soundcloud:tracks:123"));
        }
        // A listen that says where it is from by nothing is left out of the shares.
        plays.push(play(at(today(), 15.0, 0), "Who knows", "Dee", "import:9"));
        let r = rich(&plays, today() - 29, today(), today(), &utc());
        assert_eq!(r.sources, [("YouTube", 58), ("Local files", 24), ("SoundCloud", 18)]);
        assert_eq!(crate::stats_card::sources_said(&r.sources), "58% YouTube \u{b7} 24% Local files \u{b7} 18% SoundCloud");
        let said = format!("{r:?}");
        assert!(!said.contains("Secret") && !said.contains("flac") && !said.contains("C:/"), "{said}");
        // Too little listening (under ten minutes, or five plays) says nothing of it.
        let r = rich(&plays[..4], today() - 29, today(), today(), &utc());
        assert!(r.sources.is_empty());
        // Without any local files there is no "Local files", nor a 0% of anything.
        let r = rich(&plays[..58], today() - 29, today(), today(), &utc());
        assert_eq!(r.sources, [("YouTube", 100)]);
    }

    #[test]
    fn the_song_on_repeat_is_three_plays_in_a_day_and_a_tie_goes_to_the_latest() {
        let mut plays = Vec::new();
        for (day, n, name) in [(today() - 6, 9, "Nine"), (today() - 3, 9, "Also nine"), (today() - 1, 2, "Two")] {
            for k in 0..n {
                plays.push(play(at(day, 10.0 + k as f64 * 0.1, 0), name, "Ana", "youtube:abcdefghijk"));
            }
        }
        let r = rich(&plays, today() - 29, today(), today(), &utc());
        let (song, times, day) = r.on_repeat.expect("nine in a day");
        assert_eq!((song.name.as_str(), times, day), ("Also nine", 9, today() - 3));
        // Twice in a day is nothing on repeat.
        let r = rich(&plays[18..], today() - 29, today(), today(), &utc());
        assert!(r.on_repeat.is_none());
    }

    #[test]
    fn a_find_is_a_song_first_heard_in_the_span_played_twice_or_more() {
        let old = play(at(today() - 60, 12.0, 0), "Old", "Ana", "youtube:abcdefghijk");
        let mut plays = vec![old.clone(), play(at(today() - 2, 12.0, 0), "Old", "Ana", "youtube:abcdefghijk")];
        for k in 0..4 {
            plays.push(play(at(today() - 1, 12.0 + k as f64, 0), "New love", "Bo", "youtube:bbbbbbbbbbb"));
        }
        plays.push(play(at(today(), 9.0, 0), "Once", "Cy", "youtube:ccccccccccc"));
        let r = rich(&plays, today() - 29, today(), today(), &utc());
        let (find, new) = r.find.expect("a find");
        assert_eq!((find, new), (Pick { name: "New love".into(), by: "Bo".into(), art: None }, 2));
        // A find played once is no find; and all time has nothing older to be new against.
        let r = rich(&[old.clone(), plays[6].clone()], today() - 29, today(), today(), &utc());
        assert!(r.find.is_none());
        let r = rich(&plays, today() - 60, today(), today(), &utc());
        assert!(r.find.is_none());
    }

    #[test]
    fn the_best_streak_is_said_only_when_longer_than_the_one_now_and_milestones_are_round() {
        // Eight days in a row three weeks back, then today alone.
        let mut plays: Vec<Play> = (0..8).map(|k| play(at(today() - 25 + k, 12.0, 0), "S", "Ana", "youtube:abcdefghijk")).collect();
        plays.push(play(at(today(), 12.0, 0), "S", "Ana", "youtube:abcdefghijk"));
        let r = rich(&plays, today() - 29, today(), today(), &utc());
        assert_eq!(r.best_streak, Some(8));
        // A best that is the streak now, or under three days, isn't said.
        let r = rich(&plays[..2], today() - 29, today(), today(), &utc());
        assert_eq!(r.best_streak, None);
        assert!(r.milestones.is_empty());
        // 1,000 plays and 100 hours: each said at its largest round count reached.
        let lots: Vec<Play> = (0..1_050).map(|k| Play { ms: 400_000, ..play(at(today() - (k % 300), 12.0, 0), "S", "Ana", "youtube:abcdefghijk") }).collect();
        let r = rich(&lots, today() - 400, today(), today(), &utc());
        assert_eq!(r.milestones, ["1,000 plays", "100 hours"]);
        // 99 plays is no milestone.
        let r = rich(&lots[..99], today() - 400, today(), today(), &utc());
        assert!(r.milestones.iter().all(|m| !m.contains("plays")), "{:?}", r.milestones);
    }

    #[test]
    fn the_sound_is_told_only_from_what_is_kept_and_only_when_most_of_it_is_known() {
        // Ana is electronic, Bo hip-hop, Cy unknown.
        let kinds = |p: &Play| match p.artist.as_str() {
            "Ana" => Some([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]),
            "Bo" => Some([0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            _ => None,
        };
        let styles = |a: &str| if a == "Ana" { vec![("Deep House".to_owned(), 0.7), ("Techno".to_owned(), 0.3)] } else { Vec::new() };
        let look = Lookups { offset_at: &|_| 0, kinds: &kinds, styles: &styles };
        let mut plays = Vec::new();
        for (artist, n) in [("Ana", 30), ("Bo", 10), ("Cy", 10)] {
            for k in 0..n {
                plays.push(play(at(today() - (k % 10), 12.0, 0), &format!("{artist}{k}"), artist, "youtube:abcdefghijk"));
            }
        }
        let r = rich(&plays, today() - 29, today(), today(), &look);
        assert_eq!(r.dna, [("Electronic", 75), ("Hip-hop", 25)]);
        assert_eq!(r.coverage, 80);
        assert_eq!(r.styles, ["Deep House", "Techno"]);
        // Mostly unknown: no sound is told (Cy alone is known of nothing).
        let r = rich(&plays[40..], today() - 29, today(), today(), &look);
        assert!(r.dna.is_empty() && r.coverage == 0);
        // Fewer than ten listens known: nothing either.
        let r = rich(&plays[..9], today() - 29, today(), today(), &look);
        assert!(r.dna.is_empty());
    }

    /// What the card's sound is told from is what this PC keeps: `rich` reads it only
    /// through its lookups, and what it is given in the app looks nothing up.
    #[test]
    fn the_sound_looks_nothing_up() {
        let src = include_str!("stats.rs");
        let from = src.find("// ── A card's rich parts").unwrap();
        let to = src.find("// ── The page's pieces").unwrap();
        let code = &src[from..to];
        for asking in ["artist_families(", "genres::heard", "http::", "ureq", "spawn", "discogs"] {
            assert!(!code.contains(asking), "the card's sound asks something: {asking}");
        }
        assert!(code.contains("artist_families_known(") && code.contains("genres::of_artist("));
    }
}
