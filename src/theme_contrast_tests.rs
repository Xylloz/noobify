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
