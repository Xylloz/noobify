//! The contract's test vectors (docs/companion-stream-v1.vectors.json): made here, and
//! held to here. Everything in them but the Opus packets is made again by each run and
//! must come out the same; the packets are opened, decoded and listened to.

use super::*;
use crate::companion_audio::tests::{Heard, alike, like_a_tone, rms, sine};
use crate::companion_audio::{FRAME, Opus, RATE};
use crate::lan::{self, hex, unhex};
use serde_json::{Value, json};

const T: u64 = 1767225600;
/// Opus' own delay, in frames: what is decoded comes this much later than what went in.
const LOOKAHEAD: usize = 312;
const TONE_FRAMES: usize = 25;

pub(crate) fn secret() -> [u8; 16] {
    std::array::from_fn(|i| i as u8)
}

fn from(start: u8) -> [u8; 16] {
    std::array::from_fn(|i| start.wrapping_add(i as u8))
}

fn salt() -> [u8; 32] {
    std::array::from_fn(|i| 0xa0 ^ i as u8)
}

fn vectors() -> Value {
    serde_json::from_str(include_str!("../docs/companion-stream-v1.vectors.json")).unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn bytes(v: &Value) -> Vec<u8> {
    text(v).as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect()
}

fn unbase64(s: &str) -> Vec<u8> {
    let six = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("not base64"),
    } as u32;
    let s = s.trim_end_matches('=').as_bytes();
    s.chunks(4)
        .flat_map(|c| {
            let n = c.iter().enumerate().fold(0, |n, (i, &c)| n | six(c) << (18 - 6 * i));
            [(n >> 16) as u8, (n >> 8) as u8, n as u8].into_iter().take(c.len() - 1)
        })
        .collect()
}

/// A song from each place songs come from, with all a track carries of where that is.
pub(crate) fn songs() -> Vec<Track> {
    let of = |uri: &str, name: &str, artists: &str, album: &str, art: Option<&str>| Track {
        uri: uri.into(),
        name: name.into(),
        artists: artists.into(),
        artist_id: "spotify:artist:0000000000000000000000".into(),
        channel: "https://www.youtube.com/channel/UC0000000000000000000000".into(),
        uploader: "someone".into(),
        album: album.into(),
        album_id: "deezer:album:302127".into(),
        art: art.map(Into::into),
        art_big: art.map(Into::into),
        duration_ms: 215_000,
        ..Default::default()
    };
    vec![
        of("youtube:dQw4w9WgXcQ", "First Song", "One Artist", "An Album", Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg")),
        of("soundcloud:1234567890", "Second Song (https://soundcloud.com/someone/second)", "Two Artist", "", Some("https://i1.sndcdn.com/artworks-000-t500x500.jpg")),
        of("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Three Artist", "C:\\Users\\someone\\Music\\Album", None),
        of("deezer:3135556", "Fourth Song", "deezer:27", "Album youtu.be/dQw4w9WgXcQ", Some("https://cdn-images.dzcdn.net/images/cover/0/500x500.jpg")),
        of("local:/home/someone/Music/Fifth Song.flac", "Fifth Song", "/home/someone/Music", "Album", Some("/home/someone/Music/cover.jpg")),
        of("file:///D:/Music/Sixth.mp3", "D:\\Music\\Sixth.mp3", "Six \\\\nas\\music", "", None),
    ]
}

/// What must never be in anything said to the phone, in any case of letters.
pub(crate) const NEVER: [&str; 18] = ["youtube:", "soundcloud:", "spotify:", "deezer:", "discogs:", "local:", "file:", "http:", "https:", "://", "www.", "youtu.be/", "ytimg", "sndcdn", "dzcdn", "/home/", "\\\\", ":\\"];

/// Whether `said` gives away where something is.
pub(crate) fn gives_away(said: &str) -> Option<&'static str> {
    let low = said.to_lowercase();
    // (A backslash is two of them in JSON.)
    NEVER.into_iter().find(|n| low.contains(n))
}

fn handshake(name: &str, secret: [u8; 16], nonce: [u8; 16], time: u64, seen: bool) -> Value {
    let (time, nonce) = (time.to_string(), hex(&nonce));
    let auth = lan::Keys::derive(&secret).sign("GET", "/v1/companion", None, &time, &nonce);
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let request = format!("GET /v1/companion HTTP/1.1\r\nHost: 192.168.1.20:47823\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\nX-Noobify-Time: {time}\r\nX-Noobify-Nonce: {nonce}\r\nX-Noobify-Auth: {auth}\r\n\r\n");
    let head = lan::parse_head(&request.as_bytes()[..request.len()]).unwrap();
    let nonces = std::sync::Mutex::new(lan::Nonces::default());
    let ours = lan::Keys::derive(&self::secret());
    if seen {
        assert!(matches!(lan::check(&ours, &nonces, &head, T), lan::Verdict::Pass(_)));
    }
    let (status, body, proven) = match lan::check(&ours, &nonces, &head, T) {
        lan::Verdict::Pass(_) => (101, String::new(), true),
        lan::Verdict::Auth => (401, String::from_utf8(lan::AUTH_BODY.to_vec()).unwrap(), false),
        lan::Verdict::Clock(_) => (401, String::from_utf8(lan::clock_body(T)).unwrap(), true),
        lan::Verdict::Busy(_) => panic!("busy"),
    };
    let accept = (status == 101).then(|| crate::companion_live::accepts(&head).unwrap());
    json!({
        "name": name, "signed_with": hex(&secret), "computer_clock": T, "nonce_seen_before": seen,
        "signed_text": lan::signed_text("GET", "/v1/companion", None, &time, &nonce),
        "request": request, "status": status, "body": body, "sec_websocket_accept": accept,
        "proof": proven.then(|| ours.proof(&nonce, status, body.as_bytes())),
    })
}

fn sealed(way: &str, key: &[u8; 32], counter: u64, kind: u8, plain: &[u8], frame: &[u8]) -> Value {
    let mut iv = [0u8; 12];
    iv[4..].copy_from_slice(&counter.to_be_bytes());
    json!({
        "way": way, "key": hex(key), "counter": counter, "kind": kind, "gcm_nonce": hex(&iv), "aad": hex(&frame[..CLEAR]),
        "plaintext_utf8": (kind == CONTROL).then(|| String::from_utf8(plain.to_vec()).unwrap()),
        "plaintext": hex(plain), "frame": hex(frame),
    })
}

/// Every message there is, as this computer says it.
fn said() -> Vec<Say> {
    let mut names = Names::new(salt());
    let songs: Vec<Song> = songs().iter().enumerate().map(|(i, t)| names.song(t, i % 2 == 0)).collect();
    let list = names.list("list-of-somebodys");
    let art = songs[0].art_hash.clone().unwrap();
    let state = State { seq: 1, epoch: 3, playing: true, loading: false, output: Where::Phone, pc_volume: 0.5, pos_ms: 61_250, pos_pts_ms: Some(1_240), dur_ms: 215_000, repeat: Repeats::Off, shuffle: false, track: Some(songs[0].clone()), queue_index: Some(4), queue_len: 120 };
    vec![
        Say::Welcome { version: VERSION, name: Words::of("Living Room"), run: names.run() },
        Say::State(state.clone()),
        Say::State(State { seq: 2, epoch: 4, playing: false, output: Where::Pc, pos_pts_ms: None, repeat: Repeats::One, shuffle: true, track: None, queue_index: None, queue_len: 0, dur_ms: 0, pos_ms: 0, ..state }),
        Say::Lyrics { id: songs[0].id.clone(), synced: true, lines: vec![Lyric { ms: Some(12_300), text: Words::of("A first line") }, Lyric { ms: Some(15_800), text: Words::of("") }] },
        Say::Lyrics { id: songs[1].id.clone(), synced: false, lines: vec![Lyric { ms: None, text: Words::of("Plain words") }] },
        Say::Playlists { page: 0, pages: 1, total: 1, items: vec![ListRow { id: list.clone(), title: Words::of("Evening"), count: 6 }] },
        Say::PlaylistTracks { context_id: list, page: 0, pages: 1, total: 6, items: songs.clone() },
        Say::QueuePage { page: 1, pages: 2, total: 101, first_index: 100, items: vec![songs[1].clone()] },
        Say::Art { art_hash: art.clone(), mime: Mime::Jpeg, data: Base64::of(&[0xff, 0xd8, 0xff, 0xd9]) },
        Say::ArtMissing { art_hash: art },
        Say::Pong { n: 7 },
        Say::Error { code: Trouble::NotFound },
    ]
}

/// Every message the phone may say.
fn asked() -> Vec<(Value, Ask)> {
    let id = opaque(&salt(), &songs()[0].uri).0;
    let list = opaque(&salt(), "list list-of-somebodys").0;
    vec![
        (json!({"type": "ping", "n": 1, "seen": null}), Ask::Ping { n: 1, seen: None, name: None }),
        (json!({"type": "ping", "n": 2, "seen": 41}), Ask::Ping { n: 2, seen: Some(41), name: None }),
        (json!({"type": "play"}), Ask::Play),
        (json!({"type": "pause"}), Ask::Pause),
        (json!({"type": "next"}), Ask::Next),
        (json!({"type": "prev"}), Ask::Prev),
        (json!({"type": "seek", "pos_ms": 90_000}), Ask::Seek { pos_ms: 90_000 }),
        (json!({"type": "set_output", "output": "phone"}), Ask::SetOutput { output: Where::Phone }),
        (json!({"type": "set_output", "output": "pc"}), Ask::SetOutput { output: Where::Pc }),
        (json!({"type": "set_pc_volume", "volume": 0.25}), Ask::SetPcVolume { volume: 0.25 }),
        (json!({"type": "play_track", "id": id}), Ask::PlayTrack { id: id.clone(), context_id: None }),
        (json!({"type": "play_track", "id": id, "context_id": list}), Ask::PlayTrack { id: id.clone(), context_id: Some(list.clone()) }),
        (json!({"type": "play_queue_index", "index": 5}), Ask::PlayQueueIndex { index: 5, id: None }),
        (json!({"type": "play_queue_index", "index": 5, "id": id}), Ask::PlayQueueIndex { index: 5, id: Some(id.clone()) }),
        (json!({"type": "queue_next", "id": id}), Ask::QueueNext { id: id.clone() }),
        (json!({"type": "toggle_like", "id": id}), Ask::ToggleLike { id: id.clone() }),
        (json!({"type": "set_repeat", "repeat": "all"}), Ask::SetRepeat { repeat: Repeats::All }),
        (json!({"type": "set_shuffle", "shuffle": true}), Ask::SetShuffle { shuffle: true }),
        (json!({"type": "get_playlists", "page": 0}), Ask::GetPlaylists { page: 0 }),
        (json!({"type": "get_playlist_tracks", "context_id": list, "page": 1}), Ask::GetPlaylistTracks { context_id: list, page: 1 }),
        (json!({"type": "get_queue", "page": 1}), Ask::GetQueue { page: 1 }),
        (json!({"type": "get_art", "art_hash": id}), Ask::GetArt { art_hash: id }),
    ]
}

/// The tone the packets are of: 440 Hz, left at 0.5 and right at 0.25 of full scale.
fn tone() -> Vec<f32> {
    let n = FRAME * TONE_FRAMES;
    sine(440.0, 0.5, RATE, 0, n).into_iter().zip(sine(440.0, 0.25, RATE, 0, n)).flat_map(|(l, r)| [l, r]).collect()
}

/// All of the vectors but the Opus part.
fn made() -> Value {
    let kdf: Vec<Value> = [("counting bytes", secret(), from(0x10), from(0x20)), ("the same key, other nonces", secret(), from(0x30), from(0x40)), ("another key", from(0xf0), from(0x10), from(0x20))]
        .into_iter()
        .map(|(name, secret, client, server)| {
            let (c2s, s2c) = derive(&secret, &client, &server);
            json!({ "name": name, "pairing_key": hex(&secret), "client_nonce": hex(&client), "server_nonce": hex(&server), "hkdf_salt": hex(&[client, server].concat()), "key_c2s": hex(&c2s), "key_s2c": hex(&s2c) })
        })
        .collect();
    let (c2s, s2c) = derive(&secret(), &from(0x10), &from(0x20));
    let (mut up, mut down) = (Sealer::new(&c2s), Sealer::new(&s2c));
    let mut frames = Vec::new();
    let mut raw = Vec::new();
    for (ask, _) in asked().iter().take(3) {
        let plain = serde_json::to_vec(ask).unwrap();
        let (n, frame) = (up.count(), up.seal(CONTROL, &plain).unwrap());
        frames.push(sealed("c2s", &c2s, n, CONTROL, &plain, &frame));
        raw.push(frame);
    }
    for say in said().iter().take(2) {
        let plain = serde_json::to_vec(say).unwrap();
        let (n, frame) = (down.count(), down.seal(CONTROL, &plain).unwrap());
        frames.push(sealed("s2c", &s2c, n, CONTROL, &plain, &frame));
    }
    let sound = [&AudioHead { epoch: 3, seq: 0, pts_ms: 0, codec: OPUS, flags: FIRST }.bytes()[..], &[0xfc, 0xff, 0xfe]].concat();
    let (n, frame) = (down.count(), down.seal(AUDIO, &sound).unwrap());
    frames.push(sealed("s2c", &s2c, n, AUDIO, &sound, &frame));
    // The refusals: a receiver of c2s that opened `after`, given `frame`.
    let changed = |at: usize| {
        let mut f = raw[2].clone();
        f[at] ^= 1;
        f
    };
    let (wrong, _) = derive(&from(0xf0), &from(0x10), &from(0x20));
    let other_key = Sealer::new(&wrong).seal(CONTROL, br#"{"type":"play"}"#).unwrap();
    let last = raw[2].len() - 1;
    let refused: Vec<Value> = [
        ("a frame sent again", vec![0, 1], raw[1].clone(), "number"),
        ("the first frame sent again", vec![0, 1], raw[0].clone(), "number"),
        ("a frame left out", vec![0], raw[2].clone(), "number"),
        ("another pairing key", vec![], other_key, "forged"),
        ("the other way's key", vec![], { let mut d = Sealer::new(&s2c); d.seal(CONTROL, br#"{"type":"play"}"#).unwrap() }, "forged"),
        ("a changed ciphertext", vec![0, 1], changed(CLEAR), "forged"),
        ("a changed tag", vec![0, 1], changed(last), "forged"),
        ("control made sound", vec![0, 1], { let mut f = raw[2].clone(); f[0] = AUDIO; f }, "forged"),
        ("cut short", vec![0, 1], raw[2][..CLEAR + 15].to_vec(), "shape"),
        ("no kind there is", vec![0, 1], { let mut f = raw[2].clone(); f[0] = 9; f }, "shape"),
    ]
    .into_iter()
    .map(|(name, after, frame, why)| {
        let mut opener = Opener::new(&c2s);
        for &i in &after {
            opener.open(&raw[i]).unwrap();
        }
        let got = opener.open(&frame).unwrap_err();
        assert_eq!(match got { Unopened::Shape => "shape", Unopened::Number => "number", Unopened::Forged => "forged" }, why, "{name}");
        json!({ "name": name, "way": "c2s", "key": hex(&c2s), "opened_before": after.iter().map(|&i| hex(&raw[i])).collect::<Vec<_>>(), "frame": hex(&frame), "why": why, "close_code": 4401 })
    })
    .collect();
    let songs = songs();
    let ids: Vec<Value> = songs
        .iter()
        .map(|t| json!({ "of": "song", "address": t.uri, "hmac_input": t.uri, "opaque_id": opaque(&salt(), &t.uri) }))
        .chain(std::iter::once(json!({ "of": "playlist", "address": "list-of-somebodys", "hmac_input": "list list-of-somebodys", "opaque_id": opaque(&salt(), "list list-of-somebodys") })))
        .chain(songs.iter().filter_map(|t| t.art.as_ref()).map(|a| json!({ "of": "cover", "address": a, "hmac_input": format!("art {a}"), "opaque_id": opaque(&salt(), &format!("art {a}")) })))
        .chain(std::iter::once(json!({ "of": "run", "address": "", "hmac_input": "", "opaque_id": opaque(&salt(), "") })))
        .collect();
    let words: Vec<Value> = [
        "Plain Title", "AC/DC", "Spotify: the story", "24/7", "Song https://example.com/a?b=c", "youtube:dQw4w9WgXcQ", "(youtu.be/dQw4w9WgXcQ) live", "see soundcloud:123", "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        "deezer:3135556 remix", "C:\\Users\\someone\\Music\\a b.mp3", "/home/someone/Music/a b.flac", "\\\\nas\\music\\a.mp3", "www.example.com", "file:///tmp/a.mp3", "Heroes / Helden",
        "Profile: Live", "(Spotify:) Sessions", "see i.ytimg.com", "sndcdn.com cover", "youtube:[dQw4w9WgXcQ]", "file:.hidden", "a/home/b", "Home / Away", "Local Files", "Youtube Money",
    ]
    .into_iter()
    .map(|w| json!({ "in": w, "out": Words::of(w) }))
    .collect();
    let heads: Vec<Value> = [AudioHead { epoch: 1, seq: 0, pts_ms: 0, codec: OPUS, flags: FIRST }, AudioHead { epoch: 3, seq: 258, pts_ms: 1_240, codec: OPUS, flags: 0 }, AudioHead { epoch: u32::MAX, seq: u32::MAX, pts_ms: 0x0102030405060708, codec: OPUS, flags: 0 }]
        .iter()
        .map(|h| json!({ "stream_epoch": h.epoch, "seq": h.seq, "pts_ms": h.pts_ms.to_string(), "codec": h.codec, "flags": h.flags, "bytes": hex(&h.bytes()) }))
        .collect();
    json!({
        "protocol": "noobify-companion-v1",
        "about": "Test values for docs/companion-stream-v1.md. The keys, nonces, salt and addresses are fixed public test values, never real ones. All bytes are lower-case hex unless said otherwise.",
        "kdf": { "hash": "HKDF-SHA256", "info_c2s": String::from_utf8(INFO_C2S.to_vec()).unwrap(), "info_s2c": String::from_utf8(INFO_S2C.to_vec()).unwrap(), "cases": kdf },
        "handshake": [
            handshake("accepted", secret(), from(0x10), T, false),
            handshake("another pairing key", from(0xf0), from(0x10), T, false),
            handshake("a request sent again", secret(), from(0x10), T, true),
            handshake("a clock too far off", secret(), from(0x50), T - 301, false),
        ],
        "hello": { "server_nonce": hex(&from(0x20)), "version": VERSION, "frame": hex(&hello(&from(0x20))) },
        "frames": frames,
        "refused": refused,
        "opaque_ids": { "session_salt": hex(&salt()), "cases": ids },
        "words": words,
        "never_sent": NEVER,
        "audio_heads": heads,
        "messages": {
            "from_computer": said(),
            "from_phone": asked().into_iter().map(|(v, _)| v).collect::<Vec<_>>(),
        },
    })
}

/// The Opus part: the tone's packets, sealed as sound frames under the first key case,
/// and what a decoder makes of them.
fn sounding() -> Value {
    let (_, s2c) = derive(&secret(), &from(0x10), &from(0x20));
    let (mut opus, mut heard, mut sealer) = (Opus::new().unwrap(), Heard::new(), Sealer::new(&s2c));
    let mut pcm = Vec::new();
    let frames: Vec<Value> = tone()
        .chunks(FRAME * 2)
        .enumerate()
        .map(|(i, part)| {
            let packet = opus.encode(part).unwrap().to_vec();
            pcm.extend(heard.frame(&packet));
            let head = AudioHead { epoch: 1, seq: i as u32, pts_ms: i as u64 * 20, codec: OPUS, flags: u8::from(i == 0) };
            json!({ "seq": i, "pts_ms": i * 20, "packet": hex(&packet), "sealed": hex(&sealer.seal(AUDIO, &[&head.bytes()[..], &packet].concat()).unwrap()) })
        })
        .collect();
    let s16: Vec<u8> = pcm.iter().flat_map(|&v| ((v * 32768.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes()).collect();
    let side = |c: usize| pcm.iter().skip(c).step_by(2).skip(FRAME * 2).copied().collect::<Vec<f32>>();
    let round = |v: f64| (v * 1e6).round() / 1e6;
    json!({
        "about": "20 ms packets from this program's own encoder, and what the reference decoder makes of them. Compare after the first two frames (the codec's start), allowing for a delay of a decoder's own.",
        "codec": OPUS, "sample_rate": RATE, "channels": 2, "samples_per_channel": FRAME, "bitrate": 160_000, "vbr": true, "lookahead_samples": LOOKAHEAD,
        "tone": { "frequency_hz": 440, "amplitude_left": 0.5, "amplitude_right": 0.25, "sample": "amplitude * sin(2*pi*440*n/48000), n from 0" },
        "rms_left": round(rms(&side(0))), "rms_right": round(rms(&side(1))), "least_correlation": 0.98,
        "key": hex(&s2c), "stream_epoch": 1, "frames": frames,
        "reference_pcm": { "format": "s16le, interleaved left right, base64", "data": Base64::of(&s16) },
    })
}

/// Makes the vectors' file, when told where to: `NOOBIFY_COMPANION_VECTORS=<path>`.
#[test]
fn the_vectors_can_be_made() {
    let Some(to) = std::env::var_os("NOOBIFY_COMPANION_VECTORS") else { return };
    let mut all = made();
    all["opus"] = sounding();
    std::fs::write(to, serde_json::to_string_pretty(&all).unwrap() + "\n").unwrap();
}

/// Everything in the vectors but the Opus part comes out of this program the same.
#[test]
fn this_program_says_what_the_vectors_say() {
    let mut v = vectors();
    v.as_object_mut().unwrap().remove("opus").unwrap();
    // (Through text: a number is as it is written.)
    let made: Value = serde_json::from_str(&made().to_string()).unwrap();
    for (key, was) in v.as_object().unwrap() {
        assert_eq!(was, &made[key], "{key}");
    }
    assert_eq!(v.as_object().unwrap().len(), made.as_object().unwrap().len());
}

/// Keys, by the vectors alone; one other bit in anything makes another key, and the two
/// ways never share one.
#[test]
fn keys_are_derived_as_the_vectors_say() {
    for case in vectors()["kdf"]["cases"].as_array().unwrap() {
        let of = |name: &str| unhex::<16>(text(&case[name])).unwrap();
        let (secret, client, server) = (of("pairing_key"), of("client_nonce"), of("server_nonce"));
        let (c2s, s2c) = derive(&secret, &client, &server);
        assert_eq!((hex(&c2s), hex(&s2c)), (text(&case["key_c2s"]).into(), text(&case["key_s2c"]).into()));
        assert_ne!(c2s, s2c);
        let mut other = [secret, client, server];
        for i in 0..3 {
            other[i][15] ^= 1;
            assert_ne!(derive(&other[0], &other[1], &other[2]).0, c2s);
            other[i][15] ^= 1;
        }
    }
}

/// The handshake by the vectors alone: with another key it is 401 and nothing more, and
/// so is the same request again.
#[test]
fn a_wrong_key_or_a_used_request_is_401() {
    let v = vectors();
    let cases = v["handshake"].as_array().unwrap();
    let statuses: Vec<_> = cases.iter().map(|c| (text(&c["name"]), c["status"].as_u64().unwrap(), c["proof"].is_null())).collect();
    assert_eq!(statuses, [("accepted", 101, false), ("another pairing key", 401, true), ("a request sent again", 401, true), ("a clock too far off", 401, false)]);
    let keys = lan::Keys::derive(&secret());
    let nonces = std::sync::Mutex::new(lan::Nonces::default());
    let check = |i: usize| lan::check(&keys, &nonces, &lan::parse_head(text(&cases[i]["request"]).as_bytes()).unwrap(), T);
    assert_eq!(check(1), lan::Verdict::Auth);
    assert!(matches!(check(0), lan::Verdict::Pass(_)), "the wrong key's use of the nonce took nothing from the right one");
    assert_eq!(check(2), lan::Verdict::Auth);
}

/// Every frame in the vectors opens, once and in order; each refusal is one.
#[test]
fn frames_open_once_in_order_and_unchanged() {
    let v = vectors();
    let mut openers: HashMap<String, Opener> = HashMap::new();
    for f in v["frames"].as_array().unwrap() {
        let key = text(&f["key"]).to_owned();
        let opener = openers.entry(key.clone()).or_insert_with(|| Opener::new(&unhex(&key).unwrap()));
        let frame = bytes(&f["frame"]);
        assert_eq!(opener.open(&frame), Ok((f["kind"].as_u64().unwrap() as u8, bytes(&f["plaintext"]))));
        assert_eq!(opener.open(&frame), Err(Unopened::Number), "again");
    }
    assert_eq!(v["refused"].as_array().unwrap().len(), 10);
    for r in v["refused"].as_array().unwrap() {
        let mut opener = Opener::new(&unhex(text(&r["key"])).unwrap());
        for f in r["opened_before"].as_array().unwrap() {
            assert!(opener.open(&bytes(f)).is_ok());
        }
        assert!(opener.open(&bytes(&r["frame"])).is_err(), "{}", r["name"]);
    }
}

/// The numbers never come round: the last is not used, and nothing is sealed after it.
#[test]
fn a_number_is_never_used_twice() {
    let key = [7u8; 32];
    let mut s = Sealer::new(&key);
    let a = s.seal(CONTROL, b"x").unwrap();
    let b = s.seal(CONTROL, b"x").unwrap();
    assert_ne!(a[CLEAR..], b[CLEAR..]);
    s.next = u64::MAX;
    assert!(s.seal(CONTROL, b"x").is_none() && s.seal(CONTROL, b"x").is_none());
}

/// Every message there is, of a song from everywhere songs come from, with addresses in
/// its own title, artist and album: none of them gets out, nor any field but the seven.
#[test]
fn nothing_said_gives_away_where_a_song_is_from() {
    for say in said() {
        let text = serde_json::to_string(&say).unwrap();
        assert_eq!(gives_away(&text), None, "{text}");
        for t in songs() {
            for place in [Some(&t.uri), t.art.as_ref(), Some(&t.artist_id), Some(&t.channel), Some(&t.album_id)].into_iter().flatten() {
                assert!(!text.contains(place.as_str()), "{place}");
            }
            let own = t.uri.rsplit([':', '/']).next().unwrap();
            assert!(!text.contains(own), "{own} in {text}");
        }
    }
    // (The words themselves are left alone.)
    let mut names = Names::new(salt());
    let told: Vec<Value> = songs().iter().map(|t| serde_json::to_value(names.song(t, false)).unwrap()).collect();
    assert_eq!(told[0]["title"], "First Song");
    assert_eq!(told[1]["title"], "Second Song");
    assert_eq!(told[2]["title"], "Untitled");
    for song in &told {
        let mut fields: Vec<_> = song.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["album", "art_hash", "artist", "dur_ms", "id", "liked", "title"]);
    }
    // The check itself sees one: a track as the program keeps it.
    assert!(gives_away(&serde_json::to_string(&songs()[0]).unwrap()).is_some());
}

/// What is said for each of the vectors' `words`, and `never_sent`, agree: no text comes
/// out with anything in it that is never sent, however it is written; and a title that
/// only looks like it keeps its words.
#[test]
fn no_words_hold_what_is_never_sent() {
    let v = vectors();
    let never: Vec<&str> = v["never_sent"].as_array().unwrap().iter().map(text).collect();
    assert_eq!(never, NEVER);
    for w in v["words"].as_array().unwrap() {
        assert_eq!(gives_away(text(&w["out"])), None, "{w}");
    }
    let said = |s: &str| Words::of(s).0;
    for (title, kept) in [
        ("Spotify: the story", "Spotify the story"),
        ("SoundCloud: A Decade", "SoundCloud A Decade"),
        ("Profile: Live", "Profile Live"),
        ("(Spotify:) Sessions", "(Spotify) Sessions"),
        ("AC/DC", "AC/DC"),
        ("At 7:\"Late\"", "At 7:\"Late\""),
        ("24/7: Live", "24/7: Live"),
        ("Home / Away", "Home / Away"),
        ("Youtube Money", "Youtube Money"),
        ("Data: Reprise", "Data: Reprise"),
        ("Local Files (feat. The File)", "Local Files (feat. The File)"),
        ("Act II: Date @ 8", "Act II: Date @ 8"),
        ("Mr. Brightside", "Mr. Brightside"),
        ("Check i.ytimg.com", "Check"),
        ("see sndcdn.com now", "see now"),
        ("cdn-images.dzcdn.net", ""),
        ("youtu.be/", ""),
        ("youtube:[dQw4w9WgXcQ]", ""),
        ("(youtube:(dQw4w9WgXcQ))", ""),
        ("file:.hidden", ""),
        ("a/home/b", ""),
        ("x (at:/home/someone) y", "x y"),
    ] {
        assert_eq!(said(title), kept, "{title}");
    }
    // Every way of putting two of them, a mark and a word together.
    let marks = ["", " ", ":", "::", "[", "(", ")", ".", "/", "\\", "-", "\"", "\u{200b}", "\u{a0}", "a", "7"];
    let mut tried = 0;
    for a in NEVER {
        for b in NEVER.into_iter().chain(["Love", "http", "you"]) {
            for m in marks {
                for n in marks {
                    for s in [format!("{m}{a}{n}{b}"), format!("{b}{m}{a}{n}").to_uppercase(), format!("Song {a}{m} {n}{b}")] {
                        let out = said(&s);
                        assert_eq!(gives_away(&out), None, "{s:?} came out as {out}");
                        tried += 1;
                    }
                }
            }
        }
    }
    assert!(tried > 200_000, "{tried}");
}

/// An id leads back to its song here, and only in the run that gave it.
#[test]
fn an_id_is_known_again_in_its_own_run_alone() {
    let (mut one, two) = (Names::new([1; 32]), Names::new([2; 32]));
    let t = &songs()[0];
    let song = one.song(t, true);
    assert_eq!(song.id.as_str().len(), 16);
    assert_eq!(one.song_of(song.id.as_str()).unwrap().uri, t.uri);
    assert!(two.song_of(song.id.as_str()).is_none() && one.song_of(&t.uri).is_none());
    assert_ne!(opaque(&[1; 32], &t.uri), opaque(&[2; 32], &t.uri));
    assert_ne!(one.run(), two.run());
    // The oldest are let go of, not kept without end.
    for i in 0..MOST_KNOWN {
        one.songs.note(&Id(format!("{i:016x}")), Track::default());
    }
    assert!(one.song_of(song.id.as_str()).is_none() && one.songs.of.len() == MOST_KNOWN);
}

#[test]
fn what_the_phone_asks_is_read_as_the_contract_says() {
    let v = vectors();
    let all = v["messages"]["from_phone"].as_array().unwrap();
    assert_eq!(all.len(), asked().len());
    for (said, (_, ask)) in all.iter().zip(asked()) {
        assert_eq!(serde_json::from_value::<Ask>(said.clone()).unwrap(), ask);
    }
    for bad in ["", "{}", "[]", r#"{"type":"quit"}"#, r#"{"type":"seek"}"#, r#"{"type":"seek","pos_ms":-1}"#, r#"{"type":"set_output","output":"tv"}"#, r#"{"type":"play_queue_index","index":"0"}"#] {
        assert!(serde_json::from_str::<Ask>(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_sound_frames_header_is_18_bytes_big_endian() {
    for h in vectors()["audio_heads"].as_array().unwrap() {
        let raw = bytes(&h["bytes"]);
        assert_eq!(raw.len(), AUDIO_HEAD);
        let head = AudioHead::read(&raw).unwrap();
        assert_eq!((head.epoch as u64, head.seq as u64, head.pts_ms.to_string().as_str()), (h["stream_epoch"].as_u64().unwrap(), h["seq"].as_u64().unwrap(), text(&h["pts_ms"])));
        assert_eq!(head.bytes()[..], raw);
    }
    assert!(AudioHead::read(&[0; 17]).is_none());
}

/// The packets in the vectors are the tone: opened with the key, decoded, they sound as
/// it does (and as their reference says), left on the left. What the encoder here makes
/// now is as good.
#[test]
fn the_vectors_packets_sound_as_they_say() {
    let v = vectors();
    let kept = &v["opus"];
    let now = sounding();
    for o in [kept, &now] {
        let mut opener = Opener::new(&unhex(text(&o["key"])).unwrap());
        let mut heard = Heard::new();
        let mut pcm = Vec::new();
        let frames = o["frames"].as_array().unwrap();
        assert_eq!(frames.len(), TONE_FRAMES);
        for (i, f) in frames.iter().enumerate() {
            let (kind, plain) = opener.open(&bytes(&f["sealed"])).unwrap();
            let (head, packet) = plain.split_at(AUDIO_HEAD);
            assert_eq!(kind, AUDIO);
            assert_eq!(AudioHead::read(head).unwrap(), AudioHead { epoch: 1, seq: i as u32, pts_ms: i as u64 * 20, codec: OPUS, flags: u8::from(i == 0) });
            assert_eq!(packet, bytes(&f["packet"]));
            pcm.extend(heard.frame(packet));
        }
        let reference: Vec<f32> = unbase64(text(&o["reference_pcm"]["data"])).chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        assert_eq!(reference.len(), FRAME * 2 * TONE_FRAMES);
        assert!(alike(&pcm, &reference) > 0.9999, "{}", alike(&pcm, &reference));
        let side = |c: usize| pcm.iter().skip(c).step_by(2).skip(FRAME * 2).copied().collect::<Vec<f32>>();
        let (left, right) = (side(0), side(1));
        assert!(like_a_tone(&left, 440.0) > 0.98 && like_a_tone(&right, 440.0) > 0.98);
        assert!(like_a_tone(&left, 466.0) < 0.5, "and not as another does");
        // (In its place too: `LOOKAHEAD` late.)
        let want = sine(440.0, 0.5, RATE, (FRAME * 2 - LOOKAHEAD) as i64, left.len());
        assert!(alike(&left, &want) > 0.98, "{}", alike(&left, &want));
        assert!((rms(&left) - o["rms_left"].as_f64().unwrap()).abs() < 1e-3 && (rms(&right) - o["rms_right"].as_f64().unwrap()).abs() < 1e-3);
        assert!((rms(&left) - 0.5 / 2f64.sqrt()).abs() < 0.01 && (rms(&right) - 0.25 / 2f64.sqrt()).abs() < 0.01);
    }
}

#[test]
fn bytes_go_as_standard_base64() {
    for (raw, said) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
        assert_eq!(Base64::of(raw.as_bytes()).0, said);
        assert_eq!(unbase64(said), raw.as_bytes());
    }
}
