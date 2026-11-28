//! Keeps noobify up to date.
//!
//! A build made with `NOOBIFY_UPDATE_URL` set looks there for a small manifest:
//!   { "version": "0.2.0", "url": "https://.../Noobify-0.2.0-setup.exe",
//!     "sha256": "<hex>", "notes": "what is new", "page": "https://.../releases" }
//! (`notes` and `page` may be left out). A build made without it never looks anywhere.
//!
//! Experimental versions (0.5.0-beta.1, published as pre-releases) have their own
//! manifest, which only copies with experimental updates on look at (see
//! `experimental_source`). They take whichever of the two is newer, so a tester ends
//! up on the stable 0.5.0 once it's out; turning it off on an experimental version
//! goes back to the newest stable one.
//!
//! An installed copy downloads the setup program the manifest names, and offers it
//! only once its SHA-256 is the manifest's; restarting then runs it silently and it
//! starts noobify again (see `[Run]` in installer.iss). A portable copy, unzipped
//! somewhere of the user's choosing, only says that a newer version is out.
//!
//! An installed copy can also go back to an older version (Settings, Older versions):
//! the past releases are read from GitHub's list of them (see `past_versions`), and
//! the one picked is fetched and checked the same way as an update, from the manifest
//! uploaded with it. Once it runs, updates are held there (`Config::update_hold`):
//! newer versions are offered, not fetched, until the listener chooses to update.

use crate::config;
use eframe::egui;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const CURRENT: &str = env!("NOOBIFY_VERSION");
/// A day between looks, and an hour between asking whether a day has passed: noobify
/// can stay open for days, or be asleep with the computer when one ends.
const DAY: u64 = 86_400;
const HOUR: Duration = Duration::from_secs(3600);
/// No setup program is anywhere near this size; a download that is has gone wrong.
const LIMIT: u64 = 1 << 30;

/// What the manifest says about the newest version.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Debug)]
#[serde(default)]
pub struct Manifest {
    pub version: String,
    /// The setup program.
    pub url: String,
    pub sha256: String,
    pub notes: String,
    /// Where a person gets the new version by hand.
    pub page: String,
    /// Whether the setup program is code signed. Smart App Control (see
    /// `smart_app_control_on`) runs a signed one; an unsigned one it doesn't know it
    /// blocks, whether noobify starts it or the person does.
    pub signed: bool,
}

/// Whether Windows' Smart App Control is on (not merely evaluating). It then runs only
/// programs that are signed or that Microsoft already knows, so an unsigned new version
/// can't be installed at all: not by noobify, and not by hand from a download.
pub fn smart_app_control_on() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"SYSTEM\CurrentControlSet\Control\CI\Policy"), wide("VerifiedAndReputablePolicyState"));
    let (mut value, mut size) = (0u32, 4u32);
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size) };
    read == 0 && value == 1
}

/// What a page about this says, for when Smart App Control blocks a version.
pub const BLOCKED_HELP: &str = "https://github.com/Xylloz/noobify-releases#if-windows-warns-you";

#[derive(Clone, PartialEq)]
pub enum State {
    /// This build was made without an update address.
    Off,
    Unchecked,
    Checking,
    Current,
    /// A newer version is out and nothing has been downloaded: a portable copy, or
    /// "Update automatically" is off.
    Available(Manifest),
    /// With how much has arrived, in percent.
    Downloading(Manifest, u8),
    /// Downloaded and verified: restarting installs it.
    Ready(Manifest),
    /// Windows would not run this version's setup (see `finish`); it is installed
    /// from the release page instead.
    Blocked(Manifest),
    /// Setup ran for this version and noobify is still the old one (setup's log
    /// says why): installed from the release page, or tried again.
    NotInstalled(Manifest),
    /// A newer version is out, and this copy is the older one the listener went back
    /// to: it waits for them to choose to update (see `held`).
    Held(Manifest),
    Failed(String),
}

impl State {
    /// The state in a sentence, for the Settings page.
    pub fn words(&self) -> String {
        match self {
            State::Off => "This copy does not look for updates.".to_owned(),
            State::Unchecked => "Has not looked for updates yet.".to_owned(),
            State::Checking => "Looking for updates...".to_owned(),
            State::Current => "Up to date.".to_owned(),
            State::Available(m) if going_back(&m.version) && installed() => format!("Stable noobify {} is out, to go back to from this experimental version.", m.version),
            State::Available(m) if going_back(&m.version) => format!("Stable noobify {} is out, to go back to. This copy was unzipped, not installed, so it is replaced by hand.", m.version),
            State::Available(m) if installed() => format!("noobify {} is out.", label(&m.version)),
            State::Available(m) => format!("noobify {} is out. This copy was unzipped, not installed, so it is replaced by hand.", label(&m.version)),
            State::Downloading(m, percent) => format!("Downloading noobify {}: {percent}%", label(&m.version)),
            State::Ready(m) if going_back(&m.version) => format!("Stable noobify {} is ready. Restarting goes back to it; your library and settings are kept.", m.version),
            State::Ready(m) if older(&m.version) => format!("noobify {} is ready. Restarting goes back to it; your library and settings are kept, and updates wait until you choose to update.", label(&m.version)),
            State::Ready(m) => format!("noobify {} is ready. Restarting installs it.", label(&m.version)),
            State::Blocked(m) => format!("noobify {} is out, but Windows' Smart App Control won't run it. It only runs apps that are signed or that it already knows, and noobify isn't signed yet. Running the installer yourself gets blocked the same way. {} keeps working as it is, and updates come through once noobify is signed.", m.version, CURRENT),
            State::NotInstalled(m) => format!("The update to noobify {} didn't finish installing, so this is still {}, which works as before. Click Try again, or install it yourself: download Noobify-{}-setup.exe from GitHub and run it. Your settings and songs are kept.", m.version, CURRENT, m.version),
            State::Held(m) => format!("You went back to this version, so updates wait. noobify {} is available: Update installs it, and updates carry on as before.", label(&m.version)),
            State::Failed(why) => format!("The update didn't come through. {}", crate::said::short(why, "GitHub")),
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::Off);
/// One check or download at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
/// The window, to redraw when the state changes and to close for the restart.
static WINDOW: OnceLock<egui::Context> = OnceLock::new();
/// Set by `restart`: once the window has closed, `finish` runs the setup program.
static APPLY: AtomicBool = AtomicBool::new(false);

/// Whether noobify is closing to be updated (or to go back to another version): it is
/// started again in a moment, as the other version (see `rejoin`).
pub fn applying() -> bool {
    APPLY.load(Ordering::SeqCst) || PRETEND_APPLY.load(Ordering::SeqCst)
}

/// A test run closing as if for an update, without one (e2e's `updatequit`).
static PRETEND_APPLY: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "e2e")]
pub fn pretend_applying() {
    PRETEND_APPLY.store(true, Ordering::SeqCst);
}

/// The verified setup program, held open from the moment it is checked until noobify
/// is gone, so nothing can swap the file between the check and the run.
static HELD: Mutex<Option<(PathBuf, std::fs::File)>> = Mutex::new(None);
/// Whether experimental updates are on (`Config::update_experimental`), read once.
static EXPERIMENTAL: OnceLock<AtomicBool> = OnceLock::new();
/// The older version picked to go back to, from the moment it is picked: what is
/// fetched and offered is that one, whatever a look for updates finds meanwhile.
static CHOSEN: Mutex<Option<String>> = Mutex::new(None);
/// What is known of the versions there are to go back to (see `look_for_older`).
static OLDER: Mutex<Older> = Mutex::new(Older::Unasked);

fn chosen() -> Option<String> {
    CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn experimental_on() -> bool {
    EXPERIMENTAL.get_or_init(|| AtomicBool::new(config::load().update_experimental)).load(Ordering::Relaxed)
}

/// The "Experimental updates" switch: kept, and looked for at once (an experimental
/// version, or the stable one to go back to).
pub fn set_experimental(on: bool) {
    config::update(|c| c.update_experimental = on);
    EXPERIMENTAL.get_or_init(|| AtomicBool::new(on)).store(on, Ordering::Relaxed);
    // The versions to go back to include experimental ones only with this on.
    if !matches!(older_versions(), Older::Looking) {
        set_older(Older::Unasked);
    }
    check_now();
}

/// Where this build looks for the manifest.
fn source() -> Option<&'static str> {
    option_env!("NOOBIFY_UPDATE_URL").map(str::trim).filter(|url| !url.is_empty())
}

/// Where experimental versions' manifest is: `NOOBIFY_EXPERIMENTAL_URL`, or beside a
/// GitHub release site's (on its standing "experimental" release, as the newest
/// release is only ever a stable one).
fn experimental_source() -> Option<String> {
    if let Some(url) = option_env!("NOOBIFY_EXPERIMENTAL_URL").map(str::trim).filter(|url| !url.is_empty()) {
        return Some(url.to_owned());
    }
    source()?.strip_suffix("/releases/latest/download/latest.json").map(|site| format!("{site}/releases/download/experimental/latest-experimental.json"))
}

/// Whether this copy can take experimental updates at all.
pub fn has_experimental() -> bool {
    experimental_source().is_some()
}

/// A version as people see it: an experimental one says so.
pub fn label(version: &str) -> String {
    if experimental(version) { format!("{version} (experimental)") } else { version.to_owned() }
}

pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set(state: State) {
    if !matches!(state, State::Downloading(_, percent) if percent > 0) {
        crate::trace(&format!("update: {}", state.words()));
    }
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = state;
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

/// Whether setup put this copy here: its uninstaller sits beside the program. Only
/// such a copy can be updated in place; a portable one is wherever it was unzipped.
pub fn installed() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists()))
}

/// Downloaded setup programs, and the log of the last one run.
fn folder() -> PathBuf {
    // (A test's is in its own profile, never the PC's: see `config::dir`.)
    #[cfg(test)]
    return config::dir().join("updates");
    #[cfg(not(test))]
    std::env::var_os("LOCALAPPDATA").map_or_else(config::dir, |local| PathBuf::from(local).join("noobify")).join("updates")
}

pub fn setup_log() -> PathBuf {
    folder().join("setup.log")
}

/// A version in order: its numbers ("0.10.2" is [0, 10, 2, 0]; a hotfix is the
/// fourth), then its place among that version's experimental ones: 0.5.0-beta.2 is
/// [0, 5, 0, 0] and 2, and 0.5.0 itself comes after every one of them. None for
/// anything else.
pub fn order(version: &str) -> Option<([u64; 4], u64)> {
    let (base, beta) = match version.split_once("-beta.") {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (base, n.parse().ok()?),
        Some(_) => return None,
        None => (version, u64::MAX),
    };
    let parts: Vec<u64> = base.split('.').map(|part| if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) { part.parse().ok() } else { None }).collect::<Option<_>>()?;
    if parts.len() > 4 {
        return None;
    }
    let mut numbers = [0; 4];
    numbers[..parts.len()].copy_from_slice(&parts);
    Some((numbers, beta))
}

/// Whether a version is an experimental one (0.5.0-beta.1).
pub fn experimental(version: &str) -> bool {
    order(version).is_some_and(|(_, beta)| beta != u64::MAX)
}

/// Whether `version` is a later one than `than`. Compared as numbers, so 0.10.0 is
/// after 0.9.9; a version that cannot be read is never newer.
fn newer(version: &str, than: &str) -> bool {
    matches!((order(version), order(than)), (Some(a), Some(b)) if a > b)
}

/// Whether `version` is the stable one this experimental copy goes back to, now that
/// experimental updates are off: whatever the newest stable one is, though older.
pub fn going_back(version: &str) -> bool {
    experimental(CURRENT) && !experimental(version) && order(version).is_some() && version != CURRENT && !experimental_on() && !newer(FLOOR, version)
}

/// Whether this copy should move to `version`: a newer one, or the way back.
fn wanted(version: &str) -> bool {
    newer(version, CURRENT) || going_back(version)
}

/// Whether `version` is an older one than this.
pub fn older(version: &str) -> bool {
    newer(CURRENT, version)
}

/// Whether going back to `hold` keeps `current` from moving to `version`: only while
/// `current` is that version, and only from newer ones. Updating by any other way
/// (the Update button, setup run by hand) ends the hold (see `hold_over`).
fn held(hold: &str, current: &str, version: &str) -> bool {
    !hold.is_empty() && hold == current && newer(version, current)
}

/// Whether a hold no longer means anything: the version running isn't the one gone
/// back to (it was updated since, or going back never installed).
fn hold_over(hold: &str, current: &str) -> bool {
    !hold.is_empty() && hold != current
}

/// Whether an address may be fetched: https, so nobody on the way can change what
/// arrives. Plain http is taken from this computer only, where there is no way.
fn trusted(url: &str) -> bool {
    url.starts_with("https://") || local(url)
}

/// Whether `url` is this PC's own (a test's server), read as a URL is: not
/// `http://localhost:80@evil.com`, which is evil.com's.
fn local(url: &str) -> bool {
    let Ok(uri) = url.parse::<::http::Uri>() else { return false };
    uri.scheme_str() == Some("http") && uri.authority().is_some_and(|a| !a.as_str().contains('@') && (a.host() == "127.0.0.1" || a.host().eq_ignore_ascii_case("localhost")))
}

fn agent(url: &str, patience: Duration) -> ureq::Agent {
    crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(patience)).https_only(!local(url)).build())
}

/// The file a version's setup program is saved as. None for a version that is not
/// numbers and dots (and an experimental one's "-beta.N"), which keeps a manifest from
/// naming a file anywhere else.
fn installer(version: &str) -> Option<PathBuf> {
    order(version)?;
    Some(folder().join(format!("noobify-{version}-setup.exe")))
}

/// Starts looking for updates: a few seconds after the window opens, then once a day.
pub fn start(window: &egui::Context) {
    // (A test run looks only when told to, at a build pointed at this computer. One
    // given `--releases` shows what the settings say of the last look, fetching
    // nothing.)
    if crate::offscreen() && !(crate::args::all().any(|a| a == "--updates") && source().is_some_and(local)) {
        if fixture().is_some() {
            let _ = WINDOW.set(window.clone());
            match config::load().update_seen {
                Some(seen) => consider(seen),
                None => set(State::Current),
            }
        }
        return;
    }
    let _ = WINDOW.set(window.clone());
    if source().is_none() {
        return;
    }
    set(State::Unchecked);
    crate::pool::spawn(|| {
        tidy();
        std::thread::sleep(Duration::from_secs(if crate::offscreen() { 1 } else { 5 }));
        // What the last look found still holds until the next one: a download that
        // was ready is offered again, one that was cut short is fetched again.
        if let Some(seen) = config::load().update_seen {
            let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            consider(seen);
        }
        loop {
            // (Offline, or working offline, not looked for: looked for once back.)
            if crate::net::up() && crate::now_secs().saturating_sub(config::load().update_checked) >= DAY {
                check();
            }
            std::thread::sleep(HOUR);
        }
    });
}

/// Clears out setup programs that are no longer wanted: all but one for a version
/// newer than this. After an update that leaves none.
fn tidy() {
    let cfg = config::load();
    if !cfg.update_tried.is_empty() && !wanted(&cfg.update_tried) {
        config::update(|c| c.update_tried.clear());
    }
    if !cfg.update_blocked.is_empty() && !wanted(&cfg.update_blocked) {
        config::update(|c| c.update_blocked.clear());
    }
    if hold_over(&cfg.update_hold, CURRENT) {
        if cfg.update_tried == cfg.update_hold {
            failed_back(&cfg.update_hold, format!("Going back to noobify {} didn't finish installing, so this is still {}, which works as before. Click Try again, or install it yourself from GitHub.", cfg.update_hold, CURRENT));
        }
        config::update(|c| c.update_hold.clear());
    }
    let Ok(files) = std::fs::read_dir(folder()) else { return };
    for file in files.flatten().map(|f| f.path()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let version = name.strip_prefix("noobify-").and_then(|n| n.strip_suffix("-setup.exe"));
        let keep = version.is_some_and(wanted) || file == setup_log();
        if !keep {
            let _ = std::fs::remove_file(&file);
        }
    }
}

/// The "Check for updates" button: looks now, and tries again what failed before.
pub fn check_now() {
    crate::pool::spawn(|| {
        config::update(|c| c.update_tried.clear());
        check();
    });
}

fn check() {
    let Some(url) = source() else { return };
    let Ok(_turn) = ONE_AT_A_TIME.try_lock() else { return };
    // Going back to an older version is under way: what is offered is that.
    if chosen().is_some() {
        return;
    }
    let before = state();
    set(State::Checking);
    // With experimental updates on, whichever is newer; one of the two missing is no
    // reason to miss the other.
    let found = match experimental_source().filter(|_| experimental_on()) {
        None => fetch(url),
        Some(early) => match (fetch(url), fetch(&early)) {
            (Ok(stable), Ok(early)) => Ok(if newer(&early.version, &stable.version) { early } else { stable }),
            (Ok(one), Err(e)) | (Err(e), Ok(one)) => {
                log::warn!("update: one of the two manifests couldn't be read: {e}");
                Ok(one)
            }
            (Err(e), Err(_)) => Err(e),
        },
    };
    match found {
        Ok(manifest) => {
            config::update(|c| (c.update_checked, c.update_seen) = (crate::now_secs(), Some(manifest.clone())));
            consider(manifest);
        }
        // Not written down as a look, so the next hour tries again. An update that
        // was already found stays on offer.
        Err(_) if matches!(before, State::Available(_) | State::Ready(_)) => set(before),
        Err(e) => set(State::Failed(crate::said::with_details("Couldn't look for updates. noobify keeps working as it is: try again later.", e))),
    }
}

fn fetch(url: &str) -> Result<Manifest, String> {
    if !trusted(url) {
        return Err("the update address is not https".into());
    }
    let mut answer = agent(url, Duration::from_secs(10)).get(url).call().map_err(|e| e.to_string())?;
    answer.body_mut().read_json().map_err(|e| e.to_string())
}

/// Decides what a manifest means for this copy, and acts on it.
fn consider(manifest: Manifest) {
    if chosen().is_some() {
        return;
    }
    if !wanted(&manifest.version) {
        return set(State::Current);
    }
    let cfg = config::load();
    if held(&cfg.update_hold, CURRENT, &manifest.version) {
        set(State::Held(manifest));
    } else if !installed() {
        set(State::Available(manifest));
    } else if cfg.update_blocked == manifest.version {
        set(State::Blocked(manifest));
    } else if !manifest.signed && smart_app_control_on() {
        // Its setup would be blocked: no use downloading it, or restarting for it.
        set(State::Blocked(manifest));
    } else if cfg.update_tried == manifest.version {
        // Setup ran for this version and noobify is still the old one. Running it
        // again on every start would close noobify each time for nothing.
        log::warn!("update: {} did not install; setup's log is {}", manifest.version, setup_log().display());
        set(State::NotInstalled(manifest));
    } else if !cfg.update_auto {
        set(State::Available(manifest));
    } else {
        download(manifest);
    }
}

/// The "Download" button, for when "Update automatically" is off.
pub fn download_now() {
    crate::pool::spawn(|| {
        let Ok(_turn) = ONE_AT_A_TIME.try_lock() else { return };
        if let State::Available(manifest) = state() {
            download(manifest);
        }
    });
}

/// Makes the setup program of `manifest` ready to run: downloaded and verified.
fn download(manifest: Manifest) {
    let Some(file) = installer(&manifest.version) else { return set(State::Failed("The update's details couldn't be read. Try again later.".into())) };
    // Already here from an earlier run.
    let have = std::fs::File::open(&file).and_then(digest);
    if !have.is_ok_and(|have| have.eq_ignore_ascii_case(&manifest.sha256)) {
        set(State::Downloading(manifest.clone(), 0));
        if let Err(e) = pull(&manifest, &file) {
            return set(State::Failed(e));
        }
    }
    set(State::Ready(manifest));
    // `--apply-update` installs it without waiting to be asked, for testing the
    // whole way through with nobody at the window.
    if crate::args::all().any(|a| a == "--apply-update") {
        restart();
    }
}

/// Downloads the setup program to `file`. It only gets that name once every byte has
/// arrived and their SHA-256 is the manifest's; anything else is deleted.
fn pull(manifest: &Manifest, file: &Path) -> Result<(), String> {
    if !trusted(&manifest.url) {
        return Err("the download address is not https".into());
    }
    let part = file.with_extension("part");
    let done = (|| -> Result<String, String> {
        std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
        let answer = agent(&manifest.url, Duration::from_secs(1800)).get(&manifest.url).call().map_err(|e| e.to_string())?;
        let size = answer.body().content_length();
        let mut body = answer.into_body().into_reader().take(LIMIT);
        let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut chunk = vec![0u8; 1 << 16];
        let (mut got, mut shown) = (0u64, 0u8);
        loop {
            let n = body.read(&mut chunk).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&chunk[..n]);
            out.write_all(&chunk[..n]).map_err(|e| e.to_string())?;
            got += n as u64;
            let percent = size.filter(|&size| size > 0).map_or(0, |size| (got * 100 / size).min(100) as u8);
            if percent != shown {
                shown = percent;
                set(State::Downloading(manifest.clone(), percent));
            }
        }
        out.sync_all().map_err(|e| e.to_string())?;
        Ok(format!("{:x}", hash.finalize()))
    })();
    let moved = match done {
        Ok(sum) if sum.eq_ignore_ascii_case(&manifest.sha256) => std::fs::rename(&part, file).map_err(|e| e.to_string()),
        Ok(_) => Err("the download was not the file the update named, so it was thrown away".into()),
        Err(e) => Err(crate::said::with_details("The download stopped partway. Check your internet connection and click Try again.", e)),
    };
    if moved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    moved
}

/// The SHA-256 of a file, in hex.
fn digest(mut file: std::fs::File) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Opens a file so that, for as long as it stays open, others can read and run it
/// but not change, replace or delete it.
fn open_held(file: &Path) -> std::io::Result<std::fs::File> {
    let mut how = std::fs::OpenOptions::new();
    how.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        how.share_mode(1); // FILE_SHARE_READ
    }
    how.open(file)
}

/// Installs the update that is ready: verifies the setup program one last time, then
/// closes the window. `finish` runs setup once noobify has put its things away.
pub fn restart() {
    crate::pool::spawn(|| {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let State::Ready(manifest) = state() else { return };
        let Some(file) = installer(&manifest.version) else { return };
        // The file has sat on disk since it was downloaded, so it is read again, through
        // the handle that then keeps it from being changed.
        let held = open_held(&file).and_then(|held| Ok((digest(held.try_clone()?)?, held)));
        match held {
            Ok((sum, held)) if sum.eq_ignore_ascii_case(&manifest.sha256) => {
                *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some((file, held));
                APPLY.store(true, Ordering::SeqCst);
                if let Some(window) = WINDOW.get() {
                    window.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            _ => {
                let _ = std::fs::remove_file(&file);
                set(State::Failed("The downloaded update was damaged, so it wasn't run. Click Try again to download it again.".into()));
            }
        }
    });
}

/// The release's page on GitHub: that version's own page when the manifest gives the
/// latest one.
pub fn page_of(m: &Manifest) -> String {
    let page = if m.page.starts_with("https://") { m.page.clone() } else { "https://github.com/Xylloz/noobify-releases/releases/latest".to_owned() };
    match page.strip_suffix("/latest") {
        Some(base) => format!("{base}/tag/v{}", m.version),
        None => page,
    }
}

/// Called when the window has closed. If that was for an update, runs the setup
/// program: silently, closing whatever still uses noobify's files, and with the word
/// that makes it start noobify again the way this one was started.
pub fn finish() {
    if !APPLY.load(Ordering::SeqCst) {
        return;
    }
    let Some((file, _held)) = HELD.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    // Not while a new Spotify token is being got and saved (see `auth::EXCHANGING`):
    // setup closes noobify, and the saved sign-in would be lost with it.
    let _exchanging = crate::auth::EXCHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let State::Ready(manifest) = state() else { return };
    // Arguments with spaces or quotes would not survive the trip through setup's
    // command line; noobify has none that matter.
    let args: Vec<String> = crate::args::all().skip(1).filter(|a| a != "--apply-update" && !a.contains([' ', '"'])).collect();
    // Going back holds updates at the version gone back to, for a version that knows
    // of holds. One from before them passes over the setting, and only offers what is
    // newer: it installs nothing unless asked.
    let back = chosen().is_some_and(|v| v == manifest.version);
    config::update(|c| {
        c.update_tried = manifest.version.clone();
        if back {
            c.update_hold = manifest.version.clone();
        }
    });
    // Outside noobify's job: setup closes noobify, and must not close with it.
    let started = crate::procs::outside(
        std::process::Command::new(&file)
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/FORCECLOSEAPPLICATIONS", "/RELAUNCH"])
            .arg(format!("/RELAUNCHARGS={}", args.join(" ")))
            .arg(format!("/LOG={}", setup_log().display())),
    );
    // Windows' Smart App Control (or a work PC's app policy) runs only programs it
    // already trusts, and a new version's setup is new to it. That is no crash.
    // Running it by hand is blocked the same way, so the listener is told so plainly
    // rather than sent off to download it, and noobify comes back as it was.
    if let Err(e) = &started {
        if matches!(e.raw_os_error(), Some(4551 | 1260)) {
            log::warn!("update: Windows blocked the setup program ({e})");
            config::update(|c| (c.update_blocked, c.update_tried, c.update_hold) = (manifest.version.clone(), String::new(), String::new()));
            crate::alert(&format!(
                "Windows' Smart App Control blocked the update to noobify {}.\n\nIt only runs apps that are signed or that it already knows, and noobify isn't signed yet. Running the installer yourself would be blocked the same way, so there's no need to download it.\n\nnoobify {} keeps working as it is and starts again when you click OK. Updates come through once noobify is signed.",
                manifest.version, CURRENT
            ));
            let _ = crate::procs::outside(std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(&args));
            return;
        }
    }
    if let Err(e) = started {
        crate::report_fatal(&format!("The update could not be started ({e}).\n\nnoobify is unchanged: start it again as usual."), true);
    }
}

/// The "Update" button while held: the hold ends, and updates carry on as they would
/// have (fetched by themselves, or offered with Download when that is off).
pub fn resume() {
    crate::pool::spawn(|| {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        config::update(|c| c.update_hold.clear());
        if let State::Held(manifest) = state() {
            consider(manifest);
        }
    });
}

/// The oldest version there is to go back to: 0.5.0, the first stable one, as those
/// before it weren't (nor are its betas). Until a copy is at least this, there is
/// nothing to go back to (`past_floor`), and an experimental one turned off stays as
/// it is until a stable one this new is out. Each file noobify keeps has only gained
/// fields since this one, which it passes over, so it starts with what a newer version
/// wrote and loses only what it doesn't know of. It can't set aside a file it can't
/// read (as `store` does now): it starts that file afresh, so this moves up whenever
/// a kept file changes in a way older versions can't read.
pub const FLOOR: &str = "0.5.0";

/// Whether this copy is `FLOOR` or later, so there can be older versions to go back to.
pub fn past_floor() -> bool {
    !newer(FLOOR, CURRENT)
}

/// A past release there is to go back to.
#[derive(Clone, PartialEq, Debug)]
pub struct Past {
    pub version: String,
    /// When it came out, as 2026-11-25.
    pub date: String,
    /// The one line its notes sum it up in.
    pub summary: String,
    /// Its setup program, and the manifest uploaded with it.
    setup: String,
    manifest: String,
    /// The setup program's SHA-256 as GitHub reckons it, when it says.
    digest: String,
}

/// What is known of the versions to go back to.
#[derive(Clone, PartialEq, Debug)]
pub enum Older {
    Unasked,
    Looking,
    Found(Vec<Past>),
    Failed(String),
}

pub fn older_versions() -> Older {
    OLDER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Going back to a version that didn't happen: the version, and why, said on the
/// Older versions row (with Try again) and once as a toast (see `said`).
#[derive(Clone, PartialEq, Debug)]
pub struct Failed {
    pub version: String,
    pub why: String,
}

static BACK_FAILED: Mutex<Option<Failed>> = Mutex::new(None);
static TO_SAY: Mutex<Option<String>> = Mutex::new(None);

pub fn back_failed() -> Option<Failed> {
    BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The next thing to say about going back, once.
pub fn said() -> Option<String> {
    TO_SAY.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn failed_back(version: &str, why: String) {
    log::warn!("update: going back to {version}: {why}");
    *TO_SAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(crate::said::short(&why, "GitHub"));
    *BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Failed { version: version.to_owned(), why });
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

fn set_older(older: Older) {
    *OLDER.lock().unwrap_or_else(|e| e.into_inner()) = older;
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

/// `--releases <file>` (with `--offscreen`): GitHub's list of releases is read from the
/// file instead, for a look at the settings with nothing fetched.
fn fixture() -> Option<PathBuf> {
    crate::offscreen().then(|| crate::args::all().skip_while(|a| a != "--releases").nth(1).map(PathBuf::from)).flatten()
}

/// Where GitHub lists this build's releases: beside the manifest it looks at.
fn releases_api() -> Option<String> {
    let repo = source()?.strip_prefix("https://github.com/")?.strip_suffix("/releases/latest/download/latest.json")?;
    let (owner, name) = repo.split_once('/')?;
    let fine = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (fine(owner) && fine(name)).then(|| format!("https://api.github.com/repos/{owner}/{name}/releases?per_page=40"))
}

/// Whether this copy can go back to an older version: an installed one, of a build
/// that updates from GitHub, from `FLOOR` on.
pub fn can_go_back() -> bool {
    fixture().is_some() || (past_floor() && installed() && releases_api().is_some())
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    published_at: Option<String>,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// The versions in GitHub's list of releases (`json`) that `current` can go back to,
/// newest first: stable ones from `FLOOR` on, and experimental ones too when
/// `experimental` is on, each with the setup program and manifest a release has.
pub fn past_versions(json: &str, current: &str, experimental: bool) -> Result<Vec<Past>, String> {
    let releases: Vec<Release> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut past: Vec<Past> = releases
        .into_iter()
        .filter_map(|r| {
            let version = r.tag_name.strip_prefix('v')?.to_owned();
            order(&version)?;
            let early = self::experimental(&version);
            // (A release marked other than its version says is not one of these.)
            if r.draft || r.prerelease != early || (early && !experimental) || !newer(current, &version) || newer(FLOOR, &version) {
                return None;
            }
            let asset = |name: &str| r.assets.iter().find(|a| a.name == name && a.browser_download_url.starts_with("https://"));
            // The copy updates download (and the release's manifest names), from 0.5.0-beta.12
            // on; before, the setup program itself.
            let setup = asset(&format!("Noobify-{version}-update.exe")).or_else(|| asset(&format!("Noobify-{version}-setup.exe")))?;
            let manifest = asset(if early { "latest-experimental.json" } else { "latest.json" })?;
            let digest = setup.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or_default();
            let body = r.body.unwrap_or_default();
            let summary = body.lines().skip_while(|l| l.trim() != "<!-- summary -->").nth(1).unwrap_or_default().trim().to_owned();
            Some(Past { date: r.published_at.unwrap_or_default().chars().take(10).collect(), summary, setup: setup.browser_download_url.clone(), manifest: manifest.browser_download_url.clone(), digest: digest.to_owned(), version })
        })
        .collect();
    past.sort_by(|a, b| order(&b.version).cmp(&order(&a.version)));
    past.dedup_by(|a, b| a.version == b.version);
    Ok(past)
}

/// GitHub's list of releases as last fetched: kept beside the downloaded updates (not
/// among them, which are cleared out), with its ETag, so asking again whether it
/// changed costs nothing of the hourly allowance GitHub gives each address.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Listed {
    fetched: u64,
    etag: String,
    body: String,
}

fn listed_file() -> PathBuf {
    folder().with_file_name("releases.json")
}

/// Not asked again for this long: past releases rarely change.
const LISTED_FOR: u64 = 6 * 3600;

/// The "Install an older version" button: finds the versions there are to go back to,
/// unless they are known already or being found.
pub fn look_for_older() {
    if matches!(older_versions(), Older::Looking | Older::Found(..)) {
        return;
    }
    set_older(Older::Looking);
    crate::pool::spawn(|| {
        let found = releases_json().and_then(|json| past_versions(&json, CURRENT, experimental_on()));
        set_older(match found {
            Ok(past) => Older::Found(past),
            Err(e) => Older::Failed(crate::said::with_details("Couldn't get the list of older versions from GitHub. Try again in a while.", e)),
        });
    });
}

fn releases_json() -> Result<String, String> {
    if let Some(file) = fixture() {
        return std::fs::read_to_string(file).map_err(|e| e.to_string());
    }
    let url = releases_api().ok_or("this copy doesn't update from GitHub")?;
    let mut kept: Listed = std::fs::read(listed_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if !kept.body.is_empty() && crate::now_secs().saturating_sub(kept.fetched) < LISTED_FOR {
        return Ok(kept.body);
    }
    let mut ask = agent(&url, Duration::from_secs(15)).get(&url).header("Accept", "application/vnd.github+json").header("User-Agent", "noobify");
    if !kept.body.is_empty() && !kept.etag.is_empty() {
        ask = ask.header("If-None-Match", &kept.etag);
    }
    // (ureq takes 304 for an error unless told otherwise.)
    let answer = ask.config().http_status_as_error(false).build().call();
    match answer {
        Ok(answer) if answer.status() == 304 => kept.fetched = crate::now_secs(),
        Ok(mut answer) if answer.status().is_success() => {
            let etag = answer.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
            let body = answer.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| e.to_string())?;
            kept = Listed { fetched: crate::now_secs(), etag, body };
        }
        // What was fetched before still lists what there is to go back to.
        Ok(_) | Err(_) if !kept.body.is_empty() => return Ok(kept.body),
        Ok(answer) => return Err(format!("GitHub answered {}", answer.status())),
        Err(e) => return Err(e.to_string()),
    }
    if let Some(dir) = listed_file().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec(&kept) {
        let _ = config::save(listed_file(), json);
    }
    Ok(kept.body)
}

/// An "Install" button in the list of older versions: fetches that version's manifest
/// from its release, then downloads and checks its setup program as an update's is.
/// Restarting then installs it (see `finish`), and updates are held there.
pub fn go_back(past: Past) {
    if fixture().is_some() || !installed() {
        return;
    }
    crate::pool::spawn(move || back_to(&past));
}

/// Try again, after going back to `version` didn't happen: finds it among the
/// versions there are to go back to and goes back to it.
pub fn retry_back(version: String) {
    if fixture().is_some() || !installed() {
        return;
    }
    crate::pool::spawn(move || {
        let found = releases_json().and_then(|json| past_versions(&json, CURRENT, experimental_on()));
        match found {
            Ok(past) => {
                let one = past.iter().find(|p| p.version == version).cloned();
                set_older(Older::Found(past));
                match one {
                    Some(one) => back_to(&one),
                    None => failed_back(&version, format!("noobify {version} is no longer offered to go back to.")),
                }
            }
            Err(e) => failed_back(&version, crate::said::with_details("Couldn't get the list of older versions from GitHub. Try again in a while.", e)),
        }
    });
}

fn back_to(past: &Past) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    *BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let manifest = match fetch(&past.manifest) {
        Ok(m) => m,
        Err(e) => return failed_back(&past.version, crate::said::with_details(&format!("Couldn't get noobify {} from GitHub. Check your internet connection and click Try again.", past.version), e)),
    };
    // The release's own manifest names this version's setup program, and the file
    // GitHub holds is the one it names.
    if manifest.version != past.version || manifest.url != past.setup || (!past.digest.is_empty() && !past.digest.eq_ignore_ascii_case(&manifest.sha256)) {
        return failed_back(&past.version, format!("The details of noobify {} didn't add up, so it wasn't downloaded. {} keeps working as it is.", past.version, CURRENT));
    }
    if !manifest.signed && smart_app_control_on() {
        return failed_back(&past.version, format!("Windows' Smart App Control won't run noobify {}: it isn't signed. {} keeps working as it is.", past.version, CURRENT));
    }
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(past.version.clone());
    download(manifest);
    // A download that didn't come through leaves nothing chosen, and says so.
    if let State::Failed(why) = state() {
        *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        failed_back(&past.version, format!("noobify {} didn't download. {}", past.version, crate::said::short(&why, "GitHub")));
        match config::load().update_seen {
            Some(seen) => consider(seen),
            None => set(State::Current),
        }
    }
}

/// What a version from before each of these doesn't show of what newer ones keep,
/// said before going back to it: from what the kept files gained since `FLOOR`.
const NEWER: [(&str, &str); 5] = [("0.5.0-beta.2", "the order of your pins"), ("0.5.0-beta.3", "the interface size"), ("0.5.0-beta.3", "the Clear theme"), ("0.5.0-beta.3", "how your lists are sorted"), ("0.5.0-beta.3", "when songs were added")];
/// The first version that keeps sign-ins sealed apart from the settings (see
/// `secrets`): one from before reads none of them.
const SEALED_SINCE: &str = "0.5.0-beta.3";

/// What to expect going back to `version`, in two or three lines.
pub fn going_back_to(version: &str) -> String {
    let mut said = Vec::new();
    if newer(SEALED_SINCE, version) {
        said.push("It keeps sign-ins differently, so you'll sign in to Spotify, SoundCloud, Last.fm and Discogs again there.".to_owned());
    }
    let missing: Vec<&str> = NEWER.iter().filter(|(since, _)| newer(since, version)).map(|(_, what)| *what).collect();
    if let Some((last, rest)) = missing.split_last() {
        let list = if rest.is_empty() { (*last).to_owned() } else { format!("{} or {last}", rest.join(", ")) };
        said.push(format!("It doesn't show {list}, and some of that may be lost when it saves."));
    }
    said.push("Your library, playlists and history stay.".to_owned());
    format!("Going back to noobify {}. {}", label(version), said.join(" "))
}

/// "Stay on this version", once an older one is ready: offers again what the last
/// look for updates found.
pub fn stay() {
    crate::pool::spawn(|| {
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        match config::load().update_seen {
            Some(seen) => consider(seen),
            None => set(State::Unchecked),
        }
    });
}

#[cfg(test)]
mod tests {
    /// Only this PC's own server is reached over plain http, read as a URL is: a name
    /// and password before the host never make another one local.
    #[test]
    fn only_this_pc_is_local() {
        for yes in ["http://127.0.0.1:8787/latest.json", "http://localhost/x", "http://localhost:1234"] {
            assert!(super::local(yes), "{yes}");
        }
        for no in ["http://localhost:80@evil.com/x", "http://127.0.0.1@evil.com", "http://localhost.evil.com/x", "https://localhost/x", "http://evil.com/?localhost"] {
            assert!(!super::local(no), "{no}");
        }
    }

    use super::*;

    #[test]
    fn a_blocked_update_points_at_its_own_release() {
        let m = Manifest { version: "0.3.3".into(), page: "https://github.com/Xylloz/noobify-releases/releases/latest".into(), ..Default::default() };
        assert_eq!(page_of(&m), "https://github.com/Xylloz/noobify-releases/releases/tag/v0.3.3");
        assert_eq!(page_of(&Manifest { version: "1.0".into(), ..Default::default() }), "https://github.com/Xylloz/noobify-releases/releases/tag/v1.0");
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("0.2.0", "0.1.1"));
        assert!(newer("1.0", "0.99.99"));
        assert!(newer("0.1.1.1", "0.1.1"));
        assert!(!newer("0.9.9", "0.10.0"));
    }

    #[test]
    fn the_same_version_is_not_newer() {
        assert!(!newer("0.1.1", "0.1.1"));
        assert!(!newer("0.1", "0.1.0"));
        assert!(!newer(CURRENT, CURRENT));
    }

    #[test]
    fn an_experimental_version_comes_before_its_stable_one() {
        assert!(newer("0.5.0-beta.1", "0.4.5"));
        assert!(newer("0.5.0-beta.2", "0.5.0-beta.1"));
        assert!(newer("0.5.0-beta.10", "0.5.0-beta.9"));
        assert!(newer("0.5.0", "0.5.0-beta.9"));
        assert!(newer("0.5.0.1", "0.5.0"));
        assert!(!newer("0.4.5", "0.5.0-beta.1"));
        assert!(experimental("0.5.0-beta.1") && !experimental("0.5.0") && !experimental("0.4.3.1"));
        assert_eq!(installer("0.5.0-beta.3").unwrap().file_name().unwrap(), "noobify-0.5.0-beta.3-setup.exe");
        assert_eq!(label("0.5.0-beta.3"), "0.5.0-beta.3 (experimental)");
        // The way back is only ever from an experimental version.
        assert!(!going_back("0.4.5") || experimental(CURRENT));
    }

    #[test]
    fn garbage_is_not_newer() {
        for version in ["", "latest", "v9.9.9", "9.9.9-beta", "9..9", "-1.0.0", "9.9.9.9.9", "..\\..\\evil", "9.9.9-beta.", "9.9.9-beta.1\\..\\x", "9.9.9-beta.-1", "9.9.9-alpha.1"] {
            assert!(!newer(version, "0.1.1"), "{version:?}");
            assert!(installer(version).is_none(), "{version:?}");
        }
    }

    #[test]
    fn only_https_or_this_computer() {
        assert!(trusted("https://example.com/latest.json"));
        assert!(trusted("http://127.0.0.1:8000/latest.json"));
        assert!(trusted("http://localhost/latest.json"));
        assert!(!trusted("http://example.com/latest.json"));
        assert!(!trusted("http://127.0.0.1.example.com/latest.json"));
        assert!(!trusted("http://localhost.example.com/latest.json"));
        assert!(!trusted("file:///C:/latest.json"));
    }

    #[test]
    fn hotfixes_and_experimental_versions_fall_in_order() {
        let mut versions = ["0.5.0", "0.4.5.1", "0.5.0-beta.2", "0.4.3.1", "0.5.0-beta.10", "0.4.5", "0.5.0.1", "0.5.0-beta.1", "0.4.10"];
        versions.sort_by_key(|v| order(v).unwrap());
        assert_eq!(versions, ["0.4.3.1", "0.4.5", "0.4.5.1", "0.4.10", "0.5.0-beta.1", "0.5.0-beta.2", "0.5.0-beta.10", "0.5.0", "0.5.0.1"]);
        assert!(!newer("0.5.0", FLOOR) && !newer(FLOOR, "0.5.0"));
        assert!(newer(FLOOR, "0.4.5.1") && newer(FLOOR, "0.5.0-beta.12") && newer("0.5.0.1", FLOOR));
    }

    #[test]
    fn a_hold_keeps_back_only_newer_versions_of_the_one_gone_back_to() {
        // On 0.4.5.1, gone back to: newer ones wait, experimental or not.
        assert!(held("0.4.5.1", "0.4.5.1", "0.5.0"));
        assert!(held("0.4.5.1", "0.4.5.1", "0.4.5.2"));
        assert!(held("0.5.0-beta.1", "0.5.0-beta.1", "0.5.0-beta.2"));
        // Nothing older or the same is held back (nor wanted anyway).
        assert!(!held("0.4.5.1", "0.4.5.1", "0.4.5.1"));
        assert!(!held("0.4.5.1", "0.4.5.1", "0.4.5"));
        // No hold, or a hold on another version than the one running: as usual.
        assert!(!held("", "0.4.5.1", "0.5.0"));
        assert!(!held("0.4.5.1", "0.5.0", "0.5.1"));
        // Cleared by updating past it (or by going back not installing).
        assert!(hold_over("0.4.5.1", "0.5.0"));
        assert!(hold_over("0.4.5.1", "0.5.0-beta.2"));
        assert!(!hold_over("0.4.5.1", "0.4.5.1"));
        assert!(!hold_over("", "0.5.0"));
    }

    const RELEASES: &str = include_str!("fixtures/github-releases.json");

    #[test]
    fn the_versions_to_go_back_to_come_from_githubs_list() {
        // (Recorded once from Xylloz/noobify-releases, the notes cut short.) Every one
        // of them is from before 0.5.0, the first stable version: none is offered, even
        // to a copy past it, with experimental updates on or off.
        assert!(past_versions(RELEASES, "0.5.2", false).unwrap().is_empty());
        assert!(past_versions(RELEASES, "0.5.2", true).unwrap().is_empty());
        assert!(past_versions(RELEASES, FLOOR, false).unwrap().is_empty());
    }

    #[test]
    fn a_release_without_its_files_or_marked_wrongly_is_not_offered() {
        let release = |tag: &str, pre: bool, assets: &str| format!(r#"[{{"tag_name": "{tag}", "prerelease": {pre}, "published_at": null, "body": null, "assets": [{assets}]}}]"#);
        let files = |v: &str, manifest: &str| format!(r#"{{"name": "Noobify-{v}-setup.exe", "browser_download_url": "https://example.com/s.exe", "digest": null}}, {{"name": "{manifest}", "browser_download_url": "https://example.com/m.json"}}"#);
        assert_eq!(past_versions(&release("v0.5.1", false, &files("0.5.1", "latest.json")), "0.5.2", false).unwrap().len(), 1);
        // Older than 0.5.0: never.
        assert!(past_versions(&release("v0.4.6", false, &files("0.4.6", "latest.json")), "0.5.2", false).unwrap().is_empty());
        assert!(past_versions(&release("v0.5.0-beta.12", true, &files("0.5.0-beta.12", "latest-experimental.json")), "0.5.2", true).unwrap().is_empty());
        // No manifest, no setup program, or a download that isn't https.
        assert!(past_versions(&release("v0.5.1", false, &files("0.5.1", "other.json")), "0.5.2", false).unwrap().is_empty());
        assert!(past_versions(&release("v0.5.1", false, &files("0.5.3", "latest.json")), "0.5.2", false).unwrap().is_empty());
        assert!(past_versions(&release("v0.5.1", false, &files("0.5.1", "latest.json").replace("https://example.com/s.exe", "http://example.com/s.exe")), "0.5.2", false).unwrap().is_empty());
        // A stable version marked a pre-release, or an experimental one that isn't.
        assert!(past_versions(&release("v0.5.1", true, &files("0.5.1", "latest.json")), "0.5.2", true).unwrap().is_empty());
        assert!(past_versions(&release("v0.5.2-beta.1", false, &files("0.5.2-beta.1", "latest-experimental.json")), "0.5.2", true).unwrap().is_empty());
        // A tag that isn't a version.
        assert!(past_versions(&release("v0.5.1\\\\..\\\\x", false, &files("0.5.1", "latest.json")), "0.5.2", false).unwrap().is_empty());
        let one = &past_versions(&release("v0.5.1", false, &files("0.5.1", "latest.json")), "0.5.2", false).unwrap()[0];
        assert_eq!((one.date.as_str(), one.summary.as_str(), one.digest.as_str()), ("", "", ""));
        assert_eq!(one.setup, "https://example.com/s.exe");
        // The copy updates download, as its manifest names it, where the release has one.
        let both = files("0.5.1", "latest.json") + r#", {"name": "Noobify-0.5.1-update.exe", "browser_download_url": "https://example.com/u.exe", "digest": null}"#;
        assert_eq!(past_versions(&release("v0.5.1", false, &both), "0.5.2", false).unwrap()[0].setup, "https://example.com/u.exe");
        assert!(past_versions("not json", "0.5.2", false).is_err());
    }

    #[test]
    fn going_back_says_what_the_older_version_wont_have() {
        let to_floor = going_back_to("0.4.5.1");
        assert!(to_floor.contains("sign in to Spotify, SoundCloud, Last.fm and Discogs again"), "{to_floor}");
        assert!(to_floor.contains("the order of your pins, the interface size, the Clear theme, how your lists are sorted or when songs were added"), "{to_floor}");
        // 0.5.0-beta.2 has the pins, not the rest.
        let to_beta = going_back_to("0.5.0-beta.2");
        assert!(to_beta.contains("sign in") && !to_beta.contains("pins") && to_beta.contains("the interface size"), "{to_beta}");
        // A version with sealed sign-ins and all of these says only what stays.
        assert_eq!(going_back_to("0.5.0"), "Going back to noobify 0.5.0. Your library, playlists and history stay.");
    }

    #[test]
    fn settings_from_before_holds_have_none() {
        let old: crate::config::Config = serde_json::from_str(r#"{"update_auto": true}"#).unwrap();
        assert!(old.update_hold.is_empty());
    }

    #[test]
    fn a_manifest_reads_with_or_without_the_optional_parts() {
        let m: Manifest = serde_json::from_str(r#"{ "version": "0.2.0", "url": "https://example.com/s.exe", "sha256": "ab" }"#).unwrap();
        assert_eq!((m.version.as_str(), m.notes.as_str(), m.page.as_str()), ("0.2.0", "", ""));
    }
}
