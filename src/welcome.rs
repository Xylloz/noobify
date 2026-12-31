//! The first screen, in two beats over the whole window. "Make it yours": a look, worn by
//! the window the moment it is clicked, the visualizer, and a name. "Bring your music":
//! Spotify, YouTube and SoundCloud, the folders on this PC (which turns on "Work offline" and
//! asks where they are, see `folders`), or a library from elsewhere, none before the others.
//! The tour (`tour`) follows, as it does after any of them. Someone who has been here
//! before (signed out, or let go by Spotify) opens on the second beat.
//!
//! With no internet, the folders come first and what needs the web waits, greyed, until
//! it's back. While the Spotify sign-in waits on the browser, the others still take a
//! click, which drops the sign-in.

use crate::theme::{self, pal};
use crate::views::{icon_at, paint_logo, title_drag, window_buttons, wordmark};
use crate::{App, config};
use eframe::egui::{self, Align, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "welcome_canvas.rs"]
mod canvas;

const SPOTIFY: &str = "\u{f1bc}";
const YOUTUBE: &str = "\u{f16a}";
const SOUNDCLOUD: &str = "\u{f1be}";
const OFFLINE: &str = "\u{f05aa}";
const IMPORT: &str = "\u{f019}";
const LOCK: &str = "\u{f023}";
const SWAP: &str = "\u{f079}";
const LINK: &str = "\u{f0c1}";
const MIX: &str = "\u{f1de}";
const PARTY: &str = "\u{f0c0}";
const CHEVRON: &str = "\u{f054}";
const DOWN: &str = "\u{f078}";
const BACK: &str = "\u{f053}";
const CHECK: &str = "\u{f00c}";
const PLUS: &str = "\u{f067}";
const MUSIC: &str = "\u{f001}";
#[cfg(windows)]
const USB: &str = "\u{f287}";
const FOLDER: &str = "\u{f07b}";

/// Whether this PC is online, as far as the first screen needs to know: the offline
/// mode's own state (`net`), learned once for everything that asks the web. "Work
/// offline" alone isn't "no internet": that is the listener's choice, not the PC's
/// state. (`--pretend-offline` acts this out, see `net`.)
pub fn internet_up() -> bool {
    !matches!(crate::net::state(), crate::net::State::Down | crate::net::State::Captive)
}

/// How often the screen looks again whether the internet is there (a look at a number
/// `net` keeps: nothing is asked of the network for it).
const NET_EVERY: Duration = Duration::from_secs(1);

/// The looks offered, by their numbers in `theme::THEMES`: what each is called here, and
/// what there is to say of it. Clear Glass is the one a fresh noobify wears, where there is
/// glass; Midnight, beside it, where there is none (see `config::fresh_theme`).
const PRESETS: [(u8, &str, &str); 4] = [(GLASS, "Clear Glass", "Over your desktop"), (2, "Midnight", "True black, blue"), (1, "Obsidian Dark", "Charcoal, green"), (3, "Light", "Warm paper")];
const GLASS: u8 = 6;

/// What Clear Glass is on this machine.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Glass {
    /// The desktop, through the window.
    Real,
    /// The wallpaper, frosted, in the glass's place.
    Frosted,
    /// Neither: it isn't offered.
    None,
}

impl Glass {
    fn of(possible: bool, wallpaper: impl FnOnce() -> bool) -> Glass {
        if possible { Glass::Real } else if wallpaper() { Glass::Frosted } else { Glass::None }
    }
}

/// The preset the window wears, if it is one of them just as it comes.
fn worn(cfg: &config::Config) -> Option<u8> {
    use theme::Behind;
    let (n, over) = (cfg.theme, if cfg.theme == GLASS { Behind::Glass } else { Behind::Theme });
    (cfg.saved_theme.is_empty() && cfg.theme_colors.kept.is_none() && cfg.backdrop == over && PRESETS.iter().any(|p| p.0 == n)).then_some(n)
}

/// The two beats.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Beat {
    Yours,
    Music,
}

impl Beat {
    /// The one to open on: the second for someone who has been through here (`seen`), or
    /// who is told something of their sign-in.
    fn first(seen: bool, told: bool) -> Beat {
        if seen || told { Beat::Music } else { Beat::Yours }
    }
}

/// Where the first screen is.
#[derive(Default)]
pub struct Welcome {
    beat: Option<Beat>,
    /// When the beat last changed, and whether it was back, for how it comes in.
    turned: Option<(Instant, bool)>,
    /// The folder step, once the local folders were picked.
    folders: Option<Folders>,
    /// The name typed, until it is kept (`None`: not touched).
    name: Option<String>,
    /// Files to bring in once noobify starts: let go of over the window, or picked.
    bring: Arc<Mutex<Vec<PathBuf>>>,
    glass: Option<Glass>,
    canvas: canvas::Canvas,
    /// How high the card's insides came out last frame, to stand it in the middle.
    tall: f32,
}

impl Welcome {
    fn go(&mut self, beat: Beat) {
        self.turned = Some((Instant::now(), beat == Beat::Yours));
        self.beat = Some(beat);
    }

    /// noobify starts: where this screen was is forgotten.
    pub fn left(&mut self) {
        (self.beat, self.turned, self.folders) = (None, None, None);
    }

    /// Back here from noobify itself (signed out, let go by Spotify): on the ways in, where
    /// what there is to say of it is.
    pub fn reopen_music(&mut self) {
        self.left();
        self.beat = Some(Beat::Music);
    }

    /// The files kept for once noobify starts, taken.
    pub fn brought(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.bring.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// The folder step: the folders offered, and which are ticked.
struct Folders {
    picks: Vec<Pick>,
    /// How many music files each holds, as they're counted.
    counts: Arc<Mutex<HashMap<PathBuf, usize>>>,
    /// Folders picked in the dialog, to be added to the list.
    picked: Arc<Mutex<Vec<PathBuf>>>,
}

struct Pick {
    path: PathBuf,
    icon: &'static str,
    on: bool,
}

impl Folders {
    /// The folders kept already (ticked), then Music (ticked) and Downloads (not), as
    /// Windows has them. A test run names its own (`--suggest-folders a;b;c`), never
    /// the PC's: ticked but for one called Downloads.
    fn new() -> Self {
        let kept: Vec<PathBuf> = crate::folders::all().into_iter().map(PathBuf::from).collect();
        let offered: Vec<(PathBuf, bool)> = match crate::args::all().skip_while(|a| a != "--suggest-folders").nth(1) {
            Some(list) => list.split(';').filter(|s| !s.is_empty()).map(|s| {
                let p = PathBuf::from(s);
                let downloads = p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Downloads"));
                (p, !downloads)
            }).collect(),
            None => {
                let downloads = crate::config::home_dir().map(|h| h.join("Downloads"));
                crate::local::music_folder().map(|m| (m, true)).into_iter().chain(downloads.map(|d| (d, false))).collect()
            }
        };
        let mut f = Folders { picks: Vec::new(), counts: Arc::default(), picked: Arc::default() };
        for p in kept {
            f.offer(p, true);
        }
        for (p, on) in offered {
            if p.is_dir() {
                f.offer(p, on);
            }
        }
        f
    }

    /// Adds a folder to the list (once), and counts its music off the window's thread.
    fn offer(&mut self, path: PathBuf, on: bool) {
        if let Some(had) = self.picks.iter_mut().find(|p| p.path.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy())) {
            had.on |= on;
            return;
        }
        let icon = icon_for(&path);
        let (counts, at) = (self.counts.clone(), path.clone());
        crate::pool::spawn(move || {
            let n = crate::folders::count(&at);
            counts.lock().unwrap_or_else(|e| e.into_inner()).insert(at, n);
        });
        self.picks.push(Pick { path, icon, on });
    }
}

/// A note for a folder: music for the Music folder, a plug for a removable drive,
/// else a folder.
fn icon_for(path: &std::path::Path) -> &'static str {
    if crate::local::music_folder().is_some_and(|m| m == path) || path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("music")) {
        return MUSIC;
    }
    #[cfg(windows)]
    {
        let root: String = path.to_string_lossy().chars().take(3).collect();
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        if root.ends_with(":\\") && unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) } == 2 {
            return USB;
        }
    }
    FOLDER
}

/// One way in, as a card.
#[derive(Clone, Copy)]
struct Way<'a> {
    /// Its icons, each in the colour of the place it stands for (see `theme::place_colour`).
    icons: &'static [(&'static str, &'static str)],
    title: &'a str,
    about: &'a str,
    /// The one to take just now: lit.
    first: bool,
    /// Can't be taken just now (no internet): greyed, and takes no click.
    muted: bool,
    /// Waiting on something (the Spotify sign-in): a spinner in its icon's place.
    waiting: bool,
    /// A button of its own, in its corner; the card itself then takes no click.
    button: Option<&'a str>,
}

/// What was clicked.
#[derive(PartialEq, Clone, Copy, Debug)]
enum Picked {
    Spotify,
    Without,
    Offline,
    Import,
    /// The files kept to be brought in are let go of again.
    Forget,
    Cancel,
    Back,
}

/// The card's words, in the app's own face.
fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

impl Way<'_> {
    const ICON: f32 = 40.0;
    const GAP: f32 = 14.0;
    const PAD: egui::Vec2 = vec2(14.0, 12.0);

    /// Its words in a card `width` wide: the title, what it is about, and its button's.
    fn words(&self, ui: &Ui, width: f32) -> [Option<Arc<egui::Galley>>; 3] {
        let p = pal();
        let button = self.button.map(|b| ui.painter().layout_no_wrap(b.into(), font(13.0), p.text));
        let right = button.as_ref().map_or(18.0, |g| g.size().x + 28.0);
        let room = (width - 2.0 * Self::PAD.x - Self::ICON - 2.0 * Self::GAP - right).max(60.0);
        let ink = |c: Color32| if self.muted { theme::quiet(0.75) } else { c };
        let title = ui.painter().layout(self.title.to_owned(), FontId::new(15.0, theme::bold()), ink(p.text), room);
        let about = ui.painter().layout(self.about.to_owned(), font(12.5), ink(p.dim), room);
        [Some(title), Some(about), button]
    }

    fn tall(&self, ui: &Ui, width: f32) -> f32 {
        let [title, about, _] = self.words(ui, width);
        let words = title.map_or(0.0, |g| g.size().y) + 2.0 + about.map_or(0.0, |g| g.size().y);
        words.max(Self::ICON) + 2.0 * Self::PAD.y
    }

    /// Paints it, `size` big; gives whether it was clicked, and whether its button was.
    fn show(&self, ui: &mut Ui, size: egui::Vec2) -> (bool, bool) {
        let p = pal();
        let fade = |c: Color32| if self.muted { c.gamma_multiply(0.5) } else { c };
        let [title, about, button] = self.words(ui, size.x);
        let (Some(title), Some(about)) = (title, about) else { return (false, false) };
        let rests = self.muted || self.button.is_some();
        let (rect, resp) = ui.allocate_exact_size(size, if rests { Sense::hover() } else { Sense::click() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !self.muted, self.title));
        let hot = resp.hovered() && !rests;
        let painter = ui.painter();
        let look = theme::control_look(false, hot, resp.is_pointer_button_down_on());
        if self.first {
            painter.rect(rect, 12.0, p.accent.gamma_multiply(if hot { 0.2 } else { 0.14 }), Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
        } else {
            painter.rect(rect, 12.0, fade(look.fill), Stroke::new(1.0, if self.muted { p.border } else { look.edge }), egui::StrokeKind::Inside);
        }
        if resp.has_focus() {
            crate::views::ring_for_keys(ui, rect, 12.0, self.first);
        }
        let painter = ui.painter();
        let icon = Rect::from_min_size(pos2(rect.left() + Self::PAD.x, rect.center().y - Self::ICON / 2.0), vec2(Self::ICON, Self::ICON));
        if self.waiting {
            crate::spinner::Spinner::new().size(18.0).color(p.accent).paint_at(ui, Rect::from_center_size(icon.center(), vec2(18.0, 18.0)));
        } else {
            let (fill, ink) = if self.first { (p.accent, p.on_accent()) } else { (p.text.gamma_multiply(0.08), p.text) };
            painter.rect_filled(icon, 10.0, fade(fill));
            let (n, size) = (self.icons.len() as f32, if self.icons.len() > 1 { 14.0 } else { 20.0 });
            for (i, (glyph, place)) in self.icons.iter().enumerate() {
                let ink = if self.first || self.muted { ink } else { theme::place_colour(place) };
                icon_at(ui, icon.center() + vec2((i as f32 - (n - 1.0) / 2.0) * 18.0, 0.0), glyph, size, fade(ink));
            }
        }
        let x = icon.right() + Self::GAP;
        let below = title.size().y + 2.0;
        let y = rect.center().y - (below + about.size().y) / 2.0;
        painter.galley(pos2(x, y), title, p.text);
        painter.galley(pos2(x, y + below), about, p.dim);
        let mut pressed = false;
        if let Some(g) = button {
            let b = Rect::from_center_size(pos2(rect.right() - Self::PAD.x - g.size().x / 2.0 - 14.0, rect.center().y), vec2(g.size().x + 28.0, 30.0));
            let r = ui.interact(b, ui.scope_id().with(("welcome-button", self.title)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let look = theme::control_look(false, r.hovered(), r.is_pointer_button_down_on());
            ui.painter().rect(b, 8.0, look.fill, Stroke::new(1.0, look.edge), egui::StrokeKind::Inside);
            if r.has_focus() {
                crate::views::ring_for_keys(ui, b, 8.0, false);
            }
            ui.painter().galley(b.center() - g.size() / 2.0, g, p.text);
            pressed = r.clicked();
        } else if !self.muted {
            icon_at(ui, pos2(rect.right() - Self::PAD.x - 5.0, rect.center().y), CHEVRON, 11.0, p.dim);
        }
        (resp.clicked(), pressed)
    }
}

/// A line of small words under the ways, in the middle, after a glyph.
fn footnote(ui: &mut Ui, glyph: Option<&str>, words: &str) {
    let p = pal();
    let mut job = egui::text::LayoutJob::default();
    if let Some(g) = glyph {
        job.append(g, 0.0, egui::TextFormat { font_id: font(11.0), color: p.accent2, valign: Align::Center, ..Default::default() });
        job.append(" ", 0.0, egui::TextFormat { font_id: font(12.0), color: p.dim, ..Default::default() });
    }
    job.append(words, 0.0, egui::TextFormat { font_id: font(12.0), color: p.dim, valign: Align::Center, ..Default::default() });
    job.halign = Align::Center;
    job.wrap.max_width = ui.available_width();
    ui.vertical_centered(|ui| ui.label(job));
}

/// A beat's heading: what it is, a line under it, and which of the two it is.
fn heading(ui: &mut Ui, small: bool, title: &str, about: &str, at: usize) {
    let p = pal();
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(FontId::new(if small { 22.0 } else { 26.0 }, theme::bold())).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (dots, said) = ui.allocate_exact_size(vec2(34.0, 12.0), Sense::hover());
            said.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Step {at} of 2")));
            for (i, x) in [(1, dots.left()), (2, dots.left() + if at == 1 { 26.0 } else { 14.0 })] {
                let mark = Rect::from_min_size(pos2(x, dots.center().y - 4.0), vec2(if i == at { 20.0 } else { 8.0 }, 8.0));
                ui.painter().rect_filled(mark, 4.0, if i == at { p.accent } else { theme::control_edge() });
            }
        });
    });
    ui.add_space(2.0);
    ui.label(RichText::new(about).font(font(13.5)).color(p.dim));
    ui.add_space(if small { 12.0 } else { 18.0 });
}

/// What a beat has above its footer, `foot` high. In a window too low for it it scrolls,
/// fades out where it goes on, and an arrow under it says that there is more.
fn above_foot(ui: &mut Ui, id: &str, foot: f32, add: impl FnOnce(&mut Ui)) {
    let shown = crate::views::over_margin(ui, |ui, wide| {
        egui::ScrollArea::vertical().id_salt(id).max_height((ui.available_height() - foot).max(80.0)).show(ui, |ui| {
            ui.set_max_width(wide);
            add(ui);
        })
    });
    let view = shown.inner_rect;
    if shown.content_size.y - view.height() - shown.state.clamped_offset().y > 12.0 {
        icon_at(ui, pos2(view.center().x, view.bottom() + 2.0), DOWN, 10.0, pal().text);
    }
}

/// A button of the footer: the way on, lit, or a quiet one.
fn foot_button(ui: &mut Ui, words: &str, lit: bool) -> egui::Response {
    let p = pal();
    let (fill, ink) = if lit { (p.accent, p.on_accent()) } else { (Color32::TRANSPARENT, p.dim) };
    ui.spacing_mut().button_padding.x = if lit { 22.0 } else { 7.0 };
    let button = egui::Button::new(RichText::new(words).font(FontId::new(if lit { 15.0 } else { 13.5 }, if lit { theme::bold() } else { egui::FontFamily::Proportional })).color(ink));
    ui.add(button.fill(fill).stroke(Stroke::NONE).corner_radius(10.0).min_size(vec2(if lit { 150.0 } else { 0.0 }, 40.0))).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What there is more of than the ways in, in four badges: (its picture, its name, what it is).
const POWERS: [(&str, &str, &str); 4] = [
    (SWAP, "Swap wrong version", "A song sounds off, live or edited? Pick another upload, and noobify remembers it."),
    (LINK, "Paste any link", "A song or a playlist from YouTube, SoundCloud or Spotify, straight into the search bar."),
    (MIX, "DJ / EQ / Mix", "Songs blended beat on beat, a smooth crossfade, and a 10-band EQ."),
    (PARTY, "Listening Parties", "The same song at the same moment as your friends, with one queue between you."),
];

fn powers(ui: &mut Ui) {
    const GAP: f32 = 8.0;
    let p = pal();
    let across = if ui.available_width() >= 620.0 { 4 } else { 2 };
    let width = (ui.available_width() - GAP * (across - 1) as f32) / across as f32;
    for (i, row) in POWERS.chunks(across).enumerate() {
        if i > 0 {
            ui.add_space(GAP);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (icon, name, about) in row {
                let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, *name));
                ui.painter().rect_filled(rect, 18.0, p.accent.gamma_multiply(0.12));
                // (The picture and the name in the middle together, the name cut only where it has to be.)
                let words = ui.painter().layout_no_wrap((*name).to_owned(), font(12.5), p.text);
                let wide = (words.size().x + 24.0).min(rect.width() - 20.0);
                let left = rect.center().x - wide / 2.0;
                icon_at(ui, pos2(left + 7.0, rect.center().y), icon, 13.0, p.accent);
                crate::views::text_in(ui, Rect::from_min_max(pos2(left + 24.0, rect.top()), pos2(rect.right() - 8.0, rect.bottom())), name, 12.5, p.text);
                resp.on_hover_text(*about);
            }
        });
    }
}

/// The ways in, in the order they are shown, each with what a click on it is. `waiting`: on
/// the Spotify sign-in; `kept`: what is said of files to be brought in, if there are any;
/// `hovered`: files are held over the window. No way comes before the others, but with no
/// internet: what is on this computer leads then, and what needs the web is greyed.
fn ways(offline: bool, waiting: bool, hovered: bool, kept: &str) -> [(Picked, Way<'_>); 4] {
    fn way<'a>(icons: &'static [(&'static str, &'static str)], title: &'a str, about: &'a str) -> Way<'a> {
        Way { icons, title, about, first: false, muted: false, waiting: false, button: None }
    }
    let web = |w: Way<'static>| if offline { Way { muted: true, about: "Needs the internet. It waits here until it's back.", ..w } } else { w };
    let spotify = if waiting {
        Way { waiting: true, button: Some("Cancel"), ..way(&[(SPOTIFY, "Spotify")], "Waiting for Spotify", "Approve noobify in the browser tab that opened. It gives up by itself after five minutes.") }
    } else {
        web(way(&[(SPOTIFY, "Spotify")], "Spotify", "Sign in for your playlists and likes. They play from YouTube and SoundCloud."))
    };
    let without = web(way(&[(YOUTUBE, "YouTube"), (SOUNDCLOUD, "SoundCloud")], "YouTube & SoundCloud", "Go straight in, no sign-in. Connect Spotify any time from the account menu."));
    let local = Way { first: offline, ..way(&[(FOLDER, "Local")], "Offline & local folders", concat!("Just the music on ", crate::os::this_pc!(), ". Nothing is looked up.")) };
    let import = if kept.is_empty() {
        Way { first: hovered, ..way(&[(IMPORT, "Local")], "Apple Music, CSV or M3U", "Drop the file anywhere on this window, or click to pick it.") }
    } else {
        Way { button: Some("Remove"), about: "Comes in as soon as you start listening. Now pick how to listen.", ..way(&[(CHECK, "Local")], kept, "") }
    };
    let (spotify, without, local, import) = ((Picked::Spotify, spotify), (Picked::Without, without), (Picked::Offline, local), (Picked::Import, import));
    if offline { [local, import, spotify, without] } else { [spotify, without, local, import] }
}

impl App {
    /// The first screen, until one of its ways is taken.
    pub(crate) fn login_ui(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| self.first_screen(ui));
    }

    fn first_screen(&mut self, ui: &mut Ui) {
        let p = pal();
        let ctx = ui.ctx().clone();
        let area = ui.max_rect();
        let half = crate::feel::gap() / 2.0;
        let beat = *self.welcome.beat.get_or_insert_with(|| Beat::first(config::load().tour_seen, self.notice.is_some()));
        self.welcome.canvas.paint(ui, area);
        // The title bar, a tile as the app's own is.
        let bar = Rect::from_min_size(area.min, vec2(area.width(), 56.0)).shrink(half);
        let tile = |ui: &Ui, rect: Rect| {
            let (feel, part) = (crate::feel::now(), crate::feel::Part::Center);
            ui.painter().rect(rect, feel.radius, theme::tile_fill(&p), Stroke::new(1.0, crate::feel::frame_line(&p, &feel, part)), egui::StrokeKind::Inside);
            crate::surface::paint_bevel(ui, rect, &p, theme::pane().gloss);
            crate::feel::finish(ui.painter(), rect, &p, &feel, part, 0.0);
        };
        tile(ui, bar);
        title_drag(ui, bar.expand(half));
        let mark = Rect::from_center_size(pos2(bar.left() + 26.0, bar.center().y), vec2(28.0, 28.0));
        paint_logo(ui, mark);
        let name = ui.painter().layout_job(wordmark(18.0));
        ui.painter().galley(pos2(mark.right() + 8.0, bar.center().y - name.size().y / 2.0), name, p.text);
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink(6.0)).layout(Layout::right_to_left(Align::Center)));
        window_buttons(&mut corner);
        self.take_files(&ctx);

        // The card, in the middle of what is left, as high as what is in it: what there is no
        // room for scrolls, and the ways on under it are always there.
        let folders = self.welcome.folders.is_some();
        let small = area.height() < 700.0 || area.width() < 700.0;
        let pad = if area.width() < 480.0 { vec2(16.0, 16.0) } else if small { vec2(24.0, 20.0) } else { vec2(32.0, 28.0) };
        let room = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max).shrink(half + 2.0);
        let width = room.width().min(if folders { 560.0 } else { 920.0 });
        let tall = (self.welcome.tall + 2.0 * pad.y).min(room.height());
        let card = Rect::from_min_size(pos2(room.center().x - width / 2.0, room.top() + (room.height() - tall) * 0.45), vec2(width, tall));
        ui.painter().add(egui::Shadow { offset: [0, 10], blur: 36, spread: 0, color: Color32::from_black_alpha(if p.light() { 40 } else { 110 }) }.as_shape(card, crate::feel::radius()));
        tile(ui, card);
        // (A beat comes in from the side it is on, as it fades in.)
        let secs = theme::secs(0.22);
        let (k, back) = self.welcome.turned.map_or((1.0, false), |(at, back)| (if secs > 0.0 { (at.elapsed().as_secs_f32() / secs).min(1.0) } else { 1.0 }, back));
        if k < 1.0 {
            ctx.request_repaint();
        }
        let ease = 1.0 - (1.0 - k).powi(3);
        let slide = vec2((1.0 - ease) * if back { -28.0 } else { 28.0 }, 0.0);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(card.min + pad, pos2(card.right() - pad.x, room.bottom() - pad.y)).translate(slide)));
        inside.set_clip_rect(card.shrink(1.0).intersect(ui.clip_rect()));
        inside.set_opacity(ease);
        inside.spacing_mut().item_spacing.y = 0.0;
        inside.set_width(width - 2.0 * pad.x);
        let top = inside.cursor().top();
        if folders {
            self.folder_step(&mut inside, small, room.bottom() - pad.y);
        } else {
            match beat {
                Beat::Yours => self.make_it_yours(&mut inside, small),
                Beat::Music => self.bring_your_music(&mut inside, small),
            }
        }
        let used = inside.min_rect().bottom() - top;
        if (used - self.welcome.tall).abs() > 0.5 {
            self.welcome.tall = used;
            ctx.request_repaint();
        }
        // (What a picture picked came to, say.)
        self.toast_ui(&ctx, Rect::from_min_max(pos2(area.left(), area.bottom() - 2.0), area.max));
    }

    /// Whether the first screen is at its folder step.
    #[cfg(feature = "e2e")]
    pub(crate) fn welcome_folders(&self) -> bool {
        self.welcome.folders.is_some()
    }

    /// Files let go of over the window: kept, and brought in as noobify starts.
    fn take_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if files.is_empty() {
            return;
        }
        self.welcome.bring.lock().unwrap_or_else(|e| e.into_inner()).extend(files);
        self.toast = Some((Instant::now(), "Got it. It comes in as soon as you start listening.".into()));
    }

    /// The name typed, kept when it is not the one used already. (Emptied, the name is
    /// Spotify's again, or the system account's.)
    fn keep_name(&mut self) {
        if let Some(name) = self.welcome.name.take().map(|n| n.trim().to_owned())
            && name != self.profile_name()
        {
            config::update(|c| c.profile_name = name);
        }
    }

    /// Puts a preset on: the window is in it at once, with whatever the listener has set over it.
    fn wear_preset(&mut self, ctx: &egui::Context, n: u8) {
        self.set_theme(ctx, n);
        self.welcome.canvas.sheen();
    }

    /// The first beat: a look, the visualizer, a name.
    fn make_it_yours(&mut self, ui: &mut Ui, small: bool) {
        let ctx = ui.ctx().clone();
        #[cfg(feature = "e2e")]
        crate::e2e::shown("welcome", "make-it-yours");
        // (Read before the name's box takes it, which lets go of the keys.)
        let name_id = egui::Id::unique("welcome-name");
        let free = ctx.memory(|m| m.focused()).is_none_or(|id| id == name_id) && self.crash_report.is_none();
        let mut on = free && crate::tour::enter_pressed(&ctx);
        let mut skip = false;
        let foot = if small { 52.0 } else { 64.0 };
        above_foot(ui, "welcome-yours", foot, |ui| {
            heading(ui, small, "Make it yours", "Pick a look and the whole window wears it. Change it any time.", 1);
            self.presets(ui, small);
            ui.add_space(if small { 14.0 } else { 20.0 });
            self.viz_row(ui, small);
            ui.add_space(if small { 14.0 } else { 20.0 });
            self.who_row(ui, name_id);
        });
        ui.add_space(foot - 40.0);
        ui.horizontal(|ui| {
            skip = foot_button(ui, "Skip setup", false).on_hover_text("Straight in, on YouTube and SoundCloud. Connect Spotify any time from the account menu.").clicked();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| on |= foot_button(ui, "Continue \u{2192}", true).on_hover_text("Enter").clicked());
        });
        #[cfg(feature = "e2e")]
        match crate::e2e::asked("welcome").as_deref() {
            Some("continue") => on = true,
            Some("skip") => skip = true,
            _ => {}
        }
        if skip {
            self.keep_name();
            self.start_without_spotify(&ctx);
        } else if on {
            self.keep_name();
            self.welcome.go(Beat::Music);
        } else {
            return;
        }
        ctx.memory_mut(|m| m.surrender_focus(name_id));
    }

    /// The looks, each a small window in its own colours.
    fn presets(&mut self, ui: &mut Ui, small: bool) {
        const GAP: f32 = 10.0;
        let p = pal();
        let glass = *self.welcome.glass.get_or_insert_with(|| Glass::of(theme::glass::possible(), || theme::wallpaper_path().is_some()));
        let on = worn(&config::load());
        let room = ui.available_width();
        // Side by side, all of a width; two and two in a narrow window.
        let across = if room >= 620.0 { 4 } else { 2 };
        let width = (room - GAP * (across - 1) as f32) / across as f32;
        let picture = if room < 400.0 { 58.0 } else if across == 2 { 84.0 } else if small { 112.0 } else { 148.0 };
        let mut pick = None;
        for (row, presets) in PRESETS.chunks(across).enumerate() {
            if row > 0 {
                ui.add_space(GAP);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for &(n, name, about) in presets {
                    let away = n == GLASS && glass == Glass::None;
                    let about = match glass {
                        Glass::None if n == GLASS => "Needs a wallpaper",
                        Glass::Frosted if n == GLASS => "Frosted wallpaper",
                        _ => about,
                    };
                    let lit = on == Some(n);
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, picture + 52.0), if away { Sense::hover() } else { Sense::click() });
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, !away, lit, name));
                    let look = theme::control_look(false, resp.hovered() && !away, resp.is_pointer_button_down_on());
                    ui.painter().rect_filled(rect, 12.0, look.fill);
                    let shown = Rect::from_min_size(rect.min, vec2(width, picture)).shrink(6.0);
                    canvas::small_window(ui.painter(), shown, n);
                    if away {
                        ui.painter().rect_filled(shown, 8.0, p.bg.to_opaque().gamma_multiply(0.6));
                    }
                    let edge = if lit { Stroke::new(2.0, p.accent) } else { Stroke::new(1.0, look.edge) };
                    ui.painter().rect_stroke(rect, 12.0, edge, egui::StrokeKind::Inside);
                    if resp.has_focus() {
                        crate::views::ring_for_keys(ui, rect, 12.0, lit);
                    }
                    let line = |top: f32, high: f32| Rect::from_min_max(pos2(rect.left() + 12.0, shown.bottom() + top), pos2(rect.right() - 10.0, shown.bottom() + top + high));
                    crate::views::font_in(ui, line(5.0, 20.0), name, FontId::new(14.0, theme::bold()), if away { theme::quiet(0.75) } else { p.text });
                    crate::views::text_in(ui, line(25.0, 16.0), about, 12.0, theme::quiet(0.85));
                    if lit {
                        let at = shown.right_top() + vec2(-14.0, 14.0);
                        ui.painter().circle_filled(at, 10.0, p.accent);
                        icon_at(ui, at, CHECK, 11.0, p.on_accent());
                    }
                    let why = if n == GLASS { theme::no_glass() } else { None };
                    let resp = if away { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
                    let resp = if let Some(why) = why { resp.on_hover_text(if away { "Clear Glass needs a desktop it can be seen through, or a wallpaper to frost. Midnight stands in for it here." } else { why }) } else { resp };
                    if resp.clicked() && !lit {
                        pick = Some(n);
                    }
                }
            });
        }
        if let Some(n) = pick {
            let ctx = ui.ctx().clone();
            self.wear_preset(&ctx, n);
        }
    }

    /// The player bar's visualizer, moving to made-up music, and which it is.
    fn viz_row(&mut self, ui: &mut Ui, small: bool) {
        use crate::barviz::BarVizKind;
        let p = pal();
        let kinds: Vec<_> = BarVizKind::ALL.iter().filter(|k| k.0 != BarVizKind::Match).collect();
        let names: Vec<&str> = kinds.iter().map(|k| k.1).collect();
        let now = self.bar_kind();
        let at = kinds.iter().position(|k| k.0 == now).unwrap_or(kinds.len() - 1);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
            let words = ui.painter().layout_no_wrap("Visualizer".into(), FontId::new(14.0, theme::bold()), p.text);
            // (As high as the choices, so it is in the middle of their line.)
            let (at_left, _) = ui.allocate_exact_size(vec2(words.size().x, 28.0), Sense::hover());
            ui.painter().galley(pos2(at_left.left(), at_left.center().y - words.size().y / 2.0), words, p.text);
            if let Some(to) = crate::settings::segmented(ui, &names, at) {
                self.bar_viz = kinds[to].2;
                let n = self.bar_viz;
                config::update(|c| c.bar_viz = n);
                self.welcome.canvas.wake();
            }
        });
        ui.add_space(8.0);
        let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), if small { 40.0 } else { 52.0 }), Sense::hover());
        self.bar_preview(ui, strip.shrink2(vec2(8.0, 3.0)), self.welcome.canvas.at());
        ui.painter().rect_stroke(strip, 10.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        if now == BarVizKind::Off {
            ui.painter().text(strip.center(), egui::Align2::CENTER_CENTER, "No visualizer in the player bar", font(12.5), p.dim);
        }
    }

    /// The listener's name and picture, and whether Discord shows what plays.
    fn who_row(&mut self, ui: &mut Ui, name_id: egui::Id) {
        let p = pal();
        let mut name = self.welcome.name.clone().unwrap_or_else(|| self.profile_name());
        let pictured = crate::profile::picture();
        let said = "What should noobify call you?";
        ui.label(RichText::new(said).font(FontId::new(14.0, theme::bold())).color(p.text)).on_hover_text("Friends see your name and picture when you listen together.");
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            ui.set_min_height(36.0);
            let (face, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            let mut change = crate::views::face_button(ui, face, "welcome-face", &name, pictured.as_ref()).clicked();
            let typed = ui.add(egui::TextEdit::singleline(&mut name).id(name_id).char_limit(40).hint_text("Your name").desired_width(200.0).margin(egui::Margin::symmetric(10, 7)).background_color(p.hover));
            if typed.changed() {
                self.welcome.name = Some(name);
            }
            if typed.lost_focus() {
                self.keep_name();
            }
            change |= crate::views::control_chip(ui, if pictured.is_some() { "Change picture" } else { "Pick a picture" }, false).clicked();
            if change {
                self.pick_picture(ui.ctx(), true);
            }
            if crate::discord::available() {
                // (The switch and its words go on to the next line together.)
                const DISCORD: &str = "Show what you're playing on Discord";
                let wide = 36.0 + 12.0 + ui.painter().layout_no_wrap(DISCORD.into(), font(13.0), p.text).size().x;
                ui.allocate_ui_with_layout(vec2(wide.min(ui.max_rect().width()), 36.0), Layout::left_to_right(Align::Center), |ui| {
                    let on = config::load().discord;
                    if crate::settings::switch(ui, on) {
                        config::update(|c| c.discord = !on);
                    }
                    ui.add(egui::Label::new(RichText::new(DISCORD).font(font(13.0)).color(p.text)).wrap());
                });
            }
        });
    }

    /// The second beat: where the music comes from.
    fn bring_your_music(&mut self, ui: &mut Ui, small: bool) {
        let p = pal();
        let ctx = ui.ctx().clone();
        // Whether the internet is there, looked at again every second while this shows.
        ctx.request_repaint_after(NET_EVERY);
        let waiting = self.signing_in;
        let offline = !internet_up() && !waiting;
        let held: Vec<PathBuf> = self.welcome.bring.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let hovered = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let mut picked = None;
        let foot = if small { 52.0 } else { 64.0 };
        above_foot(ui, "welcome-music", foot, |ui| {
            heading(ui, small, "Bring your music", "Start with any of these and add the rest later.", 2);
            if offline {
                let mut note = egui::text::LayoutJob::default();
                note.append(OFFLINE, 0.0, egui::TextFormat { font_id: font(13.0), color: p.accent2, valign: Align::Center, ..Default::default() });
                note.append("  No internet right now. Start with what's here, connect later.", 0.0, egui::TextFormat { font_id: font(13.0), color: p.text, valign: Align::Center, ..Default::default() });
                egui::Frame::new().fill(p.accent2.gamma_multiply(0.12)).corner_radius(9.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(note);
                });
                ui.add_space(10.0);
            }
            picked = self.sources(ui, offline, waiting, &held, hovered);
            ui.add_space(if small { 14.0 } else { 20.0 });
            ui.label(RichText::new("And once you're in").font(font(12.5)).color(p.dim));
            ui.add_space(6.0);
            powers(ui);
            ui.add_space(12.0);
            if waiting {
                footnote(ui, None, "Changed your mind? Pick another way; the sign-in is dropped.");
            } else {
                footnote(ui, Some(LOCK), concat!("No noobify account. Your library and stats stay on ", crate::os::this_pc!(), "."));
            }
            if let Some(n) = &self.notice {
                ui.add_space(10.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(crate::said::short(n, "Spotify")).font(font(12.5)).color(theme::danger())));
            }
        });
        if waiting {
            // A sign-in left in the browser is given up on by itself, too.
            if self.sign_in_began.is_some_and(|at| at.elapsed() > Duration::from_secs(300)) {
                self.cancel_sign_in(Some("Spotify sign-in timed out. Try again when you're ready."));
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        ui.add_space(foot - 40.0);
        ui.horizontal(|ui| {
            if foot_button(ui, "\u{2190} Back", false).on_hover_text("Esc").clicked() {
                picked = Some(Picked::Back);
            }
            // With no way picked: what there is to hear with nothing set up.
            let start = if offline { Picked::Offline } else { Picked::Without };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if foot_button(ui, "Start Listening", true).on_hover_text(if offline { concat!("With the music on ", crate::os::this_pc!()) } else { "With YouTube and SoundCloud" }).clicked() {
                    picked = Some(start);
                }
            });
        });
        if picked.is_none() && self.crash_report.is_none() && !egui::Popup::is_any_open(&ctx) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            picked = Some(Picked::Back);
        }
        // (A test's click, off-screen: the way it names, as if clicked.)
        #[cfg(feature = "e2e")]
        crate::e2e::shown("welcome", if offline { "offline-first" } else { "all-ways" });
        #[cfg(feature = "e2e")]
        if picked.is_none() {
            picked = match crate::e2e::asked("welcome").as_deref() {
                Some("without") if !offline => Some(Picked::Without),
                Some("offline") => Some(Picked::Offline),
                Some("back") => Some(Picked::Back),
                _ => None,
            };
        }
        if let Some(picked) = picked {
            self.take_way(&ctx, picked);
        }
    }

    /// The ways in, as cards of one size, two and two where there is room: what was clicked.
    fn sources(&mut self, ui: &mut Ui, offline: bool, waiting: bool, held: &[PathBuf], hovered: bool) -> Option<Picked> {
        const GAP: f32 = 10.0;
        let kept = match held {
            [] => String::new(),
            [one] => format!("{} is ready", one.file_name().map_or_else(|| "One file".into(), |n| n.to_string_lossy())),
            many => format!("{} files are ready", many.len()),
        };
        let cards = ways(offline, waiting, hovered, &kept);
        let across = if ui.available_width() >= 620.0 { 2 } else { 1 };
        let width = (ui.available_width() - GAP * (across - 1) as f32) / across as f32;
        let tall = cards.iter().map(|(_, w)| w.tall(ui, width)).fold(0.0, f32::max);
        let mut picked = None;
        for (row, pair) in cards.chunks(across).enumerate() {
            if row > 0 {
                ui.add_space(GAP);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (what, card) in pair {
                    let (clicked, button) = card.show(ui, vec2(width, tall));
                    if clicked {
                        picked = Some(*what);
                    } else if button {
                        picked = Some(if *what == Picked::Spotify { Picked::Cancel } else { Picked::Forget });
                    }
                }
            });
        }
        picked
    }

    fn take_way(&mut self, ctx: &egui::Context, picked: Picked) {
        // Another way taken while the sign-in waits drops it first.
        if self.signing_in && !matches!(picked, Picked::Spotify | Picked::Import | Picked::Forget) {
            self.cancel_sign_in(None);
        }
        match picked {
            Picked::Spotify => {
                // As Spotify's own player, with nothing to set up; or through the
                // listener's own developer app, when Settings names one.
                let own = config::load().own_app_id;
                self.client_id = if crate::auth::is_client_id(&own) { own } else { crate::auth::player_id() };
                if pretend_sign_in() {
                    self.signing_in = true;
                    (self.sign_in_began, self.sign_in_cancelled, self.notice) = (Some(Instant::now()), false, None);
                } else {
                    self.sign_in(ctx, None);
                }
            }
            Picked::Without => self.start_without_spotify(ctx),
            Picked::Offline => {
                // (Kept off the internet from here; "Work offline" itself is set
                // once the folder step is done: see `offline_step`.)
                take_offline_step(OfflineStep::Shown);
                self.notice = None;
                self.welcome.folders = Some(Folders::new());
                self.welcome.turned = Some((Instant::now(), false));
            }
            Picked::Import => {
                let (bring, wake) = (self.welcome.bring.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    if let Some(files) = crate::importers::pick_files() {
                        bring.lock().unwrap_or_else(|e| e.into_inner()).extend(files);
                        wake.request_repaint();
                    }
                });
            }
            Picked::Forget => drop(self.welcome.brought()),
            Picked::Back => self.welcome.go(Beat::Yours),
            Picked::Cancel => {}
        }
    }

    /// Where the music is: folders to tick, one to add, and on.
    fn folder_step(&mut self, ui: &mut Ui, small: bool, bottom: f32) {
        let p = pal();
        let ctx = ui.ctx().clone();
        let Some(f) = self.welcome.folders.as_mut() else { return };
        let picked = std::mem::take(&mut *f.picked.lock().unwrap_or_else(|e| e.into_inner()));
        for path in picked {
            f.offer(path, true);
        }
        // Back, and what this is.
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let back_words = ui.painter().layout_no_wrap("Back".into(), font(12.5), p.dim);
        let back = Rect::from_min_size(head.left_top(), vec2(16.0 + back_words.size().x, head.height()));
        let back_click = ui.interact(back, ui.scope_id().with("welcome-back"), Sense::click());
        let ink = if back_click.hovered() { p.text } else { p.dim };
        ui.painter().text(pos2(back.left() + 4.0, head.center().y), egui::Align2::CENTER_CENTER, BACK, font(10.0), ink);
        ui.painter().text(pos2(back.left() + 14.0, head.center().y), egui::Align2::LEFT_CENTER, "Back", font(12.5), ink);
        let mut label = egui::text::LayoutJob::default();
        label.append("OFFLINE", 0.0, egui::TextFormat { font_id: font(11.0), color: p.accent, extra_letter_spacing: 0.7, ..Default::default() });
        let label = ui.painter().layout_job(label);
        ui.painter().galley(pos2(head.right() - label.size().x, head.center().y - label.size().y / 2.0), label, p.accent);
        ui.add_space(if small { 10.0 } else { 14.0 });
        ui.label(RichText::new("Where is your music?").font(font(if small { 19.0 } else { 21.0 })).color(p.text));
        ui.add_space(4.0);
        ui.label(RichText::new("Pick the folders to play from. Files stay where they are; nothing is copied.").font(font(12.5)).color(p.dim));
        ui.add_space(if small { 12.0 } else { 16.0 });
        // The folders, scrolling when there are more than the window has room for.
        const ROW: f32 = 52.0;
        let below = 40.0 + 8.0 + if small { 14.0 } else { 18.0 } + 42.0 + 12.0 + 34.0;
        let room = (bottom - ui.cursor().top() - below).max(ROW);
        let counts = f.counts.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // (Every path, for telling folders of one name apart: see `folders::shown_path`.)
        let paths: Vec<String> = f.picks.iter().map(|p| p.path.to_string_lossy().into_owned()).collect();
        egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (i, pick) in f.picks.iter_mut().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                if resp.clicked() {
                    pick.on = !pick.on;
                }
                let painter = ui.painter();
                painter.rect_filled(rect, 10.0, p.hover);
                if resp.hovered() {
                    painter.rect_filled(rect, 10.0, p.text.gamma_multiply(0.05));
                }
                painter.text(pos2(rect.left() + 12.0 + 15.0, rect.center().y), egui::Align2::CENTER_CENTER, pick.icon, font(17.0), p.accent2);
                let boxed = Rect::from_center_size(pos2(rect.right() - 12.0 - 10.0, rect.center().y), vec2(20.0, 20.0));
                if pick.on {
                    painter.rect_filled(boxed, 6.0, p.accent);
                    painter.text(boxed.center(), egui::Align2::CENTER_CENTER, CHECK, font(11.0), p.on_accent());
                } else {
                    painter.rect_stroke(boxed, 6.0, Stroke::new(1.0, theme::control_edge()), egui::StrokeKind::Inside);
                }
                let n = counts.get(&pick.path).copied();
                let said = match n {
                    Some(1) => "1 song".to_owned(),
                    Some(n) => format!("{} songs", crate::catalog::grouped(n as u64)),
                    None => "counting…".to_owned(),
                };
                let count = painter.layout_no_wrap(said, font(12.0), p.dim);
                let count_x = boxed.left() - 10.0 - count.size().x;
                painter.galley(pos2(count_x, rect.center().y - count.size().y / 2.0), count, p.dim);
                let x = rect.left() + 12.0 + 30.0 + 10.0;
                let words = Rect::from_min_max(pos2(x, rect.top()), pos2(count_x - 10.0, rect.bottom()));
                let name = pick.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| pick.path.to_string_lossy().into_owned());
                crate::views::text_in(ui, Rect::from_min_size(pos2(words.left(), rect.center().y - 17.0), vec2(words.width(), 18.0)), &name, 14.0, p.text);
                // The path, shortened in the middle when it is too long, so folders of
                // one name stay told apart.
                let others: Vec<&str> = paths.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, p)| p.as_str()).collect();
                let path = crate::folders::shown_path(&paths[i], &others, words.width(), |s| painter.layout_no_wrap(s.to_owned(), font(11.5), p.dim).size().x);
                let line = Rect::from_min_size(pos2(words.left(), rect.center().y + 1.0), vec2(words.width(), 16.0));
                crate::views::text_in(ui, line, &path, 11.5, p.dim);
                // (Shortened, the whole path shows on hover.)
                crate::views::full_on_hover(ui, line, path != paths[i], &paths[i]);
            }
        });
        ui.add_space(8.0);
        // Another folder, picked in Windows' own dialog (off the window's thread).
        let (add, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        let mut path = Vec::new();
        egui::epaint::tessellator::path::rounded_rectangle(&mut path, egui::epaint::RoundedRect::new(add.shrink(0.5), 10.0));
        path.push(path[0]);
        let edge = if resp.hovered() { p.accent2 } else { p.border };
        ui.painter().extend(egui::Shape::dashed_line(&path, Stroke::new(1.0, edge), 5.0, 4.0));
        let words = ui.painter().layout_no_wrap("Add a folder…".into(), font(13.5), p.text);
        let start = add.center().x - (words.size().x + 20.0) / 2.0;
        ui.painter().text(pos2(start + 6.0, add.center().y), egui::Align2::CENTER_CENTER, PLUS, font(12.0), p.accent2);
        ui.painter().galley(pos2(start + 20.0, add.center().y - words.size().y / 2.0), words, p.text);
        if resp.clicked() {
            let (picked, wake) = (f.picked.clone(), ctx.clone());
            crate::pool::spawn(move || {
                if let Some(dir) = rfd::FileDialog::new().set_title("Pick a folder with music in it").pick_folder() {
                    picked.lock().unwrap_or_else(|e| e.into_inner()).push(dir);
                    wake.request_repaint();
                }
            });
        }
        ui.add_space(if small { 14.0 } else { 18.0 });
        let mut go = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let later = egui::Button::new(RichText::new("Later").font(font(15.0)).color(p.text)).fill(p.hover).corner_radius(10.0).min_size(vec2(80.0, 42.0));
            let start_w = ui.available_width() - 80.0 - 10.0;
            if ui.add(egui::Button::new(RichText::new("Start Listening").font(font(15.0)).color(p.on_accent())).fill(p.accent).corner_radius(10.0).min_size(vec2(start_w, 42.0))).clicked() {
                go = Some(true);
            }
            if ui.add(later).clicked() {
                go = Some(false);
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("MP3, FLAC, WAV, M4A, OGG, Opus and more. Drop a folder on the window any time to add it.").font(font(12.0)).color(p.dim));
        #[cfg(feature = "e2e")]
        if go.is_none() {
            go = crate::e2e::asked("folders").map(|which| which == "start");
        }
        if back_click.clicked() {
            take_offline_step(OfflineStep::Back);
            self.welcome.folders = None;
            self.welcome.turned = Some((Instant::now(), true));
            return;
        }
        if let Some(keep) = go {
            let f = self.welcome.folders.take().unwrap();
            let mut any = false;
            if keep {
                for pick in &f.picks {
                    if pick.on {
                        crate::folders::add(&pick.path);
                        any = true;
                    } else {
                        crate::folders::remove(&pick.path.to_string_lossy());
                    }
                }
            }
            self.start_offline(&ctx, any);
        }
    }

    /// On, offline: as without Spotify (the offline mode keeps it off the internet),
    /// opening on "Local files" as the folders fill it, when there are any.
    fn start_offline(&mut self, ctx: &egui::Context, folders: bool) {
        take_offline_step(OfflineStep::Done);
        self.start_without_spotify(ctx);
        if folders {
            let list = crate::library::catch_all_or_make();
            self.playlists = crate::library::playlists(&self.spotify_lists);
            let card = self.playlists.iter().find(|c| c.id == list.id).cloned().unwrap_or(list);
            self.go(ctx, crate::Nav::Playlist(card));
        }
    }
}

/// Where the folder step ("Offline & local folders") is, for what it does to Work offline.
#[derive(Clone, Copy, PartialEq, Debug)]
enum OfflineStep {
    /// "Offline & local folders" picked: the folder step shows.
    Shown,
    /// Back, to the ways in.
    Back,
    /// "Start Listening" or "Later": noobify starts, offline.
    Done,
}

/// What a step does: (whether noobify keeps off the internet from now, and what
/// "Work offline" in Settings is set to, if it is set at all). The setting is the
/// listener's only once the step is done; until then noobify just keeps off the
/// internet, and Back is as Settings had it. Set at the pick, a noobify closed on the
/// folder step started next time with Work offline on and the first screen's other
/// ways in on offer: Spotify's then failed as offline, the internet there.
fn offline_step(step: OfflineStep, setting: bool) -> (bool, Option<bool>) {
    match step {
        OfflineStep::Shown => (true, None),
        OfflineStep::Back => (setting, None),
        OfflineStep::Done => (true, Some(true)),
    }
}

fn take_offline_step(step: OfflineStep) {
    match offline_step(step, config::load().work_offline) {
        (_, Some(set)) => crate::settings::set_work_offline(set),
        (off, None) => crate::net::work_offline(off),
    }
}

/// `--pretend-sign-in`, in a test run: "Sign in with Spotify" only waits, asking
/// nothing of Spotify or the browser, for looking at the screen while it waits.
pub fn pretend_sign_in() -> bool {
    crate::offscreen() && crate::args::all().any(|a| a == "--pretend-sign-in")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clear Glass is offered first, and is what a fresh noobify wears where there is glass;
    /// Midnight, beside it, is what stands in where there is none.
    #[test]
    fn clear_glass_is_first_and_midnight_stands_in_for_it() {
        assert_eq!(PRESETS.map(|p| p.1), ["Clear Glass", "Midnight", "Obsidian Dark", "Light"]);
        assert_eq!((PRESETS[0].0, PRESETS[1].0), (config::fresh_theme(true), config::fresh_theme(false)));
        for (n, name, _) in PRESETS {
            assert!(theme::THEMES.iter().any(|t| t.n == n), "{name} is one of the themes");
        }
        assert_eq!(Glass::of(true, || unreachable!("glass asks for no wallpaper")), Glass::Real);
        assert_eq!(Glass::of(false, || true), Glass::Frosted);
        assert_eq!(Glass::of(false, || false), Glass::None, "neither: not offered");
    }

    /// A preset is lit only while the window wears it just as it comes.
    #[test]
    fn a_preset_is_lit_only_as_it_comes() {
        use theme::Behind;
        let with = |theme: u8, backdrop: Behind| config::Config { theme, backdrop, ..Default::default() };
        assert_eq!(worn(&with(GLASS, Behind::Glass)), Some(GLASS));
        assert_eq!(worn(&with(2, Behind::Theme)), Some(2));
        assert_eq!(worn(&with(2, Behind::Glass)), None, "Midnight over the glass isn't Midnight");
        assert_eq!(worn(&with(5, Behind::Theme)), None, "not one of the four");
    }

    #[test]
    fn someone_who_has_been_here_opens_on_the_second_beat() {
        assert_eq!(Beat::first(false, false), Beat::Yours);
        assert_eq!(Beat::first(true, false), Beat::Music);
        assert_eq!(Beat::first(false, true), Beat::Music, "what is said of a sign-in is there");
    }

    /// Online no way is lit before the others; without internet, what is on this computer
    /// leads and what needs the web is greyed and says why.
    #[test]
    fn the_ways_are_equal_online_and_honest_offline() {
        let on = ways(false, false, false, "");
        assert_eq!(on.map(|w| w.0), [Picked::Spotify, Picked::Without, Picked::Offline, Picked::Import]);
        assert!(on.iter().all(|(_, w)| !w.first && !w.muted && w.button.is_none()));
        let off = ways(true, false, false, "");
        assert_eq!(off.map(|w| w.0), [Picked::Offline, Picked::Import, Picked::Spotify, Picked::Without]);
        assert_eq!(off.map(|w| (w.1.first, w.1.muted)), [(true, false), (false, false), (false, true), (false, true)]);
        assert!(off[2].1.about.starts_with("Needs the internet") && off[3].1.about.starts_with("Needs the internet"));
    }

    /// While the browser is waited on, the Spotify card alone waits, with a way out, and the
    /// others still take a click. A file kept says so, and can be let go of.
    #[test]
    fn a_sign_in_waited_on_and_a_file_kept_each_have_a_way_out() {
        let [(_, spotify), rest @ ..] = ways(false, true, false, "");
        assert!(spotify.waiting && spotify.button == Some("Cancel"));
        assert!(rest.iter().all(|(_, w)| !w.waiting && !w.muted && w.button.is_none()));
        let kept = ways(false, false, false, "liked.csv is ready")[3].1;
        assert_eq!((kept.title, kept.button), ("liked.csv is ready", Some("Remove")));
        assert!(ways(false, false, true, "")[3].1.first, "lit while a file is held over the window");
    }

    /// Picking "Offline & local folders" keeps noobify off the internet at once, but Work
    /// offline is the listener's setting only once the folder step is done: closed on
    /// that step, or left by Back, Settings is as it was.
    #[test]
    fn work_offline_is_set_only_once_the_folder_step_is_done() {
        for setting in [false, true] {
            assert_eq!(offline_step(OfflineStep::Shown, setting), (true, None), "off the internet, nothing set");
            assert_eq!(offline_step(OfflineStep::Back, setting), (setting, None), "as Settings had it");
            assert_eq!(offline_step(OfflineStep::Done, setting), (true, Some(true)));
        }
    }
}
