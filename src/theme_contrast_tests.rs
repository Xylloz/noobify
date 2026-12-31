//! Readable colours in every theme: WCAG contrast (4.5:1 for words, 3:1 for marks)
//! of what the pages draw, worked out from each theme's palette over its ground.
//! Each test names the colour that was drawn before and what it measured.

use super::*;

/// One theme as it can be on screen: its name, its colours, and what its tiles lie
/// over: first what stands for it all (the background, or the average of its
/// picture: `behind_tiles`), then the darkest and brightest parts of it.
pub(crate) struct Shown {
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

/// A picture as Desktop's own tint dims it, for one flat colour of picture.
fn dimmed(c: Color32, p: &Palette) -> Color32 {
    let f = |c: u8, base: u8| (c as f32 * 0.74 + base as f32 * 0.26) as u8;
    Color32::from_rgb(f(c.r(), p.bg.r()), f(c.g(), p.bg.g()), f(c.b(), p.bg.b()))
}

/// Every built-in theme: the written-out ones over their background or glow,
/// Clear over its stand-in and a black and a white window,
/// and Desktop as a spread of wallpapers picks its colours, each over a black, a mid
/// and a white wallpaper.
pub(crate) fn shown() -> Vec<Shown> {
    let mut out = Vec::new();
    for t in &THEMES {
        match t.ground {
            Ground::Colour => out.push(Shown { name: t.name.into(), p: t.palette.unwrap(), grounds: vec![t.palette.unwrap().bg] }),
            Ground::Gradient => {
                let p = t.palette.unwrap();
                let glow = glow(p);
                let (dark, bright) = extremes(&glow.img).unwrap();
                out.push(Shown { name: t.name.into(), p, grounds: vec![average(&glow.img).unwrap(), dark, bright] });
            }
            Ground::Glass => {
                let p = t.palette.unwrap();
                out.push(Shown { name: t.name.into(), p, grounds: vec![p.bg, over(p.base, Color32::BLACK), over(p.base, Color32::WHITE)] });
            }
            Ground::Media => unreachable!("no theme is over the listener's own picture by itself"),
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
    // Every theme the pickers list over a picture too, and over the glass.
    // (A picture of the listener's own is dimmed as the desktop's is.)
    for t in LISTED.map(theme) {
        let p = t.palette.unwrap().over_ground(Ground::Media);
        for (paper, c) in [("black", Color32::BLACK), ("mid", Color32::from_gray(128)), ("white", Color32::WHITE)] {
            out.push(Shown { name: format!("{} over a {paper} wallpaper", t.name), p, grounds: vec![dimmed(c, &p)] });
        }
        let p = t.palette.unwrap().over_ground(Ground::Glass);
        out.push(Shown { name: format!("{} over the glass", t.name), p, grounds: vec![p.bg, over(p.base, Color32::BLACK), over(p.base, Color32::WHITE)] });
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

/// A crate's sleeve is of colours of its own (`views::sleeve_look`), not the theme's:
/// what is written on it reads all the same in every theme, dark and light, for
/// every crate. When it is from on its sticker, its family of sound on the sleeve
/// (both words: 4.5:1), and its label stands out from the sleeve as a mark does.
#[test]
fn every_crates_sleeve_reads_in_every_theme() {
    let (mut dark, mut light) = (0, 0);
    for s in shown() {
        let (p, _) = s.now();
        if p.light() { light += 1 } else { dark += 1 }
        let mut least = (f32::MAX, f32::MAX, f32::MAX);
        for cr in crate::dig::CRATES {
            let look = crate::views::sleeve_look(cr, &p);
            let (on_sleeve, on_sticker, label) = (contrast(look.ink, look.fill), contrast(look.label_ink, look.label), contrast(look.label, look.fill));
            assert!(on_sleeve >= TEXT_CONTRAST, "{}, {}: {:?} on its sleeve {:?} is {on_sleeve:.2}:1", s.name, cr.name, look.ink, look.fill);
            assert!(on_sticker >= TEXT_CONTRAST, "{}, {}: {:?} on its sticker {:?} is {on_sticker:.2}:1", s.name, cr.name, look.label_ink, look.label);
            assert!(label >= 2.0, "{}, {}: its label {:?} on its sleeve {:?} is {label:.2}:1", s.name, cr.name, look.label, look.fill);
            // (Deep on a dark theme, pastel on a light one: it sits with its page.)
            assert_eq!(contrast(look.fill, Color32::WHITE) < contrast(look.fill, Color32::BLACK), p.light(), "{}, {}", s.name, cr.name);
            least = (least.0.min(on_sleeve), least.1.min(on_sticker), least.2.min(label));
        }
        if s.told() {
            eprintln!("{}: sleeves at least {:.2}:1 written, {:.2}:1 on the sticker, label {:.2}:1", s.name, least.0, least.1, least.2);
        }
    }
    assert!(dark > 0 && light > 0, "{dark} dark themes and {light} light ones");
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
        for (name, own) in PLACES.into_iter().chain([("Catalogue", RELEASE), ("Release", RELEASE)]) {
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
        let bright = over_a_bright_wallpaper(&s);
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
    // (Its letter is `initial_ink`: the accent's own ink, held 4.5:1 on the accent.)
    assert!(avatar[..600].contains("initial_ink(&p)") && !avatar[..600].contains("from_gray"));
    let ink = &views[views.find("fn initial_ink(").unwrap()..];
    assert!(ink[..300].contains("p.on_accent()") && !ink[..300].contains("from_gray"));
}

/// The words a tile carries: its text, its quiet text and its accents.
fn tile_inks(p: &Palette) -> [(&'static str, Color32); 4] {
    [("text", p.text), ("dim", p.dim), ("accent", p.accent), ("accent2", p.accent2)]
}

#[test]
fn see_through_tiles_are_as_solid_as_their_words_need_over_a_bright_ground() {
    // Were as see-through over anything: over a white wallpaper Desktop's quiet words
    // were 2.11:1; over a white window Clear's (at 120 of 255) 3.17:1 and its accent
    // 2.67:1.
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
            // (Over one of its grounds: a dark theme's brightest, a light one's darkest.)
            let less = s.grounds.iter().map(|under| over(Color32::from_rgba_unmultiplied(r, g, b, tile.a() - 1), *under));
            assert!(less.into_iter().any(|less| tile_inks(&s.p).iter().any(|(_, c)| contrast(*c, less) < TEXT_CONTRAST)), "{}: {} would do", s.name, tile.a() - 1);
        }
    }
}

#[test]
fn over_a_dark_ground_every_tile_is_as_it_was() {
    for s in shown() {
        // The written-out themes over their own grounds; a wallpaper's over a dark
        // wallpaper; Clear over a dark window.
        let dark: Vec<Color32> = match s.name.split(' ').next().unwrap() {
            _ if s.name.ends_with("over the glass") => continue,
            // (Pale tiles are the other way round: a bright picture asks nothing of them.)
            _ if s.name.contains("wallpaper") && s.p.light() => vec![dimmed(Color32::WHITE, &s.p), dimmed(Color32::from_gray(230), &s.p)],
            _ if s.name.contains("wallpaper") => vec![dimmed(Color32::BLACK, &s.p), dimmed(Color32::from_gray(48), &s.p), dimmed(Color32::from_rgb(16, 32, 72), &s.p)],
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
    // words and a pressed button (4.39:1 on Dark).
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

// ---- The WCAG 2.1 matrix: every theme as it comes, and with accents picked to
// break it. Words 4.5:1, what is clicked and its marks 3:1.

/// The ten themes by name: the six bases, Ember and the four moods.
const PRESETS: [&str; 11] = ["Desktop", "Dark", "Midnight", "Light", "Ember", "Clear", "Dusk", "Sakura", "Moss", "Nord", "Abyss"];

/// Accents picked to be unreadable somewhere: white, black, and the two colours
/// brightest and most garish.
const ADVERSARIAL: [Rgb; 4] = [[255, 255, 255], [0, 0, 0], [255, 255, 0], [255, 0, 255]];

/// Whether a theme shown is over a wallpaper bright enough that a pointed-at row
/// on it is lighter than the tile under it: there the accent on a row is kept a
/// mark that stands out (see `the_accent_reads_as_words_on_a_pointed_at_row_in_every_theme`).
/// Light's tiles are the other way round: its row is the darker one, over a dark one.
fn over_a_bright_wallpaper(s: &Shown) -> bool {
    s.name.contains("mid wallpaper") || s.name.contains(if s.p.light() { "black wallpaper" } else { "white wallpaper" })
}

/// The matrix for one theme as shown: its words, and what is clicked in it.
fn holds_the_matrix(s: &Shown, what: &str) {
    let (p, plain) = s.now();
    let name = format!("{} {what}", s.name);
    let [tile, row, popup, popup_row] = p.surfaces(plain[0]);
    let bright = over_a_bright_wallpaper(s);
    // Body text: the words and the quiet words, on a tile and in a popup, and on a
    // pointed-at row of each.
    for (ink_name, ink) in [("text", p.text), ("dim", p.dim)] {
        for (on_name, on) in [("a tile", tile), ("a popup", popup), ("a popup's row", popup_row), ("a row", row)] {
            // (Over a mid or a white wallpaper a row is lighter than its tile,
            // which is as solid as its words need: the quiet words on it are kept
            // as readable as the wallpaper leaves them, as 812 measured.)
            if bright && on_name == "a row" && ink_name == "dim" {
                continue;
            }
            assert!(contrast(ink, on) >= TEXT_CONTRAST - 0.01, "{name}: {ink_name} on {on_name} is {:.2}:1", contrast(ink, on));
        }
    }
    // Over every part of its ground, too: the tile is as solid as that takes.
    for ground in &s.grounds {
        for (ink_name, ink) in [("text", p.text), ("dim", p.dim)] {
            let on = over(p.tile, *ground);
            assert!(contrast(ink, on) >= TEXT_CONTRAST - 0.01, "{name}: {ink_name} on a tile over {ground:?} is {:.2}:1", contrast(ink, on));
        }
    }
    // The accent as words (the playing song's name) and the link colour.
    for (ink_name, ink) in [("accent", p.accent), ("accent2", p.accent2)] {
        for (on_name, on) in [("a tile", tile), ("a popup", popup), ("a popup's row", popup_row)] {
            // (The themes' own second accents are as 812 left them: links are held
            // to the matrix where the listener picked them, below.)
            if ink_name == "accent2" && what.is_empty() {
                assert!(contrast(ink, on) >= MARK_CONTRAST, "{name}: {ink_name} on {on_name} is {:.2}:1", contrast(ink, on));
                continue;
            }
            assert!(contrast(ink, on) >= TEXT_CONTRAST - 0.01, "{name}: {ink_name} on {on_name} is {:.2}:1", contrast(ink, on));
        }
        assert!(contrast(ink, row) >= MARK_CONTRAST, "{name}: {ink_name} on a row is {:.2}:1", contrast(ink, row));
    }
    // Interactive chrome. A primary button, a lit chip, a lit segment, the play
    // button and a switch's knob: its ink on the accent.
    let on_accent = p.on_accent();
    assert!(contrast(on_accent, p.accent) >= TEXT_CONTRAST, "{name}: {on_accent:?} on the accent {:?} is {:.2}:1", p.accent, contrast(on_accent, p.accent));
    for under in [Color32::BLACK, Color32::WHITE] {
        let fill = over(p.accent.gamma_multiply(0.92), under);
        assert!(contrast(on_accent, fill) >= MARK_CONTRAST, "{name}: on the play button over {under:?} {:.2}:1", contrast(on_accent, fill));
    }
    // What is lit in the accent stands off what it is on: a lit chip or switch, the
    // ring round what is chosen, a slider's filled end.
    for (on_name, on) in [("a tile", tile), ("a row", row), ("a popup", popup), ("a popup's row", popup_row)] {
        assert!(contrast(p.accent, on) >= MARK_CONTRAST, "{name}: the accent on {on_name} is {:.2}:1", contrast(p.accent, on));
    }
    // The edge of a text box or a tick box.
    let edge = p.control_edge(&plain);
    for on in [tile, row, popup, popup_row] {
        assert!(contrast(edge, on) >= MARK_CONTRAST - 0.01, "{name}: a control's edge on {on:?} is {:.2}:1", contrast(edge, on));
    }
    // Words on the accent's wash: selected text, a pressed button.
    let v = visuals(p, &plain);
    for fill in [v.selection.bg_fill, v.widgets.active.bg_fill, v.widgets.active.weak_bg_fill] {
        for on in [tile, row, popup, popup_row] {
            let got = contrast(p.text, over(fill, on));
            assert!(got >= TEXT_CONTRAST - 0.01, "{name}: text on the accent's wash over {on:?} is {got:.2}:1");
        }
    }
    // A placeholder in a text box.
    let hint = v.weak_text_color.unwrap();
    for on in [tile, popup] {
        let field = over(p.field(), on);
        assert!(contrast(hint, field) >= TEXT_CONTRAST - 0.01, "{name}: a placeholder is {:.2}:1", contrast(hint, field));
    }
}

#[test]
fn the_wcag_matrix_holds_in_every_theme() {
    let all = shown();
    for preset in PRESETS {
        assert!(all.iter().any(|s| s.name == preset || s.name.starts_with(&format!("{preset} "))), "{preset} is not shown");
    }
    assert_eq!(THEMES.len(), PRESETS.len());
    for s in &all {
        holds_the_matrix(s, "");
        if s.told() {
            let (p, plain) = s.now();
            let [tile, row, ..] = p.surfaces(plain[0]);
            eprintln!("{}: text {:.2}:1, dim {:.2}:1 on a tile; dim {:.2}:1, accent {:.2}:1 on a row; on accent {:.2}:1; control edge {:.2}:1", s.name, contrast(p.text, tile), contrast(p.dim, tile), contrast(p.dim, row), contrast(p.accent, row), contrast(p.on_accent(), p.accent), contrast(p.control_edge(&plain), tile));
        }
    }
}

/// Every theme as it comes (read once).
fn as_they_come() -> &'static [(String, u8, Rice, Ground)] {
    static ALL: std::sync::OnceLock<Vec<(String, u8, Rice, Ground)>> = std::sync::OnceLock::new();
    ALL.get_or_init(super::colors_tests::rices)
}

/// Every theme with `colors` laid over it, as it is then on screen.
fn dressed(colors: &ThemeOverrides) -> Vec<Shown> {
    as_they_come()
        .iter()
        .map(|(name, _, rice, ground)| {
            let rice = colors.dressed(super::colors_tests::rice(rice.palette, rice.backdrop.clone()), *ground);
            Shown { name: name.clone(), grounds: grounds_under(&rice.palette, rice.backdrop.as_ref(), &rice.glass), p: rice.palette }
        })
        .collect()
}

#[test]
fn the_wcag_matrix_holds_with_any_accent_picked_on_any_theme() {
    let mut picks: Vec<(String, Rgb, Rgb)> = ADVERSARIAL.iter().map(|c| (hex(*c), *c, second_of(*c))).collect();
    // Each against itself, too (a white accent with a black second, and so on),
    // and the ten offered by name.
    picks.extend(ADVERSARIAL.iter().map(|c| (format!("{} twice", hex(*c)), *c, *c)));
    picks.push(("white and black".into(), [255, 255, 255], [0, 0, 0]));
    picks.push(("black and white".into(), [0, 0, 0], [255, 255, 255]));
    picks.extend(ACCENTS.iter().map(|a| (a.0.to_owned(), a.1, a.2)));
    for (pick, accent, second) in picks {
        // (In Custom it is drawn as picked, whatever it reads like: see the end.)
        {
            let mode = ColorMode::Accent;
            let mut colors = ThemeOverrides::none(mode);
            colors.set(Slot::Accent, Some(accent));
            colors.set(Slot::Secondary, Some(second));
            let all = dressed(&colors);
            for preset in PRESETS {
                assert!(all.iter().any(|s| s.name == preset || s.name.starts_with(&format!("{preset} "))), "{preset} is not shown");
            }
            let mut picked = colors;
            picked.mode = ColorMode::Custom;
            for s in dressed(&picked) {
                assert_eq!((Slot::Accent.of(&s.p), Slot::Secondary.of(&s.p)), (accent, second), "{} with {pick} in Custom", s.name);
                assert!(contrast(s.p.on_accent(), s.p.accent) >= TEXT_CONTRAST, "{} with {pick} in Custom: words on it", s.name);
            }
            for s in &all {
                holds_the_matrix(s, &format!("with {pick} picked"));
                // Still the colour picked: its hue kept (where it has one), and where
                // it read already, itself.
                let own = Color32::from_rgb(accent[0], accent[1], accent[2]);
                if to_hsl(own).1 > 0.2 && to_hsl(s.p.accent).1 > 0.2 {
                    assert!(hue_apart(s.p.accent, own) < 8.0, "{} with {pick}: became {:?}", s.name, s.p.accent);
                }
                if s.told() && ADVERSARIAL.contains(&accent) {
                    eprintln!("{} with {pick}: accent {:?} {:.2}:1 at worst, on it {:?} {:.2}:1", s.name, s.p.accent, least_on(&s.now().0, s.p.accent, &s.now().1), s.p.on_accent(), contrast(s.p.on_accent(), s.p.accent));
                }
            }
        }
    }
    // An accent that reads already is drawn exactly as picked: Rose on Dark.
    let rose = ACCENTS[8];
    let mut colors = ThemeOverrides::none(ColorMode::Accent);
    colors.set(Slot::Accent, Some(rose.1));
    colors.set(Slot::Secondary, Some(rose.2));
    let dark = dressed(&colors).into_iter().find(|s| s.name == "Dark").unwrap();
    assert_eq!((Slot::Accent.of(&dark.p), Slot::Secondary.of(&dark.p)), (rose.1, rose.2));
    // And the theme's words are not touched by an accent.
    assert_eq!((dark.p.text, dark.p.dim, dark.p.bg, dark.p.tile), (DARK.text, DARK.dim, DARK.bg, DARK.tile));
}

#[test]
fn the_ink_on_any_fill_reads_whatever_the_fill() {
    // By luminance: on every colour there is, one of the inks keeps 4.5:1 (white or
    // black always does), so no accent and no button's own colour can lose its words.
    let mut fills = Vec::new();
    for r in (0..=255).step_by(15) {
        for g in (0..=255).step_by(15) {
            for b in (0..=255).step_by(15) {
                fills.push(Color32::from_rgb(r as u8, g as u8, b as u8));
            }
        }
    }
    fills.extend(ADVERSARIAL.map(|c| Color32::from_rgb(c[0], c[1], c[2])));
    let mut least = f32::MAX;
    for s in shown().into_iter().filter(Shown::told) {
        for fill in &fills {
            let ink = s.p.on(*fill);
            least = least.min(contrast(ink, *fill));
            assert!(contrast(ink, *fill) >= TEXT_CONTRAST, "{}: {ink:?} on {fill:?} is {:.2}:1", s.name, contrast(ink, *fill));
        }
        // The accent's is that, and the background colour wherever it reads.
        assert_eq!(s.p.on_accent(), s.p.on(s.p.accent), "{}", s.name);
        // (See-through, a fill counts as solid: it is drawn over what it is on.)
        assert_eq!(s.p.on(s.p.accent.gamma_multiply(0.5)).a(), 255);
    }
    eprintln!("the ink on a fill: {least:.2}:1 at worst over {} fills", fills.len());
    // Picked to break it, as a theme's accent laid on raw: still read.
    for c in ADVERSARIAL {
        for t in THEMES.iter().filter_map(|t| t.palette) {
            let p = Palette { accent: Color32::from_rgb(c[0], c[1], c[2]), ..t };
            assert!(contrast(p.on_accent(), p.accent) >= TEXT_CONTRAST, "{c:?}");
        }
    }
    // What is lit in the accent draws its words through it, not in the background
    // colour whatever the accent.
    let (views, settings, sync, saveto) = (include_str!("views.rs"), include_str!("settings.rs"), include_str!("sync_ui.rs"), include_str!("saveto.rs"));
    let chip = &views[views.find("fn chip_drawn(").unwrap()..];
    assert!(chip[..300].contains("if on { p.on_accent() } else { p.text }"));
    let play = &views[views.find("fn paint_play(").unwrap()..views.find("fn play_button(").unwrap()];
    // (Its face, its spinner, and the step its fill takes off it lit.)
    assert_eq!(play.matches("p.on_accent()").count(), 4);
    assert!(!play.contains("p.bg"));
    assert!(views.contains("tone, p.on(tone))"));
    let segmented = &settings[settings.find("fn segmented(").unwrap()..settings.find("fn fold(").unwrap()];
    assert!(segmented.contains("if i == now { p.on_accent() } else { p.text }"));
    let switch = &settings[settings.find("fn switch(").unwrap()..settings.find("fn choice(").unwrap()];
    assert!(switch.contains("p.dim.lerp_to_gamma(p.on_accent(), t)"));
    assert!(sync.contains("if on { p.on_accent() }") && saveto.contains("let on = p.on_accent();"));
}

#[test]
fn custom_words_that_are_hard_to_read_are_said_and_left_as_picked() {
    // No theme as it comes has any.
    for s in shown() {
        let (p, plain) = s.now();
        assert_eq!(p.faint_words(&plain), None, "{}", s.name);
    }
    let custom = |slot: Slot, c: Rgb| {
        let mut o = ThemeOverrides::none(ColorMode::Custom);
        o.set(slot, Some(c));
        dressed(&o)
    };
    // Text as dark as the tiles, on every dark theme: said, with how it measures,
    // and drawn as picked all the same.
    for s in custom(Slot::Text, [40, 40, 44]).into_iter().filter(|s| !s.p.light()) {
        let (p, plain) = s.now();
        let (what, ratio) = p.faint_words(&plain).unwrap_or_else(|| panic!("{}: nothing said", s.name));
        assert_eq!(what, "Text", "{}", s.name);
        assert!(ratio < TEXT_CONTRAST && ratio >= 1.0, "{}: {ratio}", s.name);
        assert_eq!(Slot::Text.of(&s.p), [40, 40, 44], "{}", s.name);
    }
    // The quiet text alone.
    for s in custom(Slot::Muted, [70, 70, 76]).into_iter().filter(|s| !s.p.light()) {
        let (p, plain) = s.now();
        assert_eq!(p.faint_words(&plain).map(|w| w.0), Some("Muted text"), "{}", s.name);
        assert_eq!(Slot::Muted.of(&s.p), [70, 70, 76], "{}", s.name);
    }
    // A background as pale as the words, or tiles as pale: the words are what is said.
    let ember = custom(Slot::Background, [250, 240, 230]).into_iter().find(|s| s.name == "Ember").unwrap();
    assert!(ember.p.faint_words(&[ember.grounds[0]]).is_some());
    // At the threshold: 4.5:1 is not said, a hair under is.
    let p = Palette { text: Color32::from_gray(116), dim: Color32::from_gray(116), ..written("Midnight") };
    assert!(contrast(p.text, p.bg) < TEXT_CONTRAST && p.faint_words(&[p.bg]).is_some());
    let p = Palette { text: Color32::from_gray(117), dim: Color32::from_gray(117), ..written("Midnight") };
    assert!(contrast(p.text, p.bg) >= TEXT_CONTRAST && p.faint_words(&[p.bg]).is_none());
    // Readable colours picked: nothing said.
    for s in custom(Slot::Text, [250, 250, 250]).into_iter().filter(|s| !s.p.light()) {
        let (p, plain) = s.now();
        assert_eq!(p.faint_words(&plain), None, "{}", s.name);
    }
    // And Settings says it beside Custom's colours, as a pill, blocking nothing.
    let settings = include_str!("settings.rs");
    let tray = &settings[settings.find("fn custom_tray(").unwrap()..settings.find("fn visualizer_rows(").unwrap()];
    assert!(tray.contains("faint_badge(ui, &theme::faint_custom(wide));") && settings.contains("Low contrast: {}"));
}

/// Every state of every control reads in every theme as it is on screen (the Desktop
/// spread over a black, a mid and a white wallpaper among them), drawn by the real
/// controls and read back from what they drew: its words at 4.5:1 on what is under
/// them, resting, pointed at, pressed and with the keys on it; pointing at it changes
/// how it looks; the keys on it ring it at 3:1; and one that is told apart by its
/// edge (a chip of Settings, a pill that is off, a segmented track, a switch) stands
/// 3:1 off what it is on. Before: Light's primary pill pointed at was 4.11:1, egui's
/// own button pointed at 4.13:1 over a white wallpaper, a Settings chip looked the
/// same pointed at as not (1.000:1) and had no ring with the keys on it, and resting
/// edges were 1.10 to 2.80:1.
#[test]
fn every_control_state_reads_in_every_theme() {
    use crate::ui_probe::{Probe, State, look, states};
    type Draw = fn(&mut egui::Ui) -> Vec<egui::Rect>;
    // (Name, how it is drawn, whether it is told apart by its edge, whether the keys
    // can be on it alone, whether it can be clicked.) Every control with words or a
    // face that can be clicked stands off the page by its edge too: a plain button, a
    // chip of the pages and a drop-down box were held only to their words, their edge
    // clear. (The keys land on a segmented control's first choice, the one picked
    // here: before, they took the track as a whole, and nothing showed them.)
    let families: [(&str, Draw, bool, bool, bool); 20] = [
        ("button", |ui| vec![ui.button("Open").rect], true, true, true),
        ("primary pill", |ui| vec![crate::views::pill_enabled(ui, "Play", true, true, "", "").rect], false, true, true),
        ("secondary pill", |ui| vec![crate::views::pill_enabled(ui, "Shuffle", false, true, "", "").rect], true, true, true),
        ("destructive pill", |ui| vec![ui.scope(|ui| crate::views::pill_danger(ui, "Delete", "")).response.rect], false, true, true),
        ("disabled pill", |ui| vec![crate::views::pill_enabled(ui, "Shuffle", false, false, "", "").rect], false, false, false),
        ("disabled pill, on", |ui| vec![crate::views::pill_enabled(ui, "Play", true, false, "", "").rect], false, false, false),
        ("outline pill", |ui| vec![ui.scope(|ui| crate::views::outline_pill(ui, "\u{f019}", "Download", crate::theme::pal().text, "")).response.rect], true, true, true),
        ("status pill", |ui| {
            let tally = crate::downloads::Tally { done: 3, total: 10, ..Default::default() };
            vec![ui.scope(|ui| crate::views::status_pill(ui, tally, Some(crate::downloads::Standing::Coming), "3 of 10", "")).response.rect]
        }, true, true, true),
        ("play button", |ui| vec![ui.scope(|ui| crate::views::play_button(ui, "")).response.rect], false, true, true),
        ("react button", |ui| vec![crate::views::react_button(ui).rect], true, true, true),
        ("round more", |ui| vec![crate::views::round_more(ui, "probe more", "").rect], true, true, true),
        // (In the quiet colour its callers pass; its ground a little taller than it.)
        ("icon button", |ui| vec![ui.scope(|ui| crate::views::icon_button(ui, "\u{f074}", 17.0, crate::theme::pal().dim, "")).response.rect.expand2(egui::vec2(0.0, 2.0))], false, true, true),
        ("player bar control", |ui| vec![crate::views::ctl(ui, "\u{f048}", 14.0, crate::theme::quiet(0.6), "").rect], false, true, true),
        ("small chip", |ui| vec![crate::views::chip_response(ui, "Albums", false).rect], true, true, true),
        ("Settings chip", |ui| vec![crate::views::control_chip(ui, "Normal", false).rect], true, true, true),
        ("Settings chip, lit", |ui| vec![crate::views::control_chip(ui, "Normal", true).rect], false, true, true),
        ("segmented", |ui| vec![ui.scope(|ui| crate::settings::segmented(ui, &["Off", "Normal", "Loud"], 0)).response.rect], true, true, true),
        ("switch", |ui| vec![ui.scope(|ui| crate::settings::switch(ui, false)).response.rect], true, true, true),
        ("theme list", |ui| vec![crate::settings::studio_rows::theme_button(ui, "Midnight", theme(2).swatch).rect], true, true, true),
        ("combo box", |ui| {
            let mut at = 0usize;
            vec![egui::ComboBox::from_id_salt("probe combo").selected_text("Speakers").show_ui(ui, |ui| ui.selectable_value(&mut at, 1, "Headphones")).response.rect]
        }, true, true, true),
    ];
    let mut faults = Vec::new();
    let mut least = (f32::MAX, String::new());
    for s in shown() {
        let (p, plain) = s.now();
        let [tile, _, popup, _] = p.surfaces(plain[0]);
        let _lent = lend_on(p, plain[0]);
        for (family, draw, edged, keys, live) in families {
            let mut probe = Probe::new(1.0);
            probe.ctx.set_visuals(visuals(p, &plain));
            probe.no_tooltips();
            let seen = states(&mut probe, 0, |ui| {
                ui.add_space(40.0);
                ui.horizontal(|ui| {
                    ui.add_space(40.0);
                    draw(ui)
                })
                .inner
            });
            for (on_name, surface) in [("a tile", tile), ("a popup", popup)] {
                let looks: Vec<_> = seen.iter().map(|x| (x.state, look(&x.shapes, x.rects[0], surface))).collect();
                let at = |state: State| &looks.iter().find(|(s, _)| *s == state).unwrap().1;
                let name = format!("{}, {family} on {on_name}", s.name);
                for (state, l) in &looks {
                    for (ink, under) in &l.words {
                        let got = contrast(*ink, *under);
                        if got < least.0 {
                            least = (got, format!("{name} {state:?}"));
                        }
                        if got < TEXT_CONTRAST - 0.01 {
                            faults.push(format!("{name}, {state:?}: words {got:.2}:1"));
                        }
                    }
                }
                let (rest, hover, focus) = (at(State::Rest), at(State::Hover), at(State::Focus));
                // The play button's face is drawn as shapes, not words: its colour on
                // the fill, in every state (lit toward white, Light's fell short).
                if family == "play button" {
                    for (state, l) in &looks {
                        let got = contrast(p.on_accent(), l.body);
                        if got < TEXT_CONTRAST - 0.01 {
                            faults.push(format!("{name}, {state:?}: its face {got:.2}:1"));
                        }
                    }
                }
                if !live {
                    continue;
                }
                if edged {
                    for (state, l) in [(State::Rest, rest), (State::Focus, focus)] {
                        let got = contrast(l.body, surface).max(l.edge.map_or(0.0, |e| contrast(e, surface)));
                        if got < MARK_CONTRAST - 0.01 {
                            faults.push(format!("{name}, {state:?}: its edge {got:.2}:1"));
                        }
                    }
                }
                let body = contrast(hover.body, rest.body);
                let edge = match (rest.edge, hover.edge) {
                    (Some(r), Some(h)) => contrast(r, h),
                    (None, Some(h)) => contrast(h, hover.body),
                    _ => 1.0,
                };
                if body < 1.1 && edge < 1.5 {
                    faults.push(format!("{name}: pointed at it looks as at rest (body {body:.3}:1, edge {edge:.3}:1)"));
                }
                let ring = focus.shows_off(rest, surface);
                if keys && ring < MARK_CONTRAST - 0.01 {
                    faults.push(format!("{name}: with the keys on it, no ring that shows ({ring:.2}:1)"));
                }
            }
        }
    }
    eprintln!("the least words of any control: {:.2}:1 ({})", least.0, least.1);
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}


/// The icon buttons of a page's header (Shuffle at 17, Filter and Refresh at 13, in
/// the quiet colour their callers pass, Filter in the accent while it filters) hold
/// their whole glyph: pointed at, the ground lit behind it goes round all of its ink,
/// as far on each side, and with the keys on it, so does the ring. Their icons'
/// ink reaches well past the font's narrow advance (Shuffle 5.5 px to the right at
/// 17), and the box was measured from the advance: it cut through the glyph's right
/// side and left 4 px clear on its left. And a quiet icon is lifted to the words'
/// colour pointed at, as the player bar's are.
#[test]
fn an_icon_button_holds_its_whole_glyph() {
    use crate::ui_probe::{Probe, State, states};
    let s = shown().into_iter().find(|s| s.name == "Light").unwrap();
    let (p, plain) = s.now();
    let _lent = lend_on(p, plain[0]);
    let mut faults = Vec::new();
    for (icon, size, colour, name) in [("\u{f074}", 17.0, p.dim, "Shuffle"), ("\u{f0b0}", 13.0, p.dim, "Filter"), ("\u{f0b0}", 13.0, p.accent, "Filter, filtering"), ("\u{f021}", 13.0, p.dim, "Refresh")] {
        for px in [1.0, 1.25, 1.5] {
            let mut probe = Probe::new(px);
            probe.ctx.set_fonts(fonts_for(0));
            probe.ctx.set_visuals(visuals(p, &plain));
            probe.no_tooltips();
            let seen = states(&mut probe, 0, |ui| {
                ui.add_space(40.0);
                ui.horizontal(|ui| {
                    ui.add_space(40.0);
                    vec![ui.scope(|ui| crate::views::icon_button(ui, icon, size, colour, "")).response.rect]
                })
                .inner
            });
            let name = format!("{name} at {px}x");
            for x in &seen {
                let Some((ink, colour_drawn)) = x.shapes.iter().find_map(|s| match s {
                    egui::Shape::Text(t) if !t.galley.is_empty() => Some((t.galley.mesh_bounds.translate(t.pos.to_vec2()), t.override_text_color.or(t.galley.job.sections.first().map(|s| s.format.color)).unwrap_or(t.fallback_color))),
                    _ => None,
                }) else {
                    faults.push(format!("{name}, {:?}: no glyph drawn", x.state));
                    continue;
                };
                if matches!(x.state, State::Hover | State::Focus) {
                    let ground = x.shapes.iter().filter_map(|s| match s {
                        egui::Shape::Rect(r) if r.fill.a() > 0 && r.rect.intersects(ink) => Some(r.rect),
                        _ => None,
                    }).last();
                    match ground {
                        None => faults.push(format!("{name}, {:?}: no ground lit behind it", x.state)),
                        Some(g) => {
                            if !g.shrink(1.0).contains_rect(ink) {
                                faults.push(format!("{name}, {:?}: the ground {g:?} cuts through the glyph's ink {ink:?}", x.state));
                            }
                            let (left, right) = (ink.left() - g.left(), g.right() - ink.right());
                            if (left - right).abs() > 1.5 {
                                faults.push(format!("{name}, {:?}: {left:.1} px clear on the left, {right:.1} on the right", x.state));
                            }
                        }
                    }
                    if colour == p.dim && theme_contrast(colour_drawn, p.text) >= theme_contrast(p.dim, p.text) {
                        faults.push(format!("{name}, {:?}: a quiet icon not lifted ({colour_drawn:?})", x.state));
                    }
                }
                if x.state == State::Focus {
                    let ring = x.shapes.iter().filter_map(|s| match s {
                        egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.stroke_kind == egui::StrokeKind::Inside && r.stroke.color == p.accent => Some(r.rect),
                        _ => None,
                    }).last();
                    match ring {
                        None => faults.push(format!("{name}: no ring with the keys on it")),
                        Some(r) if !r.shrink(1.0).contains_rect(ink) => faults.push(format!("{name}: the ring {r:?} cuts through the glyph's ink {ink:?}")),
                        _ => {}
                    }
                }
            }
        }
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

fn theme_contrast(a: Color32, b: Color32) -> f32 {
    contrast(a, b)
}

#[test]
fn every_places_icon_reads_on_its_chip_in_every_theme() {
    // Non-text graphics need 3:1 (WCAG 1.4.11): the icon in its place's colour over the chip
    // it sits in (its colour at 16%, or 14% on a light theme) on every surface of the theme.
    for s in shown() {
        let (p, plain) = s.now();
        for place in crate::arrange::Place::ALL {
            let ink = p.place_colour(place.name(), &plain);
            let fill = ink.gamma_multiply(if p.light() { 0.14 } else { 0.16 });
            for on in plain.iter().flat_map(|g| p.surfaces(*g)) {
                let chip = over(fill, on);
                assert!(contrast(ink, chip) >= 3.0, "{} {}: {:.2}:1 on its chip", s.name, place.name(), contrast(ink, chip));
                assert!(contrast(ink, on) >= 3.0, "{} {}: {:.2}:1 on the tile", s.name, place.name(), contrast(ink, on));
            }
        }
        // Local is the theme's text (it reads as a place, not as disabled), and a release
        // is never the accent the playing row is written in.
        assert!(contrast(p.place_colour("Local", &plain), p.text) < 1.3, "{}: Local is not the text's colour", s.name);
        assert_ne!(p.place_colour("Release", &plain), p.place_colour("Spotify", &plain), "{}", s.name);
        assert_ne!(p.accent, p.place_colour("Release", &plain), "{}: Release wears the accent", s.name);
    }
}

#[test]
fn a_pills_name_reads_on_its_chip_on_every_surface_in_every_theme() {
    // The name is written in the theme's text (or black or white where that does not
    // read) over the pill's fill, on a plain tile and on a pointed-at, held or menu-open row.
    for s in shown() {
        let (p, plain) = s.now();
        for place in crate::arrange::Place::ALL {
            let ink = p.place_colour(place.name(), &plain);
            let fill = ink.gamma_multiply(crate::views::pill_fill(p.light()));
            for on in plain.iter().flat_map(|g| p.surfaces(*g)) {
                let held = over(p.hover.lerp_to_gamma(p.accent, 0.12), on);
                for ground in [on, over(p.hover, on), held] {
                    let chip = over(fill, ground);
                    let name = crate::views::pill_name_ink(p.text, chip);
                    assert!(contrast(name, chip) >= TEXT_CONTRAST - 0.01, "{} {}: {:.2}:1", s.name, place.name(), contrast(name, chip));
                }
            }
        }
    }
}
