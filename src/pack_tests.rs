use super::*;
use crate::feel::{Edge, Feel};
use crate::hue::{ColorMotion, Way};
use crate::media::tests::{film, gif};
use crate::overlay::look::{Layout, Preset, Surface};
use crate::own_wallpaper::{Framing, OwnBackdrop, folder};
use crate::react::{Beats, Reactions};
use crate::themes::tests::{alone, wiped};
use std::path::PathBuf;

type Files = Vec<(String, Vec<u8>)>;

fn at(name: &str) -> PathBuf {
    let dir = crate::store::test_run().join("packs");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn put(name: &str, bytes: &[u8]) -> PathBuf {
    let at = at(name);
    std::fs::write(&at, bytes).unwrap();
    at
}

fn feel() -> Feel {
    let mut feel = Feel { radius: 16, gap: 14, edge: Edge::Subtle, width: 20, ..Default::default() };
    (feel.edges[1], feel.solid[4]) = (Some(Edge::Glow), Some(100));
    feel
}

/// A look with every part of it set, `from` behind it.
fn look(from: &Path) -> Look {
    let mut media = OwnBackdrop::default().holding(&media::take(from).unwrap()).unwrap();
    (media.framing, media.hard) = (Framing { follow: false, zoom: 1.25, focal: [0.5, 0.25] }, media.plays().is_some());
    media.react = Reactions { kick: 2, wash: true, drift: false, energy: true, beats: Beats::Four };
    Look {
        theme: 8,
        colors: serde_json::from_value(json!({ "mode": "accent", "accent": "#ff80aa", "second": "#ffbec8", "frost": 0, "tint": 20 })).unwrap(),
        backdrop: Behind::Media,
        picture_colors: false,
        media,
        motion: ColorMotion { way: Way::Breathe, speed: 60, vivid: true },
        feel: feel(),
        font: Some("Outfit".into()),
        overlay: Some(Preset { layout: Layout::AlbumCard, surface: Surface::ArtBlur }),
    }
}

/// How many files there are in noobify's own folder of backdrops, and of themes.
fn kept() -> (usize, usize) {
    let count = |at: PathBuf| std::fs::read_dir(at).into_iter().flatten().count();
    (count(folder()), themes::all().len())
}

/// Saved, sent, everything of it wiped as on another computer, opened and let in: all of the
/// look is there again. What was opened, and what is kept.
fn round(from: &Path) -> (Opened, Saved) {
    let saved = themes::create("Rosy night", look(from)).unwrap();
    let file = put("round.noobifytheme", &made(&saved, " A Friend ").unwrap());
    assert!(std::fs::metadata(&file).unwrap().len() < 16 << 20);
    wiped();
    let opened = open(&file).unwrap();
    assert_eq!(kept(), (0, 0), "something was kept before it was let in");
    assert_eq!((opened.name.as_str(), opened.author.as_str()), ("Rosy night", "A Friend"));
    assert_eq!(opened.preview.dimensions(), PREVIEW);
    let kept_ = accept(&opened).unwrap();
    assert_eq!(kept(), (1, 1));
    let (was, now) = (saved.look, kept_.look.clone());
    assert_eq!(Look { media: now.media.unfiled(), ..now.clone() }, Look { media: was.media.unfiled(), ..was.clone() });
    assert_eq!(now.media.plays().is_some(), was.media.plays().is_some());
    (opened, kept_)
}

#[test]
fn a_still_picture_goes_round_whole() {
    let _alone = alone();
    let img = image::RgbImage::from_fn(640, 360, |x, y| image::Rgb([(x / 3) as u8, (y / 2) as u8, 120]));
    let from = at("still.png");
    img.save(&from).unwrap();
    let (_, saved) = round(&from);
    assert_eq!(decode::wallpaper(&saved.look.media.path().unwrap()).unwrap().into_rgb8(), img, "not a pixel is another");
}

#[test]
fn a_looping_gif_goes_round_whole() {
    let Some(from) = gif() else { return };
    let _alone = alone();
    let (_, saved) = round(&from);
    let there = saved.look.media.path().unwrap();
    assert_eq!(saved.look.media.plays().map(|p| (p.kind, p.hard)), Some((Kind::Gif, true)));
    assert_eq!(std::fs::read(there).unwrap(), media::take(&from).unwrap().bytes);
}

#[test]
fn a_1080p_video_goes_round_silent_and_small() {
    let Some(from) = film("in.mp4", "1920x1080", 30, 3.0) else { return };
    let _alone = alone();
    let (_, saved) = round(&from);
    let said = media::said_of(&saved.look.media.path().unwrap(), &Kind::Mp4.open()).unwrap();
    assert!((said.wide, said.high, said.sound) == (1920, 1080, false) && (said.length - 3.0).abs() < 0.1, "{said:?}");
}

/// A theme without a picture of its own, and one over the desktop, whose wallpaper is the
/// listener's and is not sent.
#[test]
fn a_theme_without_a_picture_goes_round_and_the_desktops_stays_home() {
    let _alone = alone();
    for backdrop in [Behind::Theme, Behind::Desktop, Behind::Glass] {
        let saved = themes::create("Plain", Look { theme: 11, backdrop, picture_colors: backdrop == Behind::Desktop, ..Default::default() }).unwrap();
        let bytes = made(&saved, "").unwrap();
        let opened = open(&put("plain.noobifytheme", &bytes)).unwrap();
        assert_eq!((&opened.look, opened.media.is_none(), opened.author.as_str()), (&saved.look, true, ""));
        assert!(!bytes.windows(6).any(|w| w == b"author"), "{backdrop:?}: an author nobody wrote");
    }
    // Dusk, Moss and Nord go as what they were.
    let nord = Look { theme: 4, colors: theme::ThemeOverrides::default().over_kept(Some(10)), ..Default::default() };
    let saved = themes::create("Nord", nord.clone()).unwrap();
    assert_eq!(open(&put("nord.noobifytheme", &made(&saved, "").unwrap())).unwrap().look, nord);
}

/// The parts of a good theme, for spoiling.
fn parts(backdrop: Option<(&str, &[u8])>) -> Files {
    let mut manifest = json!({ "format": "noobifytheme", "schema": 1, "name": "Good" });
    let mut look = json!({ "theme": 8, "backdrop": "theme" });
    let mut files = Vec::new();
    if let Some((name, bytes)) = backdrop {
        manifest["media"] = json!({ "file": name, "sha256": media::sha256(bytes) });
        look["backdrop"] = "media".into();
        files.push((name.to_owned(), bytes.to_vec()));
    }
    let preview = media::webp(&image::RgbImage::from_pixel(64, 36, image::Rgb([9, 9, 9]))).unwrap();
    let mut all = vec![("manifest.json".to_owned(), manifest.to_string().into_bytes()), ("theme.json".to_owned(), look.to_string().into_bytes()), ("preview.webp".to_owned(), preview)];
    all.extend(files);
    all
}

/// Everything that isn't a theme, or is one with something else in it, is refused with a
/// line saying so, and nothing of it is kept.
#[test]
fn what_is_not_a_theme_is_refused_and_nothing_of_it_kept() {
    let _alone = alone();
    let still = media::webp(&image::RgbImage::from_pixel(32, 18, image::Rgb([200, 9, 9]))).unwrap();
    let good = || parts(Some(("backdrop.webp", &still)));
    assert!(open(&put("good.noobifytheme", &zipped(&good()))).is_ok(), "the one they are all made from must open");
    let refused = |what: &str, files: Files, says: &str| {
        let why = open(&put("bad.noobifytheme", &zipped(&files))).expect_err(what);
        assert!(why.contains(says), "{what}: {why}");
        assert_eq!(kept(), (0, 0), "{what}: something was kept");
    };
    let with = |name: &str, bytes: &[u8]| {
        let mut f = good();
        match f.iter_mut().find(|p| p.0 == name) {
            Some(part) => part.1 = bytes.to_vec(),
            None => f.push((name.to_owned(), bytes.to_vec())),
        }
        f
    };
    let renamed = |to: &str| {
        let mut f = good();
        f[3].0 = to.to_owned();
        f
    };
    // Names that lead out of it, in every way of writing them; names a theme has no use for.
    for name in ["../backdrop.webp", "..\\backdrop.webp", "/backdrop.webp", "C:\\backdrop.webp", "backdrop.webp/../../config.json", "backdrop.webp\0.exe", "backdrop.webp:stream", "backdrop.exe", "backdrop.mov", "backdrop.tar.webp", "Backdrop.webp", "autorun.inf", "sub/backdrop.webp"] {
        refused(name, renamed(name), "a theme has no use for");
    }
    let mut twice = good();
    twice.push(twice[1].clone());
    refused("the same name twice", twice, "a theme has no use for");
    let mut film_too = parts(Some(("backdrop.webp", &still)));
    film_too[2] = ("backdrop.gif".into(), b"GIF89a".to_vec());
    refused("two backdrops", film_too, "a theme has no use for");
    // Parts that aren't there.
    for gone in 0..3 {
        let mut f = good();
        f.remove(gone);
        refused(&format!("without its part {gone}"), f, "noobify theme");
    }
    let mut bare = good();
    bare.remove(3);
    refused("without the backdrop it says it has", bare, "damaged");
    // A file that is another than it says: a program, a picture's name on a video, a video
    // cut to its first bytes; and one whose sum isn't what the manifest says.
    for (name, bytes) in [("backdrop.webp", &b"MZ\x90\0\x03\0\0\0 a program"[..]), ("backdrop.mp4", b"MZ\x90\0\x03\0\0\0"), ("backdrop.gif", b"#!/bin/sh\n"), ("backdrop.mp4", &still), ("backdrop.webm", b"\0\0\0\x18ftypisom")] {
        refused(name, parts(Some((name, bytes))), "damaged");
    }
    refused("another sum", with("backdrop.webp", &media::webp(&image::RgbImage::new(5, 5)).unwrap()), "damaged");
    refused("a preview that is a program", with("preview.webp", b"MZ"), "damaged");
    // Pictures that unpack to far more than they are.
    let wide = media::webp(&image::RgbImage::new(4000, 4000)).unwrap();
    refused("a preview far too large", with("preview.webp", &wide), "damaged");
    // Words that lead somewhere, wherever they are, however they are written.
    let lead = |file: &str, words: &str| with(file, words.as_bytes());
    for (what, f) in [
        ("an address for a name", lead("manifest.json", r#"{"format":"noobifytheme","schema":1,"name":"see https://evil.example"}"#)),
        ("an address told in code", lead("manifest.json", "{\"format\":\"noobifytheme\",\"schema\":1,\"name\":\"Good\",\"media\":{\"url\":\"\\u0068ttp:\\u002f\\u002fevil.example/a.mp4\"}}")),
        ("a place on a network", lead("theme.json", r#"{"theme":8,"media":{"file":"\\\\evil\\share\\a.png"}}"#)),
        ("a path", lead("theme.json", r#"{"theme":8,"media":{"file":"/etc/passwd"}}"#)),
        ("a way up", lead("theme.json", r#"{"theme":8,"x":[[{"y":"a/../../b"}]]}"#)),
        ("an address for a key", lead("theme.json", r#"{"theme":8,"HTTPS://evil.example":1}"#)),
        ("a page", lead("theme.json", r#"{"theme":8,"about":"WWW.evil.example"}"#)),
    ] {
        refused(what, f, "a link or a path");
    }
    refused("a newer one", with("manifest.json", br#"{"format":"noobifytheme","schema":2}"#), "newer noobify");
    refused("a theme there isn't", with("theme.json", br#"{"theme":99}"#), "this noobify doesn't have");
    for junk in [&b"null"[..], b"[]", b"7", b"{", b"\xff\xfe{}", b""] {
        refused(&format!("{junk:?} for a theme"), with("theme.json", junk), "noobify theme");
    }
    let deep = format!("{}{}", "[".repeat(20_000), "]".repeat(20_000));
    refused("nested without end", with("theme.json", deep.as_bytes()), "noobify theme");
}

/// `files` packed (deflate), each saying it unpacks to `size` where one is given.
fn packed(files: &Files, lie: Option<u32>) -> Vec<u8> {
    use std::io::Write;
    let small: Files = files
        .iter()
        .map(|(n, b)| {
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
            z.write_all(b).unwrap();
            (n.clone(), z.finish().unwrap())
        })
        .collect();
    let mut out = zipped(&small);
    // Said to be packed, with the sum and the size of what is in it.
    let (mut at, mut each) = (0, files.iter());
    while let Some(i) = out[at..].windows(4).position(|w| w == b"PK\x03\x04" || w == b"PK\x01\x02").map(|i| i + at) {
        let list = out[i + 2] == 1;
        let head = i + if list { 6 } else { 4 };
        if list && each.len() == 0 {
            each = files.iter();
        }
        let Some((_, bytes)) = each.next() else { break };
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        out[head + 4] = 8;
        out[head + 10..head + 14].copy_from_slice(&crc.sum().to_le_bytes());
        out[head + 18..head + 22].copy_from_slice(&lie.unwrap_or(bytes.len() as u32).to_le_bytes());
        at = i + 4;
    }
    out
}

/// One that unpacks to a hundred times what it is and more is let go by what its list says,
/// and one that lies there is stopped as it is unpacked.
#[test]
fn a_theme_that_unfolds_without_end_is_refused() {
    let _alone = alone();
    assert!(open(&put("packed.noobifytheme", &packed(&parts(None), None))).is_ok(), "packed is as good as not");
    let bomb = |size: usize| {
        let mut f = parts(None);
        f[1].1 = [br#"{"theme":8,"x":""#.to_vec(), vec![b' '; size], br#""}"#.to_vec()].concat();
        f
    };
    for (what, bytes) in [("a hundred to one", packed(&bomb(60_000), None)), ("past the most", packed(&bomb(8 << 20), None))] {
        let why = open(&put("bomb.noobifytheme", &bytes)).expect_err(what);
        assert!(why.contains("unpacks to far more"), "{what}: {why}");
    }
    let started = std::time::Instant::now();
    let why = open(&put("liar.noobifytheme", &packed(&bomb(64 << 20), Some(900)))).unwrap_err();
    assert!(why.contains("damaged") && started.elapsed().as_secs() < 5, "{why}");
    assert_eq!(kept(), (0, 0));
}

/// A good file cut anywhere, or with bytes changed anywhere, opens as a theme or is refused:
/// it never brings noobify down, and never writes.
#[test]
fn a_theme_spoiled_anywhere_is_refused_or_opened() {
    let _alone = alone();
    let still = media::webp(&image::RgbImage::from_pixel(32, 18, image::Rgb([200, 9, 9]))).unwrap();
    let good = zipped(&parts(Some(("backdrop.webp", &still))));
    let mut refused = 0;
    let mut tried = |bytes: &[u8]| refused += open(&put("spoiled.noobifytheme", bytes)).is_err() as usize;
    for cut in (0..good.len()).step_by(7) {
        tried(&good[..cut]);
    }
    let mut random = 7u32;
    for _ in 0..600 {
        let mut bytes = good.clone();
        for _ in 0..1 + random % 4 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = (random >> 4) as usize % bytes.len();
            bytes[at] = (random >> 24) as u8;
        }
        tried(&bytes);
    }
    assert!(refused > 400, "{refused}");
    assert_eq!(kept(), (0, 0));
    for not in [&b""[..], b"PK", b"noobify-theme:1;b=1;k=t", &still] {
        assert_eq!(open(&put("not.noobifytheme", not)).unwrap_err(), NOT_ONE);
    }
    assert_eq!(open(&at("")).unwrap_err(), NOT_ONE, "a folder");
}

/// A video with sound in someone else's file loses it on the way in, and its words.
#[test]
fn a_strangers_video_comes_in_without_its_sound() {
    let Some(from) = film("loud.webm", "320x180", 30, 1.0) else { return };
    let _alone = alone();
    let bytes = std::fs::read(from).unwrap();
    let opened = open(&put("loud.noobifytheme", &zipped(&parts(Some(("backdrop.webm", &bytes)))))).unwrap();
    let saved = accept(&opened).unwrap();
    let kept = saved.look.media.path().unwrap();
    assert!(!media::said_of(&kept, &Kind::WebM.open()).unwrap().sound);
    assert!(!std::fs::read(kept).unwrap().windows(6).any(|w| w == b"secret"));
    // And what a still says of where it was taken doesn't come in with it.
    let mut noted = media::webp(&image::RgbImage::from_pixel(32, 18, image::Rgb([200, 9, 9]))).unwrap();
    let size = noted.len() as u32 + 16 - 8;
    noted.extend_from_slice(b"EXIF\x08\0\0\0secret!!");
    noted[4..8].copy_from_slice(&size.to_le_bytes());
    let opened = open(&put("noted.noobifytheme", &zipped(&parts(Some(("backdrop.webp", &noted)))))).unwrap();
    assert!(!opened.media.unwrap().bytes.windows(6).any(|w| w == b"secret"));
}

/// Codes from before still paste, and one of Desktop's is Desktop still.
#[test]
fn a_look_said_as_a_code_is_read_as_it_always_was() {
    let (n, o) = theme::ThemeOverrides::from_code("noobify-theme:1;b=0;k=a;a=ff80aa;s=ffbec8;r=d").unwrap();
    let now = theme::now(n);
    assert_eq!((now.theme, now.backdrop, now.picture_colors), (1, Some(Behind::Desktop), true));
    assert_eq!(o.code(theme::code_number(now.theme, Behind::Desktop, true)), "noobify-theme:1;b=0;k=a;a=ff80aa;s=ffbec8;r=d");
    let nord = theme::ThemeOverrides::default().over_kept(Some(10));
    assert_eq!(nord.code(4), "noobify-theme:1;b=10;k=t");
    assert_eq!(theme::code_number(1, Behind::Media, true), 1);
}

/// A theme whose backdrop says it is shown for minutes on end is not filmed for as long.
#[test]
fn a_strangers_moving_picture_is_filmed_for_a_minute_at_most() {
    if !crate::youtube::has_tool("ffmpeg") {
        return;
    }
    let _alone = alone();
    let bytes = crate::media::tests::moving_webp(16, &[120_000, 100]);
    assert!(bytes.len() < 1000, "{}", bytes.len());
    let opened = open(&put("hours.noobifytheme", &zipped(&parts(Some(("backdrop.webp", &bytes)))))).unwrap();
    let film = put("hours.mp4", &opened.media.unwrap().bytes);
    let length = media::said_of(&film, &Kind::Mp4.open()).unwrap().length;
    assert!(length <= media::LOOP_LONGEST + 0.1, "{length} s");
    assert_eq!(kept(), (0, 0));
}

/// Nor does its video's title, or what is behind the end of its GIF, get past that.
#[test]
fn a_strangers_backdrop_is_bounded_whatever_it_says() {
    use crate::media::tests::made_by;
    let _alone = alone();
    for (name, film, word, says) in [("long.mp4", "color=size=32x32:rate=1:duration=620", "title=Duration: 00:00:02.00, x", "too long"), ("wide.mp4", "color=size=4160x16:rate=5:duration=1", "comment=Video: 32x32", "too large")] {
        let Some(at) = made_by(name, &["-f", "lavfi", "-i", film, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-metadata", word]) else { return };
        let bytes = std::fs::read(at).unwrap();
        let why = open(&put("film.noobifytheme", &zipped(&parts(Some(("backdrop.mp4", &bytes)))))).expect_err(name);
        assert!(why.contains(says), "{name}: {why}");
    }
    let mut bytes = std::fs::read(gif().unwrap()).unwrap();
    assert_eq!(bytes.pop(), Some(0x3b));
    bytes.extend_from_slice(b"\x21\xfe\x06secret\0\x99PK\x03\x04secret");
    let opened = open(&put("gif.noobifytheme", &zipped(&parts(Some(("backdrop.gif", &bytes)))))).unwrap();
    let kept_ = opened.media.unwrap().bytes;
    assert!(!kept_.windows(6).any(|w| w == b"secret") && !kept_.windows(4).any(|w| w == b"PK\x03\x04"));
    assert_eq!(kept(), (0, 0));
}

/// Drives, ways up, places on a network and schemes nobody listed lead out too, in any of a
/// theme's words; a colon or dots in a name don't.
#[test]
fn every_way_out_is_seen_and_a_name_is_only_a_name() {
    let _alone = alone();
    let opened = |key: &str, words: &str| {
        let mut f = parts(None);
        let at = usize::from(key == "extra");
        let mut v: Value = serde_json::from_slice(&f[at].1).unwrap();
        v[key] = words.into();
        f[at].1 = v.to_string().into_bytes();
        open(&put("words.noobifytheme", &zipped(&f)))
    };
    let mut through = Vec::new();
    for words in ["C:/Windows/win.ini", "c:", "see D:notes", "(E:/x)", "..", "foo/..", "a/ .. /b", "see //evil.example/x", "vbscript:msgbox(1)", "ms-msdt:/id", "\u{e9}vbscript:x", "1tel:5", "x VBScript:msgbox(1)"] {
        for key in ["name", "author", "extra"] {
            match opened(key, words) {
                Ok(_) => through.push(format!("{key}: {words}")),
                Err(why) => assert!(why.contains("a link or a path"), "{key}: {words}: {why}"),
            }
        }
    }
    assert!(through.is_empty(), "let through: {through:#?}");
    for words in ["Night: remix", "12:30 in the rain", "Wait... what?", "AC/DC blue", "A.M. / P.M.", "caf\u{e9}: late"] {
        assert_eq!(opened("name", words).map(|o| o.name).as_deref(), Ok(words));
    }
}

/// The backdrop it says it has is the one that is in it.
#[test]
fn a_backdrop_called_something_else_is_refused() {
    let _alone = alone();
    let still = media::webp(&image::RgbImage::from_pixel(32, 18, image::Rgb([200, 9, 9]))).unwrap();
    for said in [json!("backdrop.mp4"), json!(""), json!(7), Value::Null] {
        let mut f = parts(Some(("backdrop.webp", &still)));
        let mut manifest: Value = serde_json::from_slice(&f[0].1).unwrap();
        manifest["media"]["file"] = said.clone();
        f[0].1 = manifest.to_string().into_bytes();
        assert_eq!(open(&put("other.noobifytheme", &zipped(&f))).expect_err(&said.to_string()), DAMAGED);
    }
}

// ---- Cards ----

/// The theme's text in a card, and the card with other text in its place.
fn text_of(card: &[u8]) -> Value {
    let at = card.windows(4).position(|w| w == b"iTXt").unwrap();
    let size = u32::from_be_bytes(card[at - 4..at].try_into().unwrap()) as usize;
    serde_json::from_slice(&card[at + 4 + 17..at + 4 + size]).unwrap()
}

fn chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    [&(data.len() as u32).to_be_bytes()[..], kind, data, &crc.sum().to_be_bytes()].concat()
}

fn itxt(text: &[u8]) -> Vec<u8> {
    chunk(b"iTXt", &[b"noobifytheme\0\0\0\0\0", text].concat())
}

/// `card` with `parts` in place of its theme.
fn with(card: &[u8], parts: &[u8]) -> Vec<u8> {
    let at = card.windows(4).position(|w| w == b"iTXt").unwrap() - 4;
    let size = u32::from_be_bytes(card[at..at + 4].try_into().unwrap()) as usize;
    [&card[..at], parts, &card[at + 12 + size..]].concat()
}

/// What of `card` shows the theme: all over the strip with its name.
fn face(card: &[u8]) -> image::RgbImage {
    let img = image::load_from_memory(card).unwrap().into_rgb8();
    image::imageops::crop_imm(&img, 0, 0, img.width(), PREVIEW.1 * 2).to_image()
}

/// Matrix row 4: a card opened has the whole look, and drawn from that is the picture it was.
#[test]
fn a_card_goes_round_whole_and_looks_the_same() {
    let _alone = alone();
    for look in [
        Look { theme: 1, ..Default::default() },
        Look { theme: 2, feel: feel(), font: Some("Some Font Not Here".into()), ..Default::default() },
        Look { theme: 11, backdrop: Behind::Glass, feel: Feel { edge: Edge::Off, radius: 0, gap: 0, ..Default::default() }, motion: ColorMotion { way: Way::Cycle, speed: 90, vivid: true }, ..Default::default() },
        Look { theme: 8, colors: serde_json::from_value(json!({ "mode": "custom", "bg": "#102030", "text": "#ffffff", "accent": "#ff80aa", "tile_alpha": 200, "glow": 40, "frost": 9, "guard": false })).unwrap(), ..Default::default() },
    ] {
        let card = super::card(&look, " Night\n drive ", "A Friend", &Extras::default()).unwrap();
        assert!(card.len() < 4 << 20, "{} bytes", card.len());
        let opened = open(&put("card.png", &card)).unwrap();
        assert_eq!((&opened.look, opened.name.as_str(), opened.author.as_str(), opened.media.is_none()), (&look, "Night drive", "A Friend", true));
        assert_eq!(kept(), (0, 0), "something was kept before it was let in");
        assert_eq!(face(&card), drawn(&opened.look, None, opened.look.media.framing, 2.0), "not what it shows");
        assert_eq!(opened.preview, drawn(&look, None, look.media.framing, 1.0));
        // And another made of what came is the same file.
        assert_eq!(super::card(&opened.look, "Night drive", "A Friend", &Extras::default()).unwrap(), card);
    }
}

/// A panel seen through shows what is behind it, never its own line: the whole of a pink
/// glow was under a see-through theme's panels, and they came out pink.
#[test]
fn a_panel_seen_through_has_no_line_under_it() {
    let _alone = alone();
    for theme in [6, 8, 11] {
        let with = |edge| drawn(&Look { theme, feel: Feel { edge, ..Default::default() }, ..Default::default() }, None, Default::default(), 1.0);
        let (bare, lit) = (with(Edge::Off), with(Edge::Glow));
        // (The middle of the center panel, where nothing is drawn on it.)
        assert_eq!(bare.get_pixel(470, 70), lit.get_pixel(470, 70), "theme {theme}");
        assert_ne!(bare, lit, "theme {theme}: no edge at all");
    }
}

/// One with a picture of its own brings it, as a still: nothing of the listener's file but
/// what is seen.
#[test]
fn a_card_brings_its_picture_as_a_still() {
    let _alone = alone();
    let img = image::RgbImage::from_fn(1920, 1080, |x, y| image::Rgb([(x / 8) as u8, (y / 5) as u8, ((x * y) / 9000) as u8]));
    let from = at("card-still.png");
    img.save(&from).unwrap();
    for (from, moves) in [(Some(from), false), (gif(), true)] {
        let Some(from) = from else { continue };
        let was = look(&from);
        assert_eq!(was.media.plays().is_some(), moves);
        let card = super::card(&was, "Rosy", "", &Extras::default()).unwrap();
        assert!(card.len() < 8 << 20, "{}", card.len());
        wiped();
        let opened = open(&put("still-card.png", &card)).unwrap();
        assert!(opened.look.media.plays().is_none());
        // Another picture put in its place, a whole one, isn't the one it says.
        let mut said = text_of(&card);
        let mut other = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut other).encode_image(&image::RgbImage::new(64, 36)).unwrap();
        said["picture"]["data"] = json!(crate::companion::Base64::of(&other));
        let swapped = put("swapped-card.png", &with(&card, &itxt(said.to_string().as_bytes())));
        assert!(open(&swapped).expect_err("a picture swapped").contains("damaged"));
        said["picture"]["sha256"] = media::sha256(&other).into();
        assert!(open(&put("swapped-card.png", &with(&card, &itxt(said.to_string().as_bytes())))).is_ok(), "the swapping itself spoils");
        assert_eq!(Look { media: Default::default(), ..opened.look.clone() }, Look { media: Default::default(), ..was.clone() });
        let still = decode::wallpaper_of(&opened.media.as_ref().unwrap().bytes).unwrap().0.into_rgb8();
        assert_eq!(face(&card), drawn(&opened.look, Some(still), opened.look.media.framing, 2.0), "not what it shows");
        let saved = accept(&opened).unwrap();
        assert_eq!(kept(), (1, 1));
        assert!(saved.look.media.path().is_some() && saved.look.media.framing == was.media.framing);
        wiped();
    }
}

/// Anything wrong with it and it is refused in a line, with nothing kept; and whatever is in
/// it, nothing panics.
#[test]
fn a_bad_card_is_refused() {
    let _alone = alone();
    let good = super::card(&Look { theme: 8, feel: feel(), ..Default::default() }, "Good", "", &Extras::default()).unwrap();
    let text = text_of(&good);
    let refused = |what: &str, bytes: &[u8]| open(&put("bad.png", bytes)).expect_err(what);
    // Not a theme: a picture is a picture, and says so.
    let mut plain = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(8, 8).write_to(&mut plain, image::ImageFormat::Png).unwrap();
    assert_eq!(refused("plain", plain.get_ref()), "There's no theme in that picture");
    // One bit anywhere turned, or cut short anywhere.
    for n in 0..400 {
        let at = n * (good.len() - 9) / 400 + 8;
        let mut bytes = good.clone();
        bytes[at] ^= 1 << (n % 8);
        refused("a bit", &bytes);
        refused("cut short", &good[..at]);
    }
    let of = |v: &Value| with(&good, &itxt(v.to_string().as_bytes()));
    assert!(open(&put("same.png", &of(&text))).is_ok(), "the spoiling itself spoils");
    let but = |change: &dyn Fn(&mut Value)| {
        let mut v = text.clone();
        change(&mut v);
        v
    };
    for (what, bytes, says) in [
        ("two themes", with(&good, &[itxt(text.to_string().as_bytes()), itxt(text.to_string().as_bytes())].concat()), "a theme has no use for"),
        ("packed text", with(&good, &chunk(b"iTXt", b"noobifytheme\0\x01\0\0\0x")), "a theme has no use for"),
        ("more after its end", [&good[..], b"PK\x03\x04"].concat(), "a theme has no use for"),
        ("no JSON", with(&good, &itxt(b"{")), "damaged"),
        ("another kind of file", of(&but(&|v| v["format"] = "x".into())), "isn't a noobify theme"),
        ("a newer kind", of(&but(&|v| v["schema"] = 2.into())), "newer noobify"),
        ("a link", of(&but(&|v| v["look"]["font"] = "https://evil.example/x.ttf".into())), "a link or a path"),
        ("a path in an extra word", of(&but(&|v| v["look"]["extra"] = "C:/Windows".into())), "a link or a path"),
        ("a theme nobody has", of(&but(&|v| v["look"]["theme"] = 250.into())), "Update to open it"),
        ("a picture it doesn't say", of(&but(&|v| v["picture"] = json!({ "sha256": "0", "data": "AAAA" }))), "damaged"),
        ("no picture where it says one", of(&but(&|v| v["look"]["backdrop"] = "media".into())), "damaged"),
        ("too much text", of(&but(&|v| v["name"] = "x".repeat(70_000).into())), "too large"),
        ("far too much", with(&good, &itxt(&vec![b' '; (2 << 20) + 1])), "too large"),
        ("a side too large", [&good[..8], &chunk(b"IHDR", &[0, 1, 0, 0, 0, 0, 0, 9, 8, 2, 0, 0, 0]), &good[33..]].concat(), "too large"),
        ("a file too large", [&good[..], &vec![0; 12 << 20]].concat(), "too large"),
    ] {
        let why = refused(what, &bytes);
        assert!(why.contains(says), "{what}: {why}");
    }
    // What another app writes beside it (when it was made, with what) is no matter.
    let more = [chunk(b"tEXt", b"Software\0Some editor"), chunk(b"iTXt", b"Title\0\0\0\0\0https://example.com"), itxt(text.to_string().as_bytes())].concat();
    assert_eq!(open(&put("noted.png", &with(&good, &more))).unwrap().name, "Good");
    // A look out of all bounds is brought into them.
    let wild = open(&put("wild.png", &of(&but(&|v| v["look"]["feel"] = json!({ "radius": 1e300, "gap": -5, "border": "\u{202e}", "borders": 7, "opacity": { "bar": 1e9 } }))))).unwrap();
    assert!(wild.look.feel.radius <= crate::feel::RADIUS_MOST && wild.look.feel.gap == 0 && wild.look.feel.solid[4] == Some(100));
    assert_eq!(kept(), (0, 0));
}

/// A card says a font's name, and never a letter of the font.
#[test]
fn a_card_and_a_file_have_no_font_in_them() {
    let _alone = alone();
    let look = Look { theme: 1, font: Some("Inter".into()), ..Default::default() };
    let card = super::card(&look, "Letters", "", &Extras::default()).unwrap();
    let file = made(&themes::create("Letters", look).unwrap(), "").unwrap();
    for bytes in [&card, &file] {
        assert!(bytes.windows(5).any(|w| w == b"Inter"));
        for table in [b"glyf", b"cmap", b"OTTO", b"ttcf", b"hhea"] {
            assert!(!bytes.windows(4).any(|w| w == table), "{table:?}");
        }
    }
}

// ---- What goes with a theme (see `wall`) ----

fn extras(wall: Value) -> Extras {
    Extras { note: "Best <b>late</b>\nat night".into(), wall: crate::wall::Wall::read(&wall) }
}

/// The note and the wallpaper go round in a file and in a card, over the desktop and the
/// glass on each theme there is, and the shelf keeps them; over anything else no wallpaper
/// is in either.
#[test]
fn a_note_and_a_wallpaper_go_round_with_every_theme() {
    let _alone = alone();
    for wall in [json!({ "workshop_id": "1234567890", "title": "Quiet sky" }), json!({ "default": "aurora_2", "title": "Aurora" })] {
        for theme in theme::LISTED {
            for backdrop in [Behind::Theme, Behind::Desktop, Behind::Glass] {
                wiped();
                let look = Look { theme, backdrop, ..Default::default() };
                let saved = themes::create_with("Sent", look.clone(), extras(wall.clone())).unwrap();
                assert_eq!(themes::by_id(&saved.id).unwrap().extras.wall, saved.extras.wall, "kept on the shelf");
                let goes = matches!(backdrop, Behind::Desktop | Behind::Glass);
                for (kind, bytes) in [("noobifytheme", made(&saved, "").unwrap()), ("png", super::card(&look, "Sent", "", &saved.extras).unwrap())] {
                    let opened = open(&put(&format!("goes.{kind}"), &bytes)).unwrap();
                    assert_eq!(opened.extras.note, "Best late at night");
                    assert_eq!(opened.extras.wall.as_ref().map(crate::wall::Wall::json), goes.then(|| wall.clone()), "{theme} over {backdrop:?} in a {kind}");
                    assert_eq!(accept(&opened).unwrap().extras, opened.extras);
                }
            }
        }
    }
    // One with neither says nothing of them.
    let plain = super::card(&Look::default(), "Plain", "", &Extras::default()).unwrap();
    assert!(text_of(&plain).get("note").is_none() && text_of(&plain).get("wallpaper").is_none());
}

/// A wallpaper that is anything but a number or a plain name, or a note that leads out, and
/// the theme is refused; a note too long is cut, and its tags and unseen letters are gone.
#[test]
fn a_strangers_wallpaper_and_note_are_not_believed() {
    let _alone = alone();
    let look = Look { theme: 8, backdrop: Behind::Glass, ..Default::default() };
    let card = super::card(&look, "Good", "", &extras(json!({ "workshop_id": "5", "title": "x" }))).unwrap();
    let file = parts(None);
    let both = |key: &str, v: &Value| {
        let mut said = text_of(&card);
        said[key] = v.clone();
        let mut f = file.clone();
        let mut manifest: Value = serde_json::from_slice(&f[0].1).unwrap();
        manifest[key] = v.clone();
        f[0].1 = manifest.to_string().into_bytes();
        [open(&put("odd.png", &with(&card, &itxt(said.to_string().as_bytes())))), open(&put("odd.noobifytheme", &zipped(&f)))]
    };
    for bad in [
        json!({ "workshop_id": "../../common/x", "title": "x" }),
        json!({ "workshop_id": "5; calc", "title": "x" }),
        json!({ "workshop_id": 5, "title": "x" }),
        json!({ "default": "../myprojects/x", "title": "x" }),
        json!({ "default": "a/b", "title": "x" }),
        json!({ "default": "a b", "title": "x" }),
        json!({ "default": "x", "title": "https://evil.example" }),
        json!({ "default": "x", "title": "x", "file": "C:/x/project.json" }),
        json!({ "url": "steam://run/1" }),
        json!("5"),
        Value::Null,
    ] {
        for opened in both("wallpaper", &bad) {
            let why = opened.expect_err(&bad.to_string());
            assert!(why.contains("left alone"), "{bad}: {why}");
        }
    }
    for bad in ["see https://evil.example", "C:/Windows", "../up", "javascript:x"] {
        for opened in both("note", &json!(bad)) {
            assert!(opened.expect_err(bad).contains("a link or a path"));
        }
    }
    for opened in both("note", &json!(format!("<i>\u{202e}{}", "x".repeat(4000)))) {
        assert_eq!(opened.unwrap().extras.note, "x".repeat(140));
    }
    assert!(super::card(&look, "Good", "", &Extras { note: "at https://evil.example".into(), wall: None }).unwrap_err().contains("note can't have"));
    assert_eq!(kept(), (0, 0));
}

/// The card shows them: its strip is taller for them, and only for them.
#[test]
fn a_card_shows_its_note_and_its_wallpaper() {
    let _alone = alone();
    let look = Look { theme: 6, backdrop: Behind::Glass, ..Default::default() };
    let high = |e: &Extras| image::load_from_memory(&super::card(&look, "Tall", "", e).unwrap()).unwrap().into_rgb8();
    let plain = high(&Extras::default());
    let both = high(&Extras { note: "w".repeat(140), ..extras(json!({ "workshop_id": "5", "title": "Quiet sky" })) });
    assert!(both.height() > plain.height() + 60 && both.width() == plain.width());
    let ground = *both.get_pixel(1, both.height() - 1);
    let ink = |rows: std::ops::Range<u32>| rows.flat_map(|y| (0..both.width()).map(move |x| (x, y))).filter(|(x, y)| both.get_pixel(*x, *y) != &ground).count();
    let from = plain.height() - 4;
    assert!((0..3).all(|n| ink(from + 26 * n..from + 26 * (n + 1)) > 200), "a line each: two of the note, one of the wallpaper");
    assert_eq!(ink(both.height() - 6..both.height()), 0, "and none cut off");
    // A note of one line has the room of one.
    let short = high(&Extras { note: "Best at night".into(), wall: None });
    assert_eq!((short.height(), both.height()), (plain.height() + 26 + 14, plain.height() + 3 * 26 + 14));
}
