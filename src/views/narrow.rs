//! What the bars fold into on a narrow window: the top bar's own sizes, the player
//! bar's ⋯, and the library opened over the page. (Which of their parts go, and in
//! which order, is `fluid`'s.)

use super::*;
use crate::fluid::{SEARCH_SHORT, SEARCH_TIGHT, TOP, search_most};

/// The top bar as settled for its width.
pub(super) struct TopRow {
    row: Row<Top>,
    search: f32,
}

impl std::ops::Deref for TopRow {
    type Target = Row<Top>;
    fn deref(&self) -> &Row<Top> {
        &self.row
    }
}

/// The air either side of the search: less of it once the box is its glass alone.
fn air(row: &Row<Top>) -> f32 {
    if row.shown(Top::Search) == Shown::Menu { 4.0 } else { 12.0 }
}

impl TopRow {
    pub(super) fn air(&self) -> f32 {
        air(&self.row)
    }

    /// How wide the search box is at most, its margins included: all there is while it
    /// is open over the places beside it (`open`).
    pub(super) fn search(&self, open: bool) -> f32 {
        if open { f32::INFINITY } else { self.search }
    }
}

/// The search box at its least, for how it is shown.
fn search_least(row: &Row<Top>, most: f32) -> f32 {
    match row.shown(Top::Search) {
        Shown::Full => most,
        Shown::Tight => SEARCH_TIGHT.min(most),
        Shown::Short => SEARCH_SHORT,
        Shown::Menu => 34.0,
    }
}

/// How wide the search box is on a bar `w` wide that has settled on `row`, where
/// everything else takes `rest`: while the step that shrinks it is the last, what is
/// left; after that its least, or it would grow back by what the next step frees.
fn search_w(row: &Row<Top>, w: f32, rest: f32, most: f32) -> f32 {
    let least = search_least(row, most);
    if !row.giving(Top::Search) || row.shown(Top::Search) == Shown::Menu {
        return least;
    }
    let top = if row.shown(Top::Search) == Shown::Tight { most } else { SEARCH_TIGHT.min(most) };
    (w - rest).clamp(least, top.max(least))
}

fn search_open_id() -> egui::Id {
    egui::Id::unique("top-search-open")
}

/// The search box is open over a narrow bar's places.
pub(super) fn search_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(bool, bool)>(search_open_id())).is_some_and(|(open, _)| open)
}

pub(super) fn open_search(ctx: &egui::Context) {
    // (Open, and not given the keys yet.)
    ctx.data_mut(|d| d.insert_temp(search_open_id(), (true, true)));
    ctx.request_repaint();
}

/// The open box as drawn: given the keys once, and shut when it loses them.
pub(super) fn search_shown(ctx: &egui::Context, search: &egui::Response) {
    let (open, fresh) = ctx.data(|d| d.get_temp::<(bool, bool)>(search_open_id())).unwrap_or_default();
    if fresh {
        search.request_focus();
        ctx.data_mut(|d| d.insert_temp(search_open_id(), (open, false)));
    } else if !search.has_focus() {
        ctx.data_mut(|d| d.insert_temp(search_open_id(), (false, false)));
    }
}

/// A line of the bar's ⋯.
fn line(ui: &mut Ui, icon: &str, words: &str, on: bool, enabled: bool) -> egui::Response {
    let p = pal();
    let ink = if on { p.accent } else { p.text };
    let button = egui::Button::new(RichText::new(format!("{icon}{}{words}", theme::gap())).color(ink)).min_size(vec2(ui.available_width(), 28.0));
    ui.add_enabled(enabled, button)
}

impl App {
    /// The top bar's parts as they fit a bar `w` wide.
    pub(super) fn top_row(&self, ui: &Ui, w: f32, name: &str) -> TopRow {
        let gap = ui.spacing().item_spacing.x;
        let p = pal();
        let wide = |words: &str, size: f32| ui.painter().layout_no_wrap(words.to_owned(), FontId::new(size, theme::bold()), p.text).size().x;
        let wordmark = ui.painter().layout_job(wordmark(18.0)).size().x;
        let places = [wide("Home", 13.5) + wide(crate::dig::PLACE, 13.5) + 100.0 + 6.0, 2.0 * PLACE_TIGHT + 6.0, 2.0 * PLACE_SHORT + 6.0];
        let accounts = [true, false].map(|named| profile_chip_w(ui, name, named));
        let notices = [Shown::Full, Shown::Tight, Shown::Short].map(|s| update_notice_w(ui, s));
        let locked = crate::pin::locked();
        let rest = |row: &Row<Top>| {
            let has = |what: Top, w: f32| if row.has(what) { w } else { 0.0 };
            let notice = notices[(row.shown(Top::Notice) as usize).min(2)];
            // The left: the logo and its name, the library, the arrows, the places.
            2.0 + has(Top::Logo, 30.0 + gap)
                + has(Top::Name, 3.0 + wordmark + gap + 18.0 + 8.0)
                + 30.0 + gap
                + if row.full(Top::Arrows) { 60.0 } else { 30.0 } + gap
                + match row.shown(Top::Places) { Shown::Full => 6.0 + places[0], Shown::Tight => places[1], _ => places[2] } + gap
                // Air either side of the search.
                + 2.0 * air(row)
                // The right: the window's buttons (2 apart, as they set it), the theme,
                // the account, the wheel, an update.
                + 2.0 * 34.0 + if locked { 0.0 } else { has(Top::Maximize, 34.0) } + has(Top::Pin, 32.0) + 4.0
                + has(Top::Theme, 28.0 + gap + 4.0)
                + accounts[usize::from(!row.full(Top::Account))] + gap
                + has(Top::Busy, 18.0 + gap + 4.0)
                + if notice > 0.0 { notice + gap } else { 0.0 }
        };
        let most = search_most(w);
        let row = Row::settle(TOP, w, |row| rest(row) + search_least(row, most));
        let search = search_w(&row, w, rest(&row), most);
        TopRow { row, search }
    }

    /// The Queue button: the queue shown, or put away.
    pub(super) fn toggle_queue(&mut self) {
        let shown = self.queue_shown();
        self.set_side(!shown);
        self.side_party = false;
        if !shown {
            (self.side_chat, self.party_settings) = (false, false);
        }
        self.side_visit += 1;
    }

    /// The party button: its view shown, or put away.
    pub(super) fn toggle_party(&mut self) {
        if super::party::on() {
            // (One panel in a party: open on whatever it was on last, or put away.)
            if self.side_open() {
                self.leave_party_panel();
            } else {
                self.side_before_party = self.side;
                self.set_side(true);
            }
        } else if self.side_open() && self.side_party {
            self.close_party_view();
        } else {
            // Opened over the queue, it goes back to it when closed.
            // (On a narrow window the panel can be kept open and yet not be shown: what
            // was on screen counts, or closing the party left the queue's drawer open.)
            use crate::fluid::Side;
            self.side_before_party = match self.side {
                _ if self.side_open() => Side::Expanded,
                Side::Minimized => Side::Minimized,
                Side::Expanded | Side::Hidden => Side::Hidden,
            };
            self.set_side(true);
            self.side_party = true;
        }
        self.side_visit += 1;
    }

    /// The volume slider, `w` wide: dragged, clicked, or turned with the wheel.
    pub(super) fn volume_slider(&mut self, ui: &mut Ui, player: &crate::player::PlayerHandle, w: f32) -> Rect {
        let (rect, vol) = ui.allocate_exact_size(vec2(w, 16.0), Sense::click_and_drag());
        // (As easy to hit as a button: the line is thin, its reach is not.)
        let vol = hover(vol, "Volume\t↑↓ or scroll");
        if let Some(v) = paint_bar(ui, rect, &vol, self.volume, pal().accent2, &[]) {
            self.volume = v;
            self.muted = None;
            player.set_volume(v);
        }
        // The wheel over the bar: 5% a notch, up for louder.
        let wheel = if vol.hovered() { ui.input(crate::views::notches) } else { 0.0 };
        if wheel != 0.0 {
            let v = (self.volume + wheel * 0.05).clamp(0.0, 1.0);
            self.volume = v;
            self.muted = None;
            player.set_volume(v);
            config::update(|c| c.volume = v);
        }
        if vol.drag_stopped() || vol.clicked() {
            let v = self.volume;
            config::update(|c| c.volume = v);
        }
        rect
    }

    /// The player bar's ⋯: whatever `row` has no room for, in the bar's own order.
    pub(super) fn bar_menu(&mut self, ui: &mut Ui, row: &Row<Bar>, player: &crate::player::PlayerHandle) {
        let ctx = ui.ctx().clone();
        // The sound, in the menu's own place (a menu beside it has no room here).
        let sound = egui::Id::unique("bar-menu-sound");
        if ctx.data(|d| d.get_temp(sound)).unwrap_or(false) && !row.has(Bar::Audio) {
            if line(ui, "\u{f104}", "Back", false, true).clicked() {
                ctx.data_mut(|d| d.insert_temp(sound, false));
            }
            return self.audio_popover(ui);
        }
        ui.set_width(212.0);
        let (cur, shuffle, smart, repeat) = {
            let s = player.state.locked();
            (s.current().cloned(), s.shuffle(), s.smart(), s.repeat)
        };
        if !row.has(Bar::Volume) {
            ui.horizontal(|ui| {
                let icon = if self.volume <= 0.001 { icons().volume_off } else if self.volume < 0.5 { icons().volume_low } else { icons().volume };
                if ctl(ui, icon, 16.0, pal().dim, &keys::hint("Mute", Hot::Mute)).clicked() {
                    self.toggle_mute(player);
                }
                let w = ui.available_width() - 6.0;
                self.volume_slider(ui, player, w);
            });
            ui.separator();
        }
        let party = crate::along::capability();
        if !row.has(Bar::Modes) {
            let said = match (shuffle, smart) {
                (false, _) => "Shuffle: off",
                (true, false) => "Shuffle: on",
                (true, true) => "Smart shuffle: on",
            };
            if line(ui, icons().shuffle, said, shuffle, party.can(crate::along::Action::Shuffle)).clicked() {
                player.cycle_shuffle();
            }
            let said = match repeat {
                Repeat::Off => "Repeat: off",
                Repeat::All => "Repeat: all",
                Repeat::Track => "Repeat: this song only",
            };
            let then = repeat_after(repeat, !party.can(crate::along::Action::Repeat));
            if line(ui, icons().repeat, said, repeat != Repeat::Off, then.is_some()).clicked()
                && let Some(then) = then
            {
                player.set_repeat(then);
            }
            ui.separator();
        }
        if let Some(t) = cur {
            if !row.has(Bar::Heart) {
                let liked = self.is_liked(&t.uri);
                if line(ui, if liked { crate::songs::HEART } else { crate::songs::HEART_OUTLINE }, if liked { "Liked" } else { "Like this song" }, liked, true).clicked() {
                    self.like(t.clone(), !liked);
                }
            }
            if !row.has(Bar::Download) && exports_as_file(&t.uri) {
                let kind = ui.menu_button(format!("\u{f019}{}Download as a file", theme::gap()), export_choices).inner.flatten();
                if let Some(kind) = kind {
                    self.export(&ctx, t, kind);
                    ui.close();
                }
            }
        }
        if !row.has(Bar::Lyrics) && line(ui, "\u{f001}", "Lyrics and visualizer", matches!(self.nav, Some(Nav::NowPlaying)), true).clicked() {
            if matches!(self.nav, Some(Nav::NowPlaying)) { self.go_back(&ctx) } else { self.open(&ctx, Nav::NowPlaying) }
            ui.close();
        }
        if !row.has(Bar::Queue) && line(ui, icons().queue, "Queue", self.queue_shown(), true).clicked() {
            self.toggle_queue();
            ui.close();
        }
        let in_party = crate::along::following().is_some() || crate::along::started();
        if !row.has(Bar::Party) {
            let asking = crate::along::requests().len();
            let words = match (in_party, asking) {
                (_, n) if n > 0 => format!("Listening party ({n} asking)"),
                (true, _) => format!("Listening party ({})", crate::along::party_size().min(10)),
                _ => "Listening party".to_owned(),
            };
            if line(ui, "\u{f0c0}", &words, in_party, true).clicked() {
                self.toggle_party();
                ui.close();
            }
        }
        if in_party && !row.has(Bar::React) {
            crate::reactions::choices(ui);
        }
        if !row.has(Bar::Audio) && line(ui, "\u{f1de}", "Equalizer and output", self.eq_on || crate::companion_audio::link().target() == OutputTarget::CompanionOnly, true).clicked() {
            ctx.data_mut(|d| d.insert_temp(sound, true));
        }
        if !row.has(Bar::Mini) && line(ui, "\u{f066}", "Overlay", crate::overlay::shown(), true).clicked() {
            crate::overlay::show(!crate::overlay::shown());
            ui.close();
        }
    }

    /// The library over the page, from the left, on a window too narrow for even its
    /// covers beside it: opened by its button at the top left, and shut by it, by a
    /// click beside it, by Escape or by opening something from it.
    pub(super) fn library_drawer_ui(&mut self, ctx: &egui::Context, band: Rect) {
        let open = self.lib_over && self.lib_drawer;
        let shown = ctx.animate_bool_with_time(egui::Id::unique("library-drawer-ease"), open, theme::secs(0.18));
        if shown <= 0.0 || !self.lib_over {
            return;
        }
        let p = pal();
        let was = self.visit;
        let scrim = egui::Area::new(egui::Id::unique("library-drawer-scrim")).order(egui::Order::Middle).fixed_pos(band.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(band.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha((110.0 * shown) as u8));
            resp
        });
        let w = (band.width() - 48.0).min(320.0);
        egui::Area::new(egui::Id::unique("library-drawer")).order(egui::Order::Foreground).constrain(false).fixed_pos(pos2(band.left() - w * (1.0 - shown), band.top())).show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(p.bg.to_opaque())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(egui::CornerRadius { nw: 0, sw: 0, ne: 12, se: 12 })
                .shadow(egui::Shadow { offset: [6, 0], blur: 24, spread: 0, color: Color32::from_black_alpha(if p.light() { 45 } else { 110 }) })
                .inner_margin(egui::Margin::same(12));
            frame.show(ui, |ui| {
                let inner = vec2(w - 26.0, (band.height() - 26.0).max(0.0));
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                let room = ui.available_rect_before_wrap();
                let mut body = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
                body.set_clip_rect(room.expand(2.0).intersect(ui.clip_rect()));
                self.sidebar(&mut body, false);
                ui.allocate_rect(room, Sense::hover());
            });
        });
        let escape = open && drawer_takes_escape(open, self.overlay_flags(), ctx) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if escape || (open && scrim.inner.clicked()) || self.visit != was {
            self.lib_drawer = false;
        }
        if shown < 1.0 {
            ctx.request_repaint();
        }
    }
}
