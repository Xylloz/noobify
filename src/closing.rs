//! One rule for closing a popup window: a click outside it, or Escape, closes it.
//! Never the click that opened it, never the end of a drag, never a click meant for
//! something over it (a menu or list it opened, or another window or dialog on top),
//! and never while it holds changes that closing would lose.
//!
//! `Watch::before` is taken before the window is shown (what was open when the click
//! came, before this frame's widgets react to it), `Watch::closes` after it.
//! egui's `Modal`s close themselves and don't use this.

use eframe::egui::{self, Context, Id, Key, LayerId, Order, Pos2, Rect, Response};

/// What decides whether a popup closes this frame (see `closes`).
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// This frame, and the frame the popup opened in.
    pub frame: u64,
    pub opened: u64,
    /// A click this frame: where it was pressed and where released. `None` when there
    /// was none, or its press came before the popup was there (the click that opened it).
    pub click: Option<(Pos2, Pos2)>,
    pub escape: bool,
    /// The popup and what floats over it as its own part (tooltips, its sub-areas).
    pub rects: Vec<Rect>,
    /// A menu, list or other egui popup was open when the click or key came: it is
    /// that one's to close.
    pub child_open: bool,
    /// Another window or a dialog is over this one: only the top one closes.
    pub covered: bool,
    /// Something is being dragged, or a drag ended this frame.
    pub dragging: bool,
    /// The popup holds changes not saved: only its own buttons close it.
    pub edited: bool,
}

/// Whether the popup closes: Escape, or a click pressed and released outside it.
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

/// Remembered per popup between frames.
#[derive(Clone, Copy)]
struct State {
    opened: u64,
    /// The last frame it was shown: a gap means it was closed and opened again.
    seen: u64,
    /// Where the pointer was last pressed while it was open.
    pressed: Option<Pos2>,
}

/// What was so as the frame began, before the popup was shown (see the module's notes).
pub struct Watch {
    id: Id,
    frame: u64,
    opened: u64,
    pressed: Option<Pos2>,
    escape: bool,
    child_open: bool,
}

impl Watch {
    /// `id` names the popup (any id of its own, stable while it is open).
    pub fn before(ctx: &Context, id: Id) -> Self {
        let id = id.with("closing");
        let frame = ctx.cumulative_frame_nr();
        let (press, escape) = ctx.input(|i| (i.pointer.any_pressed().then(|| i.pointer.press_origin()).flatten(), i.key_pressed(Key::Escape)));
        let child_open = egui::Popup::is_any_open(ctx);
        let state = ctx.data_mut(|d| {
            let s = d.get_temp_mut_or_insert_with(id, || State { opened: frame, seen: frame, pressed: None });
            if s.seen + 1 < frame {
                *s = State { opened: frame, seen: frame, pressed: None };
            }
            s.seen = frame;
            if press.is_some() {
                s.pressed = press;
            }
            *s
        });
        Self { id, frame, opened: state.opened, pressed: state.pressed, escape, child_open }
    }

    /// Whether the popup closes this frame. `shown` is its window's response (`None`
    /// when not shown); `edited` whether it holds changes closing would lose.
    pub fn closes(self, ctx: &Context, shown: Option<&Response>, edited: bool) -> bool {
        let Some(shown) = shown else { return false };
        let (released, dragging) = ctx.input(|i| (i.pointer.any_click().then(|| i.pointer.interact_pos()).flatten(), i.pointer.is_decidedly_dragging()));
        let dragging = dragging || ctx.dragged_id().is_some() || ctx.drag_stopped_id().is_some();
        let click = self.pressed.zip(released);
        if released.is_some() {
            // A press belongs to one click only.
            ctx.data_mut(|d| {
                if let Some(s) = d.get_temp::<State>(self.id) {
                    d.insert_temp(self.id, State { pressed: None, ..s });
                }
            });
        }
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
        closes(&Seen { frame: self.frame, opened: self.opened, click, escape: self.escape, rects, child_open: self.child_open, covered, dragging, edited })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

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
}
