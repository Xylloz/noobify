//! Songs from files on this computer (MP3, WAV, FLAC, M4A, OGG, Opus…), dropped onto
//! a playlist. Each is played from where it is: nothing is copied, nothing asked of
//! YouTube. A song is `local:<id>`, its id taken from the file's size and first bytes,
//! so the same file dropped twice is one song, and one that was moved or renamed is
//! still recognised once found again.
//!
//! What is known about each (where it is, and its title, artist, album and cover as
//! read from its tags or as edited here) is kept in `local.json`; a cover read from
//! the file or picked here is kept in `local/`, so it stays when the file moves.
//!
//! A file that isn't where it was is looked for (by name and size, then by its id)
//! in the folder it was in and those around it, the folders other local songs are in,
//! and Music, Downloads and the Desktop. Found, it is remembered there; not found,
//! the song shows as missing until it is located by hand ("Locate file…").

use crate::api::Track;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The kinds of file taken, by extension: what ffmpeg plays that people keep music in.
pub const KINDS: [&str; 12] = ["mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff", "alac"];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    /// A cover kept in `local/` (from the file's tags, or picked here).
    pub cover: Option<String>,
    /// A cover found online for its artist and title, when the file has none.
    pub art: Option<String>,
    /// Whether a cover was looked for online already (found or not).
    pub looked: bool,
}

pub fn is_local(uri: &str) -> bool {
    uri.starts_with("local:")
}

/// (The tests keep theirs apart, never in the real profile.)
fn home() -> PathBuf {
    if cfg!(test) { std::env::temp_dir().join("nb-local-test-home") } else { crate::config::dir() }
}

fn store() -> PathBuf {
    home().join("local.json")
}

fn covers() -> PathBuf {
    home().join("local")
}

static ALL: Mutex<Option<HashMap<String, Entry>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<String, Entry>) -> R) -> R {
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(|| std::fs::read_to_string(store()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    f(all)
}

fn change<R>(f: impl FnOnce(&mut HashMap<String, Entry>) -> R) -> R {
    with(|all| {
        let r = f(all);
        if let Ok(text) = serde_json::to_string(all) {
            let _ = crate::config::save(store(), text);
        }
        r
    })
}

pub fn entry(uri: &str) -> Option<Entry> {
    with(|all| all.get(uri).cloned())
}

/// The id of the file at `path`: its size and its first 64 KB, so two copies of one
/// file are one song, and a moved one is known again.
fn id_of(path: &Path) -> Option<(String, u64)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let mut head = vec![0u8; 64 * 1024];
    let n = f.read(&mut head).ok()?;
    let mut hash = 0xcbf29ce484222325u64;
    for b in size.to_le_bytes().iter().chain(&head[..n]) {
        hash = (hash ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    Some((format!("local:{hash:016x}"), size))
}

fn file_url(path: &Path) -> String {
    format!("file://{}", path.to_string_lossy().replace('\\', "/"))
}

/// The song as shown and played.
pub fn track(uri: &str, e: &Entry) -> Track {
    let art = e.cover.as_deref().filter(|c| Path::new(c).exists()).map(|c| file_url(Path::new(c))).or_else(|| e.art.clone());
    Track {
        uri: uri.to_owned(),
        name: e.title.clone(),
        artists: e.artist.clone(),
        credits: if e.artist.is_empty() { Vec::new() } else { vec![(e.artist.clone(), String::new())] },
        album: e.album.clone(),
        art: art.clone(),
        art_big: art,
        duration_ms: e.duration_ms,
        ..Default::default()
    }
}

/// Whether `path` is a kind of file taken.
pub fn takes(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|x| KINDS.contains(&x.to_ascii_lowercase().as_str()))
}

/// The music files at these paths (a folder gives what's in it, a level or two down),
/// in order, as songs: read from their tags the first time, as known after.
pub fn import(paths: &[PathBuf]) -> Vec<Track> {
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, 3, &mut |f| {
                if takes(f) {
                    files.push(f.to_owned());
                }
                files.len() < 2000
            });
        } else if takes(p) {
            files.push(p.clone());
        }
    }
    let mut songs = Vec::new();
    for f in files {
        let Some((uri, size)) = id_of(&f) else { continue };
        let known = entry(&uri);
        let e = match known {
            // Known already: only where it is now is new.
            Some(mut e) => {
                e.path = f.to_string_lossy().into_owned();
                change(|all| all.insert(uri.clone(), e.clone()));
                e
            }
            None => {
                let e = read(&f, &uri, size);
                change(|all| all.insert(uri.clone(), e.clone()));
                e
            }
        };
        if songs.iter().all(|t: &Track| t.uri != uri) {
            songs.push(track(&uri, &e));
        }
    }
    songs
}

/// What the file's tags say, with its name standing in for what they don't
/// ("Artist - Title.mp3" gives both).
fn read(path: &Path, uri: &str, size: u64) -> Entry {
    use lofty::prelude::*;
    let stem = path.file_stem().map(|s| s.to_string_lossy().trim().to_owned()).unwrap_or_default();
    let (stem_artist, stem_title) = match stem.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => (a.trim().to_owned(), t.trim().to_owned()),
        _ => (String::new(), stem.clone()),
    };
    let mut e = Entry { path: path.to_string_lossy().into_owned(), size, title: stem_title, artist: stem_artist, ..Default::default() };
    let Ok(tagged) = lofty::read_from_path(path) else { return e };
    e.duration_ms = tagged.properties().duration().as_millis() as u32;
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else { return e };
    let clean = |s: Option<std::borrow::Cow<'_, str>>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Some(title) = clean(tag.title()) {
        e.title = title;
    }
    if let Some(artist) = clean(tag.artist()) {
        e.artist = artist;
    }
    if let Some(album) = clean(tag.album()) {
        e.album = album;
    }
    // The front cover (else the first picture) is kept beside the others here.
    let pics = tag.pictures();
    let front = pics.iter().find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront).or_else(|| pics.first());
    if let Some(pic) = front {
        e.cover = keep_cover(uri, pic.data()).ok();
    }
    e
}

/// Keeps a picture (its middle square) as the song's cover. Gives where it's kept.
fn keep_cover(uri: &str, bytes: &[u8]) -> Result<String, String> {
    let picture = image::load_from_memory(bytes).map_err(|_| "That picture couldn't be read. Try a JPEG, PNG, GIF or WebP".to_owned())?;
    let square = crate::library::squared(&picture)?;
    let _ = std::fs::create_dir_all(covers());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    // Named anew each time: a picture is remembered by its address while shown.
    let file = covers().join(format!("{}-{now}.jpg", uri.trim_start_matches("local:")));
    square.to_rgb8().save_with_format(&file, image::ImageFormat::Jpeg).map_err(|e| format!("Couldn't keep the cover: {e}"))?;
    Ok(file.to_string_lossy().into_owned())
}

/// Makes the picture at `from` the song's cover, or (`None`) goes back to none, so
/// one is looked for online again. Gives the song as it is now.
pub fn set_cover(uri: &str, from: Option<&Path>) -> Result<Track, String> {
    let made = match from {
        Some(from) => Some(keep_cover(uri, &std::fs::read(from).map_err(|e| format!("Couldn't open that picture: {e}"))?)?),
        None => None,
    };
    let (old, e) = change(|all| {
        let e = all.get_mut(uri)?;
        let old = std::mem::replace(&mut e.cover, made);
        if e.cover.is_none() {
            e.looked = false;
            e.art = None;
        }
        Some((old, e.clone()))
    })
    .ok_or("That song isn't one of the local files any more")?;
    if let Some(old) = old {
        let _ = std::fs::remove_file(old);
    }
    let t = track(uri, &e);
    spread(&t);
    Ok(t)
}

/// Changes the song's title, artist and album as shown everywhere (the file itself is
/// left alone). Gives the song as it is now.
pub fn edit(uri: &str, title: &str, artist: &str, album: &str) -> Option<Track> {
    let e = change(|all| {
        let e = all.get_mut(uri)?;
        let named_anew = e.artist != artist.trim() || e.title != title.trim();
        e.title = title.trim().to_owned();
        e.artist = artist.trim().to_owned();
        e.album = album.trim().to_owned();
        // A cover found online was for the old name: looked for again.
        if named_anew && e.art.is_some() {
            e.art = None;
            e.looked = false;
        }
        Some(e.clone())
    })?;
    let t = track(uri, &e);
    spread(&t);
    Some(t)
}

/// Puts the song as it is now in every playlist holding it.
fn spread(t: &Track) {
    crate::youtube::edit_every_extra(|x| {
        if x.uri == t.uri {
            *x = t.clone();
        }
    });
}

/// Looks for covers online for local songs that have none, by artist and title in
/// the open catalogue: the cover of the record that song is on. A song without an
/// artist isn't looked up (a title alone too often finds another song's cover).
/// Gives the songs given a cover.
pub fn find_covers(uris: &[String]) -> Vec<Track> {
    let mut found = Vec::new();
    for uri in uris {
        let Some(e) = entry(uri) else { continue };
        if e.looked || e.cover.is_some() || e.art.is_some() || e.artist.is_empty() || e.title.is_empty() {
            continue;
        }
        let art = crate::catalog::find(&e.artist, &e.title).and_then(|t| t.art_big.or(t.art)).or_else(|| itunes_cover(&e.artist, &e.title));
        let e = change(|all| {
            let e = all.get_mut(uri)?;
            e.looked = true;
            e.art = art.clone();
            Some(e.clone())
        });
        if let (Some(e), Some(_)) = (e, art) {
            let t = track(uri, &e);
            spread(&t);
            found.push(t);
        }
    }
    found
}

/// A cover from Apple's public music search, for songs the open catalogue lacks (it
/// has no Burial, say). Only one whose title and artist match: never a near guess.
fn itunes_cover(artist: &str, title: &str) -> Option<String> {
    let term: String = format!("{artist} {title}").bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let found: serde_json::Value = ureq::get(&format!("https://itunes.apple.com/search?term={term}&entity=song&limit=10")).header("User-Agent", "noobify (desktop music player)").call().ok()?.body_mut().read_json().ok()?;
    let (want_artist, want_title) = (crate::lyrics::norm(artist), crate::lyrics::norm(title));
    found["results"].as_array()?.iter().find(|r| crate::lyrics::norm(r["trackName"].as_str().unwrap_or_default()) == want_title && crate::lyrics::norm(r["artistName"].as_str().unwrap_or_default()) == want_artist).and_then(|r| r["artworkUrl100"].as_str()).map(|u| u.replace("100x100bb", "600x600bb"))
}

/// Goes through what's in `dir`, `depth` levels down, while `f` says to go on.
fn walk(dir: &Path, depth: u32, f: &mut dyn FnMut(&Path) -> bool) -> bool {
    let Ok(read) = std::fs::read_dir(dir) else { return true };
    let mut dirs = Vec::new();
    for item in read.flatten() {
        let p = item.path();
        let Ok(kind) = item.file_type() else { continue };
        if kind.is_dir() {
            dirs.push(p);
        } else if kind.is_file() && !f(&p) {
            return false;
        }
    }
    if depth > 0 {
        for d in dirs {
            // (Hidden and system folders hold no one's music.)
            let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.starts_with('.') || name.starts_with('$') || name.eq_ignore_ascii_case("node_modules") || name.eq_ignore_ascii_case("AppData") {
                continue;
            }
            if !walk(&d, depth - 1, f) {
                return false;
            }
        }
    }
    true
}

/// Where the song's file is now: where it was, or where it was found moved to.
/// `None` when it can't be found.
pub fn path(uri: &str) -> Option<PathBuf> {
    let e = entry(uri)?;
    let was = PathBuf::from(&e.path);
    if was.is_file() {
        return Some(was);
    }
    let found = look_for(uri, &e)?;
    change(|all| all.get_mut(uri).map(|x| x.path = found.to_string_lossy().into_owned()));
    crate::trace(&format!("local file moved: found again ({uri})"));
    Some(found)
}

/// Where a moved file went: same name and size, else (renamed) same id, in the
/// places it's likely to be.
fn look_for(uri: &str, e: &Entry) -> Option<PathBuf> {
    let was = PathBuf::from(&e.path);
    let name = was.file_name()?.to_owned();
    let mut places: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if p.is_dir() && !places.iter().any(|x| p.starts_with(x)) {
            places.retain(|x| !x.starts_with(&p));
            places.push(p);
        }
    };
    // The folder it was in, or the nearest one still there, and the one above that.
    if let Some(near) = was.ancestors().skip(1).find(|d| d.is_dir()) {
        add(near.parent().filter(|p| p.parent().is_some()).unwrap_or(near).to_owned());
    }
    for other in with(|all| all.values().map(|x| x.path.clone()).collect::<Vec<_>>()) {
        if let Some(d) = Path::new(&other).parent() {
            add(d.to_owned());
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for d in ["Music", "Downloads", "Desktop", "OneDrive\\Music"] {
            add(home.join(d));
        }
    }
    let (mut by_name, mut by_id, mut seen) = (None, None, 0u32);
    for place in places {
        walk(&place, 4, &mut |f| {
            seen += 1;
            if f.file_name() == Some(name.as_os_str()) && std::fs::metadata(f).is_ok_and(|m| m.len() == e.size) {
                by_name = Some(f.to_owned());
                return false;
            }
            if by_id.is_none() && takes(f) && std::fs::metadata(f).is_ok_and(|m| m.len() == e.size) && id_of(f).is_some_and(|(id, _)| id == uri) {
                by_id = Some(f.to_owned());
            }
            seen < 60_000
        });
        if by_name.is_some() || seen >= 60_000 {
            break;
        }
    }
    by_name.or(by_id)
}

/// Points the song at a file picked by hand, when it was moved somewhere not looked
/// in. Another file entirely is taken too (a better copy, say): the song keeps its
/// name, cover and place in playlists.
pub fn locate(uri: &str, file: &Path) -> Result<(), String> {
    if !takes(file) {
        return Err("That isn't a music file noobify plays".into());
    }
    let size = std::fs::metadata(file).map_err(|e| crate::said::with_details("Couldn't open that file.", e))?.len();
    change(|all| all.get_mut(uri).map(|x| {
        x.path = file.to_string_lossy().into_owned();
        x.size = size;
    }))
    .ok_or_else(|| "That song isn't one of the local files any more".to_owned())?;
    forget_missing(uri);
    Ok(())
}

static MISSING: Mutex<Option<HashMap<String, (bool, std::time::Instant)>>> = Mutex::new(None);

/// Whether the song's file isn't where it was, for showing it dimmed. Checked at most
/// every few seconds a song, so long lists don't ask the disk each frame.
pub fn missing(uri: &str) -> bool {
    let mut m = MISSING.lock().unwrap_or_else(|e| e.into_inner());
    let m = m.get_or_insert_with(HashMap::new);
    if let Some((gone, when)) = m.get(uri)
        && when.elapsed() < std::time::Duration::from_secs(5)
    {
        return *gone;
    }
    let gone = entry(uri).is_none_or(|e| !Path::new(&e.path).is_file());
    m.insert(uri.to_owned(), (gone, std::time::Instant::now()));
    // Gone from where it was: looked for once a session, off the UI thread, so a
    // file that was only moved comes back by itself.
    static SOUGHT: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if gone && !cfg!(test) {
        let mut sought = SOUGHT.lock().unwrap_or_else(|e| e.into_inner());
        if !sought.iter().any(|u| u == uri) {
            sought.push(uri.to_owned());
            let uri = uri.to_owned();
            std::thread::spawn(move || {
                if path(&uri).is_some() {
                    forget_missing(&uri);
                }
            });
        }
    }
    gone
}

fn forget_missing(uri: &str) {
    if let Some(m) = MISSING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(uri);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file dropped is read, known again when moved and renamed, and its edits and
    /// cover stay with it.
    #[test]
    fn local_files_are_followed_when_moved() {
        let dir = std::env::temp_dir().join(format!("nb-local-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        // A tiny WAV: header and a little silence.
        let mut wav = Vec::new();
        let data = vec![0u8; 8000];
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let first = dir.join("a/b/Some Artist - Some Song.wav");
        std::fs::write(&first, &wav).unwrap();
        let songs = import(std::slice::from_ref(&first));
        assert_eq!(songs.len(), 1);
        let t = &songs[0];
        assert!(is_local(&t.uri));
        assert_eq!((t.name.as_str(), t.artists.as_str()), ("Some Song", "Some Artist"));
        assert!((900..=1100).contains(&t.duration_ms), "{}", t.duration_ms);
        // Dropped again: the same song.
        assert_eq!(import(std::slice::from_ref(&first))[0].uri, t.uri);
        // Renamed and moved up a folder: found again by its id.
        let moved = dir.join("a/renamed.wav");
        std::fs::rename(&first, &moved).unwrap();
        assert_eq!(path(&t.uri).as_deref(), Some(moved.as_path()));
        // Edited: the new name stays with it.
        let e = edit(&t.uri, "New Name", "Someone", "An Album").unwrap();
        assert_eq!((e.name.as_str(), e.album.as_str()), ("New Name", "An Album"));
        // Gone: missing, until pointed at by hand.
        std::fs::remove_file(&moved).unwrap();
        forget_missing(&t.uri);
        assert!(missing(&t.uri));
        let elsewhere = dir.join("copy.wav");
        std::fs::write(&elsewhere, &wav).unwrap();
        locate(&t.uri, &elsewhere).unwrap();
        assert!(!missing(&t.uri));
        change(|all| all.remove(&t.uri));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
