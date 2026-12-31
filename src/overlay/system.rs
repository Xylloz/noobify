//! What the overlay asks of the system it runs on: where the pointer is and whether Alt is
//! down (asked, never hooked), the monitors, and on Windows its own window's style.

/// Looks at the pointer and at Alt.
pub struct Eyes {
    #[cfg(all(unix, not(target_os = "macos")))]
    x: Option<(x11rb::rust_connection::RustConnection, u32)>,
}

impl Eyes {
    pub fn new() -> Self {
        Eyes {
            #[cfg(all(unix, not(target_os = "macos")))]
            x: x11(),
        }
    }

    /// Whether Alt is down, and where the pointer is in pixels, where the system says.
    #[cfg(windows)]
    pub fn look(&mut self) -> (bool, Option<[i32; 2]>) {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: plain questions; `p` outlives the call it is handed to.
        let (alt, found) = unsafe { (GetAsyncKeyState(i32::from(VK_MENU)) < 0, GetCursorPos(&mut p) != 0) };
        (alt, found.then_some([p.x, p.y]))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn look(&mut self) -> (bool, Option<[i32; 2]>) {
        use x11rb::protocol::xproto::ConnectionExt;
        const MOD1: u16 = 8;
        let seen = self.x.as_ref().and_then(|(conn, root)| conn.query_pointer(*root).ok()?.reply().ok());
        seen.map_or((false, None), |s| (u16::from(s.mask) & MOD1 != 0, s.same_screen.then_some([i32::from(s.root_x), i32::from(s.root_y)])))
    }

    #[cfg(target_os = "macos")]
    pub fn look(&mut self) -> (bool, Option<[i32; 2]>) {
        use std::ffi::c_void;
        #[repr(C)]
        struct Point {
            x: f64,
            y: f64,
        }
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGEventSourceFlagsState(state: i32) -> u64;
            fn CGEventCreate(source: *const c_void) -> *mut c_void;
            fn CGEventGetLocation(event: *const c_void) -> Point;
        }
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFRelease(what: *const c_void);
        }
        /// kCGEventFlagMaskAlternate, and kCGEventSourceStateCombinedSessionState.
        const OPTION: u64 = 0x0008_0000;
        const SESSION: i32 = 0;
        // SAFETY: neither asks for a permission or takes a pointer that is kept; the event
        // is ours, let go of once.
        unsafe {
            let option = CGEventSourceFlagsState(SESSION) & OPTION != 0;
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return (option, None);
            }
            let p = CGEventGetLocation(event);
            CFRelease(event);
            let scale = f64::from(super::scale());
            (option, Some([(p.x * scale) as i32, (p.y * scale) as i32]))
        }
    }
}

/// Whether the pointer and Alt can be seen away from noobify's own windows. (Under Wayland X
/// knows only of its own windows, and says so of nothing.)
pub fn sees() -> bool {
    !cfg!(all(unix, not(target_os = "macos"))) || sees_beside(std::env::var_os("WAYLAND_DISPLAY").as_deref())
}

pub fn sees_beside(wayland: Option<&std::ffi::OsStr>) -> bool {
    wayland.is_none_or(|d| d.is_empty())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn x11() -> Option<(x11rb::rust_connection::RustConnection, u32)> {
    use x11rb::connection::Connection;
    if !sees() {
        return None;
    }
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    Some((conn, root))
}

/// The monitors X has, the main one first, each with the room its panels leave.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn x11_monitors() -> Option<Vec<crate::pin::Monitor>> {
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    if cfg!(test) {
        return None;
    }
    let (conn, root) = x11()?;
    // (What all the panels leave of the whole desktop: X says no more than that.)
    let atom = conn.intern_atom(true, b"_NET_WORKAREA").ok()?.reply().ok()?.atom;
    let room = (atom != 0).then(|| conn.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 4).ok()?.reply().ok()?.value32().map(|v| v.collect::<Vec<u32>>())).flatten();
    let room = room.filter(|v| v.len() == 4 && v[2] > 0 && v[3] > 0).map(|v| [v[0] as i32, v[1] as i32, (v[0] + v[2]) as i32, (v[1] + v[3]) as i32]);
    let mut all = conn.randr_get_monitors(root, true).ok()?.reply().ok()?.monitors;
    all.sort_by_key(|m| !m.primary);
    let monitors = all.iter().map(|m| {
        let whole = [i32::from(m.x), i32::from(m.y), i32::from(m.x) + i32::from(m.width), i32::from(m.y) + i32::from(m.height)];
        let work = room.map_or(whole, |r| [whole[0].max(r[0]), whole[1].max(r[1]), whole[2].min(r[2]), whole[3].min(r[3])]);
        let name = conn.get_atom_name(m.name).ok().and_then(|n| n.reply().ok()).map(|n| String::from_utf8_lossy(&n.name).into_owned()).unwrap_or_default();
        crate::pin::Monitor::new(name, whole, if work[0] < work[2] && work[1] < work[3] { work } else { whole }, super::scale())
    });
    Some(monitors.collect())
}

/// Keeps the overlay's windows as they must be, whatever sets their style: a window library
/// writes the whole style again as it shows a window or moves it to the top, and would take
/// out what it doesn't know of. And takes the system's own shadow and border off them, which
/// it puts round every window without a title: on one that is see-through they are a pale
/// line round nothing.
#[cfg(windows)]
pub mod window {
    use super::super::ghost;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowTextW, LWA_ALPHA, MA_NOACTIVATE, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
        SetWindowLongPtrW, SetWindowPos, WM_MOUSEACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_STYLECHANGING,
    };

    const SUBCLASS_ID: usize = 0x6F76_6572; // "over"

    /// One of the overlay's windows.
    pub struct Own {
        title: &'static str,
        hwnd: AtomicIsize,
        passes: AtomicBool,
        /// It may take the focus (its menu does, to be closed as menus are).
        takes: AtomicBool,
    }

    pub static OVERLAY: Own = Own::new(super::super::TITLE);
    pub static BESIDE: Own = Own::new(super::super::BESIDE);

    // (The numbers the tests go by are Windows' own.)
    const _: () = {
        use windows_sys::Win32::UI::WindowsAndMessaging as w;
        assert!(ghost::WS_EX_TOPMOST == w::WS_EX_TOPMOST && ghost::WS_EX_TRANSPARENT == w::WS_EX_TRANSPARENT);
        assert!(ghost::WS_EX_TOOLWINDOW == w::WS_EX_TOOLWINDOW && ghost::WS_EX_APPWINDOW == w::WS_EX_APPWINDOW);
        assert!(ghost::WS_EX_LAYERED == w::WS_EX_LAYERED && ghost::WS_EX_NOACTIVATE == w::WS_EX_NOACTIVATE);
    };

    /// noobify's own window called `title`, among those of this thread.
    fn find(title: &str) -> Option<HWND> {
        struct Look<'a>(&'a str, HWND);
        unsafe extern "system" fn each(hwnd: HWND, look: LPARAM) -> windows_sys::core::BOOL {
            // SAFETY: `look` is the `Look` handed over below, alive for the whole call.
            let look = unsafe { &mut *(look as *mut Look) };
            let mut name = [0u16; 64];
            // SAFETY: `name` is as long as is said, and outlives the call.
            let n = unsafe { GetWindowTextW(hwnd, name.as_mut_ptr(), name.len() as i32) }.max(0) as usize;
            if String::from_utf16_lossy(&name[..n]) == look.0 {
                look.1 = hwnd;
                return 0;
            }
            1
        }
        let mut look = Look(title, std::ptr::null_mut());
        // SAFETY: only this thread's windows are gone through, within the call.
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), &mut look as *mut Look as LPARAM) };
        (!look.1.is_null()).then_some(look.1)
    }

    impl Own {
        const fn new(title: &'static str) -> Self {
            Own { title, hwnd: AtomicIsize::new(0), passes: AtomicBool::new(false), takes: AtomicBool::new(false) }
        }

        fn style(&self, asked: u32) -> u32 {
            ghost::ex_style(asked, self.passes.load(Ordering::Relaxed), self.takes.load(Ordering::Relaxed))
        }

        /// Each frame of the window's, on the thread it is on: takes it in hand the first
        /// time, and lets clicks through it exactly while `passes`.
        pub fn keep(&'static self, passes: bool, takes: bool) {
            if cfg!(test) {
                return;
            }
            let was = (self.passes.swap(passes, Ordering::Relaxed), self.takes.swap(takes, Ordering::Relaxed));
            let mut hwnd = self.hwnd.load(Ordering::Relaxed) as HWND;
            if hwnd.is_null() {
                let Some(found) = find(self.title) else { return };
                // SAFETY: the window is noobify's own and on this thread; what is handed
                // over is there for as long as the program.
                if unsafe { SetWindowSubclass(found, Some(subclass), SUBCLASS_ID, std::ptr::from_ref(self) as usize) } == 0 {
                    return;
                }
                self.hwnd.store(found as isize, Ordering::Relaxed);
                hwnd = found;
                for (which, what) in [(DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED as u32), (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32), (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE)] {
                    // SAFETY: each of these takes four bytes, read within the call. (Windows
                    // 10 knows the first alone, and draws neither of the others.)
                    unsafe { DwmSetWindowAttribute(hwnd, which as u32, std::ptr::from_ref(&what).cast(), 4) };
                }
            } else if was == (passes, takes) {
                return;
            }
            // SAFETY: noobify's own window; neither its place, its size nor the focus changes.
            unsafe {
                let now = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, self.style(now) as isize);
                if passes {
                    // (A layered window shows nothing until it is told how solid it is.)
                    SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
                }
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
        }
    }

    unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, own: usize) -> LRESULT {
        // SAFETY: `keep` handed over one of the two statics above.
        let own = unsafe { &*(own as *const Own) };
        match msg {
            WM_STYLECHANGING if w as i32 == GWL_EXSTYLE => {
                // SAFETY: Windows hands over a STYLESTRUCT with this message, to be changed.
                let styles = unsafe { &mut *(l as *mut STYLESTRUCT) };
                styles.styleNew = own.style(styles.styleNew);
                0
            }
            // All of the window is its picture: nothing is left at its edge for the system.
            WM_NCCALCSIZE if w != 0 => 0,
            // A click on it never takes the focus from the game.
            WM_MOUSEACTIVATE if !own.takes.load(Ordering::Relaxed) => MA_NOACTIVATE as LRESULT,
            WM_NCDESTROY => {
                own.hwnd.store(0, Ordering::Relaxed);
                // SAFETY: the subclass set in `keep`, on its own thread, as the window goes.
                unsafe {
                    RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
                    DefSubclassProc(hwnd, msg, w, l)
                }
            }
            // SAFETY: passed on as it came.
            _ => unsafe { DefSubclassProc(hwnd, msg, w, l) },
        }
    }
}
