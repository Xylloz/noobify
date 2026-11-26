//! Song radio and artist radio: songs like one song (or one artist), whatever it
//! plays from. Found the way For You, the Dig and Up next find theirs: what Last.fm's
//! listeners play alongside it, what YouTube plays after it, the catalogue's station
//! for its artist and the artists next to them. Spotify's own station is one more
//! source when signed in to it, never the only one: it can answer with nothing.

use crate::api::{Card, Track};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// How many songs a station starts with.
pub const LENGTH: usize = 50;

/// How many songs each further batch adds, as the station is scrolled to its end.
pub const BATCH: usize = 25;

/// The most requests of YouTube a station starts with: what plays after the song (two
/// for a song from elsewhere: finding its upload, then what plays after that), and an
/// upload for each of Last.fm's 16 picks the catalogue does not have.
const FIRST_ASKS: usize = 18;

/// No artist comes back within this many songs.
const STRETCH: usize = 8;

/// A song radio gives the seed's artist every seventh song at most, six in all: it
/// is about songs like this one, not more of the same artist.
const SONG_OWN: (usize, usize) = (7, 6);

/// An artist radio is theirs more: every third song, as many as there are.
const ARTIST_OWN: (usize, usize) = (3, LENGTH);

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

/// The station: the seed first, then the sources taking turns, one song each, so no
/// one source decides it. No artist twice within `STRETCH` songs; the seed's artist
/// only on every `own_every`th song, `own_most` times at most; no song twice (by its
/// artist and title, so the video and the record of one song count as one).
pub fn mix(seed: &Track, found: Found, own: (usize, usize)) -> Vec<Track> {
    let mut out = vec![seed.clone()];
    out.extend(mix_onto(&out, found, own, LENGTH - 1, usize::MAX));
    out
}

/// Up to `count` songs more for a station that has `before` (its seed first), by the
/// rules of `mix` carried on from where it is: no artist again within `STRETCH` of its
/// last songs, nothing it has already, the seed's artist spaced as through the rest.
/// At most `youtube_most` of them YouTube's (see `allowance`).
fn mix_onto(before: &[Track], found: Found, (own_every, own_most): (usize, usize), count: usize, youtube_most: usize) -> Vec<Track> {
    let Some(seed) = before.first() else { return Vec::new() };
    let first = who(seed);
    let mut out: Vec<Track> = before.to_vec();
    let mut songs: HashSet<String> = before.iter().map(song_of).collect();
    let mut uris: HashSet<String> = before.iter().map(|t| t.uri.clone()).collect();
    let mut lists: Vec<Vec<Track>> = found.similar.into_iter().filter(|l| !l.is_empty()).collect();
    let mut own = found.own;
    let (mut turn, mut owned, mut youtube) = (0, 0, 0);
    // Takes the first song of `list` that fits now, leaving those whose artist was
    // heard too lately for later; songs already in go for good, and so do YouTube's
    // once its share is used.
    let take = |list: &mut Vec<Track>, out: &[Track], songs: &HashSet<String>, uris: &HashSet<String>, theirs: bool, youtube_ok: bool| -> Option<Track> {
        list.retain(|t| !t.uri.is_empty() && !uris.contains(&t.uri) && !songs.contains(&song_of(t)) && (youtube_ok || !from_youtube(t)));
        let lately: Vec<Vec<String>> = out.iter().rev().take(STRETCH).map(who).collect();
        let at = list.iter().position(|t| {
            let by = who(t);
            if same(&by, &first) { theirs } else { !theirs && !lately.iter().any(|l| same(l, &by)) }
        })?;
        Some(list.remove(at))
    };
    while out.len() - before.len() < count {
        let theirs = own_every > 0 && out.len() % own_every == 0 && owned < own_most;
        let youtube_ok = youtube < youtube_most;
        let mut picked = None;
        if theirs {
            picked = take(&mut own, &out, &songs, &uris, true, youtube_ok);
            for list in lists.iter_mut() {
                if picked.is_some() {
                    break;
                }
                picked = take(list, &out, &songs, &uris, true, youtube_ok);
            }
        }
        if picked.is_none() {
            for k in 0..lists.len() {
                let i = (turn + k) % lists.len();
                if let Some(t) = take(&mut lists[i], &out, &songs, &uris, false, youtube_ok) {
                    turn = i + 1;
                    picked = Some(t);
                    break;
                }
            }
        }
        // Nothing else fits: the artist's own, whatever the spacing, rather than an end.
        if picked.is_none() && owned < own_most {
            picked = take(&mut own, &out, &songs, &uris, true, youtube_ok);
        }
        let Some(t) = picked else { break };
        if same(&who(&t), &first) {
            owned += 1;
        }
        if from_youtube(&t) {
            youtube += 1;
        }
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

/// The songs radio cards were made for, by card id, whole (a card keeps only the name,
/// the artist and the cover).
fn seeds() -> &'static Mutex<HashMap<String, Track>> {
    static SEEDS: OnceLock<Mutex<HashMap<String, Track>>> = OnceLock::new();
    SEEDS.get_or_init(Default::default)
}

/// The card that opens this song's radio.
pub fn card(t: &Track) -> Card {
    seeds().lock().unwrap().insert(t.uri.clone(), t.clone());
    Card { id: t.uri.clone(), name: format!("{} Radio", t.name), sub: t.artists.clone(), art: t.art_big.clone().or(t.art.clone()), date: String::new(), by: t.credits.clone(), added: 0 }
}

/// What a radio card plays songs like.
pub enum Seed {
    /// An artist, by their id (Spotify's `spotify:artist:…`, or the catalogue's) and name.
    Artist(String, String),
    Song(Track),
}

/// An artist's radio card names the artist as its only credit, by the card's own id;
/// a song's credits are its artists, never the song. (Both kinds of id look alike for
/// the catalogue: `deezer:<number>`.)
pub fn seed_of(c: &Card) -> Seed {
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
}

/// How many requests of YouTube a station may still make finding songs. Each is
/// taken before it is made, so however the lookups run side by side, no more are made.
struct Asks(AtomicUsize);

impl Asks {
    fn new(most: usize) -> Self {
        Self(AtomicUsize::new(most))
    }

    fn take(&self) -> bool {
        self.0.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok()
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
        std::thread::scope(|s| {
            let running: Vec<_> = batch.into_iter().map(|job| s.spawn(job)).collect();
            out.extend(running.into_iter().filter_map(|j| j.join().ok()));
        });
    }
    out
}

/// A song known by artist and title, made playable: the catalogue's record of it, or
/// else its upload on YouTube while the station may still ask YouTube, or else on
/// SoundCloud (by the same artist, so a search's nearest miss does not pass for it).
fn playable(src: &impl Sources, asks: &Asks, artist: &str, title: &str) -> Option<Track> {
    let query = format!("{artist} {title}");
    if let Some(t) = src.record(artist, title) {
        return Some(t);
    }
    if asks.take() {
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
/// only a SoundCloud song has what plays after it asked.
fn gather(src: &impl Sources, seed: &Track, station: &(dyn Fn() -> Vec<Track> + Sync), asks: &Asks, turn: usize) -> Found {
    let (artist, title, _) = crate::lyrics::wanted(seed);
    let (listeners, after, catalogue, (own, adjacent), spotify) = std::thread::scope(|s| {
        let listeners = s.spawn(|| {
            let pairs = src.similar_tracks(&artist, &title);
            let pairs: Vec<(String, String)> = if pairs.is_empty() {
                // Not known there as a song: the best known song of each similar artist.
                src.similar_artists(&artist).into_iter().map(|a| (a, String::new())).collect()
            } else {
                pairs
            };
            let jobs: Vec<Box<dyn FnOnce() -> Option<Track> + Send>> = pairs
                .into_iter()
                .map(|(a, t)| -> Box<dyn FnOnce() -> Option<Track> + Send> { Box::new(move || if t.is_empty() { src.best_of(&a) } else { playable(src, asks, &a, &t) }) })
                .collect();
            some_at_a_time(jobs).into_iter().flatten().collect::<Vec<Track>>()
        });
        let after = s.spawn(|| {
            if crate::youtube::is_sound(&seed.uri) {
                return src.after(seed);
            }
            if crate::youtube::is_video(&seed.uri) {
                return if asks.take() { src.after(seed) } else { Vec::new() };
            }
            // A song from elsewhere: what YouTube plays after its upload.
            if !asks.take() {
                return Vec::new();
            }
            let upload = src.search(&format!("{artist} {title}")).into_iter().find(|t| same(&who(t), &who(seed)));
            upload.filter(|_| asks.take()).map(|t| src.after(&t)).unwrap_or_default()
        });
        let catalogue = s.spawn(|| src.station_of(seed));
        let around = s.spawn(|| src.around(seed, turn));
        let spotify = station();
        (listeners.join().unwrap_or_default(), after.join().unwrap_or_default(), catalogue.join().unwrap_or_default(), around.join().unwrap_or_default(), spotify)
    });
    let keep = |list: Vec<Track>| -> Vec<Track> { list.into_iter().filter(|t| !src.unwanted(t)).collect() };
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
    if let Some(kept) = made().lock().unwrap().get(&key) {
        return kept.clone();
    }
    let out = mix(seed, gather(&Web, seed, station, &Asks::new(FIRST_ASKS), now_turn()), SONG_OWN);
    if out.len() > 1 {
        made().lock().unwrap().insert(key, out.clone());
    }
    out
}

/// An artist's radio: songs like their best known (`top`, best first), with more of
/// theirs than a song's radio has. `station`: Spotify's for the artist, or nothing.
pub fn artist(id: &str, top: Vec<Track>, station: &(dyn Fn() -> Vec<Track> + Sync)) -> Vec<Track> {
    let key = format!("artist {id}");
    if let Some(kept) = made().lock().unwrap().get(&key) {
        return kept.clone();
    }
    let Some(seed) = top.first().cloned() else { return Vec::new() };
    let mut found = gather(&Web, &seed, station, &Asks::new(FIRST_ASKS), now_turn());
    // Their best known first, then the rest of what is theirs.
    let mut own: Vec<Track> = top.into_iter().skip(1).collect();
    own.append(&mut found.own);
    found.own = own;
    let out = mix(&seed, found, ARTIST_OWN);
    if out.len() > 1 {
        made().lock().unwrap().insert(key, out.clone());
    }
    out
}

/// What YouTube is asked for a station's further batch, by its number (the first is
/// 1): as many requests at most, and as many of its songs at most. Less each time,
/// then none; none at all while YouTube is limiting noobify or near to (`limited`).
/// So a station asks YouTube `FIRST_ASKS` + 6 + 3 + 1 = 28 times at most, however far
/// it is scrolled, and its songs from the fourth batch on are the catalogue's and
/// SoundCloud's (and Spotify's, when signed in).
fn allowance(batch: usize, limited: bool) -> (usize, usize) {
    const ASKS: [usize; 3] = [6, 3, 1];
    const SONGS: [usize; 3] = [8, 4, 2];
    if limited || batch == 0 || batch > ASKS.len() {
        return (0, 0);
    }
    (ASKS[batch - 1], SONGS[batch - 1])
}

/// A station's further batches so far, this session.
#[derive(Default, Clone)]
struct Going {
    batches: usize,
    /// The songs batches were found around, so the next is found around others.
    seeded: Vec<String>,
    /// Whether it was said that YouTube's songs stop here.
    told: bool,
}

fn goings() -> &'static Mutex<HashMap<String, Going>> {
    static GOINGS: OnceLock<Mutex<HashMap<String, Going>>> = OnceLock::new();
    GOINGS.get_or_init(Default::default)
}

/// A further batch of a station.
pub struct Batch {
    pub songs: Vec<Track>,
    /// Said once, at the batch from which YouTube's songs stop.
    pub note: Option<String>,
}

/// The songs a further batch is found around: one of those furthest out on the
/// station (in its later half), so it drifts on, and one of its first songs, the
/// closest to the seed, so it does not drift off altogether. By different artists,
/// neither the station's own artist nor a song a batch was found around before.
/// Without YouTube to ask, songs from elsewhere come first: what plays after a video
/// is YouTube's to say.
fn next_seeds(have: &[Track], seeded: &[String], youtube: bool) -> Vec<Track> {
    let Some(first) = have.first().map(who) else { return Vec::new() };
    let fits = |t: &&Track| !t.uri.is_empty() && !seeded.contains(&t.uri) && !same(&who(t), &first);
    let mut far: Vec<&Track> = have[have.len() / 2..].iter().rev().filter(fits).collect();
    let mut near: Vec<&Track> = have[1..have.len().min(LENGTH)].iter().filter(fits).collect();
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

/// The next batch of a station that has `have` so far (its seed first): about
/// `BATCH` songs like those furthest out on it, so it drifts on as a station does,
/// by the same rules across batches, never a song it has. `station` is Spotify's for
/// a song (by its uri), or nothing.
pub fn more(c: &Card, have: &[Track], station: &(dyn Fn(&str) -> Vec<Track> + Sync)) -> Batch {
    let (key, rules) = match seed_of(c) {
        Seed::Artist(id, _) => (format!("artist {id}"), ARTIST_OWN),
        Seed::Song(t) => (format!("song {}", t.uri), SONG_OWN),
    };
    let limited = crate::youtube::refused() || crate::youtube::pace() == crate::youtube::Pace::Hot;
    let mut going = goings().lock().unwrap().get(&key).cloned().unwrap_or_default();
    let batch = further(&Web, &mut going, have, rules, station, limited, now_turn());
    goings().lock().unwrap().insert(key, going);
    batch
}

/// `more`, from these sources and this station's batches so far.
fn further(src: &impl Sources, going: &mut Going, have: &[Track], (own_every, own_most): (usize, usize), station: &(dyn Fn(&str) -> Vec<Track> + Sync), limited: bool, turn: usize) -> Batch {
    going.batches += 1;
    let (asks, youtube_most) = allowance(going.batches, limited);
    let note = (asks == 0 && !going.told).then(|| {
        going.told = true;
        if limited {
            "YouTube is limiting noobify, so this radio carries on without its songs".to_owned()
        } else {
            "No more YouTube songs on this radio from here, so YouTube doesn't limit noobify".to_owned()
        }
    });
    let asks = Asks::new(asks);
    let mut found = Found::default();
    for seed in next_seeds(have, &going.seeded, asks.left() > 0) {
        going.seeded.push(seed.uri.clone());
        let around = gather(src, &seed, &|| station(&seed.uri), &asks, turn + going.batches);
        // What is the seed's artist's here is one more neighbour's: the station's own
        // artist is still the first's.
        found.similar.extend(around.similar);
        found.similar.push(around.own);
    }
    // The first's artist as often as through the rest of the station.
    let own = (own_every, (own_most * BATCH).div_ceil(LENGTH));
    Batch { songs: mix_onto(have, found, own, BATCH, youtube_most), note }
}

#[cfg(test)]
mod tests {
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
        let out = mix(&seed, found, SONG_OWN);
        // (The artist's own is not due before the seventh song: it comes here only
        // because the rest ran out first.)
        assert_eq!(by(&out), ["Earth Wind Fire", "Alpha", "Charlie", "Delta", "Bravo", "Earth Wind Fire"]);
    }

    #[test]
    fn one_song_per_artist_per_stretch() {
        let seed = t("s", "Seed", "Seedy");
        let list: Vec<Track> = (0..20).map(|i| t(&format!("x{i}"), &format!("X{i}"), if i % 2 == 0 { "Echo" } else { "Fox" })).collect();
        let others: Vec<Track> = (0..20).map(|i| t(&format!("y{i}"), &format!("Y{i}"), &format!("Artist{i}"))).collect();
        let out = mix(&seed, Found { similar: vec![list, others], own: Vec::new() }, SONG_OWN);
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
        let out = mix(&seed, Found { similar: vec![similar, mixed], own }, SONG_OWN);
        assert_eq!(out.len(), LENGTH);
        let theirs = out.iter().filter(|t| t.artists == "Mono").count();
        assert!(theirs <= 1 + SONG_OWN.1, "{theirs} of {LENGTH} by the seed's artist");
        assert!(theirs >= 2, "known songs of theirs may come");
        // An artist radio is theirs more.
        let own: Vec<Track> = (0..40).map(|i| t(&format!("o{i}"), &format!("Own {i}"), "Mono")).collect();
        let similar: Vec<Track> = (0..80).map(|i| t(&format!("n{i}"), &format!("Near {i}"), &format!("Near Artist {i}"))).collect();
        let out = mix(&seed, Found { similar: vec![similar], own }, ARTIST_OWN);
        assert!(out.iter().filter(|t| t.artists == "Mono").count() >= LENGTH / 3);
    }

    #[test]
    fn no_song_twice() {
        let seed = t("s", "Seed", "Solo");
        let a = t("a", "Same Song", "Other");
        let mut video = a.clone();
        video.uri = "youtube:abcdefghijk".into();
        let out = mix(&seed, Found { similar: vec![vec![a.clone(), seed.clone()], vec![video, a]], own: Vec::new() }, SONG_OWN);
        assert_eq!(out.len(), 2, "{:?}", out.iter().map(|t| &t.uri).collect::<Vec<_>>());
    }

    #[test]
    fn nothing_found_is_just_the_seed() {
        let seed = t("s", "Seed", "Solo");
        assert_eq!(mix(&seed, Found::default(), SONG_OWN).len(), 1);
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
            let (by, title) = query.split_once(' ').unwrap();
            vec![of(format!("youtube:{by}{title}"), title.into(), by.into())]
        }
        fn search_sound(&self, query: &str) -> Vec<Track> {
            let (by, title) = query.split_once(' ').unwrap();
            vec![of(format!("soundcloud:{by}{title}"), title.into(), by.into())]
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

    /// A station as it opens, and `n` batches after: each batch's songs, with what it said.
    fn scrolled(src: &Fake, limited: bool, n: usize) -> (Vec<Track>, Vec<Batch>, Going) {
        let seed = of("deezer:seed".into(), "Seed Song".into(), "Seedy".into());
        let mut have = mix(&seed, gather(src, &seed, &|| Vec::new(), &Asks::new(FIRST_ASKS), 0), SONG_OWN);
        let first = have.len();
        let mut going = Going::default();
        let mut batches = Vec::new();
        for _ in 0..n {
            let batch = further(src, &mut going, &have, SONG_OWN, &none, limited, 0);
            have.extend(batch.songs.iter().cloned());
            batches.push(batch);
        }
        assert!(first > 30, "the station opens full: {first}");
        (have, batches, going)
    }

    #[test]
    fn batches_drift_on_and_never_repeat() {
        let src = Fake::default();
        let (have, batches, going) = scrolled(&src, false, 6);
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

    #[test]
    fn youtube_gives_way_batch_by_batch() {
        let src = Fake::default();
        let (_, batches, _) = scrolled(&src, false, 6);
        let theirs: Vec<usize> = batches.iter().map(|b| b.songs.iter().filter(|t| from_youtube(t)).count()).collect();
        assert!(theirs[0] > 0, "{theirs:?}");
        assert!(theirs.windows(2).all(|w| w[1] < w[0] || w[1] == 0), "fewer each batch: {theirs:?}");
        assert!(theirs[3..].iter().all(|&n| n == 0), "then none: {theirs:?}");
        for (n, b) in theirs.iter().zip(batches.iter().enumerate().map(|(i, _)| allowance(i + 1, false).1)) {
            assert!(*n <= b);
        }
        // Said once, at the batch from which they stop; the batches go on without them.
        let told: Vec<usize> = batches.iter().enumerate().filter(|(_, b)| b.note.is_some()).map(|(i, _)| i + 1).collect();
        assert_eq!(told, [4]);
        assert!(batches[3..].iter().all(|b| b.songs.len() >= BATCH / 2));
    }

    #[test]
    fn a_station_asks_youtube_a_bounded_number_of_times() {
        let src = Fake::default();
        let (_, _, _) = scrolled(&src, false, 0);
        let opened = src.youtube.load(Ordering::Relaxed);
        assert!(opened <= FIRST_ASKS && opened > 0, "{opened}");
        let src = Fake::default();
        let (have, _, mut going) = scrolled(&src, false, 3);
        let after_three = src.youtube.load(Ordering::Relaxed);
        assert!(after_three <= FIRST_ASKS + 6 + 3 + 1, "{after_three}");
        assert!(after_three > opened, "early batches may ask a little");
        // However far it is scrolled from there, YouTube is asked nothing more.
        let mut have = have;
        for _ in 0..10 {
            let batch = further(&src, &mut going, &have, SONG_OWN, &none, false, 0);
            have.extend(batch.songs);
        }
        assert_eq!(src.youtube.load(Ordering::Relaxed), after_three);
    }

    #[test]
    fn while_youtube_limits_noobify_batches_ask_it_nothing() {
        let src = Fake::default();
        let (_, _, _) = scrolled(&src, false, 0);
        let opened = src.youtube.load(Ordering::Relaxed);
        let src = Fake::default();
        let (_, batches, _) = scrolled(&src, true, 3);
        assert_eq!(src.youtube.load(Ordering::Relaxed), opened, "only what the opening asked");
        assert!(batches.iter().all(|b| !b.songs.is_empty() && !b.songs.iter().any(from_youtube)));
        assert!(batches[0].note.as_deref().is_some_and(|n| n.contains("limiting")));
        assert!(batches[1..].iter().all(|b| b.note.is_none()), "said once");
        // SoundCloud's stand in for what the catalogue lacks.
        assert!(batches.iter().flat_map(|b| &b.songs).any(|t| crate::youtube::is_sound(&t.uri)));
    }
}
