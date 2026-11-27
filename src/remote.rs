//! A small local feed for other apps on this PC (the Orca plugin): what is playing,
//! a spectrum of noobify's own sound, and play/pause/next/previous/seek/volume.
//!
//! Lines of JSON over TCP on 127.0.0.1 only, so nothing off this computer can reach it.
//!   out: {"t":"s", ...}             the track and playback state, when it changes and once a second
//!        {"t":"f","b":[..],"k":n}   spectrum bars (0-255, bass first) and the beat accent (0-255)
//!        {"t":"v","song":uri,"name":"velvet","colors":[[r,g,b],..],"energy":0..1,"valence":0..1,
//!         "bpm":n|null,"section":"intro|verse|chorus|drop|outro","lift":0..1,"pos":seconds}
//!                                   the song's vibe (see `vibe`): colours[0] is the one the
//!                                   visualiser shows in front now; sent when it changes
//!        {"t":"m","song":uri,"bpm":n,"beat0":s,"bars":4,"sections":[{"at":s,"kind":..,"energy":0..1}],
//!         "drops":[s..],"peaks":[s..],"bar_energy":[0..1 per bar from beat0]}
//!                                   the song's map, worked out ahead from its audio, once a song
//!   in:  {"cmd":"toggle"|"next"|"prev"}   {"cmd":"seek","ms":12345}
//!        {"cmd":"volume","v":0.7}   between 0 and 1
//!        {"cmd":"show"}             bring the window forward (a second noobify sends this)

use crate::Locked;
use crate::player::PlayerHandle;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47886;
const BARS: usize = 32;
const WINDOW: usize = 4096;
/// Spectrum frames a second.
const RATE: u64 = 30;

/// The player the feed reports on. Signing in replaces the offline player, so the
/// listener outlives any one of them.
static PLAYER: Mutex<Option<PlayerHandle>> = Mutex::new(None);
/// The window, for "show".
static APP_WINDOW: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

/// Has the window drawn again soon: something it shows changed on another thread.
pub fn repaint() {
    if let Some(ctx) = APP_WINDOW.get() {
        ctx.request_repaint();
    }
}

/// Closes the window, as its close button does (a test's `quit`, see `e2e`).
#[cfg(feature = "e2e")]
pub fn close() {
    if let Some(ctx) = APP_WINDOW.get() {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
    }
}

/// Opens `url` in the browser, from any thread. Never in a test run (`--offscreen`),
/// which must not reach past its own window.
pub fn open_url(url: &str) {
    if crate::offscreen() {
        crate::trace(&format!("would open {}", url.split('?').next().unwrap_or_default()));
        return;
    }
    if let Some(ctx) = APP_WINDOW.get() {
        ctx.open_url(eframe::egui::OpenUrl::new_tab(url));
        ctx.request_repaint();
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
    // One that was opened a moment ago may not be listening yet: a few seconds' grace.
    let open = Instant::now() + Duration::from_secs(4);
    let mut stream = loop {
        match TcpStream::connect_timeout(&([127, 0, 0, 1], PORT).into(), Duration::from_millis(800)) {
            Ok(stream) => break stream,
            Err(_) if Instant::now() < open => std::thread::sleep(Duration::from_millis(300)),
            Err(_) => return false,
        }
    };
    // Windows only lets a window take the foreground if the app in front allows it.
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
    // Opened by Discord for a friend's Join: the Join waits for the running one.
    let discord = crate::args::all().any(|a| a == "--discord");
    // Opened for a "Play on noobify" link: the open one plays it.
    if writeln!(stream, "{}", json!({"cmd": "show", "discord": discord, "open": crate::link::from_args()})).is_err() {
        return false;
    }
    // The feed sends its state all the while; the answer comes in among it. (A
    // noobify from before this answer existed never sends it, and counts as stuck.)
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut heard = Vec::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        match std::io::Read::read(&mut stream, &mut buf) {
            Ok(0) => return false,
            Ok(n) => {
                heard.extend_from_slice(&buf[..n]);
                if heard.windows(SHOWN.len()).any(|w| w == SHOWN.as_bytes()) {
                    return true;
                }
                // Only the end could still hold the start of the answer.
                if heard.len() > 64 * 1024 {
                    heard.drain(..heard.len() - SHOWN.len());
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return false,
        }
    }
    false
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
        for stream in listener.incoming().flatten() {
            let Ok(reader) = stream.try_clone() else { continue };
            crate::pool::spawn(move || read(reader));
            crate::pool::spawn(move || write(stream));
        }
    });
}

pub(crate) fn player() -> Option<PlayerHandle> {
    PLAYER.locked().clone()
}

fn read(stream: TcpStream) {
    let mut reply = stream.try_clone().ok();
    let mut first = true;
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        // A web page can reach this port too, but only by speaking HTTP: a connection
        // that opens with an HTTP request is a browser's, never one of ours, and is
        // closed before anything it says is done.
        if std::mem::take(&mut first) && is_http(&line) {
            if let Some(out) = reply.as_ref() {
                let _ = out.shutdown(std::net::Shutdown::Both);
            }
            return;
        }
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
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                ctx.request_repaint();
                // Said only once the window has really drawn, so the noobify asking
                // knows this one is alive. One write, so it can't land inside a line
                // the feed is sending.
                let drawn = (0..60).any(|_| {
                    std::thread::sleep(Duration::from_millis(50));
                    FRAMES.load(Ordering::Relaxed) > before
                });
                if let (true, Some(out)) = (drawn, reply.as_mut()) {
                    let _ = out.write_all(format!("{SHOWN}\n").as_bytes());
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
                    let v = (v as f32).clamp(0.0, 1.0);
                    player.set_volume(v);
                    crate::config::update(|c| c.volume = v);
                    if let Some(ctx) = APP_WINDOW.get() {
                        ctx.request_repaint();
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether a line is an HTTP request's first ("POST / HTTP/1.1"), or plainly a
/// browser's in any case: anything but a JSON object.
fn is_http(line: &str) -> bool {
    let line = line.trim_start_matches('\u{feff}').trim_start();
    !line.is_empty() && !line.starts_with('{')
}

#[cfg(test)]
#[test]
fn a_browsers_request_is_told_from_ours() {
    for browser in ["POST / HTTP/1.1", "GET /x HTTP/1.1", "OPTIONS * HTTP/1.1", "PUT / HTTP/2"] {
        assert!(is_http(browser), "{browser}");
    }
    assert!(!is_http(r#"{"cmd":"show","open":"noobify://play"}"#) && !is_http(r#"  {"cmd":"toggle"}"#) && !is_http(""));
}

pub(crate) fn state() -> Value {
    let Some(player) = player() else { return json!({"t": "s", "track": null, "playing": false}) };
    let s = player.state.locked();
    let track = s.current().map(|t| {
        json!({
            "uri": t.uri,
            "name": t.name,
            "artists": t.artists,
            "album": t.album,
            "art": t.art_big.as_ref().or(t.art.as_ref()),
            "duration_ms": t.duration_ms,
        })
    });
    json!({
        "t": "s",
        "track": track,
        "playing": s.playing && !s.loading,
        "loading": s.loading,
        // The queue ran out (as against paused).
        "ended": s.ended,
        "position_ms": s.position_ms(),
        "volume": player.volume(),
    })
}

fn write(mut stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    // A reader that stops reading (one hung, or asleep with its window open) would
    // otherwise hold this thread in a write for good once the socket's buffer fills.
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut spectrum = Spectrum::new();
    // The state without its position, to notice changes, and when it was last sent.
    let (mut sent, mut sent_at) = (String::new(), Instant::now());
    let mut silent = false;
    // The vibe as last sent, without its position, and when.
    let (mut vibe_sent, mut vibe_at) = (String::new(), Instant::now() - Duration::from_secs(60));
    // The song whose map was sent.
    let mut mapped = Value::Null;
    let step = Duration::from_millis(1000 / RATE);
    loop {
        let began = Instant::now();
        let now = state();
        let mut key = now.clone();
        key["position_ms"] = Value::Null;
        let key = key.to_string();
        if key != sent || sent_at.elapsed() >= Duration::from_secs(1) {
            if writeln!(stream, "{now}").is_err() {
                return;
            }
            (sent, sent_at) = (key, Instant::now());
        }
        let (bars, beat) = spectrum.frame(step.as_secs_f32(), now["playing"] == true);
        // Once the bars have settled to nothing, say so once and then keep quiet.
        let quiet = bars.iter().all(|b| *b == 0);
        if !(quiet && silent) && writeln!(stream, "{}", json!({"t": "f", "b": bars, "k": beat})).is_err() {
            return;
        }
        silent = quiet;
        if now["playing"] == true {
            crate::vibe::hear(&bars.iter().map(|b| *b as f32 / 255.0).collect::<Vec<_>>());
            crate::vibe::clock(now["track"]["duration_ms"].as_u64().unwrap_or(0) as u32, now["position_ms"].as_u64().unwrap_or(0) as u32);
        }
        // The vibe when it changes, at most every two seconds, and every ten regardless.
        if let Some(vibe) = crate::vibe::message(now["position_ms"].as_f64().unwrap_or(0.0) as f32 / 1000.0) {
            let mut key = vibe.clone();
            key["pos"] = Value::Null;
            let key = key.to_string();
            // A new song's vibe goes at once, for its first beat.
            let new_song = !vibe_sent.contains(&format!("\"song\":{}", vibe["song"]));
            let due = new_song || vibe_at.elapsed() >= Duration::from_secs(if key == vibe_sent { 10 } else { 2 });
            if due {
                if writeln!(stream, "{vibe}").is_err() {
                    return;
                }
                (vibe_sent, vibe_at) = (key, Instant::now());
            }
        }
        // The song's map, once it is ready, once a song.
        if let Some(map) = crate::vibe::map_message().filter(|m| m["song"] != mapped) {
            if writeln!(stream, "{map}").is_err() {
                return;
            }
            mapped = map["song"].clone();
        }
        std::thread::sleep(step.saturating_sub(began.elapsed()));
    }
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
        let own = {
            let tap = crate::viz::TAP.locked();
            tap.2.is_some_and(|at| at.elapsed().as_millis() < 250).then(|| (tap.0.iter().copied().collect::<Vec<f32>>(), tap.1))
        };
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
