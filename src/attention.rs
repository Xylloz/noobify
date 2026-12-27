//! Asking for the listener's eye when something waits on them (a friend asking to
//! listen along) while noobify isn't the window they're in: its taskbar button
//! flashes. The window is never brought forward nor given the keyboard.

use std::sync::Mutex;

/// noobify's window, once it is open.
static WINDOW: Mutex<Option<isize>> = Mutex::new(None);

/// The window to flash.
pub fn attach(window: &impl raw_window_handle::HasWindowHandle) {
    if let Ok(raw_window_handle::RawWindowHandle::Win32(h)) = window.window_handle().map(|h| h.as_raw()) {
        *WINDOW.lock().unwrap() = Some(h.hwnd.get());
    }
}

/// Flashes noobify's taskbar button until the listener comes to it, unless it is the
/// window they're in already. Never in a test run, which stays out of the way.
pub fn flash() {
    if crate::offscreen() {
        return;
    }
    let Some(hwnd) = *WINDOW.lock().unwrap() else { return };
    flash_window(hwnd);
}

/// Whether noobify's window is out where it can be seen: open, and neither minimized
/// nor hidden. (Read from any thread: Windows is asked, not the window's last frame,
/// which a minimized window may not draw.)
pub fn in_sight() -> bool {
    WINDOW.lock().unwrap().is_some_and(shown)
}

#[cfg(windows)]
fn shown(hwnd: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    // SAFETY: questions about noobify's own window; a window gone answers false.
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

#[cfg(not(windows))]
fn shown(_hwnd: isize) -> bool {
    false
}

#[cfg(windows)]
fn flash_window(hwnd: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetForegroundWindow};
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    // SAFETY: plain calls on noobify's own window, open while it runs; the info is
    // passed with its size and outlives the call.
    unsafe {
        if GetForegroundWindow() == hwnd {
            return;
        }
        let info = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 0, dwTimeout: 0 };
        FlashWindowEx(&info);
    }
}

#[cfg(not(windows))]
fn flash_window(_hwnd: isize) {}
