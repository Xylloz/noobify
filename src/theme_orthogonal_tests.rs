//! Each of Appearance's settings moves its own part and nothing else: over every theme, in
//! Custom, with the visualiser across the app and without it.

use super::colors_tests::{picture_of, rices};
use super::*;

/// A spread of the colours a listener could pick, corner to corner, and the one that had
/// the visualiser blacked out on Midnight.
fn cube() -> Vec<Rgb> {
    const STEPS: [u8; 6] = [0, 51, 102, 153, 204, 255];
    let mut all = vec![[0xc2, 0x00, 0xff]];
    all.extend(STEPS.iter().flat_map(|r| STEPS.iter().flat_map(move |g| STEPS.map(|b| [*r, *g, b]))));
    all
}

fn custom(picks: &[(Slot, Rgb)], tile_alpha: Option<u8>, glow: Option<u8>) -> ThemeOverrides {
    let mut o = ThemeOverrides { tile_alpha, glow, ..ThemeOverrides::none(ColorMode::Custom) };
    for (slot, c) in picks {
        o.set(*slot, Some(*c));
    }
    o
}

/// What a listener could have picked before the colour a test moves.
fn starts() -> Vec<ThemeOverrides> {
    vec![
        custom(&[], None, None),
        custom(&[(Slot::Tiles, [0, 0, 0])], None, None),
        custom(&[(Slot::Tiles, [0, 0, 0]), (Slot::Background, [0, 0, 0])], Some(150), Some(120)),
        custom(&[(Slot::Accent, [40, 40, 90]), (Slot::Secondary, [90, 20, 20]), (Slot::Muted, [70, 70, 76])], Some(255), None),
        custom(&[(Slot::Background, [240, 236, 228]), (Slot::Tiles, [255, 255, 255]), (Slot::Border, [9, 9, 9])], Some(60), Some(200)),
    ]
}

/// All of a look that is not the text (nor the pointed-at row, which goes with it): the
/// colours, the glow, and the tiles as they are filled, unlit, coming in and lit.
#[derive(PartialEq, Debug)]
struct Rest {
    colours: [Color32; 7],
    glow: Option<GlowKey>,
    fills: [Color32; 3],
}

fn rest(r: &Rice) -> Rest {
    note_backdrop(r);
    let p = r.palette;
    Rest {
        colours: [p.bg, p.base, p.dim, p.accent, p.accent2, p.border, p.tile],
        glow: match &r.backdrop {
            Some(Backdrop::Glow(g)) => Some(g.key),
            _ => None,
        },
        fills: [0.0, 0.5, 1.0].map(|k| tile_fill_at(&p, k)),
    }
}

/// `own` over again, for another look laid on it.
fn again(own: &Rice) -> Rice {
    Rice { palette: own.palette, backdrop: own.backdrop.clone(), glass: own.glass, custom: own.custom }
}

#[test]
fn text_moves_nothing_but_the_text() {
    for (name, _, own, ground) in rices() {
        for start in starts() {
            let before = rest(&start.dressed(again(&own), ground));
            for text in cube() {
                let mut o = start;
                o.set(Slot::Text, Some(text));
                let now = o.dressed(again(&own), ground);
                assert_eq!(Slot::Text.of(&now.palette), text, "{name}");
                assert_eq!(rest(&now), before, "{name}: text {} over {start:?}", hex(text));
            }
        }
    }
}

/// The report itself: Midnight, black tiles, `#c200ff` words, the visualiser across the app.
#[test]
fn violet_words_on_midnight_leave_the_visualiser_showing() {
    let o = custom(&[(Slot::Text, [0xc2, 0x00, 0xff]), (Slot::Tiles, [0, 0, 0])], None, None);
    let r = o.dressed(colors_tests::rice(MIDNIGHT, None), Ground::Colour);
    note_backdrop(&r);
    assert_eq!(tile_fill_at(&r.palette, 1.0).a(), MIDNIGHT_LIT_TILE);
    // Said, on the tiles the visualiser is behind.
    let said = faint_over(&r.palette, &[r.palette.bg], pane().guarded, true);
    assert!(matches!(said[..], [Faint { words: "Text", on: "tiles", ratio }] if ratio < TEXT_CONTRAST), "{said:?}");
}

/// Every colour picked is drawn as picked, however it reads with the others.
#[test]
fn custom_colours_come_out_as_picked() {
    let colours = cube();
    for (name, _, own, ground) in rices() {
        for i in 0..colours.len() {
            let mut o = custom(&[], Some(255), Some(100));
            for (n, slot) in Slot::ALL.into_iter().enumerate() {
                o.set(slot, Some(colours[(i * (n + 1) + 31 * n) % colours.len()]));
            }
            let p = o.dressed(again(&own), ground).palette;
            for slot in Slot::ALL.into_iter().filter(|s| *s != Slot::Border || own.palette.border.a() == 255) {
                assert_eq!(Some(slot.of(&p)), o.get(slot), "{name}: {}", slot.name());
            }
        }
    }
}

#[test]
fn tile_opacity_moves_the_tiles_at_every_step_lit_or_not() {
    for (name, _, own, ground) in rices() {
        for picks in [&[][..], &[(Slot::Text, [0xc2, 0x00, 0xff])], &[(Slot::Text, [0, 0, 0]), (Slot::Tiles, [0, 0, 0])]] {
            let mut last = [0; 3];
            for a in TILE_ALPHA {
                let r = custom(picks, Some(a), None).dressed(again(&own), ground);
                note_backdrop(&r);
                assert!(r.palette.lit_tile.a() <= r.palette.tile.a());
                let now = [0.0, 0.5, 1.0].map(|k| tile_fill_at(&r.palette, k).a());
                assert_eq!((now[0], now[2]), (a, a), "{name}");
                assert!(now.iter().zip(last).all(|(n, l)| *n > l), "{name}: {last:?} then {now:?}");
                last = now;
            }
        }
    }
}

/// The glow is of the background, the accents and its strength: dragging anything else
/// paints it no more.
#[test]
fn only_what_the_glow_is_made_of_paints_it_again() {
    let start = custom(&[(Slot::Accent, [200, 90, 10])], None, Some(130));
    let (_, _, ember, ground) = rices().into_iter().find(|r| r.0 == "Ember").unwrap();
    let key = |o: &ThemeOverrides| rest(&o.dressed(again(&ember), ground)).glow.unwrap();
    let before = key(&start);
    let painted = GLOWS.with(|n| n.get());
    for slot in [Slot::Text, Slot::Muted, Slot::Border, Slot::Tiles] {
        for c in cube() {
            let mut o = start;
            o.set(slot, Some(c));
            assert_eq!(key(&o), before, "{} {}", slot.name(), hex(c));
        }
    }
    for a in TILE_ALPHA {
        assert_eq!(key(&ThemeOverrides { tile_alpha: Some(a), ..start }), before);
    }
    assert_eq!(GLOWS.with(|n| n.get()), painted, "painted again for what it is not made of");
    for slot in [Slot::Accent, Slot::Secondary, Slot::Background] {
        let mut o = start;
        o.set(slot, Some([12, 34, 56]));
        assert_ne!(key(&o), before, "{}", slot.name());
    }
    assert_ne!(key(&ThemeOverrides { glow: Some(131), ..start }), before);
    // And the window keeps the picture it has for the same key.
    assert!(include_str!("main.rs").contains("now.glow == Some(glow.key)"));
}

#[test]
fn the_badge_comes_with_low_contrast_and_goes_and_touches_nothing() {
    let dark = [DARK.bg];
    for text in cube() {
        for muted in [[20, 20, 24], [90, 90, 96], [158, 158, 164]] {
            let o = custom(&[(Slot::Text, text), (Slot::Muted, muted), (Slot::Tiles, [30, 30, 34])], Some(200), None);
            let p = o.dressed(colors_tests::rice(DARK, None), Ground::Colour).palette;
            let was = (o, p);
            let said = faint_over(&p, &dark, false, false);
            let on = [over(p.tile, p.bg), p.bg];
            for (words, slot, least) in [("Text", Slot::Text, 4.5), ("Muted text", Slot::Muted, 3.0)] {
                let [r, g, b] = o.get(slot).unwrap();
                let ratio = on.iter().map(|s| contrast(c(r, g, b), *s)).fold(f32::MAX, f32::min);
                let has = said.iter().find(|f| f.words == words);
                assert_eq!(has.is_some(), ratio < least, "{words} {} at {ratio}", hex([r, g, b]));
                assert!(has.is_none_or(|f| f.ratio == ratio));
            }
            assert_eq!(was, (o, o.dressed(colors_tests::rice(DARK, None), Ground::Colour).palette));
        }
    }
    // A theme as it comes, just switched to Custom, is not nagged about, visualiser or not.
    // (Over a wallpaper or a window anything can be true.)
    for (name, _, own, ground) in rices().into_iter().filter(|r| matches!(r.3, Ground::Colour | Ground::Gradient)) {
        let r = custom(&[], None, None).dressed(own, ground);
        let grounds = grounds_under(&r.palette, r.backdrop.as_ref(), &r.glass);
        for wide in [false, true] {
            assert_eq!(faint_over(&r.palette, &grounds, r.glass.guarded, wide), [], "{name}, visualiser {wide}");
        }
    }
}

/// Switched on over Custom's colours by hand, the guard makes tiles more solid and still
/// moves no colour; and a theme with no switch for it hears none.
#[test]
fn the_guard_by_hand_moves_no_picked_colour() {
    let white = image::RgbImage::from_pixel(64, 36, image::Rgb([255; 3]));
    let start = custom(&[(Slot::Text, [230, 230, 236]), (Slot::Accent, [60, 60, 120])], Some(90), None);
    let guarded = |on| ThemeOverrides { surface: Surface { guard: on, ..Default::default() }, ..start };
    let look = |o: ThemeOverrides| {
        let r = o.dressed(colors_tests::rice(Palette::neutral(), Some(picture_of(&white))), Ground::Wallpaper);
        note_backdrop(&r);
        (r.palette, tile_fill_at(&r.palette, 0.0).a())
    };
    let (off, on) = (look(guarded(None)), look(guarded(Some(true))));
    assert_eq!((off, off.1), (look(guarded(Some(false))), 90));
    assert!(on.0 == off.0 && on.1 > 90, "{on:?}");
    let plain = guarded(Some(true)).dressed(colors_tests::rice(MIDNIGHT, None), Ground::Colour);
    assert!(!plain.glass.guarded);
    // The themes as they come, and an accent alone, are guarded as they were.
    for mode in [ColorMode::Theme, ColorMode::Accent] {
        for (name, _, own, ground) in rices() {
            assert!(ThemeOverrides::none(mode).dressed(own, ground).glass.guarded, "{name}");
        }
    }
}

/// Guarded, however little the words have to give, a see-through tile is never made so
/// solid over the visualiser that there is none to see.
#[test]
fn no_words_black_the_visualiser_out() {
    let mut most = 0;
    for (name, _, own, ground) in rices() {
        note_backdrop(&own);
        let base = own.palette;
        // (Each as it comes, and with every colour of words in it.)
        let words = std::iter::once((base.text, base.dim)).chain(cube().into_iter().flat_map(|[r, g, b]| [(c(r, g, b), base.dim), (base.text, c(r, g, b))]));
        for (text, dim) in words {
            // (The theme's own tile, not made solid for these words first.)
            let p = Palette { text, dim, ..base };
            let mut grounds = vec![behind_tiles(&p)];
            if matches!(ground, Ground::Wallpaper | Ground::Glass) {
                grounds.extend(any_grounds(&p));
            }
            let lit = p.wide_tile(&grounds, WIDE_STRENGTH).a();
            assert!(lit <= 236, "{name}: {text:?} and {dim:?} make it {lit}");
            most = most.max(lit);
        }
    }
    eprintln!("the most solid a lit tile gets: {most} of 255");
}

#[test]
fn light_or_dark_goes_by_the_tile_as_it_comes_out() {
    for t in &THEMES {
        let p = t.palette.unwrap_or_else(Palette::neutral);
        assert_eq!(p.light(), t.name == "Light", "{}", t.name);
    }
    let look = |bg: u8, tile: u8, a: u8| {
        let o = custom(&[(Slot::Background, [bg; 3]), (Slot::Tiles, [tile; 3])], Some(a), None);
        o.dressed(colors_tests::rice(DARK, None), Ground::Colour).palette
    };
    // Solid pale tiles on black are light, dark ones on white are not, whatever the
    // background is alone; thin, they are as what shows through them.
    assert!(look(0, 255, 255).light() && !look(255, 0, 255).light());
    assert!(!look(0, 255, 60).light() && look(255, 0, 60).light());
    // It goes over once as the tiles grow solid, and never by the words.
    let turns = |bg, tile| TILE_ALPHA.map(|a| look(bg, tile, a).light()).collect::<Vec<_>>().windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!((turns(0, 255), turns(255, 0), turns(0, 0), turns(255, 255)), (1, 1, 0, 0));
    // What is made to read is made to read on the tiles.
    for (bg, tile) in [(0, 255), (255, 0)] {
        let p = look(bg, tile, 255);
        for colour in [COST_MEDIUM, GOLD, FIXED, SPOTIFY] {
            let drawn = p.reads(colour, &[p.bg], TEXT_CONTRAST);
            assert!(contrast(drawn, over(p.tile, p.bg)) >= TEXT_CONTRAST - 0.01, "{colour:?} on {tile}");
        }
        // Behind such tiles the visualiser is drawn for the ground it lies on; on Now
        // Playing, for the tile.
        note_backdrop(&Rice { palette: p, backdrop: None, glass: surface::NONE, custom: true });
        let _lent = lend(p);
        assert_eq!((wide_ground(0.0, true), wide_ground(0.0, false)), (Color32::from_gray(bg), Color32::from_gray(tile)));
        assert_eq!(VizInk::on(wide_ground(0.0, false)).ink(), p.light());
    }
}

#[test]
fn a_theme_code_carries_the_whole_look() {
    let mut looks = starts();
    looks.extend([ThemeOverrides::default(), ThemeOverrides::none(ColorMode::Accent)]);
    for slot in Slot::ALL {
        looks.push(custom(&[(slot, [0, 127, 255])], None, None));
    }
    let mut full = custom(&[], Some(180), Some(140));
    for (i, slot) in Slot::ALL.into_iter().enumerate() {
        full.set(slot, Some([i as u8, 255 - i as u8, 0xc2]));
    }
    looks.push(full);
    let glasses = [None, Some(0), Some(37), Some(90)].into_iter().flat_map(|v| {
        [None, Some(false), Some(true)].into_iter().flat_map(move |guard| [Surface { frost: v, guard, ..Default::default() }, Surface { tint: v, guard, ..Default::default() }, Surface { gloss: v, guard, ..Default::default() }, Surface { frost: v, tint: v, gloss: v, guard }])
    });
    let others = Surface { frost: Some(1), tint: Some(2), gloss: Some(3), guard: Some(true) };
    for surface in glasses {
        for theme in LISTED {
            for o in &looks {
                let o = ThemeOverrides { surface, ..*o };
                let code = o.code(theme);
                assert!(code.len() <= CODE_MOST, "{code}");
                assert_eq!(ThemeOverrides::from_code(&code), Ok((theme, o)), "{code}");
                // Pasted over another glass, a theme with glass comes with its own; none
                // set is said too.
                if matches!(self::theme(theme).ground, Ground::Wallpaper | Ground::Glass) || surface != Surface::default() {
                    assert_eq!(ThemeOverrides::pasted(&code, others), Ok((theme, o)), "{code}");
                }
                // And the same through the settings.
                assert_eq!(serde_json::from_value::<ThemeOverrides>(serde_json::to_value(o).unwrap()).unwrap(), o);
            }
        }
    }
    // One from before codes said the glass reads as it did, and leaves the glass there.
    let old = "noobify-theme:1;b=10;k=c;a=ff80aa;s=ffbec8;t=f4f0ec;m=b4acb0;g=140e16;p=2c1e30;e=604664;o=180;w=140";
    let (theme, read) = ThemeOverrides::pasted(old, others).unwrap();
    assert_eq!((theme, read.surface, read.get(Slot::Text), read.tile_alpha, read.glow), (10, others, Some([0xf4, 0xf0, 0xec]), Some(180), Some(140)));
    assert_eq!(read.uncoloured(), ThemeOverrides { surface: others, ..ThemeOverrides::none(ColorMode::Custom) });
    assert_eq!(ThemeOverrides::from_code(old).unwrap().1.surface, Surface::default());
    // Brought into range, and refused as strictly as the rest.
    let far = ThemeOverrides::from_code("noobify-theme:1;b=0;k=c;f=999;i=100;l=101;r=1").unwrap().1.surface;
    assert_eq!(far, Surface { frost: Some(100), tint: Some(90), gloss: Some(100), guard: Some(true) });
    for bad in ["f=", "f=-1", "i=1e1", "l=x", "r=2", "r=", "r=on", "f=1;f=1", "i=1;i=2", "l=1;l=1", "r=d;r=1"] {
        assert!(ThemeOverrides::from_code(&format!("noobify-theme:1;b=0;k=c;{bad}")).is_err(), "{bad}");
    }
}

/// A song's accents over the listener's own colours are only the accents, they read, and
/// they go without a trace.
#[test]
fn a_songs_accents_come_and_go_over_custom_colours() {
    let songs = [Accents { pop: (240.0, 1.0), second: (275.0, 1.0) }, Accents { pop: (60.0, 1.0), second: (95.0, 1.0) }];
    for (name, _, own, ground) in rices() {
        for start in starts() {
            let r = start.dressed(again(&own), ground);
            let (base, grounds) = (r.palette, grounds_under(&r.palette, r.backdrop.as_ref(), &r.glass));
            for song in songs {
                let on = base.sung(song, &grounds, r.glass.guarded).accents_apart(&grounds);
                assert_eq!(Palette { accent: base.accent, accent2: base.accent2, ..on }, base, "{name}");
                // The text picked anew leaves them be.
                let mut o = start;
                o.set(Slot::Text, Some([0xc2, 0, 0xff]));
                let other = o.dressed(again(&own), ground).palette;
                let there = other.sung(song, &grounds, false).accents_apart(&grounds);
                assert_eq!((there.accent, there.accent2), (on.accent, on.accent2), "{name}");
                // Off again: the very colours picked.
                let back = Fade { from: on, to: base, began: std::time::Instant::now(), secs: 1.2, guarded: r.glass.guarded };
                assert_eq!(back.at(1.0), base, "{name}");
            }
        }
    }
}

/// Headings are in the text colour picked, too; a theme as it comes has them as it did.
#[test]
fn headings_are_in_the_text_colour_picked() {
    let strong = |o: ThemeOverrides| {
        let r = o.dressed(colors_tests::rice(DARK, None), Ground::Colour);
        note_backdrop(&r);
        visuals(r.palette, &[r.palette.bg]).strong_text_color()
    };
    assert_eq!(strong(custom(&[(Slot::Text, [0xc2, 0, 0xff])], None, None)), Color32::from_rgb(0xc2, 0, 0xff));
    assert_eq!(strong(ThemeOverrides::default()), Color32::WHITE);
}

/// Desktop and Clear come flat: a bevel is only there for who asks for one.
#[test]
fn glass_comes_without_gloss() {
    assert_eq!((surface::DESKTOP.gloss, surface::CLEAR.gloss, surface::NONE.gloss), (0, 0, 0));
    for (_, n, own, ground) in rices() {
        for mode in ColorMode::ALL {
            assert_eq!(ThemeOverrides::none(mode).dressed(again(&own), ground).glass.gloss, 0, "theme {n}");
        }
    }
    assert!(surface::PRESETS.iter().any(|p| p.2[2] > 0));
}

/// Wherever Frost and Tint are, over a dark, a bright and a split picture, in the theme's
/// colours and in Custom's: the visualiser across the app is drawn in colours that stand off
/// what it lies on and shows through the tiles, and guarded, the words keep what they must.
#[test]
fn the_visualiser_shows_and_the_words_read_at_every_glass() {
    let split = image::RgbImage::from_fn(640, 360, |x, _| if x < 320 { image::Rgb([0; 3]) } else { image::Rgb([255; 3]) });
    let flat = |v: u8| image::RgbImage::from_pixel(64, 36, image::Rgb([v; 3]));
    let (mut faintest, mut unlit) = (f32::MAX, f32::MAX);
    for picture in [flat(0), flat(90), flat(255), split].iter().map(picture_of) {
        for start in [ThemeOverrides::default(), custom(&[(Slot::Text, [0xc2, 0, 0xff]), (Slot::Tiles, [0, 0, 0])], None, None)] {
            for frost in (0..=100).step_by(25) {
                for tint in (0..=100).step_by(10) {
                    let o = ThemeOverrides { surface: Surface { frost: Some(frost), tint: Some(tint), ..Default::default() }, ..start };
                    let r = o.dressed(colors_tests::rice(Palette::neutral(), Some(picture.clone())), Ground::Wallpaper);
                    note_backdrop(&r);
                    let (p, what) = (r.palette, format!("{:?} frost {frost} tint {tint}", o.mode));
                    let _lent = lend(p);
                    let ink = VizInk::on(wide_ground(0.0, true));
                    let least = if ink.ink() { INK_CONTRAST } else { VIZ_CONTRAST };
                    let (tile, ground) = (tile_fill_at(&p, 1.0), behind_tiles(&p));
                    assert!(tile.a() < 250, "{what}: {}", tile.a());
                    let (mut shows, mut was) = (1.0f32, 1.0f32);
                    for colour in [p.accent, p.accent2, SPOTIFY, YOUTUBE, GOLD, Color32::from_rgb(60, 60, 200)] {
                        let drawn = ink.color(colour);
                        assert!(contrast(drawn, ink.ground) >= least - 0.01 || ink.edge(drawn).is_some(), "{what}: {colour:?}");
                        let stands = |c: Color32| contrast(over(tile, over(c.gamma_multiply(WIDE_STRENGTH), ground)), over(tile, ground));
                        shows = shows.max(stands(drawn));
                        was = was.max(stands(VizInk::on(viz_ground(0.0, true)).color(colour)));
                    }
                    (faintest, unlit) = (faintest.min(shows), unlit.min(was));
                    if r.glass.guarded {
                        let own = Palette { tile: floor_tile_with(&p, true), ..p };
                        assert!(own.keeps_over(tile, ground, WIDE_STRENGTH, LIT_KEEPS), "{what}");
                    }
                }
            }
        }
    }
    // (Drawn everywhere in the tile's own ink, it all but went over a bright picture.)
    assert!(faintest > 1.08 && unlit < faintest, "{faintest:.3}:1 off the tiles at its faintest, {unlit:.3}:1 in the tile's ink");
}

/// Theater's wash is never so strong that the visualiser goes, whatever the words are, and
/// takes nothing from the colours or the tiles.
#[test]
fn theaters_wash_leaves_the_look_and_the_glow() {
    for text in cube().into_iter().step_by(9) {
        let o = custom(&[(Slot::Text, text), (Slot::Tiles, [0, 0, 0])], Some(150), Some(150));
        let r = o.dressed(colors_tests::rice(MIDNIGHT, None), Ground::Colour);
        let before = rest(&r);
        let wash = theater_wash(&r.palette, 0.42, &crate::views::theater_lyric_inks(&r.palette));
        assert!(wash.a() as f32 <= WASH_MOST * 255.0 + 0.5);
        assert_eq!(rest(&r), before);
    }
}
