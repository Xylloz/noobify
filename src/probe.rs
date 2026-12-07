//! Developer tool (`--probe`): checks which Spotify endpoints work for this account.
use crate::{api::Api, auth::Auth, config};
use librespot_core::SpotifyUri;

fn show(label: &str, body: &str) {
    let short: String = body.chars().take(700).collect();
    println!("== {label}\n{short}\n");
}

struct Stderr;
impl log::Log for Stderr {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("librespot") && m.level() <= log::Level::Debug
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            let line: String = crate::secrets::redacted(&r.args().to_string()).chars().take(300).collect();
            eprintln!("[{} {}] {line}", r.level(), r.target());
        }
    }
    fn flush(&self) {}
}

/// `--probe-session`: connects the playback session with the token of the saved
/// sign-in, never the browser, with librespot's log on screen.
pub fn session() {
    use librespot_core::{Session, SessionConfig, authentication::Credentials};
    let _ = log::set_logger(&Stderr);
    log::set_max_level(log::LevelFilter::Debug);
    let cfg = config::load();
    let token = match Auth::resume(&cfg.client_id, &cfg.refresh_token).and_then(|a| a.token()) {
        Ok(t) => t,
        Err(e) => return println!("sign-in failed: {e}"),
    };
    println!("signed in as the player itself: {}", cfg.client_id == crate::auth::player_id());
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let session = Session::new(SessionConfig::default(), None);
        match session.connect(Credentials::with_access_token(token), false).await {
            Ok(()) => println!("SESSION OK as {}", session.username().len()),
            Err(e) => println!("SESSION FAILED: {e:?}"),
        }
    });
}

/// `--probe-sync`: see `lists::probe`.
pub fn sync() {
    let Ok(player) = crate::player::PlayerHandle::start(false, None, std::sync::Arc::new(|| {}), 0.0) else { return println!("couldn't connect to Spotify") };
    if let Err(e) = player.through(|session| async move { crate::lists::probe(&session).await }) {
        println!("couldn't connect to Spotify: {e}");
    }
}

/// `--probe-lyrics <n>`: for the last `n` different songs played whose audio is in
/// the song bank, what lyrics are found, whether their lines are timed, and for how
/// many of those lines the words' own times are known from what is heard.
pub fn lyrics(most: usize) {
    let player = crate::player::PlayerHandle::start(false, None, std::sync::Arc::new(|| {}), 0.0).ok();
    let spotify = |t: &crate::api::Track| {
        let id = t.uri.strip_prefix("spotify:track:")?.to_owned();
        player.as_ref()?.through(|session| async move { crate::shelf::lyrics(&session, &id).await }).ok()?
    };
    let mut songs: Vec<crate::api::Track> = Vec::new();
    for t in crate::dig::history().into_iter().rev() {
        if songs.len() < most && !songs.iter().any(|s| s.uri == t.uri) && crate::youtube::matched_id(&t).is_some() && crate::youtube::length_of(&t).is_some() {
            songs.push(t);
        }
    }
    let (mut with_words, mut with_times, mut lines_timed, mut lines_known, mut any_known) = (0, 0, 0, 0, 0);
    for t in &songs {
        let found = crate::lyrics::fetch_heard(t, &spotify);
        let timed: Vec<(usize, u32)> = found.lines.iter().enumerate().filter(|(_, l)| !l.1.is_empty()).filter_map(|(i, l)| Some((i, l.0?))).collect();
        let known = timed.iter().filter(|(i, start)| {
            let end = found.lines[i + 1..].iter().find_map(|l| l.0);
            crate::lyrics::sung(&found.lines[*i].1, *start, end, end.unwrap_or(start + 5000), &found.heard).is_some()
        }).count();
        with_words += !found.lines.is_empty() as usize;
        with_times += !timed.is_empty() as usize;
        lines_timed += timed.len();
        lines_known += known;
        any_known += (known * 2 >= timed.len().max(1) && !timed.is_empty()) as usize;
        let off = crate::youtube::length_of(t).map_or(0, |ms| ms as i64 - t.duration_ms as i64) / 1000;
        println!("{:8} {:>3} lines {:>3} timed {:>3} word-timed  heard {:+}s  {:28} {}", t.uri.split(':').next().unwrap_or_default(), found.lines.len(), timed.len(), known, off, found.source, format!("{} - {}", t.artists, t.name).chars().take(46).collect::<String>());
    }
    println!("{} songs: {with_words} with words, {with_times} with timed lines, {any_known} with most lines word-timed; {lines_known} of {lines_timed} timed lines have their words' times", songs.len());
}

/// `--probe-library`: what the session says the listener's Spotify library holds.
/// Counts and a few names only.
pub fn library() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let started = std::time::Instant::now();
        let session = match crate::session::open(Err("the probe asks for no new sign-in".into())).await {
            Ok(s) => s,
            Err(e) => return println!("session failed: {e}"),
        };
        println!("{:5.2}s session open", started.elapsed().as_secs_f32());
        match crate::shelf::playlists(&session).await {
            Ok(lists) => {
                println!("{:5.2}s {} playlists, {} with a picture", started.elapsed().as_secs_f32(), lists.len(), lists.iter().filter(|l| l.art.is_some()).count());
                for l in lists.iter().take(4) {
                    println!("        {} (owner {} letters) {:?}", l.name, l.owner.len(), l.art.as_deref().map(|a| &a[..a.len().min(40)]));
                }
            }
            Err(e) => println!("playlists failed: {e}"),
        }
        if let Ok(liked) = crate::shelf::liked_timed(&session).await {
            let liked: Vec<String> = liked.into_iter().map(|(uri, _)| uri).collect();
            let songs = crate::shelf::songs(&session, &liked[..liked.len().min(100)]).await;
            println!("{:5.2}s the newest {} liked songs read, first: {:?}", started.elapsed().as_secs_f32(), songs.len(), songs.first().map(|t| format!("{} - {}", t.artists, t.name)));
        }
        match crate::shelf::library(&session).await {
            Ok((lists, albums, artists)) => println!("{:5.2}s library: {} playlists ({} pictured), {} albums, {} artists", started.elapsed().as_secs_f32(), lists.len(), lists.iter().filter(|c| c.art.is_some()).count(), albums.len(), artists.len()),
            Err(e) => println!("library failed: {e}"),
        }
        for set in ["collection", "artist"] {
            match crate::shelf::kept(&session, set).await {
                Ok(found) => {
                    let kinds = |kind: &str| found.iter().filter(|(uri, _)| uri.starts_with(kind)).count();
                    println!("{:5.2}s {set}: {} kept ({} tracks, {} albums, {} artists), newest {:?}", started.elapsed().as_secs_f32(), found.len(), kinds("spotify:track:"), kinds("spotify:album:"), kinds("spotify:artist:"), found.first());
                }
                Err(e) => println!("{set} failed: {e}"),
            }
        }
    });
}

/// `--probe-play`: plays one track for a few seconds with librespot's log on screen.
pub fn play() {
    use librespot_playback::{audio_backend, config::{AudioFormat, PlayerConfig}, mixer::{self, MixerConfig}, player::Player};
    let _ = log::set_logger(&Stderr);
    log::set_max_level(log::LevelFilter::Debug);
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let session = match crate::session::open({ let cfg = config::load(); Auth::resume(&cfg.client_id, &cfg.refresh_token).and_then(|a| a.token()) }).await {
            Ok(s) => s,
            Err(e) => return println!("session failed: {e}"),
        };
        let mixer = mixer::find(None).unwrap()(MixerConfig::default()).unwrap();
        let backend = audio_backend::find(None).unwrap();
        let player = Player::new(PlayerConfig::default(), session, mixer.get_soft_volume(), move || backend(None, AudioFormat::default()));
        let mut events = player.get_player_event_channel();
        player.load(SpotifyUri::from_uri("spotify:track:6bUNEbXT7HovLW6BgPCBsb").unwrap(), true, 0);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(12), async {
            while let Some(ev) = events.recv().await {
                let line: String = format!("{ev:?}").chars().take(160).collect();
                println!("EVENT {line}");
            }
        })
        .await;
    });
}

pub fn run() {
    if crate::args::all().any(|a| a == "--remote") {
        let cfg = config::load();
        let api = Api::new(Auth::resume(&cfg.client_id, &cfg.refresh_token).expect("resume"));
        println!("devices: {}", api.get("/me/player/devices").map(|v| v["devices"].as_array().into_iter().flatten().map(|d| format!("{} ({}, active={}, vol={})", d["name"], d["type"], d["is_active"], d["volume_percent"])).collect::<Vec<_>>().join("; ")).unwrap_or_else(|e| e));
        println!("player: {}", api.get("/me/player").map(|v| format!("playing={} pos={} item={} / {} repeat={} shuffle={}", v["is_playing"], v["progress_ms"], v["item"]["name"], v["item"]["uri"], v["repeat_state"], v["shuffle_state"])).unwrap_or_else(|e| e));
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--yt-play").nth(1) {
        let volume = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0.001f32.to_bits()));
        let begun = std::time::Instant::now();
        let _playing = crate::youtube::play(if id.contains(' ') { crate::youtube::Source::Match(id, 369, "probe-match".into(), Default::default()) } else { crate::youtube::Source::Video(id, crate::args::all().skip_while(|a| a != "--as").nth(1).map(|song| (song, 0))) }, false, volume, |_| false, move |ev| match ev {
            crate::youtube::Event::Playing(ms) => println!("EVENT playing at {ms} (t={:.1}s)", begun.elapsed().as_secs_f32()),
            crate::youtube::Event::Paused(ms) => println!("EVENT paused at {ms}"),
            crate::youtube::Event::Ended => println!("EVENT ended"),
            crate::youtube::Event::Failed(e) => println!("EVENT failed: {e}"),
            crate::youtube::Event::Cut => println!("EVENT cut (offline)"),
            crate::youtube::Event::Length(ms) => println!("EVENT length {ms} ms"),
        });
        std::thread::sleep(std::time::Duration::from_secs(9));
        println!("device says sound is heard {} ms after it is handed over", crate::output::DEVICE_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed));
        for ms in [1_800_000, 60_000, 3_000_000] {
            println!("SEEK {ms} (t={:.1}s)", begun.elapsed().as_secs_f32());
            _playing.seek(ms);
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--viz-test").nth(1) {
        // Runs the visualiser's analysis over a banked song as if it were playing, at
        // 60 frames a second, and prints what the bars would do. Makes no sound.
        let track = crate::api::Track { uri: format!("youtube:{id}"), ..Default::default() };
        let Some(path) = crate::youtube::banked_file(&track) else { return println!("not in the song bank") };
        let rate = 48000u32;
        let audio = crate::youtube::decode_mono(&path, 30, 20, rate as usize);
        if audio.is_empty() {
            return println!("could not decode");
        }
        let mut viz = crate::viz::Viz::new();
        let (step, mut beats, mut was, mut sum, mut top, mut frames) = (rate as usize / 60, 0, 0.0f32, 0.0f32, 0usize, 0usize);
        let mut spent = std::time::Duration::ZERO;
        for (n, block) in audio.chunks(step).enumerate() {
            crate::viz::tap(crate::viz::Source::Output, block, rate as f32);
            let began = std::time::Instant::now();
            let (bars, _) = viz.bars(64, 1.0 / 60.0, true);
            spent += began.elapsed();
            let bars = bars.to_vec();
            if viz.beat() > was {
                beats += 1;
            }
            was = viz.beat();
            sum += bars.iter().sum::<f32>() / 64.0;
            top += bars.iter().filter(|b| **b > 0.97).count();
            frames += 1;
            if n % 90 == 45 {
                let row: String = bars.iter().map(|b| [' ', '.', ':', '-', '=', '+', '*', '#', '@'][(b * 8.0) as usize]).collect();
                println!("{:5.1}s |{row}| beat {:.2}", n as f32 / 60.0, viz.beat());
            }
        }
        println!("analysis cost: {:.0} microseconds a frame", spent.as_micros() as f32 / frames as f32);
        println!("frames {frames}, mean height {:.2}, bars pinned at the top {:.1}%, beats {beats} in 20 s (= {} a minute)", sum / frames as f32, top as f32 * 100.0 / (frames * 64) as f32, beats * 3);
        return;
    }
    if let Some(spec) = crate::args::all().skip_while(|a| a != "--facts").nth(1) {
        // "<youtube id>|<video title>|<channel>"
        let mut parts = spec.split('|');
        let track = crate::api::Track { uri: format!("youtube:{}", parts.next().unwrap_or_default()), name: parts.next().unwrap_or_default().into(), artists: parts.next().unwrap_or_default().into(), duration_ms: 200_000, ..Default::default() };
        let begun = std::time::Instant::now();
        println!("tempo/key: {:?} ({:.1}s)", crate::details::tempo_and_key(&track), begun.elapsed().as_secs_f32());
        println!("samples: {:?}", crate::details::samples(&track));
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--video-test").nth(1) {
        // Plays a music video against a pretend clock (from one minute in, jumping to
        // two and a half minutes half-way) and reports how the pictures kept up.
        println!("official music video: {:?}", crate::video::is_music_video(&id, crate::youtube::Spend::Playing(&format!("youtube:{id}"))));
        let begun = std::time::Instant::now();
        let video = crate::video::Video::open(&id, 60_000, 540.0, || {});
        let (mut shown, mut first, mut late) = (0, None, 0u32);
        let mut jumped = None;
        while begun.elapsed().as_secs() < 24 && !video.failed() {
            let Some(started) = first.or_else(|| jumped.map(|_| begun)) else {
                // The clock starts with the first picture, as the song would be playing anyway.
                if video.frame(60_000).is_some() {
                    first = Some(std::time::Instant::now());
                    println!("first picture after {:.1}s", begun.elapsed().as_secs_f32());
                }
                std::thread::sleep(std::time::Duration::from_millis(8));
                continue;
            };
            let run = started.elapsed().as_millis() as u32;
            let pos = if run > 8000 { 150_000 + run - 8000 } else { 60_000 + run };
            if run > 8000 && jumped.is_none() {
                jumped = Some(std::time::Instant::now());
                println!("{shown} pictures in the first 8 s; now jumping to 2:30");
                shown = 0;
            }
            let asked = std::time::Instant::now();
            if let Some((size, pixels)) = video.frame(pos) {
                if shown == 0 {
                    if let Some(j) = jumped {
                        println!("first picture after the jump: {:.1}s", j.elapsed().as_secs_f32());
                    }
                    println!("picture size {size:?}, {} bytes", pixels.len());
                }
                shown += 1;
            }
            late = late.max(asked.elapsed().as_millis() as u32);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        println!("{shown} pictures after the jump; failed: {}; slowest lookup {late} ms", video.failed());
        return;
    }
    if crate::args::all().any(|a| a == "--stats-looks") {
        crate::stats::probe();
        return;
    }
    if let Some(what) = crate::args::all().skip_while(|a| a != "--sc").nth(1) {
        // SoundCloud: a search, or with a link the page, its related tracks and what Up next adds.
        let begun = std::time::Instant::now();
        if what.contains("soundcloud.com/") {
            match crate::youtube::open(&what) {
                Ok(found) => {
                    println!("{} | {} | {} tracks ({:.1}s)", found.title, found.sub, found.tracks.len(), begun.elapsed().as_secs_f32());
                    for t in found.tracks.iter().take(6) {
                        println!("  {} | {} | {}s | art={} | {:?}", t.name, t.artists, t.duration_ms / 1000, t.art.is_some(), crate::youtube::sound_link(&t.uri));
                    }
                    if let (true, Some(cur)) = (found.single, found.tracks.first()) {
                        let begun = std::time::Instant::now();
                        let near = crate::dig::similar(cur);
                        println!("related: {} ({:.1}s)", near.len(), begun.elapsed().as_secs_f32());
                        for t in crate::dig::radio(cur, near) {
                            println!("  next: {} | {} [{}]", t.name.chars().take(60).collect::<String>(), t.artists, t.album);
                        }
                    }
                }
                Err(e) => println!("error: {e}"),
            }
        } else {
            let found = crate::youtube::sound_search(&what, 20);
            println!("{} results ({:.1}s)", found.len(), begun.elapsed().as_secs_f32());
            let free = crate::youtube::sound_playable(found.iter().map(|(t, _)| t.clone()).collect());
            println!("{} of them free to play ({:.1}s)", free.len(), begun.elapsed().as_secs_f32());
            for (t, plays) in found.iter().take(8) {
                println!("  {} | {} | {}s | {plays} plays", t.name.chars().take(50).collect::<String>(), t.artists, t.duration_ms / 1000);
            }
        }
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--radio").nth(1) {
        // What Up next would add after the newest song in the history that has this id.
        // Or, for words instead of an id, after the catalogue's first song for them.
        let Some(cur) = crate::dig::history().into_iter().find(|t| t.uri.ends_with(&id)).or_else(|| crate::catalog::search(&id).0.into_iter().next()) else { return println!("not in the history") };
        let begun = std::time::Instant::now();
        let next = crate::dig::radio(&cur, crate::dig::similar(&cur));
        println!("after {} | {} ({:.1}s):", cur.name, cur.artists, begun.elapsed().as_secs_f32());
        for t in next {
            println!("  {} | {} | {} [{}]", t.name.chars().take(64).collect::<String>(), t.artists, t.album, t.uri.split(':').next().unwrap_or_default());
        }
        return;
    }
    if let Some(query) = crate::args::all().skip_while(|a| a != "--match").nth(1) {
        // How each search result fits "artist - title" of so many seconds.
        let secs = crate::args::all().skip_while(|a| a != "--match").nth(2).and_then(|s| s.parse().ok()).unwrap_or(0);
        crate::youtube::fits(&query, secs).iter().for_each(|line| println!("{line}"));
        // And the song's official video: which one, and whether its picture can be
        // shown in step with the record. (The record's audio is fetched for this.)
        let (artist, title) = query.split_once(" - ").unwrap_or(("", &query));
        let key: String = query.chars().filter(char::is_ascii_alphanumeric).collect();
        let track = crate::api::Track { uri: format!("deezer:probe{key}{secs}"), name: title.into(), artists: artist.into(), duration_ms: secs * 1000, ..Default::default() };
        // What a search for it lists from YouTube, what YouTube says each upload is, and
        // which of them are folded into the song as the same recording.
        let begun = std::time::Instant::now();
        let uploads = crate::youtube::search_songs(&query);
        println!("search ({:.1}s):", begun.elapsed().as_secs_f32());
        for t in &uploads {
            let kind = crate::video::known_kind(t.uri.trim_start_matches("youtube:"));
            println!("  {} {:>4}s {} | {} [{kind:?}]", if crate::youtube::same_recording(&track, t) { "folded" } else { "kept  " }, t.duration_ms / 1000, t.name, t.artists);
        }
        let begun = std::time::Instant::now();
        let picture = crate::video::find_picture(&track, crate::youtube::Spend::Playing(&track.uri), &mut |line| println!("video: {line}"));
        println!("audio from {:?}; picture: {picture:?} ({:.1}s)", crate::youtube::matched_id(&track), begun.elapsed().as_secs_f32());
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--export").nth(1) {
        let Some(t) = crate::dig::history().into_iter().find(|t| t.uri.ends_with(&id)) else { return println!("not in the history") };
        for wav in [0, 1, 2] {
            let begun = std::time::Instant::now();
            let done = crate::youtube::export(&t, wav, &std::env::temp_dir().join("noobify-export-test"), None);
            println!("{:.1}s {:?} {:?}", begun.elapsed().as_secs_f32(), done, done.as_ref().ok().and_then(|f| std::fs::metadata(f).ok()).map(|m| m.len()));
        }
        return;
    }
    if crate::args::all().any(|a| a == "--tools") {
        // Which copy of each tool would be run.
        for name in ["yt-dlp", "ffmpeg", "deno"] {
            println!("{name}: {}", crate::youtube::tool(name).get_program().to_string_lossy());
        }
        return;
    }
    if crate::args::all().any(|a| a == "--dig") {
        // Where the listener's artists are from (asked in the background, so wait for it),
        // and the shelves that stay near them.
        crate::dig::places();
        std::thread::sleep(std::time::Duration::from_secs(if crate::args::all().any(|a| a == "--wait") { 55 } else { 0 }));
        println!("places: {:?}", crate::dig::places());
        let mut seeds: Vec<crate::api::Track> = Vec::new();
        for t in crate::dig::history() {
            if seeds.len() < 12 && !seeds.iter().any(|s| crate::dig::subject(s) == crate::dig::subject(&t)) {
                seeds.push(t);
            }
        }
        let (shelves, artists) = crate::dig::near(&seeds);
        for (title, cards) in shelves {
            println!("{title}: {}", cards.iter().map(|c| format!("{} ({})", c.name, c.sub)).collect::<Vec<_>>().join(" | "));
        }
        println!("artists near: {}", artists.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "));
        let begun = std::time::Instant::now();
        let home = crate::dig::home();
        println!("home in {:.1}s", begun.elapsed().as_secs_f32());
        println!("crates: {}", home.crates.iter().map(|c| format!("{}{}", c.name, if c.art.is_none() { " (no cover)" } else { "" })).collect::<Vec<_>>().join(" | "));
        println!("scenes: {}", home.scenes.iter().map(|c| format!("{}{}", c.name, if c.art.is_none() { " (no cover)" } else { "" })).collect::<Vec<_>>().join(" | "));
        for (title, songs) in home.from_crate.iter().chain(&home.from_scene) {
            println!("{title}: {} songs", songs.len());
            for t in songs.iter().take(6) {
                println!("      {} | {}", t.name.chars().take(64).collect::<String>(), t.artists);
            }
        }
        let mut seeds: Vec<crate::api::Track> = Vec::new();
        for t in crate::dig::history() {
            if seeds.len() < 12 && !seeds.iter().any(|s| s.artists == t.artists) {
                seeds.push(t);
            }
        }
        let begun = std::time::Instant::now();
        let yt = crate::youtube::home_shelves(&seeds);
        println!("youtube shelves in {:.1}s, about {:?}", begun.elapsed().as_secs_f32(), seeds.iter().find_map(crate::dig::subject));
        for (title, cards) in [("finds", &yt.finds), ("long", &yt.long), ("playlists", &yt.playlists)] {
            println!("{title}: {}", cards.iter().take(8).map(|c| c.name.chars().take(40).collect::<String>()).collect::<Vec<_>>().join(" | "));
        }
        let begun = std::time::Instant::now();
        let trending = crate::dig::trending();
        println!("terms {:?}; trending in {:.1}s", crate::dig::terms(), begun.elapsed().as_secs_f32());
        for (title, cards) in [("popular this month", &trending.songs), ("mashups, edits, remixes", &trending.flips)] {
            println!("{title}: {}", cards.len());
            for c in cards.iter().take(9) {
                println!("      {} | {}", c.name.chars().take(64).collect::<String>(), c.sub);
            }
        }
        let taste = crate::dig::taste();
        println!("taste: {}", crate::dig::FAMILIES.iter().zip(taste).map(|(f, w)| format!("{f} {w:.2}")).collect::<Vec<_>>().join(", "));
        let (lane, door, rest) = crate::dig::piles();
        for (name, pile) in [("lane", &lane), ("next door", &door), ("elsewhere", &rest)] {
            println!("{name} ({}): {}", pile.len(), pile.iter().take(9).map(|c| c.name).collect::<Vec<_>>().join(" | "));
        }
        return;
    }
    if let Some(q) = crate::args::all().skip_while(|a| a != "--yt-home").nth(1) {
        // Home's YouTube shelves for songs given as "artist - title; artist - title".
        let seeds: Vec<crate::api::Track> = q.split(';').filter_map(|s| s.split_once(" - ")).map(|(a, n)| crate::api::Track { uri: format!("spotify:track:{n}"), name: n.trim().into(), artists: a.trim().into(), ..Default::default() }).collect();
        let begun = std::time::Instant::now();
        let h = crate::youtube::home_shelves(&seeds);
        println!("took {:.1}s", begun.elapsed().as_secs_f32());
        let show = |title: &str, cards: &[crate::api::Card]| println!("{title}: {} — {:?}", cards.len(), cards.iter().take(6).map(|c| format!("{} / {}", c.name, c.sub)).collect::<Vec<_>>());
        show("finds", &h.finds);
        show("long", &h.long);
        show("playlists", &h.playlists);
        if let Some((name, cards)) = &h.saved {
            show(&format!("because you saved {name}"), cards);
        }
        return;
    }
    if let Some(q) = crate::args::all().skip_while(|a| a != "--search").nth(1) {
        let found = crate::youtube::search(&q);
        println!("{} results: {:?}", found.len(), found.iter().take(4).map(|t| format!("{} [{}s]", t.name, t.duration_ms / 1000)).collect::<Vec<_>>());
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--artist").nth(1) {
        match crate::player::PlayerHandle::start(false, None, std::sync::Arc::new(|| {}), 0.0) {
            Err(e) => println!("player: {e}"),
            Ok(p) => {
                match p.artist(&id) {
                    Err(e) => println!("artist failed: {e}"),
                    Ok(a) => {
                        println!("{} / picture {:?} / since {:?}", a.name, a.portrait, a.since);
                        println!("{} top: {:?}", a.top.len(), a.top.iter().take(4).map(|t| t.name.clone()).collect::<Vec<_>>());
                        for (name, ids) in ["albums", "singles and EPs", "compilations", "appears on"].iter().zip(&a.groups) {
                            let first = p.albums(&ids[..ids.len().min(4)]).unwrap_or_default();
                            println!("{} {name}: {:?}", ids.len(), first.iter().map(|c| format!("{} ({})", c.name, c.sub)).collect::<Vec<_>>());
                        }
                        let r = p.similar(&id, a.related).unwrap_or_default();
                        println!("{} similar: {:?}", r.len(), r.iter().take(4).map(|c| (c.name.clone(), c.art.is_some())).collect::<Vec<_>>());
                    }
                }
                if let Some(album) = crate::args::all().skip_while(|a| a != "--album").nth(1) {
                    match p.album(&album) {
                        Err(e) => println!("album failed: {e}"),
                        Ok(a) => println!("album {} / {} / {} / {} tracks / {:?}", a.card.name, a.card.sub, a.card.date, a.tracks.len(), a.card.art),
                    }
                }
            }
        }
        return;
    }
    if let Some(id) = crate::args::all().skip_while(|a| a != "--playlist").nth(1) {
        match crate::player::PlayerHandle::start(false, None, std::sync::Arc::new(|| {}), 0.0) {
            Err(e) => println!("player: {e}"),
            Ok(p) => match p.playlist(&id) {
                Err(e) => println!("playlist failed: {e}"),
                Ok(t) => println!("{} tracks: {:?}", t.len(), t.iter().take(3).map(|t| format!("{} / {} / {} / {}ms / {:?}", t.name, t.artists, t.album, t.duration_ms, t.art)).collect::<Vec<_>>()),
            },
        }
        return;
    }
    if let Some(spec) = crate::args::all().skip_while(|a| a != "--lyrics").nth(1) {
        // "<video title>|<channel>|<seconds>"
        // "<video title>|<channel>|<seconds>|<video id>"
        let mut parts = spec.split('|');
        let id = spec.split('|').nth(3).unwrap_or("xxxxxxxxxxx");
        let track = crate::api::Track { uri: format!("youtube:{id}"), name: parts.next().unwrap_or_default().into(), artists: parts.next().unwrap_or_default().into(), duration_ms: parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0) * 1000, ..Default::default() };
        let lines = crate::lyrics::fetch(&track);
        println!("{} lines, timed={}, first: {:?}", lines.len(), lines.iter().any(|l| l.0.is_some()), lines.iter().find(|l| !l.1.is_empty()));
        for (at, text) in lines.iter().filter(|l| !l.1.is_empty()).take(if crate::args::all().any(|a| a == "--all") { 999 } else { 6 }) {
            println!("  {:>7.1}  {}", at.unwrap_or(0) as f32 / 1000.0, text.chars().take(60).collect::<String>());
        }
        return;
    }
    if let Some(url) = crate::args::all().skip_while(|a| a != "--yt").nth(1) {
        use crate::youtube;
        match youtube::open(&url) {
            Err(e) => println!("open failed: {e}"),
            Ok(found) => {
                println!("{} | {} | single={} | {} tracks", found.title, found.sub, found.single, found.tracks.len());
                let id = found.tracks[0].uri.trim_start_matches("youtube:").to_owned();
                let chapters = youtube::chapters(&id);
                println!("{} chapters: {:?}", chapters.len(), chapters.iter().take(4).collect::<Vec<_>>());
                let topic = youtube::topic(&found.title);
                println!("first: {} {} ms, topic {topic:?}", found.tracks[0].uri, found.tracks[0].duration_ms);
                let mix = youtube::mix(&id);
                println!("mix: {} tracks, e.g. {:?}", mix.len(), mix.iter().skip(1).take(3).map(|t| format!("{} / {} / {}ms", t.name, t.artists, t.duration_ms)).collect::<Vec<_>>());
                let long = youtube::long_mixes(&topic);
                println!("long mixes: {} e.g. {:?}", long.len(), long.iter().take(3).map(|c| format!("{} / {}", c.name, c.sub)).collect::<Vec<_>>());
                let lists = youtube::playlists(&topic);
                println!("playlists: {} e.g. {:?}", lists.len(), lists.iter().take(3).map(|c| format!("{} / {} / {} / art={}", c.name, c.sub, c.id, c.art.is_some())).collect::<Vec<_>>());
            }
        }
        return;
    }
    let cfg = config::load();
    if crate::args::all().any(|a| a == "--relogin") {
        let auth = Auth::login(&cfg.client_id).expect("login");
        let api = Api::new(auth);
        for path in ["/me/player/devices", "/me/player"] {
            println!("{path}: {}", api.get(path).map(|v| v.to_string().chars().take(500).collect::<String>()).unwrap_or_else(|e| e));
        }
        return;
    }
    let auth = Auth::resume(&cfg.client_id, &cfg.refresh_token).expect("resume");
    let api = Api::new(auth.clone());
    println!("account product: {:?}", api.get("/me").map(|v| v["product"].clone()));
    if crate::args::all().any(|a| a == "--me") {
        return;
    }
    let recent = api.get("/me/player/recently-played?limit=3").expect("recent");
    let t = &recent["items"][0]["track"];
    let (tid, turi, aid) = (t["id"].as_str().unwrap().to_owned(), t["uri"].as_str().unwrap().to_owned(), t["artists"][0]["id"].as_str().unwrap().to_owned());
    println!("seed {} / {}", t["name"], t["artists"][0]["name"]);
    for path in [String::new(); 0] {
        let _ = &path;
    }
    let _ = &aid;
    for path in [
        format!("/tracks/{tid}"),
    ]
    .into_iter()
    .take(0)
    .chain([
        format!("/recommendations?seed_tracks={tid}&limit=5"),
        format!("/artists/{aid}/related-artists"),
        format!("/artists/{aid}/top-tracks"),
        format!("/tracks?ids={tid}"),
        format!("/tracks/{tid}"),
        "/browse/new-releases?limit=5".into(),
        "/browse/featured-playlists?limit=5".into(),
        "/search?q=radio&type=playlist&limit=20".into(),
        "/search?q=radio&type=playlist&limit=10".into(),
        format!("/artists/{aid}/albums?include_groups=album,single&limit=50"),
    ])
    .take(0)
    {
        match api.get(&path) {
            Ok(v) => show(&format!("OK  {path}"), &v.to_string()),
            Err(e) => show(&format!("ERR {path}"), &e),
        }
    }
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let session = match crate::session::open({ let cfg = config::load(); Auth::resume(&cfg.client_id, &cfg.refresh_token).and_then(|a| a.token()) }).await {
            Ok(s) => s,
            Err(e) => return println!("session failed: {e}"),
        };
        let uri = SpotifyUri::from_uri(&turi).unwrap();
        let sp = session.spclient();
        match sp.get_radio_for_track(&uri).await {
            Ok(b) => {
                let body = String::from_utf8_lossy(&b).to_string();
                show("radio_for_track", &body);
                let v: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                if let Some(pl) = v["mediaItems"][0]["uri"].as_str() {
                    let id = pl.rsplit(':').next().unwrap();
                    for path in [format!("/playlists/{id}?fields=name,description,images"), format!("/playlists/{id}/items?limit=3"), format!("/playlists/{id}/tracks?limit=3")] {
                        match api.get(&path) {
                            Ok(v) => show(&format!("OK  {path}"), &v.to_string()),
                            Err(e) => show(&format!("ERR {path}"), &e),
                        }
                    }
                    match sp.get_context(pl).await {
                        Ok(ctx) => show("context(radio playlist)", &format!("{ctx:?}")),
                        Err(e) => show("context ERR", &e.to_string()),
                    }
                }
            }
            Err(e) => show("radio_for_track ERR", &e.to_string()),
        }
        for scope in ["stations", "tracks"] {
            match sp.get_apollo_station(scope, &turi, Some(5), vec![], false).await {
                Ok(b) => show(&format!("apollo {scope}"), &String::from_utf8_lossy(&b)),
                Err(e) => show(&format!("apollo {scope} ERR"), &e.to_string()),
            }
        }
        match sp.get_context(&format!("spotify:station:track:{tid}")).await {
            Ok(ctx) => show("context(station:track)", &format!("{ctx:?}")),
            Err(e) => show("context(station) ERR", &e.to_string()),
        }
        match sp.get_track_metadata(&uri).await {
            Ok(b) => show("track metadata bytes", &format!("{} bytes", b.len())),
            Err(e) => show("track metadata ERR", &e.to_string()),
        }
    });
}

/// Developer tool (`--bank-report <out.json>`): how each of the Liked Songs page's
/// songs (as last seen, from the profile) stands in the song bank, asking nothing of
/// anyone and changing nothing: the key it is downloaded under, whether its audio is
/// here, whether the Downloads count has it "on this PC" and why not, and whether
/// the bank's keeper knows it as liked (and would let it go if it tidied now).
pub fn bank_report(out: &str) {
    use serde_json::{Value, json};
    let page = std::fs::read_to_string(config::dir().join("pages").join("liked.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
    let tracks: Vec<crate::api::Track> = page["tracks"].as_array().into_iter().flatten().filter_map(|t| serde_json::from_value::<crate::api::Track>(t.clone()).ok()).filter(|t| !t.unloaded()).collect();
    let bank = crate::youtube::bank_dir();
    let cfg = config::load();
    let songs = crate::bank::songs();
    let limit = crate::bank::limit_for(cfg.bank_gb, songs.iter().map(|s| s.bytes).sum()).0;
    let (going, _) = crate::bank::plan(&songs, limit, cfg.bank_full == 1, crate::now_secs());
    let (tally, _) = crate::downloads::tally(tracks.iter());
    let rows: Vec<Value> = tracks
        .iter()
        .map(|t| {
            let key = crate::youtube::source_for(t, true).map(|s| crate::youtube::key_of(&s));
            let has = |ext: &str| key.as_ref().is_some_and(|k| bank.join(format!("{k}.{ext}")).exists());
            let counted = crate::youtube::is_banked(t);
            let keeper = crate::bank::key_for(&t.uri);
            let why = match () {
                _ if counted => "",
                _ if key.is_none() => "no source: nothing to download it by",
                _ if has("audio") => "audio here but no .ok (cut short)",
                _ => "no audio under its key",
            };
            json!({
                "uri": t.uri, "name": t.name, "key": key, "audio": has("audio"), "ok": has("ok"), "counted": counted, "why": why,
                "keeper_key": keeper, "keeper_knows_it": keeper == key,
                "keeper_would_remove": key.as_ref().is_some_and(|k| going.contains(k)),
            })
        })
        .collect();
    let liked_going = rows.iter().filter(|r| r["keeper_would_remove"] == true).count();
    let unknown = rows.iter().filter(|r| r["keeper_knows_it"] == false).count();
    let report = json!({
        "total": tally.total, "on_this_pc": tally.done, "failed": tally.failed,
        "bank_songs": songs.len(), "keeper_would_remove": going.len(),
        "liked_keeper_would_remove": liked_going, "liked_unknown_to_keeper": unknown,
        "songs": rows,
    });
    let _ = std::fs::write(out, serde_json::to_string_pretty(&report).unwrap_or_default());
    println!("{} of {} on this PC; the keeper would let go of {} songs, {liked_going} of them liked; {unknown} liked songs it can't name", tally.done, tally.total, going.len());
}
