//! Wallpaper Engine, for the Desktop backdrop: which wallpaper it is showing on noobify's
//! monitor (most people's desktop is one of its wallpapers, not a Windows picture), and,
//! for a video wallpaper, that video looping behind the window. The listener's own GIFs and
//! videos (see `own_wallpaper`) loop the same way, and at whatever pace the music asks.
//!
//! Wallpaper Engine doesn't say where its video is up to, so the loop keeps a clock of
//! its own: a position worked out from the time, counted from when Wallpaper Engine
//! started showing the wallpaper. Opening noobify, a new song or coming back from the
//! tray all land where the video would be by now, as if it had played all along, and
//! often right where the desktop is. Where a loop starts again, its last half second
//! fades into its first, so it never jumps.

use crate::Locked;
use crate::media;
use crate::own_wallpaper::Loop;
use eframe::egui::{self, Rect, Vec2, pos2};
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
    /// The folder its project is in.
    pub project: PathBuf,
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
    let found = read(&config, monitor).map(|(project, still, video)| Engine { project, still, video, since: saved.map_or(started, |s| s.max(started)) });
    *last = Some((key, found.clone()));
    found
}

/// The selected wallpaper for monitor `monitor` in Wallpaper Engine's `config.json`:
/// its folder, its preview picture and, for a video, the video.
fn read(config: &Path, monitor: usize) -> Option<(PathBuf, PathBuf, Option<PathBuf>)> {
    let text = std::fs::read_to_string(config).ok()?;
    let all: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    // Settings are kept per Windows user (other keys, like "?installdirectory", aren't
    // users): this user's, else the first that has any.
    let picked = |v: &serde_json::Value| v.pointer("/general/wallpaperconfig/selectedwallpapers").and_then(|s| s.as_object()).cloned();
    let user = crate::config::user_name();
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
    still.is_file().then_some((dir.to_owned(), still, video))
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
    let found = libraries().into_iter().map(|l| l.join("steamapps/common/wallpaper_engine")).find(|d| d.join("config.json").is_file());
    *dir = Some((Instant::now(), found.clone()));
    found
}

/// Steam's libraries, its own folder first.
pub fn libraries() -> Vec<PathBuf> {
    // (For tests: a folder in the place of Steam's.)
    let steam = crate::args::var_os("NOOBIFY_STEAM").map(PathBuf::from).or_else(steam_path);
    let mut libraries: Vec<PathBuf> = steam.iter().cloned().collect();
    if let Some(steam) = &steam
        && let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf"))
    {
        libraries.extend(library_paths(&vdf));
    }
    libraries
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

/// The monitor a window at `window` is on, in the same points: `px` pixels to one, as the
/// window has them. As Windows lists the monitors; where they can't be listed, `size` is
/// all that is known of it (None: nothing is).
pub fn screen(window: Rect, size: Option<Vec2>, px: f32) -> Option<Rect> {
    screen_among(&monitors(), window, size, px)
}

/// `screen`, the monitors being `list`: the one the window's middle is on, or nearest to.
fn screen_among(list: &[[i32; 4]], window: Rect, size: Option<Vec2>, px: f32) -> Option<Rect> {
    let mid = window.center();
    let in_points = |r: &[i32; 4]| {
        let [left, top, right, bottom] = r.map(|v| v as f32 / px.max(0.1));
        Rect::from_min_max(pos2(left, top), pos2(right, bottom))
    };
    let listed = list.iter().map(in_points).filter(|r| r.is_positive()).min_by(|a, b| a.distance_sq_to_pos(mid).total_cmp(&b.distance_sq_to_pos(mid)));
    // (Its place not known: as if every monitor were its size, one beside the other.)
    listed.or_else(|| size.filter(|s| s.x > 0.0 && s.y > 0.0).map(|s| Rect::from_min_size(((mid.to_vec2() / s).floor() * s).to_pos2(), s)))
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

/// A loop to play behind the window.
#[derive(Clone, PartialEq, Debug)]
pub struct Source {
    pub video: PathBuf,
    /// When its clock began (Wallpaper Engine's; the listener's own begins as it is shown).
    pub since: SystemTime,
    /// How it is played, for the listener's own.
    pub own: Option<Loop>,
}

impl Source {
    /// How ffmpeg opens it: the listener's own as the kind it was found to be, and nothing else.
    fn open(&self) -> Vec<&'static str> {
        self.own.map(|o| o.kind.open().to_vec()).unwrap_or_default()
    }

    fn said(&self) -> Option<media::Said> {
        media::said_of(&self.video, &self.open())
    }

    /// The part of it that is looped, in its own seconds.
    fn part(&self, length: f64) -> (f64, f64) {
        let Some(own) = self.own else { return (0.0, length) };
        let from = (own.start as f64).min((length - 1.0).max(0.0));
        (from, length.min(from + media::LOOP_LONGEST))
    }

    /// ffmpeg, from `from` seconds into it to `to`, as `filter` has its pictures. (A GIF has
    /// no places to start from: it is read from its beginning, and what comes before let go.)
    /// (One thread keeps up with 1080p, and each more holds pictures of its own. Off Windows,
    /// looking for a graphics card to do it takes more memory than the video.)
    fn pictures(&self, from: f64, to: f64, (filter, shade): (&str, Shade), threads: &str) -> std::process::Command {
        let mut c = media::ffmpeg();
        c.args(["-loglevel", "error", "-filter_threads", "1", "-threads", threads]);
        let gif = self.own.is_some_and(|o| o.kind == media::Kind::Gif);
        if gif {
            c.args(self.open()).arg("-i").arg(&self.video).args(["-ss", &format!("{from:.3}")]);
        } else {
            if cfg!(windows) {
                c.args(["-hwaccel", "auto"]);
            }
            c.args(self.open()).args(["-ss", &format!("{from:.3}"), "-t", &format!("{:.3}", to - from), "-i"]).arg(&self.video);
        }
        c.args(["-map", "0:v:0", "-an", "-threads", "1", "-vf", filter, "-pix_fmt", shade.name(), "-f", "rawvideo", "pipe:1"]);
        c
    }
}

/// How a picture waits to be shown. A GIF's as it is, every pixel its own colour; a video's
/// as videos have them, a colour to every four pixels, in half the memory.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shade {
    Rgb,
    Yuv,
}

impl Shade {
    fn name(self) -> &'static str {
        ["rgb24", "yuv420p"][self as usize]
    }

    /// How many bytes one is, both its sides even.
    fn size(self, wide: usize, high: usize) -> usize {
        if self == Shade::Rgb { wide * high * 3 } else { wide * high * 3 / 2 }
    }

    /// One to show. (BT.709 in full range, whatever the video's own: see `Look::filter`.)
    fn image(self, px: &[u8], wide: usize, high: usize) -> egui::ColorImage {
        if self == Shade::Rgb {
            return egui::ColorImage::from_rgb([wide, high], px);
        }
        let (light, colours) = px.split_at(wide * high);
        let (w, h) = (wide / 2, high / 2);
        let planes = colours.split_at(w * h);
        let mut out = Vec::with_capacity(wide * high);
        // The two colours of each row's halves, three parts the nearer row and one the next.
        let (mut us, mut vs) = (vec![0i32; w], vec![0i32; w]);
        for y in 0..high {
            let (near, far) = (y / 2, if y % 2 == 0 { (y / 2).saturating_sub(1) } else { (y / 2 + 1).min(h - 1) });
            for (row, plane) in [(&mut us, planes.0), (&mut vs, planes.1)] {
                for ((c, a), b) in row.iter_mut().zip(&plane[near * w..][..w]).zip(&plane[far * w..][..w]) {
                    *c = 3 * *a as i32 + *b as i32 - 512;
                }
            }
            for (x, l) in light[y * wide..][..wide].iter().enumerate() {
                let (near, far) = (x / 2, if x % 2 == 0 { (x / 2).saturating_sub(1) } else { (x / 2 + 1).min(w - 1) });
                let (u, v) = (3 * us[near] + us[far], 3 * vs[near] + vs[far]);
                // (In 1/4096ths, and the colours sixteen times themselves.)
                let l = ((*l as i32) << 16) + (1 << 15);
                let part = |c: i32| (c >> 16).clamp(0, 255) as u8;
                out.push(egui::Color32::from_rgb(part(l + 6450 * v), part(l - 767 * u - 1917 * v), part(l + 7601 * u)));
            }
        }
        egui::ColorImage::new([wide, high], out)
    }
}

/// The setting: Wallpaper Engine's videos play behind noobify (off, the preview stays still).
pub static MOVING: AtomicBool = AtomicBool::new(false);
/// The setting: the wallpaper brightens a little with the bass.
pub static BEAT: AtomicBool = AtomicBool::new(false);
/// The window wants it now: a picture behind it, the window in view.
static WANTED: AtomicBool = AtomicBool::new(false);
/// The video to play, set with each new theme.
static SOURCE: Mutex<Option<Source>> = Mutex::new(None);
/// The newest picture, and a count that goes up with each.
static FRAME: Mutex<Option<(u64, egui::ColorImage)>> = Mutex::new(None);
/// When the window was first asked to draw one of them and hasn't since: put away or
/// covered, it is not told to draw, and there is nobody to make pictures for.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
const UNSEEN: Duration = Duration::from_millis(700);

/// How the pictures are made for a Frost (see `surface`): how wide, and ffmpeg's blur of
/// them in thousandths of that. Blurred, a small copy stretched over the screen looks the
/// same as a sharp one and costs little to make; the clearer the glass, the larger.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    wide: usize,
    blur: u32,
}

impl Look {
    fn of(frost: u8) -> Self {
        Self { wide: if frost >= 50 { 320 } else if frost >= 25 { 640 } else { 960 }, blur: (crate::surface::blur_at(frost) * 1000.0).round() as u32 }
    }

    /// As the glass is now.
    fn now() -> Self {
        Self::of(crate::theme::pane().frost)
    }

    fn filter(&self, wide: usize, high: usize, shade: Shade) -> String {
        let sigma = self.blur as f32 * wide as f32 / 1000.0;
        let blur = if sigma >= 0.3 { format!(",gblur=sigma={sigma:.1}") } else { String::new() };
        match shade {
            Shade::Rgb => format!("fps={FPS},scale={wide}:{high}:flags=area{blur}"),
            // (Blurred with every pixel's colour its own: as far as the light is.)
            Shade::Yuv => format!("fps={FPS},scale={wide}:{high}:flags=area:out_color_matrix=bt709:out_range=full{}{blur}", if blur.is_empty() { "" } else { ",format=yuv444p" }),
        }
    }
}

/// How long another look must have been asked for before the video is started again in it:
/// not at every step of a slider.
const LOOK_AFTER: Duration = Duration::from_millis(400);
const FPS: f64 = 30.0;
/// How much of the end fades into the start where the loop begins again.
const SEAM: f64 = 0.5;

/// The most a loop's pictures come to for them to be kept once made, so a short one is
/// decoded once and not at every lap.
const KEEP_MOST: usize = 48 << 20;
/// How many pictures are made ahead of the one shown: the time there is, once a lap's last
/// is made, for the next lap's ffmpeg to start. One after the other: two would take twice
/// the memory.
const AHEAD: usize = 12;

/// Sets the video for the theme now (None: there isn't one).
pub fn set_source(source: Option<Source>) {
    *SOURCE.locked() = source;
}

/// Called every frame: whether the moving wallpaper could be seen now. Starts it the
/// first time.
pub fn want(ctx: &egui::Context, now: bool) {
    WANTED.store(now, Ordering::Relaxed);
    *ASKED.locked() = None;
    if now && playable().is_some() {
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

/// The video there is, if it may move: Wallpaper Engine's as the setting has it, the
/// listener's own unless Windows is asked for less motion.
fn playable() -> Option<Source> {
    SOURCE.locked().clone().filter(|s| may_move(s.own.is_some()))
}

fn may_move(own: bool) -> bool {
    if own { !crate::theme::still() } else { MOVING.load(Ordering::Relaxed) }
}

/// What to play, while it should play.
fn wanted() -> Option<Source> {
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
    let unseen = ASKED.locked().is_some_and(|at| at.elapsed() > UNSEEN);
    (WANTED.load(Ordering::Relaxed) && !battery && !unseen).then(playable).flatten()
}

/// A small copy's size, `wide` px wide and even both ways, as videos have to be.
fn small(said: &media::Said, wide: usize) -> (usize, usize) {
    let wide = wide.min(said.wide).max(2) & !1;
    (wide, (wide * said.high / said.wide).max(2) & !1)
}

/// The first picture of a loop, for behind the window until it plays and where it may not.
pub fn still(source: &Source) -> Option<image::RgbImage> {
    let said = source.said()?;
    // (One that plays is as large as it plays, see `Look::of`: it changes nothing as it starts.)
    let (w, h) = small(&said, if source.own.is_some() && !crate::theme::still() { 960 } else { 1920 });
    one(source, source.part(said.length).0, w, h)
}

/// The picture at `at` seconds. (Within a limit, as looking at it is: a drive that stopped
/// answering would hold whoever asked for the theme's colours for good.)
fn one(source: &Source, at: f64, w: usize, h: usize) -> Option<image::RgbImage> {
    let mut cmd = media::ffmpeg();
    cmd.args(["-loglevel", "error"]).args(source.open());
    let gif = source.own.is_some_and(|o| o.kind == media::Kind::Gif);
    let at = format!("{at:.3}");
    if gif {
        cmd.arg("-i").arg(&source.video).args(["-ss", &at]);
    } else {
        cmd.args(["-ss", &at, "-i"]).arg(&source.video);
    }
    cmd.args(["-map", "0:v:0", "-an", "-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"]);
    let mut pixels = crate::procs::output_within(&mut cmd, Duration::from_secs(20)).ok()?.stdout;
    if pixels.len() < w * h * 3 {
        return None;
    }
    pixels.truncate(w * h * 3);
    image::RgbImage::from_raw(w as u32, h as u32, pixels)
}

/// Several pictures from across a video, one above the other, for the theme's colours:
/// from the whole loop, so they stay put while it plays.
pub fn sampled(source: &Source) -> Option<image::RgbImage> {
    // Asked again with every change of theme: kept for the last video.
    static LAST: Mutex<Option<(PathBuf, u32, image::RgbImage)>> = Mutex::new(None);
    let from = source.own.map_or(0, |o| o.start.to_bits());
    if let Some((v, f, img)) = &*LAST.locked()
        && (v, *f) == (&source.video, from)
    {
        return Some(img.clone());
    }
    let img = sample(source)?;
    *LAST.locked() = Some((source.video.clone(), from, img.clone()));
    Some(img)
}

/// How large each of those is: 160 on its longer side, however long and thin the video.
fn thumb(said: &media::Said) -> (usize, usize) {
    let long = said.wide.max(said.high).max(1);
    let side = |s: usize| (160 * s / long).max(2) & !1;
    (side(said.wide), side(said.high))
}

fn sample(source: &Source) -> Option<image::RgbImage> {
    const N: usize = 6;
    let said = source.said()?;
    let (from, to) = source.part(said.length);
    let (pw, ph) = thumb(&said);
    let mut out = image::RgbImage::new(pw as u32, (ph * N) as u32);
    let mut last: Option<image::RgbImage> = None;
    for i in 0..N {
        let at = from + (to - from) * (i as f64 + 0.5) / N as f64;
        // (A GIF's last picture may be a long one, with no other after it to be found.)
        let part = one(source, at, pw, ph).or(last)?;
        image::imageops::replace(&mut out, &part, 0, (ph * i) as i64);
        last = Some(part);
    }
    Some(out)
}

/// The wallpaper thread: plays the video while it is wanted, rests while it isn't.
fn run(ctx: &egui::Context) {
    let mut failed: Option<Source> = None;
    loop {
        match wanted() {
            Some(source) if failed.as_ref() != Some(&source) => {
                if !play(ctx, &source) {
                    crate::trace("wallpaper: the video doesn't play");
                    failed = Some(source);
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

/// Plays `source` on its loop for as long as it is wanted. False if it can't be played.
fn play(ctx: &egui::Context, source: &Source) -> bool {
    let Some(said) = source.said() else { return false };
    let look = Look::now();
    let (wide, high) = small(&said, look.wide);
    let shade = if source.own.is_some_and(|o| o.kind == media::Kind::Gif) { Shade::Rgb } else { Shade::Yuv };
    let size = shade.size(wide, high);
    let (from, to) = source.part(said.length);
    let filter = look.filter(wide, high, shade);
    let threads = if said.wide * said.high > 1920 * 1200 { "2" } else { "1" };
    let decode = |at: f64| Made::by(source.pictures(at, to, (&filter, shade), threads), size);
    // The loop's first half second, to fade the end into. Played as part of the end,
    // so the loop proper starts just after it and is that much shorter.
    let mut head = Vec::new();
    if to - from > SEAM * 4.0
        && !source.own.is_some_and(|o| o.hard)
        && let Some(mut child) = decode(from)
    {
        head.extend((0..(SEAM * FPS) as usize).map_while(|_| child.frame()));
        child.end();
    }
    let seam = from + head.len() as f64 / FPS;
    let lap = to - seam;
    // Where the clock is now, in the video's own time.
    let at = if source.own.is_some() { seam } else { seam + SystemTime::now().duration_since(source.since).unwrap_or_default().as_secs_f64().rem_euclid(lap) };
    crate::trace(&format!("wallpaper: playing from {at:.1} s of {from:.1} to {to:.1}, {wide} by {high}"));
    let other = std::cell::Cell::new(None::<((Look, Option<Loop>), Instant)>);
    let still_wanted = || {
        let Some(want) = wanted().filter(|s| (&s.video, s.since) == (&source.video, source.since)) else { return false };
        let now = (Look::now(), want.own);
        // (Frost, or where the loop starts, is on its way under a slider: see `LOOK_AFTER`.)
        now == (look, source.own) || {
            let since = other.get().filter(|(l, _)| *l == now).map_or_else(Instant::now, |(_, at)| at);
            other.set(Some((now, since)));
            since.elapsed() < LOOK_AFTER
        }
    };
    let pace = |at: f64| if source.own.is_some() { crate::react::rate(lap, at, &crate::own_wallpaper::reactions()) } else { 1.0 };
    laps(ctx, Laps { end: to, seam, at, wide, high, shade, head: &head, keep: KEEP_MOST }, decode, pace, still_wanted)
}

/// Where a lap's pictures come from: ffmpeg's output, or the tests' own.
trait Lap {
    /// The next picture; None at the end of the lap (or a failure).
    fn frame(&mut self) -> Option<Vec<u8>>;
    /// Whether all of it is made, though some may be left to show.
    fn made(&mut self) -> bool;
    /// Stops it.
    fn end(&mut self);
}

/// ffmpeg making pictures, `AHEAD` of them waiting at most.
struct Made {
    child: Child,
    ready: std::sync::mpsc::Receiver<Vec<u8>>,
}

impl Made {
    /// The pictures `job` writes out, `size` bytes each.
    fn by(mut job: std::process::Command, size: usize) -> Option<Self> {
        let mut child = job.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let mut out = child.stdout.take()?;
        let (tx, ready) = std::sync::mpsc::sync_channel(AHEAD);
        let read = move || {
            let mut next = || {
                let mut px = vec![0u8; size];
                out.read_exact(&mut px).is_ok().then_some(px)
            };
            while next().is_some_and(|px| tx.send(px).is_ok()) {}
        };
        if std::thread::Builder::new().name("wallpaper reader".into()).spawn(read).is_err() {
            crate::procs::kill(&mut child);
            let _ = child.wait();
            return None;
        }
        Some(Self { child, ready })
    }
}

impl Lap for Made {
    fn frame(&mut self) -> Option<Vec<u8>> {
        self.ready.recv().ok()
    }
    fn made(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
    fn end(&mut self) {
        crate::procs::kill(&mut self.child);
        let _ = self.child.wait();
    }
}

/// Let go of on whatever way out, it is ended.
impl Drop for Made {
    fn drop(&mut self) {
        self.end();
    }
}

/// What `laps` plays: where the loop ends, where each lap but the first begins, where to
/// start, the size of its pictures, its first ones to fade the end into, and how many bytes
/// of pictures may be kept.
struct Laps<'a> {
    end: f64,
    seam: f64,
    at: f64,
    wide: usize,
    high: usize,
    shade: Shade,
    head: &'a [Vec<u8>],
    keep: usize,
}

/// A loop's pictures one after another, lap after lap: from `start` (a lap from a given
/// second), or once a whole lap has been made and is small enough, from memory.
struct Reel<'a, L: Lap, S: FnMut(f64) -> Option<L>> {
    l: Laps<'a>,
    start: S,
    child: Option<L>,
    next: Option<L>,
    this_lap: usize,
    /// The lap being kept, while it still fits; and one that was, whole.
    keeping: Option<Vec<std::sync::Arc<Vec<u8>>>>,
    kept: Vec<std::sync::Arc<Vec<u8>>>,
}

enum Next {
    Picture(std::sync::Arc<Vec<u8>>),
    /// The end of a lap: another begins if it is still wanted.
    Lap,
    /// Nothing more to be had.
    Broken,
}

impl<'a, L: Lap, S: FnMut(f64) -> Option<L>> Reel<'a, L, S> {
    fn new(l: Laps<'a>, mut start: S) -> Self {
        let child = start(l.at);
        let whole = (l.at - l.seam).abs() < 0.5 / FPS;
        let mut reel = Self { l, start, child, next: None, this_lap: 0, keeping: None, kept: Vec::new() };
        reel.keeping = (whole && reel.fits()).then(Vec::new);
        reel
    }

    /// Whether a lap is short enough to keep. (Not found out by keeping most of one.)
    fn fits(&self) -> bool {
        let pictures = ((self.l.end - self.l.seam) * FPS).round();
        pictures.is_finite() && pictures as usize * self.l.shade.size(self.l.wide, self.l.high) <= self.l.keep
    }

    fn next(&mut self) -> Next {
        if !self.kept.is_empty() {
            let Some(px) = self.kept.get(self.this_lap) else {
                (self.this_lap, self.l.at) = (0, self.l.seam);
                return Next::Lap;
            };
            self.this_lap += 1;
            self.l.at += 1.0 / FPS;
            return Next::Picture(px.clone());
        }
        let Some(child) = self.child.as_mut() else { return Next::Broken };
        let Some(mut px) = child.frame() else {
            // The end of the video: on with the next lap, started already if there was time.
            child.end();
            if self.this_lap == 0 {
                return Next::Broken;
            }
            self.child = None;
            (self.this_lap, self.l.at) = (0, self.l.seam);
            if let Some(kept) = self.keeping.take() {
                self.kept = kept;
                self.stop();
            } else {
                self.keeping = self.fits().then(Vec::new);
            }
            return Next::Lap;
        };
        self.this_lap += 1;
        // The last half second fades into the first.
        let Laps { end, seam, at, head, .. } = self.l;
        let into_seam = at - (end - head.len() as f64 / FPS);
        if into_seam >= 0.0 && !head.is_empty() {
            let i = ((into_seam * FPS) as usize).min(head.len() - 1);
            mix(&mut px, &head[i], (i as f32 + 0.5) / head.len() as f32);
        }
        let px = std::sync::Arc::new(px);
        let room = self.l.keep;
        self.keeping = self.keeping.take().filter(|k| (k.len() + 1) * px.len() <= room);
        if let Some(kept) = &mut self.keeping {
            kept.push(px.clone());
        }
        // The next lap starts as soon as this one is all made, while its last pictures are
        // shown, so the loop has no pause. (But not where this one is about to be had from
        // memory.)
        if self.next.is_none() && self.keeping.is_none() && self.child.as_mut().is_some_and(|c| c.made()) {
            self.next = (self.start)(seam);
        }
        self.l.at += 1.0 / FPS;
        Next::Picture(px)
    }

    /// The next lap, once it is known to be wanted.
    fn again(&mut self) {
        if self.kept.is_empty() {
            self.child = self.next.take().or_else(|| (self.start)(self.l.seam));
        }
    }

    fn stop(&mut self) {
        for c in self.child.iter_mut().chain(self.next.iter_mut()) {
            c.end();
        }
        (self.child, self.next) = (None, None);
    }
}

/// `px` with `k` of `over` in it.
fn mix(px: &mut [u8], over: &[u8], k: f32) {
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    for (p, q) in px.iter_mut().zip(over) {
        *p = ((*p as u32 * (256 - k) + *q as u32 * k) >> 8) as u8;
    }
}

/// How near a picture's own time is near enough to show it as it is.
const NEAR: f64 = 0.03;

/// Plays lap after lap from `start` (a lap from a given second) while `still_wanted`, as
/// fast as `pace` says at each place: at any but its own, each picture is mixed from the two
/// it falls between. True once a picture was shown; false if one never was. A lap that gives
/// no picture at all ends it as well: the video no longer plays (taken away, or broken from
/// there on), and starting it again would only start ffmpeg again and again.
fn laps<L: Lap>(ctx: &egui::Context, l: Laps, start: impl FnMut(f64) -> Option<L>, pace: impl Fn(f64) -> f64, still_wanted: impl Fn() -> bool) -> bool {
    let (wide, high, shade, seam) = (l.wide, l.high, l.shade, l.seam);
    let mut serial = FRAME.locked().as_ref().map_or(0, |(n, _)| *n);
    let mut due = Instant::now();
    let mut reel = Reel::new(l, start);
    let mut shown = false;
    // The two pictures it is between, how many have been had, and how far in it is.
    let (mut before, mut after) = (None::<std::sync::Arc<Vec<u8>>>, None::<std::sync::Arc<Vec<u8>>>);
    let (mut had, mut place) = (0usize, 0.0f64);
    loop {
        let between = place.fract();
        let between = if between < NEAR { 0.0 } else { between };
        let need = place as usize + if between > 0.0 { 2 } else { 1 };
        while had < need {
            match reel.next() {
                Next::Picture(px) => {
                    (before, after) = (after.take(), Some(px));
                    had += 1;
                }
                Next::Lap => {
                    if !still_wanted() {
                        reel.stop();
                        return true;
                    }
                    reel.again();
                }
                Next::Broken => {
                    reel.stop();
                    if shown {
                        crate::trace("wallpaper: a lap gave no picture, so the video stops");
                    }
                    return false;
                }
            }
        }
        let Some(now) = &after else { return shown };
        let picture = match &before {
            Some(was) if between > 0.0 => {
                let mut px = (**was).clone();
                mix(&mut px, now, between as f32);
                shade.image(&px, wide, high)
            }
            _ => shade.image(now, wide, high),
        };
        // Shown when its time comes.
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        serial += 1;
        *FRAME.locked() = Some((serial, picture));
        shown = true;
        ASKED.locked().get_or_insert_with(Instant::now);
        // (Asked for at once, egui draws the window twice.)
        ctx.request_repaint_after(Duration::from_millis(1));
        // (No number at all is its own pace: it would hold the loop where it is for good.)
        let rate = Some(pace((reel.l.at - seam).max(0.0))).filter(|r| r.is_finite()).unwrap_or(1.0);
        // (Back at its own pace, it is back on its own pictures too.)
        place = if (rate - 1.0).abs() < 1e-3 { place.ceil().max(place.floor() + 1.0) } else { place + rate.clamp(0.25, 4.0) };
        due += Duration::from_secs_f64(1.0 / FPS);
        // Fell behind (the computer was busy): catch up rather than rush.
        if Instant::now() > due + Duration::from_millis(500) {
            due = Instant::now();
        }
        // No longer wanted, or another wallpaper: stop, and leave the clock to say
        // where to pick up next time.
        if !still_wanted() {
            reel.stop();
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
        fn frame(&mut self) -> Option<Vec<u8>> {
            self.0 = self.0.checked_sub(1)?;
            Some(vec![0; 320 * 2 * 3])
        }
        fn made(&mut self) -> bool {
            false
        }
        fn end(&mut self) {}
    }

    fn plays(frames_per_lap: &[usize], wanted_for: usize) -> (bool, usize) {
        plays_at(frames_per_lap, wanted_for, 0, 1.0)
    }

    /// `plays`, with `keep` bytes to keep a lap in, at `rate` times its own speed.
    fn plays_at(frames_per_lap: &[usize], wanted_for: usize, keep: usize, rate: f64) -> (bool, usize) {
        let started = Cell::new(0);
        let checked = Cell::new(0);
        let l = Laps { end: frames_per_lap[0] as f64 / FPS, seam: 0.0, at: 0.0, wide: 320, high: 2, shade: Shade::Rgb, head: &[], keep };
        let shown = laps(
            &egui::Context::default(),
            l,
            |_| {
                let n = started.get();
                started.set(n + 1);
                assert!(n < 20, "ffmpeg started again and again");
                Some(Fake(frames_per_lap.get(n).copied().unwrap_or(0)))
            },
            |_| rate,
            || {
                checked.set(checked.get() + 1);
                checked.get() <= wanted_for
            },
        );
        (shown, started.get())
    }

    /// What Wallpaper Engine shows is told with the folder its project is in, which is all a
    /// theme's link to it is made from.
    #[test]
    fn the_folder_of_the_wallpaper_shown_is_told() {
        let at = crate::store::test_run().join("engine");
        let project = at.join("projects/defaultprojects/aurora");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("preview.jpg"), "").unwrap();
        std::fs::write(project.join("project.json"), r#"{ "title": "Aurora", "type": "scene", "preview": "preview.jpg" }"#).unwrap();
        let config = serde_json::json!({ "someone": { "general": { "wallpaperconfig": { "selectedwallpapers": { "Monitor0": { "file": project.join("scene.pkg") } } } } } });
        std::fs::write(at.join("config.json"), config.to_string()).unwrap();
        assert_eq!(super::read(&at.join("config.json"), 0), Some((project.clone(), project.join("preview.jpg"), None)));
    }

    /// A video that stops giving pictures after it has played (deleted, or broken from
    /// there on) stops the wallpaper rather than starting ffmpeg on it without end.
    /// The monitor a window is on is the one its middle is on, at its own place, in the
    /// window's points; off them all, the nearest; and where none is listed, one of the
    /// size that is known.
    #[test]
    fn a_window_is_on_the_monitor_its_middle_is_on() {
        use super::*;
        let window = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), egui::vec2(800.0, 500.0));
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, y), egui::vec2(w, h));
        // 1080p at 100%, 1440p at 150% to its right, and one to the left and higher up.
        let list = [[0, 0, 1920, 1080], [1920, 0, 4480, 1440], [-1920, -300, 0, 780]];
        let on = |w: Rect, px: f32| screen_among(&list, w, None, px).unwrap();
        assert_eq!(on(window(-1.0, 0.0), 1.0), rect(0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(on(window(1500.0, 0.0), 1.0), rect(0.0, 0.0, 1920.0, 1080.0));
        assert_eq!(on(window(1530.0, 0.0), 1.0), rect(1920.0, 0.0, 2560.0, 1440.0));
        assert_eq!(on(window(-1000.0, 0.0), 1.0), rect(-1920.0, -300.0, 1920.0, 1080.0));
        let scaled = on(window(1280.0, 0.0), 1.5);
        assert!(scaled.min == pos2(1280.0, 0.0) && (scaled.max - pos2(1280.0 + 2560.0 / 1.5, 960.0)).length() < 0.01, "{scaled:?}");
        assert_eq!(on(window(9000.0, 9000.0), 1.0), rect(1920.0, 0.0, 2560.0, 1440.0));
        let size = Some(egui::vec2(1920.0, 1080.0));
        assert_eq!(screen_among(&[], window(-1.0, -1.0), size, 1.0), Some(rect(0.0, 0.0, 1920.0, 1080.0)));
        assert_eq!(screen_among(&[], window(2000.0, 10.0), size, 1.0), Some(rect(1920.0, 0.0, 1920.0, 1080.0)));
        assert_eq!(screen_among(&[], window(0.0, 0.0), Some(Vec2::ZERO), 1.0), None);
        assert_eq!(screen_among(&[], window(0.0, 0.0), None, 1.0), None);
    }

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

    /// A short loop is made once and then shown from memory, for as long as it is wanted; one
    /// too long to keep is made at every lap; and quicker or slower than its own pace it
    /// shows as many of its pictures as that takes.
    #[test]
    fn a_short_loop_is_made_once_and_played_at_any_pace() {
        const PX: usize = 320 * 2 * 3;
        assert_eq!(plays_at(&[4], 30, 4 * PX, 1.0), (true, 1));
        assert_eq!(plays_at(&[4, 4, 4, 4], 16, 3 * PX, 1.0).1, 4, "kept though there was no room");
        // (A lap's end asks once more.) Twice as fast, the laps are over twice as soon.
        assert_eq!(plays_at(&[40, 40, 40], 20, 0, 2.0).1, 1);
        assert_eq!(plays_at(&[40, 40, 40], 20, 0, 4.0).1, 2);
    }

    /// A video's pictures come out in the colours it was made of, in standard and in high
    /// definition.
    #[test]
    fn a_videos_colours_are_its_own() {
        for (n, (size, colour)) in ["320x180", "1280x720"].into_iter().flat_map(|s| [[200, 60, 26], [20, 120, 210], [48, 176, 64]].map(|c| (s, c))).enumerate() {
            let [r, g, b]: [u8; 3] = colour;
            let flat = format!("color=c=0x{r:02x}{g:02x}{b:02x}:size={size}:rate=30:duration=0.4");
            let Some(at) = media::tests::made_by(&format!("flat{n}.mp4"), &["-f", "lavfi", "-i", &flat, "-pix_fmt", "yuv420p", "-c:v", "libx264"]) else { return };
            let source = Source { video: at, since: SystemTime::UNIX_EPOCH, own: Some(Loop { kind: media::Kind::Mp4, hard: false, start: 0.0 }) };
            let had = |shade: Shade| {
                let mut lap = Made::by(source.pictures(0.0, 0.4, (&Look::of(0).filter(320, 180, shade), shade), "1"), shade.size(320, 180)).unwrap();
                let px = lap.frame().unwrap();
                lap.end();
                shade.image(&px, 320, 180)
            };
            for shade in [Shade::Rgb, Shade::Yuv] {
                let image = had(shade);
                assert_eq!((image.size, image.pixels.len()), ([320, 180], 320 * 180));
                for c in image.pixels {
                    assert!(c.r().abs_diff(r) <= 3 && c.g().abs_diff(g) <= 3 && c.b().abs_diff(b) <= 3, "{size} {colour:?} as {shade:?}: {c:?}");
                }
            }
        }
    }

    /// The next lap is started while this one's last pictures are shown, and never while
    /// this one is still being made.
    #[test]
    fn one_lap_is_made_at_a_time_and_the_next_in_time() {
        struct Two<'a>(usize, &'a Cell<usize>);
        impl Lap for Two<'_> {
            fn frame(&mut self) -> Option<Vec<u8>> {
                self.0 = self.0.checked_sub(1)?;
                if self.0 == 3 {
                    self.1.set(self.1.get() - 1);
                }
                Some(vec![0; 6])
            }
            fn made(&mut self) -> bool {
                self.0 <= 3
            }
            fn end(&mut self) {}
        }
        let (making, started) = (Cell::new(0), Cell::new(0));
        let l = Laps { end: 1.0, seam: 0.0, at: 0.0, wide: 2, high: 1, shade: Shade::Rgb, head: &[], keep: 0 };
        let mut reel = Reel::new(l, |_| {
            assert_eq!(making.replace(1), 0, "two at once");
            started.set(started.get() + 1);
            Some(Two(10, &making))
        });
        for n in 0..35 {
            match reel.next() {
                Next::Lap => {
                    assert_eq!(started.get(), n / 10 + 1, "the next lap was not on its way");
                    reel.again();
                }
                Next::Picture(_) => {}
                Next::Broken => panic!("it stopped at {n}"),
            }
        }
    }

    /// The pictures a video's colours are told from are small however long and thin it is.
    #[test]
    fn a_long_thin_video_is_sampled_small() {
        let of = |wide: usize, high: usize| thumb(&media::Said { length: 1.0, wide, high, sound: false });
        assert_eq!((of(1920, 1080), of(1080, 1920)), ((160, 90), (90, 160)));
        for (wide, high) in [(2, 4096), (32, 4096), (4096, 2), (4096, 4096), (1, 1), (0, 0)] {
            let (w, h) = of(wide, high);
            assert!(w >= 2 && h >= 2 && w % 2 == 0 && h % 2 == 0 && w * h * 6 * 3 <= 160 * 160 * 6 * 3, "{wide} by {high}: {w} by {h}");
        }
    }

    /// A pace that is no number is a loop's own, and it goes on; with motion reduced the
    /// listener's own doesn't play at all.
    #[test]
    fn a_loop_goes_on_whatever_its_pace_and_rests_with_motion_reduced() {
        assert_eq!(plays_at(&[2, 2, 2, 2], 6, 0, f64::NAN), (true, 3));
        crate::theme::tests::STILL_HERE.set(Some(false));
        assert!(may_move(true));
        crate::theme::tests::STILL_HERE.set(Some(true));
        assert!(!may_move(true));
    }

    /// ffmpeg is ended with whatever held it, though nobody said so.
    #[cfg(unix)]
    #[test]
    fn ffmpeg_let_go_of_is_ended() {
        if !crate::youtube::has_tool("ffmpeg") {
            return;
        }
        let mut job = media::ffmpeg();
        job.args(["-loglevel", "error", "-f", "lavfi", "-i", "color=size=16x16:rate=30:duration=600", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"]);
        let mut made = Made::by(job, 16 * 16 * 3).unwrap();
        assert!(made.frame().is_some());
        let pid = made.child.id() as libc::pid_t;
        drop(made);
        // SAFETY: asks whether there is such a process, and sends it nothing.
        assert_ne!(unsafe { libc::kill(pid, 0) }, 0, "it is still there");
    }

    /// And so they are when they are taken from one.
    #[test]
    fn a_long_thin_video_doesnt_unfold() {
        let Some(at) = media::tests::made_by("thin.mp4", &["-f", "lavfi", "-i", "color=size=32x4096:rate=5:duration=1", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast"]) else { return };
        let source = Source { video: at, since: SystemTime::UNIX_EPOCH, own: Some(Loop { kind: media::Kind::Mp4, hard: false, start: 0.0 }) };
        let all = sample(&source).unwrap().into_raw().len();
        assert!(all <= 450 << 10, "{all} bytes");
    }

    /// Between two of its pictures a slowed loop shows the one becoming the other.
    #[test]
    fn a_slowed_loop_blends_from_picture_to_picture() {
        let mut px = [0u8, 100, 200, 255];
        mix(&mut px, &[200, 100, 0, 255], 0.5);
        assert_eq!(px, [100, 100, 100, 255]);
        mix(&mut px, &[7, 8, 9, 10], 0.0);
        assert_eq!(px, [100, 100, 100, 255]);
        mix(&mut px, &[7, 8, 9, 10], 1.0);
        assert_eq!(px, [7, 8, 9, 10]);
    }

    /// Frosted as it always was, the video is made as it always was; the clearer the
    /// glass, the larger and the less blurred, and never blurred by nothing.
    #[test]
    fn a_video_is_made_as_sharp_as_the_glass_is_clear() {
        assert_eq!(Look::of(66).filter(320, 180, Shade::Rgb), "fps=30,scale=320:180:flags=area,gblur=sigma=3.2");
        assert_eq!(Look::of(0).filter(960, 540, Shade::Rgb), "fps=30,scale=960:540:flags=area");
        let looks: Vec<Look> = (0..=100).map(Look::of).collect();
        assert!(looks.windows(2).all(|w| w[0].wide >= w[1].wide && w[0].blur <= w[1].blur), "{looks:?}");
    }

    #[test]
    fn library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        let found = super::library_paths(vdf);
        assert_eq!(found, vec![std::path::PathBuf::from(r"C:\Program Files (x86)\Steam"), std::path::PathBuf::from(r"D:\SteamLibrary")]);
    }
}
