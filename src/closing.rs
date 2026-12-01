//! One rule for closing a popup window: a click outside it, or Escape, closes it.
//! Never the click that opened it, never the end of a drag, never a click meant for
//! something over it (a menu or list it opened, or another window or dialog on top),
//! and never while it holds changes that closing would lose.
//!
//! The click outside is the popup's alone: `swallow` takes its press and release out
//! of the window's input before egui sees them, so nothing under the popup is clicked,
//! pressed or dragged by it. Moving and the wheel still go through, so the page under
//! it still scrolls as before.
//!
//! `Watch::before` is taken before the window is shown, `Watch::closes` after it.
//! egui's `Modal`s close themselves and don't use this.

use eframe::egui::{self, Context, Event, Id, Key, LayerId, Order, Pos2, Rect, Response};

/// What decides whether a popup closes this frame (see `closes`).
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// This frame, and the frame the popup opened in.
    pub frame: u64,
    pub opened: u64,
    /// A click outside it this frame, taken from the input by `swallow`: where it was
    /// pressed and where released.
    pub click: Option<(Pos2, Pos2)>,
    pub escape: bool,
    /// The popup and what floats over it as its own part (tooltips, its sub-areas).
    pub rects: Vec<Rect>,
    /// A menu, list or other egui popup was open when the click or key came: it is
    /// that one's to close.
    pub child_open: bool,
    /// Another window or a dialog is over this one: only the top one closes.
    pub covered: bool,
    /// The pointer moved too far between press and release for a click.
    pub dragging: bool,
    /// The popup holds changes not saved: only its own buttons close it.
    pub edited: bool,
}

/// Whether the popup closes: Escape, or a click pressed and released outside it.
#[allow(dead_code)]
pub fn closes(s: &Seen) -> bool {
    if s.edited || s.child_open || s.covered {
        return false;
    }
    if s.escape {
        return true;
    }
    let inside = |p: Pos2| s.rects.iter().any(|r| r.contains(p));
    s.opened < s.frame && !s.dragging && s.click.is_some_and(|(down, up)| !inside(down) && !inside(up))
}

/// The popup on top as last drawn, whose clicks outside `swallow` takes.
#[derive(Clone, Debug)]
pub struct Target {
    /// The popup's own id (see `Watch`), and the frame it was drawn in.
    pub id: Id,
    pub frame: u64,
    /// The popup and what floats over it as its own part.
    pub rects: Vec<Rect>,
    /// A menu or list it opened is showing: a click outside is that one's, and goes
    /// through as egui would have it.
    pub child_open: bool,
}

/// Takes the presses outside `target` out of `events`, with the releases that end
/// them (`pressing` holds where one was pressed until then). Returns the click so
/// taken, as where it was pressed and where released.
pub fn filter(events: &mut Vec<Event>, target: Option<&Target>, pressing: &mut Option<Pos2>) -> Option<(Pos2, Pos2)> {
    let mut click = None;
    events.retain(|e| match *e {
        Event::PointerButton { pos, pressed: true, .. } if pressing.is_none() => {
            let outside = target.is_some_and(|t| !t.child_open && !t.rects.iter().any(|r| r.contains(pos)));
            if outside {
                *pressing = Some(pos);
            }
            !outside
        }
        // (Another button while one taken is held: taken too.)
        Event::PointerButton { pressed: true, .. } => false,
        Event::PointerButton { pos, pressed: false, .. } => match pressing.take() {
            Some(down) => {
                click = Some((down, pos));
                false
            }
            None => true,
        },
        _ => true,
    });
    click
}

fn target_id() -> Id {
    Id::NULL.with("closing-target")
}

/// For the app's `raw_input_hook`: takes a click outside the popup on top (as last
/// drawn) out of the input, for that popup to close by (see `Watch`).
pub fn swallow(ctx: &Context, raw: &mut egui::RawInput) {
    let frame = ctx.cumulative_frame_nr();
    let (target, mut pressing) = ctx.data(|d| (d.get_temp::<Target>(target_id()), d.get_temp::<Option<Pos2>>(target_id().with("pressing")).flatten()));
    // Only a popup drawn in the last frame: one closed since takes no clicks.
    let target = target.filter(|t| t.frame + 1 >= frame);
    let click = filter(&mut raw.events, target.as_ref(), &mut pressing);
    ctx.data_mut(|d| {
        d.insert_temp(target_id().with("pressing"), pressing);
        if let (Some(t), Some(click)) = (&target, click) {
            d.insert_temp(t.id.with("clicked"), Some(click));
        }
    });
}

/// Remembered per popup between frames.
#[allow(dead_code)]
#[derive(Clone, Copy)]
struct State {
    opened: u64,
    /// The last frame it was shown: a gap means it was closed and opened again.
    seen: u64,
}

/// What was so as the frame began, before the popup was shown (see the module's notes).
#[allow(dead_code)]
pub struct Watch {
    id: Id,
    frame: u64,
    opened: u64,
    click: Option<(Pos2, Pos2)>,
    escape: bool,
    child_open: bool,
}

#[allow(dead_code)]
impl Watch {
    /// `id` names the popup (any id of its own, stable while it is open).
    pub fn before(ctx: &Context, id: Id) -> Self {
        let id = id.with("closing");
        let frame = ctx.cumulative_frame_nr();
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let child_open = egui::Popup::is_any_open(ctx);
        let (opened, click) = ctx.data_mut(|d| {
            let s = d.get_temp_mut_or_insert_with(id, || State { opened: frame, seen: frame });
            if s.seen + 1 < frame {
                *s = State { opened: frame, seen: frame };
            }
            s.seen = frame;
            let opened = s.opened;
            // A click `swallow` took for it: its own, once.
            (opened, d.remove_temp::<Option<(Pos2, Pos2)>>(id.with("clicked")).flatten())
        });
        Self { id, frame, opened, click, escape, child_open }
    }

    /// Whether the popup closes this frame. `shown` is its window's response (`None`
    /// when not shown); `edited` whether it holds changes closing would lose.
    pub fn closes(self, ctx: &Context, shown: Option<&Response>, edited: bool) -> bool {
        let Some(shown) = shown else { return false };
        let max_click = ctx.memory(|m| m.options.input_options.max_click_dist);
        let dragging = self.click.is_some_and(|(down, up)| down.distance(up) > max_click);
        let layer = shown.layer_id;
        let (rects, covered) = ctx.memory(|m| {
            let areas = m.areas();
            let visible = areas.visible_layer_ids();
            let mut rects = vec![shown.rect];
            rects.extend(visible.iter().filter(|l| l.order == Order::Tooltip || areas.parent_layer(**l) == Some(layer)).filter_map(|l| m.area_rect(l.id)));
            // Layers go back to front: a window shown after this one in the order is over it.
            let over = m.layer_ids().skip_while(|l| *l != layer).skip(1).any(|l: LayerId| l.order == Order::Middle && visible.contains(&l) && areas.parent_layer(l) != Some(layer));
            (rects, over || !m.is_above_modal_layer(layer))
        });
        let target = Target { id: self.id, frame: self.frame, rects: rects.clone(), child_open: egui::Popup::is_any_open(ctx) };
        let closing = closes(&Seen { frame: self.frame, opened: self.opened, click: self.click, escape: self.escape, rects, child_open: self.child_open, covered, dragging, edited });
        // The top one takes the next click outside it (see `swallow`); not one closing
        // now, or the first click after Escape (the pointer not moved, so no frame
        // between) would be taken for a popup no longer there.
        if !covered && !closing {
            ctx.data_mut(|d| d.insert_temp(target_id(), target));
        }
        closing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{PointerButton, pos2, vec2};

    fn popup() -> Seen {
        Seen { frame: 10, opened: 5, rects: vec![Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 150.0))], ..Default::default() }
    }

    const OUT: Pos2 = pos2(20.0, 20.0);
    const IN: Pos2 = pos2(150.0, 150.0);

    #[test]
    fn a_click_outside_closes_and_one_inside_doesnt() {
        assert!(closes(&Seen { click: Some((OUT, OUT)), ..popup() }));
        assert!(!closes(&Seen { click: Some((IN, IN)), ..popup() }));
        assert!(!closes(&popup()));
    }

    #[test]
    fn escape_closes() {
        assert!(closes(&Seen { escape: true, ..popup() }));
    }

    #[test]
    fn not_the_click_that_opened_it() {
        assert!(!closes(&Seen { opened: 10, click: Some((OUT, OUT)), ..popup() }));
    }

    #[test]
    fn a_press_inside_let_go_outside_isnt_a_click_outside() {
        assert!(!closes(&Seen { click: Some((IN, OUT)), ..popup() }));
        assert!(!closes(&Seen { click: Some((OUT, IN)), ..popup() }));
    }

    #[test]
    fn not_at_the_end_of_a_drag() {
        assert!(!closes(&Seen { click: Some((OUT, OUT)), dragging: true, ..popup() }));
    }

    #[test]
    fn a_click_in_a_tooltip_or_part_of_it_isnt_outside() {
        let tip = Rect::from_min_size(pos2(0.0, 0.0), vec2(60.0, 40.0));
        let mut s = popup();
        s.rects.push(tip);
        assert!(!closes(&Seen { click: Some((OUT, OUT)), ..s }));
    }

    #[test]
    fn a_menu_it_opened_closes_first() {
        assert!(!closes(&Seen { click: Some((OUT, OUT)), child_open: true, ..popup() }));
        assert!(!closes(&Seen { escape: true, child_open: true, ..popup() }));
    }

    #[test]
    fn only_the_top_one_closes() {
        assert!(!closes(&Seen { click: Some((OUT, OUT)), covered: true, ..popup() }));
        assert!(!closes(&Seen { escape: true, covered: true, ..popup() }));
    }

    #[test]
    fn changes_keep_it_open() {
        assert!(!closes(&Seen { click: Some((OUT, OUT)), edited: true, ..popup() }));
        assert!(!closes(&Seen { escape: true, edited: true, ..popup() }));
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    fn target() -> Target {
        Target { id: Id::NULL, frame: 0, rects: popup().rects, child_open: false }
    }

    #[test]
    fn a_click_outside_is_taken_moves_and_wheel_are_not() {
        let wheel = Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -40.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown };
        let mut events = vec![Event::PointerMoved(OUT), button(OUT, true), wheel.clone()];
        let mut pressing = None;
        assert_eq!(filter(&mut events, Some(&target()), &mut pressing), None);
        assert_eq!(events, vec![Event::PointerMoved(OUT), wheel]);
        // Its release, a frame later, is taken too, and makes the click.
        let mut events = vec![button(OUT, false)];
        assert_eq!(filter(&mut events, Some(&target()), &mut pressing), Some((OUT, OUT)));
        assert!(events.is_empty());
        assert_eq!(pressing, None);
    }

    #[test]
    fn a_click_inside_goes_through() {
        let mut events = vec![button(IN, true), button(IN, false)];
        let mut pressing = None;
        assert_eq!(filter(&mut events, Some(&target()), &mut pressing), None);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn a_press_inside_let_go_outside_goes_through() {
        let mut events = vec![button(IN, true), button(OUT, false)];
        let mut pressing = None;
        assert_eq!(filter(&mut events, Some(&target()), &mut pressing), None);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn nothing_is_taken_without_a_popup_or_with_its_menu_open() {
        for t in [None, Some(Target { child_open: true, ..target() })] {
            let mut events = vec![button(OUT, true), button(OUT, false)];
            let mut pressing = None;
            assert_eq!(filter(&mut events, t.as_ref(), &mut pressing), None);
            assert_eq!(events.len(), 2);
        }
    }

    /// A popup over a button, in a real egui frame: a click outside the popup, on the
    /// button, closes the popup and doesn't press the button.
    #[test]
    fn the_click_that_closes_it_doesnt_reach_what_is_under_it() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let under = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 30.0));
        let at = under.center();
        let (mut open, mut pressed, mut clicked) = (true, false, false);
        for frame in 0..10 {
            let mut events = vec![Event::PointerMoved(at)];
            match frame {
                4 => events.push(button(at, true)),
                5 => events.push(button(at, false)),
                _ => {}
            }
            let mut raw = egui::RawInput { events, screen_rect: Some(screen), time: Some(frame as f64 * 0.1), ..Default::default() };
            swallow(&ctx, &mut raw);
            let mut out = ctx.run_ui(raw, |ui| {
                let hit = ui.interact(under, Id::unique("under"), egui::Sense::click_and_drag());
                pressed |= hit.is_pointer_button_down_on() || hit.drag_started();
                clicked |= hit.clicked();
                if open {
                    let watch = Watch::before(ui.ctx(), Id::unique("popup"));
                    let shown = egui::Window::new("popup").fixed_pos(pos2(200.0, 150.0)).show(ui.ctx(), |ui| ui.label("Hello"));
                    open &= !watch.closes(ui.ctx(), shown.as_ref().map(|s| &s.response), false);
                }
            });
            out.textures_delta.clear();
        }
        assert!(!open, "the click outside didn't close it");
        assert!(!pressed && !clicked, "the click went through to the button under it");
    }
}
