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
    /// The songs started this session, newest last (`RECENT` of them), and the ones
    /// picked that the listener took out of the queue.
    recent: VecDeque<String>,
}

impl Picks {
    /// The songs waiting, unseen.
    pub fn reserved(&self) -> usize {
        self.reserve.len()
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
    /// and a batch on its way is for nothing.
    pub fn new_run(&mut self) {
        self.reserve.clear();
        self.run += 1;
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
        Ask { run: self.run, seed }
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
