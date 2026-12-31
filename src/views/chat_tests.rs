use super::*;

const PAGE: Rect = Rect { min: pos2(4.0, 66.0), max: pos2(1276.0, 620.0) };

/// Wherever in the window whoever says something is, and however much they say, all of it
/// is between the two bars, beside them and not over them; and its tail ends at them.
#[test]
fn a_bubble_is_always_whole_and_beside_whoever_says_it() {
    for size in [vec2(90.0, 30.0), vec2(320.0, 46.0), vec2(236.0, 30.0)] {
        for x in (0..=1280).step_by(16) {
            for y in (66..=620).step_by(9) {
                for wide in [19.0, 44.0] {
                    let anchor = on_page(Rect::from_center_size(pos2(x as f32, y as f32), vec2(wide, wide)), PAGE);
                    let side = beside(anchor, size, PAGE);
                    let at = place(anchor, size, side, PAGE).unwrap();
                    assert!(PAGE.contains_rect(at), "{at:?} for {anchor:?}");
                    assert_eq!(at.size(), size);
                    assert!(!at.intersects(anchor), "{side:?}: {at:?} over {anchor:?}");
                    let Some(points) = tail(at, anchor, side) else { continue };
                    let edge = at.expand(0.5);
                    assert!(edge.contains(points[0]) && edge.contains(points[1]) && !at.shrink(0.5).contains(points[2]), "{points:?} on {at:?}");
                    let off = points[2].distance(anchor.center()) - wide / 2.0;
                    assert!((0.0..3.0).contains(&off), "it ends at them: {off}, {points:?} for {anchor:?}");
                }
            }
        }
    }
    // By someone on the rail it is over the page's heading, not its first row of covers.
    let face = Rect::from_min_size(pos2(1216.0, 128.0), vec2(19.0, 19.0));
    assert_eq!(beside(face, vec2(320.0, 46.0), PAGE), Beside::Left);
    let at = place(face, vec2(320.0, 46.0), Beside::Left, PAGE).unwrap();
    assert!(at.bottom() < 128.0 && at.right() < 1192.0 && tail(at, face, Beside::Left).is_some(), "{at:?}");
    // Someone in the player bar's party button: over the bar, never on it.
    let button = Rect::from_center_size(pos2(1200.0, 668.0), vec2(46.0, 28.0));
    let button = on_page(button, PAGE);
    let size = vec2(236.0, 46.0);
    let at = place(button, size, Beside::Above, PAGE).unwrap();
    assert!(at.bottom() + TAIL <= PAGE.bottom() && at.bottom() > PAGE.bottom() - 20.0);
    // No room, no bubble: a window too small for one has none cut in half.
    assert_eq!(place(button, size, Beside::Above, Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 400.0))), None);
}

/// Said in the panel beside the page, a bubble of one line or of two is within the page's edges
/// with room to them, and still points at whoever says it.
#[test]
fn a_bubble_from_the_side_panel_keeps_off_the_page_s_edges() {
    let tile = Rect::from_min_max(pos2(228.0, 60.0), pos2(1060.0, 660.0));
    for y in [90.0, 140.0, 300.0] {
        let face = Rect::from_center_size(pos2(1100.0, y), vec2(28.0, 28.0));
        for size in [vec2(90.0, 30.0), vec2(320.0, 46.0)] {
            let at = in_tile(face, size, Beside::Left, tile).unwrap();
            assert!(at.size() == size && tile.shrink(TILE_EDGE - 0.01).contains_rect(at), "{at:?} for {face:?}");
            assert!(tail(at, face, Beside::Left).is_some_and(|t| t[2].x > tile.right()), "{at:?} for {face:?}");
            // Of anyone on the page itself, or of the player bar, this has no say.
            assert_eq!(in_tile(face.translate(vec2(-60.0, 0.0)), size, Beside::Left, tile), None);
            assert_eq!(in_tile(face, size, Beside::Above, tile), None);
        }
        assert_eq!(in_tile(face, vec2(900.0, 30.0), Beside::Left, tile), None, "no room");
    }
}

/// A size that is none, or no number, has no bubble and no tail, and stops nothing. Nor does
/// one exactly as large as the page, at a scale where that comes out a hair larger.
#[test]
fn no_numbers_stop_a_bubble() {
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    let rect = |a: f32, b: f32, c: f32, d: f32| Rect::from_min_max(pos2(a, b), pos2(c, d));
    let face = Rect::from_center_size(pos2(50.0, 50.0), vec2(20.0, 20.0));
    let page = rect(0.1, 0.1, 100.1, 100.1);
    assert!(page.right() - 100.0 < page.left(), "(what a clamp can't take)");
    let odd = [rect(nan, 0.0, 9.0, 9.0), rect(0.0, 0.0, 9.0, nan), rect(nan, nan, nan, nan), rect(0.0, 0.0, inf, inf), rect(-inf, 0.0, 9.0, 9.0), rect(5.0, 5.0, 5.0, 5.0), rect(9.0, 9.0, 0.0, 0.0), Rect::NOTHING, Rect::EVERYTHING, Rect::ZERO];
    let sizes = [vec2(100.0, 44.0), vec2(44.0, 100.0), vec2(100.0, 100.0), vec2(nan, 9.0), vec2(9.0, nan), vec2(inf, inf), vec2(-9.0, 9.0), vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(10_000.0, 10_000.0)];
    for side in [Beside::Left, Beside::Below, Beside::Above] {
        for size in sizes {
            for page in odd.into_iter().chain([page, PAGE, rect(0.0, 0.0, 1.0, 1.0), rect(0.0, 0.0, 20.0, 20.0), rect(0.0, 0.0, 10_000.0, 10_000.0)]) {
                for anchor in odd.into_iter().chain([face]) {
                    let _ = beside(anchor, size, page);
                    if let Some(at) = place(anchor, size, side, page) {
                        assert!(real(at) && real(page) && real(anchor) && page.expand(0.01).contains_rect(at), "{at:?} in {page:?}");
                    }
                    let _ = tail(page, anchor, side);
                    assert!(real(anchor) || tail(PAGE, anchor, side).is_none(), "{anchor:?}");
                }
            }
        }
        // (By someone there it has a tail; by one of no size, or of a bubble of none, none.)
        let wide = rect(0.0, 0.0, 900.0, 900.0);
        let there = rect(400.0, 400.0, 420.0, 420.0);
        let at = place(there, vec2(60.0, 40.0), side, wide).unwrap();
        let none = |r: Rect| Rect::from_center_size(r.center(), vec2(0.0, 0.0));
        assert_eq!([(at, there), (at, none(there)), (none(at), there)].map(|(b, a)| tail(b, a, side).is_some()), [true, false, false], "{side:?}");
        // (Any scale, each size just as wide or as high as the page.)
        for n in 1..4000 {
            let (from, wide) = (n as f32 * 0.1, (n % 97) as f32 + 3.3);
            let page = rect(from, from, from + wide, from + wide);
            for size in [vec2(wide, wide), vec2(wide, 3.0), vec2(page.width(), page.height())] {
                if let Some(at) = place(face, size, side, page) {
                    assert!(page.expand(0.01).contains_rect(at));
                }
            }
        }
    }
}

/// The paper comes from one spot, stays within reach of it and is gone at the end.
#[test]
fn the_party_s_paper_flies_and_is_gone() {
    for i in 0..60 {
        assert_eq!(flies(i, 0.0).0, egui::Vec2::ZERO);
        assert_eq!(flies(i, 1.0).2, 0.0);
        for t in 0..=20 {
            let (at, _, shows) = flies(i, t as f32 / 20.0);
            assert!(at.length() < 480.0 && (0.0..=1.0).contains(&shows));
        }
    }
}

/// Every colour the paper is cut from is as light as the theme's accent is.
#[test]
fn a_party_costs_no_contrast() {
    for p in theme::THEMES.iter().filter_map(|t| t.palette) {
        for i in 0..44 {
            let c = crate::hue::turned(p.accent.to_opaque(), i as f32 * 47.0, 1.1, true, p.light());
            let (is, was) = (theme::luminance(c), theme::luminance(p.accent.to_opaque()));
            assert!(if p.light() { is <= was + 0.002 } else { is >= was - 0.002 }, "piece {i}");
        }
        // And what is said in a bubble reads on it, whatever it is over.
        let (ground, name) = bubble_look(&p);
        for ink in [p.text, name] {
            let reads = theme::contrast(ink.to_opaque(), ground);
            assert!(ground.is_opaque() && reads >= theme::TEXT_CONTRAST, "{reads}");
        }
        // (In a theme of one's own too, its accent hardly another colour than its ground.)
        let (ground, name) = bubble_look(&theme::Palette { accent: p.bg.to_opaque().lerp_to_gamma(p.text.to_opaque(), 0.2), ..p });
        assert!(theme::contrast(name.to_opaque(), ground) >= theme::TEXT_CONTRAST);
    }
}

/// As much as there may ever be of it, every line as long as it may be, costs a frame little.
#[test]
fn a_full_chat_is_drawn_in_no_time() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let mut full = chat::Chat::default();
    let people = chat::People::default();
    for i in 0..200 {
        chat::heard(&serde_json::json!({"chat": {"id": format!("{i}"), "from": format!("m{}", i % 9), "name": "Someone", "text": format!("{i} {}", "a word or two \u{1f389} ".repeat(14))}}));
        full.step(i as f64, &people, false);
    }
    assert_eq!(full.rows.len(), 160);
    let (mut took, mut high, mut drawn) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..40 {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(258.0, 460.0))), ..Default::default() };
        let from = std::time::Instant::now();
        let mut out = ctx.run_ui(raw, |ui| {
            high.push(egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| rows(ui, &full, "me", true, &[])).content_size.y);
        });
        took.push(from.elapsed());
        out.textures_delta.clear();
        let texts = crate::poster::guard::texts(&out.shapes);
        drawn.push((out.shapes.len(), texts.iter().any(|t| t.text.starts_with("199 a word"))));
    }
    // (Those out of sight take the room they took when they were drawn; the last is there.)
    assert!(high[0] > 5000.0 && high.iter().all(|h| (h - high[0]).abs() < 1.0), "{high:?}");
    assert!(drawn[39].1 && 4 * drawn[39].0 < drawn[0].0, "the last thing said is in sight, and little that isn't is drawn: {:?}, {:?}", drawn[0], drawn[39]);
    took.sort();
    println!("a frame of 160 full lines: {:?} at best, {:?} in the middle, {:?} at most", took[0], took[20], took[39]);
    // (The quickest: what it costs, whatever else the machine is at.)
    assert!(took[0] < Duration::from_millis(if cfg!(debug_assertions) { 60 } else { 4 }), "{:?}", took[0]);
}

/// Who picked a song is said whole, whatever room there is: all of it, their name, or their
/// mark alone.
#[test]
fn who_picked_a_song_is_never_cut_short() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let picker = crate::views::Picker { words: "picked by tobiii".into(), name: "tobiii".into(), who: Some(("tobiii".into(), "x".into())) };
    let mut said = Vec::new();
    for most in 20..220 {
        let mut at = Rect::NOTHING;
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0))), ..Default::default() }, |ui| at = crate::views::picker_pill(ui, pos2(280.0, 30.0), most as f32, &picker, "pill"));
        out.textures_delta.clear();
        assert!(at.width() <= most as f32 && at.right() == 280.0, "{at:?} in {most}");
        let words: Vec<_> = crate::poster::guard::texts(&out.shapes).into_iter().filter(|t| t.text.chars().count() > 1).collect();
        assert!(words.iter().all(|t| at.contains_rect(t.rect.shrink(0.5))), "{at:?}");
        said.push(words.into_iter().map(|t| t.text).collect::<String>());
    }
    assert!(said.is_sorted_by_key(String::len), "{said:?}");
    said.dedup();
    assert_eq!(said, ["", "tobiii", "picked by tobiii"]);
}
