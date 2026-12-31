//! The sign-ins and tokens noobify keeps (Spotify's refresh token and its playback
//! session, the SoundCloud and Discogs tokens, Last.fm's shared secret and session, the
//! Discord profile widget's tokens),
//! kept apart from the settings in secrets.bin, sealed by Windows for this Windows
//! account (DPAPI): copied off the computer, sent along with a bug report or read by
//! another account, it is noise. config.json, which people do send and copy, holds
//! none of them.
//!
//! In memory they are fields of `Config` as before, so nothing that uses them changes:
//! `settle` fills them in from secrets.bin as the settings are read, and `keep` writes
//! them there whenever a change to the settings changes them, before config.json is
//! written without them.
//!
//! Settings from before this (or written since by an older noobify) hold them in plain
//! text: they are newer than what secrets.bin holds, so they are taken, sealed, and
//! config.json is written again without them. Whenever they can't be sealed (Windows
//! refuses, or secrets.bin can't be read just now), they stay in config.json as before
//! and are tried again with the next change: a sign-in is never dropped for want of a
//! safe place.
//!
//! macOS and Linux keep them in the system's own safe (`keyring`: the login keychain,
//! the Secret Service), and secrets.bin there only says so. Where no such safe can be
//! reached (no keyring running, as on a bare window manager or over ssh; a keychain the
//! person refused), secrets.bin holds them itself, kept apart from the settings all the
//! same and this account's alone to read: made readable and writable by its owner only
//! (mode 0600, from the moment it exists), and set back to that if found otherwise.
//! Another account can't read it; unlike a sealed one, a copy of it taken by this
//! account, or by an administrator, can be read anywhere. Once a safe can be reached
//! again, they move into it. A safe that holds them but can't be asked just now (locked
//! and left so, refused, no keyring running this time) loses nothing: it is asked again
//! later (see `keyring`), and until it answers, what is signed in to meanwhile is kept
//! in secrets.bin beside what the safe holds (`NEWER`), never in config.json: that was
//! where it went, in plain text, in a file others could read. config.json is this
//! account's alone to read all the same (0600). (A macOS app not signed by a known developer is asked about by the
//! keychain once for each new build of it: until noobify is signed so, an update is
//! followed by that question.)
//!
//! An older noobify reads config.json without them, and asks to sign in again. It
//! writes config.json without `secrets_sealed` too (it doesn't know it): back on this
//! one, whatever is in neither config.json nor librespot's file was signed out of
//! there, and is forgotten here as well, one service at a time.
//!
//! Chosen over Windows' Credential Manager: that is one store for the whole Windows
//! account, outside the settings folder, so a test or a second profile (APPDATA set
//! elsewhere) would share, and could overwrite, the real sign-ins; it limits what each
//! entry may hold; and it can't be written whole or not at all along with the rest.

use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// What secrets.bin holds, sealed.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Secrets {
    pub refresh_token: String,
    pub spotify_session: String,
    pub soundcloud_token: String,
    pub lastfm_secret: String,
    pub lastfm_session: String,
    pub discogs_token: String,
    pub discord_access: String,
    pub discord_refresh: String,
    /// The linked phone's pairing key (see `sync`).
    pub sync_key: String,
}

impl Secrets {
    fn of(c: &Config) -> Self {
        Self {
            refresh_token: c.refresh_token.clone(),
            spotify_session: c.spotify_session.clone(),
            soundcloud_token: c.soundcloud_token.clone(),
            lastfm_secret: c.lastfm_secret.clone(),
            lastfm_session: c.lastfm_session.clone(),
            discogs_token: c.discogs_token.clone(),
            discord_access: c.discord_access.clone(),
            discord_refresh: c.discord_refresh.clone(),
            sync_key: c.sync_key.clone(),
        }
    }

    fn put(self, c: &mut Config) {
        (c.refresh_token, c.spotify_session, c.soundcloud_token) = (self.refresh_token, self.spotify_session, self.soundcloud_token);
        (c.lastfm_secret, c.lastfm_session, c.discogs_token) = (self.lastfm_secret, self.lastfm_session, self.discogs_token);
        (c.discord_access, c.discord_refresh, c.sync_key) = (self.discord_access, self.discord_refresh, self.sync_key);
    }

    fn all(&self) -> [&String; 9] {
        [&self.refresh_token, &self.spotify_session, &self.soundcloud_token, &self.lastfm_secret, &self.lastfm_session, &self.discogs_token, &self.discord_access, &self.discord_refresh, &self.sync_key]
    }

    fn all_mut(&mut self) -> [&mut String; 9] {
        [&mut self.refresh_token, &mut self.spotify_session, &mut self.soundcloud_token, &mut self.lastfm_secret, &mut self.lastfm_session, &mut self.discogs_token, &mut self.discord_access, &mut self.discord_refresh, &mut self.sync_key]
    }

    fn any(&self) -> bool {
        self.all().iter().any(|s| !s.is_empty())
    }
}

/// Where they are kept, beside config.json.
pub fn file() -> PathBuf {
    crate::config::dir().join("secrets.bin")
}

/// Set while they can't be kept apart (Windows refused to seal them, secrets.bin
/// couldn't be read, or this isn't Windows): config.json then keeps them, as it did.
static PLAIN: AtomicBool = AtomicBool::new(false);

/// For `#[serde(skip_serializing_if)]` on each of them in `Config`.
pub fn kept_apart(value: &str) -> bool {
    value.is_empty() || !PLAIN.load(Ordering::Relaxed)
}

/// What each secrets.bin holds, by where it is (one, but the tests each have their own).
static KEPT: Mutex<Vec<(PathBuf, Secrets)>> = Mutex::new(Vec::new());

/// As if secrets.bin had not been read yet (a new start, for the tests).
#[cfg(test)]
pub fn forget(file: &Path) {
    crate::lock(&KEPT).retain(|(at, _)| at != file);
}

/// Fills in what secrets.bin holds, the first time the settings are read from it;
/// whatever config.json still held in plain text is sealed. Whether config.json is to
/// be written again, now without them.
pub fn settle(cfg: &mut Config, file: &Path) -> bool {
    settle_in(cfg, file, false)
}

/// As `settle`, before a change to the settings: a safe that couldn't be asked for
/// what it holds when they were first read (see `NEWER`) is asked again, once its wait
/// is over, and what it holds is filled in beside what was signed in to since.
pub fn settle_again(cfg: &mut Config, file: &Path) -> bool {
    settle_in(cfg, file, true)
}

fn settle_in(cfg: &mut Config, file: &Path, again: bool) -> bool {
    let mut kept = crate::lock(&KEPT);
    let read_before = kept.iter().any(|(at, _)| at == file);
    if read_before && !(again && asked_again(file)) {
        return false;
    }
    // (config.json from before it was written so, or copied from elsewhere: it may
    // still hold them in plain text, and is this account's alone to read as well.)
    #[cfg(unix)]
    owner_only(&file.with_file_name("config.json"));
    // (The settings are read many times a second: one that failed waits a little.)
    static FAILED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if crate::lock(&FAILED).is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(10)) {
        return false;
    }
    let saved = match read(file) {
        Ok(saved) => saved,
        Err(why) => {
            // Tried again in a while; meanwhile what config.json has stays there.
            *crate::lock(&FAILED) = Some(std::time::Instant::now());
            if read_before {
                // (Read once already: what was read then still stands.)
                return false;
            }
            PLAIN.store(true, Ordering::Relaxed);
            known(&Secrets::of(cfg));
            drop(kept);
            crate::trace(&format!("secrets: {why}"));
            return false;
        }
    };
    let mut now = Secrets::of(cfg);
    let mut moved = now.any();
    // Plain text in config.json is newer than what was sealed: an older noobify wrote
    // it, or it was kept there while sealing failed. Without the mark that this noobify
    // wrote config.json last (an older one drops it), one missing there was signed out
    // of in an older noobify, and is not to come back from secrets.bin. Settings that
    // start afresh (no config.json, or a damaged one set aside) say nothing of that:
    // everything sealed comes back.
    let ours = cfg.secrets_sealed || !cfg.from_file;
    for (mine, theirs) in now.all_mut().into_iter().zip(saved.all()) {
        if mine.is_empty() && ours {
            mine.clone_from(theirs);
        }
    }
    // librespot kept the playback session's sign-in in a file of its own (as an older
    // noobify still does).
    let old_session = file.with_file_name("session").join("credentials.json");
    if now.spotify_session.is_empty()
        && let Ok(json) = std::fs::read_to_string(&old_session)
    {
        now.spotify_session = json.trim().to_owned();
        moved |= !now.spotify_session.is_empty();
    }
    now.clone().put(cfg);
    kept.retain(|(at, _)| at != file);
    kept.push((file.to_owned(), saved));
    let sealed = keep_in(&mut kept, cfg, file);
    // Marked only once secrets.bin holds what config.json now goes by: marked before,
    // what an older noobify signed out of would come back next time.
    if sealed && !cfg.secrets_sealed {
        cfg.secrets_sealed = true;
        moved = true;
    }
    if sealed && old_session.exists() {
        // librespot's plain copy, now sealed with the rest.
        let _ = std::fs::remove_file(&old_session);
        let _ = std::fs::remove_dir(file.with_file_name("session"));
    }
    // SoundCloud's token as yt-dlp reads it, from before it was there only while
    // yt-dlp runs (or left by a crash); the token itself is in the settings.
    for left in file.parent().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten() {
        let name = left.file_name().to_string_lossy().into_owned();
        if name.starts_with("soundcloud") && name.ends_with(".netrc") {
            let _ = std::fs::remove_file(left.path());
        }
    }
    moved && sealed
}

/// Seals them again when a change to the settings changed them; all gone (signed out
/// of everything), secrets.bin goes too. Called before config.json is written.
pub fn keep(cfg: &Config, file: &Path) {
    let mut kept = crate::lock(&KEPT);
    keep_in(&mut kept, cfg, file);
}

/// Whether they are sealed in secrets.bin as `cfg` has them.
fn keep_in(kept: &mut [(PathBuf, Secrets)], cfg: &Config, file: &Path) -> bool {
    let now = Secrets::of(cfg);
    known(&now);
    let Some((_, saved)) = kept.iter_mut().find(|(at, _)| at == file) else {
        // secrets.bin wasn't read: written now, it could lose what it holds.
        PLAIN.store(true, Ordering::Relaxed);
        return false;
    };
    if *saved == now && !PLAIN.load(Ordering::Relaxed) && !moving(file) {
        return true;
    }
    // (While the safe holds some that couldn't be asked for, secrets.bin stays even
    // with nothing in it: it is what says the safe has them.)
    let written = if now.any() || beside(file) {
        serde_json::to_vec(&now).map_err(std::io::Error::other).and_then(|json| seal_for(file, &json)).and_then(|sealed| {
            if let Some(dir) = file.parent() {
                make_dir(dir)?;
            }
            write(file, &sealed)
        })
    } else {
        gone(file);
        std::fs::remove_file(file).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    };
    match written {
        Ok(()) => {
            *saved = now;
            PLAIN.store(false, Ordering::Relaxed);
            true
        }
        Err(e) => {
            PLAIN.store(true, Ordering::Relaxed);
            // (Said once: a line for each change would fill the trace.)
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                crate::trace(&format!("secrets: couldn't keep them apart ({e}); config.json keeps them until they can be"));
            }
            false
        }
    }
}

/// What secrets.bin holds: nothing when there is none, or when it can't be unsealed
/// (made by another Windows account or computer), in which case it is set aside as
/// secrets.damaged.bin. An error only when it can't be read just now.
fn read(file: &Path) -> Result<Secrets, String> {
    let mut tries = 0;
    #[cfg(unix)]
    {
        if let Some(dir) = file.parent() {
            private_dir(dir);
        }
        owner_only(file);
    }
    let bytes = loop {
        match std::fs::read(file) {
            Ok(bytes) => break bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Secrets::default()),
            Err(_) if tries < 2 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(format!("couldn't read {} ({e})", file.display())),
        }
    };
    let unsealed = match unseal_for(file, &bytes) {
        // (The system's safe holds them, and can't be asked just now.)
        Err(e) if e.kind() == NOT_NOW => return Err(format!("couldn't ask for what {} names ({e})", file.display())),
        unsealed => unsealed,
    };
    match unsealed.map_err(|e| e.to_string()).and_then(|json| serde_json::from_slice(&json).map_err(|e| e.to_string())) {
        Ok(secrets) => Ok(secrets),
        Err(why) => {
            let aside = file.with_extension("damaged.bin");
            std::fs::rename(file, &aside).map_err(|e| format!("couldn't unseal {} ({why}), nor set it aside ({e})", file.display()))?;
            crate::trace(&format!("secrets: couldn't unseal {} ({why}); set aside, signing in again is asked", file.display()));
            Ok(Secrets::default())
        }
    }
}

/// How `unseal_for` says that what secrets.bin names is still kept, and can't be asked
/// for just now: nothing is set aside, and it is asked for again later.
const NOT_NOW: std::io::ErrorKind = std::io::ErrorKind::ResourceBusy;

/// secrets.bin's contents for `plain`, sealed by Windows.
#[cfg(windows)]
fn seal_for(_file: &Path, plain: &[u8]) -> std::io::Result<Vec<u8>> {
    seal(plain)
}

#[cfg(windows)]
fn unseal_for(_file: &Path, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
    unseal(sealed)
}

/// (Windows keeps nothing outside secrets.bin.)
#[cfg(windows)]
fn gone(_file: &Path) {}

#[cfg(windows)]
fn moving(_file: &Path) -> bool {
    false
}

#[cfg(windows)]
fn beside(_file: &Path) -> bool {
    false
}

#[cfg(windows)]
fn asked_again(_file: &Path) -> bool {
    false
}

/// What secrets.bin holds when the system's safe holds the secrets (macOS, Linux).
#[cfg(not(windows))]
const IN_KEYRING: &[u8] = b"noobify secrets, in the keyring 1\n";

/// How secrets.bin starts while the system's safe holds secrets that couldn't be asked
/// for (it was out of reach when they were wanted): what follows are the ones signed in
/// to since, newer than the safe's and kept here, this account's alone to read, until
/// it answers. Then they are put over what it holds, and all of them go into it.
#[cfg(not(windows))]
const NEWER: &[u8] = b"noobify secrets, newer than the keyring's 1\n";

/// The secrets.bin files found holding the secrets themselves while the system's safe
/// can be asked: they are moved into it with the next look at them.
#[cfg(not(windows))]
static MOVE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The secrets.bin files whose secrets the safe holds and couldn't be asked for (see
/// `NEWER`): nothing is put into the safe for these until it has been read, since
/// that would take the place of what it holds.
#[cfg(not(windows))]
static BESIDE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

#[cfg(not(windows))]
fn noted(list: &Mutex<Vec<PathBuf>>, file: &Path, on: bool) {
    let mut list = crate::lock(list);
    list.retain(|f| f != file);
    if on {
        list.push(file.to_owned());
    }
}

#[cfg(not(windows))]
fn moving(file: &Path) -> bool {
    let mut list = crate::lock(&MOVE);
    let before = list.len();
    list.retain(|f| f != file);
    list.len() != before
}

#[cfg(not(windows))]
fn beside(file: &Path) -> bool {
    crate::lock(&BESIDE).iter().any(|f| f == file)
}

/// Whether the safe is to be asked again for what it holds for the secrets.bin at
/// `file`: it couldn't be, and its wait is over.
#[cfg(not(windows))]
fn asked_again(file: &Path) -> bool {
    beside(file) && crate::keyring::usable()
}

/// The safe's entry for the secrets.bin at `file`: named by where it is, so each
/// settings folder has its own.
#[cfg(not(windows))]
fn entry(file: &Path) -> String {
    file.to_string_lossy().into_owned()
}

/// secrets.bin's contents for `plain` (macOS, Linux): `plain` goes into the system's
/// safe and the file only says so, or, where no safe can be reached, into the file
/// itself (see `seal`, and `NEWER` for when the safe holds some that weren't read).
#[cfg(not(windows))]
fn seal_for(file: &Path, plain: &[u8]) -> std::io::Result<Vec<u8>> {
    if beside(file) {
        return Ok([NEWER, plain].concat());
    }
    match crate::keyring::set(&entry(file), plain) {
        Ok(()) => Ok(IN_KEYRING.to_vec()),
        Err(why) => {
            if crate::keyring::usable_at_all() {
                // (Said once: what the system said, never what was to be kept.)
                static SAID: AtomicBool = AtomicBool::new(false);
                if !SAID.swap(true, Ordering::Relaxed) {
                    crate::trace(&format!("secrets: the system's keyring can't keep them ({why:?}); secrets.bin keeps them, readable by this account alone"));
                }
            }
            seal(plain)
        }
    }
}

#[cfg(not(windows))]
fn unseal_for(file: &Path, sealed: &[u8]) -> std::io::Result<Vec<u8>> {
    let newer = if sealed == IN_KEYRING {
        None
    } else if let Some(newer) = sealed.strip_prefix(NEWER) {
        Some(newer)
    } else {
        let plain = unseal(sealed)?;
        noted(&BESIDE, file, false);
        noted(&MOVE, file, crate::keyring::usable());
        return Ok(plain);
    };
    let held = crate::keyring::get(&entry(file));
    noted(&BESIDE, file, matches!(held, Err(crate::keyring::Fail::Unavailable(_))));
    match (held, newer) {
        (Ok(held), None) => Ok(held),
        (Err(crate::keyring::Fail::Missing), None) => Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "the system's keyring no longer has them")),
        // The safe answers again: the newer ones over what it held, and into it.
        (Ok(held), Some(newer)) => {
            noted(&MOVE, file, true);
            over(&held, newer)
        }
        (Err(crate::keyring::Fail::Missing), Some(newer)) => {
            noted(&MOVE, file, true);
            Ok(newer.to_vec())
        }
        // Out of reach: what it holds is still there, and is asked for again later
        // (`settle_again`). Meanwhile there are only the newer ones, if any.
        (Err(crate::keyring::Fail::Unavailable(why)), newer) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if crate::keyring::usable_at_all() && !SAID.swap(true, Ordering::Relaxed) {
                crate::trace(&format!("secrets: the system's keyring can't be asked for them just now ({why}); it is asked again later, and secrets.bin keeps what is signed in to meanwhile, readable by this account alone"));
            }
            Ok(newer.unwrap_or(b"{}").to_vec())
        }
    }
}

/// `newer` put over `held` (both as secrets.bin holds them): each of `newer` that is
/// there, and `held`'s where it has none. (`held` that makes no sense counts for none.)
#[cfg(not(windows))]
fn over(held: &[u8], newer: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut all: Secrets = serde_json::from_slice(newer).map_err(std::io::Error::other)?;
    let held: Secrets = serde_json::from_slice(held).unwrap_or_default();
    for (mine, theirs) in all.all_mut().into_iter().zip(held.all()) {
        if mine.is_empty() {
            mine.clone_from(theirs);
        }
    }
    serde_json::to_vec(&all).map_err(std::io::Error::other)
}

/// Signed out of everything: the safe's entry goes with secrets.bin.
#[cfg(not(windows))]
fn gone(file: &Path) {
    crate::keyring::delete(&entry(file));
    noted(&MOVE, file, false);
}

/// Told apart from other programs' sealed data: what they unseal is not this.
#[cfg(windows)]
const ENTROPY: &[u8] = b"noobify secrets";

/// Sealed by Windows for this Windows account (DPAPI, never a prompt).
#[cfg(windows)]
pub fn seal(plain: &[u8]) -> std::io::Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};
    let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
    let entropy = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    let done = unsafe { CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
    taken(done, out)
}

#[cfg(windows)]
pub fn unseal(sealed: &[u8]) -> std::io::Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};
    let input = CRYPT_INTEGER_BLOB { cbData: sealed.len() as u32, pbData: sealed.as_ptr() as *mut u8 };
    let entropy = CRYPT_INTEGER_BLOB { cbData: ENTROPY.len() as u32, pbData: ENTROPY.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    let done = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
    taken(done, out)
}

/// What DPAPI gave back, copied out of the memory it gave it in, which is freed.
#[cfg(windows)]
fn taken(done: windows_sys::core::BOOL, out: windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB) -> std::io::Result<Vec<u8>> {
    if done == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    unsafe { windows_sys::Win32::Foundation::LocalFree(out.pbData.cast()) };
    Ok(bytes)
}

/// secrets.bin written whole or not at all, as the settings are.
#[cfg(windows)]
pub fn write(file: &Path, sealed: &[u8]) -> std::io::Result<()> {
    crate::config::save(file, sealed)
}

/// A file only this account can read, from the moment it is there (a folder's own rules
/// are not relied on: the settings folder may have been moved to one everyone reads).
#[cfg(not(windows))]
pub fn write_own(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write(file, bytes)
}

/// See above: made with a list of who may open it that names its owner and Windows
/// itself, takes nothing from its folder, and is there before anything is written.
#[cfg(windows)]
pub fn write_own(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = file.with_file_name(name);
    // (Left by a run that was cut short under the same number.)
    let _ = std::fs::remove_file(&temp);
    let wide: Vec<u16> = temp.as_os_str().encode_wide().chain([0]).collect();
    let rules: Vec<u16> = "D:P(A;;FA;;;OW)(A;;FA;;;SY)".encode_utf16().chain([0]).collect();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: `rules` ends in a NUL and outlives the call, which fills `descriptor`.
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(rules.as_ptr(), SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let who = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
    // SAFETY: `wide` ends in a NUL; it, `who` and the descriptor outlive the call.
    let handle = unsafe { CreateFileW(wide.as_ptr(), GENERIC_WRITE, 0, &who, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut()) };
    let made = if handle == INVALID_HANDLE_VALUE { Err(std::io::Error::last_os_error()) } else { Ok(()) };
    // SAFETY: made by the conversion above, let go of once, after its last use.
    unsafe { LocalFree(descriptor) };
    made?;
    // SAFETY: a file just opened, owned by nothing else.
    let mut out = unsafe { std::fs::File::from_raw_handle(handle) };
    let done = out.write_all(bytes).and_then(|()| out.sync_all());
    drop(out);
    let done = done.and_then(|()| std::fs::rename(&temp, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// How secrets.bin starts where nothing seals it (macOS, Linux): told apart from one
/// Windows sealed (copied over with the settings folder), which is set aside.
#[cfg(not(windows))]
const MARK: &[u8] = b"noobify secrets 1\n";

/// Not sealed (see the top of this file: what secrets.bin holds where no safe can be
/// reached, and what rejoin.bin holds for the moment it lasts): marked as noobify's,
/// and kept from other accounts by the file it is written to (`write`).
#[cfg(not(windows))]
pub fn seal(plain: &[u8]) -> std::io::Result<Vec<u8>> {
    Ok([MARK, plain].concat())
}

#[cfg(not(windows))]
pub fn unseal(sealed: &[u8]) -> std::io::Result<Vec<u8>> {
    sealed.strip_prefix(MARK).map(<[u8]>::to_vec).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not written by noobify on this system"))
}

/// secrets.bin written whole or not at all, as the settings are, and never readable by
/// another account: the file is made its owner's alone (0600) as it is created, before
/// anything is written to it.
#[cfg(not(windows))]
pub fn write(file: &Path, sealed: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}-{}.tmp", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let temp = file.with_file_name(name);
    let done = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp).and_then(|mut f| {
        // (Whatever the account's mask for new files says.)
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        f.write_all(sealed)?;
        f.sync_all()
    });
    let done = done.and_then(|()| std::fs::rename(&temp, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// Makes secrets.bin its owner's alone again, when something (a copy, a restore, an
/// older build) left it readable by others. Only the file itself, opened without
/// following a link and changed through what was opened: were secrets.bin a link put
/// there to some other file, changing it by its name would change that file instead.
#[cfg(unix)]
fn owner_only(file: &Path) {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    // (Not waited on, were it something that is no file at all.)
    let Ok(open) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(file) else { return };
    if let Ok(meta) = open.metadata()
        && meta.is_file()
        && meta.permissions().mode() & 0o077 != 0
    {
        let _ = open.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
}

/// The folder secrets.bin is kept in, made if it isn't there: its owner's alone (0700)
/// on macOS and Linux, whatever the account's mask for new folders says, so that no
/// other account can so much as list it (config.json is in it too, and keeps the
/// secrets itself for as long as secrets.bin can't).
fn make_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        private_dir(dir);
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)
}

/// Makes the folder secrets.bin is kept in its owner's alone again (0700), when it was
/// made open to others (0755, as every build before this made it). Changed through the
/// folder as opened, and only when it is this account's own.
#[cfg(unix)]
fn private_dir(dir: &Path) {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let Ok(open) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(dir) else { return };
    if let Ok(meta) = open.metadata()
        && meta.uid() == unsafe { libc::geteuid() }
        && meta.permissions().mode() & 0o077 != 0
    {
        let _ = open.set_permissions(std::fs::Permissions::from_mode(0o700));
    }
}

/// The secrets as they are now, to be taken out of anything written to a log. Locked
/// on its own, never while anything else is: whatever holds another lock may trace.
static KNOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn known(now: &Secrets) {
    // (Too short to be a token, and too likely to be in other words.)
    let values = now.all().into_iter().filter(|s| s.trim().len() >= 8).map(|s| s.trim().to_owned()).collect();
    *crate::lock(&KNOWN) = values;
}

/// `text` with every token, code and key taken out: the saved ones wherever they
/// are, whatever follows a word that gives one away ("Bearer", "token=", "code=",
/// "refresh_token"…), and all of a cookie header. For whatever goes to trace.log,
/// crash.log, the console or an error's details.
pub fn redacted(text: &str) -> String {
    without(text, &crate::lock(&KNOWN))
}

/// `redacted` for whoever may be holding the lock itself (a crash being told of): `None`
/// when what is secret can't be told within a tenth of a second, and `text` is then not to
/// be said at all.
pub fn try_redacted(text: &str) -> Option<String> {
    try_without(text, &KNOWN)
}

fn try_without(text: &str, known: &Mutex<Vec<String>>) -> Option<String> {
    for _ in 0..20 {
        match known.try_lock() {
            Ok(known) => return Some(without(text, &known)),
            Err(std::sync::TryLockError::Poisoned(known)) => return Some(without(text, &known.into_inner())),
            Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    }
    None
}

fn without(text: &str, known: &[String]) -> String {
    let mut out = text.to_owned();
    for value in known {
        if out.contains(value.as_str()) {
            out = out.replace(value.as_str(), "[hidden]");
        }
    }
    const MARKS: [&str; 14] = ["bearer ", "authorization:", "token=", "code=", "sk=", "api_sig=", "api_key=", "password ", "access_token", "refresh_token", "auth_data", "oauth_token", "session_key", "secret="];
    let low = out.to_ascii_lowercase();
    let mut hide = Vec::new();
    for mark in MARKS {
        let mut from = 0;
        while let Some(at) = low[from..].find(mark) {
            let start = from + at + mark.len();
            let gap = low[start..].bytes().take_while(|b| matches!(b, b' ' | b'"' | b'\'' | b':' | b'=')).count();
            let start = start + gap;
            let len = low[start..].bytes().take_while(|b| b.is_ascii_alphanumeric() || b"-._~+/%".contains(b)).count();
            // A word that follows ("code=" then nothing, "refresh_token expired") is
            // left: tokens are long.
            if len >= 8 || (len > 0 && gap == 0 && mark.ends_with('=')) {
                hide.push((start, start + len));
            }
            // On past what was hidden; past nothing, on by one character, which
            // after a mark need not be one byte ("token=é…"): a cut inside it panics.
            from = start + if len > 0 { len } else { low[start..].chars().next().map_or(1, char::len_utf8) };
            if from >= low.len() {
                break;
            }
        }
    }
    // A cookie header (`Cookie:`, `Set-Cookie:`, quoted or not) is hidden to its line's
    // end: it holds any number of values, some of them short, with spaces between.
    for (at, word) in low.match_indices("cookie") {
        let gap = low[at + word.len()..].bytes().take_while(|b| matches!(b, b' ' | b'"' | b'\'' | b'\\' | b':')).count();
        let start = at + word.len() + gap;
        // (Lines are joined with " | " for a log. With no `=` it is only a word.)
        let line = low[start..].split(['\r', '\n']).next().unwrap_or_default();
        let line = line.split(" | ").next().unwrap_or_default();
        if low[at + word.len()..start].contains(':') && line.contains('=') {
            hide.push((start, start + line.len()));
        }
    }
    hide.sort();
    let mut said = String::with_capacity(out.len());
    let mut at = 0;
    for (start, end) in hide {
        if start < at {
            at = at.max(end);
            continue;
        }
        said.push_str(&out[at..start]);
        said.push_str("[hidden]");
        at = end;
    }
    // (Every cut is beside ASCII or at a line's end, so on a char boundary.)
    said.push_str(&out[at..]);
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever holds the lock itself gets no answer, in a moment, rather than wait on
    /// itself for ever; one left broken by a crash is read all the same.
    #[test]
    fn a_crash_holding_the_lock_is_not_waited_on() {
        let known = Mutex::new(vec!["fake-secret-0123".to_owned()]);
        let held = known.lock().unwrap();
        let began = std::time::Instant::now();
        assert_eq!(try_without("has fake-secret-0123", &known), None);
        assert!(began.elapsed() < std::time::Duration::from_secs(5));
        drop(held);
        assert_eq!(try_without("has fake-secret-0123", &known).as_deref(), Some("has [hidden]"));
        std::thread::scope(|s| assert!(s.spawn(|| {
            let _held = known.lock().unwrap();
            panic!("as this test has it");
        }).join().is_err()));
        assert!(known.is_poisoned());
        assert_eq!(try_without("has fake-secret-0123", &known).as_deref(), Some("has [hidden]"));
    }

    /// All of a cookie header goes, however short its values; the lines beside it stay.
    #[test]
    fn a_cookie_header_is_hidden_whole() {
        for (said, left) in [
            ("Cookie: sp_dc=AQB1; sid=98 | Host: x", "Cookie: [hidden] | Host: x"),
            ("got\r\nset-cookie: a=b; Path=/; Expires=Wed, 21 Oct 2026\r\nHost: x", "got\r\nset-cookie: [hidden]\r\nHost: x"),
            (r#"{\"cookie\": \"a=é; token=abcdefghijkl\"}"#, r#"{\"cookie\": \"[hidden]"#),
            ("no cookie: sign in", "no cookie: sign in"),
            ("3 cookies=x, a cookie", "3 cookies=x, a cookie"),
        ] {
            assert_eq!(without(said, &[]), left, "{said}");
            assert_eq!(without(left, &[]), left);
        }
    }

    /// A mark with no token after it but a letter beyond ASCII (as a message in another
    /// language has) is passed over whole, not cut in two.
    #[test]
    fn a_mark_before_a_wide_letter_never_panics() {
        for text in ["token=é", "code=日本語のテキスト", "password ü und mehr", "Bearer \u{1F3B5}", "secret=ñ token=abcdefghijkl"] {
            let said = redacted(text);
            assert!(!said.contains("abcdefghijkl"), "{said}");
        }
        assert_eq!(redacted("token=é"), "token=é");
    }

    /// One at a time: both use `PLAIN`, and look at what was traced.
    #[cfg(windows)]
    static ONE: Mutex<()> = Mutex::new(());


    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noobify-test-secrets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// macOS, Linux: the tokens leave config.json for secrets.bin, which only its owner
    /// can read or write (whatever it was before), and come back from it.
    #[cfg(unix)]
    #[test]
    fn secrets_are_kept_in_a_file_only_its_owner_can_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("private");
        let secrets = dir.join("secrets.bin");
        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        let mut cfg: Config = serde_json::from_str(r#"{"refresh_token": "fake-refresh-token", "discogs_token": "fake-discogs-token"}"#).unwrap();
        cfg.from_file = true;
        assert!(settle(&mut cfg, &secrets), "config.json is to be written again without them");
        assert_eq!(cfg.refresh_token, "fake-refresh-token", "still signed in");
        assert!(cfg.secrets_sealed);
        assert_eq!(mode(&secrets), 0o600);
        assert!(!serde_json::to_string(&cfg).unwrap().contains("fake-"), "config.json would hold a token");
        // Nothing of the writing is left beside it.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // Read back as it was written.
        let back: Secrets = serde_json::from_slice(&unseal(&std::fs::read(&secrets).unwrap()).unwrap()).unwrap();
        assert_eq!((back.refresh_token.as_str(), back.discogs_token.as_str()), ("fake-refresh-token", "fake-discogs-token"));
        // Left open to others (a copy, a restore): closed again when next read, and
        // when next written.
        std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(read(&secrets).unwrap(), back);
        assert_eq!(mode(&secrets), 0o600);
        std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o666)).unwrap();
        cfg.discogs_token = "fake-discogs-2".into();
        keep(&cfg, &secrets);
        assert_eq!(mode(&secrets), 0o600);
        assert_eq!(read(&secrets).unwrap().discogs_token, "fake-discogs-2");
        // Signed out of everything: the file goes.
        Secrets::default().put(&mut cfg);
        keep(&cfg, &secrets);
        assert!(!secrets.exists());
        forget(&secrets);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// secrets.bin put there as a link to another file: that file is left as it is,
    /// where before it was made its owner's alone by the name of the link.
    #[cfg(unix)]
    #[test]
    fn a_link_in_secrets_bins_place_is_not_followed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("link");
        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        let (other, secrets) = (dir.join("someone-elses.txt"), dir.join("secrets.bin"));
        std::fs::write(&other, b"not a secret").unwrap();
        std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&other, &secrets).unwrap();
        owner_only(&secrets);
        assert_eq!(mode(&other), 0o644, "the file the link leads to was changed");
        // (Read, it is nothing noobify wrote: set aside, the other file still as it was.)
        let _ = read(&secrets);
        assert_eq!(mode(&other), 0o644, "the file the link leads to was changed");
        assert_eq!(std::fs::read(&other).unwrap(), b"not a secret");
        // A link that leads nowhere, and a folder of that name, are no harm either.
        let _ = std::fs::remove_file(&secrets);
        std::os::unix::fs::symlink(dir.join("nothing"), &secrets).unwrap();
        owner_only(&secrets);
        let _ = std::fs::remove_file(&secrets);
        std::fs::create_dir(&secrets).unwrap();
        std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o755)).unwrap();
        owner_only(&secrets);
        assert_eq!(mode(&secrets), 0o755);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The folder secrets.bin is kept in is its owner's alone (0700): made so, and made
    /// so again when it was there already and open to others (0755, as it used to be
    /// made), both when the secrets are written and when they are read.
    #[cfg(unix)]
    #[test]
    fn the_folder_secrets_are_kept_in_is_its_owners_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("private-dir");
        let mode = |file: &Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        // Not there yet: made with what leads to it, each its owner's alone.
        let made = dir.join("config").join("noobify");
        let secrets = made.join("secrets.bin");
        let mut cfg: Config = serde_json::from_str(r#"{"refresh_token": "fake-refresh-token"}"#).unwrap();
        cfg.from_file = true;
        assert!(settle(&mut cfg, &secrets));
        assert_eq!((mode(&made), mode(&dir.join("config")), mode(&secrets)), (0o700, 0o700, 0o600));
        // There already, open to others: closed when the secrets are next read…
        std::fs::set_permissions(&made, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(read(&secrets).unwrap().refresh_token, "fake-refresh-token");
        assert_eq!(mode(&made), 0o700);
        // …and when they are next written.
        std::fs::set_permissions(&made, std::fs::Permissions::from_mode(0o775)).unwrap();
        cfg.refresh_token = "fake-refresh-2".into();
        keep(&cfg, &secrets);
        assert_eq!(mode(&made), 0o700);
        assert_eq!(read(&secrets).unwrap().refresh_token, "fake-refresh-2");
        forget(&secrets);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// macOS, Linux: a secrets.bin that noobify didn't write here (one Windows sealed,
    /// copied over with the settings folder) is set aside, not read as tokens.
    #[cfg(not(windows))]
    #[test]
    fn a_secrets_file_from_elsewhere_is_set_aside() {
        assert!(unseal(b"\x01\x00\x00\x00sealed elsewhere").is_err());
        assert_eq!(unseal(&seal(b"{}").unwrap()).unwrap(), b"{}");
        let dir = folder("elsewhere");
        let secrets = dir.join("secrets.bin");
        std::fs::write(&secrets, b"\x01\x00\x00\x00sealed elsewhere").unwrap();
        assert_eq!(read(&secrets).unwrap(), Secrets::default());
        assert!(!secrets.exists() && dir.join("secrets.damaged.bin").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn what_is_sealed_unseals_and_reads_as_nothing_else() {
        let plain = br#"{"refresh_token":"fake-refresh-token"}"#;
        let sealed = seal(plain).unwrap();
        assert!(!sealed.windows(plain.len()).any(|w| w == plain));
        assert!(!String::from_utf8_lossy(&sealed).contains("fake-refresh-token"));
        assert_eq!(unseal(&sealed).unwrap(), plain);
        let mut broken = sealed.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(unseal(&broken).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn plain_tokens_in_the_settings_are_sealed_and_signing_out_removes_them() {
        let _one = crate::lock(&ONE);
        let dir = folder("moved");
        let secrets = dir.join("secrets.bin");
        std::fs::create_dir_all(dir.join("session")).unwrap();
        std::fs::write(dir.join("session").join("credentials.json"), r#"{"username":"someone","auth_type":1,"auth_data":"ZmFrZS1zZXNzaW9u"}"#).unwrap();
        std::fs::write(dir.join("soundcloud.netrc"), "machine soundcloud login oauth password fake-soundcloud-token\n").unwrap();
        let mut cfg: Config = serde_json::from_str(r#"{"refresh_token": "fake-refresh-token", "soundcloud_token": "fake-soundcloud-token", "lastfm_secret": "fake-lastfm-secret", "lastfm_session": "fake-lastfm-session", "discogs_token": "fake-discogs-token", "volume": 0.0}"#).unwrap();
        assert!(settle(&mut cfg, &secrets), "config.json is to be written again without them");
        assert_eq!(cfg.refresh_token, "fake-refresh-token", "still signed in");
        assert!(cfg.spotify_session.contains("ZmFrZS1zZXNzaW9u"));
        let sealed = std::fs::read(&secrets).unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("fake-"));
        assert!(!dir.join("session").join("credentials.json").exists());
        assert!(!dir.join("soundcloud.netrc").exists());
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!json.contains("fake-") && !json.contains("refresh_token") && !json.contains("discogs_token"), "{json}");
        assert!(json.contains("\"secrets_sealed\":true"), "{json}");

        // Read afresh (the next start), they come back from secrets.bin alone.
        forget(&secrets);
        let mut next: Config = serde_json::from_str(&json).unwrap();
        assert!(!settle(&mut next, &secrets));
        assert_eq!((next.refresh_token.as_str(), next.discogs_token.as_str(), next.lastfm_session.as_str()), ("fake-refresh-token", "fake-discogs-token", "fake-lastfm-session"));

        // Signing out of one here forgets it, and it stays forgotten.
        next.refresh_token.clear();
        keep(&next, &secrets);
        forget(&secrets);
        let mut after: Config = serde_json::from_str(&serde_json::to_string(&next).unwrap()).unwrap();
        settle(&mut after, &secrets);
        assert_eq!((after.refresh_token.as_str(), after.discogs_token.as_str()), ("", "fake-discogs-token"));

        // An older noobify (which writes no mark) signed in to Spotify again: its newer
        // token wins; what it had no token for was signed out of there, and goes here.
        forget(&secrets);
        let mut older: Config = serde_json::from_str(r#"{"refresh_token": "fake-newer-token", "lastfm_secret": "fake-lastfm-secret"}"#).unwrap();
        assert!(settle(&mut older, &secrets));
        assert_eq!((older.refresh_token.as_str(), older.lastfm_secret.as_str()), ("fake-newer-token", "fake-lastfm-secret"));
        assert_eq!((older.discogs_token.as_str(), older.lastfm_session.as_str(), older.spotify_session.as_str()), ("", "", ""));
        assert!(older.secrets_sealed && serde_json::to_string(&older).unwrap().contains("\"secrets_sealed\":true"));
        forget(&secrets);
        let mut again: Config = serde_json::from_str(&serde_json::to_string(&older).unwrap()).unwrap();
        settle(&mut again, &secrets);
        assert_eq!((again.refresh_token.as_str(), again.discogs_token.as_str()), ("fake-newer-token", ""), "as sealed");

        // An older noobify signed out of everything: all of it goes.
        forget(&secrets);
        let mut out: Config = serde_json::from_str(r#"{"volume": 0.0}"#).unwrap();
        assert!(settle(&mut out, &secrets));
        assert!(!Secrets::of(&out).any());
        assert!(!secrets.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_secrets_file_that_does_not_unseal_is_set_aside() {
        let _one = crate::lock(&ONE);
        let dir = folder("damaged");
        let secrets = dir.join("secrets.bin");
        std::fs::write(&secrets, b"not sealed by this account").unwrap();
        let mut cfg = Config::default();
        settle(&mut cfg, &secrets);
        assert!(cfg.refresh_token.is_empty());
        assert_eq!(std::fs::read(dir.join("secrets.damaged.bin")).unwrap(), b"not sealed by this account");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tokens_are_taken_out_of_what_is_logged() {
        let said = redacted("GET /me Authorization: Bearer BQDfake0123456789abc failed");
        assert!(!said.contains("BQDfake0123456789abc"), "{said}");
        let said = redacted("Unable to parse redirect URI http://127.0.0.1:8989/login?code=AQBfakecode123&state=x");
        assert!(!said.contains("AQBfakecode123") && said.contains("state=x"), "{said}");
        let said = redacted(r#"Obtained new access token: OAuthToken { access_token: "fake-access-0123", refresh_token: "fake-refresh-4567" }"#);
        assert!(!said.contains("fake-access-0123") && !said.contains("fake-refresh-4567"), "{said}");
        assert_eq!(redacted("lastfm: track.scrobble failed: http status: 500"), "lastfm: track.scrobble failed: http status: 500");
        assert_eq!(redacted("Spotify refresh_token expired"), "Spotify refresh_token expired");
        assert_eq!(without("asked with fake-discogs-token-9 in it", &["fake-discogs-token-9".into()]), "asked with [hidden] in it");
    }
}
