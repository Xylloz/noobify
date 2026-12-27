use super::*;
use crate::theme::VizInk;
use eframe::egui::{self, pos2};

fn tint() -> Tint {
    Tint::of(&VizInk::on(Color32::from_rgb(18, 18, 22)), Color32::WHITE, |_| Color32::from_rgb(90, 140, 255))
}

fn played(secs: f64, still: bool) -> Phase {
    let (mut phase, mut ear) = (Phase::default(), Ear::default());
    let bars = [0.6; 96];
    for n in 0..(secs * 60.0) as usize {
        let now = 5.0 + n as f64 / 60.0;
        let heard = ear.imagine(&bars, if n % 30 < 4 { 1.0 } else { 0.0 }, now, 1.0 / 60.0);
        phase.step(now, 1.0 / 60.0, &heard, &ear, still);
    }
    phase
}

fn mesh(phase: &Phase, area: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    phase.build(&mut mesh, area, &tint(), 1.0);
    mesh
}

fn seen(m: &Mesh, least: u8) -> Rect {
    m.vertices.iter().filter(|v| v.color.a() > least).fold(Rect::NOTHING, |r, v| r.union(Rect::from_min_max(v.pos, v.pos)))
}

/// In every window, from the strip under the lyrics to a tall phone-like one: the figure is
/// the picture and no small thing in the middle of it, and stands whole with air around it.
#[test]
fn it_stands_whole_in_every_shape_of_window() {
    let phase = played(6.0, false);
    for size in [vec2(1130.0, 190.0), vec2(1200.0, 250.0), vec2(1600.0, 900.0), vec2(2560.0, 1080.0), vec2(800.0, 600.0), vec2(420.0, 1100.0), vec2(560.0, 62.0)] {
        let area = Rect::from_min_size(pos2(40.0, 20.0), size);
        let m = mesh(&phase, area);
        assert!(m.is_valid() && m.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()), "{size:?}");
        let (line, all) = (seen(&m, 60), seen(&m, 8));
        let wide = line.width() / size.x;
        assert!((0.36..0.66).contains(&wide), "{size:?}: {wide} of its width");
        assert!(all.width() < size.x * 0.9 && all.height() < size.y * 0.98, "{size:?}: no air around {all:?}");
    }
}

/// A kick draws the figure out sideways by a good part, whatever is in it; nothing else does.
#[test]
fn a_kick_draws_it_out() {
    let wide = |kick: f32, heavy: f32| {
        let (mut phase, ear) = (Phase::default(), Ear::default());
        (0..8).for_each(|n| phase.step(1.0 + n as f64 / 60.0, 1.0 / 60.0, &Heard { kick, heavy, low_hit: 1.0, ..Heard::SILENCE }, &ear, false));
        seen(&mesh(&phase, Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 250.0))), 60).width()
    };
    let (rest, between, kick) = (wide(0.0, 0.0), wide(0.0, 1.0), wide(1.0, 1.0));
    assert!(kick > 1.2 * between && between > 1.05 * rest, "{rest}, {between} between two kicks, {kick}");
}

/// One sound on both sides, which would be a bare line, is drawn as a round figure; and a
/// wide one is at least as round.
#[test]
fn mono_has_a_form_of_its_own() {
    let spread = |figure: &[Vec2; FIGURE]| {
        let wide = |f: fn(&Vec2) -> f32| figure.iter().map(f).fold(f32::MIN, f32::max) - figure.iter().map(f).fold(f32::MAX, f32::min);
        wide(|p| p.x).min(wide(|p| p.y))
    };
    let mut phase = Phase::default();
    let ear = Ear::sounding(48_000.0, |t| { let v = (t * 150.0 * TAU).sin() * 0.5; (v, v) });
    phase.heard = Heard { alive: 1.0, width: 0.0, period: 320.0, gain: 2.0, ..Heard::SILENCE };
    (0..60).for_each(|_| phase.draw_figure(&ear, 1.0, 1.0 / 60.0));
    assert!(spread(&phase.figure) > 0.8, "mono is {} wide", spread(&phase.figure));
}

/// Silence is a figure too, and it moves.
#[test]
fn silence_is_a_slow_figure() {
    let (mut phase, ear) = (Phase::default(), Ear::default());
    phase.step(1.0, 0.016, &Heard::SILENCE, &ear, false);
    let before = phase.figure;
    phase.step(1.0 + 1.0 / 60.0, 0.016, &Heard::SILENCE, &ear, false);
    let most = before.iter().zip(&phase.figure).map(|(a, b)| (*a - *b).length()).fold(0.0, f32::max);
    assert!(before.iter().any(|p| p.length() > 0.4) && most > 0.0 && most < 0.01, "{most}");
}

/// Between two words, where there is all but nothing to draw, it is the knot of silence and
/// not a dot.
#[test]
fn it_never_shrinks_to_a_dot() {
    let mut phase = Phase { heard: Heard { alive: 1.0, gain: 2.0, ..Heard::SILENCE }, ..Phase::default() };
    let said = |loud: f32| Ear::sounding(48_000.0, move |t| { let v = (t * 150.0 * TAU).sin() * loud; (v, v) });
    let (word, ear) = (said(0.5), said(0.002));
    (0..60).for_each(|_| phase.draw_figure(&word, 1.0, 1.0 / 60.0));
    for n in 0..60 {
        phase.draw_figure(&ear, 1.0, 1.0 / 60.0);
        let large = phase.figure.iter().map(|p| p.length()).fold(0.0, f32::max);
        assert!(large > 0.25, "frame {n}: {large}");
    }
}

/// A pause between two words, or after them, is no flicker: the figure goes over into the
/// knot slowly, and no word throws it back in one frame.
#[test]
fn a_pause_between_words_is_no_flicker() {
    let mut phase = Phase { heard: Heard { alive: 1.0, gain: 2.0, ..Heard::SILENCE }, ..Phase::default() };
    let said = |loud: f32| Ear::sounding(48_000.0, move |t| { let v = (t * 150.0 * TAU).sin() * loud; (v, v) });
    let (word, pause) = (said(0.5), said(0.0));
    (0..60).for_each(|_| phase.draw_figure(&word, 1.0, 1.0 / 60.0));
    for n in 0..40 {
        let was = phase.figure;
        // (A tenth of a second of nothing, then the word again.)
        phase.draw_figure(if n % 20 < 6 { &pause } else { &word }, 1.0, 1.0 / 60.0);
        let most = was.iter().zip(&phase.figure).map(|(a, b)| (*a - *b).length()).fold(0.0, f32::max);
        assert!(most < 0.2, "frame {n}: {most}");
    }
}

/// With motion turned down nothing strikes and nothing trails.
#[test]
fn turned_down_it_only_breathes() {
    let phase = played(4.0, true);
    assert_eq!((phase.heard.hit, phase.swell, phase.own), (0.0, 0.0, 0.0));
    let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 450.0));
    assert!(mesh(&phase, area).vertices.len() < mesh(&played(4.0, false), area).vertices.len());
}

/// A voice in the middle, with nothing but a trace beside it, is as wide a figure as a wide
/// mix: each way it is as large as the picture has room for.
#[test]
fn it_is_wide_whatever_the_mix() {
    for beside in [0.0, 0.02, 0.5] {
        let mut phase = Phase { heard: Heard { alive: 1.0, width: beside, period: 320.0, gain: 2.0, ..Heard::SILENCE }, ..Phase::default() };
        let ear = Ear::sounding(48_000.0, |t| { let (v, w) = ((t * 150.0 * TAU).sin() * 0.5, (t * 225.0 * TAU).sin() * 0.5 * beside); (v + w, v - w) });
        (0..60).for_each(|_| phase.draw_figure(&ear, 1.0, 1.0 / 60.0));
        let wide = phase.figure.iter().map(|p| p.x.abs()).fold(0.0, f32::max);
        assert!((0.6..1.0).contains(&wide), "{beside}: {wide}");
    }
}

/// Once it is running, drawing it makes nothing new: the same meshes over again.
/// (Each with more room than it needs, which is still there after only if its memory was
/// kept: memory let go of and asked for again is often the same place by chance.)
#[test]
fn the_meshes_are_used_again() {
    const ROOM: usize = 100_000;
    let mut phase = played(3.0, false);
    for mesh in &mut phase.meshes {
        let mesh = Arc::make_mut(mesh);
        mesh.vertices.reserve(ROOM);
        mesh.indices.reserve(ROOM);
    }
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 450.0));
    let mut at = Vec::new();
    for n in 0..12 {
        let mut out = ctx.run_ui(egui::RawInput { time: Some(n as f64), screen_rect: Some(area), ..Default::default() }, |ui| phase.draw(ui.painter(), area, &tint()));
        out.textures_delta.clear();
        drop(out);
        if n >= 6 {
            at.push(phase.meshes.iter().map(|m| m.vertices.as_ptr() as usize).collect::<Vec<_>>());
        }
    }
    assert!(at.windows(2).all(|w| w[0] == w[1]), "{at:?}");
    for mesh in &phase.meshes {
        let (vertices, indices) = (mesh.vertices.capacity(), mesh.indices.capacity());
        assert!(!mesh.vertices.is_empty() && vertices >= ROOM && indices >= ROOM, "room for {vertices} vertices and {indices} indices left");
    }
}

/// Non-finite and negative time steps neither poison `Phase` nor move it backwards.
#[test]
fn step_ignores_nan_and_negative_time_steps() {
    let mut phase = played(1.0, false);
    let ear = Ear::default();
    let before_fig = phase.figure;
    let before_swell = phase.swell;
    for bad_dt in [f32::NAN, -0.1, f32::NEG_INFINITY] {
        phase.step(6.0, bad_dt, &Heard { kick: 1.0, alive: 1.0, body: 0.8, ..Heard::SILENCE }, &ear, false);
        assert!(phase.swell.is_finite() && (phase.swell - before_swell).abs() < 1e-6, "dt={bad_dt}: swell={}", phase.swell);
        assert!(phase.figure.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "dt={bad_dt}: non-finite figure");
        let drift = phase.figure.iter().zip(&before_fig).map(|(a, b)| (*a - *b).length()).fold(0.0, f32::max);
        assert!(drift < 0.05, "dt={bad_dt}: jumped by {drift}");
    }
}
