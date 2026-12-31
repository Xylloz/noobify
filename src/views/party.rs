//! The panel on the right while in a listening party: one shell, whatever is in it. Its
//! heading with the menu, the fold and the close button, and under it who is here, never
//! change place as the queue and the chat (`chat`) take turns below them. Out of a party
//! the panel is the queue's own (`queue_ui`), or how to start one (`party_ui`).

use super::*;
use crate::along::{Member, Party};
use crate::party_anchors::{self, Place};
use crate::party_chat;

/// The people over the panel: how high their row is, each one's picture, from one to the
/// next (a little under it), and how many of them there are before the rest are counted.
const STRIP: f32 = 34.0;
const FACE: f32 = 28.0;
const STEP: f32 = 22.0;
const SHOWN: usize = 4;
/// Someone asking to join; and how many of those are in sight at once.
const KNOCK: f32 = 40.0;
const KNOCKS: f32 = 2.5;
/// What the party's queue shows: the songs to come, songs like them, and those played.
const LISTS: [&str; 3] = ["Up next", "For You", "Recent"];

/// Whether this noobify is in a listening party, its own or a friend's.
pub(crate) fn on() -> bool {
    crate::along::following().is_some() || crate::along::started()
}

/// Everyone as they are along the row: the host first, or whoever is saying something, whose
/// words are then beside their own picture and over nobody else's.
fn along_the_row<'a>(party: &'a Party, speaker: Option<&str>) -> Vec<&'a Member> {
    let mut all: Vec<&Member> = std::iter::once(&party.host).chain(&party.members).collect();
    if let Some(n) = speaker.and_then(|id| all.iter().position(|m| m.id == id)) {
        all[..=n].rotate_right(1);
    }
    all
}

/// The list of everyone, open under their row: the last frame it was drawn in.
fn people_id() -> egui::Id {
    egui::Id::unique("party-people")
}

/// Whether that list is open. (Gone with the panel it is over.)
pub(super) fn people_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(people_id())).is_some_and(|at| ctx.cumulative_frame_nr() <= at + 1)
}

fn show_people(ctx: &egui::Context, open: bool) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        if open {
            d.insert_temp(people_id(), frame);
        } else {
            d.remove::<u64>(people_id());
        }
    });
}

/// A small button that is its icon alone, on a plate while it is pointed at.
pub(crate) fn plate(ui: &Ui, rect: Rect, id: &str, icon: &str, size: f32, color: Color32, hint: &str) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || resp.has_focus() || popup_open_for(&resp), theme::secs(0.12));
    let down = pressed(ui, &resp);
    let p = pal();
    let shown = snap(ui, rect);
    ui.painter().rect_filled(shown, 8.0, faint(0.12 * lit + 0.06 * down));
    if resp.has_focus() {
        ring_for_keys(ui, shown, 8.0, false);
    }
    let color = if color == p.accent { color } else { color.lerp_to_gamma(p.text, lit) };
    icon_at(ui, rect.center(), icon, size * (1.0 - 0.1 * down), color);
    hover(resp, hint)
}

/// Over the songs to come in a party. (The list chosen over them says "Up next" already.)
pub(super) fn queued(n: usize) -> String {
    format!("{n} song{} queued", if n == 1 { "" } else { "s" })
}

/// A few choices in one small row, quieter than the tabs over them. The one clicked, if
/// it is another.
fn lists(ui: &mut Ui, now: usize) -> Option<usize> {
    let p = pal();
    let font = theme::font(12.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let words = LISTS.map(|name| ui.painter().layout_no_wrap(name.to_owned(), font.clone(), if LISTS[now] == name { p.text } else { p.dim }));
    let pad = ((row.width() - words.iter().map(|w| w.size().x).sum::<f32>()) / 6.0).clamp(4.0, 11.0);
    let track = snap(ui, row.with_max_x(row.left() + words.iter().map(|w| w.size().x + 2.0 * pad).sum::<f32>()));
    ui.painter().rect_filled(track, 12.0, faint(0.05));
    let (mut x, mut picked) = (track.left(), None);
    for (i, galley) in words.into_iter().enumerate() {
        let cell = Rect::from_min_size(pos2(x, track.top()), vec2(galley.size().x + 2.0 * pad, track.height()));
        x = cell.right();
        let resp = ui.interact(cell, ui.scope_id().with(("party-list", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == now, LISTS[i]));
        let lit = if i == now { 0.12 } else if resp.hovered() { 0.05 } else { 0.0 };
        ui.painter().rect_filled(cell, 12.0, faint(lit));
        if resp.has_focus() {
            ring_for_keys(ui, cell, 12.0, false);
        }
        let at = snap(ui, Rect::from_center_size(cell.center(), galley.size()));
        ui.painter().galley(at.min, galley, p.text);
        if resp.clicked() && i != now {
            picked = Some(i);
        }
    }
    picked
}

/// Those asking to join, each with a yes and a no.
fn knocks(ui: &mut Ui, asks: &[crate::along::Request]) {
    let p = pal();
    egui::ScrollArea::vertical().id_salt("party-knocks").max_height(KNOCK * KNOCKS).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for r in asks {
            let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), KNOCK - 4.0), Sense::hover());
            // (A knock's name is only what their noobify says: said so on hover.)
            row.on_hover_text(r.who());
            // A new one glows a moment, as its card over the player bar does.
            ui.painter().rect_filled(snap(ui, rect), 8.0, p.accent.gamma_multiply(0.12 + 0.16 * ask_lit(ui.ctx(), r.seq)));
            let mark = Rect::from_center_size(pos2(rect.left() + 19.0, rect.center().y), vec2(24.0, 24.0));
            avatar(ui, mark, &r.name);
            let button = |right: f32| Rect::from_center_size(pos2(rect.right() - right, rect.center().y), vec2(28.0, 28.0));
            if plate(ui, button(18.0), &format!("knock-no-{}", r.seq), "\u{f00d}", 13.0, p.dim, "Decline: they aren't told why").clicked() {
                crate::along::answer(r, false);
            }
            if plate(ui, button(48.0), &format!("knock-yes-{}", r.seq), "\u{f00c}", 13.0, p.accent, "Accept: they hear what you play, and can add songs to the queue").clicked() {
                crate::along::answer(r, true);
            }
            let text = Rect::from_min_max(pos2(mark.right() + 8.0, rect.top()), pos2(button(48.0).left() - 4.0, rect.bottom()));
            let mid = rect.center().y;
            font_in(ui, Rect::from_min_max(pos2(text.left(), mid - 16.0), pos2(text.right(), mid)), &r.name, FontId::new(13.0, theme::bold()), p.text);
            text_in(ui, Rect::from_min_max(pos2(text.left(), mid), pos2(text.right(), mid + 15.0)), if r.by_discord() { "Asking on Discord" } else { "Asking to join" }, 11.5, p.dim);
        }
    });
}

impl App {
    /// The panel is open on the party's queue, or outside one on the queue.
    pub(crate) fn queue_shown(&self) -> bool {
        self.side_open() && if on() { !self.party_settings && !self.chat_shown() } else { !self.side_party }
    }

    /// The panel is open on the party.
    pub(super) fn party_shown(&self) -> bool {
        self.side_open() && (self.side_party || on())
    }

    fn chat_shown(&self) -> bool {
        self.side_chat && party_chat::on()
    }

    /// How a party is started is all there is in the panel.
    pub(super) fn starts_party(&self) -> bool {
        self.side_party && !on()
    }

    /// The party's panel put away by its button: to the rail it was opened from, or shut.
    pub(super) fn leave_party_panel(&mut self) {
        match std::mem::replace(&mut self.side_before_party, fluid::Side::Hidden) {
            fluid::Side::Minimized if !self.queue_narrow => self.put_side(fluid::Side::Minimized),
            _ => self.set_side(false),
        }
    }

    pub(super) fn party_shell(&mut self, ui: &mut Ui) {
        let hosting = crate::along::following().is_none();
        // (An older host doesn't say who is in its party: only how many.)
        let named = crate::along::party();
        let known = named.is_some();
        let party = named.unwrap_or_else(|| Party { host: Member { id: crate::along::HOST.into(), name: "Your friend".into(), ..Default::default() }, unnamed: crate::along::party_size().saturating_sub(1), ..Default::default() });
        // The settings are the host's.
        self.party_settings = hosting && (self.party_settings || party_shows("settings"));
        self.party_head(ui, &party, hosting);
        if self.party_settings {
            ui.add_space(8.0);
            if let Some(text) = party_settings_ui(ui) {
                self.toast = Some((std::time::Instant::now(), text));
            }
            return;
        }
        ui.add_space(4.0);
        let strip = self.party_strip(ui, &party, hosting);
        let mut said = self.party_people(ui, strip, &party, known, hosting);
        let asks = if hosting { crate::along::requests() } else { Vec::new() };
        if !asks.is_empty() {
            ui.add_space(4.0);
            knocks(ui, &asks);
        }
        ui.add_space(6.0);
        if party_chat::on() {
            self.party_tabs(ui, &party, hosting);
        }
        if self.chat_shown() {
            self.chat_ui(ui, &party, hosting);
        } else {
            if let Some(list) = lists(ui, self.queue_tab.min(LISTS.len() - 1)) {
                self.queue_tab = list;
                self.side_visit += 1;
            }
            ui.add_space(10.0);
            self.queue_lists(ui);
        }
        said = self.party_card(ui.ctx(), &party).or(said);
        if let Some(text) = said {
            self.toast = Some((std::time::Instant::now(), text));
        }
    }

    /// The party's name and how many are in it, its menu, and the panel's fold and close.
    fn party_head(&mut self, ui: &mut Ui, party: &Party, hosting: bool) {
        let p = pal();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let button = |n: f32| Rect::from_center_size(pos2(row.right() - 11.0 - 24.0 * n, row.center().y), vec2(22.0, 22.0));
        let close = button(0.0);
        // (Folded where there is room for its rail: over a narrow page there is none.)
        let fold = (!self.queue_narrow).then(|| button(1.0));
        let more = button(if fold.is_some() { 2.0 } else { 1.0 });
        if ctl_at(ui, close, "side-close", "\u{f00d}", 13.0, p.dim, "Hide this panel. The party button in the player bar brings it back.").clicked() {
            self.set_side(false);
        }
        if fold.is_some_and(|fold| ctl_at(ui, fold, "side-fold", "\u{f105}", 15.0, p.dim, "Fold to a strip of covers").clicked()) {
            self.put_side(fluid::Side::Minimized);
        }
        if self.party_settings {
            let back = Rect::from_center_size(pos2(row.left() + 11.0, row.center().y), vec2(22.0, 22.0));
            if ctl_at(ui, back, "party-back", theme::icons().back, 13.0, p.dim, "Back to the party").clicked() {
                self.party_settings = false;
            }
            line_in(ui, Rect::from_min_max(pos2(back.right() + 6.0, row.top()), pos2(fold.unwrap_or(close).left() - 6.0, row.bottom())), "Party settings", FontId::new(15.0, theme::bold()), p.text);
            return;
        }
        // Headed by the party's own name, when it has one (see `along::room_name`).
        let all = crate::along::party_size().min(10);
        party_heading(ui, row, party.title.as_deref().unwrap_or("Listening party"), all, more.left());
        let items = party_menu(hosting, crate::along::heir().map(|h| h.name).as_deref(), crate::hue::party(), all);
        let menu = ctl_at(ui, more, "party-menu", crate::songs::MORE, 14.0, p.dim, "Party menu");
        if party_shows("menu") {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&menu));
        }
        let mut picked = None;
        egui::Popup::menu(&menu).align(egui::RectAlign::BOTTOM_END).show(|ui| {
            ui.set_width(180.0);
            for item in &items {
                if matches!(item.does, PartyDoes::End | PartyDoes::Leave) {
                    ui.separator();
                }
                if party_menu_item(ui, item) {
                    picked = Some(item.does);
                    ui.close();
                }
            }
        });
        match picked {
            Some(PartyDoes::People) => show_people(ui.ctx(), true),
            Some(does) => self.party_does(does),
            None => {}
        }
    }

    /// Who is here, as their pictures, and the way to ask one more. A click on one opens
    /// their card; on the count of the rest, the list of everyone. Where it is.
    pub(super) fn party_strip(&mut self, ui: &mut Ui, party: &Party, hosting: bool) -> Rect {
        let (ctx, p) = (ui.ctx().clone(), pal());
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), STRIP), Sense::hover());
        let speaker = chat::speaking();
        let all = along_the_row(party, speaker.as_deref());
        let rest = all.len().saturating_sub(SHOWN) + party.unnamed;
        // (Clear of the edge by as much as the ring round one reaches.)
        let mark = |n: usize| snap(ui, Rect::from_center_size(pos2(row.left() + 2.0 + FACE / 2.0 + STEP * n as f32, row.center().y), vec2(FACE, FACE)));
        let shown = all.len().min(SHOWN);
        // (The last first: each is over the one after it, and takes the clicks there.)
        for (n, m) in all.iter().enumerate().take(shown).rev() {
            let (at, host, you) = (mark(n), m.id == party.host.id, m.id == party.me);
            let resp = ui.interact(at, ui.scope_id().with(("party-face", &m.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let name = if you { "You" } else { &m.name };
            let says = match (host, crate::along::status_short(&m.status)) {
                (true, _) => format!("{name} (Host)"),
                (false, "") => name.to_owned(),
                (false, how) => format!("{name} \u{b7} {how}"),
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &says));
            let lit = ctx.animate_bool_with_time(resp.id.with("lit"), resp.hovered() || resp.has_focus(), theme::secs(0.12));
            ui.painter().circle_filled(at.center(), FACE / 2.0 + 2.0, theme::viz_ground(0.0, true).to_opaque().lerp_to_gamma(p.accent, lit));
            face(ui, at, &m.name, crate::along::face(&m.id).as_ref());
            if host {
                let badge = at.right_top() + vec2(-3.0, 4.0);
                ui.painter().circle_filled(badge, 8.0, theme::viz_ground(0.0, true).to_opaque());
                icon_at(ui, badge, CROWN, 11.0, p.accent2);
            }
            party_anchors::record(ui, &m.id, Place::Panel, at);
            // (Their card is beside the panel, not over the others' pictures.)
            crate::member_stats::row_drawn(&ctx, &m.id, row);
            crate::entity_menu::context(&resp, |ui| member_menu(ui, m, you, hosting && !you));
            if resp.clicked() {
                crate::member_stats::open(&ctx, m);
            }
            resp.on_hover_text(theme::drawable(&ctx, &says, &theme::font(13.0)).into_owned());
        }
        if rest > 0 {
            let words = ui.painter().layout_no_wrap(format!("+{rest}"), FontId::new(11.5, theme::bold()), p.text);
            let at = snap(ui, Rect::from_min_size(pos2(mark(shown - 1).right() + 5.0, row.center().y - 12.0), vec2((words.size().x + 14.0).max(28.0), 24.0)));
            let resp = ui.interact(at, ui.scope_id().with("party-rest"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{rest} more in the party")));
            ui.painter().rect_filled(at, 12.0, faint(if resp.hovered() { 0.18 } else { 0.10 }));
            if resp.has_focus() {
                ring_for_keys(ui, at, 12.0, false);
            }
            ui.painter().galley(snap(ui, Rect::from_center_size(at.center(), words.size())).min, words, p.text);
            // (What any of those it counts sends sets off from it.)
            for m in &all[shown..] {
                party_anchors::record(ui, &m.id, Place::Panel, at);
                crate::member_stats::row_drawn(&ctx, &m.id, row);
            }
            if resp.clicked() {
                show_people(&ctx, !people_open(&ctx));
            }
            hover(resp, "Everyone in the party");
        }
        if crate::along::party_size() < 10 {
            let words = ui.painter().layout_no_wrap("Invite".to_owned(), theme::font(12.5), p.text);
            let at = snap(ui, Rect::from_min_max(pos2(row.right() - words.size().x - 36.0, row.center().y - 13.0), pos2(row.right(), row.center().y + 13.0)));
            let resp = ui.interact(at, ui.scope_id().with("party-invite"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Invite"));
            ui.painter().rect(at, 13.0, faint(if resp.hovered() { 0.14 } else { 0.07 }), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            if resp.has_focus() {
                ring_for_keys(ui, at, 13.0, false);
            }
            icon_at(ui, pos2(at.left() + 15.0, at.center().y), "+", 12.0, p.text);
            ui.painter().galley(snap(ui, Rect::from_min_size(pos2(at.left() + 25.0, at.center().y - words.size().y / 2.0), words.size())).min, words, p.text);
            if resp.clicked() {
                self.toast = Some((std::time::Instant::now(), invite(&ctx, hosting)));
            }
            hover(resp, "Copy a link to send a friend");
        }
        row
    }

    /// Everyone in the party by name, with how the song plays for each and what the host may
    /// do about them: over what is under the `strip`, until a click elsewhere or Escape.
    fn party_people(&mut self, ui: &Ui, strip: Rect, party: &Party, known: bool, hosting: bool) -> Option<String> {
        let ctx = ui.ctx();
        if party_shows("people") {
            show_people(ctx, true);
        }
        if !people_open(ctx) {
            return None;
        }
        // (A menu or a card opened from it goes first.)
        let over = self.popup_was_open || egui::Popup::is_any_open(ctx) || crate::member_stats::is_open(ctx);
        let mut said = None;
        let most = (ui.max_rect().bottom() - strip.bottom() - 40.0).max(88.0);
        let area = egui::Area::new(people_id().with("list")).order(egui::Order::Foreground).constrain(true).fixed_pos(pos2(strip.left(), strip.bottom() + 6.0)).show(ctx, |ui| {
            popover_frame().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(strip.width() - 18.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                egui::ScrollArea::vertical().id_salt("party-people").max_height(most).auto_shrink([false, true]).show(ui, |ui| {
                    member_row(ui, &party.host, true, party.me == party.host.id, false);
                    for m in &party.members {
                        member_row(ui, m, false, party.me == m.id, hosting);
                    }
                    // Older noobifys in the party, which don't say who they are.
                    if party.unnamed > 0 {
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                        let n = party.unnamed;
                        let words = if known { format!("+{n} on an older noobify") } else { format!("{n} listening along, you among them") };
                        text_in(ui, rect.with_min_x(rect.left() + 47.0), &words, 12.5, pal().dim);
                    }
                    if crate::along::party_size() < 10 && invite_row(ui, "Invite someone") {
                        said = Some(invite(ui.ctx(), hosting));
                    }
                    // Who steers it, for those it isn't theirs to change (its host has it in
                    // the party's settings).
                    if !hosting && !party.open {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Everyone can add songs; the host skips, pauses and changes the order.").size(12.0).color(pal().dim));
                    }
                });
            });
        });
        let elsewhere = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !area.response.rect.contains(at) && !strip.contains(at)));
        let gone = !over && (elsewhere || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)));
        show_people(ctx, !gone);
        said
    }

    /// The card of whoever was clicked, beside the panel; what is to be said of what was done there.
    fn party_card(&mut self, ctx: &egui::Context, party: &Party) -> Option<String> {
        use crate::stats_card::Did;
        match crate::member_stats::show(ctx, party)? {
            Did::Go(nav) => {
                self.open(ctx, nav);
            }
            // A song of theirs played, their album opened: as on the Stats page.
            Did::Play(song) => self.play_named(ctx, song),
            Did::Album(artist, album) => self.open_album_named(ctx, artist, album),
            // Their songs and this listener's, blended, at the end of the queue.
            // (What goes, and what is said of it: see `member_stats::blend_to_queue`.)
            Did::Blend(songs) => {
                let player = self.player.as_ref()?;
                let mut last = crate::member_stats::LAST_BLEND.lock().unwrap();
                let (go, words) = crate::member_stats::blend_to_queue(songs, crate::along::host_takes_songs(), &mut last, std::time::Instant::now(), crate::along::can_ask);
                drop(last);
                if !go.is_empty() {
                    player.enqueue_all(go);
                }
                return Some(words);
            }
            // (The rest is the card's own, done there: see `member_stats::show`.)
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The host is first, whoever speaks before them, the others as they came.
    #[test]
    fn whoever_speaks_is_first_along_the_row() {
        let one = |id: &str| Member { id: id.into(), ..Default::default() };
        let party = Party { host: one("host"), members: ["a", "b", "c", "d", "e"].map(one).into(), ..Default::default() };
        let row = |who: Option<&str>| along_the_row(&party, who).iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(row(None), "host a b c d e");
        assert_eq!(row(Some("host")), "host a b c d e");
        assert_eq!(row(Some("b")), "b host a c d e");
        assert_eq!(row(Some("e")), "e host a b c d", "one the row only counts is on it while they speak");
        assert_eq!(row(Some("gone")), "host a b c d e");
    }
}
