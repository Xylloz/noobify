use super::*;
use std::f32::consts::TAU;
use crate::ear::BANDS;
use crate::theme::{VizInk, contrast, over};
use crate::theme::contrast_tests::shown;
use eframe::egui::epaint::Primitive;
use eframe::egui::{self};

const DRAWN: [BarVizKind; 5] = [Wave, Bars, LiquidHorizon, Pulse, VuMatrix];
const TRACE: usize = crate::ear::TRACE;

/// A second of something heard: as loud as sound gets at `loud` 1, everything struck at once.
pub(crate) struct Sounding {
    heard: Heard,
    bars: Vec<f32>,
    left: Vec<f32>,
    right: Vec<f32>,
    beat: f32,
}

impl Sounding {
    pub(crate) fn at(loud: f32) -> Self {
        let wave = |lag: f32| (0..TRACE).map(|i| ((i as f32 / 436.0 + lag) * TAU).sin().signum() * loud).collect();
        Self {
            heard: Heard { left: [loud; BANDS], right: [loud; BANDS], hit: loud, low_hit: loud, high_hit: loud, kick: loud, heavy: loud, bass: loud, body: loud, bright: 0.5, width: 0.5, alive: loud.min(1.0), period: 436.0, gain: 1.0 },
            bars: vec![loud; 96],
            left: wave(0.0),
            right: wave(0.1),
            beat: loud,
        }
    }

    fn audio(&self, now: f64) -> Audio<'_> {
        Audio { now, bars: &self.bars, beat: self.beat, heard: &self.heard, trace: (&self.left, &self.right), still: false }
    }
}

/// `shape` in `area`, over `ground`, as the graphics card would put it together.
fn picture(area: Rect, ground: Color32, shape: Shape) -> Vec<Color32> {
    let ctx = egui::Context::default();
    let mut shape = Some(shape);
    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, area.max.to_vec2())), ..Default::default() }, |ui| {
        if let Some(shape) = shape.take() {
            ui.painter().add(shape);
        }
    });
    out.textures_delta.clear();
    let (w, h) = (area.width() as usize, area.height() as usize);
    let mut px = vec![ground; w * h];
    for p in ctx.tessellate(out.shapes, 1.0) {
        let Primitive::Mesh(mesh) = p.primitive else { continue };
        for t in mesh.indices.chunks(3) {
            let mut v = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize]);
            // How far `at` is to one side of the line from `p` to `q`: the very same number,
            // turned over, for the line from `q` to `p`.
            let past = |p: Pos2, q: Pos2, at: Pos2| {
                let (p, q, turn) = if (p.x, p.y) < (q.x, q.y) { (p, q, 1.0) } else { (q, p, -1.0) };
                turn * ((q - p).x * (at - p).y - (q - p).y * (at - p).x)
            };
            if past(v[0].pos, v[1].pos, v[2].pos) < 0.0 {
                v.swap(1, 2);
            }
            let [a, b, c] = v.map(|v| v.pos);
            let whole = past(a, b, c);
            if whole < 1e-6 {
                continue;
            }
            let (x0, x1) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
            let (y0, y1) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
            for y in ((y0 - area.top()).floor().max(0.0) as usize)..((y1 - area.top()).ceil().clamp(0.0, h as f32) as usize) {
                for x in ((x0 - area.left()).floor().max(0.0) as usize)..((x1 - area.left()).ceil().clamp(0.0, w as f32) as usize) {
                    let at = area.min + vec2(x as f32 + 0.5, y as f32 + 0.5);
                    // (A place on the line between two triangles is one's only, as it is to
                    // a graphics card.)
                    let part = |p: Pos2, q: Pos2| {
                        let k = past(p, q, at);
                        (k > 0.0 || k == 0.0 && (p.y > q.y || p.y == q.y && p.x < q.x)).then_some(k / whole)
                    };
                    let (Some(kc), Some(ka), Some(kb)) = (part(a, b), part(b, c), part(c, a)) else { continue };
                    let f = |i: usize| (v[0].color[i] as f32 * ka + v[1].color[i] as f32 * kb + v[2].color[i] as f32 * kc).round() as u8;
                    let top = Color32::from_rgba_premultiplied(f(0), f(1), f(2), f(3));
                    px[y * w + x] = over(top, px[y * w + x]);
                }
            }
        }
    }
    px
}

/// One place each kind of colour can come from: a theme's own accents, or a song's.
fn tints(p: &crate::theme::Palette, ground: Color32) -> Vec<Tint> {
    let ink = VizInk::on(ground);
    let mut all = vec![Tint::of(&ink, p.accent, |k| p.accent.lerp_to_gamma(p.accent2, k))];
    for hue in 0..6 {
        let c = |h: f32| Color32::from(egui::ecolor::Hsva::new((hue as f32 / 6.0 + h) % 1.0, 0.85, 1.0, 1.0));
        all.push(Tint::of(&ink, c(0.0), |k| c(0.0).lerp_to_gamma(c(0.2), k)));
    }
    all
}

/// The strip as the player bar has it: 58 high, words down to 13 from its foot.
const STRIP: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(420.0, 58.0) };
const WORDS: f32 = 45.0;

/// Something in any ink at `place`.
fn over_it(place: Rect) -> Over {
    Over { place, strong: false }
}

/// Words all the way along it.
fn full() -> [Over; 1] {
    [over_it(STRIP.with_max_y(WORDS))]
}

/// The strip after `secs` of `sound`, `words` over it.
fn after(kind: BarVizKind, look: &Look, words: &[Over], sound: &Sounding, secs: f64) -> (BarViz, Shape) {
    let mut viz = BarViz::default();
    let mut shape = Shape::Noop;
    for n in 0..=(secs * 60.0) as usize {
        shape = viz.shape(STRIP, 1.0, kind, look, words, &sound.audio(n as f64 / 60.0));
    }
    (viz, shape)
}

/// A dark theme's look, for what isn't about colours, and the ground under it.
fn dark() -> (Look, Color32) {
    let ground = Color32::from_rgb(19, 19, 21);
    let ink = VizInk::on(ground);
    let green = Color32::from_rgb(40, 210, 120);
    (Look::new(Tint::of(&ink, green, |k| green.lerp_to_gamma(Color32::LIGHT_BLUE, k)), &[ground], &[Color32::WHITE, Color32::GRAY]), ground)
}

/// The least any of `inks` stands off what is painted in `place`, the strip being `px`.
fn least(px: &[Color32], area: Rect, place: Rect, inks: &[Color32]) -> f32 {
    let r = place.intersect(area).translate(-area.min.to_vec2());
    let mut least = f32::MAX;
    for y in r.top().floor() as usize..(r.bottom().ceil() as usize).min(area.height() as usize) {
        for x in r.left().floor() as usize..(r.right().ceil() as usize).min(area.width() as usize) {
            let c = px[y * area.width() as usize + x];
            least = inks.iter().map(|i| contrast(*i, c)).fold(least, f32::min);
        }
    }
    least
}

/// Every look at full scale, over every theme (dark, light, on the clear glass, over a black
/// and a white window or wallpaper) and in any song's colours: whatever is written in any of
/// the theme's inks, or in its strongest, reads at 4.5:1 on what is painted behind it.
#[test]
fn words_read_over_every_look_at_full_scale() {
    const ALL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(160.0, 58.0) };
    let mid = 80.0;
    let mut told = Vec::new();
    let mut lit = 0;
    for s in shown().iter().filter(|s| s.told()) {
        let (p, _) = s.now();
        let grounds: Vec<Color32> = s.grounds.iter().map(|g| over(p.tile, Color32::from_rgb(g.r(), g.g(), g.b()))).collect();
        let inks = [p.text, p.dim];
        // (Where the theme's own words don't read bare, the strip adds nothing to it.)
        for tint in tints(&p, grounds[0]) {
            let look = Look::new(tint, &grounds, &inks);
            let mut lowest = f32::MAX;
            for kind in DRAWN {
                // (Any ink is written on the one half, the strongest alone on the other.)
                let words = [false, true].map(|strong| Over { place: Rect::from_x_y_ranges(if strong { mid..=ALL.right() } else { 0.0..=mid }, 0.0..=WORDS), strong });
                let mut viz = BarViz::default();
                let mut shape = Shape::Noop;
                for n in 0..20 {
                    shape = viz.shape(ALL, 1.0, kind, &look, &words, &Sounding::at(1.0).audio(n as f64 / 60.0));
                }
                for ground in &grounds {
                    let px = picture(ALL, *ground, shape.clone());
                    for w in &words {
                        let inks = &inks[..if w.strong { 1 } else { 2 }];
                        let bare = inks.iter().map(|i| contrast(*i, *ground)).fold(f32::MAX, f32::min);
                        let got = least(&px, ALL, w.place, inks);
                        assert!(got >= TEXT_CONTRAST.min(bare) - 0.001, "{}: {kind:?} leaves {got:.3}:1 on {ground:?} (bare {bare:.2}), the strongest ink: {}", s.name, w.strong);
                        lowest = lowest.min(got);
                    }
                    lit += px[..ALL.width() as usize * WORDS as usize].iter().any(|c| c != ground) as usize;
                }
            }
            told.push(format!("{:<44} {lowest:.2}:1", s.name));
        }
    }
    told.dedup();
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-contrast.txt"), told.join("\n")).unwrap();
    }
    assert!(lit > 1000, "and it is seen behind them: {lit}");
}

/// Words here and there, as the bar has them: each reads, every pixel of its place, and
/// clear of them the strip is what it is with none.
#[test]
fn only_what_is_right_behind_the_words_is_changed_for_them() {
    let words = [Rect::from_min_max(pos2(20.0, 4.0), pos2(96.0, 22.0)), Rect::from_min_max(pos2(20.0, 24.0), pos2(70.0, 40.0)), Rect::from_min_max(pos2(180.0, 0.0), pos2(214.0, 34.0)), Rect::from_min_max(pos2(330.0, 26.0), pos2(400.0, 45.0))].map(over_it);
    for s in shown().iter().filter(|s| s.told()) {
        let (p, _) = s.now();
        let grounds: Vec<Color32> = s.grounds.iter().map(|g| over(p.tile, Color32::from_rgb(g.r(), g.g(), g.b()))).collect();
        let inks = [p.text, p.dim];
        let look = Look::new(tints(&p, grounds[0])[0], &grounds, &inks);
        for kind in DRAWN {
            let of = |words: &[Over]| after(kind, &look, words, &Sounding::at(1.0), 0.3).1;
            let (shape, alone) = (of(&words), of(&[]));
            for ground in &grounds {
                let bare = inks.iter().map(|i| contrast(*i, *ground)).fold(f32::MAX, f32::min);
                let (px, alone) = (picture(STRIP, *ground, shape.clone()), picture(STRIP, *ground, alone.clone()));
                for w in &words {
                    let got = least(&px, STRIP, w.place, &inks);
                    assert!(got >= TEXT_CONTRAST.min(bare) - 0.001, "{}: {kind:?} leaves {got:.2}:1", s.name);
                }
                for (i, (a, b)) in px.iter().zip(&alone).enumerate() {
                    let at = pos2((i % STRIP.width() as usize) as f32 + 0.5, (i / STRIP.width() as usize) as f32 + 0.5);
                    if words.iter().all(|w| (at.x - at.x.clamp(w.place.left(), w.place.right())).abs() > FEATHER + 25.0) {
                        // (On paper what is many small marks is paler beside words too, or it
                        // would be a dark patch there.)
                        let paler = look.tint.light() > 0.0 && matches!(kind, Bars | VuMatrix) && contrast(*a, *ground) <= contrast(*b, *ground) + 0.02;
                        assert!(paler || (0..3).all(|c| a[c].abs_diff(b[c]) <= 2), "{}: {kind:?} at {at:?} is {a:?}, {b:?} with no words", s.name);
                    }
                }
            }
        }
    }
    // One that goes gives its place back slowly; one that comes has it at once.
    let mut cushion = Cushion::default();
    let at = 365.0;
    cushion.settle(STRIP, 6.0, &words[..3], 0.1);
    assert_eq!(cushion.clear(at), [1.0; 2]);
    cushion.settle(STRIP, 6.0, &words, 0.016);
    assert_eq!(cushion.clear(at), [0.0, 1.0], "nothing there is in the strongest ink");
    cushion.settle(STRIP, 6.0, &words[..3], 0.016);
    let going = cushion.clear(at)[0];
    assert!((0.05..0.3).contains(&going), "{going}");
}

/// How the player bar's controls are laid out on a strip `width` wide and `high` high: the
/// song's name, the seek bar and its times across the middle, the buttons over them.
fn controls(width: f32, high: f32) -> Vec<Over> {
    let cx = width / 2.0;
    let at = |l: f32, t: f32, r: f32, b: f32| over_it(Rect::from_min_max(pos2(l, t * high), pos2(r, b * high)));
    vec![at(70.0, 0.1, 140.0, 0.4), at(cx - 100.0, 0.0, cx - 86.0, 0.25), at(cx - 12.0, 0.0, cx + 12.0, 0.4), at(cx + 86.0, 0.0, cx + 100.0, 0.25), at(cx - 0.17 * width, 0.5, cx + 0.17 * width, 0.6), at(cx - 0.2 * width, 0.45, cx - 0.18 * width, 0.68), at(cx + 0.18 * width, 0.45, cx + 0.2 * width, 0.68)]
}

/// The bass loud in the middle, less and less heard towards the ends.
fn bass_centered() -> Sounding {
    let fall = |i: usize, n: usize| 1.0 - 0.9 * i as f32 / (n - 1) as f32;
    let mut s = Sounding::at(1.0);
    s.bars = (0..96).map(|i| fall(i, 96)).collect();
    s.heard.left = std::array::from_fn(|i| fall(i, BANDS));
    s.heard.right = s.heard.left;
    s
}

/// How much of the strip's height is drawn in between `from` and `to` of its width: from the
/// lowest that can be seen to the highest.
fn coverage(px: &[Color32], area: Rect, ground: Color32, from: f32, to: f32) -> f32 {
    let (w, h) = (area.width() as usize, area.height() as usize);
    let columns = (from * w as f32) as usize..(to * w as f32) as usize;
    let lit: Vec<usize> = (0..h).filter(|y| columns.clone().any(|x| contrast(px[y * w + x], ground) > 1.03)).collect();
    if lit.is_empty() { 0.0 } else { (lit[lit.len() - 1] - lit[0] + 1) as f32 / h as f32 }
}

/// No look makes way for what stands over it: with the bass in the middle it is at its
/// highest there, under the seek bar and the buttons, on the player bar and on a strip as
/// low as a small overlay's.
#[test]
fn the_middle_is_never_crushed_under_the_controls() {
    let (look, ground) = dark();
    let mut told = String::new();
    let mut wrong = Vec::new();
    for size in [vec2(1254.0, 48.0), vec2(420.0, 48.0), vec2(360.0, 60.0)] {
        let area = Rect::from_min_size(Pos2::ZERO, size);
        for kind in DRAWN {
            let mut viz = BarViz::default();
            let mut shape = Shape::Noop;
            for n in 0..30 {
                shape = viz.shape(area, 1.0, kind, &look, &controls(size.x, size.y), &bass_centered().audio(n as f64 / 60.0));
            }
            let px = picture(area, ground, shape);
            let of = |from, to| coverage(&px, area, ground, from, to);
            let (middle, ends) = (of(0.35, 0.65), of(0.0, 0.15).max(of(0.85, 1.0)));
            told += &format!("{kind:?} on {}x{}: middle {:.0}%, ends {:.0}%\n", size.x, size.y, middle * 100.0, ends * 100.0);
            if middle < 0.65 || middle < ends {
                wrong.push(format!("{kind:?} on {size:?}: {middle:.2} of the height in the middle, {ends:.2} at the ends"));
            }
        }
    }
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-coverage.txt"), told).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every column of the meter has as many lights, whatever stands over any of them.
#[test]
fn the_meter_s_columns_are_all_as_high() {
    let (look, _) = dark();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 48.0));
    let columns = |words: &[Over]| {
        let mut viz = BarViz::default();
        let mut shape = Shape::Noop;
        for n in 0..30 {
            shape = viz.shape(area, 1.0, VuMatrix, &look, words, &Sounding::at(1.0).audio(n as f64 / 60.0));
        }
        let Shape::Mesh(mesh) = shape else { panic!() };
        let mut count = std::collections::BTreeMap::new();
        for light in mesh.vertices.chunks(4) {
            *count.entry(light[0].pos.x as i32).or_insert(0usize) += 1;
        }
        count
    };
    let bare = columns(&[]);
    assert!(bare.len() > 100 && bare.values().all(|n| *n == lights(48.0)), "{bare:?}");
    assert_eq!((lights(48.0), columns(&controls(1254.0, 48.0))), (12, bare));
}

/// How high `kind` stands in each column of `area` from its foot up, `sound` heard a while.
fn heights(area: Rect, kind: BarVizKind, look: &Look, words: &[Over], sound: &Sounding, ground: Color32) -> Vec<usize> {
    let mut viz = BarViz::default();
    let mut shape = Shape::Noop;
    for n in 0..40 {
        shape = viz.shape(area, 1.0, kind, look, words, &sound.audio(n as f64 / 60.0));
    }
    let px = picture(area, ground, shape);
    let (w, h) = (area.width() as usize, area.height() as usize);
    (0..w).map(|x| (0..h).find(|y| contrast(px[y * w + x], ground) > 1.06).map_or(0, |y| h - y)).collect()
}

/// The buttons and times in the middle cut nothing off: what is heard as a hill is drawn as
/// one, as high as with nothing over it, round at the top in every look that shows a spectrum.
#[test]
fn a_hill_under_the_buttons_is_a_hill() {
    let (look, ground) = dark();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 52.0));
    let mut wrong = Vec::new();
    let mut told = String::new();
    for (kind, apart) in [(Wave, 7.0), (Bars, 1254.0 / 138.0), (VuMatrix, light_columns(1254.0))] {
        for top in [0.6, 0.8, 1.0] {
            // (Narrow enough that no two columns beside each other are as loud; the meter's
            // lights are four points apart, so its hill is steeper.)
            let mut sound = Sounding::at(1.0);
            sound.bars = (0..96).map(|i| top * (-(i as f32 / 11.0).powi(2) / 2.0).exp()).collect();
            sound.heard.left = std::array::from_fn(|i| top * (-(i as f32 / 1.3).powi(2) / 2.0).exp());
            sound.heard.right = sound.heard.left;
            let (bare, with) = (heights(area, kind, &look, &[], &sound, ground), heights(area, kind, &look, &controls(1254.0, 52.0), &sound, ground));
            // One height for each column of the look, from its middle out to the right.
            let step = |all: &[usize]| -> Vec<usize> {
                (0..14).map(|c| { let from = 627.0 + c as f32 * apart - if kind == VuMatrix { apart / 2.0 } else { 0.0 }; (from as usize..(from + apart) as usize).map(|x| all[x]).max().unwrap() }).collect()
            };
            let (bare, with) = (step(&bare), step(&with));
            let flat = with.chunk_by(|a, b| a == b).filter(|run| run[0] > 8).map(<[usize]>::len).max().unwrap_or(0);
            told += &format!("{kind:?} at {top}: {with:?}, {bare:?} bare\n");
            // (The two middle ones of the bars are one band; from the middle out, three.)
            if flat >= 4 || with.iter().zip(&bare).any(|(a, b)| a.abs_diff(*b) > 1) || with[0] < with[13] + 12 {
                wrong.push(format!("{kind:?} at {top}: {flat} alike in {with:?}, {bare:?} bare"));
            }
        }
    }
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-hill.txt"), told).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// In every look what is louder than loud still stands higher, and never over the top.
#[test]
fn what_is_louder_is_higher_to_the_very_top() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 80.0));
    let (look, _) = dark();
    for kind in [Wave, Bars, LiquidHorizon] {
        let top = |loud: f32| {
            let mut viz = BarViz::default();
            let mut shape = Shape::Noop;
            for n in 0..60 {
                shape = viz.shape(area, 1.0, kind, &look, &[], &Sounding::at(loud).audio(n as f64 / 60.0));
            }
            let Shape::Mesh(mesh) = shape else { panic!() };
            mesh.vertices.iter().filter(|v| v.color.a() > 60).map(|v| area.bottom() - v.pos.y).fold(0.0, f32::max)
        };
        let [some, loud, louder] = [0.8, 1.0, 1.4].map(top);
        assert!(some < loud && loud < louder && louder <= 80.0, "{kind:?}: {some} {loud} {louder}");
    }
    let [some, loud, louder] = [0.8, 1.0, 1.4].map(knee);
    assert!(some < loud && loud < louder && louder <= 1.0, "the meter: {some} {loud} {louder}");
}

/// Every light of the meter is whole and of one strength, on bars from 1000 to 2560 wide and
/// on screens of any scale: neither words nor the strip's ends cut one in two.
#[test]
fn no_light_of_the_meter_is_cut_in_two() {
    let (look, _) = dark();
    let mut lights = 0;
    for wide in (1000..=2560).step_by(8) {
        let area = Rect::from_min_size(pos2(0.0, 28.0), vec2(wide as f32, 52.0));
        for pixels in [1.0, 1.25, 1.5] {
            let mut viz = BarViz::default();
            let mut shape = Shape::Noop;
            for n in 0..3 {
                shape = viz.shape(area, pixels, VuMatrix, &look, &controls(wide as f32, 80.0), &bass_centered().audio(n as f64 / 10.0));
            }
            let Shape::Mesh(mesh) = shape else { panic!() };
            let size = |c: &[Vertex]| (c[3].pos - c[0].pos) * pixels;
            let first = size(&mesh.vertices[..4]);
            for c in mesh.vertices.chunks(4) {
                let whole = |v: f32| (v * pixels - (v * pixels).round()).abs() < 0.01;
                assert!(c.iter().all(|v| v.color == c[0].color), "{wide} at {pixels}: more than one strength in {c:?}");
                assert!((size(c) - first).length() < 0.01 && c.iter().all(|v| whole(v.pos.x) && whole(v.pos.y) && area.contains(v.pos)), "{wide} at {pixels}: {c:?}, {first:?}");
                lights += 1;
            }
        }
    }
    assert!(lights > 100_000);
}

/// The horizon is light, not hills: a bright ridge about two points high, two fainter ribbons
/// behind it, and between them as good as nothing. No piece of it is ever over another.
#[test]
fn the_horizon_is_ribbons_with_room_between_them() {
    let (look, ground) = dark();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 52.0));
    for loud in [0.1, 0.5, 1.0] {
        let mut viz = BarViz::default();
        let sound = Sounding { heard: Heard { alive: 1.0, ..Sounding::at(loud).heard }, ..Sounding::at(loud) };
        for n in 0..200 {
            let Shape::Mesh(mesh) = viz.shape(area, 1.0, LiquidHorizon, &look, &[], &sound.audio(n as f64 / 20.0)) else { panic!() };
            let rows = 6 + 4 * (RIBBONS - 1) + 3;
            assert!(mesh.vertices.chunks(rows).all(|c| c.windows(2).all(|w| w[0].pos.x == w[1].pos.x && w[0].pos.y <= w[1].pos.y)), "{loud}: folded over itself");
            assert!(mesh.vertices[0].pos.x == area.left() && mesh.vertices[mesh.vertices.len() - 1].pos.x == area.right() && (n < 20 || mesh.vertices[2].color.a() > 100), "from one end to the other");
        }
        let px = picture(area, ground, viz.shape(area, 1.0, LiquidHorizon, &look, &[], &sound.audio(10.05)));
        let (w, h) = (area.width() as usize, area.height() as usize);
        let light = |x: usize, y: usize| luminance(px[y * w + x]) - luminance(ground);
        let (mut open, mut all, mut ridge) = (0, 0, 0);
        for x in 0..w {
            let most = (0..h).map(|y| light(x, y)).fold(0.0, f32::max);
            let top = (0..h).find(|y| light(x, *y) > most * 0.5).unwrap();
            ridge += (top..h).take_while(|y| light(x, *y) > most * 0.5).count();
            all += h - top;
            open += (top..h).filter(|y| light(x, *y) < most * 0.12).count();
        }
        let (ridge, open) = (ridge as f32 / w as f32, open as f32 / all as f32);
        assert!((1.0..3.5).contains(&ridge), "{loud}: a ridge {ridge} high");
        assert!(open > if loud > 0.4 { 0.5 } else { 0.25 }, "{loud}: {open} of what is under it is open");
    }
}

/// Every look, on every one of three themes' grounds, in sixteen songs' colours, lit up as in
/// Party Mode or not, all but silent, quiet and at full loudness, behind the bar's own
/// controls: every pixel under each of them leaves both of the bar's inks at 4.5:1.
#[test]
fn the_controls_read_in_every_case_there_is() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 52.0));
    let of = |r: u8, g: u8, b: u8| Color32::from_rgb(r, g, b);
    let pure = [of(255, 0, 0), of(255, 255, 0), of(0, 255, 0), of(0, 255, 255), of(0, 0, 255), of(255, 0, 255), Color32::WHITE, Color32::BLACK];
    let words = controls(640.0, 52.0);
    let (mut cases, mut lowest, mut wrong) = (0, f32::MAX, Vec::new());
    let s = shown();
    let mut told = String::new();
    for name in ["Dark", "Light", "Clear"] {
        let s = s.iter().find(|s| s.name == name).unwrap();
        let (p, _) = s.now();
        let grounds: Vec<Color32> = s.grounds.iter().map(|g| over(p.tile, g.to_opaque())).collect();
        let inks = [p.text, quiet_ink(&p)];
        let vink = VizInk::on(grounds[0]);
        let mut least_here = f32::MAX;
        for n in 0..16 {
            let (a, b) = (pure[n % 8], if n < 8 { pure[n % 8] } else { pure[(n + 3) % 8] });
            for party in [false, true] {
                let look = Look::new(Tint::of(&vink, a, |k| a.lerp_to_gamma(b, k)), &grounds, &inks).lit(party);
                for loud in [0.03, 0.3, 1.0] {
                    for kind in DRAWN {
                        let mut viz = BarViz::default();
                        let mut shape = Shape::Noop;
                        for f in 0..12 {
                            shape = viz.shape(area, 1.0, kind, &look, &words, &Sounding::at(loud).audio(f as f64 / 15.0));
                        }
                        for ground in &grounds {
                            let px = picture(area, *ground, shape.clone());
                            for ink in inks {
                                let bare = contrast(ink, *ground);
                                let got = words.iter().map(|w| least(&px, area, w.place, &[ink])).fold(f32::MAX, f32::min);
                                cases += 1;
                                least_here = least_here.min(got);
                                if got < TEXT_CONTRAST.min(bare) - 0.001 {
                                    wrong.push(format!("{name} {ground:?} {kind:?} {a:?}-{b:?} party {party} at {loud}: {got:.3}"));
                                }
                            }
                        }
                    }
                }
            }
        }
        told += &format!("{name}, {} grounds: {least_here:.3}:1 at the least\n", grounds.len());
        lowest = lowest.min(least_here);
    }
    told += &format!("{cases} cases, {} under 4.5:1, {lowest:.3}:1 at the least\n", wrong.len());
    println!("{told}");
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-cases.txt"), told).unwrap();
    }
    assert!(wrong.is_empty() && cases >= 6720 && lowest >= TEXT_CONTRAST, "{cases} cases, {lowest}: {}", wrong.join("\n"));
}

/// A strip far wider or higher than any window is drawn with as many corners as a big one, no
/// more.
#[test]
fn a_strip_without_measure_is_drawn_all_the_same() {
    let (look, _) = dark();
    for kind in DRAWN {
        for area in [Rect::from_min_size(Pos2::ZERO, vec2(1e38, 48.0)), Rect::from_min_max(pos2(-1e38, 0.0), pos2(1e38, 48.0)), Rect::from_min_size(Pos2::ZERO, vec2(1e9, 48.0)), Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 1e5)), Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 1e38)), Rect::from_min_size(Pos2::ZERO, vec2(1e38, 1e38))] {
            let mut viz = BarViz::default();
            for n in 0..3 {
                let shape = viz.shape(area, 1.0, kind, &look, &full(), &Sounding::at(0.8).audio(n as f64 / 60.0));
                if let Shape::Mesh(mesh) = shape {
                    assert!(mesh.is_valid() && mesh.vertices.len() < 150_000, "{kind:?}: {}", mesh.vertices.len());
                }
            }
        }
    }
}

/// The bar's own controls and themes, for what is looked at on all of them.
fn on_every_ground(mut what: impl FnMut(&str, &Look, &[Color32], Color32)) {
    let s = shown();
    for name in ["Dark", "Light", "Clear"] {
        let s = s.iter().find(|s| s.name == name).unwrap();
        let (p, _) = s.now();
        let grounds: Vec<Color32> = s.grounds.iter().map(|g| over(p.tile, g.to_opaque())).collect();
        for tint in two_tints(&p, grounds[0]) {
            what(name, &Look::new(tint, &grounds, &[p.text, quiet_ink(&p)]), &grounds, quiet_ink(&p));
        }
    }
}

/// A quiet verse, and one all but silent, is unmistakably there in every look, on every
/// ground glass may lie on too, all along the middle and behind the controls; and a chorus
/// still stands far over it.
#[test]
fn a_quiet_verse_is_never_nothing() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 48.0));
    let (w, h) = (area.width() as usize, area.height() as usize);
    let mut told = String::new();
    let mut wrong = Vec::new();
    on_every_ground(|name, look, grounds, ink| {
        for kind in DRAWN {
            let of = |loud: f32, ground: Color32| {
                let mut sound = bass_centered();
                sound.bars.iter_mut().chain(&mut sound.heard.left).chain(&mut sound.heard.right).for_each(|v| *v *= loud);
                sound.left.iter_mut().chain(&mut sound.right).for_each(|v| *v *= loud);
                (sound.beat, sound.heard.hit) = (loud, loud);
                let mut viz = BarViz::default();
                let mut shape = Shape::Noop;
                for n in 0..90 {
                    shape = viz.shape(area, 1.0, kind, look, &controls(area.width(), area.height()), &sound.audio(n as f64 / 60.0));
                }
                let px = picture(area, ground, shape);
                // (In pieces a bar and its gap wide.)
                let (from, to) = (w / 10, w * 9 / 10);
                let pieces: Vec<f32> = (from..to).step_by(12).map(|x| (0..h).flat_map(|y| (x..x + 12).map(move |x| (x, y))).map(|(x, y)| contrast(px[y * w + x], ground)).fold(1.0, f32::max)).collect();
                // (On the brightest ground of all words leave little room over it: half of that.)
                let room = (luminance(ink) + 0.05) / TEXT_CONTRAST / (luminance(ground) + 0.05);
                let least = if luminance(ink) > luminance(ground) { 1.4f32.min(1.0 + (room - 1.0) / 2.0) } else { 1.4 };
                let seen = pieces.iter().filter(|c| **c >= least).count() as f32 / pieces.len() as f32;
                (seen, coverage(&px, area, ground, 0.35, 0.65))
            };
            for ground in grounds {
                let [silent, quiet, loud] = [0.03, 0.3, 1.0].map(|loud| of(loud, *ground));
                told += &format!("{name} {ground:?} {kind:?}: seen along {:.0}% all but silent, {:.0}% quiet; {:.0}%, {:.0}% and at its loudest {:.0}% high\n", silent.0 * 100.0, quiet.0 * 100.0, silent.1 * 100.0, quiet.1 * 100.0, loud.1 * 100.0);
                if silent.0 < 0.95 || quiet.0 < 0.95 || quiet.1 < 0.3 || loud.1 < quiet.1 + 0.2 {
                    wrong.push(format!("{name} {ground:?} {kind:?}: {silent:?} {quiet:?} {loud:?}"));
                }
            }
        }
    });
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-quiet.txt"), told).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Lit up, as in Party Mode, a wave is seen all the way to its ends at its loudest, which an
/// ordinary one there is hardly; it comes and goes softly.
#[test]
fn a_look_lit_up_is_seen_to_its_ends() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 48.0));
    let (look, ground) = dark();
    let mut sound = bass_centered();
    sound.bars.iter_mut().enumerate().for_each(|(i, v)| *v = 0.05 + 0.95 * (1.0 - i as f32 / 95.0).powi(4));
    let mut viz = BarViz::default();
    let mut now = 0;
    let mut ends = |on: bool, frames: usize| {
        let mut shape = Shape::Noop;
        for _ in 0..frames {
            now += 1;
            shape = viz.shape(area, 1.0, Wave, &look.lit(on), &controls(area.width(), area.height()), &sound.audio(now as f64 / 60.0));
        }
        let px = picture(area, ground, shape);
        // (The strongest there is in each column of the outer quarters, on average.)
        let w = area.width() as usize;
        let of = |x: usize| (0..area.height() as usize).map(|y| contrast(px[y * w + x], ground)).fold(1.0, f32::max);
        (20..w / 4).chain(w * 3 / 4..w - 20).map(of).sum::<f32>() / (w / 2 - 40) as f32
    };
    let (plain, coming, lit) = (ends(false, 90), ends(true, 3), ends(true, 90));
    assert!(plain < 1.4 && lit > 1.8, "{plain} {lit}");
    assert!(coming > plain && coming < plain + (lit - plain) * 0.6, "{plain} {coming} {lit}");
}

/// No patch round a word: from one pixel to the next along the strip a full wave behind the
/// controls changes no more, to a few hundredths of white, than with nothing over it.
#[test]
fn nothing_round_a_word_can_be_told_from_the_rest() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 48.0));
    let (w, h) = (area.width() as usize, area.height() as usize);
    let mut told = String::new();
    let mut wrong = Vec::new();
    on_every_ground(|name, look, grounds, _| {
        let of = |words: &[Over]| {
            let mut viz = BarViz::default();
            let mut shape = Shape::Noop;
            for n in 0..60 {
                shape = viz.shape(area, 1.0, Wave, look, words, &Sounding::at(1.0).audio(n as f64 / 60.0));
            }
            let px = picture(area, grounds[0], shape);
            // (Within it: its top line is a step on any strip.)
            let step = |a: Color32, b: Color32| (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
            let across = (h / 3..h).flat_map(|y| (1..w).map(move |x| y * w + x)).map(|i| step(px[i - 1], px[i])).max().unwrap();
            let up = (h / 3..h).flat_map(|y| (0..w).map(move |x| y * w + x)).map(|i| step(px[i - w], px[i])).max().unwrap();
            (across, up)
        };
        let (bare, with) = (of(&[]), of(&controls(area.width(), area.height())));
        told += &format!("{name}: a step of {} across and {} up of 255, {} and {} with nothing over it\n", with.0, with.1, bare.0, bare.1);
        if with.0 > bare.0 + 6 || with.1 > bare.1 + 6 {
            wrong.push(format!("{name}: {with:?}, {bare:?} bare"));
        }
    });
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-patches.txt"), told).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Two words near each other are one: the look goes on behind both and what is between them
/// as behind one long word, and lights up only where there is a real way from one to the next.
#[test]
fn a_look_does_not_light_up_between_two_words() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 48.0));
    let word = |l: f32, r: f32| over_it(Rect::from_min_max(pos2(l, 10.0), pos2(r, 24.0)));
    on_every_ground(|name, look, grounds, _| {
        let of = |kind, words: &[Over]| {
            let (mut viz, sound) = (BarViz::default(), Sounding::at(1.0));
            let mut shape = Shape::Noop;
            for n in 0..12 {
                shape = viz.shape(area, 1.0, kind, look, words, &sound.audio(n as f64 / 12.0));
            }
            picture(area, grounds[0], shape)
        };
        let kinds = [Wave, Bars, LiquidHorizon, Pulse, VuMatrix];
        for kind in kinds {
            for gap in [12.0, 40.0, 80.0] {
                assert!(of(kind, &[word(300.0, 400.0), word(400.0 + gap, 600.0)]) == of(kind, &[word(300.0, 600.0)]), "{name} {kind:?}: {gap} between");
            }
        }
        // (A wave faint enough to read on anywhere is the same under words and beside them.)
        assert!(kinds.iter().any(|k| of(*k, &[word(200.0, 300.0), word(600.0, 700.0)]) != of(*k, &[word(200.0, 700.0)])), "{name}: 300 between");
    });
}

/// On paper a peak is paler behind the controls than it may be, and as high as anywhere: it
/// stands off the ground at most six tenths as much as with nothing over it. On a dark ground it is as it was.
#[test]
fn a_peak_on_paper_leaves_the_digits_alone() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 52.0));
    let words = [over_it(Rect::from_min_max(pos2(500.0, 26.0), pos2(760.0, 38.0)))];
    on_every_ground(|name, look, grounds, ink| {
        for kind in [Bars, VuMatrix] {
            let of = |words: &[Over]| {
                let mut viz = BarViz::default();
                let mut shape = Shape::Noop;
                for n in 0..40 {
                    shape = viz.shape(area, 1.0, kind, look, words, &Sounding::at(1.0).audio(n as f64 / 60.0));
                }
                picture(area, grounds[0], shape)
            };
            let (bare, with) = (of(&[]), of(&words));
            let at = || (0..52usize).flat_map(|y| (500..760usize).map(move |x| y * 1254 + x));
            let stands = |px: &[Color32]| at().map(|i| contrast(px[i], grounds[0]) - 1.0).fold(0.0, f32::max);
            let top = |px: &[Color32]| at().find(|i| contrast(px[*i], grounds[0]) > 1.04).unwrap() / 1254;
            assert!(top(&bare).abs_diff(top(&with)) <= 1, "{name} {kind:?}: {} and {} from the top", top(&bare), top(&with));
            let least = at().map(|i| contrast(ink, with[i])).fold(f32::MAX, f32::min);
            if name == "Light" {
                assert!(least > 6.0, "{kind:?}: {least}:1 at the least");
                assert!((0.05..0.6 * stands(&bare)).contains(&stands(&with)), "{kind:?}: {} of {}", stands(&with), stands(&bare));
            } else {
                assert!(least >= TEXT_CONTRAST, "{name} {kind:?}: {least}");
            }
        }
    });
}

/// The thread comes in after the song's name and artist, softly, whatever is heard; what is
/// written elsewhere, or takes up most of a small strip, doesn't hold it back.
#[test]
fn the_thread_never_strikes_out_a_name() {
    let (look, _) = dark();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 52.0));
    let place = |l: f32, r: f32, t: f32| Over { place: Rect::from_min_max(pos2(l, t), pos2(r, t + 12.0)), strong: t < 5.0 };
    for loud in [0.1, 1.0] {
        let of = |words: &[Over]| -> Vec<(f32, u8)> {
            let mut viz = BarViz::default();
            let mut shape = Shape::Noop;
            for n in 0..60 {
                shape = viz.shape(area, 1.0, Pulse, &look, words, &Sounding { heard: Heard { alive: 1.0, ..Sounding::at(loud).heard }, ..Sounding::at(loud) }.audio(n as f64 / 60.0));
            }
            let Shape::Mesh(mesh) = shape else { panic!() };
            mesh.vertices.iter().map(|v| (v.pos.x, v.color.a())).collect()
        };
        let cover = over_it(Rect::from_min_max(pos2(8.0, -10.0), pos2(66.0, 45.0)));
        let with = of(&[cover, place(78.0, 144.0, 0.0), place(78.0, 230.0, 16.0), place(290.0, 306.0, 5.0)]);
        assert!(with.iter().all(|(x, a)| *x > 234.0 || *a == 0), "{loud}: nothing behind either line of it");
        let most = |from: f32, to: f32| with.iter().filter(|(x, _)| (from..to).contains(x)).map(|v| v.1).max().unwrap();
        assert!(most(234.0, 250.0) < most(250.0, 270.0) && most(250.0, 270.0) < most(290.0, 400.0) && most(290.0, 400.0) > 90, "{loud}: it comes in softly");
        for words in [vec![], vec![place(500.0, 700.0, 16.0)], vec![place(78.0, 900.0, 16.0)]] {
            assert!(of(&words).iter().any(|(x, a)| *x < 200.0 && *a > 60), "{loud}: {words:?}");
        }
    }
}

/// Where the horizon's lines are, ridge first, `n` frames into a quiet verse on `area`: each
/// line's places, left to right.
pub fn lines_of(area: Rect, words: &[Over], loud: f32, n: usize) -> [Vec<Pos2>; RIBBONS] {
    let (look, _) = dark();
    let mut sound = bass_centered();
    sound.bars.iter_mut().chain(&mut sound.heard.left).chain(&mut sound.heard.right).for_each(|v| *v *= loud);
    let mut viz = BarViz::default();
    let mut shape = Shape::Noop;
    for n in 0..=n {
        shape = viz.shape(area, 1.0, LiquidHorizon, &look, words, &sound.audio(n as f64 / 10.0));
    }
    let Shape::Mesh(mesh) = shape else { panic!() };
    let rows = 6 + 4 * (RIBBONS - 1) + 3;
    // (The middle of its two solid rows.)
    std::array::from_fn(|r| { let at = if r == 0 { 2 } else { 6 + 4 * (r - 1) + 1 }; mesh.vertices.chunks(rows).map(|c| c[at].pos.lerp(c[at + 1].pos, 0.5)).collect() })
}

/// In a quiet verse the horizon is three lines with room between them, never one stripe; it
/// rises off its lanes as the music does.
#[test]
fn a_quiet_horizon_is_three_lines_apart() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 52.0));
    for loud in [0.03, 0.15, 0.3] {
        for n in [20, 90, 170, 400] {
            let lines = lines_of(area, &controls(1254.0, 52.0), loud, n);
            for two in lines.windows(2) {
                let least = two[0].iter().zip(&two[1]).map(|(a, b)| b.y - a.y).fold(f32::MAX, f32::min);
                assert!(least >= 4.4, "{loud} at {n}: {least} apart");
            }
        }
    }
    let top = |loud: f32| lines_of(area, &[], loud, 60)[0].iter().map(|p| p.y).fold(f32::MAX, f32::min);
    assert!(top(1.0) < top(0.3) - 6.0, "{} {}", top(1.0), top(0.3));
}

/// How far the bar's look is lit up, for what looks at the whole app.
pub fn shine(of: &BarViz) -> f32 {
    of.shine
}

/// The wave and the bars as they were in the version whose look they are held to (f5a79c1),
/// word for word, but for the painter being given.
mod golden {
    use super::*;
    use eframe::egui::{Painter, Stroke};

    pub fn mirrored(src: &[f32], count: usize) -> Vec<f32> {
        let half = crate::scenes::resample(src, count.max(4) / 2);
        half.iter().rev().chain(half.iter()).copied().collect()
    }

    pub fn draw_wave(painter: &Painter, area: Rect, floor: f32, values: &[f32], strength: f32, ink: &Tint) {
        let mut v = values.to_vec();
        for _ in 0..2 {
            let raw = v.clone();
            for i in 0..v.len() {
                v[i] = (raw[i.saturating_sub(1)] + raw[i] * 2.0 + raw[(i + 1).min(raw.len() - 1)]) / 4.0;
            }
        }
        let height = floor - area.top();
        let (mut mesh, mut line) = (egui::Mesh::default(), Vec::with_capacity(v.len()));
        let mut edge = None;
        for (i, h) in v.iter().enumerate() {
            let k = i as f32 / (v.len() - 1) as f32;
            let color = ink.color((k - 0.5).abs() * 2.0);
            edge = edge.or(ink.edge((k - 0.5).abs() * 2.0));
            let top = pos2(area.left() + area.width() * k, floor - (h * height).max(1.0));
            mesh.colored_vertex(pos2(top.x, floor), color.gamma_multiply(ink.alpha(0.05 * strength)));
            mesh.colored_vertex(top, color.gamma_multiply(ink.alpha((0.25 + 0.5 * h) * strength)));
            if i > 0 {
                let n = (i * 2) as u32;
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n, n + 1);
            }
            line.push(top);
        }
        painter.add(egui::Shape::mesh(mesh));
        if let Some(edge) = edge {
            painter.add(egui::Shape::line(line, Stroke::new(1.0, edge.gamma_multiply(ink.alpha(0.6 * strength)))));
        }
    }

    pub fn draw_bar_bars(painter: &Painter, area: Rect, values: &[f32], ink: &Tint) {
        use egui::emath::GuiRounding as _;
        let step = area.width() / values.len() as f32;
        let w = (step * 0.6).max(2.0);
        for (i, h) in values.iter().enumerate() {
            let k = i as f32 / (values.len().max(2) - 1) as f32;
            let color = ink.color((k - 0.5).abs() * 2.0);
            let x = area.left() + step * (i as f32 + 0.5);
            let top = area.bottom() - (h * area.height()).max(2.0);
            let rect = Rect::from_min_max(pos2(x - w / 2.0, top), pos2(x + w / 2.0, area.bottom())).round_to_pixels(1.0);
            let round = egui::CornerRadius { nw: (w / 2.0) as u8, ne: (w / 2.0) as u8, sw: 0, se: 0 };
            let a = ink.alpha(0.18 + 0.3 * h);
            painter.rect_filled(rect, round, color.gamma_multiply(a));
            if let Some(edge) = ink.edge((k - 0.5).abs() * 2.0) {
                painter.rect_stroke(rect, round, Stroke::new(1.0, edge.gamma_multiply(a.max(0.4))), egui::StrokeKind::Inside);
            }
        }
    }

    pub fn shape(kind: BarVizKind, area: Rect, bars: &[f32], ink: &Tint) -> Shape {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| match kind {
            Wave => draw_wave(ui.painter(), area, area.bottom(), &mirrored(bars, (area.width() / 7.0) as usize), 0.5, ink),
            _ => draw_bar_bars(ui.painter(), area, &mirrored(bars, (area.width() / 9.0) as usize), ink),
        });
        out.textures_delta.clear();
        Shape::Vec(out.shapes.into_iter().map(|s| s.shape).collect())
    }
}

/// How far `c` is from `ground` in colour, however light either is.
fn off_hue(c: Color32, ground: Color32) -> f32 {
    let [c, g] = [c, ground].map(|c| { let [_, c, h] = crate::hue::to_oklch(c); let h = h.to_radians(); vec2(c * h.cos(), c * h.sin()) });
    (c - g).length()
}

/// Clear of words the wave and the bars are what they were: as high all along, and as
/// colourful, to a twentieth, quiet and loud, on dark, light and glass.
#[test]
fn the_wave_and_the_bars_are_as_high_and_as_colourful_as_they_were() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1254.0, 48.0));
    let s = shown();
    let mut told = String::new();
    let mut wrong = Vec::new();
    for name in ["Dark", "Light", "Clear"] {
        let s = s.iter().find(|s| s.name == name).unwrap();
        let (p, _) = s.now();
        let ground = over(p.tile, s.grounds[0].to_opaque());
        for (tint, song) in tints(&p, ground).into_iter().zip(["the theme's", "a song's red", "a song's yellow", "a song's green", "a song's cyan", "a song's blue", "a song's pink"]) {
            let look = Look::new(tint, &[ground], &[p.text, p.dim]);
            for (level, loud) in [("quiet", 0.3), ("peak", 1.0)] {
                let mut sound = bass_centered();
                sound.bars.iter_mut().enumerate().for_each(|(i, v)| *v *= loud * (0.75 + 0.25 * (i as f32 * 0.35).cos()));
                for kind in [Wave, Bars] {
                    let mut viz = BarViz::default();
                    let mut shape = Shape::Noop;
                    for n in 0..60 {
                        shape = viz.shape(area, 1.0, kind, &look, &[], &sound.audio(n as f64 / 60.0));
                    }
                    let (now, was) = (picture(area, ground, shape), picture(area, ground, golden::shape(kind, area, &sound.bars, &tint)));
                    let (w, h) = (area.width() as usize, area.height() as usize);
                    // (Where its top is in each column, to a part of a pixel: one half as
                    // strong as what is under it is half covered.)
                    let height = |px: &[Color32]| -> f32 {
                        let off = |x: usize, y: usize| (0..3).map(|c| px[y.min(h - 1) * w + x][c].abs_diff(ground[c]) as f32).sum::<f32>();
                        (0..w).map(|x| (0..h).find(|y| off(x, *y) > 5.0).map_or(0.0, |y| (h - y - 1) as f32 + (off(x, y) / off(x, y + 1).max(1.0)).min(1.0))).sum::<f32>() / w as f32
                    };
                    let color = |px: &[Color32]| px.iter().map(|c| off_hue(*c, ground)).sum::<f32>();
                    let (high, colour) = (height(&now) / height(&was) - 1.0, color(&now) / color(&was) - 1.0);
                    told += &format!("{name}, {song} colours, {level}, {kind:?}: height {:+.1}%, chroma {:+.1}%\n", high * 100.0, colour * 100.0);
                    if high.abs() > 0.05 || colour.abs() > 0.05 {
                        wrong.push(format!("{name} {song} {level} {kind:?}: {high:+.3} {colour:+.3}"));
                    }
                }
            }
        }
    }
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join("bar-parity.txt"), told).unwrap();
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What stands in for a colour under words is of its hue: never another, nor muddy.
#[test]
fn a_colour_keeps_its_hue_under_words() {
    let hue = |c: Color32| { let v = egui::ecolor::Hsva::from(c); (v.h, v.s) };
    for h in 0..24 {
        for (s, v) in [(0.85, 1.0), (0.5, 0.9), (0.9, 0.5)] {
            let color = Color32::from(egui::ecolor::Hsva::new(h as f32 / 24.0, s, v, 1.0));
            let (deep, pale) = (same_hue(color, true), same_hue(color, false));
            assert!(luminance(deep) <= luminance(color) + 0.01 && luminance(pale) >= luminance(color) - 0.01, "{color:?}: {deep:?} {pale:?}");
            for c in [deep, pale, color.lerp_to_gamma(deep, 0.5), color.lerp_to_gamma(pale, 0.5)] {
                let off = (hue(c).0 - hue(color).0).rem_euclid(1.0);
                assert!(off.min(1.0 - off) < 0.09, "{color:?} became {c:?}");
            }
            assert!(hue(deep).1 > 0.5 * s, "{color:?} is muddy: {deep:?}");
        }
    }
    assert_eq!(same_hue(Color32::from_gray(90), true).r(), same_hue(Color32::from_gray(90), true).b());
}

/// The three ways to have words read, on the bar's own controls (`words`, on `area`): the
/// look as it is, as solid as words allow all over, and that only right behind them. What
/// is left of its colour, and how well the worst place reads. The last has to, for every
/// look at full scale; gives a line for each.
pub(crate) fn told_on(name: &str, area: Rect, words: &[Over], p: &crate::theme::Palette, grounds: &[Color32], tint: Tint) -> Vec<String> {
    let area_at = Rect::from_min_size(Pos2::ZERO, area.size().round());
    let words: Vec<Over> = words.iter().map(|w| Over { place: w.place.translate(-area.min.to_vec2()), ..*w }).filter(|w| w.place.intersect(area_at).is_positive()).collect();
    let look = Look::new(tint, grounds, &[p.text, quiet_ink(p)]);
    let mut told = Vec::new();
    for kind in DRAWN {
        let of = |words: &[Over]| {
            let mut viz = BarViz::default();
            let mut shape = Shape::Noop;
            for n in 0..20 {
                shape = viz.shape(area_at, 1.0, kind, &look, words, &Sounding::at(1.0).audio(n as f64 / 60.0));
            }
            shape
        };
        let all = [over_it(area_at.expand(20.0))];
        let ways = [("as it is", of(&[])), ("held back all over", of(&all)), ("cushions", of(&words))].map(|(way, shape)| {
            let (mut lowest, mut color) = (f32::MAX, 0.0);
            for ground in grounds {
                let px = picture(area_at, *ground, shape.clone());
                for w in &words {
                    let inks = &[p.text, quiet_ink(p)][..if w.strong { 1 } else { 2 }];
                    let bare = inks.iter().map(|i| contrast(*i, *ground)).fold(f32::MAX, f32::min);
                    let got = least(&px, area_at, w.place, inks);
                    // (One that doesn't read bare is no worse for it.)
                    lowest = lowest.min(if bare < TEXT_CONTRAST { got / bare * TEXT_CONTRAST } else { got });
                }
                color += px.iter().map(|c| off_hue(*c, *ground)).sum::<f32>();
            }
            (way, lowest, color)
        });
        assert!(ways[2].1 >= TEXT_CONTRAST - 0.001, "{name}: {kind:?} leaves {:.2}:1 behind a control", ways[2].1);
        let whole = ways[0].2;
        told.push(format!("{name} | {kind:?} | {}", ways.map(|(way, lowest, color)| format!("{way}: {lowest:.2}:1, {:.0}% of its colour", color / whole * 100.0)).join(" | ")));
    }
    told
}

/// A theme's own accents and a yellow song's, the lightest there is.
pub(crate) fn two_tints(p: &crate::theme::Palette, ground: Color32) -> [Tint; 2] {
    let all = tints(p, ground);
    [all[0], all[2]]
}

/// A quiet verse and a chorus are not the same picture: in each look what is loud stands
/// far higher, and there is far more light in it.
#[test]
fn a_loud_moment_looks_nothing_like_a_quiet_one() {
    let (look, ground) = dark();
    let light = |c: Color32| luminance(c) - luminance(ground);
    for kind in DRAWN {
        let of = |loud: f32| {
            let (_, shape) = after(kind, &look, &[], &Sounding::at(loud), 3.0);
            let px = picture(STRIP, ground, shape);
            let all: f32 = px.iter().map(|c| light(*c)).sum();
            // How high up a fifth of the way along it is still lit.
            let top = px.iter().position(|c| light(*c) > 0.06).map_or(0.0, |i| STRIP.height() - (i / STRIP.width() as usize) as f32);
            (all, top)
        };
        let ((quiet, low), (loud, high)) = (of(0.12), of(0.9));
        assert!(loud > quiet * 2.0, "{kind:?}: {quiet:.1} and {loud:.1}");
        assert!(high > low + 14.0, "{kind:?}: {low} and {high} high");
    }
}

/// Each light of the meter is whole, on whole pixels, as far from the next as from the last,
/// the middle's too; and a peak held stands clear over what is lit.
#[test]
fn the_meter_is_even_rows_of_whole_lights() {
    let (look, _) = dark();
    let (mut viz, shape) = after(VuMatrix, &look, &[], &Sounding::at(1.0), 0.3);
    let cells = |shape: &Shape| -> Vec<Rect> {
        let Shape::Mesh(mesh) = shape else { panic!("{shape:?}") };
        mesh.vertices.chunks(4).map(|c| Rect::from_two_pos(c[0].pos, c[3].pos)).collect()
    };
    let steps = |mut at: Vec<f32>| { at.sort_by(f32::total_cmp); at.dedup(); at.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>() };
    let all = cells(&shape);
    assert!(all.iter().all(|r| r.size() == LIGHT && r.min.x.fract() == 0.0 && r.min.y.fract() == 0.0), "{:?}", all[0]);
    let (across, up) = (steps(all.iter().map(|r| r.left()).collect()), steps(all.iter().map(|r| r.top()).collect()));
    assert!(across.len() > 30 && across.iter().all(|d| *d == APART.x), "{across:?}");
    assert!(up.len() >= 9 && up.iter().all(|d| *d == APART.y), "{up:?}");
    assert!(all.iter().any(|r| r.x_range().contains(STRIP.center().x)), "nothing missing in the middle");
    // It falls quiet: the foot stays lit, and over it each column's peak, alone.
    let none = Sounding { heard: Heard { alive: 1.0, ..Sounding::at(0.0).heard }, ..Sounding::at(0.0) };
    let mut shape = Shape::Noop;
    for n in 0..30 {
        shape = viz.shape(STRIP, 1.0, VuMatrix, &look, &[], &none.audio(0.3 + n as f64 / 60.0));
    }
    let middle: Vec<Rect> = cells(&shape).into_iter().filter(|r| r.x_range().contains(STRIP.center().x)).collect();
    let (low, high) = (middle.iter().map(|r| r.top()).fold(f32::MIN, f32::max), middle.iter().map(|r| r.top()).fold(f32::MAX, f32::min));
    assert!(low > 45.0 && high < 10.0 && middle.len() <= 4, "{middle:?}");
}

/// Its room is kept from frame to frame, and its strengths while its colours stay.
#[test]
fn a_frame_uses_again_what_the_last_one_had() {
    let ground = Color32::from_rgb(19, 19, 21);
    let ink = VizInk::on(ground);
    let tint = |c: Color32| Tint::of(&ink, c, |_| c);
    let (green, blue) = (tint(Color32::GREEN), tint(Color32::LIGHT_BLUE));
    let most = |look: &Look| look.inks[0][0].most;
    let mut viz = BarViz::default();
    let inks = [Color32::WHITE, Color32::GRAY];
    let first = viz.look(green, &[ground], &inks);
    let kept = viz.look.as_ref().unwrap().0.as_ptr();
    assert!(most(&viz.look(green, &[ground], &inks)) == most(&first) && viz.look.as_ref().unwrap().0.as_ptr() == kept);
    let paper = viz.look(green, &[Color32::from_gray(90)], &inks);
    assert!(most(&paper) < most(&first), "another ground, reckoned again");
    assert!(viz.look(blue, &[ground], &inks).tint == blue);
    assert_eq!(most(&viz.look(blue, &[ground, inks[0]], &inks[1..])), most(&Look::new(blue, &[ground, inks[0]], &inks[1..])), "a ground is no ink");
    let look = viz.look(blue, &[ground], &inks);
    for kind in DRAWN {
        let mut viz = BarViz::default();
        let sound = Sounding::at(0.8);
        let mut frame = |n: usize| {
            let _ = viz.shape(STRIP, 1.0, kind, &look, &full(), &sound.audio(n as f64 / 60.0));
            (viz.corners.capacity(), viz.quads.capacity(), viz.line.as_ptr(), viz.hills.as_ptr(), viz.cushion.at.as_ptr())
        };
        let warm = (0..60).map(&mut frame).last().unwrap();
        assert_eq!((60..90).map(&mut frame).last().unwrap(), warm, "{kind:?}");
        // (Given back after each frame, not made anew: one made anew may be in the same place.)
        let kept = [viz.line.capacity(), viz.hills.capacity(), viz.echo.capacity()].map(|n| n > 0);
        let uses = match kind { Wave | Bars => [false, true, false], Pulse => [true, false, true], _ => [false; 3] };
        assert_eq!(kept, uses, "{kind:?}");
    }
}

/// A period that is no number, or longer than all there is: the thread is drawn all the same.
#[test]
fn a_period_without_an_end_is_as_long_as_the_sound() {
    for period in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, f32::MAX, 0.0, -5.0] {
        let mut sound = Sounding::at(0.8);
        sound.heard.period = period;
        let mut viz = BarViz::default();
        for n in 0..20 {
            viz.hear(&sound.audio(n as f64 / 60.0));
        }
        assert!(viz.thread.iter().all(|v| v.is_finite()) && viz.thread.iter().any(|v| v.abs() > 0.2), "{period}");
    }
}

/// Behind the bar's controls it is drawn strongly enough to see, each look its own picture.
#[test]
fn every_look_is_seen_and_is_its_own() {
    let s = shown();
    for name in ["Dark", "Light", "Clear"] {
        let s = s.iter().find(|s| s.name == name).unwrap();
        let (p, _) = s.now();
        let ground = over(p.tile, s.grounds[0].to_opaque());
        let look = Look::new(tints(&p, ground)[0], &[ground], &[p.text, p.dim]);
        let pictures: Vec<Vec<Color32>> = DRAWN.iter().map(|kind| {
            picture(STRIP, ground, after(*kind, &look, &controls(STRIP.width(), STRIP.height()), &Sounding::at(0.8), 0.2).1)
        }).collect();
        for (i, px) in pictures.iter().enumerate() {
            let most = px.iter().map(|c| contrast(*c, ground)).fold(1.0, f32::max);
            assert!(most > 1.7, "{name}: {:?} stands {most:.2}:1 off its ground at most", DRAWN[i]);
            assert!(pictures[..i].iter().all(|other| other != px));
        }
        assert!(matches!(after(Off, &look, &full(), &Sounding::at(1.0), 0.0).1, Shape::Noop));
    }
}

#[test]
fn a_saved_choice_means_what_it_did_and_every_look_has_its_name() {
    assert_eq!([1, 2, 3].map(BarVizKind::saved), [Wave, Bars, Off]);
    assert_eq!(BarVizKind::ALL.map(|k| k.1), ["Match", "Wave", "Bars", "Liquid Horizon", "Pulse", "VU Matrix", "Off"]);
    for (kind, _, n) in BarVizKind::ALL {
        assert_eq!((BarVizKind::saved(n), kind.number()), (kind, n));
    }
    for n in [0, 9, 200] {
        assert_eq!(BarVizKind::saved(n), Off, "{n}");
    }
    // (Once a look of its own.)
    assert_eq!(BarVizKind::saved(6), Wave);
    // The settings read and written again keep the number, one from a later version too.
    for n in 0..=255u8 {
        let read: crate::config::Config = serde_json::from_str(&format!(r#"{{"bar_viz": {n}}}"#)).unwrap();
        let again: crate::config::Config = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(again.bar_viz, n);
    }
}

#[test]
fn match_goes_with_the_background_visualiser() {
    use crate::scenes::{AURORA, CLASSIC, HORIZON, OFF, STAGE};
    for (look, kind) in [(HORIZON, LiquidHorizon), (AURORA, Wave), (CLASSIC, Bars), (STAGE, VuMatrix), (OFF, Wave), (200, Wave)] {
        assert_eq!(Match.beside(look), kind, "{look}");
        for (own, ..) in BarVizKind::ALL.into_iter().filter(|k| k.0 != Match) {
            assert_eq!(own.beside(look), own);
        }
    }
}

#[test]
fn it_rises_at_once_falls_slowly_and_is_bent_not_cut_off() {
    let mut viz = BarViz::default();
    let (loud, none) = (Sounding::at(1.0), Sounding::at(0.0));
    let mut now = 0.0;
    let mut run = |viz: &mut BarViz, s: &Sounding, secs: f64| {
        for _ in 0..(secs * 500.0).round() as usize {
            now += 0.002;
            viz.hear(&s.audio(now));
        }
    };
    run(&mut viz, &none, 0.1);
    run(&mut viz, &loud, 0.018);
    let up = viz.sides[0][0];
    assert!((0.55..0.72).contains(&up), "two thirds up in 15 to 20 ms: {up}");
    run(&mut viz, &loud, 0.3);
    run(&mut viz, &none, 0.16);
    let down = viz.sides[0][0];
    assert!((0.33..0.42).contains(&down), "two thirds down in 140 to 180 ms: {down}");
    run(&mut viz, &none, 4.0);
    assert!(viz.settled());
    // One curve for all that is heard: always up, a verse with room over it, a chorus near
    // the top and never cut off there; silence is not blown up.
    let curve: Vec<f32> = (0..=100).map(|i| knee(i as f32 / 100.0)).collect();
    assert!(curve.windows(2).all(|w| w[1] > w[0]) && curve[100] < 1.0 && curve[100] > 0.97, "{curve:?}");
    assert!((0.35..0.45).contains(&curve[30]) && curve[80] > 0.88 && curve[2] < 0.03, "{curve:?}");
    // A peak stays a moment, then falls.
    let mut meter = BarViz::default();
    run(&mut meter, &loud, 0.2);
    run(&mut meter, &none, 0.5);
    assert!(meter.peaks[0][0].0 > 0.95 && meter.sides[0][0] < 0.2);
    run(&mut meter, &none, 2.6);
    assert!(meter.peaks[0][0].0 < 0.05, "{}", meter.peaks[0][0].0);
}

#[test]
fn it_draws_with_no_room_nothing_heard_or_broken_numbers() {
    let ink = VizInk::on(Color32::BLACK);
    let look = Look::new(Tint::of(&ink, Color32::GREEN, |_| Color32::GREEN), &[Color32::BLACK], &[Color32::WHITE]);
    let mut broken = Sounding::at(f32::NAN);
    broken.heard.period = f32::NAN;
    let mut endless = Sounding::at(f32::INFINITY);
    endless.heard.period = f32::INFINITY;
    let mut empty = Sounding::at(0.0);
    (empty.bars, empty.left, empty.right) = (vec![], vec![], vec![]);
    let words = [Rect::NOTHING, Rect::NAN, Rect::EVERYTHING, Rect::from_min_size(pos2(-50.0, -9.0), vec2(9.0, 30.0))].map(over_it);
    for sound in [&broken, &endless, &empty, &Sounding::at(1.0)] {
        for kind in DRAWN {
            let mut viz = BarViz::default();
            for size in [vec2(0.0, 0.0), vec2(3.0, 2.0), vec2(40.0, 200.0), vec2(5000.0, 58.0)] {
                for now in [0.0, f64::NAN, 1.0, 0.5, 1.0e9] {
                    let shape = viz.shape(Rect::from_min_size(Pos2::ZERO, size), 1.0, kind, &look, &words, &sound.audio(now));
                    assert!(viz.bars.iter().chain(&viz.thread).chain(viz.sides.iter().flatten()).chain(viz.cushion.at.iter().flatten()).all(|v| v.is_finite()), "{kind:?}");
                    if let Shape::Mesh(mesh) = shape {
                        assert!(mesh.is_valid() && mesh.vertices.iter().all(|v| v.pos.is_finite()), "{kind:?}");
                    }
                }
            }
        }
    }
}

/// A strip with no room at all, or in one direction, or without an end, is nothing drawn;
/// and given its room it is drawn as if it had never been so.
#[test]
fn a_strip_without_room_is_nothing_drawn_and_leaves_nothing_behind() {
    let (look, _) = dark();
    let sound = Sounding::at(1.0);
    for kind in DRAWN {
        let mut viz = BarViz::default();
        for (n, size) in [vec2(0.0, 0.0), vec2(0.0, 58.0), vec2(420.0, 0.0), vec2(-420.0, 58.0), vec2(f32::INFINITY, 58.0), vec2(420.0, f32::INFINITY), vec2(f32::NAN, 58.0)].into_iter().enumerate() {
            let shape = viz.shape(Rect::from_min_size(Pos2::ZERO, size), 1.0, kind, &look, &full(), &sound.audio(n as f64 / 60.0));
            assert!(matches!(shape, Shape::Noop), "{kind:?} at {size:?}");
        }
        let Shape::Mesh(mesh) = viz.shape(STRIP, 1.0, kind, &look, &full(), &sound.audio(0.2)) else { panic!("{kind:?}") };
        assert!(!mesh.vertices.is_empty() && mesh.vertices.iter().all(|v| v.pos.is_finite()), "{kind:?}");
        let mut fresh = BarViz::default();
        let _ = fresh.shape(STRIP, 1.0, kind, &look, &full(), &sound.audio(0.2));
        assert_eq!((viz.cushion.clear(210.0), &viz.cushion.at), ([0.0, 1.0], &fresh.cushion.at), "{kind:?}");
    }
}

/// A word whose place is inside out, or has no width, is no word.
#[test]
fn a_word_inside_out_holds_nothing_back() {
    let (look, _) = dark();
    let inside_out = [Rect { min: pos2(300.0, 10.0), max: pos2(100.0, 40.0) }, Rect { min: pos2(100.0, 40.0), max: pos2(300.0, 10.0) }, Rect { min: pos2(200.0, 0.0), max: pos2(200.0, 40.0) }].map(over_it);
    for kind in DRAWN {
        let (viz, shape) = after(kind, &look, &inside_out, &Sounding::at(1.0), 0.2);
        assert!(matches!(shape, Shape::Mesh(_)), "{kind:?}");
        assert!(viz.cushion.at.iter().flatten().all(|k| *k == 1.0), "{kind:?}");
    }
}

/// A number of pixels to a point that is none is taken as one.
#[test]
fn no_pixels_to_a_point_are_one() {
    let (look, _) = dark();
    let sound = Sounding::at(1.0);
    for kind in DRAWN {
        let of = |pixels: f32| {
            let Shape::Mesh(mesh) = BarViz::default().shape(STRIP, pixels, kind, &look, &full(), &sound.audio(0.0)) else { panic!("{kind:?}") };
            mesh.vertices.iter().map(|v| (v.pos, v.color)).collect::<Vec<_>>()
        };
        let one = of(1.0);
        assert!(!one.is_empty() && one.iter().all(|(at, _)| at.is_finite()), "{kind:?}");
        for pixels in [0.0, -0.0, -2.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN_POSITIVE] {
            assert_eq!(of(pixels), one, "{kind:?}: {pixels}");
        }
    }
}

/// How long this thread has been at work (seconds): what else the machine is doing meanwhile,
/// the other tests among it, is no part of it.
fn worked() -> f64 {
    #[cfg(target_os = "linux")]
    {
        let mut at = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `at` is a timespec of this function's own, written and then read.
        assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut at) }, 0);
        at.tv_sec as f64 + at.tv_nsec as f64 * 1e-9
    }
    #[cfg(windows)]
    {
        // (The thread's own time is told in 15 ms steps; its cycles, to the cycle. How many
        // there are in a second is measured once, by what this thread does meanwhile.)
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn QueryThreadCycleTime(thread: windows_sys::Win32::Foundation::HANDLE, cycles: *mut u64) -> i32;
        }
        let cycles = || {
            let mut n = 0u64;
            // SAFETY: this thread's own handle, and a number of this function's, written and
            // then read.
            assert_ne!(unsafe { QueryThreadCycleTime(windows_sys::Win32::System::Threading::GetCurrentThread(), &mut n) }, 0);
            n as f64
        };
        static A_SECOND: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        // (The most of a few: one in which something else ran counts too few.)
        let a_second = A_SECOND.get_or_init(|| {
            (0..20).map(|_| {
                let (from, at) = (cycles(), std::time::Instant::now());
                while at.elapsed().as_millis() < 5 {
                    std::hint::spin_loop();
                }
                (cycles() - from) / at.elapsed().as_secs_f64()
            }).fold(0.0, f64::max)
        });
        cycles() / a_second
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        static FROM: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        FROM.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
    }
}

/// The processor these tests run on, by its own name where it tells it.
fn processor() -> String {
    #[cfg(target_arch = "x86_64")]
    let name = {
        use std::arch::x86_64::__cpuid;
        let named = __cpuid(0x8000_0000).eax >= 0x8000_0004;
        let told: Vec<u8> = (0x8000_0002..=0x8000_0004u32).filter(|_| named).map(|n| __cpuid(n)).flat_map(|r| [r.eax, r.ebx, r.ecx, r.edx]).flat_map(u32::to_le_bytes).filter(|b| *b != 0).collect();
        String::from_utf8_lossy(&told).trim().to_owned()
    };
    #[cfg(not(target_arch = "x86_64"))]
    let name = std::env::consts::ARCH;
    format!("{name}, {} threads", std::thread::available_parallelism().map_or(0, |n| n.get()))
}

/// What a frame of it costs, all of it: heard, reckoned, and painted, on a bar as wide as a
/// 1440p window's: under a quarter of a millisecond, and under half of one while its colours
/// change too, when they are reckoned again in every frame. (GitHub's computers are slower,
/// and not all alike: there, and there alone, two fifths of one.)
#[test]
fn a_frame_takes_under_a_quarter_of_a_millisecond() {
    let ci = std::env::var_os("CI").is_some();
    let most = if ci { 0.4 } else { 0.25 };
    const CHANGING: f64 = 0.5;
    let area = Rect::from_min_size(Pos2::ZERO, vec2(2540.0, 52.0));
    // (As many words and buttons as the bar has.)
    let words: Vec<Over> = (0..40).map(|i| Rect::from_min_size(pos2(i as f32 * 63.0, (i % 5) as f32 * 7.0), vec2(40.0, 16.0))).map(over_it).collect();
    let ink = VizInk::on(Color32::from_rgb(19, 19, 21));
    let mut told = format!("{}: under {most} ms\n", processor());
    let mut slow = false;
    for kind in DRAWN {
        let mut viz = BarViz::default();
        let sound = Sounding::at(0.8);
        // (Whatever else the computer is doing slows this down for a while: what it takes by
        // itself is the best of a few runs. All of them are told.)
        let mut runs: Vec<(f64, f64)> = Vec::new();
        // (Five of them, and as many more as it takes to have one left alone: 60 at the most.)
        for run in 0..60 {
            if run >= 5 && (cfg!(debug_assertions) || runs.iter().any(|r| r.0 < most)) {
                break;
            }
            let mut times: Vec<f64> = (0..200).map(|n| {
                let at = worked();
                let tint = Tint::of(&ink, Color32::GREEN, |k| Color32::GREEN.lerp_to_gamma(Color32::LIGHT_BLUE, k));
                let look = viz.look(tint, &[Color32::from_rgb(19, 19, 21); 4], &[Color32::WHITE, Color32::GRAY]);
                let _ = std::hint::black_box(viz.shape(area, 1.0, kind, &look, &words, &sound.audio((run * 200 + n) as f64 / 60.0)));
                (worked() - at) * 1000.0
            }).collect();
            times.sort_by(f64::total_cmp);
            runs.push((times[times.len() * 95 / 100], times[times.len() / 2]));
        }
        let (p95, median) = runs.iter().copied().fold((f64::MAX, f64::MAX), |a, b| if b.0 < a.0 { b } else { a });
        told += &format!("{kind:?}: median {median:.3} ms, p95 {p95:.3} ms (p95 of each run: {})\n", runs.iter().map(|r| format!("{:.3}", r.0)).collect::<Vec<_>>().join(", "));
        slow |= p95 >= most;
        // (And while its colours change, as they do all through Party Mode: they are reckoned
        // again in every frame.)
        let mut changing = f64::MAX;
        for run in 0..60 {
            if run >= 3 && (cfg!(debug_assertions) || changing < CHANGING) {
                break;
            }
            let mut times: Vec<f64> = (0..100).map(|n| {
                let at = worked();
                let accent = Color32::from_rgb(40, 100 + n as u8, 200);
                let look = viz.look(Tint::of(&ink, accent, |k| accent.lerp_to_gamma(Color32::LIGHT_BLUE, k)), &[Color32::from_rgb(19, 19, 21); 4], &[Color32::WHITE, Color32::GRAY]);
                let _ = std::hint::black_box(viz.shape(area, 1.0, kind, &look, &words, &sound.audio((1000 + run * 100 + n) as f64 / 60.0)));
                (worked() - at) * 1000.0
            }).collect();
            times.sort_by(f64::total_cmp);
            changing = changing.min(times[95]);
        }
        told += &format!("{kind:?}, its colours changing: p95 {changing:.3} ms\n");
        slow |= changing >= CHANGING;
    }
    println!("{told}");
    if let Ok(to) = std::env::var("NOOBIFY_VIZ_REPORT") {
        std::fs::write(std::path::Path::new(&to).join(if cfg!(debug_assertions) { "bar-frame-times-debug.txt" } else { "bar-frame-times.txt" }), &told).unwrap();
    }
    if ci {
        // (Past the test's own output, which is shown only when it fails.)
        let _ = std::io::Write::write_all(&mut std::io::stderr(), format!("\n{told}").as_bytes());
    }
    assert!(cfg!(debug_assertions) || !slow, "{told}");
}
