//! The listener's own library. Spotify is only ever read: its playlists and liked
//! songs are shown, and whatever the listener changes (a playlist made, renamed or
//! taken out, a song added, removed or unliked) is kept here, on this computer, and
//! laid over what Spotify lists. Nothing done in noobify changes a Spotify account.
//!
//! The songs themselves are kept by `youtube`: the liked ones in its saved list, the
//! ones added to a playlist in its extras. This file holds the rest.

use crate::api::{Card, Track};
use crate::{config, youtube};
use std::collections::HashMap;

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Own {
    /// Playlists made here, as (id, name), newest first.
    lists: Vec<(String, String)>,
    /// The names given here to Spotify's playlists, by their id.
    names: HashMap<String, String>,
    /// The songs taken out of each of Spotify's playlists here.
    dropped: HashMap<String, Vec<String>>,
    /// The songs liked on Spotify and unliked here.
    unliked: Vec<String>,
    /// The artists followed here, newest first.
    artists: Vec<Card>,
}

fn file() -> std::path::PathBuf {
    config::dir().join("library.json")
}

fn load() -> Own {
    std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn change(f: impl FnOnce(&mut Own)) {
    let mut own = load();
    f(&mut own);
    let _ = std::fs::create_dir_all(config::dir());
    if let Ok(s) = serde_json::to_string(&own) {
        let _ = config::save(file(), s);
    }
}

/// Whether a playlist was made here, as opposed to read from Spotify.
pub fn is_own(id: &str) -> bool {
    id.starts_with("own:")
}

/// The library's playlists: those made here, then Spotify's under the names they
/// were given here.
pub fn playlists(from_spotify: &[Card]) -> Vec<Card> {
    let own = load();
    let made = own.lists.iter().map(|(id, name)| Card { id: id.clone(), name: name.clone(), ..Default::default() });
    let read = from_spotify.iter().map(|c| Card { name: own.names.get(&c.id).unwrap_or(&c.name).clone(), ..c.clone() });
    made.chain(read).collect()
}

/// The library's artists: those followed here, then the ones followed on Spotify.
pub fn artists(from_spotify: &[Card]) -> Vec<Card> {
    let mut all = load().artists;
    all.extend(from_spotify.iter().filter(|c| !all.iter().any(|a| a.id == c.id)).cloned().collect::<Vec<_>>());
    all
}

/// Follows an artist here, or stops following one that was.
pub fn follow(artist: &Card, on: bool) {
    change(|own| {
        own.artists.retain(|a| a.id != artist.id);
        if on {
            own.artists.insert(0, artist.clone());
        }
    });
}

/// Makes a playlist, empty for now.
pub fn create(name: &str) -> Card {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let card = Card { id: format!("own:{now}"), name: name.to_owned(), ..Default::default() };
    change(|own| own.lists.insert(0, (card.id.clone(), card.name.clone())));
    card
}

pub fn rename(id: &str, name: &str) {
    change(|own| match own.lists.iter_mut().find(|l| l.0 == id) {
        Some(list) => list.1 = name.to_owned(),
        None => drop(own.names.insert(id.to_owned(), name.to_owned())),
    });
}

/// Deletes a playlist made here, songs and all.
pub fn delete(id: &str) {
    change(|own| own.lists.retain(|l| l.0 != id));
    youtube::edit_extras(id, Vec::clear);
}

/// Puts songs into a playlist, each one once; a song taken out of it before is back.
pub fn add(id: &str, songs: Vec<Track>) {
    change(|own| {
        if let Some(dropped) = own.dropped.get_mut(id) {
            dropped.retain(|uri| !songs.iter().any(|t| t.uri == *uri));
        }
    });
    youtube::edit_extras(id, |list| {
        for t in songs {
            if !list.iter().any(|x| x.uri == t.uri) {
                list.push(t);
            }
        }
    });
}

/// Takes a song out of a playlist: one added here is forgotten, one Spotify lists
/// is remembered as taken out.
/// Says whether it was one added here.
pub fn remove(id: &str, uri: &str) -> bool {
    let mut added_here = false;
    youtube::edit_extras(id, |list| {
        let before = list.len();
        list.retain(|t| t.uri != uri);
        added_here = list.len() < before;
    });
    if !added_here && !is_own(id) {
        change(|own| own.dropped.entry(id.to_owned()).or_default().push(uri.to_owned()));
    }
    added_here
}

/// Puts back a playlist that was deleted, with its songs.
pub fn restore(card: &Card, songs: Vec<Track>) {
    change(|own| own.lists.insert(0, (card.id.clone(), card.name.clone())));
    youtube::edit_extras(&card.id, |list| *list = songs);
}

/// Puts back a song Spotify lists in this playlist, which was taken out here.
pub fn undrop(id: &str, uri: &str) {
    change(|own| {
        if let Some(dropped) = own.dropped.get_mut(id) {
            dropped.retain(|u| u != uri);
        }
    });
}

/// The songs taken out of one of Spotify's playlists here.
pub fn dropped(id: &str) -> Vec<String> {
    load().dropped.remove(id).unwrap_or_default()
}

/// The songs liked on Spotify and unliked here.
pub fn unliked() -> std::collections::HashSet<String> {
    load().unliked.into_iter().collect()
}

pub fn set_unliked(uri: &str, on: bool) {
    change(|own| {
        own.unliked.retain(|u| u != uri);
        if on {
            own.unliked.push(uri.to_owned());
        }
    });
}
