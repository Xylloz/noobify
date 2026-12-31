//! The visualisers made for a strip some twenty times as wide as it is high: the player
//! bar's. Whoever has such a strip keeps a `BarViz` of its own and draws it with
//! `BarViz::shape`: where, which, on what (`Look`), and what is heard (`Audio`).
//!
//! Each look has the whole strip, from one end to the other, whatever stands over it. What
//! has to read there does by how solid the look is, not by how high: along what is written, all
//! the way up and down, it is drawn in the same hue, a little deeper (on paper, paler) and only
//! as solid as leaves what is written there at 4.5:1 on it (`Look`); past its ends it softly
//! becomes what it is (`Cushion`). So there is no patch round any one word. Every look is made
//! of layers that cover a place once each, so no pile of them adds up to more.
//!
//! A quiet verse is low, but never nothing: the quieter it is the more every look is lifted
//! off its foot and the more solid it is (`calm`), and at full loudness not at all.
//!
//! Wave and Bars are drawn from the spectrum as it is, as they always were; what moves in
//! the others rises in 18 ms and falls in 160, over one gently bent curve (`knee`).

use crate::ear::{BANDS, Heard, between, follow, level, moment};
use crate::flow::Tint;
use crate::scenes;
use crate::theme::{TEXT_CONTRAST, luminance};
use eframe::egui::epaint::{Mesh, Vertex, WHITE_UV};
use eframe::egui::{self, Color32, Pos2, Rect, Shape, pos2, vec2};

/// The looks, as they are named to the listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarVizKind {
    /// Whichever goes with the background visualiser.
    Match,
    Wave,
    Bars,
    LiquidHorizon,
    Pulse,
    VuMatrix,
    Off,
}

use BarVizKind::*;

impl BarVizKind {
    /// In the order they are offered, each with its name and its number in
    /// `Config::bar_viz` (1 to 3 as they were before there were more).
    pub const ALL: [(BarVizKind, &'static str, u8); 7] =
        [(Match, "Match", 4), (Wave, "Wave", 1), (Bars, "Bars", 2), (LiquidHorizon, "Liquid Horizon", 5), (Pulse, "Pulse", 7), (VuMatrix, "VU Matrix", 8), (Off, "Off", 3)];

    /// A saved number. One from a later version draws nothing, and is kept as it is; 6 was
    /// a look of its own once, and is Wave.
    pub fn saved(n: u8) -> Self {
        if n == 6 {
            return Wave;
        }
        Self::ALL.iter().find(|k| k.2 == n).map_or(Off, |k| k.0)
    }

    #[cfg(test)]
    pub fn number(self) -> u8 {
        Self::ALL.iter().find(|k| k.0 == self).map_or(3, |k| k.2)
    }

    /// What is drawn beside the background visualiser `look` (`Config::viz_style`): itself,
    /// or what goes with it.
    pub fn beside(self, look: u8) -> Self {
        match (self, look) {
            (Match, scenes::HORIZON) => LiquidHorizon,
            (Match, scenes::CLASSIC) => Bars,
            (Match, scenes::STAGE) => VuMatrix,
            (Match, _) => Wave,
            (own, _) => own,
        }
    }
}

/// What is heard this frame.
pub struct Audio<'a> {
    /// Now (seconds).
    pub now: f64,
    /// The spectrum, bass first, 0 to 1.
    pub bars: &'a [f32],
    /// The kick, 1 as it lands down to 0.
    pub beat: f32,
    pub heard: &'a Heard,
    /// The sound itself, left and right, the oldest first (see `ear::Ear::trace`).
    pub trace: (&'a [f32], &'a [f32]),
    /// Motion reduced: nothing drifts or flares.
    pub still: bool,
}

/// Where along the foot of `bar`, a player's bar however high, its visualiser is.
pub fn strip(bar: Rect) -> Rect {
    bar.with_min_y(bar.top() + bar.height() * 0.35)
}

/// The bar's quiet words and buttons while a look is behind them: nearer the theme's words than
/// they are on a bare tile, so far more of the look can stay there.
pub fn quiet_ink(p: &crate::theme::Palette) -> Color32 {
    p.dim.lerp_to_gamma(p.text, 0.65)
}

/// How many places along the colours, middle to ends, what they may be is reckoned at.
const STEPS: usize = 8;
/// The highlight's share in the brightest marks.
const HOT: f32 = 0.35;
/// How solid the strongest marks are.
const SOLID: f32 = 0.8;

/// Something that has to read over the strip, and whether it is in the strongest ink there is
/// (the theme's own text) or may be in any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Over {
    pub place: Rect,
    pub strong: bool,
}

/// What it is drawn on, and in.
#[derive(Clone, Copy)]
pub struct Look {
    pub tint: Tint,
    /// Each of its colours, from its middle to its ends, as they are and towards the
    /// highlight; and what stands in for them under any ink, and under the strongest.
    inks: [[Ink; STEPS + 1]; 3],
    /// Lit up, however loud: what is under it is light here and dark there, where only what is
    /// solid is seen all along; or it is asked for (`lit`).
    lit: bool,
}

/// One of the look's colours, and for each kind of ink over it (any, the strongest): how
/// solid it may be there, and what it is where it is meant to be more.
#[derive(Clone, Copy)]
struct Ink {
    color: [f32; 3],
    most: [f32; 2],
    instead: [([f32; 3], f32); 2],
}

impl Look {
    /// `grounds`: all that may be under the strip; `inks`: all that is written over it, the
    /// strongest first.
    pub fn new(tint: Tint, grounds: &[Color32], inks: &[Color32]) -> Self {
        // (Each ground once: an opaque theme's are all one, and this is reckoned in every
        // frame while the colours turn.)
        let mut once = grounds.to_vec();
        once.sort_unstable_by_key(|g| g.to_array());
        once.dedup();
        let grounds = &once[..];
        let (strongest, rest) = inks.split_at(inks.len().min(1));
        let most = |color: Color32| { let least = budget(color, grounds, strongest); [least.min(budget(color, grounds, rest)), least] };
        let light = grounds.iter().any(|g| strongest.iter().any(|i| luminance(*i) > luminance(*g)));
        let of = |color: Color32| {
            // (No deeper than it takes to be there as solid as it is anywhere else.)
            let soft = same_hue(color, light);
            let instead = |inks: &[Color32]| {
                let reads = |k: f32| { let c = color.lerp_to_gamma(soft, k); grounds.iter().all(|g| inks.iter().all(|i| reads(c, SOLID, *g, *i))) };
                let (mut close, mut far) = (0.0, 1.0);
                for _ in 0..5 {
                    let k = (close + far) / 2.0;
                    if reads(k) { far = k } else { close = k }
                }
                let c = color.lerp_to_gamma(soft, far);
                (parts(c), budget(c, grounds, inks))
            };
            Ink { color: parts(color), most: most(color), instead: [instead(inks), instead(strongest)] }
        };
        let (dark, bright) = grounds.iter().map(|g| luminance(*g)).fold((1.0f32, 0.0f32), |(a, b), l| (a.min(l), b.max(l)));
        let at = |i: usize| tint.color(i as f32 / STEPS as f32);
        let [plain, hot]: [[Ink; STEPS + 1]; 2] = [0.0, HOT].map(|k| std::array::from_fn(|i| of(tint.toward_glint(at(i), k))));
        // (All but white, the lightest has next to no hue of its own to keep: the plain one's.)
        let lightest = std::array::from_fn(|i| {
            let color = tint.toward_glint(at(i), LIGHTEST);
            Ink { color: parts(color), most: most(color), ..plain[i] }
        });
        Self { tint, inks: [plain, hot, lightest], lit: bright + 0.05 > 1.3 * (dark + 0.05) }
    }

    /// It, lit up too while `on`.
    pub fn lit(self, on: bool) -> Self {
        Self { lit: self.lit || on, ..self }
    }

    /// The colour `k` of the way from its middle to its ends (what stands in for it is that
    /// of the place beside it that may be least).
    fn ink(&self, which: usize, k: f32) -> Ink {
        let of = &self.inks[which];
        let at = k.clamp(0.0, 1.0) * STEPS as f32;
        let i = (at as usize).min(STEPS - 1);
        let (a, b) = (&of[i], &of[i + 1]);
        Ink {
            color: std::array::from_fn(|n| a.color[n] + (b.color[n] - a.color[n]) * (at - i as f32)),
            most: [0, 1].map(|n| a.most[n].min(b.most[n])),
            instead: [0, 1].map(|n| if a.instead[n].1 <= b.instead[n].1 { a.instead[n] } else { b.instead[n] }),
        }
    }

    fn plain(&self, k: f32) -> Ink {
        self.ink(0, k)
    }

    fn hot(&self, k: f32) -> Ink {
        self.ink(1, k)
    }

    fn ridge(&self, k: f32) -> Ink {
        self.ink(2, k)
    }
}

/// `color` as it is under what is written: its own hue and as much of it, deep under light
/// letters and pale under dark ones, so more of it can be there before they stop reading.
/// (In OKLCH, where a hue stays what it looks like however light it is.)
fn same_hue(color: Color32, light: bool) -> Color32 {
    let [l, c, h] = crate::hue::to_oklch(color);
    crate::hue::from_oklch([if light { l.min(0.5) } else { l.max(0.8) }, c, h])
}

/// The fine edge its marks need at `k`, and how much they do.
fn edge(tint: &Tint, k: f32) -> (Color32, f32) {
    let [r, g, b, a] = tint.edge(k).unwrap_or(Color32::TRANSPARENT).to_srgba_unmultiplied();
    (Color32::from_rgb(r, g, b), a as f32 / 255.0)
}

fn edged(tint: &Tint) -> bool {
    (0..=4).any(|i| tint.edge(i as f32 / 4.0).is_some())
}

/// Whether `ink` reads on `color` laid `a` solid over `ground`.
fn reads(color: Color32, a: f32, ground: Color32, ink: Color32) -> bool {
    let light = luminance(ink) > luminance(ground);
    // How light what comes out may be at most, or has to be at least.
    let (ink, wanted) = (luminance(ink) + 0.05, TEXT_CONTRAST + 0.1);
    let limit = if light { ink / wanted } else { ink * wanted } - 0.05;
    let f = |g: u8, w: u8| { let v = g as f32 + (w as f32 - g as f32) * a; (if light { v.ceil() } else { v.floor() }) as u8 };
    let l = luminance(Color32::from_rgb(f(ground.r(), color.r()), f(ground.g(), color.g()), f(ground.b(), color.b())));
    if light { l <= limit } else { l >= limit }
}

/// How solid `color` may be over any of `grounds` with each of `inks` still reading on what
/// comes out.
pub fn budget(color: Color32, grounds: &[Color32], inks: &[Color32]) -> f32 {
    let mut most = 1.0f32;
    for ground in grounds {
        for ink in inks {
            let reads = |a: f32| reads(color, a, *ground, *ink);
            // (On the way from the ground it reads up to one place and not after it.)
            if reads(most) {
                continue;
            }
            if !reads(0.0) {
                return 0.0;
            }
            let (mut low, mut high) = (0.0, most);
            for _ in 0..9 {
                let mid = (low + high) / 2.0;
                if reads(mid) { low = mid } else { high = mid }
            }
            most = low;
        }
    }
    most
}

/// How far past the end of what is written it is before a look is what it is, and up to how
/// far from one word to the next they are one (points): a gap between two would light up.
const FEATHER: f32 = 28.0;
const ONE: f32 = 88.0;
/// From one place the cushion is reckoned at to the next (points).
const ACROSS: f32 = 4.0;

/// How clear each place along the strip is of what stands over it: 0 behind it, 1 where
/// nothing is, softly between; of all of it, and of what is not in the strongest ink. The
/// same all the way up the strip: nothing of it has an outline there.
#[derive(Clone, Default)]
struct Cushion {
    from: f32,
    step: f32,
    at: Vec<[f32; 2]>,
    to: Vec<[f32; 2]>,
    /// What it was last reckoned for, and whether it is all the way there.
    words: Vec<Over>,
    area: Option<(Rect, f32)>,
    settled: bool,
    /// From where to where words are, for one kind of ink.
    spans: Vec<egui::Rangef>,
}

impl Cushion {
    /// Goes under `words` as they are now: at once where one has come, slowly where one has
    /// gone. `apart`: how far apart across the look's corners are.
    fn settle(&mut self, area: Rect, apart: f32, words: &[Over], dt: f32) {
        if !area.is_positive() || !area.is_finite() {
            return;
        }
        // (Most of the time nothing over it has moved. A place that is no number is never the
        // same as before.)
        let still = |(a, b): (&Over, &Over)| a.place.is_finite() && b.place.is_finite() && a == b;
        let same = self.area == Some((area, apart)) && self.words.len() == words.len() && self.words.iter().zip(words).all(still);
        if same && self.settled {
            return;
        }
        if !same {
            let columns = ((area.width() / ACROSS) as usize).clamp(1, 1000);
            let step = area.width() / columns as f32;
            self.reach(area, columns, step, step + apart, words);
            if self.at.len() != self.to.len() || (self.from, self.step) != (area.left(), step) {
                self.at.clone_from(&self.to);
            }
            (self.from, self.step, self.area) = (area.left(), step, Some((area, apart)));
            self.words.clear();
            self.words.extend_from_slice(words);
        }
        let k = 1.0 - (-dt / 0.12).exp();
        self.settled = true;
        for (at, to) in self.at.iter_mut().flatten().zip(self.to.iter().flatten()) {
            *at = if *to - *at < 1e-3 { *to } else { *at + (*to - *at) * k };
            self.settled &= *at == *to;
        }
    }

    /// Where it goes to under `words`, into `to`. (A look's corners are `past` apart at the
    /// most: no piece that is behind a word has one where it is not.)
    fn reach(&mut self, area: Rect, columns: usize, step: f32, past: f32, words: &[Over]) {
        self.to.clear();
        self.to.resize(columns + 1, [1.0; 2]);
        for strong in [false, true] {
            self.spans.clear();
            self.spans.extend(words.iter().filter(|w| w.strong == strong && w.place.is_finite() && w.place.is_positive() && w.place.intersects(area)).map(|w| w.place.x_range()));
            self.spans.sort_by(|a, b| a.min.total_cmp(&b.min));
            self.spans.dedup_by(|next, one| { let on = next.min - one.max <= ONE; if on { one.max = one.max.max(next.max) } on });
            for span in &self.spans {
                let i = |x: f32| ((x - area.left()) / step).clamp(0.0, columns as f32);
                let (behind, reach) = (span.expand(past), span.expand(past + FEATHER));
                for n in i(reach.min).floor() as usize..=i(reach.max).ceil() as usize {
                    let x = area.left() + n as f32 * step;
                    let at = &mut self.to[n][usize::from(strong)];
                    *at = at.min(smooth((x - x.clamp(behind.min, behind.max)).abs() / FEATHER));
                }
            }
        }
    }

    /// How clear of them `x` is: of what is in any ink, and in the strongest.
    fn clear(&self, x: f32) -> [f32; 2] {
        let Some(last) = self.at.len().checked_sub(1).filter(|n| *n > 0) else { return [1.0; 2] };
        let at = ((x - self.from) / self.step).clamp(0.0, last as f32);
        let i = (at as usize).min(last - 1);
        let (a, b, k) = (self.at[i], self.at[i + 1], at - i as f32);
        [0, 1].map(|w| a[w] + (b[w] - a[w]) * k)
    }
}

/// How long what moves takes to rise and to fall (seconds).
const RISE: f32 = 0.018;
const FALL: f32 = 0.16;
/// How much louder what is heard is drawn, bent softly to never go over the top.
const GAIN: f32 = 1.18;
/// How far a thin mark goes from what it may be under words to what it could be (`Point::even`).
const EVEN: f32 = 0.3;
/// How far off its foot a look is at rest, and how much more what is heard softly lifts it.
const REST: f32 = 0.16;
const LIFT: f32 = 0.55;
/// How much more solid it is lit up (`Look::lit`), as a share of what it is in the quiet.
const LIT: f32 = 0.7;
/// How long a peak stays before it falls, and how fast it does (seconds, a second).
const HOLD: f64 = 0.7;
const DROP: f32 = 0.55;
/// How far in from the strip's ends the lines and lights begin (points).
const ENDS: f32 = 26.0;
/// Points along the pulse, and ribbons of the horizon.
const THREAD: usize = 220;
const RIBBONS: usize = 3;
/// The same as `EVEN`, for the horizon's ribbons, and the highlight's share in its ridge.
const RIDGE: f32 = 0.55;
const LIGHTEST: f32 = 0.65;
/// How high the ridge's two ways are in a quiet verse, as shares of the strip.
const LOW: f32 = 0.33;
const HIGH: f32 = 0.57;
/// How much less of bars and the meter is under words on paper, at their loudest.
const PAPER: f32 = 0.5;
/// How far past the song's name the thread takes to come in (points).
const COMES: f32 = 48.0;
/// One light of the meter, and from it to the next, across and up (points).
const LIGHT: egui::Vec2 = vec2(8.0, 2.0);
const APART: egui::Vec2 = vec2(11.0, 4.0);

/// What is heard as it is drawn: a verse with room over it, a chorus up to the top without
/// being cut off there.
fn knee(v: f32) -> f32 {
    crate::ear::knee(if v.is_finite() { v } else { 0.0 } * GAIN)
}

/// `v` as high as it is drawn when it is `calm` so far.
fn lifted(v: f32, calm: f32) -> f32 {
    v + calm * (REST + LIFT * v * (1.0 - v).max(0.0))
}

/// A strip's visualiser from one frame to the next.
#[derive(Clone)]
pub struct BarViz {
    at: Option<f64>,
    /// The spectrum as it is heard.
    bars: Vec<f32>,
    /// Each side's bands, eased.
    sides: [[f32; BANDS]; 2],
    /// What struck, and how much there is to hear.
    flare: f32,
    alive: f32,
    body: f32,
    loud: f32,
    /// How far it is lit up.
    shine: f32,
    /// How far everything that drifts has drifted.
    drift: f64,
    thread: [f32; THREAD],
    /// Each side's peaks, and since when.
    peaks: [[(f32, f64); BANDS]; 2],
    cushion: Cushion,
    /// Where the song's name and artist, at the strip's left, end.
    named: f32,
    /// What the look's strengths were last reckoned for, and what they are.
    look: Option<(Vec<Color32>, usize, Look)>,
    corners: Vec<Point>,
    /// Four corners each: two over two.
    quads: Vec<[u32; 4]>,
    line: Vec<Pos2>,
    echo: Vec<Pos2>,
    hills: Vec<f32>,
}

impl Default for BarViz {
    fn default() -> Self {
        Self {
            at: None,
            bars: Vec::new(),
            sides: [[0.0; BANDS]; 2],
            flare: 0.0,
            alive: 0.0,
            body: 0.0,
            loud: 0.0,
            shine: 0.0,
            drift: 0.0,
            thread: [0.0; THREAD],
            peaks: [[(0.0, 0.0); BANDS]; 2],
            cushion: Cushion::default(),
            named: 0.0,
            look: None,
            corners: Vec::new(),
            quads: Vec::new(),
            line: Vec::new(),
            echo: Vec::new(),
            hills: Vec::new(),
        }
    }
}

/// A corner on its way to the picture: what it is, and what stands in for it under what is in
/// any ink, and in the strongest; each as light laid over the ground (red, green and blue as
/// strong as it is solid, and how solid that is), so what is between two of them is even.
#[derive(Clone, Copy)]
struct Point {
    at: Pos2,
    is: [f32; 4],
    instead: [[f32; 4]; 2],
    /// It may be what it is anywhere.
    reads: bool,
}

fn parts(color: Color32) -> [f32; 3] {
    [color.r() as f32, color.g() as f32, color.b() as f32]
}

fn solid(color: [f32; 3], a: f32) -> [f32; 4] {
    [color[0] * a, color[1] * a, color[2] * a, 255.0 * a]
}

fn mixed(a: [f32; 4], b: [f32; 4], k: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

impl Point {
    fn new(at: Pos2, ink: Ink, a: f32) -> Self {
        let a = a.clamp(0.0, 1.0);
        let is = solid(ink.color, a);
        if a <= ink.most[0].min(ink.most[1]) {
            return Self { at, is, instead: [is; 2], reads: true };
        }
        let instead = [0, 1].map(|n| {
            // (What only just doesn't read goes over to it evenly.)
            let over = ((a - ink.most[n]) / 0.12).clamp(0.0, 1.0);
            mixed(solid(ink.color, a.min(ink.most[n])), solid(ink.instead[n].0, ink.instead[n].1.min(a)), over)
        });
        Self { at, is, instead, reads: false }
    }

    /// With `edge`, `a` solid, laid over it where nothing is written.
    fn under(mut self, (edge, a): (Color32, f32)) -> Self {
        if a <= 0.0 {
            return self;
        }
        let edge = solid(parts(edge), a);
        self.is = std::array::from_fn(|i| edge[i] + self.is[i] * (1.0 - a));
        self.reads = false;
        self
    }

    /// Only `share` as solid under what is written.
    fn shared(mut self, share: f32) -> Self {
        for instead in &mut self.instead {
            let a = instead[3] / 255.0;
            let k = (1.0 - (1.0 - a).powf(share)) / a.max(1e-3);
            *instead = instead.map(|v| v * k);
        }
        self.reads &= self.is[3] <= self.instead[0][3].min(self.instead[1][3]);
        self
    }

    /// Where nothing is written only `k` of the way further than it may be under words: a thin
    /// mark's strength is seen at once to change along it.
    fn even(mut self, k: f32) -> Self {
        if !self.reads {
            self.is = mixed(self.instead[0], self.is, k);
        }
        self
    }

    fn shown(&self, clear: [f32; 2]) -> [f32; 4] {
        if self.reads { self.is } else { mixed(self.instead[0], mixed(self.instead[1], self.is, clear[1]), clear[0]) }
    }
}

fn smooth(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

impl BarViz {
    /// `kind` along the foot of `area` (Match as Wave: ask `beside` first), moved on to what
    /// is heard now, for the place kept under what stands over it, `words`: known once that
    /// is drawn. `pixels`: how many to a point. Once a frame.
    pub fn shape(&mut self, area: Rect, pixels: f32, kind: BarVizKind, look: &Look, words: &[Over], audio: &Audio) -> Shape {
        let first = self.at.is_none();
        let dt = self.hear(audio);
        let shine = f32::from(look.lit);
        if first { self.shine = shine } else { follow(&mut self.shine, shine, dt, 0.2, 0.2) }
        self.cushion.settle(area, apart(kind, area.width()), words, dt);
        let named = name_end(area, words);
        if first { self.named = named } else { follow(&mut self.named, named, dt, 0.12, 0.12) }
        self.paint(area, pixels, kind, look)
    }

    /// `Look::new`, reckoned again only as something of it changes.
    pub fn look(&mut self, tint: Tint, grounds: &[Color32], inks: &[Color32]) -> Look {
        if let Some((colors, n, look)) = &self.look && look.tint == tint && *n == grounds.len() && colors.iter().eq(grounds.iter().chain(inks)) {
            return *look;
        }
        let look = Look::new(tint, grounds, inks);
        self.look = Some((grounds.iter().chain(inks).copied().collect(), grounds.len(), look));
        look
    }

    /// Whether anything of it is still in the picture: with nothing more to hear it goes
    /// rather than being gone.
    pub fn there(&self) -> bool {
        self.alive > 0.01
    }

    /// How quiet it is, 1 with nothing heard to 0 at full loudness: so much is each look lifted.
    fn calm(&self) -> f32 {
        1.0 - smooth(self.loud / 0.85)
    }

    /// How much more solid it is than it has to be to be seen on an even ground at its loudest:
    /// for being quiet, and for being lit up.
    fn presence(&self) -> f32 {
        self.calm().max(LIT * self.shine)
    }

    /// The share of what may be under words that is there, for bars and the meter: on paper
    /// the louder the less, as many small marks of colour round dark digits are hard to look
    /// past long before they are too dark to read on.
    fn share(&self, look: &Look) -> f32 {
        1.0 - PAPER * look.tint.light() * (1.0 - self.calm())
    }

    /// `even`, on paper less the louder it is where anything is written over the strip: what
    /// is beside the words then is no darker patch among the rest.
    fn beside(&self, look: &Look, even: f32) -> f32 {
        let one = 1.0 - (1.0 - EVEN) * look.tint.light() * (1.0 - self.calm());
        if self.cushion.words.is_empty() { even } else { even * one }
    }

    /// `EVEN` for a wave and bars: loud on an even ground they are all they can be.
    fn even(&self) -> f32 {
        1.0 - (1.0 - EVEN) * self.calm().max(self.shine)
    }

    /// Whether it would still change with nothing more to hear.
    #[cfg(test)]
    fn settled(&self) -> bool {
        self.flare < 0.005 && self.sides.iter().flatten().chain(&self.bars).all(|v| *v < 0.005)
    }

    /// Moves on to `audio`; how long that took (seconds).
    fn hear(&mut self, audio: &Audio) -> f32 {
        let dt = moment(self.at.map_or(0.1, |at| audio.now - at) as f32);
        self.at = Some(audio.now);
        let h = audio.heard;
        self.bars.clear();
        self.bars.extend(audio.bars.iter().map(|v| crate::ear::knee(if v.is_finite() { *v } else { 0.0 })));
        for (side, heard) in self.sides.iter_mut().zip([&h.left, &h.right]) {
            for (at, to) in side.iter_mut().zip(heard) {
                follow(at, knee(*to), dt, RISE, FALL);
            }
        }
        follow(&mut self.flare, if audio.still { 0.0 } else { level(h.hit.max(audio.beat)) }, dt, RISE, FALL);
        follow(&mut self.alive, level(h.alive), dt, 0.12, 0.5);
        follow(&mut self.body, level(h.body), dt, 0.6, 1.2);
        follow(&mut self.loud, self.bars.iter().chain(self.sides.iter().flatten()).fold(0.0, |a, b| a.max(*b)), dt, 0.08, 0.6);
        if !audio.still {
            self.drift += (dt * (0.55 + 0.45 * self.body)) as f64;
        }
        self.spin(audio, dt);
        for (peaks, side) in self.peaks.iter_mut().zip(&self.sides) {
            for ((peak, since), at) in peaks.iter_mut().zip(side) {
                if *at >= *peak {
                    (*peak, *since) = (*at, audio.now);
                } else if audio.now - *since > HOLD {
                    *peak = (*peak - DROP * dt).max(*at);
                }
            }
        }
        dt
    }

    /// The sound itself along the thread, from where a wave begins to rise, so it stands still.
    fn spin(&mut self, audio: &Audio, dt: f32) {
        let (left, right) = audio.trace;
        let long = left.len().min(right.len());
        let span = long / 2;
        let bend = 1.0 - (-dt / RISE).exp();
        if span < THREAD || audio.still {
            self.thread.iter_mut().for_each(|v| *v -= *v * bend);
            return;
        }
        let mid = |n: usize| left[n] + right[n];
        let latest = long - span;
        // (Broken, or longer than the sound there is: as long as that.)
        let period = if audio.heard.period.is_finite() { audio.heard.period } else { latest as f32 };
        let back = (period.clamp(1.0, latest.max(1) as f32) as usize).saturating_add(1).min(latest);
        let first = (latest - back + 1..=latest).rev().find(|n| *n > 0 && mid(*n) >= 0.0 && mid(*n - 1) < 0.0).unwrap_or(latest);
        let each = span as f32 / THREAD as f32;
        let mut raw = [0.0f32; THREAD];
        for (i, v) in raw.iter_mut().enumerate() {
            let (from, to) = (first + (i as f32 * each) as usize, first + ((i + 1) as f32 * each).ceil() as usize);
            let part = from..to.min(long);
            let n = part.len().max(1) as f32;
            *v = part.map(mid).sum::<f32>() / n * 0.5 * audio.heard.gain;
        }
        for (i, v) in self.thread.iter_mut().enumerate() {
            let near = |k: isize| raw[(i as isize + k).clamp(0, THREAD as isize - 1) as usize];
            let to = (near(-2) + 4.0 * near(-1) + 6.0 * near(0) + 4.0 * near(1) + near(2)) / 16.0;
            *v += (if to.is_finite() { to.clamp(-1.5, 1.5) } else { 0.0 } - *v) * bend;
        }
    }

    fn paint(&mut self, area: Rect, pixels: f32, kind: BarVizKind, look: &Look) -> Shape {
        if kind == Off || !area.is_positive() || !area.is_finite() {
            return Shape::Noop;
        }
        // (What is no number of pixels to a point is one.)
        let pixels = if (0.01..=100.0).contains(&pixels) { pixels } else { 1.0 };
        let mut out = Mesh::default();
        match kind {
            Match | Wave => self.wave(&mut out, area, look),
            Bars => self.columns(&mut out, area, look, pixels),
            LiquidHorizon => self.horizon(&mut out, area, look),
            Pulse => self.pulse(&mut out, area, look),
            VuMatrix => self.matrix(&mut out, area, look, pixels),
            Off => {}
        }
        Shape::mesh(out)
    }

    /// The layer drawn so far into the picture; `ends`: fading out towards the strip's.
    fn lay(&mut self, out: &mut Mesh, area: Rect, ends: bool) {
        let there = smooth(self.alive * 3.0);
        let cushion = &self.cushion;
        // (Corners over one another are as clear.)
        let mut near = (f32::NAN, [1.0; 2]);
        let corner = |p: &Point| {
            let ends = if ends { smooth((p.at.x - area.left()).min(area.right() - p.at.x) / ENDS) } else { 1.0 };
            // (Never rounded up: as solid as it may be is as solid as it may be.)
            let shown = if p.reads { p.is } else {
                if near.0 != p.at.x { near = (p.at.x, cushion.clear(p.at.x)) }
                p.shown(near.1)
            };
            let [r, g, b, a] = shown.map(|v| (v * ends * there) as u8);
            Vertex { pos: p.at, uv: WHITE_UV, color: Color32::from_rgba_premultiplied(r, g, b, a) }
        };
        let from = out.vertices.len() as u32;
        out.vertices.reserve(self.corners.len());
        out.indices.reserve(6 * self.quads.len());
        out.vertices.extend(self.corners.iter().map(corner));
        out.indices.extend(self.quads.iter().flat_map(|q| [0, 1, 2, 1, 2, 3].map(|i| q[i] + from)));
        self.corners.clear();
        self.quads.clear();
    }

    /// Rows of corners side by side, `rows` to a column, as one skin.
    fn skin(&mut self, rows: usize) {
        let columns = self.corners.len() / rows;
        for r in 1..rows {
            for c in 1..columns {
                let at = |c: usize, r: usize| (c * rows + r) as u32;
                self.quads.push([at(c - 1, r - 1), at(c, r - 1), at(c - 1, r), at(c, r)]);
            }
        }
    }

    /// A line through `line` (left to right), `wide` across, in one layer: soft at its edges,
    /// in a glow `glow` deep and as strong as `ink` says. (All of it is over and under the
    /// line, not to its sides, so it never covers a place twice; as far as it is steep there.)
    /// Under what is written it takes `share` of what may be there: those of lines that cross
    /// come to one.
    fn thread(&mut self, line: &[Pos2], wide: f32, glow: f32, share: f32, ink: impl Fn(f32) -> (Ink, f32, f32)) {
        let last = line.len() - 1;
        for (i, p) in line.iter().enumerate() {
            let along = line[(i + 1).min(last)] - line[i.saturating_sub(1)];
            let steep = (along.length() / along.x.max(1e-3)).min(7.0);
            let (color, a, round) = ink(i as f32 / last as f32);
            let [none, round, a] = [0.0, round, a].map(|a| Point::new(*p, color, a).even(EVEN).shared(share));
            for (d, one) in [(-wide / 2.0 - 0.6 - glow, none), (-wide / 2.0 - 0.6, round), (-wide / 2.0, a), (wide / 2.0, a), (wide / 2.0 + 0.6, round), (wide / 2.0 + 0.6 + glow, none)] {
                self.corners.push(Point { at: *p + vec2(0.0, d * steep), ..one });
            }
        }
        self.skin(6);
    }

    /// The spectrum in `count` places, its bass in the middle, into `to`.
    fn mirrored(&self, count: usize, to: &mut Vec<f32>) {
        let half = count.clamp(4, 2048) / 2;
        let last = self.bars.len().saturating_sub(1);
        let at = |i: usize| {
            let at = i as f32 * last as f32 / (half - 1) as f32;
            let (a, k) = (at as usize, at.fract());
            self.bars.get(a).map_or(0.0, |v| v * (1.0 - k) + self.bars[(a + 1).min(last)] * k)
        };
        to.clear();
        to.extend((0..half).rev().chain(0..half).map(at));
    }

    /// The bands of the side `x` is on (-1 the left's end to 1 the right's), bass in the
    /// middle, where the two sides are one.
    fn bands(&self, x: f32, spread: f32) -> f32 {
        let at = x.abs() * spread * (BANDS - 1) as f32;
        let (l, r) = (between(&self.sides[0], at), between(&self.sides[1], at));
        let lean = smooth(x * 2.0 + 0.5);
        (l + (r - l) * lean).min(1.0)
    }

    fn wave(&mut self, out: &mut Mesh, area: Rect, look: &Look) {
        /// How solid all of it is.
        const STRENGTH: f32 = 0.5;
        let mut v = std::mem::take(&mut self.hills);
        self.mirrored((area.width() / 7.0) as usize, &mut v);
        // (Two rounds of evening out make the bands a flowing line.)
        for _ in 0..2 {
            let mut before = v[0];
            for i in 0..v.len() {
                let now = v[i];
                v[i] = (before + now * 2.0 + v[(i + 1).min(v.len() - 1)]) / 4.0;
                before = now;
            }
        }
        let (edged, calm, presence, t) = (edged(&look.tint), self.calm(), self.presence(), self.drift as f32 % 3600.0);
        let even = self.even();
        // (At rest it still swells a little, slowly.)
        for (i, h) in v.iter_mut().enumerate() {
            let x = i as f32 * 7.0;
            *h = lifted(*h, calm) + calm * 0.05 * (0.6 * (x * 0.013 + t * 0.5).sin() + 0.4 * (x * 0.029 - t * 0.37).sin());
        }
        for (i, h) in v.iter().enumerate() {
            let k = i as f32 / (v.len() - 1) as f32;
            let out = (k - 0.5).abs() * 2.0;
            let (x, top) = (area.left() + area.width() * k, area.bottom() - (h * area.height()).max(1.0));
            let (ink, edge) = (look.plain(out), edge(&look.tint, out));
            let strength = STRENGTH + 0.45 * presence;
            let (a, foot) = (look.tint.alpha((0.25 + 0.5 * h) * strength), look.tint.alpha((0.05 + 0.1 * presence) * strength));
            // How solid it is at `y`, evenly less from its top to the strip's foot.
            let at = |y: f32| a + (foot - a) * ((y - top) / (area.bottom() - top)).clamp(0.0, 1.0);
            let mut row = |y: f32, ink: Ink, a: f32, line: f32| self.corners.push(Point::new(pos2(x, y.min(area.bottom())), ink, a).even(even).under((edge.0, edge.1 * line)));
            if presence > 0.0 {
                // Low, or on glass: a lit crest, in the look's own highlight.
                let crest = look.hot(out);
                let line = look.tint.alpha(0.75).max(a) * presence + a * (1.0 - presence);
                row(top - 1.0, crest, 0.0, 0.0);
                row(top - 0.2, crest, line, 0.0);
                row(top + 1.4, crest, line, 0.0);
                row(top + 2.3, ink, at(top + 2.3), 0.0);
            } else if edged {
                // Too close to what is under it to read on its own: a fine line along its top.
                row(top - 1.0, ink, 0.0, 0.0);
                row(top, ink, a / 2.0, look.tint.alpha(0.6 * STRENGTH));
                row(top + 1.0, ink, at(top + 1.0), 0.0);
            } else {
                row(top - 0.5, ink, 0.0, 0.0);
                row(top + 0.5, ink, at(top + 0.5), 0.0);
            }
            row(area.bottom(), ink, foot, 0.0);
        }
        self.skin(if presence > 0.0 { 5 } else if edged { 4 } else { 3 });
        self.lay(out, area, false);
        self.hills = v;
    }

    fn columns(&mut self, out: &mut Mesh, area: Rect, look: &Look, pixels: f32) {
        let mut v = std::mem::take(&mut self.hills);
        self.mirrored((area.width() / 9.0) as usize, &mut v);
        let to_pixel = |v: f32| (v * pixels).round() / pixels;
        let step = area.width() / v.len() as f32;
        let wide = (step * 0.6).max(2.0);
        let (foot, thin) = (to_pixel(area.bottom()), 1.0 / pixels.max(1.0));
        let (calm, even, share) = (self.calm(), self.beside(look, self.even()), self.share(look));
        v.iter_mut().for_each(|h| *h = lifted(*h, calm));
        for (i, h) in v.iter().enumerate() {
            let out = (i as f32 / (v.len() - 1) as f32 - 0.5).abs() * 2.0;
            let x = area.left() + step * (i as f32 + 0.5);
            let (left, right) = (to_pixel(x - wide / 2.0), to_pixel(x + wide / 2.0));
            let top = to_pixel(area.bottom() - (h * area.height()).max(2.0)).min(foot - thin);
            let round = (wide / 2.0).floor().min((right - left) / 2.0).min(foot - top);
            let (ink, a) = (look.plain(out), look.tint.alpha(0.18 + 0.3 * h + (0.36 * self.shine).max(0.28 * calm)));
            let one = Point::new(Pos2::ZERO, ink, a).shared(share).even(even);
            let edge = Some(edge(&look.tint, out)).filter(|e| e.1 > 0.0).map(|(color, on)| (color, on * a.max(0.4)));
            let bare = (Color32::BLACK, 0.0);
            // (A quarter of a circle at each shoulder, in a few steps.)
            let inset = |y: f32| { let d = (round - (y - top)).max(0.0); round - (round * round - d * d).max(0.0).sqrt() };
            let rows = [top, top + 0.15 * round, top + 0.45 * round, top + round, foot];
            let mut skin = |from: f32, to: f32, inside: f32, line: (Color32, f32)| {
                let (base, one) = (self.corners.len() as u32, one.under(line));
                for y in rows {
                    let y = y.clamp(from, to);
                    let i = inset(y).max(inside).min((right - left) / 2.0);
                    self.corners.extend([left + i, right - i].map(|x| Point { at: pos2(x, y), ..one }));
                }
                self.quads.extend((0..rows.len() as u32 - 1).map(|r| [0, 1, 2, 3].map(|t| base + 2 * r + t)));
            };
            let Some(edge) = edge else {
                skin(top, foot, 0.0, bare);
                continue;
            };
            // Its edge round it, inside it: the head and the foot of it, then what is within,
            // and the two sides.
            let (from, to) = ((top + 1.0).min(foot), (foot - 1.0).max((top + 1.0).min(foot)));
            skin(top, from, 0.0, edge);
            skin(to, foot, 0.0, edge);
            skin(from, to, 1.0, bare);
            for (side, way) in [(left, 1.0), (right, -1.0)] {
                let (base, one) = (self.corners.len() as u32, one.under(edge));
                for y in rows {
                    let y = y.clamp(from, to);
                    let most = (right - left) / 2.0;
                    let (outer, inner) = (inset(y).min(most), inset(y).max(1.0).min(most));
                    self.corners.extend([outer, inner].map(|i| Point { at: pos2(side + way * i, y), ..one }));
                }
                self.quads.extend((0..rows.len() as u32 - 1).map(|r| [0, 1, 2, 3].map(|t| base + 2 * r + t)));
            }
        }
        self.lay(out, area, false);
        self.hills = v;
    }

    /// Silk drawn as light: a bright ridge in front, as high as what is heard, and behind it
    /// thinner, fainter ones, each lower down and slower, with nothing between them; along
    /// the foot the ridge's reflection. The bass lifts it all in broad swells, the middle
    /// sends crests along it, and what is high glints on the ridge. All one skin whose
    /// ribbons keep apart, so none is ever over another.
    fn horizon(&mut self, out: &mut Mesh, area: Rect, look: &Look) {
        const HILLS: usize = 160;
        let n = ribbon_columns(area.width());
        let (high, t) = (area.height(), self.drift as f32 % 3600.0);
        let (calm, presence, even) = (self.calm(), self.presence(), self.even().max(RIDGE));
        let paper = look.tint.light();
        let bands = |x: f32| self.bands(x.clamp(-1.0, 1.0) * 0.96, 0.85);
        let hills: [f32; HILLS + 1] = std::array::from_fn(|i| {
            let x = i as f32 / HILLS as f32 * 2.0 - 1.0;
            lifted((bands(x) + bands(x + 0.09) + bands(x - 0.09)) / 3.0, 0.6 * calm)
        });
        let part = |from: usize, to: usize| self.sides.iter().flat_map(|side| &side[from..to]).sum::<f32>() / (2 * (to - from)) as f32;
        let (middle, highs) = (part(BANDS / 3, BANDS * 2 / 3), part(BANDS * 2 / 3, BANDS));
        let (foot, glow) = (area.bottom(), egui::lerp(7.0..=3.0, paper) * (0.6 + 0.4 * self.body) * (1.0 - 0.6 * calm));
        let pool = (high * 0.19).min(9.0);
        // (Crests running along it: how deep, and which way each ribbon's go.)
        let deep = 0.12 + 0.26 * middle;
        // (In a quiet verse the ribbons keep to where nothing is written: the ridge over what
        // is low in the strip, as a player's times, and under what is higher, as its artist;
        // the others under them all.)
        let quiet = smooth((calm - 0.25) / 0.4);
        let (over_it, under_it) = if quiet > 0.0 { self.ways(area) } else { Default::default() };
        let mut last = [f32::NAN; RIBBONS];
        let step = area.width() / n as f32;
        let across = area.width() / 1254.0;
        for i in 0..=n {
            let k = i as f32 / n as f32;
            let (x, at) = ((k * 2.0 - 1.0) * across, area.left() + area.width() * k);
            let hill = between_signed(&hills, k * HILLS as f32);
            let out = (k - 0.5).abs() * 1.6;
            let up = if quiet > 0.0 { climb(at, k, &over_it, &under_it) } else { 0.0 };
            let mut over = f32::MAX;
            // (No corner over the one before it in its column: the skin never folds.)
            let mut down = area.top();
            for r in 0..RIBBONS {
                let (far, lag) = (r as f32 / (RIBBONS - 1) as f32, r as f32 * 2.1);
                let slow = 1.0 - 0.6 * far;
                let swell = 0.5 + 0.5 * (x * (2.6 + 0.7 * r as f32) + t * 0.45 * slow + lag).sin();
                let crest = 0.5 + 0.5 * (x * (9.0 - 1.6 * r as f32) - t * 1.9 * slow + lag * 1.7).sin();
                // (What moves only takes from its height: never cut off at the top.)
                let shape = (1.0 - 0.16 * swell) * (1.0 - deep * crest);
                let share = [1.0, 0.62, 0.32][r];
                let y = pool + (high - pool - glow.min(high * 0.2)) * (0.05 + 0.95 * hill) * share * shape
                    // (At rest each still sways by itself.)
                    + 0.07 * high * (1.0 - hill) * (x * (4.1 + 1.3 * r as f32) + t * 0.33 * slow + lag * 2.0).sin();
                let lane = high * [LOW + (HIGH - LOW) * up, 0.18, 0.08][r] + high * [0.03, 0.02, 0.0][r] * hill
                    + high * 0.014 * (x * (3.1 + 1.3 * r as f32) + t * 0.5 * slow + lag).sin();
                let y = y + (lane - y) * quiet;
                let gap = high * 0.085;
                let y = y.min(over - gap).max(pool * 0.4 + (RIBBONS - 1 - r) as f32 * gap);
                over = y;
                let slope = if last[r].is_finite() { (y - last[r]) / step } else { 0.0 };
                last[r] = y;
                let steep = (1.0 + slope * slope).sqrt().min(3.0);
                let top = foot - y;
                let mut row = |d: f32, p: Point| {
                    down = (top + d * steep).clamp(down, foot);
                    self.corners.push(Point { at: pos2(at, down), ..p });
                };
                let point = |ink: Ink, a: f32| Point::new(Pos2::ZERO, ink, look.tint.alpha(a)).even(even);
                if r == 0 {
                    let spark = (0.5 + 0.5 * (x * 23.0 - t * 2.7).sin()) * (0.5 + 0.5 * (x * 14.3 + t * 1.6).sin());
                    let glint = highs * spark.powi(3);
                    let half = 0.65 + 0.3 * hill + 0.2 * presence * (1.0 - paper) + 0.5 * glint;
                    let ridge = look.ridge(out);
                    let round = egui::lerp(0.24..=0.10, paper) * (0.35 + 0.65 * hill);
                    let bright = point(ridge, 0.78 + 0.12 * hill + 0.1 * glint);
                    row(-half - 0.7 - glow, point(ridge, 0.0));
                    row(-half - 0.7, point(ridge, round));
                    row(-half, bright);
                    row(half, bright);
                    row(half + 0.7, point(look.plain(out), 0.5 * round));
                    row(half + 0.7 + gap * 0.5, point(look.plain(out), 0.0));
                } else {
                    let (ink, a) = (look.hot(out + 0.25 * far), (0.50 - 0.22 * far) * (0.62 + 0.38 * hill) + 0.1 * presence + 0.12 * calm);
                    let half = 0.55 - 0.1 * far;
                    row(-half - 0.9, point(ink, 0.0));
                    row(-half, point(ink, a));
                    row(half, point(ink, a));
                    row(half + 1.6, point(ink, 0.0));
                }
            }
            // The ridge again in the water along the foot, upside down and all but gone.
            let shimmer = 0.6 + 0.4 * (x * 31.0 + t * 1.3).sin() * (x * 12.0 - t * 0.8).cos();
            let line = foot - pool * 0.5 * (1.0 - 0.8 * hill * (1.0 - deep * (0.5 + 0.5 * (x * 9.0 - t * 1.9).sin())));
            let a = (0.07 + 0.12 * hill) * shimmer;
            for (y, a) in [(foot - pool * 0.55, 0.0), (line.min(foot), a), (foot, a * 0.4)] {
                self.corners.push(Point::new(pos2(at, y.max(down)), look.plain(out), look.tint.alpha(a)).even(even));
            }
        }
        self.skin(6 + 4 * (RIBBONS - 1) + 3);
        self.lay(out, area, false);
    }

    /// From where to where the ridge has to go over what is written, and where under it.
    fn ways(&self, area: Rect) -> (Vec<egui::Rangef>, Vec<egui::Rangef>) {
        // (Letters are a little lower than their line; a seek bar is as high as it looks.)
        let through = |w: &Rect, h: f32| w.expand2(vec2(0.0, if w.height() < 8.0 { 3.0 } else { -2.0 })).y_range().contains(area.bottom() - h * area.height());
        let words = || self.cushion.words.iter().map(|w| w.place).filter(|w| w.is_finite() && w.is_positive() && w.height() < 24.0);
        let of = |hit: f32, clear: f32| words().filter(|w| through(w, hit) && !through(w, clear)).map(|w| w.x_range().expand(12.0)).collect();
        (of(LOW, HIGH), of(HIGH, LOW))
    }

    /// The sound as a lit thread about the strip's middle, thicker as something strikes.
    fn pulse(&mut self, out: &mut Mesh, area: Rect, look: &Look) {
        let t = self.drift as f32 % 3600.0;
        let thread = self.thread;
        let room = (area.height() / 2.0 - 2.5).max(1.0);
        let (calm, presence) = (self.calm(), self.presence());
        let line = |line: &mut Vec<Pos2>, lag: f32, size: f32| {
            line.clear();
            line.extend((0..THREAD).map(|i| {
                let k = i as f32 / (THREAD - 1) as f32;
                let x = k * 2.0 - 1.0;
                let v = between_signed(&thread, i as f32 - lag);
                // (Held at its ends, as a string is.)
                let held = (1.0 - x * x).max(0.0).powf(0.6);
                let breath = (0.05 + 0.12 * calm) * (x * 5.0 + t * 0.7 + lag).sin();
                // (Bent, not cut off, where there is no more room.)
                pos2(area.left() + area.width() * k, area.center().y - room * ((v * size * (1.0 + 0.9 * calm) + breath) * held * GAIN).tanh())
            }));
        };
        let flare = self.flare;
        // (A lone line through a name reads as one striking it out: it comes in after it.)
        let named = self.named.clamp(area.left(), area.right());
        let come = |k: f32| if named > area.left() { smooth((area.left() + area.width() * k - named - 4.0) / COMES) } else { 1.0 };
        let (mut at, mut echo) = (std::mem::take(&mut self.line), std::mem::take(&mut self.echo));
        line(&mut at, 0.0, 1.0);
        line(&mut echo, 7.0, 0.62);
        // (On paper light doesn't spread, it stains: a sharp line of ink with a breath of
        // its colour round it, and no more.)
        let (round, deep) = (egui::lerp(0.26..=0.06, look.tint.light()) * (0.7 + 0.3 * flare), egui::lerp(3.5..=1.5, look.tint.light()) + 2.5 * flare);
        self.thread(&echo, 0.8, 0.4, 0.2, |k| (look.plain(1.0 - (k - 0.5).abs() * 2.0), look.tint.alpha(0.26 + 0.2 * presence) * come(k), 0.0));
        self.lay(out, area, true);
        self.thread(&at, 1.4 + 0.8 * flare + 0.6 * presence, deep, 0.8, |k| (look.hot((k - 0.5).abs() * 2.0), look.tint.alpha((0.66 + 0.14 * flare + 0.2 * presence).min(0.9)) * come(k), round * come(k)));
        self.lay(out, area, true);
        (self.line, self.echo) = (at, echo);
    }

    /// A meter of lights: columns side by side, left's to the left and right's to the right,
    /// the bass in the middle; each lit from the foot up as far as its band is loud, a
    /// brighter one staying at its peak a moment. Each light whole, on whole pixels.
    fn matrix(&mut self, out: &mut Mesh, area: Rect, look: &Look, pixels: f32) {
        let to_pixel = |v: f32| (v * pixels).round() / pixels;
        // (As many columns as fit, no more than are told apart; one of them in the middle.)
        let apart = light_columns(area.width());
        let wide = apart - (APART.x - LIGHT.x);
        let n = (((area.width() / 2.0 - 8.0) / apart - 0.5).max(0.0)) as i32;
        let foot = to_pixel(area.bottom() - 1.0);
        let rows = lights(area.height());
        let peaks = self.peaks.map(|side| side.map(|p| p.0));
        let (calm, presence, share) = (self.calm(), self.presence(), self.share(look));
        for c in -n..=n {
            let k = c.unsigned_abs() as f32 / n.max(1) as f32;
            let at = k * 0.92 * (BANDS - 1) as f32;
            let of = |sides: &[[f32; BANDS]; 2]| if c == 0 { between(&sides[0], at).max(between(&sides[1], at)) } else { between(&sides[(c > 0) as usize], at) };
            let left = to_pixel(area.center().x + c as f32 * apart - wide / 2.0);
            // (Towards the ends whole lights are fainter, none is cut by it.)
            let fade = smooth((left + wide / 2.0 - area.left()).min(area.right() - left - wide / 2.0) / ENDS);
            let clear = { let (a, b) = (self.cushion.clear(left), self.cushion.clear(left + to_pixel(wide))); [0, 1].map(|w| a[w].min(b[w])) };
            let count = |v: f32| (v.min(1.0) * rows as f32).round() as usize;
            // (The lowest is always lit: at rest it is a line of lights.)
            let (lit, peak) = (count(lifted(of(&self.sides), calm)).max(1), count(lifted(of(&peaks), calm)));
            for r in (0..lit).chain((peak > lit).then(|| peak - 1)) {
                let top = peak > 1 && r + 1 == peak;
                let up = r as f32 / (rows - 1).max(1) as f32;
                let out = 0.75 * k + 0.25 * up;
                let (ink, strong) = if top { (look.hot(out), 0.8) } else { (look.plain(out), 0.38 + 0.24 * up + 0.2 * presence) };
                let y = foot - to_pixel(LIGHT.y) - to_pixel(r as f32 * APART.y);
                let cell = Rect::from_min_size(pos2(left, y), vec2(to_pixel(wide), to_pixel(LIGHT.y)));
                // (One strength all over it, the least any of its corners may have.)
                let corners = [cell.left_top(), cell.right_top(), cell.left_bottom(), cell.right_bottom()];
                let mut one = Point::new(cell.min, ink, look.tint.alpha(strong)).shared(share).even(EVEN);
                if !one.reads {
                    one = Point { is: one.shown(clear), reads: true, ..one };
                }
                one.is = one.is.map(|v| v * fade);
                let from = self.corners.len() as u32;
                self.corners.extend(corners.map(|at| Point { at, ..one }));
                self.quads.push([0, 1, 2, 3].map(|t| from + t));
            }
        }
        self.lay(out, area, false);
    }
}

fn light_columns(width: f32) -> f32 {
    APART.x.max(width / 130.0).ceil()
}

fn ribbon_columns(width: f32) -> usize {
    (width / 10.0).clamp(30.0, 200.0) as usize
}

/// How far up from its low way to its high one the ridge is at `x`, `k` of the way along:
/// high behind `over`, low behind `under`, and softly from one to the other; with neither, a
/// broad hill in the middle.
fn climb(x: f32, k: f32, over: &[egui::Rangef], under: &[egui::Rangef]) -> f32 {
    if over.is_empty() && under.is_empty() {
        return 1.0 - smooth((k * 2.0 - 1.0).abs() * 3.4 - 1.45);
    }
    let far = |of: &[egui::Rangef]| of.iter().map(|r| (x - r.clamp(x)).abs()).fold(f32::MAX, f32::min);
    let (over, under) = (far(over), far(under));
    1.0 - smooth(over / (over + under).clamp(1.0, 160.0))
}

/// Where what is written first in `area`, one line under the other, ends: a song's name and
/// its artist (after the cover, which is far higher). The strip's own beginning if it starts
/// with nothing written, or with what takes up much of it.
fn name_end(area: Rect, words: &[Over]) -> f32 {
    let on = || words.iter().map(|w| w.place).filter(|r| r.is_finite() && r.is_positive() && r.height() < 30.0 && r.intersects(area));
    let first = on().map(|r| r.left()).fold(f32::MAX, f32::min);
    let end = on().filter(|r| r.left() < first + 12.0).map(|r| r.right()).fold(area.left(), f32::max);
    if first < area.left() + 0.2 * area.width() && end < area.left() + 0.35 * area.width() { end } else { area.left() }
}

/// How far apart across the corners of `kind` are on a strip `width` wide.
fn apart(kind: BarVizKind, width: f32) -> f32 {
    match kind {
        Match | Wave => 7.5,
        Bars => 6.0,
        LiquidHorizon => width / ribbon_columns(width) as f32,
        Pulse => width / (THREAD - 1) as f32,
        VuMatrix => light_columns(width),
        Off => 0.0,
    }
}

/// How many lights are over one another in a meter `high` high: as many in each column.
/// (No screen has room for more than `scenes::ROWS`.)
fn lights(high: f32) -> usize {
    ((high - 2.0 + APART.y - LIGHT.y) / APART.y).clamp(1.0, scenes::ROWS) as usize
}

/// `values` read between two of them, on either side of nought.
fn between_signed(values: &[f32], at: f32) -> f32 {
    let at = at.clamp(0.0, (values.len() - 1) as f32);
    let (i, f) = (at as usize, at.fract());
    values[i] + (values[(i + 1).min(values.len() - 1)] - values[i]) * f
}

#[cfg(test)]
#[path = "barviz_tests.rs"]
pub(crate) mod tests;
