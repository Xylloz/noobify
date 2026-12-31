//! Music folders: folders picked (on the first screen, in Settings, or dropped on the
//! window) whose music is kept in the library and in step with them. Each has a
//! playlist of its own, named after it (and renamed as the listener likes); its songs
//! are in "Local files" too, the playlist dropped songs with nowhere else to go have
//! always gone into, so everything from this PC is in one place.
//!
//! Each is gone through whole, however deep and however many files, off the window's
//! thread. What was found is remembered (`folders.json`: each file's size, when it was
//! last changed and its song), so going through them again reads only what is new or
//! changed: a start with nothing changed opens no file at all.
//! - A new file comes in (read as a dropped one is: see `local`).
//! - One renamed or moved within them is the same song (`local` knows it by content).
//! - One changed in place (its tags edited) is read again, and stays the same song.
//! - One gone leaves the lists, but only those a folder brought it to: songs put in
//!   by hand stay, and a folder never takes out what it didn't put in. A folder
//!   whose drive isn't there just now (a USB drive) keeps its songs.
//! - Taken out of a list by hand, a song isn't put back while its file stays; a
//!   folder's playlist deleted by hand isn't made again.
//!
//! Removing a folder forgets it: its songs leave its playlist and "Local files", and
//! its playlist goes too unless songs of the listener's own were put in it (then it
//! stays, as a playlist like any other). The files themselves are never touched:
//! nothing here writes to a music folder.
//!
//! Windows says when something changes in a folder (`FindFirstChangeNotification`, a
//! handle per folder, waited on by one small thread each); a burst of changes is
//! gone through once, two seconds after the last.

use crate::api::Track;
use crate::local::{self, Entry};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// A file found in a folder, as it was when last read.
#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Known {
    pub size: u64,
    /// When it was last changed, in ms since 1970.
    pub modified: u64,
    pub uri: String,
}

/// What the folders were found holding, kept between runs.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Seen {
    /// Each music file in them, by path.
    pub files: HashMap<String, Known>,
    /// The songs the folders put in the list (only these are ever taken out by them).
    pub brought: HashSet<String>,
    /// The list they were put in, to notice it was deleted (and made again).
    pub list: String,
    /// Each folder's own playlist, by the folder (see `key`).
    pub own: HashMap<String, OwnList>,
}

/// A folder's own playlist, and what the folder put in it.
#[derive(Clone, Default, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct OwnList {
    /// Its id; empty until it's made (when the folder first has a song).
    pub list: String,
    pub brought: HashSet<String>,
    /// Deleted by hand: not made again while the folder is kept.
    pub deleted: bool,
}

/// Whether two names that differ only in case are one folder here: on Windows and
/// macOS, whose disks don't mind case (as they come); not on Linux, where
/// /home/u/Music and /home/u/music are two folders.
const ONE_CASE: bool = cfg!(any(windows, target_os = "macos"));

/// How a folder is known in `Seen::own` (Windows and macOS paths don't mind case).
fn key(folder: &str) -> String {
    key_as(folder, ONE_CASE)
}

fn key_as(folder: &str, one_case: bool) -> String {
    let folder = folder.trim_end_matches(['\\', '/']);
    if one_case { folder.to_lowercase() } else { folder.to_owned() }
}

/// What a folder's own playlist is called when it's made: the folder's name, and the
/// nearest folder above it by another name beside it when another folder kept has
/// that name too ("Music (Backup)", not "Music (music)").
pub(crate) fn list_name(folder: &Path, all: &[PathBuf]) -> String {
    let name = |p: &Path| match p.file_name() {
        Some(n) => n.to_string_lossy().into_owned(),
        // A drive's root.
        None => format!("Drive {}", p.to_string_lossy().trim_end_matches(['\\', '/'])),
    };
    let own = name(folder);
    let twin = all.iter().any(|o| !same_folder(&o.to_string_lossy(), &folder.to_string_lossy()) && name(o).eq_ignore_ascii_case(&own));
    if !twin {
        return own;
    }
    match folder.ancestors().skip(1).map(name).find(|n| !n.eq_ignore_ascii_case(&own)) {
        Some(above) => format!("{own} ({above})"),
        None => own,
    }
}

/// Whether `id` is a list the folders fill ("Local files" or a folder's own).
pub fn fills(id: &str) -> bool {
    crate::library::catch_all_id().as_deref() == Some(id) || SEEN.read(|s| s.own.values().any(|o| o.list == id))
}

fn store() -> PathBuf {
    if cfg!(test) { std::env::temp_dir().join("nb-folders-test-home").join("folders.json") } else { crate::config::dir().join("folders.json") }
}

static SEEN: crate::store::Store<Seen> = crate::store::Store::new(store, "your music folders");

/// How the folders are coming along, for the screens that show it.
#[derive(Clone, Default)]
pub struct Status {
    /// Going through them now.
    pub busy: bool,
    /// Files read so far, of those to read, this time through.
    pub read: usize,
    pub to_read: usize,
    /// How many music files each folder holds (by the folder as kept), once counted.
    pub counts: HashMap<String, usize>,
}

static STATUS: Mutex<Option<Status>> = Mutex::new(None);
/// Goes up each time the list changed, for the window to show it.
static REVISION: AtomicU64 = AtomicU64::new(0);

pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

fn set_status(f: impl FnOnce(&mut Status)) {
    f(STATUS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Status::default));
}

/// Goes up each time the folders changed what's in the library.
pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

/// Each music file the folders were last found holding, by path (for the phone's copy,
/// see `lan_index`).
pub(crate) fn files() -> Vec<(String, Known)> {
    SEEN.read(|s| s.files.iter().map(|(p, k)| (p.clone(), k.clone())).collect())
}

/// The folders kept in step, as picked.
pub fn all() -> Vec<String> {
    crate::config::load().folders
}

/// Keeps `dir`'s music in the library from now on. Gives false when it was kept already.
pub fn add(dir: &Path) -> bool {
    let name = dir.to_string_lossy().trim_end_matches(['\\', '/']).to_owned();
    let name = if name.ends_with(':') { format!("{name}\\") } else { name };
    let mut added = false;
    crate::config::update(|c| {
        if !c.folders.iter().any(|f| same_folder(f, &name)) {
            c.folders.push(name.clone());
            added = true;
        }
    });
    if added {
        wake(Wake::Now);
    }
    added
}

/// Forgets `dir`: its songs leave "Local files". Its files are left as they are.
pub fn remove(dir: &str) {
    crate::config::update(|c| c.folders.retain(|f| !same_folder(f, dir)));
    set_status(|s| {
        s.counts.remove(dir);
    });
    wake(Wake::Now);
}

/// Things dropped on the window, wherever: (the folders, kept from now on, each with
/// its own playlist; the files, added to the list they were let go over).
pub fn split_drop(dropped: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    dropped.into_iter().partition(|p| p.is_dir())
}

/// Whether two paths name one folder (Windows and macOS paths don't mind case).
fn same_folder(a: &str, b: &str) -> bool {
    same_folder_as(a, b, ONE_CASE)
}

fn same_folder_as(a: &str, b: &str, one_case: bool) -> bool {
    let (a, b) = (a.trim_end_matches(['\\', '/']), b.trim_end_matches(['\\', '/']));
    if one_case { a.eq_ignore_ascii_case(b) } else { a == b }
}

/// A folder's path as a list of them shows it in `width` (`measure` giving the width
/// text is drawn at): whole when it fits, else with folders in the middle left out
/// ("C:\…\Rock\Music"), never its drive and its own name. The folders where it parts
/// from any `others` of the same name are kept too, so two "Music" folders never look
/// alike however long their paths ("C:\…\Old\…\Music" beside "C:\…\New\…\Music").
/// Only when even its drive and name don't fit is it cut by letters, in the middle.
pub fn shown_path(path: &str, others: &[&str], width: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(path) <= width {
        return path.to_owned();
    }
    let (root, parts) = path_parts(path);
    // (A path from the root "/" is macOS' or Linux's, and is shown with their "/".)
    let sep = if root == "/" { '/' } else { '\\' };
    let Some(last) = parts.len().checked_sub(1) else { return cut_middle(path, width, &measure) };
    // Where it parts from each other folder of its name (`None`: already at the drive).
    let name = &parts[last];
    let mut keep: Vec<usize> = Vec::new();
    for other in others {
        let (o_root, o_parts) = path_parts(other);
        if o_parts.last().is_none_or(|n| !n.eq_ignore_ascii_case(name)) || !o_root.eq_ignore_ascii_case(&root) {
            continue;
        }
        if let Some(i) = parts.iter().zip(&o_parts).position(|(a, b)| !a.eq_ignore_ascii_case(b)) {
            keep.push(i);
        }
    }
    // As many of its last folders as fit, beside those that must stay.
    for tail in (1..=last).rev() {
        let shown: Vec<Option<&str>> = (0..parts.len()).map(|i| (i + tail > last || keep.contains(&i)).then_some(parts[i].as_str())).collect();
        let mut out = root.clone();
        let mut gap = false;
        let mut first = true;
        for part in shown {
            match part {
                Some(p) => {
                    if !first {
                        out.push(sep);
                    }
                    out.push_str(p);
                    (first, gap) = (false, false);
                }
                None if !gap => {
                    if !first {
                        out.push(sep);
                    }
                    out.push('…');
                    (first, gap) = (false, true);
                }
                None => {}
            }
        }
        if measure(&out) <= width {
            return out;
        }
    }
    cut_middle(path, width, &measure)
}

/// A path's drive (or network share), with its separator, and its folders. A path
/// from the root (macOS, Linux: "/home/someone/Music") has "/" for its drive, and its
/// folders are parted by "/" alone: a "\" there is a letter of a name like any other.
fn path_parts(path: &str) -> (String, Vec<String>) {
    if path.starts_with('/') && !path.starts_with("//") {
        return ("/".to_owned(), path.split('/').filter(|p| !p.is_empty()).map(str::to_owned).collect());
    }
    let bytes = path.as_bytes();
    let unc = path.starts_with("\\\\") || path.starts_with("//");
    let parts: Vec<String> = path.split(['\\', '/']).filter(|p| !p.is_empty()).map(str::to_owned).collect();
    if unc && parts.len() >= 2 {
        return (format!("\\\\{}\\{}\\", parts[0], parts[1]), parts[2..].to_vec());
    }
    if bytes.len() >= 2 && bytes[1] == b':' && !parts.is_empty() {
        return (format!("{}\\", parts[0]), parts[1..].to_vec());
    }
    (String::new(), parts)
}

/// Text cut in the middle by letters to fit `width`, its start and end kept.
fn cut_middle(text: &str, width: f32, measure: &impl Fn(&str) -> f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    for keep in (2..chars.len()).rev() {
        let head = keep / 2;
        let out: String = chars[..head].iter().chain(std::iter::once(&'…')).chain(&chars[chars.len() - (keep - head)..]).collect();
        if measure(&out) <= width {
            return out;
        }
    }
    "…".to_owned()
}

/// Milliseconds since 1970 of a file's last change.
fn ms(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

/// The music files under `dir`, however deep, with their size and last change; each
/// handed to `f`. Hidden and system folders are passed over, as are those in `skip`
/// (see `skipped`).
fn files_under(dir: &Path, skip: &[PathBuf], f: &mut dyn FnMut(PathBuf, u64, u64)) {
    let mut dirs = vec![dir.to_owned()];
    while let Some(d) = dirs.pop() {
        let Ok(read) = std::fs::read_dir(&d) else { continue };
        for item in read.flatten() {
            let Ok(kind) = item.file_type() else { continue };
            let p = item.path();
            // A name that is not text (macOS, Linux: bytes that are no UTF-8) can't be
            // kept as the text a song's path is: written down with the odd bytes
            // replaced it would name no file at all, a song that never plays, and two
            // such names could come out as one. Passed over, and said once.
            if p.to_str().is_none() {
                static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if (kind.is_dir() || local::takes(&p)) && !SAID.swap(true, Ordering::Relaxed) {
                    crate::trace(&format!("music folders: passed over {}, whose name is not text (UTF-8); so is every other such file or folder", p.to_string_lossy()));
                }
                continue;
            }
            // (A link to a folder isn't followed: it could lead round in a circle.)
            if kind.is_dir() {
                let name = item.file_name().to_string_lossy().into_owned();
                if !local::passed_over(&name) && !skip.iter().any(|s| same_folder(&p.to_string_lossy(), &s.to_string_lossy())) {
                    dirs.push(p);
                }
            } else if kind.is_file() && local::takes(&p) {
                let Ok(m) = item.metadata() else { continue };
                f(p, m.len(), ms(&m));
            }
        }
    }
}

/// How many music files there are under `dir`, however deep.
pub fn count(dir: &Path) -> usize {
    let mut n = 0;
    files_under(dir, &[], &mut |_, _, _| n += 1);
    n
}

/// What one time through the folders found.
#[derive(Default)]
pub(crate) struct Outcome {
    /// For each list, songs it no longer holds by the folders: those it had brought,
    /// whose files are gone from them.
    pub gone: Vec<Vec<String>>,
    /// Songs read again because their files changed (their tags, most likely).
    pub changed: Vec<Track>,
    /// How many music files each folder holds.
    pub counts: HashMap<String, usize>,
}

/// One file to read, and what was known of it.
struct ToRead {
    path: PathBuf,
    size: u64,
    modified: u64,
    /// The song it was at this path, when it was one already.
    was: Option<String>,
}

/// A list kept in step with the folders: "Local files" (all of them) or a folder's own.
pub(crate) struct Target {
    /// The folder whose songs it holds; `None`, all of them.
    pub under: Option<PathBuf>,
    /// The songs in it now.
    pub listed: HashSet<String>,
    /// The songs the folders put in it (only these are ever taken out by them).
    pub brought: HashSet<String>,
}

impl Target {
    fn holds(&self, path: &str) -> bool {
        self.under.as_ref().is_none_or(|u| Path::new(path).starts_with(u))
    }
}

/// Goes through `roots`, as `seen` last found them. Songs new to a list in `lists`
/// are handed to `add` (with the list's place) a batch at a time as they are read,
/// and noted as brought; `seen` is left as the folders are now. `pace` slows the
/// reading (for watching it fill in, in a test run). `progress` hears (read, to read).
pub(crate) fn go_through(roots: &[PathBuf], skip: &[PathBuf], seen: &mut Seen, lists: &mut [Target], pace: Option<Duration>, progress: &(dyn Fn(usize, usize) + Sync), add: &mut dyn FnMut(usize, Vec<Track>)) -> Outcome {
    let mut out = Outcome::default();
    // What is in the folders now. A folder that isn't there just now (its drive
    // unplugged) keeps what it held, as it was.
    let mut now: HashMap<String, Known> = HashMap::new();
    let mut to_read: Vec<ToRead> = Vec::new();
    let mut queued: HashSet<String> = HashSet::new();
    let mut here: Vec<(String, String)> = Vec::new();
    for root in roots {
        let key = root.to_string_lossy().into_owned();
        if !root.is_dir() {
            let kept: Vec<(String, Known)> = seen.files.iter().filter(|(p, _)| Path::new(p).starts_with(root)).map(|(p, k)| (p.clone(), k.clone())).collect();
            out.counts.insert(key, kept.len());
            now.extend(kept);
            continue;
        }
        let mut n = 0;
        files_under(root, skip, &mut |path, size, modified| {
            n += 1;
            let name = path.to_string_lossy().into_owned();
            if now.contains_key(&name) || !queued.insert(name.clone()) {
                return;
            }
            match seen.files.get(&name) {
                // Unchanged, and still known: nothing to read.
                Some(k) if k.size == size && k.modified == modified && local::entry(&k.uri).is_some() => {
                    queued.remove(&name);
                    here.push((name.clone(), k.uri.clone()));
                    now.insert(name, k.clone());
                }
                was => to_read.push(ToRead { path, size, modified, was: was.map(|k| k.uri.clone()).filter(|u| local::entry(u).is_some()) }),
            }
        });
        out.counts.insert(key, n);
    }
    let total = to_read.len();
    progress(0, total);
    // Songs to put in each list: those under its folder it hasn't, which the folders
    // didn't bring it before (one taken out by hand stays out).
    let hand = |lists: &mut [Target], songs: &[(String, String, Entry)], add: &mut dyn FnMut(usize, Vec<Track>)| {
        for (n, list) in lists.iter_mut().enumerate() {
            let mut new = Vec::new();
            for (path, uri, e) in songs {
                if !list.holds(path) || list.listed.contains(uri) || !list.brought.insert(uri.clone()) {
                    continue;
                }
                new.push(local::track(uri, e));
            }
            if !new.is_empty() {
                add(n, new);
            }
        }
    };
    let known_now: Vec<(String, String, Entry)> = here.iter().filter_map(|(path, uri)| Some((path.clone(), uri.clone(), local::entry(uri)?))).collect();
    hand(lists, &known_now, add);
    // The rest read a batch at a time, a few at once, each batch noted and handed on:
    // small batches while there are few (the list fills in as it's watched), bigger
    // ones for thousands (each batch saves what's known).
    let size = (total / 40).clamp(8, 256);
    let read_so_far = std::sync::atomic::AtomicUsize::new(0);
    let mut done = 0;
    for batch in to_read.chunks(size) {
        let per = batch.len().div_ceil(4).max(1);
        let read: Vec<(String, Known, Entry, bool)> = crate::pool::scope(|s| {
            let counter = &read_so_far;
            let jobs: Vec<_> = batch.chunks(per).map(|part| s.spawn(move || part.iter().filter_map(|f| {
                if let Some(pace) = pace {
                    std::thread::sleep(pace);
                }
                let one = read_one(f);
                progress(counter.fetch_add(1, Ordering::Relaxed) + 1, total);
                one
            }).collect::<Vec<_>>())).collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
        });
        let mut songs = Vec::new();
        for (path, known, e, changed) in read {
            if changed {
                out.changed.push(local::track(&known.uri, &e));
            }
            songs.push((path.clone(), known.uri.clone(), e));
            now.insert(path, known);
        }
        local::put(songs.iter().map(|(_, uri, e)| (uri.clone(), e.clone())).collect());
        done += batch.len();
        progress(done, total);
        hand(lists, &songs, add);
    }
    // Gone from each list: brought by the folders, and in none of its folders now.
    for list in lists.iter_mut() {
        let in_folders: HashSet<&String> = now.iter().filter(|(p, _)| list.holds(p)).map(|(_, k)| &k.uri).collect();
        let gone: Vec<String> = list.brought.iter().filter(|u| !in_folders.contains(u)).cloned().collect();
        for u in &gone {
            list.brought.remove(u);
        }
        out.gone.push(gone);
    }
    seen.files = now;
    out
}

/// Reads one new or changed file: (its path, what is known of it now, its song, and
/// whether it is a song already known that changed).
fn read_one(f: &ToRead) -> Option<(String, Known, Entry, bool)> {
    let name = f.path.to_string_lossy().into_owned();
    let known = |uri: &str| Known { size: f.size, modified: f.modified, uri: uri.to_owned() };
    // Changed where it is (its tags edited): the same song, read again.
    if let Some(uri) = &f.was {
        let old = local::entry(uri)?;
        let e = reread(&f.path, uri, f.size, &old);
        return Some((name, known(uri), e, true));
    }
    let (uri, size) = local::id_of(&f.path)?;
    let e = match local::entry(&uri) {
        // Known already (moved or renamed here, or dropped in before): where it is now.
        Some(mut e) => {
            e.path = name.clone();
            e.size = size;
            local::note_id(&mut e, &f.path);
            e
        }
        None => local::read(&f.path, &uri, size),
    };
    Some((name, known(&uri), e, false))
}

/// A known song's file read again after it changed. A cover found online stays while
/// the title and artist do; a cover kept from the file gives way to the new one.
fn reread(path: &Path, uri: &str, size: u64, old: &Entry) -> Entry {
    let mut e = local::read(path, uri, size);
    match &e.cover {
        Some(_) => {
            if let Some(c) = old.cover.as_ref().filter(|c| Some(*c) != e.cover.as_ref()) {
                let _ = std::fs::remove_file(c);
            }
        }
        None => e.cover = old.cover.clone(),
    }
    if e.title == old.title && e.artist == old.artist {
        (e.art, e.looked) = (old.art.clone(), old.looked);
    }
    e
}

/// What wakes the folders' thread.
enum Wake {
    /// The folders were changed here: go through them at once.
    Now,
    /// Something in one changed on disk: go through them once it settles.
    Changed,
}

static WAKE: Mutex<Option<std::sync::mpsc::Sender<Wake>>> = Mutex::new(None);

fn wake(why: Wake) {
    if let Some(tx) = WAKE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(why);
    }
}

/// How long to wait after the last change on disk before going through the folders.
const SETTLE: Duration = Duration::from_secs(2);

/// Starts keeping the folders in step: goes through them now, and whenever they change.
pub fn start(ctx: eframe::egui::Context) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        let _ = std::thread::Builder::new().name("folders".into()).spawn(move || {
            let mut watching: Vec<String> = Vec::new();
            loop {
                let roots = all();
                if roots != watching {
                    watch(&roots);
                    watching = roots;
                }
                once(&ctx);
                // Wait to be woken; a change on disk waits for the rest of its burst.
                match rx.recv() {
                    Ok(Wake::Now) => {}
                    Ok(Wake::Changed) => loop {
                        match rx.recv_timeout(SETTLE) {
                            Ok(Wake::Now) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                            Ok(Wake::Changed) => continue,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    },
                    Err(_) => return,
                }
            }
        });
    });
}

/// The pace a test run reads files at (`--scan-pace <ms>`), to watch the list fill in.
fn pace() -> Option<Duration> {
    crate::args::all().skip_while(|a| a != "--scan-pace").nth(1).and_then(|ms| ms.parse().ok()).filter(|_| crate::offscreen()).map(Duration::from_millis)
}

/// Goes through the folders once, putting what's new in "Local files" and in each
/// folder's own playlist as it's read.
fn once(ctx: &eframe::egui::Context) {
    let roots: Vec<PathBuf> = all().into_iter().map(PathBuf::from).collect();
    let mut seen = SEEN.read(Seen::clone);
    if roots.is_empty() && seen.brought.is_empty() && seen.files.is_empty() && seen.own.is_empty() {
        set_status(|s| *s = Status::default());
        return;
    }
    set_status(|s| (s.busy, s.read, s.to_read) = (true, 0, 0));
    ctx.request_repaint();
    let mut lists = let_go(&mut seen, &roots);
    let mut targets: Vec<Target> = lists.iter_mut().map(|(under, id, brought)| {
        let listed = id.as_ref().map(|id| crate::youtube::extras(id).into_iter().map(|t| t.uri).collect()).unwrap_or_default();
        Target { under: under.clone(), listed, brought: std::mem::take(brought) }
    }).collect();
    let skip = skipped();
    let progress = |read, to_read| {
        set_status(|s| (s.read, s.to_read) = (read, to_read));
        ctx.request_repaint();
    };
    let started = std::time::Instant::now();
    let out = go_through(&roots, &skip, &mut seen, &mut targets, pace(), &progress, &mut |n, songs| {
        let (under, id, _) = &mut lists[n];
        let id = match (under, id) {
            (_, Some(id)) => id.clone(),
            // "Local files", made again if it was deleted.
            (None, id) => id.insert(crate::library::catch_all_or_make().id).clone(),
            (Some(folder), id) => id.insert(crate::library::create(&list_name(folder, &roots)).id).clone(),
        };
        crate::library::add(&id, songs);
        REVISION.fetch_add(1, Ordering::Relaxed);
        ctx.request_repaint();
    });
    for (((under, id, _), target), gone) in lists.into_iter().zip(targets).zip(&out.gone) {
        if let Some(id) = &id {
            for uri in gone {
                crate::library::remove(id, uri);
            }
        }
        match under {
            None => (seen.list, seen.brought) = (id.unwrap_or_default(), target.brought),
            Some(folder) => {
                let own = seen.own.entry(key(&folder.to_string_lossy())).or_default();
                (own.list, own.brought) = (id.unwrap_or_default(), target.brought);
            }
        }
    }
    for t in &out.changed {
        local::spread(t);
    }
    SEEN.edit(|s| *s = seen);
    let gone: usize = out.gone.first().map_or(0, Vec::len);
    crate::trace(&format!("music folders: {} read, {} changed, {} gone, in {} ms", status().to_read, out.changed.len(), gone, started.elapsed().as_millis()));
    set_status(|s| {
        s.busy = false;
        s.counts = out.counts;
    });
    CHANGED.lock().unwrap_or_else(|e| e.into_inner()).extend(out.changed);
    REVISION.fetch_add(1, Ordering::Relaxed);
    ctx.request_repaint();
}

/// The lists to keep in step this time through, as (the folder whose songs it holds,
/// or `None` for all of them in "Local files"; its id, when it's there; what the
/// folders brought it). Folders no longer kept are let go of first: what they brought
/// leaves their own playlist, which goes too when that leaves it empty. A list
/// deleted by hand starts again ("Local files") or stays deleted (a folder's own).
fn let_go(seen: &mut Seen, roots: &[PathBuf]) -> Vec<(Option<PathBuf>, Option<String>, HashSet<String>)> {
    let own_ids: HashSet<String> = crate::library::own_ids().into_iter().collect();
    let kept: HashSet<String> = roots.iter().map(|r| key(&r.to_string_lossy())).collect();
    for (_, own) in seen.own.extract_if(|k, _| !kept.contains(k)) {
        if !own_ids.contains(&own.list) {
            continue;
        }
        for uri in &own.brought {
            crate::library::remove(&own.list, uri);
        }
        if crate::youtube::extras(&own.list).is_empty() {
            crate::library::delete(&own.list);
        }
    }
    let catch = crate::library::catch_all_id();
    if catch.as_deref() != Some(seen.list.as_str()) {
        seen.brought.clear();
    }
    let mut lists = vec![(None, catch, std::mem::take(&mut seen.brought))];
    for root in roots {
        let own = seen.own.entry(key(&root.to_string_lossy())).or_default();
        if !own.list.is_empty() && !own_ids.contains(&own.list) {
            own.deleted = true;
        }
        if own.deleted {
            continue;
        }
        let id = Some(own.list.clone()).filter(|id| !id.is_empty());
        lists.push((Some(root.clone()), id, std::mem::take(&mut own.brought)));
    }
    lists
}

/// Songs read again since the window last asked, for it to show them as they are now.
static CHANGED: Mutex<Vec<Track>> = Mutex::new(Vec::new());

pub fn take_changed() -> Vec<Track> {
    std::mem::take(&mut *CHANGED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Which watching the threads are for: each ends once it no longer matches.
static WATCHING: AtomicU64 = AtomicU64::new(0);

/// Asks the system to say when anything in `roots` changes, a thread a folder (ending
/// those watching folders no longer kept).
fn watch(roots: &[String]) {
    let round = WATCHING.fetch_add(1, Ordering::Relaxed) + 1;
    if cfg!(test) {
        return;
    }
    for root in roots {
        let root = root.clone();
        let _ = std::thread::Builder::new().name("folder-watch".into()).spawn(move || watch_one(&root, round));
    }
}

#[cfg(windows)]
fn watch_one(root: &str, round: u64) {
    use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
    let mut missing = false;
    while WATCHING.load(Ordering::Relaxed) == round {
        let h = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 1, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE) };
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            // Not there just now (a drive unplugged): looked for again now and then,
            // and gone through when it's back.
            missing = true;
            for _ in 0..30 {
                if WATCHING.load(Ordering::Relaxed) != round {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            continue;
        }
        if std::mem::take(&mut missing) {
            wake(Wake::Changed);
        }
        while WATCHING.load(Ordering::Relaxed) == round {
            if unsafe { WaitForSingleObject(h, 1000) } == WAIT_OBJECT_0 {
                wake(Wake::Changed);
                if unsafe { FindNextChangeNotification(h) } == 0 {
                    break;
                }
            }
        }
        unsafe { FindCloseChangeNotification(h) };
    }
}

/// Waits while `root` is not there (a drive unplugged): looked for again now and then.
/// False once this watching is over.
#[cfg(not(windows))]
fn wait_for(root: &str, live: &dyn Fn() -> bool) -> bool {
    // (Every second at first: a folder being replaced by another of its name, `mv
    // Music Music.old && mkdir Music`, is back in a moment. Then now and then.)
    let mut looks = 0;
    while !Path::new(root).is_dir() {
        looks += 1;
        let seconds = if looks <= 10 { 1 } else { 30 };
        for _ in 0..seconds {
            if !live() {
                return false;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    live()
}

/// Watches `dir` and every folder under it that the scan reads (Linux; again is no
/// harm: a folder already watched keeps the watch it has). The folders the scan passes
/// over (`local::passed_over`: `.git`, `node_modules`…) get none: their changes bring
/// no song, and a checkout's `.git` alone could use up the watches the system allows.
/// False once the system allows no more.
#[cfg(all(unix, not(target_os = "macos")))]
fn watch_tree(fd: i32, dir: &Path, skip: &[PathBuf]) -> bool {
    use std::os::unix::ffi::OsStrExt;
    const HEARD: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
    let Ok(name) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return true };
    if unsafe { libc::inotify_add_watch(fd, name.as_ptr(), HEARD | libc::IN_ONLYDIR) } < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOSPC) {
        return false;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // (A link to a folder is not followed: it may lead back here.)
        if entry.file_type().is_ok_and(|t| t.is_dir()) && !local::passed_over(&entry.file_name().to_string_lossy()) && !skip.contains(&entry.path()) && !watch_tree(fd, &entry.path(), skip) {
            return false;
        }
    }
    true
}

/// How many quiet seconds pass before a tree only partly watched is tried again.
#[cfg(all(unix, not(target_os = "macos")))]
const WATCH_AGAIN: u32 = 60;

/// Whether the tree is gone through for folders to watch now (Linux): when a folder
/// among what changed may be new, and, while the system had no watches left for all of
/// it (`whole` false), every `WATCH_AGAIN` quiet seconds too. Running out is not for
/// good: watches come back as other programs let go of theirs, or as the limit is
/// raised, and the folders left out then are watched from there on.
#[cfg(all(unix, not(target_os = "macos")))]
fn watch_again(whole: bool, folder: bool, quiet: u32) -> bool {
    folder || (!whole && quiet >= WATCH_AGAIN)
}

/// Linux: inotify, which watches one folder at a time, so every folder under `root`
/// has a watch of its own, and one made later gets its own as it appears. Where the
/// system allows no more watches (`fs.inotify.max_user_watches`), the folders watched
/// so far still are, and the rest are read when noobify next starts, as all were
/// before this.
#[cfg(all(unix, not(target_os = "macos")))]
fn watch_one(root: &str, round: u64) {
    hear(root, &|| WATCHING.load(Ordering::Relaxed) == round, &|| wake(Wake::Changed));
}

/// `watch_one`'s watching, for as long as `live` says, each change told to `woke`.
///
/// A watch is on the folder it was put on, not on its path: a folder moved away
/// takes its watch with it, and one deleted loses it. So once any folder watched is
/// said to be moved or gone, all the watches are let go of and put again on what is
/// at `root` now (the folder that replaced it, `mv Music Music.old && mkdir Music`,
/// included), and nothing is heard from where the old one went.
#[cfg(all(unix, not(target_os = "macos")))]
fn hear(root: &str, live: &dyn Fn() -> bool, woke: &dyn Fn()) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    // The watches of a folder moved or gone.
    const LOST: u32 = libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED | libc::IN_UNMOUNT;
    let mut missing = false;
    let mut said = false;
    while live() {
        if !Path::new(root).is_dir() {
            missing = true;
            if !wait_for(root, live) {
                return;
            }
        }
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            crate::trace(&format!("music folders: changes in {root} are not heard ({})", std::io::Error::last_os_error()));
            return;
        }
        // SAFETY: just made, and no one else's.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let skip = skipped();
        let mut whole = watch_tree(fd.as_raw_fd(), Path::new(root), &skip);
        // (Watched anew: whatever changed while nothing was, is read now.)
        if std::mem::take(&mut missing) {
            woke();
        }
        let mut buf = [0u8; 16 * 1024];
        // (Seconds since the tree was last gone through for folders to watch.)
        let mut quiet = 0u32;
        while live() {
            if !whole && !std::mem::replace(&mut said, true) {
                crate::trace(&format!("music folders: only part of {root} is watched for changes (the system allows no more watches: fs.inotify.max_user_watches)"));
            }
            let mut ready = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut ready, 1, 1000) } <= 0 {
                quiet = quiet.saturating_add(1);
                if watch_again(whole, false, quiet) {
                    (whole, quiet) = (watch_tree(fd.as_raw_fd(), Path::new(root), &skip), 0);
                    // (What changed in the folders just reached while they went unwatched.)
                    if whole {
                        woke();
                    }
                }
                continue;
            }
            // Everything heard so far is one change; a folder among it gets its watch.
            let mut folder = false;
            let mut lost = false;
            loop {
                let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if n <= 0 {
                    break;
                }
                let mut at = 0usize;
                // (Each: a watch i32, what happened u32, a cookie u32, the name's length
                // u32, then the name.)
                while at + 16 <= n as usize {
                    let mask = u32::from_ne_bytes([buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]]);
                    let len = u32::from_ne_bytes([buf[at + 12], buf[at + 13], buf[at + 14], buf[at + 15]]) as usize;
                    folder |= mask & (libc::IN_ISDIR | libc::IN_Q_OVERFLOW) != 0;
                    lost |= mask & LOST != 0;
                    at += 16 + len;
                }
            }
            woke();
            if !Path::new(root).is_dir() {
                break;
            }
            if lost {
                missing = true;
                break;
            }
            if watch_again(whole, folder, quiet) {
                (whole, quiet) = (watch_tree(fd.as_raw_fd(), Path::new(root), &skip), 0);
            }
        }
    }
}

/// macOS: FSEvents, which watches a folder and everything under it, and says so on a
/// queue of its own.
#[cfg(target_os = "macos")]
fn watch_one(root: &str, round: u64) {
    use std::ffi::c_void;
    type Heard = extern "C" fn(*const c_void, *mut c_void, usize, *mut c_void, *const u32, *const u64);
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn FSEventStreamCreate(alloc: *const c_void, heard: Heard, context: *const c_void, paths: *const c_void, since: u64, latency: f64, flags: u32) -> *mut c_void;
        fn FSEventStreamSetDispatchQueue(stream: *mut c_void, queue: *mut c_void);
        fn FSEventStreamStart(stream: *mut c_void) -> u8;
        fn FSEventStreamStop(stream: *mut c_void);
        fn FSEventStreamInvalidate(stream: *mut c_void);
        fn FSEventStreamRelease(stream: *mut c_void);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeArrayCallBacks: c_void;
        fn CFStringCreateWithBytes(alloc: *const c_void, bytes: *const u8, len: isize, encoding: u32, external: u8) -> *const c_void;
        fn CFArrayCreate(alloc: *const c_void, values: *const *const c_void, count: isize, callbacks: *const c_void) -> *const c_void;
        fn CFRelease(what: *const c_void);
    }
    unsafe extern "C" {
        fn dispatch_queue_create(label: *const std::ffi::c_char, attr: *const c_void) -> *mut c_void;
        fn dispatch_release(what: *mut c_void);
    }
    const UTF8: u32 = 0x0800_0100;
    const SINCE_NOW: u64 = u64::MAX;
    // (Said at once rather than held back, and for files, not only their folders.)
    const FLAGS: u32 = 0x2 | 0x10;
    extern "C" fn heard(_: *const c_void, _: *mut c_void, _: usize, _: *mut c_void, _: *const u32, _: *const u64) {
        wake(Wake::Changed);
    }
    let mut missing = false;
    while WATCHING.load(Ordering::Relaxed) == round {
        if !Path::new(root).is_dir() {
            missing = true;
            if !wait_for(root, &|| WATCHING.load(Ordering::Relaxed) == round) {
                return;
            }
        }
        // FSEvents names what changed by its real path, and hears nothing under a
        // path that goes through a link (a music folder that is one, or /tmp and
        // /var): it is given the folder the path leads to.
        let real = std::fs::canonicalize(root).map_or_else(|_| root.to_owned(), |p| p.to_string_lossy().into_owned());
        // SAFETY: each thing made here is let go of here, once the stream that uses it
        // has stopped; the path's bytes outlive the call that copies them.
        unsafe {
            let path = CFStringCreateWithBytes(std::ptr::null(), real.as_ptr(), real.len() as isize, UTF8, 0);
            if path.is_null() {
                return;
            }
            let paths = CFArrayCreate(std::ptr::null(), &path, 1, &raw const kCFTypeArrayCallBacks);
            let stream = FSEventStreamCreate(std::ptr::null(), heard, std::ptr::null(), paths, SINCE_NOW, 1.0, FLAGS);
            CFRelease(paths);
            CFRelease(path);
            if stream.is_null() {
                crate::trace(&format!("music folders: changes in {root} are not heard"));
                return;
            }
            let queue = dispatch_queue_create(c"noobify.folder-watch".as_ptr(), std::ptr::null());
            FSEventStreamSetDispatchQueue(stream, queue);
            let started = FSEventStreamStart(stream) != 0;
            if !started {
                crate::trace(&format!("music folders: changes in {root} are not heard"));
            }
            if started && std::mem::take(&mut missing) {
                wake(Wake::Changed);
            }
            while started && WATCHING.load(Ordering::Relaxed) == round && Path::new(root).is_dir() {
                std::thread::sleep(Duration::from_secs(1));
            }
            if started {
                FSEventStreamStop(stream);
            }
            FSEventStreamInvalidate(stream);
            FSEventStreamRelease(stream);
            dispatch_release(queue);
            if !started {
                return;
            }
        }
    }
}

/// The system does say when a folder changes (inotify on Linux, FSEvents on macOS): a
/// file put in it, and one put in a folder made after the watching began. Not run with
/// the others: it takes this module's one way of being woken for itself, and waits on
/// the system.
///   cargo test the_system_says_when_a_folder_changes -- --ignored
#[cfg(all(test, not(windows)))]
#[test]
#[ignore = "waits on the system's own watching"]
fn the_system_says_when_a_folder_changes() {
    let dir = crate::store::test_run().join("watched-folder");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // (As the system names it: on a Mac the temporary folder is reached through a link.)
    let dir = dir.canonicalize().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    let round = WATCHING.fetch_add(1, Ordering::Relaxed) + 1;
    let root = dir.to_string_lossy().into_owned();
    let watcher = std::thread::spawn(move || watch_one(&root, round));
    let heard = |what: &str| {
        assert!(matches!(rx.recv_timeout(Duration::from_secs(10)), Ok(Wake::Changed)), "{what} was not heard");
        // (One change is often said more than once: wait for it to be quiet.)
        while rx.recv_timeout(Duration::from_millis(1500)).is_ok() {}
    };
    std::thread::sleep(Duration::from_secs(2));
    while rx.try_recv().is_ok() {}
    std::fs::write(dir.join("a song.mp3"), b"x").unwrap();
    heard("a file put in the folder");
    std::fs::create_dir(dir.join("an album")).unwrap();
    heard("a folder made in it");
    std::fs::write(dir.join("an album").join("another.mp3"), b"x").unwrap();
    heard("a file put in the folder made since");
    std::fs::remove_file(dir.join("a song.mp3")).unwrap();
    heard("a file removed");
    WATCHING.fetch_add(1, Ordering::Relaxed);
    watcher.join().unwrap();
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_dir_all(&dir);
}

/// The folders a music folder's scan passes over: where songs are saved as files
/// (those are in the library already, as the songs they are), and the song bank, which
/// may have been put inside a music folder (its songs aren't music files of yours).
fn skipped() -> Vec<PathBuf> {
    let mut all = vec![crate::youtube::exports(), crate::youtube::bank_dir()];
    // (A playlist export's own folder, when Settings has one apart.)
    if let Some(dir) = crate::config::load().export_dir.filter(|d| !d.trim().is_empty()) {
        all.push(PathBuf::from(dir));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_passes_over_a_playlist_exports_own_folder() {
        let dir = crate::store::test_run().join("scan-export-dir");
        crate::config::update(|c| c.export_dir = Some(dir.display().to_string()));
        let skips = skipped();
        crate::config::update(|c| c.export_dir = None);
        assert!(skips.contains(&dir));
    }

    #[test]
    fn the_scan_passes_over_the_song_bank() {
        assert!(skipped().contains(&crate::youtube::bank_dir()));
        let root = crate::store::test_run().join("scan-bank");
        let bank = root.join("songbank");
        std::fs::create_dir_all(&bank).unwrap();
        std::fs::write(root.join("mine.mp3"), b"x").unwrap();
        std::fs::write(bank.join("sp-1.mp3"), b"x").unwrap();
        let mut found = Vec::new();
        files_under(&root, &[bank.clone()], &mut |p, _, _| found.push(p));
        assert_eq!(found, vec![root.join("mine.mp3")]);
        // (Written another way, with its separator at the end, it is the same folder.)
        let mut found = Vec::new();
        files_under(&root, &[PathBuf::from(format!("{}\\", bank.display()))], &mut |p, _, _| found.push(p));
        assert_eq!(found.len(), 1);
    }

    /// A WAV of a moment's silence, tagged with a title and artist (RIFF INFO), and a
    /// few bytes of its own so no two are one song.
    fn wav(title: &str, artist: &str, own: &str) -> Vec<u8> {
        let mut info = b"INFO".to_vec();
        for (id, text) in [(b"INAM", title), (b"IART", artist)] {
            let mut v = text.as_bytes().to_vec();
            v.push(0);
            if v.len() % 2 == 1 {
                v.push(0);
            }
            info.extend_from_slice(id);
            info.extend_from_slice(&(v.len() as u32).to_le_bytes());
            info.extend_from_slice(&v);
        }
        let mut data = vec![0u8; 800];
        data.extend_from_slice(own.as_bytes());
        if data.len() % 2 == 1 {
            data.push(0);
        }
        let mut body = b"WAVEfmt ".to_vec();
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&8000u32.to_le_bytes());
        body.extend_from_slice(&8000u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&8u16.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&data);
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&(info.len() as u32).to_le_bytes());
        body.extend_from_slice(&info);
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(body.len() as u32).to_le_bytes());
        wav.extend_from_slice(&body);
        wav
    }

    /// The lists as a test keeps them ("Local files", and each folder's own), and what
    /// going through the folders did to them.
    struct Run {
        seen: Seen,
        list: Vec<Track>,
        brought: HashSet<String>,
        own: HashMap<PathBuf, (Vec<Track>, HashSet<String>)>,
    }

    impl Run {
        fn new() -> Self {
            Run { seen: Seen::default(), list: Vec::new(), brought: HashSet::new(), own: HashMap::new() }
        }

        fn go(&mut self, roots: &[PathBuf]) -> Outcome {
            let uris = |l: &[Track]| l.iter().map(|t| t.uri.clone()).collect::<HashSet<String>>();
            let mut targets = vec![Target { under: None, listed: uris(&self.list), brought: std::mem::take(&mut self.brought) }];
            for root in roots {
                let (list, brought) = self.own.entry(root.clone()).or_default();
                targets.push(Target { under: Some(root.clone()), listed: uris(list), brought: std::mem::take(brought) });
            }
            let mut added: Vec<Vec<Track>> = vec![Vec::new(); targets.len()];
            let out = go_through(roots, &[], &mut self.seen, &mut targets, None, &|_, _| {}, &mut |n, songs| added[n].extend(songs));
            for ((target, added), gone) in targets.into_iter().zip(added).zip(&out.gone) {
                let (list, brought) = match &target.under {
                    None => (&mut self.list, &mut self.brought),
                    Some(root) => {
                        let (l, b) = self.own.get_mut(root).unwrap();
                        (l, b)
                    }
                };
                list.extend(added);
                list.retain(|t| !gone.contains(&t.uri));
                for c in &out.changed {
                    for t in list.iter_mut().filter(|t| t.uri == c.uri) {
                        *t = c.clone();
                    }
                }
                *brought = target.brought;
            }
            out
        }

        fn names(&self) -> Vec<String> {
            sorted(&self.list)
        }

        fn own_names(&self, root: &Path) -> Vec<String> {
            self.own.get(root).map(|(l, _)| sorted(l)).unwrap_or_default()
        }
    }

    fn sorted(list: &[Track]) -> Vec<String> {
        let mut n: Vec<String> = list.iter().map(|t| t.name.clone()).collect();
        n.sort();
        n
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nb-folders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_is_kept_in_step_as_files_come_change_move_and_go() {
        let dir = temp("step");
        let tag = std::process::id().to_string();
        std::fs::create_dir_all(dir.join("Album")).unwrap();
        std::fs::write(dir.join("Album/one.wav"), wav("One", "Someone", &format!("one{tag}"))).unwrap();
        std::fs::write(dir.join("two.wav"), wav("Two", "Someone", &format!("two{tag}"))).unwrap();
        std::fs::write(dir.join("notes.txt"), "not music").unwrap();
        let mut run = Run::new();
        let out = run.go(std::slice::from_ref(&dir));
        assert_eq!(run.names(), ["One", "Two"]);
        assert_eq!(out.counts.get(&dir.to_string_lossy().into_owned()), Some(&2));
        // Again, nothing changed: nothing read, nothing added or taken out.
        let out = run.go(std::slice::from_ref(&dir));
        assert!(out.gone.iter().all(Vec::is_empty) && out.changed.is_empty());
        assert_eq!(run.list.len(), 2);
        // A new file comes in.
        std::fs::write(dir.join("Album/three.wav"), wav("Three", "Someone", &format!("three{tag}"))).unwrap();
        run.go(std::slice::from_ref(&dir));
        assert_eq!(run.names(), ["One", "Three", "Two"]);
        // Renamed and moved to another folder in it: the same song, not a new one.
        let uri = run.list.iter().find(|t| t.name == "Two").unwrap().uri.clone();
        std::fs::create_dir_all(dir.join("Moved")).unwrap();
        std::fs::rename(dir.join("two.wav"), dir.join("Moved/2 - renamed.wav")).unwrap();
        let out = run.go(std::slice::from_ref(&dir));
        assert!(out.gone.iter().all(Vec::is_empty));
        assert_eq!(run.names(), ["One", "Three", "Two"]);
        assert!(local::entry(&uri).unwrap().path.ends_with("2 - renamed.wav"));
        // Its tags edited: read again, the same song by its new name.
        let one = run.list.iter().find(|t| t.name == "One").unwrap().uri.clone();
        std::fs::write(dir.join("Album/one.wav"), wav("One (Remastered)", "Someone Else", &format!("one{tag}"))).unwrap();
        let out = run.go(std::slice::from_ref(&dir));
        assert_eq!(out.changed.len(), 1);
        assert_eq!(out.changed[0].uri, one);
        assert_eq!(run.names(), ["One (Remastered)", "Three", "Two"]);
        assert_eq!(local::entry(&one).unwrap().artist, "Someone Else");
        // Deleted: it leaves the list.
        std::fs::remove_file(dir.join("Album/three.wav")).unwrap();
        let out = run.go(std::slice::from_ref(&dir));
        assert_eq!(out.gone[0].len(), 1);
        assert_eq!(run.names(), ["One (Remastered)", "Two"]);
        // Taken out of the list by hand: not put back while its file stays.
        run.list.retain(|t| t.uri != one);
        run.go(std::slice::from_ref(&dir));
        assert_eq!(run.names(), ["Two"]);
        // The folder forgotten: what it brought leaves; its files are all still there.
        let out = run.go(&[]);
        assert!(out.gone[0].contains(&uri));
        assert!(run.list.is_empty());
        assert!(dir.join("Album/one.wav").is_file() && dir.join("Moved/2 - renamed.wav").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn songs_dropped_by_hand_are_never_taken_out_by_a_folder() {
        let dir = temp("hand");
        let file = dir.join("dropped.wav");
        std::fs::write(&file, wav("Dropped", "Someone", &format!("hand{}", std::process::id()))).unwrap();
        // Dropped in before the folder was kept: already in the list.
        let dropped = local::import(std::slice::from_ref(&file));
        let mut run = Run::new();
        run.list = dropped.clone();
        run.go(std::slice::from_ref(&dir));
        assert_eq!(run.list.len(), 1, "not added twice");
        // (The folder's own playlist has it: the folder put it there.)
        assert_eq!(run.own_names(&dir), ["Dropped"]);
        // Its file gone from the folder: it stays in "Local files" (shown as missing, as
        // dropped songs are), and leaves the folder's own playlist.
        std::fs::remove_file(&file).unwrap();
        let out = run.go(std::slice::from_ref(&dir));
        assert!(out.gone[0].is_empty());
        assert_eq!(run.list.len(), 1);
        assert!(run.own_names(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_file_is_found_however_deep_and_however_many() {
        let dir = temp("deep");
        // Twelve folders down (dropping went three).
        let mut deep = dir.clone();
        for i in 0..12 {
            deep = deep.join(format!("level{i}"));
        }
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("deep.wav"), wav("Deep", "Someone", &format!("deep{}", std::process::id()))).unwrap();
        // More than the 2,000 dropping stopped at (files of their own, untagged).
        let many = dir.join("many");
        std::fs::create_dir_all(&many).unwrap();
        for i in 0..2100 {
            std::fs::write(many.join(format!("Artist - Song {i}.mp3")), format!("not really music {i} {}", std::process::id())).unwrap();
        }
        // Hidden and system folders are passed over.
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join(".hidden/x.mp3"), "hidden").unwrap();
        let mut run = Run::new();
        let out = run.go(std::slice::from_ref(&dir));
        assert_eq!(out.counts.get(&dir.to_string_lossy().into_owned()), Some(&2101));
        assert_eq!(run.list.len(), 2101);
        assert!(run.list.iter().any(|t| t.name == "Deep"));
        assert_eq!(count(&dir), 2101);
        local::forget(&run.list.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_is_not_there_just_now_keeps_its_songs() {
        let dir = temp("usb");
        let drive = dir.join("stick");
        std::fs::create_dir_all(&drive).unwrap();
        std::fs::write(drive.join("a.wav"), wav("On the stick", "Someone", &format!("usb{}", std::process::id()))).unwrap();
        let mut run = Run::new();
        run.go(std::slice::from_ref(&drive));
        assert_eq!(run.list.len(), 1);
        // Unplugged: gone as a folder, its song stays.
        std::fs::rename(&drive, dir.join("away")).unwrap();
        let out = run.go(std::slice::from_ref(&drive));
        assert!(out.gone.iter().all(Vec::is_empty));
        assert_eq!(run.list.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_folder_has_its_own_playlist_and_local_files_holds_them_all() {
        let dir = temp("own");
        let tag = std::process::id().to_string();
        let (a, b) = (dir.join("Rock"), dir.join("Jazz"));
        let inner = a.join("Live");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("r1.wav"), wav("Rock One", "Band", &format!("r1{tag}"))).unwrap();
        std::fs::write(inner.join("r2.wav"), wav("Rock Live", "Band", &format!("r2{tag}"))).unwrap();
        std::fs::write(b.join("j1.wav"), wav("Jazz One", "Trio", &format!("j1{tag}"))).unwrap();
        let roots = [a.clone(), b.clone(), inner.clone()];
        let mut run = Run::new();
        run.go(&roots);
        assert_eq!(run.names(), ["Jazz One", "Rock Live", "Rock One"]);
        assert_eq!(run.own_names(&a), ["Rock Live", "Rock One"]);
        assert_eq!(run.own_names(&b), ["Jazz One"]);
        // A folder kept inside another: in both playlists.
        assert_eq!(run.own_names(&inner), ["Rock Live"]);
        // Taken out of a folder's playlist by hand: not put back, still in Local files.
        run.own.get_mut(&a).unwrap().0.retain(|t| t.name != "Rock One");
        run.go(&roots);
        assert_eq!(run.own_names(&a), ["Rock Live"]);
        assert_eq!(run.names(), ["Jazz One", "Rock Live", "Rock One"]);
        // A file deleted: out of its folder's playlist and Local files, not the others'.
        std::fs::remove_file(b.join("j1.wav")).unwrap();
        let out = run.go(&roots);
        assert_eq!((out.gone[0].len(), out.gone[1].len(), out.gone[2].len()), (1, 0, 1));
        assert!(run.own_names(&b).is_empty());
        assert_eq!(run.names(), ["Rock Live", "Rock One"]);
        // A new file: into its folder's playlist and Local files.
        std::fs::write(b.join("j2.wav"), wav("Jazz Two", "Trio", &format!("j2{tag}"))).unwrap();
        run.go(&roots);
        assert_eq!(run.own_names(&b), ["Jazz Two"]);
        assert_eq!(run.own_names(&a), ["Rock Live"]);
        assert_eq!(run.names(), ["Jazz Two", "Rock Live", "Rock One"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_of_one_name_get_playlists_of_different_names() {
        // (Each system's own way of writing where a folder is.)
        let at = |windows: &str, others: &str| PathBuf::from(if cfg!(windows) { windows } else { others });
        let (c, d) = (at(r"C:\Users\me\Music", "/Users/me/Music"), at(r"D:\Backup\Music", "/Volumes/D/Backup/Music"));
        let flac = at(r"E:\FLAC", "/Volumes/E/FLAC");
        let all = [c.clone(), d.clone(), flac.clone()];
        assert_eq!(list_name(&flac, &all), "FLAC");
        assert_eq!(list_name(&c, &all), "Music (me)");
        assert_eq!(list_name(&d, &all), "Music (Backup)");
        // A folder above of the same name says nothing: the next one up.
        let nested = [at(r"C:\Songs\music\Music", "/Songs/music/Music"), at(r"C:\Songs\music\Backup\Music", "/Songs/music/Backup/Music")];
        assert_eq!(list_name(&nested[0], &nested), "Music (Songs)");
        // Kept twice over is still one folder: no twin.
        assert_eq!(list_name(&c, &[c.clone(), c.clone()]), "Music");
        if cfg!(windows) {
            assert_eq!(list_name(&c, &[c.clone(), PathBuf::from(r"c:\users\me\music")]), "Music");
            assert_eq!(list_name(Path::new("E:\\"), &[]), "Drive E:");
        }
    }

    #[test]
    fn a_folder_let_go_takes_its_songs_out_and_its_playlist_goes_unless_the_listener_added_to_it() {
        crate::store::test_profile();
        let song = |n: &str| Track { uri: format!("local:letgo-{n}-{}", std::process::id()), name: n.into(), ..Default::default() };
        let (only, mixed, renamed, gone) = (crate::library::create("Only"), crate::library::create("Mixed"), crate::library::create("Renamed"), crate::library::create("Deleted"));
        crate::library::add(&only.id, vec![song("a")]);
        crate::library::add(&mixed.id, vec![song("b"), song("mine")]);
        crate::library::add(&renamed.id, vec![song("c")]);
        let own = |list: &str, brought: &[Track]| OwnList { list: list.into(), brought: brought.iter().map(|t| t.uri.clone()).collect(), deleted: false };
        let mut seen = Seen::default();
        seen.own.insert(key(r"C:\Only"), own(&only.id, &[song("a")]));
        seen.own.insert(key(r"C:\Mixed"), own(&mixed.id, &[song("b")]));
        seen.own.insert(key(r"C:\Renamed"), own(&renamed.id, &[song("c")]));
        seen.own.insert(key(r"C:\Deleted"), own(&gone.id, &[]));
        // Renamed by hand: the same list, kept in step all the same.
        crate::library::rename(&renamed.id, "My own name");
        // Deleted by hand: not made again while its folder is kept.
        crate::library::delete(&gone.id);
        let lists = let_go(&mut seen, &[PathBuf::from(r"C:\Renamed"), PathBuf::from(r"C:\Deleted")]);
        let ids: Vec<Option<String>> = lists.iter().filter(|l| l.0.is_some()).map(|l| l.1.clone()).collect();
        assert_eq!(ids, [Some(renamed.id.clone())]);
        assert!(seen.own[&key(r"C:\Deleted")].deleted);
        let names: HashMap<String, String> = crate::library::playlists(&[]).into_iter().map(|c| (c.id, c.name)).collect();
        assert_eq!(names.get(&renamed.id).map(String::as_str), Some("My own name"));
        // Let go of: the list that only held its folder's songs is gone; the one the
        // listener added to stays, with only their song.
        assert!(!names.contains_key(&only.id));
        let left: Vec<String> = crate::youtube::extras(&mixed.id).into_iter().map(|t| t.name).collect();
        assert_eq!(left, ["mine"]);
        assert!(!seen.own.contains_key(&key(r"C:\Only")) && !seen.own.contains_key(&key(r"C:\Mixed")));
        crate::library::delete(&mixed.id);
        crate::library::delete(&renamed.id);
    }

    #[test]
    fn a_dropped_folder_is_kept_and_dropped_files_are_added() {
        let dir = temp("drop");
        std::fs::create_dir_all(dir.join("Album")).unwrap();
        std::fs::write(dir.join("song.mp3"), "x").unwrap();
        let (folders, files) = split_drop(vec![dir.join("song.mp3"), dir.join("Album")]);
        assert_eq!(folders, [dir.join("Album")]);
        assert_eq!(files, [dir.join("song.mp3")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two music folders of one name, on the first screen: a path too long for its row
    /// leaves out folders in the middle, never its drive, its name or where it parts
    /// from the other, so the two never look alike.
    #[test]
    fn two_folders_of_one_name_never_look_alike() {
        let measure = |s: &str| s.chars().count() as f32;
        // Fits: whole.
        assert_eq!(shown_path(r"D:\Music", &[], 40.0, measure), r"D:\Music");
        // Too long: its last folders, after its drive.
        let long = r"C:\Users\someone\OneDrive - Personal\Documents\Collection\Music";
        assert_eq!(shown_path(long, &[], 31.0, measure), r"C:\…\Documents\Collection\Music");
        assert_eq!(shown_path(long, &[], 12.0, measure), r"C:\…\Music");
        // Two of one name parting far from their end: where they part stays.
        let (old, new) = (r"C:\Users\someone\Archive\Old\Collection\Sorted\Music", r"C:\Users\someone\Archive\New\Collection\Sorted\Music");
        let (a, b) = (shown_path(old, &[new], 26.0, measure), shown_path(new, &[old], 26.0, measure));
        assert_eq!(a, r"C:\…\Old\…\Sorted\Music");
        assert_eq!(b, r"C:\…\New\…\Sorted\Music");
        assert!(measure(&a) <= 26.0);
        // On other drives, the drive tells them apart already.
        assert_eq!(shown_path(r"E:\Backup\Old\Collection\Sorted\Music", &[old], 20.0, measure), r"E:\…\Sorted\Music");
        // A network share keeps its server and share.
        assert_eq!(shown_path(r"\\nas\media\Audio\Lossless\Music", &[], 20.0, measure), r"\\nas\media\…\Music");
        // Not even its drive and name fit: cut by letters, in the middle, within the room.
        let cut = shown_path(r"C:\A very long folder name indeed", &[], 14.0, measure);
        assert!(measure(&cut) <= 14.0 && cut.starts_with("C:") && cut.ends_with("ed") && cut.contains('…'), "{cut}");
    }

    /// A folder on macOS or Linux is shown as it is written there: from the root "/",
    /// its folders parted by "/", never Windows' backslash and never without its start.
    #[test]
    fn a_path_from_the_root_keeps_its_slashes() {
        let measure = |s: &str| s.chars().count() as f32;
        assert_eq!(shown_path("/home/someone/Music", &[], 40.0, measure), "/home/someone/Music");
        let long = "/home/someone/Documents/Collection/Sorted/Music";
        assert_eq!(shown_path(long, &[], 26.0, measure), "/…/Collection/Sorted/Music");
        assert_eq!(shown_path(long, &[], 15.0, measure), "/…/Sorted/Music");
        assert_eq!(shown_path(long, &[], 9.0, measure), "/…/Music");
        // Two of one name: where they part stays, as on Windows.
        let (old, new) = ("/home/someone/Archive/Old/Collection/Sorted/Music", "/home/someone/Archive/New/Collection/Sorted/Music");
        assert_eq!(shown_path(old, &[new], 24.0, measure), "/…/Old/…/Sorted/Music");
        assert_eq!(shown_path(new, &[old], 24.0, measure), "/…/New/…/Sorted/Music");
        // A "\" in a name there is a letter like any other, not where folders part.
        assert_eq!(shown_path("/home/someone/Documents/Collection/AC\\DC", &[], 12.0, measure), "/…/AC\\DC");
        assert_eq!(path_parts("/"), ("/".to_owned(), vec![]));
    }

    /// The folders the scan passes over get no watch (Linux): nothing is heard from
    /// inside a `.git`, and the folders beside it are heard as before.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn folders_the_scan_passes_over_are_not_watched() {
        let root = crate::store::test_run().join("watch-hidden");
        let _ = std::fs::remove_dir_all(&root);
        for dir in [".git/objects", "node_modules/x", "Album/Disc 1", "kept-out"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        assert!(fd >= 0);
        assert!(watch_tree(fd, &root, &[root.join("kept-out")]));
        // How many changes are heard after `file` is made.
        let heard = |file: &str| {
            std::fs::write(root.join(file), b"x").unwrap();
            let mut ready = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut ready, 1, 300) } <= 0 {
                return 0;
            }
            let mut buf = [0u8; 4096];
            unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) }
        };
        assert_eq!(heard(".git/objects/pack"), 0, "a change inside .git was heard");
        assert_eq!(heard(".git/HEAD"), 0, "a change in .git was heard");
        assert_eq!(heard("node_modules/x/song.mp3"), 0, "a change inside node_modules was heard");
        assert_eq!(heard("kept-out/song.mp3"), 0, "a change in a folder kept out was heard");
        assert!(heard("Album/Disc 1/song.mp3") > 0, "a change in a music folder was not heard");
        assert!(heard("song.mp3") > 0, "a change in the folder itself was not heard");
        unsafe { libc::close(fd) };
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Out of watches is not for good (Linux): a tree only partly watched is tried
    /// again when a folder changes and every `WATCH_AGAIN` quiet seconds, where before
    /// it was never tried again; one watched whole only when a folder may be new.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_tree_partly_watched_is_tried_again() {
        assert!(watch_again(false, true, 0), "a new folder is not watched once the watches ran out");
        assert!(watch_again(false, false, WATCH_AGAIN) && !watch_again(false, false, WATCH_AGAIN - 1));
        assert!(watch_again(true, true, 0));
        assert!(!watch_again(true, false, 0) && !watch_again(true, false, WATCH_AGAIN * 10));
    }

    /// A file or folder whose name is not text (Linux lets a name be any bytes) is
    /// passed over: kept as text it would name no file, a song that never plays.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn a_name_that_is_not_text_is_passed_over() {
        use std::os::unix::ffi::OsStrExt;
        let root = crate::store::test_run().join("scan-not-text");
        let _ = std::fs::remove_dir_all(&root);
        let odd = |name: &[u8]| std::ffi::OsStr::from_bytes(name).to_owned();
        std::fs::create_dir_all(root.join(odd(b"caf\xe9"))).unwrap();
        std::fs::write(root.join("song.mp3"), b"x").unwrap();
        std::fs::write(root.join(odd(b"chanson \xe9t\xe9.mp3")), b"x").unwrap();
        std::fs::write(root.join(odd(b"caf\xe9")).join("inside.mp3"), b"x").unwrap();
        let mut found = Vec::new();
        files_under(&root, &[], &mut |p, _, _| found.push(p));
        assert_eq!(found, vec![root.join("song.mp3")]);
        // (Every path the scan hands on is the very one on disk, as text.)
        assert!(found.iter().all(|p| p.to_str().is_some_and(|s| Path::new(s).is_file())));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `work` on a thread of its own, given up on after a minute: a scan that went
    /// round a circle of links for ever fails its test, where it would hang the run.
    #[cfg(unix)]
    fn in_time<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || drop(tx.send(work())));
        rx.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| panic!("{what} never ended (or panicked): a circle of links followed?"))
    }

    /// Links that lead round in a circle (a folder linked from inside itself, up to the
    /// music folder, to itself, two to each other) are never followed: the scan ends,
    /// each file is found once and by its own path, and the count is the files' own.
    #[cfg(unix)]
    #[test]
    fn links_that_lead_round_in_a_circle_are_never_followed() {
        use std::os::unix::fs::symlink;
        let dir = temp("link-loop");
        let tag = std::process::id().to_string();
        std::fs::create_dir_all(dir.join("Album/Disc")).unwrap();
        std::fs::write(dir.join("Album/one.wav"), wav("Loop One", "Someone", &format!("loop-one{tag}"))).unwrap();
        std::fs::write(dir.join("Album/Disc/two.wav"), wav("Loop Two", "Someone", &format!("loop-two{tag}"))).unwrap();
        symlink(&dir, dir.join("Album/Disc/up")).unwrap();
        symlink(dir.join("Album"), dir.join("Album/again")).unwrap();
        symlink("..", dir.join("Album/Disc/parent")).unwrap();
        symlink("self", dir.join("self")).unwrap();
        symlink(dir.join("b"), dir.join("a")).unwrap();
        symlink(dir.join("a"), dir.join("b")).unwrap();
        let root = dir.clone();
        let (found, counted, names, counts, paths) = in_time("the scan", move || {
            let mut found = Vec::new();
            files_under(&root, &[], &mut |p, _, _| found.push(p));
            found.sort();
            let mut run = Run::new();
            let out = run.go(std::slice::from_ref(&root));
            // (And again, as every later time through does.)
            let again = run.go(std::slice::from_ref(&root));
            assert!(again.gone.iter().all(Vec::is_empty) && again.changed.is_empty());
            let mut paths: Vec<String> = run.seen.files.keys().cloned().collect();
            paths.sort();
            let uris: Vec<String> = run.list.iter().map(|t| t.uri.clone()).collect();
            let names = run.names();
            local::forget(&uris);
            (found, count(&root), names, out.counts, paths)
        });
        assert_eq!(found, vec![dir.join("Album/Disc/two.wav"), dir.join("Album/one.wav")]);
        assert_eq!(counted, 2);
        assert_eq!(names, ["Loop One", "Loop Two"]);
        assert_eq!(counts.get(&dir.to_string_lossy().into_owned()), Some(&2));
        assert_eq!(paths, [dir.join("Album/Disc/two.wav").to_string_lossy().into_owned(), dir.join("Album/one.wav").to_string_lossy().into_owned()], "a file was kept by a path through a link");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A link out of a music folder brings nothing in: not a folder elsewhere (linked
    /// by its whole path, or by `..`), nor a single file elsewhere, nor a file of the
    /// folder's own linked a second time. Only what is in the folder is its music,
    /// every path kept lies under it, and what the links point at is left untouched.
    #[cfg(unix)]
    #[test]
    fn a_link_out_of_a_music_folder_brings_nothing_in() {
        use std::os::unix::fs::symlink;
        let dir = temp("link-out");
        let tag = std::process::id().to_string();
        let (root, outside) = (dir.join("Music"), dir.join("Elsewhere"));
        std::fs::create_dir_all(root.join("Album")).unwrap();
        std::fs::create_dir_all(outside.join("deep")).unwrap();
        std::fs::write(root.join("Album/mine.wav"), wav("Mine", "Someone", &format!("out-mine{tag}"))).unwrap();
        std::fs::write(outside.join("secret.wav"), wav("Not Mine", "Someone", &format!("out-secret{tag}"))).unwrap();
        std::fs::write(outside.join("deep/more.wav"), wav("Nor This", "Someone", &format!("out-more{tag}"))).unwrap();
        symlink(&outside, root.join("linked")).unwrap();
        symlink("../Elsewhere", root.join("relative")).unwrap();
        symlink("../../Elsewhere/deep", root.join("Album/deeper")).unwrap();
        symlink(outside.join("secret.wav"), root.join("secret.wav")).unwrap();
        symlink("Album/mine.wav", root.join("mine-again.wav")).unwrap();
        // (The links are there, and lead where they say.)
        assert!(root.join("linked/secret.wav").is_file() && root.join("relative/deep/more.wav").is_file() && root.join("secret.wav").is_file());
        let scanned = root.clone();
        let (found, names, paths) = in_time("the scan", move || {
            let mut found = Vec::new();
            files_under(&scanned, &[], &mut |p, _, _| found.push(p));
            let mut run = Run::new();
            run.go(std::slice::from_ref(&scanned));
            let paths: Vec<String> = run.seen.files.keys().cloned().collect();
            let kept: Vec<String> = run.list.iter().filter_map(|t| local::entry(&t.uri)).map(|e| e.path).collect();
            let names = run.names();
            local::forget(&run.list.iter().map(|t| t.uri.clone()).collect::<Vec<_>>());
            (found, names, [paths, kept].concat())
        });
        assert_eq!(found, vec![root.join("Album/mine.wav")]);
        assert_eq!(count(&root), 1);
        assert_eq!(names, ["Mine"]);
        let real_root = root.canonicalize().unwrap();
        for p in &paths {
            assert!(Path::new(p).starts_with(&root), "{p} is kept, outside the music folder");
            assert!(Path::new(p).canonicalize().unwrap().starts_with(&real_root), "{p} leads out of the music folder");
        }
        // The same, watched (Linux): a change where a link leads is not heard.
        #[cfg(not(target_os = "macos"))]
        {
            let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
            assert!(fd >= 0);
            assert!(watch_tree(fd, &root, &[]));
            let heard = |file: &Path| {
                std::fs::write(file, b"x").unwrap();
                let mut ready = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                if unsafe { libc::poll(&mut ready, 1, 300) } <= 0 {
                    return 0;
                }
                let mut buf = [0u8; 4096];
                unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) }
            };
            assert_eq!(heard(&outside.join("new.mp3")), 0, "a change where a link leads was heard");
            assert_eq!(heard(&outside.join("deep/new.mp3")), 0, "a change deep where a link leads was heard");
            assert!(heard(&root.join("Album/new.mp3")) > 0, "a change in the music folder was not heard");
            unsafe { libc::close(fd) };
        }
        assert!(outside.join("secret.wav").is_file() && outside.join("deep/more.wav").is_file(), "what a link points at was touched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kept_folders_are_named_once() {
        // (As Windows and macOS name them: this was every system's rule.)
        assert!(same_folder_as(r"C:\Music\", r"c:\music", true));
        assert_eq!(key_as(r"C:\Music\", true), key_as(r"c:\music", true));
        assert!(!same_folder(r"C:\Music", r"C:\Music2"));
        assert!(same_folder(r"C:\Music\", r"C:\Music") && same_folder("/home/u/Music/", "/home/u/Music"));
        assert_eq!(ONE_CASE, cfg!(any(windows, target_os = "macos")));
    }

    /// Linux minds case: /home/u/Music and /home/u/music are two folders, each kept,
    /// each with a playlist of its own.
    #[test]
    fn folders_that_differ_in_case_are_two_where_the_disk_minds_case() {
        assert!(!same_folder_as("/home/u/Music", "/home/u/music", false));
        assert!(same_folder_as("/home/u/Music/", "/home/u/Music", false));
        assert_ne!(key_as("/home/u/Music", false), key_as("/home/u/music", false));
        assert_eq!(key_as("/home/u/Music/", false), "/home/u/Music");
        #[cfg(target_os = "linux")]
        {
            assert!(!same_folder("/home/u/Music", "/home/u/music"));
            assert_ne!(key("/home/u/Music"), key("/home/u/music"));
            let mut seen = Seen::default();
            seen.own.entry(key("/home/u/Music")).or_default().list = "one".into();
            seen.own.entry(key("/home/u/music")).or_default().list = "other".into();
            assert_eq!(seen.own.len(), 2);
        }
    }

    /// A music folder replaced by another of its name (`mv Music Music.old && mkdir
    /// Music`): what is put in the new one is heard, and what is put in the old one,
    /// wherever it went, no longer is. (inotify's watches stay on the folder they
    /// were put on; they were never put on the new one.)
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_replaced_by_another_of_its_name_is_still_heard() {
        let dir = crate::store::test_run().join("watch-replaced");
        let _ = std::fs::remove_dir_all(&dir);
        let (music, old) = (dir.join("Music"), dir.join("Music.old"));
        std::fs::create_dir_all(&music).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let live = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (root, on) = (music.to_string_lossy().into_owned(), live.clone());
        let watcher = std::thread::spawn(move || {
            hear(&root, &|| on.load(Ordering::Relaxed), &|| {
                let _ = tx.send(());
            })
        });
        // Whether anything is heard within `wait`.
        let heard = |wait: Duration| rx.recv_timeout(wait).is_ok();
        let quiet = || while heard(Duration::from_millis(1500)) {};
        // Heard once a file written in `folder` is (one a try, while the watching starts).
        let written_in = |folder: &Path, what: &str| {
            let said = (0..40).any(|n| {
                std::fs::write(folder.join(format!("{what} {n}.mp3")), b"x").unwrap();
                heard(Duration::from_millis(500))
            });
            assert!(said, "{what}: not heard");
        };
        written_in(&music, "a song in the folder");
        quiet();
        // Replaced at one stroke (the two folders change places), so that the path is
        // never seen without a folder: the watch alone says the folder went.
        let staged = dir.join("Staged");
        std::fs::create_dir(&staged).unwrap();
        let c = |p: &Path| std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str())).unwrap();
        let swapped = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, c(&music).as_ptr(), libc::AT_FDCWD, c(&staged).as_ptr(), libc::RENAME_EXCHANGE) } == 0;
        if swapped {
            assert!(heard(Duration::from_secs(10)), "the folder changing places was not heard");
            quiet();
            written_in(&music, "a song in the folder put in its place at one stroke");
            quiet();
            std::fs::write(staged.join("left behind.mp3"), b"x").unwrap();
            assert!(!heard(Duration::from_millis(1500)), "the folder put aside is still watched");
        }
        // And as a shell does it, the path without a folder for a moment.
        std::fs::rename(&music, &old).unwrap();
        std::fs::create_dir(&music).unwrap();
        assert!(heard(Duration::from_secs(10)), "the folder moving away was not heard");
        quiet();
        written_in(&music, "a song in the folder made in its place");
        quiet();
        std::fs::write(old.join("left behind.mp3"), b"x").unwrap();
        assert!(!heard(Duration::from_millis(1500)), "the folder moved away is still watched");
        // A folder under it that goes is let go of too, and the rest still heard.
        std::fs::create_dir(music.join("an album")).unwrap();
        assert!(heard(Duration::from_secs(10)));
        quiet();
        std::fs::rename(music.join("an album"), dir.join("moved out")).unwrap();
        assert!(heard(Duration::from_secs(10)));
        quiet();
        std::fs::write(dir.join("moved out").join("elsewhere.mp3"), b"x").unwrap();
        assert!(!heard(Duration::from_millis(1500)), "a folder moved out of the music folder is still watched");
        written_in(&music, "a song after all that");
        live.store(false, Ordering::Relaxed);
        watcher.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
