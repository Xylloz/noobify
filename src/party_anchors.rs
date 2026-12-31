//! Where each person in the party is on screen, as the frame drew them: what comes from
//! someone (a reaction, say) sets off from their own picture. Whoever draws a picture of
//! one of them says so (`record`); whoever needs it asks by their id in the party
//! (`anchor_for`, see `along::public_id`). A place not drawn again is forgotten.

use eframe::egui::{self, LayerId, Rect, Ui};
use std::collections::HashMap;

/// Which picture of them it is. One earlier here goes before one later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    /// In the panel on the right: the faces on its rail, or the party's list.
    Panel,
    /// One's own, in the top bar's corner.
    Corner,
}

/// Someone's picture: where it is, and on which layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub rect: Rect,
    pub layer: LayerId,
}

/// What the party's button in the player bar goes by, in place of someone's id (which
/// has letters and figures alone).
pub const PILL: &str = "(party button)";

#[derive(Clone, Default)]
struct Drawn(HashMap<String, Vec<(Place, Anchor, u64)>>);

fn kept() -> egui::Id {
    egui::Id::unique("party-anchors")
}

/// `id`'s picture is at `rect`, drawn now. One scrolled mostly out of sight isn't there,
/// nor is one of no size (or whose size is no number).
pub fn record(ui: &Ui, id: &str, place: Place, rect: Rect) {
    let seen = rect.intersect(ui.clip_rect());
    let there = rect.width() > 0.0 && rect.height() > 0.0 && seen.width() >= rect.width() * 0.5 && seen.height() >= rect.height() * 0.5;
    if id.is_empty() || !there {
        return;
    }
    let (now, layer) = (ui.ctx().cumulative_frame_nr(), ui.layer_id());
    ui.ctx().data_mut(|d| {
        let all = &mut d.get_temp_mut_or_default::<Drawn>(kept()).0;
        all.retain(|_, at| {
            at.retain(|a| fresh(a.2, now));
            !at.is_empty()
        });
        let at = all.entry(id.to_owned()).or_default();
        at.retain(|a| a.0 != place);
        at.push((place, Anchor { rect, layer }, now));
    });
}

/// Drawn in this frame or, for what asks before this one's are drawn, the one before.
fn fresh(at: u64, now: u64) -> bool {
    now.saturating_sub(at) <= 1
}

/// Where `id` is on screen: in the panel, else in the corner; none when neither shows them.
pub fn anchor_for(ctx: &egui::Context, id: &str) -> Option<Anchor> {
    let now = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<Drawn>(kept()))?.0.get(id)?.iter().filter(|a| fresh(a.2, now)).min_by_key(|a| a.0).map(|a| a.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn frame(ctx: &egui::Context, draw: impl FnMut(&mut Ui)) {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))), ..Default::default() };
        ctx.run_ui(raw, draw).textures_delta.clear();
    }

    #[test]
    fn someone_is_where_the_panel_has_them_before_the_corner_and_nowhere_once_gone() {
        let ctx = egui::Context::default();
        let at = |x: f32, y: f32| Rect::from_center_size(pos2(x, y), vec2(36.0, 36.0));
        let (panel, corner) = (at(1240.0, 150.0), at(1000.0, 31.0));
        // Whichever is drawn first.
        for turned in [false, true] {
            frame(&ctx, |ui| {
                let mut both = [(Place::Corner, corner), (Place::Panel, panel)];
                if turned {
                    both.reverse();
                }
                for (place, rect) in both {
                    record(ui, "me", place, rect);
                }
                record(ui, "friend", Place::Panel, at(1240.0, 190.0));
                assert_eq!(anchor_for(ui.ctx(), "me").unwrap().rect, panel);
            });
        }
        assert_eq!(anchor_for(&ctx, "nobody"), None);
        // The panel put away: one's own corner is left, and a friend is nowhere.
        for _ in 0..3 {
            frame(&ctx, |ui| record(ui, "me", Place::Corner, corner));
        }
        assert_eq!((anchor_for(&ctx, "me").map(|a| a.rect), anchor_for(&ctx, "friend")), (Some(corner), None));
        for _ in 0..3 {
            frame(&ctx, |_| {});
        }
        assert_eq!(anchor_for(&ctx, "me"), None);
    }

    #[test]
    fn a_picture_scrolled_out_of_sight_is_not_there() {
        let ctx = egui::Context::default();
        frame(&ctx, |ui| {
            ui.set_clip_rect(Rect::from_min_max(pos2(0.0, 100.0), pos2(1280.0, 600.0)));
            for (id, y, there) in [("in", 300.0, true), ("half", 101.0, true), ("above", 95.0, false), ("below", 700.0, false)] {
                record(ui, id, Place::Panel, Rect::from_center_size(pos2(1200.0, y), vec2(32.0, 32.0)));
                assert_eq!(anchor_for(ui.ctx(), id).is_some(), there, "{id}");
            }
            let at = pos2(1200.0, 300.0);
            for (id, rect) in [("no size", Rect::from_min_size(at, vec2(0.0, 0.0))), ("no width", Rect::from_min_size(at, vec2(0.0, 32.0))), ("no height", Rect::from_min_size(at, vec2(32.0, 0.0))), ("inside out", Rect::from_min_max(at, pos2(1100.0, 200.0))), ("no number", Rect::NAN), ("half a number", Rect::from_min_size(at, vec2(f32::NAN, 32.0)))] {
                record(ui, id, Place::Panel, rect);
                assert_eq!(anchor_for(ui.ctx(), id), None, "{id}");
            }
        });
    }
}
