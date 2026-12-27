//! Live stress tests of suggestions and search against the real services. They take
//! minutes and need the network, so they only run when asked for:
//! `cargo test --release stress -- --ignored --nocapture`.

use crate::Locked;
use crate::api::Track;

/// What a listener would call slop or a stray in a suggestion list, with the reason.
fn slop(t: &Track) -> Option<&'static str> {
    let text = format!(" {} {} ", t.name, t.artists).to_lowercase();
    let has = |w: &str| text.contains(w);
    if text.chars().any(|c| c.is_alphabetic() && c as u32 > 0x36F && !('\u{3040}'..='\u{30FF}').contains(&c) && !('\u{AC00}'..='\u{D7AF}').contains(&c)) {
        return Some("script");
    }
    if crate::youtube::elsewhere(&text) {
        return Some("regional");
    }
    for (w, why) in [("mashup", "mashup"), ("slowed", "copy"), ("sped up", "copy"), ("nightcore", "copy"), ("8d", "copy"), (" ai ", "ai"), ("ai cover", "ai"), ("type beat", "beat"), ("1 hour", "long"), ("hour loop", "long"), ("karaoke", "karaoke"), ("reaction", "reaction"), ("lofi", "lofi"), ("lo-fi", "lofi"), ("playlist", "playlist"), ("full album", "album"), ("compilation", "album")] {
        if has(w) {
            return Some(why);
        }
    }
    (t.duration_ms > 0 && !(60_000..=600_000).contains(&t.duration_ms)).then_some("length")
}

#[test]
#[ignore]
fn stress_radio() {
    let seeds = [
        "kanye west runaway", "mf doom accordion", "sza snooze", "taylor swift cruel summer", "radiohead weird fishes",
        "daft punk one more time", "bad bunny titi me pregunto", "drake hotline bling", "billie eilish birds of a feather", "fleetwood mac dreams",
        "kendrick lamar not like us", "a tribe called quest electric relaxation", "burna boy last last", "tame impala let it happen", "frank ocean pink matter",
        "the weeknd blinding lights", "nujabes aruarian dance", "charli xcx 360", "metallica enter sandman", "j dilla so far to go",
    ];
    // `NOOB_SEEDS="a|b"` asks about other songs instead.
    let asked = std::env::var("NOOB_SEEDS").unwrap_or_default();
    let seeds: Vec<&str> = if asked.is_empty() { seeds.to_vec() } else { asked.split('|').collect() };
    let (mut total, mut bad) = (0, 0);
    for q in seeds {
        let Some(cur) = crate::youtube::search_songs(q).into_iter().next() else {
            println!("== {q}: no song found");
            continue;
        };
        let list = crate::dig::radio(&cur, crate::dig::similar(&cur));
        let flagged: Vec<(&str, &Track)> = list.iter().filter_map(|t| slop(t).map(|why| (why, t))).collect();
        total += list.len();
        bad += flagged.len();
        println!("== {q} -> {} | {}: {} songs, {} flagged", cur.name, cur.artists, list.len(), flagged.len());
        for (why, t) in flagged {
            println!("   {why:9} {} | {}", t.name, t.artists);
        }
        for t in list.iter().take(5) {
            println!("   ok        {} | {}", t.name, t.artists);
        }
    }
    println!("TOTAL {total} songs, {bad} flagged");
}

/// Searches for specific songs, and where the one meant lands among the records
/// (the catalogue, as without Spotify) and among the uploads.
#[test]
#[ignore]
fn stress_search() {
    let wanted = [
        ("redbone", "childish gambino", "redbone"), ("bohemian rhapsody", "queen", "bohemian rhapsody"), ("humble", "kendrick lamar", "humble"),
        ("sicko mode", "travis scott", "sicko mode"), ("blinding lights", "the weeknd", "blinding lights"), ("pink matter", "frank ocean", "pink matter"),
        ("lose yourself", "eminem", "lose yourself"), ("hotline bling", "drake", "hotline bling"), ("nights frank ocean", "frank ocean", "nights"),
        ("money trees", "kendrick lamar", "money trees"), ("glimpse of us", "joji", "glimpse of us"), ("luther kendrick", "kendrick lamar", "luther"),
        ("ivy", "frank ocean", "ivy"), ("white ferrari", "frank ocean", "white ferrari"), ("self control", "frank ocean", "self control"),
        ("runaway kanye", "kanye west", "runaway"), ("all of the lights", "kanye west", "all of the lights"), ("accordion", "madvillain", "accordion"),
        ("electric relaxation", "a tribe called quest", "electric relaxation"), ("dreams fleetwood mac", "fleetwood mac", "dreams"), ("creep", "radiohead", "creep"),
        ("superstition", "stevie wonder", "superstition"), ("cruel summer", "taylor swift", "cruel summer"), ("one more time", "daft punk", "one more time"),
        ("get lucky", "daft punk", "get lucky"), ("the less i know the better", "tame impala", "the less i know the better"), ("goosebumps", "travis scott", "goosebumps"),
        ("doomsday mf doom", "mf doom", "doomsday"), ("good days", "sza", "good days"), ("nokia drake", "drake", "nokia"),
    ];
    let norm = crate::lyrics::norm;
    let is = |t: &Track, by: &str, title: &str| norm(&t.artists).contains(&norm(by)) && norm(&t.name).contains(&norm(title));
    let (mut first, mut top3, mut missing, mut shown_first, mut shown_top3) = (0, 0, 0, 0, 0);
    for (q, by, title) in wanted {
        let (records, _, _) = crate::catalog::search(q);
        let at = records.iter().position(|t| is(t, by, title));
        let uploads = crate::youtube::search_songs(q);
        let up = uploads.iter().position(|t| norm(&format!("{} {}", t.name, t.artists)).contains(&norm(by)) && norm(&t.name).contains(&norm(title)));
        // The page as shown: the records and the uploads together.
        let mut rest = uploads.clone();
        rest.retain(|t| !records.iter().any(|k| crate::youtube::same_recording(k, t)));
        let (page, _) = crate::search::order(records.clone(), rest, 5);
        let on_page = page.iter().position(|t| is(t, by, title) || (norm(&format!("{} {}", t.name, t.artists)).contains(&norm(by)) && norm(&t.name).contains(&norm(title))));
        match on_page {
            Some(0) => shown_first += 1,
            Some(n) if n < 3 => shown_top3 += 1,
            _ => {}
        }
        match at {
            Some(0) => first += 1,
            Some(n) if n < 3 => top3 += 1,
            None => missing += 1,
            _ => {}
        }
        let shown: Vec<String> = records.iter().take(3).map(|t| format!("{} | {}", t.name, t.artists)).collect();
        println!("{:28} page #{} record #{} upload #{}  top: {}", q, on_page.map_or("-".into(), |n| (n + 1).to_string()), at.map_or("-".into(), |n| (n + 1).to_string()), up.map_or("-".into(), |n| (n + 1).to_string()), shown.join("  //  "));
    }
    println!("TOTAL {} queries. Records: first {first}, top 3 {top3}, missing {missing}. Page: first {shown_first}, top 3 {shown_top3}", wanted.len());
}

/// Home's "Mixes and sets" for a spread of artists and kinds of music: every card
/// printed, so a stray (a long video that is not a mix) shows.
#[test]
#[ignore]
fn stress_mixes() {
    let topics = std::env::var("NOOB_TOPICS").unwrap_or_else(|_| "Kanye West|Travis Scott|Drake|Daft Punk|Fred again..|Kendrick Lamar|house|drum and bass|Wuki|Taylor Swift|Metallica|lofi hip hop".into());
    for topic in topics.split('|') {
        let cards = crate::youtube::long_mixes(topic);
        println!("{topic}: {}", cards.len());
        for c in cards.iter().take(8) {
            println!("    {} | {}", c.name.chars().take(70).collect::<String>(), c.sub);
        }
    }
}

#[test]
fn a_mix_title_is_a_mix_and_nothing_else() {
    use crate::youtube::is_mix_title;
    for yes in ["the best of kanye west mix", "wuki - beats i can't release (the mixtape vol 2)", "travis scott dj set", "fred again.. boiler room london", "drake playlist 2025"] {
        assert!(is_mix_title(yes), "{yes}");
    }
    for no in ["ep 307 transforming the engine room", "what are the most extreme rollercoasters", "kanye west ai mix", "bollywood nonstop mashup", "travis scott interview"] {
        assert!(!is_mix_title(no), "{no}");
    }
}

/// An upload of 90210 finds its record (album, artist page) in the catalogue.
#[test]
#[ignore]
fn record_of_an_upload() {
    let t = Track { uri: "youtube:x".into(), name: "90210".into(), artists: "Travis Scott".into(), duration_ms: 339_000, ..Default::default() };
    let (artist, title, sure) = crate::lyrics::wanted(&t);
    let r = crate::catalog::find(&artist, &title);
    println!("{artist} / {title} / sure {sure}: {:?}", r.as_ref().map(|r| (&r.album, &r.album_id, &r.artist_id)));
    println!("artist page: {:?}", crate::catalog::artist("Travis Scott").map(|c| c.id));
    let r = r.expect("no record");
    println!("record {} ms; sure {sure}", r.duration_ms);
    assert!(!r.album_id.is_empty());
}

/// Every list that scrolls says which place it keeps (`id_salt`), or is a short box
/// inside a dialog (`max_height`). Left to egui, a scroll area takes an id from where it
/// is drawn, so a page opened where the last one was would open as far down as that
/// one had been scrolled.
#[test]
fn every_scrolling_list_keeps_its_own_place() {
    let files = [("views.rs", include_str!("views.rs")), ("settings.rs", include_str!("settings.rs")), ("stats.rs", include_str!("stats.rs")), ("main.rs", include_str!("main.rs"))];
    let mut loose = Vec::new();
    for (name, text) in files {
        for (i, line) in text.lines().enumerate() {
            if line.contains("ScrollArea::vertical()") && !line.contains("id_salt") && !line.contains("max_height") {
                loose.push(format!("{name}:{}", i + 1));
            }
        }
    }
    assert!(loose.is_empty(), "scroll areas without their own id: {loose:?}");
}

/// A list keeps room beside what it lists for its scrollbar (`theme::SCROLL_GUTTER`):
/// egui's bar floats, 3 points wide at rest and 10 in the words' own colour once
/// pointed at, and without that room it is drawn over the list's last column (one's
/// own stats card had it over its span's "All" and its third figure). Only the theme
/// sets that room, and the party recap takes it away, whose own padding, twice as
/// wide as the bar, holds it. A list with no room to keep hides its bar instead
/// (`ScrollBarVisibility::AlwaysHidden`) and says some other way that it goes on.
#[test]
fn only_the_recap_takes_away_the_room_a_list_keeps_for_its_scrollbar() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut found, mut read) = (Vec::new(), 0);
    let mut dirs = vec![src.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") && path.file_name().is_some_and(|n| n != "stress.rs") {
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                read += 1;
                let n = text.lines().filter(|l| l.contains(concat!("floating_allocated", "_width")) || l.contains(concat!("ScrollStyle::", "floating()")) || l.contains(concat!("ScrollStyle::", "thin()"))).count();
                if n > 0 {
                    found.push((path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/"), n));
                }
            }
        }
    }
    found.sort();
    assert!(read > 50, "the sources weren't read: {read} files in {}", src.display());
    assert_eq!(found, [("recap.rs".to_owned(), 2), ("theme.rs".to_owned(), 1)], "a list's room for its scrollbar is changed somewhere new: its bar would lie over what it lists");
}

/// What the song bank's keeper would do with this PC's bank, without doing it:
/// `cargo test --release -- --ignored bank_plan --nocapture`. Also times looking the
/// bank over.
#[test]
#[ignore]
fn bank_plan() {
    let t = std::time::Instant::now();
    let songs = crate::bank::songs();
    let looked = t.elapsed();
    let cfg = crate::config::load();
    let now = crate::now_secs();
    let t = std::time::Instant::now();
    let (out, left) = crate::bank::plan(&songs, cfg.bank_gb.max(1) as u64 * 1_000_000_000, cfg.bank_full == 1, now);
    let planned = t.elapsed();
    let total: u64 = songs.iter().map(|s| s.bytes).sum();
    let gone: Vec<&crate::bank::Song> = songs.iter().filter(|s| out.contains(&s.key)).collect();
    let never = gone.iter().filter(|s| s.last.is_none()).count();
    let saved = songs.iter().filter(|s| s.saved).count();
    let played = songs.iter().filter(|s| s.last.is_some()).count();
    println!("bank: {} songs, {:.2} GB; {saved} saved, {played} ever played", songs.len(), total as f64 / 1e9);
    println!("would let go of {} songs ({never} never played), {:.2} GB; {:.2} GB left", gone.len(), gone.iter().map(|s| s.bytes).sum::<u64>() as f64 / 1e9, left as f64 / 1e9);
    println!("looking over the bank took {looked:?}, planning {planned:?}");
}

/// Times what a listener waits for, against the real services, cold (nothing known
/// yet) and then warm (asked again). Run it with a home of its own, so nothing of
/// this PC's is used or changed:
/// `APPDATA=<empty folder> cargo test --release -- --ignored benchmark --nocapture`.
#[test]
#[ignore]
fn benchmark() {
    use std::time::{Duration, Instant};
    assert!(!crate::config::dir().join("config.json").exists(), "give the benchmark an empty APPDATA of its own");
    let time = |f: &mut dyn FnMut() -> usize| {
        let t = Instant::now();
        let n = f();
        (t.elapsed(), n)
    };
    let mut rows: Vec<(String, Duration, Duration, usize)> = Vec::new();
    let mut twice = |name: &str, f: &mut dyn FnMut() -> usize| {
        let (cold, n) = time(f);
        let (warm, _) = time(f);
        println!("{name:<34} cold {:>7.0} ms   warm {:>7.0} ms   ({n})", cold.as_secs_f64() * 1e3, warm.as_secs_f64() * 1e3);
        rows.push((name.to_owned(), cold, warm, n));
    };
    let q = "travis scott goosebumps";
    twice("YouTube search", &mut || crate::youtube::search_songs(q).len());
    twice("Catalogue search (Deezer)", &mut || crate::catalog::search(q).0.len());
    twice("SoundCloud search", &mut || crate::youtube::sound_search(q, 20).len());
    twice("Artist found by name", &mut || crate::catalog::artist("Travis Scott").map_or(0, |_| 1));
    let id = crate::catalog::artist("Travis Scott").map(|c| c.id).unwrap_or_default();
    twice("Artist's top songs", &mut || crate::catalog::top(&id, 10).len());
    let seeds = crate::catalog::top(&id, 3);
    twice("Home's YouTube shelves", &mut || {
        let s = crate::youtube::home_shelves(&seeds);
        s.finds.len() + s.long.len() + s.playlists.len()
    });
    twice("Dig: first songs", &mut || crate::dig::stream(&crate::dig::Filter::default(), &[]).len());
    // A song starting: its first audio arriving, then the whole of it; then again,
    // from the bank.
    let song = || crate::youtube::ensure(crate::youtube::Source::Video("2a8PgqWrc_4".into(), None));
    let t = Instant::now();
    let cache = song();
    let mut first = None;
    while t.elapsed() < Duration::from_secs(90) {
        let (bytes, done) = cache.arrived();
        if bytes > 0 && first.is_none() {
            first = Some(t.elapsed());
        }
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let whole = t.elapsed();
    let t = Instant::now();
    let again = song().arrived();
    println!(
        "{:<34} first audio {:>5.0} ms   whole {:>6.0} ms   from the bank {:.1} ms ({} bytes)",
        "Song start (YouTube)",
        first.unwrap_or_default().as_secs_f64() * 1e3,
        whole.as_secs_f64() * 1e3,
        t.elapsed().as_secs_f64() * 1e3,
        again.0
    );
}

/// Skipping about fast, forward and back, lands on the right song and plays it, and
/// only that song is fetched: the ones passed on the way never reach YouTube. Plays
/// at no volume, into a profile of its own (run with APPDATA and LOCALAPPDATA set to
/// an empty folder): `cargo test --release skip_burst -- --ignored --nocapture`.
#[test]
#[ignore]
fn skip_burst() {
    use std::time::{Duration, Instant};
    assert!(std::env::var("APPDATA").is_ok_and(|a| a.contains("Temp")), "needs a profile of its own");
    let song = |id: &str| Track { uri: format!("youtube:{id}"), name: format!("song {id}"), ..Default::default() };
    // Only the songs it should land on are real; the rest are never asked for.
    let mut queue: Vec<Track> = (0..12).map(|i| song(&format!("nosuchvid{i:02}"))).collect();
    queue[5] = song("2a8PgqWrc_4");
    queue[3] = song("dQw4w9WgXcQ");
    let player = crate::player::PlayerHandle::start(true, None, std::sync::Arc::new(|| {}), 0.0).unwrap();
    let wait_playing = |want: usize, secs: u64| {
        let start = Instant::now();
        loop {
            let s = player.state.locked();
            if s.index == Some(want) && s.playing && !s.loading {
                return start.elapsed();
            }
            assert!(start.elapsed() < Duration::from_secs(secs), "stuck: on {:?}, playing {}, loading {}, error {:?}", s.index, s.playing, s.loading, s.error);
            drop(s);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    player.play_tracks(queue, 0);
    // Next 7, back 3, on 1, back 1, on 1: song 5, at 60-140 ms a press.
    for (i, forward) in [true, true, true, true, true, true, true, false, false, false, true, false, true].into_iter().enumerate() {
        std::thread::sleep(Duration::from_millis(60 + (i as u64 * 37) % 80));
        if forward { player.next() } else { player.prev() }
    }
    println!("landed on 5, playing after {:?}", wait_playing(5, 60));
    // Again while it plays: back and forth onto song 3.
    for forward in [true, true, false, false, false, false, true, false] {
        std::thread::sleep(Duration::from_millis(70));
        if forward { player.next() } else { player.prev() }
    }
    println!("landed on 3, playing after {:?}", wait_playing(3, 60));
    // Asked of YouTube: the songs landed on, the first song (started at once) and the
    // first skip after a song had been playing a while (a lone skip starts at once
    // too). None of the songs passed in between.
    let asked = crate::youtube::ASKED.lock().unwrap().clone();
    println!("asked of YouTube: {asked:?}");
    let passed: Vec<&String> = asked.iter().filter(|k| k.contains("nosuchvid") && !k.contains("nosuchvid00") && !k.contains("nosuchvid06")).collect();
    assert!(passed.is_empty(), "songs skipped past were fetched: {passed:?}");
}
