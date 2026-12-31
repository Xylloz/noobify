//! The files that hold what the listener made here (settings, the library, liked songs,
//! songs added to playlists, local songs, what was played). Each is read once into
//! memory and changed there, one change at a time, then written whole (see
//! `config::save`), so two changes made at once (a cover found in the background while
//! a song is added to a playlist) are both kept, rather than the second written over
//! the first from what it read before the first was saved.
//!
//! A file that is there but can't be read just now (an antivirus scan holding it) is
//! never taken for an empty one: nothing is written over it until it reads. One that
//! reads but makes no sense is set aside, as `<name>.damaged.json`, before anything
//! starts afresh, so whatever is in it can still be got back.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Store<T> {
    /// Where the file is. Asked each time: the tests give each their own profile.
    file: fn() -> PathBuf,
    /// What the file holds, in a few words, for when something goes wrong with it.
    what: &'static str,
    /// Written laid out to be read by a person (the settings are, now and then), and,
    /// on macOS and Linux, as this account's alone to read (0600): the settings hold the
    /// tokens in plain text whenever they can't be kept apart (see `secrets`), and were
    /// written readable by every account on the computer.
    pretty: bool,
    /// Part of the listener's library, as a linked phone is sent it (see `sync`): each
    /// change to it counts in `library_edits`.
    library: bool,
    /// The file's contents, and where they were read from.
    kept: Mutex<Option<(PathBuf, T)>>,
}

impl<T: Default + serde::Serialize + serde::de::DeserializeOwned> Store<T> {
    pub const fn new(file: fn() -> PathBuf, what: &'static str) -> Self {
        Self { file, what, pretty: false, library: false, kept: Mutex::new(None) }
    }

    pub const fn pretty(file: fn() -> PathBuf, what: &'static str) -> Self {
        Self { file, what, pretty: true, library: false, kept: Mutex::new(None) }
    }

    /// A file of the listener's library: its changes are counted (see `library_edits`).
    pub const fn library(file: fn() -> PathBuf, what: &'static str) -> Self {
        Self { file, what, pretty: false, library: true, kept: Mutex::new(None) }
    }

    /// Looks at what the file holds. One that can't be read just now looks empty, but
    /// isn't taken to be: it is read again next time.
    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let mut kept = crate::lock(&self.kept);
        match self.loaded(&mut kept, (self.file)()) {
            Some(value) => f(value),
            None => f(&T::default()),
        }
    }

    /// Changes what the file holds and writes it. `None`, with nothing changed, when
    /// the file is there but can't be read: changed from nothing, it would lose the rest.
    pub fn edit<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.edit_if(|value| (f(value), true))
    }

    /// As `edit`, but written only when `f` says something changed.
    pub fn edit_if<R>(&self, f: impl FnOnce(&mut T) -> (R, bool)) -> Option<R> {
        let mut kept = crate::lock(&self.kept);
        let path = (self.file)();
        let value = self.loaded(&mut kept, path.clone())?;
        let (r, changed) = f(value);
        if changed && self.library {
            library_edited();
        }
        if changed {
            let json = if self.pretty { serde_json::to_vec_pretty(value) } else { serde_json::to_vec(value) };
            let written = json.map_err(std::io::Error::other).and_then(|json| {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                if self.pretty { crate::secrets::write(&path, &json) } else { crate::config::save(&path, json) }
            });
            match written {
                Ok(()) => cleared(self.what),
                // Still changed in memory, so the next change writes this one as well.
                Err(e) => trouble(self.what, &format!("Couldn't save {}: {e}", self.what)),
            }
        }
        Some(r)
    }

    /// The file's contents, read now unless they were already.
    fn loaded<'a>(&self, kept: &'a mut Option<(PathBuf, T)>, path: PathBuf) -> Option<&'a mut T> {
        if kept.as_ref().is_none_or(|(at, _)| *at != path) {
            let value = self.load(&path)?;
            *kept = Some((path, value));
        }
        kept.as_mut().map(|(_, value)| value)
    }

    fn load(&self, path: &Path) -> Option<T> {
        let mut tries = 0;
        let bytes = loop {
            match std::fs::read(path) {
                Ok(bytes) => break bytes,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(T::default()),
                // Held by something else for a moment, as a scan does.
                Err(_) if tries < 2 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => {
                    trouble(self.what, &format!("Couldn't read {} ({e}); changes to it wait until it can be read", self.what));
                    return None;
                }
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(value) => Some(value),
            Err(e) => {
                let aside = path.with_extension("damaged.json");
                if let Err(moved) = std::fs::rename(path, &aside) {
                    // Not moved, so not to be written over either.
                    trouble(self.what, &format!("Couldn't read {} ({e}), nor set it aside ({moved}); changes to it wait", self.what));
                    return None;
                }
                let why = format!("{} could not be read ({e}); it was moved to {} and starts afresh", self.what, aside.display());
                // (Not from the tests: crash.log is in the real profile.)
                if !cfg!(test) {
                    crate::report_fatal(&why, false);
                }
                trouble(self.what, &why);
                Some(T::default())
            }
        }
    }
}

/// What went wrong with a file, waiting to be said, and the files already spoken of
/// (each only once, until it is saved again).
static TROUBLE: Mutex<(Vec<String>, Vec<&'static str>)> = Mutex::new((Vec::new(), Vec::new()));

/// How many changes the library has had since noobify started: the library store's
/// change hook, which a linked phone's sync watches (see `sync::start`).
static LIBRARY_EDITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn library_edits() -> u64 {
    LIBRARY_EDITS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Counts a change to the library made outside a `Store` (the lyrics offsets).
pub fn library_edited() {
    LIBRARY_EDITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn trouble(what: &'static str, why: &str) {
    crate::trace(&format!("store: {why}"));
    let mut trouble = crate::lock(&TROUBLE);
    if !trouble.1.contains(&what) {
        trouble.1.push(what);
        trouble.0.push(why.to_owned());
    }
}

fn cleared(what: &'static str) {
    crate::lock(&TROUBLE).1.retain(|w| *w != what);
}

/// The next thing to tell the listener about a file that couldn't be read or saved.
pub fn said() -> Option<String> {
    let mut trouble = crate::lock(&TROUBLE);
    (!trouble.0.is_empty()).then(|| trouble.0.remove(0))
}

/// The folder this test run keeps its files in, empty when the run starts. Named by
/// the process and the moment it started, not the process alone: Windows hands the
/// same process ids out again, and a folder an earlier run left under the same id
/// gave a test that run's songs. Runs over a day old are cleared away.
#[cfg(test)]
pub fn test_run() -> PathBuf {
    static RUN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    RUN.get_or_init(|| {
        let all = std::env::temp_dir().join("noobify-tests");
        let day = std::time::Duration::from_secs(24 * 3600);
        for e in std::fs::read_dir(&all).into_iter().flatten().flatten() {
            if e.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > day)) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let run = all.join(format!("{}-{started}", std::process::id()));
        std::fs::create_dir_all(&run).unwrap();
        run
    })
    .clone()
}

/// The profile tests run in: one folder for the whole run, never the real one. Every
/// test that reads or writes the profile's files shares it (one moving the profile to
/// a folder of its own while another was at work would move the other's files away).
#[cfg(test)]
pub fn test_profile() -> PathBuf {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home = test_run().join("profile");
        unsafe { std::env::set_var("APPDATA", &home) };
        // (There as it is once noobify has started: a test run by itself found no folder
        // to keep anything in.)
        let _ = std::fs::create_dir_all(home.join("noobify"));
        home
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn folder() -> PathBuf {
        test_run().join("store")
    }

    #[test]
    fn changes_made_at_once_are_all_kept() {
        fn file() -> PathBuf {
            folder().join("kept.json")
        }
        static KEPT: Store<BTreeMap<String, u32>> = Store::new(file, "the test file");
        let _ = std::fs::remove_file(file());
        crate::pool::scope(|s| {
            for i in 0..8 {
                s.spawn(move || {
                    for j in 0..25 {
                        KEPT.edit(|all| all.insert(format!("{i}-{j}"), j));
                    }
                });
            }
        });
        let written: BTreeMap<String, u32> = serde_json::from_slice(&std::fs::read(file()).unwrap()).unwrap();
        assert_eq!(written.len(), 200);
        assert_eq!(KEPT.read(|all| all.len()), 200);
        let _ = std::fs::remove_file(file());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        fn file() -> PathBuf {
            folder().join("held.json")
        }
        static HELD: Store<BTreeMap<String, u32>> = Store::new(file, "the held test file");
        std::fs::create_dir_all(folder()).unwrap();
        std::fs::write(file(), br#"{"old":1}"#).unwrap();
        #[cfg(windows)]
        {
            // Held open with no sharing, as a scan can hold a file.
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(file()).unwrap();
            assert_eq!(HELD.edit(|all| all.insert("new".into(), 2)), None);
            assert_eq!(HELD.read(|all| all.len()), 0);
            drop(held);
            assert_eq!(std::fs::read(file()).unwrap(), br#"{"old":1}"#, "the file that couldn't be read was replaced");
        }
        // Readable again, what it held is kept with the change.
        assert!(HELD.edit(|all| all.insert("new".into(), 2)).is_some());
        assert_eq!(HELD.read(Clone::clone), BTreeMap::from([("old".into(), 1), ("new".into(), 2)]));
        let _ = std::fs::remove_file(file());
    }

    #[test]
    fn a_file_that_makes_no_sense_is_set_aside_not_lost() {
        fn file() -> PathBuf {
            folder().join("damaged.json")
        }
        static DAMAGED: Store<BTreeMap<String, u32>> = Store::new(file, "the damaged test file");
        std::fs::create_dir_all(folder()).unwrap();
        std::fs::write(file(), b"{ not json").unwrap();
        assert!(DAMAGED.edit(|all| all.insert("new".into(), 2)).is_some());
        assert_eq!(std::fs::read(file().with_extension("damaged.json")).unwrap(), b"{ not json");
        assert_eq!(DAMAGED.read(|all| all.len()), 1);
        let _ = std::fs::remove_file(file());
        let _ = std::fs::remove_file(file().with_extension("damaged.json"));
    }
}
