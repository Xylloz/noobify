//! The big visualiser's scenes, after the presets of the companion panel for noobify:
//! Stage, a club's wall of light, and Aurora, soft layers of light with sparks thrown
//! up by the kicks; and Classic, the plain bars. (How one gives way to another is `flow`'s.)
//!
//! Stage and Aurora mirror the spectrum, bass in the middle and treble out to both sides,
//! and take their colours from the visualiser's moods (`views::spectrum_color`).

use crate::ear::level;
use crate::flow::Tint;
use eframe::egui::epaint::PathStroke;
use eframe::egui::{Color32, CornerRadius, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// The scenes in the order they are offered; their numbers are `Config::viz_style`.
/// (1 and 5 were Halo and Bars, since retired: a choice of either now reads as Stage.)
pub const STAGE: u8 = 0;
pub const AURORA: u8 = 2;
/// The plain bars, and no visualiser at all.
pub const CLASSIC: u8 = 3;
pub const OFF: u8 = 4;
/// The song as silk on its way to the horizon (see `horizon`), and the sound drawn by
/// itself (see `phase`).
pub const HORIZON: u8 = 6;
pub const PHASE: u8 = 7;
/// The look a new profile has, and the one "Start from: Default" goes back to.
pub const DEFAULT: u8 = AURORA;

/// Every look with its name, in the order they are offered and stepped through (those
/// that are, see `offered`).
/// (Numbered by when they arrived, so a saved choice keeps meaning the same look.)
pub const LOOKS: [(u8, &str); 6] = [(STAGE, "Stage"), (AURORA, "Aurora"), (HORIZON, "Liquid Horizon"), (PHASE, "Harmonic Phase"), (CLASSIC, "Classic"), (OFF, "Off")];

/// The looks that aren't offered to choose from: Harmonic Phase only stands in where the
/// Liquid Horizon can't be drawn. Taken out of this list, it is offered too.
const HELD_BACK: &[u8] = &[PHASE];

/// Whether `look` is one to choose, in the settings and by stepping through them.
pub fn offered(look: u8) -> bool {
    !HELD_BACK.contains(&look)
}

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

/// What is heard this frame. `bars` and `peaks` run from bass to treble, each between 0
/// and 1; `beat` is the kick, from 1 as it lands down to 0.
pub struct Sound<'a> {
    pub bars: &'a [f32],
    pub peaks: &'a [f32],
    pub beat: f32,
    /// Whether it is made up, with no sound behind it (see `ear`).
    pub made_up: bool,
}

/// What the scenes remember from one frame to the next. There is one for every look, so
/// each goes on from where the music is when it comes back into the picture.
#[derive(Default, Clone)]
pub struct Scene {
    /// The beat, eased so the light swells and settles rather than flickering.
    beat: f32,
    /// This frame's bars and their peaks, for Classic, and shared out into bands.
    bars: Vec<f32>,
    peaks: Vec<f32>,
    fine: Vec<f32>,
    caps: Vec<f32>,
    /// Each band followed slowly: the song's shape rather than the moment's.
    slowly: Vec<f32>,
    /// Whether the beat is still up from the last kick.
    kicked: bool,
    /// The aurora's sparks.
    sparks: Vec<Spark>,
    /// The time of this frame (seconds).
    now: f64,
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

/// The colours of a mirrored scene: `paint` the mood's colour at some strength, `hot` the
/// same colour run halfway to the highlight (white on a dark ground), for the brightest
/// parts; each as solid as `tint` draws that strength on its ground.
struct Ink<'a> {
    color: Color32,
    tint: &'a Tint,
}

impl Ink<'_> {
    fn paint(&self, a: f32) -> Color32 {
        self.color.gamma_multiply(self.tint.alpha(a))
    }
    fn hot(&self, a: f32) -> Color32 {
        self.tint.toward_glint(self.color, 0.55).gamma_multiply(self.tint.alpha(a))
    }
}

/// The most rows of lights there are over one another, however high the room: no screen has
/// room for more, and a room without measure would have no end of them.
pub const ROWS: f32 = 256.0;

/// Where a scene that stands on a floor stands in `area`: the wall of light from `floor`
/// up `up`, what the floor shines back down `down`, and the room left around it on every
/// side, so it is seen whole. `most` is how tall the wall may be for its width: in a tall
/// window it keeps its shape rather than being drawn out, a little under the middle.
struct Stand {
    left: f32,
    width: f32,
    floor: f32,
    up: f32,
    down: f32,
}

impl Stand {
    fn in_(area: Rect, most: f32) -> Self {
        let width = area.width() * 0.84;
        let up = (area.height() * 0.6).min(width * most);
        let down = up * 0.22;
        let top = (area.height() - up - down) * 0.56;
        Self { left: area.center().x - width / 2.0, width, floor: (area.top() + top + up).round(), up, down }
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

/// `src` drawn out (or in) to `count` values.
pub fn resample(src: &[f32], count: usize) -> Vec<f32> {
    if src.is_empty() {
        return vec![0.0; count];
    }
    (0..count)
        .map(|i| {
            let at = i as f32 * (src.len() - 1) as f32 / (count.max(2) - 1) as f32;
            let (a, k) = (at.floor() as usize, at.fract());
            src[a] * (1.0 - k) + src[(a + 1).min(src.len() - 1)] * k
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
fn glowing(painter: &Painter, line: Vec<Pos2>, width: f32, color: Color32, glow: Color32, spread: f32, thin: impl Fn(f32) -> f32 + Copy + Send + Sync + 'static) {
    for (w, a) in [(width + spread * 2.0, 0.12), (width + spread, 0.22)] {
        painter.add(along(line.clone(), w, glow.gamma_multiply(a), thin));
    }
    painter.add(along(line, width, color, thin));
}

/// A line in `color`, at each place as much of it as `thin` leaves there.
fn along(line: Vec<Pos2>, width: f32, color: Color32, thin: impl Fn(f32) -> f32 + Send + Sync + 'static) -> Shape {
    Shape::line(line, PathStroke::new_uv(width, move |_, at| color.gamma_multiply(thin(at.x))))
}

impl Scene {
    /// The scenes move on to `now` (seconds), with what is heard.
    pub fn step(&mut self, now: f64, sound: &Sound) {
        let beat = level(sound.beat);
        // The easing was worked out at 60 frames a second: `per` is how many of those
        // this frame stands for.
        let per = (((now - self.now) * 60.0) as f32).clamp(0.0, 4.0);
        self.now = now;
        let eased = |share: f32| 1.0 - (1.0 - share).powf(per);
        self.beat += (beat - self.beat) * eased(0.35);
        if sound.bars.is_empty() {
            // Nothing is read any more (the look turned Off, say): what stands sinks.
            let left = (-per / 60.0 * 8.0).exp();
            self.bars.iter_mut().chain(&mut self.peaks).for_each(|v| *v *= left);
        } else {
            self.bars.clear();
            self.bars.extend(sound.bars.iter().map(|v| level(*v)));
            self.peaks.clear();
            self.peaks.extend(sound.peaks.iter().map(|v| level(*v)));
        }
        // The top fifth of the bands is nearly always silent; drawn mirrored it would
        // leave both edges flat, so the scenes stop short of it.
        let most = (self.bars.len() * 4 / 5).max(1).min(self.bars.len());
        self.fine = bands(&self.bars[..most], BANDS);
        self.caps = bands(&self.peaks[..most.min(self.peaks.len())], BANDS);
        self.slowly.resize(BANDS, 0.0);
        for (slow, now) in self.slowly.iter_mut().zip(&self.fine) {
            *slow += (now - *slow) * eased(0.06);
        }
        if beat > 0.6 && !self.kicked {
            self.kicked = true;
            self.throw_sparks(now);
        } else if beat < 0.35 {
            self.kicked = false;
        }
        // (None from a time still to come either: the clock went back, and they would wait for it.)
        self.sparks.retain(|s| (0.0..1.6).contains(&(now - s.at)));
    }

    /// Draws look `which` in `area` as of the last `step`, in the colours `tint`.
    pub fn draw(&self, painter: &Painter, area: Rect, which: u8, tint: &Tint) {
        if self.fine.len() != BANDS || !area.is_finite() || !area.is_positive() {
            return; // not a step yet, or nothing of it is on screen
        }
        let ink = Ink { color: tint.color(0.0), tint };
        match which {
            OFF | HORIZON | PHASE => {}
            CLASSIC => self.classic(painter, area, tint),
            STAGE => self.stage(painter, area, &ink),
            _ => self.aurora(painter, area, &ink),
        }
    }

    /// Whether anything is still moving once the music has stopped.
    pub fn settling(&self) -> bool {
        self.beat > 0.004 || !self.sparks.is_empty() || self.slowly.iter().chain(&self.bars).any(|s| *s > 0.004)
    }

    /// How high everything stands, for tests.
    #[cfg(test)]
    pub fn levels(&self) -> Vec<f32> {
        [&self.fine[..], &self.caps, &self.slowly, &self.bars].concat()
    }

    /// The beat as it is drawn, for tests.
    #[cfg(test)]
    pub fn beat_now(&self) -> f32 {
        self.beat
    }

    /// The Classic visualiser: rounded bars from bass to treble, left to right, each with a
    /// falling peak marker and a faint reflection.
    fn classic(&self, painter: &Painter, area: Rect, ink: &Tint) {
        let a = |a: f32| ink.alpha(a);
        // Bars grow with the window so a wide one is not a thicket of hairlines.
        let Stand { left, width, floor, up, down } = Stand::in_(area, 0.5);
        let pitch = (width / 88.0).clamp(6.0, 16.0).round();
        let bar = (pitch * 0.64).round();
        let gap = pitch - bar;
        let count = (((width + gap) / pitch).floor() as usize).clamp(8, 160);
        let (heights, tops) = (resample(&self.bars, count), resample(&self.peaks, count));
        let left = left + (width - (count as f32 * pitch - gap)) / 2.0;
        let mut tips = Vec::new();
        // Everything goes into one mesh so each mark can fade smoothly from base to tip.
        let mut mesh = Mesh::default();
        let mut quad = |r: Rect, top: Color32, bottom: Color32| {
            let i = mesh.vertices.len() as u32;
            for (at, color) in [(r.left_bottom(), bottom), (r.right_bottom(), bottom), (r.right_top(), top), (r.left_top(), top)] {
                mesh.colored_vertex(at, color);
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i, i + 2, i + 3);
        };
        let (mut caps, mut edges) = (Vec::new(), Vec::new());
        for (i, (h, peak)) in heights.iter().zip(&tops).enumerate() {
            let k = i as f32 / (count - 1) as f32;
            let color = ink.color(k);
            let x = (left + i as f32 * pitch).round();
            let rect = Rect::from_min_max(pos2(x, (floor - (h * up).max(2.0)).round()), pos2(x + bar, floor));
            // A wide, faint halo behind each bar reads as glow.
            quad(rect.expand2(vec2(3.0, 0.0)).with_min_y(rect.top() - 6.0), Color32::TRANSPARENT, color.gamma_multiply(a(0.10 + 0.12 * h)));
            // Rounded tips: the body stops short and a rounded cap of its top colour finishes it.
            let tip = ink.toward_glint(color, 0.15 + 0.35 * h);
            let round = (bar / 2.0).min(rect.height() / 2.0);
            quad(rect.with_min_y(rect.top() + round), tip, color.gamma_multiply(a(0.42)));
            tips.push((Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + round + 0.5)), round, tip));
            quad(Rect::from_min_max(pos2(x, floor + 2.0), pos2(x + bar, floor + 2.0 + (h * down).max(1.0))), color.gamma_multiply(a(0.26)), Color32::TRANSPARENT);
            if let Some(edge) = ink.edge(k) {
                edges.push((rect, round, edge));
            }
            // The peak marker shows only once it has come away from its bar.
            let lift = peak * up - rect.height();
            if lift > 3.0 {
                let y = (floor - peak * up - 2.0).round();
                caps.push((Rect::from_min_max(pos2(x, y), pos2(x + bar, y + 2.0)), ink.toward_glint(color, 0.45).gamma_multiply(a((lift / 14.0).clamp(0.25, 0.9)))));
            }
        }
        painter.add(Shape::mesh(mesh));
        for (tip, round, color) in tips {
            let r = round as u8;
            painter.rect_filled(tip, CornerRadius { nw: r, ne: r, sw: 0, se: 0 }, color);
        }
        // Bars too close to what is under them to read on their own get a fine edge.
        for (rect, round, edge) in edges {
            let r = round as u8;
            painter.rect_stroke(rect, CornerRadius { nw: r, ne: r, sw: 0, se: 0 }, Stroke::new(1.0, edge.gamma_multiply(0.8)), StrokeKind::Inside);
        }
        for (cap, color) in caps {
            painter.rect_filled(cap, 1.0, color);
        }
        painter.hline(left - gap..=left + count as f32 * pitch, floor + 1.0, Stroke::new(1.0, ink.accent().gamma_multiply(a(0.22))));
    }

    /// A wall of light, in rows like a club's LED screen, standing on a floor that
    /// shines back a little of it; the wall flares on each kick.
    fn stage(&self, painter: &Painter, area: Rect, ink: &Ink) {
        let (fine, caps) = (&self.fine, &self.caps);
        let all = BANDS * 2;
        let Stand { left, width: across, floor, up: wall, down } = Stand::in_(area, 0.62);
        // As much dark between the columns as keeps them apart at any width.
        let step = across / all as f32;
        let gap = (step * 0.2).clamp(1.5, 4.0);
        let width = step - gap;
        let left = left + gap / 2.0;
        let band = |n: usize| if n < BANDS { BANDS - 1 - n } else { n - BANDS };
        let bright = 0.72 + 0.28 * self.beat;
        // Up the wall the light runs from the mood's colour into white-hot.
        let shade = |up: f32| {
            let up = up.clamp(0.0, 1.0);
            let base = if up < 0.45 { ink.paint(0.3 + 0.45 * up / 0.45) } else { lerp(ink.paint(0.75), ink.hot(0.95), (up - 0.45) / 0.55) };
            // A kick lights the wall from the floor up (on a light ground, darkens it).
            lerp(base, ink.tint.glint().gamma_multiply(base.a() as f32 / 255.0), 0.22 * self.beat * (1.0 - up)).gamma_multiply(bright)
        };
        // (The rows as fine as the wall is small, so it is the same wall further away.)
        let row = (wall / 26.0).clamp(4.5, 14.0).round();
        let line = (row * 0.28).clamp(1.5, 3.0);
        // Every column's cells stand on the same rows, so each row's two shades (its
        // top and its foot) are worked out once, not once a column.
        // Each cell is whole: a column is as many of them as come nearest its height.
        let rows = (wall / row).clamp(1.0, ROWS) as usize;
        let cells = |v: f32| ((v * rows as f32).round() as usize).clamp(1, rows);
        let feet: Vec<Color32> = (0..rows).map(|k| shade(k as f32 * row / wall)).collect();
        let tops: Vec<Color32> = (0..rows).map(|k| shade((k as f32 * row + row - line) / wall)).collect();
        // (Columns the strip shows none of, where it is cut short, are left out.)
        let seen = painter.clip_rect();
        let (hot, shine) = (ink.hot(0.95), ink.paint(0.3));
        let mut mesh = Mesh::default();
        for n in 0..all {
            let x = left + n as f32 * step;
            if x > seen.right() || x + width < seen.left() {
                continue;
            }
            let lit = cells(fine[band(n)]);
            // Cells of light, a dark line between each row.
            for k in 0..lit {
                let y = floor - k as f32 * row;
                quad(&mut mesh, Rect::from_min_max(pos2(x, y - row + line), pos2(x + width, y)), tops[k], feet[k]);
            }
            // The peak, held a moment above the light.
            let cap = floor - cells(caps[band(n)]).max(lit) as f32 * row - 4.0;
            quad(&mut mesh, Rect::from_min_size(pos2(x, cap), vec2(width, 2.0)), hot, hot);
            // The floor shines back a little of it.
            let mirror = (fine[band(n)] * down * 1.6).min(down - 1.0).max(0.0);
            quad(&mut mesh, Rect::from_min_size(pos2(x, floor + 1.0), vec2(width, mirror)), shine, Color32::TRANSPARENT);
        }
        painter.add(Shape::mesh(mesh));
        // A colour too close to its ground to read on its own: each column edged.
        if let Some(edge) = ink.tint.edge(0.0) {
            for n in 0..all {
                let x = left + n as f32 * step;
                let lit = cells(fine[band(n)]) as f32 * row - line;
                painter.rect_stroke(Rect::from_min_max(pos2(x, floor - lit), pos2(x + width, floor)), 0.0, Stroke::new(1.0, edge.gamma_multiply(0.8)), StrokeKind::Inside);
            }
        }
    }

    /// Light rising like an aurora: two soft layers, the song's shape behind and the
    /// moment's in front with a glowing edge, never quite still, and sparks thrown up
    /// by the kicks.
    fn aurora(&self, painter: &Painter, area: Rect, ink: &Ink) {
        let (fine, now) = (&self.fine[..], self.now);
        let across = BANDS * 2;
        let (w, h, bottom) = (area.width(), area.height(), area.bottom());
        let t = now as f32;
        // A little nearer than the whole of it: taller, and its outermost ends run past both
        // sides (no further than that the bass, which stands there, is still seen whole).
        const NEAR: f32 = 1.14;
        const WIDER: f32 = 1.06;
        // Towards both sides it thins out into the dark rather than being cut off.
        let thin = move |x: f32| {
            let k = ((x - area.left()).min(area.right() - x) / (w * 0.07)).clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        };
        let wave = |values: &[f32], room: f32| -> Vec<Pos2> {
            (0..across)
                .map(|a| {
                    let v = values[if a < BANDS { a } else { across - 1 - a }];
                    // A slow swell runs along it.
                    let v = (v * (1.0 + 0.18 * (t / 0.9 + a as f32 * 0.55).sin()) + 0.025 * (t / 1.4 + a as f32 * 0.9).sin()).max(0.04);
                    pos2(area.center().x + (a as f32 / (across - 1) as f32 - 0.5) * w * WIDER, bottom - v * room)
                })
                .collect()
        };
        let layers = [(&self.slowly[..], h * 0.62 * NEAR, 0.14, 0.22), (fine, h * 0.5 * NEAR, 0.24, 0.5)];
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
                    mesh.colored_vertex(at, shade(at.y).gamma_multiply(thin(at.x)));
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
            if let Some(line) = ink.tint.edge(0.0) {
                painter.add(along(edge.clone(), 1.0, line.gamma_multiply(0.7), thin));
            }
            front = edge;
        }
        glowing(painter, front, 1.5, ink.hot(0.85), ink.paint(0.9), 3.0 + 6.0 * self.beat, thin);
        // The sparks rise, slow, drift and fade.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Unknown and retired visualizer numbers fall back to Stage, while every known look
    /// keeps its own number.
    #[test]
    fn unknown_and_retired_looks_read_as_stage() {
        for style in [1, 5, 99, u8::MAX] {
            assert_eq!(known(style), STAGE, "{style}");
        }
        for (style, _) in LOOKS {
            assert_eq!(known(style), style, "{style}");
        }
    }

    /// Peaks that are broken or out of bounds stand somewhere a cap can be drawn.
    #[test]
    fn broken_peaks_stay_on_the_wall() {
        let mut scene = Scene::default();
        let peaks = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0, 7.0, 0.5];
        scene.step(10.0, &Sound { bars: &[0.5; 6], peaks: &peaks, beat: 0.0, made_up: true });
        assert_eq!(scene.peaks, [0.0, 0.0, 0.0, 0.0, 1.0, 0.5]);
    }

    /// The wall is made of whole cells at every size, however loud: none is cut short by how
    /// high its column is, and of two sounds the louder is never the lower.
    #[test]
    fn the_wall_s_cells_are_all_whole() {
        let ink = crate::theme::VizInk::on(Color32::BLACK);
        let tint = Tint::of(&ink, Color32::GREEN, |_| Color32::GREEN);
        for wide in (1000..=2560).step_by(120) {
            for high in [58.0, 180.0, 431.0, 900.0] {
                let area = Rect::from_min_size(Pos2::ZERO, vec2(wide as f32, high));
                let Stand { floor, .. } = Stand::in_(area, 0.62);
                let mut before = 0;
                for loud in [0.13, 0.37, 0.61, 0.8, 0.94, 1.0] {
                    let mut scene = Scene::default();
                    let bars: Vec<f32> = (0..96).map(|i| loud * (1.0 - 0.7 * i as f32 / 95.0)).collect();
                    for n in 0..30 {
                        scene.step(10.0 + n as f64 / 60.0, &Sound { bars: &bars, peaks: &bars, beat: 0.0, made_up: true });
                    }
                    let mut out = eframe::egui::Context::default().run_ui(eframe::egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| scene.draw(ui.painter(), area, STAGE, &tint));
                    out.textures_delta.clear();
                    let mut cells = Vec::new();
                    for shape in &out.shapes {
                        let eframe::egui::Shape::Mesh(mesh) = &shape.shape else { continue };
                        cells.extend(mesh.vertices.chunks(4).map(|c| Rect::from_points(&[c[0].pos, c[1].pos, c[2].pos, c[3].pos])).filter(|r| r.bottom() <= floor + 0.01));
                    }
                    // (A peak's line is two points high, and stands four over a row.)
                    let row = ((high_of(area) / 26.0).clamp(4.5, 14.0)).round();
                    let tall = row - (row * 0.28).clamp(1.5, 3.0);
                    let (whole, rest): (Vec<Rect>, Vec<Rect>) = cells.iter().partition(|r| (((floor - r.bottom()) / row).round() * row - (floor - r.bottom())).abs() < 0.01);
                    assert!(whole.len() >= 2 * BANDS && whole.iter().all(|r| (r.height() - tall).abs() < 0.01), "{wide}x{high} at {loud}: {:?}", whole.iter().find(|r| (r.height() - tall).abs() >= 0.01));
                    assert!(rest.iter().all(|r| (r.height() - 2.0).abs() < 0.01), "{wide}x{high} at {loud}: {rest:?}");
                    assert!(whole.len() >= before, "{wide}x{high}: fewer at {loud}");
                    before = whole.len();
                }
            }
        }
    }

    /// A room far higher and wider than any screen, or without measure, has an end of rows; one
    /// that is no size at all is nothing drawn.
    #[test]
    fn a_wall_without_measure_has_an_end() {
        let ink = crate::theme::VizInk::on(Color32::BLACK);
        let tint = Tint::of(&ink, Color32::GREEN, |_| Color32::GREEN);
        let mut scene = Scene::default();
        scene.step(10.0, &Sound { bars: &[1.0; 96], peaks: &[1.0; 96], beat: 0.0, made_up: true });
        let corners = |area: Rect| -> usize {
            let everywhere = Rect::from_min_max(pos2(-1.6e38, -1.6e38), pos2(1.6e38, 1.6e38));
            let mut out = eframe::egui::Context::default().run_ui(eframe::egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 700.0))), ..Default::default() }, |ui| {
                let mut painter = ui.painter().clone();
                painter.set_clip_rect(everywhere);
                scene.draw(&painter, area, STAGE, &tint);
            });
            out.textures_delta.clear();
            out.shapes.iter().map(|s| if let eframe::egui::Shape::Mesh(m) = &s.shape { m.vertices.len() } else { 0 }).sum()
        };
        let most = 2 * BANDS * (ROWS as usize + 2) * 4;
        // (The least of them first: without an end the others are more than there is memory for.)
        for size in [vec2(1e6, 1e6), vec2(1254.0, 1e38), vec2(1e38, 1254.0), vec2(1e38, 1e38)] {
            let n = corners(Rect::from_min_size(Pos2::ZERO, size));
            assert!(n > 0 && n <= most, "{size:?}: {n} corners");
        }
        for size in [vec2(f32::INFINITY, f32::INFINITY), vec2(1254.0, f32::INFINITY), vec2(f32::NAN, 80.0), vec2(0.0, 80.0), vec2(-9.0, 80.0)] {
            assert_eq!(corners(Rect::from_min_size(Pos2::ZERO, size)), 0, "{size:?}");
        }
    }

    fn high_of(area: Rect) -> f32 {
        Stand::in_(area, 0.62).up
    }

    /// Sparks thrown at a time the clock then went back from are gone, not waited for.
    #[test]
    fn sparks_do_not_outlive_a_broken_clock() {
        let mut scene = Scene::default();
        let mut step = |now: f64, beat: f32| {
            scene.step(now, &Sound { bars: &[0.5; 96], peaks: &[0.5; 96], beat, made_up: true });
            scene.sparks.len()
        };
        assert_eq!(step(10.0, 0.0), 0);
        assert_eq!(step(9e6, 1.0), 7, "a kick throws sparks");
        assert_eq!(step(9e6 + 1.0, 0.0), 7, "they rise for a while");
        assert_eq!(step(10.1, 0.0), 0, "sparks from a time that is not to come");
        assert_eq!(step(10.2, 1.0), 7, "the next kick throws its own");
        assert_eq!(step(11.9, 0.0), 0, "and they fade as ever");
    }
}
