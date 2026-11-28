//! A test driving noobify (scripts/party-e2e.mjs, several noobifys in a listening party
//! against a relay of their own), in a build made for it alone: `--features e2e`, which
//! no release is built with, and only in a test run (`--offscreen`). An off-screen
//! window takes no clicks, so the test says what to do in a file, `e2e-in.txt` in the
//! settings folder, a line at a time; and noobify says what it did in `e2e-out.txt`
//! beside it: what listening along notes, and what each line made of it.
//!
//! The lines: `name <name>`; `party <file>...` (a party started here, playing those
//! files, `|` between them); `knock <door>` (a link's ask to listen along, said yes to);
//! `invite` (the party panel's "Invite someone": its link said, a party started);
//! `accept`; `next`; `ask <uri> <title>` (a song asked of the host); `unqueue <uri>`;
//! `remove <name>`, `block <name>`; `open <link>` (a `noobify://` link opened); `paste
//! <link>` (a party's invite link pasted in the search box); `linkjoins straight|ask`
//! and `resetlink` (the party settings' "Who your invite link lets in" and "Make a new link"); `react <kind>` (a reaction sent, `heart`…); `rejoin` (the last
//! room followed, on the token it had); `leave`; `end`; `status`; `quit` (the window
//! closed, as its close button does); `stats <name>` and `statsagain <name>` (a member's
//! stats card, see `member_stats`), `sharestats on|off`.
//!
//! For a party's timing: `songs <dir>` (songs anyone in the party can play,
//! `youtube:e2e<Name>` playing `<dir>\<Name>.wav`, as if fetched); `fetch <ms>` (how long
//! fetching one takes here); `pick <uri> <title>` (a song played as a click plays it);
//! `control on|off` (whether everyone steers the party hosted here); `offline <secs>`
//! (this PC pretends to be offline from now, see `net::pretend_for`). Each change of the
//! song shown, and each start of its sound, is said with the time (`shows`, `plays`: ms
//! since 1970, the same clock for every noobify on the PC).
//!
//! For songs of someone's own files and lists: `import <file>...` (files added to this
//! noobify's songs, `|` between them); `release <artist>|<title>|<secs>|<uri>` (a record
//! the catalogue would know, played from `<uri>`; the test's catalogue is only these);
//! `pickfile <file>` (a file of this PC's played as a click plays it); `picklist <uri>
//! <title>|...` (a list played from its first song); `queue <uri> <title>` (Add to
//! queue); `stay` and `leaveparty` (the answer to "Leave the party to play this?").
//!
//! For the first screen, music folders, offline and the tour (scripts/features-e2e.mjs):
//! `playfiles <file>...` (files of this PC's played as a list, `|` between them, or a
//! streamed song of the test's, `<uri> <title>`);
//! `workoffline on|off` (Settings' "Work offline"); `unfolder <folder>` (Settings' Remove
//! on a music folder); and `click <what> [<which>]`, a click the window can't be given
//! off-screen, taken by the window as its own (see `asked`): `click welcome without|offline`,
//! `click folders start|later`, `click tour try`, `click open <list>` (a list opened from the
//! library, by name, or `liked`). The window says what it shows (`shown`), in `status`.
//!
//! For the speakers (a default device changed under a paused song): `pause` and `resume`,
//! the play button pressed while a song plays, or while it is paused (`status` says
//! which, in `paused`). A test that measures what comes out of a virtual device asks for
//! the sound a test run otherwise keeps silent with `NOOBIFY_E2E_AUDIBLE=1` in the
//! environment (see `args::audible`).

use crate::api::Track;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

/// Now, in ms since 1970.
fn unix_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// Where the test's songs are (`songs`), and how long one takes to come (`fetch`).
static SONGS: Mutex<Option<PathBuf>> = Mutex::new(None);
static FETCH_MS: AtomicU64 = AtomicU64::new(0);

/// The records the test's catalogue knows (`release`).
static RELEASES: Mutex<Vec<Track>> = Mutex::new(Vec::new());

/// The records the test's catalogue knows, in place of the real one.
pub fn releases() -> Vec<Track> {
    RELEASES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The file a test's song (`youtube:e2e<Name>`) plays from, in place of YouTube.
pub fn song(uri: &str) -> Option<PathBuf> {
    let name = uri.strip_prefix("youtube:e2e")?;
    let path = SONGS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.join(format!("{name}.wav"));
    path.exists().then_some(path)
}

/// A test's song is on its way: it takes as long as `fetch` says (or until it is let go of).
pub fn fetching(path: &Path, stop: &AtomicBool) {
    if SONGS.lock().unwrap_or_else(|e| e.into_inner()).as_deref().is_none_or(|dir| path.parent() != Some(dir)) {
        return;
    }
    let until = Instant::now() + Duration::from_millis(FETCH_MS.load(Ordering::Relaxed));
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Says when the song shown changes, and when its sound starts.
fn watch(player: crate::player::PlayerHandle) {
    crate::pool::spawn(move || {
        let (mut shown, mut played, mut knock) = (None, None, None);
        loop {
            std::thread::sleep(Duration::from_millis(5));
            // Why a knock didn't get in, as the listener is told.
            let why = crate::along::knock_said();
            if why.is_some() && why != knock {
                said(&format!("knock said {}", why.as_deref().unwrap_or_default()));
            }
            knock = why;
            let s = player.state.lock().unwrap_or_else(|e| e.into_inner());
            let current = s.current().map(|t| t.uri.clone());
            let sounds = s.playing && !s.loading;
            drop(s);
            if current != shown {
                said(&format!("shows {} {}", current.as_deref().unwrap_or("-"), unix_ms()));
                (shown, played) = (current.clone(), None);
            }
            if sounds && played != current {
                said(&format!("plays {} {}", current.as_deref().unwrap_or("-"), unix_ms()));
                played = current;
            }
        }
    });
}

/// What the window shows, as it says for the test (see `shown`), by what it is.
static SHOWN: Mutex<std::collections::BTreeMap<&'static str, String>> = Mutex::new(std::collections::BTreeMap::new());

/// The window says what it shows of `what` (the screen, the Download button…), for `status`.
pub fn shown(what: &'static str, how: &str) {
    let mut all = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if all.get(what).is_none_or(|was| was != how) {
        all.insert(what, how.to_owned());
    }
}

/// Clicks asked for (`click <what> <which>`), until the window takes them.
static ASKED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// A click on `what` the test asked for, taken: which (`without`, `start`, a list's name…).
pub fn asked(what: &str) -> Option<String> {
    let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let at = all.iter().position(|(w, _)| w == what)?;
    let (_, which) = all.remove(at);
    said(&format!("clicked {what} {which}"));
    Some(which)
}

/// Starts taking the test's lines (once): as soon as the window or the player is there
/// (the first screen has no player yet).
pub fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !crate::offscreen() {
        return;
    }
    ONCE.call_once(|| {
        crate::pool::spawn(run);
    });
    // (From `remote::serve`, the player just there: said at once, before anything it
    // starts says a word, such as going back into a party after an update.)
    if crate::remote::player().is_some() {
        ready();
    }
}

/// Says "ready" to the test, once.
fn ready() {
    static READY: std::sync::Once = std::sync::Once::new();
    READY.call_once(|| said("ready"));
}

fn run() {
    {
        while crate::remote::player().is_none() && !SHOWN.lock().unwrap_or_else(|e| e.into_inner()).contains_key("screen") {
            std::thread::sleep(Duration::from_millis(20));
        }
        ready();
        let mut watching = false;
        let path = crate::config::dir().join("e2e-in.txt");
        let mut read = 0u64;
        let mut last_room = None;
        loop {
            std::thread::sleep(Duration::from_millis(150));
            if let Some(f) = crate::along::following() {
                last_room = Some(f.room);
            }
            let player = crate::remote::player();
            if let Some(p) = player.as_ref().filter(|_| !watching) {
                watch(p.clone());
                watching = true;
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
                // Lines for the window, or with no player yet (the first screen).
                if let Some(done) = windowed(what, rest, player.as_ref()) {
                    if let Err(why) = done {
                        said(&format!("! {why}"));
                    }
                    continue;
                }
                let Some(player) = player.clone() else {
                    said("! no player yet");
                    continue;
                };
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
                        // As the "Ask to listen along" button's link does.
                        crate::link::open(&format!("noobify://along?d={rest}&t=a%20song"));
                        Ok(())
                    }
                    // As the party panel's "Invite someone" does.
                    "invite" => {
                        crate::along::start_party();
                        match crate::discord::invite_link() {
                            Some(link) => {
                                said(&format!("invite {link}"));
                                Ok(())
                            }
                            None => Err("no invite link".to_owned()),
                        }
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
                    // The play button, pressed only where it does what the line says (see
                    // `presses`): the same press a click, the space bar or a media key is.
                    "pause" | "resume" => {
                        let (chosen, playing) = {
                            let s = crate::lock(&player.state);
                            (s.current().is_some(), s.playing)
                        };
                        presses(what == "pause", chosen, playing).map(|press| {
                            if press {
                                player.toggle();
                            }
                        })
                    }
                    "songs" => {
                        *SONGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(PathBuf::from(rest));
                        Ok(())
                    }
                    // The PC offline from now for this many seconds (see `net::pretend_for`).
                    "offline" => match rest.parse() {
                        Ok(secs) => {
                            crate::net::pretend_for(secs);
                            Ok(())
                        }
                        Err(_) => Err("offline <secs>".to_owned()),
                    },
                    "fetch" => match rest.parse() {
                        Ok(ms) => {
                            FETCH_MS.store(ms, Ordering::Relaxed);
                            Ok(())
                        }
                        Err(_) => Err("fetch <ms>".to_owned()),
                    },
                    "pick" => {
                        let (uri, name) = rest.split_once(' ').unwrap_or((rest, "Picked"));
                        said(&format!("picked {uri} {}", unix_ms()));
                        player.play_tracks(vec![e2e_track(uri, name)], 0);
                        Ok(())
                    }
                    "import" => {
                        let tracks = crate::local::import(&rest.split('|').map(std::path::PathBuf::from).collect::<Vec<_>>());
                        if tracks.is_empty() { Err("no songs in those files".to_owned()) } else { Ok(()) }
                    }
                    "release" => match rest.split('|').collect::<Vec<_>>()[..] {
                        [artist, title, secs, uri] => {
                            let t = Track { uri: uri.to_owned(), name: title.to_owned(), artists: artist.to_owned(), credits: vec![(artist.to_owned(), String::new())], album: "e2e".into(), album_id: "e2e".into(), duration_ms: secs.parse::<u32>().unwrap_or(0) * 1000, ..Default::default() };
                            RELEASES.lock().unwrap_or_else(|e| e.into_inner()).push(t);
                            Ok(())
                        }
                        _ => Err("release <artist>|<title>|<secs>|<uri>".to_owned()),
                    },
                    "pickfile" => match crate::local::import(&[PathBuf::from(rest)]).into_iter().next() {
                        Some(t) => {
                            said(&format!("picked {} {}", t.uri, unix_ms()));
                            player.play_tracks(vec![t], 0);
                            Ok(())
                        }
                        None => Err("no song in that file".to_owned()),
                    },
                    "picklist" => {
                        let tracks: Vec<Track> = rest.split('|').filter_map(|p| p.split_once(' ')).map(|(uri, name)| e2e_track(uri, name)).collect();
                        player.play_tracks(tracks, 0);
                        Ok(())
                    }
                    "queue" => {
                        let (uri, name) = rest.split_once(' ').unwrap_or((rest, "Queued"));
                        player.enqueue(e2e_track(uri, name), false);
                        Ok(())
                    }
                    "stay" | "leaveparty" => match crate::along::leave_asked() {
                        Some(_) => {
                            crate::along::answer_leave(what == "leaveparty");
                            Ok(())
                        }
                        None => Err("nothing is asked".to_owned()),
                    },
                    "control" => {
                        let on = rest == "on";
                        crate::along::set_party_open(on);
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
                        let t = e2e_track(uri, name);
                        if crate::along::ask(crate::along::Ask::Play(vec![t], 0)) { Ok(()) } else { Err("not listening along".to_owned()) }
                    }
                    "remove" | "block" => match crate::along::party().and_then(|p| p.members.into_iter().find(|m| m.name == rest)) {
                        Some(m) => {
                            crate::along::remove(&m.id, what == "block");
                            Ok(())
                        }
                        None => Err(format!("{rest} isn't in the party")),
                    },
                    // A link opened, as Windows hands noobify one (`noobify://along?…`).
                    "open" => {
                        crate::link::open(rest);
                        Ok(())
                    }
                    // A party's invite link pasted in the search box.
                    "paste" => {
                        if crate::along::join_link(rest) { Ok(()) } else { Err("not a party's link".to_owned()) }
                    }
                    // The party settings' "Who your invite link lets in", and "Make a new link".
                    "linkjoins" => {
                        crate::along::set_link_joins_straight(rest == "straight");
                        Ok(())
                    }
                    "resetlink" => {
                        crate::along::reset_link();
                        Ok(())
                    }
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
                    "react" => match crate::reactions::KINDS.iter().position(|(w, _)| *w == rest) {
                        Some(kind) if crate::reactions::send(kind) => Ok(()),
                        Some(_) => Err("the reaction wasn't sent".to_owned()),
                        None => Err(format!("no reaction {rest}")),
                    },
                    // The song playing liked, as from its heart (see `App::set_liked`).
                    "like" => {
                        let here = crate::lock(&player.state).current().cloned();
                        match here {
                            Some(t) => {
                                crate::party_log::like_here(&t);
                                Ok(())
                            }
                            None => Err("nothing plays".to_owned()),
                        }
                    }
                    // (A part that is no file, `<uri> <title>`, is a streamed song of the test's.)
                    "playfiles" => {
                        let tracks: Vec<Track> = rest.split('|').flat_map(|part| match part.split_once(' ').filter(|_| !Path::new(part).exists()) {
                            Some((uri, name)) if !uri.contains('\\') => vec![e2e_track(uri, name)],
                            _ => crate::local::import(&[PathBuf::from(part)]),
                        }).collect();
                        if tracks.is_empty() {
                            Err("no songs in those files".to_owned())
                        } else {
                            player.play_tracks(tracks, 0);
                            Ok(())
                        }
                    }
                    // Closing as an update closes noobify (see `rejoin`), with no update.
                    "updatequit" => {
                        crate::update::pretend_applying();
                        crate::remote::close();
                        Ok(())
                    }
                    // The host's say on going into another party from their own (see
                    // `along::join_asked`): `yes` or `no`.
                    "joinanswer" => {
                        if crate::along::join_asked().is_none() {
                            Err("nothing asked".to_owned())
                        } else {
                            crate::along::answer_join(rest == "yes");
                            Ok(())
                        }
                    }
                    // A member's stats card opened, as from their row (afresh: `statsagain`),
                    // said as `stats <name> card <top artist>|not-shared|unreached`; and
                    // whether this noobify shares its own.
                    "stats" => crate::member_stats::e2e_ask(rest, false),
                    "statsagain" => crate::member_stats::e2e_ask(rest, true),
                    "sharestats" => {
                        let on = rest == "on";
                        crate::config::update(|c| c.party_stats.on = on);
                        Ok(())
                    }
                    _ => Err("no such line".to_owned()),
                };
                if let Err(why) = done {
                    said(&format!("! {why}"));
                }
            }
        }
    }
}

/// A line that needs no player (the first screen has none), or is for the window: what
/// came of it; `None` for the rest.
fn windowed(what: &str, rest: &str, player: Option<&crate::player::PlayerHandle>) -> Option<Result<(), String>> {
    Some(match what {
        "status" => {
            said(&format!("status {}", status(player)));
            Ok(())
        }
        "quit" => {
            crate::remote::close();
            Ok(())
        }
        "click" => {
            let (what, which) = rest.split_once(' ').unwrap_or((rest, ""));
            ASKED.lock().unwrap_or_else(|e| e.into_inner()).push((what.to_owned(), which.to_owned()));
            crate::remote::repaint();
            Ok(())
        }
        // Settings' "Work offline".
        "workoffline" => {
            crate::settings::set_work_offline(rest == "on");
            Ok(())
        }
        // Settings' Remove, on a music folder.
        "unfolder" => {
            crate::folders::remove(rest);
            crate::remote::repaint();
            Ok(())
        }
        _ => return None,
    })
}

/// Whether `pause` (or `resume`) presses the play button: with a song `chosen`, only
/// when it isn't already as asked (`playing` or not), so the line never does the
/// opposite of what it says. With no song there is nothing to press.
fn presses(pause: bool, chosen: bool, playing: bool) -> Result<bool, String> {
    if !chosen {
        return Err("nothing plays".to_owned());
    }
    Ok(playing == pause)
}

/// A song of the test's, as a song from YouTube would be (its album known: nothing is
/// looked up for it).
fn e2e_track(uri: &str, name: &str) -> Track {
    Track { uri: uri.to_owned(), name: name.to_owned(), artists: "e2e".into(), album: "e2e".into(), album_id: "e2e".into(), duration_ms: 200_000, ..Default::default() }
}

/// How things are here, for the test: the room (followed, or this noobify's own), who is
/// in the party, and what plays.
fn status(player: Option<&crate::player::PlayerHandle>) -> serde_json::Value {
    let following = crate::along::following();
    let (mut current, mut current_uri, mut queue, mut failed, mut sounds, mut paused, mut at_ms, mut listed) = (None, None, Vec::new(), false, false, false, 0, Vec::new());
    if let Some(player) = player {
        let s = player.state.lock().unwrap_or_else(|e| e.into_inner());
        current = s.current().map(|t| t.name.clone());
        current_uri = s.current().map(|t| t.uri.clone());
        queue = s.coming(20).into_iter().map(|t| t.uri).collect();
        (failed, sounds, at_ms) = (s.failed, s.playing && !s.loading, s.position_ms());
        paused = s.current().is_some() && !s.playing;
        listed = s.queue.clone();
    }
    // The party's songs to come as this noobify shows them, each with who added it.
    let up_next: Vec<String> = match crate::along::room_queue() {
        Some(room) if following.is_some() => room.into_iter().map(|(t, by)| format!("{} {by}", t.uri)).collect(),
        _ => player.map(|p| p.state.lock().unwrap_or_else(|e| e.into_inner()).coming(20).into_iter().map(|t| format!("{} {}", t.uri, crate::along::added_by(&t.uri))).collect()).unwrap_or_default(),
    };
    // Songs a list shows greyed, passed over (as `views` greys them): offline (or while
    // YouTube refuses), those not on this PC.
    let refused = crate::youtube::refused() || !crate::net::up();
    let greyed: Vec<String> = listed.iter().filter(|t| refused && !crate::player::playable_now(t)).map(|t| t.uri.clone()).collect();
    // The playlists made here (a folder's own, "Local files"…), by name, with their songs.
    let lists: serde_json::Map<String, serde_json::Value> = crate::library::playlists(&[]).into_iter().filter(|c| crate::library::is_own(&c.id)).map(|c| (c.name, serde_json::json!(crate::youtube::extras(&c.id).into_iter().map(|t| t.name).collect::<Vec<_>>()))).collect();
    let folders = crate::folders::status();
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
        "uri": current_uri,
        "failed": failed,
        "queue": queue,
        "up_next": up_next,
        "leave_asked": crate::along::leave_asked().map(|t| t.name),
        // Who asks to join, as the host's asks card shows them (from Discord or a knock).
        "asking": crate::along::requests().into_iter().map(|r| r.name).collect::<Vec<_>>(),
        "my_id": crate::along::my_public_id(),
        "who": crate::along::my_who(),
        "join_asked": crate::along::join_asked().map(|(heir, _)| heir),
        "knocking": crate::along::knocking_for().is_some(),
        "rejoining": crate::along::rejoining(),
        "recap": crate::party_log::e2e_status(),
        "recap_showing": crate::party_log::showing().is_some(),
        "sounds": sounds,
        "paused": paused,
        "at_ms": at_ms,
        "greyed": greyed,
        "net": format!("{:?}", crate::net::state()),
        "work_offline": crate::config::load().work_offline,
        "music_folders": crate::folders::all(),
        "folders_busy": folders.busy,
        "lists": lists,
        "liked": crate::youtube::saved().into_iter().map(|t| t.name).collect::<Vec<_>>(),
        "shown": SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `pause` presses the play button only while the song plays, `resume` only while
    /// it is paused: said twice, neither undoes itself.
    #[test]
    fn pause_and_resume_press_play_only_where_it_does_what_they_say() {
        assert_eq!(presses(true, true, true), Ok(true));
        assert_eq!(presses(true, true, false), Ok(false));
        assert_eq!(presses(false, true, false), Ok(true));
        assert_eq!(presses(false, true, true), Ok(false));
    }

    /// With no song chosen, the test is told so (not "no such line", which a test takes
    /// for a build without these lines).
    #[test]
    fn pause_and_resume_with_no_song_say_nothing_plays() {
        for (pause, playing) in [(true, false), (false, false), (true, true), (false, true)] {
            assert_eq!(presses(pause, false, playing), Err("nothing plays".to_owned()));
        }
    }
}
