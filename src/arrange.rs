//! How a list of songs is shown: in which order (its own, or by a column), which of
//! its songs (by where they're from, downloaded, never played...), and how tightly.
//! Chosen on the list's page and kept for each page (in `list-views.json`), so a list
//! opens as it was left. Playing from a list plays what it shows, in the order shown.

use crate::api::Track;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What a list is put in order by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Sort {
    /// The list's own order: the playlist's, the album's, newest liked first.
    #[default]
    Own,
    Title,
    Artist,
    Album,
    Added,
    Duration,
    Platform,
    Played,
}

impl Sort {
    /// As the sort menu lists them.
    pub const ALL: [Sort; 8] = [Sort::Own, Sort::Title, Sort::Artist, Sort::Album, Sort::Added, Sort::Duration, Sort::Platform, Sort::Played];

    pub fn name(self) -> &'static str {
        match self {
            Sort::Own => "Custom order",
            Sort::Title => "Title",
            Sort::Artist => "Artist",
            Sort::Album => "Album",
            Sort::Added => "Date added",
            Sort::Duration => "Duration",
            Sort::Platform => "Platform",
            Sort::Played => "Recently played",
        }
    }

    /// Which way round the sort's own direction is, said as a hint.
    pub fn way(self, desc: bool) -> &'static str {
        match (self, desc) {
            (Sort::Own, _) => "",
            (Sort::Title | Sort::Artist | Sort::Album | Sort::Platform, false) => "A to Z",
            (Sort::Title | Sort::Artist | Sort::Album | Sort::Platform, true) => "Z to A",
            (Sort::Added, false) => "oldest first",
            (Sort::Added, true) => "newest first",
            (Sort::Duration, false) => "shortest first",
            (Sort::Duration, true) => "longest first",
            (Sort::Played, false) => "last played first",
            (Sort::Played, true) => "longest ago first",
        }
    }
}

/// Where a song plays from, as the list's chips sort them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    YouTube,
    Spotify,
    SoundCloud,
    Local,
    /// A record from the open catalogue or from Discogs, played from the label's own audio.
    Release,
}

impl Place {
    pub const ALL: [Place; 5] = [Place::YouTube, Place::Spotify, Place::SoundCloud, Place::Local, Place::Release];

    /// From the song's uri.
    pub fn of(uri: &str) -> Place {
        if crate::local::is_local(uri) {
            Place::Local
        } else if crate::youtube::is_sound(uri) {
            Place::SoundCloud
        } else if crate::youtube::is_record(uri) {
            Place::Release
        } else if crate::youtube::is_track(uri) {
            Place::YouTube
        } else {
            Place::Spotify
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Place::YouTube => "YouTube",
            Place::Spotify => "Spotify",
            Place::SoundCloud => "SoundCloud",
            Place::Local => "Local",
            Place::Release => "Release",
        }
    }

    pub fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Which of a list's songs are shown. Each group is either not asked (all its songs
/// shown) or kept to what is on: the places any one of them (a song from YouTube or
/// from SoundCloud), and each of the others besides.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Only {
    /// The places kept to, as `Place::bit`s; none for every place.
    pub places: u8,
    pub downloaded: bool,
    /// Songs whose music video has been looked up and found.
    pub video: bool,
    /// Songs never played here (nor in an imported Spotify history).
    pub unplayed: bool,
}

impl Only {
    pub fn any(&self) -> bool {
        *self != Only::default()
    }
}

/// How one list is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub sort: Sort,
    /// The other way round from the sort's first way (see `Sort::way`).
    pub desc: bool,
    /// A song to a line, small covers or none.
    pub compact: bool,
    pub only: Only,
}

impl View {
    /// A column's header clicked: sorted by it, then the other way, then the list's
    /// own order again.
    pub fn clicked(&mut self, sort: Sort) {
        if self.sort != sort {
            (self.sort, self.desc) = (sort, false);
        } else if !self.desc {
            self.desc = true;
        } else {
            (self.sort, self.desc) = (Sort::Own, false);
        }
    }

    /// A sort picked from the menu: the one already on turns the other way.
    pub fn picked(&mut self, sort: Sort) {
        if self.sort == sort && sort != Sort::Own {
            self.desc = !self.desc;
        } else {
            (self.sort, self.desc) = (sort, false);
        }
    }
}

/// What is known of a song beyond its own details, as the chips and sorts need it.
pub trait Facts {
    fn downloaded(&self, t: &Track) -> bool;
    /// Whether it has a music video: `None` while that hasn't been looked up.
    fn video(&self, t: &Track) -> Option<bool>;
    /// When it was last played (unix seconds), if ever.
    fn played(&self, t: &Track) -> Option<u64>;
}

/// What is known here: the song bank, the videos looked up, the listening log (read
/// only when a sort or a chip asks about plays).
#[derive(Default)]
pub struct Known {
    played: std::cell::OnceCell<std::sync::Arc<HashMap<String, u64>>>,
}

impl Facts for Known {
    fn downloaded(&self, t: &Track) -> bool {
        crate::youtube::is_banked(t)
    }

    fn video(&self, t: &Track) -> Option<bool> {
        crate::video::known_video(t)
    }

    fn played(&self, t: &Track) -> Option<u64> {
        crate::stats::played_at(self.played.get_or_init(crate::stats::last_played), t)
    }
}

/// Whether the song is one `only` keeps.
pub fn keeps(only: &Only, t: &Track, facts: &dyn Facts) -> bool {
    (only.places == 0 || only.places & Place::of(&t.uri).bit() != 0)
        && (!only.downloaded || facts.downloaded(t))
        && (!only.video || facts.video(t) == Some(true))
        && (!only.unplayed || facts.played(t).is_none())
}

/// What a sort compares a song by.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum By {
    Words(String),
    Number(u64),
}

/// The songs `shown` (indices into `tracks`, in the list's own order) kept to what
/// `view` shows, and put in its order. Songs with nothing to sort by (no date, never
/// played) go last either way; songs alike keep the list's order between them.
pub fn arrange(tracks: &[Track], shown: &mut Vec<usize>, view: &View, facts: &dyn Facts) {
    if view.only.any() {
        shown.retain(|&i| keeps(&view.only, &tracks[i], facts));
    }
    if view.sort == Sort::Own {
        return;
    }
    let by = |t: &Track| -> Option<By> {
        let words = |s: &str| Some(By::Words(s.trim().to_lowercase())).filter(|w| *w != By::Words(String::new()));
        match view.sort {
            Sort::Own => None,
            Sort::Title => words(&t.name),
            Sort::Artist => words(&t.artists),
            Sort::Album => words(&t.album),
            Sort::Platform => Some(By::Words(Place::of(&t.uri).name().to_owned())),
            Sort::Added => Some(By::Number(t.added_at)).filter(|_| t.added_at > 0),
            Sort::Duration => Some(By::Number(t.duration_ms as u64)).filter(|_| t.duration_ms > 0),
            // (Its first way is the last played first.)
            Sort::Played => facts.played(t).map(|at| By::Number(u64::MAX - at)),
        }
    };
    let mut keyed: Vec<(Option<By>, usize)> = shown.iter().map(|&i| (by(&tracks[i]), i)).collect();
    // (Stable: songs alike stay in the list's order, whichever way it goes.)
    keyed.sort_by(|(a, _), (b, _)| match (a, b) {
        (Some(a), Some(b)) => if view.desc { b.cmp(a) } else { a.cmp(b) },
        (a, b) => b.is_some().cmp(&a.is_some()),
    });
    *shown = keyed.into_iter().map(|(_, i)| i).collect();
}

/// What playing from a list plays: what it shows, in the order shown, from the row
/// `from` (an index into `tracks`) on. Gives the songs and where in them `from` is.
pub fn queue(tracks: &[Track], shown: &[usize], from: usize) -> (Vec<Track>, usize) {
    (shown.iter().map(|&i| tracks[i].clone()).collect(), shown.iter().position(|&i| i == from).unwrap_or(0))
}

/// A number that changes when a list of songs does: one put in, taken out, moved or
/// replaced, or its name, artists, album, date or length filled in or edited. What is
/// worked out from a list (its order, its lower-cased words for the filter) is kept by
/// it, and made again only when it changes. It reads every song once, eight letters
/// at a time: cheap beside the sorting and searching it saves, and unlike a count kept
/// where the list is changed (in dozens of places), never left behind by one of them.
pub fn stamp(tracks: &[Track]) -> u64 {
    fn mix(h: u64, v: u64) -> u64 {
        (h ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
    }
    fn words(mut h: u64, s: &str) -> u64 {
        let mut parts = s.as_bytes().chunks_exact(8);
        for part in &mut parts {
            h = mix(h, u64::from_le_bytes(part.try_into().unwrap_or_default()));
        }
        let mut last = [0u8; 8];
        last[..parts.remainder().len()].copy_from_slice(parts.remainder());
        mix(mix(h, u64::from_le_bytes(last)), s.len() as u64)
    }
    tracks.iter().fold(tracks.len() as u64, |h, t| {
        let h = [&t.uri, &t.name, &t.artists, &t.album].into_iter().fold(h, |h, s| words(h, s));
        mix(mix(h, t.added_at), t.duration_ms as u64)
    })
}

/// When the song bank and the video notes were last asked about a list kept to what
/// is downloaded or has a video: they change by themselves (a download ends, a video
/// is found) with nothing to say so, so such a list is arranged again each second.
/// Any other never asks them: 0.
fn facts_tick(only: &Only, now: u64) -> u64 {
    if only.downloaded || only.video { now } else { 0 }
}

/// A list as last arranged (see `arrange`): sorting thousands of songs and asking the
/// song bank and the video notes about each is done again only when the list, what it
/// is kept to or how it is sorted changed, not every frame.
#[derive(Default)]
pub struct Arranged {
    /// What it was made from: the songs shown before arranging, which list (its
    /// `stamp` and length), how, the latest play then, and when the song bank and the
    /// video notes were asked (see `facts_tick`).
    from: (Vec<usize>, (u64, usize), Sort, bool, Only, Option<u64>, u64),
    order: Vec<usize>,
}

impl Arranged {
    /// `shown` arranged as `view` shows it. `latest` is when the latest play began:
    /// a sort by plays is made again once it changes.
    pub fn of(&mut self, tracks: &[Track], shown: Vec<usize>, view: &View, latest: Option<u64>) -> Vec<usize> {
        if view.sort == Sort::Own && !view.only.any() {
            return shown;
        }
        // (By what the list holds, not where it is in memory and how long: a song
        // taken out and another put in left both as they were, and the order stale.)
        let from = (shown, (stamp(tracks), tracks.len()), view.sort, view.desc, view.only, latest, facts_tick(&view.only, crate::now_secs()));
        if from != self.from {
            let mut order = from.0.clone();
            arrange(tracks, &mut order, view, &Known::default());
            (self.from, self.order) = (from, order);
        }
        self.order.clone()
    }
}

/// The key a page's view is kept under, for the pages that keep one: the library's
/// lists, albums and artists, and YouTube's playlists. (A search, a radio or a dig is
/// different every time.)
pub fn key_for(page_key: Option<String>, youtube: Option<&str>) -> Option<String> {
    match (page_key, youtube) {
        (Some(key), _) if key != "home" && !key.starts_with("dig-") => Some(key),
        (_, Some(url)) if !url.starts_with("crate") => Some(format!("youtube-{url}")),
        _ => None,
    }
}

fn file() -> std::path::PathBuf {
    crate::config::dir().join("list-views.json")
}

static VIEWS: crate::store::Store<HashMap<String, View>> = crate::store::Store::new(file, "how your lists are shown");

/// How the page kept under `key` was left.
pub fn view(key: &str) -> View {
    VIEWS.read(|all| all.get(key).copied().unwrap_or_default())
}

/// Keeps how the page under `key` is shown (as it always was: nothing kept).
pub fn keep(key: &str, view: View) {
    VIEWS.edit_if(|all| {
        let was = all.get(key).copied().unwrap_or_default();
        if view == View::default() {
            all.remove(key);
        } else {
            all.insert(key.to_owned(), view);
        }
        ((), was != view)
    });
}

/// When a song was put in its list, in words: "3 days ago" within the week, else the
/// date ("May 11, 2018"). Nothing when it isn't known.
pub fn added_words(at: u64, now: u64) -> String {
    if at == 0 {
        return String::new();
    }
    let days = crate::stats::day_of(now) - crate::stats::day_of(at);
    match days {
        ..=0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        2..=6 => format!("{days} days ago"),
        _ => {
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let (y, m, d) = crate::stats::civil(crate::stats::day_of(at));
            format!("{} {d}, {y}", MONTHS[m as usize - 1])
        }
    }
}

/// How Your Library lists what isn't pinned (the pins keep their own order on top,
/// and Liked Songs stays first). Kept in the config.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibSort {
    /// Last played from first (a song began from it; opening it alone doesn't count);
    /// what was never played from keeps its usual order after them.
    #[default]
    Played,
    /// Last put in the library first: saved, followed or made.
    Added,
    Name,
    /// By who made it: a playlist's owner, an album's artists.
    Creator,
}

impl LibSort {
    pub const ALL: [LibSort; 4] = [LibSort::Played, LibSort::Added, LibSort::Name, LibSort::Creator];

    pub fn name(self) -> &'static str {
        match self {
            LibSort::Played => "Recently played",
            LibSort::Added => "Recently added",
            LibSort::Name => "A–Z",
            LibSort::Creator => "Creator",
        }
    }
}

fn opened_file() -> std::path::PathBuf {
    crate::config::dir().join("library-opened.json")
}

fn played_file() -> std::path::PathBuf {
    crate::config::dir().join("library-played.json")
}

/// When each thing in the library (by its id) was last played from, in unix seconds,
/// for its Recently played: when a song began playing from it, as Jump back in notes
/// (`jump::Source`, the list a queue was started from). Opening it alone doesn't count.
static PLAYED: crate::store::Store<HashMap<String, u64>> = crate::store::Store::new(played_file, "when your library was last played");

/// Notes that a song began playing at `at`, from the list `from` it was started from
/// (`None`: one started on its own, queued by hand, picked by the player or a party).
pub fn note_play(from: Option<&crate::jump::Source>, at: u64) {
    let Some(from) = from else { return };
    PLAYED.edit_if(|all| {
        let was = all.insert(from.card.id.clone(), at);
        ((), was != Some(at))
    });
}

/// When each thing in the library was last played from (see `note_play`).
pub fn played_times() -> HashMap<String, u64> {
    PLAYED.read(HashMap::clone)
}

/// The first time noobify runs with plays noted: what is known of them from before.
/// Within the history Jump back in reads (`history`, a month of it), the plays it holds
/// and nothing else, so what was only opened there doesn't count; before the oldest of
/// them, when each thing was last opened or played from, as Recently played went by
/// until then (`library-opened.json`, left as it is). Plays from then on take over.
pub fn seed_plays(history: &[(u64, crate::jump::Heard)]) {
    if played_file().exists() {
        return;
    }
    let opened: HashMap<String, u64> = std::fs::read(opened_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let seeded = seeded(&opened, history);
    // (Kept even when there's nothing, so this is done once.)
    PLAYED.edit(|all| {
        for (id, at) in seeded {
            let had = all.entry(id).or_insert(at);
            *had = (*had).max(at);
        }
    });
}

fn seeded(opened: &HashMap<String, u64>, history: &[(u64, crate::jump::Heard)]) -> HashMap<String, u64> {
    let since = history.iter().map(|(at, _)| *at).min();
    let mut out: HashMap<String, u64> = opened.iter().filter(|(_, at)| since.is_none_or(|since| **at < since)).map(|(id, at)| (id.clone(), *at)).collect();
    for (at, heard) in history {
        if let Some(from) = &heard.from {
            let had = out.entry(from.card.id.clone()).or_insert(*at);
            *had = (*had).max(*at);
        }
    }
    out
}

/// The plays Your Library's Recently played goes by, as read last while the pointer
/// was away from the library: a song starting from a row as it's clicked doesn't move
/// that row (and the rest) out from under the pointer. It moves once the pointer goes.
#[derive(Default)]
pub struct HeldPlays(Option<HashMap<String, u64>>);

impl HeldPlays {
    pub fn get(&mut self, pointer_over: bool) -> &HashMap<String, u64> {
        if self.0.is_none() || !pointer_over {
            self.0 = Some(played_times());
        }
        self.0.get_or_insert_default()
    }
}

/// `items` put in `sort`'s order, `card` saying what each one is, `played` when each
/// was last played from (see `HeldPlays`). Stable: alike, and with nothing to sort by
/// (never played from, no date, no creator), they keep the order they came in, after
/// the rest.
pub fn library_order<T>(items: &mut [T], sort: LibSort, card: impl Fn(&T) -> &crate::api::Card, played: &HashMap<String, u64>) {
    let by = |c: &crate::api::Card| -> Option<By> {
        let words = |s: &str| Some(By::Words(s.trim().to_lowercase())).filter(|w| *w != By::Words(String::new()));
        match sort {
            // (Newest first: counted down from the top.)
            LibSort::Played => played.get(&c.id).map(|at| By::Number(u64::MAX - at)),
            LibSort::Added => Some(By::Number(u64::MAX - c.added)).filter(|_| c.added > 0),
            LibSort::Name => words(&c.name),
            // (An artist is no one's creation; their own name sorts them.)
            LibSort::Creator => words(if c.sub == "Artist" { &c.name } else { &c.sub }),
        }
    };
    items.sort_by_cached_key(|t| {
        let key = by(card(t));
        (key.is_none(), key)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, name: &str, sub: &str, added: u64) -> crate::api::Card {
        crate::api::Card { id: id.into(), name: name.into(), sub: sub.into(), added, ..Default::default() }
    }

    #[test]
    fn the_library_sorts_each_way_and_keeps_its_order_where_it_knows_nothing() {
        let items = vec![card("a", "beta", "Zed", 0), card("b", "Alpha", "", 300), card("c", "gamma", "amy", 100), card("d", "Delta", "Artist", 200)];
        let ids = |sort, opened: &HashMap<String, u64>| {
            let mut got = items.clone();
            library_order(&mut got, sort, |c| c, opened);
            got.iter().map(|c| c.id.as_str()).collect::<String>()
        };
        let opened: HashMap<String, u64> = [("c".to_owned(), 50), ("a".to_owned(), 90)].into();
        assert_eq!(ids(LibSort::Played, &opened), "acbd");
        assert_eq!(ids(LibSort::Played, &HashMap::new()), "abcd");
        assert_eq!(ids(LibSort::Added, &opened), "bdca");
        assert_eq!(ids(LibSort::Name, &opened), "badc");
        // (amy, Delta the artist, Zed; the playlist with no creator last.)
        assert_eq!(ids(LibSort::Creator, &opened), "cdab");
    }

    fn source(kind: crate::Kind, id: &str) -> crate::jump::Source {
        crate::jump::Source { kind, card: card(id, id, "", 0) }
    }

    /// The library's ids in Recently played's order, as it reads the plays noted.
    fn recently_played(items: &[crate::api::Card], played: &HashMap<String, u64>) -> Vec<String> {
        let mut got = items.to_vec();
        library_order(&mut got, LibSort::Played, |c| c, played);
        got.into_iter().map(|c| c.id).collect()
    }

    #[test]
    fn recently_played_moves_a_list_up_when_a_song_starts_from_it_and_only_then() {
        crate::store::test_profile();
        let items = vec![card("rp-album", "Album", "", 0), card("rp-list", "List", "", 0), card("rp-artist", "Artist", "Artist", 0)];
        let at = crate::now_secs();
        note_play(Some(&source(crate::Kind::Album, "rp-album")), at);
        assert_eq!(recently_played(&items, &played_times())[0], "rp-album");
        // A song on its own (queued by hand, picked by the player, a party's) moves
        // nothing; nor does opening a list, which notes nothing at all.
        note_play(None, at + 5);
        assert_eq!(recently_played(&items, &played_times())[0], "rp-album");
        // Played from the list: it's first.
        note_play(Some(&source(crate::Kind::Playlist, "rp-list")), at + 10);
        assert_eq!(recently_played(&items, &played_times())[..2], ["rp-list", "rp-album"]);
        // Played from the artist's page, as its songs are tagged there: the artist.
        let mut songs = vec![crate::api::Track { uri: "spotify:track:x".into(), ..Default::default() }];
        crate::jump::tag(&mut songs, Some(source(crate::Kind::Artist, "rp-artist")));
        note_play(songs[0].from.as_deref(), at + 20);
        assert_eq!(recently_played(&items, &played_times()), ["rp-artist", "rp-list", "rp-album"]);
    }

    #[test]
    fn the_library_doesnt_reorder_under_the_pointer() {
        crate::store::test_profile();
        let items = vec![card("hp-a", "A", "", 0), card("hp-b", "B", "", 0)];
        let at = crate::now_secs();
        note_play(Some(&source(crate::Kind::Album, "hp-a")), at);
        let mut held = HeldPlays::default();
        assert_eq!(recently_played(&items, held.get(false))[0], "hp-a");
        // A song starts from B as its row is clicked: the rows stay put while the
        // pointer is over them, and move once it's gone.
        note_play(Some(&source(crate::Kind::Album, "hp-b")), at + 1);
        assert_eq!(recently_played(&items, held.get(true))[0], "hp-a");
        assert_eq!(recently_played(&items, held.get(false))[0], "hp-b");
    }

    #[test]
    fn plays_from_before_come_from_the_history_and_older_opens() {
        let heard = |at: u64, from: Option<&str>| (at, crate::jump::Heard { track: Default::default(), from: from.map(|id| source(crate::Kind::Playlist, id)) });
        // The history goes back to 1000: within it, only what was played counts.
        let history = vec![heard(3000, Some("played")), heard(2000, None), heard(1500, Some("played")), heard(1000, Some("artist"))];
        let opened: HashMap<String, u64> = [("played", 2500), ("only-opened", 2800), ("long-ago", 400), ("artist", 600)].into_iter().map(|(id, at)| (id.to_owned(), at)).collect();
        let seeded = seeded(&opened, &history);
        assert_eq!(seeded.get("played"), Some(&3000));
        assert_eq!(seeded.get("only-opened"), None);
        // Before the history, the opens are all there is.
        assert_eq!(seeded.get("long-ago"), Some(&400));
        assert_eq!(seeded.get("artist"), Some(&1000));
        // No history yet: the opens as they were.
        assert_eq!(super::seeded(&opened, &[]).len(), 4);
    }

    #[test]
    fn the_librarys_sort_is_kept_in_the_config() {
        let mut c = crate::config::Config::default();
        assert_eq!(c.lib_sort, LibSort::Played);
        c.lib_sort = LibSort::Creator;
        let back: crate::config::Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.lib_sort, LibSort::Creator);
        let old: crate::config::Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.lib_sort, LibSort::Played);
    }

    struct Told {
        downloaded: Vec<&'static str>,
        videos: Vec<(&'static str, bool)>,
        played: Vec<(&'static str, u64)>,
    }

    impl Facts for Told {
        fn downloaded(&self, t: &Track) -> bool {
            self.downloaded.contains(&t.name.as_str())
        }
        fn video(&self, t: &Track) -> Option<bool> {
            self.videos.iter().find(|v| v.0 == t.name).map(|v| v.1)
        }
        fn played(&self, t: &Track) -> Option<u64> {
            self.played.iter().find(|p| p.0 == t.name).map(|p| p.1)
        }
    }

    fn none() -> Told {
        Told { downloaded: Vec::new(), videos: Vec::new(), played: Vec::new() }
    }

    fn song(name: &str, uri: &str, added_at: u64, secs: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: format!("{name} band"), album: String::new(), added_at, duration_ms: secs * 1000, ..Default::default() }
    }

    fn list() -> Vec<Track> {
        vec![
            song("b", "spotify:track:1", 300, 200),
            song("C", "youtube:abcdefghijk", 0, 100),
            song("a", "soundcloud:x/y", 100, 0),
            song("b", "spotify:track:2", 200, 300),
        ]
    }

    fn order(view: View, facts: &dyn Facts) -> Vec<usize> {
        let tracks = list();
        let mut shown: Vec<usize> = (0..tracks.len()).collect();
        arrange(&tracks, &mut shown, &view, facts);
        shown
    }

    fn by(sort: Sort, desc: bool) -> View {
        View { sort, desc, ..Default::default() }
    }

    #[test]
    fn each_sort_goes_both_ways_and_keeps_alike_songs_in_the_lists_order() {
        let f = none();
        assert_eq!(order(by(Sort::Own, false), &f), [0, 1, 2, 3]);
        // (Case doesn't count; the two b's stay in the list's order both ways.)
        assert_eq!(order(by(Sort::Title, false), &f), [2, 0, 3, 1]);
        assert_eq!(order(by(Sort::Title, true), &f), [1, 0, 3, 2]);
        assert_eq!(order(by(Sort::Artist, false), &f), [2, 0, 3, 1]);
        assert_eq!(order(by(Sort::Platform, false), &f), [2, 0, 3, 1]);
        assert_eq!(order(by(Sort::Platform, true), &f), [1, 0, 3, 2]);
    }

    /// A sorted list is put in order again when its songs change, even as many as
    /// before in the same place in memory: by where it was and how long, a song taken
    /// out and another put in left the old order, pointing at the wrong songs.
    #[test]
    fn a_sorted_list_is_arranged_again_when_its_songs_change_in_place() {
        let view = View { sort: Sort::Title, ..Default::default() };
        let mut tracks = vec![song("Bravo", "youtube:bbbbbbbbbbb", 1, 100), song("Alpha", "youtube:aaaaaaaaaaa", 2, 100)];
        let mut kept = Arranged::default();
        assert_eq!(kept.of(&tracks, vec![0, 1], &view, None), [1, 0]);
        // In place: the same list in memory, as long as it was.
        let was = tracks.as_ptr();
        tracks[1] = song("Charlie", "youtube:ccccccccccc", 3, 100);
        assert_eq!((tracks.as_ptr(), tracks.len()), (was, 2));
        assert_eq!(kept.of(&tracks, vec![0, 1], &view, None), [0, 1]);
        // A name filled in where it is.
        tracks[0].name = "Delta".into();
        assert_eq!(kept.of(&tracks, vec![0, 1], &view, None), [1, 0]);
        // The stamp tells what a sort or the filter reads apart, and the order too.
        let s = stamp(&tracks);
        assert_eq!(s, stamp(&tracks.clone()));
        let mut other = tracks.clone();
        other.swap(0, 1);
        assert_ne!(s, stamp(&other));
        for change in [|t: &mut Track| t.artists = "Someone".into(), |t: &mut Track| t.album = "Somewhere".into(), |t: &mut Track| t.added_at += 1, |t: &mut Track| t.duration_ms += 1, |t: &mut Track| t.uri = "youtube:ddddddddddd".into()] {
            let mut other = tracks.clone();
            change(&mut other[1]);
            assert_ne!(s, stamp(&other));
        }
        // (Words moved from one field to the next are not the same song.)
        let split = |name: &str, artists: &str| stamp(&[Track { name: name.into(), artists: artists.into(), ..Default::default() }]);
        assert_ne!(split("ab", "c"), split("a", "bc"));
        assert_ne!(stamp(&[]), stamp(&[Track::default()]));
        // Kept to what is downloaded or has a video, the bank and the video notes are
        // asked again each second: they change with nothing to say so. Else never.
        let only = |downloaded, video| Only { downloaded, video, ..Default::default() };
        assert_eq!((facts_tick(&only(true, false), 7), facts_tick(&only(false, true), 8)), (7, 8));
        assert_eq!(facts_tick(&Only { unplayed: true, places: 1, ..Default::default() }, 9), 0);
    }

    #[test]
    fn songs_without_a_date_or_a_length_go_last_either_way() {
        let f = none();
        assert_eq!(order(by(Sort::Added, false), &f), [2, 3, 0, 1]);
        assert_eq!(order(by(Sort::Added, true), &f), [0, 3, 2, 1]);
        assert_eq!(order(by(Sort::Duration, false), &f), [1, 0, 3, 2]);
        assert_eq!(order(by(Sort::Duration, true), &f), [3, 0, 1, 2]);
        // No album anywhere: the list's own order.
        assert_eq!(order(by(Sort::Album, true), &f), [0, 1, 2, 3]);
    }

    #[test]
    fn recently_played_puts_the_last_played_first_and_the_never_played_last() {
        let f = Told { played: vec![("C", 50), ("a", 90)], ..none() };
        assert_eq!(order(by(Sort::Played, false), &f), [2, 1, 0, 3]);
        assert_eq!(order(by(Sort::Played, true), &f), [1, 2, 0, 3]);
    }

    #[test]
    fn a_header_cycles_up_down_and_back_to_the_lists_order() {
        let mut v = View::default();
        v.clicked(Sort::Title);
        assert_eq!((v.sort, v.desc), (Sort::Title, false));
        v.clicked(Sort::Title);
        assert_eq!((v.sort, v.desc), (Sort::Title, true));
        v.clicked(Sort::Title);
        assert_eq!((v.sort, v.desc), (Sort::Own, false));
        // Another column starts on its first way.
        v.clicked(Sort::Title);
        v.clicked(Sort::Added);
        assert_eq!((v.sort, v.desc), (Sort::Added, false));
        // The menu: the one on turns round; Custom order stays.
        v.picked(Sort::Added);
        assert_eq!((v.sort, v.desc), (Sort::Added, true));
        v.picked(Sort::Own);
        v.picked(Sort::Own);
        assert_eq!((v.sort, v.desc), (Sort::Own, false));
    }

    #[test]
    fn chips_keep_any_of_a_group_and_every_group_on() {
        let f = Told { downloaded: vec!["b", "a"], videos: vec![("b", true), ("C", false)], played: vec![("C", 5)] };
        let only = |only: Only| order(View { only, ..Default::default() }, &f);
        let places = |p: &[Place]| p.iter().fold(0, |bits, p| bits | p.bit());
        assert_eq!(only(Only { places: places(&[Place::Spotify]), ..Default::default() }), [0, 3]);
        assert_eq!(only(Only { places: places(&[Place::YouTube, Place::SoundCloud]), ..Default::default() }), [1, 2]);
        assert_eq!(only(Only { downloaded: true, ..Default::default() }), [0, 2, 3]);
        assert_eq!(only(Only { places: places(&[Place::SoundCloud, Place::YouTube]), downloaded: true, ..Default::default() }), [2]);
        // Only songs whose video is known to be there (C's is known not to be; a's isn't known).
        assert_eq!(only(Only { video: true, ..Default::default() }), [0, 3]);
        assert_eq!(only(Only { unplayed: true, ..Default::default() }), [0, 2, 3]);
        assert_eq!(only(Only { video: true, unplayed: true, downloaded: true, places: places(&[Place::Local]) }), Vec::<usize>::new());
        assert!(!Only::default().any());
    }

    #[test]
    fn playing_from_a_sorted_list_plays_what_is_shown_in_its_order() {
        let tracks = list();
        let mut shown: Vec<usize> = (0..tracks.len()).collect();
        arrange(&tracks, &mut shown, &View { sort: Sort::Title, only: Only { places: Place::Spotify.bit() | Place::SoundCloud.bit(), ..Default::default() }, ..Default::default() }, &none());
        // The second b clicked: a, b, b are what's shown, and it's the third.
        let (songs, at) = queue(&tracks, &shown, 3);
        assert_eq!(songs.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["soundcloud:x/y", "spotify:track:1", "spotify:track:2"]);
        assert_eq!(at, 2);
    }

    #[test]
    fn a_pages_view_is_kept_and_read_back() {
        crate::store::test_profile();
        let v = View { sort: Sort::Added, desc: true, compact: true, only: Only { places: Place::YouTube.bit(), unplayed: true, ..Default::default() } };
        keep("playlist-x", v);
        assert_eq!(view("playlist-x"), v);
        assert_eq!(view("liked"), View::default());
        // Read from the file, as at the next start.
        let saved: HashMap<String, View> = serde_json::from_str(&std::fs::read_to_string(file()).unwrap()).unwrap();
        assert_eq!(saved["playlist-x"], v);
        // As it always was: nothing kept for it.
        keep("playlist-x", View::default());
        assert!(!std::fs::read_to_string(file()).unwrap().contains("playlist-x"));
    }

    #[test]
    fn a_pages_key() {
        assert_eq!(key_for(Some("liked".into()), None).as_deref(), Some("liked"));
        assert_eq!(key_for(Some("home".into()), None), None);
        assert_eq!(key_for(Some("dig-00ff".into()), None), None);
        assert_eq!(key_for(None, Some("https://www.youtube.com/playlist?list=PL1")).as_deref(), Some("youtube-https://www.youtube.com/playlist?list=PL1"));
        assert_eq!(key_for(None, Some("crates:now")), None);
        assert_eq!(key_for(None, None), None);
    }

    #[test]
    fn dates_are_said_as_people_say_them() {
        let may_11_2018 = 1_526_040_000;
        assert_eq!(added_words(0, may_11_2018), "");
        let day = 86_400;
        let now = may_11_2018 + 400 * day;
        assert_eq!(added_words(may_11_2018, now), "May 11, 2018");
        assert_eq!(added_words(now - 3 * day, now), "3 days ago");
        assert_eq!(added_words(now - day, now), "Yesterday");
        assert_eq!(added_words(now, now), "Today");
        assert!(added_words(now - 7 * day, now).contains(", 2019"));
    }
}
