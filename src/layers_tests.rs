use super::*;
use crate::feel::{Edge, Feel};
use crate::theme::LISTED;

/// Settings with nothing changed over Dark.
fn plain() -> Config {
    let mut cfg = Config { theme: 1, backdrop: Behind::Theme, ..Config::default() };
    settle(&mut cfg);
    cfg
}

/// As `config::update` writes.
fn edit(cfg: &mut Config, change: impl FnOnce(&mut Config)) {
    change(cfg);
    settle(cfg);
}

fn media(name: &str) -> OwnBackdrop {
    let digits = format!("{:0>32}", name.bytes().map(|b| format!("{b:02x}")).collect::<String>());
    serde_json::from_value(json!({ "file": format!("{digits}.webp"), "zoom": 1.5 })).unwrap()
}

/// The listener's own of every kind.
fn dress(cfg: &mut Config) {
    edit(cfg, |c| {
        c.own_wallpaper = media("mine");
        c.backdrop = Behind::Media;
    });
    edit(cfg, |c| {
        c.theme_colors.surface = Surface { frost: Some(33), tint: Some(44), gloss: Some(55), guard: None };
        c.feel = Feel { radius: 16, gap: 4, edge: Edge::Glow, ..c.feel };
        c.feel.edges[1] = Some(Edge::Off);
        c.feel.solid[4] = Some(70);
    });
    edit(cfg, |c| {
        c.theme_colors.mode = ColorMode::Accent;
        c.theme_colors.set(Slot::Accent, Some([255, 128, 170]));
        crate::fonts::put(c, Some("Outfit"));
        c.color_motion.way = crate::hue::Way::Cycle;
    });
}

/// What of `dress` shows whichever theme there is.
fn overrides(cfg: &Config) -> (Surface, Feel, Option<String>, Option<[u8; 3]>, ColorMotion) {
    (cfg.theme_colors.surface, cfg.feel, crate::fonts::picked(cfg), cfg.theme_colors.get(Slot::Accent), cfg.color_motion)
}

fn saved_look() -> Look {
    Look { theme: 8, feel: Feel { radius: 2, ..Default::default() }, font: Some("Nunito".into()), backdrop: Behind::Media, media: media("theirs"), ..Default::default() }
}

/// Matrix row 1: the listener's picture and everything they set, through Clear Glass and back,
/// every theme noobify has and a saved one with a picture and a font of its own.
#[test]
fn what_the_listener_set_goes_through_every_theme_and_backdrop() {
    let mut cfg = plain();
    dress(&mut cfg);
    let (whole, mine) = (Look::of(&cfg), overrides(&cfg));
    for back in [Behind::Glass, Behind::Desktop, Behind::Theme] {
        edit(&mut cfg, |c| c.backdrop = back);
        assert_eq!((cfg.own_wallpaper.clone(), overrides(&cfg)), (media("mine"), mine.clone()), "{back:?}");
        edit(&mut cfg, |c| c.backdrop = Behind::Media);
        assert_eq!(Look::of(&cfg), whole, "{back:?} and back");
    }
    for n in LISTED {
        pick_own(&mut cfg, n);
        assert_eq!((cfg.theme, overrides(&cfg)), (theme::now(n).theme, mine.clone()), "theme {n}");
        assert_eq!(cfg.own_wallpaper, media("mine"), "theme {n}");
        // Clear shows its glass, and the picture is there again on the next one.
        assert_eq!(cfg.backdrop, theme::now(n).backdrop.unwrap_or(Behind::Media), "theme {n}");
        pick_saved(&mut cfg, &saved_look(), "00000000000000ab");
        assert_eq!((cfg.backdrop, &cfg.own_wallpaper, overrides(&cfg)), (Behind::Media, &media("theirs"), mine.clone()), "saved, over {n}");
        assert!(there(&cfg).files().any(|f| Some(f) == media("mine").file()), "the picture that waits isn't kept");
    }
    pick_own(&mut cfg, 1);
    assert_eq!(Look::of(&cfg), whole, "all the way round");
}

/// Reset lifts all of it off, keeps the picture, and is undone whole.
#[test]
fn reset_gives_the_theme_as_it_comes_and_can_be_undone() {
    for saved in [false, true] {
        let mut cfg = plain();
        if saved {
            pick_saved(&mut cfg, &saved_look(), "00000000000000ab");
        }
        let own = Look::of(&cfg);
        dress(&mut cfg);
        let was = Look::of(&cfg);
        assert!(there(&cfg).set().len() >= 7, "{:?}", there(&cfg).set());
        reset(&mut cfg);
        assert_eq!((Look::of(&cfg), there(&cfg).set()), (own.clone(), vec![]), "saved: {saved}");
        assert!(there(&cfg).files().any(|f| Some(f) == media("mine").file()));
        undo(&mut cfg);
        assert_eq!(Look::of(&cfg), was);
        undo(&mut cfg);
        assert_eq!(Look::of(&cfg), own, "undoing the undo");
    }
}

/// Settings written by a noobify without layers look just as they did, whatever is in them.
#[test]
fn older_settings_look_as_they_did() {
    let colors = |v| serde_json::from_value::<ThemeOverrides>(v).unwrap();
    for theme in LISTED {
        for backdrop in Behind::ALL {
            for colors in [colors(json!({})), colors(json!({ "mode": "accent", "accent": "#ff80aa", "frost": 10 })), colors(json!({ "mode": "custom", "bg": "#101010", "accent": "#00ff00", "tile_alpha": 200 }))] {
                for id in ["", "00000000000000ab"] {
                    let now = theme::now(theme).theme;
                    let mut cfg = Config { theme: now, backdrop, theme_colors: colors, picture_colors: true, own_wallpaper: media("mine"), saved_theme: id.into(), font: 0, ..Config::default() };
                    let was = (Look::of(&cfg), cfg.own_wallpaper.clone());
                    settle(&mut cfg);
                    assert_eq!((Look::of(&cfg), cfg.own_wallpaper.clone()), was, "{theme} {backdrop:?} {id}");
                    let once = cfg.layers.clone();
                    settle(&mut cfg);
                    assert_eq!(cfg.layers, once, "settled twice is another");
                    let back: Layers = Layers::read(&serde_json::to_value(cfg.layers.as_ref().unwrap()).unwrap()).unwrap();
                    assert_eq!(Some(Box::new(back)), once, "not as it was written");
                }
            }
        }
    }
}

/// A few hundred walks through everything there is to pick, in any order. Whatever was set
/// last is what shows, and no pick of a theme, a party or a reset undone loses any of it.
#[test]
fn no_walk_through_the_settings_loses_anything() {
    // (A sequence made here, so a failure is the same one again.)
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut dice = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for walk in 0..300 {
        let mut cfg = plain();
        let (mut feel, mut glass, mut font, mut picture) = (None, None, None, None);
        for step in 0..30 {
            let what = dice(9);
            let said = format!("walk {walk}, step {step}: {what}");
            let own = overrides(&cfg);
            match what {
                0 => pick_own(&mut cfg, LISTED[dice(7) as usize]),
                1 => pick_saved(&mut cfg, &saved_look(), "00000000000000ab"),
                2 => edit(&mut cfg, |c| c.backdrop = Behind::ALL[dice(4) as usize]),
                3 => edit(&mut cfg, |c| c.party_mode = !c.party_mode),
                4 => {
                    let to = (dice(25) as u8, dice(11) as u8 * 2, Edge::ALL[dice(4) as usize]);
                    edit(&mut cfg, |c| (c.feel.radius, c.feel.gap, c.feel.edge) = to);
                    feel = Some(to);
                }
                5 => {
                    let to = dice(100) as u8;
                    edit(&mut cfg, |c| c.theme_colors.surface.frost = Some(to));
                    glass = Some(to);
                }
                6 => {
                    let to = ["Inter", "Sora", "Bahnschrift"][dice(3) as usize];
                    edit(&mut cfg, |c| crate::fonts::put(c, Some(to)));
                    font = Some(to.to_owned());
                }
                7 => {
                    let to = media(["a", "b", "c"][dice(3) as usize]);
                    edit(&mut cfg, |c| (c.own_wallpaper, c.backdrop) = (to.clone(), Behind::Media));
                    picture = to.file().map(str::to_owned);
                }
                _ => {
                    let was = Look::of(&cfg);
                    reset(&mut cfg);
                    undo(&mut cfg);
                    assert_eq!(Look::of(&cfg), was, "{said}");
                }
            }
            if matches!(what, 0..=3) {
                let now = overrides(&cfg);
                // (What was never set is the theme's own, which is another's now.)
                assert_eq!(glass.map(|_| now.0.frost), glass.map(|_| own.0.frost), "{said}");
            }
            if let Some(to) = glass {
                assert_eq!(cfg.theme_colors.surface.frost, Some(to), "{said}");
            }
            if let Some(to) = &font {
                assert_eq!(crate::fonts::picked(&cfg).as_ref(), Some(to), "{said}");
            }
            if let Some(file) = &picture {
                assert!(there(&cfg).files().any(|f| f == file), "{said}: the picture is nobody's");
            }
            // (One that equals the theme's own is the theme's.)
            if let Some(to) = feel {
                let base = there(&cfg).base.look().feel;
                let now = (cfg.feel.radius, cfg.feel.gap, cfg.feel.edge);
                assert!(now.0 == to.0 || now.0 == base.radius, "{said}");
                assert!(now.1 == to.1 || now.1 == base.gap, "{said}");
                assert!(now.2 == to.2 || now.2 == base.edge, "{said}");
            }
            let again = serde_json::to_string(cfg.layers.as_ref().unwrap()).unwrap();
            assert_eq!(Layers::read(&serde_json::from_str(&again).unwrap()).as_ref(), cfg.layers.as_deref(), "{said}");
        }
    }
}

/// Custom colors are of the theme they were picked on: another is read as it comes, and they
/// are there again with it.
#[test]
fn custom_colors_wait_with_their_own_theme() {
    let mut cfg = plain();
    edit(&mut cfg, |c| {
        c.theme_colors.mode = ColorMode::Custom;
        c.theme_colors.set(Slot::Background, Some([1, 2, 3]));
        c.theme_colors.set(Slot::Accent, Some([255, 128, 170]));
    });
    let custom = cfg.theme_colors;
    pick_own(&mut cfg, 2);
    assert_eq!((cfg.theme_colors.mode, cfg.theme_colors.get(Slot::Background)), (ColorMode::Accent, None), "a black picked over Dark on Light");
    assert_eq!(cfg.theme_colors.get(Slot::Accent), Some([255, 128, 170]));
    pick_own(&mut cfg, 1);
    assert_eq!(cfg.theme_colors, custom);
}

/// Matrix row 4: every way to mix two themes. What was taken is theirs, what wasn't is as it
/// was, the listener's picture is never lost, and one undo has all of it back.
#[test]
fn every_mix_takes_what_was_asked_and_loses_nothing() {
    let mut theirs = saved_look();
    theirs.colors = serde_json::from_value(json!({ "mode": "custom", "accent": "#00ffcc", "frost": 77 })).unwrap();
    theirs.motion.way = crate::hue::Way::Breathe;
    let mut was = plain();
    dress(&mut was);
    let mine = Look::of(&was);
    for bits in 0..32u8 {
        let taken: [bool; 5] = std::array::from_fn(|i| bits >> i & 1 == 1);
        let mut cfg = was.clone();
        remix(&mut cfg, &theirs, "00000000000000ab", taken);
        let now = Look::of(&cfg);
        let of = |p: Piece| if taken[p as usize] { &theirs } else { &mine };
        assert_eq!((now.backdrop, &now.media, now.colors.surface.frost), (of(Piece::Backdrop).backdrop, &of(Piece::Backdrop).media, of(Piece::Backdrop).colors.surface.frost), "{taken:?}");
        assert_eq!((now.theme, now.colors.get(Slot::Accent)), (of(Piece::Colors).theme, of(Piece::Colors).colors.get(Slot::Accent)), "{taken:?}");
        assert_eq!((now.feel, &now.font, now.motion), (of(Piece::Feel).feel, &of(Piece::Font).font, of(Piece::Motion).motion), "{taken:?}");
        assert!(there(&cfg).files().any(|f| Some(f) == mine.media.file()), "{taken:?}: the listener's picture is lost");
        // (Settled again, as any write after it does, it is the same.)
        edit(&mut cfg, |c| c.party_mode = true);
        assert_eq!(Look::of(&cfg), now, "{taken:?}");
        undo(&mut cfg);
        assert_eq!(Look::of(&cfg), mine, "{taken:?}");
    }
}

/// "Yours, on every theme" says each thing once it is set, and none before.
#[test]
fn what_is_set_is_said() {
    let mut cfg = plain();
    assert_eq!(there(&cfg).set(), []);
    let mut one = |change: fn(&mut Config), kind: Kind| {
        edit(&mut cfg, change);
        assert!(there(&cfg).set().contains(&kind), "{kind:?}");
    };
    one(|c| c.feel.radius = 2, Kind::Corners);
    one(|c| c.feel.gap = 14, Kind::Density);
    one(|c| c.feel.edge = Edge::Off, Kind::Borders);
    one(|c| c.feel.edges[0] = Some(Edge::Glow), Kind::Sections);
    one(|c| crate::fonts::put(c, Some("Sora")), Kind::Font);
    one(|c| c.theme_colors.surface.gloss = Some(1), Kind::Glass);
    one(|c| c.backdrop = Behind::Desktop, Kind::Backdrop);
    one(|c| (c.own_wallpaper, c.backdrop) = (media("x"), Behind::Media), Kind::Media);
}
