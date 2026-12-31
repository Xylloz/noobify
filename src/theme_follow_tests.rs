//! "Match wallpaper colors": the accents take a picture's hues, and nothing else of the look
//! is another for it.

use super::*;
use crate::hue::to_oklch;
#[cfg(target_os = "linux")]
use crate::surface::Surface;

/// Everything of a look but its colours' hue, to the bit.
#[cfg(target_os = "linux")]
fn shape(r: &Rice) -> impl PartialEq + std::fmt::Debug {
    let p = &r.palette;
    let solid = [p.bg, p.base, p.tile, p.lit_tile, p.border, p.hover, p.text, p.dim, p.accent, p.accent2].map(|c| c.a());
    let behind = match &r.backdrop {
        None => "nothing",
        Some(Backdrop::Glow(_)) => "a glow",
        Some(Backdrop::Picture(_)) => "a picture",
    };
    let g = r.glass;
    ((solid, p.light(), p.black(), behind, r.custom), (g.frost, g.tint, g.gloss, g.guarded), [p.bg, p.base, p.border, p.hover, p.text, p.dim])
}

/// The looks a listener can have: the glass as it comes and as set, and colours of their own.
#[cfg(target_os = "linux")]
fn looks() -> Vec<(&'static str, ThemeOverrides)> {
    let mut accent = ThemeOverrides::none(ColorMode::Accent);
    accent.set(Slot::Accent, Some([255, 128, 170]));
    let mut custom = ThemeOverrides::none(ColorMode::Custom);
    custom.tile_alpha = Some(90);
    custom.set(Slot::Background, Some([20, 14, 22]));
    let mut tiles = ThemeOverrides::none(ColorMode::Custom);
    tiles.set(Slot::Tiles, Some([44, 30, 48]));
    let set = Surface { frost: Some(70), tint: Some(41), gloss: Some(55), guard: Some(true) };
    vec![("as it comes", ThemeOverrides::default()), ("glass set", ThemeOverrides { surface: set, ..Default::default() }), ("an accent picked", accent), ("all custom", custom), ("tiles picked", tiles)]
}

#[cfg(target_os = "linux")]
fn wallpaper(hue: f32) -> image::RgbImage {
    let (sky, sun) = (hsl(hue + 150.0, 0.4, 0.4), hsl(hue, 0.9, 0.55));
    image::RgbImage::from_fn(128, 72, |x, _| image::Rgb(if x < 90 { sky } else { sun }))
}

/// A wallpaper under each theme over the desktop, over Clear Glass and over their own
/// picture: with its colours matched and not, the look is the same but for its hues, and
/// with them matched the accents are the wallpaper's. (In a copy of the tests with a home and
/// a wallpaper of its own.)
#[cfg(target_os = "linux")]
#[test]
fn matching_the_wallpapers_colors_changes_nothing_but_the_accents_hue() {
    const HOME: &str = "NOOBIFY_FOLLOW_TEST";
    let name = "theme::follow_tests::matching_the_wallpapers_colors_changes_nothing_but_the_accents_hue";
    let Some(home) = std::env::var_os(HOME).map(PathBuf::from) else {
        let home = std::env::temp_dir().join(format!("noobify-follow-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".cache/wal")).unwrap();
        let run = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"]).env(HOME, &home).env("HOME", &home).env("NOOBIFY_TEST_GLASS", "1").output().unwrap();
        let _ = std::fs::remove_dir_all(&home);
        assert!(run.status.success(), "{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        return;
    };
    let mut seen = 0;
    for hue in (0..360).step_by(30) {
        let path = home.join(format!("{hue}.png"));
        wallpaper(hue as f32).save(&path).unwrap();
        std::fs::write(home.join(".cache/wal/wal"), path.to_str().unwrap()).unwrap();
        for n in LISTED {
            for behind in [Behind::Glass, Behind::Desktop] {
                assert_eq!(behind.ground(n), if behind == Behind::Glass { Ground::Glass } else { Ground::Wallpaper });
                for (what, colors) in looks() {
                    let at = format!("{} over {behind:?}, {what}, a wallpaper at {hue}", theme(n).name);
                    let (off, on) = (compute_as(n, behind, false, &colors), compute_as(n, behind, true, &colors));
                    assert_eq!(shape(&on), shape(&off), "{at}");
                    if what == "tiles picked" || what == "all custom" {
                        assert_eq!((on.palette.tile, on.palette.lit_tile), (off.palette.tile, off.palette.lit_tile), "{at}: theirs stay theirs");
                    }
                    if behind == Behind::Glass {
                        assert!(on.backdrop.is_none() && on.palette.base.a() < 255, "{at}: seen through");
                    }
                    if what == "an accent picked" {
                        assert_eq!(on.palette.accent, off.palette.accent, "{at}: theirs stays theirs");
                    } else {
                        let want = to_oklch(rgb(hsl(hue as f32, 0.9, 0.55)))[2];
                        let got = to_oklch(on.palette.accent);
                        // (White or black has no hue to have.)
                        let off_by = (got[2] - want + 540.0).rem_euclid(360.0) - 180.0;
                        assert!(got[1] < 0.02 || off_by.abs() < 25.0, "{at}: {:?} is at {} for {want}", on.palette.accent, got[2]);
                        seen += usize::from(got[1] >= 0.02);
                    }
                }
            }
        }
    }
    assert!(seen > 400, "the accents have a colour: {seen}");
    // Seen through and not drawn, the wallpaper is watched for another while it is followed.
    for follow in [true, false] {
        crate::config::update(|c| (c.theme, c.backdrop, c.picture_colors) = (6, Behind::Glass, follow));
        assert_eq!(picture_path(), follow.then(|| home.join("330.png")), "followed: {follow}");
    }
}

/// Every hue there is, on every theme listed over the glass and over black, grey, white and
/// split pictures: the accents read at 4.5:1 on the tiles as they are drawn and are the
/// theme's own lightness where that reads, the tiles are never more solid for it, and only
/// the tiles' tint and the accents are other colours at all.
#[test]
fn accents_of_every_hue_read_on_every_theme() {
    let flat = |v: u8| image::RgbImage::from_pixel(64, 36, image::Rgb([v; 3]));
    let split = image::RgbImage::from_fn(64, 36, |x, _| image::Rgb([if x < 32 { 0 } else { 255 }; 3]));
    let grounds = [None, Some(flat(0)), Some(flat(128)), Some(flat(255)), Some(split)];
    let (mut least, mut kept, mut all) = (f32::MAX, 0, 0);
    for n in LISTED {
        for img in &grounds {
            let ground = if img.is_none() { Ground::Glass } else { Ground::Wallpaper };
            let own = theme(n).palette.unwrap().over_ground(ground);
            let backdrop = img.as_ref().map(colors_tests::picture_of);
            let under = grounds_under(&own, backdrop.as_ref(), &own_glass(ground));
            for by in 0..360 {
                let h = by as f32;
                let p = own.in_hues([(h + 200.0, 0.4), (h, 0.9), (h + 60.0, 0.6)], &under).tinted((h + 200.0, 0.4), &under);
                let at = format!("{} over {ground:?} at {by}", theme(n).name);
                assert_eq!(Palette { tile: own.tile, lit_tile: own.lit_tile, accent: own.accent, accent2: own.accent2, ..p }, own, "{at}");
                assert_eq!((p.base.a(), p.tile.a(), p.lit_tile.a(), p.light()), (own.base.a(), own.tile.a(), own.lit_tile.a(), own.light()), "{at}");
                let (drawn, was) = (p.floor_tile(&under), own.floor_tile(&under));
                assert!(drawn.a() <= was.a(), "{at}: the glass is no more solid, {} after {}", drawn.a(), was.a());
                for c in [p.accent, p.accent2] {
                    for g in &under {
                        let ratio = contrast(c, over(drawn, *g));
                        assert!(ratio >= TEXT_CONTRAST, "{at}: {c:?} at {ratio:.2}:1");
                        least = least.min(ratio);
                    }
                }
                all += 1;
                kept += usize::from((to_oklch(p.accent)[0] - to_oklch(own.accent)[0]).abs() < 0.02);
                let [r, g, b, _] = p.tile.to_srgba_unmultiplied();
                let [was_r, was_g, was_b, _] = own.tile.to_srgba_unmultiplied();
                let (now, was) = (to_oklch(Color32::from_rgb(r, g, b)), to_oklch(Color32::from_rgb(was_r, was_g, was_b)));
                assert!((now[0] - was[0]).abs() < 0.02 && now[1] < was[1].max(0.012) + 0.02, "{at}: a tint is a tint, {now:?} for {was:?}");
            }
        }
    }
    assert!(own_black_stays_black());
    assert!(kept * 2 > all, "most are as light as the theme's own: {kept} of {all}");
    eprintln!("every hue on every theme: least contrast {least:.2}:1, {kept} of {all} accents at the theme's own lightness");
}

fn own_over(n: u8) -> Palette {
    theme(n).palette.unwrap().over_ground(Ground::Media)
}

fn own_black_stays_black() -> bool {
    let p = MIDNIGHT.over_ground(Ground::Glass);
    let q = p.tinted((20.0, 0.9), &grounds_under(&p, None, &surface::CLEAR));
    q.bg == Color32::BLACK && q.tile == p.tile
}

/// A picture without colour, or none, leaves the theme as it is.
#[test]
fn a_grey_wallpaper_leaves_the_theme_its_own_colors() {
    let grey = image::RgbImage::from_fn(64, 36, |x, _| image::Rgb([(x * 4) as u8; 3]));
    assert_eq!(hues_of(&grey), None);
    for n in LISTED {
        assert_eq!(shown_in(n, Behind::Media, &ThemeOverrides::default()), own_over(n));
        assert_eq!(shown_over(n, Behind::Media, &ThemeOverrides::default(), &grey), own_over(n));
    }
}
