//! The songs the phone may copy (see `lan`): the files of the music folders the
//! listener chose, as `folders` found them, and nothing else. Never a file the app
//! itself fetched or exported (see `origin`: known by content, wherever it was moved),
//! nor one inside the app's own folders or a playlist folder it exported, nor one named
//! as the song bank names its files (`yt_...`, `sc_...`), wherever it is: those are
//! left out and counted. Each file's real place is asked of the system from its open
//! handle every time it is opened, and a file outside the music folders, reached by a
//! link that leads out of them, or that is no regular file is refused.
//!
//! Each file's SHA-256 (and its two content ids, see `origin`) is worked out once, in
//! the background at low priority, and kept (`lan-hashes.json`) by its path, size and
//! time of change, so a big library is not read again at each start; a file whose
//! SHA-256 isn't known yet is left out of the list, and counted as being prepared. Each
//! one worked out joins the list as it is, without the list being made again.

use crate::lan;
use crate::origin::Ids;
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A file of the music folders, with what is known of it.
#[derive(Clone, Default)]
pub struct Found {
    pub path: PathBuf,
    /// The song it is (`local:<id>`, see `local`): the same through renames and moves.
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    /// The cover kept for it in the app's folder, read from its tags or picked here.
    pub cover: Option<PathBuf>,
}

/// A file's SHA-256 and content ids, and the size and time it had when they were
/// worked out.
#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Hashed {
    pub size: u64,
    pub mtime_ms: u64,
    pub sha256: String,
    pub ids: Ids,
}

impl Hashed {
    /// Whether this is still the file of `size` and `mtime`, and was fully worked out
    /// (one kept before the content ids were, or with another make of them, is worked
    /// out again).
    fn fits(&self, size: u64, mtime: u64) -> bool {
        self.size == size && self.mtime_ms == mtime && !self.sha256.is_empty() && self.ids.made == crate::origin::IDS_MADE
    }
}

/// SHA-256s by the file's real path.
pub type Hashes = HashMap<String, Hashed>;

/// How the origin of a file is judged (see `origin`): whether the list can be read,
/// whether it is filled yet, and whether a file of these ids is on it.
pub struct Judge<'a> {
    pub damaged: bool,
    /// Not filled yet: every song waits (counted as preparing).
    pub filling: bool,
    pub listed: &'a (dyn Fn(&Ids) -> bool + Sync),
}

impl Judge<'_> {
    /// What the app keeps, as it is now.
    pub fn now() -> Judge<'static> {
        let standing = crate::origin::standing();
        Judge { damaged: standing == crate::origin::Standing::Damaged, filling: standing == crate::origin::Standing::Filling, listed: &crate::origin::listed }
    }
}

/// Whether paths differ only in case are one here (as `folders` judges a folder).
const ONE_CASE: bool = cfg!(any(windows, target_os = "macos"));

/// A path as compared: Windows' long-path prefixes taken off (`\\?\C:\` is `C:\`,
/// `\\?\UNC\server\share` is `\\server\share`), one kind of slash, and, where the system
/// doesn't mind case, in lower case.
fn plain(path: &Path, one_case: bool, windows: bool) -> String {
    let mut s = path.to_string_lossy().into_owned();
    if windows {
        s = s.replace('/', "\\");
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            s = format!(r"\\{rest}");
        } else if let Some(rest) = s.strip_prefix(r"\\?\") {
            s = rest.to_owned();
        }
    }
    let sep = if windows { '\\' } else { '/' };
    while s.len() > 1 && s.ends_with(sep) && !s.ends_with(&format!(":{sep}")) {
        s.pop();
    }
    if one_case { s.to_lowercase() } else { s }
}

/// Whether `path` is `root` or inside it, the letters compared as the system does.
fn inside_as(path: &Path, root: &Path, one_case: bool, windows: bool) -> bool {
    let (p, r) = (plain(path, one_case, windows), plain(root, one_case, windows));
    let sep = if windows { '\\' } else { '/' };
    p == r || (p.starts_with(&r) && (r.ends_with(sep) || p[r.len()..].starts_with(sep)))
}

fn inside(path: &Path, root: &Path) -> bool {
    inside_as(path, root, ONE_CASE, cfg!(windows))
}

/// Where songs may come from, and where they never may, each as its real path.
#[derive(Clone, Default, Debug)]
pub struct Places {
    roots: Vec<PathBuf>,
    apart: Vec<PathBuf>,
    covers: Option<PathBuf>,
}

/// `path` with every link followed, or None when it isn't there.
fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// `path` as its real path will be: every link followed as far as it is there, the rest
/// as written.
fn real_later(path: &Path) -> Option<PathBuf> {
    path.ancestors().find_map(|there| Some(real(there)?.join(path.strip_prefix(there).ok()?)))
}

impl Places {
    /// The music folders `roots`; the app's own folders `apart`; the folder covers are
    /// kept in. A music folder not there just now (a drive unplugged) is left out; an
    /// app's folder not there yet is kept as it will be, so a file there later is refused.
    pub fn new(roots: &[PathBuf], apart: &[PathBuf], covers: Option<&Path>) -> Self {
        let apart = apart.iter().flat_map(|a| [Some(a.clone()), real_later(a)]).flatten().collect();
        Self { roots: roots.iter().filter_map(|r| real(r)).collect(), apart, covers: covers.and_then(real) }
    }

    /// The listener's music folders and the app's own, as they are now.
    pub fn now() -> Self {
        let roots: Vec<PathBuf> = crate::config::load().folders.iter().map(PathBuf::from).collect();
        let mut apart = crate::origin::own_folders();
        apart.push(crate::config::dir());
        Self::new(&roots, &apart, Some(&crate::config::dir().join("local")))
    }

    fn root_of(&self, real: &Path) -> Option<&Path> {
        self.roots.iter().find(|r| inside(real, r)).map(PathBuf::as_path)
    }

    /// Whether the real path `real` is one the phone may have: inside a music folder,
    /// not inside a folder of the app's own, and not called as a song of the bank.
    pub fn allows(&self, real: &Path) -> bool {
        let banked = real.file_name().is_none_or(|n| crate::youtube::has_bank_name(&n.to_string_lossy()));
        !banked && self.root_of(real).is_some() && !self.apart.iter().any(|a| inside(real, a))
    }

    /// Whether the real path `real` is in a playlist folder the app exported (see
    /// `exported`), as asked again when a song is sent.
    pub fn in_export(&self, real: &Path) -> bool {
        self.root_of(real).is_some_and(|root| exported(real, &root.to_path_buf(), &mut HashMap::new()))
    }

    /// Whether the real path `real` is in the folder covers are kept in.
    pub fn allows_cover(&self, real: &Path) -> bool {
        self.covers.as_ref().is_some_and(|c| inside(real, c))
    }
}

/// Where an open file really is, asked of the system by its handle: what was opened is
/// what is judged, even if a folder on the way was swapped for a link meanwhile. Each
/// system gives it with every link followed already.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn path_of(file: &File, _asked: &Path) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()
}

#[cfg(target_os = "macos")]
fn path_of(file: &File, _asked: &Path) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes, ending in a NUL, into `buf`.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == -1 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0)?;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&buf[..end])))
}

#[cfg(windows)]
fn path_of(file: &File, _asked: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW};
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: the handle is the open file's; the system writes at most `buf.len()`
        // characters and says how many it needed when that isn't enough.
        let n = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle() as _, buf.as_mut_ptr(), buf.len() as u32, FILE_NAME_NORMALIZED) } as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            return Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])));
        }
        buf.resize(n + 1, 0);
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
fn path_of(_file: &File, asked: &Path) -> Option<PathBuf> {
    real(asked)
}

#[cfg(test)]
thread_local! {
    /// Called between opening a file and judging where it is (for the tests that swap a
    /// folder for a link just then). This thread's own: a test running beside it never
    /// meets it.
    pub(crate) static BETWEEN: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// The file at `path`, opened for reading, when it is a regular file the phone may
/// have (`allowed` judges where the opened handle is, once, as the system gives it).
pub fn open_checked(path: &Path, allowed: impl Fn(&Path) -> bool) -> std::io::Result<(File, Metadata)> {
    let refused = || std::io::Error::new(std::io::ErrorKind::PermissionDenied, "not a file of the music folders");
    // (Looked at before opening: opening a pipe would wait for a writer.)
    if !std::fs::metadata(path)?.is_file() {
        return Err(refused());
    }
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = open.open(path)?;
    let meta = file.metadata()?;
    let at = path_of(&file, path).ok_or_else(refused)?;
    #[cfg(test)]
    BETWEEN.with(|b| {
        if let Some(f) = b.borrow().as_ref() {
            f();
        }
    });
    if !meta.is_file() || !allowed(&at) {
        return Err(refused());
    }
    Ok((file, meta))
}

/// When a file last changed, in ms since 1970.
pub fn mtime_ms(meta: &Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

/// A song in the list (or waiting for its SHA-256).
#[derive(Clone, Debug)]
pub struct Listed {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub size: u64,
    pub sha256: String,
    pub ids: Ids,
    pub ext: String,
    pub art: Option<String>,
    /// Its cover's real path, when it has one whose SHA-256 is still to be worked out.
    cover: Option<PathBuf>,
    pub mtime_ms: u64,
    /// Its real path, never told to anyone.
    pub path: PathBuf,
}

/// The list as the phone is given it, with where each song and cover is.
#[derive(Default, Clone)]
pub struct Library {
    pub places: Places,
    pub tracks: BTreeMap<String, Listed>,
    pub arts: HashMap<String, PathBuf>,
    pub preparing: usize,
    pub unknown_origin: usize,
    pub over_limit: usize,
    /// Whether the origin list couldn't be read, so nothing is offered.
    pub origin_damaged: bool,
    /// Songs whose SHA-256 is still to be worked out, by their real path.
    waiting: HashMap<PathBuf, Listed>,
    manifest: Vec<u8>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TrackOut<'a> {
    id: &'a str,
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    duration_ms: u64,
    size_bytes: u64,
    sha256: &'a str,
    mime: &'static str,
    ext: &'a str,
    art_hash: Option<&'a str>,
    mtime: u64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestOut<'a> {
    version: u32,
    tracks: Vec<TrackOut<'a>>,
    preparing: usize,
    unknown_origin: usize,
    over_limit: usize,
}

impl Library {
    /// The manifest's exact body.
    pub fn manifest(&self) -> &[u8] {
        &self.manifest
    }

    fn make_manifest(&mut self) {
        loop {
            let tracks = self.tracks.values().map(|t| TrackOut { id: &t.id, title: &t.title, artist: &t.artist, album: &t.album, duration_ms: t.duration_ms, size_bytes: t.size, sha256: &t.sha256, mime: lan::mime(&t.ext).unwrap_or("audio/mpeg"), ext: &t.ext, art_hash: t.art.as_deref(), mtime: t.mtime_ms / 1000 }).collect();
            let out = ManifestOut { version: 1, tracks, preparing: self.preparing, unknown_origin: self.unknown_origin, over_limit: self.over_limit };
            let body = serde_json::to_vec(&out).expect("a manifest is JSON");
            // (Over the most a body may be, the highest ids give way, counted.)
            if body.len() <= lan::MOST_MANIFEST || self.tracks.is_empty() {
                self.manifest = body;
                return;
            }
            let drop = (self.tracks.len() / 10).max(1);
            for _ in 0..drop {
                self.tracks.pop_last();
            }
            self.over_limit += drop;
        }
    }

    /// Takes a song whose SHA-256 is known into the list: unless the app made it, and
    /// while there is room. Until the origin list is filled, it waits.
    fn admit(&mut self, listed: Listed, judge: &Judge) {
        if judge.filling && !judge.damaged {
            self.preparing += 1;
        } else if judge.damaged || (judge.listed)(&listed.ids) {
            self.unknown_origin += 1;
        } else if self.tracks.len() < lan::MOST_TRACKS {
            if let (Some(hash), Some(cover)) = (&listed.art, &listed.cover) {
                self.arts.insert(hash.clone(), cover.clone());
            }
            self.tracks.insert(listed.id.clone(), listed);
        } else {
            self.over_limit += 1;
        }
    }

    /// What was worked out for the file at `path` (a song waiting, or a cover): it
    /// joins the list now. The manifest is made again by `refresh`.
    pub fn worked_out(&mut self, path: &Path, h: &Hashed, judge: &Judge) {
        if let Some(mut listed) = self.waiting.remove(path) {
            self.preparing = self.preparing.saturating_sub(1);
            if h.fits(listed.size, listed.mtime_ms) {
                (listed.sha256, listed.ids) = (h.sha256.clone(), h.ids.clone());
                self.admit(listed, judge);
            }
            return;
        }
        for t in self.tracks.values_mut().filter(|t| t.cover.as_deref() == Some(path) && t.art.is_none()) {
            t.art = Some(h.sha256.clone());
            self.arts.insert(h.sha256.clone(), path.to_path_buf());
        }
        // (A song still waiting takes it too: it joins with its cover, see `admit`.)
        for t in self.waiting.values_mut().filter(|t| t.cover.as_deref() == Some(path) && t.art.is_none()) {
            t.art = Some(h.sha256.clone());
        }
    }

    pub fn refresh(&mut self) {
        self.make_manifest();
    }
}

/// The track id of a song: opaque, the same for the same song across starts.
pub fn track_id(uri: &str) -> String {
    let d = ring::digest::digest(&ring::digest::SHA256, format!("noobify-lan-v1\ntrack\n{uri}").as_bytes());
    lan::hex(&d.as_ref()[..16])
}

/// A tag's text as the manifest has it: no control characters, at most 200 characters.
fn tidy(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(200).collect::<String>().trim_end().to_owned()
}

/// Whether the file is in a playlist folder the app exported: its manifest or its
/// playlist is beside it, or in a folder above it within the music folder.
pub fn exported(real: &Path, root: &Path, seen: &mut HashMap<PathBuf, bool>) -> bool {
    for dir in real.ancestors().skip(1) {
        if !inside(dir, root) {
            break;
        }
        let marked = *seen.entry(dir.to_path_buf()).or_insert_with(|| dir.join(crate::export::MANIFEST_FILE).is_file() || dir.join(crate::export::M3U8_FILE).is_file());
        if marked {
            return true;
        }
    }
    false
}

/// The list, from the files found and what is known of them, and the files (real
/// paths) whose SHA-256 is still to be worked out. None when stopped meanwhile.
pub fn build(found: &[Found], places: Places, hashes: &Hashes, judge: &Judge, stop: &AtomicBool) -> Option<(Library, Vec<PathBuf>)> {
    let mut lib = Library { places, origin_damaged: judge.damaged, ..Default::default() };
    let mut marks = HashMap::new();
    let mut chosen: BTreeMap<String, Listed> = BTreeMap::new();
    let mut covers = Vec::new();
    for (n, f) in found.iter().enumerate() {
        if n % 256 == 0 && stop.load(Ordering::Relaxed) {
            return None;
        }
        let Some(ext) = f.path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).filter(|e| lan::mime(e).is_some()) else { continue };
        let Some(at) = real(&f.path) else { continue };
        let Some(root) = lib.places.root_of(&at).map(Path::to_path_buf) else { continue };
        if !lib.places.allows(&at) || exported(&at, &root, &mut marks) {
            lib.unknown_origin += 1;
            continue;
        }
        let Ok(meta) = std::fs::metadata(&at) else { continue };
        if !meta.is_file() {
            continue;
        }
        let id = track_id(&f.uri);
        if chosen.get(&id).is_some_and(|other| *other.path.to_string_lossy() <= *at.to_string_lossy()) {
            continue;
        }
        let title = match tidy(&f.title) {
            t if t.is_empty() => tidy(&f.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
            t => t,
        };
        let title = if title.is_empty() { "Untitled".to_owned() } else { title };
        let (size, mtime) = (meta.len(), mtime_ms(&meta));
        let known = hashes.get(&*at.to_string_lossy()).filter(|h| h.fits(size, mtime));
        let (mut art, mut cover) = (None, None);
        if let Some(c) = f.cover.as_deref().and_then(real).filter(|c| lib.places.allows_cover(c))
            && let Ok(cm) = std::fs::metadata(&c)
            && cm.is_file()
            && cm.len() <= lan::MOST_ART
        {
            match hashes.get(&*c.to_string_lossy()).filter(|h| h.size == cm.len() && h.mtime_ms == mtime_ms(&cm) && !h.sha256.is_empty()) {
                Some(h) => art = Some(h.sha256.clone()),
                None => covers.push(c.clone()),
            }
            cover = Some(c);
        }
        let listed = Listed { id: id.clone(), title, artist: tidy(&f.artist), album: tidy(&f.album), duration_ms: f.duration_ms, size, sha256: known.map(|h| h.sha256.clone()).unwrap_or_default(), ids: known.map(|h| h.ids.clone()).unwrap_or_default(), ext, art, cover, mtime_ms: mtime, path: at };
        chosen.insert(id, listed);
    }
    let mut work = Vec::new();
    for (_, listed) in chosen {
        if judge.damaged {
            // (Nothing is offered, and each file is counted, not worked out.)
            lib.unknown_origin += 1;
        } else if listed.sha256.is_empty() {
            lib.preparing += 1;
            work.push(listed.path.clone());
            lib.waiting.insert(listed.path.clone(), listed);
        } else {
            lib.admit(listed, judge);
        }
    }
    lib.make_manifest();
    if !judge.damaged {
        work.extend(covers);
    }
    work.sort();
    work.dedup();
    Some((lib, work))
}

/// How big a piece of a file is read at a time.
pub const PIECE: usize = 256 * 1024;

/// The SHA-256 and content ids of the file at `real`, read in pieces with a pause
/// between them, when it stayed the same file throughout. None when stopped, refused
/// or changed.
pub fn hash_file(real: &Path, allowed: impl Fn(&Path) -> bool, stop: &AtomicBool, pause: Duration) -> Option<Hashed> {
    let (mut file, before) = open_checked(real, allowed).ok()?;
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; PIECE];
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
        if !pause.is_zero() {
            std::thread::sleep(pause);
        }
    }
    let (size, mtime) = (before.len(), mtime_ms(&before));
    // (From the same file, opened and judged once.)
    let ids = crate::origin::ids_of_file(&mut file, size)?;
    let after = std::fs::metadata(real).ok()?;
    (after.len() == size && mtime_ms(&after) == mtime).then(|| Hashed { size, mtime_ms: mtime, sha256: lan::hex(ctx.finish().as_ref()), ids })
}

/// Lowers this thread's priority, and the priority of its reading where the system has
/// one (Windows' background mode, macOS' background class), so a long read never comes
/// before the music or the window.
pub fn lower_this_thread() {
    #[cfg(windows)]
    // SAFETY: changes only the calling thread's own priority.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
    #[cfg(target_os = "linux")]
    // SAFETY: on Linux a thread id names that one thread to setpriority.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t, 19);
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        // QOS_CLASS_BACKGROUND: the lowest class, its disk reads held back too.
        // SAFETY: changes only the calling thread's own class.
        unsafe {
            pthread_set_qos_class_self_np(0x09, 0);
        }
    }
}

// ---- Kept up to date while the function is on.

fn hashes_file() -> PathBuf {
    crate::config::dir().join("lan-hashes.json")
}

static HASHES: crate::store::Store<Hashes> = crate::store::Store::new(hashes_file, "the songs' fingerprints for the phone");
static CURRENT: Mutex<Option<Arc<Library>>> = Mutex::new(None);
/// Asked to look at the files again (a file found changed when it was asked for).
static AGAIN: AtomicBool = AtomicBool::new(false);

/// The list as it is now (empty until it was first made).
pub fn current() -> Arc<Library> {
    crate::lock(&CURRENT).clone().unwrap_or_default()
}

/// Asks for the files to be looked at again soon.
pub fn look_again() {
    AGAIN.store(true, Ordering::Relaxed);
}

/// The music folders' files, as `folders` last found them, with what `local` knows of
/// each (its songs taken once, in one go, not once a file).
fn gather() -> Vec<Found> {
    let songs = crate::local::entries();
    crate::folders::files()
        .into_iter()
        .map(|(path, known)| {
            let e = songs.get(&known.uri).cloned().unwrap_or_default();
            Found { path: PathBuf::from(path), uri: known.uri, title: e.title, artist: e.artist, album: e.album, duration_ms: e.duration_ms as u64, cover: e.cover.map(PathBuf::from) }
        })
        .collect()
}

/// Keeps the list while it runs, at low priority, until `stop`.
pub struct Indexer {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Indexer {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        let thread = std::thread::Builder::new().name("lan-index".into()).spawn(move || keep(&halt)).ok();
        Self { stop, thread }
    }
}

impl Drop for Indexer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// How often the list, as songs join it, is given out again, and the fingerprints kept.
const SHOW_EVERY: Duration = Duration::from_secs(10);
const KEEP_EVERY: Duration = Duration::from_secs(60);

fn keep(stop: &AtomicBool) {
    lower_this_thread();
    // (Until what the app made is known (see `origin`), every song waits: `Judge`.)
    let mut seen_rev = u64::MAX;
    let mut seen_standing = None;
    let mut lib: Option<Library> = None;
    let mut work: Vec<PathBuf> = Vec::new();
    let mut fresh: Vec<(String, Hashed)> = Vec::new();
    let (mut shown_at, mut kept_at) = (Instant::now(), Instant::now());
    let mut unshown = false;
    let keep_fresh = |fresh: &mut Vec<(String, Hashed)>| {
        if !fresh.is_empty() {
            HASHES.edit(|h| h.extend(fresh.drain(..)));
        }
    };
    while !stop.load(Ordering::Relaxed) {
        let judge = Judge::now();
        let rev = crate::folders::revision();
        if rev != seen_rev || AGAIN.swap(false, Ordering::Relaxed) || seen_standing != Some((judge.damaged, judge.filling)) || lib.is_none() {
            (seen_rev, seen_standing) = (rev, Some((judge.damaged, judge.filling)));
            keep_fresh(&mut fresh);
            let hashes = HASHES.read(Clone::clone);
            let Some((built, todo)) = build(&gather(), Places::now(), &hashes, &judge, stop) else { break };
            *crate::lock(&CURRENT) = Some(Arc::new(built.clone()));
            (lib, work, shown_at, unshown) = (Some(built), todo, Instant::now(), false);
        }
        match work.pop() {
            Some(path) => {
                let Some(l) = lib.as_mut() else { continue };
                let places = l.places.clone();
                let ok = |p: &Path| places.allows(p) || places.allows_cover(p);
                if let Some(h) = hash_file(&path, ok, stop, Duration::from_millis(2)) {
                    l.worked_out(&path, &h, &judge);
                    fresh.push((path.to_string_lossy().into_owned(), h));
                    unshown = true;
                } else if let Some(gone) = l.waiting.remove(&path) {
                    // (Changed while read, or refused: looked at again on the next pass.)
                    let _ = gone;
                    l.preparing = l.preparing.saturating_sub(1);
                    unshown = true;
                }
            }
            None => {
                for _ in 0..10 {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        if unshown && (work.is_empty() || shown_at.elapsed() >= SHOW_EVERY)
            && let Some(l) = lib.as_mut()
        {
            l.refresh();
            *crate::lock(&CURRENT) = Some(Arc::new(l.clone()));
            (shown_at, unshown) = (Instant::now(), false);
        }
        if !fresh.is_empty() && (work.is_empty() || kept_at.elapsed() >= KEEP_EVERY) {
            keep_fresh(&mut fresh);
            kept_at = Instant::now();
        }
    }
    keep_fresh(&mut fresh);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicU64;

    /// A folder of its own under the system's temporary folder, gone when dropped.
    pub(crate) struct Scratch(pub PathBuf);

    impl Scratch {
        pub fn new(name: &str) -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!("nb-lan-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        pub fn file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, bytes).unwrap();
            p
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn found(path: &Path, uri: &str, title: &str) -> Found {
        Found { path: path.into(), uri: uri.into(), title: title.into(), artist: "Artist".into(), album: "Album".into(), duration_ms: 1000, cover: None }
    }

    /// Nothing is the app's.
    pub(crate) fn nothing_made() -> Judge<'static> {
        Judge { damaged: false, filling: false, listed: &|_| false }
    }

    static NO_STOP: AtomicBool = AtomicBool::new(false);

    /// The list of `found` with every SHA-256 worked out, as the indexer comes to it.
    pub(crate) fn hashed_with(found: &[Found], places: &Places, judge: &Judge) -> Library {
        let mut hashes = Hashes::new();
        loop {
            let (lib, work) = build(found, places.clone(), &hashes, judge, &NO_STOP).unwrap();
            if work.is_empty() {
                return lib;
            }
            for w in work {
                let h = hash_file(&w, |p| places.allows(p) || places.allows_cover(p), &NO_STOP, Duration::ZERO).expect("hashed");
                hashes.insert(w.to_string_lossy().into_owned(), h);
            }
        }
    }

    pub(crate) fn hashed(found: &[Found], places: &Places) -> Library {
        hashed_with(found, places, &nothing_made())
    }

    fn sha(bytes: &[u8]) -> String {
        lan::hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
    }

    #[test]
    fn the_list_is_the_files_of_the_music_folders() {
        let s = Scratch::new("list");
        let music = s.0.join("Music");
        let a = s.file("Music/a.mp3", b"first song");
        let b = s.file("Music/sub/B.FLAC", b"second song, longer");
        let notes = s.file("Music/notes.txt", b"not music");
        let elsewhere = s.file("Elsewhere/c.mp3", b"not in a music folder");
        let found = vec![found(&a, "local:a", "A"), found(&b, "local:b", ""), found(&notes, "local:n", "N"), found(&elsewhere, "local:c", "C")];
        let places = Places::new(&[music], &[], None);
        let (first, work) = build(&found, places.clone(), &Hashes::new(), &nothing_made(), &NO_STOP).unwrap();
        assert_eq!((first.tracks.len(), first.preparing, work.len()), (0, 2, 2), "nothing is listed before its SHA-256 is known");
        let lib = hashed(&found, &places);
        assert_eq!(lib.tracks.len(), 2);
        let m: serde_json::Value = serde_json::from_slice(lib.manifest()).unwrap();
        assert_eq!(m["version"], 1);
        assert_eq!((m["preparing"].as_u64(), m["unknownOrigin"].as_u64(), m["overLimit"].as_u64()), (Some(0), Some(0), Some(0)));
        let tracks = m["tracks"].as_array().unwrap();
        let ids: Vec<&str> = tracks.iter().map(|t| t["id"].as_str().unwrap()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted, "ordered by id");
        for t in tracks {
            let (bytes, ext, mime) = if t["id"] == track_id("local:a") { (&b"first song"[..], "mp3", "audio/mpeg") } else { (&b"second song, longer"[..], "flac", "audio/flac") };
            assert_eq!(t["sha256"], sha(bytes));
            assert_eq!(t["sizeBytes"].as_u64(), Some(bytes.len() as u64));
            assert_eq!((t["ext"].as_str(), t["mime"].as_str()), (Some(ext), Some(mime)));
            assert!(t["artHash"].is_null());
            assert_eq!(t.as_object().unwrap().len(), 11, "every field, always");
        }
        let b_track = tracks.iter().find(|t| t["id"] == track_id("local:b")).unwrap();
        assert_eq!(b_track["title"], "B", "no title in the tags: the file's name");
        let text = String::from_utf8_lossy(lib.manifest()).into_owned();
        assert!(!text.contains(&s.0.to_string_lossy().into_owned()) && !text.contains("Music/") && !text.contains("sub"), "no path: {text}");
    }

    #[test]
    fn the_apps_own_files_are_left_out_and_counted() {
        let s = Scratch::new("own");
        let music = s.0.join("Music");
        let mine = s.file("Music/mine.mp3", b"mine");
        let bank = s.file("Music/Noobify/bank/x.opus", b"from the bank");
        let export = s.file("Music/Exported/01 - x.mp3", b"exported");
        s.file("Music/Exported/noobify-playlist.json", b"{}");
        let m3u = s.file("Music/Other/01 - y.mp3", b"exported, its manifest deleted");
        s.file("Music/Other/playlist.m3u8", b"#EXTM3U");
        let found = vec![found(&mine, "local:m", "M"), found(&bank, "local:b", "B"), found(&export, "local:e", "E"), found(&m3u, "local:y", "Y")];
        let places = Places::new(&[music.clone()], &[music.join("Noobify")], None);
        let lib = hashed(&found, &places);
        assert_eq!(lib.tracks.len(), 1);
        assert_eq!(lib.unknown_origin, 3);
    }

    /// The reviewer's way to show it: the marker deleted, or a fetched song moved out
    /// of the app's folder into the music folder. Known by its content, it stays out.
    #[test]
    fn what_the_app_made_stays_out_wherever_it_was_moved() {
        let s = Scratch::new("origin");
        let music = s.0.join("Music");
        let yt = s.file("Music/Noobify/yt.mp3", b"a song the app fetched, as a file");
        let ids = crate::origin::ids_of(&yt).unwrap();
        let moved = music.join("yt.mp3");
        std::fs::rename(&yt, &moved).unwrap();
        let exported = s.file("Music/Exported/01 - x.mp3", b"an exported song");
        let exported_ids = crate::origin::ids_of(&exported).unwrap();
        // (No marker beside it: deleted.)
        let mine = s.file("Music/mine.mp3", b"the listener's own");
        let made: HashSet<String> = [ids.body.clone(), exported_ids.tail.clone()].into();
        let judge = Judge { damaged: false, filling: false, listed: &move |i: &Ids| made.contains(&i.body) || made.contains(&i.tail) };
        let found = vec![found(&moved, "local:yt", "Y"), found(&exported, "local:x", "X"), found(&mine, "local:m", "M")];
        let places = Places::new(&[music.clone()], &[music.join("Noobify")], None);
        let lib = hashed_with(&found, &places, &judge);
        assert_eq!(lib.tracks.len(), 1, "only the listener's own");
        assert_eq!(lib.unknown_origin, 2);
        assert!(lib.tracks.contains_key(&track_id("local:m")));
        // A damaged list: nothing offered, every file counted.
        let damaged = Judge { damaged: true, filling: false, listed: &|_| true };
        let lib = hashed_with(&found, &places, &damaged);
        assert_eq!((lib.tracks.len(), lib.unknown_origin, lib.preparing), (0, 3, 0));
        // Not filled yet: the songs whose origin could still be the app's all wait.
        let filling = Judge { damaged: false, filling: true, listed: &|_| true };
        let lib = hashed_with(&found, &places, &filling);
        assert_eq!((lib.tracks.len(), lib.unknown_origin, lib.preparing), (0, 0, 3));
        let m: serde_json::Value = serde_json::from_slice(lib.manifest()).unwrap();
        assert_eq!((m["preparing"].as_u64(), m["unknownOrigin"].as_u64()), (Some(3), Some(0)));
    }

    /// A copy of the bank's files in a music folder that no list knows (from another
    /// computer, say): their names alone keep them out, counted.
    #[test]
    fn files_named_as_the_banks_are_left_out_wherever_they_are() {
        let s = Scratch::new("bank-names");
        let names = ["yt_dQw4w9WgXcQ.opus", "sub/sc_12345678.m4a", "YT_DQW4W9WGXCQ (1).mp3", "sp-4uLU6hMCjMI75M1A2tKUQC.ogg"];
        let mut files: Vec<Found> = names.iter().enumerate().map(|(i, n)| found(&s.file(&format!("Music/{n}"), n.as_bytes()), &format!("local:{i}"), "T")).collect();
        files.push(found(&s.file("Music/mine.mp3", b"mine"), "local:mine", "M"));
        let places = Places::new(&[s.0.join("Music")], &[], None);
        let lib = hashed(&files, &places);
        assert_eq!((lib.tracks.len(), lib.unknown_origin), (1, names.len()));
        assert!(lib.tracks.contains_key(&track_id("local:mine")));
        // Nor opened, were one asked for by its path.
        assert!(open_checked(&files[0].path, |p| places.allows(p)).is_err());
        // By another name through a link: the file itself is what is judged.
        #[cfg(unix)]
        {
            let link = s.0.join("Music/innocent.opus");
            std::os::unix::fs::symlink(&files[0].path, &link).unwrap();
            assert!(open_checked(&link, |p| places.allows(p)).is_err());
        }
    }

    #[test]
    fn an_apps_folder_not_there_yet_is_still_refused() {
        let s = Scratch::new("apart");
        let music = s.0.join("Music");
        std::fs::create_dir_all(&music).unwrap();
        let later = music.join("Bank later");
        let places = Places::new(&[music.clone()], &[later.clone()], None);
        let f = s.file("Music/Bank later/k.m4a", b"made after");
        assert!(!places.allows(&real(&f).unwrap()));
    }

    /// Named by another name of a folder on its way (a link, or Windows' short names), it
    /// is refused all the same.
    #[cfg(unix)]
    #[test]
    fn an_apps_folder_not_there_yet_is_refused_by_any_name() {
        let s = Scratch::new("apart-link");
        let f = s.file("Real/Music/a.mp3", b"mine");
        std::os::unix::fs::symlink(s.0.join("Real"), s.0.join("Link")).unwrap();
        let music = s.0.join("Link/Music");
        let places = Places::new(&[music.clone()], &[music.join("Bank later/deep")], None);
        let banked = s.file("Real/Music/Bank later/deep/k.m4a", b"made after");
        assert!(!places.allows(&real(&banked).unwrap()));
        assert!(places.allows(&real(&f).unwrap()), "the music beside it");
    }

    #[test]
    fn letters_are_compared_as_the_system_does() {
        let unc = Path::new(r"\\?\UNC\server\share\Noobify\a.mp3");
        let apart = Path::new(r"\\?\UNC\SERVER\Share\Noobify");
        assert!(inside_as(unc, apart, true, true), "Windows: one case, and the long-path prefix");
        assert!(inside_as(Path::new(r"\\?\C:\Users\X\Music\a.mp3"), Path::new(r"c:\users\x\music"), true, true));
        assert!(!inside_as(Path::new(r"C:\Music2\a.mp3"), Path::new(r"C:\Music"), true, true), "a folder of a longer name is not inside");
        assert!(inside_as(Path::new(r"D:\a.mp3"), Path::new(r"D:\"), true, true), "a drive's root");
        assert!(inside_as(Path::new("/Users/x/Music/A.mp3"), Path::new("/users/X/music"), true, false), "macOS");
        assert!(!inside_as(Path::new("/home/x/music/a.mp3"), Path::new("/home/x/Music"), false, false), "Linux minds case");
        assert!(inside_as(Path::new("/home/x/Music/a.mp3"), Path::new("/home/x/Music/"), false, false));
    }

    #[cfg(unix)]
    #[test]
    fn links_that_lead_out_and_odd_files_are_refused() {
        let s = Scratch::new("links");
        let music = s.0.join("Music");
        let secret = s.file("Outside/secret.mp3", b"not yours to copy");
        s.file("Music/real.mp3", b"real");
        std::os::unix::fs::symlink(&secret, music.join("link.mp3")).unwrap();
        std::os::unix::fs::symlink(s.0.join("Outside"), music.join("dirlink")).unwrap();
        std::os::unix::fs::symlink(music.join("real.mp3"), music.join("inside-link.mp3")).unwrap();
        let fifo = music.join("pipe.mp3");
        let c = std::ffi::CString::new(fifo.to_string_lossy().as_bytes()).unwrap();
        // SAFETY: a plain mkfifo of a path in the test's own folder.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let places = Places::new(&[music.clone()], &[], None);
        let ok = |p: &Path| places.allows(p);
        assert!(open_checked(&music.join("link.mp3"), ok).is_err(), "a link to a file outside");
        assert!(open_checked(&music.join("dirlink/secret.mp3"), ok).is_err(), "a link to a folder outside");
        assert!(open_checked(&music.join("../Outside/secret.mp3"), ok).is_err(), "..");
        assert!(open_checked(&fifo, ok).is_err(), "a pipe, refused without waiting");
        assert!(open_checked(&music, ok).is_err(), "a folder");
        assert!(open_checked(&music.join("real.mp3"), ok).is_ok());
        assert!(open_checked(&music.join("inside-link.mp3"), ok).is_ok(), "a link that stays inside");
        let found = vec![found(&music.join("link.mp3"), "local:l", "L"), found(&music.join("dirlink/secret.mp3"), "local:d", "D"), found(&fifo, "local:p", "P"), found(&music.join("real.mp3"), "local:r", "R")];
        let lib = hashed(&found, &places);
        assert_eq!(lib.tracks.len(), 1, "only the real file");
    }

    /// The reviewer's way to show it: once the outside file is open, its folder is
    /// swapped for a link into the music folder before its place is judged. The open
    /// handle is still the outside file, and it is refused.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_swapped_for_a_link_after_opening_is_not_followed() {
        let s = Scratch::new("swap");
        let music = s.0.join("Music");
        let outside = s.0.join("Outside");
        let secret = s.file("Outside/secret.mp3", b"not yours to copy");
        s.file("Music/secret.mp3", b"a file of the same name inside");
        let (o, moved, m) = (outside.clone(), s.0.join("Outside-moved"), music.clone());
        BETWEEN.with(|b| *b.borrow_mut() = Some(Box::new(move || {
            std::fs::rename(&o, &moved).unwrap();
            std::os::unix::fs::symlink(&m, &o).unwrap();
        })));
        let places = Places::new(&[music.clone()], &[], None);
        let got = open_checked(&secret, |p| places.allows(p));
        BETWEEN.with(|b| *b.borrow_mut() = None);
        assert!(got.is_err(), "the outside file was taken for the music folder's");
    }

    #[test]
    fn a_hash_is_kept_by_path_size_and_time() {
        let s = Scratch::new("keep");
        let music = s.0.join("Music");
        let a = s.file("Music/a.mp3", b"version one");
        let places = Places::new(&[music], &[], None);
        let found = vec![found(&a, "local:a", "A")];
        let (_, work) = build(&found, places.clone(), &Hashes::new(), &nothing_made(), &NO_STOP).unwrap();
        let h = hash_file(&work[0], |p| places.allows(p), &NO_STOP, Duration::ZERO).unwrap();
        assert_eq!(h.ids, crate::origin::ids_of(&a).unwrap(), "the content ids, as `origin` makes them");
        let mut hashes = Hashes::new();
        hashes.insert(work[0].to_string_lossy().into_owned(), h.clone());
        let (lib, again) = build(&found, places.clone(), &hashes, &nothing_made(), &NO_STOP).unwrap();
        assert!(again.is_empty(), "known: not read again");
        assert_eq!(lib.tracks.len(), 1);
        // One kept before the content ids were is worked out again.
        hashes.insert(work[0].to_string_lossy().into_owned(), Hashed { ids: Ids::default(), ..h });
        assert_eq!(build(&found, places.clone(), &hashes, &nothing_made(), &NO_STOP).unwrap().1.len(), 1);
        // Changed: its SHA-256 is worked out again.
        std::fs::write(&a, b"version two, another size").unwrap();
        let (lib, again) = build(&found, places, &hashes, &nothing_made(), &NO_STOP).unwrap();
        assert_eq!((lib.tracks.len(), lib.preparing, again.len()), (0, 1, 1));
    }

    #[test]
    fn a_song_worked_out_joins_the_list_without_it_being_made_again() {
        let s = Scratch::new("join");
        let a = s.file("Music/a.mp3", b"a song");
        let places = Places::new(&[s.0.join("Music")], &[], None);
        let (mut lib, work) = build(&[found(&a, "local:a", "A")], places.clone(), &Hashes::new(), &nothing_made(), &NO_STOP).unwrap();
        let h = hash_file(&work[0], |p| places.allows(p), &NO_STOP, Duration::ZERO).unwrap();
        lib.worked_out(&work[0], &h, &nothing_made());
        lib.refresh();
        assert_eq!((lib.tracks.len(), lib.preparing), (1, 0));
        let m: serde_json::Value = serde_json::from_slice(lib.manifest()).unwrap();
        assert_eq!(m["tracks"][0]["sha256"], sha(b"a song"));
        // One the app made, worked out, is counted instead.
        let (mut lib, _) = build(&[found(&a, "local:a", "A")], places, &Hashes::new(), &nothing_made(), &NO_STOP).unwrap();
        lib.worked_out(&work[0], &h, &Judge { damaged: false, filling: false, listed: &|_| true });
        assert_eq!((lib.tracks.len(), lib.unknown_origin), (0, 1));
    }

    #[test]
    fn a_stopped_build_and_hash_give_nothing() {
        let s = Scratch::new("stop");
        let a = s.file("Music/a.mp3", &[7u8; PIECE * 3]);
        let places = Places::new(&[s.0.join("Music")], &[], None);
        let stop = AtomicBool::new(true);
        assert!(hash_file(&a, |p| places.allows(p), &stop, Duration::ZERO).is_none());
        assert!(build(&[found(&a, "local:a", "A")], places, &Hashes::new(), &nothing_made(), &stop).is_none());
    }

    #[test]
    fn covers_are_listed_by_their_hash() {
        let s = Scratch::new("art");
        let a = s.file("Music/a.mp3", b"song");
        let cover = s.file("Covers/a.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]);
        let outside = s.file("Music/b.mp3", b"song b");
        let mut fa = found(&a, "local:a", "A");
        fa.cover = Some(cover.clone());
        let mut fb = found(&outside, "local:b", "B");
        fb.cover = Some(outside.clone());
        let places = Places::new(&[s.0.join("Music")], &[], Some(&s.0.join("Covers")));
        let lib = hashed(&[fa, fb], &places);
        let art = lib.tracks[&track_id("local:a")].art.clone().unwrap();
        assert_eq!(art, sha(&[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]));
        assert_eq!(lib.arts.get(&art), Some(&real(&cover).unwrap()));
        assert_eq!(lib.tracks[&track_id("local:b")].art, None, "a cover outside the covers' folder is not one");
    }

    /// A cover worked out before its song: the song joins with it.
    #[test]
    fn a_cover_worked_out_before_its_song_is_kept_for_it() {
        let s = Scratch::new("art-first");
        let a = s.file("Music/a.mp3", b"song");
        let cover = s.file("Covers/a.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 4, 5, 6]);
        let mut fa = found(&a, "local:a", "A");
        fa.cover = Some(cover.clone());
        let places = Places::new(&[s.0.join("Music")], &[], Some(&s.0.join("Covers")));
        let (mut lib, work) = build(&[fa], places.clone(), &Hashes::new(), &nothing_made(), &NO_STOP).unwrap();
        let (cover_at, song_at) = (real(&cover).unwrap(), real(&a).unwrap());
        assert!(work.contains(&cover_at) && work.contains(&song_at));
        let ok = |p: &Path| places.allows(p) || places.allows_cover(p);
        lib.worked_out(&cover_at, &hash_file(&cover_at, ok, &NO_STOP, Duration::ZERO).unwrap(), &nothing_made());
        lib.worked_out(&song_at, &hash_file(&song_at, ok, &NO_STOP, Duration::ZERO).unwrap(), &nothing_made());
        let art = sha(&[0xFF, 0xD8, 0xFF, 0xE0, 4, 5, 6]);
        assert_eq!(lib.tracks[&track_id("local:a")].art.as_deref(), Some(art.as_str()));
        assert_eq!(lib.arts.get(&art), Some(&cover_at));
    }

    /// A made-up library of 50 000 small files (NOOBIFY_LAN_BENCH=1): how long one
    /// whole build takes, how long the window waits on the list meanwhile, how long
    /// the songs' entries are held, and how soon a build stops when noobify closes.
    #[test]
    fn bench_a_library_of_fifty_thousand_files() {
        if std::env::var_os("NOOBIFY_LAN_BENCH").is_none() {
            return;
        }
        const N: usize = 50_000;
        let s = Scratch::new("bench");
        let music = s.0.join("Music");
        let mut found_all = Vec::with_capacity(N);
        let mut hashes = Hashes::new();
        let mut entries: HashMap<String, crate::local::Entry> = HashMap::new();
        for i in 0..N {
            let p = s.file(&format!("Music/{:03}/{i:06}.mp3", i % 500), format!("song {i}").as_bytes());
            let real_p = real(&p).unwrap();
            let meta = std::fs::metadata(&real_p).unwrap();
            hashes.insert(real_p.to_string_lossy().into_owned(), Hashed { size: meta.len(), mtime_ms: mtime_ms(&meta), sha256: sha(format!("song {i}").as_bytes()), ids: Ids { made: crate::origin::IDS_MADE, body: format!("b{i}"), tail: format!("t{i}") } });
            entries.insert(format!("local:{i}"), crate::local::Entry { path: p.to_string_lossy().into_owned(), title: format!("Song {i}"), artist: "Artist".into(), album: "Album".into(), ..Default::default() });
            found_all.push(found(&p, &format!("local:{i}"), &format!("Song {i}")));
        }
        let held = Instant::now();
        let copy = Mutex::new(entries);
        let snapshot = crate::lock(&copy).clone();
        let held = held.elapsed();
        drop(snapshot);
        let places = Places::new(&[music.clone()], &[], None);
        let shared: Mutex<Option<Arc<Library>>> = Mutex::new(None);
        let done = AtomicBool::new(false);
        let (built, waited) = std::thread::scope(|sc| {
            let builder = sc.spawn(|| {
                let t = Instant::now();
                let (lib, work) = build(&found_all, places.clone(), &hashes, &nothing_made(), &NO_STOP).unwrap();
                let took = t.elapsed();
                assert_eq!((lib.tracks.len(), work.len()), (N, 0));
                *crate::lock(&shared) = Some(Arc::new(lib));
                done.store(true, Ordering::SeqCst);
                took
            });
            // The window, meanwhile, asks for the list each frame.
            let mut worst = Duration::ZERO;
            while !done.load(Ordering::SeqCst) {
                let t = Instant::now();
                let _ = crate::lock(&shared).clone();
                worst = worst.max(t.elapsed());
                std::thread::sleep(Duration::from_millis(16));
            }
            (builder.join().unwrap(), worst)
        });
        let lib = crate::lock(&shared).clone().unwrap();
        let t = Instant::now();
        let mut l = (*lib).clone();
        l.refresh();
        let manifest = t.elapsed();
        let stop = AtomicBool::new(false);
        let closed = std::thread::scope(|sc| {
            let h = sc.spawn(|| build(&found_all, places.clone(), &hashes, &nothing_made(), &stop));
            std::thread::sleep(Duration::from_millis(200));
            let t = Instant::now();
            stop.store(true, Ordering::SeqCst);
            let got = h.join().unwrap();
            assert!(got.is_none(), "stopped");
            t.elapsed()
        });
        println!("lan bench, {N} files: build {built:?}; window waited at most {waited:?}; songs' entries held {held:?}; manifest made again {manifest:?} ({} bytes); a build stopped within {closed:?}", l.manifest().len());
    }
}
