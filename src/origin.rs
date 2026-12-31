//! What the app itself fetched or exported, by content, kept for good (`origin.list` in
//! the settings folder): every song finished in the bank, every song saved as a file,
//! every song of a playlist exported. The phone's song copy (see `lan_index`) leaves
//! out any file on this list, wherever it was moved or renamed to, so nothing that came
//! from an online service is ever offered as one of the listener's own files.
//!
//! A file is put on the list before it is where it can be found: a saved song is
//! written under a name that is not a music file's, listed, then renamed; a bank song
//! is listed before it is marked whole; an exported song is listed from its source
//! before it is copied. A crash leaves nothing unlisted where a music folder looks.
//!
//! Each file is known by two pieces of its sound, never by its first bytes, where a
//! file header, a silent start or an intro other songs share would decide:
//! - its body: its size and the first varied 64 KB from its middle on (or else the
//!   last before it), which knows an exact copy;
//! - its tail: the last varied 64 KB before its end (and before an ID3v1 tag), without
//!   the size, which an edit of the tags at the front of a file (where MP3, FLAC and
//!   most players write them) leaves as it was.
//!
//! Varied: every 4 KB of it has many different byte values. Silence (zeros, or the
//! faint noise put over it), however long, never is, so it is passed over; a file with
//! no varied piece where one is looked for has no id there, which then matches nothing.
//! A file that matches either id is on the list. One whose tags were changed at both
//! ends (or a file re-encoded) is not recognised; nor is one exported and moved out of
//! the app's folders before this list was kept.
//!
//! The list is a line for each file, added at its end; a line cut off by a crash is
//! left out, and the whole is written again tidily now and then. On the first start it
//! is filled once from what is there: the bank, the folders songs are saved to, and the
//! playlist folders exported (but not a listener's own song an export copied, as that
//! export's own note says). Until that is done, every file waits (`Standing::Filling`).
//! A list that is there but can't be read is never taken for an empty one: then
//! nothing is offered at all (see `damaged`), until it is made again (`make_again`)
//! and kept.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// How much sound each id reads.
pub const SPAN: usize = 64 * 1024;
/// The pieces a stretch of sound is judged by.
const BLOCK: usize = 4096;
/// How many different byte values a piece needs to be varied (silence has one to a
/// few; music, compressed or not, has well over a hundred).
const VARIED: usize = 48;
/// How far a varied stretch is looked for, from the middle on and back from the end.
const LOOK: usize = 8 * 1024 * 1024;
/// The ids' make: a fingerprint kept with another make is worked out again.
pub const IDS_MADE: u32 = 2;

/// A file's two ids (either empty when the file has no varied piece there).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Ids {
    /// `IDS_MADE` once worked out.
    pub made: u32,
    pub body: String,
    pub tail: String,
}

/// Whether this stretch of sound is varied: each of its pieces (a short last one too).
fn varied(stretch: &[u8]) -> bool {
    !stretch.is_empty()
        && stretch.chunks(BLOCK).all(|piece| {
            let mut seen = [false; 256];
            piece.iter().for_each(|b| seen[*b as usize] = true);
            seen.iter().filter(|s| **s).count() >= VARIED.min(piece.len() / 4 + 1)
        })
}

/// The first varied `SPAN` of `bytes`, looked for piece by piece from its start; all of
/// it when it is shorter and varied.
fn first_varied(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() <= SPAN {
        return varied(bytes).then_some(bytes);
    }
    let mut at = 0;
    while at + SPAN <= bytes.len() {
        // (From the piece after the last quiet one on.)
        match bytes[at..at + SPAN].chunks(BLOCK).rposition(|p| !varied(p)) {
            None => return Some(&bytes[at..at + SPAN]),
            Some(quiet) => at += (quiet + 1) * BLOCK,
        }
    }
    None
}

/// The last varied `SPAN` of `bytes`, looked for piece by piece back from its end.
fn last_varied(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() <= SPAN {
        return varied(bytes).then_some(bytes);
    }
    let mut end = bytes.len();
    while end >= SPAN {
        let stretch = &bytes[end - SPAN..end];
        // (Back to the piece before the quiet one nearest the start.)
        match stretch.rchunks(BLOCK).rposition(|p| !varied(p)) {
            None => return Some(stretch),
            Some(quiet) => end -= (quiet + 1) * BLOCK,
        }
    }
    None
}

/// Where the sound ends in a file of `size` whose last bytes are `last`: before an
/// ID3v1 tag when there is one.
fn sound_end(size: u64, last: &[u8]) -> u64 {
    match last.len().checked_sub(128) {
        Some(at) if &last[at..at + 3] == b"TAG" => size - 128,
        _ => size,
    }
}

/// `len` bytes of `f` from `at` (fewer at its end).
fn read_at(f: &mut (impl Read + Seek), at: u64, len: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut out = Vec::with_capacity(len);
    f.take(len as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

fn body_id(size: u64, stretch: &[u8]) -> String {
    let h = crate::hash::fnv1a64(size.to_le_bytes().iter().chain(b"body").chain(stretch).copied());
    format!("body:{h:016x}")
}

fn tail_id(stretch: &[u8]) -> String {
    format!("tail:{:016x}", crate::hash::fnv1a64(b"tail".iter().chain(stretch).copied()))
}

/// Both ids of the file `f`, of `size` bytes. A short look first, a long one only for
/// a file with a long quiet stretch where it looks.
pub fn ids_of_file(f: &mut (impl Read + Seek), size: u64) -> Option<Ids> {
    let mut ids = Ids { made: IDS_MADE, ..Default::default() };
    let last = read_at(f, size.saturating_sub(128), 128)?;
    let end = sound_end(size, &last);
    let middle = end / 2;
    // (The body from the middle on, or else back from it; the tail back from the end.)
    let body = forward(f, middle, end)?.or(back(f, middle)?);
    ids.body = body.map(|s| body_id(size, &s)).unwrap_or_default();
    ids.tail = back(f, end)?.map(|s| tail_id(&s)).unwrap_or_default();
    Some(ids)
}

/// The first varied stretch of `f` from `at` on, before `end`.
fn forward(f: &mut (impl Read + Seek), at: u64, end: u64) -> Option<Option<Vec<u8>>> {
    for look in [8 * SPAN, LOOK + SPAN] {
        let bytes = read_at(f, at, (look as u64).min(end - at) as usize)?;
        if let Some(s) = first_varied(&bytes) {
            return Some(Some(s.to_vec()));
        }
        if bytes.len() < look {
            break;
        }
    }
    Some(None)
}

/// The last varied stretch of `f` before `end`.
fn back(f: &mut (impl Read + Seek), end: u64) -> Option<Option<Vec<u8>>> {
    for look in [8 * SPAN, LOOK + SPAN] {
        let from = end.saturating_sub(look as u64);
        let bytes = read_at(f, from, (end - from) as usize)?;
        if let Some(s) = last_varied(&bytes) {
            return Some(Some(s.to_vec()));
        }
        if from == 0 {
            break;
        }
    }
    Some(None)
}

/// Both ids of the file at `path`.
pub fn ids_of(path: &Path) -> Option<Ids> {
    let mut f = std::fs::File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    ids_of_file(&mut f, size)
}

// ---- The list.

#[derive(Default, Clone)]
struct List {
    /// Filled once from what was there when the list was first kept.
    filled: bool,
    bodies: HashSet<String>,
    tails: HashSet<String>,
}

impl List {
    fn add(&mut self, ids: &Ids) -> bool {
        let body = !ids.body.is_empty() && self.bodies.insert(ids.body.clone());
        let tail = !ids.tail.is_empty() && self.tails.insert(ids.tail.clone());
        body | tail
    }

    fn has(&self, ids: &Ids) -> bool {
        (!ids.body.is_empty() && self.bodies.contains(&ids.body)) || (!ids.tail.is_empty() && self.tails.contains(&ids.tail))
    }
}

/// One line of the file: its first says what it is; then one for each file listed, and
/// one once the first fill is done.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Line {
    #[serde(skip_serializing_if = "is_zero")]
    origin: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    b: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    t: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    filled: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

const LIST_MADE: u32 = 2;

/// What the file on disk is: its whole lines, how long they are, and whether a line
/// cut off follows them.
#[derive(Default, Clone, Copy, Debug)]
struct Disk {
    lines: usize,
    whole: u64,
    cut: bool,
}

enum State {
    Ready(List, Disk),
    /// There, but unreadable: what is noted meanwhile is kept here, never written over it.
    Damaged(List),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn file() -> PathBuf {
    crate::config::dir().join("origin.list")
}

fn set_aside() -> PathBuf {
    crate::config::dir().join("origin.damaged.list")
}

/// The list in `bytes`, None when it can't be read. A last line without its line end
/// (cut off as it was written) is left out. The file is only ever made whole, its
/// first line saying what it is (see `write_synced`): one without that line (empty, cut
/// short, zeroed by a power cut) is damaged, never a new one; so is a line of zeros, or
/// one that says nothing, among the others.
fn read_list(bytes: &[u8]) -> Option<(List, Disk)> {
    let mut list = List::default();
    let mut disk = Disk::default();
    let mut parts: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    disk.cut = !parts.pop().unwrap_or_default().is_empty();
    let mut known = false;
    for part in parts {
        disk.lines += 1;
        disk.whole += part.len() as u64 + 1;
        let text = part.trim_ascii();
        if text.is_empty() {
            continue;
        }
        let line: Line = serde_json::from_slice(text).ok()?;
        if !known {
            if line.origin != LIST_MADE {
                return None;
            }
            known = true;
            continue;
        }
        if !line.filled && line.b.is_empty() && line.t.is_empty() {
            return None;
        }
        list.filled |= line.filled;
        list.add(&Ids { made: IDS_MADE, body: line.b, tail: line.t });
    }
    known.then_some((list, disk))
}

fn load() -> State {
    match std::fs::read(file()) {
        Ok(bytes) => match read_list(&bytes) {
            Some((list, mut disk)) => {
                // (Tidied now and then: a line cut off, or many lines more than ids.)
                if disk.cut || disk.lines > list.bodies.len() + list.tails.len() + 256 {
                    if let Err(e) = write_whole(&list, &mut disk) {
                        crate::trace(&format!("origin: the list wasn't tidied ({e})"));
                    }
                }
                State::Ready(list, disk)
            }
            None => State::Damaged(List::default()),
        },
        // (None at all: the first start. But with a damaged one set aside and none in
        // its place, one being made again was cut off: still damaged.)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !set_aside().exists() => State::Ready(List::default(), Disk::default()),
        Err(_) => State::Damaged(List::default()),
    }
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut state = crate::lock(&STATE);
    f(state.get_or_insert_with(load))
}

fn text_of(line: &Line) -> String {
    serde_json::to_string(line).expect("a line is JSON") + "\n"
}

/// Writes the whole list, tidily, in one step (see `write_synced`).
fn write_whole(list: &List, disk: &mut Disk) -> std::io::Result<()> {
    let (text, lines) = whole_text(list);
    write_synced(&file(), &text)?;
    *disk = Disk { lines, whole: text.len() as u64, cut: false };
    Ok(())
}

/// The whole list as its file has it, and how many lines that is.
fn whole_text(list: &List) -> (String, usize) {
    let mut text = text_of(&Line { origin: LIST_MADE, ..Default::default() });
    let mut lines = 1;
    if list.filled {
        text += &text_of(&Line { filled: true, ..Default::default() });
        lines += 1;
    }
    for b in &list.bodies {
        text += &text_of(&Line { b: b.clone(), ..Default::default() });
        lines += 1;
    }
    for t in &list.tails {
        text += &text_of(&Line { t: t.clone(), ..Default::default() });
        lines += 1;
    }
    (text, lines)
}

/// Writes `text` to a file beside `path`, on the disk, and only then puts it in
/// `path`'s place: `path` is the old file or the new one, whole, whatever happens.
fn write_synced(path: &Path, text: &str) -> std::io::Result<()> {
    let fresh = beside(path);
    put_synced(&fresh, text)?;
    let swapped = std::fs::rename(&fresh, path);
    if swapped.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    swapped?;
    sync_folder(path);
    Ok(())
}

/// The new file written beside `path`, before it takes `path`'s place.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    path.with_file_name(name)
}

/// Writes `text` to `path` and waits until it is on the disk (gone again if not).
fn put_synced(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let put = std::fs::File::create(path).and_then(|mut f| {
        f.write_all(text.as_bytes())?;
        f.sync_all()
    });
    if put.is_err() {
        let _ = std::fs::remove_file(path);
    }
    put
}

/// Puts what was renamed in `path`'s folder on the disk too, where the system can.
fn sync_folder(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = std::fs::File::open(dir)
    {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Adds `line` at the end of the file, on the disk before it returns.
fn append(list: &List, disk: &mut Disk, line: &Line) -> std::io::Result<()> {
    if disk.lines == 0 {
        return write_whole(list, disk);
    }
    let text = text_of(line);
    let done = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).open(file())?;
        if disk.cut {
            // (A line cut off earlier goes first: never joined to this one.)
            f.set_len(disk.whole)?;
            disk.cut = false;
        }
        f.seek(SeekFrom::Start(disk.whole))?;
        f.write_all(text.as_bytes())?;
        f.sync_data()
    })();
    match done {
        Ok(()) => {
            disk.lines += 1;
            disk.whole += text.len() as u64;
        }
        // (Part of it may be there: cut off before the next.)
        Err(_) => disk.cut = true,
    }
    done
}

/// Puts these ids on the list, and keeps it, before the file they are of is anywhere a
/// music folder looks. An error when it couldn't be kept (the file is then not made).
pub fn note(ids: Ids) -> std::io::Result<()> {
    #[cfg(test)]
    if !NOTING.with(std::cell::Cell::get) {
        return Ok(());
    }
    with(|state| match state {
        State::Ready(list, disk) => {
            // (On the disk first, in memory only then: what couldn't be kept is written
            // the next time it is noted.)
            let mut with_it = list.clone();
            if !with_it.add(&ids) {
                return Ok(());
            }
            if disk.lines == 0 {
                write_whole(&with_it, disk)?;
            } else {
                append(list, disk, &Line { b: ids.body.clone(), t: ids.tail.clone(), ..Default::default() })?;
            }
            list.add(&ids);
            Ok(())
        }
        State::Damaged(list) => {
            list.add(&ids);
            Ok(())
        }
    })
}

/// Puts the file at `path` on the list.
pub fn note_file(path: &Path) -> std::io::Result<()> {
    let ids = ids_of(path).ok_or_else(|| std::io::Error::other("the file could not be read"))?;
    note(ids)
}

/// How the list stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Ready,
    /// Not filled from what is there yet: every file waits.
    Filling,
    /// There, but unreadable (and while it is made again): nothing is offered.
    Damaged,
}

pub fn standing() -> Standing {
    with(|state| match state {
        State::Ready(list, _) if list.filled => Standing::Ready,
        State::Ready(..) => Standing::Filling,
        State::Damaged(_) => Standing::Damaged,
    })
}

/// Whether a file with these ids is one the app fetched or exported. (Until the list is
/// filled, and while it is damaged, every file is: nothing is offered then.)
pub fn listed(ids: &Ids) -> bool {
    with(|state| match state {
        State::Ready(list, _) => !list.filled || list.has(ids),
        State::Damaged(_) => true,
    })
}

/// Whether the list is there but can't be read: nothing is offered then.
pub fn damaged() -> bool {
    standing() == Standing::Damaged
}

/// The folders whose files the app made, as they are now: the bank (and the one it is
/// being moved from), the folders songs are saved to, and the default one.
pub fn own_folders() -> Vec<PathBuf> {
    let cfg = crate::config::load();
    let mut all = vec![crate::youtube::bank_dir(), crate::youtube::exports_of(&cfg), crate::config::home_dir().unwrap_or_default().join("Music").join("Noobify")];
    for dir in [&cfg.bank_dir, &cfg.bank_from, &cfg.download_dir] {
        if !dir.trim().is_empty() {
            all.push(PathBuf::from(dir));
        }
    }
    if let Some(dir) = cfg.export_dir.as_ref().filter(|d| !d.trim().is_empty()) {
        all.push(PathBuf::from(dir));
    }
    all.sort();
    all.dedup();
    all
}

/// Whether a file of this name is one the list takes: a music file, or the bank's.
fn takes(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        e == "audio" || crate::local::KINDS.contains(&e.as_str())
    })
}

/// The listener's own songs an export copied into `dir`, by file name, as the export's
/// own note there says. Only what it names that way: with no note, or one that can't be
/// read, none (every file there counts as exported).
fn own_copies(dir: &Path) -> HashSet<std::ffi::OsString> {
    let Ok(text) = std::fs::read_to_string(dir.join(crate::export::MANIFEST_FILE)) else { return HashSet::new() };
    let Ok(manifest) = crate::export::parse_manifest(&text) else { return HashSet::new() };
    manifest.tracks.iter().filter(|t| t.source == "local").map(|t| std::ffi::OsString::from(&t.filename)).collect()
}

/// Every file the list takes under `dir`, however deep (to a sensible depth).
fn files_under(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let own = own_copies(dir);
    for e in read.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let path = e.path();
        if kind.is_dir() && depth > 0 {
            files_under(&path, depth - 1, out);
        } else if kind.is_file() && takes(&path) && !own.contains(&e.file_name()) {
            out.push(path);
        }
    }
}

/// How often `scan` looks the folders over again for files moved meanwhile.
const LOOKS: usize = 8;

/// The ids of everything in `folders`, read with no list held. A song may be given
/// another name or folder meanwhile (the bank's are, on its first start with the names
/// it has now, or when it is moved to another drive): so the folders are looked over
/// again until nothing in them is new and nothing went before it was read. An error
/// when they never came to rest.
fn scan(folders: &[PathBuf]) -> std::io::Result<Vec<Ids>> {
    let mut read: HashMap<PathBuf, Option<Ids>> = HashMap::new();
    for _ in 0..LOOKS {
        let mut files = Vec::new();
        for dir in folders {
            files_under(dir, 6, &mut files);
        }
        let mut at_rest = true;
        for f in files {
            if read.contains_key(&f) {
                continue;
            }
            looking(&f);
            at_rest = false;
            let ids = ids_of(&f);
            // (There but not readable: nothing the phone could be sent either.)
            if ids.is_some() || f.exists() {
                read.insert(f, ids);
            }
        }
        if at_rest {
            return Ok(read.into_values().flatten().collect());
        }
    }
    Err(std::io::Error::other("the folders kept changing"))
}

/// Called before each file is read (for the test that renames one just then).
#[cfg(test)]
pub(crate) static LOOKING: Mutex<Option<Box<dyn Fn(&Path) + Send>>> = Mutex::new(None);

fn looking(path: &Path) {
    #[cfg(test)]
    if let Some(f) = crate::lock(&LOOKING).as_ref() {
        f(path);
    }
    #[cfg(not(test))]
    let _ = path;
}

/// Held by whoever fills the list, or makes it again: one at a time.
static FILLING: Mutex<()> = Mutex::new(());

/// Called once the folders are read, before the list is kept (for the tests that look
/// at it from beside just then).
#[cfg(test)]
pub(crate) static SCANNED: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

fn scanned() {
    #[cfg(test)]
    if let Some(f) = crate::lock(&SCANNED).as_ref() {
        f();
    }
}

/// Called between setting the damaged list aside and putting the new one in its place
/// (for the test of a crash just then).
#[cfg(test)]
pub(crate) static SWAPPING: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

fn swapping() {
    #[cfg(test)]
    if let Some(f) = crate::lock(&SWAPPING).as_ref() {
        f();
    }
}

/// Fills the list once from what is there now (see the top), off the window's thread.
/// Waits for a fill already going. Until it is filled and kept, files wait; when it
/// couldn't be kept, it is tried again at the next call.
pub fn fill_once() {
    fill_from(&own_folders());
}

pub(crate) fn fill_from(folders: &[PathBuf]) {
    let _one = crate::lock(&FILLING);
    if standing() != Standing::Filling {
        return;
    }
    let found = match scan(folders) {
        Ok(found) => found,
        Err(e) => return crate::trace(&format!("origin: the list wasn't filled ({e})")),
    };
    scanned();
    with(|state| {
        let State::Ready(list, disk) = state else { return };
        let mut new = list.clone();
        found.iter().for_each(|ids| _ = new.add(ids));
        new.filled = true;
        match write_whole(&new, disk) {
            Ok(()) => *list = new,
            Err(e) => crate::trace(&format!("origin: the list wasn't kept ({e})")),
        }
    });
}

/// Fills the list, again a minute later while it couldn't be kept.
pub fn fill_until_kept() {
    loop {
        fill_once();
        if standing() != Standing::Filling {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

/// The list that can't be read is set aside (as `origin.damaged.list`) and made again
/// from what is there now. Nothing is offered until the new one is whole and kept:
/// when it couldn't be, it stays damaged, and the error says why.
pub fn make_again() -> std::io::Result<()> {
    let _one = crate::lock(&FILLING);
    if !damaged() {
        return Ok(());
    }
    let found = scan(&own_folders())?;
    scanned();
    with(|state| {
        let State::Damaged(noted) = state else { return Ok(()) };
        let mut new = List { filled: true, ..noted.clone() };
        found.iter().for_each(|ids| _ = new.add(ids));
        // (The new one whole on the disk beside the old first; then the old set aside,
        // and the new put in its place. Cut off between the two, the one set aside with
        // none in its place still reads as damaged: see `load`.)
        let (text, lines) = whole_text(&new);
        let fresh = beside(&file());
        put_synced(&fresh, &text)?;
        if let Err(e) = std::fs::rename(file(), set_aside())
            && e.kind() != std::io::ErrorKind::NotFound
        {
            let _ = std::fs::remove_file(&fresh);
            return Err(e);
        }
        swapping();
        if let Err(e) = std::fs::rename(&fresh, file()) {
            let _ = std::fs::rename(set_aside(), file());
            let _ = std::fs::remove_file(&fresh);
            return Err(e);
        }
        sync_folder(&file());
        *state = State::Ready(new, Disk { lines, whole: text.len() as u64, cut: false });
        Ok(())
    })
}

static REMAKING: AtomicBool = AtomicBool::new(false);
static REMAKE_TROUBLE: Mutex<Option<String>> = Mutex::new(None);

/// `make_again`, off the window's thread, then `then`; false (and nothing done) while
/// it is already being made again.
pub fn start_make_again(then: impl FnOnce() + Send + 'static) -> bool {
    if REMAKING.swap(true, Ordering::SeqCst) {
        return false;
    }
    *crate::lock(&REMAKE_TROUBLE) = None;
    let go = move || {
        if let Err(e) = make_again() {
            crate::trace(&format!("origin: the list wasn't made again ({e})"));
            *crate::lock(&REMAKE_TROUBLE) = Some(match e.kind() {
                std::io::ErrorKind::PermissionDenied => "The list couldn't be made again: noobify may not write in its settings folder.".to_owned(),
                std::io::ErrorKind::StorageFull => "The list couldn't be made again: the disk is full.".to_owned(),
                _ => "The list couldn't be made again. Close noobify and try once more.".to_owned(),
            });
        }
        REMAKING.store(false, Ordering::SeqCst);
        then();
    };
    if std::thread::Builder::new().name("origin-again".into()).spawn(go).is_err() {
        REMAKING.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

/// Whether it is being made again now.
pub fn remaking() -> bool {
    REMAKING.load(Ordering::SeqCst)
}

/// Why it couldn't be made again the last time, in plain words.
pub fn remake_trouble() -> Option<String> {
    crate::lock(&REMAKE_TROUBLE).clone()
}

#[cfg(test)]
pub(crate) fn reset_for_test() {
    let mut state = crate::lock(&STATE);
    *state = None;
    for path in [file(), set_aside(), beside(&file())] {
        let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir_all(&path));
    }
    let _ = std::fs::create_dir_all(crate::config::dir());
}

#[cfg(test)]
thread_local! {
    /// Whether this thread's notes are kept: only a test of the list's own (see
    /// `noting_for_test`). A test of something else that saves or exports a song
    /// leaves the one list of the tests' settings folder alone.
    static NOTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For a test of the list: this thread's notes are kept, and the list is this test's
/// alone until the guard goes.
#[cfg(test)]
pub(crate) struct Noting(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Drop for Noting {
    fn drop(&mut self) {
        NOTING.with(|n| n.set(false));
    }
}

#[cfg(test)]
pub(crate) fn noting_for_test() -> Noting {
    let one = crate::lock(&TEST_LOCK);
    NOTING.with(|n| n.set(true));
    Noting(one)
}

/// For a test: filled, but the list can't be written to (a folder where its file is).
#[cfg(test)]
pub(crate) fn unwritable_for_test() {
    filled_for_test();
    let _ = std::fs::remove_file(file());
    std::fs::create_dir_all(file().join("in the way")).unwrap();
}

/// For a test: as if filled, with nothing on the list.
#[cfg(test)]
pub(crate) fn filled_for_test() {
    reset_for_test();
    fill_from(&[]);
}

#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

/// Bytes as varied as music, the same for the same `seed`.
#[cfg(test)]
pub(crate) fn sound(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lan_index::tests::Scratch;

    const WAV_HEADER: &[u8] = b"RIFF\x24\x00\x10\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x02\x00\x80\xbb\x00\x00\x00\x65\x04\x00\x06\x00\x18\x00data\x00\x00\x10\x00";

    #[test]
    fn the_tail_id_survives_a_tag_edit_at_the_front_and_an_id3v1_change() {
        let audio = sound(1, SPAN * 3);
        let s = Scratch::new("origin-tail");
        let plain = s.file("a.mp3", &audio);
        let mut tagged = b"ID3\x04\x00\x00\x00\x00\x01\x00new title tag".to_vec();
        tagged.extend(&audio);
        let mut v1 = tagged.clone();
        v1.extend(b"TAG");
        v1.extend([b'x'; 125]);
        let tagged = s.file("b.mp3", &tagged);
        let v1 = s.file("c.mp3", &v1);
        let (a, b, c) = (ids_of(&plain).unwrap(), ids_of(&tagged).unwrap(), ids_of(&v1).unwrap());
        assert!(!a.body.is_empty() && !a.tail.is_empty());
        assert_ne!(a.body, b.body, "the body knows an exact copy only");
        assert_eq!(a.tail, b.tail);
        assert_eq!(a.tail, c.tail);
        let mut other = audio.clone();
        *other.last_mut().unwrap() ^= 1;
        assert_ne!(ids_of(&s.file("d.mp3", &other)).unwrap().tail, a.tail);
        assert_eq!(ids_of(&s.file("e.mp3", &audio)).unwrap(), a, "an exact copy");
    }

    /// The reviewer's show: a 24-bit WAV the app saved fades into a quarter second of
    /// digital silence; the listener's own WAVs ending the same way, or starting the
    /// same way, or two songs sharing their first second, are never taken for it.
    #[test]
    fn silence_a_shared_intro_or_an_equal_header_never_decides() {
        let s = Scratch::new("origin-quiet");
        let wav = |seed: u64, start: &[u8], end: &[u8]| [WAV_HEADER, start, &sound(seed, SPAN * 6), end].concat();
        let quiet = vec![0u8; 288 * 1024];
        // Faint noise over the silence (dither): a few byte values only.
        let faint: Vec<u8> = sound(9, 288 * 1024).iter().map(|b| [0u8, 1, 255][*b as usize % 3]).collect();
        let saved = wav(1, &[], &quiet);
        let ids = ids_of(&s.file("saved.wav", &saved)).unwrap();
        assert!(!ids.body.is_empty() && !ids.tail.is_empty(), "the sound before the silence is the tail");
        let mut list = List { filled: true, ..Default::default() };
        list.add(&ids);
        for (name, mine) in [("ends silent", wav(2, &[], &quiet)), ("ends in faint noise", wav(3, &[], &faint)), ("starts silent", wav(4, &quiet, &[])), ("starts and ends silent", wav(5, &quiet, &quiet))] {
            let p = s.file(&format!("{name}.wav"), &mine);
            assert!(!list.has(&ids_of(&p).unwrap()), "{name}");
        }
        // Two songs of one length sharing their whole first second (an intro, the header).
        let intro = sound(7, 192 * 1024);
        let (one, two) = (wav(10, &intro, &[]), wav(11, &intro, &[]));
        assert_eq!(one.len(), two.len());
        let mut list = List { filled: true, ..Default::default() };
        list.add(&ids_of(&s.file("one.wav", &one)).unwrap());
        assert!(!list.has(&ids_of(&s.file("two.wav", &two)).unwrap()));
        // And two of one length both starting silent.
        let mut list = List { filled: true, ..Default::default() };
        list.add(&ids_of(&s.file("three.wav", &wav(12, &quiet, &[]))).unwrap());
        assert!(!list.has(&ids_of(&s.file("four.wav", &wav(13, &quiet, &[]))).unwrap()));
        // Wholly silent files have no ids, and match nothing.
        let none = ids_of(&s.file("silent.wav", &[WAV_HEADER, &quiet].concat())).unwrap();
        assert!(none.body.is_empty() && none.tail.is_empty());
        assert!(!list.add(&none) && !list.has(&none));
        // Silence is passed over: the same song with more silence after it is still known.
        let mut list = List { filled: true, ..Default::default() };
        list.add(&ids);
        let longer = s.file("longer.wav", &[&saved[..], &quiet, &quiet].concat());
        assert!(list.has(&ids_of(&longer).unwrap()));
    }

    #[test]
    fn noted_files_are_listed_kept_and_a_damaged_list_lists_everything() {
        let _one = noting_for_test();
        filled_for_test();
        let s = Scratch::new("origin-list");
        let mine = s.file("mine.mp3", &sound(1, 9000));
        let fetched = s.file("fetched.mp3", &sound(2, 9000));
        note_file(&fetched).unwrap();
        assert!(listed(&ids_of(&fetched).unwrap()));
        assert!(!listed(&ids_of(&mine).unwrap()));
        // Kept: read again from the file.
        *crate::lock(&STATE) = None;
        assert!(listed(&ids_of(&fetched).unwrap()));
        assert!(!listed(&ids_of(&mine).unwrap()));
        // Damaged: everything counts as the app's, and the file is not written over.
        std::fs::write(file(), b"{ not json\n").unwrap();
        *crate::lock(&STATE) = None;
        assert!(damaged());
        assert!(listed(&ids_of(&mine).unwrap()));
        note_file(&mine).unwrap();
        assert_eq!(std::fs::read(file()).unwrap(), b"{ not json\n");
        // Made again: kept, and the damaged one set aside.
        make_again().unwrap();
        assert!(!damaged());
        assert_eq!(std::fs::read(set_aside()).unwrap(), b"{ not json\n");
        assert!(listed(&ids_of(&mine).unwrap()), "what was noted meanwhile is kept");
        *crate::lock(&STATE) = None;
        assert_eq!(standing(), Standing::Ready);
        assert!(listed(&ids_of(&mine).unwrap()));
        reset_for_test();
    }

    /// The reviewer's show: while the list is made again, nothing is offered until the
    /// new one is whole and kept; and when it can't be kept, it stays damaged.
    #[test]
    fn nothing_is_offered_until_the_list_made_again_is_kept() {
        let _one = noting_for_test();
        reset_for_test();
        let s = Scratch::new("origin-again");
        let mine = ids_of(&s.file("mine.mp3", &sound(1, 9000))).unwrap();
        std::fs::write(file(), b"broken\n").unwrap();
        *crate::lock(&STATE) = None;
        assert!(damaged());
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let go_rx = Mutex::new(go_rx);
        let m = mine.clone();
        *crate::lock(&SCANNED) = Some(Box::new(move || {
            // (Asked from beside the scan, with nothing held but the fill.)
            let m = m.clone();
            seen_tx.send(std::thread::spawn(move || (standing(), listed(&m))).join().unwrap()).unwrap();
            crate::lock(&go_rx).recv().unwrap();
        }));
        let again = std::thread::spawn(make_again);
        assert_eq!(seen_rx.recv().unwrap(), (Standing::Damaged, true), "after the scan, before the list is kept");
        go_tx.send(()).unwrap();
        again.join().unwrap().unwrap();
        *crate::lock(&SCANNED) = None;
        assert_eq!(standing(), Standing::Ready);
        assert!(!listed(&mine));
        // Couldn't be kept (a folder where the old one is set aside): still damaged.
        std::fs::write(file(), b"broken\n").unwrap();
        *crate::lock(&STATE) = None;
        let _ = std::fs::remove_file(set_aside());
        std::fs::create_dir_all(set_aside().join("in the way")).unwrap();
        assert!(make_again().is_err());
        assert!(damaged());
        assert!(listed(&mine));
        assert_eq!(std::fs::read(file()).unwrap(), b"broken\n", "the damaged one is where it was");
        std::fs::remove_dir_all(set_aside()).unwrap();
        reset_for_test();
    }

    /// The reviewer's show: the new list can't be written (a full disk, say). The
    /// damaged one stays where it was, so it still reads as damaged after a restart.
    /// And a crash between setting the damaged one aside and putting the new one in
    /// its place reads as damaged too, never as a first start.
    #[test]
    fn a_list_made_again_that_couldnt_be_written_leaves_the_damaged_one_in_place() {
        let _one = noting_for_test();
        reset_for_test();
        std::fs::write(file(), b"broken\n").unwrap();
        *crate::lock(&STATE) = None;
        std::fs::create_dir_all(beside(&file()).join("in the way")).unwrap();
        assert!(make_again().is_err());
        assert_eq!(std::fs::read(file()).unwrap(), b"broken\n");
        *crate::lock(&STATE) = None;
        assert_eq!(standing(), Standing::Damaged, "after a restart");
        std::fs::remove_dir_all(beside(&file())).unwrap();
        // Cut off between the two steps: how it reads from the disk just then.
        let (tx, rx) = std::sync::mpsc::channel();
        *crate::lock(&SWAPPING) = Some(Box::new(move || {
            let crashed = (file().exists(), set_aside().exists(), matches!(load(), State::Damaged(_)));
            tx.send(crashed).unwrap();
        }));
        make_again().unwrap();
        *crate::lock(&SWAPPING) = None;
        assert_eq!(rx.recv().unwrap(), (false, true, true), "none in its place, one set aside: damaged");
        assert_eq!(standing(), Standing::Ready);
        *crate::lock(&STATE) = None;
        assert_eq!(standing(), Standing::Ready, "the new one, kept");
        reset_for_test();
    }

    /// The reviewer's show: a file there without its first line, zeroed, or with a
    /// line that says nothing is damaged, and never written over; none at all is a
    /// first start, quietly filled (and so is one stopped before its first save).
    #[test]
    fn a_list_without_its_first_line_or_with_zeros_in_it_is_damaged() {
        let _one = noting_for_test();
        let head = text_of(&Line { origin: LIST_MADE, ..Default::default() });
        let entry = text_of(&Line { b: "body:1".into(), t: "tail:1".into(), ..Default::default() });
        for (what, bytes) in [
            ("empty", Vec::new()),
            ("not JSON, cut off", b"{ not json".to_vec()),
            ("zeros", b"\0\0\0\0\n".to_vec()),
            ("its first line cut off", head.as_bytes()[..head.len() - 1].to_vec()),
            ("zeros among the lines", [head.as_bytes(), b"\0\0\0\0\n", entry.as_bytes()].concat()),
            ("a line that says nothing", [head.as_bytes(), b"{}\n", entry.as_bytes()].concat()),
        ] {
            reset_for_test();
            std::fs::write(file(), &bytes).unwrap();
            *crate::lock(&STATE) = None;
            assert_eq!(standing(), Standing::Damaged, "{what}");
            assert_eq!(std::fs::read(file()).unwrap(), bytes, "{what}: not written over");
        }
        // None at all: a first start, filling, then filled and kept.
        reset_for_test();
        assert_eq!(standing(), Standing::Filling);
        fill_from(&[]);
        assert_eq!(standing(), Standing::Ready);
        // Stopped before the first save: still none (it is only ever written whole).
        reset_for_test();
        let _ = std::fs::write(beside(&file()), b"{\"origin\":2}");
        *crate::lock(&STATE) = None;
        assert_eq!(standing(), Standing::Filling, "a half-written new one beside it is not the list");
        // A whole one with blank lines and a last line cut off reads well.
        reset_for_test();
        std::fs::write(file(), [head.as_bytes(), b"\n", entry.as_bytes(), b"{\"b\":\"bo"].concat()).unwrap();
        *crate::lock(&STATE) = None;
        assert_eq!(standing(), Standing::Filling);
        assert!(!damaged());
        reset_for_test();
    }

    /// The reviewer's show: a note that couldn't be kept (a full disk, say) is kept the
    /// next time the same song is noted, not taken as known already.
    #[test]
    fn a_note_that_couldnt_be_kept_is_kept_when_noted_again() {
        let _one = noting_for_test();
        filled_for_test();
        let s = Scratch::new("origin-again-note");
        let song = s.file("song.mp3", &sound(1, 9000));
        let kept = std::fs::read(file()).unwrap();
        std::fs::remove_file(file()).unwrap();
        std::fs::create_dir_all(file().join("in the way")).unwrap();
        assert!(note_file(&song).is_err());
        std::fs::remove_dir_all(file()).unwrap();
        std::fs::write(file(), &kept).unwrap();
        note_file(&song).unwrap();
        *crate::lock(&STATE) = None;
        assert!(listed(&ids_of(&song).unwrap()), "on the disk after a restart");
        reset_for_test();
    }

    /// A second tap while the list is being made again does nothing.
    #[test]
    fn the_list_is_made_again_once_at_a_time() {
        let _one = noting_for_test();
        filled_for_test();
        let held = crate::lock(&FILLING);
        let (tx, rx) = std::sync::mpsc::channel();
        let tx2 = tx.clone();
        assert!(start_make_again(move || tx.send(1).unwrap()));
        assert!(remaking());
        assert!(!start_make_again(move || tx2.send(2).unwrap()), "already being made again");
        drop(held);
        assert_eq!(rx.recv().unwrap(), 1);
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err(), "the second never ran");
        assert!(!remaking() && remake_trouble().is_none());
        reset_for_test();
    }

    #[test]
    fn until_the_first_fill_is_kept_every_file_waits() {
        let _one = noting_for_test();
        reset_for_test();
        let s = Scratch::new("origin-first");
        let mine = ids_of(&s.file("mine.mp3", &sound(1, 9000))).unwrap();
        assert_eq!(standing(), Standing::Filling);
        assert!(listed(&mine), "nothing is the listener's own before the fill");
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let m = mine.clone();
        *crate::lock(&SCANNED) = Some(Box::new(move || {
            let m = m.clone();
            seen_tx.send(std::thread::spawn(move || (standing(), listed(&m))).join().unwrap()).unwrap();
        }));
        fill_from(&[s.0.join("none")]);
        *crate::lock(&SCANNED) = None;
        assert_eq!(seen_rx.recv().unwrap(), (Standing::Filling, true));
        assert_eq!(standing(), Standing::Ready);
        assert!(!listed(&mine));
        reset_for_test();
    }

    /// The bank gives its songs new names (`yt_...`, see `bank_place::rename_old`), or is
    /// moved to another drive, while the list is first filled: none is missed.
    #[test]
    fn a_song_renamed_or_moved_during_the_fill_is_still_listed() {
        let _one = noting_for_test();
        let s = Scratch::new("origin-renamed");
        let song = |n: u64| sound(n, 9000);
        for moved in ["bank/yt_dQw4w9WgXcQ.audio", "another/yt_dQw4w9WgXcQ.audio"] {
            reset_for_test();
            let _ = std::fs::remove_dir_all(s.0.join("bank"));
            let old = s.file("bank/dQw4w9WgXcQ.audio", &song(1));
            s.file("bank/zz.audio", &song(2));
            let new = s.0.join(moved);
            std::fs::create_dir_all(new.parent().unwrap()).unwrap();
            let (from, to) = (old.clone(), new.clone());
            // (Just as it is about to be read: listed by its old name, gone by now.)
            *crate::lock(&LOOKING) = Some(Box::new(move |f| {
                if f == from {
                    std::fs::rename(&from, &to).unwrap();
                }
            }));
            fill_from(&[s.0.join("another"), s.0.join("bank")]);
            *crate::lock(&LOOKING) = None;
            assert_eq!(standing(), Standing::Ready);
            assert!(listed(&ids_of(&new).unwrap()), "{moved}");
            std::fs::remove_file(&new).unwrap();
        }
        // Never at rest: not taken for filled, so nothing is offered, and tried again.
        reset_for_test();
        let first = s.file("bank/0.audio", &song(3));
        let at = Mutex::new((first, 0));
        *crate::lock(&LOOKING) = Some(Box::new(move |f| {
            let mut at = crate::lock(&at);
            if f == at.0 {
                let next = f.with_file_name(format!("{}.audio", at.1 + 1));
                std::fs::rename(f, &next).unwrap();
                *at = (next, at.1 + 1);
            }
        }));
        fill_from(&[s.0.join("bank")]);
        *crate::lock(&LOOKING) = None;
        assert_eq!(standing(), Standing::Filling);
        reset_for_test();
    }

    #[test]
    fn the_first_fill_takes_what_is_in_the_apps_folders() {
        let _one = noting_for_test();
        reset_for_test();
        let s = Scratch::new("origin-fill");
        let bank = s.file("bank/k1.audio", &sound(1, 9000));
        let saved = s.file("Saved/Artist - Song.mp3", &sound(2, 9000));
        let exported = s.file("Saved/Playlist/01 - x.opus", &sound(3, 9000));
        let notes = s.file("Saved/notes.txt", &sound(4, 9000));
        fill_from(&[s.0.join("bank"), s.0.join("Saved")]);
        for f in [&bank, &saved, &exported] {
            assert!(listed(&ids_of(f).unwrap()), "{}", f.display());
        }
        assert!(!listed(&ids_of(&notes).unwrap()));
        // Once: a file put there later is not taken by a second fill.
        let later = s.file("Saved/later.mp3", &sound(5, 9000));
        fill_from(&[s.0.join("Saved")]);
        assert!(!listed(&ids_of(&later).unwrap()));
        reset_for_test();
    }

    /// The reviewer's show: a playlist exported with one of the listener's own songs
    /// copied in; the fill leaves that one song out, as the export's note says, and
    /// only that one. With the note missing or broken, every song there counts.
    #[test]
    fn the_fill_leaves_out_the_listeners_own_songs_an_export_copied() {
        let _one = noting_for_test();
        let s = Scratch::new("origin-own");
        let mine = s.file("Music/mine.mp3", &sound(1, 9000));
        let mix = s.0.join("Saved/Mix");
        std::fs::create_dir_all(&mix).unwrap();
        std::fs::copy(&mine, mix.join("01 - mine.mp3")).unwrap();
        let fetched = s.file("Saved/Mix/02 - fetched.mp3", &sound(2, 9000));
        let note = |source: &str| {
            let track = |index: usize, filename: &str, source: &str| crate::export::ManifestTrack { index, filename: filename.into(), uri: String::new(), name: String::new(), artists: String::new(), album: String::new(), duration_ms: 0, source: source.into() };
            let m = crate::export::Manifest { version: 1, name: "Mix".into(), exported_at: 0, format: crate::export::Format::Original, tracks: vec![track(1, "01 - mine.mp3", source), track(2, "02 - fetched.mp3", "youtube")] };
            crate::export::render_manifest(&m).unwrap()
        };
        let path = mix.join(crate::export::MANIFEST_FILE);
        for (what, text, mine_listed) in [("noted as local", Some(note("local")), false), ("noted as fetched", Some(note("youtube")), true), ("no note", None, true), ("a broken note", Some("{ broken".to_owned()), true)] {
            reset_for_test();
            match &text {
                Some(t) => std::fs::write(&path, t).unwrap(),
                None => _ = std::fs::remove_file(&path),
            }
            fill_from(&[s.0.join("Saved")]);
            assert_eq!(listed(&ids_of(&mine).unwrap()), mine_listed, "{what}");
            assert!(listed(&ids_of(&fetched).unwrap()), "{what}");
        }
        reset_for_test();
    }

    /// One line for each song, added at the end; a last line cut off by a crash never
    /// damages the list, nor joins the next one; it is tidied when read.
    #[test]
    fn a_line_cut_off_never_damages_the_list() {
        let _one = noting_for_test();
        filled_for_test();
        let s = Scratch::new("origin-lines");
        let a = s.file("a.mp3", &sound(1, 9000));
        let b = s.file("b.mp3", &sound(2, 9000));
        let c = s.file("c.mp3", &sound(3, 9000));
        note_file(&a).unwrap();
        let before = std::fs::read(file()).unwrap();
        note_file(&b).unwrap();
        let after = std::fs::read(file()).unwrap();
        assert!(after.starts_with(&before), "added at the end, nothing written again");
        assert_eq!(after.iter().filter(|b| **b == b'\n').count(), 4, "the head, filled, a, b");
        // b's line cut off halfway, as by a crash.
        let cut = before.len() + (after.len() - before.len()) / 2;
        std::fs::write(file(), &after[..cut]).unwrap();
        *crate::lock(&STATE) = None;
        assert!(!damaged());
        assert!(listed(&ids_of(&a).unwrap()));
        assert!(!listed(&ids_of(&b).unwrap()));
        let tidied = std::fs::read(file()).unwrap();
        assert!(tidied.ends_with(b"\n") && read_list(&tidied).is_some_and(|(_, d)| !d.cut), "tidied when read");
        // Not tidied (a long cut-off line still there): the next line goes after a whole
        // one, never joined to what is left of it.
        let left = [&after[..cut], &[b'x'; 500][..]].concat();
        std::fs::write(file(), &left).unwrap();
        let (l, d) = read_list(&left).unwrap();
        assert!(d.cut);
        *crate::lock(&STATE) = Some(State::Ready(l, d));
        note_file(&c).unwrap();
        *crate::lock(&STATE) = None;
        assert!(!damaged());
        assert!(listed(&ids_of(&a).unwrap()) && listed(&ids_of(&c).unwrap()));
        assert!(!listed(&ids_of(&b).unwrap()));
        reset_for_test();
    }
}
