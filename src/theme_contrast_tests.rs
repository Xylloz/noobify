//! Readable colours in every theme: WCAG contrast (4.5:1 for words, 3:1 for marks)
//! of what the pages draw, worked out from each theme's palette over its ground.
//! Each test names the colour that was drawn before and what it measured.

use super::*;

/// One theme as it can be on screen: its name, its colours, and what its tiles lie
/// over: first what stands for it all (the background, or the average of its
/// picture: `behind_tiles`), then the darkest and brightest parts of it.
pub(super) struct Shown {
    pub name: String,
    pub p: Palette,
    pub grounds: Vec<Color32>,
}

impl Shown {
    /// The theme as the pages draw on it now (see `pal_now`): its tile as solid as
    /// it is over these grounds, and what stands for what is behind it.
    pub fn now(&self) -> (Palette, [Color32; 1]) {
        (Palette { tile: self.p.floor_tile(&self.grounds), ..self.p }, [self.grounds[0]])
    }

    /// Whether to print this one's figures (one Desktop stands for the spread).
    pub fn told(&self) -> bool {
        !self.name.starts_with("Desktop ") || self.name.starts_with("Desktop neutral")
    }
}

/// A picture's backdrop as `backdrop_of` dims it, for one flat colour of picture.
fn dimmed(c: Color32, p: &Palette) -> Color32 {
    let f = |c: u8, base: u8| (c as f32 * 0.74 + base as f32 * 0.26) as u8;
    Color32::from_rgb(f(c.r(), p.bg.r()), f(c.g(), p.bg.g()), f(c.b(), p.bg.b()))
}

/// Every built-in theme: the written-out ones over their background or glow,
/// Skyline over its picture, Clear over its stand-in and a black and a white window,
/// and Desktop as a spread of wallpapers picks its colours, each over a black, a mid
/// and a white wallpaper.
pub(super) fn shown() -> Vec<Shown> {
    let mut out = Vec::new();
    for t in &THEMES {
        match t.ground {
            Ground::Colour => out.push(Shown { name: t.name.into(), p: t.palette.unwrap(), grounds: vec![t.palette.unwrap().bg] }),
            Ground::Gradient => {
                let p = t.palette.unwrap();
                let glow = glow(p);
                let (dark, bright) = extremes(&glow).unwrap();
                out.push(Shown { name: t.name.into(), p, grounds: vec![average(&glow).unwrap(), dark, bright] });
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
                    for (paper, c) in [("black", Color32::BLACK), ("mid", Color32::from_gray(128)), ("white", Color32::WHITE)] {
                        out.push(Shown { name: format!("{} {name} over a {paper} wallpaper", t.name), p, grounds: vec![dimmed(c, &p)] });
                    }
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
        if s.told() {
            eprintln!("{}: on accent {:?} -> {:?} {got:.2}:1 (white was {:.2}:1)", s.name, s.p.accent, ink, contrast(Color32::WHITE, s.p.accent));
        }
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
        let (p, plain) = s.now();
        for (name, own) in PLACES.into_iter().chain([("Catalogue", p.accent), ("Release", p.accent)]) {
            let drawn = p.place_colour(name, &plain);
            // On each surface it is drawn on: tiles, pointed-at rows, popups.
            let got = least_on(&p, drawn, &plain);
            assert!(got >= TEXT_CONTRAST - 0.01, "{}: {name} {drawn:?} is {got:.2}:1", s.name);
            if s.told() {
                eprintln!("{}: {name} {own:?} {:.2}:1 -> {drawn:?} {got:.2}:1 at worst", s.name, least_on(&p, own, &plain));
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
        let (p, plain) = s.now();
        let card = p.surfaces(plain[0])[1];
        // The card's edge, the ring round its picture and its pill are the theme's
        // own edge colour: told from the card in every theme.
        let edge = over(p.card_edge(plain[0]), card);
        if s.told() {
            eprintln!("{}: card edge {:.2}:1 (white at 20 was {:.2}:1, the edge colour {:.2}:1)", s.name, contrast(edge, card), contrast(over(Color32::from_white_alpha(20), card), card), contrast(over(p.border, card), card));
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
        let (p, plain) = s.now();
        for k in [0.6, 0.7, 0.8] {
            let quiet = p.quiet(k, &plain);
            let got = least_on(&p, quiet, &plain);
            let tile = p.surfaces(plain[0])[0];
            if s.told() {
                let was = over(p.dim.gamma_multiply(k), tile);
                eprintln!("{}: dim at {k} {was:?} {:.2}:1 on its tile -> {quiet:?} {:.2}:1 on its tile, {got:.2}:1 at worst", s.name, contrast(was, tile), contrast(quiet, tile));
            }
            assert!(got >= TEXT_CONTRAST - 0.01, "{}: quiet {k} {quiet:?} is {got:.2}:1", s.name);
            // Quieter than the quiet words, or only as loud as reading takes.
            assert!(got <= TEXT_CONTRAST + 0.1 || contrast(quiet, tile) <= contrast(p.dim, tile), "{}: quiet {k} is louder than it need be", s.name);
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
        let (p, plain) = s.now();
        let got = least_on(&p, p.accent, &plain);
        if s.told() {
            eprintln!("{}: accent {:?} {got:.2}:1 at worst on its tiles, rows and popups", s.name, p.accent);
        }
        // On a tile and in a popup, always. On a pointed-at row too, in every theme
        // over its own ground and over a dark wallpaper; over a mid or a bright
        // wallpaper the row is lighter than the tile under it (which `floor_tile`
        // keeps readable), and the accent on it is kept a mark that stands out:
        // a row as readable as the tile there would take a tile with nothing
        // showing through it at all.
        let [tile, row, popup, popup_row] = p.surfaces(plain[0]);
        for on in [tile, popup, popup_row] {
            assert!(contrast(p.accent, on) >= TEXT_CONTRAST - 0.01, "{}: the accent on {on:?} is {:.2}:1", s.name, contrast(p.accent, on));
        }
        let bright = s.name.contains("mid wallpaper") || s.name.contains("white wallpaper");
        let least = if bright { MARK_CONTRAST } else { TEXT_CONTRAST - 0.01 };
        assert!(contrast(p.accent, row) >= least, "{}: the accent on a pointed-at row is {:.2}:1", s.name, contrast(p.accent, row));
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
        let (p, plain) = s.now();
        for (name, c, least) in [("high use", COST_HIGH, MARK_CONTRAST), ("medium use", COST_MEDIUM, MARK_CONTRAST), ("crown", GOLD, MARK_CONTRAST), ("Fixed", FIXED, TEXT_CONTRAST)] {
            let drawn = p.reads(c, &plain, least);
            let got = least_on(&p, drawn, &plain);
            if s.told() {
                eprintln!("{}: {name} {c:?} {:.2}:1 -> {drawn:?} {got:.2}:1 at worst", s.name, least_on(&p, c, &plain));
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
    assert_eq!(views.matches("theme::quiet(0.7)").count(), 5);
    // (Every line under Now Playing's title that says how the lyrics stand: none of
    // them is `dim` faded by hand any more.)
    let lyrics = &views[views.find("Looking for lyrics").unwrap()..views.find("Open on SoundCloud").unwrap()];
    assert_eq!(lyrics.matches("theme::quiet(0.7)").count(), 4);
    assert!(!lyrics.contains("dim.gamma_multiply"));
    assert!(views.contains("theme::quiet(0.6), \"Download this song as a file\""));
    // (A recap's foot, its picture's too, is the poster's `footer_mark`: words in the
    // poster's inks, held 4.5:1 on the card's own background, see `poster::inks`.)
    let poster = include_str!("poster.rs");
    assert!(recap.contains("crate::poster::footer_mark(ui, foot, &what)") && recap.contains("theme::mark(theme::GOLD)"));
    assert!(poster.contains("crate::views::text_in(ui, room, what, 11.0, inks()[1]);"));
    assert!(!recap.contains("dim.gamma_multiply(0.8)"));
    assert!(settings.contains("theme::mark(theme::COST_HIGH)") && settings.contains("theme::mark(theme::COST_MEDIUM)"));
    assert!(views.contains("\"Fixed\" => theme::ink(theme::FIXED)"));
    let avatar = &views[views.find("fn avatar(").unwrap()..];
    assert!(avatar[..600].contains("p.on_accent()") && !avatar[..600].contains("from_gray"));
}

/// The words a tile carries: its text, its quiet text and its accent.
fn tile_inks(p: &Palette) -> [(&'static str, Color32); 3] {
    [("text", p.text), ("dim", p.dim), ("accent", p.accent)]
}

#[test]
fn see_through_tiles_are_as_solid_as_their_words_need_over_a_bright_ground() {
    // Were as see-through over anything: over a white wallpaper Desktop's quiet words
    // were 2.11:1; over a white window Clear's (at 120 of 255) 3.17:1 and its accent
    // 2.67:1; over Skyline's lamps its quiet words 3.92:1.
    let neutral = Palette::neutral();
    let white = dimmed(Color32::WHITE, &neutral);
    assert!((contrast(neutral.dim, over(neutral.tile, white)) - 2.11).abs() < 0.08, "{:.2}", contrast(neutral.dim, over(neutral.tile, white)));
    let clear = written("Clear");
    let was = over(rgba([12, 14, 20], 120), over(clear.base, Color32::WHITE));
    assert!((contrast(clear.dim, was) - 3.17).abs() < 0.08 && (contrast(clear.accent, was) - 2.67).abs() < 0.08, "{:.2} {:.2}", contrast(clear.dim, was), contrast(clear.accent, was));
    for s in shown() {
        let tile = s.p.floor_tile(&s.grounds);
        let mut worst = (f32::MAX, f32::MAX);
        for ground in &s.grounds {
            for (name, c) in tile_inks(&s.p) {
                let (was, got) = (contrast(c, over(s.p.tile, *ground)), contrast(c, over(tile, *ground)));
                worst = (worst.0.min(was), worst.1.min(got));
                assert!(got >= TEXT_CONTRAST - 0.01, "{}: {name} on a tile over {ground:?} is {got:.2}:1", s.name);
            }
        }
        if s.told() {
            eprintln!("{}: tile {} of 255 -> {} over its brightest ground; worst word {:.2}:1 -> {:.2}:1", s.name, s.p.tile.a(), tile.a(), worst.0, worst.1);
        }
        // The same tile, only less see-through, and by no more than it takes.
        let ([r, g, b, _], [tr, tg, tb, _]) = (tile.to_srgba_unmultiplied(), s.p.tile.to_srgba_unmultiplied());
        assert!([r.abs_diff(tr), g.abs_diff(tg), b.abs_diff(tb)].iter().all(|d| *d <= 2), "{}: {tile:?}", s.name);
        assert!(tile.a() >= s.p.tile.a(), "{}", s.name);
        if tile.a() > s.p.tile.a() {
            let less = over(Color32::from_rgba_unmultiplied(r, g, b, tile.a() - 1), *s.grounds.last().unwrap());
            assert!(tile_inks(&s.p).iter().any(|(_, c)| contrast(*c, less) < TEXT_CONTRAST), "{}: {} would do", s.name, tile.a() - 1);
        }
    }
}

#[test]
fn over_a_dark_ground_every_tile_is_as_it_was() {
    for s in shown() {
        // The written-out themes over their own grounds; a wallpaper's over a dark
        // wallpaper; Clear over a dark window.
        let dark: Vec<Color32> = match s.name.split(' ').next().unwrap() {
            "Desktop" => vec![dimmed(Color32::BLACK, &s.p), dimmed(Color32::from_gray(48), &s.p), dimmed(Color32::from_rgb(16, 32, 72), &s.p)],
            "Skyline" => s.grounds[..2].to_vec(),
            "Clear" => continue,
            _ => s.grounds.clone(),
        };
        assert_eq!(s.p.floor_tile(&dark), s.p.tile, "{}", s.name);
    }
    // Clear's tile is its own floor over any window (its tint is set to it), so
    // it is one tile whatever is behind: nothing to work out, nothing to change.
    let clear = written("Clear");
    let any = [over(clear.base, Color32::BLACK), over(clear.base, Color32::WHITE)];
    assert_eq!(clear.floor_tile(&any), clear.tile);
    let thinner = Palette { tile: rgba([12, 14, 20], CLEAR_TILE_TINT - 6), ..clear };
    assert_ne!(thinner.floor_tile(&any), thinner.tile, "Clear's tile is no more solid than its words need");
    // With nothing noted behind the tiles, the fill now is the theme's tile.
    lit_tiles(0.0);
    for name in ["Dark", "Midnight", "Light", "Ember", "Clear"] {
        assert_eq!(tile_fill(&written(name)), written(name).tile, "{name}");
    }
}

#[test]
fn the_edges_of_controls_stand_out_in_every_theme() {
    // Were the theme's edge colour, as faint as the lines between things: 1.19:1
    // on Midnight, where a text box or an empty tick box had no edge to speak of.
    let m = written("Midnight");
    assert!(contrast(m.border, m.bg) < 1.25, "{:.2}", contrast(m.border, m.bg));
    for s in shown() {
        let (p, plain) = s.now();
        let edge = p.control_edge(&plain);
        let got = least_on(&p, edge, &plain);
        if s.told() {
            let tile = p.surfaces(plain[0])[0];
            eprintln!("{}: control edge {:?} {:.2}:1 -> {edge:?} {got:.2}:1 at worst", s.name, over(p.border, tile), least_on(&p, over(p.border, tile), &plain));
        }
        assert!(got >= MARK_CONTRAST - 0.01, "{}: a control's edge {edge:?} is {got:.2}:1", s.name);
    }
    // The tiles' own edges and the lines between things are the theme's, untouched.
    assert_eq!(written("Midnight").border, Color32::from_rgb(24, 24, 28));
    let (views, welcome) = (include_str!("views.rs"), include_str!("welcome.rs"));
    assert_eq!(views.matches("inactive.bg_stroke = Stroke::new(1.0, theme::control_edge())").count(), 4);
    assert!(!views.contains("inactive.bg_stroke = Stroke::new(1.0, p.border)"));
    assert!(welcome.contains("rect_stroke(boxed, 6.0, Stroke::new(1.0, theme::control_edge())"));
}

#[test]
fn placeholders_and_words_on_an_accent_fill_read_in_every_theme() {
    // Were the text colour faded by egui's own measure in an empty text box (4.10:1
    // on Light), and the text colour on the accent at half strength for selected
    // words and a pressed button (3.56:1 on Skyline, 4.39:1 on Dark).
    let dark = written("Dark");
    let was = contrast(dark.text, over(dark.accent.gamma_multiply(0.5), dark.hardest(&[dark.bg])));
    assert!(was < TEXT_CONTRAST, "{was:.2}");
    for s in shown() {
        let (p, plain) = s.now();
        let v = visuals(p, &plain);
        assert_eq!(v.extreme_bg_color, p.field());
        // The placeholder, on the box's fill wherever the box lies.
        let hint = v.weak_text_color.unwrap();
        // (A text box is filled as `field`, or as a pointed-at row is, on a tile or in a popup.)
        let [tile, _, popup, _] = p.surfaces(plain[0]);
        let fields: Vec<Color32> = [tile, popup].into_iter().flat_map(|on| [over(p.field(), on), over(p.hover, on)]).collect();
        let got = fields.iter().map(|f| contrast(hint, *f)).fold(f32::MAX, f32::min);
        let old = over(p.text.gamma_multiply(v.weak_text_alpha), fields[0]);
        assert!(got >= TEXT_CONTRAST - 0.01, "{}: a placeholder {hint:?} is {got:.2}:1", s.name);
        // Selected words and a pressed button: the text colour on the accent's fill.
        let mut worst = (f32::MAX, f32::MAX);
        for (fill, k) in [(v.selection.bg_fill, 0.55), (v.widgets.active.bg_fill, 0.5), (v.widgets.active.weak_bg_fill, 0.4)] {
            for on in p.surfaces(plain[0]).into_iter().chain(fields.iter().copied()) {
                let (was, got) = (contrast(p.text, over(p.accent.gamma_multiply(k), on)), contrast(p.text, over(fill, on)));
                worst = (worst.0.min(was), worst.1.min(got));
                assert!(got >= TEXT_CONTRAST - 0.01, "{}: text on the accent at {k} over {on:?} is {got:.2}:1", s.name);
            }
            // Still the accent and still a fill that shows, never stronger than it was
            // (a yellow as bright as the text over it is left a tenth of itself).
            assert!(fill.a() >= 20 && fill.a() as f32 <= 255.0 * k + 1.0, "{}: {fill:?}", s.name);
            if s.told() {
                assert!(contrast(over(fill, tile), tile) >= 1.15, "{}: {fill:?} on a tile does not show", s.name);
            }
        }
        if s.told() {
            eprintln!("{}: placeholder {old:?} {:.2}:1 -> {hint:?} {got:.2}:1; text on accent fills {:.2}:1 -> {:.2}:1 (selection {} of 255, was 140)", s.name, contrast(old, fields[0]), worst.0, worst.1, v.selection.bg_fill.a());
        }
    }
    // Where it read already the fill is as it was.
    let ember = written("Ember");
    assert_eq!(visuals(ember, &[ember.bg]).widgets.hovered.bg_fill, ember.accent.gamma_multiply(0.35));
}

#[test]
fn a_cards_round_play_button_has_its_triangle_in_the_themes_ink() {
    // Was near-black (grey 12 and 14) on the accent whatever the theme: 3.26:1 on
    // Light's deep accent, where the bottom bar's own play button, drawn in the
    // background colour, read.
    let light = written("Light");
    let old = contrast(Color32::from_gray(12), light.accent);
    eprintln!("Light: grey 12 on the accent {old:.2}:1 -> {:?} {:.2}:1", light.on_accent(), contrast(light.on_accent(), light.accent));
    assert!(old < 3.4, "{old:.2}");
    for s in shown() {
        let p = s.p;
        // (The button's fill is the accent, or all but: 0.92 of it over the cover.)
        for under in [Color32::BLACK, Color32::WHITE] {
            let fill = over(p.accent.gamma_multiply(0.92), under);
            assert!(contrast(p.on_accent(), fill) >= MARK_CONTRAST, "{}: the triangle on {fill:?} is {:.2}:1", s.name, contrast(p.on_accent(), fill));
        }
        assert!(contrast(p.on_accent(), p.accent) >= TEXT_CONTRAST, "{}", s.name);
    }
    let views = include_str!("views.rs");
    assert_eq!(views.matches("convex_polygon(tip.to_vec(), p.on_accent(),").count(), 2);
    assert!(!views.contains("convex_polygon(tip.to_vec(), Color32::from_gray"));
}
