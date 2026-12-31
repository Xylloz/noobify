use super::*;

fn dir(name: &str) -> PathBuf {
    let dir = crate::store::test_run().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn png(w: u32, h: u32, v: u8) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([v; 3]))).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

fn still(v: u8) -> Taken {
    media::taken(png(8, 8, v)).unwrap()
}

/// A name in config.json that isn't one `keep` gives is no picture at all: never a path
/// out of noobify's folder, whatever is written there.
#[test]
fn a_name_that_is_not_ours_is_never_opened() {
    let read = |file: &str| serde_json::from_value::<OwnBackdrop>(serde_json::json!({ "file": file })).unwrap();
    assert!(read("wallpaper-0123456789abcdef.png").picked(), "one from 0.5.8");
    assert!(read("0123456789abcdef0123456789abcdef.mp4").picked());
    for bad in [
        "../config.json",
        "..\\secrets.bin",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "\\\\evil\\share\\a.png",
        "wallpaper-0123456789abcdef.png/../../secrets.bin",
        "wallpaper-0123456789abcde/.png",
        "wallpaper-0123456789ABCDEF.png",
        "wallpaper-0123456789abcdef.exe",
        "wallpaper-0123456789abcdef.png:stream",
        "wallpaper-0123456789abcdef.png\0",
        "wallpaper-0123456789abcdef",
        "wallpaper-.png",
        "0123456789abcdef.png",
        "0123456789abcdef0123456789abcdef.mp4.exe",
        "0123456789abcdef0123456789abcdef.mkv",
        "",
    ] {
        assert!(!ours(bad) && !read(bad).picked() && read(bad).path().is_none(), "{bad:?}");
    }
}

/// The copy is what was taken, under a name made from it; the same again is the same copy,
/// not written over (on Windows one being looked at by something else can't be), and one
/// that was damaged is put right.
#[test]
fn a_copy_is_named_for_what_is_in_it_and_written_once() {
    let to = dir("again-to").join("backdrop");
    let name = keep(&still(30), &to).unwrap();
    assert!(ours(&name) && name.ends_with(".png"), "{name}");
    let copy = to.join(&name);
    assert_eq!(std::fs::read(&copy).unwrap(), png(8, 8, 30));
    let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::File::options().write(true).open(&copy).unwrap().set_modified(long_ago).unwrap();
    assert_eq!(keep(&still(30), &to).unwrap(), name);
    assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), long_ago, "it was written over");
    std::fs::write(&copy, b"half").unwrap();
    keep(&still(30), &to).unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), png(8, 8, 30));
    assert_ne!(keep(&still(31), &to).unwrap(), name);
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2, "half a file was left");
}

/// What nobody names goes, with what a crash left half written; what somebody does, and
/// anything that isn't noobify's, stays.
#[test]
fn only_copies_nobody_needs_are_swept_away() {
    let to = dir("sweep");
    let names: Vec<String> = [10, 20, 30].map(|v| keep(&still(v), &to).unwrap()).to_vec();
    let half = ["wallpaper-0123456789abcdef.png.4242-0.tmp", "0123456789abcdef0123456789abcdef.gif.7-1.tmp"];
    let theirs = ["wallpaper-notes.tmp", "wallpaper-0123456789abcdef.exe.1-0.tmp", "holiday.tmp", "holiday.png"];
    for name in theirs.iter().chain(&half) {
        std::fs::write(to.join(name), b"x").unwrap();
    }
    sweep(&to, &names[..2].iter().cloned().collect());
    let there = |n: &str| to.join(n).exists();
    assert!(there(&names[0]) && there(&names[1]) && !there(&names[2]));
    assert!(half.iter().all(|n| !there(n)) && theirs.iter().all(|n| there(n)));
    sweep(&to, &HashSet::new());
    assert!(!there(&names[0]) && !there(&names[1]) && theirs.iter().all(|n| there(n)));
}

/// How it loops and moves is kept, and what makes no sense in it is as it starts.
#[test]
fn a_loop_and_its_reactions_are_read_back() {
    use crate::react::Beats;
    let react = Reactions { kick: 3, wash: true, drift: true, energy: true, beats: Beats::Four };
    let all = OwnBackdrop { file: "0123456789abcdef0123456789abcdef.mp4".into(), moves: true, framing: Framing::default(), hard: true, start: 12.5, react };
    let back = |b: &OwnBackdrop| serde_json::from_str::<OwnBackdrop>(&serde_json::to_string(b).unwrap()).unwrap();
    assert_eq!(back(&all), all);
    assert_eq!(all.plays(), Some(Loop { kind: media::Kind::Mp4, hard: true, start: 12.5 }));
    let odd: OwnBackdrop = serde_json::from_str(r#"{"file":"0123456789abcdef0123456789abcdef.png","moves":true,"start":1e99,"react":{"kick":99,"beats":"7","wash":"yes"}}"#).unwrap();
    assert!(odd.plays().is_none() && odd.react == Reactions { kick: 3, ..Default::default() } && (0.0..=media::LONGEST as f32).contains(&odd.start), "{odd:?}");
}

#[test]
fn a_framing_that_makes_no_sense_is_brought_within_bounds() {
    let read = |json: &str| serde_json::from_str::<OwnBackdrop>(json).unwrap_or_else(|e| panic!("{json}: {e}")).framing;
    assert_eq!(read(r#"{"zoom": 99, "focal": [-3, 7]}"#), Framing { follow: false, zoom: 2.5, focal: [0.0, 1.0] });
    assert_eq!(read(r#"{"zoom": 0}"#).zoom, 1.0);
    for junk in ["{}", "null", "7", "\"x\"", "[]", r#"{"zoom": "big", "focal": 3, "follow": 1}"#, r#"{"zoom": 1e300, "focal": [null]}"#] {
        let f = read(junk);
        assert!(ZOOM.contains(&f.zoom) && f.focal == [0.5, 0.5], "{junk}: {f:?}");
    }
    assert_eq!(Framing { follow: true, zoom: f32::NAN, focal: [f32::INFINITY, 0.2] }.settled(), Framing { follow: true, zoom: 1.0, focal: [0.5, 0.2] });
    let kept = OwnBackdrop { file: "wallpaper-0123456789abcdef.jpg".into(), framing: Framing { follow: true, zoom: 1.75, focal: [0.25, 0.75] }, ..Default::default() };
    assert_eq!(serde_json::from_str::<OwnBackdrop>(&serde_json::to_string(&kept).unwrap()).unwrap(), kept);
}

/// "Follow window" shows the part of the screen the window is over, and another as it
/// moves; "Fill & frame" the same whatever the window does. The desktop's own wallpaper
/// is where it always was, on a second monitor of another scale too.
#[test]
fn following_and_filling_place_the_picture() {
    let (pic, monitor) = (vec2(1920.0, 1080.0), Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0)));
    let at = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(960.0, 540.0));
    let uv = |f: &Framing, w: Rect| f.uv(pic, w.size(), Some(w), Some(monitor));
    assert_eq!(uv(&Framing::DESKTOP, at(480.0, 270.0)), Rect::from_min_max(pos2(0.25, 0.25), pos2(0.75, 0.75)));
    let fill = Framing::default();
    assert_eq!(uv(&fill, at(0.0, 0.0)), uv(&fill, at(700.0, 300.0)));
    // On the monitor to the right, at 150%: its places count from its own corner.
    let second = Rect::from_min_size(pos2(1707.0, 0.0), vec2(1707.0, 960.0));
    let w = Rect::from_min_size(pos2(1707.0 + 100.0, 50.0), vec2(800.0, 500.0));
    let r = Framing::DESKTOP.uv(vec2(2560.0, 1440.0), w.size(), Some(w), Some(second));
    assert!((r.min.x - 100.0 / 1707.0).abs() < 1e-3 && (r.min.y - 50.0 / 960.0).abs() < 1e-3, "{r:?}");
    // The system says neither (Wayland): it fills the window.
    assert_eq!(Framing::DESKTOP.uv(pic, vec2(960.0, 540.0), None, None), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
}

#[test]
fn a_dragged_picture_goes_with_the_pointer_and_stops_at_its_edges() {
    let (pic, shown) = (vec2(1600.0, 900.0), vec2(160.0, 90.0));
    let f = Framing { zoom: 2.0, ..Default::default() };
    // Ten points right: what is under the pointer stays under it (a sixteenth of the view, half the picture).
    let moved = f.dragged(vec2(10.0, 0.0), pic, shown);
    assert!((moved.focal[0] - (0.5 - 10.0 / 160.0 * 0.5)).abs() < 1e-5 && moved.focal[1] == 0.5, "{moved:?}");
    // To the edge and back: it comes back at once, the overshoot not kept.
    let edge = f.dragged(vec2(4000.0, 0.0), pic, shown);
    assert_eq!(edge.focal[0], 0.25);
    assert!(edge.dragged(vec2(-10.0, 0.0), pic, shown).focal[0] > 0.25);
    // Filling exactly, there is nowhere to go.
    assert_eq!(Framing::default().dragged(vec2(50.0, 50.0), pic, shown), Framing::default());
}
