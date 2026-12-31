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
//! A file that isn't where it was is found again, in this order:
//! 1. By the id Windows gives it on its drive (NTFS and ReFS keep it through every
//!    rename and move on that drive): Windows says where it is now, wherever that is,
//!    with nothing searched. The drive is known by its serial number, so one that
//!    comes back under another letter (a USB drive) is still found.
//! 2. When one song is found moved (or located by hand), the others that were in the
//!    same folder are looked for in its new one: a moved album comes back whole, even
//!    from another drive, where the id is new.
//! 3. By name and size, then by content, in the folder it was in and those around it,
//!    the folders other local songs are in, and Music (wherever Windows keeps it),
//!    Downloads and the Desktop.
//! Not found, the song shows as missing, and is looked for again now and then (a
//! drive plugged back in), until it is located by hand ("Locate file…").

use crate::api::Track;
use crate::decode::{COVER_ALLOC, COVER_MOST, decode_image};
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
    /// The serial number of the drive the file is on, and the file's id there (hex),
    /// for asking Windows where it went. Empty where the drive keeps no lasting ids
    /// (FAT and exFAT, as on many USB sticks).
    pub volume: u64,
    pub file_id: String,
    /// The genre its tags name ("Deep House", "Rock; Pop"), as written; empty when they
    /// name none, or for a song read before this was kept.
    pub genre: String,
}

pub fn is_local(uri: &str) -> bool {
    uri.starts_with("local:")
}

/// (A test run's is its own profile, see `config::dir`: never the real one, nor one
/// shared with earlier runs, whose songs a new file could be taken for when Windows
/// gives it a file id one of theirs had.)
fn home() -> PathBuf {
    crate::config::dir()
}

fn store() -> PathBuf {
    home().join("local.json")
}

fn covers() -> PathBuf {
    home().join("local")
}

static ALL: crate::store::Store<HashMap<String, Entry>> = crate::store::Store::new(store, "your local songs");

fn with<R>(f: impl FnOnce(&HashMap<String, Entry>) -> R) -> R {
    ALL.read(f)
}

/// (Nothing, as if no song matched, while the file can't be read.)
fn change<R: Default>(f: impl FnOnce(&mut HashMap<String, Entry>) -> R) -> R {
    ALL.edit(f).unwrap_or_default()
}

/// Every local song, as shown and played.
pub fn all() -> Vec<Track> {
    with(|all| all.iter().map(|(uri, e)| track(uri, e)).collect())
}

pub fn entry(uri: &str) -> Option<Entry> {
    with(|all| all.get(uri).cloned())
}

/// Every local song's entry, taken in one go (for the phone's song copy, see `lan_index`).
pub fn entries() -> HashMap<String, Entry> {
    with(|all| all.clone())
}

/// The id of the file at `path`: its size and its first 64 KB, so two copies of one
/// file are one song, and a moved one is known again.
pub(crate) fn id_of(path: &Path) -> Option<(String, u64)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let mut head = vec![0u8; 64 * 1024];
    let n = f.read(&mut head).ok()?;
    let hash = crate::hash::fnv1a64(size.to_le_bytes().iter().chain(&head[..n]).copied());
    Some((format!("local:{hash:016x}"), size))
}

/// The drive serial and id of the file (or folder) at `path`.
#[cfg(windows)]
fn file_id(path: &Path) -> Option<(u64, [u8; 16])> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FILE_READ_ATTRIBUTES, FileIdInfo, GetFileInformationByHandleEx};
    let f = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path).ok()?;
    id_of_handle(&f, |h, info: &mut FILE_ID_INFO| unsafe { GetFileInformationByHandleEx(h, FileIdInfo, (info as *mut FILE_ID_INFO).cast(), size_of::<FILE_ID_INFO>() as u32) } != 0)
}

#[cfg(windows)]
fn id_of_handle(f: &std::fs::File, ask: impl Fn(windows_sys::Win32::Foundation::HANDLE, &mut windows_sys::Win32::Storage::FileSystem::FILE_ID_INFO) -> bool) -> Option<(u64, [u8; 16])> {
    use std::os::windows::io::AsRawHandle;
    let mut info = windows_sys::Win32::Storage::FileSystem::FILE_ID_INFO::default();
    ask(f.as_raw_handle(), &mut info).then_some((info.VolumeSerialNumber, info.FileId.Identifier)).filter(|(_, id)| id.iter().any(|b| *b != 0))
}

/// The device and file number of the file (or folder) at `path` (macOS, Linux): what
/// stays the same when it is renamed or moved within its drive.
#[cfg(not(windows))]
fn file_id(path: &Path) -> Option<(u64, [u8; 16])> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&m.ino().to_le_bytes());
    Some((m.dev(), id)).filter(|(_, id)| id.iter().any(|b| *b != 0))
}

fn hex(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

/// Notes the drive and id of the song's file as it is now, at `path`.
pub(crate) fn note_id(e: &mut Entry, path: &Path) {
    if let Some((volume, id)) = file_id(path) {
        e.volume = volume;
        e.file_id = hex(&id);
    }
}

/// Where Windows says the file with this id is now, on the drive with this serial
/// (whatever letter it has today). `None` for one deleted, in the Recycle Bin, or on
/// a drive that isn't here.
#[cfg(windows)]
fn by_file_id(volume: u64, id: &str) -> Option<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    if id.len() != 32 {
        return None;
    }
    let mut want = [0u8; 16];
    for (i, b) in want.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).ok()?;
    }
    let drives = unsafe { GetLogicalDrives() };
    for n in 0..26u8 {
        if drives & (1 << n) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + n) as char);
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // (Fixed and removable drives only: a network drive or an empty disc drive
        // can keep the asker waiting.)
        let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if kind != 2 && kind != 3 {
            continue;
        }
        let Some(dir) = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&root).ok() else { continue };
        if file_id(Path::new(&root)).map(|(v, _)| v) != Some(volume) {
            continue;
        }
        let desc = FILE_ID_DESCRIPTOR { dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32, Type: ExtendedFileIdType, Anonymous: FILE_ID_DESCRIPTOR_0 { ExtendedFileId: FILE_ID_128 { Identifier: want } } };
        let h = unsafe { OpenFileById(dir.as_raw_handle(), &desc, FILE_READ_ATTRIBUTES, 7, std::ptr::null(), 0) };
        if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return None;
        }
        let h = unsafe { OwnedHandle::from_raw_handle(h) };
        let mut buf = vec![0u16; 32768];
        let n = unsafe { GetFinalPathNameByHandleW(h.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..n]);
        let path = PathBuf::from(full.strip_prefix(r"\\?\").filter(|p| !p.starts_with("UNC\\")).unwrap_or(&full));
        if path.to_string_lossy().to_ascii_lowercase().contains("\\$recycle.bin\\") {
            return None;
        }
        return Some(path);
    }
    None
}

/// Where macOS says the file with this number is now, on the drive it was on: macOS
/// opens a file by its drive's and its own number (`/.vol/<drive>/<file>`) and then
/// says where that is. `None` for one deleted, in the Trash, or on a drive that isn't
/// here. (Only the drive as it was numbered when the file was last seen: a drive
/// plugged in again may be given another number, and asking the others for the file's
/// number could find some other file there. Such a file is found by searching, as
/// before.)
#[cfg(target_os = "macos")]
fn by_file_id(volume: u64, id: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::io::AsRawFd;
    if id.len() != 32 {
        return None;
    }
    let mut number = [0u8; 8];
    for (i, b) in number.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).ok()?;
    }
    let number = u64::from_le_bytes(number);
    let f = std::fs::File::open(format!("/.vol/{volume}/{number}")).ok()?;
    // SAFETY: `F_GETPATH` writes a path of at most `PATH_MAX` bytes, ending in 0.
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } != 0 {
        return None;
    }
    buf.truncate(buf.iter().position(|b| *b == 0)?);
    let path = PathBuf::from(std::ffi::OsString::from_vec(buf));
    let trash = path.components().any(|c| matches!(c.as_os_str().to_str(), Some(".Trash" | ".Trashes")));
    (!trash && path.is_file()).then_some(path)
}

/// (Linux: a file can't be asked for by its number, so one that moved is found by
/// where it was last seen, its name and its size.)
#[cfg(all(unix, not(target_os = "macos")))]
fn by_file_id(_volume: u64, _id: &str) -> Option<PathBuf> {
    None
}

/// After a song's file was found moved from `was` to `now`: the other songs that were
/// in the same folder, looked for (same name and size) in the new one.
fn follow_folder(was: &Path, now: &Path) {
    let (Some(old_dir), Some(new_dir)) = (was.parent(), now.parent()) else { return };
    if old_dir == new_dir {
        return;
    }
    let moved: Vec<String> = change(|all| {
        let mut moved = Vec::new();
        for (uri, e) in all.iter_mut() {
            let p = PathBuf::from(&e.path);
            if p.parent() != Some(old_dir) || p.is_file() {
                continue;
            }
            let Some(name) = p.file_name() else { continue };
            let there = new_dir.join(name);
            if std::fs::metadata(&there).is_ok_and(|m| m.is_file() && m.len() == e.size) {
                e.path = there.to_string_lossy().into_owned();
                note_id(e, &there);
                moved.push(uri.clone());
            }
        }
        moved
    });
    for uri in &moved {
        forget_missing(uri);
    }
    if !moved.is_empty() {
        crate::trace(&format!("local files moved: {} more found in the same new folder", moved.len()));
    }
}

pub(crate) fn file_url(path: &Path) -> String {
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
                note_id(&mut e, &f);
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

/// Imports a single local audio file and optionally applies known metadata (e.g. from
/// an exported playlist manifest or M3U8 `#EXTINF`), preserving tags where overrides
/// are empty. Used by portable playlist import so exact track metadata survives.
pub fn import_with_meta(
    path: &Path,
    title: Option<&str>,
    artist: Option<&str>,
    album: Option<&str>,
    duration_ms: Option<u32>,
) -> Option<Track> {
    let (uri, size) = id_of(path)?;
    let mut e = match entry(&uri) {
        Some(mut known) => {
            known.path = path.to_string_lossy().into_owned();
            known.size = size;
            note_id(&mut known, path);
            known
        }
        None => read(path, &uri, size),
    };
    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        e.title = t.to_owned();
    }
    if let Some(a) = artist.map(str::trim).filter(|s| !s.is_empty()) {
        e.artist = a.to_owned();
    }
    if let Some(al) = album.map(str::trim).filter(|s| !s.is_empty()) {
        e.album = al.to_owned();
    }
    if let Some(ms) = duration_ms.filter(|&ms| ms > 0) {
        e.duration_ms = ms;
    }
    change(|all| all.insert(uri.clone(), e.clone()));
    forget_missing(&uri);
    Some(track(&uri, &e))
}

/// What the file's tags say, with its name standing in for what they don't
/// ("Artist - Title.mp3" gives both).
pub(crate) fn read(path: &Path, uri: &str, size: u64) -> Entry {
    use lofty::prelude::*;
    let stem = path.file_stem().map(|s| s.to_string_lossy().trim().to_owned()).unwrap_or_default();
    let (stem_artist, stem_title) = match stem.split_once(" - ") {
        Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => (a.trim().to_owned(), t.trim().to_owned()),
        _ => (String::new(), stem.clone()),
    };
    let mut e = Entry { path: path.to_string_lossy().into_owned(), size, title: stem_title, artist: stem_artist, ..Default::default() };
    note_id(&mut e, path);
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
    if let Some(genre) = clean(tag.genre()) {
        e.genre = genre;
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
    keep_picture(uri, &crate::decode::cover(bytes).map_err(crate::decode::said)?)
}

fn keep_picture(uri: &str, picture: &image::DynamicImage) -> Result<String, String> {
    let square = crate::library::squared(picture)?;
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
        Some(from) => Some(keep_cover(uri, &crate::decode::file(from).map_err(|e| format!("Couldn't open that picture: {e}"))?)?),
        None => None,
    };
    swap_cover(uri, made)
}

/// A picture sent with the song, as its cover: a JPEG alone.
pub(crate) fn set_cover_sent(uri: &str, jpeg: &[u8]) -> Result<Track, String> {
    swap_cover(uri, Some(keep_picture(uri, &decode_image(jpeg, &[image::ImageFormat::Jpeg], COVER_MOST, COVER_ALLOC).map_err(crate::decode::said)?)?))
}

fn swap_cover(uri: &str, made: Option<String>) -> Result<Track, String> {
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

/// Puts the song as it is now in every playlist holding it, and in the liked songs.
pub(crate) fn spread(t: &Track) {
    crate::youtube::edit_every_extra(|x| {
        if x.uri == t.uri {
            *x = t.clone();
        }
    });
    crate::youtube::refresh_saved(t);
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
        // Looked for only once both answered: a cover found, or truly none to find.
        // A question unanswered (offline, say) is "couldn't tell", looked for again later.
        let catalog = crate::catalog::find_answered(&e.artist, &e.title);
        let (art, looked) = match catalog.clone().flatten().and_then(|t| t.art_big.or(t.art)) {
            Some(art) => (Some(art), true),
            None => match itunes_cover(&e.artist, &e.title) {
                Ok(Some(art)) => (Some(art), true),
                Ok(None) => (None, catalog.is_some()),
                Err(()) => (None, false),
            },
        };
        if !looked {
            continue;
        }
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
/// Err when it couldn't be asked or didn't answer.
fn itunes_cover(artist: &str, title: &str) -> Result<Option<String>, ()> {
    let term = crate::http::encode(&format!("{artist} {title}"));
    let found: serde_json::Value = crate::http::get(&format!("https://itunes.apple.com/search?term={term}&entity=song&limit=10")).header("User-Agent", crate::http::USER_AGENT).call().map_err(|_| ())?.body_mut().read_json().map_err(|_| ())?;
    let (want_artist, want_title) = (crate::lyrics::norm(artist), crate::lyrics::norm(title));
    let Some(results) = found["results"].as_array() else { return Err(()) };
    Ok(results.iter().find(|r| crate::lyrics::norm(r["trackName"].as_str().unwrap_or_default()) == want_title && crate::lyrics::norm(r["artistName"].as_str().unwrap_or_default()) == want_artist).and_then(|r| r["artworkUrl100"].as_str()).map(|u| u.replace("100x100bb", "600x600bb")))
}

/// Whether a folder of this name is passed over when looking for music: hidden and
/// system folders hold no one's.
pub(crate) fn passed_over(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('$') || name.eq_ignore_ascii_case("node_modules") || name.eq_ignore_ascii_case("AppData")
}

/// Notes these songs as they are now, all in one go (a folder's worth at once).
pub(crate) fn put(songs: Vec<(String, Entry)>) {
    if songs.is_empty() {
        return;
    }
    change(|all| {
        for (uri, e) in songs {
            all.insert(uri, e);
        }
    });
}

/// Forgets these songs (a test's own, once it's done).
#[cfg(test)]
pub(crate) fn forget(uris: &[String]) {
    change(|all| uris.iter().for_each(|u| drop(all.remove(u))));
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
            let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if passed_over(&name) {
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
    find(uri, true)
}

/// `path`, without searching folders for a file that was moved: where it was, or where
/// its id says it is now, which take no time. For where a search's wait (as long as the
/// drive takes over tens of thousands of files) would be felt, like the player's own
/// thread, which has the search made elsewhere (see `player::Engine::load`).
pub fn quick(uri: &str) -> Option<PathBuf> {
    find(uri, false)
}

/// `path`, searching folders only when `search` (the id and the folder its
/// neighbours moved to are always asked: they take no time).
fn find(uri: &str, search: bool) -> Option<PathBuf> {
    let e = entry(uri)?;
    let was = PathBuf::from(&e.path);
    if was.is_file() {
        // (Songs added before ids were kept get theirs now.)
        if e.file_id.is_empty() {
            change(|all| all.get_mut(uri).map(|x| note_id(x, &was)));
        }
        return Some(was);
    }
    let same = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == e.size);
    let (found, how) = if let Some(p) = Some(e.volume).filter(|v| *v != 0).and_then(|v| by_file_id(v, &e.file_id)).filter(|p| same(p)) {
        (p, "by its id")
    } else if search && let Some(p) = look_for(uri, &e) {
        (p, "by searching")
    } else {
        return None;
    };
    change(|all| all.get_mut(uri).map(|x| {
        x.path = found.to_string_lossy().into_owned();
        note_id(x, &found);
    }));
    crate::trace(&format!("local file moved: found again {how} ({uri})"));
    follow_folder(&was, &found);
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
    if let Some(music) = music_folder() {
        add(music);
    }
    if let Some(home) = crate::config::home_dir() {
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

/// Where Windows keeps this person's Music folder (it may have been moved to another
/// drive, or into OneDrive).
#[cfg(windows)]
pub(crate) fn music_folder() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let key: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders".encode_utf16().chain([0]).collect();
    let name: Vec<u16> = "My Music".encode_utf16().chain([0]).collect();
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) } == 0;
    let text = String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]);
    (ok && !text.is_empty()).then(|| PathBuf::from(text))
}

/// This person's Music folder (macOS, Linux): the one the desktop names as theirs
/// (Linux: `XDG_MUSIC_DIR` in `user-dirs.dirs`, which may be translated or moved), or
/// `Music` in their home folder. `None` when there is no such folder.
#[cfg(not(windows))]
pub(crate) fn music_folder() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
    let named = if cfg!(target_os = "macos") {
        None
    } else {
        let config = std::env::var_os("XDG_CONFIG_HOME").filter(|c| !c.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
        std::fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| xdg_music_dir(&text, &home))
    };
    Some(named.unwrap_or_else(|| home.join("Music"))).filter(|dir| dir.is_dir())
}

/// The Music folder a `user-dirs.dirs` file names: its `XDG_MUSIC_DIR="…"` line, which
/// is a full path or starts with `$HOME`. (One that names the home folder itself means
/// "none", as the desktop writes it for a folder that was removed.)
#[cfg(any(not(windows), test))]
fn xdg_music_dir(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().filter_map(|l| l.trim().strip_prefix("XDG_MUSIC_DIR=")).next_back()?.trim().trim_matches('"');
    let dir = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None if value.starts_with('/') => PathBuf::from(value),
        None => return None,
    };
    (dir.components().ne(home.components())).then_some(dir)
}

/// Points the song at a file picked by hand, when it was moved somewhere not looked
/// in. Another file entirely is taken too (a better copy, say): the song keeps its
/// name, cover and place in playlists.
pub fn locate(uri: &str, file: &Path) -> Result<(), String> {
    if !takes(file) {
        return Err("That isn't a music file noobify plays".into());
    }
    let size = std::fs::metadata(file).map_err(|e| crate::said::with_details("Couldn't open that file.", e))?.len();
    let was = change(|all| all.get_mut(uri).map(|x| {
        let was = PathBuf::from(&x.path);
        x.path = file.to_string_lossy().into_owned();
        x.size = size;
        note_id(x, file);
        was
    }))
    .ok_or_else(|| "That song isn't one of the local files any more".to_owned())?;
    forget_missing(uri);
    // The rest of its folder most likely went the same way.
    follow_folder(&was, file);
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
    // Gone from where it was: looked for off the UI thread, so a file that was only
    // moved comes back by itself. By id every minute (a drive plugged back in), the
    // folders searched only the first time in a session.
    static SOUGHT: Mutex<Option<HashMap<String, std::time::Instant>>> = Mutex::new(None);
    if gone && !cfg!(test) {
        let mut sought = SOUGHT.lock().unwrap_or_else(|e| e.into_inner());
        let sought = sought.get_or_insert_with(HashMap::new);
        let first = !sought.contains_key(uri);
        if sought.get(uri).is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60)) {
            sought.insert(uri.to_owned(), std::time::Instant::now());
            let uri = uri.to_owned();
            crate::pool::spawn(move || {
                if find(&uri, first).is_some() {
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

    /// A file's details changed (its title, artists, cover): its copy among the liked
    /// songs is as it is now too, as its copies in playlists are; a song not liked isn't
    /// added, and the others stay as they were.
    #[test]
    fn a_changed_file_is_as_it_is_now_among_the_liked_songs() {
        crate::store::test_profile();
        let song = |uri: &str, name: &str| Track { uri: uri.into(), name: name.into(), artists: "Before".into(), ..Default::default() };
        let (mine, other) = (song("local:/spread-test/mine.mp3", "Old title"), song("local:/spread-test/other.mp3", "Other"));
        crate::youtube::set_saved(&mine, true);
        crate::youtube::set_saved(&other, true);
        let now = Track { name: "New title".into(), artists: "After".into(), art: Some("https://i.scdn.co/image/new".into()), ..mine.clone() };
        spread(&now);
        let saved = crate::youtube::saved();
        let got = |uri: &str| saved.iter().find(|t| t.uri == uri).cloned();
        assert_eq!(got(&mine.uri).map(|t| (t.name, t.artists, t.art)), Some(("New title".to_owned(), "After".to_owned(), now.art.clone())));
        assert_eq!(got(&other.uri).map(|t| t.name), Some("Other".to_owned()));
        // (Where it was in the list: after the one liked later.)
        let place = |uri: &str| saved.iter().position(|t| t.uri == uri).unwrap();
        assert!(place(&other.uri) < place(&mine.uri));
        // The same again changes nothing; one not liked isn't added.
        assert!(!crate::youtube::refresh_saved(&now));
        let stranger = song("local:/spread-test/stranger.mp3", "Stranger");
        spread(&stranger);
        assert!(!crate::youtube::saved().iter().any(|t| t.uri == stranger.uri));
        crate::youtube::set_saved(&mine, false);
        crate::youtube::set_saved(&other, false);
    }

    /// The Music folder Linux's desktop names: under the home folder or anywhere else,
    /// the last line said; not one written as the home folder itself (a folder that was
    /// removed), nor anything that isn't a full path.
    #[test]
    fn the_desktops_music_folder_is_read_from_user_dirs() {
        let home = Path::new("/home/kim");
        assert_eq!(xdg_music_dir("# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_MUSIC_DIR=\"$HOME/Musik\"\n", home), Some(PathBuf::from("/home/kim/Musik")));
        assert_eq!(xdg_music_dir("XDG_MUSIC_DIR=\"/mnt/big/music\"", home), Some(PathBuf::from("/mnt/big/music")));
        assert_eq!(xdg_music_dir("XDG_MUSIC_DIR=\"$HOME/a\"\n  XDG_MUSIC_DIR=\"$HOME/b\"", home), Some(PathBuf::from("/home/kim/b")));
        assert_eq!(xdg_music_dir("XDG_MUSIC_DIR=\"$HOME/\"", home), None);
        assert_eq!(xdg_music_dir("XDG_MUSIC_DIR=\"Music\"", home), None);
        assert_eq!(xdg_music_dir("XDG_VIDEOS_DIR=\"$HOME/Videos\"", home), None);
    }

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
        assert_eq!(path(&t.uri).map(same_file), Some(same_file(moved.clone())));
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

    /// A path as Windows names the file in full: a file found by its id comes back by
    /// its long name, where the temp folder may be written short (`RUNNER~1`).
    fn same_file(p: PathBuf) -> PathBuf {
        std::fs::canonicalize(&p).unwrap_or(p)
    }

    /// `quick` never searches: a file gone from where it was, with no id to find it by
    /// (a copy of it has its own), isn't found by it, though it lies right where a
    /// search would look first. Where it is, it is found at once.
    #[test]
    fn the_quick_lookup_never_searches_folders() {
        let dir = std::env::temp_dir().join(format!("nb-local-quick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let first = dir.join("a/Quick Artist - Quick Song.mp3");
        std::fs::write(&first, format!("quick lookup {}", std::process::id()).repeat(60)).unwrap();
        let songs = import(std::slice::from_ref(&first));
        assert_eq!(songs.len(), 1);
        let uri = songs[0].uri.clone();
        assert_eq!(quick(&uri).map(same_file), Some(same_file(first.clone())));
        // Copied one folder up under its own name, and the first deleted.
        std::fs::copy(&first, dir.join("Quick Artist - Quick Song.mp3")).unwrap();
        std::fs::remove_file(&first).unwrap();
        assert_eq!(quick(&uri), None);
        assert_eq!(entry(&uri).map(|e| PathBuf::from(e.path)), Some(first), "and nothing about it is changed");
        change(|all| all.remove(&uri));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder for a test of links, emptied; and a file of its own in it, no two alike.
    #[cfg(unix)]
    fn linked(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nb-local-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn song(file: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, format!("not really music {} {}", file.display(), std::process::id()).repeat(40)).unwrap();
    }

    /// `work` on a thread of its own, given up on after a minute: a walk that went round
    /// a circle of links for ever fails its test, where it would hang the run.
    #[cfg(unix)]
    fn in_time<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || drop(tx.send(work())));
        rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|_| panic!("{what} never ended (or panicked): a circle of links followed?"))
    }

    /// A folder dropped with links in it that lead round in a circle (to itself, to the
    /// folder above, two to each other): none is followed, so each file is come by
    /// once, by its own path, however deep the walk may go; and its songs come in once.
    #[cfg(unix)]
    #[test]
    fn a_dropped_folders_links_round_in_a_circle_are_never_followed() {
        use std::os::unix::fs::symlink;
        let dir = linked("link-loop");
        let (one, two) = (dir.join("Album/Loop Artist - Loop One.mp3"), dir.join("Album/Disc/Loop Artist - Loop Two.mp3"));
        song(&one);
        song(&two);
        symlink(&dir, dir.join("Album/Disc/up")).unwrap();
        symlink("..", dir.join("Album/Disc/parent")).unwrap();
        symlink(dir.join("Album"), dir.join("Album/again")).unwrap();
        symlink("self", dir.join("self")).unwrap();
        symlink(dir.join("b"), dir.join("a")).unwrap();
        symlink(dir.join("a"), dir.join("b")).unwrap();
        let root = dir.clone();
        let (mut seen, songs) = in_time("the walk", move || {
            // (Far deeper than any walk of noobify's goes: followed, a circle would
            // hand the same files back at every level of it.)
            let mut seen = Vec::new();
            assert!(walk(&root, 64, &mut |f| {
                seen.push(f.to_owned());
                seen.len() < 10_000
            }));
            (seen, import(std::slice::from_ref(&root)))
        });
        seen.sort();
        assert_eq!(seen, [two.clone(), one.clone()]);
        let mut names: Vec<&str> = songs.iter().map(|t| t.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Loop One", "Loop Two"]);
        for t in &songs {
            let kept = PathBuf::from(entry(&t.uri).unwrap().path);
            assert!(kept == one || kept == two, "{} is kept by a path through a link", kept.display());
        }
        change(|all| songs.iter().for_each(|t| drop(all.remove(&t.uri))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder dropped brings in its own files only: a link in it to a folder
    /// elsewhere (by its whole path, or by `..`), to a single file elsewhere, or to one
    /// of its own files a second time brings nothing, and what the links point at is
    /// left as it was.
    #[cfg(unix)]
    #[test]
    fn a_link_out_of_a_dropped_folder_brings_nothing_in() {
        use std::os::unix::fs::symlink;
        let dir = linked("link-out");
        let (root, outside) = (dir.join("Dropped"), dir.join("Elsewhere"));
        let mine = root.join("Album/Out Artist - Mine.mp3");
        let (secret, more) = (outside.join("Out Artist - Not Mine.mp3"), outside.join("deep/Out Artist - Nor This.mp3"));
        for f in [&mine, &secret, &more] {
            song(f);
        }
        symlink(&outside, root.join("linked")).unwrap();
        symlink("../Elsewhere", root.join("relative")).unwrap();
        symlink("../../Elsewhere/deep", root.join("Album/deeper")).unwrap();
        symlink(&secret, root.join("Out Artist - Linked.mp3")).unwrap();
        symlink("Album/Out Artist - Mine.mp3", root.join("Out Artist - Mine Again.mp3")).unwrap();
        // (The links are there, and lead where they say.)
        assert!(root.join("linked/deep/Out Artist - Nor This.mp3").is_file() && root.join("Out Artist - Linked.mp3").is_file());
        let dropped = root.clone();
        let songs = in_time("the drop", move || import(std::slice::from_ref(&dropped)));
        assert_eq!(songs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Mine"]);
        assert_eq!(entry(&songs[0].uri).map(|e| PathBuf::from(e.path)), Some(mine.clone()));
        // Nothing of elsewhere is known for having been linked to.
        for f in [&secret, &more] {
            let (uri, _) = id_of(f).unwrap();
            assert!(entry(&uri).is_none(), "{} came in through a link", f.display());
            assert!(f.is_file());
        }
        change(|all| all.remove(&songs[0].uri));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file gone from where it was is looked for in the folders near it, never through
    /// a link out of them: one moved elsewhere, with a link to there left in its old
    /// folder, is not found by the search, and nothing about it is changed. (Linux:
    /// Windows and macOS find a moved file by its id first, wherever it went.)
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_moved_file_is_never_looked_for_through_a_link() {
        use std::os::unix::fs::symlink;
        let dir = linked("link-search");
        let (was, now) = (dir.join("Music/Album/Search Artist - Moved.mp3"), dir.join("Elsewhere/kept/Search Artist - Moved.mp3"));
        song(&was);
        let songs = import(std::slice::from_ref(&was));
        assert_eq!(songs.len(), 1);
        let uri = songs[0].uri.clone();
        std::fs::create_dir_all(now.parent().unwrap()).unwrap();
        std::fs::rename(&was, &now).unwrap();
        symlink(dir.join("Elsewhere"), dir.join("Music/Album/shortcut")).unwrap();
        symlink(&dir, dir.join("Music/round")).unwrap();
        assert!(dir.join("Music/Album/shortcut/kept/Search Artist - Moved.mp3").is_file());
        let asked = uri.clone();
        assert_eq!(in_time("the search", move || path(&asked)), None, "found through a link out of the folders searched");
        assert_eq!(entry(&uri).map(|e| PathBuf::from(e.path)), Some(was.clone()), "and nothing about it is changed");
        // Moved back beside where it was, it is found as ever.
        let near = dir.join("Music/Search Artist - Moved.mp3");
        std::fs::rename(&now, &near).unwrap();
        let asked = uri.clone();
        assert_eq!(in_time("the search", move || path(&asked)), Some(near));
        change(|all| all.remove(&uri));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Moved where no search looks: found by the id Windows keeps for it; and the rest
    /// of its folder, moved along with it, found in the new folder by that.
    /// (Windows and macOS find a file by its id, see `by_file_id`.)
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn moved_files_are_found_by_their_id_and_their_folder_follows() {
        let dir = std::env::temp_dir().join(format!("nb-local-id-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("album")).unwrap();
        let (one, two) = (dir.join("album/one.mp3"), dir.join("album/two.mp3"));
        std::fs::write(&one, format!("not really music {}", std::process::id()).repeat(50)).unwrap();
        std::fs::write(&two, format!("not really music either {}", std::process::id()).repeat(50)).unwrap();
        let songs = import(&[one.clone(), two.clone()]);
        assert_eq!(songs.len(), 2);
        let e = entry(&songs[0].uri).unwrap();
        assert!(e.volume != 0 && e.file_id.len() == 32, "no id kept for the file");
        // The whole folder moved deep and renamed, where no folder search reaches.
        let far = dir.join("x").join("y").join("z").join("w").join("v").join("elsewhere");
        std::fs::create_dir_all(far.parent().unwrap()).unwrap();
        std::fs::rename(dir.join("album"), &far).unwrap();
        assert_eq!(find(&songs[0].uri, false).map(same_file), Some(same_file(far.join("one.mp3"))));
        // Its neighbour was followed there without being asked for.
        assert_eq!(same_file(entry(&songs[1].uri).unwrap().path.into()), same_file(far.join("two.mp3")));
        // In the Recycle Bin, or gone: not found.
        std::fs::remove_file(far.join("one.mp3")).unwrap();
        assert_eq!(find(&songs[0].uri, false), None);
        change(|all| songs.iter().for_each(|s| drop(all.remove(&s.uri))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
