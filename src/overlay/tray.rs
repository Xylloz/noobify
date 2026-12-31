//! noobify in the system tray: the overlay shown or hidden and click-through turned off,
//! always one click away, whatever the overlay is under or lets through. A click on the icon
//! opens the menu; a double-click brings the window forward.
//!
//! Windows: `Shell_NotifyIconW`, on a thread and a window nobody sees of its own, so it
//! answers while everything else is minimized. Linux: a StatusNotifierItem and its menu, over
//! the D-Bus the media controls already use, where the desktop shows such icons. macOS: none
//! in this version; the shortcuts and Settings are the ways there.
//!
//! Never there in a test run.

/// A line of its menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Overlay,
    ClickThrough,
    Open,
    Quit,
}

impl Item {
    pub const ALL: [Item; 4] = [Item::Overlay, Item::ClickThrough, Item::Open, Item::Quit];

    /// Its number in the menu (0 is no line).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn number(self) -> i32 {
        self as i32 + 1
    }

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn numbered(n: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.number() == n)
    }
}

/// The menu as things are: each line, its words, and whether it does anything now.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn menu(shown: bool, ghost: bool) -> [(Item, &'static str, bool); 4] {
    [
        (Item::Overlay, if shown { "Hide Overlay" } else { "Show Overlay" }, true),
        (Item::ClickThrough, "Disable Click-Through", ghost),
        (Item::Open, "Open noobify", true),
        (Item::Quit, "Quit", true),
    ]
}

/// Whether the icon is there, so the window may be put away into it.
static THERE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn there() -> bool {
    THERE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Puts it there, once, but in a test run.
pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if cfg!(any(test, feature = "e2e")) || crate::offscreen() {
        return;
    }
    ONCE.call_once(|| {
        #[cfg(not(target_os = "macos"))]
        let _ = std::thread::Builder::new().name("tray".into()).spawn(|| {
            if let Err(why) = os::run() {
                crate::trace(&format!("tray: none ({why})"));
            }
            THERE.store(false, std::sync::atomic::Ordering::Relaxed);
        });
    });
}

/// What the menu says has changed.
pub fn changed() {
    #[cfg(all(unix, not(target_os = "macos")))]
    os::changed();
}

/// Takes the icon away as noobify closes (Windows would leave it until pointed at).
pub fn closing() {
    #[cfg(windows)]
    os::closing();
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, HICON, ICONINFO, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
        RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
    };
    use windows_sys::w;

    const PRESSED: u32 = WM_APP + 1;
    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    static ICON: AtomicIsize = AtomicIsize::new(0);
    static REMADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    fn icon() -> HICON {
        let icon = crate::theme::icon(crate::theme::pal());
        let mut bgra = icon.rgba;
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let (width, height) = (icon.width as i32, icon.height as i32);
        // (All of the mask is 0: what shows is up to the alpha.)
        let mask = vec![0u8; (icon.width as usize).div_ceil(16) * 2 * icon.height as usize];
        // SAFETY: both bitmaps are as large as they are said to be; the icon keeps copies.
        unsafe {
            let color = CreateBitmap(width, height, 1, 32, bgra.as_ptr().cast());
            let mask = CreateBitmap(width, height, 1, 1, mask.as_ptr().cast());
            let made = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
            DeleteObject(color);
            DeleteObject(mask);
            made
        }
    }

    fn data(hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: a plain struct, all of which may be 0.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        (d.hWnd, d.uID) = (hwnd, 1);
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = PRESSED;
        d.hIcon = ICON.load(Ordering::Relaxed) as HICON;
        for (to, from) in d.szTip.iter_mut().zip("noobify".encode_utf16()) {
            *to = from;
        }
        d
    }

    fn add(hwnd: HWND) {
        // SAFETY: the struct says its own size and outlives the call.
        let there = unsafe { Shell_NotifyIconW(NIM_ADD, &data(hwnd)) } != 0;
        THERE.store(there, Ordering::Relaxed);
    }

    pub fn run() -> Result<(), String> {
        // SAFETY: a window of noobify's own that is never shown, on this thread, which then
        // hears its messages for as long as it is there.
        unsafe {
            let this = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: this, lpszClassName: w!("noobify-tray"), ..std::mem::zeroed() };
            if RegisterClassW(&class) == 0 {
                return Err("no window class".into());
            }
            let hwnd = CreateWindowExW(0, w!("noobify-tray"), w!("noobify tray"), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), this, std::ptr::null());
            if hwnd.is_null() {
                return Err("no window".into());
            }
            // (Explorer started again: its icons are gone, and it says so to every window.)
            REMADE.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
            ICON.store(icon() as isize, Ordering::Relaxed);
            WINDOW.store(hwnd as isize, Ordering::Relaxed);
            add(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
        Ok(())
    }

    fn open(hwnd: HWND) {
        let (shown, ghost) = super::super::now(|k| (k.on, k.click_through));
        // SAFETY: a menu made, shown and let go of here; its words outlive it.
        let picked = unsafe {
            let made = CreatePopupMenu();
            for (item, words, live) in menu(shown, ghost) {
                if item == Item::Open {
                    AppendMenuW(made, MF_SEPARATOR, 0, std::ptr::null());
                }
                let words: Vec<u16> = words.encode_utf16().chain([0]).collect();
                AppendMenuW(made, MF_STRING | if live { 0 } else { MF_GRAYED }, item.number() as usize, words.as_ptr());
            }
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // (Without both of these it stays open when something else is clicked.)
            SetForegroundWindow(hwnd);
            let picked = TrackPopupMenu(made, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, std::ptr::null());
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(made);
            picked
        };
        if let Some(item) = Item::numbered(picked) {
            super::super::from_tray(item);
        }
    }

    unsafe extern "system" fn heard(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            PRESSED => {
                match l as u32 {
                    WM_LBUTTONUP | WM_RBUTTONUP => open(hwnd),
                    WM_LBUTTONDBLCLK => super::super::from_tray(Item::Open),
                    _ => {}
                }
                0
            }
            // SAFETY: the icon added in `add` and made in `run`, let go of once, and the end of this thread's own messages.
            WM_DESTROY => unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                let icon = ICON.swap(0, Ordering::Relaxed) as HICON;
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                PostQuitMessage(0);
                0
            },
            _ => {
                if msg != 0 && msg == REMADE.load(Ordering::Relaxed) {
                    add(hwnd);
                }
                // SAFETY: passed on as it came.
                unsafe { DefWindowProcW(hwnd, msg, w, l) }
            }
        }
    }

    pub fn closing() {
        let hwnd = WINDOW.swap(0, Ordering::Relaxed) as HWND;
        if !hwnd.is_null() {
            // SAFETY: the icon is noobify's own; the window's thread is told to end.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU32, Ordering};
    use zbus::blocking::{Connection, Proxy, connection};
    use zbus::zvariant::{ObjectPath, OwnedValue, StructureBuilder, Value};

    const MENU: &str = "/MenuBar";
    /// Counts the times the menu has changed, and wakes `run` to say so.
    static ROUND: AtomicU32 = AtomicU32::new(1);
    static WAKE: std::sync::Condvar = std::sync::Condvar::new();
    static WAIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Icon;

    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl Icon {
        #[zbus(property)]
        fn category(&self) -> &str {
            "ApplicationStatus"
        }
        #[zbus(property)]
        fn id(&self) -> &str {
            "noobify"
        }
        #[zbus(property)]
        fn title(&self) -> &str {
            "noobify"
        }
        #[zbus(property)]
        fn status(&self) -> &str {
            "Active"
        }
        #[zbus(property)]
        fn icon_name(&self) -> &str {
            ""
        }
        /// As the network has it: alpha first.
        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
            let icon = crate::theme::icon(crate::theme::pal());
            let argb = icon.rgba.chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            vec![(icon.width as i32, icon.height as i32, argb)]
        }
        /// A click opens the menu too.
        #[zbus(property)]
        fn item_is_menu(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn menu(&self) -> ObjectPath<'_> {
            ObjectPath::from_static_str_unchecked(MENU)
        }
        fn activate(&self, _x: i32, _y: i32) {
            super::super::from_tray(Item::Open);
        }
        fn secondary_activate(&self, _x: i32, _y: i32) {}
        fn context_menu(&self, _x: i32, _y: i32) {}
        fn scroll(&self, _by: i32, _way: &str) {}
    }

    struct Menu;
    type Said = HashMap<String, OwnedValue>;

    fn own(v: impl Into<Value<'static>>) -> OwnedValue {
        v.into().try_into().expect("no file is in it")
    }

    fn line(n: i32) -> Said {
        let (shown, ghost) = super::super::now(|k| (k.on, k.click_through));
        match menu(shown, ghost).into_iter().find(|l| l.0.number() == n) {
            Some((_, words, live)) => [("label".to_owned(), own(words)), ("enabled".to_owned(), own(live))].into(),
            None => [("children-display".to_owned(), own("submenu"))].into(),
        }
    }

    #[zbus::interface(name = "com.canonical.dbusmenu")]
    impl Menu {
        #[zbus(property)]
        fn version(&self) -> u32 {
            3
        }
        #[zbus(property)]
        fn status(&self) -> &str {
            "normal"
        }
        #[zbus(property)]
        fn text_direction(&self) -> &str {
            "ltr"
        }
        fn get_layout(&self, parent: i32, _deep: i32, _names: Vec<String>) -> (u32, (i32, Said, Vec<OwnedValue>)) {
            let below = if parent == 0 { Item::ALL.to_vec() } else { Vec::new() };
            let lines = below.into_iter().filter_map(|i| {
                let one = StructureBuilder::new().add_field(i.number()).add_field(line(i.number())).add_field(Vec::<Value>::new()).build().ok()?;
                Value::from(one).try_into().ok()
            });
            (ROUND.load(Ordering::Relaxed), (parent, line(parent), lines.collect()))
        }
        fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Said)> {
            let ids = if ids.is_empty() { Item::ALL.map(Item::number).to_vec() } else { ids };
            ids.into_iter().map(|n| (n, line(n))).collect()
        }
        fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> {
            line(id).remove(name).ok_or_else(|| zbus::fdo::Error::InvalidArgs("nothing of that name".into()))
        }
        fn event(&self, id: i32, what: &str, _data: Value<'_>, _at: u32) {
            if what == "clicked" && let Some(item) = Item::numbered(id) {
                super::super::from_tray(item);
            }
        }
        fn about_to_show(&self, _id: i32) -> bool {
            true
        }
        #[zbus(signal)]
        async fn layout_updated(on: &zbus::object_server::SignalEmitter<'_>, round: u32, parent: i32) -> zbus::Result<()>;
    }

    pub fn run() -> Result<(), String> {
        let said = |e: zbus::Error| e.to_string();
        let bus: Connection = connection::Builder::session().and_then(|b| b.serve_at("/StatusNotifierItem", Icon)).and_then(|b| b.serve_at(MENU, Menu)).and_then(|b| b.build()).map_err(said)?;
        let us = bus.unique_name().map(|n| n.to_string()).unwrap_or_default();
        let watcher = Proxy::new(&bus, "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.kde.StatusNotifierWatcher").map_err(said)?;
        let mut told = 0;
        loop {
            // (A panel started later, or again, is asked again.)
            let there = watcher.get_property::<bool>("IsStatusNotifierHostRegistered").unwrap_or(false);
            if there != super::there() {
                let taken = there && watcher.call_method("RegisterStatusNotifierItem", &(us.as_str(),)).is_ok();
                THERE.store(taken, Ordering::Relaxed);
            }
            let round = ROUND.load(Ordering::Relaxed);
            if there && round != told {
                told = round;
                let _ = bus.emit_signal(None::<&str>, MENU, "com.canonical.dbusmenu", "LayoutUpdated", &(round, 0i32));
            }
            let lock = WAIT.lock().unwrap_or_else(|e| e.into_inner());
            if ROUND.load(Ordering::Relaxed) == told || !there {
                let _ = WAKE.wait_timeout(lock, std::time::Duration::from_secs(20));
            }
        }
    }

    pub fn changed() {
        let _held = WAIT.lock().unwrap_or_else(|e| e.into_inner());
        ROUND.fetch_add(1, Ordering::Relaxed);
        WAKE.notify_all();
    }
}
