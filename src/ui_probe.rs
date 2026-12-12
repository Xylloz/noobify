//! Controls as they are drawn, with no window and no GPU: the real functions run in
//! an `egui::Context` of their own, put at rest, pointed at, pressed and given the
//! keys in turn, and what each drew read back from its shapes (for the tests).

use eframe::egui::{self, Pos2, Rect, Ui, pos2};

/// The window the controls are drawn in.
pub(crate) const SCREEN: Rect = Rect { min: Pos2::ZERO, max: Pos2 { x: 900.0, y: 900.0 } };

/// A control's states, as a listener meets them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Rest,
    Hover,
    Active,
    Focus,
}

/// A context to draw in, `px` pixels a point, time going on a twentieth of a second a
/// frame (every fade is over well within the frames each state is held for).
pub(crate) struct Probe {
    pub ctx: egui::Context,
    time: f64,
}

impl Probe {
    pub fn new(px: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(px);
        Probe { ctx, time: 1.0 }
    }

    /// No tooltips: they would be read as part of what is pointed at.
    pub fn no_tooltips(&self) {
        self.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 1.0e6);
    }

    /// One frame with `events`.
    pub fn frame<R>(&mut self, events: Vec<egui::Event>, mut draw: impl FnMut(&mut Ui) -> R) -> (R, egui::FullOutput) {
        self.time += 0.05;
        let input = egui::RawInput { screen_rect: Some(SCREEN), time: Some(self.time), predicted_dt: 0.05, focused: true, events, ..Default::default() };
        let mut drawn = None;
        let mut out = self.ctx.run_ui(input, |ui| drawn = Some(draw(ui)));
        // (No painter here to take the font pictures: let go of them on purpose.)
        out.textures_delta.clear();
        (drawn.expect("drawn"), out)
    }
}

/// What a control drew in one state: every response's rect, and its shapes.
pub(crate) struct Seen {
    pub state: State,
    pub rects: Vec<Rect>,
    pub shapes: Vec<egui::Shape>,
}

fn flat(shape: egui::Shape, out: &mut Vec<egui::Shape>) {
    match shape {
        egui::Shape::Vec(all) => all.into_iter().for_each(|s| flat(s, out)),
        s => out.push(s),
    }
}

/// `draw` (the controls, as the rects they took) in every state of its `at`-th
/// control: a few frames at rest, then pointed at, pressed (and held), let go of away
/// from it, and given the keys (Tab, from none having them: the first drawn that takes
/// them gets them). Each as the last frame of it drew it.
pub(crate) fn states(probe: &mut Probe, at: usize, mut draw: impl FnMut(&mut Ui) -> Vec<Rect>) -> Vec<Seen> {
    let mut seen = Vec::new();
    let away = pos2(SCREEN.max.x - 2.0, SCREEN.max.y - 2.0);
    let keep = |state: State, rects: &[Rect], out: egui::FullOutput, seen: &mut Vec<Seen>| {
        let mut shapes = Vec::new();
        out.shapes.into_iter().for_each(|c| flat(c.shape, &mut shapes));
        seen.push(Seen { state, rects: rects.to_vec(), shapes });
    };
    let hold = |probe: &mut Probe, first: Vec<egui::Event>, then: Vec<egui::Event>, frames: usize, draw: &mut dyn FnMut(&mut Ui) -> Vec<Rect>| {
        let mut last = None;
        for n in 0..frames {
            last = Some(probe.frame(if n == 0 { first.clone() } else { then.clone() }, &mut *draw));
        }
        last.unwrap()
    };
    let (rects, out) = hold(probe, vec![egui::Event::PointerGone], vec![], 4, &mut draw);
    keep(State::Rest, &rects, out, &mut seen);
    let target = rects[at].center();
    let (rects, out) = hold(probe, vec![egui::Event::PointerMoved(target)], vec![], 6, &mut draw);
    keep(State::Hover, &rects, out, &mut seen);
    let press = |pressed: bool, pos: Pos2| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let (rects, out) = hold(probe, vec![press(true, target)], vec![], 4, &mut draw);
    keep(State::Active, &rects, out, &mut seen);
    // Let go of away from it (no click), and the pointer gone.
    hold(probe, vec![egui::Event::PointerMoved(away), press(false, away)], vec![egui::Event::PointerGone], 4, &mut draw);
    let tab = egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
    let (rects, out) = hold(probe, vec![tab], vec![], 6, &mut draw);
    keep(State::Focus, &rects, out, &mut seen);
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
    hold(probe, vec![escape], vec![], 2, &mut draw);
    seen
}
