//! The rows for the glass (see `surface`), the listener's own picture behind it (see
//! `own_wallpaper`) and the accent of the song playing, on the look's card.

use super::*;
use crate::own_wallpaper::{self, Framing, ZOOM};
use crate::surface::{Glass, MOST, PRESETS, TINT_MOST};
use egui::{Rect, Slider, Vec2};

/// How wide a glass slider is with its name and number: all three on one line of the card.
const SLIDER_CELL: f32 = 188.0;

/// The accents from the cover of the song playing, on or off.
pub(super) fn song_accent_row(ui: &mut Ui, cfg: &config::Config) {
    let e = entry(Row::SongAccent);
    let mut flip = false;
    row(ui, e.title, e.about, |ui| flip = switch(ui, cfg.song_accent));
    if flip {
        config::update(|c| c.song_accent = !cfg.song_accent);
        theme::tint_from_song(ui.ctx(), !cfg.song_accent);
    }
}

/// The glass's sliders over `own` (the theme's), what is set kept in `set`, with its
/// frost only where noobify blurs the picture itself (`frosts`).
pub(super) fn glass_tray(ui: &mut Ui, own: Glass, frosts: bool, set: &mut crate::surface::Surface) {
    let p = theme::pal();
    let now = Glass::of(own, set);
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().slider_width = 96.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
            let slide = |ui: &mut Ui, name: &str, tip: &str, most: u8, now: u8, set: &mut Option<u8>| {
                ui.allocate_ui_with_layout(vec2(SLIDER_CELL, 24.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(SLIDER_CELL);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let mut at = now;
                    let label = ui.label(RichText::new(name).size(11.5).color(if set.is_some() { p.text } else { p.dim })).on_hover_text(tip);
                    if ui.add(Slider::new(&mut at, 0..=most).suffix("%")).labelled_by(label.id).on_hover_text(tip).changed() {
                        *set = Some(at);
                    }
                });
            };
            if frosts {
                slide(ui, "Frost", "How blurred the picture is", MOST, now.frost, &mut set.frost);
            }
            slide(ui, "Tint", "How much of the theme's background lies over it", TINT_MOST, now.tint, &mut set.tint);
            slide(ui, "Gloss", "How the edges catch the light, and the grain", MOST, now.gloss, &mut set.gloss);
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let guard = ui.label(RichText::new("Readability Guard").size(11.5).color(p.text));
            guard.on_hover_text(if own.guarded { "Makes tiles more solid and accents lighter or darker, only as far as words need to be read." } else { "Makes tiles more solid, only as far as words need to be read. Your colors stay as you picked them." });
            if switch(ui, now.guarded) {
                let on = !now.guarded;
                set.guard = (on != own.guarded).then_some(on);
            }
            if !frosts {
                ui.label(RichText::new("Windows frosts this glass itself.").size(11.5).color(p.dim));
            }
            // (The guard is a part of it: off alone, there is something to put back.)
            if *set != Default::default() && chip_response(ui, "Reset", false).on_hover_text(if own.guarded { "Back to the theme's own glass, the guard on." } else { "Back to the theme's own glass, the guard off." }).clicked() {
                *set = Default::default();
            }
            // (Off is theirs to pick, so only said. Custom's own colours are spoken for beside
            // them: see `faint_badge`.)
            if own.guarded
                && !now.guarded
                && let Some((what, ratio)) = theme::faint_words()
            {
                // (On a ground of its own: on the tile it would be as hard to read.)
                egui::Frame::new().fill(p.bg).corner_radius(9).show(ui, |ui| tag(ui, &format!("{what} is hard to read here ({ratio:.1}:1)"), theme::mark(theme::COST_MEDIUM)));
            }
        });
    });
    ui.add_space(6.0);
}

/// How large the framing's preview is: as the window or the monitor it stands for is
/// shaped, within bounds.
fn preview_size(of: Vec2) -> Vec2 {
    let shape = (of.x / of.y.max(1.0)).clamp(0.6, 3.6);
    let wide = (150.0 * shape).min(300.0);
    vec2(wide, wide / shape).round()
}

impl App {
    /// The glass: a look to start from, its three sliders and the guard. Shown as it is
    /// picked and saved once the pointer lets go, with the colours (see `keep_colors`).
    pub(super) fn glass_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let was = self.settings.colors.unwrap_or(cfg.theme_colors);
        let ground = cfg.backdrop.ground(cfg.theme);
        let own = Glass { guarded: was.mode != theme::ColorMode::Custom, ..theme::own_glass(ground) };
        let frosts = ground.pictured();
        let e = entry(Row::Glass);
        let mut now = was;
        let names = PRESETS.map(|(name, ..)| name);
        let lit = crate::surface::preset(&Glass::of(own, &was.surface), frosts).unwrap_or(names.len());
        let mut look = None;
        row_chips(ui, e.title, e.about, &names, |ui| look = choice_tips(ui, &names, lit, |at| PRESETS[at].1.to_owned()));
        if let Some(at) = look {
            let [frost, tint, gloss] = PRESETS[at].2;
            // (Over Clear Glass it keeps the frost it has over a picture: there is none to set.)
            let frost = if frosts { Some(frost) } else { was.surface.frost };
            now.surface = crate::surface::Surface { frost, tint: Some(tint), gloss: Some(gloss), ..was.surface };
        }
        glass_tray(ui, own, frosts, &mut now.surface);
        if now != was {
            self.settings.colors = Some(now);
            self.show_theme_colors(ctx, now);
        }
    }

    /// The listener's own picture, GIF or video: picked, taken away, framed, how it loops
    /// and how it moves with the music. Shown as it is set, saved once the pointer lets go.
    pub(super) fn own_wallpaper_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let e = entry(Row::OwnWallpaper);
        let picked = cfg.own_wallpaper.picked();
        let names: &[&str] = if picked { &["Change\u{2026}", "Remove"] } else { &["Choose\u{2026}"] };
        let mut hit = None;
        row_chips(ui, e.title, e.about, names, |ui| hit = choice(ui, names, names.len()));
        if let Some(at) = hit {
            self.pick_wallpaper(ctx, at == 0);
        }
        // (Its preview is of the picture on screen, once that is the one picked.)
        let Some(shown) = self.backdrop.as_ref().filter(|b| b.own && picked) else { return };
        let Some(tex) = shown.levels.first() else { return };
        let was = own_wallpaper::live();
        let mut now = was.clone();
        now.framing = framing_tray(ui, tex, was.framing);
        super::studio_rows::loop_tray(ui, &mut now);
        if now != was {
            own_wallpaper::show(now.clone());
            ctx.request_repaint();
        }
        if now != cfg.own_wallpaper && now.file() == cfg.own_wallpaper.file() && !ctx.input(|i| i.pointer.any_down()) {
            let again = now.plays() != cfg.own_wallpaper.plays();
            config::update(|c| c.own_wallpaper = now.clone());
            // (Another part of a video looped: its colours and its still are that part's.)
            if again {
                self.retheme(ctx);
            }
        }
    }

    /// Asks for a picture or a loop to put behind noobify (`pick`), or takes it away, and
    /// says how that went. The file dialog waits on a thread of its own.
    pub(super) fn pick_wallpaper(&self, ctx: &egui::Context, pick: bool) {
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let path = if pick {
                let Some(path) = rfd::FileDialog::new().set_title("Pick a picture, GIF or video to put behind noobify").add_filter("Pictures, GIFs and videos", &crate::media::Kind::ENDINGS).pick_file() else { return };
                Some(path)
            } else {
                None
            };
            let said = match own_wallpaper::set(path.as_deref()) {
                Ok(()) => {
                    let _ = tx.send(crate::Msg::Rice(theme::compute()));
                    if pick { "Backdrop changed" } else { "Back to the theme's own backdrop" }.to_owned()
                }
                Err(why) => why,
            };
            let _ = tx.send(crate::Msg::Toast(said));
            wake.request_repaint();
        });
    }
}

/// How the picture `tex` lies behind the window, `f` now: whether it stays with the
/// monitor or the window, how close, and which part of it, dragged to in a preview.
/// As it is after this frame.
pub(super) fn framing_tray(ui: &mut Ui, tex: &egui::TextureHandle, f: Framing) -> Framing {
    let p = theme::pal();
    let mut now = f;
    let (window, monitor) = ui.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
    let screen = window.and_then(|w| crate::wallpaper::screen(w, monitor, ui.ctx().pixels_per_point()));
    let of = screen.filter(|_| f.follow).map_or_else(|| ui.ctx().content_rect().size(), |s| s.size());
    let size = preview_size(of);
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().slider_width = 120.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            let resp = resp.on_hover_cursor(if ui.input(|i| i.pointer.any_down()) { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Drag to move the picture"));
            let mut by = resp.drag_delta();
            // (With the keys on it: the arrows move it as a drag would.)
            if resp.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
                let held = |ui: &Ui, key| ui.input(|i| i.key_pressed(key)) as u8 as f32;
                by += 6.0 * vec2(held(ui, egui::Key::ArrowLeft) - held(ui, egui::Key::ArrowRight), held(ui, egui::Key::ArrowUp) - held(ui, egui::Key::ArrowDown));
            }
            if by != Vec2::ZERO {
                now = now.dragged(by, tex.size_vec2(), rect.size());
            }
            let part = crate::surface::view(tex.size_vec2(), rect.size(), now.zoom, now.focal);
            egui::Image::new((tex.id(), rect.size())).uv(part).corner_radius(5).paint_at(ui, rect);
            // Where the window is on the monitor, for a picture that stays with that.
            if let (true, Some(w), Some(m)) = (now.follow, window, screen) {
                let spot = crate::surface::spot(w, m);
                let at = Rect::from_min_max(rect.lerp_inside(spot.min.to_vec2()), rect.lerp_inside(spot.max.to_vec2()));
                ui.painter().rect_stroke(at, 2, egui::Stroke::new(3.0, egui::Color32::from_black_alpha(120)), egui::StrokeKind::Middle);
                ui.painter().rect_stroke(at, 2, egui::Stroke::new(1.0, egui::Color32::WHITE), egui::StrokeKind::Middle);
            }
            ui.painter().rect_stroke(rect, 5, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            if resp.has_focus() {
                crate::views::ring_for_keys(ui, rect.expand(2.0), 6.0, false);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if chip_response(ui, "Fill & frame", !now.follow).on_hover_text("Fills the window and goes with it").clicked() {
                        now.follow = false;
                    }
                    if chip_response(ui, "Follow window", now.follow).on_hover_text("Fills the screen: moving the window shows another part of it").clicked() {
                        now.follow = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let label = ui.label(RichText::new("Zoom").size(11.5).color(p.dim));
                    ui.add(Slider::new(&mut now.zoom, ZOOM).step_by(0.05).fixed_decimals(2).suffix("x")).labelled_by(label.id);
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new("Drag the picture to move it.").size(11.5).color(p.dim));
                    let centred = Framing { follow: now.follow, ..Default::default() };
                    if now != centred && small_chip_response(ui, "Reset", false).on_hover_text("The whole picture, centered.").clicked() {
                        now = centred;
                    }
                });
            });
        });
    });
    ui.add_space(6.0);
    now
}
