//! A test driving noobify (scripts/party-e2e.mjs, several noobifys in a listening party
//! against a relay of their own), in a build made for it alone: `--features e2e`, which
//! no release is built with, and only in a test run (`--offscreen`). An off-screen
//! window takes no clicks, so the test says what to do in a file, `e2e-in.txt` in the
//! settings folder, a line at a time; and noobify says what it did in `e2e-out.txt`
//! beside it: what listening along notes, and what each line made of it.
//!
//! The lines: `name <name>`; `party <file>...` (a party started here, playing those
//! files, `|` between them); `knock <door>` (a link's ask to listen along, said yes to);
//! `invite` (the party panel's "Invite someone": its link said, a party started);
//! `accept`; `next`; `ask <uri> <title>` (a song asked of the host); `unqueue <uri>`;
//! `remove <name>`, `block <name>`; `open <link>` (a `noobify://` link opened); `paste
//! <link>` (a party's invite link pasted in the search box); `linkjoins straight|ask`
//! and `resetlink` (the party settings' "Who your invite link lets in" and "Make a new link"); `react <kind>` (a reaction sent, `heart`…); `rejoin` (the last
//! room followed, on the token it had); `leave`; `end`; `status`; `quit` (the window
//! closed, as its close button does); `stats <name>` and `statsagain <name>` (a member's
//! stats card, see `member_stats`), `sharestats on|off`.
//!
//! For a party's timing: `songs <dir>` (songs anyone in the party can play,
//! `youtube:e2e<Name>` playing `<dir>\<Name>.wav`, as if fetched); `fetch <ms>` (how long
//! fetching one takes here); `pick <uri> <title>` (a song played as a click plays it);
//! `control on|off` (whether everyone steers the party hosted here); `offline <secs>`
//! (this PC pretends to be offline from now, see `net::pretend_for`). Each change of the
//! song shown, and each start of its sound, is said with the time (`shows`, `plays`: ms
//! since 1970, the same clock for every noobify on the PC).
//!
//! For songs of someone's own files and lists: `import <file>...` (files added to this
//! noobify's songs, `|` between them); `release <artist>|<title>|<secs>|<uri>` (a record
//! the catalogue would know, played from `<uri>`; the test's catalogue is only these);
//! `pickfile <file>` (a file of this PC's played as a click plays it); `picklist <uri>
//! <title>|...` (a list played from its first song); `queue <uri> <title>` (Add to
//! queue); `stay` and `leaveparty` (the answer to "Leave the party to play this?").
//!
//! For the first screen, music folders, offline and the tour (scripts/features-e2e.mjs):
//! `playfiles <file>...` (files of this PC's played as a list, `|` between them, or a
//! streamed song of the test's, `<uri> <title>`);
//! `workoffline on|off` (Settings' "Work offline"); `unfolder <folder>` (Settings' Remove
//! on a music folder); and `click <what> [<which>]`, a click the window can't be given
//! off-screen, taken by the window as its own (see `asked`): `click welcome continue|back|skip|without|offline`,
//! `click folders start|later`, `click tour try`, `click open <list>` (a list opened from the
//! library, by name, or `liked`). The window says what it shows (`shown`), in `status`.
//!
//! For the speakers (a default device changed under a paused song): `pause` and `resume`,
//! the play button pressed while a song plays, or while it is paused (`status` says
//! which, in `paused`). A test that measures what comes out of a virtual device asks for
//! the sound a test run otherwise keeps silent with `NOOBIFY_E2E_AUDIBLE=1` in the
//! environment (see `args::audible`).
//!
//! For a test of the player's own buttons, each pressed as the listener presses it:
//! `seek <ms>` (the seek bar; past the song's end is its end, said back as `seeked
//! <ms>`); `prev`; `shuffle off|on|smart` (the shuffle button, pressed until it shows
//! that); `repeat off|all|one` (the repeat button likewise; a party's guest is told the
//! host controls it); `volume <0..100>` (the volume slider). `status` says them back, in
//! `shuffle`, `repeat`, `volume` and `length_ms`.
//!
//! For the window: `viz stage|aurora|classic|off` (the visualiser's look, as chosen in
//! Settings); `resize <w> <h>` (the window's inner size in points, never under the
//! smallest it allows; said back as `resized <w> <h>`, and the size it has is in
//! `status`, `shown.size`); and `metrics`, answered with one line, `metrics rss_mb=<n>
//! threads=<n> handles=<n> frame_ms=<n>`: this noobify's working set, its threads and
//! its open handles as Windows counts them now, and how long the window took to make
//! its last frame (see `FrameTime`). The line is said to the test and to nobody else.
//!
//! For the speakers going wrong, pretended (see `output::fault`; no device of the PC's
//! is touched): `device-switch 48000|44100|16000|own` (the default device changed, to
//! one running at that rate, or at the real one's own) and `device-wedge on|off` (the
//! speakers take no sound). Speakers opened are said as `speakers opened output
//! <rate>`; `status` says what is pretended, in `device_rate` and `device_wedged`.
//!
//! For memory over playback (scripts/bench-ram.mjs): `stop` (nothing chosen any more,
//! what played let go, and the test's music video too; said as `stopped`), so what is
//! taken back after playing can be measured; `playvideo [<w>x<h>@<fps>] <file>` (a
//! video file of this PC's shown as a music video, by the player's own decoder, drawn
//! each frame; said as `video started`, then `video shows <w>x<h> <ms>` or `video
//! failed`) and `video off` (let go, said as `video off <pictures>`); `playvideo
//! youtube:<id>` and `playurl <https link to YouTube | youtube:<id>> <title>` (an
//! upload's picture, or its song, as YouTube's are fetched: only in a run started with
//! `--net`); `playurl http://127.0.0.1:<port>/<path> <title>` (a song fetched from this
//! PC's own loopback, said as `fetching`, then `fetched <url> <bytes> <ms>`, and played
//! as a file of this PC's, `picked`, then `plays`). `status` says the video's pictures in
//! `video`.
//!
//! For what 0.5.1 to 0.5.4-beta.5 brought (scripts/features-e2e.mjs):
//! - a playlist exported as a folder: `listadd <list>|<uri>|<artist>|<title>|<secs>` (a
//!   song added to a playlist of the listener's own, made when not there; `rl-bank` puts
//!   its audio in the bank); `click export <mp3|original|wav> <folder>` (the open page's
//!   "Export folder…", that format chosen, and `<folder>` picked in the folder dialog,
//!   which an off-screen run never opens: see `picks_folder`); `click export-cancel` (the
//!   progress strip's Cancel); `click continue` (the page's "Continue export", only where
//!   it is shown: what it says on hover is `shown.continue`). `shown.export` says the
//!   export as the window holds it (the job's progress, what waits to be continued, the
//!   notice of the last one), as JSON.
//! - the song bank moved: `bankmove <folder>|default` (Settings' "Move…" with that folder
//!   picked, or "Reset to default"; said as `bank moved <what it says>` or `bank stayed
//!   <why>`). `status` says where the bank is and whether it can be written to, in `bank`.
//! - words in time with the song, beside a music video: `click now` (Now Playing opened);
//!   `lyrics <ms> <words>|...` (the song playing given these timed words, as if they had
//!   come); `shown.lyric` says the line lit (`<place> <words>`, `-` before the first).
//!   `revoice video|song` asks the player to switch the song to its video's sound, or
//!   back, from where it is, as the window does (`status` counts the switches let go or
//!   made in `revoices`).
//! - what a start asks of YouTube: `status` says, in `yt`, how many requests passed (or,
//!   sealed, would have passed) its gate, how many of the hour's checks are taken, and
//!   how many are left for what is only listed (see `youtube::CHECKS_KEPT_FOR_SONGS`).

use crate::api::Track;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

static OUT: Mutex<Option<Instant>> = Mutex::new(None);

/// Says `what` to the test.
pub fn said(what: &str) {
    let mut began = OUT.lock().unwrap_or_else(|e| e.into_inner());
    let at = began.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::config::dir().join("e2e-out.txt")) {
        let _ = writeln!(f, "{at:7.2} {what}");
    }
}

/// Now, in ms since 1970.
fn unix_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// Where the test's songs are (`songs`), and how long one takes to come (`fetch`).
static SONGS: Mutex<Option<PathBuf>> = Mutex::new(None);
static FETCH_MS: AtomicU64 = AtomicU64::new(0);

/// The records the test's catalogue knows (`release`).
static RELEASES: Mutex<Vec<Track>> = Mutex::new(Vec::new());

/// The records the test's catalogue knows, in place of the real one.
pub fn releases() -> Vec<Track> {
    RELEASES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The file a test's song (`youtube:e2e<Name>`) plays from, in place of YouTube.
pub fn song(uri: &str) -> Option<PathBuf> {
    let name = uri.strip_prefix("youtube:e2e")?;
    let path = SONGS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.join(format!("{name}.wav"));
    path.exists().then_some(path)
}

/// A test's song is on its way: it takes as long as `fetch` says (or until it is let go of).
pub fn fetching(path: &Path, stop: &AtomicBool) {
    if SONGS.lock().unwrap_or_else(|e| e.into_inner()).as_deref().is_none_or(|dir| path.parent() != Some(dir)) {
        return;
    }
    let until = Instant::now() + Duration::from_millis(FETCH_MS.load(Ordering::Relaxed));
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Says when the song shown changes, and when its sound starts.
fn watch(player: crate::player::PlayerHandle) {
    crate::pool::spawn(move || {
        let (mut shown, mut played, mut knock) = (None, None, None);
        loop {
            std::thread::sleep(Duration::from_millis(5));
            // Why a knock didn't get in, as the listener is told.
            let why = crate::along::knock_said();
            if why.is_some() && why != knock {
                said(&format!("knock said {}", why.as_deref().unwrap_or_default()));
            }
            knock = why;
            let s = player.state.lock().unwrap_or_else(|e| e.into_inner());
            let current = s.current().map(|t| t.uri.clone());
            let sounds = s.playing && !s.loading;
            drop(s);
            if current != shown {
                said(&format!("shows {} {}", current.as_deref().unwrap_or("-"), unix_ms()));
                (shown, played) = (current.clone(), None);
            }
            if sounds && played != current {
                said(&format!("plays {} {}", current.as_deref().unwrap_or("-"), unix_ms()));
                played = current;
            }
        }
    });
}

/// What the window shows, as it says for the test (see `shown`), by what it is.
static SHOWN: Mutex<std::collections::BTreeMap<&'static str, String>> = Mutex::new(std::collections::BTreeMap::new());

/// The window says what it shows of `what` (the screen, the Download button…), for `status`.
pub fn shown(what: &'static str, how: &str) {
    let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if all.get(what).is_none_or(|was| was != how) {
        all.insert(what, how.to_owned());
    }
}

/// Clicks asked for (`click <what> <which>`), until the window takes them.
static ASKED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// A click on `what` the test asked for, taken: which (`without`, `start`, a list's name…).
pub fn asked(what: &str) -> Option<String> {
    let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let at = all.iter().position(|(w, _)| w == what)?;
    let (_, which) = all.remove(at);
    said(&format!("clicked {what} {which}"));
    Some(which)
}

/// What the test asked of the window (`viz`, `resize`), until the window does it.
enum Window {
    /// The visualiser's look (`Config::viz_style`).
    Look(u8),
    /// The window's inner size, in points.
    Size(u32, u32),
    /// Timed words for the song playing (`lyrics`).
    Lyrics(Vec<crate::lyrics::Line>),
}

static WINDOW: Mutex<Vec<Window>> = Mutex::new(Vec::new());

/// Has the window do `what` in its next frame.
fn ask_window(what: Window) {
    WINDOW.lock().unwrap_or_else(|e| e.into_inner()).push(what);
    crate::remote::repaint();
}

/// The window does what the test asked of it, in its own frame (see `App::poll`), and
/// says how large it is (`shown.size`, in points).
pub fn window(app: &mut crate::App, ctx: &eframe::egui::Context) {
    use eframe::egui;
    let size = ctx.content_rect().size();
    shown("size", &format!("{}x{}", size.x.round(), size.y.round()));
    let asked = std::mem::take(&mut *WINDOW.lock().unwrap_or_else(|e| e.into_inner()));
    for what in asked {
        match what {
            // As the choice of look in Settings does.
            Window::Look(style) => {
                app.viz_style = style;
                crate::config::update(|c| c.viz_style = style);
                said(&format!("viz {}", look_name(style)));
            }
            // (Never under the smallest the window allows, as when it is sized from
            // code anywhere else: see `scale::keep`.)
            Window::Size(w, h) => {
                let least = crate::scale::LEAST;
                let size = egui::vec2(w as f32, h as f32).max(least);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                said(&format!("resized {} {}", size.x, size.y));
            }
            // As `Msg::Lyrics` leaves them once they came for the song shown.
            Window::Lyrics(lines) => match app.player.as_ref().and_then(|p| crate::lock(&p.state).current().map(|t| t.uri.clone())) {
                Some(uri) => {
                    said(&format!("lyrics {} lines", lines.len()));
                    app.lyric_heard.clear();
                    app.lyrics = Some((uri, Some(lines)));
                    app.lyric_at = usize::MAX;
                    WORDS.store(true, Ordering::Relaxed);
                }
                None => said("! nothing plays"),
            },
        }
        ctx.request_repaint();
    }
    clicks(app, ctx);
    show_video(ctx);
}

/// Whether a test gave the song words (`lyrics`): the window then says the line lit.
static WORDS: AtomicBool = AtomicBool::new(false);

/// The folder a test picks in the next folder dialog (`click export`).
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// What a folder dialog answers in a test run, where none is ever opened (a dialog on
/// the desktop, waiting for a click nobody makes): the folder the test said, once
/// (`Some(None)`: none said, as a dialog closed without picking). `None` outside a test
/// run: the dialog is the listener's.
pub fn picks_folder() -> Option<Option<PathBuf>> {
    crate::offscreen().then(|| FOLDER.lock().unwrap_or_else(|e| e.into_inner()).take())
}

/// `<mp3|original|wav> <folder>`, of `click export`.
fn export_of(which: &str) -> Result<(crate::export::Format, PathBuf), String> {
    use crate::export::Format;
    let (format, folder) = which.split_once(' ').unwrap_or((which, ""));
    let format = match format {
        "mp3" => Format::Mp3,
        "original" => Format::Original,
        "wav" => Format::Wav,
        _ => return Err("click export <mp3|original|wav> <folder>".to_owned()),
    };
    if folder.trim().is_empty() { Err("click export <mp3|original|wav> <folder>".to_owned()) } else { Ok((format, PathBuf::from(folder.trim()))) }
}

/// The clicks of a test's that the window takes here, in its own frame, and what it
/// shows of an export and of the song's words.
fn clicks(app: &mut crate::App, ctx: &eframe::egui::Context) {
    // "Export folder…" on the page open: its dialog's format, then the folder picked.
    if let Some(which) = asked("export") {
        match export_of(&which) {
            Ok((format, folder)) => {
                *FOLDER.lock().unwrap_or_else(|e| e.into_inner()) = Some(folder);
                let title = app.page.title.trim_matches('"').trim().to_owned();
                let key = crate::export_page_key(app.nav.as_ref(), &title);
                let tracks = app.page.tracks.clone();
                app.start_export_folder(ctx, key, title, tracks, format);
            }
            Err(why) => said(&format!("! {why}")),
        }
    }
    // The progress strip's Cancel.
    if asked("export-cancel").is_some() {
        match &app.export_job {
            Some(job) => job.cancel.store(true, Ordering::Relaxed),
            None => said("! nothing is being exported"),
        }
    }
    if asked("now").is_some() {
        app.open(ctx, crate::Nav::NowPlaying);
    }
    let job = app.export_job.as_ref().map(|job| {
        let p = job.progress.lock().map(|p| p.clone()).unwrap_or_default();
        serde_json::json!({ "title": job.title, "current": p.current, "total": p.total, "exported": p.exported, "skipped": p.skipped, "failed": p.failed, "status": p.status, "cancelling": job.cancel.load(Ordering::Relaxed) })
    });
    let pending = app.pending_export.as_ref().map(|p| serde_json::json!({ "key": p.playlist_key, "name": p.playlist_name, "dir": p.target_dir, "format": p.format }));
    let notice = app.export_notice.as_ref().map(|n| serde_json::json!({ "dir": n.target_dir, "ffmpeg_missing": n.ffmpeg_missing, "title": n.title }));
    shown("export", &serde_json::json!({ "picking": app.export_picking, "job": job, "pending": pending, "notice": notice, "toast": app.toast.as_ref().map(|t| t.1.clone()) }).to_string());
    if job.is_some() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    if WORDS.load(Ordering::Relaxed) {
        let lit = app.lyrics.as_ref().and_then(|(_, lines)| lines.as_ref()).and_then(|lines| lines.get(app.lyric_at).map(|l| format!("{} {}", app.lyric_at, l.1)));
        shown("lyric", lit.as_deref().unwrap_or("-"));
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// `lyrics <ms> <words>|...`: timed words, in order.
fn lyric_lines(rest: &str) -> Result<Vec<crate::lyrics::Line>, String> {
    let lines: Option<Vec<crate::lyrics::Line>> = rest.split('|').map(|l| l.trim().split_once(' ').and_then(|(ms, words)| Some((Some(ms.parse::<u32>().ok()?), words.trim().to_owned())))).collect();
    lines.filter(|l| !l.is_empty() && l.windows(2).all(|w| w[0].0 <= w[1].0)).ok_or_else(|| "lyrics <ms> <words>|... (in order)".to_owned())
}

/// `<list>|<uri>|<artist>|<title>|<secs>`, of `listadd`: the list's name, and the song.
fn list_song(rest: &str) -> Result<(&str, Track), String> {
    match rest.split('|').collect::<Vec<_>>()[..] {
        [list, uri, artist, title, secs] if !list.trim().is_empty() && !uri.is_empty() => Ok((
            list.trim(),
            Track { uri: uri.to_owned(), name: title.to_owned(), artists: artist.to_owned(), credits: vec![(artist.to_owned(), String::new())], album: "e2e".into(), album_id: "e2e".into(), duration_ms: secs.parse::<u32>().unwrap_or(0) * 1000, ..Default::default() },
        )),
        _ => Err("listadd <list>|<uri>|<artist>|<title>|<secs>".to_owned()),
    }
}

/// A music video a test plays (`playvideo`): decoded by the player's own decoder
/// (`video::Video`), and its pictures made into a texture and drawn each frame as the
/// Now Playing page does, on its own clock from when it began.
struct Playing {
    video: crate::video::Video,
    began: Instant,
    tex: Option<eframe::egui::TextureHandle>,
    /// Pictures that came, and whether its first one, or its failing, was said.
    frames: u64,
    told: bool,
}

static VIDEO: Mutex<Option<Playing>> = Mutex::new(None);

/// Draws the test's music video, if one plays, over the window (off-screen: nobody sees
/// it), and says when its first picture came (`video shows <w>x<h> <ms since 1970>`) or
/// that it failed (`video failed`).
fn show_video(ctx: &eframe::egui::Context) {
    use eframe::egui;
    let mut playing = VIDEO.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = playing.as_mut() else { return };
    let pos = p.began.elapsed().as_millis().min(u32::MAX as u128) as u32;
    if let Some((size, pixels)) = p.video.frame(pos) {
        let picture = egui::ColorImage::from_rgba_premultiplied(size, &pixels);
        match &mut p.tex {
            Some(tex) => tex.set(picture, egui::TextureOptions::LINEAR),
            None => p.tex = Some(ctx.load_texture("e2e-music-video", picture, egui::TextureOptions::LINEAR)),
        }
        p.frames += 1;
        if !p.told {
            p.told = true;
            said(&format!("video shows {}x{} {}", size[0], size[1], unix_ms()));
        }
    }
    if p.video.failed() && !p.told {
        p.told = true;
        said("video failed");
    }
    if let Some(tex) = &p.tex {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::NULL.with("e2e-music-video"))).image(tex.id(), ctx.content_rect(), uv, egui::Color32::WHITE);
    }
    ctx.request_repaint_after(Duration::from_millis(16)); // pictures are due many times a second
}

/// `playvideo [<w>x<h>@<fps>] <file>`: a video file of this PC's shown as a music video
/// (1920x1080 at 30 when not said); `playvideo youtube:<id>`: that upload's picture,
/// fetched as a music video's is, only in a run started with `--net`.
fn play_video(rest: &str) -> Result<(), String> {
    let wake = || crate::remote::repaint();
    let video = match rest.strip_prefix("youtube:") {
        Some(id) => {
            if crate::net::sealed() {
                return Err("playvideo youtube:<id> needs a run started with --net".to_owned());
            }
            if !youtube_id_ok(id) {
                return Err(format!("not an upload's id: {id}"));
            }
            crate::video::Video::open(id, 0, 1080.0, wake)
        }
        None => {
            let ((w, h, fps), file) = video_of(rest)?;
            crate::video::Video::e2e_file(Path::new(file), w, h, fps, wake)?
        }
    };
    let was = VIDEO.lock().unwrap_or_else(|e| e.into_inner()).replace(Playing { video, began: Instant::now(), tex: None, frames: 0, told: false });
    drop(was);
    said(&format!("video started {}", unix_ms()));
    crate::remote::repaint();
    Ok(())
}

/// `[<w>x<h>@<fps>] <file>`: the size and pace said (else 1920x1080 at 30), and the file.
fn video_of(rest: &str) -> Result<((f32, f32, f32), &str), String> {
    let usage = || "playvideo [<w>x<h>@<fps>] <file>".to_owned();
    let (first, after) = rest.split_once(' ').unwrap_or((rest, ""));
    let said = first.split_once('x').and_then(|(w, hf)| {
        let (h, fps) = hf.split_once('@')?;
        let (w, h, fps) = (w.parse::<u32>().ok()?, h.parse::<u32>().ok()?, fps.parse::<f32>().ok()?);
        (w >= 16 && h >= 16 && w <= 7680 && h <= 4320 && fps > 0.0 && fps <= 240.0).then_some((w as f32, h as f32, fps))
    });
    let (size, file) = match said {
        Some(size) => (size, after.trim()),
        None => ((1920.0, 1080.0, 30.0), rest.trim()),
    };
    if file.is_empty() { Err(usage()) } else { Ok((size, file)) }
}

/// Whether `id` looks like a YouTube upload's id (11 of A-Z, a-z, 0-9, `-`, `_`).
fn youtube_id_ok(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What a link to play is: a file on this PC's own loopback (`http://127.0.0.1:<port>/…`:
/// the port and the path), or an upload of YouTube's (its id), as `youtube:<id>` or a
/// `https://` link to it (youtube.com, music.youtube.com, m.youtube.com, youtu.be).
#[derive(Debug, PartialEq)]
enum Link<'a> {
    Loopback(u16, &'a str),
    YouTube(&'a str),
}

fn link_of(url: &str) -> Result<Link<'_>, String> {
    if let Some(id) = url.strip_prefix("youtube:") {
        return youtube_id_ok(id).then_some(Link::YouTube(id)).ok_or_else(|| format!("not an upload's id: {id}"));
    }
    if let Some(rest) = url.strip_prefix("http://127.0.0.1:") {
        let (port, path) = rest.split_once('/').map_or((rest, "/"), |(p, _)| (p, &rest[p.len()..]));
        let port = port.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("no port in {url}"))?;
        if path.bytes().any(|b| b.is_ascii_control() || b == b' ') {
            return Err(format!("not a path: {path}"));
        }
        return Ok(Link::Loopback(port, path));
    }
    if let Some(rest) = url.strip_prefix("https://") {
        let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
        let id = match host.to_ascii_lowercase().as_str() {
            "youtu.be" => tail.split(['?', '&', '#']).next(),
            "www.youtube.com" | "youtube.com" | "m.youtube.com" | "music.youtube.com" => tail.strip_prefix("watch?").and_then(|q| q.split(['&', '#']).find_map(|kv| kv.strip_prefix("v="))),
            _ => None,
        };
        return id.filter(|id| youtube_id_ok(id)).map(Link::YouTube).ok_or_else(|| format!("only a YouTube upload's link plays: {url}"));
    }
    Err(format!("only http://127.0.0.1:<port>/…, https:// to YouTube, or youtube:<id>: {url}"))
}

/// `playurl <url> <title>`: a song played from a link (see `Link`). A loopback file is
/// fetched (said as `fetched <url> <bytes> <ms>`, or `! fetch <why>`) and played as a file
/// of this PC's; a YouTube upload is played as a song from YouTube is (only in a run
/// started with `--net`). Said as `picked <uri> <ms since 1970>`; `plays` says when its
/// sound starts.
fn play_url(rest: &str, player: &crate::player::PlayerHandle) -> Result<(), String> {
    let (url, title) = rest.split_once(' ').map_or((rest, "Streamed"), |(u, t)| (u, t.trim()));
    match link_of(url)? {
        Link::YouTube(id) => {
            if crate::net::sealed() {
                return Err("playurl of YouTube needs a run started with --net".to_owned());
            }
            let uri = format!("youtube:{id}");
            said(&format!("picked {uri} {}", unix_ms()));
            player.play_tracks(vec![e2e_track(&uri, title)], 0);
            Ok(())
        }
        Link::Loopback(port, path) => {
            static FETCHES: AtomicU64 = AtomicU64::new(0);
            let ext = path.rsplit_once('.').map(|(_, e)| e).filter(|e| e.len() <= 4 && e.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("wav");
            let name: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(60).collect();
            let dir = crate::config::dir().join("e2e-stream");
            let file = dir.join(format!("{}-{}.{ext}", FETCHES.fetch_add(1, Ordering::Relaxed), name.trim()));
            let (url, path, player) = (url.to_owned(), path.to_owned(), player.clone());
            said(&format!("fetching {url} {}", unix_ms()));
            crate::pool::spawn(move || {
                let begun = Instant::now();
                let fetched = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| fetch_loopback(port, &path, &file));
                match fetched {
                    Ok(bytes) => {
                        said(&format!("fetched {url} {bytes} {}", begun.elapsed().as_millis()));
                        match crate::local::import(&[file]).into_iter().next() {
                            Some(t) => {
                                said(&format!("picked {} {}", t.uri, unix_ms()));
                                player.play_tracks(vec![t], 0);
                            }
                            None => said(&format!("! fetch {url}: no song in it")),
                        }
                    }
                    Err(why) => said(&format!("! fetch {url}: {why}")),
                }
            });
            Ok(())
        }
    }
}

/// Fetches `path` from this PC's own `127.0.0.1:<port>` (plain HTTP/1.0: nothing else
/// is ever reached) into `to`: its bytes.
fn fetch_loopback(port: u16, path: &str, to: &Path) -> Result<u64, String> {
    use std::net::{Ipv4Addr, SocketAddr, TcpStream};
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut conn = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
    conn.set_read_timeout(Some(Duration::from_secs(30))).map_err(|e| e.to_string())?;
    // One write: a request split over several can reach a server that read only the
    // first part and closed, and Windows then resets the connection (os error 10054).
    let req = format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    conn.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut reader = std::io::BufReader::new(conn);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if std::io::BufRead::read_line(&mut reader, &mut line).map_err(|e| e.to_string())? == 0 {
            return Err("no answer".to_owned());
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if head.len() > 64 * 1024 {
            return Err("an answer with no end to its head".to_owned());
        }
        head.push_str(&line);
    }
    let status = head.lines().next().unwrap_or_default();
    if status.split_whitespace().nth(1) != Some("200") {
        return Err(format!("answered {status}"));
    }
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    std::io::copy(&mut reader, &mut out).map_err(|e| e.to_string())
}

/// How long the window took to make its last frame (µs): see `FrameTime`.
static FRAME_US: AtomicU64 = AtomicU64::new(0);

/// Times one frame of the window for `metrics`: its `ui`, from when this is made to
/// when it is dropped (what `--frame-times` measures too). Not the time between two
/// frames: a window with nothing to draw makes none.
pub struct FrameTime(Instant);

impl FrameTime {
    pub fn start() -> Self {
        Self(Instant::now())
    }
}

impl Drop for FrameTime {
    fn drop(&mut self) {
        FRAME_US.store(self.0.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

/// This noobify as Windows counts it now: its working set (bytes), its threads and
/// its open handles. (0 for what Windows wouldn't say.)
#[cfg(windows)]
fn process() -> (usize, u32, u32) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next};
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount};
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let rss = if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 { counters.WorkingSetSize } else { 0 };
        let mut handles = 0u32;
        if GetProcessHandleCount(GetCurrentProcess(), &mut handles) == 0 {
            handles = 0;
        }
        // (Windows lists every thread of the PC: this noobify's are counted out of them.)
        let (pid, mut threads) = (GetCurrentProcessId(), 0u32);
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot != INVALID_HANDLE_VALUE {
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
            if Thread32First(snapshot, &mut entry) != 0 {
                loop {
                    threads += (entry.th32OwnerProcessID == pid) as u32;
                    if Thread32Next(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
        }
        (rss, threads, handles)
    }
}

#[cfg(not(windows))]
fn process() -> (usize, u32, u32) {
    (0, 0, 0)
}

/// The `metrics` line, of a working set in bytes and a frame in µs.
fn metrics_line(rss: usize, threads: u32, handles: u32, frame_us: u64) -> String {
    format!("metrics rss_mb={:.1} threads={threads} handles={handles} frame_ms={:.2}", rss as f64 / (1024.0 * 1024.0), frame_us as f64 / 1000.0)
}

/// Starts taking the test's lines (once): as soon as the window or the player is there
/// (the first screen has no player yet).
pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !crate::offscreen() {
        return;
    }
    ONCE.call_once(|| {
        crate::pool::spawn(run);
    });
    // (From `remote::serve`, the player just there: said at once, before anything it
    // starts says a word, such as going back into a party after an update.)
    if crate::remote::player().is_some() {
        ready();
    }
}

/// Says "ready" to the test, once.
fn ready() {
    static READY: std::sync::Once = std::sync::Once::new();
    READY.call_once(|| said("ready"));
}

fn run() {
    {
        while crate::remote::player().is_none() && !SHOWN.lock().unwrap_or_else(|e| e.into_inner()).contains_key("screen") {
            std::thread::sleep(Duration::from_millis(20));
        }
        ready();
        let mut watching = false;
        let path = crate::config::dir().join("e2e-in.txt");
        let mut read = 0u64;
        let mut last_room = None;
        loop {
            std::thread::sleep(Duration::from_millis(150));
            #[cfg(not(windows))]
            crate::remote::draw_unseen();
            if let Some(f) = crate::along::following() {
                last_room = Some(f.room);
            }
            let player = crate::remote::player();
            if let Some(p) = player.as_ref().filter(|_| !watching) {
                watch(p.clone());
                watching = true;
            }
            let Ok(mut file) = std::fs::File::open(&path) else { continue };
            let mut text = String::new();
            if file.seek(std::io::SeekFrom::Start(read)).is_err() || std::io::Read::by_ref(&mut file).take(1 << 20).read_to_string(&mut text).is_err() {
                continue;
            }
            // Whole lines only: one being written is read next time.
            let Some(end) = text.rfind('\n') else { continue };
            read += end as u64 + 1;
            for line in text[..end].lines().map(str::trim).filter(|l| !l.is_empty()) {
                said(&format!("> {line}"));
                let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
                // Lines for the window, or with no player yet (the first screen).
                if let Some(done) = windowed(what, rest, player.as_ref()) {
                    if let Err(why) = done {
                        said(&format!("! {why}"));
                    }
                    continue;
                }
                let Some(player) = player.clone() else {
                    said("! no player yet");
                    continue;
                };
                // The cold-start stress test's lines (see `coldstart`).
                if let Some(done) = crate::coldstart::line(what, rest, &player) {
                    if let Err(why) = done {
                        said(&format!("! {why}"));
                    }
                    continue;
                }
                // The rate-limit stress test's lines (see `ratelimit_e2e`).
                if let Some(done) = crate::ratelimit_e2e::line(what, rest, &player) {
                    if let Err(why) = done {
                        said(&format!("! {why}"));
                    }
                    continue;
                }
                let done = match what {
                    "name" => {
                        crate::along::set_me(rest);
                        Ok(())
                    }
                    "party" => {
                        let tracks = crate::local::import(&rest.split('|').map(std::path::PathBuf::from).collect::<Vec<_>>());
                        if tracks.is_empty() {
                            Err("no songs in those files".to_owned())
                        } else {
                            crate::along::start_party();
                            player.play_tracks(tracks, 0);
                            Ok(())
                        }
                    }
                    "knock" => {
                        // As the "Ask to listen along" button's link does.
                        crate::link::open(&format!("noobify://along?d={rest}&t=a%20song"));
                        Ok(())
                    }
                    // As the party panel's "Invite someone" does.
                    "invite" => {
                        crate::along::start_party();
                        match crate::discord::invite_link() {
                            Some(link) => {
                                said(&format!("invite {link}"));
                                Ok(())
                            }
                            None => Err("no invite link".to_owned()),
                        }
                    }
                    "accept" => match crate::along::requests().first() {
                        Some(r) => {
                            crate::along::answer(r, true);
                            Ok(())
                        }
                        None => Err("nobody is asking".to_owned()),
                    },
                    "next" => {
                        player.next();
                        Ok(())
                    }
                    // The play button, pressed only where it does what the line says (see
                    // `presses`): the same press a click, the space bar or a media key is.
                    "pause" | "resume" => {
                        let (chosen, playing) = {
                            let s = crate::lock(&player.state);
                            (s.current().is_some(), s.playing)
                        };
                        presses(what == "pause", chosen, playing).map(|press| {
                            if press {
                                player.toggle();
                            }
                        })
                    }
                    // The seek bar let go at `ms` (at its far end, past the song's end).
                    "seek" => seek_ms(rest).and_then(|ms| {
                        let (chosen, length) = {
                            let s = crate::lock(&player.state);
                            (s.current().is_some(), s.length_ms())
                        };
                        let ms = seek_to(ms, chosen, length)?;
                        player.seek(ms);
                        said(&format!("seeked {ms}"));
                        Ok(())
                    }),
                    "prev" => {
                        let chosen = crate::lock(&player.state).current().is_some();
                        if chosen {
                            player.prev();
                            Ok(())
                        } else {
                            Err("nothing plays".to_owned())
                        }
                    }
                    // The shuffle button, pressed until it shows what was asked: off,
                    // shuffle, smart shuffle, off again.
                    "shuffle" => shuffle_mode(rest).and_then(|want| {
                        let now = crate::lock(&player.state).modes().0;
                        for _ in 0..presses_to(now, want) {
                            player.cycle_shuffle();
                        }
                        let now = crate::lock(&player.state).modes().0;
                        if now == want {
                            said(&format!("shuffle {}", SHUFFLES[now as usize % 3]));
                            Ok(())
                        } else {
                            Err(format!("shuffle is {}", SHUFFLES[now as usize % 3]))
                        }
                    }),
                    // The repeat button, pressed until it shows what was asked (see
                    // `views::repeat_after`): nothing for a party's guest to press.
                    "repeat" => repeat_mode(rest).and_then(|want| {
                        let guest = crate::along::following().is_some();
                        let mut now = repeat_of(crate::lock(&player.state).modes().1);
                        while now != want {
                            let Some(then) = crate::views::repeat_after(now, guest) else {
                                return Err("the host controls repeat in this party".to_owned());
                            };
                            player.set_repeat(then);
                            now = then;
                        }
                        said(&format!("repeat {}", repeat_name(now)));
                        Ok(())
                    }),
                    // The volume set and kept, as the remote sets it: the window's own
                    // slider picks it up from the player (see `App::poll`).
                    "volume" => volume_of(rest).map(|v| {
                        player.set_volume(v);
                        crate::config::update(|c| c.volume = v);
                        crate::remote::repaint();
                        said(&format!("volume {}", (v * 100.0).round()));
                    }),
                    "songs" => {
                        *SONGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(PathBuf::from(rest));
                        Ok(())
                    }
                    // The PC offline from now for this many seconds (see `net::pretend_for`).
                    "offline" => match rest.parse() {
                        Ok(secs) => {
                            crate::net::pretend_for(secs);
                            Ok(())
                        }
                        Err(_) => Err("offline <secs>".to_owned()),
                    },
                    "fetch" => match rest.parse() {
                        Ok(ms) => {
                            FETCH_MS.store(ms, Ordering::Relaxed);
                            Ok(())
                        }
                        Err(_) => Err("fetch <ms>".to_owned()),
                    },
                    "pick" => {
                        let (uri, name) = rest.split_once(' ').unwrap_or((rest, "Picked"));
                        said(&format!("picked {uri} {}", unix_ms()));
                        player.play_tracks(vec![e2e_track(uri, name)], 0);
                        Ok(())
                    }
                    "import" => {
                        let tracks = crate::local::import(&rest.split('|').map(std::path::PathBuf::from).collect::<Vec<_>>());
                        if tracks.is_empty() { Err("no songs in those files".to_owned()) } else { Ok(()) }
                    }
                    "release" => match rest.split('|').collect::<Vec<_>>()[..] {
                        [artist, title, secs, uri] => {
                            let t = Track { uri: uri.to_owned(), name: title.to_owned(), artists: artist.to_owned(), credits: vec![(artist.to_owned(), String::new())], album: "e2e".into(), album_id: "e2e".into(), duration_ms: secs.parse::<u32>().unwrap_or(0) * 1000, ..Default::default() };
                            RELEASES.lock().unwrap_or_else(|e| e.into_inner()).push(t);
                            Ok(())
                        }
                        _ => Err("release <artist>|<title>|<secs>|<uri>".to_owned()),
                    },
                    "pickfile" => match crate::local::import(&[PathBuf::from(rest)]).into_iter().next() {
                        Some(t) => {
                            said(&format!("picked {} {}", t.uri, unix_ms()));
                            player.play_tracks(vec![t], 0);
                            Ok(())
                        }
                        None => Err("no song in that file".to_owned()),
                    },
                    "picklist" => {
                        let tracks: Vec<Track> = rest.split('|').filter_map(|p| p.split_once(' ')).map(|(uri, name)| e2e_track(uri, name)).collect();
                        player.play_tracks(tracks, 0);
                        Ok(())
                    }
                    "queue" => {
                        let (uri, name) = rest.split_once(' ').unwrap_or((rest, "Queued"));
                        player.enqueue(e2e_track(uri, name), false);
                        Ok(())
                    }
                    "stay" | "leaveparty" => match crate::along::leave_asked() {
                        Some(_) => {
                            crate::along::answer_leave(what == "leaveparty");
                            Ok(())
                        }
                        None => Err("nothing is asked".to_owned()),
                    },
                    "control" => {
                        let on = rest == "on";
                        crate::along::set_party_open(on);
                        Ok(())
                    }
                    "unqueue" => {
                        let at = player.state.lock().unwrap_or_else(|e| e.into_inner()).queue.iter().position(|t| t.uri == rest);
                        match at {
                            Some(i) => {
                                player.remove(i);
                                Ok(())
                            }
                            None => Err(format!("{rest} isn't in the queue")),
                        }
                    }
                    "ask" => {
                        let (uri, name) = rest.split_once(' ').unwrap_or((rest, "Asked"));
                        let t = e2e_track(uri, name);
                        if crate::along::ask(crate::along::Ask::Play(vec![t], 0)) { Ok(()) } else { Err("not listening along".to_owned()) }
                    }
                    "remove" | "block" => match crate::along::party().and_then(|p| p.members.into_iter().find(|m| m.name == rest)) {
                        Some(m) => {
                            crate::along::remove(&m.id, what == "block");
                            Ok(())
                        }
                        None => Err(format!("{rest} isn't in the party")),
                    },
                    // A link opened, as Windows hands noobify one (`noobify://along?…`).
                    "open" => {
                        crate::link::open(rest);
                        Ok(())
                    }
                    // A party's invite link pasted in the search box.
                    "paste" => {
                        if crate::along::join_link(rest) { Ok(()) } else { Err("not a party's link".to_owned()) }
                    }
                    // The party settings' "Who your invite link lets in", and "Make a new link".
                    "linkjoins" => {
                        crate::along::set_link_joins_straight(rest == "straight");
                        Ok(())
                    }
                    "resetlink" => {
                        crate::along::reset_link();
                        Ok(())
                    }
                    "rejoin" => match last_room.clone() {
                        Some(room) => {
                            crate::along::follow(room);
                            Ok(())
                        }
                        None => Err("no room followed yet".to_owned()),
                    },
                    "leave" => {
                        if crate::along::following().is_some() {
                            crate::along::leave();
                        } else {
                            crate::along::hand_over();
                        }
                        Ok(())
                    }
                    "end" => {
                        crate::along::end_party();
                        Ok(())
                    }
                    "react" => match crate::reactions::KINDS.iter().position(|(w, _)| *w == rest) {
                        Some(kind) if crate::reactions::send(kind) => Ok(()),
                        Some(_) => Err("the reaction wasn't sent".to_owned()),
                        None => Err(format!("no reaction {rest}")),
                    },
                    // The party's chat (see `party_chat`): said as from its box, and the host's say.
                    "chat" => {
                        let me = crate::along::party().map(|p| p.me).unwrap_or_default();
                        let mut chat = crate::party_chat::chat();
                        chat.draft = rest.to_owned();
                        match chat.say(crate::party_chat::clock(), &me, crate::party_chat::muted()) {
                            crate::party_chat::Said::Sent | crate::party_chat::Said::Party => Ok(()),
                            other => Err(format!("chat {other:?}")),
                        }
                    }
                    "chathost" => match rest.split_once(' ').unwrap_or((rest, "")) {
                        ("clear", _) => {
                            crate::party_chat::clear();
                            Ok(())
                        }
                        ("on" | "off", _) => {
                            crate::party_chat::enable(rest == "on");
                            Ok(())
                        }
                        (how, name) => match crate::along::party().and_then(|p| p.members.into_iter().find(|m| m.name == name)) {
                            Some(m) => {
                                crate::party_chat::mute(&m.id, &m.who, how == "mute");
                                Ok(())
                            }
                            None => Err(format!("{name} isn't in the party")),
                        },
                    },
                    // The song playing liked, as from its heart (see `App::set_liked`).
                    "like" => {
                        let here = crate::lock(&player.state).current().cloned();
                        match here {
                            Some(t) => {
                                crate::party_log::like_here(&t);
                                Ok(())
                            }
                            None => Err("nothing plays".to_owned()),
                        }
                    }
                    // (A part that is no file, `<uri> <title>`, is a streamed song of the test's.)
                    "playfiles" => {
                        let tracks: Vec<Track> = rest.split('|').flat_map(|part| match part.split_once(' ').filter(|_| !Path::new(part).exists()) {
                            Some((uri, name)) if !uri.contains('\\') => vec![e2e_track(uri, name)],
                            _ => crate::local::import(&[PathBuf::from(part)]),
                        }).collect();
                        if tracks.is_empty() {
                            Err("no songs in those files".to_owned())
                        } else {
                            player.play_tracks(tracks, 0);
                            Ok(())
                        }
                    }
                    // Closing as an update closes noobify (see `rejoin`), with no update.
                    "updatequit" => {
                        crate::update::pretend_applying();
                        crate::remote::close();
                        Ok(())
                    }
                    // The host's say on going into another party from their own (see
                    // `along::join_asked`): `yes` or `no`.
                    "joinanswer" => {
                        if crate::along::join_asked().is_none() {
                            Err("nothing asked".to_owned())
                        } else {
                            crate::along::answer_join(rest == "yes");
                            Ok(())
                        }
                    }
                    // A member's stats card opened, as from their row (afresh: `statsagain`),
                    // said as `stats <name> card <top artist>|not-shared|unreached`; and
                    // whether this noobify shares its own.
                    "stats" => crate::member_stats::e2e_ask(rest, false),
                    "statsagain" => crate::member_stats::e2e_ask(rest, true),
                    "sharestats" => {
                        let on = rest == "on";
                        crate::config::update(|c| c.party_stats.on = on);
                        Ok(())
                    }
                    // Nothing playing any more, the music video shown let go too: said as
                    // `stopped`, once the player has nothing chosen (`shows -`).
                    "stop" => {
                        drop(VIDEO.lock().unwrap_or_else(|e| e.into_inner()).take());
                        player.e2e_stop();
                        said("stopped");
                        Ok(())
                    }
                    "playurl" => play_url(rest, &player),
                    "playvideo" => play_video(rest),
                    // The song switched to its video's sound, or back, from where it is,
                    // as the window asks it of the player (see `App::revoice`).
                    "revoice" => {
                        let to_video = match rest {
                            "video" => Some(true),
                            "song" => Some(false),
                            _ => None,
                        };
                        // (The lock let go of before the player is asked.)
                        let now = {
                            let s = crate::lock(&player.state);
                            s.current().map(|t| (t.uri.clone(), s.position_ms()))
                        };
                        match (to_video, now) {
                            (None, _) => Err("revoice <video|song>".to_owned()),
                            (_, None) => Err("nothing plays".to_owned()),
                            (Some(to_video), Some((uri, at))) => {
                                player.revoice(&uri, to_video, at);
                                said(&format!("revoice asked {rest} {at}"));
                                Ok(())
                            }
                        }
                    }
                    // A song added to a playlist of the listener's own, as "Add to
                    // playlist" adds it (the playlist made first when it isn't there).
                    "listadd" => list_song(rest).map(|(list, song)| {
                        let id = crate::library::playlists(&[]).into_iter().find(|c| crate::library::is_own(&c.id) && c.name == list).map_or_else(|| crate::library::create(list).id, |c| c.id);
                        crate::youtube::edit_extras(&id, |songs| {
                            if songs.iter().all(|t| t.uri != song.uri) {
                                songs.push(song);
                            }
                        });
                        said(&format!("listed {list} {}", crate::youtube::extras(&id).len()));
                        crate::remote::repaint();
                    }),
                    "video" if rest == "off" => {
                        let was = VIDEO.lock().unwrap_or_else(|e| e.into_inner()).take();
                        let frames = was.as_ref().map_or(0, |v| v.frames);
                        drop(was);
                        said(&format!("video off {frames}"));
                        Ok(())
                    }
                    _ => Err("no such line".to_owned()),
                };
                if let Err(why) = done {
                    said(&format!("! {why}"));
                }
            }
        }
    }
}

/// A line that needs no player (the first screen has none), or is for the window: what
/// came of it; `None` for the rest.
fn windowed(what: &str, rest: &str, player: Option<&crate::player::PlayerHandle>) -> Option<Result<(), String>> {
    Some(match what {
        "status" => {
            said(&format!("status {}", status(player)));
            Ok(())
        }
        "quit" => {
            crate::remote::close();
            Ok(())
        }
        "click" => {
            let (what, which) = rest.split_once(' ').unwrap_or((rest, ""));
            ASKED.lock().unwrap_or_else(|e| e.into_inner()).push((what.to_owned(), which.to_owned()));
            crate::remote::repaint();
            Ok(())
        }
        "metrics" => {
            let (rss, threads, handles) = process();
            said(&metrics_line(rss, threads, handles, FRAME_US.load(Ordering::Relaxed)));
            Ok(())
        }
        "viz" => look(rest).map(|style| ask_window(Window::Look(style))),
        "resize" => window_size(rest).map(|(w, h)| ask_window(Window::Size(w, h))),
        // The speakers going wrong, pretended (see `output::fault`).
        "device-switch" => rate_of(rest).map(|rate| {
            crate::output::fault::switch(rate);
            said(&format!("device switched {}", if rate == 0 { "own".to_owned() } else { rate.to_string() }));
        }),
        "device-wedge" => on_off(rest).map(|on| {
            crate::output::fault::wedge(on);
            said(&format!("device wedged {}", if on { "on" } else { "off" }));
        }).ok_or_else(|| "device-wedge <on|off>".to_owned()),
        // Settings' "Move…" on Offline songs & storage with `rest` picked (nested as a
        // folder picked is), or its "Reset to default": on the pool, as Settings runs it.
        "bankmove" => {
            if rest.trim().is_empty() {
                return Some(Err("bankmove <folder>|default".to_owned()));
            }
            let to = if rest == "default" { crate::bank_place::default_dir() } else { crate::bank_place::nest(Path::new(rest)) };
            crate::pool::spawn(move || {
                match crate::bank_place::move_to(&to) {
                    Ok(words) => said(&format!("bank moved {words}")),
                    Err(why) => said(&format!("bank stayed {why}")),
                }
                crate::remote::repaint();
            });
            Ok(())
        }
        "lyrics" => lyric_lines(rest).map(|lines| ask_window(Window::Lyrics(lines))),
        // Settings' "Work offline".
        "workoffline" => {
            crate::settings::set_work_offline(rest == "on");
            Ok(())
        }
        // Settings' Remove, on a music folder.
        "unfolder" => {
            crate::folders::remove(rest);
            crate::remote::repaint();
            Ok(())
        }
        _ => return None,
    })
}

/// Whether `pause` (or `resume`) presses the play button: with a song `chosen`, only
/// when it isn't already as asked (`playing` or not), so the line never does the
/// opposite of what it says. With no song there is nothing to press.
fn presses(pause: bool, chosen: bool, playing: bool) -> Result<bool, String> {
    if !chosen {
        return Err("nothing plays".to_owned());
    }
    Ok(playing == pause)
}

/// `seek <ms>`: how far into the song.
fn seek_ms(rest: &str) -> Result<u32, String> {
    rest.parse::<u64>().map(|ms| ms.min(u32::MAX as u64) as u32).map_err(|_| "seek <ms>".to_owned())
}

/// Where a seek to `ms` lands in a song `length` ms long (0: not known yet, and taken as
/// asked): past its end is its end, where the seek bar ends. With no song there is
/// nowhere to seek.
fn seek_to(ms: u32, chosen: bool, length: u32) -> Result<u32, String> {
    if !chosen {
        return Err("nothing plays".to_owned());
    }
    Ok(if length > 0 { ms.min(length) } else { ms })
}

/// Shuffle as the test names it, in the order the shuffle button goes round (and as
/// `State::modes` numbers it).
const SHUFFLES: [&str; 3] = ["off", "on", "smart"];

/// `shuffle off|on|smart`, as `State::modes` numbers it.
fn shuffle_mode(rest: &str) -> Result<u8, String> {
    SHUFFLES.iter().position(|name| *name == rest).map(|at| at as u8).ok_or_else(|| "shuffle <off|on|smart>".to_owned())
}

/// How many presses of the shuffle button take it from `now` to `want`.
fn presses_to(now: u8, want: u8) -> u8 {
    (want % 3 + 3 - now % 3) % 3
}

/// `repeat off|all|one`.
fn repeat_mode(rest: &str) -> Result<crate::player::Repeat, String> {
    use crate::player::Repeat;
    match rest {
        "off" => Ok(Repeat::Off),
        "all" => Ok(Repeat::All),
        "one" => Ok(Repeat::Track),
        _ => Err("repeat <off|all|one>".to_owned()),
    }
}

/// Repeat as `State::modes` numbers it.
fn repeat_of(mode: u8) -> crate::player::Repeat {
    use crate::player::Repeat;
    match mode {
        1 => Repeat::All,
        2 => Repeat::Track,
        _ => Repeat::Off,
    }
}

fn repeat_name(repeat: crate::player::Repeat) -> &'static str {
    use crate::player::Repeat;
    match repeat {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::Track => "one",
    }
}

/// `volume <0..100>`, as the slider holds it (0 to 1).
fn volume_of(rest: &str) -> Result<f32, String> {
    rest.parse::<u32>().ok().filter(|v| *v <= 100).map(|v| v as f32 / 100.0).ok_or_else(|| "volume <0..100>".to_owned())
}

/// A look's name as the test says it: its own (`scenes::LOOKS`), in small letters.
fn look_name(style: u8) -> String {
    crate::scenes::LOOKS[crate::scenes::place(style)].1.to_lowercase()
}

/// `viz <look>`: one of the visualiser's looks by name, or `off`.
fn look(rest: &str) -> Result<u8, String> {
    use crate::scenes::LOOKS;
    LOOKS.iter().find(|(_, name)| name.to_lowercase() == rest).map(|(style, _)| *style).ok_or_else(|| format!("viz <{}>", LOOKS.map(|(_, name)| name.to_lowercase()).join("|")))
}

/// The largest side `resize` takes.
const WIDEST: u32 = 16_384;

/// `resize <w> <h>`, in points.
fn window_size(rest: &str) -> Result<(u32, u32), String> {
    let side = |s: &str| s.parse::<u32>().ok().filter(|n| (1..=WIDEST).contains(n));
    match rest.split_whitespace().collect::<Vec<_>>()[..] {
        [w, h] => side(w).zip(side(h)),
        _ => None,
    }
    .ok_or_else(|| format!("resize <w> <h> (1..{WIDEST} each)"))
}

/// `device-switch <rate>`: one of the rates the speakers can pretend, or `own` (0).
fn rate_of(rest: &str) -> Result<u32, String> {
    let rates = crate::output::fault::RATES;
    if rest == "own" {
        return Ok(0);
    }
    rest.parse::<u32>().ok().filter(|r| rates.contains(r)).ok_or_else(|| format!("device-switch <{}|own>", rates.map(|r| r.to_string()).join("|")))
}

/// `on` or `off`, and nothing else.
fn on_off(rest: &str) -> Option<bool> {
    match rest {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// A song of the test's, as a song from YouTube would be (its album known: nothing is
/// looked up for it).
fn e2e_track(uri: &str, name: &str) -> Track {
    Track { uri: uri.to_owned(), name: name.to_owned(), artists: "e2e".into(), album: "e2e".into(), album_id: "e2e".into(), duration_ms: 200_000, ..Default::default() }
}

/// How things are here, for the test: the room (followed, or this noobify's own), who is
/// in the party, and what plays.
fn status(player: Option<&crate::player::PlayerHandle>) -> serde_json::Value {
    let following = crate::along::following();
    let (mut current, mut current_uri, mut queue, mut failed, mut sounds, mut paused, mut at_ms, mut listed) = (None, None, Vec::new(), false, false, false, 0, Vec::new());
    let (mut length_ms, mut shuffle, mut repeat, mut volume) = (0, SHUFFLES[0], repeat_name(crate::player::Repeat::Off), None);
    if let Some(player) = player {
        let s = player.state.lock().unwrap_or_else(|e| e.into_inner());
        current = s.current().map(|t| t.name.clone());
        current_uri = s.current().map(|t| t.uri.clone());
        queue = s.coming(20).into_iter().map(|t| t.uri).collect();
        (failed, sounds, at_ms) = (s.failed, s.playing && !s.loading, s.position_ms());
        paused = s.current().is_some() && !s.playing;
        listed = s.queue.clone();
        length_ms = s.length_ms();
        (shuffle, repeat) = (SHUFFLES[s.modes().0 as usize % 3], repeat_name(repeat_of(s.modes().1)));
        drop(s);
        volume = Some((player.volume() * 100.0).round() as u32);
    }
    let (device_rate, device_wedged) = crate::output::fault::asked();
    // The party's songs to come as this noobify shows them, each with who added it.
    let up_next: Vec<String> = match crate::along::room_queue() {
        Some(room) if following.is_some() => room.into_iter().map(|(t, by)| format!("{} {by}", t.uri)).collect(),
        _ => player.map(|p| p.state.lock().unwrap_or_else(|e| e.into_inner()).coming(20).into_iter().map(|t| format!("{} {}", t.uri, crate::along::added_by(&t.uri))).collect()).unwrap_or_default(),
    };
    // Songs a list shows greyed, passed over (as `views` greys them): offline (or while
    // YouTube refuses), those not on this PC.
    let refused = crate::youtube::refused() || !crate::net::up();
    let greyed: Vec<String> = listed.iter().filter(|t| refused && !crate::player::playable_now(t)).map(|t| t.uri.clone()).collect();
    // The playlists made here (a folder's own, "Local files"…), by name, with their songs.
    let lists: serde_json::Map<String, serde_json::Value> = crate::library::playlists(&[]).into_iter().filter(|c| crate::library::is_own(&c.id)).map(|c| (c.name, serde_json::json!(crate::youtube::extras(&c.id).into_iter().map(|t| t.name).collect::<Vec<_>>()))).collect();
    let folders = crate::folders::status();
    let party = crate::along::party();
    // The test's music video (`playvideo`): pictures shown, whether it failed, its size.
    // (Put in after: one more field and `json!` runs out of room.)
    let video = VIDEO.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|v| serde_json::json!({ "frames": v.frames, "failed": v.video.failed(), "size": v.tex.as_ref().map(|t| t.size()) }));
    let mut all = serde_json::json!({
        "following": following.as_ref().map(|f| f.room.door.clone()),
        "token": following.as_ref().map(|f| f.room.token.clone()),
        "door": following.is_none().then(|| crate::along::room().door),
        "hosting": crate::along::hosting(),
        "started": crate::along::started(),
        "chat": crate::party_chat::for_a_test(),
        "host": party.as_ref().map(|p| p.host.name.clone()),
        "members": party.map(|p| p.members.into_iter().map(|m| m.name).collect::<Vec<_>>()).unwrap_or_default(),
        "playing": current,
        "uri": current_uri,
        "failed": failed,
        "queue": queue,
        "up_next": up_next,
        "leave_asked": crate::along::leave_asked().map(|t| t.name),
        // Who asks to join, as the host's asks card shows them (from Discord or a knock).
        "asking": crate::along::requests().into_iter().map(|r| r.name).collect::<Vec<_>>(),
        "my_id": crate::along::my_public_id(),
        "who": crate::along::my_who(),
        "join_asked": crate::along::join_asked().map(|(heir, _)| heir),
        "knocking": crate::along::knocking_for().is_some(),
        "rejoining": crate::along::rejoining(),
        "recap": crate::party_log::e2e_status(),
        "recap_showing": crate::party_log::showing().is_some(),
        "sounds": sounds,
        "paused": paused,
        "at_ms": at_ms,
        "length_ms": length_ms,
        "shuffle": shuffle,
        "repeat": repeat,
        "volume": volume,
        "viz": look_name(crate::config::load().viz_style),
        "viz_fed": crate::viz::fed_now(),
        "device_rate": device_rate,
        "device_wedged": device_wedged,
        "greyed": greyed,
        "net": format!("{:?}", crate::net::state()),
        "work_offline": crate::config::load().work_offline,
        "music_folders": crate::folders::all(),
        "folders_busy": folders.busy,
        "lists": lists,
        "liked": crate::youtube::saved().into_iter().map(|t| t.name).collect::<Vec<_>>(),
        "shown": SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    });
    all["video"] = video.into();
    // Where the song bank is, whether it can be written to, and the songs in it.
    let bank = crate::bank_place::current();
    let songs = std::fs::read_dir(&bank).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "audio")).count();
    all["bank"] = serde_json::json!({ "dir": bank, "custom": crate::bank_place::custom(), "ready": crate::bank_place::ready(), "moving": crate::bank_place::moving(), "said": crate::bank_place::said(), "trouble": crate::bank_place::trouble(), "songs": songs, "left_in": crate::config::load().bank_from });
    // What was asked of YouTube (or, sealed, would have been), and the hour's checks.
    let (used, listed_left) = crate::youtube::e2e_checks();
    all["yt"] = serde_json::json!({ "attempts": crate::limits::e2e_counts::attempts("YouTube"), "checks_used": used, "listed_left": listed_left, "limited": crate::youtube::refused() });
    all["revoices"] = player.map(|p| crate::lock(&p.state).revoices()).into();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `pause` presses the play button only while the song plays, `resume` only while
    /// it is paused: said twice, neither undoes itself.
    #[test]
    fn pause_and_resume_press_play_only_where_it_does_what_they_say() {
        assert_eq!(presses(true, true, true), Ok(true));
        assert_eq!(presses(true, true, false), Ok(false));
        assert_eq!(presses(false, true, false), Ok(true));
        assert_eq!(presses(false, true, true), Ok(false));
    }

    /// `seek` takes a count of ms and nothing else; past the song's end it lands on the
    /// end, 0 is the start, and a length not known yet is no end to stop at.
    #[test]
    fn seek_takes_ms_and_stops_at_the_songs_end() {
        assert_eq!(seek_ms("0"), Ok(0));
        assert_eq!(seek_ms("90000"), Ok(90_000));
        assert_eq!(seek_ms("99999999999999"), Ok(u32::MAX));
        for bad in ["", "-1", "1.5", "ten", "5 6", "5s"] {
            assert_eq!(seek_ms(bad), Err("seek <ms>".to_owned()), "{bad:?}");
        }
        assert_eq!(seek_to(0, true, 200_000), Ok(0));
        assert_eq!(seek_to(90_000, true, 200_000), Ok(90_000));
        assert_eq!(seek_to(200_000, true, 200_000), Ok(200_000));
        assert_eq!(seek_to(u32::MAX, true, 200_000), Ok(200_000));
        assert_eq!(seek_to(90_000, true, 0), Ok(90_000));
        assert_eq!(seek_to(0, false, 0), Err("nothing plays".to_owned()));
        assert_eq!(seek_to(5, false, 200_000), Err("nothing plays".to_owned()));
    }

    /// `shuffle` names the three the button goes round, and is pressed just as often
    /// as takes it there: never when it already shows what was asked.
    #[test]
    fn shuffle_is_pressed_round_to_what_was_asked() {
        assert_eq!((shuffle_mode("off"), shuffle_mode("on"), shuffle_mode("smart")), (Ok(0), Ok(1), Ok(2)));
        for bad in ["", "On", "true", "1", "smart shuffle", "off "] {
            assert_eq!(shuffle_mode(bad), Err("shuffle <off|on|smart>".to_owned()), "{bad:?}");
        }
        for now in 0..3u8 {
            assert_eq!(presses_to(now, now), 0);
            for want in 0..3u8 {
                assert_eq!((now + presses_to(now, want)) % 3, want);
            }
        }
        assert_eq!((presses_to(0, 2), presses_to(2, 0), presses_to(2, 1)), (2, 1, 2));
    }

    /// `repeat` names the three the button goes round, as `status` says them back and
    /// as the settings number them; pressed round (`views::repeat_after`), each is
    /// reached from each, and a party's guest has nothing to press.
    #[test]
    fn repeat_is_named_and_pressed_round_to_what_was_asked() {
        use crate::player::Repeat;
        assert!(repeat_mode("off") == Ok(Repeat::Off) && repeat_mode("all") == Ok(Repeat::All) && repeat_mode("one") == Ok(Repeat::Track));
        for bad in ["", "track", "One", "2", "all "] {
            assert!(repeat_mode(bad) == Err("repeat <off|all|one>".to_owned()), "{bad:?}");
        }
        for (mode, repeat) in [(0, Repeat::Off), (1, Repeat::All), (2, Repeat::Track)] {
            assert!(repeat_of(mode) == repeat);
            assert!(repeat_mode(repeat_name(repeat)) == Ok(repeat));
            for want in [Repeat::Off, Repeat::All, Repeat::Track] {
                let (mut now, mut presses) = (repeat, 0);
                while now != want {
                    now = crate::views::repeat_after(now, false).unwrap();
                    presses += 1;
                    assert!(presses < 3);
                }
            }
            assert!(crate::views::repeat_after(repeat, true).is_none());
        }
        assert!(repeat_of(9) == Repeat::Off);
    }

    /// `volume` takes 0 to 100, whole, and gives the slider's 0 to 1.
    #[test]
    fn volume_takes_0_to_100() {
        assert_eq!((volume_of("0"), volume_of("100"), volume_of("35")), (Ok(0.0), Ok(1.0), Ok(0.35)));
        for bad in ["", "101", "-1", "50%", "0.5", "loud", "1000"] {
            assert_eq!(volume_of(bad), Err("volume <0..100>".to_owned()), "{bad:?}");
        }
    }

    /// `viz` takes each look by its own name (`scenes::LOOKS`) and `off`, and no other.
    #[test]
    fn viz_takes_each_look_by_name() {
        use crate::scenes::{AURORA, CLASSIC, LOOKS, OFF, STAGE};
        assert_eq!((look("stage"), look("aurora"), look("classic"), look("off")), (Ok(STAGE), Ok(AURORA), Ok(CLASSIC), Ok(OFF)));
        for (style, _) in LOOKS {
            assert_eq!(look(&look_name(style)), Ok(style));
        }
        for bad in ["", "Stage", "halo", "bars", "2", "on", "aurora "] {
            assert_eq!(look(bad), Err("viz <stage|aurora|liquid horizon|harmonic phase|classic|off>".to_owned()), "{bad:?}");
        }
    }

    /// `resize` takes two whole sides, each at least 1 and no wider than `WIDEST`.
    #[test]
    fn resize_takes_two_sides() {
        assert_eq!(window_size("1280 800"), Ok((1280, 800)));
        assert_eq!(window_size("  1 16384 "), Ok((1, 16_384)));
        for bad in ["", "1280", "1280x800", "1280 800 2", "0 800", "1280 0", "-5 800", "1280.5 800", "16385 800", "w h"] {
            assert_eq!(window_size(bad), Err("resize <w> <h> (1..16384 each)".to_owned()), "{bad:?}");
        }
    }

    /// `device-switch` takes the three rates and `own`; `device-wedge` only on and off.
    #[test]
    fn the_speakers_faults_take_only_what_they_name() {
        assert_eq!((rate_of("48000"), rate_of("44100"), rate_of("16000"), rate_of("own")), (Ok(48_000), Ok(44_100), Ok(16_000), Ok(0)));
        for bad in ["", "0", "8000", "96000", "48k", "48000 ", "-48000", "Own"] {
            assert_eq!(rate_of(bad), Err("device-switch <48000|44100|16000|own>".to_owned()), "{bad:?}");
        }
        assert_eq!((on_off("on"), on_off("off")), (Some(true), Some(false)));
        for bad in ["", "On", "1", "true", "on ", "wedge"] {
            assert_eq!(on_off(bad), None, "{bad:?}");
        }
    }

    /// The `metrics` line is one line of four numbers, as the test reads it; and
    /// Windows does say what this process holds.
    #[test]
    fn metrics_is_one_line_of_four_numbers() {
        assert_eq!(metrics_line(200 * 1024 * 1024 + 512 * 1024, 41, 1234, 16_670), "metrics rss_mb=200.5 threads=41 handles=1234 frame_ms=16.67");
        assert_eq!(metrics_line(0, 0, 0, 0), "metrics rss_mb=0.0 threads=0 handles=0 frame_ms=0.00");
        let (rss, threads, handles) = process();
        if cfg!(windows) {
            assert!(rss > 1024 * 1024 && threads >= 1 && handles >= 1, "{rss} {threads} {handles}");
        }
        let line = metrics_line(rss, threads, handles, 2_500);
        let fields: Vec<&str> = line.split(' ').collect();
        assert_eq!(fields.len(), 5);
        for (field, name) in fields[1..].iter().zip(["rss_mb", "threads", "handles", "frame_ms"]) {
            let (key, value) = field.split_once('=').unwrap();
            assert_eq!(key, name);
            assert!(value.parse::<f64>().is_ok(), "{field}");
        }
    }

    /// A frame's time is the last one's, from when its timer is made to when it goes.
    #[test]
    fn a_frame_is_timed_from_start_to_drop() {
        let timed = FrameTime::start();
        std::thread::sleep(Duration::from_millis(20));
        drop(timed);
        let took = FRAME_US.load(Ordering::Relaxed);
        assert!((20_000..5_000_000).contains(&took), "{took}");
    }

    /// With no song chosen, the test is told so (not "no such line", which a test takes
    /// for a build without these lines).
    #[test]
    fn pause_and_resume_with_no_song_say_nothing_plays() {
        for (pause, playing) in [(true, false), (false, false), (true, true), (false, true)] {
            assert_eq!(presses(pause, false, playing), Err("nothing plays".to_owned()));
        }
    }

    /// `playvideo` takes a file, with its size and pace said before it or not; a size
    /// out of reason is taken for part of the file's name.
    #[test]
    fn playvideo_takes_a_file_and_maybe_its_size() {
        assert_eq!(video_of(r"C:\t\a b.mp4"), Ok(((1920.0, 1080.0, 30.0), r"C:\t\a b.mp4")));
        assert_eq!(video_of(r"1280x720@60 C:\t\a b.mp4"), Ok(((1280.0, 720.0, 60.0), r"C:\t\a b.mp4")));
        assert_eq!(video_of("0x720@60 x.mp4"), Ok(((1920.0, 1080.0, 30.0), "0x720@60 x.mp4")));
        assert!(video_of("").is_err());
        assert!(video_of("1280x720@30").is_err(), "a size with no file");
        assert!(video_of("1280x720@30 ").is_err());
    }

    /// `playurl` plays only this PC's own loopback over HTTP, or a YouTube upload: never
    /// another host, another scheme, or a name for this PC that would be looked up.
    #[test]
    fn playurl_takes_only_loopback_or_youtube() {
        assert_eq!(link_of("http://127.0.0.1:8080/a/b.wav"), Ok(Link::Loopback(8080, "/a/b.wav")));
        assert_eq!(link_of("http://127.0.0.1:8080"), Ok(Link::Loopback(8080, "/")));
        assert_eq!(link_of("youtube:dQw4w9WgXcQ"), Ok(Link::YouTube("dQw4w9WgXcQ")));
        assert_eq!(link_of("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3"), Ok(Link::YouTube("dQw4w9WgXcQ")));
        assert_eq!(link_of("https://music.youtube.com/watch?list=x&v=dQw4w9WgXcQ"), Ok(Link::YouTube("dQw4w9WgXcQ")));
        assert_eq!(link_of("https://youtu.be/dQw4w9WgXcQ?si=1"), Ok(Link::YouTube("dQw4w9WgXcQ")));
        for no in [
            "http://localhost:8080/a.wav",
            "http://127.0.0.2:8080/a.wav",
            "http://127.0.0.1.evil.com:80/a.wav",
            "http://127.0.0.1:0/a.wav",
            "http://127.0.0.1:99999/a.wav",
            "http://127.0.0.1:8080/a b.wav",
            "http://example.com/a.wav",
            "https://example.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com.evil.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=short",
            "youtube:../../x",
            "file:///C:/a.wav",
            "ftp://127.0.0.1:21/a.wav",
        ] {
            assert!(link_of(no).is_err(), "{no}");
        }
    }

    /// A loopback fetch writes the body that came, and says a refusal for what it is.
    #[test]
    fn a_loopback_fetch_writes_the_body() {
        use std::net::TcpListener;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let (b, asked) = (body.clone(), std::sync::Arc::new(Mutex::new(String::new())));
        let heard = asked.clone();
        let serving = std::thread::spawn(move || {
            for (n, conn) in server.incoming().take(2).enumerate() {
                let mut conn = conn.unwrap();
                // The whole request head, to its blank line: closing with some of it
                // unread makes Windows reset the connection instead of ending it.
                let mut req = Vec::new();
                let mut chunk = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    let got = conn.read(&mut chunk).unwrap();
                    if got == 0 {
                        break;
                    }
                    req.extend_from_slice(&chunk[..got]);
                }
                *heard.lock().unwrap() = String::from_utf8_lossy(&req).into_owned();
                if n == 0 {
                    conn.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/wav\r\n\r\n").unwrap();
                    conn.write_all(&b).unwrap();
                } else {
                    conn.write_all(b"HTTP/1.0 404 Not Found\r\n\r\n").unwrap();
                }
            }
        });
        let dir = std::env::temp_dir().join(format!("noobify-e2e-fetch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let to = dir.join("a.wav");
        assert_eq!(fetch_loopback(port, "/a.wav", &to), Ok(body.len() as u64));
        assert_eq!(std::fs::read(&to).unwrap(), body);
        assert!(asked.lock().unwrap().starts_with("GET /a.wav HTTP/1.0\r\n"));
        assert!(fetch_loopback(port, "/gone.wav", &dir.join("b.wav")).unwrap_err().contains("404"));
        serving.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
