//! Music videos. For a YouTube song that YouTube itself marks as an official music
//! video, the picture is fetched to a temporary file (deleted when the song is left),
//! decoded by ffmpeg and shown in step with the sound, which stays the song's own audio: both come from the same upload.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What YouTube says an upload is.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// An official music video.
    Video,
    /// The record itself: the label's audio under a still cover (an "art track").
    Record,
    /// Somebody's upload, or anything else.
    Other,
}

impl Kind {
    /// From YouTube's own name for it ("MUSIC_VIDEO_TYPE_OMV").
    pub fn named(said: &str) -> Self {
        match said {
            "MUSIC_VIDEO_TYPE_OMV" => Kind::Video,
            "MUSIC_VIDEO_TYPE_ATV" => Kind::Record,
            _ => Kind::Other,
        }
    }
}

/// What each upload is, as far as YouTube has said: it never changes, so it is kept
/// on disk and each upload is asked about once, ever.
static KINDS: Mutex<Option<HashMap<String, Kind>>> = Mutex::new(None);

fn kinds_file() -> std::path::PathBuf {
    crate::config::dir().join("kinds.json")
}

fn kinds<R>(f: impl FnOnce(&mut HashMap<String, Kind>) -> R) -> R {
    let mut all = KINDS.lock().unwrap();
    f(all.get_or_insert_with(|| std::fs::read(kinds_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

/// Remembers what YouTube said these uploads are. Search answers carry it for every
/// row, which saves asking about each one.
pub fn note_kinds(found: impl IntoIterator<Item = (String, Kind)>) {
    let json = kinds(|all| {
        let before = all.len();
        all.extend(found);
        (all.len() > before).then(|| serde_json::to_vec(all).ok()).flatten()
    });
    if let Some(json) = json {
        let _ = crate::config::save(kinds_file(), json);
    }
}

/// What this upload is, if YouTube has already said. Never asks.
pub fn known_kind(id: &str) -> Option<Kind> {
    kinds(|all| all.get(id).copied())
}

/// What this upload is, asking YouTube when it is not known yet. `None` when it could
/// not be asked.
pub fn kind(id: &str) -> Option<Kind> {
    if let Some(known) = known_kind(id) {
        return Some(known);
    }
    let body = serde_json::json!({ "videoId": id, "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250101.01.00", "hl": "en" } } });
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let v: serde_json::Value = agent.post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false").send_json(&body).ok()?.body_mut().read_json().ok()?;
    // (An answer without the video's details is a refusal, not a "no": YouTube now
    // and then answers every such question with "sign in to confirm you're not a bot".)
    let details = v["videoDetails"].as_object()?;
    let kind = details.get("musicVideoType").and_then(|said| said.as_str()).map_or(Kind::Other, Kind::named);
    note_kinds([(id.to_owned(), kind)]);
    Some(kind)
}

/// Whether YouTube lists this video as an official music video, as opposed to a
/// still cover ("art track") or someone's upload. `None` when it could not be asked.
pub fn is_music_video(id: &str) -> Option<bool> {
    kind(id).map(|kind| kind == Kind::Video)
}

/// One decoded picture: when it belongs in the song (ms) and its RGBA pixels.
type Frame = (u32, Vec<u8>);

struct Shared {
    /// Pictures decoded ahead of the sound, oldest first.
    frames: Mutex<VecDeque<Frame>>,
    /// Width and height of the pictures, once known.
    size: Mutex<Option<[usize; 2]>>,
    /// Where the decoder should (re)start from, when `restart` is set.
    from_ms: AtomicU32,
    restart: AtomicBool,
    /// Where the sound is, as last told by the screen.
    now_ms: AtomicU32,
    /// How far the decoder has got.
    decoded_ms: AtomicU32,
    stop: AtomicBool,
    failed: AtomicBool,
}

/// A music video being decoded. Dropping it stops everything.
pub struct Video {
    shared: Arc<Shared>,
}

impl Drop for Video {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Video {
    /// Starts fetching and decoding the video `id` from `pos_ms` into the song.
    pub fn open(id: &str, pos_ms: u32, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            frames: Mutex::new(VecDeque::new()),
            size: Mutex::new(None),
            from_ms: AtomicU32::new(pos_ms),
            restart: AtomicBool::new(false),
            now_ms: AtomicU32::new(pos_ms),
            decoded_ms: AtomicU32::new(pos_ms),
            stop: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        });
        let (job, id) = (shared.clone(), id.to_owned());
        std::thread::spawn(move || {
            if work(&job, &id, &wake).is_none() && !job.stop.load(Ordering::Relaxed) {
                job.failed.store(true, Ordering::Relaxed);
                crate::trace("video: could not be shown");
                wake();
            }
        });
        Self { shared }
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// The picture that belongs on screen now that the sound is at `pos_ms`, if a new
    /// one is due: its size and pixels. Also notices when the listener has jumped
    /// elsewhere in the song and sends the decoder after them.
    pub fn frame(&self, pos_ms: u32) -> Option<([usize; 2], Vec<u8>)> {
        let s = &self.shared;
        s.now_ms.store(pos_ms, Ordering::Relaxed);
        let size = (*s.size.lock().unwrap())?;
        let mut frames = s.frames.lock().unwrap();
        let ahead = frames.front().is_some_and(|(at, _)| *at > pos_ms + 1500);
        let behind = s.decoded_ms.load(Ordering::Relaxed) + 3000 < pos_ms;
        if (ahead || behind) && !s.restart.load(Ordering::Relaxed) {
            frames.clear();
            s.from_ms.store(pos_ms, Ordering::Relaxed);
            s.decoded_ms.store(pos_ms, Ordering::Relaxed);
            s.restart.store(true, Ordering::Relaxed);
            return None;
        }
        let mut due = None;
        while frames.front().is_some_and(|(at, _)| *at <= pos_ms) {
            due = frames.pop_front();
        }
        due.map(|(_, pixels)| (size, pixels))
    }
}

/// Where videos are kept while they are being watched.
fn folder() -> std::path::PathBuf {
    crate::config::dir().join("video")
}

/// Deletes the file when the video is done with, however that happens.
struct Temp(std::path::PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Fetches the video, then keeps a decoder running wherever the listener is.
fn work(s: &Shared, id: &str, wake: &dyn Fn()) -> Option<()> {
    use std::io::BufRead;
    let stopped = || s.stop.load(Ordering::Relaxed);
    // Anything left behind by an earlier run goes first; one video is kept at a time.
    let _ = std::fs::remove_dir_all(folder());
    std::fs::create_dir_all(folder()).ok()?;
    let file = Temp(folder().join(format!("{id}.video")));
    // At most 720p, and H.264 when there is one: every PC decodes it cheaply. The whole
    // picture track arrives in a few seconds (yt-dlp fetches it in fast pieces, where
    // reading YouTube's stream directly is held to playing speed and seeks slowly), and
    // from a file on disk every jump in the song is instant.
    let mut fetch = crate::youtube::tool("yt-dlp")
        .args(["--no-js-runtimes", "--no-warnings", "--no-playlist", "--no-part", "--force-overwrites", "--no-simulate"])
        .args(["-f", "bv*[height<=720][vcodec^=avc1]/bv*[height<=720]/b[height<=720]", "--print", "%(width)s %(height)s %(fps)s", "-o"])
        .arg(&file.0)
        .arg(format!("https://www.youtube.com/watch?v={id}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut first = String::new();
    std::io::BufReader::new(fetch.stdout.take()?).read_line(&mut first).ok()?;
    let mut facts = first.split_whitespace().map(|n| n.parse::<f32>().unwrap_or(0.0));
    let (w, h, fps) = (facts.next()?, facts.next()?, facts.next()?);
    if w < 16.0 || h < 16.0 {
        let _ = fetch.kill();
        return None;
    }
    // Shown at up to 540 lines (plenty beside the lyrics, and half the bytes to move
    // of 720), and at half speed for 50 and 60 frames-a-second videos.
    let out_h = (h.min(540.0) as usize) & !1;
    let out_w = ((w * out_h as f32 / h) as usize) & !1;
    let fps = if fps > 0.0 { fps } else { 25.0 };
    let fps = if fps > 40.0 { fps / 2.0 } else { fps };
    *s.size.lock().unwrap() = Some([out_w, out_h]);
    crate::trace(&format!("video: {w}x{h} shown at {out_w}x{out_h}, {fps} frames a second"));
    let fetched = loop {
        if stopped() {
            let _ = fetch.kill();
            let _ = fetch.wait();
            return Some(());
        }
        match fetch.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(_) => break false,
        }
    };
    if !fetched {
        return None;
    }
    crate::trace("video: fetched");
    // The song has moved on while the video was arriving: start where it is now.
    let now = s.now_ms.load(Ordering::Relaxed);
    s.from_ms.store(now, Ordering::Relaxed);
    s.decoded_ms.store(now, Ordering::Relaxed);
    let url = file.0.to_string_lossy().into_owned();

    let mut failures = 0;
    while !stopped() {
        s.restart.store(false, Ordering::Relaxed);
        let from = s.from_ms.load(Ordering::Relaxed);
        let mut child = crate::youtube::tool("ffmpeg")
            .args(["-loglevel", "error", "-ss", &format!("{:.3}", from as f64 / 1000.0), "-i", &url, "-an"])
            .args(["-vf", &format!("fps={fps},scale={out_w}:{out_h}"), "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut pipe = child.stdout.take()?;
        let mut count = 0u32;
        let ended = loop {
            let mut pixels = vec![0u8; out_w * out_h * 4];
            if pipe.read_exact(&mut pixels).is_err() {
                break true; // the video is over, or the stream broke
            }
            let at = from + (count as f32 * 1000.0 / fps) as u32;
            count += 1;
            // A few pictures ahead of the sound is enough; wait for room.
            loop {
                if stopped() || s.restart.load(Ordering::Relaxed) {
                    break;
                }
                let mut frames = s.frames.lock().unwrap();
                if frames.len() < 5 {
                    frames.push_back((at, std::mem::take(&mut pixels)));
                    s.decoded_ms.store(at, Ordering::Relaxed);
                    break;
                }
                drop(frames);
                std::thread::sleep(Duration::from_millis(4));
            }
            if count == 1 {
                wake();
            }
            if stopped() || s.restart.load(Ordering::Relaxed) {
                break false;
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        if ended {
            if count == 0 {
                // Nothing came at all. Once may be a hiccup; again and it will not work.
                failures += 1;
                if failures > 2 {
                    return None;
                }
            }
            // Wait for the listener to go back in the song (or for the song to change).
            s.decoded_ms.store(u32::MAX - 4000, Ordering::Relaxed);
            while !stopped() && !s.restart.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_names_what_an_upload_is() {
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_OMV"), Kind::Video);
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_ATV"), Kind::Record);
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_UGC"), Kind::Other);
    }
}
