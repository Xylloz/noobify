//! The settings page: every choice one line, in cards under six chapters on one page
//! that scrolls, a rail to jump between them, and a search over all of them.

use crate::views::{CONTROL_HEIGHT, control_radius, chip as small_chip, chip_response as small_chip_response, control_chip as chip_response, control_chip_w};
use crate::{App, config, dig, keys, theme, update, youtube};
use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, pos2, vec2};
use std::sync::atomic::Ordering;

mod feel_rows;
mod glass_rows;
pub(crate) mod overlay_rows;
pub(crate) mod studio_rows;
mod text_rows;
use glass_rows::song_accent_row;
use studio_rows::motion_rows;

/// The page is a column this wide in the middle of the tile.
const WIDTH: f32 = 680.0;

/// A chapter's name over its cards. The room it took, to jump to.
fn chapter(ui: &mut Ui, tab: Tab, first: bool) -> egui::Rect {
    ui.add_space(if first { 4.0 } else { 30.0 });
    let rect = ui.label(RichText::new(tab.name()).size(18.0).family(theme::bold()).color(theme::pal().text)).rect;
    ui.add_space(4.0);
    rect
}

thread_local! {
    /// The rows drawn so far in the card being drawn (see `card`); none outside one.
    static CARD: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// The room above and under a row in a card.
const ROW_PAD: f32 = 8.0;

/// A group of rows that belong together, on a card of its own: a hairline edge, and
/// a faint line between its rows, so each row's words and its control read as one.
/// The room the card took, edge and all.
fn card(ui: &mut Ui, rows: impl FnOnce(&mut Ui)) -> egui::Rect {
    let p = theme::pal();
    let was = CARD.with(|c| c.replace(Some(0)));
    let drawn = egui::Frame::new()
        .fill(p.hover.gamma_multiply(0.35))
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            rows(ui);
        })
        .response
        .rect;
    CARD.with(|c| c.set(was));
    ui.add_space(10.0);
    drawn
}

/// Where a row starts: in a card, under a faint line after the first, with room
/// above it. True in a card (`row_end` then gives the room under it).
fn row_start(ui: &mut Ui) -> bool {
    match CARD.with(|c| c.get()) {
        None => {
            ui.add_space(3.0);
            false
        }
        Some(n) => {
            if n > 0 {
                let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(line, 0.0, theme::pal().border.gamma_multiply(0.55));
            }
            CARD.with(|c| c.set(Some(n + 1)));
            ui.add_space(ROW_PAD);
            true
        }
    }
}

fn row_end(ui: &mut Ui, carded: bool) {
    if carded {
        ui.add_space(ROW_PAD);
    }
}

/// Words with their last two held together, so a line that wraps never leaves one
/// word alone on the next.
fn keep_last_words(words: &str) -> std::borrow::Cow<'_, str> {
    let kept = words.trim_end();
    match kept.rfind(' ') {
        Some(at) if kept[..at].trim_end().contains(' ') => std::borrow::Cow::Owned(format!("{}\u{a0}{}", kept[..at].trim_end(), &kept[at + 1..])),
        _ => std::borrow::Cow::Borrowed(words),
    }
}

/// How long ago the phone was last synced, said short.
fn synced_ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// A QR code drawn module by module on white, with the four-module quiet zone readers
/// need, each module a whole number of pixels so its edges stay sharp. Always dark on
/// light, whatever the theme: phone cameras read it so.
fn qr_code(ui: &mut Ui, qr: &crate::qr::Qr) {
    let quiet = 4.0;
    let ppp = ui.ctx().pixels_per_point();
    // (5 px a module on a plain screen; whole pixels on any other.)
    let module = (5.0 * ppp).round().max(3.0) / ppp;
    let side = (qr.size as f32 + quiet * 2.0) * module;
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let origin = pos2((rect.min.x * ppp).round() / ppp, (rect.min.y * ppp).round() / ppp);
    let painter = ui.painter();
    painter.rect_filled(egui::Rect::from_min_size(origin, vec2(side, side)), 8.0, egui::Color32::WHITE);
    for y in 0..qr.size {
        for x in 0..qr.size {
            if qr.dark(x, y) {
                let at = origin + vec2((x as f32 + quiet) * module, (y as f32 + quiet) * module);
                painter.rect_filled(egui::Rect::from_min_size(at, vec2(module, module)), 0.0, egui::Color32::BLACK);
            }
        }
    }
}

/// What the equalizer is set to, by name, as Settings and the player bar's Audio
/// popover both say it: Off, one of its shapes (`eq::PRESETS`, not Flat, which is
/// on with nothing changed), or Custom.
pub(crate) fn eq_named(on: bool, gains: &[f32; 10]) -> &'static str {
    if !on {
        return "Off";
    }
    crate::eq::PRESETS.iter().find(|(n, shape)| shape == gains && *n != "Flat").map_or("Custom", |(n, _)| n)
}

/// One setting: its name and a few words about it on the left, its control on the
/// right. Controls are laid out from the right edge, so the last one added is leftmost.
pub(crate) fn row(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, false, name, None, about, None, control);
}

/// The same for a control that needs more room: a row of choices.
pub(crate) fn row_wide(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, true, name, None, about, None, control);
}

/// The same for a row of chips, one for each of `names` (as `choice` draws them): how
/// wide they will be is reckoned before they are drawn, so the row is beside its words
/// or under them from the first frame it is drawn, with nothing remembered from the
/// frame before (the Theme row was drawn once on one line, 100 points past its card).
pub(crate) fn row_chips(ui: &mut Ui, name: &str, about: &str, names: &[&str], control: impl FnOnce(&mut Ui)) {
    let known = chips_wide(ui, names);
    line(ui, true, name, None, about, Some(known), control);
}

/// How wide `names`' chips come out side by side from a row's right edge, as `line`
/// measures a control there: each chip, and the room after it.
fn chips_wide(ui: &Ui, names: &[&str]) -> f32 {
    names.iter().map(|n| control_chip_w(ui, n) + ui.spacing().item_spacing.x).sum()
}

/// The room between chips that wrap under a row's words, across and down.
const CHIP_GAP: egui::Vec2 = vec2(6.0, 6.0);

/// What a control's width was measured under: the scale and the fonts. Another, and
/// the width is measured again, not trusted.
fn measured_under(ui: &Ui) -> u64 {
    use std::hash::{Hash, Hasher};
    let wide = |font: egui::FontId| ui.painter().layout_no_wrap("Mm 0".to_owned(), font, egui::Color32::PLACEHOLDER).size().x.to_bits();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (ui.pixels_per_point().to_bits(), wide(theme::mono(12.0)), wide(theme::font(13.5))).hash(&mut h);
    h.finish()
}

/// What a setting costs the computer, said beside its name. Only the ones that cost
/// something worth knowing carry one; the rest are light.
#[derive(Clone, Copy)]
enum Cost {
    /// Measured: a music video takes some 170 MB more and a steady share of the CPU.
    High,
    /// The big visualizer draws at the screen's full rate: a percent or two of the CPU.
    Medium,
    /// A choice that gives back only a little.
    Small,
    /// On, it costs next to nothing: measured within the noise.
    Low,
}

/// A row of choices whose setting costs the computer something, with a tag saying how much.
fn row_cost(ui: &mut Ui, name: &str, cost: Cost, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, true, name, Some(cost), about, None, control);
}

/// The tag beside a setting's name: a dot and a word or two in a soft pill, like the
/// tags that say where a song plays from.
fn cost_tag(ui: &mut Ui, cost: Cost) {
    let p = theme::pal();
    let (words, colour) = match cost {
        Cost::High => ("High use", theme::mark(theme::COST_HIGH)),
        Cost::Medium => ("Medium use", theme::mark(theme::COST_MEDIUM)),
        Cost::Small => ("Small saving", p.dim),
        Cost::Low => ("Low use", p.dim),
    };
    tag(ui, words, colour);
}

/// Under Custom's colours, a pill of what is hard to read as picked, if anything is. It
/// only says so: the colours and the tiles are theirs, and stay as they are.
fn faint_badge(ui: &mut Ui, faint: &[theme::Faint]) {
    if faint.is_empty() {
        return;
    }
    let words: Vec<String> = faint.iter().map(|f| format!("{} on {} {:.1}:1", f.words, f.on, f.ratio)).collect();
    ui.add_space(6.0);
    // (In words that read here whatever was picked for them, or it would be one of those it
    // speaks of.)
    tag_in(ui, &format!("Low contrast: {}", words.join(", ")), theme::mark(theme::COST_MEDIUM), theme::ink(theme::pal().dim))
        .on_hover_text("Some words may be hard to read. Your colors and tile opacity stay exactly as you picked them.");
}

/// A dot in `colour` and a word or two in a soft pill.
fn tag(ui: &mut Ui, words: &str, colour: egui::Color32) {
    tag_in(ui, words, colour, theme::pal().dim);
}

/// `tag`, its words in `ink`.
fn tag_in(ui: &mut Ui, words: &str, colour: egui::Color32, ink: egui::Color32) -> egui::Response {
    let p = theme::pal();
    let galley = ui.painter().layout_no_wrap(words.to_owned(), theme::font(11.0), ink);
    let (tag, resp) = ui.allocate_exact_size(vec2(9.0 + 6.0 + 5.0 + galley.size().x + 9.0, 18.0), Sense::hover());
    ui.painter().rect_filled(tag, 9.0, colour.gamma_multiply(if p.light() { 0.10 } else { 0.11 }));
    ui.painter().rect_stroke(tag, 9.0, egui::Stroke::new(1.0, colour.gamma_multiply(0.22)), egui::StrokeKind::Inside);
    ui.painter().circle_filled(pos2(tag.left() + 11.0, tag.center().y), 2.5, colour);
    let drawn = galley.mesh_bounds;
    let y = if drawn.is_finite() { tag.center().y - drawn.center().y } else { tag.center().y - galley.size().y / 2.0 };
    ui.painter().galley(pos2(tag.left() + 19.0, (y * ui.pixels_per_point()).round() / ui.pixels_per_point()), galley, ink);
    resp
}

/// A setting's name, with its cost tag when it has one.
fn name_line(ui: &mut Ui, name: &str, cost: Option<Cost>) {
    let p = theme::pal();
    match cost {
        None => {
            ui.label(RichText::new(name).size(13.5).color(p.text));
        }
        Some(cost) => {
            // (The tag goes under a long name where there is no room beside it.)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new(name).size(13.5).color(p.text));
                cost_tag(ui, cost);
            });
        }
    }
}

/// Keep a description to two lines, three at most in a narrow window: say what it does
/// and what it costs, not how it works. (`known`: how wide the control is, where that
/// is reckoned before it is drawn: see `row_chips`.)
fn line(ui: &mut Ui, wide: bool, name: &str, cost: Option<Cost>, about: &str, known: Option<f32>, control: impl FnOnce(&mut Ui)) {
    let p = theme::pal();
    let carded = row_start(ui);
    let about = keep_last_words(about);
    let about = about.as_ref();
    // A row of choices with too little room beside its words goes under them, so
    // neither is cut off: in a narrow window, or when its choices (as wide as they
    // are reckoned to be, or else as they were last drawn at this scale and in these
    // fonts) would leave the words less than `WORDS_AT_LEAST`.
    let measured = egui::Id::NULL.with(("setting control width", name));
    let under = measured_under(ui);
    let control_was = known.unwrap_or_else(|| ui.ctx().data(|d| d.get_temp::<(f32, u64)>(measured)).filter(|(_, was)| *was == under).map_or(0.0, |(width, _)| width));
    if wide && stacks(ui.available_width(), control_was) {
        // (The words a point apart, and only they: left on the card, the rows of
        // chips under them and every row after were a point apart too.)
        let apart = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 1.0);
        name_line(ui, name, cost);
        if !about.is_empty() {
            ui.label(RichText::new(about).size(11.5).color(p.dim));
        }
        ui.spacing_mut().item_spacing.y = apart;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = CHIP_GAP;
            control(ui);
        });
        ui.add_space(4.0);
        row_end(ui, carded);
        return;
    }
    let started = ui.available_width();
    // The control first, from the right edge; the words take all the room it leaves
    // (up to a comfortable line length), so they wrap no more than they must.
    let height = if about.is_empty() { 28.0 } else { 38.0 };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(height);
        control(ui);
        if wide && known.is_none() {
            // How wide its choices came out, for the next frame to place them by.
            let width = started - ui.available_width();
            ui.ctx().data_mut(|d| d.insert_temp(measured, (width, under)));
            if stacks(started, width) {
                ui.ctx().request_repaint();
            }
        }
        ui.add_space(16.0);
        let room = ui.available_width();
        ui.allocate_ui_with_layout(vec2(room, height), Layout::left_to_right(Align::Center), |ui| {
            ui.vertical(|ui| {
                ui.set_max_width(room.min(460.0));
                ui.spacing_mut().item_spacing.y = 1.0;
                name_line(ui, name, cost);
                if !about.is_empty() {
                    ui.label(RichText::new(about).size(11.5).color(p.dim));
                }
            });
        });
    });
    row_end(ui, carded);
}

/// The least room a row's name and words keep beside its choices; with less, the
/// choices go under them.
const WORDS_AT_LEAST: f32 = 260.0;

/// Whether a row of choices goes under its words: a narrow window, or choices
/// (`control` wide) that would leave the words less than `WORDS_AT_LEAST`.
fn stacks(available: f32, control: f32) -> bool {
    available < 600.0 || available - control - 16.0 < WORDS_AT_LEAST
}

/// A chip of Settings: `CONTROL_HEIGHT` tall with a hairline edge, as its text boxes
/// are (see `text_box`), so the two side by side are one line. True when clicked.
fn chip(ui: &mut Ui, label: &str, on: bool) -> bool {
    chip_response(ui, label, on).clicked()
}

/// A one-line text box as Settings draws them, `width` wide and `height` tall: the
/// chips' fill, corners and hairline edge (see `views::control_chip`), its words in
/// the middle of its height.
fn text_box(text: &mut String, width: f32, height: f32) -> egui::TextEdit<'_> {
    let p = theme::pal();
    let frame = egui::Frame::new().fill(p.hover).stroke(egui::Stroke::new(1.0, theme::control_edge())).corner_radius(control_radius()).inner_margin(egui::Margin::symmetric(8, 0));
    egui::TextEdit::singleline(text).desired_width(width).min_size(vec2(width, height)).align(egui::Align2::LEFT_CENTER).frame(frame)
}

/// The ring around a text box while it is typed in: its edge in the accent, and a
/// soft band of it outside, so the box being typed in is never in doubt. On whole
/// pixels, as the box is.
fn focus_ring(ui: &Ui, resp: &egui::Response) {
    if resp.has_focus() {
        crate::views::ring_for_keys(ui, resp.rect, control_radius(), false);
    }
}

/// A one-line text box for a saved setting, as tall as a chip (`CONTROL_HEIGHT`).
/// What is typed is held until Enter or until the box is left; then it is given back,
/// if it differs from what was saved.
pub(crate) fn field(ui: &mut Ui, id: &str, saved: &str, hint: &str, secret: bool) -> Option<String> {
    field_of(ui, id, saved, hint, secret, CONTROL_HEIGHT).0
}

/// `field`, `height` tall (among chips of another height, on another page), with the
/// box as it was drawn. As wide as the room left, between 90 and 220.
pub(crate) fn field_of(ui: &mut Ui, id: &str, saved: &str, hint: &str, secret: bool, height: f32) -> (Option<String>, egui::Response) {
    let width = (ui.available_width() - 8.0).clamp(90.0, 220.0);
    field_wide(ui, id, saved, hint, secret, vec2(width, height))
}

/// `field`, of a size given.
fn field_wide(ui: &mut Ui, id: &str, saved: &str, hint: &str, secret: bool, size: egui::Vec2) -> (Option<String>, egui::Response) {
    let id = egui::Id::NULL.with(("setting", id));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| saved.to_owned());
    let resp = ui.add(text_box(&mut text, size.x, size.y).hint_text(hint).password(secret));
    focus_ring(ui, &resp);
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return ((text.trim() != saved).then(|| text.trim().to_owned()), resp);
    }
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    (None, resp)
}

/// An on/off switch: its track a step lighter pointed at and another pressed (as a
/// chip's fill is, `theme::control_look`), ringed with the keys on it. It tells a
/// screen reader whether it is on. True when it was clicked.
pub(crate) fn switch(ui: &mut Ui, on: bool) -> bool {
    let p = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), on, ""));
    let t = ui.ctx().animate_bool_with_time(resp.id, on, theme::secs(0.12));
    let (hover, down) = (resp.hovered(), resp.is_pointer_button_down_on());
    let (off, lit) = (theme::control_look(false, hover, down), theme::control_look(true, hover, down));
    // Off, its edge stands 3:1 off what it lies on, as a chip's does.
    ui.painter().rect(rect, 10.0, off.fill.lerp_to_gamma(lit.fill, t), egui::Stroke::new(1.0, off.edge.lerp_to_gamma(lit.edge, t)), egui::StrokeKind::Inside);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0, p.dim.lerp_to_gamma(p.on_accent(), t));
    if resp.has_focus() {
        crate::views::ring_for_keys(ui, rect, 10.0, on);
    }
    resp.clicked()
}

/// One of several: a chip per choice, in reading order. The one clicked, if any.
pub(crate) fn choice(ui: &mut Ui, names: &[&str], now: usize) -> Option<usize> {
    let mut picked = None;
    // Laid out from the right edge, the last added is leftmost: then they go in backwards.
    let order: Vec<usize> = if ui.layout().prefer_right_to_left() { (0..names.len()).rev().collect() } else { (0..names.len()).collect() };
    for (i, name) in order.into_iter().map(|i| (i, names[i])) {
        if chip(ui, name, i == now) && i != now {
            picked = Some(i);
        }
    }
    picked
}

/// One of a few as a segmented control: the choices side by side on one dark pill
/// track, the one picked lit in the accent. The one clicked, if another. Each choice
/// is a control of its own, as a radio button is: Tab reaches it (ringed), Space or
/// Enter picks it, and ← and → move to the one beside it and pick that. (One click sense covered
/// the track, the choice read from where the pointer was: the keys could not pick one,
/// and nothing showed they were on it.)
pub(crate) fn segmented(ui: &mut Ui, names: &[&str], now: usize) -> Option<usize> {
    let p = theme::pal();
    let font = theme::font(12.5);
    let (height, pad) = (28.0, 3.0);
    let widths: Vec<f32> = names.iter().map(|n| ui.painter().layout_no_wrap((*n).to_owned(), font.clone(), p.text).size().x + 22.0).collect();
    // (In a window too narrow for them side by side they go on another line of the same
    // track, each line as wide as the widest.)
    let lines = lines_of(&widths, ui.available_width() - 2.0 * pad);
    let across = |line: &std::ops::Range<usize>| widths[line.clone()].iter().sum::<f32>();
    let wide = lines.iter().map(across).fold(0.0, f32::max);
    let (track, whole) = ui.allocate_exact_size(vec2(wide + 2.0 * pad, height + (height - 2.0 * pad) * (lines.len() - 1) as f32), Sense::hover());
    let mut cells: Vec<egui::Rect> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let spare = if lines.len() > 1 { (wide - across(line)) / line.len() as f32 } else { 0.0 };
        let mut x = track.left() + pad;
        for w in &widths[line.clone()] {
            cells.push(egui::Rect::from_min_size(pos2(x, track.top() + pad + (height - 2.0 * pad) * at as f32), vec2(w + spare, height - 2.0 * pad)));
            x += w + spare;
        }
    }
    let resps: Vec<egui::Response> = cells
        .iter()
        .zip(names)
        .enumerate()
        .map(|(i, (cell, name))| {
            let resp = ui.interact(*cell, whole.id.with(("choice", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), i == now, *name));
            resp
        })
        .collect();
    let painter = ui.painter();
    painter.rect(track, height / 2.0, p.hover, egui::Stroke::new(1.0, theme::control_edge()), egui::StrokeKind::Inside);
    if let Some(lit) = cells.get(now) {
        // (Slid from where it was, measured from the track, so scrolling never moves it.)
        let left = ui.ctx().animate_value_with_time(whole.id.with("left"), lit.left() - track.left(), theme::secs(0.12));
        let right = ui.ctx().animate_value_with_time(whole.id.with("right"), lit.right() - track.left(), theme::secs(0.12));
        let shown = egui::Rect::from_x_y_ranges(track.left() + left..=track.left() + right, lit.y_range());
        painter.rect_filled(shown, shown.height() / 2.0, p.accent);
    }
    let mut picked = None;
    // (Which has the keys, read once: one moved to by an arrow has them at once, and
    // would take the same press on to the next.)
    let keyed = resps.iter().position(|r| r.has_focus());
    for (i, ((cell, name), resp)) in cells.iter().zip(names).zip(&resps).enumerate() {
        if resp.hovered() && i != now {
            painter.rect_filled(*cell, cell.height() / 2.0, p.text.gamma_multiply(0.06));
        }
        let galley = painter.layout_no_wrap((*name).to_owned(), font.clone(), if i == now { p.on_accent() } else { p.text });
        let at = cell.center() - galley.size() / 2.0;
        let px = ui.pixels_per_point();
        painter.galley(pos2((at.x * px).round() / px, (at.y * px).round() / px), galley, p.text);
        if keyed == Some(i) {
            crate::views::ring_for_keys(ui, *cell, cell.height() / 2.0, i == now);
            // ← and → are its own while it has the keys: egui moves the keys on from
            // it by them to whatever is beside it on screen, and here they move to the
            // next choice instead. (No shortcut of one key is read while a control has
            // the keys: see `keys::pressed`.)
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let by = ui.input(|i| {
                let plain = !i.modifiers.any();
                (plain && i.key_pressed(egui::Key::ArrowRight)) as isize - (plain && i.key_pressed(egui::Key::ArrowLeft)) as isize
            });
            let to = i as isize + by;
            if by != 0 && (0..names.len() as isize).contains(&to) {
                resps[to as usize].request_focus();
                picked = Some(to as usize);
            }
        }
        if resp.clicked() {
            picked = Some(i);
        }
    }
    picked.filter(|i| *i != now)
}

/// Which of `widths` go on each line `room` wide: as many as fit, and one at least.
fn lines_of(widths: &[f32], room: f32) -> Vec<std::ops::Range<usize>> {
    let (mut lines, mut from, mut used) = (Vec::new(), 0, 0.0);
    for (i, w) in widths.iter().enumerate() {
        if i > from && used + w > room + 0.5 {
            lines.push(from..i);
            (from, used) = (i, 0.0);
        }
        used += w;
    }
    lines.push(from..widths.len());
    lines
}

/// A fold's line: a triangle (pointing down while open), its name and what is in it.
/// True when clicked.
fn fold(ui: &mut Ui, name: &str, holds: &str, open: bool) -> bool {
    let p = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, p.hover.gamma_multiply(0.5));
    }
    let turn = ui.ctx().animate_bool_with_time(resp.id, open, theme::secs(0.12)) * std::f32::consts::FRAC_PI_2;
    let mid = pos2(rect.left() + 14.0, rect.center().y);
    let (sin, cos) = turn.sin_cos();
    let points = [(-3.0f32, -5.0f32), (4.0, 0.0), (-3.0, 5.0)].map(|(x, y)| pos2(mid.x + x * cos - y * sin, mid.y + x * sin + y * cos)).to_vec();
    ui.painter().add(egui::Shape::convex_polygon(points, p.dim, egui::Stroke::NONE));
    let title = ui.painter().layout_no_wrap(name.to_owned(), egui::FontId::new(13.5, theme::bold()), p.text);
    let after = rect.left() + 28.0 + title.size().x + 10.0;
    ui.painter().galley(pos2(rect.left() + 28.0, rect.center().y - title.size().y / 2.0), title, p.text);
    let words = ui.painter().layout_no_wrap(holds.to_owned(), theme::font(11.5), p.dim);
    if after + words.size().x <= rect.right() - 8.0 {
        ui.painter().galley(pos2(after, rect.center().y - words.size().y / 2.0), words, p.dim);
    }
    if resp.has_focus() {
        crate::views::ring_for_keys(ui, rect, 8.0, false);
    }
    resp.clicked()
}

/// Every vibe as a swatch of its four colours, deep end to flare, the kept one ringed;
/// its name and feel on hover. The one clicked, if another.
fn vibe_swatches(ui: &mut Ui) -> Option<&'static str> {
    let p = theme::pal();
    let kept = crate::vibe::kept().map(|v| v.name);
    let mut picked = None;
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for v in &crate::vibe::VIBES {
            let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 22.0), Sense::click());
            let on = kept == Some(v.name);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, v.name));
            let painter = ui.painter_at(rect.expand(3.0));
            // The four colours side by side, in a pill: the ends rounded.
            for (i, c) in v.colors.iter().enumerate() {
                let x0 = rect.left() + rect.width() * i as f32 / 4.0;
                let x1 = rect.left() + rect.width() * (i + 1) as f32 / 4.0;
                let r = 11u8;
                let corners = match i {
                    0 => egui::CornerRadius { nw: r, sw: r, ne: 0, se: 0 },
                    3 => egui::CornerRadius { nw: 0, sw: 0, ne: r, se: r },
                    _ => egui::CornerRadius::ZERO,
                };
                painter.rect_filled(egui::Rect::from_x_y_ranges(x0..=x1, rect.y_range()), corners, *c);
            }
            let ring = if on { egui::Stroke::new(2.0, p.text) } else if resp.hovered() { egui::Stroke::new(1.5, p.dim) } else { egui::Stroke::NONE };
            painter.rect_stroke(rect.expand(2.5), 13.5, ring, egui::StrokeKind::Inside);
            let mut name = v.name.to_owned();
            if let Some(first) = name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            if resp.has_focus() {
                // (Clear of the ring that says which is picked, and of the next swatch.)
                crate::views::ring_for_keys(ui, rect.expand(3.5), 14.5, false);
            }
            if resp.on_hover_text(format!("{name}: {}", v.feel)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                picked = Some(v.name);
            }
        }
    });
    ui.add_space(4.0);
    picked
}

/// How wide one colour of Custom's tray is: its swatch, its hex and its name.
const TRAY_CELL: f32 = 204.0;

/// The accents by name as pills of their two colours, the one picked ringed, then
/// one of the listener's own (a swatch that opens a picker, and its hex to type)
/// and the way back to the theme's. What is picked is set in `o`.
fn accent_swatches(ui: &mut Ui, o: &mut theme::ThemeOverrides) {
    use theme::Slot;
    let p = theme::pal();
    let picked = (o.get(Slot::Accent), o.get(Slot::Secondary));
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (name, accent, second) in theme::ACCENTS {
            let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 22.0), Sense::click());
            let on = picked == (Some(accent), Some(second));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            let painter = ui.painter_at(rect.expand(3.0));
            let (r, mid) = (11u8, rect.left() + rect.width() * 0.62);
            let rgb = |c: theme::Rgb| egui::Color32::from_rgb(c[0], c[1], c[2]);
            painter.rect_filled(egui::Rect::from_x_y_ranges(rect.left()..=mid, rect.y_range()), egui::CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, rgb(accent));
            painter.rect_filled(egui::Rect::from_x_y_ranges(mid..=rect.right(), rect.y_range()), egui::CornerRadius { nw: 0, sw: 0, ne: r, se: r }, rgb(second));
            let ring = if on { egui::Stroke::new(2.0, p.text) } else if resp.hovered() { egui::Stroke::new(1.5, p.dim) } else { egui::Stroke::NONE };
            painter.rect_stroke(rect.expand(2.5), 13.5, ring, egui::StrokeKind::Inside);
            if resp.has_focus() {
                // (Clear of the ring that says which is picked, and of the next swatch.)
                crate::views::ring_for_keys(ui, rect.expand(3.5), 14.5, false);
            }
            if resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                o.set(Slot::Accent, Some(accent));
                o.set(Slot::Secondary, Some(second));
            }
        }
        // One of their own: the second accent is made to go with it.
        let mut own = picked.0.unwrap_or(Slot::Accent.of(&theme::own()));
        let mut set = |c: theme::Rgb| {
            o.set(Slot::Accent, Some(c));
            o.set(Slot::Secondary, Some(theme::second_of(c)));
        };
        if egui::color_picker::color_edit_button_srgb(ui, &mut own).on_hover_text("An accent of your own").changed() {
            set(own);
        }
        if let Some(typed) = hex_field(ui, "accent", own) {
            set(typed);
        }
        // (A small chip: this row is as tall as its swatches.)
        if picked != (None, None) && small_chip_response(ui, "Reset", false).on_hover_text("Back to the theme's own accent.").clicked() {
            o.set(Slot::Accent, None);
            o.set(Slot::Secondary, None);
        }
    });
    ui.add_space(4.0);
}

/// A colour's hex to type (`#rrggbb`): held while it is typed, and given back once
/// the box is left or Enter pressed, if it is a colour and another than `now`.
/// Anything else typed is dropped, and the box shows `now` again.
fn hex_field(ui: &mut Ui, id: &str, now: theme::Rgb) -> Option<theme::Rgb> {
    let id = egui::Id::NULL.with(("theme colour hex", id));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| theme::hex(now));
    let resp = ui.add(egui::TextEdit::singleline(&mut text).char_limit(7).desired_width(66.0).font(theme::mono(11.5)).background_color(theme::pal().hover));
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return theme::parse_hex(text.trim()).filter(|c| *c != now);
    }
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    None
}

/// Chips in reading order whichever way the row is laid out, each lit or not. The one clicked.
fn chips(ui: &mut Ui, all: &[(&str, bool)]) -> Option<usize> {
    let rtl = ui.layout().prefer_right_to_left();
    let mut hit = None;
    for i in 0..all.len() {
        let at = if rtl { all.len() - 1 - i } else { i };
        if chip(ui, all[at].0, all[at].1) {
            hit = Some(at);
        }
    }
    hit
}

/// `choice`, each chip with words of its own on hover.
fn choice_tips(ui: &mut Ui, names: &[&str], now: usize, tip: impl Fn(usize) -> String) -> Option<usize> {
    let mut picked = None;
    let mut one = |ui: &mut Ui, at: usize| {
        if chip_response(ui, names[at], at == now).on_hover_text(tip(at)).clicked() && at != now {
            picked = Some(at);
        }
    };
    if ui.layout().prefer_right_to_left() {
        (0..names.len()).rev().for_each(|at| one(ui, at));
        return picked;
    }
    // Under the row's words: in rows as full as each other (the ten themes five and
    // five, not nine and the last alone), each row's chips reckoned before they
    // are drawn, so which row a chip is on depends on the room alone: not on the
    // theme, nor on its letters' hinting (a point or two decided it before, and Nord
    // went from row to row as themes changed).
    let widths: Vec<f32> = names.iter().map(|n| control_chip_w(ui, n)).collect();
    let per = per_row(&widths, ui.spacing().item_spacing.x, ui.available_width());
    let places: Vec<usize> = (0..names.len()).collect();
    ui.vertical(|ui| {
        for row in places.chunks(per) {
            ui.horizontal(|ui| row.iter().for_each(|at| one(ui, *at)));
        }
    });
    picked
}

/// How many chips go on a row for chips `widths` wide, `gap` apart, to fit `room` in
/// the fewest rows, each as full as the others (the last may be short).
pub(crate) fn per_row(widths: &[f32], gap: f32, room: f32) -> usize {
    let fits = |per: &usize| widths.chunks(*per).all(|row| row.iter().sum::<f32>() + gap * (row.len() - 1) as f32 <= room);
    (1..=widths.len()).map(|rows| widths.len().div_ceil(rows)).find(fits).unwrap_or(1)
}

/// Reduce motion: no fades, slides or eased scrolling. As the system has it (Windows'
/// "Animation effects") until it is set here.
fn motion_row(ui: &mut Ui) {
    let e = entry(Row::Motion);
    let still = theme::still();
    let mut flip = false;
    row(ui, e.title, e.about, |ui| flip = switch(ui, still));
    if flip {
        theme::set_still(ui.ctx(), !still);
        config::update(|c| c.reduce_motion = Some(!still));
    }
}

/// A smaller heading inside a chapter, over a card: a group of rows that belong together.
fn sub(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).size(11.5).family(theme::bold()).color(theme::pal().dim));
    ui.add_space(3.0);
}

/// The room left and right of a chapter's name on the rail.
const RAIL_PAD: f32 = 12.0;

/// The rail's width for its widest name (`widest`, as drawn lit, in bold): every name
/// whole, at any interface size, as it is measured where it is drawn.
fn rail_width(widest: f32) -> f32 {
    (widest + 2.0 * RAIL_PAD).ceil()
}

/// The gutter between the rail and the page, with a hairline down its middle.
const GUTTER: f32 = 32.0;

/// How wide the rail is: as its widest name, measured as it is drawn (lit, in bold).
fn rail_wide(ui: &Ui) -> f32 {
    let widest = Tab::ALL.iter().map(|t| ui.painter().layout_no_wrap(t.name().to_owned(), egui::FontId::new(13.0, theme::bold()), theme::pal().text).size().x).fold(0.0, f32::max);
    rail_width(widest)
}

/// Where the page's parts go across the tile: whether it has its rail, the room the
/// rail takes with its gutter, how wide the page's column is, and where the two start.
#[derive(Clone, Copy)]
struct Columns {
    railed: bool,
    rail: f32,
    column: f32,
    left: f32,
}

/// The page's parts across `rest`, the rail `rail_w` wide: in the middle of it, the
/// column `WIDTH` wide at most, and never so wide that the page's scrollbar, when it
/// has one, takes room from it (it left 10 points at its right for a bar 12 wide: the
/// last chips of a row were cut as the bar came and went with the page's height).
fn columns(rest: egui::Rect, rail_w: f32) -> Columns {
    let railed = railed(rest.width());
    let rail = if railed { rail_w + GUTTER } else { 0.0 };
    let column = WIDTH.min(rest.width() - rail - 2.0 * theme::SCROLL_GUTTER).max(120.0);
    let left = rest.left() + ((rest.width() - rail - column) / 2.0).max(0.0);
    Columns { railed, rail, column, left }
}

/// The page under its name, from `y` down `rest`, scrolling in `area`: what `add`
/// draws in its column (given where the page starts).
fn page_scroll<R>(ui: &mut Ui, rest: egui::Rect, at: &Columns, y: f32, area: egui::ScrollArea, lead: crate::views::Lead, add: impl FnOnce(&mut Ui, f32) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    let body = egui::Rect::from_min_max(pos2(at.left + at.rail, y), rest.max);
    let mut page = ui.new_child(egui::UiBuilder::new().id_salt("settings page").max_rect(body));
    let painted = crate::mask::from(ui);
    let shown = area.show(&mut page, |ui| {
        lead.apply(ui);
        let top = ui.cursor().top();
        ui.vertical(|ui| {
            ui.set_width(at.column);
            let r = add(ui, top);
            ui.add_space(PAGE_END);
            r
        })
        .inner
    });
    // What goes on under the chapters' chips fades out there, never a word cut in half.
    crate::views::side::list_fades(ui, painted, &shown);
    shown
}

/// The room under the last row of the page.
const PAGE_END: f32 = 24.0;

/// The room over a chapter's name once gone to: clear of the fade at the head of the page,
/// and less than there is between it and the chapter before.
const NAME_HEAD: f32 = 18.0;

/// The room to leave after the last chapter, `tall` from over its name to its last row, on a
/// page `view` high: enough that it too can be gone to, with nothing of the one before
/// left over it.
fn last_room(view: f32, tall: f32) -> f32 {
    (view - tall - PAGE_END).max(0.0)
}

/// One chapter on the left rail: a link to it, lit while it is the one being read.
/// True when it was clicked.
fn rail_item(ui: &mut Ui, name: &str, on: bool) -> bool {
    let p = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if on || resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, if on { p.hover } else { p.hover.gamma_multiply(0.5) });
    }
    let font = egui::FontId::new(13.0, if on { theme::bold() } else { egui::FontFamily::Proportional });
    ui.painter().text(pos2(rect.left() + RAIL_PAD, rect.center().y), egui::Align2::LEFT_CENTER, name, font, if on { p.accent } else { p.text });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
    if resp.has_focus() {
        crate::views::ring_for_keys(ui, rect, 6.0, false);
    }
    resp.clicked()
}

/// Opens a folder in the file manager.
fn reveal(folder: &std::path::Path) {
    let _ = std::fs::create_dir_all(folder);
    let _ = crate::procs::open(folder);
}

/// Which list is unfolded under its line.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Unfolded {
    #[default]
    None,
    Equaliser,
    Skips,
    Passed,
    Hidden,
}

/// The page's eight chapters, in their order.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Tab {
    #[default]
    Playback,
    Appearance,
    Overlay,
    Library,
    Account,
    Connections,
    Shortcuts,
    Updates,
}

impl Tab {
    const ALL: [Tab; 8] = [Tab::Playback, Tab::Appearance, Tab::Overlay, Tab::Library, Tab::Account, Tab::Connections, Tab::Shortcuts, Tab::Updates];

    fn name(self) -> &'static str {
        match self {
            Tab::Playback => "Playback",
            Tab::Appearance => "Appearance",
            Tab::Overlay => "Overlay",
            Tab::Library => "Library",
            // Who the listener is, here and to friends in a party; then what is connected
            // to noobify: their phone, and the services they use.
            Tab::Account => "Account",
            Tab::Connections => "Connections",
            Tab::Shortcuts => "Shortcuts",
            Tab::Updates => "Updates",
        }
    }
}

/// Every row of the page, in the order of `ROWS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Row {
    Normalize,
    Crossfade,
    CrossfadeStyle,
    FlowShuffle,
    Autoplay,
    Equalizer,
    Lyrics,
    LyricNotes,
    Videos,
    VideoAudio,
    Skips,
    Fetching,
    Offline,
    Theme,
    Backdrop,
    OwnWallpaper,
    Wallpaper,
    Glass,
    ThemeColors,
    ColorMotion,
    PartyMode,
    SongAccent,
    Corners,
    Density,
    Borders,
    Sections,
    Font,
    Size,
    ThemeText,
    VizStyle,
    VizAcross,
    VizBar,
    VizColors,
    LowPower,
    Motion,
    Overlay,
    OverlayLayout,
    OverlaySurface,
    OverlayViz,
    OverlaySize,
    OverlayOpacity,
    OverlayGhost,
    OverlayHover,
    OverlaySnap,
    OverlayLyric,
    OverlayThemes,
    ToTray,
    Folders,
    Import,
    Hidden,
    NotInterested,
    Downloads,
    SongCache,
    CacheFull,
    ClearCache,
    Name,
    Picture,
    ShareStats,
    Showcase,
    Reactions,
    StatsFields,
    Phone,
    PhoneCopy,
    Spotify,
    SpotifyDevices,
    Discord,
    DiscordWidget,
    SoundCloud,
    LastFm,
    MediaKeys,
    Global,
    AllShortcuts,
    Version,
    UpdateAuto,
    Feedback,
    AudioDelay,
    VizUnfocused,
    PinTrackInfo,
    Experimental,
    Older,
    OwnSpotify,
    Discogs,
    AppData,
}

/// What the search knows of a row: its tab, whether it is under Advanced, its name,
/// its words (those it has when nothing about it is told live), and other words people
/// look for it by, which are never shown.
struct Entry {
    row: Row,
    tab: Tab,
    advanced: bool,
    title: &'static str,
    about: &'static str,
    also: &'static str,
}

const fn e(row: Row, tab: Tab, title: &'static str, about: &'static str, also: &'static str) -> Entry {
    Entry { row, tab, advanced: false, title, about, also }
}

const fn adv(row: Row, title: &'static str, about: &'static str, also: &'static str) -> Entry {
    Entry { row, tab: Tab::Updates, advanced: true, title, about, also }
}

/// The rows, in `Row`'s order (a test holds them to it). Spelled the American way where
/// they show; the British spellings are among the hidden words, so both are found.
static ROWS: [Entry; 83] = [
    e(Row::Normalize, Tab::Playback, "Volume normalization", "Keeps every song at the same loudness.", "even out volume normalisation normalize normalise levelling leveling quiet loud"),
    e(Row::Crossfade, Tab::Playback, "Crossfade", "Blends each song into the next, Repeat One too. Albums in order stay gapless.", "crossfade cross fade blend transition overlap repeat mix smooth"),
    e(Row::CrossfadeStyle, Tab::Playback, "Crossfade style", "How songs blend under Crossfade. A playlist with Mix on keeps its own.", "crossfade cross fade transition mode mix dj style blend bass swap overlap rise auto automix auto mix beat bpm tempo"),
    e(Row::FlowShuffle, Tab::Playback, "Flow shuffle", "Orders a shuffle by tempo and key. Needs Auto (DJ) and songs kept offline.", "flow shuffle bpm key camelot tempo energy auto dj mix harmonic smooth order"),
    e(Row::Autoplay, Tab::Playback, "Autoplay", "When your queue ends, keeps going with songs like the last one.", "radio similar same artist mix new artists endless"),
    e(Row::Equalizer, Tab::Playback, "Equalizer", "Shapes the sound: more bass, clearer voices and more.", "equaliser eq treble presets custom bands"),
    e(Row::Lyrics, Tab::Playback, "Lyrics", "The words beside the cover, lit line by line or word by word.", "highlight karaoke synced sing"),
    e(Row::LyricNotes, Tab::Playback, "Lyric notes", "Genius notes on lines, marked by a dotted underline. Point at one to read it.", "genius annotations meaning explained notes referents"),
    e(Row::Videos, Tab::Playback, "Music videos", "Plays the official video instead of the cover.", "mv clip performance memory cpu"),
    e(Row::VideoAudio, Tab::Playback, "Music video audio", "Sound under a music video, unless a song has its own Sync choice.", "mv sound studio clean explicit sync"),
    e(Row::Skips, Tab::Playback, "Learn from skips", "Songs and artists skipped early step back and recover later. Never hides liked songs.", "recommendations suggestions skip memory reset forgive cooled down taste"),
    e(Row::Fetching, Tab::Playback, "Getting songs ready", "What noobify gets ready before you play it.", "smart play-first strict play-only background trickle preload prefetch fetch ahead youtube limit data slow internet line buffer start faster"),
    e(Row::Offline, Tab::Playback, "Work offline", "Keeps noobify off the internet: only local and downloaded songs play.", "network airplane no wifi"),
    e(Row::Theme, Tab::Appearance, "Theme", "noobify's own, or one you saved with everything below it.", "dark light mode colors colours skin midnight ember abyss sakura clear dusk moss nord mood saved custom import export share pack noobifytheme"),
    e(Row::Backdrop, Tab::Appearance, "Backdrop", "What is behind the tiles, on any theme.", "background surface desktop wallpaper engine clear glass frosted custom media picture image gif video loop match"),
    e(Row::OwnWallpaper, Tab::Appearance, "Custom media", "Your picture, GIF or video. noobify keeps a silent copy.", "own wallpaper background image photo animated webp mp4 webm mov loop choose pick zoom pan crop frame fill follow window beat kick breath drift edge wash reactive energy speed trim"),
    e(Row::Wallpaper, Tab::Appearance, "Wallpaper", "Your Wallpaper Engine video behind noobify: still or moving, with or without the beat.", "background pulse music"),
    e(Row::Glass, Tab::Appearance, "Glass", "How clear, dark and polished the glass is.", "surface blur frost frosted crystal smoked velvet tint gloss bevel grain opacity transparency readability guard contrast preset desktop clear"),
    e(Row::ThemeColors, Tab::Appearance, "Theme colors", "The theme's own, your accent on any theme, or every color picked.", "colours accent custom palette hex tint glow opacity theme code share paste crimson amber gold emerald cyan indigo violet rose bone"),
    e(Row::ColorMotion, Tab::Appearance, "Color motion", "Your accents, the visualizer and the glow change hue together, always as readable.", "colours animate breathe breathing cycle spectrum rainbow beat step hue rgb speed subtle vivid"),
    e(Row::PartyMode, Tab::Appearance, "Party mode", "Colors race round the spectrum and surge on every kick.", "colours rainbow disco rave easter egg logo beat"),
    e(Row::SongAccent, Tab::Appearance, "Tint accent from current song", "Your accent follows the cover of the song playing, on any theme.", "dynamic adaptive colours colors album art highlight match"),
    e(Row::Corners, Tab::Appearance, "Corners", "How round panels and buttons are.", "radius rounded round square sharp soft pill"),
    e(Row::Density, Tab::Appearance, "Density", "How much room there is between the panels.", "gap spacing gaps margin compact cozy cosy airy"),
    e(Row::Borders, Tab::Appearance, "Section borders", "The line around each panel.", "border edge outline subtle crisp glow neon off none lines"),
    e(Row::Sections, Tab::Appearance, "Customize sections", "A border or a ground of its own for one panel.", "section override top bar library center queue party player bar border opacity glassy solid per-section"),
    e(Row::Font, Tab::Appearance, "Font", "Every one is sized to fit. Yours never leaves this computer.", "typeface text segoe system jetbrains cascadia bahnschrift inter nunito outfit rubik sora installed typography"),
    e(Row::Size, Tab::Appearance, "Interface size", concat!("Text, buttons and covers, larger together. ", keys::ctrl!("="), " and ", keys::ctrl!("-"), " too."), "zoom scale dpi bigger smaller ui"),
    e(Row::ThemeText, Tab::Appearance, "Edit theme JSON", "Everything above as text, shown as you type.", "json text code advanced tokens radius gap raw editor copy paste power"),
    e(Row::VizStyle, Tab::Appearance, "Visualizer", "The animation behind the cover on Now Playing.", "visualiser style look stage aurora liquid horizon classic preview"),
    e(Row::VizAcross, Tab::Appearance, "Visualizer across the app", "Carries Now Playing's visualizer behind every page while a song plays.", "visualiser background everywhere"),
    e(Row::VizBar, Tab::Appearance, "Player bar visualizer", "The music along the player bar. Match goes with the visualizer above.", "visualiser match wave bars liquid horizon pulse vu matrix"),
    e(Row::VizColors, Tab::Appearance, "Visualizer colors", "Each song's own colors, one set you pick, or the theme's.", "visualiser colours vibe palette"),
    e(Row::LowPower, Tab::Appearance, "Low-power mode", "Turns off videos and visualizers, and rests while you're elsewhere.", "performance battery ram memory cpu lightest slow older pc"),
    e(Row::Motion, Tab::Appearance, "Reduce motion", "No fades, slides or eased scrolling.", "animation animations motion reduced accessibility smooth scrolling fade slide still vestibular"),
    e(Row::Overlay, Tab::Overlay, "Overlay", "What's playing, in a small window over everything. Games run in Borderless Windowed mode.", "mini player floating always on top hud gaming game widget picture in picture"),
    e(Row::OverlayLayout, Tab::Overlay, "Overlay layout", "What it has on it. Scroll over it for the volume, right-click it for more.", "shape gaming hud tiny pill floating art lyrics ticker pure text micro pill compact strip album card lyrics vibe bar mini player karaoke"),
    e(Row::OverlaySurface, Tab::Overlay, "Overlay surface", "What it's drawn on. Theme Match follows every theme and color.", "background match app theme frosted glass album art blur transparent frameless wireframe outline"),
    e(Row::OverlayViz, Tab::Overlay, "Overlay visualizer", "Moves with the music, where a layout has one. Off saves the most power.", "visualiser match wave bars liquid horizon pulse vu matrix performance cpu"),
    e(Row::OverlaySize, Tab::Overlay, "Overlay scale", "", "size bigger smaller compact medium large zoom"),
    e(Row::OverlayOpacity, Tab::Overlay, "Overlay opacity", "How solid its glass is.", "transparency see through alpha"),
    e(Row::OverlayGhost, Tab::Overlay, "Click-through", "Clicks go through to a game in borderless windowed mode.", "ghost mode mouse ignore clicks pass through game"),
    e(Row::OverlayHover, Tab::Overlay, "Hide controls until hover", "Its buttons show only with the pointer on it. Compact Strip is set separately.", "buttons overlay reveal"),
    e(Row::OverlaySnap, Tab::Overlay, "Snap to edges", "Draws it to the screen's edges and corners as you drag it.", "magnetic corner overlay position"),
    e(Row::OverlayLyric, Tab::Overlay, "Lyric line in Gaming HUD", "The line being sung, under the artist.", "words synced overlay karaoke"),
    e(Row::OverlayThemes, Tab::Overlay, "Save with themes", "Themes you save or share carry the overlay's layout and surface, never its place.", "noobifytheme preset export overlay"),
    e(Row::ToTray, Tab::Overlay, "Minimize to tray", "The minimize button puts noobify away beside the clock. The overlay stays.", "system tray notification area hide background close"),
    e(Row::Folders, Tab::Library, "Local music folders", "Each folder becomes a playlist and stays in step. Drop folders on the window too.", "files mp3 flac directory pc disk drive add"),
    e(Row::Import, Tab::Library, "Import", "Apple Music (Library.xml / privacy ZIP), CSV, M3U or Spotify ZIP. Or drop it anywhere.", "export itunes m3u8 json playlists listening history data takeout drag"),
    e(Row::Hidden, Tab::Library, "Hidden playlists", "Hidden here only; nothing changes on Spotify.", "hide unhide show again"),
    e(Row::NotInterested, Tab::Library, "Not interested", "Artists, songs and crates you've passed on. They're never suggested.", "blocked dislike take back recommendations"),
    e(Row::Downloads, Tab::Library, "Exported song files (MP3/WAV)", "Where 'Download this song as a file' and playlist exports save.", "save mp3 wav export downloads folder location directory path"),
    e(Row::SongCache, Tab::Library, "Offline songs & storage", "Where downloaded, saved and liked songs are kept, to play instantly and offline.", "bank song cache disk drive storage space size gb limit move folder location offline"),
    e(Row::CacheFull, Tab::Library, "When storage is full", "Make room drops the songs unplayed longest. Keep only saved keeps saved and liked.", "bank policy evict storage disk"),
    e(Row::ClearCache, Tab::Library, "Free up space", "Songs from earlier plays, or saved covers, lyrics and pages. Saved and liked songs stay.", "cache delete free space disk storage bank reset"),
    e(Row::Name, Tab::Account, "Your name", "Shown in the corner, and to friends in a listening party.", "profile display nickname username account"),
    e(Row::Picture, Tab::Account, "Your picture", "Shown beside your name, here and in listening parties.", "avatar photo profile image pfp account"),
    e(Row::ShareStats, Tab::Account, "Share stats", "Friends in a party can right-click you to see your stats card.", "parties privacy listening"),
    e(Row::Showcase, Tab::Account, "Showcased playlist", "One of your playlists, on your stats card for friends to see.", "party featured"),
    e(Row::Reactions, Tab::Account, "Show reactions in parties", "Hearts and emoji from friends float up on your screen.", "party floating"),
    e(Row::StatsFields, Tab::Account, "Stats fields", "What friends in a party see on your stats card.", "what your stats show discord widget top artists songs"),
    e(Row::Phone, Tab::Connections, "Phone", "Your playlists and liked songs on your phone, end-to-end encrypted. Off until linked.", "mobile sync link pair qr code iphone android encrypted e2e devices"),
    e(Row::PhoneCopy, Tab::Connections, "Copy songs and listen on your phone", "Lets your phone copy your own music files, and play or control what's on here.", "wifi wi-fi wireless transfer offline files local network lan tailscale iphone bonjour sync copy songs to your phone live companion speakers remote stream cast firewall connection details address port"),
    e(Row::Spotify, Tab::Connections, "Spotify", "Adds your playlists, liked songs and Spotify's own mixes.", "account connections sign in login connect out"),
    e(Row::SpotifyDevices, Tab::Connections, "Include plays from other Spotify devices", "Adds recent listens from your phone or other Spotify apps to your stats.", "recently played history account connections"),
    e(Row::Discord, Tab::Connections, "Discord", "Shows what you're playing on your Discord profile. Never what you look at.", "rpc rich presence status activity browsing account connections"),
    e(Row::DiscordWidget, Tab::Connections, "Discord profile widget", "Show your listening stats on your Discord profile.", "connect account connections"),
    e(Row::SoundCloud, Tab::Connections, "SoundCloud", "Adds your SoundCloud likes and playlists. Type your profile name or paste its link.", "sc account connections private token oauth"),
    e(Row::LastFm, Tab::Connections, "Last.fm", "Sends the songs you play to your Last.fm profile.", "lastfm scrobble scrobbling api key keys shared secret account connections"),
    e(Row::MediaKeys, Tab::Shortcuts, "Hardware media keys", if cfg!(windows) { "Your keyboard's or headset's play and skip keys, and Windows' media panel." } else { "Your keyboard's or headset's play and skip keys, and the system media controls." }, "pause next previous"),
    e(Row::Global, Tab::Shortcuts, "Global shortcuts", "Play, skip and set the volume from any app or game.", "hotkey hotkeys keybind keybinds keybinding rebind keys work from anywhere customize customise"),
    e(Row::AllShortcuts, Tab::Shortcuts, "View all shortcuts", concat!("Every key noobify knows. ", keys::ctrl!("/"), " from anywhere."), "keyboard hotkey cheat sheet help list"),
    e(Row::Version, Tab::Updates, "noobify", "Check for updates, see what's new, or take the tour again.", "version update about changelog release notes whats new replay"),
    e(Row::UpdateAuto, Tab::Updates, "Update automatically", "Downloads new versions by itself and installs them when you close or restart noobify.", "auto automatic"),
    e(Row::Feedback, Tab::Updates, "Send feedback", "Report a bug, request a feature or share feedback. Straight to the developer, zero tracking.", "bug report issue problem feature request idea suggestion contact developer help support"),
    adv(Row::AudioDelay, "Audio delay", "Lyrics or video ahead of the sound (Bluetooth, a mixer)? Slide right.", "latency sync offset lag headphones"),
    adv(Row::VizUnfocused, "Pause visualizers when unfocused", "Rests them while another window is focused. Saves a percent or two.", "visualiser background performance cpu"),
    adv(Row::PinTrackInfo, "Pin track info", "Tempo, key and samples stay under the title rather than behind the Track info pill.", "bpm key samples sampled tempo pill now playing track info"),
    adv(Row::Experimental, "Experimental updates", "Early versions with new features; they can have bugs.", "beta preview prerelease channel stable"),
    adv(Row::Older, "Versions", "Choose the noobify to run. It stays until you choose another; your library is kept.", "older rollback downgrade previous install go back earlier pin latest"),
    adv(Row::OwnSpotify, "Own Spotify app", "Leave empty, or your own Spotify app's Client ID.", "developer api redirect uri"),
    adv(Row::Discogs, "Discogs token", "Free from discogs.com/settings/developers. Makes digging faster.", "api records dig"),
    adv(Row::AppData, "App data folder", "Your settings, history and kept songs.", "files appdata config noobify's open"),
];

fn entry(row: Row) -> &'static Entry {
    &ROWS[row as usize]
}

/// A search as the words every match must hold, in lower case.
fn words(query: &str) -> Vec<String> {
    query.to_lowercase().split_whitespace().map(str::to_owned).collect()
}

impl Entry {
    /// Whether every one of `words` is somewhere in its name, its words or its hidden words.
    fn matches(&self, words: &[String]) -> bool {
        let hay = format!("{} {} {}", self.title, self.about, self.also).to_lowercase();
        words.iter().all(|w| hay.contains(w.as_str()))
    }
}

/// The rows a search finds, on every tab and under Advanced, in the page's order.
#[cfg(test)]
fn matching(query: &str) -> Vec<Row> {
    let words = words(query);
    ROWS.iter().filter(|e| e.matches(&words)).map(|e| e.row).collect()
}

/// What decides whether the rows that aren't always there are there now.
#[derive(Clone, Copy, Default)]
struct Has {
    /// The desktop's wallpaper is behind the tiles.
    wallpaper: bool,
    /// The listener's own picture is, or is to be.
    media: bool,
    /// The panes are glass, over either of them or over the window's own.
    glass: bool,
    /// Some playlist is hidden.
    hidden: bool,
    /// Spotify is connected.
    spotify: bool,
    discord: bool,
    discord_widget: bool,
    update_auto: bool,
    experimental: bool,
    older: bool,
    /// Genius is used in this build (`genius::ENABLED`): its notes have a row.
    lyric_notes: bool,
    /// noobify has an icon in the system tray.
    tray: bool,
}

/// Whether a row has anything to show: plays from other Spotify devices only with
/// Spotify connected, the wallpaper's row only on a theme that shows it, and so on.
fn present(row: Row, has: &Has) -> bool {
    match row {
        Row::Wallpaper => has.wallpaper,
        Row::OwnWallpaper => has.media,
        Row::Glass => has.glass,
        Row::Hidden => has.hidden,
        Row::SpotifyDevices => has.spotify,
        Row::Discord => has.discord,
        Row::DiscordWidget => has.discord_widget,
        Row::UpdateAuto => has.update_auto,
        Row::Experimental => has.experimental,
        Row::Older => has.older,
        Row::LyricNotes => has.lyric_notes,
        Row::ToTray => has.tray,
        _ => true,
    }
}

/// Which rows are drawn this frame: all there are, or with words in the search box
/// only those they find, whichever tab they're on and whether Advanced is open or not.
#[derive(Clone, Copy)]
struct Filter {
    searching: bool,
    shown: [bool; ROWS.len()],
}

impl Filter {
    fn new(query: &str, has: &Has) -> Self {
        let words = words(query);
        let mut shown = [false; ROWS.len()];
        for (at, e) in ROWS.iter().enumerate() {
            shown[at] = present(e.row, has) && e.matches(&words);
        }
        Filter { searching: !words.is_empty(), shown }
    }

    fn shows(&self, row: Row) -> bool {
        self.shown[row as usize]
    }

    fn any(&self, rows: &[Row]) -> bool {
        rows.iter().any(|r| self.shows(*r))
    }

    /// Whether any row of a tab is drawn.
    fn in_tab(&self, tab: Tab) -> bool {
        ROWS.iter().any(|e| e.tab == tab && self.shows(e.row))
    }

    /// Whether Advanced's rows are drawn: when it was opened (`open`), and in a search
    /// whenever one of them is found, so being folded hides nothing from it.
    fn advanced(&self, open: bool) -> bool {
        if self.searching { ROWS.iter().any(|e| e.advanced && self.shows(e.row)) } else { open }
    }

    /// A search that found nothing.
    fn nothing(&self) -> bool {
        self.searching && !self.shown.contains(&true)
    }
}

// ---- Two switches as one row of chips: which chip is lit, and what a click on one sets.

/// Autoplay's chips: Off, Same artist, Mix, New.
const AUTOPLAY: [&str; 4] = ["Off", "Same artist", "Mix", "New"];

fn autoplay_chip(on: bool, reach: u8) -> usize {
    if on { 1 + reach.min(2) as usize } else { 0 }
}

/// (Autoplay on, its reach.) Off keeps the reach, for when it is turned on again elsewhere.
fn autoplay_from(chip: usize, reach: u8) -> (bool, u8) {
    match chip {
        0 => (false, reach),
        n => (true, (n - 1).min(2) as u8),
    }
}

/// Lyrics' chips: Off, Line, Word.
const LYRICS: [&str; 3] = ["Off", "Line", "Word"];

fn lyrics_chip(on: bool, words: u8) -> usize {
    if on { 1 + words.min(1) as usize } else { 0 }
}

/// (Lyrics shown, word by word.) Off keeps how they were lit.
fn lyrics_from(chip: usize, words: u8) -> (bool, u8) {
    match chip {
        0 => (false, words),
        n => (true, (n - 1).min(1) as u8),
    }
}

/// Discord's chips.
const DISCORD: [&str; 3] = ["Off", "Playing", "Playing & browsing"];

fn discord_chip(on: bool, browsing: bool) -> usize {
    if on { 1 + browsing as usize } else { 0 }
}

/// (The status on, "Browsing music" shown too.) Off keeps the second.
fn discord_from(chip: usize, browsing: bool) -> (bool, bool) {
    match chip {
        0 => (false, browsing),
        n => (true, n >= 2),
    }
}

/// The wallpaper's chips: its video moving or not, and brightening on the beat or not.
/// (Four, as the beat works on a still picture too: nothing that could be set is lost.)
const WALLPAPER: [&str; 4] = ["Still", "Moving", "Still + beat", "Moving + beat"];

/// The Theme colors row's three ways, as its chips name them.
const COLOR_MODES: [&str; 3] = ["Theme's", "Accent", "Custom"];

fn wallpaper_chip(moving: bool, beat: bool) -> usize {
    moving as usize + 2 * beat as usize
}

/// (Moving, with the beat.)
fn wallpaper_from(chip: usize) -> (bool, bool) {
    (chip % 2 == 1, chip >= 2)
}

/// Whether everything Low-power mode turns off is off: videos, both visualizers, and
/// the visualizers while another window is focused.
fn low_power(video: bool, look_off: bool, bar_viz: u8, calm: bool) -> bool {
    !video && look_off && bar_viz == 3 && calm
}

/// What was typed for "Own Spotify app": nothing (noobify's own app again), a Client
/// ID to keep, or why it is neither.
fn own_app(text: &str) -> Result<String, &'static str> {
    let text = text.trim();
    if text.is_empty() || crate::auth::is_client_id(text) { Ok(text.to_owned()) } else { Err("That isn't a Spotify Client ID (32 letters and digits). Nothing was changed.") }
}

/// What "Experimental updates" says, for a copy that is on an experimental version
/// (`on_one`), and then whether there is a stable one to go back to yet (`past_floor`).
fn experimental_about(on_one: bool, past_floor: bool) -> String {
    match (on_one, past_floor) {
        (true, true) => "Early versions; they can have bugs. Off: back to the newest stable, library kept.".to_owned(),
        (true, false) => format!("Early versions; they can have bugs. Off: stays here until stable {} or newer is out.", update::FLOOR),
        (false, _) => "Early versions with new features; they can have bugs. Turn off any time.".to_owned(),
    }
}

/// What "Free up space" clears.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Clear {
    /// Every cached song but the saved and liked.
    Songs,
    /// Saved covers, lyrics and pages.
    Covers,
}

/// A click on the row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Press {
    Ask(Clear),
    Confirm,
    Cancel,
}

/// Clearing takes two clicks: the first asks (what is waiting to be confirmed), the
/// second confirms or cancels. Gives what is waiting now, and what to clear, if anything.
fn clear_step(waiting: Option<Clear>, press: Press) -> (Option<Clear>, Option<Clear>) {
    match (waiting, press) {
        (_, Press::Ask(what)) => (Some(what), None),
        (Some(what), Press::Confirm) => (None, Some(what)),
        (None, Press::Confirm) | (_, Press::Cancel) => (None, None),
    }
}

/// Which music folders are there now (a drive unplugged, a share asleep): asked on a
/// thread of its own, as asking a sleeping drive can take seconds, and the page is
/// never kept waiting for it. Asked again when the page opens, when the folders
/// change, and when what is known is `PRESENCE_AGE` old as the page is drawn.
#[derive(Default)]
struct Presence {
    there: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, bool>>>,
    /// The folders last asked about, and when.
    asked: Option<(Vec<String>, std::time::Instant)>,
    asking: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

const PRESENCE_AGE: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether to ask again: never asked, other folders than were asked about, or too long ago.
fn presence_due(asked: Option<(&[String], std::time::Duration)>, folders: &[String]) -> bool {
    match asked {
        None => true,
        Some((were, age)) => were != folders || age >= PRESENCE_AGE,
    }
}

impl Presence {
    fn look(&mut self, folders: &[String], ctx: &egui::Context) {
        let asked = self.asked.as_ref().map(|(were, when)| (were.as_slice(), when.elapsed()));
        if !presence_due(asked, folders) || self.asking.swap(true, Ordering::Relaxed) {
            return;
        }
        self.asked = Some((folders.to_vec(), std::time::Instant::now()));
        let (there, asking, folders, ctx) = (self.there.clone(), self.asking.clone(), folders.to_vec(), ctx.clone());
        crate::pool::spawn(move || {
            let found: std::collections::HashMap<String, bool> = folders.into_iter().map(|f| (std::path::Path::new(&f).is_dir(), f)).map(|(there, f)| (f, there)).collect();
            let changed = {
                let mut there = crate::lock(&there);
                let changed = *there != found;
                *there = found;
                changed
            };
            asking.store(false, Ordering::Relaxed);
            if changed {
                ctx.request_repaint();
            }
        });
    }

    /// Whether a folder is there, as last found. One not asked about yet is taken to be.
    fn there(&self, folder: &str) -> bool {
        crate::lock(&self.there).get(folder).copied().unwrap_or(true)
    }
}

/// A chapter jumped to from the rail: lit while the page scrolls to it (`settled` not
/// yet, `frames` drawn since), and from where it came to rest until scrolled away from.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Hold {
    tab: Tab,
    settled: Option<f32>,
    frames: u8,
}

/// A hold, a frame on: settled once the page has stopped moving (after the scroll had
/// a few frames to start), let go once the page is scrolled from where it settled.
/// (`was` and `now` are how far down the page was the frame before and is now.)
fn hold_step(hold: Option<Hold>, was: f32, now: f32) -> Option<Hold> {
    let held = hold?;
    match held.settled {
        None if held.frames >= 3 && (now - was).abs() < 0.5 => Some(Hold { settled: Some(now), ..held }),
        None => Some(Hold { frames: held.frames.saturating_add(1), ..held }),
        Some(at) if (now - at).abs() > 1.0 => None,
        Some(_) => Some(held),
    }
}

/// How far under the top of the page a chapter's name may be and still be the one
/// being read.
const SPY_SLACK: f32 = 48.0;

/// The chapter being read, the page scrolled `offset` down, with each chapter's name
/// `marks` down it (none for one not drawn): the last whose name is at the top or
/// above it; scrolled to the end (`at_end`), the last chapter.
fn spied(marks: &[Option<f32>; Tab::ALL.len()], offset: f32, at_end: bool) -> Tab {
    let drawn = Tab::ALL.into_iter().filter(|t| marks[*t as usize].is_some());
    if at_end && let Some(last) = drawn.clone().last() {
        return last;
    }
    let first = drawn.clone().next().unwrap_or_default();
    drawn.filter(|t| marks[*t as usize].is_some_and(|m| m <= offset + SPY_SLACK)).last().unwrap_or(first)
}

/// Whether "More services" (Last.fm) is open: as it was last opened or closed, and
/// until then open only when Last.fm is set up (`configured`).
fn more_open(toggled: Option<bool>, configured: bool) -> bool {
    toggled.unwrap_or(configured)
}

/// What Spotify's row says when connected: who as, or only that it is, when Spotify
/// gave no name.
fn signed_in(user: &str) -> String {
    match user.trim() {
        "" => "Signed in.".to_owned(),
        name => format!("Signed in as {name}."),
    }
}

/// What SoundCloud's row says: what it does, or the profile saved.
fn soundcloud_about(user: &str) -> String {
    match user.trim() {
        "" => entry(Row::SoundCloud).about.to_owned(),
        name => format!("Saved: {name}. Its likes, uploads and playlists are in your library."),
    }
}

/// Volume normalization's segments, and the level each is.
const NORMALIZE: [&str; 3] = ["Off", "Normal", "Loud"];
const LEVELS: [config::Level; 3] = [config::Level::Off, config::Level::Normal, config::Level::Loud];

fn level_chip(level: config::Level) -> usize {
    LEVELS.iter().position(|l| *l == level).unwrap_or(1)
}

/// What Volume normalization says at each level.
/// Crossfade style's choices, in `player::CROSSFADE_MODES`' order.
const CROSSFADE_STYLES: [&str; 5] = ["Fade", "Bass Swap", "Overlap", "Rise", "Auto (DJ)"];

/// Which of Crossfade style's choices is lit for `mode`.
fn crossfade_style_chip(mode: crate::transitions::TransitionMode) -> usize {
    crate::player::CROSSFADE_MODES.iter().position(|m| *m == mode).unwrap_or(0)
}

/// What Crossfade style says: what the style picked does, or, with Crossfade Off,
/// that it waits for it.
fn crossfade_style_about(mode: crate::transitions::TransitionMode, on: bool) -> String {
    use crate::transitions::TransitionMode;
    if !on {
        return "Applies once Crossfade is above 0 s. A playlist with Mix on keeps its own.".to_owned();
    }
    let does = match mode {
        TransitionMode::BassSwap => "The next song's highs come in first, the basses swap halfway, so two kicks never clash.",
        TransitionMode::Overlap => "Both play at full: each song holds on while the next comes in fast.",
        TransitionMode::Rise => "The next song sweeps in bright and thin, filling out as this one dips away.",
        TransitionMode::Auto => "Auto (DJ) picks the style, timing and cues for each pair of songs, beat on beat where it can (a smooth fade where it can't read them yet).",
        _ => "A smooth equal-power blend.",
    };
    format!("{does} A playlist with Mix on keeps its own.")
}

/// What the Crossfade slider shows at `secs`.
fn crossfade_label(secs: u8) -> String {
    if secs == 0 { "Off".into() } else { format!("{secs} s") }
}

fn normalize_about(level: config::Level) -> &'static str {
    match level {
        config::Level::Off => "Each song plays as loud as it was made.",
        config::Level::Normal => "Keeps every song at the same loudness, its peaks untouched.",
        config::Level::Loud => "Louder, every song alike; a limiter catches the highest peaks.",
    }
}

/// The page as it stands between frames.
#[derive(Default)]
pub(crate) struct Page {
    /// The chapter lit on the rail: the one being read (see `spied`), or jumped to.
    tab: Tab,
    /// A chapter picked on the rail, to scroll to when it is next drawn.
    jump: Option<Tab>,
    /// The chapter jumped to, kept lit while the page goes there.
    hold: Option<Hold>,
    /// How far down the page each chapter's name was last drawn.
    marks: [Option<f32>; Tab::ALL.len()],
    /// How far down the page was scrolled, the frame before.
    offset: f32,
    /// "More services" opened or closed by hand (see `more_open`).
    more_services: Option<bool>,
    /// What is typed in the search box.
    query: String,
    /// The visit this was last drawn on: a new one starts with an empty search.
    visit: Option<u64>,
    /// Advanced is open.
    advanced: bool,
    /// The global shortcuts' keys are shown, to pick others.
    keys_open: bool,
    /// Last.fm's API keys are shown.
    lastfm_keys: bool,
    /// Where the linked phone finds this computer is shown.
    phone_details: bool,
    /// The linked phone's QR code and pairing code are shown.
    phone_qr: bool,
    /// "Unlink / New code" is waiting for which of the two.
    phone_unlink: bool,
    /// SoundCloud's private token is shown.
    sc_token: bool,
    /// The chips for what the stats card shows are shown.
    stats_fields: bool,
    /// What "Free up space" is waiting to be told again.
    clearing: Option<Clear>,
    /// Why what was typed for "Own Spotify app" wasn't kept.
    own_app: Option<&'static str>,
    presence: Presence,
    /// Theme colors as they are being picked, shown already and saved once the
    /// pointer lets go (see `theme_color_rows`).
    colors: Option<theme::ThemeOverrides>,
    /// What is in Custom's box for a theme code to paste.
    theme_code: String,
    /// "Customize sections" is open.
    sections: bool,
    /// What is typed to find a font on this computer.
    font_query: String,
    text: text_rows::Text,
    /// A row asked for from elsewhere (see `App::open_settings_at`), with its chapter:
    /// kept through the page's opening, and gone to on the next frame drawn.
    aim: Option<(Tab, Row)>,
    /// The row to bring into view and type in, once it is next drawn.
    focus: Option<Row>,
}

impl Page {
    /// The theme was changed elsewhere (the title bar's switcher, Ctrl+T): colours
    /// half picked were for the old one.
    pub(crate) fn theme_changed(&mut self) {
        self.colors = None;
    }

    /// The colours and glass shown now: those being picked, else the saved ones.
    pub(crate) fn colors_now(&self) -> theme::ThemeOverrides {
        self.colors.unwrap_or_else(|| config::load().theme_colors)
    }

    /// Settings opened again: nothing searched for, nothing waiting to be confirmed.
    fn opened(&mut self, visit: u64) {
        // (`--pretend-update` is a look at the updates: their tab. `--releases` is one at the
        // versions there are: with Advanced open too.)
        let releases = self.visit.is_none() && crate::args::all().any(|a| a == "--releases");
        let updates = releases || (self.visit.is_none() && crate::args::all().any(|a| a == "--pretend-update"));
        self.advanced |= releases;
        self.visit = Some(visit);
        self.query.clear();
        (self.clearing, self.own_app) = (None, None);
        (self.jump, self.hold, self.more_services) = (None, None, None);
        self.presence.asked = None;
        if updates {
            self.pick(Tab::Updates);
        }
    }

    /// A chapter picked on the rail: the search is over, the page goes to it, and
    /// nothing is left waiting to be confirmed.
    fn pick(&mut self, tab: Tab) {
        self.tab = tab;
        self.jump = Some(tab);
        self.hold = Some(Hold { tab, settled: None, frames: 0 });
        self.query.clear();
        self.clearing = None;
    }

    /// Goes to the row asked for from elsewhere, if one was (`aim`): its chapter lit
    /// as if picked on the rail, the search over so the row is there, and the row
    /// itself brought into view and typed in where it is drawn (`focus`), rather than
    /// its chapter's name scrolled to the top.
    fn arrive(&mut self) {
        if let Some((tab, row)) = self.aim.take() {
            self.pick(tab);
            self.jump = None;
            self.focus = Some(row);
        }
    }

    /// A clear waiting to be confirmed waits only while its row is there: hidden by a
    /// search, it is forgotten, so "Confirm clear?" is never met again already armed.
    fn keep_to(&mut self, filter: &Filter) {
        if !filter.shows(Row::ClearCache) {
            self.clearing = None;
        }
    }

    /// The scroll drawn this frame (`offset` down, `at_end` or not): what the rail lights.
    fn scrolled(&mut self, offset: f32, at_end: bool) {
        self.hold = hold_step(self.hold, self.offset, offset);
        self.offset = offset;
        self.tab = match self.hold {
            Some(held) => held.tab,
            None => spied(&self.marks, offset, at_end),
        };
    }
}

/// The page width from which there is a rail; narrower, the chapters are a row of
/// pills over the page.
const RAIL_FROM: f32 = 780.0;

/// Whether the chapters are a rail on the left (or pills across the top).
fn railed(width: f32) -> bool {
    width >= RAIL_FROM
}

/// How large the listener's picture is on their profile card.
const PROFILE_FACE: f32 = 52.0;

/// The room around what is on the profile card: the same above it, under it and to
/// its left (the card's own inset at the sides, see `card`).
const PROFILE_PAD: f32 = 16.0;

/// The least width the name's box keeps beside the picture's chips; with less, the
/// chips go under it.
const NAME_AT_LEAST: f32 = 120.0;

/// The profile card as it was drawn.
struct ProfileCard {
    /// The room its content took, inside the card's padding.
    area: egui::Rect,
    /// The picture: a click changes it.
    avatar: egui::Response,
    /// The name's box, and a new name once one was typed.
    field: egui::Response,
    named: Option<String>,
    /// "Change" (or "Pick a picture" without one), and "Remove" with one.
    change: egui::Response,
    remove: Option<egui::Response>,
}

/// The listener's name and picture, as a card's one row. On the left the picture as
/// it is shown, round, in the middle of the card's height (a click changes it: a
/// veil and a pencil say so, see `views::face_button`), then what the row is, and
/// under that the name to type (`saved`; empty, `shown` is its hint). The picture's
/// chips are on the same line as the name's box, at the card's right edge, where
/// every row below has its control; where that would leave the box less than
/// `NAME_AT_LEAST`, they go under it, together. The same room above, under and left
/// of it all.
fn profile_card(ui: &mut Ui, shown: &str, saved: &str, picture: Option<&std::sync::Arc<Vec<u8>>>) -> ProfileCard {
    use egui::emath::GuiRounding as _;
    let p = theme::pal();
    let px = ui.pixels_per_point();
    let carded = row_start(ui);
    ui.add_space(PROFILE_PAD - ROW_PAD);
    let origin = ui.cursor().min.round_to_pixels(px);
    let right = origin.x + ui.available_width();
    let child = |ui: &mut Ui, salt: &str, rect: egui::Rect, layout: Layout| ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(rect).layout(layout));

    // What the row is, beside the picture.
    let left = origin.x + PROFILE_FACE + 14.0;
    let mut words = child(ui, "profile words", egui::Rect::from_min_max(pos2(left, origin.y), pos2(right, origin.y + 400.0)), Layout::top_down(Align::Min));
    words.spacing_mut().item_spacing.y = 1.0;
    name_line(&mut words, "Your name and picture", None);
    words.label(RichText::new(keep_last_words(entry(Row::Name).about)).size(11.5).color(p.dim));

    // The name's box and the picture's chips: one line, the chips at the right edge.
    let y = (words.min_rect().bottom() + 6.0).round_to_pixels(px);
    let line = egui::Rect::from_min_max(pos2(left, y), pos2(right, y + CONTROL_HEIGHT));
    let pick = if picture.is_some() { "Change" } else { "Pick a picture" };
    let chips = control_chip_w(ui, pick) + if picture.is_some() { 6.0 + control_chip_w(ui, "Remove") } else { 0.0 };
    let room = line.width() - chips - 16.0;
    let (named, field, change, remove, bottom);
    if room >= NAME_AT_LEAST {
        // (From the right edge: the last added is leftmost.)
        let mut at = child(ui, "profile chips", line, Layout::right_to_left(Align::Center));
        at.spacing_mut().item_spacing.x = 6.0;
        remove = picture.is_some().then(|| chip_response(&mut at, "Remove", false));
        change = chip_response(&mut at, pick, picture.is_none());
        let mut at = child(ui, "profile name", line, Layout::left_to_right(Align::Center));
        (named, field) = field_wide(&mut at, "profile-name", saved, shown, false, vec2(room.min(220.0), CONTROL_HEIGHT));
        bottom = line.bottom();
    } else {
        let mut at = child(ui, "profile name", line, Layout::left_to_right(Align::Center));
        (named, field) = field_wide(&mut at, "profile-name", saved, shown, false, vec2(line.width().clamp(90.0, 220.0), CONTROL_HEIGHT));
        let under = line.translate(vec2(0.0, CONTROL_HEIGHT + 6.0));
        let mut at = child(ui, "profile chips", under, Layout::left_to_right(Align::Center));
        at.spacing_mut().item_spacing.x = 6.0;
        change = chip_response(&mut at, pick, picture.is_none());
        remove = picture.is_some().then(|| chip_response(&mut at, "Remove", false));
        bottom = under.bottom();
    }

    // The picture, in the middle of it all.
    let area = egui::Rect::from_min_max(origin, pos2(right, bottom.max(origin.y + PROFILE_FACE)));
    let face = egui::Rect::from_center_size(pos2(origin.x + PROFILE_FACE / 2.0, area.center().y), vec2(PROFILE_FACE, PROFILE_FACE));
    let avatar = crate::views::face_button(ui, face, "profile avatar", shown, picture);
    ui.allocate_rect(area, Sense::hover());
    // (Less the room egui leaves after what was last drawn, so under is as above.)
    ui.add_space(PROFILE_PAD - ROW_PAD - ui.spacing().item_spacing.y);
    row_end(ui, carded);
    ProfileCard { area, avatar, field, named, change, remove }
}

impl App {
    /// Asks for a picture of the listener (`pick`), or takes theirs away, and says how
    /// that went. The file dialog waits on a thread of its own.
    pub(crate) fn pick_picture(&self, ctx: &egui::Context, pick: bool) {
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let path = if pick {
                let Some(path) = rfd::FileDialog::new().set_title("Pick a picture of you").add_filter("Pictures", &["jpg", "jpeg", "png", "gif", "webp"]).pick_file() else { return };
                Some(path)
            } else {
                None
            };
            let said = match crate::profile::set(path.as_deref()) {
                Ok(()) => if pick { "Picture changed" } else { "Picture removed" }.to_owned(),
                Err(why) => why,
            };
            crate::along::picture_changed();
            let _ = tx.send(crate::Msg::Toast(said));
            wake.request_repaint();
        });
    }

    /// The shortcuts that work anywhere, one row each: click one, press new keys (Esc
    /// keeps the old ones). Keys that can't work are refused with why; keys another
    /// app holds are said to be taken.
    fn anywhere_keys(&mut self, ui: &mut Ui, cfg: &config::Config) {
        let p = theme::pal();
        let ctx = ui.ctx().clone();
        // What a refused try was, kept until the next try.
        let note_id = egui::Id::NULL.with("anywhere keys refused");
        let mut note: Option<(keys::Anywhere, String)> = ui.data(|d| d.get_temp(note_id));
        let listening = keys::listening();
        match (listening, keys::caught()) {
            (Some(_), Some(keys::Caught::Cancel)) => {
                keys::stop_listening();
                note = None;
            }
            (Some(act), Some(keys::Caught::Keys(combo))) => match keys::refuse(&cfg.anywhere_keys, act, combo) {
                Some(why) => note = Some((act, why)), // still waiting: try other keys
                None => {
                    keys::stop_listening();
                    note = None;
                    config::update(|c| c.anywhere_keys.set(act, combo));
                    crate::player::hotkeys_changed();
                }
            },
            _ => {}
        }
        let taken = crate::player::TAKEN.lock().unwrap().clone();
        if taken.is_none() {
            // Being taken again on the keys' own thread: look in a moment.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Read again: keys just picked show at once.
        let chosen = if listening.is_some() { config::load().anywhere_keys } else { cfg.anywhere_keys.clone() };
        let listening = keys::listening();
        let mut clicked = None;
        ui.indent("anywhere keys", |ui| {
            for g in &keys::GLOBAL {
                let waiting = listening == Some(g.act);
                let about = match &note {
                    Some((act, why)) if *act == g.act && waiting => why.clone(),
                    _ if waiting => format!("Press the new keys, holding two of Ctrl, {} and Shift. Esc keeps these.", keys::ALT),
                    _ if taken.as_ref().is_some_and(|t| t.contains(&g.act)) => "Taken by another app, so it does nothing here. Click to pick other keys.".to_owned(),
                    _ => String::new(),
                };
                row(ui, g.what, &about, |ui| {
                    let label = if waiting { "Press keys…".to_owned() } else { chosen.combo(g.act).name() };
                    if chip(ui, &label, waiting) {
                        clicked = Some(g.act);
                    }
                });
            }
            if !chosen.all_default() {
                ui.horizontal(|ui| {
                    if chip(ui, "Reset to defaults", false) {
                        keys::stop_listening();
                        note = None;
                        config::update(|c| c.anywhere_keys = Default::default());
                        crate::player::hotkeys_changed();
                    }
                    let defaults: Vec<String> = keys::GLOBAL.iter().map(|g| g.default.name()).collect();
                    ui.label(RichText::new(format!("The defaults: {}", defaults.join(", "))).size(11.5).color(p.dim));
                });
            }
        });
        match clicked {
            // A second click on the one waiting stops waiting.
            Some(act) if listening == Some(act) => keys::stop_listening(),
            Some(act) => {
                note = None;
                keys::listen(act, ctx.cumulative_frame_nr());
            }
            // A click anywhere else stops waiting too.
            None if listening.is_some() && ui.input(|i| i.pointer.any_click()) => keys::stop_listening(),
            None => {
                if let Some(act) = listening {
                    keys::listen(act, ctx.cumulative_frame_nr());
                }
            }
        }
        if keys::listening().is_none() {
            note = None;
        }
        ui.data_mut(|d| match note {
            Some(n) => {
                d.insert_temp(note_id, n);
            }
            None => d.remove::<(keys::Anywhere, String)>(note_id),
        });
    }

    fn unfold(&mut self, which: Unfolded) {
        self.unfolded = if self.unfolded == which { Unfolded::None } else { which };
    }

    /// Saves the equalizer as changed (here or in the player bar's Audio popover), once
    /// the pointer is let go of: not on every step of a slider.
    pub(crate) fn keep_eq_when_settled(&mut self, ui: &Ui) {
        if self.eq_dirty && !ui.input(|i| i.pointer.any_down()) {
            self.eq_dirty = false;
            let (on, gains) = (self.eq_on, self.eq);
            config::update(|c| (c.eq_on, c.eq) = (on, gains));
        }
    }

    /// The equalizer: one of its shapes from a list, or Custom, which shows its bands.
    fn equaliser_row(&mut self, ui: &mut Ui) {
        let presets = crate::eq::PRESETS;
        let shaping = self.unfolded == Unfolded::Equaliser;
        let now = if self.eq_on && shaping { "Custom".to_owned() } else { eq_named(self.eq_on, &self.eq).to_owned() };
        let (mut pick, mut custom) = (None, false);
        row(ui, entry(Row::Equalizer).title, entry(Row::Equalizer).about, |ui| {
            egui::ComboBox::from_id_salt("eq").selected_text(&now).width(130.0).show_ui(ui, |ui| {
                if ui.selectable_label(now == "Off", "Off").clicked() {
                    pick = Some(None);
                }
                for (name, shape) in presets.iter().filter(|(n, _)| *n != "Flat") {
                    if ui.selectable_label(now == *name, *name).clicked() {
                        pick = Some(Some(*shape));
                    }
                }
                if ui.selectable_label(now == "Custom", "Custom…").clicked() {
                    custom = true;
                }
            });
        });
        match pick {
            Some(None) => (self.eq_on, self.unfolded) = (false, Unfolded::None),
            Some(Some(shape)) => (self.eq, self.eq_on, self.unfolded) = (shape, true, Unfolded::None),
            None => {}
        }
        if custom {
            self.eq_on = true;
            self.unfolded = Unfolded::Equaliser;
        }
        if pick.is_some() || custom {
            crate::eq::set(self.eq_on, &self.eq);
            self.eq_dirty = true;
        }
        if self.unfolded == Unfolded::Equaliser && self.eq_on {
            self.eq_bands(ui);
        }
        self.keep_eq_when_settled(ui);
    }

    /// The page: its name and the search box, which stay put; the tabs (a rail on the
    /// left, or pills across the top in a narrow window); and under them the tab's
    /// rows, or with words in the search box every row they find, whichever tab it's on.
    pub(crate) fn settings_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = theme::pal();
        if self.settings.visit != Some(self.visit) {
            self.settings.opened(self.visit);
        }
        self.settings.arrive();
        // Read once per frame drawn: other threads change it too (the folder picker).
        let cfg = config::load();

        // Ctrl+F goes to the search box; Escape empties it (and only with it empty
        // leaves the page: the key is taken here, before `keys` sees it).
        let search = egui::Id::unique("settings search");
        let in_box = ctx.memory(|m| m.has_focus(search));
        let over = self.any_overlay_open(&ctx) || keys::listening().is_some();
        if !over {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                ctx.memory_mut(|m| m.request_focus(search));
            }
            let held = in_box || (!self.settings.query.is_empty() && !ctx.egui_wants_keyboard_input());
            if held && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.settings.query.clear();
                ctx.memory_mut(|m| m.surrender_focus(search));
            }
        }

        let rest = ui.available_rect_before_wrap();
        let across = columns(rest, rail_wide(ui));
        let Columns { railed, rail, column, left } = across;
        let rail_w = rail - if railed { GUTTER } else { 0.0 };
        let right = left + rail + column;

        // The name and the search box: over the page, not scrolled with it, and held to
        // the same outer column as the page below, whatever is on it or beside it.
        let head = egui::Rect::from_min_max(pos2(left, rest.top() + 6.0), pos2(right, rest.top() + 46.0));
        let search_w = (column * 0.55).clamp(150.0, 300.0).min(right - left);
        let pill = egui::Rect::from_min_max(pos2(right - search_w, head.top()), pos2(right, head.bottom()));
        let mut find = ui.new_child(egui::UiBuilder::new().id_salt("settings search").max_rect(pill).layout(Layout::left_to_right(Align::Center)));
        crate::views::search_field_as(&mut find, &mut self.settings.query, concat!("Search settings (", keys::ctrl!("F"), ")"), search_w, Some(search));
        let named = egui::Rect::from_min_max(head.min, pos2((pill.left() - 12.0).max(head.left()), head.bottom()));
        let mut top = ui.new_child(egui::UiBuilder::new().id_salt("settings head").max_rect(named).layout(Layout::left_to_right(Align::Center)));
        top.label(RichText::new("Settings").size(26.0).family(theme::bold()).color(p.text));

        let has = self.has(&cfg);
        let mut filter = Filter::new(&self.settings.query, &has);
        let lit = (!filter.searching).then_some(self.settings.tab);
        let mut picked = None;
        let mut y = head.bottom() + 10.0;
        if railed {
            let room = egui::Rect::from_min_max(pos2(left, y), pos2(left + rail_w, rest.bottom()));
            let mut bar = ui.new_child(egui::UiBuilder::new().id_salt("settings rail").max_rect(room));
            bar.spacing_mut().item_spacing.y = 2.0;
            for tab in Tab::ALL {
                if rail_item(&mut bar, tab.name(), lit == Some(tab)) {
                    picked = Some(tab);
                }
            }
            // The hairline between the rail and the page, down the gutter's middle.
            let x = (left + rail_w + GUTTER / 2.0).round() + 0.5;
            ui.painter().vline(x, y..=rest.bottom() - 12.0, egui::Stroke::new(1.0, p.border));
        } else {
            let room = egui::Rect::from_min_max(pos2(left, y), pos2(left + column, rest.bottom()));
            let mut bar = ui.new_child(egui::UiBuilder::new().id_salt("settings pills").max_rect(room));
            bar.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                for tab in Tab::ALL {
                    if chip(ui, tab.name(), lit == Some(tab)) {
                        picked = Some(tab);
                    }
                }
            });
            y = bar.min_rect().bottom() + 6.0;
        }
        // A chapter picked goes to it: the search is over.
        // (What is drawn is worked out again, and drawn again at once: nothing of the
        // search is left on screen until the next thing happens.)
        if let Some(tab) = picked {
            self.settings.pick(tab);
            filter = Filter::new(&self.settings.query, &has);
            ctx.request_repaint();
        }
        // What only lasts while its row is there ends with it: a clear waiting to be
        // confirmed, and keys being waited for.
        self.settings.keep_to(&filter);
        if !filter.shows(Row::Global) {
            keys::stop_listening();
        }

        // Every chapter on one page that scrolls; what a search finds scrolls on its own.
        // (The place kept for Back is the page's, never the search's: what a search
        // finds starts at its top.)
        let mut area = egui::ScrollArea::vertical().id_salt(("settings", self.visit, filter.searching)).auto_shrink([false, false]);
        if !filter.searching {
            area = self.page_scroll.area(area, self.visit);
        }
        // `--settings 400` shows the page scrolled that far down, for looking at it.
        if let Some(down) = crate::args::all().skip_while(|a| a != "--settings").nth(1).and_then(|n| n.parse::<f32>().ok()).filter(|_| !self.settings.text.open) {
            area = area.vertical_scroll_offset(down);
        }
        let lead = self.page_scroll.lead(&ctx);
        let shown = page_scroll(ui, rest, &across, y, area, lead, |ui, top| self.settings_body(ui, &ctx, &cfg, filter, top, rest.bottom() - y));
        if !filter.searching {
            self.page_scroll.shown(ui, self.visit, &shown);
        }
        // The rail lights the chapter being read, or the one jumped to while the page
        // goes there.
        if !filter.searching {
            let (offset, room) = (shown.state.clamped_offset().y, shown.inner_rect.height());
            let at_end = shown.content_size.y > room + 1.0 && offset >= shown.content_size.y - room - 2.0;
            self.settings.scrolled(offset, at_end);
            if self.settings.hold.is_some_and(|h| h.settled.is_none()) {
                ctx.request_repaint();
            }
        }
        // (A row asked for that wasn't drawn is not waited for.)
        self.settings.focus = None;
        ui.advance_cursor_after_rect(rest);
    }

    /// Opens Settings at one row, from elsewhere (the account menu's "Edit profile"):
    /// its chapter, with nothing searched for, the row in view and its box typed in.
    pub(crate) fn open_settings_at(&mut self, ctx: &egui::Context, tab: Tab, row: Row) {
        self.settings.aim = Some((tab, row));
        if !matches!(self.nav, Some(crate::Nav::Settings)) {
            self.open(ctx, crate::Nav::Settings);
        }
        ctx.request_repaint();
    }

    /// What decides which of the rows that aren't always there are there now.
    fn has(&self, cfg: &config::Config) -> Has {
        let updating = update::state() != update::State::Off;
        let discord = crate::discord::available();
        let discord_widget = discord && crate::discord_link::READY;
        Has {
            wallpaper: theme::wallpapered(),
            media: cfg.backdrop == theme::Behind::Media,
            glass: cfg.backdrop.ground(cfg.theme).glazed(),
            hidden: !cfg.hidden.is_empty(),
            spotify: !self.no_spotify,
            discord,
            discord_widget,
            update_auto: updating && update::installed(),
            experimental: updating && update::has_experimental(),
            older: update::can_go_back(),
            lyric_notes: crate::genius::ENABLED,
            tray: crate::overlay::tray::there(),
        }
    }

    /// Every chapter under its name, or with words in the search box only the rows they
    /// find, under the name of the chapter each is in. (`top` is where the page starts,
    /// for how far down it each chapter is; `view`: how much of it is seen at once.)
    fn settings_body(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter, top: f32, view: f32) {
        self.settings.marks = [None; Tab::ALL.len()];
        if f.nothing() {
            let p = theme::pal();
            let mut clear = false;
            ui.add_space(48.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(format!("No setting matches \u{201c}{}\u{201d}.", self.settings.query.trim())).size(13.0).color(p.dim));
                ui.add_space(8.0);
                clear = chip(ui, "Clear search", false);
            });
            if clear {
                self.settings.query.clear();
                ctx.request_repaint();
            }
            return;
        }
        let (mut first, mut last) = (true, top);
        for tab in Tab::ALL {
            if !f.in_tab(tab) {
                continue;
            }
            let name = chapter(ui, tab, first);
            first = false;
            self.settings.marks[tab as usize] = Some(name.top() - top);
            if self.settings.jump == Some(tab) {
                ui.scroll_to_rect(name.expand(NAME_HEAD), Some(Align::TOP));
                self.settings.jump = None;
            }
            self.tab_rows(ui, ctx, cfg, tab, f);
            last = name.top() - NAME_HEAD;
        }
        if !f.searching {
            ui.add_space(last_room(view, ui.min_rect().bottom() - last));
        }
    }

    fn tab_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, tab: Tab, f: Filter) {
        match tab {
            Tab::Playback => self.playback_rows(ui, ctx, cfg, f),
            Tab::Appearance => self.appearance_rows(ui, ctx, cfg, f),
            Tab::Overlay => self.overlay_rows(ui, cfg, f),
            Tab::Library => self.library_rows(ui, ctx, cfg, f),
            Tab::Account => self.account_rows(ui, cfg, f),
            Tab::Connections => self.connection_rows(ui, ctx, cfg, f),
            Tab::Shortcuts => self.shortcut_rows(ui, cfg, f),
            Tab::Updates => self.update_rows(ui, ctx, cfg, f),
        }
    }

    fn playback_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        if f.any(&[Row::Normalize, Row::Crossfade, Row::CrossfadeStyle, Row::FlowShuffle, Row::Autoplay, Row::Equalizer, Row::Lyrics, Row::LyricNotes, Row::Videos, Row::VideoAudio, Row::Skips, Row::Fetching, Row::Offline]) {
            card(ui, |ui| self.playback_card(ui, ctx, cfg, f));
        }
    }

    fn playback_card(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        // Off, Normal (-14 LUFS, peaks untouched) or Loud (-11, with a limiter): see `youtube::level_gain`.
        if f.shows(Row::Normalize) {
            let level = cfg.level();
            let mut pick = None;
            row_wide(ui, entry(Row::Normalize).title, normalize_about(level), |ui| pick = segmented(ui, &NORMALIZE, level_chip(level)));
            if let Some(at) = pick {
                let level = LEVELS[at];
                youtube::set_levelling(level);
                config::update(|c| c.set_level(level));
            }
        }
        // Off, or how many seconds each song blends into the next (see `player::crossfade_for`).
        if f.shows(Row::Crossfade) {
            let e = entry(Row::Crossfade);
            row_wide(ui, e.title, e.about, |ui| {
                let mut secs = (crate::player::crossfade_ms() / 1000) as u8;
                let slider = ui.add(egui::Slider::new(&mut secs, 0..=crate::player::CROSSFADE_MAX_SECS).custom_formatter(|v, _| crossfade_label(v as u8)));
                if slider.changed() {
                    crate::player::set_crossfade(secs);
                }
                if slider.drag_stopped() || slider.lost_focus() {
                    config::update(|c| c.crossfade_secs = secs);
                }
            });
        }
        // How Crossfade blends: picked even while it's Off, for when it's on (see
        // `player::seam_plan`); a playlist's Mix keeps its own way.
        if f.shows(Row::CrossfadeStyle) {
            let e = entry(Row::CrossfadeStyle);
            let (now, on) = (crate::player::crossfade_mode(), crate::player::crossfade_ms() > 0);
            let mut pick = None;
            row_wide(ui, e.title, &crossfade_style_about(now, on), |ui| {
                if !on {
                    ui.multiply_opacity(0.55);
                }
                pick = segmented(ui, &CROSSFADE_STYLES, crossfade_style_chip(now));
            });
            if let Some(mode) = pick.and_then(|at| crate::player::CROSSFADE_MODES.get(at).copied()) {
                crate::player::set_crossfade_mode(mode);
                config::update(|c| c.crossfade_mode = mode);
            }
        }
        // Shuffle leaning on tempo, key and energy: only heard with Auto (DJ) blending
        // (Settings' own, or a playlist's Mix), so dimmed without; still set for then.
        if f.shows(Row::FlowShuffle) {
            let e = entry(Row::FlowShuffle);
            let on = crate::player::flow_shuffle();
            let heard = crate::player::crossfade_ms() > 0 && crate::player::crossfade_mode() == crate::transitions::TransitionMode::Auto;
            let mut flip = false;
            row(ui, e.title, e.about, |ui| {
                if !heard {
                    ui.multiply_opacity(0.55);
                }
                flip = switch(ui, on);
            });
            if flip {
                crate::player::set_flow_shuffle(!on);
                config::update(|c| c.flow_shuffle = !on);
            }
        }
        if f.shows(Row::Autoplay) {
            let e = entry(Row::Autoplay);
            let mut pick = None;
            row_wide(ui, e.title, e.about, |ui| pick = segmented(ui, &AUTOPLAY, autoplay_chip(cfg.autoplay, cfg.reach)));
            if let Some(chip) = pick {
                let (on, reach) = autoplay_from(chip, cfg.reach);
                config::update(|c| (c.autoplay, c.reach) = (on, reach));
            }
        }
        if f.shows(Row::Equalizer) {
            self.equaliser_row(ui);
        }
        // Off, or how the words are lit: one row, so nothing about lyrics shows while they're off.
        if f.shows(Row::Lyrics) {
            let e = entry(Row::Lyrics);
            let mut pick = None;
            row_wide(ui, e.title, e.about, |ui| pick = segmented(ui, &LYRICS, lyrics_chip(self.show_lyrics, self.lyric_words)));
            if let Some(chip) = pick {
                (self.show_lyrics, self.lyric_words) = lyrics_from(chip, self.lyric_words);
                let (on, words) = (self.show_lyrics, self.lyric_words);
                config::update(|c| (c.lyrics, c.lyric_words) = (on, words));
            }
        }
        if f.shows(Row::LyricNotes) && self.show_lyrics {
            let e = entry(Row::LyricNotes);
            row(ui, e.title, e.about, |ui| {
                let on = crate::genius::on();
                if switch(ui, on) {
                    crate::genius::set_on(!on);
                    config::update(|c| c.genius_notes = !on);
                }
            });
        }
        if f.shows(Row::Videos) {
            let e = entry(Row::Videos);
            let mut video = None;
            row_cost(ui, e.title, Cost::High, e.about, |ui| {
                video = segmented(ui, &["Always", "When focused", "Off"], if !self.video_on { 2 } else if self.video_focus { 1 } else { 0 });
            });
            if let Some(at) = video {
                (self.video_on, self.video_focus) = (at != 2, at == 1);
                let (on, focus) = (self.video_on, self.video_focus);
                config::update(|c| (c.video, c.video_focus) = (on, focus));
            }
        }
        if f.shows(Row::VideoAudio) {
            let e = entry(Row::VideoAudio);
            use crate::video::MvAudio;
            const AUDIO: [MvAudio; 3] = [MvAudio::Auto, MvAudio::Studio, MvAudio::Video];
            let now = AUDIO.iter().position(|a| *a == crate::video::mv_audio()).unwrap_or(0);
            let mut pick = None;
            row_wide(ui, e.title, e.about, |ui| pick = segmented(ui, &["Auto", "Always studio", "Always video"], now));
            if let Some(at) = pick {
                let audio = AUDIO[at];
                crate::video::set_mv_audio(audio);
                config::update(|c| c.video_audio = audio);
            }
        }
        if f.shows(Row::Skips) {
            let e = entry(Row::Skips);
            let now = crate::now_secs();
            let count = crate::taste::cooled_down_count(now);
            let mut open = false;
            row(ui, e.title, e.about, |ui| {
                if switch(ui, cfg.skip_memory) {
                    dig::set_skip_memory(!cfg.skip_memory);
                    config::update(|c| c.skip_memory = !cfg.skip_memory);
                }
                if count > 0 {
                    open = chip(ui, &format!("{count} cooled down · Show"), self.unfolded == Unfolded::Skips);
                    if chip(ui, "Reset", false) {
                        dig::forget_skips();
                    }
                }
            });
            if open {
                self.unfold(Unfolded::Skips);
            }
            if self.unfolded == Unfolded::Skips && count > 0 {
                let cooled = crate::taste::cooled_down_cached(now);
                let p = theme::pal();
                let mut forgive_one: Option<(crate::taste::CooledKind, String)> = None;
                let mut forgive_all = false;
                egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                    crate::views::inner_list(ui, egui::ScrollArea::vertical().id_salt("skips_cooled").max_height(200.0), |ui| {
                        for item in &cooled {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(item.label.chars().take(60).collect::<String>()).size(12.5).color(p.text));
                                    ui.label(RichText::new(&item.reason).size(11.0).color(p.dim));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if chip(ui, "Forgive", false) {
                                        forgive_one = Some((item.kind, item.key.clone()));
                                    }
                                });
                            });
                        }
                    });
                    if cooled.len() > 1 && chip(ui, &format!("Forgive: all {}", cooled.len()), false) {
                        forgive_all = true;
                    }
                });
                if let Some((kind, key)) = forgive_one {
                    crate::taste::forgive(kind, &key);
                } else if forgive_all {
                    dig::forget_skips();
                }
            }
        }
        if f.shows(Row::Fetching) {
            fetching_row(ui, cfg);
        }
        if f.shows(Row::Offline) {
            work_offline_row(ui, ctx, cfg);
        }
    }

    fn appearance_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        if f.any(&[Row::Theme, Row::Backdrop, Row::OwnWallpaper, Row::Wallpaper, Row::Glass, Row::ThemeColors, Row::ColorMotion, Row::PartyMode, Row::SongAccent, Row::Corners, Row::Density, Row::Borders, Row::Sections, Row::Font, Row::Size, Row::ThemeText]) {
            card(ui, |ui| self.look_rows(ui, ctx, cfg, f));
        }
        // Every visualizer row together: the look, where it shows, and its colors.
        if f.any(&[Row::VizStyle, Row::VizAcross, Row::VizBar, Row::VizColors]) {
            sub(ui, "Visualizers");
            card(ui, |ui| self.visualizer_rows(ui, cfg, f));
        }
        if f.any(&[Row::LowPower, Row::Motion]) {
            card(ui, |ui| {
                if f.shows(Row::LowPower) {
                    self.low_power_row(ui);
                }
                if f.shows(Row::Motion) {
                    motion_row(ui);
                }
            });
        }
    }

    /// The theme, the wallpaper behind it, the font and the size.
    fn look_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        if f.shows(Row::Theme) {
            self.theme_row(ui, ctx, cfg);
        }
        if f.shows(Row::Backdrop) {
            self.backdrop_row(ui, ctx, cfg);
        }
        if f.shows(Row::OwnWallpaper) {
            self.own_wallpaper_rows(ui, ctx, cfg);
        }
        if f.shows(Row::Wallpaper) {
            let e = entry(Row::Wallpaper);
            let mut pick = None;
            ui.indent("wallpaper", |ui| {
                row_chips(ui, e.title, e.about, &WALLPAPER, |ui| pick = choice(ui, &WALLPAPER, wallpaper_chip(cfg.moving_wallpaper, cfg.wallpaper_beat)));
            });
            if let Some(chip) = pick {
                let (moving, beat) = wallpaper_from(chip);
                config::update(|c| (c.moving_wallpaper, c.wallpaper_beat) = (moving, beat));
                crate::wallpaper::MOVING.store(moving, Ordering::Relaxed);
                crate::wallpaper::BEAT.store(beat, Ordering::Relaxed);
            }
        }
        if f.shows(Row::Glass) {
            self.glass_rows(ui, ctx, cfg);
        }
        if f.shows(Row::ThemeColors) {
            self.theme_color_rows(ui, ctx, cfg);
        }
        if f.shows(Row::ColorMotion) {
            motion_rows(ui, cfg);
        }
        if f.shows(Row::PartyMode) {
            let e = entry(Row::PartyMode);
            let on = crate::hue::party();
            let mut flip = false;
            row(ui, e.title, if theme::still() { "Rests while Reduce motion is on." } else { e.about }, |ui| flip = switch(ui, on));
            if flip {
                self.set_party_mode(!on);
            }
        }
        if f.shows(Row::SongAccent) {
            song_accent_row(ui, cfg);
        }
        self.keep_colors(ctx, cfg);
        self.feel_rows(ui, cfg, f);
        if f.shows(Row::Font) {
            self.font_row(ui, ctx, cfg);
        }
        // Applied at once: this page is its own preview.
        if f.shows(Row::Size) {
            let e = entry(Row::Size);
            row_chips(ui, e.title, e.about, &crate::scale::NAMES, |ui| {
                if let Some(size) = choice(ui, &crate::scale::NAMES, crate::scale::size() as usize) {
                    crate::scale::set(ctx, size as u8);
                }
            });
        }
        if f.shows(Row::ThemeText) && (self.settings.text.open || f.searching) {
            self.text_row(ui, ctx, cfg);
        }
    }

    /// Theme colors: the theme as it comes, the listener's accent on any theme, or
    /// every colour picked over this one. What is picked shows at once and is saved
    /// when the pointer lets go (a colour is dragged to, a frame at a time).
    fn theme_color_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        use theme::ColorMode;
        let e = entry(Row::ThemeColors);
        let was = self.settings.colors.unwrap_or(cfg.theme_colors);
        let mut now = was;
        let about = match was.mode {
            ColorMode::Theme => e.about,
            ColorMode::Accent => "Your accent, on whichever theme: it stays when you change themes.",
            ColorMode::Custom => "Your colors over this theme. They come back with it whenever you do.",
        };
        let mut mode = None;
        row_chips(ui, e.title, about, &COLOR_MODES, |ui| mode = choice(ui, &["Theme's", "Accent", "Custom"], was.mode as usize));
        if let Some(mode) = mode {
            now.mode = ColorMode::ALL[mode];
        }
        let mut pasted = None;
        match was.mode {
            ColorMode::Theme => {}
            ColorMode::Accent => accent_swatches(ui, &mut now),
            ColorMode::Custom => pasted = Self::custom_tray(ui, cfg, self.viz_wide && self.viz_style != crate::scenes::OFF, &mut now, &mut self.settings.theme_code, &mut self.toast),
        }
        // A theme code pasted: its theme, its colours and its glass, whole.
        if let Some((theme, colors)) = pasted {
            // (One from before the backdrop was the listener's to pick says it by its theme.)
            let now = theme::now(theme);
            crate::themes::relayer(|c| {
                crate::layers::remember(c);
                crate::layers::pick_own(c, theme);
                (c.theme_colors, c.picture_colors) = (colors.over_kept(now.kept), now.picture_colors);
                c.backdrop = now.backdrop.unwrap_or(c.backdrop);
            });
            self.settings.colors = None;
            self.retheme(ctx);
            return;
        }
        if now != was {
            self.settings.colors = Some(now);
            self.show_theme_colors(ctx, now);
        }
    }

    /// Saves the colours and the glass being picked, once the pointer lets go.
    fn keep_colors(&mut self, ctx: &egui::Context, cfg: &config::Config) {
        if let Some(picked) = self.settings.colors
            && !ctx.input(|i| i.pointer.any_down())
        {
            if picked != cfg.theme_colors {
                config::update(|c| c.theme_colors = picked);
            }
            self.settings.colors = None;
        }
    }

    /// Custom's tray, inside the card: the seven colours, how solid the tiles are,
    /// the glow behind them, a theme code to copy or paste, and the way back to the
    /// theme's own. A theme code pasted is given back (its theme and its colours). `wide`:
    /// the visualiser is across the app, behind the tiles.
    fn custom_tray(ui: &mut Ui, cfg: &config::Config, wide: bool, o: &mut theme::ThemeOverrides, code: &mut String, toast: &mut Option<(std::time::Instant, String)>) -> Option<(u8, theme::ThemeOverrides)> {
        use theme::Slot;
        let p = theme::pal();
        // (Each colour as picked, or the theme's own where none is.)
        let shown = o.laid_on(theme::own());
        let mut pasted = None;
        egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().slider_width = 96.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
                for slot in Slot::ALL {
                    ui.allocate_ui_with_layout(vec2(TRAY_CELL, 24.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(TRAY_CELL);
                        ui.spacing_mut().item_spacing.x = 6.0;
                        // (As picked: read back off a see-through tile it is a shade off.)
                        let mut colour = o.get(slot).unwrap_or_else(|| slot.of(&shown));
                        if egui::color_picker::color_edit_button_srgb(ui, &mut colour).on_hover_text(slot.name()).changed() {
                            o.set(slot, Some(colour));
                        }
                        if let Some(typed) = hex_field(ui, slot.name(), colour) {
                            o.set(slot, Some(typed));
                        }
                        ui.label(RichText::new(slot.name()).size(11.5).color(if o.get(slot).is_some() { p.text } else { p.dim }));
                    });
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.label(RichText::new("Tile opacity").size(11.5).color(p.dim));
                // (With the visualiser behind them, as solid as they are over it: Midnight's
                // are see-through only there, and are dragged on from where they are.)
                let now = if wide { shown.lit_tile } else { shown.tile };
                let mut alpha = now.a().clamp(*theme::TILE_ALPHA.start(), *theme::TILE_ALPHA.end());
                if ui.add(egui::Slider::new(&mut alpha, theme::TILE_ALPHA).custom_formatter(|v, _| format!("{:.0}%", v / 2.55))).changed() {
                    o.tile_alpha = Some(alpha);
                }
                ui.add_space(10.0);
                ui.label(RichText::new("Ambient glow").size(11.5).color(p.dim));
                match theme::own_glow(cfg.theme, cfg.backdrop) {
                    // Its glow: off, or as strong as picked (the theme's own is 100%).
                    Some(own) => {
                        let mut glow = o.glow.unwrap_or(own);
                        if switch(ui, glow > 0) {
                            o.glow = Some(if glow > 0 { 0 } else { 100 });
                        }
                        if glow > 0 && ui.add(egui::Slider::new(&mut glow, 10..=theme::GLOW_MOST).suffix("%")).changed() {
                            o.glow = Some(glow);
                        }
                    }
                    None => {
                        ui.label(RichText::new("This theme has its own backdrop.").size(11.5).color(p.dim));
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if chip_response(ui, "Copy theme code", false).on_hover_text("This look as a line of text, to keep or to pass on.").clicked() {
                    ui.ctx().copy_text(o.code(theme::code_number(cfg.theme, cfg.backdrop, cfg.picture_colors)));
                    *toast = Some((std::time::Instant::now(), "Theme code copied".into()));
                }
                // Pasted into its own box (Ctrl+V), and read as soon as it is whole.
                let resp = ui.add(text_box(code, 176.0, CONTROL_HEIGHT).hint_text("Paste a theme code").char_limit(200));
                focus_ring(ui, &resp);
                let typed = code.trim().to_owned();
                if !typed.is_empty() && (resp.changed() || resp.lost_focus()) {
                    match theme::ThemeOverrides::pasted(&typed, o.surface) {
                        Ok(read) => {
                            pasted = Some(read);
                            code.clear();
                            *toast = Some((std::time::Instant::now(), "Theme code applied".into()));
                        }
                        // (Said once it is left or is long enough to have been one: not at every key.)
                        Err(why) if resp.lost_focus() || typed.len() >= 24 => *toast = Some((std::time::Instant::now(), why.into())),
                        Err(_) => {}
                    }
                }
                if o.changes() && chip_response(ui, "Reset to base", false).on_hover_text("Back to the theme's own colors.").clicked() {
                    *o = o.uncoloured();
                }
            });
            faint_badge(ui, &theme::faint_custom(wide));
        });
        ui.add_space(6.0);
        pasted
    }

    fn visualizer_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        use crate::barviz::BarVizKind;
        use crate::scenes::{LOOKS, OFF, offered};
        if f.shows(Row::VizStyle) {
            let e = entry(Row::VizStyle);
            let mut look = None;
            let (looks, names): (Vec<u8>, Vec<&str>) = LOOKS.iter().filter(|l| offered(l.0)).copied().unzip();
            let chosen = looks.iter().position(|l| *l == self.viz_style).unwrap_or(looks.len());
            row_cost(ui, e.title, Cost::Medium, e.about, |ui| look = choice(ui, &names, chosen));
            if let Some(at) = look {
                self.viz_style = looks[at];
                let style = self.viz_style;
                config::update(|c| c.viz_style = style);
            }
            // The look chosen, drawn right here: it is otherwise only seen on Now Playing.
            ui.add_space(2.0);
            if self.viz_preview(ui) {
                self.open(ui.ctx(), crate::Nav::NowPlaying);
            }
            ui.add_space(4.0);
        }
        // Now Playing's own visualizer, carried behind every page; with no look there is
        // nothing to draw.
        if f.shows(Row::VizAcross) {
            let look = self.viz_style != OFF;
            let about = if look { entry(Row::VizAcross).about } else { "Pick a look above to draw it behind every page too." };
            let mut flip = false;
            line(ui, false, entry(Row::VizAcross).title, Some(Cost::Low), about, None, |ui| {
                ui.add_enabled_ui(look, |ui| flip = switch(ui, look && self.viz_wide));
            });
            if flip {
                self.viz_wide = !self.viz_wide;
                let on = self.viz_wide;
                config::update(|c| c.viz_wide = on);
            }
        }
        if f.shows(Row::VizBar) {
            let e = entry(Row::VizBar);
            let mut bar = None;
            let now = BarVizKind::ALL.iter().position(|k| k.0 == BarVizKind::saved(self.bar_viz)).unwrap_or(0);
            row_wide(ui, e.title, e.about, |ui| bar = choice(ui, &BarVizKind::ALL.map(|k| k.1), now));
            if let Some(at) = bar {
                self.bar_viz = BarVizKind::ALL[at].2;
                let style = self.bar_viz;
                config::update(|c| c.bar_viz = style);
            }
        }
        // The visualizers' colors: each song's vibe, one vibe kept for all, or the theme's.
        if f.shows(Row::VizColors) {
            let kept = cfg.drift && crate::vibe::kept().is_some();
            let now = if !cfg.drift { 2 } else if kept { 1 } else { 0 };
            let about = match now {
                0 => "Visualizers take each song's colors and shift with its drops.",
                1 => "Visualizers keep the colors you pick, whatever plays.",
                _ => "Visualizers take the theme's colors.",
            };
            let mut way = None;
            row_wide(ui, entry(Row::VizColors).title, about, |ui| way = choice(ui, &["Each song's", "Pick one", "Theme's"], now));
            if let Some(way) = way {
                // Picking one starts from the vibe of the song playing, so nothing jumps.
                let name = match way {
                    1 => crate::vibe::current().unwrap_or(&crate::vibe::VIBES[0]).name.to_owned(),
                    _ => String::new(),
                };
                crate::vibe::keep(&name);
                crate::vibe::ON.store(way != 2, Ordering::Relaxed);
                config::update(|c| (c.drift, c.viz_vibe) = (way != 2, name));
            }
            if kept {
                if let Some(name) = vibe_swatches(ui) {
                    crate::vibe::keep(name);
                    config::update(|c| c.viz_vibe = name.to_owned());
                }
            }
        }
    }

    /// Everything that costs the computer something, off together; off again, back
    /// as it comes. (On only while each of them is off: one turned back on by hand
    /// leaves this off.)
    fn low_power_row(&mut self, ui: &mut Ui) {
        use crate::scenes::{DEFAULT, OFF};
        {
            let e = entry(Row::LowPower);
            let light = low_power(self.video_on, self.viz_style == OFF, self.bar_viz, self.calm);
            let mut flip = false;
            row(ui, e.title, e.about, |ui| flip = switch(ui, light));
            if flip {
                let light = !light;
                (self.video_on, self.video_focus, self.bar_viz, self.calm) = (!light, false, if light { 3 } else { 1 }, light);
                self.viz_style = if light { OFF } else { DEFAULT };
                let (bar, style, calm) = (self.bar_viz, self.viz_style, self.calm);
                config::update(|c| (c.video, c.video_focus, c.bar_viz, c.viz_style, c.calm) = (!light, false, bar, style, calm));
            }
        }
    }

    /// The music folders: one line each, with how many songs it holds, and a way to
    /// forget it; and one to add. Forgetting one never touches its files.
    fn folder_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let p = theme::pal();
        let e = entry(Row::Folders);
        let status = crate::folders::status();
        let about = if status.busy && status.to_read > 0 {
            format!("Reading tags: {} of {}.", crate::catalog::grouped(status.read as u64), crate::catalog::grouped(status.to_read as u64))
        } else {
            e.about.to_owned()
        };
        row(ui, e.title, &about, |ui| {
            if chip(ui, "Add folder", false) {
                let ctx = ctx.clone();
                crate::pool::spawn(move || {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Pick a folder with music in it").pick_folder() {
                        crate::folders::add(&dir);
                        ctx.request_repaint();
                    }
                });
            }
        });
        if cfg.folders.is_empty() {
            // (So one added again is looked for at once, not when the last answer is old.)
            self.settings.presence.asked = None;
            return;
        }
        // (Whether each is there is found out off this thread: see `Presence`.)
        self.settings.presence.look(&cfg.folders, ctx);
        let (mut remove, mut open) = (None, None);
        egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for folder in &cfg.folders {
                let there = self.settings.presence.there(folder);
                let songs = match status.counts.get(folder) {
                    Some(1) => "1 song".to_owned(),
                    Some(n) => format!("{} songs", crate::catalog::grouped(*n as u64)),
                    None => "Not read yet".to_owned(),
                };
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)), |ui| {
                    // (Small chips: a folder's line is 24 tall.)
                    if small_chip(ui, "Remove", false) {
                        remove = Some(folder.clone());
                    }
                    if there && small_chip(ui, "Open", false) {
                        open = Some(folder.clone());
                    }
                    if there {
                        ui.label(RichText::new(songs).size(11.5).color(p.dim));
                    } else {
                        ui.label(RichText::new("Not there just now").size(11.5).color(p.accent)).on_hover_text(format!("{songs}. A drive unplugged? Its songs stay until it's back."));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(folder).size(12.5).color(p.text)).truncate());
                    });
                });
            }
        });
        if let Some(folder) = open {
            reveal(std::path::Path::new(&folder));
        }
        if let Some(folder) = remove {
            crate::folders::remove(&folder);
            self.toast = Some((std::time::Instant::now(), "Folder removed from noobify, and its songs from your playlists. Its files are where they were".into()));
        }
    }

    fn library_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        if f.any(&[Row::Folders, Row::Import, Row::Hidden, Row::NotInterested, Row::Downloads]) {
            card(ui, |ui| self.library_card(ui, ctx, cfg, f));
        }
        if f.any(&[Row::SongCache, Row::CacheFull, Row::ClearCache]) {
            sub(ui, "Storage");
            card(ui, |ui| self.storage_rows(ui, cfg, f));
        }
    }

    fn library_card(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        let p = theme::pal();
        if f.shows(Row::Folders) {
            self.folder_rows(ui, ctx, cfg);
        }
        // Everything from elsewhere through one door (see `importers`): playlists, loved
        // songs and listens from Apple Music, a CSV or an M3U, and Spotify's data export.
        // Apple Music's library file on this PC is only looked for, never read, until asked.
        if f.shows(Row::Import) {
            let e = entry(Row::Import);
            let found = crate::importers::found_library();
            let mut import = None;
            row(ui, e.title, e.about, |ui| {
                if chip_response(ui, "Import\u{2026}", false).on_hover_text(concat!("Pick the file. It is read here and stays on ", crate::os::this_pc!(), ".")).clicked() {
                    import = Some(None);
                }
                if let Some(file) = &found {
                    if chip_response(ui, "Import Apple Music", false).on_hover_text(concat!("Your iTunes or Apple Music library was found on ", crate::os::this_pc!(), ".")).clicked() {
                        import = Some(Some(vec![file.clone()]));
                    }
                }
            });
            if let Some(paths) = import {
                self.import_library(ctx, paths);
            }
        }
        if f.shows(Row::Hidden) {
            let e = entry(Row::Hidden);
            let mut open = false;
            row(ui, e.title, e.about, |ui| {
                open = chip(ui, &format!("{} · Show", cfg.hidden.len()), self.unfolded == Unfolded::Hidden);
            });
            if open {
                self.unfold(Unfolded::Hidden);
            }
            if self.unfolded == Unfolded::Hidden {
                let named: Vec<(String, String)> = cfg.hidden.iter().map(|(id, name)| (id.clone(), if name.trim().is_empty() { "Untitled playlist".to_owned() } else { name.clone() })).collect();
                if let Some(back) = taken_back(ui, "hidden", &named, "Show again") {
                    self.unhide(ctx, back.as_deref());
                }
            }
        }
        if f.shows(Row::NotInterested) {
            let e = entry(Row::NotInterested);
            let passed = dig::passed_shown();
            let mut open = false;
            row(ui, e.title, e.about, |ui| {
                if passed.is_empty() {
                    ui.label(RichText::new("None yet").size(12.0).color(p.dim));
                } else {
                    open = chip(ui, &format!("{} · Show", passed.len()), self.unfolded == Unfolded::Passed);
                }
            });
            if open {
                self.unfold(Unfolded::Passed);
            }
            if self.unfolded == Unfolded::Passed && !passed.is_empty() {
                let names: Vec<(String, String)> = passed.iter().rev().map(|(_, key, label)| (key.clone(), label.clone())).collect();
                if let Some(back) = taken_back(ui, "passed", &names, "Take back") {
                    dig::unpass(back.as_deref());
                }
            }
        }
        if f.shows(Row::Downloads) {
            let folder = youtube::exports();
            let e = entry(Row::Downloads);
            row(ui, e.title, &format!("{} Now: {}.", e.about, folder.display()), |ui| {
                if chip(ui, "Change", false) {
                    let (start, ctx) = (folder.clone(), ctx.clone());
                    crate::pool::spawn(move || {
                        if let Some(picked) = rfd::FileDialog::new().set_directory(&start).pick_folder() {
                            // (Playlist exports too: one folder for every export.)
                            config::update(|c| c.export_to(&picked));
                            ctx.request_repaint();
                        }
                    });
                }
                if chip(ui, "Open", false) {
                    reveal(&folder);
                }
            });
        }
    }

    /// Where the song bank is kept (see `bank_place`): its folder, moving it to another
    /// folder or drive, and back to the default. A drive it was put on that isn't
    /// connected is said here, in so many words.
    fn bank_place_row(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let dir = crate::youtube::bank_dir();
        let moving = crate::bank_place::moving();
        let trouble = crate::bank_place::trouble();
        let said = crate::bank_place::said();
        let about = if moving {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            said
        } else if let Some(why) = &trouble {
            why.clone()
        } else if said.is_empty() {
            format!("Kept in {}.", dir.display())
        } else {
            format!("Kept in {}. {said}", dir.display())
        };
        let custom = crate::bank_place::custom();
        row(ui, entry(Row::SongCache).title, &about, |ui| {
            if moving {
                ui.label(RichText::new("Moving…").size(12.0).color(theme::pal().dim));
                return;
            }
            // (In reading order whichever way the row is laid out.)
            let mut all = vec![("Move…", false)];
            if trouble.is_none() {
                all.push(("Open", false));
            }
            if custom {
                all.push(("Reset to default", false));
            }
            match chips(ui, &all).map(|i| all[i].0) {
                Some("Move…") => {
                    let start = dir.ancestors().find(|d| d.is_dir()).map(|d| d.to_owned()).unwrap_or_default();
                    crate::pool::spawn(move || {
                        let Some(picked) = rfd::FileDialog::new().set_title("Pick where to keep your songs").set_directory(&start).pick_folder() else { return };
                        let _ = crate::bank_place::move_to(&crate::bank_place::nest(&picked));
                        ctx.request_repaint();
                    });
                }
                Some("Open") => reveal(&dir),
                Some(_) => {
                    crate::pool::spawn(move || {
                        let _ = crate::bank_place::move_to(&crate::bank_place::default_dir());
                        ctx.request_repaint();
                    });
                }
                None => {}
            }
        });
    }

    /// The song cache: how big, what goes when it is full, and clearing it.
    fn storage_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        let size = |bytes: u64| if bytes < 1_000_000_000 { format!("{} MB", bytes / 1_000_000) } else { format!("{:.1} GB", bytes as f64 / 1e9) };
        if f.shows(Row::SongCache) {
            self.bank_place_row(ui);
            let held = crate::bank::held();
            let about = format!(
                "{} songs, {}. Saved, liked and most played always stay ({}, {}).{}",
                held.songs,
                size(held.bytes),
                held.kept,
                size(held.kept_bytes),
                match crate::bank::limit_for(cfg.bank_gb, held.bytes) {
                    (room, true) => format!(" {} is nearly full, so it keeps to {} for now.", crate::bank_place::drive_name(&crate::youtube::bank_dir()), size(room)),
                    _ => String::new(),
                }
            );
            row_wide(ui, "How much to keep", &about, |ui| {
                const LIMITS: [u32; 4] = [1, 3, 10, 25];
                let now = LIMITS.iter().position(|gb| *gb == cfg.bank_gb).unwrap_or(usize::MAX);
                if let Some(i) = choice(ui, &["1 GB", "3 GB", "10 GB", "25 GB"], now) {
                    config::update(|c| {
                        c.bank_gb = LIMITS[i];
                        c.bank_set = true;
                    });
                    crate::bank::again();
                }
            });
        }
        if f.shows(Row::CacheFull) {
            let e = entry(Row::CacheFull);
            row_wide(ui, e.title, e.about, |ui| {
                if let Some(i) = choice(ui, &["Make room", "Keep only saved"], cfg.bank_full.min(1) as usize) {
                    config::update(|c| c.bank_full = i as u8);
                    crate::bank::again();
                }
            });
        }
        // Clearing is a row of its own, away from the choices above, and takes two
        // clicks: what was asked for, then "Confirm clear?" (see `clear_step`).
        if f.shows(Row::ClearCache) {
            let waiting = self.settings.clearing;
            let about = match waiting {
                Some(Clear::Songs) => "Clears every kept song except your saved and liked ones.".to_owned(),
                Some(Clear::Covers) => "Clears the saved covers, lyrics and pages.".to_owned(),
                None => format!("Songs from earlier plays, or saved covers, lyrics and pages ({:.0} MB). Saved and liked songs stay.", crate::art::disk_bytes() as f64 / 1e6),
            };
            let mut press = None;
            row_wide(ui, entry(Row::ClearCache).title, &about, |ui| {
                press = match waiting {
                    None => chips(ui, &[("Clear all but saved", false), ("Clear covers & lyrics", false)]).map(|at| Press::Ask(if at == 0 { Clear::Songs } else { Clear::Covers })),
                    Some(_) => chips(ui, &[("Confirm clear?", true), ("Cancel", false)]).map(|at| if at == 0 { Press::Confirm } else { Press::Cancel }),
                };
            });
            if let Some(press) = press {
                let (waiting, clear) = clear_step(waiting, press);
                self.settings.clearing = waiting;
                let said = match clear {
                    // (While a downloaded page's list of songs isn't here, which songs are
                    // saved isn't known, and nothing is cleared: see `bank::saved_for_keeping`.)
                    Some(Clear::Songs) if crate::bank_place::moving() => Some("Nothing cleared: your songs are being moved. Try again once that's done"),
                    Some(Clear::Songs) if !crate::bank_place::ready() => Some("Nothing cleared: the drive your songs are kept on isn't connected"),
                    Some(Clear::Songs) if !crate::bank::saved_known() => Some("Nothing cleared: open your downloaded playlists once, then try again"),
                    Some(Clear::Songs) => {
                        crate::pool::spawn(crate::bank::clear_unsaved);
                        Some("Cleared all but your saved and liked songs")
                    }
                    Some(Clear::Covers) => {
                        crate::art::clear_disk();
                        // (Not the copies of downloaded pages and Liked Songs: they say which songs are saved.)
                        crate::bank::clear_pages(true);
                        let _ = std::fs::remove_dir_all(config::dir().join("lyrics"));
                        Some("Saved covers, lyrics and pages cleared")
                    }
                    None => None,
                };
                if let Some(said) = said {
                    self.toast = Some((std::time::Instant::now(), said.into()));
                }
            }
        }
    }

    fn account_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        // Your name and picture: one row (a search for either shows both).
        if f.any(&[Row::Name, Row::Picture]) {
            sub(ui, "Profile");
            card(ui, |ui| self.profile_row(ui, cfg));
        }
        // What the stats card shows is under "Share stats", shared in parties or not (it
        // is one's own card's too, and the Discord widget's).
        if f.any(&[Row::ShareStats, Row::Showcase, Row::StatsFields, Row::Reactions]) {
            sub(ui, "Listening parties");
            card(ui, |ui| self.party_rows(ui, cfg, f));
        }
    }

    fn connection_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        if f.any(&[Row::Phone, Row::PhoneCopy]) {
            sub(ui, "Your phone");
            card(ui, |ui| {
                if f.shows(Row::Phone) {
                    self.phone_rows(ui, cfg);
                }
                // (Offered once a phone is linked: it copies with the same key.)
                if f.shows(Row::PhoneCopy) && crate::sync::linked() {
                    phone_copy_rows(ui, cfg, &mut self.settings.phone_details);
                }
            });
        }
        if f.any(&[Row::Spotify, Row::SpotifyDevices, Row::Discord, Row::DiscordWidget, Row::SoundCloud]) {
            sub(ui, "Services");
            card(ui, |ui| self.service_rows(ui, cfg, f));
        }
        // Last.fm, folded under "More services" until it is set up or opened; a search
        // that finds it shows it either way.
        if f.shows(Row::LastFm) {
            let configured = !cfg.lastfm_key.is_empty() || !cfg.lastfm_user.is_empty();
            let open = f.searching || more_open(self.settings.more_services, configured);
            if f.searching {
                sub(ui, "More services");
            } else if fold(ui, "More services", "Last.fm", open) {
                self.settings.more_services = Some(!open);
            }
            if open {
                card(ui, |ui| self.lastfm_rows(ui, ctx, cfg));
            }
        }
    }

    /// The phone: linked by a QR code (or a code to type) that carries the key the
    /// library is encrypted with, then kept in step in the background (see `sync`).
    fn phone_rows(&mut self, ui: &mut Ui, cfg: &config::Config) {
        let mut pairing = crate::sync::pairing();
        let status = crate::sync::status();
        let about = match (&pairing, &status.trouble) {
            (None, _) => entry(Row::Phone).about.to_owned(),
            (Some(_), _) if status.busy => "Syncing your library to your phone\u{2026}".to_owned(),
            (Some(_), Some(trouble)) => format!("{trouble}."),
            (Some(_), None) if cfg.sync_at > 0 => format!("Linked, end-to-end encrypted. Last synced {}.", synced_ago(crate::now_secs().saturating_sub(cfg.sync_at))),
            (Some(_), None) => "Linked, end-to-end encrypted. Waiting to sync.".to_owned(),
        };
        let (mut link, mut show, mut now, mut unlink) = (false, false, false, false);
        row(ui, entry(Row::Phone).title, &about, |ui| {
            if pairing.is_some() {
                unlink = chip(ui, "Unlink / New code", self.settings.phone_unlink);
                now = chip(ui, "Sync now", false);
                show = chip(ui, if self.settings.phone_qr { "Hide QR" } else { "Show QR" }, self.settings.phone_qr);
            } else {
                link = chip(ui, "Link Phone (Show QR)", false);
            }
        });
        if link {
            crate::sync::link();
            (self.settings.phone_qr, self.settings.phone_unlink) = (true, false);
            // (The key just made, shown this frame.)
            pairing = crate::sync::pairing();
            ui.ctx().request_repaint();
        }
        if show {
            self.settings.phone_qr = !self.settings.phone_qr;
        }
        if now {
            crate::sync::sync_now();
        }
        if unlink {
            self.settings.phone_unlink = !self.settings.phone_unlink;
        }
        if pairing.is_none() {
            (self.settings.phone_qr, self.settings.phone_unlink) = (false, false);
            return;
        }
        if self.settings.phone_unlink {
            let (mut rotate, mut drop, mut keep) = (false, false, false);
            ui.indent("phone unlink", |ui| {
                row(ui, "Unlink your phone, or get a new code?", "Either removes your library from noobify's server. A new code links your phone again.", |ui| {
                    keep = chip(ui, "Cancel", false);
                    drop = chip(ui, "Unlink", false);
                    rotate = chip(ui, "New code", false);
                });
            });
            if rotate || drop {
                crate::sync::unlink(rotate);
                (self.settings.phone_qr, self.settings.phone_unlink) = (rotate, false);
                // (Never the key just let go of: the new one, or none.)
                pairing = crate::sync::pairing();
                ui.ctx().request_repaint();
            } else if keep {
                self.settings.phone_unlink = false;
            }
        }
        if self.settings.phone_qr
            && let Some((code, text)) = &pairing
        {
            let carded = row_start(ui);
            let mut copy = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                if let Some(qr) = crate::qr::Qr::encode(text) {
                    qr_code(ui, &qr);
                }
                ui.vertical(|ui| {
                    let p = theme::pal();
                    ui.add_space(6.0);
                    ui.label(RichText::new("Scan with noobify on your phone, or type this code:").size(13.0).color(p.dim));
                    ui.add_space(4.0);
                    ui.label(RichText::new(code.as_str()).size(17.0).monospace().color(p.text));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| copy = chip(ui, "Copy code", false));
                    ui.add_space(6.0);
                    ui.label(RichText::new(if cfg.lan_on { PHONE_CODE_COPIES } else { PHONE_CODE }).size(12.0).color(p.dim));
                });
            });
            if copy {
                ui.ctx().copy_text(code.clone());
            }
            row_end(ui, carded);
        }
    }

    /// Your name and picture, on a card of their own (see `profile_card`). (Empty, the
    /// name is Spotify's, or the Windows account's without it.)
    fn profile_row(&mut self, ui: &mut Ui, cfg: &config::Config) {
        let picture = crate::profile::picture();
        let shown = self.profile_name();
        let asked = self.settings.focus == Some(Row::Name);
        let drawn = profile_card(ui, &shown, &cfg.profile_name, picture.as_ref());
        // Asked for from the account menu: in view, and its name ready to type.
        if asked {
            self.settings.focus = None;
            ui.scroll_to_rect(drawn.area.expand(48.0), Some(Align::Center));
            drawn.field.request_focus();
        }
        if let Some(name) = drawn.named {
            config::update(|c| c.profile_name = name);
        }
        if drawn.avatar.clicked() || drawn.change.clicked() {
            self.pick_picture(ui.ctx(), true);
        } else if drawn.remove.is_some_and(|r| r.clicked()) {
            self.pick_picture(ui.ctx(), false);
        }
    }

    /// Listening parties: sharing one's stats with friends in one (see `member_stats`),
    /// and under it the playlist shown on the card and what the card shows (the same
    /// choice as on the Discord widget, so it is made once); then reactions.
    fn party_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        let sharing = cfg.party_stats.on;
        if f.shows(Row::ShareStats) {
            let e = entry(Row::ShareStats);
            row(ui, e.title, e.about, |ui| {
                if switch(ui, sharing) {
                    config::update(|c| c.party_stats.on = !sharing);
                }
            });
        }
        // (Whether or not stats are shared: what the card shows is their own card's too,
        // over the Stats page and in its picture.)
        {
            // One of the listener's own playlists: made here, or theirs on Spotify. Its
            // cover only from the web (one picked here is a file of this PC).
            let own: Vec<&crate::api::Card> = self.playlists.iter().filter(|c| c.id != "liked" && crate::library::takes_drops(c, &self.user)).collect();
            let showcase = |c: &crate::api::Card| crate::member_stats::Showcase { id: c.id.clone(), name: c.name.clone(), art: c.art.clone().filter(|a| a.starts_with("https://")) };
            let now = cfg.party_stats.showcase.clone();
            // (Kept as the library has it now: renamed since, or one made here deleted.
            // One of Spotify's missing may only not be read yet.)
            if let Some(now) = &now {
                let found = self.playlists.iter().find(|c| c.id == now.id).map(showcase);
                let gone = found.is_none() && crate::library::is_own(&now.id) && !crate::library::own_ids().contains(&now.id);
                if gone || found.as_ref().is_some_and(|f| f != now) {
                    config::update(move |c| c.party_stats.showcase = found);
                }
            }
            if f.shows(Row::Showcase) {
                let e = entry(Row::Showcase);
                let mut pick = None;
                ui.indent("showcase", |ui| {
                    row(ui, e.title, e.about, |ui| {
                        let words = now.as_ref().map_or("None", |s| s.name.as_str());
                        let combo = egui::ComboBox::from_id_salt("showcase").selected_text(words).width(170.0).truncate().show_ui(ui, |ui| {
                            if ui.selectable_label(now.is_none(), "None").clicked() {
                                pick = Some(None);
                            }
                            for c in &own {
                                if ui.selectable_label(now.as_ref().is_some_and(|s| s.id == c.id), &c.name).clicked() {
                                    pick = Some(Some(showcase(c)));
                                }
                            }
                        });
                        // A name cut short in the box shows whole on hover. (The room is the
                        // box less its padding and its arrow, as a button lays them out.)
                        let s = ui.spacing();
                        let room = combo.response.rect.width() - 2.0 * s.button_padding.x - s.icon_width - s.icon_spacing;
                        let wide = ui.painter().layout_no_wrap(words.to_owned(), egui::TextStyle::Button.resolve(ui.style()), egui::Color32::PLACEHOLDER).size().x > room + 1.0;
                        crate::views::full_on_hover(ui, combo.response.rect, wide, words);
                    });
                });
                if let Some(pick) = pick {
                    config::update(move |c| c.party_stats.showcase = pick);
                }
            }
            if f.shows(Row::StatsFields) {
                ui.indent("stats fields", |ui| self.stats_fields_row(ui, sharing));
            }
        }
        // (Also under the reaction picker, in a party.)
        if f.shows(Row::Reactions) {
            let e = entry(Row::Reactions);
            let reactions = crate::reactions::shown();
            row(ui, e.title, e.about, |ui| {
                if switch(ui, reactions) {
                    crate::reactions::set_shown(!reactions);
                }
            });
        }
    }

    /// What the stats card shows (`sharing` in parties) and the Discord widget too,
    /// when it is connected: one choice for both.
    fn stats_fields_row(&mut self, ui: &mut Ui, sharing: bool) {
        // (The widget: connected, so the same choice shows there.)
        let widget = crate::discord::available() && crate::discord_link::READY && crate::discord_link::about().1;
        let about = match (sharing, widget) {
            (true, true) => "On your stats card in parties and your Discord widget. Discord follows within ten minutes.",
            (true, false) => entry(Row::StatsFields).about,
            (false, true) => "On your own stats card and your Discord widget. Discord follows within ten minutes.",
            (false, false) => "On your own stats card and its picture, from the Stats page.",
        };
        let mut flip = false;
        row(ui, entry(Row::StatsFields).title, about, |ui| flip = chip(ui, if self.settings.stats_fields { "Done" } else { "Choose\u{2026}" }, self.settings.stats_fields));
        if flip {
            self.settings.stats_fields = !self.settings.stats_fields;
        }
        if self.settings.stats_fields {
            ui.indent("stats fields chips", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    // (The top playlist is only the widget's: the card has the one showcased.)
                    for (item, name) in crate::discord_link::ITEMS.into_iter().filter(|(item, _)| widget || *item != "top_playlist") {
                        let on = crate::discord_link::shown(item);
                        if chip(ui, name, on) {
                            crate::discord_link::show(item, !on);
                        }
                    }
                });
            });
            ui.add_space(8.0);
        }
    }

    /// Spotify, Discord with its widget under it, and SoundCloud.
    fn service_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        if f.shows(Row::Spotify) {
            let about = if self.no_spotify { entry(Row::Spotify).about.to_owned() } else { signed_in(&self.user) };
            let mut out = false;
            row(ui, entry(Row::Spotify).title, &about, |ui| out = chip(ui, if self.no_spotify { "Connect" } else { "Sign out" }, false));
            if out {
                self.sign_out();
            }
        }
        // Spotify's recently played, kept in the stats each time Home is made (see
        // `stats::keep_recent`): only there with Spotify connected (see `present`).
        if f.shows(Row::SpotifyDevices) {
            let e = entry(Row::SpotifyDevices);
            ui.indent("spotify devices", |ui| {
                row(ui, e.title, e.about, |ui| {
                    if switch(ui, cfg.keep_spotify_recent) {
                        config::update(|c| c.keep_spotify_recent = !cfg.keep_spotify_recent);
                    }
                });
            });
        }
        if f.shows(Row::Discord) {
            let linked = crate::discord::LINKED.load(Ordering::Relaxed);
            let about = match (cfg.discord, linked) {
                (false, _) => entry(Row::Discord).about,
                (true, true) => "Connected. Friends can't see it? Discord → Activity Privacy → Share my activity.",
                (true, false) => concat!("Waiting for Discord to open on ", crate::os::this_pc!(), "."),
            };
            let mut pick = None;
            row_wide(ui, entry(Row::Discord).title, about, |ui| pick = segmented(ui, &DISCORD, discord_chip(cfg.discord, cfg.discord_browsing)));
            if let Some(chip) = pick {
                let (on, browsing) = discord_from(chip, cfg.discord_browsing);
                config::update(|c| (c.discord, c.discord_browsing) = (on, browsing));
            }
        }
        // Stats on the Discord profile, only for those who connect it (see
        // `discord_link`): under Discord's own row. (What it shows is chosen under
        // "Share stats", see `party_rows`.)
        if f.shows(Row::DiscordWidget) {
            ui.indent("discord widget", |ui| {
                if f.shows(Row::DiscordWidget) {
                    let (about, connected) = crate::discord_link::about();
                    let mut pressed = false;
                    row(ui, entry(Row::DiscordWidget).title, &about, |ui| pressed = chip(ui, if connected { "Disconnect" } else { "Connect" }, false));
                    match (pressed, connected) {
                        (true, true) => crate::discord_link::disconnect(),
                        (true, false) => crate::discord_link::connect(),
                        _ => {}
                    }
                }
            });
        }
        if f.shows(Row::SoundCloud) {
            let e = entry(Row::SoundCloud);
            let named = !cfg.soundcloud_user.is_empty();
            let (mut sound, mut drawer) = (None, false);
            row(ui, e.title, &soundcloud_about(&cfg.soundcloud_user), |ui| {
                sound = field(ui, "sc-user", &cfg.soundcloud_user, "profile name or link", false);
                if named {
                    drawer = chip(ui, "Private token\u{2026}", self.settings.sc_token);
                }
            });
            if drawer {
                self.settings.sc_token = !self.settings.sc_token;
            }
            // Said what became of it: saved under the name its links have, taken away,
            // or not a profile at all.
            if let Some(text) = sound {
                let said = match youtube::sound_profile(&text) {
                    Some(_) | None if text.is_empty() => {
                        config::update(|c| c.soundcloud_user.clear());
                        "SoundCloud profile removed".to_owned()
                    }
                    Some(name) => {
                        let said = format!("SoundCloud profile saved: {name}");
                        config::update(|c| c.soundcloud_user = name);
                        said
                    }
                    None => "That is not a SoundCloud profile name or link".to_owned(),
                };
                self.toast = Some((std::time::Instant::now(), said));
                (self.sc_asked, self.sc_cards) = (false, Vec::new());
            }
            // For the few with private likes: the token, right under the name it goes with.
            if named && self.settings.sc_token {
                let mut token = None;
                ui.indent("sc token", |ui| {
                    row(ui, "Private token", "For private likes and playlists: the oauth_token cookie from soundcloud.com.", |ui| token = field(ui, "sc-token", &cfg.soundcloud_token, "optional", true));
                });
                if let Some(text) = token {
                    config::update(|c| c.soundcloud_token = text);
                    (self.sc_asked, self.sc_cards) = (false, Vec::new());
                }
            }
        }
    }

    /// Last.fm: always here, so it can be found. Scrobbling needs an API key of the
    /// listener's own, which is set up in the drawer under the row.
    fn lastfm_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let keyed = !cfg.lastfm_key.is_empty() && !cfg.lastfm_secret.is_empty();
        let user = if keyed { crate::lastfm::user() } else { None };
        let about = match (&user, keyed) {
            (Some(name), _) => format!("Sending your plays to {name}."),
            (None, true) => "Sends the songs you play to your Last.fm profile once connected.".to_owned(),
            (None, false) => "Sends your plays to Last.fm. Needs a free API key of your own first.".to_owned(),
        };
        let (mut flip, mut link, mut drawer) = (false, false, false);
        row(ui, entry(Row::LastFm).title, &about, |ui| {
            if user.is_some() {
                flip = switch(ui, cfg.scrobble);
            }
            if keyed {
                link = chip(ui, if user.is_some() { "Disconnect" } else { "Connect" }, false);
            }
            drawer = chip(ui, if keyed { "API keys\u{2026}" } else { "Set up API keys\u{2026}" }, self.settings.lastfm_keys);
        });
        if drawer {
            self.settings.lastfm_keys = !self.settings.lastfm_keys;
        }
        if self.settings.lastfm_keys {
            let (mut key, mut secret) = (None, None);
            ui.indent("lastfm keys", |ui| {
                row(ui, "API key", "From last.fm/api. Also lets autoplay use what Last.fm listeners play alongside a song.", |ui| key = field(ui, "lastfm-key", &cfg.lastfm_key, "API key", false));
                row(ui, "Shared secret", "Needed to send your plays. It comes with the API key.", |ui| secret = field(ui, "lastfm-secret", &cfg.lastfm_secret, "shared secret", true));
            });
            if let Some(text) = key {
                config::update(|c| c.lastfm_key = text);
            }
            if let Some(text) = secret {
                config::update(|c| c.lastfm_secret = text);
            }
        }
        if flip {
            config::update(|c| c.scrobble = !cfg.scrobble);
        }
        match (link, user.is_some()) {
            (true, true) => crate::lastfm::disconnect(),
            (true, false) => {
                // Last.fm's page opens in the browser; the account is picked up
                // here as soon as noobify is approved on it.
                let (tx, wake) = (self.tx.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    let said = match crate::lastfm::start_connect() {
                        Err(e) => e,
                        Ok((page, token)) => {
                            crate::remote::open_url(&page);
                            let mut done = Err("Last.fm was not approved in time. Try Connect again.".to_owned());
                            for _ in 0..40 {
                                std::thread::sleep(std::time::Duration::from_secs(3));
                                if let Ok(name) = crate::lastfm::finish_connect(&token) {
                                    done = Ok(format!("Connected to Last.fm as {name}"));
                                    break;
                                }
                            }
                            done.unwrap_or_else(|e| e)
                        }
                    };
                    let _ = tx.send(crate::Msg::Toast(said));
                    wake.request_repaint();
                });
            }
            _ => {}
        }
    }

    fn shortcut_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        if f.any(&[Row::MediaKeys, Row::Global, Row::AllShortcuts]) {
            card(ui, |ui| self.shortcut_card(ui, cfg, f));
        } else {
            keys::stop_listening();
        }
    }

    fn shortcut_card(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        if f.shows(Row::MediaKeys) {
            let e = entry(Row::MediaKeys);
            row(ui, e.title, e.about, |ui| {
                if switch(ui, cfg.media_keys) {
                    config::update(|c| c.media_keys = !cfg.media_keys);
                    crate::player::hotkeys_changed();
                }
            });
        }
        // The switch on one line; the keys themselves, to pick others, behind "Customize keys…".
        if f.shows(Row::Global) {
            let e = entry(Row::Global);
            let open = cfg.global_keys && self.settings.keys_open;
            // (Folded away, keys another app holds are still said.)
            let taken = if cfg.global_keys && !open { crate::player::TAKEN.lock().unwrap().as_ref().map_or(0, |t| keys::GLOBAL.iter().filter(|g| t.contains(&g.act)).count()) } else { 0 };
            let about = match taken {
                // (macOS, Linux: where they can't work, or only partly, that is said.)
                _ if cfg.global_keys && crate::player::anywhere_note().is_some() => crate::player::anywhere_note().unwrap_or_default().to_owned(),
                0 => e.about.to_owned(),
                1 => "One is taken by another app. Customize keys to pick others.".to_owned(),
                n => format!("{n} are taken by another app. Customize keys to pick others."),
            };
            let mut flip = false;
            row(ui, e.title, &about, |ui| {
                if switch(ui, cfg.global_keys) {
                    keys::stop_listening();
                    config::update(|c| c.global_keys = !cfg.global_keys);
                    crate::player::hotkeys_changed();
                }
                if cfg.global_keys {
                    flip = chip(ui, if open { "Done" } else { "Customize keys\u{2026}" }, open);
                }
            });
            if flip {
                self.settings.keys_open = !open;
            }
            if cfg.global_keys && self.settings.keys_open {
                self.anywhere_keys(ui, cfg);
            } else {
                keys::stop_listening();
            }
        } else {
            keys::stop_listening();
        }
        if f.shows(Row::AllShortcuts) {
            let e = entry(Row::AllShortcuts);
            let mut show = false;
            row(ui, e.title, e.about, |ui| show = chip(ui, "View", false));
            if show {
                self.shortcuts = true;
            }
        }
    }

    /// The version, what is known about a newer one, and what can be done about it;
    /// with what's new and the tour beside it.
    fn version_row(&mut self, ui: &mut Ui, state: &update::State) {
        use update::State;
        enum Do {
            Stay,
            Latest,
            Restart,
            Resume,
            Download,
            Open(String),
            Check,
            News,
            Tour,
            Report(String),
        }
        let installed = update::installed();
        // (Working offline, nothing is looked for: said so, in place of what a look found.)
        let working_offline = crate::net::working_offline();
        let about = if working_offline && matches!(state, State::Unchecked | State::Checking | State::Current | State::Failed(_)) { "Not checked while working offline.".to_owned() } else { state.words() };
        // The chips, in reading order: what the update's state calls for first.
        let mut all: Vec<(&str, bool, Do)> = Vec::new();
        match state {
            State::Ready(m) if update::is_switch(&m.version) => {
                all.push(("Restart to switch", true, Do::Restart));
                if update::chosen_next() {
                    all.push(("Stay on this version", false, Do::Stay));
                }
            }
            State::Ready(_) => all.push(("Restart to update", true, Do::Restart)),
            State::Current if update::pinned_here() => all.push(("Follow the latest", false, Do::Latest)),
            State::Held(_) => all.push(("Update", true, Do::Resume)),
            State::Available(_) if installed => all.push(("Download", true, Do::Download)),
            State::Available(m) if m.page.starts_with("https://") => all.push(("Download page", true, Do::Open(m.page.clone()))),
            State::Blocked(_) => all.push(("Why?", false, Do::Open(update::BLOCKED_HELP.to_owned()))),
            State::NotInstalled(m) => all.push((if update::hosted() { "Download page" } else { "Get it on GitHub" }, true, Do::Open(update::page_of(m)))),
            _ => {}
        }
        let busy = matches!(state, State::Checking | State::Downloading(..));
        if !busy && !working_offline && *state != State::Off {
            all.push((if matches!(state, State::Failed(_) | State::NotInstalled(_)) { "Try again" } else { "Check for updates" }, false, Do::Check));
        }
        // A look that failed can be reported, as a bug report carrying what went wrong.
        if let State::Failed(why) = state
            && !working_offline
        {
            all.push(("Report", false, Do::Report(why.clone())));
        }
        all.push(("What's new", false, Do::News));
        all.push(("Replay tour", false, Do::Tour));
        let shown: Vec<(&str, bool)> = all.iter().map(|(name, lit, _)| (*name, *lit)).collect();
        let mut hit = None;
        row_wide(ui, &format!("noobify v{}", update::label(update::CURRENT)), &about, |ui| hit = chips(ui, &shown));
        // A newer version's notes as the one line that sums them up, never the whole of them.
        if let State::Available(m) | State::Downloading(m, _) | State::Ready(m) | State::Held(m) = state
            && let Some(first) = m.notes.lines().map(str::trim).find(|line| !line.is_empty())
        {
            ui.add(egui::Label::new(RichText::new(format!("In {}: {first}", m.version)).size(11.5).color(theme::pal().dim)).truncate());
        }
        match hit.map(|at| all.swap_remove(at).2) {
            Some(Do::Stay) => update::stay(),
            Some(Do::Latest) => update::latest(),
            Some(Do::Restart) => update::restart(),
            Some(Do::Resume) => update::resume(),
            Some(Do::Download) => update::download_now(),
            Some(Do::Open(page)) => crate::remote::open_url(&page),
            Some(Do::Check) => update::check_now(),
            // (The window that shows after an update, with everything there is to tell.)
            Some(Do::News) => self.news = Some(String::new()),
            Some(Do::Tour) => self.open_tour(),
            Some(Do::Report(why)) => self.open_feedback(Some(&why)),
            None => {}
        }
    }

    fn update_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        let state = update::state();
        if f.any(&[Row::Version, Row::UpdateAuto, Row::Feedback]) {
            // (What is installed is asked about in noobify's own letters: see `theme::trusted`.)
            card(ui, |ui| theme::trusted(ui, |ui| {
                if f.shows(Row::Version) {
                    self.version_row(ui, &state);
                }
                if f.shows(Row::UpdateAuto) {
                    let e = entry(Row::UpdateAuto);
                    let paused = update::auto_paused().filter(|_| cfg.update_auto);
                    row(ui, e.title, paused.as_deref().unwrap_or(e.about), |ui| {
                        // (The switch alone: what the row says is read as ever.)
                        let hit = ui.scope(|ui| {
                            if paused.is_some() {
                                ui.multiply_opacity(0.55);
                            }
                            switch(ui, cfg.update_auto)
                        });
                        if hit.inner {
                            update::set_auto(!cfg.update_auto);
                        }
                    });
                }
                if f.shows(Row::Feedback) {
                    let e = entry(Row::Feedback);
                    let mut open = false;
                    row(ui, e.title, e.about, |ui| open = chips(ui, &[("Send feedback", false)]).is_some());
                    if open {
                        self.open_feedback(None);
                    }
                }
            }));
        }

        // Advanced: folded at the foot of the page until asked for, and in a search
        // open whenever it holds a match.
        if f.searching {
            if f.advanced(false) {
                sub(ui, "Advanced");
            }
        } else {
            let open = self.settings.advanced;
            ui.add_space(12.0);
            if fold(ui, "Advanced", "Audio delay, versions, tokens and files", open) {
                self.settings.advanced = !open;
            }
        }
        if f.advanced(self.settings.advanced) {
            card(ui, |ui| self.advanced_rows(ui, ctx, cfg, f));
        }
    }

    fn advanced_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, f: Filter) {
        let p = theme::pal();
        if f.shows(Row::AudioDelay) {
            let e = entry(Row::AudioDelay);
            row_wide(ui, e.title, e.about, |ui| {
                let mut delay = crate::output::EXTRA_DELAY_MS.load(Ordering::Relaxed);
                let slider = ui.add(egui::Slider::new(&mut delay, -300..=800).step_by(10.0).suffix(" ms"));
                if slider.changed() {
                    crate::output::EXTRA_DELAY_MS.store(delay, Ordering::Relaxed);
                }
                if slider.drag_stopped() || slider.lost_focus() {
                    config::update(|c| c.sound_delay = delay);
                }
            });
        }
        if f.shows(Row::VizUnfocused) {
            let e = entry(Row::VizUnfocused);
            let mut flip = false;
            line(ui, false, e.title, Some(Cost::Small), e.about, None, |ui| flip = switch(ui, self.calm));
            if flip {
                self.calm = !self.calm;
                let on = self.calm;
                config::update(|c| c.calm = on);
            }
        }
        if f.shows(Row::PinTrackInfo) {
            let e = entry(Row::PinTrackInfo);
            row(ui, e.title, e.about, |ui| {
                if switch(ui, cfg.pin_track_info) {
                    let on = !cfg.pin_track_info;
                    crate::views::set_info_pinned(on);
                    config::update(|c| c.pin_track_info = on);
                }
            });
        }
        if f.shows(Row::Experimental) {
            let about = experimental_about(update::experimental(update::CURRENT), update::past_floor());
            row(ui, entry(Row::Experimental).title, &about, |ui| {
                if switch(ui, cfg.update_experimental) {
                    update::set_experimental(!cfg.update_experimental);
                }
            });
        }
        if f.shows(Row::Older) {
            theme::trusted(ui, |ui| versions(ui, ctx));
        }
        if f.shows(Row::OwnSpotify) {
            let mut own = None;
            row(ui, entry(Row::OwnSpotify).title, &format!("Leave empty, or your own Spotify app's Client ID (redirect URI {}).", crate::auth::REDIRECT_URI), |ui| own = field(ui, "own-app", &cfg.own_app_id, "Client ID", false));
            // What isn't a Client ID is said, here and in a toast, not quietly dropped.
            if let Some(text) = own {
                match own_app(&text) {
                    Ok(id) => {
                        self.settings.own_app = None;
                        config::update(|c| c.own_app_id = id);
                    }
                    Err(why) => {
                        self.settings.own_app = Some(why);
                        self.toast = Some((std::time::Instant::now(), why.into()));
                    }
                }
            }
            if let Some(why) = self.settings.own_app {
                ui.label(RichText::new(why).size(11.5).color(p.accent));
            }
        }
        if f.shows(Row::Discogs) {
            let e = entry(Row::Discogs);
            let mut discogs = None;
            row(ui, e.title, e.about, |ui| discogs = field(ui, "discogs-token", &cfg.discogs_token, "optional", true));
            if let Some(text) = discogs {
                config::update(|c| c.discogs_token = text);
            }
        }
        if f.shows(Row::AppData) {
            let e = entry(Row::AppData);
            let data = config::dir();
            row(ui, e.title, e.about, |ui| {
                if chip(ui, "Open", false) {
                    reveal(&data);
                }
            });
        }
    }
}

/// How much is got ready before it is played (see `playfirst`): the three ways, and
/// what the one chosen does.
fn fetching_row(ui: &mut Ui, cfg: &config::Config) {
    use crate::playfirst::Mode;
    let names = Mode::ALL.map(Mode::name);
    let now = Mode::ALL.iter().position(|m| *m == cfg.fetching).unwrap_or(0);
    row_chips(ui, entry(Row::Fetching).title, &format!("{}.", cfg.fetching.hint()), &names, |ui| {
        if let Some(i) = choice_tips(ui, &names, now, |at| format!("{}.", Mode::ALL[at].hint())) {
            config::update(|c| c.fetching = Mode::ALL[i]);
            crate::playfirst::set_mode(Mode::ALL[i]);
        }
    });
}

/// "Work offline": noobify kept off the internet, whatever the network does (see `net`).
/// Turned on during a listening party, it asks first: the party can't go on without it.
/// Turns "Work offline" on or off: kept, and acted on at once. (This switch and the
/// first screen's "Use it offline" both go through here, so they never disagree.)
pub(crate) fn set_work_offline(on: bool) {
    config::update(|c| c.work_offline = on);
    crate::net::work_offline(on);
}

fn work_offline_row(ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
    let asking_id = egui::Id::unique("settings-work-offline-asking");
    let mut asking: bool = ctx.data(|d| d.get_temp(asking_id)).unwrap_or(false);
    let following = crate::along::following().is_some();
    let in_party = following || crate::along::started();
    let mut set = None;
    row(ui, entry(Row::Offline).title, entry(Row::Offline).about, |ui| {
        if switch(ui, cfg.work_offline) {
            if !cfg.work_offline && in_party {
                asking = !asking;
            } else {
                set = Some(!cfg.work_offline);
            }
        }
    });
    if asking && in_party && !cfg.work_offline {
        let p = theme::pal();
        egui::Frame::new().fill(p.hover).corner_radius(6).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let words = if following { "Working offline leaves the listening party you're in." } else { "Working offline ends your listening party for everyone in it." };
            ui.add(egui::Label::new(RichText::new(words).size(12.0).color(p.text)).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if chip(ui, if following { "Leave and work offline" } else { "End it and work offline" }, true) {
                    if following {
                        crate::along::leave();
                    } else {
                        crate::along::end_party();
                    }
                    set = Some(true);
                }
                if chip(ui, "Cancel", false) {
                    asking = false;
                }
            });
        });
    }
    if let Some(on) = set {
        asking = false;
        set_work_offline(on);
    }
    ctx.data_mut(|d| d.insert_temp(asking_id, asking && in_party));
}

/// The list of versions, newest first, with the one running (None) in its place among them.
fn with_running(past: &[update::Past]) -> Vec<Option<&update::Past>> {
    let mut rows: Vec<_> = past.iter().map(Some).collect();
    rows.insert(past.iter().take_while(|one| update::ahead(&one.version)).count(), None);
    rows
}

/// What choosing `version` from the list is called.
fn choosing(version: &str) -> &'static str {
    if update::ahead(version) { "Update" } else { "Revert" }
}

/// "Choose a version": the releases there are to run instead of this one, each with the
/// line its notes sum it up in, opened under the row. One can be picked whatever is being
/// fetched or is ready: that ends with it.
fn versions(ui: &mut Ui, ctx: &egui::Context) {
    use update::Older;
    let p = theme::pal();
    let open_id = egui::Id::unique("settings-older-versions");
    // (`--releases` is a look at the list: it starts open.)
    let mut open = ctx.data(|d| d.get_temp(open_id)).unwrap_or_else(|| crate::args::all().any(|a| a == "--releases"));
    if open && update::older_versions() == Older::Unasked {
        update::look_for_older();
    }
    row(ui, entry(Row::Older).title, entry(Row::Older).about, |ui| {
        if chip(ui, if open { "Close" } else { "Choose a version\u{2026}" }, false) {
            open = !open;
        }
    });
    ctx.data_mut(|d| d.insert_temp(open_id, open));
    // A switch that didn't happen is said here until it does, whether the list is open or
    // not.
    if let Some(failed) = update::back_failed() {
        let mut retry = false;
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(crate::said::short(&failed.why, update::host())).size(12.0).color(p.accent)).wrap());
        });
        ui.horizontal(|ui| retry = chip(ui, "Try again", true));
        if retry {
            update::switch_to(&failed.version);
        }
    }
    if !open {
        return;
    }
    // The version picked, waiting for the listener to say yes to what it means.
    // (`--confirm-back <version>` starts with it asked, for a look.)
    let confirm_id = egui::Id::unique("settings-older-versions-confirm");
    let mut confirm: Option<String> = ctx.data(|d| d.get_temp(confirm_id)).unwrap_or_else(|| crate::args::all().skip_while(|a| a != "--confirm-back").nth(1));
    let mut picked: Option<String> = None;
    let (mut again, mut cancel) = (false, false);
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match update::older_versions() {
            Older::Unasked | Older::Looking => {
                ui.horizontal(|ui| {
                    ui.add(crate::spinner::Spinner::new());
                    ui.label(RichText::new("Looking up the versions\u{2026}").size(12.0).color(p.dim));
                });
            }
            Older::Failed(why) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::said::short(&why, update::host())).size(12.0).color(p.dim));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| again = small_chip(ui, "Try again", false));
                });
            }
            Older::Found(past) => {
                if past.is_empty() {
                    ui.label(RichText::new(format!("There's no other version to choose: noobify goes back as far as {}.", update::FLOOR)).size(12.0).color(p.dim));
                }
                for (i, one) in with_running(&past).into_iter().enumerate() {
                    if i > 0 {
                        ui.add_space(4.0);
                    }
                    let Some(one) = one else {
                        running_row(ui);
                        continue;
                    };
                    // (Each the same height, with a summary or without.)
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)), |ui| {
                        if chip(ui, choosing(&one.version), false) {
                            confirm = Some(one.version.clone());
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(update::label(&one.version)).size(13.0).color(p.text));
                                if !one.date.is_empty() {
                                    ui.label(RichText::new(&one.date).size(11.5).color(p.dim));
                                }
                            });
                            if !one.summary.is_empty() {
                                ui.add(egui::Label::new(RichText::new(&one.summary).size(11.5).color(p.dim)).truncate());
                            }
                        });
                    });
                    if confirm.as_deref() == Some(one.version.as_str()) {
                        egui::Frame::new().fill(p.hover).corner_radius(6).inner_margin(8).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(RichText::new(format!("{} Automatic updates pause while you stay on it.", update::going_back_to(&one.version))).size(12.0).color(p.text)).wrap());
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if chip(ui, &format!("{} to {}", choosing(&one.version), one.version), true) {
                                    picked = Some(one.version.clone());
                                }
                                if chip(ui, "Cancel", false) {
                                    cancel = true;
                                }
                            });
                        });
                    }
                }
            }
        }
    });
    // (`--releases` brings the list into view, over the first frames while the page
    // is still finding its height.)
    let shown_id = egui::Id::unique("settings-older-versions-shown");
    let frames: u32 = ctx.data(|d| d.get_temp(shown_id)).unwrap_or(0);
    if frames < 30 && crate::args::all().any(|a| a == "--releases") {
        ui.scroll_to_cursor(Some(Align::Center));
        ctx.data_mut(|d| d.insert_temp(shown_id, frames + 1));
    }
    if again {
        update::look_for_older();
    }
    if cancel || picked.is_some() {
        confirm = None;
    }
    ctx.data_mut(|d| d.insert_temp(confirm_id, confirm));
    if let Some(one) = picked {
        update::switch_to(&one);
    }
}

/// The version running, in the list of versions: as tall as the others, with no button.
fn running_row(ui: &mut Ui) {
    let p = theme::pal();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(update::label(update::CURRENT)).size(13.0).color(p.text));
            tag_in(ui, "Current", p.accent, p.text);
        });
        ui.label(RichText::new("The version you're running now.").size(11.5).color(p.dim));
    });
}

/// A list of things set aside (id and name), each with a button to take it back, and
/// one for all of them. `Some(Some(id))` for one, `Some(None)` for all.
fn taken_back(ui: &mut Ui, id: &str, items: &[(String, String)], word: &str) -> Option<Option<String>> {
    let p = theme::pal();
    let mut back = None;
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        crate::views::inner_list(ui, egui::ScrollArea::vertical().id_salt(id).max_height(200.0), |ui| {
            for (key, name) in items {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name.chars().take(60).collect::<String>()).size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if small_chip(ui, word, false) {
                            back = Some(Some(key.clone()));
                        }
                    });
                });
            }
        });
        if items.len() > 1 && chip(ui, &format!("{word}: all {}", items.len()), false) {
            back = Some(None);
        }
    });
    back
}

/// What the song copy's row says it is doing, in plain words.
fn phone_copy_state(st: &crate::lan_server::Status) -> String {
    match (&st.trouble, st.on) {
        (Some(trouble), _) => format!("{trouble}."),
        (None, false) => "Starting\u{2026}".to_owned(),
        (None, true) if st.origin_damaged => "On, but no songs are offered: noobify's list of the songs it fetched itself can't be read.".to_owned(),
        (None, true) if st.copying > 0 => format!("On. Copying {} to your phone\u{2026}", plural(st.copying, "song")),
        (None, true) if st.preparing > 0 => format!("On. Getting {} ready\u{2026} {} ready to copy.", plural(st.preparing, "song"), st.songs),
        (None, true) => format!("On. {} ready to copy.", plural(st.songs, "song")),
    }
}

/// Where the phone finds this computer: every home address, the default route's first,
/// then Tailscale's.
fn phone_copy_addresses(st: &crate::lan_server::Status) -> Vec<String> {
    let mut out: Vec<String> = match st.home.as_slice() {
        [] => vec!["No home Wi-Fi found right now.".to_owned()],
        [one] => vec![format!("At home: {one}, port {}", st.port)],
        [first, rest @ ..] => {
            let others: Vec<String> = rest.iter().map(ToString::to_string).collect();
            vec![format!("At home: {first}, port {} (also {})", st.port, others.join(", "))]
        }
    };
    if let Some(ip) = st.tailscale.first() {
        out.push(format!("Away from home, with Tailscale: {ip}, port {}", st.port));
    }
    out
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// Where the rows of making the origin list again were drawn, and whether its button
/// was pressed.
struct Remake {
    #[cfg_attr(not(test), allow(dead_code))]
    words: egui::Rect,
    #[cfg_attr(not(test), allow(dead_code))]
    button: Option<egui::Rect>,
    tapped: bool,
}

/// The origin list can't be read: what making it again can't do, read before its
/// button; no button while it is being made again; why it couldn't be, last time.
fn remake_rows(ui: &mut Ui, remaking: bool, trouble: Option<String>) -> Remake {
    let p = theme::pal();
    let line = |ui: &mut Ui, text: &str, strong: bool| {
        let r = ui.label(RichText::new(text).size(if strong { 13.0 } else { 12.0 }).color(if strong { p.text } else { p.dim })).rect;
        ui.add_space(4.0);
        r
    };
    let words = line(ui, "It is made again from the songs noobify keeps now. Songs it saved and you moved elsewhere earlier can't be told apart then.", false);
    if remaking {
        line(ui, "Making the list again\u{2026}", true);
        return Remake { words, button: None, tapped: false };
    }
    if let Some(trouble) = trouble {
        line(ui, &trouble, true);
    }
    let pressed = ui.with_layout(Layout::left_to_right(Align::Center), |ui| chip_response(ui, "Make the list again", false)).inner;
    ui.add_space(4.0);
    Remake { words, button: Some(pressed.rect), tapped: pressed.clicked() }
}

/// Under the code a phone is linked by: what whoever has it can do.
const PHONE_CODE: &str = "Anyone with this code can read your library. Get a new code if this one got out.";
/// The same, while the phone may copy the listener's own songs too.
const PHONE_CODE_COPIES: &str = "Your phone can also copy your own music files and control what plays here: turn that off below. Anyone with this code can read your library. Get a new code if this one got out.";

/// Whether the linked phone is there: with it on, connected or not.
fn phone_state(connected: bool, name: &str) -> String {
    if connected { format!("Connected to {name}") } else { "Ready for your phone".to_owned() }
}

/// The linked phone copies the listener's own songs from here (see `lan`), and hears and
/// steers what plays (see `companion_live`): on from when it is linked until they turn it
/// off. On, whether it is connected and what there is to copy; where it finds this
/// computer, for when it doesn't, folded away (`details`: opened).
fn phone_copy_rows(ui: &mut Ui, cfg: &config::Config, details: &mut bool) {
    let on = cfg.lan_on;
    let e = entry(Row::PhoneCopy);
    row(ui, e.title, e.about, |ui| {
        if switch(ui, on) {
            config::update(|c| c.lan_on = !on);
            crate::lan_server::apply_soon();
        }
    });
    if !on {
        return;
    }
    let st = crate::lan_server::status();
    let carded = row_start(ui);
    let p = theme::pal();
    let line = |ui: &mut Ui, text: &str, strong: bool| {
        ui.label(RichText::new(text).size(if strong { 13.0 } else { 12.0 }).color(if strong { p.text } else { p.dim }));
        ui.add_space(4.0);
    };
    if st.on {
        let phone = crate::companion_live::session();
        let on = phone.connected();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
            if on {
                ui.painter().circle_filled(dot.center(), 4.0, p.accent);
            } else {
                ui.painter().circle_stroke(dot.center(), 3.5, egui::Stroke::new(1.0, p.dim));
            }
            let font = egui::FontId::new(13.5, theme::bold());
            let words = phone_state(on, &phone.name());
            ui.label(RichText::new(theme::drawable(ui.ctx(), &words, &font)).font(font).color(p.text));
        });
        ui.add_space(4.0);
    }
    line(ui, &phone_copy_state(&st), true);
    if st.on {
        if st.origin_damaged && remake_rows(ui, crate::origin::remaking(), crate::origin::remake_trouble()).tapped {
            // (Once: a tap while it is made again does nothing.)
            crate::origin::start_make_again(crate::lan_index::look_again);
        }
    }
    line(ui, "Your phone finds this computer by itself. If your computer's firewall asks about noobify, allow it on private networks.", false);
    if fold(ui, "Connection details", "For when your phone can't find this computer", *details) {
        *details = !*details;
    }
    if *details {
        ui.add_space(4.0);
        ui.indent("phone details", |ui| {
            if st.on {
                for text in phone_copy_addresses(&st) {
                    line(ui, &text, true);
                }
            }
            line(ui, "On home Wi-Fi, copied songs travel unencrypted; through Tailscale they are encrypted. What you listen to live always is.", false);
        });
    }
    row_end(ui, carded);
    // (The state changes as songs are made ready and copied.)
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_that_leave_the_words_no_room_go_under_them() {
        // A narrow window: always under.
        assert!(stacks(580.0, 0.0));
        // An indented row in a card at full width (the page less its padding): beside.
        assert!(!stacks(620.0, 200.0));
        // Wide, with a small control (a switch): beside.
        assert!(!stacks(900.0, 44.0));
        // Wide, but seven chips taking nearly all of it (the stats row): under, so its
        // words aren't squeezed to a letter a line.
        assert!(stacks(900.0, 780.0));
        // Not yet drawn: beside, measured as it is drawn.
        assert!(!stacks(900.0, 0.0));
    }

    /// Everything there (Spotify connected, Discord open, a wallpaper theme…).
    fn all() -> Has {
        Has { wallpaper: true, media: true, glass: true, hidden: true, spotify: true, discord: true, discord_widget: true, update_auto: true, experimental: true, older: true, lyric_notes: true, tray: true }
    }

    /// While Genius isn't used in a build (`genius::ENABLED`, off for 0.5.5), its notes
    /// are off whatever was saved or is set, and Settings has no row for them, shown
    /// or searched for; with it, the row is there as it was.
    #[test]
    fn lyric_notes_are_off_and_out_of_settings_unless_genius_is_enabled() {
        let enabled = crate::genius::ENABLED;
        crate::genius::set_on(true);
        assert_eq!(crate::genius::on(), enabled, "on with Genius not used");
        crate::genius::set_on(false);
        assert!(!crate::genius::on());
        // The row is there only as the build has it, and the page reads it from the build.
        let has = Has { lyric_notes: enabled, ..all() };
        assert_eq!(present(Row::LyricNotes, &has), enabled);
        for query in ["", "genius", "lyric notes", "annotations"] {
            assert_eq!(Filter::new(query, &has).shows(Row::LyricNotes), enabled, "{query:?}");
            assert!(Filter::new(query, &all()).shows(Row::LyricNotes), "{query:?}: its words still find it where it is there");
        }
        assert!(!present(Row::LyricNotes, &Has::default()));
        let src = include_str!("settings.rs").replace("\r\n", "\n");
        let page = &src[src.find("    fn has(&self, cfg: &config::Config) -> Has {").unwrap()..src.find("    fn settings_body(").unwrap()];
        assert!(page.contains("lyric_notes: crate::genius::ENABLED,"), "the page doesn't read the row from genius::ENABLED");
        // Nothing is asked of Genius without it: its words are not looked for either.
        let lyrics = include_str!("lyrics.rs").replace("\r\n", "\n");
        assert_eq!(lyrics.matches("crate::genius::").count(), 2, "every use of Genius in lyrics.rs is behind ENABLED");
        assert!(lyrics.contains("if crate::genius::ENABLED && plain.is_none() && untimed.is_none()\n        && let Some(lines) = crate::genius::lyrics(&artist, &title)"));
    }

    /// `entry` reads `ROWS` by a row's place, so each must be at its own; and every
    /// tab has rows.
    #[test]
    fn every_row_is_at_its_own_place_and_every_tab_has_some() {
        for (at, e) in ROWS.iter().enumerate() {
            assert_eq!(e.row as usize, at, "{:?}", e.row);
            assert_eq!(entry(e.row).title, e.title);
            assert!(!e.advanced || e.tab == Tab::Updates, "{:?}: Advanced is on the last tab", e.row);
        }
        for tab in Tab::ALL {
            assert!(ROWS.iter().any(|e| e.tab == tab), "{tab:?}");
        }
        assert_eq!(Tab::ALL.map(Tab::name), ["Playback", "Appearance", "Overlay", "Library", "Account", "Connections", "Shortcuts", "Updates"]);
        // One word each, so the rail never cuts one off.
        assert!(Tab::ALL.iter().all(|t| !t.name().contains(' ')));
    }

    /// The glass, the listener's own picture and the song's accent are on Appearance under
    /// the theme's colours, found by the words people use for them; the glass only where
    /// there is glass, the picture only where one shows.
    #[test]
    fn the_glass_rows_are_under_the_themes_colours_and_found_by_their_words() {
        let at = |row: Row| ROWS.iter().position(|e| e.row == row).unwrap();
        // What is behind the tiles under the theme, the glass over it next, then the colours.
        assert_eq!([Row::Backdrop, Row::OwnWallpaper, Row::Wallpaper, Row::Glass, Row::ThemeColors, Row::ColorMotion, Row::PartyMode, Row::SongAccent].map(at), [1, 2, 3, 4, 5, 6, 7, 8].map(|n| at(Row::Theme) + n));
        for (row, queries) in [
            (Row::SongAccent, &["accent", "current song", "dynamic", "album art"][..]),
            (Row::Glass, &["glass", "blur", "frost", "tint", "gloss", "bevel", "grain", "readability guard", "velvet"]),
            (Row::OwnWallpaper, &["wallpaper", "background image", "gif", "video", "loop", "zoom", "pan", "follow window", "beat"]),
            (Row::Backdrop, &["backdrop", "desktop", "clear glass", "custom media", "wallpaper engine"]),
            (Row::ColorMotion, &["rainbow", "breathe", "hue", "spectrum"]),
            (Row::PartyMode, &["party mode", "disco"]),
            (Row::Theme, &["abyss", "nord", "import", "share", "saved"]),
        ] {
            assert_eq!((entry(row).tab, entry(row).advanced), (Tab::Appearance, false));
            for query in queries {
                assert!(matching(query).contains(&row), "{query:?} doesn't find {row:?}: {:?}", matching(query));
            }
        }
        // Clear Glass has glass and no picture; a theme's own background neither. Each shows on
        // whichever theme, and nowhere else.
        let clear = Has { wallpaper: false, media: false, ..all() };
        assert!(present(Row::Glass, &clear) && !present(Row::OwnWallpaper, &clear));
        assert!(!present(Row::Glass, &Has { glass: false, wallpaper: false, media: false, ..all() }));
        for t in theme::LISTED {
            assert_eq!(theme::Behind::ALL.map(|b| b.ground(t).glazed()), [false, true, true, true], "{}", theme::theme(t).name);
        }
    }

    /// The glass has something to put back whenever any of it is set, the guard alone too,
    /// and putting it back puts all of it back.
    #[test]
    fn reset_is_there_for_the_guard_as_for_the_sliders() {
        use crate::surface::Surface;
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let run = |set: &mut Surface, click: Option<egui::Pos2>| {
            let mut at = None;
            for step in 0..if click.is_some() { 3 } else { 2 } {
                let mut raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 300.0))), ..Default::default() };
                if let Some(pos) = click {
                    raw.events.push(egui::Event::PointerMoved(pos));
                    if step > 0 {
                        raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: step == 1, modifiers: Default::default() });
                    }
                }
                let mut out = ctx.run_ui(raw, |ui| glass_rows::glass_tray(ui, crate::surface::DESKTOP, true, set));
                out.textures_delta.clear();
                at = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Reset" => Some(t.pos + t.galley.size() / 2.0),
                    _ => None,
                });
            }
            at
        };
        assert_eq!(run(&mut Surface::default(), None), None, "nothing is set, so nothing to put back");
        for set in [Surface { guard: Some(false), ..Default::default() }, Surface { gloss: Some(3), ..Default::default() }, Surface { tint: Some(9), guard: Some(false), ..Default::default() }] {
            let mut now = set;
            let at = run(&mut now, None).unwrap_or_else(|| panic!("no Reset with {set:?}"));
            assert_eq!(now, set);
            run(&mut now, Some(at));
            assert_eq!(now, Surface::default(), "from {set:?}");
        }
    }

    /// Typing a colour's hex gives nothing back key by key, whatever it is on the way, nor for
    /// one left unfinished; a whole one is given once, as it is left.
    #[test]
    fn a_hex_half_typed_is_no_colour() {
        let now = [0x10, 0x20, 0x30];
        let typed = |text: &str| {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            let step = |events: Vec<egui::Event>| {
                let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 60.0))), events, ..Default::default() };
                let mut got = None;
                let mut out = ctx.run_ui(raw, |ui| got = hex_field(ui, "Text", now));
                out.textures_delta.clear();
                got
            };
            let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            step(vec![]);
            let mut on_the_way = vec![step(vec![key(egui::Key::Tab, Default::default())]), step(vec![key(egui::Key::A, egui::Modifiers::COMMAND)])];
            on_the_way.extend(text.chars().map(|c| step(vec![egui::Event::Text(c.into())])));
            assert!(on_the_way.iter().all(|c| c.is_none()), "{text:?} gave a colour before it was left");
            let left = step(vec![key(egui::Key::Enter, Default::default())]);
            assert_eq!(step(vec![]), None, "{text:?} given twice");
            left
        };
        assert_eq!(typed("#c200ff"), Some([0xc2, 0, 0xff]));
        assert_eq!(typed("C200FF"), Some([0xc2, 0, 0xff]));
        for part in ["#", "#c", "#c200f", "c200f", "#c200fg", "zzzzzz", "#102030"] {
            assert_eq!(typed(part), None, "{part:?}");
        }
    }

    /// Flow shuffle sits on Playback right under Crossfade style, found by the words
    /// people use for it.
    #[test]
    fn flow_shuffle_is_under_crossfade_style_and_found_by_its_words() {
        assert_eq!((entry(Row::FlowShuffle).tab, entry(Row::FlowShuffle).title), (Tab::Playback, "Flow shuffle"));
        let at = |row: Row| ROWS.iter().position(|e| e.row == row).unwrap();
        assert_eq!(at(Row::FlowShuffle), at(Row::CrossfadeStyle) + 1);
        for query in ["flow", "shuffle", "bpm", "key", "auto", "dj", "mix", "Flow shuffle"] {
            assert!(matching(query).contains(&Row::FlowShuffle), "{query:?} doesn't find Flow shuffle: {:?}", matching(query));
        }
    }

    /// A strip of choices goes onto another line only when it has to, none left out.
    #[test]
    fn choices_go_on_another_line_only_where_there_is_no_room() {
        assert_eq!(lines_of(&[50.0, 60.0, 70.0], 180.0), [0..3]);
        assert_eq!(lines_of(&[50.0, 60.0, 70.0], 170.0), [0..2, 2..3]);
        assert_eq!(lines_of(&[50.0, 60.0, 70.0], 10.0), [0..1, 1..2, 2..3]);
    }

    /// Crossfade style sits on Playback right under Crossfade, found by the words people
    /// use for a blend, with Fade, Bass Swap, Overlap and Rise in the player's order.
    #[test]
    fn crossfade_style_is_under_crossfade_and_found_by_mix_words() {
        use crate::transitions::TransitionMode;
        assert_eq!((entry(Row::CrossfadeStyle).tab, entry(Row::CrossfadeStyle).advanced), (Tab::Playback, false));
        let at = |row: Row| ROWS.iter().position(|e| e.row == row).unwrap();
        assert_eq!(at(Row::CrossfadeStyle), at(Row::Crossfade) + 1);
        for query in ["crossfade", "transition", "mix", "fade", "bass swap", "overlap", "rise", "dj", "Transition", "style", "auto", "automix", "beat", "bpm", "tempo"] {
            assert!(matching(query).contains(&Row::CrossfadeStyle), "{query:?} doesn't find Crossfade style: {:?}", matching(query));
        }
        for query in ["mix", "transition"] {
            let found = Filter::new(query, &all());
            assert!(found.searching && found.shows(Row::CrossfadeStyle) && found.in_tab(Tab::Playback), "{query:?}");
        }
        assert_eq!(CROSSFADE_STYLES, crate::player::CROSSFADE_MODES.map(TransitionMode::name));
        for (i, mode) in crate::player::CROSSFADE_MODES.into_iter().enumerate() {
            assert_eq!(crossfade_style_chip(mode), i);
            assert!(crossfade_style_about(mode, true).ends_with("A playlist with Mix on keeps its own."));
        }
        assert_eq!(crossfade_style_chip(TransitionMode::HardCut), 0);
        assert!(crossfade_style_about(TransitionMode::Rise, false).starts_with("Applies once Crossfade is above 0 s."));
        assert_ne!(crossfade_style_about(TransitionMode::Rise, true), crossfade_style_about(TransitionMode::Fade, true));
    }

    /// Where the approved map puts the rows that moved.
    #[test]
    fn the_rows_that_moved_are_on_their_new_tabs() {
        let on = |row: Row| (entry(row).tab, entry(row).advanced);
        assert_eq!(on(Row::Videos), (Tab::Playback, false));
        assert_eq!(on(Row::VideoAudio), (Tab::Playback, false));
        assert_eq!(on(Row::Skips), (Tab::Playback, false));
        assert_eq!(on(Row::Offline), (Tab::Playback, false));
        assert_eq!(on(Row::Fetching), (Tab::Playback, false));
        for viz in [Row::VizStyle, Row::VizAcross, Row::VizBar, Row::VizColors, Row::LowPower] {
            assert_eq!(on(viz), (Tab::Appearance, false));
        }
        assert_eq!(on(Row::Import), (Tab::Library, false));
        assert_eq!(on(Row::Reactions), (Tab::Account, false));
        assert_eq!(on(Row::LastFm), (Tab::Connections, false));
        assert_eq!(on(Row::MediaKeys), (Tab::Shortcuts, false));
        for deep in [Row::AudioDelay, Row::VizUnfocused, Row::PinTrackInfo, Row::Experimental, Row::Older, Row::OwnSpotify, Row::Discogs, Row::AppData] {
            assert_eq!(on(deep), (Tab::Updates, true));
        }
    }

    /// Crossfade sits on Playback right after normalization, found by its own name and
    /// by the words people use for it; its slider says Off at 0, else the seconds.
    #[test]
    fn crossfade_is_found_on_playback_after_normalization() {
        assert_eq!((entry(Row::Crossfade).tab, entry(Row::Crossfade).advanced), (Tab::Playback, false));
        let at = |row: Row| ROWS.iter().position(|e| e.row == row).unwrap();
        assert_eq!(at(Row::Crossfade), at(Row::Normalize) + 1);
        for query in ["crossfade", "Crossfade", "fade", "blend", "transition", "overlap", "repeat"] {
            assert!(matching(query).contains(&Row::Crossfade), "{query:?} doesn't find Crossfade: {:?}", matching(query));
        }
        let found = Filter::new("crossfade", &all());
        assert!(found.searching && found.shows(Row::Crossfade) && found.in_tab(Tab::Playback));
        assert_eq!(crossfade_label(0), "Off");
        assert_eq!(crossfade_label(1), "1 s");
        assert_eq!(crossfade_label(12), "12 s");
    }

    #[test]
    fn a_search_finds_rows_by_name_words_and_hidden_words() {
        let finds = |query: &str, row: Row| assert!(matching(query).contains(&row), "{query:?} finds {row:?}: {:?}", matching(query));
        // By name and by its words, in any case, on any tab.
        finds("autoplay", Row::Autoplay);
        finds("THEME", Row::Theme);
        finds("frosted glass", Row::Backdrop);
        finds("loudness", Row::Normalize);
        // By words that are never shown.
        finds("bluetooth", Row::AudioDelay);
        finds("latency", Row::AudioDelay);
        for words in ["cache", "disk", "storage"] {
            finds(words, Row::SongCache);
            finds(words, Row::ClearCache);
        }
        for words in ["hotkey", "keybind", "Keybinds"] {
            finds(words, Row::Global);
        }
        for words in ["export", "itunes", "apple", "csv", "m3u", "spotify", "spotify zip"] {
            finds(words, Row::Import);
        }
        finds("offline", Row::Offline);
        finds("preload", Row::Fetching);
        finds("play-only", Row::Fetching);
        finds("discord", Row::Discord);
        finds("rpc", Row::Discord);
        finds("scrobble", Row::LastFm);
        finds("api key", Row::LastFm);
        finds("rollback", Row::Older);
        for words in ["forgive", "cooled down", "taste"] {
            finds(words, Row::Skips);
        }
        // Every word must be there; what nothing has finds nothing.
        assert_eq!(matching("audio delay"), [Row::AudioDelay]);
        assert!(matching("bluetooth theme").is_empty());
        assert!(matching("zzzz").is_empty());
        // Nothing typed (or only spaces) is no search: every row.
        assert_eq!(matching("").len(), ROWS.len());
        assert_eq!(matching("   ").len(), ROWS.len());
    }

    /// The page is spelled the American way; the British spellings still find their rows.
    #[test]
    fn both_spellings_find_the_equalizer_the_visualizers_and_the_colors() {
        for (us, uk, row) in [("equalizer", "equaliser", Row::Equalizer), ("visualizer", "visualiser", Row::VizStyle), ("colors", "colours", Row::VizColors), ("customize", "customise", Row::Global), ("normalization", "normalisation", Row::Normalize)] {
            assert!(matching(us).contains(&row), "{us}");
            assert!(matching(uk).contains(&row), "{uk}");
        }
        // Every visualizer row, by either.
        for viz in [Row::VizStyle, Row::VizAcross, Row::VizBar, Row::VizColors, Row::VizUnfocused] {
            assert!(matching("visualiser").contains(&viz) && matching("visualizer").contains(&viz), "{viz:?}");
        }
        for e in &ROWS {
            let shown = format!("{} {}", e.title, e.about).to_lowercase();
            for uk in ["isualiser", "qualiser", "colour", "ustomise", "ormalis"] {
                assert!(!shown.contains(uk), "{:?} shows a British spelling: {shown}", e.row);
            }
        }
    }

    /// A held-back visualizer look is not found by searching for its name.
    #[test]
    fn held_back_looks_are_not_found_by_search() {
        assert!(!matching("harmonic phase").contains(&Row::VizStyle));
        assert!(matching("liquid horizon").contains(&Row::VizStyle));
    }

    /// The phone's song copy: off, the row offers it and says nothing of the network;
    /// on, that the firewall may ask, whether the phone is there, and, once unfolded,
    /// where it finds this computer.
    /// (Linking a phone turns it on: the words beside the code say so.)
    #[test]
    fn the_song_copy_is_offered_off_and_says_where_when_on() {
        use crate::stats_card::probe;
        let says_at = |cfg: &config::Config, mut open: bool| {
            let mut probe = crate::ui_probe::Probe::new(1.0);
            let (_, out) = probe.frame(Vec::new(), |ui| phone_copy_rows(ui, cfg, &mut open));
            probe::texts(&out.shapes).into_iter().map(|t| t.text).collect::<Vec<_>>().join(" | ")
        };
        let says = |cfg: &config::Config| says_at(cfg, false);
        let off = says(&config::Config::default());
        assert!(off.contains("Copy songs and listen on your phone") && off.contains("play or control") && off.contains("your own music files"), "{off}");
        assert!(!off.contains("port") && !off.contains("firewall"), "off: {off}");
        let st = crate::lan_server::Status { on: true, port: 47823, home: vec!["192.168.1.20".parse().unwrap()], tailscale: vec!["100.101.102.103".parse().unwrap()], songs: 12, ..Default::default() };
        assert_eq!(phone_copy_state(&st), "On. 12 songs ready to copy.");
        assert_eq!(phone_copy_state(&crate::lan_server::Status { copying: 1, ..st.clone() }), "On. Copying 1 song to your phone\u{2026}");
        assert_eq!(phone_copy_state(&crate::lan_server::Status { preparing: 3, ..st.clone() }), "On. Getting 3 songs ready\u{2026} 12 ready to copy.");
        assert_eq!(phone_copy_state(&crate::lan_server::Status { on: false, trouble: Some("Couldn't start: in use".into()), ..Default::default() }), "Couldn't start: in use.");
        let several = crate::lan_server::Status { home: vec!["192.168.1.20".parse().unwrap(), "10.0.0.5".parse().unwrap()], ..st.clone() };
        assert_eq!(phone_copy_addresses(&several), ["At home: 192.168.1.20, port 47823 (also 10.0.0.5)", "Away from home, with Tailscale: 100.101.102.103, port 47823"]);
        assert!(phone_copy_state(&crate::lan_server::Status { origin_damaged: true, ..st.clone() }).contains("can't be read"));
        assert!(PHONE_CODE_COPIES.contains("own music files") && PHONE_CODE_COPIES.contains("turn that off") && PHONE_CODE_COPIES.ends_with(PHONE_CODE));
        let on = says(&config::Config { lan_on: true, ..Default::default() });
        assert!(on.contains("firewall") && on.contains("Connection details") && !on.contains("unencrypted"), "{on}");
        assert!(says_at(&config::Config { lan_on: true, ..Default::default() }, true).contains("unencrypted"));
        assert_eq!((phone_state(true, "Mia's iPhone"), phone_state(true, "your phone"), phone_state(false, "Mia's iPhone")), ("Connected to Mia's iPhone".into(), "Connected to your phone".into(), "Ready for your phone".into()));
    }

    /// A row's words are one short line: 15 words at most (the rule the long ones broke).
    #[test]
    fn every_rows_words_are_a_short_line() {
        for e in &ROWS {
            let words = e.about.split_whitespace().count();
            assert!(words <= 15, "{:?} says {words} words: {}", e.row, e.about);
        }
        for (on_one, past) in [(true, true), (true, false), (false, false)] {
            assert!(experimental_about(on_one, past).split_whitespace().count() <= 16);
        }
        // (Trivia about how the cache is kept is gone with them.)
        assert!(!ROWS.iter().any(|e| e.about.contains("twentieth") || e.about.contains("6 months") || e.about.contains("catzz") || e.about.contains("Ctrl+T")));
    }

    #[test]
    fn a_search_reaches_into_advanced_whether_it_is_open_or_not() {
        assert!(entry(Row::AudioDelay).advanced);
        let found = Filter::new("bluetooth", &all());
        assert!(found.searching && found.shows(Row::AudioDelay) && found.in_tab(Tab::Updates));
        // Folded (`false`) or open, its match is drawn.
        assert!(found.advanced(false) && found.advanced(true));
        // Only the match, and only its tab.
        assert!(!found.shows(Row::Discogs) && !found.shows(Row::Version));
        assert!(!found.in_tab(Tab::Playback) && !found.nothing());
        // A search that finds nothing under Advanced doesn't draw it, open or not.
        let other = Filter::new("autoplay", &all());
        assert!(!other.advanced(true) && !other.advanced(false));
        // With nothing searched for, every row is drawn and Advanced is as it was left.
        let page = Filter::new("", &all());
        assert!(!page.searching && page.shows(Row::AudioDelay) && page.shown.iter().all(|s| *s));
        assert!(!page.advanced(false) && page.advanced(true));
        // Nothing found is said.
        assert!(Filter::new("zzzz", &all()).nothing());
        assert!(!Filter::new("", &Has::default()).nothing());
    }

    /// Plays from other Spotify devices is there only with Spotify connected, searched
    /// for or not; so are the other rows that depend on something.
    #[test]
    fn plays_from_other_devices_only_show_with_spotify_connected() {
        assert!(present(Row::SpotifyDevices, &Has { spotify: true, ..Default::default() }));
        assert!(!present(Row::SpotifyDevices, &Has { spotify: false, ..all() }));
        let without = Has { spotify: false, ..all() };
        assert!(!Filter::new("", &without).shows(Row::SpotifyDevices));
        assert!(!Filter::new("other spotify devices", &without).shows(Row::SpotifyDevices));
        assert!(Filter::new("other spotify devices", &all()).shows(Row::SpotifyDevices));
        // Spotify's own row is always there, to connect it.
        assert!(present(Row::Spotify, &Has::default()));
        // Last.fm is there with nothing set up at all.
        assert!(present(Row::LastFm, &Has::default()) && Filter::new("", &Has::default()).shows(Row::LastFm));
        let none = Has::default();
        for row in [Row::Wallpaper, Row::OwnWallpaper, Row::Glass, Row::Hidden, Row::Discord, Row::DiscordWidget, Row::UpdateAuto, Row::Experimental, Row::Older, Row::LyricNotes] {
            assert!(!present(row, &none) && present(row, &all()), "{row:?}");
        }
        // What one's stats card shows is always there: it is their own card's, and its
        // picture's, shared in parties or not.
        assert!(present(Row::StatsFields, &none) && present(Row::Showcase, &none));
    }

    /// Two switches as one row of chips: every state of the two is one chip, and a
    /// click on that chip sets the two back as they were.
    #[test]
    fn two_switches_as_one_row_of_chips_keep_every_state() {
        // Autoplay: on/off and its reach (0 same artist, 1 both, 2 new).
        for reach in 0..=2u8 {
            assert_eq!(autoplay_chip(true, reach), 1 + reach as usize);
            assert_eq!(autoplay_from(autoplay_chip(true, reach), 0), (true, reach));
            // Off keeps the reach it had.
            assert_eq!(autoplay_chip(false, reach), 0);
            assert_eq!(autoplay_from(0, reach), (false, reach));
        }
        for chip in 0..AUTOPLAY.len() {
            let (on, reach) = autoplay_from(chip, 1);
            assert_eq!(autoplay_chip(on, reach), chip);
        }
        // (A reach out of range is the last chip, not past the end.)
        assert_eq!(autoplay_chip(true, 9), 3);

        // Lyrics: shown or not, and lit by line (0) or by word (1).
        for words in 0..=1u8 {
            assert_eq!(lyrics_from(lyrics_chip(true, words), 0), (true, words));
            assert_eq!(lyrics_chip(false, words), 0);
            assert_eq!(lyrics_from(0, words), (false, words));
        }
        for chip in 0..LYRICS.len() {
            let (on, words) = lyrics_from(chip, 0);
            assert_eq!(lyrics_chip(on, words), chip);
        }
        assert_eq!((LYRICS[lyrics_chip(true, 0)], LYRICS[lyrics_chip(true, 1)]), ("Line", "Word"));

        // Discord: the status, and "Browsing music" with it.
        for browsing in [false, true] {
            assert_eq!(discord_from(discord_chip(true, browsing), false), (true, browsing));
            assert_eq!(discord_chip(false, browsing), 0);
            assert_eq!(discord_from(0, browsing), (false, browsing));
        }
        for chip in 0..DISCORD.len() {
            let (on, browsing) = discord_from(chip, false);
            assert_eq!(discord_chip(on, browsing), chip);
        }

        // The wallpaper: moving or still, with the beat or without. All four.
        for (moving, beat) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(wallpaper_from(wallpaper_chip(moving, beat)), (moving, beat));
        }
        for chip in 0..WALLPAPER.len() {
            let (moving, beat) = wallpaper_from(chip);
            assert_eq!(wallpaper_chip(moving, beat), chip);
        }
        assert_eq!(WALLPAPER[wallpaper_chip(true, true)], "Moving + beat");
    }

    /// "Confirm clear?" is never left armed for later: a chapter picked on the rail, or
    /// a search that hides its row, forgets what was waiting.
    #[test]
    fn a_clear_waiting_to_be_confirmed_ends_with_its_row_off_screen() {
        let armed = || Page { tab: Tab::Library, clearing: Some(Clear::Songs), ..Default::default() };
        // Its row there: still waiting, on the page or found by a search.
        let mut page = armed();
        page.keep_to(&Filter::new("", &all()));
        assert_eq!(page.clearing, Some(Clear::Songs));
        page.query = "cache".into();
        page.keep_to(&Filter::new("cache", &all()));
        assert_eq!(page.clearing, Some(Clear::Songs));
        // A search that doesn't find it.
        page.keep_to(&Filter::new("autoplay", &all()));
        assert_eq!(page.clearing, None);
        // A chapter picked: nothing waiting, and the search over.
        let mut page = Page { query: "cache".into(), ..armed() };
        page.pick(Tab::Playback);
        assert_eq!((page.tab, page.query.as_str(), page.clearing), (Tab::Playback, "", None));
        // Even its own chapter picked again (out of a search) starts unarmed.
        let mut page = armed();
        page.pick(Tab::Library);
        assert_eq!(page.clearing, None);
        // (The same tells when the keys being waited for are let go: whenever the
        // search leaves their row out.)
        assert!(Filter::new("", &all()).shows(Row::Global) && Filter::new("hotkey", &all()).shows(Row::Global));
        assert!(!Filter::new("cache", &all()).shows(Row::Global));
    }

    /// Every chapter is on one page: with nothing searched for, each has rows drawn;
    /// a search draws only the chapters it finds something in.
    #[test]
    fn every_chapter_is_on_the_page_and_a_search_keeps_to_what_it_finds() {
        let page = Filter::new("", &all());
        assert!(Tab::ALL.iter().all(|t| page.in_tab(*t)));
        // Even with nothing set up, every chapter has rows.
        let bare = Filter::new("", &Has::default());
        assert!(Tab::ALL.iter().all(|t| bare.in_tab(*t)));
        let found = Filter::new("scrobble", &all());
        assert_eq!(Tab::ALL.into_iter().filter(|t| found.in_tab(*t)).collect::<Vec<_>>(), [Tab::Connections]);
        assert!(found.shows(Row::LastFm) && !found.shows(Row::Spotify));
    }

    /// A chapter picked on the rail: the search is cleared, the page goes to it, and it
    /// stays lit on the way there and once there, until the page is scrolled from it.
    #[test]
    fn a_chapter_picked_is_gone_to_and_stays_lit_until_scrolled_from() {
        let mut page = Page { query: "theme".into(), ..Default::default() };
        page.marks = [Some(0.0), Some(600.0), Some(1450.0), Some(1500.0), Some(2200.0), Some(2700.0), Some(3200.0), Some(3600.0)];
        page.pick(Tab::Shortcuts);
        assert_eq!((page.jump, page.query.as_str(), page.tab), (Some(Tab::Shortcuts), "", Tab::Shortcuts));
        // On the way, through other chapters, it is the one lit.
        for offset in [0.0, 400.0, 1200.0, 2400.0, 3000.0] {
            page.scrolled(offset, false);
            assert_eq!(page.tab, Tab::Shortcuts, "{offset}");
        }
        // At rest at the end of the page (where Updates is the last chapter), still it.
        page.scrolled(3100.0, true);
        page.scrolled(3100.0, true);
        page.scrolled(3100.0, true);
        assert_eq!(page.tab, Tab::Shortcuts);
        assert!(page.hold.is_some_and(|h| h.settled == Some(3100.0)));
        // Scrolled from there by the listener: the chapter being read again.
        page.scrolled(1600.0, false);
        assert_eq!((page.tab, page.hold), (Tab::Library, None));
        // Opening the page again forgets where it was going.
        page.pick(Tab::Updates);
        page.opened(3);
        assert_eq!((page.jump, page.hold), (None, None));
    }

    /// The rail lights the chapter whose name is at the top of the page or above it,
    /// and the last chapter at the end of the page.
    #[test]
    fn the_rail_lights_the_chapter_being_read() {
        let marks = [Some(0.0), Some(600.0), Some(1450.0), Some(1500.0), Some(2200.0), Some(2700.0), Some(3200.0), Some(3600.0)];
        assert_eq!(spied(&marks, 0.0, false), Tab::Playback);
        assert_eq!(spied(&marks, 560.0, false), Tab::Appearance);
        assert_eq!(spied(&marks, 599.0, false), Tab::Appearance);
        assert_eq!(spied(&marks, 1400.0, false), Tab::Appearance);
        assert_eq!(spied(&marks, 1460.0, false), Tab::Library);
        assert_eq!(spied(&marks, 3300.0, false), Tab::Shortcuts);
        assert_eq!(spied(&marks, 3300.0, true), Tab::Updates);
        // Chapters not drawn (a search) are never lit.
        let some = [None, None, None, Some(0.0), None, None, Some(400.0), None];
        assert_eq!(spied(&some, 0.0, false), Tab::Library);
        assert_eq!(spied(&some, 0.0, true), Tab::Shortcuts);
        assert_eq!(spied(&[None; 8], 0.0, false), Tab::Playback);
    }

    /// The last chapter too has the room to be gone to, whatever is folded in it.
    #[test]
    fn the_last_chapter_can_be_gone_to() {
        assert_eq!(last_room(600.0, 200.0) + 200.0 + PAGE_END, 600.0);
        assert_eq!(last_room(600.0, 590.0), 0.0);
        assert_eq!(last_room(600.0, 2000.0), 0.0);
    }

    /// The list of versions has the one running in its place, and says of each other which
    /// way it goes.
    #[test]
    fn the_version_running_is_among_the_others() {
        let past = |v: &str| {
            let mut one = update::Past::default();
            one.version = v.into();
            one
        };
        let rows = |all: &[&str]| with_running(&all.iter().map(|v| past(v)).collect::<Vec<_>>()).iter().map(|one| one.map_or("here".to_owned(), |one| format!("{} {}", choosing(&one.version), one.version))).collect::<Vec<_>>();
        assert_eq!(rows(&["99.0.0", "98.0.0-beta.2", "0.5.1", "0.5.0"]), ["Update 99.0.0", "Update 98.0.0-beta.2", "here", "Revert 0.5.1", "Revert 0.5.0"]);
        assert_eq!(rows(&["99.0.0"]), ["Update 99.0.0", "here"]);
        assert_eq!(rows(&["0.5.0"]), ["here", "Revert 0.5.0"]);
        assert_eq!(rows(&[]), ["here"]);
    }

    /// A hold settles only once the page has stopped, and lets go once it moves on.
    #[test]
    fn a_jump_settles_when_the_page_stops_and_ends_when_it_moves() {
        let start = Some(Hold { tab: Tab::Library, settled: None, frames: 0 });
        // Not moving yet on the first frames: still on its way.
        let mut hold = start;
        for _ in 0..3 {
            hold = hold_step(hold, 0.0, 0.0);
            assert!(hold.is_some_and(|h| h.settled.is_none()));
        }
        // Stopped: settled where it is.
        hold = hold_step(hold, 0.0, 0.0);
        assert_eq!(hold.and_then(|h| h.settled), Some(0.0));
        // A hair of movement keeps it; a scroll lets go.
        assert!(hold_step(hold, 0.0, 0.5).is_some());
        assert_eq!(hold_step(hold, 0.0, 40.0), None);
        assert_eq!(hold_step(None, 0.0, 10.0), None);
    }

    #[test]
    fn the_rail_is_as_wide_as_its_widest_name_and_some() {
        for widest in [40.0f32, 77.3, 120.0, 180.5] {
            let w = rail_width(widest);
            assert!(w >= widest + 2.0 * RAIL_PAD && w < widest + 2.0 * RAIL_PAD + 1.0, "{widest}: {w}");
        }
    }

    /// Spotify's row says who is signed in, and only that someone is when Spotify gave
    /// no name: never "Signed in as ."
    #[test]
    fn signed_in_without_a_name_says_only_signed_in() {
        assert_eq!(signed_in("Ana"), "Signed in as Ana.");
        for none in ["", "  "] {
            assert_eq!(signed_in(none), "Signed in.");
        }
        assert!(!signed_in("").contains("as ."));
    }

    /// "More services" (Last.fm) is folded until set up, open once it is, and as left
    /// when opened or closed by hand; a search for it shows it, folded or not.
    #[test]
    fn more_services_opens_by_itself_only_when_set_up() {
        assert!(!more_open(None, false));
        assert!(more_open(None, true));
        assert!(more_open(Some(true), false) && !more_open(Some(false), true));
        assert!(Filter::new("lastfm", &Has::default()).shows(Row::LastFm));
        // Opening the page again forgets a hand-made choice.
        let mut page = Page { more_services: Some(false), ..Default::default() };
        page.opened(1);
        assert_eq!(page.more_services, None);
    }

    /// What the stats card shows, and the playlist on it, are under "Share stats"
    /// whether or not stats are shared in parties: they are one's own card's too (over
    /// the Stats page, and its picture), and were hidden with sharing off.
    #[test]
    fn stats_fields_and_the_showcase_are_there_shared_or_not() {
        for has in [all(), Has::default()] {
            assert!(Filter::new("", &has).shows(Row::StatsFields) && Filter::new("", &has).shows(Row::Showcase));
        }
        let src = include_str!("settings.rs");
        let rows = &src[src.find("fn party_rows(").unwrap()..src.find("fn stats_fields_row(").unwrap()];
        assert!(!rows.contains("if sharing {"), "the card's rows are drawn whatever is shared");
    }

    /// Volume normalization's three segments, in order, each its level, and what it says.
    #[test]
    fn normalization_is_off_normal_or_loud() {
        use config::Level;
        assert_eq!(NORMALIZE, ["Off", "Normal", "Loud"]);
        for (at, level) in [Level::Off, Level::Normal, Level::Loud].into_iter().enumerate() {
            assert_eq!(level_chip(level), at);
            assert_eq!(LEVELS[at], level);
            assert!(normalize_about(level).split_whitespace().count() <= 15);
        }
        assert_eq!(config::Config::default().level(), Level::Normal);
        assert_eq!(NORMALIZE[level_chip(config::Config::default().level())], "Normal");
    }

    /// SoundCloud's row says which profile is saved.
    #[test]
    fn soundcloud_says_which_profile_is_saved() {
        assert_eq!(soundcloud_about(""), entry(Row::SoundCloud).about);
        assert!(soundcloud_about("someone").contains("someone"));
    }

    /// A line of words that wraps never leaves its last word alone.
    #[test]
    fn the_last_two_words_are_held_together() {
        assert_eq!(keep_last_words("When your queue ends, keeps going with songs like the last one."), "When your queue ends, keeps going with songs like the last\u{a0}one.");
        assert_eq!(keep_last_words("Two words"), "Two words");
        assert_eq!(keep_last_words("One"), "One");
        assert_eq!(keep_last_words(""), "");
    }

    #[test]
    fn low_power_is_on_only_with_everything_it_turns_off_off() {
        assert!(low_power(false, true, 3, true));
        assert!(!low_power(true, true, 3, true));
        assert!(!low_power(false, false, 3, true));
        assert!(!low_power(false, true, 1, true));
        assert!(!low_power(false, true, 3, false));
    }

    #[test]
    fn a_client_id_that_isnt_one_is_refused_with_why() {
        let id = "0123456789abcdef0123456789ABCDEF";
        assert_eq!(own_app(id), Ok(id.to_owned()));
        assert_eq!(own_app(&format!("  {id}\n")), Ok(id.to_owned()));
        // Empty goes back to noobify's own app.
        assert_eq!(own_app(""), Ok(String::new()));
        assert_eq!(own_app("   "), Ok(String::new()));
        for bad in ["abc", "0123456789abcdef0123456789ABCDE", "0123456789abcdef0123456789ABCDEFG", "0123456789abcdef0123456789ABCDE!", "https://developer.spotify.com/dashboard"] {
            let why = own_app(bad).unwrap_err();
            assert!(why.contains("Client ID") && why.contains("Nothing was changed"), "{bad}: {why}");
        }
    }

    #[test]
    fn clearing_takes_a_second_click_to_confirm() {
        for what in [Clear::Songs, Clear::Covers] {
            // The first click only asks.
            assert_eq!(clear_step(None, Press::Ask(what)), (Some(what), None));
            // Confirmed, it clears that and nothing is left waiting.
            assert_eq!(clear_step(Some(what), Press::Confirm), (None, Some(what)));
            // Cancelled, nothing is cleared.
            assert_eq!(clear_step(Some(what), Press::Cancel), (None, None));
        }
        // A confirm with nothing asked clears nothing.
        assert_eq!(clear_step(None, Press::Confirm), (None, None));
        assert_eq!(clear_step(None, Press::Cancel), (None, None));
        // Opening the page again forgets what was waiting.
        let mut page = Page { clearing: Some(Clear::Songs), query: "cache".into(), own_app: Some("why"), ..Default::default() };
        page.opened(7);
        assert_eq!((page.clearing, page.query.as_str(), page.own_app, page.visit), (None, "", None, Some(7)));
    }

    /// Whether the folders are there is asked when the page opens, when they change,
    /// and when the answer is old; not every frame.
    #[test]
    fn folders_are_looked_for_again_only_when_due() {
        // (With no folders left, what was asked is forgotten by `folder_rows`, so one
        // added again within the ten seconds is due at once: as `None` is here.)
        let folders = vec!["D:\\Music".to_owned(), "E:\\More".to_owned()];
        let secs = std::time::Duration::from_secs;
        assert!(presence_due(None, &folders));
        assert!(!presence_due(Some((&folders, secs(0))), &folders));
        assert!(!presence_due(Some((&folders, secs(9))), &folders));
        assert!(presence_due(Some((&folders, PRESENCE_AGE)), &folders));
        assert!(presence_due(Some((&folders[..1], secs(0))), &folders));
        // One not asked about yet is taken to be there: no warning before it is known.
        let presence = Presence::default();
        assert!(presence.there("D:\\Music"));
        presence.there.lock().unwrap().insert("D:\\Music".into(), false);
        assert!(!presence.there("D:\\Music"));
    }

    #[test]
    fn the_one_import_row_names_everything_it_takes() {
        let e = entry(Row::Import);
        assert_eq!((e.title, e.tab), ("Import", Tab::Library));
        for takes in ["Apple Music", "Library.xml", "privacy ZIP", "CSV", "M3U", "Spotify ZIP", "drop"] {
            assert!(e.about.contains(takes), "{takes}: {}", e.about);
        }
    }

    /// What turning experimental updates off does names the stable version by
    /// `update::FLOOR`, not by a number written into the words.
    #[test]
    fn experimental_updates_name_the_stable_version_from_the_floor() {
        assert!(experimental_about(true, false).contains(&format!("stable {}", update::FLOOR)));
        assert!(!experimental_about(true, true).contains(update::FLOOR) && !experimental_about(false, false).contains(update::FLOOR));
    }

    #[test]
    fn the_chapters_are_a_rail_from_780_wide_and_pills_under_it() {
        assert!(railed(780.0) && railed(1400.0));
        assert!(!railed(779.0) && !railed(400.0));
    }

    #[test]
    fn the_first_font_is_named_for_what_it_is_on_this_system() {
        // Segoe UI is Windows' own: on macOS and Linux the same slot is the system's font.
        assert_eq!(super::feel_rows::font_names(true), ["Segoe UI", "JetBrains", "Cascadia", "Bahnschrift"]);
        assert_eq!(super::feel_rows::font_names(false), ["System", "JetBrains", "Cascadia", "Bahnschrift"]);
        assert_eq!(super::feel_rows::font_names(cfg!(windows))[0] == "Segoe UI", cfg!(windows));
        // Found by either name, and the moods by theirs.
        assert!(matching("system").contains(&Row::Font) && matching("segoe").contains(&Row::Font));
        for mood in ["dusk", "sakura", "moss", "nord"] {
            assert!(matching(mood).contains(&Row::Theme), "{mood}");
        }
    }

    // ---- The profile card, measured as it is drawn.

    /// The profile card and the card under it, as they were drawn.
    struct Drawn {
        card: egui::Rect,
        area: egui::Rect,
        avatar: egui::Rect,
        field: egui::Rect,
        change: egui::Rect,
        remove: Option<egui::Rect>,
        /// The right edge of the switch on the card under it.
        rail: f32,
    }

    /// The Settings column at the window sizes the page is looked at in, as the app
    /// itself measured it in a test run (its library and queue beside the page):
    /// 1024x680, 1280x800, and the widest it gets.
    const AT_1024: f32 = 391.59375;
    const AT_1280: f32 = 647.59375;
    const WIDEST: f32 = WIDTH;

    /// The profile card in a column `column` wide at `px` pixels a point, with a
    /// picture or without, over a card whose row has a switch (as "Listening parties"
    /// has under it).
    fn profile_drawn(column: f32, px: f32, picture: bool) -> Drawn {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(px);
        let pic = picture.then(|| std::sync::Arc::new(vec![0u8; 16]));
        let mut drawn = None;
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(column);
                    let mut profile = None;
                    let card_rect = card(ui, |ui| profile = Some(profile_card(ui, "demo", "", pic.as_ref())));
                    let mut rail = 0.0;
                    card(ui, |ui| {
                        row(ui, "Share stats", "Friends in a party can right-click you to see your stats card.", |ui| {
                            switch(ui, true);
                            rail = ui.min_rect().right();
                        })
                    });
                    let profile = profile.unwrap();
                    drawn = Some(Drawn { card: card_rect, area: profile.area, avatar: profile.avatar.rect, field: profile.field.rect, change: profile.change.rect, remove: profile.remove.map(|r| r.rect), rail });
                });
            });
            out.textures_delta.clear();
        }
        drawn.unwrap()
    }

    /// Every size, scale and picture state the card is held to.
    fn every_profile() -> Vec<(String, Drawn)> {
        let mut all = Vec::new();
        for column in [AT_1024, AT_1280, WIDEST] {
            for px in [1.0, 1.25, 1.5] {
                for picture in [true, false] {
                    all.push((format!("{column} wide at {px}x, picture {picture}"), profile_drawn(column, px, picture)));
                }
            }
        }
        all
    }

    /// The name's box and the picture's chips are one control height on one line:
    /// before, the box was 21 tall beside chips of 24, a step between them.
    #[test]
    fn the_profile_cards_box_and_chips_are_one_height_on_one_line() {
        for (what, d) in every_profile() {
            for chip in [Some(d.change), d.remove].into_iter().flatten() {
                assert!((d.field.height() - chip.height()).abs() <= 0.5, "{what}: box {} tall, chip {}", d.field.height(), chip.height());
                assert!((d.field.center().y - chip.center().y).abs() <= 0.5, "{what}: box at {}, chip at {}", d.field.center().y, chip.center().y);
            }
            assert!((d.field.height() - CONTROL_HEIGHT).abs() <= 0.5, "{what}: {}", d.field.height());
        }
    }

    /// The picture is in the middle of the card's height, and the card's content has
    /// the same room above it, under it and to its left: before, the picture hung
    /// from the top (8 to 30 from the middle) with 9 above the content and 12 under.
    #[test]
    fn the_profile_cards_picture_is_centred_and_its_padding_even() {
        for (what, d) in every_profile() {
            assert!((d.avatar.center().y - d.card.center().y).abs() <= 1.0, "{what}: picture at {}, card's middle {}", d.avatar.center().y, d.card.center().y);
            assert!((d.avatar.width() - 52.0).abs() <= 0.5 && (d.avatar.height() - 52.0).abs() <= 0.5, "{what}: {:?}", d.avatar.size());
            let content = d.area.union(d.avatar).union(d.field).union(d.change);
            let (above, under, left) = (content.top() - d.card.top(), d.card.bottom() - content.bottom(), content.left() - d.card.left());
            assert!((above - under).abs() <= 1.0, "{what}: {above} above, {under} under");
            assert!((above - left).abs() <= 1.0, "{what}: {above} above, {left} to the left");
        }
    }

    /// The picture's chips end at the card's right edge where the switch of the card
    /// under it ends, as every Settings row's control does: before, they trailed the
    /// name's box, 10 to 235 short of it.
    #[test]
    fn the_profile_cards_chips_end_where_the_controls_below_do() {
        for (what, d) in every_profile() {
            let right = d.remove.unwrap_or(d.change).right().max(d.change.right());
            assert!((right - d.rail).abs() <= 1.0, "{what}: chips end at {right}, the switch below at {}", d.rail);
            assert!(d.field.right() <= d.change.left() - 6.0, "{what}: the box {:?} runs into the chips {:?}", d.field, d.change);
        }
    }

    /// At 1024x680 (and at every size held to) Change and Remove are side by side:
    /// before, Remove went to a line of its own there.
    #[test]
    fn change_and_remove_are_never_split_across_lines() {
        for (what, d) in every_profile() {
            if let Some(remove) = d.remove {
                assert!((remove.top() - d.change.top()).abs() <= 0.5, "{what}: Change at {}, Remove at {}", d.change.top(), remove.top());
                assert!(remove.left() >= d.change.right(), "{what}: {:?} {remove:?}", d.change);
            }
        }
        // In a column too narrow for the box beside them, they go under it together,
        // from where the box starts.
        for px in [1.0, 1.5] {
            let d = profile_drawn(300.0, px, true);
            let remove = d.remove.unwrap();
            assert!(d.change.top() >= d.field.bottom(), "{px}: {:?} {:?}", d.field, d.change);
            assert!((remove.top() - d.change.top()).abs() <= 0.5 && (d.change.left() - d.field.left()).abs() <= 0.5, "{px}: {:?} {remove:?} {:?}", d.change, d.field);
            assert!((d.avatar.center().y - d.card.center().y).abs() <= 1.0, "{px}");
            assert!(remove.right() <= d.rail + 0.5, "{px}: {remove:?} runs past {}", d.rail);
        }
    }

    /// The origin list can't be read: what making it again can't do is above its
    /// button, and there is no button while it is being made again.
    #[test]
    fn the_words_come_before_the_button_that_makes_the_list_again() {
        let ctx = egui::Context::default();
        let mut seen = Vec::new();
        for remaking in [false, true] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(600.0);
                seen.push(remake_rows(ui, remaking, Some("The list couldn't be made again.".into())));
            });
            out.textures_delta.clear();
        }
        let button = seen[0].button.expect("a button");
        assert!(seen[0].words.bottom() <= button.top(), "{:?} {button:?}", seen[0].words);
        assert!(seen[1].button.is_none() && !seen[1].tapped);
    }

    /// The card is laid out by how wide its chips will be before they are drawn: that
    /// is how wide they then are.
    #[test]
    fn a_control_chip_is_as_wide_as_it_is_reckoned() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for label in ["Change", "Remove", "Pick a picture"] {
                let reckoned = control_chip_w(ui, label);
                let drawn = chip_response(ui, label, false).rect;
                assert!((drawn.width() - reckoned).abs() <= 0.5, "{label}: {} drawn, {reckoned} reckoned", drawn.width());
                assert!((drawn.height() - CONTROL_HEIGHT).abs() <= 0.5, "{label}: {}", drawn.height());
            }
        });
        out.textures_delta.clear();
    }

    /// A text box and a chip in a row of Settings are one height, whichever comes
    /// first, in a row with words under its name and in one without.
    #[test]
    fn a_rows_box_and_chip_are_one_height() {
        let ctx = egui::Context::default();
        for about in ["", "Adds your SoundCloud likes and playlists."] {
            let (mut boxed, mut chipped) = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_width(600.0);
                    row(ui, "SoundCloud", about, |ui| {
                        boxed = field_of(ui, "test-row-box", "", "profile name or link", false, CONTROL_HEIGHT).1.rect;
                        chipped = chip_response(ui, "Private token\u{2026}", false).rect;
                    });
                });
                out.textures_delta.clear();
            }
            assert!((boxed.height() - chipped.height()).abs() <= 0.5 && (boxed.center().y - chipped.center().y).abs() <= 0.5, "{about:?}: {boxed:?} {chipped:?}");
        }
    }

    /// A box being typed in is ringed in the accent, its edge and a band outside it;
    /// one that isn't has only its hairline edge.
    #[test]
    fn a_box_being_typed_in_is_ringed_in_the_accent() {
        let ctx = egui::Context::default();
        let accent = theme::pal().accent;
        let (mut boxed, mut focused) = (egui::Rect::NOTHING, false);
        // The accent's strokes around the box, by width.
        let mut rings = Vec::new();
        for frame in 0..6 {
            let at = if boxed.is_finite() { boxed.center() } else { pos2(5.0, 5.0) };
            let mut events = vec![egui::Event::PointerMoved(at)];
            if let Some(pressed) = match frame {
                3 => Some(true),
                4 => Some(false),
                _ => None,
            } {
                events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            }
            let input = egui::RawInput { events, focused: true, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))), time: Some(frame as f64 * 0.05), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.add_space(20.0);
                let resp = field_of(ui, "test-ring", "", "a name", false, CONTROL_HEIGHT).1;
                (boxed, focused) = (resp.rect, resp.has_focus());
            });
            out.textures_delta.clear();
            rings = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.stroke.color == accent || r.stroke.color == accent.gamma_multiply(0.35) => Some((r.rect, r.stroke.width, r.stroke.color)),
                    _ => None,
                })
                .collect();
            if frame == 2 {
                assert!(!focused && rings.is_empty(), "ringed before it is typed in: {rings:?}");
                assert!((boxed.height() - CONTROL_HEIGHT).abs() <= 0.5, "{boxed:?}");
            }
        }
        assert!(focused, "a click in the box doesn't start typing in it");
        assert_eq!(rings.len(), 2, "{rings:?}");
        assert!(rings.iter().any(|(rect, width, colour)| *width == 1.0 && *colour == accent && (rect.width() - boxed.width()).abs() <= 1.0), "{rings:?}");
        // (A band of the accent itself: a soft one stood 2.3:1 off the page beside an
        // edge as strong as a control's.)
        assert!(rings.iter().any(|(rect, width, colour)| *width == 2.0 && *colour == accent && (rect.width() - boxed.width()).abs() <= 1.0), "{rings:?}");
    }

    /// "Edit profile" in the account menu: the Account chapter lit, no search left
    /// over the page, and the name's row the one to bring into view and type in,
    /// through the page's opening (which forgets everything else).
    #[test]
    fn a_row_asked_for_from_elsewhere_is_gone_to_when_the_page_opens() {
        let mut page = Page { query: "cache".into(), ..Default::default() };
        page.aim = Some((Tab::Account, Row::Name));
        page.opened(3);
        assert_eq!(page.aim, Some((Tab::Account, Row::Name)), "kept through the opening");
        page.arrive();
        assert_eq!((page.tab, page.query.as_str(), page.focus, page.aim), (Tab::Account, "", Some(Row::Name), None));
        // (The row is scrolled to where it is drawn, not its chapter's name to the top.)
        assert_eq!(page.jump, None);
        assert!(page.hold.is_some_and(|h| h.tab == Tab::Account), "the chapter stays lit while the page goes there");
        // With nothing asked for, nothing changes.
        let mut page = Page { query: "cache".into(), tab: Tab::Library, ..Default::default() };
        page.arrive();
        assert_eq!((page.tab, page.query.as_str(), page.focus), (Tab::Library, "cache", None));
        // The search over, the profile's rows are there to go to.
        let found = Filter::new("", &all());
        assert!(found.shows(Row::Name) && found.shows(Row::Picture));
    }

    /// What the two chapters are called, and what people call what is on them, find their
    /// rows; and the phone is on Connections, first.
    #[test]
    fn account_and_connections_are_found_by_their_names_and_their_rows_words() {
        let on = |tab: Tab| ROWS.iter().filter(|e| e.tab == tab).map(|e| e.row).collect::<Vec<_>>();
        assert_eq!(on(Tab::Account), [Row::Name, Row::Picture, Row::ShareStats, Row::Showcase, Row::Reactions, Row::StatsFields]);
        assert_eq!(on(Tab::Connections)[..2], [Row::Phone, Row::PhoneCopy]);
        let finds = |query: &str, rows: &[Row]| {
            let found = Filter::new(query, &all());
            assert!(found.searching && rows.iter().all(|r| found.in_tab(entry(*r).tab)), "{query:?} finds nothing");
            for row in rows {
                assert!(found.shows(*row), "{query:?} doesn't find {row:?}: {:?}", matching(query));
            }
        };
        let services = [Row::Spotify, Row::SpotifyDevices, Row::Discord, Row::DiscordWidget, Row::SoundCloud, Row::LastFm];
        finds("connections", &services);
        finds("Connections", &services);
        finds("account", &services);
        finds("account", &[Row::Name, Row::Picture]);
        finds("profile", &[Row::Name, Row::Picture]);
        finds("avatar", &[Row::Picture]);
        finds("pfp", &[Row::Picture]);
        finds("spotify", &[Row::Spotify, Row::SpotifyDevices]);
        // (The profile card is one row for both: a search for either shows it.)
        for query in ["avatar", "pfp", "nickname"] {
            assert!(Filter::new(query, &all()).any(&[Row::Name, Row::Picture]), "{query}");
        }
    }

    // ---- The look's card: its chips, in every theme, colour mode, window and scale ----

    /// A chip (or a box as tall) as drawn: what it says, where, and its clip.
    #[derive(Clone, Debug, PartialEq)]
    struct Pill {
        says: String,
        rect: egui::Rect,
        clip: egui::Rect,
    }

    /// The look's card on its page, as `settings_ui` lays the page out (`columns`,
    /// `page_scroll`), the tile `rest`: the theme at `now` lit, the Theme colors row on
    /// `mode`. The room inside the card its chips are held to, and the card.
    fn look_ui(ui: &mut Ui, rest: egui::Rect, now: usize, mode: usize) -> (egui::Rangef, egui::Rect) {
        let (mut inside, mut drawn) = (egui::Rangef::NOTHING, egui::Rect::NOTHING);
        let (mut code, mut toast) = (String::new(), None);
        let across = columns(rest, rail_wide(ui));
        let area = egui::ScrollArea::vertical().id_salt("look test").auto_shrink([false, false]);
        page_scroll(ui, rest, &across, rest.top() + 56.0, area, Default::default(), |ui, _| {
            drawn = card(ui, |ui| {
                inside = ui.max_rect().x_range();
                let cfg = config::Config { theme: theme::LISTED[now], backdrop: theme::Behind::Media, ..Default::default() };
                studio_rows::theme_controls(ui, &cfg);
                row_chips(ui, entry(Row::Backdrop).title, entry(Row::Backdrop).about, &theme::Behind::NAMES, |ui| {
                    choice(ui, &theme::Behind::NAMES, 0);
                });
                row_chips(ui, entry(Row::ThemeColors).title, entry(Row::ThemeColors).about, &COLOR_MODES, |ui| {
                    choice(ui, &COLOR_MODES, mode);
                });
                let mut colors = theme::ThemeOverrides::none(theme::ColorMode::ALL[mode]);
                match mode {
                    1 => accent_swatches(ui, &mut colors),
                    2 => {
                        App::custom_tray(ui, &cfg, false, &mut colors, &mut code, &mut toast);
                    }
                    _ => {}
                }
                let looks = crate::surface::PRESETS.map(|(name, ..)| name);
                row_chips(ui, entry(Row::Glass).title, entry(Row::Glass).about, &looks, |ui| {
                    choice_tips(ui, &looks, mode, |_| String::new());
                });
                glass_rows::glass_tray(ui, crate::surface::DESKTOP, true, &mut crate::surface::Surface { gloss: Some(3), ..Default::default() });
                row_chips(ui, entry(Row::OwnWallpaper).title, entry(Row::OwnWallpaper).about, &["Change\u{2026}", "Remove"], |ui| {
                    choice(ui, &["Change\u{2026}", "Remove"], 2);
                });
                ui.indent("wallpaper", |ui| {
                    row_chips(ui, entry(Row::Wallpaper).title, entry(Row::Wallpaper).about, &WALLPAPER, |ui| {
                        choice(ui, &WALLPAPER, 0);
                    });
                });
                row_chips(ui, entry(Row::Font).title, "", &feel_rows::font_names(true), |ui| {
                    choice(ui, &feel_rows::font_names(true), 0);
                });
                row_chips(ui, entry(Row::Size).title, entry(Row::Size).about, &crate::scale::NAMES, |ui| {
                    choice(ui, &crate::scale::NAMES, 0);
                });
            });
        });
        (inside, drawn)
    }

    /// One frame of `look_ui` in a window `screen` big: its chips, and the room inside
    /// the card they are held to.
    fn look_frame(ctx: &egui::Context, screen: egui::Vec2, rest: egui::Rect, time: f64, now: usize, mode: usize) -> (Vec<Pill>, egui::Rangef) {
        use crate::stats_card::probe;
        let mut inside = egui::Rangef::NOTHING;
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)), time: Some(time), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| inside = look_ui(ui, rest, now, mode).0);
        out.textures_delta.clear();
        let texts = probe::texts(&out.shapes);
        let pills = probe::leaves(&out.shapes)
            .into_iter()
            .filter_map(|(s, clip)| match s {
                egui::Shape::Rect(r) if r.corner_radius == egui::CornerRadius::from(control_radius()) && (r.rect.height() - CONTROL_HEIGHT).abs() <= 0.6 => {
                    let says = texts.iter().find(|t| r.rect.contains(t.rect.center())).map(|t| t.text.clone()).unwrap_or_default();
                    Some(Pill { says, rect: r.rect, clip })
                }
                _ => None,
            })
            .collect();
        (pills, inside)
    }

    /// The colours of the theme saved as `n`: its own, or for one that takes them from
    /// a picture, Dark's (what is laid out depends on no colour but light or dark).
    fn palette_of(n: u8) -> theme::Palette {
        theme::theme(n).palette.unwrap_or_else(|| theme::theme(1).palette.unwrap())
    }

    /// Every window the look's card is held to: its size in pixels, its scale, and the
    /// tile the page is in (the whole window, or what a library beside it leaves).
    fn look_windows() -> Vec<(String, f32, egui::Vec2, egui::Rect)> {
        let mut all = Vec::new();
        for (w, h) in [(860.0, 600.0), (1024.0, 680.0), (1280.0, 800.0), (1920.0, 1080.0)] {
            for px in [1.0, 1.5] {
                let screen = vec2(w / px, h / px);
                for beside in [0.0, 264.0] {
                    let rest = egui::Rect::from_min_max(pos2(8.0 + beside, 44.0), pos2(screen.x - 8.0, screen.y - 8.0));
                    if rest.width() >= 280.0 {
                        all.push((format!("{w}x{h} at {px}x, {beside} beside"), px, screen, rest));
                    }
                }
            }
        }
        all
    }

    /// What goes wrong with the look's card's chips across every theme (settled, with
    /// its letters hinted and not, and half-way through its fade), colour mode, window
    /// and scale (`every` window, or the two in the middle), in the text font saved as
    /// `font` or in egui's own: from the first frame drawn.
    fn look_faults(font: Option<u8>, every: bool) -> Vec<String> {
        let mut faults = Vec::new();
        for (what, px, screen, rest) in look_windows().into_iter().filter(|w| every || w.0.starts_with("1024x") || w.0.starts_with("1280x")) {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(px);
            if let Some(font) = font {
                ctx.set_fonts(theme::fonts_for(font));
            }
            let mut time = 0.0;
            // The Theme row's button as first drawn, and every other chip's sides by mode.
            let mut theme_was: Option<Vec<Pill>> = None;
            let mut sides_was: std::collections::HashMap<(usize, String), (f32, f32)> = Default::default();
            let mut frames = 0;
            for mode in 0..3 {
                for (now, n) in theme::LISTED.into_iter().enumerate() {
                    let before = palette_of(theme::LISTED[(now + theme::LISTED.len() - 1) % theme::LISTED.len()]);
                    let looks = [(palette_of(n), None), (palette_of(n), Some(palette_of(n).light())), (before.lerp(&palette_of(n), 0.5), None)];
                    for (palette, hinted) in looks {
                        theme::style(&ctx, palette);
                        if let Some(hinted) = hinted {
                            ctx.all_styles_mut(|s| s.visuals.text_options.font_hinting = hinted);
                        }
                        for _ in 0..2 {
                            let (pills, inside) = look_frame(&ctx, screen, rest, time, now, mode);
                            time += 0.25;
                            let at = format!("{what}, {} mode {mode}, frame {frames}", theme::theme(n).name);
                            frames += 1;
                            let names = theme::LISTED.map(|t| theme::theme(t).name);
                            let of_theme: Vec<Pill> = pills.iter().filter(|p| names.contains(&p.says.as_str())).cloned().collect();
                            if of_theme.len() != 1 {
                                faults.push(format!("{at}: {} buttons for the theme", of_theme.len()));
                            }
                            // None past the card's inside, or cut by what it scrolls in.
                            for p in &pills {
                                if p.rect.right() > inside.max + 0.5 || p.rect.left() < inside.min - 0.5 {
                                    faults.push(format!("{at}: {:?} {:?} is outside the card's {inside:?}", p.says, p.rect.x_range()));
                                }
                                if p.rect.right() > p.clip.right() + 0.5 {
                                    faults.push(format!("{at}: {:?} ends at {}, cut at {}", p.says, p.rect.right(), p.clip.right()));
                                }
                            }
                            // Rows of chips one under another: 5.5 points apart at least.
                            for a in &pills {
                                for b in &pills {
                                    let gap = b.rect.top() - a.rect.bottom();
                                    if b.rect.top() > a.rect.top() + 1.0 && gap < 5.5 && gap > -CONTROL_HEIGHT && a.rect.x_range().intersects(b.rect.x_range()) {
                                        faults.push(format!("{at}: {:?} is {gap} under {:?}", b.says, a.says));
                                    }
                                }
                            }
                            // Nothing moves as the theme or the colour mode changes: the
                            // Theme row not at all, the chips under it not sideways.
                            match &theme_was {
                                None => theme_was = Some(of_theme.clone()),
                                Some(was) => {
                                    for (a, b) in was.iter().zip(&of_theme) {
                                        if a.rect != b.rect {
                                            faults.push(format!("{at}: {:?} moved from {:?} to {:?}", a.says, a.rect, b.rect));
                                        }
                                    }
                                }
                            }
                            // (Those in sight: one scrolled out of it isn't drawn.)
                            for p in pills.iter().filter(|p| !p.says.is_empty() && !names.contains(&p.says.as_str())) {
                                let sides = (p.rect.left(), p.rect.right());
                                let was = *sides_was.entry((mode, p.says.clone())).or_insert(sides);
                                if was != sides {
                                    faults.push(format!("{at}: {:?} moved sideways from {was:?} to {sides:?}", p.says));
                                }
                            }
                        }
                    }
                }
            }
        }
        faults
    }

    /// The look's card's chips are whole and still: none past the card's right edge or
    /// cut by the page's scrollbar (the last ones were), from the first frame drawn
    /// (the Theme row was drawn once on one line, 100 points past the card); their rows
    /// apart as its chips are (they were a point apart); and no chip moving as the theme, its fade, its letters' hinting
    /// or the colour mode changes. In the first text font at every window, and in each
    /// of the others (as this PC has them) and egui's own at the two in the middle.
    #[test]
    fn the_looks_chips_are_whole_and_still_in_every_theme_colour_mode_window_and_scale() {
        for (font, every) in [(Some(0), true), (Some(1), false), (Some(2), false), (Some(3), false), (None, false)] {
            let faults = look_faults(font, every);
            assert!(faults.is_empty(), "font {font:?}: {} faults, the first of them:\n{}", faults.len(), faults.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    /// A row of chips is placed by how wide its chips will be, before they are drawn:
    /// beside its words or under them from the first frame, with nothing remembered
    /// from the frame before (so nothing to go stale as the font or the scale changes).
    #[test]
    fn a_row_of_chips_is_placed_from_its_first_frame() {
        for (width, names, under) in [(648.0, &["One", "Two", "Three"][..], false), (648.0, &["A long choice", "Another long choice", "A third long choice", "And a fourth one"][..], true), (500.0, &["One", "Two"][..], true)] {
            for px in [1.0, 1.5] {
                let ctx = egui::Context::default();
                ctx.set_pixels_per_point(px);
                let mut seen = Vec::new();
                for _ in 0..3 {
                    let (mut words, mut chips) = (egui::Rect::NOTHING, Vec::new());
                    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 400.0))), ..Default::default() }, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            let from = ui.cursor().top();
                            row_chips(ui, "A setting", "What it does, in a few words.", names, |ui| {
                                // (As `choice` orders them: backwards from the right edge.)
                                let (beside, room) = (ui.layout().prefer_right_to_left(), ui.available_width());
                                let order: Vec<&str> = if beside { names.iter().rev().copied().collect() } else { names.to_vec() };
                                chips = order.into_iter().map(|n| chip_response(ui, n, false).rect).collect();
                                // (Beside its words, it takes the room it was reckoned to.)
                                assert!(!beside || (room - ui.available_width() - chips_wide(ui, names)).abs() <= 0.5, "{names:?}: {} reckoned, {} taken", chips_wide(ui, names), room - ui.available_width());
                            });
                            words = egui::Rect::from_min_max(pos2(0.0, from), pos2(width, from + 30.0));
                        });
                    });
                    out.textures_delta.clear();
                    seen.push((words, chips));
                }
                let what = format!("{names:?} in {width} at {px}x");
                for (frame, (words, chips)) in seen.iter().enumerate() {
                    assert_eq!(chips.iter().all(|c| c.top() >= words.bottom() - 2.0), under, "{what}, frame {frame}: {chips:?}");
                    assert!(chips.iter().all(|c| c.left() >= -0.5 && c.right() <= width + 0.5), "{what}, frame {frame}: {chips:?}");
                    assert_eq!(*chips, seen[0].1, "{what}: moved at frame {frame}");
                }
            }
        }
    }

    /// The list of themes is opened, gone through and picked from by the keys as by the
    /// pointer: each theme says its name to a screen reader and whether it is the one there
    /// is, is ringed while the keys are on it, and Enter or Space picks it.
    #[test]
    fn a_theme_in_the_list_is_gone_to_with_tab_and_picked_with_enter_or_space() {
        use crate::views::studio::{Pick, theme_menu};
        // (With nothing saved: another test's theme would be first in the list.)
        let _alone = crate::themes::tests::alone();
        let cfg = config::Config { theme: 3, ..Default::default() };
        let names = theme::LISTED.map(|t| theme::theme(t).name);
        for key in [egui::Key::Enter, egui::Key::Space] {
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            let mut time = 0.0;
            let mut frame = |press: Option<egui::Key>| {
                time += 0.1;
                let events = press.map_or_else(Vec::new, |key| [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }).to_vec());
                let input = egui::RawInput { events, focused: true, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 700.0))), time: Some(time), ..Default::default() };
                let mut picked = None;
                let mut out = ctx.run_ui(input, |ui| picked = theme_menu(ui, &cfg));
                out.textures_delta.clear();
                let ringed = out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == egui::Color32::TRANSPARENT && r.stroke.width > 0.0)).count();
                let said = out.platform_output.events.iter().find_map(|e| match e {
                    egui::output::OutputEvent::FocusGained(info) => Some(info.clone()),
                    _ => None,
                });
                (picked, ringed, said)
            };
            frame(None);
            for (at, n) in theme::LISTED.into_iter().enumerate() {
                let said = (0..3).find_map(|_| frame(Some(egui::Key::Tab)).2).unwrap_or_else(|| panic!("{key:?}: Tab went to nothing after {at}"));
                assert_eq!((said.role, said.label.as_deref(), said.selected), (egui::Role::Button, Some(names[at]), Some(n == 3)));
                assert!(frame(None).1 > 0, "{}: the keys are on it and nothing shows it", names[at]);
                assert!(matches!(frame(Some(key)).0, Some(Pick::Theme(p)) if p == n), "{key:?} didn't pick {}", names[at]);
            }
        }
    }

    /// The written-out theme of that name.
    fn named(name: &str) -> theme::Palette {
        theme::THEMES.iter().find(|t| t.name == name).and_then(|t| t.palette).unwrap()
    }

    /// A key pressed with the keys on whatever `draw` draws: `events` after a frame
    /// to settle, Tab to reach it and a frame on it. What `draw` gave back each frame,
    /// what the shortcuts made of the last, and where the keys are then.
    fn keyed<R>(draw: impl FnMut(&mut Ui) -> R, events: Vec<Vec<egui::Event>>) -> (Vec<R>, Vec<crate::keys::Act>, Option<egui::Id>) {
        let ctx = egui::Context::default();
        let mut draw = draw;
        let mut got = Vec::new();
        let mut acts = Vec::new();
        let key = |key: egui::Key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let all: Vec<Vec<egui::Event>> = [vec![], vec![key(egui::Key::Tab)], vec![]].into_iter().chain(events).collect();
        for (n, events) in all.into_iter().enumerate() {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))), time: Some(1.0 + n as f64 * 0.05), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                got.push(draw(ui));
                acts = crate::keys::pressed(ui.ctx());
            });
            out.textures_delta.clear();
        }
        (got, acts, ctx.memory(|m| m.focused()))
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
    }

    /// A segmented control is worked by the keys as a set of radio buttons is: Tab
    /// lands on a choice, ← and → pick the one beside it (and are not the song's
    /// seek while they do), and Space or Enter picks the one the keys are on (and does
    /// not play or pause too). Before,
    /// one click sense covered the track and read the choice from the pointer, so a key
    /// picked nothing (Normalize, Crossfade, Autoplay, Lyrics, Video, Discord could not
    /// be changed from the keyboard).
    #[test]
    fn a_segmented_control_is_worked_by_the_keys() {
        let names = ["Off", "Normal", "Loud"];
        // → from the first: the second picked, and the song not sought on.
        let mut now = 0;
        let (picks, acts, _) = keyed(
            |ui| {
                let pick = segmented(ui, &names, now);
                if let Some(i) = pick {
                    now = i;
                }
                pick
            },
            vec![vec![key(egui::Key::ArrowRight)], vec![]],
        );
        assert_eq!(picks.iter().flatten().copied().collect::<Vec<_>>(), [1], "{picks:?}");
        assert_eq!(now, 1);
        let (_, acts_on, _) = keyed(|ui| segmented(ui, &names, 0), vec![vec![key(egui::Key::ArrowRight)]]);
        assert!(!acts_on.contains(&crate::keys::Act::Ahead5), "→ on a segmented control sought too: {acts_on:?}");
        let _ = acts;
        // ← from the first goes nowhere (no wrapping round to the last).
        let (picks, _, _) = keyed(|ui| segmented(ui, &names, 0), vec![vec![key(egui::Key::ArrowLeft)], vec![]]);
        assert!(picks.iter().all(Option::is_none), "{picks:?}");
        // Space and Enter on the choice the keys are on, when it is not the one picked
        // (here the keys reach "Off" while "Loud" is picked): it is picked, and Space
        // does not play or pause too.
        for k in [egui::Key::Space, egui::Key::Enter] {
            let (picks, acts, _) = keyed(|ui| segmented(ui, &names, 2), vec![vec![key(k)], vec![]]);
            assert_eq!(picks.iter().flatten().copied().collect::<Vec<_>>(), [0], "{k:?}: {picks:?}");
            assert!(!acts.contains(&crate::keys::Act::PlayPause), "{k:?}: {acts:?}");
        }
        // With no control under the keys, Space and → are the song's as ever.
        let (_, acts, on) = keyed(|ui| ui.label("words"), vec![vec![key(egui::Key::Space), key(egui::Key::ArrowRight)]]);
        assert_eq!(on, None);
        assert!(acts.contains(&crate::keys::Act::PlayPause) && acts.contains(&crate::keys::Act::Ahead5), "{acts:?}");
        // On a switch, Space is the switch's, and no key of the song's is read while it
        // has the keys (as with any control: `keys::pressed`).
        let (flips, acts, _) = keyed(|ui| switch(ui, false), vec![vec![key(egui::Key::Space), key(egui::Key::ArrowRight)]]);
        assert!(flips.iter().any(|f| *f), "Space did not flip the switch");
        assert!(acts.is_empty(), "{acts:?}");
    }

    /// The keys go back to the control a window was opened from once it closes: they
    /// were left nowhere, and Tab started again from the top of the page.
    #[test]
    fn closing_a_window_gives_the_keys_back_to_what_opened_it() {
        let open = std::cell::Cell::new(false);
        let opener = std::cell::Cell::new(egui::Id::NULL);
        let mut was_open = false;
        let (_, _, on) = keyed(
            |ui| {
                let b = ui.button("Open");
                opener.set(b.id);
                if b.clicked() {
                    open.set(!was_open);
                }
                if open.get() {
                    let shown = crate::views::centered_modal_for_tests(ui.ctx(), "probe window", |ui| ui.button("Inside"));
                    if shown.should_close() {
                        open.set(false);
                    }
                }
                was_open = open.get();
                crate::views::give_back_focus(ui.ctx());
            },
            // Enter opens it; Tab into it; Escape closes it.
            vec![vec![key(egui::Key::Enter)], vec![], vec![key(egui::Key::Tab)], vec![], vec![key(egui::Key::Escape)], vec![], vec![]],
        );
        assert!(!open.get(), "the window did not close");
        assert_eq!(on, Some(opener.get()), "the keys were not given back to the button it was opened from");
    }

    /// No control moves, nor moves what is beside it, as it is pointed at, pressed or
    /// given the keys: a Settings chip came out 2 px narrower in each of those (a 1 px
    /// edge put back over egui's own, which is none at rest), so in a row laid out from
    /// the right every chip to its left jumped 2 px sideways, at every scale.
    #[test]
    fn no_control_moves_on_hover_press_or_focus() {
        use crate::ui_probe::{Probe, states};
        type Draw = fn(&mut Ui) -> Vec<egui::Rect>;
        fn pill(ui: &mut Ui, words: &str, on: bool) -> egui::Rect {
            crate::views::pill_enabled(ui, words, on, true, "", "").rect
        }
        let families: [(&str, Draw); 11] = [
            ("Settings chip", |ui| vec![chip_response(ui, "Normal", false).rect, chip_response(ui, "Quiet", true).rect, chip_response(ui, "Loud", false).rect]),
            ("Settings chip, lit", |ui| vec![chip_response(ui, "Normal", true).rect, chip_response(ui, "Quiet", false).rect, chip_response(ui, "Loud", false).rect]),
            ("small chip", |ui| vec![small_chip_response(ui, "Songs", false).rect, small_chip_response(ui, "Albums", true).rect, small_chip_response(ui, "Artists", false).rect]),
            ("button", |ui| vec![ui.button("Open").rect, ui.button("Save").rect, ui.button("Close").rect]),
            ("pill", |ui| vec![pill(ui, "Play", true), pill(ui, "Shuffle", false), pill(ui, "More", false)]),
            ("pill, off", |ui| vec![pill(ui, "Shuffle", false), pill(ui, "Play", true), pill(ui, "More", false)]),
            ("segmented", |ui| vec![ui.scope(|ui| segmented(ui, &["Off", "Normal", "Loud"], 1)).response.rect, chip_response(ui, "Beside", false).rect]),
            ("switch", |ui| vec![ui.scope(|ui| switch(ui, false)).response.rect, chip_response(ui, "Beside", false).rect]),
            ("theme list", |ui| vec![studio_rows::theme_button(ui, "Abyss", theme::theme(11).swatch).rect, chip_response(ui, "Import\u{2026}", false).rect]),
            ("combo box", |ui| {
                let mut at = 0usize;
                let combo = egui::ComboBox::from_id_salt("probe combo").selected_text("Speakers").show_ui(ui, |ui| ui.selectable_value(&mut at, 1, "Headphones")).response;
                vec![combo.rect, ui.button("Test").rect]
            }),
            ("player bar control", |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(72.0, 32.0), Sense::hover());
                let a = crate::views::ctl_at(ui, egui::Rect::from_min_size(rect.right_top() - vec2(32.0, 0.0), vec2(32.0, 32.0)), "probe a", "\u{f04b}", 16.0, theme::pal().dim, "");
                let b = crate::views::ctl_at(ui, egui::Rect::from_min_size(rect.min, vec2(32.0, 32.0)), "probe b", "\u{f04e}", 16.0, theme::pal().dim, "");
                vec![a.rect, b.rect]
            }),
        ];
        let mut moved = Vec::new();
        for px in [1.0, 1.25, 1.5, 1.75] {
            for name in ["Dark", "Light"] {
                let palette = named(name);
                let _lent = theme::lend(palette);
                for (family, draw) in families {
                    let mut probe = Probe::new(px);
                    theme::style(&probe.ctx, palette);
                    probe.no_tooltips();
                    // A row of Settings: laid out from the right edge, the first drawn rightmost.
                    let seen = states(&mut probe, 0, |ui| {
                        ui.allocate_ui_with_layout(vec2(600.0, 40.0), Layout::right_to_left(Align::Center), |ui| draw(ui)).inner
                    });
                    let rest = &seen[0];
                    for s in &seen[1..] {
                        for (i, (a, b)) in rest.rects.iter().zip(&s.rects).enumerate() {
                            let d = (b.min - a.min).abs().max_elem().max((b.max - a.max).abs().max_elem());
                            if d > 0.001 {
                                moved.push(format!("{family} at {px}x in {name}, {:?}: control {i} ({}) moved {:+.2} px wide, {:+.2} px across ({a:?} -> {b:?})", s.state, if i == 0 { "the one in that state" } else { "beside it" }, b.width() - a.width(), b.min.x - a.min.x));
                            }
                        }
                    }
                }
            }
        }
        assert!(moved.is_empty(), "{} moved:\n{}", moved.len(), moved.join("\n"));
    }
}
