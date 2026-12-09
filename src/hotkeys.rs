//! The shortcuts that work anywhere (`keys::GLOBAL`), on macOS and Linux. (Windows'
//! are in `player::hotkeys`, with the media keys it holds there; here the media keys
//! come through the system's media panel, see `panel`.)
//!
//! macOS: Carbon's hot keys, which ask the person for nothing (no Accessibility or
//! Input Monitoring permission) and are heard through the app's own event loop.
//!
//! Linux: key grabs on the X11 root window, on a connection and a thread of their own.
//! Without an X display (a Wayland session with no XWayland, a console) there is nothing
//! to grab on: the shortcuts do nothing, Settings say why, and everything else carries
//! on. Under Wayland with XWayland the grabs only hear keys pressed while an X11 app is
//! in front, which Settings say too.
//!
//! Either way a key another program already holds is said to be taken, as on Windows.

use crate::keys::{Anywhere, Combo};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Why the shortcuts can't work here, or only partly, for Settings to say.
static WHY_NOT: Mutex<Option<&'static str>> = Mutex::new(None);

pub fn why_not() -> Option<&'static str> {
    *WHY_NOT.lock().unwrap_or_else(|e| e.into_inner())
}

fn say(why: Option<&'static str>) {
    *WHY_NOT.lock().unwrap_or_else(|e| e.into_inner()) = why;
}

/// Counts every time the keys are to be taken again, which ends a key's repeating.
static ROUND: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Which press of a shortcut that goes on while held is down now (macOS, where the
/// system says a key went down once and noobify does the repeating): each press has a
/// number no other press ever has, so the repeating a press began ends with that
/// press, and never takes a later press of the same key for its own.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
struct Presses {
    /// Every press so far.
    count: AtomicU64,
    /// The press down now, as `press` gave it: its number above the key's 32 bits. 0: none.
    down: AtomicU64,
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
impl Presses {
    const fn new() -> Self {
        Self { count: AtomicU64::new(0), down: AtomicU64::new(0) }
    }

    /// `key` went down: this press, for `held` to be asked about. Never 0.
    fn press(&self, key: u32) -> u64 {
        let press = (self.count.fetch_add(1, Ordering::Relaxed) + 1) << 32 | key as u64;
        self.down.store(press, Ordering::Relaxed);
        press
    }

    /// `key` came up: its press is over, if it is the one down. (Another key's coming
    /// up ends nothing.)
    fn release(&self, key: u32) {
        let down = self.down.load(Ordering::Relaxed);
        if down != 0 && down as u32 == key {
            // (Another press since is not this one's to end.)
            let _ = self.down.compare_exchange(down, 0, Ordering::Relaxed, Ordering::Relaxed);
        }
    }

    /// No key is down any more (the keys are being taken again).
    fn clear(&self) {
        self.down.store(0, Ordering::Relaxed);
    }

    /// Whether `press` is still the one down.
    fn held(&self, press: u64) -> bool {
        self.down.load(Ordering::Relaxed) == press
    }
}

/// Starts holding the keys (once), as Settings say.
pub fn start() {
    if !STARTED.swap(true, Ordering::Relaxed) {
        os::start();
    }
}

/// Settings changed which keys are held, or wait for new ones: take them again.
pub fn retake() {
    ROUND.fetch_add(1, Ordering::Relaxed);
    if STARTED.load(Ordering::Relaxed) {
        os::retake();
    }
}

/// The key a shortcut's Windows virtual-key code (`Combo::vk`, as the settings keep
/// it on every system) is on X11: its keysym.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn keysym(vk: u16) -> Option<u32> {
    Some(match vk {
        0x08 => 0xFF08,
        0x09 => 0xFF09,
        0x0D => 0xFF0D,
        0x1B => 0xFF1B,
        0x20 => 0x20,
        0x21 => 0xFF55,
        0x22 => 0xFF56,
        0x23 => 0xFF57,
        0x24 => 0xFF50,
        0x25 => 0xFF51,
        0x26 => 0xFF52,
        0x27 => 0xFF53,
        0x28 => 0xFF54,
        0x2C => 0xFF61,
        0x2D => 0xFF63,
        0x2E => 0xFFFF,
        0x30..=0x39 => vk as u32,
        // (A letter's key by the small letter it types.)
        0x41..=0x5A => vk as u32 + 0x20,
        0x70..=0x87 => 0xFFBE + (vk as u32 - 0x70),
        _ => return None,
    })
}

/// The key a shortcut's Windows virtual-key code is on a Mac: its key code, by where
/// the key is (an ANSI keyboard's places).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_key(vk: u16) -> Option<u32> {
    const LETTERS: [u32; 26] = [0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F, 0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06];
    const DIGITS: [u32; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const F: [u32; 20] = [0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F, 0x50, 0x5A];
    Some(match vk {
        0x08 => 0x33,
        0x09 => 0x30,
        0x0D => 0x24,
        0x1B => 0x35,
        0x20 => 0x31,
        0x21 => 0x74,
        0x22 => 0x79,
        0x23 => 0x77,
        0x24 => 0x73,
        0x25 => 0x7B,
        0x26 => 0x7E,
        0x27 => 0x7C,
        0x28 => 0x7D,
        0x2D => 0x72,
        0x2E => 0x75,
        0x30..=0x39 => DIGITS[(vk - 0x30) as usize],
        0x41..=0x5A => LETTERS[(vk - 0x41) as usize],
        // (A Mac's keyboards end at F20.)
        0x70..=0x83 => F[(vk - 0x70) as usize],
        _ => return None,
    })
}

/// What is to be held now: whether Settings wait for new keys (then none is), and each
/// shortcut switched on, with its place in `keys::GLOBAL`.
struct Wanted {
    held_back: bool,
    keys: Vec<(usize, Anywhere, Combo, bool)>,
}

fn wanted() -> Wanted {
    let (held_back, keys) = crate::player::anywhere_wanted();
    Wanted { held_back, keys }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    use std::ffi::c_void;

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct EventHotKeyID {
        signature: u32,
        id: u32,
    }

    type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> *mut c_void;
        fn InstallEventHandler(target: *mut c_void, handler: Handler, count: usize, list: *const EventTypeSpec, user: *mut c_void, out: *mut *mut c_void) -> i32;
        fn RegisterEventHotKey(code: u32, modifiers: u32, id: EventHotKeyID, target: *mut c_void, options: u32, out: *mut *mut c_void) -> i32;
        fn UnregisterEventHotKey(key: *mut c_void) -> i32;
        fn GetEventParameter(event: *mut c_void, name: u32, kind: u32, actual: *mut u32, size: usize, actual_size: *mut usize, data: *mut c_void) -> i32;
        fn GetEventKind(event: *mut c_void) -> u32;
    }

    // (libdispatch, part of the system library every program is linked with.)
    unsafe extern "C" {
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }

    const fn four(code: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*code)
    }
    const KEYBOARD: u32 = four(b"keyb");
    const PRESSED: u32 = 5;
    const RELEASED: u32 = 6;
    const DIRECT: u32 = four(b"----");
    const HOT_KEY_ID: u32 = four(b"hkid");
    const OURS: u32 = four(b"noob");
    const SHIFT: u32 = 0x200;
    const OPTION: u32 = 0x800;
    const CONTROL: u32 = 0x1000;

    /// The keys held (Carbon's own names for them, as numbers), and what each does: only
    /// touched on the main thread.
    static HELD: Mutex<Vec<(usize, Anywhere, bool)>> = Mutex::new(Vec::new());
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    /// The shortcut being held down that goes on while held, by its press.
    static DOWN: Presses = Presses::new();

    extern "C" fn heard(_next: *mut c_void, event: *mut c_void, _user: *mut c_void) -> i32 {
        let mut id = EventHotKeyID::default();
        // SAFETY: `event` is the event Carbon is handing over; the id is read into a
        // value of the size said.
        let got = unsafe { GetEventParameter(event, DIRECT, HOT_KEY_ID, std::ptr::null_mut(), std::mem::size_of::<EventHotKeyID>(), std::ptr::null_mut(), (&mut id as *mut EventHotKeyID).cast()) };
        if got != 0 || id.signature != OURS {
            return -9874; // eventNotHandledErr
        }
        let kind = unsafe { GetEventKind(event) };
        let found = HELD.lock().unwrap_or_else(|e| e.into_inner()).iter().enumerate().find(|(n, _)| *n as u32 + 1 == id.id).map(|(_, held)| (held.1, held.2));
        let Some((act, repeat)) = found else { return 0 };
        if kind == RELEASED {
            DOWN.release(id.id);
        } else if kind == PRESSED {
            crate::player::anywhere_pressed(act);
            if repeat {
                // Carbon says a key went down once: held, it goes on from here.
                let (mine, round) = (DOWN.press(id.id), ROUND.load(Ordering::Relaxed));
                crate::pool::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    // (Never for longer than a hand holds a key: a release can be missed.)
                    for _ in 0..150 {
                        if !DOWN.held(mine) || ROUND.load(Ordering::Relaxed) != round {
                            return;
                        }
                        crate::player::anywhere_pressed(act);
                        std::thread::sleep(std::time::Duration::from_millis(60));
                    }
                });
            }
        }
        0
    }

    extern "C" fn take(_: *mut c_void) {
        DOWN.clear();
        // SAFETY: on the main thread (see `retake`), where the app's events are handled;
        // every pointer handed to Carbon outlives the call it is handed to.
        unsafe {
            let target = GetApplicationEventTarget();
            if !INSTALLED.swap(true, Ordering::Relaxed) {
                let kinds = [EventTypeSpec { class: KEYBOARD, kind: PRESSED }, EventTypeSpec { class: KEYBOARD, kind: RELEASED }];
                if InstallEventHandler(target, heard, kinds.len(), kinds.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                    INSTALLED.store(false, Ordering::Relaxed);
                    say(Some("macOS didn't let noobify hear keys pressed in other apps, so these do nothing. The media keys still work."));
                    crate::player::anywhere_taken(Vec::new());
                    return;
                }
            }
            let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
            for (key, ..) in held.drain(..) {
                UnregisterEventHotKey(key as *mut c_void);
            }
            let wanted = wanted();
            if wanted.held_back {
                return;
            }
            let mut taken = Vec::new();
            for (_, act, combo, repeat) in wanted.keys {
                let modifiers = if combo.ctrl { CONTROL } else { 0 } | if combo.alt { OPTION } else { 0 } | if combo.shift { SHIFT } else { 0 };
                let mut key = std::ptr::null_mut();
                let id = EventHotKeyID { signature: OURS, id: held.len() as u32 + 1 };
                let done = match mac_key(combo.vk) {
                    Some(code) => RegisterEventHotKey(code, modifiers, id, target, 0, &mut key),
                    None => -1,
                };
                if done == 0 && !key.is_null() {
                    held.push((key as usize, act, repeat));
                } else {
                    taken.push(act);
                }
            }
            drop(held);
            crate::player::anywhere_taken(taken);
        }
    }

    pub fn start() {
        retake();
    }

    pub fn retake() {
        // SAFETY: the main queue is there for as long as the program is; `take` takes
        // nothing from the pointer it is handed.
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), take) };
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    use super::*;
    use std::sync::{Arc, OnceLock};
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, CreateWindowAux, EventMask, GrabMode, ModMask, WindowClass};
    use x11rb::rust_connection::RustConnection;

    /// The connection and the window `retake` wakes the thread through.
    static WAKE: OnceLock<(Arc<RustConnection>, u32)> = OnceLock::new();

    const NO_DISPLAY: &str = "These need an X11 display, and this session has none (Wayland alone), so they do nothing here. The media keys still work.";
    const WAYLAND: &str = "On Wayland these only work while an X11 app is in front. The media keys work everywhere.";

    pub fn start() {
        let _ = std::thread::Builder::new().name("hotkeys".into()).spawn(|| {
            if let Err(why) = run() {
                crate::trace(&format!("keys: the shortcuts that work anywhere stopped ({why})"));
                say(Some(NO_DISPLAY));
                crate::player::anywhere_taken(Vec::new());
            }
        });
    }

    pub fn retake() {
        if let Some((conn, window)) = WAKE.get() {
            let _ = conn.send_event(false, *window, EventMask::NO_EVENT, ClientMessageEvent::new(32, *window, AtomEnum::STRING, [0u32; 5]));
            let _ = conn.flush();
        }
    }

    /// The keycodes on this keyboard, by keysym.
    fn keycodes(conn: &RustConnection) -> Result<Vec<(u32, u8)>, String> {
        let setup = conn.setup();
        let (low, high) = (setup.min_keycode, setup.max_keycode);
        let map = conn.get_keyboard_mapping(low, high - low + 1).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        let per = map.keysyms_per_keycode.max(1) as usize;
        // (A key by what it types alone, unshifted: the first of its keysyms.)
        Ok(map.keysyms.chunks(per).enumerate().filter(|(_, syms)| syms[0] != 0).map(|(n, syms)| (syms[0], low + n as u8)).collect())
    }

    fn run() -> Result<(), String> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let conn = Arc::new(conn);
        let root = conn.setup().roots.get(screen).ok_or("no screen")?.root;
        let window = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())?;
        let _ = WAKE.set((conn.clone(), window));
        say(std::env::var_os("WAYLAND_DISPLAY").filter(|d| !d.is_empty()).map(|_| WAYLAND));
        const HELD: u16 = 1 | 4 | 8; // Shift, Control, Mod1 (Alt)
        // (Caps Lock and Num Lock count as held keys too: each key is grabbed with and
        // without them.)
        const LOCKS: [u16; 4] = [0, 2, 16, 18];
        let mut map = keycodes(&conn)?;
        // Each key held: its keycode, the modifiers held with it, what it does, whether
        // it goes on while held.
        let mut grabbed: Vec<(u8, u16, Anywhere, bool)> = Vec::new();
        let mut last_release = (0u8, 0u32);
        let mut take = true;
        loop {
            if std::mem::take(&mut take) {
                for (code, mods, ..) in grabbed.drain(..) {
                    for lock in LOCKS {
                        let _ = conn.ungrab_key(code, root, ModMask::from(mods | lock));
                    }
                }
                let wanted = wanted();
                if !wanted.held_back {
                    let mut taken = Vec::new();
                    for (_, act, combo, repeat) in wanted.keys {
                        let mods = if combo.shift { 1 } else { 0 } | if combo.ctrl { 4 } else { 0 } | if combo.alt { 8 } else { 0 };
                        let code = keysym(combo.vk).and_then(|sym| map.iter().find(|(s, _)| *s == sym).map(|(_, code)| *code));
                        // (Held by another program: X refuses the grab.)
                        let held = code.is_some_and(|code| LOCKS.iter().all(|lock| conn.grab_key(false, root, ModMask::from(mods | lock), code, GrabMode::ASYNC, GrabMode::ASYNC).ok().is_some_and(|asked| asked.check().is_ok())));
                        match (code, held) {
                            (Some(code), true) => grabbed.push((code, mods, act, repeat)),
                            (Some(code), false) => {
                                for lock in LOCKS {
                                    let _ = conn.ungrab_key(code, root, ModMask::from(mods | lock));
                                }
                                taken.push(act);
                            }
                            (None, _) => taken.push(act),
                        }
                    }
                    crate::player::anywhere_taken(taken);
                }
                conn.flush().map_err(|e| e.to_string())?;
            }
            match conn.wait_for_event().map_err(|e| e.to_string())? {
                Event::ClientMessage(_) => take = true,
                Event::MappingNotify(_) => {
                    map = keycodes(&conn)?;
                    take = true;
                }
                Event::KeyRelease(e) => last_release = (e.detail, e.time),
                Event::KeyPress(e) => {
                    let state = u16::from(e.state) & HELD;
                    let Some(&(_, _, act, repeat)) = grabbed.iter().find(|(code, mods, ..)| *code == e.detail && *mods == state) else { continue };
                    // A key held down is let go and pressed again in the same instant.
                    let repeated = last_release == (e.detail, e.time);
                    if repeat || !repeated {
                        crate::player::anywhere_pressed(act);
                    }
                }
                _ => {}
            }
        }
    }

    /// On a real X display: every shortcut's own key is on its keyboard, a key taken is
    /// refused to the next program that asks for it (which is how a key another program
    /// holds is known), and is free again once let go. Not run with the others, which
    /// need no display: asked for by name, where there is one (`xvfb-run`).
    ///   cargo test an_x_display_gives_each_key_to_one_program -- --ignored
    #[test]
    #[ignore = "needs an X display"]
    fn an_x_display_gives_each_key_to_one_program() {
        let (ours, screen) = x11rb::connect(None).expect("an X display");
        let (theirs, _) = x11rb::connect(None).expect("an X display");
        let root = ours.setup().roots[screen].root;
        let map = keycodes(&ours).expect("its keyboard");
        let code_of = |vk: u16| keysym(vk).and_then(|sym| map.iter().find(|(s, _)| *s == sym).map(|(_, code)| *code));
        for g in &crate::keys::GLOBAL {
            assert!(code_of(g.default.vk).is_some(), "{} is on no key", g.default.name());
        }
        let key = code_of(crate::keys::GLOBAL[0].default.vk).unwrap();
        let mods = ModMask::from(4u16 | 8);
        let grab = |conn: &RustConnection| conn.grab_key(false, root, mods, key, GrabMode::ASYNC, GrabMode::ASYNC).unwrap().check().is_ok();
        assert!(grab(&ours), "a free key is given");
        assert!(!grab(&theirs), "a key held is refused to another program");
        ours.ungrab_key(key, root, mods).unwrap().check().unwrap();
        assert!(grab(&theirs), "and given once it is let go");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A volume key tapped twice: the repeating the first tap began (it waits 400 ms
    /// before it goes on) must not take the second tap for its own, though both are
    /// the same key. Told apart by the key alone, two taps made three presses and a
    /// tap then a hold twice the presses of a hold.
    #[test]
    fn the_repeating_of_a_press_ends_with_that_press() {
        let down = Presses::new();
        let first = down.press(4);
        assert!(first != 0 && down.held(first));
        down.release(4);
        assert!(!down.held(first));
        // The same key again, before the first tap's repeating has looked.
        let second = down.press(4);
        assert_ne!(first, second);
        assert!(!down.held(first), "the first tap's repeating goes on with the second");
        assert!(down.held(second));
        down.release(4);
        assert!(!down.held(first) && !down.held(second));
        // Nothing down: a key coming up changes nothing.
        down.release(4);
        down.release(0);
        assert_eq!(down.down.load(Ordering::Relaxed), 0);
        assert!(down.press(4) > second);
    }

    /// Only the key held ends its own repeating by coming up: another shortcut's key
    /// let go of meanwhile does not.
    #[test]
    fn another_key_coming_up_ends_no_repeating() {
        let down = Presses::new();
        let louder = down.press(4);
        down.release(1);
        assert!(down.held(louder), "another key's release ended the repeating");
        // Quieter pressed while louder is still down: the later press is the one held,
        // and louder's coming up leaves it be.
        let quieter = down.press(5);
        assert!(!down.held(louder) && down.held(quieter));
        down.release(4);
        assert!(down.held(quieter));
        down.release(5);
        assert!(!down.held(quieter));
        // The keys taken again: nothing is down.
        let again = down.press(5);
        down.clear();
        assert!(!down.held(again));
    }

    /// Every key a shortcut may be on (`keys::vk_of`) has its key on X11 and on a Mac,
    /// the defaults among them, and no two share one.
    #[test]
    fn every_key_a_shortcut_may_use_is_known_here() {
        let all: Vec<u16> = [0x08, 0x09, 0x0D, 0x1B, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E].into_iter().chain(0x30..=0x39).chain(0x41..=0x5A).chain(0x70..=0x87).collect();
        let (mut syms, mut macs) = (Vec::new(), Vec::new());
        for vk in all {
            let sym = keysym(vk).unwrap_or_else(|| panic!("{vk:#x} has no keysym"));
            assert!(!syms.contains(&sym), "{vk:#x} shares a keysym");
            syms.push(sym);
            // (A Mac's keyboards have no F21 to F24.)
            match mac_key(vk) {
                Some(code) => {
                    assert!(!macs.contains(&code), "{vk:#x} shares a Mac key");
                    macs.push(code);
                }
                None => assert!(vk > 0x83, "{vk:#x} has no Mac key"),
            }
        }
        for g in &crate::keys::GLOBAL {
            assert!(keysym(g.default.vk).is_some() && mac_key(g.default.vk).is_some(), "{}", g.default.name());
        }
        // F6 and Space, as X11 and macOS name them.
        assert_eq!((keysym(0x75), mac_key(0x75)), (Some(0xFFC3), Some(0x61)));
        assert_eq!((keysym(0x20), mac_key(0x20)), (Some(0x20), Some(0x31)));
        assert_eq!((keysym(0x41), mac_key(0x41)), (Some(0x61), Some(0x00)));
    }
}
