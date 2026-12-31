use super::*;
use crate::feel::{Edge, GAP_MOST, RADIUS_MOST, SOLID, WIDTH};

fn plain() -> Config {
    let mut cfg = Config { theme: 1, backdrop: Behind::Theme, ..Config::default() };
    layers::settle(&mut cfg);
    cfg
}

fn doc_of(cfg: &Config) -> Doc {
    doc(cfg, theme::shown_in(cfg.theme, cfg.backdrop, &theme::ThemeOverrides::default()))
}

/// Types `change` into the text of `cfg`, and puts it in its settings.
fn typed(cfg: &mut Config, change: impl FnOnce(&mut Value)) -> Notes {
    let from = doc_of(cfg);
    let mut to = Value::Object(from.clone());
    change(&mut to);
    let to = read(&to.to_string()).unwrap();
    let notes = put(cfg, &from, &to);
    layers::settle(cfg);
    notes
}

fn look(cfg: &Config) -> Look {
    Look::of(cfg)
}

/// Matrix row 2: what a chip sets is in the text, and what is typed is what the chips show.
#[test]
fn the_text_and_the_switches_say_the_same() {
    let mut cfg = plain();
    // Chips to text.
    cfg.feel = Feel { radius: 16, gap: 14, edge: Edge::Glow, ..cfg.feel };
    cfg.feel.edges[1] = Some(Edge::Off);
    cfg.feel.solid[4] = Some(45);
    fonts::put(&mut cfg, Some("Inter"));
    cfg.theme_colors.surface.frost = Some(12);
    cfg.party_mode = true;
    layers::settle(&mut cfg);
    let said = Value::Object(doc_of(&cfg));
    assert_eq!((&said["radius"], &said["gap"], &said["border"], &said["borders"]["left"], &said["opacity"]["bar"]), (&json!(16), &json!(14), &json!("glow"), &json!("off"), &json!(45)));
    assert_eq!((&said["font"], &said["glass"]["frost"], &said["party_mode"]), (&json!("Inter"), &json!(12), &json!(true)));
    // And text to chips.
    let notes = typed(&mut cfg, |v| {
        v["radius"] = 2.into();
        v["borders"]["left"] = Value::Null;
        v["borders"]["right"] = "subtle".into();
        v["font"] = "Sora".into();
        v["glass"]["tint"] = 40.into();
        v["colors"]["accent"] = "#ff80aa".into();
        v["party_mode"] = false.into();
    });
    assert_eq!(notes, Notes::new());
    assert_eq!((cfg.feel.radius, cfg.feel.gap, cfg.feel.edge), (2, 14, Edge::Glow), "what wasn't typed is another");
    assert_eq!((cfg.feel.edges, cfg.feel.solid[4]), ([None, None, None, Some(Edge::Subtle), None], Some(45)));
    assert_eq!((fonts::picked(&cfg).as_deref(), cfg.party_mode), (Some("Sora"), false));
    assert_eq!((cfg.theme_colors.surface.frost, cfg.theme_colors.surface.tint), (Some(12), Some(40)));
    assert_eq!((cfg.theme_colors.mode, cfg.theme_colors.get(Slot::Accent)), (ColorMode::Accent, Some([255, 128, 170])));
    // Written and read back it changes nothing at all.
    let was = (look(&cfg), cfg.layers.clone());
    let from = doc_of(&cfg);
    assert_eq!(read(&text(&from)).unwrap(), from, "a part of it isn't in the text");
    put(&mut cfg, &from, &read(&text(&from)).unwrap());
    layers::settle(&mut cfg);
    assert_eq!((look(&cfg), cfg.layers.clone()), was);
}

/// Something else changed while the text was open stays, whatever is typed next.
#[test]
fn typing_changes_only_what_was_typed() {
    let mut cfg = plain();
    let from = doc_of(&cfg);
    cfg.feel.gap = 4;
    fonts::put(&mut cfg, Some("Rubik"));
    cfg.color_motion.way = Way::Cycle;
    layers::settle(&mut cfg);
    let mut to = from.clone();
    to.insert("radius".into(), 20.into());
    put(&mut cfg, &from, &to);
    assert_eq!((cfg.feel.radius, cfg.feel.gap, fonts::picked(&cfg).as_deref(), cfg.color_motion.way), (20, 4, Some("Rubik"), Way::Cycle));
}

/// Taken out of the text, a part is the theme's own again.
#[test]
fn what_is_taken_out_is_the_themes_own() {
    let mut cfg = plain();
    let base = look(&cfg);
    typed(&mut cfg, |v| {
        *v = json!({ "theme": v["theme"], "radius": 20, "gap": 2, "border": "off", "border_width": 3, "borders": { "top": "glow" }, "opacity": { "bar": 30 }, "colors": { "bg": "#112233", "glow": 10 }, "font": "Inter", "glass": { "backdrop": "desktop", "frost": 5 }, "motion": { "way": "cycle", "speed": 80, "vivid": true } });
    });
    assert_eq!((cfg.feel.radius, cfg.feel.edges[0], cfg.feel.solid[4], cfg.theme_colors.mode, cfg.backdrop), (20, Some(Edge::Glow), Some(30), ColorMode::Custom, Behind::Desktop));
    typed(&mut cfg, |v| *v = json!({}));
    assert_eq!(look(&cfg), base);
    assert_eq!(layers::there(&cfg).set(), []);
}

/// Another theme typed is the one beneath; the rest stays.
#[test]
fn a_theme_typed_goes_beneath() {
    let mut cfg = plain();
    typed(&mut cfg, |v| v["radius"] = 3.into());
    let notes = typed(&mut cfg, |v| v["theme"] = theme::theme(2).name.into());
    assert_eq!((cfg.theme, cfg.feel.radius, notes), (2, 3, vec![]));
    let notes = typed(&mut cfg, |v| v["theme"] = "Nowhere".into());
    assert!(cfg.theme == 2 && notes[0].starts_with("theme is one of"), "{notes:?}");
}

/// Whatever stands anywhere in the text, nothing panics and what comes of it is in bounds.
#[test]
fn nothing_typed_is_out_of_bounds() {
    let wild = [json!(1e308), json!(-1e308), json!(-1), json!(u64::MAX), json!(0.5), json!("\u{202e}\0x"), json!("#ggg"), json!("#12345678"), json!(""), json!([[[]]]), json!({ "a": { "b": 1 } }), json!(true), json!(null), json!("x".repeat(9000)), json!("../../etc/font.ttf"), json!("https://evil.example/x.ttf")];
    let whole = Value::Object(doc_of(&plain()));
    let mut places: Vec<String> = whole.as_object().unwrap().keys().map(|k| format!("/{k}")).collect();
    for key in ["borders", "opacity", "colors", "glass", "motion"] {
        places.extend(whole[key].as_object().unwrap().keys().map(|k| format!("/{key}/{k}")));
    }
    assert!(places.len() > 35, "{places:?}");
    for at in &places {
        for v in &wild {
            let mut cfg = plain();
            let was = look(&cfg);
            let notes = typed(&mut cfg, |doc| *doc.pointer_mut(at).unwrap() = v.clone());
            let now = look(&cfg);
            let f = now.feel;
            assert!(f.radius <= RADIUS_MOST && f.gap <= GAP_MOST && WIDTH.contains(&f.width) && f.solid.iter().flatten().all(|s| SOLID.contains(s)), "{at} {v}: {f:?}");
            let glass = now.colors.surface;
            assert!(glass.frost.is_none_or(|n| n <= MOST) && glass.tint.is_none_or(|n| n <= TINT_MOST) && glass.gloss.is_none_or(|n| n <= MOST), "{at} {v}: {glass:?}");
            assert!(now.colors.tile_alpha.is_none_or(|a| TILE_ALPHA.contains(&a)) && now.colors.glow.is_none_or(|g| g <= GLOW_MOST) && SPEEDS.contains(&now.motion.speed), "{at} {v}");
            assert!(now.font.as_deref().is_none_or(|f| !f.contains(['/', '\\', ':'])), "{at} {v}: {:?}", now.font);
            assert!(notes.len() <= NOTES && (!notes.is_empty() || now != was || now == was), "{notes:?}");
            if v.is_array() {
                assert!(!notes.is_empty(), "{at}: a list there and not a word of it");
            }
            // (What came of it is text that reads.)
            assert!(read(&text(&doc_of(&cfg))).is_ok(), "{at} {v}");
        }
    }
}

/// Text cut off anywhere is wrong at a line it has, says why, and changes nothing.
#[test]
fn text_that_does_not_read_says_where() {
    let whole = text(&doc_of(&plain()));
    let lines = whole.lines().count();
    for (at, _) in whole.char_indices().filter(|(i, _)| *i < whole.trim_end().len() - 1) {
        let wrong = read(&whole[..at]).unwrap_err();
        assert!((1..=lines).contains(&wrong.line) && !wrong.why.is_empty() && !wrong.why.contains(" at line "), "{wrong:?}");
    }
    let broken = whole.replacen("\"gap\": 8", "\"gap\": eight", 1);
    assert_eq!(read(&broken).unwrap_err().line, 4, "{broken}");
    for not in ["", "[]", "7", "null", "\"x\"", &"[".repeat(5000), &" ".repeat(MOST_LONG + 1)] {
        assert!(read(not).is_err());
    }
}
