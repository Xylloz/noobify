//! Pinning the window: the pin in the top bar (and on the mini player) keeps noobify
//! over other windows and holds it where it is, the same size, until it is unpinned.
//! What pinning does can be narrowed from the pin's right-click menu: only staying on
//! top, or only staying put. A pinned window comes back pinned, in the same place.
//!
//! While locked, the window can't be dragged, resized or maximised from noobify, and
//! if anything else moves it (Windows' snapping keys, say) it goes back.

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
    /// shortly after noobify itself moves the window (into or out of the mini player).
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
struct Screen {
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
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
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
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let (mut x, mut y) = (0u32, 0u32);
        if unsafe { GetMonitorInfoW(m, &mut info) } != 0 && unsafe { dpi(m, EFFECTIVE, &mut x, &mut y) } >= 0 && x > 0 {
            let (r, w) = (info.rcMonitor, info.rcWork);
            out.push(Screen { left: r.left, top: r.top, right: r.right, bottom: r.bottom, work: [w.left, w.top, w.right, w.bottom], scale: x as f32 / 96.0 });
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

/// noobify is about to move the window itself: the place held is taken again once it
/// has settled.
pub fn moving() {
    let mut s = state();
    s.at = None;
    s.settle = 20;
}

/// Each frame: keeps the window's level, and a locked window where it was pinned.
pub fn keep(ctx: &Context, mini: bool) {
    let mut s = state();
    // (The mini player always stays on top.)
    let top = mini || (s.pin && s.top);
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
        // (The full window's place is the one it opens at next time.)
        if !mini {
            config::update(|c| c.pin_at = Some([now.x, now.y]));
        }
    }
}

/// The pin, in `rect`: click to pin or unpin, right-click for what pinning does.
pub fn button(ui: &Ui, rect: egui::Rect, mini: bool) {
    let p = crate::theme::pal();
    let (pin, top, lock) = {
        let s = state();
        (s.pin, s.top, s.lock)
    };
    let hint = match (pin, mini) {
        (true, _) => "Unpin (right-click for options)",
        (false, true) => "Pin in place (right-click for options)",
        (false, false) => "Pin: stay on top and in place (right-click for options)",
    };
    // The pin stands upright when pinned, leans when not.
    let glyph = "\u{f08d}";
    let resp = crate::views::ctl_at(ui, rect, "pin", glyph, if mini { 12.0 } else { 13.0 }, if pin { p.accent } else { p.dim }, hint);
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
    use super::{Hold, Screen, hold, on_screens, work_around};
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
}
