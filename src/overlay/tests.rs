//! The overlay's tests: what is kept, who has the pointer, how often it is drawn, where it
//! goes, and, pixel by pixel, whether it can be read on white and on black.

use super::draw::{self, Face, Music, Seen};
use super::look::{self, Dress, Kept, Layout, Moving, Pace, Place, Preset, Size, Surface};
use super::{ASIDE, ASKED, Aside, Feed, KEPT, ghost, home, meant_for_main, menu, opened, pressed, resized, system, tray, ways_back};
use crate::Locked;
use crate::keys::Anywhere;
use crate::pin::{Monitor, brought_back, monitor_of, snapped};
use crate::theme;
use eframe::egui::{self, Color32, Rect, pos2, vec2};
use ghost::{By, Hatch};
use serde_json::json;
use std::sync::{Arc, Mutex, MutexGuard};

/// What the overlay keeps is the whole program's: one test at a time, each from the start.
fn alone(kept: Kept) -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let held = ONE.lock().unwrap_or_else(|e| e.into_inner());
    crate::config::update(|c| c.overlay = kept.clone());
    *KEPT.locked() = Some(kept);
    *ASIDE.locked() = None;
    ASKED.locked().clear();
    held
}

fn ghost_now() -> bool {
    super::now(|k| k.click_through)
}

// ---- What is kept

/// Settings from before there was an overlay read as they did, and nothing of it is written
/// until something of it is picked.
#[test]
fn settings_from_before_the_overlay_are_as_they_were() {
    let old = json!({ "theme": 4, "volume": 0.4, "mini_pos": [812.0, 44.0], "pin": true });
    let cfg: crate::config::Config = serde_json::from_value(old).unwrap();
    assert_eq!((cfg.theme, cfg.mini_pos, cfg.pin), (4, Some([812.0, 44.0]), true));
    assert!(cfg.overlay.is_default() && !cfg.overlay.on && !cfg.overlay.click_through && !cfg.to_tray);
    let out = serde_json::to_value(&cfg).unwrap();
    assert!(out.get("overlay").is_none() && out.get("to_tray").is_none(), "{out}");
    assert_eq!(out["mini_pos"], json!([812.0, 44.0]));
}

/// All of it comes back as it was left, each monitor with its own place and look; and a part
/// that makes no sense (a later noobify's, or a slip of the hand) costs only itself.
#[test]
fn every_part_of_the_overlay_is_kept_and_a_bad_one_costs_only_itself() {
    let mut kept = Kept { on: true, viz: 2, snap: false, hide_controls: false, strip_hides: true, lyric: true, with_themes: true, click_through: true, ..Default::default() };
    for (i, (layout, surface)) in Layout::ALL.into_iter().zip(Surface::ALL).enumerate() {
        kept.dress = Dress { layout, surface, size: Size::ALL[i % 3], opacity: 25 + 15 * i as u8 };
        kept.left(&format!("monitor {i}"), [10 * i as i32, -5], (i % 2 == 0).then_some(180 + i as i32));
    }
    let back: Kept = serde_json::from_value(serde_json::to_value(&kept).unwrap()).unwrap();
    assert_eq!(back, kept);
    assert_eq!((back.places.len(), back.places[0].monitor.as_str(), back.places[0].at), (5, "monitor 4", [40, -5]));
    let odd = json!({ "theme": 3, "overlay": {
        "on": true, "layout": "hologram", "surface": "wireframe", "size": 9, "opacity": 3,
        "places": [{ "monitor": "a", "at": [1, 2], "layout": "album-card" }, "nothing", { "monitor": 4 }],
    } });
    let cfg: crate::config::Config = serde_json::from_value(odd).unwrap();
    let k = cfg.overlay;
    assert_eq!((cfg.theme, k.on, k.dress), (3, true, Dress { layout: Layout::CompactStrip, surface: Surface::Wireframe, size: Size::Medium, opacity: 25 }));
    assert_eq!(k.places, [Place { monitor: "a".into(), at: [1, 2], wide: None, dress: Dress { layout: Layout::AlbumCard, ..Default::default() } }]);
    let cfg: crate::config::Config = serde_json::from_value(json!({ "theme": 3, "overlay": "gone" })).unwrap();
    assert!(cfg.theme == 3 && cfg.overlay.is_default());
}

/// Brought to a monitor it has been on, it looks as it did there; to a new one, as it does.
#[test]
fn each_monitor_has_its_own_look() {
    let mut k = Kept::default();
    k.left("game", [5, 5], None);
    k.dress = Dress { layout: Layout::AlbumCard, surface: Surface::ArtBlur, size: Size::Large, opacity: 60 };
    k.left("desk", [9, 9], None);
    k.arrives("game");
    assert_eq!(k.dress, Dress::default());
    k.arrives("desk");
    assert_eq!((k.dress.layout, k.dress.size, k.dress.opacity), (Layout::AlbumCard, Size::Large, 60));
    let was = k.dress;
    k.arrives("a new one");
    assert_eq!(k.dress, was);
}

/// A theme carries the overlay's layout and surface, and never where it is, whether it is
/// on, or whether clicks go through it.
#[test]
fn a_theme_brings_a_layout_and_a_surface_and_nothing_else() {
    use crate::themes::Look;
    let mine = Kept { on: true, click_through: true, snap: false, viz: 5, hide_controls: false, dress: Dress { size: Size::Large, opacity: 40, ..Default::default() }, ..Default::default() };
    let mut mine = Kept { ..mine };
    mine.left("game", [31, 77], None);
    let mut cfg = crate::config::Config { overlay: mine.clone(), ..Default::default() };
    cfg.anywhere_keys = serde_json::from_value(json!({})).unwrap_or_default();
    let keys = serde_json::to_value(&cfg).unwrap()["anywhere_keys"].clone();
    let theirs = Look { theme: 6, overlay: Some(Preset { layout: Layout::LyricsBar, surface: Surface::Wireframe }), ..Default::default() };
    // (Through the file a theme is sent as.)
    let read = Look::read(&theirs.json()).unwrap();
    assert_eq!(read.overlay, theirs.overlay);
    read.put(&mut cfg);
    let mut want = mine.clone();
    (want.dress.layout, want.dress.surface) = (Layout::LyricsBar, Surface::Wireframe);
    want.places[0].dress = want.dress;
    assert_eq!(cfg.overlay, want);
    assert_eq!(cfg.overlay.places[0].at, [31, 77]);
    assert_eq!(serde_json::to_value(&cfg).unwrap()["anywhere_keys"], keys);
    // One without leaves the overlay be, as does one whose part makes no sense.
    for part in [None, Some(json!({ "layout": "hologram", "surface": "wireframe" })), Some(json!(7))] {
        let mut v = Look { theme: 6, ..Default::default() }.json();
        assert!(v.get("overlay").is_none(), "none is written where none was picked");
        if let Some(part) = part {
            v["overlay"] = part;
        }
        let mut cfg = crate::config::Config { overlay: mine.clone(), ..Default::default() };
        let look = Look::read(&v).unwrap();
        look.put(&mut cfg);
        assert_eq!((look.overlay, &cfg.overlay), (None, &mine));
    }
    // Carried only where that is asked for.
    let of = |with_themes| Look::of(&crate::config::Config { overlay: Kept { with_themes, ..mine.clone() }, ..Default::default() }).overlay;
    assert_eq!((of(false), of(true)), (None, Some(Preset { layout: Layout::CompactStrip, surface: Surface::MatchTheme })));
}

// ---- Clicks going through, and the ways back

/// The window's style on Windows: never one that takes the focus, whatever else sets it, and
/// see-through to clicks exactly while they are to go through.
#[test]
fn the_window_never_takes_the_focus_and_passes_clicks_only_when_asked() {
    use ghost::*;
    const ACCEPTFILES: u32 = 0x10;
    // (As a window library sets it: anew each time, without what it doesn't know of.)
    for asked in [0, ACCEPTFILES, WS_EX_APPWINDOW, WS_EX_TOPMOST | WS_EX_APPWINDOW, WS_EX_TRANSPARENT | WS_EX_LAYERED, WS_EX_TRANSPARENT, u32::MAX] {
        for passes in [false, true] {
            let style = ex_style(asked, passes, false);
            for bit in [WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST] {
                assert_ne!(style & bit, 0, "{asked:#x} {passes} {bit:#x}");
            }
            assert_eq!(style & WS_EX_APPWINDOW, 0, "never on the taskbar");
            assert_eq!(style & WS_EX_TRANSPARENT != 0, passes, "{asked:#x}");
            assert!(!passes || style & WS_EX_LAYERED != 0, "Windows passes clicks through a layered window only");
            assert_eq!(style & ACCEPTFILES, asked & ACCEPTFILES, "what it says nothing of is left be");
            assert_eq!(ex_style(style, passes, false), style, "set again, it stays so");
        }
    }
    // Its menu has the focus as a menu does.
    assert_eq!(ex_style(WS_EX_NOACTIVATE, false, true) & WS_EX_NOACTIVATE, 0);
}

/// It opens without the focus, on top, off the taskbar, with nothing round it.
#[test]
fn it_opens_without_taking_the_focus() {
    let _one = alone(Kept { on: true, ..Default::default() });
    let b = opened();
    assert_eq!((b.active, b.taskbar, b.decorations, b.transparent, b.has_shadow, b.resizable), (Some(false), Some(false), Some(false), Some(true), Some(false), Some(false)));
    assert_eq!(b.window_level, Some(egui::WindowLevel::AlwaysOnTop));
    assert_eq!(b.position, None, "a place said again would put it back there each frame");
    // Every size there is comes out as the window's.
    for layout in Layout::ALL {
        for size in Size::ALL {
            super::change(|k| (k.dress.layout, k.dress.size) = (layout, size));
            assert_eq!(opened().inner_size, Some((layout.size() * size.times()).round() + vec2(2.0, 2.0) * look::ROOM));
        }
    }
}

/// Alt held over it gives it back for as long, and what is dragged stays held.
#[test]
fn alt_held_over_it_gives_it_back_for_as_long() {
    let h = |ghost, alt, over, held| Hatch { ghost, alt, over, held };
    for (alt, over, held) in [(false, false, false), (true, false, false), (false, true, false), (true, true, true)] {
        assert!(!h(false, alt, over, held).passes() && !h(false, alt, over, held).lent(), "off, it is a window as any");
    }
    assert!(h(true, false, true, false).passes(), "pointed at, clicks go through");
    assert!(h(true, true, false, false).passes(), "Alt held somewhere else is somebody else's");
    assert!(!h(true, true, true, false).passes() && h(true, true, true, false).lent());
    // Dragged with Alt, the pointer runs ahead of it, and Alt may be let go of first.
    assert!(!h(true, true, false, true).passes() && !h(true, false, false, true).passes());
    assert!(h(true, false, true, false).passes(), "and let go of, it is the game's again");
    assert!(ghost::within([10, 10, 20, 20], [10, 19]) && !ghost::within([10, 10, 20, 20], [20, 10]));
    assert!(ghost::within([-1920, 0, -1580, 76], [-1600, 40]), "on a monitor to the left");
}

/// The three ways back, each on its own, from the same place; and the tray's never turns it
/// on.
#[test]
fn click_through_has_three_ways_back() {
    let _one = alone(Kept { on: true, ..Default::default() });
    // The shortcut turns it on and off.
    assert!(pressed(Anywhere::ClickThrough) && ghost_now());
    assert!(pressed(Anywhere::ClickThrough) && !ghost_now());
    // The tray's line, there exactly while it is on.
    let line = |ghost| tray::menu(true, ghost).into_iter().find(|l| l.0 == tray::Item::ClickThrough).unwrap();
    assert_eq!((line(true).1, line(true).2, line(false).2), ("Disable Click-Through", true, false));
    pressed(Anywhere::ClickThrough);
    super::from_tray(tray::Item::ClickThrough);
    assert!(!ghost_now());
    super::from_tray(tray::Item::ClickThrough);
    assert!(!ghost_now(), "the tray only ever turns it off");
    // Alt, whatever is kept.
    super::click_through(By::Menu);
    assert!(ghost_now());
    let hatch = Hatch { ghost: ghost_now(), alt: true, over: true, held: false };
    assert!(!hatch.passes() && ghost_now(), "Alt changes nothing that is kept");
    // It is in the settings, for the next start, and so is its end.
    assert!(crate::config::load().overlay.click_through);
    super::from_tray(tray::Item::ClickThrough);
    assert!(!crate::config::load().overlay.click_through);
}

/// Every time click-through comes on, by whichever way, the ways back are said; and not as
/// it goes.
#[test]
fn the_ways_back_are_said_as_click_through_begins() {
    let _one = alone(Kept { on: true, ..Default::default() });
    for by in [By::Shortcut, By::Menu, By::Settings] {
        super::click_through(by);
        let said = ASIDE.locked().clone();
        let Some(Aside::Said(words, _)) = said else { panic!("nothing said by {by:?}") };
        assert_eq!(words, ways_back());
        super::click_through(by);
        assert!(!ghost_now() && ASIDE.locked().is_none(), "{by:?}");
    }
    // With the shortcut in it only where that works.
    assert_eq!(ghost::told(Some("Ctrl+F10"), true), format!("Clicks now go through the overlay. Press Ctrl+F10 to turn it off, or hold {} over the overlay to use it.", crate::keys::ALT));
    assert!(ghost::told(None, true).contains("turn it off in Settings"));
    // With no overlay there, the shortcut has nothing to act on.
    super::show(false);
    super::click_through(By::Shortcut);
    assert!(!ghost_now() && ASIDE.locked().is_none());
}

/// Alt is a way back only where it can be seen that it is held, which under Wayland it
/// can't: there it isn't named, and there is still a way.
#[test]
fn alt_is_named_only_where_it_can_be_seen() {
    let alt = format!("old {}", crate::keys::ALT);
    for keys in [Some("Ctrl+F10"), None] {
        assert!(ghost::told(keys, true).contains(&alt));
        let words = ghost::told(keys, false);
        assert!(!words.contains(crate::keys::ALT) && words.contains(keys.unwrap_or("Settings, Overlay")), "{words}");
    }
    let on = |s: &'static str| Some(std::ffi::OsStr::new(s));
    assert!(!system::sees_beside(on("wayland-0")) && system::sees_beside(on("")) && system::sees_beside(None));
    // And what is said here is what holds here.
    let wayland = cfg!(all(unix, not(target_os = "macos"))) && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty());
    assert_eq!(ways_back().contains(&alt), !wayland, "{}", ways_back());
}

/// The overlay's own shortcuts do what they say, and any other is not its.
#[test]
fn its_shortcuts_show_it_and_go_through_its_layouts() {
    let _one = alone(Kept::default());
    assert!(pressed(Anywhere::OverlayLayout), "taken, though there is nothing to change");
    assert_eq!(super::now(|k| k.dress.layout), Layout::CompactStrip);
    assert!(pressed(Anywhere::Overlay) && super::shown());
    let mut seen = Vec::new();
    for _ in 0..5 {
        pressed(Anywhere::OverlayLayout);
        seen.push(super::now(|k| k.dress.layout));
    }
    assert_eq!(seen, [Layout::AlbumCard, Layout::LyricsBar, Layout::PureText, Layout::MicroPill, Layout::CompactStrip]);
    assert!(pressed(Anywhere::Overlay) && !super::shown());
    for act in crate::keys::GLOBAL.map(|g| g.act) {
        let its = matches!(act, Anywhere::Overlay | Anywhere::ClickThrough | Anywhere::OverlayLayout);
        assert_eq!(pressed(act), its, "{act:?}");
    }
    super::show(false);
    assert_eq!(tray::menu(false, false)[0].1, "Show Overlay");
    assert_eq!(tray::menu(true, false)[0].1, "Hide Overlay");
    for item in tray::Item::ALL {
        assert_eq!(tray::Item::numbered(item.number()), Some(item));
    }
    assert_eq!(tray::Item::numbered(0), None);
}

/// Nothing of any other program is touched: no hook is set, no code is put into one, and no
/// graphics call is caught. (Anti-cheats look for just these.)
#[test]
fn nothing_of_a_game_is_touched() {
    let files = [
        ("overlay.rs", include_str!("../overlay.rs")),
        ("ghost.rs", include_str!("ghost.rs")),
        ("system.rs", include_str!("system.rs")),
        ("tray.rs", include_str!("tray.rs")),
        ("draw.rs", include_str!("draw.rs")),
        ("menu.rs", include_str!("menu.rs")),
    ];
    for (name, src) in files {
        for no in ["SetWindowsHook", "SetWinEventHook", "CreateRemoteThread", "WriteProcessMemory", "ReadProcessMemory", "OpenProcess", "VirtualAllocEx", "LoadLibrary", "Direct3D", "D3D11", "D3D12", "Dxgi", "vkQueuePresent", "RegisterRawInputDevices", "BlockInput", "SendInput"] {
            assert!(!src.contains(no), "{name}: {no}");
        }
    }
    // And no color of its own: all are the theme's as it is now.
    for (name, src) in [files[4], files[5]] {
        for no in ["from_rgb(", "from_rgba", "from_gray(", "Rgba::", "hex_color"] {
            assert!(!src.contains(no), "{name}: {no}");
        }
    }
}

// ---- Where it goes

fn monitor(name: &str, [l, t, r, b]: [i32; 4], scale: f32) -> Monitor {
    Monitor::new(name.into(), [l, t, r, b], [l, t, r, b - (40.0 * scale) as i32], scale)
}

/// Each time it opens it is where it was left, on the monitor it was left on; with that one
/// unplugged, on one that is there, and back once it is plugged in again.
#[test]
fn it_comes_back_where_it_was_left_or_onto_a_monitor_that_is_there() {
    let main = monitor("main", [0, 0, 1920, 1080], 1.0);
    let game = monitor("game", [1920, 0, 5760, 2160], 1.5);
    let both = [main.clone(), game.clone()];
    let size = [340, 76];
    let mut kept = Kept::default();
    assert_eq!(home(&kept, &both, size, None), Some([1920 - 340 - 14, 14]), "at first, the main one's top right");
    assert_eq!(home(&kept, &both, size, Some([300, 200])), Some([300, 200]), "or where the mini player was");
    assert_eq!(home(&kept, &both, size, Some([9000, 200])), Some([5760 - 340, 200]));
    kept.left("game", [3000, 1900], None);
    assert_eq!(home(&kept, &both, size, Some([300, 200])), Some([4920, 1900]));
    let alone = home(&kept, &both[..1], size, None).unwrap();
    assert_eq!(alone, [1920 - 340, 1080 - 40 - 76], "all of it on the one left, clear of the taskbar");
    // (Its place on the other is still kept, so it goes back with it.)
    assert_eq!(home(&kept, &both, size, None), Some([4920, 1900]));
    // The same monitor on the other side of the main one now.
    let moved = [main, monitor("game", [-3840, 0, 0, 2160], 1.5)];
    assert_eq!(home(&kept, &moved, size, None), Some([-840, 1900]));
    assert_eq!(home(&kept, &[], size, None), None);
    assert_eq!(home(&Kept::default(), &[], size, Some([7, 7])), Some([7, 7]));
}

/// Made larger or given another layout at the edge of the monitor, it grows away from it.
#[test]
fn another_layout_grows_away_from_the_edge_it_is_at() {
    let one = [monitor("main", [0, 0, 1920, 1080], 1.0)];
    let (was, now) = ([340, 76], [480, 68]);
    assert_eq!(resized(&one, [1920 - 340 - 14, 14], was, now), [1920 - 480 - 14, 14]);
    assert_eq!(resized(&one, [14, 1040 - 76 - 14], was, now), [14, 1040 - 68 - 14]);
    assert_eq!(resized(&one, [790, 14], was, now), [720, 14], "in the middle, it stays so");
    assert_eq!(resized(&one, [1920 - 340, 0], was, [200, 240]), [1920 - 200, 0]);
    for at in [[0, 0], [1580, 964], [700, 500]] {
        assert_eq!(resized(&one, resized(&one, at, was, now), now, was), at, "and back");
    }
}

/// Whatever numbers the settings or a system give, it goes somewhere, and nothing is worked
/// out past what a number holds (which stops a test run).
#[test]
fn no_place_is_too_far_to_come_back_from() {
    let ends = [i32::MIN, i32::MIN + 1, -1, 0, 7, i32::MAX - 1, i32::MAX];
    let mut sets = vec![vec![monitor("main", [0, 0, 1920, 1080], 1.0), monitor("game", [-3840, 0, 0, 2160], 1.5)]];
    for scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0, 1e38] {
        sets.push(vec![Monitor::new("main".into(), [0, 0, 1920, 1080], [0, 0, 1920, 1040], scale)]);
    }
    sets.push(vec![monitor("far", [i32::MIN, i32::MIN, i32::MAX, i32::MAX], 1.0)]);
    sets.push(vec![monitor("far", [i32::MAX - 1920, i32::MAX - 1080, i32::MAX, i32::MAX], 1.0)]);
    for all in &sets {
        for (x, y) in ends.into_iter().flat_map(|x| ends.map(|y| (x, y))) {
            for size in [[340, 76], [0, 0], [i32::MAX, i32::MAX]] {
                let at = [x, y];
                snapped(all, at, size);
                resized(all, at, size, [480, 68]);
                resized(all, at, [480, 68], size);
                for (mini, name) in [(None, "game"), (None, "gone"), (Some(at), "")] {
                    let mut kept = Kept::default();
                    if mini.is_none() {
                        kept.left(name, at, None);
                    }
                    let to = home(&kept, all, size, mini).unwrap();
                    let [l, t, r, b] = monitor_of(all, to, size).unwrap().work();
                    if size == [340, 76] {
                        assert!(to[0] >= l && to[1] >= t && to[0] <= r - 340 && to[1] <= b - 76, "{at:?} came back to {to:?}");
                    }
                }
            }
        }
    }
    // A scale that is none is 100%: held as far from an edge as there.
    for all in &sets[1..6] {
        assert_eq!(snapped(all, [5, 5], [340, 76]), [14, 14]);
    }
    // As a settings file has it: past any pixel, which is the last one there is.
    let cfg: crate::config::Config = serde_json::from_value(json!({ "mini_pos": [1e38, -1e38] })).unwrap();
    let far = cfg.mini_pos.unwrap().map(|v| v as i32);
    assert_eq!((far, home(&Kept::default(), &sets[0], [340, 76], Some(far))), ([i32::MAX, i32::MIN], Some([1580, 0])));
}

/// A monitor that says it has no room (one asleep, or half unplugged) is no place to be,
/// alone or beside another.
#[test]
fn a_monitor_without_any_room_is_not_gone_to() {
    let none = Monitor::new("asleep".into(), [0; 4], [0; 4], 1.0);
    let main = monitor("main", [1920, 0, 3840, 1080], 1.0);
    let only = [none.clone()];
    assert_eq!((snapped(&only, [5, 5], [340, 76]), brought_back(&only, [5, 5], [340, 76]), resized(&only, [5, 5], [340, 76], [480, 68])), ([5, 5], [5, 5], [5, 5]));
    let both = [none, main];
    let mut kept = Kept::default();
    assert_eq!(home(&kept, &both, [340, 76], None), Some([3840 - 340 - 14, 14]));
    assert_eq!(snapped(&both, [5, 5], [340, 76]), [5, 14], "it is the other one's top that is near");
    kept.left("asleep", [0, 0], None);
    assert_eq!(home(&kept, &both, [340, 76], None), Some([1920, 0]), "its place there is one on the other now");
}

/// More places than are kept, in a file from elsewhere, are the latest twelve.
#[test]
fn no_more_places_are_read_than_are_kept() {
    let places: Vec<_> = (0..500).map(|i| json!({ "monitor": format!("m{i}"), "at": [i32::MAX, i32::MIN] })).collect();
    let cfg: crate::config::Config = serde_json::from_value(json!({ "overlay": { "on": true, "places": places } })).unwrap();
    let names: Vec<String> = cfg.overlay.places.iter().map(|p| p.monitor.clone()).collect();
    assert_eq!(names, (0..12).map(|i| format!("m{i}")).collect::<Vec<_>>());
}

/// Its menu stands beside it, never on it and never off the monitor.
#[test]
fn its_menu_stands_beside_it_on_the_monitor() {
    let room = Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0));
    let size = vec2(menu::MENU, 400.0);
    for layout in Layout::ALL {
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5), (0.5, 1.0)] {
            let own = layout.size();
            let at = Rect::from_min_size(pos2(x * (1920.0 - own.x), y * (1040.0 - own.y)), own);
            let menu = Rect::from_min_size(menu::beside(at, size, Some(room)), size);
            assert!(room.contains_rect(menu) && !menu.intersects(at), "{layout:?} at {at:?}: {menu:?}");
        }
    }
}

/// Of an overlay that is itself on a bar of the system's, at the top or at the foot of the
/// monitor, the menu is still in the room there is without the bar.
#[test]
fn its_menu_is_never_on_a_bar_of_the_systems() {
    let size = vec2(menu::MENU, 400.0);
    for room in [Rect::from_min_max(pos2(0.0, 40.0), pos2(1920.0, 1080.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1920.0, 1040.0)), Rect::from_min_max(pos2(0.0, 40.0), pos2(1920.0, 1040.0))] {
        for y in (-60..=1130).step_by(10) {
            for x in [-20.0, 700.0, 1700.0] {
                let at = Rect::from_min_size(pos2(x, y as f32), vec2(360.0, 60.0));
                let menu = Rect::from_min_size(menu::beside(at, size, Some(room)), size);
                assert!(room.contains_rect(menu) && !menu.intersects(at), "{at:?} in {room:?}: {menu:?}");
            }
        }
    }
}

// ---- How often it is drawn

/// Four times a second at rest, sixty while something moves, softly from one to the other.
#[test]
fn it_is_drawn_four_times_a_second_at_rest_and_sixty_while_moving() {
    let mut pace = Pace::default();
    let rest = std::time::Duration::from_millis(250);
    for _ in 0..40 {
        assert_eq!(pace.step(Moving::default(), 0.25), rest, "at rest: 4 Hz");
    }
    for moving in [Moving { viz: true, ..Default::default() }, Moving { touch: true, ..Default::default() }, Moving { words: true, ..Default::default() }] {
        let mut pace = Pace::default();
        let (mut t, mut hz) = (0.0, pace.hz());
        while pace.hz() < 60.0 {
            let dt = pace.step(moving, 1.0 / pace.hz().max(20.0)).as_secs_f32();
            assert!(pace.hz() >= hz, "only ever up");
            (t, hz) = (t + dt, pace.hz());
            assert!(t < 0.5, "up within half a second");
        }
        let (mut t, mut steps) = (0.0, 0);
        while pace.hz() > 4.0 {
            let was = pace.hz();
            t += pace.step(Moving::default(), 1.0 / was).as_secs_f32();
            steps += 1;
            assert!(pace.hz() < was || steps < 2, "only ever down");
            assert!(t < 2.0, "down within two seconds");
        }
        assert!(steps > 5, "softly: {steps}");
        assert_eq!(pace.step(Moving::default(), 0.25), rest);
    }
}

fn song(secs: u32) -> crate::player::PlayerHandle {
    let track = crate::Track { uri: "spotify:track:low".into(), name: "Low Tide".into(), artists: "Vela".into(), album: "Shore".into(), duration_ms: secs * 1000, ..Default::default() };
    let player = crate::player::silent();
    player.seem_playing(vec![track], 0, 21_000, true);
    player
}

struct Drawn {
    done: draw::Done,
    shapes: Vec<egui::epaint::ClippedShape>,
    ctx: egui::Context,
    font: egui::ColorImage,
    /// How large its box was, in points.
    size: egui::Vec2,
}

/// `kept` drawn for `secs`, 30 times each, with the pointer on it or not, in a window as wide
/// as it asks for.
fn drawn(kept: &Kept, feed: &Feed, secs: f32, over: bool) -> Drawn {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let (mut face, mut music) = (Face::default(), Music::default());
    let (mut last, mut font) = (None, egui::ColorImage::default());
    let mut size = kept.dress.points(None);
    for frame in 0..(secs * 30.0) as u32 {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size + vec2(2.0, 2.0) * look::ROOM)), time: Some(f64::from(frame) / 30.0), ..Default::default() };
        let mut done = None;
        let mut out = ctx.run_ui(input, |ui| done = Some(face.draw(ui, kept, feed, &mut music, Seen { over, lent: false })));
        patch(&mut font, &mut out.textures_delta);
        let done = done.unwrap();
        let asked = kept.dress.points(done.wide);
        last = Some((done, out.shapes, size));
        size = asked;
    }
    // (As if it began where its box does: what is round that is only its shadow's.)
    let (done, mut shapes, size) = last.unwrap();
    for s in &mut shapes {
        s.shape.translate(-vec2(look::ROOM, look::ROOM));
        s.clip_rect = s.clip_rect.translate(-vec2(look::ROOM, look::ROOM));
    }
    Drawn { done, shapes, ctx, font, size }
}

/// Takes in what changed of the letters' picture.
fn patch(font: &mut egui::ColorImage, delta: &mut egui::TexturesDelta) {
    for d in delta.set.remove(&egui::TextureId::default()).into_iter().flatten() {
        let egui::ImageData::Color(image) = &d.image;
        match d.pos {
            None => *font = (**image).clone(),
            Some([x, y]) => {
                for row in 0..image.size[1] {
                    let (to, from, wide) = ((y + row) * font.size[0] + x, row * image.size[0], image.size[0]);
                    font.pixels[to..to + wide].copy_from_slice(&image.pixels[from..from + wide]);
                }
            }
        }
    }
    delta.clear();
}

/// With the visualizer off, or paused, nothing on it moves in any layout, so it is drawn no
/// more than four times a second, and no visualizer is there to have worked anything out.
/// With one on, or a line lit word by word, it is sixty.
#[test]
fn only_what_moves_has_it_drawn_often() {
    let feed = |playing: bool| {
        let player = song(200);
        player.state.locked().playing = playing;
        Feed { player: Some(player), made_up: true, ..Default::default() }
    };
    let (sounding, paused) = (feed(true), feed(false));
    for layout in Layout::ALL {
        let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
        kept.dress.layout = layout;
        let off = drawn(&kept, &sounding, 1.5, false).done;
        assert_eq!((off.moving, off.playing), (Moving::default(), true), "{layout:?} with the visualizer off");
        kept.viz = crate::barviz::BarVizKind::Wave.number();
        assert_eq!(drawn(&kept, &sounding, 1.5, false).done.moving.viz, layout.sounds(), "{layout:?} with one on: none runs behind the words of a song or a HUD");
        let still = drawn(&kept, &paused, 1.5, false).done;
        assert_eq!((still.moving, still.playing), (Moving::default(), false), "{layout:?} paused");
    }
    // A line whose words' times are known.
    let line = |at: u32, words: &str| (Some(at), words.to_owned());
    let words: Vec<(u32, String)> = [(20_000, "low"), (21_500, "tide"), (23_000, "tonight")].map(|(at, w)| (at, w.to_owned())).to_vec();
    let sung = Feed { lines: Arc::new(vec![line(20_000, "low tide tonight"), line(26_000, "again")]), heard: Arc::new(words), by_word: true, ..sounding.clone() };
    let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
    kept.dress.layout = Layout::LyricsBar;
    assert!(drawn(&kept, &sung, 1.5, false).done.moving.words);
    let by_line = Feed { by_word: false, ..sung };
    assert_eq!(drawn(&kept, &by_line, 1.5, false).done.moving, Moving::default(), "line by line, four times a second do");
}

/// A title too long for its room passes twice and rests; one that fits never moves.
#[test]
fn a_long_title_passes_and_then_rests() {
    assert_eq!(draw::passing(3.0, 0.0), (0.0, false));
    assert_eq!(draw::passing(0.5, 80.0), (0.0, false));
    let mut most = 0.0f32;
    for i in 0..4000 {
        let (off, _) = draw::passing(i as f32 * 0.01, 80.0);
        assert!((0.0..=80.0).contains(&off));
        most = most.max(off);
        let next = draw::passing(i as f32 * 0.01 + 0.01, 80.0).0;
        assert!((next - off).abs() < 1.0, "never a jump");
    }
    assert!(most > 79.0);
    assert_eq!(draw::passing(40.0, 80.0), (0.0, false), "then it rests, and so does the overlay");
}

#[test]
fn the_line_sung_is_the_last_one_begun() {
    let lines = [(None, "by".to_owned()), (Some(1000), "one".into()), (Some(4000), "two".into())];
    let at = |ms| draw::line_at(&lines, ms);
    assert_eq!((at(0), at(999), at(1000), at(3999), at(4000), at(90_000)), (None, None, Some(1), Some(1), Some(2), Some(2)));
    assert_eq!(draw::line_at(&[(None, "words".into())], 5000), None);
}

/// A repaint a background job asked for while the overlay was drawn goes on to the main
/// window; the overlay's own don't, or it would be drawn sixty times a second as well.
#[test]
fn a_repaint_meant_for_the_main_window_reaches_it() {
    for (file, main) in [("src/main.rs", true), ("src\\player.rs", true), ("src/overlay/draw.rs", false), ("src/overlay.rs", false), ("src/theme.rs", false), ("/home/x/egui/src/context.rs", false)] {
        assert_eq!(meant_for_main(file), main, "{file}");
    }
}

// ---- What can be read on it

/// `shapes` over `ground`, as the graphics card would put them together at one pixel to the
/// point.
fn pixels(ctx: &egui::Context, shapes: Vec<egui::epaint::ClippedShape>, font: &egui::ColorImage, size: [usize; 2], ground: Color32) -> Vec<Color32> {
    let [w, h] = size;
    let mut px = vec![ground; w * h];
    for p in ctx.tessellate(shapes, 1.0) {
        let egui::epaint::Primitive::Mesh(mesh) = p.primitive else { continue };
        if mesh.texture_id != egui::TextureId::default() {
            continue;
        }
        let clip = p.clip_rect;
        for t in mesh.indices.chunks(3) {
            let v = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize]);
            let edge = |p: egui::Pos2, q: egui::Pos2, at: egui::Pos2| (q.x - p.x) * (at.y - p.y) - (q.y - p.y) * (at.x - p.x);
            let whole = edge(v[0].pos, v[1].pos, v[2].pos);
            if whole.abs() < 1e-6 {
                continue;
            }
            let v = if whole < 0.0 { [v[0], v[2], v[1]] } else { v };
            let whole = whole.abs();
            let (lo, hi) = v.iter().fold((egui::Pos2::new(f32::MAX, f32::MAX), egui::Pos2::new(f32::MIN, f32::MIN)), |(lo, hi), v| (lo.min(v.pos), hi.max(v.pos)));
            let (lo, hi) = (lo.max(clip.min), hi.min(clip.max));
            for y in (lo.y.floor().max(0.0) as usize)..(hi.y.ceil().clamp(0.0, h as f32) as usize) {
                for x in (lo.x.floor().max(0.0) as usize)..(hi.x.ceil().clamp(0.0, w as f32) as usize) {
                    let at = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(at) {
                        continue;
                    }
                    // (A place on the line between two triangles is one's only.)
                    let part = |p: egui::Pos2, q: egui::Pos2| {
                        let k = edge(p, q, at);
                        (k > 0.0 || k == 0.0 && (p.y > q.y || p.y == q.y && p.x < q.x)).then_some(k / whole)
                    };
                    let (Some(c), Some(a), Some(b)) = (part(v[0].pos, v[1].pos), part(v[1].pos, v[2].pos), part(v[2].pos, v[0].pos)) else { continue };
                    let mix = |f: fn(&egui::epaint::Vertex) -> f32| f(&v[0]) * a + f(&v[1]) * b + f(&v[2]) * c;
                    let (u, w_) = (mix(|v| v.uv.x), mix(|v| v.uv.y));
                    let texel = |u: f32, n: usize| ((u * n as f32) as usize).min(n - 1);
                    let tex = font.pixels[texel(w_, font.size[1]) * font.size[0] + texel(u, font.size[0])];
                    let of = |i: usize, f: f32| (f * f32::from(tex.to_array()[i]) / 255.0).round() as u8;
                    let top = Color32::from_rgba_premultiplied(of(0, mix(|v| v.color.r().into())), of(1, mix(|v| v.color.g().into())), of(2, mix(|v| v.color.b().into())), of(3, mix(|v| v.color.a().into())));
                    px[y * w + x] = theme::over(top, px[y * w + x]);
                }
            }
        }
    }
    px
}

/// Words written in `ink` on `ground`, and how much of each pixel the letters themselves
/// cover, 0 to 255.
fn written(inks: &look::Inks, ink: Color32, ground: Color32) -> (Vec<Color32>, Vec<u8>, usize) {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let size = [240usize, 60usize];
    let within = Rect::from_min_size(pos2(0.0, 0.0), vec2(240.0, 60.0));
    let mut font = egui::ColorImage::default();
    let mut shot = |shaded: bool, ink: Color32, ground: Color32| {
        let input = egui::RawInput { screen_rect: Some(within), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let galley = ui.painter().layout_no_wrap("Low Tide \u{b7} Vela 8%".into(), egui::FontId::new(12.5, egui::FontFamily::Name(crate::fonts::OVERLAY[1].into())), Color32::PLACEHOLDER);
            let at = pos2(50.0, 21.0);
            if shaded && inks.shade {
                ui.painter().add(draw::scrim(&[(Rect::from_min_size(at, galley.size()), 1.0)], 1.0, inks, within));
                draw::shaded(ui.painter(), at, &galley, 1.0, inks, 1.0);
            }
            ui.painter().galley_with_override_text_color(at, galley, ink);
        });
        patch(&mut font, &mut out.textures_delta);
        pixels(&ctx, out.shapes, &font, size, ground)
    };
    let cover = shot(false, Color32::WHITE, Color32::BLACK).iter().map(|c| c.r()).collect();
    (shot(true, ink, ground), cover, size[0])
}

/// The least contrast there is between a letter and what is right beside it.
fn least(px: &[Color32], cover: &[u8], wide: usize) -> f32 {
    let mut worst = f32::MAX;
    let mut cores = 0;
    for i in 0..px.len() {
        let (x, y) = (i % wide, i / wide);
        if cover[i] < 240 || x == 0 || y == 0 || x + 1 == wide || y + 1 == px.len() / wide {
            continue;
        }
        cores += 1;
        for j in [i - 1, i + 1, i - wide, i + wide, i - wide - 1, i - wide + 1, i + wide - 1, i + wide + 1] {
            if cover[j] < 16 {
                worst = worst.min(theme::contrast(px[i], px[j]));
            }
        }
    }
    assert!(cores > 40, "there are letters: {cores}");
    worst
}

/// Whether there is next to nothing under the words but what is behind the window.
fn bare_on(surface: Surface) -> bool {
    matches!(surface, Surface::Transparent | Surface::Wireframe)
}

/// Pixel by pixel: on every surface that can be seen through, in every theme, what is
/// written is at least 4.5:1 against what is right beside it, on pure white and on pure
/// black.
#[test]
fn it_can_be_read_on_white_and_on_black_in_every_theme() {
    let (mut worst, mut bare) = (f32::MAX, f32::MAX);
    for t in theme::THEMES.iter().filter(|t| t.palette.is_some()) {
        let p = t.palette.unwrap();
        for (surface, opacity) in [(Surface::Transparent, 100), (Surface::Wireframe, 100), (Surface::FrostedGlass, 25), (Surface::FrostedGlass, 80)] {
            let grounds = draw::grounds(surface, &p, opacity, false);
            let inks = look::inks(&p, &grounds, bare_on(surface));
            for ground in grounds {
                for (which, ink) in [("text", inks.text), ("quiet", inks.quiet), ("accent", inks.accent)] {
                    let (px, cover, wide) = written(&inks, ink, ground);
                    let c = least(&px, &cover, wide);
                    assert!(c >= theme::TEXT_CONTRAST, "{} {surface:?} at {opacity}%: {which} is {c:.2} on {ground:?} (shade {})", t.name, inks.shade);
                    worst = worst.min(c);
                    if surface == Surface::Transparent {
                        let (px, ..) = written(&look::Inks { shade: false, ..inks }, ink, ground);
                        bare = bare.min(least(&px, &cover, wide));
                    }
                }
            }
        }
    }
    println!("the least contrast on white and black, over all themes: {worst:.2} (and {bare:.2} without a shade)");
    assert!(bare < 2.0, "without a shade it couldn't be, so it is the shade that does it: {bare}");
}

/// What a surface is said to come out as is what is drawn: on white and on black, no pixel
/// of it is lighter or darker than the grounds the words are held to.
#[test]
fn a_surface_comes_out_as_the_words_were_told() {
    let light = |c: Color32| theme::contrast(c, Color32::BLACK);
    for t in theme::THEMES.iter().filter(|t| t.palette.is_some()) {
        let p = t.palette.unwrap();
        let _lent = theme::lend(p);
        for (surface, opacity) in [(Surface::Transparent, 100), (Surface::Wireframe, 100), (Surface::FrostedGlass, 25), (Surface::FrostedGlass, 100), (Surface::ArtBlur, 60)] {
            let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
            kept.dress = Dress { layout: Layout::LyricsBar, surface, opacity, ..Default::default() };
            let d = drawn(&kept, &Feed::default(), 0.5, false);
            let grounds = draw::grounds(surface, &p, opacity, false);
            let (lo, hi) = (grounds.iter().map(|g| light(*g)).fold(f32::MAX, f32::min), grounds.iter().map(|g| light(*g)).fold(0.0, f32::max));
            for under in [Color32::WHITE, Color32::BLACK] {
                let px = pixels(&d.ctx, d.shapes.clone(), &d.font, [420, 100], under);
                // (Clear of the words, the edge and the lines.)
                for (x, y) in [(24, 14), (24, 74), (396, 14), (396, 74)] {
                    let c = light(px[y * 420 + x]);
                    assert!(c >= lo * 0.9 - 0.02 && c <= hi * 1.1 + 0.02, "{} {surface:?} at {opacity}% on {under:?}: {c} is not in {lo}..{hi}", t.name);
                }
            }
        }
    }
}

/// A window that is opening, put away or on its way to another monitor may have hardly any size,
/// or none that is a number: nothing of the overlay fails for it, or is drawn at no place.
#[test]
fn no_window_is_too_small_to_draw_in() {
    let _one = alone(Kept::default());
    let sized = |w: f32, h: f32| Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
    let mut rects: Vec<Rect> = [0.0, 1.0, 10.0, 19.0, 20.0, 21.0, 23.0, 30.0, 35.0, 48.0].map(|s| sized(s, s)).into();
    rects.extend([sized(400.0, 1.0), sized(400.0, 21.0), sized(1.0, 400.0), sized(21.0, 400.0), sized(-40.0, -40.0), sized(200.0, -40.0)]);
    rects.extend([sized(f32::INFINITY, 60.0), sized(f32::INFINITY, f32::INFINITY), Rect::EVERYTHING]);
    // (egui itself stops at one with no numbers in it where it checks itself, as in this build.)
    if !cfg!(debug_assertions) {
        rects.extend([Rect::NOTHING, sized(f32::NAN, 60.0), sized(60.0, f32::NAN), Rect::NAN]);
    }
    let whole = |r: Rect| r.min.x.is_finite() && r.min.y.is_finite() && r.max.x.is_finite() && r.max.y.is_finite();
    let feed = sung();
    let mut bad = Vec::new();
    for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
        for size in Size::ALL {
            let mut kept = Kept { on: true, viz: 4, ..Default::default() };
            kept.dress = Dress { layout, surface, size, ..Default::default() };
            for r in &rects {
                let drew = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let ctx = egui::Context::default();
                    let (mut face, mut music) = (Face::default(), Music::default());
                    theme::install_fonts(&ctx);
                    for frame in 0..3 {
                        let input = egui::RawInput { screen_rect: Some(sized(600.0, 400.0)), time: Some(f64::from(frame) * 0.4), ..Default::default() };
                        let mut out = ctx.run_ui(input, |ui| {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(*r), |ui| face.draw(ui, &kept, &feed, &mut music, Seen { over: true, lent: false }));
                        });
                        out.textures_delta.clear();
                        for p in ctx.tessellate(out.shapes, 1.0) {
                            let egui::epaint::Primitive::Mesh(m) = p.primitive else { continue };
                            assert!(m.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite() && v.uv.x.is_finite() && v.uv.y.is_finite()), "drawn at no place");
                        }
                    }
                }));
                if drew.is_err() {
                    bad.push(format!("{layout:?} on {surface:?} at {size:?} in {r:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of them, as {:?}", bad.len(), &bad[..bad.len().min(6)]);
    for r in rects.into_iter().filter(|r| !r.is_positive() || !whole(*r)).chain([Rect::NAN, sized(f32::NAN, 60.0)]) {
        assert!(matches!(draw::graded(r, 12.0, 1.0, |_| Color32::WHITE), egui::Shape::Noop), "{r:?}");
        assert!(matches!(draw::halo(r, 12.0, 8.0, Color32::BLACK, 0.3), egui::Shape::Noop), "{r:?}");
    }
}

/// A frame with no room to draw in, as a window goes from one place to another, asks for no
/// other width than there was.
#[test]
fn a_frame_with_no_room_asks_for_the_width_there_was() {
    let _one = alone(Kept::default());
    for layout in [Layout::PureText, Layout::MicroPill] {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let (mut face, mut music, feed) = (Face::default(), Music::default(), sung());
        let mut kept = Kept { on: true, ..Default::default() };
        kept.dress.layout = layout;
        let mut wide = |side: f32| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(side, side))), ..Default::default() };
            let mut done = None;
            ctx.run_ui(input, |ui| done = Some(face.draw(ui, &kept, &feed, &mut music, Seen { over: false, lent: false }))).textures_delta.clear();
            done.unwrap().wide
        };
        let was = wide(400.0);
        assert!(was.is_some());
        assert_eq!([wide(10.0), wide(400.0)], [was, was], "{layout:?}");
    }
}

/// The scrim is of so many points at the most, however large the window, and none where there
/// is no room that is a number.
#[test]
fn a_scrim_is_bounded_in_any_window() {
    let inks = look::Inks { scrim: 0.14, ..look::inks(&theme::THEMES[1].palette.unwrap(), &[Color32::WHITE, Color32::BLACK], false) };
    let sized = |w: f32, h: f32| Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
    let points = |part: Rect, within: Rect| match draw::scrim(&[(part, 1.0)], 1.0, &inks, within) {
        egui::Shape::Mesh(m) => {
            assert!(m.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()), "{part:?} in {within:?}");
            m.vertices.len()
        }
        _ => 0,
    };
    let usual = points(sized(200.0, 40.0), sized(360.0, 68.0));
    assert!((200..3000).contains(&usual), "{usual}");
    let most = points(sized(1e4, 1e4), sized(1e4, 1e4));
    assert!(most > 0 && most <= 129 * 65, "{most}");
    assert!(points(sized(f32::MAX, f32::MAX), sized(1e6, 1e6)) <= 129 * 65);
    for none in [sized(f32::INFINITY, f32::INFINITY), sized(f32::INFINITY, 40.0), Rect::EVERYTHING, Rect::NAN, sized(f32::NAN, 40.0), sized(-20.0, 40.0), sized(0.0, 0.0)] {
        assert_eq!(points(none, none), 0, "{none:?}");
        assert!(points(sized(200.0, 40.0), none) <= 129 * 65, "in {none:?}");
    }
}

/// A cover that came with no pixels, or fewer than it says, gives one plain color.
#[test]
fn a_broken_cover_is_one_plain_color() {
    for (size, there) in [([0, 0], 0), ([0, 144], 0), ([144, 0], 0), ([144, 144], 0), ([144, 144], 100), ([144, 144], 144 * 144 - 1), ([usize::MAX, 2], 8), ([usize::MAX, usize::MAX], 1)] {
        let broken = egui::ColorImage { size, source_size: vec2(144.0, 144.0), pixels: vec![Color32::RED; there] };
        let made = theme::art_vivid(&broken);
        assert_eq!(made.pixels.len(), made.size[0] * made.size[1], "{size:?}");
        assert!(!made.pixels.is_empty() && made.pixels.iter().all(|c| *c == made.pixels[0] && *c != Color32::RED && c.a() == 255), "{size:?} with {there}");
    }
}

/// Nothing is drawn as far as its window's sides, on any surface: neither the shadow of its
/// box nor what is behind words with none is ever seen to end.
#[test]
fn its_shadow_is_gone_before_its_window_ends() {
    let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
    for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
        kept.dress = Dress { layout, surface, ..Default::default() };
        let mut d = drawn(&kept, &sung(), 0.5, true);
        let room = vec2(look::ROOM, look::ROOM);
        let [w, h] = [(d.size.x + 2.0 * room.x) as usize, (d.size.y + 2.0 * room.y) as usize];
        for s in &mut d.shapes {
            s.shape.translate(room);
            s.clip_rect = s.clip_rect.translate(room);
        }
        for under in [Color32::WHITE, Color32::BLACK, Color32::from_rgb(200, 40, 90)] {
            let px = pixels(&d.ctx, d.shapes.clone(), &d.font, [w, h], under);
            let far = |x: usize, y: usize| (0..3).map(|i| px[y * w + x].to_array()[i].abs_diff(under.to_array()[i])).max().unwrap();
            for (x, y) in (0..w).flat_map(|x| [(x, 0), (x, h - 1)]).chain((0..h).flat_map(|y| [(0, y), (w - 1, y)])) {
                assert!(far(x, y) <= 4, "{layout:?} on {surface:?}: {x},{y}, {} off", far(x, y));
            }
            // (And there is one, under a box.)
            let below = far(w / 2, h - look::ROOM as usize + 2);
            assert!(surface == Surface::Transparent || under != Color32::WHITE || below > 12, "{layout:?} on {surface:?}: no shadow, {below}");
        }
    }
}

/// The theme's colors are the overlay's in the same frame, on every surface: the same words
/// drawn in two themes have no ink in common.
#[test]
fn its_colors_are_the_themes_as_it_is_now() {
    let named = |n: &str| theme::THEMES.iter().find(|t| t.name == n).unwrap().palette.unwrap();
    let feed = Feed { player: Some(song(200)), ..Default::default() };
    for surface in Surface::ALL {
        for layout in Layout::ALL {
            let mut kept = Kept { on: true, viz: 4, ..Default::default() };
            kept.dress = Dress { layout, surface, ..Default::default() };
            let accent = |name: &str| {
                let p = named(name);
                let _lent = theme::lend(p);
                let on = if layout == Layout::AlbumCard { [Color32::WHITE, Color32::BLACK].map(|c| theme::over(look::afloat(&p)[1].gamma_multiply(0.42), c)).to_vec() } else { draw::grounds(surface, &p, 80, false) };
                let inks = look::inks(&p, &on, bare_on(surface) || layout == Layout::AlbumCard);
                let d = drawn(&kept, &feed, 0.5, false);
                let px = pixels(&d.ctx, d.shapes, &d.font, [kept.dress.points(None).x as usize, kept.dress.points(None).y as usize], look::solid(p.bg));
                (px.iter().filter(|c| **c == inks.mark).count(), inks.mark, px)
            };
            let ((n, a, one), (m, b, other)) = (accent("Abyss"), accent("Sakura"));
            assert!(n >= 10 && m >= 10, "{layout:?} on {surface:?}: the accent is how far the song is, {n} and {m} pixels of it");
            assert!(a != b && one != other);
        }
    }
}

/// Words of a background halfway between white and black, which neither reads on, are shaded
/// with black instead: at least 4.5:1 over white and over black, as over anything between.
#[test]
fn a_background_of_middling_gray_is_read_on_too() {
    let mut own = theme::ThemeOverrides::none(theme::ColorMode::Custom);
    own.set(theme::Slot::Background, Some([128, 128, 128]));
    let p = theme::shown_in(1, theme::Behind::default(), &own);
    assert_eq!(look::solid(p.bg), Color32::from_rgb(128, 128, 128));
    for surface in [Surface::Transparent, Surface::Wireframe, Surface::FrostedGlass] {
        let grounds = draw::grounds(surface, &p, 25, false);
        let inks = look::inks(&p, &grounds, bare_on(surface));
        for ground in grounds {
            for ink in [inks.text, inks.quiet, inks.accent] {
                let (px, cover, wide) = written(&inks, ink, ground);
                let c = least(&px, &cover, wide);
                assert!(c >= theme::TEXT_CONTRAST, "{surface:?}: {ink:?} is {c:.2} over {ground:?}");
            }
        }
    }
}

/// The least contrast between the words on `d` as they are drawn over `under` and what is
/// right beside each letter of them.
fn least_said(d: &Drawn, size: egui::Vec2, under: Color32) -> f32 {
    let [w, h] = [size.x as usize, size.y as usize];
    let px = pixels(&d.ctx, d.shapes.clone(), &d.font, [w, h], under);
    let mut worst = f32::MAX;
    for shape in flat(&d.shapes) {
        let egui::Shape::Text(t) = &shape else { continue };
        let Some(ink) = t.override_text_color.filter(|c| c.a() == 255 && t.galley.job.text.chars().any(char::is_alphanumeric)) else { continue };
        let mut lone = t.clone();
        lone.override_text_color = Some(Color32::WHITE);
        let clip_rect = Rect::from_min_size(pos2(0.0, 0.0), size);
        let cover: Vec<u8> = pixels(&d.ctx, vec![egui::epaint::ClippedShape { clip_rect, shape: egui::Shape::Text(lone), transform_after_tessellation: Default::default() }], &d.font, [w, h], Color32::BLACK).iter().map(|c| c.r()).collect();
        for (x, y) in (1..w - 1).flat_map(|x| (1..h - 1).map(move |y| (x, y))).filter(|(x, y)| cover[y * w + x] >= 225) {
            for (i, j) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1), (x - 1, y - 1), (x + 1, y - 1), (x - 1, y + 1), (x + 1, y + 1)] {
                if cover[j * w + i] < 16 {
                    worst = worst.min(theme::contrast(ink, px[j * w + i]));
                }
            }
        }
    }
    worst
}

/// On the whole overlay as it is drawn, everything written has what it needs right beside
/// it, whatever the window is over.
#[test]
fn every_word_on_it_has_a_ground_it_reads_on() {
    let _one = alone(Kept::default());
    for name in ["Dark", "Light", "Sakura", "Abyss"] {
        let _lent = theme::lend(theme::THEMES.iter().find(|t| t.name == name).unwrap().palette.unwrap());
        for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
            let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
            kept.dress = Dress { layout, surface, ..Default::default() };
            let d = drawn(&kept, &sung(), 0.5, false);
            for under in [Color32::WHITE, Color32::BLACK] {
                let c = least_said(&d, kept.dress.points(None), under);
                assert!((theme::TEXT_CONTRAST..22.0).contains(&c), "{name}, {layout:?} on {surface:?} over {under:?}: {c:.2}");
            }
        }
    }
}

/// The shade right beside a letter is as deep as the inks are reckoned with, in each font
/// noobify has and at each size of the overlay.
#[test]
fn the_shade_is_as_deep_as_it_is_reckoned() {
    let _one = alone(Kept::default());
    let all = [Color32::WHITE, Color32::BLACK];
    let inks = look::Inks { under: Color32::BLACK, ..look::inks(&theme::THEMES[1].palette.unwrap(), &all, true) };
    let mut worst = 1.0f32;
    for name in [None].into_iter().chain(crate::fonts::bundled().map(Some)) {
        crate::config::update(|c| crate::fonts::put(c, name));
        let (px, cover, wide) = written(&inks, Color32::WHITE, Color32::WHITE);
        for i in (0..px.len()).filter(|i| cover[*i] >= 225) {
            for j in [i - 1, i + 1, i - wide, i + wide, i - wide - 1, i - wide + 1, i + wide - 1, i + wide + 1] {
                if cover[j] < 16 {
                    worst = worst.min(1.0 - f32::from(px[j].g()) / 255.0);
                }
            }
        }
    }
    crate::config::update(|c| crate::fonts::put(c, None));
    assert!((look::NEAR..look::NEAR + 0.12).contains(&worst), "{worst:.3}, not {}", look::NEAR);
}

/// A scrim, however deep, has no edge: from any pixel of it to the next it changes by less than is seen, it is
/// no darker where two lines of a block meet, and it is gone where it ends.
#[test]
fn a_scrim_has_no_edge() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let inks = look::Inks { scrim: 0.50, ..look::inks(&theme::THEMES[1].palette.unwrap(), &[Color32::WHITE, Color32::BLACK], true) };
    let mut font = egui::ColorImage::default();
    for (block, size) in [((70.0, 14.0, 150.0, 34.0), [360usize, 68usize]), ((43.0, 10.0, 90.0, 18.0), [180, 40]), ((58.0, 8.0, 60.0, 30.0), [164, 56])] {
        let within = Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0] as f32, size[1] as f32));
        let rect = Rect::from_min_size(pos2(block.0, block.1), vec2(block.2, block.3));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(within), ..Default::default() }, |ui| {
            ui.painter().add(draw::scrim(&[(rect, 1.0), (rect.with_max_x(rect.center().x), 1.0)], 1.0, &inks, within));
        });
        patch(&mut font, &mut out.textures_delta);
        let px = pixels(&ctx, out.shapes, &font, size, Color32::WHITE);
        let at = |x: usize, y: usize| i32::from(px[y * size[0] + x].g());
        let mut deepest = 255;
        for (x, y) in (0..size[0] - 1).flat_map(|x| (0..size[1] - 1).map(move |y| (x, y))) {
            deepest = deepest.min(at(x, y));
            let step = (at(x, y) - at(x + 1, y)).abs().max((at(x, y) - at(x, y + 1)).abs());
            assert!(step <= 20, "{rect:?}: a step of {step} at {x},{y}");
        }
        assert!((120..200).contains(&deepest), "it is there, and no black box: {deepest}");
        assert!((0..size[0]).all(|x| at(x, 0) >= 246 && at(x, size[1] - 1) >= 246), "gone at its ends");
    }
}

/// The visualizer is in the theme's accent as it is now, in every theme and as a party turns
/// it, whatever colors the song has the main window's in.
#[test]
fn its_visualizer_is_in_the_themes_accent() {
    let far = |a: Color32, b: Color32| (0..3).map(|i| a.to_array()[i].abs_diff(b.to_array()[i])).max().unwrap();
    let mut seen = Vec::new();
    for t in theme::THEMES.iter().filter(|t| t.palette.is_some()) {
        for turn in [0.0, 70.0, 140.0, 280.0] {
            let was = t.palette.unwrap();
            let p = theme::Palette { accent: turned(was.accent, turn), accent2: turned(was.accent2, turn), ..was };
            let _lent = theme::lend(p);
            let ground = look::solid(p.bg);
            let tint = draw::tint_on(ground);
            let middle = theme::VizInk::on(ground).color(p.accent);
            assert_eq!(tint.color(0.0), middle, "{}", t.name);
            assert_eq!(tint.color(0.0), tint.accent());
            let edge = theme::VizInk::on(ground).color(p.accent.lerp_to_gamma(p.accent2, 0.15));
            assert!(far(tint.color(1.0), edge) <= 1, "{}", t.name);
            seen.push(tint.color(0.0));
        }
    }
    let every = seen.len();
    seen.sort_by_key(|c| c.to_array());
    seen.dedup();
    assert!(seen.len() * 2 > every, "each has its own: {} of {every}", seen.len());
}

/// `c` with its hue `by` degrees further round.
fn turned(c: Color32, by: f32) -> Color32 {
    let mut h = egui::ecolor::Hsva::from(c);
    h.h = (h.h + by / 360.0).rem_euclid(1.0);
    h.into()
}

/// On the blurred cover the accent is still the theme's, not gone pale to be read; and all
/// that is written there reads.
#[test]
fn the_accent_keeps_its_color_on_the_cover() {
    let off = |a: Color32, b: Color32| (0..3).map(|i| u32::from(a.to_array()[i].abs_diff(b.to_array()[i]))).sum::<u32>();
    for t in theme::THEMES.iter().filter(|t| t.palette.is_some()) {
        let p = t.palette.unwrap();
        for opacity in [80, 100] {
            let grounds = draw::grounds(Surface::ArtBlur, &p, opacity, true);
            let inks = look::inks(&p, &grounds, false);
            assert!(off(inks.mark, p.text) * 2 >= off(p.accent, p.text), "{} at {opacity}%: {inks:?}", t.name);
            for (ground, ink) in grounds.iter().flat_map(|g| [inks.text, inks.quiet, inks.accent].map(|i| (*g, i))) {
                let (px, cover, wide) = written(&inks, ink, ground);
                let c = least(&px, &cover, wide);
                assert!(c >= theme::TEXT_CONTRAST, "{} at {opacity}%: {ink:?} is {c:.2} on {ground:?}", t.name);
            }
        }
    }
}

/// The overlay's cover is of the song's own colors, and as light as it is said to be, however
/// bright or dark the cover.
#[test]
fn the_blurred_cover_is_vivid_and_never_too_bright() {
    let cover = |c: [u8; 3]| egui::ColorImage::filled([144, 144], Color32::from_rgb(c[0] / 2, c[1] / 2, c[2] / 2));
    let _lent = theme::lend(theme::THEMES[1].palette.unwrap());
    for c in [[255, 255, 255], [0, 0, 0], [230, 40, 60], [40, 90, 230], [250, 220, 40]] {
        let made = theme::art_vivid(&cover(c));
        let [l, chroma, _] = crate::hue::to_oklch(made.pixels[made.pixels.len() / 2]);
        let [from, to] = theme::VIVID[0];
        assert!((from - 0.02..=to + 0.02).contains(&l), "{c:?} is {l}");
        assert_eq!(chroma > 0.15, c[0] != c[1] || c[1] != c[2], "{c:?}: {chroma}");
        // (A bright cover is light on it, not a dark red or brown.)
        assert!(c.iter().all(|v| *v < 200) || l > 0.5, "{c:?} is {l}");
    }
}

/// The play button is in the accent as it is lifted where it lies, as all beside it.
#[test]
fn the_play_button_has_the_accent() {
    for name in ["Dark", "Light", "Abyss"] {
        let p = theme::THEMES.iter().find(|t| t.name == name).unwrap().palette.unwrap();
        let _lent = theme::lend(p);
        let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
        for surface in Surface::ALL {
            kept.dress = Dress { surface, ..Default::default() };
            let d = drawn(&kept, &Feed { player: Some(song(200)), ..Default::default() }, 0.8, false);
            let px = pixels(&d.ctx, d.shapes, &d.font, [360, 68], look::solid(p.bg));
            let mark = look::inks(&p, &draw::grounds(surface, &p, 80, false), bare_on(surface)).mark;
            let is = |c: Color32| px.iter().filter(|a| (0..3).all(|i| a.to_array()[i].abs_diff(c.to_array()[i]) <= 2)).count();
            assert!(is(mark) > 600, "{name} on {surface:?}: {} of it", is(mark));
        }
    }
}

/// Where how solid it is can't be picked, why is said; where it can, nothing is.
#[test]
fn opacity_says_why_it_cannot_be_picked() {
    for surface in Surface::ALL {
        let note = crate::settings::overlay_rows::opacity_note(Dress { surface, ..Default::default() });
        assert_eq!(note.is_some(), !surface.has_opacity(), "{surface:?}");
        for of in Surface::ALL.into_iter().filter(|_| note.is_some()) {
            assert_eq!(note.unwrap().contains(of.name()), of.has_opacity(), "{of:?}");
        }
    }
}

/// Matrix row 5: as round and edged as the player bar is where it matches the theme, on every layout, and read at 4.5:1 in
/// each font noobify has, on Dark, Light and Clear, in Party Mode too.
#[test]
fn it_has_the_corners_the_edge_and_the_font_of_the_window() {
    use crate::feel::{self, Edge, Feel};
    let boxes = |d: &Drawn| d.shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { Some(r.clone()) } else { None }).collect::<Vec<_>>();
    for n in [1, 3, 6] {
        let p = theme::shown_in(n, theme::now(n).backdrop.unwrap_or_default(), &Default::default());
        let _lent = theme::lend(p);
        for layout in Layout::ALL {
            let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
            kept.dress = Dress { layout, surface: Surface::MatchTheme, ..Default::default() };
            let high = kept.dress.points(None).y;
            for radius in [0, 2, 7, 16, 24] {
                // (Off first: what is left then is the glass's own bevel.)
                let mut bare = 0;
                for edge in [Edge::Off, Edge::Subtle, Edge::Crisp, Edge::Glow] {
                    let mut now = Feel { radius, ..Default::default() };
                    // (Its own edge is the player bar's, whatever the others have.)
                    (now.edge, now.edges[4]) = (Edge::Crisp, Some(edge));
                    let _feel = feel::lend(now);
                    let d = drawn(&kept, &Feed::default(), 0.2, false);
                    let area = Rect::from_min_size(pos2(0.0, 0.0), d.size);
                    let whole: Vec<_> = boxes(&d).into_iter().filter(|r| (r.rect.width() - area.width()).abs() < 1.5 && (r.rect.height() - high).abs() < 1.5).collect();
                    let what = format!("theme {n}, {layout:?}, {now:?}");
                    // (A light round it was cut square by its window.)
                    assert!(boxes(&d).iter().all(|r| area.expand(0.6).contains_rect(r.rect)), "{what}: past its window");
                    let ground = whole.iter().find(|r| r.fill.a() > 0).unwrap_or_else(|| panic!("{what}: no ground"));
                    let asked = (layout.radius() * f32::from(radius) / f32::from(theme::RADIUS)).min(high / 2.0);
                    assert!((f32::from(ground.corner_radius.nw) - asked).abs() <= 1.0, "{what}: {:?}, not {asked}", ground.corner_radius);
                    let lines = whole.iter().filter(|r| r.stroke.color.a() > 0).count();
                    if edge == Edge::Off { bare = lines } else { assert!(lines > bare, "{what}: no edge") }
                }
            }
        }
        for name in crate::fonts::bundled() {
            crate::config::update(|c| crate::fonts::put(c, Some(name)));
            for party in [false, true] {
                let p = if party { theme::Palette { accent: Color32::from_rgb(255, 60, 200), accent2: Color32::from_rgb(60, 220, 255), ..p } } else { p };
                let grounds = draw::grounds(Surface::Transparent, &p, 100, false);
                let inks = look::inks(&p, &grounds, true);
                for ground in grounds {
                    for ink in [inks.text, inks.quiet, inks.accent] {
                        let (px, cover, wide) = written(&inks, ink, ground);
                        let c = least(&px, &cover, wide);
                        assert!(c >= theme::TEXT_CONTRAST, "theme {n}, {name}, party {party}: {c:.2} on {ground:?}");
                    }
                }
            }
        }
    }
}

// ---- The look of it (each of these fails on the overlay as it was before it was drawn anew)

/// Every shape in `all`, those within others too.
fn flat(all: &[egui::epaint::ClippedShape]) -> Vec<egui::Shape> {
    fn into(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        if let egui::Shape::Vec(v) = shape { v.iter().for_each(|s| into(s, out)) } else { out.push(shape.clone()) }
    }
    let mut out = Vec::new();
    all.iter().for_each(|c| into(&c.shape, &mut out));
    out
}

/// The words written on it, with where, in what color and how large.
fn said(all: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect, Color32, f32)> {
    let text = |s: egui::Shape| match s {
        egui::Shape::Text(t) if t.override_text_color.is_some_and(|c| c.a() == 255) && t.galley.job.text.chars().any(char::is_alphanumeric) => {
            Some((t.galley.job.text.clone(), t.galley.rect.translate(t.pos.to_vec2()), t.override_text_color.unwrap(), t.galley.job.sections[0].format.font_id.size))
        }
        _ => None,
    };
    flat(all).into_iter().filter_map(text).collect()
}

fn sung() -> Feed {
    Feed { player: Some(song(200)), lines: Arc::new(vec![(Some(0), "The harbor lights are low".into()), (Some(90_000), "again".into())]), ..Default::default() }
}

/// No word on Transparent or Wireframe has a box behind it: nothing with an edge that is more
/// than a breath of color, but the cover and the window's own ground.
#[test]
fn no_word_has_a_box_behind_it() {
    let _one = alone(Kept::default());
    for name in ["Dark", "Light", "Sakura", "Abyss"] {
        let _lent = theme::lend(theme::THEMES.iter().find(|t| t.name == name).unwrap().palette.unwrap());
        for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| [Surface::Transparent, Surface::Wireframe].map(|s| (l, s))) {
            let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
            kept.dress = Dress { layout, surface, ..Default::default() };
            let d = drawn(&kept, &sung(), 0.5, false);
            let words = said(&d.shapes);
            assert!(!words.is_empty(), "{layout:?}");
            for shape in flat(&d.shapes) {
                let egui::Shape::Rect(r) = shape else { continue };
                let behind = words.iter().find(|w| r.rect.contains(w.1.center()) && layout != Layout::AlbumCard);
                assert!(r.fill.a() < 60 || behind.is_none(), "{name}, {layout:?} on {surface:?}: a box {:?} behind {:?}", r.fill, behind);
            }
        }
    }
}

/// With no font picked it is in the window's own, JetBrains Mono, in both its weights: every
/// letter is as wide there as in the window.
#[test]
fn its_letters_are_the_windows_own() {
    let _one = alone(Kept::default());
    crate::config::update(|c| crate::fonts::put(c, None));
    for layout in Layout::ALL {
        let mut kept = Kept { on: true, ..Default::default() };
        kept.dress.layout = layout;
        let d = drawn(&kept, &sung(), 0.5, false);
        let window = |heavy: bool, c: char| {
            let family = if heavy { theme::bold() } else { egui::FontFamily::Proportional };
            d.ctx.fonts_mut(|f| f.layout_no_wrap(c.to_string(), egui::FontId::new(100.0, family), Color32::WHITE).size().x) / 100.0
        };
        let mut wide = std::collections::BTreeMap::new();
        for shape in flat(&d.shapes) {
            let egui::Shape::Text(t) = shape else { continue };
            let egui::FontId { size, family } = t.galley.job.sections[0].format.font_id.clone();
            let heavy = family == egui::FontFamily::Name(crate::fonts::OVERLAY[1].into());
            for g in t.galley.rows.iter().flat_map(|r| &r.glyphs).filter(|g| g.chr.is_alphabetic() && g.chr.is_ascii()) {
                wide.insert(g.chr, g.advance_width / size);
                assert!((g.advance_width / size - window(heavy, g.chr)).abs() < 0.02, "{layout:?}: {} is another font's", g.chr);
            }
        }
        let (least, most) = wide.values().fold((9.0f32, 0.0f32), |(a, b), w| (a.min(*w), b.max(*w)));
        assert!(most - least < 0.02 && wide.len() > 5, "{layout:?}: every letter is as wide as every other: {wide:?}");
    }
}

/// The title is the larger and the stronger, the artist under it the smaller and softer.
#[test]
fn the_title_stands_out_from_the_artist() {
    let _one = alone(Kept::default());
    for (layout, surface) in [Layout::PureText, Layout::CompactStrip, Layout::AlbumCard].into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
        let mut kept = Kept { on: true, lyric: false, ..Default::default() };
        kept.dress = Dress { layout, surface, ..Default::default() };
        let words = said(&drawn(&kept, &sung(), 0.5, false).shapes);
        let of = |w: &str| words.iter().find(|s| s.0.contains(w)).unwrap_or_else(|| panic!("{layout:?}: no {w} in {words:?}"));
        let (title, artist) = (of("Low Tide"), of("Vela"));
        assert!((13.5..=15.0).contains(&title.3) && (11.5..=12.5).contains(&artist.3), "{layout:?}: {} and {}", title.3, artist.3);
        assert!(artist.1.top() > title.1.center().y, "{layout:?}: under it");
        assert_ne!(title.2, artist.2, "{layout:?} on {surface:?}: softer");
    }
}

/// Compact Strip has its buttons from the start, at its right end, and nothing of it is a gap
/// between them and the words; settings saved before there was a choice of its own say no
/// other.
#[test]
fn compact_strip_has_its_buttons_all_along() {
    let _one = alone(Kept::default());
    let old: Kept = serde_json::from_value(json!({ "on": true, "layout": "compact-strip", "surface": "frosted-glass", "hide_controls": true, "viz": 3 })).unwrap();
    assert!(old.hide_controls);
    let d = drawn(&old, &sung(), 0.5, false);
    let size = old.dress.points(None);
    assert!((320.0..=360.0).contains(&size.x) && (64.0..=72.0).contains(&size.y), "{size:?}");
    let [w, h] = [size.x as usize, size.y as usize];
    let lone = drawn(&old, &Feed::default(), 0.5, false);
    let [with, _] = [&d, &lone].map(|d| pixels(&d.ctx, d.shapes.clone(), &d.font, [w, h], Color32::BLACK));
    // (Signs are the brightest there is on the right: all that is there but the glass.)
    let bright = |x: usize| (18..50).any(|y| theme::contrast(with[y * w + x], Color32::BLACK) > 9.0);
    let ends = (w / 2..w).filter(|x| bright(*x)).max().expect("nothing at the right");
    assert!(w - ends < 26, "the last of them {} from the right", w - ends);
    let mut gap = 0;
    let mut most = 0;
    for x in 60..ends {
        // (Its line counts too: it is as long as there is room for words.)
        let any = (8..62).any(|y| theme::contrast(with[y * w + x], with[14 * w + 64]) > 1.3);
        gap = if any { 0 } else { gap + 1 };
        most = most.max(gap);
    }
    assert!(most < 40, "{most} empty points in a row");
}
// (the end of those)

/// JetBrains Mono, picked by hand, is the overlay's too; and any other font picked is the
/// window's own, letter for letter.
#[test]
fn the_font_picked_is_the_overlays() {
    let _one = alone(Kept::default());
    let wide = |family: egui::FontFamily, c: char| {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut got = 0.0;
        let mut out = ctx.run_ui(Default::default(), |ui| got = ui.painter().layout_no_wrap(c.to_string().repeat(20), egui::FontId::new(14.0, family.clone()), Color32::WHITE).size().x);
        out.textures_delta.clear();
        got
    };
    let own = |c: char| wide(egui::FontFamily::Name(crate::fonts::OVERLAY[0].into()), c);
    let set = |name: Option<&str>, mono: bool| crate::config::update(|c| { crate::fonts::put(c, name); c.font_mono = mono });
    set(None, false);
    assert_eq!((own('i'), own('m')), (own('m'), wide(egui::FontFamily::Proportional, 'm')), "with none picked, the window's");
    set(None, true);
    assert_eq!(own('i'), own('m'), "asked for by name");
    for name in crate::fonts::bundled() {
        set(Some(name), false);
        for c in ['i', 'm', 'a'] {
            assert_eq!(own(c), wide(egui::FontFamily::Proportional, c), "{name}");
        }
        assert!(own('i') * 1.5 < own('m'), "{name}");
    }
    set(None, false);
}

/// Over daylight, a neon game and a dark page, all that is written on every layout and every
/// surface is at least 4.5:1 against what is beside it.
#[test]
fn it_reads_over_daylight_a_neon_game_and_the_dark() {
    let _one = alone(Kept::default());
    let c = Color32::from_rgb;
    let places = [c(58, 132, 214), c(244, 250, 255), c(118, 170, 74), c(16, 8, 38), c(255, 40, 150), c(120, 240, 255), c(17, 18, 22)];
    let mut worst = f32::MAX;
    for name in ["Dark", "Light"] {
        let _lent = theme::lend(theme::THEMES.iter().find(|t| t.name == name).unwrap().palette.unwrap());
        for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
            let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
            kept.dress = Dress { layout, surface, ..Default::default() };
            let d = drawn(&kept, &sung(), 0.5, false);
            for under in places {
                let c = least_said(&d, kept.dress.points(None), under);
                assert!(c >= theme::TEXT_CONTRAST, "{name}, {layout:?} on {surface:?} over {under:?}: {c:.2}");
                worst = worst.min(c);
            }
        }
    }
    println!("the least over all three grounds: {worst:.2}");
}

/// A window as wide as its words: a short name leaves nothing empty, a long one has room up to
/// a point, and it grows away from the edge it was left at.
#[test]
fn the_pill_and_the_hud_are_as_wide_as_their_words() {
    let _one = alone(Kept::default());
    for layout in [Layout::MicroPill, Layout::PureText] {
        let [least, most] = layout.snug().unwrap();
        let mut kept = Kept { on: true, ..Default::default() };
        kept.dress.layout = layout;
        let wide = |name: &str| {
            let track = crate::Track { uri: "spotify:track:low".into(), name: name.into(), artists: "Vela".into(), duration_ms: 200_000, ..Default::default() };
            let player = crate::player::silent();
            player.seem_playing(vec![track], 0, 21_000, true);
            kept.dress.points(drawn(&kept, &Feed { player: Some(player), ..Default::default() }, 0.2, false).done.wide).x
        };
        let all = [wide("Low"), wide("Harbor After Midnight"), wide(&"A name that goes on ".repeat(6))];
        assert!(all[0] >= least && all[0] < all[1] && all[1] < all[2] && all[2] == most, "{layout:?}: {all:?}");
    }
    assert!(Layout::ALL.iter().all(|l| Dress { layout: *l, ..Default::default() }.points(None) == l.size()));
    // Left in the right corner by a wide one, a narrow one opens in that corner.
    let one = [monitor("main", [0, 0, 1920, 1080], 1.0)];
    let mut k = Kept::default();
    k.left("main", [1920 - 290 - 14, 14], Some(290));
    assert_eq!(home(&k, &one, [180, 56], None), Some([1920 - 180 - 14, 14]));
}

/// Settings and themes from before the layouts had these names: every word is read as it was,
/// written as it was, and an older noobify reads what this one writes.
#[test]
fn every_word_saved_before_is_read_and_written_as_it_was() {
    let words = |v: serde_json::Value| v.as_str().unwrap().to_owned();
    assert_eq!(Layout::ALL.map(|l| words(json!(l))), ["pure-text", "micro-pill", "compact-strip", "album-card", "lyrics-bar"]);
    assert_eq!(Surface::ALL.map(|s| words(json!(s))), ["match-theme", "frosted-glass", "art-blur", "transparent", "wireframe"]);
    let old = json!({ "on": true, "layout": "pure-text", "surface": "wireframe", "size": "large", "opacity": 55, "viz": 2, "hide_controls": true, "snap": false, "lyric": true, "with_themes": true, "click_through": false,
        "places": [{ "monitor": "DISPLAY1", "at": [14, 900], "layout": "lyrics-bar", "surface": "art-blur", "size": "compact", "opacity": 90 }] });
    let kept: Kept = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(&kept).unwrap(), old, "nothing lost, nothing added");
    assert!(kept.hides() && !Kept { dress: Dress::default(), ..kept.clone() }.hides(), "Compact Strip's buttons alone are there all along");
    let mut strip = Kept::default();
    strip.flip_hides();
    assert!(strip.hides() && strip.hide_controls && strip.strip_hides);
}

/// The wheel over it is the volume, 5% a notch as on the player bar; from outside it is nothing.
#[test]
fn a_notch_of_the_wheel_is_five_percent() {
    let ctx = egui::Context::default();
    for (over, notches, now) in [(true, -1.0f32, 0.45), (true, 2.0, 0.6), (false, -1.0, 0.5)] {
        let feed = Feed { player: Some(song(200)), ..Default::default() };
        let player = feed.player.clone().unwrap();
        player.set_volume(0.5);
        let wheel = |n: f32| egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, n), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Default::default() };
        let turns = (0..notches.abs() as usize).map(|_| wheel(notches.signum())).collect();
        ctx.run_ui(egui::RawInput { events: turns, ..Default::default() }, |ui| Face::default().turn_volume(ui, &feed, over, 0.0)).textures_delta.clear();
        assert!((player.volume() - now).abs() < 0.001, "{} after {notches}", player.volume());
    }
}

/// Its menu and what it says beside it are in the font it is in itself, every word of them.
#[test]
fn its_menu_is_in_its_own_font() {
    let _one = alone(Kept { on: true, ..Default::default() });
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    for what in [Aside::Menu, Aside::Said("Click-through is on".into(), std::time::Instant::now())] {
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(menu::MENU, 700.0))), ..Default::default() }, |ui| menu::draw(ui, &what));
        out.textures_delta.clear();
        let mut words = 0;
        for shape in flat(&out.shapes) {
            let egui::Shape::Text(t) = shape else { continue };
            for part in &t.galley.job.sections {
                words += 1;
                assert!(crate::fonts::OVERLAY.iter().any(|f| part.format.font_id.family == egui::FontFamily::Name((*f).into())), "{:?} in {:?}", t.galley.job.text, part.format.font_id);
            }
        }
        assert!(words > 1, "{words}");
    }
}

// ---- With the pointer on it, and what it is made of

/// The buttons never put the song away: with the pointer on it its title is still there on
/// every layout, and play is the largest of the three, in a round of the accent.
#[test]
fn the_song_stays_and_play_comes_first_with_the_pointer_on_it() {
    let _one = alone(Kept::default());
    for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
        let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
        kept.dress = Dress { layout, surface, ..Default::default() };
        let d = drawn(&kept, &sung(), 0.8, true);
        let words = said(&d.shapes);
        let title = words.iter().find(|w| w.0.starts_with("Low T")).unwrap_or_else(|| panic!("{layout:?} on {surface:?}: whose buttons are these? {words:?}"));
        assert!(title.1.width() > 40.0, "{layout:?}: {title:?}");
        let rounds: Vec<_> = flat(&d.shapes).into_iter().filter_map(|s| if let egui::Shape::Circle(c) = s { (c.fill.a() > 200 && c.radius > 8.0).then_some(c) } else { None }).collect();
        assert_eq!(rounds.len(), 1, "{layout:?}: one of them is filled");
        let play = Rect::from_center_size(rounds[0].center, vec2(2.0, 2.0) * rounds[0].radius);
        assert!(play.width() >= 24.0, "{layout:?}");
        for w in &words {
            assert!(!w.1.shrink(2.0).intersects(play), "{layout:?}: play is on {:?}", w.0);
        }
    }
}

/// The heart is never on a cover but Floating Art's, which has all else on it too.
#[test]
fn the_heart_is_never_on_the_cover() {
    let _one = alone(Kept::default());
    for (layout, surface) in Layout::ALL.into_iter().flat_map(|l| Surface::ALL.map(|s| (l, s))) {
        let mut kept = Kept { on: true, ..Default::default() };
        kept.dress = Dress { layout, surface, ..Default::default() };
        let d = drawn(&kept, &sung(), 0.8, true);
        let all = flat(&d.shapes);
        let hearts: Vec<Rect> = all.iter().filter_map(|s| if let egui::Shape::Text(t) = s { (t.galley.job.text == crate::songs::HEART_OUTLINE).then(|| t.galley.mesh_bounds.translate(t.pos.to_vec2())) } else { None }).collect();
        assert!(!hearts.is_empty(), "{layout:?}");
        let cover = match layout {
            Layout::PureText => 56.0,
            Layout::MicroPill => 34.0,
            Layout::CompactStrip => 58.0,
            _ => 0.0,
        };
        for heart in hearts {
            assert!(heart.left() > cover + 40.0 && heart.right() < d.size.x - 5.0, "{layout:?} on {surface:?}: {heart:?}");
            let words = said(&d.shapes).into_iter().find(|w| w.1.shrink2(vec2(0.0, 3.0)).intersects(heart));
            assert!(words.is_none(), "{layout:?} on {surface:?}: {heart:?} on {words:?}");
        }
    }
}

/// The overlay's cover goes from color to color with no edge, whatever is on the cover, and
/// no yellow in it turns to olive on a dark theme.
#[test]
fn the_blurred_cover_has_no_patch_and_no_olive() {
    let _lent = theme::lend(theme::THEMES[1].palette.unwrap());
    let mut hard = egui::ColorImage::filled([144, 144], Color32::BLACK);
    let inks = [[120, 100, 10], [90, 10, 60], [10, 20, 120], [125, 125, 125], [110, 30, 10]];
    for (i, px) in hard.pixels.iter_mut().enumerate() {
        let [r, g, b] = inks[(i % 144 / 24 + 2 * (i / 144 / 24)) % inks.len()];
        *px = Color32::from_rgb(r, g, b);
    }
    let made = theme::art_vivid(&hard);
    let [w, h] = made.size;
    for i in (0..w * h).filter(|i| i % w + 1 < w && i / w + 1 < h) {
        for j in [i + 1, i + w] {
            let step = (0..3).map(|n| made.pixels[i].to_array()[n].abs_diff(made.pixels[j].to_array()[n])).max().unwrap();
            assert!(step <= 9, "a step of {step} at {},{}", i % w, i / w);
        }
    }
    for h in 0..360 {
        for l in [0.3, 0.5, 0.7, 0.9] {
            let [_, c, to] = crate::hue::to_oklch(theme::vivid(crate::hue::from_oklch([l, 0.14, h as f32]), false));
            assert!(c < 0.04 || !(68.0..112.0).contains(&to) || (100..145).contains(&h), "{h} at {l} is {to}");
        }
    }
}

/// Frosted Glass is seen through: at 80% about four tenths of what is behind it come through,
/// and it is lighter at its top than at its foot.
#[test]
fn the_glass_is_deep_and_seen_through() {
    let _one = alone(Kept::default());
    let bright = |c: Color32| i32::from(c.g());
    for name in ["Dark", "Abyss", "Sakura", "Light"] {
        let _lent = theme::lend(theme::THEMES.iter().find(|t| t.name == name).unwrap().palette.unwrap());
        let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
        kept.dress = Dress { layout: Layout::LyricsBar, surface: Surface::FrostedGlass, opacity: 80, ..Default::default() };
        let d = drawn(&kept, &Feed::default(), 0.3, false);
        let [white, black] = [Color32::WHITE, Color32::BLACK].map(|under| pixels(&d.ctx, d.shapes.clone(), &d.font, [420, 100], under));
        let through = bright(white[50 * 420 + 30]) - bright(black[50 * 420 + 30]);
        assert!((90..=128).contains(&through), "{name}: {through} of 255");
        assert!(bright(black[8 * 420 + 30]) > bright(black[94 * 420 + 30]) + 6, "{name}: lit from above");
    }
}

/// Compact Strip's visualizer stands on the line of how far the song is: none of it is under
/// that, nor by the buttons.
#[test]
fn the_visualizer_is_clear_of_the_line_and_the_buttons() {
    let _one = alone(Kept::default());
    let feed = Feed { made_up: true, ..sung() };
    for viz in crate::barviz::BarVizKind::ALL.map(|k| k.2) {
        let shot = |viz: u8| {
            let mut kept = Kept { on: true, viz, ..Default::default() };
            kept.dress = Dress { surface: Surface::Transparent, ..Default::default() };
            let d = drawn(&kept, &feed, 1.0, false);
            pixels(&d.ctx, d.shapes, &d.font, [360, 68], Color32::BLACK)
        };
        let (with, without) = (shot(viz), shot(crate::barviz::BarVizKind::Off.number()));
        // (The line's own light goes with the beat, so near it is the line's.)
        let changed = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| y.flat_map(|y| x.clone().map(move |x| y * 360 + x)).filter(|i| with[*i] != without[*i]).count();
        assert_eq!(changed(0..360, 59..68), 0, "{viz}: under the line");
        assert_eq!(changed(248..360, 0..68), 0, "{viz}: by the buttons");
    }
}

/// With motion reduced nothing passes by: a long title has two lines where there is room for
/// them, on Floating Art, and one that ends in an ellipsis elsewhere; and no window is wider
/// or narrower for it.
#[test]
fn a_long_title_ends_cleanly_with_motion_reduced() {
    let _one = alone(Kept::default());
    let feed = long_named();
    let shown = |layout: Layout, still: bool| {
        theme::tests::STILL_HERE.set(Some(still));
        let kept = Kept { on: true, dress: Dress { layout, ..Default::default() }, ..Default::default() };
        let d = drawn(&kept, &feed, 0.2, false);
        let title = flat(&d.shapes).into_iter().find_map(|s| if let egui::Shape::Text(t) = s { t.galley.job.text.starts_with("The Long").then(|| (t.galley.rows.len(), t.galley.elided)) } else { None });
        theme::tests::STILL_HERE.set(None);
        (title.unwrap(), kept.dress.points(d.done.wide).x)
    };
    for layout in [Layout::PureText, Layout::MicroPill, Layout::CompactStrip] {
        assert_eq!(shown(layout, true).0, (1, true), "{layout:?}");
    }
    assert_eq!(shown(Layout::AlbumCard, true).0.0, 2);
    for layout in [Layout::PureText, Layout::MicroPill] {
        assert_eq!(shown(layout, true).1, shown(layout, false).1, "{layout:?}");
        assert_eq!(shown(layout, true).1, layout.snug().unwrap()[1]);
    }
}

fn long_named() -> Feed {
    let player = song(200);
    player.state.locked().queue[0].name = "The Long Way Home Through Every Town We Ever Loved".into();
    Feed { player: Some(player), ..Default::default() }
}

/// The buttons come in a place that is kept for them: with the pointer on it no layout is any
/// wider, no word of the song or its lyrics has moved or gone, and the HUD's line goes from
/// side to side.
#[test]
fn nothing_moves_as_the_buttons_come() {
    let _one = alone(Kept::default());
    for layout in Layout::ALL {
        for viz in [4, crate::barviz::BarVizKind::Off.number()] {
            let mut kept = Kept { on: true, viz, ..Default::default() };
            kept.dress = Dress { layout, surface: Surface::Transparent, ..Default::default() };
            let (rest, on) = (drawn(&kept, &sung(), 0.8, false), drawn(&kept, &sung(), 0.8, true));
            assert_eq!(rest.size, on.size, "{layout:?}");
            // (How far it is in figures gives its place to them on the pill and the HUD.)
            let at = |d: &Drawn| said(&d.shapes).into_iter().filter(|w| !w.0.contains(" / ")).map(|w| (w.0, w.1.min)).collect::<Vec<_>>();
            assert!(!at(&rest).is_empty());
            assert_eq!(at(&rest), at(&on), "{layout:?}");
            if matches!(layout, Layout::PureText | Layout::MicroPill) {
                let words = said(&on.shapes).iter().map(|w| w.1.right()).fold(0.0, f32::max);
                let play = flat(&on.shapes).into_iter().find_map(|s| if let egui::Shape::Circle(c) = s { (c.fill.a() > 200).then_some(c.center.x - c.radius) } else { None }).unwrap();
                assert!(play > words + 25.0, "{layout:?}: room for Previous between {words} and {play}");
            }
            if layout == Layout::PureText {
                let line = flat(&on.shapes).into_iter().filter_map(|s| if let egui::Shape::Rect(r) = s { (r.rect.height() <= 3.0).then_some(r.rect.width()) } else { None }).fold(0.0, f32::max);
                assert!(line >= on.size.x - 21.0, "{line} of {}", on.size.x);
            }
        }
    }
}

/// With no surface the shade of a word is its own outline: four points from any letter there is
/// nothing but what is behind the window.
#[test]
fn the_shade_of_words_alone_is_as_narrow_as_their_letters() {
    let _one = alone(Kept::default());
    let _lent = theme::lend(theme::THEMES[1].palette.unwrap());
    let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
    for surface in [Surface::Transparent, Surface::Wireframe] {
        kept.dress = Dress { layout: Layout::LyricsBar, surface, ..Default::default() };
        let d = drawn(&kept, &sung(), 0.5, false);
        let [w, h] = [420usize, 100usize];
        let px = pixels(&d.ctx, d.shapes.clone(), &d.font, [w, h], Color32::WHITE);
        let words: Vec<_> = d.shapes.iter().flat_map(|c| flat(std::slice::from_ref(c)).into_iter().map(|shape| egui::epaint::ClippedShape { shape, ..c.clone() })).filter(|c| matches!(&c.shape, egui::Shape::Text(t) if t.override_text_color.is_some_and(|c| c.a() == 255))).collect();
        let letters = pixels(&d.ctx, words, &d.font, [w, h], Color32::BLACK);
        let ground = px[30 * w + 24].g();
        let mut clear = 0;
        // (As far down as the line of how far the song is.)
        for (x, y) in (12..w - 12).flat_map(|x| (12..78).map(move |y| (x, y))) {
            let near = (y - 5..=y + 5).any(|j: usize| (x - 5..=x + 5).any(|i: usize| i.abs_diff(x).pow(2) + j.abs_diff(y).pow(2) <= 20 && letters[j * w + i].g() > 8));
            if !near {
                clear += 1;
                assert!(px[y * w + x].g().abs_diff(ground) <= 8, "{surface:?}: {:?} at {x},{y}, not {ground}", px[y * w + x]);
            }
        }
        assert!(clear > 12_000, "{clear}");
    }
}

/// Floating Art's buttons are on the cover itself: nothing with an edge is behind them, on any
/// surface, and the cover is dark enough under them.
#[test]
fn floating_arts_buttons_have_no_box() {
    let _one = alone(Kept::default());
    for surface in Surface::ALL {
        let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
        kept.dress = Dress { layout: Layout::AlbumCard, surface, ..Default::default() };
        let d = drawn(&kept, &sung(), 0.8, true);
        let play = flat(&d.shapes).into_iter().find_map(|s| if let egui::Shape::Circle(c) = s { (c.fill.a() > 200).then_some(c.center) } else { None }).unwrap();
        for s in flat(&d.shapes) {
            let egui::Shape::Rect(r) = s else { continue };
            assert!(!r.rect.contains(play) || r.rect.width() > 190.0 || r.rect.width() < 12.0, "{surface:?}: {:?} behind them", r.rect);
        }
    }
}

/// Of a title passing by, no letter is ever cut through: each is there whole, more or less
/// faint, or not at all.
#[test]
fn no_letter_of_a_passing_title_is_cut() {
    let _one = alone(Kept::default());
    for layout in [Layout::PureText, Layout::MicroPill, Layout::CompactStrip] {
        let mut kept = Kept { on: true, viz: crate::barviz::BarVizKind::Off.number(), ..Default::default() };
        kept.dress = Dress { layout, surface: Surface::Transparent, ..Default::default() };
        let mut seen = 0;
        for tenths in [22, 27, 31, 36] {
            let d = drawn(&kept, &long_named(), tenths as f32 * 0.1, false);
            for c in &d.shapes {
                let egui::Shape::Text(t) = &c.shape else { continue };
                if t.override_text_color.is_some() || !t.galley.job.text.starts_with("The Long") {
                    continue;
                }
                for letter in t.galley.rows.iter().flat_map(|r| r.row.visuals.mesh.vertices.chunks(4).map(|v| (r.pos.x, v))) {
                    let [from, to] = [f32::min, f32::max].map(|f| letter.1.iter().map(|v| t.pos.x + letter.0 + v.pos.x).reduce(f).unwrap());
                    assert!(letter.1.iter().all(|v| v.color == letter.1[0].color), "of one strength");
                    seen += usize::from(letter.1[0].color.a() > 0);
                    assert!(letter.1[0].color.a() == 0 || (from >= c.clip_rect.left() - 1.0 && to <= c.clip_rect.right() + 1.0), "{layout:?}: {from}..{to} in {:?}", c.clip_rect);
                }
            }
        }
        assert!(seen > 100, "{layout:?}: {seen}");
    }
}

/// The menu's chips are in rows as wide as it is, none ragged, and all of its edge is in its
/// window.
#[test]
fn its_menus_rows_end_together() {
    let _one = alone(Kept { on: true, ..Default::default() });
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(menu::MENU, 700.0))), ..Default::default() }, |ui| menu::draw(ui, &Aside::Menu));
    out.textures_delta.clear();
    let mut rows = std::collections::BTreeMap::<i32, (f32, f32)>::new();
    for s in flat(&out.shapes) {
        let egui::Shape::Rect(r) = s else { continue };
        assert!(r.rect.left() >= 0.0 && r.rect.right() <= menu::MENU, "past its window: {:?}", r.rect);
        if (r.rect.height() - crate::views::CONTROL_HEIGHT).abs() < 1.5 && r.rect.top() < 170.0 {
            let row = rows.entry(r.rect.top().round() as i32).or_insert((f32::MAX, 0.0));
            *row = (row.0.min(r.rect.left()), row.1.max(r.rect.right()));
        }
    }
    assert_eq!(rows.len(), 3, "a row each for the layouts, the surfaces and the visualizers: {rows:?}");
    assert!(rows.values().all(|r| (r.0 - 14.0).abs() < 2.0 && (r.1 - (menu::MENU - 14.0)).abs() < 2.0), "{rows:?}");
}
