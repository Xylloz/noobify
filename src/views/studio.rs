//! The saved themes' shelf as it is asked about: naming one, deleting it, sending it as a
//! file and, before one from a file is let in, what it looks like and what it would bring
//! (see `themes` and `pack`). And Party Mode, which any of three places turns on.

use super::*;
use crate::layers::{self, Piece};
use crate::pack::{self, Opened};
use crate::themes::{self, Look, Saved};
use crate::wall::{self, Extras, Now, Wall};
use std::path::{Path, PathBuf};

/// The one thing asked at a time.
#[derive(Default)]
pub(crate) enum Studio {
    #[default]
    None,
    /// A name typed for the look there is now, or for the saved theme `id`.
    Name { id: Option<String>, name: String },
    Delete(Saved),
    /// Sent as a file, with the author's name if one is typed.
    Send { saved: Saved, author: String, link: Option<Now> },
    /// From a file: shown before anything of it is kept, and which parts of it to wear.
    Ask(Box<Opened>, egui::TextureHandle, [bool; 5]),
    /// The look there is now, as a picture to share.
    Card { name: String, author: String, note: String, link: Option<Now>, seen: Seen },
    /// Parts of another theme over the look there is.
    Mix { theirs: Option<Theirs>, taken: [bool; 5], seen: Seen },
    Working(&'static str),
}

/// The theme parts are taken from: one of noobify's own, or a saved one with its id.
#[derive(Clone)]
pub(crate) struct Theirs {
    name: String,
    id: String,
    look: Look,
}

/// A look drawn small in a dialog, worked out off this thread each time it is another.
#[derive(Default)]
pub(crate) struct Seen {
    of: Option<Look>,
    asked: u64,
    drawn: Option<egui::TextureHandle>,
}

pub(crate) enum Said {
    Opened(Result<Box<Opened>, String>),
    /// In and saved: worn from now on, or those parts of it that were asked for.
    Kept(Result<Saved, String>, [bool; 5]),
    /// What the dialog that asked for it (by its number) is to show.
    Drawn(u64, image::RgbImage),
    /// Written there; or no place was picked.
    Sent(Result<Option<PathBuf>, String>),
}

impl Studio {
    pub(super) fn asks(&self) -> bool {
        !matches!(self, Studio::None)
    }
}

/// Whether `path` is a theme's file, by its name (what is in it is read once it is let go).
pub(super) fn is_theme(path: &Path) -> bool {
    path.extension().is_some_and(|x| x.eq_ignore_ascii_case(pack::EXT))
}

/// Whether `path` can be a theme's card, by its name.
fn is_card(path: &Path) -> bool {
    path.extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))
}

/// Whether all of `paths` are themes or pictures that can be one. (A cover among songs is
/// the songs'.)
pub(super) fn all_themes(paths: &[PathBuf]) -> bool {
    !paths.is_empty() && paths.iter().all(|p| is_theme(p) || is_card(p))
}

/// Text in a dialog, on as many lines as it needs.
fn words(ui: &mut Ui, text: impl Into<String>, size: f32, ink: Color32) {
    ui.add(Label::new(RichText::new(text).size(size).color(ink)).wrap());
}

fn heading(ui: &mut Ui, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text).size(17.0).strong().family(theme::bold()).color(pal().text)).wrap());
    ui.add_space(8.0);
}

/// What a theme from a file would bring, in the order it matters.
fn brings(o: &Opened) -> Vec<String> {
    use crate::react::Beats;
    use crate::theme::Behind;
    let mut out = vec![format!("Based on {}", theme::theme(o.look.colors.kept.unwrap_or(o.look.theme)).name)];
    out.push(match (&o.media, o.look.backdrop) {
        (Some(m), _) => format!("Its own {}, {}", if m.moves { "looping backdrop, silent" } else { "picture" }, parcel::size_said(m.bytes.len() as u64)),
        (None, Behind::Desktop) => "Your desktop behind it".into(),
        (None, Behind::Glass) => "Clear Glass".into(),
        _ => "Its plain background".into(),
    });
    let r = &o.look.media.react;
    if o.media.is_some() && (r.kick > 0 || r.wash || r.drift || r.energy || r.beats != Beats::Off) {
        out.push("Moves with the music".into());
    }
    if o.look.motion.way != crate::hue::Way::Static {
        out.push(format!("Color motion: {}", o.look.motion.way.name()));
    }
    if !o.look.feel.is_default() {
        out.push("Its own corners, spacing or borders".into());
    }
    if let Some(font) = &o.look.font {
        // (Its name is all there is of it in the file.)
        out.push(if crate::fonts::is_built_in(font) { format!("Font: {font}") } else { format!("Font: {font}, if this computer has it") });
    }
    out
}

/// The wallpaper a theme over `backdrop` goes with: its own, else what Wallpaper Engine shows
/// now. None where the desktop isn't what is behind it.
fn link_of(backdrop: theme::Behind, own: Option<&Wall>) -> Option<Now> {
    if !wall::seen_behind(backdrop) {
        return None;
    }
    own.cloned().map(Now::Shared).or_else(wall::now)
}

/// The note left with a theme and the wallpaper it goes with, to write and to take off.
/// Whether they can be sent as they are.
fn extras_ui(ui: &mut Ui, note: &mut String, link: &mut Option<Now>) -> bool {
    ui.add_space(6.0);
    let box_ = ui.add(egui::TextEdit::multiline(note).hint_text("A note for whoever gets it (optional)").char_limit(wall::NOTE_MOST).desired_rows(2).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
    if box_.changed() && note.contains(['\n', '\r']) {
        *note = note.replace(['\n', '\r'], " ");
    }
    let sends = !pack::leads_out(&serde_json::Value::String(wall::tidy_note(note)));
    if !sends {
        ui.add_space(4.0);
        words(ui, "A note can't have a link or a path in it.", 12.5, theme::danger());
    }
    match link {
        Some(Now::Shared(w)) => {
            ui.add_space(8.0);
            if pill_off(ui, &format!("Wallpaper Engine: {}", w.title)) {
                *link = None;
            }
        }
        _ => {}
    }
    sends
}

/// What is said of a wallpaper that stays here, right over the buttons.
fn stays_ui(ui: &mut Ui, link: Option<&Now>) {
    if let Some(Now::Local(title)) = link {
        ui.add_space(10.0);
        words(ui, wall::local_note(title), 13.0, pal().text);
    }
}

/// Something attached, with a cross that takes it off. Whether it was clicked.
fn pill_off(ui: &mut Ui, said: &str) -> bool {
    let p = pal();
    let font = theme::font(12.5);
    let most = ui.available_width();
    let mut job = egui::text::LayoutJob::simple_singleline(theme::drawable(ui.ctx(), said, &font).into_owned(), font, p.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(most - 42.0);
    let galley = ui.painter().layout_job(job);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 42.0, 28.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, said));
    ui.painter().rect(rect, 14.0, p.accent.gamma_multiply(0.14), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    ui.painter().galley(snap(ui, Rect::from_min_size(pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley.size())).min, galley, p.text);
    let cross = Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(24.0, 24.0));
    let off = party::plate(ui, cross, "take-off", "\u{f00d}", 12.0, p.dim, "Leave the wallpaper out").clicked();
    resp.on_hover_text("Whoever gets the theme can find this wallpaper too. Only its name and number go along, nothing of the wallpaper itself.");
    off
}

/// A theme's wallpaper, and the one thing to do about it here: put it on if Wallpaper Engine
/// has it, else its page. What is to be said of what was clicked.
pub(crate) fn wall_ui(ui: &mut Ui, wall: &Wall) -> Option<String> {
    let mut said = None;
    ui.add(Label::new(RichText::new(format!("Made for {} in Wallpaper Engine", wall.title)).size(12.5).color(pal().dim)).wrap());
    let here = wall.here();
    if here {
        words(ui, "Applying it changes your desktop right away. The theme works without it.", 12.5, pal().dim);
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if here {
            if chip_response(ui, "Apply in Wallpaper Engine", false).on_hover_text("Puts it on your desktop, on the screen Wallpaper Engine picks").clicked() {
                said = Some(if wall.put_on() { format!("Asked Wallpaper Engine for {}", wall.title) } else { "Wallpaper Engine couldn't be asked for it".into() });
            }
        } else if let Some(page) = wall.page() {
            if chip_response(ui, "Open in Steam Workshop", false).on_hover_text(&page).clicked() {
                wall.open_page();
            }
            if chip_response(ui, "Copy link", false).on_hover_text(&page).clicked() {
                ui.ctx().copy_text(page);
                said = Some("Link copied".into());
            }
        } else {
            ui.label(RichText::new("It comes with Wallpaper Engine, which isn't on this computer.").size(12.5).color(pal().dim));
        }
    });
    said
}

/// What was found of a theme from anyone: that it leads nowhere, or where to.
fn checked(extras: &Extras) -> &'static str {
    match extras.wall.as_ref().and_then(Wall::page) {
        Some(_) => "Checked: a safe theme file, no sound. It names one wallpaper on Steam Workshop, which opens only if you click below. The theme is not on this computer until you add it.",
        None => "Checked: no links, no sound, nothing but a theme. It is not on this computer until you add it.",
    }
}

/// The parts of a theme to take, each to turn on or off.
fn pieces(ui: &mut Ui, taken: &mut [bool; 5]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 2.0);
        for (piece, on) in Piece::ALL.into_iter().zip(taken) {
            if tick(ui, piece.name(), *on) {
                *on = !*on;
            }
        }
    });
}

/// A box to tick, its words beside it. Whether it was clicked.
fn tick(ui: &mut Ui, label: &str, on: bool) -> bool {
    const BOX: f32 = 16.0;
    let p = pal();
    let galley = ui.painter().layout_no_wrap(label.to_owned(), theme::font(13.0), p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(BOX + 7.0 + galley.size().x, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, label));
    let look = theme::control_look(on, resp.hovered(), resp.is_pointer_button_down_on());
    let at = snap(ui, Rect::from_min_size(pos2(rect.left(), rect.center().y - BOX / 2.0), vec2(BOX, BOX)));
    ui.painter().rect(at, 4.0, if on { look.fill } else { Color32::TRANSPARENT }, Stroke::new(1.0, look.edge), egui::StrokeKind::Inside);
    if on {
        icon_at(ui, at.center(), "\u{f00c}", 10.0, look.ink);
    }
    if resp.has_focus() {
        ring_for_keys(ui, at, 4.0, false);
    }
    ui.painter().galley(pos2(at.right() + 7.0, snap(ui, Rect::from_center_size(rect.center(), galley.size())).top()), galley, p.text);
    resp.clicked()
}

/// A picture of a look across a dialog, or the room for it while it is drawn.
fn shown_look(ui: &mut Ui, tex: Option<&egui::TextureHandle>, width: f32) {
    let p = pal();
    let size = tex.map_or(vec2(16.0, 9.0), |t| t.size_vec2());
    let (rect, art) = ui.allocate_exact_size(vec2(width, (width * size.y / size.x.max(1.0)).min(270.0)), Sense::hover());
    art.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "What the theme looks like"));
    match tex {
        Some(tex) => egui::Image::new((tex.id(), rect.size())).uv(crate::surface::view(size, rect.size(), 1.0, [0.5, 0.5])).corner_radius(8).paint_at(ui, rect),
        None => drop(ui.painter().rect_filled(rect, 8, p.hover)),
    }
    ui.painter().rect_stroke(rect, 8, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    ui.add_space(12.0);
}

fn texture(ctx: &egui::Context, img: &image::RgbImage) -> egui::TextureHandle {
    ctx.load_texture("theme-preview", egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img), egui::TextureOptions::LINEAR)
}

/// The look `taken` parts of `theirs` make of the one there is.
fn mix_of(theirs: &Theirs, taken: [bool; 5]) -> Look {
    let mut cfg = config::load();
    layers::remix(&mut cfg, &theirs.look, &theirs.id, taken);
    Look::of(&cfg)
}

/// What was picked in a list of themes.
pub(crate) enum Pick {
    Theme(u8),
    Saved(Saved),
    /// The look there was before a saved theme was picked.
    Before(Look),
}

/// Three dots in a theme's colours: its background and its two accents, each over the last.
pub(crate) fn dots(ui: &Ui, left: egui::Pos2, swatch: [Color32; 3], edge: Color32) {
    for (i, c) in swatch.into_iter().enumerate() {
        ui.painter().circle(pos2(left.x + 5.0 + i as f32 * 6.5, left.y), 5.0, c, Stroke::new(1.0, edge.gamma_multiply(0.45)));
    }
}
pub(crate) const DOTS: f32 = 23.0;

/// Every theme to pick from, saved ones first, the one there is lit.
pub(crate) fn theme_menu(ui: &mut Ui, cfg: &config::Config) -> Option<Pick> {
    let p = pal();
    let saved = themes::all();
    let worn = saved.iter().find(|s| s.id == cfg.saved_theme);
    let mut pick = None;
    let one = |ui: &mut Ui, name: &str, swatch: [Color32; 3], on: bool, tip: Option<&str>| {
        let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        let mut hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
        hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        if let Some(tip) = tip {
            hit = hit.on_hover_text(tip);
        }
        if hit.hovered() || on {
            ui.painter().rect_filled(row, 6.0, if on { p.accent.gamma_multiply(0.22) } else { p.hover });
        }
        if hit.has_focus() {
            ring_for_keys(ui, row, 6.0, false);
        }
        dots(ui, pos2(row.left() + 8.0, row.center().y), swatch, p.text);
        text_in(ui, Rect::from_min_max(pos2(row.left() + 16.0 + DOTS, row.top()), pos2(row.right() - 8.0, row.bottom())), name, 13.0, if on { p.accent } else { p.text });
        hit.clicked()
    };
    let title = |ui: &mut Ui, words: &str| {
        ui.label(RichText::new(words).size(11.0).family(theme::bold()).color(p.dim));
        ui.add_space(2.0);
    };
    let room = (ui.ctx().content_rect().height() - 180.0).clamp(160.0, 520.0);
    egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        if !saved.is_empty() || cfg.look_before.is_some() {
            title(ui, "Your saved themes");
            for s in saved.iter() {
                if one(ui, &s.name, s.look.swatch(), worn.is_some_and(|w| w.id == s.id), None) {
                    pick = Some(Pick::Saved(s.clone()));
                }
            }
            if let Some(before) = cfg.look_before.as_ref().filter(|b| **b != Look::of(cfg)) {
                if one(ui, "Before: not saved", before.swatch(), false, Some("The look you had before you picked a saved theme")) {
                    pick = Some(Pick::Before(before.clone()));
                }
            }
            ui.add_space(8.0);
            title(ui, "Built-in");
        }
        for n in theme::LISTED {
            let t = theme::theme(n);
            let why = if n == 6 { theme::no_glass() } else { None };
            if one(ui, t.name, t.swatch, worn.is_none() && cfg.theme_colors.kept.is_none() && cfg.theme == n, why) {
                pick = Some(Pick::Theme(n));
            }
        }
    });
    pick
}

/// The name of the theme there is: a saved one's, or its own.
pub(crate) fn theme_name(cfg: &config::Config) -> String {
    themes::by_id(&cfg.saved_theme).map_or_else(|| theme::theme(cfg.theme_colors.kept.unwrap_or(cfg.theme)).name.to_owned(), |s| s.name)
}

impl App {
    /// Puts on what was picked in `theme_menu`.
    pub(crate) fn pick_theme(&mut self, ctx: &egui::Context, pick: Pick) {
        match pick {
            Pick::Theme(n) => self.set_theme(ctx, n),
            Pick::Saved(s) => {
                themes::pick(&s);
                self.look_changed(ctx);
            }
            Pick::Before(look) => self.wear(ctx, &look, ""),
        }
    }

    /// The settings have another look: draws it, its font too.
    pub(crate) fn look_changed(&mut self, ctx: &egui::Context) {
        self.settings.theme_changed();
        theme::install_fonts(ctx);
        self.retheme(ctx);
        ctx.request_repaint();
    }

    fn toast_now(&mut self, words: impl Into<String>) {
        self.toast = Some((std::time::Instant::now(), words.into()));
    }

    /// Party Mode on or off, wherever it was asked for: kept, and said.
    pub(crate) fn set_party_mode(&mut self, on: bool) {
        crate::hue::set_party(on);
        config::update(|c| c.party_mode = on);
        self.toast_now(match (on, theme::still()) {
            (true, false) => "Party mode on \u{2014} click logo 5\u{d7} to turn off",
            (true, true) => "Party mode is on, and rests while Reduce motion is on",
            (false, _) => "Party mode off",
        });
    }

    /// Puts a whole look on, a saved theme's (`id`) or the one from before it.
    pub(crate) fn wear(&mut self, ctx: &egui::Context, look: &Look, id: &str) {
        themes::wear(look, id);
        self.look_changed(ctx);
    }

    /// A name for the look there is now, asked for before it is saved.
    pub(crate) fn name_theme(&mut self, of: Option<&Saved>) {
        self.studio = Studio::Name { id: of.map(|s| s.id.clone()), name: of.map_or_else(String::new, |s| s.name.clone()) };
    }

    pub(crate) fn ask_delete_theme(&mut self, saved: Saved) {
        self.studio = Studio::Delete(saved);
    }

    pub(crate) fn ask_card(&mut self) {
        let cfg = config::load();
        let extras = themes::by_id(&cfg.saved_theme).map(|s| s.extras).unwrap_or_default();
        self.studio = Studio::Card { name: theme_name(&cfg), author: String::new(), note: extras.note, link: link_of(cfg.backdrop, extras.wall.as_ref()), seen: Seen::default() };
    }

    /// (What is most asked for of another theme: its colours, shape and letters, over the
    /// backdrop there is.)
    pub(crate) fn ask_mix(&mut self) {
        self.studio = Studio::Mix { theirs: None, taken: [false, true, true, true, false], seen: Seen::default() };
    }

    /// Asks for `look` to be drawn in the dialog there is, unless that is what it shows.
    fn see(&mut self, ctx: &egui::Context, look: Look) {
        static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let (Studio::Card { seen, .. } | Studio::Mix { seen, .. }) = &mut self.studio else { return };
        if seen.of.as_ref() == Some(&look) {
            return;
        }
        let mine = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        (seen.of, seen.asked) = (Some(look.clone()), mine);
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            if let Some(drawn) = if_newest(&ASKED, mine, || pack::preview(&look)) {
                let _ = tx.send(crate::Msg::Studio(Said::Drawn(mine, drawn)));
                wake.request_repaint();
            }
        });
    }

    pub(crate) fn ask_send_theme(&mut self, saved: Saved) {
        let link = link_of(saved.look.backdrop, saved.extras.wall.as_ref());
        self.studio = Studio::Send { saved, author: String::new(), link };
    }

    /// Asks which theme's file to open.
    pub(crate) fn pick_theme_file(&mut self, ctx: &egui::Context) {
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let Some(path) = rfd::FileDialog::new().set_title("Import a noobify theme").add_filter("noobify theme or card", &[pack::EXT, "png"]).pick_file() else { return };
            let _ = tx.send(crate::Msg::Studio(Said::Opened(pack::open(&path).map(Box::new))));
            wake.request_repaint();
        });
    }

    /// Looks at a theme's file, and asks about it.
    pub(crate) fn open_theme_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.studio = Studio::Working("Looking at the theme\u{2026}");
        self.studio_job(ctx, move || Said::Opened(pack::open(&path).map(Box::new)));
    }

    fn studio_job(&self, ctx: &egui::Context, job: impl FnOnce() -> Said + Send + 'static) {
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let _ = tx.send(crate::Msg::Studio(job()));
            wake.request_repaint();
        });
    }

    pub(crate) fn studio_said(&mut self, ctx: &egui::Context, said: Said) {
        if let Said::Drawn(n, img) = &said {
            if let Studio::Card { seen, .. } | Studio::Mix { seen, .. } = &mut self.studio
                && seen.asked == *n
            {
                seen.drawn = Some(texture(ctx, img));
            }
            return;
        }
        self.studio = Studio::None;
        match said {
            Said::Drawn(..) => {}
            Said::Opened(Ok(opened)) => {
                let tex = texture(ctx, &opened.preview);
                self.studio = Studio::Ask(opened, tex, [true; 5]);
            }
            Said::Kept(Ok(saved), taken) => {
                if taken == [true; 5] {
                    config::update(layers::remember);
                    self.wear(ctx, &saved.look, &saved.id);
                } else if taken != [false; 5] {
                    self.relayer(ctx, |c| layers::remix(c, &saved.look, &saved.id, taken));
                }
                self.toast_now(format!("\u{201c}{}\u{201d} is with your saved themes", saved.name));
            }
            Said::Sent(Ok(Some(at))) => self.toast_now(format!("Saved {}", at.file_name().unwrap_or_default().to_string_lossy())),
            Said::Sent(Ok(None)) => {}
            Said::Opened(Err(why)) | Said::Kept(Err(why), _) | Said::Sent(Err(why)) => self.toast_now(why),
        }
    }

    /// The dialog of whatever is asked, over the page.
    pub(super) fn studio_ui(&mut self, ctx: &egui::Context) {
        if !self.studio.asks() {
            return;
        }
        let look = match &self.studio {
            Studio::Card { .. } => Some(Look::of(&config::load())),
            Studio::Mix { theirs: Some(theirs), taken, .. } => Some(mix_of(theirs, *taken)),
            _ => None,
        };
        if let Some(look) = look {
            self.see(ctx, look);
        }
        let p = pal();
        let wide = matches!(self.studio, Studio::Ask(..) | Studio::Card { .. } | Studio::Mix { .. });
        let width = modal_width(ctx.content_rect().width(), 32.0, 260.0, if wide { 480.0 } else { 380.0 });
        let (mut go, mut cancel, mut told) = (false, false, None);
        // (What comes from a file is asked about in noobify's own letters, whatever font is picked.)
        let safe = matches!(self.studio, Studio::Ask(..) | Studio::Send { .. } | Studio::Card { .. });
        let shown = centered_modal(ctx, "studio", |ui| trusted_if(ui, safe, |ui| {
            ui.set_width(width);
            let mut typed = |ui: &mut Ui, text: &mut String, hint: &str, first: bool| {
                let box_ = ui.add(egui::TextEdit::singleline(text).hint_text(hint).char_limit(themes::NAME_MOST).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)));
                if first && ui.memory(|m| m.focused().is_none()) && !box_.lost_focus() {
                    box_.request_focus();
                }
                go |= box_.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            };
            // (What there is to say scrolls in a small window, and the buttons under it stay.)
            let asked = egui::ScrollArea::vertical().id_salt("studio").auto_shrink([false, true]).max_height((ctx.content_rect().height() - 110.0).max(160.0)).show(ui, |ui| {
                Some(match &mut self.studio {
                    Studio::None => return None,
                    Studio::Working(what) => {
                        ui.horizontal(|ui| {
                            ui.add(crate::spinner::Spinner::new().size(14.0).color(p.dim));
                            ui.label(RichText::new(*what).size(13.0).color(p.dim));
                        });
                        return None;
                    }
                    Studio::Name { id, name } => {
                        heading(ui, if id.is_some() { "Rename theme" } else { "Save theme" });
                        typed(ui, name, "Its name", true);
                        if id.is_none() {
                            ui.add_space(8.0);
                            words(ui, "Keeps all of how noobify looks now, your own changes too.", 12.5, p.dim);
                        }
                        (if id.is_some() { "Rename" } else { "Save" }, !themes::tidy_name(name).is_empty())
                    }
                    Studio::Delete(saved) => {
                        heading(ui, format!("Delete \u{201c}{}\u{201d}?", saved.name));
                        words(ui, "noobify stays as it looks now. A theme deleted can't be brought back.", 13.0, p.dim);
                        ("Delete", true)
                    }
                    Studio::Send { saved, author, link } => {
                        heading(ui, format!("Export \u{201c}{}\u{201d}", saved.name));
                        words(ui, "One file with its colors, its settings and its backdrop, without sound. A friend drops it on their noobify.", 13.0, p.dim);
                        ui.add_space(10.0);
                        typed(ui, author, "Made by (optional)", false);
                        let sends = extras_ui(ui, &mut saved.extras.note, link);
                        ui.add_space(6.0);
                        words(ui, "Nothing else about you is in it. Only share pictures and videos you have the right to share.", 12.5, p.dim);
                        stays_ui(ui, link.as_ref());
                        ("Export\u{2026}", sends)
                    }
                    Studio::Card { name, author, note, link, seen } => {
                        heading(ui, "Share as a card");
                        shown_look(ui, seen.drawn.as_ref(), width);
                        typed(ui, name, "Its name", false);
                        ui.add_space(6.0);
                        typed(ui, author, "Made by (optional)", false);
                        let sends = extras_ui(ui, note, link);
                        ui.add_space(8.0);
                        let look = seen.of.as_ref();
                        let film = look.is_some_and(|l| l.media.plays().is_some() && l.backdrop == theme::Behind::Media);
                        words(ui, if film { "A picture for a chat that is the theme too: a friend drops it on their noobify. Your loop goes as a still; export the theme to send it moving." } else { "A picture for a chat that is the theme too: a friend drops it on their noobify." }, 13.0, p.dim);
                        ui.add_space(4.0);
                        words(ui, "A font goes by its name alone, and nothing else about you is in it. Only share pictures you have the right to share.", 12.5, p.dim);
                        stays_ui(ui, link.as_ref());
                        ("Save card\u{2026}", sends && !themes::tidy_name(name).is_empty())
                    }
                    Studio::Mix { theirs, taken, seen } => {
                        heading(ui, "Mix two themes");
                        words(ui, "Take parts of another theme. The rest stays as you have it, your own picture too.", 13.0, p.dim);
                        ui.add_space(12.0);
                        let swatch = theirs.as_ref().map_or([p.bg, p.dim, p.dim], |t| t.look.swatch());
                        let button = crate::settings::studio_rows::theme_button(ui, theirs.as_ref().map_or("Pick a theme", |t| &t.name), swatch);
                        egui::Popup::menu(&button).align(egui::RectAlign::BOTTOM_START).gap(6.0).frame(popover_frame()).show(|ui| {
                            ui.set_width(200.0);
                            let picked = theme_menu(ui, &config::load()).map(|pick| match pick {
                                Pick::Theme(n) => Theirs { name: theme::theme(n).name.to_owned(), id: String::new(), look: layers::Base::Own(theme::now(n).theme, theme::now(n).kept).look() },
                                Pick::Saved(s) => Theirs { name: s.name, id: s.id, look: s.look },
                                Pick::Before(look) => Theirs { name: "Before: not saved".into(), id: String::new(), look },
                            });
                            if picked.is_some() {
                                *theirs = picked;
                                ui.close();
                            }
                        });
                        ui.add_space(12.0);
                        if theirs.is_some() {
                            shown_look(ui, seen.drawn.as_ref(), width);
                            words(ui, "Take its", 12.5, p.dim);
                            ui.add_space(6.0);
                            pieces(ui, taken);
                        }
                        ("Mix", theirs.is_some() && *taken != [false; 5])
                    }
                    Studio::Ask(opened, tex, taken) => {
                        heading(ui, "Add this theme?");
                        shown_look(ui, Some(tex), width);
                        ui.add(Label::new(RichText::new(&opened.name).size(15.0).strong().family(theme::bold()).color(p.text)).wrap());
                        if !opened.author.is_empty() {
                            words(ui, format!("Says it is by {}", opened.author), 12.5, p.dim);
                        }
                        if !opened.extras.note.is_empty() {
                            ui.add_space(6.0);
                            words(ui, format!("Its maker says: \u{201c}{}\u{201d}", opened.extras.note), 13.0, p.text);
                        }
                        ui.add_space(6.0);
                        words(ui, brings(opened).join("\u{a0}\u{b7} "), 13.0, p.text);
                        ui.add_space(4.0);
                        words(ui, checked(&opened.extras), 12.5, p.dim);
                        if let Some(wall) = &opened.extras.wall {
                            ui.add_space(8.0);
                            told = wall_ui(ui, wall);
                        }
                        ui.add_space(12.0);
                        words(ui, "Parts to use", 12.5, p.dim);
                        ui.add_space(6.0);
                        pieces(ui, taken);
                        (if *taken == [false; 5] { "Add" } else { "Add and use" }, true)
                    }
                })
            });
            let Some((yes, can)) = asked.inner else { return };
            ui.add_space(16.0);
            // (A row as high as its buttons: given all there is, it keeps the room of a line that
            // has gone, such as the wallpaper's once it is taken off.)
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                go |= pill_enabled(ui, yes, true, can, "", match yes {
                    "Mix" => "Pick a theme and a part of it first",
                    "Export\u{2026}" => "Take the link out of the note first",
                    "Save card\u{2026}" => "Give it a name first, and leave links out of the note",
                    _ => "Give it a name first",
                }).clicked();
                go &= can;
                cancel |= pill(ui, "Cancel", false, "Close\tEsc");
            });
        }));
        if let Some(told) = told {
            self.toast_now(told);
        }
        cancel |= shown.should_close() && !matches!(self.studio, Studio::Working(_));
        if cancel {
            self.studio = Studio::None;
        } else if go {
            self.studio_go(ctx);
        }
    }

    /// Yes to what was asked.
    fn studio_go(&mut self, ctx: &egui::Context) {
        match std::mem::take(&mut self.studio) {
            Studio::None | Studio::Working(_) => {}
            Studio::Name { id: None, name } => match themes::create(&name, Look::of(&config::load())) {
                Ok(saved) => {
                    config::update(|c| layers::saved_as(c, &saved.look, &saved.id));
                    self.toast_now(format!("Saved as \u{201c}{}\u{201d}", saved.name));
                }
                Err(why) => self.toast_now(why),
            },
            Studio::Name { id: Some(id), name } => {
                if let Err(why) = themes::rename(&id, &name) {
                    self.toast_now(why);
                }
            }
            Studio::Delete(saved) => match themes::delete(&saved.id) {
                Ok(()) => self.toast_now(format!("Deleted \u{201c}{}\u{201d}", saved.name)),
                Err(why) => self.toast_now(why),
            },
            Studio::Ask(opened, _, taken) => {
                self.studio = Studio::Working("Adding the theme\u{2026}");
                self.studio_job(ctx, move || Said::Kept(pack::accept(&opened), taken));
            }
            Studio::Card { name, author, note, link, .. } => {
                let extras = Extras { note, wall: shared(link) };
                let look = Look::of(&config::load());
                self.studio = Studio::Working("Making the card\u{2026}");
                self.studio_job(ctx, move || Said::Sent(pack::card(&look, &name, &author, &extras).and_then(|bytes| save_as(&name, "png", "Save the theme's card", "Picture", bytes))));
            }
            Studio::Mix { theirs, taken, .. } => {
                if let Some(theirs) = theirs {
                    self.relayer(ctx, |c| layers::remix(c, &theirs.look, &theirs.id, taken));
                    self.toast_now(format!("Mixed in {}. Undo is under the theme in Settings", theirs.name));
                }
            }
            Studio::Send { mut saved, author, link } => {
                saved.extras.wall = shared(link);
                self.studio = Studio::Working("Making the file\u{2026}");
                self.studio_job(ctx, move || Said::Sent(send(&saved, &author)));
            }
        }
    }

    /// Over the window while a theme's file is held over it.
    pub(super) fn theme_drop_ui(&self, ctx: &egui::Context) {
        let p = pal();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file-drop")));
        let screen = ctx.content_rect();
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(110));
        let galley = painter.layout("Drop to look at this theme".to_owned(), theme::font(15.0), p.text, (screen.width() - 80.0).max(200.0));
        let pill = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 120.0), galley.size() + vec2(36.0, 20.0));
        painter.rect_filled(pill, 18.0, p.bg.to_opaque());
        painter.rect_stroke(pill, 18.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        painter.galley(pill.center() - galley.size() / 2.0, galley, p.text);
        ctx.request_repaint();
    }
}

/// What of `link` goes along.
fn shared(link: Option<Now>) -> Option<Wall> {
    link.and_then(|l| if let Now::Shared(wall) = l { Some(wall) } else { None })
}

/// Makes the file, then asks where it goes: what can't be made is not asked about.
fn send(saved: &Saved, author: &str) -> Result<Option<PathBuf>, String> {
    save_as(&saved.name, pack::EXT, "Save the theme as one file", "noobify theme", pack::made(saved, author)?)
}

/// Asks where `bytes` go, and writes them there.
fn save_as(name: &str, ending: &str, title: &str, kind: &str, bytes: Vec<u8>) -> Result<Option<PathBuf>, String> {
    let name = format!("{}.{ending}", crate::export::sanitize_folder_name(name));
    // (`--saves <folder>`: there, and nothing asked, for a card to look at.)
    #[cfg(feature = "dev")]
    if let Some(folder) = crate::args::all().skip_while(|a| a != "--saves").nth(1) {
        let at = PathBuf::from(folder).join(name);
        config::save(&at, bytes).map_err(|e| e.to_string())?;
        return Ok(Some(at));
    }
    let Some(at) = rfd::FileDialog::new().set_title(title).add_filter(kind, &[ending]).set_file_name(name).save_file() else { return Ok(None) };
    config::save(&at, bytes).map_err(|_| "The file couldn't be written: is the disk full?".to_owned())?;
    Ok(Some(at))
}

/// `add`, in the font built into noobify where it asks for trust (see `theme::trusted`).
fn trusted_if<T>(ui: &mut Ui, safe: bool, add: impl FnOnce(&mut Ui) -> T) -> T {
    if safe { theme::trusted(ui, add) } else { add(ui) }
}

/// A line of a small menu.
pub(crate) fn menu_line(ui: &mut Ui, words: &str) -> egui::Response {
    let p = pal();
    let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    if hit.hovered() {
        ui.painter().rect_filled(row, 6.0, p.hover);
    }
    if hit.has_focus() {
        ring_for_keys(ui, row, 6.0, false);
    }
    text_in(ui, row.shrink2(vec2(8.0, 0.0)), words, 13.0, p.text);
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use theme::Behind;

    /// A theme's own wallpaper is offered only where the desktop is behind it, and one that is
    /// on this computer alone never goes along.
    #[test]
    fn only_a_wallpaper_others_can_have_goes_and_only_where_it_is_seen() {
        let sky = Wall::read(&serde_json::json!({ "workshop_id": "42", "title": "Sky" })).unwrap();
        for behind in Behind::ALL {
            let link = link_of(behind, Some(&sky));
            assert_eq!(shared(link), matches!(behind, Behind::Desktop | Behind::Glass).then(|| sky.clone()), "{behind:?}");
        }
        assert_eq!((shared(Some(Now::Local("My loop".into()))), shared(None)), (None, None));
    }
}
