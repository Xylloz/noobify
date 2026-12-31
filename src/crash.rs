//! What is known of a crash: written down here, scrubbed, and sent to noobify's
//! developer only when the listener says so.
//!
//! - `crash.log` in the settings folder has a line for each crash, the oldest let go of.
//! - `pending_crash.json` is the last crash that closed noobify, kept until it is sent or
//!   dismissed: offered at once in a box on Windows (`message_box::crash`), and by the
//!   banner at the next start everywhere (`views::crash`).
//! - `session-alive.json` is there while noobify runs. One left behind at a start means
//!   the last run ended with no word: a crash in a driver, or the system ending it.
//!
//! A report goes the way the feedback form's do (`feedback`), as a bug report, and says
//! which noobify, which system, when, which kind of page was open, where in the code, and
//! what went wrong with everything quoted, every path and every link taken out
//! (`scrub_crash`). It is kept as it would be sent, so what is shown is what goes.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::feedback;

/// The most `crash.log` holds, in bytes: past it, the older half goes.
const LOG_MAX: u64 = 64 << 10;
/// The longest account of what went wrong, and of what the listener was doing.
const WHAT_MAX: usize = 400;
pub const NOTE_MAX: usize = 200;
/// The longest report, in characters: with the longest note it fits any ask the server
/// takes (`feedback::BODY_MAX`).
const DETAILS_MAX: usize = 900;
/// How long after a crash Settings' form still offers its details.
const RECENT: u64 = 14 * 86_400;
/// How long the box's Send may take, all in all.
const PATIENCE: Duration = Duration::from_secs(6);

// ---- Scrubbing.

/// `text` as it may be written down or sent, on one line: no secret noobify knows of, no
/// home folder's name, webhook, token, email address or private network's address
/// (`feedback::scrub_strictly`), and then nothing quoted, no path and no link, any of
/// which may name a song, a search or a file. While what is secret can't be told (its lock
/// is held by whatever crashed), nothing of `text` is said.
pub fn scrub_crash(text: &str) -> String {
    scrubbed(text, crate::secrets::try_redacted)
}

fn scrubbed(text: &str, redacted: impl Fn(&str) -> Option<String>) -> String {
    let line = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ");
    let Some(line) = redacted(&line) else { return "[message withheld]".to_owned() };
    let line = bare(&feedback::scrub_strictly(&line));
    match crate::config::user_name() {
        Some(name) => without_name(&line, &name),
        None => line,
    }
}

/// What Rust's own messages put in backticks: code, not somebody's words.
const CODE: [&str; 8] = ["`Result::", "`Option::", "`Err`", "`Ok`", "`None`", "`Some`", "`left ", "`async "];
/// What starts a song's, a page's or a file's address where it has no `//`.
const SCHEMES: [&str; 8] = ["spotify:", "youtube:", "soundcloud:", "local:", "deezer:", "file:", "noobify:", "data:"];

/// `line` without what is quoted in it (to the last quote there is, as a title may hold
/// one), its links, and its paths (to its end, as a folder's name may hold a space).
fn bare(line: &str) -> String {
    const QUOTES: [char; 11] = ['"', '\'', '`', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{ab}', '\u{bb}', '\u{300c}', '\u{300d}'];
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        if let Some(code) = CODE.iter().find(|w| rest.starts_with(**w)) {
            // (Past its own end: "`Err`" has both backticks in it.)
            let end = if code.ends_with('`') { code.len() } else { rest[1..].find('`').map_or(rest.len(), |at| at + 2) };
            out.push_str(&rest[..end]);
            (rest, before) = (&rest[end..], '`');
            continue;
        }
        // (An apostrophe within a word opens nothing.)
        if QUOTES.contains(&c) && !(matches!(c, '\'' | '\u{2019}') && before.is_alphanumeric()) {
            let after = &rest[c.len_utf8()..];
            out.push_str("\"[removed]\"");
            rest = after.rfind(QUOTES).map_or("", |at| &after[at + after[at..].chars().next().map_or(1, char::len_utf8)..]);
            before = '"';
            continue;
        }
        if !before.is_alphanumeric() {
            if let Some(kept) = path(rest) {
                out.push_str(&rest[..kept]);
                if kept < rest.len() {
                    if kept > 0 && !out.ends_with(['/', '\\']) {
                        out.push(if out.ends_with("\\[user]") { '\\' } else { '/' });
                    }
                    out.push_str("[path]");
                }
                return out;
            }
            let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
            let low = word.to_ascii_lowercase();
            // (`youtube::x` is a module of noobify's.)
            if low.contains("://") || SCHEMES.iter().any(|s| low.strip_prefix(s).is_some_and(|after| !after.is_empty() && !after.starts_with(':'))) {
                out.push_str("[link]");
                (rest, before) = (&rest[word.len()..], ']');
                continue;
            }
        }
        out.push(c);
        (rest, before) = (&rest[c.len_utf8()..], c);
    }
    out
}

/// Whether `text` starts with a path from the top of a drive, a share or a disk: how much
/// of it is kept, which is a home folder already without its name.
fn path(text: &str) -> Option<usize> {
    let c: Vec<char> = text.chars().take(3).collect();
    let slash = |at: usize| matches!(c.get(at), Some('/' | '\\'));
    let drive = c.first().is_some_and(char::is_ascii_alphabetic) && c.get(1) == Some(&':') && slash(2);
    if !(drive || slash(0) && c.get(1).is_some_and(|c| !c.is_whitespace())) {
        return None;
    }
    const USER: &str = "[user]";
    let home = text.find(USER).filter(|&at| ["users", "home"].contains(&text[..at].trim_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase().as_str()));
    Some(home.map_or(0, |at| {
        let end = at + USER.len();
        end + text[end..].starts_with(['/', '\\']) as usize
    }))
}

/// `line` without the listener's sign-in name where it is a word of its own.
fn without_name(line: &str, name: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    if name.chars().count() < 3 {
        return line.to_owned();
    }
    let (low, name) = (line.to_ascii_lowercase(), name.to_ascii_lowercase());
    let (mut out, mut at) = (String::with_capacity(line.len()), 0);
    for (found, _) in low.match_indices(&name) {
        let end = found + name.len();
        if !line[..found].ends_with(word) && !line[end..].starts_with(word) {
            out.push_str(&line[at..found]);
            out.push_str("[user]");
            at = end;
        }
    }
    out.push_str(&line[at..]);
    out
}

/// Where in the code a crash was, from the file the compiler names: noobify's own files as
/// they are, a library's from its own folder on, and never the folder it was built in.
fn place(file: &str, line: u32, column: u32) -> String {
    let file = file.replace('\\', "/");
    let after = |mark: &str| file.find(mark).map(|at| &file[at + mark.len()..]);
    let named = if file.starts_with("src/") || file.starts_with("vendor/") {
        file.as_str()
    } else if let Some(of) = after("/registry/src/").and_then(|f| f.split_once('/')) {
        of.1
    } else if let Some(std) = after("/library/") {
        std
    } else {
        file.rsplit('/').next().unwrap_or_default()
    };
    format!("{named}:{line}:{column}")
}

// ---- What is written down.

/// The last crash that closed noobify, as it would be sent.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    pub at: u64,
    pub details: String,
    /// "Don't send" was said: asked about no more, though Settings' form can still take it.
    #[serde(default)]
    pub dismissed: bool,
}

/// What `session-alive.json` holds: enough to tell at the next start whether this run was
/// cut short, and on which kind of page.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Alive {
    version: String,
    since: u64,
    last_view: View,
    /// The system's own run and the sign-in it was in (hashed, 0 when not known): one that
    /// has ended since took noobify with it, which is no crash.
    #[serde(default)]
    session: u64,
}

/// The kinds of page there are, for a crash to say which was open: never which song,
/// search or list it was of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum View {
    Starting,
    Welcome,
    Home,
    Liked,
    Playlist,
    Album,
    Artist,
    Search,
    Radio,
    NowPlaying,
    YouTube,
    Shelf,
    Settings,
    Stats,
}

impl View {
    const ALL: [View; 14] = [View::Starting, View::Welcome, View::Home, View::Liked, View::Playlist, View::Album, View::Artist, View::Search, View::Radio, View::NowPlaying, View::YouTube, View::Shelf, View::Settings, View::Stats];

    fn now() -> View {
        View::ALL.get(VIEW.load(Ordering::Relaxed) as usize).copied().unwrap_or(View::Starting)
    }
}

static VIEW: AtomicU8 = AtomicU8::new(0);
/// This run's `session-alive.json` is there, and to be kept up.
static LIVE: AtomicBool = AtomicBool::new(false);
/// A crash is being told of: another meanwhile (one of the telling itself) is not.
static IN_PANIC: AtomicBool = AtomicBool::new(false);
/// Which noobify and which system, asked while nothing is wrong.
static SYSTEM: OnceLock<String> = OnceLock::new();
/// What this run found (or was told to pretend).
static FOUND: Mutex<Option<Pending>> = Mutex::new(None);

fn log_file() -> PathBuf {
    crate::config::dir().join("crash.log")
}

fn pending_file() -> PathBuf {
    crate::config::dir().join("pending_crash.json")
}

fn alive_file() -> PathBuf {
    crate::config::dir().join("session-alive.json")
}

/// Whether this is noobify as somebody uses it: a test run neither leaves nor finds
/// anything of a crash's.
fn real() -> bool {
    real_in(cfg!(test), crate::message_box::quiet(), crate::offscreen(), crate::args::all().any(|a| a == "--demo"))
}

fn real_in(is_test: bool, quiet: bool, offscreen: bool, demo: bool) -> bool {
    !(is_test || quiet || offscreen || demo)
}

fn when(secs: u64) -> String {
    let (y, m, d) = crate::stats::civil((secs / 86_400) as i64);
    format!("{y}-{m:02}-{d:02} {:02}:{:02} UTC", secs % 86_400 / 3600, secs % 3600 / 60)
}

/// A line for `crash.log`, scrubbed, on the disk before anything else is tried.
pub fn log(what: &str) {
    let line = format!("{}  noobify {}  {}\n", when(crate::now_secs()), crate::update::CURRENT, scrub_crash(what));
    let _ = std::fs::create_dir_all(crate::config::dir());
    let _ = add_line(&log_file(), &line);
}

fn add_line(log: &Path, line: &str) -> std::io::Result<()> {
    if std::fs::metadata(log).is_ok_and(|m| m.len() + line.len() as u64 > LOG_MAX) {
        trim_log(log, LOG_MAX / 2)?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
    file.write_all(line.as_bytes())?;
    file.sync_data()
}

/// Keeps the last `most` bytes of `log`, from a line's start, each line scrubbed as new
/// ones are (those of older versions were not). Written only when that changes it.
fn trim_log(log: &Path, most: u64) -> std::io::Result<()> {
    let mut file = std::fs::File::open(log)?;
    let long = file.metadata()?.len();
    let from = long.saturating_sub(most);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let whole = if from > 0 { text.split_once('\n').map_or("", |(_, rest)| rest) } else { &text };
    let kept: String = whole.lines().map(|l| format!("{}\n", scrub_crash(l))).collect();
    if from > 0 || kept.as_bytes() != bytes {
        crate::config::save(log, kept)?;
    }
    Ok(())
}

/// The report's lines: which noobify and system, when, on what, where and what.
fn details(system: &str, at: u64, view: View, place: &str, what: &str) -> String {
    let what = feedback::clamp(&scrub_crash(what), WHAT_MAX);
    tidy(&format!("{system}\nCrashed: {}, on {view:?}\n{place}\n{what}", when(at)))
}

/// Held to its length, and to plain letters: no name of anything needs more here.
fn tidy(details: &str) -> String {
    let plain: String = details.chars().map(|c| if c == '\n' || c == ' ' || c.is_ascii_graphic() { c } else if c == '\u{2026}' { '~' } else { '?' }).collect();
    plain.trim().chars().take(DETAILS_MAX).collect()
}

fn system() -> String {
    SYSTEM.get().cloned().unwrap_or_else(|| format!("noobify {}\n{}, {}", crate::update::CURRENT, std::env::consts::OS, std::env::consts::ARCH))
}

fn read<T: serde::de::DeserializeOwned>(file: &Path) -> Option<T> {
    let mut bytes = Vec::new();
    std::fs::File::open(file).ok()?.take(64 << 10).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write<T: serde::Serialize>(file: &Path, value: &T) -> bool {
    let _ = std::fs::create_dir_all(crate::config::dir());
    serde_json::to_string(value).is_ok_and(|json| crate::config::save(file, json).is_ok())
}

// ---- A run's start and end.

/// The system's own run and this sign-in, hashed; 0 where neither is told.
fn session() -> u64 {
    if !cfg!(target_os = "linux") {
        return 0;
    }
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
    let sign_in = std::env::var("XDG_SESSION_ID").unwrap_or_default();
    crate::hash::fnv1a64(format!("{}/{sign_in}", boot.trim()).bytes())
}

/// As noobify starts, the only one running: what the last run left is looked at, and this
/// one's own mark made. Nothing in a test run.
pub fn begin() {
    if !real() {
        return;
    }
    let facts = feedback::Facts::here(None);
    let _ = SYSTEM.set(format!("noobify {}\n{}", facts.version, facts.os));
    if log_file().exists() {
        let _ = trim_log(&log_file(), LOG_MAX);
    }
    let me = Alive { version: crate::update::CURRENT.to_owned(), since: crate::now_secs(), last_view: View::Starting, session: session() };
    let kept: Option<Pending> = read(&pending_file());
    let found = left_behind(kept.clone(), read(&alive_file()), &me, &system());
    if found != kept
        && let Some(found) = &found
    {
        write(&pending_file(), found);
    }
    *crate::lock(&FOUND) = found;
    LIVE.store(write(&alive_file(), &me), Ordering::SeqCst);
    ended_by_signal();
}

/// The crash there is to tell of: the one written down, else one made of a run's mark that
/// was never taken away. (Not a run of another version, which its installer may have
/// ended, nor one that the system took down with it.)
fn left_behind(kept: Option<Pending>, mark: Option<Alive>, me: &Alive, system: &str) -> Option<Pending> {
    // (Scrubbed again: it is a file, and what is in it goes out as it is.)
    let kept = kept.map(|p| Pending { details: tidy(&p.details.lines().map(scrub_crash).collect::<Vec<_>>().join("\n")), ..p }).filter(|p| !p.details.is_empty());
    if kept.as_ref().is_some_and(|p| !p.dismissed) {
        return kept;
    }
    match mark {
        Some(mark) if mark.version == me.version && mark.session == me.session => {
            let what = "Ended with no word: a crash outside noobify's own code, or something ended it.";
            Some(Pending { at: me.since, details: tidy(&format!("{system}\nFound: {}, last on {:?}\n{what}", when(me.since), mark.last_view)), dismissed: false })
        }
        _ => kept,
    }
}

/// `--pretend-crash` (a developer's switch): a made-up crash to look at, on no disk.
pub fn pretend_from_args() {
    if crate::args::all().any(|a| a == "--pretend-crash") {
        *crate::lock(&FOUND) = Some(made_up());
    }
}

fn made_up() -> Pending {
    let what = "range start index 6 out of range for slice of length 5";
    Pending { at: crate::now_secs(), details: details("noobify 0.5.8 (stable updates)\nWindows build 26200, x86_64", 1_798_329_600, View::Artist, "src/views.rs:17000:43", what), dismissed: false }
}

/// Which kind of page is open, for this run's mark. Written only as it changes.
pub fn on_view(view: View) {
    if VIEW.swap(view as u8, Ordering::Relaxed) == view as u8 || !LIVE.load(Ordering::SeqCst) {
        return;
    }
    if let Some(mark) = read::<Alive>(&alive_file()) {
        write(&alive_file(), &Alive { last_view: view, ..mark });
    }
}

/// This run ends as it should (the window closed, the system shutting down), or is told
/// of otherwise: its mark goes.
pub fn ended() {
    if LIVE.swap(false, Ordering::SeqCst) {
        let _ = std::fs::remove_file(alive_file());
    }
}

/// The run before was stuck and has just been closed by the listener's own choice.
pub fn closed_by_choice() {
    let _ = std::fs::remove_file(alive_file());
}

/// macOS, Linux: signing out, shutting down or `pkill` asks a program to end by a signal,
/// which ends it there and then: its mark goes first.
#[cfg(unix)]
fn ended_by_signal() {
    use std::os::unix::ffi::OsStrExt;
    static MARK: OnceLock<std::ffi::CString> = OnceLock::new();
    extern "C" fn end(signal: libc::c_int) {
        // SAFETY: only what a signal's handler may call: `MARK` is set before this is
        // installed (reading it takes no lock), and the signal then does what it did.
        unsafe {
            if let Some(mark) = MARK.get() {
                libc::unlink(mark.as_ptr());
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    let Ok(mark) = std::ffi::CString::new(alive_file().as_os_str().as_bytes()) else { return };
    let _ = MARK.set(mark);
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: installs `end`, which keeps to what a handler may do.
        unsafe { libc::signal(signal, end as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

#[cfg(not(unix))]
fn ended_by_signal() {}

// ---- A crash.

/// Takes the turn to tell of a crash. The main thread's, which closes noobify, waits a
/// moment for a background one's to be over; any other gives way.
fn enter(main: bool) -> Option<Telling> {
    let tries = if main { 50 } else { 1 };
    for _ in 0..tries {
        if !IN_PANIC.swap(true, Ordering::SeqCst) {
            return Some(Telling);
        }
        if main {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    None
}

/// A crash being told of, over when dropped, whichever way the telling ends.
struct Telling;

impl Drop for Telling {
    fn drop(&mut self) {
        IN_PANIC.store(false, Ordering::SeqCst);
    }
}

/// A panic, from the hook: written down, and on the main thread, where it closes noobify,
/// told of and offered to be sent. Waits on no lock the crash may have left held.
pub fn panicked(info: &std::panic::PanicHookInfo) {
    let main = std::thread::current().name() == Some("main");
    let Some(_telling) = enter(main) else { return };
    let what = info.payload().downcast_ref::<&str>().copied().or_else(|| info.payload().downcast_ref::<String>().map(String::as_str)).unwrap_or("no message");
    let place = info.location().map_or_else(|| "somewhere".to_owned(), |l| place(l.file(), l.line(), l.column()));
    log(&format!("{} at {place}: {what}", if main { "crashed" } else { "a background task crashed" }));
    if main {
        let crash = Pending { at: crate::now_secs(), details: details(&system(), crate::now_secs(), View::now(), &place, what), dismissed: false };
        if real() {
            // (With the crash written down, the mark has nothing to add to it.)
            if write(&pending_file(), &crash) {
                ended();
            }
            tell(&crash);
        } else {
            crate::message_box::alert(&format!("noobify crashed and has to close.\n\n{}", crash.details));
        }
    }
}

/// Offers to send `crash` at once, where there is a box to offer it in; elsewhere (and
/// with the box closed unanswered) the next start does.
fn tell(crash: &Pending) {
    use crate::message_box::Answer;
    match crate::message_box::crash(&shown("", &crash.details)) {
        Answer::Send => match send_now(&crash.details) {
            Ok(()) => {
                let _ = std::fs::remove_file(pending_file());
                crate::message_box::tell("Sent. Thank you!");
            }
            Err(why) => crate::message_box::tell(&format!("{}\n\nThe report is kept on this computer, and noobify offers it again the next time it opens.", why.words())),
        },
        Answer::Never => {
            write(&pending_file(), &Pending { dismissed: true, ..crash.clone() });
        }
        Answer::Later => {}
    }
}

/// Sends a report within `PATIENCE`, whatever the crash left locked: on a thread of its
/// own, left behind if it isn't back by then.
fn send_now(details: &str) -> Result<(), feedback::Failure> {
    let body = feedback::body(feedback::Category::Bug, &message(""), "", Some(details)).map_err(|p| feedback::Failure::Refused(p.words()))?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("crash-send".into()).spawn(move || tx.send(feedback::send_within(&body, PATIENCE))).map_err(|_| feedback::Failure::Unreachable)?;
    rx.recv_timeout(PATIENCE + Duration::from_secs(2)).unwrap_or(Err(feedback::Failure::Unreachable))
}

// ---- What the window asks.

/// A report's message: that it is a crash, and what the listener was doing, if they say.
pub fn message(note: &str) -> String {
    let note = feedback::clamp(&feedback::scrub_strictly(note.trim()), NOTE_MAX);
    if note.is_empty() { "Crash report: noobify closed unexpectedly.".to_owned() } else { format!("Crash report: noobify closed unexpectedly.\nDoing at the time: {note}") }
}

/// Everything a report sends, as it is shown first.
pub fn shown(note: &str, details: &str) -> String {
    format!("{}\n\n{details}", message(note))
}

/// The crash the banner asks about, until it is sent or dismissed.
pub fn waiting() -> Option<Pending> {
    crate::lock(&FOUND).clone().filter(|p| !p.dismissed)
}

/// The last crash's details, for Settings' form: while it is recent.
pub fn recent() -> Option<String> {
    crate::lock(&FOUND).clone().filter(|p| crate::now_secs().saturating_sub(p.at) < RECENT).map(|p| p.details)
}

/// Sent, or dismissed in the window: nothing of it is kept.
pub fn clear() {
    if crate::lock(&FOUND).take().is_some() && real() {
        let _ = std::fs::remove_file(pending_file());
    }
}

#[cfg(test)]
#[path = "crash_tests.rs"]
mod tests;
