//! Keyboard shortcuts: one list, read by the key handling, the shortcut sheet
//! (Ctrl+/) and the hints in tooltips, so the three can never disagree.
//!
//! The choices follow what people know from other players and from Windows: Space
//! plays, left and right seek, up and down set the volume, Ctrl with left and right
//! skips (as in Spotify), Alt with them goes back and forward like a browser, / searches (as on
//! YouTube). The places people go most are one letter each: H Home, D Dig, N Now
//! Playing. Single keys only work while nothing is being typed, so typing "h" in a
//! search never leaves the page; the Ctrl ones that open a place work while typing too.
//!
//! `GLOBAL` are the few that work from anywhere on the computer, over other apps and
//! most games (see `player::hotkeys`). Their defaults are set there, in one place;
//! the listener can pick their own in Settings (`Chosen`, kept in the config), and
//! `refuse` says which keys can't be picked.

use eframe::egui::{self, Key};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    PlayPause,
    Next,
    Prev,
    Back5,
    Ahead5,
    Louder,
    Quieter,
    Mute,
    Shuffle,
    Repeat,
    Like,
    Search,
    Find,
    Home,
    Dig,
    NowPlaying,
    Queue,
    Settings,
    Theme,
    PageBack,
    PageForward,
    ScrollDown,
    ScrollUp,
    ScrollTop,
    ScrollEnd,
    Shortcuts,
    Bigger,
    Smaller,
    NormalSize,
}

/// The modifier held with the key.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Nothing,
    Ctrl,
    Alt,
    Shift,
}

pub struct Shortcut {
    pub act: Act,
    key: Key,
    held: Held,
    /// As shown: in the sheet and in tooltips.
    pub keys: &'static str,
    /// What it does, for the sheet.
    pub what: &'static str,
    /// The sheet's group.
    pub group: &'static str,
    /// Also while a text box has the focus.
    typing: bool,
}

const fn s(act: Act, key: Key, held: Held, keys: &'static str, what: &'static str, group: &'static str, typing: bool) -> Shortcut {
    Shortcut { act, key, held, keys, what, group, typing }
}

pub const PLAYBACK: &str = "Playback";
pub const GOING: &str = "Getting around";
pub const SIZE: &str = "Interface size";

/// The modifier `Held::Ctrl` is, as shown: on a Mac it is Command (egui's `command`,
/// which `pressed` matches), so its shortcuts are shown as "Cmd+K" there. (Only the
/// tests ask for it by itself: what is shown is built by `ctrl!`.)
#[cfg(test)]
pub const CTRL: &str = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };

/// A `Held::Ctrl` shortcut's keys as shown, in a string known when built:
/// `ctrl!("K")` is "Ctrl+K", and "Cmd+K" on a Mac.
#[cfg(not(target_os = "macos"))]
macro_rules! ctrl {
    ($key:literal) => {
        concat!("Ctrl+", $key)
    };
}
#[cfg(target_os = "macos")]
macro_rules! ctrl {
    ($key:literal) => {
        concat!("Cmd+", $key)
    };
}
pub(crate) use ctrl;

/// A `Held::Alt` shortcut's keys as shown: `alt!("←")` is "Alt+←", and "Option+←" on
/// a Mac, whose Alt key is called that.
#[cfg(not(target_os = "macos"))]
macro_rules! alt {
    ($key:literal) => {
        concat!("Alt+", $key)
    };
}
#[cfg(target_os = "macos")]
macro_rules! alt {
    ($key:literal) => {
        concat!("Option+", $key)
    };
}

/// Every shortcut, in the order the sheet lists them.
pub const ALL: [Shortcut; 33] = [
    s(Act::PlayPause, Key::Space, Held::Nothing, "Space", "Play or pause", PLAYBACK, false),
    s(Act::Next, Key::ArrowRight, Held::Ctrl, ctrl!("→"), "Next song (or chapter)", PLAYBACK, false),
    s(Act::Prev, Key::ArrowLeft, Held::Ctrl, ctrl!("←"), "Previous song (or chapter)", PLAYBACK, false),
    s(Act::Ahead5, Key::ArrowRight, Held::Nothing, "→", "Forward 5 seconds", PLAYBACK, false),
    s(Act::Back5, Key::ArrowLeft, Held::Nothing, "←", "Back 5 seconds", PLAYBACK, false),
    s(Act::Louder, Key::ArrowUp, Held::Nothing, "↑", "Volume up", PLAYBACK, false),
    s(Act::Quieter, Key::ArrowDown, Held::Nothing, "↓", "Volume down", PLAYBACK, false),
    s(Act::Mute, Key::M, Held::Nothing, "M", "Mute or unmute", PLAYBACK, false),
    s(Act::Shuffle, Key::S, Held::Ctrl, ctrl!("S"), "Shuffle, smart shuffle or off", PLAYBACK, false),
    s(Act::Repeat, Key::R, Held::Ctrl, ctrl!("R"), "Repeat: off, all, this song", PLAYBACK, false),
    s(Act::Like, Key::L, Held::Nothing, "L", "Save the song, or unsave it", PLAYBACK, false),
    s(Act::Home, Key::H, Held::Nothing, "H", "Home", GOING, false),
    s(Act::Dig, Key::D, Held::Nothing, "D", crate::dig::PLACE, GOING, false),
    s(Act::NowPlaying, Key::N, Held::Nothing, "N", "Now Playing, and back", GOING, false),
    s(Act::Search, Key::Slash, Held::Nothing, "/", "Search", GOING, false),
    s(Act::Search, Key::K, Held::Ctrl, ctrl!("K"), "Search", GOING, true),
    // (As a browser's address bar.)
    s(Act::Search, Key::L, Held::Ctrl, ctrl!("L"), "Search", GOING, true),
    // The page's own box (a list's Filter, Settings' search), else the search box.
    s(Act::Find, Key::F, Held::Ctrl, ctrl!("F"), "Find on this page", GOING, true),
    s(Act::Queue, Key::Q, Held::Nothing, "Q", "Show or hide the queue", GOING, false),
    s(Act::PageBack, Key::ArrowLeft, Held::Alt, alt!("←"), "Back (or the mouse's back button)", GOING, false),
    s(Act::PageForward, Key::ArrowRight, Held::Alt, alt!("→"), "Forward", GOING, false),
    // The page's own list, as in a browser (see `views::PageScroll::lead`).
    s(Act::ScrollDown, Key::PageDown, Held::Nothing, "PgDn", "Down the page a screen", GOING, false),
    s(Act::ScrollUp, Key::PageUp, Held::Nothing, "PgUp", "Up the page a screen", GOING, false),
    s(Act::ScrollTop, Key::Home, Held::Nothing, "Home", "To the top of the page", GOING, false),
    s(Act::ScrollEnd, Key::End, Held::Nothing, "End", "To the end of the page", GOING, false),
    s(Act::Settings, Key::Comma, Held::Ctrl, ctrl!(","), "Settings", GOING, true),
    s(Act::Theme, Key::T, Held::Ctrl, ctrl!("T"), "Next theme", GOING, false),
    s(Act::Shortcuts, Key::Slash, Held::Ctrl, ctrl!("/"), "These shortcuts", GOING, true),
    // The same as Ctrl+/, for whoever reaches for "?" as in many apps.
    s(Act::Shortcuts, Key::Questionmark, Held::Shift, "?", "These shortcuts", GOING, false),
    // As in a browser: Ctrl with = (where + is, unshifted), -, and 0. The number pad's
    // + and - too. (Interface size in Settings; see `scale`.)
    s(Act::Bigger, Key::Equals, Held::Ctrl, ctrl!("="), "Everything larger", SIZE, true),
    s(Act::Bigger, Key::Plus, Held::Ctrl, ctrl!("+"), "Everything larger", SIZE, true),
    s(Act::Smaller, Key::Minus, Held::Ctrl, ctrl!("-"), "Everything smaller", SIZE, true),
    s(Act::NormalSize, Key::Num0, Held::Ctrl, ctrl!("0"), "The usual size", SIZE, true),
];

/// What is done with a key or the mouse that is no `Shortcut` of the list above
/// (each is heard where it happens: the video, the volume slider, whatever is open), listed in the sheet with them all the same.
pub struct Also {
    /// As shown, like a shortcut's keys.
    pub keys: &'static str,
    pub what: &'static str,
    pub group: &'static str,
}

/// Those, in the order the sheet lists them, after their group's shortcuts. Kept
/// short: the sheet leaves a row's keys out rather than write over its words.
pub const ALSO: [Also; 3] = [
    Also { keys: "Scroll", what: "Volume, over its slider", group: PLAYBACK },
    Also { keys: "Double-click", what: "Video full screen", group: PLAYBACK },
    Also { keys: "Esc", what: "Close what's open", group: GOING },
];

pub const ANYWHERE: &str = concat!("Anywhere on ", crate::os::your_pc!());

/// The heading over the shortcuts that work anywhere, in the sheet: `ANYWHERE`
/// where they do. Where they can't, or only partly (`why_not`: a Wayland session,
/// keys macOS won't pass on; see `player::anywhere_note`), nothing is promised of
/// the whole computer.
pub fn anywhere_head(why_not: Option<&str>) -> &'static str {
    if why_not.is_some() { "From other apps" } else { ANYWHERE }
}

/// What the sheet says under them, and whether they are shown dimmed: switched off
/// (`on` false), or not to be counted on here (`why_not`, said in its own words, as
/// Settings say it). Only where they do work are they said to.
pub fn anywhere_words(on: bool, why_not: Option<&str>) -> (String, bool) {
    const INSIDE: &str = "Single keys and arrows above work in noobify whenever you aren't typing.";
    match (on, why_not) {
        (false, _) => (format!("Turned off in Settings, under Shortcuts. {INSIDE}"), true),
        (true, Some(why)) => (format!("{why} {INSIDE}"), true),
        (true, None) => (format!("These work over other apps and most games, as do your keyboard's media keys. Pick your own keys for them in Settings, under Shortcuts. {INSIDE}"), false),
    }
}

/// What a shortcut that works anywhere does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anywhere {
    PlayPause,
    Prev,
    Next,
    Louder,
    Quieter,
    /// The overlay (see `overlay`): shown or hidden, clicks going through it, its next layout.
    Overlay,
    ClickThrough,
    OverlayLayout,
}

/// A key and the modifiers held with it, as Windows' `RegisterHotKey` takes them:
/// `vk` is a Windows virtual-key code.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub vk: u16,
}

impl Combo {
    const fn ctrl_alt(vk: u16) -> Self {
        Combo { ctrl: true, alt: true, shift: false, vk }
    }

    /// The modifiers, as `RegisterHotKey` takes them (MOD_ALT 1, MOD_CONTROL 2, MOD_SHIFT 4).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn mods(self) -> u32 {
        self.alt as u32 | (self.ctrl as u32) << 1 | (self.shift as u32) << 2
    }

    /// As shown: "Ctrl+Alt+Space", "Ctrl+Shift+F8". On a Mac its Alt key is called
    /// Option ("Ctrl+Option+Space"); Ctrl here is the Control key there too.
    pub fn name(self) -> String {
        self.name_as(cfg!(target_os = "macos"))
    }

    fn name_as(self, mac: bool) -> String {
        let mut out = String::new();
        for (held, word) in [(self.ctrl, "Ctrl+"), (self.alt, if mac { "Option+" } else { "Alt+" }), (self.shift, "Shift+")] {
            if held {
                out.push_str(word);
            }
        }
        out.push_str(&key_name(self.vk));
        out
    }
}

/// A key as shown, by its virtual-key code.
fn key_name(vk: u16) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "←".into(),
        0x26 => "↑".into(),
        0x27 => "→".into(),
        0x28 => "↓".into(),
        0x2C => "PrtSc".into(),
        0x2D => "Ins".into(),
        0x2E => "Del".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => format!("key {vk:#04x}"),
    }
}

/// The virtual-key code for a key egui saw, among the keys a shortcut that works
/// anywhere may use: letters by what the key types (Windows names letter keys by the
/// layout), the rest by where the key is. Punctuation not at all, as its key differs
/// from one layout to the next.
pub fn vk_of(key: Key, physical: Option<Key>) -> Option<u16> {
    fn named(key: Key) -> Option<u16> {
        use Key::*;
        Some(match key {
            Backspace => 0x08,
            Tab => 0x09,
            Enter => 0x0D,
            Escape => 0x1B,
            Space => 0x20,
            PageUp => 0x21,
            PageDown => 0x22,
            End => 0x23,
            Home => 0x24,
            ArrowLeft => 0x25,
            ArrowUp => 0x26,
            ArrowRight => 0x27,
            ArrowDown => 0x28,
            Insert => 0x2D,
            Delete => 0x2E,
            Num0 | Num1 | Num2 | Num3 | Num4 | Num5 | Num6 | Num7 | Num8 | Num9 => 0x30 + key.name().parse::<u16>().ok()?,
            F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 | F13 | F14 | F15 | F16 | F17 | F18 | F19 | F20 | F21 | F22 | F23 | F24 => 0x6F + key.name()[1..].parse::<u16>().ok()?,
            _ => return None,
        })
    }
    let letter = |key: Key| {
        let name = key.name().as_bytes();
        (name.len() == 1 && name[0].is_ascii_uppercase()).then(|| name[0] as u16)
    };
    letter(key).or_else(|| physical.and_then(named)).or_else(|| named(key))
}

/// A shortcut that works whichever window is in front, by what it does: its default
/// keys, and whether it goes on while held (the volume).
pub struct Global {
    pub act: Anywhere,
    pub default: Combo,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub repeat: bool,
    pub what: &'static str,
}

/// The defaults, the one place they are set: Ctrl+Alt with F6 to F11. F-keys type
/// nothing, even with AltGr; Ctrl+Alt with Space or the arrows (the first defaults)
/// are Windows Magnifier's and VS Code's, and Ctrl+Alt+F8 is held by older
/// Intel graphics drivers (it restores their display defaults), so it is skipped.
///
/// On a Mac (`mac`) the F-keys are the media keys unless Fn is held (F10 mutes and
/// F11 turns the Mac's own volume down on a MacBook), so there it is
/// Ctrl+Option+Shift with Enter and the arrows: left and right for the song before
/// and after, up and down for the volume. Neither macOS nor the Cmd+Option shortcuts
/// of apps use those; Shift is held too because Ctrl+Option alone with these keys is
/// what window managers (Rectangle, Magnet) move windows with.
///
/// The overlay's have Shift as well, F9 to F11: next to the others, and three held keys are
/// what a hand in a game doesn't come by. On a Mac, Space, Backspace and Page Down.
const fn globals(mac: bool) -> [Global; 8] {
    const fn on(mac: bool, pc: u16, mac_key: u16) -> Combo {
        if mac { Combo { ctrl: true, alt: true, shift: true, vk: mac_key } } else { Combo::ctrl_alt(pc) }
    }
    const fn all(mac: bool, pc: u16, mac_key: u16) -> Combo {
        Combo { ctrl: true, alt: true, shift: true, vk: if mac { mac_key } else { pc } }
    }
    [
        Global { act: Anywhere::PlayPause, default: on(mac, 0x75, 0x0D), repeat: false, what: "Play or pause" },
        Global { act: Anywhere::Next, default: on(mac, 0x78, 0x27), repeat: false, what: "Next song" },
        Global { act: Anywhere::Prev, default: on(mac, 0x76, 0x25), repeat: false, what: "Previous song" },
        Global { act: Anywhere::Louder, default: on(mac, 0x7A, 0x26), repeat: true, what: "noobify louder" },
        Global { act: Anywhere::Quieter, default: on(mac, 0x79, 0x28), repeat: true, what: "noobify quieter" },
        Global { act: Anywhere::Overlay, default: all(mac, 0x78, 0x20), repeat: false, what: "Show or hide the overlay" },
        Global { act: Anywhere::ClickThrough, default: all(mac, 0x79, 0x08), repeat: false, what: "Overlay click-through" },
        Global { act: Anywhere::OverlayLayout, default: all(mac, 0x7A, 0x22), repeat: false, what: "Next overlay layout" },
    ]
}

pub const GLOBAL: [Global; 8] = globals(cfg!(target_os = "macos"));

/// The Alt key as it is called here: Option on a Mac.
pub const ALT: &str = if cfg!(target_os = "macos") { "Option" } else { "Alt" };

pub fn global(act: Anywhere) -> &'static Global {
    GLOBAL.iter().find(|g| g.act == act).expect("every Anywhere is in GLOBAL")
}

/// The shortcuts that work anywhere that the listener picked themselves. One never
/// picked (or picked back to its default) is `None` and follows `GLOBAL`, so a new
/// default would reach everyone who never chose their own, and no one else.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Chosen {
    play_pause: Option<Combo>,
    prev: Option<Combo>,
    next: Option<Combo>,
    louder: Option<Combo>,
    quieter: Option<Combo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlay: Option<Combo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    click_through: Option<Combo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overlay_layout: Option<Combo>,
}

impl Chosen {
    fn slot(&mut self, act: Anywhere) -> &mut Option<Combo> {
        match act {
            Anywhere::PlayPause => &mut self.play_pause,
            Anywhere::Prev => &mut self.prev,
            Anywhere::Next => &mut self.next,
            Anywhere::Louder => &mut self.louder,
            Anywhere::Quieter => &mut self.quieter,
            Anywhere::Overlay => &mut self.overlay,
            Anywhere::ClickThrough => &mut self.click_through,
            Anywhere::OverlayLayout => &mut self.overlay_layout,
        }
    }

    /// The keys for `act`: the listener's, or the default.
    pub fn combo(&self, act: Anywhere) -> Combo {
        self.clone().slot(act).unwrap_or(global(act).default)
    }

    pub fn set(&mut self, act: Anywhere, combo: Combo) {
        *self.slot(act) = (combo != global(act).default).then_some(combo);
    }

    pub fn all_default(&self) -> bool {
        *self == Chosen::default()
    }
}

/// Why `combo` can't be the keys for `act`, as said to the listener, or None when it
/// can. Only what is sure to go wrong is refused: keys that would take typing or every
/// app's own shortcuts, keys that type a character on some keyboards, keys Windows
/// keeps for itself, and keys another of these already has.
pub fn refuse(chosen: &Chosen, act: Anywhere, combo: Combo) -> Option<String> {
    let Combo { ctrl, alt, shift, vk } = combo;
    let held = ctrl as u8 + alt as u8 + shift as u8;
    let typed = matches!(vk, 0x30..=0x39 | 0x41..=0x5A);
    let why = if held == 0 {
        format!("hold Ctrl, {ALT} or Shift with the key, or the key would stop working everywhere else")
    } else if held == 1 {
        format!("Ctrl, {ALT} or Shift alone with a key is every app's own shortcuts (Ctrl+C, Alt+F4…), so hold two of them")
    } else if ctrl && alt && typed {
        "on many keyboards Ctrl+Alt is AltGr, and with a letter or number it types a character (like @ or €)".to_owned()
    } else if vk == 0x1B || vk == 0x09 || (ctrl && alt && vk == 0x2E) {
        if cfg!(windows) { "Windows keeps it (Task Manager, switching windows, Ctrl+Alt+Del)" } else { "the system keeps it for itself" }.to_owned()
    } else if ctrl && alt && vk == 0x23 {
        "Remote Desktop keeps it, as its Ctrl+Alt+Del".to_owned()
    } else if vk == 0x7B {
        if cfg!(windows) { "Windows keeps F12 for debuggers" } else { "F12 is kept for debuggers" }.to_owned()
    } else if vk == 0x2C {
        concat!(crate::os::system!(), " keeps Print Screen for screenshots").to_owned()
    } else if let Some(other) = GLOBAL.iter().find(|g| g.act != act && chosen.combo(g.act) == combo) {
        format!("it's already {}", other.what.to_lowercase())
    } else {
        return None;
    };
    Some(format!("{}: {why}.", combo.name()))
}

/// Settings waiting for new keys for one of `GLOBAL`: which, and the frame that last
/// showed it waiting. Not shown for a couple of frames (the page was left), it stops.
static LISTENING: Mutex<Option<(Anywhere, u64)>> = Mutex::new(None);
/// What was pressed while waiting, for Settings to take.
static CAUGHT: Mutex<Option<Caught>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Caught {
    Keys(Combo),
    /// Esc: keep the keys as they were.
    Cancel,
}

/// Wait for new keys for `act`, shown waiting in frame `frame`. While waiting, noobify
/// lets go of the shortcuts it holds, so pressing one of them reaches the window.
pub fn listen(act: Anywhere, frame: u64) {
    let was = LISTENING.lock().unwrap().replace((act, frame));
    if was.is_none() {
        crate::player::hold_back(true);
    }
}

pub fn listening() -> Option<Anywhere> {
    LISTENING.lock().unwrap().map(|(act, _)| act)
}

pub fn stop_listening() {
    if LISTENING.lock().unwrap().take().is_some() {
        crate::player::hold_back(false);
    }
    CAUGHT.lock().unwrap().take();
}

/// What was pressed while waiting, once.
pub fn caught() -> Option<Caught> {
    CAUGHT.lock().unwrap().take()
}

/// Before frame `frame`: while Settings wait for keys, the keys pressed are theirs,
/// taken out of the input so nothing else in noobify acts on them (Space would play,
/// Esc would close the page).
pub fn catch(raw: &mut egui::RawInput, frame: u64) {
    let Some((_, shown)) = *LISTENING.lock().unwrap() else { return };
    if frame > shown + 2 {
        stop_listening();
        return;
    }
    let mut got = None;
    raw.events.retain(|e| match e {
        egui::Event::Key { key, physical_key, pressed, modifiers, .. } => {
            if *pressed && got.is_none() {
                if *key == Key::Escape && !modifiers.any() {
                    got = Some(Caught::Cancel);
                } else if let Some(vk) = vk_of(*key, *physical_key) {
                    got = Some(Caught::Keys(Combo { ctrl: modifiers.ctrl, alt: modifiers.alt, shift: modifiers.shift, vk }));
                }
            }
            false
        }
        egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => false,
        _ => true,
    });
    if got.is_some() {
        *CAUGHT.lock().unwrap() = got;
    }
}

/// The keys for `act`, as shown.
pub fn keys(act: Act) -> &'static str {
    ALL.iter().find(|s| s.act == act).map_or("", |s| s.keys)
}

/// A tooltip with its shortcut: the words, a tab, then the keys, which the tooltip
/// shows after the words as small key caps.
pub fn hint(what: &str, act: Act) -> String {
    format!("{what}\t{}", keys(act))
}

/// Whether `act`'s shortcut was pressed this frame.
pub fn hit(ctx: &egui::Context, act: Act) -> bool {
    pressed(ctx).contains(&act)
}

/// Where `hold` keeps this frame's word.
fn held_id() -> egui::Id {
    egui::Id::unique("keys-held-under-a-window")
}

/// Said once a frame, before anything reads a shortcut: whether a window is open over
/// the app (a dialog, the shortcuts sheet: see `views::shortcuts_held`). While one is,
/// `pressed` and `hit` give nothing that acts on what is under it, wherever they are
/// read: the one guard for every shortcut.
pub fn hold(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(held_id(), on));
}

/// Whose the page's own keys (PgDn, PgUp, Home, End) are, this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageKeys {
    /// The page's (see `views::PageScroll::lead`).
    Page,
    /// One's own stats card's, which scrolls by them (see `stats_card`).
    Card,
    /// Neither's: a window is open over both, or a menu, whose keys they are.
    Neither,
    /// Not known this frame (one's own card beside the party's list, not yet drawn as
    /// it is now): a press waits for the next frame, and is whose it is then.
    Wait,
}

/// This frame's word on the page's own keys: whose they are, and the presses of them.
///
/// A press is in one of three states, and goes only forward through them:
/// - fresh: pressed this frame. Whose it is (`whose`) may move by it.
/// - waiting: pressed a frame or more ago (`waited`), and not yet whose it was to
///   move by: it wasn't known whose (`PageKeys::Wait`), or it was the card's and the
///   card didn't use it (not drawn, or with all of it in sight beside the list).
///   Whose it is now may move by it.
/// - gone (`gone`): used (the card or the page moved by it, or the card took it as a
///   window), let go (the card closed on purpose), or it came or waited under a menu,
///   a window or a text box. Nothing moves by it: not in a later pass of this frame,
///   not in a later frame. A press is used at most once.
#[derive(Clone)]
struct PageKeysNow {
    frame: u64,
    whose: PageKeys,
    acts: Vec<Act>,
    /// How many frames the oldest of `acts` has waited.
    waited: u8,
    gone: bool,
}

fn page_keys_id() -> egui::Id {
    egui::Id::unique("keys-whose-the-pages-own-are")
}

/// How many frames a press of the page's own keys waits for one to move by it.
const PAGE_KEYS_WAIT: u8 = 3;

/// Said with `hold`, once a pass and before anything reads a key: whose the page's
/// own keys are (see `views::whose_page_keys`). One answer, read by the page and by
/// the card alike, and a press that is used once is gone (see `PageKeysNow`): one
/// press never moves both, nor one of them twice. A press that came while it wasn't
/// known whose, or that was the card's and the card didn't use, waits a frame and is
/// asked about again: never lost for that.
pub fn give_page_keys(ctx: &egui::Context, whose: PageKeys) {
    let frame = ctx.cumulative_frame_nr();
    let before = ctx.data(|d| d.get_temp::<PageKeysNow>(page_keys_id()));
    // (Under a menu or a window, or with a text box that has the keys: gone.)
    let under = whose == PageKeys::Neither || (ctx.egui_wants_keyboard_input() && ctx.text_edit_focused());
    let now = match before {
        // This frame drawn once more (a later pass): the same presses, and gone if
        // they were by the pass before.
        Some(b) if b.frame == frame => PageKeysNow { whose, gone: b.gone || under, ..b },
        before => {
            let (mut acts, mut waited) = (Vec::new(), 0);
            if let Some(b) = before.filter(|b| b.frame + 1 == frame && !b.gone && !under && b.waited < PAGE_KEYS_WAIT && matches!(b.whose, PageKeys::Wait | PageKeys::Card)) {
                waited = if b.acts.is_empty() { 0 } else { b.waited + 1 };
                acts = b.acts;
            }
            acts.extend(pressed_anywhere(ctx).into_iter().filter(|a| moves_the_page(*a)));
            PageKeysNow { frame, whose, acts, waited, gone: under }
        }
    };
    if !now.acts.is_empty() && !now.gone && matches!(whose, PageKeys::Wait | PageKeys::Card) {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(page_keys_id(), now));
}

fn page_keys_now(ctx: &egui::Context) -> Option<PageKeysNow> {
    ctx.data(|d| d.get_temp::<PageKeysNow>(page_keys_id())).filter(|n| n.frame == ctx.cumulative_frame_nr())
}

/// The presses that `whose` may move by now: none unless they are its, and not gone.
fn live_page_keys(ctx: &egui::Context, whose: PageKeys) -> Option<Vec<Act>> {
    Some(page_keys_now(ctx)?).map(|now| if now.whose == whose && !now.gone { now.acts } else { Vec::new() })
}

/// This frame's presses are gone, if they are `whose` (anyone's, with none).
fn page_keys_gone(ctx: &egui::Context, whose: Option<PageKeys>) {
    if let Some(mut now) = page_keys_now(ctx).filter(|now| whose.is_none_or(|w| now.whose == w)) {
        now.gone = true;
        ctx.data_mut(|d| d.insert_temp(page_keys_id(), now));
    }
}

/// The page's own keys pressed, for the page: none unless they are the page's this
/// frame, and not gone. (Where no word was said this frame, as on a page drawn by
/// itself: as `pressed` gives them.)
pub fn page_keys(ctx: &egui::Context) -> Vec<Act> {
    live_page_keys(ctx, PageKeys::Page).unwrap_or_else(|| pressed(ctx).into_iter().filter(|a| moves_the_page(*a)).collect())
}

/// The page's own keys pressed, for one's own stats card: none unless they are the
/// card's this frame, and not gone.
pub fn card_keys(ctx: &egui::Context) -> Vec<Act> {
    live_page_keys(ctx, PageKeys::Card).unwrap_or_default()
}

/// Said when the person does something else than wait for a press to move something:
/// one's own card closed on purpose (Escape, a press off it, a link on it). A press
/// still waiting is let go, and moves nothing later.
pub fn let_go_of_page_keys(ctx: &egui::Context) {
    page_keys_gone(ctx, None);
}

/// Said by the card once it is drawn as whose the keys are for good: with more on it
/// than is in sight, or over the window, where it is a window itself. This frame's
/// keys were its to move by: used.
pub fn card_took_page_keys(ctx: &egui::Context) {
    page_keys_gone(ctx, Some(PageKeys::Card));
}

/// Said by the page as it moves by a press of its own keys: used.
pub fn page_took_page_keys(ctx: &egui::Context) {
    page_keys_gone(ctx, Some(PageKeys::Page));
}

/// Whether `act` still works under a window: the interface's size alone, which is the
/// window's too (and changes nothing behind it).
fn over_all(act: Act) -> bool {
    matches!(act, Act::Bigger | Act::Smaller | Act::NormalSize)
}

/// The shortcuts pressed this frame. While a text box has the focus, only those that
/// open a place (Ctrl+K, Ctrl+, …) count, so typing never plays, skips or mutes.
/// While a window is open over the app (see `hold`), only the size's: Q, M or L never
/// reach the queue, the volume or the song behind a dialog, and Ctrl+K never takes
/// the focus from a dialog's own text box.
pub fn pressed(ctx: &egui::Context) -> Vec<Act> {
    let mut acts = pressed_anywhere(ctx);
    if ctx.data(|d| d.get_temp::<bool>(held_id())).unwrap_or(false) {
        acts.retain(|a| over_all(*a));
    }
    acts
}

/// The page's own keys (PgDn, PgUp, Home, End): held back only while text is edited.
fn moves_the_page(act: Act) -> bool {
    matches!(act, Act::ScrollDown | Act::ScrollUp | Act::ScrollTop | Act::ScrollEnd)
}

/// `pressed`, whatever is open over the app. Only for what handles those windows
/// itself (`App::keys`: the shortcuts sheet is closed by its own shortcut).
pub fn pressed_anywhere(ctx: &egui::Context) -> Vec<Act> {
    // Any control with the keys on it (a button reached by Tab) keeps the single keys
    // (Space presses it); the page's own keys are kept only by a text box, the one
    // control that moves by them (to the start and end of its line). They stopped
    // working once a button or a switch had the keys.
    let typing = ctx.egui_wants_keyboard_input();
    let editing = typing && ctx.text_edit_focused();
    ctx.input(|i| {
        let m = i.modifiers;
        let held = if m.command && !m.alt && !m.shift {
            Some(Held::Ctrl)
        } else if m.alt && !m.command && !m.shift {
            Some(Held::Alt)
        } else if m.shift && !m.command && !m.alt {
            Some(Held::Shift)
        } else if !m.any() {
            Some(Held::Nothing)
        } else {
            None
        };
        ALL.iter()
            .filter(|s| (s.typing || !(if moves_the_page(s.act) { editing } else { typing })) && Some(s.held) == held && i.key_pressed(s.key))
            .map(|s| s.act)
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_down() -> egui::RawInput {
        let key = Key::PageDown;
        egui::RawInput { events: vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() }
    }

    /// A frame of `ctx`, what it draws let go of: what `add` gave in each pass of it.
    /// (Nothing is asserted in a frame: a panic in one ends the whole run.)
    fn frame<R>(ctx: &egui::Context, input: egui::RawInput, mut add: impl FnMut(&mut egui::Ui) -> R) -> Vec<R> {
        let mut gave = Vec::new();
        ctx.run_ui(input, |ui| gave.push(add(ui))).textures_delta.clear();
        gave
    }

    /// A frame of `ctx` drawn in two passes, the first thrown away: what `add` gave in
    /// each (told whether it is the first).
    fn twice<R>(ctx: &egui::Context, input: egui::RawInput, mut add: impl FnMut(&mut egui::Ui, bool) -> R) -> (R, R) {
        let mut first = true;
        let mut gave = frame(ctx, input, |ui| {
            if first {
                ui.ctx().request_discard("a test's second pass");
            }
            let gave = add(ui, first);
            first = false;
            gave
        });
        assert_eq!(gave.len(), 2, "the frame wasn't drawn in two passes");
        let second = gave.pop().unwrap();
        (gave.pop().unwrap(), second)
    }

    /// What the page and the card are given of the page's own keys, now.
    fn given(ctx: &egui::Context) -> (Vec<Act>, Vec<Act>) {
        (page_keys(ctx), card_keys(ctx))
    }

    const NONE: (Vec<Act>, Vec<Act>) = (Vec::new(), Vec::new());

    /// A press of the page's own keys that waits a frame is still there when that
    /// frame, or the next, is drawn in two passes: unused in the first pass, it is
    /// there in the second; used in the first, it is gone in the second and after.
    #[test]
    fn a_waiting_press_of_a_pages_key_outlasts_a_frame_drawn_twice_and_is_used_once() {
        for used_in_the_first in [false, true] {
            let ctx = egui::Context::default();
            let waited = twice(&ctx, page_down(), |_, _| {
                give_page_keys(&ctx, PageKeys::Wait);
                given(&ctx)
            });
            assert_eq!(waited, (NONE, NONE), "the press didn't wait");
            let got = twice(&ctx, Default::default(), |_, first| {
                give_page_keys(&ctx, PageKeys::Page);
                let got = page_keys(&ctx);
                if first && used_in_the_first {
                    page_took_page_keys(&ctx);
                }
                got
            });
            let second = if used_in_the_first { vec![] } else { vec![Act::ScrollDown] };
            assert_eq!(got, (vec![Act::ScrollDown], second), "used in the first pass: {used_in_the_first}");
            // (The page's still, and not used: no longer in the frame after.)
            let after = frame(&ctx, Default::default(), |_| {
                give_page_keys(&ctx, PageKeys::Page);
                page_keys(&ctx)
            });
            assert_eq!(after, vec![vec![]]);
        }
    }

    /// A press is used at most once, whatever the second pass of its frame says of
    /// whose it is: what the card took or let go of in the first pass never moves the
    /// page in the second, what the page moved by never moves the card, nor the page
    /// again; and none of it the frame after. (The page was given a press whatever
    /// became of it, and never said it had used one.)
    #[test]
    fn a_press_used_or_let_go_in_one_pass_moves_nothing_in_the_next() {
        type Does = fn(&egui::Context);
        let cases: [(&str, PageKeys, Does, PageKeys); 5] = [
            ("the card took it, then the page's", PageKeys::Card, card_took_page_keys, PageKeys::Page),
            ("the card took it, the card's still", PageKeys::Card, card_took_page_keys, PageKeys::Card),
            ("let go, then the page's", PageKeys::Card, let_go_of_page_keys, PageKeys::Page),
            ("the page moved by it, then the card's", PageKeys::Page, page_took_page_keys, PageKeys::Card),
            ("the page moved by it, the page's still", PageKeys::Page, page_took_page_keys, PageKeys::Page),
        ];
        let mut wrong = Vec::new();
        for (what, first_whose, does, then_whose) in cases {
            let ctx = egui::Context::default();
            let (first, second) = twice(&ctx, page_down(), |_, first| {
                give_page_keys(&ctx, if first { first_whose } else { then_whose });
                let got = given(&ctx);
                if first {
                    does(&ctx);
                }
                got
            });
            assert_eq!(first.0.len() + first.1.len(), 1, "{what}: the press wasn't given in the first pass");
            if second != NONE {
                wrong.push(format!("{what}: given again in the second pass, {second:?}"));
            }
            for whose in [PageKeys::Page, PageKeys::Card] {
                let later = frame(&ctx, Default::default(), |_| {
                    give_page_keys(&ctx, whose);
                    given(&ctx)
                });
                if later != vec![NONE] {
                    wrong.push(format!("{what}: given in a later frame, {later:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A press that comes under an open menu or window, or with a text box that has
    /// the keys by the second pass, is gone: the menu closed or the box left in the
    /// first pass, it moves nothing in the second, nor in the frame after. (It was
    /// kept for the second pass, and was the page's or the card's there.)
    #[test]
    fn a_press_under_a_menu_or_a_text_box_is_gone_for_good() {
        let mut wrong = Vec::new();
        for then_whose in [PageKeys::Page, PageKeys::Card, PageKeys::Wait] {
            let ctx = egui::Context::default();
            let got = twice(&ctx, page_down(), |_, first| {
                give_page_keys(&ctx, if first { PageKeys::Neither } else { then_whose });
                given(&ctx)
            });
            if got != (NONE, NONE) {
                wrong.push(format!("under a menu, then {then_whose:?}: given in its frame, {got:?}"));
            }
            for whose in [PageKeys::Page, PageKeys::Card] {
                let later = frame(&ctx, Default::default(), |_| {
                    give_page_keys(&ctx, whose);
                    given(&ctx)
                });
                if later != vec![NONE] {
                    wrong.push(format!("under a menu, then {then_whose:?}: given in a later frame, {later:?}"));
                }
            }
        }
        // A text box takes the keys in the first pass, after the keys were given out
        // and before anything moved by them.
        for whose in [PageKeys::Page, PageKeys::Card, PageKeys::Wait] {
            let ctx = egui::Context::default();
            let mut text = String::new();
            let (_, second) = twice(&ctx, page_down(), |ui, _| {
                give_page_keys(&ctx, whose);
                let got = (given(&ctx), ctx.text_edit_focused());
                ui.text_edit_singleline(&mut text).request_focus();
                got
            });
            assert!(second.1, "the text box didn't have the keys by the second pass");
            if second.0 != NONE {
                wrong.push(format!("{whose:?}: given under a text box in the second pass, {:?}", second.0));
            }
            let later = frame(&ctx, Default::default(), |_| {
                give_page_keys(&ctx, PageKeys::Page);
                given(&ctx)
            });
            if later != vec![NONE] {
                wrong.push(format!("{whose:?}, then a text box: given in the frame after, {later:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A waiting press is let go, never played later, once the person does something
    /// else: a text box has the keys by the next frame, or the card was closed on
    /// purpose (`let_go_of_page_keys`).
    #[test]
    fn a_waiting_press_of_a_pages_key_is_let_go_once_something_else_is_done() {
        // (What the page is given in the next frame: read in it, as the page reads it.)
        let next = |ctx: &egui::Context, add: &mut dyn FnMut(&mut egui::Ui)| {
            frame(ctx, Default::default(), |ui| {
                give_page_keys(ctx, PageKeys::Page);
                add(ui);
                page_keys(ctx)
            })
            .concat()
        };
        // It waits, and is the page's a frame on.
        let ctx = egui::Context::default();
        frame(&ctx, page_down(), |_| give_page_keys(&ctx, PageKeys::Wait));
        assert_eq!(next(&ctx, &mut |_| {}), vec![Act::ScrollDown]);
        // A text box takes the keys in the frame of the press: let go.
        let ctx = egui::Context::default();
        let mut text = String::new();
        frame(&ctx, page_down(), |ui| {
            give_page_keys(&ctx, PageKeys::Wait);
            ui.text_edit_singleline(&mut text).request_focus();
        });
        let got = next(&ctx, &mut |ui| {
            ui.text_edit_singleline(&mut text);
        });
        assert!(ctx.text_edit_focused());
        assert_eq!(got, vec![], "a press that waited moved the page under a text box");
        // The card closed on purpose in the frame of the press: let go.
        let ctx = egui::Context::default();
        frame(&ctx, page_down(), |_| {
            give_page_keys(&ctx, PageKeys::Card);
            let_go_of_page_keys(&ctx);
        });
        assert_eq!(next(&ctx, &mut |_| {}), vec![], "a press on a card closed on purpose moved the page");
    }

    #[test]
    fn no_two_shortcuts_share_keys() {
        for (n, a) in ALL.iter().enumerate() {
            for b in &ALL[n + 1..] {
                assert!(!(a.key == b.key && a.held == b.held), "{} and {} share keys", a.keys, b.keys);
            }
        }
    }

    /// What `pressed` makes of one key pressed with `modifiers`.
    fn press(key: Key, modifiers: egui::Modifiers) -> Vec<Act> {
        let ctx = egui::Context::default();
        let mut acts = Vec::new();
        let input = egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| acts = pressed(ui.ctx()));
        // (No painter here to take the font pictures: let go of them on purpose.)
        out.textures_delta.clear();
        acts
    }

    /// What `pressed` and `pressed_anywhere` make of one key pressed with `modifiers`
    /// while a window is open over the app (see `hold`).
    fn press_under(key: Key, modifiers: egui::Modifiers) -> (Vec<Act>, Vec<Act>) {
        let ctx = egui::Context::default();
        let mut acts = (Vec::new(), Vec::new());
        let input = egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            hold(ui.ctx(), true);
            acts = (pressed(ui.ctx()), pressed_anywhere(ui.ctx()));
            // (And `hit`, which the top bar and the theme's switch read.)
            for act in &acts.1 {
                assert_eq!(hit(ui.ctx(), *act), acts.0.contains(act), "{act:?}");
            }
            // Let go of, they work again.
            hold(ui.ctx(), false);
            assert_eq!(pressed(ui.ctx()), acts.1);
        });
        out.textures_delta.clear();
        acts
    }

    /// With a window open over the app no shortcut acts on what is behind it, read
    /// from anywhere: Q, M and L opened the queue, muted and liked the song under the
    /// shortcuts sheet, and Ctrl+K took the focus from a dialog's text box to the search
    /// box behind it. The size's still work (they are the window's too), and whoever
    /// handles the windows still sees every key.
    #[test]
    fn no_shortcut_reaches_under_a_window() {
        for s in &ALL {
            let modifiers = match s.held {
                Held::Nothing => egui::Modifiers::NONE,
                Held::Ctrl => egui::Modifiers::COMMAND,
                Held::Alt => egui::Modifiers::ALT,
                Held::Shift => egui::Modifiers::SHIFT,
            };
            let (under, anywhere) = press_under(s.key, modifiers);
            assert_eq!(anywhere, [s.act], "{}", s.keys);
            assert_eq!(under.contains(&s.act), s.group == SIZE, "{}", s.keys);
        }
        assert!(press_under(Key::Q, egui::Modifiers::NONE).0.is_empty());
        assert!(press_under(Key::K, egui::Modifiers::COMMAND).0.is_empty());
        // (With none open, as ever.)
        assert_eq!(press(Key::Q, egui::Modifiers::NONE), [Act::Queue]);
    }

    #[test]
    fn ctrl_with_equals_minus_and_nought_set_the_size() {
        assert_eq!(press(Key::Equals, egui::Modifiers::COMMAND), [Act::Bigger]);
        assert_eq!(press(Key::Plus, egui::Modifiers::COMMAND), [Act::Bigger]);
        assert_eq!(press(Key::Minus, egui::Modifiers::COMMAND), [Act::Smaller]);
        assert_eq!(press(Key::Num0, egui::Modifiers::COMMAND), [Act::NormalSize]);
        // Without Ctrl they are only keys.
        assert!(press(Key::Minus, egui::Modifiers::NONE).is_empty());
    }

    /// Ctrl+L goes to the search box, as Ctrl+K does; Ctrl+F to what finds things on the
    /// page. Neither is the plain key's (L likes the song), and both work while typing.
    #[test]
    fn ctrl_l_searches_and_ctrl_f_finds_on_the_page() {
        assert_eq!(press(Key::L, egui::Modifiers::COMMAND), [Act::Search]);
        assert_eq!(press(Key::F, egui::Modifiers::COMMAND), [Act::Find]);
        assert_eq!(press(Key::L, egui::Modifiers::NONE), [Act::Like]);
        assert!(press(Key::F, egui::Modifiers::NONE).is_empty());
        assert!(ALL.iter().filter(|s| s.held == Held::Ctrl && matches!(s.key, Key::L | Key::F)).all(|s| s.typing));
        // The page's box takes it where there is one; the search box anywhere else.
        // (That they do: `views::sweep`, by the app itself.)
        let views = include_str!("views.rs").replace("\r\n", "\n");
        assert!(views.contains("if keys::hit(ui.ctx(), Hot::Find) {\n                                        at.request_focus();"));
        assert_eq!(views[..views.find("#[cfg(test)]").unwrap()].matches("|| self.finds_up_top(ui.ctx())").count(), 2, "the search box, and its glass alone");
    }

    /// Each shortcut is shown with the modifier that works it: Command on a Mac, where
    /// `pressed` takes egui's `command` for `Held::Ctrl`, and Ctrl elsewhere.
    #[test]
    fn shortcuts_are_shown_with_the_modifier_that_works_them() {
        assert_eq!(CTRL, if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
        assert_eq!(ctrl!("K"), format!("{CTRL}+K"));
        let other = if cfg!(target_os = "macos") { "Ctrl+" } else { "Cmd+" };
        for s in &ALL {
            assert_eq!(s.held == Held::Ctrl, s.keys.starts_with(&format!("{CTRL}+")), "{}", s.keys);
            assert!(!s.keys.contains(other), "{}", s.keys);
            assert_eq!(s.held == Held::Alt, s.keys.starts_with(&format!("{ALT}+")), "{}", s.keys);
            assert!(!s.keys.contains(if cfg!(target_os = "macos") { "Alt+" } else { "Option+" }), "{}", s.keys);
            // (As pressed: the modifier shown is the one that does it.)
            if s.held == Held::Ctrl {
                assert!(press(s.key, egui::Modifiers::COMMAND).contains(&s.act), "{}", s.keys);
            }
        }
        assert_eq!(keys(Act::Search), "/");
        assert_eq!(keys(Act::Settings), format!("{CTRL}+,"));
        assert_eq!((alt!("←"), keys(Act::PageBack)), (format!("{ALT}+←").as_str(), format!("{ALT}+←").as_str()));
    }

    /// The sheet lists what the keys of `ALL` don't cover: Esc, the video's double-click and the wheel over the volume, each in a group the
    /// sheet draws, in words short enough to keep its keys beside them.
    #[test]
    fn the_sheet_lists_what_is_done_without_a_shortcut_of_the_list() {
        let listed: Vec<(&str, &str, &str)> = ALSO.iter().map(|a| (a.keys, a.what, a.group)).collect();
        assert_eq!(
            listed,
            [
                ("Scroll", "Volume, over its slider", PLAYBACK),
                ("Double-click", "Video full screen", PLAYBACK),
                ("Esc", "Close what's open", GOING),
            ]
        );
        for a in &ALSO {
            assert!([PLAYBACK, GOING, SIZE].contains(&a.group), "{}: in a group the sheet draws", a.what);
            assert!(a.what.chars().count() <= 24, "{}: short enough for its keys to fit beside it", a.what);
            assert!(ALL.iter().all(|s| s.keys != a.keys && s.what != a.what), "{}: not a second line for a shortcut of the list", a.what);
        }
        // The sheet draws them, and asks whether the keys that work anywhere do here.
        let views = include_str!("views.rs").replace("\r\n", "\n");
        let sheet = &views[views.find("fn shortcuts_ui(").unwrap()..];
        let sheet = &sheet[..sheet.find("\n    }\n").unwrap()];
        for needs in ["keys::ALSO.iter().filter(|a| a.group == group)", "crate::player::anywhere_note()", "keys::anywhere_words(cfg.global_keys, why_not)", "keys::anywhere_head(why_not)"] {
            assert!(sheet.contains(needs), "the sheet no longer has `{needs}`");
        }
        // And what it lists is so: Settings' search is on that key, the video goes
        // full screen on a double-click, the wheel over the volume turns it.
        let settings = include_str!("settings.rs").replace("\r\n", "\n");
        assert!(settings.contains("consume_key(egui::Modifiers::COMMAND, egui::Key::F)"));
        assert!(views.contains("if go.clicked() || pic.double_clicked() {\n                    self.set_video_full(&ctx, true);"));
        assert!(include_str!("views/narrow.rs").contains("let v = (self.volume + wheel * 0.05).clamp(0.0, 1.0);"));
    }

    /// The keys that work anywhere are only said to where they do: switched off, or
    /// on a desktop that can't pass them on (Wayland, a Mac that won't), the sheet
    /// says that instead, dims them, and promises nothing of the whole computer.
    #[test]
    fn keys_that_work_anywhere_are_promised_only_where_they_do() {
        let (works, dimmed) = anywhere_words(true, None);
        assert!(works.starts_with("These work over other apps and most games") && !dimmed);
        assert_eq!(anywhere_head(None), ANYWHERE);
        assert_eq!(ANYWHERE, format!("Anywhere on {}", crate::os::words(crate::os::HERE).your));
        let wayland = "On Wayland these only work while an X11 app is in front. The media keys work everywhere.";
        let (partly, dimmed) = anywhere_words(true, Some(wayland));
        assert!(partly.starts_with(wayland) && dimmed);
        assert!(!partly.contains("over other apps and most games"), "{partly}");
        assert_eq!(anywhere_head(Some(wayland)), "From other apps");
        assert!(!anywhere_head(Some(wayland)).contains("Anywhere"));
        let (off, dimmed) = anywhere_words(false, None);
        assert!(off.starts_with("Turned off in Settings") && dimmed);
        // Off is off, whatever else is so.
        assert_eq!(anywhere_words(false, Some(wayland)), anywhere_words(false, None));
        for (said, _) in [anywhere_words(true, None), anywhere_words(true, Some(wayland)), anywhere_words(false, None)] {
            assert!(said.ends_with("Single keys and arrows above work in noobify whenever you aren't typing."), "{said}");
        }
    }

    #[test]
    fn every_act_has_a_shortcut() {
        use Act::*;
        for act in [PlayPause, Next, Prev, Back5, Ahead5, Louder, Quieter, Mute, Shuffle, Repeat, Like, Search, Home, Dig, NowPlaying, Queue, Settings, Theme, PageBack, PageForward, Shortcuts, Bigger, Smaller, NormalSize] {
            assert!(!keys(act).is_empty(), "{act:?}");
        }
    }

    fn c(mods: &str, vk: u16) -> Combo {
        Combo { ctrl: mods.contains('c'), alt: mods.contains('a'), shift: mods.contains('s'), vk }
    }

    #[test]
    fn the_defaults_are_allowed_and_apart() {
        let chosen = Chosen::default();
        for g in &GLOBAL {
            assert_eq!(refuse(&chosen, g.act, g.default), None, "{}", g.default.name());
            assert_eq!(chosen.combo(g.act), g.default);
        }
        // Windows' and Linux's, as they were.
        assert_eq!(globals(false).map(|g| g.default.name_as(false)), ["Ctrl+Alt+F6", "Ctrl+Alt+F9", "Ctrl+Alt+F7", "Ctrl+Alt+F11", "Ctrl+Alt+F10", "Ctrl+Alt+Shift+F9", "Ctrl+Alt+Shift+F10", "Ctrl+Alt+Shift+F11"]);
        let mac = cfg!(target_os = "macos");
        assert_eq!(GLOBAL.map(|g| (g.act, g.default, g.repeat, g.what)), globals(mac).map(|g| (g.act, g.default, g.repeat, g.what)));
        assert_eq!(GLOBAL.map(|g| g.default.name()), globals(mac).map(|g| g.default.name_as(mac)));
    }

    /// A Mac's defaults: no F-key among them (a MacBook's F-keys are its media keys:
    /// F10 mutes, F11 and F12 are the volume), Ctrl+Option+Shift (Shift too: without
    /// it they are a window manager's) with a key that types nothing, each its own,
    /// and shown by the names a Mac's keyboard has.
    #[test]
    fn a_macs_defaults_are_off_the_f_keys_and_shown_as_a_mac_names_them() {
        let macs = globals(true);
        for (n, g) in macs.iter().enumerate() {
            let Combo { ctrl, alt, shift, vk } = g.default;
            assert!(!(0x70..=0x87).contains(&vk), "{} is an F-key", g.default.name_as(true));
            assert!(ctrl && alt && shift, "{} is without Shift", g.default.name_as(true));
            // (Nothing `refuse` turns away: a key that types nothing, none the system keeps.)
            assert!(matches!(vk, 0x08 | 0x0D | 0x20 | 0x22 | 0x25..=0x28), "{vk:#x}");
            assert!(macs[n + 1..].iter().all(|o| o.default != g.default), "{} twice", g.default.name_as(true));
            assert!(g.default.name_as(true).starts_with("Ctrl+Option+Shift+") && !g.default.name_as(true).contains("Alt"));
            // What each does, and whether it goes on while held, is as everywhere.
            let pc = &globals(false)[n];
            assert!(g.act == pc.act && g.repeat == pc.repeat && g.what == pc.what);
        }
        assert_eq!(macs.map(|g| g.default.name_as(true)), ["Ctrl+Option+Shift+Enter", "Ctrl+Option+Shift+→", "Ctrl+Option+Shift+←", "Ctrl+Option+Shift+↑", "Ctrl+Option+Shift+↓", "Ctrl+Option+Shift+Space", "Ctrl+Option+Shift+Backspace", "Ctrl+Option+Shift+PgDn"]);
        assert_eq!(c("cas", 0x77).name_as(true), "Ctrl+Option+Shift+F8");
        assert_eq!(c("cs", 0x77).name_as(true), "Ctrl+Shift+F8");
        assert_eq!(ALT, if cfg!(target_os = "macos") { "Option" } else { "Alt" });
        // Keys someone picked are theirs still: only one never picked follows the default.
        let mut chosen = Chosen::default();
        chosen.set(Anywhere::Louder, c("ca", 0x7A));
        if cfg!(target_os = "macos") {
            assert_eq!(chosen.combo(Anywhere::Louder), c("ca", 0x7A));
            assert_eq!(chosen.combo(Anywhere::Quieter), c("cas", 0x28));
        } else {
            assert_eq!(chosen.combo(Anywhere::Quieter), c("ca", 0x79));
        }
        // Windows' and Linux's are without Shift, as they were; the overlay's have it.
        assert!(globals(false).iter().enumerate().all(|(i, g)| g.default.ctrl && g.default.alt && g.default.shift == (i >= 5)));
        let kept: Chosen = serde_json::from_str(r#"{"louder":{"ctrl":true,"alt":true,"shift":false,"vk":122}}"#).unwrap();
        assert_eq!(kept.combo(Anywhere::Louder), c("ca", 0x7A));
    }

    #[test]
    fn refuses_what_would_go_wrong() {
        let none = Chosen::default();
        let refused = |combo| refuse(&none, Anywhere::PlayPause, combo).is_some();
        // No modifier, or one alone: typing and every app's own shortcuts.
        assert!(refused(c("", 0x20)));
        assert!(refused(c("", 0x77)));
        assert!(refused(c("c", 0x43)));
        assert!(refused(c("a", 0x73)));
        assert!(refused(c("s", 0x41)));
        // AltGr: Ctrl+Alt with a letter or number types a character.
        assert!(refused(c("ca", 0x51)));
        assert!(refused(c("ca", 0x32)));
        assert!(refused(c("cas", 0x45)));
        // Windows' own.
        assert!(refused(c("ca", 0x2E)));
        assert!(refused(c("cs", 0x1B)));
        assert!(refused(c("ca", 0x09)));
        assert!(refused(c("ca", 0x23)));
        assert!(refused(c("cs", 0x7B)));
        assert!(refused(c("ca", 0x2C)));
        // Allowed: two or more modifiers with a key that types nothing, or Ctrl+Shift
        // and Alt+Shift with a letter (no AltGr there).
        assert!(!refused(c("cs", 0x77)));
        // (On a Mac one of noobify's own has these: free once that one is moved.)
        let mut moved = Chosen::default();
        if let Some(g) = GLOBAL.iter().find(|g| g.default == c("cas", 0x20)) {
            moved.set(g.act, c("cs", 0x78));
        }
        assert_eq!(refuse(&moved, Anywhere::PlayPause, c("cas", 0x20)), None);
        assert!(!refused(c("ca", 0x21)));
        assert!(!refused(c("cs", 0x50)));
        assert!(!refused(c("as", 0x50)));
    }

    #[test]
    fn refuses_keys_another_one_has() {
        let mut chosen = Chosen::default();
        let why = refuse(&chosen, Anywhere::PlayPause, GLOBAL[1].default).unwrap();
        assert!(why.contains("next song"), "{why}");
        // Its own keys again are fine, and once moved, the old keys are free.
        assert_eq!(refuse(&chosen, Anywhere::Next, GLOBAL[1].default), None);
        chosen.set(Anywhere::Next, c("cs", 0x78));
        assert_eq!(refuse(&chosen, Anywhere::PlayPause, GLOBAL[1].default), None);
    }

    #[test]
    fn only_picked_keys_are_kept() {
        let mut chosen = Chosen::default();
        chosen.set(Anywhere::Louder, c("cs", 0x79));
        assert_eq!(chosen.combo(Anywhere::Louder), c("cs", 0x79));
        assert!(!chosen.all_default());
        // Picked back to the default, it follows the default again.
        chosen.set(Anywhere::Louder, global(Anywhere::Louder).default);
        assert!(chosen.all_default());
    }

    #[test]
    fn old_configs_load() {
        // Before the keys could be picked there was nothing; partly picked keeps the rest.
        let cfg: crate::config::Config = serde_json::from_str(r#"{"global_keys": true}"#).unwrap();
        assert!(cfg.anywhere_keys.all_default());
        let chosen: Chosen = serde_json::from_str(r#"{"next": {"ctrl": true, "alt": false, "shift": true, "vk": 120}}"#).unwrap();
        assert_eq!(chosen.combo(Anywhere::Next), c("cs", 120));
        assert_eq!(chosen.combo(Anywhere::Prev), global(Anywhere::Prev).default);
    }

    #[test]
    fn mods_and_names() {
        assert_eq!(c("a", 0).mods(), 1);
        assert_eq!(c("c", 0).mods(), 2);
        assert_eq!(c("s", 0).mods(), 4);
        assert_eq!(c("cas", 0x77).name_as(false), "Ctrl+Alt+Shift+F8");
        assert_eq!(c("cas", 0x77).name(), format!("Ctrl+{ALT}+Shift+F8"));
        assert_eq!(c("cs", 0x22).name(), "Ctrl+Shift+PgDn");
    }

    #[test]
    fn keys_from_egui() {
        assert_eq!(vk_of(Key::Space, Some(Key::Space)), Some(0x20));
        assert_eq!(vk_of(Key::F8, None), Some(0x77));
        assert_eq!(vk_of(Key::F24, None), Some(0x87));
        assert_eq!(vk_of(Key::ArrowDown, None), Some(0x28));
        // A letter by what it types (AZERTY's A is where QWERTY has Q).
        assert_eq!(vk_of(Key::A, Some(Key::Q)), Some(0x41));
        // Shift+1 types "!", but the key is 1.
        assert_eq!(vk_of(Key::Exclamationmark, Some(Key::Num1)), Some(0x31));
        assert_eq!(vk_of(Key::Comma, Some(Key::Comma)), None);
    }
}
