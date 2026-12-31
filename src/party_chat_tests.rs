use super::*;

/// What came of the room and goes to it is the whole program's: one test at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let held = ONE.lock().unwrap_or_else(|e| e.into_inner());
    *RULES.lock().unwrap() = Rules { here: true, ..Default::default() };
    HEARD.lock().unwrap().clear();
    OUT.lock().unwrap().clear();
    crate::hue::pulse(None);
    held
}

fn us() -> People {
    People { me: "aaaaaaaaaaaa".into(), names: [("host", "Hana"), ("aaaaaaaaaaaa", "me"), ("bbbbbbbbbbbb", "Bo")].map(|(a, b)| (a.to_owned(), b.to_owned())).into() }
}

const ME: &str = "aaaaaaaaaaaa";
const BO: &str = "bbbbbbbbbbbb";

fn said_by(from: &str, id: &str, text: &str) -> Value {
    json!({"chat": {"id": id, "from": from, "name": "x", "text": text}})
}

fn texts(c: &Chat) -> Vec<String> {
    c.rows.iter().map(|r| if let Row::Line(l) = r { l.text.clone() } else { "--".into() }).collect()
}

fn out() -> Vec<Value> {
    outgoing().iter().map(|t| serde_json::from_str(t).unwrap()).collect()
}

/// Writes `text` and sends it.
fn say(c: &mut Chat, text: &str, now: f64) -> Said {
    c.draft = text.into();
    c.say(now, ME, false)
}

// ---- What may be said

/// The same words the relay's own test cleans, to the same: what either lets by, the other does.
#[test]
fn words_are_cleaned_of_what_hides_turns_or_piles_up() {
    for (is, was) in [
        ("hello", "hello"),
        ("abc", "a\u{202e}b\u{202a}c\u{2066}\u{2069}\u{200e}\u{200f}\u{61c}"),
        ("ab", "a\u{0}\u{7}\u{1b}\u{7f}\u{9f}b"),
        ("a b", "a\r\n\t  b"),
        ("ab", "a\u{200b}\u{feff}\u{2060}\u{ad}b"),
        ("", "\u{202e}\u{200b} \u{2067}"),
        ("Z\u{301}\u{302}algo", "Z\u{301}\u{302}\u{303}\u{304}\u{305}\u{306}algo"),
        ("caf\u{e9} cafe\u{301}", "caf\u{e9} cafe\u{301}"),
        ("\u{1f44d}\u{1f3fd} \u{2764}\u{fe0f}", "\u{1f44d}\u{1f3fd} \u{2764}\u{fe0f}"),
        ("\u{1f469}\u{200d}\u{1f4bb}", "\u{1f469}\u{200d}\u{1f4bb}"),
        ("\u{645}\u{631}\u{62d}\u{628}\u{627}", "\u{645}\u{631}\u{62d}\u{628}\u{627}"),
    ] {
        assert_eq!(said(was, MOST), is, "{was:?}");
    }
    assert_eq!(said(&"x".repeat(999), MOST).chars().count(), 240);
    assert_eq!(said(&"\u{1f389}".repeat(999), MOST).chars().count(), 240);
}

/// A few hundred thousand letters nobody would write: what comes out is always plain, on one
/// line and no longer than it may be, and cleaning it again changes nothing.
#[test]
fn whatever_is_said_comes_out_plain() {
    const ODD: [char; 34] = [
        'a', 'Z', ' ', '\n', '\t', '\r', '\0', '\u{7}', '\u{1b}', '\u{7f}', '\u{85}', '\u{9f}', '\u{ad}', '\u{61c}', '\u{200b}', '\u{200d}', '\u{200e}', '\u{200f}', '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{feff}', '\u{301}', '\u{489}', '\u{20dd}', '\u{fe0f}', '\u{1f389}', '\u{1f3fd}', '\u{2764}', '\u{e0061}', '\u{f0f3}', '\u{4e00}', '\u{915}',
    ];
    let mut x = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as usize % n
    };
    for _ in 0..4000 {
        let long = next(600);
        let made: String = (0..long).map(|_| if next(5) == 0 { char::from_u32(next(0x11_0000) as u32).unwrap_or('?') } else { ODD[next(ODD.len())] }).collect();
        let is = said(&made, MOST);
        assert!(is.chars().count() <= MOST, "{made:?}");
        let mut marks = 0;
        for c in is.chars() {
            let n = c as u32;
            assert!(!c.is_control() && !matches!(n, 0x202a..=0x202e | 0x2066..=0x2069 | 0x200e | 0x200f | 0x61c | 0x200b | 0xfeff | 0xe000..=0xf8ff), "{c:?} of {made:?}");
            marks = if mark(c) { marks + 1 } else { 0 };
            assert!(marks <= 2, "{is:?}");
        }
        assert_eq!(said(&is, MOST), is, "{made:?}");
    }
}

/// Anything a room might send is taken without a word of complaint: none of it panics, and
/// nothing grows past what it may.
#[test]
fn whatever_the_room_sends_is_taken_or_left() {
    let _one = alone();
    let mut c = Chat::default();
    let long = "x".repeat(20_000);
    let odd = [json!(null), json!(true), json!(-1), json!(1e300), json!(""), json!(long), json!([]), json!({}), json!({"text": 5}), json!({"text": long, "from": long, "name": long, "id": long}), json!({"text": "hi", "from": "host"}), json!([{"text": "a"}, 5, {"chat": {}}]), json!({"from": BO}), json!({"text": "", "track": {"id": "javascript:alert(1)", "title": "x"}})];
    let words = ["chat", "chats", "typing", "chat_cleared", "chat_error", "chat_enabled", "chat_muted", "chat_mutes", "n"];
    let mut now = 0.0;
    for a in words {
        for b in words {
            for v in &odd {
                for w in &odd {
                    heard(&json!({a: v, b: w}));
                    now += 0.01;
                }
            }
            c.step(now, &us(), false);
        }
    }
    for _ in 0..3000 {
        heard(&said_by(BO, "same", "again"));
    }
    assert!(HEARD.lock().unwrap().len() <= MOST_HEARD);
    c.step(now, &us(), false);
    assert!(c.rows.len() <= MOST_ROWS && c.held.len() <= 60 && c.bubbles.len() <= BUBBLES);
    for r in &c.rows {
        if let Row::Line(l) = r {
            assert!(l.text.chars().count() <= MOST && l.name.chars().count() <= 40 && l.id.len() <= 40 && l.from.len() <= 16);
        }
    }
}

/// A relay that cleans nothing (or someone's own) gets nothing past this side: not in the
/// words, nor in a name, nor in a song's.
#[test]
fn what_comes_in_is_cleaned_here_too() {
    let _one = alone();
    let mut c = Chat::default();
    let bad = format!("{}\u{202e}a\u{301}\u{301}\u{301}\u{301}\0\n{}", "z", "y".repeat(900));
    let line = |id: &str| json!({"id": id, "from": "nobody1", "name": bad, "text": bad, "track": {"id": "youtube:NQabcdefghi", "title": bad, "artist": bad}});
    heard(&json!({"chat": line("a")}));
    heard(&json!({"chats": [line("b")]}));
    c.step(1.0, &us(), false);
    assert_eq!(c.rows.len(), 2);
    let plain = |s: &str, most: usize| assert!(s.chars().count() == most && s.starts_with("za\u{301}\u{301}") && !s.contains(['\u{202e}', '\0', '\n']) && s.matches('\u{301}').count() == 2, "{s:?}");
    for r in &c.rows {
        let Row::Line(l) = r else { panic!("{r:?}") };
        let song = l.song.as_ref().unwrap();
        (plain(&l.text, MOST), plain(&l.name, 40), plain(&song.title, 120), plain(&song.artist, 120));
    }
    let b = &c.bubbles[0];
    (plain(&b.text, MOST), plain(&b.name, 40));
}

/// A song goes along by its name in a service alone. No address, no file of a PC's, no page.
#[test]
fn only_a_song_goes_along_and_nothing_to_open() {
    let _one = alone();
    for bad in ["https://evil.example/a", "http://127.0.0.1", "javascript:alert(1)", "file:///etc/passwd", "local:abc", "youtube:", "youtube:a b", "youtube:../x", "youtube:https://x", "spotify:playlist:abc", "spotify:track:", "\\\\host\\share", "data:text/html,x"] {
        assert_eq!(Song::read(&json!({"id": bad, "title": "x"})), None, "{bad}");
    }
    let v = json!({"id": "youtube:NQ-mm1H7uJw", "title": "Night\u{202e}vision", "artist": "Daft Punk", "art": "https://evil.example/p.png", "url": "https://evil.example"});
    let song = Song::read(&v).unwrap();
    assert_eq!((song.title.as_str(), song.artist.as_str()), ("Nightvision", "Daft Punk"));
    let t = song.track().unwrap();
    assert_eq!((t.uri.as_str(), t.name.as_str(), t.art.clone(), t.art_big.clone()), ("youtube:NQ-mm1H7uJw", "Nightvision", None, None));
    assert_eq!(Song::of(&crate::api::Track { uri: "local:c:/music/a.mp3".into(), name: "a".into(), ..Default::default() }), None, "a file of this PC's is nobody else's");
}

/// Neither the chat nor its view has any way to open an address, or to fetch or show a
/// picture from one: there is no such call in them.
#[test]
fn there_is_nothing_in_the_chat_that_opens_or_fetches() {
    for (name, code) in [("party_chat", include_str!("party_chat.rs")), ("views/chat", include_str!("views/chat.rs")), ("emoji", include_str!("emoji.rs"))] {
        let code: String = code.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n").split("#[cfg(test)]").next().unwrap().to_owned();
        for word in ["open_url", concat!("Open", "Url"), "hyperlink", "Hyperlink", "link_to", "webbrowser", "http", "from_uri", "egui::Image", "want_art", "cover(&", "fs::", "File", "store::", "log::", "println", "note("] {
            // (`decode::cover` reads a picture compiled in.)
            let code = code.replace("crate::decode::cover(", "");
            assert!(!code.contains(word), "{name}: {word}");
        }
    }
}

// ---- How fast

#[test]
fn three_at_once_and_three_more_every_two_seconds() {
    let mut b = Bucket::default();
    let at = |b: &mut Bucket, t: f64, n: usize| (0..n).filter(|_| b.take(t)).count();
    assert_eq!(at(&mut b, 100.0, 9), 3);
    assert_eq!(at(&mut b, 100.5, 9), 0);
    assert_eq!(at(&mut b, 100.7, 9), 1);
    assert_eq!(at(&mut b, 102.7, 9), 3);
    assert_eq!(at(&mut b, 1000.0, 9), 3, "never more, however long it was quiet");
    // (A clock that goes back gives nothing.)
    assert_eq!(at(&mut b, 0.0, 9), 0);
}

/// Out: the fourth in a moment stays written, and nothing goes.
#[test]
fn what_is_said_too_fast_stays_in_the_box() {
    let _one = alone();
    let mut c = Chat::default();
    for i in 0..3 {
        assert_eq!(say(&mut c, &format!("m{i}"), 10.0), Said::Sent);
    }
    assert_eq!((say(&mut c, "m3", 10.0), c.draft.as_str()), (Said::Slow, "m3"));
    assert!(c.notice().is_some());
    assert_eq!(out().iter().filter(|m| m["chat"].is_object()).count(), 3);
    assert_eq!(c.say(10.7, ME, false), Said::Sent);
    assert_eq!(say(&mut c, "\u{202e} \u{200b}", 20.0), Said::Nothing);
    assert_eq!(say(&mut c, "a\u{202e}b\u{301}\u{301}\u{301}\u{301}", 20.0), Said::Sent);
    assert_eq!(out().last().unwrap()["chat"]["text"], "ab\u{301}\u{301}", "cleaned before it goes");
}

/// In: whatever a sender manages to send, no more of it shows than anyone may say; and what a
/// slow line brings in one go is not lost, only a moment later.
#[test]
fn a_sender_too_fast_for_the_room_is_held_to_it_here() {
    let _one = alone();
    let mut c = Chat::default();
    for i in 0..60 {
        heard(&said_by(BO, &format!("b{i}"), &format!("{i}")));
    }
    heard(&said_by("host", "h", "from the host"));
    c.step(50.0, &us(), false);
    assert_eq!(texts(&c), ["0", "1", "2", "from the host"], "three of theirs, and nobody else waits for them");
    assert!(c.wakes(50.0).unwrap() < 0.21, "looked at again soon");
    c.step(50.7, &us(), false);
    assert_eq!(texts(&c).len(), 5);
    for t in 52..90 {
        c.step(t as f64, &us(), false);
    }
    assert_eq!(texts(&c).len(), 1 + MOST_HELD, "and past a dozen waiting, let go");
    assert_eq!(texts(&c)[4], "3", "in the order they were said");
}

/// The room's connection only sets the words down: however many come, and with the window
/// holding the chat all the while, none of them takes any time from the song after them.
#[test]
fn the_song_never_waits_for_the_chat() {
    let _one = alone();
    let window = chat();
    let big = json!({"chats": (0..5).map(|i| json!({"id": format!("{i}"), "from": BO, "text": "\u{1f389}".repeat(240)})).collect::<Vec<_>>()});
    let done = std::thread::spawn(move || {
        let mut most = Duration::ZERO;
        for _ in 0..2000 {
            let from = Instant::now();
            heard(&big);
            most = most.max(from.elapsed());
        }
        most
    });
    let from = Instant::now();
    while !done.is_finished() {
        assert!(from.elapsed() < Duration::from_secs(20), "it waits for the window");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(window);
    let most = done.join().unwrap();
    println!("2000 of the largest chat messages: the slowest set down in {most:?}");
    assert_eq!(HEARD.lock().unwrap().len(), MOST_HEARD, "and only so many are kept");
    let code = include_str!("along.rs");
    // The song is said before the chat is, at every turn of both connections.
    assert_eq!(code.matches("if !tell_chat(&mut ws).await {").count(), 5);
    for (at, _) in code.match_indices("if !tell_chat(&mut ws).await {") {
        let before: String = code[..at].lines().rev().take(4).collect();
        assert!(before.contains("self.tick(&mut ws"), "{before}");
    }
}

// ---- The room's and one's own

/// Said here, it shows at once, faint; heard back it is as any other, once, in the room's
/// order. Refused or never heard back, it is back in the box.
#[test]
fn what_one_says_shows_at_once_and_is_never_lost() {
    let _one = alone();
    let mut c = Chat::default();
    say(&mut c, "first", 10.0);
    let Row::Line(l) = &c.rows[0] else { panic!() };
    assert!(l.mine && l.waiting());
    let n = out()[0]["chat"]["n"].clone();
    heard(&said_by(BO, "b", "hey"));
    heard(&json!({"chat": {"id": "r1", "from": ME, "text": "first", "n": n}}));
    c.step(10.1, &us(), false);
    assert_eq!(c.rows.iter().filter(|r| matches!(r, Row::Line(l) if l.text == "first" && l.mine && !l.waiting())).count(), 1);
    assert_eq!(c.rows.len(), 2);

    say(&mut c, "second", 20.0);
    let n = out()[0]["chat"]["n"].clone();
    heard(&json!({"chat_error": "slow", "n": n}));
    c.step(20.1, &us(), false);
    assert_eq!((c.rows.len(), c.draft.as_str()), (2, "second"));
    assert!(c.notice().is_some());

    c.say(30.0, ME, false);
    c.step(35.9, &us(), false);
    assert_eq!(c.rows.len(), 3);
    c.draft = "something new".into();
    c.step(36.1, &us(), false);
    assert_eq!((c.rows.len(), c.draft.as_str()), (2, "something new"), "not over what is written meanwhile");
}

/// Only a relay that says it has a chat is sent any of it: an older one is told nothing at
/// all, and shows no chat.
#[test]
fn an_older_relay_is_sent_nothing() {
    let _one = alone();
    came_in(false);
    heard(&json!({"now": null, "listeners": 1, "asks": true, "reacts": true, "likes": true}));
    assert!(!rules().here && !on());
    let mut c = Chat::default();
    say(&mut c, "hello?", 10.0);
    c.wrote(10.0);
    assert!(out().is_empty());
    heard(&json!({"now": null, "chat": true}));
    assert!(rules().here);
}

#[test]
fn typing_is_told_now_and_then_and_goes_after_three_seconds() {
    let _one = alone();
    let mut c = Chat { draft: "hel".into(), ..Default::default() };
    for t in [10.0, 10.2, 11.0, 11.4, 11.5, 12.9] {
        c.wrote(t);
    }
    assert_eq!(out().iter().filter(|m| m["typing"] == true).count(), 2, "every second and a half");
    c.draft = "/party".into();
    c.wrote(20.0);
    c.draft = "  ".into();
    c.wrote(30.0);
    assert!(out().is_empty(), "nor for noobify's own words, or none");

    let typing = |c: &mut Chat, from: &str, t: f64| {
        heard(&json!({"typing": {"from": from}}));
        c.step(t, &us(), false);
    };
    typing(&mut c, BO, 40.0);
    assert_eq!(c.typing_words(), "Bo is typing");
    typing(&mut c, "host", 41.0);
    assert_eq!(c.typing_words(), "Bo and Hana are typing");
    typing(&mut c, ME, 41.1);
    assert_eq!(c.typing_words(), "Bo and Hana are typing", "never oneself");
    c.step(42.99, &us(), false);
    assert_eq!(c.typing_words(), "Bo and Hana are typing");
    c.step(43.0, &us(), false);
    assert_eq!(c.typing_words(), "Hana is typing");
    heard(&said_by("host", "h1", "done"));
    c.step(43.1, &us(), false);
    assert_eq!(c.typing_words(), "", "said: no longer typing it");
}

// ---- What there is to see

#[test]
fn a_line_between_what_is_said_on_one_song_and_the_next() {
    let _one = alone();
    let mut c = Chat::default();
    playing("youtube:a", "One");
    heard(&said_by(BO, "1", "nice"));
    c.step(0.5, &us(), false);
    playing("youtube:a", "One");
    c.step(1.0, &us(), false);
    assert_eq!(texts(&c), ["--", "nice"]);
    playing("youtube:b", "Two\u{202e}");
    playing("youtube:c", "Three");
    c.step(5.0, &us(), false);
    assert_eq!(c.rows.iter().map(|r| if let Row::Playing(t) = r { t.clone() } else { "said".into() }).collect::<Vec<_>>(), ["One", "said", "Three"], "a song said again is no new one, and one nobody spoke on is passed over");
}

/// What was said before one came in is over the song that was on then; what is there already
/// isn't there twice; and none of it pops up.
#[test]
fn what_was_said_before_one_came_goes_before() {
    let _one = alone();
    let mut c = Chat::default();
    came_in(false);
    heard(&json!({"chat": true}));
    playing("youtube:a", "Now");
    heard(&json!({"chats": [{"id": "1", "from": BO, "text": "a"}, {"id": "2", "from": "", "name": "Gone", "text": "\u{1f389}"}]}));
    heard(&json!({"chats": [{"id": "3", "from": "host", "text": "c"}]}));
    c.step(1.0, &us(), false);
    assert_eq!(texts(&c), ["a", "\u{1f389}", "c", "--"]);
    assert_eq!((c.unread, c.bubbles.len(), c.party.is_some()), (0, 0, false));
    heard(&said_by(BO, "4", "live"));
    c.step(2.0, &us(), false);
    came_in(false);
    heard(&json!({"chats": [{"id": "3", "from": "host", "text": "c"}, {"id": "4", "from": BO, "text": "live"}, {"id": "5", "from": BO, "text": "missed"}]}));
    c.step(3.0, &us(), false);
    assert_eq!(texts(&c), ["a", "\u{1f389}", "c", "--", "live", "missed"]);
}

#[test]
fn a_bubble_stays_four_seconds_and_a_half_then_goes_softly() {
    let _one = alone();
    let mut c = Chat::default();
    heard(&said_by(BO, "1", "hey"));
    c.step(10.0, &us(), false);
    let b = c.bubbles[0].clone();
    assert_eq!((b.from.as_str(), b.name.as_str(), b.text.as_str()), (BO, "Bo", "hey"));
    assert_eq!([10.0, 14.4, 14.5].map(|t| b.shows(t)), [1.0; 3]);
    let half = b.shows(14.5 + BUBBLE_FADE / 2.0);
    assert!((0.4..0.6).contains(&half), "{half}");
    assert!(b.shows(14.5 + BUBBLE_FADE) < 1e-6);
    assert!((c.wakes(10.0).unwrap() - 4.5).abs() < 0.01, "and the window is woken for it");
    c.step(14.8, &us(), false);
    assert_eq!(c.bubbles.len(), 1);
    c.step(14.86, &us(), false);
    assert_eq!(c.bubbles.len(), 0);
}

/// One at a time, each for a while of its own; and one for each who speaks, their newest in
/// place of the last. Four at most; one's own none.
#[test]
fn bubbles_take_turns_one_a_sender() {
    let _one = alone();
    let mut c = Chat::default();
    heard(&said_by(BO, "1", "one"));
    heard(&said_by("host", "2", "two"));
    c.step(10.0, &us(), false);
    heard(&said_by(BO, "3", "three"));
    heard(&said_by(ME, "4", "mine"));
    c.step(11.0, &us(), false);
    let all = |c: &Chat| c.bubbles.iter().map(|b| (b.text.clone(), b.born)).collect::<Vec<_>>();
    assert_eq!(all(&c), [("three".to_owned(), 10.0), ("two".to_owned(), 11.0)], "saying more makes nobody's turn longer");
    assert!((c.wakes(11.0).unwrap() - (TURN - 1.0)).abs() < 1e-6, "drawn again as the turn passes");
    c.step(10.0 + TURN - 0.01, &us(), false);
    assert_eq!(c.bubble().unwrap().text, "three");
    c.step(10.0 + TURN, &us(), false);
    assert_eq!(all(&c), [("two".to_owned(), 10.0 + TURN)], "the next, its whole time before it");
    // Alone, what one says next has all of its own time.
    heard(&said_by("host", "5", "five"));
    c.step(13.0, &us(), false);
    assert_eq!(all(&c), [("five".to_owned(), 13.0)]);
    // A crowd: whoever shows stays, and the newest wait.
    for i in 0..6 {
        heard(&said_by(&format!("m{i}"), &format!("x{i}"), &format!("hi {i}")));
    }
    c.step(13.5, &us(), false);
    assert_eq!(all(&c).into_iter().map(|b| b.0).collect::<Vec<_>>(), ["five", "hi 3", "hi 4", "hi 5"]);
    assert_eq!(c.bubbles.len(), BUBBLES);
}

/// With the chat in sight nothing pops up and nothing is unread; shut again, both.
#[test]
fn what_is_read_as_it_comes_is_not_unread() {
    let _one = alone();
    let mut c = Chat::default();
    heard(&said_by(BO, "1", "hey"));
    c.step(10.0, &us(), false);
    c.drawn(true);
    assert_eq!((c.unread, c.bubbles.len()), (1, 1));
    c.open = true;
    c.drawn(true);
    assert_eq!((c.unread, c.bubbles.len()), (0, 0), "opened: read, and nothing in the way");
    heard(&said_by(BO, "2", "you"));
    c.step(11.0, &us(), false);
    c.open = true;
    c.drawn(true);
    c.drawn(true);
    assert_eq!((c.unread, c.bubbles.len()), (0, 0));
    heard(&said_by(BO, "3", "there?"));
    heard(&said_by(BO, "4", "?"));
    c.step(20.0, &us(), false);
    c.drawn(true);
    assert_eq!((c.unread, c.bubbles.len()), (2, 1));
    // (Open in a window put away, nobody reads it.)
    c.open = true;
    c.drawn(false);
    assert_eq!(c.unread, 2);
}

/// Muted, nothing pops up and no party breaks out; it is still said, and still unread.
#[test]
fn a_muted_chat_is_quiet_and_loses_nothing() {
    let _one = alone();
    let mut c = Chat::default();
    heard(&said_by(BO, "1", "party time \u{1f389}"));
    c.step(10.0, &us(), true);
    assert_eq!((c.bubbles.len(), c.party.is_some(), c.unread, c.rows.len()), (0, false, 1, 1));
    // And at once, for what is up already.
    *chat() = Chat::default();
    heard(&said_by(BO, "2", "party time"));
    chat().step(20.0, &us(), false);
    assert!(chat().bubbles.len() == 1 && chat().party.is_some());
    set_muted(true);
    assert!(muted() && crate::config::load().chat_muted);
    assert!(chat().bubbles.is_empty() && chat().party.is_none());
    set_muted(false);
    assert!(!muted() && !crate::config::load().chat_muted);
    *chat() = Chat::default();
}

// ---- The host's say

#[test]
fn the_hosts_say_goes_to_the_room_and_its_word_is_what_shows() {
    let _one = alone();
    came_in(true);
    heard(&json!({"chat": true, "chat_enabled": true, "chat_mutes": []}));
    mute(BO, "who1", true);
    enable(false);
    clear();
    assert_eq!(out(), [json!({"chat_mod": {"mute": BO, "on": true}}), json!({"chat_mod": {"enabled": false}}), json!({"chat_mod": {"clear": true}})]);
    assert_eq!((rules().mutes.len(), rules().off), (0, false), "only asked for so far");
    heard(&json!({"chat": true, "chat_enabled": true, "chat_mutes": [BO, "<b>", 5, "x".repeat(99)]}));
    assert_eq!(rules().mutes, [BO]);

    let mut c = Chat::default();
    heard(&said_by(BO, "1", "hey"));
    c.step(1.0, &us(), false);
    heard(&json!({"chat_cleared": true}));
    c.step(2.0, &us(), false);
    assert_eq!((c.rows.len(), c.unread, c.bubbles.len()), (0, 0, 0));

    // One muted who comes back by another id is muted by that one too.
    hello("cccccccccccc", "who2");
    assert!(out().is_empty());
    hello("cccccccccccc", "who1");
    assert_eq!(out(), [json!({"chat_mod": {"mute": "cccccccccccc", "on": true}})]);
    mute(BO, "who1", false);
    out();
    hello("dddddddddddd", "who1");
    assert!(out().is_empty(), "nor once they aren't any more");
}

/// Off, or muted by the host, there is nothing to say it in; what was said goes with it.
#[test]
fn a_chat_that_is_off_takes_nothing() {
    let _one = alone();
    let mut c = Chat::default();
    heard(&said_by(BO, "1", "hey"));
    c.step(1.0, &us(), false);
    heard(&json!({"chat": true, "chat_enabled": false}));
    c.step(2.0, &us(), false);
    assert!(rules().off && c.rows.is_empty());
    assert_eq!((say(&mut c, "hello", 10.0), c.draft.as_str()), (Said::Refused, "hello"));
    heard(&json!({"chat": true, "chat_enabled": true, "chat_muted": true}));
    assert!(!rules().off && rules().muted);
    assert_eq!(c.say(10.0, ME, false), Said::Refused);
    heard(&json!({"chat": true, "chat_enabled": true}));
    assert_eq!(c.say(10.0, ME, false), Said::Sent);
    assert_eq!(out().len(), 1);
}

/// The host back in its room, which forgot everything meanwhile: as it had the chat, it is.
#[test]
fn a_host_back_in_its_room_has_the_chat_as_it_was() {
    let _one = alone();
    came_in(true);
    heard(&json!({"chat": true, "chat_enabled": false, "chat_mutes": [BO]}));
    came_in(true);
    heard(&json!({"chat": true, "chat_enabled": true, "chat_mutes": []}));
    assert_eq!(out(), [json!({"chat_mod": {"mute": BO, "on": true}}), json!({"chat_mod": {"enabled": false}})]);
    // One that never set anything takes what the room has.
    *RULES.lock().unwrap() = Rules::default();
    came_in(true);
    heard(&json!({"chat": true, "chat_enabled": false, "chat_mutes": [BO]}));
    assert!(out().is_empty() && rules().off && rules().mutes == [BO]);
}

#[test]
fn nothing_of_a_party_outlasts_it() {
    let _one = alone();
    let mut c = Chat::default();
    heard(&json!({"chat": true, "chat_enabled": false, "chat_mutes": [BO]}));
    heard(&json!({"chat": true, "chat_enabled": true, "chat_mutes": [BO]}));
    heard(&said_by(BO, "1", "secret"));
    c.step(1.0, &us(), false);
    c.draft = "half a word".into();
    say(&mut c, "said", 1.0);
    over();
    c.step(2.0, &us(), false);
    assert!(c.rows.is_empty() && c.draft.is_empty() && c.bubbles.is_empty() && out().is_empty());
    assert_eq!(rules(), Rules::default());
    // (And with another host, what the last one said is no longer "the host's".)
    heard(&said_by("host", "2", "I was the host"));
    c.step(10.0, &us(), false);
    new_host();
    c.step(11.0, &us(), false);
    let Row::Line(l) = &c.rows[0] else { panic!() };
    assert_eq!((l.from.as_str(), l.name.as_str()), ("", "Hana"));
}

/// Of the hundreds kept the oldest go.
#[test]
fn no_more_is_kept_than_there_is_room_for() {
    let _one = alone();
    let mut c = Chat::default();
    for i in 0..300 {
        heard(&said_by(BO, &format!("{i}"), &format!("{i}")));
        c.step(i as f64, &us(), false);
    }
    assert_eq!((c.rows.len(), texts(&c)[0].as_str()), (MOST_ROWS, "140"));
    // As much talk as the room likes takes no word of the host's with it.
    heard(&json!({"chat_cleared": true}));
    playing("youtube:a", "One");
    for i in 0..2 * MOST_HEARD {
        heard(&said_by(BO, &format!("more {i}"), "more"));
    }
    c.step(400.0, &us(), false);
    assert_eq!((HEARD.lock().unwrap().len(), &c.rows[0]), (0, &Row::Playing("One".into())));
    assert!(texts(&c).iter().skip(1).all(|t| t == "more"), "{:?}", texts(&c));
}

// ---- Party time

#[test]
fn party_time_is_known_however_it_is_written() {
    for yes in ["party time", "PARTY TIME!!", "it's Party Time.", "\u{1f389}", "ok \u{1faa9} ok"] {
        assert!(wants_party(yes), "{yes}");
    }
    for no in ["", "party", "time to party", "party timeline", "a counterparty time slot is", "partytime"] {
        assert!(!wants_party(no), "{no}");
    }
}

/// `/party` is this noobify's alone: nothing goes to the room, no setting is kept, and again
/// ends it. "party time" goes as any words do, and sets it off here and there; not again and
/// again, however often it is said.
#[test]
fn a_party_breaks_out_and_is_over() {
    let _one = alone();
    let mut c = Chat::default();
    assert_eq!(say(&mut c, " /Party ", 10.0), Said::Party);
    assert!(c.party.is_some() && c.rows.is_empty() && c.draft.is_empty() && out().is_empty());
    assert!(!crate::hue::party() && !crate::config::load().party_mode, "a moment of it, not the setting");
    assert_eq!(say(&mut c, "/party", 11.0), Said::Party);
    assert!(c.party.is_none(), "enough of it");
    say(&mut c, "/party", 12.0);
    assert!(c.party.is_some());
    c.draft = "/party".into();
    c.party = None;
    c.say(13.0, ME, true);
    assert!(c.party.is_none() && c.notice().is_some(), "muted it stays quiet, and says why");

    let mut c = Chat::default();
    let mut times = Vec::new();
    for i in 0..60 {
        heard(&said_by(BO, &format!("{i}"), "PARTY TIME \u{1f389}\u{1faa9}"));
        c.step(100.0 + i as f64, &us(), false);
        times.push(c.party.clone().unwrap().1);
    }
    times.dedup();
    assert_eq!(times.len(), 8, "once in eight seconds of being shouted at: {times:?}");
    say(&mut c, "party time", 200.0);
    assert_eq!(c.party.as_ref().unwrap(), &(ME.to_owned(), 200.0));
    assert_eq!(out().len(), 1, "one message, and nothing beside it");
}

fn gone_wrong<T>(_held: &T) {
    panic!("on purpose");
}

/// Something gone wrong with it held is over with that: the chat goes on, all of it.
#[test]
fn what_goes_wrong_once_leaves_the_chat_open() {
    let _one = alone();
    std::thread::scope(|s| {
        let (chat, rules, heard, out) = (s.spawn(|| gone_wrong(&*chat())), s.spawn(|| gone_wrong(&*RULES.locked())), s.spawn(|| gone_wrong(&*HEARD.locked())), s.spawn(|| gone_wrong(&*OUT.locked())));
        assert!([chat.join(), rules.join(), heard.join(), out.join()].iter().all(Result::is_err));
    });
    assert!(CHAT.is_poisoned() && RULES.is_poisoned() && HEARD.is_poisoned() && OUT.is_poisoned());
    heard(&said_by(BO, "1", "still here"));
    chat().step(10.0, &us(), false);
    assert_eq!(chat().bubble().unwrap().text, "still here");
    clear();
    assert_eq!((rules().here, out().len()), (true, 1));
    *chat() = Chat::default();
    CHAT.clear_poison();
    RULES.clear_poison();
    HEARD.clear_poison();
    OUT.clear_poison();
}

/// The colours go round for a moment and no longer, and not at all with motion reduced.
#[test]
fn the_colours_go_round_for_a_moment() {
    let _one = alone();
    let was = crate::theme::still();
    let ctx = eframe::egui::Context::default();
    crate::theme::set_still(&ctx, false);
    assert!(!crate::hue::wanted());
    crate::hue::pulse(Some(Duration::from_millis(60)));
    assert!(crate::hue::wanted() && !crate::hue::party());
    crate::theme::set_still(&ctx, true);
    assert!(!crate::hue::wanted(), "motion reduced: none of it");
    crate::theme::set_still(&ctx, false);
    std::thread::sleep(Duration::from_millis(80));
    assert!(!crate::hue::wanted());
    crate::theme::set_still(&ctx, was);
}
