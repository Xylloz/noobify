//! What was painted, fading out towards an edge: its own transparency, vertex by vertex,
//! not a veil of the tile's colour over it (which shows as a dark box on glass or on a row
//! that is lit).

use crate::barviz::Over;
use eframe::egui::epaint::{Mesh, TessellationOptions, Tessellator, TextShape, Vertex};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{Color32, Rect, Shape, Ui, lerp};
use std::sync::Arc;

/// Something with a place that can be cut in two between two of its corners.
pub trait Corner: Copy {
    fn between(a: &Self, b: &Self, t: f32) -> Self;
}

impl Corner for Vertex {
    fn between(a: &Self, b: &Self, t: f32) -> Self {
        let f = |a: u8, b: u8| lerp(a as f32..=b as f32, t).round() as u8;
        let c = [0, 1, 2, 3].map(|i| f(a.color[i], b.color[i]));
        Vertex { pos: a.pos.lerp(b.pos, t), uv: a.uv.lerp(b.uv, t), color: Color32::from_rgba_premultiplied(c[0], c[1], c[2], c[3]) }
    }
}

/// Cuts every triangle that lies on both sides of `at` (by `place`) along it, so what is
/// straight on either side of there can be drawn exactly.
pub fn cut<V: Corner>(corners: &mut Vec<V>, triangles: &mut Vec<u32>, place: impl Fn(&V) -> f32, at: f32) {
    let side = |v: &V| { let d = place(v) - at; if d.abs() < 1e-3 { 0i8 } else if d < 0.0 { -1 } else { 1 } };
    let whole = triangles.len() / 3 * 3;
    for n in (0..whole).step_by(3) {
        let t = [triangles[n], triangles[n + 1], triangles[n + 2]];
        let s = t.map(|i| side(&corners[i as usize]));
        if !(s.contains(&1) && s.contains(&-1)) {
            continue;
        }
        // The corner that is alone on its side first.
        let alone = (0..3).find(|i| s[*i] != 0 && s[(i + 1) % 3] != s[*i] && s[(i + 2) % 3] != s[*i]).unwrap_or(0);
        let [a, b, c] = [t[alone], t[(alone + 1) % 3], t[(alone + 2) % 3]];
        let mut on = |to: u32| {
            let (p, q) = (corners[a as usize], corners[to as usize]);
            let (from, to) = (place(&p), place(&q));
            corners.push(V::between(&p, &q, ((at - from) / (to - from)).clamp(0.0, 1.0)));
            corners.len() as u32 - 1
        };
        let (ab, ac) = (on(b), on(c));
        triangles[n..n + 3].copy_from_slice(&[a, ab, ac]);
        triangles.extend([ab, b, c, ab, c, ac]);
    }
}

/// Where what is painted fades: gone at `gone` and beyond, whole from `whole` on, evenly
/// between; across, or up and down. `least`: how much of it is left at `gone`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub across: bool,
    pub gone: f32,
    pub whole: f32,
    pub least: f32,
}

impl Fade {
    fn left(&self, at: f32) -> f32 {
        let k = ((at - self.gone) / (self.whole - self.gone)).clamp(0.0, 1.0);
        self.least + (1.0 - self.least) * k
    }

    fn on(&self, r: Rect) -> [f32; 2] {
        if self.across { [r.left(), r.right()] } else { [r.top(), r.bottom()] }
    }

    /// Nothing of `r` is faded.
    fn spares(&self, r: Rect) -> bool {
        self.gone == self.whole || self.least >= 1.0 || self.on(r).into_iter().all(|at| self.left(at) >= 1.0)
    }

    pub fn shape(&self, shape: &mut Shape, pixels: f32) {
        match shape {
            Shape::Noop | Shape::Callback(_) => return,
            Shape::Vec(all) => return all.iter_mut().for_each(|s| self.shape(s, pixels)),
            _ => {}
        }
        if self.spares(shape.visual_bounding_rect()) {
            return;
        }
        match shape {
            Shape::Text(text) => self.text(text),
            other => {
                let mut mesh = Mesh::default();
                let options = TessellationOptions { prerasterized_discs: false, coarse_tessellation_culling: false, ..Default::default() };
                Tessellator::new(pixels, options, [1, 1], Vec::new()).tessellate_shape(std::mem::replace(other, Shape::Noop), &mut mesh);
                let place = |v: &Vertex| if self.across { v.pos.x } else { v.pos.y };
                for at in [self.gone, self.whole] {
                    cut(&mut mesh.vertices, &mut mesh.indices, place, at);
                }
                for v in &mut mesh.vertices {
                    v.color = v.color.gamma_multiply(self.left(place(v)));
                }
                *other = Shape::mesh(mesh);
            }
        }
    }

    /// Each letter's corners by where they are: a letter is far narrower than the fade.
    pub fn text(&self, text: &mut TextShape) {
        let (pos, over, fallback, k) = (text.pos, text.override_text_color.take(), text.fallback_color, std::mem::replace(&mut text.opacity_factor, 1.0));
        for row in &mut Arc::make_mut(&mut text.galley).rows {
            let at = pos + row.pos.to_vec2();
            let visuals = &mut Arc::make_mut(&mut row.row).visuals;
            for (i, v) in visuals.mesh.vertices.iter_mut().enumerate() {
                let own = match over {
                    Some(c) if visuals.glyph_vertex_range.contains(&i) => c,
                    _ if v.color == Color32::PLACEHOLDER => fallback,
                    _ => v.color,
                };
                let left = self.left(if self.across { at.x + v.pos.x } else { at.y + v.pos.y });
                v.color = own.gamma_multiply(k * left);
            }
        }
    }
}

/// What `ui` paints from here on (see `fade`).
pub fn from(ui: &Ui) -> ShapeIdx {
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx())
}

/// Fades everything painted on `ui`'s layer since `from`.
pub fn fade(ui: &Ui, from: ShapeIdx, fade: Fade) {
    fade_before(ui, from, f32::INFINITY, fade);
}

/// As `fade`, all but what is wholly right of `right`: a list and not its scrollbar.
pub fn fade_before(ui: &Ui, from: ShapeIdx, right: f32, fade: Fade) {
    if fade.least >= 1.0 || fade.gone == fade.whole {
        return;
    }
    let pixels = ui.pixels_per_point();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        for n in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(n), |s| if right == f32::INFINITY || s.shape.visual_bounding_rect().left() < right { fade.shape(&mut s.shape, pixels) });
        }
    });
}

/// Where everything written on `ui`'s layer since `from` is, as much of each as is seen, and
/// whether it is in `strongest`: letters, icons and thin marks, and the plates nothing shows
/// through or a button is; not wider plates, nor what lies on a solid one.
pub fn written(ui: &Ui, from: ShapeIdx, strongest: Color32, to: &mut Vec<Over>) {
    /// From here on a mark is a plate (points).
    const PLATE: f32 = 12.0;
    /// No button is wider than this.
    const BUTTON: f32 = 220.0;
    to.clear();
    let mut hidden: [Rect; 8] = [Rect::NOTHING; 8];
    let mut n = 0;
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        for at in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(at), |s| {
                let place = s.shape.visual_bounding_rect().intersect(s.clip_rect);
                if !place.is_positive() || hidden.iter().any(|h| h.contains_rect(place)) {
                    return;
                }
                let plate = place.width() > PLATE && place.height() > PLATE;
                let (fill, picture) = match &s.shape {
                    Shape::Rect(r) => (r.fill, r.brush.is_some()),
                    Shape::Circle(c) => (c.fill, false),
                    Shape::Mesh(m) => (Color32::TRANSPARENT, m.texture_id != Default::default()),
                    _ => (Color32::TRANSPARENT, false),
                };
                if plate && (picture || fill.is_opaque()) {
                    // (A solid button or picture: nothing on it has to read over what is under
                    // it, but that goes on past both its sides as if it were not there.)
                    to.push(Over { place, strong: false });
                    hidden[n % hidden.len()] = place;
                    n += 1;
                } else if plate && matches!(s.shape, Shape::Rect(_) | Shape::Circle(_)) {
                    // (A button's own glass, whose words are on it: as one with them.)
                    if place.width() < BUTTON && (fill.a() > 0 || matches!(&s.shape, Shape::Rect(r) if r.stroke.color.a() > 0)) {
                        to.push(Over { place, strong: false });
                    }
                } else {
                    let strong = matches!(&s.shape, Shape::Text(t) if t.opacity_factor >= 1.0 && t.override_text_color.or(t.galley.job.sections.first().map(|s| s.format.color)).map(|c| if c == Color32::PLACEHOLDER { t.fallback_color } else { c }) == Some(strongest));
                    to.push(Over { place, strong });
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, FontId, pos2, vec2};

    fn of(mesh: &Mesh) -> f32 {
        mesh.indices.chunks(3).map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos);
            ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
        }).sum()
    }

    /// A cover half in the fade: as large as it was, whole outside the fade, and evenly less
    /// of it through it, wherever its corners are.
    #[test]
    fn a_shape_fades_evenly_and_keeps_its_size() {
        let art = Rect::from_min_size(pos2(10.0, 100.0), vec2(44.0, 44.0));
        let fade = Fade { across: false, gone: 140.0, whole: 112.0, least: 0.0 };
        let mut shape = Shape::rect_filled(art, 8.0, Color32::from_rgb(200, 100, 50));
        fade.shape(&mut shape, 1.0);
        let Shape::Mesh(mesh) = &shape else { panic!("{shape:?}") };
        let mut plain = Mesh::default();
        Tessellator::new(1.0, Default::default(), [1, 1], Vec::new()).tessellate_shape(Shape::rect_filled(art, 8.0, Color32::from_rgb(200, 100, 50)), &mut plain);
        assert!((of(mesh) - of(&plain)).abs() < 0.5, "{} {}", of(mesh), of(&plain));
        for v in &mesh.vertices {
            let k = ((140.0 - v.pos.y) / 28.0).clamp(0.0, 1.0);
            assert!(v.color.a() as f32 <= 255.0 * k + 1.0, "{v:?}");
        }
        for t in mesh.indices.chunks(3) {
            let ys = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].pos.y);
            let (low, high) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
            assert!([112.0, 140.0].iter().all(|at| !(low < at - 0.01 && high > at + 0.01)), "cut where it bends: {ys:?}");
        }
        // One clear of it is left as it is.
        let mut clear = Shape::rect_filled(Rect::from_min_size(pos2(10.0, 40.0), vec2(44.0, 44.0)), 8.0, Color32::WHITE);
        fade.shape(&mut clear, 1.0);
        assert!(matches!(clear, Shape::Rect(_)));
    }

    #[test]
    fn letters_fade_across_and_stay_where_they_are() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let galley = ui.painter().layout_no_wrap("a long line of words".into(), FontId::proportional(14.0), Color32::PLACEHOLDER);
            let width = galley.size().x;
            let was: Vec<_> = galley.rows[0].visuals.mesh.vertices.iter().map(|v| v.pos).collect();
            let mut text = TextShape::new(pos2(5.0, 5.0), galley, Color32::from_rgb(250, 250, 250));
            Fade { across: true, gone: 5.0 + width / 2.0, whole: 5.0 + width / 2.0 - 22.0, least: 0.0 }.text(&mut text);
            for (v, was) in text.galley.rows[0].visuals.mesh.vertices.iter().zip(was) {
                assert_eq!(v.pos, was);
                let k = ((width / 2.0 - v.pos.x) / 22.0).clamp(0.0, 1.0);
                assert!((v.color.a() as f32 - 255.0 * k).abs() <= 2.0, "{v:?} {k}");
            }
        });
        out.textures_delta.clear();
    }
}
