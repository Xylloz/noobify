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
use crate::{App, Nav, theme};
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
    faults: Vec<String>,
    /// The page is a list of songs, with a header of its own.
    listed: bool,
    /// Let go of over the window in the next frame.
    dropped: Vec<std::path::PathBuf>,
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
        Sweep { ctx, app, frame: eframe::Frame::_new_kittest(), time: 1.0, faults: Vec::new(), listed: false, dropped: Vec::new() }
    }

    /// One frame of a window `size` in points.
    fn draw(&mut self, size: Vec2) {
        self.time += 1.0 / 4.0;
        let screen = Rect::from_min_size(pos2(0.0, 0.0), size);
        let mut raw = egui::RawInput { screen_rect: Some(screen), time: Some(self.time), focused: true, ..Default::default() };
        raw.dropped_files = self.dropped.drain(..).map(|p| std::sync::Arc::new(Dropped(p)) as egui::DroppedFileHandle).collect();
        let view = raw.viewports.entry(egui::ViewportId::ROOT).or_default();
        (view.inner_rect, view.outer_rect, view.native_pixels_per_point) = (Some(screen), Some(screen), Some(1.0));
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(raw, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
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
                // (The ⋯ comes as the first thing goes into it.)
                let Some((before, r)) = was.get(name) else {
                    if !["bar-more", "head-more"].contains(name) {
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
        "pages" => {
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
        _ => panic!("no case {case}"),
    }
    (steps, s.faults)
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
                    let mut copy = std::process::Command::new(&program);
                    // (No console of its own, on Windows.)
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        copy.creation_flags(0x0800_0000);
                    }
                    copy.args(["--exact", "views::sweep::one_case", "--test-threads=1", "--nocapture"]).env(CASE, case).env(crate::args::TEST_ARGS, format!("{PAGE} {more}"));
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
    sweep(&[("switched", "--party calm"), ("switched", "--party member"), ("switched", "--no-queue"), ("switched", "--pretend-limit"), ("switched", "--page-len 6"), ("switched", "--chips --sort artist --then album-desc")]);
}

#[test]
fn every_theme_and_page_fits() {
    sweep(&[("themes:0", ""), ("themes:1", ""), ("themes:2", ""), ("pages:0", ""), ("pages:1", ""), ("pages:2", "")]);
}
