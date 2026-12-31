//! The panels at the window's two sides, the library and the queue (or the party): each
//! open, folded to a rail of its covers, or put away. How wide they are and how their edges
//! are dragged is `split`'s, the same for both; here is how that is drawn, and the queue's
//! rail. What is in them open is `sidebar`'s, `queue_ui`'s, `party_ui`'s and `party_shell`'s.

use super::*;
use crate::fluid::{SIDE_LEAST, Side};
use crate::mask::{self, Fade};
use crate::party_anchors::{self, Place};
use crate::split::{Ask, Drawn, GIVEN, SETTLE, SplitPaneController};

/// From one cover's row on a rail to the next.
const COVER_GAP: f32 = 2.0;
/// How strongly a song to come shows on the rail until it is pointed at.
const RESTING: f32 = 0.78;
/// From the song playing to those to come, where its progress is; and how that is drawn
/// while the song is paused.
const GUTTER: f32 = 20.0;
const HAIR: egui::Vec2 = vec2(28.0, 2.0);
const PAUSED: f32 = 0.45;
/// The party on the queue's rail: one alone; and up to four of them, two by two, each with
/// their whole picture showing.
const LONE_FACE: f32 = 28.0;
const FACE: f32 = 19.0;
const FACE_STEP: f32 = 21.0;
const SHOWN: usize = 4;
const PEOPLE: &str = "\u{f0c0}";
/// How deep a rail's covers fade out at its head and its foot, and how far they are
/// scrolled before they do at the head.
const HEAD_FADE: f32 = 16.0;
const FOOT_FADE: f32 = 28.0;
const AT_REST: f32 = 2.0;
/// How deep a panel's contents fade towards its edge as that moves over them.
const EDGE_FADE: f32 = 24.0;
/// How far the edge moves over them until they are gone altogether: before it is through
/// what is read.
const COVERED: f32 = 48.0;
/// How much softer it is when the edge has given all it does.
const SOFTER: f32 = 0.16;
/// The light on an edge pointed at, in a hand, and about to fold: how strong, and how wide
/// (wider than a lit tile's own, to show on it).
const EDGE_NEAR: f32 = 0.45;
const EDGE_HELD: f32 = 0.7;
const EDGE_WIDE: f32 = 2.5;
/// How long a cover is pointed at before it says what it is; and how long after one has,
/// the next says so at once (seconds).
const TIP_AFTER: f64 = 0.12;
const TIP_WARM: f64 = 0.35;

/// What a side panel is asked for this frame, `open` wide where nobody drags it.
pub(super) fn ask(ui: &Ui, pane: Pane, open: f32, most: f32) -> Ask {
    Ask { pane, open, least: SIDE_LEAST.min(most), most, window: ui.ctx().content_rect().width(), now: ui.input(|i| i.time), secs: theme::secs(SETTLE) }
}

pub(super) fn pane_of(shown: QueueAs) -> Pane {
    match shown {
        QueueAs::Side => Pane::Open,
        QueueAs::Rail => Pane::Rail,
        QueueAs::Hidden | QueueAs::Drawer => Pane::Away,
    }
}

/// A side panel's edge this frame, before the panel is drawn.
enum Hand {
    None,
    /// In a hand, which has it so; and let go of so, open this wide from now on (or as wide
    /// as it was).
    Has(Pane),
    LetGo(Pane, Option<f32>),
}

/// Follows a hand that has the panel's edge, in the frame it moves. `outer`: the window's
/// side the panel is at. It is let go of where the panel is `away`.
fn pane_dragged(ui: &Ui, ctl: &mut SplitPaneController, left: bool, outer: f32, pane: Pane, may: bool, most: f32) -> Hand {
    if !ctl.held() {
        return Hand::None;
    }
    // (Let go of over another window, the button's coming up is never told: that this one is
    // no longer in front is. One that never was, clicked and not yet told so, is dragged.)
    let (down, focused, at) = ui.input(|i| (i.pointer.primary_down(), i.focused, i.pointer.latest_pos()));
    if ctl.went_behind(focused) || !down || !may {
        return Hand::LetGo(pane, ctl.release(pane, SIDE_LEAST.min(most), most));
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    Hand::Has(at.map_or(pane, |at| ctl.drag(pane, if left { at.x - outer } else { outer - at.x })))
}

/// How much of what is in an open panel shows with its edge `over` it so far: a little less
/// while that only gives, then none before it is through what is read.
fn uncovered(over: f32) -> f32 {
    let giving = 1.0 - SOFTER * (over / GIVEN).clamp(0.0, 1.0);
    giving * (1.0 - (over - GIVEN) / (COVERED - GIVEN)).clamp(0.0, 1.0)
}

/// Over the whole window while an edge is in a hand: nothing the pointer passes on the way
/// lights up, shows its buttons or says what it is.
pub(super) fn hands_full(ctx: &egui::Context, held: bool) {
    if held {
        let window = ctx.content_rect();
        egui::Area::new(egui::Id::unique("edge-held")).order(egui::Order::Foreground).constrain(false).fixed_pos(window.min).show(ctx, |ui| ui.allocate_rect(window, Sense::hover()));
    }
}

/// A side panel as `d` has it: its tile, and in it what `add` draws, told whether that is
/// its rail. Gives the tile's place; none while the panel is away.
pub(super) fn pane_ui(ui: &mut Ui, left: bool, d: &Drawn, add: impl FnOnce(&mut Ui, bool)) -> Option<Rect> {
    if d.moving {
        ui.ctx().request_repaint();
    }
    if d.width < 1.0 {
        return None;
    }
    let gap = feel::gap() / 2.0;
    let panel = if left { egui::Panel::left("library") } else { egui::Panel::right("queue") };
    let width = (d.width * ui.pixels_per_point()).round() / ui.pixels_per_point();
    let shown = panel.exact_size(width).resizable(false).show_separator_line(false).frame(Frame::NONE).show(ui, |ui| {
        let place = ui.max_rect();
        ui.allocate_rect(place, Sense::hover());
        let whole = place.shrink(gap);
        if whole.width() < 2.0 {
            return;
        }
        let part = if left { Part::Left } else { Part::Right };
        let _here = feel::drawing(part);
        let look = tile(part);
        ui.painter().rect(whole, look.corner_radius, look.fill, look.stroke, egui::StrokeKind::Inside);
        // (Under what is in it: the rail's covers stand nearer its edge than its light reaches.)
        bevel(ui, place);
        // Laid out from where its lines begin, so an edge over it never cuts into the first
        // letters: what there is no room for is the ends of them. (A rail's covers stay
        // against the window's side, where they are once it is all the way folded.)
        let laid = if d.moving || !d.rail && d.laid > width + 0.5 { d.laid } else { width };
        let from_left = left || !d.rail;
        let laid = if from_left { place.with_max_x(place.left() + laid) } else { place.with_min_x(place.right() - laid) };
        // (A rail's covers are as wide whatever the gap round it.)
        let pad = if d.rail { egui::Margin { left: rail_pad(gap), right: rail_pad(gap), ..RAIL_PAD } } else { egui::Margin::same(12) };
        let room = laid.shrink(gap + 1.0) - pad;
        // Drawn in a space of the panel's own size: a line wider than the panel is cut off
        // or wraps, and never widens it.
        let mut inside = ui.new_child(egui::UiBuilder::new().id_salt(if d.rail { "folded" } else { "open" }).max_rect(room).layout(Layout::top_down(Align::Min)));
        inside.set_clip_rect(whole.shrink(1.0).intersect(ui.clip_rect()));
        let over = laid.width() - width;
        let shows = d.shows * uncovered(over);
        inside.multiply_opacity(shows);
        let painted = mask::from(ui);
        if shows > 0.0 {
            add(&mut inside, d.rail);
        }
        if over > 0.5 {
            // There is no room for some of it: that fades out before the panel ends, not cut
            // through (deeper as it goes, so nothing dims all at once).
            let deep = EDGE_FADE.min(over * 1.5);
            let (gone, on) = if from_left { (whole.right() - 1.0, -deep) } else { (whole.left() + 1.0, deep) };
            mask::fade(ui, painted, Fade { across: true, gone, whole: gone + on, least: 0.0 });
        }
        if !left {
            fluid::note(ui, if d.rail { "side-rail" } else { "side-open" }, Shown::Full, place);
        }
    });
    Some(shown.response.rect.shrink(gap))
}

/// The room at either side of a rail's covers with `gap` outside its tile.
fn rail_pad(gap: f32) -> i8 {
    (f32::from(RAIL_PAD.left) + f32::from(theme::GAP) / 2.0 - gap).max(0.0) as i8
}

/// Where a side panel's edge is taken hold of, over the gap beside the page (after the page,
/// so it is on top of it), and the line that says so. `ys`: how high the panels are.
pub(super) fn pane_edge(ui: &Ui, ctl: &mut SplitPaneController, left: bool, outer: f32, pane: Pane, most: f32, ys: egui::Rangef) {
    let width = ctl.width();
    if width < 1.0 || pane == Pane::Away {
        return;
    }
    let way = if left { 1.0 } else { -1.0 };
    let x = outer + way * width;
    let edge = Rect::from_two_pos(pos2(x - way * 3.0, ys.min), pos2(x + way * 4.0, ys.max));
    let grab = ui.interact(edge, ui.scope_id().with(if left { "library-edge" } else { "side-edge" }), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if grab.drag_started() && let Some(at) = grab.interact_pointer_pos() {
        ctl.grab((at.x - outer) * way, SIDE_LEAST.min(most), most);
        ctl.went_behind(ui.input(|i| i.focused));
    }
    // In the accent, on the tile's own border and just inside it, as every tile's edge is lit,
    // round its two corners there and out along its head and foot. It comes and goes softly, and is
    // strongest where the panel is about to fold.
    let ease = |what: &str, on: bool| ui.ctx().animate_bool_with_time(grab.id.with(what), on && pane == Pane::Open, theme::secs(0.14));
    let (near, held) = (ease("near", grab.hovered() || ctl.held()), ease("held", ctl.held()));
    let gap = feel::gap() / 2.0;
    let tile = Rect::from_x_y_ranges(egui::Rangef::new(outer.min(x), outer.max(x)), ys).shrink(gap);
    // (A window too low for a tile has no edge to light.)
    let round = f32::from(feel::radius());
    let straight = egui::Rangef::new(tile.top() + round, tile.bottom() - round);
    if near > 0.0 && straight.min < straight.max && tile.width() > 2.0 * round {
        let strong = near * egui::lerp(EDGE_NEAR..=EDGE_HELD, held) + (1.0 - EDGE_HELD) * ctl.giving();
        let color = pal().accent.gamma_multiply(strong.min(1.0));
        let painted = mask::from(ui);
        ui.painter().rect_stroke(tile, feel::radius(), Stroke::new(EDGE_WIDE, color), egui::StrokeKind::Inside);
        let edge = if left { tile.right() } else { tile.left() };
        mask::fade(ui, painted, Fade { across: true, gone: edge - way * 3.0 * round, whole: edge - way * round, least: 0.0 });
    }
}

/// Fades a list, painted since `from`, where there is more of it past the end of its place:
/// at its foot, and at its head only once it is scrolled, so the first row is whole at rest.
/// (Its scrollbar, beside it, stays whole.)
pub(crate) fn list_fades<T>(ui: &Ui, from: egui::layers::ShapeIdx, area: &egui::scroll_area::ScrollAreaOutput<T>) {
    let [head, foot] = fades(area.inner_rect, area.state.clamped_offset().y, area.content_size.y);
    let right = area.inner_rect.right() - 0.5;
    mask::fade_before(ui, from, right, head);
    mask::fade_before(ui, from, right, foot);
}

/// As `list_fades`, at the foot alone: a page's head is under nothing it goes on behind.
pub(super) fn foot_fade<T>(ui: &Ui, from: egui::layers::ShapeIdx, area: &egui::scroll_area::ScrollAreaOutput<T>) {
    let [_, foot] = fades(area.inner_rect, area.state.clamped_offset().y, area.content_size.y);
    mask::fade_before(ui, from, area.inner_rect.right() - 0.5, foot);
}

fn fades(view: Rect, scrolled: f32, all: f32) -> [Fade; 2] {
    // (Coming in over the first few points, not all at once.)
    let least = |past: f32| 1.0 - ((past - AT_REST) / 12.0).clamp(0.0, 1.0);
    let after = all - view.height() - scrolled;
    [
        Fade { across: false, gone: view.top(), whole: view.top() + HEAD_FADE, least: least(scrolled) },
        Fade { across: false, gone: view.bottom(), whole: view.bottom() - FOOT_FADE, least: least(after) },
    ]
}

/// What a rail's cover says it is, beside it: the rails are at the window's edges, with room
/// for it on one side alone. The first after a moment, then each as it is pointed at.
pub(super) fn rail_tip(resp: &egui::Response, align: egui::RectAlign, title: &str, under: &str) {
    rail_says(resp, align, |ui| {
        ui.set_max_width(260.0);
        ui.label(RichText::new(theme::drawable(ui.ctx(), title, &FontId::new(13.0, theme::bold()))).strong().family(theme::bold()));
        if !under.is_empty() {
            ui.label(RichText::new(under).size(12.0).color(pal().dim));
        }
    });
}

fn rail_says(resp: &egui::Response, align: egui::RectAlign, what: impl FnOnce(&mut Ui)) {
    // (Nor after a click there, until the pointer moves: what was clicked is known.)
    let clicked = resp.ctx.input(|i| i.pointer.time_since_last_click() <= i.pointer.time_since_last_movement());
    if clicked || popup_open_for(resp) || !resp.hovered() || !tip_due(&resp.ctx, resp.id) {
        return;
    }
    let mut tip = egui::Tooltip::for_widget(resp).gap(10.0);
    tip.popup = tip.popup.align(align);
    tip.show(what);
}

/// As `rail_tip`, for a rail's buttons: what it opens and the keys that do too (none: ""), in
/// one line.
pub(super) fn rail_key_tip(resp: &egui::Response, align: egui::RectAlign, what: &str, keys: &str) {
    rail_says(resp, align, |ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        let what = theme::drawable(ui.ctx(), what, &FontId::new(13.0, theme::bold())).into_owned();
        ui.horizontal(|ui| key_line(ui, RichText::new(what).size(13.0).strong().family(theme::bold()), keys));
    });
}

/// Whether `id`, pointed at now, says what it is yet.
fn tip_due(ctx: &egui::Context, id: egui::Id) -> bool {
    #[derive(Clone, Copy)]
    struct Pointed {
        id: egui::Id,
        since: f64,
        frame: u64,
        /// When one of them last said so.
        said: f64,
    }
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let wait = ctx.data_mut(|d| {
        let at = d.get_temp_mut_or_insert_with(egui::Id::unique("rail-tip"), || Pointed { id, since: now, frame, said: f64::MIN });
        if at.id != id || at.frame + 1 < frame {
            (at.id, at.since) = (id, now);
        }
        at.frame = frame;
        let wait = TIP_AFTER - (now - at.since);
        if wait > 0.0 && now - at.said > TIP_WARM {
            return Some(wait);
        }
        at.said = now;
        None
    });
    if let Some(wait) = wait {
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
    }
    wait.is_none()
}

/// The way to the queue: lines one under the other, a small triangle at the head of the
/// first. (The library's has its bullets.)
fn queue_glyph(ui: &Ui, at: egui::Pos2, ink: Color32) {
    let line = |from: f32, to: f32, y: f32| {
        ui.painter().rect_filled(snap(ui, Rect::from_min_max(at + vec2(from, y - 1.0), at + vec2(to, y + 1.0))), 1.0, ink);
    };
    line(-1.0, 9.0, -6.0);
    line(-9.0, 9.0, 0.0);
    line(-9.0, 4.0, 6.0);
    ui.painter().add(egui::Shape::convex_polygon(vec![at + vec2(-9.0, -9.5), at + vec2(-3.5, -6.0), at + vec2(-9.0, -2.5)], ink, Stroke::NONE));
}

impl App {
    /// The panel as it is now on, kept for the next start.
    pub(crate) fn put_side(&mut self, side: Side) {
        self.side = side;
        self.side_waits = false;
        config::update(|c| c.side = Some(side));
    }

    /// The panel is open: beside the page or, on a window too narrow for that, as the
    /// drawer asked for there.
    pub(crate) fn side_open(&self) -> bool {
        side_open(self.side, self.queue_drawer, self.queue_narrow)
    }

    /// Opens or puts away the panel, as asked by the user. On a window too narrow for it
    /// beside the page it is the drawer that is opened and shut: what the panel is on a wider
    /// one stays, or is again, what it was.
    pub(super) fn set_side(&mut self, open: bool) {
        let shown = std::mem::replace(&mut self.queue_drawer, open && self.queue_narrow);
        if self.queue_drawer && !shown {
            self.drawer_from = self.side;
        }
        let stays = self.queue_narrow && (self.side == Side::Minimized || !open && shown && self.drawer_from != Side::Hidden);
        if !stays {
            self.put_side(if open { Side::Expanded } else { Side::Hidden });
        }
    }

    /// The panel has a place beside the page, on a window with the room: it is not put away,
    /// nor only over the page for now.
    pub(super) fn side_beside(&self) -> bool {
        self.side != Side::Hidden && !(self.queue_narrow && self.queue_drawer && self.drawer_from == Side::Hidden)
    }

    /// What closing the party's view opened from the rail goes back to: that rail, whether it
    /// is one by choice or for want of room.
    fn rail_before(&self) -> Side {
        if self.side == Side::Minimized { Side::Minimized } else { Side::Hidden }
    }

    /// What the panel is once the party's view is closed. (Opened over the page where the open
    /// panel had no room, on a window that has it now: open, as it was chosen, on its queue.)
    pub(super) fn party_goes_back(&self) -> Side {
        if !self.queue_narrow && self.queue_drawer && self.drawer_from == Side::Expanded { Side::Expanded } else { self.side_before_party }
    }

    /// Closes the party's view: the panel goes back to what it was before (the queue,
    /// the rail, or nothing).
    pub(super) fn close_party_view(&mut self) {
        self.side_party = false;
        match self.party_goes_back() {
            Side::Expanded => self.queue_drawer &= self.queue_narrow,
            Side::Minimized => {
                self.queue_drawer = false;
                self.put_side(Side::Minimized);
            }
            Side::Hidden => self.set_side(false),
        }
        self.side_before_party = Side::Hidden;
    }

    /// Never opened, folded or put away by hand, the panel stays out of the way while
    /// there is nothing in it, and opens with the first song.
    pub(super) fn side_wakes(&mut self) {
        if self.side_waits && self.side == Side::Hidden && self.player.as_ref().is_some_and(|p| p.state.locked().current().is_some()) {
            self.side = Side::Expanded;
        }
    }

    /// The panel beside the page. `most`: the widest it may be open.
    pub(super) fn side_panel(&mut self, ui: &mut Ui, shown_as: QueueAs, most: f32) -> Option<Rect> {
        let drawn = self.side_pane.step(ask(ui, pane_of(shown_as), self.side_w, most));
        pane_ui(ui, false, &drawn, |ui, rail| match rail {
            true => self.side_rail(ui),
            false => self.side_ui(ui),
        })
    }

    /// What is in the panel open.
    pub(super) fn side_ui(&mut self, ui: &mut Ui) {
        if party::on() {
            self.party_shell(ui);
        } else if self.side_party {
            self.party_ui(ui);
        } else {
            self.queue_ui(ui);
        }
    }

    /// The panel's edge as it is dragged: it folds to its rail and opens, until the button is
    /// let go. `right`: where the panels end; `opens`: there is room for it open.
    pub(super) fn side_dragged(&mut self, ui: &Ui, right: f32, opens: bool, most: f32) {
        let side_of = |pane: Pane| if pane == Pane::Open { Side::Expanded } else { Side::Minimized };
        let pane = if self.side == Side::Expanded { Pane::Open } else { Pane::Rail };
        match pane_dragged(ui, &mut self.side_pane, false, right, pane, opens && self.side != Side::Hidden, most) {
            Hand::None => {}
            Hand::Has(now) => self.side = side_of(now),
            Hand::LetGo(_, wide) => {
                // (Left at the widest there is for starting a party, the queue keeps what it had.)
                let kept = self.side_w;
                self.side_w = wide.map_or(kept, |w| if self.starts_party() && w >= most { w.max(kept) } else { w });
                let w = self.side_w;
                config::update(|c| c.side_w = w);
                self.put_side(self.side);
            }
        }
    }

    /// The library's edge as it is dragged, as the side panel's is; what the library is then.
    /// (On Now Playing (`focus`), where it shows folded, opening or folding it holds for that
    /// page alone.)
    pub(super) fn library_dragged(&mut self, ui: &Ui, left: f32, pane: Pane, focus: bool, most: f32) -> Pane {
        match pane_dragged(ui, &mut self.lib_pane, true, left, pane, pane != Pane::Away && !self.lib_narrow, most) {
            Hand::None => pane,
            Hand::Has(now) => {
                if now != pane {
                    match now {
                        Pane::Open => {
                            self.lib_rail = false;
                            self.lib_open_playing |= focus;
                        }
                        _ if focus => self.lib_open_playing = false,
                        _ => self.lib_rail = true,
                    }
                }
                now
            }
            Hand::LetGo(now, wide) => {
                self.lib_w = wide.unwrap_or(self.lib_w);
                let (rail, w) = (self.lib_rail, self.lib_w);
                config::update(|c| (c.lib_rail, c.lib_w) = (rail, w));
                now
            }
        }
    }

    /// The panel folded, as the library is on the other side: the way to open it, the party,
    /// a short rule, then the song playing, how far it is, and those to come as their covers,
    /// each saying what it is beside it.
    fn side_rail(&mut self, ui: &mut Ui) {
        let Some(player) = self.player.clone() else { return };
        let p = pal();
        let ctx = ui.ctx().clone();
        let party = crate::along::party();
        let open = rail_button(ui, "side-open", queue_glyph);
        // (In a party the panel opens on whichever of its tabs it was left on.)
        let (what, key) = if party::on() { ("Open the party", String::new()) } else { ("Queue", keys::keys(Hot::Queue).to_owned()) };
        rail_key_tip(&open, egui::RectAlign::LEFT, what, &key);
        if open.clicked() {
            self.side_party = false;
            self.side_before_party = self.rail_before();
            self.set_side(true);
            self.side_visit += 1;
        }
        self.rail_party(ui, party.as_ref());
        rail_rule(ui);
        // (The library's rail has the gap of its row of tabs here, folded to nothing.)
        ui.add_space(ui.spacing().item_spacing.y);

        let (now, upcoming, playing, done) = {
            let s = player.state.locked();
            (s.current().cloned(), s.upcoming().len(), s.playing, s.position_ms() as f32 / s.length_ms().max(1) as f32)
        };
        ui.spacing_mut().item_spacing.y = COVER_GAP;
        let Some(now) = now else {
            let (spot, resp) = ui.allocate_exact_size(vec2(ui.available_width(), RAIL_ROW), Sense::hover());
            icon_at(ui, spot.center(), "\u{f001}", 15.0, p.dim.gamma_multiply(0.6));
            return rail_key_tip(&resp, egui::RectAlign::LEFT, "Nothing queued", "");
        };
        let mut pick = None;
        let awake = ctx.animate_bool_with_time(ui.scope_id().with("rail-awake"), playing, theme::secs(0.18));
        let (art, hero) = self.rail_cover(ui, &now, "rail-now", Err(awake), &mut pick);
        if hero.clicked() && !matches!(self.nav, Some(Nav::NowPlaying)) {
            self.open(&ctx, Nav::NowPlaying);
        }
        let track = snap(ui, Rect::from_center_size(pos2(art.center().x, art.bottom() + GUTTER / 2.0), HAIR));
        let strong = egui::lerp(PAUSED..=1.0, awake);
        ui.painter().rect_filled(track, 1.0, faint(0.10 * strong));
        ui.painter().rect_filled(track.with_max_x(track.left() + track.width() * done.clamp(0.0, 1.0)), 1.0, p.accent.gamma_multiply(strong));
        // (From one cover's foot to the next one's head it is the gutter, whatever is in a row.)
        ui.add_space(GUTTER - (RAIL_ROW - RAIL_COVER) - COVER_GAP);

        // Listening along, what comes next is the party's queue.
        let party = crate::along::room_queue();
        let n = party.as_ref().map_or(upcoming, Vec::len);
        let mut play = None;
        let painted = mask::from(ui);
        let area = egui::ScrollArea::vertical().id_salt("side-rail").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show_rows(ui, RAIL_ROW, n, |ui, rows| {
            let first = rows.start;
            let songs: Vec<(usize, Track)> = match &party {
                Some(party) => rows.filter_map(|i| party.get(i).map(|(t, _)| (i, t.clone()))).collect(),
                None => player.state.locked().rows(rows).into_iter().map(|(_, i, t, _)| (i, t)).collect(),
            };
            for (at, (i, t)) in songs.into_iter().enumerate() {
                if self.rail_cover(ui, &t, ("rail", i), Ok(first + at + 1), &mut pick).1.clicked() {
                    play = Some((i, t));
                }
            }
        });
        list_fades(ui, painted, &area);
        if let Some(act) = pick {
            self.song_act(&ctx, act);
        }
        match play {
            Some((i, t)) if party.is_some() => play_from_party(&player, i, t),
            Some((i, t)) => player.jump(i, &t.uri),
            None => {}
        }
    }

    /// One song on the rail: its cover, its name beside it while pointed at, and the menu
    /// every song has. `at`: which of those to come it is (from 1), quiet until it is pointed
    /// at and then saying that a click plays it; or the one playing, ringed, and how far from
    /// paused it is.
    fn rail_cover(&self, ui: &mut Ui, t: &Track, id: impl std::hash::Hash + Copy + std::fmt::Debug, at: Result<usize, f32>, pick: &mut Option<Act>) -> (Rect, egui::Response) {
        let (art, resp) = rail_plate(ui, ui.scope_id().with(id), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} by {}", t.name, t.artists)));
        let lit = match at {
            Ok(_) => ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered() || resp.has_focus(), theme::secs(0.12)),
            Err(_) => 1.0,
        };
        let mut quiet = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(art));
        quiet.multiply_opacity(egui::lerp(RESTING..=1.0, lit));
        cover(&quiet, art, t.art.as_deref().or(t.art_big.as_deref()), RAIL_ROUND, &t.album, Kind::Album);
        rail_hair(&quiet, art, RAIL_ROUND);
        match at {
            Ok(_) => play_over(ui, art, RAIL_ROUND, lit),
            Err(awake) => rail_ring(ui, art, RAIL_ROUND, egui::lerp(0.65..=1.0, awake)),
        }
        if let Some(a) = chrome(ui, &Site::on(Surface::Queue), t, self.is_liked(&t.uri), &self.playlists, id, Chrome { on: Some(&resp), ..Default::default() }) {
            *pick = Some(a);
        }
        let what = at.map_or("Now playing".to_owned(), |n| format!("#{n}"));
        let under = if t.artists.is_empty() { what } else { format!("{what} \u{b7} {}", t.artists) };
        rail_tip(&resp, egui::RectAlign::LEFT, &t.name, &under);
        (art, resp)
    }

    /// The party's place on the rail: its host with those who came first (and a count of the
    /// rest, where there are more) and the way to invite one more, or the way to start one.
    /// Whoever says something is at their head meanwhile.
    fn rail_party(&mut self, ui: &mut Ui, party: Option<&crate::along::Party>) {
        let p = pal();
        let Some(party) = party else {
            let (well, resp) = rail_well(ui, "side-party");
            if resp.has_focus() {
                ui.painter().circle_stroke(well.center(), 19.0, Stroke::new(2.0, p.accent));
            }
            icon_at(ui, well.center(), PEOPLE, 14.0, if resp.hovered() { p.text } else { p.dim });
            rail_key_tip(&resp, egui::RectAlign::LEFT, "Party", "");
            if resp.clicked() {
                self.toggle_party();
            }
            return;
        };
        let all = 1 + party.members.len() + party.unnamed;
        ui.add_space(2.0);
        let resp = rail_button(ui, "side-party", |ui, at, _| {
            let mut order: Vec<&crate::along::Member> = std::iter::once(&party.host).chain(&party.members).collect();
            if let Some(n) = chat::speaking().and_then(|id| order.iter().position(|m| m.id == id)) {
                order[..=n].rotate_right(1);
            }
            let shown = all.min(SHOWN);
            let place = |n: usize| {
                if shown == 1 {
                    return Rect::from_center_size(at, vec2(LONE_FACE, LONE_FACE));
                }
                let (row, rows) = (n / 2, shown.div_ceil(2));
                let across = if n + 1 == shown && n % 2 == 0 { 0.0 } else { (n % 2) as f32 - 0.5 };
                Rect::from_center_size(at + vec2(across, row as f32 - (rows - 1) as f32 / 2.0) * FACE_STEP, vec2(FACE, FACE))
            };
            for n in 0..shown {
                let mark = snap(ui, place(n));
                if let Some(who) = order.get(n).filter(|_| all <= SHOWN || n + 1 < shown) {
                    face(ui, mark, &who.name, crate::along::face(&who.id).as_ref());
                    party_anchors::record(ui, &who.id, Place::Panel, mark);
                } else {
                    ui.painter().text(mark.center(), Align2::CENTER_CENTER, format!("+{}", all - n), FontId::new(11.5, theme::bold()), p.text);
                    // (What any of those it counts sends sets off from it.)
                    for m in order.iter().skip(n) {
                        party_anchors::record(ui, &m.id, Place::Panel, mark);
                    }
                }
            }
        });
        let unread = chat::unread();
        if unread > 0 {
            chat::pip(ui, resp.rect.right_top() + vec2(1.0, -1.0));
        }
        let says = if unread > 0 { format!("Party \u{b7} {unread} new message{}", if unread == 1 { "" } else { "s" }) } else { format!("Party \u{b7} {all} listening") };
        rail_key_tip(&resp, egui::RectAlign::LEFT, &says, "");
        if resp.clicked() && unread > 0 {
            self.open_chat();
        } else if resp.clicked() {
            self.toggle_party();
        }
        if crate::along::party_size() < 10 {
            let (well, hit) = rail_well(ui, "rail-invite");
            icon_at(ui, well.center(), "+", 17.0, if hit.hovered() { p.text } else { p.dim });
            rail_key_tip(&hit, egui::RectAlign::LEFT, "Invite someone", "");
            if hit.clicked() {
                self.toast = Some((std::time::Instant::now(), invite(ui.ctx(), crate::along::following().is_none())));
            }
        }
    }
}

/// A small cover pointed at, `lit` so far (0 to 1), that a click plays: darkened, with a
/// bare white triangle over it. (No button's disc: on a cover this small one hides it.)
fn play_over(ui: &Ui, art: Rect, round: f32, lit: f32) {
    if lit <= 0.0 {
        return;
    }
    let paint = ui.painter().with_clip_rect(art.intersect(ui.clip_rect()));
    paint.rect_filled(art, round, Color32::from_black_alpha((145.0 * lit) as u8));
    // (A triangle's middle is left of its box's: a point right, it looks centred.)
    let c = art.center() + vec2(1.0, 0.0);
    let at = |by: egui::Vec2| vec![c + by + vec2(-6.0, -7.0), c + by + vec2(6.0, 0.0), c + by + vec2(-6.0, 7.0)];
    for (wide, dark) in [(3.0, 40.0), (1.5, 70.0)] {
        let dark = Color32::from_black_alpha((dark * lit) as u8);
        paint.add(egui::Shape::convex_polygon(at(vec2(0.0, 1.5)), dark, Stroke::new(wide, dark)));
    }
    paint.add(egui::Shape::convex_polygon(at(egui::Vec2::ZERO), Color32::WHITE.gamma_multiply(lit), Stroke::NONE));
}

/// A song of the party's queue played by a listener: skipped to, when they steer the
/// party (moved up to next, then on to it, both asked of the host); when only its host
/// does, picked as any song is, and they're asked about leaving to play it.
pub(super) fn play_from_party(player: &crate::player::PlayerHandle, i: usize, t: Track) {
    if crate::along::capability().outcome(crate::along::Action::QueueClick) != crate::along::Outcome::Party {
        player.play_tracks(vec![t], 0);
    } else if i == 0 || crate::along::ask(crate::along::Ask::Move(t.uri.clone(), i, 0)) {
        player.next();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fluid::SIDE_RAIL;

    /// An edge in the hand lights its tile's border, and in a place too low for a tile
    /// nothing, rather than a line inside out.
    #[test]
    fn an_edge_too_low_for_its_corners_has_no_light() {
        let lit = |left: bool, high: f32| {
            let mut c = SplitPaneController::default();
            c.step(crate::split::Ask { pane: Pane::Open, open: 252.0, least: SIDE_LEAST, most: 360.0, window: 1280.0, now: 1.0, secs: 0.0 });
            c.grab(252.0, SIDE_LEAST, 360.0);
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))), ..Default::default() };
            let mut out = egui::Context::default().run_ui(raw, |ui| pane_edge(ui, &mut c, left, if left { 0.0 } else { 1280.0 }, Pane::Open, 360.0, egui::Rangef::new(66.0, 66.0 + high)));
            out.textures_delta.clear();
            out.shapes.into_iter().map(|s| s.shape).filter(|s| !matches!(s, egui::Shape::Noop)).collect::<Vec<_>>()
        };
        let corners = 2.0 * (theme::GAP as f32 / 2.0 + f32::from(theme::RADIUS));
        for left in [true, false] {
            for high in [corners + 1.0, 300.0] {
                assert!(!lit(left, high).is_empty(), "{high} high");
            }
            for high in [0.0, 8.0, corners - 10.0, corners - 1.0] {
                let shapes = lit(left, high);
                assert!(shapes.is_empty(), "{high} high: {shapes:?}");
            }
        }
    }

    /// At rest the first cover is whole; scrolled, it fades at the head too; at the end,
    /// nothing fades at the foot. One rail as the other.
    #[test]
    fn a_rail_s_covers_fade_only_where_there_are_more_of_them() {
        let view = Rect::from_min_size(pos2(0.0, 200.0), vec2(54.0, 400.0));
        let on = |scrolled: f32, all: f32| fades(view, scrolled, all).map(|f| f.least < 1.0);
        assert_eq!(on(0.0, 1000.0), [false, true]);
        assert_eq!(on(AT_REST, 1000.0), [false, true]);
        assert_eq!(on(2.5, 1000.0), [true, true]);
        assert_eq!(on(300.0, 1000.0), [true, true]);
        assert_eq!(on(600.0, 1000.0), [true, false]);
        assert_eq!(on(0.0, 390.0), [false, false]);
        let [head, foot] = fades(view, 300.0, 1000.0);
        assert_eq!((head.gone, head.whole, head.least), (200.0, 216.0, 0.0));
        assert_eq!((foot.gone, foot.whole, foot.least), (600.0, 572.0, 0.0));
    }

    /// Pointed at for 120 ms a cover says what it is; the next one at once; and after a
    /// while away, the wait again.
    #[test]
    fn a_rail_s_tip_waits_once_then_goes_along() {
        let ctx = egui::Context::default();
        let at = |now: f64, id: Option<&str>| {
            let mut due = false;
            let raw = egui::RawInput { time: Some(now), ..Default::default() };
            ctx.run_ui(raw, |ui| due = id.is_some_and(|id| tip_due(ui.ctx(), egui::Id::unique(id)))).textures_delta.clear();
            due
        };
        assert_eq!([1.0, 1.05, 1.11, 1.13, 1.2].map(|t| at(t, Some("a"))), [false, false, false, true, true]);
        assert!(at(1.22, Some("b")), "along the covers it waits no more");
        assert!(!at(1.3, None));
        assert!(at(1.4, Some("c")), "nor over the gap between two");
        assert!(!at(3.0, None));
        assert_eq!([3.1, 3.2, 3.23].map(|t| at(t, Some("c"))), [false, false, true]);
    }

    /// The two rails are one width, with room in it for what a cover lies on.
    #[test]
    fn the_rail_is_as_wide_as_the_library_s() {
        assert_eq!((SIDE_RAIL, fluid::RAIL), (80.0, 80.0));
        assert_eq!(SIDE_RAIL - 2.0 * (theme::GAP as f32 / 2.0 + 1.0 + f32::from(RAIL_PAD.left)), RAIL_ROW);
    }

    /// The panel as left is there at the next start, and settings from before it, or
    /// with one this version doesn't know, are read whole.
    #[test]
    fn the_panel_is_kept_as_it_was_left() {
        for side in [Side::Hidden, Side::Minimized, Side::Expanded] {
            let kept = serde_json::to_string(&config::Config { side: Some(side), side_w: 251.0, ..Default::default() }).unwrap();
            let read: config::Config = serde_json::from_str(&kept).unwrap();
            assert_eq!((read.side, read.side_w), (Some(side), 251.0));
        }
        let old: config::Config = serde_json::from_str(r#"{"volume": 0.25}"#).unwrap();
        assert_eq!((old.side, old.side_w), (None, fluid::SIDE_USUAL));
        let later: config::Config = serde_json::from_str(r#"{"side": "floating", "volume": 0.25}"#).unwrap();
        assert_eq!((later.side, later.volume), (None, 0.25));
    }
}
