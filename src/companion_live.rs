//! The phone's connection as speakers and remote (docs/companion-stream-v1.md): a
//! WebSocket on the song copy's port, asked for with the song copy's own signature (see
//! `lan::check`), and every frame of it sealed (see `companion`). One phone at a time:
//! one that comes back takes the place of the connection it had.
//!
//! Three threads a connection: the one it came on reads, one writes, one makes Opus of
//! what plays (`companion_audio::encode`). None of them is the player's or the window's.

use crate::api::Track;
use crate::companion::{self, Ask, Base64, Id, ListRow, Lyric, Mime, Names, Opener, Repeats, Say, Sealer, State, Trouble, Where, Words};
use crate::companion_audio::{self, Link, OutputTarget, Packet, Pausable};
use crate::lan::Head;
use crate::lock;
use std::collections::{HashSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tungstenite::protocol::{CloseFrame, Role, WebSocketConfig, frame::coding::CloseCode};
use tungstenite::{Message, WebSocket};

/// Why a connection is closed, as its close frame says.
const BAD: u16 = 4400;
const REFUSED: u16 = 4401;
const SILENT: u16 = 4408;
const REPLACED: u16 = 4409;
const GOING: u16 = 1001;

/// How long the phone has for its first sealed frame, and may say nothing after it.
const FIRST_WITHIN: Duration = Duration::from_secs(5);
const SILENT_FOR: Duration = Duration::from_secs(15);
/// How long it may take nothing before its connection is given up.
const TAKES_WITHIN: Duration = Duration::from_secs(5);
/// Packets waiting for it, at most: half a second.
const MOST_PACKETS: usize = 25;
const MOST_SAID: usize = 256;
/// Lines of a song's words sent.
const MOST_LINES: usize = 1000;
/// Covers waiting to be made ready, and how many at once.
const MOST_COVERS: usize = 256;
const COVERS_AT_ONCE: usize = 3;

/// What plays, as it is now.
#[derive(Clone)]
pub struct Playing {
    pub playing: bool,
    pub loading: bool,
    pub pos_ms: u32,
    pub dur_ms: u32,
    pub repeat: Repeats,
    pub shuffle: bool,
    pub volume: f32,
    pub track: Option<Track>,
    pub queue_index: Option<usize>,
    pub queue_len: usize,
}

/// What the phone has the player do.
#[derive(Clone)]
pub enum Act {
    Play,
    Pause,
    Next,
    Prev,
    Seek(u32),
    Volume(f32),
    /// These songs, from this one of them.
    Songs(Vec<Track>, usize),
    /// The queue's song at this place, or this one if it has moved.
    Place(usize, Option<String>),
    QueueNext(Track),
    Like(Track),
    Repeat(Repeats),
    Shuffle(bool),
}

/// The player and the library, as a connection needs them. (The tests have their own.)
pub trait Desk: Pausable {
    fn name(&self) -> String;
    fn now(&self) -> Option<Playing>;
    fn act(&self, act: Act) -> Result<(), Trouble>;
    /// The queue in the order it plays: how many, and `n` of them from place `from`.
    fn queue(&self, from: usize, n: usize) -> (usize, Vec<Track>);
    /// Every playlist: its own id, its name and how many songs it has.
    fn lists(&self) -> Vec<(String, String, usize)>;
    fn songs(&self, list: &str) -> Vec<Track>;
    fn liked(&self) -> Arc<HashSet<String>>;
    /// The song's words, each with when it is sung. May wait on the network.
    fn lyrics(&self, t: &Track) -> Vec<(Option<u32>, String)>;
    /// A cover as a JPEG of `companion::MOST_ART` at most. May wait on the network.
    fn cover(&self, art: &str) -> Option<Vec<u8>>;
}

/// What outlasts a connection: the pairing key, the names given to songs, and where the
/// music is heard.
pub struct Hub {
    secret: [u8; 16],
    names: Mutex<Names>,
    link: Arc<Link>,
    desk: Arc<dyn Desk>,
    /// The connection the phone has now.
    current: Mutex<Option<Arc<Outbox>>>,
    /// The phone said itself where the music is to be heard: a song tapped leaves it so.
    pinned: AtomicBool,
    session: Arc<Session>,
}

/// The phone connected now, for the window to show.
#[derive(Default)]
pub struct Session {
    on: AtomicBool,
    /// What it is called; empty for one that never said. Kept once it is gone.
    name: Mutex<String>,
}

/// The longest name of a phone shown, in characters.
const MOST_NAME: usize = 40;

impl Session {
    pub fn connected(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    /// What it goes by, in the middle of a sentence.
    pub fn name(&self) -> String {
        let name = lock(&self.name);
        if name.is_empty() { "your phone".to_owned() } else { name.clone() }
    }

    fn set(&self, on: bool) {
        if on {
            // (Whoever is there now says what it is called: never the one before it.)
            lock(&self.name).clear();
        }
        self.on.store(on, Ordering::Release);
        crate::remote::repaint();
    }

    fn called(&self, name: &str) {
        let name = crate::along::clean(name, MOST_NAME);
        let mut kept = lock(&self.name);
        if !name.is_empty() && *kept != name {
            *kept = name;
            crate::remote::repaint();
        }
    }
}

/// The linked phone's own.
pub fn session() -> &'static Arc<Session> {
    static SESSION: LazyLock<Arc<Session>> = LazyLock::new(|| {
        let session = Arc::new(Session::default());
        // (`--fake-phone <name>`, a test run's: one that is there, and hears nothing.)
        if let Some(name) = fake_phone() {
            session.set(true);
            session.called(&name);
        }
        session
    });
    &SESSION
}

/// The phone a test run pretends is connected.
pub fn fake_phone() -> Option<String> {
    crate::args::all().skip_while(|a| a != "--fake-phone").nth(1).filter(|_| crate::offscreen())
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    getrandom::getrandom(&mut out).expect("the system's random numbers");
    out
}

impl Hub {
    pub fn new(secret: [u8; 16], link: Arc<Link>, desk: Arc<dyn Desk>, session: Arc<Session>) -> Arc<Self> {
        // (Kept up whatever becomes of this: a phone unlinked while it plays is gone too.)
        struct Of(Arc<dyn Desk>);
        impl Pausable for Of {
            fn sounding(&self) -> bool {
                self.0.sounding()
            }
            fn pause(&self) {
                self.0.pause()
            }
        }
        companion_audio::guard(&link, Arc::new(Of(desk.clone())));
        Arc::new(Self { secret, names: Mutex::new(Names::new(random())), link, desk, current: Mutex::new(None), pinned: AtomicBool::new(false), session })
    }

    /// For the phone linked by `secret`, over this noobify's own player.
    pub fn live(secret: [u8; 16]) -> Arc<Self> {
        Self::new(secret, companion_audio::link().clone(), Arc::new(Live::default()), session().clone())
    }

    fn songs(&self, tracks: &[Track]) -> Vec<companion::Song> {
        let liked = self.desk.liked();
        let mut names = lock(&self.names);
        tracks.iter().map(|t| names.song(t, liked.contains(&t.uri))).collect()
    }
}

/// What waits to be sent to the phone.
#[derive(Default)]
struct Outbox {
    waiting: Mutex<(VecDeque<Packet>, VecDeque<Say>)>,
    came: Condvar,
    over: AtomicBool,
    code: AtomicU16,
    /// Sealed frames sent so far.
    sent: AtomicU64,
    covers: Mutex<VecDeque<Id>>,
    making: AtomicUsize,
}

impl Outbox {
    fn say(&self, what: Say) {
        let mut waiting = lock(&self.waiting);
        if waiting.1.len() >= MOST_SAID {
            drop(waiting);
            return self.close(BAD);
        }
        waiting.1.push_back(what);
        self.came.notify_one();
    }

    /// False when the phone has fallen behind: what waited is let go of.
    fn sound(&self, p: Packet) -> bool {
        let mut waiting = lock(&self.waiting);
        waiting.0.retain(|w| w.epoch == p.epoch);
        let behind = waiting.0.len() >= MOST_PACKETS;
        if behind {
            waiting.0.clear();
        } else {
            waiting.0.push_back(p);
        }
        self.came.notify_one();
        !behind
    }

    /// The first reason given is the one said.
    fn close(&self, code: u16) {
        let _ = self.code.compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire);
        self.over.store(true, Ordering::Release);
        self.came.notify_one();
    }

    fn take(&self, wait: Duration) -> (VecDeque<Packet>, VecDeque<Say>) {
        let mut waiting = lock(&self.waiting);
        if waiting.0.is_empty() && waiting.1.is_empty() && !self.over.load(Ordering::Acquire) {
            waiting = self.came.wait_timeout(waiting, wait).map_or_else(|e| e.into_inner().0, |w| w.0);
        }
        std::mem::take(&mut *waiting)
    }
}

/// What a WebSocket's `Sec-WebSocket-Accept` is for a request that asks for one.
pub fn accepts(head: &Head) -> Option<String> {
    let has = |name: &str, word: &str| head.one(name).is_some_and(|v| v.split(',').any(|v| v.trim().eq_ignore_ascii_case(word)));
    let key = head.one("sec-websocket-key").filter(|k| k.len() == 24 && k.ends_with("==") && k[..22].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/')))?;
    (has("upgrade", "websocket") && has("connection", "upgrade") && has("sec-websocket-version", "13")).then(|| tungstenite::handshake::derive_accept_key(key.as_bytes()))
}

/// One side of the connection: read on one thread, written on two (the reader answers
/// the WebSocket's own pings), whole frames at a time.
struct Pipe {
    from: TcpStream,
    to: Arc<Mutex<TcpStream>>,
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.from.read(buf)
    }
}

impl Write for Pipe {
    // (What the WebSocket hands over is whole frames, and `write_all` puts all of it out
    // before the other thread's.)
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        lock(&self.to).write_all(buf)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The two ends of `stream`, to read and to write.
fn ends(stream: &TcpStream) -> std::io::Result<[WebSocket<Pipe>; 2]> {
    let (from, to) = (stream.try_clone()?, stream.try_clone()?);
    // (On the very handles that read and write: Windows keeps these for each of them, and a
    // copy has none. A read with none there isn't woken by the socket being shut either.)
    from.set_read_timeout(Some(Duration::from_millis(250)))?;
    to.set_write_timeout(Some(TAKES_WITHIN))?;
    let to = Arc::new(Mutex::new(to));
    let config = WebSocketConfig::default().write_buffer_size(0).max_message_size(Some(companion::MOST_ASK)).max_frame_size(Some(companion::MOST_ASK));
    let end = |from| WebSocket::from_raw_socket(Pipe { from, to: to.clone() }, Role::Server, Some(config));
    // (The writer's only shuts it.)
    let shuts = from.try_clone()?;
    Ok([end(from), end(shuts)])
}

/// Carries a connection on until it ends. `client` is the phone's nonce, as its request
/// was signed with; `stop`: the server is stopping.
pub fn run(stream: &TcpStream, hub: &Arc<Hub>, client: [u8; 16], stop: &AtomicBool) {
    let Ok([mut reader, mut writer]) = ends(stream) else { return };
    let server = random();
    let (c2s, s2c) = companion::derive(&hub.secret, &client, &server);
    if writer.send(Message::Binary(companion::hello(&server).into())).is_err() {
        return;
    }
    let out = Arc::new(Outbox::default());
    std::thread::scope(|scope| {
        let mut opener = Opener::new(&c2s);
        let mut writer = Some((writer, Sealer::new(&s2c)));
        let mut last = Instant::now();
        let mut seen = None;
        let code = loop {
            if stop.load(Ordering::Acquire) {
                break GOING;
            }
            if out.over.load(Ordering::Acquire) {
                break GOING;
            }
            if last.elapsed() > if writer.is_some() { FIRST_WITHIN } else { SILENT_FOR } {
                break SILENT;
            }
            let frame = match reader.read() {
                Ok(Message::Binary(b)) => b,
                Ok(Message::Text(_)) => break BAD,
                Ok(Message::Close(_)) => break GOING,
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => continue,
                // (Cut off, by the server stopping or the network: nothing the phone said
                // was wrong.)
                Err(_) if stop.load(Ordering::Acquire) => break GOING,
                Err(tungstenite::Error::Io(_) | tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => break GOING,
                Err(_) => break BAD,
            };
            let plain = match opener.open(&frame) {
                Ok((companion::CONTROL, plain)) => plain,
                Ok(_) => break BAD,
                Err(_) => break REFUSED,
            };
            last = Instant::now();
            // The first frame that opens shows whoever is there has the key: only now is
            // it the phone's connection, and the one it had before let go of.
            if let Some((writer, sealer)) = writer.take() {
                let before = lock(&hub.current).replace(out.clone());
                if let Some(before) = before {
                    before.close(REPLACED);
                }
                hub.link.heard();
                hub.session.set(true);
                let (write_hub, write_out) = (hub.clone(), out.clone());
                let (sound_hub, sound_out) = (hub.clone(), out.clone());
                let started = [
                    std::thread::Builder::new().name("companion-write".into()).spawn_scoped(scope, move || write(&write_hub, &write_out, writer, sealer)),
                    std::thread::Builder::new().name("companion-opus".into()).spawn_scoped(scope, move || sound(&sound_hub, &sound_out)),
                ];
                if started.iter().any(Result::is_err) {
                    break GOING;
                }
            }
            match serde_json::from_slice::<Ask>(&plain) {
                Ok(Ask::Ping { n, seen: now, name }) => {
                    if let Some(name) = name {
                        hub.session.called(&name);
                    }
                    // (Hearing, not only there: it has opened something new since.)
                    if now > seen && now.is_some_and(|now| now < out.sent.load(Ordering::Acquire)) {
                        seen = now;
                        hub.link.heard();
                    }
                    out.say(Say::Pong { n });
                }
                Ok(ask) => {
                    if let Err(code) = answer(hub, &out, ask) {
                        out.say(Say::Error { code });
                    }
                }
                Err(_) => out.say(Say::Error { code: Trouble::BadMessage }),
            }
        };
        out.close(code);
        // (Never the phone's: nobody writes, so this says why.)
        if let Some((mut writer, _)) = writer {
            part(&mut writer, code);
        }
    });
    let _ = stream.shutdown(Shutdown::Both);
    let mut current = lock(&hub.current);
    if current.as_ref().is_some_and(|c| Arc::ptr_eq(c, &out)) {
        *current = None;
        hub.session.set(false);
    }
}

fn part(writer: &mut WebSocket<Pipe>, code: u16) {
    let _ = writer.close(Some(CloseFrame { code: CloseCode::from(code), reason: "".into() }));
    let _ = writer.flush();
}

/// Makes packets of what plays while the connection lasts.
fn sound(hub: &Hub, out: &Outbox) {
    // (The connection before this one may still be letting go.)
    while !out.over.load(Ordering::Acquire) {
        if let Some(taker) = hub.link.take() {
            return companion_audio::encode(taker, &out.over, |p| out.sound(p));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Sends what there is to send, and the state whenever it changes.
fn write(hub: &Arc<Hub>, out: &Arc<Outbox>, mut to: WebSocket<Pipe>, mut sealer: Sealer) {
    let mut send = |kind: u8, plain: &[u8]| {
        // (Counted before it goes, or the phone could have seen it first.)
        let sent = sealer.seal(kind, plain).is_some_and(|frame| {
            out.sent.store(sealer.count(), Ordering::Release);
            to.send(Message::Binary(frame.into())).is_ok()
        });
        if !sent {
            out.close(GOING);
        }
        sent
    };
    let mut told = Told::default();
    let mut seq = 0u32;
    // (Before anything else: whose ids these are.)
    let welcome = Say::Welcome { version: companion::VERSION, name: Words::of(&hub.desk.name()), run: lock(&hub.names).run() };
    if let Some(b) = json(&welcome) {
        send(companion::CONTROL, &b);
    }
    while !out.over.load(Ordering::Acquire) {
        // The state first: a new epoch is known before its sound.
        if let Some(state) = told.due(hub) {
            if !json(&Say::State(state)).is_some_and(|b| send(companion::CONTROL, &b)) {
                break;
            }
            if let Some(track) = told.new_track() {
                words(hub, out, track);
            }
        }
        let (packets, said) = out.take(Duration::from_millis(8));
        for what in said {
            if !json(&what).is_some_and(|b| send(companion::CONTROL, &b)) {
                break;
            }
        }
        for p in packets {
            if p.epoch != hub.link.epoch() || hub.link.target() != OutputTarget::CompanionOnly {
                continue;
            }
            let head = companion::AudioHead { epoch: p.epoch, seq, pts_ms: p.pts_ms, codec: companion::OPUS, flags: if p.first { companion::FIRST } else { 0 } };
            seq = seq.wrapping_add(1);
            if !send(companion::AUDIO, &[&head.bytes()[..], &p.opus].concat()) {
                break;
            }
        }
    }
    part(&mut to, out.code.load(Ordering::Acquire));
    // (The reader sees it shut, and ends.)
    let _ = to.get_ref().from.shutdown(Shutdown::Both);
}

fn json(say: &Say) -> Option<Vec<u8>> {
    serde_json::to_vec(say).ok()
}

/// What the phone was told last, to tell it again when it no longer holds.
#[derive(Default)]
struct Told {
    last: Option<(State, Instant)>,
    looked: Option<Instant>,
    seq: u64,
    /// The song playing, and the one its words were sent for.
    track: Option<Track>,
    words_of: Option<String>,
}

impl Told {
    /// The state, when it is time to say it: something in it changed, the song is not
    /// where it would be by now, or a second has passed.
    fn due(&mut self, hub: &Hub) -> Option<State> {
        let epoch = hub.link.epoch();
        let new_epoch = self.last.as_ref().is_none_or(|(s, _)| s.epoch != epoch);
        if !new_epoch && self.looked.is_some_and(|at| at.elapsed() < Duration::from_millis(100)) {
            return None;
        }
        self.looked = Some(Instant::now());
        let now = hub.desk.now();
        let to_phone = hub.link.target() == OutputTarget::CompanionOnly;
        let (epoch, pts) = hub.link.captured();
        // (What was taken last sounds here only once the speakers' own delay is over,
        // which the song's place allows for.)
        let pts = pts.saturating_sub(crate::output::DEVICE_DELAY_MS.load(Ordering::Relaxed) as u64);
        let track = now.as_ref().and_then(|n| n.track.clone());
        let song = track.as_ref().and_then(|t| hub.songs(std::slice::from_ref(t)).pop());
        self.track = track;
        let output = if to_phone { Where::Phone } else { Where::Pc };
        let mut state = match now {
            Some(n) => State {
                seq: self.seq,
                epoch,
                playing: n.playing,
                loading: n.loading,
                output,
                pc_volume: if n.volume.is_finite() { n.volume.clamp(0.0, 1.0) } else { 0.0 },
                pos_ms: n.pos_ms,
                pos_pts_ms: (to_phone && n.playing && !n.loading).then_some(pts),
                dur_ms: n.dur_ms,
                repeat: n.repeat,
                shuffle: n.shuffle,
                track: song,
                queue_index: n.queue_index,
                queue_len: n.queue_len,
            },
            None => State { seq: self.seq, epoch, playing: false, loading: false, output, pc_volume: 0.0, pos_ms: 0, pos_pts_ms: None, dur_ms: 0, repeat: Repeats::Off, shuffle: false, track: None, queue_index: None, queue_len: 0 },
        };
        let holds = self.last.as_ref().is_some_and(|(was, at)| {
            let since = at.elapsed();
            let there = was.pos_ms as i64 + if was.playing && !was.loading { since.as_millis() as i64 } else { 0 };
            let same = State { seq: state.seq, pos_ms: state.pos_ms, pos_pts_ms: state.pos_pts_ms, ..was.clone() } == state;
            same && since < Duration::from_secs(1) && (there - state.pos_ms as i64).abs() < 400
        });
        if holds {
            return None;
        }
        self.seq += 1;
        state.seq = self.seq;
        self.last = Some((state.clone(), Instant::now()));
        Some(state)
    }

    /// The song playing, once for each.
    fn new_track(&mut self) -> Option<Track> {
        let track = self.track.clone()?;
        if self.words_of.as_ref() == Some(&track.uri) {
            return None;
        }
        self.words_of = Some(track.uri.clone());
        Some(track)
    }
}

/// The words and the cover of the song now on, as soon as they are had.
fn words(hub: &Arc<Hub>, out: &Arc<Outbox>, track: Track) {
    if let Some(art) = hub.songs(std::slice::from_ref(&track)).pop().and_then(|s| s.art_hash) {
        cover(hub, out, art);
    }
    let (hub, out) = (hub.clone(), out.clone());
    crate::pool::try_spawn(move || {
        let lines = hub.desk.lyrics(&track);
        // (Another song by now: its own are on their way.)
        if out.over.load(Ordering::Acquire) || hub.desk.now().and_then(|n| n.track).is_none_or(|t| t.uri != track.uri) {
            return;
        }
        let id = lock(&hub.names).song(&track, false).id;
        let lines: Vec<Lyric> = lines.iter().take(MOST_LINES).map(|(ms, text)| Lyric { ms: *ms, text: Words::of(text) }).collect();
        out.say(Say::Lyrics { id, synced: !lines.is_empty() && lines.iter().all(|l| l.ms.is_some()), lines });
    });
}

/// Has a cover sent once it is ready, a few at a time.
fn cover(hub: &Arc<Hub>, out: &Arc<Outbox>, id: Id) {
    {
        let mut covers = lock(&out.covers);
        if covers.contains(&id) || covers.len() >= MOST_COVERS {
            return;
        }
        covers.push_back(id);
    }
    if out.making.fetch_add(1, Ordering::AcqRel) >= COVERS_AT_ONCE {
        out.making.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    let (hub, sent_to) = (hub.clone(), out.clone());
    let started = crate::pool::try_spawn(move || {
        while !sent_to.over.load(Ordering::Acquire) {
            let next = lock(&sent_to.covers).pop_front();
            let Some(id) = next else { break };
            let from = lock(&hub.names).cover_of(id.as_str());
            let bytes = from.and_then(|(_, art)| hub.desk.cover(&art)).filter(|b| b.len() <= companion::MOST_ART);
            sent_to.say(match bytes {
                Some(b) => Say::Art { art_hash: id, mime: Mime::Jpeg, data: Base64::of(&b) },
                None => Say::ArtMissing { art_hash: id },
            });
        }
        sent_to.making.fetch_sub(1, Ordering::AcqRel);
    });
    if !started {
        out.making.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Does, or says, what the phone asks.
fn answer(hub: &Arc<Hub>, out: &Arc<Outbox>, ask: Ask) -> Result<(), Trouble> {
    let desk = &hub.desk;
    let song = |id: &str| lock(&hub.names).song_of(id).ok_or(Trouble::NotFound);
    // A song tapped on the phone is heard on the phone, unless it said otherwise. (Before
    // it starts: not a moment of it comes from the speakers here.)
    let tapped = || {
        if !hub.pinned.load(Ordering::Acquire) {
            hub.link.set_target(OutputTarget::CompanionOnly);
        }
    };
    match ask {
        Ask::Play => desk.act(Act::Play),
        Ask::Pause => desk.act(Act::Pause),
        Ask::Next => desk.act(Act::Next),
        Ask::Prev => desk.act(Act::Prev),
        Ask::Seek { pos_ms } => desk.act(Act::Seek(pos_ms.min(u32::MAX as u64) as u32)),
        Ask::SetOutput { output } => {
            hub.pinned.store(true, Ordering::Release);
            hub.link.set_target(match output {
                Where::Phone => OutputTarget::CompanionOnly,
                Where::Pc => OutputTarget::Speakers,
            });
            Ok(())
        }
        Ask::SetPcVolume { volume } if volume.is_finite() => desk.act(Act::Volume(volume.clamp(0.0, 1.0))),
        Ask::SetPcVolume { .. } => Err(Trouble::BadMessage),
        Ask::PlayTrack { id, context_id } => {
            let track = song(&id)?;
            let from = match context_id {
                Some(list) => desk.songs(&lock(&hub.names).list_of(&list).ok_or(Trouble::NotFound)?),
                None => Vec::new(),
            };
            desk.now().ok_or(Trouble::NotReady)?;
            tapped();
            match from.iter().position(|t| t.uri == track.uri) {
                Some(at) => desk.act(Act::Songs(from, at)),
                None => desk.act(Act::Songs(vec![track], 0)),
            }
        }
        Ask::PlayQueueIndex { index, id } => {
            let uri = id.map(|id| song(&id)).transpose()?.map(|t| t.uri);
            desk.now().ok_or(Trouble::NotReady)?;
            if index >= desk.queue(0, 0).0 {
                return Err(Trouble::NotFound);
            }
            tapped();
            desk.act(Act::Place(index, uri))
        }
        Ask::QueueNext { id } => desk.act(Act::QueueNext(song(&id)?)),
        Ask::ToggleLike { id } => desk.act(Act::Like(song(&id)?)),
        Ask::SetRepeat { repeat } => desk.act(Act::Repeat(repeat)),
        Ask::SetShuffle { shuffle } => desk.act(Act::Shuffle(shuffle)),
        Ask::GetPlaylists { page } => {
            let all = desk.lists();
            let mut names = lock(&hub.names);
            let items = all.iter().skip(page.saturating_mul(companion::PAGE)).take(companion::PAGE).map(|(id, name, count)| ListRow { id: names.list(id), title: Words::of(name), count: *count }).collect();
            drop(names);
            out.say(Say::Playlists { page, pages: companion::pages(all.len()), total: all.len(), items });
            Ok(())
        }
        Ask::GetPlaylistTracks { context_id, page } => {
            let list = lock(&hub.names).list_of(&context_id).ok_or(Trouble::NotFound)?;
            let all = desk.songs(&list);
            let rows: Vec<Track> = all.iter().skip(page.saturating_mul(companion::PAGE)).take(companion::PAGE).cloned().collect();
            let context_id = lock(&hub.names).list(&list);
            out.say(Say::PlaylistTracks { context_id, page, pages: companion::pages(all.len()), total: all.len(), items: hub.songs(&rows) });
            Ok(())
        }
        Ask::GetQueue { page } => {
            let first_index = page.saturating_mul(companion::PAGE);
            let (total, rows) = desk.queue(first_index, companion::PAGE);
            out.say(Say::QueuePage { page, pages: companion::pages(total), total, first_index, items: hub.songs(&rows) });
            Ok(())
        }
        Ask::GetArt { art_hash } => {
            let (id, _) = lock(&hub.names).cover_of(&art_hash).ok_or(Trouble::NotFound)?;
            cover(hub, out, id);
            Ok(())
        }
        // (Answered where it is read.)
        Ask::Ping { .. } => Ok(()),
    }
}

// ---- This noobify's own player and library.

/// Songs the phone liked, or no longer does, for the window to carry out as its own
/// heart would (it knows what goes with it: see `App::set_liked`).
static LIKES: Mutex<Vec<Track>> = Mutex::new(Vec::new());
/// Songs liked on Spotify and not unliked here, as the window knows them; counted.
static LIKED_THERE: Mutex<(u64, Option<HashSet<String>>)> = Mutex::new((0, None));

/// For the window, each frame: the songs to like or unlike.
pub fn take_likes() -> Vec<Track> {
    std::mem::take(&mut lock(&LIKES))
}

/// For the window, each frame: the songs liked on Spotify, asked for now and then while
/// the phone is connected.
pub fn liked_there(liked: impl FnOnce() -> HashSet<String>) {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    if !session().connected() {
        return;
    }
    let mut asked = lock(&ASKED);
    if asked.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
        return;
    }
    *asked = Some(Instant::now());
    let liked = liked();
    let mut there = lock(&LIKED_THERE);
    if there.1.as_ref() != Some(&liked) {
        *there = (there.0 + 1, Some(liked));
    }
}

/// What the liked songs go by among the playlists.
const LIKED: &str = "liked";
/// A cover's longer side, at most.
const COVER_PX: u32 = 640;

type Liked = Option<((u64, u64), Arc<HashSet<String>>)>;

#[derive(Default)]
struct Live {
    /// The liked songs, as of the library's last change.
    liked: Mutex<Liked>,
}

fn player() -> Result<crate::player::PlayerHandle, Trouble> {
    crate::remote::player().ok_or(Trouble::NotReady)
}

impl Pausable for Live {
    fn sounding(&self) -> bool {
        player().is_ok_and(|p| {
            let s = lock(&p.state);
            s.playing || s.loading
        })
    }
    fn pause(&self) {
        if let Ok(p) = player() {
            p.pause_here();
        }
    }
}

impl Desk for Live {
    fn name(&self) -> String {
        crate::lan_server::device_name()
    }

    fn now(&self) -> Option<Playing> {
        use crate::player::Repeat;
        let p = player().ok()?;
        let volume = p.volume();
        let s = lock(&p.state);
        let (queue_index, queue_len) = s.place();
        let repeat = match s.repeat {
            Repeat::Off => Repeats::Off,
            Repeat::All => Repeats::All,
            Repeat::Track => Repeats::One,
        };
        Some(Playing { playing: s.playing, loading: s.loading, pos_ms: s.position_ms(), dur_ms: s.length_ms(), repeat, shuffle: s.shuffle(), volume, track: s.current().cloned(), queue_index, queue_len })
    }

    fn act(&self, act: Act) -> Result<(), Trouble> {
        use crate::player::Repeat;
        let p = player()?;
        let (playing, loading) = {
            let s = lock(&p.state);
            (s.playing, s.loading)
        };
        match act {
            Act::Play if !playing => p.toggle(),
            Act::Play => {}
            Act::Pause if playing => p.toggle(),
            Act::Pause if loading => p.pause_here(),
            Act::Pause => {}
            Act::Next => p.next(),
            Act::Prev => p.prev(),
            Act::Seek(ms) => p.seek(ms),
            Act::Volume(v) => crate::remote::set_volume(&p, v),
            Act::Songs(songs, at) => p.play_tracks(songs, at),
            Act::Place(place, uri) => {
                let (index, there) = lock(&p.state).in_order(place, 1).pop().ok_or(Trouble::NotFound)?;
                p.jump(index, uri.as_deref().unwrap_or(&there.uri));
            }
            Act::QueueNext(t) => p.enqueue(t, true),
            Act::Like(t) => {
                lock(&LIKES).push(t);
                crate::remote::repaint();
            }
            Act::Repeat(r) => {
                // (A guest of a party hears its host's order: their own stays as it was.)
                if crate::along::capability().can(crate::along::Action::Repeat) {
                    p.set_repeat(match r {
                        Repeats::Off => Repeat::Off,
                        Repeats::All => Repeat::All,
                        Repeats::One => Repeat::Track,
                    });
                }
            }
            Act::Shuffle(on) => p.shuffle_to(on),
        }
        Ok(())
    }

    fn queue(&self, from: usize, n: usize) -> (usize, Vec<Track>) {
        let Ok(p) = player() else { return (0, Vec::new()) };
        let s = lock(&p.state);
        (s.place().1, s.in_order(from, n).into_iter().map(|(_, t)| t).collect())
    }

    fn lists(&self) -> Vec<(String, String, usize)> {
        let liked = crate::youtube::saved().len();
        std::iter::once((LIKED.to_owned(), "Liked Songs".to_owned(), liked)).chain(crate::library::own_lists().into_iter().map(|(id, name)| (id.clone(), name.trim_matches('"').to_owned(), crate::youtube::extras(&id).len()))).collect()
    }

    fn songs(&self, list: &str) -> Vec<Track> {
        if list == LIKED { crate::youtube::saved() } else { crate::youtube::extras(list) }
    }

    fn liked(&self) -> Arc<HashSet<String>> {
        let there = lock(&LIKED_THERE);
        let of = (crate::store::library_edits(), there.0);
        let mut kept = lock(&self.liked);
        if let Some((was, set)) = kept.as_ref().filter(|(was, _)| *was == of) {
            let _ = was;
            return set.clone();
        }
        let set: HashSet<String> = crate::youtube::saved().into_iter().map(|t| t.uri).chain(there.1.iter().flatten().cloned()).collect();
        let set = Arc::new(set);
        *kept = Some((of, set.clone()));
        set
    }

    fn lyrics(&self, t: &Track) -> Vec<(Option<u32>, String)> {
        // (The window looks them up as the song plays, and keeps them: asked for again
        // only once it plainly has not.)
        let mut kept = None;
        for _ in 0..8 {
            kept = crate::lyrics_on_disk(t);
            let on = self.now().and_then(|n| n.track).is_some_and(|now| now.uri == t.uri);
            if kept.is_some() || !on {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        let lines = kept.unwrap_or_else(|| crate::lyrics::fetch(t));
        // (Moved as the listener set them for this audio.)
        let by = crate::lyrics::offset(&t.uri, &crate::lyrics::audio_heard(t, None)) as i64;
        lines.into_iter().map(|(ms, text)| (ms.map(|ms| (ms as i64 + by).clamp(0, u32::MAX as i64) as u32), text)).collect()
    }

    fn cover(&self, art: &str) -> Option<Vec<u8>> {
        jpeg(&crate::art::picture(art).ok()?)
    }
}

/// A picture made again as a JPEG no larger than is sent: its pixels, and nothing else
/// its file may say (where it was made, or by whom).
fn jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut picture = crate::decode::cover(bytes).ok()?;
    if picture.width().max(picture.height()) > COVER_PX {
        picture = picture.resize(COVER_PX, COVER_PX, image::imageops::FilterType::CatmullRom);
    }
    let rgb = picture.to_rgb8();
    [85, 60, 30].into_iter().find_map(|quality| {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).ok()?;
        (out.len() <= companion::MOST_ART).then_some(out)
    })
}

#[cfg(test)]
#[path = "companion_live_tests.rs"]
mod tests;
