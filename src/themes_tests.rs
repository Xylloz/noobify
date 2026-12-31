use super::*;
use crate::media::{Kind, Taken};

/// One test at a time has the shelf, empty: they are all in one test profile.
pub(crate) fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let held = ONE.lock().unwrap_or_else(|e| e.into_inner());
    wiped();
    held
}

/// As on another computer: no saved themes, no copies, fresh settings of the look.
pub(crate) fn wiped() {
    for at in [folder(), own_wallpaper::folder()] {
        let _ = std::fs::remove_dir_all(at);
    }
    *SHELF.locked() = None;
    config::update(|c| {
        Look { theme: 1, ..Default::default() }.put(c);
        c.own_wallpaper = Default::default();
        (c.layers, c.layers_before) = Default::default();
        (c.saved_theme, c.look_before, c.kept_shelved) = Default::default();
    });
}

/// A picture of colour `v`, taken; no two alike.
fn picture(v: u8) -> Taken {
    let bytes = crate::media::webp(&image::RgbImage::from_pixel(16, 9, image::Rgb([v, 40, 90]))).unwrap();
    Taken { kind: Kind::WebP, moves: false, bytes }
}

fn copies() -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(own_wallpaper::folder()).into_iter().flatten().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

fn with(v: u8) -> Look {
    Look { theme: 8, backdrop: Behind::Media, media: OwnBackdrop::default().holding(&picture(v)).unwrap(), ..Default::default() }
}

/// A saved theme comes back whole: every part of the look, over whatever there was.
#[test]
fn a_saved_theme_puts_all_of_it_back() {
    let _alone = alone();
    let mut look = with(1);
    look.colors = serde_json::from_value(json!({ "mode": "accent", "accent": "#ff80aa", "frost": 10, "tint": 30, "guard": false })).unwrap();
    look.picture_colors = true;
    look.motion = ColorMotion { way: crate::hue::Way::Cycle, speed: 70, vivid: true };
    look.media.framing = own_wallpaper::Framing { follow: true, zoom: 1.5, focal: [0.25, 0.75] };
    look.media.react = crate::react::Reactions { kick: 2, wash: true, drift: true, energy: true, beats: crate::react::Beats::Two };
    let saved = create("  Rosy\n night ", look.clone()).unwrap();
    assert_eq!(saved.name, "Rosy night");
    *SHELF.locked() = None;
    assert_eq!(all().to_vec(), [saved.clone()], "from its file");
    wear(&Look { theme: 3, ..Default::default() }, "");
    assert_eq!(Look::of(&config::load()).theme, 3);
    wear(&saved.look, &saved.id);
    let cfg = config::load();
    assert_eq!(Look::of(&cfg), look);
    assert_eq!(own_wallpaper::live(), look.media);
    assert_eq!(picked(&cfg), Some((saved.clone(), false)));
    config::update(|c| c.color_motion.vivid = false);
    assert!(picked(&config::load()).unwrap().1, "changed since, and not said");
    // Without a picture of its own it leaves the listener's where it was.
    wear(&Look { theme: 2, ..Default::default() }, "");
    assert_eq!(config::load().own_wallpaper, look.media);
}

#[test]
fn themes_are_renamed_copied_and_deleted() {
    let _alone = alone();
    let a = create("Night", with(1)).unwrap();
    let b = create("night", with(1)).unwrap();
    assert_eq!(b.name, "night 2", "two of one name");
    duplicate(&a.id).unwrap();
    rename(&a.id, "NIGHT").unwrap();
    rename(&b.id, " Sea\u{202e}side ").unwrap();
    rename(&b.id, "   ").unwrap();
    assert_eq!(all().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["NIGHT", "Night 3", "Seaside"]);
    assert_eq!(copies().len(), 1, "one picture kept more than once");
    replace(&b.id, Look { theme: 4, ..Default::default() }).unwrap();
    assert_eq!(by_id(&b.id).unwrap().look.theme, 4);
    for s in all().iter() {
        delete(&s.id).unwrap();
    }
    delete("../../config").unwrap();
    assert!(all().is_empty() && copies().is_empty(), "{:?}", copies());
    assert_eq!(create("", Look::default()).unwrap().name, "My theme");
    assert_eq!(tidy_name(&"x".repeat(99)).len(), NAME_MOST);
}

/// Through many saves, switches, picks and deletes: after each, every copy a saved theme,
/// the settings or the way back names is there, and no other is.
#[test]
fn copies_are_kept_for_exactly_as_long_as_something_names_them() {
    let _alone = alone();
    let held = |step: &str| {
        let cfg = config::load();
        let mut needed: Vec<String> = all().iter().filter_map(|s| s.look.media.file().map(str::to_owned)).collect();
        needed.extend(cfg.own_wallpaper.file().map(str::to_owned));
        needed.extend(cfg.look_before.as_ref().and_then(|l| l.media.file()).map(str::to_owned));
        // (And the listener's own that waits beneath, now or before the last thing undone.)
        let layers = cfg.layers.as_deref().into_iter().chain(cfg.layers_before.as_deref().map(|b| &b.layers));
        needed.extend(layers.flat_map(|l| l.files()).map(str::to_owned));
        needed.sort();
        needed.dedup();
        assert_eq!(copies(), needed, "{step}");
    };
    let from = crate::store::test_run().join("picked.webp");
    let pick = |v: u8| {
        std::fs::write(&from, picture(v).bytes).unwrap();
        own_wallpaper::set(Some(&from)).unwrap();
    };
    let mut random = 12345u32;
    let mut roll = |n: u32| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 8) % n
    };
    let mut most = 0;
    for step in 0..160 {
        let shelf = all();
        let one = (!shelf.is_empty()).then(|| shelf[roll(shelf.len() as u32) as usize].clone());
        let what = roll(9);
        match (what, one) {
            (2 | 7 | 8, _) => drop(create("Mine", Look::of(&config::load())).unwrap()),
            (0 | 1, _) | (_, None) => pick(roll(12) as u8),
            (3, Some(s)) => wear(&s.look, &s.id),
            (4, Some(s)) => delete(&s.id).unwrap(),
            (5, Some(s)) => replace(&s.id, Look::of(&config::load())).unwrap(),
            (_, Some(s)) => {
                if roll(2) == 0 { duplicate(&s.id).unwrap() } else { own_wallpaper::set(None).unwrap() }
            }
        }
        held(&format!("step {step}, {what}"));
        most = most.max(copies().len());
    }
    assert!(most >= 4, "only {most} copies at a time: nothing was tried");
}

/// A saved theme that can't be read might name a copy: until it can be, none is removed.
#[test]
fn a_theme_that_cant_be_read_costs_nobody_their_picture() {
    let _alone = alone();
    let saved = create("Kept", with(1)).unwrap();
    let at = folder().join(format!("{}.json", saved.id));
    let whole = std::fs::read(&at).unwrap();
    for broken in [&b"{ half"[..], b"", br#"{"theme": 250}"#] {
        std::fs::write(&at, broken).unwrap();
        *SHELF.locked() = None;
        assert_eq!(files_named(), None);
        own_wallpaper::tidy(&own_wallpaper::one_at_a_time());
        assert_eq!(copies().len(), 1);
    }
    std::fs::write(&at, whole).unwrap();
    *SHELF.locked() = None;
    assert_eq!(all().to_vec(), [saved.clone()]);
    // (Notes of the listener's own in the folder are none of ours.)
    std::fs::write(folder().join("notes.json"), "x").unwrap();
    assert_eq!(files_named().map(|f| f.len()), Some(1));
    delete(&saved.id).unwrap();
    assert!(copies().is_empty() && folder().join("notes.json").exists());
}

/// Picking a saved theme leaves a way back to a look that was saved nowhere.
#[test]
fn a_look_not_saved_is_not_lost_to_a_saved_one() {
    let _alone = alone();
    let saved = create("Saved", Look { theme: 4, ..Default::default() }).unwrap();
    let mine = with(7);
    wear(&mine, "");
    wear(&saved.look, &saved.id);
    assert_eq!(config::load().look_before, Some(mine.clone()));
    assert_eq!(copies().len(), 1);
    wear(&mine, "");
    assert_eq!((Look::of(&config::load()), config::load().look_before), (mine, None));
}

/// Dusk, Moss and Nord, worn as this noobify is first opened, are on the shelf from then on,
/// once: deleted, they stay deleted.
#[test]
fn a_theme_no_longer_offered_is_shelved_once() {
    let _alone = alone();
    let nord = theme::now(10);
    config::update(|c| (c.theme, c.theme_colors) = (nord.theme, ThemeOverrides::default().over_kept(nord.kept)));
    shelve_kept();
    shelve_kept();
    let shelf = all();
    assert_eq!(shelf.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Nord"]);
    let nord = theme::THEMES.iter().find(|t| t.name == "Nord").unwrap().palette.unwrap();
    assert_eq!(shelf[0].look.swatch(), [nord.bg, nord.accent, nord.accent2]);
    delete(&shelf[0].id).unwrap();
    shelve_kept();
    assert!(all().is_empty());
}
