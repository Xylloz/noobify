//! Harmonic Phase: the sound drawn by itself, one broad stroke across the strip. One side
//! of the stereo is drawn against the other; what is the same on both, which would be a
//! bare line, is drawn against itself a quarter of a wave ago: a pure note is a round loop,
//! a chord a knot, a wide mix a cloud of loops. What it was a moment ago trails after it.
//!
//! What drives what: the sound itself the figure, as large for a quiet song as for a loud
//! one; its stereo width how far it opens into loops; a heavy bottom its width, and a kick
//! how far it is drawn out from there; the sound's fullness how strong its light is, and
//! what strikes how white; silence the slow curve of a fifth (two swings across to three up
//! and down) that breathes.
//!
//! Drawn flat, with nothing asked of the graphics card, it is also what stands in where
//! the Liquid Horizon can't be drawn (see `horizon`).

use crate::ear::{Ear, Heard, follow, moment, soft};
use crate::flow::Tint;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2, vec2};
use std::f32::consts::TAU;
use std::sync::Arc;

/// Points along the figure.
const FIGURE: usize = 320;
/// How many earlier figures still show, and how long apart they were (seconds).
const TRAILS: usize = 4;
const TRAIL_EVERY: f64 = 0.03;
/// The breath it draws in silence: one in twelve seconds.
const BREATH: f32 = 0.08;

#[derive(Clone)]
pub struct Phase {
    heard: Heard,
    figure: [Vec2; FIGURE],
    /// How far the figure is the sound's own, 0 in silence and between two words.
    own: f32,
    /// The sound's figure as it last was: between two words it stays, and fades.
    last: [Vec2; FIGURE],
    trails: [([Vec2; FIGURE], f64); TRAILS],
    next_trail: usize,
    /// The kick, eased.
    swell: f32,
    now: f64,
    /// Motion turned down: no trails, and a figure that only breathes.
    still: bool,
    /// Drawn into afresh each time rather than made anew.
    meshes: [Arc<Mesh>; 3],
    next_mesh: usize,
}

impl Default for Phase {
    fn default() -> Self {
        Self {
            heard: Heard::SILENCE,
            figure: [Vec2::ZERO; FIGURE],
            own: 0.0,
            last: [Vec2::ZERO; FIGURE],
            trails: [([Vec2::ZERO; FIGURE], f64::MIN); TRAILS],
            next_trail: 0,
            swell: 0.0,
            now: 0.0,
            still: false,
            meshes: Default::default(),
            next_mesh: 0,
        }
    }
}

impl Phase {
    /// On to `now` (seconds, `dt` since the last), with what the `ear` hears.
    pub fn step(&mut self, now: f64, dt: f32, heard: &Heard, ear: &Ear, still: bool) {
        let dt = moment(dt);
        (self.now, self.still) = (now, still);
        if still {
            // Only the song's slow shape: nothing strikes.
            let h = &mut self.heard;
            follow(&mut h.body, heard.body, dt, 0.9, 1.4);
            follow(&mut h.alive, heard.alive, dt, 0.9, 1.4);
            follow(&mut h.heavy, heard.heavy, dt, 0.9, 1.4);
            (h.hit, h.kick) = (0.0, 0.0);
        } else {
            self.heard = *heard;
        }
        let h = self.heard;
        follow(&mut self.swell, h.kick, dt, 0.03, 0.1);
        self.draw_figure(ear, if still { 0.0 } else { h.alive }, dt);
        if !still && now - self.trails[(self.next_trail + TRAILS - 1) % TRAILS].1 >= TRAIL_EVERY {
            self.trails[self.next_trail] = (self.figure, now);
            self.next_trail = (self.next_trail + 1) % TRAILS;
        }
    }

    /// The figure, each point within 1 across and up: the sound as it is as far as there
    /// is any (`alive`), and the slow one of silence.
    fn draw_figure(&mut self, ear: &Ear, alive: f32, dt: f32) {
        let h = &self.heard;
        let (left, right) = ear.trace();
        let rate = if ear.rate() > 0.0 { ear.rate() } else { 48_000.0 };
        let quarter = ((h.period / 4.0) as usize).clamp(3, 400);
        let span = ((rate * 0.022) as usize).min(left.len() - quarter);
        // (From where a wave begins to rise, as an oscilloscope does, so it stands still.)
        let mid = |n: usize| left[n] + right[n];
        let latest = left.len() - span;
        let first = (quarter + 1..=latest).rev().take(h.period as usize + 1).find(|n| mid(*n) >= 0.0 && mid(*n - 1) < 0.0).unwrap_or(latest);
        // (Never quite without it: a drum in the middle of a wide mix would be a bare line.)
        let alone = 1.0 - 0.7 * soft(0.1, 0.45, h.width);
        // What is far above its main note is taken out, so its line is smooth.
        let top = (rate / h.period.max(1.0) * 2.2).clamp(100.0, 260.0);
        let ease = 1.0 - (-TAU * top * (span as f32 / FIGURE as f32) / rate).exp();
        let (mut once, mut twice) = (Vec2::ZERO, Vec2::ZERO);
        let mut large = Vec2::ZERO;
        for (i, p) in self.figure.iter_mut().enumerate() {
            // (All of the sound from this point to the next, parts of a sample too: evenly
            // along the line, or it would show teeth.)
            let long = span as f32 / FIGURE as f32;
            let (from, to) = (i as f32 * long, (i + 1) as f32 * long);
            let mut sum = Vec2::ZERO;
            for n in from as usize..(to.ceil() as usize).min(span) {
                let share = to.min(n as f32 + 1.0) - from.max(n as f32);
                let n = first + n;
                let middle = (left[n] + right[n]) * 0.5;
                let before = (left[n - quarter] + right[n - quarter]) * 0.5;
                sum += vec2((right[n] - left[n]) * 0.9 + before * alone, -middle) * share;
            }
            let to = sum * (h.gain / long);
            if i == 0 {
                (once, twice) = (to, to);
            }
            once += (to - once) * ease;
            twice += (once - twice) * ease;
            large += twice * twice;
            *p = twice;
        }
        let large = vec2((large.x / FIGURE as f32).sqrt(), (large.y / FIGURE as f32).sqrt());
        let there = soft(0.02, 0.1, large.length());
        // (There at once where there was none, and slowly back to rest: a pause between two
        // words is none to it.)
        follow(&mut self.own, soft(0.0, 1.0, alive) * there, dt, 0.06, 0.5);
        // (As large for every sound, and in the middle wherever it swings.)
        let (at, half) = extent(&self.figure);
        let reach = vec2(0.92 / half.x.max(0.02), 0.92 / half.y.max(0.02));
        // (Bent from one moment's form into the next, not thrown.)
        let bend = there * (1.0 - (-dt / 0.036).exp());
        let breath = (self.now as f32 * BREATH * TAU).sin();
        let turn = 0.12 * (self.now * 0.17).sin() as f32;
        for (last, p) in self.last.iter_mut().zip(&self.figure) {
            let sounding = vec2(within((p.x - at.x) * reach.x), within((p.y - at.y) * reach.y));
            *last += (sounding - *last) * bend;
        }
        // (Two forms half way from one to the other are smaller than either: made up for.)
        let (at, half) = extent(&self.last);
        let whole = vec2(0.92 / half.x.max(0.3), 0.92 / half.y.max(0.3));
        for (i, p) in self.figure.iter_mut().enumerate() {
            let a = i as f32 / (FIGURE - 1) as f32 * TAU;
            let resting = vec2((2.0 * a + turn).sin(), (3.0 * a).sin()) * (0.76 + 0.05 * breath);
            let sounding = (self.last[i] - at) * whole;
            *p = resting + (vec2(within(sounding.x), within(sounding.y)) - resting) * self.own;
        }
    }

    /// Whether anything of the music is still moving.
    pub fn settling(&self) -> bool {
        self.heard.alive > 0.01 || self.heard.body > 0.01
    }

    pub fn draw(&mut self, painter: &Painter, area: Rect, tint: &Tint) {
        // (The strength is worked into the colours here: left to the painter, it would
        // take a copy of the mesh to do it.)
        let strength = painter.opacity();
        let mut painter = painter.clone();
        painter.set_opacity(1.0);
        let slot = self.next_mesh;
        self.next_mesh = (slot + 1) % self.meshes.len();
        let mut kept = std::mem::take(&mut self.meshes[slot]);
        let mesh = Arc::make_mut(&mut kept);
        // (Not `Mesh::clear`: it lets go of the vertices' memory.)
        mesh.indices.clear();
        mesh.vertices.clear();
        self.build(mesh, area, tint, strength);
        painter.add(Shape::Mesh(kept.clone()));
        self.meshes[slot] = kept;
    }

    /// How far the figure reaches from the middle, across and up.
    fn room(&self, area: Rect) -> Vec2 {
        let (w, tall) = (area.width(), area.height());
        // (Not endlessly long in a strip, nor endlessly tall in a narrow window.)
        let up = (tall * 0.36).min(w * 0.3);
        let across = (w * 0.27).min(up * 7.0).max(up.min(w * 0.36));
        // A kick draws it out.
        vec2(across * (0.94 + 0.08 * self.heard.heavy + 0.3 * self.swell), up * (0.9 + 0.1 * self.swell))
    }

    fn build(&self, mesh: &mut Mesh, area: Rect, tint: &Tint, strength: f32) {
        let h = &self.heard;
        let middle = area.center();
        let fine = (area.width().min(area.height()) * 0.4 / 150.0).clamp(0.7, 1.8);
        let shade = |color: Color32, a: f32| color.gamma_multiply(tint.alpha(a) * strength);
        let room = self.room(area);
        let line = |points: &[Vec2; FIGURE], a: f32, hot: f32, wide: f32, mesh: &mut Mesh| {
            ribbon(
                mesh,
                points.iter().enumerate().map(|(i, p)| {
                    let k = i as f32 / (FIGURE - 1) as f32;
                    // (It comes out of nothing and goes back to it: its ends aren't seen.
                    // The curve of silence has none.)
                    let ends = 1.0 + (soft(0.0, 0.12, k.min(1.0 - k)) - 1.0) * self.own;
                    (middle + *p * room, shade(tint.toward_glint(tint.color((2.0 * k - 1.0).abs()), hot), a * ends))
                }),
                wide,
            );
        };
        // What it was a moment ago, thin; its own soft light; and the stroke.
        for (points, at) in self.trails.iter().filter(|_| !self.still) {
            let gone = ((self.now - at) / (TRAIL_EVERY * TRAILS as f64)) as f32;
            if (0.02..1.0).contains(&gone) {
                line(points, 0.34 * (1.0 - gone) * self.own, 0.0, fine * 0.8, mesh);
            }
        }
        let full = 0.6 + 0.4 * h.alive * soft(0.0, 0.4, h.body + 0.3 * self.swell);
        line(&self.figure, 0.1 * full, 0.0, fine * 16.0, mesh);
        line(&self.figure, 0.16 * full, 0.0, fine * 7.0, mesh);
        line(&self.figure, 0.88 * full, 0.12 + 0.25 * h.hit.max(self.swell), fine * (2.3 + 0.7 * self.swell), mesh);
    }
}

/// The middle of a figure and how far it reaches from there, across and up.
fn extent(figure: &[Vec2; FIGURE]) -> (Vec2, Vec2) {
    let (least, most) = figure.iter().fold((figure[0], figure[0]), |(a, b), p| (a.min(*p), b.max(*p)));
    ((least + most) * 0.5, (most - least) * 0.5)
}

/// Never over 1, and all but as it was below that.
fn within(v: f32) -> f32 {
    v / (1.0 + v.powi(12)).powf(1.0 / 12.0)
}

/// A line `half` to either side of `points`, fading out to both sides of it.
fn ribbon(mesh: &mut Mesh, points: impl Iterator<Item = (Pos2, Color32)> + Clone, half: f32) {
    let half = half + 0.5;
    let mut coming = points.clone().skip(1);
    let (mut before, mut last) = (None::<Pos2>, None::<u32>);
    let (mut side, mut ahead) = (Vec2::ZERO, Vec2::ZERO);
    for (at, color) in points {
        let next = coming.next().map_or(at, |n| n.0);
        let along = next - before.unwrap_or(at);
        let long = along.length();
        if long > 1e-3 {
            let to = vec2(-along.y, along.x) / long;
            // Round a corner sharper than a right angle it keeps the side it was on, and has
            // a round end there.
            if along.dot(ahead) < 0.0 {
                tip(mesh, at, ahead, half, color);
            }
            side = if to.dot(side) < 0.0 { -to } else { to };
            ahead = along;
        }
        let b = mesh.vertices.len() as u32;
        mesh.colored_vertex(at + side * half, Color32::TRANSPARENT);
        mesh.colored_vertex(at, color);
        mesh.colored_vertex(at - side * half, Color32::TRANSPARENT);
        if let Some(a) = last {
            for k in 0..2 {
                mesh.add_triangle(a + k, a + k + 1, b + k);
                mesh.add_triangle(a + k + 1, b + k + 1, b + k);
            }
        }
        (before, last) = (Some(at), Some(b));
    }
}

/// Half a disc ahead of `at`, where a line turns back.
fn tip(mesh: &mut Mesh, at: Pos2, ahead: Vec2, half: f32, color: Color32) {
    const STEPS: u32 = 8;
    let from = mesh.vertices.len() as u32;
    mesh.colored_vertex(at, color);
    for k in 0..=STEPS {
        let (sin, cos) = ((k as f32 / STEPS as f32 - 0.5) * TAU * 0.5).sin_cos();
        let ahead = ahead.normalized();
        mesh.colored_vertex(at + (ahead * cos + vec2(-ahead.y, ahead.x) * sin) * half, Color32::TRANSPARENT);
        if k > 0 {
            mesh.add_triangle(from, from + k, from + k + 1);
        }
    }
}

#[cfg(test)]
#[path = "phase_tests.rs"]
mod tests;
