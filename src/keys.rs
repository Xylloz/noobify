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
//! most games: Ctrl+Alt with Space or an arrow (see `player::media_keys`).

use eframe::egui::{self, Key};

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
    Home,
    Dig,
    NowPlaying,
    Queue,
    Settings,
    Theme,
    PageBack,
    PageForward,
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

/// Every shortcut, in the order the sheet lists them.
pub const ALL: [Shortcut; 27] = [
    s(Act::PlayPause, Key::Space, Held::Nothing, "Space", "Play or pause", PLAYBACK, false),
    s(Act::Next, Key::ArrowRight, Held::Ctrl, "Ctrl+→", "Next song (or chapter)", PLAYBACK, false),
    s(Act::Prev, Key::ArrowLeft, Held::Ctrl, "Ctrl+←", "Previous song (or chapter)", PLAYBACK, false),
    s(Act::Ahead5, Key::ArrowRight, Held::Nothing, "→", "Forward 5 seconds", PLAYBACK, false),
    s(Act::Back5, Key::ArrowLeft, Held::Nothing, "←", "Back 5 seconds", PLAYBACK, false),
    s(Act::Louder, Key::ArrowUp, Held::Nothing, "↑", "Volume up", PLAYBACK, false),
    s(Act::Quieter, Key::ArrowDown, Held::Nothing, "↓", "Volume down", PLAYBACK, false),
    s(Act::Mute, Key::M, Held::Nothing, "M", "Mute or unmute", PLAYBACK, false),
    s(Act::Shuffle, Key::S, Held::Ctrl, "Ctrl+S", "Shuffle, smart shuffle or off", PLAYBACK, false),
    s(Act::Repeat, Key::R, Held::Ctrl, "Ctrl+R", "Repeat: off, all, this song", PLAYBACK, false),
    s(Act::Like, Key::L, Held::Nothing, "L", "Save the song, or unsave it", PLAYBACK, false),
    s(Act::Home, Key::H, Held::Nothing, "H", "Home", GOING, false),
    s(Act::Dig, Key::D, Held::Nothing, "D", "Dig", GOING, false),
    s(Act::NowPlaying, Key::N, Held::Nothing, "N", "Now Playing, and back", GOING, false),
    s(Act::Search, Key::Slash, Held::Nothing, "/", "Search", GOING, false),
    s(Act::Search, Key::K, Held::Ctrl, "Ctrl+K", "Search", GOING, true),
    s(Act::Queue, Key::Q, Held::Nothing, "Q", "Show or hide the queue", GOING, false),
    s(Act::PageBack, Key::ArrowLeft, Held::Alt, "Alt+←", "Back (or the mouse's back button)", GOING, false),
    s(Act::PageForward, Key::ArrowRight, Held::Alt, "Alt+→", "Forward", GOING, false),
    s(Act::Settings, Key::Comma, Held::Ctrl, "Ctrl+,", "Settings", GOING, true),
    s(Act::Theme, Key::T, Held::Ctrl, "Ctrl+T", "Next theme", GOING, false),
    s(Act::Shortcuts, Key::Slash, Held::Ctrl, "Ctrl+/", "These shortcuts", GOING, true),
    // The same as Ctrl+/, for whoever reaches for "?" as in many apps.
    s(Act::Shortcuts, Key::Questionmark, Held::Shift, "?", "These shortcuts", GOING, false),
    // As in a browser: Ctrl with = (where + is, unshifted), -, and 0. The number pad's
    // + and - too. (Interface size in Settings; see `scale`.)
    s(Act::Bigger, Key::Equals, Held::Ctrl, "Ctrl+=", "Everything larger", SIZE, true),
    s(Act::Bigger, Key::Plus, Held::Ctrl, "Ctrl++", "Everything larger", SIZE, true),
    s(Act::Smaller, Key::Minus, Held::Ctrl, "Ctrl+-", "Everything smaller", SIZE, true),
    s(Act::NormalSize, Key::Num0, Held::Ctrl, "Ctrl+0", "The usual size", SIZE, true),
];

pub const ANYWHERE: &str = "Anywhere on your PC";

/// What a shortcut that works anywhere does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anywhere {
    PlayPause,
    Prev,
    Next,
    Louder,
    Quieter,
}

/// A shortcut that works whichever window is in front: Ctrl+Alt and `vk`, a Windows
/// virtual-key code. `repeat` ones go on while held (the volume).
pub struct Global {
    pub act: Anywhere,
    pub vk: u16,
    pub repeat: bool,
    pub keys: &'static str,
    pub what: &'static str,
}

pub const GLOBAL: [Global; 5] = [
    Global { act: Anywhere::PlayPause, vk: 0x20, repeat: false, keys: "Ctrl+Alt+Space", what: "Play or pause" },
    Global { act: Anywhere::Next, vk: 0x27, repeat: false, keys: "Ctrl+Alt+→", what: "Next song" },
    Global { act: Anywhere::Prev, vk: 0x25, repeat: false, keys: "Ctrl+Alt+←", what: "Previous song" },
    Global { act: Anywhere::Louder, vk: 0x26, repeat: true, keys: "Ctrl+Alt+↑", what: "noobify louder" },
    Global { act: Anywhere::Quieter, vk: 0x28, repeat: true, keys: "Ctrl+Alt+↓", what: "noobify quieter" },
];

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

/// The shortcuts pressed this frame. While a text box has the focus, only those that
/// open a place (Ctrl+K, Ctrl+, …) count, so typing never plays, skips or mutes.
pub fn pressed(ctx: &egui::Context) -> Vec<Act> {
    let typing = ctx.egui_wants_keyboard_input();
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
            .filter(|s| (s.typing || !typing) && Some(s.held) == held && i.key_pressed(s.key))
            .map(|s| s.act)
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn ctrl_with_equals_minus_and_nought_set_the_size() {
        assert_eq!(press(Key::Equals, egui::Modifiers::COMMAND), [Act::Bigger]);
        assert_eq!(press(Key::Plus, egui::Modifiers::COMMAND), [Act::Bigger]);
        assert_eq!(press(Key::Minus, egui::Modifiers::COMMAND), [Act::Smaller]);
        assert_eq!(press(Key::Num0, egui::Modifiers::COMMAND), [Act::NormalSize]);
        // Without Ctrl they are only keys.
        assert!(press(Key::Minus, egui::Modifiers::NONE).is_empty());
    }

    #[test]
    fn every_act_has_a_shortcut() {
        use Act::*;
        for act in [PlayPause, Next, Prev, Back5, Ahead5, Louder, Quieter, Mute, Shuffle, Repeat, Like, Search, Home, Dig, NowPlaying, Queue, Settings, Theme, PageBack, PageForward, Shortcuts, Bigger, Smaller, NormalSize] {
            assert!(!keys(act).is_empty(), "{act:?}");
        }
    }
}
