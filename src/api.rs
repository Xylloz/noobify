//! Thin blocking wrapper over the Spotify Web API. Call from worker threads only.

use crate::auth::Auth;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BASE: &str = "https://api.spotify.com/v1";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    pub artist_id: String,
    /// Every credited artist as (name, id), for links to each one.
    pub credits: Vec<(String, String)>,
    pub album: String,
    pub album_id: String,
    /// Small cover for rows.
    pub art: Option<String>,
    /// Larger cover for cards and the now-playing panel.
    pub art_big: Option<String>,
    pub duration_ms: u32,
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
}

#[derive(Default)]
pub struct Album {
    pub card: Card,
    pub tracks: Vec<Track>,
}

#[derive(Default)]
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
    })
}

fn album_card(v: &Value) -> Option<Card> {
    Some(Card {
        id: v["id"].as_str()?.to_owned(),
        name: s(&v["name"]),
        sub: artist_names(&v["artists"]),
        art: image(&v["images"], 200),
        date: s(&v["release_date"]),
    })
}

fn artist_card(v: &Value) -> Option<Card> {
    Some(Card {
        id: v["id"].as_str()?.to_owned(),
        name: s(&v["name"]),
        sub: "Artist".into(),
        art: image(&v["images"], 200),
        date: String::new(),
    })
}

fn playlist_card(v: &Value) -> Option<Card> {
    Some(Card {
        id: v["id"].as_str()?.to_owned(),
        name: s(&v["name"]),
        sub: s(&v["owner"]["display_name"]),
        art: image(&v["images"], 200),
        date: String::new(),
    })
}

fn items<'a>(v: &'a Value) -> impl Iterator<Item = &'a Value> {
    v["items"].as_array().into_iter().flatten()
}

fn encode(q: &str) -> String {
    q.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl Api {
    /// False when noobify runs without a Spotify account.
    pub fn connected(&self) -> bool {
        self.auth.connected()
    }

    pub fn new(auth: Arc<Auth>) -> Self {
        Self { auth }
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        let url = if path.starts_with("http") { path.to_owned() } else { format!("{BASE}{path}") };
        let token = self.auth.token()?;
        let what = url.trim_start_matches(BASE).split('?').next().unwrap_or_default().to_owned();
        // Requests of one kind share a rate limit ("/artists/<id>/albums" for any id).
        let family: String = what.split('/').map(|part| if part.len() == 22 { "*" } else { part }).collect::<Vec<_>>().join("/");
        static LIMITED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
        let limited = "Spotify is rate-limiting this app; try again in a minute".to_owned();
        if LIMITED.lock().unwrap().iter().any(|(f, until)| *f == family && Instant::now() < *until) {
            return Err(limited);
        }
        for _ in 0..2 {
            crate::trace(&format!("get {what}"));
            let mut r = ureq::get(&url)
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
                    let wait = r.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(30);
                    if wait <= 2 {
                        std::thread::sleep(Duration::from_secs(wait.max(1)));
                        continue;
                    }
                    crate::trace(&format!("limited {family} for {wait}s"));
                    let mut list = LIMITED.lock().unwrap();
                    list.retain(|(f, _)| *f != family);
                    list.push((family, Instant::now() + Duration::from_secs(wait.min(900))));
                    return Err(limited);
                }
                c => return Err(format!("Spotify returned {c} for {what}")),
            }
        }
        Err(limited)
    }

    /// A change (PUT, POST or DELETE). Tries each path in turn, because Spotify is
    /// part-way through renaming these endpoints and apps see one set or the other.
    fn change(&self, method: &str, paths: &[String], body: &Value) -> Result<Value, String> {
        let token = self.auth.token()?;
        let mut last = String::new();
        for path in paths {
            let url = format!("{BASE}{path}");
            let auth = format!("Bearer {token}");
            let sent = match method {
                "PUT" => ureq::put(&url).header("Authorization", &auth).send_json(body),
                "POST" => ureq::post(&url).header("Authorization", &auth).send_json(body),
                _ => ureq::delete(&url).header("Authorization", &auth).force_send_body().send_json(body),
            };
            match sent {
                Ok(mut r) => return Ok(r.body_mut().read_json().unwrap_or(Value::Null)),
                Err(ureq::Error::StatusCode(c @ (401 | 403))) => {
                    last = format!("Spotify refused ({c}). Sign out and back in once to grant noobify permission to edit your library.");
                }
                Err(ureq::Error::StatusCode(c)) => last = format!("Spotify returned {c} for {}", path.split('?').next().unwrap_or_default()),
                Err(e) => return Err(e.to_string()),
            }
        }
        Err(last)
    }

    /// Remote-control calls for the official Spotify app (`/me/player/...`).
    pub fn put(&self, path: &str, body: &Value) -> Result<(), String> {
        self.change("PUT", &[path.to_owned()], body).map(|_| ())
    }

    /// Adds a song to Liked Songs, or removes it.
    pub fn set_liked(&self, uri: &str, on: bool) -> Result<(), String> {
        let id = uri.rsplit(':').next().unwrap_or_default();
        let paths = [format!("/me/library?uris={}", encode(uri)), format!("/me/tracks?ids={id}")];
        self.change(if on { "PUT" } else { "DELETE" }, &paths, &Value::Null).map(|_| ())
    }

    /// Which of these songs are in Liked Songs.
    pub fn are_liked(&self, uris: &[String]) -> Result<Vec<(String, bool)>, String> {
        let mut out = Vec::new();
        for chunk in uris.chunks(40) {
            let ids: Vec<&str> = chunk.iter().map(|u| u.rsplit(':').next().unwrap_or_default()).collect();
            let v = self
                .get(&format!("/me/library/contains?uris={}", encode(&chunk.join(","))))
                .or_else(|_| self.get(&format!("/me/tracks/contains?ids={}", ids.join(","))))?;
            let flags = v.as_array().ok_or("unexpected answer")?;
            out.extend(chunk.iter().cloned().zip(flags.iter().map(|f| f.as_bool().unwrap_or(false))));
        }
        Ok(out)
    }

    pub fn create_playlist(&self, name: &str) -> Result<Card, String> {
        let body = serde_json::json!({ "name": name, "public": false });
        let me = self.get("/me").map(|v| s(&v["id"])).unwrap_or_default();
        let v = self.change("POST", &["/me/playlists".to_owned(), format!("/users/{me}/playlists")], &body)?;
        playlist_card(&v).ok_or_else(|| "Spotify did not return the new playlist".to_owned())
    }

    /// Adds songs to the end of a playlist, a hundred per request (Spotify's limit).
    pub fn add_to_playlist(&self, id: &str, uris: &[String]) -> Result<(), String> {
        for some in uris.chunks(100) {
            let body = serde_json::json!({ "uris": some });
            self.change("POST", &[format!("/playlists/{id}/items"), format!("/playlists/{id}/tracks")], &body)?;
        }
        Ok(())
    }

    pub fn remove_from_playlist(&self, id: &str, uri: &str) -> Result<(), String> {
        self.change("DELETE", &[format!("/playlists/{id}/items")], &serde_json::json!({ "items": [{ "uri": uri }] }))
            .or_else(|_| self.change("DELETE", &[format!("/playlists/{id}/tracks")], &serde_json::json!({ "tracks": [{ "uri": uri }] })))
            .map(|_| ())
    }

    pub fn rename_playlist(&self, id: &str, name: &str) -> Result<(), String> {
        self.change("PUT", &[format!("/playlists/{id}")], &serde_json::json!({ "name": name })).map(|_| ())
    }

    /// Removes a playlist from the library (Spotify has no true delete).
    pub fn delete_playlist(&self, id: &str) -> Result<(), String> {
        let paths = [format!("/me/library?uris={}", encode(&format!("spotify:playlist:{id}"))), format!("/playlists/{id}/followers")];
        self.change("DELETE", &paths, &Value::Null).map(|_| ())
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

    pub fn me(&self) -> Result<(String, bool), String> {
        let v = self.get("/me")?;
        let name = v["display_name"].as_str().or(v["id"].as_str()).unwrap_or("you").to_owned();
        Ok((name, v["product"].as_str() == Some("premium")))
    }

    pub fn playlists(&self) -> Result<Vec<Card>, String> {
        let mut out = Vec::new();
        self.paged("/me/playlists?limit=50", |p| {
            out.extend(items(p).filter_map(playlist_card));
            true
        })?;
        Ok(out)
    }

    /// Streams tracks page by page so long lists appear immediately.
    pub fn liked(&self, mut f: impl FnMut(Vec<Track>) -> bool) -> Result<(), String> {
        self.paged("/me/tracks?limit=50", |p| f(items(p).filter_map(|i| track(&i["track"], None)).collect()))
    }

    pub fn playlist(&self, id: &str, mut f: impl FnMut(Vec<Track>) -> bool) -> Result<(), String> {
        // Spotify renamed `/tracks` + `track` to `/items` + `item`; accept either.
        let mut page = |p: &Value| {
            f(items(p)
                .filter_map(|i| track(i.get("item").filter(|v| v.is_object()).unwrap_or(&i["track"]), None))
                .collect())
        };
        match self.paged(&format!("/playlists/{id}/items?limit=50"), &mut page) {
            Err(e) if e.contains("returned 404") => self.paged(&format!("/playlists/{id}/tracks?limit=50"), &mut page),
            r => r,
        }
    }

    pub fn saved_albums(&self, mut f: impl FnMut(Vec<Card>) -> bool) -> Result<(), String> {
        self.paged("/me/albums?limit=50", |p| f(items(p).filter_map(|i| album_card(&i["album"])).collect()))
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

    /// The last 50 songs played on this account, newest first.
    pub fn recently_played(&self) -> Result<Vec<Track>, String> {
        let v = self.get("/me/player/recently-played?limit=50")?;
        Ok(items(&v).filter_map(|i| track(&i["track"], None)).collect())
    }

    pub fn top_artists(&self) -> Result<Vec<Card>, String> {
        let v = self.get("/me/top/artists?limit=20")?;
        Ok(items(&v).filter_map(artist_card).collect())
    }

    pub fn top_tracks(&self) -> Result<Vec<Track>, String> {
        let v = self.get("/me/top/tracks?limit=50")?;
        Ok(items(&v).filter_map(|t| track(t, None)).collect())
    }

    pub fn followed_artists(&self) -> Result<Vec<Card>, String> {
        let v = self.get("/me/following?type=artist&limit=50")?;
        Ok(items(&v["artists"]).filter_map(artist_card).collect())
    }

    pub fn search(&self, q: &str) -> Result<SearchResults, String> {
        let v = self.get(&format!("/search?q={}&type=track,album,artist,playlist&limit=10", encode(q)))?;
        Ok(SearchResults {
            tracks: items(&v["tracks"]).filter_map(|t| track(t, None)).collect(),
            albums: items(&v["albums"]).filter_map(album_card).collect(),
            artists: items(&v["artists"]).filter_map(artist_card).collect(),
            playlists: items(&v["playlists"]).filter_map(playlist_card).collect(),
        })
    }
}
