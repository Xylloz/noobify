//! The parity matrix: every surface a song is shown on, against every place a song
//! comes from, has the same menu; every party role against every action has one
//! outcome. And the guards that keep it so: no right-click menu attached anywhere but
//! `entity_menu`, no song's menu reached but through the one dispatcher, and no listen
//! taken for Spotify's for want of knowing where it is from.

use crate::api::Track;
use crate::arrange::Place as Origin;
use crate::entity_menu::{Site, Surface, song_actions};
use crate::songs::SongAction::{self, *};

/// A song from `origin`, as a list has it.
fn song(origin: Origin) -> Track {
    let uri = match origin {
        Origin::Spotify => "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
        Origin::YouTube => "youtube:abcdefghijk",
        Origin::SoundCloud => "soundcloud:12345",
        Origin::Local => "local:parity-matrix",
        Origin::Release => "deezer:3135556",
    };
    Track { uri: uri.into(), name: "One More Time".into(), artists: "Daft Punk".into(), album: "Discovery".into(), duration_ms: 320_000, ..Default::default() }
}

/// Every source file's code lines (no comment lines), with where each is.
fn code_lines() -> Vec<(String, usize, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<(String, usize, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let text = std::fs::read_to_string(&path).unwrap();
                out.extend(text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")).map(|(n, l)| (name.clone(), n + 1, l.to_owned())));
            }
        }
    }
    let mut out = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
    assert!(out.len() > 50_000);
    out
}

/// Surface::ALL x the five origins x liked or not: a song's menu is the same on every
/// surface, and holds exactly what the song allows (nothing to turn down on a liked
/// song or a file, nothing to download or share of a file, a file's own lines only on
/// a file). Only the place adds a line: the queue's, Recent's, a playlist's.
#[test]
fn a_song_has_the_same_menu_on_every_surface_wherever_it_is_from() {
    crate::store::test_profile();
    assert_eq!(Surface::ALL.len(), 12);
    assert_eq!(Origin::ALL.len(), 5);
    for origin in Origin::ALL {
        let t = song(origin);
        assert!(Origin::of(&t.uri) == origin, "{}", t.uri);
        let local = origin == Origin::Local;
        for liked in [false, true] {
            let home = song_actions(&Site::on(Surface::Home), &t, liked);
            for surface in Surface::ALL {
                let actions = song_actions(&Site::on(surface), &t, liked);
                let has = |a: SongAction| actions.contains(&a);
                let at = format!("{surface:?} x {} x liked {liked}", origin.name());
                // The same on every surface.
                assert_eq!(actions, home, "{at}");
                // Listening and keeping, first and always.
                assert_eq!(actions[..5], [AddToQueue, PlayNext, Radio, AddToPlaylist, if liked { Unlike } else { Like }], "{at}");
                assert!(has(GoToArtist), "{at}");
                // What the song allows, and nothing a policy forbids.
                assert_eq!(has(NotInterested), !liked && !local, "{at}: Not interested only on a song neither liked nor a file");
                assert_eq!(has(Share), !local, "{at}: a file never leaves the PC");
                assert_eq!(has(Download), !local, "{at}");
                // (Only once its page there is known, and only ever a SoundCloud song's.)
                assert_eq!(has(OpenOnSoundCloud), crate::youtube::sound_link(&t.uri).is_some(), "{at}");
                assert!(!has(OpenOnSoundCloud) || origin == Origin::SoundCloud, "{at}");
                assert_eq!(has(GoToAlbum), !local || !t.album.is_empty(), "{at}");
                for own in [EditDetails, ChangeCover] {
                    assert_eq!(has(own), local, "{at}: {own:?}");
                }
                assert!(!has(WrongVersion) || !local, "{at}");
                // Nothing of a place it is not in.
                for places in [RemoveFromPlaylist, RemoveFromQueue, RemoveFromRecent] {
                    assert!(!has(places), "{at}: {places:?}");
                }
                // No action twice.
                let mut once = actions.clone();
                once.sort_by_key(|a| a.label());
                once.dedup();
                assert_eq!(once.len(), actions.len(), "{at}");
            }
            // The place's own line, after the song's, and only there.
            let with = |spot: Site| -> Vec<SongAction> { song_actions(&spot, &t, liked).into_iter().filter(|a| !home.contains(a)).collect() };
            assert_eq!(with(Site::queued(2, false)), [RemoveFromQueue]);
            assert_eq!(with(Site::queued(2, true)), [RemoveFromQueue]);
            assert_eq!(with(Site::recent()), [RemoveFromRecent]);
            assert_eq!(with(Site::in_playlist(Surface::Playlist, Some("own:1"))), [RemoveFromPlaylist]);
            assert!(with(Site::in_playlist(Surface::Playlist, None)).is_empty());
            for surface in [Surface::Queue, Surface::ForYou, Surface::NowPlaying, Surface::MiniPlayer, Surface::Stats] {
                assert!(with(Site::in_playlist(surface, Some("own:1"))).is_empty(), "{surface:?}");
            }
        }
    }
}

/// PartyRole x Action: one outcome each, the rules the party fixes set (a guest's
/// shuffle and repeat are the host's; Play next, a queue click and For You do what the
/// host allows; alone and hosting, all is one's own).
#[test]
fn every_party_role_has_one_outcome_for_every_action() {
    use crate::along::{Action as A, Capability, Outcome as O, PartyRole as R};
    let of = |role: R| match role {
        R::Solo => Capability::of(false, false, false, true),
        R::Host => Capability::of(false, true, false, true),
        R::GuestOpen => Capability::of(true, false, true, true),
        R::GuestListenOnly => Capability::of(true, false, true, false),
    };
    let expected = |role: R, a: A| match (role, a) {
        (R::Solo | R::Host, _) => O::Own,
        (R::GuestOpen | R::GuestListenOnly, A::Shuffle | A::Repeat) => O::Hosts,
        (R::GuestOpen, A::PlayNext | A::QueueClick | A::ForYou) => O::Party,
        (R::GuestListenOnly, A::PlayNext) => O::AtEnd,
        (R::GuestListenOnly, A::QueueClick | A::ForYou) => O::Leave,
    };
    assert_eq!((R::ALL.len(), A::ALL.len()), (4, 5));
    for role in R::ALL {
        let c = of(role);
        assert_eq!(c.role, role);
        for a in A::ALL {
            assert_eq!(c.outcome(a), expected(role, a), "{role:?} x {a:?}");
            assert_eq!(c.can(a), expected(role, a) != O::Hosts, "{role:?} x {a:?}");
        }
        assert_eq!(c.plays_next(), role != R::GuestListenOnly, "{role:?}: what the toast says");
        assert_eq!(c.steers(), role == R::GuestOpen, "{role:?}");
    }
    // A guest's menu is not cut down by the party: what is asked is settled when asked.
    crate::store::test_profile();
    let t = song(Origin::Spotify);
    assert!(song_actions(&Site::queued(1, true), &t, false).contains(&PlayNext));
}

/// A right-click menu is attached in one place: `entity_menu::context`. Anywhere else
/// a surface could come to build one of its own, or leave a song's out.
#[test]
fn no_right_click_menu_is_attached_outside_entity_menu() {
    let mut calls = 0;
    for (file, n, line) in code_lines() {
        if file == "entity_menu.rs" {
            calls += line.matches(".context_menu(").count();
            continue;
        }
        // (This guard names it, in a string.)
        if file == "parity_matrix_tests.rs" {
            continue;
        }
        assert!(!line.contains(".context_menu("), "{file}:{n}: a right-click menu goes through `entity_menu::context`: {line}");
        // (Nor by egui's own way round a response's: `Popup::context_menu(&resp)`.)
        assert!(!line.contains("Popup::context_menu("), "{file}:{n}: a right-click menu goes through `entity_menu::context`: {line}");
    }
    assert_eq!(calls, 1, "`entity_menu::context` is the one call");
}

/// What a song's menu holds is asked of `songs::menu` in three places only: `songs`
/// itself, `entity_menu` (what the matrix above reads) and `views::song_menu`, which
/// draws it. Any other caller would be a menu built beside the one every surface has.
/// (A test may ask, to say what the menu should hold.)
#[test]
fn what_a_song_s_menu_holds_is_asked_in_one_place() {
    let lines = code_lines();
    // In `views.rs`: the function a line is in, and whether that function is a test.
    let (mut within, mut tested, mut before) = (String::new(), false, String::new());
    let (mut drawn, mut seen) = (0, 0);
    for (file, n, line) in &lines {
        if file == "views.rs" {
            let l = line.trim_start();
            if l.starts_with("fn ") || l.starts_with("pub fn ") || l.starts_with("pub(crate) fn ") {
                within = l.split('(').next().unwrap_or_default().rsplit(' ').next().unwrap_or_default().to_owned();
                tested = before == "#[test]";
            }
            if !l.is_empty() {
                before = l.to_owned();
            }
        }
        // (Called by its path everywhere but in `songs.rs`, which no other file's `menu(` is.)
        if !line.contains("songs::menu(") {
            continue;
        }
        seen += 1;
        match file.as_str() {
            "songs.rs" | "entity_menu.rs" | "parity_matrix_tests.rs" => {}
            "views.rs" if within == "song_menu" => drawn += 1,
            "views.rs" if tested => {}
            _ => panic!("{file}:{n}: a song's menu is `views::song_menu`'s to draw: {line}"),
        }
    }
    assert_eq!(drawn, 1, "`views::song_menu` asks once");
    assert!(seen >= 3);
    // And nothing takes `songs::menu` under another name to call it unseen.
    for (file, n, line) in &lines {
        let brought = line.contains("use crate::songs::*") || (line.contains("use crate::songs::") && (line.contains("songs::menu;") || line.contains("{menu,") || line.contains(" menu,") || line.contains(" menu}")));
        // (This guard names them, in strings.)
        assert!(!brought || file == "songs.rs" || file == "parity_matrix_tests.rs", "{file}:{n}: {line}");
    }
}

/// A song's menu is reached through `views::entity_menu` alone: `song_menu` is called
/// there and by its own tests, and nowhere else.
#[test]
fn a_song_s_menu_is_reached_through_the_one_dispatcher() {
    let views = include_str!("views.rs");
    let at = views.find("\nfn entity_menu(").expect("the dispatcher");
    let end = at + views[at..].find("\n}\n").unwrap();
    let mut outside = Vec::new();
    for (i, _) in views.match_indices("song_menu(") {
        let line = views[..i].rfind('\n').map_or(0, |n| n + 1);
        let text = &views[line..line + views[line..].find('\n').unwrap()];
        let inside = i > at && i < end;
        let own = text.starts_with("fn song_menu(") || text.contains("ctx.run_ui(") || text.trim_start().starts_with("//");
        if !inside && !own {
            outside.push(text.trim().to_owned());
        }
    }
    assert!(outside.is_empty(), "{outside:?}");
    assert_eq!(views[at..end].matches("song_menu(").count(), 2);
    // No other file has a song's menu of its own to call.
    for (file, n, line) in code_lines() {
        assert!(file == "views.rs" || file == "parity_matrix_tests.rs" || !line.contains("song_menu("), "{file}:{n}: {line}");
    }
}

/// A song's heart, its ⋯ and its right-click menu are drawn in one place,
/// `views::song_chrome`, whatever surface the song is on: no renderer places a heart
/// or a ⋯ of its own, or attaches a song's menu itself. And every one of the twelve
/// surfaces reaches it.
#[test]
fn every_surface_draws_a_song_s_chrome_through_song_chrome() {
    let views = include_str!("views.rs");
    let at = views.find("\npub(crate) fn song_chrome(").expect("the one chrome") + 1;
    let end = at + views[at..].find("\n}\n").unwrap();
    let body = &views[at..end];
    assert_eq!(body.matches("crate::songs::heart(").count(), 1);
    assert_eq!(body.matches("crate::songs::more(").count(), 1);
    assert_eq!(body.matches("crate::entity_menu::context(on, |ui| entity_menu(ui, site, EntityRef::Track(t),").count(), 1);
    // Nowhere else: not in the pages, the queue, the player bar, Stats or the pin.
    let mut line_at = 0;
    for (file, n, line) in code_lines() {
        if file == "songs.rs" || file == "parity_matrix_tests.rs" {
            continue;
        }
        let inside = file == "views.rs" && {
            // (Where this line starts in the file, to tell whether it is the chrome's.)
            let from = if n == 1 { 0 } else { line_at };
            let found = views[from..].find(line.as_str()).map_or(from, |i| from + i);
            line_at = found;
            found > at && found < end
        };
        let quoted = line.contains("assert") || line.contains("let drawn") || line.contains("for part in");
        if inside || quoted {
            continue;
        }
        for own in ["songs::heart(", "songs::more("] {
            assert!(!line.contains(own), "{file}:{n}: a song's heart and ⋯ are `song_chrome`'s to draw: {line}");
        }
        // (The dispatcher's own arm names the pattern; nothing else hands it a song.)
        let hands = line.contains("EntityRef::Track(") && !line.trim_start().starts_with("EntityRef::Track(t) =>");
        assert!(!hands, "{file}:{n}: a song's menu is opened by `song_chrome`: {line}");
    }
    // Each surface's way to it. The pages (Home, an artist's, an album's, a playlist's,
    // Liked Songs, the crates) share the page's rows, told which they are by the page.
    assert_eq!(Surface::ALL.len(), 12);
    for (surface, label, liked, home) in [(Surface::Home, "", false, true), (Surface::Artist, "artist", false, false), (Surface::Album, "album", false, false), (Surface::Playlist, "playlist", false, false), (Surface::Liked, "", true, false), (Surface::Crates, "crate", false, false), (Surface::Search, "search", false, false)] {
        assert!(Surface::of_page(label, liked, home) == surface, "{label}");
    }
    let ways = [
        // The page's rows and its song tiles and shelves.
        "let surface = Surface::of_page(self.page.label, matches!(self.nav, Some(Nav::Liked)), is_home);",
        "let spot = Site::in_playlist(info.surface, info.playlist_id);",
        "chrome(ui, &spot, t, liked, info.playlists, (\"row\", index), Chrome { on: Some(&resp), heart: Some(heart), more: Some(more), hot: Some(hot), ..Default::default() })",
        "chrome(ui, &Site::on(surface), t, liked, playlists, (\"tile\", i), Chrome { on: Some(&resp), ..Default::default() })",
        // A search's top result and its top songs.
        "chrome(ui, &Site::on(Surface::Search), t, is_liked(&t.uri), playlists, (\"top-result\", &t.uri), Chrome { on: Some(&resp), ..Default::default() })",
        "chrome(ui, &Site::on(Surface::Search), t, liked, playlists, (\"top-song\", &t.uri), Chrome { on: Some(&resp), heart: Some(heart), more: Some(l.more), hot: Some(hot), ..Default::default() })",
        // The queue: the song playing, what is next, Recent; and For You.
        "chrome(ui, &Site::on(Surface::Queue), &cur, liked, &self.playlists, \"queue-now\", Chrome { on: Some(&row_resp), heart: ends.heart, more: Some(end_spot(row, 0.0)), hot: Some(hot), ..Default::default() })",
        "let place = Site::queued(i, false);",
        "(self.is_liked(&t.uri), Site::recent());",
        "let place = Site::on(Surface::ForYou);",
        "let did = chrome(ui, site, t, liked, playlists, id, Chrome { on: Some(&resp), heart: ends.heart, more: Some(end_spot(rect, 0.0)), hot: Some(hot), ..Default::default() });",
        // The song playing: its page and the player bar.
        "chrome(&words_ui, &Site::on(Surface::NowPlaying), &t, liked, &self.playlists, \"now-playing-title\", Chrome { on: Some(&title), ..Default::default() })",
        "song_chrome(&words_ui, &Site::on(Surface::NowPlaying), &t, liked, &self.playlists, \"now-playing\", Chrome { more: Some(",
        "chrome(ui, &Site::on(Surface::MiniPlayer), t, liked, &self.playlists, \"bar\", Chrome { heart: Some(spot), always: true, heart_size: Some(15.0), keys: Some(Hot::Like), ..Default::default() })",
        "song_chrome(ui, &Site::on(Surface::MiniPlayer), t, liked, &self.playlists, \"bar\", Chrome { more: Some(",
    ];
    for way in ways {
        assert!(views.contains(way), "{way}");
    }
    // Stats, and a party member's.
    assert!(include_str!("stats.rs").contains("crate::views::song_chrome(ui, &crate::entity_menu::Site::on(crate::entity_menu::Surface::Stats), &t, (self.liked)(&t.uri), self.playlists, id, at)"));
    // And the menu it opens is the matrix's: the same on every surface (see above).
    for surface in Surface::ALL {
        let t = song(Origin::Spotify);
        assert_eq!(song_actions(&Site::on(surface), &t, false), song_actions(&Site::on(Surface::Home), &t, false), "{surface:?}");
    }
}

/// Where a listen was played from is said only by what says it (see `stats::Play`):
/// its reckoning never ends in a bare Spotify for a uri it does not know.
#[test]
fn a_listen_of_unknown_origin_is_never_taken_for_spotify_s() {
    let stats = include_str!("stats.rs");
    let at = stats.find("    fn source(&self) -> Option<usize> {").expect("it says when it does not know");
    let body = &stats[at..at + stats[at..].find("\n    }\n").unwrap()];
    assert!(body.contains("} else if self.uri.starts_with(\"spotify:\") || self.from.starts_with(\"spotify-\") {\n            Some(0)\n        } else {\n            None\n        }"), "{body}");
    assert!(!body.contains("else {\n            0\n") && !body.contains("else {\n            Some(0)\n        }\n    "), "{body}");
    assert!(!stats.contains("fn source(&self) -> usize"));
}
