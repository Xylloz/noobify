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
    /// What can be a sort's second level: every column but the list's own order.
    pub const COLUMNS: [Sort; 7] = [Sort::Title, Sort::Artist, Sort::Album, Sort::Added, Sort::Duration, Sort::Platform, Sort::Played];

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

    /// The sort a word names (`title`, `Date added`, any case), for the developer
    /// switches: with `-desc` after it, the other way round.
    pub fn named(how: &str) -> Option<(Sort, bool)> {
        let (name, desc) = how.strip_suffix("-desc").map_or((how, false), |n| (n, true));
        Sort::ALL.into_iter().find(|s| format!("{s:?}").eq_ignore_ascii_case(name) || s.name().eq_ignore_ascii_case(name)).map(|s| (s, desc))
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

/// A sort's second level: what songs alike in the first are put in order by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Then {
    pub sort: Sort,
    pub desc: bool,
}

/// How one list is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub sort: Sort,
    /// The other way round from the sort's first way (see `Sort::way`).
    pub desc: bool,
    /// What songs alike in `sort` are put in order by, when asked. Never with the
    /// list's own order, and never the same column as `sort` (every way this is set
    /// keeps both true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Then>,
    /// A song to a line, small covers or none.
    pub compact: bool,
    pub only: Only,
}

impl View {
    /// The second level as it counts: none for the list's own order, none for the
    /// column already sorted by.
    pub fn second(&self) -> Option<Then> {
        self.then.filter(|t| self.sort != Sort::Own && t.sort != Sort::Own && t.sort != self.sort)
    }

    /// A column's header clicked: sorted by it, then the other way, then the list's
    /// own order again. The second level stays, unless it is this very column, or the
    /// list is back in its own order (which has none).
    pub fn clicked(&mut self, sort: Sort) {
        if self.sort != sort {
            (self.sort, self.desc) = (sort, false);
        } else if !self.desc {
            self.desc = true;
        } else {
            (self.sort, self.desc) = (Sort::Own, false);
        }
        self.then = self.second();
    }

    /// A column's header clicked with Shift: that column as the second level, then
    /// the other way, then no second level. The first column's own header, and any
    /// header while the list is in its own order, is a plain click.
    pub fn clicked_then(&mut self, sort: Sort) {
        if self.sort == Sort::Own || self.sort == sort {
            return self.clicked(sort);
        }
        self.then = match self.second() {
            Some(t) if t.sort == sort && !t.desc => Some(Then { sort, desc: true }),
            Some(t) if t.sort == sort => None,
            _ => Some(Then { sort, desc: false }),
        };
    }

    /// A sort picked from the menu: the one already on turns the other way. The
    /// list's own order has no second level.
    pub fn picked(&mut self, sort: Sort) {
        if self.sort == sort && sort != Sort::Own {
            self.desc = !self.desc;
        } else {
            (self.sort, self.desc) = (sort, false);
        }
        self.then = self.second();
    }

    /// A second level picked from the menu (`None`: none), on its first way. Nothing
    /// to pick for the list's own order, nor for the column already sorted by.
    pub fn picked_then(&mut self, sort: Option<Sort>) {
        self.then = sort.map(|sort| Then { sort, desc: false });
        self.then = self.second();
    }

    /// The second level turned the other way.
    pub fn turned_then(&mut self) {
        if let Some(t) = self.second() {
            self.then = Some(Then { desc: !t.desc, ..t });
        }
    }

    /// Albums by artist, in one click: by artist, then by album, both A to Z.
    pub fn album_by_artist(&mut self) {
        (self.sort, self.desc, self.then) = (Sort::Artist, false, Some(Then { sort: Sort::Album, desc: false }));
    }

    /// Whether the list is in order by artist then album, both A to Z.
    pub fn is_album_by_artist(&self) -> bool {
        let mut by = *self;
        by.album_by_artist();
        (self.sort, self.desc, self.second()) == (by.sort, by.desc, by.then)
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

/// One thing a song is compared by. A sort is a run of these (see `chain`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Title,
    /// The song's first credited artist alone (see `lead_artist`).
    Artist,
    Album,
    /// Who an album is by: the artist, but only for a song that has an album (without
    /// one, an album sort has nothing to go by).
    AlbumArtist,
    /// Which release it is on: same-named albums by other artists, or reissues, apart.
    Release,
    /// Which disc of it. The one part no sort turns round: a disc is read forward.
    Disc,
    Added,
    Duration,
    Platform,
    Played,
}

/// Who a song is by for the sorts: its first credited artist, else the first of the
/// names its artists line says (so "Kanye West, Kid Cudi" files with Kanye West).
fn lead_artist(t: &Track) -> &str {
    t.credits.first().map(|c| c.0.trim()).filter(|n| !n.is_empty()).unwrap_or_else(|| t.artists.split(',').next().unwrap_or_default().trim())
}

/// Whether a song names an album.
fn albumed(t: &Track) -> bool {
    !t.album.trim().is_empty()
}

/// What `sort` goes by, in order, turned round by `desc` (but for the disc). An artist
/// is kept with their albums, an album with who it is by, and the discs of one are
/// read forward whichever way the albums go.
fn chain(sort: Sort, desc: bool) -> Vec<(Part, bool)> {
    let parts: &[Part] = match sort {
        Sort::Own => &[],
        Sort::Title => &[Part::Title],
        Sort::Artist => &[Part::Artist, Part::Album, Part::Release, Part::Disc],
        Sort::Album => &[Part::Album, Part::AlbumArtist, Part::Release, Part::Disc],
        Sort::Added => &[Part::Added],
        Sort::Duration => &[Part::Duration],
        Sort::Platform => &[Part::Platform],
        Sort::Played => &[Part::Played],
    };
    parts.iter().map(|&p| (p, desc && p != Part::Disc)).collect()
}

/// Everything a view puts a list in order by, first to last. Without a second level,
/// the first column's whole run. With one: what makes the first column's groups (an
/// artist; an album with who it is by), then the second column's whole run, then what
/// is left of the first's (where it puts apart songs the second left alike: the albums
/// under an artist).
fn order_by(view: &View) -> Vec<(Part, bool)> {
    let first = chain(view.sort, view.desc);
    let mut all = Vec::new();
    if let Some(then) = view.second() {
        let groups = match (view.sort, then.sort) {
            (Sort::Artist, _) => 1,
            (Sort::Album, Sort::Artist) => 1,
            (Sort::Album, _) => 3,
            _ => first.len(),
        };
        all.extend_from_slice(&first[..groups]);
        all.extend(chain(then.sort, then.desc));
    }
    all.extend(first);
    let mut seen = Vec::new();
    all.retain(|&(part, _)| {
        let fresh = !seen.contains(&part);
        seen.push(part);
        fresh
    });
    all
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
    let order = order_by(view);
    let by = |part: Part, t: &Track| -> Option<By> {
        let words = |s: &str| Some(By::Words(s.trim().to_lowercase())).filter(|w| *w != By::Words(String::new()));
        match part {
            Part::Title => words(&t.name),
            Part::Artist => words(lead_artist(t)),
            Part::Album => words(&t.album),
            Part::AlbumArtist => words(lead_artist(t)).filter(|_| albumed(t)),
            // (A release and a disc are of an album: with none, they are nothing to go by.)
            Part::Release => words(&t.album_id).filter(|_| albumed(t)),
            Part::Disc => t.disc.filter(|_| albumed(t)).map(|d| By::Number(u64::from(d))),
            Part::Platform => Some(By::Words(Place::of(&t.uri).name().to_owned())),
            Part::Added => Some(By::Number(t.added_at)).filter(|_| t.added_at > 0),
            Part::Duration => Some(By::Number(t.duration_ms as u64)).filter(|_| t.duration_ms > 0),
            // (Its first way is the last played first.)
            Part::Played => facts.played(t).map(|at| By::Number(u64::MAX - at)),
        }
    };
    let mut keyed: Vec<(Vec<Option<By>>, usize)> = shown.iter().map(|&i| (order.iter().map(|&(part, _)| by(part, &tracks[i])).collect(), i)).collect();
    // (Stable: songs alike stay in the list's order, whichever way it goes.)
    keyed.sort_by(|(a, _), (b, _)| {
        for (k, &(_, desc)) in order.iter().enumerate() {
            let way = match (&a[k], &b[k]) {
                (Some(a), Some(b)) => if desc { b.cmp(a) } else { a.cmp(b) },
                (a, b) => b.is_some().cmp(&a.is_some()),
            };
            if way != std::cmp::Ordering::Equal {
                return way;
            }
        }
        std::cmp::Ordering::Equal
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
    from: (Vec<usize>, (u64, usize), Sort, bool, Option<Then>, Only, Option<u64>, u64),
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
        let from = (shown, (stamp(tracks), tracks.len()), view.sort, view.desc, view.second(), view.only, latest, facts_tick(&view.only, crate::now_secs()));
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
        let v = View { sort: Sort::Added, desc: true, then: None, compact: true, only: Only { places: Place::YouTube.bit(), unplayed: true, ..Default::default() } };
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
    /// A song as the multi-column sorts see it: who it is by (its credits, and the
    /// artists line they make), which album and release, which disc.
    fn cut(name: &str, credits: &[&str], album: &str, album_id: &str, disc: Option<u8>) -> Track {
        Track { uri: "spotify:track:x".into(), name: name.into(), artists: credits.join(", "), credits: credits.iter().map(|c| ((*c).to_owned(), String::new())).collect(), album: album.into(), album_id: album_id.into(), disc, ..Default::default() }
    }

    fn names(tracks: &[Track], view: View) -> Vec<String> {
        let mut shown: Vec<usize> = (0..tracks.len()).collect();
        arrange(tracks, &mut shown, &view, &none());
        shown.iter().map(|&i| tracks[i].name.clone()).collect()
    }

    fn pair(sort: Sort, desc: bool, then: Sort, then_desc: bool) -> View {
        View { sort, desc, then: Some(Then { sort: then, desc: then_desc }), ..Default::default() }
    }

    /// Kanye West on his own and with others, and Kid Cudi, mixed up in the list.
    fn kanye() -> Vec<Track> {
        vec![
            cut("Welcome to Heartbreak", &["Kanye West", "Kid Cudi"], "808s & Heartbreak", "hb", None),
            cut("Pursuit of Happiness", &["Kid Cudi", "MGMT", "Ratatat"], "Man on the Moon", "motm", None),
            cut("Stronger", &["Kanye West"], "Graduation", "gr", None),
            cut("Heartless", &["Kanye West"], "808s & Heartbreak", "hb", None),
            cut("Day 'n' Nite", &["Kid Cudi"], "Man on the Moon", "motm", None),
            cut("Good Life", &["Kanye West", "T-Pain"], "Graduation", "gr", None),
            cut("Through the Wire", &["Kanye West"], "The College Dropout", "cd", None),
        ]
    }

    #[test]
    fn an_artist_sorts_by_who_is_first_credited_so_guests_never_split_an_album() {
        let got = names(&kanye(), by(Sort::Artist, false));
        // Kanye West's albums (a guest on a song doesn't move it away from them), each
        // in the songs' own order; then Kid Cudi's.
        assert_eq!(got, ["Welcome to Heartbreak", "Heartless", "Stronger", "Good Life", "Through the Wire", "Pursuit of Happiness", "Day 'n' Nite"]);
        // No credits listed: the first name of the artists line is who it is by.
        let mut bare = kanye();
        for t in &mut bare {
            t.credits.clear();
        }
        assert_eq!(names(&bare, by(Sort::Artist, false)), got);
    }

    #[test]
    fn albums_of_one_name_never_interleave_whoever_they_are_by() {
        // Two "Greatest Hits" by different artists, and two editions of one artist's.
        let hits = vec![
            cut("Bohemian Rhapsody", &["Queen"], "Greatest Hits", "queen-uk", Some(1)),
            cut("Dancing Queen", &["ABBA"], "Greatest Hits", "abba", Some(1)),
            cut("Don't Stop Me Now", &["Queen"], "Greatest Hits", "queen-us", Some(1)),
            cut("Fernando", &["ABBA"], "Greatest Hits", "abba", Some(1)),
            cut("Under Pressure", &["Queen"], "Greatest Hits", "queen-uk", Some(1)),
            cut("Radio Ga Ga", &["Queen"], "Greatest Hits", "queen-us", Some(1)),
        ];
        let want = ["Dancing Queen", "Fernando", "Bohemian Rhapsody", "Under Pressure", "Don't Stop Me Now", "Radio Ga Ga"];
        assert_eq!(names(&hits, by(Sort::Album, false)), want);
        // Artists never named (a compilation's tags), same name, told apart by release alone.
        let mut nameless = hits.clone();
        for t in &mut nameless {
            t.credits.clear();
            t.artists.clear();
        }
        assert_eq!(names(&nameless, by(Sort::Album, false)), ["Dancing Queen", "Fernando", "Bohemian Rhapsody", "Under Pressure", "Don't Stop Me Now", "Radio Ga Ga"]);
        // Turned round: the albums go the other way; each is whole, its songs forward.
        assert_eq!(names(&hits, by(Sort::Album, true)), ["Don't Stop Me Now", "Radio Ga Ga", "Bohemian Rhapsody", "Under Pressure", "Dancing Queen", "Fernando"]);
    }

    #[test]
    fn z_to_a_turns_artists_and_albums_round_but_never_the_songs_of_an_album() {
        let list = vec![
            cut("a2", &["Amy"], "First", "f", Some(1)),
            cut("z1", &["Zed"], "Last", "l", Some(1)),
            cut("a-disc2", &["Amy"], "First", "f", Some(2)),
            cut("a1", &["Amy"], "First", "f", Some(1)),
            cut("b1", &["Amy"], "Second", "s", Some(1)),
            cut("z2", &["Zed"], "Last", "l", Some(1)),
            cut("b2", &["Amy"], "Second", "s", Some(1)),
        ];
        // A to Z: Amy's albums, their discs and songs forward; Zed.
        assert_eq!(names(&list, by(Sort::Artist, false)), ["a2", "a1", "a-disc2", "b1", "b2", "z1", "z2"]);
        // Z to A: Zed, then Amy's albums from the last, still disc 1 then disc 2 and
        // each song where the list had it.
        assert_eq!(names(&list, by(Sort::Artist, true)), ["z1", "z2", "b1", "b2", "a2", "a1", "a-disc2"]);
        // The same by album (First, Last, Second): albums turned round, their songs not.
        assert_eq!(names(&list, by(Sort::Album, false)), ["a2", "a1", "a-disc2", "z1", "z2", "b1", "b2"]);
        assert_eq!(names(&list, by(Sort::Album, true)), ["b1", "b2", "z1", "z2", "a2", "a1", "a-disc2"]);
        // A second level has a way of its own: artists Z to A, their albums A to Z.
        assert_eq!(names(&list, pair(Sort::Artist, true, Sort::Album, false)), ["z1", "z2", "a2", "a1", "a-disc2", "b1", "b2"]);
    }

    #[test]
    fn songs_without_an_album_go_to_the_tail_of_their_artists_block() {
        let list = vec![
            cut("loose", &["Amy"], "", "", None),
            cut("a1", &["Amy"], "Album", "al", None),
            cut("z-loose", &["Zed"], "  ", "", None),
            cut("z1", &["Zed"], "Zed's", "zs", None),
            cut("a2", &["Amy"], "Album", "al", None),
            cut("loose too", &["Amy"], "", "", None),
        ];
        for desc in [false, true] {
            let got = names(&list, by(Sort::Artist, desc));
            let (amy, zed) = (["a1", "a2", "loose", "loose too"], ["z1", "z-loose"]);
            let want: Vec<&str> = if desc { zed.iter().chain(&amy).copied().collect() } else { amy.iter().chain(&zed).copied().collect() };
            assert_eq!(got, want, "desc {desc}");
        }
        // With albums the second level, turned either way, they are still last.
        assert_eq!(names(&list, pair(Sort::Artist, false, Sort::Album, true))[..4], ["a1", "a2", "loose", "loose too"]);
    }

    #[test]
    fn any_two_columns_make_a_pair_and_the_second_orders_only_what_the_first_leaves_alike() {
        let song = |name: &str, uri: &str, by: &str, album: &str, added_at: u64| Track { uri: uri.into(), name: name.into(), artists: by.into(), credits: vec![(by.into(), String::new())], album: album.into(), added_at, ..Default::default() };
        let list = vec![
            song("sz", "spotify:track:1", "Zed", "B", 100),
            song("ya", "youtube:abcdefghijk", "Amy", "A", 200),
            song("sa", "spotify:track:2", "Amy", "B", 200),
            song("yz", "youtube:bcdefghijkl", "Zed", "A", 100),
            song("sa2", "spotify:track:3", "Amy", "A", 100),
        ];
        // Platform, then artist (an artist's albums as ever): Spotify's, then YouTube's.
        assert_eq!(names(&list, pair(Sort::Platform, false, Sort::Artist, false)), ["sa2", "sa", "sz", "ya", "yz"]);
        assert_eq!(names(&list, pair(Sort::Platform, false, Sort::Artist, true)), ["sz", "sa", "sa2", "yz", "ya"]);
        assert_eq!(names(&list, pair(Sort::Platform, true, Sort::Artist, false)), ["ya", "yz", "sa2", "sa", "sz"]);
        // Date added, then album: oldest first, within a day by album (and who by).
        assert_eq!(names(&list, pair(Sort::Added, false, Sort::Album, false)), ["sa2", "yz", "sz", "ya", "sa"]);
        assert_eq!(names(&list, pair(Sort::Added, false, Sort::Album, true)), ["sz", "yz", "sa2", "sa", "ya"]);
        // Every ordered pair of columns is a pair that keeps every song once.
        for first in Sort::COLUMNS {
            for second in Sort::COLUMNS.into_iter().filter(|s| *s != first) {
                let got = names(&list, pair(first, false, second, true));
                let mut sorted = got.clone();
                sorted.sort();
                assert_eq!(sorted, ["sa", "sa2", "sz", "ya", "yz"].map(String::from), "{first:?} then {second:?}");
            }
        }
        // The same column twice is one sort; the list's own order has no second.
        assert_eq!(names(&list, pair(Sort::Title, false, Sort::Title, true)), names(&list, by(Sort::Title, false)));
        assert_eq!(names(&list, pair(Sort::Own, false, Sort::Title, false)), names(&list, by(Sort::Own, false)));
    }

    #[test]
    fn the_headers_and_the_menu_set_the_first_and_second_sort() {
        let then = |v: &View| v.then.map(|t| (t.sort, t.desc));
        let mut v = View::default();
        // A plain click: the first sort; a second plain click turns it, a third ends it.
        v.clicked(Sort::Artist);
        v.clicked_then(Sort::Album);
        assert_eq!((v.sort, v.desc, then(&v)), (Sort::Artist, false, Some((Sort::Album, false))));
        // Shift+click on the second: Z to A, then none.
        v.clicked_then(Sort::Album);
        assert_eq!(then(&v), Some((Sort::Album, true)));
        v.clicked_then(Sort::Album);
        assert_eq!(then(&v), None);
        // Another header with Shift replaces the second.
        v.clicked_then(Sort::Album);
        v.clicked_then(Sort::Added);
        assert_eq!(then(&v), Some((Sort::Added, false)));
        // A plain click on a column that is not the second keeps it; on the second, clears it.
        v.clicked(Sort::Title);
        assert_eq!((v.sort, then(&v)), (Sort::Title, Some((Sort::Added, false))));
        v.clicked(Sort::Added);
        assert_eq!((v.sort, v.desc, then(&v)), (Sort::Added, false, None));
        // Shift+click on the first's own header is a plain click; with no first sort it sets one.
        v.clicked_then(Sort::Added);
        assert_eq!((v.sort, v.desc), (Sort::Added, true));
        v.clicked_then(Sort::Added);
        assert_eq!(v.sort, Sort::Own);
        v.clicked_then(Sort::Title);
        assert_eq!((v.sort, then(&v)), (Sort::Title, None));
        // The first turned round keeps the second; the menu: Custom order clears it.
        v.clicked_then(Sort::Duration);
        v.clicked(Sort::Title);
        assert_eq!((v.sort, v.desc, then(&v)), (Sort::Title, true, Some((Sort::Duration, false))));
        v.picked(Sort::Own);
        assert_eq!((v.sort, v.desc, v.then), (Sort::Own, false, None));
        // ... and the header cycle back to it does too.
        v.picked(Sort::Title);
        v.picked_then(Some(Sort::Album));
        v.clicked(Sort::Title);
        v.clicked(Sort::Title);
        assert_eq!((v.sort, v.then), (Sort::Own, None));
        // The menu's second: pick, turn round, none; never the first column or Custom order.
        v.picked(Sort::Artist);
        v.picked_then(Some(Sort::Artist));
        assert_eq!(v.then, None);
        v.picked_then(Some(Sort::Own));
        assert_eq!(v.then, None);
        v.picked_then(Some(Sort::Duration));
        v.turned_then();
        assert_eq!(then(&v), Some((Sort::Duration, true)));
        v.picked(Sort::Duration);
        assert_eq!((v.sort, v.then), (Sort::Duration, None));
        // Albums by artist, in one click, from anywhere; from where it is, nothing changes.
        v.album_by_artist();
        assert!(v.is_album_by_artist() && (v.sort, v.desc, then(&v)) == (Sort::Artist, false, Some((Sort::Album, false))));
        assert!(!View::default().is_album_by_artist() && !by(Sort::Artist, false).is_album_by_artist());
        // A second level in a file that has none for the first (a stray one) counts for nothing.
        let stray = View { sort: Sort::Own, then: Some(Then { sort: Sort::Title, desc: false }), ..Default::default() };
        assert_eq!(stray.second(), None);
    }

    #[test]
    fn a_second_sort_is_arranged_again_when_it_changes() {
        let tracks = kanye();
        let mut kept = Arranged::default();
        let all: Vec<usize> = (0..tracks.len()).collect();
        let first = kept.of(&tracks, all.clone(), &by(Sort::Artist, false), None);
        let then_title = kept.of(&tracks, all.clone(), &pair(Sort::Artist, false, Sort::Title, false), None);
        assert_ne!(first, then_title);
        assert_eq!(kept.of(&tracks, all, &by(Sort::Artist, false), None), first);
    }

    #[test]
    fn albums_by_artist_play_in_the_order_shown() {
        let tracks = kanye();
        let mut view = View::default();
        view.album_by_artist();
        let mut shown: Vec<usize> = (0..tracks.len()).collect();
        arrange(&tracks, &mut shown, &view, &none());
        // Pressing play on "Good Life" (the sixth in the list): what is shown, from there.
        let (songs, at) = queue(&tracks, &shown, 5);
        let played: Vec<&str> = songs.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(played, ["Welcome to Heartbreak", "Heartless", "Stronger", "Good Life", "Through the Wire", "Pursuit of Happiness", "Day 'n' Nite"]);
        assert_eq!(played[at], "Good Life");
        // And its own pair, with albums turned round, plays that way.
        let mut shown: Vec<usize> = (0..tracks.len()).collect();
        arrange(&tracks, &mut shown, &pair(Sort::Artist, false, Sort::Album, true), &none());
        let (songs, _) = queue(&tracks, &shown, 0);
        assert_eq!(songs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>()[..5], ["Through the Wire", "Stronger", "Good Life", "Welcome to Heartbreak", "Heartless"]);
    }

    #[test]
    fn a_two_level_sort_is_kept_for_its_playlist_and_older_files_load_whole() {
        crate::store::test_profile();
        // A file as it was before there was a second level, whole and in its first
        // short form (a field it never had is what the view falls back on).
        fn legacy_file() -> std::path::PathBuf {
            crate::config::dir().join("list-views-legacy-test.json")
        }
        static LEGACY: crate::store::Store<HashMap<String, View>> = crate::store::Store::new(legacy_file, "the legacy list views");
        let old = r#"{"liked":{"sort":"Added","desc":true,"compact":true,"only":{"places":2,"downloaded":false,"video":false,"unplayed":true}},"own:1":{"sort":"Title"},"yt":{"desc":true}}"#;
        std::fs::create_dir_all(legacy_file().parent().unwrap()).unwrap();
        std::fs::write(legacy_file(), old).unwrap();
        let liked = View { sort: Sort::Added, desc: true, compact: true, only: Only { places: 2, unplayed: true, ..Default::default() }, ..Default::default() };
        LEGACY.read(|all| {
            assert_eq!(all["liked"], liked);
            assert_eq!(all["own:1"], View { sort: Sort::Title, ..Default::default() });
            assert_eq!(all["yt"], View { desc: true, ..Default::default() });
            assert!(all.values().all(|v| v.then.is_none()));
        });
        // Another page given two levels and written: the old ones come back as they were,
        // and none of them gains a second level in the file.
        let two = pair(Sort::Artist, false, Sort::Album, true);
        LEGACY.edit(|all| {
            all.insert("lib".into(), two);
        });
        let written = std::fs::read_to_string(legacy_file()).unwrap();
        let back: HashMap<String, View> = serde_json::from_str(&written).unwrap();
        assert_eq!((back["liked"], back["own:1"], back["yt"], back["lib"]), (liked, View { sort: Sort::Title, ..Default::default() }, View { desc: true, ..Default::default() }, two));
        let raw: serde_json::Value = serde_json::from_str(&written).unwrap();
        assert!(raw["lib"].get("then").is_some());
        assert!(["liked", "own:1", "yt"].iter().all(|k| raw[k].get("then").is_none()), "{written}");
        let _ = std::fs::remove_file(legacy_file());

        // Each playlist keeps its own pair, read back from the file as at the next start.
        let (a, b, c) = (pair(Sort::Platform, true, Sort::Artist, false), pair(Sort::Added, false, Sort::Album, true), by(Sort::Title, false));
        for (key, v) in [("ms-a", a), ("ms-b", b), ("ms-c", c)] {
            keep(key, v);
        }
        assert_eq!((view("ms-a"), view("ms-b"), view("ms-c")), (a, b, c));
        let saved: HashMap<String, View> = serde_json::from_str(&std::fs::read_to_string(file()).unwrap()).unwrap();
        assert_eq!((saved["ms-a"], saved["ms-b"], saved["ms-c"]), (a, b, c));
        let raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file()).unwrap()).unwrap();
        assert!(raw["ms-c"].get("then").is_none() && raw["ms-a"]["then"]["sort"] == "Artist");
        // A pair given up is a single sort again.
        let mut one = a;
        one.picked_then(None);
        keep("ms-a", one);
        assert_eq!(view("ms-a"), one);
        for key in ["ms-a", "ms-b", "ms-c"] {
            keep(key, View::default());
        }
    }
}
