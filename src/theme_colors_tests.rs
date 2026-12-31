//! The listener's own colours over a theme (Settings, Theme colors): what is laid
//! over which theme, what a change of theme keeps, and the theme code they are
//! passed on as, read back strictly.

use super::*;

pub(super) fn rice(palette: Palette, backdrop: Option<Backdrop>) -> Rice {
    Rice { palette, backdrop, glass: surface::NONE, custom: false }
}

/// A picture behind the tiles, as `read_picture` reads one.
pub(super) fn picture_of(img: &image::RgbImage) -> Backdrop {
    let copies = surface::Copies::of(img).unwrap();
    Backdrop::Picture(Picture { id: 1, own: false, levels: copies.levels, tones: copies.tones })
}

/// Every theme as it comes, with what is behind its tiles: the written-out ones
/// with their glow or none, and Desktop as a wallpaper
/// with no colour to pick up leaves it, over a black, a mid and a white one.
pub(super) fn rices() -> Vec<(String, u8, Rice, Ground)> {
    let mut out = Vec::new();
    for t in &THEMES {
        let n = t.n;
        match t.ground {
            Ground::Colour | Ground::Glass => out.push((t.name.to_string(), n, rice(t.palette.unwrap(), None), t.ground)),
            Ground::Gradient => out.push((t.name.to_string(), n, rice(t.palette.unwrap(), Some(Backdrop::Glow(glow(t.palette.unwrap())))), t.ground)),
            Ground::Media => unreachable!("no theme is over the listener's own picture by itself"),
            Ground::Wallpaper => {
                for (paper, grey) in [("black", 0u8), ("mid", 128), ("white", 255)] {
                    let flat = image::RgbImage::from_pixel(64, 36, image::Rgb([grey; 3]));
                    let palette = Palette::neutral();
                    out.push((format!("{} neutral over a {paper} wallpaper", t.name), n, rice(palette, Some(picture_of(&flat))), t.ground));
                }
            }
        }
    }
    // Every theme the pickers list over a picture too, and over the glass.
    for t in LISTED.map(theme) {
        for (paper, grey) in [("black", 0u8), ("white", 255)] {
            let flat = image::RgbImage::from_pixel(64, 36, image::Rgb([grey; 3]));
            out.push((format!("{} over a {paper} wallpaper", t.name), t.n, rice(t.palette.unwrap().over_ground(Ground::Media), Some(picture_of(&flat))), Ground::Media));
        }
        out.push((format!("{} over the glass", t.name), t.n, rice(t.palette.unwrap().over_ground(Ground::Glass), None), Ground::Glass));
    }
    out
}

fn accent_of(accent: Rgb, second: Rgb) -> ThemeOverrides {
    let mut o = ThemeOverrides::none(ColorMode::Accent);
    o.set(Slot::Accent, Some(accent));
    o.set(Slot::Secondary, Some(second));
    o
}

/// Custom with every colour set, the tiles' alpha and the glow.
fn all_custom() -> ThemeOverrides {
    let mut o = ThemeOverrides::none(ColorMode::Custom);
    for (slot, c) in Slot::ALL.into_iter().zip([[255, 128, 170], [255, 190, 200], [244, 240, 236], [180, 172, 176], [20, 14, 22], [44, 30, 48], [96, 70, 100]]) {
        o.set(slot, Some(c));
    }
    (o.tile_alpha, o.glow) = (Some(180), Some(140));
    o
}

/// Its pictures, as they are kept.
fn images(b: &Option<Backdrop>) -> &[ColorImage] {
    match b {
        Some(Backdrop::Glow(glow)) => std::slice::from_ref(&*glow.img),
        Some(Backdrop::Picture(p)) => &p.levels,
        None => &[],
    }
}

fn same(a: &Rice, b: &Rice) -> bool {
    let of = |r: &Rice| images(&r.backdrop).iter().map(|i| (i.size, i.pixels.clone())).collect::<Vec<_>>();
    a.palette == b.palette && of(a) == of(b)
}

#[test]
fn with_nothing_picked_every_theme_is_exactly_as_it_comes() {
    // Settings from before there were theme colours, the theme's own mode, and a
    // mode with nothing set in it: the theme's colours and backdrop, untouched.
    let mut dormant = accent_of([1, 2, 3], [4, 5, 6]);
    dormant.mode = ColorMode::Theme;
    for o in [ThemeOverrides::default(), ThemeOverrides::none(ColorMode::Accent), ThemeOverrides::none(ColorMode::Custom), dormant] {
        assert!(!o.changes(), "{o:?}");
        for (name, _, own, ground) in rices() {
            let (palette, backdrop) = (own.palette, own.backdrop.clone());
            let dressed = o.dressed(own, ground);
            assert!(same(&dressed, &rice(palette, backdrop)), "{name} with {o:?}");
            assert_eq!(o.laid_on(palette), palette, "{name}");
        }
    }
    assert!(ThemeOverrides::default().is_default() && !dormant.is_default());
}

#[test]
fn an_accent_goes_on_any_theme_and_changes_nothing_but_the_accents() {
    for (accent_name, accent, second) in ACCENTS {
        let o = accent_of(accent, second);
        assert!(o.changes());
        for (name, _, rice, _) in rices() {
            let (own, p) = (rice.palette, o.laid_on(rice.palette));
            assert_eq!((Slot::Accent.of(&p), Slot::Secondary.of(&p)), (accent, second), "{accent_name} on {name}");
            assert_eq!(Palette { accent: own.accent, accent2: own.accent2, ..p }, own, "{accent_name} on {name}");
        }
    }
    // The ten by name, each its own, and each second colour another than its first.
    let names: Vec<&str> = ACCENTS.iter().map(|a| a.0).collect();
    assert_eq!(names, ["Crimson", "Ember", "Amber", "Gold", "Emerald", "Cyan", "Indigo", "Violet", "Rose", "Bone"]);
    for (i, a) in ACCENTS.iter().enumerate() {
        assert_ne!(a.1, a.2, "{}", a.0);
        assert!(ACCENTS[i + 1..].iter().all(|b| b.1 != a.1), "{}", a.0);
    }
    // In Accent, colours left from Custom do not count.
    let mut left = all_custom();
    left.mode = ColorMode::Accent;
    let dark = written("Dark");
    let p = left.laid_on(dark);
    assert_eq!((p.text, p.bg, p.tile, p.border, p.hover), (dark.text, dark.bg, dark.tile, dark.border, dark.hover));
    assert_ne!(p.accent, dark.accent);
    // One picked alone gets a second that goes with it: its neighbour, never itself.
    for c in [[255, 0, 0], [0, 0, 0], [255, 255, 255], [10, 200, 90], [128, 128, 128]] {
        assert_ne!(second_of(c), c, "{c:?}");
    }
}

/// How solid a colour of `p` is.
fn alpha_of(slot: Slot, p: &Palette) -> u8 {
    [p.accent, p.accent2, p.text, p.dim, p.bg, p.tile, p.border][slot as usize].a()
}

/// Whether `got` is `want` as a colour kept at `alpha` out of 255 can hold it: a
/// see-through one is kept multiplied by its alpha, to the nearest whole number.
fn near(got: Rgb, want: Rgb, alpha: u8) -> bool {
    let off = if alpha == 255 { 0 } else { (255.0 / alpha.max(1) as f32).ceil() as u8 };
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= off)
}

fn written(name: &str) -> Palette {
    THEMES.iter().find(|t| t.name == name).and_then(|t| t.palette).unwrap()
}

#[test]
fn custom_sets_each_colour_the_tiles_and_the_glow() {
    let o = all_custom();
    for (name, _, rice, ground) in rices() {
        let own = rice.palette;
        let p = o.laid_on(own);
        for slot in Slot::ALL {
            assert!(near(slot.of(&p), o.get(slot).unwrap(), alpha_of(slot, &p)), "{name}: {} is {:?}", slot.name(), slot.of(&p));
        }
        // The tiles as solid as picked; a theme's edge keeps how see-through it is;
        // a theme seen through keeps its tint over the window.
        assert_eq!(p.tile.a(), 180, "{name}");
        assert_eq!(p.border.a(), own.border.a(), "{name}");
        assert_eq!(p.base.a(), own.base.a(), "{name}");
        if own.base.a() == 255 {
            assert_eq!(p.base, p.bg, "{name}");
        }
        assert_eq!(p.bg.a(), 255);
        // A pointed-at row goes with the new tiles: between them and the words.
        assert!(luminance(p.hover) > luminance(Color32::from_rgb(44, 30, 48)) && luminance(p.hover) < luminance(p.text), "{name}");
        // The glow: in the picked colours on a theme that has or can have one, and
        // a picture's or the glass's own backdrop otherwise.
        let had = rice.backdrop.clone();
        let dressed = o.dressed(rice, ground);
        match ground {
            Ground::Gradient | Ground::Colour => {
                let glow = images(&dressed.backdrop).first().unwrap_or_else(|| panic!("{name} has no glow"));
                assert_ne!(glow.pixels.first(), glow.pixels.last(), "{name}");
            }
            _ => assert_eq!(images(&dressed.backdrop), images(&had), "{name}"),
        }
    }
    // One colour alone leaves the rest the theme's.
    let ember = written("Ember");
    let mut one = ThemeOverrides::none(ColorMode::Custom);
    one.set(Slot::Text, Some([200, 210, 220]));
    assert_eq!(Palette { text: ember.text, ..one.laid_on(ember) }, ember);
    // The tiles' alpha alone keeps their colour, and is the lit tile's too.
    let mut thin = ThemeOverrides::none(ColorMode::Custom);
    thin.tile_alpha = Some(90);
    let p = thin.laid_on(ember);
    assert!(near(Slot::Tiles.of(&p), [36, 25, 20], 90), "{:?}", Slot::Tiles.of(&p));
    assert_eq!((p.tile.a(), p.lit_tile), (90, p.tile));
    let midnight = written("Midnight");
    let p = thin.laid_on(midnight);
    assert_eq!((p.tile.a(), p.lit_tile), (90, p.tile));
    // (Only their colour picked, Midnight's lets the look through as it does.)
    let mut black = ThemeOverrides::none(ColorMode::Custom);
    black.set(Slot::Tiles, Some([0, 0, 0]));
    assert_eq!((black.laid_on(midnight).tile, black.laid_on(midnight).lit_tile), (midnight.tile, midnight.lit_tile));
    // Out of range, the alpha is brought in.
    thin.tile_alpha = Some(3);
    assert_eq!(thin.laid_on(ember).tile.a(), *TILE_ALPHA.start());
}

#[test]
fn the_glow_can_be_turned_off_up_or_on() {
    let glow_of = |name: &str, glow: Option<u8>| {
        let (_, _, rice, ground) = rices().into_iter().find(|r| r.0 == name).unwrap();
        let mut o = ThemeOverrides::none(ColorMode::Custom);
        o.glow = glow;
        // (With a colour set too, so there is something to dress.)
        o.set(Slot::Border, Some(Slot::Border.of(&rice.palette)));
        images(&o.dressed(rice, ground).backdrop).first().cloned()
    };
    let spread = |img: &ColorImage| {
        let (dark, bright) = extremes(img).unwrap();
        contrast(dark, bright)
    };
    // Ember's own, off, and twice as strong; Dark has none until it is given one.
    let own = glow_of("Ember", None).unwrap();
    assert_eq!(own.pixels, glow(written("Ember")).img.pixels);
    assert!(glow_of("Ember", Some(0)).is_none());
    assert!(spread(&glow_of("Ember", Some(200)).unwrap()) > spread(&own));
    assert!(spread(&glow_of("Ember", Some(50)).unwrap()) < spread(&own));
    assert!(glow_of("Dark", None).is_none() && glow_of("Dark", Some(0)).is_none());
    assert!(glow_of("Dark", Some(100)).is_some());
    assert_eq!([4, 1, 6].map(|n| own_glow(n, Behind::Theme)), [Some(100), Some(0), Some(0)]);
    assert!([Behind::Desktop, Behind::Glass, Behind::Media].iter().all(|b| own_glow(4, *b).is_none()));
    for mood in 7..12 {
        assert_eq!(own_glow(mood, Behind::Theme), Some(100));
    }
    // Never so strong that a pool is the accent itself, whatever is asked.
    let most = glow_at(written("Ember"), 50.0);
    assert!(contrast(extremes(&most.img).unwrap().1, written("Ember").accent) > 1.5);
}

#[test]
fn a_new_theme_keeps_an_accent_and_starts_custom_again() {
    // Accent: carried to whichever theme.
    let accent = accent_of([62, 207, 142], [150, 230, 190]);
    assert_eq!(accent.on_new_theme(), accent);
    // Custom: back to the new theme's own colours, still Custom.
    let custom = all_custom();
    let fresh = custom.on_new_theme();
    assert_eq!(fresh, ThemeOverrides::none(ColorMode::Custom));
    assert!(!fresh.changes());
    for (name, _, rice, _) in rices() {
        assert_eq!(fresh.laid_on(rice.palette), rice.palette, "{name}");
        assert_eq!(accent.on_new_theme().laid_on(rice.palette).accent, Color32::from_rgb(62, 207, 142), "{name}");
    }
    // An accent picked before going to Custom does not outlive it; one resting
    // under the theme's own mode is still there to come back to.
    let mut resting = accent;
    resting.mode = ColorMode::Theme;
    assert_eq!(resting.on_new_theme(), resting);
    // Colours left from Custom under Accent are dropped, the accent kept.
    let mut left = custom;
    left.mode = ColorMode::Accent;
    let kept = left.on_new_theme();
    assert_eq!((kept.get(Slot::Accent), kept.get(Slot::Text), kept.tile_alpha, kept.glow), (custom.get(Slot::Accent), None, None, None));
    // And changing the theme goes further, in the one place it changes: only the accents of
    // colours picked one by one go along, and on the theme they were picked on all of them
    // are there again.
    let mut cfg = crate::config::Config { theme: 1, theme_colors: custom, ..Default::default() };
    crate::layers::settle(&mut cfg);
    crate::layers::pick_own(&mut cfg, 3);
    assert_eq!(cfg.theme_colors, kept);
    crate::layers::pick_own(&mut cfg, 1);
    assert_eq!(cfg.theme_colors, custom);
    let views = include_str!("views.rs");
    assert_eq!((views.matches("layers::pick_own(").count(), views.matches("c.theme = ").count(), views.matches("(c.theme, ").count()), (1, 0, 0));
}

#[test]
fn a_theme_code_comes_back_as_it_was_copied() {
    let mut looks = vec![ThemeOverrides::default(), ThemeOverrides::none(ColorMode::Accent), ThemeOverrides::none(ColorMode::Custom), all_custom()];
    looks.extend(ACCENTS.iter().map(|a| accent_of(a.1, a.2)));
    for slot in Slot::ALL {
        let mut one = ThemeOverrides::none(ColorMode::Custom);
        one.set(slot, Some([0, 127, 255]));
        looks.push(one);
    }
    let mut edges = ThemeOverrides::none(ColorMode::Custom);
    (edges.tile_alpha, edges.glow) = (Some(255), Some(0));
    looks.push(edges);
    for theme in LISTED {
        for o in &looks {
            let code = o.code(theme);
            assert!(code.starts_with("noobify-theme:1;") && code.len() <= 130 && code.is_ascii(), "{code}");
            assert_eq!(ThemeOverrides::from_code(&code), Ok((theme, *o)), "{code}");
            // (As it is pasted: with room around it.)
            assert_eq!(ThemeOverrides::from_code(&format!("  {code}\n")), Ok((theme, *o)));
        }
    }
    // What it looks like.
    assert_eq!(accent_of([255, 128, 170], [255, 190, 200]).code(8), "noobify-theme:1;b=8;k=a;a=ff80aa;s=ffbec8");
    assert_eq!(ThemeOverrides::default().code(4), "noobify-theme:1;b=4;k=t");
    assert_eq!(all_custom().code(10), "noobify-theme:1;b=10;k=c;a=ff80aa;s=ffbec8;t=f4f0ec;m=b4acb0;g=140e16;p=2c1e30;e=604664;o=180;w=140");
    // Only what counts in its mode is copied: an accent resting under the theme's
    // own mode, or Custom's colours under Accent, are not passed on.
    let mut resting = all_custom();
    resting.mode = ColorMode::Theme;
    assert_eq!(resting.code(1), "noobify-theme:1;b=1;k=t");
    resting.mode = ColorMode::Accent;
    assert_eq!(resting.code(1), "noobify-theme:1;b=1;k=a;a=ff80aa;s=ffbec8");
    // Numbers out of range are brought in, hex in either case is the same colour.
    let (_, read) = ThemeOverrides::from_code("noobify-theme:1;b=4;k=c;a=FF80Aa;o=3;w=999").unwrap();
    assert_eq!((read.get(Slot::Accent), read.tile_alpha, read.glow), (Some([255, 128, 170]), Some(*TILE_ALPHA.start()), Some(GLOW_MOST)));
}

#[test]
fn a_theme_code_that_is_not_one_is_refused_whole_and_never_panics() {
    let long = format!("noobify-theme:1;b=4;k=c;a={}", "f".repeat(4000));
    let bad = [
        "",
        " ",
        "noobify-theme:",
        "noobify-theme:1",
        "noobify-theme:1;",
        "noobify-theme:2;b=4;k=t",
        "noobify-theme:;b=4;k=t",
        "NOOBIFY-THEME:1;b=4;k=t",
        "theme:1;b=4;k=t",
        "https://noobify.app/?theme=noobify-theme:1;b=4;k=t",
        // No theme, no mode, or one this noobify hasn't.
        "noobify-theme:1;k=t",
        "noobify-theme:1;b=4",
        "noobify-theme:1;b=5;k=t",
        "noobify-theme:1;b=12;k=t",
        "noobify-theme:1;b=255;k=t",
        "noobify-theme:1;b=-1;k=t",
        "noobify-theme:1;b=4.0;k=t",
        "noobify-theme:1;b= 4;k=t",
        "noobify-theme:1;b=+4;k=t",
        "noobify-theme:1;b=0004;k=t",
        "noobify-theme:1;b=;k=t",
        "noobify-theme:1;b=4;k=x",
        "noobify-theme:1;b=4;k=custom",
        "noobify-theme:1;b=4;k=",
        // Colours that aren't six hex digits.
        "noobify-theme:1;b=4;k=c;a=ff80a",
        "noobify-theme:1;b=4;k=c;a=ff80aab",
        "noobify-theme:1;b=4;k=c;a=#ff80aa",
        "noobify-theme:1;b=4;k=c;a=#ff80a",
        "noobify-theme:1;b=4;k=c;a=gg80aa",
        "noobify-theme:1;b=4;k=c;a=ff 0aa",
        "noobify-theme:1;b=4;k=c;a=",
        "noobify-theme:1;b=4;k=c;a=red",
        "noobify-theme:1;b=4;k=c;a=é80aa",
        "noobify-theme:1;b=4;k=c;a=ｆｆ",
        "noobify-theme:1;b=4;k=c;a=\u{1F600}aa",
        // Keys twice, unknown, or without a value; stray separators.
        "noobify-theme:1;b=4;b=4;k=t",
        "noobify-theme:1;b=4;k=t;k=t",
        "noobify-theme:1;b=4;k=c;a=ff80aa;a=ff80aa",
        "noobify-theme:1;b=4;k=c;o=100;o=100",
        "noobify-theme:1;b=4;k=c;w=100;w=100",
        "noobify-theme:1;b=4;k=c;z=1",
        "noobify-theme:1;b=4;k=c;accent=ff80aa",
        "noobify-theme:1;b=4;k=c;A=ff80aa",
        "noobify-theme:1;b=4;k=c;a",
        "noobify-theme:1;b=4;k=c;",
        "noobify-theme:1;;b=4;k=c",
        "noobify-theme:1;b=4;k=c;=ff80aa",
        "noobify-theme:1;b=4;k=c;o=1000",
        "noobify-theme:1;b=4;k=c;o=-1",
        "noobify-theme:1;b=4;k=c;w=1e2",
        "noobify-theme:1;b=4;k=c;w=",
        "noobify-theme:1;b=4;k=c\n;a=ff80aa",
        "noobify-theme:1;b=4;k=c\0",
        "noobify-theme:1;b=4;k=t noobify-theme:1;b=4;k=t",
        &long,
    ];
    for code in bad {
        assert!(ThemeOverrides::from_code(code).is_err(), "{:?} was taken", &code[..code.len().min(80)]);
    }
    // Too long is refused before it is looked at, however it starts.
    assert!(ThemeOverrides::from_code(&format!("noobify-theme:1;b=4;k=t{}", " ".repeat(10))).is_ok());
    assert!(ThemeOverrides::from_code(&format!("noobify-theme:1;b=4;k=c{}", ";o=100".repeat(40))).is_err());
    // Anything at all: cut anywhere, a character swapped for any other, and noise.
    // Never a panic, and whatever is taken is a look that copies back to a code
    // that reads as the same.
    let good = all_custom().code(10);
    let mut tried = Vec::new();
    for cut in 0..=good.len() {
        tried.push(good[..cut].to_owned());
        tried.push(good[cut..].to_owned());
    }
    let swaps = ['\0', ';', '=', '#', ' ', 'g', '9', '-', 'é', '\u{1F600}', '\u{202E}'];
    for at in 0..good.len() {
        for swap in swaps {
            let mut chars: Vec<char> = good.chars().collect();
            chars[at] = swap;
            tried.push(chars.into_iter().collect());
        }
    }
    let mut seed = 0x2545_f491u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..4000 {
        let len = next() as usize % 48;
        let noise: String = (0..len).map(|_| char::from_u32(next() % 0x250).unwrap_or(';')).collect();
        tried.push(format!("noobify-theme:1;b=4;k=c;{noise}"));
        tried.push(noise);
    }
    for code in tried {
        if let Ok((theme, o)) = ThemeOverrides::from_code(&code) {
            assert!(numbered(theme).is_some(), "{code:?}");
            assert!(o.tile_alpha.is_none_or(|a| TILE_ALPHA.contains(&a)) && o.glow.is_none_or(|g| g <= GLOW_MOST), "{code:?}");
            assert_eq!(ThemeOverrides::from_code(&o.code(theme)), Ok((theme, o)), "{code:?}");
        }
    }
    // A colour typed in Settings is read the same way: six digits, with or without `#`.
    assert_eq!((parse_hex("#ff80aa"), parse_hex("FF80AA"), hex([255, 128, 170])), (Some([255, 128, 170]), Some([255, 128, 170]), "#ff80aa".to_owned()));
    for junk in ["", "#", "ff80a", "#ff80aab", "##ff80aa", "ff80aé", "ｆｆ80aa", "\u{1F600}\u{1F600}", " ff80aa", "+f80aa1", "0xff80"] {
        assert_eq!(parse_hex(junk), None, "{junk:?}");
    }
}

#[test]
fn settings_has_the_row_under_theme_with_its_three_ways() {
    let settings = include_str!("settings.rs");
    let look = &settings[settings.find("fn look_rows(").unwrap()..settings.find("fn theme_color_rows(").unwrap()];
    let (theme, colors, wallpaper) = (look.find("f.shows(Row::Theme)").unwrap(), look.find("f.shows(Row::ThemeColors)").unwrap(), look.find("f.shows(Row::Wallpaper)").unwrap());
    assert!(theme < wallpaper && wallpaper < colors, "what is behind the tiles is under the theme, and the colors under both");
    assert!(settings.contains(r#"choice(ui, &["Theme's", "Accent", "Custom"], was.mode as usize)"#));
    assert_eq!(ColorMode::ALL.map(|m| m as usize), [0, 1, 2]);
    assert_eq!(Slot::ALL.map(Slot::name), ["Accent", "Secondary", "Text", "Muted text", "Background", "Tiles", "Border"]);
    assert_eq!(Slot::ALL.map(|s| s as usize), [0, 1, 2, 3, 4, 5, 6]);
    for words in ["Tile opacity", "Ambient glow", "Copy theme code", "Paste a theme code", "Reset to base"] {
        assert!(settings.contains(words), "{words}");
    }
}

/// Dragging a colour asks for the theme again each frame, each reckoned on a thread of
/// its own: one asked for earlier that ends later is dropped, not shown over the newer.
#[test]
fn colours_asked_for_earlier_never_land_over_newer_ones() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let asked = AtomicU64::new(1);
    // Still the newest when it ends: shown.
    assert_eq!(crate::views::if_newest(&asked, 1, || 7), Some(7));
    // Asked for again while it was being made: dropped once made.
    assert_eq!(crate::views::if_newest(&asked, 1, || asked.fetch_add(1, Ordering::Relaxed)), None);
    // Already stale before it starts: not made at all.
    assert_eq!(crate::views::if_newest(&asked, 1, || -> u8 { panic!("made a stale one") }), None);
    assert_eq!(crate::views::if_newest(&asked, 2, || 9), Some(9));
    // And the window's own asking goes through it.
    let views = include_str!("views.rs");
    let show = &views[views.find("fn show_theme_colors(").unwrap()..];
    assert!(show[..900].contains("if_newest(&ASKED, mine, || theme::compute_with(&colors))"));
}
