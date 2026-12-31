use super::*;
use eframe::egui::{FontFamily, FontId};
use eframe::epaint::text::{Fonts, TextOptions};

fn nerd() -> FontRef<'static> {
    FontRef::new(theme::JETBRAINS).unwrap()
}

/// What the others go by is what the usual font measures.
#[test]
fn the_usual_font_is_the_measure() {
    let s = shape(&nerd(), LocationRef::default()).unwrap();
    println!("{s:?}");
    assert!((s.ink - INK).abs() < 0.004, "{}", s.ink);
    assert!(CAPITALS.contains(&s.capital) && s.wide <= WIDE_MOST, "{s:?}");
    assert_eq!(heft(s.ink), 1.0);
}

/// `words` laid out by egui in `data` alone, with what stands in behind it.
fn all_with(name: &str, fitted: [Option<Fitted>; 2]) -> Fonts {
    let (fonts, _) = theme::fonts_with(1, Some(fitted));
    assert!(fonts.font_data.len() > 1, "{name}");
    Fonts::new(TextOptions::default(), fonts)
}

/// A font with signs of its own where noobify's icons are has none there, and all else it had:
/// the notes on the Lyrics button were four boxes in one.
#[test]
fn no_font_draws_over_the_icons() {
    let was = nerd().charmap().mappings().collect::<Vec<_>>();
    let icon = |c: u32| ICONS.iter().any(|i| i.contains(&c));
    assert!(was.iter().filter(|(c, _)| icon(*c)).count() > 9000, "nothing here to cut");
    for data in [fitted(theme::JETBRAINS, 0, None).unwrap().data, iconless(FontData::from_static(theme::JETBRAINS))] {
        let font = FontRef::from_index((*data.font).as_ref(), data.index).unwrap();
        let left: Vec<_> = was.iter().filter(|(c, _)| font.charmap().map(*c).is_some()).collect();
        assert_eq!(left, was.iter().filter(|(c, _)| !icon(*c)).collect::<Vec<_>>());
        assert!(left.iter().all(|(c, id)| font.charmap().map(*c) == Some(*id)));
    }
}

/// Matrix row 3: each of the five that come with noobify, and every other shape a font can
/// have, is as tall as the rows are made for and its capitals are in the middle of them.
#[test]
fn every_font_sits_in_the_rows_as_the_usual_one_does() {
    let odd = [(0.4, 0.3, 0.05, [2.0, 1.0, 0.5]), (1.4, 1.1, 0.5, [0.2, 0.1, 0.0]), (0.7, 2.5, 0.3, [0.9, 0.3, 0.0]), (0.21, 0.1, 0.01, [40.0, 40.0, 40.0]), (0.72, 0.6, 0.26, [-3.0, -1.0, 0.0])];
    let mut shapes: Vec<(String, Shape)> = odd.iter().map(|(capital, wide, ink, line)| (format!("{capital}"), Shape { em: 1000.0, capital: *capital, wide: *wide, ink: *ink, line: *line })).collect();
    for b in &BUNDLED {
        for (n, bytes) in [b.regular, b.bold].into_iter().enumerate() {
            let font = FontRef::new(bytes).unwrap();
            let at = at_weight(&font, b.axis.map(|a| a[n]));
            shapes.push((b.name.into(), shape(&font, LocationRef::from(&at)).unwrap()));
        }
    }
    for (name, s) in shapes {
        let f = fit(&s);
        let (row, capital, wide) = ((f.ascent + f.descent) * f.scale, s.capital * f.scale, s.wide * f.scale);
        assert!(row >= ROW.start() - 0.001 && row <= ROW.end() + 0.001, "{name}: a row {row} high");
        assert!(wide <= WIDE_MOST + 0.001 && capital <= CAPITALS.end() + 0.001, "{name}: {capital} by {wide}");
        // (As much over the capitals as under the line they stand on.)
        assert!((f.ascent - s.capital - f.descent).abs() < 0.001, "{name}: {f:?}");
        assert!((0.42..=1.0).contains(&heft(s.ink)));
    }
}

/// As egui draws them: the words of a row are no higher than the usual font's by more than a
/// point or two, no wider than its rows are made for, and the letters of every script and
/// the pictures are there all the same.
#[test]
fn every_font_is_drawn_within_its_row_with_every_script_and_icon() {
    let words = ["Hamburgefonstiv Ag\u{c5}j", "\u{66f2}\u{306e}\u{30bf}\u{30a4}\u{30c8}\u{ed55}\u{ad6d}\u{c5b4}", "\u{1f3b5}\u{2764}", "\u{f04b}\u{f051}\u{f001}"];
    let mut usual = Fonts::new(TextOptions::default(), theme::fonts_with(1, None).0);
    let size = |fonts: &mut Fonts, text: &str, family: &FontFamily| fonts.with_pixels_per_point(1.0).layout_no_wrap(text.into(), FontId::new(13.0, family.clone()), egui::Color32::WHITE).size();
    let bold = FontFamily::Name("bold".into());
    for name in bundled() {
        let mut fonts = all_with(name, load(name).unwrap());
        for family in [FontFamily::Proportional, bold.clone()] {
            for (n, text) in words.into_iter().enumerate() {
                // (What this computer's fonts have: a letter none of them has is a box.)
                let id = FontId::new(13.0, family.clone());
                let text: String = text.chars().filter(|c| usual.with_pixels_per_point(1.0).has_glyph(&id, *c)).collect();
                let text = text.as_str();
                assert!(text.chars().all(|c| fonts.with_pixels_per_point(1.0).has_glyph(&id, c)), "{name} {family:?}: {text}");
                if text.is_empty() {
                    assert!(n == 1 || n == 2, "{name} {family:?}: noobify's own font has all of {n}");
                    continue;
                }
                // (A font can have a heart of its own, wider than the one that stands in.)
                let most = if n == 0 { 1.1 } else { 1.3 };
                let (its, own) = (size(&mut fonts, text, &family), size(&mut usual, text, &family));
                assert!((its.y - own.y).abs() <= 2.0 && its.x <= own.x * most && its.x > 4.0, "{name} {family:?} {text}: {its} beside {own}");
            }
            // Icons are noobify's own: the same, to the pixel, in any font.
            assert_eq!(size(&mut fonts, words[3], &family).x, size(&mut usual, words[3], &family).x, "{name}: icons");
            for c in ['\u{f04b}', 'A', '\u{e9}'] {
                assert!(fonts.with_pixels_per_point(1.0).has_glyph(&FontId::new(13.0, family.clone()), c), "{name} {c}");
            }
        }
        // What asks for trust is in the usual one, to the letter.
        let trust = FontFamily::Name(theme::TRUSTED.into());
        assert_eq!(size(&mut fonts, words[0], &trust), size(&mut usual, words[0], &FontFamily::Proportional), "{name}");
    }
}

/// What asks for trust says so in the built-in font, titles and digits too, and only there.
#[test]
fn what_asks_for_trust_is_in_the_built_in_font() {
    let ctx = egui::Context::default();
    let mut ctx_fonts = theme::fonts_with(1, load("Nunito")).0;
    let trusted = &ctx_fonts.families[&FontFamily::Name(theme::TRUSTED.into())];
    let first = &ctx_fonts.font_data[&trusted[0]];
    assert!((*first.font).as_ref() == theme::JETBRAINS, "another font leads it");
    assert!(!trusted.iter().any(|f| ctx_fonts.families[&FontFamily::Proportional].first() == Some(f)), "the picked font is among it");
    ctx_fonts.families.entry(FontFamily::Name("bold".into())).or_default();
    ctx.set_fonts(ctx_fonts);
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let own = FontFamily::Name(theme::TRUSTED.into());
        theme::trusted(ui, |ui| {
            assert!(ui.style().text_styles.values().all(|f| f.family == own));
            assert_eq!([theme::font(12.0).family, theme::mono(12.0).family, theme::bold()], [own.clone(), own.clone(), own.clone()]);
        });
        assert_eq!((theme::font(12.0).family, theme::bold()), (FontFamily::Proportional, FontFamily::Name("bold".into())), "left on after it");
        assert!(ui.style().text_styles.values().all(|f| f.family != own));
    });
    out.textures_delta.clear();
}

/// A thin font is drawn heavier, the thinner the more, and none lighter.
#[test]
fn a_thin_font_is_drawn_heavier() {
    let steps: Vec<f32> = (0..=40).map(|n| heft(n as f32 / 100.0)).collect();
    assert!(steps.windows(2).all(|w| w[0] <= w[1]) && steps[0] == 0.42 && steps[40] == 1.0, "{steps:?}");
    assert!(heft(INK * 0.5) < 0.75, "half as heavy as the usual one is thin");
    // Sora at its thinnest is a hairline; at the weight it is set in it isn't.
    let font = FontRef::new(font!("Sora")).unwrap();
    let ink = |w: f32| shape(&font, LocationRef::from(&at_weight(&font, Some(w)))).unwrap().ink;
    println!("Sora: {} at 100, {} at 400", ink(100.0), ink(400.0));
    assert!(heft(ink(100.0)) < heft(ink(400.0)) - 0.1);
}

/// A file cut short, filled with anything or no font at all is passed over, and none of it
/// panics.
#[test]
fn a_damaged_font_is_passed_over() {
    let dir = crate::store::test_run().join("fonts-damaged");
    std::fs::create_dir_all(dir.join("deep/er")).unwrap();
    let good = font!("Inter-Regular");
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut dice = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    for n in 0..160 {
        let mut bytes = good[..if n % 2 == 0 { good.len() } else { dice() % good.len() }].to_vec();
        for _ in 0..1 + dice() % 60 {
            // (Half in the tables' own list, where it does most.)
            let reach = if dice() % 2 == 0 { 400.min(bytes.len()) } else { bytes.len() };
            if reach > 0 {
                let at = dice() % reach;
                bytes[at] = dice() as u8;
            }
        }
        let _ = fitted(&bytes, (n % 3) as u32, (n % 5 == 0).then_some(500.0));
        std::fs::write(dir.join(format!("{n}.ttf")), &bytes).unwrap();
    }
    std::fs::write(dir.join("empty.otf"), b"").unwrap();
    std::fs::write(dir.join("many.ttc"), [b"ttcf\0\x01\0\0\xff\xff\xff\xff".as_slice(), &[0xff; 200]].concat()).unwrap();
    std::fs::write(dir.join("deep/er/Good.TTF"), good).unwrap();
    std::fs::write(dir.join("Good.txt"), good).unwrap();
    let found = families_in(&[dir.clone(), dir.clone(), dir.join("nowhere")]);
    let whole = found.iter().find(|f| f.name == "Inter").expect("the whole one, in a folder in a folder");
    assert!(whole.faces.iter().filter(|f| f.path.ends_with("Good.TTF")).count() == 1, "read twice");
    assert!(found.iter().all(|f| tidy(&f.name).as_deref() == Some(&f.name)));
}

/// A name is only ever a name.
#[test]
fn a_font_is_only_a_name() {
    for name in ["Inter", "Yu Gothic UI", "\u{30d2}\u{30e9}\u{30ae}\u{30ce}\u{89d2}\u{30b4}", "Source Sans 3", "O'Hare (Text)"] {
        assert_eq!(tidy(&format!(" {name} ")).as_deref(), Some(name));
    }
    for not in ["", "  ", "..", "../Inter", "C:/f.ttf", "\\\\host\\f", "https://x/y.ttf", "a\nb", "\u{202e}x", "a:b", "...", &"x".repeat(61)] {
        assert_eq!(tidy(not), None, "{not}");
    }
    let mut cfg = Config::default();
    for (name, number, kept) in [(Some("Segoe UI"), 0, ""), (Some("jetbrains mono"), 1, ""), (Some("Bahnschrift"), 3, ""), (Some("Inter"), 1, "Inter"), (Some("C:/x.ttf"), 1, ""), (None, 1, "")] {
        put(&mut cfg, name);
        assert_eq!((cfg.font, cfg.font_name.as_str()), (number, kept), "{name:?}");
    }
}

/// A font that isn't here: none to load, and what is said of it is its name.
#[test]
fn a_font_that_is_not_here_is_missed() {
    let was = FOUND.locked().replace(Arc::new(Vec::new()));
    assert!(load("Not A Font Anyone Has").is_none());
    assert!(is_built_in("inter") && is_built_in(USUAL) && !is_built_in("Not A Font Anyone Has"));
    let ctx = egui::Context::default();
    // (By settings of its own: the other tests' are left as they are.)
    let kept = config::load().font_name;
    let picked = |name| {
        let mut cfg = Config::default();
        put(&mut cfg, Some(name));
        cfg
    };
    install_as(&ctx, picked("Not A Font Anyone Has"));
    assert_eq!(stands_in().as_deref(), Some("Not A Font Anyone Has"));
    assert_eq!(config::load().font_name, kept, "the settings are written");
    install_as(&ctx, picked("Outfit"));
    assert_eq!(stands_in(), None);
    install(&ctx);
    *FOUND.locked() = was;
}

/// Each font built in says it may be, in the file that goes with noobify.
#[test]
fn the_fonts_built_in_have_their_license_with_them() {
    let license = include_str!("../assets/fonts/OFL.txt");
    let notes = include_str!("../package.sh");
    for name in bundled() {
        assert!(license.contains(&format!("The {name} Project Authors")), "{name}");
        assert!(notes.contains(name), "{name} isn't in LICENSES.txt");
    }
    assert!(license.contains("SIL OPEN FONT LICENSE Version 1.1") && notes.contains("assets/fonts/OFL.txt"));
}
