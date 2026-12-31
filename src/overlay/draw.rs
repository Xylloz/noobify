//! The overlay drawn: each of the surfaces under each of the layouts.
//!
//! Every color is the theme's as it is on screen now (`theme::pal`). What is written is held
//! to 4.5:1 over whatever the surface comes out as on pure white and on pure black (see
//! `look::inks`): where the surface alone doesn't do that, each letter has a tight shade in
//! its own outline. Never a box.

use super::look::{self, Inks, Kept, Layout, Moving, Surface};
use super::{Ask, Feed, ask};
use crate::Locked;
use crate::barviz::{BarViz, BarVizKind, Over};
use crate::player::PlayerHandle;
use crate::songs::{HEART, HEART_OUTLINE};
use crate::theme::{self, Palette};
use crate::views::{cover, hover};
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Galley, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::sync::Arc;

const BANDS: usize = 96;
/// How much of the visualizer there is behind Compact Strip's words.
const BREATH: f32 = 0.6;
/// How long the buttons take to come and go.
const REVEAL: f32 = 0.15;

/// The overlay's own ear: its visualizer goes on whatever the main window is showing.
#[derive(Default)]
pub struct Music {
    viz: Option<crate::viz::Viz>,
    ear: crate::ear::Ear,
    bar: BarViz,
    tint: crate::flow::Tinting,
    bars: Vec<f32>,
    beat: f32,
}

impl Music {
    /// A frame of what is sounding, or of what a silent test run makes up. Nothing at all is
    /// worked out with no visualizer to show it, or once it has settled after a pause.
    fn hear(&mut self, ui: &Ui, feed: &Feed, wanted: bool, playing: bool) -> bool {
        let settling = self.bars.iter().any(|b| *b > 0.01) || (!self.bars.is_empty() && self.bar.there());
        if !wanted || !(playing || settling) {
            if !self.bars.is_empty() {
                self.bars.clear();
                self.beat = 0.0;
                self.viz = None;
            }
            return false;
        }
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        if feed.made_up {
            let t = crate::record::viz_still().unwrap_or(ui.input(|i| i.time) as f32);
            (self.bars, self.beat) = crate::views::made_up_music(t, BANDS, 1.0);
        } else {
            let viz = self.viz.get_or_insert_with(crate::viz::Viz::new);
            self.bars = viz.bars(BANDS, dt, playing).0.to_vec();
            self.beat = viz.beat();
        }
        if !feed.listens {
            // (The main window rests: the accents still go with the beat.)
            crate::hue::hear(self.beat, self.bars.iter().take(8).sum::<f32>() / 8.0);
        }
        true
    }

    /// The player bar's visualizer in `area`, as every other place draws it, less solid
    /// behind `words`.
    fn paint(&mut self, ui: &Ui, area: Rect, kind: BarVizKind, grounds: &[Color32], inks: &Inks, words: &[Over], feed: &Feed) {
        if kind == BarVizKind::Off || self.bars.is_empty() {
            return;
        }
        let now = crate::flow::time(ui.ctx());
        let grounds = if inks.shade { std::slice::from_ref(&inks.under) } else { grounds };
        let ground = grounds.first().copied().unwrap_or(inks.under);
        let tint = self.tint.step(&tint_on(ground), now);
        let look = self.bar.look(tint, grounds, &[inks.text, inks.quiet]).lit(crate::hue::party());
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let heard = if feed.made_up { self.ear.imagine(&self.bars, self.beat, now, dt) } else { self.ear.listen(dt) };
        let audio = crate::barviz::Audio { now, bars: &self.bars, beat: self.beat, heard: &heard, trace: self.ear.trace(), still: theme::still() };
        let shape = self.bar.shape(area, ui.pixels_per_point(), kind, &look, words, &audio);
        // (A breath behind the words, not a picture of its own.)
        let mut painter = ui.painter().with_clip_rect(area);
        painter.multiply_opacity(BREATH);
        painter.add(shape);
    }
}

/// The visualizer's colors on `ground`: the accent the rest of the overlay has now, whatever
/// colors the song gives the main window's, so that all of a window this small is of a piece.
pub fn tint_on(ground: Color32) -> crate::flow::Tint {
    let p = theme::pal();
    crate::flow::Tint::of(&theme::VizInk::on(ground), p.accent, |k| p.accent.lerp_to_gamma(p.accent2, 0.15 * k))
}

/// What the overlay keeps from one frame to the next.
#[derive(Default)]
pub struct Face {
    /// The song its title belongs to, and when it came or was last pointed at (in seconds).
    of: String,
    since: f64,
    was_over: bool,
    /// The line being sung, and when it was begun.
    line: Option<(usize, f64)>,
    /// Where the seek bar is being dragged to, and in which song.
    seeking: Option<(f32, u64)>,
    /// When the volume was last turned here.
    told: Option<f64>,
    /// How wide it was last, in which layout.
    wide: Option<(Layout, f32)>,
}

/// Who has the pointer.
#[derive(Clone, Copy, Default)]
pub struct Seen {
    pub over: bool,
    /// Alt is held, and it is the listener's for as long.
    pub lent: bool,
}

pub struct Done {
    /// All of it that is no button.
    pub ground: egui::Response,
    pub moving: Moving,
    pub playing: bool,
    /// How wide what is on it is, at Medium, where the window goes by that.
    pub wide: Option<f32>,
}

/// What is playing, as this frame has it.
struct Song {
    track: Option<crate::Track>,
    playing: bool,
    loading: bool,
    pos: u32,
    length: u32,
    /// The words' clock, where they have one.
    sung: Option<u32>,
}

impl Song {
    fn now(feed: &Feed) -> Self {
        let Some(player) = &feed.player else { return Song { track: None, playing: false, loading: false, pos: 0, length: 0, sung: None } };
        let s = player.state.locked();
        let (track, playing, loading, pos, length) = (s.current().cloned(), s.playing, s.loading, s.position_ms(), s.length_ms());
        let voiced = s.voiced().map(str::to_owned);
        drop(s);
        // (As Now Playing reckons it, see `video::SyncClock`.)
        let sung = track.as_ref().filter(|_| !feed.lines.is_empty()).and_then(|t| {
            let raw = (i64::from(pos) - crate::output::EXTRA_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed) as i64).max(0) as u32;
            let on_video = voiced.as_deref().is_some_and(|v| feed.lines_of.0 == crate::lyric_key(&t.uri, Some(v)));
            let clock = crate::video::SyncClock::derive(raw, t.duration_ms, feed.picture.as_ref(), crate::video::choice(t), voiced.as_deref(), on_video).lyrics;
            let audio = crate::lyrics::audio_heard(t, clock.offset_voiced(voiced.as_deref()));
            (!clock.unplaced()).then(|| crate::lyrics::at_offset(clock.pos_ms(), crate::lyrics::offset(&t.uri, &audio)))
        });
        Song { track, playing, loading, pos: pos.min(length), length, sung }
    }

    fn done(&self) -> f32 {
        if self.length == 0 { 0.0 } else { self.pos as f32 / self.length as f32 }
    }
}

/// The line being sung at `pos`: its place among them. None before the first, and with no
/// line that is timed.
pub fn line_at(lines: &[crate::lyrics::Line], pos: u32) -> Option<usize> {
    lines.iter().rposition(|(at, _)| at.is_some_and(|at| at <= pos))
}

/// How far along a title too long for its room is, `t` seconds after it came or was pointed
/// at, `spare` points longer than its room: it waits, passes to its end, waits, comes back,
/// and after doing so twice rests. And whether it is on its way.
pub fn passing(t: f32, spare: f32) -> (f32, bool) {
    const WAIT: f32 = 1.4;
    const SPEED: f32 = 28.0;
    if spare <= 0.0 {
        return (0.0, false);
    }
    let way = spare / SPEED;
    let whole = 2.0 * (WAIT + way);
    if t >= 2.0 * whole {
        return (0.0, false);
    }
    let t = t % whole;
    if t < WAIT {
        (0.0, false)
    } else if t < WAIT + way {
        ((t - WAIT) * SPEED, true)
    } else if t < 2.0 * WAIT + way {
        (spare, false)
    } else {
        (spare - (t - 2.0 * WAIT - way) * SPEED, true)
    }
}

/// The shade round each letter and sign on what can be seen through: where each pass of it
/// lies, in points at Medium, and how solid it is. A line round the letter no wider than a
/// pixel, a drop right under it, and a breath that is gone three points out.
const SHADE: [(f32, f32, f32); 19] = {
    const N: f32 = 0.75;
    const M: f32 = 0.34;
    const G: f32 = 0.11;
    [
        (0.8, 0.0, N), (-0.8, 0.0, N), (0.0, 0.8, N), (0.0, -0.8, N), (0.6, 0.6, N), (-0.6, 0.6, N), (0.6, -0.6, N), (-0.6, -0.6, N),
        (0.0, 1.4, M), (0.6, 1.3, M), (-0.6, 1.3, M),
        (2.0, 0.2, G), (-2.0, 0.2, G), (0.0, 2.3, G), (0.0, -1.8, G), (1.4, 1.6, G), (-1.4, 1.6, G), (1.4, -1.2, G), (-1.4, -1.2, G),
    ]
};
/// A signal's or a sign's shape about `at`, half as high as `k`.
#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Prev,
    Play,
    Pause,
    Next,
}

fn sign(which: Sign, at: egui::Pos2, k: f32, ink: Color32) -> Vec<egui::Shape> {
    // (Its corners are a little round: a line of its own color round it.)
    let line = Stroke::new(k * 0.34, ink);
    let wedge = |x: f32, way: f32, k: f32| {
        let h = k * 0.83;
        egui::Shape::convex_polygon(vec![pos2(x - way * h * 0.80, at.y - h), pos2(x + way * h * 0.86, at.y), pos2(x - way * h * 0.80, at.y + h)], ink, line)
    };
    let bar = |x: f32, wide: f32| egui::Shape::rect_filled(Rect::from_center_size(pos2(x, at.y), vec2(wide, k * 2.0)), wide * 0.35, ink);
    match which {
        Sign::Play => vec![wedge(at.x + k * 0.10, 1.0, k)],
        Sign::Pause => [-0.52, 0.52].map(|x| bar(at.x + k * x, k * 0.62)).into(),
        Sign::Next => vec![wedge(at.x - k * 0.22, 1.0, k), bar(at.x + k * 0.92, k * 0.36)],
        Sign::Prev => vec![wedge(at.x + k * 0.22, -1.0, k), bar(at.x - k * 0.92, k * 0.36)],
    }
}

/// What is behind `parts` (each with how far it has come in) as they are drawn in `within`: one
/// soft dark for all of them together, round at its ends, that goes in a long round from
/// nothing at its outline to its deepest well inside. It has no edge and no corner, and is
/// gone before `within` ends.
pub fn scrim(parts: &[(Rect, f32)], k: f32, inks: &Inks, within: Rect) -> egui::Shape {
    let there = || parts.iter().filter(|(r, a)| r.is_positive() && *a > 0.0);
    let all = there().fold(Rect::NOTHING, |all, (r, _)| all.union(*r));
    let most = there().map(|(_, a)| *a).fold(0.0, f32::max);
    let area = all.expand2(vec2(34.0, 24.0) * k).intersect(within);
    if !all.is_positive() || !drawable(area) {
        return egui::Shape::Noop;
    }
    let half = area.size() / 2.0;
    let r = half.min_elem();
    let deep = |at: egui::Pos2| {
        let past = (at - area.center()).abs() - half + egui::Vec2::splat(r);
        let v = ((r - past.max(egui::Vec2::ZERO).length()) / r).clamp(0.0, 1.0);
        most * v * v * (3.0 - 2.0 * v)
    };
    // (No finer than the eye needs, however large the window.)
    let [across, down] = [(area.width() / 5.0).ceil().clamp(1.0, 128.0) as usize, (area.height() / 2.5).ceil().clamp(1.0, 64.0) as usize];
    let mut mesh = egui::Mesh::default();
    for j in 0..=down {
        for i in 0..=across {
            let at = pos2(egui::lerp(area.x_range(), i as f32 / across as f32), egui::lerp(area.y_range(), j as f32 / down as f32));
            mesh.colored_vertex(at, inks.under.gamma_multiply(inks.scrim * deep(at)));
        }
    }
    let wide = across as u32 + 1;
    for y in 0..down as u32 {
        for x in 0..across as u32 {
            let i = y * wide + x;
            mesh.add_triangle(i, i + 1, i + wide);
            mesh.add_triangle(i + 1, i + wide, i + wide + 1);
        }
    }
    egui::Shape::mesh(mesh)
}

/// Whether there is anything of `area` to draw on: a window that is opening, put away or on
/// its way to another monitor can be smaller than the room round the overlay, or no size at all.
fn drawable(area: Rect) -> bool {
    area.is_positive() && area.is_finite()
}

/// `area` with round corners, `px` a pixel, each row of it in the color `at` gives its height,
/// from 0 at the top to 1 at the foot.
pub fn graded(area: Rect, radius: f32, px: f32, at: impl Fn(f32) -> Color32) -> egui::Shape {
    if !drawable(area) {
        return egui::Shape::Noop;
    }
    let (high, r) = (area.height(), radius.clamp(0.0, area.size().min_elem() / 2.0));
    let mut rows: Vec<f32> = (0..=32).map(|i| high * i as f32 / 32.0).collect();
    rows.extend((0..=(2.0 * r / px) as usize).flat_map(|i| { let y = i as f32 * px / 2.0; [y, high - y] }));
    rows.sort_by(f32::total_cmp);
    rows.dedup_by(|a, b| (*a - *b).abs() < px * 0.2);
    let mut mesh = egui::Mesh::default();
    for (n, y) in rows.iter().enumerate() {
        let up = (r - y.min(high - y)).clamp(0.0, r);
        let inset = r - (r * r - up * up).max(0.0).sqrt();
        let (ink, y) = (at(y / high), area.top() + y);
        // (Half a pixel to nothing at each side, or its round corners would be stairs.)
        let soft = if up > 0.0 { px / 2.0 } else { 0.0 };
        for (x, ink) in [(area.left() + inset - soft, Color32::TRANSPARENT), (area.left() + inset + soft, ink), (area.right() - inset - soft, ink), (area.right() - inset + soft, Color32::TRANSPARENT)] {
            mesh.colored_vertex(pos2(x, y), ink);
        }
        if n > 0 {
            let i = n as u32 * 4;
            for x in 0..3 {
                mesh.add_triangle(i + x, i + x + 1, i + x - 4);
                mesh.add_triangle(i + x + 1, i + x - 4, i + x - 3);
            }
        }
    }
    egui::Shape::mesh(mesh)
}

/// What a frame is drawn with.
struct Pen<'a> {
    ui: &'a Ui,
    area: Rect,
    p: Palette,
    ink: Inks,
    /// Medium's points to these.
    k: f32,
    /// What was written, for the visualizer to keep clear of.
    words: std::cell::RefCell<Vec<Over>>,
    /// What needs a scrim behind it, and the shape kept free for them before any of it.
    parts: std::cell::RefCell<Vec<(Rect, f32)>>,
    scrim: egui::layers::ShapeIdx,
}

/// The shade round `galley` written at `at`.
pub fn shaded(painter: &egui::Painter, at: egui::Pos2, galley: &Arc<Galley>, k: f32, inks: &Inks, fade: f32) {
    for (x, y, a) in SHADE {
        painter.galley_with_override_text_color(at + vec2(x, y) * k, galley.clone(), inks.under.gamma_multiply(a * fade));
    }
}

impl<'a> Pen<'a> {
    fn new(ui: &'a Ui, area: Rect, p: Palette, ink: Inks, k: f32) -> Self {
        Pen { ui, area, p, ink, k, words: Default::default(), parts: Default::default(), scrim: ui.painter().add(egui::Shape::Noop) }
    }

    /// Whether what is written needs its own shade.
    fn bare(&self) -> bool {
        self.ink.shade
    }

    /// Something is in `rect` that has to be read.
    fn part(&self, rect: Rect, fade: f32) {
        if self.bare() {
            self.parts.borrow_mut().push((rect, fade));
        }
    }

    /// All is written: what goes behind it is known.
    fn done(&self) {
        let parts = self.parts.take();
        if self.ink.scrim > 0.0 && !parts.is_empty() {
            self.ui.painter().set(self.scrim, scrim(&parts, self.k, &self.ink, self.area));
        }
    }

    fn font(&self, size: f32) -> FontId {
        FontId::new(size * self.k, FontFamily::Name(crate::fonts::OVERLAY[0].into()))
    }

    fn bold(&self, size: f32) -> FontId {
        FontId::new(size * self.k, FontFamily::Name(crate::fonts::OVERLAY[1].into()))
    }

    fn laid(&self, text: &str, font: FontId, room: f32, rows: usize) -> Arc<Galley> {
        let text = theme::drawable(self.ui.ctx(), text, &font).into_owned();
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, Color32::PLACEHOLDER);
        job.wrap = egui::text::TextWrapping { max_rows: rows, break_anywhere: rows == 1, ..egui::text::TextWrapping::truncate_at_width(room) };
        self.ui.painter().layout_job(job)
    }

    fn on_pixel(&self, at: egui::Pos2) -> egui::Pos2 {
        let px = self.ui.pixels_per_point();
        pos2((at.x * px).round() / px, (at.y * px).round() / px)
    }

    fn put(&self, painter: &egui::Painter, at: egui::Pos2, galley: &Arc<Galley>, ink: Color32, fade: f32) {
        if fade <= 0.0 {
            return;
        }
        let at = self.on_pixel(at);
        if self.bare() {
            shaded(painter, at, galley, self.k, &self.ink, fade);
        }
        painter.galley_with_override_text_color(at, galley.clone(), ink.gamma_multiply(fade));
        self.wrote(Rect::from_min_size(at, galley.size()).intersect(painter.clip_rect()), ink, fade);
    }

    fn wrote(&self, place: Rect, ink: Color32, fade: f32) {
        self.part(place, fade);
        self.words.borrow_mut().push(Over { place, strong: ink == self.ink.text });
    }

    /// One longer than `room`, `off` points of it past the left side: letter by letter it goes
    /// toward a side it is cut at, and one that would be cut through isn't there at all.
    fn passes(&self, room: Rect, galley: &Arc<Galley>, off: f32, ink: Color32, fade: f32) {
        const SOFT: f32 = 26.0;
        let at = self.on_pixel(pos2(room.left() - off, room.center().y - galley.size().y / 2.0));
        let (soft, spare) = (SOFT * self.k, (galley.size().x - room.width()).max(0.0));
        let (left, right) = ((off / soft).clamp(0.0, 1.0), ((spare - off) / soft).clamp(0.0, 1.0));
        let seen = |x: std::ops::Range<f32>| {
            let near = |far: f32, cut: f32| (1.0 - cut * (1.0 - (far / soft).clamp(0.0, 1.0))) * (1.0 + far / 2.0).clamp(0.0, 1.0);
            near(x.start - room.left(), left).min(near(room.right() - x.end, right)) * fade
        };
        let inked = |ink: Color32| {
            let mut own = (**galley).clone();
            for placed in &mut own.rows {
                let mut row = (*placed.row).clone();
                // (Four corners to a letter.)
                for letter in row.visuals.mesh.vertices.chunks_mut(4) {
                    let (from, to) = letter.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v.pos.x), b.max(v.pos.x)));
                    let ink = ink.gamma_multiply(seen(at.x + placed.pos.x + from..at.x + placed.pos.x + to));
                    letter.iter_mut().for_each(|v| v.color = ink);
                }
                placed.row = Arc::new(row);
            }
            Arc::new(own)
        };
        let painter = self.ui.painter().with_clip_rect(room.expand2(vec2(1.0, 5.0)));
        if self.bare() {
            let shade = inked(self.ink.under);
            for (x, y, a) in SHADE {
                painter.add(egui::epaint::TextShape { opacity_factor: a, ..egui::epaint::TextShape::new(at + vec2(x, y) * self.k, shade.clone(), Color32::TRANSPARENT) });
            }
        }
        painter.galley(at, inked(ink), Color32::TRANSPARENT);
        self.wrote(room.with_min_y(at.y).with_max_y(at.y + galley.size().y), ink, fade);
    }

    /// One line in `rect`, cut short where it doesn't fit.
    fn line(&self, rect: Rect, text: &str, font: FontId, ink: Color32, align: Align2, fade: f32) {
        self.lines(rect, text, font, ink, align, fade, 1);
    }

    /// The same in `rows` lines at the most.
    #[expect(clippy::too_many_arguments)]
    fn lines(&self, rect: Rect, text: &str, font: FontId, ink: Color32, align: Align2, fade: f32, rows: usize) {
        let galley = self.laid(text, font, rect.width(), rows);
        let at = align.align_size_within_rect(galley.size(), rect).min;
        self.put(self.ui.painter(), at, &galley, ink, fade);
    }

    /// A title in `rect`: whole, or passing by if it is longer. Whether it is moving.
    fn title(&self, rect: Rect, text: &str, font: FontId, t: f32, fade: f32) -> bool {
        let whole = self.laid(text, font.clone(), f32::INFINITY, 1);
        let spare = whole.size().x - rect.width();
        let (off, moving) = if theme::still() { (0.0, false) } else { passing(t, spare / self.k) };
        if spare <= 0.0 || (off == 0.0 && !moving) {
            self.line(rect, text, font, self.ink.text, Align2::LEFT_CENTER, fade);
            return false;
        }
        if fade > 0.0 {
            self.passes(rect, &whole, off * self.k, self.ink.text, fade);
        }
        moving && fade > 0.0
    }

    /// A sign with its shade, where it needs one.
    fn sign(&self, which: Sign, at: egui::Pos2, k: f32, ink: Color32, fade: f32) {
        let painter = self.ui.painter();
        if self.bare() {
            for (x, y, a) in SHADE {
                painter.extend(sign(which, at + vec2(x, y) * self.k, k, self.ink.under.gamma_multiply(a * fade)));
            }
        }
        painter.extend(sign(which, at, k, ink.gamma_multiply(fade)));
    }

    /// Something to press in `rect`: how far it is lit, and whether it was clicked.
    fn press(&self, rect: Rect, id: &str, hint: &str, fade: f32) -> (f32, bool) {
        let resp = self.ui.interact(rect, self.ui.scope_id().with(id), Sense::click());
        let lit = self.ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered(), theme::secs(0.12));
        let lit = if resp.is_pointer_button_down_on() { lit * 0.5 } else { lit };
        (lit, hover(resp, hint).clicked() && fade > 0.5)
    }

    /// Previous or next: a sign alone, with a light under it as it is pointed at.
    fn skip(&self, rect: Rect, which: Sign, size: f32, fade: f32) -> bool {
        let (id, hint) = if which == Sign::Prev { ("prev", "Previous") } else { ("next", "Next") };
        let (lit, hit) = self.press(rect, id, hint, fade);
        self.ui.painter().circle_filled(rect.center(), rect.size().min_elem() / 2.0, self.ink.text.gamma_multiply(0.14 * lit * fade));
        self.sign(which, rect.center(), size * self.k, self.ink.text, fade);
        hit
    }

    /// The heart about `at`.
    fn heart(&self, at: egui::Pos2, size: f32, liked: bool, fade: f32) -> bool {
        if fade <= 0.01 {
            return false;
        }
        let (lit, hit) = self.press(Rect::from_center_size(at, egui::Vec2::splat(size * 1.9 * self.k)), "like", if liked { "Unlike" } else { "Like" }, fade);
        let ink = if liked { self.ink.mark } else { self.ink.text };
        let galley = self.ui.painter().layout_no_wrap(if liked { HEART } else { HEART_OUTLINE }.to_owned(), self.font(size * (1.0 + 0.12 * lit)), Color32::PLACEHOLDER);
        let drawn = galley.mesh_bounds;
        let to = if drawn.is_finite() && drawn.width() > 0.0 { at - drawn.center().to_vec2() } else { at - galley.size() / 2.0 };
        if self.bare() {
            shaded(self.ui.painter(), to, &galley, self.k, &self.ink, fade);
        }
        self.ui.painter().galley_with_override_text_color(to, galley, ink.gamma_multiply(fade));
        hit
    }

    /// How far the song is, along `rect`: a hairline, `near` 1 as thick as can be taken hold
    /// of. The accent glows a little with the beat.
    fn hairline(&self, rect: Rect, done: f32, beat: f32, near: f32) {
        let painter = self.ui.painter();
        // (On whole pixels, or it would be a dim line of three.)
        let px = self.ui.pixels_per_point();
        let high = ((rect.height() * (1.0 + near)) * px).round().max(1.0) / px;
        let rect = Rect::from_min_size(self.on_pixel(pos2(rect.left(), rect.center().y - high / 2.0)), vec2(rect.width(), high));
        let round = high / 2.0;
        if self.bare() {
            self.part(rect, 1.0);
            painter.rect_filled(rect.expand(1.0 / px), round + 1.0 / px, self.ink.under.gamma_multiply(0.42));
        }
        painter.rect_filled(rect, round, self.ink.text.gamma_multiply(if self.bare() { 0.55 } else { 0.22 }));
        let on = rect.with_max_x(rect.left() + rect.width() * done.clamp(0.0, 1.0));
        if on.width() > 0.5 {
            painter.rect_filled(on.expand(1.5 * beat), round + 1.5 * beat, self.ink.mark.gamma_multiply(0.30 * beat));
            painter.rect_filled(on, round, self.ink.mark);
        }
        if near > 0.0 {
            painter.circle_filled(pos2(on.right(), rect.center().y), 4.5 * self.k * near, self.ink.text);
        }
    }

    /// A shadow round something at `rect` that has no ground of its own.
    fn lifted(&self, rect: Rect, radius: f32, a: f32) {
        self.ui.painter().add(halo(rect, radius, look::ROOM.min(7.0 * self.k), Color32::BLACK, 0.40 * a));
    }
}

/// `tex` over `area` with its corners rounded, filling it without being squashed.
fn picture(ui: &Ui, area: Rect, radius: f32, tex: &egui::TextureHandle, a: f32) {
    let uv = crate::surface::view(tex.size_vec2(), area.size(), 1.0, [0.5, 0.5]);
    egui::Image::from_texture(tex).uv(uv).corner_radius(radius).tint(Color32::WHITE.gamma_multiply(a)).paint_at(ui, area);
}

/// How solid the glass is at `opacity` percent.
fn glass_solid(opacity: u8) -> f32 {
    1.0 - (1.0 - f32::from(opacity) / 100.0).powf(0.54)
}

/// How solid the blurred cover is at `opacity` percent: its colors are what it is for, so it
/// lets less through than the glass does until it is asked for a good deal.
fn art_solid(opacity: u8) -> f32 {
    1.0 - (1.0 - f32::from(opacity) / 100.0).powf(1.9)
}

/// Everything `surface` may come out as on whatever is under the window, `opacity` percent
/// solid: what must be read on.
pub fn grounds(surface: Surface, p: &Palette, opacity: u8, art: bool) -> Vec<Color32> {
    match surface {
        Surface::MatchTheme if p.base.a() == 255 => theme::viz_grounds(0.0).to_vec(),
        Surface::MatchTheme => {
            let tile = p.floor_tile(&[Color32::WHITE, Color32::BLACK]);
            look::extremes(p.base).map(|g| theme::over(tile, g)).to_vec()
        }
        Surface::ArtBlur if art => {
            let k = art_solid(opacity);
            vivid_ends(p.light()).iter().flat_map(|c| look::extremes(theme::over(p.bg.gamma_multiply(VEIL), *c).gamma_multiply(k))).collect()
        }
        Surface::FrostedGlass | Surface::ArtBlur => {
            // (No word is higher on it than a seventh of the way down.)
            [0.15, 0.5, 1.0].iter().flat_map(|y| look::extremes(glass(p, opacity, *y))).collect()
        }
        Surface::Transparent => vec![Color32::WHITE, Color32::BLACK],
        Surface::Wireframe => look::extremes(wire(p)).to_vec(),
    }
}

/// The least of the background there is over the blurred cover: what its foot has more.
const VEIL: f32 = 0.08;

/// The darkest and the brightest the blurred cover can be (see `theme::art_vivid`).
fn vivid_ends(light: bool) -> [Color32; 2] {
    static ENDS: [std::sync::OnceLock<[Color32; 2]>; 2] = [const { std::sync::OnceLock::new() }; 2];
    *ENDS[usize::from(light)].get_or_init(|| {
        let shine = |c: &Color32| theme::contrast(*c, Color32::BLACK);
        let of = |v: Color32| (0..24).flat_map(move |h| [0.0, 0.12, 0.3].map(move |c| { let [l, ..] = crate::hue::to_oklch(v); theme::vivid(crate::hue::from_oklch([l, c, h as f32 * 15.0]), light) }));
        let all: Vec<Color32> = of(Color32::BLACK).chain(of(Color32::WHITE)).collect();
        let least = all.iter().copied().min_by(|a, b| shine(a).total_cmp(&shine(b)));
        let most = all.iter().copied().max_by(|a, b| shine(a).total_cmp(&shine(b)));
        [least.unwrap_or(Color32::BLACK), most.unwrap_or(Color32::WHITE)]
    })
}

/// The glass `y` of the way down it: a thin deep tint with a breath of the theme's accent,
/// thinner over than under, and on its upper part the light it catches.
fn glass(p: &Palette, opacity: u8, y: f32) -> Color32 {
    let (light, ground) = (p.light(), look::solid(p.bg));
    let own = theme::over(look::solid(p.accent).gamma_multiply(0.03), ground);
    let tint = own.lerp_to_gamma(Color32::WHITE, egui::lerp(if light { 0.75..=0.55 } else { 0.17..=0.07 }, y));
    let k = glass_solid(opacity);
    let sheen = (if light { 0.34 } else { 0.19 }) * (1.0 - y / 0.5).clamp(0.0, 1.0).powf(1.5);
    tint.gamma_multiply((k * (0.93 + 0.14 * y)).min(1.0)).blend(Color32::WHITE.gamma_multiply(sheen))
}

/// The shadow a box casts round itself, `a` solid where it is deepest, under it, and gone at
/// `out`. Nothing of it is within the box: what can be seen through would only be dirtied.
pub fn halo(area: Rect, radius: f32, out: f32, ink: Color32, a: f32) -> egui::Shape {
    if !drawable(area) {
        return egui::Shape::Noop;
    }
    const RINGS: usize = 8;
    const ARC: usize = 10;
    let r = radius.clamp(0.0, area.size().min_elem() / 2.0);
    let inner = area.shrink(r);
    let quarters = [(inner.right_bottom(), 0.0), (inner.left_bottom(), 1.0), (inner.left_top(), 2.0), (inner.right_top(), 3.0)];
    let round: Vec<(egui::Pos2, egui::Vec2)> = quarters.into_iter().flat_map(|(at, q)| (0..=ARC).map(move |i| (at, egui::Vec2::angled((q + i as f32 / ARC as f32) * std::f32::consts::FRAC_PI_2)))).collect();
    let mut mesh = egui::Mesh::default();
    let n = round.len() as u32;
    for ring in 0..=RINGS {
        let far = ring as f32 / RINGS as f32;
        for (at, way) in &round {
            // (Half a pixel in, under the edge's own soft pixel.)
            let to = *at + *way * (r - 0.5 + (out + 0.5) * far);
            let low = 0.40 + 0.60 * (way.y * 0.5 + 0.5);
            mesh.colored_vertex(to, ink.gamma_multiply(a * low * (1.0 - far).powi(2)));
        }
    }
    for ring in 0..RINGS as u32 {
        for i in 0..n {
            let (a, b) = (ring * n + i, ring * n + (i + 1) % n);
            mesh.add_triangle(a, b, a + n);
            mesh.add_triangle(b, a + n, b + n);
        }
    }
    egui::Shape::mesh(mesh)
}

fn wire(p: &Palette) -> Color32 {
    look::afloat(p)[1].gamma_multiply(0.23)
}

/// How round its box is, `k` its size over: as the window's corners go.
fn round(layout: Layout, k: f32, high: f32) -> f32 {
    crate::feel::rounded(layout.radius() * k, high)
}

fn paint_surface(ui: &Ui, area: Rect, kept: &Kept, p: &Palette, feed: &Feed, lit: f32, beat: f32) {
    let d = kept.dress;
    let radius = round(d.layout, d.size.times(), area.height());
    let painter = ui.painter();
    let px = 1.0 / ui.pixels_per_point();
    let edge = |ink: Color32, wide: f32| painter.rect_stroke(area, radius, Stroke::new(wide, ink), StrokeKind::Inside);
    // A line one pixel wide just inside the edge, from `top` to `foot`, each at its left and at
    // its right.
    let bevel = |top: [Color32; 2], foot: [Color32; 2]| {
        let inside = area.shrink(1.5 * px);
        if !drawable(inside) {
            return;
        }
        let mut path = Vec::new();
        egui::epaint::tessellator::path::rounded_rectangle(&mut path, egui::epaint::RoundedRect::new(inside, egui::epaint::CornerRadiusF32::same((radius - 1.5 * px).max(0.0))));
        let stroke = egui::epaint::PathStroke::new_uv(px, move |_, at| {
            let [x, y] = [(at.x - inside.left()) / inside.width(), (at.y - inside.top()) / inside.height()].map(|v| v.clamp(0.0, 1.0));
            top[0].lerp_to_gamma(top[1], x).lerp_to_gamma(foot[0].lerp_to_gamma(foot[1], x), y)
        });
        painter.add(egui::epaint::PathShape { points: path, closed: true, fill: Color32::TRANSPARENT, stroke });
    };
    if d.surface != Surface::Transparent {
        painter.add(halo(area, radius, look::ROOM, Color32::BLACK, if d.surface == Surface::Wireframe { 0.26 } else { 0.42 }));
    }
    match d.surface {
        Surface::MatchTheme => {
            painter.rect_filled(area, radius, p.base);
            if let Some(b) = &feed.backdrop {
                // (What the glass there is set to, as near as one copy of it comes.)
                let (_, soft, _) = crate::surface::between(f32::from(b.glass.frost));
                if let Some(tex) = b.levels.get(soft).or(b.levels.last()) {
                    let tint = if b.id == 0 { 0.0 } else { f32::from(b.glass.tint) / 100.0 };
                    picture(ui, area, radius, tex, 1.0);
                    painter.rect_filled(area, radius, b.bg.gamma_multiply(tint));
                }
            }
            let tile = if p.base.a() == 255 { theme::tile_fill(p) } else { p.floor_tile(&[Color32::WHITE, Color32::BLACK]) };
            painter.rect_filled(area, radius, tile);
            let gloss = theme::pane().gloss;
            if gloss > 0 {
                bevel([Color32::WHITE.gamma_multiply(f32::from(gloss) / 100.0 * if p.light() { 0.7 } else { 0.22 }); 2], [Color32::TRANSPARENT; 2]);
            }
            // (As the player bar's edge is.)
            let (feel, part) = (crate::feel::now(), crate::feel::Part::Bar);
            edge(crate::feel::frame_line(p, &feel, part), 1.0);
            let shown = crate::feel::Feel { radius: radius.round() as u8, ..feel };
            crate::feel::outline(painter, area, p, &shown, part, lit);
        }
        Surface::ArtBlur if feed.soft.is_some() => {
            let k = art_solid(d.opacity);
            // (Two layers, each as solid as makes both together what was picked.)
            let under = k * (1.0 - VEIL) / (1.0 - k * VEIL).max(1e-3);
            if let Some(tex) = &feed.soft {
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                egui::Image::from_texture(tex).uv(whole).corner_radius(radius).tint(Color32::WHITE.gamma_multiply(under)).paint_at(ui, area);
            }
            let bg = look::solid(p.bg);
            painter.add(graded(area, radius, px, |y| bg.gamma_multiply(k * egui::lerp(VEIL..=0.30, y * y))));
            // (The accent, most of it light: pure, it would quarrel with the cover's colors.)
            edge(p.accent.lerp_to_gamma(Color32::WHITE, 0.65).gamma_multiply(0.36 + 0.14 * lit), px.max(1.0));
            bevel([Color32::WHITE.gamma_multiply(if p.light() { 0.6 } else { 0.22 }); 2], [Color32::TRANSPARENT; 2]);
        }
        Surface::FrostedGlass | Surface::ArtBlur => {
            painter.add(graded(area, radius, px, |y| glass(p, d.opacity, y)));
            crate::surface::paint_grain(ui, area.shrink(radius * 0.3), theme::pane().gloss.max(16));
            // Its edge: a dark hairline that lifts it off what is behind, and inside that the
            // light it catches, from the upper left, some of it coming out at the lower right.
            edge(Color32::BLACK.gamma_multiply(if p.light() { 0.14 } else { 0.30 }), px.max(1.0));
            let rim = if p.light() { [0.95, 0.80, 0.40, 0.60] } else { [0.46, 0.30, 0.10, 0.18] };
            let [a, b, c, d] = rim.map(|a| Color32::WHITE.gamma_multiply(a));
            bevel([a, b], [c, d]);
        }
        Surface::Transparent => {}
        Surface::Wireframe => {
            painter.rect_filled(area, radius, wire(p));
            let [ink, under] = look::afloat(p);
            bevel([under.gamma_multiply(0.30); 2], [under.gamma_multiply(0.30); 2]);
            let line = ink.lerp_to_gamma(p.accent, 0.45 + 0.35 * beat);
            edge(line.gamma_multiply(0.92), px.max(1.0));
        }
    }
}

/// Something pressed on it.
enum Did {
    Prev,
    Toggle,
    Next,
    Like,
}

fn carry_out(player: &PlayerHandle, did: Did) {
    crate::companion_audio::here(|| match did {
        Did::Prev => player.prev(),
        Did::Toggle => player.toggle(),
        Did::Next => player.next(),
        Did::Like => ask(Ask::Like),
    });
}

/// How long the volume is said for once it was turned, in seconds.
const TOLD: f64 = 1.2;

impl Face {
    pub fn draw(&mut self, ui: &mut Ui, kept: &Kept, feed: &Feed, music: &mut Music, seen: Seen) -> Done {
        // (The window is larger than it, for its shadow.)
        let area = ui.max_rect().shrink(look::ROOM);
        let there = drawable(area);
        let ground = ui.interact(if there { area } else { Rect::ZERO }, ui.scope_id().with("overlay-ground"), Sense::click_and_drag());
        if !there {
            // (As wide as it was: it is not to be made another size for this.)
            let wide = self.wide.filter(|w| w.0 == kept.dress.layout).map(|w| w.1);
            return Done { ground, moving: Moving::default(), playing: false, wide };
        }
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let p = theme::pal();
        let layout = kept.dress.layout;
        let song = Song::now(feed);
        let kind = if layout.sounds() { BarVizKind::saved(kept.viz).beside(feed.viz_style) } else { BarVizKind::Off };
        let sounding = music.hear(ui, feed, kind != BarVizKind::Off && song.track.is_some(), song.playing);
        let beat = if theme::still() { 0.0 } else { music.beat };
        let uri = song.track.as_ref().map(|t| t.uri.as_str()).unwrap_or_default();
        if self.of != uri || (seen.over && !self.was_over) {
            self.of = uri.to_owned();
            self.since = now;
        }
        self.was_over = seen.over;
        self.turn_volume(ui, feed, seen.over, now);
        let ease = |id: &str, on: bool, secs: f32| ctx.animate_bool_with_time(egui::Id::NULL.with(id), on, theme::secs(secs));
        let near = ease("overlay-near", seen.over, REVEAL);
        let hot = ease("overlay-hot", seen.over || !kept.hides(), REVEAL);
        let lit = ease("overlay-lit", song.playing || crate::hue::party() || crate::hue::wanted(), 0.25);
        paint_surface(ui, area, kept, &p, feed, lit, beat);
        let all = grounds(kept.dress.surface, &p, kept.dress.opacity, feed.soft.is_some());
        let ink = look::inks(&p, &all, matches!(kept.dress.surface, Surface::Transparent | Surface::Wireframe));
        let t = (now - self.since) as f32;
        // (The words' places are what the visualizer under them goes by: one frame behind,
        // as nobody sees, so that it is drawn before them.)
        let was = ctx.data(|d| d.get_temp::<Vec<Over>>(egui::Id::NULL.with("overlay-words"))).unwrap_or_default();
        if layout == Layout::CompactStrip {
            let k = kept.dress.size.times();
            // (Its floor is the line of how far the song is: it stands on that, clear of the
            // buttons.)
            let to = strip_end(area.width() / k, hot);
            let strip = Rect::from_min_max(area.min + vec2(70.0, 33.0) * k, area.min + vec2(to, 53.5) * k);
            music.paint(ui, strip, kind, &all, &ink, &was, feed);
        }
        let pen = Pen::new(ui, area, p, ink, kept.dress.size.times());
        let mut on = On { face: self, music, pen: &pen, kept, feed, song: &song, area, hot, near, t, now, beat, kind, passing: false, words: false, wide: None, did: None };
        match layout {
            Layout::PureText => on.gaming_hud(),
            Layout::MicroPill => on.tiny_pill(),
            Layout::CompactStrip => on.compact_strip(),
            Layout::AlbumCard => on.floating_art(),
            Layout::LyricsBar => on.lyrics_ticker(),
        }
        let (passing, words, wide, did) = (on.passing, on.words, on.wide, on.did.take());
        pen.done();
        self.wide = wide.map(|w| (layout, w));
        if seen.lent {
            // (Alt is held: it can be seen to be there to be used.)
            let r = round(layout, pen.k, area.height());
            ui.painter().rect_stroke(area, r, Stroke::new(2.0, p.accent), StrokeKind::Inside);
        }
        ctx.data_mut(|d| d.insert_temp(egui::Id::NULL.with("overlay-words"), pen.words.take()));
        if let (Some(did), Some(player)) = (did, &feed.player) {
            carry_out(player, did);
        }
        let easing = [hot, near, lit].iter().any(|k| *k > 0.0 && *k < 1.0);
        let fresh = self.line.is_some_and(|(_, at)| ((now - at) as f32) < theme::secs(LINE_IN));
        let moving = Moving { viz: sounding && kind != BarVizKind::Off, touch: easing || passing || fresh || self.seeking.is_some(), words: words && song.playing };
        Done { ground, moving, playing: song.playing, wide }
    }

    /// The wheel over it is the volume.
    pub fn turn_volume(&mut self, ui: &Ui, feed: &Feed, over: bool, now: f64) {
        let wheel = if over { ui.input(crate::views::notches) } else { 0.0 };
        let Some(player) = feed.player.as_ref().filter(|_| wheel != 0.0) else { return };
        player.set_volume((player.volume() + wheel * 0.05).clamp(0.0, 1.0));
        // (The main window shows and keeps it, as from a shortcut.)
        crate::player::VOLUME_NUDGED.store(true, std::sync::atomic::Ordering::Relaxed);
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        self.told = Some(now);
    }
}

/// How long a line of the words takes to come in.
const LINE_IN: f32 = 0.22;

/// One frame of a layout.
struct On<'a> {
    face: &'a mut Face,
    music: &'a mut Music,
    pen: &'a Pen<'a>,
    kept: &'a Kept,
    feed: &'a Feed,
    song: &'a Song,
    area: Rect,
    /// How far its buttons are out, and how far the pointer is on it, 0 to 1.
    hot: f32,
    near: f32,
    t: f32,
    now: f64,
    beat: f32,
    kind: BarVizKind,
    passing: bool,
    words: bool,
    /// How wide what is on it is, at Medium, where the window goes by that.
    wide: Option<f32>,
    did: Option<Did>,
}

/// Where the words of Compact Strip end, `wide` as it is and its buttons `hot` of the way out.
fn strip_end(wide: f32, hot: f32) -> f32 {
    wide - 16.0 - 100.0 * hot
}

impl On<'_> {
    /// `x` and `y` in Medium's points from the top left.
    fn at(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        let k = self.pen.k;
        Rect::from_min_max(self.area.min + vec2(x0, y0) * k, self.area.min + vec2(x1, y1) * k)
    }

    /// Its size in Medium's points.
    fn full(&self) -> egui::Vec2 {
        self.area.size() / self.pen.k
    }

    fn name(&self) -> String {
        self.song.track.as_ref().map_or("Nothing playing".to_owned(), |t| crate::versions::without_upload_noise(&t.name))
    }

    /// The artist, or the volume just after it was turned.
    fn second(&self) -> String {
        let turned = self.face.told.is_some_and(|at| self.now - at < TOLD);
        match &self.feed.player {
            Some(player) if turned => format!("Volume {}%", (player.volume() * 100.0).round()),
            _ => self.song.track.as_ref().map(|t| t.artists.clone()).unwrap_or_default(),
        }
    }

    fn title(&mut self, rect: Rect, size: f32, fade: f32) {
        self.passing |= self.pen.title(rect, &self.name(), self.pen.bold(size), self.t, fade);
    }

    fn artist(&self, rect: Rect, size: f32, fade: f32) {
        self.pen.line(rect, &self.second(), self.pen.font(size), self.pen.ink.quiet, Align2::LEFT_CENTER, fade);
    }

    /// How wide `text` is at Medium.
    fn wide(&self, text: &str, font: FontId) -> f32 {
        self.pen.laid(text, font, f32::INFINITY, 1).size().x / self.pen.k
    }

    fn cover(&self, rect: Rect, radius: f32) {
        let t = self.song.track.as_ref();
        let sharp = self.feed.art.as_ref().map(|a| a.1.as_str());
        let art = sharp.or(t.and_then(|t| t.art_big.as_deref())).or(t.and_then(|t| t.art.as_deref()));
        if self.pen.bare() {
            self.pen.lifted(rect, radius, 1.0);
        }
        cover(self.pen.ui, rect, art, radius, t.map_or("", |t| t.album.as_str()), crate::Kind::Album);
    }

    /// A small cover, round as the corners are now.
    fn small_cover(&self, rect: Rect, radius: f32) {
        self.cover(rect, crate::feel::rounded(radius * self.pen.k, rect.height()));
        self.pen.part(rect, 1.0);
    }

    /// The heart about `x`, `y`, never on the cover: there with the pointer on the overlay.
    fn like(&mut self, x: f32, y: f32, size: f32) {
        if self.song.track.is_some() && self.pen.heart(self.area.min + vec2(x, y) * self.pen.k, size, self.feed.liked, self.near) {
            self.did = Some(Did::Like);
        }
    }

    /// How far the song is and how long it is, at the right of `rect`.
    fn time(&self, rect: Rect, fade: f32) {
        if self.song.track.is_some() {
            let time = format!("{} / {}", crate::views::time(self.song.pos), crate::views::time(self.song.length));
            self.pen.line(rect, &time, self.pen.font(12.0), self.pen.ink.quiet, Align2::RIGHT_CENTER, fade);
        }
    }

    /// Previous, play and next about `middle` (Medium's points from the top left), `each`
    /// between them. Play is the one that counts: larger, in a round of the accent `play`
    /// across.
    fn transport(&mut self, middle: egui::Pos2, each: f32, size: f32, play: f32) {
        if self.hot <= 0.01 {
            return;
        }
        let (pen, k, hot) = (self.pen, self.pen.k, self.hot);
        let middle = self.area.min + middle.to_vec2() * k;
        let cell = |i: f32| Rect::from_center_size(middle + vec2(i * each * k, 0.0), egui::Vec2::splat(each.min(30.0) * k));
        pen.part(Rect::from_center_size(middle, vec2(2.0 * each + 2.0 * size, 2.0 * size) * k), hot);
        if pen.skip(cell(-1.0), Sign::Prev, size, hot) {
            self.did = Some(Did::Prev);
        }
        if pen.skip(cell(1.0), Sign::Next, size, hot) {
            self.did = Some(Did::Next);
        }
        let (playing, round) = (self.song.playing, Rect::from_center_size(middle, egui::Vec2::splat(play * k)));
        let (lit, hit) = pen.press(round, "play", if playing { "Pause" } else { "Play" }, hot);
        if hit {
            self.did = Some(Did::Toggle);
        }
        let fill = if self.song.track.is_some() { pen.ink.mark } else { pen.ink.quiet };
        let ink = pen.p.on(fill);
        if pen.bare() {
            pen.lifted(round, round.height() / 2.0, hot);
        }
        pen.ui.painter().circle_filled(middle, round.height() / 2.0, fill.lerp_to_gamma(pen.ink.text, 0.22 * lit).gamma_multiply(hot));
        if self.song.loading {
            crate::spinner::Spinner::new().color(ink.gamma_multiply(hot)).paint_at(pen.ui, Rect::from_center_size(middle, egui::Vec2::splat(play * 0.62 * k)));
        } else {
            pen.ui.painter().extend(sign(if playing { Sign::Pause } else { Sign::Play }, middle, play * 0.19 * k, ink.gamma_multiply(hot)));
        }
    }

    /// The line of how far the song is along the middle of `rect`, which can be taken hold of
    /// with the pointer on it.
    fn seek(&mut self, rect: Rect) {
        let pen = self.pen;
        if self.song.track.is_none() {
            return;
        }
        let line = Rect::from_center_size(rect.center(), vec2(rect.width(), 2.0 * pen.k));
        let Some(player) = self.feed.player.as_ref().filter(|_| self.near > 0.5 && self.song.length > 0) else {
            return pen.hairline(line, self.song.done(), self.beat, 0.0);
        };
        let resp = pen.ui.interact(rect, pen.ui.scope_id().with("seek"), Sense::click_and_drag());
        let held = pen.ui.ctx().animate_bool_with_time(resp.id.with("near"), resp.hovered() || resp.dragged(), theme::secs(0.12));
        if let Some(at) = resp.interact_pointer_pos() {
            // (In the song the drag began on: see `seek_in`.)
            let load = self.face.seeking.map_or_else(|| player.load_number(), |s| s.1);
            self.face.seeking = Some((((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0), load));
        }
        pen.hairline(line, self.face.seeking.map_or(self.song.done(), |s| s.0), self.beat, held);
        if (resp.drag_stopped() || resp.clicked())
            && let Some((to, load)) = self.face.seeking.take()
        {
            player.seek_in(load, (to * self.song.length as f32) as u32);
        }
    }

    /// The line being sung in `rect`, its words lit as they are sung where that is known, and
    /// one too long passing by as it is sung. The line's place, if there was one.
    fn lyric(&mut self, rect: Rect, most: f32, least: f32, align: Align2, lit: bool, seen: f32) -> Option<usize> {
        let pos = self.song.sung?;
        let lines = &self.feed.lines;
        let i = line_at(lines, pos)?;
        let (start, words) = (lines[i].0.unwrap_or(0), lines[i].1.as_str());
        let words = if words.trim().is_empty() { "\u{266a}" } else { words };
        if self.face.line.is_none_or(|(was, _)| was != i) {
            self.face.line = Some((i, self.now));
        }
        let come = self.face.line.map_or(1.0, |(_, at)| (self.now - at) as f32 / theme::secs(LINE_IN).max(1e-3)).min(1.0);
        let fade = (0.25 + 0.75 * come) * seen;
        let pen = self.pen;
        // As large as fits, down to `least`; past that it passes.
        let wide = pen.laid(words, pen.bold(most), f32::INFINITY, 1).size().x;
        let size = if wide > rect.width() { (most * rect.width() / wide).max(least) } else { most };
        let whole = pen.laid(words, pen.bold(size), f32::INFINITY, 1);
        let next = lines[i + 1..].iter().find_map(|l| l.0);
        let spare = whole.size().x - rect.width();
        if spare > 1.0 {
            let long = next.map_or(4000, |n| n.saturating_sub(start)).max(1) as f32;
            let gone = ((pos.saturating_sub(start)) as f32 / long / 0.85 - 0.12).clamp(0.0, 1.0);
            let off = if theme::still() { 0.0 } else { spare * gone };
            self.words |= !theme::still() && gone > 0.0 && gone < 1.0;
            pen.passes(rect, &whole, off, if lit { pen.ink.text } else { pen.ink.quiet }, fade);
            return Some(i);
        }
        let sung = (self.feed.by_word && lit).then(|| crate::lyrics::sung(words, start, next, pos, &self.feed.heard)).flatten();
        let mut at = align.align_size_within_rect(whole.size(), rect).min;
        let Some(sung) = sung else {
            pen.put(pen.ui.painter(), at, &whole, if lit { pen.ink.text } else { pen.ink.quiet }, fade);
            return Some(i);
        };
        self.words = true;
        let space = pen.laid(" ", pen.bold(size), f32::INFINITY, 1).size().x;
        for (n, word) in words.split_whitespace().enumerate() {
            let one = pen.laid(word, pen.bold(size), f32::INFINITY, 1);
            pen.put(pen.ui.painter(), at, &one, if n < sung { pen.ink.accent } else { pen.ink.text }, fade);
            at.x += one.size().x + space;
        }
        Some(i)
    }

    /// Bars that go with the music, as many as `rect` has room for, the feet of all on one line
    /// about its middle.
    fn waveform(&self, rect: Rect, fade: f32) {
        if self.kind == BarVizKind::Off || fade <= 0.0 {
            return;
        }
        let pen = self.pen;
        let bars = &self.music.bars;
        pen.part(rect, fade);
        // (Whole pixels across, or no two bars would be as wide as each other.)
        let px = pen.ui.pixels_per_point();
        let whole = |v: f32| (v * px).round().max(1.0) / px;
        let (step, wide) = (whole(4.0 * pen.k), whole(2.0 * pen.k));
        let n = ((rect.width() / step) as usize).clamp(1, 32);
        let from = pen.on_pixel(pos2(rect.right() - step * (n as f32 - 1.0) - wide, rect.center().y));
        for i in 0..n {
            // (The middle ones the lowest sounds, which move the most; and none as high as the
            // one beside it, or they would be a tally.)
            let out = (2 * i).abs_diff(n - 1);
            let own = [0.55, 0.85, 0.62, 1.0, 0.70][i % 5] * (1.0 - 0.35 * out as f32 / n as f32);
            let v = bars.get(2 + 2 * out..5 + 2 * out).map_or(0.0, |b| b.iter().sum::<f32>() / 3.0).clamp(0.0, 1.0);
            let high = 2.0 * whole((wide + (rect.height() - wide) * own * v.powf(0.55)) / 2.0);
            let bar = Rect::from_min_size(pos2(from.x + step * i as f32, from.y - high / 2.0), vec2(wide, high));
            if pen.bare() {
                pen.ui.painter().rect_filled(bar.expand(px.recip()), wide / 2.0 + px.recip(), pen.ink.under.gamma_multiply(0.45 * fade));
            }
            pen.ui.painter().rect_filled(bar, wide / 2.0, pen.ink.mark.gamma_multiply(fade));
        }
    }

    /// The cover, the title and the artist, how far it is in figures, and under all of it as a
    /// line. With the pointer on it the buttons are in the figures' place. As wide as its
    /// words, and no other width with the pointer on it.
    fn gaming_hud(&mut self) {
        const BUTTONS: f32 = 98.0;
        let (full, lyric, from) = (self.full(), self.kept.lyric, 57.0);
        let artists = self.song.track.as_ref().map(|t| t.artists.clone()).unwrap_or_default();
        let (name, second) = (self.wide(&self.name(), self.pen.bold(14.0)), self.wide(&artists, self.pen.font(12.0)) + 24.0);
        self.wide = Layout::PureText.snug().map(|[least, most]| (from + name.max(second).max(if lyric { 180.0 } else { 0.0 }) + 1.0 + BUTTONS + 14.0).ceil().clamp(least, most));
        self.small_cover(self.at(10.0, 8.0, 48.0, 46.0), 7.0);
        let to = full.x - 14.0 - BUTTONS;
        self.title(self.at(from, 8.0, to, 27.0), 14.0, 1.0);
        let line = self.at(from, 27.0, to - 22.0, 44.0);
        if !(lyric && self.lyric(line, 12.0, 11.0, Align2::LEFT_CENTER, false, 1.0).is_some()) {
            self.artist(line, 12.0, 1.0);
        }
        self.like(to - 8.0, 36.5, 14.0);
        self.time(self.at(to + 10.0, 18.0, full.x - 14.0, 36.0), 1.0 - self.hot);
        self.transport(pos2(full.x - 52.0, 27.0), 32.0, 5.6, 28.0);
        self.seek(self.at(10.0, 48.0, full.x - 10.0, 58.0));
    }

    /// A round cover, the title, and bars that go with the music, or how far it is with none.
    /// With the pointer on it the buttons are in their place. As wide as its title.
    fn tiny_pill(&mut self) {
        const BUTTONS: f32 = 112.0;
        let (full, from) = (self.full(), 43.0);
        self.wide = Layout::MicroPill.snug().map(|[least, most]| (from + self.wide(&self.name(), self.pen.bold(13.5)) + 1.0 + BUTTONS + 6.0).ceil().clamp(least, most));
        self.small_cover(self.at(6.0, 6.0, 34.0, 34.0), 14.0);
        let to = full.x - 6.0 - BUTTONS;
        self.title(self.at(from, 9.0, to, 31.0), 13.5, 1.0);
        let place = self.at(to + 14.0, 11.0, full.x - 16.0, 29.0);
        if self.kind == BarVizKind::Off {
            self.time(place, 1.0 - self.hot);
        } else {
            self.waveform(place, 1.0 - self.hot);
        }
        self.transport(pos2(full.x - 73.0, 20.0), 28.0, 5.2, 26.0);
        self.like(full.x - 19.0, 20.0, 13.0);
    }

    fn compact_strip(&mut self) {
        let full = self.full();
        self.small_cover(self.at(10.0, 10.0, 58.0, 58.0), 8.0);
        let (from, to) = (70.0, strip_end(full.x, self.hot));
        self.title(self.at(from, 9.0, to, 28.0), 14.5, 1.0);
        self.artist(self.at(from, 28.0, to - 22.0, 44.0), 12.0, 1.0);
        self.like(to - 10.0, 37.0, 14.0);
        self.transport(pos2(full.x - 57.0, 34.0), 37.0, 6.2, 36.0);
        self.seek(self.at(from, 49.0, to, 61.0));
    }

    /// The cover and all else on it: the title and the artist on its foot, which goes softly
    /// dark, and with the pointer on it the buttons over them, that dark reaching up to them.
    fn floating_art(&mut self) {
        let (k, full, px) = (self.pen.k, self.full(), 1.0 / self.pen.ui.pixels_per_point());
        // (Up to its edge, so there is one frame round it and not two; but on glass there is
        // glass to be seen.)
        let margin = if self.kept.dress.surface == Surface::FrostedGlass { 6.0 * k } else { px.max(1.0) };
        let art = self.area.shrink(margin);
        if !drawable(art) {
            return;
        }
        let radius = (crate::feel::rounded(Layout::AlbumCard.radius() * k, self.area.height()) - margin * 0.8).max(0.0);
        self.cover(art, radius);
        let (pen, hot) = (self.pen, self.hot);
        let shade = look::afloat(&pen.p)[1];
        let ease = |v: f32| { let v = v.clamp(0.0, 1.0); v * v * (3.0 - 2.0 * v) };
        pen.ui.painter().add(graded(art, radius, px, |y| {
            let rest = 0.78 * ease((y - 0.34) / 0.66);
            shade.gamma_multiply(rest + hot * (rest.max(0.70 * ease((y - 0.28) / 0.30)) - rest))
        }));
        let grounds = [Color32::WHITE, Color32::BLACK].map(|c| theme::over(shade.gamma_multiply(0.42), c));
        let ink = look::inks(&pen.p, &grounds, true);
        let over = Pen::new(pen.ui, art, pen.p, ink, k);
        let mut on = On { face: &mut *self.face, music: &mut *self.music, pen: &over, kept: self.kept, feed: self.feed, song: self.song, area: self.area, hot, near: self.near, t: self.t, now: self.now, beat: self.beat, kind: self.kind, passing: false, words: false, wide: None, did: None };
        let (from, to) = (18.0, full.x - 18.0);
        // With motion reduced a longer title doesn't pass by, and has two lines.
        let tall = theme::still() && on.wide(&on.name(), over.bold(15.0)) > to - from;
        if tall {
            over.lines(on.at(from, full.y - 84.0, to, full.y - 45.0), &on.name(), over.bold(15.0), over.ink.text, Align2::LEFT_BOTTOM, 1.0, 2);
        } else {
            on.title(on.at(from, full.y - 64.0, to, full.y - 45.0), 15.0, 1.0);
        }
        on.artist(on.at(from, full.y - 45.0, to - 32.0, full.y - 29.0), 12.5, 1.0);
        on.waveform(on.at(to - 21.0, full.y - 44.0, to + 1.0, full.y - 30.0), 1.0 - on.near);
        on.like(to - 8.0, full.y - 37.0, 15.0);
        on.seek(on.at(from, full.y - 26.0, to, full.y - 14.0));
        on.transport(pos2(full.x / 2.0, full.y - if tall { 110.0 } else { 94.0 }), 48.0, 7.6, 40.0);
        let (passing, did) = (on.passing, on.did.take());
        over.done();
        pen.words.borrow_mut().extend(over.words.take());
        self.passing |= passing;
        self.did = did;
    }

    /// The line being sung, the next one under it, and under those the song and how far it is.
    /// With the pointer on it the buttons are between these two, and nothing else moves.
    fn lyrics_ticker(&mut self) {
        let full = self.full();
        let (from, to, y) = (20.0, full.x - 20.0, 68.0);
        let (hero, under) = (self.at(from, 8.0, to, 35.0), self.at(from, 35.0, to, 53.0));
        let now = self.lyric(hero, 18.0, 15.0, Align2::CENTER_CENTER, true, 1.0);
        let next = now.and_then(|i| self.feed.lines[i + 1..].iter().find(|l| !l.1.trim().is_empty())).map(|l| l.1.clone());
        let (name, second) = (self.name(), self.second());
        let pen = self.pen;
        let turned = self.face.told.is_some_and(|at| self.now - at < TOLD);
        if now.is_none() {
            // No words, or none yet: the song itself in their place.
            pen.line(hero, &name, pen.bold(17.0), pen.ink.text, Align2::CENTER_CENTER, 1.0);
        } else {
            pen.line(self.at(from, y - 9.0, full.x / 2.0 - 60.0, y + 9.0), &name, pen.font(12.0), pen.ink.quiet, Align2::LEFT_CENTER, 1.0);
        }
        let below = next.filter(|_| !turned).unwrap_or(second);
        pen.line(under, &below, pen.font(13.0), pen.ink.quiet, Align2::CENTER_CENTER, 1.0);
        self.transport(pos2(full.x / 2.0, y), 36.0, 5.6, 27.0);
        self.like(full.x / 2.0 + 68.0, y, 14.0);
        self.time(self.at(full.x / 2.0 + 80.0, y - 9.0, to, y + 9.0), 1.0);
        self.seek(self.at(from, 82.0, to, 94.0));
    }
}
