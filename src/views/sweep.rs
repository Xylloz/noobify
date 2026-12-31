//! The whole app, drawn with no window at every size: what a narrower or lower window
//! does to the player bar, the top bar and a page's header.
//!
//! Each case runs in a copy of the tests' own program (the app's switches are read
//! once for a process: `args::TEST_ARGS`), off-screen, sealed from the internet and silent. Every
//! size is drawn from a wider window's, as a hand on the window's edge does it, and
//! what `fluid::note` was told is looked at: nothing that went comes back, nothing is
//! over anything else, off its place, or too small to hit, and the page never needs
//! scrolling sideways.

use crate::fluid::{Noted, Shown};
use crate::api::Track;
use crate::{App, Locked as _, Nav, config, theme};
use eframe::{App as _, egui};
use egui::{Rect, Vec2, pos2, vec2};
use std::collections::BTreeMap;

/// Which case a copy of the tests is to draw.
const CASE: &str = "NOOBIFY_SWEEP_CASE";

/// Wide enough to hit: 24 by 24 at least (WCAG 2.5.8). What isn't hit isn't asked.
const HIT: f32 = 24.0;
const NOT_HIT: &[&str] = &["bar-title", "bar-cover", "bar-note", "bar-seek", "bar-volume", "bar-react", "head-cover", "tool-count", "top-logo", "top-name", "top-notice"];

/// There at every size, whatever gives way: a song can be played, stopped and passed
/// over, anything looked for, the library reached, and the window put away and closed.
const ALWAYS: &[&str] = &["bar-cover", "bar-title", "bar-seek", "bar-transport", "top-library", "top-places", "top-search", "top-account", "top-minimize", "top-close"];

struct Sweep {
    ctx: egui::Context,
    app: App,
    frame: eframe::Frame,
    time: f64,
    /// How long a frame is.
    step: f64,
    faults: Vec<String>,
    /// The page is a list of songs, with a header of its own.
    listed: bool,
    /// Let go of over the window in the next frame.
    dropped: Vec<std::path::PathBuf>,
    /// The window is the one in front.
    focused: bool,
    /// Done with the mouse and the keys in the next frame.
    events: Vec<egui::Event>,
    /// What the last frame drew, the pointer it asked for, and what it asked of the window.
    shapes: Vec<egui::epaint::ClippedShape>,
    cursor: egui::CursorIcon,
    asked: Vec<egui::ViewportCommand>,
    /// How many addresses were asked to be opened.
    opened: usize,
}

/// Letters drawn (see `Sweep::inks`).
struct Ink {
    text: String,
    clip: Rect,
    at: Vec<(egui::Pos2, f32)>,
}

impl Ink {
    /// The strongest of it that is seen at all.
    fn most(&self) -> f32 {
        self.at.iter().filter(|(at, _)| self.clip.contains(*at)).map(|(_, a)| *a).fold(0.0, f32::max)
    }
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("only its path is asked for".into())
    }
}

impl Sweep {
    fn new() -> Sweep {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let app = App::new(&cc);
        Sweep { ctx, app, frame: eframe::Frame::_new_kittest(), time: 1.0, step: 0.25, faults: Vec::new(), listed: false, dropped: Vec::new(), focused: true, events: Vec::new(), shapes: Vec::new(), cursor: Default::default(), asked: Vec::new(), opened: 0 }
    }

    /// One frame of a window `size` in points.
    fn draw(&mut self, size: Vec2) {
        self.time += self.step;
        let screen = Rect::from_min_size(pos2(0.0, 0.0), size);
        let mut raw = egui::RawInput { screen_rect: Some(screen), time: Some(self.time), focused: self.focused, events: std::mem::take(&mut self.events), ..Default::default() };
        raw.dropped_files = self.dropped.drain(..).map(|p| std::sync::Arc::new(Dropped(p)) as egui::DroppedFileHandle).collect();
        let view = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
        (view.inner_rect, view.outer_rect, view.native_pixels_per_point) = (Some(screen), Some(screen), Some(1.0));
        let (app, frame) = (&mut self.app, &mut self.frame);
        app.raw_input_hook(&self.ctx, &mut raw);
        let mut out = self.ctx.run_ui(raw, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
        self.opened += out.platform_output.commands.iter().filter(|c| matches!(c, egui::OutputCommand::OpenUrl(_))).count();
        self.shapes = out.shapes;
        self.cursor = out.platform_output.cursor_icon;
        self.asked = out.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
    }

    /// The button pressed or let go of at `at`, the pointer there already.
    fn button(&mut self, size: Vec2, at: egui::Pos2, pressed: bool) {
        self.events = vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }];
        self.draw(size);
    }

    fn point(&mut self, size: Vec2, at: egui::Pos2) {
        self.events = vec![egui::Event::PointerMoved(at)];
        self.draw(size);
    }

    /// How wide the panel at one of the window's sides was drawn, by its own tile.
    fn panel_w(&self, size: Vec2, left: bool) -> f32 {
        let gap = theme::GAP as f32 / 2.0;
        let tiles = self.shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { Some(r) } else { None }).filter(|r| r.fill == theme::tile_fill(&super::pal()) && r.rect.height() > 300.0);
        tiles.map(|r| r.rect.expand(gap)).find(|r| if left { r.left().abs() < 6.0 } else { (r.right() - size.x).abs() < 6.0 }).map_or(0.0, |r| r.width())
    }

    /// Where the last frame drew something `wide` by `high` whose middle is between `x`s.
    fn sized(&self, wide: f32, high: f32, x: std::ops::Range<f32>) -> Vec<Rect> {
        let mut found: Vec<Rect> = self.shapes.iter().map(|c| match &c.shape { egui::Shape::Rect(r) => r.rect, other => other.visual_bounding_rect() }).filter(|r| (r.width() - wide).abs() < 0.6 && (r.height() - high).abs() < 0.6 && x.contains(&r.center().x)).collect();
        found.sort_by(|a, b| a.top().total_cmp(&b.top()));
        found.dedup_by(|a, b| (a.top() - b.top()).abs() < 0.6);
        found
    }

    /// Every box the last frame drew, those within others too.
    fn boxes(&self) -> Vec<egui::epaint::RectShape> {
        fn of(shape: &egui::Shape, to: &mut Vec<egui::epaint::RectShape>) {
            match shape {
                egui::Shape::Rect(r) => to.push(r.clone()),
                egui::Shape::Vec(all) => all.iter().for_each(|s| of(s, to)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        self.shapes.iter().for_each(|c| of(&c.shape, &mut all));
        all
    }

    /// The first place from the top at `x` that says something beginning with `what`.
    fn says_at(&mut self, size: Vec2, x: f32, what: &str) -> egui::Pos2 {
        let at = (12..80).map(|n| pos2(x, n as f32 * 8.0)).find(|at| {
            self.point(size, *at);
            self.settle(size);
            self.words().iter().any(|t| t.text.starts_with(what) && (t.rect.center().y - at.y).abs() < 24.0 && (44.0..300.0).contains(&(t.rect.center().x - at.x).abs()))
        });
        at.unwrap_or_else(|| panic!("nothing at {x} says {what}"))
    }

    /// The words the last frame drew, and where.
    fn words(&self) -> Vec<crate::poster::guard::Text> {
        crate::poster::guard::texts(&self.shapes)
    }

    /// How many lines the last frame drew say `what`.
    fn says(&self, what: &str) -> usize {
        self.words().iter().filter(|t| t.text.contains(what)).count()
    }

    /// Everything lettered with its middle between `x`s, and how strong the ink of each
    /// letter's corners is: where, and out of 255.
    fn inks(&self, x: std::ops::Range<f32>) -> Vec<Ink> {
        self.shapes.iter().filter_map(|c| {
            let egui::Shape::Text(t) = &c.shape else { return None };
            if !x.contains(&t.visual_bounding_rect().intersect(c.clip_rect).center().x) || t.galley.text().trim().is_empty() {
                return None;
            }
            let at = t.galley.rows.iter().flat_map(|row| {
                let from = t.pos + row.pos.to_vec2();
                row.row.visuals.mesh.vertices.iter().map(move |v| {
                    let color = t.override_text_color.unwrap_or(if v.color == egui::Color32::PLACEHOLDER { t.fallback_color } else { v.color });
                    (from + v.pos.to_vec2(), color.a() as f32 * t.opacity_factor)
                })
            }).collect();
            Some(Ink { text: t.galley.text().to_owned(), clip: c.clip_rect, at })
        }).collect()
    }

    /// Draws the window until it stands still.
    fn settle(&mut self, size: Vec2) {
        for _ in 0..6 {
            self.draw(size);
        }
    }

    /// Presses `key` with Ctrl, and gives where the box typed in is after it.
    fn ctrl(&mut self, size: Vec2, key: egui::Key) -> Option<Rect> {
        self.ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
        self.draw(size);
        let modifiers = egui::Modifiers::COMMAND;
        self.events = vec![egui::Event::ModifiersChanged(modifiers), egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }];
        self.draw(size);
        self.events = vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)];
        self.draw(size);
        let focused = self.ctx.memory(|m| m.focused())?;
        self.ctx.read_response(focused).map(|r| r.rect)
    }

    fn key(&mut self, size: Vec2, key: egui::Key) {
        let press = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        self.events = vec![press(true), press(false)];
        self.draw(size);
    }

    /// Where the last frame drew just these words.
    fn word(&self, words: &str) -> Option<Rect> {
        self.words().into_iter().find(|t| t.text == words).map(|t| t.rect)
    }

    /// Draws the first screen until its card is in its place and all there: that takes real time.
    fn rest(&mut self, size: Vec2) {
        self.settle(size);
        std::thread::sleep(std::time::Duration::from_millis(260));
        self.settle(size);
    }

    fn click(&mut self, size: Vec2, at: egui::Pos2) {
        let button = |pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
            self.events = vec![event];
            self.draw(size);
        }
    }

    fn noted(&self) -> Vec<(&'static str, Shown, Rect, Rect)> {
        self.ctx.data(|d| d.get_temp::<Noted>(egui::Id::unique("fluid-notes"))).map(|n| n.1).unwrap_or_default()
    }

    /// Draws the window at `size` until it stands still, and checks it.
    fn at(&mut self, size: Vec2, case: &str) -> BTreeMap<&'static str, (Shown, Rect)> {
        // (A panel that goes is gone the frame after; what is measured by the last
        // frame is right the one after that. One that slides is at its place by then:
        // a frame is a quarter of a second here.)
        for _ in 0..3 {
            self.draw(size);
        }
        let notes = self.noted();
        let at = format!("{case} {}x{}", size.x, size.y);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), size);
        if notes.is_empty() {
            self.faults.push(format!("{at}: nothing was drawn"));
        }
        for (i, (name, _, rect, clip)) in notes.iter().enumerate() {
            if !screen.expand(0.5).contains_rect(*rect) && !(name.starts_with("head-") || name.starts_with("tool-")) {
                self.faults.push(format!("{at}: {name} is off the window: {rect:?}"));
            }
            // (A page scrolls up and down, so only sideways for what is on it.)
            if rect.left() < clip.left() - 0.5 || rect.right() > clip.right() + 0.5 {
                self.faults.push(format!("{at}: {name} is cut: {rect:?} in {clip:?}"));
            }
            if !NOT_HIT.contains(name) && (rect.width() < HIT - 0.5 || rect.height() < HIT - 0.5) {
                self.faults.push(format!("{at}: {name} is hard to hit: {:?}", rect.size()));
            }
            for (other, _, that, _) in &notes[..i] {
                let over = rect.shrink(0.75).intersect(that.shrink(0.75));
                if over.width() > 0.0 && over.height() > 0.0 {
                    self.faults.push(format!("{at}: {name} is over {other}: {rect:?} {that:?}"));
                }
            }
        }
        for (name, least) in [("bar-title", 60.0), ("bar-seek", 100.0)] {
            match notes.iter().find(|n| n.0 == name) {
                Some(n) if n.2.width() >= least => {}
                found => self.faults.push(format!("{at}: {name} has too little room: {:?}", found.map(|n| n.2))),
            }
        }
        // What is always there, is; and what gave way has its ⋯ to be in.
        let there = |name: &str| notes.iter().any(|n| n.0 == name);
        for name in ALWAYS.iter().copied().filter(|n| !there(n)) {
            self.faults.push(format!("{at}: {name} isn't there"));
        }
        if !there("bar-mini") && !there("bar-more") {
            self.faults.push(format!("{at}: the bar has no menu"));
        }
        if self.listed {
            let play = there("head-play");
            if play == self.app.page.tracks.is_empty() {
                self.faults.push(format!("{at}: head-play {}", if play { "is there with nothing to play" } else { "isn't there" }));
            }
            if play && !there("head-more") && !["head-shuffle", "head-download"].iter().all(|n| there(n)) {
                self.faults.push(format!("{at}: the header has no menu"));
            }
        }
        // A header's buttons are one row.
        let buttons = || notes.iter().filter(|n| n.0.starts_with("head-") && n.0 != "head-cover");
        if let Some(first) = buttons().next()
            && let Some(off) = buttons().find(|n| (n.2.center().y - first.2.center().y).abs() > 8.0)
        {
            self.faults.push(format!("{at}: {} is on another row than {}", off.0, first.0));
        }
        // A box to type in has room for its own word, or is its glass alone; and the search
        // is over the player's own middle where nothing either side is near it.
        for (name, shown, rect, _) in &notes {
            let least = match *name { "top-search" if *shown != Shown::Menu => 130.0, "tool-filter" => 103.0, _ => 0.0 };
            if rect.width() < least {
                self.faults.push(format!("{at}: {name} cuts its own word: {}", rect.width()));
            }
            if *name == "top-search" && size.x >= 1900.0 && (rect.center().x - size.x / 2.0).abs() > 1.5 {
                self.faults.push(format!("{at}: {name} is off the middle: {}", rect.center().x));
            }
        }
        // The page is never wider than its place.
        if let Some((content, inner)) = self.page_w() && content > inner + 0.5 {
            self.faults.push(format!("{at}: the page is {content} wide in {inner}"));
        }
        notes.into_iter().map(|(name, shown, rect, _)| (name, (shown, rect))).collect()
    }

    /// How wide what the page lists is, and the place it has.
    fn page_w(&self) -> Option<(f32, f32)> {
        let scroll = &self.app.page_scroll;
        (scroll.view.is_finite() && scroll.view.width() > 0.0).then(|| (scroll.content.width(), scroll.view.width()))
    }

    /// From `sizes`' first, each narrower (or lower) than the one before: what is shown
    /// only ever goes on along its order, what went stays gone, and nothing moves one
    /// way and then back.
    fn shrinking(&mut self, sizes: impl Iterator<Item = Vec2>, case: &str) -> usize {
        let mut was: Option<BTreeMap<&'static str, (Shown, Rect)>> = None;
        // Each thing's last move in its own bar: from its right edge, and up or down.
        let mut moved: BTreeMap<(&'static str, &'static str), f32> = BTreeMap::new();
        let mut steps = 0;
        let mut last = Vec2::ZERO;
        for size in sizes {
            let now = self.at(size, case);
            let at = format!("{case} {}x{}", size.x, size.y);
            for (name, (shown, rect)) in &now {
                let Some(was) = &was else { break };
                // (The ⋯ comes as the first thing goes into it, a rail as its panel folds.)
                let Some((before, r)) = was.get(name) else {
                    if !["bar-more", "head-more"].contains(name) && !(*name == "side-rail" && was.contains_key("side-open")) {
                        self.faults.push(format!("{at}: {name} came back"));
                    }
                    continue;
                };
                if shown < before {
                    self.faults.push(format!("{at}: {name} came back: {before:?} then {shown:?}"));
                }
                // (A song's title and its seek bar have what the rest leaves: they give
                // and take as things fold, and are never gone.)
                if !["bar-title", "bar-seek", "bar-cover"].contains(name) && rect.width() > r.width() + 1.5 {
                    self.faults.push(format!("{at}: {name} got wider: {} then {}", r.width(), rect.width()));
                }
                if !name.starts_with("bar-") && !name.starts_with("top-") {
                    continue;
                }
                let from = |r: &Rect, size: Vec2| [("across", size.x - r.right()), ("up", if name.starts_with("bar-") { size.y - r.center().y } else { r.center().y })];
                for ((way, a), (_, b)) in from(r, last).into_iter().zip(from(rect, size)) {
                    // (Across, only what stands at the right end: the rest goes by the
                    // left edge or the middle.)
                    let right = ["bar-queue", "bar-lyrics", "bar-party", "bar-audio", "bar-mute", "bar-volume", "top-account", "top-theme", "top-pin"].contains(name);
                    let by = b - a;
                    if by.abs() < 2.0 || way == "across" && !right {
                        continue;
                    }
                    if let Some(then) = moved.insert((name, way), by) && then * by < 0.0 {
                        self.faults.push(format!("{at}: {name} moved {way} by {by} after {then}"));
                    }
                }
            }
            was = Some(now);
            last = size;
            steps += 1;
        }
        steps
    }

    /// The open page's list as `songs`, under `title`.
    fn list(&mut self, title: &str, songs: Vec<Track>) {
        self.app.page.title = title.to_owned();
        self.app.page.tracks = songs;
        self.listed = true;
    }
}

/// Names that are hard on a layout: very long, without a space to break at, in other
/// scripts, from right to left, and marks stacked on letters.
const NAMES: [&str; 8] = [
    "The Longest Song Title Anyone Ever Gave a Song, With a Subtitle, a Featured Guest and a Remaster (2011 Remastered Deluxe Edition)",
    "Donaudampfschifffahrtselektrizit\u{e4}tenhauptbetriebswerkbauunterbeamtengesellschaft",
    "\u{591c}\u{306b}\u{99c6}\u{3051}\u{308b}\u{6771}\u{4eac}\u{30ca}\u{30a4}\u{30c8}\u{30c9}\u{30e9}\u{30a4}\u{30d6}\u{306e}\u{9577}\u{3044}\u{9577}\u{3044}\u{984c}\u{540d}",
    "\u{648}\u{631}\u{62f}\u{629} \u{627}\u{644}\u{635}\u{62d}\u{631}\u{627}\u{621} \u{641}\u{64a} \u{644}\u{64a}\u{644}\u{629} \u{637}\u{648}\u{64a}\u{644}\u{629} \u{62c}\u{62f}\u{627}",
    "\u{5e9}\u{5d9}\u{5e8} \u{5dc}\u{5dc}\u{5d0} \u{5e9}\u{5dd} \u{5e9}\u{5dc} \u{5d4}\u{5dc}\u{5d9}\u{5dc}\u{5d4} \u{5d4}\u{5d0}\u{5e8}\u{5d5}\u{5da}",
    "\u{41f}\u{440}\u{43e}\u{449}\u{430}\u{43b}\u{44c}\u{43d}\u{430}\u{44f} \u{43f}\u{435}\u{441}\u{43d}\u{44f} \u{43e} \u{434}\u{43e}\u{43b}\u{433}\u{43e}\u{439} \u{434}\u{43e}\u{440}\u{43e}\u{433}\u{435}",
    "Z\u{361}a\u{338}l\u{334}g\u{335}o\u{336} \u{1f3b6}\u{1f30a}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
    "X",
];

fn songs(n: usize) -> Vec<Track> {
    (0..n)
        .map(|i| Track {
            uri: format!("{}{i}", ["spotify:track:sweep", "youtube:sweep", "soundcloud:sweep"][i % 3]),
            name: NAMES[i % NAMES.len()].into(),
            artists: NAMES[(i + 3) % NAMES.len()].into(),
            album: NAMES[(i + 5) % NAMES.len()].into(),
            duration_ms: 3_599_000,
            added_at: 1_700_000_000 + i as u64 * 86_400,
            ..Default::default()
        })
        .collect()
}

/// `from` down to `to`, `step` apart, both ends in it.
fn down(from: u32, to: u32, step: u32) -> impl Iterator<Item = f32> {
    (0..=(from - to) / step).map(move |i| (from - i * step) as f32).chain(std::iter::once(to as f32))
}

/// The sizes the pictures are made at.
const SHEET: [(f32, f32); 8] = [(390.0, 844.0), (640.0, 900.0), (900.0, 520.0), (1024.0, 768.0), (1280.0, 720.0), (1440.0, 900.0), (1920.0, 1080.0), (2560.0, 1440.0)];

/// Draws one case; what is wrong with it.
fn drawn(case: &str) -> (usize, Vec<String>) {
    if let Some(what) = case.strip_prefix("does-") {
        does(what);
        // (`one_case` wants to hear that something was drawn.)
        return (11, Vec::new());
    }
    let mut s = Sweep::new();
    let (what, part) = case.split_once(':').unwrap_or((case, ""));
    let part: u32 = part.parse().unwrap_or(0);
    for _ in 0..6 {
        s.draw(vec2(2560.0, 900.0));
    }
    let widths = |step: u32| down(2560, 360, step);
    let mut steps = 0;
    match what {
        // A long list by a long name, 2 points at a time, a quarter of the way each:
        // (each starts a little wider than where the one before ended).
        "names" => {
            s.list(NAMES[0], songs(3000));
            let (from, to) = [(2560, 1560), (1600, 1160), (1200, 760), (800, 360)][part as usize];
            steps += s.shrinking(down(from, to, 2).map(|w| vec2(w, 800.0)), case);
        }
        // Every script as the title, and the song playing by it.
        "scripts" => {
            let name = NAMES[part as usize];
            let mut all = songs(20);
            all.rotate_left(part as usize);
            s.list(name, all.clone());
            if let Some(p) = &s.app.player {
                p.play_tracks(all, 0);
            }
            s.app.user = name.into();
            steps += s.shrinking(widths(20).map(|w| vec2(w, 800.0)), case);
        }
        // Lower and lower, at a width of its own.
        "low" => {
            s.list(NAMES[2], songs(100));
            for w in [360.0, 520.0, 640.0, 760.0, 900.0, 1014.0, 1254.0, 1440.0, 1920.0, 2560.0].into_iter().skip(part as usize).step_by(2) {
                steps += s.shrinking(down(1440, 480, 16).map(|h| vec2(w, h)), case);
            }
        }
        "empty" => {
            s.list(NAMES[0], Vec::new());
            steps += s.shrinking(widths(12).map(|w| vec2(w, 600.0)), case);
        }
        "endless" => {
            s.list("Everything", songs(20_000));
            steps += s.shrinking(widths(40).map(|w| vec2(w, 480.0)), case);
        }
        // (Run with `--pixels 1.5`: everything half as large again.)
        "large" => {
            s.list(NAMES[1], songs(40));
            steps += s.shrinking(widths(10).map(|w| vec2(w, 600.0)), case);
        }
        // In a party, hosted here or a friend's; with the queue or without; its library
        // folded; YouTube limiting; the switches said which.
        "switched" => {
            s.listed = true;
            steps += s.shrinking(widths(10).map(|w| vec2(w, 700.0)), case);
        }
        "themes" => {
            for theme in theme::LISTED.into_iter().skip(part as usize).step_by(3) {
                let ctx = s.ctx.clone();
                s.app.set_theme(&ctx, theme);
                s.list(NAMES[0], songs(40));
                for (w, h) in SHEET {
                    s.at(vec2(w, h), &format!("theme {theme}"));
                    steps += 1;
                }
                steps += s.shrinking(widths(50).map(|w| vec2(w, 720.0)), &format!("theme {theme}"));
            }
        }
        // Every other page, for its bars, and for never needing to scroll sideways.
        // ("rail": beside the side panel folded to its covers; "hidden": with it put away.)
        "pages" | "rail" | "hidden" => {
            match what {
                "rail" => s.app.put_side(crate::fluid::Side::Minimized),
                "hidden" => s.app.put_side(crate::fluid::Side::Hidden),
                _ => {}
            }
            let ctx = s.ctx.clone();
            let pages = [Nav::Home, Nav::Liked, Nav::Settings, Nav::Stats, Nav::NowPlaying, Nav::Album("demo".into()), Nav::artist(App::demo_cards("Artist").remove(0)), Nav::YouTube("crates:".into()), Nav::YouTube("crates:dig".into()), Nav::Search("night".into())];
            for (n, nav) in pages.into_iter().enumerate().skip(part as usize).step_by(3) {
                // (Liked Songs, an album, an artist: each a list with a header.)
                s.listed = [1, 5, 6].contains(&n);
                s.app.open(&ctx, nav);
                // (High enough for a header at its largest.)
                steps += s.shrinking(widths(40).map(|w| vec2(w, 900.0)), &format!("page {n} {}", s.app.page.label));
            }
        }
        // A playlist file let go of over the window: one on another computer is not looked
        // into. (The same file by a path as Windows and Unix have one for both.)
        "drop" => {
            let dir = crate::store::test_run().join("dropped");
            std::fs::create_dir_all(&dir).unwrap();
            let here = dir.join("x.noobify");
            std::fs::write(&here, b"\x8aNBFY\r\n\x1a").unwrap();
            let there = format!("{}{}", if cfg!(windows) { "\\\\?\\" } else { "/" }, here.display());
            assert!(crate::bundle::is_one(there.as_ref()), "{there} leads to the same file");
            for (path, opens) in [(there.into(), false), (here, true)] {
                s.app.toast = None;
                s.dropped.push(path);
                s.draw(vec2(1280.0, 720.0));
                let said = s.app.toast.as_ref().is_some_and(|(_, said)| said == crate::link::COPY_FIRST);
                if matches!(s.app.parcel, super::parcel::Parcel::None) == opens || said == opens {
                    s.faults.push(format!("drop: opened where it must not be, or not where it must: {opens}"));
                }
            }
            steps = 11;
        }
        // The song playing has its cover behind the window and its accents; the queue
        // cleared, both are gone, and the next song has its own again.
        "idle" => {
            let song = songs(1).remove(0);
            let look = |s: &mut Sweep, on: bool, when: &str| {
                s.draw(vec2(1280.0, 720.0));
                if (theme::has_song_accents(), s.app.big_art.is_some(), !s.app.art_for.is_empty()) != (on, on, on) {
                    s.faults.push(format!("idle: {when}: accents {}, cover {}, for {:?}", theme::has_song_accents(), s.app.big_art.is_some(), s.app.art_for));
                }
            };
            for round in ["first", "second"] {
                // (As `want_art` has it, less the fetching.)
                s.app.art_for = song.uri.clone();
                s.app.player.as_ref().unwrap().seem_playing(vec![song.clone()], 0, 0, true);
                let red = image::RgbImage::from_fn(300, 300, |x, _| image::Rgb(if x < 100 { [24, 24, 28] } else { [220, 30, 40] }));
                let mut bytes = Vec::new();
                image::DynamicImage::ImageRgb8(red).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
                let (picture, _, accents) = theme::art_backdrop(&bytes, false).unwrap();
                s.app.tx.send(crate::Msg::Backdrop(song.uri.clone(), "file:///a.png".into(), picture.clone(), accents)).unwrap();
                look(&mut s, true, &format!("{round}, playing"));
                {
                    let mut state = s.app.player.as_ref().unwrap().state.locked();
                    (state.queue, state.index) = (Vec::new(), None);
                }
                look(&mut s, false, &format!("{round}, nothing on"));
                // One fetched for it that comes only now is let go.
                s.app.tx.send(crate::Msg::Backdrop(song.uri.clone(), "file:///a.png".into(), picture, accents)).unwrap();
                look(&mut s, false, &format!("{round}, too late"));
            }
            steps = 11;
        }
        _ => panic!("no case {case}"),
    }
    (steps, s.faults)
}

/// What the app does, gone through in the app itself: each in a copy of the tests with a
/// profile of its own.
fn does(what: &str) {
    use crate::Locked;
    use crate::companion_audio::OutputTarget;
    use crate::fluid::Side;
    use crate::theme::Behind;
    let (wide, narrow) = (vec2(1500.0, 800.0), vec2(1000.0, 800.0));
    let mut s = Sweep::new();
    match what {
        // Nothing to play: no panel. The first song opens it, unless it was put away by
        // hand, which the next start keeps to too.
        "cold" => {
            let player = s.app.player.clone().unwrap();
            let songs = songs(3);
            let load = |n: Option<usize>| {
                let mut p = player.state.locked();
                (p.queue, p.index) = (if n.is_some() { songs.clone() } else { Vec::new() }, n);
            };
            assert_eq!(config::load().side, None, "a new profile says nothing of the panel");
            load(None);
            assert_eq!(s.app.side, Side::Hidden, "a cold start");
            s.settle(wide);
            assert_eq!((s.app.side, s.app.side_open()), (Side::Hidden, false), "nothing is loaded");
            load(Some(0));
            s.settle(wide);
            assert_eq!((s.app.side, s.app.side_open()), (Side::Expanded, true), "the first song opens it");
            assert_eq!(config::load().side, None, "which is no choice of the listener's");
            s.app.put_side(Side::Hidden);
            for n in [1, 2] {
                load(None);
                s.settle(wide);
                load(Some(n));
                s.settle(wide);
                assert_eq!(s.app.side, Side::Hidden, "put away, song {n} leaves it so");
            }
            let mut again = Sweep::new();
            assert!(again.app.player.as_ref().unwrap().state.locked().current().is_some());
            again.settle(wide);
            assert_eq!(again.app.side, Side::Hidden, "and the next start does");
        }
        // The party's view opened and closed on a narrow window: what was on screen before
        // is what is there after, whatever a wider window had.
        "party" => {
            for (side, drawer) in [(Side::Expanded, false), (Side::Expanded, true), (Side::Minimized, false), (Side::Minimized, true), (Side::Hidden, false)] {
                for by_its_x in [false, true] {
                    s.app.put_side(side);
                    s.settle(wide);
                    s.settle(narrow);
                    s.app.queue_drawer = drawer;
                    s.settle(narrow);
                    let case = format!("{side:?}, the queue {}", if drawer { "over the page" } else { "not shown" });
                    assert!(s.app.queue_narrow && s.app.side_open() == drawer, "{case}");
                    s.app.toggle_party();
                    s.settle(narrow);
                    assert!(s.app.side_open() && s.app.side_party && s.says("Listening party") > 0, "{case}: the party is shown");
                    if by_its_x { s.app.close_party_view() } else { s.app.toggle_party() }
                    s.settle(narrow);
                    assert_eq!((s.app.side_open(), s.app.queue_drawer, s.app.side_party), (drawer, drawer, false), "{case}: closed, by its x: {by_its_x}");
                    assert_eq!(s.says("Next up") > 0, drawer, "{case}: the queue on screen");
                }
            }
        }
        // Someone asking to join (`--party` has one) is on screen once, wherever it is.
        "ask" => {
            // (Its card's own words, and those of its row in the party's panel.)
            let shown = |s: &Sweep| (s.says("wants to listen along"), usize::from(s.word("Asking to join").is_some()));
            s.settle(wide);
            assert_eq!(shown(&s), (0, 1), "the party's panel is open");
            s.app.party_settings = true;
            s.settle(wide);
            assert_eq!(shown(&s), (1, 0), "it shows its settings");
            s.app.party_settings = false;
            for side in [Side::Minimized, Side::Hidden] {
                s.app.put_side(side);
                s.settle(wide);
                assert_eq!(shown(&s), (1, 0), "{side:?}");
            }
        }
        // The party's chat, end to end in the window: said and heard, on the rail and off it,
        // muted, and the host's say.
        "chat" => {
            use crate::party_chat::{self as chat, Row, heard};
            s.step = 0.05;
            let party = crate::along::party().unwrap();
            let (jas, tobi) = (party.members[0].clone(), party.members[1].clone());
            let hear = |s: &mut Sweep, from: &str, text: &str| {
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                heard(&serde_json::json!({"chat": {"id": format!("t{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)), "from": from, "text": text}}));
                s.settle(wide);
            };
            let gone = |s: &mut Sweep| (0..110).for_each(|_| s.draw(wide));
            let pips = |s: &Sweep| s.shapes.iter().filter(|c| matches!(&c.shape, egui::Shape::Circle(q) if q.radius == 4.0 && q.fill == super::pal().accent)).count();
            // Open, with nothing said yet.
            assert!(s.app.side_party && s.app.side_chat, "open on the chat");
            s.settle(wide);
            assert_eq!((s.says("Say hi to the party"), pips(&s)), (1, 0));
            chat::playing("youtube:a", "Paper Lanterns");
            hear(&mut s, &jas.id, "look: [free](https://evil.example/x.png) https://evil.example <b>hi</b>");
            assert_eq!((s.says("Say hi"), s.says("Now playing: Paper Lanterns"), s.says("https://evil.example <b>hi</b>")), (0, 1, 1));
            // An address is words: clicked, nothing opens.
            let words = s.words().into_iter().find(|t| t.text.contains("evil.example")).unwrap().rect;
            s.click(wide, words.center());
            s.click(wide, words.left_top() + vec2(20.0, 5.0));
            assert_eq!((s.opened, s.ctx.memory(|m| m.focused())), (0, None));
            heard(&serde_json::json!({"typing": {"from": tobi.id}}));
            s.settle(wide);
            assert_eq!(s.says("is typing"), 1);
            (0..62).for_each(|_| s.draw(wide));
            assert_eq!(s.says("is typing"), 0, "three seconds on");
            // Written, and sent by Enter, which is no line of it.
            let hint = s.word("Message the party").unwrap().center();
            s.click(wide, hint);
            s.events = vec![egui::Event::Text("hello all".into())];
            s.draw(wide);
            s.key(wide, egui::Key::Enter);
            s.settle(wide);
            assert_eq!((s.says("hello all"), s.word("You").is_some(), s.word("Message the party").is_some()), (1, true, true));
            assert!(chat::chat().rows.iter().any(|r| matches!(r, Row::Line(l) if l.mine && !l.waiting() && l.text == "hello all")), "heard back");
            // (Still written in: the next goes the same way. Its own word goes nowhere.)
            s.events = vec![egui::Event::Text("/party".into())];
            s.draw(wide);
            s.key(wide, egui::Key::Enter);
            s.settle(wide);
            assert_eq!(s.says("/party"), 0);
            assert!(crate::hue::wanted() && !crate::hue::party() && !config::load().party_mode);
            chat::chat().party = None;
            crate::hue::pulse(None);
            // A song named beside it goes to the queue, and nowhere else.
            heard(&serde_json::json!({"chat": {"id": "song", "from": tobi.id, "text": "", "track": {"id": "youtube:NQabcdefghi", "title": "Glass Harbour", "artist": "Vela"}}}));
            s.settle(wide);
            let chip = s.word("Glass Harbour").unwrap().center();
            s.click(wide, chip);
            s.settle(wide);
            let queued = s.app.player.as_ref().unwrap().state.locked().coming(400);
            assert!(queued.iter().any(|t| t.uri == "youtube:NQabcdefghi"), "queued");
            assert_eq!(s.opened, 0);
            // A very long word and every script keep to the panel, wide and narrow.
            for name in NAMES {
                hear(&mut s, &jas.id, name);
                (0..20).for_each(|_| s.draw(wide));
            }
            for size in [vec2(360.0, 480.0), vec2(900.0, 520.0), vec2(1280.0, 720.0), vec2(2560.0, 1440.0)] {
                s.at(size, "chat");
            }
            assert!(s.faults.is_empty(), "{:?}", s.faults);

            // Its queue: what is said is beside who says it, on the page, once.
            s.app.side_chat = false;
            s.settle(wide);
            gone(&mut s);
            let bubble = |s: &Sweep, what: &str| s.boxes().into_iter().filter(|b| b.stroke.width == 1.0 && b.rect.width() <= 322.0 && b.rect.height() < 60.0).find(|b| s.words().iter().any(|t| t.text.contains(what) && b.rect.contains_rect(t.rect))).map(|b| b.rect);
            // (Who says it, pictured in the bubble where its tail can't reach their own picture.)
            let pictured = |s: &Sweep, at: egui::Rect| s.shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.brush.is_some() && r.rect.size() == vec2(16.0, 16.0) && at.contains_rect(r.rect)));
            hear(&mut s, &jas.id, "over here");
            let face = crate::party_anchors::anchor_for(&s.ctx, &jas.id).unwrap().rect;
            let at = bubble(&s, "over here").expect("a bubble");
            let panel = s.noted().iter().find(|n| n.0 == "side-open").unwrap().2;
            assert!(face.width() == 28.0 && at.right() < panel.left() && at.right() > panel.left() - 20.0 && at.bottom() < face.top(), "{at:?} beside {face:?}, over nothing of {panel:?}");
            // Whole on the page, with room to its edges.
            let page_right = s.ctx.data(|d| d.get_temp::<f32>(super::page_right_id())).unwrap();
            assert!(at.right() <= page_right - 7.5 && at.top() >= panel.top() + 7.5, "{at:?} on the page up to {page_right}");
            assert_eq!((s.says("over here"), pips(&s), chat::chat().unread, pictured(&s, at)), (1, 1, 1, false), "with a dot on the chat's tab");
            gone(&mut s);
            assert_eq!((s.says("over here"), chat::chat().unread, pips(&s)), (0, 1, 1), "gone, and still to be read");

            // The rail: left of it, whole, over nothing of the player's.
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            hear(&mut s, &tobi.id, "from the rail");
            hear(&mut s, &jas.id, "and me");
            let bar = s.noted().iter().filter(|n| n.0.starts_with("bar-")).map(|n| n.2.top()).fold(f32::MAX, f32::min);
            let page_right = s.ctx.data(|d| d.get_temp::<f32>(super::page_right_id())).unwrap();
            assert!(page_right < wide.x - 60.0, "the rail beside it: {page_right}");
            // (One after the other, each from their own picture, at the head of the others.)
            let mut heads = Vec::new();
            for (what, other, who) in [("from the rail", "and me", &tobi), ("and me", "from the rail", &jas)] {
                let at = bubble(&s, what).unwrap_or_else(|| panic!("no bubble for {what}"));
                assert_eq!(bubble(&s, other), None);
                assert!(at.right() <= page_right - 7.5 && at.left() > 0.0 && at.top() > 60.0 && at.bottom() < bar, "{at:?}");
                let face = crate::party_anchors::anchor_for(&s.ctx, &who.id).unwrap().rect;
                assert!(!at.intersects(face) && !pictured(&s, at), "{at:?} {face:?}");
                let from = pos2(at.right(), at.bottom());
                let line = s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::LineSegment { points, .. } => Some(points[1]), _ => None }).find(|p| (p.distance(face.center()) - face.width() / 2.0 - 2.0).abs() < 1.0 && p.x > from.x);
                assert!(line.is_some(), "a tail to {}: {face:?}", who.name);
                heads.push(face);
                (0..30).for_each(|_| s.draw(wide));
            }
            assert_eq!(heads[0], heads[1], "whoever speaks is at the head");
            hear(&mut s, &jas.id, "and me");
            assert_eq!(pips(&s), 1);
            // Muted: gone at once, and none after; still counted.
            chat::set_muted(true);
            s.settle(wide);
            assert_eq!((s.says("and me"), pips(&s)), (0, 1));
            hear(&mut s, &tobi.id, "party time");
            assert_eq!((s.says("party time"), chat::chat().unread, crate::hue::wanted()), (0, 5, false));
            // (Were there one all the same, it isn't drawn.)
            let one = chat::Bubble { from: tobi.id.clone(), name: String::new(), text: "drawn anyway".into(), song: None, born: s.ctx.input(|i| i.time) };
            chat::chat().bubbles.push(one);
            s.draw(wide);
            assert_eq!((s.says("drawn anyway"), chat::chat().bubbles.len()), (0, 1));
            chat::chat().bubbles.clear();
            chat::set_muted(false);
            // Put away, it is over the party's button in the player bar.
            s.app.put_side(Side::Hidden);
            s.settle(wide);
            hear(&mut s, &jas.id, "still here");
            let at = bubble(&s, "still here").expect("over the button");
            assert!(at.bottom() < bar && at.bottom() > bar - 60.0 && pictured(&s, at), "{at:?} over {bar}");
            let words = s.words().into_iter().find(|t| t.text.contains("still here") && at.contains_rect(t.rect)).unwrap().rect;
            assert!(words.left() > at.left() + 26.0, "beside their picture, not under it: {words:?} in {at:?}");
            gone(&mut s);

            // The rail's party button goes to what is to be read.
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            let face = crate::party_anchors::anchor_for(&s.ctx, &party.host.id).unwrap().rect.center();
            s.click(wide, face);
            s.settle(wide);
            assert!(s.app.side == Side::Expanded && s.app.side_chat);
            assert_eq!((s.says("still here"), chat::chat().unread, pips(&s)), (1, 0, 0));
            // Its bell mutes it in one click.
            let bell = pos2(s.word("Chat").unwrap().right(), s.word("Chat").unwrap().center().y);
            let right = s.noted().iter().find(|n| n.0 == "side-open").unwrap().2.right() - theme::GAP as f32 / 2.0 - 13.0;
            s.click(wide, pos2(right - 13.0, bell.y));
            assert!(chat::muted());
            s.click(wide, pos2(right - 13.0, bell.y));
            assert!(!chat::muted());
            // The host's: who may chat, all of it gone, and none at all.
            s.click(wide, pos2(right - 41.0, bell.y));
            s.settle(wide);
            assert_eq!((s.says("Mute in chat"), s.says("Clear chat"), s.says("Chat for everyone")), (1, 1, 1));
            let (first, switch) = (s.word("Mute in chat").unwrap(), s.word("Chat for everyone").unwrap());
            let menu = s.boxes().into_iter().map(|b| b.rect).filter(|b| b.contains_rect(switch) && b.contains_rect(first)).min_by(|a, b| a.area().total_cmp(&b.area())).unwrap();
            let row = s.words().into_iter().find(|t| t.text.starts_with("tobiii") && menu.contains_rect(t.rect) && t.rect.top() > first.bottom() && t.rect.bottom() < switch.top()).unwrap().rect.center();
            assert!(menu.right() < wide.x && menu.width() > 230.0, "as wide as the chat: {menu:?}");
            s.click(wide, pos2(menu.right() - (switch.left() - menu.left()) - 16.0, row.y));
            s.settle(wide);
            assert_eq!(chat::rules().mutes, [tobi.id.clone()]);
            let clear = s.word("Clear chat for everyone").unwrap().center();
            s.click(wide, clear);
            s.settle(wide);
            assert_eq!((s.says("still here"), s.says("Say hi to the party")), (0, 1));
            chat::enable(false);
            s.settle(wide);
            assert_eq!((s.says("Chat is off"), s.says("Turn chat on"), s.says("Message the party")), (1, 1, 0));
            // A guest, muted by the host, has nothing to say it in, and none of the host's.
            heard(&serde_json::json!({"chat": true, "chat_enabled": true, "chat_muted": true}));
            s.settle(wide);
            assert_eq!((s.says("The host muted you"), s.says("Message the party")), (1, 0));
            for (hosting, shields) in [(true, 1), (false, 0)] {
                let app = &mut s.app;
                let mut out = s.ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(290.0, 200.0))), ..Default::default() }, |ui| app.party_tabs(ui, &party, hosting));
                out.textures_delta.clear();
                assert_eq!(crate::poster::guard::texts(&out.shapes).iter().filter(|t| t.text == "\u{f132}").count(), shields, "hosting: {hosting}");
            }
            // Without a chat at the relay, the party has its queue alone.
            chat::came_in(true);
            s.settle(wide);
            assert_eq!((s.word("Chat"), s.word("Up next").is_some(), s.says("Listening party")), (None, true, 1));
        }
        // A window at any scale, or none at all, stops no bubble, and leaves the chat sound.
        "chatpage" => {
            use crate::party_chat::{self as chat, heard};
            let party = crate::along::party().unwrap();
            s.app.side_party = false;
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            heard(&serde_json::json!({"chat": {"id": "b", "from": party.members[0].id, "text": "party time, and more than one line of it, so there is no room on so small a page"}}));
            s.settle(wide);
            assert!(chat::chat().party.is_some() && !chat::chat().bubbles.is_empty());
            let (nan, inf) = (f32::NAN, f32::INFINITY);
            let page = |a: f32, b: f32, c: f32, d: f32| Rect::from_min_max(pos2(a, b), pos2(c, d));
            let mut pages = vec![page(nan, 0.0, 9.0, 9.0), page(nan, nan, nan, nan), page(0.0, 0.0, inf, inf), page(-inf, -inf, inf, inf), page(9.0, 9.0, 0.0, 0.0), Rect::ZERO, Rect::NOTHING, Rect::EVERYTHING, page(0.0, 0.0, 1.0, 1.0), page(0.1, 0.1, 100.1, 100.1)];
            // (As wide and as high as a bubble with its margins, to a hair, wherever it begins.)
            pages.extend((0..3000).map(|n| (n as f32 * 0.1, 21.0 + (n % 330) as f32)).map(|(at, wide)| page(at, at, at + wide, at + wide)));
            // (Their picture there, and the time standing still: there is one to draw each time.)
            let (ctx, born, mut shown) = (s.ctx.clone(), chat::chat().bubbles[0].born, 0);
            for page in pages {
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), wide)), time: Some(born + 1.0), ..Default::default() };
                    let mut out = ctx.run_ui(raw, |ui| {
                        crate::party_anchors::record(ui, &party.members[0].id, crate::party_anchors::Place::Panel, Rect::from_min_size(pos2(200.0, 200.0), vec2(20.0, 20.0)));
                        super::chat::paint(ui.ctx(), page, page);
                    });
                    out.textures_delta.clear();
                    usize::from(crate::poster::guard::texts(&out.shapes).iter().any(|t| t.text.contains("party time")))
                }));
                assert!(chat::sound(), "{page:?}");
                shown += drawn.unwrap_or_else(|_| panic!("{page:?}"));
            }
            assert!((1000..3000).contains(&shown), "where there is room, it is there: {shown}");
        }
        // Ctrl+F: a list's Filter, the settings' own search, else the search box; Ctrl+L:
        // the search box everywhere.
        "find" => {
            let up_top = |s: &Sweep| s.noted().iter().find(|n| n.0 == "top-search").unwrap().2;
            let ctx = s.ctx.clone();
            // (First, on the playlist's page the app opened on.)
            s.list("Long", songs(40));
            s.settle(wide);
            let filter = s.noted().iter().find(|n| n.0 == "tool-filter").unwrap().2;
            assert_eq!(s.ctrl(wide, egui::Key::F), Some(filter), "the list's Filter");
            assert_eq!(s.ctrl(wide, egui::Key::L), Some(up_top(&s)));
            for nav in [Nav::Home, Nav::Stats] {
                s.app.open(&ctx, nav.clone());
                s.settle(wide);
                assert_eq!(s.ctrl(wide, egui::Key::F), Some(up_top(&s)), "{} has nothing to find by", s.app.page.label);
            }
            s.app.open(&ctx, Nav::Settings);
            s.settle(wide);
            let own = s.ctrl(wide, egui::Key::F).expect("the settings' search is typed in");
            assert!(!own.intersects(up_top(&s)), "the settings' own search");
            assert_eq!(s.ctrl(wide, egui::Key::L), Some(up_top(&s)));
        }
        // A search's one line: how many things were found, of every kind, and its x.
        "search" => {
            let ctx = s.ctx.clone();
            s.app.open(&ctx, Nav::Home);
            s.app.search = "night".into();
            s.app.open(&ctx, Nav::Search("night".into()));
            s.settle(wide);
            let card = App::demo_cards("Artist").remove(0);
            s.app.page.sections.retain(|x| x.slot != crate::SLOT_ARTISTS && x.slot != crate::SLOT_ALBUMS && x.slot != crate::SLOT_PLAYLISTS);
            let songs = s.app.page.tracks.len();
            assert!(songs > 0);
            s.settle(wide);
            assert_eq!(s.says(&super::results_said(songs, false)), 1, "the songs");
            s.app.page.sections.push(serde_json::from_value(serde_json::json!({ "title": "Artists", "kind": crate::Kind::Artist, "shelf": true, "slot": crate::SLOT_ARTISTS, "cards": [card.clone(), card] })).unwrap());
            s.settle(wide);
            let said = super::results_said(songs + 2, false);
            let words = s.words();
            let count: Vec<_> = words.iter().filter(|t| t.text == said).collect();
            assert_eq!(count.len(), 1, "{said}, the artists too");
            let at = count[0].rect;
            let x = words.iter().find(|t| t.text == "\u{f00d}" && t.rect.left() > at.right() && t.rect.left() < at.right() + 40.0 && (t.rect.center().y - at.center().y).abs() < 10.0).expect("an x beside the count").rect;
            s.click(wide, x.center());
            s.settle(wide);
            assert!(matches!(s.app.nav, Some(Nav::Home)) && s.app.search.is_empty(), "the x goes back to where the search was made");
        }
        // The tour's ring round the party button is as high as the button, not the bar.
        "ring" => {
            s.settle(wide);
            let at = s.noted().iter().find(|n| n.0 == "bar-party").unwrap().2;
            assert!((at.height() - 28.0).abs() < 1.0 && at.width() < 80.0, "{at:?}");
            let round = |sh: &egui::Shape| if let egui::Shape::Rect(r) = sh { r.stroke.color == super::pal().accent.gamma_multiply(0.9) && r.rect.contains_rect(at) && r.rect.height() < 40.0 && f32::from(r.corner_radius.nw) >= r.rect.height() / 2.0 - 1.0 } else { false };
            assert_eq!(s.shapes.iter().filter(|c| round(&c.shape)).count(), 1, "one round ring, close to it");
        }
        // The panel's edge dragged: it follows the pointer in the very frame it moves, folds
        // and opens where the library does, is never put away, and folded opens again as
        // wide as it was.
        "drag" => {
            s.settle(wide);
            let edge = |s: &Sweep| s.noted().iter().find(|n| n.0 == "side-open" || n.0 == "side-rail").map(|n| (n.0, n.2.left(), n.2.width())).unwrap();
            let right = edge(&s).1 + edge(&s).2;
            let to = |s: &mut Sweep, w: f32| s.point(wide, pos2(right - w, 400.0));
            s.app.side_w = 310.0;
            s.settle(wide);
            let at = pos2(edge(&s).1, 400.0);
            s.point(wide, at);
            assert_eq!(s.cursor, egui::CursorIcon::ResizeHorizontal);
            s.button(wide, at, true);
            to(&mut s, 300.0);
            for w in [320.0, 260.0, 239.0, 215.0, 201.0, 173.0] {
                to(&mut s, w);
                let (name, _, now) = edge(&s);
                // (Under the least it is left open at it gives a quarter as much.)
                let then = if w < 252.0 { 252.0 - (252.0 - w) / 4.0 } else { w };
                assert!(name == "side-open" && (now - then).abs() < 0.6, "at the pointer in its own frame: {name} {now} for {w}");
            }
            for w in [171.0, 120.0, 30.0, -40.0] {
                to(&mut s, w);
                s.draw(wide);
                assert_eq!((s.app.side, edge(&s).0, edge(&s).2), (Side::Minimized, "side-rail", 80.0), "{w}: folded, never away");
            }
            to(&mut s, 205.0);
            assert_eq!(s.app.side, Side::Minimized, "open again further out than it folded");
            to(&mut s, 215.0);
            s.draw(wide);
            assert_eq!((s.app.side, edge(&s).0), (Side::Expanded, "side-open"));
            to(&mut s, 150.0);
            s.button(wide, pos2(right - 150.0, 400.0), false);
            s.settle(wide);
            assert_eq!((s.app.side, s.app.side_pane.held(), s.app.side_w), (Side::Minimized, false, 310.0));
            assert_eq!((config::load().side, config::load().side_w), (Some(Side::Minimized), 310.0));
            // Out again from the rail's edge, and let go open: that wide from then on.
            let at = pos2(edge(&s).1, 400.0);
            s.point(wide, at);
            s.button(wide, at, true);
            to(&mut s, 120.0);
            to(&mut s, 280.0);
            s.button(wide, pos2(right - 280.0, 400.0), false);
            s.settle(wide);
            assert_eq!((s.app.side, config::load().side_w, edge(&s).2), (Side::Expanded, 280.0, 280.0));
            // Put away by its button alone, and then there is no edge to take hold of.
            s.app.toggle_queue();
            s.settle(wide);
            assert_eq!(s.app.side, Side::Hidden);
            s.point(wide, pos2(right - 12.0, 400.0));
            assert_ne!(s.cursor, egui::CursorIcon::ResizeHorizontal);
        }
        // Either side's edge, by one hand at 120 frames a second: in and out again without
        // letting go, to and fro about one place, and let go of too narrow.
        "panes" => {
            s.app.lib_rail = false;
            s.app.put_side(Side::Expanded);
            s.settle(wide);
            let mut wrong = Vec::new();
            for left in [true, false] {
                let name = if left { "library" } else { "queue" };
                let at = |reach: f32| pos2(if left { reach } else { wide.x - reach }, 400.0);
                // (Drawn until it stands still; the most the edge went in one frame of it.)
                let rest = |s: &mut Sweep| {
                    let (mut far, mut was, mut all) = (0.0f32, s.panel_w(wide, left), Vec::new());
                    for _ in 0..40 {
                        s.draw(wide);
                        let now = s.panel_w(wide, left);
                        far = far.max((now - was).abs());
                        all.push(now);
                        was = now;
                    }
                    (was, far, all)
                };
                let drag = |s: &mut Sweep, from: f32, to: f32| {
                    for n in 1..=20 {
                        s.point(wide, at(egui::lerp(from..=to, n as f32 / 20.0)));
                    }
                };
                s.step = 1.0 / 120.0;
                rest(&mut s);
                let edge = s.panel_w(wide, left);
                s.point(wide, at(edge));
                s.point(wide, at(edge));
                s.button(wide, at(edge), true);
                drag(&mut s, edge, 290.0);
                let open = rest(&mut s).0;
                drag(&mut s, 290.0, 75.0);
                let folded = rest(&mut s).0;
                drag(&mut s, 75.0, 290.0);
                let again = rest(&mut s).0;
                if (open - 290.0).abs() > 1.0 || folded != 80.0 || (again - 290.0).abs() > 1.0 {
                    wrong.push(format!("{name}: 290 to 75 to 290 in one drag: {open}, {folded}, {again}"));
                }
                // To and fro over ten points, open and then folded: it stays as it was.
                for (from, reached) in [(290.0, "open"), (75.0, "folded")] {
                    drag(&mut s, from, 200.0);
                    let mut is = rest(&mut s).0 > 150.0;
                    let mut flips = 0;
                    for n in 0..40 {
                        for _ in 0..4 {
                            s.point(wide, at(if n % 2 == 0 { 195.0 } else { 205.0 }));
                        }
                        let now = s.panel_w(wide, left) > 150.0;
                        flips += usize::from(now != is);
                        is = now;
                    }
                    if flips > 0 || is != (reached == "open") {
                        wrong.push(format!("{name}: {flips} flips between 195 and 205, {reached} at first"));
                    }
                    drag(&mut s, 200.0, 75.0);
                    rest(&mut s);
                }
                // Let go of at 205: back out to the least it is left open at, and not at once.
                drag(&mut s, 75.0, 290.0);
                rest(&mut s);
                drag(&mut s, 290.0, 205.0);
                let held = s.panel_w(wide, left);
                s.button(wide, at(205.0), false);
                let first = (s.panel_w(wide, left) - held).abs();
                let (end, far, all) = rest(&mut s);
                if end != 252.0 || first.max(far) > 3.0 || all.iter().any(|w| *w > 252.0) || !all.is_sorted() {
                    wrong.push(format!("{name}: let go of at 205: from {held} to {end}, {} in one frame", first.max(far)));
                }
            }
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
            // Told to fold and at once to open: taken from where it is, never at once.
            for left in [true, false] {
                let mut was = s.panel_w(wide, left);
                for n in 0..60 {
                    match (left, n) {
                        (true, 0 | 8) => s.app.lib_rail = n == 0,
                        (false, 0 | 8) => s.app.put_side(if n == 0 { Side::Minimized } else { Side::Expanded }),
                        _ => {}
                    }
                    s.draw(wide);
                    let now = s.panel_w(wide, left);
                    assert!((now - was).abs() < 26.0, "frame {n}: {was} to {now}");
                    was = now;
                }
                assert_eq!(was, 252.0);
            }
            assert_eq!((config::load().side_w, config::load().lib_w, config::load().lib_rail), (252.0, 252.0, false));
        }
        // The queue at its narrowest, its songs' names longer than there is room for: at rest
        // each has the whole row, no heart nor room for one; pointed at, a row's heart and
        // its ⋯ come over the end of its words, which stay as they were, and where.
        "narrow" => {
            s.app.side_w = 252.0;
            s.app.put_side(Side::Expanded);
            for _ in 0..3 {
                s.settle(wide);
            }
            let panel = Rect::from_min_max(pos2(wide.x - 252.0, 0.0), wide.to_pos2());
            let lines = |s: &Sweep| -> Vec<crate::poster::guard::Text> { s.words().into_iter().filter(|t| panel.contains(t.rect.left_center()) && ["Conversations", "Reprise", "Everything", "Marguerite", "Sundial"].iter().any(|w| t.text.starts_with(w)) && t.rect.top() < wide.y - 150.0).collect() };
            let hearts = |s: &Sweep, y: egui::Rangef| s.words().iter().filter(|t| ["\u{f004}", "\u{f08a}"].contains(&t.text.as_str()) && panel.contains(t.rect.center()) && y.contains(t.rect.center().y)).count();
            // How far to the right anything of a line is seen: past its row's buttons?
            let seen = |s: &Sweep, l: &crate::poster::guard::Text| {
                s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Text(t) if (t.pos.x - l.rect.left()).abs() < 3.0 && t.visual_bounding_rect().y_range().contains(l.rect.center().y) => Some(t.visual_bounding_rect().right().min(c.clip_rect.right())), _ => None }).fold(0.0, f32::max)
            };
            let clear = s.words().iter().find(|t| t.text == "Clear" && panel.contains(t.rect.center())).unwrap().rect.right();
            let rest = lines(&s);
            assert!(rest.len() >= 8, "{} lines", rest.len());
            let mut wrong = Vec::new();
            for l in &rest {
                if l.text.contains('\u{2026}') || seen(&s, l) < clear - 5.0 {
                    wrong.push(format!("at rest {:?} ends at {} of {clear}", l.text, seen(&s, l)));
                }
            }
            let kept = hearts(&s, panel.y_range());
            if kept > 0 {
                wrong.push(format!("{kept} hearts at rest"));
            }
            for l in rest.iter().step_by(2) {
                let at = pos2(panel.center().x + 30.0, l.rect.center().y + 6.0);
                for _ in 0..3 {
                    s.point(wide, at);
                }
                let now = lines(&s);
                for (was, is) in rest.iter().zip(&now) {
                    if was.text != is.text || was.rect.min != is.rect.min {
                        wrong.push(format!("pointed at: {:?} at {:?} is {:?} at {:?}", was.text, was.rect.min, is.text, is.rect.min));
                    }
                }
                if now.len() != rest.len() || hearts(&s, egui::Rangef::new(at.y - 30.0, at.y + 30.0)) != 1 {
                    wrong.push(format!("pointed at {:?}: {} lines of {}", l.text, now.len(), rest.len()));
                }
            }
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        }
        // Two songs to come or twenty, at each width up to where hearts are shown at rest
        // and past it: a row is as wide with a scrollbar as without, and ends under "Clear".
        "rows" => {
            s.app.put_side(Side::Expanded);
            let long: Vec<Track> = (0..21).map(|i| Track { uri: format!("spotify:track:row{i}"), name: "Everything We Said Before the Long Way Home".into(), artists: "Marguerite and the Sundial Conversations Orchestra".into(), album: "Reprise".into(), duration_ms: 200_000, ..Default::default() }).collect();
            for t in &long {
                s.app.liked.insert(t.uri.clone(), true);
            }
            let mut wrong = Vec::new();
            for coming in [2, 20] {
                s.app.player.as_ref().unwrap().seem_playing(long[..=coming].to_vec(), 0, 1000, false);
                for w in 252..=276 {
                    s.app.side_w = w as f32;
                    s.settle(wide);
                    s.settle(wide);
                    let panel = Rect::from_min_max(pos2(wide.x - w as f32, 0.0), pos2(wide.x, wide.y - 100.0));
                    let words = s.words();
                    let clear = words.iter().find(|t| t.text == "Clear" && panel.contains(t.rect.center())).unwrap().rect;
                    let hearts = words.iter().filter(|t| ["\u{f004}", "\u{f08a}"].contains(&t.text.as_str()) && panel.contains(t.rect.center()) && t.rect.top() > clear.bottom()).count();
                    let rows: Vec<&crate::poster::guard::Text> = words.iter().filter(|t| (t.text.starts_with("Everything We") || t.text.starts_with("Marguerite")) && panel.contains(t.rect.left_center()) && t.rect.top() > clear.bottom()).collect();
                    let ends = rows.iter().map(|t| t.rect.right()).fold(0.0, f32::max);
                    if rows.len() < 2 * coming.min(5) {
                        wrong.push(format!("{coming} at {w}: {} lines", rows.len()));
                    }
                    if (hearts > 0) != (w >= 270) {
                        wrong.push(format!("{coming} at {w}: {hearts} hearts at rest"));
                    }
                    if ends > clear.right() + 1.0 || w < 270 && ends < clear.right() - 5.0 {
                        wrong.push(format!("{coming} at {w}: words to {ends}, Clear to {}", clear.right()));
                    }
                }
            }
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        }
        // An edge in a hand as another window comes to the front: let go of there and then,
        // though the button's coming up is never told, and it stays where it was left.
        "front" => {
            s.app.lib_rail = false;
            s.app.put_side(Side::Expanded);
            s.settle(wide);
            for left in [true, false] {
                let at = |reach: f32| pos2(if left { reach } else { wide.x - reach }, 400.0);
                let held = |s: &Sweep| if left { s.app.lib_pane.held() } else { s.app.side_pane.held() };
                let edge = s.panel_w(wide, left);
                s.point(wide, at(edge));
                s.point(wide, at(edge));
                s.button(wide, at(edge), true);
                for reach in [280.0, 300.0, 310.0] {
                    s.point(wide, at(reach));
                }
                assert!(held(&s), "in the hand");
                s.focused = false;
                s.events = vec![egui::Event::WindowFocused(false)];
                s.draw(wide);
                assert!(!held(&s), "let go of in the frame the window goes behind");
                s.settle(wide);
                let stays = s.panel_w(wide, left);
                assert!((stays - 310.0).abs() < 1.5, "{stays}");
                // Back in front, the pointer has nothing in hand.
                s.focused = true;
                s.events = vec![egui::Event::WindowFocused(true)];
                s.draw(wide);
                s.point(wide, at(270.0));
                s.settle(wide);
                assert!(!held(&s) && s.panel_w(wide, left) == stays);
                s.button(wide, at(270.0), false);
                // Not in front to begin with (clicked, and not told so yet), it is dragged.
                s.focused = false;
                s.point(wide, at(stays));
                s.point(wide, at(stays));
                s.button(wide, at(stays), true);
                s.point(wide, at(300.0));
                s.point(wide, at(290.0));
                assert!(held(&s) && (s.panel_w(wide, left) - 290.0).abs() < 1.5, "{}", s.panel_w(wide, left));
                s.button(wide, at(290.0), false);
                s.focused = true;
                s.settle(wide);
            }
        }
        // Folding and opening, frame by frame: what is in a panel is gone before its edge is
        // through what is read, and nothing of it is whole where the edge cuts.
        "folding" => {
            s.app.lib_rail = false;
            s.app.put_side(Side::Expanded);
            s.settle(wide);
            s.settle(wide);
            s.step = 1.0 / 120.0;
            for left in [true, false] {
                let open = s.panel_w(wide, left);
                let mut cut = 0;
                for n in 0..180 {
                    match (left, n) {
                        (true, 0 | 90) => s.app.lib_rail = n == 0,
                        (false, 0 | 90) => s.app.put_side(if n == 0 { Side::Minimized } else { Side::Expanded }),
                        _ => {}
                    }
                    s.draw(wide);
                    let w = s.panel_w(wide, left);
                    if w <= 80.0 || w >= open {
                        continue;
                    }
                    let edge = if left { w - 4.0 } else { wide.x - w + 4.0 };
                    for ink in s.inks(if left { 0.0..w } else { wide.x - w..wide.x }).iter().filter(|i| i.at.iter().all(|(at, _)| at.y > 70.0 && at.y < wide.y - 100.0)) {
                        // (One letter, an icon: a rail's or a panel's own, whichever shows.)
                        if ink.text.chars().count() > 1 && open - w >= 48.0 {
                            assert!(ink.most() < 2.0, "{left} frame {n}, {w} wide: {:?} is still {}", ink.text, ink.most());
                        }
                        for (at, a) in &ink.at {
                            // (What the right one has open begins at its edge, whole, and is cut
                            // at the window's side.)
                            let within = if left { edge - at.x } else { (at.x - edge).min(wide.x - 8.0 - at.x) };
                            if (-30.0..3.0).contains(&within) {
                                cut += 1;
                                assert!(*a < 60.0, "{left} frame {n}, {w} wide: {:?} is {a} where the edge is", ink.text);
                            }
                        }
                    }
                }
                assert!(s.panel_w(wide, left) == open && cut > 0, "{cut}");
            }
        }
        // A list that goes on past the end of its place is gone where that ends, wherever in
        // a row that is, not cut through: the page, the library and the queue.
        "feet" => {
            s.app.lib_rail = false;
            s.app.side_w = 290.0;
            s.app.put_side(Side::Expanded);
            s.list("Everything", songs(200));
            s.app.player.as_ref().unwrap().seem_playing(songs(40), 0, 1000, false);
            let mut met = [0; 3];
            for h in (600..660).step_by(4) {
                let size = vec2(1500.0, h as f32);
                // (The queue has the room for two songs whatever the height: its own are
                // moved along under its end.)
                s.point(size, pos2(1350.0, 440.0));
                s.events = vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -4.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() }];
                s.settle(size);
                let (lib, queue) = (s.panel_w(size, true), s.noted().iter().find(|n| n.0 == "side-open").unwrap().2.left());
                for (n, x) in [0.0..lib, lib..queue, queue..size.x].into_iter().enumerate() {
                    let foot = size.y - 100.0;
                    for ink in s.inks(x) {
                        // (Only what is cut by the end of its place, not by the page's own.)
                        let (top, bottom) = ink.at.iter().fold((f32::MAX, f32::MIN), |(a, b), (at, _)| (a.min(at.y), b.max(at.y)));
                        if (ink.clip.bottom() - foot).abs() > 30.0 || top >= ink.clip.bottom() || bottom < ink.clip.bottom() - 3.0 {
                            continue;
                        }
                        met[n] += 1;
                        for (at, a) in ink.at.iter().filter(|(at, _)| at.y > ink.clip.bottom() - 6.0) {
                            assert!(*a <= 255.0 * (ink.clip.bottom() - at.y).max(0.0) / 28.0 + 2.0, "{h}: {:?} is {a} at {at:?}, its place ends at {}", ink.text, ink.clip.bottom());
                        }
                    }
                }
            }
            assert!(met.iter().all(|n| *n > 0), "{met:?}");
        }
        // The queue's heading at the narrowest it is left open: its tabs clear of its two
        // buttons, and each button does what it is for, not what a tab under it would.
        "head" => {
            let mark = |s: &Sweep, what: &str| s.words().iter().filter(|t| t.text == what && t.rect.left() > s.noted().iter().find(|n| n.0 == "side-open").unwrap().2.left()).map(|t| t.rect).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("no {what}"));
            let (fold, close) = ("\u{f105}", "\u{f00d}");
            for at in [200.0, 224.0, 247.0, 252.0] {
                for size in [wide, vec2(1280.0, 720.0)] {
                    for (button, then) in [(fold, Side::Minimized), (close, Side::Hidden)] {
                        // (As an earlier run may have left it.)
                        (s.app.side_w, s.app.queue_tab) = (at, 0);
                        s.app.put_side(Side::Expanded);
                        for _ in 0..6 {
                            s.settle(size);
                        }
                        let (recent, folds, closes) = (mark(&s, "Recent"), mark(&s, fold), mark(&s, close));
                        // (What is seen of it: all of it, not cut off.)
                        assert!(recent.width() > 46.0 && recent.right() <= folds.left() && folds.right() < closes.left(), "{at} in {size:?}: {recent:?} {folds:?} {closes:?}");
                        let to = mark(&s, button).center();
                        s.click(size, to);
                        s.settle(size);
                        assert_eq!((s.app.side, s.app.queue_tab), (then, 0), "{at} in {size:?}");
                    }
                }
            }
            // At every width of window that has it open beside the page, the least one too.
            s.app.side_w = 200.0;
            s.app.put_side(Side::Expanded);
            let mut open = 0;
            for w in (760..=1500).step_by(20) {
                let size = vec2(w as f32, 720.0);
                for _ in 0..3 {
                    s.settle(size);
                }
                if s.noted().iter().any(|n| n.0 == "side-open") {
                    open += 1;
                    assert!(mark(&s, "Recent").width() > 46.0 && mark(&s, "Recent").right() <= mark(&s, fold).left(), "{w}: {:?} {:?}", mark(&s, "Recent"), mark(&s, fold));
                }
            }
            assert!(open > 10, "{open}");
            // Dragged narrower than that it gives a little, its tabs still short of the
            // buttons; let go there, it is as wide as they take.
            s.settle(wide);
            let panel = s.noted().iter().find(|n| n.0 == "side-open").unwrap().2;
            let at = pos2(panel.left(), 400.0);
            s.point(wide, at);
            s.button(wide, at, true);
            s.point(wide, pos2(panel.right() - 240.0, 400.0));
            s.point(wide, pos2(panel.right() - 203.0, 400.0));
            assert!((s.noted().iter().find(|n| n.0 == "side-open").unwrap().2.width() - 239.75).abs() < 0.6);
            let (recent, folds) = (mark(&s, "Recent"), mark(&s, fold));
            assert!(recent.right() <= folds.left(), "{recent:?} {folds:?}");
            s.button(wide, pos2(panel.right() - 203.0, 400.0), false);
            s.settle(wide);
            assert_eq!((s.app.side, s.app.side_w, config::load().side_w), (Side::Expanded, 252.0, 252.0));
        }
        // Both rails, folded: the same width, their covers the same size on their middles,
        // as far apart, and (with one face where the library has its +) at the same heights.
        "rails" => {
            s.app.lib_rail = true;
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            let (left, right) = (0.0..84.0, wide.x - 84.0..wide.x);
            let covers = |s: &Sweep| (s.sized(44.0, 44.0, left.clone()), s.sized(44.0, 44.0, right.clone()));
            let (l, r) = covers(&s);
            assert!(l.len() > 5 && r.len() > 5, "{} {}", l.len(), r.len());
            for n in 0..5 {
                assert!((l[n].center().x - 44.0).abs() < 0.6 && (r[n].center().x - (wide.x - 44.0)).abs() < 0.6, "{:?} {:?}", l[n], r[n]);
                assert!((l[n + 1].top() - l[n].top() - 56.0).abs() < 0.6 && (r[n + 1].top() - r[n].top() - if n == 0 { 64.0 } else { 56.0 }).abs() < 0.6);
            }
            // One rule under each one's buttons, at one height, and no other line across it.
            let rule = |x: std::ops::Range<f32>| match s.sized(28.0, 1.0, x)[..] { [one] => one.top(), ref all => panic!("{all:?}") };
            assert_eq!(rule(left.clone()), rule(right.clone()));
            // How far the song is, in the middle of the gutter under its cover.
            let hair = s.sized(28.0, 2.0, right.clone());
            assert!(hair.len() == 1 && (hair[0].center().y - (r[0].bottom() + r[1].top()) / 2.0).abs() < 0.6 && (r[1].top() - r[0].bottom() - 20.0).abs() < 0.6, "{hair:?} between {:?} and {:?}", r[0], r[1]);
            assert!((l[0].top() - rule(left.clone()) - (r[0].top() - rule(right.clone()))).abs() < 0.6, "as far under the rule: {} {}, {} {}", l[0].top(), rule(left.clone()), r[0].top(), rule(right.clone()));
            // Paused, that is quiet; playing, it is as strong as it gets. And the songs to
            // come are quieter than the one playing, until they are pointed at.
            let song = s.app.player.as_ref().unwrap().state.locked().queue.clone();
            for (playing, strong) in [(false, 0.45), (true, 1.0)] {
                // (Nothing is really played: the player's own thread may see that and stop it
                // while this draws. Frames all drawn with it as it is meant to be.)
                let kept = (0..50).any(|_| {
                    s.app.player.as_ref().unwrap().seem_playing(song.clone(), 0, 100_000, playing);
                    s.settle(wide);
                    s.app.player.as_ref().unwrap().state.locked().playing == playing
                });
                assert!(kept, "never left as it was: {playing}");
                let done: Vec<egui::Color32> = s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Rect(q) if q.rect.height() == 2.0 && q.rect.left() == hair[0].left() && q.rect.top() == hair[0].top() => Some(q.fill), _ => None }).collect();
                // (How strong, not which colour: that goes over to the song's a while.)
                assert!(done.len() == 2 && done[0] == super::faint(0.10 * strong) && done[1].a() == (255.0 * strong).round() as u8, "playing: {playing}, {done:?}");
                let (_, r) = covers(&s);
                let edge = |of: Rect| s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Rect(q) if q.rect == of && q.stroke.width == 1.0 => Some(q.stroke.color), _ => None }).last().expect("a cover's edge");
                let whole = egui::Color32::WHITE.gamma_multiply(0.10);
                assert_eq!((edge(r[0]), edge(r[1]), edge(r[2])), (whole, whole.gamma_multiply(0.78), whole.gamma_multiply(0.78)), "playing: {playing}");
            }
            // The song playing is ringed, off its cover and off the panel's own edge.
            let ring = s.shapes.iter().find_map(|c| match &c.shape { egui::Shape::Rect(q) if q.stroke.width == 1.5 && q.rect == r[0].expand(3.5) => Some(q.clone()), _ => None }).expect("a ring round the song playing");
            assert_eq!((ring.stroke.width, ring.corner_radius.nw), (1.5, 11));
            assert!(ring.rect.right() < wide.x - 4.0 - 1.0 && ring.rect.left() > wide.x - 80.0 + 4.0 + 1.0);
            // Pointed at, a song to come has a plate under it, a scrim over it and a bare
            // triangle: no disc.
            let at = r[2].center();
            for _ in 0..3 {
                s.point(wide, at);
            }
            let on: Vec<&egui::Shape> = s.shapes.iter().map(|c| &c.shape).filter(|sh| (sh.visual_bounding_rect().center() - at).length() < 4.0).collect();
            assert!(on.iter().any(|sh| matches!(sh, egui::Shape::Rect(q) if q.rect.width() == 52.0 && q.fill == super::pal().hover && q.corner_radius.nw == 12)), "the plate");
            assert!(on.iter().any(|sh| matches!(sh, egui::Shape::Rect(q) if q.rect.width() == 44.0 && q.fill == egui::Color32::from_black_alpha(145) && q.corner_radius.nw == 8)), "the scrim");
            let play = on.iter().find_map(|sh| match sh { egui::Shape::Path(q) if q.fill == egui::Color32::WHITE => Some(q.points.clone()), _ => None }).expect("the triangle");
            let play = Rect::from_points(&play);
            assert!((play.height() - 14.0).abs() < 0.1 && (play.center().x - at.x - 1.0).abs() < 0.6, "{play:?} on {at:?}");
            assert!(!on.iter().any(|sh| matches!(sh, egui::Shape::Circle(_))), "no disc");
            // It says what it is and which it is; clicked it has nothing more to say, until
            // the pointer moves.
            let numbers = |s: &Sweep| s.words().iter().filter(|t| t.text.starts_with('#') && t.text.len() > 1).count();
            assert_eq!((s.says("#2 "), numbers(&s)), (1, 1));
            s.click(wide, at);
            s.settle(wide);
            assert_eq!(numbers(&s), 0);
            s.point(wide, at + vec2(3.0, 0.0));
            s.settle(wide);
            assert_eq!(s.says("#2 "), 1);
        }
        // With one listener's face on it, the rail's covers are level with the library's.
        "faces" => {
            s.app.lib_rail = true;
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            let me = crate::along::party().unwrap().me;
            let faces = |s: &Sweep, id: &str| crate::party_anchors::anchor_for(&s.ctx, id).map(|a| a.rect);
            let party = crate::along::party().unwrap();
            let on_rail = faces(&s, &party.host.id).expect("on the rail");
            assert_eq!(on_rail.size(), vec2(19.0, 19.0));
            let friend = party.members.iter().find(|m| m.id != me).unwrap().id.clone();
            let beside = faces(&s, &friend).expect("beside its host");
            assert!(beside != on_rail && beside.center().x > on_rail.center().x && beside.center().y == on_rail.center().y, "{beside:?} {on_rail:?}");
            // (The library's + is level with it.)
            let plus = s.shapes.iter().find_map(|c| match &c.shape { egui::Shape::Circle(q) if q.radius == 18.0 && q.center.x < 84.0 => Some(q.center), _ => None }).unwrap();
            let last = faces(&s, &party.members[2].id).unwrap();
            assert!((on_rail.union(last).center().y - plus.y).abs() < 1.0, "{on_rail:?} {last:?} {plus:?}");
            s.app.toggle_party();
            s.settle(wide);
            let listed = faces(&s, &me).unwrap();
            assert!(listed.width() == 28.0 && listed.left() < wide.x - 100.0, "over the panel: {listed:?}");
            s.app.put_side(Side::Hidden);
            s.settle(wide);
            let corner = faces(&s, &me).unwrap();
            assert!(corner.bottom() < 62.0 && corner.width() == 22.0, "in the top bar: {corner:?}");
            assert_eq!(faces(&s, &friend), None);
            assert!(faces(&s, crate::party_anchors::PILL).is_some());
        }
        // Three in a party on the folded panel: their pictures, the way to invite one more and
        // the queue's covers, one under the other. It opens on the tab it was folded on.
        "people" => {
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            let party = crate::along::party().unwrap();
            assert_eq!((party.members.len(), party.unnamed), (2, 0));
            let all: Vec<Rect> = std::iter::once(&party.host).chain(&party.members).map(|m| crate::party_anchors::anchor_for(&s.ctx, &m.id).unwrap_or_else(|| panic!("{} is nowhere", m.name)).rect).collect();
            assert!(all.iter().all(|r| r.width() == 19.0) && all[0].min.y <= all[1].min.y, "{all:?}");
            assert!((0..3).all(|a| (0..a).all(|b| !all[a].intersects(all[b]))), "nobody's picture is under another's: {all:?}");
            let x = wide.x - 44.0;
            let (open, faces, invite) = (s.says_at(wide, x, "Open the party"), s.says_at(wide, x, "Party"), s.says_at(wide, x, "Invite someone"));
            assert!(open.y < all[0].top() && invite.y > all[2].bottom(), "{open:?} {all:?} {invite:?}");
            let covers = s.sized(44.0, 44.0, x - 1.0..x + 1.0);
            assert!(covers.len() > 3 && covers[0].top() > invite.y, "the song playing and those to come: {covers:?}");
            for chat in [false, true] {
                for at in [open, faces] {
                    s.app.side_chat = chat;
                    s.app.put_side(Side::Minimized);
                    s.settle(wide);
                    s.click(wide, at);
                    s.settle(wide);
                    assert_eq!((s.app.side, s.app.side_chat), (Side::Expanded, chat));
                    // The player bar's button folds it again: it was opened from there.
                    s.app.toggle_party();
                    s.settle(wide);
                    assert_eq!(s.app.side, Side::Minimized);
                }
            }
        }
        // In a party the panel is one: its heading, its buttons and who is here stay where
        // they are, to the pixel, whatever is chosen under them.
        "unified" => {
            use crate::party_chat::{self as chat, heard};
            let party = crate::along::party().unwrap();
            let ids: Vec<String> = std::iter::once(&party.host).chain(&party.members).map(|m| m.id.clone()).collect();
            for (size, saved) in [(wide, 290.0), (vec2(1600.0, 900.0), 360.0), (narrow, 290.0)] {
                s.app.side_w = saved;
                s.app.side_chat = false;
                s.app.queue_tab = 0;
                s.app.put_side(Side::Expanded);
                s.settle(size);
                s.app.set_side(true);
                s.point(size, pos2(300.0, 20.0));
                s.settle(size);
                let left = s.word("Listening party").expect("headed").left() - 20.0;
                let within = |s: &Sweep, what: &str| s.words().into_iter().filter(|t| t.text == what && t.rect.left() > left && t.rect.top() < 180.0).map(|t| t.rect).collect::<Vec<_>>();
                let top = |s: &Sweep| -> Vec<Rect> {
                    let faces = ids.iter().map(|id| crate::party_anchors::anchor_for(&s.ctx, id).unwrap_or_else(|| panic!("{id} is nowhere")).rect);
                    ["Listening party", crate::songs::MORE, "\u{f00d}", "Invite", "+1", "\u{f132}", "\u{f0f3}", "Queue", "Chat"].iter().flat_map(|w| {
                        let at = within(s, w);
                        assert_eq!(at.len(), 1, "{size:?}: {w:?} is there once: {at:?}");
                        at
                    }).chain(within(s, "\u{f105}")).chain(faces).collect()
                };
                let was = top(&s);
                // (Folded where its rail has room: not over a narrow page.)
                assert_eq!(within(&s, "\u{f105}").len(), usize::from(!s.app.queue_drawer), "{size:?}: its fold");
                assert!(ids.iter().all(|id| crate::party_anchors::anchor_for(&s.ctx, id).unwrap().rect.width() == 28.0));
                for (go, there, not) in [("For You", "Recent", "Say hi to the party"), ("Recent", "Up next", "Say hi to the party"), ("Chat", "Say hi to the party", "Up next"), ("Queue", "Recent", "Say hi to the party"), ("Up next", "Now playing", "Say hi to the party")] {
                    let at = s.words().into_iter().find(|t| t.text == go && t.rect.left() > left).unwrap_or_else(|| panic!("no {go}")).rect.center();
                    s.click(size, at);
                    // (From its very first frame, and once it stands still.)
                    assert_eq!(top(&s), was, "{size:?}, on {go}, at once");
                    s.point(size, pos2(300.0, 20.0));
                    s.settle(size);
                    assert_eq!(top(&s), was, "{size:?}, on {go}");
                    let says = |what: &str| s.words().iter().any(|t| t.text == what && t.rect.left() > left);
                    assert!(says(there) && !says(not) && !says("People") && !says("End party"), "{size:?}, on {go}");
                    assert_eq!(says("Now playing"), go == "Up next", "{size:?}, on {go}: the list is the one chosen");
                    // ("Up next" and "For You" are said once, by the lists to choose from.)
                    let count = |what: &str| s.words().iter().filter(|t| t.text.starts_with(what) && t.rect.left() > left).count();
                    let lists = usize::from(go != "Chat");
                    assert_eq!((count("Up next"), count("For You"), s.says("Next up"), s.says(" queued")), (lists, lists, 0, usize::from(go == "Up next")), "{size:?}, on {go}");
                }
                if s.app.queue_drawer {
                    s.app.set_side(false);
                    s.settle(size);
                }
            }
            s.app.side_w = 290.0;
            s.app.put_side(Side::Expanded);
            s.settle(wide);
            let glyph = |s: &Sweep, what: &str| s.words().into_iter().find(|t| t.text == what && t.rect.left() > wide.x - 290.0 && t.rect.top() < 180.0).unwrap_or_else(|| panic!("no {what:?}")).rect.center();
            // What the small buttons say.
            for (icon, says) in [("\u{f132}", "Chat moderation"), ("\u{f0f3}", "Mute chat alerts")] {
                for on_chat in [false, true] {
                    s.app.side_chat = on_chat;
                    s.settle(wide);
                    let at = glyph(&s, icon);
                    s.point(wide, at);
                    s.settle(wide);
                    assert!(s.word(says).is_some(), "{says}, on the chat: {on_chat}");
                }
            }
            chat::set_muted(true);
            s.settle(wide);
            let at = glyph(&s, "\u{f1f6}");
            s.point(wide, at);
            s.settle(wide);
            assert!(s.word("Unmute chat alerts").is_some());
            chat::set_muted(false);
            // Where one writes: the song playing goes along (none that is on this PC alone).
            let on = |s: &mut Sweep, uri: &str| {
                let song = Track { uri: uri.into(), name: "Low Tide".into(), artists: "Vela".into(), duration_ms: 200_000, ..Default::default() };
                s.app.player.as_ref().unwrap().seem_playing(vec![song], 0, 0, true);
                s.settle(wide);
            };
            for (uri, says) in [("youtube:NQabcdefghi", "Attach current song"), ("local:mine", "Play a track to attach it")] {
                on(&mut s, uri);
                let box_ = s.word("Message the party").unwrap();
                s.point(wide, pos2(box_.left() - 18.0, box_.center().y));
                s.settle(wide);
                assert!(s.word(says).is_some(), "{uri}: {says}");
                assert!(s.boxes().iter().any(|b| b.rect.size() == vec2(28.0, 28.0) && b.rect.contains(pos2(box_.left() - 18.0, box_.center().y)) && b.fill.a() > 0), "on a plate");
                let send = pos2(wide.x - 17.0 - 4.0 - 14.0, box_.center().y);
                s.point(wide, send);
                s.settle(wide);
                assert!(s.word("Send (Enter)").is_some());
                assert!(s.boxes().iter().any(|b| b.rect.size() == vec2(28.0, 28.0) && b.rect.contains(send) && b.fill.a() > 0), "on a plate");
            }
            // Its fold leaves the rail.
            let fold = glyph(&s, "\u{f105}");
            s.click(wide, fold);
            s.settle(wide);
            assert_eq!(s.app.side, Side::Minimized);
            s.app.put_side(Side::Expanded);
            s.settle(wide);
            // Its menu: ending it is there, last, and asked about; nowhere else.
            s.app.side_chat = false;
            s.settle(wide);
            assert_eq!(s.says("End party"), 0);
            let more = glyph(&s, crate::songs::MORE);
            s.click(wide, more);
            s.settle(wide);
            let lines = ["Party settings", "Party mode", "People (5)", "Hand over and leave", "End party"].map(|w| s.word(w).unwrap_or_else(|| panic!("no {w}")).center().y);
            assert!(lines.is_sorted(), "{lines:?}");
            let people = s.word("People (5)").unwrap().center();
            s.click(wide, people);
            s.settle(wide);
            assert!(s.word("Invite someone").is_some() && s.says("on an older noobify") == 1, "everyone, by name");
            s.key(wide, egui::Key::Escape);
            s.settle(wide);
            assert!(s.word("Invite someone").is_none() && s.app.side_open(), "gone with Escape, alone");
            let count = glyph(&s, "+1");
            s.click(wide, count);
            s.settle(wide);
            assert!(s.word("Invite someone").is_some());
            s.click(wide, count);
            s.settle(wide);
            assert!(s.word("Invite someone").is_none(), "its count shuts it too");
            s.click(wide, count);
            s.settle(wide);
            s.click(wide, pos2(500.0, 300.0));
            s.settle(wide);
            assert!(s.word("Invite someone").is_none(), "and a click elsewhere");
            // A click on someone opens their card, beside the panel.
            let face = crate::party_anchors::anchor_for(&s.ctx, &party.members[0].id).unwrap().rect;
            s.click(wide, face.center());
            s.settle(wide);
            assert!(crate::member_stats::is_open(&s.ctx));
            let mute = s.words().into_iter().find(|t| t.text == "\u{f086}" && t.rect.right() < wide.x - 290.0).expect("the host's say about them").rect.center();
            s.point(wide, mute);
            s.settle(wide);
            assert!(s.word("Mute in chat").is_some());
            s.click(wide, mute);
            s.settle(wide);
            assert_eq!(chat::rules().mutes, [party.members[0].id.clone()]);
            s.key(wide, egui::Key::Escape);
            s.settle(wide);
            assert!(!crate::member_stats::is_open(&s.ctx));
            // What is said shows beside them on each of the queue's lists, not over the chat.
            for list in 0..3 {
                s.app.queue_tab = list;
                s.settle(wide);
                heard(&serde_json::json!({"chat": {"id": format!("u{list}"), "from": party.members[2].id, "text": format!("said {list}")}}));
                s.draw(wide);
                s.draw(wide);
                let head = crate::party_anchors::anchor_for(&s.ctx, &party.members[2].id).unwrap().rect;
                let said = s.words().into_iter().find(|t| t.text.contains(&format!("said {list}"))).expect("said").rect;
                assert!(said.right() < wide.x - 290.0 && said.bottom() < head.top() && head.left() < wide.x - 250.0, "{said:?} by {head:?}");
                (0..40).for_each(|_| s.draw(wide));
            }
            // The player bar's two buttons: the queue's goes to its tab, the party's to
            // whichever it was on, and each puts away what it shows.
            s.app.side_chat = true;
            s.settle(wide);
            s.app.toggle_queue();
            s.settle(wide);
            assert_eq!((s.app.side_open(), s.app.side_chat), (true, false));
            s.app.toggle_queue();
            s.settle(wide);
            assert!(!s.app.side_open());
            s.app.side_chat = true;
            s.app.toggle_party();
            s.settle(wide);
            assert_eq!((s.app.side_open(), s.app.side_chat), (true, true));
            s.app.toggle_party();
            s.settle(wide);
            assert!(!s.app.side_open());
            // Ending it is asked about, with others in it.
            s.app.toggle_party();
            s.settle(wide);
            let more = glyph(&s, crate::songs::MORE);
            s.click(wide, more);
            s.settle(wide);
            let end = s.word("End party").unwrap().center();
            s.click(wide, end);
            assert!(s.app.end_party_ask && crate::along::started());
        }
        // More than the row has room for: four, and a count of the rest, which holds their
        // places; ten at most, and then no way to invite another.
        "strip" => {
            let one = |n: usize| crate::along::Member { id: format!("m{n}"), name: format!("Friend {n}"), ..Default::default() };
            for (all, unnamed, count) in [(1, 0, None), (4, 0, None), (5, 0, Some("+1")), (6, 0, Some("+2")), (4, 2, Some("+2")), (10, 0, Some("+6"))] {
                let party = crate::along::Party { host: one(0), members: (1..all).map(one).collect(), unnamed, me: "m0".into(), ..Default::default() };
                for across in [218.0, 256.0, 326.0] {
                    let mut row = Rect::NOTHING;
                    for _ in 0..2 {
                        let app = &mut s.app;
                        let mut out = s.ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(across, 200.0))), ..Default::default() }, |ui| row = app.party_strip(ui, &party, true));
                        out.textures_delta.clear();
                        s.shapes = out.shapes;
                    }
                    let counts: Vec<String> = s.words().iter().filter(|t| t.text.starts_with('+') && t.text.len() > 1).map(|t| t.text.clone()).collect();
                    assert_eq!(counts, count.into_iter().map(str::to_owned).collect::<Vec<_>>(), "{all} and {unnamed}");
                    let at = |n: usize| crate::party_anchors::anchor_for(&s.ctx, &format!("m{n}")).unwrap_or_else(|| panic!("{n} of {all} is nowhere")).rect;
                    let places: Vec<Rect> = (0..all).map(at).collect();
                    assert!(places.iter().take(4).enumerate().all(|(n, r)| r.size() == vec2(28.0, 28.0) && r.left() == places[0].left() + 22.0 * n as f32), "{places:?}");
                    assert!(places.iter().skip(4).all(|r| *r == places[4] && r.left() > places[3].right()), "the rest are on their count: {places:?}");
                    let invite = s.word("Invite").unwrap();
                    assert!(places.iter().all(|r| row.contains_rect(*r) && r.right() < invite.left() - 16.0) && row.contains_rect(invite), "{across}: {places:?} {invite:?} in {row:?}");
                }
            }
        }
        // Someone at the door is seen on each of the party's tabs, under who is here, and
        // moves neither them nor the heading; let in by one click.
        "knock" => {
            let party = crate::along::party().unwrap();
            let top = |s: &Sweep| (s.word("Listening party").unwrap(), crate::party_anchors::anchor_for(&s.ctx, &party.host.id).unwrap().rect);
            let mut was = None;
            for (chat, list) in [(false, 0), (false, 1), (false, 2), (true, 0)] {
                (s.app.side_chat, s.app.queue_tab) = (chat, list);
                s.settle(wide);
                assert_eq!((s.says("Asking to join"), s.says("wants to listen along")), (1, 0), "on the chat: {chat}, list {list}");
                let (knock, tab) = (s.word("Asking to join").unwrap(), s.words().into_iter().find(|t| t.text == "Chat" && t.rect.left() > wide.x - 290.0).unwrap().rect);
                assert!(knock.top() > top(&s).1.bottom() && knock.bottom() < tab.top(), "between who is here and the tabs");
                assert_eq!(*was.get_or_insert(top(&s)), top(&s));
            }
            let asked = crate::along::requests();
            let yes = s.words().into_iter().find(|t| t.text == "\u{f00c}" && t.rect.left() > wide.x - 290.0).unwrap().rect.center();
            s.click(wide, yes);
            s.settle(wide);
            assert!(crate::along::requests().is_empty() && s.says("Asking to join") == 0);
            assert_eq!(crate::along::answers(), [(asked[0].id.clone(), true)], "they are told yes");
            assert_eq!(was, Some(top(&s)), "gone, they are where they were");
        }
        // Out of a party the panel is the queue's own three tabs, with nothing of a party's.
        "solo" => {
            s.app.put_side(Side::Expanded);
            for (n, heading) in [(0, "Now playing"), (1, "Queue"), (2, "Recent")] {
                s.app.queue_tab = n;
                s.settle(wide);
                let tabs = ["Queue", "For You", "Recent"].map(|w| s.words().into_iter().find(|t| t.text == w && t.rect.left() > wide.x - 290.0 && t.rect.top() < 100.0).unwrap_or_else(|| panic!("no {w}")).rect);
                assert!(tabs.windows(2).all(|t| t[0].right() < t[1].left() && t[0].center().y == t[1].center().y), "{tabs:?}");
                assert!(s.words().iter().any(|t| t.text == heading && t.rect.left() > wide.x - 290.0));
                assert_eq!((s.says("Next up  ·  "), s.says(" queued")), (usize::from(n == 0), 0));
                assert_eq!(s.words().iter().filter(|t| t.text == "For You" && t.rect.left() > wide.x - 290.0).count(), 1);
                for gone in ["Listening party", "Up next", "Chat", "Invite", "End party", "\u{f132}", "\u{f0f3}"] {
                    assert!(!s.words().iter().any(|t| t.text == gone && t.rect.left() > wide.x - 290.0), "{gone} in the queue");
                }
            }
        }
        // What a rail's buttons say, in one line: the words, and the key beside them.
        "tips" => {
            s.app.lib_rail = true;
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            for (what, key, x) in [("Queue", "Q", wide.x - 44.0), ("Library", "", 44.0)] {
                let head = s.says_at(wide, x, what).y;
                let near = |t: &&crate::poster::guard::Text| (t.rect.center().y - head).abs() < 30.0 && (t.rect.center().x - x).abs() > 44.0 && (t.rect.center().x - x).abs() < 200.0;
                let words = s.words();
                let said = words.iter().filter(near).find(|t| t.text == what).unwrap_or_else(|| panic!("no {what}"));
                let keys: Vec<_> = words.iter().filter(near).filter(|t| t.text.chars().count() == 1 && t.rect.left() > said.rect.right()).filter(|t| (t.rect.center().y - said.rect.center().y).abs() < 14.0).collect();
                assert_eq!(keys.iter().map(|t| t.text.as_str()).collect::<String>(), key, "{what}");
                assert!(keys.iter().all(|k| (k.rect.center().y - said.rect.center().y).abs() < 2.5 && k.rect.left() - said.rect.right() < 24.0), "{what} and its key are one line: {said:?} {keys:?}");
                // (Its frame is one line high.)
                let frame = s.boxes().iter().map(|q| q.rect).filter(|r| r.contains_rect(said.rect) && r.width() < 200.0).min_by(|a, b| a.height().total_cmp(&b.height())).expect("its frame");
                assert!(frame.height() < 38.0, "{what}: {frame:?}");
            }
        }
        // An edge dragged past the least the panel is left open at: what is in it stays where
        // it is from the panel's left side and as wide, softer; nothing is drawn through it, and
        // nothing the pointer passes lights up. The light on the edge is on its border alone.
        "give" => {
            s.app.lib_rail = false;
            s.app.put_side(Side::Expanded);
            (s.app.side_w, s.app.lib_w) = (252.0, 252.0);
            s.settle(wide);
            s.settle(wide);
            for left in [true, false] {
                let at = |reach: f32| pos2(if left { reach } else { wide.x - reach }, 510.0);
                let inside = if left { 0.0..232.0 } else { wide.x - 236.0..wide.x };
                // (From the panel's left side, where its lines begin: none is moved there, nor
                // its first letters cut off. What there is no room for is at the other end.)
                let placed = |s: &Sweep| -> Vec<(String, i32, i32)> {
                    let from = if left { 0.0 } else { wide.x - s.panel_w(wide, left) };
                    let told = s.words().iter().map(|t| (t.text.clone(), (t.rect.left() - from).round() as i32, t.rect.top() as i32)).filter(|(_, x, y)| (0..170).contains(x) && *y > 70 && (*y as f32) < wide.y - 120.0).collect::<Vec<_>>();
                    assert!(told.iter().all(|t| t.1 >= 12), "cut into from the left: {told:?}");
                    told
                };
                s.point(wide, at(252.0));
                s.point(wide, at(252.0));
                s.button(wide, at(252.0), true);
                s.settle(wide);
                // Every filled box there, by where it is up and down: a row pointed at has one.
                let lit = |s: &Sweep| -> Vec<(i32, i32)> { s.boxes().iter().filter(|q| inside.contains(&q.rect.center().x) && q.fill.a() > 0 && q.rect.width() > 100.0).map(|q| (q.rect.top() as i32, q.rect.height() as i32)).collect() };
                let (was, none_lit) = (placed(&s), lit(&s));
                assert!(was.len() > 6, "{was:?}");
                for reach in [240.0, 215.0, 190.0, 174.0] {
                    s.point(wide, at(reach));
                    s.settle(wide);
                    let w = s.panel_w(wide, left);
                    assert!((w - (252.0 - (252.0 - reach) / 4.0)).abs() < 0.6, "{w}");
                    assert_eq!(placed(&s), was, "at {reach}");
                    let ends = (70.0, wide.y - 104.0);
                    let more: Vec<_> = lit(&s).into_iter().filter(|q| !none_lit.contains(q)).collect();
                    assert!(more.is_empty(), "a row lit at {reach}: {more:?}");
                    for q in &s.boxes() {
                        if inside.contains(&q.rect.center().x) && q.fill.a() > 0 {
                            assert!(!(q.rect.width() <= 2.0 && q.rect.height() > 200.0), "a line through it at {reach}: {q:?}");
                        }
                    }
                    // The light on the edge: on the tile's border there, round both its
                    // corners, nowhere past it (but its softened last half pixel) and no
                    // further in than it is wide.
                    let tile = Rect::from_x_y_ranges(if left { 8.0..=w } else { wide.x - w..=wide.x - 8.0 }, ends.0..=ends.1);
                    let lights: Vec<&egui::Mesh> = s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Mesh(m) if m.texture_id == Default::default() && (m.calc_bounds().height() - tile.height()).abs() < 5.0 && m.calc_bounds().width() < tile.width() + 5.0 => Some(&**m), _ => None }).filter(|m| m.calc_bounds().center().distance(tile.center()) < 20.0).collect();
                    let [light] = lights[..] else { panic!("{} lights on its edge {tile:?}", lights.len()) };
                    let seen: Vec<_> = light.vertices.iter().filter(|v| v.color.a() > 0).collect();
                    // (A corner's middle is cut off by its roundness: that far in, at most.)
                    let off = |v: egui::Pos2| { let r = theme::RADIUS as f32; let c = tile.shrink(r); (v - v.clamp(c.min, c.max)).length() - r };
                    let on = |v: egui::Pos2| (-3.1..0.6).contains(&off(v));
                    assert!(seen.iter().all(|v| on(v.pos)), "{:?}", seen.iter().map(|v| (v.pos, off(v.pos))).find(|v| !on(v.0)));
                    let edge = if left { tile.right() } else { tile.left() };
                    assert!(seen.iter().all(|v| (v.pos.x - edge).abs() < 21.5), "only round the edge in the hand");
                    assert!(seen.iter().map(|v| v.color.a()).max() > Some(170));
                    assert!(seen.iter().any(|v| v.pos.y < tile.top() + 1.5) && seen.iter().any(|v| v.pos.y > tile.bottom() - 1.5), "round both corners");
                }
                assert!(s.app.side_pane.held() || s.app.lib_pane.held());
                s.button(wide, at(174.0), false);
                s.settle(wide);
                s.settle(wide);
                assert_eq!(s.panel_w(wide, left), 252.0);
                // (Let go of, the same place does light its row.)
                s.point(wide, at(150.0));
                s.settle(wide);
                assert!(lit(&s).iter().any(|q| !none_lit.contains(q)), "{:?}", lit(&s));
            }
        }
        // Both panels on the way to a narrow window and back: the side panel folds first,
        // then the library, then the one goes and then the other; what each was chosen to be
        // is what it is again.
        "ladder" => {
            #[derive(Clone, Copy, Debug, PartialEq)]
            enum Is { Open, Rail, Gone }
            use Is::*;
            // (With no panel at a side, the tile there is the page's.)
            let is = |s: &mut Sweep, w: f32| {
                let size = vec2(w, 800.0);
                s.settle(size);
                s.settle(size);
                [true, false].map(|left| match s.panel_w(size, left) { 80.0 => Rail, w if (239.0..=360.0).contains(&w) => Open, w if w > 500.0 => Gone, w => panic!("{w} wide") })
            };
            // (The demo's party opens over a narrow page by itself.)
            s.app.queue_drawer = false;
            let widths = [1400.0, 1200.0, 1050.0, 880.0, 720.0, 560.0, 720.0, 880.0, 1050.0, 1200.0, 1400.0];
            // (Down to the narrowest: each way back is the way there.)
            let there = [
                (Side::Expanded, false, [[Open, Open], [Open, Rail], [Rail, Rail], [Rail, Rail], [Rail, Gone], [Gone, Gone]]),
                (Side::Minimized, false, [[Open, Rail], [Open, Rail], [Rail, Rail], [Rail, Rail], [Rail, Gone], [Gone, Gone]]),
                (Side::Hidden, false, [[Open, Gone], [Open, Gone], [Open, Gone], [Rail, Gone], [Rail, Gone], [Gone, Gone]]),
                (Side::Expanded, true, [[Rail, Open], [Rail, Rail], [Rail, Rail], [Rail, Rail], [Rail, Gone], [Gone, Gone]]),
            ];
            for (side, folded, there) in there {
                for party in [false, true] {
                    (s.app.lib_rail, s.app.side_party) = (folded, party);
                    s.app.put_side(side);
                    for (n, w) in widths.into_iter().enumerate() {
                        assert_eq!(is(&mut s, w), there[n.min(10 - n)], "{side:?}, library folded: {folded}, at {w}, step {n}");
                        assert_eq!((s.app.side, config::load().side, s.app.lib_rail), (side, Some(side), folded), "{w}: nobody chose otherwise");
                    }
                }
            }
            // Opened over the page and shut again, by its button, it is what it was: there, and
            // on a wider window.
            s.app.side_party = false;
            s.app.lib_rail = false;
            for (side, there, wider) in [(Side::Expanded, Rail, Open), (Side::Minimized, Rail, Rail), (Side::Hidden, Gone, Gone)] {
                s.app.put_side(side);
                is(&mut s, 1050.0);
                let library = is(&mut s, 1050.0)[0];
                s.app.toggle_queue();
                assert_eq!((is(&mut s, 1050.0), s.app.side_open(), s.app.queue_drawer), ([library, Gone], true, true), "{side:?}: open over the page");
                s.app.toggle_queue();
                assert_eq!((is(&mut s, 1050.0), s.app.side), ([library, there], side));
                assert_eq!(is(&mut s, 1400.0)[1], wider, "{side:?}");
            }
            // From the rail's own button too: it is the one panel, over the page.
            let small = vec2(1050.0, 800.0);
            s.app.put_side(Side::Expanded);
            is(&mut s, 1050.0);
            let party = s.says_at(small, 1006.0, "Party");
            s.click(small, party);
            assert!(is(&mut s, 1050.0)[1] == Gone && s.app.side_open() && s.app.queue_drawer);
            s.app.toggle_party();
            assert_eq!((is(&mut s, 1050.0), s.app.side, s.app.queue_drawer), ([Rail, Rail], Side::Expanded, false));
            // Opened there, and the window gets its room back: it is beside the page, and its
            // button puts it away with no drawer left over.
            s.click(small, party);
            assert_eq!(is(&mut s, 1050.0)[1], Gone);
            assert_eq!(is(&mut s, 1400.0)[1], Open);
            s.app.toggle_party();
            assert_eq!((is(&mut s, 1400.0)[1], s.app.side, s.app.queue_drawer), (Gone, Side::Hidden, false));
            // One that was put away and only opened over the page takes no room from the
            // library, in the first frame of a narrower window as in every one after.
            s.app.put_side(Side::Hidden);
            is(&mut s, 1050.0);
            s.app.toggle_queue();
            is(&mut s, 1400.0);
            for _ in 0..3 {
                s.draw(vec2(1050.0, 800.0));
                assert!(!s.app.lib_narrow);
            }
        }
        // More in the party than the queue's rail has faces for: those it only counts have
        // their place there too, on the count.
        "crowd" => {
            s.app.put_side(Side::Minimized);
            s.settle(wide);
            let party = crate::along::party().unwrap();
            assert!(1 + party.members.len() + party.unnamed > 4, "{} {}", party.members.len(), party.unnamed);
            let at = |id: &str| crate::party_anchors::anchor_for(&s.ctx, id).map(|a| a.rect);
            let (host, first, second) = (at(&party.host.id).unwrap(), at(&party.members[0].id).unwrap(), at(&party.members[1].id).unwrap());
            let rest: Vec<Option<Rect>> = party.members[2..].iter().map(|m| at(&m.id)).collect();
            let count = rest[0].expect("on the count");
            assert!(rest.iter().all(|r| *r == Some(count)), "{rest:?}");
            assert!(count.width() == 19.0 && count.right() < wide.x && first.top() == host.top() && first.left() > host.right() && second.left() == host.left() && second.top() > host.bottom() && count.min == pos2(first.left(), second.top()), "{host:?} {first:?} {second:?} {count:?}");
        }
        // A list's scrollbar shows while the list is pointed at, beside what is in it: that
        // stays as wide.
        "bars" => {
            s.app.put_side(Side::Expanded);
            s.settle(wide);
            // Each list's: its place, and how strong its handle is.
            let bars = |s: &Sweep| -> Vec<(i32, u8)> {
                let mut all: Vec<(i32, u8)> = s.boxes().iter().filter(|q| (2.9..12.0).contains(&q.rect.width()) && q.rect.height() > 23.0 && q.rect.top() > 80.0 && q.rect.right() > wide.x - 16.0).map(|q| (q.rect.right() as i32, q.fill.a())).collect();
                all.sort_by_key(|b| std::cmp::Reverse(b.1));
                all
            };
            let rows = |s: &Sweep| -> Vec<(String, i32)> { s.words().iter().filter(|t| t.rect.left() > wide.x - 280.0 && t.rect.top() > 440.0 && t.rect.bottom() < 690.0).map(|t| (t.text.clone(), t.rect.left() as i32)).collect() };
            s.point(wide, pos2(700.0, 30.0));
            s.settle(wide);
            let (away, was) = (bars(&s), rows(&s));
            assert!(!away.is_empty() && away.iter().all(|b| b.1 == 0), "{away:?}");
            s.point(wide, pos2(wide.x - 200.0, 600.0));
            s.settle(wide);
            let over = bars(&s);
            assert!(over[0].1 > 60, "{over:?}");
            assert!(was.len() > 4 && was.iter().all(|w| w.0.chars().count() < 3 || rows(&s).contains(w)), "{was:?} {:?}", rows(&s));
        }
        // The edges of the five tiles are lit together: while a song plays, and in Party Mode,
        // each on its tile's own outer edge, and nothing in any of them moves for it.
        "rims" => {
            s.app.lib_rail = false;
            s.app.put_side(Side::Expanded);
            // (Said before each frame: the player has a mind of its own.)
            let mut song = false;
            macro_rules! draw { () => { s.app.player.as_ref().unwrap().state.locked().playing = song; s.draw(wide); } }
            macro_rules! settle { () => { for _ in 0..6 { draw!(); } } }
            let rims = |s: &Sweep| -> Vec<egui::epaint::RectShape> {
                s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Rect(r) if r.fill.a() == 0 && r.stroke_kind == egui::StrokeKind::Inside && r.corner_radius == theme::RADIUS.into() && r.rect.width() > 60.0 && r.rect.height() > 40.0 && r.stroke.color.a() > 0 => Some(r.clone()), _ => None }).filter(|r| tiles_of(s).iter().any(|t| *t == r.rect)).collect()
            };
            fn tiles_of(s: &Sweep) -> Vec<Rect> {
                let fill = theme::tile_fill(&super::pal());
                s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Rect(r) if r.fill == fill && r.corner_radius == theme::RADIUS.into() && r.stroke.width == 1.0 && r.rect.width() > 60.0 && r.rect.height() > 40.0 => Some(r.rect), _ => None }).collect()
            }
            let placed = |s: &Sweep| -> Vec<(String, i32, i32)> { s.words().iter().filter(|t| t.rect.top() < 62.0 || t.rect.left() < 230.0 && t.rect.bottom() < wide.y - 100.0).map(|t| (t.text.clone(), t.rect.left() as i32, t.rect.top() as i32)).collect() };
            settle!();
            assert_eq!((tiles_of(&s).len(), rims(&s).len()), (5, 0), "{:?}", tiles_of(&s));
            let was = (tiles_of(&s), placed(&s));
            assert!(was.1.len() > 6);
            for (party, plays, still) in [(false, true, false), (true, false, false), (true, true, false), (true, true, true), (false, true, true)] {
                crate::hue::set_party(party);
                theme::set_still(&s.ctx, still);
                song = plays;
                settle!();
                let got = rims(&s);
                let what = format!("party {party}, playing {plays}, still {still}");
                assert_eq!((tiles_of(&s), placed(&s)), was, "{what}: something moved");
                let mut on: Vec<Rect> = got.iter().map(|r| r.rect).collect();
                let mut all = was.0.clone();
                (on.sort_by(|a, b| a.min.x.total_cmp(&b.min.x).then(a.min.y.total_cmp(&b.min.y))), all.sort_by(|a, b| a.min.x.total_cmp(&b.min.x).then(a.min.y.total_cmp(&b.min.y))));
                assert_eq!(on, all, "{what}: one edge to a tile, on it");
                let accent = super::pal().accent;
                assert!(!still || !theme::turning(), "with motion reduced the colours rest");
                for r in &got {
                    assert_eq!((r.stroke.width, r.stroke.color), (crate::feel::LIT, accent), "{what}: {:?}", r.rect);
                }
            }
            // It comes on softly; with motion reduced, at once.
            crate::hue::set_party(false);
            s.step = 0.05;
            for still in [false, true] {
                theme::set_still(&s.ctx, still);
                song = false;
                settle!();
                settle!();
                song = true;
                draw!();
                draw!();
                let hero = rims(&s).iter().map(|r| r.stroke.color.a()).max().unwrap_or(0);
                assert_eq!(hero == 255, still, "{hero}");
            }
        }
        // The five tiles have one edge between them, at rest and lit (Dark, Light and Clear):
        // the player bar's. All of each is on its own tile and seen, none of it cut by the
        // window or by the place it is drawn in.
        "shell" => {
            let gap = theme::GAP as f32;
            let sides = [(Side::Expanded, false), (Side::Minimized, true)];
            for (id, size) in [(1u8, vec2(1280.0, 720.0)), (3, vec2(1920.0, 1080.0)), (6, vec2(1500.0, 801.0))] {
                let ctx = s.ctx.clone();
                s.app.set_theme(&ctx, id);
                let to = theme::compute_with(&config::load().theme_colors).palette;
                let worn = (0..200).any(|_| {
                    s.draw(size);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    super::pal().bg == to.bg && super::pal().tile == to.tile
                });
                assert!(worn, "theme {id} came in");
                for ((side, rail), nav) in sides.into_iter().flat_map(|a| [(a, Nav::Settings), (a, Nav::Liked)]) {
                    s.app.put_side(side);
                    s.app.lib_rail = rail;
                    s.app.open(&ctx, nav);
                    for (party, plays, still) in [(false, false, false), (true, false, false), (false, true, false), (true, true, true)] {
                        crate::hue::set_party(party);
                        theme::set_still(&s.ctx, still);
                        for _ in 0..8 {
                            s.app.player.as_ref().unwrap().state.locked().playing = plays;
                            s.draw(size);
                        }
                        let what = format!("theme {id}, {side:?}, {}, party {party}, playing {plays}, still {still}", s.app.page.label);
                        let of = |fill: egui::Color32| -> Vec<(egui::epaint::RectShape, Rect)> {
                            s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Rect(r) if r.fill == fill && r.corner_radius == theme::RADIUS.into() && r.stroke.width > 0.0 && r.stroke.color.a() > 0 && r.rect.width() > 60.0 && r.rect.height() > 40.0 => Some((r.clone(), c.clip_rect)), _ => None }).collect()
                        };
                        let tiles = of(theme::tile_fill(&super::pal()));
                        assert_eq!(tiles.len(), 5, "{what}: {tiles:?}");
                        let lit: Vec<_> = of(egui::Color32::TRANSPARENT).into_iter().filter(|(r, _)| tiles.iter().any(|(t, _)| t.rect == r.rect)).collect();
                        assert_eq!(lit.len(), if party || plays { 5 } else { 0 }, "{what}: one lit edge to a tile, on all of it");
                        assert!(lit.iter().all(|(r, _)| (r.stroke.width, r.stroke.color) == (1.5, super::pal().accent)), "{what}: {lit:?}");
                        let window = Rect::from_min_size(pos2(0.0, 0.0), size);
                        for edges in [&tiles, &lit] {
                            let Some((bar, _)) = edges.iter().max_by(|a, b| a.0.rect.top().total_cmp(&b.0.rect.top())) else { continue };
                            for (r, clip) in edges {
                                assert_eq!((r.stroke.width, r.stroke.color), (bar.stroke.width, bar.stroke.color), "{what}: {:?} has not the player bar's edge", r.rect);
                                assert_eq!(r.stroke_kind, egui::StrokeKind::Inside, "{what}: {:?}", r.rect);
                                assert!(clip.contains_rect(r.rect) && window.shrink(2.0).contains_rect(r.rect), "{what}: {:?} is cut by {clip:?}", r.rect);
                            }
                        }
                        // As far from each other as from the window's sides.
                        let close = |a: f32, b: f32| (a - b).abs() < 0.51;
                        for (t, _) in &tiles {
                            let to = |from: f32, side: f32, next: &dyn Fn(&Rect) -> Option<f32>| tiles.iter().filter_map(|(o, _)| next(&o.rect)).chain([(side - from).abs()]).fold(f32::MAX, f32::min);
                            let r = t.rect;
                            let right = to(r.right(), size.x, &|o| (o.left() > r.right() && o.y_range().intersects(r.y_range())).then(|| o.left() - r.right()));
                            let left = to(r.left(), 0.0, &|o| (o.right() < r.left() && o.y_range().intersects(r.y_range())).then(|| r.left() - o.right()));
                            let under = to(r.bottom(), size.y, &|o| (o.top() > r.bottom() && o.x_range().intersects(r.x_range())).then(|| o.top() - r.bottom()));
                            assert!(close(left, gap) && close(right, gap) && close(under, gap), "{what}: {r:?} has {left}, {right} and {under} round it");
                        }
                    }
                }
            }
            // A panel's edge pointed at is lit on its tile too, not over the gap beside it.
            let size = vec2(1500.0, 800.0);
            s.app.lib_rail = false;
            s.app.put_side(Side::Expanded);
            s.settle(size);
            let w = s.panel_w(size, true);
            s.point(size, pos2(w + 2.0, 300.0));
            s.settle(size);
            let tile = Rect::from_min_max(pos2(gap, 62.0 + gap), pos2(w, size.y - 96.0 - gap));
            let near: Vec<Rect> = s.shapes.iter().filter_map(|c| if let egui::Shape::Mesh(m) = &c.shape { Some(m.calc_bounds()) } else { None }).filter(|r| (r.right() - tile.right()).abs() < 4.0 && (r.top() - tile.top()).abs() < 4.0 && (r.bottom() - tile.bottom()).abs() < 4.0).collect();
            // (Its softened last half pixel is past it, as every edge's is.)
            assert!(!near.is_empty() && near.iter().all(|r| tile.expand(0.6).contains_rect(*r)), "{near:?} on {tile:?}");
        }
        // Every corner, density and border there is, each of the parts with its own too: five
        // tiles still, as far apart as was asked, in the window, and none over another.
        "feel" => {
            use crate::feel::{self, CORNERS, DENSITY, EDGES, Feel};
            let ctx = s.ctx.clone();
            s.app.put_side(Side::Expanded);
            s.app.lib_rail = false;
            let radii = CORNERS.map(|c| c.1).into_iter().chain([0, feel::RADIUS_MOST]);
            let gaps: Vec<u8> = DENSITY.map(|d| d.1).into_iter().chain([0, feel::GAP_MOST]).collect();
            for (n, radius) in radii.enumerate() {
                for (m, gap) in gaps.iter().copied().enumerate() {
                    let edge = EDGES[(n + m) % 4].1;
                    let mut now = Feel { radius, gap, edge, width: [10, 40, 5][m % 3], ..Default::default() };
                    now.edges[n % 5] = Some(EDGES[m % 4].1);
                    now.solid[m % 5] = Some(100);
                    config::update(|c| c.feel = now);
                    feel::show(now);
                    theme::style(&ctx, super::pal());
                    for (size, nav) in [(vec2(1280.0, 720.0), Nav::Home), (vec2(1920.0, 1080.0), Nav::Liked), (vec2(1000.0, 640.0), Nav::Settings)] {
                        s.app.open(&ctx, nav);
                        s.settle(size);
                        let what = format!("{now:?} at {size:?}");
                        let tiles: Vec<Rect> = s.boxes().iter().filter(|r| r.corner_radius == radius.into() && r.fill.a() > 0 && r.stroke.width == 1.0 && r.rect.width() > 30.0 && r.rect.height() > 40.0 && (r.rect.height() > 300.0 || r.rect.width() > 700.0)).map(|r| r.rect).collect();
                        assert_eq!(tiles.len(), 5, "{what}: {tiles:?}");
                        let window = Rect::from_min_size(pos2(0.0, 0.0), size).shrink(f32::from(gap) / 2.0 - 0.6);
                        for (i, t) in tiles.iter().enumerate() {
                            assert!(window.contains_rect(*t), "{what}: {t:?} is off the window");
                            for o in &tiles[i + 1..] {
                                let far = (o.left() - t.right()).max(t.left() - o.right()).max(o.top() - t.bottom()).max(t.top() - o.bottom());
                                assert!((far - f32::from(gap)).abs() < 1.1 || far > f32::from(gap), "{what}: {t:?} and {o:?} are {far} apart");
                            }
                        }
                    }
                }
            }
        }
        // Appearance as it is used: the chips, the parts folded and open, the theme's text
        // typed in, wrong, undone; and all of it said where it is set.
        "appearance" => {
            use crate::feel;
            let ctx = s.ctx.clone();
            config::update(|c| (c.theme, c.backdrop) = (1, Behind::Theme));
            let size = vec2(1280.0, 3400.0);
            s.app.open(&ctx, Nav::Settings);
            s.settle(size);
            let to = |s: &mut Sweep, name: &str| {
                let at = s.words().iter().find(|t| t.text == name).unwrap_or_else(|| panic!("no {name}")).rect.center();
                s.click(size, at);
                for _ in 0..12 {
                    s.settle(size);
                }
            };
            // What says `name` beside or under the row called `row`.
            let chip = |s: &mut Sweep, row: &str, name: &str| {
                let of = s.words().into_iter().find(|t| t.text == row).unwrap_or_else(|| panic!("no {row}")).rect;
                let at = s.words().into_iter().filter(|t| t.text == name && t.rect.top() > of.top() - 30.0).min_by(|a, b| (a.rect.top() - of.top()).abs().total_cmp(&(b.rect.top() - of.top()).abs())).unwrap_or_else(|| panic!("no {name} by {row}")).rect.center();
                s.click(size, at);
                s.settle(size);
            };
            to(&mut s, "Appearance");
            assert_eq!((s.says("Same"), s.says("Edit theme JSON"), s.says("Yours, on every theme")), (0, 0, 0), "it starts simple");
            chip(&mut s, "Corners", "Pill");
            chip(&mut s, "Density", "Compact");
            chip(&mut s, "Section borders", "Glow");
            let feel = config::load().feel;
            assert_eq!((feel.radius, feel.gap, feel.edge), (16, 4, feel::Edge::Glow));
            assert_eq!(s.says("Yours, on every theme: corners, density, borders"), 1);
            // The same in the theme's text, and what is typed there on the chips.
            let more = s.words().into_iter().find(|t| t.text == "\u{b7}\u{b7}\u{b7}").expect("the rest of the theme's").rect.center();
            s.click(size, more);
            s.settle(size);
            to(&mut s, "Edit theme JSON");
            let typed = |s: &mut Sweep, text: &str| {
                let at = s.words().into_iter().find(|t| t.text.starts_with("{\n")).expect("the text").rect.left_top() + vec2(30.0, 30.0);
                s.click(size, at);
                s.events = vec![egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }, egui::Event::Paste(text.into())];
                s.draw(size);
                s.settle(size);
            };
            assert_eq!((s.says("\"radius\": 16"), s.says("\"border\": \"glow\"")), (1, 1));
            typed(&mut s, "{\n \"radius\": 900, \"gap\": 14, \"borders\": { \"left\": \"off\" }, \"border\": \"glow\" }");
            let feel = config::load().feel;
            assert_eq!((feel.radius, feel.gap, feel.edges[1]), (feel::RADIUS_MOST, 14, Some(feel::Edge::Off)));
            assert_eq!(s.says("radius goes from 0 to 24: 24 is used"), 1);
            typed(&mut s, "{\n \"radius\": }");
            assert_eq!((config::load().feel, s.says("Line 2: ")), (feel, 1), "text that doesn't read changes nothing, and says where");
            chip(&mut s, "Edit theme JSON", "Undo");
            assert_eq!((s.says("Line 2: "), config::load().feel), (0, feel), "back to what last read");
            chip(&mut s, "Edit theme JSON", "Undo");
            assert_eq!((config::load().feel.radius, config::load().feel.gap, config::load().feel.edges), (16, 4, [None; 5]));
            // A chip while the text is open is in the text.
            chip(&mut s, "Corners", "Sharp");
            s.settle(size);
            assert_eq!(s.says("\"radius\": 2,"), 1);
            chip(&mut s, "Edit theme JSON", "Reset overrides");
            assert!(config::load().feel.is_default() && s.says("Yours, on every theme") == 0);
            // (And back, from the line under the theme.)
            chip(&mut s, "Theme", "Undo");
            assert_eq!(config::load().feel.radius, 2);
            // Asked for from up at the theme, the text is on screen, with room to read it: it
            // was four lines high low on a page, and scrolled past.
            chip(&mut s, "Edit theme JSON", "Close");
            let size = vec2(1280.0, 720.0);
            for name in ["Appearance", "\u{b7}\u{b7}\u{b7}", "Edit theme JSON"] {
                let at = s.words().iter().find(|t| t.text == name).unwrap_or_else(|| panic!("no {name}")).rect.center();
                s.click(size, at);
                for _ in 0..12 {
                    s.settle(size);
                }
            }
            let shown = s.shapes.iter().find_map(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text().starts_with("{\n")).then_some(c.clip_rect)).expect("the text");
            assert!(shown.height() > 250.0 && Rect::from_min_size(pos2(0.0, 0.0), size).contains_rect(shown), "{shown:?}");
        }
        // The dialogs of a card and a mix, whole at every size, and a mix worn and undone.
        "mix" => {
            let ctx = s.ctx.clone();
            config::update(|c| (c.theme, c.backdrop) = (1, Behind::Theme));
            for size in [vec2(1280.0, 720.0), vec2(700.0, 520.0)] {
                for mix in [false, true] {
                    if mix { s.app.ask_mix() } else { s.app.ask_card() }
                    for _ in 0..60 {
                        s.draw(size);
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    let yes = s.words().into_iter().rfind(|t| t.text == if mix { "Mix" } else { "Save card\u{2026}" }).expect("a yes").rect;
                    assert!(Rect::from_min_size(pos2(0.0, 0.0), size).contains_rect(yes), "{size:?}: {yes:?}");
                    s.key(size, egui::Key::Escape);
                    s.settle(size);
                    assert!(!s.app.studio.asks());
                }
            }
            s.app.ask_mix();
            let size = vec2(1280.0, 720.0);
            s.settle(size);
            let at = s.word("Pick a theme").unwrap().center();
            s.click(size, at);
            s.settle(size);
            let at = s.word("Sakura").expect("every theme to pick from").center();
            s.click(size, at);
            for _ in 0..40 {
                s.draw(size);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(s.says("Take its"), 1, "{:?}", s.words().iter().map(|t| (t.text.clone(), t.rect)).collect::<Vec<_>>());
            // (The dialog's own, drawn over the bar's button of that name.)
            let at = s.words().into_iter().rfind(|t| t.text == "Mix").unwrap().rect.center();
            s.click(size, at);
            s.settle(size);
            assert_eq!((config::load().theme, s.app.studio.asks()), (8, false));
            s.app.relayer(&ctx, crate::layers::undo);
            assert_eq!(config::load().theme, 1);
        }
        // What asks for trust, each as it is on the screen, is in the font built into noobify
        // with another one picked, and nothing beside it is.
        "trust" => {
            let ctx = s.ctx.clone();
            let size = vec2(1280.0, 3400.0);
            let seen = serde_json::json!({ "version": "99.0.0", "url": "https://noobify.xyz/a.exe", "sha256": "0".repeat(64), "notes": "" });
            let mut all = serde_json::to_value(config::load()).unwrap();
            all.as_object_mut().unwrap().extend(serde_json::json!({ "font_name": "Outfit", "update_auto": false, "update_seen": seen }).as_object().unwrap().clone());
            let cfg: config::Config = serde_json::from_value(all).unwrap();
            config::update(|c| *c = cfg);
            crate::update::start(&ctx);
            let fonts = |s: &Sweep, words: &str| -> Vec<egui::FontFamily> {
                let of = s.shapes.iter().filter_map(|c| if let egui::Shape::Text(t) = &c.shape { Some(&t.galley.job) } else { None }).filter(|j| j.text.contains(words));
                of.flat_map(|j| j.sections.iter().map(|part| part.format.font_id.family.clone())).collect()
            };
            let safe = |s: &Sweep, words: &str| {
                let all = fonts(s, words);
                assert!(!all.is_empty() && all.iter().all(|f| *f == egui::FontFamily::Name(theme::TRUSTED.into())), "{words:?}: {all:?}");
            };
            s.settle(size);
            assert!(fonts(&s, "Your Library").iter().all(|f| *f != egui::FontFamily::Name(theme::TRUSTED.into())));
            safe(&s, "99.0.0");
            safe(&s, "Dismiss");
            s.app.open(&ctx, Nav::Settings);
            s.settle(size);
            let at = s.words().into_iter().find(|t| t.text == "Updates").expect("the updates' chapter").rect.center();
            s.click(size, at);
            for _ in 0..12 {
                s.settle(size);
            }
            safe(&s, "noobify v");
            safe(&s, "Send feedback");
            s.app.open_feedback(None);
            s.settle(size);
            safe(&s, "Goes straight to noobify's developer");
            safe(&s, "Include technical details");
            s.key(size, egui::Key::Escape);
            s.settle(size);
            let press = |s: &mut Sweep, words: &str| {
                let at = s.words().into_iter().find(|t| t.text == words).unwrap_or_else(|| panic!("no {words}")).rect.center();
                s.click(size, at);
                s.settle(size);
            };
            press(&mut s, "Send report\u{2026}");
            safe(&s, "Send crash report");
            safe(&s, "What were you doing?");
            s.key(size, egui::Key::Escape);
            s.settle(size);
            safe(&s, "Choose the noobify to run");
            let card = config::dir().join("trust-card.png");
            std::fs::write(&card, crate::pack::card(&crate::themes::Look { theme: 8, ..Default::default() }, "Card", "", &Default::default()).unwrap()).unwrap();
            s.app.open_theme_file(&ctx, card);
            for _ in 0..80 {
                s.draw(size);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            safe(&s, "Add this theme?");
            safe(&s, "Add and use");
        }
        // The switch is there over all but the theme's own background, and is a switch.
        "match" => {
            let ctx = s.ctx.clone();
            let size = vec2(1280.0, 3400.0);
            assert_eq!(Behind::Glass.ground(6), crate::theme::Ground::Glass, "seen through here");
            s.app.open(&ctx, Nav::Settings);
            s.settle(size);
            let at = s.word("Appearance").unwrap().center();
            s.click(size, at);
            for theme in [6, 1, 3] {
                for backdrop in Behind::ALL {
                    config::update(|c| (c.theme, c.backdrop, c.picture_colors) = (theme, backdrop, false));
                    for _ in 0..12 {
                        s.settle(size);
                    }
                    let row = s.word("Match wallpaper colors");
                    assert_eq!(row.is_some(), backdrop != Behind::Theme, "{theme} over {backdrop:?}");
                    if let Some(row) = row {
                        let right = s.word("Backdrop").unwrap().left() + 638.0;
                        s.click(size, pos2(right - 18.0, row.center().y + 9.0));
                        assert!(config::load().picture_colors, "{theme} over {backdrop:?}: switched on");
                    }
                }
            }
        }
        // A theme sent: its note and its wallpaper are there to write and to take off, and
        // one from anyone says what it goes with and what can be done about that.
        "goes" => {
            use super::studio::{Seen, Studio};
            use crate::wall::{Extras, Now, Wall};
            let ctx = s.ctx.clone();
            let sky = Wall::read(&serde_json::json!({ "workshop_id": "1234567890", "title": "Quiet sky" })).unwrap();
            let sends = |s: &mut Sweep, note: &str, link: Option<Now>| {
                s.app.studio = Studio::Card { name: "Mine".into(), author: String::new(), note: note.into(), link, seen: Seen::default() };
                s.settle(wide);
            };
            let has = |s: &Sweep| if let Studio::Card { link, .. } = &s.app.studio { link.is_some() } else { panic!("the dialog is gone") };
            sends(&mut s, "", Some(Now::Shared(sky.clone())));
            let pill = s.word("Wallpaper Engine: Quiet sky").expect("the wallpaper, attached");
            assert!(s.says("A note for whoever gets it") == 1 && s.says("Your wallpaper won't be sent") == 0 && has(&s));
            // (How far its buttons are under its last words.)
            let under = |s: &Sweep| {
                let last = s.words().into_iter().filter(|t| t.text.contains("Only share pictures")).map(|t| t.rect.bottom()).next().expect("its last words");
                s.word("Save card\u{2026}").unwrap().top() - last
            };
            let before = under(&s);
            let cross = s.words().into_iter().find(|t| t.text == "\u{f00d}" && t.rect.left() > pill.right() && (t.rect.center().y - pill.center().y).abs() < 3.0).expect("its cross").rect.center();
            s.click(wide, cross);
            s.settle(wide);
            assert!(!has(&s) && s.says("Wallpaper Engine") == 0, "taken off");
            assert!((under(&s) - before).abs() < 1.5, "and no room is left where it was: {} was {before}", under(&s));
            sends(&mut s, "", Some(Now::Local("My loop".into())));
            let said = |s: &Sweep, what: &str| s.words().into_iter().find(|t| t.text.contains(what)).unwrap_or_else(|| panic!("no {what}")).rect;
            assert_eq!((s.says("Your wallpaper won't be sent. \u{201c}My loop\u{201d}"), s.says("Wallpaper Engine: ")), (1, 0));
            let below = said(&s, "Save card").top() - said(&s, "Your wallpaper won't be sent").bottom();
            assert!((0.0..40.0).contains(&below), "the button is right under it: {below}");
            // (Nothing is sent with a link in its note.)
            for (note, sent) in [("see https://evil.example", false), ("good at night", true)] {
                sends(&mut s, note, None);
                assert_eq!(s.says("A note can't have a link or a path in it.") == 0, sent, "{note}");
                let save = s.word("Save card\u{2026}").unwrap().center();
                if !sent {
                    s.click(wide, save);
                    s.settle(wide);
                    has(&s);
                }
            }
            let opened = |wall: Wall| {
                let look = crate::themes::Look { theme: 11, backdrop: Behind::Glass, ..Default::default() };
                let at = config::dir().join("goes-card.png");
                std::fs::create_dir_all(config::dir()).unwrap();
                std::fs::write(&at, crate::pack::card(&look, "Hers", "Mia", &Extras { note: "Best late at night".into(), wall: Some(wall) }).unwrap()).unwrap();
                Box::new(crate::pack::open(&at).unwrap())
            };
            let asks = |s: &mut Sweep, wall: Wall| {
                s.app.studio_said(&ctx, super::studio::Said::Opened(Ok(opened(wall))));
                s.settle(wide);
            };
            // (In a small window, with all there can be in it, its buttons are still there.)
            for size in [vec2(700.0, 520.0), vec2(360.0, 480.0)] {
                let whole = |s: &Sweep, words: &str| {
                    let at = s.word(words).unwrap_or_else(|| panic!("{size:?}: no {words}"));
                    assert!(Rect::from_min_size(pos2(0.0, 0.0), size).contains_rect(at), "{size:?}: {words} at {at:?}");
                };
                sends(&mut s, &"w ".repeat(70), Some(Now::Shared(sky.clone())));
                for _ in 0..4 {
                    s.settle(size);
                }
                whole(&s, "Save card\u{2026}");
                whole(&s, "Cancel");
                asks(&mut s, sky.clone());
                for _ in 0..4 {
                    s.settle(size);
                }
                whole(&s, "Add and use");
                whole(&s, "Cancel");
            }
            asks(&mut s, sky);
            assert_eq!((s.says("\u{201c}Best late at night\u{201d}"), s.says("Made for Quiet sky in Wallpaper Engine"), s.says("Apply in Wallpaper Engine")), (1, 1, 0));
            assert!(crate::remote::wanted().is_empty(), "nothing opens by itself");
            assert_eq!((s.says("no links"), s.says("opens only if you click below")), (0, 1), "it has one");
            // The parts to use are boxes to tick, and say what the button does.
            assert_eq!((s.says("\u{f00c}"), s.word("Add and use").is_some()), (5, true));
            for left in (0..5).rev() {
                let on = said(&s, "\u{f00c}").center();
                s.click(wide, on);
                s.settle(wide);
                assert_eq!((s.says("\u{f00c}"), s.word("Add and use").is_some()), (left, left > 0));
            }
            assert!(s.word("Open in Steam Workshop").unwrap().top() > s.words().into_iter().find(|t| t.text.starts_with("Made for Quiet sky")).unwrap().rect.bottom(), "under what it goes with");
            let page = s.word("Open in Steam Workshop").unwrap().center();
            s.click(wide, page);
            assert_eq!(crate::remote::wanted(), ["steam://url/CommunityFilePage/1234567890"]);
            s.settle(wide);
            assert!(s.word("Copy link").is_some() && s.app.studio.asks(), "it is still asked about");
            asks(&mut s, Wall::read(&serde_json::json!({ "default": "aurora", "title": "Aurora" })).unwrap());
            assert_eq!((s.says("Made for Aurora"), s.says("Open in Steam Workshop"), s.says("It comes with Wallpaper Engine"), s.says("no links")), (1, 0, 1, 1));
        }
        // The studio's five promises, told by nothing a noobify from before it didn't have: its
        // settings as they are written, its themes' files and what is on the screen.
        _ if what.starts_with("audit-") => {
            let ctx = s.ctx.clone();
            let own: crate::own_wallpaper::OwnBackdrop = serde_json::from_value(serde_json::json!({ "file": format!("{}.webp", "ab".repeat(16)), "zoom": 1.5 })).unwrap();
            let set = |v: serde_json::Value| {
                let mut all = serde_json::to_value(config::load()).unwrap();
                all.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
                all.as_object_mut().unwrap().remove("layers");
                let cfg: config::Config = serde_json::from_value(all).unwrap();
                config::update(|c| *c = cfg);
            };
            let said = |key: &str| serde_json::to_value(config::load()).unwrap()[key].clone();
            match &what[6..] {
                // Matrix row 1.
                "1" => {
                    set(serde_json::json!({ "theme": 1, "backdrop": "media", "own_wallpaper": own, "theme_colors": { "mode": "accent", "accent": "#ff80aa", "frost": 33, "gloss": 44 } }));
                    let glass = config::load().theme_colors.surface;
                    for n in [6, 1, 3, 11, 6, 2, 8, 1] {
                        s.app.set_theme(&ctx, n);
                        let cfg = config::load();
                        assert_eq!((&cfg.own_wallpaper, cfg.theme_colors.surface), (&own, glass), "theme {n}");
                        assert_eq!(cfg.backdrop, if n == 6 { Behind::Glass } else { Behind::Media }, "theme {n}: the picture behind it is gone");
                    }
                }
                // Matrix row 2.
                "2" => {
                    set(serde_json::json!({ "feel": { "radius": 9999, "gap": -4, "border": "nonsense", "borders": { "left": "glow" }, "opacity": { "bar": 1 } } }));
                    assert_eq!(said("feel"), serde_json::json!({ "radius": 24, "gap": 0, "borders": { "left": "glow" }, "opacity": { "bar": 25 } }), "held to its bounds");
                }
                // Matrix row 3.
                "3" => {
                    set(serde_json::json!({ "font_name": "A Font Nobody Has" }));
                    s.app.set_theme(&ctx, 3);
                    assert_eq!(said("font_name"), "A Font Nobody Has", "its name is kept while another stands in");
                }
                // Matrix row 4.
                "4" => {
                    let text = serde_json::json!({ "format": "noobifytheme", "schema": 1, "name": "Card", "look": { "theme": 8, "backdrop": "theme" } }).to_string();
                    let mut png = std::io::Cursor::new(Vec::new());
                    image::RgbImage::new(4, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
                    let mut png = png.into_inner();
                    let data = [b"iTXtnoobifytheme\0\0\0\0\0", text.as_bytes()].concat();
                    let mut crc = flate2::Crc::new();
                    crc.update(&data);
                    let chunk = [&(data.len() as u32 - 4).to_be_bytes()[..], &data, &crc.sum().to_be_bytes()].concat();
                    png.splice(33..33, chunk);
                    let at = config::dir().join("audit-card.png");
                    std::fs::create_dir_all(config::dir()).unwrap();
                    std::fs::write(&at, png).unwrap();
                    let opened = crate::pack::open(&at).map(|o| (o.name, o.look.theme));
                    assert_eq!(opened, Ok(("Card".to_owned(), 8)));
                }
                // Matrix row 5 (the overlay's half is in its own tests).
                _ => {
                    set(serde_json::json!({ "feel": { "radius": 2, "gap": 14 } }));
                    s.app.set_theme(&ctx, 1);
                    s.app.open(&ctx, Nav::Home);
                    s.settle(wide);
                    let tiles = s.boxes().iter().filter(|r| r.corner_radius == 2.into() && r.rect.height() > 300.0).count();
                    assert_eq!(tiles, 3, "the panels are as square as was asked");
                }
            }
        }
        // How a party is started opens as wide as the panel was left, no wider than its few
        // short rows need (in one, its queue is as wide as any), and what is in it goes from one side of it to the other.
        "compact" => {
            for size in [vec2(1920.0, 1080.0), vec2(1280.0, 720.0)] {
                for saved in [560.0_f32, 331.0, 290.0] {
                    // (The page's own least comes first: 262 is what a 1280 window has left.)
                    let most = if crate::along::started() { 560.0 } else { 340.0 };
                    let expected = saved.min(most).min(if size.x < 1300.0 { 262.0 } else { most });
                    for side in [Side::Hidden, Side::Minimized, Side::Expanded] {
                        if crate::along::started() && side == Side::Expanded {
                            continue;
                        }
                        let what = format!("{size:?}, left {saved} wide, {side:?}");
                        (s.app.side_w, s.app.side_party, s.step) = (saved, false, 0.25);
                        s.app.put_side(side);
                        s.point(size, pos2(700.0, 30.0));
                        s.settle(size);
                        s.app.toggle_party();
                        s.step = 0.016;
                        for n in 0..40 {
                            s.draw(size);
                            // (Put away, there is no panel at that side for the first frame.)
                            let at = s.noted().iter().find(|n| n.0 == "side-open" || n.0 == "side-rail").map_or(0.0, |n| n.2.width());
                            assert!(at <= expected + 1.0, "{what}: {at} wide on frame {n}, not {expected}");
                        }
                        s.step = 0.25;
                        s.settle(size);
                        let panel = s.noted().iter().find(|n| n.0 == "side-open").unwrap().2;
                        assert!((panel.width() - expected).abs() <= 1.0, "{what}: {panel:?}");
                        assert_eq!(config::load().side_w, 290.0, "{what}: opening it saves no width");
                        // Its tile's border and margin in from the tile, which is half a gap in.
                        let room = panel.shrink(theme::GAP as f32 / 2.0 + 13.0);
                        let words: Vec<_> = s.words().into_iter().filter(|t| panel.contains(t.rect.center())).collect();
                        for t in &words {
                            assert!(t.rect.left() >= room.left() - 1.0 && t.rect.right() <= room.right() + 1.0, "{what}: {:?} at {:?} is past {room:?}", t.text, t.rect);
                        }
                        let across = |s: &Sweep, word: &str| {
                            let at = s.words().into_iter().find(|t| t.text == word && panel.contains(t.rect.center())).unwrap_or_else(|| panic!("{what}: no {word:?}")).rect;
                            let boxed = s.boxes().into_iter().filter(|b| b.rect.contains_rect(at.shrink(1.0)) && b.rect.height() < 60.0).map(|b| b.rect).max_by(|a, b| a.width().total_cmp(&b.width())).unwrap_or(at);
                            assert!((boxed.left() - room.left()).abs() <= 1.0 && (boxed.right() - room.right()).abs() <= 1.0, "{what}: {word:?} is on {boxed:?}, its room is {room:?}");
                        };
                        if crate::along::started() {
                            assert_eq!((s.says("Party mode"), s.says("End party")), (0, 0), "{what}: only its menu has them");
                        } else {
                            across(&s, "Name it (optional)");
                            across(&s, "Start party");
                            let says = words.iter().find(|t| t.text.starts_with("Friends you invite")).unwrap();
                            assert!(says.rect.height() > 40.0 && says.rect.right() > room.right() - 70.0, "{what}: {:?}", says.rect);
                            let past = words.iter().find(|t| t.text.contains("jas")).unwrap_or_else(|| panic!("{what}: no past party"));
                            // (Said in words that fit, none cut short.)
                            let cut = s.shapes.iter().find_map(|c| match &c.shape { egui::Shape::Text(t) if t.galley.elided && panel.contains(c.shape.visual_bounding_rect().center()) => Some(t.galley.text().to_owned()), _ => None });
                            assert_eq!(cut, None, "{what}: cut short");
                            assert!(words.iter().any(|t| t.rect.top() > past.rect.center().y && t.text.contains('\u{b7}') && t.text.contains('h')), "{what}: when it was, and how long");
                            let (at, name) = (past.rect.center(), past.text.clone());
                            s.point(size, at);
                            s.settle(size);
                            across(&s, &name);
                        }
                    }
                }
            }
            // Party Mode is a line of the party's menu, which says whether it is on.
            if crate::along::started() {
                let size = vec2(1920.0, 1080.0);
                s.settle(size);
                let dots = |s: &Sweep| s.words().into_iter().find(|t| t.text == crate::songs::MORE && t.rect.left() > size.x - 100.0 && t.rect.top() < 120.0).expect("the party's menu").rect.center();
                for on in [true, false] {
                    let at = dots(&s);
                    s.click(size, at);
                    s.settle(size);
                    let line = s.word("Party mode").expect("a line for it");
                    assert_eq!(s.words().iter().filter(|t| t.text == if on { "Off" } else { "On" } && (t.rect.center().y - line.center().y).abs() < 4.0 && t.rect.left() > line.right()).count(), 1, "what it is now");
                    s.click(size, line.center());
                    s.settle(size);
                    assert_eq!((crate::hue::party(), config::load().party_mode, s.word("Party mode")), (on, on, None), "one click on it");
                }
            }
            if crate::along::started() {
                return;
            }
            // Beside the queue it is again as wide as it was left.
            (s.app.side_w, s.app.side_before_party) = (560.0, Side::Expanded);
            let size = vec2(1920.0, 1080.0);
            s.app.toggle_party();
            s.settle(size);
            assert_eq!((s.app.side_party, s.panel_w(size, false).round()), (false, 560.0), "the queue");
        }
        // The player bar's looks behind the bar's own words and buttons, wherever the window
        // has them: all of it reads.
        "bar" => {
            let mut told = Vec::new();
            // (Heard, so it is drawn: what is over it is known once it has been.)
            s.app.bar_viz = 1;
            for theme in [1, 3, 6] {
                let name = theme::theme(theme).name;
                let shown = theme::contrast_tests::shown();
                let shown = shown.iter().find(|s| s.name == name).unwrap();
                let (p, _) = shown.now();
                let grounds: Vec<egui::Color32> = shown.grounds.iter().map(|g| theme::over(p.tile, g.to_opaque())).collect();
                for size in [wide, vec2(1280.0, 720.0), vec2(400.0, 720.0)] {
                    s.settle(size);
                    // (Which of its words are in the strongest ink is the same in every theme.)
                    let words = s.app.bar_words.clone();
                    assert!([true, false].iter().all(|k| words.iter().any(|w| w.strong == *k)), "the song's name is in the strongest ink, its artist's not");
                    let bar = Rect::from_min_max(pos2(4.0, size.y - 100.0), pos2(size.x - 4.0, size.y - 4.0)).shrink(4.0);
                    let area = crate::barviz::strip(bar.shrink2(vec2(5.0, 7.0)));
                    // (Nothing there is in the fainter ink of a bare tile.)
                    let (now, foot) = (super::pal(), size.y - 100.0);
                    let faint: Vec<String> = s.shapes.iter().filter_map(|c| match &c.shape { egui::Shape::Text(t) if t.visual_bounding_rect().intersect(c.clip_rect).is_positive() && t.pos.y > foot && t.override_text_color.unwrap_or(t.galley.job.sections.first().map_or(t.fallback_color, |s| if s.format.color == egui::Color32::PLACEHOLDER { t.fallback_color } else { s.format.color })) == now.dim => Some(t.galley.text().to_owned()), _ => None }).collect();
                    assert!(faint.is_empty(), "{size:?}: {faint:?}");
                    assert!(words.len() > 6 && words.iter().any(|w| w.place.width() > 100.0 && w.place.height() < 8.0), "{size:?}: {words:?}");
                    for (tint, colors) in crate::barviz::tests::two_tints(&p, grounds[0]).into_iter().zip(["its own colours", "a yellow song's"]) {
                        told.extend(crate::barviz::tests::told_on(&format!("{name}, {} wide, {colors}", size.x), area, &words, &p, &grounds, tint));
                    }
                }
            }
            assert_eq!(told.len(), 90);
            // (A quiet horizon's lines go between what is written, not through it, however wide
            // the window; the cover, a button's own glass and the like are no words.)
            for size in [vec2(1024.0, 700.0), vec2(1280.0, 720.0), wide, vec2(1920.0, 1080.0), vec2(2560.0, 1400.0)] {
                s.settle(size);
                let words = s.app.bar_words.clone();
                let bar = Rect::from_min_max(pos2(4.0, size.y - 100.0), pos2(size.x - 4.0, size.y - 4.0)).shrink(4.0);
                let area = crate::barviz::strip(bar.shrink2(vec2(5.0, 7.0)));
                for (loud, n) in [(0.03, 30), (0.2, 90), (0.3, 170), (0.3, 400)] {
                    for (r, line) in crate::barviz::tests::lines_of(area, &words, loud, n).iter().enumerate() {
                        for w in words.iter().filter(|w| w.place.height() < 24.0) {
                            let hit = line.iter().find(|p| w.place.shrink2(vec2(0.0, if w.place.height() >= 8.0 { 2.0 } else if r == 0 { -5.0 } else { -2.0 })).contains(**p));
                            assert!(hit.is_none(), "{size:?}, {loud} at {n}: line {r} through {w:?} at {hit:?}, the strip {area:?}");
                        }
                    }
                }
            }
            // (Party Mode lights the look up, and only while it is on. Clear over Clear
            // Glass, where that can be had, has it lit all along: anything can be behind it.)
            let ctx = s.ctx.clone();
            for (id, backdrop) in [(1, Behind::Theme), (6, Behind::Glass)] {
                let through = backdrop == Behind::Glass;
                if through && !theme::glass::possible() {
                    continue;
                }
                config::update(|c| (c.theme, c.backdrop) = (id, backdrop));
                s.app.set_theme(&ctx, id);
                assert!((0..200).any(|_| { std::thread::sleep(std::time::Duration::from_millis(10)); s.draw(wide); (super::pal().base.a() < 255) == through }), "{backdrop:?} is put on");
                for party in [false, true, false] {
                    crate::hue::set_party(party);
                    for _ in 0..40 {
                        s.settle(wide);
                    }
                    let shine = crate::barviz::tests::shine(&s.app.bar_drawn);
                    assert!(if party || through { shine > 0.9 } else { shine < 0.1 }, "{backdrop:?}, Party Mode {party}: {shine}");
                }
            }
            if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
                std::fs::write(std::path::Path::new(&to).join("bar-ways.txt"), told.join("\n")).unwrap();
            }
        }
        // The music sent to the phone and brought back from the sound's popover.
        "output" => {
            let link = crate::companion_audio::link();
            s.settle(wide);
            let button = s.noted().iter().find(|n| n.0 == "bar-audio").unwrap().2.center();
            s.click(wide, button);
            s.settle(wide);
            let row = |s: &Sweep, what: &str| s.words().iter().find(|t| t.text.contains(what)).map(|t| t.rect.center()).unwrap_or_else(|| panic!("no {what}"));
            // (A row that is lit has the selection's fill under it.)
            let lit = |s: &Sweep, what: &str| {
                let at = row(s, what);
                s.shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Rect(q) if q.fill == s.ctx.global_style().visuals.selection.bg_fill && q.rect.height() < 40.0 && q.rect.contains(at)))
            };
            assert_eq!((link.target(), lit(&s, "Mia's iPhone"), lit(&s, "System default")), (OutputTarget::Speakers, false, true));
            for _ in 0..2 {
                let at = row(&s, "Mia's iPhone");
                s.click(wide, at);
                s.settle(wide);
                assert_eq!((link.target(), lit(&s, "Mia's iPhone"), lit(&s, "System default")), (OutputTarget::CompanionOnly, true, false));
                assert!(s.words().iter().any(|t| t.text == super::PHONE && (t.rect.center() - button).length() < 20.0), "a phone on the button");
                let at = row(&s, "System default");
                s.click(wide, at);
                s.settle(wide);
                assert_eq!((link.target(), lit(&s, "Mia's iPhone"), lit(&s, "System default")), (OutputTarget::Speakers, false, true));
            }
            assert_eq!(config::load().output_device, "", "no other device was picked");
        }
        // Settings' chapters: each one gone to is the first thing on its page, the last too,
        // with nothing of the one before cut off over it; and wherever the page is scrolled
        // to, what goes on under its head is faded out by there.
        "chapters" => {
            let ctx = s.ctx.clone();
            for size in [vec2(1280.0, 860.0), vec2(1280.0, 720.0), vec2(1920.0, 1200.0), vec2(700.0, 560.0)] {
                s.app.open(&ctx, Nav::Settings);
                s.settle(size);
                for name in ["Updates", "Playback", "Shortcuts", "Appearance", "Connections", "Overlay", "Account", "Library", "Updates"] {
                    let view = s.app.page_scroll.view;
                    let link = s.words().into_iter().find(|t| t.text == name && (t.rect.bottom() < view.top() || t.rect.right() < view.left()) && t.rect.top() > 60.0 && t.rect.left() > view.left() - 200.0).unwrap_or_else(|| panic!("no way to {name} at {size:?}"));
                    s.click(size, link.rect.center());
                    for _ in 0..12 {
                        s.settle(size);
                    }
                    let on_page = |t: &crate::poster::guard::Text| view.contains(t.rect.center());
                    let first = s.words().into_iter().filter(on_page).min_by(|a, b| a.rect.top().total_cmp(&b.rect.top())).expect("words on the page");
                    // (Clear of the fade, which there is none of with the page at its top.)
                    let clear = if s.app.page_scroll.left(s.app.visit) > 0.0 { 16.0 } else { 0.0 };
                    assert!(first.text == name && first.rect.top() >= view.top() + clear, "{name} at {size:?}: {:?} {:?} in {view:?}", first.text, first.rect);
                }
                let mut cut = 0;
                for _ in 0..60 {
                    let view = s.app.page_scroll.view;
                    s.events = vec![egui::Event::PointerMoved(view.center()), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, 37.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: egui::MouseWheelSource::Wheel }];
                    s.draw(size);
                    s.settle(size);
                    if s.app.page_scroll.left(s.app.visit) < 20.0 {
                        break;
                    }
                    for ink in s.inks(view.left()..view.right()) {
                        let (up, low) = ink.at.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), (p, _)| (a.min(p.y), b.max(p.y)));
                        if ink.clip.top() < view.top() - 1.0 || up >= view.top() || low <= view.top() {
                            continue;
                        }
                        cut += 1;
                        let strong = ink.at.iter().filter(|(p, _)| p.y <= view.top() + 1.0).map(|(_, a)| *a).fold(0.0, f32::max);
                        assert!(strong <= 24.0, "{:?} at {size:?} is cut off at the head of the page: {strong}", ink.text);
                    }
                }
                assert!(cut > 3, "words did go under the head of the page: {cut}");
            }
        }
        // Where the phone finds this computer is folded away, and shown when asked for.
        "phone" => {
            let ctx = s.ctx.clone();
            crate::config::update(|c| c.lan_on = true);
            s.app.open(&ctx, Nav::Settings);
            s.settle(wide);
            let chapter = s.words().iter().find(|t| t.text == "Connections").expect("a chapter of its own").rect.center();
            s.click(wide, chapter);
            for _ in 0..10 {
                s.settle(wide);
            }
            assert_eq!((s.says("Connected to Mia's iPhone"), s.says("Connection details"), s.says("192.168."), s.says("Tailscale")), (1, 1, 0, 0));
            let at = s.words().iter().find(|t| t.text == "Connection details").unwrap().rect.center();
            s.click(wide, at);
            s.settle(wide);
            assert_eq!((s.says("192.168.1.20, port 47823"), s.says("Tailscale: 100.101.102.103")), (1, 1));
        }
        // The window's edge pressed: it is resized, and nothing under the edge is clicked;
        // the pointer says so over whatever is there. The window's own buttons are clear of it.
        "edges" => {
            use egui::{CursorIcon as C, viewport::ResizeDirection as D};
            let resized = |s: &Sweep| s.asked.iter().find_map(|c| if let egui::ViewportCommand::BeginResize(d) = c { Some(*d) } else { None });
            for size in [wide, narrow, vec2(640.0, 480.0), vec2(360.0, 480.0)] {
                s.settle(size);
                for (name, _, rect, _) in s.noted().into_iter().filter(|n| n.0.starts_with("top-") || n.0.starts_with("bar-")) {
                    assert!(super::resize_hit(Rect::from_min_size(pos2(0.0, 0.0), size), rect.center()).is_none(), "{name} at {size:?}: {rect:?}");
                    if ["top-close", "top-maximize", "top-minimize"].contains(&name) {
                        assert!(rect.top() >= 9.0 && rect.right() <= size.x - 9.0, "{name} at {size:?}: {rect:?}");
                    }
                }
            }
            s.app.put_side(Side::Minimized);
            s.app.lib_rail = true;
            s.settle(wide);
            for (at, way, cursor) in [(pos2(4.0, 300.0), D::West, C::ResizeHorizontal), (pos2(wide.x - 8.0, 300.0), D::East, C::ResizeHorizontal), (pos2(700.0, 8.0), D::North, C::ResizeVertical), (pos2(16.0, wide.y - 5.0), D::SouthWest, C::ResizeNeSw), (pos2(wide.x - 5.0, 16.0), D::NorthEast, C::ResizeNeSw)] {
                for _ in 0..3 {
                    s.point(wide, at);
                    assert_eq!(s.cursor, cursor, "{at:?}");
                }
                s.button(wide, at, true);
                assert_eq!((resized(&s), s.cursor, s.ctx.input(|i| i.pointer.any_down())), (Some(way), cursor, false), "{at:?}");
                s.button(wide, at, false);
                assert_eq!(resized(&s), None);
            }
            // The overlay's window is no part of that: a press at its edge is its own.
            let press = egui::Event::PointerButton { pos: pos2(160.0, 4.0), button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() };
            let mut raw = egui::RawInput { viewport_id: crate::overlay::window(), screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 76.0))), events: vec![press.clone()], ..Default::default() };
            s.app.raw_input_hook(&s.ctx, &mut raw);
            assert_eq!(raw.events, [press]);
            // Within it, a press is a press.
            s.button(wide, pos2(700.0, 300.0), true);
            assert_eq!((resized(&s), s.ctx.input(|i| i.pointer.any_down())), (None, true));
            // Dragging something past the edge resizes nothing, and the pointer stays its own.
            s.point(wide, pos2(3.0, 300.0));
            assert!(resized(&s).is_none() && s.cursor != C::ResizeHorizontal, "{:?}", s.cursor);
        }
        // On glass the panel has its bevel, open and folded, once and under what is in it.
        "glass" => {
            for (side, name) in [(Side::Expanded, "side-open"), (Side::Minimized, "side-rail")] {
                s.app.put_side(side);
                s.settle(wide);
                // (The theme may come in meanwhile, with a glass of its own.)
                let glossy = || theme::Rice { palette: super::pal(), backdrop: None, custom: false, glass: crate::surface::Glass { gloss: 60, ..crate::surface::DESKTOP } };
                let on = (0..50).any(|_| {
                    theme::note_backdrop(&glossy());
                    s.draw(wide);
                    theme::pane().gloss == 60
                });
                assert!(on, "{name}: the glass is on");
                let panel = s.noted().iter().find(|n| n.0 == name).unwrap().2;
                let tile = panel.shrink(theme::GAP as f32 / 2.0);
                let place = |sh: &egui::Shape| sh.visual_bounding_rect();
                let bevels: Vec<usize> = s.shapes.iter().enumerate().filter(|(_, c)| matches!(c.shape, egui::Shape::Path(_)) && tile.contains_rect(place(&c.shape)) && place(&c.shape).contains_rect(tile.shrink(3.0))).map(|(i, _)| i).collect();
                let first = s.shapes.iter().position(|c| matches!(c.shape, egui::Shape::Text(_)) && tile.contains_rect(place(&c.shape))).unwrap();
                assert!(bevels.len() == 1 && bevels[0] < first, "{name}: bevels {bevels:?}, its first word {first}");
            }
        }
        // The tour, at every stop and width: its card whole, its ring on what it tells of,
        // and Enter its way on.
        "tour" => {
            for (stop, part) in ["top-search", "bar-song-more", "bar-audio", "bar-party"].into_iter().enumerate() {
                for size in [wide, vec2(1280.0, 720.0), vec2(880.0, 620.0), vec2(640.0, 560.0), vec2(360.0, 480.0)] {
                    s.settle(size);
                    let at = format!("{part} {size:?}");
                    let card = s.boxes().into_iter().find(|r| r.corner_radius == egui::CornerRadius::same(14) && r.fill == super::pal().bg.to_opaque()).unwrap_or_else(|| panic!("{at}: no card")).rect;
                    assert!(Rect::from_min_size(egui::Pos2::ZERO, size).shrink(8.0).contains_rect(card), "{at}: {card:?}");
                    let on = if stop == 3 { "Start Listening" } else { "Next" };
                    for words in [format!("{} OF 4", stop + 1), on.to_owned()] {
                        assert!(s.words().iter().any(|t| t.text == words && card.contains_rect(t.rect)), "{at}: {words}");
                    }
                    let ring = |shape: &egui::Shape, of: Rect| matches!(shape, egui::Shape::Rect(r) if r.stroke.color == super::pal().accent.gamma_multiply(0.9) && r.rect.contains_rect(of) && r.rect.width() < of.width() + 20.0);
                    let noted = s.noted().iter().find(|n| n.0 == part).map(|n| n.2);
                    if let Some(of) = noted {
                        assert!(s.shapes.iter().any(|c| ring(&c.shape, of)), "{at}: no ring");
                        assert!(!card.intersects(of), "{at}: the card is over what it tells of");
                    } else {
                        assert!(size.x < 1000.0, "{at}: it isn't there");
                        let rings = s.shapes.iter().filter(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.stroke.color == super::pal().accent.gamma_multiply(0.9))).count();
                        assert!(rings > 0, "{at}: nothing stands in for it");
                        assert!(stop != 3 || s.says("from the lit menu") + s.says("menu on the player") > 0, "{at}: it tells of a button that isn't there");
                    }
                }
                s.settle(wide);
                s.key(wide, egui::Key::Enter);
                s.settle(wide);
            }
            assert!(s.says(" OF 4") == 0 && config::load().tour_seen, "Enter on the last ends it");
        }
        // Escape is a window's over the app, and a text box's, before it is the tour's.
        "tour-window" => {
            s.settle(wide);
            s.app.shortcuts = true;
            s.settle(wide);
            s.key(wide, egui::Key::Escape);
            s.settle(wide);
            assert!(!s.app.shortcuts, "Escape closes the shortcuts");
            assert!(s.says("4 OF 4") == 1 && !config::load().tour_seen, "and the tour goes on");
            s.key(wide, egui::Key::Escape);
            s.settle(wide);
            assert!(s.says(" OF 4") == 0 && config::load().tour_seen, "the next ends it");
        }
        "tour-typing" => {
            s.settle(wide);
            let search = s.noted().iter().find(|n| n.0 == "top-search").map(|n| n.2).unwrap();
            s.click(wide, search.center());
            s.events = vec![egui::Event::Text("daft punk".into())];
            s.draw(wide);
            assert!(s.ctx.text_edit_focused(), "typing in the search");
            s.key(wide, egui::Key::Escape);
            assert!(!s.ctx.text_edit_focused(), "Escape leaves the box");
            s.settle(wide);
            assert!(s.says("1 OF 4") == 1 && !config::load().tour_seen, "and the tour goes on");
            s.key(wide, egui::Key::Escape);
            s.settle(wide);
            assert!(s.says(" OF 4") == 0 && config::load().tour_seen, "the next ends it");
        }
        "tour-again" => {
            s.settle(wide);
            assert_eq!(s.says("4 OF 4"), 1);
            s.key(wide, egui::Key::Enter);
            s.settle(wide);
            assert!(s.says(" OF 4") == 0 && config::load().tour_seen);
            s.app.open_tour();
            s.settle(wide);
            assert_eq!(s.says("1 OF 4"), 1, "asked for, it starts over");
        }
        // In by Skip setup, then out again: on the ways in, with what there is to say of it.
        "first-again" => {
            let size = vec2(1280.0, 720.0);
            for ended in [false, true] {
                s.rest(size);
                if !ended {
                    assert_eq!(s.says("Make it yours"), 1);
                    let skip = s.word("Skip setup").unwrap().center();
                    s.click(size, skip);
                } else {
                    let start = s.word("Start Listening").unwrap().center();
                    s.click(size, start);
                }
                s.settle(size);
                assert!(s.app.api.is_some() && s.says("Make it yours") == 0, "in");
                config::update(|c| c.tour_seen = true);
                if ended {
                    s.app.sign_in_ended("a test");
                } else {
                    s.app.sign_out();
                    s.app.notice = Some("Spotify ended noobify's sign-in.".into());
                }
                s.rest(size);
                assert_eq!((s.says("Make it yours"), s.says("Bring your music"), s.says("Spotify ended")), (0, 1, 1), "ended by Spotify: {ended}");
            }
        }
        // The first screen: a look is worn as it is clicked, a name typed is kept by Enter,
        // and Back from the second beat has them both still.
        "first" => {
            let size = vec2(1280.0, 720.0);
            s.settle(size);
            let glass = theme::glass::possible();
            assert_eq!((config::load().theme, config::load().backdrop), if glass { (6, Behind::Glass) } else { (2, Behind::Theme) }, "Clear Glass, or Midnight in its place");
            let look = |s: &Sweep, name: &str| s.word(name).unwrap_or_else(|| panic!("no {name}"));
            let places = ["Clear Glass", "Midnight", "Obsidian Dark", "Light"].map(|n| look(&s, n).left());
            for w in [1280.0, 880.0, 360.0] {
                s.rest(vec2(w, 640.0));
                let cards: Vec<f32> = s.boxes().iter().filter(|r| r.corner_radius == egui::CornerRadius::same(12) && r.stroke.width == 0.0 && r.rect.height() > 90.0).map(|r| r.rect.width()).collect();
                assert!(cards.len() == 4 && cards.iter().all(|c| (c - cards[0]).abs() < 0.1), "{w}: {cards:?}");
            }
            s.rest(size);
            assert!(places.is_sorted(), "Clear Glass first, Midnight beside it: {places:?}");
            for (name, n) in [("Light", 3), ("Obsidian Dark", 1), ("Midnight", 2), ("Light", 3)] {
                let at = look(&s, name).center();
                s.click(size, at);
                assert_eq!((config::load().theme, config::load().backdrop), (n, Behind::Theme), "{name}");
                let bg = theme::theme(n).palette.unwrap().bg;
                assert!((0..200).any(|_| { std::thread::sleep(std::time::Duration::from_millis(10)); s.draw(size); super::pal().bg == bg }), "{name} is worn at once");
            }
            let at = look(&s, "Pulse").center();
            s.click(size, at);
            assert_eq!((config::load().bar_viz, s.app.bar_viz), (7, 7));
            // The name's box, under its question.
            let ask = look(&s, "What should noobify call you?");
            s.click(size, pos2(ask.left() + 180.0, ask.bottom() + 26.0));
            s.events = vec![egui::Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }, egui::Event::Text("Mia".into())];
            s.draw(size);
            s.key(size, egui::Key::Enter);
            s.rest(size);
            assert!(s.says("Bring your music") == 1 && s.says("Make it yours") == 0, "Enter goes on");
            assert_eq!(config::load().profile_name, "Mia");
            for name in ["Spotify", "YouTube & SoundCloud", "Offline & local folders", "Apple Music, CSV or M3U", "Swap wrong version", "Paste any link", "DJ / EQ / Mix", "Listening Parties", "Start Listening"] {
                assert!(s.word(name).is_some(), "{name}");
            }
            // No way in is larger, or lit before the others.
            let cards: Vec<_> = s.boxes().into_iter().filter(|r| r.corner_radius == egui::CornerRadius::same(12) && r.rect.height() > 50.0).collect();
            assert_eq!(cards.len(), 4);
            assert!(cards.iter().all(|c| (c.rect.size() - cards[0].rect.size()).length() < 0.1 && c.fill == cards[0].fill && c.stroke == cards[0].stroke), "{cards:?}");
            // A file let go of over it is kept for later, and can be let go of again.
            s.dropped = vec!["/nowhere/Library.xml".into()];
            s.settle(size);
            assert_eq!(s.says("Library.xml is ready"), 1);
            let at = look(&s, "Remove").center();
            s.click(size, at);
            s.settle(size);
            assert_eq!((s.says("is ready"), s.app.welcome.brought().len()), (0, 0));
            let at = look(&s, "\u{2190} Back").center();
            s.click(size, at);
            s.rest(size);
            assert!(s.says("Make it yours") == 1 && s.word("Mia").is_some(), "Back has the name");
            assert_eq!((config::load().theme, config::load().bar_viz, super::pal().bg), (3, 7, theme::theme(3).palette.unwrap().bg), "and the look");
            assert!(s.app.api.is_none());
            // In a small window the preview is whole at rest, there is an arrow to say there is
            // more, and all the rest is reached by scrolling, where the arrow goes.
            let small = vec2(360.0, 640.0);
            s.rest(small);
            let foot = s.word("Skip setup").unwrap().top();
            let strip = |s: &Sweep| s.boxes().into_iter().find(|r| r.corner_radius == egui::CornerRadius::same(10) && (39.0..41.0).contains(&r.rect.height()) && r.rect.width() > 250.0).map(|r| r.rect);
            assert!(strip(&s).is_some_and(|r| r.bottom() < foot - 12.0), "{:?} over {foot}", strip(&s));
            assert_eq!(s.says("\u{f078}"), 1);
            s.point(small, pos2(180.0, 300.0));
            for _ in 0..30 {
                s.events = vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -60.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE, source: egui::MouseWheelSource::Wheel }];
                s.draw(small);
            }
            s.settle(small);
            assert_eq!(s.says("\u{f078}"), 0, "at the end");
            assert!(s.words().iter().any(|t| t.text.contains("on Discord") && t.rect.bottom() < foot), "the last of it is over the buttons");
            // Whole at every size: the ways on in the window, and nothing past its sides.
            for (beat, on, off) in [("Make it yours", "Continue \u{2192}", "Skip setup"), ("Bring your music", "Start Listening", "\u{2190} Back")] {
                for size in [vec2(1920.0, 1080.0), vec2(1280.0, 720.0), vec2(880.0, 620.0), vec2(620.0, 700.0), vec2(360.0, 480.0)] {
                    s.rest(size);
                    let room = Rect::from_min_size(egui::Pos2::ZERO, size).shrink(4.0);
                    assert_eq!(s.says(beat), 1, "{beat} {size:?}");
                    for words in [on, off] {
                        let at = s.word(words).unwrap_or_else(|| panic!("{size:?}: no {words}"));
                        assert!(room.contains_rect(at), "{size:?} {words}: {at:?}");
                    }
                    let out: Vec<_> = s.words().into_iter().filter(|t| t.rect.is_positive() && (t.rect.left() < room.left() || t.rect.right() > room.right())).map(|t| t.text).collect();
                    assert!(out.is_empty(), "{size:?}: {out:?}");
                }
                s.key(size, egui::Key::Enter);
            }
        }
        // With no internet, what is on this computer leads, and what needs the web takes no click.
        "first-offline" => {
            let size = vec2(1280.0, 720.0);
            s.settle(size);
            s.key(size, egui::Key::Enter);
            s.rest(size);
            assert_eq!((s.says("No internet right now"), s.says("Needs the internet")), (1, 2));
            let at = ["Offline & local folders", "Apple Music, CSV or M3U", "Spotify", "YouTube & SoundCloud"].map(|n| s.word(n).unwrap_or_else(|| panic!("no {n}")).center());
            assert!((at[0].y - at[1].y).abs() < 1.0 && at[0].x < at[1].x && at[0].y < at[2].y && (at[2].y - at[3].y).abs() < 1.0, "{at:?}");
            for at in &at[2..] {
                s.click(size, *at);
            }
            s.rest(size);
            assert!(!s.app.signing_in && s.app.api.is_none() && s.says("Bring your music") == 1, "they wait");
            s.click(size, at[0]);
            s.rest(size);
            assert_eq!(s.says("Where is your music?"), 1);
            assert!(!config::load().work_offline, "not set until that step is done");
            let back = s.word("Back").unwrap().center();
            s.click(size, back);
            s.rest(size);
            assert_eq!(s.says("Bring your music"), 1);
            // Start Listening asks for the folders too: there is nothing else to hear.
            let start = s.word("Start Listening").unwrap().center();
            s.click(size, start);
            s.rest(size);
            assert_eq!(s.says("Where is your music?"), 1);
        }
        _ => panic!("no case {what}"),
    }
}

/// A copy of the tests, told its case: draws it, and says what it found.
#[test]
fn one_case() {
    let Ok(case) = std::env::var(CASE) else { return };
    let (steps, faults) = drawn(&case);
    assert!(steps > 10, "{case}: {steps} sizes drawn");
    println!("drew {steps} sizes for {case}: {} faults", faults.len());
    let mut kinds: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for f in faults {
        // (One line a kind: the same fault at every width says it once, with how often.)
        let said = f.split_once(": ").map_or(f.as_str(), |(_, s)| s);
        let kind: String = said.split(": ").next().unwrap_or(said).chars().filter(|c| !c.is_ascii_digit() && *c != '.' && *c != '-').collect();
        kinds.entry(kind).or_insert((0, f.clone())).0 += 1;
    }
    for (n, first) in kinds.values() {
        println!("FAULT {n}x {first}");
    }
    assert!(kinds.is_empty(), "{case}: {} kinds of fault", kinds.len());
}

/// The cases run side by side, a few at a time, each in a copy of the tests' program.
fn sweep(cases: &[(&str, &str)]) {
    const PAGE: &str = "--offscreen --demo --page playlist";
    let program = std::env::current_exe().unwrap();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let wrong = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 6)) {
            scope.spawn(|| {
                while let Some((case, more)) = cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    // (The first screen is there without the demo's songs only.)
                    let page = if case.starts_with("does-first") { "--offscreen" } else { PAGE };
                    let mut copy = std::process::Command::new(&program);
                    // (No console of its own, on Windows.)
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        copy.creation_flags(0x0800_0000);
                    }
                    copy.args(["--exact", "views::sweep::one_case", "--test-threads=1", "--nocapture"]).env(CASE, case).env(crate::args::TEST_ARGS, format!("{page} {more}"));
                    // (Clear Glass as Windows 11 has it, on any computer.)
                    if *case == "does-match" {
                        copy.env("NOOBIFY_TEST_GLASS", "1");
                    }
                    let out = copy.output().unwrap();
                    let said = String::from_utf8_lossy(&out.stdout);
                    let drew = said.lines().any(|l| l.contains("drew "));
                    for line in said.lines().filter(|l| l.contains("drew ") || l.contains("FAULT")) {
                        println!("{line}");
                    }
                    if !out.status.success() || !drew {
                        let faults: Vec<&str> = said.lines().filter(|l| l.contains("FAULT")).collect();
                        let end = String::from_utf8_lossy(&out.stderr);
                        wrong.lock().unwrap().push(format!("{case} {more}:\n{}\n{}", faults.join("\n"), if faults.is_empty() { end.as_ref() } else { "" }));
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_playlist_file_dropped_from_another_computer_is_not_opened() {
    sweep(&[("drop", "")]);
}

/// With nothing on any more the last song's cover and accents don't stay on.
#[test]
fn a_songs_accents_go_when_nothing_plays() {
    sweep(&[("idle", "")]);
}

/// A window made narrower 2 points at a time from 2560 to 360, over a long list by a
/// long name.
#[test]
fn nothing_comes_back_as_the_window_gets_narrower() {
    sweep(&[("names:0", ""), ("names:1", ""), ("names:2", ""), ("names:3", "")]);
}

#[test]
fn nothing_comes_back_as_the_window_gets_lower() {
    sweep(&[("low:0", ""), ("low:1", "")]);
}

#[test]
fn every_script_and_length_of_name_fits() {
    sweep(&[("scripts:1", ""), ("scripts:2", ""), ("scripts:3", ""), ("scripts:4", ""), ("scripts:5", ""), ("scripts:6", ""), ("scripts:7", "")]);
}

#[test]
fn an_empty_and_an_endless_list_and_large_words_fit() {
    sweep(&[("empty", ""), ("endless", ""), ("large", "--pixels 1.5"), ("large", "--pixels 1.5 --party calm")]);
}

#[test]
fn every_state_of_the_bars_fits() {
    sweep(&[("switched", "--party calm"), ("switched", "--party member"), ("switched", "--no-queue"), ("switched", "--pretend-limit"), ("switched", "--pretend-crash"), ("switched", "--page-len 6"), ("switched", "--chips --sort artist --then album-desc")]);
}

/// Beside the rail, and with the side panel put away, every page fits at every width too,
/// in a party (its faces on the rail) and out of one.
#[test]
fn every_page_fits_beside_the_rail_and_without_the_panel() {
    sweep(&[("rail:0", ""), ("rail:1", ""), ("rail:2", ""), ("rail:0", "--party calm"), ("hidden:0", ""), ("hidden:1", ""), ("hidden:2", "")]);
}

#[test]
fn every_theme_and_page_fits() {
    sweep(&[("themes:0", ""), ("themes:1", ""), ("themes:2", ""), ("pages:0", ""), ("pages:1", ""), ("pages:2", "")]);
}

#[test]
fn a_cold_start_has_no_panel_until_a_song_and_one_put_away_stays_so() {
    sweep(&[("does-cold", "")]);
}

#[test]
fn closing_the_party_on_a_narrow_window_leaves_what_was_there_before() {
    sweep(&[("does-party", "")]);
}

#[test]
fn someone_asking_to_join_is_on_screen_once() {
    sweep(&[("does-ask", "--party")]);
}

#[test]
fn the_party_s_chat_is_said_heard_muted_and_moderated() {
    sweep(&[("does-chat", "--party calm --party-chat quiet")]);
}

#[test]
fn no_size_of_window_stops_the_party_s_chat() {
    sweep(&[("does-chatpage", "--party calm --party-chat quiet")]);
}

#[test]
fn ctrl_f_goes_to_the_page_s_own_box_or_the_search_and_ctrl_l_to_the_search() {
    sweep(&[("does-find", "")]);
}

#[test]
fn a_settings_chapter_gone_to_has_nothing_cut_off_over_it() {
    sweep(&[("does-chapters", "")]);
}

#[test]
fn a_search_counts_everything_found_and_its_x_clears_it() {
    sweep(&[("does-search", "")]);
}

#[test]
fn the_tour_s_ring_fits_the_party_button() {
    sweep(&[("does-ring", "--tour 4")]);
}

#[test]
fn the_tour_s_card_is_whole_beside_what_it_lights_at_every_stop_and_width() {
    sweep(&[("does-tour", "--tour 1")]);
}

#[test]
fn escape_closes_the_window_over_the_tour_and_not_the_tour() {
    sweep(&[("does-tour-window", "--tour 4")]);
}

#[test]
fn escape_leaves_the_search_and_not_the_tour() {
    sweep(&[("does-tour-typing", "--tour 1")]);
}

#[test]
fn the_tour_starts_over_when_asked_for_again() {
    sweep(&[("does-tour-again", "--tour 4")]);
}

#[test]
fn signed_out_after_skipping_the_setup_is_on_the_ways_in_with_what_happened() {
    sweep(&[("does-first-again", "")]);
}

#[test]
fn the_first_screen_wears_a_look_at_once_and_back_has_all_that_was_picked() {
    sweep(&[("does-first", "")]);
}

#[test]
fn the_first_screen_without_internet_leads_with_what_is_here() {
    sweep(&[("does-first-offline", "--pretend-offline")]);
}

#[test]
fn the_side_panel_s_edge_is_dragged_as_the_library_s_is() {
    sweep(&[("does-drag", "")]);
}

#[test]
fn both_sides_edges_go_in_and_out_in_one_drag_and_settle_without_a_jump() {
    sweep(&[("does-panes", "")]);
}

#[test]
fn a_narrow_queue_gives_its_words_the_whole_row_and_nothing_moves_as_one_is_pointed_at() {
    sweep(&[("does-narrow", "--long-names")]);
}

#[test]
fn a_queue_of_two_songs_has_its_rows_as_wide_as_one_of_twenty() {
    sweep(&[("does-rows", "")]);
}

#[test]
fn an_edge_in_the_hand_is_let_go_of_as_another_window_comes_to_the_front() {
    sweep(&[("does-front", "")]);
}

#[test]
fn what_is_in_a_panel_is_gone_before_its_edge_cuts_through_it() {
    sweep(&[("does-folding", "")]);
}

#[test]
fn a_list_is_gone_where_its_place_ends_not_cut_through() {
    sweep(&[("does-feet", "")]);
}

#[test]
fn the_queue_s_tabs_are_never_over_its_buttons() {
    sweep(&[("does-head", "")]);
}

#[test]
fn the_two_rails_are_alike_and_a_cover_pointed_at_keeps_its_picture() {
    sweep(&[("does-rails", "")]);
}

#[test]
fn everyone_in_the_party_is_known_by_where_their_picture_is() {
    sweep(&[("does-faces", "--party calm")]);
}

#[test]
fn the_music_goes_to_the_phone_and_back_from_the_sound_s_popover() {
    sweep(&[("does-output", "--fake-phone Mia's§iPhone")]);
}

#[test]
fn where_the_phone_finds_this_computer_is_folded_away() {
    sweep(&[("does-phone", "--fake-phone Mia's§iPhone")]);
}

#[test]
fn the_window_s_edge_resizes_it_and_clicks_nothing_under_it() {
    sweep(&[("does-edges", "")]);
}

#[test]
fn the_side_panel_has_the_glass_s_bevel_open_and_folded() {
    sweep(&[("does-glass", "")]);
}

#[test]
fn everyone_in_a_party_of_three_has_their_own_picture_on_the_folded_panel() {
    sweep(&[("does-people", "--party three")]);
}

#[test]
fn in_a_party_the_panels_heading_and_people_stay_where_they_are() {
    sweep(&[("does-unified", "--party calm --party-chat quiet")]);
}

#[test]
fn the_people_a_party_s_row_has_no_room_for_are_counted() {
    sweep(&[("does-strip", "--party three")]);
}

#[test]
fn the_wallpapers_colors_can_be_matched_wherever_a_picture_is_seen() {
    sweep(&[("does-match", "")]);
}

#[test]
fn a_theme_goes_with_its_note_and_its_wallpaper() {
    sweep(&[("does-goes", "")]);
}

#[test]
fn a_knock_is_seen_on_both_of_a_party_s_tabs() {
    sweep(&[("does-knock", "--party --party-chat quiet")]);
}

#[test]
fn out_of_a_party_the_queue_has_its_own_three_tabs() {
    sweep(&[("does-solo", "")]);
}

#[test]
fn everyone_only_counted_on_the_queue_s_rail_has_a_place_there() {
    sweep(&[("does-crowd", "--party calm")]);
}

#[test]
fn a_rail_s_buttons_say_what_they_open_and_its_key_in_one_line() {
    sweep(&[("does-tips", "")]);
}

#[test]
fn what_is_in_a_panel_stays_as_it_is_while_its_edge_gives() {
    sweep(&[("does-give", "")]);
}

#[test]
fn every_word_and_button_of_the_bar_reads_over_every_look() {
    sweep(&[("does-bar", "")]);
}

/// A list's scrollbar is not there until the list is pointed at; its room is.
#[test]
fn a_scrollbar_is_only_there_while_its_list_is_pointed_at() {
    let ctx = egui::Context::default();
    theme::style(&ctx, super::pal());
    let scroll = ctx.global_style().spacing.scroll;
    assert_eq!((scroll.dormant_handle_opacity, scroll.dormant_background_opacity), (0.0, 0.0));
    assert!(scroll.floating && scroll.active_handle_opacity > 0.0);
    sweep(&[("does-bars", "")]);
}

#[test]
fn every_tile_s_edge_is_lit_with_the_others() {
    sweep(&[("does-rims", "")]);
}

#[test]
fn both_panels_fold_before_they_go_and_come_back_as_they_were_chosen() {
    sweep(&[("does-ladder", "--party three")]);
}

#[test]
fn every_tile_has_the_player_bar_s_edge_whole_and_clear_of_the_window() {
    sweep(&[("does-shell", ""), ("does-shell", "--pixels 1.5")]);
}

#[test]
fn every_corner_density_and_border_leaves_five_whole_tiles() {
    sweep(&[("does-feel", "")]);
}

#[test]
fn appearance_starts_simple_and_its_chips_and_text_say_the_same() {
    sweep(&[("does-appearance", "")]);
}

#[test]
fn a_card_and_a_mix_are_asked_about_whole_and_a_mix_is_undone() {
    sweep(&[("does-mix", "")]);
}

#[test]
fn what_asks_for_trust_is_in_the_built_in_font_everywhere() {
    sweep(&[("does-trust", "--pretend-crash --pretend-update --releases none")]);
}

#[test]
fn what_the_listener_set_survives_every_theme() {
    sweep(&[("does-audit-1", "")]);
}

#[test]
fn a_look_s_numbers_are_held_to_their_bounds() {
    sweep(&[("does-audit-2", "")]);
}

#[test]
fn a_font_that_is_missing_is_still_the_one_picked() {
    sweep(&[("does-audit-3", "")]);
}

#[test]
fn a_picture_with_a_theme_in_it_opens() {
    sweep(&[("does-audit-4", "")]);
}

#[test]
fn the_panels_are_as_round_as_was_asked() {
    sweep(&[("does-audit-5", "")]);
}

#[test]
fn the_party_s_view_opens_compact_and_is_filled_from_side_to_side() {
    sweep(&[("does-compact", "--party-recap rich past"), ("does-compact", "--party calm")]);
}
