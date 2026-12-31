//! The whole way: a phone of the tests' own (a WebSocket client that knows the contract
//! and nothing else), a real server on loopback, and a player that plays a tone into
//! speakers that are a clock. No sound device is opened, and nothing is heard.

use super::*;
use crate::companion::tests::{gives_away, secret, songs};
use crate::companion::{AudioHead, FIRST};
use crate::companion_audio::tests::{Heard, like_a_tone, rms};
use crate::lan::{self, Keys};
use crate::lan_index::Library;
use crate::lan_server::{Limits, Server, Source};
use crate::output::Deck;
use serde_json::{Value, json};

/// A player: its queue, and a thread that keeps a tone in the deck while it plays.
struct Machine {
    deck: Deck,
    playing: AtomicBool,
    /// Not yet there to play anything (noobify is starting).
    starting: AtomicBool,
    over: AtomicBool,
    queue: Mutex<(Vec<Track>, usize)>,
    from: Mutex<(u32, Instant)>,
    volume: Mutex<f32>,
    liked: Mutex<HashSet<String>>,
    /// When it was paused by the guard.
    guarded: Mutex<Vec<Instant>>,
    acts: Mutex<Vec<String>>,
}

impl Machine {
    fn new(link: &Arc<Link>) -> Arc<Self> {
        let m = Arc::new(Self {
            deck: crate::output::tests::clocked(link, 0.8),
            playing: AtomicBool::new(false),
            starting: AtomicBool::new(false),
            over: AtomicBool::new(false),
            queue: Mutex::new((songs(), 0)),
            from: Mutex::new((0, Instant::now())),
            volume: Mutex::new(0.8),
            liked: Default::default(),
            guarded: Default::default(),
            acts: Default::default(),
        });
        let on = m.clone();
        std::thread::spawn(move || {
            let mut n = 0i64;
            while !on.over.load(Ordering::Acquire) {
                if !on.playing.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                }
                let block: Vec<f32> = crate::companion_audio::tests::sine(440.0, 0.5, 48_000, n, 480).into_iter().flat_map(|v| [v, v * 0.5]).collect();
                on.deck.write(&block, || !on.playing.load(Ordering::Acquire));
                n += 480;
            }
        });
        m
    }

    fn set(&self, playing: bool) {
        *lock(&self.from) = (self.pos(), Instant::now());
        self.playing.store(playing, Ordering::Release);
        self.deck.pause(!playing);
    }

    fn pos(&self) -> u32 {
        let from = lock(&self.from);
        from.0 + if self.playing.load(Ordering::Acquire) { from.1.elapsed().as_millis() as u32 } else { 0 }
    }

    fn begin(&self, at_ms: u32) {
        self.deck.clear();
        *lock(&self.from) = (at_ms, Instant::now());
    }
}

impl Pausable for Machine {
    fn sounding(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }
    fn pause(&self) {
        lock(&self.guarded).push(Instant::now());
        self.set(false);
    }
}

impl Desk for Machine {
    fn name(&self) -> String {
        "Living Room".into()
    }
    fn now(&self) -> Option<Playing> {
        if self.starting.load(Ordering::Acquire) {
            return None;
        }
        let q = lock(&self.queue);
        Some(Playing { playing: self.sounding(), loading: false, pos_ms: self.pos(), dur_ms: 215_000, repeat: Repeats::Off, shuffle: false, volume: *lock(&self.volume), track: q.0.get(q.1).cloned(), queue_index: Some(q.1), queue_len: q.0.len() })
    }
    fn act(&self, act: Act) -> Result<(), Trouble> {
        let said = match act {
            Act::Play => { self.set(true); "play".into() }
            Act::Pause => { self.set(false); "pause".into() }
            Act::Next | Act::Prev => {
                let mut q = lock(&self.queue);
                q.1 = (q.1 + 1) % q.0.len();
                drop(q);
                self.begin(0);
                "skip".into()
            }
            Act::Seek(ms) => { self.begin(ms); format!("seek {ms}") }
            Act::Volume(v) => { *lock(&self.volume) = v; format!("volume {v}") }
            Act::Songs(songs, at) => {
                let said = format!("songs {} from {}", songs.len(), songs[at].uri);
                *lock(&self.queue) = (songs, at);
                self.begin(0);
                self.set(true);
                said
            }
            Act::Place(at, uri) => { lock(&self.queue).1 = at; self.begin(0); self.set(true); format!("place {at} {uri:?}") }
            Act::QueueNext(t) => format!("next {}", t.uri),
            Act::Like(t) => { lock(&self.liked).insert(t.uri.clone()); format!("like {}", t.uri) }
            Act::Repeat(r) => format!("repeat {r:?}"),
            Act::Shuffle(on) => format!("shuffle {on}"),
        };
        lock(&self.acts).push(said);
        Ok(())
    }
    fn queue(&self, from: usize, n: usize) -> (usize, Vec<Track>) {
        if self.starting.load(Ordering::Acquire) {
            return (0, Vec::new());
        }
        let q = lock(&self.queue);
        (q.0.len(), q.0.iter().skip(from).take(n).cloned().collect())
    }
    fn lists(&self) -> Vec<(String, String, usize)> {
        vec![("spotify:playlist:0".into(), "Evening".into(), 250)]
    }
    fn songs(&self, _: &str) -> Vec<Track> {
        (0..250).map(|i| Track { uri: format!("youtube:list{i:07}"), name: format!("Song {i}"), ..songs()[i % 6].clone() }).collect()
    }
    fn liked(&self) -> Arc<HashSet<String>> {
        Arc::new(lock(&self.liked).clone())
    }
    fn lyrics(&self, _: &Track) -> Vec<(Option<u32>, String)> {
        vec![(Some(1_000), "A line, from https://example.com/words".into())]
    }
    fn cover(&self, art: &str) -> Option<Vec<u8>> {
        assert!(art.starts_with("https://") || art.starts_with('/'), "asked for by its own address, here");
        Some(vec![0xff, 0xd8, 0xff, 0xd9])
    }
}

struct Here(Option<Arc<Hub>>);

impl Source for Here {
    fn library(&self) -> Arc<Library> {
        Arc::default()
    }
    fn device_name(&self) -> String {
        "Living Room".into()
    }
    fn app_made(&self, _: &crate::origin::Ids) -> bool {
        false
    }
    fn companion(&self) -> Option<Arc<Hub>> {
        self.0.clone()
    }
}

struct Rig {
    server: Option<Server>,
    link: Arc<Link>,
    machine: Arc<Machine>,
    session: Arc<Session>,
}

impl Rig {
    fn new() -> Self {
        let link = Arc::new(Link::new());
        let machine = Machine::new(&link);
        let session = Arc::new(Session::default());
        let hub = Hub::new(secret(), link.clone(), machine.clone(), session.clone());
        Self { server: Some(serve(Some(hub))), link, machine, session }
    }
    fn port(&self) -> u16 {
        self.server.as_ref().unwrap().port()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.machine.over.store(true, Ordering::Release);
        self.machine.playing.store(false, Ordering::Release);
        if let Some(server) = self.server.take() {
            server.stop();
        }
    }
}

fn serve(hub: Option<Arc<Hub>>) -> Server {
    Server::start("127.0.0.1:0".parse().unwrap(), Keys::derive(&secret()), Arc::new(Here(hub)), Limits::default(), Box::new(crate::now_secs)).unwrap()
}

/// A request for the companion, signed with `key`; what is answered, to the end of its
/// head.
fn request(port: u16, key: [u8; 16], nonce: [u8; 16], upgrade: bool) -> (TcpStream, String) {
    let (time, nonce) = (crate::now_secs().to_string(), lan::hex(&nonce));
    let auth = Keys::derive(&key).sign("GET", "/v1/companion", None, &time, &nonce);
    let more = if upgrade { "Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n" } else { "" };
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_nodelay(true).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(format!("GET /v1/companion HTTP/1.1\r\nHost: x\r\n{more}X-Noobify-Time: {time}\r\nX-Noobify-Nonce: {nonce}\r\nX-Noobify-Auth: {auth}\r\n\r\n").as_bytes()).unwrap();
    let mut head = Vec::new();
    let mut one = [0u8];
    while !head.ends_with(b"\r\n\r\n") && s.read(&mut one).unwrap() == 1 {
        head.push(one[0]);
    }
    (s, String::from_utf8(head).unwrap())
}

struct Phone {
    ws: WebSocket<TcpStream>,
    up: Sealer,
    down: Opener,
    opened: u64,
    pings: u64,
    pinged: Instant,
    /// All that was said, as JSON, and every sound frame.
    said: Vec<(Instant, Value)>,
    sound: Vec<(Instant, AudioHead, Vec<u8>)>,
    closed: Option<u16>,
}

impl Phone {
    fn new(rig: &Rig) -> Self {
        let nonce = random();
        let (s, head) = request(rig.port(), secret(), nonce, true);
        assert!(head.starts_with("HTTP/1.1 101 "), "{head}");
        assert!(head.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{head}");
        let proof = Keys::derive(&secret()).proof(&lan::hex(&nonce), 101, b"");
        assert!(head.contains(&format!("X-Noobify-Proof: {proof}\r\n")), "{head}");
        s.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        let mut ws = WebSocket::from_raw_socket(s, Role::Client, None);
        let hello = loop {
            match ws.read() {
                Ok(Message::Binary(b)) => break b,
                Err(tungstenite::Error::Io(_)) => {}
                other => panic!("{other:?}"),
            }
        };
        assert_eq!((hello.len(), hello[0], hello[1]), (18, 0, 1));
        let (c2s, s2c) = companion::derive(&secret(), &nonce, &hello[2..].try_into().unwrap());
        Self { ws, up: Sealer::new(&c2s), down: Opener::new(&s2c), opened: 0, pings: 0, pinged: Instant::now(), said: Vec::new(), sound: Vec::new(), closed: None }
    }

    fn come(rig: &Rig) -> Self {
        let mut p = Self::new(rig);
        p.ping();
        p.until("the first state", |p| p.last("state").is_some());
        assert_eq!(p.said[0].1["type"], "welcome");
        p
    }

    fn frame(&mut self, ask: Value) -> Vec<u8> {
        self.up.seal(companion::CONTROL, ask.to_string().as_bytes()).unwrap()
    }

    fn raw(&mut self, frame: Vec<u8>) {
        let _ = self.ws.send(Message::Binary(frame.into()));
    }

    fn ask(&mut self, ask: Value) {
        let f = self.frame(ask);
        self.raw(f);
    }

    fn ping(&mut self) {
        self.pings += 1;
        self.pinged = Instant::now();
        let seen = self.opened.checked_sub(1);
        self.ask(json!({"type": "ping", "n": self.pings, "seen": seen}));
    }

    /// Takes what is there, and pings each second.
    fn look(&mut self) {
        if self.pinged.elapsed() > Duration::from_secs(1) {
            self.ping();
        }
        match self.ws.read() {
            Ok(Message::Binary(b)) => {
                let (kind, plain) = self.down.open(&b).expect("every frame opens, in order");
                self.opened += 1;
                if kind == companion::CONTROL {
                    let text = std::str::from_utf8(&plain).unwrap();
                    assert_eq!(gives_away(text), None, "{text}");
                    self.said.push((Instant::now(), serde_json::from_str(text).unwrap()));
                } else {
                    let (head, packet) = plain.split_at(companion::AUDIO_HEAD);
                    self.sound.push((Instant::now(), AudioHead::read(head).unwrap(), packet.to_vec()));
                }
            }
            Ok(Message::Close(Some(f))) => self.closed = Some(f.code.into()),
            Ok(_) | Err(tungstenite::Error::Io(_)) => {}
            Err(_) if self.closed.is_none() => self.closed = Some(0),
            Err(_) => {}
        }
    }

    #[track_caller]
    fn until(&mut self, what: &str, is: impl Fn(&Self) -> bool) {
        let begun = Instant::now();
        while !is(self) {
            assert!(begun.elapsed() < Duration::from_secs(10), "{what} never came; said last: {:?}", self.said.last());
            self.look();
        }
    }

    fn pass(&mut self, time: Duration) {
        let begun = Instant::now();
        while begun.elapsed() < time {
            self.look();
        }
    }

    fn last(&self, kind: &str) -> Option<&Value> {
        self.said.iter().rev().map(|(_, v)| v).find(|v| v["type"] == kind)
    }

    fn playing_there(&mut self) {
        let id = self.last("state").unwrap()["track"]["id"].clone();
        self.ask(json!({"type": "play_track", "id": id}));
        self.until("sound", |p| p.sound.len() > 5);
    }
}

/// Another key, a request used again, one with no key at all: 401, unproven, and no
/// connection. One that asks for no WebSocket is told to; with no player there, 404.
#[test]
fn only_the_phone_that_was_linked_gets_in() {
    let rig = Rig::new();
    let (_, head) = request(rig.port(), [9; 16], random(), true);
    assert!(head.starts_with("HTTP/1.1 401 ") && !head.contains("Proof"), "{head}");
    let nonce = random();
    assert!(request(rig.port(), secret(), nonce, true).1.starts_with("HTTP/1.1 101 "));
    let (_, head) = request(rig.port(), secret(), nonce, true);
    assert!(head.starts_with("HTTP/1.1 401 ") && !head.contains("Proof"), "{head}");
    let (_, head) = request(rig.port(), secret(), random(), false);
    assert!(head.starts_with("HTTP/1.1 426 ") && head.contains("Proof"), "{head}");
    let none = serve(None);
    assert!(request(none.port(), secret(), random(), true).1.starts_with("HTTP/1.1 404 "));
    none.stop();
}

/// A song tapped on the phone plays on the phone: it is told so, and hears the tone, at
/// full scale whatever the volume here, each frame in its place. Until then, and once it
/// is given back to the computer, not one frame of sound is sent. Then a song tapped
/// leaves it there, as was said.
#[test]
fn a_song_tapped_on_the_phone_sounds_on_the_phone() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    rig.machine.set(true);
    phone.pass(Duration::from_millis(400));
    assert_eq!(phone.last("state").unwrap()["output"], "pc");
    assert!(phone.sound.is_empty(), "the computer plays: nothing is sent");
    phone.playing_there();
    phone.until("a second of it", |p| p.sound.len() > 60);
    let state = phone.last("state").unwrap();
    assert_eq!((&state["output"], &state["playing"]), (&json!("phone"), &json!(true)));
    let epoch = phone.sound.last().unwrap().1.epoch;
    let mine: Vec<_> = phone.sound.iter().filter(|s| s.1.epoch == epoch).collect();
    assert!(mine.len() > 40);
    let mut heard = Heard::new();
    let mut pcm = Vec::new();
    for (i, (_, head, packet)) in mine.iter().enumerate() {
        assert_eq!((head.pts_ms, head.codec, head.flags), (i as u64 * 20, companion::OPUS, if i == 0 { FIRST } else { 0 }));
        pcm.extend(heard.frame(packet));
    }
    assert!(phone.sound.windows(2).all(|w| w[1].1.seq == w[0].1.seq + 1));
    let left: Vec<f32> = pcm.iter().step_by(2).skip(5_000).copied().collect();
    assert!(like_a_tone(&left, 440.0) > 0.98, "{}", like_a_tone(&left, 440.0));
    assert!((rms(&left) - 0.5 / 2f64.sqrt()).abs() < 0.02, "full scale: {}", rms(&left));
    // (What sounds is said to be where it is in the song.)
    assert!(state["pos_pts_ms"].is_u64());

    phone.ask(json!({"type": "set_output", "output": "pc"}));
    phone.until("the computer again", |p| p.last("state").unwrap()["output"] == "pc");
    let sent = phone.sound.len();
    phone.pass(Duration::from_millis(500));
    assert_eq!(phone.sound.len(), sent);
    let id = phone.last("state").unwrap()["track"]["id"].clone();
    phone.ask(json!({"type": "play_track", "id": id}));
    phone.pass(Duration::from_millis(500));
    assert_eq!((phone.sound.len(), rig.link.target()), (sent, OutputTarget::Speakers), "as was said");
    phone.ask(json!({"type": "set_output", "output": "phone"}));
    phone.until("the phone again", |p| p.sound.len() > sent + 3);
}

/// The music handed to the phone and taken back at this computer: the phone hears of each
/// within moments, by the state it is sent anyway, and has the sound only while it is its.
/// (Its window calls the same two: see `views::audio_popover`.)
#[test]
fn the_computer_hands_the_music_to_the_phone_and_takes_it_back() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    rig.machine.set(true);
    assert_eq!(phone.last("state").unwrap()["output"], "pc");
    for _ in 0..2 {
        let sent = phone.sound.len();
        rig.link.set_target(OutputTarget::CompanionOnly);
        phone.until("the music, on the phone", |p| p.last("state").unwrap()["output"] == "phone" && p.sound.len() > sent + 10);
        rig.link.set_target(OutputTarget::Speakers);
        let asked = Instant::now();
        phone.until("the word that it is back", |p| p.last("state").unwrap()["output"] == "pc");
        assert!(asked.elapsed() < Duration::from_secs(1), "{:?}", asked.elapsed());
        let sent = phone.sound.len();
        phone.pass(Duration::from_millis(400));
        assert_eq!(phone.sound.len(), sent, "nothing more is sent");
        assert_eq!(phone.last("state").unwrap()["playing"], true, "and it plays on here");
    }
    assert_eq!(phone.last("welcome").unwrap()["name"], "Living Room", "what \"Playing on\" says there");
}

/// Whether the phone is connected, and what it is called: as it says itself in a ping,
/// cleaned; "your phone" for one that doesn't; and never the name of the one before it.
#[test]
fn the_window_knows_which_phone_is_connected() {
    let wait = |what: &str, is: &dyn Fn() -> bool| {
        let begun = Instant::now();
        while !is() {
            assert!(begun.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let rig = Rig::new();
    assert!(!rig.session.connected());
    let mut phone = Phone::come(&rig);
    assert_eq!((rig.session.connected(), rig.session.name()), (true, "your phone".to_owned()));
    phone.ask(json!({"type": "ping", "n": 50, "seen": 0, "name": format!(" Mia\u{2019}s\n iPhone\u{202e} {}", "x".repeat(200))}));
    wait("its name", &|| rig.session.name().starts_with("Mia\u{2019}s iPhone x"));
    assert_eq!(rig.session.name().chars().count(), MOST_NAME);
    phone.ask(json!({"type": "ping", "n": 51, "seen": 1, "name": ""}));
    phone.until("an answer", |p| p.last("pong").is_some_and(|p| p["n"] == 51));
    assert!(rig.session.name().starts_with("Mia"), "a name of nothing is none");
    drop(phone);
    wait("that it is gone", &|| !rig.session.connected());
    let _other = Phone::come(&rig);
    assert_eq!((rig.session.connected(), rig.session.name()), (true, "your phone".to_owned()));
}

/// Everything the phone may ask is done, by the ids it was given; ids it wasn't, and
/// things nobody knows, are answered with an error and change nothing. Nothing in all of
/// it says where a song is from (`Phone::look`).
#[test]
fn the_phone_steers_the_player_and_browses_by_ids_alone() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    phone.until("the words", |p| p.last("lyrics").is_some());
    assert_eq!(phone.last("lyrics").unwrap()["lines"][0], json!({"ms": 1_000, "text": "A line, from"}));
    phone.until("the cover", |p| p.last("art").is_some());
    assert_eq!(phone.last("art").unwrap()["data"], "/9j/2Q==");
    for ask in [json!({"type": "get_playlists"}), json!({"type": "get_queue"})] {
        phone.ask(ask);
    }
    phone.until("both pages", |p| p.last("playlists").is_some() && p.last("queue_page").is_some());
    let list = phone.last("playlists").unwrap()["items"][0].clone();
    assert_eq!((&list["title"], &list["count"]), (&json!("Evening"), &json!(250)));
    phone.ask(json!({"type": "get_playlist_tracks", "context_id": list["id"], "page": 2}));
    phone.until("the third page", |p| p.last("playlist_tracks").is_some());
    let page = phone.last("playlist_tracks").unwrap().clone();
    assert_eq!((page["items"].as_array().unwrap().len(), &page["pages"], &page["total"]), (50, &json!(3), &json!(250)));
    let queue = phone.last("queue_page").unwrap()["items"].clone();
    assert_eq!(queue.as_array().unwrap().len(), 6);
    let id = &queue[3]["id"];
    for ask in [
        json!({"type": "queue_next", "id": id}),
        json!({"type": "toggle_like", "id": id}),
        json!({"type": "set_pc_volume", "volume": 7.0}),
        json!({"type": "set_repeat", "repeat": "one"}),
        json!({"type": "set_shuffle", "shuffle": true}),
        json!({"type": "play_queue_index", "index": 3, "id": id}),
        json!({"type": "play_track", "id": page["items"][4]["id"], "context_id": list["id"]}),
        json!({"type": "seek", "pos_ms": 60_000}),
        json!({"type": "pause"}),
    ] {
        phone.ask(ask);
    }
    phone.until("the pause", |_| lock(&rig.machine.acts).last().is_some_and(|a| a == "pause"));
    assert_eq!(*lock(&rig.machine.acts), ["next deezer:3135556", "like deezer:3135556", "volume 1", "repeat One", "shuffle true", "place 3 Some(\"deezer:3135556\")", "songs 250 from youtube:list0000204", "seek 60000", "pause"]);
    phone.until("the state of it", |p| p.last("state").is_some_and(|s| s["playing"] == false && s["pc_volume"] == 1.0 && s["queue_index"] == 204));
    let done = lock(&rig.machine.acts).len();
    for (ask, code) in [
        (json!({"type": "play_track", "id": "youtube:dQw4w9WgXcQ"}), "not_found"),
        (json!({"type": "play_track", "id": "0123456789abcdef"}), "not_found"),
        (json!({"type": "play_queue_index", "index": 9_999}), "not_found"),
        (json!({"type": "get_art", "art_hash": "0123456789abcdef"}), "not_found"),
        (json!({"type": "quit"}), "bad_message"),
    ] {
        phone.said.clear();
        phone.ask(ask);
        phone.until(code, |p| p.last("error").is_some());
        assert_eq!(phone.last("error").unwrap()["code"], code);
    }
    assert_eq!(lock(&rig.machine.acts).len(), done);
}

/// A frame sent again, out of order, sealed with another key, or not sealed: the
/// connection ends there, and what it asked isn't done.
#[test]
fn a_frame_that_is_not_the_next_ends_the_connection() {
    type Bad = fn(&mut Phone) -> Vec<u8>;
    let bad: [(&str, Bad); 4] = [
        ("again", |p| { let f = p.frame(json!({"type": "ping", "n": 0, "seen": null})); p.raw(f.clone()); f }),
        ("one left out", |p| { p.frame(json!({"type": "play"})); p.frame(json!({"type": "play"})) }),
        ("another key", |p| { let n = p.up.count(); let mut s = Sealer::new(&[3; 32]); (0..n).for_each(|_| { s.seal(1, b"").unwrap(); }); s.seal(1, br#"{"type":"play"}"#).unwrap() }),
        ("unsealed", |_| br#"{"type":"play"}"#.to_vec()),
    ];
    let rig = Rig::new();
    for (name, bad) in bad {
        let mut phone = Phone::come(&rig);
        let f = bad(&mut phone);
        phone.raw(f);
        phone.until(name, |p| p.closed.is_some());
        assert_eq!(phone.closed, Some(REFUSED), "{name}");
        assert!(lock(&rig.machine.acts).is_empty(), "{name}");
    }
}

/// A seek, a skip and a pause are known on the phone, by the new epoch, within 80 ms of
/// being asked, and nothing of the epoch before comes after.
#[test]
fn a_seek_reaches_the_phone_within_80_ms() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    phone.playing_there();
    let mut took = Vec::new();
    for ask in [json!({"type": "seek", "pos_ms": 30_000}), json!({"type": "next"}), json!({"type": "seek", "pos_ms": 9_000}), json!({"type": "prev"}), json!({"type": "pause"})] {
        phone.pass(Duration::from_millis(300));
        let was = phone.last("state").unwrap()["epoch"].as_u64().unwrap();
        let begun = Instant::now();
        phone.ask(ask.clone());
        phone.until("the new epoch", |p| p.last("state").unwrap()["epoch"].as_u64().unwrap() > was);
        took.push(begun.elapsed());
        let sound = phone.sound.len();
        phone.pass(Duration::from_millis(200));
        assert!(phone.sound[sound..].iter().all(|s| s.1.epoch as u64 > was), "{ask}: sound of before");
        assert_eq!(phone.sound.len() == sound, ask["type"] == "pause", "{ask}");
    }
    println!("epochs known after {took:?}");
    took.sort();
    assert!(took[2] <= Duration::from_millis(80), "{took:?}");
}

/// The phone is gone from one moment to the next, as its battery ends or the Wi-Fi does:
/// the music pauses within 5.5 s, and the speakers here are not what plays, then or
/// later, though something should start it again.
#[test]
fn a_phone_gone_at_once_pauses_and_the_speakers_stay_silent() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    phone.playing_there();
    phone.pass(Duration::from_millis(1_200));
    let gone = Instant::now();
    drop(phone);
    while rig.machine.sounding() {
        assert_eq!(rig.link.target(), OutputTarget::CompanionOnly, "silent all the while");
        assert!(gone.elapsed() < Duration::from_millis(5_500), "still playing after {:?}", gone.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("paused {:?} after the phone was gone", gone.elapsed());
    assert!(gone.elapsed() > Duration::from_secs(3), "a short loss of it is waited out: {:?}", gone.elapsed());
    // (A listening party, say.)
    rig.machine.set(true);
    std::thread::sleep(Duration::from_millis(900));
    assert!(!rig.machine.sounding() && rig.link.target() == OutputTarget::CompanionOnly);
    assert_eq!(lock(&rig.machine.guarded).len(), 2);
}

/// The phone still there to look at, but no longer taking anything (asleep, or its
/// program stuck): the same, whether it says nothing or goes on pinging without having
/// opened a thing since.
#[test]
fn a_phone_that_stops_reading_pauses_the_music() {
    let mut rigs = Vec::new();
    for pings in [false, true] {
        rigs.push(std::thread::spawn(move || {
            let rig = Rig::new();
            let mut phone = Phone::come(&rig);
            phone.playing_there();
            phone.ping();
            let stuck = Instant::now();
            let mut pinged = Instant::now();
            while rig.machine.sounding() {
                assert!(stuck.elapsed() < Duration::from_millis(5_500), "still playing after {:?}", stuck.elapsed());
                assert_eq!(rig.link.target(), OutputTarget::CompanionOnly);
                if pings && pinged.elapsed() > Duration::from_millis(500) {
                    phone.ping();
                    pinged = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            println!("paused {:?} after the phone stopped reading (pinging: {pings})", stuck.elapsed());
            assert_eq!(rig.link.target(), OutputTarget::CompanionOnly);
        }));
    }
    rigs.into_iter().for_each(|r| r.join().unwrap());
}

/// A phone that hears is left to hear: well past the five seconds, nothing pauses, and
/// all of the sound is there.
#[test]
fn a_phone_that_hears_is_never_paused() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    phone.playing_there();
    let (at, had) = (Instant::now(), phone.sound.len());
    phone.pass(Duration::from_secs(7));
    assert!(rig.machine.sounding() && lock(&rig.machine.guarded).is_empty());
    let frames = (phone.sound.len() - had) as f64;
    let due = at.elapsed().as_secs_f64() * 50.0;
    assert!((frames - due).abs() < 15.0, "{frames} frames, {due:.0} due");
    let epoch = phone.sound[had].1.epoch;
    assert!(phone.sound[had..].iter().all(|s| s.1.epoch == epoch), "in one piece");
}

/// The phone comes back while its old connection is still thought to be there: the new
/// one is it, and the music goes on there. One that never showed it has the key takes
/// nobody's place.
#[test]
fn a_phone_that_comes_back_takes_its_own_place() {
    let rig = Rig::new();
    let mut old = Phone::come(&rig);
    old.playing_there();
    let _silent = Phone::new(&rig);
    let had = old.sound.len();
    old.until("more", |p| p.sound.len() > had + 10);
    let mut new = Phone::come(&rig);
    new.until("sound", |p| p.sound.len() > 10);
    assert_eq!(new.sound[0].1.seq, 0);
    old.until("the end", |p| p.closed.is_some());
    assert_eq!(old.closed, Some(REPLACED));
    assert!(rig.machine.sounding());
}

/// Asked for before there is a player: not ready, whichever way a song is asked for (not
/// that there is no such place), and the music stays where it is heard.
#[test]
fn a_song_asked_for_too_early_is_not_ready() {
    let rig = Rig::new();
    let mut phone = Phone::come(&rig);
    let id = phone.last("state").unwrap()["track"]["id"].clone();
    rig.machine.starting.store(true, Ordering::Release);
    for ask in [json!({"type": "play_track", "id": id}), json!({"type": "play_queue_index", "index": 0}), json!({"type": "play_queue_index", "index": 0, "id": id})] {
        phone.said.clear();
        phone.ask(ask.clone());
        phone.until("an error", |p| p.last("error").is_some());
        assert_eq!(phone.last("error").unwrap()["code"], "not_ready", "{ask}");
    }
    assert_eq!(rig.link.target(), OutputTarget::Speakers);
    assert!(lock(&rig.machine.acts).is_empty());
}

/// noobify closing (or a new code made) tells the phone so: 1001, on which it tries again,
/// and never 4400, on which it doesn't. It doesn't hold the closing up.
#[test]
fn a_server_that_stops_says_so() {
    let mut rig = Rig::new();
    let mut phone = Phone::come(&rig);
    phone.playing_there();
    let begun = Instant::now();
    rig.server.take().unwrap().stop();
    assert!(begun.elapsed() < Duration::from_secs(1), "{:?}", begun.elapsed());
    phone.until("the close", |p| p.closed.is_some());
    assert_eq!(phone.closed, Some(GOING));
}

/// A cover of any size and kind goes out as a small JPEG, with nothing of its file's.
#[test]
fn a_cover_goes_out_as_a_small_jpeg() {
    let mut noise = 1u32;
    let picture = image::RgbImage::from_fn(1500, 1200, |_, _| {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgb([(noise >> 24) as u8, (noise >> 16) as u8, (noise >> 8) as u8])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let out = jpeg(png.get_ref()).unwrap();
    assert!(out.len() <= companion::MOST_ART && out.starts_with(&[0xff, 0xd8]), "{}", out.len());
    let back = image::load_from_memory(&out).unwrap();
    assert_eq!((back.width(), back.height()), (640, 512));
    assert!(jpeg(b"no picture").is_none());
}
