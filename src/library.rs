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
    /// The pictures picked here as playlists' covers (files in `covers()`), by id.
    covers: HashMap<String, String>,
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
/// were given here. Each has the cover picked for it here, else Spotify's, else its
/// first song's.
pub fn playlists(from_spotify: &[Card]) -> Vec<Card> {
    let own = load();
    let firsts = youtube::first_covers();
    let picked = |id: &str| own.covers.get(id).filter(|f| std::path::Path::new(f.as_str()).exists()).map(|f| file_url(f));
    let made = own.lists.iter().map(|(id, name)| Card { id: id.clone(), name: name.clone(), art: picked(id).or_else(|| firsts.get(id).cloned()), ..Default::default() });
    let read = from_spotify.iter().map(|c| Card {
        name: own.names.get(&c.id).unwrap_or(&c.name).clone(),
        art: picked(&c.id).or_else(|| c.art.clone()).or_else(|| firsts.get(&c.id).cloned()),
        ..c.clone()
    });
    made.chain(read).collect()
}

/// Where the covers picked for playlists are kept.
fn covers() -> std::path::PathBuf {
    config::dir().join("covers")
}

fn file_url(path: &str) -> String {
    format!("file://{}", path.replace('\\', "/"))
}

/// Whether a cover was picked here for the playlist `id`.
pub fn has_cover(id: &str) -> bool {
    load().covers.contains_key(id)
}

/// The side, in pixels, a picked cover is kept at: as large as noobify draws one.
const COVER_SIDE: u32 = 640;

/// The middle square of `picture`, no larger than a cover is kept.
fn squared(picture: &image::DynamicImage) -> Result<image::DynamicImage, String> {
    let side = picture.width().min(picture.height());
    if side < 16 {
        return Err("That picture is too small for a cover".into());
    }
    let square = picture.crop_imm((picture.width() - side) / 2, (picture.height() - side) / 2, side, side);
    Ok(if side > COVER_SIDE { square.resize_exact(COVER_SIDE, COVER_SIDE, image::imageops::FilterType::Lanczos3) } else { square })
}

/// Makes the picture at `from` the playlist's cover (its middle square, kept here as
/// a copy, so the original can move or go), or with `None` goes back to the cover it
/// had. Gives the new cover's address.
pub fn set_cover(id: &str, from: Option<&std::path::Path>) -> Result<Option<String>, String> {
    let made = match from {
        Some(from) => {
            let picture = image::ImageReader::open(from)
                .and_then(|r| r.with_guessed_format())
                .map_err(|e| format!("Couldn't open that picture: {e}"))?
                .decode()
                .map_err(|_| "That picture couldn't be read. Try a JPEG, PNG, GIF or WebP".to_owned())?;
            let square = squared(&picture)?;
            let _ = std::fs::create_dir_all(covers());
            // Named anew each time: a picture is remembered by its address while shown.
            let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let file = covers().join(format!("{safe}-{now}.jpg"));
            square.to_rgb8().save_with_format(&file, image::ImageFormat::Jpeg).map_err(|e| format!("Couldn't keep the cover: {e}"))?;
            Some(file.to_string_lossy().into_owned())
        }
        None => None,
    };
    let mut old = None;
    change(|own| {
        old = match &made {
            Some(file) => own.covers.insert(id.to_owned(), file.clone()),
            None => own.covers.remove(id),
        };
    });
    if let Some(old) = old {
        let _ = std::fs::remove_file(old);
    }
    Ok(made.as_deref().map(file_url))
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

/// Deletes a playlist made here, songs and all. (A cover picked for it stays until
/// the next start, so that undoing brings it back too; see `tidy_covers`.)
pub fn delete(id: &str) {
    change(|own| own.lists.retain(|l| l.0 != id));
    youtube::edit_extras(id, Vec::clear);
}

/// Puts songs into a playlist, each one once; a song taken out of it before is back.
/// (One Spotify lists there already is only brought back, not added a second time.)
pub fn add(id: &str, mut songs: Vec<Track>) {
    let mut back = Vec::new();
    change(|own| {
        if let Some(dropped) = own.dropped.get_mut(id) {
            dropped.retain(|uri| {
                let kept = !songs.iter().any(|t| t.uri == *uri);
                if !kept {
                    back.push(uri.clone());
                }
                kept
            });
        }
    });
    let listed = LISTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|l| l.get(id).cloned()).unwrap_or_default();
    songs.retain(|t| !back.contains(&t.uri) && !listed.contains(&t.uri));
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

/// Lets go of the covers of playlists that are gone, and of files no playlist uses.
pub fn tidy_covers(from_spotify: &[Card]) {
    let mut keep = Vec::new();
    change(|own| {
        let lists = &own.lists;
        own.covers.retain(|id, _| lists.iter().any(|l| l.0 == *id) || !is_own(id) && (from_spotify.is_empty() || from_spotify.iter().any(|c| c.id == *id)));
        keep = own.covers.values().cloned().collect();
    });
    let Ok(files) = std::fs::read_dir(covers()) else { return };
    for f in files.flatten() {
        let path = f.path().to_string_lossy().into_owned();
        if !keep.contains(&path) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// The songs of Spotify's playlists as Spotify lists them, by id, as read this session
/// (opening a playlist, or "Save to" asking).
static LISTED: std::sync::Mutex<Option<HashMap<String, std::collections::HashSet<String>>>> = std::sync::Mutex::new(None);

/// Remembers the songs Spotify lists in its playlist `id`.
pub fn remember_listing(id: &str, uris: &[String]) {
    LISTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id.to_owned(), uris.iter().cloned().collect());
}

/// Whether each of the playlists `ids` holds the song `uri`: `None` for one of
/// Spotify's whose songs haven't been read this session (see `remember_listing`).
pub fn holding(uri: &str, ids: &[String]) -> HashMap<String, Option<bool>> {
    let added = youtube::added_to(uri);
    let own = load();
    let listed = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    ids.iter()
        .map(|id| {
            let held = if added.contains(id) {
                Some(true)
            } else if is_own(id) || !uri.starts_with("spotify:") {
                // (Spotify lists only its own songs.)
                Some(false)
            } else {
                let dropped = own.dropped.get(id).is_some_and(|d| d.iter().any(|u| u == uri));
                listed.as_ref().and_then(|l| l.get(id)).map(|songs| songs.contains(uri) && !dropped)
            };
            (id.clone(), held)
        })
        .collect()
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

#[cfg(test)]
mod tests {
    #[test]
    fn save_to_knows_which_playlists_hold_a_song() {
        // A profile of its own, never the real one.
        let home = std::env::temp_dir().join(format!("noobify-test-saveto-{}", std::process::id()));
        unsafe { std::env::set_var("APPDATA", &home) };
        let song = crate::api::Track { uri: "spotify:track:aaaaaaaaaaaaaaaaaaaaaa".into(), name: "Song".into(), ..Default::default() };
        let mine = super::create("Mine").id;
        let theirs = "37i9dQZF1DXcBWIGoYBM5M".to_owned();
        let unread = "0000000000000000000000".to_owned();
        let ids = [mine.clone(), theirs.clone(), unread.clone()];
        super::remember_listing(&theirs, &[song.uri.clone()]);
        let held = super::holding(&song.uri, &ids);
        assert_eq!((held[&mine], held[&theirs], held[&unread]), (Some(false), Some(true), None));
        // Ticked into one made here, unticked out of Spotify's.
        super::add(&mine, vec![song.clone()]);
        super::remove(&theirs, &song.uri);
        let held = super::holding(&song.uri, &ids);
        assert_eq!((held[&mine], held[&theirs]), (Some(true), Some(false)));
        // And back again: into Spotify's only as it was, not a second time.
        super::remove(&mine, &song.uri);
        super::add(&theirs, vec![song.clone()]);
        let held = super::holding(&song.uri, &ids);
        assert_eq!((held[&mine], held[&theirs]), (Some(false), Some(true)));
        assert!(crate::youtube::extras(&theirs).is_empty());
        super::add(&theirs, vec![song.clone()]);
        assert!(crate::youtube::extras(&theirs).is_empty());
        // A song not from Spotify is never in Spotify's own listing.
        assert_eq!(super::holding("youtube:abcdefghijk", &ids)[&unread], Some(false));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_picked_cover_is_its_middle_square_kept_no_larger_than_needed() {
        // Wide: the middle, with the left and right cut off.
        let mut wide = image::RgbImage::new(1600, 900);
        for (x, _, px) in wide.enumerate_pixels_mut() {
            *px = if (350..1250).contains(&x) { image::Rgb([200, 0, 0]) } else { image::Rgb([0, 0, 200]) };
        }
        let square = super::squared(&image::DynamicImage::ImageRgb8(wide)).unwrap().to_rgb8();
        assert_eq!(square.dimensions(), (super::COVER_SIDE, super::COVER_SIDE));
        assert!(square.pixels().all(|p| p[0] > 150 && p[2] < 50));
        // Small: kept as it is, only squared.
        let small = super::squared(&image::DynamicImage::new_rgb8(200, 300)).unwrap();
        assert_eq!((small.width(), small.height()), (200, 200));
        assert!(super::squared(&image::DynamicImage::new_rgb8(10, 300)).is_err());
    }
}
