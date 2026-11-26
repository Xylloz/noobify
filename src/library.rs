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

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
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

static OWN: crate::store::Store<Own> = crate::store::Store::new(file, "the library");

fn load() -> Own {
    OWN.read(Own::clone)
}

fn change(f: impl FnOnce(&mut Own)) {
    OWN.edit(f);
}

/// Whether a playlist was made here, as opposed to read from Spotify.
pub fn is_own(id: &str) -> bool {
    id.starts_with("own:")
}

/// The ids of the playlists made here.
pub fn own_ids() -> Vec<String> {
    OWN.read(|own| own.lists.iter().map(|l| l.0.clone()).collect())
}

/// The library's playlists: those made here, then Spotify's under the names they
/// were given here. Each has the cover picked for it here, else Spotify's, else its
/// first song's.
pub fn playlists(from_spotify: &[Card]) -> Vec<Card> {
    let own = load();
    let firsts = youtube::first_covers();
    let picked = |id: &str| own.covers.get(id).filter(|f| std::path::Path::new(f.as_str()).exists()).map(|f| file_url(f));
    // (Made when its id says: "own:" and the time in ms.)
    let made = own.lists.iter().map(|(id, name)| Card { id: id.clone(), name: name.clone(), art: picked(id).or_else(|| firsts.get(id).cloned()), added: id.strip_prefix("own:").and_then(|ms| ms.parse::<u64>().ok()).map_or(0, |ms| ms / 1000), ..Default::default() });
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
    OWN.read(|own| own.covers.contains_key(id))
}

/// The side, in pixels, a picked cover is kept at: as large as noobify draws one.
const COVER_SIDE: u32 = 640;

/// The middle square of `picture`, no larger than a cover is kept.
pub fn squared(picture: &image::DynamicImage) -> Result<image::DynamicImage, String> {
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
    match from {
        Some(from) => {
            let picture = image::ImageReader::open(from)
                .and_then(|r| r.with_guessed_format())
                .map_err(|e| format!("Couldn't open that picture: {e}"))?
                .decode()
                .map_err(|_| "That picture couldn't be read. Try a JPEG, PNG, GIF or WebP".to_owned())?;
            set_cover_picture(id, &picture).map(Some)
        }
        None => Ok(keep_cover(id, None)),
    }
}

/// Makes `picture` the playlist's cover: its middle square, kept here as a copy. (One
/// taken from a song's cover so stays the playlist's when the song is taken out.)
pub fn set_cover_picture(id: &str, picture: &image::DynamicImage) -> Result<String, String> {
    let square = squared(picture)?;
    let _ = std::fs::create_dir_all(covers());
    // Named anew each time: a picture is remembered by its address while shown.
    let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    // (Two within the same millisecond must not share one, or the old one let go of
    // below would be the new one.)
    let file = (0..).map(|n| covers().join(format!("{safe}-{now}-{n}.jpg"))).find(|f| !f.exists()).unwrap_or_default();
    square.to_rgb8().save_with_format(&file, image::ImageFormat::Jpeg).map_err(|e| format!("Couldn't keep the cover: {e}"))?;
    Ok(keep_cover(id, Some(file.to_string_lossy().into_owned())).unwrap_or_default())
}

/// Notes `made` (a file in `covers()`) as the playlist's cover, or none, and lets go of
/// the one it had.
fn keep_cover(id: &str, made: Option<String>) -> Option<String> {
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
    made.as_deref().map(file_url)
}

/// The library's artists: those followed here, then the ones followed on Spotify.
pub fn artists(from_spotify: &[Card]) -> Vec<Card> {
    let mut all = OWN.read(|own| own.artists.clone());
    all.extend(from_spotify.iter().filter(|c| !all.iter().any(|a| a.id == c.id)).cloned().collect::<Vec<_>>());
    all
}

/// Follows an artist here, or stops following one that was.
pub fn follow(artist: &Card, on: bool) {
    change(|own| {
        own.artists.retain(|a| a.id != artist.id);
        if on {
            own.artists.insert(0, Card { added: crate::now_secs(), ..artist.clone() });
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
    let listed = crate::lists::songs(id).unwrap_or_default();
    songs.retain(|t| !back.contains(&t.uri) && !listed.contains(&t.uri));
    // Each noted as put in now (for the playlist's Date added).
    let now = crate::now_secs();
    youtube::edit_extras(id, |list| {
        for t in songs {
            if !list.iter().any(|x| x.uri == t.uri) {
                list.push(Track { added_at: now, ..t });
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

/// Whether each of the playlists `ids` holds the song `uri`: `None` for one of
/// Spotify's with no current copy kept here (see `lists`).
pub fn holding(uri: &str, ids: &[String]) -> HashMap<String, Option<bool>> {
    let added = youtube::added_to(uri);
    let own = load();
    ids.iter()
        .map(|id| {
            let held = if added.contains(id) {
                Some(true)
            } else if is_own(id) || !uri.starts_with("spotify:") {
                // (Spotify lists only its own songs.)
                Some(false)
            } else {
                let dropped = own.dropped.get(id).is_some_and(|d| d.iter().any(|u| u == uri));
                crate::lists::holds(id, uri).map(|held| held && !dropped)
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
    OWN.read(|own| own.dropped.get(id).cloned().unwrap_or_default())
}

/// The songs liked on Spotify and unliked here.
pub fn unliked() -> std::collections::HashSet<String> {
    OWN.read(|own| own.unliked.iter().cloned().collect())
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
        crate::store::test_profile();
        let song = crate::api::Track { uri: "spotify:track:aaaaaaaaaaaaaaaaaaaaaa".into(), name: "Song".into(), ..Default::default() };
        let mine = super::create("Mine").id;
        let theirs = "37i9dQZF1DXcBWIGoYBM5M".to_owned();
        let unread = "0000000000000000000000".to_owned();
        let ids = [mine.clone(), theirs.clone(), unread.clone()];
        crate::lists::keep(&theirs, b"revision", vec![(song.uri.clone(), 0)]);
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
    }

    #[test]
    fn a_songs_cover_stays_the_playlists_once_the_song_is_gone() {
        crate::store::test_profile();
        let song = crate::api::Track { uri: "youtube:abcdefghijk".into(), name: "Song".into(), ..Default::default() };
        let mine = super::create("Covered").id;
        super::add(&mine, vec![song.clone()]);
        // Its cover, as fetched: a copy is kept of it, square.
        let art = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(640, 360, image::Rgb([200, 40, 90])));
        let url = super::set_cover_picture(&mine, &art).unwrap();
        assert!(super::has_cover(&mine) && url.starts_with("file://"));
        let kept = super::OWN.read(|own| own.covers[&mine].clone());
        assert_eq!(image::open(&kept).unwrap().width(), image::open(&kept).unwrap().height());
        // The song taken out, the cover stays; another put in place of it lets go of it.
        super::remove(&mine, &song.uri);
        assert!(super::has_cover(&mine) && std::path::Path::new(&kept).exists());
        super::set_cover_picture(&mine, &art).unwrap();
        assert!(!std::path::Path::new(&kept).exists());
        super::set_cover(&mine, None).unwrap();
        assert!(!super::has_cover(&mine));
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
