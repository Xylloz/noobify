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
    /// The playlist made for music files dropped in with no list of the listener's to
    /// go to ("Local files"), by id, once there is one (see `catch_all`).
    #[serde(skip_serializing_if = "Option::is_none")]
    catch_all: Option<String>,
    /// The playlists made here by importing (Apple Music, a CSV, an M3U or a folder's
    /// playlist file), by id: Home's "Local & imported" row. Absent from older files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    imported: Vec<String>,
    /// The albums saved here, newest first. Absent from older files (and left out of
    /// this one while there are none, so it reads as it always did).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    albums: Vec<Card>,
    /// The playlists made here by saving a list opened from a link whole ("Save to
    /// library"), by what was saved: the link or id its page opens by, to the playlist
    /// it became. Absent from older files.
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    kept: HashMap<String, String>,
}

fn file() -> std::path::PathBuf {
    config::dir().join("library.json")
}

static OWN: crate::store::Store<Own> = crate::store::Store::library(file, "the library");

fn load() -> Own {
    OWN.read(Own::clone)
}

fn change(f: impl FnOnce(&mut Own)) {
    OWN.edit(f);
}

/// Marks the playlist `id` (one made here) as brought in by an import.
pub fn mark_imported(id: &str) {
    change(|own| {
        if !own.imported.iter().any(|i| i == id) {
            own.imported.push(id.to_owned());
        }
    });
}

/// The playlists made here by importing that are still here, newest first.
pub fn imported_ids() -> Vec<String> {
    OWN.read(|own| own.lists.iter().filter(|l| own.imported.contains(&l.0)).map(|l| l.0.clone()).collect())
}

/// Whether a playlist was made here, as opposed to read from Spotify.
pub fn is_own(id: &str) -> bool {
    id.starts_with("own:")
}

/// Whether songs dropped on `list` go into it: Liked Songs, a playlist made here, or
/// one of the listener's own on Spotify (made by `me`, what they are called there).
/// Anyone else's playlist, an album or an artist is only looked at.
pub fn takes_drops(list: &Card, me: &str) -> bool {
    list.id == "liked" || is_own(&list.id) || (!me.is_empty() && list.sub == me)
}

/// Where music files dropped in go: the list they were let go over (`over`), as long
/// as it's one of the listener's own; else, dropped over nothing in particular, the
/// list open (`open`) if it's theirs. `None`: neither, so they go to "Local files"
/// (see `catch_all`). (Let go over someone else's playlist, they don't go to the page
/// open behind it.)
pub fn drop_into(over: Option<&Card>, open: Option<&Card>, me: &str) -> Option<Card> {
    match over {
        Some(list) => Some(list).filter(|l| takes_drops(l, me)).cloned(),
        None => open.filter(|l| takes_drops(l, me)).cloned(),
    }
}

/// The playlist songs dropped in with nowhere else to go are put in, while it's there
/// (it can be renamed, pinned or deleted like any other). One made before it was noted
/// as such is known by its name.
pub fn catch_all() -> Option<Card> {
    let own = load();
    let id = own.catch_all.clone().filter(|id| own.lists.iter().any(|l| l.0 == *id)).or_else(|| own.lists.iter().find(|l| l.1 == CATCH_ALL).map(|l| l.0.clone()))?;
    playlists(&[]).into_iter().find(|c| c.id == id)
}

/// `catch_all`, made if there's none: one step, so the folder scan and the first
/// screen, at it at once, don't make two.
pub fn catch_all_or_make() -> Card {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    catch_all().unwrap_or_else(make_catch_all)
}

/// The id of `catch_all`, without making its card (for asking every frame).
pub fn catch_all_id() -> Option<String> {
    OWN.read(|own| own.catch_all.clone().filter(|id| own.lists.iter().any(|l| l.0 == *id)).or_else(|| own.lists.iter().find(|l| l.1 == CATCH_ALL).map(|l| l.0.clone())))
}

/// What the playlist for dropped songs is called when it's made.
pub const CATCH_ALL: &str = "Local files";

/// Makes the playlist for dropped songs (see `catch_all`), empty for now.
pub fn make_catch_all() -> Card {
    let card = create(CATCH_ALL);
    change(|own| own.catch_all = Some(card.id.clone()));
    card
}

/// The ids of the playlists made here.
pub fn own_ids() -> Vec<String> {
    OWN.read(|own| own.lists.iter().map(|l| l.0.clone()).collect())
}

/// The playlists made here, as (id, name), newest first.
pub fn own_lists() -> Vec<(String, String)> {
    OWN.read(|own| own.lists.clone())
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
            let bytes = crate::decode::file(from).map_err(|e| format!("Couldn't open that picture: {e}"))?;
            let picture = crate::decode::cover(&bytes).map_err(crate::decode::said)?;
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

/// Whether the artist (or channel, or SoundCloud profile) with this id is followed here.
pub fn follows(id: &str) -> bool {
    OWN.read(|own| own.artists.iter().any(|a| a.id == id))
}

/// Follows an artist here, or stops following one that was: a Spotify artist, one of
/// the catalogue's, or a YouTube channel or SoundCloud profile (by its link). Kept in
/// library.json only; nothing is sent anywhere.
pub fn follow(artist: &Card, on: bool) {
    // An artist known only by name has no id yet (their page finds it, see
    // `Msg::Named`): following one would keep an entry that stands for nobody, and
    // the next such follow would take its place. (Stopping is still let through:
    // that is how an entry an older version kept this way is taken out by hand.)
    if on && artist.id.is_empty() {
        return;
    }
    change(|own| {
        own.artists.retain(|a| a.id != artist.id);
        if on {
            own.artists.insert(0, Card { added: crate::now_secs(), ..artist.clone() });
        }
    });
}

/// An artist followed while their page had no id (an older version kept them with an
/// empty one, by name only) is given the id their page has now found, see
/// `settle_in`. Nothing is taken out of the library unless the same artist is in it
/// by that id already. Whether anything changed.
pub fn settle(found: &Card) -> bool {
    OWN.edit_if(|own| {
        let changed = settle_in(&mut own.artists, found);
        (changed, changed)
    })
    .unwrap_or(false)
}

/// In `list`, the entry with no id and `found`'s name (letter case and punctuation aside)
/// becomes `found`'s: its id, and its picture if it had none; when it was added
/// stays. If `found` is in the list by its id already, the entry with no id is the
/// same artist twice, and only then goes. Entries of other names are left as they are.
pub fn settle_in(list: &mut Vec<Card>, found: &Card) -> bool {
    let name = crate::lyrics::norm(&found.name);
    let nameless = |a: &Card| a.id.is_empty() && crate::lyrics::norm(&a.name) == name;
    if found.id.is_empty() || name.is_empty() || !list.iter().any(nameless) {
        return false;
    }
    let mut there = list.iter().any(|a| a.id == found.id);
    list.retain_mut(|a| {
        if !nameless(a) {
            return true;
        }
        if std::mem::replace(&mut there, true) {
            return false;
        }
        a.id = found.id.clone();
        a.art = a.art.take().or_else(|| found.art.clone());
        true
    });
    true
}

/// The library's albums: those saved here, then the ones saved on Spotify (each once:
/// one saved in both places is the one saved here).
pub fn albums(from_spotify: &[Card]) -> Vec<Card> {
    let mut all = OWN.read(|own| own.albums.clone());
    all.extend(from_spotify.iter().filter(|c| !all.iter().any(|a| a.id == c.id)).cloned().collect::<Vec<_>>());
    all
}

/// Whether the album with this id is saved here.
pub fn saves_album(id: &str) -> bool {
    OWN.read(|own| own.albums.iter().any(|a| a.id == id))
}

/// Saves an album here, or takes out one that was: one of Spotify's, the catalogue's
/// or Discogs's, by the id its page opens by. Kept in library.json only; nothing is
/// sent anywhere, and no Spotify account is changed.
pub fn save_album(album: &Card, on: bool) {
    change(|own| {
        own.albums.retain(|a| a.id != album.id);
        if on {
            own.albums.insert(0, Card { added: crate::now_secs(), ..album.clone() });
        }
    });
}

/// The playlist made here by saving the list `source` whole (the link or id its page
/// opens by), while it is still here. Another playlist of the same name is not it.
pub fn kept_as(source: &str) -> Option<String> {
    OWN.read(|own| own.kept.get(source).filter(|id| own.lists.iter().any(|l| l.0 == **id)).cloned())
}

/// Notes that the playlist `id` is the list `source`, saved whole. (What is noted of
/// playlists since deleted goes, now that it is past undoing.)
pub fn keep_from(source: &str, id: &str) {
    change(|own| {
        let lists = &own.lists;
        own.kept.retain(|_, kept| lists.iter().any(|l| l.0 == *kept));
        own.kept.insert(source.to_owned(), id.to_owned());
    });
}

/// Makes a playlist, empty for now. Its id is the time in ms, or the first one after
/// it not taken nor given before: two made in the same ms (the "Local files" one made
/// as songs are dropped while another is made) would otherwise be one, and one made
/// just after another was deleted could take its id, and with it what was the other's.
pub fn create(name: &str) -> Card {
    static LAST: std::sync::Mutex<u128> = std::sync::Mutex::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut last = crate::lock(&LAST);
    let mut ms = now.max(*last + 1);
    let mut id = format!("own:{ms}");
    change(|own| {
        while own.lists.iter().any(|l| l.0 == id) {
            ms += 1;
            id = format!("own:{ms}");
        }
        own.lists.insert(0, (id.clone(), name.to_owned()));
    });
    *last = ms;
    Card { id, name: name.to_owned(), ..Default::default() }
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
    // (`catch_all` is left as it was: it passes over an id no longer listed, and an undo
    // that puts this one back makes it the one for dropped songs again.)
    change(|own| own.lists.retain(|l| l.0 != id));
    youtube::edit_extras(id, Vec::clear);
}

/// Puts songs into a playlist, each one once; a song taken out of it before is back.
/// (One Spotify lists there already is only brought back, not added a second time.)
/// Gives the songs it holds now and did not before: those brought back, then those
/// put in (as kept, with when), for its page, open, to show.
pub fn add(id: &str, mut songs: Vec<Track>) -> Vec<Track> {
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
    // (Looked up, not searched through for each: an import brings thousands at once.)
    let back: std::collections::HashSet<String> = back.into_iter().collect();
    let listed: std::collections::HashSet<String> = crate::lists::songs(id).unwrap_or_default().into_iter().collect();
    let mut gained: Vec<Track> = Vec::new();
    songs.retain(|t| {
        if back.contains(&t.uri) {
            if !gained.iter().any(|g| g.uri == t.uri) {
                gained.push(t.clone());
            }
            return false;
        }
        !listed.contains(&t.uri)
    });
    // Each noted as put in now (for the playlist's Date added).
    let now = crate::now_secs();
    let mut added: Vec<Track> = Vec::new();
    youtube::edit_extras(id, |list| {
        let mut there: std::collections::HashSet<String> = list.iter().map(|t| t.uri.clone()).collect();
        for t in songs {
            if there.insert(t.uri.clone()) {
                added.push(t.clone());
                list.push(Track { added_at: now, ..t });
            }
        }
    });
    gained.extend(added.iter().map(|t| Track { added_at: now, ..t.clone() }));
    if !added.is_empty() && added.len() <= 20 {
        crate::taste::edit(|m| {
            for t in &added {
                m.record_like(t, now);
            }
        });
    }
    gained
}

/// Puts songs in the order `order` names them in (by uri). Any it doesn't name keep
/// their order among themselves, after the ones it does.
pub fn put_in_order(songs: &mut [Track], order: &[String]) {
    let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, uri)| (uri.as_str(), i)).rev().collect();
    songs.sort_by_key(|t| place.get(t.uri.as_str()).copied().unwrap_or(usize::MAX));
}

/// Puts the songs of a playlist made here in a new order (see `put_in_order`), kept
/// where its songs are (see `youtube::extras`): how it lists and plays from then on.
/// Says whether anything moved. (One of Spotify's is listed in Spotify's order.)
pub fn reorder(id: &str, order: &[String]) -> bool {
    if !is_own(id) {
        return false;
    }
    let mut moved = false;
    youtube::edit_extras(id, |list| {
        let before: Vec<String> = list.iter().map(|t| t.uri.clone()).collect();
        put_in_order(list, order);
        moved = list.iter().map(|t| &t.uri).ne(before.iter());
    });
    moved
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
    tidy_covers_in(&OWN, &covers(), from_spotify);
}

/// `tidy_covers`, with the library kept in `own` and its covers in `dir`. Nothing is
/// deleted while the library can't be read: which covers it uses isn't known then.
fn tidy_covers_in(own: &crate::store::Store<Own>, dir: &std::path::Path, from_spotify: &[Card]) {
    let keep: Option<Vec<String>> = own.edit(|own| {
        let lists = &own.lists;
        own.covers.retain(|id, _| lists.iter().any(|l| l.0 == *id) || !is_own(id) && (from_spotify.is_empty() || from_spotify.iter().any(|c| c.id == *id)));
        own.covers.values().cloned().collect()
    });
    let Some(keep) = keep else { return };
    let Ok(files) = std::fs::read_dir(dir) else { return };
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
    /// Following an artist whose page has no id yet keeps nothing, and so never takes
    /// another's place: two followed by name only used to share the empty id, the
    /// second silently deleting the first.
    #[test]
    fn following_an_artist_with_no_id_keeps_nothing_and_deletes_nobody() {
        use crate::api::Card;
        crate::store::test_profile();
        let known = Card { id: "followtest0000000000001".into(), name: "Known".into(), ..Default::default() };
        super::follow(&known, true);
        let before = super::artists(&[]).len();
        super::follow(&Card { name: "First By Name".into(), ..Default::default() }, true);
        super::follow(&Card { name: "Second By Name".into(), ..Default::default() }, true);
        let after = super::artists(&[]);
        assert!(super::follows(&known.id) && !super::follows(""));
        assert_eq!(after.iter().filter(|a| a.id.is_empty()).count(), 0);
        assert_eq!(after.len(), before);
        super::follow(&known, false);
    }

    /// An entry an older version kept with an empty id is never dropped on its own: it
    /// takes the id its page finds, and goes only when that artist is followed already.
    #[test]
    fn an_artist_kept_with_no_id_takes_the_id_their_page_finds() {
        use crate::api::Card;
        let card = |id: &str, name: &str| Card { id: id.into(), name: name.into(), added: 7, ..Default::default() };
        let found = Card { id: "abc".into(), name: "Sigur Ros".into(), art: Some("art".into()), ..Default::default() };
        // Repaired in place: same row, same time added, now with an id and a picture.
        let mut list = vec![card("x", "Other"), card("", "SIGUR  R.O.S"), card("y", "Last")];
        assert!(super::settle_in(&mut list, &found));
        assert_eq!(list.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["x", "abc", "y"]);
        assert_eq!((list[1].name.as_str(), list[1].added, list[1].art.as_deref()), ("SIGUR  R.O.S", 7, Some("art")));
        // Followed by its id already: the nameless twin goes, nobody else.
        let mut list = vec![card("", "sigur ros"), card("abc", "Sigur Ros"), card("y", "Last")];
        assert!(super::settle_in(&mut list, &found));
        assert_eq!(list.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["abc", "y"]);
        // Another name, or nothing found: untouched.
        let mut list = vec![card("", "Somebody Else"), card("y", "Last")];
        assert!(!super::settle_in(&mut list, &found) && !super::settle_in(&mut list, &card("", "Somebody Else")));
        assert_eq!(list.len(), 2);
        assert!(list[0].id.is_empty());
    }

    /// While the library can't be read (an antivirus scan holding it), no cover is
    /// deleted: its playlists' own pictures stay. Once it reads, unused ones go.
    #[test]
    fn an_unreadable_library_never_costs_a_cover() {
        use super::*;
        fn held() -> std::path::PathBuf {
            crate::store::test_run().join("covers-held").join("library.json")
        }
        static HELD: crate::store::Store<Own> = crate::store::Store::new(held, "a held library");
        let dir = crate::store::test_run().join("covers-held").join("covers");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let cover = dir.join("own-mix1.jpg");
        std::fs::write(&cover, "x").unwrap();
        // A folder where the file is: there, but it can't be read.
        std::fs::create_dir_all(held()).unwrap();
        tidy_covers_in(&HELD, &dir, &[]);
        assert!(cover.exists(), "a cover was deleted while the library couldn't be read");
        // Readable, and no playlist uses it: it goes.
        std::fs::remove_dir(held()).unwrap();
        tidy_covers_in(&HELD, &dir, &[]);
        assert!(!cover.exists());
    }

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

    #[test]
    fn songs_dropped_go_to_the_listeners_own_list_they_are_let_go_over_else_the_one_open() {
        use crate::api::Card;
        let list = |id: &str, sub: &str| Card { id: id.into(), name: id.into(), sub: sub.into(), ..Default::default() };
        let (liked, mine, made_here, theirs) = (list("liked", "Playlist"), list("37i9dQZF1DX0000000000a", "listener"), list("own:1700000000000", ""), list("37i9dQZF1DX0000000000b", "Spotify"));
        let into = |over: Option<&Card>, open: Option<&Card>| super::drop_into(over, open, "listener").map(|c| c.id);
        // Over a row or a tile: that list, when it's the listener's.
        assert_eq!(into(Some(&liked), None).as_deref(), Some("liked"));
        assert_eq!(into(Some(&mine), Some(&liked)).as_deref(), Some(mine.id.as_str()));
        assert_eq!(into(Some(&made_here), Some(&mine)).as_deref(), Some("own:1700000000000"));
        // Someone else's: "Local files", not the page open behind it.
        assert_eq!(into(Some(&theirs), Some(&liked)), None);
        // Over the page: the list open, when it's the listener's.
        assert_eq!(into(None, Some(&liked)).as_deref(), Some("liked"));
        assert_eq!(into(None, Some(&theirs)), None);
        assert_eq!(into(None, None), None);
        // Signed out, no one's name matches: only Liked Songs and those made here.
        assert!(super::drop_into(Some(&list("x", "")), None, "").is_none());
        assert!(super::takes_drops(&made_here, "") && super::takes_drops(&liked, "") && !super::takes_drops(&mine, ""));
    }

    #[test]
    fn the_local_files_playlist_is_made_once_and_is_a_playlist_like_any_other() {
        crate::store::test_profile();
        // (Its name the listener's to change: it's still the one dropped songs go to.)
        let made = super::make_catch_all();
        assert!(super::is_own(&made.id));
        super::rename(&made.id, "Dropped in");
        assert_eq!(super::catch_all().map(|c| (c.id, c.name)), Some((made.id.clone(), "Dropped in".to_owned())));
        assert!(super::playlists(&[]).iter().any(|c| c.id == made.id && c.added > 0));
        // Deleted, there's none until songs are dropped with nowhere to go again.
        super::delete(&made.id);
        assert!(super::catch_all().is_none_or(|c| c.id != made.id));
    }

    /// library.json with albums saved here and without: without, the file is as it
    /// always was (no `albums` at all); with, they come back as saved; and a build from
    /// before albums could be saved here still reads either (it has no such field).
    #[test]
    fn the_librarys_file_reads_with_and_without_saved_albums() {
        use super::*;
        /// The library as builds before this one knew it.
        #[derive(Default, serde::Deserialize)]
        #[serde(default)]
        struct Before {
            lists: Vec<(String, String)>,
            artists: Vec<Card>,
        }
        let mut own = Own { lists: vec![("own:1".into(), "Mine".into())], ..Default::default() };
        let without = serde_json::to_string(&own).unwrap();
        assert!(!without.contains("albums"), "{without}");
        assert!(serde_json::from_str::<Own>(&without).unwrap().albums.is_empty());
        own.albums = vec![Card { id: "deezer:album:7".into(), name: "Night Drive".into(), sub: "Vela".into(), art: Some("https://e.example/c.jpg".into()), added: 5, ..Default::default() }];
        let with = serde_json::to_string(&own).unwrap();
        let back: Own = serde_json::from_str(&with).unwrap();
        assert_eq!(back.albums.iter().map(|a| (a.id.as_str(), a.name.as_str(), a.sub.as_str(), a.added)).collect::<Vec<_>>(), [("deezer:album:7", "Night Drive", "Vela", 5)]);
        assert_eq!(back.albums[0].art.as_deref(), Some("https://e.example/c.jpg"));
        assert_eq!(back.lists, own.lists);
        // A file from before reads here, and this one's reads there.
        let old = r#"{"lists":[["own:1","Mine"]],"names":{},"dropped":{},"unliked":[],"artists":[],"covers":{}}"#;
        let read: Own = serde_json::from_str(old).unwrap();
        assert!(read.albums.is_empty() && read.lists == own.lists);
        for file in [&without, &with] {
            let before: Before = serde_json::from_str(file).unwrap();
            assert!(before.lists == own.lists && before.artists.is_empty());
        }
    }

    /// Save and Saved: an album saved here is in the library, newest first and once,
    /// ahead of Spotify's (one saved in both places is listed once, as saved here);
    /// taken out, it is gone from the file, and Spotify's are as they were.
    #[test]
    fn an_album_is_saved_here_and_taken_out_again() {
        crate::store::test_profile();
        let album = |id: &str, name: &str| crate::api::Card { id: id.into(), name: name.into(), sub: "Vela".into(), ..Default::default() };
        let (a, b) = (album("toggle-test:a", "First"), album("toggle-test:b", "Second"));
        let mine = || super::albums(&[]).into_iter().filter(|c| c.id.starts_with("toggle-test:")).map(|c| c.id).collect::<Vec<_>>();
        assert!(!super::saves_album(&a.id));
        super::save_album(&a, true);
        super::save_album(&b, true);
        // (Saved twice, still one.)
        super::save_album(&a, true);
        assert!(super::saves_album(&a.id) && super::saves_album(&b.id));
        assert_eq!(mine(), ["toggle-test:a", "toggle-test:b"]);
        assert!(super::albums(&[]).iter().filter(|c| c.id == a.id).all(|c| c.added > 0));
        // Spotify lists one of them too, and one of its own: each once, its own last.
        let spotify = [album("toggle-test:b", "Second (as Spotify has it)"), album("toggle-test:s", "Spotify's")];
        let all: Vec<(String, String)> = super::albums(&spotify).into_iter().filter(|c| c.id.starts_with("toggle-test:")).map(|c| (c.id, c.name)).collect();
        assert_eq!(all, [("toggle-test:a".to_owned(), "First".to_owned()), ("toggle-test:b".to_owned(), "Second".to_owned()), ("toggle-test:s".to_owned(), "Spotify's".to_owned())]);
        super::save_album(&a, false);
        super::save_album(&b, false);
        assert!(!super::saves_album(&a.id) && mine().is_empty());
        assert_eq!(super::albums(&spotify).into_iter().filter(|c| c.id.starts_with("toggle-test:")).count(), 2);
    }

    /// "Save to library" knows what it saved by the link it was opened by: a playlist
    /// that only has the same name is not it, and one deleted since no longer counts.
    #[test]
    fn a_list_saved_whole_is_known_by_its_link_not_its_name() {
        crate::store::test_profile();
        let link = "https://www.youtube.com/playlist?list=PLkept-by-link";
        // A playlist of the listener's own already called what the link's is.
        let same_name = super::create("Road trip (kept test)");
        assert_eq!(super::kept_as(link), None);
        let made = super::create("Road trip (kept test)");
        super::keep_from(link, &made.id);
        assert_eq!(super::kept_as(link).as_deref(), Some(made.id.as_str()));
        assert_eq!(super::kept_as("https://www.youtube.com/playlist?list=PLanother"), None);
        // Deleted, the link can be saved again; put back (an undo), it is saved still.
        super::delete(&made.id);
        assert_eq!(super::kept_as(link), None);
        super::restore(&made, Vec::new());
        assert_eq!(super::kept_as(link).as_deref(), Some(made.id.as_str()));
        // Saved again after a delete, it is the new one; the old note is let go of.
        super::delete(&made.id);
        let again = super::create("Road trip (kept test)");
        super::keep_from("spotify-list-kept-test", &again.id);
        super::keep_from(link, &again.id);
        assert_eq!(super::kept_as(link).as_deref(), Some(again.id.as_str()));
        assert!(!super::load().kept.values().any(|id| *id == made.id));
        // (Read back from the file as written, and by a build from before.)
        let own = super::load();
        let back: super::Own = serde_json::from_str(&serde_json::to_string(&own).unwrap()).unwrap();
        assert_eq!(back.kept.get(link), Some(&again.id));
        assert!(!serde_json::to_string(&super::Own::default()).unwrap().contains("kept"));
        for id in [&same_name.id, &again.id] {
            super::delete(id);
        }
    }

    /// A playlist made here keeps the order its songs are dragged into: it is how the
    /// songs are kept (playlist-extras.json), so how it lists and plays when next
    /// opened, each song still with when it was put in. Put back as it was (the
    /// undo), it is as before. One of Spotify's is never reordered here.
    #[test]
    fn a_playlists_new_order_is_kept() {
        crate::store::test_profile();
        let list = super::create("Reordered (test)").id;
        let song = |uri: &str| crate::api::Track { uri: uri.into(), name: uri.into(), ..Default::default() };
        super::add(&list, ["youtube:orderaaaaaa", "youtube:orderbbbbbb", "local:order-c", "youtube:orderdddddd"].map(song).to_vec());
        crate::youtube::edit_extras(&list, |held| held[0].added_at = 1_000);
        let held = || crate::youtube::extras(&list).into_iter().map(|t| t.uri).collect::<Vec<_>>();
        let before = held();
        // The first dragged to third.
        let order: Vec<String> = ["youtube:orderbbbbbb", "local:order-c", "youtube:orderaaaaaa", "youtube:orderdddddd"].map(str::to_owned).to_vec();
        assert!(super::reorder(&list, &order));
        assert_eq!(held(), order);
        assert_eq!(crate::youtube::extras(&list)[2].added_at, 1_000);
        // (The same again moves nothing; nor is a song lost to an order that leaves
        // it out, or one gained from an order naming a song not there.)
        assert!(!super::reorder(&list, &order));
        assert!(super::reorder(&list, &["youtube:orderdddddd".to_owned(), "youtube:not-in-it".to_owned()]));
        assert_eq!(held(), ["youtube:orderdddddd", "youtube:orderbbbbbb", "local:order-c", "youtube:orderaaaaaa"]);
        // Undone: as it was.
        assert!(super::reorder(&list, &before));
        assert_eq!(held(), before);
        // Not for one of Spotify's, whose songs added here follow Spotify's own.
        crate::youtube::edit_extras("37i9dQZF1DXorder", |held| *held = vec![song("youtube:ordereeeeee"), song("youtube:orderffffff")]);
        assert!(!super::reorder("37i9dQZF1DXorder", &["youtube:orderffffff".to_owned(), "youtube:ordereeeeee".to_owned()]));
        assert_eq!(crate::youtube::extras("37i9dQZF1DXorder")[0].uri, "youtube:ordereeeeee");
        crate::youtube::edit_extras("37i9dQZF1DXorder", Vec::clear);
        super::delete(&list);
    }

    #[test]
    fn playlists_made_in_the_same_moment_are_each_their_own() {
        crate::store::test_profile();
        let mut made: Vec<String> = (0..5).map(|i| super::create(&format!("At once {i}")).id).collect();
        // Nor is a deleted one's id given again.
        super::delete(&made[4]);
        made.push(super::create("After").id);
        assert!(made.iter().enumerate().all(|(i, id)| !made[..i].contains(id)), "{made:?}");
        for id in &made {
            super::delete(id);
        }
    }

    #[test]
    fn a_song_put_in_a_playlist_is_its_newest() {
        crate::store::test_profile();
        let list = super::create("Newest first").id;
        let song = |uri: &str, added_at: u64| crate::api::Track { uri: uri.into(), name: uri.into(), added_at, ..Default::default() };
        super::add(&list, vec![song("youtube:aaaaaaaaaaa", 0)]);
        // (That one put in a while ago.)
        crate::youtube::edit_extras(&list, |held| held[0].added_at = 1_000);
        let before = crate::now_secs();
        super::add(&list, vec![song("local:dropped", 5)]);
        let held = crate::youtube::extras(&list);
        let last = held.last().unwrap();
        assert_eq!(last.uri, "local:dropped");
        // Put in now, whatever date it came with: first under Date added, newest first.
        assert!(last.added_at >= before);
        let mut shown: Vec<usize> = (0..held.len()).collect();
        crate::arrange::arrange(&held, &mut shown, &crate::arrange::View { sort: crate::arrange::Sort::Added, desc: true, ..Default::default() }, &crate::arrange::Known::default());
        assert_eq!(held[shown[0]].uri, "local:dropped");
    }

    /// The library as 0.5.0 (`update::FLOOR`) wrote it still reads, whole.
    #[test]
    fn the_library_written_by_the_oldest_kept_version_still_reads() {
        let old: super::Own = serde_json::from_str(include_str!("fixtures/golden-0.5.0/library.json")).unwrap();
        assert_eq!(old.lists, [("noobify-list-1".to_owned(), "Road trip".to_owned()), ("noobify-list-2".to_owned(), "Local files".to_owned())]);
        assert_eq!(old.names["37i9dQZF1DXcBWIGoYBM5M"], "Hits, renamed");
        assert_eq!(old.dropped["37i9dQZF1DXcBWIGoYBM5M"], ["spotify:track:4uLU6hMCjMI75M1A2tKUQC"]);
        assert_eq!(old.unliked, ["spotify:track:7GhIk7Il098yCjg4BQjzvb"]);
        assert_eq!((old.artists.len(), old.artists[0].name.as_str(), old.artists[0].added), (1, "Drake", 1764700000));
        assert_eq!(old.covers["noobify-list-1"], "noobify-list-1.jpg");
        assert_eq!(old.catch_all.as_deref(), Some("noobify-list-2"));
        assert_eq!(old.imported, ["noobify-list-3"]);
    }
}
