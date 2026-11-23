//! "Save to": where a song is kept, picked in one place. The heart saves a song to
//! Liked Songs with one click; clicked again (or right-clicked, or "Save to
//! playlists…" in a song's menu) it opens this panel: Liked Songs and every playlist,
//! each ticked when the song is in it, any number of them changed at once. A change
//! is made as it is clicked, so there is nothing to confirm or lose.

use crate::api::{Card, Track};
use crate::theme::{self, icons, pal};
use crate::views::{cover, ctl_at, icon_at, text_in};
use crate::{App, Edit, Kind, NameDialog, library};
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, Sense, Stroke, Ui, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The id Liked Songs goes by among the playlists here.
const LIKED: &str = "liked";
const WIDTH: f32 = 340.0;
const ROW: f32 = 50.0;
/// A list longer than this gets a box to find a playlist by name.
const FIND_FROM: usize = 6;

pub struct SaveTo {
    track: Track,
    /// The control it was opened from: the panel opens beside it.
    from: Rect,
    find: String,
    /// The playlists' ids in the order shown, as they were when it opened (so a row
    /// doesn't jump away from the pointer when ticked), and how many of them the
    /// song was in then.
    order: Vec<String>,
    saved_in: usize,
    /// Whether the song is in each, by id; `None` while Spotify is asked.
    held: Arc<Mutex<HashMap<String, Option<bool>>>>,
    /// The number of songs added here to each playlist, for the line under its name.
    added: HashMap<String, usize>,
    /// The frame it opened on: that frame's click is the one that opened it.
    opened: u64,
}

impl SaveTo {
    /// Whether this is open for the song `uri`.
    pub fn is_for(&self, uri: &str) -> bool {
        self.track.uri == uri
    }
}

impl App {
    /// Opens "Save to" for `track` beside `from`.
    pub(crate) fn open_save_to(&mut self, ctx: &egui::Context, track: Track, from: Rect) {
        let ids: Vec<String> = self.playlists.iter().map(|c| c.id.clone()).collect();
        let mut held = library::holding(&track.uri, &ids);
        held.insert(LIKED.to_owned(), Some(self.is_liked(&track.uri)));
        // Liked Songs first, then the playlists the song is in, then the rest, each in
        // the library's order.
        let is_in = |id: &str| held.get(id).copied().flatten() == Some(true);
        let mut order: Vec<String> = Vec::new();
        if is_in(LIKED) {
            order.push(LIKED.to_owned());
        }
        order.extend(ids.iter().filter(|id| is_in(id)).cloned());
        let saved_in = order.len();
        if !is_in(LIKED) {
            order.push(LIKED.to_owned());
        }
        order.extend(ids.iter().filter(|id| !is_in(id)).cloned());
        let unknown: Vec<String> = held.iter().filter(|(_, h)| h.is_none()).map(|(id, _)| id.clone()).collect();
        let held = Arc::new(Mutex::new(held));
        if !unknown.is_empty() {
            self.ask_spotify(ctx, &track.uri, unknown, &held);
        }
        self.save_to = Some(SaveTo { track, from, find: String::new(), order, saved_in, held, added: crate::youtube::added_counts(), opened: ctx.cumulative_pass_nr() });
    }

    /// Reads the songs of Spotify's playlists `ids` (one at a time, the way opening
    /// them does), ticking each as it comes. It stops when the panel closes.
    fn ask_spotify(&self, ctx: &egui::Context, uri: &str, ids: Vec<String>, held: &Arc<Mutex<HashMap<String, Option<bool>>>>) {
        let (player, held, ctx, uri) = (self.player.clone(), Arc::downgrade(held), ctx.clone(), uri.to_owned());
        std::thread::spawn(move || {
            for id in ids {
                let Some(held) = held.upgrade() else { return };
                let pid = id.clone();
                let listed = player.as_ref().and_then(|p| p.through(|session| async move { crate::shelf::playlist_uris(&session, &pid).await }).ok()?.ok());
                if let Some(listing) = &listed {
                    library::remember_listing(&id, &listing.uris);
                }
                // One that can't be read now counts as not holding the song: ticking it
                // still adds it here.
                let now = library::holding(&uri, std::slice::from_ref(&id)).remove(&id).flatten().unwrap_or(false);
                held.lock().unwrap().insert(id, Some(now));
                ctx.request_repaint();
            }
        });
    }

    /// Draws "Save to" while it is open, and carries out what is clicked in it.
    pub(crate) fn save_to_ui(&mut self, ctx: &egui::Context) {
        let Some(s) = &mut self.save_to else { return };
        let p = pal();
        let screen = ctx.content_rect();
        // Beside the control: above it in the lower half of the window, else below,
        // and kept inside the window.
        let up = s.from.center().y > screen.center().y;
        let x = (s.from.center().x - WIDTH / 2.0).clamp(screen.left() + 8.0, screen.right() - WIDTH - 8.0 - 28.0);
        let (at, pivot) = if up { (pos2(x, s.from.top() - 8.0), Align2::LEFT_BOTTOM) } else { (pos2(x, s.from.bottom() + 8.0), Align2::LEFT_TOP) };
        let room = if up { s.from.top() - screen.top() } else { screen.bottom() - s.from.bottom() } - 24.0;

        let mut toggle: Option<(String, bool)> = None;
        let (mut close, mut new) = (false, false);
        let held = s.held.lock().unwrap().clone();
        let shown = egui::Area::new(egui::Id::unique("save-to"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.bg.to_opaque())
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(14.0)
                    .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(110) })
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH);
                        // The song, so it is clear what is being saved.
                        let (head, _) = ui.allocate_exact_size(vec2(WIDTH, 48.0), Sense::hover());
                        let art = Rect::from_min_size(head.min + vec2(0.0, 2.0), vec2(44.0, 44.0));
                        cover(ui, art, s.track.art.as_deref(), 6.0, &s.track.name, Kind::Album);
                        let words = Rect::from_min_max(pos2(art.right() + 12.0, head.top()), pos2(head.right() - 34.0, head.bottom()));
                        let (top, rest) = words.split_top_bottom_at_y(head.top() + 15.0);
                        let (mid, low) = rest.split_top_bottom_at_y(rest.top() + 18.0);
                        text_in(ui, top, "Save to", 11.5, p.accent2);
                        crate::views::font_in(ui, mid, &s.track.name, FontId::new(14.5, theme::bold()), p.text);
                        text_in(ui, low, &s.track.artists, 12.0, p.dim);
                        let x = Rect::from_center_size(pos2(head.right() - 12.0, head.top() + 12.0), vec2(24.0, 24.0));
                        close |= ctl_at(ui, x, "save-to-close", "\u{f00d}", 12.0, p.dim, "Close").clicked();
                        ui.add_space(10.0);

                        // Finding a playlist by name, in a long list.
                        if s.order.len() > FIND_FROM {
                            let field = egui::Frame::new()
                                .fill(p.tile)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin::symmetric(10, 7))
                                .show(ui, |ui| ui.add(egui::TextEdit::singleline(&mut s.find).hint_text(format!("{}  Find a playlist", icons().search)).frame(egui::Frame::NONE).desired_width(WIDTH - 20.0)))
                                .inner;
                            if ctx.cumulative_pass_nr() == s.opened + 1 {
                                field.request_focus();
                            }
                            ui.add_space(6.0);
                        }
                        let find = s.find.trim().to_lowercase();
                        if find.is_empty() {
                            new = place_row(ui, None, "New playlist", "With this song in it", Mark::New).clicked();
                        }
                        ui.add_space(2.0);
                        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, p.border));
                        ui.add_space(6.0);

                        let listed: Vec<(usize, &String)> = s
                            .order
                            .iter()
                            .enumerate()
                            .filter(|(_, id)| find.is_empty() || name_of(id, &self.playlists).to_lowercase().contains(&find))
                            .collect();
                        egui::ScrollArea::vertical().max_height((room - 190.0).clamp(150.0, 360.0)).auto_shrink([false, true]).show(ui, |ui| {
                            if listed.is_empty() {
                                ui.add_space(10.0);
                                ui.label(egui::RichText::new("No playlist by that name").size(12.5).color(p.dim));
                                ui.add_space(10.0);
                            }
                            for (n, (place, id)) in listed.iter().enumerate() {
                                // Two parts when not finding: where it is, then the rest.
                                if find.is_empty() && (n == 0 || *place == s.saved_in) {
                                    let words = if *place < s.saved_in { "Saved in" } else { "Your playlists" };
                                    if n > 0 {
                                        ui.add_space(6.0);
                                    }
                                    ui.label(egui::RichText::new(words).size(11.5).color(p.dim));
                                    ui.add_space(2.0);
                                }
                                let card = self.playlists.iter().find(|c| c.id == **id);
                                let mark = match held.get(*id).copied().flatten() {
                                    Some(true) => Mark::On,
                                    Some(false) => Mark::Off,
                                    None => Mark::Asking,
                                };
                                let (name, sub) = describe(id, card, &s.added);
                                let pictured = if **id == LIKED { Some((&*LIKED_CARD, true)) } else { card.map(|c| (c, false)) };
                                let resp = place_row(ui, pictured, &name, &sub, mark);
                                if resp.clicked() && mark != Mark::Asking {
                                    toggle = Some(((*id).clone(), mark == Mark::Off));
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Changes are saved as you click").size(11.5).color(p.dim));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                close |= ui.add(egui::Button::new(egui::RichText::new("Done").size(13.0).color(p.text)).fill(p.accent.gamma_multiply(0.55)).corner_radius(8.0).min_size(vec2(64.0, 28.0))).clicked();
                            });
                        });
                    });
            });
        // Escape, or a click anywhere else, closes it.
        let clicked_away = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !shown.response.rect.contains(at)));
        close |= ctx.input(|i| i.key_pressed(Key::Escape)) || (clicked_away && ctx.cumulative_pass_nr() > s.opened);

        let track = s.track.clone();
        if let Some((id, on)) = toggle {
            s.held.lock().unwrap().insert(id.clone(), Some(on));
            self.put(ctx, &track, &id, on);
        }
        if new {
            self.dialog = Some(NameDialog { heading: "New playlist", text: track.name.clone(), rename: None, with: vec![track] });
            close = true;
        }
        if close {
            self.save_to = None;
        }
    }

    /// Puts the song in the playlist `id` (or Liked Songs), or takes it out.
    fn put(&mut self, ctx: &egui::Context, track: &Track, id: &str, on: bool) {
        if id == LIKED {
            self.set_liked(track.clone(), on);
            self.toast = Some((std::time::Instant::now(), if on { "Saved to Liked Songs".to_owned() } else { "Removed from Liked Songs".to_owned() }));
            return;
        }
        let Some(list) = self.playlists.iter().find(|c| c.id == id).cloned() else { return };
        if on {
            self.edit(ctx, Edit::Add(list, vec![track.clone()]));
            if self.page.playlist_id.as_deref() == Some(id) && !self.page.tracks.iter().any(|t| t.uri == track.uri) {
                self.page.tracks.push(track.clone());
            }
        } else {
            library::remove(id, &track.uri);
            if self.page.playlist_id.as_deref() == Some(id) {
                self.page.tracks.retain(|t| t.uri != track.uri);
            }
            self.playlists = library::playlists(&self.spotify_lists);
            self.toast = Some((std::time::Instant::now(), format!("Removed from \"{}\"", list.name)));
        }
    }
}

static LIKED_CARD: std::sync::LazyLock<Card> = std::sync::LazyLock::new(|| Card { id: LIKED.to_owned(), name: "Liked Songs".to_owned(), ..Default::default() });

fn name_of<'a>(id: &str, playlists: &'a [Card]) -> &'a str {
    if id == LIKED { "Liked Songs" } else { playlists.iter().find(|c| c.id == id).map_or("", |c| c.name.as_str()) }
}

/// A playlist's name, and the line under it.
fn describe(id: &str, card: Option<&Card>, added: &HashMap<String, usize>) -> (String, String) {
    if id == LIKED {
        return ("Liked Songs".to_owned(), "Your library".to_owned());
    }
    let Some(c) = card else { return (String::new(), String::new()) };
    let sub = if library::is_own(id) {
        let n = added.get(id).copied().unwrap_or(0);
        if n == 1 { "1 song".to_owned() } else { format!("{n} songs") }
    } else if c.sub.is_empty() {
        "Spotify playlist".to_owned()
    } else {
        format!("Spotify · {}", c.sub)
    };
    (c.name.clone(), sub)
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    On,
    Off,
    /// Spotify is being asked whether it is in there.
    Asking,
    /// The "New playlist" row.
    New,
}

/// One row: the playlist's cover, its name and a line under it, and its tick.
fn place_row(ui: &mut Ui, card: Option<(&Card, bool)>, name: &str, sub: &str, mark: Mark) -> egui::Response {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let resp = resp.on_hover_cursor(if mark == Mark::Asking { egui::CursorIcon::Default } else { egui::CursorIcon::PointingHand });
    if resp.hovered() {
        ui.painter().rect_filled(rect, 8.0, p.hover);
    }
    let art = Rect::from_min_size(pos2(rect.left() + 6.0, rect.center().y - 19.0), vec2(38.0, 38.0));
    match (mark, card) {
        (Mark::New, _) => {
            ui.painter().rect_filled(art, 6.0, p.tile);
            ui.painter().rect_stroke(art, 6.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            icon_at(ui, art.center(), "+", 16.0, p.accent);
        }
        (_, Some((c, true))) => cover(ui, art, None, 6.0, &c.name, Kind::Liked),
        (_, Some((c, false))) => cover(ui, art, c.art.as_deref(), 6.0, &c.name, Kind::Playlist),
        (_, None) => {}
    }
    let words = Rect::from_min_max(pos2(art.right() + 12.0, rect.top() + 7.0), pos2(rect.right() - 44.0, rect.bottom() - 7.0));
    let (top, low) = words.split_top_bottom_at_fraction(0.55);
    text_in(ui, top, name, 14.0, if mark == Mark::On { p.accent } else { p.text });
    text_in(ui, low, sub, 11.5, p.dim);
    let tick = pos2(rect.right() - 20.0, rect.center().y);
    match mark {
        Mark::On => {
            ui.painter().circle_filled(tick, 10.0, p.accent);
            let on = contrast(p.accent);
            let stroke = Stroke::new(2.0, on);
            ui.painter().line_segment([tick + vec2(-4.5, 0.2), tick + vec2(-1.2, 3.4)], stroke);
            ui.painter().line_segment([tick + vec2(-1.2, 3.4), tick + vec2(4.8, -3.6)], stroke);
        }
        Mark::Off => {
            let ring = if resp.hovered() { p.text } else { p.dim.gamma_multiply(0.8) };
            ui.painter().circle_stroke(tick, 9.5, Stroke::new(1.5, ring));
        }
        Mark::Asking => {
            ui.put(Rect::from_center_size(tick, vec2(16.0, 16.0)), egui::Spinner::new().size(14.0).color(p.dim));
        }
        Mark::New => {}
    }
    if mark == Mark::Asking { resp.on_hover_text("Checking with Spotify whether the song is in it") } else { resp }
}

/// Black or white, whichever reads better on `fill`.
fn contrast(fill: Color32) -> Color32 {
    let lum = 0.2126 * fill.r() as f32 + 0.7152 * fill.g() as f32 + 0.0722 * fill.b() as f32;
    if lum > 150.0 { Color32::from_gray(20) } else { Color32::WHITE }
}
