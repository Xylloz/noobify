//! A small local feed for other apps of the listener's on this PC (a companion window, a
//! stream overlay): what is playing, a spectrum of noobify's own sound, and
//! play/pause/next/previous/seek/volume.
//!
//! Lines of JSON over TCP on 127.0.0.1 only, so nothing off this computer can reach it.
//! Nor may just anything on it: other accounts here, and any web page open in a browser,
//! can reach the port. So the first line sent must be {"auth":"<token>"}, the token as
//! read from the file `remote-token` in noobify's settings folder (`token_file`: only the
//! listener's own account can read it, and each run of noobify writes a new one). Until
//! then nothing is said, and any other first line (or none, within `AUTH_WITHIN`) closes
//! the connection. An app that finds itself closed reads the file again, and reconnects.
//! At most `MOST_CLIENTS` are connected at once.
//!
//!   first: {"auth":"<64 hex digits>"}
//!   out: {"t":"s", ...}             the track and playback state, when it changes and once a second;
//!                                   "caps":["play-file"] says what more this feed takes, and a song
//!                                   from a file has its "file": the file:// address it plays from
//!        {"t":"e","cmd":"play","error":".."}   a "play" that was refused, and why
//!        {"t":"f","b":[..],"k":n}   spectrum bars (0-255, bass first) and the beat accent (0-255)
//!        {"t":"v","song":uri,"name":"velvet","colors":[[r,g,b],..],"energy":0..1,"valence":0..1,
//!         "bpm":n|null,"section":"intro|verse|chorus|drop|outro","lift":0..1,"pos":seconds,
//!         "genres":["Deep House",..],"family":[0..1 x7]}
//!                                   the song's vibe (see `vibe`): colours[0] is the one the
//!                                   visualiser shows in front now; sent when it changes.
//!                                   "genres": its fine genres, finest first, 8 at most, []
//!                                   while unknown; sent again at once when they are found.
//!                                   "family": the share of each family of sound, in the
//!                                   fixed order funk & soul, jazz, rock & psych, electronic,
//!                                   hip-hop, folk & roots, pop (`dig::FAMILIES`), by 0.05
//!        {"t":"m","song":uri,"bpm":n,"beat0":s,"bars":4,"sections":[{"at":s,"kind":..,"energy":0..1}],
//!         "drops":[s..],"peaks":[s..],"bar_energy":[0..1 per bar from beat0]}
//!                                   the song's map, worked out ahead from its audio, once a song
//!   in:  {"cmd":"toggle"|"next"|"prev"}   {"cmd":"seek","ms":12345}
//!        {"cmd":"volume","v":0.7}   between 0 and 1
//!        {"cmd":"show"}             bring the window forward (a second noobify sends this)
//!        {"cmd":"play","file":"/music/a.flac"}   play a music file of this PC's (see `play_file`)

use crate::Locked;
use crate::player::PlayerHandle;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47886;
const BARS: usize = 32;
const WINDOW: usize = 4096;
/// Spectrum frames a second.
const RATE: u64 = 30;
/// How many may be connected at once, let in or not yet: a companion app or two, and a
/// noobify asking this one to come forward. Any more are closed as they come.
const MOST_CLIENTS: usize = 8;
/// How long one that connected has to say its token, in all.
const AUTH_WITHIN: Duration = Duration::from_secs(2);
/// Lines waiting to go to one client (some seven seconds of them): one that reads no
/// faster than that is let go of, and holds up nobody else.
const MOST_WAITING: usize = 256;

/// The player the feed reports on. Signing in replaces the offline player, so the
/// listener outlives any one of them.
static PLAYER: Mutex<Option<PlayerHandle>> = Mutex::new(None);
/// The window, for "show".
static APP_WINDOW: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

/// Has the window drawn again soon: something it shows changed on another thread.
pub fn repaint() {
    if let Some(ctx) = APP_WINDOW.get() {
        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
    }
}

/// A test's window draws though it can't be seen. Off the screen's edge, X says the
/// window is covered and the frames stop (Windows never says so): the clicks, the
/// dropped files and what a test reads from the screen are all taken in a frame.
/// Good for one frame, so it is asked again and again (see `e2e::run`).
#[cfg(all(feature = "e2e", not(windows)))]
pub fn draw_unseen() {
    if let Some(ctx) = APP_WINDOW.get() {
        ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, eframe::egui::ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
    }
}

/// Closes the window, as its close button does (a test's `quit`, see `e2e`).
#[cfg(feature = "e2e")]
pub fn close() {
    if let Some(ctx) = APP_WINDOW.get() {
        ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, eframe::egui::ViewportCommand::Close);
    }
}

/// What becomes of an address asked to be opened in the browser (see `open_url`).
#[derive(Debug, PartialEq, Eq)]
enum Opening {
    /// Not a web address over https: never handed to Windows.
    Refused,
    /// A test run (`--offscreen`, a unit test), which must not reach past its own
    /// window: kept in `WANTED` only.
    Noted,
    Browser,
}

/// Whether `url` may be handed to the browser: a web address over https with a host,
/// of a sane length, all ASCII (anything else comes percent-encoded), and no spaces,
/// control characters, quotes, backslashes or angle brackets in it. Nothing else is: not
/// http, a file, a script, another app's link ("spotify:", "noobify://") or nothing at
/// all, since Windows would open whatever handles it. Nor one whose host comes after a
/// name or a password ("https://accounts.spotify.com@evil.example/"): what stands
/// before the "@" reads as the site, and is not where the browser goes.
fn web_address(url: &str) -> bool {
    let Some(rest) = url.get(..8).filter(|scheme| scheme.eq_ignore_ascii_case("https://")).map(|_| &url[8..]) else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty() && !host.contains('@') && url.len() <= 2048 && !url.chars().any(|c| !c.is_ascii() || c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\' | '<' | '>'))
}

/// What `open_url` does with `url`; `sealed`: a test run.
fn opening(url: &str, sealed: bool) -> Opening {
    if !web_address(url) {
        Opening::Refused
    } else if sealed {
        Opening::Noted
    } else {
        Opening::Browser
    }
}

/// The addresses a test run would have opened, the last few, newest last.
static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What a test run would have opened in the browser (see `open_url`).
#[cfg(test)]
pub(crate) fn wanted() -> Vec<String> {
    WANTED.locked().clone()
}

/// Opens `url` in the browser, from any thread, without holding the caller up: only a
/// web address over https (see `web_address`; anything else is left alone and said in
/// the log), and never in a test run (`--offscreen`), which must not reach past its
/// own window. (The window toolkit's own `open_url` does nothing in this build: it is
/// made without its browser feature. Every link goes through here.)
pub fn open_url(url: &str) {
    // (Only up to the "?" is written down: what follows may be a sign-in's own.)
    let shown: String = url.split('?').next().unwrap_or_default().chars().take(120).collect();
    match opening(url, cfg!(test) || crate::offscreen()) {
        Opening::Refused => crate::trace(&format!("not opened, not an https address: {shown}")),
        Opening::Noted => {
            crate::trace(&format!("would open {shown}"));
            let mut wanted = WANTED.locked();
            wanted.push(url.to_owned());
            if wanted.len() > 16 {
                wanted.remove(0);
            }
        }
        Opening::Browser => {
            let url = url.to_owned();
            // (Windows may take a while finding the browser: not on the window's thread.)
            drop(crate::pool::spawn(move || {
                if !in_browser(&url) {
                    crate::trace(&format!("couldn't open {shown}"));
                }
            }));
        }
    }
}

/// Opens wallpaper `id`'s page of the Steam Workshop in Steam: the one address noobify opens
/// that is not a web page's, and all of it but the number is written here.
pub fn open_in_steam(id: u64) {
    let url = format!("steam://url/CommunityFilePage/{id}");
    if cfg!(test) || crate::offscreen() {
        crate::trace(&format!("would open {url}"));
        WANTED.locked().push(url);
        return;
    }
    drop(crate::pool::spawn(move || {
        if !in_browser(&url) {
            crate::trace(&format!("couldn't open {url}"));
        }
    }));
}

/// Hands a web address to Windows to open in the default browser, as a click on a link
/// does (ShellExecute's "open"): no console, no window of noobify's own.
/// ShellExecute may hand the address to a shell extension that needs COM, so the pool
/// thread it runs on starts COM first (single-threaded, as Windows asks for
/// ShellExecute, without OLE 1's DDE), and ends it after only if it started it here.
#[cfg(windows)]
fn in_browser(url: &str) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    // (windows-sys is built without its COM part; these two are all that's needed.)
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *const std::ffi::c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    // SAFETY: the reserved pointer must be null, and is; the flags are documented ones.
    let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (verb, file) = (wide("open"), wide(url));
    // SAFETY: both strings are NUL-terminated and outlive the call; the rest are null.
    let done = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    // (S_OK or S_FALSE: this call started COM on this thread, or it was already
    // started the same way, and either way is balanced here; a failure, such as the
    // thread already in another apartment, is not.)
    if hr == 0 || hr == 1 {
        // SAFETY: balances the successful CoInitializeEx above, on the same thread.
        unsafe { CoUninitialize() };
    }
    // (ShellExecute says it worked with a number above 32.)
    done as usize > 32
}

/// Hands a web address to the system to open in the default browser (macOS, Linux).
#[cfg(not(windows))]
fn in_browser(url: &str) -> bool {
    crate::procs::open(url).is_ok()
}

/// Brings the window forward, as "show" does (macOS: for a link handed to the running
/// noobify, which no second noobify asks for there).
#[cfg(target_os = "macos")]
pub fn come_forward() {
    if let Some(ctx) = APP_WINDOW.get() {
        use eframe::egui::ViewportCommand;
        crate::overlay::come_back();
        ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, ViewportCommand::Focus);
        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
    }
}

/// Tells the feed which window "show" brings forward.
pub fn window(ctx: &eframe::egui::Context) {
    let _ = APP_WINDOW.set(ctx.clone());
}

/// Frames the window has drawn: how "show" tells a window that is alive from a
/// noobify that is still running but whose window is stuck or gone.
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// Called at the start of every frame.
pub fn drew() {
    FRAMES.fetch_add(1, Ordering::Relaxed);
}

/// What "show" says back once the window has drawn since being asked.
const SHOWN: &str = r#"{"t":"shown"}"#;

/// Asks the noobify that is already running to come forward, and waits for its window
/// to draw. False if it did not answer, or answered but its window never drew: it is
/// running, but stuck.
pub fn show_running() -> bool {
    // One that was opened a moment ago may not be listening yet, or not have written its
    // token: a few seconds' grace.
    let open = Instant::now() + Duration::from_secs(4);
    loop {
        match ask_to_show(([127, 0, 0, 1], PORT).into(), &token_file()) {
            Some(shown) => return shown,
            None if Instant::now() < open => std::thread::sleep(Duration::from_millis(300)),
            None => return false,
        }
    }
}

/// One go at `show_running`: whether its window drew, or None when nothing listens yet
/// or it closed on this one (its token was not the one kept here a moment ago).
fn ask_to_show(at: std::net::SocketAddr, token: &std::path::Path) -> Option<bool> {
    let mut stream = TcpStream::connect_timeout(&at, Duration::from_millis(800)).ok()?;
    // (None kept: a noobify from before there was one, which asks for none.)
    let token = std::fs::read_to_string(token).unwrap_or_default();
    // Windows only lets a window take the foreground if the app in front allows it.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
    // Opened by Discord for a friend's Join: the Join waits for the running one.
    let discord = crate::args::all().any(|a| a == "--discord");
    // Opened for a "Play on noobify" link: the open one plays it.
    let show = json!({"cmd": "show", "discord": discord, "open": crate::link::from_args()});
    stream.write_all(format!("{}\n{show}\n", json!({"auth": token.trim()})).as_bytes()).ok()?;
    // The feed sends its state all the while; the answer comes in among it. (A
    // noobify from before this answer existed never sends it, and counts as stuck.)
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut heard = Vec::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        match stream.read(&mut buf) {
            Ok(0) => return None,
            Ok(n) => {
                heard.extend_from_slice(&buf[..n]);
                if heard.windows(SHOWN.len()).any(|w| w == SHOWN.as_bytes()) {
                    return Some(true);
                }
                // Only the end could still hold the start of the answer.
                if heard.len() > 64 * 1024 {
                    heard.drain(..heard.len() - SHOWN.len());
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return None,
        }
    }
    Some(false)
}

/// Where the feed's token is kept for the apps that may read it (see the top of this
/// file).
fn token_file() -> std::path::PathBuf {
    crate::config::dir().join("remote-token")
}

/// This run's token, from the system's own random numbers, kept in `file` for this
/// account alone.
fn new_token(file: &std::path::Path) -> std::io::Result<String> {
    let mut made = [0u8; 32];
    getrandom::getrandom(&mut made).map_err(|e| std::io::Error::other(e.to_string()))?;
    let token: String = made.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::secrets::write_own(file, token.as_bytes())?;
    Ok(token)
}

/// Starts the feed (once) and points it at `player`. While the port is taken it keeps trying.
pub fn serve(player: PlayerHandle) {
    let first = PLAYER.locked().replace(player).is_none();
    if first {
        crate::along::from_args();
        crate::along::start();
        #[cfg(feature = "e2e")]
        crate::e2e::start();
        // A test run talks to Discord only through a test's stand-in for it.
        if crate::offscreen() && crate::discord::faked() {
            crate::discord::start();
        }
    }
    if !first || crate::offscreen() {
        return;
    }
    crate::link::register();
    if let Some(link) = crate::link::from_args() {
        crate::link::open(&link);
    }
    // (macOS: the link noobify was opened for, handed over as it started.)
    #[cfg(target_os = "macos")]
    for link in crate::link::take_early() {
        crate::link::arrived(&link);
    }
    crate::discord::start();
    crate::discord_link::start();
    crate::pool::spawn(move || {
        // A noobify that was just closed can still hold the port for a moment (a quick
        // restart): keep trying, or this one would run without a feed for good.
        let listener = loop {
            match TcpListener::bind(("127.0.0.1", PORT)) {
                Ok(listener) => break listener,
                Err(error) => {
                    log::warn!("remote feed: port {PORT} is taken ({error}), trying again");
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        };
        // (Written only once the port is this one's: another noobify still running keeps
        // its own there.)
        match new_token(&token_file()) {
            Ok(token) => listen(&listener, &token),
            // Without one nobody could be told from anybody: no feed, rather than an open one.
            Err(e) => log::warn!("remote feed: off, its token couldn't be kept ({e})"),
        }
    });
}

/// Who is connected to the feed.
#[derive(Default)]
struct Feed {
    clients: Mutex<Vec<Client>>,
    came: Condvar,
    /// Connections open, let in or not (see `MOST_CLIENTS`).
    open: AtomicUsize,
}

/// One let in: what is sent to it goes through `out`, written by a thread of its own.
struct Client {
    out: SyncSender<Arc<str>>,
    stream: TcpStream,
    /// Just let in: nothing of what is playing was sent to it yet.
    new: bool,
}

/// One connection's place among `MOST_CLIENTS`, given back when it is dropped.
struct Place(Arc<Feed>);

impl Place {
    fn take(feed: &Arc<Feed>) -> Option<Place> {
        feed.open.try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < MOST_CLIENTS).then_some(n + 1)).ok()?;
        Some(Place(feed.clone()))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Takes connections for good: each read on a thread of its own, and all of them told
/// by one (`tell`), however many there are.
fn listen(listener: &TcpListener, token: &str) {
    let feed = Arc::new(Feed::default());
    let told = feed.clone();
    if !crate::pool::try_spawn(move || tell(&told)) {
        log::warn!("remote feed: off, no thread could be started for it");
        return;
    }
    let token: Arc<str> = token.into();
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // (Out of handles, say: not asked again at once, over and over.)
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        // (Dropped, a connection is closed: one too many, or with no thread to be had.)
        let Some(place) = Place::take(&feed) else { continue };
        let token = token.clone();
        crate::pool::try_spawn(move || {
            let _ = read(stream, &token, &place.0);
        });
    }
}

pub(crate) fn player() -> Option<PlayerHandle> {
    PLAYER.locked().clone()
}

/// The longest line the feed takes, in bytes: many times what any command is (the
/// longest is "show" with a link to open).
const LINE_MOST: usize = 64 * 1024;

/// The next line of what is sent to the feed, without its end; `None` when there is no
/// more. An error when it is not text or is longer than `LINE_MOST`: whatever sends a
/// line without end is not one of ours, and is not kept in memory for as long as it
/// sends.
fn line(from: &mut impl BufRead) -> std::io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let got = std::io::Read::take(&mut *from, LINE_MOST as u64 + 1).read_until(b'\n', &mut bytes)?;
    if got == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    } else if bytes.len() > LINE_MOST {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "a line too long for the feed"));
    }
    String::from_utf8(bytes).map(Some).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// A connection read with a time by which it must have spoken, while there is one: all
/// it sends counts against it, however slowly it comes.
struct Timed {
    stream: TcpStream,
    until: Option<Instant>,
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let Some(until) = self.until {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buf)
    }
}

/// Whether a connection's first line lets it in: a JSON object with this run's token,
/// and nothing else (a browser's request, whatever comes before it, an empty line).
fn lets_in(line: &str, token: &str) -> bool {
    use sha2::{Digest, Sha256};
    let said = serde_json::from_str::<Value>(line).ok().and_then(|v| v.as_object()?.get("auth")?.as_str().map(str::to_owned));
    // (Compared by their hashes, so how long it takes says nothing of how near it was.)
    said.is_some_and(|said| !token.is_empty() && Sha256::digest(said.as_bytes()) == Sha256::digest(token.as_bytes()))
}

/// Writes to one client what is sent to it, until it is let go of.
fn write(mut stream: TcpStream, lines: &Receiver<Arc<str>>) {
    for line in lines {
        if stream.write_all(line.as_bytes()).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}

/// One connection, from its first line to its last. Nothing it says is done, and
/// nothing said to it, before its token.
fn read(stream: TcpStream, token: &str, feed: &Feed) -> std::io::Result<()> {
    let ours = stream.try_clone()?;
    let mut from = BufReader::new(Timed { stream, until: Some(Instant::now() + AUTH_WITHIN) });
    if !line(&mut from)?.is_some_and(|first| lets_in(&first, token)) {
        return ours.shutdown(Shutdown::Both);
    }
    from.get_mut().until = None;
    // (On the very handle that reads, and below on the one that writes: Windows keeps a
    // socket's timeouts for each handle of it, so set on a clone they change nothing here.)
    from.get_ref().stream.set_read_timeout(None)?;
    ours.set_nodelay(true)?;
    // A reader that stops reading (one hung, or asleep with its window open) would
    // otherwise hold its thread in a write for good once the socket's buffer fills.
    let to = ours.try_clone()?;
    to.set_write_timeout(Some(Duration::from_secs(10)))?;
    let (out, lines) = sync_channel(MOST_WAITING);
    if !crate::pool::try_spawn(move || write(to, &lines)) {
        return ours.shutdown(Shutdown::Both);
    }
    feed.clients.locked().push(Client { out: out.clone(), stream: ours.try_clone()?, new: true });
    feed.came.notify_all();
    commands(&mut from, &out);
    // (Gone, or not one of ours after all: closed, and with that let go of by `tell`.)
    ours.shutdown(Shutdown::Both)
}

/// Does what one that was let in asks, a line at a time, until it is gone. What is said
/// back goes the way of all else said to it, a whole line at a time.
fn commands(from: &mut impl BufRead, out: &SyncSender<Arc<str>>) {
    while let Ok(Some(line)) = line(from) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        if msg["cmd"] == "show" {
            if msg["discord"] == true {
                crate::discord::wake();
            }
            if let Some(link) = msg["open"].as_str() {
                crate::link::open(link);
            }
            if let Some(ctx) = APP_WINDOW.get() {
                use eframe::egui::ViewportCommand;
                let before = FRAMES.load(Ordering::Relaxed);
                crate::overlay::come_back();
        ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd_to(eframe::egui::ViewportId::ROOT, ViewportCommand::Focus);
                ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                // Said only once the window has really drawn, so the noobify asking
                // knows this one is alive.
                let drawn = (0..60).any(|_| {
                    std::thread::sleep(Duration::from_millis(50));
                    FRAMES.load(Ordering::Relaxed) > before
                });
                if drawn {
                    let _ = out.try_send(format!("{SHOWN}\n").into());
                }
            }
            continue;
        }
        let Some(player) = player() else { continue };
        match msg["cmd"].as_str() {
            Some("toggle") => player.toggle(),
            Some("next") => player.next(),
            Some("prev") => player.prev(),
            Some("seek") => {
                if let Some(ms) = msg["ms"].as_u64() {
                    player.seek(ms.min(u32::MAX as u64) as u32);
                }
            }
            Some("volume") => {
                if let Some(v) = msg["v"].as_f64() {
                    // The window's own slider picks this up from the player (App::poll).
                    set_volume(&player, v as f32);
                }
            }
            Some("play") => {
                let played = play_file(msg["file"].as_str()).and_then(|path| {
                    // (Listening along, the room's host picks the songs: nothing is asked of it.)
                    if crate::along::following().is_some() {
                        return Err("not while listening along");
                    }
                    // The one file that was looked at, where it really is: taken alone, so
                    // a folder or a link put in its place since is neither walked nor followed.
                    let song = crate::local::import_with_meta(&path, None, None, None, None).ok_or("that file couldn't be read")?;
                    player.play_tracks(vec![song], 0);
                    Ok(())
                });
                if let Err(error) = played {
                    let _ = out.try_send(format!("{}\n", json!({"t": "e", "cmd": "play", "error": error})).into());
                }
            }
            _ => {}
        }
    }
}

/// Sets the volume from outside the window, which takes it up from the player, and keeps
/// it.
pub(crate) fn set_volume(player: &PlayerHandle, v: f32) {
    let v = v.clamp(0.0, 1.0);
    player.set_volume(v);
    crate::config::update(|c| c.volume = v);
    repaint();
}

/// What more than the first commands this feed takes, said in every state line.
const CAPS: [&str; 1] = ["play-file"];

/// The music file a "play" asks for, where it really is (any link followed, and on
/// Windows without the `\\?\` it comes resolved with), or why it is refused. Only a file of this PC's,
/// named whole: an absolute path with no ".." in it, to a regular file (followed
/// through any link, and the link's own name too) of a kind the player takes
/// (`local::KINDS`). Never an address (https, file://, anything with a scheme) nor a
/// network or device path: one that opens with two slashes of either kind
/// (`\\server\share`, `//server/share`, `\/server`, `/\server`, `\\?\`, `\\.\`) is refused
/// before anything is asked about it, since Windows would go to the network just to say
/// whether it is there; and one that leads off this PC's drives through a link (see
/// `own_drive`) is refused once it is known where it leads.
fn play_file(file: Option<&str>) -> Result<std::path::PathBuf, &'static str> {
    let file = file.ok_or("play takes a file: the absolute path of a music file")?;
    if file.contains("://") || file.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:")) {
        return Err("an address is not played, only a file's absolute path");
    }
    if file.len() >= 2 && file.bytes().take(2).all(|b| b == b'/' || b == b'\\') {
        return Err("a network path is not played");
    }
    let path = std::path::Path::new(file);
    if !path.is_absolute() {
        return Err("not an absolute path");
    }
    if path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("a path with .. in it is not played");
    }
    let real = path.canonicalize().map_err(|_| "no such file")?;
    if !own_drive(&real) {
        return Err("a network path is not played");
    }
    if !real.is_file() {
        return Err("not a regular file");
    }
    if !crate::local::takes(path) || !crate::local::takes(&real) {
        return Err("not a music file noobify plays");
    }
    Ok(plain(real))
}

/// A resolved path on one of this PC's drives as it is usually written: `C:\Music`, not
/// the `\\?\C:\Music` Windows gives it resolved (which is kept, and shown, as the
/// song's place).
#[cfg(windows)]
fn plain(real: std::path::PathBuf) -> std::path::PathBuf {
    match real.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if own_drive(&real) => rest.into(),
        _ => real,
    }
}

#[cfg(not(windows))]
fn plain(real: std::path::PathBuf) -> std::path::PathBuf {
    real
}

/// Whether a file, as Windows says where it really is, is on one of this PC's drives
/// (`C:\`, or `\\?\C:\` as it comes resolved): not on another computer
/// (`\\server\share`, `\\?\UNC\server\share`, which a link or a drive letter given to a
/// share leads to) nor a device (`\\.\`).
#[cfg(windows)]
fn own_drive(real: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(real.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// (macOS, Linux: a path has no such beginning.)
#[cfg(not(windows))]
fn own_drive(_real: &std::path::Path) -> bool {
    true
}

pub(crate) fn state() -> Value {
    let Some(player) = player() else { return json!({"t": "s", "track": null, "playing": false, "caps": CAPS}) };
    let s = player.state.locked();
    let mut track = s.current().map(|t| {
        json!({
            "uri": t.uri,
            "name": t.name,
            "artists": t.artists,
            "album": t.album,
            "art": t.art_big.as_ref().or(t.art.as_ref()),
            "duration_ms": t.duration_ms,
        })
    });
    let (playing, loading, ended, position_ms) = (s.playing && !s.loading, s.loading, s.ended, s.position_ms());
    // The player is let go of before the local songs are asked about: they are read from
    // their file the first time, which the player (and the window, waiting on it) must
    // not be held through, nor one lock taken inside the other.
    drop(s);
    if let Some(file) = track.as_ref().and_then(|t| t["uri"].as_str()).and_then(playing_from) {
        track.as_mut().expect("a track, as just read")["file"] = file.into();
    }
    json!({
        "t": "s",
        "track": track,
        "playing": playing,
        "loading": loading,
        // The queue ran out (as against paused).
        "ended": ended,
        "position_ms": position_ms,
        "volume": player.volume(),
        "caps": CAPS,
    })
}

/// A song from a file: the file:// address it plays from. Asked only of a local song
/// (`local:`), so no other song has the local songs read for it.
fn playing_from(uri: &str) -> Option<String> {
    let entry = crate::local::is_local(uri).then(|| crate::local::entry(uri)).flatten()?;
    Some(crate::local::file_url(std::path::Path::new(&entry.path)))
}

impl Feed {
    /// Says `lines` to everyone, and `known` (what was last said of the song, its vibe
    /// and its map) first to whoever just came. One that is gone, or takes nothing in,
    /// is let go of.
    fn say(&self, known: [&Option<Arc<str>>; 3], lines: &[Arc<str>]) {
        self.clients.locked().retain_mut(|c| {
            let first = if std::mem::take(&mut c.new) { known } else { [&None; 3] };
            let kept = first.into_iter().flatten().chain(lines).all(|line| c.out.try_send(line.clone()).is_ok());
            if !kept {
                let _ = c.stream.shutdown(Shutdown::Both);
            }
            kept
        });
    }

    /// Waits until someone is connected; whether nobody was.
    fn wait(&self) -> bool {
        let clients = self.clients.locked();
        let nobody = clients.is_empty();
        drop(self.came.wait_while(clients, |c| c.is_empty()).unwrap_or_else(|e| e.into_inner()));
        nobody
    }
}

/// Tells everyone connected what is playing, for good: the sound is taken apart into
/// bars once, whoever is listening, and not at all while nobody is.
fn tell(feed: &Feed) {
    let line = |v: &Value| -> Arc<str> { format!("{v}\n").into() };
    let mut spectrum = Spectrum::new();
    // The state without its position, to notice changes, and when it was last sent.
    let (mut sent, mut sent_at) = (String::new(), Instant::now());
    let mut silent = false;
    // The vibe as last sent, without its position, and when.
    let (mut vibe_sent, mut vibe_at) = (String::new(), Instant::now());
    // The song whose map was sent.
    let mut mapped = Value::Null;
    // How often the song's genres had been found when its vibe was last sent.
    let mut told_sent = crate::vibe::told();
    // The state, the vibe and the map as last said, for whoever comes next.
    let (mut state_line, mut vibe_line, mut map_line) = (None, None, None);
    let step = Duration::from_millis(1000 / RATE);
    loop {
        if feed.wait() {
            // (Nobody was listening: what was said before is said afresh.)
            (sent, vibe_sent, mapped, silent) = (String::new(), String::new(), Value::Null, false);
            (state_line, vibe_line, map_line) = (None, None, None);
        }
        let began = Instant::now();
        let mut lines: Vec<Arc<str>> = Vec::new();
        let known = (state_line.clone(), vibe_line.clone(), map_line.clone());
        let now = state();
        let mut key = now.clone();
        key["position_ms"] = Value::Null;
        let key = key.to_string();
        if key != sent || sent_at.elapsed() >= Duration::from_secs(1) {
            lines.push(line(&now));
            state_line = lines.last().cloned();
            (sent, sent_at) = (key, Instant::now());
        }
        let (bars, beat) = spectrum.frame(step.as_secs_f32(), now["playing"] == true);
        // Once the bars have settled to nothing, say so once and then keep quiet.
        let quiet = bars.iter().all(|b| *b == 0);
        if !(quiet && silent) {
            lines.push(line(&json!({"t": "f", "b": bars, "k": beat})));
        }
        silent = quiet;
        if now["playing"] == true {
            crate::vibe::hear(&bars.iter().map(|b| *b as f32 / 255.0).collect::<Vec<_>>());
            crate::vibe::clock(now["track"]["duration_ms"].as_u64().unwrap_or(0) as u32, now["position_ms"].as_u64().unwrap_or(0) as u32);
        }
        // The vibe when it changes, at most every two seconds, and every ten regardless.
        // (Read before the vibe, so genres found meanwhile are never taken as sent.)
        let told = crate::vibe::told();
        if let Some(vibe) = crate::vibe::message(now["position_ms"].as_f64().unwrap_or(0.0) as f32 / 1000.0) {
            let mut key = vibe.clone();
            key["pos"] = Value::Null;
            let key = key.to_string();
            // A new song's vibe goes at once, for its first beat.
            let new_song = !vibe_sent.contains(&format!("\"song\":{}", vibe["song"]));
            // So does one whose genres were just found, once (see `vibe::regenre`).
            if vibe_due(new_song, told != told_sent, key == vibe_sent, vibe_at.elapsed()) {
                lines.push(line(&vibe));
                vibe_line = lines.last().cloned();
                (vibe_sent, vibe_at, told_sent) = (key, Instant::now(), told);
            }
        }
        // The song's map, once it is ready, once a song.
        if let Some(map) = crate::vibe::map_message().filter(|m| m["song"] != mapped) {
            lines.push(line(&map));
            map_line = lines.last().cloned();
            mapped = map["song"].clone();
        }
        feed.say([&known.0, &known.1, &known.2], &lines);
        std::thread::sleep(step.saturating_sub(began.elapsed()));
    }
}

/// Whether the vibe is sent now: a new song's at once, and one whose genres were just
/// found (`found`) at once; otherwise when it changed (not `same`), two seconds after
/// the last was sent, and ten when it did not.
fn vibe_due(new_song: bool, found: bool, same: bool, since: Duration) -> bool {
    new_song || found || since >= Duration::from_secs(if same { 10 } else { 2 })
}

/// The bars of `viz::Viz`, from noobify's own sound only and without the peak markers.
struct Spectrum {
    bars: [f32; BARS],
    fall: [f32; BARS],
    last: [f32; BARS],
    peak: f32,
    flux: f32,
    beat: f32,
    hann: Vec<f32>,
}

impl Spectrum {
    fn new() -> Self {
        let hann = (0..WINDOW).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos()).collect();
        Self { bars: [0.0; BARS], fall: [0.0; BARS], last: [0.0; BARS], peak: 0.002, flux: 0.0, beat: 0.0, hann }
    }

    fn frame(&mut self, dt: f32, playing: bool) -> (Vec<u8>, u8) {
        let own = crate::viz::TAP.locked().fresh();
        let mut target = [0.0f32; BARS];
        if let Some((mut re, rate)) = own.filter(|(re, _)| playing && re.len() == WINDOW) {
            for (s, w) in re.iter_mut().zip(&self.hann) {
                *s *= w;
            }
            let mut im = vec![0.0f32; WINDOW];
            crate::viz::fft(&mut re, &mut im);
            let mags: Vec<f32> = (0..WINDOW / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() / (WINDOW as f32 / 4.0)).collect();
            let at = |pos: f32| {
                let pos = pos.clamp(1.0, (WINDOW / 2 - 2) as f32);
                let (k, f) = (pos as usize, pos.fract());
                mags[k] * (1.0 - f) + mags[k + 1] * f
            };
            // Evenly spaced in pitch, 40 Hz to 16 kHz.
            let edge = |i: usize| 40.0 * (16000.0f32 / 40.0).powf(i as f32 / BARS as f32);
            let mut loudest = 0.0f32;
            for (i, t) in target.iter_mut().enumerate() {
                let (lo, hi) = (edge(i) * WINDOW as f32 / rate, edge(i + 1) * WINDOW as f32 / rate);
                let mut mag = at(lo).max(at((lo + hi) / 2.0)).max(at(hi));
                for k in lo.ceil() as usize..(hi as usize).min(WINDOW / 2 - 1) {
                    mag = mag.max(mags[k]);
                }
                // Tilt the treble back up (music loses about 3 dB an octave).
                *t = mag * ((edge(i) * edge(i + 1)).sqrt() / 200.0).powf(0.5);
                loudest = loudest.max(*t);
            }
            self.peak = (self.peak * (-dt * 0.6).exp()).max(loudest).max(0.002);
            for t in &mut target {
                let db = 20.0 * (*t / self.peak).max(1e-6).log10();
                *t = ((db + 40.0) / 38.0).clamp(0.0, 1.0).powf(1.5);
            }
            // A beat is a sudden rise across the bass bars, well above the usual.
            let low = (BARS / 7).max(1);
            let rise: f32 = target.iter().zip(&self.last).take(low).map(|(t, l)| (t - l).max(0.0)).sum::<f32>() / low as f32;
            if rise > self.flux * 1.7 + 0.04 && self.beat < 0.25 {
                self.beat = 1.0;
            }
            self.flux += (rise - self.flux) * (dt * 3.0).min(1.0);
            self.last = target;
        }
        self.beat *= (-dt * 7.0).exp();
        let raw = target;
        for (i, t) in target.iter_mut().enumerate() {
            let (a, b) = (raw[i.saturating_sub(1)], raw[(i + 1).min(BARS - 1)]);
            *t = *t * 0.76 + (a + b) * 0.12;
        }
        for ((bar, fall), t) in self.bars.iter_mut().zip(&mut self.fall).zip(target) {
            if t >= *bar {
                *bar += (t - *bar) * (1.0 - (-dt * 55.0).exp());
                *fall = 0.0;
            } else {
                *fall += dt * 5.5;
                *bar = (*bar - *fall * dt).max(t);
            }
        }
        let level = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        (self.bars.iter().map(|b| level(*b)).collect(), level(self.beat))
    }
}

#[cfg(test)]
mod wire_tests {
    use serde_json::{Value, json};

    /// The bytes a second of the feed while a song plays, over ten seconds of it: the
    /// state each second, the spectrum `RATE` times a second (bars as music gives them,
    /// or every one at the top), and the vibe at each two-second turn it may change at
    /// (five) plus once more for its genres found (more often than Discogs is asked,
    /// see `genres::GAP`). The map, once a song, is left out.
    fn a_second(vibe: &Value, loudest: bool) -> usize {
        let line = |v: &Value| v.to_string().len() + 1;
        let state = json!({
            "t": "s",
            "track": {
                "uri": "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
                "name": "A Rather Long Song Title (Extended Club Mix) [Remastered 2019]",
                "artists": "First Artist, Second Artist, Third Featured Artist",
                "album": "An Album Whose Name Runs On For Quite A While (Deluxe Edition)",
                "art": "https://i.scdn.co/image/ab67616d0000b273e8b066f70c206551210d902b",
                "duration_ms": 412_345,
            },
            "playing": true, "loading": false, "ended": false,
            "position_ms": 123_456, "volume": 0.73, "caps": super::CAPS,
        });
        let bars: Vec<u8> = (0..super::BARS).map(|i| if loudest { 255 } else { (230 - i * 6) as u8 }).collect();
        let frame = json!({"t": "f", "b": bars, "k": if loudest { 255 } else { 87 }});
        (10 * line(&state) + 10 * super::RATE as usize * line(&frame) + 6 * line(vibe)).div_ceil(10)
    }

    /// Genres found mid-song go at once, once; every other turn is as it was.
    #[test]
    fn found_genres_are_sent_at_once() {
        use super::vibe_due;
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert!(vibe_due(false, true, false, ms(100)) && vibe_due(false, true, true, ms(0)));
        // Without genres found: a change after two seconds, the same after ten, a new
        // song at once.
        assert!(!vibe_due(false, false, false, ms(1999)) && vibe_due(false, false, false, ms(2000)));
        assert!(!vibe_due(false, false, true, ms(9999)) && vibe_due(false, false, true, ms(10_000)));
        assert!(vibe_due(true, false, true, ms(0)));
        // Found counts once: the feed keeps what it last told (see `tell`).
        let feed = include_str!("remote.rs");
        assert!(feed.contains("(vibe_sent, vibe_at, told_sent) = (key, Instant::now(), told)"));
        let read = feed.find("let told = crate::vibe::told();").expect("told is read");
        assert!(read < feed.find("crate::vibe::message(now[").expect("the vibe is read"), "told is read before the vibe");
    }

    #[test]
    fn the_playing_feed_stays_under_five_and_a_half_kb_a_second() {
        let eight = ["Progressive Melodic Ambient Psychedelic", "Drum n Bass Liquid Funk Jungle", "Contemporary Jazz Fusion Long", "Experimental Electronic Noise", "Deep House Lo-Fi Chill Vibes", "Industrial Techno Hard Groove", "Psychedelic Space Rock Jams", "Neo-Soul Contemporary R&B"];
        let after = crate::vibe::longest_message(&eight, [0.13, 0.27, 0.0, 0.33, 0.0, 0.07, 0.2]);
        let mut before = after.clone();
        before.as_object_mut().expect("an object").retain(|k, _| k != "genres" && k != "family");
        assert_eq!(after["genres"].as_array().map(Vec::len), Some(8));
        for loudest in [false, true] {
            let (was, is) = (a_second(&before, loudest), a_second(&after, loudest));
            println!("a second playing{}: {was} bytes before, {is} after", if loudest { ", every bar at the top" } else { "" });
            assert!(is < 5500, "{is} bytes a second");
            assert!(is - was <= 250, "the genres and families add {} bytes a second", is - was);
        }
    }
}

#[cfg(test)]
mod line_tests {
    use super::{LINE_MOST, line};
    use std::io::{BufReader, Read};

    /// Lines come as they did, each without its end, the last with or without one.
    #[test]
    fn the_feed_reads_a_line_at_a_time() {
        let mut from = BufReader::new(&b"{\"cmd\":\"toggle\"}\r\n\n{\"cmd\":\"next\"}"[..]);
        assert_eq!(line(&mut from).unwrap().as_deref(), Some(r#"{"cmd":"toggle"}"#));
        assert_eq!(line(&mut from).unwrap().as_deref(), Some(""));
        assert_eq!(line(&mut from).unwrap().as_deref(), Some(r#"{"cmd":"next"}"#));
        assert_eq!(line(&mut from).unwrap(), None);
        // As long as a line may be, and no longer.
        let most = [vec![b'a'; LINE_MOST], b"\nb\n".to_vec()].concat();
        let mut from = BufReader::new(&most[..]);
        assert_eq!(line(&mut from).unwrap().map(|l| l.len()), Some(LINE_MOST));
        assert_eq!(line(&mut from).unwrap().as_deref(), Some("b"));
        assert!(line(&mut BufReader::new(&vec![b'a'; LINE_MOST + 1][..])).is_err());
        assert!(line(&mut BufReader::new(&b"\xff\xfe\n"[..])).is_err(), "not text");
    }

    /// A line without end is given up on once it is too long, however much more is
    /// sent: no more of it is read, where before all of it was kept until it ended.
    #[test]
    fn a_line_without_end_is_not_kept() {
        /// Sends "a" for ever, counting what was taken.
        struct Endless(usize);
        impl Read for Endless {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                buf.fill(b'a');
                self.0 += buf.len();
                Ok(buf.len())
            }
        }
        let mut from = BufReader::new(Endless(0));
        assert!(line(&mut from).is_err());
        assert!(from.get_ref().0 <= LINE_MOST + 1 + from.capacity(), "read {} bytes of a line without end", from.get_ref().0);
    }
}

#[cfg(test)]
mod play_tests {
    use super::{play_file, state};

    /// Only a music file of this PC's, named by its whole path, is played.
    #[test]
    fn play_takes_only_a_music_file_by_its_absolute_path() {
        let dir = std::env::temp_dir().join(format!("nb-remote-play-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("album.mp3")).unwrap();
        let (song, notes) = (dir.join("song.wav"), dir.join("notes.txt"));
        std::fs::write(&song, b"RIFF").unwrap();
        std::fs::write(&notes, b"words").unwrap();
        let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
        // (What is played is the file itself, wherever the path given leads.)
        let real = super::plain(song.canonicalize().unwrap());
        assert_eq!(play_file(Some(&text(&song))), Ok(real.clone()));
        std::fs::write(dir.join("LOUD.FLAC"), b"fLaC").unwrap();
        assert!(play_file(Some(&text(&dir.join("LOUD.FLAC")))).is_ok());
        let refused = [
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_owned(), "an address is not played, only a file's absolute path"),
            ("http://127.0.0.1/song.wav".to_owned(), "an address is not played, only a file's absolute path"),
            (format!("file://{}", text(&song)), "an address is not played, only a file's absolute path"),
            (format!("FILE:{}", text(&song)), "an address is not played, only a file's absolute path"),
            ("//server/share/song.wav".to_owned(), "a network path is not played"),
            ("\\\\server\\share\\song.wav".to_owned(), "a network path is not played"),
            // Either slash, mixed: Windows takes each of these for another computer's too.
            ("\\/server\\share\\song.wav".to_owned(), "a network path is not played"),
            ("/\\server/share/song.wav".to_owned(), "a network path is not played"),
            ("\\\\?\\C:\\song.wav".to_owned(), "a network path is not played"),
            ("\\\\.\\C:\\song.wav".to_owned(), "a network path is not played"),
            ("\\\\?\\UNC\\server\\share\\song.wav".to_owned(), "a network path is not played"),
            ("//".to_owned(), "a network path is not played"),
            // (A drive's own folder, wherever that is: not a whole path.)
            ("C:song.wav".to_owned(), "not an absolute path"),
            ("song.wav".to_owned(), "not an absolute path"),
            ("./song.wav".to_owned(), "not an absolute path"),
            ("../song.wav".to_owned(), "not an absolute path"),
            (String::new(), "not an absolute path"),
            (text(&dir.join("album.mp3").join("..").join("song.wav")), "a path with .. in it is not played"),
            (text(&dir.join("gone.wav")), "no such file"),
            (text(&dir.join("album.mp3")), "not a regular file"),
            (text(&dir), "not a regular file"),
            (text(&notes), "not a music file noobify plays"),
        ];
        for (file, why) in &refused {
            assert_eq!(play_file(Some(file)), Err(*why), "{file}");
        }
        assert!(play_file(None).is_err());
        // A link is followed: it is played only when it and what it leads to are both music.
        #[cfg(unix)]
        {
            let link = |name: &str, to: &std::path::Path| {
                let at = dir.join(name);
                let _ = std::fs::remove_file(&at);
                std::os::unix::fs::symlink(to, &at).unwrap();
                text(&at)
            };
            assert_eq!(play_file(Some(&link("linked.wav", &song))), Ok(real.clone()));
            assert_eq!(play_file(Some(&link("words.wav", &notes))), Err("not a music file noobify plays"));
            assert_eq!(play_file(Some(&link("plain", &song))), Err("not a music file noobify plays"));
            assert_eq!(play_file(Some(&link("folder.wav", &dir))), Err("not a regular file"));
            assert_eq!(play_file(Some(&link("nowhere.wav", &dir.join("gone.wav")))), Err("no such file"));
            // (Here a link to another computer's file, as Windows writes it, leads nowhere.)
            assert_eq!(play_file(Some(&link("shared.wav", std::path::Path::new("\\\\server\\share\\song.wav")))), Err("no such file"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where a link (or a drive letter given to a share) really leads is played only on
    /// one of this PC's drives. (Told from the path alone: nothing is asked of Windows.)
    #[cfg(windows)]
    #[test]
    fn a_file_on_another_computer_is_not_played_through_a_link() {
        use super::own_drive;
        use std::path::Path;
        for own in [r"C:\Music\song.wav", r"\\?\C:\Music\song.wav", r"\\?\d:\song.wav"] {
            assert!(own_drive(Path::new(own)), "{own}");
        }
        assert_eq!(super::plain(r"\\?\C:\Music\song.wav".into()), Path::new(r"C:\Music\song.wav"));
        assert_eq!(super::plain(r"\\?\UNC\server\share\song.wav".into()), Path::new(r"\\?\UNC\server\share\song.wav"));
        for away in [r"\\?\UNC\server\share\song.wav", r"\\server\share\song.wav", r"\\.\C:\song.wav", r"\\.\pipe\song.wav", r"\\?\Volume{b75e2c83-0000-0000-0000-602f00000000}\song.wav", r"\Music\song.wav", r"Music\song.wav", ""] {
            assert!(!own_drive(Path::new(away)), "{away}");
        }
    }

    /// The state reads the local songs only after it has let go of the player, and only
    /// for a local song: `state` itself never asks them, `playing_from` does, after
    /// `drop(s)`, and not at all for a song that isn't a file.
    #[test]
    fn the_state_asks_the_local_songs_with_the_player_let_go() {
        let text = include_str!("remote.rs");
        let from = text.find(concat!("pub(crate) fn ", "state()")).unwrap();
        // (Up to the brace that ends it, however this file's lines end where it was checked out.)
        let body = &text[from..from + text[from..].find("\n}").unwrap()];
        let (held, free) = body.split_once(concat!("drop", "(s);")).expect("the player is let go of by name");
        assert!(held.contains("player.state.locked()") && !free.contains(".locked()"), "locked once, before it is let go");
        assert!(!body.contains("local::"), "the local songs are asked through playing_from alone");
        assert!(!held.contains("playing_from") && free.contains("playing_from"));
        // (Looked up as a local song would be, had it been asked: it never is.)
        let uri = "spotify:track:6habFhsOp2NvshLv26DqMb";
        crate::local::put(vec![(uri.to_owned(), crate::local::Entry { path: "/music/never.wav".into(), ..Default::default() })]);
        assert_eq!(super::playing_from(uri), None);
        crate::local::forget(&[uri.to_owned()]);
    }

    /// Every state line says the feed plays files.
    #[test]
    fn the_state_says_it_plays_files() {
        assert_eq!(state()["caps"], serde_json::json!(["play-file"]));
        assert!(state().to_string().contains(r#""caps":["play-file"]"#));
    }
}

#[cfg(test)]
mod link_tests {
    use super::{Opening, open_url, opening, wanted, web_address};

    #[test]
    fn only_https_addresses_are_opened() {
        // (An "@" past the host, in the path or what is asked, is only a letter there.)
        for ok in ["https://www.spotify.com/account/privacy/", "https://noobify.xyz/", "HTTPS://github.com/Xylloz/noobify-releases#if-windows-warns-you", "https://example.com/discord/connect?state=abc&x=1", "https://example.com/@someone", "https://example.com/?to=a@b.example", "https://example.com:8443/#@x"] {
            assert!(web_address(ok), "{ok}");
            assert_eq!(opening(ok, false), Opening::Browser, "{ok}");
        }
        let long = format!("https://example.com/{}", "a".repeat(2100));
        for no in ["", "https://", "https:///path", "http://example.com/", "file:///C:/Windows/System32/calc.exe", "C:\\Windows\\System32\\calc.exe", "javascript:alert(1)", "spotify:track:6habFhsOp2NvshLv26DqMb", "noobify://along?d=x", "ms-settings:privacy", "ftp://example.com/", "www.example.com", " https://example.com/", "https://example.com/a b", "https://example.com/\n", "https\u{3a}//", "h\u{e9}ttps://example.com/", "https://ex\u{e4}mple.com/", "https://example.com/caf\u{e9}", "https://example.com/\"onload", "https://example.com/a\\b", "https://example.com/<script>", "https://example.com/a>b", "https://@evil.example/", "https://user:pass@evil.example/", "https://accounts.spotify.com@evil.example/login", "https://noobify.xyz:443@evil.example", "https://evil.example@", long.as_str()] {
            assert!(!web_address(no), "{no:?}");
            assert_eq!(opening(no, false), Opening::Refused, "{no:?}");
            assert_eq!(opening(no, true), Opening::Refused, "{no:?}");
        }
    }

    /// A test run opens nothing: the address is only noted (and one refused not even that).
    #[test]
    fn a_test_run_launches_no_browser() {
        assert_eq!(opening("https://noobify.xyz/", true), Opening::Noted);
        // (A unit test is a test run: this would otherwise open the browser for real.)
        open_url("https://noobify.xyz/a-test-run-opens-nothing");
        open_url("file:///C:/a-test-run-opens-nothing");
        open_url("http://noobify.xyz/a-test-run-opens-nothing");
        let wanted: Vec<String> = wanted().into_iter().filter(|u| u.contains("a-test-run-opens-nothing")).collect();
        assert_eq!(wanted, ["https://noobify.xyz/a-test-run-opens-nothing"]);
    }

    /// Every link goes through `open_url`: the window toolkit's own way of opening one
    /// does nothing in this build, and checks nothing. Nor is there another opener
    /// beside it (there was: `open_link` in main.rs, which took anything starting with
    /// "https://" and opened it in a test run too): the system's own ways of opening
    /// something are reached from here alone, and from the two places that show a
    /// folder noobify made itself.
    #[test]
    fn no_link_is_opened_past_open_url() {
        let toolkits = concat!("Open", "Url");
        let (another, handler, shell, system) = (concat!("fn open", "_link"), concat!("FileProtocol", "Handler"), concat!("Shell", "Execute"), concat!("procs::", "open("));
        let folders = [concat!("let _ = crate::procs::", "open(dir);"), concat!("let _ = crate::procs::", "open(folder);")];
        let programs = [concat!("Command::new(\"", "open\")"), concat!("Command::new(\"", "xdg-open\")"), concat!("\"", "xdg-open\""), concat!("\"", "gio\""), concat!("\"run", "dll32")];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut read, mut here, mut shown) = (0, 0, 0);
        for file in std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")) {
            let text = std::fs::read_to_string(&file).unwrap();
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            read += 1;
            assert!(!text.contains(toolkits) && !text.contains(concat!(".open", "_url(")), "{} opens a link itself: use remote::open_url", file.display());
            assert!(!text.contains(another) && !text.contains(handler), "{name} has an opener of its own: use remote::open_url");
            // (egui's own links open through the toolkit, which does nothing here.)
            assert!(!text.contains(concat!("hyperlink", "_to(")) && !text.contains(concat!(".hyper", "link(")) && !text.contains(concat!("Hyper", "link::")), "{name} has a toolkit link: use ui.link and remote::open_url");
            for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                let at = format!("{name}:{}", n + 1);
                assert!(!line.contains(shell) || name == "remote.rs", "{at} hands something to Windows to open: use remote::open_url");
                assert!(!programs.iter().any(|p| line.contains(p)) || name == "procs.rs", "{at} starts the system's opener itself: use remote::open_url");
                if line.contains(system) {
                    let folder = folders.contains(&line.trim()) && (name == "settings.rs" || name == "export.rs");
                    assert!(folder || name == "remote.rs", "{at} opens something past remote::open_url: {line}");
                    here += usize::from(name == "remote.rs");
                    shown += usize::from(folder);
                }
            }
        }
        assert!(read > 20, "read {read} files of {}", dir.display());
        // (What the test looks for is still how it is written: `in_browser` alone here.)
        assert_eq!((here, shown), (1, 2));
        // What the opener that went took: none of it is a web address.
        let long = format!("https://noobify.xyz/{}", "a".repeat(10_000));
        for bad in ["https://", "https:///etc/passwd", "https://noobify.xyz/\"quoted\"", "https://noobify.xyz/a\nb", "https://noobify.xyz/a\0b", "https://noobify.xyz/a b", long.as_str()] {
            assert_eq!(opening(bad, false), Opening::Refused, "{bad:.40?}");
        }
        assert_eq!(opening("https://soundcloud.com/someone/a-song", false), Opening::Browser);
    }
}

#[cfg(test)]
mod door_tests {
    use super::{AUTH_WITHIN, MOST_CLIENTS, ask_to_show, lets_in, listen, new_token};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    /// A feed on a port of its own, with its token.
    fn feed() -> (SocketAddr, String) {
        let file = crate::store::test_run().join(format!("feed-{:?}", std::thread::current().id())).join("remote-token");
        let token = new_token(&file).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), token);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600, "others can read the token");
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let at = listener.local_addr().unwrap();
        let known = token.clone();
        std::thread::spawn(move || listen(&listener, &known));
        (at, token)
    }

    /// What is heard after saying `first`: the first line, or none if it was closed.
    fn heard(at: SocketAddr, first: &str) -> Option<String> {
        let mut c = TcpStream::connect(at).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = c.write_all(first.as_bytes());
        let mut said = String::new();
        BufReader::new(c).read_line(&mut said).ok().filter(|n| *n > 0).map(|_| said)
    }

    /// Only this run's token opens the feed. What a web page can send never does, with
    /// an empty line before it or not, nor does a command by itself.
    #[test]
    fn only_the_token_opens_the_feed() {
        let (at, token) = feed();
        let post = "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n{\"cmd\":\"toggle\"}\n";
        let wrong = "0".repeat(64);
        for first in [post.to_owned(), format!("\r\n{post}"), format!("\r\n\r\n{{\"auth\":\"{token}\"}}\n"), "{\"cmd\":\"toggle\"}\n".to_owned(), format!("{{\"auth\":\"{wrong}\"}}\n"), "{\"auth\":\"\"}\n".to_owned(), format!("\"{token}\"\n"), format!("{token}\n")] {
            assert_eq!(heard(at, &first), None, "let in by {first:?}");
        }
        let said = heard(at, &format!("{{\"auth\":\"{token}\"}}\n")).expect("closed on its own token");
        assert!(said.contains("\"t\":\"s\""), "{said}");
        assert!(!lets_in("{\"auth\":\"\"}", ""), "no token is no way in");
    }

    /// The handshake as a companion app makes it, byte for byte (see the top of this
    /// file): the token read from `remote-token` in the
    /// settings folder, beside the `config.json` such an app reads the theme from, and
    /// sent as JSON on the first line, the state following at once. Its commands go down
    /// the same connection. The same app without the token, or with an HTTP request
    /// before it, is closed on.
    #[test]
    fn a_companion_app_gets_in_with_the_token_file() {
        let at = super::token_file();
        assert_eq!((at.parent(), at.file_name()), (Some(crate::config::dir().as_path()), Some("remote-token".as_ref())));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        let token = new_token(&at).unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap();
        std::thread::spawn(move || listen(&listener, &token));
        // What the app does.
        let read = std::fs::read_to_string(&at).unwrap();
        assert!(read.len() == 64 && read.bytes().all(|b| b.is_ascii_hexdigit()), "64 hex digits and nothing else");
        let mut app = TcpStream::connect(port).unwrap();
        app.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        app.write_all(format!("{{\"auth\":\"{}\"}}\n", read.trim()).as_bytes()).unwrap();
        let mut lines = BufReader::new(app.try_clone().unwrap()).lines();
        let first: serde_json::Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert!(first["t"] == "s" && first.get("playing").is_some(), "{first}");
        app.write_all(b"{\"cmd\":\"toggle\"}\n").unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let again = lines.map_while(Result::ok).take_while(|_| Instant::now() < until).any(|l| l.contains("\"t\":\"s\""));
        assert!(again, "closed after a command");
        // Without it.
        assert_eq!(heard(port, "{\"cmd\":\"toggle\"}\n"), None);
        assert_eq!(heard(port, &format!("\r\nPOST / HTTP/1.1\r\n\r\n{{\"auth\":\"{read}\"}}\n")), None);
    }

    /// No more than so many at once, however many ask; one that never says its token is
    /// closed in time, and those let in all hear the same feed, a late one from the start.
    #[test]
    fn no_more_than_so_many_are_connected() {
        let (at, token) = feed();
        let begun = Instant::now();
        let silent: Vec<TcpStream> = (0..MOST_CLIENTS).map(|_| TcpStream::connect(at).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(heard(at, &format!("{{\"auth\":\"{token}\"}}\n")), None, "one more than may be");
        for mut c in silent {
            c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            assert!(!matches!(c.read(&mut [0; 8]), Ok(n) if n > 0), "told something before its token");
        }
        assert!(begun.elapsed() >= AUTH_WITHIN && begun.elapsed() < AUTH_WITHIN * 4, "{:?}", begun.elapsed());
        std::thread::sleep(Duration::from_millis(200));
        let mut inside: Vec<BufReader<TcpStream>> = Vec::new();
        for n in 0..MOST_CLIENTS {
            let mut c = TcpStream::connect(at).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            c.write_all(format!("{{\"auth\":\"{token}\"}}\n").as_bytes()).unwrap();
            let mut c = BufReader::new(c);
            let mut said = String::new();
            c.read_line(&mut said).unwrap();
            assert!(said.contains("\"t\":\"s\""), "number {n} heard {said:?} first");
            inside.push(c);
        }
        assert_eq!(heard(at, &format!("{{\"auth\":\"{token}\"}}\n")), None, "one more than may be");
        // Those gone make room again.
        drop(inside);
        let until = Instant::now() + Duration::from_secs(10);
        while heard(at, &format!("{{\"auth\":\"{token}\"}}\n")).is_none() {
            assert!(Instant::now() < until, "no room though all left");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// A second noobify gets in by the token file, and tries again when it is closed on.
    #[test]
    fn a_second_noobify_is_let_in_by_the_file() {
        let (at, token) = feed();
        let file = crate::store::test_run().join("feed-second-token");
        std::fs::write(&file, "stale").unwrap();
        assert_eq!(ask_to_show(at, &file), None, "a token of another run");
        std::fs::write(&file, &token).unwrap();
        // (Let in; the tests have no window to draw.)
        assert_eq!(ask_to_show(at, &file), Some(false));
    }
}
