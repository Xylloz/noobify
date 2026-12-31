//! What is behind the first screen's card: two soft pools of the theme's accents over its
//! own backdrop (its glass, its wallpaper or its colour), leaning a little toward the
//! pointer, and a sheen that crosses the window as a look is put on. It moves while someone
//! is there and comes to rest a few seconds after the last thing they did: a first screen
//! left open asks for no frame at all. Also the small windows the looks are picked by.

use crate::theme::{self, Behind, pal};
use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

/// How long it goes on moving after the last thing done (seconds); over the last of them it
/// slows down.
const REST: f32 = 8.0;
const SLOWING: f32 = 2.0;
/// How long the sheen takes across the window.
const SHEEN: f32 = 1.1;
/// Thirty frames a second.
const FRAME: std::time::Duration = std::time::Duration::from_millis(33);

pub(super) struct Canvas {
    /// How long it has moved (seconds): where everything in it is.
    at: f32,
    /// How long until it rests.
    awake: f32,
    /// How far the sheen is, 0 to 1.
    sheen: f32,
    /// Where it leans, from the middle, -1 to 1 each way.
    lean: egui::Vec2,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas { at: 0.0, awake: REST, sheen: 0.0, lean: egui::Vec2::ZERO }
    }
}

impl Canvas {
    /// A sheen from the start: a look was put on.
    pub(super) fn sheen(&mut self) {
        self.sheen = 0.0;
        self.wake();
    }

    pub(super) fn wake(&mut self) {
        self.awake = REST;
    }

    /// How long it has moved, for what moves with it.
    pub(super) fn at(&self) -> f32 {
        self.at
    }

    /// `dt` seconds on; `touched`: something was done. Whether there is more to come.
    fn step(&mut self, dt: f32, touched: bool, toward: Option<egui::Vec2>) -> bool {
        self.awake = if touched { REST } else { (self.awake - dt).max(0.0) };
        self.at += dt * (self.awake / SLOWING).min(1.0);
        self.sheen = (self.sheen + dt / SHEEN).min(1.0);
        if let Some(to) = toward {
            self.lean += (to - self.lean) * (1.0 - (-dt * 3.0).exp());
        }
        self.awake > 0.0 || self.sheen < 1.0
    }

    pub(super) fn paint(&mut self, ui: &Ui, area: Rect) {
        let ctx = ui.ctx();
        if theme::still() {
            self.sheen = 1.0;
        } else if crate::in_view(ctx) {
            let (dt, touched, at) = ctx.input(|i| (i.stable_dt.min(0.1), !i.events.is_empty(), i.pointer.latest_pos()));
            let toward = at.map(|at| ((at - area.center()) / area.size() * 2.0).clamp(vec2(-1.0, -1.0), vec2(1.0, 1.0)));
            if self.step(dt, touched, toward) {
                ctx.request_repaint_after(FRAME);
            }
        }
        ui.painter().add(egui::Shape::mesh(self.mesh(area)));
    }

    /// The pools and the sheen, as one see-through sheet over `area`.
    fn mesh(&self, area: Rect) -> Mesh {
        const ACROSS: u32 = 32;
        const DOWN: u32 = 20;
        let p = pal();
        // (Less over a picture or the glass, which has light enough of its own.)
        let strong = if p.light() { 0.20 } else if p.base.a() < 255 || theme::pictured() { 0.14 } else { 0.24 };
        let (t, lean) = (self.at * 0.25, self.lean * 0.05);
        let pools = [
            (p.accent, pos2(0.18 + 0.07 * t.sin() + lean.x, 0.20 + 0.09 * (t * 0.8).cos() + lean.y)),
            (p.accent2, pos2(0.84 + 0.06 * (t * 0.9).cos() + lean.x, 0.82 + 0.08 * (t * 0.7).sin() + lean.y)),
        ];
        let tone = if p.light() { p.accent2 } else { Color32::WHITE };
        // (Slanted, in from one corner and out at the other; faint as it comes and goes.)
        let swept = -0.3 + 2.0 * self.sheen;
        let shine = 0.10 * (self.sheen * std::f32::consts::PI).sin().max(0.0);
        let mut mesh = Mesh::default();
        for y in 0..=DOWN {
            for x in 0..=ACROSS {
                let f = pos2(x as f32 / ACROSS as f32, y as f32 / DOWN as f32);
                let mut sum = [0.0f32; 4];
                let mut add = |c: Color32, k: f32| {
                    for (s, v) in sum.iter_mut().zip([c.r() as f32, c.g() as f32, c.b() as f32, 255.0]) {
                        *s += v * k;
                    }
                };
                for (c, at) in pools {
                    let d = (f - at).length();
                    add(c, strong * (1.0 - d / 0.75).clamp(0.0, 1.0).powi(2));
                }
                let off = (f.x + f.y * 0.4 - swept) / 0.16;
                add(tone, shine * (-off * off).exp());
                let [r, g, b, a] = sum.map(|v| v.round().clamp(0.0, 255.0) as u8);
                mesh.colored_vertex(area.lerp_inside(f.to_vec2()), Color32::from_rgba_premultiplied(r.min(a), g.min(a), b.min(a), a));
            }
        }
        for y in 0..DOWN {
            for x in 0..ACROSS {
                let at = y * (ACROSS + 1) + x;
                mesh.add_triangle(at, at + 1, at + ACROSS + 1);
                mesh.add_triangle(at + 1, at + ACROSS + 2, at + ACROSS + 1);
            }
        }
        mesh
    }
}

/// noobify, small, in theme `n`'s own colours: its library, a page and the player.
pub(super) fn small_window(painter: &egui::Painter, rect: Rect, n: u8) {
    let clear = n == super::GLASS;
    let q = theme::shown_in(n, if clear { Behind::Glass } else { Behind::Theme }, &Default::default());
    if clear {
        // A desktop to see through it: dusk, corner to corner.
        let corners = [Color32::from_rgb(38, 52, 104), Color32::from_rgb(150, 96, 190), Color32::from_rgb(34, 130, 160), Color32::from_rgb(240, 150, 130)];
        let at = |p: Pos2| {
            let f = ((p - rect.min) / rect.size()).clamp(vec2(0.0, 0.0), vec2(1.0, 1.0));
            theme::mix(theme::mix(corners[0], corners[1], f.x), theme::mix(corners[2], corners[3], f.x), f.y)
        };
        let mut edge = Vec::new();
        egui::epaint::tessellator::path::rounded_rectangle(&mut edge, egui::epaint::RoundedRect::new(rect, 8.0));
        let mut mesh = Mesh::default();
        mesh.colored_vertex(rect.center(), at(rect.center()));
        for p in &edge {
            mesh.colored_vertex(*p, at(*p));
        }
        for i in 0..edge.len() as u32 {
            mesh.add_triangle(0, i + 1, (i + 1) % edge.len() as u32 + 1);
        }
        painter.add(egui::Shape::mesh(mesh));
    } else {
        painter.rect_filled(rect, 8.0, q.bg.to_opaque());
    }
    let (inner, gap) = (rect.shrink(6.0), 4.0);
    let bar = inner.with_min_y(inner.bottom() - (inner.height() * 0.24).max(16.0));
    let over = inner.with_max_y(bar.top() - gap);
    let side = over.with_max_x(over.left() + over.width() * 0.26);
    let page = over.with_min_x(side.right() + gap);
    // (A little less solid than the real tiles over the glass: so small, it wouldn't show.)
    let tile = if clear { q.tile.gamma_multiply(0.72) } else { q.tile };
    for r in [side, page, bar] {
        painter.rect(r, 4.0, tile, Stroke::new(1.0, q.border), StrokeKind::Inside);
    }
    let line = |x: f32, y: f32, w: f32, h: f32, c: Color32| painter.rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), h / 2.0, c);
    let rows = |r: Rect, from: f32| ((r.bottom() - 5.0 - from) / 9.0).max(0.0) as usize;
    for i in 0..rows(side, side.top() + 6.0) {
        line(side.left() + 6.0, side.top() + 7.0 + i as f32 * 9.0, (side.width() - 12.0) * [0.9, 0.6, 0.75][i % 3], 3.0, if i == 1 { q.accent } else { q.dim.gamma_multiply(0.6) });
    }
    line(page.left() + 8.0, page.top() + ((page.height() - 5.0) / 2.0).min(8.0), page.width() * 0.42, 5.0, q.text);
    for i in 0..rows(page, page.top() + 19.0) {
        let y = page.top() + 20.0 + i as f32 * 9.0;
        line(page.left() + 8.0, y, page.width() * [0.55, 0.38, 0.48][i % 3], 3.0, q.dim.gamma_multiply(0.75));
        line(page.right() - 20.0, y, 12.0, 3.0, q.dim.gamma_multiply(0.45));
    }
    // The player: its button, and a visualizer in the two accents.
    let c = bar.center();
    let n = ((bar.width() - 44.0) / 5.0).max(0.0) as usize;
    for i in 0..n {
        let f = i as f32 / n.max(1) as f32;
        let h = (bar.height() - 7.0) * (0.25 + 0.75 * ((f * 17.0).sin() * (f * 5.0 + 1.0).cos()).abs());
        let x = bar.left() + 8.0 + i as f32 * 5.0 + if f >= 0.5 { 28.0 } else { 0.0 };
        painter.rect_filled(Rect::from_min_max(pos2(x, bar.bottom() - 3.0 - h), pos2(x + 3.0, bar.bottom() - 3.0)), 1.0, theme::mix(q.accent, q.accent2, f).gamma_multiply(0.8));
    }
    painter.circle_filled(c, 5.5, q.text);
    painter.add(egui::Shape::convex_polygon(vec![pos2(c.x - 1.6, c.y - 2.6), pos2(c.x + 2.8, c.y), pos2(c.x - 1.6, c.y + 2.6)], q.on(q.text), Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Left alone it comes to rest, and asks for no more frames until something is done.
    #[test]
    fn a_first_screen_left_open_stands_still() {
        let mut c = Canvas::default();
        let mut frames = 0;
        while c.step(1.0 / 30.0, false, None) {
            frames += 1;
            assert!(frames < 300, "still moving after ten seconds");
        }
        assert!(frames > 200, "it moved {frames} frames");
        let rested = c.at;
        assert!(!c.step(1.0 / 30.0, false, None) && c.at == rested);
        assert!(c.step(1.0 / 30.0, true, None) && c.at > rested, "touched, it moves again");
        c.sheen();
        assert!(c.sheen == 0.0 && c.step(0.0, false, None));
    }

    /// The sheet has a colour that can be drawn everywhere, however far along.
    #[test]
    fn the_canvas_is_whole_and_faint() {
        for (at, sheen) in [(0.0, 0.0), (3.0, 0.5), (500.0, 1.0)] {
            let c = Canvas { at, sheen, ..Default::default() };
            let mesh = c.mesh(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0)));
            assert!(mesh.is_valid() && mesh.vertices.iter().all(|v| v.pos.is_finite() && v.color.a() < 110));
            assert!(mesh.vertices.iter().any(|v| v.color.a() > 20), "there is something to see");
        }
    }
}
