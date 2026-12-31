//! Bringing a library in from elsewhere, at no cost and on this PC alone: Apple Music's
//! (or iTunes') `Library.xml`, Apple's privacy export (its `.zip` or its `.csv` files),
//! a CSV another service exported (Exportify, Soundiiz, TuneMyMusic…), and a public
//! Apple Music playlist's page. Each is read into the same `resolve::Imported`, which
//! `resolve::save` puts in the listener's own playlists and the stats. Nothing read
//! here is sent anywhere; only an Apple Music page pasted in is asked for.
//!
//! What Apple's files hold was not checked against a real export here: the columns
//! and keys read are the ones these files are documented (by those who read them) to
//! have, and anything else in them is passed over.

use crate::resolve::{ImpList, ImpSong, Imported};
use crate::stats::Play;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The most of a CSV read, and of rows in it: far above any real export.
const CSV_MAX: u64 = 64 << 20;
const ROWS_MAX: usize = 500_000;
/// The most columns a row of it keeps: a line of commas alone is not thousands of
/// fields held in memory.
const COLS_MAX: usize = 256;
/// The most of a `Library.xml` read: a library of a hundred thousand songs is well
/// under it.
const XML_MAX: u64 = 512 << 20;
/// How deep a `Library.xml`'s lists may nest (a real one: four).
const DEPTH_MAX: usize = 32;
/// The most of an Apple Music page read.
const PAGE_MAX: u64 = 8 << 20;

/// What is said when an Apple Music page can't be read.
pub const APPLE_PAGE_ERROR: &str = "Couldn't read that Apple Music page \u{2014} try exporting Library.xml or CSV instead.";

// ---- CSV

/// The rows of a CSV (RFC 4180: fields in double quotes may hold commas, line breaks
/// and doubled quotes), at most `ROWS_MAX` of them. A `;` or a tab separates the
/// fields instead when the first line has more of those than commas.
pub fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first = text.lines().next().unwrap_or_default();
    let count = |c: char| first.chars().filter(|x| *x == c).count();
    let sep = [';', '\t'].into_iter().find(|c| count(*c) > count(',')).unwrap_or(',');
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => {
                let f = std::mem::take(&mut field);
                if row.len() < COLS_MAX {
                    row.push(f);
                }
            }
            '\r' => {}
            '\n' => {
                let f = std::mem::take(&mut field);
                if row.len() < COLS_MAX {
                    row.push(f);
                }
                if row.iter().any(|f| !f.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                    if rows.len() >= ROWS_MAX {
                        return rows;
                    }
                }
                row.clear();
            }
            _ => field.push(c),
        }
    }
    if row.len() < COLS_MAX {
        row.push(field);
    }
    if row.iter().any(|f| !f.is_empty()) {
        rows.push(row);
    }
    rows
}

/// Which column holds what, from a CSV's first row.
#[derive(Debug, Default, PartialEq)]
struct Columns {
    title: Option<usize>,
    artist: Option<usize>,
    /// "Artist - Title" in one (Apple's daily play history).
    described: Option<usize>,
    album: Option<usize>,
    isrc: Option<usize>,
    /// The song's length, and whether it is given in ms (else as it reads: "3:45",
    /// seconds, or ms when big enough).
    duration: Option<(usize, bool)>,
    added: Option<usize>,
    playlist: Option<usize>,
    /// How long it was heard, in ms: a log of listens, not a list of songs.
    played_ms: Option<usize>,
    played_at: Option<usize>,
}

fn columns(header: &[String]) -> Columns {
    let names: Vec<String> = header.iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_lowercase()).collect();
    let find = |want: &[&str]| want.iter().find_map(|w| names.iter().position(|n| n == w));
    Columns {
        title: find(&["track name", "song name", "title", "song", "track", "track title", "name", "content name"]),
        artist: find(&["artist name(s)", "artist name", "artist", "artists", "artist(s)", "container artist name", "album artist"]),
        described: find(&["track description"]),
        album: find(&["album name", "album", "container album name"]),
        isrc: find(&["isrc", "track isrc"]),
        duration: find(&["duration (ms)", "track duration (ms)", "track duration", "media duration in milliseconds", "duration_ms"]).map(|i| (i, true)).or_else(|| find(&["duration", "length", "time"]).map(|i| (i, false))),
        added: find(&["added at", "date added", "added", "creation date"]),
        playlist: find(&["playlist name", "playlist"]),
        played_ms: find(&["play duration milliseconds", "ms_played", "ms played"]),
        played_at: find(&["event start timestamp", "event end timestamp", "date played", "played at", "last played date", "ts"]),
    }
}

/// A length as a CSV gives it, in ms: "3:45", "1:02:03", seconds, or ms.
fn length_ms(text: &str, in_ms: bool) -> u32 {
    let text = text.trim();
    if text.contains(':') {
        // (At most "d:h:m:s", each part a number of its own: never negative or endless.)
        let parts: Vec<f64> = text.split(':').map(|p| p.trim().parse::<f64>().unwrap_or(f64::NAN)).collect();
        if parts.len() > 4 || parts.iter().any(|p| !p.is_finite() || *p < 0.0) {
            return 0;
        }
        let secs = parts.iter().fold(0u64, |acc, p| acc.saturating_mul(60).saturating_add(*p as u64));
        return secs.saturating_mul(1000).min(u32::MAX as u64) as u32;
    }
    let Ok(n) = text.parse::<f64>() else { return 0 };
    if !n.is_finite() || n <= 0.0 {
        return 0;
    }
    // (Seconds, unless said or big enough to be ms: no song is 3 hours long.)
    let ms = if in_ms || n > 10_000.0 { n } else { n * 1000.0 };
    ms.min(u32::MAX as f64) as u32
}

/// When something happened, as an import writes it, in unix seconds: as `stats::unix_of`
/// reads, or a day alone ("2023-05-01", "20230501").
fn stamp(text: &str) -> Option<u64> {
    let text = text.trim();
    if let Some(at) = crate::stats::unix_of(text) {
        return Some(at);
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let n: Vec<i64> = text.split(|c: char| !c.is_ascii_digit()).filter_map(|s| s.parse().ok()).collect();
    let (y, m, d) = match (n.len(), digits.len()) {
        (3, _) => (n[0], n[1], n[2]),
        (1, 8) => (n[0] / 10_000, n[0] / 100 % 100, n[0] % 100),
        _ => return None,
    };
    if !(1970..3000).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    u64::try_from(crate::stats::from_civil(y, m as u32, d as u32) * 86_400).ok()
}

/// Several artists as one line: Exportify writes them "A,B".
fn artists_of(text: &str) -> String {
    let text = text.trim();
    if text.contains(", ") { text.to_owned() } else { text.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ") }
}

fn clean(text: &str) -> String {
    crate::along::clean(text.trim(), 300)
}

/// What a CSV holds: songs to put in a playlist (named `name` unless a column says
/// which playlist each is in), or listens (a column of how long each was heard: Apple's
/// play activity), the ones under thirty seconds left out. `None` when its first row
/// names no song title and artist (it isn't music).
pub fn from_csv(name: &str, text: &str, from: &str) -> Option<Imported> {
    let rows = csv_rows(text);
    let (header, rows) = rows.split_first()?;
    let c = columns(header);
    if c.title.is_none() && c.described.is_none() || c.artist.is_none() && c.described.is_none() {
        return None;
    }
    let cell = |row: &Vec<String>, i: Option<usize>| i.and_then(|i| row.get(i)).map(|s| s.trim()).unwrap_or_default().to_owned();
    let mut imported = Imported::default();
    let mut lists: Vec<ImpList> = Vec::new();
    for row in rows {
        let (mut title, mut artist) = (clean(&cell(row, c.title)), artists_of(&clean(&cell(row, c.artist))));
        if title.is_empty() || artist.is_empty() {
            // (Apple's daily history: "Artist - Title".)
            if let Some((a, t)) = cell(row, c.described).split_once(" - ") {
                (artist, title) = (clean(a), clean(t));
            }
        }
        if title.is_empty() || artist.is_empty() {
            continue;
        }
        let dur_ms = c.duration.map_or(0, |(i, ms)| length_ms(row.get(i).map_or("", |s| s.as_str()), ms));
        let album = clean(&cell(row, c.album));
        if let Some(i) = c.played_ms {
            let heard = length_ms(row.get(i).map_or("", |s| s.as_str()), true);
            let Some(at) = stamp(&cell(row, c.played_at)) else { continue };
            if heard < crate::stats::IMPORT_MIN_MS {
                continue;
            }
            // (An end time given: the listen began its length before.)
            let ended = c.played_at.is_some_and(|i| header.get(i).is_some_and(|h| h.to_lowercase().contains("end")));
            let at = if ended { at.saturating_sub(heard as u64 / 1000) } else { at };
            imported.plays.push(Play { at, ms: heard, name: title, artist, album, dur: dur_ms, from: from.to_owned(), ..Default::default() });
            continue;
        }
        let isrc = Some(cell(row, c.isrc)).filter(|s| !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_alphanumeric()));
        let song = ImpSong { name: title, artist, album, dur_ms, isrc, added: stamp(&cell(row, c.added)).unwrap_or(0) };
        let list = Some(clean(&cell(row, c.playlist))).filter(|s| !s.is_empty()).unwrap_or_else(|| name.to_owned());
        match lists.iter_mut().find(|l| l.name == list) {
            Some(l) => l.songs.push(song),
            None => lists.push(ImpList { name: list, songs: vec![song], source: "CSV".into() }),
        }
    }
    imported.playlists = lists;
    Some(imported)
}

/// Whether a CSV's first line names a song title and artist (see `from_csv`).
pub fn is_music_csv(first_line: &str) -> bool {
    let header = csv_rows(first_line).into_iter().next().unwrap_or_default();
    let c = columns(&header);
    (c.title.is_some() && c.artist.is_some()) || c.described.is_some()
}

// ---- Apple Music's Library.xml: a property list

/// A value in a property list.
#[derive(Clone, Debug, PartialEq)]
pub enum Pl {
    Dict(Vec<(String, Pl)>),
    Array(Vec<Pl>),
    Str(String),
    Int(i64),
    Real(f64),
    Bool(bool),
    Date(String),
    Data,
}

impl Pl {
    pub fn get(&self, key: &str) -> Option<&Pl> {
        match self {
            Pl::Dict(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> String {
        match self.get(key) {
            Some(Pl::Str(s) | Pl::Date(s)) => s.clone(),
            _ => String::new(),
        }
    }

    fn int(&self, key: &str) -> i64 {
        match self.get(key) {
            Some(Pl::Int(n)) => *n,
            Some(Pl::Real(n)) => *n as i64,
            _ => 0,
        }
    }

    fn yes(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Pl::Bool(true)))
    }
}

/// Reads an XML property list, as Apple Music and iTunes write their library. Only
/// what a property list may hold is read: anything else is an error, not a guess.
pub fn plist(text: &str) -> Result<Pl, String> {
    let mut x = Xml { s: text, i: 0, depth: 0 };
    x.misc();
    let (name, closed) = x.open()?;
    if name != "plist" {
        return Err("That isn't a property list".into());
    }
    if closed {
        return Err("That property list is empty".into());
    }
    let value = x.value()?;
    x.misc();
    x.close("plist")?;
    Ok(value)
}

struct Xml<'a> {
    s: &'a str,
    i: usize,
    depth: usize,
}

impl Xml<'_> {
    fn rest(&self) -> &str {
        &self.s[self.i..]
    }

    fn bad(&self) -> String {
        format!("That library file couldn't be read (at byte {})", self.i)
    }

    /// Passes over space, comments, the `<?xml …?>` line and the `<!DOCTYPE …>`.
    fn misc(&mut self) {
        loop {
            self.i = self.s.len() - self.rest().trim_start().len();
            let s = self.s;
            let trimmed = &s[self.i..];
            let end = if trimmed.starts_with("<!--") {
                trimmed.find("-->").map(|e| e + 3)
            } else if trimmed.starts_with("<?") {
                trimmed.find("?>").map(|e| e + 2)
            } else if trimmed.starts_with("<!") {
                trimmed.find('>').map(|e| e + 1)
            } else {
                return;
            };
            match end {
                Some(e) => self.i += e,
                None => {
                    self.i = self.s.len();
                    return;
                }
            }
        }
    }

    /// An opening tag: its name, and whether it closes itself (`<true/>`).
    fn open(&mut self) -> Result<(String, bool), String> {
        if !self.rest().starts_with('<') || self.rest().starts_with("</") {
            return Err(self.bad());
        }
        let end = self.rest().find('>').ok_or_else(|| self.bad())?;
        let inside = &self.rest()[1..end];
        let closed = inside.ends_with('/');
        let name = inside.trim_end_matches('/').split_whitespace().next().unwrap_or_default().to_owned();
        self.i += end + 1;
        Ok((name, closed))
    }

    fn close(&mut self, name: &str) -> Result<(), String> {
        let tag = format!("</{name}>");
        if !self.rest().starts_with(&tag) {
            return Err(self.bad());
        }
        self.i += tag.len();
        Ok(())
    }

    /// The text up to `</name>`, its entities read.
    fn text(&mut self, name: &str) -> Result<String, String> {
        let tag = format!("</{name}>");
        let end = self.rest().find(&tag).ok_or_else(|| self.bad())?;
        let raw = &self.rest()[..end];
        if raw.contains('<') {
            return Err(self.bad());
        }
        let text = entities(raw);
        self.i += end + tag.len();
        Ok(text)
    }

    fn value(&mut self) -> Result<Pl, String> {
        self.misc();
        let (name, closed) = self.open()?;
        let empty = |v: Pl| Ok(v);
        match name.as_str() {
            "dict" | "array" => {
                if closed {
                    return empty(if name == "dict" { Pl::Dict(Vec::new()) } else { Pl::Array(Vec::new()) });
                }
                self.depth += 1;
                if self.depth > DEPTH_MAX {
                    return Err("That library file nests too deep to be a library".into());
                }
                let (mut pairs, mut items) = (Vec::new(), Vec::new());
                loop {
                    self.misc();
                    if self.rest().starts_with("</") {
                        self.close(&name)?;
                        break;
                    }
                    if name == "dict" {
                        let (key, closed) = self.open()?;
                        if key != "key" {
                            return Err(self.bad());
                        }
                        let key = if closed { String::new() } else { self.text("key")? };
                        pairs.push((key, self.value()?));
                    } else {
                        items.push(self.value()?);
                    }
                }
                self.depth -= 1;
                Ok(if name == "dict" { Pl::Dict(pairs) } else { Pl::Array(items) })
            }
            "true" | "false" => {
                if !closed {
                    self.close(&name)?;
                }
                Ok(Pl::Bool(name == "true"))
            }
            "string" | "date" | "integer" | "real" | "data" => {
                let text = if closed { String::new() } else { self.text(&name)? };
                Ok(match name.as_str() {
                    "string" => Pl::Str(text),
                    "date" => Pl::Date(text.trim().to_owned()),
                    "integer" => Pl::Int(text.trim().parse().map_err(|_| self.bad())?),
                    "real" => Pl::Real(text.trim().parse().map_err(|_| self.bad())?),
                    _ => Pl::Data,
                })
            }
            _ => Err(self.bad()),
        }
    }
}

/// XML's entities read: `&amp;` and the rest, and `&#…;` characters.
fn entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")).map(|h| u32::from_str_radix(h, 16)).or_else(|| name.strip_prefix('#').map(str::parse)).and_then(Result::ok).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// What Apple Music's (or iTunes') library holds: each playlist made there (not the
/// whole library, the lists Apple makes itself, folders or smart playlists), the
/// songs loved there, and each song's last listen (when it was played at all), as
/// one line in the stats.
pub fn from_library(text: &str) -> Result<Imported, String> {
    let root = plist(text)?;
    let Some(Pl::Dict(tracks)) = root.get("Tracks") else { return Err("That isn't Apple Music's or iTunes' library: it has no songs".into()) };
    let mut imported = Imported::default();
    let mut songs: HashMap<i64, ImpSong> = HashMap::new();
    for (id, t) in tracks {
        // (Not music: a podcast, a film, a video.)
        if ["Podcast", "Movie", "TV Show", "Has Video", "Music Video", "Audiobook"].iter().any(|k| t.yes(k)) {
            continue;
        }
        let artist = Some(t.text("Artist")).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| t.text("Album Artist"));
        let song = ImpSong { name: clean(&t.text("Name")), artist: clean(&artist), album: clean(&t.text("Album")), dur_ms: t.int("Total Time").clamp(0, u32::MAX as i64) as u32, isrc: None, added: stamp(&t.text("Date Added")).unwrap_or(0) };
        if song.name.is_empty() || song.artist.is_empty() {
            continue;
        }
        if t.yes("Loved") || t.yes("Favorited") {
            imported.liked.push(song.clone());
        }
        if t.int("Play Count") > 0 {
            if let Some(ended) = stamp(&t.text("Play Date UTC")) {
                let heard = song.dur_ms.max(crate::stats::IMPORT_MIN_MS);
                imported.plays.push(Play { at: ended.saturating_sub(heard as u64 / 1000), ms: heard, name: song.name.clone(), artist: song.artist.clone(), album: song.album.clone(), dur: song.dur_ms, from: "apple-library".into(), ..Default::default() });
            }
        }
        let id = if t.int("Track ID") != 0 { t.int("Track ID") } else { id.parse().unwrap_or(0) };
        songs.insert(id, song);
    }
    for list in root.get("Playlists").into_iter().flat_map(|p| if let Pl::Array(a) = p { a.as_slice() } else { &[] }) {
        let made_by_apple = list.yes("Master") || list.get("Distinguished Kind").is_some();
        let not_a_list = list.yes("Folder") || list.get("Smart Info").is_some() || list.get("Smart Criteria").is_some() || matches!(list.get("Visible"), Some(Pl::Bool(false)));
        if made_by_apple || not_a_list {
            continue;
        }
        let items = match list.get("Playlist Items") {
            Some(Pl::Array(items)) => items.as_slice(),
            _ => &[],
        };
        let songs: Vec<ImpSong> = items.iter().filter_map(|i| songs.get(&i.int("Track ID")).cloned()).collect();
        let name = clean(&list.text("Name"));
        if !songs.is_empty() && !name.is_empty() {
            imported.playlists.push(ImpList { name, songs, source: "Apple Music library".into() });
        }
    }
    // (Loved songs in the order they were added there.)
    imported.liked.sort_by_key(|s| s.added);
    Ok(imported)
}

/// Where Apple Music or iTunes keep their library's file on this PC, by the profile
/// folder `home`. Only whether each is there is looked at: nothing is read until the
/// listener asks for it to be imported.
fn library_files(home: &Path) -> [PathBuf; 4] {
    // (The last is where macOS's Music app shares its library as XML, when asked to in
    // its Advanced settings.)
    [home.join("Music").join("iTunes").join("iTunes Library.xml"), home.join("Music").join("iTunes").join("iTunes Music Library.xml"), home.join("Music").join("Apple Music").join("Apple Music Library.xml"), home.join("Music").join("Music").join("Library.xml")]
}

fn found_in(home: &Path) -> Option<PathBuf> {
    library_files(home).into_iter().find(|p| p.is_file())
}

/// Apple Music's or iTunes' library file on this PC, if there is one: looked for once
/// a run, by whether the file is there alone (it is not opened).
pub fn found_library() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| crate::config::home_dir().and_then(|home| found_in(&home))).clone()
}

// ---- Apple's privacy export

/// Whether a file in Apple's privacy export might be one read here: a `.csv` of its
/// music (the play activity, the library's songs, the daily play history).
fn privacy_name(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    name.ends_with(".csv") && (name.contains("apple music") || name.contains("play activity") || name.contains("play history") || name.contains("library tracks"))
}

/// What a file of Apple's privacy export holds: its listens (the ones under thirty
/// seconds left out), or its library's songs, as a playlist.
fn from_privacy_csv(file: &str, text: &str) -> Option<Imported> {
    from_csv(&library_list_name(file), text, "apple-privacy")
}

fn library_list_name(_file: &str) -> String {
    "Apple Music library".to_owned()
}

/// What a `.zip` of Apple's privacy export holds (see `from_privacy_csv`): read in
/// memory, as Spotify's export is (see `stats::zip_texts`), nothing unpacked to disk.
pub fn from_privacy_zip(path: &Path) -> Result<Imported, String> {
    let mut all = Imported::default();
    let mut read = 0;
    crate::stats::zip_texts(path, privacy_name, |name, text| {
        if let Some(found) = from_privacy_csv(name, &text) {
            read += 1;
            merge(&mut all, found);
        }
    })?;
    if read == 0 {
        return Err("No Apple Music files in that .zip. If Apple's download holds another .zip, drop that one.".into());
    }
    Ok(all)
}

fn merge(all: &mut Imported, found: Imported) {
    for list in found.playlists {
        match all.playlists.iter_mut().find(|l| l.name == list.name) {
            Some(l) => l.songs.extend(list.songs),
            None => all.playlists.push(list),
        }
    }
    all.liked.extend(found.liked);
    all.plays.extend(found.plays);
    all.unread.extend(found.unread);
}

// ---- Spotify's data export: its playlists and saved songs

/// Whether a file in Spotify's data export holds its playlists (`Playlist1.json`, and on)
/// or its saved songs (`YourLibrary.json`). Its listens are `stats`' to read.
fn spotify_name(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    let Some(stem) = name.strip_suffix(".json") else { return false };
    ["playlist", "yourlibrary"].iter().any(|kind| stem.strip_prefix(kind).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()) && (*kind == "yourlibrary" || !n.is_empty())))
}

/// The playlists in one `Playlist1.json`, in its order (episodes left out), or the songs
/// in `YourLibrary.json`, as the liked ones. `None` when it is neither.
fn from_spotify_json(text: &str) -> Option<Imported> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let song = |t: &serde_json::Value, title: &str, artist: &str, album: &str| -> Option<ImpSong> {
        let said = |key: &str| clean(t[key].as_str().unwrap_or_default());
        Some(ImpSong { name: said(title), artist: said(artist), album: said(album), ..Default::default() }).filter(|s| !s.name.is_empty() && !s.artist.is_empty())
    };
    if let Some(lists) = v["playlists"].as_array() {
        let playlists = lists
            .iter()
            .map(|l| {
                let songs = l["items"].as_array().into_iter().flatten().take(ROWS_MAX);
                let songs = songs.filter_map(|i| {
                    // (A file of the listener's own in a playlist has names of its own.)
                    let found = song(&i["track"], "trackName", "artistName", "albumName").or_else(|| song(&i["localTrack"], "trackName", "artistName", "albumName"))?;
                    Some(ImpSong { added: i["addedDate"].as_str().and_then(stamp).unwrap_or(0), ..found })
                });
                ImpList { name: clean(l["name"].as_str().unwrap_or_default()), songs: songs.collect(), source: "Spotify".into() }
            })
            .collect();
        return Some(Imported { playlists, ..Default::default() });
    }
    let saved = v["tracks"].as_array()?;
    Some(Imported { liked: saved.iter().take(ROWS_MAX).filter_map(|t| song(t, "track", "artist", "album")).collect(), ..Default::default() })
}

/// The playlists and saved songs in one of Spotify's exports: its `.zip` (read in memory,
/// nothing unpacked to disk), its folder unpacked, or one of the files in it. Empty when it
/// has none (the extended listening history alone). A file of them that isn't what it
/// should be is named (`Imported::unread`); an error when nothing else was there.
fn from_spotify(path: &Path) -> Result<Imported, String> {
    let mut all = Imported::default();
    let mut add = |name: &str, text: Result<String, String>| match text.ok().and_then(|text| from_spotify_json(&text)) {
        Some(found) => merge(&mut all, found),
        None => all.unread.push(name.rsplit(['/', '\\']).next().unwrap_or_default().to_owned()),
    };
    for (path, picked) in crate::stats::files_in(path, spotify_name)? {
        if ext(&path) == "zip" {
            // (One found in a folder that isn't Spotify's is passed over: see `stats::open_inputs`.)
            if picked || crate::stats::zip_names(&path).is_ok_and(|names| names.iter().any(|n| spotify_name(n))) {
                crate::stats::zip_texts(&path, spotify_name, |name, text| add(name, Ok(text)))?;
            }
        } else if spotify_name(&path.to_string_lossy()) {
            add(&path.to_string_lossy(), read_bounded(&path, CSV_MAX));
        }
    }
    if all.is_empty() && !all.unread.is_empty() {
        return Err(crate::resolve::unread_words(&all.unread));
    }
    Ok(all)
}

/// Imports all there is in Spotify's exports (`paths`: see `stats::is_history_drop`): the
/// listens to the stats, and the playlists and saved songs to the library, which were
/// passed over without a word. Says how both went.
pub(crate) fn spotify_said(paths: &[PathBuf]) -> String {
    let mut said = vec![crate::stats::import_said(paths)];
    let mut all = Imported::default();
    for path in paths {
        match from_spotify(path) {
            Ok(found) => merge(&mut all, found),
            Err(e) => said.push(format!("Its playlists couldn't be read: {e}")),
        }
    }
    if !all.is_empty() {
        said.push(crate::resolve::save(all).map_or_else(|e| format!("Its playlists couldn't be kept: {e}"), |saved| saved.said()));
    }
    said.join(". ")
}

// ---- A public Apple Music playlist's page

/// A playlist on Apple Music's site, `music.apple.com/<country>/playlist/<name>/pl.<id>`
/// (with or without its `https://`, its name, its country), as its country (two
/// letters, lowercased; "us" when not said) and its id (`pl.…`). Nothing else of the
/// link is kept: not what follows `?` or `#`, nor any other part of its path. A link
/// with anything before its host (`user@`), another host or a port is none.
pub fn apple_playlist_ref(link: &str) -> Option<(String, String)> {
    let link = link.trim();
    if link.contains(['@', '\\']) || link.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let bare = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://")).unwrap_or(link);
    let (host, path) = bare.split_once('/')?;
    if !["music.apple.com", "embed.music.apple.com"].contains(&host.to_ascii_lowercase().as_str()) {
        return None;
    }
    let path = path.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let (country, rest) = match parts.split_first()? {
        (c, rest) if c.len() == 2 && c.chars().all(|c| c.is_ascii_alphabetic()) => (c.to_ascii_lowercase(), rest),
        _ => ("us".to_owned(), parts.as_slice()),
    };
    // "playlist", then its name (or not), then its id.
    let (kind, rest) = rest.split_first()?;
    if *kind != "playlist" {
        return None;
    }
    let id = rest.iter().take(2).find(|p| p.starts_with("pl."))?;
    let fine = id.len() > 3 && id.len() <= 80 && !id.contains("..") && id.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
    fine.then(|| (country, (*id).to_owned()))
}

/// The id (`pl.…`) of the Apple Music playlist a link is to (see `apple_playlist_ref`).
#[cfg(test)]
fn apple_playlist_id(link: &str) -> Option<String> {
    apple_playlist_ref(link).map(|(_, id)| id)
}

/// The one link an Apple Music playlist is asked for by, made from its country and id
/// alone (see `apple_playlist_ref`): never the link as pasted.
pub fn apple_playlist_url(link: &str) -> Option<String> {
    apple_playlist_ref(link).map(|(country, id)| format!("https://music.apple.com/{country}/playlist/{id}"))
}

/// Where Apple's site sends a request on (`Location`), if it may be followed: a page
/// on `https://music.apple.com/` itself (a path there given alone counts), nothing
/// with `@`, a backslash, a space or another host, scheme or port.
fn apple_hop(location: &str) -> Option<String> {
    let location = location.trim();
    if location.contains(['@', '\\']) || location.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let url = if location.starts_with('/') && !location.starts_with("//") { format!("https://music.apple.com{location}") } else { location.to_owned() };
    url.starts_with("https://music.apple.com/").then_some(url)
}

/// How many times Apple's site may send a request on (to the page under its name).
const HOPS_MAX: usize = 3;

/// The scripts in a page, as (what the `<script …>` tag says, what it holds).
fn scripts(html: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("<script") {
        rest = &rest[at + 7..];
        let Some(end) = rest.find('>') else { break };
        let attrs = &rest[..end];
        rest = &rest[end + 1..];
        let Some(close) = rest.find("</script>") else { break };
        out.push((attrs, &rest[..close]));
        rest = &rest[close + 9..];
    }
    out
}

/// "PT3M21S" in ms.
fn iso_length(text: &str) -> u32 {
    let Some(rest) = text.strip_prefix("PT").or_else(|| text.strip_prefix("P0DT")) else { return 0 };
    let (mut ms, mut num) = (0f64, String::new());
    for c in rest.chars() {
        let unit = match c {
            'H' => 3_600_000.0,
            'M' => 60_000.0,
            'S' => 1000.0,
            _ => {
                num.push(c);
                continue;
            }
        };
        // (Only a number that is one: not "NaN", "inf" or below nothing.)
        let n = num.parse::<f64>().unwrap_or(0.0);
        if n.is_finite() && n > 0.0 {
            ms += n * unit;
        }
        num.clear();
    }
    if !ms.is_finite() || ms <= 0.0 {
        return 0;
    }
    ms.min(u32::MAX as f64) as u32
}

fn name_of(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(all) => all.iter().map(name_of).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        serde_json::Value::Object(_) => v["name"].as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// The songs a page's own data lists: every entry with a title and an artist's name
/// (Apple's `serialized-server-data` [unverified layout]), each once, in order.
fn walk_songs(v: &serde_json::Value, out: &mut Vec<ImpSong>, depth: usize) {
    if depth > 64 || out.len() >= 10_000 {
        return;
    }
    match v {
        serde_json::Value::Object(o) => {
            let title = o.get("title").or_else(|| o.get("name")).and_then(|t| t.as_str()).unwrap_or_default();
            let artist = o.get("artistName").and_then(|a| a.as_str()).unwrap_or_default();
            if !title.is_empty() && !artist.is_empty() {
                let dur_ms = o.get("duration").or_else(|| o.get("durationInMillis")).and_then(|d| d.as_u64()).unwrap_or(0).min(u32::MAX as u64) as u32;
                let album = o.get("albumName").or_else(|| o.get("tertiaryLinks").and_then(|t| t.get(0)).and_then(|t| t.get("title"))).and_then(|a| a.as_str()).unwrap_or_default();
                out.push(ImpSong { name: clean(title), artist: clean(artist), album: clean(album), dur_ms, ..Default::default() });
                return;
            }
            o.values().for_each(|v| walk_songs(v, out, depth + 1));
        }
        serde_json::Value::Array(a) => a.iter().for_each(|v| walk_songs(v, out, depth + 1)),
        _ => {}
    }
}

/// A `MusicPlaylist` in JSON-LD: its name and songs.
fn json_ld(v: &serde_json::Value) -> Option<(String, Vec<ImpSong>)> {
    match v {
        serde_json::Value::Array(all) => all.iter().find_map(json_ld),
        serde_json::Value::Object(o) if o.get("@type").and_then(|t| t.as_str()) == Some("MusicPlaylist") => {
            let tracks = o.get("track").and_then(|t| t.as_array().cloned().or_else(|| t.get("itemListElement").and_then(|i| i.as_array().cloned()))).unwrap_or_default();
            let songs = tracks
                .iter()
                .map(|t| t.get("item").unwrap_or(t))
                .map(|t| ImpSong { name: clean(t["name"].as_str().unwrap_or_default()), artist: clean(&name_of(&t["byArtist"])), album: clean(&name_of(&t["inAlbum"])), dur_ms: iso_length(t["duration"].as_str().unwrap_or_default()), ..Default::default() })
                .filter(|s| !s.name.is_empty() && !s.artist.is_empty())
                .collect();
            Some((clean(o.get("name").and_then(|n| n.as_str()).unwrap_or_default()), songs))
        }
        serde_json::Value::Object(o) => o.get("@graph").and_then(json_ld),
        _ => None,
    }
}

/// A page's title, as its `og:title` or `<title>` says, without " on Apple Music".
fn page_title(html: &str) -> String {
    let og = html.find("property=\"og:title\"").and_then(|at| {
        let tag_start = html[..at].rfind('<')?;
        let tag = &html[tag_start..tag_start + html[tag_start..].find('>')?];
        let content = tag.split_once("content=\"")?.1;
        Some(content[..content.find('"')?].to_owned())
    });
    let title = og.or_else(|| {
        let at = html.find("<title>")? + 7;
        Some(html[at..at + html[at..].find("</title>")?].to_owned())
    });
    let title = entities(title.as_deref().unwrap_or_default());
    let title = title.trim();
    let title = [" on Apple Music", " - Apple Music", " | Apple Music"].iter().find_map(|s| title.strip_suffix(s)).unwrap_or(title);
    clean(title.split(" - Playlist by").next().unwrap_or(title))
}

/// The playlist an Apple Music page shows: from the page's own data, else its
/// JSON-LD. `APPLE_PAGE_ERROR` when neither has its songs (Apple changed its pages).
pub fn apple_page(html: &str) -> Result<ImpList, String> {
    let all = scripts(html);
    let mut name = page_title(html);
    let mut songs = Vec::new();
    if let Some((_, body)) = all.iter().find(|(attrs, _)| attrs.contains("serialized-server-data")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body.trim()) {
            walk_songs(&v, &mut songs, 0);
        }
    }
    if songs.is_empty() {
        for (_, body) in all.iter().filter(|(attrs, _)| attrs.contains("application/ld+json")) {
            if let Some((ld_name, ld_songs)) = serde_json::from_str::<serde_json::Value>(body.trim()).ok().as_ref().and_then(json_ld) {
                if !ld_name.is_empty() {
                    name = ld_name;
                }
                songs = ld_songs;
                break;
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    songs.retain(|s| seen.insert(crate::resolve::key(&s.artist, &s.name)));
    if songs.is_empty() {
        return Err(APPLE_PAGE_ERROR.to_owned());
    }
    Ok(ImpList { name: if name.is_empty() { "Apple Music playlist".into() } else { name }, songs, source: "Apple Music".into() })
}

/// The Apple Music playlist at `link`, asked of Apple's site. Blocks: call from a
/// worker thread. Offline (or a sealed run), nothing is asked.
pub fn apple_playlist(link: &str) -> Result<ImpList, String> {
    let mut url = apple_playlist_url(link).ok_or_else(|| "That isn't an Apple Music playlist link".to_owned())?;
    if !crate::net::up() {
        return Err("Apple Music's page can't be read while offline".into());
    }
    crate::trace(&format!("importers: asking Apple Music for {url}"));
    // Redirects are followed here, not by the client: each one checked (see `apple_hop`).
    let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().max_redirects(0).https_only(true).http_status_as_error(false).timeout_connect(Some(std::time::Duration::from_secs(8))).timeout_global(Some(std::time::Duration::from_secs(20))));
    for _ in 0..=HOPS_MAX {
        let mut answer = agent.get(&url).call().map_err(|_| APPLE_PAGE_ERROR.to_owned())?;
        match answer.status().as_u16() {
            200..=299 => {
                let html = answer.body_mut().with_config().limit(PAGE_MAX).read_to_string().map_err(|_| APPLE_PAGE_ERROR.to_owned())?;
                return apple_page(&html);
            }
            301 | 302 | 303 | 307 | 308 => {
                let location = answer.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or_default();
                url = apple_hop(location).ok_or_else(|| APPLE_PAGE_ERROR.to_owned())?;
            }
            _ => break,
        }
    }
    Err(APPLE_PAGE_ERROR.to_owned())
}

// ---- Telling what a file is, and reading it

fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The first bytes of a file, as text: what tells its kind (never more is read to tell).
fn peek(path: &Path) -> String {
    use std::io::Read;
    let mut head = vec![0; 8 << 10];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    head.truncate(n);
    String::from_utf8_lossy(&head).into_owned()
}

/// What a file is to be read as, telling only by its name and its first bytes (a
/// `.zip`, by its list of files).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Library,
    Csv,
    PrivacyZip,
    /// Spotify's export without its listens (see `stats::is_history_drop`), or a file of it.
    Spotify,
}

fn kind_of(path: &Path) -> Option<Kind> {
    if crate::stats::is_export_folder(path, spotify_name) {
        return Some(Kind::Spotify);
    }
    if !path.is_file() {
        return None;
    }
    match ext(path).as_str() {
        "xml" => {
            let head = peek(path);
            (head.contains("<plist") && (head.contains("<key>Tracks</key>") || head.contains("<key>Major Version</key>"))).then_some(Kind::Library)
        }
        "csv" => is_music_csv(peek(path).lines().next().unwrap_or_default()).then_some(Kind::Csv),
        "zip" => {
            let names = crate::stats::zip_names(path).unwrap_or_default();
            if names.iter().any(|n| privacy_name(n)) { Some(Kind::PrivacyZip) } else { names.iter().any(|n| spotify_name(n)).then_some(Kind::Spotify) }
        }
        "json" => spotify_name(&path.to_string_lossy()).then_some(Kind::Spotify),
        _ => None,
    }
}

/// Whether something dropped on the window is a library to import (see `Kind`). Asked
/// when files are let go of (held, only their names are looked at: see
/// `stats::hover_kind`); each path's answer is kept while its size stays the same.
pub fn is_library_drop(path: &Path) -> bool {
    static SEEN: std::sync::Mutex<Option<HashMap<PathBuf, (u64, bool)>>> = std::sync::Mutex::new(None);
    if path.is_dir() {
        return kind_of(path).is_some();
    }
    if !["xml", "csv", "zip", "json"].contains(&ext(path).as_str()) {
        return false;
    }
    let len = std::fs::metadata(path).map_or(0, |m| m.len());
    let mut seen = crate::lock(&SEEN);
    let seen = seen.get_or_insert_default();
    if let Some((_, is)) = seen.get(path).filter(|(was, _)| *was == len) {
        return *is;
    }
    let is = kind_of(path).is_some();
    if seen.len() >= 64 {
        seen.clear();
    }
    seen.insert(path.to_path_buf(), (len, is));
    is
}

/// A file's text, at most `max` bytes of it read whatever it says its size is (one
/// that grows while read, or isn't a plain file, stops there): longer is an error.
fn read_bounded(path: &Path, max: u64) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err(format!("{} is too big to be a music library", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Reads a library file of any kind here (see `Kind`).
pub fn read_path(path: &Path) -> Result<Imported, String> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Imported playlist".into());
    match kind_of(path) {
        Some(Kind::Library) => from_library(&read_bounded(path, XML_MAX)?),
        Some(Kind::PrivacyZip) => from_privacy_zip(path),
        Some(Kind::Spotify) => from_spotify(path).and_then(|found| if found.is_empty() { Err("No playlists or saved songs were found in that Spotify export".into()) } else { Ok(found) }),
        Some(Kind::Csv) => {
            let text = read_bounded(path, CSV_MAX)?;
            let from = if privacy_name(&path.to_string_lossy()) { "apple-privacy" } else { "csv" };
            from_csv(&stem, &text, from).ok_or_else(|| "That CSV names no songs".into())
        }
        None => Err(format!("{} isn't something noobify imports (Apple Music's Library.xml or privacy export, a CSV of songs, an M3U, or Spotify's data export)", path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))),
    }
}

/// Asks for what to import, in the system's own dialog: it waits, so off the window's thread.
pub(crate) fn pick_files() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new().set_title("Pick what to import: Apple Music's Library.xml or privacy export, a CSV of songs, an M3U, or Spotify's data export").add_filter("Music library", &["xml", "csv", "zip", "m3u", "m3u8", "json", crate::bundle::EXT]).pick_files()
}

impl crate::App {
    /// Imports music libraries from elsewhere: the files `paths` (dropped), or picked
    /// now (Settings' one Import, and Stats' link). Read and saved off the main thread;
    /// says how it went.
    pub(crate) fn import_library(&self, ctx: &eframe::egui::Context, paths: Option<Vec<PathBuf>>) {
        if self.demo {
            return;
        }
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let paths = match paths {
                Some(p) => p,
                None => match pick_files() {
                    Some(p) => p,
                    None => return,
                },
            };
            // (A playlist sent as one file is opened as a double-click on it is.)
            // (One on another computer isn't looked into: `open` says what to do.)
            let [parcels, refused, paths] = crate::link::bundles_among(paths);
            for p in parcels.iter().chain(&refused) {
                crate::link::open(&p.to_string_lossy());
            }
            // Spotify's data export among them (its .zip, its listening history files)
            // goes to the listening stats, and its playlists and saved songs to the library,
            // as when it is dropped on the window.
            let (history, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| crate::stats::is_history_drop(p));
            if !history.is_empty() {
                let _ = tx.send(crate::Msg::LibraryImported(spotify_said(&history)));
            }
            let (playlists, rest): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| crate::export::is_playlist_drop(p));
            if !playlists.is_empty() {
                let _ = tx.send(crate::Msg::ImportedPlaylists(playlists.iter().map(|p| crate::export::import_path(p)).collect()));
            }
            if !rest.is_empty() {
                let mut all = Imported::default();
                let mut error = None;
                for path in &rest {
                    match read_path(path) {
                        Ok(found) => merge(&mut all, found),
                        Err(e) => error = error.or(Some(e)),
                    }
                }
                let said = match (all.is_empty(), error) {
                    (true, Some(e)) => e,
                    (_, error) => {
                        let said = crate::resolve::save(all).map_or_else(|e| e, |saved| saved.said());
                        error.map_or(said.clone(), |e| format!("{said}. {e}"))
                    }
                };
                let _ = tx.send(crate::Msg::LibraryImported(said));
            }
            wake.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What isn't taken is told everything that is: Spotify's export among it, as the
    /// one Import in Settings takes that too.
    #[test]
    fn a_file_that_isnt_imported_is_told_everything_that_is() {
        let why = read_path(Path::new("no-such-folder").join("song.mp3").as_path()).err().unwrap();
        assert!(why.starts_with("song.mp3 isn't"), "{why}");
        for takes in ["Apple Music's Library.xml", "privacy export", "CSV", "M3U", "Spotify's data export"] {
            assert!(why.contains(takes), "{takes}: {why}");
        }
    }

    #[test]
    fn a_csv_reads_quoted_commas_quotes_and_line_breaks() {
        let rows = csv_rows("\u{feff}a,b,c\r\n\"x, y\",\"say \"\"hi\"\"\",\"two\nlines\"\n\n1,,3");
        assert_eq!(rows, [vec!["a", "b", "c"], vec!["x, y", "say \"hi\"", "two\nlines"], vec!["1", "", "3"]]);
        assert_eq!(csv_rows("a;b\n1;2"), [vec!["a", "b"], vec!["1", "2"]]);
    }

    #[test]
    fn exportify_soundiiz_and_tunemymusic_csvs_are_songs() {
        let exportify = "\"Track URI\",\"Track Name\",\"Artist URI(s)\",\"Artist Name(s)\",\"Album Name\",\"Disc Number\",\"Duration (ms)\",\"Added At\",\"ISRC\"\n\
            \"spotify:track:0DiWol3AO6WpXZgp0goxAV\",\"One More Time\",\"spotify:artist:4tZwfgrHOc3mvqYlEYSvVi\",\"Daft Punk\",\"Discovery\",\"1\",\"320357\",\"2020-01-02T03:04:05Z\",\"GBDUW0000053\"\n\
            \"spotify:track:x\",\"Under Pressure\",\"a,b\",\"Queen,David Bowie\",\"Hot Space\",\"1\",\"248440\",\"\",\"\"\n";
        let i = from_csv("My list", exportify, "csv").unwrap();
        assert_eq!(i.playlists.len(), 1);
        let l = &i.playlists[0];
        assert_eq!((l.name.as_str(), l.songs.len()), ("My list", 2));
        assert_eq!(l.songs[0], ImpSong { name: "One More Time".into(), artist: "Daft Punk".into(), album: "Discovery".into(), dur_ms: 320_357, isrc: Some("GBDUW0000053".into()), added: 1_577_934_245 });
        assert_eq!(l.songs[1].artist, "Queen, David Bowie");

        // Soundiiz: a playlist column; a title with a comma in quotes.
        let soundiiz = "title,artist,album,isrc,playlist\n\"Hello, Goodbye\",The Beatles,Magical Mystery Tour,,Road Trip\nWonderwall,Oasis,,,Road Trip\nYellow,Coldplay,,,Chill\n";
        let i = from_csv("export", soundiiz, "csv").unwrap();
        let names: Vec<(&str, usize)> = i.playlists.iter().map(|l| (l.name.as_str(), l.songs.len())).collect();
        assert_eq!(names, [("Road Trip", 2), ("Chill", 1)]);
        assert_eq!(i.playlists[0].songs[0].name, "Hello, Goodbye");

        // TuneMyMusic: "Track name", "Artist name", a multi-line title kept whole.
        let tmm = "Track name,Artist name,Album,Playlist name,Type,ISRC\n\"Bohemian\nRhapsody\",Queen,A Night at the Opera,Classics,Playlist,GBUM71029604\n";
        let i = from_csv("tmm", tmm, "csv").unwrap();
        assert_eq!(i.playlists[0].name, "Classics");
        assert_eq!(i.playlists[0].songs[0].name, "Bohemian Rhapsody", "the line break read as a space");
        // Not music.
        assert!(from_csv("x", "Date,Amount\n2020-01-01,5\n", "csv").is_none());
        assert!(is_music_csv("\"Track Name\",\"Artist Name(s)\"") && !is_music_csv("Date,Amount"));
    }

    #[test]
    fn lengths_and_days_read_as_written() {
        assert_eq!(length_ms("3:45", false), 225_000);
        assert_eq!(length_ms("225", false), 225_000);
        assert_eq!(length_ms("225000", false), 225_000);
        assert_eq!(length_ms("225", true), 225);
        assert_eq!(length_ms("x", false), 0);
        assert_eq!(stamp("20230501"), Some(1_682_899_200));
        assert_eq!(stamp("2023-05-01"), Some(1_682_899_200));
        assert_eq!(stamp("2023-05-01T12:34:56Z"), Some(1_682_944_496));
        assert_eq!(stamp("nope"), None);
        assert_eq!(iso_length("PT3M21S"), 201_000);
        assert_eq!(iso_length("PT1H2M3.5S"), 3_723_500);
    }

    const LIBRARY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Major Version</key><integer>1</integer>
	<key>Application Version</key><string>12.12.4.1</string>
	<key>Tracks</key>
	<dict>
		<key>101</key>
		<dict>
			<key>Track ID</key><integer>101</integer>
			<key>Name</key><string>One More Time</string>
			<key>Artist</key><string>Daft Punk</string>
			<key>Album</key><string>Discovery</string>
			<key>Total Time</key><integer>320357</integer>
			<key>Date Added</key><date>2020-01-02T03:04:05Z</date>
			<key>Play Count</key><integer>12</integer>
			<key>Play Date UTC</key><date>2023-05-01T12:34:56Z</date>
			<key>Loved</key><true/>
		</dict>
		<key>102</key>
		<dict>
			<key>Track ID</key><integer>102</integer>
			<key>Name</key><string>Rock &amp; Roll</string>
			<key>Album Artist</key><string>Led Zeppelin</string>
			<key>Total Time</key><integer>220000</integer>
			<key>Compilation</key><false/>
		</dict>
		<key>103</key>
		<dict>
			<key>Track ID</key><integer>103</integer>
			<key>Name</key><string>Some Podcast</string>
			<key>Artist</key><string>Host</string>
			<key>Podcast</key><true/>
		</dict>
	</dict>
	<key>Playlists</key>
	<array>
		<dict><key>Name</key><string>Library</string><key>Master</key><true/><key>Playlist Items</key><array><dict><key>Track ID</key><integer>101</integer></dict><dict><key>Track ID</key><integer>102</integer></dict></array></dict>
		<dict><key>Name</key><string>Music</string><key>Distinguished Kind</key><integer>4</integer><key>Playlist Items</key><array><dict><key>Track ID</key><integer>101</integer></dict></array></dict>
		<dict><key>Name</key><string>90&#39;s Music</string><key>Smart Info</key><data>AQEAAwAAAAI=</data><key>Playlist Items</key><array><dict><key>Track ID</key><integer>101</integer></dict></array></dict>
		<dict><key>Name</key><string>A folder</string><key>Folder</key><true/></dict>
		<dict><key>Name</key><string>Road Trip</string><key>Playlist Items</key><array><dict><key>Track ID</key><integer>102</integer></dict><dict><key>Track ID</key><integer>103</integer></dict><dict><key>Track ID</key><integer>101</integer></dict></array></dict>
		<dict><key>Name</key><string>Empty</string></dict>
	</array>
</dict>
</plist>
"#;

    #[test]
    fn apple_music_s_library_gives_its_own_playlists_loved_songs_and_last_plays() {
        let i = from_library(LIBRARY).unwrap();
        let names: Vec<&str> = i.playlists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Road Trip"], "not the library, Apple's own lists, smart ones, folders or empty ones");
        let songs: Vec<(&str, &str)> = i.playlists[0].songs.iter().map(|s| (s.artist.as_str(), s.name.as_str())).collect();
        assert_eq!(songs, [("Led Zeppelin", "Rock & Roll"), ("Daft Punk", "One More Time")], "in order, the podcast left out");
        assert_eq!(i.playlists[0].songs[1].dur_ms, 320_357);
        assert_eq!(i.playlists[0].songs[1].added, 1_577_934_245);
        assert_eq!(i.liked.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["One More Time"]);
        assert_eq!(i.plays.len(), 1, "only a song played, once: its last listen");
        let p = &i.plays[0];
        assert_eq!((p.name.as_str(), p.from.as_str(), p.at, p.ms), ("One More Time", "apple-library", 1_682_944_496 - 320, 320_357));
    }

    #[test]
    fn a_property_list_is_read_strictly() {
        assert_eq!(plist("<plist><dict><key>a</key><string>x &lt;y&gt; &#x41;&#66;</string><key>b</key><array/><key>c</key><real>1.5</real></dict></plist>").unwrap(), Pl::Dict(vec![("a".into(), Pl::Str("x <y> AB".into())), ("b".into(), Pl::Array(vec![])), ("c".into(), Pl::Real(1.5))]));
        for bad in ["<plist><dict><string>no key</string></dict></plist>", "<plist><dict><key>a</key></plist>", "<html></html>", "<plist><integer>x</integer></plist>", "<plist><dict><key>a</key><string>a<b</string></dict></plist>", ""] {
            assert!(plist(bad).is_err(), "{bad}");
        }
        let deep = format!("<plist>{}{}</plist>", "<array>".repeat(DEPTH_MAX + 2), "</array>".repeat(DEPTH_MAX + 2));
        assert!(plist(&deep).is_err());
        assert!(from_library("<plist><dict><key>Major Version</key><integer>1</integer></dict></plist>").is_err());
    }

    #[test]
    fn the_library_file_is_found_by_its_place_alone() {
        let home = crate::config::dir().join(format!("apple-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(found_in(&home), None);
        // macOS's Music app, sharing its library as XML.
        let mac = home.join("Music").join("Music").join("Library.xml");
        std::fs::create_dir_all(mac.parent().unwrap()).unwrap();
        std::fs::write(&mac, LIBRARY).unwrap();
        assert_eq!(found_in(&home), Some(mac.clone()));
        let file = home.join("Music").join("Apple Music").join("Apple Music Library.xml");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, LIBRARY).unwrap();
        assert_eq!(found_in(&home), Some(file.clone()));
        let older = home.join("Music").join("iTunes").join("iTunes Library.xml");
        std::fs::create_dir_all(older.parent().unwrap()).unwrap();
        std::fs::write(&older, "").unwrap();
        assert_eq!(found_in(&home), Some(older));
        let _ = std::fs::remove_dir_all(&home);
    }

    const PLAY_ACTIVITY: &str = "Album Name,Song Name,Container Artist Name,Event Start Timestamp,Play Duration Milliseconds,Media Duration In Milliseconds\n\
        Discovery,One More Time,Daft Punk,2023-05-01T12:00:00.000Z,320000,320357\n\
        Discovery,Aerodynamic,Daft Punk,2023-05-01T12:06:00.000Z,29999,212000\n\
        \"Hot Space\",\"Under Pressure\",\"Queen, David Bowie\",2023-05-01T12:10:00.000Z,248000,248440\n";

    #[test]
    fn apple_s_play_activity_gives_listens_of_thirty_seconds_or_more() {
        let i = from_privacy_csv("Apple Music Play Activity.csv", PLAY_ACTIVITY).unwrap();
        assert!(i.playlists.is_empty());
        let plays: Vec<(&str, &str, u64, u32)> = i.plays.iter().map(|p| (p.artist.as_str(), p.name.as_str(), p.at, p.ms)).collect();
        assert_eq!(plays, [("Daft Punk", "One More Time", 1_682_942_400, 320_000), ("Queen, David Bowie", "Under Pressure", 1_682_943_000, 248_000)]);
        assert!(i.plays.iter().all(|p| p.from == "apple-privacy"));
        // The daily history: "Artist - Title" in one column, a day alone.
        let daily = "Country,Track Description,Date Played,Hours,Play Duration Milliseconds\nNL,Daft Punk - One More Time,20230501,12,640000\nNL,Daft Punk - Aerodynamic,20230501,12,1000\n";
        let i = from_privacy_csv("Apple Music - Play History Daily Tracks.csv", daily).unwrap();
        assert_eq!(i.plays.len(), 1);
        assert_eq!((i.plays[0].artist.as_str(), i.plays[0].at), ("Daft Punk", 1_682_899_200));
    }

    /// A `.zip` of these files, stored: (name, bytes).
    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let mut crc = flate2::Crc::new();
            crc.update(bytes);
            let at = out.len() as u32;
            let common = |b: &mut Vec<u8>| {
                for x in [&20u16.to_le_bytes()[..], &0u16.to_le_bytes(), &0u16.to_le_bytes(), &0u32.to_le_bytes(), &crc.sum().to_le_bytes(), &(bytes.len() as u32).to_le_bytes(), &(bytes.len() as u32).to_le_bytes(), &(name.len() as u16).to_le_bytes(), &0u16.to_le_bytes()] {
                    b.extend_from_slice(x);
                }
            };
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            common(&mut out);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(bytes);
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

    /// Spotify's account data: its playlists in order and its saved songs come in beside
    /// its listens (they were dropped without a word), and an export without listens, or
    /// one file of it, is taken as a library.
    #[test]
    fn spotify_s_export_brings_its_playlists_and_saved_songs() {
        let dir = crate::config::dir().join(format!("spotify-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let playlists = r#"{"playlists":[{"name":"Night drive","lastModifiedDate":"2024-02-03","items":[
            {"track":{"trackName":"Glass","artistName":"Nova Kade","albumName":"Panes","trackUri":"spotify:track:1"},"episode":null,"localTrack":null,"addedDate":"2024-02-01"},
            {"track":null,"episode":{"episodeName":"Talk","showName":"A show"},"localTrack":null,"addedDate":"2024-02-02"},
            {"track":{"trackName":"Harbor","artistName":"Ferro","albumName":"Docks","trackUri":"spotify:track:2"},"episode":null,"localTrack":null,"addedDate":"2024-02-03"}]},
            {"name":"Empty","items":[]}]}"#;
        let saved = r#"{"tracks":[{"artist":"Ferro","album":"Docks","track":"Anchor","uri":"spotify:track:3"}],"albums":[],"shows":[]}"#;
        let listens = r#"[{"endTime":"2024-02-01 10:00","artistName":"Nova Kade","trackName":"Glass","msPlayed":180000}]"#;
        let whole = dir.join("my_spotify_data.zip");
        std::fs::write(&whole, stored_zip(&[("Spotify Account Data/StreamingHistory_music_0.json", listens.as_bytes()), ("Spotify Account Data/Playlist1.json", playlists.as_bytes()), ("Spotify Account Data/YourLibrary.json", saved.as_bytes()), ("Spotify Account Data/Userdata.json", b"{}")])).unwrap();
        assert!(crate::stats::is_history_drop(&whole));
        let i = from_spotify(&whole).unwrap();
        let names = |songs: &[ImpSong]| songs.iter().map(|s| format!("{} - {}", s.artist, s.name)).collect::<Vec<_>>();
        assert_eq!((i.playlists[0].name.as_str(), names(&i.playlists[0].songs)), ("Night drive", vec!["Nova Kade - Glass".to_owned(), "Ferro - Harbor".to_owned()]));
        assert_eq!(i.playlists[0].songs[0].added, 1_706_745_600);
        assert_eq!(names(&i.liked), ["Ferro - Anchor"]);
        // Without its listens it is a library all the same, and so is a file of it.
        let lists = dir.join("lists.zip");
        std::fs::write(&lists, stored_zip(&[("Spotify Account Data/Playlist1.json", playlists.as_bytes())])).unwrap();
        assert!(!crate::stats::is_history_drop(&lists) && is_library_drop(&lists));
        assert_eq!(read_path(&lists).unwrap().playlists.len(), 2);
        let file = dir.join("YourLibrary.json");
        std::fs::write(&file, saved).unwrap();
        assert!(is_library_drop(&file));
        assert_eq!(read_path(&file).unwrap().liked.len(), 1);
        // Listens alone (the extended history) bring no playlist; other files are no library.
        let only = dir.join("only.zip");
        std::fs::write(&only, stored_zip(&[("StreamingHistory_music_0.json", listens.as_bytes())])).unwrap();
        assert!(from_spotify(&only).unwrap().is_empty());
        assert!(!["noobify-playlist.json", "playlist.json", "playlists1.json", "Playlist1.txt", "Userdata.json"].iter().any(|n| spotify_name(n)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The export unpacked: its playlists and saved songs come in from its folder, one or
    /// two folders down, as they do from its `.zip`; a folder of music is none.
    #[test]
    fn spotify_s_export_unpacked_is_read_too() {
        let dir = crate::config::dir().join(format!("unpacked-{}", std::process::id()));
        let inside = dir.join("my_spotify_data").join("Spotify Account Data");
        std::fs::create_dir_all(&inside).unwrap();
        let list = |name: &str, song: &str| format!(r#"{{"playlists":[{{"name":"{name}","items":[{{"track":{{"trackName":"{song}","artistName":"Nova Kade","albumName":"Panes"}},"addedDate":"2024-02-01"}}]}}]}}"#);
        std::fs::write(inside.join("Playlist1.json"), list("Night drive", "Glass")).unwrap();
        std::fs::write(inside.join("Playlist2.json"), list("Morning", "Harbor")).unwrap();
        std::fs::write(inside.join("YourLibrary.json"), r#"{"tracks":[{"artist":"Ferro","album":"Docks","track":"Anchor"}]}"#).unwrap();
        for folder in [&inside, &dir.join("my_spotify_data"), &dir] {
            let i = from_spotify(folder).unwrap();
            assert_eq!(i.playlists.iter().map(|l| (l.name.as_str(), l.songs.len())).collect::<Vec<_>>(), [("Night drive", 1), ("Morning", 1)], "{}", folder.display());
            assert_eq!((i.liked.len(), i.unread.len()), (1, 0));
        }
        // Dropped, it is a library (listening history in it: the stats' to take).
        assert!(is_library_drop(&inside) && !crate::stats::is_history_drop(&inside));
        assert_eq!(read_path(&inside).unwrap().playlists.len(), 2);
        std::fs::write(inside.join("StreamingHistory_music_0.json"), "[]").unwrap();
        assert!(crate::stats::is_history_drop(&inside));
        let music = dir.join("Spotify favourites");
        std::fs::create_dir_all(&music).unwrap();
        std::fs::write(music.join("song.mp3"), "ID3").unwrap();
        assert!(!is_library_drop(&music) && !crate::stats::is_history_drop(&music));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file of the export that is cut short is said so by name, in its `.zip` or not:
    /// an error alone, and beside what could be read a word after it.
    #[test]
    fn a_damaged_file_of_spotify_s_export_is_never_passed_over() {
        let dir = crate::config::dir().join(format!("damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (cut, saved) = (br#"{"playlists":[{"name":"Night dr"#, br#"{"tracks":[{"artist":"Ferro","album":"Docks","track":"Anchor"}]}"#);
        let alone = dir.join("alone.zip");
        std::fs::write(&alone, stored_zip(&[("Spotify Account Data/Playlist1.json", cut)])).unwrap();
        let why = from_spotify(&alone).err().expect("a damaged file read as an empty export");
        assert!(why.starts_with("Playlist1.json couldn't be read"), "{why}");
        assert_eq!(read_path(&alone).err(), Some(why));
        let beside = dir.join("beside.zip");
        std::fs::write(&beside, stored_zip(&[("Spotify Account Data/Playlist1.json", cut), ("Spotify Account Data/YourLibrary.json", saved)])).unwrap();
        let i = from_spotify(&beside).unwrap();
        assert_eq!((i.liked.len(), i.unread.as_slice()), (1, &["Playlist1.json".to_owned()][..]));
        let said = crate::resolve::Saved { lists: 1, songs: 1, matched: 1, unread: i.unread, ..Default::default() }.said();
        assert_eq!(said, "Imported 1 playlist (1 song). Playlist1.json couldn't be read: it is damaged or cut short");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apple_s_privacy_zip_is_read_in_memory_with_the_same_checks() {
        let dir = crate::config::dir().join(format!("apple-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip = dir.join("Apple Media Services information.zip");
        let library = "Title,Artist,Album,Track Duration\nWonderwall,Oasis,Morning Glory,258000\n";
        std::fs::write(&zip, stored_zip(&[("Apple_Media_Services/Apple Music Activity/Apple Music Play Activity.csv", PLAY_ACTIVITY.as_bytes()), ("Apple_Media_Services/Apple Music Activity/Apple Music Library Tracks.csv", library.as_bytes()), ("Apple_Media_Services/Other/Account.csv", b"Email\nx@y\n")])).unwrap();
        assert_eq!(kind_of(&zip), Some(Kind::PrivacyZip));
        assert!(is_library_drop(&zip));
        let i = read_path(&zip).unwrap();
        assert_eq!(i.plays.len(), 2);
        assert_eq!(i.playlists.len(), 1);
        assert_eq!(i.playlists[0].songs[0].name, "Wonderwall");
        // A name stepping outside the .zip: nothing is read.
        let bad = dir.join("bad.zip");
        std::fs::write(&bad, stored_zip(&[("Apple Music Play Activity.csv", PLAY_ACTIVITY.as_bytes()), ("../escape.csv", b"x")])).unwrap();
        assert!(from_privacy_zip(&bad).err().unwrap().contains("outside itself"));
        // Bigger than it may unpack: refused, whatever it says.
        let mut seen = 0;
        assert!(crate::stats::zip_texts_within(&zip, privacy_name, 64, 1 << 20, &mut |_, _| seen += 1).is_err());
        assert!(crate::stats::zip_texts_within(&zip, privacy_name, 1 << 20, 100, &mut |_, _| seen += 1).unwrap_err().contains("too big"));
        // Not Apple's: not taken for it.
        let other = dir.join("other.zip");
        std::fs::write(&other, stored_zip(&[("photos/a.csv", b"x,y\n")])).unwrap();
        assert!(!is_library_drop(&other));
        assert!(from_privacy_zip(&other).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drop_is_told_apart_by_its_first_bytes() {
        let dir = crate::config::dir().join(format!("apple-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, text: &str| {
            let p = dir.join(name);
            std::fs::write(&p, text).unwrap();
            p
        };
        assert!(is_library_drop(&put("Library.xml", LIBRARY)));
        assert!(!is_library_drop(&put("other.xml", "<?xml version=\"1.0\"?><html><body/></html>")));
        assert!(!is_library_drop(&put("settings.xml", "<plist version=\"1.0\"><dict><key>Volume</key><integer>3</integer></dict></plist>")));
        assert!(is_library_drop(&put("songs.csv", "Track Name,Artist Name(s)\nA,B\n")));
        assert!(!is_library_drop(&put("money.csv", "Date,Amount\n")));
        assert!(!is_library_drop(&put("song.mp3", "ID3")));
        assert!(!is_library_drop(&dir));
        // (Spotify's own export is still Spotify's.)
        let spotify = put("Streaming_History_Audio_2023.json", "[]");
        assert!(!is_library_drop(&spotify) && crate::stats::is_history_drop(&spotify));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_apple_music_playlist_link_is_known_by_its_id() {
        let id = Some("pl.f4d106fed2bd41149aaacabb233eb5eb".to_owned());
        assert_eq!(apple_playlist_id("https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb"), id);
        assert_eq!(apple_playlist_id("music.apple.com/gb/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb?l=en"), id);
        assert_eq!(apple_playlist_id("https://music.apple.com/us/playlist/pl.u-abc123"), Some("pl.u-abc123".into()));
        assert_eq!(apple_playlist_id("https://music.apple.com/us/album/discovery/697194953"), None);
        assert_eq!(apple_playlist_id("https://evil.example/music.apple.com/us/playlist/x/pl.abc"), None);
        assert_eq!(apple_playlist_id("https://music.apple.com/us/playlist/x/pl.ab<c"), None);
    }

    /// The page asked for is made from the link's country and id alone, whatever else
    /// the link carries; and Apple's site may send it on only to a page of its own.
    #[test]
    fn an_apple_music_link_is_asked_for_only_as_apple_s_own_page() {
        let url = |l: &str| apple_playlist_url(l);
        let canonical = Some("https://music.apple.com/gb/playlist/pl.abc123".to_owned());
        assert_eq!(url("https://music.apple.com/GB/playlist/road-trip/pl.abc123?l=en&x=https://evil.example#frag"), canonical);
        assert_eq!(url("music.apple.com/gb/playlist/road-trip/pl.abc123/extra/../../steps"), canonical);
        assert_eq!(url("http://embed.music.apple.com/gb/playlist/pl.abc123"), canonical);
        assert_eq!(url("https://music.apple.com/playlist/road-trip/pl.abc123"), Some("https://music.apple.com/us/playlist/pl.abc123".to_owned()));
        // Anything before the host, another host or a port, a smuggled path: none.
        for bad in [
            "https://user@music.apple.com/us/playlist/x/pl.abc",
            "https://music.apple.com@evil.example/us/playlist/x/pl.abc",
            "https://music.apple.com.evil.example/us/playlist/x/pl.abc",
            "https://music.apple.com:8080/us/playlist/x/pl.abc",
            "https://127.0.0.1/us/playlist/x/pl.abc",
            "https://music.apple.com/us/playlist/x/pl..%2f..",
            "https://music.apple.com/us/playlist/x/pl.a..b",
            "https://music.apple.com/us/playlist/x/pl.a/b\\c",
            "https://music.apple.com/usa/playlist/x/pl.abc",
            "https://music.apple.com/us/album/x/pl.abc",
            "https://music.apple.com/us/playlist/a/b/pl.abc",
        ] {
            assert_eq!(url(bad), None, "{bad}");
        }
        // Where Apple's site sends a request on.
        assert_eq!(apple_hop("https://music.apple.com/us/playlist/road-trip/pl.abc"), Some("https://music.apple.com/us/playlist/road-trip/pl.abc".to_owned()));
        assert_eq!(apple_hop("/us/playlist/road-trip/pl.abc"), Some("https://music.apple.com/us/playlist/road-trip/pl.abc".to_owned()));
        for bad in ["http://music.apple.com/us/playlist/x/pl.abc", "https://evil.example/", "//evil.example/x", "https://music.apple.com.evil.example/", "https://music.apple.com@evil.example/", "https://user@music.apple.com/x", "https://127.0.0.1/", "https://[::1]/", "https://music.apple.com:444/x", "file:///C:/x", ""] {
            assert_eq!(apple_hop(bad), None, "{bad}");
        }
    }

    /// Lengths that aren't numbers, or are endless, come to nothing: never a panic, never
    /// the longest length there is.
    #[test]
    fn a_length_that_is_no_number_is_none() {
        for bad in ["inf:0", "NaN:1", "-1:30", "1:0:0:0:0", "1:2:3:4:5:6:7:8:9"] {
            assert_eq!(length_ms(bad, false), 0, "{bad}");
        }
        assert_eq!(length_ms("1e20:0", false), u32::MAX, "capped, not overflowed");
        assert_eq!(length_ms("1:00:00:00", false), 216_000_000);
        for bad in ["PTNaNS", "PTinfS", "PT-3M", "PT1e309H", "PTxS"] {
            assert_eq!(iso_length(bad), 0, "{bad}");
        }
    }

    #[test]
    fn a_csv_row_keeps_at_most_its_columns_and_a_file_at_most_its_bytes() {
        let bomb = format!("a,b{}\n1,2{}\n", ",".repeat(100_000), ",x".repeat(10_000));
        let rows = csv_rows(&bomb);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.len() == COLS_MAX));
        assert_eq!(&rows[1][..2], ["1", "2"]);
        let dir = crate::config::dir().join(format!("apple-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("songs.csv");
        std::fs::write(&file, "x".repeat(101)).unwrap();
        assert!(read_bounded(&file, 100).unwrap_err().contains("too big"));
        assert_eq!(read_bounded(&file, 101).unwrap().len(), 101);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const SERVER_DATA: &str = r#"<html><head><title>Road Trip - Playlist - Apple Music</title>
<meta property="og:title" content="Road Trip on Apple Music">
<script type="application/json" id="serialized-server-data">[{"intent":{"$kind":"PlaylistDetailPageIntent"},"data":{"sections":[{"id":"header","items":[{"title":"Road Trip","subtitleLinks":[]}]},{"id":"track-list","items":[{"title":"One More Time","artistName":"Daft Punk","duration":320357,"tertiaryLinks":[{"title":"Discovery"}]},{"title":"Wonderwall","artistName":"Oasis","duration":258000},{"title":"One More Time","artistName":"Daft Punk","duration":320357}]}]}}]</script>
</head><body></body></html>"#;

    const JSON_LD: &str = r#"<html><head><meta property="og:title" content="Chill &amp; Easy on Apple Music">
<script type="application/ld+json">{"@context":"http://schema.org","@type":"MusicPlaylist","name":"Chill & Easy","track":[{"@type":"MusicRecording","name":"Yellow","duration":"PT4M29S","byArtist":[{"@type":"MusicGroup","name":"Coldplay"}],"inAlbum":{"@type":"MusicAlbum","name":"Parachutes"}},{"@type":"MusicRecording","name":"Nameless"}]}</script>
</head></html>"#;

    #[test]
    fn an_apple_music_page_gives_its_songs_or_says_to_export_instead() {
        let l = apple_page(SERVER_DATA).unwrap();
        assert_eq!(l.name, "Road Trip");
        let songs: Vec<(&str, &str, u32)> = l.songs.iter().map(|s| (s.artist.as_str(), s.name.as_str(), s.dur_ms)).collect();
        assert_eq!(songs, [("Daft Punk", "One More Time", 320_357), ("Oasis", "Wonderwall", 258_000)], "each once");
        assert_eq!(l.songs[0].album, "Discovery");
        let l = apple_page(JSON_LD).unwrap();
        assert_eq!(l.name, "Chill & Easy");
        assert_eq!(l.songs, [ImpSong { name: "Yellow".into(), artist: "Coldplay".into(), album: "Parachutes".into(), dur_ms: 269_000, ..Default::default() }]);
        // Apple changed its pages: said plainly.
        for broken in ["<html><title>Apple Music</title></html>", "<script id=\"serialized-server-data\">{not json</script>", "<script type=\"application/ld+json\">{\"@type\":\"MusicPlaylist\",\"track\":[]}</script>", ""] {
            assert_eq!(apple_page(broken).err().unwrap(), APPLE_PAGE_ERROR, "{broken}");
        }
    }
}
