//! The party's chat in the window (see `party_chat`): its view in the party's panel, what is
//! said beside the picture of whoever says it while that view is shut, and the moment
//! "party time" gets.
//!
//! What anyone said is painted as words, and there is nothing in them to click: no address
//! is opened, no picture fetched. The one thing that is a button is a song named beside
//! them, which goes to the party's queue.

use super::*;
use crate::emoji::{self, Line as Words};
use crate::party_anchors;
use crate::party_chat::{self as chat, Row, Said, Song};

const PAPER: &str = "\u{f1d8}";
const TALK: &str = "\u{f086}";
const NOTE: &str = "\u{f001}";
const BELL: &str = "\u{f0f3}";
const BELL_OFF: &str = "\u{f1f6}";
const SHIELD: &str = "\u{f132}";
/// What the chat's buttons say they do.
const MODERATE: &str = "Chat moderation";
const MUTE: &str = "Mute chat alerts";
const UNMUTE: &str = "Unmute chat alerts";
const ATTACH: &str = "Attach current song";
const NOTHING_ON: &str = "Play a track to attach it";
const SEND: &str = "Send (Enter)";
/// A picture beside someone's words, and from it to them.
const FACE: f32 = 24.0;
const FACE_GAP: f32 = 9.0;
/// A bubble: how wide it is at most, how much of it is what is said, and its margins.
const BUBBLE_WIDE: f32 = 320.0;
const BUBBLE_ROWS: usize = 2;
const BUBBLE_PAD: egui::Vec2 = vec2(10.0, 6.0);
const BUBBLE_ROUND: f32 = 10.0;
/// Whoever says it, in a bubble over the player bar's button: they have no picture there.
const BUBBLE_FACE: f32 = 16.0;
/// How far its tail reaches; from a bubble on the page to a picture in the panel beside it;
/// and how much further up than that picture it ends, over the page's own heading.
const TAIL: f32 = 7.0;
const REACH: f32 = 26.0;
const UP: f32 = 4.0;
/// How far inside the page's edges it stays.
const TILE_EDGE: f32 = 8.0;

/// Who is in the party, as `party_chat` needs them.
fn people(party: Option<&crate::along::Party>) -> chat::People {
    let Some(party) = party else { return chat::People::default() };
    chat::People { me: party.me.clone(), names: std::iter::once(&party.host).chain(&party.members).map(|m| (m.id.clone(), chat::said(&m.name, 40))).collect() }
}

/// Takes up what was said since the last frame, before this one is drawn.
pub(super) fn step(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    chat::chat().step(now, &people(crate::along::party().as_ref()), chat::muted());
}

/// A dot saying something was said that isn't read yet, on its own ground.
pub(super) fn pip(ui: &Ui, at: egui::Pos2) {
    ui.painter().circle_filled(at, 6.0, theme::viz_ground(0.0, true).to_opaque());
    ui.painter().circle_filled(at, 4.0, pal().accent);
}

/// How many lines there are to read (none without a chat).
pub(super) fn unread() -> usize {
    if chat::on() { chat::chat().unread } else { 0 }
}

/// Who is saying something beside their picture now.
pub(super) fn speaking() -> Option<String> {
    (chat::on() && !chat::muted()).then(|| chat::chat().bubble().map(|b| b.from.clone())).flatten()
}

/// One of the names over the panel, lit where it is `on`. Whether it was clicked.
fn tab(ui: &mut Ui, row: Rect, label: &str, on: bool, unread: bool) -> bool {
    let p = pal();
    let text = RichText::new(label).size(13.0).monospace().color(if on { p.accent } else { p.dim });
    let tab = ui.add(Label::new(text).extend().selectable(false).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
    if on {
        ui.painter().hline(tab.rect.x_range(), row.bottom() - 1.0, Stroke::new(2.0, p.accent));
    }
    if unread {
        pip(ui, tab.rect.right_top() + vec2(3.0, 1.0));
    }
    tab.clicked()
}

/// The line between what was said on one song and on the next.
fn divider(ui: &mut Ui, title: &str) {
    let p = pal();
    ui.add_space(8.0);
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let words = format!("Now playing: {title}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("\u{2014} {words} \u{2014}")));
    let line = Words::new(ui.ctx(), &[(&words, theme::font(11.5), p.dim)], (row.width() - 44.0).max(20.0), 1);
    let at = snap(ui, Rect::from_center_size(row.center(), line.size()));
    let y = at.center().y;
    // (Its dashes, as long as there is room for.)
    for (from, to) in [(row.left(), at.left() - 8.0), (at.right() + 8.0, row.right())] {
        ui.painter().hline(from..=to, y, Stroke::new(1.0, faint(0.16)));
    }
    line.paint(ui.ctx(), ui.painter(), at.min, 1.0);
    if line.galley.elided {
        resp.on_hover_text(theme::drawable(ui.ctx(), &words, &theme::font(13.0)));
    }
}

/// A song someone named: a click adds it to the party's queue.
fn song_chip(ui: &mut Ui, song: &Song, salt: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let p = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(("chat-song", salt)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Add {} by {} to the queue", song.title, song.artist)));
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || resp.has_focus(), theme::secs(0.12));
    let shown = snap(ui, rect);
    ui.painter().rect(shown, 8.0, p.hover.lerp_to_gamma(p.accent, 0.10 * lit), Stroke::new(1.0, p.border.lerp_to_gamma(p.accent, 0.35 + 0.45 * lit)), egui::StrokeKind::Inside);
    icon_at(ui, pos2(shown.left() + 17.0, shown.center().y), NOTE, 13.0, p.accent);
    icon_at(ui, pos2(shown.right() - 16.0, shown.center().y), "+", 13.0, if lit > 0.5 { p.text } else { p.dim });
    let text = Rect::from_min_max(pos2(shown.left() + 32.0, shown.top()), pos2(shown.right() - 30.0, shown.bottom()));
    let mid = shown.center().y;
    if song.artist.is_empty() {
        text_in(ui, text, &song.title, 12.5, p.text);
    } else {
        text_in(ui, Rect::from_min_max(pos2(text.left(), mid - 16.0), pos2(text.right(), mid)), &song.title, 12.5, p.text);
        text_in(ui, Rect::from_min_max(pos2(text.left(), mid), pos2(text.right(), mid + 16.0)), &song.artist, 11.0, p.dim);
    }
    hover(resp, "Add to the party's queue").clicked()
}

/// What was clicked in the chat, done once it is drawn (nothing of it is held then).
#[derive(Default)]
struct Did {
    queue: Option<Song>,
    copy: Option<String>,
    mute: Option<(String, bool)>,
}

/// How high each line was when it was last drawn, by what is in it.
type Heights = std::collections::HashMap<egui::Id, f32>;

/// Everything said, oldest first. A line out of sight is room as high as it was, and no more.
fn rows(ui: &mut Ui, chat: &chat::Chat, me: &str, moderates: bool, mutes: &[String]) -> Did {
    let p = pal();
    let ctx = ui.ctx().clone();
    let mut did = Did::default();
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut last: Option<&chat::Line> = None;
    let kept = ui.scope_id().with("chat-heights");
    let was: Heights = ctx.data_mut(|d| d.remove_temp(kept)).unwrap_or_default();
    let mut is = Heights::with_capacity(chat.rows.len());
    let seen = ui.clip_rect().y_range().expand(60.0);
    let across = (ui.available_width().to_bits(), ctx.pixels_per_point().to_bits());
    for (n, row) in chat.rows.iter().enumerate() {
        let line = match row {
            Row::Playing(title) => {
                divider(ui, title);
                last = None;
                continue;
            }
            Row::Line(line) => line,
        };
        let first = last.is_none_or(|l| l.from != line.from || l.mine != line.mine || l.name != line.name && !line.mine);
        last = Some(line);
        let from = ui.cursor().top();
        let key = egui::Id::unique((across, first, line.mine, &line.name, &line.text, line.song.as_ref().map(|s| s.artist.is_empty())));
        if let Some(high) = was.get(&key).filter(|h| !seen.intersects(egui::Rangef::new(from, from + **h))) {
            ui.add_space(*high);
            is.insert(key, *high);
            continue;
        }
        ui.add_space(if first { 9.0 } else { 3.0 });
        let left = ui.max_rect().left();
        let wide = (ui.available_width() - FACE - FACE_GAP).max(40.0);
        let shown = if line.waiting() { 0.55 } else { 1.0 };
        let mut inner = egui::UiBuilder::new().id_salt(("said", n));
        inner = inner.max_rect(Rect::from_min_size(pos2(left + FACE + FACE_GAP, ui.cursor().top()), vec2(wide, f32::INFINITY))).layout(Layout::top_down(Align::Min));
        let top = ui.cursor().top();
        let block = ui.scope_builder(inner, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if first {
                let name = if line.mine { "You" } else if line.name.is_empty() { "Someone" } else { &line.name };
                let words = Words::new(&ctx, &[(name, FontId::new(12.5, theme::bold()), if line.mine { p.accent } else { p.text })], wide, 1);
                let (at, _) = ui.allocate_exact_size(vec2(wide, words.size().y + 2.0), Sense::hover());
                words.paint(&ctx, ui.painter(), snap(ui, at).min, 1.0);
            }
            if !line.text.is_empty() {
                let size = if emoji::only_a_few(&line.text) { 24.0 } else { 13.0 };
                let words = Words::new(&ctx, &[(&line.text, theme::font(size), p.text)], wide, usize::MAX);
                let (at, resp) = ui.allocate_exact_size(vec2(wide, words.size().y), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &line.text));
                words.paint(&ctx, ui.painter(), snap(ui, at).min, shown);
                crate::entity_menu::context(&resp, |ui| {
                    if ui.button("Copy message").clicked() {
                        did.copy = Some(line.text.clone());
                        ui.close();
                    }
                    if moderates && !line.mine && !line.from.is_empty() {
                        let is = mutes.contains(&line.from);
                        if ui.button(if is { "Unmute in chat" } else { "Mute in chat" }).clicked() {
                            did.mute = Some((line.from.clone(), !is));
                            ui.close();
                        }
                    }
                });
            }
            if let Some(song) = &line.song {
                ui.add_space(4.0);
                if song_chip(ui, song, n) {
                    did.queue = Some(song.clone());
                }
            }
        });
        if first {
            let mark = snap(ui, Rect::from_min_size(pos2(left, top + 1.0), vec2(FACE, FACE)));
            face(ui, mark, if line.mine { me } else { &line.name }, picture(line).as_ref());
            // (No shorter than its picture.)
            let short = FACE + 2.0 - block.response.rect.height();
            if short > 0.0 {
                ui.add_space(short);
            }
        }
        is.insert(key, ui.cursor().top() - from);
    }
    ctx.data_mut(|d| d.insert_temp(kept, is));
    ui.add_space(6.0);
    did
}

fn picture(line: &chat::Line) -> Option<std::sync::Arc<Vec<u8>>> {
    if line.mine { crate::profile::picture() } else { crate::along::face(&line.from) }
}

/// Said in the middle of the view where there is nothing else to show in it.
fn middle(ui: &mut Ui, icon: &str, title: &str, under: &str) {
    let p = pal();
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.36 - 40.0).max(8.0));
        let (at, _) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::hover());
        icon_at(ui, at.center(), icon, 22.0, p.dim.gamma_multiply(0.7));
        ui.add_space(6.0);
        ui.label(RichText::new(title).size(14.0).family(theme::bold()).color(p.text));
        ui.add_space(3.0);
        ui.label(RichText::new(under).size(12.0).color(p.dim));
    });
}

impl App {
    /// The party's chat, open in the panel.
    pub(super) fn open_chat(&mut self) {
        if !self.side_open() {
            self.side_before_party = self.side;
            self.set_side(true);
        }
        (self.side_chat, self.party_settings) = (true, false);
        self.side_visit += 1;
        crate::party_chat::chat().focus = true;
    }

    /// The party's two tabs, its queue and its chat; and at the end of their row, on either,
    /// the host's say over the chat and whether what is said there pops up.
    pub(super) fn party_tabs(&mut self, ui: &mut Ui, party: &crate::along::Party, hosting: bool) {
        let p = pal();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let at = |right: f32| Rect::from_center_size(pos2(right - 13.0, row.center().y), vec2(26.0, 26.0));
        let mut right = row.right();
        let quiet = chat::muted();
        let bell = party::plate(ui, at(right), "chat-mute", if quiet { BELL_OFF } else { BELL }, 13.0, if quiet { p.accent } else { p.dim }, if quiet { UNMUTE } else { MUTE });
        if bell.clicked() {
            chat::set_muted(!quiet);
        }
        right -= 28.0;
        if hosting {
            let shield = party::plate(ui, at(right), "chat-host", SHIELD, 13.0, p.dim, MODERATE);
            if party_shows("chat-menu") {
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&shield));
            }
            // (As wide as the chat, over it from side to side: no ends of its lines beside it.)
            right_popover(&shield).anchor(shield.rect.with_max_x(row.right())).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| host_menu(ui, party, (row.width() - 24.0).max(216.0)));
            right -= 28.0;
        }
        let tabs = row.with_max_x(right - 2.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(tabs).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.set_clip_rect(tabs.expand2(vec2(0.0, 4.0)).intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = 16.0;
            if tab(ui, row, "Queue", !self.side_chat, false) && self.side_chat {
                self.side_chat = false;
                self.side_visit += 1;
            }
            if tab(ui, row, "Chat", self.side_chat, !self.side_chat && unread() > 0) && !self.side_chat {
                self.open_chat();
            }
        });
        ui.add_space(8.0);
    }

    /// The chat: what was said, who is typing, and where one says something.
    pub(super) fn chat_ui(&mut self, ui: &mut Ui, party: &crate::along::Party, hosting: bool) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let rules = chat::rules();
        if rules.off {
            chat::chat().open = true;
            middle(ui, TALK, "Chat is off", if hosting { "You turned it off for everyone in the party." } else { "The host turned it off for this party." });
            if hosting {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if pill(ui, "Turn chat on", true, "Everyone in the party can chat again") {
                        chat::enable(true);
                    }
                });
            }
            return;
        }
        let high = ui.scope_id().with("chat-foot");
        let foot = ctx.data(|d| d.get_temp::<f32>(high)).unwrap_or(66.0);
        let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), (ui.available_height() - foot).max(40.0)));
        let did = ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
            let mut chat = chat::chat();
            chat.open = true;
            let me = std::iter::once(&party.host).chain(&party.members).find(|m| m.id == party.me).map_or("", |m| m.name.as_str());
            let said = chat.rows.iter().any(|r| matches!(r, Row::Line(_)));
            if !said {
                middle(ui, TALK, "Say hi to the party", "Nothing said here is saved: it goes when the party ends.");
                return Did::default();
            }
            let tall = ui.scope_id().with(("chat-tall", self.side_visit));
            let was = ctx.data(|d| d.get_temp::<f32>(tall)).unwrap_or(0.0);
            over_margin(ui, |ui, wide| {
                egui::ScrollArea::vertical().id_salt(("chat", self.side_visit)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                    ui.set_max_width(wide);
                    // (A few lines are at the foot, over where the next is written.)
                    ui.add_space((room.height() - was).max(0.0));
                    let from = ui.cursor().top();
                    let did = rows(ui, &chat, me, hosting, &rules.mutes);
                    let is = ui.cursor().top() - from;
                    if (is - was).abs() > 0.5 {
                        ctx.data_mut(|d| d.insert_temp(tall, is));
                        ctx.request_repaint();
                    }
                    did
                })
            }).inner
        }).inner;
        ui.advance_cursor_after_rect(room);
        let from = ui.cursor().top();
        self.composer(ui, party, now, rules.muted);
        let is = ui.cursor().top() - from;
        if (is - foot).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(high, is));
            ctx.request_repaint();
        }
        if let Some(text) = did.copy {
            ctx.copy_text(text);
        }
        if let Some((id, on)) = did.mute {
            let who = party.members.iter().find(|m| m.id == id).map(|m| m.who.clone()).unwrap_or_default();
            chat::mute(&id, &who, on);
        }
        if let Some(song) = did.queue
            && let (Some(track), Some(player)) = (song.track(), &self.player)
        {
            player.enqueue_all(vec![track]);
            self.toast = Some((std::time::Instant::now(), format!("Added {} to the party's queue", song.title)));
        }
    }

    /// Who is typing, or what went wrong; the song going along; the box to write in.
    fn composer(&mut self, ui: &mut Ui, party: &crate::along::Party, now: f64, muted: bool) {
        let p = pal();
        let ctx = ui.ctx().clone();
        let mut chat = chat::chat();
        ui.spacing_mut().item_spacing.y = 0.0;
        // Its line is there with or without words in it: nothing moves as someone types.
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        let left = chat::MOST - chat.draft.chars().count().min(chat::MOST);
        let count = if left <= 40 { 34.0 } else { 0.0 };
        let words = row.with_max_x(row.right() - count);
        if let Some(why) = chat.notice() {
            text_in(ui, words, why, 11.5, p.accent2);
        } else {
            let who = chat.typing_words();
            if !who.is_empty() {
                let line = Words::new(&ctx, &[(&who, theme::font(11.5), p.dim)], words.width() - 24.0, 1);
                let at = snap(ui, Rect::from_min_size(pos2(words.left(), words.center().y - line.size().y / 2.0), line.size()));
                line.paint(&ctx, ui.painter(), at.min, 1.0);
                // Three dots, one after another (all of them, with motion reduced).
                for i in 0..3 {
                    let lit = if theme::still() { 1.0 } else { 0.35 + 0.65 * (0.5 + 0.5 * ((now * 5.0 - i as f64 * 0.9).sin() as f32)) };
                    ui.painter().circle_filled(pos2(at.right() + 8.0 + 5.0 * i as f32, at.center().y + 2.0), 1.5, p.dim.gamma_multiply(lit));
                }
                if !theme::still() {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        if count > 0.0 {
            ui.painter().text(row.right_center(), Align2::RIGHT_CENTER, left.to_string(), theme::mono(11.0), if left == 0 { p.accent2 } else { p.dim });
        }
        ui.add_space(2.0);
        if muted {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            ui.painter().rect_filled(row, 8.0, p.hover.gamma_multiply(0.6));
            line_in(ui, row.shrink2(vec2(12.0, 0.0)), "The host muted you in this chat", theme::font(12.5), p.dim);
            return;
        }
        let id = ui.scope_id().with("chat-box");
        let focused = ctx.memory(|m| m.has_focus(id));
        let edge = if focused { p.accent } else { p.border };
        let mut send = false;
        Frame::new().fill(p.hover.gamma_multiply(0.7)).stroke(Stroke::new(1.0, edge)).corner_radius(10.0).inner_margin(egui::Margin { left: 4, right: 4, top: 4, bottom: 4 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(song) = chat.attached.clone() {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                icon_at(ui, pos2(row.left() + 13.0, row.center().y), NOTE, 11.0, p.accent);
                let words = if song.artist.is_empty() { song.title } else { format!("{} \u{b7} {}", song.title, song.artist) };
                text_in(ui, Rect::from_min_max(pos2(row.left() + 26.0, row.top()), pos2(row.right() - 26.0, row.bottom())), &words, 12.0, p.text);
                if ctl_at(ui, Rect::from_center_size(pos2(row.right() - 13.0, row.center().y), vec2(20.0, 20.0)), "chat-song-off", "\u{f00d}", 11.0, p.dim, "Leave the song out").clicked() {
                    chat.attached = None;
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // (The buttons keep to the foot of the box as it grows.)
                ui.with_layout(Layout::left_to_right(Align::Max), |ui| {
                    let (at, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    let current = self.player.as_ref().and_then(|p| p.state.locked().current().and_then(Song::of));
                    let (ink, hint) = if current.is_some() { (p.dim, ATTACH) } else { (p.dim.gamma_multiply(0.45), NOTHING_ON) };
                    if party::plate(ui, at, "chat-song", NOTE, 13.0, ink, hint).clicked() && current.is_some() {
                        chat.attached = current;
                    }
                    let before = chat.draft.clone();
                    let wide = ui.available_width() - 32.0;
                    let edit = egui::TextEdit::multiline(&mut chat.draft).id(id).hint_text("Message the party").font(theme::font(13.0)).desired_rows(1).desired_width(wide).char_limit(chat::MOST).return_key(None).frame(Frame::NONE).margin(egui::Margin { left: 4, right: 4, top: 6, bottom: 5 });
                    let field = ui.add(edit);
                    if std::mem::take(&mut chat.focus) {
                        field.request_focus();
                    }
                    if chat.draft != before {
                        chat.wrote(now);
                    }
                    let ready = !chat.draft.trim().is_empty() || chat.attached.is_some();
                    let (at, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    let clicked = party::plate(ui, at, "chat-send", PAPER, 13.0, if ready { p.accent } else { p.dim.gamma_multiply(0.45) }, SEND).clicked();
                    let entered = field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.any());
                    send = clicked || entered;
                    if clicked {
                        field.request_focus();
                    }
                });
            });
        });
        if send && chat.say(now, &party.me, chat::muted()) == Said::Refused {
            ctx.request_repaint();
        }
    }
}

/// The host's say over the chat: who may, all of it gone, and whether there is one.
fn host_menu(ui: &mut Ui, party: &crate::along::Party, wide: f32) {
    let p = pal();
    ui.set_width(wide);
    let rules = chat::rules();
    if !rules.off && !party.members.is_empty() {
        ui.label(RichText::new("Mute in chat").size(12.0).color(p.dim));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("chat-mutes").max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
            for m in &party.members {
                let is = rules.mutes.contains(&m.id);
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let mark = Rect::from_center_size(pos2(row.left() + 11.0, row.center().y), vec2(20.0, 20.0));
                face(ui, mark, &m.name, crate::along::face(&m.id).as_ref());
                text_in(ui, Rect::from_min_max(pos2(mark.right() + 8.0, row.top()), pos2(row.right() - 46.0, row.bottom())), &m.name, 13.0, p.text);
                let mut end = ui.new_child(egui::UiBuilder::new().id_salt(("chat-mute", &m.id)).max_rect(row).layout(Layout::right_to_left(Align::Center)));
                if crate::settings::switch(&mut end, is) {
                    chat::mute(&m.id, &m.who, !is);
                }
            }
        });
        ui.separator();
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Chat for everyone").size(13.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if crate::settings::switch(ui, !rules.off) {
                chat::enable(rules.off);
            }
        });
    });
    if !rules.off && danger_button(ui, "Clear chat for everyone").on_hover_text("Everything said so far goes, for everyone in the party").clicked() {
        chat::clear();
        ui.close();
    }
}

/// Which side of a picture a bubble is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Beside {
    /// On the page, by a picture in the panel: up from it.
    Left,
    Below,
    Above,
}

/// Someone's picture as a bubble is put beside it: one in the player bar (the party's button)
/// is just under the page.
pub(super) fn on_page(anchor: Rect, page: Rect) -> Rect {
    if anchor.center().y < page.bottom() { anchor } else { Rect::from_x_y_ranges(anchor.x_range(), page.bottom()..=page.bottom() + anchor.height()) }
}

/// The side for a bubble `size` big: on the page by someone in the panel, where there is room;
/// else under their picture, or over one with no room under it.
pub(super) fn beside(anchor: Rect, size: egui::Vec2, page: Rect) -> Beside {
    if anchor.center().y >= page.bottom() {
        Beside::Above
    } else if anchor.left() - REACH - size.x >= page.left() {
        Beside::Left
    } else if anchor.bottom() + TAIL + 2.0 + size.y <= page.bottom() {
        Beside::Below
    } else {
        Beside::Above
    }
}

/// Whether there is such a place at all: a size, and every number of it one.
fn real(r: Rect) -> bool {
    r.is_finite() && r.is_positive()
}

/// `at`, or the nearest to it from `from` to `to`; `None` where they are the wrong way round
/// (as a page and a bubble just as large come to be, by a hair) or no numbers.
fn held(at: f32, from: f32, to: f32) -> Option<f32> {
    (at.is_finite() && from <= to).then(|| at.max(from).min(to))
}

/// Where a bubble `size` big goes beside `anchor`, all of it in `page`. `None` with no such
/// place.
pub(super) fn place(anchor: Rect, size: egui::Vec2, side: Beside, page: Rect) -> Option<Rect> {
    if !real(anchor) || !real(page) || !real(Rect::from_min_size(egui::Pos2::ZERO, size)) {
        return None;
    }
    let from = match side {
        Beside::Left => pos2(anchor.left() - REACH - size.x, anchor.top() - UP - size.y),
        Beside::Below => pos2(anchor.center().x - 24.0, anchor.bottom() + TAIL + 2.0),
        Beside::Above => pos2(anchor.center().x - size.x / 2.0, anchor.top() - TAIL - 2.0 - size.y),
    };
    Some(Rect::from_min_size(pos2(held(from.x, page.left(), page.right() - size.x)?, held(from.y, page.top(), page.bottom() - size.y)?), size))
}

/// `place`, for one said in the panel beside the page: all of it within the page's own edges,
/// and never over them. `None` for any other, and where the page has no room for it.
pub(super) fn in_tile(anchor: Rect, size: egui::Vec2, side: Beside, tile: Rect) -> Option<Rect> {
    (side == Beside::Left && anchor.left() >= tile.right()).then(|| place(anchor, size, side, tile.shrink(TILE_EDGE))).flatten()
}

/// Its tail: the two corners it starts from on the bubble's edge, and its tip, at the edge of
/// the very picture `anchor` is. None for a bubble moved too far along to point at it.
pub(super) fn tail(bubble: Rect, anchor: Rect, side: Beside) -> Option<[egui::Pos2; 3]> {
    if !real(bubble) || !real(anchor) {
        return None;
    }
    let (half, to) = (6.0, anchor.center());
    // (Along its edge, clear of its corners: no further from them than `off`.)
    let along = |at: f32, from: f32, until: f32, off: f32| {
        let mid = (from + until) / 2.0;
        held(at, (from + BUBBLE_ROUND + half).min(mid), (until - BUBBLE_ROUND - half).max(mid)).filter(|held| (held - at).abs() <= off)
    };
    match side {
        Beside::Left => {
            let from = pos2(bubble.right(), along(to.y, bubble.top(), bubble.bottom(), 48.0)?);
            let tip = to + (from - to).normalized() * (anchor.width() / 2.0 + 2.0);
            Some([from - vec2(0.0, half), from + vec2(0.0, half), tip])
        }
        Beside::Below => (bubble.top() - anchor.bottom() < 2.0 * TAIL).then(|| along(to.x, bubble.left(), bubble.right(), 14.0)).flatten().map(|x| [pos2(x - half, bubble.top()), pos2(x + half, bubble.top()), pos2(to.x, bubble.top() - TAIL)]),
        Beside::Above => (anchor.top() - bubble.bottom() < 2.0 * TAIL).then(|| along(to.x, bubble.left(), bubble.right(), 14.0)).flatten().map(|x| [pos2(x - half, bubble.bottom()), pos2(x + half, bubble.bottom()), pos2(to.x, bubble.bottom() + TAIL)]),
    }
}

/// What a bubble is filled with, nothing showing through, and the ink of a name on it.
pub(super) fn bubble_look(p: &theme::Palette) -> (Color32, Color32) {
    let ground = theme::over(p.tile, p.bg.to_opaque()).to_opaque();
    (ground, theme::reads_on(p.accent.to_opaque(), ground, theme::TEXT_CONTRAST))
}

/// What a bubble says, whoever says it first.
fn speech(ctx: &egui::Context, b: &chat::Bubble, size: f32, wide: f32, ink: Color32, p: &theme::Palette) -> Words {
    let name = if b.name.is_empty() { "Someone" } else { &b.name };
    let said = match &b.song {
        Some(song) if b.text.is_empty() => format!("  shared {song}"),
        _ => format!("  {}", b.text),
    };
    Words::new(ctx, &[(name, FontId::new(size, theme::bold()), ink), (&said, theme::font(size), p.text)], wide.max(20.0), BUBBLE_ROWS)
}

/// Draws a bubble at `at`: coming, there, or going; its words `shift` from where they'd begin.
fn balloon(ctx: &egui::Context, paint: &egui::Painter, words: &Words, shift: egui::Vec2, at: Rect, points: Option<[egui::Pos2; 3]>, side: Beside, b: &chat::Bubble, now: f64) {
    let p = pal();
    let (ground, _) = bubble_look(&p);
    let shows = b.shows(now);
    let came = if theme::still() { 1.0 } else { ((now - b.born) / 0.16).clamp(0.0, 1.0) as f32 };
    let shows = if theme::still() { shows.ceil() } else { shows * came };
    if came < 1.0 || shows < 1.0 {
        ctx.request_repaint();
    }
    // (Towards its place, and into its edge from just inside it, whose line it opens.)
    let (way, back) = match side {
        Beside::Left => (vec2(1.0, 0.0), vec2(-1.5, 0.0)),
        Beside::Below => (vec2(0.0, -1.0), vec2(0.0, 1.5)),
        Beside::Above => (vec2(0.0, 1.0), vec2(0.0, -1.5)),
    };
    let slid = (1.0 - came) * 6.0 * way;
    let at = at.translate(slid);
    let fill = ground.gamma_multiply(shows);
    let edge = Stroke::new(1.0, theme::over(p.accent.gamma_multiply(0.6), p.bg.to_opaque()).to_opaque().gamma_multiply(shows));
    let shade = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(((if p.light() { 40.0 } else { 100.0 }) * shows) as u8) };
    paint.add(shade.as_shape(at, BUBBLE_ROUND));
    paint.rect(at, BUBBLE_ROUND, fill, edge, egui::StrokeKind::Inside);
    if let Some(points) = points {
        let [a, b, tip] = points.map(|t| t + slid);
        paint.add(egui::Shape::convex_polygon(vec![a + back, b + back, b, tip, a], fill, Stroke::NONE));
        paint.line_segment([a, tip], edge);
        paint.line_segment([b, tip], edge);
    }
    words.paint(ctx, paint, at.min + BUBBLE_PAD + shift, shows);
}

/// Draws what is said while the chat is shut beside whoever says it, one at a time, and a
/// moment of the party's; once the frame's pictures are drawn. `page`: between the top bar and
/// the player bar; `tile`: the page itself, whose edges a bubble from the panel beside it stays
/// clear of. Nothing of it can be clicked, nor is in the way of a click.
pub(super) fn paint(ctx: &egui::Context, page: Rect, tile: Rect) {
    let now = ctx.input(|i| i.time);
    let (said, party) = {
        let mut chat = chat::chat();
        chat.drawn(crate::in_view(ctx));
        if let Some(next) = chat.wakes(now) {
            ctx.request_repaint_after(Duration::from_secs_f64(next));
        }
        (chat.bubble().cloned(), chat.party.clone())
    };
    if !crate::in_view(ctx) || chat::muted() || !chat::on() || !real(page) {
        return;
    }
    let button = || party_anchors::anchor_for(ctx, party_anchors::PILL);
    // (Paper and bubble on one layer, the bubble over it.)
    let over = |parent: egui::LayerId| {
        let layer = egui::LayerId::new(parent.order, egui::Id::unique("party-chat"));
        ctx.set_sublayer(parent, layer);
        ctx.layer_painter(layer).with_clip_rect(page)
    };
    if let Some((from, at)) = &party {
        party_moment(ctx, now - at, page, party_anchors::anchor_for(ctx, from).or_else(button), &over);
    }
    let Some(b) = said else { return };
    let own = party_anchors::anchor_for(ctx, &b.from);
    let Some(from) = own.or_else(button) else { return };
    let (p, inside) = (pal(), page.shrink2(vec2(10.0, 4.0)));
    let anchor = on_page(from.rect, inside);
    let shift = if own.is_some() { 0.0 } else { BUBBLE_FACE + 6.0 };
    let words = speech(ctx, &b, 12.5, BUBBLE_WIDE.min(inside.width()) - 2.0 * BUBBLE_PAD.x - shift, bubble_look(&p).1, &p);
    let size = (words.size() + 2.0 * BUBBLE_PAD + vec2(shift, 0.0)).ceil();
    let side = beside(anchor, size, inside);
    let Some(at) = in_tile(anchor, size, side, tile).or_else(|| place(anchor, size, side, inside)) else { return };
    let paint = over(from.layer);
    balloon(ctx, &paint, &words, vec2(shift, 0.0), at, tail(at, anchor, side), side, &b, now);
    if own.is_none() {
        let mut ui = Ui::new(ctx.clone(), egui::Id::unique("bubble-face"), egui::UiBuilder::new().layer_id(paint.layer_id()).max_rect(at));
        ui.set_clip_rect(page);
        ui.set_opacity(b.shows(now));
        face(&ui, snap(&ui, Rect::from_min_size(at.min + BUBBLE_PAD, vec2(BUBBLE_FACE, BUBBLE_FACE))), &b.name, crate::along::face(&b.from).as_ref());
    }
}

/// How one piece of the party's paper flies: `t` of the way, from nothing to down and gone.
pub(super) fn flies(i: usize, t: f32) -> (egui::Vec2, f32, f32) {
    let of = |n: f32| (i as f32 * n + 0.37).fract();
    let (way, far) = (of(0.618_034) * std::f32::consts::TAU, 90.0 + 170.0 * of(0.754_878));
    let out = 1.0 - (1.0 - t).powi(3);
    let at = vec2(way.cos() * far * out, way.sin() * far * 0.8 * out - 40.0 * out + 190.0 * t * t);
    (at, way + t * (6.0 + 8.0 * of(0.324_718)), ((1.0 - t) / 0.35).clamp(0.0, 1.0))
}

/// Paper and a few emoji from whoever set it off, once. With motion reduced: one, still,
/// that goes again.
fn party_moment(ctx: &egui::Context, since: f64, page: Rect, from: Option<party_anchors::Anchor>, over: &dyn Fn(egui::LayerId) -> egui::Painter) {
    const LONG: f64 = 2.4;
    let t = (since / LONG) as f32;
    if !(0.0..1.0).contains(&t) {
        return;
    }
    ctx.request_repaint();
    let from = from.filter(|a| real(a.rect));
    let paint = over(from.map_or(egui::LayerId::background(), |a| a.layer));
    let room = page.shrink(60.0);
    let c = from.filter(|_| real(room)).map_or(page.center(), |a| a.rect.center().clamp(room.min, room.max));
    if theme::still() {
        let shows = ((1.0 - t) / 0.4).clamp(0.0, 1.0);
        return emoji::paint(ctx, &paint, '\u{1f389}', Rect::from_center_size(c, vec2(44.0, 44.0)), shows);
    }
    let p = pal();
    let light = p.light();
    for i in 0..44 {
        let (by, turned, shows) = flies(i, t);
        let color = crate::hue::turned(p.accent.to_opaque(), i as f32 * 47.0, 1.1, true, light).gamma_multiply(shows);
        let (sin, cos) = turned.sin_cos();
        let (w, h) = (4.5, 2.5 * (0.35 + 0.65 * (turned * 1.7).sin().abs()));
        let corner = |x: f32, y: f32| c + by + vec2(x * w * cos - y * h * sin, x * w * sin + y * h * cos);
        paint.add(egui::Shape::convex_polygon(vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], color, Stroke::NONE));
    }
    for (i, e) in ['\u{1f389}', '\u{1faa9}', '\u{2728}', '\u{1f389}', '\u{1faa9}'].into_iter().enumerate() {
        let (by, _, shows) = flies(44 + i, t);
        emoji::paint(ctx, &paint, e, Rect::from_center_size(c + by * 0.8, vec2(26.0, 26.0)), shows);
    }
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
