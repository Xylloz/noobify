//! Wallpaper Engine, for the Desktop theme: which wallpaper it is showing on noobify's
//! monitor (most people's desktop is one of its wallpapers, not a Windows picture), and,
//! for a video wallpaper, that video looping behind the window.
//!
//! Wallpaper Engine doesn't say where its video is up to, so the loop keeps a clock of
//! its own: a position worked out from the time, counted from when Wallpaper Engine
//! started showing the wallpaper. Opening noobify, a new song or coming back from the
//! tray all land where the video would be by now, as if it had played all along, and
//! often right where the desktop is. Where a loop starts again, its last half second
//! fades into its first, so it never jumps.

use crate::Locked;
use eframe::egui;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// What Wallpaper Engine shows on noobify's monitor.
#[derive(Clone, PartialEq, Debug)]
pub struct Engine {
    /// The wallpaper's preview picture: Desktop's still backdrop, and its colours.
    pub still: PathBuf,
    /// The video, for a video wallpaper. (Scenes and web pages only play inside
    /// Wallpaper Engine, so they stay still.)
    pub video: Option<PathBuf>,
    /// When it began, as near as can be told: when Wallpaper Engine started, or when its
    /// settings were last saved (as choosing a wallpaper does), whichever is later.
    pub since: SystemTime,
}

/// The wallpaper Wallpaper Engine is showing on noobify's monitor, while it runs.
pub fn engine() -> Option<Engine> {
    // For tests: another config.json, as if Wallpaper Engine were running since 1970.
    let (started, config) = match crate::args::var_os("NOOBIFY_WALLPAPER_ENGINE") {
        Some(c) => (SystemTime::UNIX_EPOCH, PathBuf::from(c)),
        None => (running()?, install_dir()?.join("config.json")),
    };
    let saved = crate::theme::modified(&config);
    let monitor = monitor();
    // Read again only when something changed: this is asked every few seconds.
    static LAST: Mutex<Option<((Option<SystemTime>, usize, SystemTime), Option<Engine>)>> = Mutex::new(None);
    let key = (saved, monitor, started);
    let mut last = LAST.lock().unwrap();
    if let Some((k, found)) = &*last
        && *k == key
    {
        return found.clone();
    }
    let found = read(&config, monitor).map(|(still, video)| Engine { still, video, since: saved.map_or(started, |s| s.max(started)) });
    *last = Some((key, found.clone()));
    found
}

/// The selected wallpaper for monitor `monitor` in Wallpaper Engine's `config.json`:
/// its preview picture and, for a video, the video.
fn read(config: &Path, monitor: usize) -> Option<(PathBuf, Option<PathBuf>)> {
    let text = std::fs::read_to_string(config).ok()?;
    let all: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    // Settings are kept per Windows user (other keys, like "?installdirectory", aren't
    // users): this user's, else the first that has any.
    let picked = |v: &serde_json::Value| v.pointer("/general/wallpaperconfig/selectedwallpapers").and_then(|s| s.as_object()).cloned();
    let user = std::env::var("USERNAME").ok();
    let chosen = user.and_then(|u| all.get(&u).and_then(picked)).or_else(|| all.as_object()?.values().find_map(picked))?;
    // One per monitor, "Monitor0" for the first Windows lists. With a single screen,
    // whatever is there is on it.
    let entry = chosen.get(&format!("Monitor{monitor}")).or_else(|| (monitors().len() <= 1).then(|| chosen.values().next()).flatten())?;
    let file = PathBuf::from(entry.get("file")?.as_str()?);
    let dir = file.parent()?;
    let project: serde_json::Value = std::fs::read_to_string(dir.join("project.json")).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())?;
    let still = dir.join(project.get("preview")?.as_str()?);
    let video = project
        .get("type")
        .and_then(|t| t.as_str())
        .is_some_and(|t| t.eq_ignore_ascii_case("video"))
        .then(|| project.get("file").and_then(|f| f.as_str()).map_or(file.clone(), |f| dir.join(f)))
        .filter(|v| v.is_file());
    still.is_file().then_some((still, video))
}

/// Where Wallpaper Engine is installed: in one of Steam's libraries, which can be on
/// any drive.
fn install_dir() -> Option<PathBuf> {
    static DIR: Mutex<Option<(Instant, Option<PathBuf>)>> = Mutex::new(None);
    let mut dir = DIR.lock().unwrap();
    if let Some((at, found)) = &*dir
        && at.elapsed() < Duration::from_secs(60)
    {
        return found.clone();
    }
    let steam = steam_path();
    let mut libraries: Vec<PathBuf> = steam.iter().cloned().collect();
    if let Some(steam) = &steam
        && let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf"))
    {
        libraries.extend(library_paths(&vdf));
    }
    let found = libraries.into_iter().map(|l| l.join("steamapps/common/wallpaper_engine")).find(|d| d.join("config.json").is_file());
    *dir = Some((Instant::now(), found.clone()));
    found
}

/// The libraries listed in Steam's `libraryfolders.vdf`, from lines like
/// `"path"		"D:\\SteamLibrary"`.
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut quoted = line.split('"').skip(1).step_by(2);
            (quoted.next()? == "path").then(|| PathBuf::from(quoted.next().unwrap_or_default().replace("\\\\", "\\")))
        })
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

#[cfg(windows)]
fn steam_path() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"Software\Valve\Steam"), wide("SteamPath"));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: the buffer is `size` bytes long.
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) } == 0;
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

#[cfg(not(windows))]
fn steam_path() -> Option<PathBuf> {
    None
}

/// When Wallpaper Engine's wallpaper process started, if it is running. When it isn't,
/// the desktop shows the Windows wallpaper again, so Desktop follows that.
#[cfg(windows)]
fn running() -> Option<SystemTime> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    // The one found last time is looked at first, so the full search is rare.
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let look = |pid: u32| -> Option<SystemTime> {
        // SAFETY: the handle is closed below; the buffers are as long as said.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            let named = QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut len) != 0;
            let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut made, mut gone, mut k, mut u) = (zero, zero, zero, zero);
            let timed = GetProcessTimes(h, &mut made, &mut gone, &mut k, &mut u) != 0;
            CloseHandle(h);
            let exe = String::from_utf16_lossy(&name[..len as usize]).to_ascii_lowercase();
            // A process that has ended but is still held open has an exit time.
            let alive = gone.dwHighDateTime == 0 && gone.dwLowDateTime == 0;
            (named && timed && alive && (exe.ends_with("\\wallpaper64.exe") || exe.ends_with("\\wallpaper32.exe"))).then(|| {
                let ticks = ((made.dwHighDateTime as u64) << 32) | made.dwLowDateTime as u64;
                // FILETIME counts 100 ns steps from 1601.
                SystemTime::UNIX_EPOCH + Duration::from_nanos(ticks.saturating_sub(116_444_736_000_000_000) * 100)
            })
        }
    };
    let last = SEEN.load(Ordering::Relaxed) as u32;
    if last != 0
        && let Some(t) = look(last)
    {
        return Some(t);
    }
    let mut pids = vec![0u32; 4096];
    let mut bytes = 0u32;
    // SAFETY: the buffer is as long as said, in bytes.
    if unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut bytes) } == 0 {
        return None;
    }
    pids.truncate(bytes as usize / 4);
    let (pid, at) = pids.into_iter().filter(|p| *p != 0).find_map(|p| look(p).map(|t| (p, t)))?;
    SEEN.store(pid as u64, Ordering::Relaxed);
    Some(at)
}

#[cfg(not(windows))]
fn running() -> Option<SystemTime> {
    None
}

/// The middle of noobify's window, in screen pixels, packed in one number.
static WINDOW_AT: AtomicU64 = AtomicU64::new(0);

/// Notes where noobify's window is, so the wallpaper is the one on its monitor.
pub fn note_window(x: f32, y: f32) {
    WINDOW_AT.store(((x as i32 as u32 as u64) << 32) | y as i32 as u32 as u64, Ordering::Relaxed);
}

/// Which monitor, in the order Windows lists them, noobify's window is on.
fn monitor() -> usize {
    let at = WINDOW_AT.load(Ordering::Relaxed);
    let (x, y) = ((at >> 32) as u32 as i32, at as u32 as i32);
    monitors().iter().position(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]).unwrap_or(0)
}

/// Every monitor's area, as left, top, right, bottom.
#[cfg(windows)]
fn monitors() -> Vec<[i32; 4]> {
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, list: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: Windows passes the monitor's area; `list` is the Vec below.
        unsafe {
            let r = &*r;
            (*(list as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]);
        }
        1
    }
    let mut list: Vec<[i32; 4]> = Vec::new();
    // SAFETY: `list` outlives the call, which is where `each` uses it.
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut list as *mut _ as LPARAM) };
    list
}

#[cfg(not(windows))]
fn monitors() -> Vec<[i32; 4]> {
    Vec::new()
}

/// Running on battery: the video rests, and the still picture shows.
#[cfg(windows)]
fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: an all-zero SYSTEM_POWER_STATUS is valid; Windows fills it in.
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    (unsafe { GetSystemPowerStatus(&mut s) }) != 0 && s.ACLineStatus == 0
}

#[cfg(not(windows))]
fn on_battery() -> bool {
    false
}

// The moving wallpaper.

/// The setting: video wallpapers play behind noobify (off, the preview stays still).
pub static MOVING: AtomicBool = AtomicBool::new(false);
/// The setting: the wallpaper brightens a little with the bass.
pub static BEAT: AtomicBool = AtomicBool::new(false);
/// The window wants it now: Desktop on, the window in view, not the mini player.
static WANTED: AtomicBool = AtomicBool::new(false);
/// The video to play and when its clock began, set with each new theme.
static SOURCE: Mutex<Option<(PathBuf, SystemTime)>> = Mutex::new(None);
/// The newest picture, and a count that goes up with each.
static FRAME: Mutex<Option<(u64, egui::ColorImage)>> = Mutex::new(None);

/// Width of the pictures: the backdrop is blurred, so a small copy stretched over the
/// screen looks the same as a sharp one, and costs little to make.
const WIDE: usize = 320;
const FPS: f64 = 30.0;
/// How much of the end fades into the start where the loop begins again.
const SEAM: f64 = 0.5;

/// Sets the video for the Desktop theme now (None: there isn't one).
pub fn set_source(source: Option<(PathBuf, SystemTime)>) {
    *SOURCE.locked() = source;
}

/// Called every frame: whether the moving wallpaper could be seen now. Starts it the
/// first time.
pub fn want(ctx: &egui::Context, now: bool) {
    WANTED.store(now, Ordering::Relaxed);
    if now && MOVING.load(Ordering::Relaxed) && SOURCE.locked().is_some() {
        static STARTED: OnceLock<()> = OnceLock::new();
        STARTED.get_or_init(|| {
            let ctx = ctx.clone();
            std::thread::Builder::new().name("wallpaper".into()).spawn(move || run(&ctx)).ok();
        });
    }
}

/// The newest picture of the moving wallpaper, if newer than `seen`.
pub fn frame(seen: u64) -> Option<(u64, egui::ColorImage)> {
    FRAME.locked().as_ref().filter(|(n, _)| *n != seen).map(|(n, img)| (*n, img.clone()))
}

/// Whether the moving wallpaper is playing.
pub fn playing() -> bool {
    FRAME.locked().is_some()
}

/// What to play, while it should play.
fn wanted() -> Option<(PathBuf, SystemTime)> {
    static BATTERY: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let battery = {
        let mut b = BATTERY.lock().unwrap();
        match *b {
            Some((at, on)) if at.elapsed() < Duration::from_secs(10) => on,
            _ => {
                let on = on_battery();
                *b = Some((Instant::now(), on));
                on
            }
        }
    };
    (WANTED.load(Ordering::Relaxed) && MOVING.load(Ordering::Relaxed) && !battery).then(|| SOURCE.locked().clone()).flatten()
}

/// A video's length in seconds and picture size, from what ffmpeg says on opening it.
fn probe(video: &Path) -> Option<(f64, usize, usize)> {
    // (Within a limit: a file ffmpeg can't get through, on a drive that stopped
    // answering, would hold the wallpaper's thread for good.)
    let out = crate::procs::output_within(crate::youtube::tool("ffmpeg").args(["-hide_banner", "-i"]).arg(video), Duration::from_secs(20)).ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let length = text.split("Duration: ").nth(1)?.split(',').next()?.split(':').map(|p| p.trim().parse::<f64>().ok()).try_fold(0.0, |t, p| p.map(|p| t * 60.0 + p))?;
    // "Stream #0:0...: Video: h264 ..., 1920x1080 [SAR ...": the first WxH of digits.
    let line = text.lines().find(|l| l.contains("Video:"))?;
    let size = line.split([' ', ',']).find_map(|w| {
        let (a, b) = w.split_once('x')?;
        let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
        (a > 0 && b > 0).then_some((a, b))
    })?;
    (length > 0.0 && size.0 > 0).then_some((length, size.0, size.1))
}

/// Starts ffmpeg on `video` from `from` seconds: small, blurred pictures, `FPS` a
/// second, one after another on its output.
fn decode(video: &Path, from: f64, high: usize) -> Option<Child> {
    crate::youtube::tool("ffmpeg")
        .args(["-loglevel", "error", "-hwaccel", "auto", "-ss", &format!("{from:.3}"), "-i"])
        .arg(video)
        .args(["-an", "-vf", &format!("fps={FPS},scale={WIDE}:{high}:flags=area,gblur=sigma=3.3"), "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// Several pictures from across a video, one above the other, for the theme's colours:
/// from the whole loop, so they stay put while it plays.
pub fn sampled(video: &Path) -> Option<image::RgbImage> {
    // Asked again with every change of theme: kept for the last video.
    static LAST: Mutex<Option<(PathBuf, image::RgbImage)>> = Mutex::new(None);
    if let Some((v, img)) = &*LAST.lock().unwrap()
        && v == video
    {
        return Some(img.clone());
    }
    let img = sample(video)?;
    *LAST.lock().unwrap() = Some((video.to_owned(), img.clone()));
    Some(img)
}

fn sample(video: &Path) -> Option<image::RgbImage> {
    const N: usize = 6;
    let (length, w, h) = probe(video)?;
    let (pw, ph) = (160usize, (160 * h / w).max(2) & !1);
    let mut out = image::RgbImage::new(pw as u32, (ph * N) as u32);
    for i in 0..N {
        let at = length * (i as f64 + 0.5) / N as f64;
        // (Within a limit, as `probe` is: a drive that stopped answering would hold
        // whoever asked for the theme's colours for good.)
        let mut cmd = crate::youtube::tool("ffmpeg");
        cmd.args(["-loglevel", "error", "-ss", &format!("{at:.3}"), "-i"])
            .arg(video)
            .args(["-an", "-frames:v", "1", "-vf", &format!("scale={pw}:{ph}"), "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"]);
        let mut pixels = crate::procs::output_within(&mut cmd, Duration::from_secs(20)).ok()?.stdout;
        if pixels.len() < pw * ph * 3 {
            return None;
        }
        pixels.truncate(pw * ph * 3);
        let part = image::RgbImage::from_raw(pw as u32, ph as u32, pixels)?;
        image::imageops::replace(&mut out, &part, 0, (ph * i) as i64);
    }
    Some(out)
}

/// The wallpaper thread: plays the video while it is wanted, rests while it isn't.
fn run(ctx: &egui::Context) {
    let mut failed: Option<PathBuf> = None;
    loop {
        match wanted() {
            Some((video, since)) if failed.as_ref() != Some(&video) => {
                if !play(ctx, &video, since) {
                    crate::trace(&format!("wallpaper: cannot play {}", video.display()));
                    failed = Some(video);
                }
            }
            _ => {
                if FRAME.locked().take().is_some() {
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

/// Plays `video` on its loop for as long as it is wanted. False if it can't be played.
fn play(ctx: &egui::Context, video: &Path, since: SystemTime) -> bool {
    let Some((length, w, h)) = probe(video) else { return false };
    let high = ((WIDE * h / w).max(2)) & !1;
    let size = WIDE * high * 3;
    // The loop's first half second, to fade the end into. Played as part of the end,
    // so the loop proper starts just after it and is that much shorter.
    let mut head = Vec::new();
    if length > SEAM * 4.0
        && let Some(mut child) = decode(video, 0.0, high)
        && let Some(mut out) = child.stdout.take()
    {
        for _ in 0..(SEAM * FPS) as usize {
            let mut px = vec![0u8; size];
            if out.read_exact(&mut px).is_err() {
                break;
            }
            head.push(px);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    let seam = head.len() as f64 / FPS;
    let lap = length - seam;
    // Where the clock is now, in the video's own time.
    let now_at = || seam + SystemTime::now().duration_since(since).unwrap_or_default().as_secs_f64().rem_euclid(lap);
    let at = now_at();
    crate::trace(&format!("wallpaper: playing {} from {at:.1} s of {length:.1}", video.display()));
    let still_wanted = || wanted().is_some_and(|(v, s)| v == video && s == since);
    laps(ctx, Laps { length, seam, at, size, high, head: &head }, |from| decode(video, from, high), still_wanted)
}

/// Where a lap's pictures come from: ffmpeg's output, or the tests' own.
trait Lap {
    /// The next picture into `px`; false at the end of the lap (or a failure).
    fn frame(&mut self, px: &mut [u8]) -> bool;
    /// Stops it.
    fn end(&mut self);
}

impl Lap for Child {
    fn frame(&mut self, px: &mut [u8]) -> bool {
        self.stdout.as_mut().is_some_and(|o| o.read_exact(px).is_ok())
    }
    fn end(&mut self) {
        let _ = self.kill();
        let _ = self.wait();
    }
}

/// What `laps` plays: the video's length, where its seam is, where to start, and the
/// size of its pictures.
struct Laps<'a> {
    length: f64,
    seam: f64,
    at: f64,
    size: usize,
    high: usize,
    head: &'a [Vec<u8>],
}

/// Plays lap after lap from `start` (a lap from a given second) while `still_wanted`.
/// True once a picture was shown; false if one never was. A lap that gives no picture
/// at all ends it as well: the video no longer plays (taken away, or broken from
/// there on), and starting it again would only start ffmpeg again and again.
fn laps<L: Lap>(ctx: &egui::Context, l: Laps, mut start: impl FnMut(f64) -> Option<L>, still_wanted: impl Fn() -> bool) -> bool {
    let Laps { length, seam, mut at, size, high, head } = l;
    let mut serial = FRAME.locked().as_ref().map_or(0, |(n, _)| *n);
    let mut due = Instant::now();
    let mut child = start(at);
    let mut next: Option<L> = None;
    let mut shown = false;
    let mut this_lap = 0usize;
    let stop = |child: &mut Option<L>, next: &mut Option<L>| {
        for c in child.iter_mut().chain(next.iter_mut()) {
            c.end();
        }
    };
    loop {
        let Some(c) = child.as_mut() else { return shown };
        let mut px = vec![0u8; size];
        if !c.frame(&mut px) {
            // The end of the video: on with the next lap, started already if there was time.
            c.end();
            if this_lap == 0 {
                stop(&mut child, &mut next);
                if shown {
                    crate::trace("wallpaper: a lap gave no picture, so the video stops");
                }
                return false;
            }
            if !still_wanted() {
                stop(&mut child, &mut next);
                return true;
            }
            child = next.take().or_else(|| start(seam));
            at = seam;
            this_lap = 0;
            continue;
        }
        this_lap += 1;
        // The last half second fades into the first.
        let into_seam = at - (length - seam);
        if into_seam >= 0.0 && !head.is_empty() {
            let i = ((into_seam * FPS) as usize).min(head.len() - 1);
            let k = (i as f32 + 0.5) / head.len() as f32;
            for (p, q) in px.iter_mut().zip(&head[i]) {
                *p = (*p as f32 + (*q as f32 - *p as f32) * k) as u8;
            }
        }
        // The next lap starts decoding a second early, so the loop has no pause.
        if next.is_none() && at > length - seam - 1.0 {
            next = start(seam);
        }
        // Dimmed towards the theme's background, as the still one is.
        let [br, bg, bb, _] = crate::theme::pal().bg.to_array();
        for c in px.chunks_exact_mut(3) {
            for (v, base) in c.iter_mut().zip([br, bg, bb]) {
                *v = (*v as f32 * 0.74 + base as f32 * 0.26) as u8;
            }
        }
        // Shown when its time comes.
        let wait = due.saturating_duration_since(Instant::now());
        std::thread::sleep(wait);
        serial += 1;
        *FRAME.locked() = Some((serial, egui::ColorImage::from_rgb([WIDE, high], &px)));
        shown = true;
        ctx.request_repaint();
        at += 1.0 / FPS;
        due += Duration::from_secs_f64(1.0 / FPS);
        // Fell behind (the computer was busy): catch up rather than rush.
        if Instant::now() > due + Duration::from_millis(500) {
            due = Instant::now();
        }
        // No longer wanted, or another wallpaper: stop, and leave the clock to say
        // where to pick up next time.
        if !still_wanted() {
            stop(&mut child, &mut next);
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A lap of `frames` pictures, standing in for ffmpeg.
    struct Fake(usize);

    impl Lap for Fake {
        fn frame(&mut self, _: &mut [u8]) -> bool {
            self.0.checked_sub(1).map(|n| self.0 = n).is_some()
        }
        fn end(&mut self) {}
    }

    fn plays(frames_per_lap: &[usize], wanted_for: usize) -> (bool, usize) {
        let started = Cell::new(0);
        let checked = Cell::new(0);
        let l = Laps { length: 100.0, seam: 0.0, at: 0.0, size: WIDE * 2 * 3, high: 2, head: &[] };
        let shown = laps(
            &egui::Context::default(),
            l,
            |_| {
                let n = started.get();
                started.set(n + 1);
                assert!(n < 20, "ffmpeg started again and again");
                Some(Fake(frames_per_lap.get(n).copied().unwrap_or(0)))
            },
            || {
                checked.set(checked.get() + 1);
                checked.get() <= wanted_for
            },
        );
        (shown, started.get())
    }

    /// A video that stops giving pictures after it has played (deleted, or broken from
    /// there on) stops the wallpaper rather than starting ffmpeg on it without end.
    #[test]
    fn a_video_that_stops_playing_is_not_started_again_and_again() {
        let (shown, started) = plays(&[3, 0], usize::MAX);
        assert!(!shown);
        assert_eq!(started, 2);
        // One that never gave a picture, the same.
        assert_eq!(plays(&[0], usize::MAX), (false, 1));
        // A good one goes on lap after lap while it is wanted, and stops when it isn't,
        // at the end of a lap as well as in the middle of one.
        assert_eq!(plays(&[2, 2, 2, 2], 5), (true, 2));
        assert_eq!(plays(&[2, 2, 2, 2], 6), (true, 3));
    }

    #[test]
    fn library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        let found = super::library_paths(vdf);
        assert_eq!(found, vec![std::path::PathBuf::from(r"C:\Program Files (x86)\Steam"), std::path::PathBuf::from(r"D:\SteamLibrary")]);
    }
}
