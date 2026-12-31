use super::*;

/// What a listener's crash can hold of them, and none of it after.
#[test]
fn nothing_of_the_listeners_is_left_in_a_crash() {
    for (said, left) in [
        (r"C:\Users\sam", r"C:\Users\[user]"),
        (r"Couldn't open C:\Users\Sam One\Music\My Song.mp3: gone", r"Couldn't open C:\Users\[user]\[path]"),
        (r"moved to D:\My Music\Secret Song.flac", "moved to [path]"),
        (r"moved to \\nas\music\x.flac", "moved to [path]"),
        ("open /home/kim/Music/My Song.flac failed", "open /home/[user]/[path]"),
        ("open /Users/alice/x failed", "open /Users/[user]/[path]"),
        ("open /mnt/songs/x failed", "open [path]"),
        ("got https://open.spotify.com/track/1?si=2 back", "got [link] back"),
        ("got spotify:track:4uLU6hMCjMI75M1A2tKUQC back", "got [link] back"),
        ("youtube:dQw4w9WgXcQ has no audio", "[link] has no audio"),
        ("hook https://discord.com/api/webhooks/1/abc failed", "hook [removed webhook] failed"),
        ("Authorization: Bearer abc.defghij123", "Authorization: Bearer [removed]"),
        ("contact alice.smith+test@example.com failed", "contact [email] failed"),
        ("token was eyJhbGciOiJFUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c", "token was [removed]"),
        ("Cookie: sp_dc=AQB1234567890abcdef; sid=9876543210", "Cookie: [removed]"),
        ("refused\nSet-Cookie: sid=12; Path=/\nHost gone", "refused | Set-Cookie: [removed] | Host gone"),
        ("connect to 192.168.1.42:8765 timed out", "connect to [address] timed out"),
        ("peer 100.64.12.34:443 refused", "peer [address] refused"),
        ("no page for \"my secret search\" now", "no page for \"[removed]\" now"),
        // A title with a quote in it, and one broken over two lines.
        ("byte index 1 is not a char boundary; it is inside 'é' (bytes 0..2) of `Don't Stop 'Til`", "byte index 1 is not a char boundary; it is inside \"[removed]\""),
        ("of `one\ntwo` end", "of \"[removed]\" end"),
        ("of `cut off\nhere", "of \"[removed]\""),
        // What is Rust's own, and a number, stays.
        ("called `Option::unwrap()` on a `None` value", "called `Option::unwrap()` on a `None` value"),
        ("called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound, message: \"No such file\" }", "called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound, message: \"[removed]\" }"),
        ("range start index 6 out of range for slice of length 5", "range start index 6 out of range for slice of length 5"),
        ("couldn't lock youtube::STATE at src/youtube.rs", "couldn't lock youtube::STATE at src/youtube.rs"),
        ("assertion `left == right` failed\n  left: 1\n right: 2", "assertion `left == right` failed | left: 1 | right: 2"),
    ] {
        let got = scrub_crash(said);
        assert_eq!(got.replace("[hidden]", "[removed]"), left, "{said}");
        assert_eq!(scrub_crash(&got), got, "scrubbed twice: {said}");
    }
    assert_eq!(without_name("kim ran as Kim, not kimono or _kim", "kim"), "[user] ran as [user], not kimono or _kim");
    assert_eq!(without_name("İ kim İ", "KIM"), "İ [user] İ");
    assert_eq!(without_name("to be", "to"), "to be");
}

/// Any mess of quotes, slashes and wide letters is scrubbed without a crash of its own.
#[test]
fn scrubbing_never_panics() {
    let parts = ["\"", "'", "`", "`Err`", "`Result::", "\u{201c}", "\u{300d}", "é", "İ", " ", "/", "\\", "C:\\", "[user]", "://", "spotify:", "local:", "a", "\n", "日本", "…", "@", "a.bc", "eyJ", "10.0.0.1", ":80", "cookie:", "="];
    let mut seed = 7u32;
    for _ in 0..20_000 {
        let text: String = (0..9).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            parts[(seed >> 16) as usize % parts.len()]
        }).collect();
        tidy(&scrub_crash(&text));
    }
}

/// A crash while the secrets' lock is held says nothing rather than wait for ever.
#[test]
fn a_crash_with_the_secrets_locked_is_told_without_its_words() {
    assert_eq!(scrubbed("token abc", |_| None), "[message withheld]");
    assert_eq!(scrub_crash("all well"), "all well");
}

/// Two crashes at once, or one of the telling itself, are told of once.
#[test]
fn a_crash_of_the_telling_is_not_told() {
    let telling = enter(true);
    assert!(telling.is_some() && enter(false).is_none() && enter(true).is_none());
    // Over, the next is told of, even where the telling was cut short.
    drop(telling);
    assert!(std::panic::catch_unwind(|| {
        let _telling = enter(false).unwrap();
        std::panic::resume_unwind(Box::new(()));
    }).is_err());
    assert!(enter(false).is_some());
    assert!(!IN_PANIC.load(Ordering::SeqCst));
}

#[test]
fn a_place_names_no_folder_of_whoever_built_it() {
    assert_eq!(place(r"src\views.rs", 17000, 43), "src/views.rs:17000:43");
    assert_eq!(place("/home/kim/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/egui-0.37.0/src/ui.rs", 1, 2), "egui-0.37.0/src/ui.rs:1:2");
    assert_eq!(place("/rustc/abc/library/core/src/str/mod.rs", 1, 2), "core/src/str/mod.rs:1:2");
    assert_eq!(place(r"C:\Users\kim\work\thing\src\x.rs", 1, 2), "x.rs:1:2");
}

/// The longest report, with the longest note in the widest letters, is one the server
/// takes; and the message says what the preview says.
#[test]
fn a_report_always_fits() {
    let system = format!("noobify 0.5.8 (stable updates)\nLinux ({}, Wayland), x86_64", "\u{1F3B5}".repeat(60));
    let d = details(&system, 1_798_329_600, View::NowPlaying, &place(&"x".repeat(900), 1, 2), &"\u{1F3B5}\\ ".repeat(900));
    assert!(feedback::chars(&d) <= DETAILS_MAX && d.is_ascii(), "{d}");
    let mut draft = feedback::Draft::about_crash(d.clone());
    let empty = draft.body().unwrap();
    assert!(empty.contains("Crash report: noobify closed unexpectedly.") && empty.contains("\"category\":\"bug\""), "{empty}");
    draft.message = "\u{1F3B5}".repeat(NOTE_MAX);
    let json: serde_json::Value = serde_json::from_str(&draft.body().unwrap()).unwrap();
    assert_eq!(format!("{}\n\n{}", json["message"].as_str().unwrap(), json["diagnostics"].as_str().unwrap()), shown(&draft.message, &d));
    // A name in the note goes too.
    draft.message = r"opened C:\Users\kim\x".into();
    assert!(!draft.body().unwrap().contains("kim"));
    // Beside the form's own details, the crash's are whole.
    let mut form = feedback::Draft::with_facts(true, &feedback::Facts { theme: "t ".repeat(1500), ..Default::default() });
    form.message = "Hi".into();
    assert_eq!(feedback::chars(&form.diagnostics), feedback::DIAGNOSTICS_MAX);
    form.crash = Some(d.clone());
    assert!(!form.details().unwrap().contains("Last crash"));
    form.toggle_crash();
    let both = form.details().unwrap();
    assert!(feedback::chars(&both) <= feedback::DIAGNOSTICS_MAX && both.ends_with(&format!("Last crash:\n{d}")), "{both}");
    assert!(form.body().unwrap().contains("Last crash:"));
    form.toggle_include();
    // Alone, it still says that the version in it is the crash's.
    assert_eq!(form.details(), Some(format!("Last crash:\n{d}")));
    form.toggle_crash();
    assert_eq!(form.details(), None);
    // A crash that takes all the room leaves none beside it, and still goes.
    form.crash = Some("t ".repeat(1500));
    form.toggle_crash();
    form.toggle_include();
    assert_eq!(feedback::chars(&form.details().unwrap()), feedback::DIAGNOSTICS_MAX);
    assert!(form.body().is_ok());
}

#[test]
fn a_run_cut_short_is_told_of_once_and_no_other() {
    let me = Alive { version: "0.5.8".into(), since: 1_798_329_600, last_view: View::Starting, session: 7 };
    let mark = Alive { last_view: View::Artist, since: 1, ..me.clone() };
    let found = left_behind(None, Some(mark.clone()), &me, "noobify 0.5.8").unwrap();
    assert!(found.details.contains("last on Artist") && !found.dismissed, "{}", found.details);
    // Closed as it should; another version's; before the system or the sign-in ended.
    assert_eq!(left_behind(None, None, &me, ""), None);
    assert_eq!(left_behind(None, Some(Alive { version: "0.5.7".into(), ..mark.clone() }), &me, ""), None);
    assert_eq!(left_behind(None, Some(Alive { session: 8, ..mark.clone() }), &me, ""), None);
    // A crash written down says more than the mark; one dismissed is not asked of again.
    let kept = Pending { at: 5, details: "noobify 0.5.8\nsrc/views.rs:1:2".into(), dismissed: false };
    assert_eq!(left_behind(Some(kept.clone()), Some(mark.clone()), &me, ""), Some(kept.clone()));
    let put_away = Pending { dismissed: true, ..kept };
    assert_eq!(left_behind(Some(put_away.clone()), None, &me, ""), Some(put_away.clone()));
    assert!(!left_behind(Some(put_away), Some(mark), &me, "").unwrap().dismissed);
    // What the file says is scrubbed again before it can go out.
    let odd = Pending { at: 5, details: "x\n/home/kim/My Song".into(), dismissed: false };
    assert_eq!(left_behind(Some(odd), None, &me, "").unwrap().details, "x\n/home/[user]/[path]");
    // The mark holds the page's kind by its name, and nothing else of it.
    let json = serde_json::to_string(&me).unwrap();
    assert_eq!(json, r#"{"version":"0.5.8","since":1798329600,"last_view":"Starting","session":7}"#);
    for (i, view) in View::ALL.into_iter().enumerate() {
        assert_eq!(view as usize, i);
    }
}

/// The log keeps to its size, its newest lines whole, and older versions' lines lose
/// the names they had.
#[test]
fn the_log_is_scrubbed_and_never_grows_without_end() {
    let dir = std::env::temp_dir().join(format!("noobify-crash-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("crash.log");
    std::fs::write(&log, "old at C:\\Users\\kim\\x\nfine\n").unwrap();
    trim_log(&log, LOG_MAX).unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "old at C:\\Users\\[user]\\[path]\nfine\n");
    for i in 0..3000 {
        add_line(&log, &format!("line {i} {}\n", "ab ".repeat(20))).unwrap();
    }
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.len() as u64 <= LOG_MAX && text.len() as u64 > LOG_MAX / 4, "{}", text.len());
    assert!(text.lines().all(|l| l.starts_with("line ")) && text.lines().last().unwrap().starts_with("line 2999 "));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tests are no real run: nothing of a crash's is left in, or found.
#[test]
fn a_test_run_leaves_no_mark() {
    assert!(!real());
    // As somebody uses it, and each thing that alone makes it no real run.
    assert!(real_in(false, false, false, false));
    assert!(!real_in(true, false, false, false));
    assert!(!real_in(false, true, false, false));
    assert!(!real_in(false, false, true, false));
    assert!(!real_in(false, false, false, true));
    assert!(include_str!("crash.rs").contains(r#"real_in(cfg!(test), crate::message_box::quiet(), crate::offscreen(), crate::args::all().any(|a| a == "--demo"))"#));
    begin();
    on_view(View::Home);
    assert!(!alive_file().exists() && !pending_file().exists());
    // The hook tells a crash through here, and the window's end takes the mark away.
    // (A checkout on Windows may end its lines with CRLF.)
    let main = include_str!("main.rs").replace("\r\n", "\n");
    let views = include_str!("views.rs").replace("\r\n", "\n");
    assert!(main.contains("crash::panicked(info);") && main.contains("    crash::begin();\n    let run = eframe::run_native("));
    assert!(views.contains("fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {\n        crate::crash::ended();"));
    assert!(include_str!("thumbbar.rs").contains("msg == WM_ENDSESSION && wparam != 0"));
}
