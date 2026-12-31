//! The glass of the themes that show something through them (Desktop's picture, Clear's
//! window): how sharp the picture is behind it, how much of the theme's background lies
//! over it, and how the panes on it catch the light.
//!
//! The picture is kept as four copies, each blurred more than the one before and as
//! small as its blur allows (see `BLURS`), and drawn as the two nearest to what is asked
//! laid over each other. So Frost is a matter of two pictures' strengths: nothing is
//! worked out again as it is dragged, and nothing is blurred as a frame is drawn. The
//! first copy is the picture itself, as sharp as `PIXELS` lets it be.

use crate::theme::{self, Palette};
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, Vec2, pos2, vec2};

/// What the listener set of the glass; what is not set is as the theme has it (see
/// `Glass::of`). Kept with the theme's colours, and through a change of theme.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Surface {
    /// How blurred the picture is, 0 (as it is) to `MOST`.
    pub frost: Option<u8>,
    /// How much of the theme's background lies over it, in percent (see `TINT_MOST`).
    pub tint: Option<u8>,
    /// How the panes catch the light: their bevel and the grain, 0 (flat) to `MOST`.
    pub gloss: Option<u8>,
    /// The Readability Guard switched on or off by hand; not set, it is on but over the
    /// listener's own colours (see `ThemeOverrides::own_glass`). Off, panes and accents are
    /// exactly as picked, readable or not.
    pub guard: Option<bool>,
}

pub const MOST: u8 = 100;
/// Never all of it: there would be no picture.
pub const TINT_MOST: u8 = 90;

impl Surface {
    /// As config.json holds it, among the theme's colours: only what is set.
    pub fn write(&self, map: &mut serde_json::Map<String, serde_json::Value>) {
        for (key, value) in [("frost", self.frost), ("tint", self.tint), ("gloss", self.gloss)] {
            if let Some(v) = value {
                map.insert(key.into(), v.into());
            }
        }
        if let Some(on) = self.guard {
            map.insert("guard".into(), on.into());
        }
    }

    /// Read back, whatever is there: a number out of range is brought into it, and what
    /// makes no sense is not set.
    pub fn read(map: &serde_json::Map<String, serde_json::Value>) -> Self {
        let number = |key: &str, most: u8| map.get(key).and_then(|n| n.as_u64()).map(|n| n.min(most as u64) as u8);
        Self { frost: number("frost", MOST), tint: number("tint", TINT_MOST), gloss: number("gloss", MOST), guard: map.get("guard").and_then(|g| g.as_bool()) }
    }
}

/// The glass as it is drawn: every part of it said.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Glass {
    pub frost: u8,
    pub tint: u8,
    pub gloss: u8,
    pub guarded: bool,
}

/// Desktop's own: its picture sharp enough to know, and dimmed as it always was. Its panes
/// are flat: the bevel is there for who asks for it (a look, or Gloss).
pub const DESKTOP: Glass = Glass { frost: 20, tint: 26, gloss: 0, guarded: true };
/// Clear's own, as flat. (Its frost is Windows' to give; its tint is `theme::CLEAR`'s, 64
/// of 255.)
pub const CLEAR: Glass = Glass { frost: 0, tint: 25, gloss: 0, guarded: true };
/// Any other theme: its panes are plain. (The tint is only what a picture would have.)
pub const NONE: Glass = Glass { frost: 0, tint: DESKTOP.tint, gloss: 0, guarded: true };

impl Glass {
    /// `set` over the theme's `own`.
    pub fn of(own: Glass, set: &Surface) -> Self {
        Self { frost: set.frost.unwrap_or(own.frost).min(MOST), tint: set.tint.unwrap_or(own.tint).min(TINT_MOST), gloss: set.gloss.unwrap_or(own.gloss).min(MOST), guarded: set.guard.unwrap_or(own.guarded) }
    }
}

/// The looks to start from: a name, what it is like, and its three sliders. (The guard is
/// the listener's own say: a look leaves it as it is.)
pub const PRESETS: [(&str, &str, [u8; 3]); 4] = [
    ("Crystal", "The picture as sharp as it is, under polished panes", [0, 16, 80]),
    ("Frosted", "Softly blurred, as noobify's glass used to be", [66, 26, 45]),
    ("Smoked", "Dark glass: the picture deep behind it", [38, 62, 30]),
    ("Velvet", "Only the picture's colors, on matte panes", [100, 38, 0]),
];

/// The look `glass` is, if it is one of `PRESETS`. Without a picture of noobify's own to
/// blur (Clear), its frost says nothing.
pub fn preset(glass: &Glass, frosts: bool) -> Option<usize> {
    PRESETS.iter().position(|(_, _, [frost, tint, gloss])| (!frosts || *frost == glass.frost) && (*tint, *gloss) == (glass.tint, glass.gloss))
}

// ---- The picture, in four copies

/// The blur of each copy, as a part of the picture's width (the third is what Desktop's
/// picture always had: 5 px of 480), and how many times narrower than the first it is
/// kept: each still has over 3 px of blur to a pixel, so its pixels don't show.
const BLURS: [(f32, u32); 4] = [(0.0, 1), (0.0035, 2), (0.0104, 4), (0.026, 8)];
/// Where Frost is wholly one copy.
const STOPS: [u8; 4] = [0, 33, 66, 100];

/// The most pixels the sharp copy has. With its mip chain and the three others that is
/// `memory` of it: under 30 MB on the graphics card. (2560 x 1440 is whole; 4K is kept
/// at 2764 x 1555.)
const PIXELS: f32 = 4_300_000.0;
/// The most on a side: every graphics card noobify runs on takes this.
const SIDE: f32 = 4096.0;

/// The size the sharp copy of a `w` by `h` picture is kept at.
fn kept(w: u32, h: u32) -> (u32, u32) {
    let (fw, fh) = (w.max(1) as f32, h.max(1) as f32);
    let k = (PIXELS / (fw * fh)).sqrt().min(SIDE / fw.max(fh)).min(1.0);
    (((fw * k) as u32).max(1), ((fh * k) as u32).max(1))
}

/// The bytes the copies of a `w` by `h` picture take on the graphics card.
#[cfg(test)]
fn memory(w: u32, h: u32) -> u64 {
    let (w, h) = kept(w, h);
    let of = |by: u32| (w / by).max(1) as u64 * (h / by).max(1) as u64 * 4;
    // (The sharp one's mip chain is a third again.)
    of(1) + of(1).div_ceil(3) + BLURS[1..].iter().map(|b| of(b.1)).sum::<u64>()
}

/// What words can lie over: a picture's average, and its darkest and brightest parts.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tones {
    pub all: Color32,
    pub dark: Color32,
    pub bright: Color32,
}

impl Tones {
    pub fn of(img: &ColorImage) -> Option<Self> {
        let (dark, bright) = theme::extremes(img)?;
        Some(Self { all: theme::average(img)?, dark, bright })
    }

    /// Part way (`k`) from these to `to`, each as they are laid over each other.
    fn mix(self, to: Self, k: f32) -> Self {
        let f = |a: Color32, b: Color32| {
            let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
            Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
        };
        Self { all: f(self.all, to.all), dark: f(self.dark, to.dark), bright: f(self.bright, to.bright) }
    }
}

/// The copies of a picture, from the sharpest.
pub struct Copies {
    pub levels: Vec<ColorImage>,
    pub tones: [Tones; 4],
}

impl Copies {
    /// Slow-ish (a tenth of a second or two): off the UI thread.
    pub fn of(img: &image::RgbImage) -> Option<Self> {
        let (w, h) = kept(img.width(), img.height());
        let sharp = if (w, h) == img.dimensions() { None } else { Some(image::imageops::thumbnail(img, w, h)) };
        let sharp = sharp.as_ref().unwrap_or(img);
        let read = |i: &image::RgbImage| ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw());
        let (mut levels, mut tones) = (vec![read(sharp)], Vec::with_capacity(4));
        // (A word lies over a patch, not a pixel: the sharp copy is measured in patches of
        // four by four, or one bright star in a night sky would make every pane solid.)
        let patches = |i: &image::RgbImage| Tones::of(&read(&image::imageops::thumbnail(i, (w / 4).max(1), (h / 4).max(1))));
        tones.push(patches(sharp)?);
        for (blur, by) in &BLURS[1..] {
            let small = image::imageops::thumbnail(sharp, (w / by).max(1), (h / by).max(1));
            let sigma = blur * w as f32 / *by as f32;
            let soft = if sigma > 0.3 { image::imageops::blur(&small, sigma) } else { small };
            tones.push(patches(&soft)?);
            levels.push(read(&soft));
        }
        Some(Self { levels, tones: tones.try_into().ok()? })
    }
}

/// The two copies Frost lies between, and how far from the first to the second.
pub(crate) fn between(frost: f32) -> (usize, usize, f32) {
    let at = (1..STOPS.len() - 1).find(|i| frost < STOPS[*i] as f32).unwrap_or(STOPS.len() - 1);
    let (a, b) = (STOPS[at - 1] as f32, STOPS[at] as f32);
    (at - 1, at, ((frost - a) / (b - a)).clamp(0.0, 1.0))
}

/// How blurred Frost makes a picture, as a part of its width: for the moving wallpaper,
/// which ffmpeg blurs (see `wallpaper`).
pub fn blur_at(frost: u8) -> f32 {
    let (a, b, k) = between(frost as f32);
    BLURS[a].0 + (BLURS[b].0 - BLURS[a].0) * k
}

/// The furthest the grain moves what it lies on, at full gloss (of 255).
const GRAIN: f32 = 7.0;

/// The tones of a picture as it is drawn: at `glass`'s frost, under its tint in `bg` and
/// its grain, so what is measured is what is behind the words.
pub fn tones(copies: &[Tones; 4], glass: &Glass, bg: Color32) -> Tones {
    let (a, b, k) = between(glass.frost as f32);
    let under = Tones { all: bg, dark: bg, bright: bg };
    let mut t = copies[a].mix(copies[b], k).mix(under, glass.tint as f32 / 100.0);
    let grain = grain_at(glass.gloss).ceil() as u8;
    let by = |c: Color32, f: fn(u8, u8) -> u8| Color32::from_rgb(f(c.r(), grain), f(c.g(), grain), f(c.b(), grain));
    (t.dark, t.bright) = (by(t.dark, u8::saturating_sub), by(t.bright, u8::saturating_add));
    t
}

// ---- Drawn

/// A theme's backdrop on the graphics card.
#[derive(Clone)]
pub struct Shown {
    /// Which picture this is (see `theme::Picture`); 0 for a theme's own glow.
    pub id: u64,
    /// What a theme's own glow was made of: the same again is the picture there already.
    pub glow: Option<theme::GlowKey>,
    /// The listener's own picture, framed as they framed it (see `own_wallpaper`).
    pub own: bool,
    /// Its copies; one alone for a glow, or a moving wallpaper's.
    pub levels: Vec<TextureHandle>,
    pub glass: Glass,
    /// What the tint is of.
    pub bg: Color32,
}

/// How the sharp copy is drawn smaller than it is (a 4K picture in a small window)
/// without shimmering.
pub const SHARP: egui::TextureOptions = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };

/// How solid each of `parts` is drawn, one over the other in their order, for each to
/// make up its part of what comes out (and what was there, the rest).
fn strengths<const N: usize>(parts: [f32; N]) -> [f32; N] {
    let mut out = [0.0; N];
    let mut over = 0.0;
    for i in (0..N).rev() {
        let left: f32 = 1.0 - over;
        out[i] = if left > 1e-4 { (parts[i] / left).clamp(0.0, 1.0) } else { 0.0 };
        over += parts[i];
    }
    out
}

/// Draws `shown` over `area`, `k` of itself, each copy cut to `uv`.
pub fn paint(ui: &egui::Ui, area: Rect, shown: &Shown, uv: impl Fn(Vec2) -> Rect, k: f32) {
    let painter = ui.painter();
    let (first, last) = match shown.levels.as_slice() {
        [first, .., last] => (first, last),
        [only] => (only, only),
        [] => return,
    };
    let white = |a: f32| Color32::WHITE.gamma_multiply(a);
    if shown.id == 0 {
        painter.image(first.id(), area, uv(first.size_vec2()), white(k));
        return;
    }
    // (A look picked glides there; a slider is followed as it goes.)
    let ease = |what: &str, to: u8| ui.ctx().animate_value_with_time(egui::Id::NULL.with(("glass", what, shown.id)), to as f32, theme::secs(0.18));
    let (a, b, w) = between(ease("frost", shown.glass.frost));
    // (One copy alone, of a moving wallpaper, is blurred as it is made.)
    let w = if shown.levels.len() == 1 { 0.0 } else { w };
    let tint = ease("tint", shown.glass.tint) / 100.0;
    let (sharp, soft) = (shown.levels.get(a).unwrap_or(first), shown.levels.get(b).unwrap_or(last));
    let [x, y, z] = strengths([k * (1.0 - tint) * (1.0 - w), k * (1.0 - tint) * w, k * tint]);
    for (tex, strength) in [(sharp, x), (soft, y)] {
        if strength > 0.0 {
            painter.image(tex.id(), area, uv(tex.size_vec2()), white(strength));
        }
    }
    if z > 0.0 {
        painter.rect_filled(area, 0.0, shown.bg.gamma_multiply(z));
    }
}

/// Which part of a picture `size` big is drawn over an area `into` big, filling it (never
/// squashed), `zoom` times closer and as near to `focal` as leaves no edge bare.
///
/// Whatever it is given: a side of nothing (a window being put away) counts as one, and
/// a zoom or a focal point that is no number as none asked for.
pub fn view(size: Vec2, into: Vec2, zoom: f32, focal: [f32; 2]) -> Rect {
    let number = |v: f32, or: f32| if v.is_finite() { v } else { or };
    let shape = |v: Vec2| number(v.x, 1.0).max(1.0) / number(v.y, 1.0).max(1.0);
    let (pa, wa) = (shape(size), shape(into));
    let (w, h) = if pa > wa { (wa / pa, 1.0) } else { (1.0, pa / wa) };
    let part = vec2(w, h) / number(zoom, 1.0).max(1.0);
    let at = |f: f32, part: f32| number(f, 0.5).clamp(part / 2.0, 1.0 - part / 2.0);
    Rect::from_center_size(pos2(at(focal[0], part.x), at(focal[1], part.y)), part)
}

/// The part of the monitor at `monitor` that a window at `window` is over, each way from
/// 0 to 1. One partly off it (dragged past an edge, or halfway to the next monitor) has
/// the nearest part that is wholly on it: past the picture's edge there is nothing but
/// its last row of pixels, drawn out. One larger than it has as much as there is, its
/// shape kept.
pub fn spot(window: Rect, monitor: Rect) -> Rect {
    let whole = vec2(monitor.width().max(1.0), monitor.height().max(1.0));
    let part = window.size().max(Vec2::ZERO) / whole;
    let part = part / part.max_elem().max(1.0);
    let at = |from: f32, part: f32| from.clamp(0.0, 1.0 - part);
    let from = (window.min - monitor.min) / whole;
    Rect::from_min_size(pos2(at(from.x, part.x), at(from.y, part.y)), part)
}

/// The part of `screen` (what of the picture fills the monitor, see `view`) that is
/// behind a window at `window`, on the monitor at `monitor`.
pub fn behind(screen: Rect, window: Rect, monitor: Rect) -> Rect {
    let at = spot(window, monitor);
    Rect::from_min_max(screen.min + at.min.to_vec2() * screen.size(), screen.min + at.max.to_vec2() * screen.size())
}

// ---- The grain and the bevel

const GRAIN_SIDE: usize = 64;

/// How far the grain moves what it lies on at `gloss`, at most (of 255). Never none over
/// a picture: it is also what breaks up the steps a soft gradient has in 8 bits.
fn grain_at(gloss: u8) -> f32 {
    1.5 + (GRAIN - 1.5) * gloss as f32 / MOST as f32
}

/// The grain: 64 by 64, white and black specks of every strength, the same each time and
/// joining itself on every side. Fine alone: each speck less what is around it, so tiled
/// over a window it has no pattern to see.
fn grain() -> ColorImage {
    const N: usize = GRAIN_SIDE;
    let noise: Vec<f32> = (0..N * N)
        .map(|i| {
            let mut z = (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        })
        .collect();
    let at = |x: usize, y: usize| noise[(y % N) * N + x % N];
    let mut fine: Vec<f32> = Vec::with_capacity(N * N);
    for y in 0..N {
        for x in 0..N {
            let around: f32 = [(1, 0), (N - 1, 0), (0, 1), (0, N - 1)].iter().map(|(dx, dy)| at(x + dx, y + dy)).sum::<f32>() / 4.0;
            fine.push(at(x, y) - around);
        }
    }
    let mean = fine.iter().sum::<f32>() / fine.len() as f32;
    let most = fine.iter().map(|v| (v - mean).abs()).fold(0.0, f32::max).max(1e-6);
    let speck = |v: &f32| {
        let v = (v - mean) / most;
        let a = (v.abs() * 255.0).round() as u8;
        if v > 0.0 { Color32::from_white_alpha(a) } else { Color32::from_black_alpha(a) }
    };
    ColorImage::new([N, N], fine.iter().map(speck).collect())
}

/// Lays the grain over `area`, a speck to a pixel of the screen whatever its scale.
pub fn paint_grain(ui: &egui::Ui, area: Rect, gloss: u8) {
    const TILED: egui::TextureOptions = egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::NEAREST };
    let id = egui::Id::NULL.with("glass grain");
    // (Made outside the context's lock: loading a picture takes it too.)
    let kept = ui.ctx().data(|d| d.get_temp::<TextureHandle>(id));
    let tex = kept.unwrap_or_else(|| {
        let made = ui.ctx().load_texture("glass grain", grain(), TILED);
        ui.ctx().data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    let tiles = area.size() * ui.pixels_per_point() / GRAIN_SIDE as f32;
    ui.painter().image(tex.id(), area, Rect::from_min_size(egui::Pos2::ZERO, tiles), Color32::WHITE.gamma_multiply(grain_at(gloss) / 255.0));
}

/// How far in from a pane's edge its sheen reaches. Words start `views::tile`'s 12 points
/// in, so none is ever over it and the Readability Guard has nothing to weigh; the bars'
/// controls stand 10 from their edges.
const SHEEN: f32 = 10.0;

/// How far in the light has all but gone, and how much of it is left there: it falls
/// quickly from the edge, then slowly, as light does in glass. (Falling evenly, it was a
/// milky band along the top of every dark pane.)
const SHEEN_KNEE: (f32, f32) = (3.0, 0.22);

/// The light a pane's edge catches, strongest along the top and gone `SHEEN` points in.
fn sheen(rect: Rect, light: Color32) -> egui::Mesh {
    let mut edge = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut edge, egui::epaint::RoundedRect::new(rect, egui::epaint::CornerRadiusF32::same((f32::from(crate::feel::radius()) - 1.0).max(0.0))));
    let half = rect.width().min(rect.height()).max(0.0) / 2.0;
    let (knee, inner) = (rect.shrink(SHEEN_KNEE.0.min(half)), rect.shrink(SHEEN.min(half)));
    let mut mesh = egui::Mesh::default();
    let n = edge.len() as u32;
    for (i, at) in edge.iter().enumerate() {
        // (Down the sides it falls to a third, which the bottom has.)
        let down = ((at.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        let lit = light.gamma_multiply(1.0 - 0.67 * down.sqrt());
        mesh.colored_vertex(*at, lit);
        mesh.colored_vertex(knee.clamp(*at), lit.gamma_multiply(SHEEN_KNEE.1));
        mesh.colored_vertex(inner.clamp(*at), Color32::TRANSPARENT);
        let (a, b) = (i as u32 * 3, (i as u32 + 1) % n * 3);
        for ring in 0..2 {
            mesh.add_triangle(a + ring, b + ring, a + ring + 1);
            mesh.add_triangle(b + ring, b + ring + 1, a + ring + 1);
        }
    }
    mesh
}

/// The bevel of a pane whose outer edge is `rect`, on the inside of that edge: a sheen,
/// and one pixel of light along the top, running down the sides into a little shade
/// along the bottom. The higher the gloss the brighter, from none at 0.
pub fn paint_bevel(ui: &egui::Ui, rect: Rect, p: &Palette, gloss: u8) {
    // (A pane still opening may be next to nothing: it has no inside to light.)
    if gloss == 0 || rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let px = 1.0 / ui.pixels_per_point();
    let inside = rect.shrink(1.0 + px / 2.0);
    let k = polish(gloss);
    let (light, shade) = bevel_of(p, k);
    let painter = ui.ctx().layer_painter(ui.layer_id());
    painter.add(sheen(rect.shrink(1.0), Color32::WHITE.gamma_multiply(sheen_light(p) * k)));
    let mut path = Vec::new();
    let rounded = egui::epaint::RoundedRect::new(inside, egui::epaint::CornerRadiusF32::same((f32::from(crate::feel::radius()) - 1.0).max(0.0)));
    egui::epaint::tessellator::path::rounded_rectangle(&mut path, rounded);
    // (Coloured at its corners: down each side the one runs into the other.)
    let middle = inside.center().y;
    let stroke = egui::epaint::PathStroke::new_uv(px, move |_, at| if at.y < middle { light } else { shade });
    painter.add(egui::epaint::PathShape { points: path, closed: true, fill: Color32::TRANSPARENT, stroke });
}

/// How much of the light `gloss` gives, 0 to 1: slowly at first, as light is seen, so
/// every step of the slider is one to the eye.
fn polish(gloss: u8) -> f32 {
    (gloss as f32 / MOST as f32).powf(1.4)
}

/// The sheen at its strongest, at full gloss, as an opacity: far less on a dark pane,
/// where a little white goes a long way.
fn sheen_light(p: &Palette) -> f32 {
    if p.light() { 0.30 } else { 0.13 }
}

/// The bevel's light and its shade at `k` of full gloss.
fn bevel_of(p: &Palette, k: f32) -> (Color32, Color32) {
    let (light, shade) = if p.light() { (0.95, 0.25) } else { (0.42, 0.45) };
    (Color32::WHITE.gamma_multiply(light * k), Color32::BLACK.gamma_multiply(shade * k))
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod tests;
