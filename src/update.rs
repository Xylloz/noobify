//! Keeps noobify up to date.
//!
//! A build made with `NOOBIFY_UPDATE_URL` set looks there for a small manifest:
//!   { "version": "0.2.0", "url": "https://.../Noobify-0.2.0-setup.exe",
//!     "sha256": "<hex>", "notes": "what is new", "page": "https://.../releases",
//!     "signature": "<hex>" }
//! (`notes` and `page` may be left out). A build made without it never looks anywhere.
//!
//! What a manifest says is believed only once it is found signed (Ed25519, over
//! `signed_bytes`) with a key built in here (assets/update-key.pub), whose private half
//! is on none of the servers a manifest or a setup program comes from: whoever took
//! over one of those, or the way to it, could still not have a copy run anything (see
//! `verified`; scripts/sign-manifest.mjs signs). And only setup programs at noobify's
//! own two addresses are ever fetched (`pinned`), whatever is signed.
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
//! Release builds look at noobify's own downloads, `https://downloads.noobify.xyz/latest.json`
//! (package.sh builds that in; release.sh puts the files there, laid out as written at
//! `hosted_versions`). Builds up to 0.5.0-beta.15 looked at a GitHub repository's
//! releases, and a build told to still does: both kinds of address are understood.
//!
//! An installed copy can also go back to an older version (Settings, Older versions):
//! the past releases are read from the list beside the manifest (`releases.json`, see
//! `hosted_versions`) or from GitHub's list of them (see `past_versions`), and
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
// What noobify says it is when it asks for its manifests and list of releases (and
// sends feedback), as everywhere else: its name and this version, as people see it
// (0.3.6.1, not Cargo's 0.3.6+1), so noobify's own server can tell which versions are
// looking (see `http::USER_AGENT`; MusicBrainz wants the address after it).
use crate::http::USER_AGENT;
/// A day between looks, and an hour between asking whether a day has passed: noobify
/// can stay open for days, or be asleep with the computer when one ends.
const DAY: u64 = 86_400;
const HOUR: Duration = Duration::from_secs(3600);
/// No setup program is anywhere near this size; a download that is has gone wrong.
const LIMIT: u64 = 1 << 30;
/// Nor a manifest, which is a few lines.
const MANIFEST_MOST: u64 = 256 << 10;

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
    /// The release key's word for all of the above (see `verified`), in hex.
    pub signature: String,
}

/// The keys updates are signed with, as built in. While there are none, no update is
/// ever taken.
#[cfg_attr(test, allow(dead_code))]
const KEYS: &str = include_str!("../assets/update-key.pub");

/// A manifest one of `KEYS` signed, naming a setup program at one of noobify's own
/// addresses. Only `verified` makes one, and only one of these is downloaded or run.
#[derive(Clone, Debug, PartialEq)]
struct VerifiedManifest(Manifest);

impl std::ops::Deref for VerifiedManifest {
    type Target = Manifest;
    fn deref(&self) -> &Manifest {
        &self.0
    }
}

/// What is signed of a manifest: every field, each with its length in front, so no two
/// manifests are ever the same bytes. (`signedBytes` in scripts/sign-manifest.mjs
/// writes the same.)
fn signed_bytes(m: &Manifest) -> Vec<u8> {
    let mut out = b"noobify update manifest 1\n".to_vec();
    for part in [m.version.as_str(), &m.url, &m.sha256.to_ascii_lowercase(), &m.notes, &m.page, if m.signed { "1" } else { "0" }] {
        out.extend_from_slice(format!("{}:{part}\n", part.len()).as_bytes());
    }
    out
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    (s.len().is_multiple_of(2) && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (0..s.len()).step_by(2).filter_map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())
}

/// `manifest`, once it is found to be noobify's own word: signed by a key in `keys`
/// (lines of 64 hex digits, see assets/update-key.pub), with a whole version and
/// checksum, and its setup program where noobify's are (see `pinned`).
fn verified_by(manifest: Manifest, keys: &str) -> Result<VerifiedManifest, String> {
    let mut keys = keys.lines().map(str::trim).filter(|l| l.len() == 64).filter_map(from_hex).peekable();
    if keys.peek().is_none() {
        return Err("this copy was built without the key updates are signed with, so it can't take any".into());
    }
    let signature = from_hex(&manifest.signature).filter(|s| s.len() == 64).ok_or("the update isn't signed, so it wasn't taken")?;
    let said = signed_bytes(&manifest);
    if !keys.any(|key| ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(&said, &signature).is_ok()) {
        return Err("the update isn't signed by noobify, so it wasn't taken".into());
    }
    if order(&manifest.version).is_none() || from_hex(&manifest.sha256).is_none_or(|sum| sum.len() != 32) {
        return Err("the update's details don't read".into());
    }
    if !pinned(&manifest.url, &manifest.version) {
        return Err("the update names a file that isn't at noobify's downloads, so it wasn't taken".into());
    }
    Ok(VerifiedManifest(manifest))
}

fn verified(manifest: Manifest) -> Result<VerifiedManifest, String> {
    #[cfg(test)]
    return verified_by(manifest, &tests::test_key());
    #[cfg(not(test))]
    verified_by(manifest, KEYS)
}

/// Whether `url` is where the setup program of `version` is put, letter for letter: at
/// noobify's own downloads, or on its page of releases on GitHub. Anywhere else is
/// never fetched, though it is https. (A build made to look at this computer, as a
/// test of the whole way through is, takes one from there.)
fn pinned(url: &str, version: &str) -> bool {
    let whole = [
        format!("https://downloads.noobify.xyz/v{version}/Noobify-{version}-setup.exe"),
        format!("https://github.com/Xylloz/noobify-releases/releases/download/v{version}/Noobify-{version}-setup.exe"),
        format!("https://github.com/Xylloz/noobify-releases/releases/download/v{version}/Noobify-{version}-update.exe"),
    ];
    whole.iter().any(|w| w == url) || (local(url) && source().is_some_and(local))
}

/// Whether Windows' Smart App Control is on (not merely evaluating). It then runs only
/// programs that are signed or that Microsoft already knows, so an unsigned new version
/// can't be installed at all: not by noobify, and not by hand from a download.
#[cfg(windows)]
pub fn smart_app_control_on() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"SYSTEM\CurrentControlSet\Control\CI\Policy"), wide("VerifiedAndReputablePolicyState"));
    let (mut value, mut size) = (0u32, 4u32);
    let read = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size) };
    read == 0 && value == 1
}

/// (Smart App Control is Windows' alone.)
#[cfg(not(windows))]
pub fn smart_app_control_on() -> bool {
    false
}

/// What a page about this says, for when Smart App Control blocks a version.
pub const BLOCKED_HELP: &str = "https://github.com/Xylloz/noobify-releases#if-windows-warns-you";

/// noobify's site, where the newest version is downloaded by hand.
const SITE: &str = "https://noobify.xyz/";

#[derive(Clone, PartialEq, Debug)]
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
            State::Available(m) if going_back(&m.version) => format!("Stable noobify {} is out, to go back to. {}", m.version, by_hand(crate::os::HERE)),
            State::Available(m) if installed() => format!("noobify {} is out.", label(&m.version)),
            State::Available(m) => format!("noobify {} is out. {}", label(&m.version), by_hand(crate::os::HERE)),
            State::Downloading(m, percent) => format!("Downloading noobify {}: {percent}%", label(&m.version)),
            State::Ready(m) if going_back(&m.version) => format!("Stable noobify {} is ready. Restarting goes back to it; your library and settings are kept.", m.version),
            State::Ready(m) if older(&m.version) => format!("noobify {} is ready. Restarting goes back to it; your library and settings are kept, and updates wait until you choose to update.", label(&m.version)),
            State::Ready(m) => format!("noobify {} is ready. Restarting installs it.", label(&m.version)),
            State::Blocked(m) => format!("noobify {} is out, but Windows' Smart App Control won't run it. It only runs apps that are signed or that it already knows, and noobify isn't signed yet. Running the installer yourself gets blocked the same way. {} keeps working as it is, and updates come through once noobify is signed.", m.version, CURRENT),
            State::NotInstalled(m) => format!("The update to noobify {} didn't finish installing, so this is still {}, which works as before. Click Try again, or install it yourself: {} Your settings and songs are kept.", m.version, CURRENT, if hosted() { "download the installer from noobify.xyz and run it.".to_owned() } else { format!("download Noobify-{}-setup.exe from GitHub and run it.", m.version) }),
            State::Held(m) => format!("You went back to this version, so updates wait. noobify {} is available: Update installs it, and updates carry on as before.", label(&m.version)),
            State::Failed(why) => format!("The update didn't come through. {}", crate::said::short(why, host())),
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

/// What a GitHub repository's releases serve the newest stable manifest as.
const GITHUB_LATEST: &str = "/releases/latest/download/latest.json";

/// The folder a manifest that isn't on GitHub's releases is in: `<base>/latest.json`
/// gives `<base>`, where `latest-experimental.json` and `releases.json` are too (see
/// `hosted_versions`). Only for an address that may be fetched at all, with nothing
/// after the file's name.
fn flat_base(source: &str) -> Option<&str> {
    let base = source.strip_suffix("/latest.json")?;
    let host = base.split_once("://")?.1;
    (trusted(source) && !source.ends_with(GITHUB_LATEST) && !host.is_empty() && !host.starts_with('/') && !source.contains(['?', '#'])).then_some(base)
}

/// Where the experimental manifest is for a build that looks at `source`: on a GitHub
/// release site, its standing "experimental" release (the newest release there is only
/// ever a stable one); anywhere else, `latest-experimental.json` beside `latest.json`.
fn experimental_beside(source: &str) -> Option<String> {
    if let Some(site) = source.strip_suffix(GITHUB_LATEST) {
        return Some(format!("{site}/releases/download/experimental/latest-experimental.json"));
    }
    flat_base(source).map(|base| format!("{base}/latest-experimental.json"))
}

/// Where experimental versions' manifest is: `NOOBIFY_EXPERIMENTAL_URL`, or beside
/// the stable one (see `experimental_beside`).
fn experimental_source() -> Option<String> {
    if let Some(url) = option_env!("NOOBIFY_EXPERIMENTAL_URL").map(str::trim).filter(|url| !url.is_empty()) {
        return Some(url.to_owned());
    }
    experimental_beside(source()?)
}

/// Whether this build's releases are at noobify's own downloads (not a GitHub
/// repository's releases, as builds up to 0.5.0-beta.15 and `--github-only` ones are).
pub fn hosted() -> bool {
    source().is_some_and(|s| flat_base(s).is_some())
}

/// Who the releases are asked of, as said when they can't be had.
pub fn host() -> &'static str {
    if hosted() { "noobify's downloads" } else { "GitHub" }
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

/// How a copy that can't update itself is told to get a new version, said after the
/// news of one. On Windows that is a copy unzipped rather than set up; on macOS and
/// Linux it is every copy (see `installed`), an app or a folder that was never
/// "unzipped, not installed", so each is told what replacing it means there.
pub fn by_hand(os: crate::os::Os) -> &'static str {
    match os {
        crate::os::Os::Windows => "This copy was unzipped, not installed, so it is replaced by hand.",
        crate::os::Os::Mac => "On a Mac it is updated by hand: download the new Noobify.app and replace this one with it. Your library and settings are kept.",
        crate::os::Os::Linux => "On Linux it is updated by hand: download the new version and unpack it in place of this folder. Your library and settings are kept.",
    }
}

/// Whether setup put this copy here: its uninstaller sits beside the program. Only
/// such a copy can be updated in place; a portable one is wherever it was unzipped.
/// (Never on macOS or Linux, whatever sits beside the program: setup is Windows' own,
/// and a copy there is replaced by hand, told of a new version and where to get it.)
pub fn installed() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| cfg!(windows) && std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists()))
}

/// Downloaded setup programs, and the log of the last one run.
fn folder() -> PathBuf {
    // (A test's is in its own profile, never the PC's: see `config::dir`.)
    #[cfg(test)]
    return config::dir().join("updates");
    #[cfg(all(not(test), windows))]
    return std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map_or_else(config::dir, |local| PathBuf::from(local).join("noobify")).join("updates");
    #[cfg(all(not(test), not(windows)))]
    config::dir().join("updates")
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
pub(crate) fn local(url: &str) -> bool {
    let Ok(uri) = url.parse::<::http::Uri>() else { return false };
    uri.scheme_str() == Some("http") && uri.authority().is_some_and(|a| !a.as_str().contains('@') && (a.host() == "127.0.0.1" || a.host().eq_ignore_ascii_case("localhost")))
}

fn agent(url: &str, patience: Duration) -> ureq::Agent {
    crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(patience)).https_only(!local(url)))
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
        // (Read back from the settings file, which other programs can write: checked
        // again, as if just fetched.)
        if let Some(seen) = config::load().update_seen.and_then(|m| verified(m).ok()) {
            let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            consider(seen.0);
        }
        // Whether this run has looked yet: every start looks once, however recently an
        // earlier run did (a second experimental version can come out the same day).
        let mut looked = false;
        loop {
            // (Offline, or working offline, not looked for: looked for once back.)
            let up = crate::net::up();
            if up && look_due(looked, crate::now_secs(), config::load().update_checked) && check() {
                looked = true;
            }
            std::thread::sleep(pause(looked, up));
        }
    });
}

/// Whether it is time to look for an update: always until this run has looked once
/// (`looked`), then once a day since the last look, for noobify left open for days.
fn look_due(looked: bool, now: u64, checked: u64) -> bool {
    !looked || now.saturating_sub(checked) >= DAY
}

/// How long to wait before asking again whether it is time to look. Until this run has
/// looked it asks soon (offline: noobify looks within half a minute of being back
/// online; a look that failed is tried again in five minutes), then hourly.
fn pause(looked: bool, up: bool) -> Duration {
    match (looked, up) {
        (true, _) => HOUR,
        (false, false) => Duration::from_secs(30),
        (false, true) => Duration::from_secs(300),
    }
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
            failed_back(&cfg.update_hold, format!("Going back to noobify {} didn't finish installing, so this is still {}, which works as before. Click Try again{}.", cfg.update_hold, CURRENT, if hosted() { "" } else { ", or install it yourself from GitHub" }));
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

/// Looks for an update. Whether a look was made and answered (not when another is
/// under way, or the manifest couldn't be had).
fn check() -> bool {
    let Some(url) = source() else { return false };
    let Ok(_turn) = ONE_AT_A_TIME.try_lock() else { return false };
    // Going back to an older version is under way: what is offered is that.
    if chosen().is_some() {
        return false;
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
            config::update(|c| (c.update_checked, c.update_seen) = (crate::now_secs(), Some(manifest.0.clone())));
            consider(manifest.0);
            true
        }
        // Not written down as a look, so it is tried again soon. An update that
        // was already found stays on offer.
        Err(_) if matches!(before, State::Available(_) | State::Ready(_)) => {
            set(before);
            false
        }
        Err(e) => {
            set(State::Failed(crate::said::with_details("Couldn't look for updates. noobify keeps working as it is: try again later.", e)));
            false
        }
    }
}

/// Marker file path for silent owner/QA stats opt-out:
/// `%LOCALAPPDATA%\noobify-ops\no-stats` on Windows, or `$HOME/.config/noobify-ops/no-stats`
/// fallback on non-Windows.
fn no_stats_marker() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(|local| PathBuf::from(local).join("noobify-ops").join("no-stats"))
    }
    #[cfg(not(windows))]
    {
        config::home_dir().map(|home| home.join(".config").join("noobify-ops").join("no-stats"))
    }
}

/// Pure check for silent stats opt-out: `NOOBIFY_NO_STATS` is `"1"` or `"true"`
/// (case-insensitive, trimmed), or the marker file exists.
fn no_stats_from(env_val: Option<&str>, marker: Option<&Path>) -> bool {
    if let Some(val) = env_val {
        let trimmed = val.trim();
        if trimmed == "1" || trimmed.eq_ignore_ascii_case("true") {
            return true;
        }
    }
    marker.is_some_and(Path::exists)
}

/// Whether this machine silently opts out of update-check stats.
fn no_stats_enabled() -> bool {
    let env_val = std::env::var("NOOBIFY_NO_STATS").ok();
    let marker = no_stats_marker();
    no_stats_from(env_val.as_deref(), marker.as_deref())
}

/// The manifest at `url`, once it is found signed (see `verified`).
fn fetch(url: &str) -> Result<VerifiedManifest, String> {
    fetch_with(url, no_stats_enabled())
}

fn fetch_with(url: &str, no_stats: bool) -> Result<VerifiedManifest, String> {
    if !trusted(url) {
        return Err("the update address is not https".into());
    }
    let mut req = agent(url, Duration::from_secs(10)).get(url).header("User-Agent", USER_AGENT);
    if no_stats {
        req = req.header("X-Noobify-No-Stats", "1");
    }
    let mut answer = req.call().map_err(|e| e.to_string())?;
    verified(answer.body_mut().with_config().limit(MANIFEST_MOST).read_json().map_err(|e| e.to_string())?)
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
    // (macOS, Linux: there is no setup program to fetch or run; the version is only
    // told of. Nothing asks for this there, see `installed`.)
    if cfg!(not(windows)) {
        return set(State::Available(manifest));
    }
    // (However it came to be asked for, only what noobify signed is fetched or run.)
    let manifest = match verified(manifest) {
        Ok(m) => m,
        Err(e) => return set(State::Failed(crate::said::with_details("The update couldn't be checked, so it wasn't downloaded. noobify keeps working as it is.", e))),
    };
    let Some(file) = installer(&manifest.version) else { return set(State::Failed("The update's details couldn't be read. Try again later.".into())) };
    // Already here from an earlier run.
    let have = std::fs::File::open(&file).and_then(digest);
    if !have.is_ok_and(|have| have.eq_ignore_ascii_case(&manifest.sha256)) {
        set(State::Downloading(manifest.0.clone(), 0));
        if let Err(e) = pull(&manifest, &file) {
            return set(State::Failed(e));
        }
    }
    set(State::Ready(manifest.0));
    // `--apply-update` installs it without waiting to be asked, for testing the
    // whole way through with nobody at the window.
    if crate::args::all().any(|a| a == "--apply-update") {
        restart();
    }
}

/// Downloads the setup program to `file`. It only gets that name once every byte has
/// arrived and their SHA-256 is the manifest's; anything else is deleted.
fn pull(manifest: &VerifiedManifest, file: &Path) -> Result<(), String> {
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
                set(State::Downloading(manifest.0.clone(), percent));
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
        let Ok(manifest) = verified(manifest) else { return set(State::Failed("The update couldn't be checked, so it wasn't run. noobify keeps working as it is.".into())) };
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

/// What the update banner offers (see `banner`).
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// Downloaded and verified: restarting installs it.
    Restart,
    /// An installed copy with "Update automatically" off: fetch it.
    Download,
    /// A copy that was unzipped: the page it is got from by hand.
    Page,
}

/// The banner shown over the page when there is an update to act on.
#[derive(Clone, PartialEq, Debug)]
pub struct Banner {
    pub version: String,
    /// The first line of the release's notes, if any.
    pub summary: String,
    pub act: Act,
}

/// The version whose banner was put away with "Later", for this run only: a newer
/// version, or the next start, shows it again.
static LATER: Mutex<String> = Mutex::new(String::new());

/// "Later" on the banner for `version`: it stays away for the rest of this run.
pub fn later(version: &str) {
    *LATER.lock().unwrap_or_else(|e| e.into_inner()) = version.to_owned();
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

/// The banner to show now, if any.
pub fn banner() -> Option<Banner> {
    let put_away = LATER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    banner_for(&state(), &put_away, installed())
}

/// `banner` for a given state: only for a version newer than this one (not the way
/// back to a stable one, nor one waiting on a hold, which were asked for), and not the
/// one put away with "Later".
fn banner_for(state: &State, put_away: &str, installed: bool) -> Option<Banner> {
    let (m, act) = match state {
        State::Ready(m) => (m, Act::Restart),
        State::Available(m) if installed => (m, Act::Download),
        State::Available(m) => (m, Act::Page),
        _ => return None,
    };
    if !newer(&m.version, CURRENT) || m.version == put_away {
        return None;
    }
    let summary = m.notes.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_owned();
    Some(Banner { version: m.version.clone(), summary, act })
}

/// The page a version is fetched from by hand: the one its manifest gives, or this
/// build's own (see `page_for`).
pub fn page_of(m: &Manifest) -> String {
    page_for(m, hosted())
}

/// `page_of` for a build whose releases are at noobify's downloads (`hosted`) or on
/// GitHub. A manifest without a page gives noobify's site, or GitHub's releases; and
/// GitHub's page of the latest release gives that version's own.
fn page_for(m: &Manifest, hosted: bool) -> String {
    let page = if m.page.starts_with("https://") {
        m.page.clone()
    } else if hosted {
        SITE.to_owned()
    } else {
        "https://github.com/Xylloz/noobify-releases/releases/latest".to_owned()
    };
    match page.strip_suffix("/latest") {
        Some(base) => format!("{base}/tag/v{}", m.version),
        None => page,
    }
}

/// Called when the window has closed. If that was for an update, runs the setup
/// program: silently, closing whatever still uses noobify's files, and with the word
/// that makes it start noobify again the way this one was started.
pub fn finish() {
    // (Setup is Windows' own: nothing is ever run in noobify's place elsewhere.)
    if cfg!(not(windows)) || !APPLY.load(Ordering::SeqCst) {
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
    /// The setup program's SHA-256 as the list of releases gives it (GitHub's, when it
    /// says; `releases.json` always does).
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
    *TO_SAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(crate::said::short(&why, host()));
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

/// Where GitHub lists the releases of a build that looks at `source` on a GitHub
/// repository's releases.
fn github_api(source: &str) -> Option<String> {
    let repo = source.strip_prefix("https://github.com/")?.strip_suffix(GITHUB_LATEST)?;
    let (owner, name) = repo.split_once('/')?;
    let fine = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (fine(owner) && fine(name)).then(|| format!("https://api.github.com/repos/{owner}/{name}/releases?per_page=40"))
}

/// Where the past releases of a build that looks at `source` are listed: GitHub's own
/// list for a GitHub repository's releases, `releases.json` beside any other manifest.
fn releases_list(source: &str) -> Option<String> {
    github_api(source).or_else(|| flat_base(source).map(|base| format!("{base}/releases.json")))
}

/// What a list of releases at `url` is asked for as: GitHub's API by its own name for
/// what it answers with, anything else as plain JSON.
fn accept(url: &str) -> &'static str {
    if url.starts_with("https://api.github.com/") { "application/vnd.github+json" } else { "application/json" }
}

/// Whether this copy can go back to an older version: an installed one, of a build
/// whose releases are listed somewhere (`releases_list`), from `FLOOR` on.
pub fn can_go_back() -> bool {
    fixture().is_some() || (past_floor() && installed() && source().and_then(releases_list).is_some())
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
            if r.draft || !offered(&version, r.prerelease, current, experimental) {
                return None;
            }
            let early = self::experimental(&version);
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

/// Whether a listed release is one `current` can go back to: a version (nothing else
/// gets into an address or a file's name), marked as what it is (a release marked
/// other than its version says is not one of these), experimental only when those
/// are wanted, older than `current`, and never from before `FLOOR`.
fn offered(version: &str, prerelease: bool, current: &str, experimental: bool) -> bool {
    let early = self::experimental(version);
    order(version).is_some() && prerelease == early && (!early || experimental) && newer(current, version) && !newer(FLOOR, version)
}

/// One release in `releases.json` (see `hosted_versions`).
#[derive(Deserialize)]
struct Hosted {
    version: String,
    url: String,
    sha256: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

/// The versions in noobify's own list of releases (`json`, the `releases.json` beside
/// the manifest in `base`) that `current` can go back to, newest first, by the same
/// rules as `past_versions`.
///
/// What release.sh puts under `base` (https://downloads.noobify.xyz):
///
///   latest.json                         the newest stable version's manifest
///   latest-experimental.json            the newest experimental version's
///   releases.json                       every version published, as below
///   v<version>/Noobify-<version>-setup.exe
///   v<version>/Noobify-<version>.zip
///   v<version>/manifest.json            that version's own manifest, never replaced
///
/// and `releases.json` is:
///
///   { "releases": [
///       { "version": "0.5.1",
///         "url": "<base>/v0.5.1/Noobify-0.5.1-setup.exe",
///         "sha256": "<64 hex digits, the setup program's>",
///         "prerelease": false,
///         "published_at": "2026-11-28T12:00:00Z",
///         "notes": "the one line that sums it up" } ] }
///
/// `version`, `url` and `sha256` are needed; `prerelease` is true for an experimental
/// version (0.5.1-beta.1) and may be left out for a stable one; `published_at` and
/// `notes` may be left out. Anything else in an entry is passed over. An entry that
/// doesn't read, whose `url` isn't exactly where that version's setup program is kept
/// under `base`, or whose `sha256` isn't one, is left out, and the rest still read.
/// The order in the file doesn't matter.
///
/// Going back then fetches `v<version>/manifest.json` and takes the setup program
/// only if the two agree on its address and SHA-256 (see `back_to`), and the download
/// is checked against that SHA-256 as an update's is.
pub fn hosted_versions(json: &str, base: &str, current: &str, experimental: bool) -> Result<Vec<Past>, String> {
    #[derive(Deserialize)]
    struct List {
        releases: Vec<serde_json::Value>,
    }
    let list: List = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let mut past: Vec<Past> = list
        .releases
        .into_iter()
        .filter_map(|entry| {
            let r: Hosted = serde_json::from_value(entry).ok()?;
            if !offered(&r.version, r.prerelease, current, experimental) {
                return None;
            }
            let version = r.version;
            let folder = format!("{base}/v{version}");
            let setup = format!("{folder}/Noobify-{version}-setup.exe");
            if r.url != setup || !trusted(&setup) || r.sha256.len() != 64 || !r.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let summary = r.notes.unwrap_or_default().lines().next().unwrap_or_default().trim().to_owned();
            Some(Past { date: r.published_at.unwrap_or_default().chars().take(10).collect(), summary, setup, manifest: format!("{folder}/manifest.json"), digest: r.sha256, version })
        })
        .collect();
    past.sort_by(|a, b| order(&b.version).cmp(&order(&a.version)));
    past.dedup_by(|a, b| a.version == b.version);
    Ok(past)
}

/// The versions there are to go back to in a list of releases as fetched: noobify's
/// own list for a build that looks there, GitHub's otherwise (and from `--releases`).
fn past(json: &str) -> Result<Vec<Past>, String> {
    match source().and_then(flat_base).filter(|_| fixture().is_none()) {
        Some(base) => hosted_versions(json, base, CURRENT, experimental_on()),
        None => past_versions(json, CURRENT, experimental_on()),
    }
}

/// The list of releases as last fetched: kept beside the downloaded updates (not
/// among them, which are cleared out), with its ETag, so asking again whether it
/// changed costs nothing of the hourly allowance GitHub gives each address. `url` is
/// where it was fetched from: a copy that now looks elsewhere (GitHub before, noobify's
/// own downloads since) doesn't read the other's list as its own.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Listed {
    fetched: u64,
    etag: String,
    body: String,
    url: String,
}

/// What was kept of the list at `url`, or nothing if what is kept is another's.
fn kept_for(kept: Listed, url: &str) -> Listed {
    if kept.url == url { kept } else { Listed::default() }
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
        let found = releases_json().and_then(|json| past(&json));
        set_older(match found {
            Ok(past) => Older::Found(past),
            Err(e) => Older::Failed(crate::said::with_details(&format!("Couldn't get the list of older versions from {}. Try again in a while.", host()), e)),
        });
    });
}

fn releases_json() -> Result<String, String> {
    if let Some(file) = fixture() {
        return std::fs::read_to_string(file).map_err(|e| e.to_string());
    }
    let url = source().and_then(releases_list).ok_or("this copy's releases aren't listed anywhere")?;
    let mut kept = kept_for(std::fs::read(listed_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(), &url);
    if !kept.body.is_empty() && crate::now_secs().saturating_sub(kept.fetched) < LISTED_FOR {
        return Ok(kept.body);
    }
    let mut ask = agent(&url, Duration::from_secs(15)).get(&url).header("Accept", accept(&url)).header("User-Agent", USER_AGENT);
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
            kept = Listed { fetched: crate::now_secs(), etag, body, url: url.clone() };
        }
        // What was fetched before still lists what there is to go back to.
        Ok(_) | Err(_) if !kept.body.is_empty() => return Ok(kept.body),
        Ok(answer) => return Err(format!("{} answered {}", host(), answer.status())),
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
        let found = releases_json().and_then(|json| past(&json));
        match found {
            Ok(past) => {
                let one = past.iter().find(|p| p.version == version).cloned();
                set_older(Older::Found(past));
                match one {
                    Some(one) => back_to(&one),
                    None => failed_back(&version, format!("noobify {version} is no longer offered to go back to.")),
                }
            }
            Err(e) => failed_back(&version, crate::said::with_details(&format!("Couldn't get the list of older versions from {}. Try again in a while.", host()), e)),
        }
    });
}

fn back_to(past: &Past) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    *BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let manifest = match fetch(&past.manifest) {
        Ok(m) => m,
        Err(e) => return failed_back(&past.version, crate::said::with_details(&format!("Couldn't get noobify {} from {}. Check your internet connection and click Try again.", past.version, host()), e)),
    };
    // The release's own manifest names this version's setup program, and the file
    // the list of releases holds is the one it names.
    if manifest.version != past.version || manifest.url != past.setup || (!past.digest.is_empty() && !past.digest.eq_ignore_ascii_case(&manifest.sha256)) {
        return failed_back(&past.version, format!("The details of noobify {} didn't add up, so it wasn't downloaded. {} keeps working as it is.", past.version, CURRENT));
    }
    if !manifest.signed && smart_app_control_on() {
        return failed_back(&past.version, format!("Windows' Smart App Control won't run noobify {}: it isn't signed. {} keeps working as it is.", past.version, CURRENT));
    }
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(past.version.clone());
    download(manifest.0);
    // A download that didn't come through leaves nothing chosen, and says so.
    if let State::Failed(why) = state() {
        *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        failed_back(&past.version, format!("noobify {} didn't download. {}", past.version, crate::said::short(&why, host())));
        match config::load().update_seen {
            Some(seen) if verified(seen.clone()).is_ok() => consider(seen),
            _ => set(State::Current),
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
    use super::{Manifest, pinned, signed_bytes, verified, verified_by};

    /// The key the tests sign with, made from a number anyone can write down: it is in no
    /// noobify that is built (see `verified`), and nothing real is signed with it.
    fn test_pair() -> ring::signature::Ed25519KeyPair {
        ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub(super) fn test_key() -> String {
        use ring::signature::KeyPair;
        format!("# the tests' own\n{}\n", hex(test_pair().public_key().as_ref()))
    }

    fn signed(m: Manifest) -> Manifest {
        let signature = hex(test_pair().sign(&signed_bytes(&m)).as_ref());
        Manifest { signature, ..m }
    }

    fn release(version: &str) -> Manifest {
        Manifest { version: version.into(), url: format!("https://downloads.noobify.xyz/v{version}/Noobify-{version}-setup.exe"), sha256: "0123456789abcdef".repeat(4), notes: "Faster \u{201c}search\u{201d}.\nMore.".into(), page: "https://noobify.xyz/".into(), ..Default::default() }
    }

    /// A manifest is taken only as it was signed: not without a signature, with another's,
    /// or with any word of it changed since; and none is by a copy with no key.
    #[test]
    fn only_a_signed_manifest_is_taken() {
        let good = signed(release("99.0.0"));
        assert_eq!(verified(good.clone()).unwrap().version, "99.0.0");
        assert!(verified(release("99.0.0")).unwrap_err().contains("isn't signed"));
        let other = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        let forged = Manifest { signature: hex(other.sign(&signed_bytes(&good)).as_ref()), ..good.clone() };
        assert!(verified(forged).unwrap_err().contains("isn't signed by noobify"));
        for changed in [
            Manifest { version: "99.0.1".into(), url: good.url.replace("99.0.0", "99.0.1"), ..good.clone() },
            Manifest { url: good.url.replace("downloads.noobify.xyz", "evil.example"), ..good.clone() },
            Manifest { sha256: "f".repeat(64), ..good.clone() },
            Manifest { notes: "Other words".into(), ..good.clone() },
            Manifest { page: "https://evil.example/".into(), ..good.clone() },
            Manifest { signed: true, ..good.clone() },
            // (A line moved from one field to the next.)
            Manifest { notes: String::new(), page: format!("{}{}", good.notes, good.page), ..good.clone() },
        ] {
            assert!(verified(changed.clone()).is_err(), "{changed:?}");
        }
        for none in ["", "# no key yet\n", "abcd\n"] {
            assert!(verified_by(good.clone(), none).unwrap_err().contains("without the key"));
        }
        // What this very build has: no key at all, or whole ones.
        let built = super::KEYS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty());
        assert!(built.clone().all(|l| l.len() == 64 && super::from_hex(l).is_some()), "assets/update-key.pub");
        assert!(!built.into_iter().any(|l| test_key().contains(l)), "the tests' key is anyone's");
    }

    /// Signed or not, a setup program is only ever fetched from where noobify's are.
    #[test]
    fn a_setup_program_is_fetched_from_noobifys_own_addresses_alone() {
        const HUB: &str = "https://github.com/Xylloz/noobify-releases/releases/download";
        for good in ["https://downloads.noobify.xyz/v9.1.0/Noobify-9.1.0-setup.exe".to_owned(), format!("{HUB}/v9.1.0/Noobify-9.1.0-setup.exe"), format!("{HUB}/v9.1.0/Noobify-9.1.0-update.exe")] {
            assert!(pinned(&good, "9.1.0"), "{good}");
            assert!(verified(signed(Manifest { url: good, ..release("9.1.0") })).is_ok());
        }
        for bad in [
            "https://evil.example/v9.1.0/Noobify-9.1.0-setup.exe",
            "https://downloads.noobify.xyz.evil.example/v9.1.0/Noobify-9.1.0-setup.exe",
            "https://downloads.noobify.xyz@evil.example/v9.1.0/Noobify-9.1.0-setup.exe",
            "http://downloads.noobify.xyz/v9.1.0/Noobify-9.1.0-setup.exe",
            "https://downloads.noobify.xyz/v9.0.0/Noobify-9.0.0-setup.exe",
            "https://downloads.noobify.xyz/v9.1.0/../x/Noobify-9.1.0-setup.exe",
            "https://downloads.noobify.xyz/v9.1.0/Noobify-9.1.0-setup.exe?x=1",
            "https://github.com/someone/noobify-releases/releases/download/v9.1.0/Noobify-9.1.0-setup.exe",
            "http://127.0.0.1:8000/v9.1.0/Noobify-9.1.0-setup.exe",
        ] {
            assert!(!pinned(bad, "9.1.0"), "{bad}");
            assert!(verified(signed(Manifest { url: bad.into(), ..release("9.1.0") })).unwrap_err().contains("isn't at noobify's downloads"), "{bad}");
        }
    }

    /// What scripts/sign-manifest.mjs signs is what is checked here: the fixture is its
    /// own work, with the tests' key (scripts/test-sign-manifest.mjs makes it again).
    #[test]
    fn the_signing_script_and_this_agree() {
        let made: Manifest = serde_json::from_str(include_str!("fixtures/update-manifest-signed.json")).unwrap();
        assert!(made.signed && !made.notes.is_ascii(), "it tries what could differ");
        assert_eq!(verified(made.clone()).map(|v| v.0.version), Ok(made.version));
    }

    /// What noobify says it is: "noobify/" and this version, then where to find it.
    #[test]
    fn user_agent_is_noobify_and_this_version() {
        assert_eq!(super::USER_AGENT, format!("noobify/{} ( https://noobify.xyz )", super::CURRENT));
        let version = super::USER_AGENT.strip_prefix("noobify/").and_then(|v| v.split(' ').next()).unwrap();
        assert!(super::order(version).is_some(), "{version}");
        assert!(!version.contains('+') && !version.contains(' '));
    }

    /// A manifest is asked for as noobify and its version, not as ureq.
    #[test]
    fn manifests_are_asked_for_with_noobifys_user_agent() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut asked = Vec::new();
            let mut buf = [0u8; 4096];
            while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                asked.extend_from_slice(&buf[..n]);
            }
            let body = br#"{"version":"0.0.1","url":"","sha256":""}"#;
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = stream.write_all(body);
            tx.send(String::from_utf8_lossy(&asked).into_owned()).unwrap();
        });
        let _ = super::fetch(&format!("http://127.0.0.1:{port}/latest.json"));
        let asked = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let agent = asked.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("user-agent")).map(|(_, v)| v.trim().to_owned()));
        assert_eq!(agent.as_deref(), Some(super::USER_AGENT), "{asked}");
    }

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

    /// Serializes tests that read or temporarily flip `EXPERIMENTAL` (via `going_back` or
    /// `State::words`) so parallel test threads never observe a transient toggle.
    static EXPERIMENTAL_LOCK: Mutex<()> = Mutex::new(());

    /// A copy that can't update itself is told how it is replaced on its own system:
    /// only Windows' was "unzipped, not installed".
    #[test]
    fn a_copy_replaced_by_hand_is_told_how_on_its_own_system() {
        let _guard = EXPERIMENTAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use crate::os::Os;
        assert_eq!(by_hand(Os::Windows), "This copy was unzipped, not installed, so it is replaced by hand.");
        for (os, means) in [(Os::Mac, "Noobify.app"), (Os::Linux, "unpack")] {
            let said = by_hand(os);
            assert!(said.contains(means) && said.contains("by hand") && said.contains("library and settings are kept"), "{said}");
            assert!(!said.contains("unzipped") && !said.contains("installed") && !said.contains("setup") && !said.contains(".exe"), "{said}");
        }
        // The Settings page's sentence ends in this system's, for a copy that isn't set up.
        let m = Manifest { version: "9.9.9".into(), ..Default::default() };
        if !installed() {
            assert_eq!(State::Available(m).words(), format!("noobify 9.9.9 is out. {}", by_hand(crate::os::HERE)));
        }
        // Not older than this goes back: the floor is where it was.
        assert_eq!(FLOOR, "0.5.0");
    }

    #[test]
    fn a_blocked_update_points_at_its_own_release() {
        let m = Manifest { version: "0.3.3".into(), page: "https://github.com/Xylloz/noobify-releases/releases/latest".into(), ..Default::default() };
        assert_eq!(page_for(&m, false), "https://github.com/Xylloz/noobify-releases/releases/tag/v0.3.3");
        assert_eq!(page_for(&Manifest { version: "1.0".into(), ..Default::default() }, false), "https://github.com/Xylloz/noobify-releases/releases/tag/v1.0");
        // A manifest that names GitHub is taken at its word wherever the build looks.
        assert_eq!(page_for(&m, true), "https://github.com/Xylloz/noobify-releases/releases/tag/v0.3.3");
    }

    #[test]
    fn a_build_at_noobifys_downloads_never_falls_back_to_github() {
        // What release.sh writes: noobify's site, opened as it is.
        let m = Manifest { version: "0.5.1".into(), page: "https://noobify.xyz/".into(), ..Default::default() };
        assert_eq!(page_for(&m, true), "https://noobify.xyz/");
        // No page, or one that isn't https: noobify's site, not GitHub's releases.
        assert_eq!(page_for(&Manifest { version: "0.5.1".into(), ..Default::default() }, true), "https://noobify.xyz/");
        assert_eq!(page_for(&Manifest { version: "0.5.1".into(), page: "http://example.com/latest".into(), ..Default::default() }, true), "https://noobify.xyz/");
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
        let _guard = EXPERIMENTAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(newer("0.5.0-beta.1", "0.4.5"));
        assert!(newer("0.5.0-beta.2", "0.5.0-beta.1"));
        assert!(newer("0.5.0-beta.10", "0.5.0-beta.9"));
        assert!(newer("0.5.0", "0.5.0-beta.9"));
        assert!(newer("0.5.0.1", "0.5.0"));
        assert!(!newer("0.4.5", "0.5.0-beta.1"));
        assert!(experimental("0.5.0-beta.1") && !experimental("0.5.0") && !experimental("0.4.3.1"));
        assert_eq!(installer("0.5.0-beta.3").unwrap().file_name().unwrap(), "noobify-0.5.0-beta.3-setup.exe");
        assert_eq!(label("0.5.0-beta.3"), "0.5.0-beta.3 (experimental)");
        // The way back is never past FLOOR, on either channel.
        assert!(!going_back("0.4.5"));
    }

    #[test]
    fn going_back_never_passes_floor() {
        let _guard = EXPERIMENTAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cell = EXPERIMENTAL.get_or_init(|| AtomicBool::new(config::load().update_experimental));
        let was = cell.swap(false, Ordering::Relaxed);
        struct Restore<'a>(&'a AtomicBool, bool);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.store(self.1, Ordering::Relaxed);
            }
        }
        let _restore = Restore(cell, was);

        assert_eq!(FLOOR, "0.5.0");
        if experimental(CURRENT) {
            assert!(going_back(FLOOR), "experimental copy with experimental updates off may go back to FLOOR");
            assert!(going_back("0.5.1"), "experimental copy with experimental updates off may go back to a stable version above FLOOR");
            assert!(!going_back("0.4.9"), "experimental copy must never go back below FLOOR");
            assert!(!going_back("0.4.5"), "experimental copy must never go back below FLOOR");
            assert!(!going_back("0.5.0-beta.12"), "going_back only targets stable versions");
            cell.store(true, Ordering::Relaxed);
            assert!(!going_back(FLOOR), "experimental copy with experimental updates on does not go back");
            assert!(!going_back("0.4.9"));
        } else {
            assert!(!going_back(FLOOR), "stable copy never goes back");
            assert!(!going_back("0.4.9"), "stable copy never goes back below FLOOR");
            assert!(!going_back("0.4.5"), "stable copy never goes back below FLOOR");
        }

        // On stable channels `experimental(CURRENT)` short-circuits `going_back`, so also
        // pin the `FLOOR` clause in `going_back`'s body so removing it fails on every channel.
        let src = include_str!("update.rs").replace("\r\n", "\n");
        let prod = &src[..src.find("\n#[cfg(test)]").expect("test module marker")];
        let fn_start = prod.find("pub fn going_back(").expect("going_back definition");
        let body = &prod[fn_start..prod[fn_start..].find("\n}").expect("end of going_back") + fn_start];
        assert!(body.contains("!newer(FLOOR, version)"), "going_back must enforce FLOOR: {body}");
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

    /// Where package.sh and release.sh point a release build unless told otherwise.
    const DOWNLOADS: &str = "https://downloads.noobify.xyz/latest.json";

    #[test]
    fn release_builds_look_at_noobifys_own_downloads() {
        // The scripts that build a release build this address in, and no other.
        for script in [include_str!("../package.sh"), include_str!("../release.sh")] {
            assert!(script.contains(r#"NOOBIFY_DOWNLOAD_BASE="${NOOBIFY_DOWNLOAD_BASE:-https://downloads.noobify.xyz}""#));
            assert!(script.contains(r#"NOOBIFY_UPDATE_URL="${NOOBIFY_UPDATE_URL-${NOOBIFY_DOWNLOAD_BASE%/}/latest.json}""#));
        }
        assert!(trusted(DOWNLOADS));
        assert_eq!(flat_base(DOWNLOADS), Some("https://downloads.noobify.xyz"));
        assert_eq!(releases_list(DOWNLOADS).as_deref(), Some("https://downloads.noobify.xyz/releases.json"));
        // Not GitHub's API: there is no repository in it.
        assert_eq!(github_api(DOWNLOADS), None);
    }

    /// The scripts run on a Mac too, whose sed (BSD's) takes less than GNU's: a `}`
    /// closing a group there needs a `;` (or a new line) before it, where GNU's lets
    /// `{n;p;q}` by. (`release.sh --check` stopped on that.)
    #[test]
    fn the_scripts_ask_nothing_of_sed_that_only_gnus_gives() {
        // Each sed program in `script` (the first thing in single quotes after `sed`).
        fn programs(script: &str) -> Vec<&str> {
            script.lines().filter(|l| !l.trim_start().starts_with('#')).flat_map(|l| l.split("sed ").skip(1)).filter_map(|after| after.split('\'').nth(1)).collect()
        }
        fn gnu_only(program: &str) -> bool {
            program.match_indices('}').any(|(at, _)| !program[..at].trim_end_matches(' ').ends_with([';', '\n']) && !program[..at].ends_with('\\'))
        }
        // (What stopped it, told from what a Mac takes.)
        assert_eq!(programs(r#": "${N:=$(sed -n '/^<!-- summary -->$/{n;p;q}' "$notes")}""#), ["/^<!-- summary -->$/{n;p;q}"]);
        assert!(gnu_only("/^<!-- summary -->$/{n;p;q}"));
        assert!(!gnu_only("/^<!-- summary -->$/{n;p;q;}") && !gnu_only(r#"s/^version = "\(.*\)"/\1/p"#));
        let scripts = [
            ("release.sh", include_str!("../release.sh")),
            ("package.sh", include_str!("../package.sh")),
            ("check.sh", include_str!("../check.sh")),
            ("scripts/package-macos.sh", include_str!("../scripts/package-macos.sh")),
            ("scripts/package-linux.sh", include_str!("../scripts/package-linux.sh")),
            ("scripts/unix-tools.sh", include_str!("../scripts/unix-tools.sh")),
            ("scripts/test-package-tools.sh", include_str!("../scripts/test-package-tools.sh")),
        ];
        for (name, script) in scripts {
            for program in programs(script) {
                assert!(!gnu_only(program), "{name}: sed '{program}' is not taken by a Mac's sed");
            }
        }
    }

    /// The line of a release's notes an update offer shows, read as release.sh reads
    /// it (its own command, run here on notes made up): the one under the summary's
    /// mark, by whichever awk this computer has (a Mac's included).
    #[cfg(unix)]
    #[test]
    fn release_sh_reads_the_summary_line_of_the_notes() {
        let script = include_str!("../release.sh");
        let line = script.lines().find(|l| l.starts_with(r#": "${NOOBIFY_NOTES:=$("#)).expect("release.sh sets NOOBIFY_NOTES");
        let read = line.strip_prefix(r#": "${NOOBIFY_NOTES:=$("#).and_then(|l| l.strip_suffix(r#")}""#)).expect("as a command in $( )");
        let dir = crate::store::test_run().join("release-summary");
        std::fs::create_dir_all(&dir).unwrap();
        let summary = |notes: &str| {
            let file = dir.join("notes.md");
            std::fs::write(&file, notes).unwrap();
            let mut sh = std::process::Command::new("sh");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                sh.creation_flags(0x0800_0000);
            }
            let out = sh.arg("-c").arg(read).env("notes", &file).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(summary("## What's new in 1.0\n<!-- summary -->\nFaster, and a fix.\n\n- More\n<!-- summary -->\nNot this.\n"), "Faster, and a fix.\n");
        assert_eq!(summary("## What's new in 1.0\n<!-- summary -->\n"), "");
        assert_eq!(summary("## What's new in 1.0\nNo mark.\n"), "");
    }

    /// The build on GitHub (made on every tag pushed, and put on the GitHub mirror)
    /// builds the same address in as a release made by hand: its cargo step reads it
    /// straight from the workflow, not through release.sh. It still publishes only to
    /// the mirror, where copies up to 0.5.0-beta.15 look.
    #[test]
    fn the_github_build_looks_at_noobifys_own_downloads_too() {
        let workflow = include_str!("../.github/workflows/release.yml");
        let urls: Vec<&str> = workflow.lines().filter_map(|l| l.trim().strip_prefix("NOOBIFY_UPDATE_URL:")).map(str::trim).collect();
        assert_eq!(urls, [DOWNLOADS]);
        assert!(workflow.contains("./release.sh --packaged --publish --github-only"));
    }

    #[test]
    fn the_experimental_manifest_is_beside_the_stable_one() {
        assert_eq!(experimental_beside(DOWNLOADS).as_deref(), Some("https://downloads.noobify.xyz/latest-experimental.json"));
        // Any folder, and a test's server on this PC.
        assert_eq!(experimental_beside("https://example.com/a/b/latest.json").as_deref(), Some("https://example.com/a/b/latest-experimental.json"));
        assert_eq!(experimental_beside("http://127.0.0.1:8787/latest.json").as_deref(), Some("http://127.0.0.1:8787/latest-experimental.json"));
        // Not an address that wouldn't be fetched, nor one that isn't `<base>/latest.json`.
        for no in ["http://example.com/latest.json", "https://example.com/manifest.json", "https://example.com/latest.json?x=1", "https://example.com/latest.json#x", "https:///latest.json", "latest.json", "/latest.json", "https://example.com/xlatest.json", ""] {
            assert_eq!(experimental_beside(no), None, "{no}");
            assert_eq!(releases_list(no), None, "{no}");
        }
    }

    #[test]
    fn a_github_release_sites_addresses_are_as_they_were() {
        // What every build up to 0.5.0-beta.15 looks at.
        let github = "https://github.com/Xylloz/noobify-releases/releases/latest/download/latest.json";
        assert_eq!(experimental_beside(github).as_deref(), Some("https://github.com/Xylloz/noobify-releases/releases/download/experimental/latest-experimental.json"));
        assert_eq!(releases_list(github).as_deref(), Some("https://api.github.com/repos/Xylloz/noobify-releases/releases?per_page=40"));
        assert_eq!(flat_base(github), None);
        // A repository's name that could reach elsewhere in GitHub's API lists nothing.
        assert_eq!(releases_list("https://github.com/a/b/c/releases/latest/download/latest.json"), None);
        assert_eq!(releases_list("https://github.com/a/b?x/releases/latest/download/latest.json"), None);
    }

    const BASE: &str = "https://downloads.noobify.xyz";
    const SUM: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn entry(version: &str, pre: bool) -> String {
        format!(r#"{{"version": "{version}", "url": "{BASE}/v{version}/Noobify-{version}-setup.exe", "sha256": "{SUM}", "prerelease": {pre}, "published_at": "2026-11-28T12:00:00Z", "notes": "What {version} brings."}}"#)
    }

    fn list(entries: &[String]) -> String {
        format!(r#"{{"releases": [{}]}}"#, entries.join(", "))
    }

    fn versions(past: &[Past]) -> Vec<&str> {
        past.iter().map(|p| p.version.as_str()).collect()
    }

    #[test]
    fn the_versions_to_go_back_to_come_from_releases_json() {
        // Whatever order the file is in: newest first, a hotfix after its version, an
        // experimental one before it, one listed twice once.
        let json = list(&[entry("0.5.1", false), entry("0.6.0-beta.2", true), entry("0.5.0", false), entry("0.5.2.1", false), entry("0.5.2", false), entry("0.5.1", false), entry("0.6.0", false), entry("0.4.6", false), entry("0.5.0-beta.15", true)]);
        // Only older than the one running; nothing from before the floor, betas of it included.
        assert_eq!(versions(&hosted_versions(&json, BASE, "0.6.0", true).unwrap()), ["0.6.0-beta.2", "0.5.2.1", "0.5.2", "0.5.1", "0.5.0"]);
        // Experimental ones only with experimental updates on.
        assert_eq!(versions(&hosted_versions(&json, BASE, "0.6.0", false).unwrap()), ["0.5.2.1", "0.5.2", "0.5.1", "0.5.0"]);
        assert_eq!(versions(&hosted_versions(&json, BASE, "0.5.2", true).unwrap()), ["0.5.1", "0.5.0"]);
        assert!(hosted_versions(&json, BASE, FLOOR, true).unwrap().is_empty());
        let one = &hosted_versions(&json, BASE, "0.5.1", false).unwrap()[0];
        assert_eq!(one, &Past { version: "0.5.0".into(), date: "2026-11-28".into(), summary: "What 0.5.0 brings.".into(), setup: format!("{BASE}/v0.5.0/Noobify-0.5.0-setup.exe"), manifest: format!("{BASE}/v0.5.0/manifest.json"), digest: SUM.into() });
        // Only what is needed, and things this version doesn't know of.
        let bare = format!(r#"{{"releases": [{{"version": "0.5.1", "url": "{BASE}/v0.5.1/Noobify-0.5.1-setup.exe", "sha256": "{SUM}", "channel": "stable", "size": 5}}], "updated": "x"}}"#);
        let one = &hosted_versions(&bare, BASE, "0.5.2", false).unwrap()[0];
        assert_eq!((one.version.as_str(), one.date.as_str(), one.summary.as_str()), ("0.5.1", "", ""));
        let nulls = bare.replace(r#""channel": "stable""#, r#""published_at": null, "notes": null"#);
        assert_eq!(hosted_versions(&nulls, BASE, "0.5.2", false).unwrap().len(), 1);
    }

    #[test]
    fn a_listed_release_that_doesnt_add_up_is_not_offered() {
        let only = |entry: String| hosted_versions(&list(&[entry]), BASE, "0.5.2", true).unwrap();
        assert_eq!(only(entry("0.5.1", false)).len(), 1);
        // Marked other than its version says.
        assert!(only(entry("0.5.1", true)).is_empty());
        assert!(only(entry("0.5.2-beta.1", false)).is_empty());
        // A setup program anywhere but where that version's is kept: another site,
        // another version's folder, something after its name, plain http, a version
        // that isn't one.
        assert!(only(entry("0.5.1", false).replace(BASE, "https://evil.example")).is_empty());
        assert!(only(entry("0.5.1", false).replace("/v0.5.1/", "/v0.5.0/")).is_empty());
        assert!(only(entry("0.5.1", false).replace("-setup.exe", "-setup.exe?x")).is_empty());
        assert!(hosted_versions(&list(&[entry("0.5.1", false).replace("https://", "http://")]), "http://downloads.noobify.xyz", "0.5.2", true).unwrap().is_empty());
        assert!(only(entry("0.5.1/../x", false)).is_empty());
        assert!(only(entry("0.5.1", false).replace("\"version\": \"0.5.1\"", "\"version\": \"v0.5.1\"")).is_empty());
        // No SHA-256, or one that isn't.
        assert!(only(entry("0.5.1", false).replace(SUM, "")).is_empty());
        assert!(only(entry("0.5.1", false).replace(SUM, &SUM.replace('0', "g"))).is_empty());
        assert!(only(entry("0.5.1", false).replace(SUM, &SUM[1..])).is_empty());
        // One that doesn't read is left out, and the rest still read.
        let mixed = list(&[r#"{"version": "0.5.1"}"#.to_owned(), "7".to_owned(), "null".to_owned(), r#"{"version": 5, "url": [], "sha256": {}}"#.to_owned(), entry("0.5.0", false)]);
        assert_eq!(versions(&hosted_versions(&mixed, BASE, "0.5.2", true).unwrap()), ["0.5.0"]);
    }

    #[test]
    fn a_releases_json_that_isnt_one_is_an_error_not_a_crash() {
        // Missing (a 404's page), cut short, GitHub's kind of list, or nothing in it.
        for bad in ["", "not json", "<html>404</html>", r#"{"releases": [{"version""#, "[]", "null", "{}", r#"{"releases": {}}"#, r#"{"releases": "x"}"#] {
            assert!(hosted_versions(bad, BASE, "0.5.2", true).is_err(), "{bad}");
        }
        assert!(hosted_versions(RELEASES, BASE, "0.5.2", true).is_err());
        assert!(hosted_versions(r#"{"releases": []}"#, BASE, "0.5.2", true).unwrap().is_empty());
        // And noobify's own list isn't read as GitHub's.
        assert!(past_versions(&list(&[entry("0.5.1", false)]), "0.5.2", true).is_err());
    }

    #[test]
    fn a_list_kept_from_elsewhere_is_not_read_as_this_builds() {
        let github = "https://api.github.com/repos/Xylloz/noobify-releases/releases?per_page=40";
        let kept = || Listed { fetched: 5, etag: "x".into(), body: "[]".into(), url: github.into() };
        assert_eq!(kept_for(kept(), github).body, "[]");
        // A copy that looked at GitHub and now looks at noobify's downloads asks afresh,
        // without the other's ETag.
        let other = kept_for(kept(), "https://downloads.noobify.xyz/releases.json");
        assert!(other.body.is_empty() && other.etag.is_empty() && other.fetched == 0);
        // So does one whose kept list is from before where it came from was written down.
        let old: Listed = serde_json::from_str(r#"{"fetched": 5, "etag": "x", "body": "[]"}"#).unwrap();
        assert!(kept_for(old, github).body.is_empty());
    }

    #[test]
    fn only_github_is_asked_for_githubs_kind_of_json() {
        let github = "https://github.com/Xylloz/noobify-releases/releases/latest/download/latest.json";
        assert_eq!(accept(&releases_list(github).unwrap()), "application/vnd.github+json");
        assert_eq!(accept(&releases_list(DOWNLOADS).unwrap()), "application/json");
        assert_eq!(accept("https://api.github.com.example.com/releases.json"), "application/json");
    }

    #[test]
    fn every_start_looks_once_however_recently_the_last_one_did() {
        let now = 1_000_000;
        // A fresh start, the last look five minutes ago: looks.
        assert!(look_due(false, now, now - 300));
        // Never looked: looks.
        assert!(look_due(false, now, 0));
        // The same run's next tick, five minutes after: doesn't look again.
        assert!(!look_due(true, now, now - 300));
        assert!(!look_due(true, now, now - (DAY - 1)));
        // Left open for a day: looks again.
        assert!(look_due(true, now, now - DAY));
    }

    #[test]
    fn a_start_offline_asks_again_soon_and_looks_once_back() {
        assert!(pause(false, false) < Duration::from_secs(60));
        assert!(pause(false, true) < HOUR);
        assert_eq!(pause(true, true), HOUR);
        assert_eq!(pause(true, false), HOUR);
        // Online ten minutes later, nothing looked yet, last look long ago or just now: due.
        assert!(look_due(false, 10_000, 9_900));
    }

    fn manifest(version: &str, notes: &str) -> Manifest {
        Manifest { version: version.to_owned(), notes: notes.to_owned(), ..Default::default() }
    }

    #[test]
    fn the_banner_offers_a_newer_version_ready_or_available() {
        let ready = banner_for(&State::Ready(manifest("99.0.0", "Faster search.\nMore.")), "", true).unwrap();
        assert_eq!((ready.version.as_str(), ready.summary.as_str(), &ready.act), ("99.0.0", "Faster search.", &Act::Restart));
        assert_eq!(banner_for(&State::Available(manifest("99.0.0", "")), "", true).unwrap().act, Act::Download);
        let portable = banner_for(&State::Available(manifest("99.0.0", "")), "", false).unwrap();
        assert_eq!((portable.act, portable.summary.as_str()), (Act::Page, ""));
    }

    #[test]
    fn the_banner_is_for_nothing_else() {
        let m = || manifest("99.0.0", "x");
        for state in [State::Off, State::Unchecked, State::Checking, State::Current, State::Downloading(m(), 5), State::Blocked(m()), State::NotInstalled(m()), State::Held(m()), State::Failed("x".into())] {
            assert_eq!(banner_for(&state, "", true), None, "{state:?}");
        }
        // The version running, or an older one (the way back), is no update.
        assert_eq!(banner_for(&State::Ready(manifest(CURRENT, "x")), "", true), None);
        assert_eq!(banner_for(&State::Ready(manifest("0.0.1", "x")), "", true), None);
    }

    #[test]
    fn later_puts_a_banner_away_for_that_version_only() {
        let ready = |v: &str| State::Ready(manifest(v, "x"));
        assert!(banner_for(&ready("99.0.0"), "", true).is_some());
        assert_eq!(banner_for(&ready("99.0.0"), "99.0.0", true), None);
        // A newer version shows it again.
        assert_eq!(banner_for(&ready("99.0.1"), "99.0.0", true).unwrap().version, "99.0.1");
        // (It is only in memory, so the next run starts with none put away.)
    }

    #[test]
    fn the_floor_is_where_it_was() {
        assert_eq!(FLOOR, "0.5.0");
        // Nothing from before it is offered by either list, however it is marked.
        assert!(!offered("0.4.9", false, "0.6.0", true) && !offered("0.5.0-beta.15", true, "0.6.0", true));
        assert!(offered("0.5.0", false, "0.6.0", false) && offered("0.5.1-beta.1", true, "0.6.0", true));
        // Nor the version running, a newer one, or something that isn't a version.
        assert!(!offered("0.6.0", false, "0.6.0", true) && !offered("0.6.1", false, "0.6.0", true) && !offered("latest", false, "0.6.0", true));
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

    #[test]
    fn no_stats_opt_out_checks_env_and_marker_file() {
        let dir = std::env::temp_dir().join(format!("noobify-no-stats-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("no-stats-missing");
        let present = dir.join("no-stats");
        std::fs::write(&present, b"").unwrap();

        // Off by default and for non-truthy values without a marker file.
        for off in [None, Some(""), Some("0"), Some("false"), Some("FALSE"), Some("no"), Some("2"), Some("  ")] {
            assert!(!no_stats_from(off, None), "{off:?}");
            assert!(!no_stats_from(off, Some(&missing)), "{off:?}");
        }
        // Enabled by env var "1" or "true" (case-insensitive, trimmed).
        for on in ["1", " 1 ", "true", "TRUE", "True", "  tRuE\t"] {
            assert!(no_stats_from(Some(on), None), "{on:?}");
            assert!(no_stats_from(Some(on), Some(&missing)), "{on:?}");
        }
        // Enabled by marker file even when env var is absent or falsey.
        assert!(no_stats_from(None, Some(&present)));
        assert!(no_stats_from(Some("0"), Some(&present)));
        assert!(no_stats_from(Some("false"), Some(&present)));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fetch_with_attaches_no_stats_header_only_when_enabled() {
        use std::io::{Read, Write};
        let capture = |no_stats: bool| {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = server.local_addr().unwrap().port();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                let mut asked = Vec::new();
                let mut buf = [0u8; 4096];
                while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    asked.extend_from_slice(&buf[..n]);
                }
                let body = br#"{"version":"0.0.1","url":"","sha256":""}"#;
                let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = stream.write_all(body);
                tx.send(String::from_utf8_lossy(&asked).into_owned()).unwrap();
            });
            let _ = super::fetch_with(&format!("http://127.0.0.1:{port}/latest.json"), no_stats);
            rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap()
        };
        let header = |asked: &str, name: &str| asked.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_owned()));

        let on = capture(true);
        assert_eq!(header(&on, "user-agent").as_deref(), Some(super::USER_AGENT), "{on}");
        assert_eq!(header(&on, "x-noobify-no-stats").as_deref(), Some("1"), "{on}");

        let off = capture(false);
        assert_eq!(header(&off, "user-agent").as_deref(), Some(super::USER_AGENT), "{off}");
        assert_eq!(header(&off, "x-noobify-no-stats"), None, "{off}");
    }

    /// Every kept file is checked against what `FLOOR` wrote (`fixtures/golden-<FLOOR>`):
    /// moving the floor means adding that version's files too.
    #[test]
    fn the_oldest_kept_version_has_its_files_to_read() {
        let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("fixtures").join(format!("golden-{}", super::FLOOR));
        for name in ["config.json", "library.json", "parties.json", "party-now.json", "transitions.json"] {
            assert!(golden.join(name).is_file(), "{} is missing", golden.join(name).display());
        }
    }
}
