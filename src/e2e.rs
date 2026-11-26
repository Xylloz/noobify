//! A test driving noobify (scripts/party-e2e.mjs, several noobifys in a listening party
//! against a relay of their own), in a build made for it alone: `--features e2e`, which
//! no release is built with, and only in a test run (`--offscreen`). An off-screen
//! window takes no clicks, so the test says what to do in a file, `e2e-in.txt` in the
//! settings folder, a line at a time; and noobify says what it did in `e2e-out.txt`
//! beside it: what listening along notes, and what each line made of it.
//!
//! The lines: `name <name>`; `party <file>...` (a party started here, playing those
//! files, `|` between them); `knock <door>` (a link's ask to listen along, said yes to);
//! `accept`; `next`; `ask <uri> <title>` (a song asked of the host); `unqueue <uri>`;
//! `remove <name>`; `rejoin` (the last
//! room followed, on the token it had); `leave`; `end`; `status`; `quit` (the window
//! closed, as its close button does).

use crate::api::Track;
use std::io::{Read, Seek, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static OUT: Mutex<Option<Instant>> = Mutex::new(None);

/// Says `what` to the test.
pub fn said(what: &str) {
    let mut began = OUT.lock().unwrap_or_else(|e| e.into_inner());
    let at = began.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::config::dir().join("e2e-out.txt")) {
        let _ = writeln!(f, "{at:7.2} {what}");
    }
}

/// Starts taking the test's lines, once the player is there.
pub fn start() {
    if !crate::offscreen() {
        return;
    }
    std::thread::spawn(|| {
        let player = loop {
            match crate::remote::player() {
                Some(p) => break p,
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        said("ready");
        let path = crate::config::dir().join("e2e-in.txt");
        let mut read = 0u64;
        let mut last_room = None;
        loop {
            std::thread::sleep(Duration::from_millis(150));
            if let Some(f) = crate::along::following() {
                last_room = Some(f.room);
            }
            let Ok(mut file) = std::fs::File::open(&path) else { continue };
            let mut text = String::new();
            if file.seek(std::io::SeekFrom::Start(read)).is_err() || file.read_to_string(&mut text).is_err() {
                continue;
            }
            // Whole lines only: one being written is read next time.
            let Some(end) = text.rfind('\n') else { continue };
            read += end as u64 + 1;
            for line in text[..end].lines().map(str::trim).filter(|l| !l.is_empty()) {
                said(&format!("> {line}"));
                let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
                let done = match what {
                    "name" => {
                        crate::along::set_me(rest);
                        Ok(())
                    }
                    "party" => {
                        let tracks = crate::local::import(&rest.split('|').map(std::path::PathBuf::from).collect::<Vec<_>>());
                        if tracks.is_empty() {
                            Err("no songs in those files".to_owned())
                        } else {
                            crate::along::start_party();
                            player.play_tracks(tracks, 0);
                            Ok(())
                        }
                    }
                    "knock" => {
                        crate::along::ask_first(rest, "a song");
                        crate::along::confirmed(true);
                        Ok(())
                    }
                    "accept" => match crate::along::requests().first() {
                        Some(r) => {
                            crate::along::answer(r, true);
                            Ok(())
                        }
                        None => Err("nobody is asking".to_owned()),
                    },
                    "next" => {
                        player.next();
                        Ok(())
                    }
                    "unqueue" => {
                        let at = player.state.lock().unwrap_or_else(|e| e.into_inner()).queue.iter().position(|t| t.uri == rest);
                        match at {
                            Some(i) => {
                                player.remove(i);
                                Ok(())
                            }
                            None => Err(format!("{rest} isn't in the queue")),
                        }
                    }
                    "ask" => {
                        let (uri, name) = rest.split_once(' ').unwrap_or((rest, "Asked"));
                        let t = Track { uri: uri.to_owned(), name: name.to_owned(), artists: "e2e".into(), duration_ms: 200_000, ..Default::default() };
                        if crate::along::ask(crate::along::Ask::Song(t)) { Ok(()) } else { Err("not listening along".to_owned()) }
                    }
                    "remove" => match crate::along::party().and_then(|p| p.members.into_iter().find(|m| m.name == rest)) {
                        Some(m) => {
                            crate::along::remove(&m.id, false);
                            Ok(())
                        }
                        None => Err(format!("{rest} isn't in the party")),
                    },
                    "rejoin" => match last_room.clone() {
                        Some(room) => {
                            crate::along::follow(room);
                            Ok(())
                        }
                        None => Err("no room followed yet".to_owned()),
                    },
                    "leave" => {
                        if crate::along::following().is_some() {
                            crate::along::leave();
                        } else {
                            crate::along::hand_over();
                        }
                        Ok(())
                    }
                    "end" => {
                        crate::along::end_party();
                        Ok(())
                    }
                    "status" => {
                        said(&format!("status {}", status(&player)));
                        Ok(())
                    }
                    "quit" => {
                        crate::remote::close();
                        Ok(())
                    }
                    _ => Err("no such line".to_owned()),
                };
                if let Err(why) = done {
                    said(&format!("! {why}"));
                }
            }
        }
    });
}

/// How things are here, for the test: the room (followed, or this noobify's own), who is
/// in the party, and what plays.
fn status(player: &crate::player::PlayerHandle) -> serde_json::Value {
    let following = crate::along::following();
    let s = player.state.lock().unwrap_or_else(|e| e.into_inner());
    let current = s.current().map(|t| t.name.clone());
    let queue: Vec<String> = s.coming(20).into_iter().map(|t| t.uri).collect();
    drop(s);
    let party = crate::along::party();
    serde_json::json!({
        "following": following.as_ref().map(|f| f.room.door.clone()),
        "token": following.as_ref().map(|f| f.room.token.clone()),
        "door": following.is_none().then(|| crate::along::room().door),
        "hosting": crate::along::hosting(),
        "started": crate::along::started(),
        "host": party.as_ref().map(|p| p.host.name.clone()),
        "members": party.map(|p| p.members.into_iter().map(|m| m.name).collect::<Vec<_>>()).unwrap_or_default(),
        "playing": current,
        "queue": queue,
    })
}
