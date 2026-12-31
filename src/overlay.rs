//! The overlay: what is playing in a small window of its own that stays on top, over a game
//! or on another monitor, whatever the main window is doing (open in full, minimized, in the
//! tray). The same program, player, theme and visualizers: it draws from `theme::pal` as
//! every page does, so a theme picked, a song's accent or a color on its way round is on it
//! in the same frame.
//!
//! `look`: its layouts, surfaces and what is kept. `draw`: how each is drawn. `ghost`: clicks
//! going through it, and the ways back. `tray`: its menu in the system tray. Where it goes on
//! the monitors is worked out in `pin`.

pub mod draw;
pub mod ghost;
pub mod look;
mod menu;
#[cfg(feature = "dev")]
mod sheet;
pub mod system;
pub mod tray;

use crate::Locked;
use crate::keys::Anywhere;
use crate::pin::{self, Monitor};
use crate::{App, config, theme};
use eframe::egui::{self, Context, Ui, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use ghost::{By, Hatch};
use look::{Kept, Moving, Pace};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The windows' titles; no other of noobify's has them.
const TITLE: &str = "noobify overlay";
const BESIDE: &str = "noobify overlay menu";

/// The overlay as it is now, read from the settings once.
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static CTX: OnceLock<Context> = OnceLock::new();
/// What is beside it: its menu, or what is said as click-through begins.
static ASIDE: Mutex<Option<Aside>> = Mutex::new(None);
/// What was asked on it that the app is to do.
static ASKED: Mutex<Vec<Ask>> = Mutex::new(Vec::new());
/// The display scale of the monitor it is on.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

#[derive(Clone, Debug, PartialEq)]
enum Aside {
    Menu,
    Said(String, Instant),
}

/// How long what is said stays.
const SAID_FOR: f32 = 9.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Like,
    Open,
    Settings,
    Quit,
}

pub fn window() -> ViewportId {
    ViewportId::from_hash_of("overlay")
}

fn beside() -> ViewportId {
    ViewportId::from_hash_of("overlay-beside")
}

fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// Something of the overlay as it is now.
pub fn now<T>(of: impl FnOnce(&Kept) -> T) -> T {
    of(KEPT.locked().get_or_insert_with(|| config::load().overlay))
}

/// How it looks now (or, in a test run that takes pictures of them all, in this one).
fn dress() -> look::Dress {
    #[allow(unused_mut)]
    let mut dress = now(|k| k.dress);
    #[cfg(feature = "dev")]
    sheet::dressed(&mut dress);
    dress
}

/// Changes it, keeps that, and has everything that shows it drawn again.
pub fn change(how: impl FnOnce(&mut Kept)) {
    let kept = {
        let mut held = KEPT.locked();
        let kept = held.get_or_insert_with(|| config::load().overlay);
        let was = kept.clone();
        how(kept);
        if *kept == was {
            return;
        }
        kept.clone()
    };
    config::update(|c| c.overlay = kept);
    tray::changed();
    wake();
}

/// Has the main window and the overlay drawn again, from any thread. (By name: a repaint or
/// a command asked of the context alone goes to whichever window is being drawn just then.)
fn wake() {
    if let Some(ctx) = CTX.get() {
        // (Minimized, or put away in the tray, the main window is not drawn, and only it can
        // open the overlay's.)
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_of(ViewportId::ROOT);
        ctx.request_repaint_of(window());
    }
}

/// As noobify's window opens.
pub fn start(ctx: &Context) {
    let _ = CTX.set(ctx.clone());
    if crate::args::all().any(|a| a == "--mini") {
        KEPT.locked().get_or_insert_with(|| config::load().overlay).on = true;
    }
    if now(|k| k.on && k.click_through) {
        watching(true);
    }
    tray::start();
}

/// The main window is put away in the tray.
static AWAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn away() -> bool {
    AWAY.load(Ordering::Relaxed)
}

/// Whether the minimize button is to hide the window altogether: as picked, and only with
/// the icon in the tray there to bring it back. It is as good as hidden from here on.
pub fn put_away() -> bool {
    let away = tray::there() && config::load().to_tray;
    AWAY.store(away, Ordering::Relaxed);
    away
}

/// Shows the main window again where it was put away.
pub fn come_back() {
    if AWAY.swap(false, Ordering::Relaxed)
        && let Some(ctx) = CTX.get()
    {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
    }
}

pub fn shown() -> bool {
    now(|k| k.on)
}

pub fn show(on: bool) {
    change(|k| k.on = on);
    if !on {
        *ASIDE.locked() = None;
    }
    watching(on && now(|k| k.click_through));
}

fn watching(on: bool) {
    ghost::watch(on, || {
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint_of(window());
        }
    });
}

/// Turns click-through on or off, and says the ways back as it comes on. (With no overlay
/// there is nothing to click through: it can only be turned off.)
pub fn click_through(by: By) {
    let (shown, was) = now(|k| (k.on, k.click_through));
    let on = ghost::turned(was, by) && (shown || by == By::Settings);
    if on == was {
        return;
    }
    change(|k| k.click_through = on);
    watching(on && shown);
    *ASIDE.locked() = on.then(|| Aside::Said(ways_back(), Instant::now()));
    wake();
}

/// The ways back from click-through, for Settings to say while it is on.
pub fn ways_back() -> String {
    ghost::told(shortcut().as_deref(), system::sees())
}

/// Click-through's shortcut, where shortcuts work anywhere and no other app has it.
fn shortcut() -> Option<String> {
    let cfg = config::load();
    let taken = crate::player::TAKEN.locked().as_ref().is_some_and(|t| t.contains(&Anywhere::ClickThrough));
    (cfg.global_keys && !taken && crate::player::anywhere_note().is_none()).then(|| cfg.anywhere_keys.combo(Anywhere::ClickThrough).name())
}

/// A shortcut that works anywhere: whether it was one of the overlay's.
pub fn pressed(act: Anywhere) -> bool {
    match act {
        Anywhere::Overlay => show(!shown()),
        Anywhere::ClickThrough => click_through(By::Shortcut),
        Anywhere::OverlayLayout if shown() => change(|k| k.dress.layout = k.dress.layout.next()),
        Anywhere::OverlayLayout => {}
        _ => return false,
    }
    true
}

/// A line of the tray's menu picked.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn from_tray(item: tray::Item) {
    match item {
        tray::Item::Overlay => show(!shown()),
        tray::Item::ClickThrough => click_through(By::Tray),
        tray::Item::Open => ask(Ask::Open),
        tray::Item::Quit => ask(Ask::Quit),
    }
}

fn ask(what: Ask) {
    if let Some(ctx) = CTX.get()
        && what != Ask::Like
    {
        // (At once, not in the next frame: hidden, there may be none.)
        let to = |cmd| ctx.send_viewport_cmd_to(ViewportId::ROOT, cmd);
        match what {
            Ask::Quit => to(ViewportCommand::Close),
            _ => {
                come_back();
                to(ViewportCommand::Minimized(false));
                to(ViewportCommand::Focus);
            }
        }
    }
    ASKED.locked().push(what);
    wake();
}

/// What the main window tells the overlay each frame: what only it knows.
#[derive(Clone, Default)]
pub struct Feed {
    pub player: Option<crate::player::PlayerHandle>,
    /// A test run's made-up music.
    pub made_up: bool,
    pub liked: bool,
    /// The song's words, and which song's.
    pub lines: Arc<Vec<crate::lyrics::Line>>,
    pub heard: Arc<Vec<(u32, String)>>,
    pub lines_of: (String, bool),
    /// Lit word by word where the words' times are known.
    pub by_word: bool,
    pub picture: Option<crate::video::Picture>,
    pub viz_style: u8,
    pub art: Option<(String, String)>,
    /// The cover, blurred (see `theme::art_vivid`).
    pub soft: Option<egui::TextureHandle>,
    pub backdrop: Option<crate::surface::Shown>,
    /// The main window hears the music itself, and turns the colors by it.
    pub listens: bool,
}

static FEED: Mutex<Option<Feed>> = Mutex::new(None);
/// The playing song's cover, blurred, for Album Art Blur.
static COVER: Mutex<Option<egui::TextureHandle>> = Mutex::new(None);

pub fn note_cover(cover: Option<egui::TextureHandle>) {
    *COVER.locked() = cover;
}

/// How wide what is on it came out, and in which layout (see `Layout::snug`).
static WIDE: Mutex<Option<(look::Layout, f32)>> = Mutex::new(None);

/// The window's size in points, for what is on it now.
fn points(dress: look::Dress) -> egui::Vec2 {
    dress.points(WIDE.locked().filter(|w| w.0 == dress.layout).map(|w| w.1))
}

impl App {
    /// Each frame of the main window's: the overlay's window beside it, if it is on.
    pub(crate) fn overlay(&mut self, ctx: &Context) {
        for what in std::mem::take(&mut *ASKED.locked()) {
            match what {
                Ask::Like => {
                    if let Some(t) = self.player.as_ref().and_then(|p| p.state.locked().current().cloned()) {
                        let liked = self.is_liked(&t.uri);
                        self.like(t, !liked);
                    }
                }
                Ask::Settings => self.open_overlay_settings(ctx),
                Ask::Open | Ask::Quit => {}
            }
        }
        if !shown() || (self.api.is_none() && !self.demo) {
            // (Its window goes, and with it all that was known of it, and its ear.)
            *FEED.locked() = None;
            *LIVE.locked() = None;
            return;
        }
        let cur = self.player.as_ref().and_then(|p| p.state.locked().current().cloned());
        // (Asked for as Now Playing asks, but only where they are shown.)
        if let Some(t) = &cur
            && (dress().layout == look::Layout::LyricsBar || (dress().layout == look::Layout::PureText && now(|k| k.lyric)))
            && !(matches!(self.nav, Some(crate::Nav::NowPlaying)) && self.show_lyrics)
        {
            self.want_lyrics(ctx, t, None);
        }
        let voiced = self.player.as_ref().is_some_and(|p| p.state.locked().voiced().is_some());
        let uri = cur.as_ref().map(|t| t.uri.clone()).unwrap_or_default();
        let had = FEED.locked().take().unwrap_or_default();
        let (key, lines) = match &self.lyrics {
            Some((key, Some(lines))) if key.starts_with(&uri) => (key.clone(), Some(lines)),
            _ => (String::new(), None),
        };
        let of = (key.clone(), !self.lyric_heard.is_empty());
        let same = had.lines_of == of && lines.map_or(had.lines.is_empty(), |l| *l == *had.lines);
        let (lines, heard) = if same { (had.lines, had.heard) } else { (Arc::new(lines.cloned().unwrap_or_default()), Arc::new(self.lyric_heard.clone())) };
        let feed = Feed {
            player: self.player.clone(),
            made_up: self.viz_made_up(),
            liked: cur.as_ref().is_some_and(|t| self.is_liked(&t.uri)),
            lines,
            heard,
            lines_of: of,
            by_word: self.lyric_words > 0,
            // (Only with the video's own sound on, when it is known: never looked for from here.)
            picture: cur.as_ref().filter(|_| voiced).and_then(|t| self.has_video(ctx, t)),
            viz_style: self.viz_style,
            art: self.big_art.clone().filter(|(of, _)| *of == uri),
            soft: COVER.locked().clone(),
            backdrop: self.backdrop.clone(),
            listens: !self.spectrum.is_empty(),
        };
        *FEED.locked() = Some(feed);
        let builder = opened();
        ctx.show_viewport_deferred(window(), builder, |ui, _| {
            let mut held = LIVE.locked();
            held.get_or_insert_with(Default::default).frame(ui);
        });
    }
}

/// The window as it is opened, and kept while it is there. (Only its size in this changes: a
/// place said again here would put it back wherever it was opened.)
fn opened() -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(TITLE)
        .with_decorations(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        .with_drag_and_drop(false)
        .with_window_type(egui::X11WindowType::Utility)
        .with_min_inner_size(vec2(1.0, 1.0))
        .with_inner_size(points(dress()) + egui::Vec2::splat(2.0 * look::ROOM))
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);

/// The overlay's window as it goes from frame to frame.
#[derive(Default)]
struct Live {
    music: draw::Music,
    face: draw::Face,
    pace: Pace,
    eyes: Option<system::Eyes>,
    monitors: Vec<Monitor>,
    asked: Option<Instant>,
    /// Where it is being sent, in pixels, and how often that was asked.
    want: Option<([i32; 2], u8)>,
    /// Where it was last seen, and since when.
    seen: Option<([i32; 2], Instant)>,
    placed: bool,
    /// How large it was drawn last, in points.
    drawn: Option<egui::Vec2>,
    /// Where on it the pointer took hold.
    grab: Option<[i32; 2]>,
    passes: Option<bool>,
}

/// The name and corners of each: whether any has come, gone or moved.
fn same(a: &[Monitor], b: &[Monitor]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.name == b.name && a.corner() == b.corner() && a.work() == b.work())
}

/// Where the overlay goes with `all` the monitors there are, `size` big: where it was left on
/// the first that is there of those it was on; or, on none of them, as near as that comes on
/// the main one; or, never left anywhere, where the `mini` player was before there was this;
/// or the top right.
fn home(kept: &Kept, all: &[Monitor], size: [i32; 2], mini: Option<[i32; 2]>) -> Option<[i32; 2]> {
    let Some(first) = all.iter().find(|m| m.has_room()) else { return mini.filter(|_| kept.places.is_empty()) };
    let on = |m: &Monitor, at: [i32; 2]| {
        let corner = m.corner();
        pin::brought_back(std::slice::from_ref(m), [0, 1].map(|i| pin::px(i64::from(corner[i]) + i64::from(at[i]))), size)
    };
    let Some(last) = kept.places.first() else {
        if let Some(mini) = mini {
            return Some(pin::brought_back(all, mini, size));
        }
        let [_, top, right, _] = first.work();
        return Some(pin::snapped(std::slice::from_ref(first), [right.saturating_sub(size[0]), top], size));
    };
    let m = all.iter().find(|m| m.name == last.monitor && m.has_room()).unwrap_or(first);
    let at = on(m, last.at);
    // (Another song is on now: it grows and shrinks away from the edge it was at.)
    Some(last.wide.filter(|w| *w > 0 && *w != size[0]).map_or(at, |wide| {
        let corner = m.corner();
        resized(std::slice::from_ref(m), [0, 1].map(|i| pin::px(i64::from(corner[i]) + i64::from(last.at[i]))), [wide, size[1]], size)
    }))
}

/// Where it goes from `at` as it turns from `was` big into `size`: the side nearest to the
/// monitor's edge stays where it is, or its middle, if that is the monitor's; and all of it
/// stays in the monitor's room.
fn resized(all: &[Monitor], at: [i32; 2], was: [i32; 2], size: [i32; 2]) -> [i32; 2] {
    let Some(m) = pin::monitor_of(all, at, was) else { return at };
    let w = m.work();
    let to = [0, 1].map(|i| {
        let [at, was, size, from, to] = [at[i], was[i], size[i], w[i], w[i + 2]].map(i64::from);
        let off = (2 * at + was) - (from + to);
        let by = was - size;
        pin::px(at + if off.abs() <= 4 { by / 2 } else if off > 0 { by } else { 0 })
    });
    pin::brought_back(std::slice::from_ref(m), to, size)
}

impl Live {
    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // (Closed by the system, or by Alt+F4: put away, not brought back at once.)
        if ctx.input(|i| i.viewport().close_requested()) {
            return show(false);
        }
        pass_on(&ctx);
        let Some(feed) = FEED.locked().clone() else { return };
        let kept = Kept { dress: dress(), ..now(Kept::clone) };
        theme::tick(&ctx);
        let hatch = Hatch { ghost: kept.click_through, alt: ghost::alt(), over: ghost::over(), held: self.grab.is_some() };
        let passes = hatch.passes();
        if self.passes != Some(passes) {
            self.passes = Some(passes);
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passes));
        }
        #[cfg(windows)]
        system::window::OVERLAY.keep(passes, false);
        self.place(&ctx, &kept);
        let over = if hatch.ghost { hatch.lent() } else { ctx.input(|i| i.pointer.latest_pos().is_some_and(|at| i.pointer.has_pointer() && ui.max_rect().shrink(look::ROOM).contains(at))) };
        #[cfg(feature = "dev")]
        let over = over || sheet::hovered();
        let done = self.face.draw(ui, &kept, &feed, &mut self.music, draw::Seen { over: over && !passes, lent: hatch.lent() });
        let wide = done.wide.map(|w| (kept.dress.layout, w));
        if *WIDE.locked() != wide {
            *WIDE.locked() = wide;
            // (The window is opened, and made larger, from the main one's frame.)
            ctx.request_repaint_of(ViewportId::ROOT);
            ctx.request_repaint();
        }
        self.drag(&ctx, &done.ground, kept.snap);
        if done.ground.secondary_clicked() {
            let mut aside = ASIDE.locked();
            *aside = (*aside != Some(Aside::Menu)).then_some(Aside::Menu);
        } else if done.ground.clicked() {
            ASIDE.locked().take_if(|a| *a == Aside::Menu);
        }
        self.aside(&ctx);
        #[cfg(feature = "dev")]
        sheet::frame(&ctx, false);
        crate::views::point_at_clickable(&ctx);
        let seen = crate::in_view(&ctx);
        let moving = Moving { touch: done.moving.touch || self.grab.is_some() || self.want.is_some(), ..done.moving };
        let wait = self.pace.step(if seen { moving } else { Moving::default() }, ctx.input(|i| i.stable_dt));
        // (Paused, even the time stands still.)
        ctx.request_repaint_after(if (!done.playing && moving == Moving::default()) || !seen { Duration::from_secs(1) } else { wait });
    }

    /// Where it is, and back onto a monitor that is there.
    fn place(&mut self, ctx: &Context, kept: &Kept) {
        let ppp = ctx.pixels_per_point();
        SCALE.store((ppp / ctx.zoom_factor()).to_bits(), Ordering::Relaxed);
        let size = points(kept.dress) * ppp;
        let size = [size.x.round() as i32, size.y.round() as i32];
        let is = own_rect(ctx).map(|r| [(r.min.x * ppp).round() as i32, (r.min.y * ppp).round() as i32]);
        if let Some(is) = is {
            ghost::at([is[0], is[1], is[0].saturating_add(size[0]), is[1].saturating_add(size[1])]);
        }
        // (Not before it is known how wide it is.)
        if kept.dress.layout.snug().is_some() && WIDE.locked().is_none_or(|w| w.0 != kept.dress.layout) {
            return;
        }
        let first = !self.placed;
        if self.asked.is_none_or(|at| at.elapsed() > Duration::from_secs(2)) || first {
            self.asked = Some(Instant::now());
            let all = pin::monitors();
            if first || !same(&all, &self.monitors) {
                self.monitors = all;
                self.placed = true;
                let mini = config::load().mini_pos.filter(|_| first).map(|at| at.map(|v| (v * scale()) as i32));
                let to = home(kept, &self.monitors, size, mini);
                self.want = to.map(|to| (to, 0));
                self.seen = None;
            }
        }
        let points = points(kept.dress);
        if let Some(was) = self.drawn.replace(points).filter(|was| *was != points)
            && self.grab.is_none()
            && let Some(from) = self.want.map(|w| w.0).or(is)
        {
            let was = [(was.x * ppp).round() as i32, (was.y * ppp).round() as i32];
            let to = resized(&self.monitors, from, was, size);
            self.want = Some((to, 0));
        }
        if let (Some((to, tries)), Some(is)) = (self.want, is)
            && self.grab.is_none()
        {
            if is[0].abs_diff(to[0]) <= 1 && is[1].abs_diff(to[1]) <= 1 || tries >= 20 {
                self.want = None;
                self.seen = Some((is, Instant::now()));
            } else {
                self.want = Some((to, tries + 1));
                send(ctx, to);
            }
        }
        // Moved by something else (the system's own drag, its snapping keys): kept once it rests.
        if self.want.is_none()
            && self.grab.is_none()
            && let Some(is) = is
        {
            match self.seen {
                Some((at, since)) if at == is => {
                    if since.elapsed() > Duration::from_millis(400) && self.rested(is, size) {
                        self.seen = Some((is, Instant::now()));
                    }
                }
                _ => self.seen = Some((is, Instant::now())),
            }
        }
    }

    /// It rests at `is`: kept as where it was left there, with how it looks. On a monitor it
    /// has been on before, it looks as it did there. Whether anything was new.
    fn rested(&self, is: [i32; 2], size: [i32; 2]) -> bool {
        let Some(m) = pin::monitor_of(&self.monitors, is, size) else { return false };
        let (at, name) = ([0, 1].map(|i| is[i].saturating_sub(m.corner()[i])), m.name.clone());
        let new = now(|k| k.places.first().is_none_or(|p| p.monitor != name || p.at != at || p.dress != k.dress));
        if new {
            change(|k| {
                if k.places.first().is_some_and(|p| p.monitor != name) {
                    k.arrives(&name);
                }
                let wide = k.dress.layout.snug().map(|_| size[0]);
                k.left(&name, at, wide);
            });
        }
        new
    }

    /// Dragged by anywhere on it that is no button.
    fn drag(&mut self, ctx: &Context, ground: &egui::Response, snap: bool) {
        let eyes = self.eyes.get_or_insert_with(system::Eyes::new);
        let ppp = ctx.pixels_per_point();
        let size = ground.rect.size() * ppp;
        let size = [size.x.round() as i32, size.y.round() as i32];
        if ground.drag_started_by(egui::PointerButton::Primary) {
            let is = ctx.input(|i| i.viewport().outer_rect);
            // (By where it was pressed: a drag is one only a little way on.)
            let by = ctx.input(|i| i.pointer.press_origin()).map(|p| p - egui::Vec2::splat(look::ROOM)).map(|p| [(p.x * ppp).round() as i32, (p.y * ppp).round() as i32]);
            match (eyes.look().1.and(by), is) {
                (Some(by), Some(_)) => {
                    self.grab = Some(by);
                    self.monitors = pin::monitors();
                }
                // (Where the system doesn't say where the pointer is, it moves the window.)
                _ => ctx.send_viewport_cmd(ViewportCommand::StartDrag),
            }
        }
        let Some(grab) = self.grab else { return };
        if let Some(p) = eyes.look().1 {
            let to = [0, 1].map(|i| p[i].saturating_sub(grab[i]));
            let to = if snap { pin::snapped(&self.monitors, to, size) } else { to };
            if self.want.is_none_or(|w| w.0 != to) {
                self.want = Some((to, 0));
                send(ctx, to);
            }
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.grab = None;
        }
    }

    /// Its menu, or what is said, in a window beside it: it has no room for either itself.
    fn aside(&mut self, ctx: &Context) {
        let what = {
            let mut held = ASIDE.locked();
            held.take_if(|a| matches!(a, Aside::Said(_, at) if at.elapsed().as_secs_f32() > SAID_FOR));
            held.clone()
        };
        let Some(what) = what else { return };
        let ppp = ctx.pixels_per_point();
        let at = own_rect(ctx);
        let size = menu::size(ctx, what == Aside::Menu);
        let builder = ViewportBuilder::default().with_title(BESIDE).with_decorations(false).with_transparent(true).with_has_shadow(false).with_resizable(false).with_always_on_top().with_taskbar(false).with_active(what == Aside::Menu);
        let builder = builder.with_drag_and_drop(false).with_window_type(egui::X11WindowType::Utility).with_mouse_passthrough(what != Aside::Menu).with_inner_size(size);
        let builder = match at {
            Some(at) => {
                let px = |v: egui::Vec2| [(v.x * ppp).round() as i32, (v.y * ppp).round() as i32];
                let room = pin::monitor_of(&self.monitors, px(at.min.to_vec2()), px(at.size())).map(Monitor::work);
                let room = room.map(|[l, t, r, b]| egui::Rect::from_min_max(pos2(l as f32, t as f32) / ppp, pos2(r as f32, b as f32) / ppp));
                builder.with_position(menu::beside(at, size, room))
            }
            None => builder,
        };
        ctx.show_viewport_deferred(beside(), builder, move |ui, _| menu::draw(ui, &what));
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// Where it is on the screen, without the `ROOM` its window has round it.
fn own_rect(ctx: &Context) -> Option<egui::Rect> {
    ctx.input(|i| i.viewport().outer_rect).map(|r| r.shrink(look::ROOM))
}

fn send(ctx: &Context, to: [i32; 2]) {
    let (ppp, room) = (ctx.pixels_per_point(), look::ROOM);
    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(to[0] as f32 / ppp - room, to[1] as f32 / ppp - room)));
}

/// A repaint asked of the context goes to whichever window is being drawn just then. One that
/// a job in the background asked for while this was, was meant for the main window: told by
/// where in noobify it was asked from.
fn pass_on(ctx: &Context) {
    if ctx.repaint_causes().iter().any(|c| meant_for_main(c.file)) {
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn meant_for_main(file: &str) -> bool {
    let file = file.replace('\\', "/");
    file.starts_with("src/") && !file.starts_with("src/overlay") && !["src/theme.rs", "src/flow.rs", "src/spinner.rs"].contains(&file.as_str())
}

#[cfg(test)]
#[path = "overlay/tests.rs"]
mod tests;
