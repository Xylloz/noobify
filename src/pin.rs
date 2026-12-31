//! Pinning the window: the pin in the top bar keeps noobify
//! over other windows and holds it where it is, the same size, until it is unpinned.
//! What pinning does can be narrowed from the pin's right-click menu: only staying on
//! top, or only staying put. A pinned window comes back pinned, in the same place.
//!
//! While locked, the window can't be dragged, resized or maximised from noobify, and
//! if anything else moves it (Windows' snapping keys, say) it goes back.
//!
//! The monitors are known here, so where the overlay goes on them is worked out here too
//! (`Monitor`): held to their edges as it is dragged, and brought back from one unplugged.

use crate::config;
use eframe::egui::{self, Context, Pos2, Ui};
use std::sync::Mutex;

struct State {
    /// The settings, read once: pinned, stay on top, stay in place.
    read: bool,
    pin: bool,
    top: bool,
    lock: bool,
    /// The place being held, once known, in screen points (see `scale`). Taken again
    /// shortly after what pinning does is changed.
    at: Option<Pos2>,
    /// Frames to wait before taking the place, while the window settles.
    settle: u32,
    /// The window level last asked for, so it's asked only when it changes.
    level: Option<bool>,
}

static STATE: Mutex<State> = Mutex::new(State { read: false, pin: false, top: true, lock: true, at: None, settle: 0, level: None });

fn state() -> std::sync::MutexGuard<'static, State> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !s.read {
        let c = config::load();
        (s.read, s.pin, s.top, s.lock) = (true, c.pin, c.pin_top, c.pin_lock);
    }
    s
}

/// Whether the window is held where it is: pinned, with "Stay in place" on.
pub fn locked() -> bool {
    let s = state();
    s.pin && s.lock
}

/// Where a pinned window was left, to open there.
pub fn start_at() -> Option<[f32; 2]> {
    let c = config::load();
    let at = if c.pin && c.pin_lock { c.pin_at } else { None }?;
    // (Not when that place is on no screen now, say a monitor since unplugged.)
    on_screens(&screens(), Pos2::new(at[0], at[1])).then_some(at)
}

/// A monitor as Windows has it: its area in pixels, the part of it left to windows
/// (all but the taskbar), and its display scale (1.5 at 150%).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    work: [i32; 4],
    scale: f32,
}

/// The part of the monitor that `at` is on that is left to windows, the taskbar's
/// room taken off. `at` and the answer are in the window's screen points (see
/// `scale`): its pixels over `scale`, the display scale of the monitor the window is
/// on. (Each monitor's own points overlap where scales differ, so the place is
/// matched in pixels, which don't.) None when Windows doesn't say, or `at` is on no
/// monitor.
pub fn work_area(at: Pos2, scale: f32) -> Option<egui::Rect> {
    work_around(&screens(), at, scale)
}

fn work_around(screens: &[Screen], at: Pos2, scale: f32) -> Option<egui::Rect> {
    let (x, y) = (at.x * scale, at.y * scale);
    let m = screens.iter().find(|m| (m.left as f32..m.right as f32).contains(&x) && (m.top as f32..m.bottom as f32).contains(&y))?;
    let [l, t, r, b] = m.work.map(|v| v as f32 / scale);
    Some(egui::Rect::from_min_max(Pos2::new(l, t), Pos2::new(r, b)))
}

/// Whether a window whose corner is at `at`, in screen points (see `scale`), is on one
/// of `screens`: a little way in from its corner, so a window just over an edge still
/// is. Screen points are a monitor's pixels over its own scale, so each monitor is
/// asked in its own: above 100%, the place as pixels would be inside a monitor it is
/// past the edge of. (Nothing known of the monitors: anywhere is.)
fn on_screens(screens: &[Screen], at: Pos2) -> bool {
    let (x, y) = (at.x + 40.0, at.y + 20.0);
    screens.is_empty() || screens.iter().any(|m| (m.left as f32..m.right as f32).contains(&(x * m.scale)) && (m.top as f32..m.bottom as f32).contains(&(y * m.scale)))
}

/// What a locked pin does about the window being at `now` while it holds `at`.
#[derive(Debug, PartialEq)]
enum Hold {
    /// Where it should be.
    Stay,
    /// Moved by something else: back to the place held.
    Back(Pos2),
    /// The place held is on no screen now (a monitor unplugged, and Windows brought the
    /// window onto one that is left): where it is now is the place held from now on.
    Take,
}

fn hold(at: Pos2, now: Pos2, screens: &[Screen]) -> Hold {
    if (at - now).length() <= 1.0 {
        Hold::Stay
    } else if on_screens(screens, at) {
        Hold::Back(at)
    } else {
        Hold::Take
    }
}

/// The monitors now (none if Windows doesn't say). Asked as a program that knows each
/// monitor's scale, whatever noobify is yet: before its window opens, Windows would
/// give every place in the main monitor's points.
#[cfg(windows)]
fn screens() -> Vec<Screen> {
    monitors().into_iter().map(|m| m.screen).collect()
}

/// The same, each with its name.
#[cfg(windows)]
pub fn monitors() -> Vec<Monitor> {
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type SetAwareness = unsafe extern "system" fn(isize) -> isize;
    type GetDpi = unsafe extern "system" fn(HMONITOR, i32, *mut u32, *mut u32) -> i32;
    // MDT_EFFECTIVE_DPI.
    const EFFECTIVE: i32 = 0;

    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> windows_sys::core::BOOL {
        unsafe { (*(list as *mut Vec<HMONITOR>)).push(m) };
        1
    }

    /// Puts the thread back as it was, however `screens` ends.
    struct Restore(SetAwareness, isize);
    impl Drop for Restore {
        fn drop(&mut self) {
            unsafe { (self.0)(self.1) };
        }
    }

    // (Looked up once, not linked: Windows before 10 has neither, and is asked nothing.
    // Each look would load the library again, and `keep` asks whenever the window moves.)
    static FOUND: std::sync::OnceLock<Option<(SetAwareness, GetDpi)>> = std::sync::OnceLock::new();
    let found = FOUND.get_or_init(|| {
        let find = |dll: *const u16, name: &[u8]| {
            let lib = unsafe { LoadLibraryExW(dll, std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
            if lib.is_null() { None } else { unsafe { GetProcAddress(lib, name.as_ptr()) } }
        };
        let (set, dpi) = (find(windows_sys::w!("user32.dll"), b"SetThreadDpiAwarenessContext\0")?, find(windows_sys::w!("shcore.dll"), b"GetDpiForMonitor\0")?);
        Some(unsafe { (std::mem::transmute::<_, SetAwareness>(set), std::mem::transmute::<_, GetDpi>(dpi)) })
    });
    let Some((set, dpi)) = *found else { return Vec::new() };
    let Some(was) = become_aware(|context| unsafe { set(context) }) else { return Vec::new() };
    let _restore = Restore(set, was);
    let mut found: Vec<HMONITOR> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut found as *mut Vec<HMONITOR> as LPARAM) };
    let mut out = Vec::new();
    for m in found {
        let mut named: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        named.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let (mut x, mut y) = (0u32, 0u32);
        if unsafe { GetMonitorInfoW(m, &mut named as *mut MONITORINFOEXW as *mut MONITORINFO) } != 0 && unsafe { dpi(m, EFFECTIVE, &mut x, &mut y) } >= 0 && x > 0 {
            let (r, w) = (named.monitorInfo.rcMonitor, named.monitorInfo.rcWork);
            let screen = Screen { left: r.left, top: r.top, right: r.right, bottom: r.bottom, work: [w.left, w.top, w.right, w.bottom], scale: x as f32 / 96.0 };
            let name = String::from_utf16_lossy(&named.szDevice).trim_end_matches('\0').to_owned();
            out.push(Monitor { name, screen });
        }
    }
    out
}

/// Makes the thread one that knows each monitor's scale, with `set` (Windows'
/// SetThreadDpiAwarenessContext: the context it was, or 0 when refused): per-monitor v2
/// (-4), else per-monitor (-3), which an older Windows 10 has alone. The context it was,
/// to put back; None when neither is taken, and the monitors are then not asked: the
/// places Windows would give are not in each monitor's own pixels.
#[cfg_attr(not(windows), allow(dead_code))]
fn become_aware(set: impl Fn(isize) -> isize) -> Option<isize> {
    [-4, -3].into_iter().map(set).find(|was| *was != 0)
}

#[cfg(not(windows))]
fn screens() -> Vec<Screen> {
    Vec::new()
}

/// The monitors as X has them, the main one first (none without an X display). Only the
/// overlay goes by these: a pinned window is held by the window manager's own say.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn monitors() -> Vec<Monitor> {
    crate::overlay::system::x11_monitors().unwrap_or_default()
}

#[cfg(target_os = "macos")]
pub fn monitors() -> Vec<Monitor> {
    Vec::new()
}

/// A monitor, by the name the system has for it.
#[derive(Clone, Debug)]
pub struct Monitor {
    pub name: String,
    pub(crate) screen: Screen,
}

/// A display scale there can be: what else a system may say is taken as 100%.
fn sound(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 { scale.clamp(0.25, 8.0) } else { 1.0 }
}

/// Back to pixels from the wider numbers places are reckoned in: settings may hold any.
pub fn px(v: i64) -> i32 {
    v.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// `v` moved as little as has all of `size` between `from` and `to` (its start, where it is
/// larger than that).
fn between(v: i64, size: i32, from: i32, to: i32) -> i32 {
    px(v.min(i64::from(to) - i64::from(size)).max(from.into()))
}

impl Monitor {
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn new(name: String, [left, top, right, bottom]: [i32; 4], work: [i32; 4], scale: f32) -> Self {
        Monitor { name, screen: Screen { left, top, right, bottom, work, scale: sound(scale) } }
    }

    pub fn has_room(&self) -> bool {
        let [l, t, r, b] = self.screen.work;
        l < r && t < b
    }

    /// Its corner, in pixels.
    pub fn corner(&self) -> [i32; 2] {
        [self.screen.left, self.screen.top]
    }

    /// The part of it left to windows, in pixels.
    pub fn work(&self) -> [i32; 4] {
        self.screen.work
    }

    fn away(&self, p: [i64; 2]) -> i64 {
        let s = &self.screen;
        let off = |v: i64, from: i32, to: i32| (i64::from(from) - v).max(v - (i64::from(to) - 1)).max(0);
        off(p[0], s.left, s.right).saturating_pow(2).saturating_add(off(p[1], s.top, s.bottom).saturating_pow(2))
    }
}

/// How near an edge the overlay is drawn to it, and how far from it it then stands, in
/// points of the monitor it is on.
pub const EDGE: f32 = 14.0;
const PULL: f32 = 14.0;

/// The one of `all` that a window at `at`, `size` big, is on: the one its middle is on, or
/// else is nearest to.
pub fn monitor_of(all: &[Monitor], at: [i32; 2], size: [i32; 2]) -> Option<&Monitor> {
    let middle = [0, 1].map(|i| i64::from(at[i]) + i64::from(size[i]) / 2);
    // (One without any room is no place to be.)
    all.iter().filter(|m| m.has_room()).min_by_key(|m| m.away(middle))
}

/// Where a window dragged to `at` goes: held `EDGE` from an edge of its monitor's room (the
/// taskbar's taken off) that it comes near, both edges in a corner, and to the middle of a
/// side. All of it in pixels, whatever scale each monitor is at.
pub fn snapped(all: &[Monitor], at: [i32; 2], size: [i32; 2]) -> [i32; 2] {
    let Some(m) = monitor_of(all, at, size) else { return at };
    let pixels = |points: f32| (points * sound(m.screen.scale)).round() as i64;
    let one = |v: i32, size: i32, from: i32, to: i32| {
        let [v, size, from, to] = [v, size, from, to].map(i64::from);
        let near = [from + pixels(EDGE), to - pixels(EDGE) - size, from + (to - from - size) / 2];
        // (Past an edge too, but not on its way to the next monitor.)
        px(near.into_iter().filter(|n| (n - v).abs() <= pixels(EDGE + PULL)).min_by_key(|n| (n - v).abs()).unwrap_or(v))
    };
    let w = m.screen.work;
    [one(at[0], size[0], w[0], w[2]), one(at[1], size[1], w[1], w[3])]
}

/// Where a window left at `at` goes with the monitors that there are now: there, if all of
/// it is in one's room; or else the nearest place that is. From one since unplugged that is
/// on the nearest one left.
pub fn brought_back(all: &[Monitor], at: [i32; 2], size: [i32; 2]) -> [i32; 2] {
    let Some(m) = monitor_of(all, at, size) else { return at };
    let w = m.screen.work;
    [between(at[0].into(), size[0], w[0], w[2]), between(at[1].into(), size[1], w[1], w[3])]
}

/// The place held is taken again once the window has settled.
fn moving() {
    let mut s = state();
    s.at = None;
    s.settle = 20;
}

/// Each frame: keeps the window's level, and a locked window where it was pinned.
pub fn keep(ctx: &Context) {
    let mut s = state();
    let top = s.pin && s.top;
    if s.level != Some(top) {
        s.level = Some(top);
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
    }
    if !(s.pin && s.lock) {
        s.at = None;
        return;
    }
    let (outer, minimized, maximized) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().minimized.unwrap_or(false), i.viewport().maximized.unwrap_or(false)));
    // (In screen points: a change of interface size isn't a move.)
    let Some(now) = outer.map(|r| crate::scale::to_screen(r.min.to_vec2()).to_pos2()) else { return };
    if minimized || maximized {
        return;
    }
    if s.settle > 0 {
        s.settle -= 1;
        ctx.request_repaint();
        return;
    }
    // (The monitors are asked only when the window is away from the place held.)
    let take = match s.at {
        None => true,
        Some(at) if (at - now).length() > 1.0 => match hold(at, now, &screens()) {
            Hold::Back(at) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(crate::scale::from_screen(ctx, at)));
                false
            }
            Hold::Take => true,
            Hold::Stay => false,
        },
        _ => false,
    };
    if take {
        s.at = Some(now);
        // (The place it opens at next time.)
        config::update(|c| c.pin_at = Some([now.x, now.y]));
    }
}

/// The pin, in `rect`: click to pin or unpin, right-click for what pinning does.
pub fn button(ui: &Ui, rect: egui::Rect) {
    let p = crate::theme::pal();
    let (pin, top, lock) = {
        let s = state();
        (s.pin, s.top, s.lock)
    };
    let hint = if pin { "Unpin (right-click for options)" } else { "Pin: stay on top and in place (right-click for options)" };
    // The pin stands upright when pinned, leans when not.
    let glyph = "\u{f08d}";
    let resp = crate::views::ctl_at(ui, rect, "pin", glyph, 13.0, if pin { p.accent } else { p.dim }, hint);
    if pin {
        ui.painter().circle_filled(rect.center_bottom() + egui::vec2(0.0, -2.0), 1.6, p.accent);
    }
    if resp.clicked() {
        set(!pin);
    }
    crate::entity_menu::context(&resp, |ui| {
        let (mut top, mut lock) = (top, lock);
        ui.label(egui::RichText::new("When pinned").size(11.5).color(p.dim));
        // (One of them stays on, or pinning would do nothing.)
        if ui.add_enabled(lock || !top, egui::Checkbox::new(&mut top, "Stay on top of other windows")).changed() {
            state().top = top;
            config::update(|c| c.pin_top = top);
        }
        if ui.add_enabled(top || !lock, egui::Checkbox::new(&mut lock, "Stay in place, the same size")).changed() {
            state().lock = lock;
            config::update(|c| c.pin_lock = lock);
            moving();
        }
        ui.separator();
        if ui.button(if pin { "Unpin" } else { "Pin now" }).clicked() {
            set(!pin);
            ui.close();
        }
    });
}

/// Whether the window is pinned.
pub fn pinned() -> bool {
    state().pin
}

pub fn set(on: bool) {
    config::update(|c| c.pin = on);
    let mut s = state();
    s.pin = on;
    s.at = None;
    s.settle = 0;
}

#[cfg(test)]
mod tests {
    use super::{Hold, Monitor, Screen, brought_back, hold, monitor_of, on_screens, snapped, work_around};
    use eframe::egui::Pos2;

    fn screen(left: i32, top: i32, w: i32, h: i32, scale: f32) -> Screen {
        Screen { left, top, right: left + w, bottom: top + h, work: [left, top, left + w, top + h - 48], scale }
    }

    /// The room left to windows is the monitor's the window is on, in its screen
    /// points: where two monitors' points overlap (100% beside 150%), the window's own
    /// scale says which.
    #[test]
    fn the_work_area_is_the_monitor_s_the_window_is_on() {
        let (main, big) = (screen(0, 0, 1920, 1080, 1.0), screen(1920, 0, 3840, 2160, 1.5));
        for two in [[main, big], [big, main]] {
            let on_big = work_around(&two, Pos2::new(1500.0, 400.0), 1.5).unwrap();
            assert_eq!((on_big.min, on_big.max), (Pos2::new(1280.0, 0.0), Pos2::new(3840.0, 1408.0)));
            let on_main = work_around(&two, Pos2::new(1500.0, 400.0), 1.0).unwrap();
            assert_eq!((on_main.min, on_main.max), (Pos2::new(0.0, 0.0), Pos2::new(1920.0, 1032.0)));
            assert!(work_around(&two, Pos2::new(-50.0, 100.0), 1.0).is_none());
        }
        assert!(work_around(&[], Pos2::new(100.0, 100.0), 1.0).is_none());
    }

    /// At 100%, screen points are pixels.
    #[test]
    fn a_place_on_a_screen_at_100() {
        let one = [screen(0, 0, 1920, 1080, 1.0)];
        assert!(on_screens(&one, Pos2::new(100.0, 100.0)));
        assert!(on_screens(&one, Pos2::new(1800.0, 1000.0)));
        assert!(!on_screens(&one, Pos2::new(2000.0, 100.0)));
        assert!(!on_screens(&one, Pos2::new(100.0, 1100.0)));
    }

    /// At 150%, a 2560 pixel wide monitor is 1706 points: a place 2000 points in (3000
    /// pixels) is past its edge, though 2000 as pixels would be inside it.
    #[test]
    fn a_place_on_a_screen_at_150() {
        let one = [screen(0, 0, 2560, 1440, 1.5)];
        assert!(on_screens(&one, Pos2::new(1000.0, 500.0)));
        assert!(on_screens(&one, Pos2::new(1600.0, 900.0)));
        assert!(!on_screens(&one, Pos2::new(2000.0, 100.0)));
        assert!(!on_screens(&one, Pos2::new(100.0, 1000.0)));
    }

    /// A monitor to the left of the main one has places below zero, in its own scale.
    #[test]
    fn a_monitor_to_the_left_at_another_scale() {
        let two = [screen(0, 0, 1920, 1080, 1.0), screen(-2560, 0, 2560, 1440, 1.5)];
        assert!(on_screens(&two, Pos2::new(-1000.0, 300.0)));
        assert!(on_screens(&two, Pos2::new(-1700.0, 300.0)));
        assert!(!on_screens(&two, Pos2::new(-2000.0, 300.0)));
        assert!(!on_screens(&two, Pos2::new(-1000.0, -300.0)));
        // Nothing known of the monitors: anywhere is.
        assert!(on_screens(&[], Pos2::new(-9000.0, 9000.0)));
    }

    /// A pin left on a monitor since unplugged doesn't open there: the window opens as
    /// an unpinned one would.
    #[test]
    fn a_pin_on_a_monitor_since_unplugged_is_not_opened_at() {
        let at = Pos2::new(-1000.0, 300.0);
        assert!(on_screens(&[screen(0, 0, 1920, 1080, 1.0), screen(-2560, 0, 2560, 1440, 1.5)], at));
        assert!(!on_screens(&[screen(0, 0, 1920, 1080, 1.0)], at));
    }

    /// The monitors are asked per-monitor v2, else per-monitor; when neither is taken
    /// they aren't asked at all (and anywhere counts as on a screen).
    #[test]
    fn the_monitors_are_asked_only_knowing_each_ones_scale() {
        use super::become_aware;
        let asked = std::cell::RefCell::new(Vec::new());
        let taking = |takes: &'static [isize]| {
            asked.borrow_mut().clear();
            become_aware(|context| {
                asked.borrow_mut().push(context);
                if takes.contains(&context) { 17 } else { 0 }
            })
        };
        assert_eq!(taking(&[-4, -3]), Some(17));
        assert_eq!(*asked.borrow(), [-4]);
        assert_eq!(taking(&[-3]), Some(17));
        assert_eq!(*asked.borrow(), [-4, -3]);
        assert_eq!(taking(&[]), None);
        assert_eq!(*asked.borrow(), [-4, -3]);
    }

    /// A locked pin puts the window back where it was held when something moves it,
    /// unless that place is on no screen now: then Windows moved it to safety, and
    /// where it is becomes the place held.
    #[test]
    fn a_locked_pin_takes_the_rescued_place_instead_of_going_back_off_screen() {
        let (left, main) = (screen(-2560, 0, 2560, 1440, 1.5), screen(0, 0, 1920, 1080, 1.0));
        let (held, rescued) = (Pos2::new(-1000.0, 300.0), Pos2::new(200.0, 150.0));
        assert_eq!(hold(held, Pos2::new(-1000.5, 300.0), &[main, left]), Hold::Stay);
        assert_eq!(hold(held, rescued, &[main, left]), Hold::Back(held));
        assert_eq!(hold(held, rescued, &[main]), Hold::Take);
        // At 150% on the main monitor too: held 2000 points in is off it.
        assert_eq!(hold(Pos2::new(2000.0, 100.0), rescued, &[screen(0, 0, 2560, 1440, 1.5)]), Hold::Take);
    }

    fn named(name: &str, screen: Screen) -> Monitor {
        Monitor { name: name.into(), screen }
    }

    /// Dragged near an edge or into a corner, the overlay stands 14 points off it, in that
    /// monitor's own pixels, the taskbar's room kept clear; anywhere else it is left alone.
    #[test]
    fn the_overlay_is_drawn_to_the_edges_of_the_monitor_it_is_on() {
        let two = [named("main", screen(0, 0, 1920, 1080, 1.0)), named("big", screen(1920, 0, 3840, 2160, 1.5))];
        let size = [340, 76];
        // The four corners of the main one, from a little in and from a little past.
        assert_eq!(snapped(&two, [5, 30], size), [14, 14]);
        assert_eq!(snapped(&two, [-9, -9], size), [14, 14]);
        assert_eq!(snapped(&two, [1555, 25], size), [1920 - 14 - 340, 14]);
        assert_eq!(snapped(&two, [20, 930], size), [14, 1080 - 48 - 14 - 76]);
        // One edge alone, and nowhere near one.
        assert_eq!(snapped(&two, [20, 300], size), [14, 300]);
        assert_eq!(snapped(&two, [400, 300], size), [400, 300]);
        // The middle of the top.
        assert_eq!(snapped(&two, [800, 20], size), [790, 14]);
        // At 150% it is 21 pixels off, and drawn from half as far again.
        let size = [510, 114];
        assert_eq!(snapped(&two, [1960, 40], size), [1920 + 21, 21]);
        assert_eq!(snapped(&two, [5760 - 510 - 60, 2160 - 48 - 114 - 60], size), [5760 - 510 - 21, 2160 - 48 - 114 - 21]);
        for (at, off) in [([1920 + 21 + 42, 700], 21), ([1920 + 21 + 43, 700], 21 + 43)] {
            assert_eq!(snapped(&two, at, size), [1920 + off, 700]);
        }
        // With nothing known of the monitors it is where it is.
        assert_eq!(snapped(&[], [5, 5], size), [5, 5]);
    }

    /// A monitor unplugged with the overlay on it: it comes to the nearest place on one
    /// that is left, whole and clear of the taskbar, and one still on a monitor stays.
    #[test]
    fn an_overlay_on_a_monitor_since_unplugged_comes_back_onto_one_that_is_there() {
        let (main, left) = (named("main", screen(0, 0, 1920, 1080, 1.0)), named("left", screen(-2560, 0, 2560, 1440, 1.5)));
        let size = [340, 76];
        let both = [main.clone(), left];
        assert_eq!(brought_back(&both, [-2000, 1200], size), [-2000, 1200]);
        assert_eq!(monitor_of(&both, [-2000, 1200], size).unwrap().name, "left");
        let one = [main];
        assert_eq!(brought_back(&one, [-2000, 1200], size), [0, 1080 - 48 - 76]);
        assert_eq!(brought_back(&one, [9000, -500], size), [1920 - 340, 0]);
        assert_eq!(brought_back(&one, [700, 500], size), [700, 500]);
        assert_eq!(brought_back(&[], [9000, 9000], size), [9000, 9000]);
        // One larger than the monitor shows its top left.
        assert_eq!(brought_back(&one, [50, 50], [4000, 3000]), [0, 0]);
    }
}
