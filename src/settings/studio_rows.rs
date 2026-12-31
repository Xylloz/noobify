//! The theme and what is behind it: the list of themes with the listener's own, the four
//! backdrops, and how a loop, a picture and the colours move with the music.

use super::*;
use crate::hue::{ColorMotion, SPEEDS, Way};
use crate::own_wallpaper::OwnBackdrop;
use crate::react::{Beats, KICK_MOST};
use crate::theme::Behind;
use crate::themes;
use crate::views::studio::{DOTS, Pick, dots, theme_menu, theme_name};
use egui::{Rect, Slider};

/// How wide the button that opens the list of themes is.
const MENU: f32 = 170.0;

/// The theme there is, as a button that opens the list of them.
pub(crate) fn theme_button(ui: &mut Ui, name: &str, swatch: [egui::Color32; 3]) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(MENU, CONTROL_HEIGHT), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(concat!(keys::ctrl!("T"), " for the next theme."));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Theme: {name}")));
    let look = theme::control_look(false, resp.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp)), resp.is_pointer_button_down_on());
    ui.painter().rect(rect, control_radius(), look.fill, egui::Stroke::new(1.0, look.edge), egui::StrokeKind::Inside);
    if resp.has_focus() {
        crate::views::ring_for_keys(ui, rect, control_radius(), false);
    }
    dots(ui, pos2(rect.left() + 10.0, rect.center().y), swatch, look.ink);
    crate::views::text_in(ui, Rect::from_min_max(pos2(rect.left() + 18.0 + DOTS, rect.top()), pos2(rect.right() - 24.0, rect.bottom())), name, 12.5, look.ink);
    let at = pos2(rect.right() - 13.0, rect.center().y);
    ui.painter().line_segment([at + vec2(-4.0, -2.0), at + vec2(0.0, 2.0)], egui::Stroke::new(1.5, look.ink));
    ui.painter().line_segment([at + vec2(0.0, 2.0), at + vec2(4.0, -2.0)], egui::Stroke::new(1.5, look.ink));
    resp
}

/// What the Theme row's buttons ask for.
#[derive(Default)]
pub(super) struct Asked {
    pick: Option<Pick>,
    save: bool,
    import: bool,
    card: bool,
    mix: bool,
    text: bool,
}

const MORE: &str = "\u{b7}\u{b7}\u{b7}";

/// The Theme row: the list of them behind a button, "Save theme\u{2026}", "Import\u{2026}", and the
/// rest behind "\u{b7}\u{b7}\u{b7}".
pub(super) fn theme_controls(ui: &mut Ui, cfg: &config::Config) -> Asked {
    let e = entry(Row::Theme);
    let name = theme_name(cfg);
    let p = theme::at_rest(&theme::pal());
    let swatch = [p.bg, p.accent, p.accent2];
    let mut asked = Asked::default();
    // (Its width is spoken for as chips are, so on a narrow page it goes under its words.)
    row_chips(ui, e.title, e.about, &["a theme with a long name", "Save theme\u{2026}", "Import\u{2026}", MORE], |ui| {
        let rtl = ui.layout().prefer_right_to_left();
        let menu = |ui: &mut Ui, asked: &mut Asked| {
            let button = theme_button(ui, &name, swatch);
            egui::Popup::menu(&button).align(egui::RectAlign::BOTTOM_START).gap(6.0).frame(crate::views::popover_frame()).show(|ui| {
                ui.set_width(MENU.max(200.0));
                asked.pick = theme_menu(ui, cfg);
                if asked.pick.is_some() {
                    ui.close();
                }
            });
        };
        let more = |ui: &mut Ui, asked: &mut Asked| {
            let button = chip_response(ui, MORE, false).on_hover_text("More for this theme");
            egui::Popup::menu(&button).align(egui::RectAlign::BOTTOM_END).gap(6.0).frame(crate::views::popover_frame()).show(|ui| {
                ui.set_width(190.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for (words, tip, on) in [
                    ("Share as a card\u{2026}", "A picture for a chat that is the theme too", &mut asked.card),
                    ("Mix two themes\u{2026}", "Part of another theme over what you have", &mut asked.mix),
                    ("Edit theme JSON", "Everything as text, for the curious", &mut asked.text),
                ] {
                    if crate::views::studio::menu_line(ui, words).on_hover_text(tip).clicked() {
                        *on = true;
                        ui.close();
                    }
                }
            });
        };
        let rest = |ui: &mut Ui, asked: &mut Asked| {
            if let Some(at) = chips(ui, &[("Save theme\u{2026}", false), ("Import\u{2026}", false)]) {
                (asked.save, asked.import) = (at == 0, at == 1);
            }
        };
        if rtl {
            more(ui, &mut asked);
            rest(ui, &mut asked);
            menu(ui, &mut asked);
        } else {
            menu(ui, &mut asked);
            rest(ui, &mut asked);
            more(ui, &mut asked);
        }
    });
    asked
}

impl App {
    /// The theme: the list of them, saving the look there is, and one from a file; under
    /// a saved one, what can be done with it.
    pub(super) fn theme_row(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let picked = themes::picked(cfg);
        let asked = theme_controls(ui, cfg);
        if let Some(pick) = asked.pick {
            self.pick_theme(ctx, pick);
        }
        if asked.save {
            self.name_theme(None);
        }
        if asked.import {
            self.pick_theme_file(ctx);
        }
        if asked.card {
            self.ask_card();
        }
        if asked.mix {
            self.ask_mix();
        }
        if asked.text {
            self.settings.text.open();
        }
        self.overrides_line(ui, ctx, cfg);
        let Some((saved, changed)) = picked else { return };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(RichText::new(if changed { "Changed since you saved it:" } else { "Your saved theme:" }).size(11.5).color(theme::pal().dim));
            if changed {
                if small_chip_response(ui, "Update", false).on_hover_text("Saves it as it looks now").clicked() {
                    let look = themes::Look::of(cfg);
                    match themes::replace(&saved.id, look.clone()) {
                        Ok(()) => config::update(|c| crate::layers::saved_as(c, &look, &saved.id)),
                        Err(why) => self.toast = Some((std::time::Instant::now(), why)),
                    }
                }
                if small_chip_response(ui, "Undo changes", false).on_hover_text("Back to how you saved it").clicked() {
                    config::update(crate::layers::remember);
                    self.wear(ctx, &saved.look, &saved.id);
                }
            }
            if small_chip_response(ui, "Rename\u{2026}", false).clicked() {
                self.name_theme(Some(&saved));
            }
            if small_chip_response(ui, "Duplicate", false).clicked()
                && let Err(why) = themes::duplicate(&saved.id)
            {
                self.toast = Some((std::time::Instant::now(), why));
            }
            if small_chip_response(ui, "Export\u{2026}", false).on_hover_text("One file to keep or to give to a friend").clicked() {
                self.ask_send_theme(saved.clone());
            }
            if small_chip_response(ui, "Delete\u{2026}", false).clicked() {
                self.ask_delete_theme(saved.clone());
            }
        });
        // (What its maker left with it.)
        let extras = saved.extras.clone().over(saved.look.backdrop);
        if !extras.note.is_empty() {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(format!("\u{201c}{}\u{201d}", extras.note)).size(12.5).color(theme::pal().text)).wrap());
        }
        if let Some(told) = extras.wall.and_then(|wall| crate::views::studio::wall_ui(ui, &wall)) {
            self.toast = Some((std::time::Instant::now(), told));
        }
        ui.add_space(6.0);
    }

    /// What is behind the tiles, whichever the theme; and over a picture, whether the
    /// colours are picked up from it.
    pub(super) fn backdrop_row(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let e = entry(Row::Backdrop);
        let about = theme::no_glass().filter(|_| cfg.backdrop == Behind::Glass).unwrap_or(e.about);
        let mut pick = None;
        row_chips(ui, e.title, about, &Behind::NAMES, |ui| pick = choice(ui, &Behind::NAMES, cfg.backdrop as usize));
        if let Some(behind) = pick.map(|at| Behind::ALL[at]) {
            config::update(|c| c.backdrop = behind);
            self.settings.theme_changed();
            self.retheme(ctx);
            // (Nothing to show yet: asked for at once.)
            if behind == Behind::Media && cfg.own_wallpaper.path().is_none() {
                self.pick_wallpaper(ctx, true);
            }
        }
        if cfg.backdrop.ground(cfg.theme).glazed() {
            let mut flip = false;
            ui.indent("picture colors", |ui| row(ui, "Match wallpaper colors", "The accents take its colors. Glass, brightness and your own colors stay.", |ui| flip = switch(ui, cfg.picture_colors)));
            if flip {
                config::update(|c| c.picture_colors = !cfg.picture_colors);
                self.retheme(ctx);
            }
        }
    }
}

/// How the listener's own backdrop loops, and how it moves with the music.
pub(super) fn loop_tray(ui: &mut Ui, now: &mut OwnBackdrop) {
    let p = theme::pal();
    let plays = now.plays();
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().slider_width = 96.0;
        let say = |ui: &mut Ui, words: &str| ui.label(RichText::new(words).size(11.5).color(p.dim));
        if let Some(plays) = plays {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                say(ui, "Loop");
                if small_chip_response(ui, "Seamless fade", !now.hard).on_hover_text("Its last half second fades into its first").clicked() {
                    now.hard = false;
                }
                if small_chip_response(ui, "Hard loop", now.hard).on_hover_text("Straight back to its first picture, for a GIF made to join itself").clicked() {
                    now.hard = true;
                }
                if plays.kind.video() {
                    ui.add_space(6.0);
                    let label = say(ui, "Starts at");
                    ui.add(Slider::new(&mut now.start, 0.0..=crate::media::LONGEST as f32).logarithmic(true).smallest_positive(0.5).step_by(0.5).suffix(" s")).labelled_by(label.id).on_hover_text("Up to a minute from there is looped");
                }
            });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let r = &mut now.react;
            let label = say(ui, "Kick breath");
            ui.add(Slider::new(&mut r.kick, 0..=KICK_MOST).custom_formatter(|v, _| if v == 0.0 { "Off".into() } else { format!("{v:.0}%") })).labelled_by(label.id).on_hover_text("Comes that much closer on every kick");
            ui.add_space(6.0);
            for (name, tip, on) in [("Edge wash", "Your accent glows in at the window's edges with the bass", &mut r.wash), ("Gentle drift", "Floats slowly, like a camera in a breeze", &mut r.drift)] {
                if small_chip_response(ui, name, *on).on_hover_text(tip).clicked() {
                    *on = !*on;
                }
            }
            if plays.is_some() && small_chip_response(ui, "Energy speed", r.energy).on_hover_text("Slower in quiet parts, quicker in loud ones (0.75 to 1.35 times)").clicked() {
                r.energy = !r.energy;
            }
        });
        if plays.is_some() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                say(ui, "Beat clock").on_hover_text("Keeps a loop of 1 to 8 seconds to this many beats, while the beat is clear");
                for (beats, name) in Beats::ALL.into_iter().zip(Beats::NAMES) {
                    if small_chip_response(ui, name, now.react.beats == beats).clicked() {
                        now.react.beats = beats;
                    }
                }
            });
        }
        if theme::still() {
            ui.add_space(4.0);
            say(ui, "All of this rests while Reduce motion is on.");
        }
    });
    ui.add_space(6.0);
}

/// How the accents move: which way, how fast and how strongly.
pub(super) fn motion_rows(ui: &mut Ui, cfg: &config::Config) {
    let e = entry(Row::ColorMotion);
    // (Held while the slider is dragged, and saved once it is let go.)
    let id = egui::Id::unique("color motion");
    let was = ui.data(|d| d.get_temp::<ColorMotion>(id)).unwrap_or(cfg.color_motion);
    let mut now = was;
    let names = Way::ALL.map(Way::name);
    let about = if theme::still() { "Rests while Reduce motion is on." } else { e.about };
    row_chips(ui, e.title, about, &names, |ui| {
        if let Some(at) = choice(ui, &names, was.way as usize) {
            now.way = Way::ALL[at];
        }
    });
    if was.way != Way::Static {
        let p = theme::pal();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.spacing_mut().slider_width = 110.0;
            let label = ui.label(RichText::new("Speed").size(11.5).color(p.dim));
            ui.add(Slider::new(&mut now.speed, SPEEDS)).labelled_by(label.id);
            ui.add_space(6.0);
            if small_chip_response(ui, "Subtle", !now.vivid).clicked() {
                now.vivid = false;
            }
            if small_chip_response(ui, "Vivid", now.vivid).clicked() {
                now.vivid = true;
            }
        });
        ui.add_space(6.0);
    }
    if now != was {
        crate::hue::set(now);
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.ctx().request_repaint();
    }
    if !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.remove::<ColorMotion>(id));
        if now != cfg.color_motion {
            config::update(|c| c.color_motion = now);
        }
    }
}
