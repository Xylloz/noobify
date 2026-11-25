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
            State::Ready(m) => format!("noobify {} is ready. Restarting installs it.", label(&m.version)),
            State::Blocked(m) => format!("noobify {} is out, but Windows' Smart App Control won't run it. It only runs apps that are signed or that it already knows, and noobify isn't signed yet. Running the installer yourself gets blocked the same way. {} keeps working as it is, and updates come through once noobify is signed.", m.version, CURRENT),
            State::NotInstalled(m) => format!("The update to noobify {} didn't finish installing, so this is still {}, which works as before. Click Try again, or install it yourself: download Noobify-{}-setup.exe from GitHub and run it. Your settings and songs are kept.", m.version, CURRENT, m.version),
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
/// The verified setup program, held open from the moment it is checked until noobify
/// is gone, so nothing can swap the file between the check and the run.
static HELD: Mutex<Option<(PathBuf, std::fs::File)>> = Mutex::new(None);
/// Whether experimental updates are on (`Config::update_experimental`), read once.
static EXPERIMENTAL: OnceLock<AtomicBool> = OnceLock::new();

fn experimental_on() -> bool {
    EXPERIMENTAL.get_or_init(|| AtomicBool::new(config::load().update_experimental)).load(Ordering::Relaxed)
}

/// The "Experimental updates" switch: kept, and looked for at once (an experimental
/// version, or the stable one to go back to).
pub fn set_experimental(on: bool) {
    config::update(|c| c.update_experimental = on);
    EXPERIMENTAL.get_or_init(|| AtomicBool::new(on)).store(on, Ordering::Relaxed);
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
    experimental(CURRENT) && !experimental(version) && order(version).is_some() && version != CURRENT && !experimental_on()
}

/// Whether this copy should move to `version`: a newer one, or the way back.
fn wanted(version: &str) -> bool {
    newer(version, CURRENT) || going_back(version)
}

/// Whether an address may be fetched: https, so nobody on the way can change what
/// arrives. Plain http is taken from this computer only, where there is no way.
fn trusted(url: &str) -> bool {
    url.starts_with("https://") || local(url)
}

fn local(url: &str) -> bool {
    ["http://127.0.0.1", "http://localhost"].iter().any(|own| url.strip_prefix(own).is_some_and(|rest| rest.starts_with([':', '/']) || rest.is_empty()))
}

fn agent(url: &str, patience: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(patience)).https_only(!local(url)).build().into()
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
    // (A test run looks only when told to, at a build pointed at this computer.)
    if crate::offscreen() && !(std::env::args().any(|a| a == "--updates") && source().is_some_and(local)) {
        return;
    }
    let _ = WINDOW.set(window.clone());
    if source().is_none() {
        return;
    }
    set(State::Unchecked);
    std::thread::spawn(|| {
        tidy();
        std::thread::sleep(Duration::from_secs(if crate::offscreen() { 1 } else { 5 }));
        // What the last look found still holds until the next one: a download that
        // was ready is offered again, one that was cut short is fetched again.
        if let Some(seen) = config::load().update_seen {
            let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            consider(seen);
        }
        loop {
            if crate::now_secs().saturating_sub(config::load().update_checked) >= DAY {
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
    std::thread::spawn(|| {
        config::update(|c| c.update_tried.clear());
        check();
    });
}

fn check() {
    let Some(url) = source() else { return };
    let Ok(_turn) = ONE_AT_A_TIME.try_lock() else { return };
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
    if !wanted(&manifest.version) {
        return set(State::Current);
    }
    let cfg = config::load();
    if !installed() {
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
    std::thread::spawn(|| {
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
    if std::env::args().any(|a| a == "--apply-update") {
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
    std::thread::spawn(|| {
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
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--apply-update" && !a.contains([' ', '"'])).collect();
    config::update(|c| c.update_tried = manifest.version.clone());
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
            config::update(|c| (c.update_blocked, c.update_tried) = (manifest.version.clone(), String::new()));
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

#[cfg(test)]
mod tests {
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
    fn a_manifest_reads_with_or_without_the_optional_parts() {
        let m: Manifest = serde_json::from_str(r#"{ "version": "0.2.0", "url": "https://example.com/s.exe", "sha256": "ab" }"#).unwrap();
        assert_eq!((m.version.as_str(), m.notes.as_str(), m.page.as_str()), ("0.2.0", "", ""));
    }
}
