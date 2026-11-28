//! The big visualiser's scenes, after the presets of the Orca panel for noobify:
//! Stage, a club's wall of light, and Aurora, soft layers of light with sparks thrown
//! up by the kicks. (Classic, the plain bars, is drawn in `views`.)
//!
//! Each scene mirrors the spectrum, bass in the middle and treble out to both sides,
//! and takes its colours from the visualiser's moods (`views::spectrum_color`).

use crate::theme::VizInk;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

/// The scenes in the order they are offered; their numbers are `Config::viz_style`.
/// (1 and 5 were Halo and Bars, since retired: a choice of either now reads as Stage.)
pub const STAGE: u8 = 0;
pub const AURORA: u8 = 2;
/// The look drawn in `views` rather than here, and no visualiser at all.
pub const CLASSIC: u8 = 3;
pub const OFF: u8 = 4;
/// The look a new profile has, and the one "Start from: Default" goes back to.
pub const DEFAULT: u8 = AURORA;

/// Every look with its name, in the order they are offered and stepped through.
/// (Numbered by when they arrived, so a saved choice keeps meaning the same look.)
pub const LOOKS: [(u8, &str); 4] = [(STAGE, "Stage"), (AURORA, "Aurora"), (CLASSIC, "Classic"), (OFF, "Off")];

/// A saved look as it is drawn now: a retired one reads as the first.
pub fn known(style: u8) -> u8 {
    LOOKS[place(style)].0
}

/// Where `style` stands in `LOOKS`; an unknown one counts as the first.
pub fn place(style: u8) -> usize {
    LOOKS.iter().position(|l| l.0 == style).unwrap_or(0)
}

/// How many bands a scene draws on each side: wide enough to read as a shape, few
/// enough that each one is a mark of its own.
const BANDS: usize = 32;

/// What a scene remembers from one frame to the next.
#[derive(Default, Clone)]
pub struct Scene {
    /// The beat, eased so the light swells and settles rather than flickering.
    beat: f32,
    /// Each band followed slowly: the song's shape rather than the moment's.
    slowly: Vec<f32>,
    /// Whether the beat is still up from the last kick.
    kicked: bool,
    /// The aurora's sparks.
    sparks: Vec<Spark>,
    /// The time of the last frame drawn (seconds).
    drawn: f64,
    /// For placing the sparks: a little noise of its own.
    seed: u64,
}

#[derive(Clone)]
struct Spark {
    x: f32,
    y: f32,
    rise: f32,
    drift: f32,
    at: f64,
}

/// The colours of a scene: `paint` the mood's colour at some strength, `hot` the same
/// colour run halfway to the highlight (white on a dark ground), for the brightest
/// parts; each as solid as `viz` draws that strength on its ground. `edge`, when the
/// colour needs one to stand off its ground (see `VizInk::edge`).
struct Ink<'a> {
    color: Color32,
    viz: &'a VizInk,
    edge: Option<Color32>,
}

impl Ink<'_> {
    fn paint(&self, a: f32) -> Color32 {
        self.color.gamma_multiply(self.viz.alpha(a))
    }
    fn hot(&self, a: f32) -> Color32 {
        self.viz.toward_glint(self.color, 0.55).gamma_multiply(self.viz.alpha(a))
    }
}

/// Part way from `a` to `b`, transparency and all.
fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

/// `values` shared out into `count` bands, each the loudest of what it covers.
fn bands(values: &[f32], count: usize) -> Vec<f32> {
    if values.is_empty() {
        return vec![0.0; count];
    }
    (0..count)
        .map(|i| {
            let from = i * values.len() / count;
            let to = ((i + 1) * values.len() / count).max(from + 1).min(values.len());
            values[from..to].iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

/// A smooth line through `points`: each corner becomes a curve through the midpoints
/// on either side of it.
fn smooth(points: &[Pos2]) -> Vec<Pos2> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let mid = |a: Pos2, b: Pos2| pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let curve = |from: Pos2, via: Pos2, to: Pos2, out: &mut Vec<Pos2>| {
        for s in 0..6 {
            let t = s as f32 / 6.0;
            let u = 1.0 - t;
            out.push(pos2(u * u * from.x + 2.0 * u * t * via.x + t * t * to.x, u * u * from.y + 2.0 * u * t * via.y + t * t * to.y));
        }
    };
    let mut out = Vec::with_capacity(n * 6 + 2);
    out.push(points[0]);
    for c in 1..n - 1 {
        let from = if c == 1 { points[0] } else { mid(points[c - 1], points[c]) };
        curve(from, points[c], mid(points[c], points[c + 1]), &mut out);
    }
    out.push(points[n - 1]);
    out
}

/// A rectangle filled with one colour at the top and another at the bottom.
fn quad(mesh: &mut Mesh, r: Rect, top: Color32, bottom: Color32) {
    let i = mesh.vertices.len() as u32;
    for (at, color) in [(r.left_bottom(), bottom), (r.right_bottom(), bottom), (r.right_top(), top), (r.left_top(), top)] {
        mesh.colored_vertex(at, color);
    }
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

/// A line with a soft glow around it: wide faint strokes under the line itself.
fn glowing(painter: &Painter, line: Vec<Pos2>, width: f32, color: Color32, glow: Color32, spread: f32) {
    for (w, a) in [(width + spread * 2.0, 0.12), (width + spread, 0.22)] {
        painter.add(Shape::line(line.clone(), Stroke::new(w, glow.gamma_multiply(a))));
    }
    painter.add(Shape::line(line, Stroke::new(width, color)));
}

impl Scene {
    /// Draws scene `which` in `area`. `bars` and `peaks` run from bass to treble, each
    /// between 0 and 1; `beat` is the kick, from 1 as it lands down to 0. `color` is
    /// already as `viz` draws it.
    pub fn draw(&mut self, ui: &Ui, area: Rect, which: u8, bars: &[f32], peaks: &[f32], beat: f32, color: impl Fn(f32) -> Color32, viz: &VizInk) {
        let now = ui.input(|i| i.time);
        // The easing was worked out at 60 frames a second: `per` is how many of those
        // this frame stands for.
        let per = (((now - self.drawn) * 60.0) as f32).clamp(1.0, 4.0);
        self.drawn = now;
        let eased = |share: f32| 1.0 - (1.0 - share).powf(per);
        self.beat += (beat - self.beat) * eased(0.35);
        // The top fifth of the bands is nearly always silent; drawn mirrored it would
        // leave both edges flat, so the scenes stop short of it.
        let most = (bars.len() * 4 / 5).max(1).min(bars.len());
        let fine = bands(&bars[..most], BANDS);
        let caps = bands(&peaks[..most.min(peaks.len())], BANDS);
        self.slowly.resize(BANDS, 0.0);
        for (slow, now) in self.slowly.iter_mut().zip(&fine) {
            *slow += (now - *slow) * eased(0.06);
        }
        if beat > 0.6 && !self.kicked {
            self.kicked = true;
            if which == AURORA {
                self.throw_sparks(now);
            }
        } else if beat < 0.35 {
            self.kicked = false;
        }
        let color = color(0.0);
        let ink = Ink { color, viz, edge: viz.edge(color) };
        // Nothing is drawn outside the strip.
        let painter = ui.painter_at(area);
        match which {
            STAGE => self.stage(&painter, area, &fine, &caps, &ink),
            _ => self.aurora(&painter, area, &fine, &ink, now),
        }
    }

    /// Whether anything is still moving once the music has stopped.
    pub fn settling(&self) -> bool {
        self.beat > 0.004 || !self.sparks.is_empty() || self.slowly.iter().any(|s| *s > 0.004)
    }

    /// A wall of light, in rows like a club's LED screen, standing on a floor that
    /// shines back a little of it; the wall flares on each kick.
    fn stage(&self, painter: &Painter, area: Rect, fine: &[f32], caps: &[f32], ink: &Ink) {
        let all = BANDS * 2;
        let gap = 2.0;
        let width = (area.width() - gap * (all - 1) as f32) / all as f32;
        let floor = (area.top() + area.height() * 0.88).round();
        let wall = area.height() * 0.84;
        let band = |n: usize| if n < BANDS { BANDS - 1 - n } else { n - BANDS };
        let bright = 0.72 + 0.28 * self.beat;
        // Up the wall the light runs from the mood's colour into white-hot.
        let shade = |up: f32| {
            let up = up.clamp(0.0, 1.0);
            let base = if up < 0.45 { ink.paint(0.3 + 0.45 * up / 0.45) } else { lerp(ink.paint(0.75), ink.hot(0.95), (up - 0.45) / 0.55) };
            // A kick lights the wall from the floor up (on a light ground, darkens it).
            lerp(base, ink.viz.glint().gamma_multiply(base.a() as f32 / 255.0), 0.22 * self.beat * (1.0 - up)).gamma_multiply(bright)
        };
        const ROW: f32 = 7.0;
        const LINE: f32 = 2.0;
        // Every column's cells stand on the same rows, so each row's two shades (its
        // top and its foot) are worked out once, not once a column.
        let rows = (wall / ROW).ceil() as usize + 1;
        let feet: Vec<Color32> = (0..rows).map(|k| shade(k as f32 * ROW / wall)).collect();
        let tops: Vec<Color32> = (0..rows).map(|k| shade((k as f32 * ROW + ROW - LINE) / wall)).collect();
        // (Columns the strip shows none of, where it is cut short, are left out.)
        let seen = painter.clip_rect();
        let (hot, shine) = (ink.hot(0.95), ink.paint(0.3));
        let mut mesh = Mesh::default();
        for n in 0..all {
            let x = area.left() + n as f32 * (width + gap);
            if x > seen.right() || x + width < seen.left() {
                continue;
            }
            let lit = (fine[band(n)] * wall).max(2.0);
            // Cells of light, a dark line between each row.
            let mut y = floor;
            let mut k = 0;
            while y > floor - lit {
                let full = y - ROW + LINE;
                let top = full.max(floor - lit);
                let foot = feet.get(k).copied().unwrap_or_else(|| shade((floor - y) / wall));
                let head = if top == full { tops.get(k).copied() } else { None }.unwrap_or_else(|| shade((floor - top) / wall));
                quad(&mut mesh, Rect::from_min_max(pos2(x, top), pos2(x + width, y)), head, foot);
                y -= ROW;
                k += 1;
            }
            // The peak, held a moment above the light.
            let cap = floor - caps[band(n)] * wall - 4.0;
            quad(&mut mesh, Rect::from_min_size(pos2(x, cap), vec2(width, 2.0)), hot, hot);
            // The floor shines back a little of it.
            let mirror = (fine[band(n)] * (area.bottom() - floor) * 1.6).min(area.bottom() - floor - 1.0).max(0.0);
            quad(&mut mesh, Rect::from_min_size(pos2(x, floor + 1.0), vec2(width, mirror)), shine, Color32::TRANSPARENT);
        }
        painter.add(Shape::mesh(mesh));
        // A colour too close to its ground to read on its own: each column edged.
        if let Some(edge) = ink.edge {
            for n in 0..all {
                let x = area.left() + n as f32 * (width + gap);
                let lit = (fine[band(n)] * wall).max(2.0);
                painter.rect_stroke(Rect::from_min_max(pos2(x, floor - lit), pos2(x + width, floor)), 0.0, Stroke::new(1.0, edge.gamma_multiply(0.8)), StrokeKind::Inside);
            }
        }
    }

    /// Light rising like an aurora: two soft layers, the song's shape behind and the
    /// moment's in front with a glowing edge, never quite still, and sparks thrown up
    /// by the kicks.
    fn aurora(&mut self, painter: &Painter, area: Rect, fine: &[f32], ink: &Ink, now: f64) {
        let across = BANDS * 2;
        let (w, h, bottom) = (area.width(), area.height(), area.bottom());
        let t = now as f32;
        let wave = |values: &[f32], room: f32| -> Vec<Pos2> {
            (0..across)
                .map(|a| {
                    let v = values[if a < BANDS { a } else { across - 1 - a }];
                    // A slow swell runs along it.
                    let v = (v * (1.0 + 0.18 * (t / 0.9 + a as f32 * 0.55).sin()) + 0.025 * (t / 1.4 + a as f32 * 0.9).sin()).max(0.04);
                    pos2(area.left() + a as f32 / (across - 1) as f32 * w, bottom - v * room)
                })
                .collect()
        };
        let layers = [(&self.slowly[..], h * 0.62, 0.14, 0.22), (fine, h * 0.5, 0.24, 0.5)];
        let mut front = Vec::new();
        for (values, room, middle, top) in layers {
            // Up the layer the light runs from faint, through the mood's colour, into a
            // bright crest.
            let shade = |y: f32| {
                let up = ((bottom - y) / room).clamp(0.0, 1.0);
                if up < 0.5 { lerp(ink.paint(0.04), ink.paint(middle), up / 0.5) } else { lerp(ink.paint(middle), ink.hot(top), (up - 0.5) / 0.5) }
            };
            let edge = smooth(&wave(values, room));
            let mut mesh = Mesh::default();
            for (i, top) in edge.iter().enumerate() {
                let middle = pos2(top.x, top.y.max(bottom - room * 0.5));
                for at in [*top, middle, pos2(top.x, bottom)] {
                    mesh.colored_vertex(at, shade(at.y));
                }
                if i > 0 {
                    let n = (i * 3) as u32;
                    for k in 0..2 {
                        mesh.add_triangle(n - 3 + k, n + k, n - 2 + k);
                        mesh.add_triangle(n + k, n + 1 + k, n - 2 + k);
                    }
                }
            }
            painter.add(Shape::mesh(mesh));
            // A colour too close to its ground to read on its own: each layer edged.
            if let Some(line) = ink.edge {
                painter.add(Shape::line(edge.clone(), Stroke::new(1.0, line.gamma_multiply(0.7))));
            }
            front = edge;
        }
        glowing(painter, front, 1.5, ink.hot(0.85), ink.paint(0.9), 3.0 + 6.0 * self.beat);
        // The sparks rise, slow, drift and fade.
        self.sparks.retain(|s| now - s.at < 1.6);
        for s in &self.sparks {
            let life = ((now - s.at) / 1.6) as f32;
            let at = pos2(area.left() + (s.x + s.drift * 0.06 * life) * w, bottom - (s.y + s.rise * life * (2.0 - life)) * h);
            painter.circle_filled(at, 1.6 - life, ink.hot(1.0).gamma_multiply((1.0 - life) * 0.9));
        }
    }

    fn throw_sparks(&mut self, now: f64) {
        let mut next = || {
            // (xorshift: plenty for where a spark lands.)
            self.seed = if self.seed == 0 { (now * 1e6) as u64 | 1 } else { self.seed };
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            (self.seed % 10_000) as f32 / 10_000.0
        };
        for _ in 0..7 {
            let spark = Spark { x: next(), y: 0.05 + next() * 0.2, rise: 0.12 + next() * 0.22, drift: next() - 0.5, at: now };
            self.sparks.push(spark);
        }
    }
}
