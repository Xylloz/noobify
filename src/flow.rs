//! How the visualiser moves from one state to the next: nothing in it ever changes at
//! once. A new look fades in over the one before it while both go on moving, and a new
//! song's or theme's colours are glided to, whatever they were on the way to when the
//! change came. So a change on top of a change only bends the way there: every step is
//! from where the picture is now, never from where it was to have been.

use crate::ear::Ear;
use crate::horizon::Horizon;
use crate::phase::Phase;
use crate::scenes::{HORIZON, LOOKS, OFF, PHASE, Scene, Sound, place};
use crate::theme::VizInk;
use eframe::egui::{Context, Color32, Id, Rect, Ui};

/// How long a look takes to give way to another, and colours to change (seconds, until
/// all but a hundredth of the way is behind them).
const LOOK_SECS: f32 = 0.9;
const TINT_SECS: f32 = 1.1;
/// Not drawn for this long, it begins afresh: there is no picture to move on from.
const GAP: f64 = 0.5;
/// How long the card may take to get ready for the Liquid Horizon before Harmonic Phase
/// is shown in its place (seconds).
const WAIT: f64 = 1.5;
/// How many steps of a tenth of a second what is heard takes to settle.
const SETTLE: usize = 16;

/// The time what changes goes by (seconds): the app's, less the stretches in which the window
/// rested and drew nothing. What changes after a rest, as a cover that comes in while the song
/// is paused, sets off from there rather than having arrived.
pub fn time(ctx: &Context) -> f64 {
    let (frame, real) = (ctx.cumulative_frame_nr(), ctx.input(|i| i.time));
    ctx.data_mut(|d| {
        let clock: &mut (u64, f64, f64) = d.get_temp_mut_or_insert_with(Id::unique("flow-time"), || (frame, real, real));
        let (last, was, now) = *clock;
        if last != frame {
            let gone = real - was;
            *clock = (frame, real, now + if frame == last + 1 && gone > GAP { 1.0 / 60.0 } else { gone });
        }
        clock.2
    })
}

/// A value on its way to another, on a critically damped spring: it sets off gently,
/// never passes where it is going, and a new goal bends its way rather than jerking it.
#[derive(Clone, Copy, Default, Debug)]
pub struct Glide {
    pub at: f32,
    speed: f32,
}

impl Glide {
    pub fn set(at: f32) -> Self {
        Self { at, speed: 0.0 }
    }

    /// Whether it is at nought, to `within`, and hardly moving.
    pub fn rests(&self, within: f32) -> bool {
        self.at.abs() < within && self.speed.abs() < within * 20.0
    }

    /// `dt` seconds on its way `to`, all but a hundredth of which take `secs` (worked out
    /// exactly, so it is the same at every frame rate; with no `secs` it is there).
    pub fn step(&mut self, to: f32, dt: f32, secs: f32) {
        if !to.is_finite() {
            return;
        }
        if secs <= 0.0 || !secs.is_finite() {
            return *self = Self::set(to);
        }
        if !dt.is_finite() || dt <= 0.0 {
            if !self.at.is_finite() || !self.speed.is_finite() {
                *self = Self::set(to);
            }
            return;
        }
        if !self.at.is_finite() || !self.speed.is_finite() {
            *self = Self::set(to);
        }
        let w = 6.64 / secs;
        let (off, fade) = (self.at - to, (-w * dt).exp());
        let push = self.speed + w * off;
        self.at = to + (off + push * dt) * fade;
        self.speed = (self.speed - w * push * dt) * fade;
        if (self.at - to).abs() < 1e-4 && self.speed.abs() < 1e-3 {
            *self = Self::set(to);
        }
    }
}

/// How many places along the visualiser, from its centre to its edges, its colours are
/// kept at.
const STOPS: usize = 5;
const PARTS: usize = STOPS * 7 + 8;

/// A visualiser's colours on one ground, every one of them a number that can be glided
/// (see `VizInk`, whose choices these are: it makes some of them outright, as whether the
/// look is light on the dark or ink on paper).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tint([f32; PARTS]);

impl Tint {
    /// Before there are any colours.
    pub const NONE: Self = Self([0.0; PARTS]);
    const EDGES: usize = STOPS * 3;
    const EDGED: usize = STOPS * 6;
    const LIGHT: usize = STOPS * 7;
    const GLINT: usize = Self::LIGHT + 1;
    const ACCENT: usize = Self::GLINT + 3;

    /// The colours `color` gives from centre (0) to edge (1), and the theme's `accent`, as
    /// `ink` draws them.
    pub fn of(ink: &VizInk, accent: Color32, color: impl Fn(f32) -> Color32) -> Self {
        let mut t = [0.0; PARTS];
        let mut put = |at: usize, c: Color32| t[at..at + 3].copy_from_slice(&[c.r() as f32, c.g() as f32, c.b() as f32]);
        let mut edged = [0.0; STOPS];
        for (i, edged) in edged.iter_mut().enumerate() {
            let c = ink.color(color(i as f32 / (STOPS - 1) as f32));
            put(i * 3, c);
            let edge = ink.edge(c);
            *edged = edge.is_some() as u8 as f32;
            put(Self::EDGES + i * 3, edge.unwrap_or(c));
        }
        put(Self::GLINT, ink.glint());
        put(Self::ACCENT, ink.color(accent));
        t[Self::EDGED..Self::EDGED + STOPS].copy_from_slice(&edged);
        t[Self::LIGHT] = ink.ink() as u8 as f32;
        t[PARTS - 1] = 0.0;
        Self(t)
    }

    fn rgb(&self, at: usize) -> Color32 {
        let f = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        Color32::from_rgb(f(self.0[at]), f(self.0[at + 1]), f(self.0[at + 2]))
    }

    fn along(&self, from: usize, k: f32) -> Color32 {
        let at = k.clamp(0.0, 1.0) * (STOPS - 1) as f32;
        let (i, f) = ((at as usize).min(STOPS - 2), at - (at as usize).min(STOPS - 2) as f32);
        mix(self.rgb(from + i * 3), self.rgb(from + (i + 1) * 3), f)
    }

    /// The colour `k` of the way from the visualiser's centre (0) to its edge (1).
    pub fn color(&self, k: f32) -> Color32 {
        self.along(0, k)
    }

    /// The theme's accent as the look draws it.
    pub fn accent(&self) -> Color32 {
        self.rgb(Self::ACCENT)
    }

    /// How much the look is ink on a light ground (1) rather than light on a dark one (0).
    pub fn light(&self) -> f32 {
        self.0[Self::LIGHT].clamp(0.0, 1.0)
    }

    /// How solid a mark of strength `a` is drawn (see `VizInk::alpha`).
    pub fn alpha(&self, a: f32) -> f32 {
        let a = a.clamp(0.0, 1.0);
        let light = self.light();
        if light <= 0.0 { a } else { a + (1.0 - (1.0 - a).powf(2.6) - a) * light }
    }

    /// What highlights lean towards (see `VizInk::glint`).
    pub fn glint(&self) -> Color32 {
        self.rgb(Self::GLINT)
    }

    /// `color` part way (`k`) to the highlight.
    pub fn toward_glint(&self, color: Color32, k: f32) -> Color32 {
        mix(color, self.glint(), k)
    }

    /// The fine edge marks `k` of the way out need, as strong as they need it now (see
    /// `VizInk::edge`).
    pub fn edge(&self, k: f32) -> Option<Color32> {
        let at = k.clamp(0.0, 1.0) * (STOPS - 1) as f32;
        let i = (at as usize).min(STOPS - 2);
        let on = self.0[Self::EDGED + i] + (self.0[Self::EDGED + i + 1] - self.0[Self::EDGED + i]) * (at - i as f32);
        (on > 0.01).then(|| self.along(Self::EDGES, k).gamma_multiply(on.min(1.0)))
    }
}

fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// A `Tint` gliding to the one asked for.
#[derive(Clone)]
pub struct Tinting {
    parts: [Glide; PARTS],
    at: Option<f64>,
}

impl Default for Tinting {
    fn default() -> Self {
        Self { parts: [Glide::default(); PARTS], at: None }
    }
}

impl Tinting {
    /// On towards `to` at `now` (seconds): the colours to draw with. Asked again in the
    /// same frame it stays where it is.
    pub fn step(&mut self, to: &Tint, now: f64) -> Tint {
        let dt = self.at.map_or(f64::MAX, |at| now - at);
        self.at = Some(now);
        for (part, to) in self.parts.iter_mut().zip(to.0) {
            if dt > GAP { *part = Glide::set(to) } else { part.step(to, dt as f32, crate::theme::secs(TINT_SECS)) }
        }
        self.now()
    }

    pub fn now(&self) -> Tint {
        Tint(self.parts.map(|p| p.at))
    }

    /// Whether the colours are still changing so that it can be seen.
    pub fn moving(&self) -> bool {
        self.parts.iter().any(|p| p.speed.abs() > 1.0)
    }
}

/// The big visualiser over time: how much of each look is in the picture, the colours,
/// and what its scenes remember.
#[derive(Clone)]
pub struct Flow {
    shares: [Glide; LOOKS.len()],
    tinting: Tinting,
    tint: Tint,
    scene: Scene,
    ear: Ear,
    /// When it last listened.
    heard_at: Option<f64>,
    phase: Phase,
    horizon: Horizon,
    /// The look on its way in or there; and since when the Liquid Horizon has been waited
    /// for, while the card isn't ready to draw it.
    look: u8,
    waiting: Option<f64>,
    /// The frame it last moved on in, and when that was (seconds).
    frame: Option<u64>,
    at: Option<f64>,
}

impl Default for Flow {
    fn default() -> Self {
        Self { shares: Default::default(), tinting: Default::default(), tint: Tint::NONE, scene: Default::default(), ear: Default::default(), heard_at: None, phase: Default::default(), horizon: Default::default(), look: OFF, waiting: None, frame: None, at: None }
    }
}

impl Flow {
    /// Draws the visualiser in `area`, as strong as `ui` is, on its way to look `style` in
    /// the colours `tint`. It moves on once a frame: drawn again in the same frame (the one
    /// visualiser at two depths, see `views::paint_wide_viz`), it is drawn the same.
    pub fn draw(&mut self, ui: &Ui, area: Rect, style: u8, sound: &Sound, tint: &Tint) {
        let frame = ui.ctx().cumulative_frame_nr();
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            self.step(time(ui.ctx()), style, sound, tint);
            if crate::scenes::known(style) == HORIZON && !self.horizon.ready() && !self.horizon.failed() {
                self.horizon.prepare(ui.painter());
            }
            if self.moving() {
                ui.ctx().request_repaint();
            }
        }
        // (The one going under the one coming, so the one coming is never dimmed by it.)
        let drawn = |i: &usize| LOOKS[*i].0 != OFF && self.shares[*i].at > 0.004;
        let coming = place(self.look);
        for i in (0..LOOKS.len()).filter(|i| *i != coming).chain([coming]).filter(drawn) {
            let mut painter = ui.painter_at(area);
            painter.multiply_opacity(self.shares[i].at.clamp(0.0, 1.0));
            match LOOKS[i].0 {
                HORIZON => self.horizon.draw(&painter, area, &self.tint),
                PHASE => self.phase.draw(&painter, area, &self.tint),
                look => self.scene.draw(&painter, area, look, &self.tint),
            }
        }
    }

    fn step(&mut self, now: f64, style: u8, sound: &Sound, tint: &Tint) {
        // (A broken clock stands still: kept, it would break every frame after it.)
        let now = if now.is_finite() { now } else { self.at.unwrap_or(0.0) };
        let dt = self.at.map_or(f64::MAX, |at| now - at);
        self.at = Some(now);
        self.look = self.possible(style, now);
        for (share, look) in self.shares.iter_mut().zip(LOOKS) {
            let to = (look.0 == self.look) as u8 as f32;
            if dt > GAP { *share = Glide::set(to) } else { share.step(to, dt as f32, crate::theme::secs(LOOK_SECS)) }
        }
        self.tint = self.tinting.step(tint, now);
        self.scene.step(now, sound);
        // (What is heard is worked out for the looks that draw it, while they are seen.)
        let (horizon, phase) = (self.seen(HORIZON), self.seen(PHASE));
        if horizon || phase {
            let (dt, still) = (dt.clamp(0.0, 0.1) as f32, crate::theme::still());
            // (Nobody listened until now: it hears the same moment over until it has settled,
            // so the look comes in as if it had been there all along.)
            let idle = self.heard_at.is_none_or(|at| now - at > GAP);
            self.heard_at = Some(now);
            for dt in std::iter::repeat_n(0.1, if idle { SETTLE } else { 0 }).chain([dt]) {
                let heard = if sound.made_up { self.ear.imagine(sound.bars, sound.beat, now, dt) } else { self.ear.listen(dt) };
                if horizon {
                    self.horizon.step(now, dt, &heard, still);
                }
                if phase {
                    self.phase.step(now, dt, &heard, &self.ear, still);
                }
            }
        }
    }

    /// The look drawn for `style`: the Liquid Horizon once the card can draw it, what there
    /// was until then, and Harmonic Phase if it can't (or takes too long over it).
    fn possible(&mut self, style: u8, now: f64) -> u8 {
        let style = crate::scenes::known(style);
        if style != HORIZON || self.horizon.ready() {
            self.waiting = None;
            return style;
        }
        if !self.horizon.failed() {
            let since = *self.waiting.get_or_insert(now);
            if now - since > WAIT {
                self.horizon.give_up();
            }
        }
        if self.horizon.failed() {
            self.waiting = None;
            PHASE
        } else {
            self.look
        }
    }

    /// Whether `look` is in the picture, or about to be.
    fn seen(&self, look: u8) -> bool {
        self.look == look || self.shares[place(look)].at > 0.004
    }

    /// Loses the graphics card, as far as the visualisers go (for a test run).
    #[cfg(feature = "dev")]
    pub fn lose_card(&self) {
        self.horizon.lose();
    }

    /// The frame it was last drawn in.
    pub fn frame(&self) -> Option<u64> {
        self.frame
    }

    /// Whether a look or the colours are still on their way.
    fn moving(&self) -> bool {
        self.shares.iter().any(|s| s.speed.abs() > 0.001) || self.tinting.moving()
    }

    /// Whether anything is still moving once the music has stopped.
    pub fn settling(&self) -> bool {
        self.scene.settling() || self.moving() || (self.seen(HORIZON) && self.horizon.settling()) || (self.seen(PHASE) && self.phase.settling())
    }
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;
