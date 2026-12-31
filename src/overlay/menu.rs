//! The overlay's menu, and what is said as click-through begins: each in a small window
//! beside it, drawn as the app's own menus are.

use super::look::{Kept, Layout, Size, Surface};
use super::{ASIDE, Ask, Aside, ask, change, click_through, ghost::By, now, show};
use crate::Locked;
use crate::barviz::BarVizKind;
use crate::settings::overlay_rows::{at, opacity, opacity_note, pick, viz};
use crate::settings::{per_row, segmented, switch};
use crate::theme;
use crate::views::{control_chip_w, control_chip_wide};
use eframe::egui::{self, Color32, Context, Id, Pos2, Rect, RichText, Stroke, Ui, Vec2, pos2, vec2};

/// How far from the overlay it stands, and how wide each is.
const GAP: f32 = 8.0;
pub(super) const MENU: f32 = 572.0;
const SAID: f32 = 340.0;

fn height(menu: bool) -> Id {
    Id::NULL.with(("overlay-aside", menu))
}

/// How large it is: as its contents last came out.
pub fn size(ctx: &Context, menu: bool) -> Vec2 {
    let high = ctx.data(|d| d.get_temp::<f32>(height(menu))).unwrap_or(if menu { 470.0 } else { 64.0 });
    vec2(if menu { MENU } else { SAID }, high)
}

/// Where one `size` big goes beside the overlay at `at`: under it, or over it with no room
/// there, or else beside it; and never past the monitor's `room`.
pub fn beside(at: Rect, size: Vec2, room: Option<Rect>) -> Pos2 {
    let x = at.center().x - size.x / 2.0;
    let Some(room) = room else { return pos2(x, at.bottom() + GAP) };
    let within = |v: f32, size: f32, from: f32, to: f32| v.min(to - size).max(from);
    let x_in = within(x, size.x, room.left(), room.right());
    // (Never over a bar of the system's that the overlay itself is on.)
    let under = (at.bottom() + GAP).max(room.top());
    if under + size.y <= room.bottom() {
        return pos2(x_in, under);
    }
    let over = (at.top() - GAP).min(room.bottom()) - size.y;
    if over >= room.top() {
        return pos2(x_in, over);
    }
    let right = at.right() + GAP;
    let x = if right + size.x <= room.right() { right } else { at.left() - GAP - size.x };
    pos2(within(x, size.x, room.left(), room.right()), within(at.top(), size.y, room.top(), room.bottom()))
}

pub(super) fn draw(ui: &mut Ui, what: &Aside) {
    let p = theme::pal();
    let menu = *what == Aside::Menu;
    #[cfg(windows)]
    super::system::window::BESIDE.keep(!menu, menu);
    let fill = theme::over(p.tile, super::look::solid(p.bg));
    let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.6))).corner_radius(crate::feel::radius()).inner_margin(egui::Margin::symmetric(14, 11));
    let within = |ui: &mut Ui| {
        ui.set_width(ui.available_width());
        match what {
            Aside::Menu => rows(ui),
            Aside::Said(words, _) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("\u{f05a}").size(16.0).color(p.accent));
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(words).size(12.5).color(p.text)).wrap());
                });
            }
        }
    };
    let drawn = frame.show(ui, |ui| theme::in_font(ui, crate::fonts::OVERLAY, within));
    let ctx = ui.ctx();
    let high = drawn.response.rect.height().ceil();
    if (size(ctx, menu).y - high).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(height(menu), high));
        ctx.request_repaint_of(super::window());
    }
    #[cfg(feature = "dev")]
    super::sheet::frame(ctx, true);
    if !menu {
        return;
    }
    // Closed as a menu is: by Escape, or by turning to something else.
    let (escape, focused, close) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.viewport().focused, i.viewport().close_requested()));
    let had = Id::NULL.with("overlay-menu-had-focus");
    let was = ctx.data(|d| d.get_temp::<bool>(had)).unwrap_or(false);
    let left = was && focused == Some(false);
    ctx.data_mut(|d| d.insert_temp(had, focused == Some(true)));
    if escape || left || close {
        ctx.data_mut(|d| d.remove_temp::<bool>(had));
        shut();
    }
}

fn shut() {
    ASIDE.locked().take_if(|a| *a == Aside::Menu);
    super::wake();
}

fn head(ui: &mut Ui, words: &str) {
    ui.add_space(5.0);
    ui.label(RichText::new(words).size(11.0).color(theme::pal().dim));
}

/// A chip for each, in rows that are all as wide as the menu: one row where they fit.
fn chips(ui: &mut Ui, names: &[&str], on: usize, set: impl FnOnce(&mut Kept, usize)) {
    const GAP: f32 = 5.0;
    let room = ui.available_width();
    let widths: Vec<f32> = names.iter().map(|n| control_chip_w(ui, n)).collect();
    let per = per_row(&widths, GAP, room);
    ui.spacing_mut().item_spacing.x = GAP;
    let mut picked = None;
    for (row, wide) in widths.chunks(per).enumerate() {
        // (A hair less than there is: each chip's place is rounded, and may be so upward.)
        let spare = ((room - wide.iter().sum::<f32>() - GAP * (wide.len() - 1) as f32) / wide.len() as f32 - 0.05).max(0.0);
        ui.horizontal(|ui| {
            for (i, w) in wide.iter().enumerate().map(|(i, w)| (row * per + i, w)) {
                if control_chip_wide(ui, names[i], i == on, w + spare).clicked() && i != on {
                    picked = Some(i);
                }
            }
        });
    }
    pick(picked, set);
}

fn flag(ui: &mut Ui, words: &str, on: bool, flip: impl FnOnce()) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(words).size(12.5));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if switch(ui, on) {
                flip();
            }
        });
    });
}

/// Its rows: how it looks first, then how it behaves, then where it leads.
fn rows(ui: &mut Ui) {
    let kept = now(Kept::clone);
    let (d, p) = (kept.dress, theme::pal());
    ui.spacing_mut().item_spacing.y = 4.0;
    head(ui, "Layout");
    chips(ui, &Layout::ALL.map(Layout::name), at(&Layout::ALL, d.layout), |k, i| k.dress.layout = Layout::ALL[i]);
    head(ui, "Surface");
    chips(ui, &Surface::ALL.map(Surface::name), at(&Surface::ALL, d.surface), |k, i| k.dress.surface = Surface::ALL[i]);
    head(ui, "Visualizer");
    chips(ui, &BarVizKind::ALL.map(|k| k.1), viz(&kept), |k, i| k.viz = BarVizKind::ALL[i].2);
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(RichText::new("Scale").size(12.5));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| pick(segmented(ui, &Size::ALL.map(Size::name), at(&Size::ALL, d.size)), |k, i| k.dress.size = Size::ALL[i]));
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Opacity").size(12.5).color(if d.surface.has_opacity() { p.text } else { p.dim }));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| opacity(ui, d));
    });
    if let Some(why) = opacity_note(d) {
        ui.label(RichText::new(why).size(11.0).color(p.dim));
    }
    ui.add_space(2.0);
    flag(ui, "Hide controls until hover", kept.hides(), || change(Kept::flip_hides));
    flag(ui, "Snap to edges", kept.snap, || change(|k| k.snap = !k.snap));
    flag(ui, "Click-through", kept.click_through, || click_through(By::Menu));
    ui.add_space(4.0);
    let line = ui.available_rect_before_wrap();
    ui.painter().hline(line.x_range(), line.top(), Stroke::new(1.0, theme::pal().border));
    ui.add_space(6.0);
    let mut picked = None;
    ui.horizontal(|ui| {
        // (Things to do, not to choose from: words alone, lit as they are pointed at.)
        ui.spacing_mut().item_spacing.x = 20.0;
        ui.spacing_mut().button_padding = vec2(0.0, 4.0);
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        for (i, name) in ["Open noobify", "Settings", "Hide overlay"].into_iter().enumerate() {
            if ui.add(egui::Button::new(RichText::new(name).size(12.5).color(p.accent))).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(i);
            }
        }
    });
    match picked {
        Some(at @ 0..=1) => {
            shut();
            ask(if at == 0 { Ask::Open } else { Ask::Settings });
        }
        Some(_) => show(false),
        None => {}
    }
}
