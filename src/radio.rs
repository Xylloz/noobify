//! Song radio and artist radio: songs like one song (or one artist), whatever it
//! plays from. Found the way For You, the Dig and Up next find theirs: what Last.fm's
//! listeners play alongside it, what YouTube plays after it, the catalogue's station
//! for its artist and the artists next to them. Spotify's own station is one more
//! source when signed in to it, never the only one: it can answer with nothing.

use crate::api::{Card, Track};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// How many songs a station starts with.
pub const LENGTH: usize = 50;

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
fn who(t: &Track) -> String {
    crate::lyrics::norm(crate::lyrics::wanted(t).0.split([',', '&']).next().unwrap_or_default())
}

fn same(a: &str, b: &str) -> bool {
    a == b || (a.len() > 2 && b.len() > 2 && (a.contains(b) || b.contains(a)))
}

/// The station: the seed first, then the sources taking turns, one song each, so no
/// one source decides it. No artist twice within `STRETCH` songs; the seed's artist
/// only on every `own_every`th song, `own_most` times at most; no song twice (by its
/// artist and title, so the video and the record of one song count as one).
pub fn mix(seed: &Track, found: Found, (own_every, own_most): (usize, usize)) -> Vec<Track> {
    let song = |t: &Track| format!("{}|{}", who(t), crate::lyrics::norm(&crate::lyrics::wanted(t).1));
    let first = who(seed);
    let mut out = vec![seed.clone()];
    let mut songs = vec![song(seed)];
    let mut lists: Vec<Vec<Track>> = found.similar.into_iter().filter(|l| !l.is_empty()).collect();
    let mut own = found.own;
    let (mut turn, mut owned) = (0, 0);
    // Takes the first song of `list` that fits now, leaving those whose artist was
    // heard too lately for later; songs already in go for good.
    let take = |list: &mut Vec<Track>, out: &[Track], songs: &[String], theirs: bool| -> Option<Track> {
        list.retain(|t| !t.uri.is_empty() && !songs.contains(&song(t)) && !out.iter().any(|o| o.uri == t.uri));
        let lately: Vec<String> = out.iter().rev().take(STRETCH).map(who).collect();
        let at = list.iter().position(|t| {
            let by = who(t);
            if same(&by, &first) { theirs } else { !theirs && !lately.iter().any(|l| same(l, &by)) }
        })?;
        Some(list.remove(at))
    };
    while out.len() < LENGTH {
        let theirs = own_every > 0 && out.len() % own_every == 0 && owned < own_most;
        let mut picked = None;
        if theirs {
            picked = take(&mut own, &out, &songs, true);
            for list in lists.iter_mut() {
                if picked.is_some() {
                    break;
                }
                picked = take(list, &out, &songs, true);
            }
        }
        if picked.is_none() {
            for k in 0..lists.len() {
                let i = (turn + k) % lists.len();
                if let Some(t) = take(&mut lists[i], &out, &songs, false) {
                    turn = i + 1;
                    picked = Some(t);
                    break;
                }
            }
        }
        // Nothing else fits: the artist's own, whatever the spacing, rather than an end.
        if picked.is_none() && owned < own_most {
            picked = take(&mut own, &out, &songs, true);
        }
        let Some(t) = picked else { break };
        if same(&who(&t), &first) {
            owned += 1;
        }
        songs.push(song(&t));
        out.push(t);
    }
    out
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
/// else its upload on YouTube.
fn playable(artist: &str, title: &str) -> Option<Track> {
    crate::catalog::find(artist, title).or_else(|| crate::youtube::search_counted(&format!("{artist} {title}")).into_iter().next().map(|(t, _)| t))
}

/// Everything found around `seed`: Last.fm's listeners' picks, what YouTube plays
/// after it (after its upload, for a song from elsewhere), the catalogue's station
/// for its artist and the artists next to them, and `station` (Spotify's, when there
/// is one to ask). At most eight lookups at once.
fn gather(seed: &Track, station: &(dyn Fn() -> Vec<Track> + Sync)) -> Found {
    let (artist, title, _) = crate::lyrics::wanted(seed);
    let turn = crate::now_secs() as usize / 600;
    let (listeners, after, catalogue, (own, adjacent), spotify) = std::thread::scope(|s| {
        let listeners = s.spawn(|| {
            let pairs = crate::lastfm::similar_tracks(&artist, &title, 16);
            let pairs: Vec<(String, String)> = if pairs.is_empty() {
                // Not known there as a song: the best known song of each similar artist.
                crate::lastfm::similar_artists(&artist, 10).into_iter().map(|a| (a, String::new())).collect()
            } else {
                pairs
            };
            let jobs: Vec<Box<dyn FnOnce() -> Option<Track> + Send>> = pairs
                .into_iter()
                .map(|(a, t)| -> Box<dyn FnOnce() -> Option<Track> + Send> {
                    Box::new(move || if t.is_empty() { crate::catalog::artist(&a).and_then(|c| crate::catalog::top(&c.id, 1).into_iter().next()) } else { playable(&a, &t) })
                })
                .collect();
            some_at_a_time(jobs).into_iter().flatten().collect::<Vec<Track>>()
        });
        let after = s.spawn(|| {
            if crate::youtube::is_video(&seed.uri) || crate::youtube::is_sound(&seed.uri) {
                return crate::dig::similar(seed);
            }
            // A song from elsewhere: what YouTube plays after its upload.
            let upload = crate::youtube::search_counted(&format!("{artist} {title}")).into_iter().map(|(t, _)| t).find(|t| same(&who(t), &who(seed)));
            upload.map(|t| crate::dig::similar(&t)).unwrap_or_default()
        });
        let catalogue = s.spawn(|| crate::catalog::station_of(seed));
        let around = s.spawn(|| crate::catalog::around(seed, turn));
        let spotify = station();
        (listeners.join().unwrap_or_default(), after.join().unwrap_or_default(), catalogue.join().unwrap_or_default(), around.join().unwrap_or_default(), spotify)
    });
    let keep = |list: Vec<Track>| -> Vec<Track> { list.into_iter().filter(|t| !crate::dig::unwanted(t)).collect() };
    Found { similar: vec![keep(listeners), keep(spotify), keep(after), keep(catalogue), keep(adjacent)], own: keep(own) }
}

/// Songs like this one, it first: what every "Go to song radio" opens.
/// `station`: Spotify's station for it, or nothing.
pub fn song(seed: &Track, station: &(dyn Fn() -> Vec<Track> + Sync)) -> Vec<Track> {
    let key = format!("song {}", seed.uri);
    if let Some(kept) = made().lock().unwrap().get(&key) {
        return kept.clone();
    }
    let out = mix(seed, gather(seed, station), SONG_OWN);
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
    let mut found = gather(&seed, station);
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
}
