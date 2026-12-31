//! The tour: four short cards, each on something noobify does that others don't, shown once
//! after the first screen (`welcome`), and again whenever asked for from Settings or the
//! account menu. It runs while the library comes in behind it.
//!
//! Each step is a small card over the real window, beside the part it talks about,
//! which has a ring round it. Nothing is dimmed and nothing is blocked: the window is
//! used as usual all along. Where the part isn't on screen (a narrow window, nothing
//! playing) what leads to it is lit in its place; with neither on screen nothing is lit
//! and the card stands in the middle (see `lit`).
//!
//! Views say where those parts are each frame (`mark`), so nothing here knows where
//! anything is drawn.

use crate::theme::{self, pal};
use crate::{App, Locked as _, config};
use eframe::egui::{self, Color32, Id, Key, LayerId, Order, Pos2, Rect, RichText, Stroke, Vec2, pos2, vec2};
use std::sync::atomic::{AtomicBool, Ordering};

/// The steps in order: each one's name, and the parts of the window it lights (by the
/// names views `mark` them with). Each part is given with what stands in for it when
/// it isn't on screen, best first: the first of them that is there is lit, and none
/// if none is (see `lit`). The card goes beside the first part lit.
const STEPS: [(&str, &[&[&str]]); 4] = [
    ("Paste any link & Crates", &[&["search"], &["dig"]]),
    // (With nothing playing the player has no \u{22ef} yet: the player itself.)
    ("Swap wrong version", &[&["player-more", "player"]]),
    // (On a narrow window the player's own menu has what its bar has no room for, and the
    // account's the theme.)
    ("DJ / EQ / Mix", &[&["sound", "bar-menu"]]),
    ("Listening Parties & live themes", &[&["party", "bar-menu"], &["theme", "account"]]),
];

/// The step where Liked Songs' radio can be tried (a test asks for it as `--tour 4`, see
/// scripts/features-e2e.mjs).
const LISTEN: usize = 3;

/// How far the light reaches past a part, and how round its corners are.
const HOLE: f32 = 6.0;
const ROUND: f32 = 10.0;
/// Kept clear between the card and the window's edge, and the card and what it lights.
const MARGIN: f32 = 16.0;
const GAP: f32 = 14.0;
/// How high the card's number and buttons are, with what is between them and its words.
const AROUND: f32 = 72.0;
/// The card's width, where the window has room for it.
const WIDTH: f32 = 360.0;

/// The tour is open: views note where their parts are (otherwise they needn't).
static OPEN: AtomicBool = AtomicBool::new(false);

/// Notes where the part `name` is drawn this frame, for the tour to light it. Only
/// the part that can be seen counts: one scrolled or folded out of view isn't lit.
pub fn mark(ui: &egui::Ui, name: &'static str, rect: Rect) {
    if !OPEN.load(Ordering::Relaxed) {
        return;
    }
    let ctx = ui.ctx();
    let seen = rect.intersect(ui.clip_rect()).intersect(ctx.content_rect());
    if seen.width() < 4.0 || seen.height() < 4.0 {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(Id::unique(("tour-mark", name)), (seen, pass)));
}

/// Where `name` was drawn this frame, if it was.
fn marked(ctx: &egui::Context, name: &str) -> Option<Rect> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(Id::unique(("tour-mark", name)))).filter(|(_, at)| *at == pass).map(|(r, _)| r)
}

/// What a step lights: of each part it wants, the first of its stand-ins that `seen`
/// finds on screen, by name and where it is. A part with none of them there is left
/// out, so the light never falls on nothing; the words ask which were lit (`Tour::lit`).
fn lit(wants: &[&[&'static str]], seen: impl Fn(&str) -> Option<Rect>) -> Vec<(&'static str, Rect)> {
    wants.iter().filter_map(|among| among.iter().find_map(|name| seen(name).map(|at| (*name, at)))).collect()
}

/// Where the tour is.
pub struct Tour {
    at: usize,
    /// How big the card came out last frame, to place it before it is drawn.
    card: Vec2,
    /// Liked Songs' radio was opened from the last step, which is still showing.
    tried: bool,
    /// The parts lit this frame, by name (see `lit`), for the words to go by.
    lit: Vec<&'static str>,
    /// Enter was pressed this frame, for the way on.
    enter: bool,
    /// Something had the keys as the last frame ended. (Escape has let go of it already
    /// when the next one starts: egui takes the key first.)
    was_typing: bool,
}

/// What a step's buttons asked for.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Move {
    Back,
    Next,
    Skip,
}

impl Tour {
    /// The tour to open as noobify starts: on step `asked` (from 1) when asked for,
    /// else from the start for a listener who hasn't seen it. Never by itself on a
    /// test run, which has screenshots of other things to take.
    pub fn wanted(seen: bool, asked: Option<usize>, test_run: bool) -> Option<Tour> {
        let at = match asked {
            Some(n) => n.clamp(1, STEPS.len()) - 1,
            None if !seen && !test_run => 0,
            None => return None,
        };
        Some(Tour { at, card: vec2(WIDTH, 220.0), tried: false, lit: Vec::new(), enter: false, was_typing: false })
    }

    /// On to the next step. False when that was the last, and the tour is done.
    fn next(&mut self) -> bool {
        if self.at + 1 >= STEPS.len() {
            return false;
        }
        self.at += 1;
        true
    }

    fn back(&mut self) {
        self.at = self.at.saturating_sub(1);
    }

    /// Takes a move; false when the tour is over.
    fn take(&mut self, m: Move) -> bool {
        self.tried = false;
        match m {
            Move::Back => {
                self.back();
                true
            }
            Move::Next => self.next(),
            Move::Skip => false,
        }
    }
}

/// Where a card of `card`'s size goes in `room`: beside `target` (below, above, then
/// either side, whichever it fits whole), else in the middle.
fn place(card: Vec2, room: Rect, target: Option<Rect>) -> Pos2 {
    let room = room.shrink(MARGIN);
    let middle = (room.center() - card / 2.0).max(room.min);
    let Some(t) = target else { return middle };
    let t = t.expand(GAP);
    let x = (t.center().x - card.x / 2.0).clamp(room.left(), (room.right() - card.x).max(room.left()));
    let y = (t.center().y - card.y / 2.0).clamp(room.top(), (room.bottom() - card.y).max(room.top()));
    let tries = [pos2(x, t.bottom()), pos2(x, t.top() - card.y), pos2(t.right(), y), pos2(t.left() - card.x, y)];
    tries.into_iter().find(|at| room.contains_rect(Rect::from_min_size(*at, card))).unwrap_or(middle)
}

/// What Liked Songs has for its radio, as the last step tells it.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Liked {
    /// Songs a radio can start from: it can be tried.
    Some,
    /// None yet, and Spotify's liked songs are still on the way.
    Coming,
    /// None.
    None,
}

impl Liked {
    /// `here`: songs liked here (or files put in) a radio could start from. `spotify`:
    /// how many are liked on Spotify, once read (`None` before, or without Spotify).
    /// `coming`: the library is still being brought in. Spotify's list of liked songs
    /// is read whole, early on, before what each song is called: from then on there is
    /// something to try, as the radio looks up the newest of them itself.
    fn of(here: bool, spotify: Option<usize>, coming: bool) -> Liked {
        match spotify {
            _ if here => Liked::Some,
            Some(n) if n > 0 => Liked::Some,
            None if coming => Liked::Coming,
            _ => Liked::None,
        }
    }
}

/// How far the library is in.
enum Coming {
    Here,
    /// Coming, how far not yet known.
    Started,
    /// Songs looked up, of how many.
    Songs(usize, usize),
}

impl App {
    /// Opens the tour at its start (from Settings or the account menu).
    pub(crate) fn open_tour(&mut self) {
        self.tour = Tour::wanted(false, Some(1), false);
    }

    /// Before the views are drawn: they note their parts while the tour is open, Escape
    /// ends it and Enter is its way on. Neither while a control has the keys, or a menu or
    /// a window is open over the app: Escape is that one's then.
    pub(crate) fn tour_keys(&mut self, ctx: &egui::Context) {
        OPEN.store(self.tour.is_some(), Ordering::Relaxed);
        let free = !ctx.egui_wants_keyboard_input() && !self.any_overlay_open(ctx);
        let Some(tour) = &mut self.tour else { return };
        tour.enter = free && enter_pressed(ctx) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        if free && !tour.was_typing && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.tour = None;
            self.end_tour();
        }
    }

    /// Finished or skipped: it isn't shown unasked again.
    fn end_tour(&mut self) {
        config::update(|c| c.tour_seen = true);
        OPEN.store(false, Ordering::Relaxed);
    }

    fn liked(&self) -> Liked {
        if self.demo {
            return Liked::Some;
        }
        let spotify = (!self.no_spotify).then(crate::shelf::liked_count).flatten();
        Liked::of(crate::youtube::saved_usable(), spotify, !self.no_spotify && !matches!(self.coming(), Coming::Here))
    }

    fn coming(&self) -> Coming {
        if self.no_spotify || self.demo || self.library_error.is_some() {
            return Coming::Here;
        }
        if let Some((done, total)) = *crate::shelf::FILLING.locked() {
            return Coming::Songs(done, total);
        }
        if !self.library_read || App::library_filling() { Coming::Started } else { Coming::Here }
    }

    /// The rings round this step's parts, and its card. After the views, which
    /// have marked where their parts are by now.
    pub(crate) fn tour_ui(&mut self, ctx: &egui::Context) {
        let Some(mut tour) = self.tour.take() else { return };
        #[cfg(feature = "e2e")]
        crate::e2e::shown("tour", &format!("step {}", STEPS[tour.at].0));
        let room = ctx.content_rect();
        let lit = lit(STEPS[tour.at].1, |name| marked(ctx, name));
        tour.lit = lit.iter().map(|(name, _)| *name).collect();
        let holes: Vec<Rect> = lit.iter().map(|(_, r)| hole(*r).0).collect();
        rings(ctx, lit.iter().map(|(_, r)| *r));
        let width = (room.width() - 2.0 * MARGIN).min(WIDTH);
        let at = place(vec2(width, tour.card.y), room, holes.first().copied());
        let p = pal();
        let mut moved = None;
        let shown = egui::Area::new(Id::unique("tour-card")).order(Order::Foreground).constrain(true).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.bg.to_opaque())
                .stroke(Stroke::new(1.0, p.accent.gamma_multiply(0.55)))
                .corner_radius(14.0)
                .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(120) })
                .inner_margin(egui::Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    ui.set_width(width - 40.0);
                    // (What the card has round its words: its own margins, the step's number and
                    // its buttons. The words scroll in a window too low for all of them.)
                    let most = (room.height() - 2.0 * MARGIN - 36.0 - AROUND).max(60.0);
                    moved = self.tour_card(ui, &mut tour, most);
                });
        });
        tour.card = shown.response.rect.size();
        if std::mem::take(&mut tour.enter) {
            moved = moved.or(Some(Move::Next));
        }
        if moved.is_some_and(|m| !tour.take(m)) {
            return self.end_tour();
        }
        if matches!(self.coming(), Coming::Started | Coming::Songs(..)) || tour.at == LISTEN && self.liked() == Liked::Coming {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        tour.was_typing = ctx.egui_wants_keyboard_input();
        self.tour = Some(tour);
    }

    /// One step's card: its words (scrolling past `most` high), and the way on.
    fn tour_card(&mut self, ui: &mut egui::Ui, tour: &mut Tour, most: f32) -> Option<Move> {
        let p = pal();
        ui.label(RichText::new(format!("{} OF {}", tour.at + 1, STEPS.len())).size(11.0).family(theme::bold()).color(p.accent));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt(("tour-words", tour.at)).max_height(most).show(ui, |ui| self.tour_words(ui, tour));
        ui.add_space(8.0);
        let mut moved = None;
        let last = tour.at + 1 == STEPS.len();
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.spacing_mut().button_padding.x = 14.0;
            if !last && ui.add(egui::Label::new(RichText::new("Skip tour").size(12.5).color(p.dim)).sense(egui::Sense::click()).selectable(false)).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Esc").clicked() {
                moved = Some(Move::Skip);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = |words: &str, fill: Color32, ink: Color32| egui::Button::new(RichText::new(words).size(13.5).color(ink)).fill(fill).corner_radius(8.0).min_size(vec2(84.0, 30.0));
                if ui.add(button(if last { "Start Listening" } else { "Next" }, p.accent, p.on_accent())).on_hover_text("Enter").clicked() {
                    moved = Some(Move::Next);
                }
                if tour.at > 0 && ui.add(button("Back", p.hover, p.text)).clicked() {
                    moved = Some(Move::Back);
                }
            });
        });
        moved
    }

    fn tour_words(&mut self, ui: &mut egui::Ui, tour: &mut Tour) {
        let p = pal();
        let say = |ui: &mut egui::Ui, words: &str| {
            ui.add(egui::Label::new(RichText::new(words).size(13.0).color(p.text)).wrap());
            ui.add_space(6.0);
        };
        let aside = |ui: &mut egui::Ui, words: &str, color: Color32| {
            ui.add(egui::Label::new(RichText::new(words).size(12.0).color(color)).wrap());
            ui.add_space(6.0);
        };
        ui.add(egui::Label::new(RichText::new(STEPS[tour.at].0).size(17.0).family(theme::bold()).color(p.text)).wrap());
        ui.add_space(6.0);
        match tour.at {
            0 => {
                if config::load().work_offline {
                    // Nothing here needs the internet: the music on this computer.
                    say(ui, &format!(concat!("Working offline, search finds the music on ", crate::os::this_pc!(), ". The folders you picked come into \u{201c}{}\u{201d}, and stay in step as files change."), crate::library::CATCH_ALL));
                    say(ui, "Switch Work offline off in Settings and the bar takes any YouTube, SoundCloud or Spotify link too, and Crates opens.");
                } else {
                    say(ui, "Search for any song up top, or paste any YouTube, SoundCloud or Spotify link, a song or a whole playlist, straight into the bar.");
                    say(ui, "Crates are scenes of lesser-known music to dig through when you want something new.");
                    aside(ui, "Playlists from Apple Music, CSV or M3U: drop the file on the window.", p.dim);
                }
                self.coming_in(ui);
            }
            1 => {
                say(ui, &format!("Song sounds off, live or edited? Right-click any track, or click {} on the player, and choose \u{201c}Wrong version?\u{201d} to pick another upload.", crate::songs::MORE));
                say(ui, "noobify remembers your pick.");
                if self.player.as_ref().is_none_or(|p| p.state.locked().current().is_none()) {
                    aside(ui, "Nothing is playing yet: the button comes with your first song.", p.dim);
                }
            }
            2 => {
                say(ui, "Shape the sound as it plays with the 10-band EQ and its presets. Click the lit button any time to dial in your mix.");
                say(ui, "Let songs run into each other: a smooth crossfade, or Auto (DJ), which matches their beats like a DJ. Turn on Crossfade in Settings, under Playback.");
            }
            _ => {
                let from = if tour.lit.contains(&"bar-menu") { "from the lit menu on the player" } else { "with the party button" };
                say(ui, &format!("Listen in step with friends: start a party {from}."));
                say(ui, if tour.lit.contains(&"account") { "Change the whole look any time from your account menu." } else { "The theme button up top changes the whole look on the spot." });
                self.try_radio(ui, tour);
                aside(ui, concat!(crate::keys::ctrl!("/"), " shows shortcuts. Replay in Settings."), p.dim);
            }
        }
    }

    /// How far the music is in, while it comes in behind the tour.
    fn coming_in(&self, ui: &mut egui::Ui) {
        let grouped = |n: usize| crate::catalog::grouped(n as u64);
        let reading = crate::folders::status();
        let said = match self.coming() {
            Coming::Songs(done, total) => format!("Bringing in your library: {} of {} songs", grouped(done), grouped(total)),
            Coming::Started => "Bringing in your library\u{2026}".to_owned(),
            Coming::Here if reading.busy && reading.to_read > 0 => format!("Reading your music: {} of {} songs", grouped(reading.read as usize), grouped(reading.to_read as usize)),
            Coming::Here => return,
        };
        ui.add(egui::Label::new(RichText::new(said).size(12.0).color(pal().accent2)).wrap());
        ui.add_space(6.0);
    }

    /// A radio from Liked Songs, to try right here.
    fn try_radio(&mut self, ui: &mut egui::Ui, tour: &mut Tour) {
        let p = pal();
        let aside = |ui: &mut egui::Ui, words: &str, color: Color32| {
            ui.add(egui::Label::new(RichText::new(words).size(12.0).color(color)).wrap());
            ui.add_space(6.0);
        };
        #[cfg(feature = "e2e")]
        crate::e2e::shown("tour", &format!("radio {:?}{}{}", self.liked(), if tour.tried { " tried" } else { "" }, if crate::net::up() { "" } else { " try-greyed" }));
        match self.liked() {
            Liked::Some if tour.tried => aside(ui, "Here it comes: songs like the ones you like, none you've liked already. Press play when it's ready.", p.accent2),
            Liked::Some => {
                // Greyed while offline, or working offline (`net::up()` is false
                // for both): a radio is found online.
                let online = crate::net::up();
                let tried = ui.horizontal(|ui| {
                    ui.set_min_height(24.0);
                    ui.label(RichText::new("Radio").size(13.0).color(p.text)).on_hover_text("Songs like the ones you pick, for as long as you listen");
                    ui.add_enabled_ui(online, |ui| crate::views::chip(ui, "Try it on your Liked Songs", true))
                }).inner;
                let tried = tried.response.on_disabled_hover_text("Radio needs the internet").enabled() && tried.inner;
                // (A test's click, off-screen: taken only as the chip would be.)
                #[cfg(feature = "e2e")]
                let tried = tried || (online && crate::e2e::asked("tour").is_some_and(|w| w == "try"));
                if tried
                    && let Some(radio) = crate::list_radio(crate::Kind::Liked, &crate::liked_card(), None)
                {
                    // The tour stays on this step as the radio comes in behind it.
                    self.open(ui.ctx(), crate::Nav::Radio(radio));
                    tour.tried = true;
                }
                ui.add_space(6.0);
            }
            Liked::Coming => aside(ui, "Your liked songs are still coming in. Once they're here, right-click Liked Songs for a radio made from them.", p.dim),
            Liked::None => aside(ui, "Like a few songs first (click the heart next to one), and you can start a radio from your Liked Songs too.", p.dim),
        }
    }
}

/// Whether Enter went down this frame (held, it goes down once).
pub(crate) fn enter_pressed(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none())))
}

/// The ring round a part at `r`, and how round its corners are. A button is as round as
/// it is high, so its ring is too, and close to it: the next button is 6 points away.
fn hole(r: Rect) -> (Rect, f32) {
    if r.height() < 40.0 { (r.expand(3.0), r.height() / 2.0 + 3.0) } else { (r.expand(HOLE), ROUND) }
}

/// A soft ring of the accent round each of `parts`. Under every window and menu, over the
/// views, and taking no clicks.
fn rings(ctx: &egui::Context, parts: impl Iterator<Item = Rect>) {
    // A layer of its own among the views' (the background), drawn after theirs.
    let painter = ctx.layer_painter(LayerId::new(Order::Background, Id::unique("tour-rings")));
    let accent = pal().accent;
    for (h, round) in parts.map(hole) {
        for (out, alpha) in [(6.0, 0.08), (3.0, 0.18), (0.0, 0.9)] {
            painter.rect_stroke(h.expand(out), round + out, Stroke::new(if out == 0.0 { 1.5 } else { 3.0 }, accent.gamma_multiply(alpha)), egui::StrokeKind::Outside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_on_back_and_end() {
        let mut t = Tour::wanted(false, None, false).unwrap();
        assert_eq!(t.at, 0);
        // Back from the first stays on it.
        assert!(t.take(Move::Back));
        assert_eq!(t.at, 0);
        for n in 1..STEPS.len() {
            assert!(t.take(Move::Next));
            assert_eq!(t.at, n);
        }
        assert!(t.take(Move::Back));
        assert_eq!(t.at, STEPS.len() - 2);
        assert!(t.take(Move::Next));
        // Next on the last ends it, as skipping does anywhere.
        assert!(!t.take(Move::Next));
        let mut t = Tour::wanted(false, Some(3), false).unwrap();
        assert!(!t.take(Move::Skip));
    }

    #[test]
    fn liked_songs_radio_is_offered_once_there_is_something_to_start_from() {
        // Songs liked here (or files put in), or Spotify's list read with songs in it,
        // even while what each is called still comes in: it can be tried.
        assert_eq!(Liked::of(true, None, false), Liked::Some);
        assert_eq!(Liked::of(false, Some(3), true), Liked::Some);
        assert_eq!(Liked::of(true, Some(0), true), Liked::Some);
        // Spotify's not read yet, while the library comes in: not said to be empty.
        assert_eq!(Liked::of(false, None, true), Liked::Coming);
        // Nothing anywhere: told, not tried on an empty list.
        assert_eq!(Liked::of(false, Some(0), true), Liked::None);
        assert_eq!(Liked::of(false, Some(0), false), Liked::None);
        assert_eq!(Liked::of(false, None, false), Liked::None);
        // Trying it stays on the step until the tour moves.
        let mut t = Tour::wanted(true, Some(LISTEN + 1), false).unwrap();
        assert_eq!((t.at + 1, STEPS[t.at].0), (4, "Listening Parties & live themes"));
        t.tried = true;
        assert!(t.take(Move::Back));
        assert!(!t.tried);
    }

    /// A step lights only what is on screen: each part, or the button that stands in
    /// for it, or nothing. Never a part that isn't there.
    #[test]
    fn a_step_lights_what_is_on_screen_or_its_stand_in_or_nothing() {
        let at = |x: f32| Rect::from_min_size(pos2(x, 10.0), vec2(30.0, 30.0));
        let on_screen = |there: &'static [&'static str]| move |name: &str| there.iter().position(|n| *n == name).map(|i| at(100.0 * i as f32));
        let step = |name: &str| STEPS.iter().find(|s| s.0 == name).unwrap().1;
        let names = |lit: Vec<(&'static str, Rect)>| lit.into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        // A song on, its \u{22ef}; nothing playing, the player.
        assert_eq!(names(lit(step("Swap wrong version"), on_screen(&["player", "player-more"]))), ["player-more"]);
        assert_eq!(names(lit(step("Swap wrong version"), on_screen(&["player"]))), ["player"]);
        // The sound's own button, or the menu it is in on a narrow bar.
        assert_eq!(names(lit(step("DJ / EQ / Mix"), on_screen(&["bar-menu", "sound"]))), ["sound"]);
        assert_eq!(names(lit(step("DJ / EQ / Mix"), on_screen(&["bar-menu"]))), ["bar-menu"]);
        let last = STEPS[LISTEN].0;
        assert_eq!(names(lit(step(last), on_screen(&["account", "theme", "party", "bar-menu"]))), ["party", "theme"]);
        assert_eq!(names(lit(step(last), on_screen(&["account", "bar-menu"]))), ["bar-menu", "account"]);
        // Where each is, is where it was marked.
        let found = lit(step("Paste any link & Crates"), on_screen(&["dig", "search"]));
        assert_eq!(found, [("search", at(100.0)), ("dig", at(0.0))]);
        // Nothing on screen: nothing lit on any step, and the card goes to the middle.
        for (name, wants) in STEPS {
            assert!(lit(wants, |_| None).is_empty(), "{name}");
        }
        let room = Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 680.0));
        assert_eq!(place(vec2(360.0, 220.0), room, lit(step(last), |_| None).first().map(|l| l.1)), pos2(332.0, 230.0));
        // Every part a step names is one the views mark, and every stand-in follows
        // the part it stands in for.
        let views = include_str!("views.rs").replace("\r\n", "\n");
        for part in ["player-more", "sound", "theme", "search", "dig", "party"] {
            assert!(STEPS.iter().any(|s| s.1.iter().any(|among| among[0] == part)), "no step is about {part}");
        }
        for (name, wants) in STEPS {
            for among in wants {
                assert!(!among.is_empty(), "{name}");
                for part in *among {
                    assert!(views.contains(&format!("crate::tour::mark(ui, \"{part}\", ")), "{name}: nothing marks \u{201c}{part}\u{201d}");
                }
            }
        }
    }

    /// Four cards, each a few lines, in the words the window uses for things.
    #[test]
    fn the_tour_is_four_short_steps_that_block_nothing() {
        assert_eq!((STEPS.len(), LISTEN), (4, 3));
        let code = include_str!("tour.rs").replace("\r\n", "\n");
        let code = &code[..code.find("#[cfg(test)]").unwrap()];
        for told in ["Search for any song up top, or paste any YouTube, SoundCloud or Spotify link", "Crates are scenes", "Apple Music, CSV or M3U", "Right-click any track, or click", "\\u{201c}Wrong version?\\u{201d}", "remembers your pick", "10-band EQ", "smooth crossfade", "Auto (DJ)", "start a party", "changes the whole look", "Try it on your Liked Songs", "shows shortcuts. Replay in Settings"] {
            assert!(code.contains(told), "the tour no longer tells of \u{201c}{told}\u{201d}");
        }
        // Nothing is laid over the window to shade it.
        assert!(!code.contains("from_black_alpha(150)") && !code.contains("egui::Mesh"));
        // Where it sends people is where those things are.
        assert_eq!(crate::dig::PLACE, "Crates");
        assert!(include_str!("settings.rs").contains("e(Row::Import, Tab::Library, \"Import\""));
        assert!(include_str!("settings.rs").contains("e(Row::Crossfade, Tab::Playback, \"Crossfade\""));
        assert!(include_str!("songs.rs").contains("WrongVersion => \"Wrong version?"));
        let views = include_str!("views.rs");
        for there in ["\"Take the tour\"", "\"Connect Spotify\""] {
            assert!(views.contains(there), "{there}");
        }
        // The machine is called what this system calls it.
        // (Windows' words for it, which only Windows is to read.)
        let pc = crate::os::words(crate::os::Os::Windows);
        for outright in [pc.this, pc.your, pc.this_cap] {
            assert!(!code.lines().filter(|l| !l.trim_start().starts_with("//")).any(|l| l.contains(outright)), "{outright}");
        }
    }

    #[test]
    fn shown_once_unless_asked() {
        // A first run: from the start.
        assert_eq!(Tour::wanted(false, None, false).map(|t| t.at), Some(0));
        // Seen, or a test run: not by itself.
        assert!(Tour::wanted(true, None, false).is_none());
        assert!(Tour::wanted(false, None, true).is_none());
        // Asked for: on that step (from 1), whatever was seen, kept to the steps there are.
        assert_eq!(Tour::wanted(true, Some(2), true).map(|t| t.at), Some(1));
        assert_eq!(Tour::wanted(true, Some(0), false).map(|t| t.at), Some(0));
        assert_eq!(Tour::wanted(true, Some(99), false).map(|t| t.at), Some(STEPS.len() - 1));
    }

    #[test]
    fn the_card_goes_beside_what_it_lights_or_in_the_middle() {
        let room = Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0));
        let card = vec2(360.0, 220.0);
        // Nothing to light: the middle.
        assert_eq!(place(card, room, None), pos2(520.0, 340.0));
        // Something in the top bar: under it, never over it.
        let theme = Rect::from_min_size(pos2(1200.0, 15.0), vec2(28.0, 28.0));
        let at = Rect::from_min_size(place(card, room, Some(theme)), card);
        assert!(at.top() >= theme.bottom() && !at.intersects(theme));
        assert!(room.shrink(MARGIN).contains_rect(at));
        // Something in the player bar: above it.
        let party = Rect::from_min_size(pos2(1100.0, 840.0), vec2(28.0, 28.0));
        let at = Rect::from_min_size(place(card, room, Some(party)), card);
        assert!(at.bottom() <= party.top());
        // The library down the left: beside it.
        let library = Rect::from_min_max(pos2(8.0, 70.0), pos2(290.0, 790.0));
        let at = Rect::from_min_size(place(card, room, Some(library)), card);
        assert!(at.left() >= library.right());
        // A window too small for it beside anything: the middle.
        let small = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let tall = vec2(360.0, 260.0);
        assert_eq!(place(tall, small, Some(theme.translate(vec2(-1000.0, 0.0)))), pos2(20.0, 20.0));
        // Smaller than the card: from its corner, the start of the words in view.
        let tiny = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        assert_eq!(place(tall, tiny, None), pos2(MARGIN, MARGIN));
    }

    /// Whole in any window, whatever it lights: from the smallest there is to a wide one.
    #[test]
    fn the_card_is_never_off_the_window() {
        for w in (360..=1920).step_by(40) {
            for h in [480.0, 620.0, 720.0, 1080.0] {
                let room = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h));
                let width = (room.width() - 2.0 * MARGIN).min(WIDTH);
                for tall in [160.0, 300.0, h - 2.0 * MARGIN] {
                    for x in [0.0, 0.3, 0.5, 0.8, 1.0] {
                        for y in [0.0, 1.0] {
                            let target = Rect::from_center_size(pos2((x * room.width()).clamp(20.0, room.right() - 20.0), (y * h).clamp(24.0, h - 40.0)), vec2(30.0, 30.0));
                            let card = Rect::from_min_size(place(vec2(width, tall), room, Some(target)), vec2(width, tall));
                            assert!(room.shrink(MARGIN - 0.1).contains_rect(card), "{room:?} {target:?} {card:?}");
                        }
                    }
                }
            }
        }
    }
}
