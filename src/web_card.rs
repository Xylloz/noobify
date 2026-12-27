//! One's own stats card, or a party's recap, shared as a link: "Share link" under
//! either opens a preview of every word the link's page will show (`said`), says that
//! it makes a public, unlisted link, how long it works and how to delete it; only when
//! they press "Make link" is the card sent, to the relay (relay/src/cards.js), which
//! keeps it at `<relay>/c/<id>` (a stats card) or `/r/<id>` (a recap) for the time they
//! chose (`Keep`). "Delete link" there takes it down at once, with the token the relay
//! gave this once and only this PC has.
//!
//! What goes is what the preview shows and nothing else (`stats` and `recap` make it;
//! a test holds the two to each other): the card's own words and figures, covers from
//! the places songs come from, and a song's own link (`link::linkable`) so it plays in
//! noobify. Never a file of the listener's own, nor its name or folder: a song, album
//! or artist known here only from files on this PC is left out (its name may be the
//! file's or its folder's); where songs were played from is said as "Local files" and
//! a share, no more. Their name only when they tick "Show my name". A recap names
//! nobody else at all, not even the party's own name: how many were there, and what
//! played.

use crate::stats::Play;
use crate::stats_card::{Card, Pick};
use eframe::egui::{self, Color32, RichText, Ui, vec2};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// How long a card's link works, as chosen (the relay's `TTLS`; a week unless chosen).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keep {
    Day,
    #[default]
    Week,
    Month,
}

impl Keep {
    pub const ALL: [Keep; 3] = [Keep::Day, Keep::Week, Keep::Month];

    pub fn secs(self) -> u64 {
        match self {
            Keep::Day => 86_400,
            Keep::Week => 604_800,
            Keep::Month => 2_592_000,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Keep::Day => "24 hours",
            Keep::Week => "7 days",
            Keep::Month => "30 days",
        }
    }
}

/// Which card a link is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stats,
    Recap,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Stats => "stats",
            Kind::Recap => "recap",
        }
    }

    /// What its link is under: "/c/<id>", "/r/<id>".
    fn letter(self) -> &'static str {
        match self {
            Kind::Stats => "c",
            Kind::Recap => "r",
        }
    }
}

// ---- What a link says ----

/// What this PC knows of where a song was played from.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// From where any noobify plays it: its link.
    Linked(String),
    /// From somewhere else on the web (the catalogue's, Discogs'): by its name alone.
    Unlinked,
    /// Only ever from a file of the listener's own: it never goes.
    Own,
}

impl Found {
    fn rank(&self) -> u8 {
        match self {
            Found::Own => 0,
            Found::Unlinked => 1,
            Found::Linked(_) => 2,
        }
    }
}

/// Where the songs, albums and artists of the listening log were played from, by their
/// names as a card names them (see `key`).
#[derive(Default)]
pub struct Places {
    songs: HashMap<(String, String), Found>,
    /// Albums and artists, and whether they are known here only from the listener's
    /// own files.
    albums: HashMap<(String, String), bool>,
    artists: HashMap<String, bool>,
}

/// A name as a card names it (`member_stats::name`), in the case `stats::tops` groups
/// it by: exactly, not made plain (`lyrics::norm` would take "September (Private Demo)"
/// and "September" for one, and a name of brackets alone for any other such).
fn key(s: &str) -> String {
    crate::along::clean(s, 80).to_lowercase()
}

/// A song of the listener's own files, or of no known place: a file here (`local:`,
/// `file:`), someone's file as a party shares it (`private:`), or with no address at all.
fn own_or_unknown(uri: &str) -> bool {
    crate::share::own_file(uri) || crate::along::is_private(uri) || uri.trim().is_empty()
}

impl Places {
    /// From the listening log: each song by its latest play from where any noobify plays
    /// it, else as anywhere on the web, else as a file of the listener's own.
    pub fn of(plays: &[Play]) -> Places {
        let mut places = Places::default();
        for p in plays {
            let own = own_or_unknown(&p.uri);
            let found = if own {
                Found::Own
            } else if crate::link::linkable(&p.uri) {
                Found::Linked(p.uri.clone())
            } else {
                Found::Unlinked
            };
            let artist = key(&p.artist);
            let song = places.songs.entry((key(&p.name), artist.clone())).or_insert(Found::Own);
            if found.rank() >= song.rank() {
                *song = found;
            }
            if !p.album.is_empty() {
                *places.albums.entry((key(&p.album), artist.clone())).or_insert(true) &= own;
            }
            *places.artists.entry(artist).or_insert(true) &= own;
        }
        places
    }

    /// Where a song on a card was played from: `None` when it isn't known here at all.
    /// (A name with nothing in it is never known: nothing goes by it.)
    fn song(&self, p: &Pick) -> Option<&Found> {
        let name = key(&p.name);
        if name.is_empty() {
            return None;
        }
        self.songs.get(&(name, key(&p.by)))
    }

    /// Whether an album, or artist, may go: known here, and not only from own files.
    fn album_goes(&self, p: &Pick) -> bool {
        let name = key(&p.name);
        !name.is_empty() && self.albums.get(&(name, key(&p.by))) == Some(&false)
    }

    fn artist_goes(&self, name: &str) -> bool {
        let name = key(name);
        !name.is_empty() && self.artists.get(&name) == Some(&false)
    }
}

/// A cover that may go: from the places songs come from (as a friend's card takes
/// them), never a file's.
fn cover(art: &Option<String>) -> Option<&str> {
    art.as_deref().filter(|a| a.len() <= 300 && crate::along::cover_from_known_place(a))
}

/// A song on a card as it goes, if it may: never one known here only from the
/// listener's own files, nor one not known here at all.
fn song_of(p: &Pick, places: &Places) -> Option<Map<String, Value>> {
    let found = places.song(p)?;
    if *found == Found::Own || p.name.trim().is_empty() {
        return None;
    }
    let mut s = Map::new();
    s.insert("t".into(), p.name.clone().into());
    if !p.by.is_empty() {
        s.insert("a".into(), p.by.clone().into());
    }
    if let Found::Linked(u) = found {
        s.insert("u".into(), u.clone().into());
    }
    if let Some(art) = cover(&p.art) {
        s.insert("art".into(), art.into());
    }
    Some(s)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// "Dec 4", with its year when it isn't `today`'s: as the page may say a day.
fn day_said(day: i64, today: i64) -> String {
    let ((y, m, d), (this, ..)) = (crate::stats::civil(day), crate::stats::civil(today));
    if y == this { format!("{} {d}", MONTHS[m as usize - 1]) } else { format!("{} {d}, {y}", MONTHS[m as usize - 1]) }
}

/// One's own stats card as its link shows it (relay/src/cards.js, `tidyStats`): the
/// card's title, figures and tops, and what it tells besides (its rhythm, where from,
/// its sound, what was on repeat), with `name` only when they chose to show it.
/// Nothing on it that is known here only from the listener's own files (see `Places`).
/// `None` when there is nothing to show.
pub fn stats(card: &Card, name: Option<&str>, places: &Places) -> Option<Value> {
    if card.is_empty() {
        return None;
    }
    let mut c = Map::new();
    c.insert("title".into(), card.title().into());
    if let Some(name) = name.map(|n| crate::along::clean(n, 40)).filter(|n| !n.is_empty()) {
        c.insert("name".into(), name.into());
    }
    if let Some(since) = card.since {
        c.insert("since".into(), crate::stats_card::month_name(since).into());
    }
    let mut figures = Map::new();
    if let Some(h) = card.hours.filter(|h| h.is_finite() && *h >= 0.0) {
        // (As the page says them: tenths under 10 hours, whole hours from there.)
        figures.insert("hours".into(), if h < 9.95 { json!((h * 10.0).round() / 10.0) } else { json!(h.round() as u64) });
    }
    if let Some(n) = card.plays {
        figures.insert("plays".into(), n.into());
    }
    if let Some(n) = card.streak.filter(|n| *n > 0) {
        figures.insert("streak".into(), n.into());
    }
    if !figures.is_empty() {
        c.insert("figures".into(), figures.into());
    }
    let rich = &card.rich;
    if let Some(r) = &rich.rhythm {
        let most = r.hours.iter().copied().max().unwrap_or(0).max(1);
        let hours: Vec<u32> = r.hours.iter().map(|&h| ((h as f64 * 100.0 / most as f64).round() as u32).min(100)).collect();
        c.insert("rhythm".into(), json!({"hours": hours, "who": r.who.name(), "peak": r.peak.min(23)}));
    }
    let shares = |v: &[(&'static str, u8)]| v.iter().take(3).filter(|(_, n)| *n > 0).map(|(name, n)| json!([name, n])).collect::<Vec<_>>();
    if !rich.sources.is_empty() {
        c.insert("sources".into(), shares(&rich.sources).into());
    }
    if !rich.dna.is_empty() {
        c.insert("sound".into(), shares(&rich.dna).into());
        let styles: Vec<String> = rich.styles.iter().take(3).map(|s| crate::along::clean(s, 32)).filter(|s| !s.is_empty()).collect();
        if !styles.is_empty() {
            c.insert("styles".into(), styles.into());
        }
    }
    let artists: Vec<Value> = card
        .artists
        .iter()
        .take(3)
        .filter(|a| places.artist_goes(&a.name))
        .map(|a| {
            let mut o = Map::new();
            o.insert("t".into(), a.name.clone().into());
            if let Some(art) = cover(&a.art) {
                o.insert("art".into(), art.into());
            }
            o.into()
        })
        .collect();
    if !artists.is_empty() {
        c.insert("artists".into(), artists.into());
    }
    let songs: Vec<Value> = card.songs.iter().take(3).filter_map(|s| song_of(s, places)).map(Value::from).collect();
    if !songs.is_empty() {
        c.insert("songs".into(), songs.into());
    }
    if let Some(album) = card.album.as_ref().filter(|a| places.album_goes(a)) {
        let mut a = Map::new();
        a.insert("t".into(), album.name.clone().into());
        if !album.by.is_empty() {
            a.insert("a".into(), album.by.clone().into());
        }
        if let Some(art) = cover(&album.art) {
            a.insert("art".into(), art.into());
        }
        c.insert("album".into(), a.into());
    }
    if let Some((song, times, day)) = &rich.on_repeat
        && let Some(mut s) = song_of(song, places)
    {
        s.insert("times".into(), (*times).into());
        s.insert("day".into(), day_said(*day, card.today.max(*day)).into());
        c.insert("repeat".into(), s.into());
    }
    Some(c.into())
}

/// The most songs, styles and artists a recap's link shows.
const RECAP_SONGS: usize = 5;
const RECAP_STYLES: usize = 4;
const RECAP_ARTISTS: usize = 5;

/// A party's recap as its link shows it (relay/src/cards.js, `tidyRecap`): what the
/// night was, never who was in it: how many were there, its songs and sound, `by` (the
/// sharer's own name) only when they chose to show it. Not the party's own name (its
/// host chose it, not them), and no song or artist known only from someone's own
/// files. `None` when nothing played.
pub fn recap(r: &crate::party_log::Recap, by: Option<&str>, today: i64) -> Option<Value> {
    let s = &r.stretch;
    // (A song of someone's own files, here or theirs, never goes, nor does its artist.)
    // (A file of someone's in the room is `private:` as the party has it, matched to a
    // song or not: its name is the file's, so it never goes.)
    let goes = |p: &crate::party_log::Play| !own_or_unknown(&p.track.uri) && p.mix.as_ref().is_none_or(|m| !own_or_unknown(&m.uri)) && !p.track.name.trim().is_empty();
    let counted: Vec<usize> = (0..s.plays.len()).filter(|&i| s.counted(i)).collect();
    if counted.is_empty() {
        return None;
    }
    let mut c = Map::new();
    if let Some(by) = by.map(|n| crate::along::clean(n, 40)).filter(|n| !n.is_empty()) {
        c.insert("by".into(), by.into());
    }
    let start = s.start / 1000;
    c.insert("day".into(), format!("{}, {}", WEEKDAYS[crate::stats::weekday(crate::stats::day_of(start))], day_said(crate::stats::day_of(start), today)).into());
    let minutes = (s.end().saturating_sub(s.start) / 60_000).min(7 * 24 * 60);
    if minutes > 0 {
        c.insert("minutes".into(), minutes.into());
    }
    c.insert("people".into(), s.people_count().clamp(1, 500).into());
    c.insert("plays".into(), counted.len().into());
    if s.reacts_kept && s.reactions_total() > 0 {
        c.insert("reactions".into(), s.reactions_total().into());
    }
    // The night's favourites first (the most reacted to, played most, liked), then the
    // rest in the order they played: each song once.
    let night = s.night(&r.genres());
    let f = &night.favourites;
    let firsts = f.loved.iter().map(|l| l.0).chain(f.again.iter().map(|a| a.0)).chain(f.saved.iter().map(|s| s.0)).chain(counted.iter().copied());
    let mut keys: Vec<&str> = Vec::new();
    let mut songs = Vec::new();
    for i in firsts {
        let Some(p) = s.plays.get(i) else { continue };
        if songs.len() == RECAP_SONGS || keys.contains(&p.key.as_str()) || !goes(p) {
            continue;
        }
        keys.push(&p.key);
        let t = p.mix.as_ref().unwrap_or(&p.track);
        let mut o = Map::new();
        o.insert("t".into(), crate::along::clean(&p.track.name, 120).into());
        let a = crate::along::clean(&p.track.artists, 120);
        if !a.is_empty() {
            o.insert("a".into(), a.into());
        }
        if crate::link::linkable(&t.uri) {
            o.insert("u".into(), t.uri.clone().into());
        }
        if let Some(art) = cover(&t.art).or(cover(&p.track.art)) {
            o.insert("art".into(), art.into());
        }
        songs.push(Value::from(o));
    }
    if !songs.is_empty() {
        c.insert("songs".into(), songs.into());
    }
    let styles: Vec<Value> = night.sound.styles.iter().map(|(name, share, _)| (crate::along::clean(name, 32), (share * 100.0).round() as u32)).filter(|(n, pct)| !n.is_empty() && *pct >= 1).take(RECAP_STYLES).map(|(n, pct)| json!([n, pct.min(100)])).collect();
    if !styles.is_empty() {
        c.insert("styles".into(), styles.into());
    }
    // Its artists played most, counted from the songs that may go alone.
    let mut by_artist: Vec<(String, u32)> = Vec::new();
    for &i in &counted {
        let p = &s.plays[i];
        let lead = crate::along::clean(&p.track.artists, 80);
        if !goes(p) || lead.is_empty() {
            continue;
        }
        match by_artist.iter_mut().find(|(a, _)| crate::lyrics::norm(a) == crate::lyrics::norm(&lead)) {
            Some((_, n)) => *n += 1,
            None => by_artist.push((lead, 1)),
        }
    }
    by_artist.sort_by(|a, b| b.1.cmp(&a.1));
    let artists: Vec<Value> = by_artist.into_iter().take(RECAP_ARTISTS).map(|(a, n)| json!([a, n])).collect();
    if !artists.is_empty() {
        c.insert("artists".into(), artists.into());
    }
    Some(c.into())
}

/// A recap as `recap` makes it with its sharer's name (`by`), from the one made
/// without: `None` for a name with nothing in it once cleaned.
pub fn with_by(plain: &Value, by: &str) -> Option<Value> {
    let by = crate::along::clean(by, 40);
    let mut v = plain.clone();
    (!by.is_empty()).then(|| {
        v["by"] = by.into();
        v
    })
}

// ---- What the preview says ----

fn grouped(n: u64) -> String {
    crate::catalog::grouped(n)
}

/// Hours as the page says them: "8.5", "12", "1,204".
fn hours_said(h: f64) -> String {
    if h < 10.0 { format!("{h:.1}") } else { grouped(h.round() as u64) }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", grouped(n), if n == 1 { one } else { many })
}

fn shares_said(v: &Value) -> String {
    v.as_array().into_iter().flatten().filter_map(|p| Some(format!("{}% {}", p[1].as_u64()?, p[0].as_str()?))).collect::<Vec<_>>().join(" \u{b7} ")
}

fn song_said(s: &Value) -> String {
    let t = s["t"].as_str().unwrap_or("");
    match s["a"].as_str() {
        Some(a) => format!("{t} \u{b7} {a}"),
        None => t.to_owned(),
    }
}

/// What a link's page is called: its title, with its sharer's name when they chose it.
pub fn title(kind: Kind, c: &Value) -> String {
    match kind {
        Kind::Stats => {
            let t = c["title"].as_str().unwrap_or("");
            match c["name"].as_str() {
                Some(n) if t == "All-time" => format!("{n}'s all-time listening"),
                Some(n) => format!("{n}'s {}", t.strip_prefix("This ").unwrap_or(t)),
                None => t.to_owned(),
            }
        }
        Kind::Recap => c["by"].as_str().map_or_else(|| "A listening party".to_owned(), |by| format!("{by}'s listening party")),
    }
}

/// Every word a link's page shows, line by line, as the preview shows them: what is
/// sent is this and nothing else (see the tests).
pub fn said(kind: Kind, c: &Value) -> Vec<String> {
    let mut lines = vec![title(kind, c)];
    let list = |key: &str| c[key].as_array().cloned().unwrap_or_default();
    match kind {
        Kind::Stats => {
            if let Some(since) = c["since"].as_str() {
                lines.push(format!("Listening since {since}"));
            }
            let f = &c["figures"];
            let figures: Vec<String> = [
                f["hours"].as_f64().map(|h| format!("{} hours", hours_said(h))),
                f["plays"].as_u64().map(|n| plural(n, "play", "plays")),
                f["streak"].as_u64().map(|n| format!("{} day streak", grouped(n))),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !figures.is_empty() {
                lines.push(figures.join(" \u{b7} "));
            }
            if let (Some(who), Some(peak)) = (c["rhythm"]["who"].as_str(), c["rhythm"]["peak"].as_u64()) {
                lines.push(format!("Listening rhythm: {who}, peak {} (and a chart of the day's hours)", crate::stats::hour_name(peak as usize, false)));
            }
            let artists: Vec<&str> = c["artists"].as_array().into_iter().flatten().filter_map(|a| a["t"].as_str()).collect();
            if !artists.is_empty() {
                lines.push(format!("Top artists: {}", artists.join(", ")));
            }
            for s in list("songs") {
                lines.push(format!("Top song: {}", song_said(&s)));
            }
            if c["album"].is_object() {
                lines.push(format!("Top album: {}", song_said(&c["album"])));
            }
            if c["repeat"].is_object() {
                let r = &c["repeat"];
                lines.push(format!("On repeat: {} \u{b7} {}\u{d7} on {}", song_said(r), r["times"].as_u64().unwrap_or(0), r["day"].as_str().unwrap_or("")));
            }
            if c["sources"].is_array() {
                lines.push(format!("Played from: {}", shares_said(&c["sources"])));
            }
            if c["sound"].is_array() {
                lines.push(format!("Their sound: {}", shares_said(&c["sound"])));
            }
            let styles: Vec<&str> = c["styles"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !styles.is_empty() {
                lines.push(format!("Styles: {}", styles.join(" \u{b7} ")));
            }
        }
        Kind::Recap => {
            if let Some(day) = c["day"].as_str() {
                lines.push(format!("A listening party \u{b7} {day}"));
            }
            let minutes = c["minutes"].as_u64();
            let figures: Vec<String> = [
                minutes.map(|m| if m >= 120 { format!("{:.1} hours", m as f64 / 60.0) } else { plural(m, "minute", "minutes") }),
                c["plays"].as_u64().map(|n| plural(n, "song", "songs")),
                c["people"].as_u64().map(|n| plural(n, "listener", "listeners")),
                c["reactions"].as_u64().map(|n| plural(n, "reaction", "reactions")),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !figures.is_empty() {
                lines.push(figures.join(" \u{b7} "));
            }
            if c["styles"].is_array() {
                lines.push(format!("The sound of the night: {}", shares_said(&c["styles"])));
            }
            for s in list("songs") {
                lines.push(format!("Song of the night: {}", song_said(&s)));
            }
            let artists: Vec<String> = list("artists").iter().filter_map(|a| Some(format!("{} ({})", a[0].as_str()?, a[1].as_u64()?))).collect();
            if !artists.is_empty() {
                lines.push(format!("Played most: {}", artists.join(" \u{b7} ")));
            }
            lines.push("Nobody else from the party is named, nor the party's own name.".to_owned());
        }
    }
    let covers = ["artists", "songs"].iter().any(|k| list(k).iter().any(|s| s["art"].is_string())) || c["album"]["art"].is_string() || c["repeat"]["art"].is_string();
    if covers {
        lines.push("With the covers, as Spotify, YouTube, SoundCloud or Deezer show them".to_owned());
    }
    let linked = ["songs"].iter().any(|k| list(k).iter().any(|s| s["u"].is_string())) || c["repeat"]["u"].is_string();
    if linked {
        lines.push("Songs from Spotify, YouTube, SoundCloud or Deezer with a Play button that opens them in noobify".to_owned());
    }
    lines
}

// ---- Sending it ----

/// The links of cards shared from this PC, by what was shared (see `key_of`): as for
/// shared playlists, its token kept here alone, to delete it.
fn shared_file() -> std::path::PathBuf {
    #[cfg(test)]
    {
        let test = std::thread::current().name().unwrap_or("test").replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        return crate::config::dir().join(format!("shared-cards-{test}.json"));
    }
    #[cfg(not(test))]
    crate::config::dir().join("shared-cards.json")
}

/// A link shared from this PC, with what it is of (for "Shared before").
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    pub link: crate::share::Link,
    pub title: String,
}

static SHARED_FILE: Mutex<()> = Mutex::new(());

fn shared_before() -> HashMap<String, Kept> {
    std::fs::read(shared_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn keep_all(mut all: HashMap<String, Kept>, now: u64) {
    all.retain(|_, k| now < k.link.expires_at);
    if let Ok(json) = serde_json::to_vec(&all) {
        let _ = std::fs::create_dir_all(crate::config::dir());
        let _ = crate::config::save(shared_file(), json);
    }
}

/// What a card's link is kept by here: its kind and every word of it, so the same card
/// shared again while its link works is the same link.
fn key_of(kind: Kind, card: &Value) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    card.to_string().hash(&mut h);
    format!("{}:{:016x}", kind.word(), h.finish())
}

/// The links of this kind shared from this PC that still work, the newest first.
pub fn links(kind: Kind, now: u64) -> Vec<(String, Kept)> {
    let mut all: Vec<(String, Kept)> = shared_before().into_iter().filter(|(k, v)| k.starts_with(&format!("{}:", kind.word())) && now < v.link.expires_at).collect();
    all.sort_by(|a, b| b.1.link.expires_at.cmp(&a.1.link.expires_at));
    all
}

/// The link this very card was shared at, while it works.
pub fn active(kind: Kind, card: &Value, now: u64) -> Option<Kept> {
    shared_before().remove(&key_of(kind, card)).filter(|k| now < k.link.expires_at)
}

/// A card's id as the relay makes them: 12 letters, digits, `-` and `_`.
fn id_ok(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The relay's own answer: JSON, not a page from what is in front of it.
fn from_relay(answer: &ureq::http::Response<ureq::Body>) -> bool {
    answer.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("application/json"))
}

/// A request that got no answer, as said: `so` ends it.
fn unanswered(e: &ureq::Error, so: &str) -> String {
    crate::trace(&format!("web card: {e}"));
    match e {
        e if e.to_string().contains(crate::net::OFFLINE) => format!("noobify is offline, {so}"),
        ureq::Error::Timeout(_) => format!("noobify.xyz took too long to answer, {so}. Check your connection and try again"),
        _ => format!("Couldn't reach noobify.xyz, {so}. Check your connection or firewall and try again"),
    }
}

/// What is said when the relay, or the site in front of it, doesn't take cards yet:
/// one from before them answers their address as it does any it doesn't know.
pub const NOT_YET: &str = "Sharing a card as a link isn't open on noobify's side yet, so nothing was shared. Copy or save its picture instead, or try again after the next update";

/// Shares `card` for `keep`: the link given before for the very same card while it
/// still works, or a new one. Blocks: call from a worker thread. Goes through the one
/// web client (see `http`): refused while working offline and in sealed runs.
pub fn share(kind: Kind, card: &Value, keep: Keep) -> Result<Kept, String> {
    share_at(&crate::along::site(), kind, card, keep)
}

fn share_at(site: &str, kind: Kind, card: &Value, keep: Keep) -> Result<Kept, String> {
    let now = crate::now_secs();
    if let Some(kept) = active(kind, card, now) {
        return Ok(kept);
    }
    let link = send_to(site, kind, card, keep, now)?;
    let kept = Kept { link, title: title(kind, card) };
    let _held = SHARED_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = shared_before();
    all.insert(key_of(kind, card), kept.clone());
    keep_all(all, now);
    Ok(kept)
}

fn send_to(site: &str, kind: Kind, card: &Value, keep: Keep, now: u64) -> Result<crate::share::Link, String> {
    let so = "so nothing was shared";
    let body = json!({"kind": kind.word(), "ttl": keep.secs(), "card": card});
    let mut answer = crate::http::post(&format!("{site}/api/cards")).config().http_status_as_error(false).build().send_json(&body).map_err(|e| unanswered(&e, so))?;
    let (status, relays) = (answer.status().as_u16(), from_relay(&answer));
    crate::trace(&format!("web card: answered {status}"));
    if !(200..300).contains(&status) {
        return Err(match (status, relays) {
            // (A relay from before cards, or a site not passing them on: its "not found".)
            (404 | 405 | 501, _) => NOT_YET.to_owned(),
            (429, _) => "Too many links shared just now. Try again in a minute".to_owned(),
            (413, _) => "That card is too big to share as a link".to_owned(),
            (400, true) => "That card couldn't be shared: there's nothing on it a link can show".to_owned(),
            (500..=599, _) => format!("noobify's share service is having trouble (error {status}), {so}. Try again in a few minutes"),
            _ => format!("noobify.xyz refused the request (error {status}), {so}. Try again later"),
        });
    }
    let said: Value = answer.body_mut().read_json().map_err(|_| concat!("Something between ", crate::os::this_pc!(), " and noobify.xyz answered in its place (a sign-in page or a filter?), so nothing was shared. Try another network").to_owned())?;
    link_said(site, kind, &said, now, keep).ok_or_else(|| "noobify's share service answered with something this version can't read, so nothing was shared. Update noobify and try again".to_owned())
}

/// The link the relay gave, as kept here: its id as an id must be, the link made here
/// (never one the answer names), no later than the time chosen.
fn link_said(site: &str, kind: Kind, said: &Value, now: u64, keep: Keep) -> Option<crate::share::Link> {
    let id = said["id"].as_str().filter(|id| id_ok(id))?;
    let delete_token = said["delete_token"].as_str().filter(|t| (32..=128).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))?;
    let latest = now + keep.secs();
    let expires_at = said["expires_at"].as_u64().filter(|&t| t > now).map_or(latest, |t| t.min(latest));
    Some(crate::share::Link { id: id.to_owned(), url: format!("{site}/{}/{id}", kind.letter()), expires_at, delete_token: delete_token.to_owned() })
}

/// Deletes the link kept by `key` at once: the relay forgets it, and so does this PC.
/// Blocks: call from a worker thread.
pub fn delete(key: &str) -> Result<(), String> {
    delete_at(&crate::along::site(), key)
}

fn delete_at(site: &str, key: &str) -> Result<(), String> {
    let now = crate::now_secs();
    let forget = || {
        let _held = SHARED_FILE.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = shared_before();
        all.remove(key);
        keep_all(all, now);
    };
    let Some(kept) = shared_before().remove(key).filter(|k| now < k.link.expires_at) else {
        forget();
        return Ok(());
    };
    let so = "so the link wasn't deleted";
    let answer = crate::http::delete(&format!("{site}/api/cards/{}", kept.link.id)).config().http_status_as_error(false).build().header("X-Noobify-Delete", &kept.link.delete_token).call().map_err(|e| unanswered(&e, so))?;
    match (answer.status().as_u16(), from_relay(&answer)) {
        // (Gone there already, as the relay itself says: gone.)
        (200..=299, _) | (404, true) => {
            forget();
            Ok(())
        }
        (403, true) => Err(concat!("The relay didn't take ", crate::os::this_pc!(), "'s token for that link, so it wasn't deleted").to_owned()),
        (status, _) => Err(format!("noobify.xyz didn't delete the link (error {status}). Try again later")),
    }
}

// ---- The dialog ----

/// Where a share is at.
#[derive(Clone)]
enum At {
    Asking,
    Sending,
    Shared(Kept),
    Failed(String),
}

/// The share dialog, while it is open: what card, with and without its sharer's name.
struct Dialog {
    kind: Kind,
    plain: Value,
    named: Option<(String, Value)>,
    show_name: bool,
    keep: Keep,
    at: At,
    /// A link being deleted, and what came of the last delete.
    deleting: Option<String>,
    note: Option<String>,
    /// The links of this kind shared before that still work, as read when it opened and
    /// after each share or delete (not read from disk each frame).
    before: Vec<(String, Kept)>,
    /// How tall their list is at most, for the window it is in (see `before_most`).
    before_most: f32,
}

impl Dialog {
    fn reread(&mut self, now: u64) {
        self.before = links(self.kind, now);
    }

    fn card(&self) -> &Value {
        match &self.named {
            Some((_, v)) if self.show_name => v,
            _ => &self.plain,
        }
    }
}

static OPEN: Mutex<Option<Dialog>> = Mutex::new(None);
/// What a worker thread came back with: (the share's or a delete's key, its outcome).
type Back = Arc<Mutex<Vec<Done>>>;
enum Done {
    /// A share, by its card's key (`key_of`): one of another card's never lands in this.
    Shared(String, Result<Kept, String>),
    Deleted(String, Result<(), String>),
}
static BACK: std::sync::LazyLock<Back> = std::sync::LazyLock::new(Back::default);

/// Opens the share dialog for a card: `plain`, as it goes without a name, and with
/// their `name` when they choose to show it (`named`, if they have one).
pub fn offer(kind: Kind, plain: Value, named: Option<(String, Value)>) {
    let now = crate::now_secs();
    let at = match active(kind, &plain, now) {
        Some(kept) => At::Shared(kept),
        None => At::Asking,
    };
    let mut d = Dialog { kind, plain, named, show_name: false, keep: Keep::default(), at, deleting: None, note: None, before: Vec::new(), before_most: BEFORE_MOST };
    d.reread(now);
    *OPEN.lock().unwrap() = Some(d);
}

/// Something to say of a Share link pressed with nothing to share (said as a toast by
/// `ui`, the next frame).
static SAID: Mutex<Option<String>> = Mutex::new(None);

/// Share link was pressed, and there is nothing on the card that may go: said so,
/// not nothing at all.
pub fn nothing_to_share(kind: Kind) {
    *SAID.lock().unwrap() = Some(nothing_said(kind).to_owned());
}

fn nothing_said(kind: Kind) -> &'static str {
    match kind {
        Kind::Stats => "Nothing on this card can be shared yet: play some songs from Spotify, YouTube, SoundCloud or Deezer first",
        Kind::Recap => "Nothing played in this party yet: there's nothing to share",
    }
}

/// Whether the share dialog is open (it holds Escape, as any window over the app does).
pub fn is_open() -> bool {
    OPEN.lock().unwrap().is_some()
}

/// What was pressed in the dialog.
#[derive(Debug, PartialEq)]
enum Act {
    Name(bool),
    Keep(Keep),
    Make,
    Copy,
    Delete(String),
    Close,
}

/// How wide the dialog is.
const WIDE: f32 = 400.0;
/// How tall its preview is at most before it scrolls.
const PREVIEW_MOST: f32 = 240.0;
/// Said in the dialog once its link is copied.
const COPIED: &str = "Link copied: paste it anywhere to share it.";
/// The smallest words in it.
const SMALL: f32 = 12.5;
/// Said under the preview when it holds more than is in sight.
fn more_said(lines: usize) -> String {
    format!("Scroll to see all {lines} lines \u{2193}")
}

/// What the dialog leaves of the window's height: its frame's margins, and a little
/// of the window around it.
const WINDOW_ROOM: f32 = 2.0 * 20.0 + 24.0;
/// The rest of the dialog besides its preview, at its tallest (before links shared
/// before): what the preview leaves room for.
const BESIDE_PREVIEW: f32 = 356.0;

/// How tall the preview is at most in a window `high` points high: `PREVIEW_MOST`
/// where there is the room, less in a small window, never under a few lines.
fn preview_most(high: f32) -> f32 {
    (high - WINDOW_ROOM - BESIDE_PREVIEW).clamp(PREVIEW_LEAST, PREVIEW_MOST)
}

/// The fewest points the preview has: two or three lines (its cue under them).
const PREVIEW_LEAST: f32 = 56.0;
/// One row of the links shared before, and their line and heading over them.
const BEFORE_ROW: f32 = 26.0;
const BEFORE_HEAD: f32 = 12.0;

/// How many links shared before the dialog lists (`d.before`, but for this card's own).
fn before_count(d: &Dialog) -> usize {
    let mine = key_of(d.kind, d.card());
    d.before.iter().filter(|(k, _)| *k != mine).count()
}

/// How tall the list of links shared before is at most in a window `high` points high,
/// for `n` of them: all, to `BEFORE_MOST`, where there is the room; in a small window
/// what the preview's fewest leave, one row at least (it scrolls, its bar in sight,
/// its heading saying how many).
fn before_most(high: f32, n: usize) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let room = high - WINDOW_ROOM - BESIDE_PREVIEW - PREVIEW_LEAST - BEFORE_HEAD - 4.0;
    room.clamp(BEFORE_ROW, BEFORE_MOST).min(n as f32 * BEFORE_ROW)
}

/// The preview's most in a window `high` points high, for the dialog as it is now: as
/// `preview_most`, with room kept for the links shared before.
fn preview_cap(high: f32, d: &Dialog) -> f32 {
    match before_count(d) {
        0 => preview_most(high),
        n => (high - WINDOW_ROOM - BESIDE_PREVIEW - BEFORE_HEAD - before_most(high, n)).clamp(PREVIEW_LEAST, PREVIEW_MOST),
    }
}

/// How tall the links shared before are at most before they scroll (three rows and a half).
const BEFORE_MOST: f32 = 120.0;

/// The dialog's insides: what it says, and what was pressed.
fn body(ui: &mut Ui, d: &Dialog, now: u64, online: bool, preview_most: f32) -> Option<Act> {
    let p = crate::theme::pal();
    let mut act = None;
    ui.set_width(WIDE);
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    let what = match d.kind {
        Kind::Stats => "your stats card",
        Kind::Recap => "this party's recap",
    };
    ui.label(RichText::new("Share as a link").size(18.0).strong().color(p.text));
    // ("It works for 7 days", or once made, "It has 6 days left".)
    let keep = match &d.at {
        At::Shared(k) => format!("It has {}", crate::share::time_left(&k.link, now)),
        _ => format!("It works for {}", d.keep.name()),
    };
    ui.add(egui::Label::new(RichText::new(format!("This makes a public, unlisted page of {what}: anyone with its link can open it, and nothing lists it or leads to it. {keep}, then is gone; delete it sooner here with Delete link. noobify.xyz keeps only what is below, never who shared it.")).size(13.0).color(p.dim)).wrap());
    // Every word the page will show.
    egui::Frame::new().fill(p.hover).corner_radius(10.0).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new("The page shows").size(SMALL).color(p.dim));
        // (All of it, or plainly more than is in sight: its bar there at rest, not only
        // under the pointer, and said under it. The page is no more than what is here.)
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        let lines = said(d.kind, d.card());
        let n = lines.len();
        let seen = egui::ScrollArea::vertical().id_salt("page shows").max_height(preview_most).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(ui, |ui| {
            for (i, line) in lines.into_iter().enumerate() {
                let text = if i == 0 { RichText::new(line).size(14.0).strong().color(p.text) } else { RichText::new(line).size(13.0).color(p.text) };
                ui.add(egui::Label::new(text).wrap());
            }
        });
        if seen.content_size.y > seen.inner_rect.height() + 0.5 {
            ui.label(RichText::new(more_said(n)).size(SMALL).color(p.accent2));
        }
    });
    match &d.at {
        At::Asking | At::Sending | At::Failed(_) => {
            let sending = matches!(d.at, At::Sending);
            if let Some((name, _)) = &d.named {
                let mut on = d.show_name;
                if ui.add_enabled(!sending, egui::Checkbox::new(&mut on, RichText::new(format!("Show my name ({name})")).size(13.0).color(p.text))).changed() {
                    act = Some(Act::Name(on));
                }
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new("Works for").size(13.0).color(p.dim));
                for k in Keep::ALL {
                    if ui.add_enabled(!sending, egui::Button::selectable(d.keep == k, RichText::new(k.name()).size(13.0))).clicked() {
                        act = Some(Act::Keep(k));
                    }
                }
            });
            if let At::Failed(why) = &d.at {
                ui.add(egui::Label::new(RichText::new(why).size(13.0).color(p.accent2)).wrap());
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let words = if sending { "Making the link\u{2026}" } else { "Make link" };
                let off = if online { "Making the link\u{2026}" } else { "noobify is offline: links can be made once it's back online" };
                if crate::views::pill_enabled(ui, words, true, online && !sending, "Make the page and copy its link", off).clicked() {
                    act = Some(Act::Make);
                }
                // (Not while it is being made: it is made either way, and is then shown here
                // to copy or delete.)
                if crate::views::pill_enabled(ui, "Cancel", false, !sending, "Close without sharing anything\tEsc", "The link is being made: wait to copy or delete it").clicked() {
                    act = Some(Act::Close);
                }
            });
        }
        At::Shared(kept) => {
            ui.add(egui::Label::new(RichText::new(&kept.link.url).size(13.0).color(p.accent2)).wrap().selectable(true));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if crate::views::pill(ui, "Copy link", true, "Copy the link, to paste to friends") {
                    act = Some(Act::Copy);
                }
                let deleting = d.deleting.as_deref() == Some(key_of(d.kind, d.card()).as_str());
                if crate::views::pill_enabled(ui, if deleting { "Deleting\u{2026}" } else { "Delete link" }, false, !deleting, "Take the page down now: its link stops working", "Deleting\u{2026}").clicked() {
                    act = Some(Act::Delete(key_of(d.kind, d.card())));
                }
                if crate::views::pill(ui, "Done", false, "Close\tEsc") {
                    act = Some(Act::Close);
                }
            });
        }
    }
    // Links of this kind shared before (a card changes from day to day), to delete:
    // every one of them, the list scrolling past a few.
    let mine = key_of(d.kind, d.card());
    let before: Vec<&(String, Kept)> = d.before.iter().filter(|(k, _)| *k != mine).collect();
    if !before.is_empty() {
        ui.separator();
        ui.label(RichText::new(format!("Shared before, still working ({})", before.len())).size(SMALL).color(p.dim));
        // (Its bar in sight at rest, as the preview's: there may be more than shows.)
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::vertical().id_salt("shared before").max_height(d.before_most).auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(ui, |ui| {
            for (key, kept) in before {
                ui.horizontal(|ui| {
                    let deleting = d.deleting.as_deref() == Some(key.as_str());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::views::pill_enabled(ui, if deleting { "Deleting\u{2026}" } else { "Delete" }, false, !deleting, "Take that page down now", "Deleting\u{2026}").clicked() {
                            act = Some(Act::Delete(key.clone()));
                        }
                        ui.add(egui::Label::new(RichText::new(format!("{} \u{b7} {}", kept.title, crate::share::time_left(&kept.link, now))).size(13.0).color(p.text)).truncate());
                    });
                });
            }
        });
    }
    if let Some(note) = &d.note {
        ui.add(egui::Label::new(RichText::new(note).size(13.0).color(p.dim)).wrap());
    }
    act
}

/// The share dialog over the window, while it is open: what the listener does in it
/// done here, the sharing and deleting on worker threads. A toast to show, if any.
pub fn ui(ctx: &egui::Context) -> Option<String> {
    let said = SAID.lock().unwrap().take();
    let mut open = OPEN.lock().unwrap();
    let Some(d) = open.as_mut() else { return said };
    let now = crate::now_secs();
    let toast = said;
    // (Copied, said in the dialog: a toast would lie over its buttons.)
    for done in BACK.lock().unwrap().drain(..) {
        if let Some(url) = landed(d, done, now) {
            ctx.copy_text(url);
            d.note = Some(COPIED.to_owned());
        }
    }
    let frame = egui::Frame::new().fill(crate::theme::pal().bg.to_opaque()).stroke(egui::Stroke::new(1.0, crate::theme::pal().border)).corner_radius(14.0).inner_margin(egui::Margin::same(20));
    let mut act = None;
    // (In the smallest window too: its preview as tall as there is room for, see
    // `preview_most`. A scroll around all of it, around the preview's own, would not
    // size itself in a modal: it showed the dialog cut short under its preview.)
    let high = ctx.content_rect().height();
    d.before_most = before_most(high, before_count(d));
    crate::views::opened_by(ctx, egui::Id::unique("web-card-share"));
    let modal = egui::Modal::new(egui::Id::unique("web-card-share")).frame(frame).backdrop_color(Color32::from_black_alpha(140)).show(ctx, |ui| {
        act = body(ui, d, now, crate::net::up(), preview_cap(high, d));
    });
    if modal.should_close() && !matches!(d.at, At::Sending) {
        act = Some(Act::Close);
    }
    match act {
        Some(Act::Name(on)) => {
            d.show_name = on;
            d.at = active(d.kind, d.card(), now).map_or(At::Asking, At::Shared);
        }
        Some(Act::Keep(k)) => d.keep = k,
        Some(Act::Make) => {
            d.at = At::Sending;
            let (kind, card, keep) = (d.kind, d.card().clone(), d.keep);
            crate::pool::spawn(move || {
                let r = share(kind, &card, keep);
                BACK.lock().unwrap().push(Done::Shared(key_of(kind, &card), r));
                crate::remote::repaint();
            });
        }
        Some(Act::Copy) => {
            if let At::Shared(kept) = &d.at {
                ctx.copy_text(kept.link.url.clone());
                d.note = Some(COPIED.to_owned());
            }
        }
        Some(Act::Delete(key)) => {
            d.deleting = Some(key.clone());
            crate::pool::spawn(move || {
                let r = delete(&key);
                BACK.lock().unwrap().push(Done::Deleted(key, r));
                crate::remote::repaint();
            });
        }
        Some(Act::Close) => *open = None,
        None => {}
    }
    if open.as_ref().is_some_and(|d| matches!(d.at, At::Sending) || d.deleting.is_some()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    toast
}

/// What came back from a worker, put in the dialog: the link to copy, when it is this
/// card's new one. (A share of a card the dialog isn't of now is in the links shared
/// before, to copy or delete from there; it never shows as this card's.)
fn landed(d: &mut Dialog, done: Done, now: u64) -> Option<String> {
    let mut copy = None;
    match done {
        Done::Shared(key, r) if r_is_this(d, &key) => match r {
            Ok(kept) => {
                copy = Some(kept.link.url.clone());
                d.at = At::Shared(kept);
            }
            Err(why) => d.at = At::Failed(why),
        },
        Done::Shared(..) => {}
        Done::Deleted(key, r) => {
            d.deleting = None;
            let gone = r.is_ok();
            d.note = Some(match r {
                Ok(()) => "Deleted: that link no longer works.".to_owned(),
                Err(why) => why,
            });
            if gone && r_is_this(d, &key) {
                d.at = At::Asking;
            }
        }
    }
    d.reread(now);
    copy
}

/// Whether `key` is the card the dialog is of now.
fn r_is_this(d: &Dialog, key: &str) -> bool {
    key_of(d.kind, d.card()) == key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats_card::{Personality, Rhythm, Span};

    fn play(uri: &str, name: &str, artist: &str, album: &str) -> Play {
        Play { at: 1_765_000_000, ms: 200_000, uri: uri.into(), name: name.into(), artist: artist.into(), album: album.into(), dur: 200_000, ..Default::default() }
    }

    fn pick(name: &str, by: &str, art: Option<&str>) -> Pick {
        Pick { name: name.into(), by: by.into(), art: art.map(str::to_owned) }
    }

    /// The log behind `card()`: songs from Spotify and YouTube, a record from the
    /// catalogue, and files of the listener's own (one of them untagged: named by its
    /// file and folder).
    fn plays() -> Vec<Play> {
        vec![
            play("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Let's Groove", "Earth, Wind & Fire", "Raise!"),
            play("youtube:Gs069dndIYk", "September", "Earth, Wind & Fire", "The Best Of"),
            play("discogs:9", "A record", "Someone", ""),
            play("local:/home/alex/Music/Chic/Le Freak.flac", "Le Freak", "Chic", "C'est Chic"),
            play("local:/home/alex/Music/Unsorted/track07.mp3", "track07", "Unsorted", "Unsorted"),
            // (A song heard both from a file and from Spotify: by Spotify's link.)
            play("local:/home/alex/Music/Kool/Celebration.mp3", "Celebration", "Kool & The Gang", ""),
            play("spotify:track:3K7Q9PHUWPTaknlbFPThn2", "Celebration", "Kool & The Gang", ""),
        ]
    }

    fn card() -> Card {
        let mut c = Card {
            span: Span::Week,
            today: crate::stats::from_civil(2026, 12, 11),
            artists: vec![pick("Earth, Wind & Fire", "", Some("https://i.scdn.co/image/ewf")), pick("Unsorted", "", None), pick("Chic", "", Some("file:///home/alex/cover.jpg"))],
            songs: vec![pick("Let's Groove", "Earth, Wind & Fire", Some("https://i.scdn.co/image/lg")), pick("track07", "Unsorted", None), pick("Celebration", "Kool & The Gang", None)],
            album: Some(pick("C'est Chic", "Chic", None)),
            hours: Some(12.44),
            plays: Some(318),
            streak: Some(12),
            since: Some(crate::stats::from_civil(2023, 5, 2)),
            list: Some(pick("Alex's secret playlist", "", None)),
            ..Default::default()
        };
        let mut hours = [0u32; 24];
        hours[20] = 30;
        hours[21] = 15;
        c.rich.rhythm = Some(Rhythm { hours, who: Personality::Evening, peak: 20 });
        c.rich.sources = vec![("Spotify", 70), ("Local files", 30)];
        c.rich.dna = vec![("Funk & soul", 60), ("Pop", 40)];
        c.rich.styles = vec!["Disco".into(), "Boogie".into()];
        c.rich.on_repeat = Some((pick("Le Freak", "Chic", None), 9, crate::stats::from_civil(2026, 12, 4)));
        c.rich.milestones = vec!["1,000 plays".into()];
        c
    }

    /// Every word a card's JSON carries, but its links and covers (said apart).
    fn words(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if !s.starts_with("https://") && !crate::link::linkable(s) => out.push(s.clone()),
            Value::Number(n) => out.push(n.to_string()),
            Value::Array(a) => a.iter().for_each(|v| words(v, out)),
            Value::Object(o) => o.iter().filter(|(k, _)| *k != "hours" || !v["who"].is_string()).for_each(|(_, v)| words(v, out)),
            _ => {}
        }
    }

    #[test]
    fn a_stats_cards_link_carries_what_its_card_shows_and_nothing_of_the_pcs_files() {
        let c = stats(&card(), None, &Places::of(&plays())).unwrap();
        assert_eq!(c["title"], "This week");
        assert_eq!(c["since"], "May 2023");
        assert_eq!(c["figures"], json!({"hours": 12, "plays": 318, "streak": 12}));
        assert_eq!(c["rhythm"]["who"], "Evening Listener");
        assert_eq!(c["rhythm"]["hours"][20], 100);
        assert_eq!(c["rhythm"]["hours"][21], 50);
        assert_eq!(c["sources"], json!([["Spotify", 70], ["Local files", 30]]));
        assert_eq!(c["sound"], json!([["Funk & soul", 60], ["Pop", 40]]));
        // Artists and songs known here only from files never go; one also heard from
        // Spotify goes by Spotify's link; a cover only from where songs come from.
        assert_eq!(c["artists"], json!([{"t": "Earth, Wind & Fire", "art": "https://i.scdn.co/image/ewf"}]));
        assert_eq!(c["songs"], json!([{"t": "Let's Groove", "a": "Earth, Wind & Fire", "u": "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "art": "https://i.scdn.co/image/lg"}, {"t": "Celebration", "a": "Kool & The Gang", "u": "spotify:track:3K7Q9PHUWPTaknlbFPThn2"}]));
        assert!(c.get("album").is_none() && c.get("repeat").is_none(), "{c}");
        // Nothing of the files, their folders or the showcased list; no name unless chosen.
        let all = c.to_string();
        for never in ["local:", "/home/", "track07", "Unsorted", "Chic", "Le Freak", "secret", "file:", "name", "1,000"] {
            assert!(!all.contains(never), "{never} in {all}");
        }
        let named = stats(&card(), Some("Alex \u{202e}"), &Places::of(&plays())).unwrap();
        assert_eq!(named["name"], "Alex");
        assert_eq!(title(Kind::Stats, &named), "Alex's week");
    }

    #[test]
    fn a_card_with_too_little_shares_nothing_and_says_no_more_than_it_has() {
        assert!(stats(&Card::default(), Some("Alex"), &Places::default()).is_none());
        // One play: its figures, nothing besides.
        let one = Card { span: Span::Week, today: 20_000, plays: Some(1), hours: Some(0.06), ..Default::default() };
        let c = stats(&one, None, &Places::default()).unwrap();
        assert_eq!(c, json!({"title": "This week", "figures": {"hours": 0.1, "plays": 1}}));
        assert_eq!(said(Kind::Stats, &c), vec!["This week", "0.1 hours \u{b7} 1 play"]);
        // Songs this PC doesn't know at all aren't vouched for: left out.
        let unknown = Card { songs: vec![pick("Mystery", "Nobody", None)], ..one };
        assert!(stats(&unknown, None, &Places::default()).unwrap().get("songs").is_none());
        let year = Card { span: Span::Year, today: crate::stats::from_civil(2026, 3, 1), plays: Some(5), ..Default::default() };
        let c = stats(&year, Some("Alex"), &Places::default()).unwrap();
        assert_eq!((c["title"].as_str(), title(Kind::Stats, &c).as_str()), (Some("2026 in music"), "Alex's 2026 in music"));
        let all = Card { span: Span::AllTime, plays: Some(5), ..Default::default() };
        assert_eq!(title(Kind::Stats, &stats(&all, Some("Alex"), &Places::default()).unwrap()), "Alex's all-time listening");
    }

    #[test]
    fn the_preview_shows_every_word_that_is_sent_and_says_what_else_goes() {
        let mut c = card();
        c.album = Some(pick("Raise!", "Earth, Wind & Fire", Some("https://i.scdn.co/image/raise")));
        c.rich.on_repeat = Some((pick("September", "Earth, Wind & Fire", None), 9, crate::stats::from_civil(2026, 12, 4)));
        for name in [None, Some("Alex")] {
            let v = stats(&c, name, &Places::of(&plays())).unwrap();
            let shown = said(Kind::Stats, &v).join("\n");
            let mut sent = Vec::new();
            words(&v, &mut sent);
            for w in &sent {
                // (A title is shown as the page names it: "Alex's week".)
                let w = if w == "This week" && name.is_some() { "week" } else { w };
                assert!(shown.contains(w), "{w:?} is sent but not shown:\n{shown}");
            }
            assert!(shown.contains("covers") && shown.contains("Play button"), "{shown}");
            assert_eq!(shown.contains("Alex"), name.is_some());
            assert!(shown.contains("On repeat: September \u{b7} Earth, Wind & Fire \u{b7} 9\u{d7} on Dec 4"), "{shown}");
            assert!(shown.contains("Listening rhythm: Evening Listener, peak"), "{shown}");
        }
        // And a card with no covers or links says none go.
        let bare = json!({"title": "This week", "songs": [{"t": "A record"}]});
        let shown = said(Kind::Stats, &bare).join("\n");
        assert!(!shown.contains("covers") && !shown.contains("Play button"), "{shown}");
    }

    /// The relay's side of a card. The relay is kept in a repository of its own, so this is
    /// checked where that is checked out at relay/, and passed over elsewhere.
    fn relays_cards() -> Option<String> {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("relay");
        at.is_dir().then(|| std::fs::read_to_string(at.join("src/cards.js")).unwrap().replace("\r\n", "\n"))
    }

    #[test]
    fn the_preview_and_the_page_name_a_card_alike() {
        // The relay's `heading` says the same title (relay/src/cards.js).
        let Some(js) = relays_cards() else { return };
        assert!(js.contains(r#"`${c.name}'s ${c.title === "All-time" ? "all-time listening" : c.title.replace(/^This /, "")}`"#));
        assert!(js.contains(r#"`${c.by}'s listening party`"#) && js.contains(r#""A listening party""#));
        // Every name a card's words may be, the relay takes: its personalities, places
        // and families (anything else it drops).
        for who in [Personality::NightOwl, Personality::EarlyBird, Personality::Daytime, Personality::Evening, Personality::AllDay] {
            assert!(js.contains(&format!("\"{}\"", who.name())), "{}", who.name());
        }
        for f in crate::dig::FAMILIES {
            assert!(js.contains(&format!("\"{f}\"")), "{f}");
        }
        for place in ["Spotify", "YouTube", "SoundCloud", "Local files", "Catalogue"] {
            assert!(js.contains(&format!("\"{place}\"")), "{place}");
        }
    }

    #[test]
    fn the_pages_look_is_midnight_to_the_last_digit() {
        // relay/src/cards.js `MIDNIGHT`, one block, against theme.rs's own.
        let Some(js) = relays_cards() else { return };
        let block = &js[js.find("export const MIDNIGHT = {").unwrap()..];
        let block = &block[..block.find("};").unwrap()];
        let m = crate::theme::palette_named("Midnight").unwrap();
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        for (key, c) in [("bg", m.bg), ("border", m.border), ("hover", m.hover), ("text", m.text), ("dim", m.dim), ("accent", m.accent), ("accent2", m.accent2)] {
            assert!(block.contains(&format!("{key}: \"{}\",", hex(c))), "{key} is {} in the app:\n{block}", hex(c));
        }
        assert_eq!(block.matches(": \"#").count(), 7, "{block}");
    }

    #[test]
    fn the_pages_covers_come_from_where_the_apps_do() {
        let Some(js) = relays_cards() else { return };
        let line = js.lines().find(|l| l.starts_with("export const COVER_DOMAINS")).unwrap();
        let along = include_str!("along.rs");
        let at = along.find("fn cover_from_known_place").unwrap();
        let app = along[at..].lines().find(|l| l.trim_start().starts_with("[\"scdn.co\"")).unwrap();
        let list = |s: &str| s[s.find('[').unwrap()..=s.find(']').unwrap()].to_owned();
        assert_eq!(list(line), list(app));
    }

    fn recap_of(people: &[(&str, &str)]) -> crate::party_log::Recap {
        use crate::api::Track;
        use crate::party_log::{Play as P, Reacted, Recap, Stretch};
        let t = |uri: &str, name: &str, by: &str| Track { uri: uri.into(), name: name.into(), artists: by.into(), duration_ms: 200_000, art: Some("https://i.ytimg.com/vi/x/hq.jpg".into()), ..Default::default() };
        let start = 1_765_000_000_000u64;
        let plays = vec![
            P { key: "a".into(), track: t("youtube:Gs069dndIYk", "September", "Earth, Wind & Fire"), mix: Some(t("youtube:Gs069dndIYk", "September", "Earth, Wind & Fire")), by: "sam".into(), at: start, heard: 200_000 },
            P { key: "b".into(), track: t("local:/home/sam/Music/Mixtape for Jo.mp3", "Mixtape for Jo", "Sam"), mix: None, by: "sam".into(), at: start + 200_000, heard: 200_000 },
            P { key: "c".into(), track: t("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Let's Groove", "Earth, Wind & Fire"), mix: Some(t("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Let's Groove", "Earth, Wind & Fire")), by: "jo".into(), at: start + 400_000, heard: 200_000 },
        ];
        let stretch = Stretch {
            room: "party-1".into(),
            me: "me".into(),
            host: "Jo".into(),
            host_id: "jo".into(),
            people: people.iter().map(|(i, n)| (i.to_string(), n.to_string())).collect(),
            name: Some("Jo's birthday".into()),
            start,
            last: start + 3 * 3_600_000 + 4 * 60_000,
            plays,
            reactions: vec![Reacted { play: 0, from: "sam".into(), emoji: "fire".into(), n: 7 }],
            reacts_kept: true,
            ..Default::default()
        };
        Recap { stretch, name: Some("Jo's birthday".into()), saved: false }
    }

    #[test]
    fn a_recaps_link_names_nobody_but_its_sharer_and_only_when_they_choose() {
        let r = recap_of(&[("jo", "Jo"), ("me", "Alex"), ("sam", "Sam")]);
        let today = crate::stats::day_of(r.stretch.start / 1000);
        let c = recap(&r, None, today).unwrap();
        let all = c.to_string();
        for never in ["Jo", "Sam", "birthday", "Alex", "Mixtape", "local:", "/home/", "fire"] {
            assert!(!all.contains(never), "{never} in {all}");
        }
        assert_eq!(c["people"], 3);
        assert_eq!(c["plays"], 3);
        assert_eq!(c["minutes"], 184);
        assert_eq!(c["reactions"], 7);
        assert_eq!(c["songs"][0]["t"], "September");
        assert_eq!(c["songs"][0]["u"], "youtube:Gs069dndIYk");
        assert_eq!(c["songs"].as_array().unwrap().len(), 2);
        assert_eq!(c["artists"], json!([["Earth, Wind & Fire", 2]]));
        assert_eq!(title(Kind::Recap, &c), "A listening party");
        let shown = said(Kind::Recap, &c).join("\n");
        assert!(shown.contains("3.1 hours \u{b7} 3 songs \u{b7} 3 listeners \u{b7} 7 reactions") && shown.contains("Nobody else"), "{shown}");
        let mut sent = Vec::new();
        words(&c, &mut sent);
        // (Every word sent is shown; its minutes as the hours they are, said above.)
        for w in sent.iter().filter(|w| w.as_str() != "184") {
            assert!(shown.contains(w.as_str()), "{w:?} is sent but not shown:\n{shown}");
        }
        let named = recap(&r, Some("Alex"), today).unwrap();
        assert_eq!(title(Kind::Recap, &named), "Alex's listening party");
        assert!(!named.to_string().contains("Jo") && !named.to_string().contains("Sam"));
        // Nothing played: nothing to share.
        let mut empty = r.clone();
        empty.stretch.plays.clear();
        assert!(recap(&empty, None, today).is_none());
    }

    /// A party's songs as the party log really keeps them: a file of someone's in the
    /// room is `private:<16 hex>` (`along::shareable`), matched to a song of the web or
    /// not; a song with no address at all is no one's to name. None of them goes, nor
    /// the file's name, nor its artist (a folder, a friend's name).
    #[test]
    fn a_recap_never_names_a_file_of_anyones_as_the_party_keeps_it() {
        use crate::api::Track;
        use crate::party_log::Play as P;
        let t = |uri: &str, name: &str, by: &str| Track { uri: uri.into(), name: name.into(), artists: by.into(), duration_ms: 200_000, ..Default::default() };
        let mut r = recap_of(&[("jo", "Jo"), ("me", "Alex"), ("sam", "Sam")]);
        let start = r.stretch.start;
        r.stretch.plays.extend([
            P { key: "d".into(), track: t("private:0123456789abcdef", "Mixtape for Jo", "Sam"), mix: None, by: "sam".into(), at: start + 600_000, heard: 200_000 },
            P { key: "e".into(), track: t("private:fedcba9876543210", "voice memo 3", "Kim and the Kitchen"), mix: Some(t("youtube:Gs069dndIYk", "September", "Earth, Wind & Fire")), by: "sam".into(), at: start + 800_000, heard: 200_000 },
            P { key: "f".into(), track: t("", "Untitled thing", "Priya"), mix: None, by: "jo".into(), at: start + 1_000_000, heard: 200_000 },
        ]);
        let today = crate::stats::day_of(start / 1000);
        let all = recap(&r, None, today).unwrap().to_string();
        for never in ["Mixtape", "Sam", "voice memo", "Kim", "Kitchen", "private:", "Untitled", "Priya", "0123456789abcdef"] {
            assert!(!all.contains(never), "{never} in {all}");
        }
        // (What may go still does: September, from the web.)
        assert!(all.contains("September"), "{all}");
    }

    /// A card's song, album or artist goes only by its own exact name: never because a
    /// file's name is like one heard from the web (`lyrics::norm` takes "September
    /// (Private Demo for Sarah)" for "September", and a name of brackets alone for any
    /// other name of nothing but symbols).
    #[test]
    fn a_files_name_like_a_streamed_ones_is_still_the_files() {
        let plays = vec![
            play("youtube:Gs069dndIYk", "September", "Earth, Wind & Fire", "The Best Of"),
            play("local:/home/alex/Music/demos/sept.mp3", "September (Private Demo for Sarah)", "Earth, Wind & Fire", "The Best Of [Home Vinyl Rip]"),
            play("spotify:track:0DiWol3AO6WpXZgp0goxAV", "One More Time", "Daft Punk", "Discovery"),
            play("local:/home/alex/Music/rips/omt.flac", "One More Time", "Daft Punk", "Discovery [Home Vinyl Rip]"),
            play("youtube:abcdefghijk", "!!!", "!!!", ""),
            play("local:/home/alex/Voice/memo01.m4a", "(voice_memo_01)", "(me)", ""),
        ];
        let mut c = card();
        c.artists = vec![pick("(me)", "", None), pick("Earth, Wind & Fire", "", None)];
        c.songs = vec![pick("September (Private Demo for Sarah)", "Earth, Wind & Fire", None), pick("(voice_memo_01)", "(me)", None), pick("September", "Earth, Wind & Fire", None)];
        c.album = Some(pick("Discovery [Home Vinyl Rip]", "Daft Punk", None));
        c.rich.on_repeat = Some((pick("(voice_memo_01)", "(me)", None), 9, crate::stats::from_civil(2026, 12, 4)));
        let v = stats(&c, None, &Places::of(&plays)).unwrap();
        let all = v.to_string();
        for never in ["Private Demo", "Sarah", "Home Vinyl", "voice_memo", "(me)"] {
            assert!(!all.contains(never), "{never} in {all}");
        }
        assert_eq!(v["songs"], json!([{"t": "September", "a": "Earth, Wind & Fire", "u": "youtube:Gs069dndIYk"}]), "{all}");
        assert_eq!(v["artists"], json!([{"t": "Earth, Wind & Fire"}]), "{all}");
    }

    /// A party log's `private:` song in one's own listening log (heard in a party) is
    /// a file of someone's too.
    #[test]
    fn a_private_song_in_ones_own_log_never_goes() {
        let plays = vec![play("private:0123456789abcdef", "Mixtape for Jo", "Sam", "Sam's tapes"), play("", "No address", "Nobody", "")];
        let mut c = card();
        c.artists = vec![pick("Sam", "", None), pick("Nobody", "", None)];
        c.songs = vec![pick("Mixtape for Jo", "Sam", None), pick("No address", "Nobody", None)];
        c.album = Some(pick("Sam's tapes", "Sam", None));
        c.rich.on_repeat = None;
        let all = stats(&c, None, &Places::of(&plays)).map(|v| v.to_string()).unwrap_or_default();
        for never in ["Mixtape", "Sam", "Nobody", "No address"] {
            assert!(!all.contains(never), "{never} in {all}");
        }
    }

    /// A stand-in for noobify.xyz on this PC answering one request: what was asked
    /// comes back through the channel.
    fn answering(status: u16, kind: &'static str, body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://127.0.0.1:{}", server.local_addr().unwrap().port());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = server.accept() else { return };
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            loop {
                if let Some(head) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                    let text = String::from_utf8_lossy(&got[..head]).to_ascii_lowercase();
                    let more = text.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
                    if got.len() >= head + 4 + more {
                        break;
                    }
                }
                match stream.read(&mut buf) {
                    Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                    _ => return,
                }
            }
            let _ = tx.send(String::from_utf8_lossy(&got).into_owned());
            let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        });
        (site, rx)
    }

    const JSON: &str = "application/json; charset=utf-8";
    const TOKEN: &str = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcde";

    #[test]
    fn a_card_goes_as_its_preview_and_comes_back_a_link_made_here() {
        let v = stats(&card(), None, &Places::of(&plays())).unwrap();
        let (site, asked) = answering(201, JSON, r#"{"id":"AbCdEfGh_-12","url":"https://evil.example/x","expires_at":99999999999,"delete_token":"AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcde"}"#);
        let kept = share_at(&site, Kind::Stats, &v, Keep::Day).unwrap();
        assert_eq!(kept.link.url, format!("{site}/c/AbCdEfGh_-12"));
        assert_eq!(kept.link.delete_token, TOKEN);
        assert!(kept.link.expires_at <= crate::now_secs() + 86_400);
        let request = asked.recv().unwrap();
        assert!(request.starts_with("POST /api/cards "), "{request}");
        let body: Value = serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        // What went is the card the preview showed, its kind and its time: nothing else.
        assert_eq!(body, json!({"kind": "stats", "ttl": 86_400, "card": v}));
        // Shared again unchanged: the same link, nothing sent.
        assert_eq!(share_at("http://127.0.0.1:9", Kind::Stats, &v, Keep::Day).unwrap(), kept);
        assert_eq!(links(Kind::Stats, crate::now_secs()).len(), 1);
        // Deleted with its token, and forgotten here.
        let (site, asked) = answering(204, JSON, "");
        delete_at(&site, &key_of(Kind::Stats, &v)).unwrap();
        let request = asked.recv().unwrap();
        assert!(request.starts_with("DELETE /api/cards/AbCdEfGh_-12 ") && request.to_ascii_lowercase().contains(&format!("x-noobify-delete: {}", TOKEN.to_ascii_lowercase())), "{request}");
        assert!(links(Kind::Stats, crate::now_secs()).is_empty());
    }

    #[test]
    fn a_relay_from_before_cards_is_said_kindly_and_nothing_is_kept() {
        let v = json!({"title": "This week", "figures": {"plays": 3}});
        // The relay's own "not found" for an address it doesn't know (text, not JSON),
        // and the site's page.
        for (status, kind, body) in [(404, "text/plain", "noobify listen-along relay\n"), (404, "text/html", "<!doctype html>"), (405, "text/plain", "")] {
            let (site, _) = answering(status, kind, body);
            assert_eq!(share_at(&site, Kind::Stats, &v, Keep::Week).unwrap_err(), NOT_YET);
        }
        let said = |status, kind, body| share_at(&answering(status, kind, body).0, Kind::Stats, &v, Keep::Week).unwrap_err();
        assert!(said(429, JSON, "{}").starts_with("Too many links"));
        assert!(said(413, JSON, "{}").contains("too big"));
        assert!(said(503, JSON, r#"{"error":"cards aren't kept here"}"#).contains("(error 503)"));
        assert!(said(200, "text/html", "<html>Sign in</html>").contains("answered in its place"));
        for body in ["{}", r#"{"id":"../../x","delete_token":"AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcde"}"#, r#"{"id":"AbCdEfGh_-12","delete_token":"short"}"#] {
            assert!(said(201, JSON, body).contains("can't read"), "{body}");
        }
        assert!(links(Kind::Stats, crate::now_secs()).is_empty());
    }

    #[test]
    fn offline_nothing_is_sent() {
        crate::net::offline_here();
        let v = json!({"title": "This week", "figures": {"plays": 3}});
        let e = share_at("https://noobify.xyz", Kind::Stats, &v, Keep::Week).unwrap_err();
        assert!(e.contains("offline"), "{e}");
    }

    fn dialog(at: At) -> Dialog {
        let plain = stats(&card(), None, &Places::of(&plays())).unwrap();
        let named = stats(&card(), Some("Alex"), &Places::of(&plays())).unwrap();
        Dialog { kind: Kind::Stats, plain, named: Some(("Alex".into(), named)), show_name: false, keep: Keep::Week, at, deleting: None, note: None, before: Vec::new(), before_most: BEFORE_MOST }
    }

    fn kept_at(id: &str, title: &str, days: u64) -> Kept {
        Kept { link: crate::share::Link { id: id.into(), url: format!("https://noobify.xyz/c/{id}"), expires_at: crate::now_secs() + days * 86_400, delete_token: TOKEN.into() }, title: title.into() }
    }

    /// In the smallest window noobify has (860 x 540), the dialog fits whole, every
    /// state of it: its preview shorter, its words as whole and as large.
    #[test]
    fn the_dialog_fits_the_smallest_window() {
        let high = crate::scale::FULL_MIN.y;
        let link = crate::share::Link { id: "AbCdEfGh_-12".into(), url: "https://noobify.xyz/c/AbCdEfGh_-12".into(), expires_at: crate::now_secs() + 604_800 + 600, delete_token: TOKEN.into() };
        for (what, at) in [("asking", At::Asking), ("sending", At::Sending), ("failed", At::Failed(NOT_YET.into())), ("shared", At::Shared(Kept { link, title: "This week".into() }))] {
            let mut d = dialog(at);
            // (Made, and its link copied: said under it.)
            if what == "shared" {
                d.note = Some(COPIED.into());
            }
            let shapes = crate::stats_card::probe::shapes(vec2(crate::scale::FULL_MIN.x, 2000.0), |ui| {
                body(ui, &d, crate::now_secs(), true, preview_most(high));
            });
            let bottom = crate::stats_card::probe::bounds(&shapes).iter().map(|r| r.max.y).fold(0.0, f32::max);
            assert!(bottom <= high - WINDOW_ROOM, "{what}: {bottom} tall, in {high}");
            let texts = crate::stats_card::probe::texts(&shapes);
            let all: String = texts.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
            for words in ["public, unlisted", "Delete link", "7 days"] {
                assert!(all.contains(words), "{what}: no {words:?} in {all}");
            }
            for t in &texts {
                assert!(t.tall >= SMALL, "{what}: {:?} is too small ({})", t.text, t.tall);
            }
        }
        assert_eq!(preview_most(720.0 + 400.0), PREVIEW_MOST);
    }

    /// A preview that holds more than is in sight says so at rest, not only under the
    /// pointer: its bar is drawn, and "Scroll to see all N lines" is under it. One that
    /// shows all of it says neither.
    #[test]
    fn a_preview_with_more_than_in_sight_says_so() {
        let d = dialog(At::Asking);
        let lines = said(d.kind, d.card()).len();
        for (most, more) in [(preview_most(crate::scale::FULL_MIN.y), true), (PREVIEW_MOST, true), (f32::INFINITY, false)] {
            let shapes = crate::stats_card::probe::shapes(vec2(WIDE + 60.0, 2000.0), |ui| {
                body(ui, &d, crate::now_secs(), true, most);
            });
            let texts = crate::stats_card::probe::texts(&shapes);
            let cue = texts.iter().find(|t| t.text.starts_with("Scroll to see all"));
            assert_eq!(cue.is_some(), more, "at {most}: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
            if let Some(cue) = cue {
                assert_eq!(cue.text, format!("Scroll to see all {lines} lines \u{2193}"));
                assert!(cue.whole && cue.tall >= SMALL);
                // (Its bar: a thin upright handle, drawn at rest, at the preview's right.)
                let bar = crate::stats_card::probe::leaves(&shapes).into_iter().any(|(s, _)| matches!(s, egui::Shape::Rect(r) if r.rect.width() <= 12.0 && r.rect.height() >= 20.0 && r.rect.height() < most && r.rect.left() > WIDE - 40.0));
                assert!(bar, "at {most}: no scroll bar drawn at rest");
            }
        }
    }

    /// With links shared before, several of them, the dialog still fits the smallest
    /// window: its preview shorter, every link's row there to delete.
    #[test]
    fn the_dialog_fits_the_smallest_window_with_links_shared_before() {
        let high = crate::scale::FULL_MIN.y;
        for n in [1, 3, 6] {
            let mut d = dialog(At::Asking);
            d.before = (1..=n).map(|i| (format!("stats:{i:016x}"), kept_at(&format!("Before{i:07}"), &format!("Card {i}"), i as u64 + 1))).collect();
            d.before_most = before_most(high, n);
            let shapes = crate::stats_card::probe::shapes(vec2(crate::scale::FULL_MIN.x, 2000.0), |ui| {
                body(ui, &d, crate::now_secs(), true, preview_cap(high, &d));
            });
            let bottom = crate::stats_card::probe::bounds(&shapes).iter().map(|r| r.max.y).fold(0.0, f32::max);
            assert!(bottom <= high - WINDOW_ROOM, "{n} shared before: {bottom} tall, in {high}");
            let texts = crate::stats_card::probe::texts(&shapes);
            assert!(texts.iter().any(|t| t.text.starts_with(&format!("Shared before, still working ({n})"))));
            assert!(texts.iter().any(|t| t.text.starts_with("Scroll to see all")), "its preview, cut, says so");
        }
    }

    /// A share that comes back for another card than the dialog is of now lands in no
    /// one's place: the dialog stays as it is, and the link is among those shared before.
    /// Its own does land, and is copied.
    #[test]
    fn a_share_lands_only_in_its_own_cards_dialog() {
        let now = crate::now_secs();
        let mut d = dialog(At::Sending);
        let other = key_of(Kind::Stats, &json!({"title": "Another card"}));
        assert_eq!(landed(&mut d, Done::Shared(other, Ok(kept_at("OtherCard_12", "This month", 7))), now), None);
        assert!(matches!(d.at, At::Sending), "another card's link shown as this one's");
        let mine = key_of(d.kind, d.card());
        assert_eq!(landed(&mut d, Done::Shared(mine.clone(), Ok(kept_at("ThisCard_123", "This week", 7))), now).as_deref(), Some("https://noobify.xyz/c/ThisCard_123"));
        assert!(matches!(&d.at, At::Shared(k) if k.link.id == "ThisCard_123"));
        let mut failed = dialog(At::Sending);
        landed(&mut failed, Done::Shared(mine, Err("no".into())), now);
        assert!(matches!(failed.at, At::Failed(_)));
    }

    /// While the link is being made, Cancel does nothing: pressing it leaves the dialog
    /// open, to show the link to copy or delete when it comes.
    #[test]
    fn cancel_does_nothing_while_the_link_is_made() {
        for (at, closes) in [(At::Sending, false), (At::Asking, true)] {
            let d = dialog(at);
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            let mut cancel = None;
            let mut acted = Vec::new();
            for frame in 0..8 {
                let events = match (frame, cancel) {
                    (4, Some(at)) => vec![egui::Event::PointerMoved(at)],
                    (5, Some(at)) => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }],
                    (6, Some(at)) => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }],
                    _ => vec![],
                };
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(WIDE + 60.0, 1200.0))), time: Some(frame as f64 * 0.1), events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    if let Some(a) = body(ui, &d, crate::now_secs(), true, PREVIEW_MOST) {
                        acted.push(a);
                    }
                });
                out.textures_delta.clear();
                if cancel.is_none() {
                    cancel = crate::stats_card::probe::texts(&out.shapes).iter().find(|t| t.text == "Cancel").map(|t| t.rect.center());
                }
            }
            assert!(cancel.is_some(), "no Cancel");
            assert_eq!(acted.contains(&Act::Close), closes, "{acted:?}");
        }
    }

    /// Every link shared before that still works can be deleted from the dialog: all
    /// five here, not the first three; drawn from what the dialog read, not the disk.
    #[test]
    fn every_link_shared_before_can_be_deleted() {
        let mut d = dialog(At::Asking);
        d.before = (1..=5).map(|i| (format!("stats:{i:016x}"), kept_at(&format!("Before{i:07}"), &format!("Card {i}"), i))).collect();
        let shapes = crate::stats_card::probe::shapes(vec2(WIDE + 60.0, 3000.0), |ui| {
            egui::ScrollArea::vertical().max_height(f32::INFINITY).show(ui, |ui| {
                ui.style_mut().spacing.scroll.floating = false;
                body(ui, &d, crate::now_secs(), true, f32::INFINITY);
            });
        });
        let texts = crate::stats_card::probe::texts(&shapes);
        let all: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
        assert!(all.iter().any(|t| t.starts_with("Shared before, still working (5)")), "{all:?}");
        // (The list scrolls past a few: the first rows drawn, the count said whole.)
        assert!(all.iter().any(|t| t.starts_with("Card 1 ")), "{all:?}");
    }

    #[test]
    fn the_dialog_says_what_the_link_is_and_is_whole_and_readable() {
        let link = crate::share::Link { id: "AbCdEfGh_-12".into(), url: "https://noobify.xyz/c/AbCdEfGh_-12".into(), expires_at: crate::now_secs() + 604_800 + 600, delete_token: TOKEN.into() };
        for (what, at, online) in [("asking", At::Asking, true), ("offline", At::Asking, false), ("failed", At::Failed(NOT_YET.into()), true), ("shared", At::Shared(Kept { link, title: "This week".into() }), true)] {
            let d = dialog(at);
            let shapes = crate::stats_card::probe::shapes(vec2(WIDE + 60.0, 900.0), |ui| {
                body(ui, &d, crate::now_secs(), online, f32::INFINITY);
            });
            let texts = crate::stats_card::probe::texts(&shapes);
            let all: String = texts.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ");
            for words in ["public, unlisted", "Delete link", "never who shared it", "This week", "Top artists: Earth, Wind & Fire"] {
                assert!(all.contains(words), "{what}: no {words:?} in {all}");
            }
            assert!(all.contains("7 days"), "{what}: {all}");
            assert!(!all.contains("Le Freak") && !all.contains("/home/"), "{what}: {all}");
            for t in &texts {
                assert!(t.whole, "{what}: {:?} is cut", t.text);
                assert!(t.tall >= SMALL, "{what}: {:?} is too small ({})", t.text, t.tall);
            }
            assert!(crate::stats_card::probe::overlaps(&texts).is_empty(), "{what}: {:#?}", crate::stats_card::probe::overlaps(&texts));
            // At its real height, with its preview scrolling, it fits a window 720 high
            // (its frame's margins and the window's edges besides).
            let shapes = crate::stats_card::probe::shapes(vec2(WIDE + 60.0, 2000.0), |ui| {
                body(ui, &d, crate::now_secs(), online, PREVIEW_MOST);
            });
            let bottom = crate::stats_card::probe::bounds(&shapes).iter().map(|r| r.max.y).fold(0.0, f32::max);
            assert!(bottom <= 720.0 - 2.0 * 20.0 - 60.0, "{what}: {bottom} tall");
            match what {
                "shared" => assert!(all.contains("https://noobify.xyz/c/AbCdEfGh_-12") && all.contains("Copy link") && all.contains("days left")),
                "failed" => assert!(all.contains("isn't open on noobify's side yet")),
                _ => assert!(all.contains("Make link") && all.contains("Show my name (Alex)") && all.contains("24 hours") && all.contains("30 days")),
            }
        }
    }
}
