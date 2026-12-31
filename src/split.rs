//! A panel at the window's side: open, folded to its rail, or away; and its inner edge,
//! dragged. The library on the left and the queue on the right each have one of these, and
//! nothing else says how wide either is drawn.
//!
//! Dragged in, the open panel follows the pointer to the least it is left open at, then
//! gives a quarter as much, and folds; dragged out again it opens further out than it
//! folded, so a hand resting near either place turns nothing. What the hand doesn't do
//! (a fold, a button, being let go of too narrow) goes by one spring that never passes
//! where it is going, taken hold of wherever it is.

use crate::flow::Glide;
use crate::fluid::RAIL;

/// Dragged in to this the open panel folds, and out to this the rail opens (points from
/// the window's side).
pub const COLLAPSE: f32 = 172.0;
pub const EXPAND: f32 = 212.0;
/// How much of the pointer's way an open panel goes under the least it is left open at, and
/// how far that is by the time it folds.
const GIVE: f32 = 0.25;
pub const GIVEN: f32 = (crate::fluid::SIDE_LEAST - COLLAPSE) * GIVE;
/// How long the frame takes to its place, and what was in it to go and what comes to come
/// (seconds): one after the other, so the two are never seen at once.
pub const SETTLE: f32 = 0.15;
const GOING: f32 = 0.06;
const COMING: f32 = SETTLE - GOING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Away,
    Rail,
    Open,
}

/// The edge in a hand.
#[derive(Clone, Copy)]
struct Held {
    /// From the pointer to the edge as it was taken, and where that puts the edge now.
    off: f32,
    raw: f32,
    /// Where it folds and opens. (Taken on its way past one, that one waits until the
    /// hand has gone by it, or turned back.)
    fold_at: f32,
    open_at: f32,
}

/// What is asked of the panel this frame.
#[derive(Clone, Copy)]
pub struct Ask {
    pub pane: Pane,
    /// How wide it is open when nobody drags it; the least and the most it may be.
    pub open: f32,
    pub least: f32,
    pub most: f32,
    /// The window's width: once that changes, the panel is where it goes at once.
    pub window: f32,
    /// Now, and how long the frame takes to its place (seconds; none: it is there).
    pub now: f64,
    pub secs: f32,
}

/// How to draw it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub width: f32,
    /// Whether the rail's covers are what is in it, or else what it has open; how strongly
    /// that shows; and how wide it is laid out, against the window's side.
    pub rail: bool,
    pub shows: f32,
    pub laid: f32,
    pub moving: bool,
}

#[derive(Clone)]
pub struct SplitPaneController {
    pane: Pane,
    goal: f32,
    /// How far the frame is from where it goes.
    lag: Glide,
    rail: bool,
    shows: f32,
    laid: f32,
    /// On its way out from its rail, laid out already as wide as it will be.
    opening: bool,
    window: f32,
    at: f64,
    held: Option<Held>,
    was_held: bool,
    giving: f32,
    /// The window was in front, as last told.
    front: bool,
}

impl Default for SplitPaneController {
    fn default() -> Self {
        Self { pane: Pane::Away, goal: 0.0, lag: Glide::default(), rail: true, shows: 1.0, laid: RAIL, opening: false, window: 0.0, at: 0.0, held: None, was_held: false, giving: 0.0, front: false }
    }
}

/// How wide an open panel is with its edge pulled to `raw`.
fn pulled(raw: f32, least: f32, most: f32) -> f32 {
    if raw < least { least - (least - raw) * GIVE } else { raw.min(most) }
}

impl SplitPaneController {
    pub fn width(&self) -> f32 {
        self.goal + self.lag.at
    }

    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    /// How near an open panel dragged in is to folding (0 to 1), as last drawn.
    pub fn giving(&self) -> f32 {
        self.giving
    }

    /// Whether the window was in front when this was last asked and is not now.
    pub fn went_behind(&mut self, front: bool) -> bool {
        std::mem::replace(&mut self.front, front) && !front
    }

    /// The edge taken hold of, the pointer `reach` from the window's side.
    pub fn grab(&mut self, reach: f32, least: f32, most: f32) {
        let raw = self.width();
        if self.pane == Pane::Open {
            // (From here on it goes by the hand; what it still had to go, it goes.)
            let goal = pulled(raw, least, most);
            self.lag.at += self.goal - goal;
            self.goal = goal;
        }
        self.was_held = true;
        self.held = Some(Held { off: raw - reach, raw, fold_at: COLLAPSE.min(raw - 8.0), open_at: EXPAND.max(raw + 8.0) });
    }

    /// The pointer moved to `reach`: whether the panel is open or its rail there. (A place
    /// that is no number moves nothing.)
    pub fn drag(&mut self, pane: Pane, reach: f32) -> Pane {
        let Some(h) = self.held.as_mut().filter(|_| reach.is_finite()) else { return pane };
        h.raw = reach + h.off;
        if h.raw >= COLLAPSE {
            h.fold_at = COLLAPSE;
        }
        if h.raw <= EXPAND {
            h.open_at = EXPAND;
        }
        match pane {
            Pane::Open if h.raw < h.fold_at => Pane::Rail,
            Pane::Rail if h.raw >= h.open_at => Pane::Open,
            _ => pane,
        }
    }

    /// Let go of: how wide it is open from now on, unless it was let go of folded (it then
    /// opens again as wide as it was).
    pub fn release(&mut self, pane: Pane, least: f32, most: f32) -> Option<f32> {
        let held = self.held.take()?;
        (pane == Pane::Open).then(|| held.raw.min(most).max(least))
    }

    /// Once a frame, after any `drag`.
    pub fn step(&mut self, ask: Ask) -> Drawn {
        let Ask { pane, least, most, .. } = ask;
        let resized = std::mem::replace(&mut self.window, ask.window) != ask.window;
        let goal = match (pane, self.held) {
            (Pane::Away, _) => 0.0,
            (Pane::Rail, _) => RAIL,
            (Pane::Open, Some(h)) => pulled(h.raw, least, most),
            (Pane::Open, None) => ask.open.min(most).max(least),
        };
        // (In a hand it is where the pointer has it, and a width set is a width had: only a
        // change of what it is, or of who moves it, is a way to go.)
        let turned = pane != self.pane || self.held.is_some() != self.was_held;
        if turned {
            self.lag.at += self.goal - goal;
        }
        let dt = if turned { 0.0 } else { (ask.now - self.at).max(0.0) as f32 };
        (self.pane, self.goal, self.at, self.was_held) = (pane, goal, ask.now, self.held.is_some());
        if resized || ask.secs <= 0.0 || !ask.secs.is_finite() {
            self.lag = Glide::default();
            self.shows = 1.0;
            if pane != Pane::Away {
                self.rail = pane == Pane::Rail;
            }
        } else {
            self.lag.step(0.0, dt, ask.secs);
            if self.lag.rests(0.05) {
                self.lag = Glide::default();
            }
            self.turn_over(pane, dt * SETTLE / ask.secs);
        }
        let width = self.width().max(0.0);
        // (On its way to being open it is laid out as it will be, on its way out as it was;
        // in a hand it follows it, but never narrower than it can be left: what is in it
        // stays as it is while the edge gives.)
        self.opening = !self.rail && self.lag.at != 0.0 && (self.opening || self.shows < 1.0);
        if self.rail {
            self.laid = RAIL;
        } else if pane == Pane::Open {
            self.laid = if self.opening || self.shows < 1.0 { goal.max(least) } else { width.max(least) };
        }
        let settled = self.shows == if pane == Pane::Away { 0.0 } else { 1.0 } || width < 1.0;
        let moving = self.lag.at != 0.0 || !settled;
        self.giving = self.held.filter(|_| pane == Pane::Open).map_or(0.0, |h| ((least - h.raw) / (least - COLLAPSE).max(1.0)).clamp(0.0, 1.0));
        Drawn { width, rail: self.rail, shows: self.shows.clamp(0.0, 1.0), laid: self.laid, moving }
    }

    /// What is in it goes, then what is wanted comes.
    fn turn_over(&mut self, pane: Pane, mut dt: f32) {
        if pane == Pane::Away {
            self.shows = (self.shows - dt / GOING).max(0.0);
            return;
        }
        let rail = pane == Pane::Rail;
        if self.rail != rail {
            if self.width() < 1.0 {
                // (Nothing was there: it waits for the frame to have room for it.)
                (self.rail, self.shows) = (rail, -GOING / COMING);
            } else if self.shows > dt / GOING {
                self.shows -= dt / GOING;
                return;
            } else {
                dt -= self.shows.max(0.0) * GOING;
                (self.rail, self.shows) = (rail, 0.0);
            }
        }
        self.shows = (self.shows + dt / COMING).min(1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAST: f32 = 252.0;
    const MOST: f32 = 384.0;

    /// A panel in a window drawn at 120 frames a second.
    struct Hand {
        c: SplitPaneController,
        pane: Pane,
        open: f32,
        now: f64,
        widths: Vec<f32>,
    }

    impl Hand {
        fn at(pane: Pane) -> Hand {
            let mut h = Hand { c: Default::default(), pane, open: 290.0, now: 10.0, widths: Vec::new() };
            h.frame();
            h
        }

        fn frame(&mut self) -> Drawn {
            self.now += 1.0 / 120.0;
            let d = self.c.step(Ask { pane: self.pane, open: self.open, least: LEAST, most: MOST, window: 1280.0, now: self.now, secs: SETTLE });
            self.widths.push(d.width);
            d
        }

        fn to(&mut self, reach: f32) -> Drawn {
            self.pane = self.c.drag(self.pane, reach);
            self.frame()
        }

        fn release(&mut self) -> Drawn {
            if let Some(w) = self.c.release(self.pane, LEAST, MOST) {
                self.open = w;
            }
            self.frame()
        }

        /// The most it moved from one frame to the next.
        fn leap(&self) -> f32 {
            self.widths.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
        }
    }

    fn span(from: i32, to: i32) -> Vec<f32> {
        if from < to { (from..=to).map(|w| w as f32).collect() } else { (to..=from).rev().map(|w| w as f32).collect() }
    }

    #[test]
    fn one_drag_folds_it_and_opens_it_again() {
        let mut h = Hand::at(Pane::Open);
        h.c.grab(290.0, LEAST, MOST);
        let mut seen = vec![h.pane];
        for w in span(290, 75).into_iter().chain(span(75, 290)) {
            h.to(w);
            seen.push(h.pane);
        }
        seen.dedup();
        assert_eq!(seen, [Pane::Open, Pane::Rail, Pane::Open]);
        assert!(h.c.held(), "in the hand all along");
        for _ in 0..40 {
            h.to(290.0);
        }
        assert_eq!(h.c.width(), 290.0);
    }

    #[test]
    fn a_hand_shaking_between_the_two_places_turns_nothing() {
        for (start, from) in [(Pane::Open, 290), (Pane::Rail, 80)] {
            let mut h = Hand::at(start);
            h.c.grab(from as f32, LEAST, MOST);
            for w in span(from, 200) {
                h.to(w);
            }
            for n in 0..400 {
                h.to(if n % 2 == 0 { 195.0 } else { 205.0 });
                assert_eq!(h.pane, start, "turn {n}");
            }
            // Right up to either place, and past it.
            let (near, past, then) = if start == Pane::Open { (COLLAPSE, COLLAPSE - 1.0, Pane::Rail) } else { (EXPAND - 1.0, EXPAND, Pane::Open) };
            h.to(near);
            assert_eq!(h.pane, start);
            h.to(past);
            assert_eq!(h.pane, then);
        }
        assert_eq!((COLLAPSE, EXPAND), (172.0, 212.0));
    }

    #[test]
    fn under_its_least_it_gives_a_quarter_and_says_how_near_it_is() {
        let mut h = Hand::at(Pane::Open);
        h.c.grab(290.0, LEAST, MOST);
        for (at, wide, giving) in [(300.0, 300.0, 0.0), (252.0, 252.0, 0.0), (232.0, 247.0, 0.25), (212.0, 242.0, 0.5), (172.0, 232.0, 1.0)] {
            let d = h.to(at);
            assert_eq!((d.width, h.c.giving(), d.rail, d.shows), (wide, giving, false, 1.0), "{at}");
            assert_eq!(d.laid, wide.max(LEAST), "{at}: what is in it is laid out no narrower");
        }
        assert_eq!(GIVEN, 20.0);
        h.to(150.0);
        assert_eq!(h.c.giving(), 0.0, "folded, there is nothing to say");
        // Never wider than there is room for.
        let mut h = Hand::at(Pane::Open);
        h.c.grab(290.0, LEAST, MOST);
        assert_eq!(h.to(900.0).width, MOST);
    }

    #[test]
    fn let_go_of_too_narrow_it_springs_to_its_least() {
        let mut h = Hand::at(Pane::Open);
        h.c.grab(290.0, LEAST, MOST);
        for w in span(290, 205) {
            h.to(w);
        }
        let from = h.c.width();
        assert_eq!(from, 240.25);
        h.widths = vec![from];
        assert_eq!(h.release().width, from, "it sets off from where it was let go");
        while h.frame().moving {}
        assert_eq!((h.open, h.c.width()), (LEAST, LEAST));
        assert!(h.widths.windows(2).all(|w| w[1] >= w[0] && w[1] <= LEAST), "there without passing it: {:?}", h.widths);
        assert!(h.leap() < 2.5, "no frame leaps: {}", h.leap());
        let at = |ms: usize| h.widths[ms * 120 / 1000];
        assert!(at(150) > LEAST - 0.2 && at(50) < LEAST - 2.0, "in about 150 ms: {} {}", at(50), at(150));
    }

    #[test]
    fn folding_springs_without_passing_and_is_caught_on_its_way() {
        let mut h = Hand::at(Pane::Open);
        h.pane = Pane::Rail;
        h.widths = vec![290.0];
        while h.frame().moving {}
        assert!(h.widths.windows(2).all(|w| w[1] <= w[0] + 1e-3 && w[1] >= RAIL), "{:?}", h.widths);
        // As a critically damped spring goes: at any time what is left of the way is
        // (1 + wt)e^-wt of it.
        for (n, w) in h.widths.iter().enumerate().skip(1).take(17) {
            let wt = 6.64 / SETTLE * (n - 1) as f32 / 120.0;
            assert!((w - RAIL - 210.0 * (1.0 + wt) * (-wt).exp()).abs() < 0.6, "frame {n}: {w}");
        }
        // Caught on its way open: from where it is, as fast as it was going, and it stays
        // open in a hand that goes on outward.
        h.pane = Pane::Open;
        for _ in 0..4 {
            h.frame();
        }
        let (was, now) = (h.widths[h.widths.len() - 2], h.c.width());
        assert!(now > RAIL + 20.0 && now < COLLAPSE, "{now}");
        h.c.grab(now + 2.0, LEAST, MOST);
        let next = h.to(now + 2.0).width;
        let after = h.to(now + 2.0).width;
        let (before, then, on) = (now - was, next - now, after - next);
        assert!((then / before - 1.0).abs() < 0.2 && on > 0.0 && on < then, "it goes on as it was: {was} {now} {next} {after}");
        for w in span(now as i32, 300) {
            h.to(w as f32 + 2.0);
            assert_eq!(h.pane, Pane::Open);
        }
    }

    #[test]
    fn what_was_in_it_is_gone_before_the_other_comes() {
        for (from, to) in [(Pane::Open, Pane::Rail), (Pane::Rail, Pane::Open)] {
            let mut h = Hand::at(from);
            h.pane = to;
            let began = h.now + 1.0 / 120.0;
            loop {
                let d = h.frame();
                let ms = ((h.now - began) * 1000.0) as f32;
                let old = d.rail == (from == Pane::Rail);
                let want = if ms < 60.0 { 1.0 - ms / 60.0 } else { ((ms - 60.0) / 90.0).min(1.0) };
                assert_eq!(old, ms < 59.9, "{ms} ms");
                assert!((d.shows - want).abs() < 0.02, "{ms} ms: {} for {want}", d.shows);
                // Laid out as it is where it is whole: nothing wraps on the way.
                assert_eq!(d.laid, if d.rail { RAIL } else { 290.0 }, "{ms} ms");
                if !d.moving {
                    assert!((150.0..400.0).contains(&ms), "{ms}");
                    break;
                }
            }
        }
    }

    #[test]
    fn it_goes_away_and_comes_back_and_is_there_at_once_when_asked() {
        let mut h = Hand::at(Pane::Open);
        h.pane = Pane::Away;
        while h.frame().moving {}
        assert_eq!(h.c.width(), 0.0);
        h.pane = Pane::Rail;
        assert!(h.frame().shows == 0.0);
        while h.frame().moving {}
        assert_eq!((h.c.width(), h.c.step(Ask { pane: Pane::Rail, open: 290.0, least: LEAST, most: MOST, window: 1280.0, now: h.now, secs: SETTLE }).shows), (RAIL, 1.0));
        // The window's own width changed, or motion reduced.
        let ask = Ask { pane: Pane::Open, open: 290.0, least: LEAST, most: MOST, window: 1300.0, now: h.now, secs: SETTLE };
        let there = h.c.step(ask);
        assert_eq!((there.width, there.shows, there.rail, there.moving), (290.0, 1.0, false, false));
        let there = h.c.step(Ask { pane: Pane::Rail, secs: 0.0, ..ask });
        assert_eq!((there.width, there.shows, there.rail, there.moving), (RAIL, 1.0, true, false));
        // A time without an end is none: there at once, not on its way for ever.
        for secs in [f32::INFINITY, f32::NAN] {
            for (pane, width) in [(Pane::Open, 290.0), (Pane::Rail, RAIL)] {
                let there = h.c.step(Ask { pane, secs, ..ask });
                assert_eq!((there.width, there.shows, there.rail, there.moving), (width, 1.0, pane == Pane::Rail, false), "{secs}");
            }
        }
        // A pointer that is nowhere moves nothing.
        h.c.grab(80.0, LEAST, MOST);
        for reach in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!((h.c.drag(Pane::Rail, reach), h.c.drag(Pane::Open, reach)), (Pane::Rail, Pane::Open));
        }
        // (No drag puts it away, however far.)
        assert_eq!(h.c.drag(Pane::Open, -500.0), Pane::Rail);
    }
}
