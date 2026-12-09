//! Readable colours in every theme: WCAG contrast (4.5:1 for words, 3:1 for marks)
//! of what the pages draw, worked out from each theme's palette over its ground.
//! Each test names the colour that was drawn before and what it measured.

use super::*;

/// One theme as it can be on screen: its name, its colours, and what its tiles lie
/// over (the average of its backdrop, and the darkest and brightest parts of it).
pub(super) struct Shown {
    pub name: String,
    pub p: Palette,
    pub grounds: Vec<Color32>,
}

/// A picture's backdrop as `backdrop_of` dims it, for one flat colour of picture.
fn dimmed(c: Color32, p: &Palette) -> Color32 {
    let f = |c: u8, base: u8| (c as f32 * 0.74 + base as f32 * 0.26) as u8;
    Color32::from_rgb(f(c.r(), p.bg.r()), f(c.g(), p.bg.g()), f(c.b(), p.bg.b()))
}

/// Every built-in theme: the written-out ones over their background (and glow),
/// Skyline over its picture, Clear over a black and a white window, and Desktop as
/// a spread of wallpapers picks its colours, over dark, mid and white wallpapers.
pub(super) fn shown() -> Vec<Shown> {
    let mut out = Vec::new();
    for t in &THEMES {
        match t.ground {
            Ground::Colour => out.push(Shown { name: t.name.into(), p: t.palette.unwrap(), grounds: vec![t.palette.unwrap().bg] }),
            Ground::Gradient => {
                let p = t.palette.unwrap();
                let glow = glow(p);
                let (dark, bright) = extremes(&glow).unwrap();
                out.push(Shown { name: t.name.into(), p, grounds: vec![p.bg, average(&glow).unwrap(), dark, bright] });
            }
            Ground::Image(bytes) => {
                let rice = from_picture(image::load_from_memory(bytes).unwrap().to_rgb8());
                let back = rice.backdrop.as_ref().unwrap();
                let (dark, bright) = extremes(back).unwrap();
                out.push(Shown { name: t.name.into(), p: rice.palette, grounds: vec![average(back).unwrap(), dark, bright] });
            }
            Ground::Glass => {
                let p = t.palette.unwrap();
                out.push(Shown { name: t.name.into(), p, grounds: vec![p.bg, over(p.base, Color32::BLACK), over(p.base, Color32::WHITE)] });
            }
            Ground::Wallpaper => {
                let mut palettes = vec![("neutral".to_string(), Palette::neutral())];
                for h in (0..360).step_by(30) {
                    for tint in [0.1, 0.45] {
                        palettes.push((format!("{h}/{tint}"), Palette::build((h as f32, tint), ((h + 150) as f32, 0.8), ((h + 200) as f32, 0.6))));
                        palettes.push((format!("{h}/{tint} one hue"), Palette::build((h as f32, tint), (h as f32, 0.9), ((h + 35) as f32, 0.6))));
                    }
                }
                for (name, p) in palettes {
                    let grounds = [Color32::BLACK, Color32::from_gray(128), Color32::WHITE].map(|c| dimmed(c, &p)).to_vec();
                    out.push(Shown { name: format!("{} {name}", t.name), p, grounds });
                }
            }
        }
    }
    out
}

/// The written-out theme of that name.
pub(super) fn written(name: &str) -> Palette {
    THEMES.iter().find(|t| t.name == name).and_then(|t| t.palette).unwrap()
}

#[test]
fn the_helper_counts_contrast_as_wcag_does() {
    assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
    assert!((contrast(Color32::from_gray(119), Color32::WHITE) - 4.48).abs() < 0.02);
    assert!((contrast(Color32::from_rgb(255, 0, 0), Color32::WHITE) - 4.0).abs() < 0.01);
    assert_eq!(contrast(DARK.bg, DARK.bg), 1.0);
}

#[test]
fn what_is_drawn_on_the_accent_reads_in_every_theme() {
    // Was white, on every theme's accent: the Welcome page's primary button and its
    // tick, the tour's Next.
    for (name, was) in [("Dark", 1.90), ("Ember", 2.34), ("Clear", 1.91)] {
        let white = contrast(Color32::WHITE, written(name).accent);
        assert!((white - was).abs() < 0.06 && white < MARK_CONTRAST, "{name}: white on the accent was {white:.2}:1");
    }
    for s in shown() {
        let ink = s.p.on_accent();
        let got = contrast(ink, s.p.accent);
        eprintln!("{}: on accent {:?} -> {:?} {got:.2}:1 (white was {:.2}:1)", s.name, s.p.accent, ink, contrast(Color32::WHITE, s.p.accent));
        assert!(got >= TEXT_CONTRAST, "{}: {ink:?} on the accent {:?} is {got:.2}:1", s.name, s.p.accent);
    }
    // The background colour wherever it reads, as a lit chip has it.
    for name in ["Dark", "Midnight", "Ember", "Clear"] {
        assert_eq!(written(name).on_accent(), written(name).bg, "{name}");
    }
}

/// The places' own colours, as they were drawn in every theme before.
const PLACES: [(&str, Color32); 4] = [("Spotify", SPOTIFY), ("YouTube", YOUTUBE), ("SoundCloud", SOUNDCLOUD), ("Local", Color32::from_gray(150))];

fn hue_apart(a: Color32, b: Color32) -> f32 {
    let d = (to_hsl(a).0 - to_hsl(b).0).rem_euclid(360.0);
    d.min(360.0 - d)
}

#[test]
fn where_a_song_is_from_reads_on_tiles_rows_and_popups_in_every_theme() {
    // Was the place's own colour whatever the theme: on Light's tiles and rows,
    // 1.57:1 (Spotify) to 3.24:1 (YouTube) as 11 px words, and "Spotify connected"
    // 1.66:1 on its popup.
    let light = written("Light");
    let rows = light.hardest(&[light.bg]);
    for (name, own) in PLACES {
        assert!(contrast(own, rows) < 3.3, "{name} on Light was {:.2}:1", contrast(own, rows));
    }
    assert!(contrast(SPOTIFY, light.bg) < 1.7);
    for s in shown() {
        for (name, own) in PLACES.into_iter().chain([("Catalogue", s.p.accent), ("Release", s.p.accent)]) {
            // (A see-through tile over a bright picture is too light for any colour:
            // that is the tile's to mend, not the colour's.)
            let grounds: Vec<Color32> = s.grounds.iter().copied().filter(|g| contrast(s.p.dim, over(s.p.tile, *g)) >= TEXT_CONTRAST).collect();
            let drawn = s.p.place_colour(name, &grounds);
            // On each surface it is drawn on: tiles, pointed-at rows, popups.
            for ground in &grounds {
                for on in s.p.surfaces(*ground) {
                    assert!(contrast(drawn, on) >= TEXT_CONTRAST - 0.01, "{}: {name} {drawn:?} on {on:?} is {:.2}:1", s.name, contrast(drawn, on));
                }
            }
            if !s.name.starts_with("Desktop ") || s.name == "Desktop neutral" {
                eprintln!("{}: {name} {own:?} {:.2}:1 -> {drawn:?} {:.2}:1 (hardest surface)", s.name, contrast(own, s.p.hardest(&s.grounds[..1])), contrast(drawn, s.p.hardest(&s.grounds[..1])));
            }
            // Still the place's colour: its hue kept, and not washed to grey.
            if name != "Local" {
                assert!(hue_apart(drawn, own) < 8.0, "{}: {name} became {drawn:?}", s.name);
                assert!(to_hsl(drawn).1 > 0.4, "{}: {name} lost its colour: {drawn:?}", s.name);
            }
        }
    }
    // Where they read already they are the places' own: Spotify's green on Dark.
    assert_eq!(DARK.place_colour("Spotify", &[DARK.bg]), SPOTIFY);
    // On Light, deep enough to be ink on paper.
    for (name, own) in PLACES {
        let drawn = light.place_colour(name, &[light.bg]);
        assert!(luminance(drawn) < luminance(own), "{name}");
    }
}

#[test]
fn the_search_cards_edges_and_washes_show_in_every_theme() {
    // Were white at 14 to 28 of 255: 1.00:1 on Light's paper, where white on
    // near-white is nothing.
    let light = written("Light");
    assert!(contrast(over(Color32::from_white_alpha(20), light.hover), light.hover) < 1.05);
    for s in shown() {
        let card = over(s.p.hover, over(s.p.tile, s.grounds[0]));
        // The card's edge, the ring round its picture and its pill are the theme's
        // own edge colour: told from the card in every theme.
        let edge = over(s.p.card_edge(s.grounds[0]), card);
        if !s.name.starts_with("Desktop ") || s.name == "Desktop neutral" {
            eprintln!("{}: card edge {:.2}:1 (white at 20 was {:.2}:1, the edge colour {:.2}:1)", s.name, contrast(edge, card), contrast(over(Color32::from_white_alpha(20), card), card), contrast(over(s.p.border, card), card));
        }
        assert!(contrast(edge, card) >= 1.2, "{}: edge on the card {:.2}:1", s.name, contrast(edge, card));
        // The wash over a pointed-at cover is seen on a placeholder cover, too.
        let blank = if s.p.light() { rgb(hsl(200.0, 0.38, 0.8)) } else { rgb(hsl(200.0, 0.32, 0.26)) };
        let washed = over(s.p.lift(), blank);
        assert!(contrast(washed, blank) >= 1.08, "{}: wash {:.3}:1", s.name, contrast(washed, blank));
        assert_eq!(luminance(washed) < luminance(blank), s.p.light(), "{}", s.name);
    }
    // And the page draws them with those, not with white.
    let views = include_str!("views.rs");
    let hero = &views[views.find("fn hero_card(").unwrap()..views.find("fn top_song_rows(").unwrap()];
    // (One is left: the ring on the round play button, which lies on the accent.)
    assert_eq!(hero.matches("from_white_alpha").count(), 1);
    assert!(!hero.contains("from_rgb(") && hero.contains("theme::place_colour(&h.place)") && hero.contains("theme::card_edge()"));
    let source = &views[views.find("fn source_of(").unwrap()..];
    assert!(source[..400].contains("theme::place_colour(name)"));
}

/// The grounds of a theme its own tiles read over (a see-through tile over a bright
/// picture is the tile's to mend: see `floor_tile`).
fn fair_grounds(s: &Shown) -> Vec<Color32> {
    s.grounds.iter().copied().filter(|g| contrast(s.p.dim, over(s.p.tile, *g)) >= TEXT_CONTRAST).collect()
}

/// The least `c` keeps on any surface of the theme over `grounds`.
fn least_on(p: &Palette, c: Color32, grounds: &[Color32]) -> f32 {
    grounds.iter().flat_map(|g| p.surfaces(*g)).map(|on| contrast(c, on)).fold(f32::MAX, f32::min)
}

#[test]
fn the_quietest_words_are_still_readable_in_every_theme() {
    // Were `dim` at 0.6 to 0.8 of itself ("See all", "Looking for lyrics…", a song
    // that is passed over, the recap's foot): 2.56:1 on Midnight at 0.6.
    let m = written("Midnight");
    let was = over(m.dim.gamma_multiply(0.6), m.bg);
    assert!((contrast(was, m.bg) - 2.56).abs() < 0.05, "{:.2}", contrast(was, m.bg));
    for s in shown() {
        let grounds = fair_grounds(&s);
        for k in [0.6, 0.7, 0.8] {
            let quiet = s.p.quiet(k, &grounds);
            let got = least_on(&s.p, quiet, &grounds);
            let tile = s.p.surfaces(grounds[0])[0];
            if !s.name.starts_with("Desktop ") || s.name == "Desktop neutral" {
                let was = over(s.p.dim.gamma_multiply(k), tile);
                eprintln!("{}: dim at {k} {was:?} {:.2}:1 on its tile -> {quiet:?} {:.2}:1 on its tile, {got:.2}:1 at worst", s.name, contrast(was, tile), contrast(quiet, tile));
            }
            assert!(got >= TEXT_CONTRAST - 0.01, "{}: quiet {k} {quiet:?} is {got:.2}:1", s.name);
            // Quieter than the quiet words, or only as loud as reading takes.
            assert!(got <= TEXT_CONTRAST + 0.1 || contrast(quiet, tile) <= contrast(s.p.dim, tile), "{}: quiet {k} is louder than it need be", s.name);
        }
    }
}

#[test]
fn the_accent_reads_as_words_on_a_pointed_at_row_in_every_theme() {
    // Was 4.00:1 on Light (its accent #C23C1A on a pointed-at row) and 3.96:1 on
    // Desktop with no colour to pick up (#9E6CE5).
    let light = written("Light");
    assert!(contrast(Color32::from_rgb(194, 60, 26), light.hover) < 4.05);
    let neutral = Palette::neutral();
    assert!(contrast(rgb(hsl(265.0, 0.7, 0.66)), over(neutral.hover, over(neutral.tile, neutral.bg))) < 4.1);
    for s in shown() {
        let grounds = fair_grounds(&s);
        let got = least_on(&s.p, s.p.accent, &grounds[..1]);
        if !s.name.starts_with("Desktop ") || s.name == "Desktop neutral" {
            eprintln!("{}: accent {:?} {got:.2}:1 at worst on its tiles, rows and popups", s.name, s.p.accent);
        }
        assert!(got >= TEXT_CONTRAST - 0.01, "{}: the accent {:?} is {got:.2}:1", s.name, s.p.accent);
        // And what is drawn on a disc of it (the listener's initial) reads.
        assert!(contrast(s.p.on_accent(), s.p.accent) >= TEXT_CONTRAST, "{}", s.name);
    }
    // (The initial was grey 24 on the accent: 3.34:1 on Light.)
    assert!(contrast(Color32::from_gray(24), Color32::from_rgb(194, 60, 26)) < 3.4);
    // A wallpaper's accent keeps its hue, only lighter where it was too deep.
    for h in (0..360).step_by(15) {
        let p = Palette::build((h as f32, 0.3), (h as f32, 0.9), (h as f32 + 35.0, 0.6));
        assert!(hue_apart(p.accent, rgb(hsl(h as f32, 0.9, 0.66))) < 3.0, "hue {h} became {:?}", p.accent);
        assert!(luminance(p.accent) >= luminance(rgb(hsl(h as f32, 0.9, 0.66))) - 0.001);
    }
    // One that read already is as it was.
    assert_eq!(Palette::build((30.0, 0.3), (40.0, 0.8), (200.0, 0.6)).accent, rgb(hsl(40.0, 0.8, 0.66)));
}

#[test]
fn colours_with_a_meaning_stand_out_in_every_theme() {
    // Were the same in every theme: on Light the cost dots 2.08:1 and 2.67:1 (marks),
    // the crown 1.44:1 (a mark), and "FIXED" 1.73:1 (words).
    let light = written("Light");
    let paper = over(light.tile, light.bg);
    for (name, c, was) in [("high", COST_HIGH, 2.67), ("medium", COST_MEDIUM, 2.08), ("crown", GOLD, 1.6), ("fixed", FIXED, 1.9)] {
        assert!(contrast(c, paper) < was + 0.25, "{name} on Light was {:.2}:1", contrast(c, paper));
    }
    for s in shown() {
        let grounds = fair_grounds(&s);
        for (name, c, least) in [("high use", COST_HIGH, MARK_CONTRAST), ("medium use", COST_MEDIUM, MARK_CONTRAST), ("crown", GOLD, MARK_CONTRAST), ("Fixed", FIXED, TEXT_CONTRAST)] {
            let drawn = s.p.reads(c, &grounds, least);
            let got = least_on(&s.p, drawn, &grounds);
            if !s.name.starts_with("Desktop ") || s.name == "Desktop neutral" {
                eprintln!("{}: {name} {c:?} {:.2}:1 -> {drawn:?} {got:.2}:1 at worst", s.name, least_on(&s.p, c, &grounds));
            }
            assert!(got >= least - 0.01, "{}: {name} {drawn:?} is {got:.2}:1", s.name);
            assert!(hue_apart(drawn, c) < 8.0 && to_hsl(drawn).1 > 0.35, "{}: {name} became {drawn:?}", s.name);
        }
    }
    // On the dark themes they read already and are as they were.
    for name in ["Dark", "Midnight", "Ember"] {
        let p = written(name);
        for c in [COST_HIGH, COST_MEDIUM, GOLD] {
            assert_eq!(p.reads(c, &[p.bg], MARK_CONTRAST), c, "{name}");
        }
        assert_eq!(p.reads(FIXED, &[p.bg], TEXT_CONTRAST), FIXED, "{name}");
    }
}

#[test]
fn the_pages_draw_those_through_the_theme() {
    // The places that drew them as fixed colours take them from the theme now.
    let (views, stats, recap, settings) = (include_str!("views.rs"), include_str!("stats.rs"), include_str!("recap.rs"), include_str!("settings.rs"));
    assert!(stats.contains("{ p.accent } else { theme::quiet(0.6) }"));
    assert_eq!(views.matches("theme::quiet(0.7)").count(), 3);
    assert!(views.contains("theme::quiet(0.6), \"Download this song as a file\""));
    assert!(recap.contains("theme::quiet(0.8)") && recap.contains("theme::mark(theme::GOLD)"));
    assert!(settings.contains("theme::mark(theme::COST_HIGH)") && settings.contains("theme::mark(theme::COST_MEDIUM)"));
    assert!(views.contains("\"Fixed\" => theme::ink(theme::FIXED)"));
    let avatar = &views[views.find("fn avatar(").unwrap()..];
    assert!(avatar[..600].contains("p.on_accent()") && !avatar[..600].contains("from_gray"));
}
