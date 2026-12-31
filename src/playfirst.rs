//! What is got ready before it is played, and what isn't. Playing comes first: the
//! songs someone is likely to click next are prepared a little (where their sound is on
//! YouTube), the queue's next songs whole, and nothing else. A library is never fetched
//! because it is there.
//!
//! Three ways (`Mode`), chosen in Settings:
//! - Smart Play-First (as it comes): the first few songs on screen, the song the pointer
//!   rests on, and the next two of the queue.
//! - Strict Play-Only: nothing before it is played.
//! - Background Trickle: Smart, and, while nothing else goes on, a song now and then:
//!   those played lately, then the rest of the list open, in their order.
//!
//! Background work (visible songs, pointer hover, background recheck, trickle) takes at
//! most `AN_HOUR` (20) lookups an hour from `youtube::CHECKS` (strictly inside 60 minus
//! the 20-check reserve kept for clicks and songs playing). Each lane stops before the
//! next more useful one (`Lane::stops_at`): the song pointed at is the likeliest to be
//! clicked, so half of background's twenty is its alone (see `hour`, where that was
//! weighed). In Smart Play-First, Auto DJ (`youtube::prebank`) and the queue's next
//! songs (`youtube::ahead`, `youtube::next_up`) may go past 20 up to 40 of 60 without
//! touching the 20 reserve, and count against background work's 20 too; once 40 are
//! used, the next song plays when its turn comes.
//!
//! A song the listener plays asks nothing of this and waits for none of it: what is
//! being prepared is dropped for it (see `work`), and a download under way makes room
//! (`youtube::give_way`).

use crate::api::Track;
use crate::youtube::{self, Source};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How much noobify gets ready by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Smart,
    Strict,
    Trickle,
}

impl Mode {
    /// As Settings lists them.
    pub const ALL: [Mode; 3] = [Mode::Smart, Mode::Strict, Mode::Trickle];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Smart => "Smart Play-First",
            Mode::Strict => "Strict Play-Only",
            Mode::Trickle => "Background Trickle",
        }
    }

    /// What it does, in a line or two.
    pub fn hint(self) -> &'static str {
        match self {
            Mode::Smart => "Gets songs ready before you play them, so they start faster: a few on screen, the one under your pointer and the next two in the queue",
            Mode::Strict => "Gets a song ready only when you play it. Uses the least internet, but each song takes a few seconds to start",
            Mode::Trickle => "Gets songs ready before you play them, plus a few more each hour while noobify isn't busy: first the ones you played lately, then the playlist you have open",
        }
    }
}

/// Read from config.json: a way this version doesn't know is the usual one, never a
/// settings file refused.
impl<'de> Deserialize<'de> for Mode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let read = serde_json::Value::deserialize(d)?;
        Ok(match read.as_str() {
            Some("strict") => Mode::Strict,
            Some("trickle") => Mode::Trickle,
            _ => Mode::Smart,
        })
    }
}

static MODE: AtomicU8 = AtomicU8::new(0);

pub fn mode() -> Mode {
    #[cfg(test)]
    if let Some(mode) = tests::MODE_HERE.get() {
        return mode;
    }
    Mode::ALL[MODE.load(Ordering::Relaxed) as usize]
}

/// The way chosen: at the start, and as Settings changes it.
pub fn set_mode(mode: Mode) {
    MODE.store(mode as u8, Ordering::Relaxed);
    READY.notify_all();
    crate::resolve::wake();
}

/// Songs asked of YouTube an hour for all that is got ready by itself: a third of the
/// hour's sixty, so at least forty are the listener's.
pub const AN_HOUR: usize = 20;

static ASKED: crate::limits::Hourly = crate::limits::Hourly::keeping_later("background-lookups.json", AN_HOUR);

/// What a song is got ready for, the least useful first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lane {
    /// One of the trickle's (and an imported song looked for on YouTube).
    Trickle,
    /// A song here whose match is looked at again (see `youtube::recheck`).
    Again,
    /// One on screen.
    View,
    /// The one the pointer rests on.
    Rest,
}

impl Lane {
    /// Taken only while fewer than this many of the hour's are, by any.
    pub const fn stops_at(self) -> usize {
        match self {
            Lane::Trickle | Lane::Again | Lane::View => AN_HOUR * 2 / 5,
            Lane::Rest => AN_HOUR,
        }
    }
}

/// Takes one of the hour's for `lane`, to get `key` ready; false (nothing taken) when
/// there is none for it.
pub fn take(lane: Lane, key: &str) -> bool {
    // (The tests' songs, side by side in one process, aren't counted together.)
    #[cfg(test)]
    let taken = !tests::SPENT_FOR.lock().unwrap().iter().any(|k| k == key);
    #[cfg(not(test))]
    let taken = left(lane) && youtube::player_check(youtube::CHECKS_KEPT_FOR_SONGS).is_some() && take_from(&ASKED, lane);
    crate::trace(&format!("ahead: {key} for {lane:?}{}", if taken { "" } else { ": not this hour" }));
    taken
}

/// Counts `key`, got ready whatever is left of background work's twenty (Auto DJ and
/// the queue's next songs, which are bounded by the hour's sixty minus the reserve).
pub fn count(key: &str) {
    #[cfg(test)]
    tests::COUNTED.lock().unwrap().push(key.to_owned());
    #[cfg(not(test))]
    count_in(&ASKED);
    crate::trace(&format!("ahead: {key} is next: counted, whatever is left"));
}

fn count_in(asked: &crate::limits::Hourly) {
    asked.with(|hour, now| hour.add(now));
}

fn take_from(asked: &crate::limits::Hourly, lane: Lane) -> bool {
    asked.with(|hour, now| {
        let open = hour.count() < lane.stops_at();
        if open {
            hour.add(now);
        }
        open
    })
}

fn left(lane: Lane) -> bool {
    ASKED.with(|hour, _| hour.count() < lane.stops_at()) && youtube::checks_left_for(youtube::Spend::Listed) > 0
}

/// How often YouTube is asked for what is only got ready: a few at once was what a quick
/// look down a list or through a song's versions came to, and what YouTube takes for a
/// bot. Two may go together, then one every `REFILL`; whatever is wanted next waits, and
/// what is no longer wanted by then is never asked for.
pub(crate) struct Spacing {
    /// The earliest times each of the two may be used again (see `now_ms`).
    again: [u64; 2],
}

/// How long after one is asked for its place is free again (ms).
const REFILL: u64 = 6_000;

impl Spacing {
    pub(crate) const fn new() -> Self {
        Self { again: [0; 2] }
    }

    /// Takes a turn at `now`; false when there is none yet.
    pub(crate) fn take(&mut self, now: u64) -> bool {
        let last = self.again[0].max(self.again[1]);
        let Some(free) = self.again.iter_mut().find(|at| **at <= now) else { return false };
        // (One every `REFILL` however they are spread, once the two are used.)
        *free = last.max(now) + REFILL;
        true
    }
}

static SPACING: Mutex<Spacing> = Mutex::new(Spacing::new());

/// Takes the next turn to ask YouTube for something only got ready (see `Spacing`): for
/// a song on screen, the one pointed at, or a version likely to be picked.
pub(crate) fn a_turn() -> bool {
    crate::lock(&SPACING).take(now_ms())
}

/// How many songs on screen are got ready: fewer on a small PC, where starting yt-dlp
/// is felt.
fn on_screen() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| if std::thread::available_parallelism().map_or(1, |n| n.get()) <= 4 { 3 } else { 5 })
}

/// How long the same songs stand on screen before the first is got ready (ms): a list
/// scrolled through asks for nothing.
const STANDS: u64 = 600;
/// How long the pointer rests on a song before it is (ms).
const RESTS: u64 = 300;
/// How long a song tried, whatever came of it, is left alone (ms).
const TRIED_FOR: u64 = 10 * 60 * 1000;
/// Between two of the trickle's songs (ms).
const TRICKLE_GAP: u64 = 3 * 60 * 1000;

/// A song to get ready, by its key in the bank.
#[derive(Clone, Debug)]
struct Want {
    key: String,
    source: Source,
}

fn want_of(track: &Track) -> Option<Want> {
    let source = youtube::source_for(track, true).filter(youtube::from_youtube)?;
    Some(Want { key: youtube::key_of(&source), source })
}

/// What is wanted ready now, and what comes next. Times are milliseconds of any one
/// clock.
#[derive(Default)]
struct Planner {
    /// The first songs on screen, by uri, and since when they stand there.
    seen: Vec<String>,
    since: u64,
    rows: Vec<Want>,
    /// The song the pointer rests on, its uri, and since when.
    rest: Option<(String, Option<Want>, u64)>,
    /// The songs tried lately, and when.
    tried: std::collections::VecDeque<(String, u64)>,
    /// When the trickle last took one.
    trickled: Option<u64>,
}

#[derive(Debug, PartialEq)]
enum Next {
    /// Get this one ready (its key).
    Ready(Lane, String),
    /// The trickle's turn.
    Trickle,
    /// Nothing before this many ms.
    Wait(u64),
}

impl Planner {
    /// These are on screen at `now` (the first of them, in order). Whether that is new.
    fn view(&mut self, now: u64, tracks: &[&Track]) -> bool {
        if self.seen.len() == tracks.len() && self.seen.iter().zip(tracks).all(|(uri, t)| *uri == t.uri) {
            return false;
        }
        self.seen = tracks.iter().map(|t| t.uri.clone()).collect();
        self.rows = tracks.iter().filter_map(|t| want_of(t)).collect();
        self.since = now;
        true
    }

    /// The pointer is on this song (`None`: on none). Whether that is new.
    fn point(&mut self, now: u64, track: Option<&Track>) -> bool {
        if self.rest.as_ref().map(|r| r.0.as_str()) == track.map(|t| t.uri.as_str()) {
            return false;
        }
        self.rest = track.map(|t| (t.uri.clone(), want_of(t), now));
        true
    }

    fn fresh(&self, now: u64, key: &str) -> bool {
        !self.tried.iter().any(|(k, at)| k == key && now < at + TRIED_FOR)
    }

    fn note_tried(&mut self, now: u64, key: &str) {
        self.tried.retain(|(k, at)| k != key && now < at + TRIED_FOR);
        self.tried.push_back((key.to_owned(), now));
    }

    /// The song's source, while it is still wanted.
    fn wanted(&self, key: &str) -> Option<&Want> {
        self.rest.iter().filter_map(|r| r.1.as_ref()).chain(&self.rows).find(|w| w.key == key)
    }

    /// What to do at `now`: the song pointed at first, then those on screen from the
    /// top, then the trickle. `open`: whether the hour still has room for a lane.
    fn next(&self, now: u64, mode: Mode, open: &dyn Fn(Lane) -> bool) -> Next {
        const LONG: u64 = 60_000;
        if mode == Mode::Strict {
            return Next::Wait(LONG);
        }
        let mut wait = LONG;
        if let Some((_, Some(w), at)) = &self.rest {
            if self.fresh(now, &w.key) && open(Lane::Rest) {
                match (at + RESTS).saturating_sub(now) {
                    0 => return Next::Ready(Lane::Rest, w.key.clone()),
                    soon => wait = soon,
                }
            }
        }
        if let Some(w) = self.rows.iter().find(|w| self.fresh(now, &w.key)).filter(|_| open(Lane::View)) {
            match (self.since + STANDS).saturating_sub(now) {
                0 => return Next::Ready(Lane::View, w.key.clone()),
                soon => wait = wait.min(soon),
            }
        }
        if mode == Mode::Trickle && open(Lane::Trickle) {
            // (The first of them a while after the start, like every one after it.)
            match (self.trickled.unwrap_or(0) + TRICKLE_GAP).saturating_sub(now) {
                0 => return Next::Trickle,
                soon => wait = wait.min(soon),
            }
        }
        Next::Wait(wait)
    }
}

static PLAN: Mutex<Option<Planner>> = Mutex::new(None);
static READY: Condvar = Condvar::new();
/// The list open, for the trickle.
static OPEN: Mutex<Vec<Track>> = Mutex::new(Vec::new());

fn plan<R>(f: impl FnOnce(&mut Planner) -> R) -> R {
    f(crate::lock(&PLAN).get_or_insert_with(Planner::default))
}

fn now_ms() -> u64 {
    static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The rows of a list on screen now (`shown`, as indexes into `tracks`): said each
/// frame, so it costs nothing while they stand.
pub fn in_view(tracks: &[Track], shown: &[usize]) {
    if mode() == Mode::Strict {
        return;
    }
    let rows: Vec<&Track> = shown.iter().filter_map(|&i| tracks.get(i)).filter(|t| !t.unloaded()).take(on_screen()).collect();
    if plan(|p| p.view(now_ms(), &rows)) {
        if mode() == Mode::Trickle {
            *crate::lock(&OPEN) = tracks.iter().take(300).cloned().collect();
        }
        wake();
    }
}

/// The song the pointer is on now, or none.
pub fn pointed_at(track: Option<&Track>) {
    if mode() != Mode::Strict && plan(|p| p.point(now_ms(), track)) {
        wake();
    }
}

fn wake() {
    start();
    READY.notify_all();
}

fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !cfg!(test) {
        ONCE.call_once(|| {
            crate::pool::spawn(work);
        });
    }
}

/// Whether anything may be asked for now: no song is getting ready to be heard, and
/// YouTube answers and isn't asked much already.
pub(crate) fn calm() -> bool {
    !crate::jobs::busy() && crate::net::up() && !youtube::refused() && youtube::pace() == youtube::Pace::Calm && !crate::resilience::down(crate::resilience::Provider::YouTube)
}

fn work() {
    loop {
        let next = {
            let mut guard = crate::lock(&PLAN);
            match guard.get_or_insert_with(Planner::default).next(now_ms(), mode(), &left) {
                Next::Wait(ms) => {
                    drop(READY.wait_timeout(guard, Duration::from_millis(ms)));
                    continue;
                }
                next => next,
            }
        };
        if !calm() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        match next {
            Next::Ready(lane, key) => {
                let Some(w) = plan(|p| p.wanted(&key).cloned()) else { continue };
                // (Here, or prepared already: nothing to ask.)
                let here = youtube::address::ready(&w.source);
                // (Not its turn yet: what is wanted most is looked at again when it is.)
                if !here && !a_turn() {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                let of = if lane == Lane::Rest { crate::limits::flight::Lane::Rest } else { crate::limits::flight::Lane::View };
                let done = here || take(lane, &key) && crate::limits::in_lane(of, || youtube::address::prepare(&w.source, &|| plan(|p| p.wanted(&key).is_some()) && mode() != Mode::Strict));
                // (Dropped for a song played, or no longer wanted: its turn may come again.)
                if done || plan(|p| p.wanted(&key).is_some()) && !crate::jobs::foreground_loading() {
                    plan(|p| p.note_tried(now_ms(), &key));
                }
            }
            Next::Trickle => {
                plan(|p| p.trickled = Some(now_ms()));
                let lately = crate::dig::history();
                let open = crate::lock(&OPEN).clone();
                if let Some(w) = trickle_next(lately.iter().chain(&open), &|w| !youtube::is_here(&w.source) && plan(|p| p.fresh(now_ms(), &w.key))) {
                    plan(|p| p.note_tried(now_ms(), &w.key));
                    if take(Lane::Trickle, &w.key) {
                        crate::trace(&format!("trickle: {}", youtube::words(&w.source)));
                        crate::limits::in_lane(crate::limits::flight::Lane::Trickle, || youtube::bring(w.source));
                    }
                }
            }
            Next::Wait(_) => {}
        }
    }
}

/// The trickle's next song: the first, in order, still missing.
fn trickle_next<'a>(mut songs: impl Iterator<Item = &'a Track>, missing: &dyn Fn(&Want) -> bool) -> Option<Want> {
    songs.find_map(|t| want_of(t).filter(missing))
}

#[cfg(test)]
mod hour;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The songs the hour has nothing left for, by key (see `take`).
    pub(crate) static SPENT_FOR: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// The songs counted whatever was left, by key (see `count`).
    pub(crate) static COUNTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    thread_local! {
        /// The way chosen, for what this test's own thread asks (the tests beside it
        /// keep theirs).
        pub(crate) static MODE_HERE: std::cell::Cell<Option<Mode>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn song(n: usize) -> Track {
        Track { uri: format!("youtube:pfirst{n:05}"), name: format!("Song {n}"), artists: "Someone".into(), duration_ms: 200_000, ..Default::default() }
    }

    fn key(n: usize) -> String {
        want_of(&song(n)).unwrap().key
    }

    const ALL_OPEN: &dyn Fn(Lane) -> bool = &|_| true;

    /// What gets ready as the clock goes to `until`, each song done as it is asked for.
    fn run(p: &mut Planner, mode: Mode, from: u64, until: u64) -> Vec<String> {
        let (mut now, mut got) = (from, Vec::new());
        while now < until {
            match p.next(now, mode, ALL_OPEN) {
                Next::Ready(_, key) => {
                    p.note_tried(now, &key);
                    got.push(key);
                    now += 10;
                }
                Next::Trickle => {
                    p.trickled = Some(now);
                    got.push("trickle".into());
                }
                Next::Wait(ms) => now += ms.max(1),
            }
        }
        got
    }

    /// However many are wanted at once, two are asked for, then one every six seconds.
    #[test]
    fn what_is_got_ready_is_asked_for_a_little_at_a_time() {
        let mut turns = Spacing::new();
        let asked: Vec<u64> = (0..60_000).step_by(100).filter(|now| turns.take(*now)).collect();
        assert_eq!(asked[..2], [0, 100], "the first two go together");
        assert!(asked[2..].windows(2).all(|w| w[1] - w[0] >= REFILL), "{asked:?}");
        assert!((9..=11).contains(&asked.len()), "{asked:?}");
        for start in 0..asked.len() {
            assert!(asked[start..].iter().take_while(|at| **at < asked[start] + 6_000).count() <= 2, "{asked:?}");
        }
        // Left alone a while, two are there again, and never more.
        assert!(turns.take(200_000) && turns.take(200_000) && !turns.take(200_000));
    }

    /// Scrolled through fast, 5,000 songs ask for nothing; stopping, the few then on
    /// screen are got ready, from the top, once.
    #[test]
    fn a_list_scrolled_through_asks_nothing_until_it_stands() {
        let songs: Vec<Track> = (0..5_000).map(song).collect();
        let mut p = Planner::default();
        let mut now = 1_000;
        for top in (0..4_990).step_by(3) {
            p.view(now, &songs[top..top + 5].iter().collect::<Vec<_>>());
            assert!(matches!(p.next(now + 15, Mode::Smart, ALL_OPEN), Next::Wait(_)), "asked while scrolling, at {top}");
            now += 16;
        }
        p.view(now, &songs[4_990..4_995].iter().collect::<Vec<_>>());
        assert_eq!(run(&mut p, Mode::Smart, now, now + 300_000), (4_990..4_995).map(key).collect::<Vec<_>>());
        // (The same rows said again each frame are no news, and start no wait anew.)
        assert!(!p.view(now + 5, &songs[4_990..4_995].iter().collect::<Vec<_>>()));
    }

    /// The pointer moved over many rows asks for nothing; resting 300 ms on one gets it
    /// ready ahead of those on screen; gone from it, it is no longer wanted.
    #[test]
    fn the_song_rested_on_goes_first_and_one_passed_over_never() {
        let songs: Vec<Track> = (0..40).map(song).collect();
        let mut p = Planner::default();
        p.view(0, &songs[..5].iter().collect::<Vec<_>>());
        for (n, t) in songs.iter().enumerate() {
            p.point(500 + n as u64 * 2, Some(t));
            assert!(matches!(p.next(500 + n as u64 * 2, Mode::Smart, ALL_OPEN), Next::Wait(_)));
        }
        let at = 500 + 39 * 2;
        assert!(!matches!(p.next(at + RESTS - 1, Mode::Smart, ALL_OPEN), Next::Ready(Lane::Rest, _)));
        assert_eq!(p.next(at + RESTS, Mode::Smart, ALL_OPEN), Next::Ready(Lane::Rest, key(39)));
        p.point(at + RESTS, None);
        assert!(p.wanted(&key(39)).is_none() && p.wanted(&key(0)).is_some());
        assert_eq!(p.next(at + RESTS, Mode::Smart, ALL_OPEN), Next::Ready(Lane::View, key(0)));
    }

    /// Strict Play-Only gets nothing ready; Trickle takes its songs minutes apart, after
    /// everything else.
    #[test]
    fn strict_asks_nothing_and_trickle_only_now_and_then() {
        let songs: Vec<Track> = (0..5).map(song).collect();
        let full = || {
            let mut p = Planner::default();
            p.view(0, &songs.iter().collect::<Vec<_>>());
            p.point(0, Some(&songs[4]));
            p
        };
        assert!(run(&mut full(), Mode::Strict, 0, 3_600_000).is_empty());
        assert!(!run(&mut full(), Mode::Smart, 0, 3_600_000).contains(&"trickle".to_owned()));
        let hour = run(&mut full(), Mode::Trickle, 0, 3_600_000);
        assert_eq!(hour[0], key(4), "the song pointed at goes first");
        let trickled = hour.iter().filter(|k| *k == "trickle").count() as u64;
        assert!((10..=3_600_000 / TRICKLE_GAP).contains(&trickled), "{trickled}");
    }

    /// Everything got ready by itself is a third of the hour's sixty at most, and what
    /// is worth less stops first. Full for a lane, the planner doesn't offer it.
    #[test]
    fn a_third_of_the_hour_at_most_and_the_song_pointed_at_goes_last() {
        static HOUR: crate::limits::Hourly = crate::limits::Hourly::new("background-lookups.json", AN_HOUR);
        let took = |lane| (0..100).filter(|_| take_from(&HOUR, lane)).count();
        assert_eq!(took(Lane::Trickle), 8);
        assert_eq!(took(Lane::View), 0);
        assert_eq!(took(Lane::Again), 0);
        assert_eq!(took(Lane::Rest), 12);
        assert_eq!(took(Lane::Rest), 0);
        assert!(AN_HOUR * 3 <= 60);
        let songs: Vec<Track> = (0..5).map(song).collect();
        let mut p = Planner::default();
        p.view(0, &songs.iter().collect::<Vec<_>>());
        p.point(0, Some(&songs[4]));
        assert!(matches!(p.next(10_000, Mode::Trickle, &|_| false), Next::Wait(_)));
    }

    /// What comes past background's twenty (Auto DJ and the queue's next) is counted,
    /// leaving less for the rest; what isn't the listener's stops at the hour's twenty.
    #[test]
    fn a_song_fetched_past_the_hour_is_counted() {
        static HOUR: crate::limits::Hourly = crate::limits::Hourly::keeping_later("background-lookups.json", AN_HOUR);
        assert!(take_from(&HOUR, Lane::Rest));
        for _ in 0..7 {
            count_in(&HOUR);
        }
        assert!(!take_from(&HOUR, Lane::Again) && !take_from(&HOUR, Lane::View) && take_from(&HOUR, Lane::Rest));
        while take_from(&HOUR, Lane::Rest) {}
        assert_eq!(HOUR.with(|hour, _| hour.count()), AN_HOUR);
        count_in(&HOUR);
        assert_eq!(HOUR.with(|hour, _| hour.count()), AN_HOUR, "the oldest makes room");
        assert!(!take_from(&HOUR, Lane::Rest));
    }

    /// The trickle goes by the songs given, in their order, passing over what is here.
    #[test]
    fn the_trickle_keeps_the_order_it_is_given() {
        let (lately, open): (Vec<Track>, Vec<Track>) = ((10..12).map(song).collect(), (0..3).map(song).collect());
        let mut here = vec![key(10)];
        let mut order = Vec::new();
        while let Some(w) = trickle_next(lately.iter().chain(&open), &|w| !here.contains(&w.key)) {
            here.push(w.key.clone());
            order.push(w.key);
        }
        assert_eq!(order, [11, 0, 1, 2].map(key));
    }

    /// Settings written before this, or by a version with other ways: the usual way,
    /// and everything else in the file as it was.
    #[test]
    fn a_way_not_known_is_the_usual_one_and_no_choice_is_lost() {
        let read = |json: &str| serde_json::from_str::<crate::config::Config>(json).unwrap();
        for old in [r#"{"kept_pages":["liked","playlist-own:1"]}"#, r#"{"kept_pages":["liked","playlist-own:1"],"fetching":"later"}"#, r#"{"kept_pages":["liked","playlist-own:1"],"fetching":7}"#] {
            let cfg = read(old);
            assert_eq!(cfg.fetching, Mode::Smart, "{old}");
            assert_eq!(cfg.kept_pages, ["liked", "playlist-own:1"], "downloads asked for were lost");
        }
        for mode in Mode::ALL {
            let written = serde_json::to_string(&crate::config::Config { fetching: mode, ..Default::default() }).unwrap();
            assert_eq!(read(&written).fetching, mode);
        }
    }

    /// Nothing fetches a library because it is there: whole songs are asked for only
    /// where the listener downloaded the page they are on.
    #[test]
    fn only_pages_downloaded_on_purpose_are_fetched_whole() {
        let main = include_str!("main.rs");
        let code = &main[..main.find("\nmod tests {").unwrap_or(main.len())];
        let calls: Vec<&str> = code.lines().filter(|l| l.contains(concat!("youtube::pre", "load("))).map(str::trim).collect();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert!(code.contains("if on && !on_spotify && kept_page(\"liked\") {"));
        assert!(!code.contains(concat!("saved.iter().filter_map(|t| youtube::source", "_for(t, true))")));
    }
}
