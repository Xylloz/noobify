use super::*;
use crate::theme::{self, Palette, contrast, luminance};

#[test]
fn oklch_goes_there_and_back() {
    for r in (0..=255).step_by(15) {
        for g in (0..=255).step_by(15) {
            for b in (0..=255).step_by(15) {
                let c = Color32::from_rgb(r as u8, g as u8, b as u8);
                let back = from_oklch(to_oklch(c));
                let off = [(c.r(), back.r()), (c.g(), back.g()), (c.b(), back.b())].map(|(a, b)| a.abs_diff(b)).into_iter().max().unwrap();
                assert!(off <= 1, "{c:?} came back {back:?}");
            }
        }
    }
    // As the paper has it: sRGB red.
    let [l, c, h] = to_oklch(Color32::from_rgb(255, 0, 0));
    assert!((l - 0.62796).abs() < 1e-3 && (c - 0.25768).abs() < 1e-3 && (h - 29.234).abs() < 0.1, "{l} {c} {h}");
}

/// Every ground and surface an accent of `p` is drawn on.
fn surfaces(p: &Palette) -> Vec<Color32> {
    let over = [Color32::BLACK, p.bg, Color32::from_gray(128), Color32::WHITE];
    over.iter().flat_map(|g| p.surfaces(*g)).collect()
}

/// The proof: round the whole circle a degree at a time, in every theme and at every
/// strength there is, over its own background, a picture and the glass, neither accent loses contrast against anything it is drawn on, what is
/// drawn on it still reads, and it never looks lighter or darker than the theme's own.
#[test]
fn no_angle_costs_any_contrast() {
    let mut drift = 0.0f32;
    let mut least = f32::MAX;
    let own = theme::THEMES.iter().filter_map(|t| Some((t.name, t.palette?)));
    let behind = theme::LISTED.into_iter().flat_map(|n| theme::Behind::ALL.map(|b| (theme::theme(n).name, theme::shown_in(n, b, &Default::default()))));
    for (name, p) in own.chain(behind) {
        let (light, grounds) = (p.light(), surfaces(&p));
        for own in [p.accent, p.accent2] {
            for (k, around) in [(1.15, true), (0.72, true), (1.1, true), (0.85, true), (1.25, false), (1.1, false)] {
                for by in 0..360 {
                    let c = turned(own, by as f32, k, around, light);
                    if light { assert!(luminance(c) <= luminance(own)) } else { assert!(luminance(c) >= luminance(own)) }
                    for on in grounds.iter().filter(|g| if light { luminance(**g) >= luminance(own) } else { luminance(**g) <= luminance(own) }) {
                        assert!(contrast(c, *on) >= contrast(own, *on) - 1e-4, "{} at {by}: {:.3} on {on:?}, its own {:.3}", name, contrast(c, *on), contrast(own, *on));
                    }
                    assert!(contrast(p.on(c), c) >= theme::TEXT_CONTRAST, "{} at {by}: what is on it", name);
                    let popup = contrast(c, p.bg);
                    if own == p.accent {
                        assert!(popup >= theme::TEXT_CONTRAST - 0.01, "{} at {by}: {popup:.2}:1 in a popup", name);
                        least = least.min(popup);
                    }
                    drift = drift.max((to_oklch(c)[0] - to_oklch(own)[0]).abs());
                    assert!(to_oklch(c)[1] <= CHROMA_MOST.max(to_oklch(own)[1]) + 0.01, "{} at {by}", name);
                }
            }
        }
    }
    eprintln!("OKLCH sweep: 0..360 in every theme, least accent contrast {least:.2}:1, lightness moved by {drift:.3} at most");
    assert!(drift < 0.12, "{drift}");
}

/// What a bare turn at one lightness would do: it is the little put back that holds the
/// contrast, so without it the proof above would fail.
#[test]
fn a_bare_turn_would_lose_contrast() {
    let lost = theme::THEMES.iter().filter_map(|t| t.palette).filter(|p| !p.light()).any(|p| {
        let [l, c, h] = to_oklch(p.accent);
        (0..360).any(|by| luminance(from_oklch([l, c.min(CHROMA_MOST), h + by as f32])) < luminance(p.accent) - 0.01)
    });
    assert!(lost);
}

fn run(motion: ColorMotion, party: bool, secs: f32, beat_every: f32) -> Vec<Turn> {
    let mut g = Going::START;
    let dt = 1.0 / 60.0;
    (0..(secs / dt) as usize)
        .map(|n| {
            let since = (n as f32 * dt) % beat_every;
            g.step(dt, (-since * 7.0).exp(), 0.6, motion, party)
        })
        .collect()
}

#[test]
fn each_way_moves_as_it_says() {
    let of = |way, vivid| ColorMotion { way, vivid, ..Default::default() };
    assert!(run(of(Way::Static, true), false, 3.0, 0.5).iter().all(|t| *t == Turn::NONE));
    for vivid in [false, true] {
        let sway = run(of(Way::Breathe, vivid), false, 20.0, 0.5);
        let most = sway.iter().map(|t| t.by.abs()).fold(0.0, f32::max);
        assert!(most > 5.0 && most <= if vivid { 46.0 } else { 20.0 }, "{most}");
    }
    let round = run(of(Way::Cycle, true), false, 30.0, 0.5);
    assert!(round.last().unwrap().by > 360.0, "once round and on");
    // A step to a beat, and none without one.
    let steps = |every| run(of(Way::Step, true), false, 6.0, every).last().unwrap().by;
    assert!((steps(0.5) - 12.0 * 42.0).abs() < 45.0, "{}", steps(0.5));
    assert!(steps(100.0) <= 42.5);
    // Party goes round quickly, and quicker with kicks.
    let party = |every| run(ColorMotion::default(), true, 6.0, every).last().unwrap().by;
    assert!(party(0.5) > party(100.0) + 300.0 && party(100.0) > 300.0);
}

/// Switched off, the colours ease back to the theme's own and are then exactly those.
#[test]
fn switched_off_they_are_the_themes_own() {
    let mut g = Going::START;
    for _ in 0..300 {
        g.step(1.0 / 60.0, 0.5, 0.5, ColorMotion::default(), true);
    }
    let mut far = f32::MAX;
    for _ in 0..40 {
        let t = g.step(1.0 / 60.0, 0.0, 0.0, ColorMotion::default(), false);
        assert!(t.by.abs() <= far + 1e-3);
        far = t.by.abs();
    }
    assert_eq!(g.step(1.0 / 60.0, 0.0, 0.0, ColorMotion::default(), false), Turn::NONE);
    let c = Color32::from_rgb(12, 200, 90);
    assert_eq!(Turn::NONE.of(c, false), c);
}

#[test]
fn five_quick_clicks_and_no_fewer() {
    let (t, ms) = (std::time::Instant::now(), std::time::Duration::from_millis);
    let mut c = Clicks::default();
    assert_eq!((0..10).map(|n| c.click(t + ms(200 * n))).collect::<Vec<_>>(), [false, false, false, false, true, false, false, false, false, true]);
    // Slowly, never.
    let mut c = Clicks::default();
    assert!((0..20).all(|n| !c.click(t + ms(600 * n))));
}

#[test]
fn a_motion_that_makes_no_sense_is_none() {
    let read = |json: &str| serde_json::from_str::<ColorMotion>(json).unwrap_or_else(|e| panic!("{json}: {e}"));
    for junk in ["null", "7", "[]", r#"{"way": 3, "speed": "fast", "vivid": 1}"#] {
        assert!(read(junk).is_default(), "{junk}");
    }
    assert_eq!(read(r#"{"way": "cycle", "speed": 9000, "vivid": true}"#), ColorMotion { way: Way::Cycle, speed: 100, vivid: true });
    for way in Way::ALL {
        let kept = ColorMotion { way, speed: 77, vivid: true };
        assert_eq!(read(&serde_json::to_string(&kept).unwrap()), kept);
    }
}

/// With motion reduced nothing moves, at once: not from a turn half way round, not in Party
/// Mode, and it starts afresh after.
#[test]
fn with_motion_reduced_the_colours_rest() {
    let on = |still: bool| crate::theme::tests::STILL_HERE.set(Some(still));
    let turned = Turn { by: 90.0, chroma: 1.0, around: true };
    let half_way = || (Going { near: 1.0, last: turned, ..Going::START }, None);
    on(false);
    let mut going = half_way();
    assert_eq!(step_of(&mut going), turned, "it was moving");
    assert!(may_move(true, Way::Static) && may_move(false, Way::Cycle) && !may_move(false, Way::Static));
    on(true);
    let mut going = half_way();
    assert_eq!(step_of(&mut going), Turn::NONE);
    assert!(going.0.near == 0.0 && going.1.is_none(), "{going:?}");
    assert!(!may_move(true, Way::Cycle));
}

/// What is no number changes nothing, then or after.
#[test]
fn no_number_turns_no_colour() {
    let c = Color32::from_rgb(100, 150, 255);
    for (by, k) in [(f32::NAN, 1.0), (10.0, f32::NAN), (f32::INFINITY, 1.0)] {
        for light in [false, true] {
            assert_eq!(turned(c, by, k, true, light), c);
        }
    }
    let mut g = Going::START;
    for party in [false, true] {
        for v in [f32::NAN, f32::INFINITY] {
            g.step(v, v, v, ColorMotion { way: Way::Breathe, ..Default::default() }, party);
        }
        let t = g.step(1.0 / 60.0, 0.5, 0.5, ColorMotion { way: Way::Breathe, ..Default::default() }, party);
        assert!(t.by.is_finite() && t.chroma.is_finite() && g.swell.is_finite(), "{g:?}");
    }
}
