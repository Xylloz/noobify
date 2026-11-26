//! "Listening to" on the listener's Discord profile, when they switch it on in
//! Settings, as Spotify's is: the song in the member list, its cover, its progress,
//! links to the song and the artist, and Join, which plays the same song from the same
//! moment in a friend's noobify (listening along). Discord's desktop app takes it over a
//! local pipe (its RPC): a handshake naming noobify's Discord application, then the
//! song as an activity, which Discord counts down from its start and end times by
//! itself. So this only speaks when the song changes, pauses or jumps, and holds no
//! more than one small connection.

use crate::Locked;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Mutex;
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
fn discord_running() -> bool {
    (0..10).any(|i| {
        let name: Vec<u16> = format!(r"\\.\pipe\discord-ipc-{i}").encode_utf16().chain([0]).collect();
        unsafe { windows_sys::Win32::System::Pipes::WaitNamedPipeW(name.as_ptr(), 1) != 0 }
    })
}

/// Whether Discord is running (and so noobify's status can show), for Settings to say.
pub static LINKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this build can show it (it has noobify's Discord application).
pub fn available() -> bool {
    !APP_ID.is_empty()
}

/// Starts the thread (once, from `remote::serve`). It only holds a connection while
/// a song shows, as Spotify does: Discord shows an app that is connected with nothing
/// to say as "Playing noobify", so a pause, the setting off, or nothing playing closes
/// it. A friend's Join still arrives: Discord opens noobify for it (`wake`).
pub fn start() {
    if !available() {
        return;
    }
    if crate::args::all().any(|a| a == "--discord") {
        wake();
    }
    std::thread::spawn(|| {
        let mut pipe: Option<Pipe> = None;
        let mut next_try = Instant::now();
        // What Discord was last told: the song, when it started and the party's size
        // and room, or nothing.
        let mut told: Option<(String, i64, usize, crate::along::Room)> = None;
        // Whether Discord shows anything of ours that would have to be cleared.
        let mut shown = false;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // Listening along shows the listener in their friend's party, setting or no:
            // joining asked for it.
            let on = crate::config::load().discord || crate::along::following().is_some();
            let now = crate::remote::state();
            // A song on its way changes nothing yet: the last stays up until it plays.
            // (The listening party isn't told from here: it hears from the player itself, so
            // a Discord that stops answering can't hold it up. See `along::share_playing`.)
            if now["loading"] == true && told.is_some() {
                continue;
            }
            let playing = on && now["playing"] == true && now["track"].is_object();
            let woken = {
                let mut wake = WAKE.lock().unwrap_or_else(|e| e.into_inner());
                if wake.is_some_and(|until| Instant::now() > until) {
                    *wake = None;
                }
                wake.is_some()
            };
            if !playing && !woken {
                if let Some(mut p) = pipe.take() {
                    let _ = send(&mut p, &json!(null));
                    (told, shown) = (None, false);
                }
                LINKED.store(discord_running(), std::sync::atomic::Ordering::Relaxed);
                continue;
            }
            LINKED.store(pipe.is_some(), std::sync::atomic::Ordering::Relaxed);
            if pipe.is_none() {
                if Instant::now() < next_try {
                    continue;
                }
                pipe = connect();
                (told, shown) = (None, false);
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
            let start = crate::now_secs() as i64 * 1000 - now["position_ms"].as_i64().unwrap_or(0);
            let song = now["track"]["uri"].as_str().unwrap_or_default().to_owned();
            let (size, room) = (crate::along::party_size(), crate::along::room());
            // A song carries on as told while its start stays put; a seek moves it.
            let same = match (&told, playing) {
                (Some((uri, at, n, r)), true) => *uri == song && (at - start).abs() < 3000 && *n == size && *r == room,
                (None, false) => !shown,
                _ => false,
            };
            if same {
                continue;
            }
            match send(p, &activity(playing.then_some((&now["track"], start)))) {
                Ok(()) => (told, shown) = (playing.then_some((song, start, size, room)), playing),
                Err(e) => {
                    log::info!("discord: lost the connection ({e})");
                    pipe = None;
                }
            }
        }
    });
}

/// The link that invites a friend to the listener's party: the song playing's "Play on
/// noobify" page with the room's door, where "Ask to listen along" knocks for them (the
/// host lets them in). `None` while nothing plays that a friend's noobify could, as the
/// page is the song's.
///
/// (Discord's own invite, the Join an early listen-along sent with the room's token in
/// its secret, would go out from here too: `SEND_ACTIVITY_JOIN_INVITE` to a friend
/// picked in Discord. Discord takes buttons or Join on a status, not both, and the
/// buttons won; its Ask to Join still reaches the host, see `along::asked_on_discord`.)
pub fn invite_link() -> Option<String> {
    let player = crate::remote::player()?;
    let t = player.state.locked().current().cloned()?;
    let door = crate::along::room().door;
    Some(play_url(&t.uri, &t.name, &t.artists, Some(&door))).filter(|u| u.starts_with(&crate::along::site()) && u.contains(&door))
}

/// Discord's pipe, each read and write on it waited for a few seconds at most: a Discord
/// that stops answering (busy, updating, hung) is let go and looked for again later,
/// rather than holding this thread, and with it the status, for good. (Overlapped I/O:
/// a plain read on a pipe can't be given up on, and holds up any write on it as well.)
struct Pipe {
    file: std::fs::File,
    /// Set when what was asked of the pipe is done.
    event: windows_sys::Win32::Foundation::HANDLE,
}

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
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut ov = self.overlapped();
        let began = unsafe { windows_sys::Win32::Storage::FileSystem::ReadFile(self.handle(), buf.as_mut_ptr(), buf.len().min(u32::MAX as usize) as u32, std::ptr::null_mut(), &mut ov) };
        self.finish(&mut ov, began)
    }
}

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

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.event) };
    }
}

/// Reads what Discord sent by itself since last time (a friend's Join), without
/// waiting when it sent nothing.
fn waiting(p: &mut Pipe) -> std::io::Result<()> {
    loop {
        let mut ready = 0u32;
        let ok = unsafe { windows_sys::Win32::System::Pipes::PeekNamedPipe(p.handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut ready, std::ptr::null_mut()) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        if ready < 8 {
            return Ok(());
        }
        let (op, body) = read_frame(p)?;
        heard(p, op, &body)?;
    }
}

/// Tells Windows how Discord starts noobify when a friend clicks Join and noobify is
/// not running (as Discord's own SDK does): a link kind of its own, "discord-<app>".
fn register_launch() {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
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

/// Listens along with the friend whose Join was clicked (on a noobify from before the
/// Listen along button, whose status carried Join): the secret is "3", the room's door
/// and its token; just the song came from the oldest. (A "2" and the room alone, from
/// those between, whose room let in anyone who knew of it, is no longer followed: the
/// relay no longer opens such a room.)
fn join(secret: &str) {
    if let Some((door, token)) = secret.strip_prefix("3\t").and_then(|r| r.split_once('\t')) {
        log::info!("discord: listening along");
        crate::along::follow(crate::along::Room { door: door.trim().to_owned(), token: token.trim().to_owned() });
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
    std::thread::spawn(move || {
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
    (0..10).find_map(|i| {
        let mut p = Pipe::open(&format!(r"\\.\pipe\discord-ipc-{i}")).ok()?;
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
    // Discord wants 2 to 128 characters in each line.
    let line = |s: &str| {
        let s: String = s.chars().take(128).collect();
        if s.chars().count() < 2 { format!("{s:<2}") } else { s }
    };
    let artists = artists_of(t);
    let name = t["name"].as_str().unwrap_or("Unknown");
    // The song's page asks to listen along too, at the room's door.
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
            "small_text": party.as_ref().map_or("Listen along on noobify".into(), |p| format!("Join the listening party ({p})")),
            "small_url": Some(&song).filter(|u| fits(u) && u.starts_with(&crate::along::site())).cloned().unwrap_or_else(|| format!("{}/get", crate::along::site())),
        },
        // Everyone listening along shows in the party (a friend of a friend joins the
        // same room).
        "party": {"id": crate::along::party_id(&crate::along::room().door), "size": [size, 10]},
        // Two buttons under the song, seen by everyone but the listener: listen along
        // (in noobify, or the page offering it), and the song where it lives, for a
        // friend who just wants to hear it. Discord takes buttons or Join, not both:
        // the button does what Join did, through the song's page.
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
        a["assets"]["large_text"] = json!(line(&format!("In a listening party ({p}){album}")));
    }
    // A button whose link Discord won't take would lose the whole status.
    if let Some(b) = a["buttons"].as_array_mut() {
        b.retain(|b| b["url"].as_str().is_some_and(|u| u.starts_with("https://") && u.len() <= 512));
    }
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
