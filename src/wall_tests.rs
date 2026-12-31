use super::*;
use crate::theme::Behind;

fn folder(name: &str) -> PathBuf {
    let at = crate::store::test_run().join("walls").join(name);
    let _ = std::fs::remove_dir_all(&at);
    std::fs::create_dir_all(&at).unwrap();
    at
}

/// A project of Wallpaper Engine's at `at`.
fn project(at: &Path, more: Value) {
    std::fs::create_dir_all(at).unwrap();
    std::fs::write(at.join("project.json"), more.to_string()).unwrap();
}

const WORKSHOP: &str = "steamapps/workshop/content/431960";
const ENGINE: &str = "steamapps/common/wallpaper_engine";

/// One from the Workshop and one that comes with it are named by number and by name alone;
/// one of the listener's own is only told of, until it has a number.
#[test]
fn a_wallpaper_is_known_by_where_it_is() {
    let steam = folder("known");
    let at = |sub: &str, v: Value| {
        project(&steam.join(sub), v);
        of_project(&steam.join(sub))
    };
    let shared = |now: Now| if let Now::Shared(w) = now { w } else { panic!("{now:?} is shared") };
    let sky = shared(at(&format!("{WORKSHOP}/1234567890"), json!({ "title": "Quiet sky" })));
    assert_eq!(sky.json(), json!({ "workshop_id": "1234567890", "title": "Quiet sky" }));
    assert_eq!(sky.page().as_deref(), Some("https://steamcommunity.com/sharedfiles/filedetails/?id=1234567890"));
    let stock_ = shared(at(&format!("{ENGINE}/projects/defaultprojects/razer_bedroom-2"), json!({ "title": "Bedroom" })));
    assert_eq!((stock_.json(), stock_.page()), (json!({ "default": "razer_bedroom-2", "title": "Bedroom" }), None));
    // The listener's own: neither the folder nor anything on the way to it is in what is said.
    let own = format!("{ENGINE}/projects/myprojects/secret holiday");
    assert_eq!(at(&own, json!({ "title": "My loop" })), Now::Local("My loop".into()));
    assert_eq!(at(&own, json!({})), Now::Local("Untitled".into()));
    assert_eq!(local_note("My loop"), "Your wallpaper won't be sent. \u{201c}My loop\u{201d} is a Wallpaper Engine project on this computer alone, and neither it nor its folder goes along: only the theme itself does. To link the wallpaper too, publish it to Steam Workshop first.");
    assert_eq!(shared(at(&own, json!({ "title": "Out", "workshopid": "77" }))).json(), json!({ "workshop_id": "77", "title": "Out" }));
    for odd in ["../../x", "-1", "+5", "0", "007", "12a", "", "99999999999999999999999"] {
        assert_eq!(at(&own, json!({ "title": "Out", "workshopid": odd })), Now::Local("Out".into()), "{odd}");
    }
    // As Windows says a path; and a folder that is only called something like it.
    let windows = |p: &str| of_project(Path::new(p));
    assert_eq!(windows(r"D:\Steam\SteamApps\Workshop\Content\431960\42"), Now::Shared(Wall { from: From::Workshop(42), title: "Untitled".into() }));
    for local in ["C:/Pictures/42", "C:/content/431960/42", "D:/steamapps/workshop/content/99/42", "D:/workshop/content/431960/not-a-number", "C:/x/defaultprojects/a", "D:/wallpaper_engine/projects/defaultprojects/a b"] {
        assert_eq!(windows(local), Now::Local("Untitled".into()), "{local}");
    }
}

/// What a theme from anyone says its wallpaper is: digits, or a plain name, or nothing.
#[test]
fn a_strangers_wallpaper_is_a_number_or_a_plain_name() {
    for bad in ["", "0", "012", "-1", "+1", " 1", "1 ", "1.0", "0x10", "1e3", "\u{661}\u{662}", "../1", "1/../2", "1\\..", "1&x", "1?a=b", "184467440737095516160", "javascript:1"] {
        assert_eq!(Wall::read(&json!({ "workshop_id": bad, "title": "x" })), None, "{bad:?}");
    }
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", "a b", "a.b", "C:", "%2e%2e", "caf\u{e9}", "a\0", "-\n", &"x".repeat(65)] {
        assert_eq!(Wall::read(&json!({ "default": bad, "title": "x" })), None, "{bad:?}");
    }
    for bad in [json!({ "workshop_id": 5 }), json!({ "workshop_id": "5", "default": "a" }), json!({ "title": "x" }), json!("5"), json!(null), json!({ "workshop_id": ["5"] }), json!({ "file": "x", "url": "y" })] {
        assert_eq!(Wall::read(&bad), None, "{bad}");
    }
    for good in [json!({ "workshop_id": "5", "title": "x" }), json!({ "default": "A_b-9", "title": "x" })] {
        assert_eq!(Wall::read(&good).unwrap().json(), good);
    }
    // A title leads nowhere, whatever it is, and is no reason to turn a theme down.
    for (title, shown) in [("NieR:Automata", "NieR: Automata"), ("AC/DC blue", "AC/DC blue"), ("https://evil.example/x night", "night"), ("C:\\Users\\me\\x", "Untitled"), ("<b>Bold</b> sky", "Bold sky"), ("\u{202e}yks\u{0}", "yks"), ("", "Untitled")] {
        let wall = Wall::read(&json!({ "workshop_id": "5", "title": title })).unwrap();
        assert_eq!(wall.title, shown);
        assert!(!crate::pack::leads_out(&wall.json()), "{title}");
    }
}

/// Up to 140 letters of plain words on one line.
#[test]
fn a_note_is_plain_words_and_no_longer_than_it_may_be() {
    assert_eq!(tidy_note(&"\u{e9}".repeat(500)).chars().count(), 140);
    assert_eq!(tidy_note(&"a ".repeat(200)).chars().count(), 139, "no space at its end");
    for (note, shown) in [
        ("Best\n at\t night\r\n", "Best at night"),
        ("a\u{202e}b\u{2066}c\u{200b}d\u{feff}e\u{0}f\u{7f}g\u{e0041}h", "abcdefgh"),
        ("<script>alert(1)</script>hi", "alert(1)hi"),
        ("<<b>script>hi", "hi"),
        ("a <img src=x onerror=y", "a img src=x onerror=y"),
        ("I <3 this, 5 > 4", "I <3 this, 5 > 4"),
        ("   ", ""),
    ] {
        let tidied = tidy_note(note);
        assert_eq!(tidied, shown, "{note:?}");
        assert_eq!(tidy_note(&tidied), tidied, "tidied again it is the same");
    }
}

/// One pass takes out what looking again from the start after each tag did, for every short
/// text there is of what matters to it.
#[test]
fn tags_go_in_one_pass_as_they_did_in_many() {
    let many = |words: &str| {
        let mut plain = words.to_owned();
        while let Some(at) = (0..plain.len()).find(|&at| plain[at..].starts_with('<') && plain[at + 1..].starts_with(['b', '/', '!'])) {
            let end = plain[at..].find('>').map_or(at + 1, |n| at + n + 1);
            plain.replace_range(at..end, "");
        }
        plain
    };
    const OF: [char; 6] = ['<', '>', 'b', '/', ' ', '5'];
    for long in 0..=6u32 {
        for n in 0..OF.len().pow(long) {
            let words: String = (0..long).map(|i| OF[n / OF.len().pow(i) % OF.len()]).collect();
            assert_eq!(untagged(&words), many(&words), "{words:?}");
        }
    }
    assert_eq!(untagged("\u{e9}<b \u{e9}>\u{1f389}<"), "\u{e9}\u{1f389}<");
}

/// As much as a theme's words may be, all of it tags that never end or that each hide another,
/// is done with at once: it took 9 seconds.
#[test]
fn a_note_of_nothing_but_tags_costs_nothing() {
    let most = std::time::Duration::from_millis(if cfg!(debug_assertions) { 60 } else { 5 });
    for (words, left) in [("<a".repeat(30_000), "a".repeat(140)), ("<a>".repeat(20_000), String::new()), (format!("{}{}", "<".repeat(20_000), "a>".repeat(20_000)), String::new())] {
        let took = (0..5).map(|_| {
            let begun = std::time::Instant::now();
            assert_eq!(tidy_note(&words), left);
            begun.elapsed()
        });
        let took = took.min().unwrap();
        assert!(took < most, "{} of {:?}\u{2026} took {took:?}", words.len(), &words[..6]);
    }
}

/// A wallpaper goes with a theme only where the desktop is seen behind it.
#[test]
fn a_wallpaper_is_only_for_a_theme_the_desktop_is_seen_behind() {
    let extras = Extras { note: "hi".into(), wall: Wall::read(&json!({ "workshop_id": "5" })) };
    for (behind, kept) in [(Behind::Glass, true), (Behind::Desktop, true), (Behind::Theme, false), (Behind::Media, false)] {
        let over = extras.clone().over(behind);
        assert_eq!((over.wall.is_some(), over.note.as_str()), (kept, "hi"), "{behind:?}");
    }
}

/// Wallpaper Engine is asked, by its own program and with nothing between, only for a project
/// that is where it keeps them.
#[test]
fn only_a_wallpaper_that_is_really_there_is_asked_for() {
    let (steam, other) = (folder("steam"), folder("other library"));
    let libraries = [steam.clone(), other.clone()];
    project(&other.join(WORKSHOP).join("42"), json!({}));
    project(&steam.join(ENGINE).join("projects/defaultprojects/aurora"), json!({}));
    project(&steam.join(ENGINE).join("projects/myprojects/mine"), json!({}));
    let wall = |v: Value| Wall::read(&v).unwrap();
    let (sky, aurora) = (wall(json!({ "workshop_id": "42" })), wall(json!({ "default": "aurora" })));
    assert!(sky.there(&libraries).is_some() && sky.asks(&libraries).is_none(), "no program to ask");
    let exe = steam.join(ENGINE).join("wallpaper64.exe");
    std::fs::write(&exe, "").unwrap();
    for (wall, file) in [(&sky, other.join(WORKSHOP).join("42/project.json")), (&aurora, steam.join(ENGINE).join("projects/defaultprojects/aurora/project.json"))] {
        let (program, args) = wall.asks(&libraries).unwrap();
        assert_eq!(program, unlong(&exe.canonicalize().unwrap()));
        assert_eq!(args, ["-control".into(), "openWallpaper".into(), "-file".into(), unlong(&file.canonicalize().unwrap()).into_os_string()]);
    }
    for gone in [json!({ "workshop_id": "43" }), json!({ "default": "mine" }), json!({ "default": "projects" })] {
        assert_eq!(wall(gone.clone()).asks(&libraries), None, "{gone}");
    }
    // A name that got past everything else is still held to the folder.
    for out in ["../myprojects/mine", "../../projects/myprojects/mine", ".", ""] {
        assert_eq!(Wall { from: From::Stock(out.into()), title: String::new() }.asks(&libraries), None, "{out}");
    }
    assert_eq!(unlong(Path::new(r"\\?\D:\a\project.json")), Path::new(r"D:\a\project.json"));
    let (program, args) = asked_with(Path::new(r"\\?\D:\we\wallpaper64.exe"), Path::new(r"\\?\D:\a b\project.json"));
    assert_eq!((program, &args[3]), (PathBuf::from(r"D:\we\wallpaper64.exe"), &r"D:\a b\project.json".into()), "as Windows gives them and as it takes them");
    assert_eq!(unlong(Path::new(r"\\?\UNC\pc\a")), Path::new(r"\\?\UNC\pc\a"));
}

/// Nor by a link out of it.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_workshops_folder_is_not_followed() {
    let steam = folder("linked");
    project(&steam.join("elsewhere"), json!({}));
    std::fs::create_dir_all(steam.join(WORKSHOP)).unwrap();
    std::fs::create_dir_all(steam.join(ENGINE)).unwrap();
    std::fs::write(steam.join(ENGINE).join("wallpaper64.exe"), "").unwrap();
    std::os::unix::fs::symlink(steam.join("elsewhere"), steam.join(WORKSHOP).join("42")).unwrap();
    assert_eq!(Wall::read(&json!({ "workshop_id": "42" })).unwrap().asks(&[steam]), None);
}
