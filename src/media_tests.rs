use super::*;

/// A file made by ffmpeg from `args`, called `name` whatever is in it. None where there is no ffmpeg to
/// make it with (nor then to play it).
pub(crate) fn made_by(name: &str, args: &[&str]) -> Option<PathBuf> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = crate::store::test_run().join(format!("media-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let at = dir.join(name);
    if !crate::youtube::has_tool("ffmpeg") {
        return None;
    }
    let out = ffmpeg().args(["-loglevel", "error"]).args(args).arg(&at).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    Some(at)
}

pub(crate) fn gif() -> Option<PathBuf> {
    made_by("a.gif", &["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=10:duration=2"])
}

/// `secs` of moving picture with sound, chapters' worth of words and a place in it.
pub(crate) fn film(name: &str, size: &str, rate: u32, secs: f32) -> Option<PathBuf> {
    let video = format!("testsrc2=size={size}:rate={rate}:duration={secs}");
    let sound = format!("sine=frequency=440:duration={secs}");
    let codec: &[&str] = if name.ends_with("webm") { &["-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-c:a", "libopus"] } else { &["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"] };
    let mut args = vec!["-f", "lavfi", "-i", &video, "-f", "lavfi", "-i", &sound, "-pix_fmt", "yuv420p", "-metadata", "title=secret holiday", "-metadata", "location=+48.85+002.35/", "-metadata", "comment=secret"];
    args.extend(codec);
    made_by(name, &args)
}

fn has(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// Every picture of a film, as one sum.
fn pictures(at: &Path) -> String {
    let out = ffmpeg().args(["-loglevel", "error", "-i"]).arg(at).args(["-map", "0:v:0", "-f", "md5", "-"]).output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_kind_is_told_by_what_a_file_starts_with() {
    for (bytes, kind) in [
        (&b"\xff\xd8\xff\xe0"[..], Some(Kind::Jpeg)),
        (b"\x89PNG\r\n\x1a\n....", Some(Kind::Png)),
        (b"RIFF\0\0\0\0WEBPVP8 ", Some(Kind::WebP)),
        (b"GIF89a..", Some(Kind::Gif)),
        (b"\0\0\0\x20ftypisom", Some(Kind::Mp4)),
        (b"\0\0\0\x14ftypqt  ", Some(Kind::Mov)),
        (b"\x1a\x45\xdf\xa3\x01\0\0\0\0\0\0\x1fB\x82\x84webm", Some(Kind::WebM)),
        (b"\x1a\x45\xdf\xa3\x01\0\0\0\0\0\0\x1fB\x82\x88matroska", None),
        (b"MZ\x90\0", None),
        (b"#EXTM3U\nhttp://example.com/a.ts", None),
        (b"RIFF\0\0\0\0WAVE", None),
        (b"<svg xmlns=", None),
        (b"", None),
    ] {
        assert_eq!(Kind::of(bytes), kind, "{bytes:?}");
    }
    for k in Kind::ALL {
        assert_eq!(Kind::named(&format!("x.{}", k.ending())), Some(k));
        assert!(Kind::ENDINGS.contains(&k.ending()));
    }
}

/// A video is kept without its sound and its words, and its picture is the same to the
/// last pixel.
#[test]
fn a_video_is_kept_silent_and_says_nothing() {
    for name in ["a.mp4", "a.mov", "a.webm"] {
        let Some(at) = film(name, "320x180", 24, 1.5) else { return };
        let whole = std::fs::read(&at).unwrap();
        assert!(has(&whole, b"secret") && said_of(&at, &[]).unwrap().sound, "{name}: nothing to take out");
        let taken = take(&at).unwrap();
        assert_eq!((taken.kind, taken.moves), (Kind::named(name).unwrap(), true));
        assert!(!has(&taken.bytes, b"secret") && !has(&taken.bytes, b"+48.85"), "{name}: its words are still there");
        let kept = at.with_file_name(format!("kept-{name}"));
        std::fs::write(&kept, &taken.bytes).unwrap();
        let said = said_of(&kept, &taken.kind.open()).unwrap();
        assert!(!said.sound && (said.wide, said.high) == (320, 180) && (said.length - 1.5).abs() < 0.2, "{name}: {said:?}");
        assert_eq!(pictures(&kept), pictures(&at), "{name}: its picture changed");
        // Taken again, it is the same file: one copy, however often it is passed on.
        assert_eq!(super::taken(taken.bytes.clone()).unwrap().bytes, taken.bytes, "{name}");
    }
}

/// A GIF loses its notes and what was hidden after its end, and no picture.
#[test]
fn a_gif_is_kept_without_its_notes() {
    let Some(at) = gif() else { return };
    let plain = std::fs::read(&at).unwrap();
    let frames = |b: &[u8]| {
        let mut all = Vec::new();
        decode::animation(b, |f, ms| {
            all.push((f.into_raw(), ms));
            true
        })
        .unwrap();
        all
    };
    // (After its header and colours, before its first block.)
    let after = 13 + if plain[10] & 0x80 != 0 { 3 << ((plain[10] & 7) + 1) } else { 0 };
    let mut noted = plain[..after].to_vec();
    noted.extend_from_slice(b"\x21\xfe\x06secret\0");
    noted.extend_from_slice(b"\x21\xff\x0bXMP DataXMP\x06secret\0");
    noted.extend_from_slice(&plain[after..]);
    noted.extend_from_slice(b"PK\x03\x04secret");
    let taken = super::taken(noted.clone()).unwrap();
    assert!(taken.moves && taken.kind == Kind::Gif && !has(&taken.bytes, b"secret"));
    assert!(has(&taken.bytes, b"NETSCAPE2.0"), "it no longer goes round");
    assert_eq!(frames(&taken.bytes), frames(&noted));
    assert_eq!(frames(&taken.bytes).len(), 20);
}

/// A WebP that moves becomes a film as long as it was; one that doesn't is a picture.
#[test]
fn a_moving_webp_is_filmed() {
    let Some(at) = made_by("a.webp", &["-f", "lavfi", "-i", "testsrc2=size=164x94:rate=10:duration=2,format=rgb24,crop=161:91:0:0:exact=1", "-pix_fmt", "bgra", "-c:v", "libwebp_anim", "-loop", "0"]) else { return };
    let taken = take(&at).unwrap();
    assert_eq!((taken.kind, taken.moves), (Kind::Mp4, true));
    let film = at.with_file_name("film.mp4");
    std::fs::write(&film, &taken.bytes).unwrap();
    let said = said_of(&film, &Kind::Mp4.open()).unwrap();
    assert!((said.wide, said.high) == (162, 92) && (said.length - 2.0).abs() < 0.15, "{said:?}");
    let still = webp(&image::RgbImage::from_pixel(40, 30, image::Rgb([9, 90, 200]))).unwrap();
    assert_eq!(super::taken(still.clone()).unwrap(), Taken { kind: Kind::WebP, moves: false, bytes: still });
}

/// What isn't a picture or a video is refused by what is in it, whatever it is called, and
/// so is one out of bounds; nothing is left behind of any.
#[test]
fn what_is_not_a_picture_or_a_video_is_refused() {
    let dir = crate::store::test_run().join("disguised");
    std::fs::create_dir_all(&dir).unwrap();
    let said = |name: &str, bytes: &[u8]| {
        let at = dir.join(name);
        std::fs::write(&at, bytes).unwrap();
        take(&at).expect_err(name)
    };
    let unread = NOT_ONE;
    assert_eq!(said("program.png", b"MZ\x90\0 not a picture"), unread);
    assert_eq!(said("program.mp4", b"MZ\x90\0 not a video"), unread);
    assert_eq!(said("list.mp4", b"#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1:9/a.ts\n"), unread);
    assert_eq!(said("list.gif", b"ffconcat version 1.0\nfile /etc/passwd\n"), unread);
    assert_eq!(said("empty.webm", b""), unread);
    assert!(said("bomb.png", &crate::decode::tests::bomb()).contains("too large"));
    assert!(take(&dir.join("gone.png")).unwrap_err().contains("couldn't be opened"));
    let huge = dir.join("huge.mp4");
    std::fs::File::create(&huge).unwrap().set_len(VIDEO_MOST + 1).unwrap();
    assert!(take(&huge).unwrap_err().contains("too large"));
    if crate::youtube::has_tool("ffmpeg") {
        // The right start and nothing after it; and a film's start on a program.
        assert_eq!(said("start.mp4", b"\0\0\0\x18ftypisom\0\0\0\0isomiso2 and then nothing"), unread);
        assert_eq!(said("start.webm", b"\x1a\x45\xdf\xa3\x01\0\0\0\0\0\0\x1fB\x82\x84webm and then nothing"), unread);
        let long = made_by("long.mp4", &["-f", "lavfi", "-i", "color=size=32x32:rate=1:duration=620", "-c:v", "libx264", "-preset", "ultrafast"]).unwrap();
        assert!(take(&long).unwrap_err().contains("too long"));
        // Sound alone.
        let sound = made_by("sound.mp4", &["-f", "lavfi", "-i", "sine=duration=1", "-c:a", "aac"]).unwrap();
        assert_eq!(take(&sound).unwrap_err(), unread);
    }
}

#[test]
fn a_video_on_its_side_is_as_wide_as_it_is_shown() {
    let said = |more: &str| said_in(&format!("Input #0\n  Duration: 00:01:02.50, start: 0\n  Stream #0:0(und): Video: h264 (High), yuv420p, 1920x1080 [SAR 1:1], 30 fps\n{more}")).unwrap();
    assert_eq!(said(""), Said { length: 62.5, wide: 1920, high: 1080, sound: false });
    let phone = said("    Side data:\n      displaymatrix: rotation of -90.00 degrees\n  Stream #0:1: Audio: aac\n");
    assert_eq!(phone, Said { length: 62.5, wide: 1080, high: 1920, sound: true });
    assert_eq!(said("      displaymatrix: rotation of 180.00 degrees\n").wide, 1920);
    assert_eq!(said_in("  Duration: N/A, start: 0\n Video: gif, 10x10"), None);
}

/// What is sent is at most 1080p, thirty pictures a second, silent and within its bound,
/// from where the loop begins; a small GIF goes as it is.
#[test]
fn what_is_sent_is_small_and_silent() {
    let Some(at) = film("big.mp4", "2560x1440", 60, 3.0) else { return };
    let plays = |kind, start| Some(crate::own_wallpaper::Loop { kind, hard: false, start });
    let sent_ = sent(&at, plays(Kind::Mp4, 1.0)).unwrap();
    let to = at.with_file_name("sent.mp4");
    std::fs::write(&to, &sent_.bytes).unwrap();
    let said = said_of(&to, &Kind::Mp4.open()).unwrap();
    assert!((said.wide, said.high, said.sound) == (1920, 1080, false) && (said.length - 2.0).abs() < 0.1, "{said:?}");
    assert!(sent_.bytes.len() as u64 <= SENT_MOST && !has(&sent_.bytes, b"secret"));
    let text = String::from_utf8(ffmpeg().arg("-i").arg(&to).output().unwrap().stderr).unwrap();
    assert!(text.contains(" 30 fps"), "{text}");
    let gif = gif().unwrap();
    assert_eq!(sent(&gif, plays(Kind::Gif, 0.0)).unwrap().bytes, std::fs::read(&gif).unwrap());
}

/// A WebP of `size` that moves, each of its pictures shown for as many milliseconds.
pub(crate) fn moving_webp(size: u32, shown: &[u32]) -> Vec<u8> {
    let part = |name: &[u8], body: &[u8]| [name, &(body.len() as u32).to_le_bytes(), body, &[0u8][..body.len() % 2]].concat();
    let three = |n: u32| n.to_le_bytes()[..3].to_vec();
    let mut all = b"WEBP".to_vec();
    all.extend(part(b"VP8X", &[vec![2, 0, 0, 0], three(size - 1), three(size - 1)].concat()));
    all.extend(part(b"ANIM", &[0; 6]));
    for (n, ms) in shown.iter().enumerate() {
        let picture = webp(&image::RgbImage::from_pixel(size, size, image::Rgb([90 * n as u8, 60, 120]))).unwrap();
        all.extend(part(b"ANMF", &[three(0), three(0), three(size - 1), three(size - 1), three(*ms), vec![2], picture[12..].to_vec()].concat()));
    }
    [b"RIFF", &(all.len() as u32).to_le_bytes()[..], &all].concat()
}

/// A picture that says it is shown for minutes, or for hours, is filmed for as long as a loop
/// is at most.
#[test]
fn a_picture_shown_for_hours_is_filmed_for_a_minute() {
    if !crate::youtube::has_tool("ffmpeg") {
        return;
    }
    for ms in [120_000, 0xff_ffff] {
        let taken = super::taken(moving_webp(16, &[ms, 100])).unwrap();
        let at = crate::store::test_run().join(format!("hours-{ms}.mp4"));
        std::fs::write(&at, &taken.bytes).unwrap();
        let said = said_of(&at, &Kind::Mp4.open()).unwrap();
        assert!((said.length - LOOP_LONGEST).abs() < 0.1, "{ms}: {said:?}");
    }
}

/// What a video's words say of its length and its size is not what it is, wherever they say it:
/// in a word, or in the name of one, on a line of its own like one of ffmpeg's.
#[test]
fn a_videos_words_dont_speak_for_it() {
    let long = ["-f", "lavfi", "-i", "color=size=32x32:rate=1:duration=620"];
    let wide = ["-f", "lavfi", "-i", "color=size=4160x16:rate=5:duration=1"];
    let x264 = ["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"];
    for (name, film, word, says) in [
        ("long.mp4", long, "title=Duration: 00:00:02.00, x", "too long"),
        ("wide.mp4", wide, "comment=Video: 32x32", "too large"),
        ("long line.mp4", long, "A\n  Duration: 00:00:02.00, B=x", "too long"),
        ("wide line.mp4", wide, "A\n  Stream #0:0: Video: h264, 32x32, B=x", "too large"),
    ] {
        let Some(at) = made_by(name, &[&film[..], &x264, &["-movflags", "use_metadata_tags", "-metadata", word]].concat()) else { return };
        assert!(take(&at).expect_err(name).contains(says), "{name}: {word}");
    }
}

/// Nor are they taken for ffmpeg's own lines as those are read.
#[test]
fn only_ffmpegs_own_lines_say_how_long_and_how_large() {
    let text = "  Metadata:\n    title           : Duration: 00:00:02.00, x\n    comment         : Stream #0:0: Video: 32x32\n    note            : rotation of 90.00 degrees\n  Duration: 00:10:20.00, start: 0.000000\n  Stream #0:0(und): Video: h264, yuv420p, 4160x16, 5 fps\n";
    assert_eq!(said_in(text).unwrap(), Said { length: 620.0, wide: 4160, high: 16, sound: false });
    assert!(said_in(&text.replace("  Duration: 00:10:20.00", "  Duration: N/A")).is_none());
}

/// A GIF that isn't laid out as one to its end keeps nothing but its whole pictures either:
/// not its notes, not what was put after them, nor what was put in with how it goes round.
#[test]
fn a_gif_spoiled_at_its_end_keeps_no_more() {
    let Some(at) = gif() else { return };
    let plain = std::fs::read(&at).unwrap();
    let after = 13 + if plain[10] & 0x80 != 0 { 3 << ((plain[10] & 7) + 1) } else { 0 };
    let with = |note: &[u8], end: &[u8]| [&plain[..after], note, &plain[after..plain.len() - 1], end].concat();
    let note = b"\x21\xfe\x06secret\0";
    for (what, bytes) in [
        ("another file after it", with(note, b"\x99PK\x03\x04secret")),
        ("no end", with(note, b"")),
        ("a note cut short", with(note, b"\x21\xfe\x20secret")),
        ("a picture cut short", with(note, b"\x2c\0\0\0\0\x08\0\x08\0\0\x02\x20secret")),
        ("more than how often it goes round", with(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\x06secret\0", b"\x3b")),
    ] {
        let taken = super::taken(bytes).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(taken.moves && !has(&taken.bytes, b"secret") && !has(&taken.bytes, b"PK\x03\x04"), "{what}");
        assert!(taken.bytes.ends_with(b"\0\x3b") && super::taken(taken.bytes.clone()).unwrap() == taken, "{what}: it isn't whole");
    }
}

/// Filming has its time and no more, whether it is the pictures that take long or ffmpeg
/// that stops taking them.
#[test]
fn filming_ends_when_its_time_is_up() {
    if !crate::youtube::has_tool("ffmpeg") {
        return;
    }
    assert_eq!(filmed_within(&moving_webp(512, &[60_000, 100]), Duration::from_millis(5)).unwrap_err(), TOO_SLOW);
    let mut deaf = ffmpeg();
    deaf.args(["-loglevel", "error", "-re", "-f", "lavfi", "-i", "color=size=16x16:rate=1:duration=60", "-f", "null", "-"]);
    let begun = Instant::now();
    let mut film = Filming::by(deaf, (16, 16), Duration::from_millis(400)).unwrap();
    assert!(film.pictures.as_mut().unwrap().write_all(&vec![0; 4 << 20]).is_err(), "it took them all");
    assert!(!film.ended() && begun.elapsed() < Duration::from_secs(20), "{:?}", begun.elapsed());
}
