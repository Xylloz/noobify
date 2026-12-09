//! noobify on the listener's Discord profile, when they switch it on in Settings. While a
//! song plays, "Listening to" it, as Spotify's is: the song in the member list, its
//! cover, its progress, links to the song and the artist, and a button to listen along
//! in a friend's noobify. With nothing playing, "Playing noobify", one of these at most:
//! in a listening party (paused, or picking the next song), or hosting one alone, with a
//! button to join it; or else browsing music (or digging) while the listener is looking
//! around noobify, never saying what at. Nothing at all otherwise.
//!
//! Discord's desktop app takes it over a local pipe (its RPC): a handshake naming
//! noobify's Discord application, then the status as an activity, which Discord counts
//! up (and a song's down) from its times by itself. So this only speaks when what it
//! shows changes, and holds no more than one small connection, only while something
//! shows.

use crate::Locked;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// noobify's application on Discord: its name is what the profile says it is playing,
/// and its icon sits beside the song's cover. Not a secret; it only names the app.
const APP_ID: &str = "1573427918020026541";

/// Join secrets Discord handed over (a friend clicked Join), waiting to be played.
static JOINS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The host's answers to Discord's Ask to Join, to send: the asking user's id, and
/// whether they are let in.
static ANSWERS: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

/// Answers a friend's Ask to Join on Discord: lets them in to listen along, or not.
pub fn answer(user: &str, yes: bool) {
    ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).push((user.to_owned(), yes));
    wake();
}

/// Until when to hold a connection with nothing to show: Discord started noobify
/// (or a second one) for a friend's Join, which it hands over once noobify connects.
static WAKE: Mutex<Option<Instant>> = Mutex::new(None);

/// Discord asked for noobify (`--discord`, which the link Discord opens adds): connect
/// for a minute to take the Join it has waiting.
pub fn wake() {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + Duration::from_secs(60));
}

/// Whether Discord is running on this PC: its pipe is there to connect to (asked
/// without connecting).
#[cfg(windows)]
fn discord_running() -> bool {
    pipes().iter().any(|name| {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        unsafe { windows_sys::Win32::System::Pipes::WaitNamedPipeW(name.as_ptr(), 1) != 0 }
    })
}

/// Whether Discord is running on this computer: one of its sockets is there to connect
/// to (asked without connecting; one a Discord that quit left behind refuses later).
#[cfg(not(windows))]
fn discord_running() -> bool {
    use std::os::unix::fs::FileTypeExt;
    pipes().iter().any(|name| std::fs::metadata(name).is_ok_and(|m| m.file_type().is_socket()))
}

/// The pipes Discord may be listening on: its ten, or a test's stand-in for it alone
/// (see `faked`).
#[cfg(windows)]
fn pipes() -> Vec<String> {
    match fake_pipe() {
        Some(name) => vec![name],
        None => (0..10).map(|i| format!(r"\\.\pipe\discord-ipc-{i}")).collect(),
    }
}

/// The sockets Discord may be listening on: its ten in each folder it may keep them in
/// (see `socket_dirs`), or a test's stand-in for it alone (see `faked`).
#[cfg(not(windows))]
fn pipes() -> Vec<String> {
    match fake_pipe() {
        Some(name) => vec![name],
        None => sockets(&socket_dirs(|name| std::env::var(name).ok())),
    }
}

/// Discord's ten sockets in each of `dirs`, a folder's ten before the next folder's.
#[cfg(any(not(windows), test))]
fn sockets(dirs: &[String]) -> Vec<String> {
    dirs.iter().flat_map(|dir| (0..10).map(move |i| format!("{dir}/discord-ipc-{i}"))).collect()
}

/// The folders Discord keeps its socket in, the likeliest first, given the environment
/// (`var`): the session's own folder (`XDG_RUNTIME_DIR`, Linux), there under the names
/// its Flatpak and Snap packages use, then the temporary folder (`TMPDIR`, where macOS
/// keeps it; `TMP`, `TEMP`), and `/tmp` when none of those is set.
#[cfg(any(not(windows), test))]
fn socket_dirs(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    let mut add = |dir: String| {
        let dir = if dir.len() > 1 { dir.trim_end_matches('/').to_owned() } else { dir };
        if dir.starts_with('/') && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    if let Some(run) = var("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        add(run.clone());
        let run = run.trim_end_matches('/');
        add(format!("{run}/app/com.discordapp.Discord"));
        add(format!("{run}/snap.discord"));
    }
    for name in ["TMPDIR", "TMP", "TEMP"] {
        if let Some(dir) = var(name).filter(|d| !d.is_empty()) {
            add(dir);
        }
    }
    add("/tmp".into());
    dirs
}

/// A test's stand-in for Discord (scripts/fake-discord.mjs): the pipe it listens on,
/// `NOOBIFY_DISCORD_PIPE` (a developer build only, see `args::var`), named
/// `\\.\pipe\noobify-…` so it is never Discord's own.
#[cfg(windows)]
fn fake_pipe() -> Option<String> {
    crate::args::var("NOOBIFY_DISCORD_PIPE").filter(|p| p.starts_with(r"\\.\pipe\noobify-"))
}

/// A test's stand-in for Discord: the socket it listens on, `NOOBIFY_DISCORD_PIPE` (a
/// developer build only, see `args::var`), a full path whose file is named `noobify-…`
/// so it is never Discord's own.
#[cfg(not(windows))]
fn fake_pipe() -> Option<String> {
    crate::args::var("NOOBIFY_DISCORD_PIPE").filter(|p| fake_socket(p))
}

/// Whether `path` may be a test's stand-in for Discord's socket (see `fake_pipe`).
#[cfg(any(not(windows), test))]
fn fake_socket(path: &str) -> bool {
    path.starts_with('/') && path.rsplit('/').next().is_some_and(|file| file.starts_with("noobify-"))
}

/// Whether this run talks to a test's stand-in for Discord rather than Discord: a test
/// run (`--offscreen`) does then, which otherwise never reaches Discord.
pub fn faked() -> bool {
    fake_pipe().is_some()
}

/// Whether Discord is running (and so noobify's status can show), for Settings to say.
pub static LINKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this build can show it (it has noobify's Discord application).
pub fn available() -> bool {
    !APP_ID.is_empty()
}

/// Starts the thread (once, from `remote::serve`). It only holds a connection while
/// something shows (see `Showing`): Discord shows an app that is connected with nothing
/// to say as "Playing noobify" anyway, so nothing to show, or the setting off, closes
/// it. A friend's Join still arrives: Discord opens noobify for it (`wake`).
pub fn start() {
    if !available() {
        return;
    }
    if crate::args::all().any(|a| a == "--discord") {
        wake();
    }
    crate::pool::spawn(|| {
        let mut pipe: Option<Pipe> = None;
        let mut next_try = Instant::now();
        // What Discord was last told, or nothing yet on this connection.
        let mut told: Option<Told> = None;
        // What shows now, and since when (ms since 1970): Discord counts up from it.
        let mut since: Option<(std::mem::Discriminant<Showing>, i64)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let cfg = crate::config::load();
            // Listening along shows the listener in their friend's party, setting or no:
            // joining asked for it.
            let following = crate::along::following().is_some();
            let on = status_on(cfg.discord, following, crate::net::working_offline());
            let now = crate::remote::state();
            // A song on its way changes nothing yet: the last stays up until it plays.
            // (The listening party isn't told from here: it hears from the player itself, so
            // a Discord that stops answering can't hold it up. See `along::share_playing`.)
            if now["loading"] == true && told.is_some() {
                continue;
            }
            let song_on = now["track"].is_object();
            let looking = browsing(cfg.discord && cfg.discord_browsing, crate::attention::in_sight(), page(), idle());
            let seen = Seen { playing: now["playing"] == true && song_on, paused: now["playing"] != true && now["ended"] != true && song_on, size: crate::along::party_size(), following, started: crate::along::started(), browsing: looking };
            let showing = if on { showing(&seen) } else { Showing::Nothing };
            let kind = std::mem::discriminant(&showing);
            if since.is_none_or(|(k, _)| k != kind) {
                since = Some((kind, crate::now_secs() as i64 * 1000));
            }
            let woken = {
                let mut wake = WAKE.lock().unwrap_or_else(|e| e.into_inner());
                if wake.is_some_and(|until| Instant::now() > until) {
                    *wake = None;
                }
                wake.is_some()
            };
            if showing == Showing::Nothing && !woken {
                if let Some(mut p) = pipe.take() {
                    let _ = send(&mut p, &json!(null));
                    told = None;
                }
                LINKED.store(discord_running(), Ordering::Relaxed);
                continue;
            }
            LINKED.store(pipe.is_some(), Ordering::Relaxed);
            if pipe.is_none() {
                if Instant::now() < next_try {
                    continue;
                }
                pipe = connect();
                told = None;
                let Some(p) = pipe.as_mut() else {
                    // Discord isn't running; look again in a while.
                    next_try = Instant::now() + Duration::from_secs(15);
                    continue;
                };
                register_launch();
                if frame(p, 1, &json!({"cmd": "SUBSCRIBE", "evt": "ACTIVITY_JOIN", "nonce": "join"})).and_then(|()| reply(p)).is_err() {
                    pipe = None;
                    continue;
                }
                // A friend's Ask to Join, for the host to accept in noobify. (Not every
                // Discord sends these to apps; it is no loss when one says no.)
                let _ = frame(p, 1, &json!({"cmd": "SUBSCRIBE", "evt": "ACTIVITY_JOIN_REQUEST", "nonce": "asks"})).and_then(|()| reply(p));
            }
            let p = pipe.as_mut().unwrap();
            if let Err(e) = waiting(p) {
                log::info!("discord: lost the connection ({e})");
                pipe = None;
                continue;
            }
            let joins = std::mem::take(&mut *JOINS.lock().unwrap_or_else(|e| e.into_inner()));
            for secret in joins {
                *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                join(&secret);
            }
            let answers = std::mem::take(&mut *ANSWERS.lock().unwrap_or_else(|e| e.into_inner()));
            for (user, yes) in answers {
                let cmd = if yes { "SEND_ACTIVITY_JOIN_INVITE" } else { "CLOSE_ACTIVITY_REQUEST" };
                let said = frame(p, 1, &json!({"cmd": cmd, "args": {"user_id": user}, "nonce": format!("answer-{user}")})).and_then(|()| reply(p));
                log::info!("discord: {cmd}: {}", said.map(|v| v["evt"].to_string()).unwrap_or_else(|e| e.to_string()));
            }
            let room = crate::along::room();
            let tell = match showing {
                Showing::Song => {
                    let start = crate::now_secs() as i64 * 1000 - now["position_ms"].as_i64().unwrap_or(0);
                    Told::Song(now["track"]["uri"].as_str().unwrap_or_default().to_owned(), start, seen.size, room)
                }
                other => Told::Idle(idle_activity(other, since.map_or(0, |(_, at)| at), &room.door, crate::along::room_name().as_deref())),
            };
            // (A fresh connection shows nothing of ours: nothing to clear.)
            if told.as_ref().map_or(tell == Told::Idle(Value::Null), |t| t.same(&tell)) {
                continue;
            }
            let activity = match &tell {
                Told::Song(_, start, ..) => activity(Some((&now["track"], *start))),
                Told::Idle(a) => a.clone(),
            };
            match send(p, &activity) {
                Ok(()) => told = Some(tell),
                Err(e) => {
                    log::info!("discord: lost the connection ({e})");
                    pipe = None;
                }
            }
        }
    });
}

/// Whether the status shows anything: the setting on, or listening along (joining asked
/// for it); never while "Work offline" is on, which keeps what is played on this PC.
/// (Cleared then, and back as it was once it's turned off.)
fn status_on(setting: bool, following: bool, working_offline: bool) -> bool {
    (setting || following) && !working_offline
}

/// What Discord was told: a song (its uri, when it started, the party's size and
/// room), or the status with nothing
/// playing as it was sent (`Null`: cleared).
#[derive(PartialEq, Debug)]
enum Told {
    Song(String, i64, usize, crate::along::Room),
    Idle(Value),
}

impl Told {
    /// Whether telling `other` would change nothing. A song carries on as told while its
    /// start stays put; a seek moves it.
    fn same(&self, other: &Told) -> bool {
        match (self, other) {
            (Told::Song(uri, at, n, r), Told::Song(uri2, start, n2, r2)) => uri == uri2 && (at - start).abs() < 3000 && n == n2 && r == r2,
            _ => self == other,
        }
    }
}

/// What the status shows: one at a time, the first that holds.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Showing {
    /// A song plays: "Listening to" it (`activity`).
    Song,
    /// In a listening party with someone else in it (as its host or not), nothing
    /// playing just now: paused, or between songs.
    Party { size: usize, paused: bool },
    /// Alone in a party this noobify opened, nothing playing.
    Hosting,
    /// Looking around noobify: digging (the Dig page or a crate), or anywhere else.
    Browsing { digging: bool },
    Nothing,
}

/// What `showing` goes by.
struct Seen {
    /// A song plays.
    playing: bool,
    /// A song is on, paused.
    paused: bool,
    /// How many are in the room (`along::party_size`).
    size: usize,
    /// Listening along in a friend's room.
    following: bool,
    /// This noobify holds a party it started, or one friends are in (`along::started`).
    started: bool,
    /// `browsing`'s answer.
    browsing: Option<bool>,
}

fn showing(s: &Seen) -> Showing {
    if s.playing {
        Showing::Song
    } else if s.size > 1 {
        Showing::Party { size: s.size.min(10), paused: s.paused }
    } else if s.started && !s.following {
        Showing::Hosting
    } else if let Some(digging) = s.browsing.filter(|_| !s.following && !s.started) {
        Showing::Browsing { digging }
    } else {
        Showing::Nothing
    }
}

/// How long the listener may leave noobify untouched and still be browsing it.
const IDLE: Duration = Duration::from_secs(5 * 60);

/// Whether the listener is browsing noobify, and if so whether digging (`Some(true)`):
/// the setting on, the window out where it is seen, a page in it (not the mini player),
/// and touched within `IDLE`. (Nothing playing and no party are `showing`'s to say.)
fn browsing(on: bool, in_sight: bool, page: Option<bool>, idle: Option<Duration>) -> Option<bool> {
    (on && in_sight && idle.is_some_and(|i| i < IDLE)).then_some(page).flatten()
}

/// The page the window shows, as it last drew: 0 none to browse (the mini player, or
/// signing in), 1 a page, 2 Dig or a crate.
static PAGE: AtomicU8 = AtomicU8::new(0);

/// When the listener last touched noobify's window (moved over it, clicked, typed).
static TOUCHED: Mutex<Option<Instant>> = Mutex::new(None);

/// The window says what it shows, with each frame: `None` nothing to browse, else
/// whether it is Dig or a crate.
pub fn on_page(digging: Option<bool>) {
    PAGE.store(digging.map_or(0, |d| 1 + d as u8), Ordering::Relaxed);
}

/// The listener touched noobify's window.
pub fn touched() {
    *TOUCHED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

fn page() -> Option<bool> {
    match PAGE.load(Ordering::Relaxed) {
        0 => None,
        n => Some(n == 2),
    }
}

/// How long since the listener last touched the window (`None`: not since it opened).
fn idle() -> Option<Duration> {
    TOUCHED.lock().unwrap_or_else(|e| e.into_inner()).map(|at| at.elapsed())
}

/// The party's name in a line: "a listening party" (`article` "a" or "the"), or its
/// own name once rooms have one (`along::room_name`).
fn party_called(article: &str, name: Option<&str>) -> String {
    name.map_or_else(|| format!("{article} listening party"), str::to_owned)
}

/// The page that asks to join the party at `door`, with no song: "Play on noobify"'s
/// for the room alone.
fn party_url(door: &str) -> String {
    format!("{}/play?d={door}", crate::along::site())
}

/// "Playing noobify", with nothing playing: what `showing` says, counting up from
/// `since`. A party's says how full it is and has a button to join it, a party this
/// noobify hosts as any other (never Discord's own Join: see `activity_with`); browsing
/// says nothing of what is browsed. (`Null` for a song or nothing, which aren't this.)
fn idle_activity(showing: Showing, since: i64, door: &str, name: Option<&str>) -> Value {
    let get = format!("{}/get", crate::along::site());
    let party = |size: usize, details: String, state: Option<&str>| {
        let link = party_url(door);
        let mut a = json!({
            "type": 0,
            "details": line(&details),
            "timestamps": {"start": since},
            "assets": {"large_image": LOGO, "large_text": "noobify", "large_url": link},
            "party": {"id": crate::along::party_id(door), "size": [size, 10]},
            "buttons": [{"label": format!("Join party ({size}/10)"), "url": link}],
        });
        if let Some(state) = state {
            a["state"] = json!(state);
        }
        a
    };
    let mut a = match showing {
        Showing::Party { size, paused } => party(size, format!("In {} ({size}/10)", party_called("a", name)), Some(if paused { "Paused" } else { "Picking the next song" })),
        Showing::Hosting => party(1, format!("Hosting {} (1/10)", party_called("a", name)), None),
        Showing::Browsing { digging } => json!({
            "type": 0,
            "details": if digging { "Digging for new music" } else { "Browsing music" },
            "timestamps": {"start": since},
            "assets": {"large_image": LOGO, "large_text": "noobify", "large_url": get},
            "buttons": [{"label": "Get noobify", "url": get}],
        }),
        Showing::Song | Showing::Nothing => Value::Null,
    };
    buttons_discord_takes(&mut a);
    a
}

/// Leaves a status only the buttons whose links Discord takes: over https, of 512
/// characters at most. One it won't take would lose the whole status, and so would
/// buttons that are none at all: with none left, the status says nothing of buttons.
fn buttons_discord_takes(activity: &mut Value) {
    // (Asked for, never made: a status that is nothing, or has none, stays as it is.)
    let Some(b) = activity.get_mut("buttons").and_then(Value::as_array_mut) else { return };
    b.retain(|b| b["url"].as_str().is_some_and(|u| u.starts_with("https://") && u.len() <= 512));
    if b.is_empty()
        && let Some(a) = activity.as_object_mut()
    {
        a.remove("buttons");
    }
}

/// A line as Discord takes it: 2 to 128 characters.
fn line(s: &str) -> String {
    let s: String = s.chars().take(128).collect();
    if s.chars().count() < 2 { format!("{s:<2}") } else { s }
}

/// The link that invites a friend to the listener's party: the party's own page
/// (`<site>/p/<door>`), which shows what it plays now and opens noobify there to join.
/// The host's carries its party's pass (`?k=`, see `along::invite_pass`), which lets
/// whoever has it straight in while the party says so; a listener's has none, and the
/// host is asked. (`None` before the player is.)
pub fn invite_link() -> Option<String> {
    crate::remote::player()?;
    Some(party_link(&crate::along::room().door, crate::along::invite_pass().as_deref()))
}

/// A party's own page, at `door`, with its pass when there is one.
fn party_link(door: &str, pass: Option<&str>) -> String {
    let pass = pass.map(|p| format!("?k={p}")).unwrap_or_default();
    format!("{}/p/{door}{pass}", crate::along::site())
}

/// Discord's pipe, each read and write on it waited for a few seconds at most: a Discord
/// that stops answering (busy, updating, hung) is let go and looked for again later,
/// rather than holding this thread, and with it the status, for good. (Overlapped I/O:
/// a plain read on a pipe can't be given up on, and holds up any write on it as well.)
#[cfg(windows)]
struct Pipe {
    file: std::fs::File,
    /// Set when what was asked of the pipe is done.
    event: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Pipe {
    /// How long Discord has to take or give each part of a message, in ms.
    const WAIT: u32 = 5000;

    fn open(name: &str) -> std::io::Result<Pipe> {
        use std::os::windows::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new().read(true).write(true).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED).open(name)?;
        let event = unsafe { windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Pipe { file, event })
    }

    fn handle(&self) -> windows_sys::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        self.file.as_raw_handle() as _
    }

    fn overlapped(&self) -> windows_sys::Win32::System::IO::OVERLAPPED {
        let mut ov: windows_sys::Win32::System::IO::OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.event;
        ov
    }

    /// Waits for the read or write `ov` began (`began`, what starting it returned): how
    /// much it moved, or why not. One that takes too long is called off, and waited for
    /// until it is (its buffer and `ov` are in use until then).
    fn finish(&self, ov: &mut windows_sys::Win32::System::IO::OVERLAPPED, began: windows_sys::core::BOOL) -> std::io::Result<usize> {
        use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, ERROR_MORE_DATA, GetLastError, WAIT_TIMEOUT};
        use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx};
        if began == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
            return Err(std::io::Error::last_os_error());
        }
        let mut moved = 0u32;
        if unsafe { GetOverlappedResultEx(self.handle(), ov, &mut moved, Self::WAIT, 0) } != 0 {
            return Ok(moved as usize);
        }
        match unsafe { GetLastError() } {
            ERROR_MORE_DATA => Ok(moved as usize),
            WAIT_TIMEOUT => {
                unsafe {
                    CancelIoEx(self.handle(), ov);
                    GetOverlappedResult(self.handle(), ov, &mut moved, 1);
                }
                Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "Discord stopped answering"))
            }
            _ => Err(std::io::Error::last_os_error()),
        }
    }

    /// How much Discord has sent that is not read yet, without waiting for more.
    fn ready(&mut self) -> std::io::Result<usize> {
        let mut ready = 0u32;
        let ok = unsafe { windows_sys::Win32::System::Pipes::PeekNamedPipe(self.handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut ready, std::ptr::null_mut()) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(ready as usize)
    }
}

#[cfg(windows)]
impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut ov = self.overlapped();
        let began = unsafe { windows_sys::Win32::Storage::FileSystem::ReadFile(self.handle(), buf.as_mut_ptr(), buf.len().min(u32::MAX as usize) as u32, std::ptr::null_mut(), &mut ov) };
        self.finish(&mut ov, began)
    }
}

#[cfg(windows)]
impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut ov = self.overlapped();
        let began = unsafe { windows_sys::Win32::Storage::FileSystem::WriteFile(self.handle(), buf.as_ptr(), buf.len().min(u32::MAX as usize) as u32, std::ptr::null_mut(), &mut ov) };
        self.finish(&mut ov, began)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.event) };
    }
}

/// Discord's socket (macOS, Linux), each read and write on it waited for a few seconds
/// at most, as on Windows: a Discord that stops answering is let go and looked for
/// again later.
#[cfg(not(windows))]
struct Pipe {
    stream: std::os::unix::net::UnixStream,
    /// What Discord sent that `ready` took off the socket to count, read first.
    held: Vec<u8>,
}

/// The most `ready` holds of what Discord sent before it is read: a frame's head and
/// the largest body `read_frame` takes.
#[cfg(not(windows))]
const HELD_MOST: usize = (1 << 20) + 8;

#[cfg(not(windows))]
impl Pipe {
    /// How long Discord has to take or give each part of a message.
    const WAIT: Duration = Duration::from_millis(5000);

    fn open(name: &str) -> std::io::Result<Pipe> {
        let stream = std::os::unix::net::UnixStream::connect(name)?;
        stream.set_read_timeout(Some(Self::WAIT))?;
        stream.set_write_timeout(Some(Self::WAIT))?;
        Ok(Pipe { stream, held: Vec::new() })
    }

    /// How much Discord has sent that is not read yet, without waiting for more. (What
    /// is there is taken off the socket and held for the next reads.)
    fn ready(&mut self) -> std::io::Result<usize> {
        self.stream.set_nonblocking(true)?;
        let mut buf = [0u8; 4096];
        let end = loop {
            // (No more is held than the largest frame read: the rest waits in the
            // socket.)
            if self.held.len() >= HELD_MOST {
                break Ok(());
            }
            match self.stream.read(&mut buf) {
                // (Discord closed it. What is held may still be a whole frame, and is
                // read first; less than a frame's head never will be one.)
                Ok(0) if self.held.len() < 8 => break Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(0) => break Ok(()),
                Ok(n) => self.held.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => break Err(e),
            }
        };
        self.stream.set_nonblocking(false)?;
        end.map(|_| self.held.len())
    }
}

#[cfg(not(windows))]
impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.held.is_empty() {
            let n = buf.len().min(self.held.len());
            buf[..n].copy_from_slice(&self.held[..n]);
            self.held.drain(..n);
            return Ok(n);
        }
        self.stream.read(buf).map_err(timed_out)
    }
}

#[cfg(not(windows))]
impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.write(buf).map_err(timed_out)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A socket's wait running out, said as the pipe on Windows says it.
#[cfg(not(windows))]
fn timed_out(e: std::io::Error) -> std::io::Error {
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => std::io::Error::new(std::io::ErrorKind::TimedOut, "Discord stopped answering"),
        _ => e,
    }
}

/// Reads what Discord sent by itself since last time (a friend's Join), without
/// waiting when it sent nothing.
fn waiting(p: &mut Pipe) -> std::io::Result<()> {
    loop {
        if p.ready()? < 8 {
            return Ok(());
        }
        let (op, body) = read_frame(p)?;
        heard(p, op, &body)?;
    }
}

/// Tells Windows how Discord starts noobify when a friend clicks Join and noobify is
/// not running (as Discord's own SDK does): a link kind of its own, "discord-<app>".
#[cfg(windows)]
fn register_launch() {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    // (A test's stand-in for Discord launches nothing: the PC's own setting is left be.)
    if faked() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = format!(r"Software\Classes\discord-{APP_ID}");
    let set = |sub: &str, name: Option<&str>, value: &str| {
        let (sub, value) = (wide(sub), wide(value));
        let name = name.map(wide);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) };
    };
    set(&key, None, &format!("URL:Run game {APP_ID} protocol"));
    set(&key, Some("URL Protocol"), "");
    set(&format!(r"{key}\DefaultIcon"), None, &exe.display().to_string());
    set(&format!(r"{key}\shell\open\command"), None, &format!("\"{}\" --discord", exe.display()));
}

/// (macOS: the app's Info.plist says that `discord-<app>` links are its own
/// (scripts/package-macos.sh), which is how Discord starts it there; the link arrives
/// as an event, see `link::hear`.)
#[cfg(target_os = "macos")]
fn register_launch() {}

/// Tells the desktop how Discord starts noobify (Linux), as Discord's own SDK does
/// there: a desktop entry, not shown in the menu, that opens `discord-<app>` links.
#[cfg(all(unix, not(target_os = "macos")))]
fn register_launch() {
    // (A test's stand-in for Discord launches nothing: the desktop's own setting is left be.)
    if faked() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mime = format!("x-scheme-handler/discord-{APP_ID}");
    let entry = crate::link::desktop::Entry { name: "noobify (Discord)", exe: &exe, args: "--discord", mime: &mime, icon: "noobify", shown: false };
    crate::link::desktop::install(&format!("discord-{APP_ID}.desktop"), &entry);
}

/// Listens along with the friend whose Join was clicked (or whose invite was, in a DM):
/// the secret of a party they host is its door and its invite link's pass (see
/// `along::read_join_secret`: an older host's), and this noobify knocks with them, let in at once while the
/// party lets its link in straight. A noobify from before the Listen along button, whose
/// status carried Join too, said "3", the room's door and its token; just the song came
/// from the oldest. (A "2" and the room alone, from those between, whose room let in
/// anyone who knew of it, is no longer followed: the relay no longer opens such a room.)
fn join(secret: &str) {
    if let Some((door, pass)) = crate::along::read_join_secret(secret) {
        log::info!("discord: joining a party");
        crate::along::knock(&door, "", &pass);
        return;
    }
    if let Some((door, token)) = secret.strip_prefix("3\t").and_then(|r| r.split_once('\t')) {
        log::info!("discord: listening along");
        crate::along::join_room(crate::along::Room { door: door.trim().to_owned(), token: token.trim().to_owned() });
        return;
    }
    if secret.starts_with("2\t") {
        log::info!("discord: a Join from a noobify too old to listen along with");
        return;
    }
    let parts: Vec<&str> = secret.split('\t').collect();
    let [_, start, uri, dur, name, artists, ..] = parts[..] else { return };
    let (Ok(start), Some(player)) = (start.parse::<i64>(), crate::remote::player()) else { return };
    let track = crate::api::Track { uri: uri.to_owned(), name: name.to_owned(), artists: artists.to_owned(), duration_ms: dur.parse().unwrap_or(0), ..Default::default() };
    log::info!("discord: listening along to {} by {}", track.name, track.artists);
    let uri = uri.to_owned();
    crate::pool::spawn(move || {
        player.play_tracks(vec![track], 0);
        // Once it plays, to where the friend is now.
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(250));
            let s = player.state.locked();
            let ready = s.current().is_some_and(|t| t.uri == uri) && !s.loading;
            drop(s);
            if ready {
                let at = crate::now_secs() as i64 * 1000 - start;
                if at > 0 {
                    player.seek(at as u32);
                }
                break;
            }
        }
    });
}

/// Discord's pipe, after the handshake, if Discord is running.
fn connect() -> Option<Pipe> {
    pipes().into_iter().find_map(|name| {
        let mut p = Pipe::open(&name).ok()?;
        frame(&mut p, 0, &json!({"v": 1, "client_id": APP_ID})).ok()?;
        // (READY comes as an event, which `reply` would pass over.)
        let (_, ready) = read_frame(&mut p).ok()?;
        if ready["evt"] != "READY" {
            return None;
        }
        Some(p)
    })
}

/// The song as Discord's activity, or `None` to clear it.
fn activity(song: Option<(&Value, i64)>) -> Value {
    activity_with(song, crate::along::party_size())
}

/// `activity`, with this many in the party (1: alone).
fn activity_with(song: Option<(&Value, i64)>, size: usize) -> Value {
    let Some((t, start)) = song else {
        return json!(null);
    };
    let artists = artists_of(t);
    let name = t["name"].as_str().unwrap_or("Unknown");
    // The song's page asks to listen along too, at the room's door (never with the
    // party's pass: the status is anyone's to see).
    let song = play_url(t["uri"].as_str().unwrap_or_default(), name, &artists, Some(&crate::along::room().door));
    let search = |q: &str| format!("https://www.youtube.com/results?search_query={}", crate::api::encode(q));
    // In a listening party (anyone else in the room), every part of the status that
    // takes words says so, with how full it is: the listening card shows no party size
    // of its own, and the party is what brings a friend in.
    let size = size.min(10);
    let party = (size > 1).then(|| format!("{size}/10"));
    // Discord refuses a whole status for one link or picture over 256 characters.
    let fits = |u: &String| u.len() <= 256;
    let mut a = json!({
        "type": 2,
        // As Spotify's does, the member list says the song ("Listening to Redbone"),
        // not the app.
        "status_display_type": 2,
        "details": line(name),
        "details_url": Some(&song).filter(|u| fits(u)),
        "state": line(&artists),
        "timestamps": {"start": start},
        // noobify's logo sits on the cover, as Spotify's does on theirs.
        // Every part of the status leads to listening along (the song's page asks, and
        // offers noobify to a friend without it); the logo says so, and the button.
        "assets": {
            "large_url": Some(&song).filter(|u| fits(u)),
            "small_image": LOGO,
            "small_text": party.as_ref().map_or("Listen along on noobify".into(), |p| format!("Join {} ({p})", party_called("the", crate::along::room_name().as_deref()))),
            "small_url": Some(&song).filter(|u| fits(u) && u.starts_with(&crate::along::site())).cloned().unwrap_or_else(|| format!("{}/get", crate::along::site())),
        },
        // Everyone listening along shows in the party (a friend of a friend joins the
        // same room).
        "party": {"id": crate::along::party_id(&crate::along::room().door), "size": [size, 10]},
        // Two buttons under the song, seen by everyone but the listener: listen along
        // (in noobify, or the page offering it), and the song where it lives, for a
        // friend who just wants to hear it. Discord takes buttons or its own Join, not
        // both, and its Join does nothing for a friend without noobify: so never Join,
        // hosting or not. (A Join an older noobify's status still has is taken: `join`.)
        "buttons": [
            {"label": party.as_ref().map_or("Listen along".into(), |p| format!("Join party ({p})")), "url": song.clone()},
            {"label": listen_on(t["uri"].as_str().unwrap_or_default()), "url": song_url(t["uri"].as_str().unwrap_or_default(), name, &artists)},
        ],
    });
    // The line under the artists: the album, as Spotify's says, when it is more than
    // the song's own name again (a single's album, or YouTube's "YouTube").
    if let Some(album) = t["album"].as_str().filter(|a| a.chars().count() >= 2 && *a != "YouTube" && !a.eq_ignore_ascii_case(name)) {
        a["assets"]["large_text"] = json!(line(album));
    }
    if let Some(p) = &party {
        let album = a["assets"]["large_text"].as_str().map(|al| format!(" \u{b7} {al}")).unwrap_or_default();
        a["assets"]["large_text"] = json!(line(&format!("In {} ({p}){album}", party_called("a", crate::along::room_name().as_deref()))));
    }
    // A button whose link Discord won't take would lose the whole status.
    buttons_discord_takes(&mut a);
    if let Some(url) = Some(search(&artists)).filter(|u| !artists.is_empty() && fits(u)) {
        a["state_url"] = json!(url);
    }
    if let Some(ms) = t["duration_ms"].as_i64().filter(|ms| *ms > 0) {
        a["timestamps"]["end"] = json!(start + ms);
    }
    if let Some(art) = t["art"].as_str().filter(|u| u.starts_with("https://") && u.len() <= 256) {
        a["assets"]["large_image"] = json!(art);
    }
    a
}

/// The second button's words: where the song itself plays.
fn listen_on(uri: &str) -> &'static str {
    match uri.split(':').next().unwrap_or_default() {
        "youtube" => "Listen on YouTube",
        "spotify" => "Listen on Spotify",
        "soundcloud" => "Listen on SoundCloud",
        "deezer" => "Listen on Deezer",
        // A file on this PC: the nearest is a search for it.
        _ => "Find it on YouTube",
    }
}

/// The song itself on the web: its video on YouTube when it is one, or else the
/// song's page on Spotify or Deezer; or failing those, a YouTube search for it.
/// noobify's logo.
const LOGO: &str = "https://raw.githubusercontent.com/Xylloz/noobify-releases/main/brand/noobify.png";

/// The song's artists as one line, however the player gave them (one string, or a list).
fn artists_of(t: &Value) -> String {
    match &t["artists"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

/// Where the song's title and cover lead, as Spotify's open the song in Spotify: the
/// "Play on noobify" page, which plays it in a friend's noobify (or offers noobify,
/// and the song on the web). A song only on this PC goes to the web as before.
fn play_url(uri: &str, name: &str, artist: &str, door: Option<&str>) -> String {
    let playable = ["youtube:", "soundcloud:", "spotify:track:", "deezer:"].iter().any(|p| uri.starts_with(p)) && uri.len() <= 64;
    if !playable {
        return song_url(uri, name, artist);
    }
    // Within Discord's 256 characters: the title and artists shortened if need be.
    let door = door.map(|d| format!("&d={d}")).unwrap_or_default();
    let base = format!("{}/play?u={}{door}", crate::along::site(), crate::api::encode(uri));
    let (mut name, mut artist): (Vec<char>, Vec<char>) = (name.chars().collect(), artist.chars().collect());
    loop {
        let url = format!("{base}&t={}&a={}", crate::api::encode(&name.iter().collect::<String>()), crate::api::encode(&artist.iter().collect::<String>()));
        if url.len() <= 256 || (name.len() <= 8 && artist.is_empty()) {
            return url;
        }
        if artist.len() > name.len() / 2 { artist.pop() } else { name.pop() };
    }
}

fn song_url(uri: &str, name: &str, artist: &str) -> String {
    if let Some(id) = uri.strip_prefix("youtube:").filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
        return format!("https://www.youtube.com/watch?v={id}");
    }
    if let Some(id) = uri.strip_prefix("spotify:track:") {
        return format!("https://open.spotify.com/track/{id}");
    }
    if let Some(id) = uri.strip_prefix("deezer:").filter(|id| id.chars().all(|c| c.is_ascii_digit())) {
        return format!("https://www.deezer.com/track/{id}");
    }
    // A SoundCloud song opens on SoundCloud: its page, or a search there for it.
    if uri.starts_with("soundcloud:") {
        return crate::youtube::sound_link(uri).unwrap_or_else(|| format!("https://soundcloud.com/search/sounds?q={}", crate::api::encode(&format!("{artist} {name}"))));
    }
    format!("https://www.youtube.com/results?search_query={}", crate::api::encode(&format!("{artist} {name}")))
}

fn send(p: &mut Pipe, activity: &Value) -> std::io::Result<()> {
    let nonce = format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    frame(p, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": activity}, "nonce": nonce}))?;
    let answer = reply(p)?;
    if answer["evt"] == "ERROR" && !activity.is_null() {
        // Refused (a field Discord won't take): the song plainly, rather than Discord's
        // bare "Playing noobify" for the whole song.
        log::info!("discord: refused ({}), showing the song plainly", answer["data"]["message"]);
        let mut plain = activity.clone();
        for (at, field) in [("", "details_url"), ("", "state_url"), ("", "buttons"), ("assets", "large_url"), ("assets", "large_image"), ("assets", "small_url")] {
            let place = if at.is_empty() { &mut plain } else { &mut plain[at] };
            if let Some(o) = place.as_object_mut() {
                o.remove(field);
            }
        }
        let nonce = format!("{nonce}p");
        frame(p, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": plain}, "nonce": nonce}))?;
        let answer = reply(p)?;
        if answer["evt"] == "ERROR" {
            log::info!("discord: refused again ({})", answer["data"]["message"]);
        }
    }
    Ok(())
}

/// One message: its kind, its length and its JSON.
fn frame(p: &mut Pipe, op: u32, body: &Value) -> std::io::Result<()> {
    let body = body.to_string();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend(op.to_le_bytes());
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body.as_bytes());
    p.write_all(&out)
}

/// The answer to what was just sent. Anything Discord sends by itself on the way
/// (a Join, a ping) is dealt with and passed over.
fn reply(p: &mut Pipe) -> std::io::Result<Value> {
    loop {
        let (op, body) = read_frame(p)?;
        if !heard(p, op, &body)? {
            return Ok(body);
        }
    }
}

/// One message from Discord: its kind and its JSON.
fn read_frame(p: &mut Pipe) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    p.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[0..4].try_into().unwrap());
    let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    let mut body = vec![0u8; len.min(1 << 20)];
    p.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// Deals with a message Discord sent by itself: true when it was one (a friend's
/// Join is kept for the thread; a ping is answered; a goodbye ends the connection).
fn heard(p: &mut Pipe, op: u32, body: &Value) -> std::io::Result<bool> {
    match op {
        2 => Err(std::io::Error::other(format!("Discord closed it: {}", body["message"]))),
        3 => frame(p, 4, body).map(|()| true),
        _ if body["cmd"] == "DISPATCH" => {
            if body["evt"] == "ACTIVITY_JOIN" {
                if let Some(secret) = body["data"]["secret"].as_str() {
                    JOINS.lock().unwrap_or_else(|e| e.into_inner()).push(secret.to_owned());
                }
            }
            if body["evt"] == "ACTIVITY_JOIN_REQUEST" {
                let user = &body["data"]["user"];
                if let Some(id) = user["id"].as_str() {
                    let name = user["global_name"].as_str().or(user["username"].as_str()).unwrap_or("Someone on Discord");
                    crate::along::asked_on_discord(id, name);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::{Seen, Showing, browsing, idle_activity, showing, status_on};
    use std::time::Duration;

    /// Where Discord's socket is looked for off Windows: Linux's session folder first
    /// (and under it the names the Flatpak and Snap packages use), then the temporary
    /// folder, where macOS keeps it, and `/tmp` last; each folder once.
    #[test]
    fn discords_socket_is_looked_for_where_each_system_keeps_it() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string());
        // Linux.
        assert_eq!(super::socket_dirs(env(&[("XDG_RUNTIME_DIR", "/run/user/1000")])), ["/run/user/1000", "/run/user/1000/app/com.discordapp.Discord", "/run/user/1000/snap.discord", "/tmp"]);
        // macOS: its own temporary folder (written with a slash at the end).
        assert_eq!(super::socket_dirs(env(&[("TMPDIR", "/var/folders/ab/T/")])), ["/var/folders/ab/T", "/tmp"]);
        // Nothing set, set empty, set to somewhere that isn't a full path, or twice the same.
        assert_eq!(super::socket_dirs(env(&[])), ["/tmp"]);
        assert_eq!(super::socket_dirs(env(&[("XDG_RUNTIME_DIR", ""), ("TMPDIR", "tmp"), ("TMP", "/tmp/"), ("TEMP", "/tmp")])), ["/tmp"]);
        // A folder's ten sockets, 0 to 9, before the next folder's.
        let all = super::sockets(&["/a".to_owned(), "/b".to_owned()]);
        assert_eq!(all.len(), 20);
        assert_eq!((all[0].as_str(), all[9].as_str(), all[10].as_str(), all[19].as_str()), ("/a/discord-ipc-0", "/a/discord-ipc-9", "/b/discord-ipc-0", "/b/discord-ipc-9"));
    }

    /// A test's stand-in for Discord is only ever a socket named as noobify's own, at a
    /// full path: never Discord's.
    #[test]
    fn a_stand_in_socket_is_never_discords_own() {
        assert!(super::fake_socket("/tmp/noobify-e2e-1"));
        assert!(!super::fake_socket("/tmp/discord-ipc-0"));
        assert!(!super::fake_socket("/tmp/noobify-x/discord-ipc-0"));
        assert!(!super::fake_socket("noobify-e2e-1"));
        assert!(!super::fake_socket(""));
    }

    /// Discord's socket (macOS, Linux): a message is written and read whole, what
    /// Discord sent by itself is counted without waiting (and without losing it), and
    /// a Discord that closed is noticed.
    #[cfg(unix)]
    #[test]
    fn the_socket_carries_frames_and_counts_what_waits() {
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!("noobify-test-discord-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("noobify-sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let mut p = super::Pipe::open(path.to_str().unwrap()).unwrap();
        let (mut far, _) = listener.accept().unwrap();
        // Nothing sent: nothing waits, and asking doesn't hold the thread.
        assert_eq!(p.ready().unwrap(), 0);
        // A frame out, as Discord reads it.
        super::frame(&mut p, 1, &serde_json::json!({"cmd": "X"})).unwrap();
        let mut head = [0u8; 8];
        far.read_exact(&mut head).unwrap();
        assert_eq!(u32::from_le_bytes(head[0..4].try_into().unwrap()), 1);
        let mut body = vec![0u8; u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize];
        far.read_exact(&mut body).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["cmd"], "X");
        // Two frames in: counted whole, then read one after the other.
        let json = br#"{"evt":"A"}"#;
        let mut one = Vec::new();
        one.extend(1u32.to_le_bytes());
        one.extend((json.len() as u32).to_le_bytes());
        one.extend(json);
        far.write_all(&one).unwrap();
        far.write_all(&one).unwrap();
        let mut waited = 0;
        while p.ready().unwrap() < one.len() * 2 {
            waited += 1;
            assert!(waited < 500, "what Discord sent never arrived");
            std::thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..2 {
            let (op, body) = super::read_frame(&mut p).unwrap();
            assert_eq!((op, body["evt"].as_str()), (1, Some("A")));
        }
        assert_eq!(p.ready().unwrap(), 0);
        // Discord gone: said, rather than waited on.
        drop(far);
        let mut waited = 0;
        while p.ready().is_ok() {
            waited += 1;
            assert!(waited < 500, "a closed socket was never noticed");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Gone part way through a frame's head: noticed all the same, not waited on
        // for the rest of it.
        let path = dir.join("noobify-sock-2");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let mut p = super::Pipe::open(path.to_str().unwrap()).unwrap();
        let (mut far, _) = listener.accept().unwrap();
        far.write_all(&[1, 0, 0]).unwrap();
        drop(far);
        let mut waited = 0;
        while p.ready().is_ok() {
            waited += 1;
            assert!(waited < 500, "a socket closed inside a frame was never noticed");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Far more sent than a frame may be: held up to the limit, the rest left.
        let path = dir.join("noobify-sock-3");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let mut p = super::Pipe::open(path.to_str().unwrap()).unwrap();
        let (mut far, _) = listener.accept().unwrap();
        let flood = std::thread::spawn(move || {
            let _ = far.write_all(&vec![0u8; super::HELD_MOST * 3]);
        });
        let mut waited = 0;
        while p.ready().unwrap() < super::HELD_MOST {
            waited += 1;
            assert!(waited < 500, "what was sent never arrived");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(p.ready().unwrap() < super::HELD_MOST + 4096);
        drop(p);
        flood.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Work offline" pauses the status, whatever else would show it.
    #[test]
    fn working_offline_pauses_the_status() {
        assert!(status_on(true, false, false) && status_on(false, true, false));
        assert!(!status_on(true, false, true) && !status_on(false, true, true) && !status_on(true, true, true));
        assert!(!status_on(false, false, false));
    }

    const DOOR: &str = "abcdefghij0123456789";

    fn seen() -> Seen {
        Seen { playing: false, paused: false, size: 1, following: false, started: false, browsing: None }
    }

    #[test]
    fn one_status_at_a_time_the_first_that_holds() {
        // A song plays: listening, party or not, browsing or not.
        assert_eq!(showing(&Seen { playing: true, size: 4, started: true, browsing: Some(true), ..seen() }), Showing::Song);
        // A party with friends in it, nothing playing: as host or listening along.
        assert_eq!(showing(&Seen { size: 3, started: true, paused: true, browsing: Some(false), ..seen() }), Showing::Party { size: 3, paused: true });
        assert_eq!(showing(&Seen { size: 2, following: true, ..seen() }), Showing::Party { size: 2, paused: false });
        assert_eq!(showing(&Seen { size: 14, ..seen() }), Showing::Party { size: 10, paused: false });
        // A party opened, no one in it yet.
        assert_eq!(showing(&Seen { started: true, browsing: Some(true), ..seen() }), Showing::Hosting);
        // Browsing only outside any party.
        assert_eq!(showing(&Seen { browsing: Some(true), ..seen() }), Showing::Browsing { digging: true });
        assert_eq!(showing(&Seen { browsing: Some(false), paused: true, ..seen() }), Showing::Browsing { digging: false });
        assert_eq!(showing(&Seen { browsing: Some(false), following: true, ..seen() }), Showing::Nothing);
        assert_eq!(showing(&seen()), Showing::Nothing);
    }

    #[test]
    fn browsing_only_while_looking_around_noobify() {
        let now = Some(Duration::from_secs(20));
        assert_eq!(browsing(true, true, Some(false), now), Some(false));
        assert_eq!(browsing(true, true, Some(true), now), Some(true));
        // The setting off, the window minimized or hidden, or the mini player (no page).
        assert_eq!(browsing(false, true, Some(false), now), None);
        assert_eq!(browsing(true, false, Some(false), now), None);
        assert_eq!(browsing(true, true, None, now), None);
        // Untouched for five minutes, or never.
        assert_eq!(browsing(true, true, Some(false), Some(Duration::from_secs(4 * 60 + 59))), Some(false));
        assert_eq!(browsing(true, true, Some(false), Some(Duration::from_secs(5 * 60))), None);
        assert_eq!(browsing(true, true, Some(false), None), None);
    }

    #[test]
    fn a_party_between_songs_is_playing_noobify_with_a_way_in() {
        let link = format!("{}/play?d={DOOR}", crate::along::site());
        let a = idle_activity(Showing::Party { size: 3, paused: false }, 5000, DOOR, None);
        assert_eq!(a["type"], 0);
        assert_eq!(a["details"], "In a listening party (3/10)");
        assert_eq!(a["state"], "Picking the next song");
        assert_eq!(a["timestamps"]["start"], 5000);
        assert!(a["timestamps"]["end"].is_null());
        assert_eq!(a["assets"]["large_image"], super::LOGO);
        assert_eq!(a["party"]["id"], crate::along::party_id(DOOR));
        assert_eq!(a["party"]["size"], serde_json::json!([3, 10]));
        assert_eq!(a["buttons"], serde_json::json!([{"label": "Join party (3/10)", "url": link}]));
        assert_eq!(idle_activity(Showing::Party { size: 3, paused: true }, 5000, DOOR, None)["state"], "Paused");
        // A named room says its name.
        assert_eq!(idle_activity(Showing::Party { size: 2, paused: false }, 0, DOOR, Some("Friday mix"))["details"], "In Friday mix (2/10)");
        // Alone in one's own.
        let h = idle_activity(Showing::Hosting, 7000, DOOR, None);
        assert_eq!(h["type"], 0);
        assert_eq!(h["details"], "Hosting a listening party (1/10)");
        assert!(h["state"].is_null());
        assert_eq!(h["party"]["size"], serde_json::json!([1, 10]));
        assert_eq!(h["buttons"], serde_json::json!([{"label": "Join party (1/10)", "url": link}]));
        assert_eq!(h["timestamps"]["start"], 7000);
    }

    #[test]
    fn browsing_never_says_what() {
        let get = format!("{}/get", crate::along::site());
        let b = idle_activity(Showing::Browsing { digging: false }, 9000, DOOR, Some("Friday mix"));
        assert_eq!(b["type"], 0);
        assert_eq!(b["details"], "Browsing music");
        assert_eq!(b["timestamps"]["start"], 9000);
        assert_eq!(b["buttons"], serde_json::json!([{"label": "Get noobify", "url": get}]));
        // No party, no room, no state line: nothing of who or what.
        assert!(b["party"].is_null() && b["state"].is_null());
        assert!(!b.to_string().contains(DOOR) && !b.to_string().contains("Friday"));
        assert_eq!(idle_activity(Showing::Browsing { digging: true }, 0, DOOR, None)["details"], "Digging for new music");
        assert!(idle_activity(Showing::Nothing, 0, DOOR, None).is_null());
    }

    #[test]
    fn told_again_only_when_it_changes() {
        use super::Told;
        let room = crate::along::room();
        let song = Told::Song("youtube:a".into(), 10_000, 1, room.clone());
        assert!(song.same(&Told::Song("youtube:a".into(), 11_500, 1, room.clone())));
        assert!(!song.same(&Told::Song("youtube:a".into(), 20_000, 1, room.clone())));
        assert!(!song.same(&Told::Song("youtube:a".into(), 10_000, 2, room)));
        let party = |paused| Told::Idle(idle_activity(Showing::Party { size: 2, paused }, 0, DOOR, None));
        assert!(party(false).same(&party(false)));
        assert!(!party(false).same(&party(true)));
        assert!(!song.same(&party(false)));
    }

    /// A button whose link Discord won't take (not https, or over 512 characters) is
    /// left out, with a song and between songs alike: between songs it was sent as it
    /// was. The buttons Discord takes stay as they were, in their order.
    #[test]
    fn a_button_discord_wont_take_is_left_out_with_a_song_and_without() {
        use serde_json::json;
        let long = format!("https://noobify.xyz/play?d={}", "d".repeat(500));
        assert!(long.len() > 512);
        let most = format!("https://noobify.xyz/{}", "d".repeat(512 - 20));
        assert_eq!(most.len(), 512);
        // What both go through.
        let mut a = json!({"buttons": [{"label": "One", "url": "http://noobify.xyz/get"}, {"label": "Two", "url": long.clone()}, {"label": "Three", "url": most}, {"label": "Four"}, {"label": "Five", "url": "noobify://play"}, {"label": "Six", "url": "https://noobify.xyz/get"}]});
        super::buttons_discord_takes(&mut a);
        assert_eq!(a["buttons"], json!([{"label": "Three", "url": most}, {"label": "Six", "url": "https://noobify.xyz/get"}]));
        let mut none = json!({"type": 0});
        super::buttons_discord_takes(&mut none);
        assert_eq!(none, json!({"type": 0}));
        // None of them taken: no buttons at all, rather than an empty list of them.
        let mut all = json!({"type": 0, "buttons": [{"label": "One", "url": "http://noobify.xyz/get"}, {"label": "Two", "url": long}]});
        super::buttons_discord_takes(&mut all);
        assert_eq!(all, json!({"type": 0}));
        let mut nothing = serde_json::Value::Null;
        super::buttons_discord_takes(&mut nothing);
        assert!(nothing.is_null());
        // Between songs: a door that makes the link too long gives no button…
        let door = "d".repeat(520);
        for showing in [Showing::Party { size: 3, paused: false }, Showing::Hosting] {
            let a = idle_activity(showing, 0, &door, None);
            assert!(super::party_url(&door).len() > 512);
            assert!(a.get("buttons").is_none(), "a button over 512 characters was sent, or an empty list of buttons");
            assert_eq!(a["type"], 0);
        }
        // …and one Discord takes is there as it was.
        let a = idle_activity(Showing::Party { size: 3, paused: false }, 0, DOOR, None);
        assert_eq!(a["buttons"], json!([{"label": "Join party (3/10)", "url": super::party_url(DOOR)}]));
        let b = idle_activity(Showing::Browsing { digging: false }, 0, DOOR, None);
        assert_eq!(b["buttons"], json!([{"label": "Get noobify", "url": format!("{}/get", crate::along::site())}]));
        // (Every link between songs is the relay's: over http, as a relay of this PC's
        // own is, none of them is a button.)
        for showing in [Showing::Party { size: 2, paused: true }, Showing::Hosting, Showing::Browsing { digging: true }] {
            let a = idle_activity(showing, 0, DOOR, None);
            let urls: Vec<&str> = a["buttons"].as_array().into_iter().flatten().filter_map(|b| b["url"].as_str()).collect();
            assert_eq!(urls.is_empty(), !crate::along::site().starts_with("https://"));
            assert!(urls.iter().all(|u| u.starts_with("https://") && u.len() <= 512));
        }
        // With a song, as before: a file of this PC's with a name that makes the search
        // for it too long has neither button…
        let t = json!({"uri": "local:abc", "name": "n".repeat(600), "artists": "Childish Gambino", "duration_ms": 1000});
        assert!(super::song_url("local:abc", &"n".repeat(600), "Childish Gambino").len() > 512);
        assert!(super::activity_with(Some((&t, 0)), 1).get("buttons").is_none(), "a button over 512 characters was sent, or an empty list of buttons");
        // …and a song whose links Discord takes has both, in their order.
        let t = json!({"uri": "youtube:abc_-1", "name": "Redbone", "artists": "Childish Gambino", "duration_ms": 1000});
        let a = super::activity_with(Some((&t, 0)), 1);
        assert_eq!(a["buttons"].as_array().map(Vec::len), Some(2));
        assert_eq!((&a["buttons"][0]["label"], &a["buttons"][1]["label"]), (&json!("Listen along"), &json!("Listen on YouTube")));
        assert!(a["buttons"].as_array().unwrap().iter().all(|b| b["url"].as_str().is_some_and(|u| u.starts_with("https://") && u.len() <= 512)));
    }

    #[test]
    fn a_party_this_noobify_hosts_keeps_its_buttons_and_has_no_join_of_discord_s() {
        // Discord takes buttons or its own Join, not both, and its Join has nothing for a
        // friend without noobify: the buttons lead to the page that lets a friend with
        // noobify knock and offers it to one without. So a host's status is as anyone's.
        let t = serde_json::json!({"uri": "youtube:abc_-1", "name": "Redbone", "artists": "Childish Gambino", "duration_ms": 1000});
        for size in [1, 3] {
            let a = super::activity_with(Some((&t, 0)), size);
            assert!(a["secrets"].is_null());
            assert_eq!(a["buttons"].as_array().map(Vec::len), Some(2));
            assert_eq!(a["buttons"][0]["url"], a["details_url"]);
            assert_eq!(a["party"]["size"], serde_json::json!([size, 10]));
        }
        // Between songs, and alone in a party it hosts, the same: one button, to the party.
        for showing in [super::Showing::Party { size: 2, paused: false }, super::Showing::Hosting] {
            let a = super::idle_activity(showing, 0, DOOR, None);
            assert!(a["secrets"].is_null());
            assert_eq!(a["buttons"][0]["url"], super::party_url(DOOR));
        }
    }

    #[test]
    fn the_invite_link_is_the_party_s_page_with_its_pass() {
        assert_eq!(super::party_link(DOOR, Some("pass0123456789abcdefghij")), format!("{}/p/{DOOR}?k=pass0123456789abcdefghij", crate::along::site()));
        assert_eq!(super::party_link(DOOR, None), format!("{}/p/{DOOR}", crate::along::site()));
        // What a link pasted in noobify reads back.
        assert_eq!(crate::along::party_link(&super::party_link(DOOR, Some("pass0123456789abcdefghij"))), Some((DOOR.to_owned(), "pass0123456789abcdefghij".to_owned())));
    }

    #[test]
    fn a_party_says_so_and_how_full_it_is() {
        let t = serde_json::json!({"uri": "youtube:abc_-1", "name": "Redbone", "artists": "Childish Gambino", "album": "Awaken, My Love!", "duration_ms": 1000});
        let a = super::activity_with(Some((&t, 0)), 3);
        assert_eq!(a["assets"]["large_text"], "In a listening party (3/10) \u{b7} Awaken, My Love!");
        assert_eq!(a["assets"]["small_text"], "Join the listening party (3/10)");
        assert_eq!(a["buttons"][0]["label"], "Join party (3/10)");
        assert_eq!(a["party"]["size"], serde_json::json!([3, 10]));
        let alone = super::activity_with(Some((&t, 0)), 1);
        assert_eq!(alone["assets"]["large_text"], "Awaken, My Love!");
        assert_eq!(alone["buttons"][0]["label"], "Listen along");
    }

    #[test]
    fn a_song_becomes_a_listening_activity() {
        let t = serde_json::json!({"name": "X", "artists": ["A", "B"], "album": "LP", "art": "https://i.scdn.co/image/1", "duration_ms": 200000});
        let a = super::activity(Some((&t, 1000)));
        assert_eq!(a["type"], 2);
        assert_eq!(a["details"], "X ");
        assert_eq!(a["state"], "A, B");
        assert_eq!(a["timestamps"]["end"], 201000);
        assert_eq!(a["assets"]["large_image"], "https://i.scdn.co/image/1");
        assert_eq!(a["assets"]["large_text"], "LP");
        assert!(super::activity(None).is_null());
        // The song in the member list, each line a link, and the buttons.
        let yt = serde_json::json!({"uri": "youtube:abc_-1", "name": "Redbone", "artists": "Childish Gambino", "album": "YouTube", "duration_ms": 1000});
        let a = super::activity(Some((&yt, 0)));
        assert_eq!(a["status_display_type"], 2);
        // The artists as the player gives them (one string), not the album "YouTube".
        assert_eq!(a["state"], "Childish Gambino");
        // No album but "YouTube": no line for it.
        assert!(a["assets"]["large_text"].is_null());
        assert_eq!(a["buttons"][0]["label"], "Listen along");
        assert_eq!(a["buttons"][0]["url"], a["details_url"]);
        assert_eq!(a["buttons"][1]["label"], "Listen on YouTube");
        assert_eq!(a["buttons"][1]["url"], "https://www.youtube.com/watch?v=abc_-1");
        assert_eq!(a["assets"]["small_image"], super::LOGO);
        // The logo asks to listen along too, rather than leading to the downloads.
        assert_eq!(a["assets"]["small_url"], a["details_url"]);
        assert_eq!(a["details_url"], format!("{}/play?u=youtube%3Aabc_-1&d={}&t=Redbone&a=Childish%20Gambino", crate::along::site(), crate::along::room().door));
        assert_eq!(super::song_url("youtube:abc_-1", "Redbone", "Childish Gambino"), "https://www.youtube.com/watch?v=abc_-1");
        assert_eq!(a["state_url"], "https://www.youtube.com/results?search_query=Childish%20Gambino");
        // The party is the room's.
        let room = crate::along::room();
        assert_eq!(a["party"]["id"], crate::along::party_id(&room.door));
        assert_eq!(a["party"]["size"], serde_json::json!([1, 10]));
        // Nothing over Discord's 256 characters, which would lose the whole status.
        let many = serde_json::json!({"uri": "youtube:abc", "name": "X", "artists": "A ".repeat(200), "art": format!("https://x/{}", "y".repeat(300))});
        let a = super::activity(Some((&many, 0)));
        assert!(a["state_url"].is_null() && a["assets"]["large_image"].is_null());
        assert!(a["details_url"].as_str().unwrap().len() <= 256);
        assert_eq!(super::song_url("file:C:/x.mp3", "X", "A"), "https://www.youtube.com/results?search_query=A%20X");
        assert_eq!(super::song_url("soundcloud:0", "X", "A"), "https://soundcloud.com/search/sounds?q=A%20X");
    }

    /// The logo as a picture for Discord (the badge on a song's cover, and the app's
    /// icon in the Developer Portal): `NOOB_OUT=<path.png> cargo test discord_logo -- --ignored`.
    #[test]
    #[ignore]
    fn discord_logo() {
        let size = 512;
        let rgba = crate::logo::draw(crate::logo::ACCENT, crate::logo::ACCENT2, crate::logo::INK, size);
        image::RgbaImage::from_raw(size as u32, size as u32, rgba).unwrap().save(std::env::var("NOOB_OUT").unwrap()).unwrap();
    }

    /// Against the Discord app running on this PC: `cargo test discord_live -- --ignored`.
    #[test]
    #[ignore]
    fn discord_live() {
        use serde_json::json;
        let mut p = super::connect().expect("Discord answers the handshake");
        let t = json!({"uri": "youtube:Kp7eSUU9oy8", "name": "Redbone", "artists": "Childish Gambino", "album": "Awaken, My Love!", "art": "https://e-cdns-images.dzcdn.net/images/cover/0e0f4b6d0e9a5f6b8f3e6b7e0b3f0b5e/500x500-000000-80-0-0.jpg", "duration_ms": 326000});
        let start = crate::now_secs() as i64 * 1000;
        super::frame(&mut p, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": super::activity(Some((&t, start)))}, "nonce": "1"})).unwrap();
        let answer = super::reply(&mut p).unwrap();
        println!("set: evt {} name {}\nkept: {}", answer["evt"], answer["data"]["name"], answer["data"]);
        assert_ne!(answer["evt"], "ERROR", "{answer}");
        // Discord keeps what makes it Spotify's equal: the song in the member list, the
        // links, and the buttons.
        for kept in ["status_display_type", "details_url", "state_url", "party", "buttons"] {
            assert!(!answer["data"][kept].is_null(), "Discord dropped {kept}");
        }
        std::thread::sleep(std::time::Duration::from_secs(6));
        super::send(&mut p, &super::activity(None)).unwrap();
        // Join events are taken without logging in to Discord.
        super::frame(&mut p, 1, &json!({"cmd": "SUBSCRIBE", "evt": "ACTIVITY_JOIN", "nonce": "3"})).unwrap();
        assert_eq!(super::reply(&mut p).unwrap()["data"]["evt"], "ACTIVITY_JOIN");
        super::send(&mut p, &super::activity(None)).unwrap();
    }
}
