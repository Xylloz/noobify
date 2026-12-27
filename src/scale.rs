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
use eframe::egui::{self, Context, Pos2, Rect, Vec2, vec2};
use std::sync::Mutex;

/// The sizes, as Settings names them.
pub const NAMES: [&str; 3] = ["Default", "Large", "Larger"];
const ZOOM: [f32; 3] = [1.0, 1.15, 1.3];

/// The room the full window comes back to from the mini player with, and that a larger
/// size keeps on the screen, in points.
pub const FULL_MIN: Vec2 = vec2(860.0, 540.0);
/// The least the full window can be made, and the mini player. As points they grow
/// with the zoom, so a larger size also asks Windows for a larger window rather than
/// squeezing the layout.
pub const LEAST: Vec2 = vec2(360.0, 480.0);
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
    /// A size picked since the zoom last changed: the full window grows or shrinks
    /// with it (not for a zoom only held to what fits the screen).
    picked: bool,
    /// Where the full window goes for the new size, in screen points, and whether that
    /// moves it.
    full_to: Option<(Rect, bool)>,
    /// The full window's size at zoom 1 it was last grown or shrunk from, and the size
    /// that made, in screen points: while it stays that size, the next change starts
    /// from the same one, so a window held back by the screen shrinks back to where it
    /// was.
    full_kept: Option<(Vec2, Vec2)>,
}

static STATE: Mutex<State> = Mutex::new(State { size: None, last: None, measured: 1.0, screen: None, sized: None, mini_was: None, picked: false, full_to: None, full_kept: None });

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
    {
        let mut s = state();
        s.picked |= s.size != Some(size);
        s.size = Some(size);
    }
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

/// Where the full window goes for a new zoom: `base` (its size in screen points at
/// zoom 1) at `zoom`, from `window` (where it is now, in screen points). Grown, it is
/// held to `work`, the room its monitor leaves to windows, and moved back onto it
/// where it would run past an edge; it is never made smaller by growing. Shrunk, it
/// keeps its corner.
pub fn grown(window: Rect, base: Vec2, zoom: f32, work: Rect) -> Rect {
    let want = base * zoom;
    let size = want.min(work.size()).max(window.size().min(want));
    let mut at = window.min;
    if size.x > window.width() || size.y > window.height() {
        at.x = at.x.min(work.right() - size.x).max(work.left());
        at.y = at.y.min(work.bottom() - size.y).max(work.top());
    }
    Rect::from_min_size(at, size)
}

/// The full window's next place for a step from zoom `now` to `want`: from `window`
/// (where it is, in screen points), or from `pending`, where the step before sent it
/// and it hasn't arrived yet. `kept` is the size at zoom 1 the last step started from
/// and the size it made: it is started from again while a step is pending or the
/// window is still that size, so steps taken quickly never measure a window that
/// hasn't been resized yet. The place, and the new `kept`.
fn step_full(window: Rect, pending: Option<Rect>, kept: Option<(Vec2, Vec2)>, now: f32, want: f32, work: Rect) -> (Rect, (Vec2, Vec2)) {
    let base = match kept {
        Some((base, made)) if pending.is_some() || (made - window.size()).length() < 2.0 => base,
        _ => window.size() / now,
    };
    let to = grown(pending.unwrap_or(window), base, want, work);
    (to, (base, to.size()))
}

/// Whether a size picked moves the full window: only on the frame the zoom changes
/// for it. Taken either way, so a pick the screen held to the same zoom can't move
/// the window later (on a larger monitor, say).
fn pick_taken(picked: &mut bool, want: f32, now: f32) -> bool {
    std::mem::take(picked) && (want - now).abs() > 0.001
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
    // (A window held in place by its pin keeps its size too.)
    let locked = crate::pin::locked();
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
    let picked = pick_taken(&mut s.picked, want, now);
    if (want - now).abs() > 0.001 {
        ctx.set_zoom_factor(want);
        // The mini player's few things are laid out for its size in points: it grows
        // and shrinks with them. So does the full window, by as much, while the screen
        // has room for it: not maximised or full screen, and not past the room its
        // monitor leaves to windows. (Where it can't, it keeps its size, as a browser's
        // does.)
        s.mini_was = mini.then_some(room);
        let pending = s.full_to.take().map(|(to, _)| to);
        let measured = s.measured;
        let (maximized, fullscreen, outer) = ctx.input(|i| {
            let v = i.viewport();
            (v.maximized.unwrap_or(false), v.fullscreen.unwrap_or(false), v.outer_rect)
        });
        if picked
            && !mini
            && !locked
            && !maximized
            && !fullscreen
            && let Some(outer) = outer
        {
            let window = Rect::from_min_size((outer.min.to_vec2() * measured).to_pos2(), room * now);
            // (The window's own display scale: its screen points are its pixels over it.)
            let native = ctx.pixels_per_point() / now;
            if let Some(work) = crate::pin::work_area(window.center(), native) {
                let (to, kept) = step_full(window, pending, s.full_kept, now, want, work);
                s.full_kept = Some(kept);
                s.full_to = Some((to, to.min != window.min));
            }
        }
        // (Sizes asked for now would be read in this zoom's points: next frame.)
        return;
    }
    let least = if mini { MINI_MIN } else { LEAST };
    // Windows holds the smallest size in pixels: given again in points, it follows
    // the zoom.
    if s.sized != Some((now, mini)) {
        s.sized = Some((now, mini));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(least));
        if s.mini_was.is_none() {
            // (A frame for that to take. Into or out of the mini player, `set_mini`
            // sizes the window itself. Asked for now, or an idle window would wait for
            // its next redraw to be resized.)
            if s.full_to.is_some() || room.x < least.x - 0.5 || room.y < least.y - 0.5 {
                ctx.request_repaint();
            }
            return;
        }
    }
    // That holds the window only while it is dragged: one resized from code, as for a
    // larger size, or started small, is grown to the least room here.
    let full_to = s.full_to.take().filter(|_| !mini);
    let size = match s.mini_was.take() {
        Some(was) if mini => was,
        _ => full_to.map_or(room, |(to, _)| to.size() / now),
    };
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if !maximized && (size != room || room.x < least.x - 0.5 || room.y < least.y - 0.5) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.max(least)));
    }
    if let Some((to, true)) = full_to
        && !maximized
    {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition((to.min.to_vec2() / now).to_pos2()));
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

    /// Sizes stepped faster than the window is resized start from the same size each
    /// time, and come back to it.
    #[test]
    fn quick_steps_come_back_to_the_size_they_started_from() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(2560.0, 1400.0));
        let window = Rect::from_min_size(Pos2::new(100.0, 50.0), vec2(1280.0, 800.0));
        let (large, kept) = step_full(window, None, None, 1.0, 1.15, work);
        assert_eq!(kept.0, vec2(1280.0, 800.0));
        // Larger asked before Large's resize arrived: the window is still 1280 by 800.
        let (larger, kept) = step_full(window, Some(large), Some(kept), 1.15, 1.3, work);
        assert_eq!(kept.0, vec2(1280.0, 800.0));
        assert!((larger.size() - vec2(1664.0, 1040.0)).length() < 1e-3, "{larger:?}");
        // Back to the usual size, still before any resize arrived, or after Larger's.
        let (back, kept) = step_full(window, Some(larger), Some(kept), 1.3, 1.0, work);
        assert_eq!((back.size(), kept.0), (vec2(1280.0, 800.0), vec2(1280.0, 800.0)));
        let (back, _) = step_full(larger, None, Some((vec2(1280.0, 800.0), larger.size())), 1.3, 1.0, work);
        assert_eq!(back.size(), vec2(1280.0, 800.0));
        // A window resized by hand since starts from its own size.
        let dragged = Rect::from_min_size(window.min, vec2(1500.0, 900.0));
        let (_, kept) = step_full(dragged, None, Some((vec2(1280.0, 800.0), vec2(1472.0, 920.0))), 1.15, 1.0, work);
        assert!((kept.0 - vec2(1500.0, 900.0) / 1.15).length() < 1e-3);
    }

    /// A size the screen holds to the zoom already in use moves nothing, then or later.
    #[test]
    fn a_pick_held_by_the_screen_lapses() {
        let mut picked = true;
        assert!(!pick_taken(&mut picked, 1.0, 1.0));
        assert!(!picked);
        assert!(!pick_taken(&mut picked, 1.3, 1.0));
        let mut picked = true;
        assert!(pick_taken(&mut picked, 1.15, 1.0));
        assert!(!picked);
    }

    #[test]
    fn a_larger_size_grows_the_window_while_the_screen_has_room() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1032.0));
        let window = Rect::from_min_size(Pos2::new(100.0, 50.0), vec2(1280.0, 800.0));
        let base = vec2(1280.0, 800.0);
        // Room for Large: as much larger as the size, from the same corner.
        let large = grown(window, base, 1.15, work);
        assert_eq!(large.min, window.min);
        assert!((large.size() - vec2(1472.0, 920.0)).length() < 1e-3, "{large:?}");
        // Larger would run past the bottom: moved up onto the screen, its height held
        // to the room the taskbar leaves.
        let larger = grown(large, base, 1.3, work);
        assert!((larger.width() - 1664.0).abs() < 1e-3 && larger.height() == 1032.0, "{larger:?}");
        assert!(work.contains_rect(larger), "{larger:?}");
        // Back to the usual size: where it was, from the corner it is at.
        let back = grown(larger, base, 1.0, work);
        assert_eq!(back.size(), base);
        assert_eq!(back.min, larger.min);
        // A window on the right of the screen is moved left as it grows, never past the
        // screen's left edge.
        let right = Rect::from_min_size(Pos2::new(600.0, 100.0), vec2(1280.0, 800.0));
        let moved = grown(right, base, 1.3, work);
        assert!(work.contains_rect(moved) && moved.right() == 1920.0, "{moved:?}");
        // A window larger than the room already is never made smaller by growing.
        let huge = Rect::from_min_size(Pos2::ZERO, vec2(2000.0, 1100.0));
        assert_eq!(grown(huge, vec2(1600.0, 900.0), 1.3, work).size(), huge.size());
        // A screen with no room to spare: the size is kept.
        let full = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0));
        assert_eq!(grown(full, base, 1.3, full), full);
    }
}
