//! What the listener has set over the theme, said in one line with the way back; the corners,
//! spacing and borders (see `feel`) in plain words; and the font (see `fonts`).

use super::*;
use crate::feel::{self, CORNERS, DENSITY, EDGES, Feel, GROUNDS, Part};
use crate::{fonts, layers, themes};
use egui::{Rect, Stroke};

/// The four text fonts there always were, as the Font row names them. The first is Segoe
/// UI, which only Windows has: elsewhere it is the system's own font that is found in its
/// place (see `theme::FALLBACKS`), so it is called that.
pub(super) fn font_names(windows: bool) -> [&'static str; 4] {
    [if windows { "Segoe UI" } else { "System" }, "JetBrains", "Cascadia", "Bahnschrift"]
}

/// The names those have in a theme, in the same order.
const NAMED: [&str; 4] = ["System", fonts::USUAL, "Cascadia Code", "Bahnschrift"];

/// How wide the list of this computer's fonts is.
const LIST: f32 = 260.0;

/// Quiet words beside small chips.
fn say(ui: &mut Ui, words: impl Into<String>) -> egui::Response {
    ui.label(RichText::new(words).size(11.5).color(theme::pal().dim))
}

/// Which of `presets` is `now`, or none of them.
fn at<T: PartialEq>(presets: &[(&str, T, &str)], now: &T) -> usize {
    presets.iter().position(|p| p.1 == *now).unwrap_or(presets.len())
}

impl App {
    /// Under the theme: what is the listener's own whichever theme there is, and the way back
    /// to the theme as it comes.
    pub(super) fn overrides_line(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let set = layers::there(cfg).set();
        let before = cfg.layers_before.as_ref().is_some_and(|b| Some(&b.layers) != cfg.layers.as_deref());
        if set.is_empty() && !before {
            return;
        }
        let (mut reset, mut undo) = (false, false);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if set.is_empty() {
                say(ui, "The theme as it comes.");
            } else {
                say(ui, format!("Yours, on every theme: {}", set.iter().map(|k| k.name()).collect::<Vec<_>>().join(", ")));
                reset = small_chip_response(ui, "Reset overrides", false).on_hover_text("The theme as it comes. Your picture is kept, and all of this can be put back").clicked();
            }
            if before {
                undo = small_chip_response(ui, "Undo", false).on_hover_text("Back to how it was before the last reset, mix or theme you added").clicked();
            }
        });
        ui.add_space(6.0);
        if reset {
            self.relayer(ctx, layers::reset);
        } else if undo {
            self.relayer(ctx, layers::undo);
        }
    }

    /// Changes the layers, and draws what they come to.
    pub(crate) fn relayer(&mut self, ctx: &egui::Context, change: impl FnOnce(&mut config::Config)) {
        let was = config::load();
        themes::relayer(change);
        self.settings.theme_changed();
        let now = config::load();
        if (now.font, &now.font_name) != (was.font, &was.font_name) {
            theme::install_fonts(ctx);
        }
        self.retheme(ctx);
        theme::style(ctx, theme::pal());
        ctx.request_repaint();
    }

    /// Corners, density and borders, and under them the same for one part alone.
    pub(super) fn feel_rows(&mut self, ui: &mut Ui, cfg: &config::Config, f: Filter) {
        let was = cfg.feel;
        let mut now = was;
        // (A number typed in the theme's text can be none of the three.)
        let about = |row: Row, at: usize, of: usize| if at < of { entry(row).about.to_owned() } else { "Set to a number of its own in the theme's JSON.".to_owned() };
        if f.shows(Row::Corners) {
            let (names, lit) = (CORNERS.map(|c| c.0), at(&CORNERS, &was.radius));
            row_chips(ui, entry(Row::Corners).title, &about(Row::Corners, lit, 3), &names, |ui| {
                if let Some(n) = choice_tips(ui, &names, lit, |n| CORNERS[n].2.to_owned()) {
                    now.radius = CORNERS[n].1;
                }
            });
        }
        if f.shows(Row::Density) {
            let (names, lit) = (DENSITY.map(|c| c.0), at(&DENSITY, &was.gap));
            row_chips(ui, entry(Row::Density).title, &about(Row::Density, lit, 3), &names, |ui| {
                if let Some(n) = choice_tips(ui, &names, lit, |n| DENSITY[n].2.to_owned()) {
                    now.gap = DENSITY[n].1;
                }
            });
        }
        if f.shows(Row::Borders) {
            let (names, lit) = (EDGES.map(|c| c.0), at(&EDGES, &was.edge));
            row_chips(ui, entry(Row::Borders).title, entry(Row::Borders).about, &names, |ui| {
                if let Some(n) = choice_tips(ui, &names, lit, |n| EDGES[n].2.to_owned()) {
                    now.edge = EDGES[n].1;
                }
            });
        }
        if f.shows(Row::Sections) {
            let open = self.settings.sections || f.searching;
            if sections_head(ui, open, was.parted()) {
                self.settings.sections = !self.settings.sections;
            }
            if open {
                sections_tray(ui, &mut now);
            }
        }
        if now != was {
            config::update(|c| c.feel = now);
            feel::show(now);
            theme::style(ui.ctx(), theme::pal());
            ui.ctx().request_repaint();
        }
    }

    /// The font: noobify's own, the free ones built into it, and those on this computer.
    pub(super) fn font_row(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let e = entry(Row::Font);
        let picked = fonts::picked(cfg).unwrap_or_else(|| fonts::USUAL.to_owned());
        let missing = fonts::stands_in();
        let about = match &missing {
            Some(name) if fonts::families(ctx).is_some() => format!("\u{201c}{name}\u{201d} isn't on this computer, so JetBrains Mono stands in. Your choice is kept."),
            Some(name) => format!("Looking for \u{201c}{name}\u{201d} on this computer\u{2026}"),
            None => e.about.to_owned(),
        };
        let own = font_names(cfg!(windows));
        let mut all: Vec<(&str, &str)> = own.into_iter().zip(NAMED).collect();
        all.extend(fonts::bundled().map(|n| (n, n)));
        let names: Vec<&str> = all.iter().map(|a| a.0).collect();
        let lit = all.iter().position(|a| a.1 == picked).unwrap_or(all.len());
        let mut pick = None;
        row_wide(ui, e.title, &about, |ui| {
            // (In reading order whichever way the row is laid out.)
            ui.allocate_ui_with_layout(vec2(ui.available_width().min(460.0), CONTROL_HEIGHT), Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
                ui.spacing_mut().item_spacing = CHIP_GAP;
                if let Some(n) = choice(ui, &names, lit) {
                    pick = Some(all[n].1.to_owned());
                }
                let label = if lit < all.len() { "On this computer\u{2026}".to_owned() } else { format!("{}\u{2026}", picked.chars().take(28).collect::<String>()) };
                let button = chip_response(ui, &label, lit == all.len()).on_hover_text("Every font installed here that has the letters for it");
                egui::Popup::menu(&button).align(egui::RectAlign::BOTTOM_START).gap(6.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).frame(crate::views::popover_frame()).show(|ui| {
                    ui.set_width(LIST);
                    if let Some(name) = font_list(ui, &picked, &mut self.settings.font_query) {
                        pick = Some(name);
                        ui.close();
                    }
                });
            });
        });
        if let Some(name) = pick {
            config::update(|c| {
                fonts::put(c, Some(&name));
                c.font_mono = name == fonts::USUAL;
            });
            theme::install_fonts(ctx);
        }
    }
}

/// The fonts on this computer, those with what is typed in their name. The one picked.
pub(super) fn font_list(ui: &mut Ui, now: &str, query: &mut String) -> Option<String> {
    let p = theme::pal();
    let resp = ui.add(text_box(query, LIST - 18.0, CONTROL_HEIGHT).hint_text("Find a font").char_limit(60));
    focus_ring(ui, &resp);
    ui.add_space(8.0);
    let Some(all) = fonts::families(ui.ctx()) else {
        ui.horizontal(|ui| {
            ui.add(crate::spinner::Spinner::new().size(12.0).color(p.dim));
            say(ui, "Looking through this computer's fonts\u{2026}");
        });
        return None;
    };
    let typed = query.trim().to_lowercase();
    let found: Vec<&str> = all.iter().map(|f| f.name.as_str()).filter(|n| typed.split(' ').all(|w| n.to_lowercase().contains(w))).collect();
    if found.is_empty() {
        say(ui, if all.is_empty() { "No fonts were found here." } else { "No font of that name here." });
        return None;
    }
    let mut pick = None;
    let height = 26.0;
    // (As high as its rows ask for from the first: the popup was only as high as the line before it.)
    let room = (found.len() as f32 * height).min(260.0_f32.min(ui.ctx().content_rect().height() * 0.4));
    egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).auto_shrink([false, true]).show_rows(ui, height, found.len(), |ui, rows| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for name in &found[rows] {
            let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = name.eq_ignore_ascii_case(now);
            hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, *name));
            if hit.hovered() || on {
                ui.painter().rect_filled(row, 6.0, if on { p.accent.gamma_multiply(0.22) } else { p.hover });
            }
            if hit.has_focus() {
                crate::views::ring_for_keys(ui, row, 6.0, false);
            }
            crate::views::text_in(ui, row.shrink2(vec2(8.0, 0.0)), name, 12.5, if on { p.accent } else { p.text });
            if hit.clicked() {
                pick = Some((*name).to_owned());
            }
        }
    });
    pick
}

/// The line that opens the parts' own settings. True when it was clicked.
fn sections_head(ui: &mut Ui, open: bool, set: bool) -> bool {
    let e = entry(Row::Sections);
    let mut hit = false;
    row(ui, e.title, if set && !open { "Some panels have a border or a ground of their own." } else { e.about }, |ui| {
        let p = theme::pal();
        let (rect, resp) = ui.allocate_exact_size(vec2(CONTROL_HEIGHT, CONTROL_HEIGHT), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if open { "Fold" } else { "Open" });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, e.title));
        if resp.hovered() {
            ui.painter().rect_filled(rect, control_radius(), p.hover);
        }
        if resp.has_focus() {
            crate::views::ring_for_keys(ui, rect, control_radius(), false);
        }
        let turn = ui.ctx().animate_bool_with_time(resp.id.with("open"), open, theme::secs(0.12)) * std::f32::consts::FRAC_PI_2;
        let rot = egui::emath::Rot2::from_angle(turn);
        let at = |x: f32, y: f32| rect.center() + rot * vec2(x, y);
        for (a, b) in [(at(-2.0, -4.5), at(2.5, 0.0)), (at(2.5, 0.0), at(-2.0, 4.5))] {
            ui.painter().line_segment([a, b], Stroke::new(1.6, if resp.hovered() { p.text } else { p.dim }));
        }
        hit = resp.clicked();
    });
    hit
}

/// One line for each part: its border and its ground, each "as" the rest unless picked.
fn sections_tray(ui: &mut Ui, now: &mut Feel) {
    let p = theme::pal();
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(control_radius()).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // (As wide as the longest of the names is in the font picked.)
        let names = Part::ALL.iter().map(|part| ui.painter().layout_no_wrap(part.name().to_owned(), theme::font(11.5), p.text).size().x).fold(0.0, f32::max);
        for part in Part::ALL {
            let i = part as usize;
            ui.push_id(part.key(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 5.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(names + 31.0, 22.0), Sense::hover());
                    where_it_is(ui, Rect::from_min_size(rect.min + vec2(0.0, 4.0), vec2(20.0, 14.0)), part);
                    ui.painter().text(rect.left_center() + vec2(27.0, 0.0), egui::Align2::LEFT_CENTER, part.name(), theme::font(11.5), if now.edges[i].is_some() || now.solid[i].is_some() { p.text } else { p.dim });
                    if small_chip_response(ui, "Same", now.edges[i].is_none()).on_hover_text("The same border as every panel").clicked() {
                        now.edges[i] = None;
                    }
                    for (name, edge, tip) in EDGES {
                        if small_chip_response(ui, name, now.edges[i] == Some(edge)).on_hover_text(tip).clicked() {
                            now.edges[i] = Some(edge);
                        }
                    }
                    ui.add_space(6.0);
                    for (name, solid, tip) in GROUNDS {
                        if small_chip_response(ui, name, now.solid[i] == solid).on_hover_text(tip).clicked() {
                            now.solid[i] = solid;
                        }
                    }
                });
            });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            say(ui, "A see-through panel stays as solid as its words need.");
            if now.parted() && small_chip_response(ui, "All the same", false).on_hover_text("Every panel as the rows above have it").clicked() {
                (now.edges, now.solid) = Default::default();
            }
        });
    });
    ui.add_space(6.0);
}

/// The window in miniature, `part` of it lit.
fn where_it_is(ui: &Ui, r: Rect, part: Part) {
    let p = theme::pal();
    let at = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(r.min + vec2(x0, y0), r.min + vec2(x1, y1));
    for (one, rect) in Part::ALL.into_iter().zip([at(0.0, 0.0, 20.0, 2.5), at(0.0, 3.5, 4.5, 10.5), at(5.5, 3.5, 14.5, 10.5), at(15.5, 3.5, 20.0, 10.5), at(0.0, 11.5, 20.0, 14.0)]) {
        ui.painter().rect_filled(rect, 1.0, if one == part { theme::mark(p.accent) } else { p.dim.gamma_multiply(0.45) });
    }
}
