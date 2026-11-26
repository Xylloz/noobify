//! The top bar's search: everything asked at once (YouTube, SoundCloud, Spotify or the
//! open catalogue), and what each says put together into one list of songs, the
//! records first. The search page shows it; "Choose a version" asks it the same way
//! for the song it is choosing for (see `versions`).

use crate::api::{Card, SearchResults, Track};
use crate::{catalog, lyrics, youtube};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Where a search's answers come from. `Web` asks the real ones; the tests' stand-ins
/// count what is asked.
pub trait Sources: Send + Sync {
    /// YouTube's songs for the words.
    fn youtube(&self, query: &str) -> Vec<Track>;
    /// SoundCloud's tracks for the words that play without a subscription.
    fn soundcloud(&self, query: &str) -> Vec<Track>;
    /// The open catalogue's songs, albums and artists.
    fn catalogue(&self, query: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>);
    /// Spotify's answer; `None` when no account is signed in.
    fn spotify(&self, query: &str) -> Option<Result<SearchResults, String>>;
    /// A Spotify album's songs.
    fn spotify_album(&self, id: &str) -> Option<Vec<Track>>;
    /// A catalogue album's songs, the most played first.
    fn catalogue_album(&self, id: &str) -> Vec<Track>;
}

/// The real sources, Spotify through this account (when there is one).
pub struct Web(pub Option<crate::api::Api>);

impl Sources for Web {
    fn youtube(&self, query: &str) -> Vec<Track> {
        youtube::search_songs(query)
    }
    fn soundcloud(&self, query: &str) -> Vec<Track> {
        youtube::sound_playable(youtube::sound_search(query, 20).into_iter().map(|(t, _)| t).collect())
    }
    fn catalogue(&self, query: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>) {
        catalog::search(query)
    }
    fn spotify(&self, query: &str) -> Option<Result<SearchResults, String>> {
        self.0.as_ref().filter(|a| a.connected()).map(|a| a.search(query))
    }
    fn spotify_album(&self, id: &str) -> Option<Vec<Track>> {
        self.0.as_ref()?.album(id).ok().map(|a| a.tracks)
    }
    fn catalogue_album(&self, id: &str) -> Vec<Track> {
        catalog::album_songs(id)
    }
}

/// A search's songs, and what else came with them for the page.
#[derive(Default)]
pub struct Songs {
    /// In the order shown (see `order`).
    pub tracks: Vec<Track>,
    /// How many records lead.
    pub lead: usize,
    pub from_spotify: usize,
    pub from_youtube: usize,
    /// The records are the open catalogue's (no Spotify, or Spotify would not answer).
    pub from_catalogue: bool,
    /// The album the search names, with its songs.
    pub meant: Option<(Card, Vec<Track>)>,
    /// Spotify's whole answer, when it gave one.
    pub spotify: Option<SearchResults>,
    /// The catalogue's albums and artists.
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
}

/// Searches everywhere at once for `q`; YouTube only with `youtube` (nothing at all
/// is asked of it otherwise). Gives the songs as soon as all but SoundCloud have
/// answered, and SoundCloud's still on their way: its search takes 3 to 5 seconds,
/// and finding which of its songs anyone may play about 4 more.
pub fn songs(src: Arc<dyn Sources>, q: &str, youtube: bool) -> Result<(Songs, JoinHandle<Vec<Track>>), String> {
    // The records themselves lead (they know their album and artist), then YouTube's uploads.
    let ask = |f: fn(&dyn Sources, &str) -> Vec<Track>| {
        let (src, q) = (src.clone(), q.to_owned());
        std::thread::spawn(move || f(&*src, &q))
    };
    let videos = youtube.then(|| ask(|s, q| s.youtube(q)));
    let sounds = ask(|s, q| s.soundcloud(q));
    // The open catalogue says which records there are: without Spotify, and when
    // Spotify will not answer (it limits how often its search may be asked), so the
    // records still lead and not whatever upload YouTube puts first.
    let records = {
        let (src, q) = (src.clone(), q.to_owned());
        std::thread::spawn(move || src.catalogue(&q))
    };
    let spotify = src.spotify(q);
    let from_catalogue = !matches!(spotify, Some(Ok(_)));
    // (The catalogue's albums are kept either way: they say which album a search
    // names, however it is typed.)
    let (records, albums, artists) = records.join().unwrap_or_default();
    let records = if from_catalogue { records } else { Vec::new() };
    let mut tracks = videos.map(|v| v.join().unwrap_or_default()).unwrap_or_default();
    let found = match spotify {
        Some(Ok(found)) => Some(found),
        Some(Err(e)) if tracks.is_empty() && records.is_empty() => return Err(e),
        _ => None,
    };
    let from_spotify = found.as_ref().map_or(0, |f| f.tracks.len());
    // A search that names an album ("iceman", "drake icemans") is answered with its
    // songs too, the most played first, two for each other song, and the album itself
    // leads the page.
    let spotify_albums = found.as_ref().map(|f| f.albums.as_slice()).unwrap_or_default();
    let meant = match catalog::meant_album(q, spotify_albums) {
        Some(a) => src.spotify_album(&a.id).map(|songs| (a.clone(), songs)),
        None => catalog::meant_album(q, &albums).map(|a| (a.clone(), src.catalogue_album(&a.id))),
    };
    // (A single named like the search is the song itself, not an album.)
    let meant = meant.filter(|(_, songs)| songs.len() >= 4);
    let others: Vec<Track> = found.iter().flat_map(|f| f.tracks.iter().cloned()).chain(records).collect();
    let mixed: Vec<Track> = match &meant {
        Some((_, songs)) => {
            let (mut a, mut b) = (songs.iter().take(10).cloned(), others.into_iter());
            let mut mixed = Vec::new();
            loop {
                let before = mixed.len();
                mixed.extend(a.next().into_iter().chain(a.next()).chain(b.next()));
                if mixed.len() == before {
                    break mixed;
                }
            }
        }
        None => others,
    };
    let mut known: Vec<Track> = Vec::new();
    // A song is often listed once per album, single and deluxe edition it is on: the
    // first of those alike stands for them all.
    for t in mixed {
        let alike = |k: &Track| lyrics::norm(&k.name) == lyrics::norm(&t.name) && crate::lead_artist(k) == crate::lead_artist(&t) && k.duration_ms.abs_diff(t.duration_ms) <= 2000;
        if !known.iter().any(alike) {
            known.push(t);
        }
    }
    // And an upload that is one of those very recordings, with no picture of its own,
    // is that song a second time.
    tracks.retain(|t| !known.iter().any(|k| youtube::same_recording(k, t)));
    let from_youtube = tracks.len();
    // (Naming an album, its songs lead: up to 15 records before YouTube's.)
    let (tracks, lead) = order(known, tracks, if meant.is_some() { 15 } else { 5 });
    let songs = Songs { tracks, lead, from_spotify, from_youtube, from_catalogue, meant, spotify: found, albums, artists };
    Ok((songs, sounds))
}

/// A search's songs in the order shown: the records lead (five of them), then the
/// uploads, then the rest of the records. Except that YouTube's own first answer
/// leads when it names a song none of those five records is: YouTube is nearly always
/// right about which song is meant, and the catalogue can lack it altogether (it has
/// no "Money Trees" by Kendrick Lamar, only covers). Also how many records lead.
pub fn order(mut known: Vec<Track>, mut uploads: Vec<Track>, lead: usize) -> (Vec<Track>, usize) {
    let rest = known.split_off(known.len().min(lead));
    let first = uploads.first().map(|t| {
        let (artist, title, sure) = lyrics::wanted(t);
        let (artist, title) = (lyrics::norm(&artist), lyrics::norm(&title));
        let missing = !known.iter().any(|k| {
            let (by, name) = (lyrics::norm(&k.artists), lyrics::norm(&k.name));
            (by.contains(&artist) || artist.contains(&by)) && (name.contains(&title) || title.contains(&name))
        });
        sure && !artist.is_empty() && missing
    });
    let lead = known.len();
    let mut out: Vec<Track> = Vec::new();
    if first == Some(true) {
        out.push(uploads.remove(0));
    }
    out.extend(known);
    out.extend(uploads);
    out.extend(rest);
    (out, lead)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Canned answers, and what was asked of each.
    #[derive(Default)]
    pub(crate) struct Canned {
        pub youtube: Vec<Track>,
        pub soundcloud: Vec<Track>,
        pub catalogue: Vec<Track>,
        pub spotify: Option<Vec<Track>>,
        pub asked: Mutex<Vec<(&'static str, String)>>,
    }

    impl Canned {
        pub(crate) fn asked_of(&self, service: &str) -> Vec<String> {
            self.asked.lock().unwrap().iter().filter(|(s, _)| *s == service).map(|(_, q)| q.clone()).collect()
        }
        fn note(&self, service: &'static str, q: &str) {
            self.asked.lock().unwrap().push((service, q.to_owned()));
        }
    }

    impl Sources for Canned {
        fn youtube(&self, q: &str) -> Vec<Track> {
            self.note("YouTube", q);
            self.youtube.clone()
        }
        fn soundcloud(&self, q: &str) -> Vec<Track> {
            self.note("SoundCloud", q);
            self.soundcloud.clone()
        }
        fn catalogue(&self, q: &str) -> (Vec<Track>, Vec<Card>, Vec<Card>) {
            self.note("catalogue", q);
            (self.catalogue.clone(), Vec::new(), Vec::new())
        }
        fn spotify(&self, q: &str) -> Option<Result<SearchResults, String>> {
            let tracks = self.spotify.clone()?;
            self.note("Spotify", q);
            Some(Ok(SearchResults { tracks, ..Default::default() }))
        }
        fn spotify_album(&self, _: &str) -> Option<Vec<Track>> {
            None
        }
        fn catalogue_album(&self, _: &str) -> Vec<Track> {
            Vec::new()
        }
    }

    pub(crate) fn song(uri: &str, artist: &str, name: &str, secs: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artist.into(), duration_ms: secs * 1000, ..Default::default() }
    }

    #[test]
    fn records_lead_then_uploads_and_editions_of_one_song_count_once() {
        let src = Arc::new(Canned {
            catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180), song("deezer:2", "Vela", "Low Tide", 181), song("deezer:3", "Vela", "High Tide", 200)],
            youtube: vec![song("youtube:aaaaaaaaaaa", "Vela - Topic", "Low Tide (Live)", 240)],
            ..Default::default()
        });
        let (found, sounds) = songs(src.clone(), "vela low tide", true).unwrap();
        let uris: Vec<&str> = found.tracks.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(uris, ["deezer:1", "deezer:3", "youtube:aaaaaaaaaaa"]);
        assert!(found.from_catalogue);
        assert_eq!((found.lead, found.from_youtube), (2, 1));
        assert!(sounds.join().unwrap().is_empty());
        assert_eq!(src.asked_of("YouTube"), ["vela low tide"]);
    }

    #[test]
    fn without_youtube_nothing_is_asked_of_it() {
        let src = Arc::new(Canned { youtube: vec![song("youtube:aaaaaaaaaaa", "Vela", "Low Tide", 180)], catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180)], ..Default::default() });
        let (found, _) = songs(src.clone(), "vela low tide", false).unwrap();
        assert!(src.asked_of("YouTube").is_empty());
        assert_eq!(found.from_youtube, 0);
        assert!(found.tracks.iter().all(|t| !youtube::is_video(&t.uri)));
        assert_eq!(src.asked_of("catalogue"), ["vela low tide"]);
    }

    #[test]
    fn spotifys_records_stand_in_for_the_catalogues() {
        let src = Arc::new(Canned { spotify: Some(vec![song("spotify:track:1", "Vela", "Low Tide", 180)]), catalogue: vec![song("deezer:1", "Vela", "Low Tide", 180)], ..Default::default() });
        let (found, _) = songs(src, "vela low tide", true).unwrap();
        assert!(!found.from_catalogue);
        assert_eq!(found.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["spotify:track:1"]);
    }
}
