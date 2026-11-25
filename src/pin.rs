//! Pinning the window: the pin in the top bar (and on the mini player) keeps noobify
//! over other windows and holds it where it is, the same size, until it is unpinned.
//! What pinning does can be narrowed from the pin's right-click menu: only staying on
//! top, or only staying put. A pinned window comes back pinned, in the same place.
//!
//! While locked, the window can't be dragged, resized or maximised from noobify, and
//! if anything else moves it (Windows' snapping keys, say) it goes back.

use crate::config;
use eframe::egui::{self, Context, Pos2, Ui};
use std::sync::Mutex;

struct State {
    /// The settings, read once: pinned, stay on top, stay in place.
    read: bool,
    pin: bool,
    top: bool,
    lock: bool,
    /// The place being held, once known, in screen points (see `scale`). Taken again
    /// shortly after noobify itself moves the window (into or out of the mini player).
    at: Option<Pos2>,
    /// Frames to wait before taking the place, while the window settles.
    settle: u32,
    /// The window level last asked for, so it's asked only when it changes.
    level: Option<bool>,
}

static STATE: Mutex<State> = Mutex::new(State { read: false, pin: false, top: true, lock: true, at: None, settle: 0, level: None });

fn state() -> std::sync::MutexGuard<'static, State> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !s.read {
        let c = config::load();
        (s.read, s.pin, s.top, s.lock) = (true, c.pin, c.pin_top, c.pin_lock);
    }
    s
}

/// Whether the window is held where it is: pinned, with "Stay in place" on.
pub fn locked() -> bool {
    let s = state();
    s.pin && s.lock
}

/// Where a pinned window was left, to open there.
pub fn start_at() -> Option<[f32; 2]> {
    let c = config::load();
    let at = if c.pin && c.pin_lock { c.pin_at } else { None }?;
    // (Not when that place is on no screen now, say a monitor since unplugged.)
    on_a_screen(at[0] + 40.0, at[1] + 20.0).then_some(at)
}

#[cfg(windows)]
fn on_a_screen(x: f32, y: f32) -> bool {
    use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint}};
    !unsafe { MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONULL) }.is_null()
}

#[cfg(not(windows))]
fn on_a_screen(_: f32, _: f32) -> bool {
    true
}

/// noobify is about to move the window itself: the place held is taken again once it
/// has settled.
pub fn moving() {
    let mut s = state();
    s.at = None;
    s.settle = 20;
}

/// Each frame: keeps the window's level, and a locked window where it was pinned.
pub fn keep(ctx: &Context, mini: bool) {
    let mut s = state();
    // (The mini player always stays on top.)
    let top = mini || (s.pin && s.top);
    if s.level != Some(top) {
        s.level = Some(top);
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
    }
    if !(s.pin && s.lock) {
        s.at = None;
        return;
    }
    let (outer, minimized, maximized) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().minimized.unwrap_or(false), i.viewport().maximized.unwrap_or(false)));
    // (In screen points: a change of interface size isn't a move.)
    let Some(now) = outer.map(|r| crate::scale::to_screen(r.min.to_vec2()).to_pos2()) else { return };
    if minimized || maximized {
        return;
    }
    if s.settle > 0 {
        s.settle -= 1;
        ctx.request_repaint();
        return;
    }
    match s.at {
        None => {
            s.at = Some(now);
            // (The full window's place is the one it opens at next time.)
            if !mini {
                config::update(|c| c.pin_at = Some([now.x, now.y]));
            }
        }
        Some(at) if (at - now).length() > 1.0 => ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(crate::scale::from_screen(ctx, at))),
        _ => {}
    }
}

/// The pin, in `rect`: click to pin or unpin, right-click for what pinning does.
pub fn button(ui: &Ui, rect: egui::Rect, mini: bool) {
    let p = crate::theme::pal();
    let (pin, top, lock) = {
        let s = state();
        (s.pin, s.top, s.lock)
    };
    let hint = match (pin, mini) {
        (true, _) => "Unpin (right-click for options)",
        (false, true) => "Pin in place (right-click for options)",
        (false, false) => "Pin: stay on top and in place (right-click for options)",
    };
    // The pin stands upright when pinned, leans when not.
    let glyph = "\u{f08d}";
    let resp = crate::views::ctl_at(ui, rect, "pin", glyph, if mini { 12.0 } else { 13.0 }, if pin { p.accent } else { p.dim }, hint);
    if pin {
        ui.painter().circle_filled(rect.center_bottom() + egui::vec2(0.0, -2.0), 1.6, p.accent);
    }
    if resp.clicked() {
        set(!pin);
    }
    resp.context_menu(|ui| {
        let (mut top, mut lock) = (top, lock);
        ui.label(egui::RichText::new("When pinned").size(11.5).color(p.dim));
        // (One of them stays on, or pinning would do nothing.)
        if ui.add_enabled(lock || !top, egui::Checkbox::new(&mut top, "Stay on top of other windows")).changed() {
            state().top = top;
            config::update(|c| c.pin_top = top);
        }
        if ui.add_enabled(top || !lock, egui::Checkbox::new(&mut lock, "Stay in place, the same size")).changed() {
            state().lock = lock;
            config::update(|c| c.pin_lock = lock);
            moving();
        }
        ui.separator();
        if ui.button(if pin { "Unpin" } else { "Pin now" }).clicked() {
            set(!pin);
            ui.close();
        }
    });
}

fn set(on: bool) {
    config::update(|c| c.pin = on);
    let mut s = state();
    s.pin = on;
    s.at = None;
    s.settle = 0;
}
