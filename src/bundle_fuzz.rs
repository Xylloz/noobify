//! Files made to harm, by the thousand: sound and playlist files broken at random (the same
//! way each time: every case has its number), and a few that say they hold far more than
//! they do. None may end the program, go on without end, or take more memory than is said
//! here; and what a broken one is cleaned to must be clean.

use super::*;
use crate::bundle_clean::cleaned;
use crate::bundle_clean::tests::{flac, m4a, mp3};
use serde_json::{Value, json};

/// Every allocation of this program, reckoned for the thread that made it.
pub(crate) mod heap {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static NOW: Cell<isize> = const { Cell::new(0) };
        static MOST: Cell<isize> = const { Cell::new(0) };
        /// How often anything was asked of the heap, or given back to it.
        static ASKED: Cell<usize> = const { Cell::new(0) };
    }

    fn by(n: isize) {
        let _ = ASKED.try_with(|asked| asked.set(asked.get() + 1));
        let _ = NOW.try_with(|now| {
            now.set(now.get() + n);
            let _ = MOST.try_with(|most| most.set(most.get().max(now.get())));
        });
    }

    struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            by(l.size() as isize);
            unsafe { System.alloc(l) }
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            by(l.size() as isize);
            unsafe { System.alloc_zeroed(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            by(-(l.size() as isize));
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
            by(new as isize - l.size() as isize);
            unsafe { System.realloc(p, l, new) }
        }
    }

    // (`memprobe` has a counter of its own, for the whole program.)
    #[cfg(not(feature = "memprobe"))]
    #[global_allocator]
    static A: Counting = Counting;

    /// How often `work` asked the heap for anything, or gave anything back.
    pub fn asked<T>(work: impl FnOnce() -> T) -> (T, usize) {
        let was = ASKED.get();
        let out = work();
        (out, ASKED.get() - was)
    }

    /// The most `work` had at once, on top of what there was.
    pub fn most<T>(work: impl FnOnce() -> T) -> (T, usize) {
        let was = NOW.get();
        MOST.set(was);
        let out = work();
        (out, (MOST.get() - was).max(0) as usize)
    }
}

/// The most a small file may take, whatever is in it: the parts it is read and written in.
const SMALL: usize = 4 * 1024 * 1024;
/// And any at all, of any size: an M4A's index, what it points to, and those parts.
const LARGE: usize = 96 * 1024 * 1024;

/// Numbers that look like chance and are the same each time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const WORTH: [u32; 12] = [0, 1, 7, 8, 9, 15, 16, 0x7F, 0xFFFF, 0x7FFF_FFFF, 0x8000_0000, u32::MAX];
const NAMES: [&[u8; 4]; 24] = [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"stsc", b"stsz", b"stco", b"co64", b"dinf", b"dref", b"edts", b"elst", b"hdlr", b"mp4a", b"esds", b"wave", b"dOps", b"dfLa", b"mdat", b"ftyp", b"free", b"moof"];

/// `b`, broken in one to four places.
fn broken(b: &[u8], dice: &mut Dice) -> Vec<u8> {
    let mut b = b.to_vec();
    for _ in 0..=dice.roll(4) {
        let len = b.len();
        if len < 16 {
            return b;
        }
        // (Half of them where a file says what it holds: at its start and its end.)
        let at = match dice.roll(4) { 0 => dice.roll(len.min(200)), 1 => len - 1 - dice.roll(len.min(1200)), _ => dice.roll(len) }.min(len - 8);
        let n = 1 + dice.roll(64.min(len - at - 1));
        match dice.roll(9) {
            0 => b[at] ^= 1 << dice.roll(8),
            1 => b[at] = [0, 0x7F, 0x80, 0xFF][dice.roll(4)],
            2 => b[at..at + 4].copy_from_slice(&WORTH[dice.roll(12)].to_be_bytes()),
            3 => b.truncate(at),
            4 => drop(b.drain(at..at + n)),
            5 => {
                let part = b[at..at + n].to_vec();
                let to = dice.roll(len);
                b.splice(to..to, part);
            }
            // A box's name for another, and its size a little off.
            6 | 7 => {
                let names: Vec<usize> = (4..len - 4).filter(|i| NAMES.iter().any(|n| b[*i..*i + 4] == n[..])).collect();
                if !names.is_empty() {
                    let at = names[dice.roll(names.len())];
                    if dice.roll(2) == 0 {
                        b[at..at + 4].copy_from_slice(NAMES[dice.roll(24)]);
                    } else {
                        let size = u32::from_be_bytes(b[at - 4..at].try_into().unwrap()).wrapping_add(dice.roll(25) as u32).wrapping_sub(12);
                        b[at - 4..at].copy_from_slice(&size.to_be_bytes());
                    }
                }
            }
            _ => b[at..at + n].fill(dice.roll(256) as u8),
        }
    }
    b
}

/// A bundle as anyone could make it by hand: every sum right, whatever is in it. (The
/// files' lengths are put in the list, for the songs that say they have one.)
pub(super) fn bundle_of(mut list: Value, covers: &[Vec<u8>], files: &[Vec<u8>]) -> Vec<u8> {
    let mut lengths = files.iter().map(Vec::len);
    for s in list["songs"].as_array_mut().into_iter().flatten().filter(|s| s["f"].is_string()) {
        s["n"] = lengths.next().unwrap_or(0).into();
    }
    if !covers.is_empty() {
        list["covers"] = covers.iter().map(Vec::len).collect::<Vec<_>>().into();
    }
    let text = serde_json::to_vec(&list).unwrap();
    let mut out = [&MAGIC[..], &VERSION.to_le_bytes(), &(text.len() as u32).to_le_bytes(), &text].concat();
    out.extend(Sha256::digest(&out));
    for part in covers.iter().chain(files) {
        out.extend_from_slice(part);
        out.extend(Sha256::digest(part));
    }
    out.extend_from_slice(&END);
    out
}

#[test]
fn broken_sound_never_harms() {
    let whole = [mp3(40, 1, true), flac(2, true), m4a(3, b"mp4a")];
    let words = Words { title: "Title", artist: "Artist", album: "" };
    let mut good = [0; 3];
    for case in 0..4500usize {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ (case as u64 + 1) * 0xD1B5);
        let b = broken(&whole[case % 3], &mut dice);
        let (copy, most) = heap::most(|| cleaned(&b, words));
        assert!(most < SMALL, "case {case}: {most} bytes of memory");
        let Ok(copy) = copy else { continue };
        good[case % 3] += 1;
        assert!(copy.len() <= b.len() + 4096, "case {case}: more than there was");
        assert_eq!(cleaned(&copy, words).as_deref(), Ok(&copy[..]), "case {case}: not clean yet");
        // (What reads its tags next: not ours, so it is given such files here too.)
        let _ = lofty::probe::Probe::new(io::Cursor::new(&copy)).guess_file_type().map(|p| p.read());
    }
    // (Some are still songs: not all was broken beyond reading.)
    assert!(good.iter().all(|n| *n > 50), "{good:?}");
}

#[test]
fn broken_playlist_files_never_harm() {
    let music = crate::store::test_run().join("bundle").join("fuzz");
    let _ = std::fs::remove_dir_all(&music);
    struct Bare;
    impl Shelf for Bare {
        fn had(&self, _: &Path, _: &Track) -> Option<Track> {
            None
        }
    }
    let whole = [mp3(20, 1, true), flac(2, true), m4a(3, b"mp4a")];
    let list = || json!({"title": "Mix", "songs": [{"t": "One", "a": "Me", "f": "mp3", "c": 0}, {"t": "Two", "f": "flac", "d": 1000}, {"t": "Three", "u": "youtube:dQw4w9WgXcQ"}, {"t": "Four", "f": "m4a"}]});
    let odd = [json!(null), json!(-1), json!(1e300), json!(u64::MAX), json!("../../x"), json!([[[]]]), json!({"f": "mp3"}), json!("exe"), json!("flac"), json!(""), json!("CON")];
    let (mut opened, mut refused) = (0, 0);
    for case in 0..1500usize {
        let mut dice = Dice(0xA076_1D64_78BD_642F ^ (case as u64 + 1) * 0x9E37);
        let mut files = whole.to_vec();
        let mut list = list();
        // Broken inside and sealed again; its list changed; or broken from without.
        let way = case % 3;
        if way == 0 {
            let n = dice.roll(3);
            files[n] = broken(&files[n], &mut dice);
        }
        if way == 1 {
            let (song, key) = (dice.roll(4), ["t", "a", "al", "d", "u", "f", "c", "n"][dice.roll(8)]);
            match dice.roll(4) {
                0 => list["title"] = odd[dice.roll(odd.len())].clone(),
                _ => list["songs"][song][key] = odd[dice.roll(odd.len())].clone(),
            }
        }
        let mut b = bundle_of(list, &[vec![0xFF; 300]], &files);
        if way == 2 {
            b = broken(&b, &mut dice);
        }
        let (got, most) = heap::most(|| open(&mut io::Cursor::new(&b), &music, &Bare, None, |_| true));
        assert!(most < SMALL, "case {case}: {most} bytes of memory");
        match got {
            Ok(got) => {
                opened += 1;
                for s in &got.songs {
                    if let Found::New { path, says, .. } = s {
                        let kept = std::fs::read(path).unwrap();
                        assert_eq!(cleaned(&kept, Words { title: &says.name, artist: &says.artists, album: &says.album }).as_ref(), Ok(&kept), "case {case}");
                    }
                }
                if let Some(folder) = got.folder.clone() {
                    assert_eq!(folder.parent(), Some(music.as_path()), "case {case}");
                    std::fs::remove_dir_all(folder).unwrap();
                }
            }
            Err(_) => refused += 1,
        }
        assert_eq!(std::fs::read_dir(&music).map_or(0, |d| d.count()), 0, "case {case} left something behind");
    }
    assert!(opened > 100 && refused > 500, "{opened} opened, {refused} refused");
}

/// A file of any length that is `head` and then the same again and again, and `tail`.
struct Endless {
    head: Vec<u8>,
    again: Vec<u8>,
    tail: Vec<u8>,
    len: u64,
    at: u64,
    reads: usize,
}

impl Endless {
    fn new(head: &[u8], again: &[u8], tail: &[u8], len: u64) -> Endless {
        Endless { head: head.into(), again: again.into(), tail: tail.into(), len, at: 0, reads: 0 }
    }
}

impl Read for Endless {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.reads += 1;
        assert!(self.reads < 100_000, "read without end");
        let n = b.len().min((self.len - self.at) as usize);
        let behind = self.len - self.tail.len() as u64;
        for b in &mut b[..n] {
            *b = match self.at {
                at if at < self.head.len() as u64 => self.head[at as usize],
                at if at >= behind => self.tail[(at - behind) as usize],
                at => self.again[((at - self.head.len() as u64) % self.again.len() as u64) as usize],
            };
            self.at += 1;
        }
        Ok(n)
    }
}

impl Seek for Endless {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = match to { SeekFrom::Start(n) => n, SeekFrom::End(n) => self.len.checked_add_signed(n).unwrap(), SeekFrom::Current(n) => self.at.checked_add_signed(n).unwrap() };
        Ok(self.at)
    }
}

/// Files of two gigabytes that are nothing but another tag, block or box, and indexes full
/// of them: refused after a look, not gone through.
#[test]
fn a_file_without_end_is_refused_at_once() {
    const GB: u64 = 1024 * 1024 * 1024;
    let tail = mp3(40, 1, false);
    let info = &flac(1, false)[..42];
    let flac_head = [&info[..4], &[0], &info[5..]].concat();
    let boxed = crate::bundle_clean::tests::boxed;
    let refused = |what: &str, file: &mut Endless| {
        let (plan, most) = heap::most(|| clean::plan(file, Words::default()));
        assert_eq!(plan.err(), Some(clean::Unfit::Broken), "{what}");
        assert!(most < LARGE, "{what}: {most} bytes of memory");
    };
    refused("tags", &mut Endless::new(b"", b"ID3\x03\0\0\0\0\0\0", &tail, GB * 2 / 10 * 10 + tail.len() as u64));
    refused("tags behind", &mut Endless::new(&flac(1, false), &[&b"TAG"[..], &[0; 125]].concat(), b"", GB * 2 / 128 * 128 + flac(1, false).len() as u64));
    refused("blocks", &mut Endless::new(&flac_head, &[1, 0, 0, 0], b"", GB * 2 + 42));
    refused("seek points", &mut Endless::new(&flac_head, &[&[3, 0xFF, 0xFF, 0xF6][..], &vec![0; 0xFF_FFF6]].concat(), b"", GB));
    // An M4A's index of 31 MB: boxes of nothing; and a track in seven million pieces.
    let index = 31 * 1024 * 1024u32;
    let ftyp = boxed(b"ftyp", b"M4A \0\0\0\0");
    let moov = [&ftyp[..], &index.to_be_bytes(), b"moov"].concat();
    refused("boxes", &mut Endless::new(&moov, b"\0\0\0\x08free", b"", u64::from(index) + ftyp.len() as u64));
    let n = 7_000_000u32;
    let words = |w: &[u32]| w.iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
    let stbl = [boxed(b"stsd", &[words(&[0, 1]), boxed(b"mp4a", &[0; 28])].concat()), boxed(b"stsc", &words(&[0, 1, 1, 1, 1])), boxed(b"stsz", &words(&[0, 1, n])), boxed(b"stco", &[words(&[0, n]), (0..n).flat_map(|i| (i * 2).to_be_bytes()).collect::<Vec<u8>>()].concat())].concat();
    let mdia = [boxed(b"hdlr", &[&[0; 8][..], b"soun", &[0; 13]].concat()), boxed(b"minf", &boxed(b"stbl", &stbl))].concat();
    let file = [ftyp, boxed(b"moov", &boxed(b"trak", &boxed(b"mdia", &mdia)))].concat();
    let len = file.len() as u64;
    refused("pieces", &mut Endless::new(&file, b"\0", b"", len));
    // A playlist's list of a million songs, each two letters.
    let list = ["{\"songs\":[", &"{},".repeat(1_300_000), "{}]}"].concat();
    let mut b = [&MAGIC[..], &VERSION.to_le_bytes(), &(list.len() as u32).to_le_bytes(), list.as_bytes()].concat();
    b.extend(Sha256::digest(&b));
    b.extend_from_slice(&END);
    let (got, most) = heap::most(|| says(&mut io::Cursor::new(&b)).err());
    assert_eq!(got, Some(Fault::TooMuch));
    assert!(most < 8 * 1024 * 1024, "a list of a million songs: {most} bytes of memory");
}
