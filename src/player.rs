//! Playback engine: a librespot session + player on a background runtime, with the
//! queue kept here so tracks keep advancing even when the window is not repainting.

use crate::api::{Album, Api, Card, Track};
use serde_json::json;
use crate::youtube;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::Metadata;
use librespot_playback::{
    audio_backend,
    config::{AudioFormat, PlayerConfig},
    mixer::{self, Mixer, MixerConfig},
    player::{Player, PlayerEvent, PlayerEventChannel},
};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Clone, Copy, PartialEq)]
pub enum Repeat {
    Off,
    All,
    Track,
}

pub struct State {
    pub queue: Vec<Track>,
    pub index: Option<usize>,
    pub playing: bool,
    pub loading: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub error: Option<String>,
    /// The queue ran out; pressing play starts the current track over.
    ended: bool,
    pos_ms: u32,
    pos_at: Instant,
    history: Vec<usize>,
    /// With shuffle on: the songs already chosen to come next, so they can be fetched early.
    planned: Vec<usize>,
    rng: u64,
}

impl State {
    pub fn current(&self) -> Option<&Track> {
        self.queue.get(self.index?)
    }

    pub fn position_ms(&self) -> u32 {
        let extra = if self.playing && !self.loading { self.pos_at.elapsed().as_millis() as u32 } else { 0 };
        // (A length of 0 means it is not known yet, not that the song is over.)
        let dur = self.current().map(|t| t.duration_ms).filter(|ms| *ms > 0).unwrap_or(u32::MAX);
        (self.pos_ms + extra).min(dur)
    }

    fn set_pos(&mut self, ms: u32) {
        self.pos_ms = ms;
        self.pos_at = Instant::now();
    }

    fn random(&mut self, n: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % n as u64) as usize
    }

    /// The index that would follow the current one in plain (unshuffled) order.
    fn linear_next(&self) -> Option<usize> {
        let next = self.index? + 1;
        if next < self.queue.len() {
            Some(next)
        } else if self.repeat == Repeat::All && !self.queue.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// The next `count` tracks in the order they will play. With shuffle on this
    /// settles that order, so what is fetched ahead is what actually plays.
    fn coming(&mut self, count: usize) -> Vec<Track> {
        let Some(cur) = self.index else { return Vec::new() };
        let len = self.queue.len();
        let order: Vec<usize> = if self.shuffle {
            let history = self.history.clone();
            self.planned.retain(|i| *i < len && *i != cur && !history.contains(i));
            let mut left: Vec<usize> = (0..len).filter(|i| *i != cur && !history.contains(i) && !self.planned.contains(i)).collect();
            while self.planned.len() < count && !left.is_empty() {
                let pick = self.random(left.len());
                self.planned.push(left.swap_remove(pick));
            }
            self.planned.iter().copied().take(count).collect()
        } else {
            (1..=count).map(|n| cur + n).map(|i| if self.repeat == Repeat::All && len > 0 { i % len } else { i }).filter(|i| *i < len && *i != cur).collect()
        };
        order.into_iter().map(|i| self.queue[i].clone()).collect()
    }

    /// Moves to the next track. `auto` is true when the current track ended by itself.
    fn advance(&mut self, auto: bool) -> bool {
        let Some(cur) = self.index else { return false };
        if auto && self.repeat == Repeat::Track {
            return true;
        }
        // Skipping a song soon after it starts says something about it; so does
        // hearing it to the end.
        let at = self.position_ms();
        if let Some(t) = self.queue.get(cur).filter(|_| auto || (1500..30_000).contains(&at)).cloned() {
            std::thread::spawn(move || crate::dig::heard_out(&t, !auto));
        }
        let next = if self.shuffle {
            self.history.push(cur);
            let mut left: Vec<usize> = (0..self.queue.len()).filter(|i| !self.history.contains(i)).collect();
            if left.is_empty() && self.repeat == Repeat::All {
                self.history.clear();
                left = (0..self.queue.len()).filter(|&i| i != cur || self.queue.len() == 1).collect();
            }
            self.planned.retain(|i| left.contains(i) && *i != cur);
            if !self.planned.is_empty() {
                Some(self.planned.remove(0))
            } else if left.is_empty() {
                None
            } else {
                Some(left[self.random(left.len())])
            }
        } else {
            self.linear_next()
        };
        match next {
            Some(i) => {
                self.index = Some(i);
                true
            }
            None => false,
        }
    }
}

enum Cmd {
    Connect,
    LoadCurrent,
    Play,
    Pause,
    Seek(u32),
    /// Ask Spotify for songs similar to this track, artist or album uri.
    Radio(String, std::sync::mpsc::Sender<Result<Vec<Track>, String>>),
    Artist(String, std::sync::mpsc::Sender<Result<Artist, String>>),
    Similar(String, Vec<(String, String)>, std::sync::mpsc::Sender<Result<Vec<Card>, String>>),
    Albums(Vec<String>, std::sync::mpsc::Sender<Result<Vec<Card>, String>>),
    Releases(String, usize, std::sync::mpsc::Sender<Result<Vec<Card>, String>>),
    Album(String, std::sync::mpsc::Sender<Result<Album, String>>),
    /// News from the YouTube playback with this number.
    Yt(u64, youtube::Event),
    /// The songs of a playlist, read through the playback session.
    Playlist(String, std::sync::mpsc::Sender<Result<Vec<Track>, String>>),
    /// The connected session, and the runtime it lives on.
    Session(std::sync::mpsc::Sender<Result<(Session, tokio::runtime::Handle), String>>),
    /// Swap this song's YouTube match for another version.
    Rematch(Track, Option<String>),
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// What the playback session knows of an artist.
#[derive(Default)]
pub struct Artist {
    pub name: String,
    /// The artist's own picture, at its largest.
    pub portrait: Option<String>,
    /// Spotify's own words about the artist, when it has any.
    pub about: String,
    /// The year the artist's work begins, when Spotify says.
    pub since: Option<u16>,
    pub top: Vec<Track>,
    /// The ids of the albums, the singles and EPs, the compilations, and the records
    /// of others this artist appears on, each in Spotify's order (see `listed`).
    pub groups: [Vec<String>; 4],
    /// Similar artists as (id, name), when Spotify lists them.
    pub related: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct PlayerHandle {
    pub state: Arc<Mutex<State>>,
    tx: UnboundedSender<Cmd>,
    mixer: Arc<dyn Mixer>,
    /// Bits of the volume as an `f32`, for YouTube playback.
    volume: Arc<AtomicU32>,
    /// See `Config::audio_from_youtube`.
    pub from_youtube: Arc<AtomicBool>,
}

impl PlayerHandle {
    /// Starts the engine thread and begins connecting to Spotify.
    pub fn start(offline: bool, api: Option<Api>, notify: Notify, volume: f32) -> Result<Self, String> {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64 | 1);
        let state = Arc::new(Mutex::new(State {
            queue: Vec::new(),
            index: None,
            playing: false,
            loading: false,
            shuffle: false,
            repeat: Repeat::Off,
            error: None,
            ended: false,
            pos_ms: 0,
            pos_at: Instant::now(),
            history: Vec::new(),
            planned: Vec::new(),
            rng: seed,
        }));
        let mixer = mixer::find(None).ok_or("No audio mixer available")?(MixerConfig::default())
            .map_err(|e| e.to_string())?;
        let (tx, rx) = unbounded_channel();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let volume_bits = Arc::new(AtomicU32::new(volume.to_bits()));
        let from_youtube = Arc::new(AtomicBool::new(crate::config::load().audio_from_youtube));
        let engine = Engine {
            from_youtube: from_youtube.clone(),
            tx: tx.clone(),
            volume: volume_bits.clone(),
            yt: None,
            yt_count: 0,
            api,
            remote: false,
            remote_started: false,
            remote_volume: None,
            remote_batch: Vec::new(),
            state: state.clone(),
            mixer: mixer.clone(),
            offline,
            notify,
            session: None,
            player: None,
            events: None,
        };
        std::thread::spawn(move || rt.block_on(engine.run(rx)));
        let handle = Self { state, tx, mixer, volume: volume_bits, from_youtube };
        handle.set_volume(volume);
        let _ = handle.tx.send(Cmd::Connect);
        crate::remote::serve(handle.clone());
        Ok(handle)
    }

    /// Replaces the queue and starts playing at `index`.
    pub fn play_tracks(&self, tracks: Vec<Track>, index: usize) {
        let mut s = self.state.lock().unwrap();
        s.queue = tracks;
        s.history.clear();
        s.planned.clear();
        s.index = Some(index);
        drop(s);
        let _ = self.tx.send(Cmd::LoadCurrent);
    }

    pub fn jump(&self, index: usize) {
        let mut s = self.state.lock().unwrap();
        if index < s.queue.len() {
            if let Some(cur) = s.index {
                s.history.push(cur);
            }
            s.index = Some(index);
            drop(s);
            let _ = self.tx.send(Cmd::LoadCurrent);
        }
    }

    /// Takes one upcoming song out of the queue.
    pub fn remove(&self, index: usize) {
        let mut s = self.state.lock().unwrap();
        if index >= s.queue.len() || s.index == Some(index) {
            return;
        }
        s.queue.remove(index);
        if let Some(cur) = s.index.filter(|cur| *cur > index) {
            s.index = Some(cur - 1);
        }
        let s = &mut *s;
        for list in [&mut s.history, &mut s.planned] {
            list.retain(|i| *i != index);
            list.iter_mut().filter(|i| **i > index).for_each(|i| *i -= 1);
        }
    }

    /// Drops everything after the current song.
    pub fn clear_upcoming(&self) {
        let mut s = self.state.lock().unwrap();
        let Some(cur) = s.index else { return };
        s.queue.truncate(cur + 1);
        s.history.retain(|i| *i <= cur);
        s.planned.clear();
    }

    /// Adds several songs to the end of the queue.
    pub fn enqueue_all(&self, tracks: Vec<Track>) {
        for t in tracks {
            self.enqueue(t, false);
        }
    }

    /// Inserts right after the current track, or appends to the end.
    pub fn enqueue(&self, track: Track, next: bool) {
        let mut s = self.state.lock().unwrap();
        let start_now = s.index.is_none();
        match s.index {
            Some(i) if next => {
                // Shift remembered shuffle history past the insertion point.
                for h in s.history.iter_mut().filter(|h| **h > i) {
                    *h += 1;
                }
                for h in s.planned.iter_mut().filter(|h| **h > i) {
                    *h += 1;
                }
                s.queue.insert(i + 1, track);
            }
            _ => s.queue.push(track),
        }
        if start_now {
            s.index = Some(s.queue.len() - 1);
            drop(s);
            let _ = self.tx.send(Cmd::LoadCurrent);
        }
    }

    pub fn toggle(&self) {
        let s = self.state.lock().unwrap();
        if s.index.is_none() {
            return;
        }
        let cmd = if s.ended { Cmd::LoadCurrent } else if s.playing { Cmd::Pause } else { Cmd::Play };
        let _ = self.tx.send(cmd);
    }

    pub fn next(&self) {
        if self.state.lock().unwrap().advance(false) {
            let _ = self.tx.send(Cmd::LoadCurrent);
        }
    }

    /// Restarts the track, or goes to the previous one when near the start.
    pub fn prev(&self) {
        let mut s = self.state.lock().unwrap();
        let Some(cur) = s.index else { return };
        if s.position_ms() > 3000 {
            drop(s);
            self.seek(0);
            return;
        }
        s.index = Some(if s.shuffle { s.history.pop().unwrap_or(cur) } else { cur.saturating_sub(1) });
        drop(s);
        let _ = self.tx.send(Cmd::LoadCurrent);
    }

    /// Lets the keyboard's (or headset's) media keys drive playback, whichever
    /// window is in front. `woke` is called after each key so the screen updates.
    #[cfg(windows)]
    pub fn media_keys(&self, woke: impl Fn() + Send + 'static) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
        let player = self.clone();
        std::thread::spawn(move || unsafe {
            // Hot keys belong to the thread that registers them, which then waits for them.
            for (id, key) in [(1, VK_MEDIA_PLAY_PAUSE), (2, VK_MEDIA_NEXT_TRACK), (3, VK_MEDIA_PREV_TRACK), (4, VK_MEDIA_STOP)] {
                RegisterHotKey(std::ptr::null_mut(), id, 0, key as u32);
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    match msg.wParam {
                        1 => player.toggle(),
                        2 => player.next(),
                        3 => player.prev(),
                        _ => {
                            if player.state.lock().unwrap().playing {
                                player.toggle();
                            }
                        }
                    }
                    woke();
                }
            }
        });
    }

    #[cfg(not(windows))]
    pub fn media_keys(&self, _woke: impl Fn() + Send + 'static) {}

    pub fn rematch(&self, track: Track, want: Option<String>) {
        let _ = self.tx.send(Cmd::Rematch(track, want));
    }

    pub fn seek(&self, ms: u32) {
        self.state.lock().unwrap().set_pos(ms);
        let _ = self.tx.send(Cmd::Seek(ms));
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    pub fn set_volume(&self, v: f32) {
        self.mixer.set_volume((v.clamp(0.0, 1.0) * u16::MAX as f32) as u16);
        self.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// Songs similar to `uri` (a track, artist or album). Blocks: call from a worker thread.
    /// A playlist's songs by way of the playback session. The Web API refuses this app
    /// the contents of playlists the user does not own; this does not. Blocks.
    pub fn playlist(&self, id: &str) -> Result<Vec<Track>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Playlist(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(60)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// Reads something through the playback session without holding the player up:
    /// `ask` runs beside it. Blocks: call from a worker thread.
    pub fn through<T, F: Future<Output = T>>(&self, ask: impl FnOnce(Session) -> F) -> Result<T, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Session(tx)).map_err(|e| e.to_string())?;
        let (session, runtime) = rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())??;
        Ok(runtime.block_on(ask(session)))
    }

    /// An artist: picture, most played songs, and which releases there are.
    pub fn artist(&self, id: &str) -> Result<Artist, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Artist(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// The artists listened to alongside this one (`named` is `Artist::related`).
    pub fn similar(&self, id: &str, named: Vec<(String, String)>) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Similar(id.to_owned(), named, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// The releases with these ids, in that order, each with its year and kind.
    pub fn albums(&self, ids: &[String]) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Albums(ids.to_vec(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    pub fn album(&self, id: &str) -> Result<Album, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Album(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// An artist's albums and singles, newest first, through the playback session.
    pub fn releases(&self, id: &str, most: usize) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Releases(id.to_owned(), most, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    pub fn radio(&self, uri: &str) -> Result<Vec<Track>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Radio(uri.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(25)).map_err(|_| "Spotify radio did not answer".to_owned())?
    }
}

/// Launches the official Spotify app, minimised. Returns whether something was started.
fn start_spotify_app() -> bool {
    use std::process::Command;
    let installed = std::env::var_os("APPDATA").map(|d| std::path::PathBuf::from(d).join("Spotify").join("Spotify.exe")).filter(|p| p.exists());
    match installed {
        Some(exe) => Command::new(exe).arg("--minimized").spawn().is_ok(),
        // Store installs and other systems: open the `spotify:` link instead.
        None if cfg!(windows) => Command::new("cmd").args(["/C", "start", "", "/min", "spotify:"]).spawn().is_ok(),
        None => false,
    }
}

struct Engine {
    from_youtube: Arc<AtomicBool>,
    tx: UnboundedSender<Cmd>,
    volume: Arc<AtomicU32>,
    /// The YouTube video playing now, with its number.
    yt: Option<(u64, youtube::Playback)>,
    yt_count: u64,
    api: Option<Api>,
    /// Spotify refused to stream to this app, so the official Spotify app does the
    /// playing and noobify drives it by remote control.
    remote: bool,
    /// The remote track has been seen playing (so "stopped at 0:00" means it finished).
    remote_started: bool,
    /// Volume last sent to the official app, in percent.
    remote_volume: Option<u32>,
    /// The songs handed to the official app in one go, so it moves from one to the
    /// next by itself with no gap.
    remote_batch: Vec<String>,
    state: Arc<Mutex<State>>,
    mixer: Arc<dyn Mixer>,
    /// Demo mode: never contact Spotify.
    offline: bool,
    notify: Notify,
    session: Option<Session>,
    player: Option<Arc<Player>>,
    events: Option<PlayerEventChannel>,
}

async fn next_event(events: &mut Option<PlayerEventChannel>) -> Option<PlayerEvent> {
    match events {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

impl Engine {
    async fn run(mut self, mut rx: UnboundedReceiver<Cmd>) {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    if !self.remote_poll().await {
                        continue;
                    }
                }
                cmd = rx.recv() => match cmd {
                    Some(cmd) => self.command(cmd).await,
                    None => break,
                },
                ev = next_event(&mut self.events) => match ev {
                    Some(ev) => self.event(ev),
                    None => {
                        self.events = None;
                        self.player = None;
                    }
                },
            }
            (self.notify)();
        }
    }

    fn fail(&self, msg: String) {
        let mut s = self.state.lock().unwrap();
        s.error = Some(msg);
        s.loading = false;
        s.playing = false;
    }

    /// Makes sure there is a live session and player, reconnecting if the old one dropped.
    async fn connect(&mut self) -> Result<Arc<Player>, String> {
        let alive = self.session.as_ref().is_some_and(|s| !s.is_invalid());
        if let (true, Some(p)) = (alive, &self.player) {
            return Ok(p.clone());
        }
        if self.offline {
            return Err("Spotify is not connected".into());
        }
        // (Asking for the token may go to Spotify for a fresh one, which must not hold up the others at work here.)
        let api = self.api.clone();
        let token = tokio::task::spawn_blocking(move || api.ok_or("Spotify is not connected".to_owned()).and_then(|api| api.token())).await.map_err(|e| e.to_string())?;
        let session = crate::session::open(token).await?;
        let player = match &self.player {
            Some(p) if !p.is_invalid() => {
                p.set_session(session.clone());
                p.clone()
            }
            _ => {
                let backend = audio_backend::find(None).ok_or("No audio output backend available")?;
                let p = Player::new(
                    PlayerConfig::default(),
                    session.clone(),
                    self.mixer.get_soft_volume(),
                    move || backend(None, AudioFormat::default()),
                );
                self.events = Some(p.get_player_event_channel());
                p
            }
        };
        self.session = Some(session);
        self.player = Some(player.clone());
        Ok(player)
    }

    async fn command(&mut self, cmd: Cmd) {
        match cmd {
            // (Without a Spotify account there is nothing to connect to, and no fault in that.)
            Cmd::Connect if self.offline => {}
            Cmd::Connect => {
                if let Err(e) = self.connect().await {
                    self.fail(e);
                }
            }
            Cmd::LoadCurrent => {
                self.load().await;
                self.top_up().await;
            }
            Cmd::Rematch(track, want) => {
                let current = self.state.lock().unwrap().current().is_some_and(|t| t.uri == track.uri);
                if current {
                    // Stop first: the old audio file cannot be replaced while it plays.
                    self.yt = None;
                    self.state.lock().unwrap().loading = true;
                }
                let (tx, state, notify) = (self.tx.clone(), self.state.clone(), self.notify.clone());
                std::thread::spawn(move || {
                    if let Err(e) = youtube::use_version(&track, want) {
                        state.lock().unwrap().error = Some(e);
                    }
                    if current {
                        let _ = tx.send(Cmd::LoadCurrent);
                    }
                    notify();
                });
            }
            Cmd::Playlist(id, reply) => {
                let _ = reply.send(self.playlist(&id).await);
            }
            Cmd::Session(reply) => {
                let session = self.connect().await.and_then(|_| self.session.clone().ok_or("Not connected to Spotify".to_owned()));
                let _ = reply.send(session.map(|s| (s, tokio::runtime::Handle::current())));
            }
            Cmd::Artist(id, reply) => {
                let _ = reply.send(self.artist(&id).await);
            }
            Cmd::Similar(id, named, reply) => {
                let _ = reply.send(self.similar(&id, named).await);
            }
            Cmd::Albums(ids, reply) => {
                let _ = reply.send(self.albums(&ids, false).await);
            }
            Cmd::Album(id, reply) => {
                let _ = reply.send(self.album(&id).await);
            }
            Cmd::Releases(id, most, reply) => {
                let _ = reply.send(self.releases(&id, most).await);
            }
            Cmd::Radio(uri, reply) => {
                let _ = reply.send(self.radio(&uri).await);
            }
            Cmd::Yt(number, ev) => self.youtube_event(number, ev),
            Cmd::Play | Cmd::Pause | Cmd::Seek(_) => {
                if let Some((_, yt)) = &self.yt {
                    match cmd {
                        Cmd::Seek(ms) => yt.seek(ms),
                        other => yt.pause(matches!(other, Cmd::Pause)),
                    }
                    return;
                }
                if self.remote {
                    let path = match cmd {
                        Cmd::Play => "/me/player/play".to_owned(),
                        Cmd::Seek(ms) => format!("/me/player/seek?position_ms={ms}"),
                        _ => "/me/player/pause".to_owned(),
                    };
                    if let Err(e) = self.remote_put(path, json!({})).await {
                        self.fail(e);
                    }
                    return;
                }
                match (self.connect().await, cmd) {
                    (Err(e), _) => self.fail(e),
                    (Ok(p), Cmd::Play) => p.play(),
                    (Ok(p), Cmd::Pause) => p.pause(),
                    (Ok(p), Cmd::Seek(ms)) => p.seek(ms),
                    _ => {}
                }
            }
        }
    }

    /// Starts the current queue entry, from Spotify or YouTube.
    async fn load(&mut self) {
        self.yt = None;
        let Some(track) = self.state.lock().unwrap().current().cloned() else { return };
        {
            let mut s = self.state.lock().unwrap();
            s.loading = true;
            s.ended = false;
            s.error = None;
            s.set_pos(0);
        }
        // Spotify songs also go to YouTube when Spotify refuses this app the audio
        // and the user prefers that to running the official app.
        let source = self.youtube_source(&track);
        if let Some(source) = source {
            if let Some(p) = &self.player {
                p.stop();
            }
            if self.remote && self.remote_started {
                self.remote_started = false;
                let _ = self.remote_put("/me/player/pause".into(), json!({})).await;
            }
            self.yt_count += 1;
            let (number, tx, notify) = (self.yt_count, self.tx.clone(), self.notify.clone());
            let playback = youtube::play(source, self.volume.clone(), move |ev| {
                let _ = tx.send(Cmd::Yt(number, ev));
                notify();
            });
            self.yt = Some((number, playback));
            // Fetch the next few songs into the bank, so they start without a wait.
            let next = self.state.lock().unwrap().coming(4);
            youtube::preload(next.iter().filter_map(|t| self.youtube_source(t)).collect());
            return;
        }
        if self.remote {
            return self.remote_load(&track.uri).await;
        }
        match (self.connect().await, SpotifyUri::from_uri(&track.uri)) {
            (Ok(player), Ok(uri)) => player.load(uri, true, 0),
            (Err(e), _) => self.fail(e),
            (_, Err(e)) => self.fail(format!("Cannot play this track: {e}")),
        }
    }

    /// Where to get this track's audio from YouTube, or `None` for Spotify's own
    /// streaming. Spotify songs go to YouTube when Spotify refuses this app the audio
    /// and the user prefers that to running the official app.
    fn youtube_source(&self, track: &Track) -> Option<youtube::Source> {
        youtube::source_for(track, self.remote && self.from_youtube.load(Ordering::Relaxed))
    }

    async fn remote_put(&self, path: String, body: serde_json::Value) -> Result<(), String> {
        let api = self.api.clone().ok_or("Not signed in")?;
        tokio::task::spawn_blocking(move || api.put(&path, &body)).await.map_err(|e| e.to_string())?
    }

    /// Plays `uri` in the official Spotify app.
    async fn remote_load(&mut self, uri: &str) {
        self.remote_started = false;
        // Hand over the songs that follow as well, so the official app plays straight
        // through. With shuffle or repeat on, noobify picks each next song itself.
        self.remote_batch = {
            let s = self.state.lock().unwrap();
            let rest = s.index.map(|i| &s.queue[i..]).unwrap_or_default();
            let plain = !s.shuffle && s.repeat == Repeat::Off;
            rest.iter().take(if plain { 80 } else { 1 }).map(|t| t.uri.clone()).take_while(|u| !youtube::is_track(u)).collect()
        };
        if self.remote_batch.is_empty() {
            self.remote_batch.push(uri.to_owned());
        }
        let body = json!({ "uris": self.remote_batch });
        let mut sent = self.remote_put("/me/player/play".into(), body.clone()).await;
        if sent.is_err() {
            // Nothing is active: use a Spotify app that is open, starting one if needed.
            let mut device = self.remote_device().await;
            if device.is_none() && start_spotify_app() {
                self.state.lock().unwrap().error = Some("Starting the Spotify app…".into());
                (self.notify)();
                for _ in 0..20 {
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    device = self.remote_device().await;
                    if device.is_some() {
                        break;
                    }
                }
                self.state.lock().unwrap().error = None;
            }
            sent = match device {
                Some(id) => self.remote_put(format!("/me/player/play?device_id={id}"), body).await,
                None => Err("Spotify will not stream straight to noobify on this account. Open the Spotify app (it can stay minimised), then press play.".into()),
            };
        }
        match sent {
            Err(e) => self.fail(e),
            Ok(()) => {
                // The order is noobify's to decide: keep the official app's own shuffle and repeat off.
                let _ = self.remote_put("/me/player/shuffle?state=false".into(), json!({})).await;
                let _ = self.remote_put("/me/player/repeat?state=off".into(), json!({})).await;
            }
        }
    }

    /// The first Spotify app that is open and signed in.
    async fn remote_device(&self) -> Option<String> {
        let api = self.api.clone();
        let found = tokio::task::spawn_blocking(move || api?.get("/me/player/devices").ok()).await.ok().flatten()?;
        found["devices"][0]["id"].as_str().map(str::to_owned)
    }

    /// Follows the official app while it plays for us. Returns whether anything changed.
    async fn remote_poll(&mut self) -> bool {
        if !self.remote || self.yt.is_some() {
            return false;
        }
        let cur = {
            let s = self.state.lock().unwrap();
            match s.current() {
                Some(t) if !s.ended && !youtube::is_track(&t.uri) => t.uri.clone(),
                _ => return false,
            }
        };
        // Pass the volume slider on to the official app.
        let percent = (f32::from_bits(self.volume.load(Ordering::Relaxed)) * 100.0).round() as u32;
        if self.remote_volume != Some(percent) && self.remote_put(format!("/me/player/volume?volume_percent={percent}"), json!({})).await.is_ok() {
            self.remote_volume = Some(percent);
        }
        let api = self.api.clone();
        let Some(v) = tokio::task::spawn_blocking(move || api?.get("/me/player").ok()).await.ok().flatten() else { return false };
        let item = v["item"]["uri"].as_str().unwrap_or_default();
        if item != cur {
            // The official app moved on by itself. Follow it if that is the song our
            // queue expects next; otherwise tell it what to play.
            if !self.remote_started || !self.remote_batch.iter().any(|u| u == item) {
                return false; // not ours: the Spotify app is busy with something else
            }
            let mut s = self.state.lock().unwrap();
            if s.current().is_none_or(|t| t.uri != cur) {
                return false;
            }
            if !s.advance(true) {
                (s.playing, s.loading, s.ended) = (false, false, true);
                s.set_pos(0);
                drop(s);
                let _ = self.remote_put("/me/player/pause".into(), json!({})).await;
            } else if s.current().is_some_and(|t| t.uri == item) {
                (s.playing, s.loading) = (v["is_playing"].as_bool().unwrap_or(false), false);
                s.set_pos(v["progress_ms"].as_u64().unwrap_or(0) as u32);
            } else {
                let _ = self.tx.send(Cmd::LoadCurrent);
            }
            return true;
        }
        let (playing, pos) = (v["is_playing"].as_bool().unwrap_or(false), v["progress_ms"].as_u64().unwrap_or(0) as u32);
        let mut s = self.state.lock().unwrap();
        if s.current().is_none_or(|t| t.uri != cur) {
            return false;
        }
        if let (Some(ms), Some(i)) = (v["item"]["duration_ms"].as_u64(), s.index) {
            s.queue[i].duration_ms = ms as u32;
        }
        if playing {
            self.remote_started = true;
            (s.playing, s.loading, s.error) = (true, false, None);
            s.set_pos(pos);
        } else if self.remote_started && pos == 0 {
            // Stopped back at the start: the song finished.
            self.remote_started = false;
            if s.advance(true) {
                let _ = self.tx.send(Cmd::LoadCurrent);
            } else {
                (s.playing, s.loading, s.ended) = (false, false, true);
            }
            s.set_pos(0);
        } else {
            s.playing = false;
            s.set_pos(pos);
        }
        true
    }

    fn youtube_event(&mut self, number: u64, ev: youtube::Event) {
        if self.yt.as_ref().is_none_or(|(n, _)| *n != number) {
            return; // from a video that was already replaced
        }
        let state = self.state.clone();
        let mut s = state.lock().unwrap();
        match ev {
            youtube::Event::Playing(ms) => {
                (s.playing, s.loading) = (true, false);
                s.set_pos(ms);
                // A song started from a cover comes without its length: the audio
                // itself says how long it is, as soon as enough of it is here.
                if let Some(track) = s.current().filter(|t| t.duration_ms == 0).cloned() {
                    let (state, notify) = (self.state.clone(), self.notify.clone());
                    std::thread::spawn(move || {
                        for _ in 0..8 {
                            if let Some(ms) = youtube::length_of(&track) {
                                let mut s = state.lock().unwrap();
                                s.queue.iter_mut().filter(|t| t.uri == track.uri && t.duration_ms == 0).for_each(|t| t.duration_ms = ms);
                                drop(s);
                                notify();
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_secs(2));
                        }
                    });
                }
                // An upload does not say which record it is: the catalogue does, and
                // with that the song leads on to its album and its artist.
                if let Some(track) = s.current().filter(|t| t.album_id.is_empty() && youtube::is_track(&t.uri)).cloned() {
                    let (state, notify) = (self.state.clone(), self.notify.clone());
                    std::thread::spawn(move || {
                        let (artist, title, sure) = crate::lyrics::wanted(&track);
                        // Uploads are titled either way round.
                        let Some(found) = Some(()).filter(|_| sure).and_then(|_| crate::catalog::find(&artist, &title).or_else(|| crate::catalog::find(&title, &artist))) else { return };
                        let mut s = state.lock().unwrap();
                        for t in s.queue.iter_mut().filter(|t| t.uri == track.uri && t.album_id.is_empty()) {
                            (t.album, t.album_id) = (found.album.clone(), found.album_id.clone());
                            if t.artist_id.is_empty() {
                                t.artist_id = found.artist_id.clone();
                            }
                        }
                        drop(s);
                        notify();
                    });
                }
            }
            youtube::Event::Paused(ms) => {
                s.playing = false;
                s.set_pos(ms);
            }
            youtube::Event::Ended => {
                if s.advance(true) {
                    let _ = self.tx.send(Cmd::LoadCurrent);
                } else {
                    (s.playing, s.loading, s.ended) = (false, false, true);
                    s.set_pos(0);
                }
            }
            youtube::Event::Failed(e) => {
                (s.playing, s.loading, s.error) = (false, false, Some(e));
                drop(s);
                self.yt = None;
            }
        }
    }

    async fn playlist(&mut self, id: &str) -> Result<Vec<Track>, String> {
        use librespot_core::SpotifyUri;
        use librespot_metadata::{Metadata, Playlist};
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let uri = SpotifyUri::from_uri(&format!("spotify:playlist:{id}")).map_err(|e| e.to_string())?;
        let list = Playlist::get(&session, &uri).await.map_err(|e| e.to_string())?;
        let uris: Vec<SpotifyUri> = list.tracks().filter(|u| matches!(u, SpotifyUri::Track { .. })).take(600).cloned().collect();
        Ok(tracks_of(&session, &uris).await)
    }

    /// When the song now starting is the last one queued, adds a few similar songs
    /// behind it so the music carries on (and they can be fetched ahead of time).
    async fn top_up(&mut self) {
        const ADD: usize = 10;
        let cur = {
            let mut s = self.state.lock().unwrap();
            if s.repeat != Repeat::Off || !s.coming(1).is_empty() {
                return;
            }
            s.current().cloned()
        };
        let Some(cur) = cur.filter(|_| crate::config::load().autoplay) else { return };
        // Only if that song is still the one playing when the answer arrives.
        let playing = cur.uri.clone();
        let add = move |state: &Mutex<State>, found: Vec<Track>| {
            let mut s = state.lock().unwrap();
            if s.current().is_some_and(|t| t.uri == playing) {
                let fresh: Vec<Track> = found.into_iter().filter(|t| !s.queue.iter().any(|q| q.uri == t.uri) && !crate::dig::unwanted(t)).take(ADD).collect();
                s.queue.extend(fresh);
            }
        };
        if youtube::is_track(&cur.uri) {
            // YouTube's answer takes a few seconds; the player must stay responsive.
            let (state, notify, add) = (self.state.clone(), self.notify.clone(), add.clone());
            std::thread::spawn(move || {
                add(&state, crate::dig::radio(&cur, crate::dig::similar(&cur)));
                notify();
            });
        } else if let Ok(found) = self.radio(&cur.uri).await {
            let (state, notify, add) = (self.state.clone(), self.notify.clone(), add.clone());
            std::thread::spawn(move || {
                add(&state, crate::dig::radio(&cur, found));
                notify();
            });
        }
    }

    /// The session, and an artist as it describes one.
    async fn told(&mut self, id: &str) -> Result<(Session, librespot_metadata::Artist), String> {
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let uri = SpotifyUri::from_uri(&format!("spotify:artist:{id}")).map_err(|e| e.to_string())?;
        let artist = librespot_metadata::Artist::get(&session, &uri).await.map_err(|e| e.to_string())?;
        Ok((session, artist))
    }

    /// An artist read through the playback session: the picture, the most played songs
    /// and every release by id (Spotify's Web API no longer gives these to apps like
    /// this one). The releases are only listed here; `albums` looks them up.
    async fn artist(&mut self, id: &str) -> Result<Artist, String> {
        use librespot_metadata::artist::ActivityPeriod;
        let (session, artist) = self.told(id).await?;
        let top: Vec<SpotifyUri> = artist.top_tracks.for_country(&session.country()).0.into_iter().take(10).collect();
        let since = artist.activity_periods.0.iter().map(|p| match p {
            ActivityPeriod::Decade(decade) => *decade,
            ActivityPeriod::Timespan { start_year, .. } => *start_year,
        });
        Ok(Artist {
            name: artist.name.clone(),
            portrait: portrait(&artist, i32::MAX),
            about: artist.biographies.0.iter().map(|b| plain(&b.text)).find(|t| !t.is_empty()).unwrap_or_default(),
            since: since.min(),
            groups: [listed(&artist.albums), listed(&artist.singles), listed(&artist.compilations), listed(&artist.appears_on_albums)],
            related: artist.related.0.iter().filter_map(|a| Some((a.id.to_id().ok()?, a.name.clone()))).collect(),
            top: tracks_of(&session, &top).await,
        })
    }

    /// The artists listened to alongside this one, with their pictures. `named` is
    /// what the artist's own entry lists. Spotify no longer fills that in; the
    /// artist's radio station is built from them, so the other artists on it stand
    /// in for that list.
    async fn similar(&mut self, id: &str, named: Vec<(String, String)>) -> Result<Vec<Card>, String> {
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let mut similar = named;
        if similar.is_empty() {
            for t in self.radio(&format!("spotify:artist:{id}")).await.unwrap_or_default() {
                if !t.artist_id.is_empty() && t.artist_id != id && !similar.iter().any(|s| s.1 == t.artists) {
                    similar.push((t.artist_id, t.artists));
                }
            }
        }
        // They come as names only; their pictures are looked up together.
        let mut jobs = tokio::task::JoinSet::new();
        for (i, (id, name)) in similar.into_iter().take(12).enumerate() {
            let session = session.clone();
            jobs.spawn(async move {
                let uri = SpotifyUri::from_uri(&format!("spotify:artist:{id}")).ok()?;
                let art = librespot_metadata::Artist::get(&session, &uri).await.ok().and_then(|a| portrait(&a, 400));
                Some((i, Card { id, name, sub: "Artist".into(), art, ..Default::default() }))
            });
        }
        let mut related: Vec<(usize, Card)> = jobs.join_all().await.into_iter().flatten().collect();
        related.sort_by_key(|r| r.0);
        Ok(related.into_iter().map(|r| r.1).collect())
    }

    /// These releases with their names and covers, in the order asked for. Under its
    /// name each says when it came out and what it is, as on an artist's page; with
    /// `by`, who made it instead.
    async fn albums(&mut self, ids: &[String], by: bool) -> Result<Vec<Card>, String> {
        use librespot_metadata::album::AlbumType;
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let mut jobs = tokio::task::JoinSet::new();
        for (i, id) in ids.iter().cloned().enumerate() {
            let session = session.clone();
            jobs.spawn(async move {
                let uri = SpotifyUri::from_uri(&format!("spotify:album:{id}")).ok()?;
                let album = librespot_metadata::Album::get(&session, &uri).await.ok()?;
                let cover = album.covers.0.iter().chain(album.cover_group.0.iter()).max_by_key(|im| im.width.min(320))?;
                // Spotify files an EP as a single; its own apps call a single of four
                // songs or more an EP, and so does this.
                let what = match album.album_type {
                    AlbumType::EP => "EP",
                    AlbumType::SINGLE if album.tracks().count() >= 4 => "EP",
                    AlbumType::SINGLE => "Single",
                    AlbumType::COMPILATION => "Compilation",
                    AlbumType::ALBUM => "Album",
                    AlbumType::AUDIOBOOK => "Audiobook",
                    AlbumType::PODCAST => "Podcast",
                };
                let sub = match by {
                    true => album.artists.0.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                    false => format!("{:04} · {what}", album.date.year()),
                };
                let date = format!("{:04}-{:02}-{:02}", album.date.year(), album.date.month() as u8, album.date.day());
                Some((i, Card { id, name: album.name.clone(), sub, art: Some(format!("https://i.scdn.co/image/{}", cover.id.to_base16().ok()?)), date }))
            });
        }
        let mut cards: Vec<(usize, Card)> = jobs.join_all().await.into_iter().flatten().collect();
        cards.sort_by_key(|c| c.0);
        Ok(cards.into_iter().map(|c| c.1).collect())
    }

    /// An artist's latest albums and singles (`most` of each), newest first, each
    /// saying who made it.
    async fn releases(&mut self, id: &str, most: usize) -> Result<Vec<Card>, String> {
        let (_, artist) = self.told(id).await?;
        let ids: Vec<String> = [&artist.albums, &artist.singles].into_iter().flat_map(|group| listed(group).into_iter().take(most)).collect();
        let mut cards = self.albums(&ids, true).await?;
        cards.sort_by(|a, b| b.date.cmp(&a.date));
        cards.dedup_by(|a, b| a.id == b.id);
        Ok(cards)
    }

    /// An album and its songs through the playback session, for when the Web API refuses.
    async fn album(&mut self, id: &str) -> Result<Album, String> {
        use librespot_metadata::Metadata;
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let uri = SpotifyUri::from_uri(&format!("spotify:album:{id}")).map_err(|e| e.to_string())?;
        let album = librespot_metadata::Album::get(&session, &uri).await.map_err(|e| e.to_string())?;
        let uris: Vec<SpotifyUri> = album.tracks().cloned().collect();
        let tracks = tracks_of(&session, &uris).await;
        let card = Card {
            id: id.to_owned(),
            name: album.name.clone(),
            sub: album.artists.0.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
            art: tracks.first().and_then(|t| t.art_big.clone()),
            date: format!("{:04}", album.date.year()),
        };
        Ok(Album { card, tracks })
    }

    async fn radio(&mut self, uri: &str) -> Result<Vec<Track>, String> {
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let bytes = session
            .spclient()
            .get_apollo_station("tracks", uri, Some(50), Vec::new(), false)
            .await
            .map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        let id = |v: &serde_json::Value| v.as_str().and_then(|u| u.rsplit(':').next()).unwrap_or_default().to_owned();
        // Covers arrive as `spotify:image:<id>`; the id's prefix selects the size.
        let image = |v: &serde_json::Value, size: &str| {
            let hex = v.as_str()?.strip_prefix("spotify:image:")?;
            Some(format!("https://i.scdn.co/image/{}", hex.replacen("ab67616d0000b273", size, 1)))
        };
        Ok(v["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let m = &t["metadata"];
                let uri = t["uri"].as_str().filter(|u| u.starts_with("spotify:track:"))?;
                let artist = (text(&m["artist_name"]), id(&m["artist_uri"]));
                Some(Track {
                    uri: uri.to_owned(),
                    name: text(&m["title"]),
                    artists: artist.0.clone(),
                    artist_id: artist.1.clone(),
                    credits: vec![artist],
                    album: text(&m["album_title"]),
                    album_id: id(&t["album_uri"]),
                    art: image(&m["image_url"], "ab67616d00004851"),
                    art_big: image(&m["image_url"], "ab67616d00001e02"),
                    duration_ms: 0, // filled in when the track starts playing
                })
            })
            .collect())
    }

    fn event(&mut self, ev: PlayerEvent) {
        let Some(player) = self.player.clone() else { return };
        if self.yt.is_some() {
            return; // Spotify is idle while a YouTube video plays
        }
        let mut s = self.state.lock().unwrap();
        match ev {
            PlayerEvent::Loading { .. } => s.loading = true,
            PlayerEvent::Playing { position_ms, .. } => {
                s.playing = true;
                s.loading = false;
                s.set_pos(position_ms);
            }
            PlayerEvent::Paused { position_ms, .. } => {
                s.playing = false;
                s.loading = false;
                s.set_pos(position_ms);
            }
            PlayerEvent::Seeked { position_ms, .. }
            | PlayerEvent::PositionCorrection { position_ms, .. }
            | PlayerEvent::PositionChanged { position_ms, .. } => s.set_pos(position_ms),
            PlayerEvent::Stopped { .. } => s.playing = false,
            PlayerEvent::TrackChanged { audio_item } => {
                // Radio tracks arrive without a length.
                if let Some(t) = s.index.and_then(|i| s.queue.get_mut(i)).filter(|t| t.uri == audio_item.uri) {
                    t.duration_ms = audio_item.duration_ms;
                }
            }
            PlayerEvent::TimeToPreloadNextTrack { .. } => {
                if !s.shuffle && s.repeat != Repeat::Track {
                    let next = s.linear_next().and_then(|i| SpotifyUri::from_uri(&s.queue[i].uri).ok());
                    if let Some(uri) = next {
                        player.preload(uri);
                    }
                }
            }
            PlayerEvent::Unavailable { .. } if self.api.is_some() => {
                // Spotify would not hand this app the audio. Let the official app play instead.
                self.remote = true;
                let _ = self.tx.send(Cmd::LoadCurrent);
            }
            PlayerEvent::EndOfTrack { .. } | PlayerEvent::Unavailable { .. } => {
                let unavailable = matches!(ev, PlayerEvent::Unavailable { .. });
                let name = s.current().map(|t| t.name.clone()).unwrap_or_default();
                let more = s.advance(!unavailable);
                drop(s);
                if more {
                    let _ = self.tx.send(Cmd::LoadCurrent);
                } else {
                    let mut s = self.state.lock().unwrap();
                    s.playing = false;
                    s.loading = false;
                    s.ended = true;
                    s.set_pos(0);
                }
                if unavailable {
                    self.state.lock().unwrap().error = Some(format!("\"{name}\" is not available to play"));
                }
            }
            _ => {}
        }
    }
}

/// Full details for a list of Spotify songs, kept in order. Each song is a request of
/// its own, so many are asked for at once.
/// The ids of an artist's releases of one kind, in Spotify's order: their own
/// newest first, the records of others they appear on best known first.
fn listed(group: &librespot_metadata::artist::AlbumGroups) -> Vec<String> {
    let mut ids: Vec<String> = group.current_releases().filter_map(|uri| uri.to_id().ok()).collect();
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids
}

/// A biography as plain words: Spotify's carry links and markup.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    for (from, to) in [("&amp;", "&"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", " ")] {
        out = out.replace(from, to);
    }
    out.trim().to_owned()
}

/// An artist's own picture: the largest there is, up to `most` pixels wide.
fn portrait(artist: &librespot_metadata::Artist, most: i32) -> Option<String> {
    let pick = artist.portraits.0.iter().chain(artist.portrait_group.0.iter()).max_by_key(|im| im.width.min(most))?;
    Some(format!("https://i.scdn.co/image/{}", pick.id.to_base16().ok()?))
}

pub(crate) async fn tracks_of(session: &Session, uris: &[SpotifyUri]) -> Vec<Track> {
let mut tracks = Vec::with_capacity(uris.len());
    for chunk in uris.chunks(24) {
        let mut jobs = tokio::task::JoinSet::new();
        for (i, uri) in chunk.iter().cloned().enumerate() {
            let session = session.clone();
            jobs.spawn(async move { (i, librespot_metadata::Track::get(&session, &uri).await.ok()) });
        }
        let mut got: Vec<(usize, Option<librespot_metadata::Track>)> = jobs.join_all().await;
        got.sort_by_key(|g| g.0);
        for t in got.into_iter().filter_map(|g| g.1) {
            let image = |size: &str| {
                let hex = t.album.covers.first()?.id.to_base16().ok()?;
                Some(format!("https://i.scdn.co/image/{}", if hex.starts_with("ab67616d") { format!("{size}{}", &hex[16..]) } else { hex }))
            };
            let credits: Vec<(String, String)> = t.artists.iter().map(|a| (a.name.clone(), a.id.to_id().unwrap_or_default())).collect();
            tracks.push(Track {
                uri: t.id.to_uri().unwrap_or_default(),
                name: t.name.clone(),
                artists: credits.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", "),
                artist_id: credits.first().map(|c| c.1.clone()).unwrap_or_default(),
                album: t.album.name.clone(),
                album_id: t.album.id.to_id().unwrap_or_default(),
                art: image("ab67616d00004851"),
                art_big: image("ab67616d00001e02"),
                duration_ms: t.duration.max(0) as u32,
                credits,
            });
        }
    }
tracks
}
