//! A music file without what its owner's tools wrote into it, for a bundle that leaves
//! this computer (see `bundle`): the sound itself, and nothing else of the file.
//!
//! Tags hold more than a title: comments, the buyer's account in songs from a store,
//! the folder a ripper wrote to, notes, play counts. So nothing is taken out by name:
//! only what is known to be needed to play is taken over, and all else is left behind.
//!
//! - MP3: the frames of sound, walked one by one, under a small new tag.
//! - FLAC: its stream's description and seek points, new comments, and its frames.
//! - M4A: the boxes a player needs. Any other is blanked in place (its size kept, so the
//!   places the file gives inside itself stay true), and so is all in its media that the
//!   sound track doesn't point to.
//!
//! A file may be made to harm: how long a list in it is, how often a thing comes and how
//! deep it goes are all the file's own say. So each has a limit here, and what is past it
//! is a broken file, never a crash nor memory without end.
//!
//! The same walk tells what a file is by what is in it, whatever it is called: the
//! receiver's side checks each song by it before it is kept.

use std::io::{self, Read, Seek, SeekFrom};

/// Tags before or behind the sound, a FLAC's blocks, and the boxes next to one another in
/// an M4A: far more than any file has.
const MOST_TAGS: usize = 64;
const MOST_BLOCKS: usize = 1024;
const MOST_BOXES: usize = 4096;
/// The stretches a file's sound may lie in, with something else between each two (a day
/// of sound with a track of chapters has some 170,000).
const MOST_STRETCHES: usize = 400_000;
/// A FLAC's seek points, 18 bytes each: one for every second of 16 hours.
const MOST_SEEK: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp3,
    Flac,
    M4a,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Mp3, Kind::Flac, Kind::M4a];

    pub fn ext(self) -> &'static str {
        match self {
            Kind::Mp3 => "mp3",
            Kind::Flac => "flac",
            Kind::M4a => "m4a",
        }
    }
}

/// Why a file isn't taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Unfit {
    /// Not an MP3, FLAC or M4A, by what is in it.
    Kind,
    /// One of those, but broken or cut.
    Broken,
    /// Locked by the store it came from.
    Locked,
    Unread(io::ErrorKind),
}

impl From<io::Error> for Unfit {
    fn from(e: io::Error) -> Unfit {
        match e.kind() {
            io::ErrorKind::UnexpectedEof => Unfit::Broken,
            kind => Unfit::Unread(kind),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Piece {
    /// Made here: a tag, or a box with its dates taken out.
    New(Vec<u8>),
    /// The sound, as it is in the file.
    Sound { at: u64, len: u64 },
    Zeros(u64),
}

/// How a clean copy is put together.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: Kind,
    pub pieces: Vec<Piece>,
}

/// The words a copy carries.
#[derive(Clone, Copy, Default)]
pub struct Words<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.pieces.iter().map(|p| match p { Piece::New(b) => b.len() as u64, Piece::Sound { len, .. } | Piece::Zeros(len) => *len }).sum()
    }

    /// Gives the copy to `out` a little at a time. `go` is asked before each part, with
    /// how much of it: false stops it there.
    pub fn copy<R: Read + Seek>(&self, from: &mut R, mut out: impl FnMut(&[u8]) -> io::Result<()>, sound_only: bool, mut go: impl FnMut(u64) -> bool) -> io::Result<bool> {
        let mut room = vec![0u8; 256 * 1024];
        for piece in &self.pieces {
            match piece {
                _ if sound_only && !matches!(piece, Piece::Sound { .. }) => {}
                Piece::New(bytes) => {
                    if !go(bytes.len() as u64) {
                        return Ok(false);
                    }
                    out(bytes)?;
                }
                Piece::Zeros(len) | Piece::Sound { len, .. } => {
                    let sound = if let Piece::Sound { at, .. } = piece {
                        from.seek(SeekFrom::Start(*at))?;
                        true
                    } else {
                        room.fill(0);
                        false
                    };
                    let mut left = *len;
                    while left > 0 {
                        let part = left.min(room.len() as u64) as usize;
                        if !go(part as u64) {
                            return Ok(false);
                        }
                        if sound {
                            from.read_exact(&mut room[..part])?;
                        }
                        out(&room[..part])?;
                        left -= part as u64;
                    }
                }
            }
        }
        Ok(true)
    }
}

/// What is in `from`, and how a clean copy of it is made.
pub fn plan<R: Read + Seek>(from: &mut R, words: Words) -> Result<Plan, Unfit> {
    let end = from.seek(SeekFrom::End(0))?;
    let start = after_tags(from, end)?;
    let mut head = [0u8; 12];
    from.seek(SeekFrom::Start(start))?;
    if end - start < 12 {
        return Err(Unfit::Kind);
    }
    from.read_exact(&mut head)?;
    if head.starts_with(b"fLaC") {
        flac(from, start, end, words)
    } else if &head[4..8] == b"ftyp" {
        m4a(from, end)
    } else {
        mp3(from, start, end, words)
    }
}

/// Past any ID3v2 tags at the start.
fn after_tags<R: Read + Seek>(from: &mut R, end: u64) -> Result<u64, Unfit> {
    let mut at = 0;
    for _ in 0..=MOST_TAGS {
        if end - at < 10 {
            return Ok(at);
        }
        let mut h = [0u8; 10];
        from.seek(SeekFrom::Start(at))?;
        from.read_exact(&mut h)?;
        if !h.starts_with(b"ID3") || h[3] == 0xFF || h[6..10].iter().any(|b| *b >= 0x80) {
            return Ok(at);
        }
        let size = h[6..10].iter().fold(0u64, |n, b| n << 7 | u64::from(*b)) + 10 + if h[5] & 0x10 != 0 { 10 } else { 0 };
        if at + size > end {
            return Err(Unfit::Broken);
        }
        at += size;
    }
    Err(Unfit::Broken)
}

// ---- MP3

/// How long the frame with this header is, and what doesn't change from one to the next.
fn frame(h: [u8; 4]) -> Option<(u64, u32)> {
    if h[0] != 0xFF || h[1] & 0xE0 != 0xE0 {
        return None;
    }
    let (version, layer) = (h[1] >> 3 & 3, h[1] >> 1 & 3);
    let (rate, hz) = ((h[2] >> 4) as usize, (h[2] >> 2 & 3) as usize);
    // (Layer III alone; no reserved version, rate or frequency, no free rate.)
    if version == 1 || layer != 1 || rate == 0 || rate == 15 || hz == 3 {
        return None;
    }
    let first = version == 3;
    let kbps = if first { [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320][rate] } else { [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160][rate] };
    let hz = [44_100, 48_000, 32_000][hz] >> match version { 3 => 0, 2 => 1, _ => 2 };
    let len = if first { 144_000 } else { 72_000 } * kbps / hz + u64::from(h[2] >> 1 & 1);
    Some((len, u32::from(h[1] & 0xFE) << 8 | u32::from(h[2] & 0x0C)))
}

fn mp3<R: Read + Seek>(from: &mut R, start: u64, end: u64, words: Words) -> Result<Plan, Unfit> {
    // (Read through a buffer of its own: the walk goes a few hundred bytes at a time.)
    let mut seen = Window { from, at: 0, bytes: Vec::new(), end };
    let mut sound: Vec<(u64, u64)> = Vec::new();
    let (mut at, mut frames, mut like) = (start, 0u64, None);
    // How far the first frame, or the next after a fault, may be.
    const LOST: u64 = 128 * 1024;
    let mut lost = 0;
    while at + 4 <= end {
        let found = seen.four(at)?.and_then(frame).filter(|(len, kind)| {
            // A frame is one with another like it behind it, or the file's end.
            at + len <= end && like.is_none_or(|l| l == *kind)
        });
        let sure = match found {
            Some((len, kind)) if like.is_none() || lost > 0 => at + len + 4 > end && frames > 0 || seen.four(at + len)?.and_then(frame).is_some_and(|(_, k)| k == kind),
            Some(_) => true,
            None => false,
        };
        match found.filter(|_| sure) {
            Some((len, kind)) => {
                like = Some(kind);
                let stretches = sound.len();
                match sound.last_mut() {
                    Some((from, n)) if *from + *n == at => *n += len,
                    _ if stretches >= MOST_STRETCHES => return Err(Unfit::Broken),
                    _ => sound.push((at, len)),
                }
                (at, frames, lost) = (at + len, frames + 1, 0);
            }
            None => {
                (at, lost) = (at + 1, lost + 1);
                if lost > LOST {
                    break;
                }
            }
        }
    }
    let heard: u64 = sound.iter().map(|s| s.1).sum();
    // (A few bytes that look like frames, in something else, are not a song.)
    if frames < 8 || heard * 2 < end - start && heard < 4 * LOST {
        return Err(Unfit::Kind);
    }
    let mut pieces = vec![Piece::New(id3(words))];
    pieces.extend(sound.into_iter().map(|(at, len)| Piece::Sound { at, len }));
    Ok(Plan { kind: Kind::Mp3, pieces })
}

struct Window<'a, R> {
    from: &'a mut R,
    at: u64,
    bytes: Vec<u8>,
    end: u64,
}

impl<R: Read + Seek> Window<'_, R> {
    fn four(&mut self, at: u64) -> io::Result<Option<[u8; 4]>> {
        if at + 4 > self.end {
            return Ok(None);
        }
        if at < self.at || at + 4 > self.at + self.bytes.len() as u64 {
            self.from.seek(SeekFrom::Start(at))?;
            self.bytes.resize((self.end - at).min(64 * 1024) as usize, 0);
            self.from.read_exact(&mut self.bytes)?;
            self.at = at;
        }
        let i = (at - self.at) as usize;
        Ok(Some(self.bytes[i..i + 4].try_into().expect("four bytes")))
    }
}

fn id3(words: Words) -> Vec<u8> {
    let seven = |n: usize| [(n >> 21) as u8 & 0x7F, (n >> 14) as u8 & 0x7F, (n >> 7) as u8 & 0x7F, n as u8 & 0x7F];
    let mut frames = Vec::new();
    for (id, text) in [(b"TIT2", words.title), (b"TPE1", words.artist), (b"TALB", words.album)] {
        if !text.is_empty() {
            frames.extend_from_slice(id);
            frames.extend_from_slice(&seven(text.len() + 1));
            // (No flags; the words in UTF-8.)
            frames.extend_from_slice(&[0, 0, 3]);
            frames.extend_from_slice(text.as_bytes());
        }
    }
    let mut tag = b"ID3\x04\x00\x00".to_vec();
    tag.extend_from_slice(&seven(frames.len()));
    tag.extend(frames);
    tag
}

// ---- FLAC

fn flac<R: Read + Seek>(from: &mut R, start: u64, end: u64, words: Words) -> Result<Plan, Unfit> {
    let mut at = start + 4;
    let mut kept: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut blocks = 0;
    loop {
        blocks += 1;
        if blocks > MOST_BLOCKS {
            return Err(Unfit::Broken);
        }
        let mut h = [0u8; 4];
        from.seek(SeekFrom::Start(at))?;
        from.read_exact(&mut h)?;
        let (last, kind, len) = (h[0] & 0x80 != 0, h[0] & 0x7F, u64::from(h[1]) << 16 | u64::from(h[2]) << 8 | u64::from(h[3]));
        if at + 4 + len > end || kind == 0x7F || kept.is_empty() != (kind == 0) || kind == 0 && len != 34 {
            return Err(Unfit::Broken);
        }
        // (One table of seek points at most, of whole points.)
        if kind == 3 && (kept.len() > 1 || len % 18 != 0 || len > MOST_SEEK) {
            return Err(Unfit::Broken);
        }
        // Its stream's description, and its seek points.
        if kind == 0 || kind == 3 {
            let mut block = vec![0u8; len as usize];
            from.read_exact(&mut block)?;
            kept.push((kind, block));
        }
        at += 4 + len;
        if last {
            break;
        }
    }
    let mut sync = [0u8; 2];
    from.seek(SeekFrom::Start(at))?;
    from.read_exact(&mut sync)?;
    if sync[0] != 0xFF || sync[1] & 0xFE != 0xF8 {
        return Err(Unfit::Broken);
    }
    let end = before_tags(from, at, end)?;
    kept.push((4, comments(words)));
    let mut head = b"fLaC".to_vec();
    let last = kept.len() - 1;
    for (i, (kind, block)) in kept.into_iter().enumerate() {
        let n = (block.len() as u32).to_be_bytes();
        head.extend_from_slice(&[kind | if i == last { 0x80 } else { 0 }, n[1], n[2], n[3]]);
        head.extend(block);
    }
    Ok(Plan { kind: Kind::Flac, pieces: vec![Piece::New(head), Piece::Sound { at, len: end - at }] })
}

/// Where the sound ends, before any tag some tool put behind it.
fn before_tags<R: Read + Seek>(from: &mut R, start: u64, mut end: u64) -> Result<u64, Unfit> {
    for _ in 0..=MOST_TAGS {
        let was = end;
        if end - start > 128 {
            let mut t = [0u8; 3];
            from.seek(SeekFrom::Start(end - 128))?;
            from.read_exact(&mut t)?;
            if &t == b"TAG" {
                end -= 128;
            }
        }
        if end - start > 32 {
            let mut t = [0u8; 32];
            from.seek(SeekFrom::Start(end - 32))?;
            from.read_exact(&mut t)?;
            if t.starts_with(b"APETAGEX") {
                let size = u64::from(u32::from_le_bytes([t[12], t[13], t[14], t[15]])) + if t[23] & 0x80 != 0 { 32 } else { 0 };
                end = end.checked_sub(size.max(32)).filter(|e| *e > start).ok_or(Unfit::Broken)?;
            }
        }
        if end == was {
            return Ok(end);
        }
    }
    Err(Unfit::Broken)
}

fn comments(words: Words) -> Vec<u8> {
    fn put(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    let said: Vec<String> = [("TITLE", words.title), ("ARTIST", words.artist), ("ALBUM", words.album)].into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={v}")).collect();
    let mut out = Vec::new();
    put(&mut out, "noobify");
    out.extend_from_slice(&(said.len() as u32).to_le_bytes());
    for s in said {
        put(&mut out, &s);
    }
    out
}

// ---- M4A

/// The most a file's own index may be: a day of sound has about 15 MB of it, and twice
/// that when each bit of it is listed alone.
const MOST_INDEX: u64 = 32 * 1024 * 1024;

/// A box: its name, where its inside starts and where it ends, from `at`.
fn atom(b: &[u8], at: usize, end: usize) -> Option<([u8; 4], usize, usize)> {
    let h = b.get(at..at + 8).filter(|_| at + 8 <= end)?;
    let size = u32::from_be_bytes(h[..4].try_into().ok()?) as usize;
    let name = h[4..8].try_into().ok()?;
    let (inside, size) = match size {
        0 => (at + 8, end - at),
        1 => (at + 16, usize::try_from(u64::from_be_bytes(b.get(at + 8..at + 16)?.try_into().ok()?)).ok()?),
        n => (at + 8, n),
    };
    let to = at.checked_add(size)?;
    (inside <= to && to <= end).then_some((name, inside, to))
}

/// The boxes from `at` to `end`, one after another: none when they don't add up, or are
/// more than any file has.
fn atoms(b: &[u8], mut at: usize, end: usize) -> Option<Vec<([u8; 4], usize, usize, usize)>> {
    let mut all = Vec::new();
    while at < end {
        // (A lone zero word may close a list of boxes.)
        if end - at < 8 {
            return b[at..end].iter().all(|b| *b == 0).then_some(all);
        }
        let (name, inside, to) = atom(b, at, end).filter(|_| all.len() < MOST_BOXES)?;
        all.push((name, at, inside, to));
        at = to;
    }
    Some(all)
}

/// Makes the box from `at` to `end` one of nothing, as long as it was.
fn blank(b: &mut [u8], at: usize, end: usize) {
    let size = (end - at) as u32;
    b[at..end].fill(0);
    b[at..at + 4].copy_from_slice(&size.to_be_bytes());
    b[at + 4..at + 8].copy_from_slice(b"free");
}

/// Leaves the first `keep` bytes of a box's inside, and makes the rest one of nothing.
fn trim(b: &mut [u8], at: usize, inside: usize, to: usize, keep: usize) {
    let end = inside + keep;
    b[end..to].fill(0);
    // (Too little for a box of its own, it stays with this one, as zeros.)
    let apart = to - end >= 8;
    if inside - at == 8 {
        b[at..at + 4].copy_from_slice(&((if apart { end } else { to } - at) as u32).to_be_bytes());
        if apart {
            blank(b, end, to);
        }
    }
}

/// A file's first box, saying only brands that are known: they are how a player tells
/// what it is, and are four letters of anyone's choice.
fn brands(b: &mut [u8], inside: usize) -> Result<(), Unfit> {
    const KNOWN: [&[u8; 4]; 14] = [b"M4A ", b"M4B ", b"M4P ", b"M4V ", b"mp41", b"mp42", b"isom", b"iso2", b"iso4", b"iso5", b"iso6", b"qt  ", b"dash", b"3gp4"];
    if b.len() < inside + 8 || !(b.len() - inside).is_multiple_of(4) {
        return Err(Unfit::Broken);
    }
    for (i, word) in b[inside..].chunks_exact_mut(4).enumerate() {
        if i == 1 {
            word.fill(0);
        } else if !KNOWN.iter().any(|k| word == *k) && word != [0; 4] {
            word.copy_from_slice(b"isom");
        }
    }
    Ok(())
}

fn m4a<R: Read + Seek>(from: &mut R, end: u64) -> Result<Plan, Unfit> {
    // The boxes of the file itself: what each is, where it starts, its inside and end.
    let mut top: Vec<([u8; 4], u64, u64, u64)> = Vec::new();
    let mut at = 0;
    while at < end {
        if end - at < 8 || top.len() >= MOST_BOXES {
            return Err(Unfit::Broken);
        }
        let mut h = [0u8; 16];
        from.seek(SeekFrom::Start(at))?;
        let n = (end - at).min(16) as usize;
        from.read_exact(&mut h[..n])?;
        let name: [u8; 4] = h[4..8].try_into().expect("four bytes");
        let (inside, size) = match u32::from_be_bytes(h[..4].try_into().expect("four bytes")) {
            0 => (at + 8, end - at),
            1 if n == 16 => (at + 16, u64::from_be_bytes(h[8..].try_into().expect("eight bytes"))),
            n => (at + 8, u64::from(n)),
        };
        let to = at.checked_add(size).filter(|to| *to <= end && *to >= inside).ok_or(Unfit::Broken)?;
        top.push((name, at, inside, to));
        at = to;
    }
    if top.iter().any(|t| &t.0 == b"moof") {
        return Err(Unfit::Kind);
    }
    let [moov] = top.iter().filter(|t| &t.0 == b"moov").collect::<Vec<_>>()[..] else { return Err(Unfit::Broken) };
    if moov.3 - moov.1 > MOST_INDEX {
        return Err(Unfit::Broken);
    }
    let mut index = vec![0u8; (moov.3 - moov.1) as usize];
    from.seek(SeekFrom::Start(moov.1))?;
    from.read_exact(&mut index)?;
    let inside = (moov.2 - moov.1) as usize;
    let sound = clean_index(&mut index, inside)?;
    let mut pieces = Vec::new();
    for (name, at, inside, to) in &top {
        match name {
            b"ftyp" => {
                let mut b = vec![0u8; (to - at).min(1024) as usize];
                if b.len() as u64 != to - at {
                    return Err(Unfit::Broken);
                }
                from.seek(SeekFrom::Start(*at))?;
                from.read_exact(&mut b)?;
                brands(&mut b, (inside - at) as usize)?;
                pieces.push(Piece::New(b));
            }
            b"moov" => pieces.push(Piece::New(std::mem::take(&mut index))),
            b"mdat" => {
                let mut head = vec![0u8; (inside - at) as usize];
                from.seek(SeekFrom::Start(*at))?;
                from.read_exact(&mut head)?;
                pieces.push(Piece::New(head));
                // What the sound track points to, and zeros between.
                let mut here = *inside;
                let first = sound.partition_point(|(_, b)| *b <= *inside);
                for (a, b) in sound[first..].iter().take_while(|(a, _)| *a < *to) {
                    if a < inside || b > to {
                        return Err(Unfit::Broken);
                    }
                    if *a > here {
                        pieces.push(Piece::Zeros(a - here));
                    }
                    pieces.push(Piece::Sound { at: *a, len: b - a });
                    here = *b;
                }
                if *to > here {
                    pieces.push(Piece::Zeros(to - here));
                }
            }
            _ => {
                let size = to - at;
                match u32::try_from(size) {
                    Ok(n) => {
                        pieces.push(Piece::New([&n.to_be_bytes()[..], b"free"].concat()));
                        pieces.push(Piece::Zeros(size - 8));
                    }
                    Err(_) => {
                        pieces.push(Piece::New([&1u32.to_be_bytes()[..], b"free", &size.to_be_bytes()[..]].concat()));
                        pieces.push(Piece::Zeros(size - 16));
                    }
                }
            }
        }
    }
    let heard: u64 = pieces.iter().map(|p| if let Piece::Sound { len, .. } = p { *len } else { 0 }).sum();
    // (Everything it points to is in the file, and it points to something.)
    if heard == 0 || heard != sound.iter().map(|(a, b)| b - a).sum::<u64>() {
        return Err(Unfit::Broken);
    }
    Ok(Plan { kind: Kind::M4a, pieces })
}

/// Leaves in a file's index only what its sound needs; where that sound is in the file,
/// in order and with no two stretches touching.
fn clean_index(b: &mut [u8], inside: usize) -> Result<Vec<(u64, u64)>, Unfit> {
    let broken = || Unfit::Broken;
    let end = b.len();
    let mut sound = Vec::new();
    for (name, at, inside, to) in atoms(b, inside, end).ok_or_else(broken)? {
        match &name {
            b"mvhd" => clean_leaf(b, &name, at, inside, to)?,
            b"trak" => {
                // (A track of pictures or of chapters' names isn't the sound.)
                if sound.is_empty() && handler(b, inside, to).ok_or_else(broken)? == *b"soun" {
                    clean_track(b, &name, inside, to)?;
                    sound = chunks(b, inside, to)?;
                } else {
                    blank(b, at, to);
                }
            }
            _ => blank(b, at, to),
        }
    }
    sound.sort_unstable();
    let mut all: Vec<(u64, u64)> = Vec::new();
    for (a, z) in sound {
        match all.last_mut() {
            Some(last) if a < last.1 => return Err(Unfit::Broken),
            Some(last) if a == last.1 => last.1 = z,
            _ => all.push((a, z)),
        }
    }
    Ok(all)
}

/// The inside of the first box at `path` from `at`.
fn find(b: &[u8], mut at: usize, mut end: usize, path: &[&[u8; 4]]) -> Option<(usize, usize)> {
    for want in path {
        let (_, _, inside, to) = atoms(b, at, end)?.into_iter().find(|a| a.0 == **want)?;
        (at, end) = (inside, to);
    }
    Some((at, end))
}

fn handler(b: &[u8], at: usize, end: usize) -> Option<[u8; 4]> {
    let (at, end) = find(b, at, end, &[b"mdia", b"hdlr"])?;
    b.get(at + 8..at + 12).filter(|_| at + 12 <= end)?.try_into().ok()
}

/// When a file was made and last changed, taken out of a box that opens with both.
fn undate(b: &mut [u8], at: usize, end: usize) -> Result<(), Unfit> {
    let both = if b.get(at) == Some(&1) { 16 } else { 8 };
    b.get_mut(at + 4..at + 4 + both).filter(|_| at + 4 + both <= end).ok_or(Unfit::Broken)?.fill(0);
    Ok(())
}

/// What a box of the sound's track holds that the sound needs. Which box may be in which
/// is said here alone: so none is in one of its own name, and how deep they go is never
/// the file's say.
fn holds(name: &[u8; 4]) -> &'static [&'static [u8; 4]] {
    match name {
        b"trak" => &[b"tkhd", b"edts", b"mdia"],
        b"edts" => &[b"elst"],
        b"mdia" => &[b"mdhd", b"hdlr", b"minf"],
        b"minf" => &[b"smhd", b"dinf", b"stbl"],
        b"dinf" => &[b"dref"],
        b"stbl" => &[b"stsd", b"stts", b"stsc", b"stsz", b"stco", b"co64"],
        _ => &[],
    }
}

fn clean_track(b: &mut [u8], of: &[u8; 4], at: usize, end: usize) -> Result<(), Unfit> {
    let mut had: Vec<[u8; 4]> = Vec::new();
    for (name, at, inside, to) in atoms(b, at, end).ok_or(Unfit::Broken)? {
        let more = !holds(&name).is_empty();
        if holds(of).contains(&&name) {
            // (Two of one: which of them a player goes by is anyone's guess.)
            if had.contains(&name) {
                return Err(Unfit::Broken);
            }
            had.push(name);
            if more { clean_track(b, &name, inside, to)? } else { clean_leaf(b, &name, at, inside, to)? }
        } else if more {
            return Err(Unfit::Broken);
        } else {
            blank(b, at, to);
        }
    }
    Ok(())
}

/// Leaves of a box that holds no others what it is there for, at the length that has.
fn clean_leaf(b: &mut [u8], name: &[u8; 4], at: usize, inside: usize, to: usize) -> Result<(), Unfit> {
    let has = (to - inside) as u64;
    let word = |i: usize| b.get(inside + i..inside + i + 4).filter(|_| inside + i + 4 <= to).map(|w| u64::from(u32::from_be_bytes(w.try_into().expect("four bytes")))).ok_or(Unfit::Broken);
    let long = has > 0 && b[inside] == 1;
    // A box of one size, and a list as long as it says.
    let one = |n: u64| Ok(n.min(has));
    let list = |from: u64, n: u64, each: u64| Some(from + n * each).filter(|n| *n <= has).ok_or(Unfit::Broken);
    let keep = match name {
        b"mvhd" => one(if long { 112 } else { 100 }),
        b"tkhd" => one(if long { 96 } else { 84 }),
        b"mdhd" => one(if long { 36 } else { 24 }),
        b"smhd" => one(8),
        b"hdlr" => one(25),
        b"elst" => list(8, word(4)?, if long { 20 } else { 12 }),
        b"stts" => list(8, word(4)?, 8),
        b"stsc" => list(8, word(4)?, 12),
        b"stsz" => list(12, if word(4)? == 0 { word(8)? } else { 0 }, 4),
        b"stco" => list(8, word(4)?, 4),
        b"co64" => list(8, word(4)?, 8),
        b"dref" => list(20, 0, 0),
        b"stsd" => return clean_kinds(b, inside, to),
        _ => Err(Unfit::Broken),
    }? as usize;
    match name {
        b"mvhd" | b"tkhd" | b"mdhd" => undate(b, inside, to)?,
        b"hdlr" if keep < 12 => return Err(Unfit::Broken),
        b"hdlr" => {
            // (Its name is whatever wrote the file, and so is its maker.)
            if &b[inside + 4..inside + 8] != b"mhlr" {
                b[inside + 4..inside + 8].fill(0);
            }
            b[inside + 12..inside + keep].fill(0);
        }
        // Where the sound is: in this file. (It may name another, by its whole path.)
        b"dref" => b[inside..inside + 20].copy_from_slice(b"\0\0\0\0\0\0\0\x01\0\0\0\x0curl \0\0\0\x01"),
        _ => {}
    }
    trim(b, at, inside, to, keep);
    Ok(())
}

/// How the sound is written, without who bought it.
fn clean_kinds(b: &mut [u8], at: usize, end: usize) -> Result<(), Unfit> {
    if end < at + 8 {
        return Err(Unfit::Broken);
    }
    for (name, _, inside, to) in atoms(b, at + 8, end).ok_or(Unfit::Broken)? {
        match &name {
            b"mp4a" | b"alac" | b"fLaC" | b"Opus" => {}
            b"drms" | b"enca" => return Err(Unfit::Locked),
            _ => return Err(Unfit::Kind),
        }
        let version = b.get(inside + 8..inside + 10).ok_or(Unfit::Broken)?;
        let fixed = match version { [0, 0] => 28, [0, 1] => 44, [0, 2] => 64, _ => return Err(Unfit::Broken) };
        if inside + fixed > to {
            return Err(Unfit::Broken);
        }
        // (Left empty by the format, and who made the encoder.)
        b[inside..inside + 6].fill(0);
        b[inside + 10..inside + 16].fill(0);
        clean_codec(b, inside + fixed, to, false)?;
    }
    Ok(())
}

/// What a decoder is told, from `at` to `end`. QuickTime keeps the same once more in a
/// box of its own, `wave`: that is looked through too, and no other in it.
fn clean_codec(b: &mut [u8], at: usize, end: usize, in_wave: bool) -> Result<(), Unfit> {
    for (name, at, inside, to) in atoms(b, at, end).ok_or(Unfit::Broken)? {
        let has = to - inside;
        let keep = match &name {
            b"wave" if !in_wave => {
                clean_codec(b, inside, to, true)?;
                continue;
            }
            b"esds" => Some(clean_esds(b, inside, to).ok_or(Unfit::Broken)?),
            b"alac" => Some(28),
            b"btrt" if !in_wave => Some(12),
            // (Its rest may be names its maker gave the channels.)
            b"chan" if !in_wave && has >= 16 => {
                // (How many names there are: none now.)
                b[inside + 12..inside + 16].fill(0);
                Some(16)
            }
            b"chan" if !in_wave => Some(12),
            b"dfLa" if !in_wave => {
                // FLAC's own blocks: the stream's description, as the last.
                if has < 42 || b[inside + 4] & 0x7F != 0 || b[inside + 5..inside + 8] != [0, 0, 34] {
                    return Err(Unfit::Broken);
                }
                b[inside + 4] = 0x80;
                Some(42)
            }
            b"dOps" if !in_wave => {
                if has < 11 {
                    return Err(Unfit::Broken);
                }
                Some(if b[inside + 10] == 0 { 11 } else { 13 + usize::from(b[inside + 1]) })
            }
            b"frma" if in_wave => Some(4),
            // (An empty one, and the end of the list.)
            b"mp4a" | b"\0\0\0\0" if in_wave => Some(0),
            _ => None,
        };
        match keep {
            Some(keep) if keep <= has => trim(b, at, inside, to, keep),
            Some(_) => return Err(Unfit::Broken),
            None => blank(b, at, to),
        }
    }
    Ok(())
}

/// One of MPEG's own descriptions at `at`: its number, and where its inside is.
fn described(b: &[u8], at: usize, end: usize) -> Option<(u8, usize, usize)> {
    let b = &b[..end];
    let (tag, mut len) = (*b.get(at)?, 0);
    for i in 1..=4 {
        let n = *b.get(at + i)?;
        len = len << 7 | usize::from(n & 0x7F);
        if n & 0x80 == 0 {
            let to = at + i + 1 + len;
            return (to <= end).then_some((tag, at + i + 1, to));
        }
    }
    None
}

/// Writes an AAC's description anew: the decoder's numbers and nothing else (it has room
/// for an address, and for parts of anyone's own). How long it is now.
fn clean_esds(b: &mut [u8], at: usize, end: usize) -> Option<usize> {
    fn said(tag: u8, inside: &[u8]) -> Vec<u8> {
        let n = inside.len();
        let mut out = vec![tag];
        for shift in [21, 14, 7] {
            if n >> shift > 0 {
                out.push((n >> shift) as u8 & 0x7F | 0x80);
            }
        }
        out.push(n as u8 & 0x7F);
        out.extend_from_slice(inside);
        out
    }
    let (3, es, es_end) = described(b, at + 4, end)? else { return None };
    let id = b[..es_end].get(es..es + 2)?.to_vec();
    let flags = *b[..es_end].get(es + 2)?;
    let mut at_in = es + 3 + if flags & 0x80 != 0 { 2 } else { 0 };
    if flags & 0x40 != 0 {
        at_in += 1 + usize::from(*b[..es_end].get(at_in)?);
    }
    at_in += if flags & 0x20 != 0 { 2 } else { 0 };
    let (mut decoder, mut sync) = (None, false);
    while at_in < es_end {
        let (tag, inside, to) = described(b, at_in, es_end)?;
        match tag {
            4 if decoder.is_none() => {
                let mut made = b[..to].get(inside..inside + 13)?.to_vec();
                let mut at_in = inside + 13;
                while at_in < to {
                    let (tag, inside, to) = described(b, at_in, to)?;
                    if tag == 5 {
                        made.extend(said(5, &b[inside..to]));
                        break;
                    }
                    at_in = to;
                }
                decoder = Some(made);
            }
            6 => sync = true,
            _ => {}
        }
        at_in = to;
    }
    let mut made = [&id[..], &[0], &said(4, &decoder?)].concat();
    if sync {
        made.extend_from_slice(&[6, 1, 2]);
    }
    let made = [&[0; 4][..], &said(3, &made)].concat();
    b[at..].get_mut(..made.len()).filter(|_| at + made.len() <= end)?.copy_from_slice(&made);
    Some(made.len())
}

/// Each stretch of the file the track's sound is in.
fn chunks(b: &[u8], at: usize, end: usize) -> Result<Vec<(u64, u64)>, Unfit> {
    let table = |name: &[u8; 4]| find(b, at, end, &[b"mdia", b"minf", b"stbl", name]);
    let word = |at: usize, end: usize| b.get(at..at + 4).filter(|_| at + 4 <= end).map(|w| u32::from_be_bytes(w.try_into().expect("four bytes"))).ok_or(Unfit::Broken);
    // Where each stretch starts.
    let (starts, wide) = match (table(b"stco"), table(b"co64")) {
        (Some(t), _) => (t, false),
        (_, Some(t)) => (t, true),
        _ => return Err(Unfit::Broken),
    };
    let n = word(starts.0 + 4, starts.1)? as usize;
    if n == 0 || n > (starts.1 - starts.0) / 4 {
        return Err(Unfit::Broken);
    }
    // How many samples each has: told for the first of every run alike.
    let runs = table(b"stsc").ok_or(Unfit::Broken)?;
    let m = word(runs.0 + 4, runs.1)? as usize;
    if m == 0 || m > (runs.1 - runs.0) / 12 {
        return Err(Unfit::Broken);
    }
    let run = |i: usize| -> Result<(usize, u64), Unfit> { Ok((word(runs.0 + 8 + i * 12, runs.1)? as usize, u64::from(word(runs.0 + 12 + i * 12, runs.1)?))) };
    // How long each sample is: one length for all, or each its own.
    let sizes = table(b"stsz").ok_or(Unfit::Broken)?;
    let (same, samples) = (word(sizes.0 + 4, sizes.1)?, u64::from(word(sizes.0 + 8, sizes.1)?));
    let (mut sample, mut at_run) = (0u64, 0);
    let mut out: Vec<(u64, u64)> = Vec::new();
    for chunk in 1..=n {
        while at_run + 1 < m && run(at_run + 1)?.0 <= chunk {
            at_run += 1;
        }
        let count = run(at_run)?.1;
        if sample + count > samples {
            return Err(Unfit::Broken);
        }
        let mut len = 0u64;
        if same > 0 {
            len = count * u64::from(same);
        } else {
            for i in sample..sample + count {
                len += u64::from(word(sizes.0 + 12 + i as usize * 4, sizes.1)?);
            }
        }
        sample += count;
        let from = if wide {
            u64::from(word(starts.0 + 8 + (chunk - 1) * 8, starts.1)?) << 32 | u64::from(word(starts.0 + 12 + (chunk - 1) * 8, starts.1)?)
        } else {
            u64::from(word(starts.0 + 8 + (chunk - 1) * 4, starts.1)?)
        };
        if len > 0 {
            let to = from.checked_add(len).ok_or(Unfit::Broken)?;
            let stretches = out.len();
            match out.last_mut() {
                Some(last) if last.1 == from => last.1 = to,
                _ if stretches >= MOST_STRETCHES => return Err(Unfit::Broken),
                _ => out.push((from, to)),
            }
        }
    }
    Ok(out)
}

/// A clean copy, whole, in memory (for tests and small things).
#[cfg(test)]
pub fn cleaned(bytes: &[u8], words: Words) -> Result<Vec<u8>, Unfit> {
    let mut from = io::Cursor::new(bytes);
    let plan = plan(&mut from, words)?;
    let mut out = Vec::new();
    plan.copy(&mut from, |b| Ok(out.extend_from_slice(b)), false, |_| true)?;
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const SECRETS: [&str; 5] = ["buyer@example.org", "C:\\Users\\someone\\Music", "played 99 times", "Order 12345", "Ripped by Someone"];

    /// An MP3 of `n` frames of 128 kbps sound, each marked, tagged before and behind.
    pub fn mp3(n: usize, seed: u8, tagged: bool) -> Vec<u8> {
        let mut out = Vec::new();
        if tagged {
            let secret = SECRETS.join("\n");
            let mut body = b"COMM".to_vec();
            body.extend_from_slice(&(secret.len() as u32 + 1).to_be_bytes());
            body.extend_from_slice(&[0, 0, 0]);
            body.extend_from_slice(secret.as_bytes());
            let n = body.len();
            out.extend_from_slice(b"ID3\x03\x00\x00");
            out.extend_from_slice(&[0, 0, (n >> 7) as u8, n as u8 & 0x7F]);
            out.extend(body);
        }
        for i in 0..n {
            let mut f = vec![0xFF, 0xFB, 0x90, 0x00];
            f.extend((0..413).map(|k| (k as u8).wrapping_mul(3).wrapping_add(seed).wrapping_add(i as u8) & 0x7F));
            out.extend(f);
        }
        if tagged {
            out.extend_from_slice(b"APETAGEX played 99 times");
            let mut t = b"TAG".to_vec();
            t.extend_from_slice(b"Ripped by Someone");
            t.resize(128, 0);
            out.extend(t);
        }
        out
    }

    /// A FLAC with a comment block, a picture and a tool's own block.
    pub fn flac(seed: u8, tagged: bool) -> Vec<u8> {
        let mut out = b"fLaC".to_vec();
        let mut block = |last: bool, kind: u8, b: &[u8]| {
            out.push(kind | if last { 0x80 } else { 0 });
            out.extend_from_slice(&(b.len() as u32).to_be_bytes()[1..]);
            out.extend_from_slice(b);
        };
        let mut info = [0u8; 34];
        info[..4].copy_from_slice(&[16, 0, 16, 0]);
        info[10..14].copy_from_slice(&[0x0A, 0xC4, 0x42, 0xF0]);
        info[17] = seed;
        block(!tagged, 0, &info);
        if tagged {
            block(false, 4, SECRETS.join("\n").as_bytes());
            block(false, 2, b"tool Ripped by Someone");
            block(true, 1, &[0; 40]);
        }
        out.extend_from_slice(&[0xFF, 0xF8]);
        out.extend((0..5000u32).map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed)));
        out
    }

    /// An AAC's description: whole, with a decoder's two bytes, and an address behind.
    fn esds() -> Vec<u8> {
        let decoder = [&[4, 17, 0x40, 0x15][..], &[0; 11], &[5, 2, 0x12, 0x10]].concat();
        let own = [&[0x40][..], &[17], b"buyer@example.org"].concat();
        let all = [&[0, 1, 0][..], &decoder, &[6, 1, 2], &own].concat();
        boxed(b"esds", &[&[0; 4][..], &[3, 0x80, 0x80, all.len() as u8], &all].concat())
    }

    pub fn boxed(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat()
    }

    /// An M4A as a store sells it: who bought it in three places, a track of chapters,
    /// and dates.
    pub fn m4a(seed: u8, kind: &[u8; 4]) -> Vec<u8> {
        m4a_with(seed, kind, &[], &[], &[])
    }

    /// And with more boxes: after the decoder's, and in the sound's `minf` and `trak`.
    pub fn m4a_with(seed: u8, kind: &[u8; 4], decoder: &[u8], minf: &[u8], trak: &[u8]) -> Vec<u8> {
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
        let ftyp = boxed(b"ftyp", b"M4A \0\0\0\0M4A mp42");
        let sound: Vec<u8> = (0..4000u32).map(|i| (i as u8).wrapping_mul(11).wrapping_add(seed)).collect();
        let chapter = b"Order 12345 chapter";
        let mdat_at = ftyp.len() + 8;
        let mdat = boxed(b"mdat", &[&sound[..2000], chapter, &sound[2000..]].concat());
        let track = |kind: &[u8; 4], entry: Vec<u8>, chunks: Vec<u32>, sizes: Vec<u32>| {
            let n = chunks.len() as u32;
            let stbl = [
                boxed(b"stsd", &[words(&[0, 1]), entry].concat()),
                boxed(b"stts", &words(&[0, 1, sizes.len() as u32, 1024])),
                boxed(b"stsc", &words(&[0, 1, 1, sizes.len() as u32 / n, 1])),
                boxed(b"stsz", &[words(&[0, 0, sizes.len() as u32]), words(&sizes)].concat()),
                boxed(b"stco", &[words(&[0, n]), words(&chunks)].concat()),
            ].concat();
            let hdlr = [&words(&[0, 0])[..], kind, &[0; 12], b"Ripped by Someone\0"].concat();
            let mdia = [boxed(b"mdhd", &words(&[0, 0xDDDD_0001, 0xDDDD_0002, 44_100, 4096, 0])), boxed(b"hdlr", &hdlr), boxed(b"minf", &[boxed(b"stbl", &stbl), if kind == b"soun" { minf.to_vec() } else { Vec::new() }].concat())].concat();
            boxed(b"trak", &[boxed(b"tkhd", &words(&[7, 0xDDDD_0003, 0xDDDD_0004, 1, 0, 4096])), boxed(b"mdia", &mdia), boxed(b"udta", b"Ripped by Someone"), if kind == b"soun" { trak.to_vec() } else { Vec::new() }].concat())
        };
        let fixed = [0u8; 28];
        let entry = boxed(kind, &[&fixed[..], &esds(), &boxed(b"pinf", b"buyer@example.org"), decoder].concat());
        let at = mdat_at as u32;
        let moov = [
            boxed(b"mvhd", &words(&[0, 0xDDDD_0005, 0xDDDD_0006, 1000, 92])),
            track(b"soun", entry, vec![at, at + 2000 + chapter.len() as u32], vec![1000; 4]),
            track(b"text", boxed(b"text", &[0; 16]), vec![at + 2000], vec![chapter.len() as u32]),
            boxed(b"udta", &boxed(b"meta", SECRETS.join("\n").as_bytes())),
        ].concat();
        [ftyp, mdat, boxed(b"moov", &moov), boxed(b"uuid", b"0123456789abcdef buyer@example.org")].concat()
    }

    const WORDS: Words = Words { title: "T\u{ef}tle", artist: "Artist", album: "Album" };

    fn tells(b: &[u8]) -> Option<&'static str> {
        SECRETS.into_iter().find(|s| b.windows(s.len()).any(|w| w == s.as_bytes()))
    }

    #[test]
    fn a_clean_copy_has_the_sound_and_nothing_of_its_owner() {
        for (file, kind) in [(mp3(40, 1, true), Kind::Mp3), (flac(2, true), Kind::Flac), (m4a(3, b"mp4a"), Kind::M4a)] {
            assert!(tells(&file).is_some());
            let copy = cleaned(&file, WORDS).unwrap();
            assert_eq!(tells(&copy), None, "{kind:?}");
            assert!(!copy.windows(2).any(|w| w == [0xDD, 0xDD]), "{kind:?} keeps its dates");
            let plan = plan(&mut io::Cursor::new(&copy), WORDS).unwrap();
            assert_eq!((plan.kind, plan.bytes()), (kind, copy.len() as u64));
            // Cleaned again, it is the same: nothing is left to take out.
            assert_eq!(cleaned(&copy, WORDS).unwrap(), copy, "{kind:?}");
        }
        // The sound is all there, as it was.
        let (plain, tagged) = (mp3(40, 1, false), mp3(40, 1, true));
        assert!(cleaned(&tagged, WORDS).unwrap().ends_with(&plain));
        assert!(cleaned(&flac(2, true), WORDS).unwrap().ends_with(&flac(2, false)[42..]));
        let (was, now) = (m4a(3, b"mp4a"), cleaned(&m4a(3, b"mp4a"), WORDS).unwrap());
        assert_eq!(was.len(), now.len(), "what points into an M4A still points at the same");
        assert_eq!(was[32..2032], now[32..2032]);
        assert_eq!(was[2051..4051], now[2051..4051]);
        assert!(now[2032..2051].iter().all(|b| *b == 0), "a chapter's name");
    }

    /// What a box may name of its maker's computer, and what is in a box that is taken over
    /// only in part.
    #[test]
    fn boxes_that_are_needed_are_kept_without_what_is_not() {
        let url = boxed(b"url ", &[&[0; 4][..], b"file:///C:\\Users\\someone\\Music/x.mov\0"].concat());
        let alias = boxed(b"alis", b"\0\0\0\0 Order 12345 ");
        let dinf = boxed(b"dinf", &boxed(b"dref", &[&[0, 0, 0, 0, 0, 0, 0, 2][..], &url, &alias].concat()));
        let smhd = boxed(b"smhd", &[&[0; 8][..], b"Ripped by Someone"].concat());
        let wave = boxed(b"wave", &[boxed(b"frma", b"mp4a"), boxed(b"mp4a", b"Order 12345"), esds(), boxed(b"priv", b"buyer@example.org"), boxed(b"wave", b"Ripped by Someone"), boxed(b"\0\0\0\0", b"")].concat());
        let chan = boxed(b"chan", &[&[0, 0, 0, 0, 0, 0x65, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1][..], b"Ripped by Someone"].concat());
        let flac = boxed(b"dfLa", &[&[0, 0, 0, 0, 0, 0, 0, 34][..], &[7; 34], &[0x84, 0, 0, 17], b"Ripped by Someone"].concat());
        let whole = m4a_with(3, b"mp4a", &[wave, chan, flac].concat(), &[smhd, dinf].concat(), &[]);
        let copy = cleaned(&whole, WORDS).unwrap();
        assert_eq!((tells(&whole).is_some(), tells(&copy)), (true, None));
        for gone in [&b"file:"[..], b"alis", b"priv", b"pinf", b"example"] {
            assert!(!copy.windows(gone.len()).any(|w| w == gone), "{:?}", String::from_utf8_lossy(gone));
        }
        let has = |what: &[u8]| copy.windows(what.len()).any(|w| w == what);
        assert!(has(b"\0\0\0\x1cdref\0\0\0\0\0\0\0\x01\0\0\0\x0curl \0\0\0\x01"), "the sound is in this file");
        assert!(has(&[&b"dfLa\0\0\0\0\x80\0\0\x22"[..], &[7; 34]].concat()) && has(b"wave\0\0\0\x0cfrmamp4a"));
        assert!(has(b"\0\0\0\x18chan\0\0\0\0\0\x65\0\x02\0\0\0\0\0\0\0\0"), "which channels, and no names of them");
        // (The decoder's own numbers, in as few letters as they take.)
        assert_eq!(copy.windows(8).filter(|w| *w == b"\x05\x02\x12\x10\x06\x01\x02\0").count(), 2);
        assert_eq!((copy.len(), cleaned(&copy, WORDS).unwrap()), (whole.len(), copy));
    }

    /// Boxes in boxes of their own kind, as deep as a file can have them; and two where
    /// there is one.
    #[test]
    fn boxes_without_end_are_a_broken_file() {
        let mut deep = Vec::new();
        for i in 0..40_000u32 {
            deep.extend_from_slice(&((40_000 - i) * 8).to_be_bytes());
            deep.extend_from_slice(b"mdia");
        }
        assert_eq!(cleaned(&m4a_with(3, b"mp4a", &[], &[], &deep), WORDS), Err(Unfit::Broken));
        for of in [b"edts", b"minf", b"dinf", b"stbl"] {
            let mut deep = deep.clone();
            deep.chunks_exact_mut(8).for_each(|b| b[4..].copy_from_slice(of));
            assert_eq!(cleaned(&m4a_with(3, b"mp4a", &[], &deep, &[]), WORDS), Err(Unfit::Broken));
            assert!(cleaned(&m4a_with(3, b"mp4a", &deep, &[], &[]), WORDS).is_ok_and(|b| b.windows(4).filter(|w| w == of).count() <= 1));
        }
        let two = boxed(b"mdia", &boxed(b"hdlr", &[&[0; 8][..], b"soun", &[0; 13]].concat()));
        assert_eq!(cleaned(&m4a_with(3, b"mp4a", &[], &[], &two), WORDS), Err(Unfit::Broken));
    }

    /// A FLAC's seek points: one table, of whole points, and not without end.
    #[test]
    fn a_flac_has_one_table_of_seek_points() {
        let with = |tables: &[usize]| {
            let plain = flac(2, false);
            let mut out = plain[..42].to_vec();
            out[4] = 0;
            for (i, n) in tables.iter().enumerate() {
                out.extend_from_slice(&[if i + 1 == tables.len() { 0x83 } else { 3 }, (n >> 16) as u8, (n >> 8) as u8, *n as u8]);
                out.resize(out.len() + n, 9);
            }
            out.extend_from_slice(&plain[42..]);
            cleaned(&out, WORDS)
        };
        assert!(with(&[36]).is_ok_and(|b| b[42..46] == [3, 0, 0, 36]));
        assert!(with(&[0]).is_ok());
        for bad in [&[36, 36][..], &[0, 0], &[35], &[18 * 60_000], &[8 << 20, 8 << 20]] {
            assert_eq!(with(bad), Err(Unfit::Broken), "{bad:?}");
        }
    }

    #[test]
    fn a_new_tag_reads_as_one() {
        use lofty::file::TaggedFileExt;
        use lofty::tag::Accessor;
        for file in [mp3(40, 1, true), flac(2, true)] {
            let copy = cleaned(&file, WORDS).unwrap();
            let read = lofty::probe::Probe::new(io::Cursor::new(copy)).guess_file_type().unwrap().read().unwrap();
            let tag = read.primary_tag().unwrap();
            assert_eq!((tag.title().as_deref(), tag.artist().as_deref(), tag.album().as_deref()), (Some("T\u{ef}tle"), Some("Artist"), Some("Album")));
            assert_eq!(tag.comment(), None);
        }
    }

    #[test]
    fn what_is_not_a_song_is_told_by_what_is_in_it() {
        let kind = |b: &[u8]| plan(&mut io::Cursor::new(b), WORDS).map(|p| p.kind);
        assert_eq!(kind(b"MZ\x90\0 a program, whatever it is called ................."), Err(Unfit::Kind));
        assert_eq!(kind(b""), Err(Unfit::Kind));
        assert_eq!(kind(&[0xFF; 4000]), Err(Unfit::Kind));
        assert_eq!(kind(&vec![0; 400_000]), Err(Unfit::Kind));
        assert_eq!(kind(b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0"), Err(Unfit::Kind));
        // (Two frames of sound at the end of something else.)
        assert_eq!(kind(&[vec![7; 30_000], mp3(3, 0, false)].concat()), Err(Unfit::Kind));
        assert_eq!(kind(&m4a(0, b"drms")), Err(Unfit::Locked));
        assert_eq!(kind(&m4a(0, b"avc1")), Err(Unfit::Kind));
    }

    /// Cut short, or any byte of its index changed: never a panic, and never a copy that
    /// reaches outside the file.
    #[test]
    fn a_broken_file_is_refused_or_read_inside_its_bounds() {
        for whole in [mp3(12, 1, true), flac(2, true), m4a(3, b"mp4a")] {
            for cut in (0..whole.len()).step_by(97) {
                check(&whole[..cut]);
            }
            for at in 0..whole.len() {
                // (The sound itself is anything at all.)
                if at > 600 && at + 1600 < whole.len() && at % 61 != 0 {
                    continue;
                }
                for to in [0x00, 0xFF, 0x7F, whole[at] ^ 1] {
                    let mut bad = whole.clone();
                    bad[at] = to;
                    check(&bad);
                }
            }
        }
        fn check(b: &[u8]) {
            let Ok(plan) = plan(&mut io::Cursor::new(b), WORDS) else { return };
            for p in &plan.pieces {
                if let Piece::Sound { at, len } = p {
                    assert!(at + len <= b.len() as u64);
                }
            }
            assert!(plan.bytes() < b.len() as u64 * 2 + 4096);
        }
    }
}
