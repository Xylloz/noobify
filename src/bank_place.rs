//! Where the song bank is kept, and moving it (Settings > Library > "Offline & cache
//! storage"). Only the bank moves: the settings, secrets, session, history, lyrics and
//! pages stay in the profile folder, whatever drive the songs are on.
//!
//! A bank picked on another drive is never quietly put back on the first one: while
//! that drive is unplugged nothing is written to the bank at all (see `ready`), and
//! Settings and the Download dialog say why, until it is back or another place is
//! picked. Moving copies each file, checks the copy is whole, and only then lets the
//! old one go (a rename can't cross drives); the bank only switches once every song
//! is safely over, so a move that fails half way leaves it where it was, whole.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

/// The bank's own folder, inside whichever folder is picked for it.
pub const NAME: &str = "songbank";
/// Room left over on the drive after a move, besides the songs themselves.
const MARGIN: u64 = 200_000_000;

/// The bank's folder, and whether it was picked (not the default).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub dir: PathBuf,
    pub custom: bool,
}

/// The bank's folder as last resolved (see `refresh`): asked for with every song, so
/// read from here and never by cloning the settings.
static PLACE: RwLock<Option<Place>> = RwLock::new(None);

/// The bank's folder for the setting `set` (empty: `songbank` in the `profile` folder).
pub fn resolve(set: &str, profile: &Path) -> Place {
    match set.trim() {
        "" => Place { dir: profile.join(NAME), custom: false },
        set => Place { dir: PathBuf::from(set), custom: true },
    }
}

/// Where the bank goes in a folder picked for it: a folder of its own inside it, so
/// its files never lie loose among others (D:\ or D:\Music); a `songbank` folder picked
/// is used as it is.
pub fn nest(picked: &Path) -> PathBuf {
    if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case(NAME)) && picked.is_dir() {
        picked.to_owned()
    } else {
        picked.join(NAME)
    }
}

/// The default bank: `songbank` beside the settings.
pub fn default_dir() -> PathBuf {
    crate::config::dir().join(NAME)
}

fn place() -> Place {
    if let Some(p) = PLACE.read().unwrap().as_ref() {
        return p.clone();
    }
    refresh()
}

/// Reads where the bank is from the settings again (after it is changed).
pub fn refresh() -> Place {
    let p = resolve(&crate::config::load().bank_dir, &crate::config::dir());
    *PLACE.write().unwrap() = Some(p.clone());
    p
}

/// The bank's folder now.
pub fn current() -> PathBuf {
    place().dir
}

/// Whether the bank was put somewhere other than the default.
pub fn custom() -> bool {
    place().custom
}

/// Whether a bank in `dir` can be written to: the default always can (it is made when
/// needed), a picked one only while its folder is there. A drive unplugged (or a folder
/// not mounted) is never filled in for by making the folder afresh somewhere else.
pub fn present(dir: &Path, custom: bool) -> bool {
    !custom || dir.is_dir()
}

/// Whether the bank can be written to now (see `present`).
pub fn ready() -> bool {
    let p = place();
    present(&p.dir, p.custom)
}

/// The drive `dir` is on, as the listener knows it ("D:"), or "This drive".
pub fn drive_name(dir: &Path) -> String {
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(p)) = dir.components().next() {
        use std::path::Prefix;
        return match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", d as char),
            _ => p.as_os_str().to_string_lossy().into_owned(),
        };
    }
    let _ = dir;
    "This drive".to_owned()
}

/// Why nothing can be saved to the bank in `dir` just now.
pub fn missing_said(dir: &Path) -> String {
    format!(
        "Your songs are kept on {} ({}), which isn't connected. Nothing is saved to another drive meanwhile: plug it back in, or pick another place in Settings > Library > Offline & cache storage.",
        drive_name(dir),
        dir.display()
    )
}

/// Why the bank can't be written to now, if it can't.
pub fn trouble() -> Option<String> {
    let p = place();
    (!present(&p.dir, p.custom)).then(|| missing_said(&p.dir))
}

/// What a move does to files: everything it touches goes through this, so a test can
/// stand in for a second drive. There is no rename here on purpose: across drives
/// Windows refuses it (error 17), so a move is a copy, a check and a removal.
pub trait Fs {
    fn copy(&self, from: &Path, to: &Path) -> std::io::Result<u64>;
    fn len(&self, path: &Path) -> std::io::Result<u64>;
    fn remove(&self, path: &Path) -> std::io::Result<()>;
    /// Makes `dir` and checks a file can be written in it.
    fn probe(&self, dir: &Path) -> std::io::Result<()>;
    /// The room left on `dir`'s drive, if known.
    fn free(&self, dir: &Path) -> Option<u64>;
}

/// The real disk.
pub struct Disk;

impl Fs for Disk {
    fn copy(&self, from: &Path, to: &Path) -> std::io::Result<u64> {
        std::fs::copy(from, to)
    }
    fn len(&self, path: &Path) -> std::io::Result<u64> {
        std::fs::metadata(path).map(|m| m.len())
    }
    fn remove(&self, path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }
    fn probe(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let test = dir.join(".noobify-write-check");
        std::fs::write(&test, b"ok")?;
        std::fs::remove_file(&test)
    }
    fn free(&self, dir: &Path) -> Option<u64> {
        crate::bank::free_in(dir)
    }
}

/// Runs a song's file work only while the song isn't being fetched or played
/// (`youtube::unless_busy`): whether it ran and said it was done.
pub type Guard<'a> = &'a dyn Fn(&str, &mut dyn FnMut() -> bool) -> bool;

/// The real guard.
pub fn unless_busy(key: &str, work: &mut dyn FnMut() -> bool) -> bool {
    crate::youtube::unless_busy(key, work)
}

/// The bank's files in `dir`, by song (their name before the ending). A file half
/// written by `config::save` (".tmp") is not one.
fn files_by_key(dir: &Path) -> BTreeMap<String, Vec<PathBuf>> {
    let mut out: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if !e.file_type().is_ok_and(|t| t.is_file()) || path.extension().is_some_and(|x| x == "tmp") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        out.entry(stem.to_owned()).or_default().push(path);
    }
    out
}

/// `path` as the disk knows it, to compare: what of it exists, resolved, and the rest
/// as written (a folder not yet made); no case on Windows.
fn plain(path: &Path) -> String {
    let mut rest = Vec::new();
    let mut at = path.to_owned();
    let found = loop {
        if let Ok(real) = std::fs::canonicalize(&at) {
            break real;
        }
        match (at.file_name().map(|n| n.to_owned()), at.parent()) {
            (Some(name), Some(up)) => {
                rest.push(name);
                at = up.to_owned();
            }
            _ => break path.to_owned(),
        }
    };
    let full = rest.into_iter().rev().fold(found, |p, n| p.join(n));
    let s = full.to_string_lossy().trim_end_matches(['\\', '/']).to_owned();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// Whether the bank in `from` may move to `to`: not where it is already, not into
/// itself (each pass would copy the copies), only somewhere that can be written to,
/// and only with room for every song.
pub fn check(from: &Path, to: &Path, fs: &dyn Fs) -> Result<(), String> {
    let (a, b) = (plain(from), plain(to));
    if a == b {
        return Err("Your songs are already kept there.".to_owned());
    }
    if b.starts_with(&format!("{a}{}", std::path::MAIN_SEPARATOR)) || b.starts_with(&format!("{a}/")) {
        return Err("That folder is inside the song bank itself. Pick a folder outside it.".to_owned());
    }
    if fs.probe(to).is_err() {
        return Err(format!("noobify can't save to {}: it's read-only, or you don't have permission. Pick another folder.", to.display()));
    }
    let needed: u64 = files_by_key(from).values().flatten().filter_map(|f| fs.len(f).ok()).sum();
    if let Some(free) = fs.free(to) {
        if free < needed + MARGIN {
            let gb = |b: u64| format!("{:.1} GB", b as f64 / 1e9);
            return Err(format!("{} has {} free, and your songs take {}. Free up some space there, or pick another drive.", drive_name(to), gb(free), gb(needed + MARGIN)));
        }
    }
    Ok(())
}

/// What the copying did.
#[derive(Debug, Default, PartialEq)]
pub struct Copied {
    /// Files copied over (and checked whole).
    pub files: usize,
    /// Songs in use while it looked: left where they are, to follow later (`drain`).
    pub busy: Vec<String>,
}

/// Copies one file and checks the copy is whole (the same size): a copy cut short is
/// taken away again.
fn copy_whole(fs: &dyn Fs, from: &Path, to: &Path) -> std::io::Result<()> {
    let want = fs.len(from)?;
    let done = fs.copy(from, to).and_then(|_| fs.len(to));
    match done {
        Ok(got) if got == want => Ok(()),
        Ok(got) => {
            let _ = fs.remove(to);
            Err(std::io::Error::other(format!("{} came over as {got} bytes of {want}", from.display())))
        }
        Err(e) => {
            let _ = fs.remove(to);
            Err(e)
        }
    }
}

/// Copies every song in `from` to `to` (each under `guard`, so a song being fetched or
/// played stays where it is for now), leaving `from` as it was. Should anything fail,
/// every copy it made is taken away again, and why is said: the bank stays in `from`,
/// whole. `progress`: songs done, of all.
pub fn copy_over(from: &Path, to: &Path, fs: &dyn Fs, guard: Guard, progress: &dyn Fn(usize, usize)) -> Result<Copied, String> {
    fs.probe(to).map_err(|e| format!("Couldn't move your songs, so they stay where they were. ({}: {e})", to.display()))?;
    let songs = files_by_key(from);
    let total = songs.len();
    let mut made: Vec<PathBuf> = Vec::new();
    let mut out = Copied::default();
    let mut failed: Option<String> = None;
    for (n, (key, files)) in songs.iter().enumerate() {
        let ran = guard(key, &mut || {
            for f in files {
                let dest = to.join(f.file_name().unwrap_or_default());
                // (There already, whole: from a move begun before, say.)
                if fs.len(&dest).is_ok_and(|l| fs.len(f).is_ok_and(|w| w == l)) {
                    continue;
                }
                if let Err(e) = copy_whole(fs, f, &dest) {
                    failed = Some(format!("{}: {e}", f.display()));
                    return false;
                }
                made.push(dest);
                out.files += 1;
            }
            true
        });
        if let Some(why) = failed.take() {
            for m in made.iter().rev() {
                let _ = fs.remove(m);
            }
            crate::trace(&format!("song bank: move to {} stopped, nothing changed ({why})", to.display()));
            return Err(format!("Couldn't move your songs, so they stay where they were. ({why})"));
        }
        if !ran {
            out.busy.push(key.clone());
        }
        progress(n + 1, total);
    }
    Ok(out)
}

/// Brings what is left of a bank moved away from (`from`) over to `to`: a song already
/// copied whole there only has its old files let go of, any other is copied, checked
/// and then let go of. A song in use stays for the next look, as does one there is no
/// room for. How many songs are left in `from` (an emptied folder goes).
pub fn drain(from: &Path, to: &Path, fs: &dyn Fs, guard: Guard) -> usize {
    let mut left = 0;
    for (key, files) in files_by_key(from) {
        let done = guard(&key, &mut || {
            for f in &files {
                let dest = to.join(f.file_name().unwrap_or_default());
                let Ok(want) = fs.len(f) else { return false };
                if fs.len(&dest).ok() != Some(want) {
                    if fs.free(to).is_some_and(|free| free < want + MARGIN) || copy_whole(fs, f, &dest).is_err() {
                        return false;
                    }
                }
                if fs.remove(f).is_err() {
                    return false;
                }
            }
            true
        });
        if !done {
            left += 1;
        }
    }
    if left == 0 {
        // (Only half-saved notes are left: nothing of a song.)
        for e in std::fs::read_dir(from).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "tmp") {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let _ = std::fs::remove_dir(from);
    }
    left
}

/// A move under way, and what the last one said, for Settings.
static MOVING: AtomicBool = AtomicBool::new(false);
static SAID: Mutex<String> = Mutex::new(String::new());

/// Whether the bank is being moved (it is then left alone by the tidy).
pub fn moving() -> bool {
    MOVING.load(Ordering::Relaxed)
}

/// What the move under way, or the last one, says.
pub fn said() -> String {
    SAID.lock().unwrap().clone()
}

fn say(words: String) {
    *SAID.lock().unwrap() = words;
}

/// The bank now in `to` (the default's stored as empty), with what is still in `from`
/// to follow; what remembers what the bank held is read afresh from there.
fn switch(to: &Path, from: Option<&Path>) {
    let set = if plain(to) == plain(&default_dir()) { String::new() } else { to.display().to_string() };
    let from = from.map(|f| f.display().to_string()).unwrap_or_default();
    crate::config::update(|c| {
        c.bank_dir = set;
        c.bank_from = from;
    });
    refresh();
    crate::youtube::forget_all_banked();
    crate::downloads::forget_failed();
    crate::bank::again();
}

/// Brings over what a move left behind (songs in use as it went, or a drive
/// unplugged at the time), if anything: on starting, and with each tidy.
pub fn follow() {
    let from = crate::config::load().bank_from;
    if from.is_empty() || moving() || !ready() {
        return;
    }
    let from = PathBuf::from(from);
    if !from.is_dir() {
        return;
    }
    let left = drain(&from, &current(), &Disk, &unless_busy);
    if left == 0 {
        crate::config::update(|c| c.bank_from.clear());
        crate::trace("song bank: the last songs left behind by its move came over");
        crate::youtube::forget_all_banked();
        crate::downloads::forget_failed();
    }
}

/// Moves the bank to `to` (already nested: see `nest`), on the calling thread; Settings
/// runs it on the pool. What to tell the listener, either way.
pub fn move_to(to: &Path) -> Result<String, String> {
    if MOVING.swap(true, Ordering::Relaxed) {
        return Err("Your songs are being moved already.".to_owned());
    }
    let out = move_now(to);
    MOVING.store(false, Ordering::Relaxed);
    say(match &out {
        Ok(words) | Err(words) => words.clone(),
    });
    out
}

fn move_now(to: &Path) -> Result<String, String> {
    let here = place();
    // The drive it is on isn't connected: nothing can come over now. The bank is kept
    // in `to` from now on, and the songs left on that drive follow once it is back.
    if !present(&here.dir, here.custom) {
        check(&here.dir, to, &Disk).map_err(|e| e.replace("your songs take", "this needs"))?;
        switch(to, Some(&here.dir));
        crate::trace(&format!("song bank: now kept in {}; the songs on the unplugged drive follow once it is back", to.display()));
        return Ok(format!("Songs now go to {}. The ones on {} come over by themselves once it's connected again.", to.display(), drive_name(&here.dir)));
    }
    // What an earlier move left behind comes first: the bank is never in three places.
    follow();
    if !crate::config::load().bank_from.is_empty() {
        return Err("A few songs from the last move are still playing or coming in. Try again in a moment.".to_owned());
    }
    check(&here.dir, to, &Disk)?;
    say("Moving your songs…".to_owned());
    let progress = |n: usize, of: usize| say(format!("Moving your songs… {n} of {of}"));
    let copied = copy_over(&here.dir, to, &Disk, &unless_busy, &progress)?;
    switch(to, Some(&here.dir));
    let left = drain(&here.dir, to, &Disk, &unless_busy);
    if left == 0 {
        crate::config::update(|c| c.bank_from.clear());
    }
    crate::trace(&format!("song bank: moved to {} ({} files; {} songs in use follow later)", to.display(), copied.files, left));
    Ok(if left == 0 {
        format!("Your songs are now kept in {}.", to.display())
    } else {
        format!("Your songs are now kept in {}. {left} in use right now follow in a moment.", to.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn dir(name: &str) -> PathBuf {
        let d = crate::store::test_run().join("bank-place").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A bank of `songs`, each an audio file with its notes.
    fn bank_of(d: &Path, songs: &[&str]) {
        for (i, s) in songs.iter().enumerate() {
            std::fs::write(d.join(format!("{s}.audio")), vec![i as u8; 1000 + i * 37]).unwrap();
            std::fs::write(d.join(format!("{s}.ok")), b"").unwrap();
            std::fs::write(d.join(format!("{s}.id")), format!("id-{s}")).unwrap();
        }
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    fn free_guard(_: &str, work: &mut dyn FnMut() -> bool) -> bool {
        work()
    }

    /// The real disk, seen as a second drive: every call noted, a copy failing after
    /// `fail_after` copies, writing refused when `read_only`.
    #[derive(Default)]
    struct Other {
        ops: RefCell<Vec<String>>,
        fail_after: Option<usize>,
        read_only: bool,
        free: Option<u64>,
    }

    impl Fs for Other {
        fn copy(&self, from: &Path, to: &Path) -> std::io::Result<u64> {
            let copies = self.ops.borrow().iter().filter(|o| o.starts_with("copy")).count();
            self.ops.borrow_mut().push(format!("copy {}", from.display()));
            if self.fail_after.is_some_and(|n| copies >= n) {
                // Half a file, then the drive gives up.
                std::fs::write(to, b"half").unwrap();
                return Err(std::io::Error::other("the drive went away"));
            }
            std::fs::copy(from, to)
        }
        fn len(&self, path: &Path) -> std::io::Result<u64> {
            Disk.len(path)
        }
        fn remove(&self, path: &Path) -> std::io::Result<()> {
            self.ops.borrow_mut().push(format!("remove {}", path.display()));
            Disk.remove(path)
        }
        fn probe(&self, dir: &Path) -> std::io::Result<()> {
            if self.read_only {
                return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
            }
            Disk.probe(dir)
        }
        fn free(&self, _: &Path) -> Option<u64> {
            self.free
        }
    }

    #[test]
    fn the_setting_names_the_bank_and_empty_is_the_profiles() {
        let profile = Path::new("C:\\Users\\x\\AppData\\Roaming\\noobify");
        assert_eq!(resolve("", profile), Place { dir: profile.join("songbank"), custom: false });
        assert_eq!(resolve("  ", profile).custom, false);
        assert_eq!(resolve("D:\\Music\\songbank", profile), Place { dir: PathBuf::from("D:\\Music\\songbank"), custom: true });
    }

    #[test]
    fn the_kept_place_is_read_again_once_changed() {
        // (Its own lock, as the real one is: the settings of the tests are shared.)
        let kept: RwLock<Option<Place>> = RwLock::new(None);
        let read = |set: &str| {
            let p = resolve(set, Path::new("P"));
            *kept.write().unwrap() = Some(p.clone());
            p
        };
        read("");
        assert_eq!(kept.read().unwrap().as_ref().unwrap().dir, Path::new("P").join("songbank"));
        read("D:\\songbank");
        assert_eq!(kept.read().unwrap().as_ref().unwrap().dir, PathBuf::from("D:\\songbank"));
        // The real one, read from the (test) settings, which name no place: the default.
        let p = refresh();
        assert_eq!((p.dir, p.custom), (default_dir(), false));
        assert_eq!(current(), default_dir());
        assert!(ready() && trouble().is_none());
    }

    #[test]
    fn a_general_folder_gets_a_bank_folder_of_its_own() {
        let d = dir("nest");
        assert_eq!(nest(&d), d.join("songbank"));
        assert_eq!(nest(Path::new("D:\\")), PathBuf::from("D:\\songbank"));
        let own = d.join("SongBank");
        std::fs::create_dir_all(&own).unwrap();
        assert_eq!(nest(&own), own, "a songbank picked is used as it is");
        // (One by that name that isn't there is not a songbank folder yet.)
        assert_eq!(nest(&d.join("songbank-not")), d.join("songbank-not").join("songbank"));
    }

    #[test]
    fn an_unplugged_drive_is_never_made_up_elsewhere() {
        let gone = Path::new("Q:\\noobify-test-unplugged\\songbank");
        assert!(!present(gone, true), "a picked bank whose folder is gone is not written to");
        assert!(present(gone, false), "the default is made when needed");
        let said = missing_said(gone);
        assert!(said.contains("isn't connected") && said.contains("Nothing is saved to another drive"), "{said}");
        #[cfg(windows)]
        assert!(said.contains("Q:"), "{said}");
    }

    #[test]
    fn a_move_into_itself_or_where_it_is_or_a_read_only_place_is_refused() {
        let from = dir("refuse");
        bank_of(&from, &["sp-a"]);
        let fs = Other::default();
        assert!(check(&from, &from, &fs).unwrap_err().contains("already"));
        let mut same = from.clone().into_os_string();
        same.push("\\");
        assert!(check(&from, Path::new(&same), &fs).unwrap_err().contains("already"));
        assert!(check(&from, &from.join("inner").join("songbank"), &fs).unwrap_err().contains("inside the song bank"));
        let ro = Other { read_only: true, ..Default::default() };
        assert!(check(&from, &dir("refuse-ro").join("songbank"), &ro).unwrap_err().contains("read-only"));
        // A file where the folder would go can't be written to either, on the real disk.
        let file = dir("refuse-file").join("taken");
        std::fs::write(&file, b"x").unwrap();
        assert!(check(&from, &file.join("songbank"), &Disk).unwrap_err().contains("read-only"));
        // Too little room.
        let tight = Other { free: Some(10), ..Default::default() };
        let said = check(&from, &dir("refuse-room").join("songbank"), &tight).unwrap_err();
        assert!(said.contains("free"), "{said}");
        // A sibling whose name only begins the same is not inside it.
        let mut sib = from.clone().into_os_string();
        sib.push("-two");
        assert!(check(&from, Path::new(&sib), &fs).is_ok());
        assert!(names(&from).iter().all(|n| !n.contains("write-check")));
    }

    #[test]
    fn a_move_to_another_drive_copies_checks_and_removes_never_renames() {
        let (from, to) = (dir("cross-a"), dir("cross-b").join("songbank"));
        bank_of(&from, &["sp-1", "sp-2", "yt-3"]);
        std::fs::write(from.join("sp-2.fail"), b"{}").unwrap();
        std::fs::write(from.join("sp-9.loud.1-2.tmp"), b"half").unwrap();
        let before: Vec<(String, Vec<u8>)> = names(&from).into_iter().filter(|n| !n.ends_with(".tmp")).map(|n| (n.clone(), std::fs::read(from.join(&n)).unwrap())).collect();
        let fs = Other::default();
        check(&from, &to, &fs).unwrap();
        let copied = copy_over(&from, &to, &fs, &free_guard, &|_, _| {}).unwrap();
        assert_eq!(copied.files, 10);
        assert!(copied.busy.is_empty());
        assert_eq!(names(&from).len(), before.len() + 1, "nothing goes until the bank has switched");
        assert!(names(&to).iter().all(|n| !n.contains("write-check")));
        assert_eq!(drain(&from, &to, &fs, &free_guard), 0);
        for (n, bytes) in &before {
            assert_eq!(&std::fs::read(to.join(n)).unwrap(), bytes, "{n} came over whole");
        }
        assert!(!to.join("sp-9.loud.1-2.tmp").exists(), "a half-saved note is not a song's file");
        assert!(!from.exists(), "the emptied old bank goes");
        let ops = fs.ops.borrow();
        assert!(ops.iter().all(|o| o.starts_with("copy ") || o.starts_with("remove ")), "{ops:?}");
        assert_eq!(ops.iter().filter(|o| o.starts_with("copy ")).count(), 10, "each copied once: the drain only removes");
    }

    #[test]
    fn the_move_itself_has_no_rename_in_it() {
        // Across drives a rename fails (error 17): the move must never try one.
        let src = include_str!("bank_place.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert!(!code.contains("rename("), "the move code renames something");
    }

    #[test]
    fn a_song_in_use_stays_and_follows_once_free() {
        let (from, to) = (dir("busy-a"), dir("busy-b"));
        let key = "sp-bank-place-busy-test";
        bank_of(&from, &["sp-free", key]);
        crate::youtube::fetching_for_test(key, true);
        let copied = copy_over(&from, &to, &Disk, &unless_busy, &|_, _| {}).unwrap();
        assert_eq!(copied.busy, vec![key.to_owned()]);
        assert_eq!(drain(&from, &to, &Disk, &unless_busy), 1, "the one in use is left for later");
        assert!(from.join(format!("{key}.audio")).exists() && !to.join(format!("{key}.audio")).exists());
        assert!(!from.join("sp-free.audio").exists() && to.join("sp-free.audio").exists());
        crate::youtube::fetching_for_test(key, false);
        assert_eq!(drain(&from, &to, &Disk, &unless_busy), 0, "on the next look it comes over");
        assert_eq!(names(&to).len(), 6);
        assert!(!from.exists(), "the emptied old bank goes");
    }

    #[test]
    fn a_move_that_fails_half_way_loses_nothing_and_leaves_no_copies() {
        let (from, to) = (dir("fail-a"), dir("fail-b").join("songbank"));
        bank_of(&from, &["sp-1", "sp-2", "sp-3", "sp-4"]);
        let before: Vec<(String, Vec<u8>)> = names(&from).into_iter().map(|n| (n.clone(), std::fs::read(from.join(&n)).unwrap())).collect();
        let fs = Other { fail_after: Some(5), ..Default::default() };
        let said = copy_over(&from, &to, &fs, &free_guard, &|_, _| {}).unwrap_err();
        assert!(said.contains("stay where they were"), "{said}");
        let after: Vec<(String, Vec<u8>)> = names(&from).into_iter().map(|n| (n.clone(), std::fs::read(from.join(&n)).unwrap())).collect();
        assert_eq!(before, after, "every song is still where it was, whole");
        assert!(names(&to).is_empty(), "no half of the bank is left in the new place: {:?}", names(&to));
        assert!(fs.ops.borrow().iter().filter(|o| o.starts_with("remove ")).all(|o| o.contains("fail-b")), "only copies are taken away");
    }

    #[test]
    fn a_copy_that_comes_over_short_is_not_kept() {
        struct Short;
        impl Fs for Short {
            fn copy(&self, _: &Path, to: &Path) -> std::io::Result<u64> {
                std::fs::write(to, b"ab").map(|_| 2)
            }
            fn len(&self, p: &Path) -> std::io::Result<u64> {
                Disk.len(p)
            }
            fn remove(&self, p: &Path) -> std::io::Result<()> {
                Disk.remove(p)
            }
            fn probe(&self, d: &Path) -> std::io::Result<()> {
                Disk.probe(d)
            }
            fn free(&self, _: &Path) -> Option<u64> {
                None
            }
        }
        let (from, to) = (dir("short-a"), dir("short-b"));
        bank_of(&from, &["sp-1"]);
        assert!(copy_over(&from, &to, &Short, &free_guard, &|_, _| {}).is_err());
        assert!(names(&to).is_empty());
        assert_eq!(drain(&from, &to, &Short, &free_guard), 1, "a drain never lets go of what didn't come over whole");
        assert_eq!(names(&from).len(), 3);
    }
}
