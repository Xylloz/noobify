//! One artist's accounts as pages see them: what is known of every account whose page
//! was opened (or that was found as one opened: the catalogue's artist of the name a
//! Spotify page has, say), kept in kin.json; what MusicBrainz said of their links; and
//! the listener's own "Not the same artist", kept in splits.json. From these `kin`
//! says which are one artist (`group`), and the page of any of them is that artist's,
//! put together (see `assemble` in main.rs).
//!
//! Nothing here asks anything of anyone: the songs come with the pages, as they were
//! fetched for them, and MusicBrainz's answers are handed in (`heard`). The group of an
//! account is worked out among those it could be one with (`around`): the accounts with
//! its name, and those MusicBrainz links it to, and theirs in turn.
//!
//! Follows stay as they were made (library.json is never rewritten here): an artist is
//! followed when any of their accounts is (`followed`), stopping follows each one
//! (`followed_of`), the library lists one row for each artist (`one_row_each`), and a
//! split brings both back as they were.

use crate::api::{Card, Track};
use crate::kin::{self, Account, Evidence, Kind, Platform, Splits};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// How long MusicBrainz's word that it knows an account is kept, in seconds.
const MB_FOUND: u64 = 90 * 86_400;
/// How long its word that it doesn't is kept: it is filled in by people, all the time.
const MB_NOT_FOUND: u64 = 7 * 86_400;
/// How long the songs of an account found (not opened) are taken as known.
const SONGS_KEPT: u64 = 7 * 86_400;
/// The most accounts weighed together for one page: a name thousands share (a common
/// word) isn't weighed against every one of them.
const AROUND: usize = 48;

/// A song as kept for telling accounts apart.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Song {
    /// Its title, boiled down (`lyrics::norm`).
    pub title: String,
    pub ms: u32,
    /// Its lead artist, boiled down.
    pub lead: String,
    /// Whether it is the account's own: its lead artist is the account.
    pub own: bool,
    /// Whether it has one main artist only.
    pub solo: bool,
}

/// What is known of one account.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Seen {
    pub account: Account,
    /// Its id as cards have it (a Spotify artist's without "spotify:artist:").
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub art: Option<String>,
    #[serde(default)]
    pub songs: Vec<Song>,
    /// When its songs were taken, in unix seconds.
    #[serde(default)]
    pub at: u64,
}

/// What MusicBrainz said of one account's link: the artists whose links include it,
/// each with the accounts (by kin id) among its links.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Said {
    pub at: u64,
    pub artists: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Book {
    /// Every account known, by kin id.
    pub seen: BTreeMap<String, Seen>,
    /// MusicBrainz's answers, by the kin id of the account asked about.
    pub mb: BTreeMap<String, Said>,
}

/// One account of a page's artist, as the page shows it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Member {
    /// Its kin id.
    pub id: String,
    /// Its id as cards have it: what it is followed by, and opened by.
    pub page: String,
    pub name: String,
    pub art: Option<String>,
    /// Where it comes in the header (see `rank`).
    pub rank: u8,
    /// Why it is with the rest, as said (empty for the page's own account).
    pub why: String,
}

impl Member {
    /// What it is, in a word or two.
    pub fn what(&self) -> &'static str {
        match self.rank {
            0 => "Spotify",
            1 => "Deezer",
            2 => "Discogs",
            3 => "Official YouTube channel",
            4 => "YouTube Topic channel",
            5 => "YouTube channel",
            _ => "SoundCloud",
        }
    }

    /// An artist's entry on a service that files releases by artist.
    pub fn profile(&self) -> bool {
        self.rank <= 2
    }
}

/// Where an account comes in a page's header: Spotify first, then the catalogue, an
/// official channel, a Topic channel, any other channel, a SoundCloud profile.
pub fn rank(platform: Platform, kind: Kind) -> u8 {
    match (platform, kind) {
        (Platform::Spotify, _) => 0,
        (Platform::Catalogue, _) => 1,
        (Platform::Discogs, _) => 2,
        (Platform::YouTube, Kind::Official) => 3,
        (Platform::YouTube, Kind::Topic) => 4,
        (Platform::YouTube, _) => 5,
        (Platform::SoundCloud, _) => 6,
    }
}

/// An account's kin id, from its id as cards have it.
pub fn kin_id(page: &str) -> String {
    if crate::catalog::is_found(page) || page.starts_with("https://") || page.starts_with("spotify:") { page.to_owned() } else { format!("spotify:artist:{page}") }
}

/// An account's id as cards have it, from its kin id.
pub fn page_id(kin: &str) -> String {
    kin.strip_prefix("spotify:artist:").unwrap_or(kin).to_owned()
}

/// The link MusicBrainz files an account under, when it files such links.
pub fn resource(kin: &str) -> Option<String> {
    if let Some(id) = kin.strip_prefix("spotify:artist:") {
        Some(format!("https://open.spotify.com/artist/{id}"))
    } else if let Some(id) = kin.strip_prefix("deezer:") {
        Some(format!("https://www.deezer.com/artist/{id}"))
    } else if kin.starts_with("https://www.youtube.com/channel/UC") || kin.starts_with("https://soundcloud.com/") {
        Some(kin.to_owned())
    } else {
        None
    }
}

/// The account a link of MusicBrainz's is, by kin id, when it is one of those pages are
/// made of.
pub fn kin_of_link(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let path = url.split_once("://").map_or(url, |(_, p)| p);
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let (host, rest) = path.split_once('/')?;
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    match host {
        "open.spotify.com" => {
            let at = parts.iter().position(|p| *p == "artist")?;
            parts.get(at + 1).filter(|id| id.len() == 22).map(|id| format!("spotify:artist:{id}"))
        }
        "deezer.com" => {
            let at = parts.iter().position(|p| *p == "artist")?;
            parts.get(at + 1).filter(|id| id.chars().all(|c| c.is_ascii_digit())).map(|id| format!("deezer:{id}"))
        }
        "youtube.com" => match parts.as_slice() {
            ["channel", id] if crate::youtube::is_channel_id(id) => Some(format!("https://www.youtube.com/channel/{id}")),
            _ => None,
        },
        "soundcloud.com" => match parts.as_slice() {
            [name] => Some(format!("https://soundcloud.com/{}", name.to_lowercase())),
            _ => None,
        },
        _ => None,
    }
}

/// A name boiled down to tell who might be whom (never who is: see `kin`).
fn fold(name: &str) -> String {
    crate::lyrics::norm(name.trim().trim_end_matches(" - Topic"))
}

/// Whether a credit names more than one main artist.
fn several(credit: &str) -> bool {
    let c = format!(" {} ", credit.to_lowercase());
    [",", " & ", " x ", " feat", " ft.", " ft ", " with ", " and ", " + ", " / "].iter().any(|w| c.contains(w))
}

/// A song of the account called `name`, as kept.
pub fn song(t: &Track, name: &str) -> Song {
    let me = fold(name);
    let (credit, title, _) = crate::lyrics::wanted(t);
    let whole = crate::lyrics::norm(&credit);
    let first = crate::lyrics::norm(credit.split([',', '&']).next().unwrap_or_default());
    // (A duo is one artist: "Simon & Garfunkel" on their own page is theirs alone.)
    let is_me = crate::catalog::same_artist(&whole, &me);
    let lead = if is_me { whole } else { first };
    let own = is_me || crate::catalog::same_artist(&lead, &me);
    let lower = title.to_lowercase();
    let featured = ["feat.", "ft.", "(with ", "featuring", "[with "].iter().any(|w| lower.contains(w));
    let solo = t.credits.len() <= 1 && (is_me || !several(&credit)) && !featured;
    Song { title: crate::lyrics::norm(&title), ms: t.duration_ms, lead, own, solo }
}

/// What a page tells of its account: who it is and its songs. `page` is its id as cards
/// have it; a channel's kind is told by its name (YouTube's Topic channels are
/// "Name - Topic").
pub fn seen(page: &str, name: &str, art: Option<String>, tracks: &[Track], now: u64) -> Seen {
    let id = kin_id(page);
    let (platform, kind) = if crate::catalog::is_found(&id) {
        (Platform::Catalogue, Kind::Profile)
    } else if id.starts_with("spotify:") {
        (Platform::Spotify, Kind::Profile)
    } else if crate::youtube::is_sound_link(&id) {
        (Platform::SoundCloud, Kind::Channel)
    } else if name.trim_end().ends_with(" - Topic") {
        (Platform::YouTube, Kind::Topic)
    } else {
        (Platform::YouTube, Kind::Channel)
    };
    let songs: Vec<Song> = tracks.iter().map(|t| song(t, name)).filter(|s| !s.title.is_empty()).collect();
    let mut leads: Vec<(String, u32)> = Vec::new();
    if kind == Kind::Channel {
        for s in &songs {
            match leads.iter_mut().find(|l| l.0 == s.lead) {
                Some(l) => l.1 += 1,
                None if !s.lead.is_empty() => leads.push((s.lead.clone(), 1)),
                None => {}
            }
        }
    }
    let account = Account { id, platform, kind, name: name.to_owned(), seen: songs.len() as u32, leads };
    Seen { account, page: page.to_owned(), art, songs, at: now }
}

impl Book {
    /// Keeps what a page told of an account (its picture kept when this one has none).
    pub fn note(&mut self, mut seen: Seen) {
        if let Some(old) = self.seen.get(&seen.account.id) {
            seen.art = seen.art.or(old.art.clone());
            // (A page that came without songs, as one cut short does, tells no fewer.)
            if seen.songs.is_empty() {
                (seen.songs, seen.account.seen, seen.account.leads, seen.at) = (old.songs.clone(), old.account.seen, old.account.leads.clone(), old.at);
            }
        }
        self.seen.insert(seen.account.id.clone(), seen);
    }

    /// Whether an account's songs are known, and lately.
    pub fn knows(&self, id: &str, now: u64) -> bool {
        self.seen.get(id).is_some_and(|s| !s.songs.is_empty() && now < s.at + SONGS_KEPT)
    }

    /// Keeps what MusicBrainz said of the account `id`: (artist, its links) for each
    /// artist whose links include it.
    pub fn heard(&mut self, id: &str, artists: Vec<(String, Vec<String>)>, now: u64) {
        let artists = artists.into_iter().map(|(mbid, links)| (mbid, links.iter().filter_map(|l| kin_of_link(l)).chain([id.to_owned()]).collect::<std::collections::BTreeSet<_>>().into_iter().collect())).collect();
        self.mb.insert(id.to_owned(), Said { at: now, artists });
    }

    /// Whether MusicBrainz's word on the account `id` is kept, and still good.
    pub fn asked(&self, id: &str, now: u64) -> bool {
        self.mb.get(id).is_some_and(|s| now < s.at + if s.artists.is_empty() { MB_NOT_FOUND } else { MB_FOUND })
    }

    /// The accounts MusicBrainz links to `id`, in any answer kept.
    fn linked(&self, id: &str) -> Vec<&str> {
        let mut out = Vec::new();
        for said in self.mb.values() {
            for (_, on) in &said.artists {
                if on.iter().any(|a| a == id) {
                    out.extend(on.iter().map(String::as_str).filter(|a| *a != id));
                }
            }
        }
        out
    }

    /// The accounts `id` could be one artist with: called the same, or linked by
    /// MusicBrainz, and theirs in turn; `id` first.
    fn around(&self, id: &str) -> Vec<&Seen> {
        let Some(me) = self.seen.get(id) else { return Vec::new() };
        let mut out = vec![me];
        let mut i = 0;
        while i < out.len() && out.len() < AROUND {
            let at = out[i];
            let name = fold(&at.account.name);
            let mut more: Vec<&Seen> = self.linked(&at.account.id).into_iter().filter_map(|l| self.seen.get(l)).collect();
            if name.len() >= 2 {
                more.extend(self.seen.values().filter(|s| crate::catalog::same_artist(&fold(&s.account.name), &name)));
            }
            for s in more {
                if out.len() < AROUND && !out.iter().any(|o| o.account.id == s.account.id) {
                    out.push(s);
                }
            }
            i += 1;
        }
        out
    }

    /// What is known about these accounts, as `kin` takes it.
    fn evidence(&self, accounts: &[&Seen]) -> Vec<Evidence> {
        let mut out = Vec::new();
        for (i, a) in accounts.iter().enumerate() {
            for b in &accounts[i + 1..] {
                let (x, y) = (&a.account.id, &b.account.id);
                if crate::catalog::same_artist(&fold(&a.account.name), &fold(&b.account.name)) {
                    out.push(Evidence::Name { a: x.clone(), b: y.clone() });
                }
                let mut titles: Vec<&str> = Vec::new();
                for s in a.songs.iter().filter(|s| s.own) {
                    let close = |o: &&Song| o.own && o.title == s.title && (s.ms == 0 || o.ms == 0 || s.ms.abs_diff(o.ms) < 5_000);
                    if let Some(o) = b.songs.iter().find(close).filter(|_| !titles.contains(&s.title.as_str())) {
                        titles.push(&s.title);
                        out.push(Evidence::Shared { a: x.clone(), b: y.clone(), isrc: None, title: s.title.clone(), solo: s.solo && o.solo });
                    }
                }
            }
        }
        for said in self.mb.values() {
            for (mbid, on) in &said.artists {
                out.push(Evidence::MusicBrainz { mbid: mbid.clone(), accounts: on.clone() });
            }
        }
        out
    }

    /// What `kin` makes of the accounts around `id`.
    fn matched(&self, id: &str, splits: &Splits) -> (Vec<&Seen>, kin::Matched) {
        let around = self.around(id);
        let accounts: Vec<Account> = around.iter().map(|s| s.account.clone()).collect();
        let m = kin::matched(&accounts, &self.evidence(&around), splits);
        (around, m)
    }

    /// The artist the account `id` is one of: its accounts, in the header's order (see
    /// `rank`), each with why it is with the rest. Only `id` itself when nothing else is
    /// known to be them; empty when `id` isn't known at all.
    pub fn group(&self, id: &str, splits: &Splits) -> Vec<Member> {
        let (around, m) = self.matched(id, splits);
        let Some(g) = m.group_of(id) else { return Vec::new() };
        let mut out: Vec<Member> = g
            .accounts
            .iter()
            .filter_map(|a| around.iter().find(|s| s.account.id == *a))
            .map(|s| {
                let why = g.links.iter().find(|l| (l.a == s.account.id || l.b == s.account.id) && s.account.id != id).map(|l| l.why.said()).unwrap_or_default();
                Member { id: s.account.id.clone(), page: s.page.clone(), name: s.account.name.trim_end_matches(" - Topic").to_owned(), art: s.art.clone(), rank: rank(s.account.platform, s.account.kind), why }
            })
            .collect();
        // (Accounts of one rank in id order: which comes first is the artist's key, see
        // `key`, and it must be the same whichever of their accounts is asked about.)
        out.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.id.cmp(&b.id)));
        out
    }

    /// Whether what is known of `id` leaves it unclear who it is: an account it might be
    /// one artist with that was left apart from it only for want of evidence, while
    /// MusicBrainz hasn't been asked about it lately.
    pub fn unclear(&self, id: &str, splits: &Splits, now: u64) -> bool {
        if self.asked(id, now) || resource(id).is_none() {
            return false;
        }
        let (_, m) = self.matched(id, splits);
        m.left.iter().any(|l| (l.a == id || l.b == id) && matches!(l.why, kin::WhyNot::OnlyAlike | kin::WhyNot::NotEnough | kin::WhyNot::Unclear))
    }

    /// The accounts of the artist each card is, as a key: the same for every card of
    /// one artist.
    fn key(&self, page: &str, splits: &Splits) -> String {
        let id = kin_id(page);
        self.group(&id, splits).first().map(|m| m.id.clone()).unwrap_or(id)
    }
}

/// Whether an artist is followed: any of their accounts (by id as cards have it, see
/// `Member::page`) is among those followed.
pub fn followed(pages: &[String], follows: &[Card]) -> bool {
    follows.iter().any(|f| pages.contains(&f.id))
}

/// The follows of an artist's accounts: what stopping following them stops.
pub fn followed_of(pages: &[String], follows: &[Card]) -> Vec<Card> {
    follows.iter().filter(|f| pages.contains(&f.id)).cloned().collect()
}

/// The library's artists, one row for each artist: the first of each one's accounts
/// followed, in the order given. `key` says whose an account is.
pub fn one_row_each(cards: &[Card], key: impl Fn(&str) -> String) -> Vec<Card> {
    let mut keys: Vec<String> = Vec::new();
    cards
        .iter()
        .filter(|c| {
            let k = key(&c.id);
            !keys.contains(&k) && {
                keys.push(k);
                true
            }
        })
        .cloned()
        .collect()
}

// What is kept, and where.

fn book_file() -> std::path::PathBuf {
    crate::config::dir().join("kin.json")
}

fn splits_file() -> std::path::PathBuf {
    crate::config::dir().join("splits.json")
}

static BOOK: crate::store::Store<Book> = crate::store::Store::new(book_file, "what is known of artists' accounts");
static SPLITS: crate::store::Store<Splits> = crate::store::Store::new(splits_file, "the artists said not to be the same");
/// Changed each time either is: what the library's rows (`rows`) are worked out again for.
static CHANGED: AtomicU64 = AtomicU64::new(0);

fn changed() {
    CHANGED.fetch_add(1, Ordering::Relaxed);
}

/// Keeps what a page told of an account.
pub fn note(seen: Seen) {
    BOOK.edit(|b| b.note(seen));
    changed();
}

/// Whether an account's songs are known, and lately.
pub fn knows(id: &str) -> bool {
    BOOK.read(|b| b.knows(id, crate::now_secs()))
}

/// Keeps what MusicBrainz said of an account.
pub fn heard(id: &str, artists: Vec<(String, Vec<String>)>) {
    BOOK.edit(|b| b.heard(id, artists, crate::now_secs()));
    changed();
}

pub fn splits() -> Splits {
    SPLITS.read(Splits::clone)
}

/// The artist the account `id` (a kin id) is one of (see `Book::group`).
pub fn group(id: &str) -> Vec<Member> {
    let splits = splits();
    BOOK.read(|b| b.group(id, &splits))
}

/// Whether MusicBrainz should be asked about `id` (see `Book::unclear`).
pub fn unclear(id: &str) -> bool {
    let splits = splits();
    BOOK.read(|b| b.unclear(id, &splits, crate::now_secs()))
}

/// The ids (as cards have them) of every account of the artist `page` is.
pub fn pages_of(page: &str) -> Vec<String> {
    let mut out: Vec<String> = group(&kin_id(page)).into_iter().map(|m| m.page).collect();
    if !out.iter().any(|p| p == page) {
        out.push(page.to_owned());
    }
    out
}

/// "Not the same artist": `off` (a kin id) taken out of `group` (the page's accounts).
pub fn split(off: &str, group: &[String]) {
    SPLITS.edit(|s| s.split(off, group, crate::now_secs()));
    changed();
}

/// Undoes what was split between `off` and any of `with` (kin ids).
pub fn unsplit(off: &str, with: &[String]) {
    SPLITS.edit(|s| s.undo(off, with));
    changed();
}

/// The accounts kept apart from any of `ids` (a page's accounts, kin ids), each once:
/// what the page's menu offers to put back.
pub fn apart_from(ids: &[String]) -> Vec<Member> {
    let said = splits();
    let mut out: Vec<String> = Vec::new();
    for s in &said.said {
        let others: Vec<&String> = if ids.contains(&s.off) { s.from.iter().collect() } else if s.from.iter().any(|f| ids.contains(f)) { vec![&s.off] } else { Vec::new() };
        out.extend(others.into_iter().filter(|o| !ids.contains(o)).cloned());
    }
    out.sort();
    out.dedup();
    BOOK.read(|b| {
        out.into_iter()
            .map(|id| match b.seen.get(&id) {
                Some(s) => Member { id: id.clone(), page: s.page.clone(), name: s.account.name.trim_end_matches(" - Topic").to_owned(), art: s.art.clone(), rank: rank(s.account.platform, s.account.kind), why: String::new() },
                None => Member { page: page_id(&id), name: page_id(&id), id, rank: 9, ..Default::default() },
            })
            .collect()
    })
}

/// The library's artists, one row for each artist (see `one_row_each`), worked out
/// again only when they or what is known changes.
pub fn rows(cards: &[Card]) -> Vec<Card> {
    static MEMO: std::sync::Mutex<Option<(u64, Vec<String>, Vec<Card>)>> = std::sync::Mutex::new(None);
    let ids: Vec<String> = cards.iter().map(|c| c.id.clone()).collect();
    let at = CHANGED.load(Ordering::Relaxed);
    let mut memo = crate::lock(&MEMO);
    if let Some((when, was, rows)) = memo.as_ref() {
        if *when == at && *was == ids {
            // (The cards themselves may have changed: a name, a picture.)
            return rows.iter().filter_map(|r| cards.iter().find(|c| c.id == r.id).cloned()).collect();
        }
    }
    let splits = splits();
    let rows = BOOK.read(|b| one_row_each(cards, |id| b.key(id, &splits)));
    *memo = Some((at, ids, rows.clone()));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(name: &str, artist: &str, ms: u32) -> Track {
        Track { uri: format!("spotify:track:{name}"), name: name.into(), artists: artist.into(), credits: vec![(artist.into(), "x".into())], duration_ms: ms, ..Default::default() }
    }
    fn upload(title: &str, channel: &str, ms: u32) -> Track {
        Track { uri: format!("youtube:{:0>11}", title.len()), name: title.into(), artists: channel.into(), duration_ms: ms, ..Default::default() }
    }
    const TITLES: [&str; 6] = ["Midnight Drive", "Paper Moons", "Glass River", "Northbound", "Hollow Bells", "Static Hearts"];
    fn songs(by: &str, n: usize) -> Vec<Track> {
        TITLES.iter().take(n).enumerate().map(|(i, t)| rec(t, by, 200_000 + i as u32 * 10_000)).collect()
    }
    const SPOTIFY: &str = "4Z8W4fKeB5YxbusRsdQVPb";

    #[test]
    fn ids_go_both_ways_and_musicbrainz_links_are_read_as_accounts() {
        assert_eq!(kin_id(SPOTIFY), format!("spotify:artist:{SPOTIFY}"));
        assert_eq!(page_id(&kin_id(SPOTIFY)), SPOTIFY);
        assert_eq!(kin_id("deezer:12"), "deezer:12");
        assert_eq!(resource(&kin_id(SPOTIFY)).unwrap(), format!("https://open.spotify.com/artist/{SPOTIFY}"));
        assert_eq!(kin_of_link(&format!("https://open.spotify.com/artist/{SPOTIFY}?si=1")), Some(kin_id(SPOTIFY)));
        assert_eq!(kin_of_link("https://www.deezer.com/en/artist/399"), Some("deezer:399".into()));
        assert_eq!(kin_of_link("https://www.youtube.com/channel/UCabc/"), Some("https://www.youtube.com/channel/UCabc".into()));
        assert_eq!(kin_of_link("https://soundcloud.com/Radiohead"), Some("https://soundcloud.com/radiohead".into()));
        // A handle, a video, a track: not accounts pages are made of.
        for no in ["https://www.youtube.com/@radiohead", "https://www.youtube.com/watch?v=x", "https://soundcloud.com/radiohead/creep", "https://twitter.com/radiohead"] {
            assert_eq!(kin_of_link(no), None, "{no}");
        }
        assert_eq!(resource("https://www.youtube.com/@x"), None);
    }

    #[test]
    fn a_channels_kind_and_whose_its_songs_are() {
        let t = seen("https://www.youtube.com/channel/UCt", "Mild Orange - Topic", None, &[upload("Some Feeling", "Mild Orange - Topic", 1)], 1);
        assert_eq!((t.account.platform, t.account.kind), (Platform::YouTube, Kind::Topic));
        assert!(t.songs[0].own && t.songs[0].solo);
        // A fan's reuploads credit another: not the channel's own.
        let fan = seen("https://www.youtube.com/channel/UCf", "Drake Archive", None, &[upload("Drake - Hotline Bling", "Drake Archive", 1)], 1);
        assert_eq!(fan.account.kind, Kind::Channel);
        assert!(!fan.songs[0].own);
        assert_eq!(fan.account.leads, vec![("drake".to_owned(), 1)]);
        // A song with a guest has more than one main artist; a duo's own doesn't.
        assert!(!song(&rec("Song (feat. B)", "A", 1), "A").solo);
        assert!(song(&rec("Mrs. Robinson", "Simon & Garfunkel", 1), "Simon & Garfunkel").solo);
        assert!(!song(&Track { credits: vec![("A".into(), "1".into()), ("B".into(), "2".into())], ..rec("Duet", "A, B", 1) }, "A").solo);
    }

    #[test]
    fn a_profile_and_the_catalogues_entry_with_the_same_songs_are_one() {
        let mut b = Book::default();
        b.note(seen(SPOTIFY, "Bloom", None, &songs("Bloom", 5), 1));
        b.note(seen("deezer:7", "Bloom", None, &songs("Bloom", 4), 1));
        let g = b.group(&kin_id(SPOTIFY), &Splits::default());
        assert_eq!(g.iter().map(|m| m.page.as_str()).collect::<Vec<_>>(), [SPOTIFY, "deezer:7"]);
        assert_eq!(g[1].why, "4 of the same songs");
        // Opened from the catalogue's side, the same artist, Spotify still first.
        assert_eq!(b.group("deezer:7", &Splits::default())[0].page, SPOTIFY);
    }

    /// Two catalogue entries of one artist, of the same rank: one key whichever is asked.
    #[test]
    fn accounts_of_one_rank_give_one_key_from_either_side() {
        let mut b = Book::default();
        b.note(seen("deezer:7", "Bloom", None, &songs("Bloom", 5), 1));
        b.note(seen("deezer:3", "Bloom", None, &songs("Bloom", 4), 1));
        let (one, other) = (b.group("deezer:7", &Splits::default()), b.group("deezer:3", &Splits::default()));
        assert_eq!(one.len(), 2);
        assert_eq!(one[0].id, other[0].id);
        assert_eq!(b.key("deezer:7", &Splits::default()), b.key("deezer:3", &Splits::default()));
    }

    #[test]
    fn a_name_alone_is_unclear_and_merges_nothing() {
        let mut b = Book::default();
        b.note(seen(SPOTIFY, "Bloom", None, &songs("Bloom", 5), 1));
        b.note(seen("deezer:7", "Bloom", None, &[rec("Other Song", "Bloom", 1)], 1));
        let id = kin_id(SPOTIFY);
        assert_eq!(b.group(&id, &Splits::default()).len(), 1);
        // MusicBrainz is worth asking, once: its answer is kept.
        assert!(b.unclear(&id, &Splits::default(), 10));
        b.heard(&id, vec![("mb-bloom".into(), vec!["https://www.deezer.com/artist/7".into()])], 10);
        assert!(!b.unclear(&id, &Splits::default(), 11));
        assert_eq!(b.group(&id, &Splits::default()).len(), 2);
        assert_eq!(b.group(&id, &Splits::default())[1].why, "Linked on MusicBrainz");
        // Not found is asked again sooner than found.
        b.heard("deezer:7", Vec::new(), 10);
        assert!(b.asked("deezer:7", 10 + MB_NOT_FOUND - 1) && !b.asked("deezer:7", 10 + MB_NOT_FOUND));
        assert!(b.asked(&id, 10 + MB_NOT_FOUND));
    }

    /// Once an artist's VEVO channel and their entry are both known (the entry is now
    /// looked for by the artist's name, not the channel's: see `one_artist`), the two
    /// are alike (`catalog::same_artist`), so who the channel is is worth asking
    /// MusicBrainz, and its word puts them together. The name itself merges nothing.
    #[test]
    fn a_vevo_channel_is_unclear_by_its_artists_name_and_merges_only_on_musicbrainz() {
        let mut b = Book::default();
        let vevo = "https://www.youtube.com/channel/UCvevo";
        b.note(seen(SPOTIFY, "Bloom", None, &songs("Bloom", 5), 1));
        b.note(seen(vevo, "BloomVEVO", None, &[upload("Bloom - Midnight Drive (Official Video)", "BloomVEVO", 200_000)], 1));
        // Its uploads are its own: "Bloom - …" on BloomVEVO is led by the channel's artist.
        assert!(b.seen[vevo].songs[0].own);
        assert_eq!(b.seen[vevo].account.kind, Kind::Channel);
        assert_eq!(b.group(vevo, &Splits::default()).len(), 1, "a name alone, even with a shared song, merges nothing");
        assert!(b.unclear(vevo, &Splits::default(), 10));
        // Another channel that merely ends the same way is not the artist's.
        b.note(seen("https://www.youtube.com/channel/UCother", "Bloomfield", None, &[], 1));
        assert_eq!(b.around(vevo).len(), 2);
        b.heard(vevo, vec![("mb-bloom".into(), vec![format!("https://open.spotify.com/artist/{SPOTIFY}")])], 10);
        let g = b.group(vevo, &Splits::default());
        assert_eq!(g.iter().map(|m| (m.rank, m.why.as_str())).collect::<Vec<_>>(), [(0, "Linked on MusicBrainz"), (5, "")]);
    }

    #[test]
    fn musicbrainz_brings_in_a_renamed_channel_by_its_link() {
        let mut b = Book::default();
        let ye = "https://www.youtube.com/channel/UCye";
        b.note(seen(SPOTIFY, "Kanye West", None, &songs("Kanye West", 3), 1));
        b.note(seen(ye, "Ye", None, &[upload("Ye - Carnival", "Ye", 1)], 1));
        let id = kin_id(SPOTIFY);
        assert_eq!(b.group(&id, &Splits::default()).len(), 1);
        b.heard(&id, vec![("mb-kw".into(), vec![ye.into(), "https://twitter.com/kanyewest".into()])], 1);
        let g = b.group(ye, &Splits::default());
        assert_eq!(g.iter().map(|m| m.rank).collect::<Vec<_>>(), [0, 5]);
    }

    #[test]
    fn follows_count_for_the_artist_and_the_library_lists_each_once() {
        let follows = vec![
            Card { id: "https://www.youtube.com/channel/UCa".into(), name: "A".into(), ..Default::default() },
            Card { id: SPOTIFY.into(), name: "A".into(), ..Default::default() },
            Card { id: "deezer:9".into(), name: "B".into(), ..Default::default() },
        ];
        let artist_a = vec![SPOTIFY.to_owned(), "deezer:1".to_owned(), "https://www.youtube.com/channel/UCa".to_owned()];
        assert!(followed(&artist_a, &follows));
        assert!(!followed(&["deezer:1".to_owned()], &follows));
        // Stopping follows every account followed, and nothing else.
        let off: Vec<String> = followed_of(&artist_a, &follows).into_iter().map(|c| c.id).collect();
        assert_eq!(off, ["https://www.youtube.com/channel/UCa", SPOTIFY]);
        // One row for each artist, the first followed; split apart, both again.
        let together = |id: &str| if artist_a.iter().any(|a| a == id) { "a".to_owned() } else { id.to_owned() };
        assert_eq!(one_row_each(&follows, together).iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["https://www.youtube.com/channel/UCa", "deezer:9"]);
        assert_eq!(one_row_each(&follows, str::to_owned).len(), 3);
    }

    #[test]
    fn a_split_holds_and_is_undone_from_either_page_with_the_follows_as_they_were() {
        let mut b = Book::default();
        b.note(seen(SPOTIFY, "Bloom", None, &songs("Bloom", 5), 1));
        b.note(seen("deezer:7", "Bloom", None, &songs("Bloom", 5), 1));
        let (s, d) = (kin_id(SPOTIFY), "deezer:7".to_owned());
        let mut splits = Splits::default();
        let page: Vec<String> = b.group(&s, &splits).into_iter().map(|m| m.id).collect();
        assert_eq!(page.len(), 2);
        splits.split(&d, &page, 5);
        assert_eq!(b.group(&s, &splits).len(), 1);
        assert_eq!(b.group(&d, &splits).len(), 1);
        // Both follows are rows of their own again.
        let follows = vec![Card { id: SPOTIFY.into(), ..Default::default() }, Card { id: d.clone(), ..Default::default() }];
        assert_eq!(one_row_each(&follows, |id| b.key(id, &splits)).len(), 2);
        assert_eq!(one_row_each(&follows, |id| b.key(id, &Splits::default())).len(), 1);
        // Undone from the catalogue's page (off, with those it was split from)...
        let mut from_there = splits.clone();
        assert!(from_there.undo(&d, &[s.clone()]));
        assert_eq!(b.group(&s, &from_there).len(), 2);
        // ...or from Spotify's (the one off, with this page's accounts).
        assert!(splits.undo(&d, &[s.clone()]) || splits.undo(&s, &[d.clone()]));
        assert_eq!(b.group(&s, &splits).len(), 2);
    }

    #[test]
    fn a_page_cut_short_keeps_the_songs_known() {
        let mut b = Book::default();
        b.note(seen(SPOTIFY, "Bloom", Some("pic".into()), &songs("Bloom", 5), 1));
        b.note(seen(SPOTIFY, "Bloom", None, &[], 9));
        let s = &b.seen[&kin_id(SPOTIFY)];
        assert_eq!((s.songs.len(), s.art.as_deref(), s.at), (5, Some("pic"), 1));
        assert!(b.knows(&kin_id(SPOTIFY), 2) && !b.knows(&kin_id(SPOTIFY), 1 + SONGS_KEPT));
    }
}
