//! The settings page: every choice in one place, one line each.

use crate::views::chip;
use crate::{App, config, dig, keys, theme, update, youtube};
use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, pos2, vec2};
use std::sync::atomic::Ordering;

/// The page is a column this wide in the middle of the tile.
const WIDTH: f32 = 680.0;

fn heading(ui: &mut Ui, title: &str) {
    let p = theme::pal();
    ui.add_space(20.0);
    ui.label(RichText::new(title).size(11.5).family(theme::bold()).color(p.accent));
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, p.border);
    ui.add_space(2.0);
}

/// One setting: its name and a few words about it on the left, its control on the
/// right. Controls are laid out from the right edge, so the last one added is leftmost.
pub(crate) fn row(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, false, name, None, about, control);
}

/// The same for a control that needs more room: a row of choices.
pub(crate) fn row_wide(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, true, name, None, about, control);
}

/// What a setting costs the computer, said beside its name. Only the ones that cost
/// something worth knowing carry one; the rest are light.
#[derive(Clone, Copy)]
enum Cost {
    /// Measured: a music video takes some 170 MB more and a steady share of the CPU.
    High,
    /// The big visualiser draws at the screen's full rate: a percent or two of the CPU.
    Medium,
    /// A choice that gives back only a little.
    Small,
    /// On, it costs next to nothing: measured within the noise.
    Low,
}

/// A row of choices whose setting costs the computer something, with a tag saying how much.
fn row_cost(ui: &mut Ui, name: &str, cost: Cost, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, true, name, Some(cost), about, control);
}

/// The tag beside a setting's name: a dot and a word or two in a soft pill, like the
/// tags that say where a song plays from.
fn cost_tag(ui: &mut Ui, cost: Cost) {
    let p = theme::pal();
    let (words, colour) = match cost {
        Cost::High => ("High use", egui::Color32::from_rgb(240, 84, 84)),
        Cost::Medium => ("Medium use", egui::Color32::from_rgb(232, 160, 48)),
        Cost::Small => ("Small saving", p.dim),
        Cost::Low => ("Low use", p.dim),
    };
    let galley = ui.painter().layout_no_wrap(words.to_owned(), egui::FontId::proportional(11.0), p.text);
    let (tag, _) = ui.allocate_exact_size(vec2(9.0 + 6.0 + 5.0 + galley.size().x + 9.0, 18.0), Sense::hover());
    ui.painter().rect_filled(tag, 9.0, colour.gamma_multiply(if p.light() { 0.14 } else { 0.16 }));
    ui.painter().rect_stroke(tag, 9.0, egui::Stroke::new(1.0, colour.gamma_multiply(0.32)), egui::StrokeKind::Inside);
    ui.painter().circle_filled(pos2(tag.left() + 11.0, tag.center().y), 2.5, colour);
    let ink = galley.mesh_bounds;
    let y = if ink.is_finite() { tag.center().y - ink.center().y } else { tag.center().y - galley.size().y / 2.0 };
    ui.painter().galley(pos2(tag.left() + 19.0, (y * ui.pixels_per_point()).round() / ui.pixels_per_point()), galley, p.text);
}

/// A setting's name, with its cost tag when it has one.
fn name_line(ui: &mut Ui, name: &str, cost: Option<Cost>) {
    let p = theme::pal();
    match cost {
        None => {
            ui.label(RichText::new(name).size(13.5).color(p.text));
        }
        Some(cost) => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new(name).size(13.5).color(p.text));
                cost_tag(ui, cost);
            });
        }
    }
}

/// Keep a description to two lines, three at most in a narrow window: say what it does
/// and what it costs, not how it works.
fn line(ui: &mut Ui, wide: bool, name: &str, cost: Option<Cost>, about: &str, control: impl FnOnce(&mut Ui)) {
    let p = theme::pal();
    ui.add_space(3.0);
    // A row of choices with too little room beside its words goes under them, so
    // neither is cut off: in a narrow window, or when its choices (as wide as they
    // were last drawn) would leave the words less than `WORDS_AT_LEAST`.
    let measured = egui::Id::NULL.with(("setting control width", name));
    let control_was: f32 = ui.ctx().data(|d| d.get_temp(measured)).unwrap_or(0.0);
    if wide && stacks(ui.available_width(), control_was) {
        ui.spacing_mut().item_spacing.y = 1.0;
        name_line(ui, name, cost);
        if !about.is_empty() {
            ui.label(RichText::new(about).size(11.5).color(p.dim));
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(control);
        ui.add_space(4.0);
        return;
    }
    let started = ui.available_width();
    // The control first, from the right edge; the words take all the room it leaves
    // (up to a comfortable line length), so they wrap no more than they must.
    let height = if about.is_empty() { 28.0 } else { 38.0 };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(height);
        control(ui);
        if wide {
            // How wide its choices came out, for the next frame to place them by.
            let width = started - ui.available_width();
            ui.ctx().data_mut(|d| d.insert_temp(measured, width));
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
}

/// The least room a row's name and words keep beside its choices; with less, the
/// choices go under them.
const WORDS_AT_LEAST: f32 = 260.0;

/// Whether a row of choices goes under its words: a narrow window, or choices
/// (`control` wide) that would leave the words less than `WORDS_AT_LEAST`.
fn stacks(available: f32, control: f32) -> bool {
    available < 640.0 || available - control - 16.0 < WORDS_AT_LEAST
}

/// A one-line text box for a saved setting. What is typed is held until Enter or
/// until the box is left; then it is given back, if it differs from what was saved.
pub(crate) fn field(ui: &mut Ui, id: &str, saved: &str, hint: &str, secret: bool) -> Option<String> {
    let id = egui::Id::NULL.with(("setting", id));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| saved.to_owned());
    let width = (ui.available_width() - 8.0).clamp(90.0, 220.0);
    let resp = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).password(secret).desired_width(width).background_color(theme::pal().hover));
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return (text.trim() != saved).then(|| text.trim().to_owned());
    }
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    None
}

/// An on/off switch. True when it was clicked.
pub(crate) fn switch(ui: &mut Ui, on: bool) -> bool {
    let p = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
    ui.painter().rect_filled(rect, 10.0, p.hover.lerp_to_gamma(p.accent, t));
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0, p.dim.lerp_to_gamma(p.bg, t));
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
            if resp.on_hover_text(format!("{name}: {}", v.feel)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                picked = Some(v.name);
            }
        }
    });
    ui.add_space(4.0);
    picked
}

impl App {
    /// The music folders: each with how many songs it holds, and a way to forget it;
    /// and one to add. Forgetting one never touches its files.
    fn music_folders(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        heading(ui, "MUSIC FOLDERS");
        let status = crate::folders::status();
        let about = if status.busy && status.to_read > 0 {
            format!("Reading tags: {} of {}. Each folder has a playlist of its own, and its songs are in \u{201c}{}\u{201d} too.", crate::catalog::grouped(status.read as u64), crate::catalog::grouped(status.to_read as u64), crate::library::CATCH_ALL)
        } else {
            format!("Each has a playlist of its own, and its songs are in \u{201c}{}\u{201d} too, kept in step as files are added, changed or deleted. Folders dropped on the window are added here too.", crate::library::CATCH_ALL)
        };
        let name = if cfg.folders.is_empty() { "No folders yet" } else { "Music on this PC" };
        row(ui, name, &about, |ui| {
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
        for folder in &cfg.folders {
            let songs = match status.counts.get(folder) {
                Some(1) => "1 song".to_owned(),
                Some(n) => format!("{} songs", crate::catalog::grouped(*n as u64)),
                None => "Not read yet".to_owned(),
            };
            let there = std::path::Path::new(folder).is_dir();
            let about = if there { songs } else { format!("{songs}. Not there just now (a drive unplugged?): its songs stay until it's back.") };
            row(ui, folder, &about, |ui| {
                if chip(ui, "Remove", false) {
                    crate::folders::remove(folder);
                    self.toast = Some((std::time::Instant::now(), "Folder removed from noobify, and its songs from your playlists. Its files are where they were".into()));
                }
                if there && chip(ui, "Open", false) {
                    reveal(std::path::Path::new(folder));
                }
            });
        }
    }
}

/// Opens a folder in the file manager.
fn reveal(folder: &std::path::Path) {
    let _ = std::fs::create_dir_all(folder);
    let _ = crate::procs::outside(std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(folder));
}

/// Which list is unfolded under its line.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Unfolded {
    #[default]
    None,
    Equaliser,
    Passed,
    Hidden,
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

    pub(crate) fn settings_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut area = egui::ScrollArea::vertical().id_salt(("settings", self.visit)).auto_shrink([false, false]);
        // `--settings 400` shows the page scrolled that far down, for looking at it.
        if let Some(down) = crate::args::all().skip_while(|a| a != "--settings").nth(1).and_then(|n| n.parse::<f32>().ok()) {
            area = area.vertical_scroll_offset(down);
        }
        area.show(ui, |ui| {
            let width = WIDTH.min(ui.available_width() - 20.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    self.settings_body(ui, &ctx);
                    ui.add_space(24.0);
                });
            });
        });
    }

    /// Performance: what costs the computer something, the choices that give it back,
    /// and what each gives up. The defaults keep everything moving while noobify can
    /// be seen; the lighter choices rest it while you're elsewhere, and nothing stops
    /// working in any of them.
    fn performance(&mut self, ui: &mut Ui) {
        use crate::scenes::{DEFAULT, LOOKS, OFF, place};
        let p = theme::pal();
        heading(ui, "PERFORMANCE");
        ui.add_space(2.0);
        // As Task Manager counts it (its Memory column), so the two agree.
        let used = crate::mem::in_ram_bytes() as f64 / 1048576.0;
        let now = if used > 0.0 { format!("noobify is using {used:.0} MB of memory right now. ") } else { String::new() };
        // Live: the page is drawn again every second while this is on screen (it
        // only redrew when something else changed, so the number sat still).
        if ui.is_rect_visible(ui.available_rect_before_wrap().with_max_y(ui.cursor().top() + 20.0)) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        ui.label(RichText::new(format!("{now}The defaults are already light; these give a little more back on an older PC.")).size(11.5).color(p.dim));
        ui.add_space(4.0);

        // The four choices together, as the two ends: everything as it comes, or the lightest.
        let lightest = !self.video_on && self.viz_style == OFF && self.bar_viz == 3 && self.calm;
        let default = self.video_on && !self.video_focus && self.viz_style != OFF && self.bar_viz == 1 && !self.calm;
        let mut preset = None;
        row_wide(ui, "Start from", "Lightest turns off videos and visualisers, and rests while you're elsewhere.", |ui| {
            preset = choice(ui, &["Default", "Lightest"], if default { 0 } else if lightest { 1 } else { usize::MAX });
        });
        if let Some(which) = preset {
            let light = which == 1;
            (self.video_on, self.video_focus, self.bar_viz, self.calm) = (!light, false, if light { 3 } else { 1 }, light);
            self.viz_style = if light { OFF } else { DEFAULT };
            let (bar, style, calm) = (self.bar_viz, self.viz_style, self.calm);
            config::update(|c| (c.video, c.video_focus, c.bar_viz, c.viz_style, c.calm) = (!light, false, bar, style, calm));
        }

        let mut video = None;
        row_cost(ui, "Music videos", Cost::High, "The official video instead of the cover: about 170 MB more and some CPU while it plays.", |ui| {
            video = choice(ui, &["Always", "When focused", "Off"], if !self.video_on { 2 } else if self.video_focus { 1 } else { 0 });
        });
        if let Some(at) = video {
            (self.video_on, self.video_focus) = (at != 2, at == 1);
            let (on, focus) = (self.video_on, self.video_focus);
            config::update(|c| (c.video, c.video_focus) = (on, focus));
        }

        let mut look = None;
        let names: Vec<&str> = LOOKS.iter().map(|(_, name)| *name).collect();
        row_cost(ui, "Visualiser", Cost::Medium, "The animation behind the cover on the Now Playing page: a percent or two of the CPU while it's open.", |ui| {
            look = choice(ui, &names, place(self.viz_style));
        });
        if let Some(at) = look {
            self.viz_style = LOOKS[at].0;
            let style = self.viz_style;
            config::update(|c| c.viz_style = style);
        }
        // The look chosen, drawn right here: it is otherwise only seen on Now Playing.
        ui.add_space(2.0);
        if self.viz_preview(ui) {
            self.open(ui.ctx(), crate::Nav::NowPlaying);
        }
        ui.add_space(4.0);

        // Now Playing's own visualiser, carried behind every page; with no look there is
        // nothing to draw.
        let look = self.viz_style != OFF;
        let about = if look { "Now Playing's visualiser, carried behind every page while a song plays." } else { "Pick a look above to draw it behind every page too." };
        let mut flip = false;
        line(ui, false, "Visualiser across the app", Some(Cost::Low), about, |ui| {
            ui.add_enabled_ui(look, |ui| flip = switch(ui, look && self.viz_wide));
        });
        if flip {
            self.viz_wide = !self.viz_wide;
            let on = self.viz_wide;
            config::update(|c| c.viz_wide = on);
        }

        let mut bar = None;
        row_wide(ui, "Player bar visualiser", "The spectrum behind the player bar. Under 1% of the CPU.", |ui| {
            bar = choice(ui, &["Wave", "Bars", "Off"], self.bar_viz.clamp(1, 3) as usize - 1);
        });
        if let Some(at) = bar {
            self.bar_viz = at as u8 + 1;
            let style = self.bar_viz;
            config::update(|c| c.bar_viz = style);
        }

        let mut calm = None;
        row_cost(ui, "Visualisers in the background", Cost::Small, "When noobify is in view but another window is focused. Pausing saves a percent or two.", |ui| {
            calm = choice(ui, &["Keep moving", "Pause"], self.calm as usize);
        });
        if let Some(at) = calm {
            self.calm = at == 1;
            let on = self.calm;
            config::update(|c| c.calm = on);
        }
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
                    _ if waiting => "Press the new keys, holding two of Ctrl, Alt and Shift. Esc keeps these.".to_owned(),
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

    fn settings_body(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = theme::pal();
        // Read once per frame drawn: other threads change it too (the folder picker).
        let cfg = config::load();
        ui.add_space(6.0);
        ui.label(RichText::new("Settings").size(26.0).family(theme::bold()).color(p.text));

        heading(ui, "PLAYBACK");
        row(ui, "Even out volume", "Plays every song at the same loudness, so none is much louder than the last.", |ui| {
            if switch(ui, cfg.level_volume) {
                youtube::set_levelling(!cfg.level_volume);
                config::update(|c| c.level_volume = !cfg.level_volume);
            }
        });
        row(ui, "Autoplay", "When your queue runs out, keeps going with songs like the last one.", |ui| {
            if switch(ui, cfg.autoplay) {
                config::update(|c| c.autoplay = !cfg.autoplay);
            }
        });
        if cfg.autoplay {
            row_wide(ui, "Autoplay sticks to", "Whether autoplay stays with the artist you were playing or finds others like them.", |ui| {
                if let Some(reach) = choice(ui, &["Same artist", "Both", "New artists"], cfg.reach.min(2) as usize) {
                    config::update(|c| c.reach = reach as u8);
                }
            });
        }
        self.equaliser_row(ui);
        work_offline_row(ui, ctx, &cfg);

        heading(ui, "SHORTCUTS");
        row(ui, "Work from anywhere", "Play, skip and set the volume from any app or game. Click a shortcut below to pick your own keys.", |ui| {
            if switch(ui, cfg.global_keys) {
                keys::stop_listening();
                config::update(|c| c.global_keys = !cfg.global_keys);
                crate::player::hotkeys_changed();
            }
        });
        if cfg.global_keys {
            self.anywhere_keys(ui, &cfg);
        } else {
            keys::stop_listening();
        }
        row(ui, "Media keys", "Your keyboard's or headset's play and skip keys, and Windows' media panel.", |ui| {
            if switch(ui, cfg.media_keys) {
                config::update(|c| c.media_keys = !cfg.media_keys);
                crate::player::hotkeys_changed();
            }
        });
        if ui.link("See every shortcut").on_hover_text("Ctrl+/ from anywhere in noobify").clicked() {
            self.shortcuts = true;
        }

        heading(ui, "RECOMMENDATIONS");
        let held = dig::skipped();
        let about = match held {
            0 => "Songs you skip early three times stop being suggested.".to_owned(),
            n => format!("Songs you skip early three times stop being suggested. {n} so far."),
        };
        row(ui, "Learn from skips", &about, |ui| {
            if switch(ui, cfg.skip_memory) {
                dig::set_skip_memory(!cfg.skip_memory);
                config::update(|c| c.skip_memory = !cfg.skip_memory);
            }
            if held > 0 && chip(ui, "Reset", false) {
                dig::forget_skips();
            }
        });
        let passed = dig::passed();
        let mut open = false;
        row(ui, "Not interested", "Artists, songs and crates you've marked Not interested. They're never suggested.", |ui| {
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
        if !cfg.hidden.is_empty() {
            let mut open = false;
            row(ui, "Hidden from your library", "Playlists you hid here. Nothing changes on Spotify.", |ui| {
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

        heading(ui, "NOW PLAYING");
        row(ui, "Lyrics", "Shows the words beside the cover when a song has them.", |ui| {
            if switch(ui, self.show_lyrics) {
                self.show_lyrics = !self.show_lyrics;
                let on = self.show_lyrics;
                config::update(|c| c.lyrics = on);
            }
        });
        row_wide(ui, "Highlight lyrics", "Word by word where the timing is known; otherwise line by line.", |ui| {
            if let Some(mode) = choice(ui, &["Line by line", "Word by word"], self.lyric_words.min(1) as usize) {
                self.lyric_words = mode as u8;
                config::update(|c| c.lyric_words = mode as u8);
            }
        });
        row(ui, "Sync lyrics and video", "If they run ahead of the sound (Bluetooth, a mixer), slide right until they match.", |ui| {
            let mut delay = crate::output::EXTRA_DELAY_MS.load(Ordering::Relaxed);
            let slider = ui.add(egui::Slider::new(&mut delay, -300..=800).step_by(10.0).suffix(" ms"));
            if slider.changed() {
                crate::output::EXTRA_DELAY_MS.store(delay, Ordering::Relaxed);
            }
            if slider.drag_stopped() || slider.lost_focus() {
                config::update(|c| c.sound_delay = delay);
            }
        });

        heading(ui, "APPEARANCE");
        let mut theme_picked = None;
        // Clear's glass needs Windows 11; elsewhere the hint says what it shows instead.
        let hint = match theme::LISTED.into_iter().find_map(theme::unavailable) {
            Some(why) => format!("Desktop follows your wallpaper. {why} Skyline's city is by catzz.work. Ctrl+T for the next."),
            None => "Desktop follows your wallpaper; Clear shows what's behind noobify through frosted glass. Skyline's city is by catzz.work. Ctrl+T for the next.".to_owned(),
        };
        let names = theme::LISTED.map(|t| theme::theme(t).name);
        let now = theme::LISTED.iter().position(|t| *t == cfg.theme).unwrap_or(0);
        row_wide(ui, "Theme", &hint, |ui| theme_picked = choice(ui, &names, now));
        if let Some(at) = theme_picked {
            self.set_theme(ctx, theme::LISTED[at]);
        }
        // (Clear without its glass is Desktop too.)
        if theme::wallpapered() {
            row(ui, "Moving video wallpapers", "With a Wallpaper Engine video wallpaper, the video plays behind noobify too. Off: its still picture.", |ui| {
                if switch(ui, cfg.moving_wallpaper) {
                    config::update(|c| c.moving_wallpaper = !cfg.moving_wallpaper);
                    crate::wallpaper::MOVING.store(!cfg.moving_wallpaper, Ordering::Relaxed);
                }
            });
            row(ui, "Wallpaper moves with the music", "It brightens a little on each kick and bass note.", |ui| {
                if switch(ui, cfg.wallpaper_beat) {
                    config::update(|c| c.wallpaper_beat = !cfg.wallpaper_beat);
                    crate::wallpaper::BEAT.store(!cfg.wallpaper_beat, Ordering::Relaxed);
                }
            });
        }
        row_wide(ui, "Font", "", |ui| {
            if let Some(font) = choice(ui, &["Segoe UI", "JetBrains", "Cascadia", "Bahnschrift"], cfg.font.min(3) as usize) {
                config::update(|c| c.font = font as u8);
                theme::install_fonts(ctx);
            }
        });
        // Applied at once: this page is its own preview.
        row_wide(ui, "Interface size", "Everything larger together: text, buttons, covers. Ctrl+= and Ctrl+- too.", |ui| {
            if let Some(size) = choice(ui, &crate::scale::NAMES, crate::scale::size() as usize) {
                crate::scale::set(ctx, size as u8);
            }
        });
        // The visualisers' colours: each song's vibe, one vibe kept for all, or the theme's.
        let kept = cfg.drift && crate::vibe::kept().is_some();
        let now = if !cfg.drift { 2 } else if kept { 1 } else { 0 };
        let about = match now {
            0 => "Visualisers take each song's colours and shift with its drops.",
            1 => "Visualisers keep the colours you pick, whatever plays.",
            _ => "Visualisers take the theme's colours.",
        };
        let mut way = None;
        row_wide(ui, "Visualiser colours", about, |ui| way = choice(ui, &["Each song's", "Pick one", "Theme's"], now));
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

        self.performance(ui);

        heading(ui, "CONNECTIONS");
        // (Empty, the name is Spotify's, or the Windows account's without it.)
        let mut named = None;
        row(ui, "Your name", "What the top-right corner calls you, and friends in a listening party with you.", |ui| named = field(ui, "profile-name", &cfg.profile_name, &self.profile_name(), false));
        if let Some(name) = named {
            config::update(|c| c.profile_name = name);
        }
        // The picture beside the name, here and in a listening party.
        let pictured = crate::profile::picture().is_some();
        let mut pick = None;
        row(ui, "Your picture", "Your mark in the top-right corner, and what friends in a listening party see beside your name. Kept small: a 64 px square.", |ui| {
            if chip(ui, if pictured { "Change" } else { "Pick a picture" }, !pictured) {
                pick = Some(true);
            }
            if pictured && chip(ui, "Remove", false) {
                pick = Some(false);
            }
        });
        if let Some(pick) = pick {
            self.pick_picture(ui.ctx(), pick);
        }
        let about = if self.no_spotify { "Adds your playlists, liked songs and Spotify's own mixes.".to_owned() } else { format!("Signed in as {}.", self.user) };
        let mut out = false;
        row(ui, "Spotify", &about, |ui| out = chip(ui, if self.no_spotify { "Connect" } else { "Sign out" }, self.no_spotify));
        if out {
            self.sign_out();
        }
        // Spotify's own record of past years (see `stats::import_spotify`): the guide
        // says where to get it, then picks it (see `stats::history_guide_ui`).
        row(ui, "Listening history", "Import your Spotify data export. Stays on this PC.", |ui| {
            if chip(ui, "Import…", false) {
                self.history_guide = true;
            }
        });
        // Spotify's recently played, kept in the stats each time Home is made (see
        // `stats::keep_recent`).
        row(ui, "Include plays from other Spotify devices", "Adds recent listens from your phone or other Spotify apps to your local stats.", |ui| {
            if switch(ui, cfg.keep_spotify_recent) {
                config::update(|c| c.keep_spotify_recent = !cfg.keep_spotify_recent);
            }
        });
        // Playlists, loved songs and listens from elsewhere (see `importers`). Apple
        // Music's library file on this PC is only looked for, never read, until asked.
        let found = crate::importers::found_library();
        let mut import = None;
        row(ui, "Apple Music & other libraries", "Apple Music's Library.xml, a CSV of songs, or Apple's privacy export. Stays on this PC.", |ui| {
            if chip(ui, "Import\u{2026}", false) {
                import = Some(None);
            }
            if let Some(file) = &found {
                if chip(ui, "Found your iTunes/Apple Music library \u{2014} Import", false) {
                    import = Some(Some(vec![file.clone()]));
                }
            }
        });
        if let Some(paths) = import {
            self.import_library(&ctx, paths);
        }
        if crate::discord::available() {
            let linked = crate::discord::LINKED.load(Ordering::Relaxed);
            let about = match (cfg.discord, linked) {
                (false, _) => "Shows the song you're playing on your Discord profile.",
                (true, true) => "Connected. Friends can't see it? Discord → Activity Privacy → Share my activity.",
                (true, false) => "Waiting for Discord to open on this PC.",
            };
            row(ui, "Discord status", about, |ui| {
                if switch(ui, cfg.discord) {
                    config::update(|c| c.discord = !cfg.discord);
                }
            });
            if cfg.discord {
                row(ui, "Show when I'm browsing noobify", "\"Browsing music\" while nothing plays. Never what you look at.", |ui| {
                    if switch(ui, cfg.discord_browsing) {
                        config::update(|c| c.discord_browsing = !cfg.discord_browsing);
                    }
                });
            }
        }
        // Stats on the Discord profile, only for those who connect it (see `discord_link`).
        let mut widget = false;
        if crate::discord::available() && crate::discord_link::READY {
            let (about, connected) = crate::discord_link::about();
            let mut pressed = false;
            row(ui, "Discord profile widget", &about, |ui| pressed = chip(ui, if connected { "Disconnect" } else { "Connect" }, !connected));
            match (pressed, connected) {
                (true, true) => crate::discord_link::disconnect(),
                (true, false) => crate::discord_link::connect(),
                _ => {}
            }
            widget = connected;
        }
        // (Also under the reaction picker, in a party.)
        let reactions = crate::reactions::shown();
        row(ui, "Show reactions in parties", "The hearts and emoji friends send in a listening party float up on your screen. You can send yours either way.", |ui| {
            if switch(ui, reactions) {
                crate::reactions::set_shown(!reactions);
            }
        });
        self.party_stats_rows(ui, &cfg, widget);
        let mut sound = None;
        row(ui, "SoundCloud", "Your SoundCloud likes and playlists in your library. Type your profile name or paste its link.", |ui| sound = field(ui, "sc-user", &cfg.soundcloud_user, "profile name or link", false));
        if let Some(text) = sound {
            match youtube::sound_profile(&text) {
                Some(_) | None if text.is_empty() => config::update(|c| c.soundcloud_user.clear()),
                Some(name) => config::update(|c| c.soundcloud_user = name),
                None => self.toast = Some((std::time::Instant::now(), "That is not a SoundCloud profile name or link".into())),
            }
            (self.sc_asked, self.sc_cards) = (false, Vec::new());
        }
        self.lastfm_rows(ui, ctx, &cfg, false);

        self.music_folders(ui, ctx, &cfg);

        heading(ui, "STORAGE");
        let held = crate::bank::held();
        let size = |bytes: u64| if bytes < 1_000_000_000 { format!("{} MB", bytes / 1_000_000) } else { format!("{:.1} GB", bytes as f64 / 1e9) };
        let about = format!(
            "Songs start instantly from here: {} songs, {}. Saved, liked and most played always stay ({}, {}).{}",
            held.songs,
            size(held.bytes),
            held.kept,
            size(held.kept_bytes),
            match crate::bank::limit_for(cfg.bank_gb, held.bytes) {
                (room, true) => format!(" Your drive is nearly full, so it keeps to {} for now.", size(room)),
                _ => String::new(),
            }
        );
        let mut cleared = None;
        row_wide(ui, "Song bank", &about, |ui| {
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
        row_wide(ui, "When the bank is full", "Make room drops the songs you've gone longest without. Keep only saved keeps saved and liked.", |ui| {
            if let Some(i) = choice(ui, &["Make room", "Keep only saved"], cfg.bank_full.min(1) as usize) {
                config::update(|c| c.bank_full = i as u8);
                crate::bank::again();
            }
            ui.add_space(10.0);
            if chip(ui, "Clear all but saved", false) {
                crate::pool::spawn(crate::bank::clear_unsaved);
                cleared = Some("Cleared all but your saved and liked songs");
            }
        });
        let about = format!("Covers, lyrics and pages kept to open at once: {:.0} MB. Covers keep to {:.1} GB, a twentieth of the bank; lyrics go after 6 months unplayed.", crate::art::disk_bytes() as f64 / 1e6, crate::art::disk_limit(cfg.bank_gb) as f64 / 1e9);
        row(ui, "Covers, lyrics and pages", &about, |ui| {
            if chip(ui, "Clear", false) {
                crate::art::clear_disk();
                let _ = std::fs::remove_dir_all(config::dir().join("pages"));
                let _ = std::fs::remove_dir_all(config::dir().join("lyrics"));
                cleared = Some("Saved covers, lyrics and pages cleared");
            }
        });
        if let Some(what) = cleared {
            self.toast = Some((std::time::Instant::now(), what.into()));
        }
        let folder = youtube::exports();
        row(ui, "Downloads", &format!("Songs you download go to {}.", folder.display()), |ui| {
            if chip(ui, "Change", false) {
                let (start, ctx) = (folder.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    if let Some(picked) = rfd::FileDialog::new().set_directory(&start).pick_folder() {
                        config::update(|c| c.download_dir = picked.display().to_string());
                        ctx.request_repaint();
                    }
                });
            }
            if chip(ui, "Open", false) {
                reveal(&folder);
            }
        });

        updates(ui, ctx, &cfg);
        let mut show = false;
        row(ui, "What's new", "What changed in this version and the ones before.", |ui| show = chip(ui, "Show", false));
        if show {
            self.news = Some(String::new());
        }
        let mut tour = false;
        row(ui, "Tour", "A minute's look around noobify, step by step.", |ui| tour = chip(ui, "Take the tour again", false));
        if tour {
            self.open_tour();
        }

        // For the few who want them: keys and tokens of their own.
        heading(ui, "ADVANCED");
        if !cfg.soundcloud_user.is_empty() {
            let mut token = None;
            row(ui, "SoundCloud token", "For private likes and playlists: the oauth_token cookie from soundcloud.com.", |ui| token = field(ui, "sc-token", &cfg.soundcloud_token, "optional", true));
            if let Some(text) = token {
                config::update(|c| c.soundcloud_token = text);
                (self.sc_asked, self.sc_cards) = (false, Vec::new());
            }
        }
        let mut discogs = None;
        row(ui, "Discogs token", "Free from discogs.com/settings/developers. Makes digging faster.", |ui| discogs = field(ui, "discogs-token", &cfg.discogs_token, "optional", true));
        if let Some(text) = discogs {
            config::update(|c| c.discogs_token = text);
        }
        self.lastfm_rows(ui, ctx, &cfg, true);
        let mut own = None;
        row(ui, "Own Spotify app", &format!("Leave empty, or your own Spotify app's Client ID (redirect URI {}).", crate::auth::REDIRECT_URI), |ui| own = field(ui, "own-app", &cfg.own_app_id, "Client ID", false));
        if let Some(text) = own {
            let text = text.trim().to_owned();
            if text.is_empty() || crate::auth::is_client_id(&text) {
                config::update(|c| c.own_app_id = text);
            }
        }
        let data = config::dir();
        row(ui, "noobify's files", "Your settings, history and song bank.", |ui| {
            if chip(ui, "Open", false) {
                reveal(&data);
            }
        });
    }

    /// The equaliser: one of its shapes from a list, or Custom, which shows its bands.
    /// Sharing one's stats with friends in a party (see `member_stats`), and what one's
    /// stats card shows: the same choice there as on the Discord widget (`widget`: it is
    /// connected), so it is made once.
    fn party_stats_rows(&mut self, ui: &mut Ui, cfg: &config::Config, widget: bool) {
        let sharing = cfg.party_stats.on;
        row(ui, "Share my stats in parties", "Friends in a listening party with you can right-click you to see your stats card. Your noobify answers them each time: nothing is kept anywhere.", |ui| {
            if switch(ui, sharing) {
                config::update(|c| c.party_stats.on = !sharing);
            }
        });
        if sharing {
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
            let mut pick = None;
            row(ui, "Showcased playlist", "One of your playlists, on your stats card for friends to see.", |ui| {
                let words = now.as_ref().map_or("None", |s| s.name.as_str());
                egui::ComboBox::from_id_salt("showcase").selected_text(words).width(170.0).truncate().show_ui(ui, |ui| {
                    if ui.selectable_label(now.is_none(), "None").clicked() {
                        pick = Some(None);
                    }
                    for c in &own {
                        if ui.selectable_label(now.as_ref().is_some_and(|s| s.id == c.id), &c.name).clicked() {
                            pick = Some(Some(showcase(c)));
                        }
                    }
                });
            });
            if let Some(pick) = pick {
                config::update(move |c| c.party_stats.showcase = pick);
            }
        }
        if !sharing && !widget {
            return;
        }
        let about = match (sharing, widget) {
            (true, true) => "The same on your stats card in parties and on your Discord widget. A change goes to Discord within ten minutes.",
            (true, false) => "What friends in a party see on your stats card.",
            _ => "On your Discord widget. A change goes to Discord within ten minutes.",
        };
        row_wide(ui, "What your stats show", about, |ui| {
            // (The top playlist is only the widget's: the card has the one showcased.)
            let items: Vec<(&str, &str)> = crate::discord_link::ITEMS.into_iter().filter(|(item, _)| widget || *item != "top_playlist").collect();
            // (Laid out from the right edge, they go in backwards, as `choice`'s.)
            let rtl = ui.layout().prefer_right_to_left();
            for (item, name) in (0..items.len()).map(|i| items[if rtl { items.len() - 1 - i } else { i }]) {
                let on = crate::discord_link::shown(item);
                if chip(ui, name, on) {
                    crate::discord_link::show(item, !on);
                }
            }
        });
    }

    fn equaliser_row(&mut self, ui: &mut Ui) {
        let presets = crate::eq::PRESETS;
        let shaping = self.unfolded == Unfolded::Equaliser;
        let now = if !self.eq_on { "Off".to_owned() } else if shaping { "Custom".to_owned() } else { presets.iter().find(|(n, shape)| *shape == self.eq && *n != "Flat").map_or("Custom".to_owned(), |(n, _)| n.to_string()) };
        let (mut pick, mut custom) = (None, false);
        row(ui, "Equaliser", "Shapes the sound: more bass, clearer voices, and so on.", |ui| {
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
        if self.eq_dirty && !ui.input(|i| i.pointer.any_down()) {
            self.eq_dirty = false;
            let (on, gains) = (self.eq_on, self.eq);
            config::update(|c| (c.eq_on, c.eq) = (on, gains));
        }
    }

    /// Last.fm: scrobbling under Connections once its keys are in, the keys themselves
    /// under Advanced (`keys`).
    fn lastfm_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config, keys: bool) {
        if keys {
            let (mut key, mut secret) = (None, None);
            row(ui, "Last.fm API key", "From last.fm/api. Lets autoplay use what Last.fm listeners play alongside a song.", |ui| key = field(ui, "lastfm-key", &cfg.lastfm_key, "API key", false));
            if let Some(text) = key {
                config::update(|c| c.lastfm_key = text);
            }
            if !cfg.lastfm_key.is_empty() {
                row(ui, "Last.fm shared secret", "Needed to scrobble. It comes with the API key.", |ui| secret = field(ui, "lastfm-secret", &cfg.lastfm_secret, "shared secret", true));
                if let Some(text) = secret {
                    config::update(|c| c.lastfm_secret = text);
                }
            }
            return;
        }
        if cfg.lastfm_key.is_empty() || cfg.lastfm_secret.is_empty() {
            return;
        }
        let user = crate::lastfm::user();
        let about = user.as_ref().map_or("Sends the songs you play to your Last.fm profile once connected.".to_owned(), |name| format!("Sending your plays to {name}."));
        let (mut flip, mut link) = (false, false);
        row(ui, "Last.fm", &about, |ui| {
            if user.is_some() {
                flip = switch(ui, cfg.scrobble);
            }
            link = chip(ui, if user.is_some() { "Disconnect" } else { "Connect" }, false);
        });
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
                            crate::open_link(&page);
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
    row(ui, "Work offline", "Keeps noobify off the internet. Only songs on this PC and downloaded songs play; nothing is looked up, downloaded or shared until you turn this off.", |ui| {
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

/// The version, what is known about a newer one, and what can be done about it.
fn updates(ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
    use update::State;
    heading(ui, "UPDATES");
    let state = update::state();
    let installed = update::installed();
    // (Working offline, nothing is looked for: said so, in place of what a look found.)
    let working_offline = crate::net::working_offline();
    let about = if working_offline && matches!(state, State::Unchecked | State::Checking | State::Current | State::Failed(_)) { "Not checked while working offline.".to_owned() } else { state.words() };
    row(ui, &format!("noobify {}", update::label(update::CURRENT)), &about, |ui| {
        match &state {
            State::Ready(m) if update::older(&m.version) && !update::going_back(&m.version) => {
                if chip(ui, "Stay on this version", false) {
                    update::stay();
                }
                if chip(ui, "Restart to go back", true) {
                    update::restart();
                }
            }
            State::Ready(m) if chip(ui, if update::going_back(&m.version) { "Restart to go back" } else { "Restart to update" }, true) => update::restart(),
            State::Held(_) if chip(ui, "Update", true) => update::resume(),
            State::Available(_) if installed && chip(ui, "Download", true) => update::download_now(),
            State::Available(m) if !installed && m.page.starts_with("https://") && chip(ui, "Download page", true) => ctx.open_url(egui::OpenUrl::new_tab(&m.page)),
            State::Blocked(_) if chip(ui, "Why?", false) => ctx.open_url(egui::OpenUrl::new_tab(update::BLOCKED_HELP)),
            State::NotInstalled(m) if chip(ui, if update::hosted() { "Download page" } else { "Get it on GitHub" }, true) => ctx.open_url(egui::OpenUrl::new_tab(update::page_of(m))),
            _ => {}
        }
        let busy = matches!(state, State::Checking | State::Downloading(..));
        if !busy && !working_offline && state != State::Off && chip(ui, if matches!(state, State::Failed(_) | State::NotInstalled(_)) { "Try again" } else { "Check for updates" }, false) {
            update::check_now();
        }
    });
    if let State::Available(m) | State::Downloading(m, _) | State::Ready(m) | State::Held(m) = &state
        && !m.notes.trim().is_empty()
    {
        ui.label(RichText::new(m.notes.trim()).size(11.5).color(theme::pal().dim));
    }
    if update::can_go_back() {
        older_versions(ui, ctx, &state);
    }
    if state != State::Off && installed {
        row(ui, "Update automatically", "Downloads new versions by itself, ready for your next restart. Off: it only tells you.", |ui| {
            if switch(ui, cfg.update_auto) {
                let on = !cfg.update_auto;
                config::update(|c| c.update_auto = on);
            }
        });
    }
    if state != State::Off && update::has_experimental() {
        let about = if update::experimental(update::CURRENT) {
            if update::past_floor() {
                "Early versions with new features, before everyone gets them: they can have bugs. Off: goes back to the newest stable version, keeping your library and settings."
            } else {
                "Early versions with new features, before everyone gets them: they can have bugs. Off: this version stays until stable 0.5.0 is out, then updates to it."
            }
        } else {
            "Early versions with new features, before everyone gets them: they can have bugs. You can go back to the stable version any time by turning this off."
        };
        row(ui, "Experimental updates", about, |ui| {
            if switch(ui, cfg.update_experimental) {
                update::set_experimental(!cfg.update_experimental);
            }
        });
    }
}

/// "Install an older version": the past releases there are to go back to, each with
/// the line its notes sum it up in, opened under the row.
fn older_versions(ui: &mut Ui, ctx: &egui::Context, state: &update::State) {
    use update::{Older, State};
    let p = theme::pal();
    let open_id = egui::Id::unique("settings-older-versions");
    // (`--releases` is a look at the list: it starts open.)
    let mut open = ctx.data(|d| d.get_temp(open_id)).unwrap_or_else(|| crate::args::all().any(|a| a == "--releases"));
    if open && update::older_versions() == Older::Unasked {
        update::look_for_older();
    }
    row(ui, "Older versions", "Go back to an earlier noobify if this one gives you trouble. Your library and settings are kept, and updates wait until you choose to update.", |ui| {
        if chip(ui, if open { "Close" } else { "Install an older version\u{2026}" }, false) {
            open = !open;
        }
    });
    ctx.data_mut(|d| d.insert_temp(open_id, open));
    // Going back that didn't happen is said here until it does, whether the list is
    // open or not.
    if let Some(failed) = update::back_failed() {
        let mut retry = false;
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(crate::said::short(&failed.why, update::host())).size(12.0).color(p.accent)).wrap());
        });
        ui.horizontal(|ui| retry = chip(ui, "Try again", true));
        if retry {
            update::retry_back(failed.version);
        }
    }
    if !open {
        return;
    }
    // The version picked, waiting for the listener to say yes to what going back means.
    // (`--confirm-back <version>` starts with it asked, for a look.)
    let confirm_id = egui::Id::unique("settings-older-versions-confirm");
    let mut confirm: Option<String> = ctx.data(|d| d.get_temp(confirm_id)).unwrap_or_else(|| crate::args::all().skip_while(|a| a != "--confirm-back").nth(1));
    // One thing at a time: nothing is picked while an update is being fetched or one
    // is ready to install.
    let busy = matches!(state, State::Checking | State::Downloading(..) | State::Ready(_));
    let mut picked: Option<update::Past> = None;
    let (mut again, mut cancel) = (false, false);
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match update::older_versions() {
            Older::Unasked | Older::Looking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Looking up the older versions\u{2026}").size(12.0).color(p.dim));
                });
            }
            Older::Failed(why) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::said::short(&why, update::host())).size(12.0).color(p.dim));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| again = chip(ui, "Try again", false));
                });
            }
            Older::Found(past) => {
                if past.is_empty() {
                    ui.label(RichText::new(format!("There's no older version to go back to: noobify goes back as far as {}.", update::FLOOR)).size(12.0).color(p.dim));
                }
                for (i, one) in past.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(4.0);
                    }
                    // (Each the same height, with a summary or without.)
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)), |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if chip(ui, "Install", false) {
                                confirm = Some(one.version.clone());
                            }
                        });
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
                            ui.add(egui::Label::new(RichText::new(update::going_back_to(&one.version)).size(12.0).color(p.text)).wrap());
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.add_enabled_ui(!busy, |ui| {
                                    if chip(ui, &format!("Install {}", one.version), true) {
                                        picked = Some(one.clone());
                                    }
                                });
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
        update::go_back(one);
    }
}

/// A list of things set aside (id and name), each with a button to take it back, and
/// one for all of them. `Some(Some(id))` for one, `Some(None)` for all.
fn taken_back(ui: &mut Ui, id: &str, items: &[(String, String)], word: &str) -> Option<Option<String>> {
    let p = theme::pal();
    let mut back = None;
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(id).max_height(200.0).show(ui, |ui| {
            for (key, name) in items {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name.chars().take(60).collect::<String>()).size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if chip(ui, word, false) {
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

#[cfg(test)]
mod tests {
    #[test]
    fn choices_that_leave_the_words_no_room_go_under_them() {
        use super::stacks;
        // A narrow window: always under.
        assert!(stacks(600.0, 0.0));
        // Wide, with a small control (a switch): beside.
        assert!(!stacks(900.0, 44.0));
        // Wide, but seven chips taking nearly all of it (the stats row): under, so its
        // words aren't squeezed to a letter a line.
        assert!(stacks(900.0, 780.0));
        // Not yet drawn: beside, measured as it is drawn.
        assert!(!stacks(900.0, 0.0));
    }
}
