//! The tour: a minute's walk round noobify for someone new to it, shown once after
//! the first sign-in (or the choice to go without Spotify), and again whenever asked
//! for from Settings or the account menu. It runs while the library comes in behind
//! it, so by its end most of it is here.
//!
//! Each step is a small card over the real window, beside the part it talks about,
//! which is lit while the rest is dimmed. The window can be used as usual all along:
//! the dim takes no clicks, only the card does. Where the part isn't on screen (the
//! queue closed or the window too narrow for it, the library put away) the button
//! that brings it back is lit in its place and the words say so; with neither on
//! screen nothing is lit, the card stands in the middle, and the words point at
//! nothing (see `lit`).
//!
//! Views say where those parts are each frame (`mark`), so nothing here knows where
//! anything is drawn.

use crate::theme::{self, pal};
use crate::{App, Locked, config};
use eframe::egui::{self, Color32, Id, Key, LayerId, Order, Pos2, Rect, RichText, Stroke, Vec2, pos2, vec2};
use std::sync::atomic::{AtomicBool, Ordering};

/// The steps in order: each one's name, and the parts of the window it lights (by the
/// names views `mark` them with). Each part is given with what stands in for it when
/// it isn't on screen, best first: the first of them that is there is lit, and none
/// if none is (see `lit`). The card goes beside the first part lit.
const STEPS: [(&str, &[&[&str]]); 11] = [
    ("You", &[&["account"]]),
    // (Put away, the library's button in the top bar brings it back.)
    ("Your music", &[&["library", "library-button"]]),
    ("Save and keep", &[]),
    // For You is a tab of the side panel, there only while the queue is open beside
    // the page: closed, or on a window too narrow for it, the Queue button opens it.
    ("Finding music", &[&["dig"], &["for-you", "queue-button"]]),
    // Next to finding music, as the other way to it: from something of one's own.
    // Liked Songs is at the top of the library. (The fifth step, as a test asks for it:
    // `--tour 5`, see scripts/features-e2e.mjs.)
    ("Radio", &[&["library", "library-button"]]),
    ("Make it yours", &[&["theme"], &["now-playing"]]),
    ("Sound", &[&["audio"]]),
    ("Together", &[&["party"]]),
    ("Stats", &[&["account"]]),
    ("Good to know", &[]),
    ("Ready", &[]),
];

/// The radio step, where Liked Songs' radio can be tried.
const RADIO: usize = 4;

/// How far the light reaches past a part, and how round its corners are.
const HOLE: f32 = 6.0;
const ROUND: f32 = 10.0;
/// Kept clear between the card and the window's edge, and the card and what it lights.
const MARGIN: f32 = 16.0;
const GAP: f32 = 10.0;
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

/// Where For You is, for the step that tells of it: lit beside the queue; behind the
/// Queue button, lit in its place; or behind a key (`queue_key`), with neither there.
fn for_you_words(lit: &[&str], queue_key: &str) -> String {
    let way = if lit.contains(&"for-you") {
        "open For You beside the queue".to_owned()
    } else if lit.contains(&"queue-button") {
        "open the queue with the lit button and choose For You".to_owned()
    } else {
        format!("press {queue_key} for the queue and choose For You")
    };
    format!("For popular picks near what you play, {way}. And when the queue runs out, songs like the last one carry on by themselves.")
}

/// The themes, as the step tells of them. Only Windows' Desktop takes its colors from
/// the wallpaper (see `theme::Ground::Wallpaper`): a Mac or Linux isn't promised it.
fn theme_words(os: crate::os::Os) -> String {
    let desktop = if os == crate::os::Os::Windows { " Desktop takes its colors from your wallpaper." } else { "" };
    format!("Pick a theme up here: Dusk, Sakura, Moss and Nord are moods, each with colors of its own.{desktop}")
}

/// The way into Now Playing: its button in the player bar (a note, with "Lyrics"
/// beside it where there is room), lit when it is on screen, and its key always.
fn now_playing_words(lit: &[&str], key: &str) -> String {
    let way = if lit.contains(&"now-playing") { format!("The lit button in the player bar, or {key},") } else { format!("{key}, or the note button in the player bar,") };
    format!("{way} opens Now Playing: the cover, lyrics, music video and the visualizer.")
}

/// The Audio popover's place: lit beside the volume, or said to be there.
fn audio_words(lit: &[&str]) -> &'static str {
    if lit.contains(&"audio") {
        "The lit button beside the volume is Audio: the equalizer, the device noobify plays through, and its delay."
    } else {
        "Audio, beside the volume in the player bar, has the equalizer, the device noobify plays through, and its delay."
    }
}

/// The keys that work from any app, as the tour tells of them: only where they do.
/// Switched off, that is said; where they can't work, or only partly (`why_not`, see
/// `player::anywhere_note`: a Wayland session, a Mac that won't pass keys on), the
/// reason is given in its own words and no keys are promised. `keys`: play or pause,
/// back, on, quieter, louder, as they are set now.
fn anywhere_words(on: bool, why_not: Option<&str>, keys: &[String; 5]) -> String {
    match (on, why_not) {
        (false, _) => "Keys that work from any app are off. Turn them on in Settings, under Shortcuts.".to_owned(),
        (true, Some(why)) => format!("Keys that work from any app are in Settings, under Shortcuts. {why}"),
        (true, None) => format!("From any app: {} plays or pauses, {} and {} skip back and on, {} and {} turn noobify down and up. Change them in Settings, under Shortcuts.", keys[0], keys[1], keys[2], keys[3], keys[4]),
    }
}

/// Where the tour is.
pub struct Tour {
    at: usize,
    /// The name typed on the first step, until it is kept (`None`: not touched).
    name: Option<String>,
    /// How big the card came out last frame, to place it before it is drawn.
    card: Vec2,
    /// Liked Songs' radio was opened from the radio step, which is still showing: the
    /// window is left undimmed, for the radio coming in behind.
    tried: bool,
    /// The parts lit this frame, by name (see `lit`), for the words to go by.
    lit: Vec<&'static str>,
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
        Some(Tour { at, name: None, card: vec2(WIDTH, 220.0), tried: false, lit: Vec::new() })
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

/// What Liked Songs has for its radio, as the radio step tells it.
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

    /// Before the views are drawn: they note their parts while the tour is open, and
    /// Escape ends it (unless it is closing a menu or leaving a text box).
    pub(crate) fn tour_keys(&mut self, ctx: &egui::Context) {
        OPEN.store(self.tour.is_some(), Ordering::Relaxed);
        if self.tour.is_some() && !egui::Popup::is_any_open(ctx) && !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            if let Some(tour) = self.tour.take() {
                self.end_tour(tour);
            }
        }
    }

    /// Finished or skipped: what was typed is kept, and it isn't shown unasked again.
    fn end_tour(&mut self, mut tour: Tour) {
        self.keep_name(&mut tour);
        config::update(|c| c.tour_seen = true);
        OPEN.store(false, Ordering::Relaxed);
    }

    /// The name typed on the first step, kept when it is not the one used already.
    /// (Emptied, the name is Spotify's again, or the Windows account's.)
    fn keep_name(&self, tour: &mut Tour) {
        if let Some(name) = tour.name.take().map(|n| n.trim().to_owned())
            && name != self.profile_name()
        {
            config::update(|c| c.profile_name = name);
        }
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

    /// The dim, the light on this step's parts, and its card. After the views, which
    /// have marked where their parts are by now.
    pub(crate) fn tour_ui(&mut self, ctx: &egui::Context) {
        let Some(mut tour) = self.tour.take() else { return };
        #[cfg(feature = "e2e")]
        crate::e2e::shown("tour", &format!("step {}", STEPS[tour.at].0));
        let room = ctx.content_rect();
        let lit = lit(STEPS[tour.at].1, |name| marked(ctx, name));
        tour.lit = lit.iter().map(|(name, _)| *name).collect();
        let holes: Vec<Rect> = lit.iter().map(|(_, r)| r.expand(HOLE)).collect();
        if !tour.tried {
            dim(ctx, room, &holes);
        }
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
                    moved = self.tour_card(ui, &mut tour);
                });
        });
        tour.card = shown.response.rect.size();
        let step = tour.at;
        match moved {
            Some(m) if !tour.take(m) => return self.end_tour(tour),
            // Leaving the first step keeps the name typed there.
            Some(_) if step == 0 => self.keep_name(&mut tour),
            _ => {}
        }
        if matches!(self.coming(), Coming::Started | Coming::Songs(..)) || tour.at == RADIO && self.liked() == Liked::Coming {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.tour = Some(tour);
    }

    /// The library put away, its button lit in its place: said, so the light is on
    /// something the words tell of.
    fn library_away(&self, ui: &mut egui::Ui, tour: &Tour) {
        if tour.lit.contains(&"library-button") {
            ui.add(egui::Label::new(RichText::new("Your library is put away: the lit button shows it again.").size(12.0).color(pal().dim)).wrap());
            ui.add_space(6.0);
        }
    }

    /// One step's card: its words, anything to set right there, and the way on.
    fn tour_card(&mut self, ui: &mut egui::Ui, tour: &mut Tour) -> Option<Move> {
        let p = pal();
        let title = |ui: &mut egui::Ui, words: &str| {
            ui.label(RichText::new(words).size(19.0).family(theme::bold()).color(p.text));
            ui.add_space(6.0);
        };
        let say = |ui: &mut egui::Ui, words: &str| {
            ui.add(egui::Label::new(RichText::new(words).size(13.0).color(p.text)).wrap());
            ui.add_space(6.0);
        };
        let aside = |ui: &mut egui::Ui, words: &str, color: Color32| {
            ui.add(egui::Label::new(RichText::new(words).size(12.0).color(color)).wrap());
            ui.add_space(6.0);
        };
        let spotify = !self.no_spotify;
        let coming = self.coming();
        ui.label(RichText::new(format!("{} OF {}", tour.at + 1, STEPS.len())).size(11.0).family(theme::bold()).color(p.accent));
        ui.add_space(6.0);
        // (The first and last steps say it their own way.)
        if (1..STEPS.len() - 1).contains(&tour.at) {
            title(ui, STEPS[tour.at].0);
        }
        match tour.at {
            0 => {
                title(ui, "Hi! What should noobify call you?");
                let mut name = tour.name.clone().unwrap_or_else(|| self.profile_name());
                let typed = ui.add(egui::TextEdit::singleline(&mut name).char_limit(40).hint_text("Your name").desired_width(f32::INFINITY).background_color(p.hover));
                if typed.changed() {
                    tour.name = Some(name);
                }
                if typed.lost_focus() {
                    self.keep_name(tour);
                }
                ui.add_space(10.0);
                let pictured = crate::profile::picture();
                ui.horizontal(|ui| {
                    let (mark, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
                    crate::views::face(ui, mark, &tour.name.clone().unwrap_or_else(|| self.profile_name()), pictured.as_ref());
                    ui.add_space(6.0);
                    if crate::views::chip(ui, if pictured.is_some() { "Change picture" } else { "Pick a picture" }, pictured.is_none()) {
                        self.pick_picture(ui.ctx(), true);
                    }
                    ui.label(RichText::new("or later, in Settings").size(12.0).color(p.dim));
                });
                ui.add_space(10.0);
                say(ui, "Your name and picture sit in the top-right corner, and are what friends see when you listen together.");
                if spotify && !matches!(coming, Coming::Here) {
                    aside(ui, "Meanwhile, your Spotify library is coming in.", p.dim);
                }
            }
            // Offline, nothing here needs the internet: the music on this computer.
            1 if !spotify && config::load().work_offline => {
                say(ui, &format!(concat!("Working offline, your library is the music on ", crate::os::this_pc!(), ". The folders you picked come into \u{201c}{}\u{201d}, and stay in step as files are added, changed or deleted."), crate::library::CATCH_ALL));
                say(ui, "Add or remove folders in Settings, or drop one on the window. Playlists you make here can hold any of it.");
                let reading = crate::folders::status();
                if reading.busy && reading.to_read > 0 {
                    aside(ui, &format!("Reading your music: {} of {} songs", crate::catalog::grouped(reading.read as u64), crate::catalog::grouped(reading.to_read as u64)), p.accent2);
                }
                self.library_away(ui, tour);
            }
            1 => {
                if spotify {
                    say(ui, concat!("Your liked songs and playlists come in from Spotify, in Spotify's order, and are kept on ", crate::os::this_pc!(), " so they open at once."));
                } else {
                    say(ui, "Without Spotify, your library is what you save and make here. Connect Spotify any time from the account menu to bring in your liked songs and playlists, in Spotify's order.");
                }
                say(ui, concat!("Playlists you make here mix songs from anywhere: YouTube, SoundCloud, Spotify, and files on ", crate::os::your_pc!(), ". Bring others in from Apple Music, CSV or M3U in Settings, under Library, or drop the file on the window."));
                match coming {
                    Coming::Songs(done, total) => aside(ui, &format!("Bringing in your library: {} of {} songs", crate::catalog::grouped(done as u64), crate::catalog::grouped(total as u64)), p.accent2),
                    Coming::Started => aside(ui, "Bringing in your library…", p.accent2),
                    Coming::Here if spotify => aside(ui, "Your library is in.", p.accent2),
                    Coming::Here => {}
                }
                self.library_away(ui, tour);
            }
            2 => {
                say(ui, "A song's heart saves it to Liked Songs. Right-click the heart for Save to, and tick every playlist it should be in. Right-click anything else, or use its ··· button, for all it can do.");
                say(ui, concat!("Download, on a playlist's page, keeps its songs on ", crate::os::this_pc!(), ": they play at once, and offline. Songs you like or save are kept the same way."));
            }
            3 => {
                say(ui, "Crates are scenes of lesser-known music to dig through, one at a time or in an endless shuffle of them all, for finds you won't hear anywhere else.");
                say(ui, &for_you_words(&tour.lit, crate::keys::keys(crate::keys::Act::Queue)));
            }
            RADIO => {
                say(ui, "Start a radio from anything: a song, an artist, an album, any playlist, or Liked Songs. It plays music like it, and keeps going as long as you listen.");
                say(ui, "To start one, right-click a song, artist, album or playlist and choose its radio. On an album or playlist page, it's also in the ··· menu.");
                #[cfg(feature = "e2e")]
                crate::e2e::shown("tour", &format!("radio {:?}{}{}", self.liked(), if tour.tried { " tried" } else { "" }, if crate::net::up() { "" } else { " try-greyed" }));
                match self.liked() {
                    Liked::Some if tour.tried => aside(ui, "Here it comes: songs like the ones you like, none you've liked already. Press play when it's ready, or carry on with the tour.", p.accent2),
                    Liked::Some => {
                        say(ui, "Try it on your liked songs, for a radio picked from your own music.");
                        // Greyed while offline, or working offline (`net::up()` is false
                        // for both): a radio is found online.
                        let online = crate::net::up();
                        let tried = ui.add_enabled_ui(online, |ui| crate::views::chip(ui, "Try it on your Liked Songs", true));
                        let tried = tried.response.on_disabled_hover_text("Radio needs the internet").enabled() && tried.inner;
                        // (A test's click, off-screen: taken only as the chip would be.)
                        #[cfg(feature = "e2e")]
                        let tried = tried || (online && crate::e2e::asked("tour").is_some_and(|w| w == "try"));
                        if tried
                            && let Some(radio) = crate::list_radio(crate::Kind::Liked, &crate::liked_card(), None)
                        {
                            // The tour stays on this step, undimmed, as the radio comes in
                            // behind it; Next goes on when they're ready.
                            self.open(ui.ctx(), crate::Nav::Radio(radio));
                            tour.tried = true;
                        }
                        ui.add_space(6.0);
                    }
                    Liked::Coming => aside(ui, "Your liked songs are still coming in. Once they're here, right-click Liked Songs for a radio made from them.", p.dim),
                    Liked::None => aside(ui, "Like a few songs first (click the heart next to one), and you can start a radio from your Liked Songs too.", p.dim),
                }
                self.library_away(ui, tour);
            }
            5 => {
                say(ui, &theme_words(crate::os::HERE));
                say(ui, "Any theme can be made yours in Settings, under Theme colors: your own accent, or every color picked.");
                say(ui, &now_playing_words(&tour.lit, crate::keys::keys(crate::keys::Act::NowPlaying)));
            }
            6 => {
                say(ui, audio_words(&tour.lit));
                say(ui, "Crossfade blends each song into the next. Its Auto (DJ) style matches the beat and picks each blend itself, and Flow shuffle then orders a shuffle by tempo and key. Both are in Settings, under Playback; a playlist's Mix button sets its own.");
            }
            7 => {
                say(ui, "Listen along with friends, in time, and share one queue: the party button in the player bar starts a listening party or joins a friend's. No accounts needed.");
                say(ui, "Reactions float up for everyone as you listen, and leaving a party shows its recap: who came, what played, and what was loved.");
                if crate::discord::available() {
                    let on = config::load().discord;
                    ui.horizontal(|ui| {
                        if crate::settings::switch(ui, on) {
                            config::update(|c| c.discord = !on);
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new("Show what you're playing on Discord").size(13.0).color(p.text));
                    });
                    ui.add_space(6.0);
                }
            }
            8 => {
                say(ui, concat!("Your listening stats are under your name: what you play most, and when. They're worked out here and stay on ", crate::os::this_pc!(), "."));
                say(ui, "Share my stats card, on that page, makes a picture of them to send to friends.");
            }
            9 => {
                // The keys as they are now: the listener's own, if they picked any.
                let cfg = config::load();
                use crate::keys::Anywhere::{Louder, Next, PlayPause, Prev, Quieter};
                let keys = [PlayPause, Prev, Next, Quieter, Louder].map(|act| cfg.anywhere_keys.combo(act).name());
                say(ui, "Wrong song, or a live or sped-up upload? Right-click it and choose \"Wrong version? Choose another\".");
                say(ui, "\"Not interested\", in the same menu, keeps a song, an artist or a crate out of what's suggested to you.");
                // (Only where they work: see `anywhere_words`.)
                say(ui, &anywhere_words(cfg.global_keys, if cfg.global_keys { crate::player::anywhere_note() } else { None }, &keys));
                say(ui, concat!(crate::keys::ctrl!("S"), " twice turns on smart shuffle: your list shuffled, with songs like it mixed in. ", crate::keys::ctrl!("/"), " shows every shortcut."));
            }
            _ => {
                match coming {
                    Coming::Here => {
                        title(ui, "All set");
                        say(ui, "Search for anything up top, or paste a link, and press play.");
                    }
                    Coming::Songs(done, total) => {
                        title(ui, "Nearly there");
                        say(ui, &format!("Still bringing in your library ({} of {}): first plays may take a moment.", crate::catalog::grouped(done as u64), crate::catalog::grouped(total as u64)));
                    }
                    Coming::Started => {
                        title(ui, "Nearly there");
                        say(ui, "Still bringing in your library: first plays may take a moment.");
                    }
                }
                aside(ui, "Take the tour again any time from the account menu or Settings.", p.dim);
            }
        }
        ui.add_space(8.0);
        let mut moved = None;
        let last = tour.at + 1 == STEPS.len();
        ui.horizontal(|ui| {
            if !last && ui.add(egui::Label::new(RichText::new("Skip tour").size(12.5).color(p.dim)).sense(egui::Sense::click()).selectable(false)).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Esc").clicked() {
                moved = Some(Move::Skip);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = |words: &str, fill: Color32, ink: Color32| egui::Button::new(RichText::new(words).size(13.5).color(ink)).fill(fill).corner_radius(8.0).min_size(vec2(84.0, 30.0));
                if ui.add(button(if last { "Start listening" } else { "Next" }, p.accent, p.on_accent())).clicked() {
                    moved = Some(Move::Next);
                }
                if tour.at > 0 && ui.add(button("Back", p.hover, p.text)).clicked() {
                    moved = Some(Move::Back);
                }
            });
        });
        moved
    }
}

/// Dims the window but for `holes`, which have round corners and a soft ring of the
/// accent. Under every window and menu (they stay as they are), over the views.
fn dim(ctx: &egui::Context, room: Rect, holes: &[Rect]) {
    // A layer of its own among the views' (the background), drawn after theirs.
    let painter = ctx.layer_painter(LayerId::new(Order::Background, Id::unique("tour-dim")));
    let shade = Color32::from_black_alpha(150);
    let mut mesh = egui::Mesh::default();
    // The window cut into cells along every hole's edges: each cell outside them all
    // is shaded.
    let cuts = |pick: fn(&Rect) -> [f32; 2], ends: [f32; 2]| {
        let mut at: Vec<f32> = holes.iter().flat_map(|h| pick(h)).map(|v| v.clamp(ends[0], ends[1])).chain(ends).collect();
        at.sort_by(f32::total_cmp);
        at.dedup();
        at
    };
    let xs = cuts(|h| [h.left(), h.right()], [room.left(), room.right()]);
    let ys = cuts(|h| [h.top(), h.bottom()], [room.top(), room.bottom()]);
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            let cell = Rect::from_min_max(pos2(x[0], y[0]), pos2(x[1], y[1]));
            if !holes.iter().any(|h| h.contains(cell.center())) {
                mesh.add_colored_rect(cell, shade);
            }
        }
    }
    // Each hole's corners shaded out to its rounding, as fans from the corner.
    use std::f32::consts::{FRAC_PI_2, PI};
    for h in holes {
        let r = ROUND.min(h.width() / 2.0).min(h.height() / 2.0);
        let corners = [(h.left_top(), pos2(h.left() + r, h.top() + r), PI), (h.right_top(), pos2(h.right() - r, h.top() + r), PI + FRAC_PI_2), (h.right_bottom(), pos2(h.right() - r, h.bottom() - r), 0.0), (h.left_bottom(), pos2(h.left() + r, h.bottom() - r), FRAC_PI_2)];
        for (corner, centre, from) in corners {
            let first = mesh.vertices.len() as u32;
            mesh.colored_vertex(corner, shade);
            const STEPS: u32 = 8;
            for i in 0..=STEPS {
                let a = from + FRAC_PI_2 * i as f32 / STEPS as f32;
                mesh.colored_vertex(centre + r * vec2(a.cos(), a.sin()), shade);
            }
            for i in 0..STEPS {
                mesh.add_triangle(first, first + 1 + i, first + 2 + i);
            }
        }
    }
    painter.add(mesh);
    let accent = pal().accent;
    for h in holes {
        for (out, alpha) in [(6.0, 0.08), (3.0, 0.18), (0.0, 0.9)] {
            painter.rect_stroke(h.expand(out), ROUND + out, Stroke::new(if out == 0.0 { 1.5 } else { 3.0 }, accent.gamma_multiply(alpha)), egui::StrokeKind::Outside);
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
        let mut t = Tour::wanted(true, Some(RADIO + 1), false).unwrap();
        assert_eq!(STEPS[t.at].0, "Radio");
        t.tried = true;
        assert!(t.take(Move::Next));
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
        // A wide window with the queue open: Crates' tab and For You's.
        assert_eq!(names(lit(step("Finding music"), on_screen(&["dig", "for-you", "queue-button"]))), ["dig", "for-you"]);
        // The queue closed, or the window under 1000 wide (the panel is then a drawer,
        // shut): no For You tab, so the Queue button that opens it is lit instead.
        assert_eq!(names(lit(step("Finding music"), on_screen(&["dig", "queue-button"]))), ["dig", "queue-button"]);
        // Neither (nothing playing, no bar): Crates alone, and the words give the key.
        assert_eq!(names(lit(step("Finding music"), on_screen(&["dig"]))), ["dig"]);
        // The library shown, folded or open; put away, its button; neither, nothing.
        for name in ["Your music", "Radio"] {
            assert_eq!(names(lit(step(name), on_screen(&["library", "library-button"]))), ["library"]);
            assert_eq!(names(lit(step(name), on_screen(&["library-button"]))), ["library-button"]);
            assert!(lit(step(name), on_screen(&[])).is_empty());
        }
        // Where each is, is where it was marked.
        let found = lit(step("Make it yours"), on_screen(&["now-playing", "theme"]));
        assert_eq!(found, [("theme", at(100.0)), ("now-playing", at(0.0))]);
        // Nothing on screen: nothing lit on any step, and the card goes to the middle.
        for (name, wants) in STEPS {
            assert!(lit(wants, |_| None).is_empty(), "{name}");
        }
        let room = Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 680.0));
        assert_eq!(place(vec2(360.0, 220.0), room, lit(step("Radio"), |_| None).first().map(|l| l.1)), pos2(332.0, 230.0));
        // Every part a step names is one the views mark, and every stand-in follows
        // the part it stands in for.
        let views = include_str!("views.rs").replace("\r\n", "\n");
        for (name, wants) in STEPS {
            for among in wants {
                assert!(!among.is_empty(), "{name}");
                for part in *among {
                    assert!(views.contains(&format!("crate::tour::mark(ui, \"{part}\", ")), "{name}: nothing marks \u{201c}{part}\u{201d}");
                }
            }
        }
        assert_eq!(step("Finding music")[1], ["for-you", "queue-button"]);
        assert_eq!(step("Your music")[0], ["library", "library-button"]);
    }

    /// The words go by what is lit, and promise only what this system does.
    #[test]
    fn the_words_point_at_what_is_lit_and_promise_only_what_is_so() {
        use crate::os::Os;
        // For You: beside the queue, behind the lit Queue button, or behind its key.
        assert!(for_you_words(&["dig", "for-you"], "Q").contains("open For You beside the queue"));
        let closed = for_you_words(&["dig", "queue-button"], "Q");
        assert!(closed.contains("open the queue with the lit button and choose For You") && !closed.contains("beside the queue"), "{closed}");
        let neither = for_you_words(&["dig"], "Q");
        assert!(neither.contains("press Q for the queue and choose For You") && !neither.contains("lit"), "{neither}");
        // Only Windows' Desktop follows the wallpaper.
        assert!(theme_words(Os::Windows).contains("Desktop takes its colors from your wallpaper."));
        for os in [Os::Mac, Os::Linux] {
            let said = theme_words(os);
            assert!(!said.contains("wallpaper") && !said.contains("Desktop") && said.contains("Dusk, Sakura, Moss and Nord are moods"), "{said}");
        }
        // Now Playing: its button where it is lit, its key either way; never "Lyrics
        // opens", which names a label a narrow bar doesn't show.
        let lit_up = now_playing_words(&["theme", "now-playing"], "N");
        assert!(lit_up.starts_with("The lit button in the player bar, or N, opens Now Playing"), "{lit_up}");
        let unlit = now_playing_words(&["theme"], "N");
        assert!(unlit.starts_with("N, or the note button in the player bar, opens Now Playing") && !unlit.contains("lit"), "{unlit}");
        assert_eq!(crate::keys::keys(crate::keys::Act::NowPlaying), "N");
        assert_eq!(crate::keys::keys(crate::keys::Act::Queue), "Q");
        assert!(audio_words(&["audio"]).starts_with("The lit button beside the volume is Audio"));
        assert!(!audio_words(&[]).contains("lit"));
        // Keys that work from any app: told only where they work.
        let keys = ["Ctrl+Alt+Space", "Ctrl+Alt+←", "Ctrl+Alt+→", "Ctrl+Alt+↓", "Ctrl+Alt+↑"].map(String::from);
        let works = anywhere_words(true, None, &keys);
        assert!(works.starts_with("From any app: Ctrl+Alt+Space plays or pauses"), "{works}");
        let wayland = "On Wayland these only work while an X11 app is in front. The media keys work everywhere.";
        let partly = anywhere_words(true, Some(wayland), &keys);
        assert!(partly.ends_with(wayland) && !partly.contains("From any app:") && !partly.contains("Ctrl+Alt+Space"), "{partly}");
        let off = anywhere_words(false, Some(wayland), &keys);
        assert!(off.starts_with("Keys that work from any app are off") && !off.contains("Wayland"), "{off}");
        // The card asks whether they work here before telling of them.
        let code = include_str!("tour.rs").replace("\r\n", "\n");
        let code = &code[..code.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("anywhere_words(cfg.global_keys, if cfg.global_keys { crate::player::anywhere_note() } else { None }, &keys)"));
        assert!(code.contains("theme_words(crate::os::HERE)"));
        assert!(!code.contains("Lyrics opens Now Playing"));
    }

    /// The tour tells of what 0.5.5 ships, in the words the window uses for it.
    #[test]
    fn the_tour_covers_what_ships() {
        let names: Vec<&str> = STEPS.iter().map(|s| s.0).collect();
        assert_eq!(names, ["You", "Your music", "Save and keep", "Finding music", "Radio", "Make it yours", "Sound", "Together", "Stats", "Good to know", "Ready"]);
        // (A test run asks for the radio step as the fifth.)
        assert_eq!(STEPS[RADIO].0, "Radio");
        assert_eq!(RADIO + 1, 5);
        let code = include_str!("tour.rs").replace("\r\n", "\n");
        let code = &code[..code.find("#[cfg(test)]").unwrap()];
        for told in [
            "Crates are scenes",
            "Auto (DJ)",
            "Crossfade blends",
            "Flow shuffle",
            "Right-click the heart for Save to",
            "its ··· button",
            "Download, on a playlist's page",
            "Apple Music, CSV or M3U",
            "the equalizer",
            "opens Now Playing",
            "under Theme colors",
            "are moods",
            "Share my stats card",
            "Reactions float up",
            "its recap",
        ] {
            assert!(code.contains(told), "the tour no longer tells of \u{201c}{told}\u{201d}");
        }
        // Where it sends people is where those things are.
        assert_eq!(crate::dig::PLACE, "Crates");
        let settings = include_str!("settings.rs").replace("\r\n", "\n");
        for row in ["e(Row::Import, Tab::Library, \"Import\"", "e(Row::ThemeColors, Tab::Appearance, \"Theme colors\"", "e(Row::Crossfade, Tab::Playback, \"Crossfade\"", "e(Row::FlowShuffle, Tab::Playback, \"Flow shuffle\""] {
            assert!(settings.contains(row), "{row}");
        }
        let views = include_str!("views.rs").replace("\r\n", "\n");
        for there in ["\"Take the tour\"", "\"Connect Spotify\"", "\"Audio: equalizer, output device and delay\""] {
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
        assert_eq!(Tour::wanted(true, Some(5), true).map(|t| t.at), Some(4));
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
}
