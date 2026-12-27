//! Thin blocking wrapper over the Spotify Web API. Call from worker threads only.

use crate::auth::Auth;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const BASE: &str = "https://api.spotify.com/v1";

/// The signed-in account's web API, as last used: what Spotify's probe asks with.
static PROBER: Mutex<Option<Api>> = Mutex::new(None);

/// Whether Spotify's web API answers again: the account's own name, about the
/// smallest thing there is to ask. With no account signed in there is nothing to ask
/// with, and the gate opens (its own wait, Spotify's word, is over).
pub(crate) fn probe(pass: &crate::limits::Pass) -> crate::limits::Probe {
    use crate::limits::Probe;
    let Some(api) = PROBER.lock().unwrap().clone().filter(|_| !cfg!(test)) else { return Probe::Back };
    // (A refusal is told through the pass, with Spotify's own wait.)
    match api.get_with(pass, "/me") {
        Ok(_) => Probe::Back,
        // Any other answer is an answer.
        Err(e) if e.starts_with("Spotify returned") => Probe::Back,
        Err(_) => Probe::NoAnswer,
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub artist_id: String,
    /// Every credited artist as (name, id), for links to each one.
    pub credits: Vec<(String, String)>,
    /// Who put an upload up, once the record it carries is known: `name` and
    /// `artists` are then the record's own. Empty otherwise.
    pub uploader: String,
    /// Where whoever put an upload up is: their YouTube channel's or SoundCloud
    /// profile's link, as the listing it came from said. Empty for a record, and for
    /// an upload listed before this was kept (see `youtube::channel_of`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub channel: String,
    pub album: String,
    pub album_id: String,
    /// Small cover for rows.
    pub art: Option<String>,
    /// Larger cover for cards and the now-playing panel.
    pub art_big: Option<String>,
    pub duration_ms: u32,
    /// Which disc of its release it is on, where the release's own listing says (a
    /// Discogs release of several: see `discogs::disc_of`). None when it does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc: Option<u8>,
    /// Marked explicit by its catalogue (Spotify's `explicit`, Deezer's
    /// `explicit_lyrics`): the record as it was made, swearing and all. False when not,
    /// or not known. What matching wants a record's explicit copy by (see
    /// `youtube::source_for`), and what a music video's audio is chosen by (see
    /// `video::plays_own_sound`).
    pub explicit: bool,
    /// Said by Spotify not to be explicit: a clean record, wanted as one. False when
    /// explicit, or not known (`explicit` alone can't tell those apart; a song kept from
    /// before this was is not known).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clean: bool,
    /// When the song was put in the list it is shown in (a playlist, the liked songs),
    /// in unix seconds; 0 when that isn't known. Set as each list is read, from what
    /// Spotify or the times kept here say, and for a song put in a playlist here, when
    /// it was put in.
    pub added_at: u64,
    /// The list (album, playlist, radio…) this song was queued from, while it is in
    /// the queue: what Home's Jump back in counts it towards (see `jump`). Only the
    /// queue knows it, so it goes nowhere else: not to files, not to a party.
    #[serde(skip)]
    pub from: Option<Arc<crate::jump::Source>>,
}

impl Track {
    /// A Spotify song listed in a playlist or the liked songs that Spotify could not
    /// describe, even after asking again: shown greyed out, so the list is whole and
    /// it can be taken out, but never played (there is nothing to look it up by).
    pub fn unloaded(&self) -> bool {
        self.name.is_empty() && self.uri.starts_with("spotify:track:")
    }
}

/// An album, artist or playlist shown as a clickable card.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub sub: String,
    pub art: Option<String>,
    /// Release date for albums (`YYYY-MM-DD`), empty otherwise.
    pub date: String,
    /// The artists `sub` names, as (name, id), when it names them: each one is a link
    /// to their page.
    pub by: Vec<(String, String)>,
    /// When it was put in the library, in unix seconds (0 when not known), for the
    /// library's Recently added.
    pub added: u64,
    /// An album marked explicit by its catalogue (Deezer's `explicit_lyrics`; Spotify's
    /// albums carry no such mark, only their songs). False when not, or not known.
    pub explicit: bool,
}

#[derive(Default)]
pub struct Album {
    pub card: Card,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Default)]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    pub playlists: Vec<Card>,
}

#[derive(Clone)]
pub struct Api {
    auth: Arc<Auth>,
}

impl Api {
    /// The sign-in's token. The playback session takes it as well, whichever way
    /// the sign-in was made, so nothing has to be approved a second time.
    pub fn token(&self) -> Result<String, String> {
        self.auth.token()
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// Smallest image at least `want` pixels wide, else the largest available.
fn image(images: &Value, want: u64) -> Option<String> {
    let arr = images.as_array()?;
    arr.iter()
        .filter(|i| i["width"].as_u64().is_none_or(|w| w >= want))
        .next_back()
        .or(arr.first())
        .and_then(|i| i["url"].as_str())
        .map(str::to_owned)
}

fn artist_names(v: &Value) -> String {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

fn track(v: &Value, album: Option<&Card>) -> Option<Track> {
    let uri = v["uri"].as_str()?;
    if !uri.starts_with("spotify:track:") {
        return None; // local files and podcast episodes are not playable here
    }
    let (album_name, album_id, art, art_big) = match album {
        Some(c) => (c.name.clone(), c.id.clone(), c.art.clone(), c.art.clone()),
        None => {
            let (a, images) = (&v["album"], &v["album"]["images"]);
            (s(&a["name"]), s(&a["id"]), image(images, 64), image(images, 200))
        }
    };
    Some(Track {
        uri: uri.to_owned(),
        name: s(&v["name"]),
        artists: artist_names(&v["artists"]),
        artist_id: s(&v["artists"][0]["id"]),
        credits: v["artists"].as_array().into_iter().flatten().map(|a| (s(&a["name"]), s(&a["id"]))).collect(),
        album: album_name,
        album_id,
        art,
        art_big,
        duration_ms: v["duration_ms"].as_u64().unwrap_or(0) as u32,
        disc: None,
        explicit: v["explicit"].as_bool().unwrap_or(false),
        clean: v["explicit"].as_bool() == Some(false),
        uploader: String::new(),
        channel: String::new(),
        added_at: 0,
        from: None,
    })
}

fn album_card(v: &Value) -> Option<Card> {
    Some(Card {
        id: v["id"].as_str()?.to_owned(),
        name: s(&v["name"]),
        sub: artist_names(&v["artists"]),
        art: image(&v["images"], 200),
        date: s(&v["release_date"]),
        by: v["artists"].as_array().into_iter().flatten().map(|a| (s(&a["name"]), s(&a["id"]))).collect(),
        added: 0,
        explicit: false,
    })
}

/// How many follow the artists a service's last answers named, by their id: what a
/// search weighs two artists of nearly one name by (see `search::meant_artist_by`).
/// Kept in memory only, the last few hundred.
pub(crate) struct Fans(Mutex<Vec<(String, u64)>>);

impl Fans {
    pub(crate) const fn new() -> Fans {
        Fans(Mutex::new(Vec::new()))
    }

    pub(crate) fn note(&self, id: &str, fans: u64) {
        let mut all = self.0.lock().unwrap();
        all.retain(|(k, _)| k != id);
        all.push((id.to_owned(), fans));
        if all.len() > 400 {
            all.remove(0);
        }
    }

    pub(crate) fn of(&self, id: &str) -> Option<u64> {
        self.0.lock().unwrap().iter().find(|(k, _)| k == id).map(|(_, n)| *n)
    }
}

static FANS: Fans = Fans::new();

/// How many follow this artist on Spotify, when one of its answers said (see `Fans`).
pub(crate) fn fans(artist: &str) -> Option<u64> {
    FANS.of(artist)
}

/// An artist's entry with next to nothing behind it, as Spotify's search answers with
/// now and then, by the catalogue's rule (`catalog::too_few_fans`): fewer than 5
/// following with a picture, fewer than 25 without. One Spotify doesn't say the
/// following of is kept.
fn empty_stub(v: &Value) -> bool {
    let pictured = v["images"].as_array().is_some_and(|i| !i.is_empty());
    crate::catalog::too_few_fans(v["followers"]["total"].as_u64(), pictured)
}

fn artist_card(v: &Value) -> Option<Card> {
    if let (Some(id), Some(n)) = (v["id"].as_str(), v["followers"]["total"].as_u64()) {
        FANS.note(id, n);
    }
    Some(Card {
        id: v["id"].as_str()?.to_owned(),
        name: s(&v["name"]),
        sub: "Artist".into(),
        art: image(&v["images"], 200),
        date: String::new(),
        by: Vec::new(),
        added: 0,
        explicit: false,
    })
}

fn playlist_card(v: &Value) -> Option<Card> {
    Some(Card {
        id: v["id"].as_str()?.to_owned(),
        name: s(&v["name"]),
        sub: s(&v["owner"]["display_name"]),
        art: image(&v["images"], 200),
        date: String::new(),
        by: Vec::new(),
        added: 0,
        explicit: false,
    })
}

fn items<'a>(v: &'a Value) -> impl Iterator<Item = &'a Value> {
    v["items"].as_array().into_iter().flatten()
}

pub(crate) use crate::http::encode;

impl Api {
    /// False when noobify runs without a Spotify account.
    pub fn connected(&self) -> bool {
        self.auth.connected()
    }

    pub fn new(auth: Arc<Auth>) -> Self {
        Self { auth }
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        // (Signed in, it is what Spotify's probe asks with: see `probe`.)
        if self.connected() {
            *PROBER.lock().unwrap() = Some(self.clone());
        }
        let pass = crate::limits::SPOTIFY.gate().map_err(|no| no.to_string())?;
        self.get_with(&pass, path)
    }

    /// `get`, with leave to ask: Spotify's gate's (see `limits`). Spotify's limit is
    /// the app's as a whole, over its last half minute of requests, and every 429 says
    /// how long to wait ("Retry-After"): that long, nothing is asked of it.
    fn get_with(&self, pass: &crate::limits::Pass, path: &str) -> Result<Value, String> {
        let url = if path.starts_with("http") { path.to_owned() } else { format!("{BASE}{path}") };
        let token = self.auth.token()?;
        let what = url.trim_start_matches(BASE).split('?').next().unwrap_or_default().to_owned();
        let limited = || crate::limits::words("Spotify", crate::limits::SPOTIFY.minutes());
        for _ in 0..2 {
            crate::trace(&format!("get {what}"));
            let mut r = crate::http::get(&url)
                .config()
                .http_status_as_error(false)
                .timeout_global(Some(Duration::from_secs(15)))
                .build()
                .header("Authorization", format!("Bearer {token}"))
                .call()
                .map_err(|e| e.to_string())?;
            match r.status().as_u16() {
                200..=299 => return r.body_mut().read_json().map_err(|e| e.to_string()),
                429 => {
                    // A short wait is worth one more try. A long one means this kind of
                    // request is shut for now: stop asking, so nothing sits waiting on it.
                    let wait = crate::youtube::retry_after(&r).unwrap_or(30);
                    if wait <= 2 {
                        std::thread::sleep(Duration::from_secs(wait.max(1)));
                        continue;
                    }
                    crate::trace(&format!("spotify: 429 for {what}, wait {wait}s"));
                    pass.refused(Some(wait));
                    return Err(limited());
                }
                c => return Err(format!("Spotify returned {c} (status) for {what}")),
            }
        }
        pass.refused(Some(2));
        Err(limited())
    }

    /// Walks a paged listing, handing each page to `f`. Stops early when `f` returns false.
    fn paged(&self, first: &str, mut f: impl FnMut(&Value) -> bool) -> Result<(), String> {
        let mut next = Some(first.to_owned());
        while let Some(url) = next {
            let page = self.get(&url)?;
            if !f(&page) {
                break;
            }
            next = page["next"].as_str().map(str::to_owned);
        }
        Ok(())
    }

    pub fn playlist(&self, id: &str, mut f: impl FnMut(Vec<Track>) -> bool) -> Result<(), String> {
        // Spotify renamed `/tracks` + `track` to `/items` + `item`; accept either.
        let mut page = |p: &Value| {
            f(items(p)
                .filter_map(|i| {
                    let mut t = track(i.get("item").filter(|v| v.is_object()).unwrap_or(&i["track"]), None)?;
                    t.added_at = i["added_at"].as_str().and_then(crate::stats::unix_of).unwrap_or(0);
                    Some(t)
                })
                .collect())
        };
        match self.paged(&format!("/playlists/{id}/items?limit=50"), &mut page) {
            Err(e) if e.contains("returned 404") => self.paged(&format!("/playlists/{id}/tracks?limit=50"), &mut page),
            r => r,
        }
    }

    pub fn album(&self, id: &str) -> Result<Album, String> {
        let v = self.get(&format!("/albums/{id}"))?;
        let card = album_card(&v).ok_or("Album not found")?;
        let mut tracks: Vec<Track> = items(&v["tracks"]).filter_map(|t| track(t, Some(&card))).collect();
        if let Some(next) = v["tracks"]["next"].as_str() {
            self.paged(next, |p| {
                tracks.extend(items(p).filter_map(|t| track(t, Some(&card))));
                true
            })?;
        }
        Ok(Album { card, tracks })
    }

    pub fn artist_albums(&self, id: &str) -> Result<Vec<Card>, String> {
        let url = |limit| format!("/artists/{id}/albums?include_groups=album,single&limit={limit}");
        let v = self.get(&url(50)).or_else(|_| self.get(&url(10)))?;
        Ok(items(&v).filter_map(album_card).collect())
    }

    /// Not available to every app any more, so callers treat failure as "none".
    pub fn artist_top_tracks(&self, id: &str) -> Result<Vec<Track>, String> {
        let v = self.get(&format!("/artists/{id}/top-tracks"))?;
        Ok(v["tracks"].as_array().into_iter().flatten().filter_map(|t| track(t, None)).collect())
    }

    /// The last 50 songs played on this account, newest first, each with when it was
    /// played (unix seconds, 0 when Spotify didn't say).
    pub fn recently_played(&self) -> Result<Vec<(Track, u64)>, String> {
        Ok(played(&self.get("/me/player/recently-played?limit=50")?))
    }

    /// The account's most played artists over `range` ("short_term": about four
    /// weeks, "medium_term": about six months, "long_term": all the account's years),
    /// the first `limit` (at most 50).
    pub fn top_artists_in(&self, range: &str, limit: u32) -> Result<Vec<Card>, String> {
        let v = self.get(&top_path("artists", range, limit))?;
        Ok(items(&v).filter_map(artist_card).collect())
    }

    /// The account's most played songs over `range` (see `top_artists_in`), the first 50.
    pub fn top_tracks_in(&self, range: &str) -> Result<Vec<Track>, String> {
        let v = self.get(&top_path("tracks", range, 50))?;
        Ok(items(&v).filter_map(|t| track(t, None)).collect())
    }

    pub fn top_artists(&self) -> Result<Vec<Card>, String> {
        self.top_artists_in("medium_term", 20)
    }

    /// Songs only, the first `limit` (for a stand-in: see `standin`).
    pub fn search_tracks(&self, q: &str, limit: usize) -> Result<Vec<Track>, String> {
        let v = self.get(&format!("/search?q={}&type=track&limit={limit}", encode(q)))?;
        Ok(items(&v["tracks"]).filter_map(|t| track(t, None)).collect())
    }

    pub fn search(&self, q: &str) -> Result<SearchResults, String> {
        let v = self.get(&format!("/search?q={}&type=track,album,artist,playlist&limit=10", encode(q)))?;
        Ok(SearchResults {
            tracks: items(&v["tracks"]).filter_map(|t| track(t, None)).collect(),
            albums: items(&v["albums"]).filter_map(album_card).collect(),
            artists: items(&v["artists"]).filter(|a| !empty_stub(a)).filter_map(artist_card).collect(),
            playlists: items(&v["playlists"]).filter_map(playlist_card).collect(),
        })
    }
}

/// Where the account's top `kind` ("artists" or "tracks") over `range` are asked for:
/// one of Spotify's three ranges (any other is taken for "medium_term", Spotify's own
/// default), at most 50 of them.
fn top_path(kind: &str, range: &str, limit: u32) -> String {
    let range = if ["short_term", "medium_term", "long_term"].contains(&range) { range } else { "medium_term" };
    format!("/me/top/{kind}?time_range={range}&limit={}", limit.clamp(1, 50))
}

/// The songs in an answer from recently played, each with when it was played.
fn played(v: &Value) -> Vec<(Track, u64)> {
    items(v).filter_map(|i| Some((track(&i["track"], None)?, i["played_at"].as_str().and_then(crate::stats::unix_of).unwrap_or(0)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song's explicit mark is read from the Web API's `explicit` (as its track
    /// object has it); a song without one is not explicit. Spotify's albums have no
    /// such mark.
    #[test]
    fn spotify_says_which_songs_are_explicit() {
        let song = |explicit: Option<bool>| {
            let mut v = serde_json::json!({ "uri": "spotify:track:7KXjTSCq5nL1LoYtL7XAwS", "name": "HUMBLE.", "duration_ms": 177000, "artists": [{ "name": "Kendrick Lamar", "id": "2YZyLoL8N0Wb9xBt1NhZWg" }], "album": { "name": "DAMN.", "id": "4eLPsYPBmXABThSJ821sqY", "images": [] } });
            if let Some(e) = explicit {
                v["explicit"] = e.into();
            }
            track(&v, None).unwrap()
        };
        assert!(song(Some(true)).explicit && !song(Some(true)).clean);
        assert!(!song(Some(false)).explicit && song(Some(false)).clean);
        assert!(!song(None).explicit && !song(None).clean, "not said, not known");
        // Kept as it was said.
        let kept = |t: Track| serde_json::from_str::<Track>(&serde_json::to_string(&t).unwrap()).unwrap().clean;
        assert!(kept(song(Some(false))) && !kept(song(Some(true))) && !kept(song(None)));
        let album = album_card(&serde_json::json!({ "id": "4eLPsYPBmXABThSJ821sqY", "name": "DAMN.", "artists": [], "images": [], "release_date": "2017-04-14" })).unwrap();
        assert!(!album.explicit);
        // (Kept before the mark was: read back as not explicit.)
        let old: Track = serde_json::from_str(r#"{"uri":"spotify:track:x","name":"Song"}"#).unwrap();
        assert!(!old.explicit && !old.clean);
    }

    #[test]
    fn top_lists_are_asked_for_over_each_range() {
        assert_eq!(top_path("tracks", "short_term", 50), "/me/top/tracks?time_range=short_term&limit=50");
        assert_eq!(top_path("artists", "long_term", 50), "/me/top/artists?time_range=long_term&limit=50");
        assert_eq!(top_path("artists", "medium_term", 20), "/me/top/artists?time_range=medium_term&limit=20");
        // Anything else is Spotify's own default, and never more than it gives.
        assert_eq!(top_path("tracks", "forever", 500), "/me/top/tracks?time_range=medium_term&limit=50");
    }

    #[test]
    fn recently_played_keeps_when_each_was_played() {
        let v = serde_json::json!({"items": [
            {"played_at": "2026-11-29T21:15:03.512Z", "track": {"uri": "spotify:track:6habFhsOp2NvshLv26DqMb", "name": "Despacito", "duration_ms": 228000, "artists": [{"name": "Luis Fonsi", "id": "a"}], "album": {"name": "VIDA", "id": "b", "images": []}}},
            {"track": {"uri": "spotify:track:0VjIjW4GlUZAMYd2vXMi3b", "name": "Blinding Lights", "duration_ms": 200040, "artists": [{"name": "The Weeknd", "id": "c"}], "album": {"name": "After Hours", "id": "d", "images": []}}}
        ]});
        let got = played(&v);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].0.name.as_str(), got[0].1), ("Despacito", crate::stats::unix_of("2026-11-29T21:15:03Z").unwrap()));
        assert_eq!(got[1].1, 0);
    }

    #[test]
    fn songs_kept_before_dates_were_still_load() {
        // A song as kept before `added_at` was: in a saved page, the liked songs, a playlist.
        let old = r#"{"uri":"spotify:track:a","name":"Low Tide","artists":"Vela","album":"Glass Hours","duration_ms":201000}"#;
        let t: super::Track = serde_json::from_str(old).unwrap();
        assert_eq!((t.name.as_str(), t.added_at), ("Low Tide", 0));
    }

    #[test]
    fn spotifys_dates_are_read() {
        assert_eq!(crate::stats::unix_of("2018-05-11T12:00:00Z"), Some(1_526_040_000));
        assert_eq!(crate::stats::unix_of("2018-05-11 12:00"), Some(1_526_040_000));
        assert_eq!(crate::stats::unix_of(""), None);
    }

    #[test]
    fn dead_stub_artists_are_told_from_small_ones() {
        let v = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        // No picture and nobody following: nothing behind the entry.
        assert!(empty_stub(&v(r#"{"id": "stub1", "name": "Sexy Red", "images": [], "followers": {"total": 0}, "popularity": 0}"#)));
        assert!(empty_stub(&v(r#"{"id": "stub2", "name": "Sexy Red", "followers": {"total": 0}}"#)));
        // As the catalogue: with a picture, 4 following is too few and 5 enough; without,
        // 24 too few and 25 enough.
        let pic = r#""images": [{"url": "https://i.scdn.co/image/x", "width": 320}]"#;
        assert!(empty_stub(&v(&format!(r#"{{"id": "a", "name": "Small", {pic}, "followers": {{"total": 4}}}}"#))));
        assert!(!empty_stub(&v(&format!(r#"{{"id": "a", "name": "Small", {pic}, "followers": {{"total": 5}}}}"#))));
        assert!(empty_stub(&v(r#"{"id": "b", "name": "Small", "images": [], "followers": {"total": 24}, "popularity": 0}"#)));
        assert!(!empty_stub(&v(r#"{"id": "b", "name": "Small", "images": [], "followers": {"total": 25}, "popularity": 0}"#)));
        // Spotify not saying how many follow them: not known to be empty.
        assert!(!empty_stub(&v(r#"{"id": "c", "name": "Unsaid", "images": [], "popularity": 0}"#)));
        assert!(!empty_stub(&v(r#"{"id": "d", "name": "Unsaid", "images": []}"#)));
        // Followers are kept for the search to weigh two artists of nearly one name by.
        let card = artist_card(&v(r#"{"id": "fans-test-1", "name": "Sexyy Red", "images": [], "followers": {"total": 4200000}, "popularity": 80}"#)).unwrap();
        assert_eq!((card.name.as_str(), fans("fans-test-1"), fans("fans-test-none")), ("Sexyy Red", Some(4_200_000), None));
    }
}
