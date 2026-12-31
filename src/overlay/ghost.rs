//! Clicks going through the overlay to the game under it, and the ways back.
//!
//! The overlay is a plain window of noobify's own that stays on top. Nothing is put into any
//! other program and nothing of its drawing is touched: a game in borderless windowed mode
//! has the overlay over it as it would any window, and one in exclusive fullscreen doesn't.
//!
//! While clicks go through, there are three ways back: the shortcut, the tray's menu (and
//! Settings), and holding Alt with the pointer on it, which gives it back for as long.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Whose the pointer is, from what the listener has picked and what is held now.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Hatch {
    /// Clicks are to go through (`Kept::click_through`).
    pub ghost: bool,
    pub alt: bool,
    /// The pointer is on the overlay.
    pub over: bool,
    /// Something on it is being dragged, begun while it was the overlay's: it stays so until
    /// let go of, wherever the pointer gets to.
    pub held: bool,
}

impl Hatch {
    /// Whether clicks go through it now.
    pub fn passes(self) -> bool {
        self.ghost && !(self.alt && self.over) && !self.held
    }

    /// Alt is held over it: it is the listener's for now.
    pub fn lent(self) -> bool {
        self.ghost && !self.passes()
    }
}

/// The ways click-through is turned on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Shortcut,
    Settings,
    /// The overlay's own menu.
    Menu,
    /// The tray's "Disable Click-Through".
    Tray,
}

/// What it is after one of them, from what it is.
pub fn turned(ghost: bool, by: By) -> bool {
    by != By::Tray && !ghost
}

/// What is said as clicks begin to go through it: the ways back. `keys` where the shortcut
/// works; `alt` where it can be seen that Alt is held (see `system::sees`).
pub fn told(keys: Option<&str>, alt: bool) -> String {
    let held = crate::keys::ALT;
    let ways = match (keys, alt) {
        (Some(keys), true) => format!("Press {keys} to turn it off, or hold {held} over the overlay to use it."),
        (Some(keys), false) => format!("Press {keys} to turn it off."),
        (None, true) => format!("Hold {held} over the overlay to use it, or turn it off in Settings, Overlay."),
        (None, false) => "Turn it off in Settings, Overlay.".to_owned(),
    };
    format!("Clicks now go through the overlay. {ways}")
}

// ---- The window's style on Windows, as numbers, so that it is tested everywhere

#[cfg_attr(not(windows), allow(dead_code))]
pub const WS_EX_TOPMOST: u32 = 0x8;
#[cfg_attr(not(windows), allow(dead_code))]
pub const WS_EX_TRANSPARENT: u32 = 0x20;
#[cfg_attr(not(windows), allow(dead_code))]
pub const WS_EX_TOOLWINDOW: u32 = 0x80;
#[cfg_attr(not(windows), allow(dead_code))]
pub const WS_EX_APPWINDOW: u32 = 0x4_0000;
#[cfg_attr(not(windows), allow(dead_code))]
pub const WS_EX_LAYERED: u32 = 0x8_0000;
#[cfg_attr(not(windows), allow(dead_code))]
pub const WS_EX_NOACTIVATE: u32 = 0x800_0000;

/// The overlay's extended style, from what anything else would have it be: never one that
/// takes the focus, never on the taskbar, always on top, and with clicks going through it
/// exactly while they are to. `takes`: its menu's window, which has the focus as a menu does.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn ex_style(asked: u32, passes: bool, takes: bool) -> u32 {
    let own = (asked & !(WS_EX_APPWINDOW | WS_EX_NOACTIVATE)) | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if takes { 0 } else { WS_EX_NOACTIVATE };
    if passes { own | WS_EX_TRANSPARENT | WS_EX_LAYERED } else { own & !WS_EX_TRANSPARENT }
}

// ---- Alt held

/// What the watcher found last, and where the overlay is, in pixels.
static ALT: AtomicBool = AtomicBool::new(false);
static OVER: AtomicBool = AtomicBool::new(false);
static AT: std::sync::Mutex<[i32; 4]> = std::sync::Mutex::new([0; 4]);
/// The watcher that is to go on: one asked for later, or none, ends it.
static ROUND: AtomicU32 = AtomicU32::new(0);

pub fn alt() -> bool {
    ALT.load(Ordering::Relaxed)
}

pub fn over() -> bool {
    OVER.load(Ordering::Relaxed)
}

/// The overlay's window: its left, top, right and bottom.
pub fn at(px: [i32; 4]) {
    *AT.lock().unwrap_or_else(|e| e.into_inner()) = px;
}

pub fn within(at: [i32; 4], p: [i32; 2]) -> bool {
    (at[0]..at[2]).contains(&p[0]) && (at[1]..at[3]).contains(&p[1])
}

/// Looks for Alt and the pointer while clicks go through (a window they go through hears
/// nothing itself), and `woke` when either changes. Asked for, not hooked: only whether Alt
/// is down, thirty times a second, and nothing at all while click-through is off.
pub fn watch(on: bool, woke: impl Fn() + Send + 'static) {
    let round = ROUND.fetch_add(1, Ordering::Relaxed) + 1;
    if !on {
        ALT.store(false, Ordering::Relaxed);
        OVER.store(false, Ordering::Relaxed);
        return;
    }
    if cfg!(test) {
        return;
    }
    let _ = std::thread::Builder::new().name("overlay-alt".into()).spawn(move || {
        let mut eyes = super::system::Eyes::new();
        while ROUND.load(Ordering::Relaxed) == round {
            let (alt, p) = eyes.look();
            let over = p.is_some_and(|p| within(*AT.lock().unwrap_or_else(|e| e.into_inner()), p));
            if ALT.swap(alt, Ordering::Relaxed) != alt || (alt && OVER.load(Ordering::Relaxed) != over) {
                OVER.store(over, Ordering::Relaxed);
                woke();
            }
            OVER.store(over, Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(33));
        }
    });
}
