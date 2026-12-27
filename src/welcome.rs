//! The first screen: one card, three ways in. Sign in with Spotify, go on without it
//! (YouTube and SoundCloud), or use noobify offline, with the music on this PC. The
//! last turns on "Work offline" and asks, on the same card, where that music is (see
//! `folders`). The tour (`tour`) follows, as it does after any of them.
//!
//! With no internet as the screen opens, using it offline comes first and the other
//! two wait, greyed, until it's back. While the Spotify sign-in waits on the browser,
//! the other two still take a click, which drops the sign-in.

use crate::theme::{self, pal};
use crate::views::{paint_logo, title_drag, window_buttons, wordmark};
use crate::{App, config};
use eframe::egui::{self, Align, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SPOTIFY: &str = "\u{f1bc}";
const GLOBE: &str = "\u{f0ac}";
const OFFLINE: &str = "\u{f05aa}";
const LOCK: &str = "\u{f023}";
const CHEVRON: &str = "\u{f054}";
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

/// Where the first screen is.
#[derive(Default)]
pub struct Welcome {
    /// The folder step, once "Use it offline" was picked.
    folders: Option<Folders>,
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

/// One way in, as a row of the card.
struct Way<'a> {
    icon: &'a str,
    title: &'a str,
    about: &'a str,
    /// The way most people want: lit.
    first: bool,
    /// Can't be taken just now (no internet): greyed, and takes no click.
    muted: bool,
    /// Its icon in the quieter accent (offline's).
    soft: bool,
}

/// What was clicked on the card.
#[derive(PartialEq, Clone, Copy)]
enum Picked {
    Spotify,
    Without,
    Offline,
    Cancel,
}

/// The card's words, in the app's own face.
fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Paints one way in; gives whether it was clicked. `waiting`: the row waits on the
/// Spotify sign-in, with a spinner and a Cancel button (whose click is given as the
/// second answer).
fn way(ui: &mut Ui, w: &Way, small: bool, waiting: bool) -> (bool, bool) {
    let p = pal();
    let fade = |c: Color32| if w.muted { c.gamma_multiply(0.45) } else { c };
    let width = ui.available_width();
    let (pad_x, pad_y) = if small { (12.0, 9.0) } else { (14.0, 11.0) };
    const ICON: f32 = 36.0;
    const GAP: f32 = 12.0;
    let cancel = waiting.then(|| ui.painter().layout_no_wrap("Cancel".into(), font(13.0), p.text));
    let right = match &cancel {
        Some(g) => g.size().x + 28.0,
        None if w.muted => 0.0,
        None => 14.0,
    };
    let text_w = (width - 2.0 * pad_x - ICON - GAP - GAP - right).max(60.0);
    let title = ui.painter().layout(w.title.to_owned(), font(15.0), fade(p.text), text_w);
    let about = ui.painter().layout(w.about.to_owned(), font(12.5), fade(p.dim), text_w);
    let words_h = title.size().y + 2.0 + about.size().y;
    let h = words_h.max(ICON) + 2.0 * pad_y;
    let sense = if w.muted || waiting { Sense::hover() } else { Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), sense);
    let hot = resp.hovered() && !w.muted && !waiting;
    let painter = ui.painter();
    if w.first {
        painter.rect_filled(rect, 10.0, fade(p.accent.gamma_multiply(if hot { 0.2 } else { 0.14 })));
        painter.rect_stroke(rect, 10.0, Stroke::new(1.0, fade(p.accent.gamma_multiply(0.45))), egui::StrokeKind::Inside);
    } else {
        painter.rect_filled(rect, 10.0, fade(p.hover));
        if hot {
            painter.rect_filled(rect, 10.0, p.text.gamma_multiply(0.05));
        }
    }
    let icon = Rect::from_min_size(pos2(rect.left() + pad_x, rect.center().y - ICON / 2.0), vec2(ICON, ICON));
    if waiting {
        egui::Spinner::new().size(18.0).color(p.accent).paint_at(ui, Rect::from_center_size(icon.center(), vec2(18.0, 18.0)));
        ui.ctx().request_repaint();
    } else {
        let (fill, ink) = if w.first { (p.accent, p.on_accent()) } else { (p.text.gamma_multiply(0.07), if w.soft { p.accent2 } else { p.text }) };
        painter.rect_filled(icon, 9.0, fade(fill));
        painter.text(icon.center(), egui::Align2::CENTER_CENTER, w.icon, font(18.0), fade(ink));
    }
    let x = icon.right() + GAP;
    let y = rect.center().y - words_h / 2.0;
    let about_h = title.size().y + 2.0;
    painter.galley(pos2(x, y), title, p.text);
    painter.galley(pos2(x, y + about_h), about, p.dim);
    let mut cancelled = false;
    if let Some(g) = cancel {
        let b = Rect::from_min_size(pos2(rect.right() - pad_x - g.size().x - 28.0, rect.center().y - 15.0), vec2(g.size().x + 28.0, 30.0));
        let r = ui.interact(b, ui.scope_id().with("welcome-cancel"), Sense::click());
        ui.painter().rect_filled(b, 8.0, if r.hovered() { p.text.gamma_multiply(0.16) } else { p.hover });
        ui.painter().galley(b.center() - g.size() / 2.0, g, p.text);
        cancelled = r.clicked();
    } else if !w.muted {
        painter.text(pos2(rect.right() - pad_x - 5.0, rect.center().y), egui::Align2::CENTER_CENTER, CHEVRON, font(11.0), p.dim);
    }
    (resp.clicked(), cancelled)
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

/// The name and logo at the top of the card: stacked, or side by side on a short window.
fn brand(ui: &mut Ui, small: bool) {
    let p = pal();
    if small {
        let name = ui.painter().layout_job(wordmark(28.0));
        let tag = ui.painter().layout_no_wrap("Music, minus the bloat".into(), font(13.0), p.dim);
        let words_w = name.size().x.max(tag.size().x);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
        let left = row.center().x - (46.0 + 12.0 + words_w) / 2.0;
        paint_logo(ui, Rect::from_min_size(pos2(left, row.center().y - 23.0), vec2(46.0, 46.0)));
        let top = row.center().y - (name.size().y + tag.size().y) / 2.0;
        let x = left + 46.0 + 12.0;
        let below = name.size().y;
        ui.painter().galley(pos2(x, top), name, p.text);
        ui.painter().galley(pos2(x, top + below), tag, p.dim);
        ui.add_space(16.0);
    } else {
        ui.vertical_centered(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
            paint_logo(ui, mark);
            ui.add_space(10.0);
            ui.label(wordmark(34.0));
            ui.label(RichText::new("Music, minus the bloat").font(font(13.0)).color(p.dim));
        });
        ui.add_space(22.0);
    }
}

impl App {
    /// The first screen, until one of its ways is taken.
    pub(crate) fn login_ui(&mut self, ui: &mut Ui) {
        let p = pal();
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let area = ui.max_rect();
            let strip = Rect::from_min_size(area.min, vec2(area.width(), 44.0));
            title_drag(ui, strip);
            let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(strip.shrink(8.0)).layout(Layout::right_to_left(Align::Center)));
            window_buttons(&mut corner);
            let small = area.height() < 600.0;
            let folders = self.welcome.folders.is_some();
            // Everything on one solid card: whatever the wallpaper behind (a bright or
            // moving one), the words stay readable.
            let width = (area.width() - 32.0).min(if folders { 520.0 } else { 468.0 });
            let top = if small { 44.0 } else { (area.height() * 0.12).max(52.0) };
            let card = Rect::from_min_size(pos2(area.center().x - width / 2.0, area.top() + top), vec2(width, area.bottom() - area.top() - top - 16.0));
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(card));
            let margin = if small { egui::Margin { left: 24, right: 24, top: 20, bottom: 16 } } else { egui::Margin { left: 28, right: 28, top: 28, bottom: 22 } };
            egui::Frame::new()
                .fill(p.bg.to_opaque())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(16.0)
                .shadow(egui::Shadow { offset: [0, 8], blur: 32, spread: 0, color: Color32::from_black_alpha(110) })
                .inner_margin(margin)
                .show(&mut inside, |ui| {
                    ui.set_width(width - margin.sum().x);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if folders {
                        self.folder_step(ui, small, card.bottom() - 16.0);
                    } else {
                        self.ways(ui, small);
                    }
                });
        });
    }

    /// Whether the first screen is at its folder step.
    #[cfg(feature = "e2e")]
    pub(crate) fn welcome_folders(&self) -> bool {
        self.welcome.folders.is_some()
    }

    /// The three ways in.
    fn ways(&mut self, ui: &mut Ui, small: bool) {
        let p = pal();
        let ctx = ui.ctx().clone();
        // Whether the internet is there, looked at again every second while this shows.
        ctx.request_repaint_after(NET_EVERY);
        let offline = !internet_up();
        brand(ui, small);
        let spotify = Way { icon: SPOTIFY, title: "Sign in with Spotify", about: "Brings in your liked songs, playlists and search. The music plays from YouTube and SoundCloud.", first: true, muted: false, soft: false };
        let without = Way { icon: GLOBE, title: "Continue without Spotify", about: "Search and play from YouTube and SoundCloud. Connect Spotify any time from the account menu.", first: false, muted: false, soft: false };
        let alone = Way { icon: OFFLINE, title: "Use it offline", about: concat!("Plays the music on ", crate::os::this_pc!(), ", and nothing else. Nothing is looked up, downloaded or shared."), first: false, muted: false, soft: true };
        let mut picked = None;
        let gap = 8.0;
        if offline && !self.signing_in {
            // No internet: offline first; the other two wait for it.
            let mut note = egui::text::LayoutJob::default();
            note.append(OFFLINE, 0.0, egui::TextFormat { font_id: font(13.0), color: p.accent2, valign: Align::Center, ..Default::default() });
            note.append("  No internet right now. Start offline, connect later.", 0.0, egui::TextFormat { font_id: font(12.5), color: p.text, valign: Align::Center, ..Default::default() });
            egui::Frame::new().fill(p.accent2.gamma_multiply(0.12)).corner_radius(9.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(note);
            });
            ui.add_space(10.0);
            let first = Way { first: true, about: concat!("Plays the music on ", crate::os::this_pc!(), ", and nothing else. Switch it off any time in Settings."), ..alone };
            if way(ui, &first, small, false).0 {
                picked = Some(Picked::Offline);
            }
            for w in [spotify, without] {
                ui.add_space(gap);
                way(ui, &Way { first: false, muted: true, about: "Needs the internet.", ..w }, small, false);
            }
            ui.add_space(if small { 14.0 } else { 18.0 });
            footnote(ui, Some(LOCK), concat!("No account. Your library and stats stay on ", crate::os::this_pc!(), "."));
        } else {
            let waiting = self.signing_in;
            let first = if waiting { Way { title: "Waiting for Spotify", about: "Approve noobify in the browser tab that opened. It gives up by itself after five minutes.", ..spotify } } else { spotify };
            let (clicked, cancel) = way(ui, &first, small, waiting);
            if clicked {
                picked = Some(Picked::Spotify);
            } else if cancel {
                picked = Some(Picked::Cancel);
            }
            ui.add_space(gap);
            if way(ui, &without, small, false).0 {
                picked = Some(Picked::Without);
            }
            ui.add_space(gap);
            if way(ui, &alone, small, false).0 {
                picked = Some(Picked::Offline);
            }
            ui.add_space(if small { 14.0 } else { 18.0 });
            if waiting {
                footnote(ui, None, "Changed your mind? Pick another way; the sign-in is dropped.");
                // A sign-in left in the browser is given up on by itself, too.
                if self.sign_in_began.is_some_and(|at| at.elapsed() > Duration::from_secs(300)) {
                    self.cancel_sign_in(Some("Spotify sign-in timed out. Try again when you're ready."));
                }
                ctx.request_repaint_after(Duration::from_secs(1));
            } else {
                footnote(ui, Some(LOCK), concat!("No account. Your library and stats stay on ", crate::os::this_pc!(), "."));
                ui.add_space(4.0);
                footnote(ui, None, "Coming from Apple Music? Import after setup \u{2192} Settings.");
            }
        }
        if let Some(n) = &self.notice {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(crate::said::short(n, "Spotify")).font(font(12.5)).color(theme::danger())));
        }
        // (A test's click, off-screen: the way it names, as if clicked.)
        #[cfg(feature = "e2e")]
        crate::e2e::shown("welcome", if offline && !self.signing_in { "offline-first" } else { "three-ways" });
        #[cfg(feature = "e2e")]
        if picked.is_none() {
            picked = match crate::e2e::asked("welcome").as_deref() {
                Some("without") if !offline => Some(Picked::Without),
                Some("offline") => Some(Picked::Offline),
                _ => None,
            };
        }
        // Another way taken while the sign-in waits drops it first.
        if self.signing_in && matches!(picked, Some(Picked::Without | Picked::Offline | Picked::Cancel)) {
            self.cancel_sign_in(None);
        }
        match picked {
            Some(Picked::Spotify) => {
                // As Spotify's own player, with nothing to set up; or through the
                // listener's own developer app, when Settings names one.
                let own = config::load().own_app_id;
                self.client_id = if crate::auth::is_client_id(&own) { own } else { crate::auth::player_id() };
                if pretend_sign_in() {
                    self.signing_in = true;
                    (self.sign_in_began, self.sign_in_cancelled, self.notice) = (Some(Instant::now()), false, None);
                } else {
                    self.sign_in(&ctx, None);
                }
            }
            Some(Picked::Without) => self.start_without_spotify(&ctx),
            Some(Picked::Offline) => {
                // (Kept off the internet from here; "Work offline" itself is set
                // once the folder step is done: see `offline_step`.)
                take_offline_step(OfflineStep::Shown);
                self.notice = None;
                self.welcome.folders = Some(Folders::new());
            }
            Some(Picked::Cancel) | None => {}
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
            if ui.add(egui::Button::new(RichText::new("Start listening").font(font(15.0)).color(p.on_accent())).fill(p.accent).corner_radius(10.0).min_size(vec2(start_w, 42.0))).clicked() {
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

/// Where the folder step ("Use it offline") is, for what it does to Work offline.
#[derive(Clone, Copy, PartialEq, Debug)]
enum OfflineStep {
    /// "Use it offline" picked: the folder step shows.
    Shown,
    /// Back, to the three ways in.
    Back,
    /// "Start listening" or "Later": noobify starts, offline.
    Done,
}

/// What a step does: (whether noobify keeps off the internet from now, and what
/// "Work offline" in Settings is set to, if it is set at all). The setting is the
/// listener's only once the step is done; until then noobify just keeps off the
/// internet, and Back is as Settings had it. Set at the pick, a noobify closed on the
/// folder step started next time with Work offline on and the first screen's other two
/// ways in on offer: "Sign in with Spotify" then failed as offline, the internet there.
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

    /// Picking "Use it offline" keeps noobify off the internet at once, but Work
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
