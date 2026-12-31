//! Keeps the song bank (see `youtube::ensure`) worth having: the songs you keep and
//! come back to stay, the ones that were only fetched ahead and never played go by
//! themselves, and when it is full the least wanted make room.
//!
//! Nothing new is recorded for this: the listening history and the play log say what
//! was played, how often and when; saved and liked songs say what is kept for good; the folder says how big each
//! song is and when it came. `plan` decides from those alone, so it can be tested, and
//! looked at against a real bank without touching it.

use crate::config;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const DAY: u64 = 86_400;
/// Fetched ahead (the next songs in a queue, the first of a page) and not played
/// within this long: it was a guess that did not come true.
const UNPLAYED_DAYS: u64 = 2;
/// Played, but not again for this long, and not one of your own: let go.
const FORGOTTEN_DAYS: u64 = 90;
/// Played this often within `FAVOURITE_DAYS`: kept like a saved song.
const FAVOURITE_PLAYS: u32 = 3;
const FAVOURITE_DAYS: u64 = 180;
/// Played within this long: kept, whatever else.
const RECENT_DAYS: u64 = 7;
/// Making room goes this far under the limit, so it is not done again with each
/// song that comes in.
const ROOM: f64 = 0.9;
/// The files that belong to one song besides its audio (its loudness, matched
/// upload, the search it was matched by, its map and chapters, and a mark that it is
/// to be matched afresh). A version picked by hand (".pick") is the listener's choice
/// and stays, as does the note on why a song couldn't be downloaded (".fail"), which
/// has no audio beside it by its nature.
const BESIDES: [&str; 14] = ["ok", "loud", "id", "q", "info", "chapters", "map", "video", "stale", "temp", "swap", "swapid", "swapok", "take"];

/// One song in the bank, as `plan` sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub key: String,
    pub bytes: u64,
    /// When it came into the bank (unix seconds).
    pub got: u64,
    /// When it was last played, if ever.
    pub last: Option<u64>,
    /// How often it was played within `FAVOURITE_DAYS`.
    pub plays: u32,
    /// Saved or liked.
    pub saved: bool,
    /// SoundCloud's audio standing in while YouTube limits noobify (a ".temp" beside
    /// it): it counts against the bank's size and is the first to go when it is full,
    /// even a saved song's, and is never kept for good (YouTube's comes once it's back).
    pub stand_in: bool,
}

/// Why a song is always kept, if it is.
fn kept(s: &Song, now: u64) -> bool {
    !s.stand_in && (s.saved || s.plays >= FAVOURITE_PLAYS || s.last.is_some_and(|at| at + RECENT_DAYS * DAY > now))
}

/// What to remove from the bank (keys), and what it then holds. `only_saved`: when it
/// is full, everything but saved songs goes, instead of only enough to make room.
pub fn plan(songs: &[Song], limit: u64, only_saved: bool, now: u64) -> (Vec<String>, u64) {
    let mut out = Vec::new();
    let mut left: Vec<&Song> = Vec::new();
    for s in songs {
        let stale = match s.last {
            None => s.got + UNPLAYED_DAYS * DAY < now,
            Some(at) => at + FORGOTTEN_DAYS * DAY < now,
        };
        // (A stand-in goes when YouTube is back, not by age: see `youtube::tidy_stand_ins`.)
        if stale && !kept(s, now) && !s.stand_in {
            out.push(s.key.clone());
        } else {
            left.push(s);
        }
    }
    let mut total: u64 = left.iter().map(|s| s.bytes).sum();
    if total > limit {
        if only_saved {
            for s in left.iter().filter(|s| !s.saved || s.stand_in) {
                out.push(s.key.clone());
                total -= s.bytes;
            }
        } else {
            // Least wanted first: long unplayed, played less, and the largest (a two
            // hour mix weighs as much as forty songs) a little sooner.
            let worth = |s: &Song| {
                if s.stand_in {
                    return i64::MIN;
                }
                let used = s.last.unwrap_or(0).max(s.got) as i64;
                used + s.plays.min(10) as i64 * 7 * DAY as i64 - if s.bytes > 80_000_000 { 14 * DAY as i64 } else { 0 }
            };
            let mut spare: Vec<&&Song> = left.iter().filter(|s| !kept(s, now)).collect();
            spare.sort_by_key(|s| worth(s));
            let goal = (limit as f64 * ROOM) as u64;
            for s in spare {
                if total <= goal {
                    break;
                }
                out.push(s.key.clone());
                total -= s.bytes;
            }
        }
    }
    (out, total)
}

/// What the bank holds, for Settings: songs, bytes, and how many of those are kept
/// for good (saved, liked and played often) and their bytes.
#[derive(Clone, Copy, Default)]
pub struct Held {
    pub songs: usize,
    pub bytes: u64,
    pub kept: usize,
    pub kept_bytes: u64,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);
static AGAIN: AtomicBool = AtomicBool::new(false);

/// What the bank holds, as of its last look (it looks again after every song it gets).
pub fn held() -> Held {
    HELD.lock().unwrap().unwrap_or_default()
}

/// A song came into the bank: counted at once, and the bank tidied soon.
pub fn added(bytes: u64) {
    if let Some(h) = HELD.lock().unwrap().as_mut() {
        h.songs += 1;
        h.bytes += bytes;
    }
    AGAIN.store(true, Ordering::Relaxed);
}

/// Something that changes what the bank should hold (its limit, say): tidied soon.
pub fn again() {
    AGAIN.store(true, Ordering::Relaxed);
}

/// What the bank may hold: the size set, unless the drive it is on is running out of
/// room, when it gives way to keep a few GB free for everything else (it never goes
/// below 1 GB). `holds`: what it holds now. True when the drive set the limit.
pub fn limit_for(gb: u32, holds: u64) -> (u64, bool) {
    limit_in(gb, holds, &crate::youtube::bank_dir())
}

/// `limit_for`, for a bank in `dir`.
fn limit_in(gb: u32, holds: u64, dir: &std::path::Path) -> (u64, bool) {
    const GB: u64 = 1_000_000_000;
    let set = gb.max(1) as u64 * GB;
    match free_space(dir) {
        Some(free) => {
            let room = (holds + free).saturating_sub(reserve_in(dir)).max(GB);
            if room < set { (room, true) } else { (set, false) }
        }
        None => (set, false),
    }
}

/// The nearest folder of `dir` that is there (itself, or one it would be made in), to
/// ask the system about its drive: nothing is made to ask, so a drive unplugged stays so.
#[cfg(any(windows, unix))]
fn there(dir: &std::path::Path) -> Option<&std::path::Path> {
    dir.ancestors().find(|d| d.is_dir())
}

/// The space left for this program on the drive `dir` is on.
#[cfg(windows)]
fn free_space(dir: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let dir = there(dir)?;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

/// The space left for this program on the drive `dir` is on (macOS, Linux): the blocks
/// free to someone who is not root, as `df` counts them.
#[cfg(unix)]
fn free_space(dir: &std::path::Path) -> Option<u64> {
    let fs = statvfs(dir)?;
    Some((fs.f_bavail as u64).saturating_mul(fs.f_frsize as u64))
}

/// What the file system `dir` is on says of itself (macOS, Linux).
#[cfg(unix)]
fn statvfs(dir: &std::path::Path) -> Option<libc::statvfs> {
    use std::os::unix::ffi::OsStrExt;
    let dir = std::ffi::CString::new(there(dir)?.as_os_str().as_bytes()).ok()?;
    let mut fs = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path is NUL-terminated and outlives the call, and `fs` is written whole
    // by a call that returns 0; it is read only then.
    (unsafe { libc::statvfs(dir.as_ptr(), fs.as_mut_ptr()) } == 0).then(|| unsafe { fs.assume_init() })
}

/// The size of the drive `dir` is on.
#[cfg(windows)]
fn drive_size(dir: &std::path::Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let dir = there(dir)?;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut total = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), std::ptr::null_mut(), &mut total, std::ptr::null_mut()) };
    (ok != 0 && total > 0).then_some(total)
}

#[cfg(unix)]
fn drive_size(dir: &std::path::Path) -> Option<u64> {
    let fs = statvfs(dir)?;
    let total = (fs.f_blocks as u64).saturating_mul(fs.f_frsize as u64);
    (total > 0).then_some(total)
}

/// Starts the keeper: it tidies now, after songs come in (once things are quiet for a
/// little), and every half hour.
pub fn start() {
    crate::pool::spawn(|| {
        let mut last = Instant::now();
        crate::jobs::wait_turn(crate::jobs::Pri::Idle);
        if let Some(why) = crate::bank_place::trouble() {
            crate::trace(&format!("song bank: not written to while its drive is away ({why})"));
        }
        // (Songs a move left behind, in use as it went: see `bank_place::follow`.)
        crate::bank_place::follow();
        tidy();
        loop {
            std::thread::sleep(Duration::from_secs(20));
            if AGAIN.swap(false, Ordering::Relaxed) || last.elapsed() > Duration::from_secs(1800) {
                crate::jobs::wait_turn(crate::jobs::Pri::Idle);
                tidy();
                last = Instant::now();
            }
        }
    });
}

/// The bank as it is now, for `plan`.
pub fn songs() -> Vec<Song> {
    let now = crate::now_secs();
    let mut plays: HashMap<String, (u64, u32)> = HashMap::new();
    for p in crate::stats::load() {
        let Some(key) = key_for(&p.uri) else { continue };
        let e = plays.entry(key).or_default();
        e.0 = e.0.max(p.at);
        if p.at + FAVOURITE_DAYS * DAY > now {
            e.1 += 1;
        }
    }
    // The listening history goes back further than the log of listens, and has every
    // song started, also those not listened to long enough to count as a listen.
    let history = std::fs::read_to_string(config::dir().join("history.json")).ok();
    for (at, t) in history.and_then(|s| serde_json::from_str::<Vec<(u64, serde_json::Value)>>(&s).ok()).unwrap_or_default() {
        let Some(key) = t["uri"].as_str().and_then(key_for) else { continue };
        let e = plays.entry(key).or_default();
        e.0 = e.0.max(at);
    }
    let saved = saved_for_keeping(&config::load().kept_pages);
    let mut songs = Vec::new();
    for e in std::fs::read_dir(crate::youtube::bank_dir()).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "audio") || !path.with_extension("ok").exists() {
            continue;
        }
        let (Some(key), Ok(meta)) = (path.file_stem().and_then(|s| s.to_str()).map(str::to_owned), e.metadata()) else { continue };
        let got = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(now, |d| d.as_secs());
        let (last, plays) = plays.get(&key).map_or((None, 0), |(at, n)| (Some(*at), *n));
        let stand_in = path.with_extension("temp").exists();
        songs.push(Song { saved: saved_in(&saved, &key), key, bytes: meta.len(), got, last, plays, stand_in });
    }
    songs
}

/// The bank keys of the songs downloaded on purpose (see `saved_uris`).
pub fn saved_keys() -> HashSet<String> {
    saved_uris().iter().filter_map(|u| key_for(u)).collect()
}

/// The songs in the listener's library, by uri (see `saved_uris`): read from what is
/// kept here, nothing asked.
pub fn in_library() -> HashSet<String> {
    saved_uris().into_iter().collect()
}

/// The bank keys of the songs kept for good (see `saved_uris_of`, with the pages
/// downloaded on purpose `kept`), or None while one of those pages has no copy here
/// that can be read. Its songs are then unknown, so every song counts as saved and
/// nothing is let go for want of being saved, by the tidy or by "Clear all but saved",
/// until the page is kept again: a page's copy cleared or lost must never cost its
/// downloads. (Liked Songs counts only when it was downloaded: a listener who never
/// opened it has no copy.)
fn saved_for_keeping(kept: &[String]) -> Option<HashSet<String>> {
    let (uris, whole) = saved_uris_of(kept);
    whole.then(|| uris.iter().filter_map(|u| key_for(u)).collect())
}

/// Whether every song kept for good is known now (see `saved_for_keeping`): if not,
/// "Clear all but saved" would clear nothing, and must not say it did.
pub fn saved_known() -> bool {
    saved_uris_of(&config::load().kept_pages).1
}

/// Whether the song `key` counts as saved, by `saved_for_keeping`: all do while it is
/// unknown.
fn saved_in(saved: &Option<HashSet<String>>, key: &str) -> bool {
    saved.as_ref().is_none_or(|s| s.contains(key))
}

/// Saved songs, Spotify's liked ones as last seen on the Liked Songs page, and the
/// songs of every page downloaded on purpose (as last seen).
fn saved_uris() -> Vec<String> {
    saved_uris_of(&config::load().kept_pages).0
}

/// `saved_uris`, with the pages downloaded on purpose `kept`; and whether the copy of
/// each of those was read, with its list of songs (a key never kept as a file, a Dig's,
/// has none to read). Liked Songs is read too, but needed only when it is among `kept`.
fn saved_uris_of(kept: &[String]) -> (Vec<String>, bool) {
    let mut uris: Vec<String> = crate::youtube::saved().into_iter().map(|t| t.uri).collect();
    let mut whole = true;
    for (key, needed) in pages_read(kept) {
        // (The same file the page was kept in: its name is made from the key (see
        // `snapshot_name`), so a key with a colon, like own: or deezer:, is still found.)
        let Some(file) = crate::snapshot_path(key) else { continue };
        let page = std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        // (A copy without its list of songs, `{}` or `null`, says nothing of them.)
        match page.as_ref().and_then(|p| p["tracks"].as_array()) {
            Some(tracks) => uris.extend(tracks.iter().filter_map(|t| t["uri"].as_str().map(str::to_owned))),
            None if needed => whole = false,
            None => {}
        }
    }
    (uris, whole)
}

/// The pages `saved_uris_of` reads, each once, and whether its copy is needed: every
/// page downloaded on purpose (`kept`) is, Liked Songs among them when it was
/// downloaded; Liked Songs otherwise is read if it is there.
fn pages_read(kept: &[String]) -> Vec<(&str, bool)> {
    let mut pages: Vec<(&str, bool)> = Vec::new();
    for key in kept.iter().map(String::as_str).chain(["liked"]) {
        if !pages.iter().any(|(k, _)| *k == key) {
            pages.push((key, kept.iter().any(|k| k == key)));
        }
    }
    pages
}

/// The pages whose copies `clear_pages` spares, of those downloaded on purpose `kept`:
/// all of them, Liked Songs among them when it was downloaded, and with `liked` Liked
/// Songs' copy also when it wasn't.
fn pages_spared(kept: Vec<String>, liked: bool) -> Vec<String> {
    let mut keep = kept;
    if liked && !keep.iter().any(|k| k == "liked") {
        keep.push("liked".to_owned());
    }
    keep
}

/// Empties the folder of pages kept to be shown at once, but for the copies saved songs
/// are read from (see `saved_uris`): each page's downloaded on purpose, and with
/// `liked` Liked Songs' also when it wasn't downloaded (see `pages_spared`). Without
/// them those songs would read as unsaved, and clearing the bank or its tidy would
/// delete their downloads.
pub fn clear_pages(liked: bool) {
    clear_pages_in(&config::dir().join("pages"), &pages_spared(config::load().kept_pages, liked));
}

/// `clear_pages` in the folder `dir`, sparing the copies of the pages `keep`.
fn clear_pages_in(dir: &std::path::Path, keep: &[String]) {
    // (Asking for each page's file also brings one kept under its old name to its new
    // one, so the old name goes with the rest; unless that didn't happen, and the old
    // file is the only copy, which then stays.)
    let mut spare: HashSet<std::ffi::OsString> = HashSet::new();
    for k in keep {
        let Some(name) = crate::snapshot_path(k).and_then(|f| f.file_name().map(|n| n.to_owned())) else { continue };
        if !dir.join(&name).exists() {
            spare.insert(format!("{}.json", crate::old_snapshot_name(k)).into());
        }
        spare.insert(name);
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if spare.contains(&e.file_name()) {
            continue;
        }
        let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
    }
}

/// Space a downloaded song takes, from its length: YouTube's audio comes at about
/// 140 kbit/s (a real bank of 660 songs averaged 4.2 MB each), close to Spotify's
/// "High" quality. A song of unknown length counts as that average.
pub fn song_bytes(duration_ms: u32) -> u64 {
    if duration_ms == 0 { 4_200_000 } else { duration_ms as u64 * 18 }
}

/// Space left on the bank's drive, if Windows says.
pub fn free() -> Option<u64> {
    free_in(&crate::youtube::bank_dir())
}

/// Space left on `dir`'s drive, if Windows says (none for a drive not connected).
pub fn free_in(dir: &std::path::Path) -> Option<u64> {
    free_space(dir)
}

/// What downloads leave free on the bank's drive for everything else: 5% of the
/// drive, at least 5 GB and at most 20 (Windows itself starts warning about a drive
/// at around a tenth left, and updates need several GB). A 256 GB drive keeps 12.8.
pub fn reserve() -> u64 {
    reserve_in(&crate::youtube::bank_dir())
}

fn reserve_in(dir: &std::path::Path) -> u64 {
    const GB: u64 = 1_000_000_000;
    drive_size(dir).map_or(5 * GB, |size| (size / 20).clamp(5 * GB, 20 * GB))
}

/// Whether a download stopped because the drive reached `reserve`, until shown.
pub static STOPPED: AtomicBool = AtomicBool::new(false);

/// The name a song's audio is kept under in the bank, from its uri alone (the play
/// log, the history and the pages kept on this PC give nothing else to go by).
pub(crate) fn key_for(uri: &str) -> Option<String> {
    crate::youtube::bank_key(uri)
}

/// Looks the bank over and lets go of what `plan` says, a download cut short, and the
/// leftovers of songs no longer there.
pub fn tidy() {
    // (Never while it moves, nor while the drive it was put on isn't connected: there
    // is nothing there to look at, and nothing must go for want of being seen.)
    if crate::bank_place::moving() || !crate::bank_place::ready() {
        return;
    }
    crate::bank_place::follow();
    // (Stand-ins left from a time YouTube limited noobify, once it no longer does.)
    crate::youtube::tidy_stand_ins();
    let cfg = config::load();
    let now = crate::now_secs();
    let songs = songs();
    let limit = limit_for(cfg.bank_gb, songs.iter().map(|s| s.bytes).sum()).0;
    let (out, _) = plan(&songs, limit, cfg.bank_full == 1, now);
    let busy = crate::youtube::busy();
    let mut gone = HashSet::new();
    for key in out.iter().filter(|k| !busy.contains(k)) {
        if remove(key) {
            gone.insert(key.clone());
        }
    }
    for path in leftovers(&crate::youtube::bank_dir(), &busy) {
        // (Looked at again as it goes: a download may have begun since `busy`.)
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        crate::youtube::unless_busy(&stem, || std::fs::remove_file(&path).is_ok());
    }
    let left: Vec<&Song> = songs.iter().filter(|s| !gone.contains(&s.key)).collect();
    let held = Held {
        songs: left.len(),
        bytes: left.iter().map(|s| s.bytes).sum(),
        kept: left.iter().filter(|s| kept(s, now)).count(),
        kept_bytes: left.iter().filter(|s| kept(s, now)).map(|s| s.bytes).sum(),
    };
    *HELD.lock().unwrap() = Some(held);
    if !gone.is_empty() {
        crate::trace(&format!("song bank: let go of {} songs", gone.len()));
    }
}

/// The leftovers in the bank `dir`: a download that never finished, and a song's
/// notes without its audio. Never a song coming in or played (`busy`), nor whole audio:
/// a song with another version coming in beside it (see `youtube::use_version`) keeps
/// its own, marked whole, until the new one takes its place.
fn leftovers(dir: &std::path::Path, busy: &[String]) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if busy.iter().any(|b| b == stem) {
            continue;
        }
        let ext = path.extension().and_then(|x| x.to_str()).unwrap_or_default();
        let unfinished = ext == "audio" && !path.with_extension("ok").exists();
        let orphan = BESIDES.contains(&ext) && !path.with_extension("audio").exists();
        if unfinished || orphan {
            out.push(path);
        }
    }
    out
}

/// Removes one song from the bank. The audio goes first: while it is being played it
/// cannot be, and then its notes stay with it.
/// Never one being fetched or played from the bank at this moment (not only when the
/// caller looked).
fn remove(key: &str) -> bool {
    let base = crate::youtube::bank_dir().join(key);
    let gone = crate::youtube::unless_busy(key, || {
        if std::fs::remove_file(base.with_extension("audio")).is_err() {
            return false;
        }
        for ext in BESIDES {
            let _ = std::fs::remove_file(base.with_extension(ext));
        }
        true
    });
    if gone {
        crate::youtube::forget_banked(key);
    }
    gone
}

/// Empties the bank of everything but saved and liked songs (and anything playing or
/// arriving right now).
pub fn clear_unsaved() {
    // (Not while it moves, nor while its drive isn't connected: see `tidy`.)
    if crate::bank_place::moving() || !crate::bank_place::ready() {
        return;
    }
    let busy = crate::youtube::busy();
    for s in songs().iter().filter(|s| !s.saved && !busy.contains(&s.key)) {
        remove(&s.key);
    }
    AGAIN.store(true, Ordering::Relaxed);
    tidy();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The drive's free space and size are told on every system (macOS and Linux from
    /// statvfs), so the bank keeps within the drive there too.
    #[test]
    fn the_drive_says_its_free_space_and_size() {
        let dir = crate::store::test_run();
        std::fs::create_dir_all(&dir).unwrap();
        let (free, size) = (free_space(&dir).expect("free space"), drive_size(&dir).expect("drive size"));
        assert!(free <= size && size > 0, "{free} of {size}");
        // A folder not made yet is asked about by the nearest one that is.
        assert_eq!(drive_size(&dir.join("not-made").join("yet")), Some(size));
        let reserve = reserve_in(&dir);
        assert!((5_000_000_000..=20_000_000_000).contains(&reserve));
    }

    #[test]
    fn clearing_waits_while_it_moves_or_its_drive_is_away() {
        let dir = crate::youtube::bank_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("sp-clear-guard-test");
        std::fs::write(base.with_extension("audio"), b"song").unwrap();
        std::fs::write(base.with_extension("ok"), b"").unwrap();
        for (moving, unplugged) in [(true, false), (false, true)] {
            crate::bank_place::pretend(moving, unplugged);
            clear_unsaved();
            crate::bank_place::pretend(false, false);
            assert!(base.with_extension("audio").exists() && base.with_extension("ok").exists(), "moving {moving}, unplugged {unplugged}");
        }
        let _ = std::fs::remove_file(base.with_extension("audio"));
        let _ = std::fs::remove_file(base.with_extension("ok"));
    }

    #[test]
    fn the_room_is_measured_where_the_bank_is() {
        const GB: u64 = 1_000_000_000;
        let here = crate::store::test_run().join("room").join("songbank");
        // (A folder not made yet is measured on the drive it would be made on, and
        // asking makes nothing.)
        #[cfg(windows)]
        {
            assert!(free_in(&here).is_some());
            assert!(!here.exists());
            assert!(free().is_some(), "the bank's own drive");
            let gone = std::path::Path::new(r"Q:\noobify-test-unplugged\songbank");
            if !std::path::Path::new(r"Q:\").exists() {
                assert_eq!(free_in(gone), None, "an unplugged drive has no room to give");
                assert_eq!(limit_in(10, 0, gone), (10 * GB, false));
                assert!(!gone.exists());
            }
            let (limit, by_drive) = limit_in(10_000, 0, &here);
            assert!(by_drive && limit < 10_000 * GB, "a 10 TB limit gives way to the drive's own room");
        }
        let _ = (&here, GB);
    }

    /// Every page downloaded on purpose keeps its songs, whatever its key looks like:
    /// the bank must read each page from the file it was kept in.
    #[test]
    fn songs_of_every_kept_page_count_as_saved() {
        let keys = ["liked", "playlist-37i9dQZF1DXcBWIGoYBM5M", "playlist-own:mix1", "playlist-deezer:908622995", "album-deezer:302127", "album-discogs:r249504", "playlist-soundcloud:12345", "playlist-PL_aBc-12_x", "artist-0OdUWJ0sBjDrqHygGUXeCF", "channel-0123456789abcdef"];
        let mut want = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            let uri = format!("youtube:kept{i:02}aaaaa");
            let file = crate::snapshot_path(key).unwrap();
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, serde_json::json!({ "tracks": [{ "uri": uri }] }).to_string()).unwrap();
            want.push(uri);
        }
        let before = config::load().kept_pages;
        config::update(|c| c.kept_pages = keys.iter().map(|k| k.to_string()).collect());
        let uris = saved_uris();
        config::update(|c| c.kept_pages = before);
        for (key, uri) in keys.iter().zip(&want) {
            assert!(uris.contains(uri), "{key}: its songs would be let go");
        }
    }

    /// A page downloaded on purpose whose copy is gone (cleared, or never read) or
    /// can't be read: its songs are unknown, so neither the tidy nor "Clear all but
    /// saved" lets any song go for want of being saved.
    #[test]
    fn a_kept_page_without_its_copy_lets_nothing_go() {
        let broken = "playlist-bank-test-broken";
        let file = crate::snapshot_path(broken).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ not json").unwrap();
        for kept in [vec!["playlist-bank-test-never-kept".to_owned()], vec![broken.to_owned()]] {
            let saved = saved_for_keeping(&kept);
            assert!(saved.is_none(), "{kept:?}: a page with no readable copy reads as whole");
            let songs: Vec<Song> = ["old-guess", "old-played"].iter().map(|k| Song { saved: saved_in(&saved, k), ..song(k, 40, 400, Some(300), 0, false) }).collect();
            // The tidy, roomy or full, with or without only saved songs kept.
            for (limit, only_saved) in [(10_000 * MB, false), (MB, false), (MB, true)] {
                assert!(plan(&songs, limit, only_saved, NOW).0.is_empty(), "{kept:?} {limit} {only_saved}");
            }
            // "Clear all but saved" takes the songs not saved.
            assert!(songs.iter().all(|s| s.saved), "{kept:?}");
        }
        let _ = std::fs::remove_file(&file);
        // With every kept page read, an unsaved old song goes as before.
        let saved = saved_for_keeping(&[]);
        assert!(saved.is_some());
        let songs = [Song { saved: saved_in(&saved, "old-played"), ..song("old-played", 40, 400, Some(300), 0, false) }];
        assert_eq!(plan(&songs, 10_000 * MB, false, NOW).0, ["old-played"]);
    }

    /// A downloaded page's copy that reads as JSON but has no list of songs (`{}`,
    /// `null`, `[]`, no tracks) says nothing of them: nothing is let go.
    #[test]
    fn a_kept_page_whose_copy_has_no_songs_lets_nothing_go() {
        let key = "playlist-bank-test-no-tracks";
        let file = crate::snapshot_path(key).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for copy in ["{}", "null", "[]", r#"{"tracks":null}"#, r#"{"tracks":{}}"#] {
            std::fs::write(&file, copy).unwrap();
            assert!(saved_for_keeping(&[key.to_owned()]).is_none(), "{copy}: read as whole");
        }
        // An empty list is a list: whole.
        std::fs::write(&file, r#"{"tracks":[]}"#).unwrap();
        assert!(saved_for_keeping(&[key.to_owned()]).is_some());
        let _ = std::fs::remove_file(&file);
    }

    /// Liked Songs downloaded is needed like any page downloaded (its copy missing, the
    /// bank lets nothing go); not downloaded, it is read if there. Each page is read once.
    #[test]
    fn liked_songs_downloaded_is_needed_and_each_page_is_read_once() {
        let kept = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        assert_eq!(pages_read(&kept(&["playlist-a"])), [("playlist-a", true), ("liked", false)]);
        assert_eq!(pages_read(&kept(&["liked", "playlist-a"])), [("liked", true), ("playlist-a", true)]);
        assert_eq!(pages_read(&kept(&["playlist-a", "liked", "playlist-a", "liked"])), [("playlist-a", true), ("liked", true)]);
        assert_eq!(pages_read(&[]), [("liked", false)]);
    }

    /// Signing out keeps every downloaded page's copy, Liked Songs' too when it was
    /// downloaded; Liked Songs not downloaded goes, as the account's. Clearing covers
    /// keeps Liked Songs' either way.
    #[test]
    fn sign_out_keeps_downloaded_pages_liked_songs_only_when_downloaded() {
        let dir = crate::store::test_run().join("sign-out-pages");
        let name = |k: &str| crate::snapshot_path(k).unwrap().file_name().unwrap().to_string_lossy().into_owned();
        for (kept, liked, liked_stays) in [(vec!["playlist-own:mix1".to_owned(), "liked".to_owned()], false, true), (vec!["playlist-own:mix1".to_owned()], false, false), (vec!["playlist-own:mix1".to_owned()], true, true)] {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for file in [name("liked"), name("playlist-own:mix1"), name("home")] {
                std::fs::write(dir.join(file), "{}").unwrap();
            }
            clear_pages_in(&dir, &pages_spared(kept.clone(), liked));
            assert_eq!(dir.join(name("liked")).exists(), liked_stays, "{kept:?} {liked}");
            assert!(dir.join(name("playlist-own:mix1")).exists(), "{kept:?} {liked}");
            assert!(!dir.join(name("home")).exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A downloaded page whose copy is still under its old name only (its copy to the
    /// new name failed, or never happened in this folder): clearing keeps the old file,
    /// its only copy. With the new one there, the old goes.
    #[test]
    fn clearing_keeps_an_old_name_copy_that_is_the_only_one() {
        let dir = crate::store::test_run().join("clear-old-names");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let keep = ["playlist-Mig_Test:1".to_owned()];
        let (new, old) = (crate::snapshot_path(&keep[0]).unwrap().file_name().unwrap().to_owned(), "playlist-MigTest1.json");
        std::fs::write(dir.join(old), "{}").unwrap();
        clear_pages_in(&dir, &keep);
        assert!(dir.join(old).exists(), "the only copy was deleted");
        std::fs::write(dir.join(&new), "{}").unwrap();
        clear_pages_in(&dir, &keep);
        assert!(dir.join(&new).exists() && !dir.join(old).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Clearing covers and lyrics keeps the copies saved songs are read from (each
    /// downloaded page's and Liked Songs'), whatever their keys look like, and clears
    /// every other page.
    #[test]
    fn clearing_pages_keeps_the_kept_and_liked_copies() {
        let dir = crate::store::test_run().join("clear-pages");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        let keep: Vec<String> = ["liked", "playlist-PL_aBc-12_x", "playlist-own:mix1", "album-deezer:302127", "channel-0123456789abcdef"].iter().map(|k| k.to_string()).collect();
        let name = |k: &str| crate::snapshot_path(k).unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let mut want: Vec<String> = keep.iter().map(|k| name(k)).collect();
        for file in want.iter().chain(&[name("home"), "playlist-PLaBc-12x.json".into(), "dig-next.json".into(), "library.json".into(), "sc-0123456789abcdef.json".into()]) {
            std::fs::write(dir.join(file), "{}").unwrap();
        }
        std::fs::write(dir.join("folder").join("x.json"), "{}").unwrap();
        clear_pages_in(&dir, &keep);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        want.sort();
        assert_eq!(left, want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each page key has its own file, also on Windows, where a file's name is the same
    /// in any case: keys once differing only in `_` or `:` shared one, and a downloaded
    /// page could read another's songs as its own.
    #[test]
    fn distinct_page_keys_get_distinct_files() {
        let keys = ["playlist-PL_ab", "playlist-PLa_b", "playlist-PLab", "playlist-PLAB", "playlist-plab", "playlist-own:ab", "playlist-ownab", "playlist-own_3aab", "album-deezer:302127", "album-deezer302127", "liked", "home", "playlist-37i9dQZF1DXcBWIGoYBM5M"];
        let names: Vec<String> = keys.iter().map(|k| crate::snapshot_path(k).unwrap().file_name().unwrap().to_string_lossy().to_lowercase()).collect();
        for (i, a) in names.iter().enumerate() {
            assert!(a.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.".contains(c)), "{a}");
            for (j, b) in names.iter().enumerate().skip(i + 1) {
                assert_ne!(a, b, "{} and {} share a file", keys[i], keys[j]);
            }
        }
        // Liked Songs and Home keep the names read elsewhere (`probe::bank_report`).
        assert_eq!(names[keys.iter().position(|k| *k == "liked").unwrap()], "liked.json");
        assert_eq!(names[keys.iter().position(|k| *k == "home").unwrap()], "home.json");
    }

    /// A page downloaded before file names were made distinct is still found under its
    /// old name (each key that shared that name finds it), so nobody's downloads read as
    /// unsaved after an update.
    #[test]
    fn a_page_kept_under_its_old_name_is_still_read() {
        let keys = ["playlist-BankTest_Old:42", "playlist-BankTestOld_:42"];
        let old = config::dir().join("pages").join("playlist-BankTestOld42.json");
        for k in keys {
            let _ = std::fs::remove_file(crate::snapshot_path(k).unwrap());
        }
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, serde_json::json!({ "tracks": [{ "uri": "youtube:oldnameaaaa" }] }).to_string()).unwrap();
        for k in keys {
            let (uris, whole) = saved_uris_of(&[k.to_owned()]);
            assert!(whole, "{k}: its old copy wasn't found");
            assert!(uris.iter().any(|u| u == "youtube:oldnameaaaa"), "{k}");
            assert_ne!(crate::snapshot_path(k).unwrap(), old, "{k}: still kept under the old name");
        }
        for k in keys {
            let _ = std::fs::remove_file(crate::snapshot_path(k).unwrap());
        }
        let _ = std::fs::remove_file(&old);
    }

    const NOW: u64 = 1_800_000_000;
    const MB: u64 = 1_000_000;

    fn song(key: &str, mb: u64, got_days: u64, last_days: Option<u64>, plays: u32, saved: bool) -> Song {
        Song { key: key.into(), bytes: mb * MB, got: NOW - got_days * DAY, last: last_days.map(|d| NOW - d * DAY), plays, saved, stand_in: false }
    }

    #[test]
    fn stand_ins_count_and_go_first_but_not_by_age() {
        let stand = |key: &str, saved: bool| Song { stand_in: true, ..song(key, 40, 400, None, 0, saved) };
        let songs = [song("yesterday", 40, 60, Some(1), 1, false), song("month-ago", 40, 60, Some(30), 1, false), stand("liked-stand-in", true), stand("stand-in", false)];
        // Old and unplayed, they still stay while YouTube limits noobify.
        assert!(plan(&songs, 1_000 * MB, false, NOW).0.is_empty());
        // Full: they go before any other, a liked song's too (its own comes once YouTube is back).
        let (out, total) = plan(&songs, 120 * MB, false, NOW);
        assert_eq!(out, ["liked-stand-in", "stand-in"]);
        assert_eq!(total, 80 * MB);
        let (out, _) = plan(&songs, 60 * MB, false, NOW);
        assert_eq!(out, ["liked-stand-in", "stand-in", "month-ago"]);
        // Full with only saved songs kept: a liked song's stand-in goes too.
        let (out, total) = plan(&songs, 150 * MB, true, NOW);
        assert_eq!(out, ["yesterday", "month-ago", "liked-stand-in", "stand-in"]);
        assert_eq!(total, 0);
    }

    #[test]
    fn songs_never_played_go_by_themselves() {
        let songs = [song("guess", 4, 3, None, 0, false), song("fresh-guess", 4, 1, None, 0, false), song("played", 4, 30, Some(20), 1, false)];
        let (out, _) = plan(&songs, 10_000 * MB, false, NOW);
        assert_eq!(out, ["guess"]);
    }

    #[test]
    fn saved_and_favourite_songs_always_stay() {
        let songs = [song("saved", 4, 400, None, 0, true), song("favourite", 4, 400, Some(200), 3, false), song("old", 4, 400, Some(200), 1, false)];
        // Even far over the limit.
        let (out, total) = plan(&songs, MB, false, NOW);
        assert_eq!(out, ["old"]);
        assert_eq!(total, 8 * MB);
    }

    #[test]
    fn a_full_bank_makes_room_from_the_least_wanted() {
        let songs = [
            song("last-week", 40, 60, Some(10), 1, false),
            song("yesterday", 40, 60, Some(1), 1, false),
            song("month-ago", 40, 60, Some(30), 1, false),
            song("mix", 200, 60, Some(12), 1, false),
            song("saved", 40, 60, None, 0, true),
        ];
        // 360 MB held, 300 allowed: down to 270. The song played a month ago goes, then
        // the mix (its size counts against it); yesterday's stays whatever happens.
        let (out, total) = plan(&songs, 300 * MB, false, NOW);
        assert_eq!(out, ["month-ago", "mix"]);
        assert_eq!(total, 120 * MB);
        let (out, _) = plan(&songs, 120 * MB, false, NOW);
        assert_eq!(out, ["month-ago", "mix", "last-week"]);
    }

    #[test]
    fn full_with_only_saved_keeps_only_saved() {
        let songs = [song("a", 40, 1, Some(1), 5, false), song("b", 40, 1, None, 0, false), song("saved", 40, 60, None, 0, true)];
        let (out, total) = plan(&songs, 100 * MB, true, NOW);
        assert_eq!(out, ["a", "b"]);
        assert_eq!(total, 40 * MB);
        // Not full: nothing goes.
        assert!(plan(&songs, 200 * MB, true, NOW).0.is_empty());
    }

    /// The keeper knows songs by their uris alone (the play log, the history, the kept
    /// pages): each must name the very file the song was downloaded to, or a liked or
    /// played song looks like a guess nobody played, and goes after two days. Spotify's
    /// songs once didn't (without its name a Spotify song had no source, so no key),
    /// and a downloaded Liked Songs went two days after it came in.
    #[test]
    fn a_uri_alone_names_the_songs_file() {
        let full = |uri: &str| crate::api::Track { uri: uri.into(), name: "Song".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        for uri in ["spotify:track:4P6B85nK5qQPYycpgNq7Jb", "deezer:27533911", "discogs:123456", "youtube:jzOVuUQxuWE", "youtube:MvS9VsSR-r4", "soundcloud:900516979", "spotify:local:Artist:Album:Song:200", "named:0123456789abcdef"] {
            let played = crate::youtube::source_for(&full(uri), true).map(|s| crate::youtube::key_of(&s));
            assert!(played.is_some(), "{uri}");
            assert_eq!(key_for(uri), played, "{uri}");
        }
        assert_eq!(key_for("spotify:track:4P6B85nK5qQPYycpgNq7Jb").as_deref(), Some("sp-4P6B85nK5qQPYycpgNq7Jb"));
        assert_eq!(key_for("named:0123456789abcdef").as_deref(), Some("nm-0123456789abcdef"));
        // (A file on this PC is never downloaded.)
        assert_eq!(key_for("local:00000000000000aa"), None);
    }

    /// A song the bank meant to let go of stays if its download began after the keeper
    /// looked: what is busy is asked again at the moment of deleting.
    #[test]
    fn a_download_begun_after_the_look_is_never_deleted() {
        let dir = crate::youtube::bank_dir();
        std::fs::create_dir_all(&dir).unwrap();
        for key in ["late-sc-12345", "late-sp-4P6B85nK5qQPYycpgNq7Jb"] {
            let base = dir.join(key);
            for ext in ["audio", "ok", "id"] {
                std::fs::write(base.with_extension(ext), "x").unwrap();
            }
            // Planned to go with nothing busy, and then its download begins.
            crate::youtube::fetching_for_test(key, true);
            assert!(!remove(key), "{key}");
            assert!(base.with_extension("audio").exists() && base.with_extension("ok").exists(), "{key}: its files were deleted mid-download");
            crate::youtube::fetching_for_test(key, false);
            assert!(remove(key), "{key}");
            assert!(!base.with_extension("audio").exists(), "{key}");
        }
    }

    /// The keeper never takes a song's only copy: not its audio while another version
    /// comes in beside it (nor what has come of that), nor a whole copy waiting to
    /// take its place; only a download that never finished, and notes left alone.
    #[test]
    fn the_keeper_never_takes_a_songs_only_copy() {
        let dir = crate::store::test_run().join("keeper-leftovers");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str| std::fs::write(dir.join(name), "x").unwrap();
        // Another version coming in beside a whole song (busy while it comes).
        for ext in ["audio", "ok", "id", "pick", "stale", "swap", "swapid"] {
            put(&format!("coming.{ext}"));
        }
        // Another version whole beside it, waiting for the song to start again.
        for ext in ["audio", "ok", "id", "pick", "stale", "swap", "swapid", "swapok"] {
            put(&format!("waiting.{ext}"));
        }
        // A download cut short, and notes of a song no longer here.
        put("cut.audio");
        put("gone.loud");
        put("gone.swap");
        let mut out: Vec<String> = leftovers(&dir, &["coming".to_owned()]).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        out.sort();
        assert_eq!(out, ["cut.audio", "gone.loud", "gone.swap"]);
        // Once that version has come, the song is still whole and nothing of it goes.
        let out = leftovers(&dir, &[]);
        assert!(out.iter().all(|p| !p.file_name().unwrap().to_string_lossy().starts_with("coming.")), "{out:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A liked Spotify song downloaded days ago and never played stays: it is saved.
    #[test]
    fn a_downloaded_liked_song_stays() {
        let liked: HashSet<String> = ["spotify:track:4P6B85nK5qQPYycpgNq7Jb"].iter().filter_map(|u| key_for(u)).collect();
        let songs = [Song { saved: liked.contains("sp-4P6B85nK5qQPYycpgNq7Jb"), ..song("sp-4P6B85nK5qQPYycpgNq7Jb", 4, 30, None, 0, false) }];
        assert!(plan(&songs, 10_000 * MB, false, NOW).0.is_empty());
    }
}
