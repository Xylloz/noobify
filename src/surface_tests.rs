use super::*;

/// A picture with something to see at every size: a soft gradient and a one-pixel grid.
fn scene(w: u32, h: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let line = (x % 40 == 0 || y % 40 == 0) as u8 * 90;
        image::Rgb([(x * 120 / w) as u8 + line, (y * 110 / h) as u8 + line, 60 + line])
    })
}

fn steepest(img: &ColorImage) -> i32 {
    let w = img.size[0];
    img.pixels.chunks_exact(w).flat_map(|row| row.windows(2)).map(|p| (p[0].r() as i32 - p[1].r() as i32).abs()).max().unwrap()
}

/// The sharp copy is the picture itself up to 1440p, pixel for pixel, where the backdrop
/// was a 480 px wide blur of it whatever its size; larger ones are kept as large as the
/// memory asked for allows, their shape kept.
#[test]
fn a_picture_is_kept_at_its_full_resolution() {
    for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
        let img = scene(w, h);
        let copies = Copies::of(&img).unwrap();
        assert_eq!(copies.levels[0].size, [w as usize, h as usize]);
        assert!(copies.levels[0].pixels.iter().zip(img.pixels()).all(|(a, b)| [a.r(), a.g(), a.b()] == b.0), "{w}x{h}");
        assert_eq!(copies.levels.len(), 4);
    }
    for (w, h) in [(3840, 2160), (7680, 4320), (11_520, 2160), (8000, 5000), (2160, 3840)] {
        let (kw, kh) = kept(w, h);
        assert!(kw.max(kh) as f32 <= SIDE && kw as f32 * kh as f32 <= PIXELS);
        assert!((kw as f32 / kh as f32 / (w as f32 / h as f32) - 1.0).abs() < 0.01, "{w}x{h} kept at {kw}x{kh}");
        assert!(kw.max(kh) >= 2600, "{w}x{h} kept at {kw}x{kh}");
    }
    assert_eq!((kept(1, 1), kept(1, 9000)), ((1, 1), (1, 4096)));
}

#[test]
fn the_copies_fit_the_graphics_memory_they_were_given() {
    for (w, h) in [(1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160), (7680, 4320), (11_520, 2160), (4096, 4096)] {
        assert!(memory(w, h) < 30_000_000, "{w}x{h}: {}", memory(w, h));
    }
    eprintln!("copies: 1080p {} bytes, 1440p {}, 4K {}", memory(1920, 1080), memory(2560, 1440), memory(3840, 2160));
}

/// Each copy is softer than the one before it, and smaller.
#[test]
fn each_copy_is_softer_and_smaller_than_the_last() {
    let copies = Copies::of(&scene(1920, 1080)).unwrap();
    let steep: Vec<i32> = copies.levels.iter().map(steepest).collect();
    assert!(steep.windows(2).all(|w| w[0] > w[1]), "{steep:?}");
    let wide: Vec<usize> = copies.levels.iter().map(|l| l.size[0]).collect();
    assert_eq!(wide, [1920, 960, 480, 240]);
    // The smallest pictures there are: nothing divides by nothing.
    for (w, h) in [(1, 1), (3, 2), (1, 4000), (4000, 1)] {
        assert_eq!(Copies::of(&scene(w, h)).unwrap().levels.len(), 4, "{w}x{h}");
    }
}

#[test]
fn frost_goes_from_copy_to_copy_without_a_jump() {
    assert_eq!(between(0.0), (0, 1, 0.0));
    assert_eq!(between(33.0), (1, 2, 0.0));
    assert_eq!(between(66.0), (2, 3, 0.0));
    assert_eq!(between(100.0), (2, 3, 1.0));
    // As one number, copies blended: always up, a little at a time.
    let at: Vec<f32> = (0..=1000).map(|f| between(f as f32 / 10.0)).map(|(a, _, k)| a as f32 + k).collect();
    assert!(at.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.01));
    let blur: Vec<f32> = (0..=100).map(blur_at).collect();
    assert!(blur[0] == 0.0 && blur.windows(2).all(|w| w[1] > w[0]));
    // Frosted is the blur Desktop always had: 5 px of 480.
    assert!((blur_at(66) - 5.0 / 480.0).abs() < 1e-4);
}

/// Laid over each other, the layers come out as each one's part of the whole, over what
/// was there for the rest: mid-fade as well, and whatever the tint.
#[test]
fn layers_come_out_as_their_parts() {
    for k in [0.0, 0.3, 0.77, 1.0] {
        for tint in [0.0, 0.26, 0.9] {
            for w in [0.0, 0.4, 1.0] {
                let parts = [k * (1.0 - tint) * (1.0 - w), k * (1.0 - tint) * w, k * tint];
                let (under, colours) = (0.9f32, [0.1f32, 0.5, 0.2]);
                let drawn = strengths(parts).iter().zip(colours).fold(under, |on, (s, c)| on * (1.0 - s) + c * s);
                let whole = parts.iter().zip(colours).map(|(p, c)| p * c).sum::<f32>() + under * (1.0 - k);
                assert!((drawn - whole).abs() < 1e-4, "k {k}, tint {tint}, w {w}: {drawn} not {whole}");
            }
        }
    }
}

/// Glass as it is, set or not: Desktop's tint is the dimming it always had, and
/// everything set is held within its bounds.
#[test]
fn what_is_set_goes_over_the_themes_own_within_bounds() {
    assert_eq!(Glass::of(DESKTOP, &Surface::default()), DESKTOP);
    assert_eq!(Glass::of(CLEAR, &Surface::default()), CLEAR);
    let far = Surface { frost: Some(255), tint: Some(255), gloss: Some(255), guard: Some(false) };
    assert_eq!(Glass::of(DESKTOP, &far), Glass { frost: MOST, tint: TINT_MOST, gloss: MOST, guarded: false });
    // Each slider moves its own part alone.
    for (one, glass) in [
        (Surface { frost: Some(5), ..Default::default() }, Glass { frost: 5, ..DESKTOP }),
        (Surface { tint: Some(5), ..Default::default() }, Glass { tint: 5, ..DESKTOP }),
        (Surface { gloss: Some(5), ..Default::default() }, Glass { gloss: 5, ..DESKTOP }),
        (Surface { guard: Some(false), ..Default::default() }, Glass { guarded: false, ..DESKTOP }),
    ] {
        assert_eq!(Glass::of(DESKTOP, &one), glass);
    }
}

#[test]
fn the_looks_are_within_bounds_and_told_apart() {
    for (i, (name, _, [frost, tint, gloss])) in PRESETS.iter().enumerate() {
        assert!(*frost <= MOST && *tint <= TINT_MOST && *gloss <= MOST, "{name}");
        let glass = Glass { frost: *frost, tint: *tint, gloss: *gloss, guarded: false };
        assert_eq!((preset(&glass, true), preset(&glass, false)), (Some(i), Some(i)), "{name}");
        assert_eq!(preset(&Glass { frost: frost ^ 1, ..glass }, true), None, "{name}");
    }
}

#[test]
fn the_tones_are_of_what_is_drawn() {
    let half = image::RgbImage::from_fn(640, 360, |x, _| if x < 320 { image::Rgb([0; 3]) } else { image::Rgb([255; 3]) });
    let copies = Copies::of(&half).unwrap();
    let at = |frost, tint| tones(&copies.tones, &Glass { frost, tint, gloss: 0, guarded: true }, Color32::BLACK);
    // Clear and undimmed: from black to white. Tinted: the white is as much less.
    assert_eq!((at(0, 0).dark, at(0, 0).bright), (Color32::BLACK, Color32::WHITE));
    assert!((at(0, 50).bright.r() as i32 - 130).abs() <= 3, "{:?}", at(0, 50));
    // A star or two in the night makes no pane more solid; a patch of light does.
    let sky = |side: u32| image::RgbImage::from_fn(640, 360, move |x, y| if (100..100 + side).contains(&x) && (100..100 + side).contains(&y) { image::Rgb([255; 3]) } else { image::Rgb([4; 3]) });
    let bright = |side| Copies::of(&sky(side)).unwrap().tones[0].bright.r();
    assert!(bright(1) < 40 && bright(12) == 255, "{} {}", bright(1), bright(12));
}

/// The grain is 64 by 64, the same each time, neither lightens nor darkens as a whole,
/// joins itself where it repeats, and is only ever a trace.
#[test]
fn the_grain_is_fine_even_and_joins_itself() {
    let g = grain();
    assert_eq!(g.size, [64, 64]);
    assert_eq!(g.pixels, grain().pixels);
    let v: Vec<f32> = g.pixels.iter().map(|p| if p.r() > 0 { p.a() as f32 } else { -(p.a() as f32) }).collect();
    assert!((v.iter().sum::<f32>() / v.len() as f32).abs() < 1.0);
    let step = |a: usize, b: usize| (0..64).map(|y| (v[y * 64 + a] - v[y * 64 + b]).abs()).sum::<f32>() / 64.0;
    let inside = (0..63).map(|x| step(x, x + 1)).sum::<f32>() / 63.0;
    assert!((step(63, 0) / inside - 1.0).abs() < 0.35, "a seam: {} against {inside}", step(63, 0));
    assert!(grain_at(0) >= 1.0 && grain_at(MOST) <= 8.0);
}

/// The same part of the picture as before there was zoom or a framing to it: filling,
/// never squashed, in the middle.
#[test]
fn a_view_fills_without_squashing_or_a_bare_edge() {
    let old = |pic: Vec2, into: Vec2| {
        let (pa, wa) = (pic.x / pic.y.max(1.0), into.x / into.y.max(1.0));
        let (w, h) = if pa > wa { (wa / pa, 1.0) } else { (1.0, pa / wa) };
        Rect::from_center_size(pos2(0.5, 0.5), vec2(w, h))
    };
    let sizes = [vec2(1920.0, 1080.0), vec2(1280.0, 720.0), vec2(800.0, 1200.0), vec2(5120.0, 1440.0)];
    for pic in sizes {
        for into in sizes {
            assert_eq!(view(pic, into, 1.0, [0.5, 0.5]), old(pic, into));
            for zoom in [1.0, 1.7, 2.5] {
                for focal in [[0.0, 0.0], [1.0, 1.0], [0.2, 0.9]] {
                    let r = view(pic, into, zoom, focal);
                    assert!(r.min.x >= -1e-5 && r.min.y >= -1e-5 && r.max.x <= 1.0 + 1e-5 && r.max.y <= 1.0 + 1e-5, "{r:?}");
                    let shape = (r.width() * pic.x) / (r.height() * pic.y);
                    assert!((shape / (into.x / into.y) - 1.0).abs() < 1e-3, "squashed: {shape}");
                }
            }
        }
    }
}

/// Whatever it is given, a view is a part of the picture: a window or a picture of no
/// size (one being put away), a zoom or a point that is no number.
#[test]
fn a_view_of_nothing_is_still_a_part_of_the_picture() {
    let sides = [0.0, 1.0, 100.0, f32::NAN, f32::INFINITY, -5.0];
    let sizes: Vec<Vec2> = sides.iter().flat_map(|x| sides.map(|y| vec2(*x, y))).collect();
    let within = |r: Rect| r.is_finite() && r.min.x >= -1e-5 && r.min.y >= -1e-5 && r.max.x <= 1.0 + 1e-5 && r.max.y <= 1.0 + 1e-5;
    for size in &sizes {
        for into in &sizes {
            for zoom in [1.0, 2.5, 0.0, f32::NAN, f32::INFINITY] {
                for focal in [[0.5, 0.5], [f32::NAN, 0.2], [f32::INFINITY, f32::NEG_INFINITY]] {
                    let r = view(*size, *into, zoom, focal);
                    assert!(within(r), "{size:?} into {into:?}, {zoom} at {focal:?}: {r:?}");
                }
            }
        }
    }
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    assert_eq!(view(vec2(0.0, 0.0), vec2(0.0, 0.0), 1.0, [0.5, 0.5]), whole);
    assert_eq!(view(vec2(0.0, 100.0), vec2(0.0, 100.0), 1.0, [0.5, 0.5]), whole);
    let shape = vec2(1600.0, 900.0);
    assert_eq!(view(shape, shape, f32::NAN, [f32::NAN, f32::NAN]), whole);
}

/// Behind a window is the part of the picture at its place on its monitor, wherever that
/// monitor is, and never past the picture's edge, where the last row of pixels would be
/// drawn out over the window.
#[test]
fn a_window_over_an_edge_has_no_smear_behind_it() {
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let first = Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0));
    let window = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(1280.0, 720.0));
    let near = |a: Rect, b: Rect| (a.min - b.min).length() < 1e-4 && (a.max - b.max).length() < 1e-4;
    let part = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(1280.0 / 1920.0, 720.0 / 1080.0));
    assert!(near(behind(whole, window(192.0, 108.0), first), part(0.1, 0.1)));
    // One pixel off the left, and off the top: as at the edge, and not the far side.
    assert!(near(behind(whole, window(-1.0, 0.0), first), part(0.0, 0.0)));
    assert!(near(behind(whole, window(0.0, -1.0), first), part(0.0, 0.0)));
    // Over the right edge: the last part that is whole.
    assert!(near(behind(whole, window(1000.0, 0.0), first), part(1.0 / 3.0, 0.0)));
    // A second monitor of another scale, starting where the first ends, and one to the left.
    let second = Rect::from_min_size(pos2(1280.0, 0.0), vec2(2560.0 / 1.5, 960.0));
    let r = behind(whole, Rect::from_min_size(second.min, vec2(800.0, 500.0)), second);
    assert!(near(r, Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0 * 1.5 / 2560.0, 500.0 / 960.0))), "{r:?}");
    let left = first.translate(vec2(-1920.0, 200.0));
    assert!(near(behind(whole, window(-1920.0 + 192.0, 200.0 + 108.0), left), part(0.1, 0.1)));
    // Zoomed: inside what is shown of the picture, everywhere on the desktop; and a window
    // larger than the monitor keeps its shape.
    let screen = view(vec2(2560.0, 1440.0), first.size(), 2.5, [0.9, 0.1]);
    for x in (-3000..4000).step_by(37) {
        let r = behind(screen, window(x as f32, x as f32 / 3.0), first);
        assert!(screen.expand(1e-5).contains_rect(r), "at {x}: {r:?} is not in {screen:?}");
    }
    let huge = spot(Rect::from_min_size(pos2(-8.0, -8.0), vec2(3840.0, 1080.0)), first);
    assert!(near(huge, Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 0.5))), "{huge:?}");
    assert!(spot(Rect::from_min_size(pos2(5.0, 5.0), Vec2::ZERO), Rect::from_min_size(pos2(0.0, 0.0), Vec2::ZERO)).is_finite());
}

/// Gloss is seen: at its most the light along a pane's top is bright, at half less, and at
/// none there is none. It stays in the margin, clear of the words.
#[test]
fn gloss_lights_the_edge_and_never_the_words() {
    let p = theme::theme(1).palette.unwrap();
    let lum = |c: Color32| c.a() as f32 / 255.0;
    let light = |gloss: u8| lum(bevel_of(&p, polish(gloss)).0);
    // (On a dark pane a fine line of light, not a white one; on paper it takes more.)
    assert!((0.3..0.5).contains(&light(MOST)) && light(0) == 0.0);
    assert!((10..=MOST).step_by(10).all(|g| light(g) > light(g - 10) + 0.01), "a step of the slider that changes nothing");
    let paper = theme::theme(3).palette.unwrap();
    assert!(lum(bevel_of(&paper, 1.0).0) > 0.9);
    let pane = Rect::from_min_size(pos2(10.0, 20.0), vec2(300.0, 200.0));
    let mesh = sheen(pane, Color32::WHITE.gamma_multiply(sheen_light(&p)));
    let words = pane.shrink(SHEEN);
    let (lit, dark): (Vec<egui::epaint::Vertex>, Vec<egui::epaint::Vertex>) = mesh.vertices.iter().copied().partition(|v| v.color.a() > 0);
    assert!(!lit.is_empty() && lit.iter().all(|v| !words.shrink(0.1).contains(v.pos)));
    assert!(dark.iter().all(|v| words.expand(0.1).contains(v.pos)), "it goes out before the words");
    let top = lit.iter().filter(|v| v.pos.y < pane.top() + 1.0).map(|v| v.color.a()).max().unwrap();
    let foot = lit.iter().filter(|v| v.pos.y > pane.bottom() - 1.0).map(|v| v.color.a()).max().unwrap();
    assert!((24..48).contains(&top) && foot < top / 2, "{top} {foot}");
    // It is a fine edge, not a band: three points in, a quarter of it is left.
    let within = lit.iter().filter(|v| pane.shrink(SHEEN_KNEE.0 - 0.1).contains(v.pos)).map(|v| v.color.a()).max().unwrap();
    assert!(within * 4 <= top + 4, "{top} at the edge, {within} three points in");
    // A pane smaller than its own sheen is no trouble.
    for size in [Vec2::ZERO, vec2(2.0, 2.0), vec2(300.0, 5.0)] {
        assert!(sheen(Rect::from_min_size(pos2(0.0, 0.0), size), Color32::WHITE).vertices.iter().all(|v| v.pos.is_finite()));
    }
}

/// On glass a pane has its bevel and the window its grain; flat, no bevel; and a picture
/// is drawn as two copies at most, whatever the frost.
#[test]
fn a_frame_draws_two_copies_at_most_and_blurs_nothing() {
    let ctx = egui::Context::default();
    let copies = Copies::of(&scene(320, 180)).unwrap();
    let levels: Vec<TextureHandle> = copies.levels.into_iter().map(|l| ctx.load_texture("t", l, SHARP)).collect();
    let ids: Vec<_> = levels.iter().map(|t| t.id()).collect();
    let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(320.0, 180.0));
    let drawn = |frost: u8, gloss: u8, id: u64| {
        let glass = Glass { frost, gloss, ..DESKTOP };
        let shown = Shown { id, glow: None, own: false, levels: levels.clone(), glass, bg: Color32::BLACK };
        let p = theme::theme(1).palette.unwrap();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint(ui, area, &shown, |s| view(s, area.size(), 1.0, [0.5, 0.5]), 1.0);
            paint_bevel(ui, area, &p, gloss);
        });
        out.textures_delta.clear();
        let mut pictures = Vec::new();
        let mut paths = 0;
        for s in &out.shapes {
            match &s.shape {
                egui::Shape::Mesh(m) => pictures.push(m.texture_id),
                egui::Shape::Rect(r) if r.brush.is_some() => pictures.push(r.brush.as_ref().unwrap().fill_texture_id),
                egui::Shape::Path(_) => paths += 1,
                _ => {}
            }
        }
        (pictures.iter().filter_map(|t| ids.iter().position(|i| i == t)).collect::<Vec<_>>(), paths)
    };
    assert_eq!(drawn(0, 0, 1), (vec![0], 0));
    assert_eq!(drawn(33, 60, 2), (vec![1], 1));
    assert_eq!(drawn(50, 60, 3), (vec![1, 2], 1));
    assert_eq!(drawn(100, 60, 4), (vec![3], 1));
}

/// A pane with no inside has no bevel, and is no crash; one just bigger has it.
#[test]
fn a_pane_next_to_nothing_has_no_bevel() {
    let ctx = egui::Context::default();
    let p = theme::theme(1).palette.unwrap();
    for (size, lit) in [(Vec2::ZERO, false), (vec2(1.0, 1.0), false), (vec2(300.0, 0.5), false), (vec2(1.9, 300.0), false), (vec2(2.0, 2.0), false), (vec2(2.1, 2.1), true), (vec2(300.0, 200.0), true)] {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| paint_bevel(ui, Rect::from_min_size(pos2(10.0, 10.0), size), &p, MOST));
        out.textures_delta.clear();
        assert_eq!(out.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Path(_))), lit, "{size:?}");
    }
}
