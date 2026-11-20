//! The big visualiser's scenes, after the presets of the Orca panel for noobify:
//! Stage, a club's wall of light; Halo, a ring that breathes and ripples on each kick;
//! and Aurora, soft layers of light with sparks thrown up by the kicks. (Classic, the
//! plain bars, is drawn in `views`.)
//!
//! Each scene mirrors the spectrum, bass in the middle and treble out to both sides,
//! and takes its colours from the visualiser's moods (`views::spectrum_color`).

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};

/// The scenes in the order they are offered; their numbers are `Config::viz_style`.
pub const STAGE: u8 = 0;
pub const HALO: u8 = 1;
pub const AURORA: u8 = 2;
/// The looks drawn in `views` rather than here, and no visualiser at all.
pub const CLASSIC: u8 = 3;
pub const OFF: u8 = 4;
pub const BARS: u8 = 5;

/// Every look with its name, in the order they are offered and stepped through.
/// (Numbered by when they arrived, so a saved choice keeps meaning the same look.)
pub const LOOKS: [(u8, &str); 6] = [(STAGE, "Stage"), (HALO, "Halo"), (AURORA, "Aurora"), (BARS, "Bars"), (CLASSIC, "Classic"), (OFF, "Off")];

/// Where `style` stands in `LOOKS`; an unknown one counts as the first.
pub fn place(style: u8) -> usize {
    LOOKS.iter().position(|l| l.0 == style).unwrap_or(0)
}

/// How many bands a scene draws on each side: wide enough to read as a shape, few
/// enough that each one is a mark of its own.
const BANDS: usize = 32;

/// What a scene remembers from one frame to the next.
#[derive(Default)]
pub struct Scene {
    /// The beat, eased so the light swells and settles rather than flickering.
    beat: f32,
    /// Each band followed slowly: the song's shape rather than the moment's.
    slowly: Vec<f32>,
    /// When each recent kick landed (seconds), for the halo's ripples.
    ripples: Vec<f64>,
    /// Whether the beat is still up from the last kick.
    kicked: bool,
    /// The aurora's sparks.
    sparks: Vec<Spark>,
    /// The time of the last frame drawn (seconds).
    drawn: f64,
    /// For placing the sparks: a little noise of its own.
    seed: u64,
}

struct Spark {
    x: f32,
    y: f32,
    rise: f32,
    drift: f32,
    at: f64,
}

/// The colours of a scene: `paint` the mood's colour at some strength, `hot` the same
/// colour run halfway to white, for the brightest parts.
struct Ink {
    color: Color32,
    glint: Color32,
}

impl Ink {
    fn paint(&self, a: f32) -> Color32 {
        self.color.gamma_multiply(a.clamp(0.0, 1.0))
    }
    fn hot(&self, a: f32) -> Color32 {
        mix(self.color, self.glint, 0.55).gamma_multiply(a.clamp(0.0, 1.0))
    }
}

/// Part way from `a` to `b`, transparency and all.
fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}

fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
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
fn smooth(points: &[Pos2], closed: bool) -> Vec<Pos2> {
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
    if closed {
        for c in 0..n {
            curve(mid(points[(c + n - 1) % n], points[c]), points[c], mid(points[c], points[(c + 1) % n]), &mut out);
        }
    } else {
        out.push(points[0]);
        for c in 1..n - 1 {
            let from = if c == 1 { points[0] } else { mid(points[c - 1], points[c]) };
            curve(from, points[c], mid(points[c], points[c + 1]), &mut out);
        }
        out.push(points[n - 1]);
    }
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
    /// between 0 and 1; `beat` is the kick, from 1 as it lands down to 0.
    pub fn draw(&mut self, ui: &Ui, area: Rect, which: u8, bars: &[f32], peaks: &[f32], beat: f32, color: impl Fn(f32) -> Color32, glint: Color32) {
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
            self.ripples.push(now);
            if which == AURORA {
                self.throw_sparks(now);
            }
        } else if beat < 0.35 {
            self.kicked = false;
        }
        self.ripples.retain(|at| now - at < 1.1);
        let ink = Ink { color: color(0.0), glint };
        // A kick's ripple may run past the strip; nothing is drawn outside it.
        let painter = ui.painter_at(area);
        match which {
            STAGE => self.stage(&painter, area, &fine, &caps, &ink),
            HALO => self.halo(&painter, area, &fine, &caps, &ink, now, &color),
            _ => self.aurora(&painter, area, &fine, &ink, now),
        }
    }

    /// Whether anything is still moving once the music has stopped.
    pub fn settling(&self) -> bool {
        self.beat > 0.004 || !self.ripples.is_empty() || !self.sparks.is_empty() || self.slowly.iter().any(|s| *s > 0.004)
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
            // A kick lights the wall from the floor up.
            lerp(base, Color32::WHITE.gamma_multiply(base.a() as f32 / 255.0), 0.22 * self.beat * (1.0 - up)).gamma_multiply(bright)
        };
        const ROW: f32 = 7.0;
        const LINE: f32 = 2.0;
        let mut mesh = Mesh::default();
        for n in 0..all {
            let x = area.left() + n as f32 * (width + gap);
            let lit = (fine[band(n)] * wall).max(2.0);
            // Cells of light, a dark line between each row.
            let mut y = floor;
            while y > floor - lit {
                let top = (y - ROW + LINE).max(floor - lit);
                let up = (floor - top) / wall;
                quad(&mut mesh, Rect::from_min_max(pos2(x, top), pos2(x + width, y)), shade(up), shade((floor - y) / wall));
                y -= ROW;
            }
            // The peak, held a moment above the light.
            let cap = floor - caps[band(n)] * wall - 4.0;
            quad(&mut mesh, Rect::from_min_size(pos2(x, cap), vec2(width, 2.0)), ink.hot(0.95), ink.hot(0.95));
            // The floor shines back a little of it.
            let mirror = (fine[band(n)] * (area.bottom() - floor) * 1.6).min(area.bottom() - floor - 1.0).max(0.0);
            quad(&mut mesh, Rect::from_min_size(pos2(x, floor + 1.0), vec2(width, mirror)), ink.paint(0.3), Color32::TRANSPARENT);
        }
        painter.add(Shape::mesh(mesh));
    }

    /// A ring of light: bass at the top, treble down at the bottom, a soft body that
    /// breathes with the song, a dashed inner ring turning slowly, and a ripple running
    /// out from each kick.
    fn halo(&self, painter: &Painter, area: Rect, fine: &[f32], caps: &[f32], ink: &Ink, now: f64, color: &impl Fn(f32) -> Color32) {
        let centre = area.center();
        // The strip is wide and short: the ring takes its whole height, the spokes
        // reaching nearly to the edges at their loudest.
        let room = area.height().min(area.width() * 0.5);
        let inner = room * 0.25 * (1.0 + 0.045 * self.beat);
        let reach = room * 0.2;
        let around = BANDS * 2;
        let spot = |n: f32, radius: f32| {
            let angle = -std::f32::consts::FRAC_PI_2 + (n + 0.5) / around as f32 * std::f32::consts::TAU;
            pos2(centre.x + angle.cos() * radius, centre.y + angle.sin() * radius)
        };
        let ring_band = |n: usize| if n < BANDS { n } else { around - 1 - n };
        for at in &self.ripples {
            let age = ((now - at) / 1.1) as f32;
            painter.circle_stroke(centre, inner + reach * (0.4 + 2.6 * age), Stroke::new(2.5 - 1.5 * age, ink.paint(0.4 * (1.0 - age) * (1.0 - age))));
        }
        // The body: a mist from just inside the ring out to where the song reaches,
        // brightest a little way out.
        let body: Vec<Pos2> = (0..around).map(|n| spot(n as f32, inner + reach * 0.5 + self.slowly[ring_band(n)] * reach * 1.6)).collect();
        let body = smooth(&body, true);
        let (start, end) = (inner * 0.6, inner + reach * 1.6);
        let mist = |radius: f32| {
            let t = ((radius - start) / (end - start)).clamp(0.0, 1.0);
            ink.paint(if t < 0.55 { 0.3 * t / 0.55 } else { 0.3 * (1.0 - t) / 0.45 })
        };
        let mut mesh = Mesh::default();
        for (i, edge) in body.iter().enumerate() {
            let out = *edge - centre;
            let radius = out.length().max(1.0);
            let dir = out / radius;
            for r in [start, inner, radius] {
                mesh.colored_vertex(centre + dir * r.min(radius), mist(r.min(radius)));
            }
            let (a, b) = ((i * 3) as u32, (((i + 1) % body.len()) * 3) as u32);
            for k in 0..2 {
                mesh.add_triangle(a + k, b + k, a + k + 1);
                mesh.add_triangle(b + k, b + k + 1, a + k + 1);
            }
        }
        painter.add(Shape::mesh(mesh));
        // The spokes, glowing more on the kick.
        let width = (std::f32::consts::TAU * inner / around as f32 * 0.42).max(1.0);
        let glow = 1.0 + 1.6 * self.beat;
        for n in 0..around {
            let level = fine[ring_band(n)];
            let (from, to) = (spot(n as f32, inner), spot(n as f32, inner + (level * reach).max(1.0)));
            let tint = color((n as f32 / around as f32 - 0.5).abs() * 2.0);
            painter.line_segment([from, to], Stroke::new(width + 4.0 * glow, tint.gamma_multiply(0.14)));
            painter.line_segment([from, to], Stroke::new(width, mix(tint, ink.glint, 0.55).gamma_multiply(0.95)));
            painter.circle_filled(to, width / 2.0, mix(tint, ink.glint, 0.55).gamma_multiply(0.95));
            painter.circle_filled(spot(n as f32, inner + caps[ring_band(n)] * reach + 4.0), 1.2, ink.hot(0.9));
        }
        // The inner ring, dashed and turning.
        let radius = inner - 7.0;
        let dash = inner * 0.16;
        let step = dash + inner * 0.1;
        let count = (std::f32::consts::TAU * radius / step).floor().max(6.0) as usize;
        let turn = (now * 16.0) as f32 / radius;
        for d in 0..count {
            let from = d as f32 / count as f32 * std::f32::consts::TAU + turn;
            let span = dash / radius;
            let points: Vec<Pos2> = (0..=4).map(|s| from + span * s as f32 / 4.0).map(|a| pos2(centre.x + a.cos() * radius, centre.y + a.sin() * radius)).collect();
            painter.add(Shape::line(points, Stroke::new(2.0, ink.paint(0.45 + 0.4 * self.beat))));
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
            let edge = smooth(&wave(values, room), false);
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
