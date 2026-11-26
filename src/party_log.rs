//! What played in a listening party while this noobify was in it, kept here and
//! nowhere else: each song, who in the party picked it, when it played and how long it
//! was heard here. Nothing of it goes to the relay or to anyone.
//!
//! A stretch begins once someone else is in the party with this noobify (a host alone
//! in a party it started has none yet), and ends when this noobify is out of it, however
//! that came about: the party ended, it left (the host too, handing it on), noobify
//! closed, or its connection to the room was gone for good. What it was is then a recap
//! (see `Recap`), shown at once, with the party's mix to save as a playlist if wanted.
//! Someone who came in late has theirs from when they came; one back in the same party
//! within `REJOIN` of being out of it carries on the stretch they had.
//!
//! The stretch is written down as it goes (`party-now.json`, beside the settings), so a
//! crash or a closed noobify still has its recap, on the next start. The last few
//! recaps are kept too (`parties.json`), for the party's view to show again.

use crate::api::Track;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Back in the same party within this long (ms), it is the same stretch.
pub const REJOIN: u64 = 120_000;
/// A song heard less than this (ms) was skipped, not played: not in the mix, unless it
/// was the last one.
pub const SKIPPED: u64 = 30_000;
/// How many recaps are kept.
pub const KEPT: usize = 5;
/// The longest step (ms) counted as heard between two looks: a PC that slept between
/// them heard nothing meanwhile.
const LONGEST_STEP: u64 = 5_000;
/// How often (ms) the stretch is written down while nothing else about it changes.
const SAVE_EVERY: u64 = 10_000;

/// One song as it played in the party, here.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Play {
    /// The song as the room names it: the same song played again has the same.
    pub key: String,
    /// The song as the party knows it (its title, artist and cover).
    pub track: Track,
    /// What goes in the party's mix for it: the song as it played here (a file of
    /// someone's found here as a file or record of this PC's own), or `None` for a file
    /// of someone's that nothing here stood for.
    pub mix: Option<Track>,
    /// Who in the party picked it, by their id in it (see `along::Member`).
    pub by: String,
    /// When it began playing here (ms since 1970), and how long it was heard (ms).
    pub at: u64,
    pub heard: u64,
}

/// One stretch of a party, as this noobify was in it.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stretch {
    /// The party, as Discord's party id names it (never the room itself, which lets
    /// anyone in: see `along::party_id`).
    pub room: String,
    /// This noobify's id in the party, and whether it was the host.
    pub me: String,
    pub hosted: bool,
    /// The host's name, as last seen.
    pub host: String,
    /// Everyone named in it at any time, by their id in it, with the name they last had,
    /// in the order they were first seen.
    pub people: Vec<(String, String)>,
    /// The most there were at once that weren't named (older noobifys).
    pub unnamed: usize,
    /// When it began and when this noobify was last seen in it (ms since 1970).
    pub start: u64,
    pub last: u64,
    pub plays: Vec<Play>,
}

/// A stretch that ended: what the recap card shows.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recap {
    pub stretch: Stretch,
    /// The party's own name, when it had one (see `along::room_name`).
    pub name: Option<String>,
    /// Whether its mix was saved as a playlist. Until it is, the recap still offers it.
    pub saved: bool,
}

/// What this noobify sees of the party it is in, each second.
#[derive(Clone, Default)]
pub struct Seen {
    pub room: String,
    pub me: String,
    pub hosting: bool,
    pub host: String,
    pub people: Vec<(String, String)>,
    pub unnamed: usize,
    /// How many others are in it now.
    pub others: usize,
    pub song: Option<Song>,
    pub playing: bool,
}

/// The party's song playing here.
#[derive(Clone, Default)]
pub struct Song {
    pub key: String,
    pub track: Track,
    pub mix: Option<Track>,
    pub by: String,
}

/// What a step of the log came to.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// The stretch changed: worth writing down now.
    Changed,
    /// The stretch ended: its recap is the newest of `past`.
    Ended,
    /// A stretch ended just before was taken up again (back within `REJOIN`): its recap
    /// is no longer one.
    Resumed,
}

/// The stretch going on, and the recaps of those before, the newest first.
#[derive(Default, Serialize, Deserialize)]
pub struct Log {
    pub now: Option<Stretch>,
    pub past: Vec<Recap>,
}

impl Log {
    /// One look at the party (`None`: not in one) at `at` (ms since 1970).
    pub fn step(&mut self, seen: Option<&Seen>, at: u64) -> Step {
        let mut step = Step::Nothing;
        // Out of it, or in another party now: the stretch is over.
        if self.now.as_ref().is_some_and(|now| seen.is_none_or(|s| s.room != now.room)) {
            self.end();
            step = Step::Ended;
        }
        let Some(s) = seen else { return step };
        if self.now.is_none() {
            if s.others == 0 {
                return step;
            }
            match self.past.first().filter(|r| step == Step::Nothing && r.stretch.room == s.room && at.saturating_sub(r.stretch.last) <= REJOIN) {
                Some(_) => {
                    self.now = Some(self.past.remove(0).stretch);
                    step = Step::Resumed;
                }
                None => {
                    self.now = Some(Stretch { room: s.room.clone(), me: s.me.clone(), hosted: s.hosting, start: at, last: at, ..Default::default() });
                    if step == Step::Nothing {
                        step = Step::Changed;
                    }
                }
            }
        }
        let now = self.now.as_mut().expect("a stretch");
        let dt = at.saturating_sub(now.last).min(LONGEST_STEP);
        now.last = at;
        now.me.clone_from(&s.me);
        now.host.clone_from(&s.host);
        now.unnamed = now.unnamed.max(s.unnamed);
        for (id, name) in &s.people {
            match now.people.iter_mut().find(|(i, _)| i == id) {
                Some(p) => p.1.clone_from(name),
                None => {
                    now.people.push((id.clone(), name.clone()));
                    if step == Step::Nothing {
                        step = Step::Changed;
                    }
                }
            }
        }
        if let Some(song) = &s.song {
            match now.plays.last_mut().filter(|p| p.key == song.key) {
                Some(p) => {
                    if s.playing {
                        p.heard += dt;
                    }
                    // (What stands for it here may be found after it began.)
                    if p.mix.is_none() && song.mix.is_some() {
                        p.mix.clone_from(&song.mix);
                    }
                }
                None => {
                    now.plays.push(Play { key: song.key.clone(), track: song.track.clone(), mix: song.mix.clone(), by: song.by.clone(), at, heard: 0 });
                    if step == Step::Nothing {
                        step = Step::Changed;
                    }
                }
            }
        }
        step
    }

    /// The stretch going on ends, its recap the newest.
    fn end(&mut self) {
        if let Some(now) = self.now.take() {
            self.past.insert(0, Recap { stretch: now, name: crate::along::room_name(), saved: false });
            self.past.truncate(KEPT);
        }
    }
}

impl Stretch {
    /// The name of someone in it, by their id: "You" for this noobify.
    pub fn name_of(&self, id: &str) -> String {
        if id == self.me {
            return "You".to_owned();
        }
        if id == crate::along::HOST && !self.host.is_empty() {
            return self.host.clone();
        }
        self.people.iter().find(|(i, _)| i == id).map_or_else(|| "Someone".to_owned(), |(_, n)| n.clone())
    }

    /// Everyone else in it, by name: the host first.
    pub fn others(&self) -> Vec<String> {
        let host = self.people.iter().filter(|(i, _)| i == crate::along::HOST);
        let rest = self.people.iter().filter(|(i, _)| i != crate::along::HOST);
        let mut names: Vec<String> = Vec::new();
        for (_, name) in host.chain(rest).filter(|(i, _)| *i != self.me) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    /// How many were in it, this noobify too.
    pub fn people_count(&self) -> usize {
        1 + self.others().len() + self.unnamed
    }

    /// How long this noobify was in it (ms).
    pub fn length(&self) -> u64 {
        self.last.saturating_sub(self.start)
    }

    /// How many songs each one picked, by name, the most first (then in the order they
    /// first picked).
    pub fn picks(&self) -> Vec<(String, usize)> {
        let mut picks: Vec<(String, usize)> = Vec::new();
        for p in &self.plays {
            let name = self.name_of(&p.by);
            match picks.iter_mut().find(|(n, _)| *n == name) {
                Some(n) => n.1 += 1,
                None => picks.push((name, 1)),
            }
        }
        picks.sort_by(|a, b| b.1.cmp(&a.1));
        picks
    }

    /// The artist most played in it, by its songs' lead artists, with how many of
    /// theirs played; the first to get there on a tie.
    pub fn top_artist(&self) -> Option<(String, usize)> {
        let mut count: Vec<(String, usize)> = Vec::new();
        for p in &self.plays {
            let lead = p.track.artists.split([',', '&']).next().unwrap_or_default().trim();
            if lead.is_empty() {
                continue;
            }
            match count.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(lead)) {
                Some(a) => a.1 += 1,
                None => count.push((lead.to_owned(), 1)),
            }
        }
        let most = count.iter().map(|(_, n)| *n).max()?;
        count.into_iter().find(|(_, n)| *n == most)
    }

    /// The party's mix: the songs in the order they played, each once, but for those
    /// skipped (heard under `SKIPPED`, the last one aside); and how many songs had to be
    /// left out, files of someone's that nothing here stood for.
    pub fn mix(&self) -> (Vec<Track>, usize) {
        let (mut songs, mut keys, mut left): (Vec<Track>, Vec<&str>, Vec<&str>) = Default::default();
        let last = self.plays.len().saturating_sub(1);
        for (i, p) in self.plays.iter().enumerate() {
            if (p.heard < SKIPPED && i != last) || keys.contains(&p.key.as_str()) {
                continue;
            }
            match &p.mix {
                Some(t) if !songs.iter().any(|s| s.uri == t.uri) => {
                    keys.push(&p.key);
                    left.retain(|k| *k != p.key);
                    songs.push(t.clone());
                }
                Some(_) => keys.push(&p.key),
                None if !left.contains(&p.key.as_str()) => left.push(&p.key),
                None => {}
            }
        }
        (songs, left.len())
    }
}

impl Recap {
    /// The name its mix is saved by: the party's own, or who it was with and when.
    pub fn mix_name(&self) -> String {
        if let Some(name) = self.name.as_ref().filter(|n| !n.trim().is_empty()) {
            return name.clone();
        }
        let day = crate::stats::day_of(self.stretch.start / 1000);
        let date = crate::stats::short_day(day, crate::stats::day_of(now_ms() / 1000));
        match with_names(&self.stretch.others()) {
            Some(names) => format!("Party with {names} \u{b7} {date}"),
            None => format!("Listening party \u{b7} {date}"),
        }
    }

    /// Which recap this is (they are told apart by when they began).
    pub fn id(&self) -> u64 {
        self.stretch.start
    }
}

/// "Ana", "Ana and Bo", "Ana, Bo and Cy", "Ana, Bo and 3 others".
pub fn with_names(names: &[String]) -> Option<String> {
    Some(match names {
        [] => return None,
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()),
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---- Kept on disk ----

fn now_file(dir: &Path) -> PathBuf {
    dir.join("party-now.json")
}

fn past_file(dir: &Path) -> PathBuf {
    dir.join("parties.json")
}

impl Log {
    /// The log as kept in `dir`. A stretch left there (noobify closed in a party, or
    /// crashed) ended when it was last written down: its recap is the newest, and
    /// `true` says so, to show it.
    pub fn read(dir: &Path) -> (Log, bool) {
        let past = std::fs::read(past_file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut log = Log { now: None, past };
        let left: Option<Stretch> = std::fs::read(now_file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let ended = left.is_some();
        if let Some(left) = left {
            log.now = Some(left);
            log.end();
            log.write_past(dir);
            let _ = std::fs::remove_file(now_file(dir));
        }
        (log, ended)
    }

    /// Writes down the stretch going on (or that there is none).
    pub fn write_now(&self, dir: &Path) {
        match &self.now {
            Some(now) => {
                let _ = std::fs::create_dir_all(dir);
                if let Ok(json) = serde_json::to_vec(now) {
                    let _ = crate::config::save(now_file(dir), json);
                }
            }
            None => drop(std::fs::remove_file(now_file(dir))),
        }
    }

    pub fn write_past(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_vec(&self.past) {
            let _ = crate::config::save(past_file(dir), json);
        }
    }
}

// ---- This noobify's own log ----

struct Kept {
    log: Log,
    /// When the stretch going on was last written down.
    written: u64,
    /// The recap shown now, by its id.
    showing: Option<u64>,
    /// The invite to the party a recap is of, while that party may still be on (this
    /// noobify left it, others still in it): its recap offers it. Never written down.
    link: Option<(u64, String)>,
    /// The invite as last seen in the party, and whether others were in it then.
    last_link: Option<String>,
    others: bool,
    /// Kept only in memory (a test run's made-up recap).
    memory_only: bool,
}

static KEPT_LOG: Mutex<Option<Kept>> = Mutex::new(None);

/// The party ended, for everyone (not only this noobify left it): its recap offers no
/// invite to it.
static ENDED: AtomicBool = AtomicBool::new(false);

fn with_log<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    let mut kept = KEPT_LOG.lock().unwrap();
    let kept = kept.get_or_insert_with(|| {
        let (log, ended) = if cfg!(test) { (Log::default(), false) } else { Log::read(&crate::config::dir()) };
        let showing = ended.then(|| log.past.first().map(Recap::id)).flatten();
        Kept { log, written: 0, showing, link: None, last_link: None, others: false, memory_only: cfg!(test) }
    });
    f(kept)
}

/// noobify is closing: the stretch going on is written down as it is now, to be its
/// recap on the next start (not ended here: back in the party soon after, it carries on).
pub fn closing() {
    if let Some(k) = KEPT_LOG.lock().unwrap().as_ref().filter(|k| !k.memory_only && k.log.now.is_some()) {
        k.log.write_now(&crate::config::dir());
    }
}

/// The party this noobify is in ended for everyone (see `ENDED`).
pub fn party_ended() {
    ENDED.store(true, Ordering::Relaxed);
}

/// Looks at the party this noobify is in, each second (see `along::start`).
pub fn tick() {
    if crate::along::is_demo() {
        return;
    }
    let seen = seen();
    let link = seen.as_ref().filter(|s| s.others > 0).and_then(|_| crate::discord::invite_link());
    let at = now_ms();
    let dir = crate::config::dir();
    let shown = with_log(|k| {
        let step = k.log.step(seen.as_ref(), at);
        if seen.is_some() {
            k.others = seen.as_ref().is_some_and(|s| s.others > 0);
            if link.is_some() {
                k.last_link = link;
            }
        }
        let write = !k.memory_only;
        match step {
            Step::Ended => {
                let id = k.log.past.first().map(Recap::id);
                let on = k.others && !ENDED.swap(false, Ordering::Relaxed);
                k.link = id.zip(k.last_link.take().filter(|_| on));
                k.showing = id;
                k.others = false;
                if write {
                    k.log.write_past(&dir);
                }
                // (Ended and joined another at once: that one is written down below.)
            }
            Step::Resumed => {
                if k.showing == k.log.now.as_ref().map(|n| n.start) {
                    k.showing = None;
                }
                k.link = None;
                ENDED.store(false, Ordering::Relaxed);
                if write {
                    k.log.write_past(&dir);
                }
            }
            Step::Changed | Step::Nothing => {}
        }
        // (Ended while this noobify had no stretch of it: nothing to tell.)
        if k.log.now.is_none() && step != Step::Ended {
            ENDED.store(false, Ordering::Relaxed);
        }
        let due = step != Step::Nothing || (k.log.now.is_some() && at.saturating_sub(k.written) >= SAVE_EVERY);
        if write && due {
            k.log.write_now(&dir);
            k.written = at;
        }
        step == Step::Ended
    });
    if shown {
        crate::remote::repaint();
    }
}

/// What this noobify sees of its party now (`None`: not in one).
fn seen() -> Option<Seen> {
    use crate::along;
    let following = along::following().is_some();
    if !following && !along::started() {
        return None;
    }
    let room = along::party_id(&along::room().door);
    let others = along::party_size().saturating_sub(1);
    let mut s = Seen { room, others, hosting: !following, ..Default::default() };
    match along::party() {
        Some(p) => {
            s.me = p.me.clone();
            s.host = p.host.name.clone();
            s.people = std::iter::once(&p.host).chain(&p.members).filter(|m| !m.name.is_empty()).map(|m| (m.id.clone(), m.name.clone())).collect();
            s.unnamed = p.unnamed;
        }
        // (An older host says nothing of who is in its party.)
        None => {
            s.me = "me".into();
            s.host = "Your friend".into();
            s.people = vec![(along::HOST.into(), s.host.clone())];
            s.unnamed = others.saturating_sub(1);
        }
    }
    let player = crate::remote::player()?;
    let st = player.state.lock().unwrap();
    let here = st.current().cloned();
    s.playing = st.playing && !st.loading;
    drop(st);
    s.song = here.map(|t| {
        let room_song = along::room_song(&t);
        // A file of someone's: what stands for it here, if anything was found; a song
        // still under the room's name for it is unheard here.
        let mix = if along::is_private(&t.uri) { along::found(&t).flatten() } else { Some(t.clone()) };
        Song { key: room_song.uri.clone(), by: along::picked_by(&t.uri), track: room_song, mix }
    });
    Some(s)
}

/// The recaps kept, the newest first.
pub fn past() -> Vec<Recap> {
    with_log(|k| k.log.past.clone())
}

/// The recap to show now, if any.
pub fn showing() -> Option<Recap> {
    with_log(|k| k.showing.and_then(|id| k.log.past.iter().find(|r| r.id() == id).cloned()))
}

/// Shows a recap kept (`None`: closes it).
pub fn show(id: Option<u64>) {
    with_log(|k| k.showing = id);
}

/// The invite to the party a recap is of, while it may still be on.
pub fn link(id: u64) -> Option<String> {
    with_log(|k| k.link.as_ref().filter(|(i, _)| *i == id).map(|(_, l)| l.clone()))
}

/// A recap's mix was saved as a playlist.
pub fn saved(id: u64) {
    with_log(|k| {
        if let Some(r) = k.log.past.iter_mut().find(|r| r.id() == id) {
            r.saved = true;
        }
        if !k.memory_only {
            k.log.write_past(&crate::config::dir());
        }
    });
}

/// `--party-recap`: a recap to look at, of a made-up party, shown (and kept only in
/// memory). `--party-recap past` keeps it among the past ones without showing it.
pub fn demo_recap(songs: &[Track], show: bool) {
    let start = now_ms() - 83 * 60_000;
    let people = vec![("host".to_owned(), "Mara".to_owned()), ("a1".to_owned(), "You".to_owned()), ("b2".to_owned(), "Jules".to_owned()), ("c3".to_owned(), "Theo".to_owned())];
    let by = ["host", "b2", "a1", "host", "c3", "host", "b2", "host"];
    let plays = songs.iter().cycle().take(by.len()).zip(by).enumerate().map(|(i, (t, by))| {
        let mix = (i != 4).then(|| t.clone());
        Play { key: format!("{}#{i}", t.uri), track: t.clone(), mix, by: by.to_owned(), at: start + i as u64 * 240_000, heard: 200_000 }
    }).collect();
    let stretch = Stretch { room: "noobify-demo".into(), me: "a1".into(), hosted: false, host: "Mara".into(), people, unnamed: 0, start, last: now_ms(), plays };
    let recap = Recap { stretch, name: None, saved: false };
    let id = recap.id();
    with_log(|k| {
        k.memory_only = true;
        k.log.past.insert(0, recap);
        k.log.past.truncate(KEPT);
        if show {
            k.showing = Some(id);
            k.link = Some((id, format!("{}/demo", crate::along::site())));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, by: &str) -> Song {
        let t = Track { uri: format!("youtube:{id}"), name: format!("Song {id}"), artists: format!("Artist {}", &id[..1]), duration_ms: 200_000, ..Default::default() };
        Song { key: t.uri.clone(), mix: Some(t.clone()), track: t, by: by.into() }
    }

    fn seen(room: &str, others: usize, song: Option<Song>) -> Seen {
        let people = vec![("host".to_owned(), "Ana".to_owned()), ("me1".to_owned(), "Me".to_owned()), ("bo1".to_owned(), "Bo".to_owned())];
        Seen { room: room.into(), me: "me1".into(), hosting: false, host: "Ana".into(), people, unnamed: 0, others, song, playing: true }
    }

    /// Plays `songs` one after another for `secs` each, a look every second from `at`.
    fn play(log: &mut Log, at: &mut u64, room: &str, songs: &[(Song, u64)]) {
        for (s, secs) in songs {
            for _ in 0..*secs {
                log.step(Some(&seen(room, 2, Some(s.clone()))), *at);
                *at += 1000;
            }
        }
    }

    #[test]
    fn a_late_joiner_has_the_party_from_when_they_came() {
        let mut log = Log::default();
        let mut at = 1_000_000;
        // Nobody else in it yet: nothing kept.
        log.step(Some(&seen("r", 0, Some(song("a0", "host")))), at);
        assert!(log.now.is_none());
        at += 1000;
        play(&mut log, &mut at, "r", &[(song("b1", "host"), 40), (song("c2", "bo1"), 60)]);
        assert_eq!(log.step(None, at), Step::Ended);
        let r = &log.past[0].stretch;
        assert_eq!(r.start, 1_001_000);
        assert_eq!(r.plays.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["youtube:b1", "youtube:c2"]);
        assert_eq!(r.plays[0].heard, 39_000);
        assert_eq!(r.picks(), [("Ana".to_owned(), 1), ("Bo".to_owned(), 1)]);
        assert_eq!(r.others(), ["Ana", "Bo"]);
        assert_eq!(r.people_count(), 3);
    }

    #[test]
    fn leaving_early_keeps_only_what_played_while_in_it() {
        let mut log = Log::default();
        let mut at = 5_000;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 50), (song("b2", "me1"), 45)]);
        assert_eq!(log.step(None, at), Step::Ended);
        // The party plays on without this noobify: nothing more is kept.
        at += 1000;
        assert_eq!(log.step(None, at), Step::Nothing);
        let r = &log.past[0];
        assert_eq!(r.stretch.plays.len(), 2);
        assert_eq!(r.stretch.name_of("me1"), "You");
        assert_eq!(r.stretch.top_artist(), Some(("Artist a".to_owned(), 1)));
        assert!(r.mix_name().starts_with("Party with Ana and Bo \u{b7} "));
    }

    #[test]
    fn back_within_two_minutes_is_the_same_stretch() {
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40)]);
        assert_eq!(log.step(None, at), Step::Ended);
        at += 90_000;
        assert_eq!(log.step(Some(&seen("r", 2, Some(song("a1", "host")))), at), Step::Resumed);
        assert!(log.past.is_empty());
        play(&mut log, &mut at, "r", &[(song("b2", "host"), 40)]);
        log.step(None, at);
        assert_eq!(log.past.len(), 1);
        assert_eq!(log.past[0].stretch.start, 0);
        assert_eq!(log.past[0].stretch.plays.len(), 2);
        // Later than that, or in another party: a stretch of its own.
        at += REJOIN + 1000;
        play(&mut log, &mut at, "r", &[(song("c3", "host"), 5)]);
        log.step(None, at);
        play(&mut log, &mut at, "other", &[(song("d4", "host"), 5)]);
        log.step(None, at);
        assert_eq!(log.past.len(), 3);
    }

    #[test]
    fn the_mix_is_in_order_each_song_once_without_skips() {
        let mut log = Log::default();
        let mut at = 0;
        let mut lost = song("p5", "bo1");
        lost.mix = None;
        let mut lost_again = lost.clone();
        lost_again.track.name = "again".into();
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40), (song("b2", "host"), 10), (song("c3", "bo1"), 31), (song("a1", "me1"), 60), (lost, 40), (song("d4", "host"), 3), (lost_again, 40), (song("e5", "host"), 4)]);
        log.step(None, at);
        let (songs, left) = log.past[0].stretch.mix();
        // b2 and d4 skipped; a1 once; e5 last, so kept however short.
        assert_eq!(songs.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["youtube:a1", "youtube:c3", "youtube:e5"]);
        assert_eq!(left, 1);
        assert_eq!(log.past[0].stretch.picks(), [("Ana".to_owned(), 4), ("Bo".to_owned(), 3), ("You".to_owned(), 1)]);
    }

    #[test]
    fn heard_counts_only_while_playing_and_not_across_a_sleep() {
        let mut log = Log::default();
        let s = song("a1", "host");
        log.step(Some(&seen("r", 1, Some(s.clone()))), 0);
        log.step(Some(&seen("r", 1, Some(s.clone()))), 1000);
        let mut paused = seen("r", 1, Some(s.clone()));
        paused.playing = false;
        log.step(Some(&paused), 2000);
        log.step(Some(&seen("r", 1, Some(s))), 3_600_000);
        assert_eq!(log.now.as_ref().unwrap().plays[0].heard, 1000 + LONGEST_STEP);
    }

    #[test]
    fn a_stretch_written_down_is_a_recap_on_the_next_start() {
        let dir = std::env::temp_dir().join(format!("noobify-party-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40)]);
        log.step(None, at);
        log.past[0].saved = true;
        play(&mut log, &mut at, "r2", &[(song("b2", "bo1"), 35), (song("c3", "me1"), 2)]);
        log.write_past(&dir);
        log.write_now(&dir);
        // noobify closed (or crashed) mid-party.
        let (read, ended) = Log::read(&dir);
        assert!(ended && read.now.is_none());
        assert_eq!(read.past.len(), 2);
        let r = &read.past[0];
        assert_eq!(r.stretch.room, "r2");
        assert!(!r.saved && read.past[1].saved);
        assert_eq!(r.stretch.plays.len(), 2);
        assert_eq!(r.stretch.plays[0].heard, 34_000);
        assert_eq!(r.stretch.plays[1].by, "me1");
        assert_eq!(r.stretch.mix().0.len(), 2);
        // Read again, nothing is left over: no recap to show.
        let (again, ended) = Log::read(&dir);
        assert!(!ended && again.past.len() == 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_last_few_recaps_are_kept() {
        let mut log = Log::default();
        let mut at = 0;
        for i in 0..KEPT + 2 {
            play(&mut log, &mut at, &format!("room{i}"), &[(song("a1", "host"), 2)]);
            log.step(None, at);
        }
        assert_eq!(log.past.len(), KEPT);
        assert_eq!(log.past[0].stretch.room, format!("room{}", KEPT + 1));
    }

    #[test]
    fn names_read_naturally() {
        let n = |v: &[&str]| with_names(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&[]), None);
        assert_eq!(n(&["Ana", "Bo", "Cy"]).unwrap(), "Ana, Bo and Cy");
        assert_eq!(n(&["Ana", "Bo", "Cy", "Di", "Ed"]).unwrap(), "Ana, Bo and 3 others");
    }
}
