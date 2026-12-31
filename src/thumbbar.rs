//! Play buttons under noobify's preview in the taskbar (the thumbnail that shows when
//! the pointer rests on noobify's taskbar button): Previous, Play or Pause, Next, as
//! Spotify has. Windows' `ITaskbarList3` thumbnail toolbar; a click comes back to the
//! window as `WM_COMMAND`, which a subclass of noobify's window picks up.
//!
//! Independent of Settings → Shortcuts → Media keys: these are buttons on noobify's
//! own window, not a hold on the keyboard. Never made in a test run or `--offscreen`.

#![cfg_attr(not(windows), allow(dead_code))]

const ID_PREV: u32 = 1001;
const ID_PLAY_PAUSE: u32 = 1002;
const ID_NEXT: u32 = 1003;

/// The glyphs drawn on the buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum IconKind {
    Prev,
    Play,
    Pause,
    Next,
}

impl IconKind {
    const ALL: [IconKind; 4] = [IconKind::Prev, IconKind::Play, IconKind::Pause, IconKind::Next];

    fn index(self) -> usize {
        self as usize
    }
}

/// What the buttons show: whether there is a song, and whether it is playing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct ThumbState {
    has_track: bool,
    playing: bool,
}

/// One button as Windows is told it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ButtonSpec {
    id: u32,
    icon: IconKind,
    tip: &'static str,
    enabled: bool,
}

impl ThumbState {
    /// The three buttons, left to right. Without a song they are greyed out.
    fn buttons(self) -> [ButtonSpec; 3] {
        let enabled = self.has_track;
        let (icon, tip) = if self.has_track && self.playing { (IconKind::Pause, "Pause") } else { (IconKind::Play, "Play") };
        [
            ButtonSpec { id: ID_PREV, icon: IconKind::Prev, tip: "Previous", enabled },
            ButtonSpec { id: ID_PLAY_PAUSE, icon, tip, enabled },
            ButtonSpec { id: ID_NEXT, icon: IconKind::Next, tip: "Next", enabled },
        ]
    }

    /// Whether Windows must be told again: only when what it shows would change.
    fn needs_push(last: Option<ThumbState>, now: ThumbState) -> bool {
        last != Some(now)
    }
}

/// A tooltip for `THUMBBUTTON::szTip`: at most 259 UTF-16 units and always ended by a
/// NUL, cut before a surrogate pair rather than through it.
fn encode_tip(s: &str) -> [u16; 260] {
    let mut out = [0u16; 260];
    let mut n = 0;
    for unit in s.encode_utf16() {
        if n == 259 {
            break;
        }
        out[n] = unit;
        n += 1;
    }
    // A high surrogate left last lost its partner to the cut.
    if n == 259 && (0xD800..0xDC00).contains(&out[258]) && s.encode_utf16().count() > 259 {
        out[258] = 0;
    }
    out
}

/// A glyph as `size`×`size` BGRA pixels, top row first, near-white on transparent,
/// straight (not premultiplied) alpha as icons take it. Drawn on a 24-unit grid,
/// each pixel sampled 4×4 times for smooth edges.
fn icon_pixels(kind: IconKind, size: usize) -> Vec<u8> {
    let size = size.max(1);
    let scale = 24.0 / size as f32;
    let tri = |a: (f32, f32), b: (f32, f32), c: (f32, f32), x: f32, y: f32| {
        let edge = |p: (f32, f32), q: (f32, f32)| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
        let (d1, d2, d3) = (edge(a, b), edge(b, c), edge(c, a));
        (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0) || (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0)
    };
    // A rectangle with corners rounded by r.
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32, x: f32, y: f32| {
        if x < x0 || x > x1 || y < y0 || y > y1 {
            return false;
        }
        let cx = x.clamp(x0 + r, x1 - r);
        let cy = y.clamp(y0 + r, y1 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    let inside = |x: f32, y: f32| match kind {
        // Shifted right of the box's middle so the triangle's weight sits centred.
        IconKind::Play => tri((8.5, 5.0), (8.5, 19.0), (19.5, 12.0), x, y),
        IconKind::Pause => rect(6.5, 5.0, 10.5, 19.0, 1.0, x, y) || rect(13.5, 5.0, 17.5, 19.0, 1.0, x, y),
        IconKind::Next => tri((5.0, 6.0), (5.0, 18.0), (15.0, 12.0), x, y) || rect(15.5, 6.0, 18.5, 18.0, 0.75, x, y),
        IconKind::Prev => tri((19.0, 6.0), (19.0, 18.0), (9.0, 12.0), x, y) || rect(5.5, 6.0, 8.5, 18.0, 0.75, x, y),
    };
    const SUB: usize = 4;
    let mut out = vec![0u8; size * size * 4];
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = (px as f32 + (sx as f32 + 0.5) / SUB as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SUB as f32) * scale;
                    hits += inside(x, y) as u32;
                }
            }
            if hits > 0 {
                let at = (py * size + px) * 4;
                out[at..at + 4].copy_from_slice(&[245, 245, 245, (hits * 255 / (SUB * SUB) as u32) as u8]);
            }
        }
    }
    out
}

#[cfg(windows)]
pub use win::ThumbBar;

#[cfg(windows)]
mod win {
    use super::*;
    use std::cell::Cell;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON, ICONINFO, MSGFLT_ALLOW, RegisterWindowMessageW, SM_CXSMICON, WM_COMMAND, WM_ENDSESSION, WM_NCDESTROY,
    };
    use windows_sys::core::GUID;

    // (windows-sys is built without its COM part; these are all that's needed.)
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoCreateInstance(clsid: *const GUID, outer: *mut c_void, context: u32, iid: *const GUID, out: *mut *mut c_void) -> i32;
        fn CoInitializeEx(reserved: *const c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }
    const CLSCTX_INPROC_SERVER: u32 = 0x1;
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const CO_E_NOTINITIALIZED: i32 = 0x800401F0u32 as i32;
    const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56FDF344_FD6D_11D0_958A_006097C9A090);
    const IID_ITASKBAR_LIST3: GUID = GUID::from_u128(0xEA1AFB91_9E28_4B86_90E9_9E9F8A5EEFAF);
    /// Tells this subclass apart from any other on the window.
    const SUBCLASS_ID: usize = 0x6E6F_6F62; // "noob"

    type Com = *mut *const Vtbl;
    type Buttons = unsafe extern "system" fn(Com, HWND, u32, *const THUMBBUTTON) -> i32;

    /// `ITaskbarList3`'s methods in shobjidl_core.h's order (as windows-0.61's
    /// `ITaskbarList3_Vtbl`): IUnknown 0–2, ITaskbarList 3–7, ITaskbarList2 8,
    /// ITaskbarList3 from 9. Only the slots used are typed.
    #[repr(C)]
    struct Vtbl {
        _query_interface: usize,
        _add_ref: usize,
        release: unsafe extern "system" fn(Com) -> u32,
        hr_init: unsafe extern "system" fn(Com) -> i32,
        /// AddTab, DeleteTab, ActivateTab, SetActiveAlt, MarkFullscreenWindow,
        /// SetProgressValue, SetProgressState, RegisterTab, UnregisterTab,
        /// SetTabOrder, SetTabActive.
        _between: [usize; 11],
        thumb_bar_add_buttons: Buttons,
        thumb_bar_update_buttons: Buttons,
    }
    const _: () = assert!(std::mem::offset_of!(Vtbl, hr_init) == 3 * size_of::<usize>());
    const _: () = assert!(std::mem::offset_of!(Vtbl, thumb_bar_add_buttons) == 15 * size_of::<usize>());
    const _: () = assert!(std::mem::offset_of!(Vtbl, thumb_bar_update_buttons) == 16 * size_of::<usize>());

    /// What the window's subclass shares with `ThumbBar`. Both run on the UI thread;
    /// a COM call may let the window's messages in meanwhile (an STA pumps them), so
    /// everything is in `Cell`s and nothing is borrowed across a call.
    struct Inner {
        hwnd: HWND,
        created_msg: u32,
        list: Cell<Com>,
        icons: Cell<[HICON; 4]>,
        added: Cell<bool>,
        /// What Windows was last told, and what it should show.
        shown: Cell<Option<ThumbState>>,
        want: Cell<ThumbState>,
        /// The subclass is installed (until the window is destroyed or this dropped).
        hooked: Cell<bool>,
        /// A COM call is under way; "TaskbarButtonCreated" waits for it to end.
        busy: Cell<bool>,
        recreate: Cell<bool>,
        /// The window got WM_NCDESTROY: nothing more is asked of Windows, and what
        /// is held is given back as soon as no COM call is under way.
        destroyed: Cell<bool>,
    }

    pub struct ThumbBar {
        inner: *mut Inner,
        /// This made COM start on the thread, so it ends it.
        com_started: bool,
    }

    impl ThumbBar {
        /// The buttons for noobify's window. None in a test run or offscreen, or if
        /// Windows won't give a taskbar list.
        pub fn new(frame: &eframe::Frame) -> Option<Self> {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if cfg!(test) || crate::offscreen() {
                return None;
            }
            let RawWindowHandle::Win32(handle) = frame.window_handle().ok()?.as_raw() else { return None };
            let hwnd = handle.hwnd.get() as HWND;
            let (list, com_started) = create_list()?;
            let mut bar = ThumbBar { inner: std::ptr::null_mut(), com_started };
            let created_name: Vec<u16> = "TaskbarButtonCreated".encode_utf16().chain([0]).collect();
            // SAFETY: a NUL-terminated string that outlives the call.
            let created_msg = unsafe { RegisterWindowMessageW(created_name.as_ptr()) };
            let inner = Box::new(Inner {
                hwnd,
                created_msg,
                list: Cell::new(list),
                icons: Cell::new([std::ptr::null_mut(); 4]),
                added: Cell::new(false),
                shown: Cell::new(None),
                want: Cell::new(ThumbState::default()),
                hooked: Cell::new(false),
                busy: Cell::new(false),
                recreate: Cell::new(false),
                destroyed: Cell::new(false),
            });
            bar.inner = Box::into_raw(inner);
            // (From here `bar`'s Drop releases whatever was made.)
            let inner = bar.inner();
            let size = (unsafe { GetSystemMetrics(SM_CXSMICON) }).clamp(16, 32) as usize;
            let mut icons = [std::ptr::null_mut(); 4];
            for kind in IconKind::ALL {
                icons[kind.index()] = make_icon(&icon_pixels(kind, size), size);
            }
            inner.icons.set(icons);
            if icons.iter().any(|i| i.is_null()) {
                return None;
            }
            // SAFETY: the window is noobify's, alive on this thread; the data pointer is
            // the boxed Inner, freed only after the subclass is removed (Drop) or once
            // the window is gone (WM_NCDESTROY removes it first).
            if unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, bar.inner as usize) } == 0 {
                return None;
            }
            inner.hooked.set(true);
            // Should noobify run raised, Explorer's messages still get through.
            // SAFETY: the window is ours; the last argument may be null.
            unsafe {
                if created_msg != 0 {
                    ChangeWindowMessageFilterEx(hwnd, created_msg, MSGFLT_ALLOW, std::ptr::null_mut());
                }
                ChangeWindowMessageFilterEx(hwnd, WM_COMMAND, MSGFLT_ALLOW, std::ptr::null_mut());
            }
            // The taskbar button may already exist ("TaskbarButtonCreated" came before
            // this): add the buttons now; if it doesn't, they're added when it does.
            inner.add();
            Some(bar)
        }

        fn inner(&self) -> &Inner {
            // SAFETY: set in `new` before any use, freed only in Drop.
            unsafe { &*self.inner }
        }

        /// Each frame: tells Windows only when a song starts or ends or play turns to
        /// pause; otherwise no call at all.
        pub fn sync(&mut self, has_track: bool, playing: bool) {
            let inner = self.inner();
            if inner.destroyed.get() {
                return;
            }
            let now = ThumbState { has_track, playing };
            inner.want.set(now);
            if inner.added.get() && ThumbState::needs_push(inner.shown.get(), now) {
                // (Marked shown first: should this fail, Explorer restarted and its
                // "TaskbarButtonCreated" will add them again, with the latest state.)
                inner.shown.set(Some(now));
                inner.call(|vt| vt.thumb_bar_update_buttons);
                inner.drain();
            }
        }
    }

    impl Drop for ThumbBar {
        fn drop(&mut self) {
            if self.inner.is_null() {
                return;
            }
            let inner = self.inner();
            if inner.hooked.replace(false) {
                // SAFETY: removes the subclass installed in `new`, on its thread.
                unsafe { RemoveWindowSubclass(inner.hwnd, Some(subclass), SUBCLASS_ID) };
            }
            inner.release();
            // SAFETY: nothing refers to it any more: the subclass is gone.
            drop(unsafe { Box::from_raw(self.inner) });
            if self.com_started {
                // SAFETY: balances the CoInitializeEx in `create_list`, on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    impl Inner {
        /// Calls one of the button methods with the buttons for `want`. True if it
        /// worked. Only the call: a "TaskbarButtonCreated" that came in meanwhile is
        /// left in `recreate` for the caller to `drain`.
        fn call(&self, method: impl Fn(&Vtbl) -> Buttons) -> bool {
            let list = self.list.get();
            if list.is_null() || self.busy.get() || self.destroyed.get() {
                return false;
            }
            let icons = self.icons.get();
            let buttons = self.want.get().buttons().map(|b| THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: b.id,
                iBitmap: 0,
                hIcon: icons[b.icon.index()],
                szTip: encode_tip(b.tip),
                dwFlags: if b.enabled { THBF_ENABLED } else { THBF_DISABLED },
            });
            self.busy.set(true);
            // SAFETY: `list` and the icons stay alive while busy (neither
            // `on_button_created` nor WM_NCDESTROY gives them back then); three buttons
            // in an array that outlives the call.
            let hr = unsafe { method(&**list)(list, self.hwnd, buttons.len() as u32, buttons.as_ptr()) };
            self.busy.set(false);
            if self.destroyed.get() {
                // (The window went away during the call; its release waited for this.)
                self.release();
                return false;
            }
            hr >= 0
        }

        /// Adds the buttons to the taskbar button; once added, Windows takes only updates.
        fn add(&self) {
            self.add_once();
            self.drain();
        }

        fn add_once(&self) {
            let want = self.want.get();
            let mut done = self.call(|vt| vt.thumb_bar_add_buttons);
            // (Already added, as when "TaskbarButtonCreated" comes after the add in
            // `new`: then they only need updating. Not if a newer button took over.)
            if !done && !self.recreate.get() && !self.destroyed.get() {
                done = self.call(|vt| vt.thumb_bar_update_buttons);
            }
            if done && !self.recreate.get() {
                self.added.set(true);
                self.shown.set(Some(want));
            }
        }

        /// Explorer made noobify's taskbar button (at start, or after it restarted):
        /// a fresh taskbar list, and the buttons again. During a COM call it waits
        /// for that call to end.
        fn on_button_created(&self) {
            if self.destroyed.get() {
                return;
            }
            self.recreate.set(true);
            if !self.busy.get() {
                self.drain();
            }
        }

        /// Handles each "TaskbarButtonCreated" left waiting, one after another (never
        /// nested, however many come).
        fn drain(&self) {
            while !self.busy.get() && !self.destroyed.get() && self.recreate.replace(false) {
                self.release_list();
                self.added.set(false);
                self.shown.set(None);
                // (Busy here too: making the list may let messages in.)
                self.busy.set(true);
                let made = new_list();
                self.busy.set(false);
                if self.destroyed.get() {
                    if let Ok(list) = made {
                        // SAFETY: the reference just made, given back unused.
                        unsafe { ((**list).release)(list) };
                    }
                    self.release();
                    return;
                }
                if let Ok(list) = made {
                    self.list.set(list);
                    self.add_once();
                }
            }
        }

        fn release_list(&self) {
            let list = self.list.replace(std::ptr::null_mut());
            if !list.is_null() {
                // SAFETY: the one reference this holds, given up once.
                unsafe { ((**list).release)(list) };
            }
        }

        /// Gives back the taskbar list and the icons; the buttons go with the window.
        fn release(&self) {
            self.release_list();
            for icon in self.icons.replace([std::ptr::null_mut(); 4]) {
                if !icon.is_null() {
                    // SAFETY: made by CreateIconIndirect here, destroyed once.
                    unsafe { DestroyIcon(icon) };
                }
            }
            self.added.set(false);
        }
    }

    /// An ITaskbarList3, ready (HrInit done), and whether COM had to be started for it.
    fn create_list() -> Option<(Com, bool)> {
        match new_list() {
            Ok(list) => Some((list, false)),
            // (winit starts COM on the UI thread for drag and drop; should it not have,
            // start it here as an STA, and end it on Drop.)
            Err(CO_E_NOTINITIALIZED) => {
                // SAFETY: the reserved pointer must be null, and is.
                let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
                if hr != 0 && hr != 1 {
                    return None;
                }
                match new_list() {
                    Ok(list) => Some((list, true)),
                    Err(_) => {
                        // SAFETY: balances the CoInitializeEx just above.
                        unsafe { CoUninitialize() };
                        None
                    }
                }
            }
            Err(_) => None,
        }
    }

    /// A fresh ITaskbarList3 with HrInit done, or the failing HRESULT.
    fn new_list() -> Result<Com, i32> {
        let mut out: *mut c_void = std::ptr::null_mut();
        // SAFETY: GUIDs and the out pointer outlive the call.
        let hr = unsafe { CoCreateInstance(&CLSID_TASKBAR_LIST, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_ITASKBAR_LIST3, &mut out) };
        if hr < 0 || out.is_null() {
            return Err(hr.min(-1));
        }
        let list = out as Com;
        // SAFETY: a live ITaskbarList3 just made; HrInit must come before the rest.
        let hr = unsafe { ((**list).hr_init)(list) };
        if hr < 0 {
            // SAFETY: the reference just made, given back.
            unsafe { ((**list).release)(list) };
            return Err(hr);
        }
        Ok(list)
    }

    /// An HICON from `size`×`size` BGRA pixels (straight alpha), or null.
    fn make_icon(pixels: &[u8], size: usize) -> HICON {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            // Negative: the top row first, as `icon_pixels` lays them out.
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let info = BITMAPINFO { bmiHeader: header, bmiColors: [Default::default()] };
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: a valid 32-bit header; a null DC is allowed with DIB_RGB_COLORS.
        let color = unsafe { CreateDIBSection(std::ptr::null_mut(), &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0) };
        if color.is_null() || bits.is_null() {
            if !color.is_null() {
                // SAFETY: made just above, not used.
                unsafe { DeleteObject(color) };
            }
            return std::ptr::null_mut();
        }
        // SAFETY: the section holds size*size 32-bit pixels, as many as `pixels` has.
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, size * size * 4) };
        // An all-clear mask (rows padded to 16 bits): the colour bitmap's alpha decides.
        let mask_bits = vec![0u8; size.div_ceil(16) * 2 * size];
        // SAFETY: a 1-bit bitmap of size*size from a buffer that large.
        let mask = unsafe { CreateBitmap(size as i32, size as i32, 1, 1, mask_bits.as_ptr() as *const c_void) };
        let icon = if mask.is_null() {
            std::ptr::null_mut()
        } else {
            let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
            // SAFETY: both bitmaps are valid; the icon copies them.
            unsafe { CreateIconIndirect(&ii) }
        };
        // SAFETY: the icon has its own copies; these were made above.
        unsafe {
            DeleteObject(color);
            if !mask.is_null() {
                DeleteObject(mask);
            }
        }
        icon
    }

    /// noobify's window procedure, ahead of winit's: the buttons' clicks, Explorer
    /// making the taskbar button, Windows shutting down, and the window going away. Everything else passes.
    unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, data: usize) -> LRESULT {
        // SAFETY: `data` is the boxed Inner, alive while the subclass is installed.
        let inner = unsafe { &*(data as *const Inner) };
        if msg == WM_COMMAND && (wparam >> 16) & 0xFFFF == THBN_CLICKED as usize {
            let handled = match (wparam & 0xFFFF) as u32 {
                ID_PREV => {
                    crate::player::drive(|p| p.prev());
                    true
                }
                ID_PLAY_PAUSE => {
                    crate::player::drive(|p| p.toggle());
                    true
                }
                ID_NEXT => {
                    crate::player::drive(|p| p.next());
                    true
                }
                _ => false,
            };
            if handled {
                return 0;
            }
        } else if msg == inner.created_msg && msg != 0 {
            inner.on_button_created();
        } else if msg == WM_ENDSESSION && wparam != 0 {
            // (Windows shuts down or signs out, and ends noobify right after this.)
            crate::crash::ended();
        } else if msg == WM_NCDESTROY {
            inner.destroyed.set(true);
            inner.recreate.set(false);
            if inner.hooked.replace(false) {
                // SAFETY: removing this very subclass while handling its last message
                // is allowed; DefSubclassProc below still reaches the next procedure.
                unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID) };
            }
            // (During a COM call the list and icons are in use: that call releases
            // them when it returns.)
            if !inner.busy.get() {
                inner.release();
            }
        }
        // SAFETY: the arguments this procedure was given.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(not(windows))]
pub struct ThumbBar;

#[cfg(not(windows))]
impl ThumbBar {
    pub fn new(_frame: &eframe::Frame) -> Option<Self> {
        None
    }

    pub fn sync(&mut self, _has_track: bool, _playing: bool) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_drawn_at_every_size_and_differ() {
        for size in [16, 24, 32] {
            let px: Vec<Vec<u8>> = IconKind::ALL.iter().map(|&k| icon_pixels(k, size)).collect();
            for (k, p) in IconKind::ALL.iter().zip(&px) {
                assert_eq!(p.len(), size * size * 4, "{k:?} at {size}");
                let opaque = p.chunks(4).filter(|c| c[3] > 0).count();
                assert!(opaque > size * size / 10 && opaque < size * size * 3 / 4, "{k:?} at {size}: {opaque} pixels drawn");
                // Edges are smoothed: some pixels part covered.
                assert!(p.chunks(4).any(|c| c[3] > 0 && c[3] < 255), "{k:?} at {size} has no soft edge");
                assert!(p.chunks(4).filter(|c| c[3] > 0).all(|c| c[..3] == [245, 245, 245]));
            }
            assert_ne!(px[IconKind::Play.index()], px[IconKind::Pause.index()]);
            assert_ne!(px[IconKind::Prev.index()], px[IconKind::Next.index()]);
        }
        // Odd sizes don't panic either.
        for size in [0, 1, 7, 20, 31] {
            for k in IconKind::ALL {
                assert_eq!(icon_pixels(k, size).len(), size.max(1) * size.max(1) * 4);
            }
        }
    }

    #[test]
    fn tips_are_nul_ended_and_cut_safely() {
        let t = encode_tip("Pause");
        assert_eq!(&t[..6], &[80, 97, 117, 115, 101, 0]);
        assert_eq!(encode_tip("")[0], 0);
        let long = encode_tip(&"a".repeat(1000));
        assert_eq!(long[258], 'a' as u16);
        assert_eq!(long[259], 0);
        // 258 units, then a pair that would straddle the cut: the pair goes whole.
        let s = format!("{}😀tail", "a".repeat(258));
        let t = encode_tip(&s);
        assert_eq!(t[257], 'a' as u16);
        assert_eq!(t[258], 0);
        assert_eq!(t[259], 0);
        // A pair that fits stays.
        let s = format!("{}😀", "a".repeat(257));
        let t = encode_tip(&s);
        assert_eq!(String::from_utf16(&t[..259]).unwrap(), s);
        // Only pairs, a cut on any boundary.
        let t = encode_tip(&"😀".repeat(200));
        let end = t.iter().position(|&u| u == 0).unwrap();
        assert!(String::from_utf16(&t[..end]).is_ok());
    }

    #[test]
    fn state_picks_buttons_and_pushes_only_on_change() {
        let none = ThumbState { has_track: false, playing: false };
        let paused = ThumbState { has_track: true, playing: false };
        let playing = ThumbState { has_track: true, playing: true };
        let b = none.buttons();
        assert!(b.iter().all(|b| !b.enabled));
        assert_eq!((b[1].icon, b[1].tip), (IconKind::Play, "Play"));
        let b = paused.buttons();
        assert!(b.iter().all(|b| b.enabled));
        assert_eq!((b[1].icon, b[1].tip), (IconKind::Play, "Play"));
        let b = playing.buttons();
        assert!(b.iter().all(|b| b.enabled));
        assert_eq!((b[1].icon, b[1].tip), (IconKind::Pause, "Pause"));
        for s in [none, paused, playing] {
            let b = s.buttons();
            assert_eq!(b.map(|b| b.id), [ID_PREV, ID_PLAY_PAUSE, ID_NEXT]);
            assert_eq!((b[0].icon, b[0].tip, b[2].icon, b[2].tip), (IconKind::Prev, "Previous", IconKind::Next, "Next"));
            assert!(ThumbState::needs_push(None, s));
            assert!(!ThumbState::needs_push(Some(s), s));
        }
        assert!(ThumbState::needs_push(Some(paused), playing));
        assert!(ThumbState::needs_push(Some(playing), none));
    }
}
