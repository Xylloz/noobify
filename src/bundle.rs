//! A playlist in one file, `<name>.noobify`: its list, and the listener's own music files
//! that are in it. Made and read here, between two people; it is never sent anywhere by
//! noobify, and no server has a part in it.
//!
//! ```text
//! MAGIC     8 bytes
//! version   u32, little-endian (VERSION)
//! length    u32, little-endian: of the list
//! list      JSON: title, songs [{t, a, al, d, u | f: kind, n: bytes, c: cover}], covers [bytes]
//! sha256    of all the above
//! covers    each: its bytes, then their sha256
//! files     each, in the songs' order: its bytes, then their sha256
//! END       8 bytes, and nothing after
//! ```
//!
//! Nothing in it names a file or a folder: where each song goes and what it is called is
//! made up by the one who opens it, from the song's title as any other words from outside
//! (`export::sanitize_component`). So there is no path to lead out of the folder, no link
//! and no device's name to write to. It isn't packed (sound doesn't pack), so it can't
//! unfold into more than it is: what it says it holds must be its own length.
//!
//! Both ways it is read and written a part at a time, never whole in memory. What is
//! being made is in a file or folder of its own beside the place it goes, taken there by
//! one rename once all of it is right, and deleted when anything isn't.
//!
//! A file goes in without its tags and all else its tools wrote into it (see
//! `bundle_clean`); the list says no more of a song than its title, artist, album and
//! length. Who made a bundle may not have cleaned anything: so it is cleaned once more,
//! the same way, as it is taken out, and only what comes of that is ever written.

use crate::api::Track;
use crate::bundle_clean::{self as clean, Kind, Words};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const EXT: &str = "noobify";
/// (As PNG's: the eighth bit, and line ends that a transfer as text would change.)
const MAGIC: [u8; 8] = *b"\x8aNBFY\r\n\x1a";
const END: [u8; 8] = *b"NBFY.end";
const VERSION: u32 = 1;

const MOST_SONGS: usize = 2000;
const MOST_LIST: u32 = 4 * 1024 * 1024;
const MOST_COVER: u64 = 1024 * 1024;
const MOST_FILE: u64 = 2 * 1024 * 1024 * 1024;
const MOST_ALL: u64 = 20 * 1024 * 1024 * 1024;
const MOST_WORDS: usize = 200;
/// Left free on the drive a bundle is made or opened on.
const SPARE: u64 = 200 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    Cancelled,
    /// The drive has no room for it.
    Full,
    /// Not a bundle at all.
    NotOne,
    /// Made by a newer noobify, in a way this one doesn't know.
    Newer,
    /// Cut short, changed on its way, or made to harm.
    Broken(&'static str),
    /// More than is taken in one.
    TooMuch,
    /// One of the files changed or went while it was being put in.
    Changed(String),
    Drive(String),
}

impl Fault {
    /// For people: what happened, and what they can do.
    pub fn said(&self) -> String {
        match self {
            Fault::Cancelled => "Stopped. Nothing was kept".to_owned(),
            Fault::Full => "There isn't enough free space on this drive. Nothing was kept".to_owned(),
            Fault::NotOne => "That isn't a noobify playlist file".to_owned(),
            Fault::Newer => "This playlist was made by a newer noobify. Update noobify to open it".to_owned(),
            Fault::Broken(_) => "This playlist file is damaged or incomplete, so nothing was added. Ask for it to be sent again".to_owned(),
            Fault::TooMuch => format!("That is too much for one file: at most {MOST_SONGS} songs and {} GB", MOST_ALL >> 30),
            Fault::Changed(title) => format!("\u{201c}{title}\u{201d} changed while it was being added. Try again"),
            Fault::Drive(why) => format!("The file couldn't be read or written ({why}). Nothing was kept"),
        }
    }
}

impl From<io::Error> for Fault {
    fn from(e: io::Error) -> Fault {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Fault::Full,
            io::ErrorKind::UnexpectedEof => Fault::Broken("cut short"),
            // (Without where: a path names its owner.)
            kind => Fault::Drive(kind.to_string()),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct List {
    title: String,
    #[serde(deserialize_with = "some")]
    songs: Vec<Song>,
    #[serde(deserialize_with = "some")]
    covers: Vec<u64>,
}

/// A list read no further than one past what is taken: that there are more is enough to
/// know, and a few letters each in the file would be a hundred times that in memory.
fn some<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    struct Some<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Some<T> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            let mut all = Vec::new();
            while all.len() <= MOST_SONGS {
                match seq.next_element()? {
                    Option::Some(one) => all.push(one),
                    None => return Ok(all),
                }
            }
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(all)
        }
    }
    from.deserialize_seq(Some(std::marker::PhantomData))
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Song {
    t: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    a: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    al: String,
    #[serde(skip_serializing_if = "none")]
    d: u64,
    /// Where it plays from, for one that isn't a file.
    #[serde(skip_serializing_if = "String::is_empty")]
    u: String,
    /// The kind of file it is, and how many bytes of it are in here.
    #[serde(skip_serializing_if = "String::is_empty")]
    f: String,
    #[serde(skip_serializing_if = "none")]
    n: u64,
    /// Which of the covers is its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    c: Option<usize>,
}

fn none(n: &u64) -> bool {
    *n == 0
}

fn words(text: &str) -> String {
    crate::along::clean(text, MOST_WORDS)
}

/// One of the listener's own files, as it is here.
pub struct Own {
    pub path: PathBuf,
    /// Its cover, as noobify keeps it: a picture it made itself.
    pub cover: Option<PathBuf>,
}

/// What a bundle of a list would hold.
pub struct Look {
    list: List,
    /// The files that go in, with what each is listed as, and the covers.
    files: Vec<(usize, PathBuf)>,
    covers: Vec<PathBuf>,
    pub bytes: u64,
    /// How many songs play from the internet, and how many are named only: no file of a
    /// kind that is taken, gone, or locked.
    pub streamed: usize,
    pub named: usize,
}

impl Look {
    pub fn files(&self) -> usize {
        self.files.len()
    }

    pub fn songs(&self) -> usize {
        self.list.songs.len()
    }

    pub fn name(&self) -> String {
        format!("{}.{EXT}", crate::export::sanitize_folder_name(&self.list.title))
    }
}

/// Looks at each of the list's files: whether it goes in, and how large it is without
/// its tags. `own`: where one of the listener's songs is. `go`: asked before each song,
/// with how many are done.
pub fn look(title: &str, tracks: &[Track], own: impl Fn(&str) -> Option<Own>, mut go: impl FnMut(usize) -> bool) -> Result<Look, Fault> {
    if tracks.len() > MOST_SONGS {
        return Err(Fault::TooMuch);
    }
    let mut out = Look { list: List { title: words(title.trim_matches('"')), ..Default::default() }, files: Vec::new(), covers: Vec::new(), bytes: 0, streamed: 0, named: 0 };
    let mut covers: std::collections::HashMap<PathBuf, usize> = Default::default();
    for (i, t) in tracks.iter().enumerate() {
        if !go(i) {
            return Err(Fault::Cancelled);
        }
        let mut song = Song { t: words(&t.name), a: words(&t.artists), al: words(&t.album), d: t.duration_ms.into(), ..Default::default() };
        if song.t.is_empty() {
            continue;
        }
        if !crate::share::own_file(&t.uri) {
            if crate::link::linkable(&t.uri) {
                song.u = t.uri.clone();
            }
            out.streamed += 1;
            out.list.songs.push(song);
            continue;
        }
        let here = own(&t.uri).and_then(|o| Some((clean_size(&o.path, &song)?, o)));
        match here {
            Some(((kind, bytes), o)) if bytes <= MOST_FILE => {
                (song.f, song.n) = (kind.ext().to_owned(), bytes);
                out.bytes += bytes;
                out.files.push((out.list.songs.len(), o.path));
                if let Some(cover) = o.cover {
                    song.c = match covers.get(&cover) {
                        Some(n) => Some(*n),
                        None => picture(&cover).map(|bytes| {
                            let n = out.covers.len();
                            (out.bytes, out.list.covers) = (out.bytes + bytes, [std::mem::take(&mut out.list.covers), vec![bytes]].concat());
                            covers.insert(cover.clone(), n);
                            out.covers.push(cover);
                            n
                        }),
                    };
                }
            }
            _ => out.named += 1,
        }
        out.list.songs.push(song);
    }
    if out.bytes > MOST_ALL { Err(Fault::TooMuch) } else { Ok(out) }
}

fn words_of(song: &Song) -> Words<'_> {
    Words { title: &song.t, artist: &song.a, album: &song.al }
}

fn clean_size(path: &Path, song: &Song) -> Option<(Kind, u64)> {
    let mut from = BufReader::new(File::open(path).ok()?);
    let plan = clean::plan(&mut from, words_of(song)).ok()?;
    Some((plan.kind, plan.bytes()))
}

/// How large a cover is, when it is one to send: a small JPEG, and nothing else in it.
fn picture(path: &Path) -> Option<u64> {
    let mut head = [0u8; 3];
    let mut f = File::open(path).ok()?;
    f.read_exact(&mut head).ok()?;
    let bytes = f.metadata().ok()?.len();
    (head == [0xFF, 0xD8, 0xFF] && bytes <= MOST_COVER).then_some(bytes)
}

/// Writes through to `to`, reckoning what went by.
struct Summed<W> {
    to: W,
    sum: Sha256,
}

impl<W: Write> Summed<W> {
    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.sum.update(b);
        self.to.write_all(b)
    }

    /// Closes what was put since the last time with its sum.
    fn seal(&mut self) -> io::Result<()> {
        let sum = self.sum.finalize_reset();
        self.to.write_all(&sum)
    }
}

/// Writes the bundle to `to`. `go`: asked before each part, with how many bytes of the
/// songs are in; false stops it.
fn write(look: &Look, to: impl Write, mut go: impl FnMut(u64) -> bool) -> Result<(), Fault> {
    let mut out = Summed { to, sum: Sha256::new() };
    let list = serde_json::to_vec(&look.list).map_err(|_| Fault::Broken("list"))?;
    let length = u32::try_from(list.len()).ok().filter(|n| *n <= MOST_LIST).ok_or(Fault::TooMuch)?;
    out.put(&MAGIC)?;
    out.put(&VERSION.to_le_bytes())?;
    out.put(&length.to_le_bytes())?;
    out.put(&list)?;
    out.seal()?;
    let mut done = 0;
    for (path, bytes) in look.covers.iter().zip(&look.list.covers) {
        let mut cover = Vec::new();
        File::open(path)?.take(MOST_COVER + 1).read_to_end(&mut cover)?;
        if cover.len() as u64 != *bytes {
            return Err(Fault::Changed("A cover".to_owned()));
        }
        done += bytes;
        if !go(done) {
            return Err(Fault::Cancelled);
        }
        out.put(&cover)?;
        out.seal()?;
    }
    for (i, path) in &look.files {
        let song = &look.list.songs[*i];
        let changed = || Fault::Changed(song.t.clone());
        let mut from = BufReader::with_capacity(256 * 1024, File::open(path).map_err(|_| changed())?);
        // (Walked again: what was looked at may have been changed since, and its plan
        // isn't kept for every song at once.)
        let plan = clean::plan(&mut from, words_of(song)).map_err(|_| changed())?;
        if plan.bytes() != song.n || plan.kind.ext() != song.f {
            return Err(changed());
        }
        let whole = plan.copy(&mut from, |b| out.put(b), false, |n| { done += n; go(done) })?;
        if !whole {
            return Err(Fault::Cancelled);
        }
        out.seal()?;
    }
    out.to.write_all(&END)?;
    out.to.flush()?;
    Ok(())
}

/// Whether `path` uses a Windows reserved device name (`CON`, `NUL`, `COM1`, ...) or an
/// NTFS alternate data stream (`x.noobify:s.noobify`). Checked before opening or saving
/// a playlist file so nothing hangs on a device, writes to an alternate stream, or
/// leaves a stray empty host file behind.
pub(crate) fn bad_file_name(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::Component;
        path.components().any(|c| match c {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                s.contains(':') || crate::export::is_windows_reserved(s.split('.').next().unwrap_or(""))
            }
            _ => false,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Makes the bundle at `at` (picked by the listener, who was asked before another file
/// there is replaced). It is made beside it and takes its place once whole.
pub fn save(look: &Look, at: &Path, free: Option<u64>, go: impl FnMut(u64) -> bool) -> Result<(), Fault> {
    if bad_file_name(at) {
        return Err(Fault::Drive("invalid file name".into()));
    }
    if free.is_some_and(|free| free < look.bytes + SPARE) {
        return Err(Fault::Full);
    }
    let part = beside(at);
    let made = (|| {
        let file = OpenOptions::new().write(true).create_new(true).open(&part)?;
        let mut to = BufWriter::with_capacity(1024 * 1024, file);
        write(look, &mut to, go)?;
        to.into_inner().map_err(|e| Fault::from(e.into_error()))?.sync_all()?;
        crate::export::replace_file(&part, at)?;
        Ok(())
    })();
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made
}

/// A name for what is still being made, that nothing has yet.
fn beside(at: &Path) -> PathBuf {
    let mut name = at.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.part", unlike()));
    at.with_file_name(name)
}

fn unlike() -> String {
    let mut b = [0u8; 8];
    let _ = getrandom::getrandom(&mut b);
    b.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- Opening one

/// A bundle as it opened.
pub struct Opened {
    pub title: String,
    /// Its songs, in their order.
    pub songs: Vec<Found>,
    /// The folder its new files are in, if any were new.
    #[cfg_attr(not(test), allow(dead_code))]
    pub folder: Option<PathBuf>,
    /// Where its covers wait to be kept: gone with this.
    _covers: Scrap,
}

/// A folder that is gone when this is, with all in it.
struct Scrap(PathBuf);

impl Drop for Scrap {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The part of a file from `start`, `len` long, as a file of its own.
struct Part<'a, R> {
    from: &'a mut R,
    start: u64,
    len: u64,
    at: u64,
}

impl<R: Read + Seek> Read for Part<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let most = b.len().min(usize::try_from(self.len.saturating_sub(self.at)).unwrap_or(usize::MAX));
        let n = self.from.read(&mut b[..most])?;
        self.at += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for Part<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let to = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = to.filter(|n| *n <= self.len).ok_or(io::ErrorKind::InvalidInput)?;
        self.from.seek(SeekFrom::Start(self.start + self.at))?;
        Ok(self.at)
    }
}

/// A song of a bundle, here.
pub enum Found {
    /// Not a file: where it plays from, or by its name alone.
    Streamed(Track),
    /// A file put in the folder now, what the list says of it, and where its cover is.
    New { path: PathBuf, says: Track, cover: Option<PathBuf> },
    /// One the listener had already: left as it is.
    Had(Track),
}

/// What a bundle says it holds, read without taking anything of it.
pub struct Says {
    list: List,
    pub bytes: u64,
}

impl Says {
    pub fn title(&self) -> &str {
        &self.list.title
    }

    #[cfg(test)]
    pub fn songs(&self) -> usize {
        self.list.songs.len()
    }

    #[cfg(test)]
    pub fn files(&self) -> usize {
        self.list.songs.iter().filter(|s| !s.f.is_empty()).count()
    }
}

/// Opens a playlist file for reading, refusing Windows reserved device names and NTFS
/// alternate data streams before touching the filesystem.
pub fn open_file(path: &Path) -> Result<File, Fault> {
    if bad_file_name(path) {
        return Err(Fault::Drive("invalid file name".into()));
    }
    File::open(path).map_err(Fault::from)
}

/// Whether the file at `path` is a bundle, by what is in it.
pub fn is_one(path: &Path) -> bool {
    let mut head = [0u8; 8];
    !bad_file_name(path) && path.is_file() && File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head == MAGIC
}

fn exactly(from: &mut impl Read, n: usize) -> Result<Vec<u8>, Fault> {
    let mut b = vec![0u8; n];
    from.read_exact(&mut b)?;
    Ok(b)
}

/// Reads what it says it holds, and that it is as long as that: one cut short is known
/// before anything of it is written.
pub fn says<R: Read + Seek>(from: &mut R) -> Result<Says, Fault> {
    let whole = from.seek(SeekFrom::End(0))?;
    from.seek(SeekFrom::Start(0))?;
    if whole < 8 {
        return Err(Fault::NotOne);
    }
    let magic = exactly(from, 8)?;
    if magic != MAGIC {
        return Err(Fault::NotOne);
    }
    let head = exactly(from, 8)?;
    let word = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().expect("four bytes"));
    match word(0) {
        0 => return Err(Fault::Broken("version")),
        VERSION => {}
        _ => return Err(Fault::Newer),
    }
    let length = word(4);
    if length > MOST_LIST || u64::from(length) > whole {
        return Err(Fault::Broken("list length"));
    }
    let text = exactly(from, length as usize)?;
    let sum = Sha256::new().chain_update(&magic).chain_update(&head).chain_update(&text).finalize();
    if exactly(from, 32)? != sum[..] {
        return Err(Fault::Broken("list sum"));
    }
    let mut list: List = serde_json::from_slice(&text).map_err(|_| Fault::Broken("list"))?;
    if list.songs.len() > MOST_SONGS || list.covers.len() > list.songs.len() || list.covers.iter().any(|n| *n == 0 || *n > MOST_COVER) {
        return Err(Fault::TooMuch);
    }
    let mut bytes = list.covers.iter().sum::<u64>();
    for s in &mut list.songs {
        // (Every word of it is cleaned as any from outside.)
        (s.t, s.a, s.al) = (words(&s.t), words(&s.a), words(&s.al));
        s.d = if s.d < 86_400_000 { s.d } else { 0 };
        s.c = s.c.filter(|c| *c < list.covers.len());
        if s.f.is_empty() {
            s.n = 0;
            continue;
        }
        if !Kind::ALL.iter().any(|k| k.ext() == s.f) || s.n == 0 {
            return Err(Fault::Broken("kind"));
        }
        if s.n > MOST_FILE {
            return Err(Fault::TooMuch);
        }
        bytes += s.n;
    }
    if bytes > MOST_ALL {
        return Err(Fault::TooMuch);
    }
    let files = list.songs.iter().filter(|s| !s.f.is_empty()).count() + list.covers.len();
    if whole != 16 + u64::from(length) + 32 + bytes + 32 * files as u64 + 8 {
        return Err(Fault::Broken("length"));
    }
    list.title = words(&list.title);
    Ok(Says { list, bytes })
}

/// What the listener has already, asked by a song just taken out of a bundle.
pub trait Shelf {
    /// The song here that is this very file, or the same sound with other tags.
    fn had(&self, file: &Path, says: &Track) -> Option<Track>;
}

/// Room on the drive for `n` more bytes: the drive itself says, but for a test that
/// fills one.
fn room_for(_n: usize) -> io::Result<()> {
    #[cfg(test)]
    if let Some(left) = tests::ROOM.get() {
        tests::ROOM.set(Some(left.saturating_sub(_n)));
        if left < _n {
            return Err(io::ErrorKind::StorageFull.into());
        }
    }
    Ok(())
}

const STAGING: &str = ".noobify-opening-";

/// Opens the bundle `from` into a folder of its own in `music`. Nothing is there, nor
/// said to be, until all of it has been read and checked; on any fault, and when
/// stopped, what was written is gone again.
pub fn open<R: Read + Seek>(from: &mut R, music: &Path, shelf: &dyn Shelf, free: Option<u64>, go: impl FnMut(u64) -> bool) -> Result<Opened, Fault> {
    let says = says(from)?;
    if free.is_some_and(|free| free < says.bytes + SPARE) {
        return Err(Fault::Full);
    }
    std::fs::create_dir_all(music)?;
    // (Left by a run that ended in the middle.)
    for old in std::fs::read_dir(music)?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(STAGING)) {
        if old.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 86_400) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    let [staging, covers] = [(); 2].map(|()| Scrap(music.join(format!("{STAGING}{}", unlike()))));
    std::fs::create_dir(&staging.0)?;
    open_in(from, &says, &staging.0, covers, music, shelf, go)
}

/// Reads `bytes` of `from` and their sum, giving them to `to` a part at a time.
fn sealed(from: &mut impl Read, bytes: u64, mut to: impl FnMut(&[u8]) -> Result<(), Fault>) -> Result<(), Fault> {
    let (mut sum, mut left, mut room) = (Sha256::new(), bytes, vec![0u8; bytes.min(256 * 1024) as usize]);
    while left > 0 {
        let part = left.min(room.len() as u64) as usize;
        from.read_exact(&mut room[..part])?;
        sum.update(&room[..part]);
        to(&room[..part])?;
        left -= part as u64;
    }
    if exactly(from, 32)? != sum.finalize()[..] { Err(Fault::Broken("sum")) } else { Ok(()) }
}

fn open_in<R: Read + Seek>(from: &mut R, says: &Says, staging: &Path, covers: Scrap, music: &Path, shelf: &dyn Shelf, mut go: impl FnMut(u64) -> bool) -> Result<Opened, Fault> {
    let list = &says.list;
    // (A file is read twice, for its sum and for its clean copy: each is half of it.)
    let mut twice = 0u64;
    let mut gone = |halves: u64| -> bool {
        twice += halves;
        go(twice / 2)
    };
    // (Covers wait on the drive, not in memory: there can be one for every song.)
    if !list.covers.is_empty() {
        std::fs::create_dir(&covers.0)?;
    }
    let mut ended = from.stream_position()?;
    for (i, bytes) in list.covers.iter().enumerate() {
        let mut to = OpenOptions::new().write(true).create_new(true).open(covers.0.join(i.to_string()))?;
        sealed(from, *bytes, |b| {
            if !gone(b.len() as u64 * 2) {
                return Err(Fault::Cancelled);
            }
            room_for(b.len())?;
            Ok(to.write_all(b)?)
        })?;
        ended += bytes + 32;
    }
    let mut songs = Vec::new();
    let mut names = Vec::new();
    let files = list.songs.iter().filter(|s| !s.f.is_empty()).count();
    for s in &list.songs {
        let says = Track { uri: String::new(), name: s.t.clone(), artists: s.a.clone(), album: s.al.clone(), duration_ms: s.d as u32, ..Default::default() };
        if s.f.is_empty() {
            if let Some(t) = streamed(s) {
                songs.push(Found::Streamed(t));
            }
            continue;
        }
        let kind = Kind::ALL.into_iter().find(|k| k.ext() == s.f).ok_or(Fault::Broken("kind"))?;
        // (Its number makes the name its own; its words are cleaned as a file's are.)
        let name = crate::export::track_filename(names.len() + 1, files, &says, kind.ext());
        let path = staging.join(&name);
        // As it was sent; what it is, by what is in it; and of that a clean copy alone.
        sealed(from, s.n, |b| if gone(b.len() as u64) { Ok(()) } else { Err(Fault::Cancelled) })?;
        let mut part = BufReader::with_capacity(256 * 1024, Part { from: &mut *from, start: ended, len: s.n, at: 0 });
        part.rewind()?;
        let plan = match clean::plan(&mut part, words_of(s)) {
            Ok(plan) if plan.kind == kind => plan,
            Err(clean::Unfit::Unread(why)) => return Err(io::Error::from(why).into()),
            _ => return Err(Fault::Broken("not the sound it says")),
        };
        let mut to = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(&path)?);
        let whole = plan.copy(&mut part, |b| { room_for(b.len())?; to.write_all(b) }, false, &mut gone)?;
        if !whole {
            return Err(Fault::Cancelled);
        }
        to.into_inner().map_err(|e| Fault::from(e.into_error()))?;
        drop(part);
        ended += s.n + 32;
        from.seek(SeekFrom::Start(ended))?;
        names.push(name);
        if let Some(had) = shelf.had(&path, &says) {
            std::fs::remove_file(&path)?;
            songs.push(Found::Had(had));
            continue;
        }
        let cover = s.c.map(|c| covers.0.join(c.to_string()));
        songs.push(Found::New { path, says, cover });
    }
    if exactly(from, 8)? != END || from.read(&mut [0u8; 1])? != 0 {
        return Err(Fault::Broken("end"));
    }
    let new = songs.iter().any(|s| matches!(s, Found::New { .. }));
    if !new {
        let _ = std::fs::remove_dir_all(&covers.0);
    }
    let folder = if new { Some(settle(staging, music, &list.title)?) } else { std::fs::remove_dir(staging)?; None };
    for s in &mut songs {
        if let (Found::New { path, .. }, Some(folder)) = (s, &folder) {
            *path = folder.join(path.file_name().unwrap_or_default());
        }
    }
    Ok(Opened { title: list.title.clone(), songs, folder, _covers: covers })
}

/// Takes the folder `staging` to its own name in `music`: one that nothing has yet.
fn settle(staging: &Path, music: &Path, title: &str) -> Result<PathBuf, Fault> {
    let name = crate::export::sanitize_folder_name(title);
    for n in 1..1000 {
        let to = music.join(if n == 1 { name.clone() } else { format!("{name} ({n})") });
        // (`symlink_metadata`: a link that leads nowhere is something there too.)
        if std::fs::symlink_metadata(&to).is_ok() {
            continue;
        }
        std::fs::rename(staging, &to)?;
        return Ok(to);
    }
    Err(Fault::Drive("no free name".to_owned()))
}

/// A song that isn't a file in here: by where it plays from when noobify knows the place,
/// else by its name, as one imported by name is.
fn streamed(s: &Song) -> Option<Track> {
    if s.t.is_empty() {
        return None;
    }
    if crate::link::linkable(&s.u) {
        let art = s.u.strip_prefix("youtube:").map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        return Some(Track { uri: s.u.clone(), name: s.t.clone(), artists: s.a.clone(), album: s.al.clone(), duration_ms: s.d as u32, art, ..Default::default() });
    }
    (!s.a.is_empty()).then(|| crate::resolve::track_for(&crate::resolve::ImpSong { name: s.t.clone(), artist: s.a.clone(), dur_ms: s.d as u32, ..Default::default() }))
}

/// The listener's own songs, as a bundle is opened beside them.
pub struct Library;

impl Shelf for Library {
    fn had(&self, file: &Path, says: &Track) -> Option<Track> {
        let here = |uri: &str| crate::local::entry(uri).filter(|e| Path::new(&e.path).is_file()).map(|e| crate::local::track(uri, &e));
        if let Some(t) = crate::local::id_of(file).and_then(|(uri, _)| here(&uri)) {
            return Some(t);
        }
        // (The same rip with its own tags: only songs of that name and length are read.)
        let name = crate::lyrics::norm(&says.name);
        let alike = |t: &Track| crate::lyrics::norm(&t.name) == name && t.duration_ms.abs_diff(says.duration_ms) <= 1500;
        let mut sound = None;
        crate::local::all().into_iter().filter(alike).take(8).find_map(|t| {
            let t = here(&t.uri)?;
            let path = crate::local::entry(&t.uri)?.path;
            let mine = sound.get_or_insert_with(|| sound_of(file)).clone()?;
            (sound_of(Path::new(&path))? == mine).then_some(t)
        })
    }
}

/// What a file sounds like, told apart from every other: the sum of its sound alone.
fn sound_of(path: &Path) -> Option<[u8; 32]> {
    let mut from = BufReader::with_capacity(256 * 1024, File::open(path).ok()?);
    let plan = clean::plan(&mut from, Words::default()).ok()?;
    let mut sum = Sha256::new();
    plan.copy(&mut from, |b| { sum.update(b); Ok(()) }, true, |_| true).ok()?;
    Some(sum.finalize().into())
}

impl Opened {
    /// Keeps its new files as songs of the listener's, each by what the list says of it,
    /// and gives the whole list as songs to play: as far as it came, once `go` says no.
    pub fn keep(self, go: impl Fn() -> bool) -> crate::export::ImportedPlaylist {
        let mut missing = 0;
        let mut tracks = Vec::new();
        for s in self.songs {
            if !go() {
                break;
            }
            match s {
                Found::Streamed(t) | Found::Had(t) => tracks.push(t),
                Found::New { path, says, cover } => {
                    let Some(t) = crate::local::import_with_meta(&path, Some(&says.name), Some(&says.artists), Some(&says.album), Some(says.duration_ms)) else {
                        missing += 1;
                        continue;
                    };
                    let t = cover.and_then(|c| std::fs::read(c).ok()).and_then(|c| crate::local::set_cover_sent(&t.uri, &c).ok()).unwrap_or(t);
                    tracks.push(t);
                }
            }
        }
        crate::export::ImportedPlaylist { name: self.title, tracks, missing }
    }
}

/// How a file of the listener's is found for `look`.
pub fn own(uri: &str) -> Option<Own> {
    let path = crate::local::path(uri)?;
    let cover = crate::local::entry(uri).and_then(|e| e.cover).map(PathBuf::from);
    Some(Own { path, cover })
}

#[cfg(test)]
#[path = "bundle_fuzz.rs"]
pub(crate) mod fuzz;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle_clean::tests::{flac, m4a, mp3};
    use std::cell::Cell;
    use std::collections::HashMap;

    thread_local!(pub static ROOM: Cell<Option<usize>> = const { Cell::new(None) });

    /// A folder of this test's own, empty.
    fn folder(name: &str) -> PathBuf {
        let dir = crate::store::test_run().join("bundle").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct Bare;
    impl Shelf for Bare {
        fn had(&self, _: &Path, _: &Track) -> Option<Track> {
            None
        }
    }

    fn song(uri: &str, name: &str, artists: &str) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artists.into(), album: "Album".into(), duration_ms: 61_000, ..Default::default() }
    }

    /// A list of streamed songs and files of each kind, one gone and one of a kind that
    /// isn't taken; and where its files are.
    fn mixed(dir: &Path) -> (Vec<Track>, HashMap<String, Own>) {
        let mut own = HashMap::new();
        let mut put = |uri: &str, name: &str, bytes: Vec<u8>, cover: Option<&Path>| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            own.insert(uri.to_owned(), Own { path, cover: cover.map(Path::to_owned) });
        };
        let cover = dir.join("cover.jpg");
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30])).save(&cover).unwrap();
        put("local:1", "secret name.mp3", mp3(30, 1, true), Some(&cover));
        put("local:2", "b.flac", flac(2, true), Some(&cover));
        // (Called something else than it is.)
        put("local:3", "c.mp3", m4a(3, b"mp4a"), None);
        put("local:4", "d.wav", b"RIFF\x24\0\0\0WAVEfmt ".to_vec(), None);
        let tracks = vec![
            song("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Streamed", "Someone"),
            song("local:1", "Own one", "Me"),
            song("youtube:dQw4w9WgXcQ", "Video", "Other"),
            song("local:2", "CON", "../.."),
            song("local:3", "Own \u{202e}three", "\u{648}\u{631}\u{62f}\u{629}"),
            song("local:4", "Wave", "Me"),
            song("local:5", "Gone", "Me"),
        ];
        (tracks, own)
    }

    fn looked(tracks: &[Track], own: &HashMap<String, Own>) -> Look {
        look("\"Friday /../ mix\"", tracks, |uri| own.get(uri).map(|o| Own { path: o.path.clone(), cover: o.cover.clone() }), |_| true).unwrap()
    }

    fn made(dir: &Path) -> Vec<u8> {
        let (tracks, own) = mixed(dir);
        let mut out = Vec::new();
        write(&looked(&tracks, &own), &mut out, |_| true).unwrap();
        out
    }

    fn opens(b: &[u8], music: &Path) -> Result<Opened, Fault> {
        open(&mut io::Cursor::new(b), music, &Bare, None, |_| true)
    }

    /// Everything in `dir`, however deep.
    fn all_in(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            out.push(e.file_name().to_string_lossy().into_owned());
            if e.path().is_dir() {
                out.extend(all_in(&e.path()));
            }
        }
        out.sort();
        out
    }

    /// Told to stop, keeping its songs stops there, and its covers' folder goes.
    #[test]
    fn keeping_the_songs_stops_when_told() {
        let covers = folder("keep-stops");
        let songs = (0..3).map(|_| Found::Streamed(Track::default())).collect();
        let opened = Opened { title: String::new(), songs, folder: None, _covers: Scrap(covers.clone()) };
        let asked = Cell::new(0);
        let kept = opened.keep(|| { asked.set(asked.get() + 1); asked.get() < 3 });
        assert!(kept.tracks.len() == 2 && !covers.exists());
    }

    #[test]
    fn a_mixed_playlist_goes_there_and_back() {
        let dir = folder("round");
        let (tracks, own) = mixed(&dir);
        let look = looked(&tracks, &own);
        assert_eq!((look.songs(), look.files(), look.streamed, look.named), (7, 3, 2, 2));
        assert_eq!(look.name(), "Friday _._ mix.noobify");
        let at = dir.join("out").join(look.name());
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let mut seen = 0;
        save(&look, &at, None, |n| { assert!(n >= seen); seen = n; true }).unwrap();
        assert_eq!(seen, look.bytes, "progress ends at the size that was said");
        assert!(is_one(&at) && all_in(at.parent().unwrap()).len() == 1);
        let bytes = std::fs::read(&at).unwrap();
        let what = says(&mut io::Cursor::new(&bytes)).unwrap();
        assert_eq!((what.title(), what.songs(), what.files(), what.bytes), ("Friday /../ mix", 7, 3, look.bytes));
        // Nothing of whose it was: no place, no name of a file, no comment.
        for secret in ["secret name", "bundle", "local:", "Ripped", "buyer", "Users", "played", "Order"] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "{secret}");
        }
        let music = dir.join("music");
        let got = opens(&bytes, &music).unwrap();
        assert_eq!((got.title.as_str(), got.songs.len()), ("Friday /../ mix", 7));
        let folder = got.folder.clone().unwrap();
        assert_eq!(folder.parent(), Some(music.as_path()));
        assert!(all_in(&music).iter().any(|n| n.starts_with(STAGING)), "its covers wait until it is kept");
        assert_eq!(all_in(&folder), ["01 - Me - Own one.mp3", "02 - _. - CON.flac", "03 - \u{648}\u{631}\u{62f}\u{629} - Own three.m4a"]);
        let mut kinds = Vec::new();
        for (s, was) in got.songs.iter().zip(&tracks) {
            match s {
                Found::Streamed(t) => {
                    assert_eq!((&t.name, &t.artists), (&was.name, &was.artists));
                    kinds.push(t.uri == was.uri);
                }
                Found::New { path, says, cover } => {
                    assert!(path.starts_with(&folder) && path.is_file());
                    assert_eq!((says.duration_ms, says.album.as_str()), (61_000, "Album"));
                    assert_eq!(cover.is_some(), was.uri != "local:3");
                    assert_eq!(sound_of(path), sound_of(&own[&was.uri].path), "the sound is as it was");
                }
                Found::Had(_) => panic!("nothing was here before"),
            }
        }
        // (Streamed as they were; the WAV and the one gone by name alone.)
        assert_eq!(kinds, [true, true, false, false]);
        drop(got);
        assert_eq!(std::fs::read_dir(&music).unwrap().count(), 1, "and are gone with it");
        // Opened twice: beside the first, which is as it was.
        let again = opens(&bytes, &music).unwrap().folder.unwrap();
        assert!(again != folder && again.ends_with("Friday _._ mix (2)") && folder.is_dir());
    }

    /// Someone who makes a bundle by hand cleans nothing: their comments, a page of a
    /// program's behind the sound and a picture of any size in a tag. None of it is in what
    /// is written, and the picture is no cover.
    #[test]
    fn what_a_stranger_sends_is_cleaned_before_it_is_written() {
        let dir = folder("stranger");
        let mut big = Vec::new();
        image::RgbImage::new(4200, 4200).write_to(&mut io::Cursor::new(&mut big), image::ImageFormat::Png).unwrap();
        let picture = [&b"\0image/png\0\x03\0"[..], &big].concat();
        let seven = |n: usize| [21, 14, 7, 0].map(|s| (n >> s) as u8 & 0x7F);
        let tags = [(b"APIC", &picture[..]), (b"PRIV", b"who\0<script>1</script>"), (b"TIT2", b"\x03Their title")].map(|(id, b)| [&id[..], &seven(b.len()), &[0, 0], b].concat()).concat();
        let page = b"<html><script>run()</script></html>";
        let dirty = [&b"ID3\x04\0\0"[..], &seven(tags.len()), &tags, &mp3(30, 5, true), page].concat();
        let files = [dirty, [flac(6, true), b"TAG<script>".to_vec(), vec![0; 117]].concat(), m4a(7, b"mp4a")];
        let sent = fuzz::bundle_of(serde_json::json!({"title": "x", "songs": [{"t": "One", "a": "Me", "f": "mp3"}, {"t": "Two", "f": "flac"}, {"t": "Three", "f": "m4a"}]}), &[], &files);
        let got = opens(&sent, &dir.join("music")).unwrap();
        for (s, sent) in got.songs.iter().zip(&files) {
            let Found::New { path, says, .. } = s else { panic!() };
            let kept = std::fs::read(path).unwrap();
            for word in ["script", "APIC", "PRIV", "PNG", "Their title", "Ripped", "buyer", "Order", "played"] {
                assert!(!kept.windows(word.len()).any(|w| w == word.as_bytes()), "{word} in {}", path.display());
            }
            assert_eq!(kept, clean::cleaned(sent, Words { title: &says.name, artist: &says.artists, album: "" }).unwrap());
            assert!(crate::local::read(path, "local:00000000000000a1", 1).cover.is_none());
        }
        // Nor is it a cover when it comes another way: the song stays, without it.
        let own = dir.join("own.mp3");
        std::fs::write(&own, &files[0]).unwrap();
        let read = crate::local::read(&own, "local:00000000000000a2", 1);
        assert_eq!((read.title.as_str(), read.cover), ("Their title", None));
    }

    #[test]
    fn a_song_already_here_is_left_as_it_is() {
        struct One(PathBuf);
        impl Shelf for One {
            fn had(&self, file: &Path, says: &Track) -> Option<Track> {
                (sound_of(file) == sound_of(&self.0)).then(|| song("local:mine", &says.name, "As I named it"))
            }
        }
        let dir = folder("had");
        let bytes = made(&dir);
        let mine = std::fs::read(dir.join("secret name.mp3")).unwrap();
        let got = open(&mut io::Cursor::new(&bytes), &dir.join("music"), &One(dir.join("secret name.mp3")), None, |_| true).unwrap();
        assert!(matches!(&got.songs[1], Found::Had(t) if t.uri == "local:mine"));
        assert_eq!(std::fs::read(dir.join("secret name.mp3")).unwrap(), mine);
        assert_eq!(all_in(&got.folder.unwrap()).len(), 2);
        // With every song of it here already, there is no folder.
        struct All;
        impl Shelf for All {
            fn had(&self, _: &Path, says: &Track) -> Option<Track> {
                Some(says.clone())
            }
        }
        let none = open(&mut io::Cursor::new(&bytes), &dir.join("other"), &All, None, |_| true).unwrap();
        assert!(none.folder.is_none() && all_in(&dir.join("other")).is_empty());
    }

    /// The list of a bundle, changed, and sealed again as if by someone who means it.
    fn forged(b: &[u8], change: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
        let length = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let mut list: serde_json::Value = serde_json::from_slice(&b[16..16 + length]).unwrap();
        change(&mut list);
        let text = serde_json::to_vec(&list).unwrap();
        let mut out = [&b[..12], &(text.len() as u32).to_le_bytes(), &text].concat();
        let sum = Sha256::digest(&out);
        out.extend_from_slice(&sum);
        out.extend_from_slice(&b[16 + length + 32..]);
        out
    }

    #[test]
    fn a_hostile_bundle_changes_nothing() {
        let dir = folder("hostile");
        let good = made(&dir);
        let music = dir.join("music");
        std::fs::create_dir_all(&music).unwrap();
        let refused = |what: &str, b: &[u8]| {
            let fault = opens(b, &music).err().unwrap_or_else(|| panic!("{what} opened"));
            assert_eq!(all_in(&music), Vec::<String>::new(), "{what} left something behind");
            fault
        };
        // Not one; cut anywhere; with more behind it.
        assert_eq!(refused("a text", b"#EXTM3U and some more words"), Fault::NotOne);
        assert_eq!(refused("nothing", b""), Fault::NotOne);
        for cut in (8..good.len()).step_by(701).chain([good.len() - 1, good.len() - 8]) {
            assert!(matches!(refused("a cut one", &good[..cut]), Fault::Broken(_)), "{cut}");
        }
        assert!(matches!(refused("a longer one", &[&good[..], b"more"].concat()), Fault::Broken(_)));
        // Any byte changed.
        for at in (8..good.len()).step_by(499) {
            let mut b = good.clone();
            b[at] ^= 0x20;
            refused("a changed one", &b);
        }
        // A letter of its list changed, which still reads as one.
        let mut b = good.clone();
        let at = b.windows(8).position(|w| w == b"Streamed").unwrap();
        b[at] = b'D';
        assert_eq!(refused("another title", &b), Fault::Broken("list sum"));
        // More than is taken: songs, bytes of one, of all, of the list, covers.
        let with = |change: &dyn Fn(&mut serde_json::Value)| forged(&good, change);
        assert_eq!(refused("too many songs", &with(&|l| l["songs"] = vec![serde_json::json!({"t": "x", "a": "y"}); 2001].into())), Fault::TooMuch);
        assert_eq!(refused("a huge file", &with(&|l| l["songs"][1]["n"] = (MOST_FILE + 1).into())), Fault::TooMuch);
        assert_eq!(refused("a huge sum", &with(&|l| l["songs"] = vec![serde_json::json!({"t": "x", "f": "mp3", "n": MOST_FILE}); 11].into())), Fault::TooMuch);
        assert_eq!(refused("a huge cover", &with(&|l| l["covers"] = vec![MOST_COVER + 1].into())), Fault::TooMuch);
        let mut b = good.clone();
        b[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(refused("a huge list", &b), Fault::Broken("list length"));
        // (A number past all counting is no number of bytes.)
        assert!(matches!(refused("a number too large", &with(&|l| l["songs"][1]["n"] = serde_json::json!(1e300))), Fault::Broken(_)));
        // Less, or more, than it holds.
        assert_eq!(refused("a wrong length", &with(&|l| l["songs"][1]["n"] = 10.into())), Fault::Broken("length"));
        // Another kind of file, and one that isn't what it is said to be.
        for kind in ["exe", "../mp3", "mp3/..", "lnk", "MP3"] {
            let b = with(&|l| l["songs"][1]["f"] = kind.into());
            assert_eq!(refused(kind, &b), Fault::Broken("kind"));
            // (Known from its list alone, before anything is written.)
            assert_eq!(says(&mut io::Cursor::new(&b)).err(), Some(Fault::Broken("kind")));
        }
        assert_eq!(refused("a flac said to be an mp3", &with(&|l| l["songs"][3]["f"] = "mp3".into())), Fault::Broken("not the sound it says"));
        let program = b"MZ\x90\0 runs when it is opened".repeat(100);
        let list = serde_json::json!({"title": "x", "songs": [{"t": "song", "f": "mp3", "n": program.len()}]});
        let mut b = [&MAGIC[..], &VERSION.to_le_bytes()].concat();
        let text = serde_json::to_vec(&list).unwrap();
        b.extend_from_slice(&(text.len() as u32).to_le_bytes());
        b.extend_from_slice(&text);
        b.extend_from_slice(&Sha256::digest(&b.clone()));
        b.extend_from_slice(&program);
        b.extend_from_slice(&Sha256::digest(&program));
        b.extend_from_slice(&END);
        assert_eq!(refused("a program", &b), Fault::Broken("not the sound it says"));
    }

    /// Whatever its words are, its files are in its own folder, under names any system
    /// takes; and a place it names is none noobify wouldn't play from.
    #[test]
    fn no_words_of_a_bundle_lead_out_of_its_folder() {
        let dir = folder("words");
        let good = made(&dir);
        let names = ["../../../etc/passwd", "..\\..\\Windows\\System32\\x", "/etc/cron.d/x", "C:\\x", "\\\\server\\share\\x", "CON", "con ", "nul.mp3", "Aux.x.y", "PRN", "COM1", "lpt9.txt", "COM\u{b9}", "CONOUT$", "a\0b", "x:stream", ".", "..", "   ", "\u{202e}3pm.exe", "~", "$(id)", "-rf"];
        for (i, name) in names.iter().enumerate() {
            let music = dir.join(format!("music{i}"));
            let b = forged(&good, |l| {
                l["title"] = (*name).into();
                for k in [1, 3, 4] {
                    (l["songs"][k]["t"], l["songs"][k]["a"], l["songs"][k]["al"]) = ((*name).into(), (*name).into(), (*name).into());
                }
                l["songs"][0]["u"] = (*name).into();
                l["songs"][2]["u"] = "file:///etc/passwd".into();
                // (What a later or a hostile maker adds is passed over.)
                (l["songs"][1]["path"], l["path"], l["link"]) = ((*name).into(), (*name).into(), "/etc".into());
            });
            let got = opens(&b, &music).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let folder = got.folder.unwrap();
            // (Windows has no file of these names, with any ending: a device is written to.)
            let called = folder.file_name().unwrap().to_string_lossy().into_owned();
            let device = called.split('.').next().unwrap().trim().to_ascii_uppercase();
            let devices = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
            let numbered = |d: &str| d.strip_prefix("COM").or_else(|| d.strip_prefix("LPT")).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "\u{b9}\u{b2}\u{b3}".contains(c)));
            assert!(!devices.contains(&device.as_str()) && !numbered(&device), "{name}: the folder is {called}");
            assert!(!called.ends_with(['.', ' ']), "{name}: the folder is {called}");
            assert_eq!(folder.canonicalize().unwrap().parent().unwrap(), music.canonicalize().unwrap(), "{name}");
            assert_eq!(std::fs::read_dir(&music).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with(STAGING)).count(), 1, "{name}");
            for e in std::fs::read_dir(&folder).unwrap().flatten() {
                let (file, kind) = (e.file_name().to_string_lossy().into_owned(), e.file_type().unwrap());
                assert!(kind.is_file() && !kind.is_symlink(), "{name}: {file}");
                assert!(file.starts_with("0") && [".mp3", ".flac", ".m4a"].iter().any(|x| file.ends_with(x)), "{name}: {file}");
                assert!(!file.contains(['/', '\\', ':', '\0', '\u{202e}', '<', '>', '|', '?', '*', '"']), "{name}: {file}");
            }
            for s in &got.songs {
                if let Found::Streamed(t) = s {
                    assert!(!t.uri.starts_with("file:") && t.uri != **name, "{name}: {}", t.uri);
                }
            }
        }
        assert!(!dir.join("etc").exists());
    }

    /// A folder or a link that is there already is never written into.
    #[cfg(unix)]
    #[test]
    fn a_link_lying_in_wait_is_not_followed() {
        let dir = folder("link");
        let good = made(&dir);
        let (music, elsewhere) = (dir.join("music"), dir.join("elsewhere"));
        std::fs::create_dir_all(&music).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, music.join("Friday _._ mix")).unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere"), music.join("Friday _._ mix (2)")).unwrap();
        let folder = opens(&good, &music).unwrap().folder.unwrap();
        assert!(folder.ends_with("Friday _._ mix (3)"));
        assert!(all_in(&elsewhere).is_empty() && !dir.join("nowhere").exists());
    }

    #[test]
    fn an_older_one_opens_and_a_newer_one_says_so() {
        let dir = folder("version");
        let good = made(&dir);
        // (The first there was, with things in its list that came later: they are passed
        // over.)
        let more = forged(&good, |l| (l["later"], l["songs"][0]["later"]) = (1.into(), "x".into()));
        assert_eq!(opens(&more, &dir.join("a")).unwrap().songs.len(), 7);
        for (version, fault) in [(VERSION + 1, Fault::Newer), (u32::MAX, Fault::Newer), (0, Fault::Broken("version"))] {
            let mut b = good.clone();
            b[8..12].copy_from_slice(&version.to_le_bytes());
            assert_eq!(opens(&b, &dir.join("b")).err(), Some(fault));
        }
        assert!(Fault::Newer.said().contains("Update noobify"));
        assert!(!dir.join("b").exists());
    }

    /// A drive with room for `left` more bytes.
    struct Small {
        left: usize,
    }

    impl Write for Small {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let n = b.len().min(self.left);
            self.left -= n;
            if n == 0 && !b.is_empty() { Err(io::ErrorKind::StorageFull.into()) } else { Ok(n) }
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_full_drive_says_so_and_leaves_nothing() {
        let dir = folder("full");
        let (tracks, own) = mixed(&dir);
        let look = looked(&tracks, &own);
        let good = made(&dir);
        for left in (0..good.len()).step_by(997) {
            assert_eq!(write(&look, Small { left }, |_| true), Err(Fault::Full), "{left}");
        }
        assert_eq!(write(&look, Small { left: good.len() }, |_| true), Ok(()));
        // Known beforehand, nothing is begun.
        let (at, music) = (dir.join("x.noobify"), dir.join("music"));
        assert_eq!(save(&look, &at, Some(look.bytes), |_| panic!("begun")), Err(Fault::Full));
        assert_eq!(open(&mut io::Cursor::new(&good), &music, &Bare, Some(1000), |_| panic!("begun")).err(), Some(Fault::Full));
        assert!(!at.exists() && !music.exists());
        // Full in the middle of opening it.
        for left in (0..look.bytes as usize).step_by(3001) {
            ROOM.set(Some(left));
            assert_eq!(opens(&good, &music).err(), Some(Fault::Full), "{left}");
            assert!(all_in(&music).is_empty(), "{left}");
        }
        ROOM.set(None);
    }

    #[test]
    fn stopped_anywhere_it_leaves_nothing() {
        let dir = folder("stop");
        let (tracks, own) = mixed(&dir);
        let look = looked(&tracks, &own);
        let good = made(&dir);
        let (out, music) = (dir.join("out"), dir.join("music"));
        std::fs::create_dir_all(&out).unwrap();
        let at = out.join("x.noobify");
        std::fs::write(&at, "what was there before").unwrap();
        let mut stops = 0;
        for after in 0..40 {
            let mut asked = 0;
            let mut go = |_| { asked += 1; asked <= after };
            match save(&look, &at, None, &mut go) {
                Err(Fault::Cancelled) => {
                    stops += 1;
                    assert_eq!(all_in(&out), ["x.noobify"]);
                    assert_eq!(std::fs::read(&at).unwrap(), b"what was there before");
                }
                done => { done.unwrap(); break }
            }
        }
        assert!(stops > 4 && is_one(&at));
        for after in 0..40 {
            let mut asked = 0;
            match open(&mut io::Cursor::new(&good), &music, &Bare, None, |_| { asked += 1; asked <= after }) {
                Err(Fault::Cancelled) => assert!(all_in(&music).is_empty()),
                done => { done.unwrap(); break }
            }
        }
        assert!(!all_in(&music).is_empty());
        assert_eq!(super::look("x", &tracks, |_| None, |i| i < 2).err(), Some(Fault::Cancelled));
    }

    /// A file changed between the look at it and the making: said, and nothing made.
    #[test]
    fn a_file_changed_meanwhile_is_said() {
        let dir = folder("changed");
        let (tracks, own) = mixed(&dir);
        let look = looked(&tracks, &own);
        std::fs::write(&own["local:1"].path, mp3(31, 1, true)).unwrap();
        assert_eq!(save(&look, &dir.join("x.noobify"), None, |_| true), Err(Fault::Changed("Own one".to_owned())));
        assert!(!dir.join("x.noobify").exists());
    }

    /// Never whole in memory: no part is larger than a quarter of a megabyte, made or
    /// opened, whatever the songs' size.
    #[test]
    fn a_large_song_goes_through_a_part_at_a_time() {
        struct Parts(usize, usize);
        impl Write for Parts {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                (self.0, self.1) = (self.0.max(b.len()), self.1 + b.len());
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let dir = folder("large");
        let path = dir.join("a.mp3");
        std::fs::write(&path, mp3(60_000, 1, false)).unwrap();
        let look = super::look("x", &[song("local:1", "Long", "Me")], |_| Some(Own { path: path.clone(), cover: None }), |_| true).unwrap();
        let mut parts = Parts(0, 0);
        write(&look, &mut parts, |_| true).unwrap();
        assert!(parts.1 > 25_000_000 && parts.0 <= 256 * 1024, "{} of {}", parts.0, parts.1);
    }
}
