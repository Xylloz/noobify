//! Keyboard shortcuts: one list, read by the key handling, the shortcut sheet
//! (Ctrl+/) and the hints in tooltips, so the three can never disagree.
//!
//! The choices follow what people know from other players and from Windows: Space
//! plays, the arrows seek, Ctrl with the arrows skips and sets the volume, Alt with
//! them goes back and forward like a browser. Single letters (M, L, Q) only work
//! while nothing is being typed; the Ctrl ones that open a place work while typing too.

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

/// Every shortcut, in the order the sheet lists them.
pub const ALL: [Shortcut; 22] = [
    s(Act::PlayPause, Key::Space, Held::Nothing, "Space", "Play or pause", PLAYBACK, false),
    s(Act::Next, Key::ArrowRight, Held::Ctrl, "Ctrl+→", "Next song (or chapter)", PLAYBACK, false),
    s(Act::Prev, Key::ArrowLeft, Held::Ctrl, "Ctrl+←", "Previous song (or chapter)", PLAYBACK, false),
    s(Act::Ahead5, Key::ArrowRight, Held::Nothing, "→", "Forward 5 seconds", PLAYBACK, false),
    s(Act::Back5, Key::ArrowLeft, Held::Nothing, "←", "Back 5 seconds", PLAYBACK, false),
    s(Act::Louder, Key::ArrowUp, Held::Ctrl, "Ctrl+↑", "Volume up", PLAYBACK, false),
    s(Act::Quieter, Key::ArrowDown, Held::Ctrl, "Ctrl+↓", "Volume down", PLAYBACK, false),
    s(Act::Mute, Key::M, Held::Nothing, "M", "Mute or unmute", PLAYBACK, false),
    s(Act::Shuffle, Key::S, Held::Ctrl, "Ctrl+S", "Shuffle on or off", PLAYBACK, false),
    s(Act::Repeat, Key::R, Held::Ctrl, "Ctrl+R", "Repeat: off, all, this song", PLAYBACK, false),
    s(Act::Like, Key::L, Held::Nothing, "L", "Save the song, or unsave it", PLAYBACK, false),
    s(Act::Search, Key::K, Held::Ctrl, "Ctrl+K", "Search", GOING, true),
    s(Act::Home, Key::Num1, Held::Ctrl, "Ctrl+1", "Home", GOING, true),
    s(Act::Dig, Key::Num2, Held::Ctrl, "Ctrl+2", "Dig", GOING, true),
    s(Act::NowPlaying, Key::Num3, Held::Ctrl, "Ctrl+3", "Now Playing", GOING, true),
    s(Act::Queue, Key::Q, Held::Nothing, "Q", "Show or hide the queue", GOING, false),
    s(Act::PageBack, Key::ArrowLeft, Held::Alt, "Alt+←", "Back (or the mouse's back button)", GOING, false),
    s(Act::PageForward, Key::ArrowRight, Held::Alt, "Alt+→", "Forward", GOING, false),
    s(Act::Settings, Key::Comma, Held::Ctrl, "Ctrl+,", "Settings", GOING, true),
    s(Act::Theme, Key::T, Held::Ctrl, "Ctrl+T", "Next theme", GOING, false),
    s(Act::Shortcuts, Key::Slash, Held::Ctrl, "Ctrl+/", "These shortcuts", GOING, true),
    // The same as Ctrl+/, for whoever reaches for "?" as in many apps.
    s(Act::Shortcuts, Key::Questionmark, Held::Shift, "?", "These shortcuts", GOING, false),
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

    #[test]
    fn every_act_has_a_shortcut() {
        use Act::*;
        for act in [PlayPause, Next, Prev, Back5, Ahead5, Louder, Quieter, Mute, Shuffle, Repeat, Like, Search, Home, Dig, NowPlaying, Queue, Settings, Theme, PageBack, PageForward, Shortcuts] {
            assert!(!keys(act).is_empty(), "{act:?}");
        }
    }
}
