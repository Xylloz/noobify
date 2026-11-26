//! Interface size: everything drawn larger together, text, buttons, covers and the
//! room between them, through egui's zoom on top of Windows' own display scale. Set
//! in Settings, or stepped with Ctrl+= and Ctrl+- (Ctrl+0 back to the usual size);
//! both go through `set`, so the setting saved is always the size shown.
//!
//! egui's own zoom keys are turned off: they stepped by tenths and saved nothing.
//!
//! Places kept for the window (the mini player's, a pinned window's) are in "screen
//! points", Windows' points before this zoom, so they stay put when the size changes.

use crate::config;
use crate::keys::{self, Act};
use eframe::egui::{self, Context, Pos2, Vec2, vec2};
use std::sync::Mutex;

/// The sizes, as Settings names them.
pub const NAMES: [&str; 3] = ["Default", "Large", "Larger"];
const ZOOM: [f32; 3] = [1.0, 1.15, 1.3];

/// The least room the full window's layout is made for, in points, and the mini
/// player's. As points they grow with the zoom, so a larger size also asks Windows
/// for a larger window rather than squeezing the layout.
pub const FULL_MIN: Vec2 = vec2(860.0, 540.0);
pub const MINI_MIN: Vec2 = vec2(320.0, 110.0);

struct State {
    /// The size picked (an index into `NAMES`), once read from the settings.
    size: Option<u8>,
    /// The zoom of the frame before (`None`: the first frame, at egui's usual 1).
    last: Option<f32>,
    /// The zoom the window's measurements of this frame were taken in: the frame
    /// before's.
    measured: f32,
    /// The screen's size in screen points, once measured.
    screen: Option<Vec2>,
    /// The zoom and the window (mini or full) the smallest size was last set for.
    sized: Option<(f32, bool)>,
    /// The mini player's size in points before the zoom changed, to keep.
    mini_was: Option<Vec2>,
}

static STATE: Mutex<State> = Mutex::new(State { size: None, last: None, measured: 1.0, screen: None, sized: None, mini_was: None });

fn state() -> std::sync::MutexGuard<'static, State> {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.size.is_none() {
        s.size = Some(config::load().ui_size.min(2));
    }
    s
}

/// The size picked.
pub fn size() -> u8 {
    state().size.unwrap_or(0)
}

/// Picks a size, saves it, and has it drawn from the next frame on.
pub fn set(ctx: &Context, size: u8) {
    let size = size.min(2);
    state().size = Some(size);
    config::update(|c| c.ui_size = size);
    ctx.request_repaint();
}

/// Draws the first frame at the size picked already, so nothing is laid out in the
/// usual size first (the mini player, opened at the start, would keep it).
pub fn start(ctx: &Context) {
    ctx.set_zoom_factor(zoom(size()));
}

/// The zoom a size asks for.
pub fn zoom(size: u8) -> f32 {
    ZOOM[size.min(2) as usize] * crate::record::pixels()
}

/// The size a shortcut leads to from `size`; `None` for other shortcuts.
pub fn stepped(size: u8, act: Act) -> Option<u8> {
    match act {
        Act::Bigger => Some((size + 1).min(2)),
        Act::Smaller => Some(size.saturating_sub(1)),
        Act::NormalSize => Some(0),
        _ => None,
    }
}

/// The zoom used for `size` on a screen of `screen` screen points: no more than lets
/// the full window's least size fit on it (less a taskbar's worth of height), as a
/// window larger than the screen would hide its own edges.
pub fn fitted(size: u8, screen: Option<Vec2>) -> f32 {
    let want = zoom(size);
    match screen {
        // (A test run drawn at more pixels is larger than the screen on purpose.)
        Some(s) if s.x > 0.0 && s.y > 0.0 && crate::record::pixels() == 1.0 => want.min((s.x / FULL_MIN.x).min((s.y - 48.0) / FULL_MIN.y)).max(1.0),
        _ => want,
    }
}

/// A measurement of the window (its `outer_rect` or `inner_rect`) in screen points.
pub fn to_screen(v: Vec2) -> Vec2 {
    v * state().measured
}

/// A place in screen points, in the points a viewport command sent now is read in.
pub fn from_screen(ctx: &Context, at: Pos2) -> Pos2 {
    (at.to_vec2() / ctx.zoom_factor()).to_pos2()
}

/// Each frame: the size shortcuts, the zoom for the size picked, and the window
/// held to the least room the layout is made for.
///
/// A new zoom is in use from the frame after it is set, and Windows' measurements of
/// the window and the screen arrive in the old zoom's points for one frame more: the
/// screen is measured only once they agree, and the window from egui's own area,
/// which egui keeps right through the change.
pub fn keep(ctx: &Context, mini: bool) {
    for act in keys::pressed(ctx) {
        let now = size();
        if let Some(to) = stepped(now, act)
            && to != now
        {
            set(ctx, to);
        }
    }
    let now = ctx.zoom_factor();
    let mut s = state();
    s.measured = s.last.unwrap_or(1.0);
    if s.measured == now
        && let Some(m) = ctx.input(|i| i.viewport().monitor_size)
    {
        s.screen = Some(m * now);
    }
    s.last = Some(now);
    let room = ctx.content_rect().size();
    let want = fitted(s.size.unwrap_or(0), s.screen);
    if (want - now).abs() > 0.001 {
        ctx.set_zoom_factor(want);
        // The mini player's few things are laid out for its size in points: it grows
        // and shrinks with them. (The full window keeps its size, as a browser's does.)
        s.mini_was = mini.then_some(room);
        // (Sizes asked for now would be read in this zoom's points: next frame.)
        return;
    }
    let least = if mini { MINI_MIN } else { FULL_MIN };
    // Windows holds the smallest size in pixels: given again in points, it follows
    // the zoom.
    if s.sized != Some((now, mini)) {
        s.sized = Some((now, mini));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(least));
        if s.mini_was.is_none() {
            // (A frame for that to take. Into or out of the mini player, `set_mini`
            // sizes the window itself.)
            return;
        }
    }
    // That holds the window only while it is dragged: one resized from code, as for a
    // larger size, or started small, is grown to the least room here.
    let size = match s.mini_was.take() {
        Some(was) if mini => was,
        _ => room,
    };
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if !maximized && (size != room || room.x < least.x - 0.5 || room.y < least.y - 0.5) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.max(least)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcuts_step_through_the_sizes() {
        assert_eq!(stepped(0, Act::Bigger), Some(1));
        assert_eq!(stepped(1, Act::Bigger), Some(2));
        assert_eq!(stepped(2, Act::Bigger), Some(2));
        assert_eq!(stepped(2, Act::Smaller), Some(1));
        assert_eq!(stepped(0, Act::Smaller), Some(0));
        assert_eq!(stepped(2, Act::NormalSize), Some(0));
        assert_eq!(stepped(1, Act::Home), None);
    }

    #[test]
    fn a_size_never_outgrows_the_screen() {
        // A 1080p screen at 100 %: room for every size.
        assert_eq!(fitted(2, Some(vec2(1920.0, 1080.0))), 1.3);
        // At 150 % it is 1280 by 720 points: Larger is held to what fits.
        let held = fitted(2, Some(vec2(1280.0, 720.0)));
        assert!(held < 1.3 && held > 1.15 && FULL_MIN.y * held <= 720.0 - 48.0 + 0.01, "{held}");
        // Never smaller than the usual size, however small the screen.
        assert_eq!(fitted(1, Some(vec2(800.0, 500.0))), 1.0);
        assert_eq!(fitted(1, None), 1.15);
        assert_eq!(fitted(0, Some(vec2(1920.0, 1080.0))), 1.0);
    }
}
