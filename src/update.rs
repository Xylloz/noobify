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
//! starts noobify again (see `[Run]` in installer.iss). Closing noobify instead installs
//! it too, and opens nothing (see `setup_args`). A portable copy, unzipped somewhere of
//! the user's choosing, only says that a newer version is out.
//!
//! Release builds look at noobify's own downloads, `https://downloads.noobify.xyz/latest.json`
//! (package.sh builds that in; release.sh puts the files there, laid out as written at
//! `hosted_versions`). Builds up to 0.5.0-beta.15 looked at a GitHub repository's
//! releases, and a build told to still does: both kinds of address are understood.
//!
//! An installed copy can also be put on any version there is (Settings, Versions): the
//! releases are read from the list beside the manifest (`releases.json`, see
//! `hosted_versions`) or from GitHub's list of them (see `past_versions`), and the one
//! picked is fetched and checked the same way as an update, from the manifest uploaded
//! with it. It is kept as the listener's choice from then on (`Config::pinned_version`):
//! newer versions are offered, not fetched, until they choose one or the latest.
//!
//! What the listener asks for always wins: each thing asked for is a `Job`, which ends
//! the one before it wherever that is, and one that has ended changes nothing more.
//! What a version found means for this copy is decided in one place (`decide`).

use crate::config;
use eframe::egui;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

pub const CURRENT: &str = env!("NOOBIFY_VERSION");
// What noobify says it is when it asks for its manifests and list of releases (and
// sends feedback), as everywhere else: its name and this version, as people see it
// (0.3.6.1, not Cargo's 0.3.6+1), so noobify's own server can tell which versions are
// looking (see `http::USER_AGENT`; MusicBrainz wants the address after it).
use crate::http::USER_AGENT;
/// How long between looks for an update, in seconds. (One that finds nothing changed is
/// answered with no manifest at all: see `Kept`.)
const POLL: u64 = 20 * 60;
/// How often it is asked whether one is due: noobify can be asleep with the computer
/// when that comes, so it is known within this of waking.
const TICK: Duration = Duration::from_secs(30);
const DAY: u64 = 86_400;
/// A download nothing arrives of for this long is given up, and tried again later.
const STALL: Duration = Duration::from_secs(60);
/// The longest one may take in all, on a slow connection.
const DOWNLOAD_MOST: Duration = Duration::from_secs(6 * 3600);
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
    /// A newer version is out, and this copy is the one the listener chose: it waits for
    /// them to choose another (see `Config::pinned_version`).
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
            State::Current if settled(&choice(), running()) => format!("Staying on {}, the version you chose. Nothing newer is out.", label(running())),
            State::Current => "Up to date.".to_owned(),
            State::Available(m) if going_back(&m.version) && installed() => format!("Stable noobify {} is out, to go back to from this experimental version.", m.version),
            State::Available(m) if going_back(&m.version) => format!("Stable noobify {} is out, to go back to. {}", m.version, by_hand(crate::os::HERE)),
            State::Available(m) if installed() => format!("noobify {} is out.", label(&m.version)),
            State::Available(m) => format!("noobify {} is out. {}", label(&m.version), by_hand(crate::os::HERE)),
            State::Downloading(m, percent) => format!("Downloading noobify {}: {percent}%", label(&m.version)),
            State::Ready(m) if going_back(&m.version) => format!("Stable noobify {} is ready. Restart to switch now, or it switches when you close noobify. Your library and settings are kept.", m.version),
            State::Ready(m) if pending(&choice(), running()) => format!("noobify {} is ready. Restart to switch now, or it switches when you close noobify, and stays until you choose another. Your library and settings are kept.", label(&m.version)),
            State::Ready(m) => format!("noobify {} is ready. Restart to update now, or it installs when you close noobify.", label(&m.version)),
            State::Blocked(m) => format!("noobify {} is out, but Windows' Smart App Control won't run it. It only runs apps that are signed or that it already knows, and noobify isn't signed yet. Running the installer yourself gets blocked the same way. {} keeps working as it is, and updates come through once noobify is signed.", m.version, running()),
            State::NotInstalled(m) => format!("The update to noobify {} didn't finish installing, so this is still {}, which works as before. Click Try again, or install it yourself: {} Your settings and songs are kept.", m.version, running(), if hosted() { "download the installer from noobify.xyz and run it.".to_owned() } else { format!("download Noobify-{}-setup.exe from GitHub and run it.", m.version) }),
            State::Held(m) => format!("Staying on {}, the version you chose. noobify {} is available: Update installs it and follows the latest again.", label(running()), label(&m.version)),
            State::Failed(why) => format!("The update didn't come through. {}", crate::said::short(why, host())),
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::Off);

/// Which job is the newest asked for, and whether it is still at work.
struct Flight {
    turn: u64,
    busy: bool,
}

static FLIGHT: Mutex<Flight> = Mutex::new(Flight { turn: 0, busy: false });

/// One look, download or switch. Only the newest one asked for (`Job::asked`) may say
/// what the state is: an older one, wherever it is, finds itself over and stops. So
/// nothing fetched for what was wanted before is ever offered in place of what is
/// wanted now.
struct Job(u64);

impl Job {
    /// Something the listener asked for: whatever was under way is over.
    fn asked() -> Job {
        let mut f = FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
        (f.turn, f.busy) = (f.turn + 1, true);
        Job(f.turn)
    }

    /// Something noobify does by itself: only while nothing else is under way.
    fn idle() -> Option<Job> {
        let mut f = FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
        if f.busy {
            return None;
        }
        (f.turn, f.busy) = (f.turn + 1, true);
        Some(Job(f.turn))
    }

    /// Does `then` only while this is still the newest, which it stays meanwhile.
    fn still<T>(&self, then: impl FnOnce() -> T) -> Option<T> {
        let f = FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
        (f.turn == self.0).then(then)
    }

    fn over(&self) -> bool {
        self.still(|| ()).is_none()
    }

    fn set(&self, state: State) {
        self.still(|| set(state));
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut f = FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
        if f.turn == self.0 {
            f.busy = false;
        }
    }
}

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
struct Held {
    file: PathBuf,
    _open: std::fs::File,
    manifest: Manifest,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);
/// Whether experimental updates are on (`Config::update_experimental`), read once.
static EXPERIMENTAL: OnceLock<AtomicBool> = OnceLock::new();

/// The settings that say which version the listener chose, as last read or written: they
/// are asked of on every frame.
#[derive(Clone, Default, PartialEq, Debug)]
struct Choice {
    /// `Config::pinned_version`, `pinned_from` and `dismissed_version`.
    pinned: String,
    from: String,
    dismissed: String,
}

static CHOICE: Mutex<Option<Choice>> = Mutex::new(None);

fn choice_of(c: &config::Config) -> Choice {
    Choice { pinned: c.pinned_version.clone(), from: c.pinned_from.clone(), dismissed: c.dismissed_version.clone() }
}

fn choice() -> Choice {
    CHOICE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| choice_of(&config::load())).clone()
}

/// Changes the settings kept in `Choice`, which nothing else does.
fn choose(f: impl FnOnce(&mut config::Config)) {
    let mut kept = CHOICE.lock().unwrap_or_else(|e| e.into_inner());
    config::update(|c| {
        f(c);
        *kept = Some(choice_of(c));
    });
}

/// Whether `current` is the version chosen: it stays, and newer ones are only offered.
fn settled(c: &Choice, current: &str) -> bool {
    !c.pinned.is_empty() && c.pinned == current
}

/// Whether another version was chosen here and isn't the one running yet.
fn pending(c: &Choice, current: &str) -> bool {
    !c.pinned.is_empty() && c.pinned != current && c.from == current
}

/// Settles what was chosen before with the version now running: a choice of neither this
/// version nor one made on it is over (noobify was updated since, by hand say). One made
/// by a noobify that knew only of `update_hold` is taken over.
fn settle(c: &mut config::Config, current: &str) {
    if c.pinned_version.is_empty() && !c.update_hold.is_empty() {
        c.pinned_version = c.update_hold.clone();
    }
    // (One that is no version would never be older than what is out: see `banner_for`.)
    if order(&c.dismissed_version).is_none() {
        c.dismissed_version.clear();
    }
    let now = choice_of(c);
    if settled(&now, current) {
        c.pinned_from.clear();
        c.pinned_before.clear();
        c.update_hold = current.to_owned();
    } else {
        c.update_hold.clear();
        if !pending(&now, current) {
            follow(c);
        }
    }
}

/// Back to the latest version: nothing chosen, nothing dismissed.
fn follow(c: &mut config::Config) {
    c.pinned_version.clear();
    c.pinned_from.clear();
    c.pinned_before.clear();
    c.update_hold.clear();
    c.dismissed_version.clear();
}

/// The version chosen can't be had, or is no longer wanted: the choice before it stands,
/// if that is the version running, whatever became of the other's setup meanwhile.
fn unchoose(c: &mut config::Config, current: &str) {
    c.pinned_version = if c.pinned_before == current { current.to_owned() } else { String::new() };
    c.update_hold = c.pinned_version.clone();
    c.pinned_from.clear();
    c.pinned_before.clear();
}

/// What is known of the versions there are to go back to (see `look_for_older`).
static OLDER: Mutex<Older> = Mutex::new(Older::Unasked);

fn experimental_on() -> bool {
    EXPERIMENTAL.get_or_init(|| AtomicBool::new(config::load().update_experimental)).load(Ordering::Relaxed)
}

/// The "Experimental updates" switch: kept, and the version it now means is fetched at
/// once (an experimental one, or the stable one to go back to), whatever was under way
/// or ready before, and whether or not updates come automatically.
pub fn set_experimental(on: bool) {
    let job = Job::asked();
    choose(|c| {
        c.update_experimental = on;
        c.update_retry = Retry::default();
        // Asking for experimental versions, or to be off the one running, is asking for
        // another version than the one chosen before. (Turned off on a stable version
        // chosen before, that one stays.)
        if on || experimental(running()) || experimental(&c.pinned_version) {
            follow(c);
        }
    });
    EXPERIMENTAL.get_or_init(|| AtomicBool::new(on)).store(on, Ordering::Relaxed);
    // The versions there are to choose from include experimental ones only with this on.
    if !matches!(older_versions(), Older::Looking) {
        set_older(Older::Unasked);
    }
    begin(job, Why::Switch);
}

/// The "Update automatically" switch. On, it looks at once unless something is under way;
/// off, an update that came by itself is let go of (one asked for is not).
pub fn set_auto(on: bool) {
    config::update(|c| c.update_auto = on);
    if on {
        if let Some(job) = Job::idle() {
            begin(job, Why::Poll);
        }
        return;
    }
    if let State::Ready(m) | State::Downloading(m, _) = state()
        && !switching(&m.version, &choice(), running())
    {
        Job::asked().set(State::Available(m));
    }
}

/// Why a job was begun.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Why {
    /// By itself: said nothing of while it only looks.
    Poll,
    /// "Check for updates".
    Asked,
    /// Another version than before is wanted: what was on offer no longer is.
    Switch,
}

/// Off the window's thread. (A test's own way through is on its own.)
fn aside(f: impl FnOnce() + Send + 'static) {
    #[cfg(test)]
    f();
    #[cfg(not(test))]
    crate::pool::spawn(f);
}

fn begin(job: Job, why: Why) {
    if source().is_none() {
        return;
    }
    let before = state();
    if why != Why::Poll {
        job.set(State::Checking);
    }
    aside(move || work(&job, why, before));
}

/// Gets the version there should be: the one chosen, or the latest.
fn work(job: &Job, why: Why, before: State) {
    let chosen = choice();
    if pending(&chosen, running()) {
        if !matches!(&before, State::Ready(m) if m.version == chosen.pinned) {
            get_chosen(job, &chosen.pinned, why != Why::Poll);
        } else {
            job.set(before);
        }
        WATCH.lock().unwrap_or_else(|e| e.into_inner()).looked(crate::now_secs(), true);
    } else {
        look(job, why, before);
    }
}

/// The version running: `CURRENT`, or what a test says.
fn running() -> &'static str {
    #[cfg(test)]
    if let Some((_, version)) = tests::HERE.get() {
        return version;
    }
    CURRENT
}

/// Where this build looks for the manifest.
fn source() -> Option<&'static str> {
    #[cfg(test)]
    if let Some((source, _)) = tests::HERE.get() {
        return Some(source);
    }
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
    #[cfg(test)]
    if tests::HERE.get().is_some() {
        return true;
    }
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| pretending() || cfg!(windows) && std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists()))
}

/// `--pretend-update` (with `--offscreen` or `--bench`): this copy is taken as installed,
/// and the settings' `update_seen` as what a look found, for a look at what is shown.
/// Nothing is fetched or run.
fn pretending() -> bool {
    crate::offscreen() && crate::args::all().any(|a| a == "--pretend-update")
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
fn going_back(version: &str) -> bool {
    goes_back(version, running(), experimental_on())
}

fn goes_back(version: &str, current: &str, early: bool) -> bool {
    experimental(current) && !experimental(version) && order(version).is_some() && version != current && !early && !newer(FLOOR, version)
}

/// Whether `current` should move to `version`: a newer one of those wanted (experimental
/// ones only with those on), or the way back.
fn wanted(version: &str, current: &str, early: bool) -> bool {
    (newer(version, current) && (early || !experimental(version))) || goes_back(version, current, early)
}

/// Whether `version` is an older one than this.
fn older(version: &str) -> bool {
    newer(running(), version)
}

/// Whether moving to `version` is switching to another rather than updating: it was
/// chosen, it is older, or it is the first experimental one.
fn switching(version: &str, c: &Choice, current: &str) -> bool {
    (pending(c, current) && c.pinned == version) || newer(current, version) || (experimental(version) && !experimental(current))
}

/// Whether what is ready to install is a switch (see `switching`), for its words.
pub fn is_switch(version: &str) -> bool {
    switching(version, &choice(), running())
}

/// Whether another version was chosen and is on its way.
pub fn chosen_next() -> bool {
    pending(&choice(), running())
}

/// Whether the version running is one the listener chose, which stays (see `latest`).
pub fn pinned_here() -> bool {
    settled(&choice(), running())
}

/// What "Update automatically" says while a version chosen keeps it from doing so, on or not:
/// the same chosen version the row above speaks of. None while updates come as usual.
pub fn auto_paused() -> Option<String> {
    paused_words(&choice(), running())
}

fn paused_words(c: &Choice, current: &str) -> Option<String> {
    (settled(c, current) || pending(c, current)).then(|| format!("Paused while you stay on {}, the version you chose. You're told when a newer one is out, and it installs only if you choose it.", label(&c.pinned)))
}

/// Whether `version` is a later one than this.
pub fn ahead(version: &str) -> bool {
    newer(version, running())
}

/// A version that didn't download or install, and when it is tried again: after a
/// minute, then twice as long each time; after `MOST` times, once a day begins again.
/// Never for good: another version, "Check for updates" and the internet coming back
/// (for a download) all start afresh.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Debug)]
#[serde(default)]
pub struct Retry {
    version: String,
    fails: u32,
    /// Not before this (seconds since 1970).
    next: u64,
    /// Its setup program was run, not only fetched.
    setup: bool,
}

/// How long to wait after `fails` failures in a row, in seconds.
fn backoff(fails: u32) -> u64 {
    60 << fails.saturating_sub(1).min(10)
}

impl Retry {
    const MOST: u32 = 6;

    /// This, after `version` failed (or its setup was started, which has failed if this
    /// version is still running when noobify next opens).
    fn failed(&self, version: &str, now: u64, setup: bool) -> Retry {
        let fails = if self.version == version && self.fails < Self::MOST { self.fails + 1 } else { 1 };
        let wait = if fails >= Self::MOST { DAY } else { backoff(fails) };
        Retry { version: version.to_owned(), fails, next: now + wait, setup }
    }

    /// Whether `version` is still to be left alone. (A clock set back doesn't make that
    /// longer than it could ever be.)
    fn waits(&self, version: &str, now: u64) -> bool {
        self.version == version && now < self.next && self.next - now <= DAY
    }
}

/// When noobify last looked for an update, and whether that worked.
#[derive(Default)]
struct Watch {
    last: Option<u64>,
    fails: u32,
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { last: None, fails: 0 });

impl Watch {
    fn looked(&mut self, now: u64, answered: bool) {
        self.last = Some(now);
        self.fails = if answered { 0 } else { self.fails + 1 };
    }

    /// Whether to look now: the first time, `POLL` after the last, sooner after one that
    /// failed, and when something that failed is to be tried again (`retry`), but no
    /// sooner for that while looks fail too. A clock set back is no reason to wait for it.
    fn due(&self, now: u64, retry: Option<u64>) -> bool {
        let Some(last) = self.last else { return true };
        let wait = if self.fails > 0 { backoff(self.fails).min(POLL) } else { POLL };
        now < last || now - last >= wait || (self.fails == 0 && retry.is_some_and(|at| now >= at))
    }
}

/// Set (and told) to have the watch ask at once whether a look is due.
static POKED: Mutex<bool> = Mutex::new(false);
static POKE: Condvar = Condvar::new();

/// The window has the focus again (the computer woken or unlocked, say): looked for an
/// update now, if the last look is `POLL` ago.
pub fn focused() {
    *POKED.lock().unwrap_or_else(|e| e.into_inner()) = true;
    POKE.notify_one();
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
    crate::http::agent_with(ureq::Agent::config_builder().timeout_connect(Some(crate::http::CONNECT)).timeout_global(Some(patience)).https_only(!local(url)))
}

/// The file a version's setup program is saved as. None for a version that is not
/// numbers and dots (and an experimental one's "-beta.N"), which keeps a manifest from
/// naming a file anywhere else.
fn installer(version: &str) -> Option<PathBuf> {
    order(version)?;
    Some(folder().join(format!("noobify-{version}-setup.exe")))
}

/// Starts looking for updates: a few seconds after the window opens, then every `POLL`.
pub fn start(window: &egui::Context) {
    // (A test run looks only when told to, at a build pointed at this computer. One
    // given `--releases` shows what the settings say of the last look, fetching
    // nothing.)
    if pretending() {
        let _ = WINDOW.set(window.clone());
        choose(|c| settle(c, running()));
        let job = Job::asked();
        return match config::load().update_seen {
            Some(seen) if pending(&choice(), running()) => job.set(State::Ready(seen)),
            Some(seen) => consider(&job, seen, Why::Poll),
            None => job.set(State::Current),
        };
    }
    if crate::offscreen() && !(crate::args::all().any(|a| a == "--updates") && source().is_some_and(local)) {
        if fixture().is_some() {
            let _ = WINDOW.set(window.clone());
            match config::load().update_seen {
                Some(seen) => consider(&Job::asked(), seen, Why::Poll),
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
        if !pending(&choice(), running())
            && let Some(seen) = config::load().update_seen.and_then(|m| verified(m).ok())
            && let Some(job) = Job::idle()
        {
            consider(&job, seen.0, Why::Poll);
        }
        let mut was_up = true;
        loop {
            // (Offline, or working offline, not looked for: looked for once back.)
            let up = crate::net::up();
            if up && !was_up {
                back_online();
            }
            was_up = up;
            if up
                && WATCH.lock().unwrap_or_else(|e| e.into_inner()).due(crate::now_secs(), retry_at())
                && let Some(job) = Job::idle()
            {
                work(&job, Why::Poll, state());
            }
            let mut poked = POKED.lock().unwrap_or_else(|e| e.into_inner());
            if !*poked {
                poked = POKE.wait_timeout(poked, TICK).unwrap_or_else(|e| e.into_inner()).0;
            }
            *poked = false;
        }
    });
}

/// When what failed is to be tried again, while it is what the state is about.
fn retry_at() -> Option<u64> {
    matches!(state(), State::Failed(_) | State::NotInstalled(_)).then(|| config::load().update_retry).filter(|r| !r.version.is_empty()).map(|r| r.next)
}

/// The internet is back: what didn't come through for want of it is tried again at once.
fn back_online() {
    let retry = config::load().update_retry;
    let cut_short = !retry.version.is_empty() && !retry.setup;
    if cut_short {
        config::update(|c| c.update_retry = Retry::default());
    }
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if cut_short || watch.fails > 0 {
        *watch = Watch::default();
    }
}

/// Clears out setup programs that are no longer wanted: all but one for a version
/// this may still move to. After an update that leaves none.
fn tidy() {
    let current = running();
    choose(|c| {
        settle(c, running());
        let ahead = |v: &str| v == c.pinned_version && v != running() || wanted(v, running(), c.update_experimental);
        let (tried, blocked) = (ahead(&c.update_retry.version) && c.update_retry.setup, ahead(&c.update_blocked));
        // (A download that failed in an earlier run is tried again in this one.)
        if !tried {
            c.update_retry = Retry::default();
        }
        if !blocked {
            c.update_blocked.clear();
        }
    });
    let (chosen, tried) = (choice(), config::load().update_retry);
    let waiting = pending(&chosen, running());
    if waiting && tried.setup {
        let why = format!("Switching to noobify {} didn't finish installing, so this is still {current}, which works as before. Click Try again{}.", chosen.pinned, if hosted() { "" } else { ", or install it yourself from GitHub" });
        failed_back(&chosen.pinned, why, true);
    }
    let Ok(files) = std::fs::read_dir(folder()) else { return };
    for file in files.flatten().map(|f| f.path()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let version = name.strip_prefix("noobify-").and_then(|n| n.strip_suffix("-setup.exe"));
        let keep = version.is_some_and(|v| (waiting && v == chosen.pinned) || wanted(v, running(), experimental_on())) || file == setup_log();
        if !keep {
            let _ = std::fs::remove_file(&file);
        }
    }
}

/// The "Check for updates" button: looks now, and tries again what failed before.
pub fn check_now() {
    let job = Job::asked();
    config::update(|c| (c.update_retry, c.update_blocked) = (Retry::default(), String::new()));
    begin(job, Why::Asked);
}

/// Looks for an update. `before` is the state it was asked in.
fn look(job: &Job, why: Why, before: State) {
    let Some(url) = source() else { return };
    if before == State::Unchecked {
        job.set(State::Checking);
    }
    let found = newest(url, experimental_source().filter(|_| experimental_on()).as_deref());
    if job.over() {
        return;
    }
    let answered = matches!(found, Ok((_, None)));
    WATCH.lock().unwrap_or_else(|e| e.into_inner()).looked(crate::now_secs(), answered);
    const FAILED: &str = "Couldn't look for updates. noobify keeps working as it is: try again later.";
    match found {
        Ok((manifest, missed)) => {
            if config::load().update_seen.as_ref() != Some(&manifest.0) {
                config::update(|c| c.update_seen = Some(manifest.0.clone()));
                // (There is another version to choose too.)
                if matches!(older_versions(), Older::Found(_)) {
                    set_older(Older::Unasked);
                }
            }
            consider(job, manifest.0, why);
            // One of the two wasn't to be had, and the other has nothing: that isn't
            // "Up to date".
            if let Some(e) = missed
                && state() == State::Current
            {
                job.set(State::Failed(crate::said::with_details(FAILED, e)));
            }
        }
        // An update that was already found stays on offer, unless another was asked for.
        Err(_) if why != Why::Switch && matches!(before, State::Available(_) | State::Ready(_) | State::Held(_) | State::Blocked(_) | State::NotInstalled(_)) => job.set(before),
        Err(e) => job.set(State::Failed(crate::said::with_details(FAILED, e))),
    }
}

/// The newest version, of the stable one and (with an address for it) the experimental
/// one. One of the two missing is no reason to miss the other, and is told beside it.
fn newest(stable: &str, early: Option<&str>) -> Result<(VerifiedManifest, Option<String>), String> {
    let Some(early) = early else { return fetch(stable).map(|m| (m, None)) };
    match (fetch(stable), fetch(early)) {
        (Ok(stable), Ok(early)) => Ok((if newer(&early.version, &stable.version) { early } else { stable }, None)),
        (Ok(one), Err(e)) | (Err(e), Ok(one)) => {
            log::warn!("update: one of the two manifests couldn't be read: {e}");
            Ok((one, Some(e)))
        }
        (Err(e), Err(_)) => Err(e),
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

/// A manifest as last fetched and found signed, with where from and its ETag: asked for
/// again with that, one that hasn't changed isn't sent again.
struct Kept {
    url: String,
    etag: String,
    manifest: VerifiedManifest,
}

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// The manifest at `url`, once it is found signed (see `verified`).
fn fetch(url: &str) -> Result<VerifiedManifest, String> {
    fetch_with(url, no_stats_enabled())
}

fn fetch_with(url: &str, no_stats: bool) -> Result<VerifiedManifest, String> {
    answer(url, no_stats).and_then(|believed| believed)
}

/// What is at `url`: nothing that is a manifest, or one, and then whether it is believed.
fn answer(url: &str, no_stats: bool) -> Result<Result<VerifiedManifest, String>, String> {
    if !trusted(url) {
        return Err("the update address is not https".into());
    }
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.url == url).map(|k| (k.etag.clone(), k.manifest.clone()));
    let mut req = agent(url, Duration::from_secs(10)).get(url).header("User-Agent", USER_AGENT);
    if no_stats {
        req = req.header("X-Noobify-No-Stats", "1");
    }
    if let Some((etag, _)) = &kept {
        req = req.header("If-None-Match", etag);
    }
    // (ureq takes 304 for an error unless told otherwise.)
    let mut answer = req.config().http_status_as_error(false).build().call().map_err(|e| e.to_string())?;
    match (answer.status().as_u16(), kept) {
        (304, Some((_, manifest))) => return Ok(Ok(manifest)),
        (200..=299, _) => {}
        (status, _) => return Err(format!("http status: {status}")),
    }
    let etag = answer.headers().get("etag").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let manifest = match verified(answer.body_mut().with_config().limit(MANIFEST_MOST).read_json().map_err(|e| e.to_string())?) {
        Ok(manifest) => manifest,
        no => return Ok(no),
    };
    let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|k| k.url != url);
    if !etag.is_empty() {
        all.push(Kept { url: url.to_owned(), etag, manifest: manifest.clone() });
    }
    Ok(Ok(manifest))
}

/// This copy and its settings, as far as they decide what a version found means for it.
struct Here<'a> {
    current: &'a str,
    choice: Choice,
    /// `Config::update_experimental` and `update_auto`.
    early: bool,
    auto: bool,
    why: Why,
    installed: bool,
    smart_app_control: bool,
    blocked: String,
    retry: Retry,
    now: u64,
}

/// What a version found means for this copy.
#[derive(PartialEq, Debug)]
enum Step {
    /// Nothing: it is this one, or none to move to.
    Current,
    /// Offered beside the version chosen.
    Hold,
    Offer,
    Blocked,
    /// Its setup didn't install it, and it isn't time to try again.
    NotInstalled,
    /// Nor is it for one that didn't download: it stays as it was said.
    Wait,
    Get,
}

fn decide(m: &Manifest, h: &Here) -> Step {
    if !wanted(&m.version, h.current, h.early) {
        Step::Current
    } else if settled(&h.choice, h.current) {
        Step::Hold
    } else if !h.installed {
        Step::Offer
    } else if h.blocked == m.version || (!m.signed && h.smart_app_control) {
        // Its setup would be blocked: no use downloading it, or restarting for it.
        Step::Blocked
    } else if h.retry.waits(&m.version, h.now) {
        if h.retry.setup { Step::NotInstalled } else { Step::Wait }
    } else if h.auto || goes_back(&m.version, h.current, h.early) || (h.why == Why::Switch && switching(&m.version, &h.choice, h.current)) {
        Step::Get
    } else {
        Step::Offer
    }
}

/// Decides what a manifest means for this copy, and acts on it.
fn consider(job: &Job, m: Manifest, why: Why) {
    let cfg = config::load();
    let here = Here { current: running(), choice: choice(), early: experimental_on(), auto: cfg.update_auto, why, installed: installed(), smart_app_control: smart_app_control_on(), blocked: cfg.update_blocked, retry: cfg.update_retry, now: crate::now_secs() };
    act(job, decide(&m, &here), m);
}

fn act(job: &Job, step: Step, m: Manifest) {
    match step {
        Step::Current => job.set(State::Current),
        Step::Hold => job.set(State::Held(m)),
        Step::Offer => job.set(State::Available(m)),
        Step::Blocked => job.set(State::Blocked(m)),
        Step::NotInstalled => {
            log::warn!("update: {} did not install; setup's log is {}", m.version, setup_log().display());
            job.set(State::NotInstalled(m));
        }
        Step::Wait if matches!(state(), State::Failed(_)) => {}
        Step::Wait => job.set(State::Available(m)),
        // (Found again as it was: nothing to do.)
        Step::Get if state() == State::Ready(m.clone()) => {}
        Step::Get => {
            download(job, m);
        }
    }
}

/// The "Download" button, for when "Update automatically" is off.
pub fn download_now() {
    if let State::Available(m) = state() {
        get_now(m);
    }
}

/// The "Update" button beside a version that was chosen: the choice is over, this newer
/// one is fetched, and updates carry on as they would have.
pub fn resume() {
    if let State::Held(m) = state() {
        choose(follow);
        get_now(m);
    }
}

fn get_now(m: Manifest) {
    let job = Job::asked();
    if pretending() {
        return job.set(State::Ready(m));
    }
    job.set(State::Downloading(m.clone(), 0));
    aside(move || {
        download(&job, m);
    });
}

/// "Follow the latest": the version chosen before no longer stays, and updates carry on
/// from the newest there is.
pub fn latest() {
    let job = Job::asked();
    choose(follow);
    begin(job, Why::Asked);
}

/// Makes the setup program of `manifest` ready to run: downloaded and verified. Whether
/// it is.
fn download(job: &Job, manifest: Manifest) -> bool {
    if pretending() {
        job.set(State::Ready(manifest));
        return true;
    }
    // (macOS, Linux: there is no setup program to fetch or run; the version is only
    // told of. Nothing asks for this there, see `installed`.)
    if cfg!(all(not(windows), not(test))) {
        job.set(State::Available(manifest));
        return false;
    }
    let version = manifest.version.clone();
    let failed = |why: String| {
        job.still(|| {
            config::update(|c| c.update_retry = c.update_retry.failed(&version, crate::now_secs(), false));
            log::warn!("update: {version}: {why}");
            set(State::Failed(why));
        });
        false
    };
    // (However it came to be asked for, only what noobify signed is fetched or run.)
    let manifest = match verified(manifest) {
        Ok(m) => m,
        Err(e) => return failed(crate::said::with_details("The update couldn't be checked, so it wasn't downloaded. noobify keeps working as it is.", e)),
    };
    let Some(file) = installer(&manifest.version) else { return failed("The update's details couldn't be read. Try again later.".into()) };
    // Already here from an earlier run.
    let have = std::fs::File::open(&file).and_then(digest);
    if !have.is_ok_and(|have| have.eq_ignore_ascii_case(&manifest.sha256)) {
        job.set(State::Downloading(manifest.0.clone(), 0));
        if let Err(e) = pull(job, &manifest, &file, STALL) {
            return !job.over() && failed(e);
        }
    }
    job.set(State::Ready(manifest.0));
    // `--apply-update` installs it without waiting to be asked, for testing the
    // whole way through with nobody at the window.
    if !job.over() && crate::args::all().any(|a| a == "--apply-update") {
        restart();
    }
    !job.over()
}

/// What arrives of a download, from the thread that reads it.
enum Piece {
    Size(Option<u64>),
    Bytes(Vec<u8>),
    End,
}

/// Downloads the setup program to `file`. It only gets that name once every byte has
/// arrived and their SHA-256 is the manifest's; anything else is deleted. It stops as
/// soon as `job` is over, and when nothing arrives for `stall`.
fn pull(job: &Job, manifest: &VerifiedManifest, file: &Path, stall: Duration) -> Result<(), String> {
    // (Each its own: one that is over may still be letting go of its file.)
    let part = file.with_extension(format!("{}.part", job.0));
    let (tx, rx) = mpsc::sync_channel::<Result<Piece, String>>(8);
    let url = manifest.url.clone();
    // Read on a thread of its own, as a read that nothing answers can't be called off;
    // it ends once nobody takes what it reads.
    crate::pool::spawn(move || {
        let read = || -> Result<(), String> {
            let answer = agent(&url, DOWNLOAD_MOST).get(&url).header("User-Agent", USER_AGENT).call().map_err(|e| e.to_string())?;
            let _ = tx.send(Ok(Piece::Size(answer.body().content_length())));
            let mut body = answer.into_body().into_reader().take(LIMIT);
            loop {
                let mut chunk = vec![0u8; 1 << 16];
                let n = body.read(&mut chunk).map_err(|e| e.to_string())?;
                chunk.truncate(n);
                let end = n == 0;
                if tx.send(Ok(if end { Piece::End } else { Piece::Bytes(chunk) })).is_err() || end {
                    return Ok(());
                }
            }
        };
        if let Err(e) = read() {
            let _ = tx.send(Err(e));
        }
    });
    let done = (|| -> Result<String, String> {
        std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
        let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let (mut size, mut got, mut shown) = (None, 0u64, 0u8);
        let mut heard = Instant::now();
        loop {
            if job.over() {
                return Err("another version was asked for".into());
            }
            let piece = match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(piece) => piece?,
                Err(mpsc::RecvTimeoutError::Timeout) if heard.elapsed() < stall => continue,
                Err(_) => return Err("nothing more arrived".into()),
            };
            heard = Instant::now();
            match piece {
                Piece::Size(of) => size = of.filter(|&n| n > 0),
                Piece::Bytes(chunk) => {
                    hash.update(&chunk);
                    out.write_all(&chunk).map_err(|e| e.to_string())?;
                    got += chunk.len() as u64;
                    let percent = size.map_or(0, |size| (got * 100 / size).min(100) as u8);
                    if percent != shown {
                        shown = percent;
                        job.set(State::Downloading(manifest.0.clone(), percent));
                    }
                }
                Piece::End => break,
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

/// The setup program of `m`, verified one last time and held open: the file has sat on
/// disk since it was downloaded, so it is read again, through the handle that then keeps
/// it from being changed.
fn hold(m: &Manifest) -> Result<Held, String> {
    let m = verified(m.clone()).map_err(|_| "The update couldn't be checked, so it wasn't run. noobify keeps working as it is.")?;
    let file = installer(&m.version).ok_or("The update's details couldn't be read. Try again later.")?;
    let held = open_held(&file).and_then(|held| Ok((digest(held.try_clone()?)?, held)));
    match held {
        Ok((sum, open)) if sum.eq_ignore_ascii_case(&m.sha256) => Ok(Held { file, _open: open, manifest: m.0 }),
        held => {
            // (Let go of first: held open, Windows doesn't let it be deleted.)
            drop(held);
            let _ = std::fs::remove_file(&file);
            Err("The downloaded update was damaged, so it wasn't run. Click Try again to download it again.".into())
        }
    }
}

/// "Restart": installs the update that is ready, then closes the window. `finish` runs
/// setup once noobify has put its things away, and setup opens noobify again.
pub fn restart() {
    let State::Ready(manifest) = state() else { return };
    let job = Job::asked();
    aside(move || match hold(&manifest) {
        Ok(held) => {
            job.still(|| {
                *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(held);
                APPLY.store(true, Ordering::SeqCst);
                if let Some(window) = WINDOW.get() {
                    window.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            });
        }
        Err(why) => job.set(State::Failed(why)),
    });
}

/// What the update banner offers (see `banner`).
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// Downloaded and verified: restarting installs it.
    Restart,
    /// The same, for a version switched to rather than updated to (see `switching`).
    Switch,
    /// A newer one than the version chosen: fetched if asked for, or dismissed, until
    /// an even newer one is out.
    Newer,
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

/// The version whose banner was put away for this run only ("Install on close", "Not now"): a newer
/// version, or the next start, shows it again.
static LATER: Mutex<String> = Mutex::new(String::new());

/// The banner for `version` put away: it stays away for the rest of this run, and what is
/// ready still installs as noobify closes.
pub fn later(version: &str) {
    *LATER.lock().unwrap_or_else(|e| e.into_inner()) = version.to_owned();
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

/// "Dismiss" on the banner for a version newer than the one chosen: neither it nor one
/// before it is said again.
pub fn dismiss(version: &str) {
    choose(|c| c.dismissed_version = version.to_owned());
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

/// The banner to show now, if any.
pub fn banner() -> Option<Banner> {
    let state = state();
    if !matches!(state, State::Ready(_) | State::Available(_) | State::Held(_)) {
        return None;
    }
    let put_away = LATER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    banner_for(&state, &put_away, &choice(), installed(), running())
}

/// `banner` for a given state: for a version newer than `current` or one switched to, and
/// not one put away (`later`, `dismiss`).
fn banner_for(state: &State, put_away: &str, c: &Choice, installed: bool, current: &str) -> Option<Banner> {
    let (m, act) = match state {
        State::Ready(m) if m.version == current => return None,
        State::Ready(m) if switching(&m.version, c, current) => (m, Act::Switch),
        State::Ready(m) => (m, Act::Restart),
        State::Held(m) if order(&c.dismissed).is_none() || newer(&m.version, &c.dismissed) => (m, Act::Newer),
        State::Available(m) if !newer(&m.version, current) => return None,
        State::Available(m) => (m, if installed { Act::Download } else { Act::Page }),
        _ => return None,
    };
    if m.version == put_away || order(&m.version).is_none() {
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

/// What to do about an update as noobify ends.
#[derive(PartialEq, Debug)]
enum Leave {
    Nothing,
    /// "Restart" was clicked: installed, and noobify opened again.
    AndBack,
    /// Closed with one ready: installed, and nothing opened or said.
    Quietly,
}

/// `restarting` is whether "Restart" was clicked, `ending` whether the computer is being
/// shut down or signed out of: a setup begun then would be cut off halfway.
fn leave(restarting: bool, state: &State, ending: bool) -> Leave {
    match state {
        _ if restarting => Leave::AndBack,
        State::Ready(_) if !ending => Leave::Quietly,
        _ => Leave::Nothing,
    }
}

#[cfg(windows)]
fn shutting_down() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

#[cfg(not(windows))]
fn shutting_down() -> bool {
    false
}

/// What setup is run with: silently, closing whatever still uses noobify's files. Only
/// with `back` (what noobify was started with) does it open noobify afterwards, whether
/// it installed or not: every entry of installer.iss that could asks for /RELAUNCH, in
/// each version there is to go back to as well.
fn setup_args(back: Option<&[String]>, log: &Path) -> Vec<String> {
    let mut args = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/FORCECLOSEAPPLICATIONS"].map(str::to_owned).to_vec();
    if let Some(back) = back {
        args.push("/RELAUNCH".to_owned());
        args.push(format!("/RELAUNCHARGS={}", back.join(" ")));
    }
    args.push(format!("/LOG={}", log.display()));
    args
}

/// Called when the window has closed: runs the setup program of an update that is ready
/// (see `leave`).
pub fn finish() {
    // (Setup is Windows' own: nothing is ever run in noobify's place elsewhere. Nor by a
    // test run that was only closed.)
    if cfg!(not(windows)) {
        return;
    }
    let state = state();
    let how = leave(APPLY.load(Ordering::SeqCst), &state, crate::offscreen() || shutting_down());
    let held = match (&how, state) {
        (Leave::AndBack, _) => HELD.lock().unwrap_or_else(|e| e.into_inner()).take(),
        (Leave::Quietly, State::Ready(m)) => hold(&m).inspect_err(|e| log::warn!("update: not installed on closing: {e}")).ok(),
        _ => None,
    };
    let Some(Held { file, _open, manifest }) = held else { return };
    // Not while a new Spotify token is being got and saved (see `auth::EXCHANGING`):
    // setup closes noobify, and the saved sign-in would be lost with it.
    let _exchanging = crate::auth::EXCHANGING.lock().unwrap_or_else(|e| e.into_inner());
    // Arguments with spaces or quotes would not survive the trip through setup's
    // command line; noobify has none that matter.
    let args: Vec<String> = crate::args::all().skip(1).filter(|a| a != "--apply-update" && !a.contains([' ', '"'])).collect();
    let back = how == Leave::AndBack;
    // The version chosen stays once it runs, for one that knows only of `update_hold` too.
    // One from before that passes over the setting, and only offers what is newer: it
    // installs nothing unless asked.
    let chosen = choice();
    let hold = if pending(&chosen, running()) && chosen.pinned == manifest.version { manifest.version.clone() } else { String::new() };
    config::update(|c| (c.update_retry, c.update_hold) = (c.update_retry.failed(&manifest.version, crate::now_secs(), true), hold));
    // Outside noobify's job: setup closes noobify, and must not close with it.
    let started = crate::procs::outside(std::process::Command::new(&file).args(setup_args(back.then_some(&args), &setup_log())));
    let Err(e) = started else { return };
    log::warn!("update: setup for {} couldn't be started: {e}", manifest.version);
    // Windows' Smart App Control (or a work PC's app policy) runs only programs it
    // already trusts, and a new version's setup is new to it. That is no crash.
    // Running it by hand is blocked the same way, so the listener is told so plainly
    // rather than sent off to download it, and noobify comes back as it was.
    let blocked = matches!(e.raw_os_error(), Some(4551 | 1260));
    if blocked {
        config::update(|c| (c.update_blocked, c.update_retry, c.update_hold) = (manifest.version.clone(), Retry::default(), String::new()));
    }
    // (Closed for good, noobify says it the next time it is opened.)
    if !back {
        return;
    }
    if blocked {
        crate::message_box::alert(&format!(
            "Windows' Smart App Control blocked the update to noobify {}.\n\nIt only runs apps that are signed or that it already knows, and noobify isn't signed yet. Running the installer yourself would be blocked the same way, so there's no need to download it.\n\nnoobify {} keeps working as it is and starts again when you click OK. Updates come through once noobify is signed.",
            manifest.version, running()
        ));
        let _ = crate::procs::outside(std::process::Command::new(std::env::current_exe().unwrap_or_default()).args(&args));
        return;
    }
    crate::report_fatal(&format!("The update could not be started ({e}).\n\nnoobify is unchanged: start it again as usual."), true);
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
    !newer(FLOOR, running())
}

/// A past release there is to go back to.
#[derive(Clone, PartialEq, Debug, Default)]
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

/// Switching to a version that didn't happen: the version, and why, said on the
/// Versions row (with Try again) and once as a toast (see `said`).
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

/// `say`: as a toast too, not when noobify tried again by itself.
fn failed_back(version: &str, why: String, say: bool) {
    log::warn!("update: switching to {version}: {why}");
    if say {
        *TO_SAY.lock().unwrap_or_else(|e| e.into_inner()) = Some(crate::said::short(&why, host()));
    }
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

/// The versions in GitHub's list of releases (`json`) that `current` can be put on,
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

/// Whether a listed release is one `current` can be put on: a version (nothing else
/// gets into an address or a file's name), marked as what it is (a release marked
/// other than its version says is not one of these), experimental only when those
/// are wanted, another than `current`, and never from before `FLOOR`.
fn offered(version: &str, prerelease: bool, current: &str, experimental: bool) -> bool {
    let early = self::experimental(version);
    order(version).is_some() && prerelease == early && (!early || experimental) && order(version) != order(current) && !newer(FLOOR, version)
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
/// the manifest in `base`) that `current` can be put on, newest first, by the same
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
/// only if the two agree on its address and SHA-256 (see `manifest_at`), and the download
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
        Some(base) => hosted_versions(json, base, running(), experimental_on()),
        None => past_versions(json, running(), experimental_on()),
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

/// Not asked again for this long.
const LISTED_FOR: u64 = POLL;

/// The "Choose a version" button: finds the versions there are,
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
            Err(e) => Older::Failed(crate::said::with_details(&format!("Couldn't get the list of versions from {}. Try again in a while.", host()), e)),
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

/// An "Install" button in the list of versions: the version is the listener's choice from
/// now on, and its manifest is fetched from its release, then its setup program
/// downloaded and checked as an update's is. Restarting then installs it (see `finish`).
pub fn switch_to(version: &str) {
    if fixture().is_some() || !installed() || order(version).is_none() {
        return;
    }
    let job = Job::asked();
    choose(|c| {
        // (Another picked before the last came through: the one before them both.)
        if c.pinned_version == running() {
            c.pinned_before = running().to_owned();
        } else if c.pinned_before != running() {
            c.pinned_before.clear();
        }
        (c.pinned_version, c.pinned_from) = (version.to_owned(), running().to_owned());
        c.dismissed_version.clear();
        c.update_retry = Retry::default();
    });
    *BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    begin(job, Why::Switch);
}

/// Gets the version chosen ready: found in the list of versions, its manifest fetched and
/// checked, and its setup program downloaded. One that can't be had for want of an answer
/// stays chosen and is tried again (see `Retry`); one that is refused doesn't. `say` as in
/// `failed_back`.
fn get_chosen(job: &Job, version: &str, say: bool) {
    let retry = config::load().update_retry;
    let waits = retry.waits(version, crate::now_secs());
    if waits && !say {
        // (Its setup ran and it isn't running: said on the row already.)
        let words = if retry.setup { "setup didn't finish" } else { "it didn't download" };
        return match state() {
            State::Failed(_) => {}
            _ => job.set(State::Failed(format!("Switching to noobify {version}: {words}. It's tried again in a while."))),
        };
    }
    job.set(State::Checking);
    match manifest_of(version) {
        Ok(m) => {
            if download(job, m) {
                *BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()) = None;
            } else if let State::Failed(why) = state()
                && !job.over()
            {
                failed_back(version, format!("noobify {version} didn't download. {}", crate::said::short(&why, host())), say);
            }
        }
        Err(Lacks::Answer(why)) => {
            job.still(|| {
                config::update(|c| c.update_retry = c.update_retry.failed(version, crate::now_secs(), false));
                set(State::Failed(why.clone()));
                failed_back(version, why, say);
            });
        }
        Err(Lacks::Trust(why)) => {
            // (Not chosen any more only if it still was: another can't be picked meanwhile.)
            let refused = job.still(|| {
                choose(|c| unchoose(c, running()));
                failed_back(version, why, true);
            });
            if refused.is_none() {
                return;
            }
            look(job, Why::Poll, State::Unchecked);
        }
    }
}

/// Why a version chosen isn't to be had.
#[derive(Debug)]
enum Lacks {
    /// Nothing answered, or not with what was asked for: it may yet.
    Answer(String),
    /// What there is of it is refused.
    Trust(String),
}

/// The manifest of `version`, by the list of versions and its own release.
fn manifest_of(version: &str) -> Result<Manifest, Lacks> {
    let list = releases_json().and_then(|json| past(&json)).map_err(|e| Lacks::Answer(crate::said::with_details(&format!("Couldn't get the list of versions from {}. Try again in a while.", host()), e)))?;
    let one = list.iter().find(|p| p.version == version).ok_or_else(|| Lacks::Trust(format!("noobify {version} is no longer offered.")))?;
    manifest_at(one)
}

fn manifest_at(past: &Past) -> Result<Manifest, Lacks> {
    let current = running();
    let manifest = answer(&past.manifest, no_stats_enabled())
        .map_err(|e| Lacks::Answer(crate::said::with_details(&format!("Couldn't get noobify {} from {}. Check your internet connection and click Try again.", past.version, host()), e)))?
        .map_err(|e| Lacks::Trust(crate::said::with_details(&format!("noobify {} couldn't be checked as noobify's own, so it wasn't downloaded. {current} keeps working as it is.", past.version), e)))?;
    // The release's own manifest names this version's setup program, and the file
    // the list of releases holds is the one it names.
    if manifest.version != past.version || manifest.url != past.setup || (!past.digest.is_empty() && !past.digest.eq_ignore_ascii_case(&manifest.sha256)) {
        return Err(Lacks::Trust(format!("The details of noobify {} didn't add up, so it wasn't downloaded. {current} keeps working as it is.", past.version)));
    }
    if !manifest.signed && smart_app_control_on() {
        return Err(Lacks::Trust(format!("Windows' Smart App Control won't run noobify {}: it isn't signed. {current} keeps working as it is.", past.version)));
    }
    Ok(manifest.0)
}

/// What a version from before each of these doesn't show of what newer ones keep,
/// said before going back to it: from what the kept files gained since `FLOOR`.
const NEWER: [(&str, &str); 5] = [("0.5.0-beta.2", "the order of your pins"), ("0.5.0-beta.3", "the interface size"), ("0.5.0-beta.3", "the Clear theme"), ("0.5.0-beta.3", "how your lists are sorted"), ("0.5.0-beta.3", "when songs were added")];
/// The first version that keeps sign-ins sealed apart from the settings (see
/// `secrets`): one from before reads none of them.
const SEALED_SINCE: &str = "0.5.0-beta.3";

/// What to expect of `version` before it is installed, in two or three lines.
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
    format!("{} noobify {}. {}", if older(version) { "Going back to" } else { "Switching to" }, label(version), said.join(" "))
}

/// "Stay on this version", once another is ready or being fetched: the choice before it
/// stands, and what the last look for updates found is offered again.
pub fn stay() {
    let job = Job::asked();
    choose(|c| unchoose(c, running()));
    *BACK_FAILED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    begin(job, Why::Switch);
}

#[cfg(test)]
mod tests {
    use super::{Manifest, pinned, signed_bytes, verified, verified_by};

    thread_local! {
        /// Where this test's noobify looks for its manifest, and the version it runs as:
        /// an installed copy (see `update_tests.rs`).
        pub(super) static HERE: std::cell::Cell<Option<(&'static str, &'static str)>> = const { std::cell::Cell::new(None) };
    }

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

    pub(super) fn signed(m: Manifest) -> Manifest {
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
    pub(super) static EXPERIMENTAL_LOCK: Mutex<()> = Mutex::new(());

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

        // Whichever version this is built as.
        for (current, early, version, goes) in [("0.6.0-beta.5", false, "0.5.0", true), ("0.6.0-beta.5", false, "0.5.9", true), ("0.6.0-beta.5", false, "0.4.9", false), ("0.6.0-beta.5", false, "0.5.0-beta.12", false), ("0.6.0-beta.5", true, "0.5.9", false), ("0.5.9", false, "0.5.8", false)] {
            assert_eq!(goes_back(version, current, early), goes, "{current} to {version}");
        }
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
        // Every one but the one running; nothing from before the floor, betas of it included.
        assert_eq!(versions(&hosted_versions(&json, BASE, "0.6.0", true).unwrap()), ["0.6.0-beta.2", "0.5.2.1", "0.5.2", "0.5.1", "0.5.0"]);
        // Experimental ones only with experimental updates on.
        assert_eq!(versions(&hosted_versions(&json, BASE, "0.6.0", false).unwrap()), ["0.5.2.1", "0.5.2", "0.5.1", "0.5.0"]);
        assert_eq!(versions(&hosted_versions(&json, BASE, "0.5.2", true).unwrap()), ["0.6.0", "0.6.0-beta.2", "0.5.2.1", "0.5.1", "0.5.0"]);
        assert_eq!(versions(&hosted_versions(&json, BASE, FLOOR, false).unwrap()), ["0.6.0", "0.5.2.1", "0.5.2", "0.5.1"]);
        let one = &hosted_versions(&json, BASE, "0.5.1", false).unwrap()[3];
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
    fn the_floor_is_where_it_was() {
        assert_eq!(FLOOR, "0.5.0");
        // Nothing from before it is offered by either list, however it is marked.
        assert!(!offered("0.4.9", false, "0.6.0", true) && !offered("0.5.0-beta.15", true, "0.6.0", true));
        assert!(offered("0.5.0", false, "0.6.0", false) && offered("0.5.1-beta.1", true, "0.6.0", true));
        // Nor the version running, or something that isn't a version. A newer one is: a
        // stable one can be chosen over a newer experimental one.
        assert!(!offered("0.6.0", false, "0.6.0", true) && !offered("0.6", false, "0.6.0", true) && !offered("latest", false, "0.6.0", true));
        assert!(offered("0.6.1", false, "0.6.0", true) && offered("0.5.9", false, "0.5.8", true));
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

#[cfg(test)]
#[path = "update_tests.rs"]
mod flow_tests;
