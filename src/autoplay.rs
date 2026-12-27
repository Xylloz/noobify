//! Autoplay's steady ten: songs like the one playing, picked by the player itself when
//! the queue runs out, so the music carries on.
//!
//! Next up shows about `SHOWN` of them all along, not ten that drain to nothing and
//! then ten more at once. A batch is asked for in the background (Spotify's station,
//! YouTube's mix or SoundCloud's related tracks, and the catalogue's neighbours: see
//! `dig::radio`), seeded on the song playing; what Next up has no room for waits here,
//! unseen, and each song started moves one more in. A new batch is asked for only once
//! these are all used up and Next up is short, so the services are asked no more often
//! than before for the songs played (one batch for every ten or more).
//!
//! Only a song starting asks (see `player::State::autoplay_start`): never the queue
//! being drawn, opened or scrolled. One ask at most is on its way at a time, and they
//! are at least `GAP_MS` apart however fast songs are skipped, unless nothing at all is
//! left to play (then the music would stop: it asks at once, as it always has). A batch
//! that brings nothing new makes the wait twice as long each time (`gap`), and the song
//! it was for is not asked about again meanwhile, even with nothing left to play.
//!
//! A batch that came back empty because the service could not be asked (it is
//! limiting noobify: its gate is shut) is not "nothing new": nothing was asked. It is
//! asked again once the gate opens, still `GAP_MS` after the last ask and one at a
//! time (see `retry`), and the wait doesn't grow for it. Else, with nothing queued,
//! the music stopped after that song for good.
//!
//! What waits here goes when the listener starts something else (a list, an album, a
//! song of their own picking: see `new_run`) or clears the queue, so the next songs
//! picked follow what plays now, and a batch still coming for what was playing before
//! is let go when it comes.
//!
//! This is the bookkeeping alone, with the clock given: `player::State` keeps the queue.

use crate::api::Track;
use std::collections::VecDeque;

/// How many of the songs picked Next up shows.
pub const SHOWN: usize = 10;
/// The least time between two batches asked for, while anything is left to play.
pub const GAP_MS: u64 = 120_000;
/// The longest that wait grows to, after batches in a row that brought nothing new.
const LONGEST_GAP_MS: u64 = 16 * 60_000;
/// How many of the songs played this session are never picked again.
const RECENT: usize = 200;

/// A batch asked for: songs to follow `seed`, for the run it was asked in.
#[derive(Clone)]
pub struct Ask {
    pub run: u64,
    pub seed: Track,
}

/// What to do about a batch that couldn't be asked (see `Picks::retry`).
pub enum Retry {
    /// Ask it now.
    Ask(Ask),
    /// Not yet: the gate is shut, another is on its way, or the last was too lately.
    Wait,
    /// Not wanted any more.
    Gone,
}

/// See the module's notes.
#[derive(Default)]
pub struct Picks {
    /// Songs picked that Next up has no room for yet, in the order they come.
    reserve: VecDeque<Track>,
    /// Counts the listener's new starts (see `new_run`): a batch asked for in an
    /// earlier one is let go.
    run: u64,
    /// A batch is on its way (one at most).
    asking: bool,
    /// A song started while it was on its way and would have asked: the song playing
    /// is asked about once it comes, if it was for an earlier run.
    waiting: bool,
    /// When the last batch was asked for (ms, by the clock given).
    last_ask: Option<u64>,
    /// Batches in a row that brought nothing new, and the song the last was for.
    empty: u32,
    empty_seed: Option<String>,
    /// A batch that couldn't be asked (the service's gate shut): asked again once it
    /// opens (see `retry`).
    gated: Option<Ask>,
    /// The songs started this session, newest last (`RECENT` of them), and the ones
    /// picked that the listener took out of the queue.
    recent: VecDeque<String>,
}

impl Picks {
    /// The songs waiting, unseen.
    pub fn reserved(&self) -> usize {
        self.reserve.len()
    }

    /// The songs waiting, by uri.
    pub fn waiting_uris(&self) -> impl Iterator<Item = &str> {
        self.reserve.iter().map(|t| t.uri.as_str())
    }

    #[cfg(test)]
    pub fn reserve(&self) -> impl Iterator<Item = &Track> {
        self.reserve.iter()
    }

    /// Whether a batch is on its way.
    #[cfg(test)]
    pub fn asking(&self) -> bool {
        self.asking
    }

    /// The listener started something else, or cleared the queue: the songs waiting go,
    /// and a batch on its way is for nothing. The wait between batches is the run's
    /// own: the new one asks for its first at once (nothing of the last run waits for
    /// it), and batches that brought nothing for the last run don't lengthen its waits.
    /// One on its way still keeps any other from being asked until it is back (see
    /// `answered`). A song of the last run that wanted a batch wants nothing now: only
    /// one of the new run's (`may_ask`) asks again once the one on its way is back.
    pub fn new_run(&mut self) {
        self.reserve.clear();
        self.run += 1;
        self.waiting = false;
        self.last_ask = None;
        (self.empty, self.empty_seed) = (0, None);
    }

    /// A song started (or was taken out of the queue by the listener): it isn't picked
    /// again this session.
    pub fn played(&mut self, uri: &str) {
        if self.recent.back().is_some_and(|u| u == uri) {
            return;
        }
        self.recent.retain(|u| u != uri);
        self.recent.push_back(uri.to_owned());
        while self.recent.len() > RECENT {
            self.recent.pop_front();
        }
    }

    fn heard(&self, uri: &str) -> bool {
        self.recent.iter().any(|u| u == uri)
    }

    /// The next song waiting that `ok` lets through and wasn't heard lately; the ones
    /// passed over go.
    pub fn take(&mut self, ok: impl Fn(&Track) -> bool) -> Option<Track> {
        while let Some(t) = self.reserve.pop_front() {
            if ok(&t) && !self.heard(&t.uri) {
                return Some(t);
            }
        }
        None
    }

    /// Smart shuffle's pick for a place (see `player::State::smart_fill`): of the songs
    /// waiting that `may` lets through here, the one `score` puts furthest ahead (the
    /// first of equals), among those `best` lets through too where there are any.
    /// Those `ok` doesn't let through, or heard lately, go for good; the others stay,
    /// in their order, for another place.
    pub fn take_best(&mut self, ok: impl Fn(&Track) -> bool, may: impl Fn(&Track) -> bool, best: impl Fn(&Track) -> bool, score: impl Fn(&Track) -> f32) -> Option<Track> {
        let recent = &self.recent;
        self.reserve.retain(|t| ok(t) && !recent.iter().any(|u| *u == t.uri));
        let pick = |only: bool| {
            let mut found: Option<(usize, f32)> = None;
            for (i, t) in self.reserve.iter().enumerate() {
                if !may(t) || (only && !best(t)) {
                    continue;
                }
                let s = score(t);
                if found.is_none_or(|(_, top)| s > top) {
                    found = Some((i, s));
                }
            }
            found.map(|(i, _)| i)
        };
        let i = pick(true).or_else(|| pick(false))?;
        self.reserve.remove(i)
    }

    /// Whether any track waiting in `reserve` (and not heard lately) satisfies `pred`.
    pub fn has_matching(&self, pred: impl Fn(&Track) -> bool) -> bool {
        self.reserve.iter().any(|t| !self.recent.iter().any(|u| *u == t.uri) && pred(t))
    }

    /// Songs picked that Next up made way with (the listener queued their own): they
    /// wait, first, for when the listener's songs run out.
    pub fn keep_first(&mut self, tracks: Vec<Track>) {
        for t in tracks.into_iter().rev() {
            if !self.reserve.iter().any(|r| r.uri == t.uri) {
                self.reserve.push_front(t);
            }
        }
    }

    /// The wait between batches: `GAP_MS`, twice as long for each batch in a row that
    /// brought nothing new.
    fn gap(&self) -> u64 {
        (GAP_MS << self.empty.min(4)).min(LONGEST_GAP_MS)
    }

    /// Whether a batch for `seed` may be asked for now (`now` in ms). `nothing_left`:
    /// no song at all is left to play after it.
    pub fn may_ask(&mut self, seed: &str, nothing_left: bool, now: u64) -> bool {
        if self.asking {
            self.waiting = true;
            return false;
        }
        // (One that couldn't be asked is asked again by `retry`, once it can be.)
        if self.gated.as_ref().is_some_and(|g| g.seed.uri == seed) {
            return false;
        }
        let Some(last) = self.last_ask else { return true };
        // With nothing left the music would stop: asked at once, as always, unless a
        // batch for this very song just brought nothing.
        if nothing_left && !(self.empty > 0 && self.empty_seed.as_deref() == Some(seed)) {
            return true;
        }
        now.saturating_sub(last) >= self.gap()
    }

    /// A batch for `seed` is asked for, at `now`.
    pub fn asked(&mut self, seed: Track, now: u64) -> Ask {
        (self.asking, self.waiting, self.last_ask) = (true, false, Some(now));
        // (A newer ask stands for one that couldn't be asked.)
        self.gated = None;
        Ask { run: self.run, seed }
    }

    /// The batch asked for came back empty because the service couldn't be asked (its
    /// gate shut): nothing was asked, so it isn't a batch with nothing new. It waits
    /// for `retry`. As `answered`: whether it is for the run now, and whether a song
    /// started meanwhile wanted a batch of its own.
    pub fn couldnt_ask(&mut self, ask: &Ask) -> (bool, bool) {
        self.asking = false;
        let waiting = std::mem::take(&mut self.waiting);
        if ask.run != self.run {
            return (false, waiting);
        }
        self.gated = Some(ask.clone());
        (true, waiting)
    }

    /// The batch that couldn't be asked, asked again: once `open` (the service's gate
    /// is open again), nothing else is on its way, and `GAP_MS` has gone since the last
    /// ask (`now` in ms).
    pub fn retry(&mut self, open: bool, now: u64) -> Retry {
        match &self.gated {
            None => Retry::Gone,
            Some(g) if g.run != self.run => {
                self.gated = None;
                Retry::Gone
            }
            Some(_) if !open || self.asking || self.last_ask.is_some_and(|last| now.saturating_sub(last) < GAP_MS) => Retry::Wait,
            Some(g) => {
                let seed = g.seed.clone();
                Retry::Ask(self.asked(seed, now))
            }
        }
    }

    /// Whether a batch that couldn't be asked waits to be asked again.
    pub fn held_back(&self) -> bool {
        self.gated.is_some()
    }

    /// Forgets a batch that couldn't be asked: it isn't wanted any more.
    pub fn let_go(&mut self) {
        self.gated = None;
    }

    /// The batch asked for came with `found`. The songs `ok` lets through, not heard
    /// lately and not already waiting, wait at the end. True when it is for the run
    /// now (else nothing is kept) and, second, whether a song started meanwhile wanted
    /// a batch of its own.
    pub fn answered(&mut self, ask: &Ask, found: Vec<Track>, ok: impl Fn(&Track) -> bool) -> (bool, bool) {
        self.asking = false;
        let waiting = std::mem::take(&mut self.waiting);
        if ask.run != self.run {
            return (false, waiting);
        }
        let mut kept = 0;
        for t in found {
            if t.uri != ask.seed.uri && ok(&t) && !self.heard(&t.uri) && !self.reserve.iter().any(|r| r.uri == t.uri) {
                self.reserve.push_back(Track { from: None, ..t });
                kept += 1;
            }
        }
        if kept == 0 {
            self.empty += 1;
            self.empty_seed = Some(ask.seed.uri.clone());
        } else {
            (self.empty, self.empty_seed) = (0, None);
        }
        (true, waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str) -> Track {
        Track { uri: uri.into(), ..Default::default() }
    }

    #[test]
    fn one_ask_at_a_time_and_two_minutes_apart_unless_nothing_is_left() {
        let mut p = Picks::default();
        assert!(p.may_ask("a", true, 0));
        let ask = p.asked(song("a"), 0);
        assert!(!p.may_ask("b", true, 1_000), "one on its way");
        p.answered(&ask, vec![song("x")], |_| true);
        assert!(!p.may_ask("b", false, 60_000));
        assert!(p.may_ask("b", true, 60_000), "nothing left: asked at once");
        assert!(p.may_ask("b", false, GAP_MS));
    }

    #[test]
    fn a_batch_with_nothing_new_doubles_the_wait_and_that_song_is_not_asked_again() {
        let mut p = Picks::default();
        let ask = p.asked(song("a"), 0);
        p.answered(&ask, vec![], |_| true);
        assert!(!p.may_ask("a", true, 1_000), "not the same song again, even with nothing left");
        assert!(p.may_ask("b", true, 1_000), "another song the listener started, with nothing left");
        assert!(!p.may_ask("a", false, GAP_MS));
        assert!(p.may_ask("a", false, 2 * GAP_MS));
        // Nothing new again (all heard): longer still, up to the longest.
        p.played("x");
        let ask = p.asked(song("a"), 2 * GAP_MS);
        p.answered(&ask, vec![song("x")], |_| true);
        assert!(!p.may_ask("a", false, 2 * GAP_MS + 4 * GAP_MS - 1));
        assert!(p.may_ask("a", false, 2 * GAP_MS + 4 * GAP_MS));
        for _ in 0..10 {
            let ask = p.asked(song("a"), 0);
            p.answered(&ask, vec![], |_| true);
        }
        assert_eq!(p.gap(), LONGEST_GAP_MS);
        // Something new: back to the shortest.
        let ask = p.asked(song("a"), 0);
        p.answered(&ask, vec![song("y")], |_| true);
        assert_eq!(p.gap(), GAP_MS);
    }

    /// A batch that came back empty because the gate was shut is no batch with nothing
    /// new: the wait doesn't grow, and it is asked again once the gate opens, no
    /// sooner than two minutes after the last ask and never while another is on its way.
    #[test]
    fn a_batch_that_couldnt_be_asked_is_asked_again_once_the_gate_opens() {
        let mut p = Picks::default();
        let ask = p.asked(song("a"), 0);
        assert_eq!(p.couldnt_ask(&ask), (true, false));
        assert_eq!((p.empty, p.gap()), (0, GAP_MS), "not counted as nothing new");
        // (Before, with nothing left, this song was never asked about again.)
        assert!(!p.may_ask("a", true, 1_000), "it waits for the gate instead");
        assert!(matches!(p.retry(false, 10 * GAP_MS), Retry::Wait), "gate shut");
        assert!(matches!(p.retry(true, GAP_MS - 1), Retry::Wait), "two minutes apart still");
        let Retry::Ask(again) = p.retry(true, GAP_MS) else { panic!("asked once open") };
        assert_eq!(again.seed.uri, "a");
        assert!(matches!(p.retry(true, 10 * GAP_MS), Retry::Gone), "one at a time, once");
        p.answered(&again, vec![song("x")], |_| true);
        assert_eq!(p.reserved(), 1);
        // Asked and nothing new: the backoff, as before.
        let ask = p.asked(song("b"), 3 * GAP_MS);
        p.answered(&ask, vec![], |_| true);
        assert_eq!(p.empty, 1);
        assert!(matches!(p.retry(true, 10 * GAP_MS), Retry::Gone));
        // The listener started something else meanwhile: let go.
        let ask = p.asked(song("c"), 20 * GAP_MS);
        p.couldnt_ask(&ask);
        p.new_run();
        assert!(matches!(p.retry(true, 30 * GAP_MS), Retry::Gone));
        assert!(!p.held_back());
    }

    #[test]
    fn a_batch_for_an_earlier_run_is_let_go() {
        let mut p = Picks::default();
        let ask = p.asked(song("a"), 0);
        p.new_run();
        assert!(!p.may_ask("b", true, 10));
        assert_eq!(p.answered(&ask, vec![song("x")], |_| true), (false, true), "let go, and the song since wants one");
        assert_eq!(p.reserved(), 0);
        assert!(!p.asking());
        assert_eq!(p.empty, 0, "not counted as a batch with nothing");
    }

    /// A list started within two minutes of an ask for what played before asks for its
    /// own first batch at once (the gap is the run's own); and a batch on its way, for
    /// either run, still keeps any other from being asked until it is back.
    #[test]
    fn a_new_run_asks_at_once_but_still_one_batch_at_a_time() {
        let mut p = Picks::default();
        let ask = p.asked(song("a"), 0);
        p.answered(&ask, vec![song("x")], |_| true);
        assert!(!p.may_ask("b", false, 10_000), "the same run: two minutes apart");
        p.new_run();
        assert!(p.may_ask("b", false, 10_000), "a new run: at once");
        let first = p.asked(song("b"), 10_000);
        assert!(!p.may_ask("c", false, 11_000), "one on its way");
        // Another list started while that one is on its way: still one at a time.
        p.new_run();
        assert!(!p.may_ask("c", false, 12_000), "one on its way, for the run before");
        assert_eq!(p.answered(&first, vec![song("y")], |_| true), (false, true));
        assert!(p.may_ask("c", false, 13_000), "back: the new run asks at once");
    }

    /// A song of the last run that wanted a batch while one was on its way doesn't
    /// carry into the new run: that batch, back, asks for nothing (a cleared queue
    /// stays cleared).
    #[test]
    fn a_song_of_the_last_run_waiting_is_forgotten_by_the_new_one() {
        let mut p = Picks::default();
        let ask = p.asked(song("a"), 0);
        assert!(!p.may_ask("b", false, 1_000), "one on its way: the song waits");
        p.new_run();
        assert_eq!(p.answered(&ask, vec![song("x")], |_| true), (false, false), "let go, and nothing wants one");
        assert!(!p.asking());
    }

    /// Within a run, after its first batch, asks stay `GAP_MS` apart, and a batch with
    /// nothing new still lengthens the wait; a new run starts from the shortest.
    #[test]
    fn within_a_run_asks_stay_apart_and_an_empty_batch_backs_off() {
        let mut p = Picks::default();
        p.new_run();
        let ask = p.asked(song("a"), 5_000);
        p.answered(&ask, vec![song("x")], |_| true);
        assert!(!p.may_ask("b", false, 5_000 + GAP_MS - 1));
        assert!(p.may_ask("b", false, 5_000 + GAP_MS));
        let ask = p.asked(song("b"), 5_000 + GAP_MS);
        p.answered(&ask, vec![], |_| true);
        assert!(!p.may_ask("c", false, 5_000 + 3 * GAP_MS - 1), "nothing new: twice the wait");
        assert!(p.may_ask("c", false, 5_000 + 3 * GAP_MS));
        assert!(!p.may_ask("b", true, 5_000 + GAP_MS + 1), "nor that song again with nothing left");
        p.new_run();
        assert_eq!(p.gap(), GAP_MS, "a new run: the shortest wait again");
    }

    #[test]
    fn nothing_heard_lately_turned_down_or_twice_is_kept() {
        let mut p = Picks::default();
        p.played("heard");
        let ask = p.asked(song("seed"), 0);
        p.answered(&ask, ["seed", "heard", "no", "a", "a", "b"].map(song).to_vec(), |t| t.uri != "no");
        assert_eq!(p.reserve().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        // Heard since it was kept: passed over when its turn comes.
        p.played("a");
        assert_eq!(p.take(|_| true).map(|t| t.uri), Some("b".into()));
        assert!(p.take(|_| true).is_none());
    }

    #[test]
    fn the_songs_heard_are_remembered_two_hundred_deep() {
        let mut p = Picks::default();
        for i in 0..RECENT + 5 {
            p.played(&format!("s{i}"));
        }
        assert!(!p.heard("s0"));
        assert!(p.heard("s5"));
        assert!(p.heard(&format!("s{}", RECENT + 4)));
    }
}
