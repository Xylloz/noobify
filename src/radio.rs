//! Song radio and artist radio: songs like one song (or one artist), whatever it
//! plays from. Found the way For You, the Dig and Up next find theirs: what Last.fm's
//! listeners play alongside it, what YouTube plays after it, the catalogue's station
//! for its artist and the artists next to them. Spotify's own station is one more
//! source when signed in to it, never the only one: it can answer with nothing.

use crate::api::{Card, Track};
use crate::youtube::Pace;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// How many songs a station starts with.
pub const LENGTH: usize = 50;

/// How many songs each further batch adds, as the station is scrolled to its end.
pub const BATCH: usize = 25;

/// What a station may ask of YouTube, by how fast all of noobify has been asking it
/// lately (see `share`): as many requests at most, and as many of its songs at most
/// (each one played is more asked of YouTube: its page and its audio).
///
/// - Opening, calm: 18 requests (what plays after the song, two for a song from
///   elsewhere: its upload, then what plays after that; and an upload for each of
///   Last.fm's 16 picks the catalogue does not have), its songs as many as come.
/// - Opening, busy: 6 requests, 10 of its songs.
/// - A further batch, calm: 6 requests, 8 of its 25 songs. Busy: 2 and 3.
/// - Hot (near YouTube's limit, or it limits noobify): nothing, opening or not. The
///   station goes on from the catalogue, SoundCloud and Last.fm's picks (and
///   Spotify's station, when signed in).
///
/// There is no cap on a station as such: one opened again tomorrow, or scrolled for
/// an hour while noobify is otherwise quiet, asks as one just opened would. What keeps
/// the listener from being limited is the pace of everything together, and the
/// spacing of long runs of batches (see `steady`).
fn allowance(pace: Pace, opening: bool) -> (usize, usize) {
    match (pace, opening) {
        (Pace::Calm, true) => (18, usize::MAX),
        (Pace::Busy, true) => (6, 10),
        (Pace::Calm, false) => (6, 8),
        (Pace::Busy, false) => (2, 3),
        (Pace::Hot, _) => (0, 0),
    }
}

/// How hard YouTube is being asked just now, by everything in noobify together: the
/// songs started (`youtube::pace`) and the lookups made (`youtube::lookup_pace`),
/// whichever is the faster; hot while YouTube limits noobify.
fn share() -> Pace {
    if crate::youtube::refused() {
        return Pace::Hot;
    }
    crate::youtube::pace().max(crate::youtube::lookup_pace())
}

/// No artist comes back within this many songs.
const STRETCH: usize = 8;

/// A song radio gives the seed's artist every seventh song at most, six in all: it
/// is about songs like this one, not more of the same artist.
const SONG_OWN: (usize, usize) = (7, 6);

/// An artist radio is theirs more: every third song, as many as there are.
const ARTIST_OWN: (usize, usize) = (3, LENGTH);

/// A list's radio, when one artist has most of the list (an album, say): theirs every
/// fifth song at most, ten in all. It is about the list's sound and the artists near
/// it, not the list again.
const LIST_OWN: (usize, usize) = (5, 10);

/// How many of Last.fm's picks around a song are made playable: for a song's or an
/// artist's radio, and for each of a list radio's seeds (there are `LIST_SEEDS`).
const PICKS: usize = 16;
const LIST_PICKS: usize = 8;

/// How many of a list's songs its radio is found around.
const LIST_SEEDS: usize = 4;

/// What was found around a seed, before it is put in order.
#[derive(Default)]
pub struct Found {
    /// Songs like the seed, a list per source, each closest first.
    pub similar: Vec<Vec<Track>>,
    /// More by the seed's own artist.
    pub own: Vec<Track>,
}

/// The lead artist, boiled down: "2Pac ft. Dr. Dre" and "2Pac" are one artist, and so
/// are "Snoop Dogg" and the channel "SnoopDoggTV" (as `dig::radio` tells them).
/// But "Earth" is not "Earth, Wind & Fire" (see `catalog::one_artist`).
fn who(t: &Track) -> Vec<String> {
    crate::catalog::by(t)
}

fn same(a: &[String], b: &[String]) -> bool {
    crate::catalog::one_artist(a, b)
}

/// One song, whichever upload or record of it: its artist and title. The artist is
/// the shortest reading of the credit, which a record and an upload of it share.
fn song_of(t: &Track) -> String {
    let (artist, title, _) = crate::lyrics::wanted(t);
    format!("{}|{}", crate::catalog::readings(&artist).pop().unwrap_or_default(), crate::lyrics::norm(&title))
}

/// A song from YouTube: finding more like it, and playing it, is asking YouTube.
fn from_youtube(t: &Track) -> bool {
    t.uri.starts_with("youtube:")
}

/// Where a song on a station plays from, as a list's radio weighs it: a YouTube upload,
/// a SoundCloud one, or a record (the catalogue's, Spotify's, or a file here).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    YouTube,
    SoundCloud,
    Record,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::YouTube, Kind::SoundCloud, Kind::Record];

    fn of(t: &Track) -> Kind {
        if from_youtube(t) {
            Kind::YouTube
        } else if crate::youtube::is_sound(&t.uri) {
            Kind::SoundCloud
        } else {
            Kind::Record
        }
    }

    fn upload(self) -> bool {
        self != Kind::Record
    }
}

/// What a list's songs play from, as shares of it (by `Kind`): its radio keeps to the
/// same. A list of YouTube's uploads (leaks, say, on no service) gets a radio of
/// uploads, not records it never had; a list half records half videos, about half of
/// each. A list of records only has none (`lean_of`): its radio goes as it always has.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Lean([f32; 3]);

/// A list's `Lean`, or none when none of it is an upload.
fn lean_of(songs: &[Track]) -> Option<Lean> {
    let songs: Vec<&Track> = songs.iter().filter(|t| !t.uri.is_empty()).collect();
    let mut n = [0usize; 3];
    for t in &songs {
        n[Kind::of(t) as usize] += 1;
    }
    if n[Kind::YouTube as usize] + n[Kind::SoundCloud as usize] == 0 {
        return None;
    }
    Some(Lean(n.map(|k| k as f32 / songs.len() as f32)))
}

impl Lean {
    /// The kinds to take the next song from, most wanted first: the one furthest behind
    /// its share of the `placed` so far (`taken` of each), then, when none of that is
    /// left to take, the nearest to what the list is. A list mostly of uploads goes on
    /// with the other platform's uploads before records; one mostly of records, the other
    /// way round.
    fn order(&self, taken: &[usize; 3], placed: usize) -> [Kind; 3] {
        let share = |k: Kind| self.0[k as usize];
        let behind = |k: Kind| share(k) * (placed + 1) as f32 - taken[k as usize] as f32;
        let uploads = share(Kind::YouTube) + share(Kind::SoundCloud);
        let near = |k: Kind| if k.upload() { uploads } else { share(Kind::Record) };
        let mut kinds = Kind::ALL;
        kinds.sort_by(|a, b| {
            // Only those with a share are behind: the rest wait as fallbacks.
            let wanted = |k: Kind| if share(k) > 0.0 { behind(k) } else { f32::MIN };
            wanted(*b).total_cmp(&wanted(*a)).then(near(*b).total_cmp(&near(*a))).then(share(*b).total_cmp(&share(*a)))
        });
        kinds
    }
}

/// The station: the seed first, then the sources taking turns, one song each, so no
/// one source decides it. No artist twice within `STRETCH` songs; the seed's artist
/// only on every `own_every`th song, `own_most` times at most; no song twice (by its
/// artist and title, so the video and the record of one song count as one). At most
/// `youtube_most` of YouTube's songs.
fn mix(seed: &Track, found: Found, own: (usize, usize), youtube_most: usize) -> Vec<Track> {
    let mut out = vec![seed.clone()];
    out.extend(mix_onto(&out, &who(seed), &[], found, own, LENGTH - 1, youtube_most, None));
    out
}

/// Up to `count` songs more for a station that has `before` (its seed first, or
/// nothing yet), by the rules of `mix` carried on from where it is: no artist again
/// within `STRETCH` of its last songs, nothing it has already nor any of `not` (a
/// list's own songs, for its radio), the `lead` artist (the seed's, a list's own if it
/// has one, or none) spaced as through the rest. At most `youtube_most` of them
/// YouTube's (see `allowance`). With a `lean` (a list's radio, see `Lean`), each song is
/// from the platform furthest behind the list's share of it, the rest as before.
fn mix_onto(before: &[Track], lead: &[String], not: &[Track], found: Found, (own_every, own_most): (usize, usize), count: usize, youtube_most: usize, lean: Option<Lean>) -> Vec<Track> {
    let first = lead;
    let mut out: Vec<Track> = before.to_vec();
    let mut songs: HashSet<String> = before.iter().chain(not).map(song_of).collect();
    let mut uris: HashSet<String> = before.iter().chain(not).map(|t| t.uri.clone()).collect();
    let mut lists: Vec<Vec<Track>> = found.similar.into_iter().filter(|l| !l.is_empty()).collect();
    let mut own = found.own;
    let now = crate::now_secs();
    for list in &mut lists {
        crate::taste::rerank(list, now);
    }
    crate::taste::rerank(&mut own, now);
    let (mut turn, mut owned, mut youtube) = (0, 0, 0);
    // Of each kind taken so far, for a `lean`: the station's songs before these count.
    let mut taken = [0usize; 3];
    for t in before {
        taken[Kind::of(t) as usize] += 1;
    }
    // Takes the first song of `list` that fits now (of `kind`, if one is wanted),
    // leaving those whose artist was heard too lately for later; songs already in go
    // for good, and so do YouTube's once its share is used.
    let take = |list: &mut Vec<Track>, out: &[Track], songs: &HashSet<String>, uris: &HashSet<String>, theirs: bool, youtube_ok: bool, kind: Option<Kind>| -> Option<Track> {
        list.retain(|t| !t.uri.is_empty() && !uris.contains(&t.uri) && !songs.contains(&song_of(t)) && (youtube_ok || !from_youtube(t)));
        let lately: Vec<Vec<String>> = out.iter().rev().take(STRETCH).map(who).collect();
        let at = list.iter().position(|t| {
            if kind.is_some_and(|k| Kind::of(t) != k) {
                return false;
            }
            let by = who(t);
            if same(&by, first) { theirs } else { !theirs && !lately.iter().any(|l| same(l, &by)) }
        })?;
        Some(list.remove(at))
    };
    while out.len() - before.len() < count {
        let theirs = own_every > 0 && !out.is_empty() && out.len() % own_every == 0 && owned < own_most;
        let youtube_ok = youtube < youtube_most;
        // Without a lean, any kind at once, as it always was; with one, the kinds in
        // the order it wants them, each tried in full before the next.
        let kinds: Vec<Option<Kind>> = match &lean {
            None => vec![None],
            Some(l) => l.order(&taken, out.len()).into_iter().map(Some).collect(),
        };
        let mut picked = None;
        for &kind in &kinds {
            if theirs {
                picked = take(&mut own, &out, &songs, &uris, true, youtube_ok, kind);
                for list in lists.iter_mut() {
                    if picked.is_some() {
                        break;
                    }
                    picked = take(list, &out, &songs, &uris, true, youtube_ok, kind);
                }
            }
            if picked.is_none() {
                for k in 0..lists.len() {
                    let i = (turn + k) % lists.len();
                    if let Some(t) = take(&mut lists[i], &out, &songs, &uris, false, youtube_ok, kind) {
                        turn = i + 1;
                        picked = Some(t);
                        break;
                    }
                }
            }
            if picked.is_some() {
                break;
            }
        }
        // Nothing else fits: the artist's own, whatever the spacing, rather than an end.
        for &kind in &kinds {
            if picked.is_some() || owned >= own_most {
                break;
            }
            picked = take(&mut own, &out, &songs, &uris, true, youtube_ok, kind);
        }
        let Some(t) = picked else { break };
        if same(&who(&t), first) {
            owned += 1;
        }
        if from_youtube(&t) {
            youtube += 1;
        }
        taken[Kind::of(&t) as usize] += 1;
        songs.insert(song_of(&t));
        uris.insert(t.uri.clone());
        out.push(t);
    }
    out.split_off(before.len())
}

/// Stations made this session, by seed: opening one again, or Try again after it
/// came up, asks nobody twice. (Nothing found is not kept.)
fn made() -> &'static Mutex<HashMap<String, Vec<Track>>> {
    static MADE: OnceLock<Mutex<HashMap<String, Vec<Track>>>> = OnceLock::new();
    MADE.get_or_init(Default::default)
}

/// The station `key` made this session, if it was, less the songs the listener turned
/// down since (see `dig::unwanted`), which a station made now would leave out too.
/// `seeded`: its first song is the one it was asked for, which stays first, as in a
/// new one (see `mix`). None when nothing is left of it but that, so it is made afresh
/// (as one that came up empty is: neither is kept).
fn kept(key: &str, seeded: bool) -> Option<Vec<Track>> {
    let kept = made().lock().unwrap().get(key).cloned()?;
    let left: Vec<Track> = kept.into_iter().enumerate().filter(|(i, t)| (seeded && *i == 0) || !crate::dig::unwanted(t)).map(|(_, t)| t).collect();
    (left.len() > seeded as usize).then_some(left)
}

/// The songs radio cards were made for, by card id, whole (a card keeps only the name,
/// the artist and the cover).
fn seeds() -> &'static Mutex<HashMap<String, Track>> {
    static SEEDS: OnceLock<Mutex<HashMap<String, Track>>> = OnceLock::new();
    SEEDS.get_or_init(Default::default)
}

/// The card that opens this song's radio.
pub fn card(t: &Track) -> Card {
    seeds().lock().unwrap().insert(t.uri.clone(), t.clone());
    Card { id: t.uri.clone(), name: format!("{} Radio", t.name), sub: t.artists.clone(), art: t.art_big.clone().or(t.art.clone()), date: String::new(), by: t.credits.clone(), added: 0, explicit: false }
}

/// The songs of the lists radio cards were made for, by card id, while known (from the
/// list's page, or fetched as its radio opened).
fn lists() -> &'static Mutex<HashMap<String, Vec<Track>>> {
    static LISTS: OnceLock<Mutex<HashMap<String, Vec<Track>>>> = OnceLock::new();
    LISTS.get_or_init(Default::default)
}

/// The card that opens a list's radio: "<List> Radio", with the list's cover. Its id
/// says which list (`radio:<kind>:<id>`), so a card kept from before still opens it.
/// `kind`: album, playlist (one made here, with files of one's own or not, or
/// Spotify's), liked (Liked Songs) or list (a Dig crate, a YouTube or SoundCloud
/// playlist: any other list of songs, by its page's link). `songs`: the list's songs,
/// when at hand.
pub fn list_card(kind: &str, id: &str, name: &str, art: Option<String>, songs: Option<&[Track]>) -> Card {
    let card = Card { id: format!("radio:{kind}:{id}"), name: format!("{name} Radio"), sub: name.to_owned(), art, date: String::new(), by: Vec::new(), added: 0, explicit: false };
    if let Some(songs) = songs {
        keep_list(&card, songs.to_vec());
    }
    card
}

/// Whether a song can be what a radio is found around: it is known by its artist and
/// its title. (A file with no tags says neither, nor does Spotify's "Local file".)
pub fn usable(t: &Track) -> bool {
    !t.uri.is_empty() && !t.name.trim().is_empty() && who(t).iter().any(|a| !a.is_empty())
}

/// Why a list's radio has nothing to start from.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Bare {
    /// No songs in it (yet).
    Empty,
    /// Songs, but none known by artist and title.
    Unknown,
    /// Its songs are still coming in (Liked Songs while the library is brought in).
    Coming,
}

/// What a list's radio can start from: `None` when one of `songs` will do (one is
/// enough), else why not. `coming`: more of the list is on the way.
pub fn bare(songs: &[Track], coming: bool) -> Option<Bare> {
    if songs.iter().any(usable) {
        None
    } else if coming {
        Some(Bare::Coming)
    } else if songs.is_empty() {
        Some(Bare::Empty)
    } else {
        Some(Bare::Unknown)
    }
}

impl Bare {
    /// What the radio page says, in two lines: what's so, and what to do about it.
    /// `name`: the list's.
    pub fn words(self, name: &str) -> (String, String) {
        match self {
            Bare::Empty => (format!("{name} has no songs yet."), "Its radio is found around the songs in it: put a few in and come back.".to_owned()),
            Bare::Unknown => (format!("None of the songs in {name} say who they're by."), "Its radio is found around songs known by their artist and title. Fill those in (Edit details, in a file's menu), or try another list's radio.".to_owned()),
            Bare::Coming => (format!("{name} is still coming in."), "Its radio is found around the songs in it, so it can start once the first of them are here. Try again in a moment.".to_owned()),
        }
    }
}

/// A list's songs, for its radio card, once fetched. Only a list a radio can start
/// from is kept: one empty, or not in yet, is fetched again when its radio is opened.
pub fn keep_list(c: &Card, songs: Vec<Track>) {
    let mut lists = lists().lock().unwrap();
    if bare(&songs, false).is_none() {
        lists.insert(c.id.clone(), songs);
    } else {
        lists.remove(&c.id);
    }
}

/// A list's songs, if known.
pub fn list_songs(c: &Card) -> Option<Vec<Track>> {
    lists().lock().unwrap().get(&c.id).cloned()
}

/// What a radio card plays songs like.
pub enum Seed {
    /// An artist, by their id (Spotify's `spotify:artist:…`, or the catalogue's) and name.
    Artist(String, String),
    Song(Track),
    /// A list of songs: its kind and id (as `list_card` has them), and its name.
    List(String, String, String),
}

/// An artist's radio card names the artist as its only credit, by the card's own id;
/// a song's credits are its artists, never the song. (Both kinds of id look alike for
/// the catalogue: `deezer:<number>`.)
pub fn seed_of(c: &Card) -> Seed {
    if let Some(list) = c.id.strip_prefix("radio:") {
        let (kind, id) = list.split_once(':').unwrap_or((list, ""));
        return Seed::List(kind.to_owned(), id.to_owned(), c.sub.clone());
    }
    let artist = c.id.strip_prefix("spotify:artist:").is_some() || (c.by.len() == 1 && c.by[0].1 == c.id);
    if artist {
        return Seed::Artist(c.id.clone(), c.sub.clone());
    }
    if let Some(t) = seeds().lock().unwrap().get(&c.id) {
        return Seed::Song(t.clone());
    }
    // A card kept from before (on Home, say): the song as far as the card tells it.
    let name = c.name.strip_suffix(" Radio").unwrap_or(&c.name).to_owned();
    let artist_id = c.by.first().map(|b| b.1.clone()).unwrap_or_default();
    Seed::Song(Track { uri: c.id.clone(), name, artists: c.sub.clone(), artist_id, credits: c.by.clone(), art: c.art.clone(), ..Default::default() })
}

/// Where a station's songs are found. `Web` asks the real ones; the tests' stand-ins
/// count what is asked.
pub trait Sources: Sync {
    /// Last.fm: songs its listeners play alongside this one, as (artist, title).
    fn similar_tracks(&self, artist: &str, title: &str) -> Vec<(String, String)>;
    /// Last.fm: artists close to this one.
    fn similar_artists(&self, artist: &str) -> Vec<String>;
    /// The catalogue's record of a song.
    fn record(&self, artist: &str, title: &str) -> Option<Track>;
    /// The catalogue's best known song of an artist, by name.
    fn best_of(&self, artist: &str) -> Option<Track>;
    /// One search of YouTube.
    fn search(&self, query: &str) -> Vec<Track>;
    /// One search of SoundCloud.
    fn search_sound(&self, query: &str) -> Vec<Track>;
    /// What plays after this song where it comes from (see `dig::similar`): one
    /// request of YouTube for a video, of SoundCloud for a SoundCloud track.
    fn after(&self, t: &Track) -> Vec<Track>;
    /// The catalogue's station for the song's artist.
    fn station_of(&self, t: &Track) -> Vec<Track>;
    /// The catalogue's more by the song's artist, and by the artists next to them.
    fn around(&self, t: &Track, turn: usize) -> (Vec<Track>, Vec<Track>);
    /// What the listener turned down, or skips every time.
    fn unwanted(&self, t: &Track) -> bool;
    /// The YouTube video a song's audio came from, as the song bank says (no request):
    /// what plays after a song from elsewhere is then asked of it without a search.
    fn matched(&self, _t: &Track) -> Option<String> {
        None
    }
}

/// The real sources.
pub struct Web;

impl Sources for Web {
    fn similar_tracks(&self, artist: &str, title: &str) -> Vec<(String, String)> {
        crate::lastfm::similar_tracks(artist, title, 16)
    }
    fn similar_artists(&self, artist: &str) -> Vec<String> {
        crate::lastfm::similar_artists(artist, 10)
    }
    fn record(&self, artist: &str, title: &str) -> Option<Track> {
        crate::catalog::find(artist, title)
    }
    fn best_of(&self, artist: &str) -> Option<Track> {
        crate::catalog::artist(artist).and_then(|c| crate::catalog::top(&c.id, 1).into_iter().next())
    }
    fn search(&self, query: &str) -> Vec<Track> {
        crate::youtube::search_counted(query).into_iter().map(|(t, _)| t).collect()
    }
    fn search_sound(&self, query: &str) -> Vec<Track> {
        crate::youtube::sound_search(query, 5).into_iter().map(|(t, _)| t).collect()
    }
    fn after(&self, t: &Track) -> Vec<Track> {
        crate::dig::similar(t)
    }
    fn station_of(&self, t: &Track) -> Vec<Track> {
        crate::catalog::station_of(t)
    }
    fn around(&self, t: &Track, turn: usize) -> (Vec<Track>, Vec<Track>) {
        crate::catalog::around(t, turn)
    }
    fn unwanted(&self, t: &Track) -> bool {
        crate::dig::unwanted(t)
    }
    fn matched(&self, t: &Track) -> Option<String> {
        crate::youtube::matched_id(t).filter(|id| !id.starts_with("soundcloud:"))
    }
}

/// How many requests of YouTube a station may still make finding songs. Each is
/// taken before it is made, so however the lookups run side by side, no more are made.
struct Asks(AtomicUsize);

impl Asks {
    fn new(most: usize) -> Self {
        Self(AtomicUsize::new(most))
    }

    fn take(&self) -> bool {
        self.take_n(1)
    }

    /// `n` at once, or none if fewer are left.
    fn take_n(&self, n: usize) -> bool {
        self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(n)).is_ok()
    }

    fn left(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// Runs `jobs` at most eight at a time, each answer in its place.
fn some_at_a_time<T: Send>(jobs: Vec<Box<dyn FnOnce() -> T + Send + '_>>) -> Vec<T> {
    let mut out = Vec::new();
    let mut jobs = jobs.into_iter().peekable();
    while jobs.peek().is_some() {
        let batch: Vec<_> = jobs.by_ref().take(8).collect();
        crate::pool::scope(|s| {
            let running: Vec<_> = batch.into_iter().map(|job| s.spawn(job)).collect();
            out.extend(running.into_iter().filter_map(|j| j.join().ok()));
        });
    }
    out
}

/// A song known by artist and title and not in the catalogue, made playable: its
/// upload on YouTube when the station may ask YouTube for it (`ask`), or else on
/// SoundCloud (by the same artist, so a search's nearest miss does not pass for it).
fn uploaded(src: &impl Sources, ask: bool, artist: &str, title: &str) -> Option<Track> {
    let query = format!("{artist} {title}");
    if ask {
        return src.search(&query).into_iter().next();
    }
    let want = crate::catalog::readings(artist);
    src.search_sound(&query).into_iter().find(|t| same(&who(t), &want))
}

/// Everything found around `seed`: Last.fm's listeners' picks, what YouTube plays
/// after it (after its upload, for a song from elsewhere), the catalogue's station
/// for its artist and the artists next to them, and `station` (Spotify's, when there
/// is one to ask). At most eight lookups at once, and no more of YouTube than `asks`
/// has left: without it, the picks are found in the catalogue and on SoundCloud, and
/// only a SoundCloud song has what plays after it asked. `picks`: how many of Last.fm's
/// to make playable.
fn gather(src: &impl Sources, seed: &Track, station: &(dyn Fn() -> Vec<Track> + Sync), asks: &Asks, turn: usize, picks: usize) -> Found {
    gather_with_mods(src, seed, &[], station, asks, turn, picks)
}

fn gather_with_mods(src: &impl Sources, seed: &Track, extra_mods: &[&str], station: &(dyn Fn() -> Vec<Track> + Sync), asks: &Asks, turn: usize, picks: usize) -> Found {
    let (artist, title, _) = crate::lyrics::wanted(seed);
    // YouTube's asks go out in a set order, never to whichever lookup gets there first
    // (which made the same answers give a different station from run to run): what
    // YouTube plays after the seed first, then Last.fm's picks the catalogue lacks, in
    // their order. A song from elsewhere takes two (its upload, then what plays after
    // it) or none, as the one alone would find nothing to play.
    let sound = crate::youtube::is_sound(&seed.uri);
    let video = crate::youtube::is_video(&seed.uri);
    // A song from elsewhere played here before: the video its audio came from is
    // known, so what plays after it takes one ask, not a search first.
    let matched = if sound || video { None } else { src.matched(seed) };
    let after_asked = sound || asks.take_n(if video || matched.is_some() { 1 } else { 2 });
    let (listeners, after, catalogue, (own, adjacent), spotify) = crate::pool::scope(|s| {
        let listeners = s.spawn(|| {
            let pairs = src.similar_tracks(&artist, &title);
            let mut pairs: Vec<(String, String)> = if pairs.is_empty() {
                // Not known there as a song: the best known song of each similar artist.
                src.similar_artists(&artist).into_iter().map(|a| (a, String::new())).collect()
            } else {
                pairs
            };
            pairs.truncate(picks);
            // The catalogue's records first, side by side; then YouTube's asks for
            // those it hasn't, in order; then their uploads, side by side.
            let jobs: Vec<Box<dyn FnOnce() -> (usize, Option<Track>) + Send>> = pairs
                .iter()
                .enumerate()
                .map(|(i, (a, t))| -> Box<dyn FnOnce() -> (usize, Option<Track>) + Send> { Box::new(move || (i, if t.is_empty() { src.best_of(a) } else { src.record(a, t) })) })
                .collect();
            let mut found: Vec<Option<Track>> = vec![None; pairs.len()];
            for (i, t) in some_at_a_time(jobs) {
                found[i] = t;
            }
            let jobs: Vec<Box<dyn FnOnce() -> Option<Track> + Send>> = pairs
                .into_iter()
                .zip(found)
                .map(|((a, t), found)| -> Box<dyn FnOnce() -> Option<Track> + Send> {
                    if found.is_some() || t.is_empty() {
                        return Box::new(move || found);
                    }
                    let ask = asks.take();
                    Box::new(move || uploaded(src, ask, &a, &t))
                })
                .collect();
            some_at_a_time(jobs).into_iter().flatten().collect::<Vec<Track>>()
        });
        let after = s.spawn(|| {
            if !after_asked {
                return Vec::new();
            }
            if sound || video {
                return src.after(seed);
            }
            if let Some(id) = &matched {
                return src.after(&Track { uri: format!("youtube:{id}"), ..seed.clone() });
            }
            // A song from elsewhere: what YouTube plays after its upload.
            let upload = src.search(&format!("{artist} {title}")).into_iter().find(|t| same(&who(t), &who(seed)));
            upload.map(|t| src.after(&t)).unwrap_or_default()
        });
        let catalogue = s.spawn(|| src.station_of(seed));
        let around = s.spawn(|| src.around(seed, turn));
        let spotify = station();
        (listeners.join().unwrap_or_default(), after.join().unwrap_or_default(), catalogue.join().unwrap_or_default(), around.join().unwrap_or_default(), spotify)
    });
    let mut allowed_mods = crate::dig::track_modifiers(seed);
    for &m in extra_mods {
        if !allowed_mods.contains(&m) {
            allowed_mods.push(m);
        }
    }
    let keep = |list: Vec<Track>| -> Vec<Track> {
        list.into_iter().filter(|t| !src.unwanted(t) && !crate::dig::strays_modifier_allowed(&allowed_mods, t)).collect()
    };
    Found { similar: vec![keep(listeners), keep(spotify), keep(after), keep(catalogue), keep(adjacent)], own: keep(own) }
}

/// Which ten-minute stretch it is: the catalogue's neighbours move along with it.
fn now_turn() -> usize {
    crate::now_secs() as usize / 600
}

/// Songs like this one, it first: what every "Go to song radio" opens.
/// `station`: Spotify's station for it, or nothing.
pub fn song(seed: &Track, station: &(dyn Fn() -> Vec<Track> + Sync)) -> Vec<Track> {
    let key = format!("song {}", seed.uri);
    if let Some(kept) = kept(&key, true) {
        return kept;
    }
    let (asks, most) = allowance(share(), true);
    let out = blended(seed, mix(seed, gather(&Web, seed, station, &Asks::new(asks), now_turn(), PICKS), SONG_OWN, most));
    if out.len() > 1 {
        made().lock().unwrap().insert(key, out.clone());
    }
    out
}

/// An artist's radio: songs like their best known (`top`, best first), with more of
/// theirs than a song's radio has. `station`: Spotify's for the artist, or nothing.
pub fn artist(id: &str, top: Vec<Track>, station: &(dyn Fn() -> Vec<Track> + Sync)) -> Vec<Track> {
    let key = format!("artist {id}");
    if let Some(kept) = kept(&key, true) {
        return kept;
    }
    let Some(seed) = top.first().cloned() else { return Vec::new() };
    let (asks, most) = allowance(share(), true);
    let mut found = gather(&Web, &seed, station, &Asks::new(asks), now_turn(), PICKS);
    // Their best known first, then the rest of what is theirs.
    let mut own: Vec<Track> = top.into_iter().skip(1).collect();
    own.append(&mut found.own);
    found.own = own;
    let out = blended(&seed, mix(&seed, found, ARTIST_OWN, most));
    if out.len() > 1 {
        made().lock().unwrap().insert(key, out.clone());
    }
    out
}

/// A station (its seed first) with the listener's share of YouTube and SoundCloud
/// uploads blended in after the seed, at no player check (see `blend`). A list's radio
/// keeps its own `Lean` instead.
fn blended(seed: &Track, station: Vec<Track>) -> Vec<Track> {
    let mut station = station;
    if station.is_empty() {
        return station;
    }
    let rest = station.split_off(1);
    station.extend(crate::blend::blend(seed, rest, crate::blend::Surface::Radio, &|_| false));
    station
}

/// How often each song was played here, by artist and title (see `song_of`).
fn played() -> HashMap<String, u32> {
    let mut out = HashMap::new();
    for p in crate::stats::load() {
        let t = Track { name: p.name, artists: p.artist, ..Default::default() };
        *out.entry(song_of(&t)).or_insert(0) += 1;
    }
    out
}

/// The artist with most of a list, if one has half of it or more (an album, an
/// artist's playlist): a list radio's own artist. Else none.
fn lead_of(songs: &[Track]) -> Vec<String> {
    let mut counts: Vec<(Vec<String>, usize)> = Vec::new();
    for by in songs.iter().map(who) {
        match counts.iter_mut().find(|(a, _)| same(a, &by)) {
            Some((_, n)) => *n += 1,
            None => counts.push((by, 1)),
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).filter(|(_, n)| n * 2 >= songs.len()).map(|(a, _)| a).unwrap_or_default()
}

/// The songs a list's radio is found around, best first: the list cut into `n` stretches
/// so they come from all through it, from each the one played most here (the first of
/// those, if none was), by an artist not picked yet while there is one.
fn list_seeds(songs: &[Track], plays: &HashMap<String, u32>, n: usize) -> Vec<Track> {
    let usable: Vec<&Track> = songs.iter().filter(|t| usable(t)).collect();
    let n = n.min(usable.len());
    let played = |t: &Track| plays.get(&song_of(t)).copied().unwrap_or(0);
    let mut out: Vec<&Track> = Vec::new();
    for k in 0..n {
        let stretch = &usable[k * usable.len() / n..(k + 1) * usable.len() / n];
        // The most played first, then in the list's order.
        let mut order: Vec<&Track> = stretch.to_vec();
        order.sort_by_key(|t| std::cmp::Reverse(played(t)));
        let unpicked: Vec<&Track> = order.into_iter().filter(|t| !out.iter().any(|o| o.uri == t.uri)).collect();
        let pick = unpicked.iter().find(|t| !out.iter().any(|o| same(&who(o), &who(t)))).or(unpicked.first()).copied();
        out.extend(pick);
    }
    out.into_iter().cloned().collect()
}

/// A list's radio: songs like a handful of its own (see `list_seeds`), none of its
/// own. Its own artist, if it has one (an album's), only now and then (`LIST_OWN`);
/// the rest from the songs and artists near it. `station`: Spotify's for a song, by
/// its uri, or nothing.
pub fn list(c: &Card, songs: &[Track], station: &(dyn Fn(&str) -> Vec<Track> + Sync)) -> Vec<Track> {
    let key = c.id.clone();
    if let Some(kept) = kept(&key, false) {
        return kept;
    }
    let title_mods = crate::dig::text_modifiers(&c.sub);
    let out = list_station_with_mods(&Web, songs, &title_mods, &played(), station, allowance(share(), true), now_turn());
    if !out.is_empty() {
        made().lock().unwrap().insert(key, out.clone());
    }
    out
}

/// `list`, from these sources, with what was played here and what YouTube may be asked.
#[cfg(test)]
fn list_station(src: &impl Sources, songs: &[Track], plays: &HashMap<String, u32>, station: &(dyn Fn(&str) -> Vec<Track> + Sync), (asks, most): (usize, usize), turn: usize) -> Vec<Track> {
    list_station_with_mods(src, songs, &[], plays, station, (asks, most), turn)
}

fn list_station_with_mods(src: &impl Sources, songs: &[Track], extra_mods: &[&str], plays: &HashMap<String, u32>, station: &(dyn Fn(&str) -> Vec<Track> + Sync), (asks, most): (usize, usize), turn: usize) -> Vec<Track> {
    let lead = lead_of(songs);
    let asks = Asks::new(asks);
    let mut found = Found::default();
    // Two seeds at a time, each at most eight lookups at once.
    for pair in list_seeds(songs, plays, LIST_SEEDS).chunks(2) {
        let arounds: Vec<Found> = crate::pool::scope(|s| {
            let jobs: Vec<_> = pair.iter().map(|seed| s.spawn(|| gather_with_mods(src, seed, extra_mods, &|| station(&seed.uri), &asks, turn, LIST_PICKS))).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect()
        });
        for (seed, around) in pair.iter().zip(arounds) {
            found.similar.extend(around.similar);
            // More by a seed's artist is the list's own artist's, or one more neighbour.
            if same(&who(seed), &lead) { found.own.extend(around.own) } else { found.similar.push(around.own) }
        }
    }
    let own = if lead.is_empty() { (0, 0) } else { LIST_OWN };
    mix_onto(&[], &lead, songs, found, own, LENGTH, most, lean_of(songs))
}

/// A station's further batches so far, this session.
#[derive(Default, Clone)]
struct Going {
    batches: usize,
    /// The songs batches were found around, so the next is found around others.
    seeded: Vec<String>,
    /// Whether it was said that YouTube's songs stop for now: said once each time
    /// they stop, not with every batch after.
    told: bool,
}

fn goings() -> &'static Mutex<HashMap<String, Going>> {
    static GOINGS: OnceLock<Mutex<HashMap<String, Going>>> = OnceLock::new();
    GOINGS.get_or_init(Default::default)
}

/// A further batch of a station.
pub struct Batch {
    pub songs: Vec<Track>,
    /// Said once, at the batch from which YouTube's songs stop for now, or from
    /// which a long run of batches is taken more slowly (see `steady`).
    pub note: Option<String>,
}

/// How a station's batches go on, by what it is of.
struct Rules<'a> {
    /// Its own artist (the seed's, or a list's if it has one), or none.
    lead: Vec<String>,
    /// How often its own artist comes (see `mix`).
    own: (usize, usize),
    /// Never on it: a list's own songs, for its radio.
    not: &'a [Track],
    /// Where it began, best first, for the batches to keep near: a list's seeds (see
    /// `list_seeds`). For a song's or an artist's radio, its own first songs.
    home: Vec<Track>,
    /// What a list's songs play from, for its radio to keep to (see `Lean`); none for a
    /// song's or an artist's radio, or a list of records.
    lean: Option<Lean>,
    /// Extra speed/pitch modifiers allowed by the list title (e.g. a "Slowed + Reverb" playlist).
    mods: Vec<&'static str>,
}

/// The songs a further batch is found around: one of those furthest out on the
/// station (in its later half), so it drifts on, and one from where it began (its first
/// songs, the closest to the seed, or a list's own), so it does not drift off
/// altogether. By different artists, neither the station's own artist nor a song a
/// batch was found around before. Without YouTube to ask, songs from elsewhere come
/// first: what plays after a video is YouTube's to say.
fn next_seeds(have: &[Track], rules: &Rules, seeded: &[String], youtube: bool) -> Vec<Track> {
    let first = &rules.lead;
    let fits = |t: &&Track| !t.uri.is_empty() && !seeded.contains(&t.uri) && !same(&who(t), first);
    let mut far: Vec<&Track> = have[have.len() / 2..].iter().rev().filter(fits).collect();
    let home = if rules.home.is_empty() { &have[1.min(have.len())..have.len().min(LENGTH)] } else { &rules.home[..] };
    let mut near: Vec<&Track> = home.iter().filter(fits).collect();
    if !youtube {
        far.sort_by_key(|t| from_youtube(t));
        near.sort_by_key(|t| from_youtube(t));
    }
    let mut out: Vec<Track> = far.first().map(|t| (*t).clone()).into_iter().collect();
    if let Some(t) = near.into_iter().find(|t| !out.iter().any(|o| o.uri == t.uri || same(&who(o), &who(t)))) {
        out.push(t.clone());
    }
    out
}

/// The next batch of a station that has `have` so far (its seed first, for a song's
/// or an artist's): about `BATCH` songs like those furthest out on it, so it drifts on
/// as a station does, by the same rules across batches, never a song it has (nor one
/// of a list's own). `station` is Spotify's for a song (by its uri), or nothing.
pub fn more(c: &Card, have: &[Track], station: &(dyn Fn(&str) -> Vec<Track> + Sync)) -> Batch {
    let list = list_songs(c).unwrap_or_default();
    let lead = || have.first().map(who).unwrap_or_default();
    let (key, rules) = match seed_of(c) {
        Seed::Artist(id, _) => (format!("artist {id}"), Rules { lead: lead(), own: ARTIST_OWN, not: &[], home: Vec::new(), lean: None, mods: Vec::new() }),
        Seed::Song(t) => (format!("song {}", t.uri), Rules { lead: lead(), own: SONG_OWN, not: &[], home: Vec::new(), lean: None, mods: crate::dig::track_modifiers(&t) }),
        Seed::List(_, _, name) => (c.id.clone(), list_rules(&list, &played(), crate::dig::text_modifiers(&name))),
    };
    // A long run of batches (scrolling on and on, here and on the Dig) asks YouTube
    // for one now and then only: the rest come from elsewhere, at once.
    let (may, slower) = crate::steady::may(crate::steady::Flow::Endless);
    let allow = Allow { pace: share(), spaced: !may, limited: crate::youtube::refused(), slower: slower.map(str::to_owned) };
    let mut going = goings().lock().unwrap().get(&key).cloned().unwrap_or_default();
    let batch = further(&Web, &mut going, have, &rules, station, allow, now_turn());
    goings().lock().unwrap().insert(key, going);
    batch
}

/// A list radio's rules: its own artist if it has one, none of its songs, and its
/// seeds to come back to.
fn list_rules<'a>(songs: &'a [Track], plays: &HashMap<String, u32>, mods: Vec<&'static str>) -> Rules<'a> {
    let lead = lead_of(songs);
    let own = if lead.is_empty() { (0, 0) } else { LIST_OWN };
    Rules { lead, own, not: songs, home: list_seeds(songs, plays, 16), lean: lean_of(songs), mods }
}

/// What a further batch may have of YouTube.
struct Allow {
    /// The pace to budget by (see `allowance`).
    pace: Pace,
    /// One of a long run of batches, between those that may ask YouTube: none of its
    /// songs, and nothing asked of it.
    spaced: bool,
    /// YouTube limits noobify.
    limited: bool,
    /// What to say, once, as a long run of batches is spaced out.
    slower: Option<String>,
}

/// `more`, from these sources and this station's batches so far.
fn further(src: &impl Sources, going: &mut Going, have: &[Track], rules: &Rules, station: &(dyn Fn(&str) -> Vec<Track> + Sync), allow: Allow, turn: usize) -> Batch {
    going.batches += 1;
    // A batch spaced out says only what `steady` has to (once for the whole run).
    // Otherwise it is said once as YouTube's songs stop, and again only after they
    // came back.
    let (asks, youtube_most) = if allow.spaced { (0, 0) } else { allowance(allow.pace, false) };
    let note = if allow.spaced {
        allow.slower
    } else {
        let stopped = asks == 0 && !going.told;
        going.told = asks == 0;
        stopped.then(|| {
            if allow.limited {
                "YouTube is limiting noobify, so this radio carries on without its songs for now".to_owned()
            } else {
                "Taking it slower to keep YouTube from limiting you: this radio carries on without its songs for a bit".to_owned()
            }
        })
    };
    let asks = Asks::new(asks);
    let mut found = Found::default();
    for seed in next_seeds(have, rules, &going.seeded, asks.left() > 0) {
        going.seeded.push(seed.uri.clone());
        let around = gather_with_mods(src, &seed, &rules.mods, &|| station(&seed.uri), &asks, turn + going.batches, PICKS);
        // What is the seed's artist's here is one more neighbour's: the station's own
        // artist is still the first's.
        found.similar.extend(around.similar);
        found.similar.push(around.own);
    }
    // Its own artist as often as through the rest of the station.
    let (own_every, own_most) = rules.own;
    let own = (own_every, (own_most * BATCH).div_ceil(LENGTH));
    Batch { songs: mix_onto(have, &rules.lead, rules.not, found, own, BATCH, youtube_most, rules.lean), note }
}

#[cfg(test)]
mod tests {
    /// A station opened again this session leaves out the songs turned down since, as
    /// a new one would; a song's or artist's keeps its first song, the one it was asked
    /// for.
    #[test]
    fn a_station_opened_again_leaves_out_what_was_turned_down_since() {
        use crate::api::{Card, Track};
        let _ = std::fs::create_dir_all(crate::config::dir());
        let t = |id: &str| Track { uri: format!("spotify:track:{id}"), name: format!("Radio Kept {id}"), artists: format!("Radio Kept {id} Band"), ..Default::default() };
        let (seed, gone, stay) = (t("RadioKeptSeed"), t("RadioKeptGone"), t("RadioKeptStay"));
        let uris = |list: Vec<Track>| list.into_iter().map(|t| t.uri).collect::<Vec<_>>();
        super::made().lock().unwrap().insert(format!("song {}", seed.uri), vec![seed.clone(), gone.clone(), stay.clone()]);
        super::made().lock().unwrap().insert("radio-kept-test-list".into(), vec![seed.clone(), gone.clone(), stay.clone()]);
        // Explicitly turned down ("Not interested"), the seed too.
        for song in [&gone, &seed] {
            for (kind, key, label) in crate::dig::song_passes(song) {
                crate::dig::pass(kind, &key, &label);
            }
        }
        assert!(crate::dig::unwanted(&gone) && crate::dig::unwanted(&seed));
        assert_eq!(uris(super::song(&seed, &Vec::new)), [seed.uri.clone(), stay.uri.clone()]);
        let card = Card { id: "radio-kept-test-list".into(), ..Default::default() };
        assert_eq!(uris(super::list(&card, &[], &|_| Vec::new())), [stay.uri.clone()]);
        // All but the seed turned down: nothing kept is left to give, so it is made
        // afresh (not asked here: `kept` alone), and Try again isn't stuck on it.
        super::made().lock().unwrap().insert("radio-kept-test-empty".into(), vec![seed.clone(), gone.clone()]);
        assert!(super::kept("radio-kept-test-empty", true).is_none());
        assert!(super::kept("radio-kept-test-empty", false).is_none());
        for song in [&seed, &gone] {
            crate::dig::unpass(Some(&song.uri));
        }
    }

    #[test]
    fn radio_filters_speed_modifiers_across_all_sources_and_allows_when_seeded() {
        struct ModFake;
        impl Sources for ModFake {
            fn similar_tracks(&self, _: &str, _: &str) -> Vec<(String, String)> { vec![] }
            fn similar_artists(&self, _: &str) -> Vec<String> { vec![] }
            fn record(&self, _: &str, _: &str) -> Option<Track> { None }
            fn best_of(&self, _: &str) -> Option<Track> { None }
            fn search(&self, _: &str) -> Vec<Track> { vec![] }
            fn search_sound(&self, _: &str) -> Vec<Track> { vec![] }
            fn after(&self, _: &Track) -> Vec<Track> {
                vec![
                    of("youtube:yt1".into(), "Good Track".into(), "ArtYT".into()),
                    of("youtube:yt2".into(), "Good Track (Nightcore)".into(), "ArtYT2".into()),
                    of("soundcloud:sc1".into(), "Flip (8D Audio)".into(), "ArtSC".into()),
                ]
            }
            fn station_of(&self, _: &Track) -> Vec<Track> {
                vec![
                    of("deezer:dz1".into(), "Clean Song".into(), "ArtDZ".into()),
                    of("deezer:dz2".into(), "Clean Song (Sped Up)".into(), "ArtDZ2".into()),
                ]
            }
            fn around(&self, _: &Track, _: usize) -> (Vec<Track>, Vec<Track>) {
                (
                    vec![of("deezer:own1".into(), "Own (Slowed + Reverb)".into(), "Seedy".into())],
                    vec![of("deezer:adj1".into(), "Adj (Pitched Up)".into(), "ArtAdj".into())],
                )
            }
            fn unwanted(&self, _: &Track) -> bool { false }
        }
        let spotify = || vec![
            of("spotify:track:sp1".into(), "Spot Clean".into(), "ArtSP".into()),
            of("spotify:track:sp2".into(), "Spot (Slowed + Reverb)".into(), "ArtSP2".into()),
        ];
        let normal = of("youtube:seed1".into(), "Normal Song".into(), "Seedy".into());
        let found = gather(&ModFake, &normal, &spotify, &Asks::new(4), 0, PICKS);
        let all: Vec<&str> = found.similar.iter().flatten().chain(&found.own).map(|t| t.uri.as_str()).collect();
        assert!(all.contains(&"spotify:track:sp1") && all.contains(&"deezer:dz1") && all.contains(&"youtube:yt1"), "{all:?}");
        for rejected in ["spotify:track:sp2", "deezer:dz2", "youtube:yt2", "soundcloud:sc1", "deezer:own1", "deezer:adj1"] {
            assert!(!all.contains(&rejected), "should filter {rejected}: {all:?}");
        }
        // When the seed (or playlist title) carries "Slowed + Reverb", slowed+reverb passes!
        let found_slow = gather_with_mods(&ModFake, &normal, &["slowed", "reverb"], &spotify, &Asks::new(4), 0, PICKS);
        let all_slow: Vec<&str> = found_slow.similar.iter().flatten().chain(&found_slow.own).map(|t| t.uri.as_str()).collect();
        assert!(all_slow.contains(&"spotify:track:sp2") && all_slow.contains(&"deezer:own1"), "{all_slow:?}");
        assert!(!all_slow.contains(&"deezer:dz2"), "sped up still filtered: {all_slow:?}");
    }

    use super::*;

    fn t(uri: &str, name: &str, by: &str) -> Track {
        Track { uri: format!("spotify:track:{uri}"), name: name.into(), artists: by.into(), credits: vec![(by.into(), String::new())], ..Default::default() }
    }

    fn by(list: &[Track]) -> Vec<&str> {
        list.iter().map(|t| t.artists.as_str()).collect()
    }

    #[test]
    fn starts_with_the_seed_and_takes_turns() {
        let seed = t("s", "Lets Groove", "Earth Wind Fire");
        let found = Found {
            similar: vec![vec![t("a1", "A1", "Alpha"), t("b1", "B1", "Bravo")], vec![t("c1", "C1", "Charlie")], vec![t("d1", "D1", "Delta")]],
            own: vec![t("o1", "September", "Earth Wind Fire")],
        };
        let out = mix(&seed, found, SONG_OWN, usize::MAX);
        // (The artist's own is not due before the seventh song: it comes here only
        // because the rest ran out first.)
        assert_eq!(by(&out), ["Earth Wind Fire", "Alpha", "Charlie", "Delta", "Bravo", "Earth Wind Fire"]);
    }

    #[test]
    fn one_song_per_artist_per_stretch() {
        let seed = t("s", "Seed", "Seedy");
        let list: Vec<Track> = (0..20).map(|i| t(&format!("x{i}"), &format!("X{i}"), if i % 2 == 0 { "Echo" } else { "Fox" })).collect();
        let others: Vec<Track> = (0..20).map(|i| t(&format!("y{i}"), &format!("Y{i}"), &format!("Artist{i}"))).collect();
        let out = mix(&seed, Found { similar: vec![list, others], own: Vec::new() }, SONG_OWN, usize::MAX);
        for (i, a) in out.iter().enumerate() {
            let near = &out[i.saturating_sub(STRETCH - 1)..i];
            assert!(!near.iter().any(|b| b.artists == a.artists), "{} came back within a stretch: {:?}", a.artists, by(&out));
        }
        assert!(out.iter().filter(|t| t.artists == "Echo").count() >= 2, "Echo comes back after a stretch");
    }

    #[test]
    fn the_seed_artist_does_not_take_over() {
        let seed = t("s", "Seed", "Mono");
        let own: Vec<Track> = (0..40).map(|i| t(&format!("o{i}"), &format!("Own {i}"), "Mono")).collect();
        let similar: Vec<Track> = (0..80).map(|i| t(&format!("n{i}"), &format!("Near {i}"), &format!("Near Artist {i}"))).collect();
        // Their songs sprinkled through the similar lists too.
        let mixed: Vec<Track> = (0..10).map(|i| t(&format!("m{i}"), &format!("Mixed {i}"), "Mono")).collect();
        let out = mix(&seed, Found { similar: vec![similar, mixed], own }, SONG_OWN, usize::MAX);
        assert_eq!(out.len(), LENGTH);
        let theirs = out.iter().filter(|t| t.artists == "Mono").count();
        assert!(theirs <= 1 + SONG_OWN.1, "{theirs} of {LENGTH} by the seed's artist");
        assert!(theirs >= 2, "known songs of theirs may come");
        // An artist radio is theirs more.
        let own: Vec<Track> = (0..40).map(|i| t(&format!("o{i}"), &format!("Own {i}"), "Mono")).collect();
        let similar: Vec<Track> = (0..80).map(|i| t(&format!("n{i}"), &format!("Near {i}"), &format!("Near Artist {i}"))).collect();
        let out = mix(&seed, Found { similar: vec![similar], own }, ARTIST_OWN, usize::MAX);
        assert!(out.iter().filter(|t| t.artists == "Mono").count() >= LENGTH / 3);
    }

    #[test]
    fn no_song_twice() {
        let seed = t("s", "Seed", "Solo");
        let a = t("a", "Same Song", "Other");
        let mut video = a.clone();
        video.uri = "youtube:abcdefghijk".into();
        let out = mix(&seed, Found { similar: vec![vec![a.clone(), seed.clone()], vec![video, a]], own: Vec::new() }, SONG_OWN, usize::MAX);
        assert_eq!(out.len(), 2, "{:?}", out.iter().map(|t| &t.uri).collect::<Vec<_>>());
    }

    #[test]
    fn nothing_found_is_just_the_seed() {
        let seed = t("s", "Seed", "Solo");
        assert_eq!(mix(&seed, Found::default(), SONG_OWN, usize::MAX).len(), 1);
    }

    #[test]
    fn cards_say_what_they_seed() {
        // An artist's card in the catalogue and a song's both have `deezer:<n>` ids.
        let artist = Card { id: "deezer:248".into(), name: "Earth, Wind & Fire Radio".into(), sub: "Earth, Wind & Fire".into(), by: vec![("Earth, Wind & Fire".into(), "deezer:248".into())], ..Default::default() };
        assert!(matches!(seed_of(&artist), Seed::Artist(id, name) if id == "deezer:248" && name == "Earth, Wind & Fire"));
        let spotify = Card { id: "spotify:artist:4QQgXkCYTt3BlENzhyNETg".into(), sub: "Earth, Wind & Fire".into(), ..Default::default() };
        assert!(matches!(seed_of(&spotify), Seed::Artist(..)));
        // A card from before this run: the song as the card tells it.
        let kept = Card { id: "deezer:487484152".into(), name: "Let's Groove Radio".into(), sub: "Earth, Wind & Fire".into(), by: vec![("Earth, Wind & Fire".into(), "deezer:248".into())], ..Default::default() };
        let Seed::Song(song) = seed_of(&kept) else { panic!("a song's card seeds a song radio") };
        assert_eq!((song.uri.as_str(), song.name.as_str(), song.artist_id.as_str()), ("deezer:487484152", "Let's Groove", "deezer:248"));
        // A card made now: the song whole.
        let local = Track { uri: "local:abc".into(), name: "Home Tape".into(), artists: "Me".into(), album: "Tapes".into(), ..Default::default() };
        let Seed::Song(song) = seed_of(&card(&local)) else { panic!() };
        assert_eq!(song.album, "Tapes");
    }

    /// Sources that make up their answers from the song asked about, so each batch's
    /// seeds bring new songs (and some the station has already), and count what they
    /// are asked of YouTube.
    #[derive(Default)]
    struct Fake {
        youtube: AtomicUsize,
        /// The video the song bank says a seed's audio came from (see `Sources::matched`).
        matched: Option<String>,
        /// Searches of YouTube, of all its asks.
        searched: AtomicUsize,
    }

    /// One of thirty artists, none's name inside another's.
    fn art(n: usize) -> String {
        format!("Art{:02}x", n % 30)
    }

    fn of(uri: String, name: String, by: String) -> Track {
        // (An uploader: the artist of an upload is its credit, as for a known one.)
        Track { uri, name, artists: by.clone(), credits: vec![(by, String::new())], uploader: "channel".into(), ..Default::default() }
    }

    fn h(s: &str) -> usize {
        s.bytes().map(usize::from).sum()
    }

    impl Sources for Fake {
        fn similar_tracks(&self, artist: &str, title: &str) -> Vec<(String, String)> {
            (0..16).map(|i| (art(h(artist) + i * 7), format!("{title}x{i}"))).collect()
        }
        fn similar_artists(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn record(&self, artist: &str, title: &str) -> Option<Track> {
            // Half are in the catalogue.
            (h(title) % 2 == 0).then(|| of(format!("deezer:{artist}{title}"), title.into(), artist.into()))
        }
        fn best_of(&self, _: &str) -> Option<Track> {
            None
        }
        fn search(&self, query: &str) -> Vec<Track> {
            self.youtube.fetch_add(1, Ordering::Relaxed);
            self.searched.fetch_add(1, Ordering::Relaxed);
            let (by, title) = query.split_once(' ').unwrap();
            vec![of(format!("youtube:{by}{title}"), title.into(), by.into())]
        }
        fn search_sound(&self, query: &str) -> Vec<Track> {
            let (by, title) = query.split_once(' ').unwrap();
            vec![of(format!("soundcloud:{by}{title}"), title.into(), by.into())]
        }
        fn matched(&self, _: &Track) -> Option<String> {
            self.matched.clone()
        }
        fn after(&self, t: &Track) -> Vec<Track> {
            let place = if crate::youtube::is_video(&t.uri) {
                self.youtube.fetch_add(1, Ordering::Relaxed);
                "youtube"
            } else {
                "soundcloud"
            };
            (0..10).map(|i| of(format!("{place}:after{}{i}", t.name), format!("{}y{i}", t.name), art(h(&t.name) + i * 3))).collect()
        }
        fn station_of(&self, t: &Track) -> Vec<Track> {
            // The catalogue's hits of artists near this one's: other seeds share some.
            (0..10).map(|k| art(h(&t.artists) + k)).map(|a| of(format!("deezer:hit{a}"), format!("Hit of {a}"), a)).collect()
        }
        fn around(&self, t: &Track, turn: usize) -> (Vec<Track>, Vec<Track>) {
            let own = (0..5).map(|k| of(format!("deezer:own{}{k}", t.artists), format!("{} own {k}", t.artists), t.artists.clone())).collect();
            let near = (0..10).map(|k| art(h(&t.artists) + turn + k * 2)).map(|a| of(format!("deezer:near{a}{}", t.name), format!("{} near {a}", t.name), a)).collect();
            (own, near)
        }
        fn unwanted(&self, _: &Track) -> bool {
            false
        }
    }

    fn none(_: &str) -> Vec<Track> {
        Vec::new()
    }

    fn allow(pace: Pace) -> Allow {
        Allow { pace, spaced: false, limited: false, slower: None }
    }

    /// A station as it opens at `pace`, and a batch after for each of `paces`: each
    /// batch's songs, with what it said, and what each asked of YouTube.
    fn scrolled(src: &Fake, pace: Pace, paces: &[Allow]) -> (Vec<Track>, Vec<(Batch, usize)>, Going) {
        let seed = of("deezer:seed".into(), "Seed Song".into(), "Seedy".into());
        let (asks, most) = allowance(pace, true);
        let mut have = mix(&seed, gather(src, &seed, &|| Vec::new(), &Asks::new(asks), 0, PICKS), SONG_OWN, most);
        let first = have.len();
        let mut going = Going::default();
        let mut batches = Vec::new();
        let rules = Rules { lead: who(&seed), own: SONG_OWN, not: &[], home: Vec::new(), lean: None, mods: Vec::new() };
        for a in paces {
            let before = src.youtube.load(Ordering::Relaxed);
            let a = Allow { pace: a.pace, spaced: a.spaced, limited: a.limited, slower: a.slower.clone() };
            let batch = further(src, &mut going, &have, &rules, &none, a, 0);
            have.extend(batch.songs.iter().cloned());
            batches.push((batch, src.youtube.load(Ordering::Relaxed) - before));
        }
        assert!(first > 30, "the station opens full: {first}");
        (have, batches, going)
    }

    fn calm(n: usize) -> Vec<Allow> {
        (0..n).map(|_| allow(Pace::Calm)).collect()
    }

    #[test]
    fn batches_drift_on_and_never_repeat() {
        let src = Fake::default();
        let (have, batches, going) = scrolled(&src, Pace::Calm, &calm(6));
        let batches: Vec<&Batch> = batches.iter().map(|(b, _)| b).collect();
        assert!(batches.iter().all(|b| b.songs.len() >= BATCH / 2), "each batch brings songs: {:?}", batches.iter().map(|b| b.songs.len()).collect::<Vec<_>>());
        // Nothing twice, by uri or as the same song.
        let uris: HashSet<&str> = have.iter().map(|t| t.uri.as_str()).collect();
        let songs: HashSet<String> = have.iter().map(song_of).collect();
        assert_eq!((uris.len(), songs.len()), (have.len(), have.len()));
        // The rules hold across where batches meet: the seed's artist a few times a
        // batch, the rest never again within a stretch.
        assert!(batches.iter().all(|b| b.songs.iter().filter(|t| t.artists == "Seedy").count() <= 3));
        for (i, a) in have.iter().enumerate().skip(1).filter(|(_, a)| a.artists != "Seedy") {
            let near = &have[i.saturating_sub(STRETCH - 1)..i];
            assert!(!near.iter().any(|b| same(&who(b), &who(a))), "{} came back within a stretch at {i}", a.artists);
        }
        // Each batch is found around songs no batch was found around before: one from
        // the station's later half as it was then, so it drifts on, and one of its
        // first songs, so it stays near where it began.
        let seeded: HashSet<&String> = going.seeded.iter().collect();
        assert_eq!((seeded.len(), going.seeded.len()), (12, 12));
        let at = |uri: &String| have.iter().position(|t| &t.uri == uri).unwrap();
        let mut long = have.len() - batches.iter().map(|b| b.songs.len()).sum::<usize>();
        for (pair, batch) in going.seeded.chunks(2).zip(&batches) {
            assert!(at(&pair[0]) >= long / 2, "{} of {long}", at(&pair[0]));
            assert!(at(&pair[1]) < LENGTH);
            long += batch.songs.len();
        }
        assert!(!going.seeded.iter().any(|s| s.contains("Seedy")), "not the station's own artist");
    }

    fn youtube_songs(b: &Batch) -> usize {
        b.songs.iter().filter(|t| from_youtube(t)).count()
    }

    #[test]
    fn while_calm_a_station_keeps_its_share_of_youtube_however_far_it_goes() {
        let src = Fake::default();
        let (_, batches, _) = scrolled(&src, Pace::Calm, &calm(8));
        let (asks, most) = allowance(Pace::Calm, false);
        // No cap on the station: the eighth batch has YouTube's songs as the first did.
        for (i, (b, asked)) in batches.iter().enumerate() {
            assert!(youtube_songs(b) > 0 && youtube_songs(b) <= most, "batch {}: {}", i + 1, youtube_songs(b));
            assert!(*asked > 0 && *asked <= asks, "batch {}: {asked} asked", i + 1);
            assert!(b.note.is_none());
        }
    }

    #[test]
    fn a_busy_pace_takes_less_of_youtube_and_a_hot_one_none() {
        let src = Fake::default();
        let (_, batches, _) = scrolled(&src, Pace::Calm, &[allow(Pace::Calm), allow(Pace::Busy), allow(Pace::Busy), allow(Pace::Hot)]);
        let theirs: Vec<usize> = batches.iter().map(|(b, _)| youtube_songs(b)).collect();
        let asked: Vec<usize> = batches.iter().map(|(_, n)| *n).collect();
        assert!(theirs[1] <= allowance(Pace::Busy, false).1 && theirs[1] < theirs[0], "{theirs:?}");
        assert!(asked[1] <= allowance(Pace::Busy, false).0 && asked[2] <= allowance(Pace::Busy, false).0, "{asked:?}");
        assert_eq!((theirs[3], asked[3]), (0, 0));
        // The station goes on just the same without YouTube.
        assert!(batches.iter().all(|(b, _)| b.songs.len() >= BATCH / 2));
        // The opening keeps to the pace too.
        let src = Fake::default();
        scrolled(&src, Pace::Busy, &[]);
        assert!(src.youtube.load(Ordering::Relaxed) <= allowance(Pace::Busy, true).0);
        let src = Fake::default();
        let (have, _, _) = scrolled(&src, Pace::Hot, &[]);
        assert_eq!(src.youtube.load(Ordering::Relaxed), 0);
        assert!(!have.iter().any(from_youtube));
    }

    #[test]
    fn it_is_said_once_as_youtube_stops_and_again_only_after_it_came_back() {
        let src = Fake::default();
        let (_, batches, _) = scrolled(&src, Pace::Calm, &[allow(Pace::Hot), allow(Pace::Hot), allow(Pace::Hot), allow(Pace::Calm), allow(Pace::Hot)]);
        let told: Vec<usize> = batches.iter().enumerate().filter(|(_, (b, _))| b.note.is_some()).map(|(i, _)| i + 1).collect();
        assert_eq!(told, [1, 5]);
        assert!(batches[0].0.note.as_deref().unwrap().starts_with("Taking it slower to keep YouTube from limiting you"));
    }

    #[test]
    fn while_youtube_limits_noobify_batches_ask_it_nothing() {
        let src = Fake::default();
        let limited = || Allow { pace: Pace::Hot, spaced: false, limited: true, slower: None };
        let (_, batches, _) = scrolled(&src, Pace::Calm, &[limited(), limited(), limited()]);
        assert!(batches.iter().all(|(b, asked)| *asked == 0 && !b.songs.is_empty() && !b.songs.iter().any(from_youtube)));
        assert!(batches[0].0.note.as_deref().is_some_and(|n| n.contains("limiting")));
        assert!(batches[1..].iter().all(|(b, _)| b.note.is_none()), "said once");
        // SoundCloud's stand in for what the catalogue lacks.
        assert!(batches.iter().flat_map(|(b, _)| &b.songs).any(|t| crate::youtube::is_sound(&t.uri)));
    }

    #[test]
    fn a_batch_spaced_out_asks_youtube_nothing_and_comes_all_the_same() {
        let src = Fake::default();
        let slower = "Taking it slower to keep YouTube from limiting you".to_owned();
        let spaced = |said: bool| Allow { pace: Pace::Calm, spaced: true, limited: false, slower: said.then(|| slower.clone()) };
        let (_, batches, _) = scrolled(&src, Pace::Calm, &[spaced(true), spaced(false), allow(Pace::Calm)]);
        assert!(batches[..2].iter().all(|(b, asked)| *asked == 0 && youtube_songs(b) == 0 && b.songs.len() >= BATCH / 2));
        assert_eq!(batches.iter().map(|(b, _)| b.note.clone()).collect::<Vec<_>>(), [Some(slower), None, None]);
        // The next one let through asks YouTube as usual.
        assert!(batches[2].1 > 0 && youtube_songs(&batches[2].0) > 0);
    }

    /// A playlist of twenty songs: artists A to E, four songs each, in runs.
    fn playlist() -> Vec<Track> {
        (0..20).map(|i| of(format!("deezer:list{i}"), format!("Listed {i}"), format!("Band{}", (b'A' + (i / 4) as u8) as char))).collect()
    }

    #[test]
    fn a_lists_seeds_are_spread_through_it_by_different_artists_and_lean_to_what_is_played() {
        let list = playlist();
        let none = HashMap::new();
        let seeds = list_seeds(&list, &none, LIST_SEEDS);
        assert_eq!(seeds.len(), LIST_SEEDS);
        // From all through it: one from each quarter.
        let at: Vec<usize> = seeds.iter().map(|s| list.iter().position(|t| t.uri == s.uri).unwrap()).collect();
        assert!(at.iter().enumerate().all(|(k, &i)| i >= k * 5 && i < (k + 1) * 5), "{at:?}");
        // By as many artists as there are seeds.
        let artists: HashSet<&str> = seeds.iter().map(|t| t.artists.as_str()).collect();
        assert_eq!(artists.len(), LIST_SEEDS);
        // What is played most of each stretch.
        let mut plays = HashMap::new();
        plays.insert(song_of(&list[3]), 9);
        plays.insert(song_of(&list[13]), 2);
        let seeds = list_seeds(&list, &plays, LIST_SEEDS);
        assert!(seeds.iter().any(|t| t.uri == list[3].uri) && seeds.iter().any(|t| t.uri == list[13].uri));
        // An album, one artist: still from all through it.
        let album: Vec<Track> = (0..12).map(|i| of(format!("deezer:a{i}"), format!("Track {i}"), "Albumy".into())).collect();
        let seeds = list_seeds(&album, &none, LIST_SEEDS);
        let at: Vec<usize> = seeds.iter().map(|s| album.iter().position(|t| t.uri == s.uri).unwrap()).collect();
        assert_eq!(at, [0, 3, 6, 9]);
        // A short list: each of its songs once.
        assert_eq!(list_seeds(&list[..2], &none, LIST_SEEDS).len(), 2);
    }

    #[test]
    fn a_lists_radio_is_none_of_its_own_songs() {
        let src = Fake::default();
        let list = playlist();
        let out = list_station(&src, &list, &HashMap::new(), &none, allowance(Pace::Calm, true), 0);
        assert!(out.len() >= 30, "{}", out.len());
        let listed: HashSet<String> = list.iter().map(song_of).collect();
        assert!(!out.iter().any(|t| listed.contains(&song_of(t)) || list.iter().any(|l| l.uri == t.uri)));
        let uris: HashSet<&str> = out.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(uris.len(), out.len(), "no song twice");
        // A playlist of many artists has no artist of its own: none is held back, and
        // none comes back within a stretch.
        assert!(lead_of(&list).is_empty());
        for (i, a) in out.iter().enumerate() {
            assert!(!out[i.saturating_sub(STRETCH - 1)..i].iter().any(|b| same(&who(b), &who(a))), "{} again at {i}", a.artists);
        }
        // Batches go on the same way, found around its own songs as well as the radio's.
        let rules = list_rules(&list, &HashMap::new(), Vec::new());
        let (mut have, mut going) = (out, Going::default());
        for _ in 0..3 {
            let batch = further(&src, &mut going, &have, &rules, &none, allow(Pace::Calm), 0);
            assert!(batch.songs.len() >= BATCH / 2);
            assert!(!batch.songs.iter().any(|t| listed.contains(&song_of(t))));
            have.extend(batch.songs);
        }
        assert!(going.seeded.iter().filter(|s| list.iter().any(|t| t.uri == **s)).count() >= 3, "{:?}", going.seeded);
    }

    #[test]
    fn an_albums_radio_is_its_sound_not_the_album_artist_over_and_over() {
        let album: Vec<Track> = (0..10).map(|i| of(format!("deezer:a{i}"), format!("Track {i}"), "Albumy".into())).collect();
        let lead = lead_of(&album);
        assert!(!lead.is_empty());
        // Sources full of the album's artist, as the catalogue's station for them is.
        let theirs = |from: usize| -> Vec<Track> { (from..from + 40).map(|i| of(format!("deezer:o{i}"), format!("Other {i}"), "Albumy".into())).collect() };
        let near: Vec<Track> = (0..60).map(|i| of(format!("deezer:n{i}"), format!("Near {i}"), art(i))).collect();
        // (One of the album's own songs, as a video, among them too.)
        let mut video = album[2].clone();
        video.uri = "youtube:albumtrack2".into();
        let found = Found { similar: vec![theirs(0), near, vec![video]], own: theirs(100) };
        let out = mix_onto(&[], &lead, &album, found, LIST_OWN, LENGTH, usize::MAX, None);
        assert_eq!(out.len(), LENGTH);
        let share = out.iter().filter(|t| t.artists == "Albumy").count();
        assert!((3..=LIST_OWN.1).contains(&share), "{share} of {LENGTH} by the album's artist");
        assert!(out.first().is_some_and(|t| t.artists != "Albumy"), "it starts with a neighbour");
        assert!(!out.iter().any(|t| t.name == "Track 2"));
    }

    #[test]
    fn a_list_with_nothing_to_go_on_says_why_and_one_song_is_enough() {
        let src = Fake::default();
        // Nothing in it, or nothing known by artist and title: why, and no radio from nothing.
        assert_eq!(bare(&[], false), Some(Bare::Empty));
        let untagged = Track { uri: "file:///C:/Music/track01.mp3".into(), name: "track01".into(), ..Default::default() };
        let local = Track { uri: "spotify:local::::".into(), name: "Local file".into(), ..Default::default() };
        let nameless = of("deezer:x".into(), String::new(), "Someone".into());
        assert!(!usable(&untagged) && !usable(&local) && !usable(&nameless));
        assert_eq!(bare(&[untagged.clone(), local.clone()], false), Some(Bare::Unknown));
        assert!(list_seeds(&[untagged.clone(), local.clone()], &HashMap::new(), LIST_SEEDS).is_empty());
        // Still coming in: not said to be empty too early.
        assert_eq!(bare(&[], true), Some(Bare::Coming));
        assert_eq!(bare(&[untagged.clone()], true), Some(Bare::Coming));
        let (said, _) = Bare::Empty.words("Road trip");
        assert!(said.contains("Road trip"));
        // One song, or two, known by artist and title: a radio, and none of the list's own.
        let one = vec![of("deezer:only".into(), "Only Song".into(), "Solo".into())];
        assert_eq!(bare(&one, true), None);
        let out = list_station(&src, &one, &HashMap::new(), &none, allowance(Pace::Calm, true), 0);
        assert!(out.len() >= 10, "{}", out.len());
        assert!(!out.iter().any(|t| t.uri == one[0].uri || t.name == "Only Song"));
        // The usable among the rest are what it's found around.
        let two = vec![untagged, of("deezer:a".into(), "First".into(), "Duo".into()), local, of("deezer:b".into(), "Second".into(), "Pair".into())];
        assert_eq!(bare(&two, false), None);
        let seeds = list_seeds(&two, &HashMap::new(), LIST_SEEDS);
        assert_eq!(seeds.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["First", "Second"]);
        let out = list_station(&src, &two, &HashMap::new(), &none, allowance(Pace::Calm, true), 0);
        assert!(out.len() >= 10 && !out.iter().any(|t| two.iter().any(|l| l.uri == t.uri)));
    }

    /// A list of twenty songs by twenty artists, each `kinds[i % kinds.len()]` (a uri
    /// prefix): all of one platform, or a mix.
    fn list_of(kinds: &[&str]) -> Vec<Track> {
        (0..20).map(|i| of(format!("{}:listed{i}", kinds[i % kinds.len()]), format!("Listed {i}"), format!("Lister{i:02}z"))).collect()
    }

    /// How many of a station's first 40 play from YouTube, SoundCloud and records.
    fn mix_of(out: &[Track]) -> [usize; 3] {
        let mut n = [0; 3];
        for t in out.iter().take(40) {
            n[Kind::of(t) as usize] += 1;
        }
        n
    }

    /// The first 40 of a list's radio by platform (YouTube, SoundCloud, records), and
    /// what it asked of YouTube.
    fn list_mix(kinds: &[&str], pace: Pace) -> ([usize; 3], usize) {
        let src = Fake::default();
        let out = list_station(&src, &list_of(kinds), &HashMap::new(), &none, allowance(pace, true), 0);
        assert!(out.len() >= 40, "{}", out.len());
        let asked = src.youtube.load(Ordering::Relaxed);
        assert!(asked <= allowance(pace, true).0, "{asked} asked");
        (mix_of(&out), asked)
    }

    #[test]
    fn a_lists_radio_plays_from_where_its_songs_do() {
        // Only YouTube's uploads (leaks, on no service): the first 40 are uploads, with
        // YouTube's first and records only where nothing else is left.
        let (youtube, asked) = list_mix(&["youtube"], Pace::Calm);
        println!("all YouTube: {youtube:?} of 40 (YouTube, SoundCloud, records), {asked} asked of YouTube");
        assert!(youtube[0] >= 30 && youtube[0] + youtube[1] >= 36, "{youtube:?}");
        // All SoundCloud: SoundCloud's, then YouTube's.
        let (sound, _) = list_mix(&["soundcloud"], Pace::Calm);
        println!("all SoundCloud: {sound:?}");
        assert!(sound[1] >= 30 && sound[0] + sound[1] >= 36, "{sound:?}");
        // Half videos, half records: about half of each.
        let (half, _) = list_mix(&["youtube", "deezer"], Pace::Calm);
        println!("half YouTube, half records: {half:?}");
        assert!((17..=23).contains(&half[0]) && (17..=23).contains(&half[2]), "{half:?}");
        // A quarter videos.
        let (quarter, _) = list_mix(&["youtube", "deezer", "deezer", "deezer"], Pace::Calm);
        println!("a quarter YouTube: {quarter:?}");
        assert!((8..=13).contains(&quarter[0]), "{quarter:?}");
        // Records only (Spotify's, the catalogue's): no lean, the radio as it always was.
        let spotify = list_of(&["spotify:track"]);
        assert_eq!(lean_of(&spotify), None);
        let (records, _) = list_mix(&["spotify:track"], Pace::Calm);
        println!("all Spotify: {records:?}");
    }

    #[test]
    fn a_lists_lean_asks_youtube_no_more_than_before() {
        // What is asked is found the same way, lean or not: only the order differs.
        for kinds in [&["youtube"][..], &["soundcloud"], &["youtube", "deezer"]] {
            let list = list_of(kinds);
            let src = Fake::default();
            let leaning = list_station(&src, &list, &HashMap::new(), &none, allowance(Pace::Calm, true), 0);
            let asked = src.youtube.load(Ordering::Relaxed);
            // The same station put in order with no lean, as before.
            let src = Fake::default();
            let lead = lead_of(&list);
            let asks = Asks::new(allowance(Pace::Calm, true).0);
            let mut found = Found::default();
            for seed in list_seeds(&list, &HashMap::new(), LIST_SEEDS) {
                found.similar.extend(gather(&src, &seed, &|| Vec::new(), &asks, 0, LIST_PICKS).similar);
            }
            let before = mix_onto(&[], &lead, &list, found, (0, 0), LENGTH, usize::MAX, None);
            assert_eq!(asked, src.youtube.load(Ordering::Relaxed), "{kinds:?}");
            println!("{kinds:?}: before {:?}, now {:?}", mix_of(&before), mix_of(&leaning));
        }
    }

    #[test]
    fn a_record_played_before_has_its_mix_asked_without_a_search() {
        // Without the song bank's word, a record takes two asks: a search for its upload,
        // then what plays after it. With it, one: the mix of the video its audio came
        // from, and no search (Last.fm's picks the catalogue lacks still search).
        let seed = of("deezer:seed".into(), "Seed".into(), "Art01x".into());
        let asked = |matched: Option<&str>| {
            let src = Fake { matched: matched.map(str::to_owned), ..Default::default() };
            let picks = 0;
            let found = gather(&src, &seed, &|| Vec::new(), &Asks::new(18), 0, picks);
            let after: Vec<String> = found.similar[2].iter().map(|t| t.uri.clone()).collect();
            (src.youtube.load(Ordering::Relaxed), src.searched.load(Ordering::Relaxed), after)
        };
        let (before, searched_before, _) = asked(None);
        assert_eq!((before, searched_before), (2, 1));
        let (now, searched, after) = asked(Some("abcdefghijk"));
        assert_eq!((now, searched), (1, 0));
        assert!(!after.is_empty() && after.iter().all(|u| u.starts_with("youtube:afterSeed")), "{after:?}");
    }

    #[test]
    fn a_youtube_lists_radio_keeps_to_youtubes_pace_and_falls_back_to_soundcloud_first() {
        // Busy: no more of YouTube's songs than the pace allows; SoundCloud's come before
        // records once they run out.
        let (busy, asked) = list_mix(&["youtube"], Pace::Busy);
        println!("all YouTube, busy: {busy:?}, {asked} asked");
        assert!(busy[0] <= allowance(Pace::Busy, true).1, "{busy:?}");
        // Hot: none of YouTube's, nothing asked of it, and still a station.
        let (hot, asked) = list_mix(&["youtube"], Pace::Hot);
        println!("all YouTube, hot: {hot:?}, {asked} asked");
        assert_eq!((hot[0], asked), (0, 0));
        // The fallback order itself.
        let lean = lean_of(&list_of(&["youtube"])).unwrap();
        assert_eq!(lean.order(&[0, 0, 0], 0), [Kind::YouTube, Kind::SoundCloud, Kind::Record]);
        let lean = lean_of(&list_of(&["youtube", "deezer", "deezer", "deezer"])).unwrap();
        assert_eq!(lean.order(&[0, 0, 0], 0), [Kind::Record, Kind::YouTube, Kind::SoundCloud]);
        // A quarter YouTube with none yet by the fourth song: YouTube's turn.
        assert_eq!(lean.order(&[0, 0, 3], 3)[0], Kind::YouTube);
    }

    #[test]
    fn a_youtube_lists_own_artist_comes_as_uploads_not_records() {
        // Leaks: one artist's songs, uploaded by many channels. The catalogue has that
        // artist's records, the uploads go on with more of theirs.
        let leaks: Vec<Track> = (0..10).map(|i| Track { uri: format!("youtube:leak{i}"), name: format!("Leaky - Unreleased {i}"), artists: format!("chan{i}"), ..Default::default() }).collect();
        let lead = lead_of(&leaks);
        assert!(!lead.is_empty());
        let records: Vec<Track> = (0..20).map(|i| of(format!("deezer:r{i}"), format!("Record {i}"), "Leaky".into())).collect();
        let uploads: Vec<Track> = (0..20).map(|i| Track { uri: format!("youtube:more{i}"), name: format!("Leaky - Snippet {i}"), artists: format!("fan{i}"), ..Default::default() }).collect();
        let near: Vec<Track> = (0..60).map(|i| of(format!("youtube:n{i}"), format!("Near {i}"), art(i))).collect();
        let station: Vec<Track> = (0..60).map(|i| of(format!("deezer:s{i}"), format!("Hit {i}"), art(i + 7))).collect();
        let found = Found { similar: vec![station, uploads, near], own: records };
        let out = mix_onto(&[], &lead, &leaks, found, LIST_OWN, LENGTH, usize::MAX, lean_of(&leaks));
        let theirs: Vec<&Track> = out.iter().filter(|t| same(&who(t), &lead)).collect();
        assert!(!theirs.is_empty() && theirs.iter().all(|t| from_youtube(t)), "{:?}", theirs.iter().map(|t| &t.uri).collect::<Vec<_>>());
        assert_eq!(mix_of(&out)[2], 0, "no records while uploads are left");
    }

    #[test]
    fn a_list_radio_card_says_its_list() {
        let list = playlist();
        let c = list_card("album", "deezer:302127", "Discovery", Some("cover".into()), Some(&list));
        assert_eq!((c.name.as_str(), c.art.as_deref()), ("Discovery Radio", Some("cover")));
        assert!(matches!(seed_of(&c), Seed::List(kind, id, name) if kind == "album" && id == "deezer:302127" && name == "Discovery"));
        assert_eq!(list_songs(&c).map(|s| s.len()), Some(20));
        // Liked Songs has no id of its own; a link has colons in it.
        assert!(matches!(seed_of(&list_card("liked", "", "Liked Songs", None, None)), Seed::List(kind, id, _) if kind == "liked" && id.is_empty()));
        assert!(matches!(seed_of(&list_card("list", "https://x/y?list=1", "Mix", None, None)), Seed::List(_, id, _) if id == "https://x/y?list=1"));
    }
}
