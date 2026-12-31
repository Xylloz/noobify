//! The glass over the themes, the Readability Guard, and the accent of the song playing.

use super::colors_tests::{picture_of, rice, rices};
use super::*;

fn set(surface: Surface) -> ThemeOverrides {
    ThemeOverrides { surface, ..Default::default() }
}

/// Glass changes no colour, in any mode; it stays through a change of theme and "Reset to
/// base"; and themes without glass are as they come whatever is set.
#[test]
fn the_glass_is_apart_from_the_colours() {
    let glass = Surface { frost: Some(10), tint: Some(70), gloss: Some(0), guard: Some(false) };
    for mode in ColorMode::ALL {
        let o = ThemeOverrides { surface: glass, ..ThemeOverrides::none(mode) };
        assert!(!o.changes() && !o.is_default());
        assert_eq!((o.on_new_theme().surface, o.uncoloured().surface), (glass, glass));
        for (name, _, own, ground) in rices() {
            let (palette, plain) = (own.palette, matches!(ground, Ground::Colour | Ground::Gradient));
            let dressed = o.dressed(own, ground);
            let flat = Glass { guarded: mode != ColorMode::Custom, ..surface::NONE };
            assert_eq!(dressed.glass == flat, plain, "{name}");
            let base = if ground == Ground::Glass { dressed.palette.base } else { palette.base };
            assert_eq!(dressed.palette, Palette { base, ..palette }, "{name}");
        }
    }
    // Written beside the colours, and read back; what is out of range is brought in.
    let o = set(glass);
    let json = serde_json::to_value(o).unwrap();
    assert_eq!(json, serde_json::json!({ "frost": 10, "tint": 70, "gloss": 0, "guard": false }));
    assert_eq!(serde_json::from_value::<ThemeOverrides>(json).unwrap(), o);
    let far: ThemeOverrides = serde_json::from_value(serde_json::json!({ "frost": 9999, "tint": 100, "gloss": -4, "guard": "off" })).unwrap();
    assert_eq!(far.surface, Surface { frost: Some(100), tint: Some(90), gloss: None, guard: None });
    // And said in a theme code.
    assert_eq!(o.code(4), "noobify-theme:1;b=4;k=t;f=10;i=70;l=0;r=0");
}

/// Clear's Tint is how much of its colour lies over the window behind; left alone it is
/// Clear's own to the bit.
#[test]
fn clears_tint_is_its_window_tint() {
    let clear = |surface| set(surface).dressed(rice(CLEAR, None), Ground::Glass).palette.base;
    assert_eq!(clear(Surface::default()), CLEAR.base);
    let alpha = |tint| clear(Surface { tint: Some(tint), ..Default::default() }).a();
    assert_eq!((alpha(0), alpha(90)), (0, 230));
    assert!((alpha(surface::CLEAR.tint) as i32 - CLEAR.base.a() as i32).abs() <= 1);
}

/// Guarded, the words, the quiet words and both accents keep 4.5:1 on Desktop's and Clear's
/// tiles wherever the sliders are, over the brightest and the darkest there is; without
/// it the tiles are as they come, and there are looks that don't.
#[test]
fn the_guard_holds_the_words_at_every_glass() {
    let halves = image::RgbImage::from_fn(640, 360, |x, _| if x < 320 { image::Rgb([0; 3]) } else { image::Rgb([255; 3]) });
    let least = |p: &Palette, tile: Color32, grounds: &[Color32]| {
        let on: Vec<Color32> = grounds.iter().map(|g| over(tile, *g)).collect();
        [p.text, p.dim, p.accent, p.accent2].into_iter().flat_map(|ink| on.iter().map(move |g| contrast(ink, *g))).fold(f32::MAX, f32::min)
    };
    let mut worst = f32::MAX;
    for (own, ground) in [(rice(Palette::neutral(), Some(picture_of(&halves))), Ground::Wallpaper), (rice(CLEAR, None), Ground::Glass)] {
        for frost in (0..=100).step_by(20) {
            for tint in (0..=90).step_by(15) {
                for gloss in [0, 100] {
                    let o = set(Surface { frost: Some(frost), tint: Some(tint), gloss: Some(gloss), guard: None });
                    let r = o.dressed(rice(own.palette, own.backdrop.clone()), ground);
                    let grounds = grounds_under(&r.palette, r.backdrop.as_ref(), &r.glass);
                    let held = least(&r.palette, r.palette.floor_tile(&grounds), &grounds);
                    assert!(held >= TEXT_CONTRAST, "{ground:?} {:?}: {held}", r.glass);
                    worst = worst.min(least(&r.palette, r.palette.tile, &grounds));
                }
            }
        }
    }
    assert!(worst < 2.0, "the guard does nothing: {worst}");
}

/// Guard off, tiles are exactly as solid as picked, lit or not; on, they are more solid
/// where the words need it (Clear with no tint, over any window at all).
#[test]
fn the_guard_off_leaves_the_tiles_as_picked() {
    let bare = set(Surface { tint: Some(0), ..Default::default() }).dressed(rice(CLEAR, None), Ground::Glass).palette;
    assert_eq!((floor_tile_with(&bare, false), lit_tile_with(&bare, false)), (bare.tile, bare.lit_tile));
    assert!(floor_tile_with(&bare, true).a() > bare.tile.a());
    assert!(lit_tile_with(&bare, true).a() > bare.lit_tile.a());
}

const SONGS: [Accents; 5] = [
    Accents { pop: (240.0, 1.0), second: (275.0, 1.0) },
    Accents { pop: (60.0, 1.0), second: (95.0, 1.0) },
    Accents { pop: (0.0, 0.7), second: (180.0, 0.3) },
    Accents { pop: (265.0, 0.2), second: (30.0, 0.9) },
    Accents { pop: (140.0, 0.9), second: (320.0, 0.6) },
];

/// A song's accents keep their hue and read as words on every theme, light and dark, over
/// whatever is behind it.
#[test]
fn a_songs_accents_read_on_every_theme() {
    // (Each as it comes, and those with glass with no tint at all too.)
    let bare = |ground| set(Surface { tint: Some(0), ..Default::default() }).dressed(rice(CLEAR, None), ground);
    let mut all = rices();
    all.push(("Clear without its tint".into(), 6, bare(Ground::Glass), Ground::Glass));
    let halves = image::RgbImage::from_fn(640, 360, |x, _| if x < 320 { image::Rgb([0; 3]) } else { image::Rgb([255; 3]) });
    let split = set(Surface { tint: Some(0), ..Default::default() }).dressed(rice(Palette::neutral(), Some(picture_of(&halves))), Ground::Wallpaper);
    all.push(("Desktop, half white".into(), 0, split, Ground::Wallpaper));
    for (name, _, own, _) in all {
        let p = own.palette;
        let grounds = grounds_under(&p, own.backdrop.as_ref(), &own.glass);
        for song in SONGS {
            let sung = p.sung(song, &grounds, true);
            assert_eq!(Palette { accent: p.accent, accent2: p.accent2, ..sung }, p, "{name}: more than the accents changed");
            // On a tile over every ground there is; pointed-at rows and popups over what
            // stands for it.
            let shown = Palette { tile: sung.floor_tile(&grounds), ..sung };
            let on: Vec<Color32> = grounds.iter().map(|g| shown.surfaces(*g)[0]).chain(shown.surfaces(grounds[0])).collect();
            for (accent, hue) in [(sung.accent, song.pop.0), (sung.accent2, song.second.0)] {
                let least = on.iter().map(|s| contrast(accent, *s)).fold(f32::MAX, f32::min);
                assert!(least >= TEXT_CONTRAST - 0.01, "{name}, {song:?}: {least}");
                let (h, s, _) = to_hsl(accent);
                let off = (h - hue).rem_euclid(360.0);
                assert!(s < 0.1 || off.min(360.0 - off) < 8.0, "{name}: hue {hue} came out {h}");
            }
        }
    }
}

/// From one song's accents to the next's they stay readable all the way: plainly mixed,
/// halfway between a blue and a yellow that read is a grey that doesn't.
#[test]
fn accents_read_all_the_way_from_one_song_to_the_next() {
    let mut dips = 0;
    for theme in [DARK, LIGHT, NORD] {
        let grounds = [theme.bg];
        for from in SONGS {
            for to in SONGS {
                let fade = Fade { from: theme.sung(from, &grounds, true), to: theme.sung(to, &grounds, true), began: std::time::Instant::now(), secs: 1.0, guarded: false };
                for k in 0..=20 {
                    let k = k as f32 / 20.0;
                    let (plain, kept) = (fade.from.lerp(&fade.to, k), fade.from.lerp(&fade.to, k).settled(&grounds));
                    let least = |p: Palette| p.surfaces(theme.bg).iter().map(|s| contrast(p.accent, *s)).fold(f32::MAX, f32::min);
                    dips += (least(plain) < TEXT_CONTRAST) as u32;
                    assert!(least(kept) >= TEXT_CONTRAST - 0.01, "{from:?} to {to:?} at {k}: {}", least(kept));
                }
                assert_eq!((fade.at(0.0), fade.at(1.0)), (fade.from, fade.to));
            }
        }
    }
    assert!(dips > 0, "nothing to keep: the guard on the way is not needed");
}

/// The song's accents turned off, they are kept readable on their way back to the
/// theme's: the fade knows it is guarded, though the setting is off by then.
#[test]
fn accents_read_on_the_way_back_to_the_themes() {
    let mut dips = 0;
    for theme in [DARK, LIGHT, NORD] {
        note_backdrop(&rice(theme, None));
        let least = |p: Palette| p.surfaces(theme.bg).iter().map(|s| contrast(p.accent, *s)).fold(f32::MAX, f32::min);
        // (Its own accents being any that read, as one picked by the listener.)
        for (song, own) in SONGS.iter().flat_map(|s| SONGS.map(|own| (*s, own))) {
            let fade = |guarded| Fade { from: theme.sung(song, &[theme.bg], true), to: theme.sung(own, &[theme.bg], true), began: std::time::Instant::now(), secs: 1.0, guarded };
            for k in 0..20 {
                let k = k as f32 / 20.0;
                dips += (least(fade(false).at(k)) < TEXT_CONTRAST) as u32;
                assert!(least(fade(true).at(k)) >= TEXT_CONTRAST - 0.01, "{song:?} to {own:?} at {k}");
            }
        }
    }
    assert!(dips > 0, "nothing to keep");
    // And as it is begun: guarded with the setting off, unless the guard is.
    let ctx = egui::Context::default();
    ease_accents(&ctx);
    assert!(FADE.locked().take().unwrap().guarded);
    note_backdrop(&Rice { glass: Glass { guarded: false, ..surface::DESKTOP }, ..rice(DARK, None) });
    ease_accents(&ctx);
    assert!(!FADE.locked().take().unwrap().guarded);
}

/// The guard off, Settings says so where any word can't be read: over a white window
/// behind Clear, and over the one bright patch of a dark wallpaper. On, there is
/// nothing to say.
#[test]
fn what_cant_be_read_without_the_guard_is_said() {
    let patch = image::RgbImage::from_fn(640, 360, |x, _| if x < 576 { image::Rgb([0; 3]) } else { image::Rgb([255; 3]) });
    let says = |palette: Palette, backdrop: Option<Backdrop>, ground: Ground, unguarded: bool| {
        let r = set(Surface { tint: Some(0), guard: unguarded.then_some(false), ..Default::default() }).dressed(rice(palette, backdrop), ground);
        note_backdrop(&r);
        let _lent = lend(r.palette);
        faint_words()
    };
    let clear = says(CLEAR, None, Ground::Glass, true);
    assert!(clear.is_some_and(|(_, ratio)| ratio < TEXT_CONTRAST), "{clear:?}");
    let desktop = says(Palette::neutral(), Some(picture_of(&patch)), Ground::Wallpaper, true);
    assert!(desktop.is_some_and(|(_, ratio)| ratio < TEXT_CONTRAST), "{desktop:?}");
    assert_eq!(says(CLEAR, None, Ground::Glass, false), None);
    assert_eq!(says(Palette::neutral(), Some(picture_of(&patch)), Ground::Wallpaper, false), None);
}

/// A lit tile is worked out again for another tint, though the picture is the theme's own
/// background, so that all else it goes by is the same.
#[test]
fn a_lit_tile_is_not_kept_from_another_tint() {
    // (A tile solid enough for its words over anything, and a lit one that isn't.)
    let own = Palette::neutral();
    let fill = |alpha| Color32::from_rgba_unmultiplied(20, 20, 26, alpha);
    let p = Palette { tile: fill(240), lit_tile: fill(90), ..own };
    let flat = image::RgbImage::from_pixel(64, 36, image::Rgb([p.bg.r(), p.bg.g(), p.bg.b()]));
    let picture = picture_of(&flat);
    // (No gloss, or the grain's part would differ.)
    let at = |tint| {
        note_backdrop(&Rice { palette: p, backdrop: Some(picture.clone()), glass: Glass { tint, gloss: 0, ..surface::DESKTOP }, custom: false });
        lit_tile_with(&p, true)
    };
    let (none, some) = (at(0), at(26));
    assert!(none.a() > some.a(), "{none:?} {some:?}");
}

/// A cover's own colours are found, and one without any says so, so the theme's accent
/// stands rather than a made-up violet.
#[test]
fn a_covers_accents_are_its_own_and_a_grey_one_has_none() {
    let jpeg = |c: [u8; 3]| {
        let mut out = Vec::new();
        let img = image::RgbImage::from_fn(300, 300, |x, _| image::Rgb(if x < 200 { [24, 24, 28] } else { c }));
        image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    };
    let (_, _, red) = art_backdrop(&jpeg([220, 30, 40]), false).unwrap();
    let hue = red.unwrap().pop.0;
    assert!(!(20.0..=340.0).contains(&hue), "{hue}");
    let (_, _, grey) = art_backdrop(&jpeg([200, 200, 200]), false).unwrap();
    assert_eq!(grey, None);
}

/// Read once: the same file asked for again while it is on screen gives how it measured
/// and none of its pixels; another file, or one written over, is read.
#[test]
fn a_wallpaper_on_screen_is_not_read_again() {
    let at = crate::store::test_run().join("read-once.png");
    let write = |v: u8| image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(64, 36, image::Rgb([v, 20, 20]))).save(&at).unwrap();
    write(200);
    let (_, first) = read_picture(&at, 0.0, false, || crate::decode::wallpaper(&at).map(|i| i.into_rgb8())).unwrap();
    assert_eq!(first.levels.len(), 4);
    ON_SCREEN.store(first.id, Ordering::Relaxed);
    let (_, again) = read_picture(&at, 0.0, false, || crate::decode::wallpaper(&at).map(|i| i.into_rgb8())).unwrap();
    assert!(again.id == first.id && again.levels.is_empty() && again.tones == first.tones);
    // Taken off the screen (another theme): its pixels are needed again.
    ON_SCREEN.store(0, Ordering::Relaxed);
    let (_, back) = read_picture(&at, 0.0, false, || crate::decode::wallpaper(&at).map(|i| i.into_rgb8())).unwrap();
    assert!(back.id != first.id && back.levels.len() == 4);
}
