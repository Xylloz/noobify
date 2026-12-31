//! The pictures, GIFs and videos a listener's own backdrop is made of: told by what they
//! start with and never by their name, looked at within bounds, and handed on with nothing
//! in them but the picture. A video's sound, words, chapters and notes are left out before
//! noobify keeps a byte of it, whether the listener picked it or it came in a theme's file.
//!
//! ffmpeg (which comes with noobify) reads the videos. It is told which kind of file each is
//! and that it may open nothing but files, so a playlist or an address inside one leads
//! nowhere; and it works in a folder of its own, away from noobify's.

use crate::{Locked, decode, procs};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Jpeg,
    Png,
    WebP,
    Gif,
    Mp4,
    Mov,
    WebM,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Jpeg, Kind::Png, Kind::WebP, Kind::Gif, Kind::Mp4, Kind::Mov, Kind::WebM];
    /// As a file dialog lists them.
    pub const ENDINGS: [&'static str; 8] = ["jpg", "jpeg", "png", "webp", "gif", "mp4", "webm", "mov"];

    pub fn ending(self) -> &'static str {
        ["jpg", "png", "webp", "gif", "mp4", "mov", "webm"][self as usize]
    }

    /// The kind the end of a name of noobify's own making says.
    pub fn named(name: &str) -> Option<Self> {
        let ending = name.rsplit_once('.')?.1;
        Self::ALL.into_iter().find(|k| k.ending() == ending)
    }

    pub fn video(self) -> bool {
        matches!(self, Kind::Mp4 | Kind::Mov | Kind::WebM)
    }

    /// What `bytes` are, by how they start.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        let at = |from: usize, what: &[u8]| bytes.get(from..from + what.len()) == Some(what);
        if at(0, b"\xff\xd8\xff") {
            return Some(Kind::Jpeg);
        }
        if at(0, b"\x89PNG\r\n\x1a\n") {
            return Some(Kind::Png);
        }
        if at(0, b"RIFF") && at(8, b"WEBP") {
            return Some(Kind::WebP);
        }
        if at(0, b"GIF87a") || at(0, b"GIF89a") {
            return Some(Kind::Gif);
        }
        if at(4, b"ftyp") {
            return Some(if at(8, b"qt  ") { Kind::Mov } else { Kind::Mp4 });
        }
        // (A Matroska file says which of the two it is within its first few words.)
        if at(0, b"\x1a\x45\xdf\xa3") && bytes[..bytes.len().min(64)].windows(4).any(|w| w == b"webm") {
            return Some(Kind::WebM);
        }
        None
    }

    /// How ffmpeg opens one: as this kind and no other, and nothing but the file.
    pub fn open(self) -> [&'static str; 4] {
        ["-protocol_whitelist", "file,pipe", "-f", match self {
            Kind::Gif => "gif",
            Kind::WebM => "matroska",
            _ => "mov",
        }]
    }
}

/// The largest video or GIF noobify takes.
pub const VIDEO_MOST: u64 = 128 << 20;
/// The longest a video may be, and the longest part of it that is looped, in seconds.
pub const LONGEST: f64 = 600.0;
pub const LOOP_LONGEST: f64 = 60.0;
/// The most a video measures on a side.
const SIDE_MOST: usize = 4096;

/// A picture, GIF or video looked at, and as it is to be kept.
#[derive(Clone, PartialEq)]
pub struct Taken {
    pub kind: Kind,
    /// It is a loop, not a still.
    pub moves: bool,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Taken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}, {} bytes{}", self.kind, self.bytes.len(), if self.moves { ", moving" } else { "" })
    }
}

/// The SHA-256 of `bytes`, in hex.
pub fn sha256(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A file's bytes, as many as noobify takes at most.
pub fn file(path: &Path) -> std::io::Result<Vec<u8>> {
    decode::at_most(std::fs::File::open(path)?, VIDEO_MOST)
}

/// The picture, GIF or video at `path`, whatever it is called.
pub fn take(path: &Path) -> Result<Taken, String> {
    let bytes = file(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::InvalidData => format!("That file is too large. Pick one of at most {} MB", VIDEO_MOST >> 20),
        _ => "That file couldn't be opened".to_owned(),
    })?;
    taken(bytes)
}

const NOT_ONE: &str = "That couldn't be read. Try a JPEG, PNG, WebP, GIF, MP4, WebM or MOV";
const TOO_SLOW: &str = "That took too long to read";
const NO_FFMPEG: &str = "noobify couldn't run ffmpeg, which it needs for videos. Install noobify again to get it back";

/// A GIF with nothing in it but its pictures, how long each is shown and that it goes round:
/// without the notes its maker's tools left, and whatever comes after its end. Where it is
/// cut short, or stops being laid out as a GIF is, it ends with the last picture that is
/// whole. None if there is none.
fn bare_gif(b: &[u8]) -> Option<Vec<u8>> {
    let table = |flags: u8| if flags & 0x80 != 0 { 3usize << ((flags & 7) + 1) } else { 0 };
    // (Where the run of blocks at `at` ends.)
    let blocks = |mut at: usize| loop {
        let n = *b.get(at)? as usize;
        at += 1 + n;
        if n == 0 {
            return Some(at);
        }
    };
    let mut at = 13 + table(*b.get(10)?);
    let mut out = b.get(..at)?.to_vec();
    let mut any = false;
    // What is at `at`: where it ends, whether it stays and whether it is a picture. None
    // where the GIF ends, by its own word or without one.
    let part = |at: usize| match *b.get(at)? {
        0x21 => {
            let (kind, end) = (*b.get(at + 1)?, blocks(at + 2)?);
            // (Both are always as long as this: a longer one has something else in it.)
            let loops = kind == 0xff && end - at == 19 && matches!(b.get(at + 2..at + 14), Some(b"\x0bNETSCAPE2.0" | b"\x0bANIMEXTS1.0"));
            Some((end, loops || kind == 0xf9 && end - at == 8, false))
        }
        0x2c => Some((blocks(at + 11 + table(*b.get(at + 9)?))?, true, true)),
        _ => None,
    };
    while let Some((end, stays, picture)) = part(at) {
        let Some(it) = b.get(at..end) else { break };
        if stays {
            out.extend_from_slice(it);
        }
        any |= picture;
        at = end;
    }
    out.push(0x3b);
    any.then_some(out)
}

/// `take`, from bytes. A picture is kept as it is, to the byte, and a GIF but for the notes
/// in it; a WebP that moves becomes a video (ffmpeg reads none); and a video is written again without anything
/// but its picture, which is not touched.
pub fn taken(bytes: Vec<u8>) -> Result<Taken, String> {
    let kind = Kind::of(&bytes).ok_or(NOT_ONE)?;
    let too_long = |moves: bool| {
        let most = if moves { VIDEO_MOST } else { decode::FILE_MOST };
        if bytes.len() as u64 > most { Err(format!("That file is too large. Pick one of at most {} MB", most >> 20)) } else { Ok(()) }
    };
    if kind.video() {
        too_long(true)?;
        return silent(&bytes, kind);
    }
    let moves = matches!(kind, Kind::Gif | Kind::WebP) && decode::moves(&bytes).map_err(decode::said_wallpaper)?;
    too_long(moves)?;
    if moves && kind == Kind::WebP {
        return filmed(&bytes);
    }
    if !moves {
        decode::wallpaper_of(&bytes).map_err(decode::said_wallpaper)?;
    }
    if kind != Kind::Gif {
        return Ok(Taken { kind, moves, bytes });
    }
    // (Cut short, a GIF is played as far as it goes, which may be a single picture.)
    let bytes = bare_gif(&bytes).ok_or(NOT_ONE)?;
    let moves = moves && decode::moves(&bytes).map_err(decode::said_wallpaper)?;
    Ok(Taken { kind, moves, bytes })
}

/// A folder of ffmpeg's own for one job, gone with all in it once the job is done.
pub struct Bench(PathBuf);

impl Bench {
    pub fn new() -> Result<Self, String> {
        let mut name = [0u8; 12];
        getrandom::getrandom(&mut name).map_err(|e| e.to_string())?;
        let at = std::env::temp_dir().join(format!("noobify-{}", name.iter().map(|b| format!("{b:02x}")).collect::<String>()));
        std::fs::create_dir(&at).map_err(|_| "There's no room to work in: is the disk full?".to_owned())?;
        Ok(Self(at))
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// `bytes` as a file here.
    pub fn put(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let at = self.at(name);
        crate::config::save(&at, bytes).map_err(|_| "There's no room to work in: is the disk full?".to_owned())?;
        Ok(at)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn ffmpeg() -> Command {
    let mut c = crate::youtube::tool("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-y"]);
    c
}

/// What a video says of itself as ffmpeg opens it: its length in seconds and its size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Said {
    pub length: f64,
    pub wide: usize,
    pub high: usize,
    pub sound: bool,
}

/// What ffmpeg says of the file at `at`, opened with `open` (see `Kind::open`).
pub fn said_of(at: &Path, open: &[&str]) -> Option<Said> {
    // (Within a limit: a file ffmpeg can't get through, on a drive that stopped answering,
    // would hold whoever asked for good.)
    let out = procs::output_within(ffmpeg().args(open).arg("-i").arg(at), Duration::from_secs(20)).ok()?;
    said_in(&String::from_utf8_lossy(&out.stderr))
}

/// Only from the lines that are ffmpeg's own, by how they begin: the file's words are among
/// the others, further in, and may say anything. (A line made up in the name of a word can
/// still look like one of its own: so what `silent` keeps, without words, is asked again.)
fn said_in(text: &str) -> Option<Said> {
    let length = text.lines().find_map(|l| l.strip_prefix("  Duration: "))?.split(',').next()?.split(':').map(|p| p.trim().parse::<f64>().ok()).try_fold(0.0, |t, p| p.map(|p| t * 60.0 + p))?;
    // "Stream #0:0...: Video: h264 ..., 1920x1080 [SAR ...": the first WxH of digits.
    let line = text.lines().find(|l| l.starts_with("  Stream #") && l.contains(": Video:"))?;
    let (wide, high) = line.split([' ', ',']).find_map(|w| {
        let (a, b) = w.split_once('x')?;
        let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
        (a > 0 && b > 0).then_some((a, b))
    })?;
    // (A phone's video lies on its side and says so; ffmpeg turns it as it reads it.)
    let on_its_side = text.lines().filter_map(|l| l.trim_start().strip_prefix("displaymatrix: rotation of ")?.split(' ').next()?.parse::<f64>().ok()).any(|by| (by.abs() - 90.0).abs() < 45.0);
    let (wide, high) = if on_its_side { (high, wide) } else { (wide, high) };
    (length > 0.0 && length.is_finite()).then_some(Said { length, wide, high, sound: text.lines().any(|l| l.contains("Stream #") && l.contains("Audio:")) })
}

/// Runs `job`, which is to write `out`, and gives what it wrote.
fn made(job: &mut Command, out: &Path, limit: Duration) -> Result<Vec<u8>, String> {
    let ran = procs::output_within(job.arg(out), limit).map_err(|e| if e.kind() == std::io::ErrorKind::TimedOut { TOO_SLOW.to_owned() } else { NO_FFMPEG.to_owned() })?;
    if !ran.status.success() {
        crate::trace(&format!("media: ffmpeg: {}", String::from_utf8_lossy(&ran.stderr).lines().last().unwrap_or_default()));
        return Err(NOT_ONE.to_owned());
    }
    file(out).ok().filter(|b| !b.is_empty()).ok_or_else(|| NOT_ONE.to_owned())
}

/// Whether a video is one noobify takes: how long it is, and how large.
fn within(said: Said) -> Result<Said, String> {
    if said.length > LONGEST {
        return Err(format!("That video is too long. Pick one of at most {} minutes", (LONGEST / 60.0) as u32));
    }
    if said.wide.max(said.high) > SIDE_MOST {
        return Err(format!("That video is too large. Pick one of at most {SIDE_MOST} by {SIDE_MOST}"));
    }
    Ok(said)
}

/// A video with nothing in it but its first picture stream, as it was.
fn silent(bytes: &[u8], kind: Kind) -> Result<Taken, String> {
    if !crate::youtube::has_tool("ffmpeg") {
        return Err(NO_FFMPEG.to_owned());
    }
    let bench = Bench::new()?;
    let from = bench.put(&format!("in.{}", kind.ending()), bytes)?;
    within(said_of(&from, &kind.open()).ok_or(NOT_ONE)?)?;
    let to = bench.at(&format!("out.{}", kind.ending()));
    let mut job = ffmpeg();
    job.args(kind.open()).arg("-i").arg(&from).args(["-map", "0:v:0", "-c", "copy", "-an", "-sn", "-dn", "-map_metadata", "-1", "-map_metadata:s", "-1", "-map_chapters", "-1", "-fflags", "+bitexact"]);
    // (From nothing on: a sound that began before the picture leaves no gap behind it.)
    job.args(["-avoid_negative_ts", "make_zero"]);
    if kind != Kind::WebM {
        job.args(["-movflags", "+faststart"]);
    }
    let bytes = made(&mut job, &to, Duration::from_secs(60))?;
    // (What is kept is looked at again, now that nothing in it but the video can speak: it is
    // within bounds, it plays, and it is silent.)
    let kept = within(said_of(&to, &kind.open()).filter(|s| !s.sound).ok_or(NOT_ONE)?)?;
    first_picture(&to, kind, kept)?;
    Ok(Taken { kind, moves: true, bytes })
}

/// Decodes the first picture of a video, to be sure there is one.
fn first_picture(at: &Path, kind: Kind, said: Said) -> Result<(), String> {
    let mut job = ffmpeg();
    job.args(["-loglevel", "error"]).args(kind.open()).arg("-i").arg(at).args(["-frames:v", "1", "-vf", "scale=32:18", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"]);
    let out = procs::output_within(&mut job, Duration::from_secs(20)).map_err(|_| NOT_ONE.to_owned())?;
    if out.stdout.len() == 32 * 18 * 3 && said.wide > 0 { Ok(()) } else { Err(NOT_ONE.to_owned()) }
}

/// The most pictures of a WebP that are filmed, thirty a second.
const FRAMES_MOST: u64 = (LOOP_LONGEST * 30.0) as u64;
/// How long filming one may take.
const FILMING: Duration = Duration::from_secs(60);

/// A WebP that moves, as a video: its pictures handed to ffmpeg thirty times a second, for
/// as long as a loop is and no longer.
fn filmed(bytes: &[u8]) -> Result<Taken, String> {
    filmed_within(bytes, FILMING)
}

/// `filmed`, in at most `limit`. (ffmpeg is ended from another thread: this one may be
/// waiting for it to take a picture.)
fn filmed_within(bytes: &[u8], limit: Duration) -> Result<Taken, String> {
    if !crate::youtube::has_tool("ffmpeg") {
        return Err(NO_FFMPEG.to_owned());
    }
    let begun = Instant::now();
    let bench = Bench::new()?;
    let to = bench.at("out.mp4");
    let mut running: Option<Filming> = None;
    let (mut clock, mut written) = (0u64, 0u64);
    let mut broke = false;
    let read = decode::animation(bytes, |picture, ms| {
        let size = picture.dimensions();
        if running.is_none() {
            let mut job = ffmpeg();
            job.args(["-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{}", size.0, size.1), "-r", "30", "-i", "pipe:0"]).args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2"]).args(H264).args(["-crf", "12"]).arg(&to);
            running = Filming::by(job, size, limit.saturating_sub(begun.elapsed()));
        }
        let Some(film) = running.as_mut() else { return false };
        if film.size != size {
            broke = true;
            return false;
        }
        // (Over black, where it is see-through: a backdrop has nothing behind it.)
        let solid: Vec<u8> = picture.pixels().flat_map(|p| [0, 1, 2].map(|i| (p.0[i] as u16 * p.0[3] as u16 / 255) as u8)).collect();
        clock += ms as u64;
        // (One picture may say it is shown for hours.)
        while written < FRAMES_MOST && written * 1000 < clock * 30 && !broke {
            broke = film.pictures.as_mut().is_none_or(|i| i.write_all(&solid).is_err());
            written += 1;
        }
        !broke && written < FRAMES_MOST
    });
    let Some(mut film) = running else { return Err(NO_FFMPEG.to_owned()) };
    let ok = !broke && read.is_ok() && film.ended();
    drop(film);
    if !ok && begun.elapsed() >= limit {
        return Err(TOO_SLOW.to_owned());
    }
    let bytes = file(&to).ok().filter(|b| ok && !b.is_empty()).ok_or(NOT_ONE)?;
    Ok(Taken { kind: Kind::Mp4, moves: true, bytes })
}

/// ffmpeg making a film of pictures `size` big, ended once its time is up or it is let go of.
struct Filming {
    child: Arc<Mutex<Child>>,
    pictures: Option<ChildStdin>,
    size: (u32, u32),
    /// Let go of, whoever watches the time stops.
    _watched: mpsc::Sender<()>,
}

impl Filming {
    fn by(mut job: Command, size: (u32, u32), limit: Duration) -> Option<Self> {
        let mut child = job.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        let pictures = child.stdin.take();
        let child = Arc::new(Mutex::new(child));
        let (watched, over) = mpsc::channel::<()>();
        // (Made first: ended with it, should there be no thread to be had.)
        let film = Self { child: child.clone(), pictures, size, _watched: watched };
        let watch = move || {
            if over.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                procs::kill(&mut child.locked());
            }
        };
        std::thread::Builder::new().name("filming".into()).spawn(watch).ok()?;
        Some(film)
    }

    /// There are no more pictures: whether it made its film of them.
    fn ended(&mut self) -> bool {
        self.pictures = None;
        loop {
            // (Not held while it is waited for: whoever watches the time may need it.)
            let now = self.child.locked().try_wait();
            match now {
                Ok(None) => std::thread::sleep(Duration::from_millis(15)),
                Ok(Some(how)) => return how.success(),
                Err(_) => return false,
            }
        }
    }
}

impl Drop for Filming {
    fn drop(&mut self) {
        let mut child = self.child.locked();
        procs::kill(&mut child);
        let _ = child.wait();
    }
}

const H264: [&str; 10] = ["-an", "-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-bitexact"];

/// The most a theme's file carries for a backdrop, and how large its pictures are.
pub const SENT_MOST: u64 = 15 << 20;
const SENT: (u32, u32) = (1920, 1080);

/// The copy at `path`, as a theme's file carries it: at most `SENT_MOST`, at most 1080p and
/// thirty pictures a second, and only the part of a video that is looped. A GIF that is all
/// that already goes as it is.
pub fn sent(path: &Path, plays: Option<crate::own_wallpaper::Loop>) -> Result<Taken, String> {
    let bytes = file(path).map_err(|_| "The backdrop's file couldn't be read".to_owned())?;
    let Some(plays) = plays else { return still_sent(&bytes) };
    let said = said_of(path, &plays.kind.open()).ok_or("The backdrop's video couldn't be read")?;
    if plays.kind == Kind::Gif && bytes.len() as u64 <= SENT_MOST && said.wide <= SENT.0 as usize && said.high <= SENT.1 as usize {
        return Ok(Taken { kind: Kind::Gif, moves: true, bytes });
    }
    let start = (plays.start as f64).min((said.length - 1.0).max(0.0));
    let length = (said.length - start).min(LOOP_LONGEST);
    let bench = Bench::new()?;
    // (At its best first; then as few bits a second as fit.)
    let fits = SENT_MOST as f64 * 8.0 / length;
    for (quality, share) in [("19", 0.92), ("24", 0.72), ("30", 0.45)] {
        let most = format!("{}", (fits * share) as u64);
        let mut job = ffmpeg();
        job.args(["-loglevel", "error"]).args(plays.kind.open());
        if start > 0.0 {
            job.args(["-ss", &format!("{start:.3}")]);
        }
        job.args(["-t", &format!("{length:.3}"), "-i"]).arg(path).args(["-map", "0:v:0", "-map_metadata", "-1", "-map_chapters", "-1"]);
        job.args(["-vf", &format!("scale='min({},iw)':'min({},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2,fps='min(30,source_fps)'", SENT.0, SENT.1)]);
        job.args(H264).args(["-crf", quality, "-maxrate", &most, "-bufsize", &most]);
        let bytes = made(&mut job, &bench.at("sent.mp4"), Duration::from_secs(300))?;
        if bytes.len() as u64 <= SENT_MOST {
            return Ok(Taken { kind: Kind::Mp4, moves: true, bytes });
        }
    }
    Err(format!("The backdrop doesn't fit in {} MB", SENT_MOST >> 20))
}

/// A still as it is sent: a WebP without loss, as large as fits.
fn still_sent(bytes: &[u8]) -> Result<Taken, String> {
    let (img, _) = decode::wallpaper_of(bytes).map_err(decode::said_wallpaper)?;
    let img = img.into_rgb8();
    for most in [3840, 2560, 1920, 1600, 1280, 960] {
        let small = (img.width().max(img.height()) > most).then(|| image::DynamicImage::ImageRgb8(img.clone()).resize(most, most, image::imageops::FilterType::Lanczos3).into_rgb8());
        let out = webp(small.as_ref().unwrap_or(&img))?;
        if out.len() as u64 <= SENT_MOST {
            return Ok(Taken { kind: Kind::WebP, moves: false, bytes: out });
        }
    }
    Err(format!("The backdrop doesn't fit in {} MB", SENT_MOST >> 20))
}

/// `img` as a WebP, without loss.
pub fn webp(img: &image::RgbImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out).encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
#[path = "media_tests.rs"]
pub(crate) mod tests;
