//! Changes under the visualiser, frame by frame: every frame is drawn into a small picture
//! and held against the one before it. Nothing may jump, nothing may flash. (The sound is
//! held still, so all that moves in these pictures is the change itself.)

use super::*;
use crate::scenes::{AURORA, CLASSIC, PHASE, STAGE};
use eframe::egui::{self, Mesh, Pos2, pos2, vec2};

const W: usize = 240;
const H: usize = 135;
const FRAME: f64 = 1.0 / 60.0;

type Picture = Vec<[f32; 3]>;

/// `mesh` drawn over `picture`, its corners' colours blended across each triangle.
fn fill(picture: &mut Picture, mesh: &Mesh, clip: Rect) {
    let edge = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    for t in mesh.indices.chunks_exact(3) {
        let v = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
        let all = edge(v[0].pos, v[1].pos, v[2].pos);
        if all.abs() < 1e-6 {
            continue;
        }
        let reach = Rect::from_points(&v.map(|v| v.pos)).intersect(clip);
        for y in (reach.top().floor().max(0.0) as usize)..(reach.bottom().ceil().clamp(0.0, H as f32) as usize) {
            for x in (reach.left().floor().max(0.0) as usize)..(reach.right().ceil().clamp(0.0, W as f32) as usize) {
                let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
                let share = [edge(v[1].pos, v[2].pos, p) / all, edge(v[2].pos, v[0].pos, p) / all, edge(v[0].pos, v[1].pos, p) / all];
                if share.iter().any(|s| *s < 0.0) || !clip.contains(p) {
                    continue;
                }
                let part = |f: fn(&Color32) -> u8| (0..3).map(|i| share[i] * f(&v[i].color) as f32).sum::<f32>();
                let (over, left) = ([part(|c| c.r()), part(|c| c.g()), part(|c| c.b())], 1.0 - part(|c| c.a()) / 255.0);
                let at = &mut picture[y * W + x];
                *at = std::array::from_fn(|c| at[c] * left + over[c]);
            }
        }
    }
}

/// One thing the visualiser is asked for: a look, the theme's ground, a song's colours.
#[derive(Clone, Copy, PartialEq)]
struct Asked {
    look: u8,
    ground: Color32,
    color: Color32,
}

const NIGHT: Color32 = Color32::from_rgb(18, 18, 22);
const PAPER: Color32 = Color32::from_rgb(244, 242, 238);
const BLUE: Color32 = Color32::from_rgb(90, 140, 255);
const AMBER: Color32 = Color32::from_rgb(255, 150, 60);

fn tint_of(a: &Asked) -> Tint {
    Tint::of(&VizInk::on(a.ground), a.color, |k| mix(a.color, Color32::from_rgb(240, 90, 160), k * 0.5))
}

/// The frames of `secs` seconds in which `asked` (the time in, what is wanted then) changes
/// under a steady sound. The window's own ground stays as it is at first: it has its own
/// fade, and here only the visualiser's is looked at.
/// With `cut` every change is made at once, as it was before there was a `Flow`.
fn film(secs: f64, cut: bool, asked: impl Fn(f64) -> Asked) -> Vec<Picture> {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
    let bars: Vec<f32> = (0..96).map(|i| 0.75 * (1.0 - i as f32 / 110.0) * (0.75 + 0.25 * (i as f32 * 0.7).sin())).collect();
    let mut flow = Flow::default();
    let ground = asked(0.0).ground;
    let mut last = asked(0.0);
    // (A second before the first: what eases in the scene itself has settled by then.)
    (-90..(secs / FRAME) as i32)
        .filter_map(|n| {
            let at = n as f64 * FRAME;
            let input = egui::RawInput { time: Some(10.0 + at), screen_rect: Some(area), ..Default::default() };
            let a = asked(at.max(0.0));
            if cut && a != last {
                // (Begun afresh it is there at once; its own easing is left as it was.)
                flow = Flow { scene: flow.scene.clone(), phase: flow.phase.clone(), ear: flow.ear.clone(), heard_at: flow.heard_at, ..Flow::default() };
            }
            last = a;
            let mut out = ctx.run_ui(input, |ui| {
                let sound = Sound { bars: &bars, peaks: &bars, beat: 0.0, made_up: true };
                flow.draw(ui, area, a.look, &sound, &tint_of(&a));
            });
            out.textures_delta.clear();
            let shapes = ctx.tessellate(out.shapes, 1.0);
            (n >= 0).then(|| {
                let mut picture = vec![[ground.r() as f32, ground.g() as f32, ground.b() as f32]; W * H];
                for shape in shapes {
                    if let egui::epaint::Primitive::Mesh(mesh) = shape.primitive {
                        fill(&mut picture, &mesh, shape.clip_rect);
                    }
                }
                picture
            })
        })
        .collect()
}

fn light(p: &Picture) -> f32 {
    p.iter().map(|c| (c[0] + c[1] + c[2]) / 3.0).sum::<f32>() / p.len() as f32
}

/// The most two neighbouring frames differ: on average, and in the block of 15 by 15 points
/// that differs most (both of 255).
fn most_between(frames: &[Picture]) -> (f32, f32) {
    let (mut whole, mut block) = (0.0f32, 0.0f32);
    for two in frames.windows(2) {
        let mut blocks = vec![0.0f32; (W / 15) * (H / 15)];
        for (i, (a, b)) in two[0].iter().zip(&two[1]).enumerate() {
            let off = (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>() / 3.0;
            blocks[(i / W / 15) * (W / 15) + i % W / 15] += off / 225.0;
        }
        whole = whole.max(blocks.iter().sum::<f32>() / blocks.len() as f32);
        block = block.max(blocks.iter().copied().fold(0.0, f32::max));
    }
    (whole, block)
}

/// Checks the film of `asked`: no frame far from the one before it, the brightness never
/// outside what the states on the way have, and at the end nothing left of the way there.
fn flows(what: &str, secs: f64, states: &[Asked], asked: impl Fn(f64) -> Asked) {
    let frames = film(secs, false, &asked);
    let (whole, block) = most_between(&frames);
    println!("{what}: {whole:.2} on average, {block:.2} in one block");
    let (_, jump) = most_between(&film(secs, true, &asked));
    println!("{what}, cut: {jump:.2} in one block");
    // (A look that moves by itself may move as much on its way in.)
    let own = states.iter().map(|s| most_between(&film(0.3, false, |_| *s)).1).fold(0.0, f32::max);
    let limit = 6.0 + own;
    println!("{what}: {own:.2} in one block with nothing changing");
    assert!(jump > 1.5 * limit, "{what}: the limit would let a cut pass ({jump:.2})");
    assert!(whole < 2.5, "{what}: a frame is {whole:.2} from the one before it");
    assert!(block < limit, "{what}: a block jumps by {block:.2}");
    let ends: Vec<f32> = states.iter().map(|s| light(film(0.05, false, |_| *s).last().unwrap()) - light(&ground_only(s)) + light(&ground_only(&states[0]))).collect();
    let (low, high) = (ends.iter().copied().fold(f32::MAX, f32::min), ends.iter().copied().fold(f32::MIN, f32::max));
    let same_ground = states.iter().all(|s| s.ground == states[0].ground);
    for (n, f) in frames.iter().enumerate().filter(|_| same_ground) {
        let l = light(f);
        assert!(l > low - 2.0 && l < high + 2.0, "{what}: frame {n} flashes ({l:.1}, outside {low:.1} to {high:.1})");
    }
}

fn ground_only(a: &Asked) -> Picture {
    vec![[a.ground.r() as f32, a.ground.g() as f32, a.ground.b() as f32]; W * H]
}

const A: Asked = Asked { look: AURORA, ground: NIGHT, color: BLUE };

#[test]
fn a_new_look_flows_in() {
    for to in [STAGE, CLASSIC, PHASE, OFF] {
        let b = Asked { look: to, ..A };
        flows(&format!("aurora to {to}"), 1.6, &[A, b], |t| if t < 0.2 { A } else { b });
    }
}

#[test]
fn a_new_song_and_theme_flow_in() {
    for look in [STAGE, AURORA, CLASSIC] {
        let a = Asked { look, ..A };
        let song = Asked { color: AMBER, ..a };
        flows(&format!("a song under look {look}"), 1.6, &[a, song], |t| if t < 0.2 { a } else { song });
        let theme = Asked { ground: PAPER, color: AMBER, ..a };
        flows(&format!("a theme under look {look}"), 1.6, &[a, theme], |t| if t < 0.2 { a } else { theme });
    }
}

/// Stepped through faster than any of it fades, and back to where it began.
#[test]
fn changes_on_top_of_changes_only_bend_the_way() {
    let looks = [STAGE, CLASSIC, AURORA, OFF, PHASE, AURORA, CLASSIC, AURORA];
    let states: Vec<Asked> = looks.iter().enumerate().map(|(i, l)| Asked { look: *l, ground: NIGHT, color: if i % 2 == 0 { AMBER } else { BLUE } }).collect();
    flows("eight changes in a second", 2.4, &states, |t| states[((t / 0.12) as usize).min(states.len() - 1)]);
}

/// A change that comes after the window has rested is seen on its way too; one that came while
/// something else was shown isn't.
#[test]
fn a_change_after_a_rest_flows_in_too() {
    let ctx = egui::Context::default();
    let bars = [0.6; 96];
    let mut flow = Flow::default();
    let mut frame = |time: f64, look: Option<u8>| {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
        let input = egui::RawInput { time: Some(time), screen_rect: Some(area), ..Default::default() };
        ctx.run_ui(input, |ui| {
            if let Some(look) = look {
                flow.draw(ui, area, look, &Sound { bars: &bars, peaks: &bars, beat: 0.0, made_up: true }, &tint_of(&A));
            }
        })
        .textures_delta
        .clear();
        flow.shares[place(STAGE)].at
    };
    frame(10.0, Some(AURORA));
    assert!(frame(25.0, Some(STAGE)) < 0.05, "there at once after a rest");
    for n in 0..120 {
        frame(25.0 + n as f64 * FRAME, None);
    }
    frame(27.0, Some(AURORA));
    assert_eq!(frame(27.1, Some(AURORA)), 0.0);
}

/// The way there is the same at 30, 60 and 144 frames a second.
#[test]
fn a_glide_goes_by_the_clock() {
    let at = |fps: usize| {
        let mut g = Glide::default();
        (0..fps / 2).for_each(|_| g.step(1.0, 1.0 / fps as f32, 1.0));
        g.at
    };
    assert!((at(30) - at(60)).abs() < 1e-3 && (at(60) - at(144)).abs() < 1e-3);
    assert!(at(60) > 0.8 && at(60) < 1.0, "never past where it goes");
    let mut g = Glide::default();
    g.step(1.0, FRAME as f32, 0.0);
    assert_eq!(g.at, 1.0, "with motion turned down it is there at once");
}

/// The scenes go on over a change rather than beginning again: a look that comes back is
/// as far on as if it had never gone.
#[test]
fn a_look_goes_on_while_it_is_away() {
    let bars = [0.6; 96];
    let sound = Sound { bars: &bars, peaks: &bars, beat: 0.0, made_up: true };
    let (mut stayed, mut went) = (Flow::default(), Flow::default());
    for n in 0..120 {
        let now = n as f64 * FRAME;
        stayed.step(now, AURORA, &sound, &tint_of(&A));
        went.step(now, if (30..60).contains(&n) { STAGE } else { AURORA }, &sound, &tint_of(&A));
    }
    assert_eq!(stayed.scene.levels(), went.scene.levels());
}

/// Once Liquid Horizon times out to Harmonic Phase, waiting ends and silence asks for no
/// more redraws.
#[test]
fn horizon_stops_asking_for_redraws_after_timeout() {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
    let mut flow = Flow::default();
    let sound = Sound { bars: &[], peaks: &[], beat: 0.0, made_up: true };
    let tint = tint_of(&A);
    let mut repaints_after = 0usize;
    for n in 0..240 {
        let t = 10.0 + n as f64 * FRAME;
        let input = egui::RawInput { time: Some(t), screen_rect: Some(area), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| flow.draw(ui, area, HORIZON, &sound, &tint));
        out.textures_delta.clear();
        if n >= 210 {
            let delay = out.viewport_output.get(&egui::ViewportId::ROOT).map_or(std::time::Duration::MAX, |v| v.repaint_delay);
            if delay < std::time::Duration::from_secs(60) {
                repaints_after += 1;
            }
        }
    }
    assert!(flow.horizon.failed() && flow.waiting.is_none());
    assert_eq!(repaints_after, 0, "still asked for {repaints_after} redraws in silence after timeout");
}

/// Zero-width and zero-height viewports draw nothing and never divide by zero.
#[test]
fn zero_size_viewports_do_not_panic() {
    let ctx = egui::Context::default();
    let bars = [0.6; 96];
    let sound = Sound { bars: &bars, peaks: &bars, beat: 0.8, made_up: true };
    let tint = tint_of(&A);
    for look in [AURORA, STAGE, CLASSIC, PHASE] {
        let mut flow = Flow::default();
        for (n, size) in [vec2(0.0, 0.0), vec2(0.0, 100.0), vec2(100.0, 0.0)].into_iter().enumerate() {
            let area = Rect::from_min_size(Pos2::ZERO, size);
            let input = egui::RawInput { time: Some(10.0 + n as f64 * FRAME), screen_rect: Some(area), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| flow.draw(ui, area, look, &sound, &tint));
            out.textures_delta.clear();
            let shapes = ctx.tessellate(out.shapes, 1.0);
            for shape in shapes {
                if let egui::epaint::Primitive::Mesh(mesh) = shape.primitive {
                    assert!(mesh.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()));
                }
            }
        }
    }
}

/// Non-finite and negative time steps neither poison `Glide` nor jump it backwards.
#[test]
fn glide_ignores_nan_and_negative_time_steps() {
    let mut g = Glide::set(0.2);
    g.step(1.0, -0.1, 0.9);
    assert_eq!(g.at, 0.2, "negative dt moved glide to {}", g.at);
    g.step(1.0, f32::NAN, 0.9);
    assert_eq!(g.at, 0.2, "NaN dt moved glide to {}", g.at);
    g.step(1.0, f32::INFINITY, 0.9);
    assert_eq!(g.at, 0.2, "inf dt moved glide to {}", g.at);
    g.step(1.0, 1.0 / 60.0, 0.9);
    assert!(g.at > 0.2 && g.at < 1.0 && g.at.is_finite());
}

impl Flow {
    /// Moves on to `now`, asked for look `style`: the look it is on its way to.
    pub fn look_after(&mut self, now: f64, style: u8) -> u8 {
        self.step(now, style, &Sound { bars: &[], peaks: &[], beat: 0.0, made_up: true }, &tint_of(&A));
        self.look
    }
}

/// Whatever clock and sound a frame brings (none, broken, backwards, hours later), every look
/// draws only finite marks, and is itself again once they are good.
#[test]
fn every_look_survives_a_broken_clock_and_a_broken_sound() {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
    let good = [0.6; 96];
    let tint = tint_of(&A);
    // Frame `n` of good time and good sound: how many marks it has, all of them finite.
    let draw = |flow: &mut Flow, n: i32, look: u8, what: &str| {
        let sound = Sound { bars: &good, peaks: &good, beat: 0.8, made_up: true };
        let input = egui::RawInput { time: Some(10.0 + n as f64 * FRAME), screen_rect: Some(area), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| flow.draw(ui, area, look, &sound, &tint));
        out.textures_delta.clear();
        let mut marks = 0;
        for shape in ctx.tessellate(out.shapes, 1.0) {
            if let egui::epaint::Primitive::Mesh(mesh) = shape.primitive {
                assert!(mesh.vertices.iter().all(|v| v.pos.x.is_finite() && v.pos.y.is_finite()), "look {look}, {what}: a mark at no place");
                marks += mesh.vertices.len();
            }
        }
        marks
    };
    const BAD: [f32; 4] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0];
    let clocks = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, 9e6];
    for look in LOOKS.map(|l| l.0) {
        let mut usual = Flow::default();
        for n in 0..180 {
            draw(&mut usual, n, look, "as usual");
        }
        let spoils = clocks.map(|now| (format!("clock {now}"), now, 0.6, 0.8)).into_iter();
        let spoils = spoils.chain(BAD.map(|v| (format!("bars {v}"), 10.5, v, 0.8))).chain(BAD.map(|v| (format!("beat {v}"), 10.5, 0.6, v)));
        for (what, now, bar, beat) in spoils {
            let mut flow = Flow::default();
            for n in 0..30 {
                draw(&mut flow, n, look, &what);
            }
            let bars = [bar; 96];
            flow.step(now, look, &Sound { bars: &bars, peaks: &bars, beat, made_up: true }, &tint);
            // (Drawn as the broken moment left it, then on for as long as `usual` was.)
            let broken_at = flow.at;
            flow.frame = Some(ctx.cumulative_frame_nr());
            draw(&mut flow, 30, look, &what);
            assert_eq!(flow.at, broken_at, "look {look}, {what}: a good moment was drawn in place of the broken one");
            let marks = (31..180).map(|n| draw(&mut flow, n, look, &what)).last().unwrap();
            assert!(look == OFF || marks > 0, "look {look}, {what}: nothing is drawn any more");
            let off = flow.scene.levels().iter().zip(usual.scene.levels()).map(|(a, b)| (a - b).abs()).fold(0.0, |most: f32, d| if d.is_finite() { most.max(d) } else { f32::MAX });
            assert!(off < 0.01, "look {look}, {what}: still {off} away from what it hears");
            assert!(flow.scene.beat_now() > 0.7, "look {look}, {what}: the beat is gone");
            assert!(flow.heard_at.is_none_or(f64::is_finite) && flow.at.is_some_and(f64::is_finite) && flow.waiting.is_none_or(f64::is_finite), "look {look}, {what}: the clock stays broken");
        }
    }
}
