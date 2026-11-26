//! Keeping what the listener does over and over from getting them limited by YouTube.
//! Most of noobify asks YouTube little, however it's used; two things ask it a lot each
//! time and can be done again and again: scrolling a radio or the Dig on and on (each
//! further batch looks songs up), and asking For You for a different batch. Neither is
//! ever stopped. A long run of them is taken more slowly, said once in calm words:
//! a radio's batches between the spaced ones come from the catalogue, SoundCloud and
//! Last.fm at once (songs on this PC and the catalogue's are never held up), and a Dig
//! batch or a new For You batch waits a little.
//!
//! The numbers, in any ten minutes:
//! - `Endless` (a radio's or the Dig's further batches, all of them together): the
//!   first 8 as usual. 8 batches are 200 songs, ten hours of listening, so only
//!   scrolling far, fast, gets past them. After that, YouTube is asked for one batch a
//!   minute.
//! - `Refresh` (For You's different batch): the first 4 as usual, each about 12
//!   lookups. After that, one every 30 seconds.
//!
//! Ten minutes without going past them, and the note may be said again the next time.

use std::collections::VecDeque;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flow {
    /// A radio's or the Dig's further batch.
    Endless,
    /// For You's different batch.
    Refresh,
}

/// The ten minutes the counts are over.
const WINDOW: u64 = 600;

impl Flow {
    /// How many in `WINDOW` go as usual.
    fn free(self) -> usize {
        match self {
            Flow::Endless => 8,
            Flow::Refresh => 4,
        }
    }

    /// Past those, the seconds between two that ask YouTube.
    fn gap(self) -> u64 {
        match self {
            Flow::Endless => 60,
            Flow::Refresh => 30,
        }
    }

    fn note(self) -> &'static str {
        match self {
            Flow::Endless => "Taking it slower to keep YouTube from limiting you: YouTube's songs come a little further apart for now, the rest as usual",
            Flow::Refresh => "Taking it slower to keep YouTube from limiting you: a new batch takes a little longer for now",
        }
    }
}

/// One flow's run so far.
#[derive(Default)]
struct Run {
    /// When each was asked for (seconds), the last `WINDOW`'s.
    at: VecDeque<u64>,
    /// When YouTube was last asked for one (or is to be).
    last: u64,
    /// When one last came past the free ones.
    held: u64,
    /// The note was said this run.
    said: bool,
}

impl Run {
    /// One more asked for at `now`. Gives how long until YouTube may be asked for it
    /// (0: now), taking that turn when `wait` (it will be waited for) or when it is
    /// now; and the note, the first time in the run it is held at all.
    fn step(&mut self, flow: Flow, now: u64, wait: bool) -> (u64, Option<&'static str>) {
        while self.at.front().is_some_and(|&t| t + WINDOW <= now) {
            self.at.pop_front();
        }
        if self.held + WINDOW <= now {
            // A calm spell since the last one past the free ones: a new run.
            self.said = false;
        }
        self.at.push_back(now);
        if self.at.len() <= flow.free() {
            self.last = now;
            return (0, None);
        }
        self.held = now;
        let ready = (self.last + flow.gap()).max(now);
        let after = ready - now;
        if after == 0 || wait {
            self.last = ready;
        }
        let note = (!self.said).then(|| {
            self.said = true;
            flow.note()
        });
        (after, note)
    }
}

static RUNS: Mutex<[Option<Run>; 2]> = Mutex::new([None, None]);

fn step(flow: Flow, wait: bool) -> (u64, Option<&'static str>) {
    let mut runs = RUNS.lock().unwrap();
    runs[flow as usize].get_or_insert_with(Run::default).step(flow, crate::now_secs(), wait)
}

/// One more of `flow`, for what can do without YouTube when it must (a radio's batch):
/// whether it may ask YouTube now, and what to say, once.
pub fn may(flow: Flow) -> (bool, Option<&'static str>) {
    let (after, note) = step(flow, false);
    (after == 0, note)
}

/// One more of `flow`, for what needs YouTube (the Dig, For You): how long to wait
/// before asking it, and what to say, once.
pub fn wait(flow: Flow) -> (std::time::Duration, Option<&'static str>) {
    let (after, note) = step(flow, true);
    (std::time::Duration::from_secs(after), note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_run_of_batches_is_spaced_out_and_said_once() {
        let mut run = Run::default();
        // Every ten seconds, for twenty minutes.
        let steps: Vec<(u64, Option<&str>)> = (0..120).map(|i| run.step(Flow::Endless, 1_000 + i * 10, false)).collect();
        assert!(steps[..8].iter().all(|s| *s == (0, None)), "the first eight as usual: {:?}", &steps[..8]);
        // Then one a minute asks YouTube; the rest do without, at once.
        let asked: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| s.0 == 0).map(|(i, _)| i).collect();
        assert!(asked[8..].windows(2).all(|w| w[1] - w[0] == 6), "{asked:?}");
        assert!(steps[8].0 > 0);
        // Said once, at the first one held.
        let said: Vec<usize> = steps.iter().enumerate().filter(|(_, s)| s.1.is_some()).map(|(i, _)| i).collect();
        assert_eq!(said, [8]);
        assert!(steps[8].1.unwrap().starts_with("Taking it slower to keep YouTube from limiting you"));
        // After a calm spell, a new run: as usual again, and said again if it goes on.
        let later = 1_000 + 120 * 10 + WINDOW;
        let again: Vec<(u64, Option<&str>)> = (0..12).map(|i| run.step(Flow::Endless, later + i * 10, false)).collect();
        assert!(again[..8].iter().all(|s| *s == (0, None)));
        assert_eq!(again.iter().filter(|s| s.1.is_some()).count(), 1);
    }

    #[test]
    fn listening_through_batches_is_never_held() {
        // A batch every ten minutes or so (listening on): never held, never said.
        let mut run = Run::default();
        assert!((0..50).all(|i| run.step(Flow::Endless, i * 400, false) == (0, None)));
    }

    #[test]
    fn hammering_refresh_waits_its_turn() {
        let mut run = Run::default();
        // A click a second.
        let steps: Vec<(u64, Option<&str>)> = (0..10).map(|i| run.step(Flow::Refresh, 5_000 + i, true)).collect();
        assert!(steps[..4].iter().all(|s| *s == (0, None)));
        // Each waits for its own turn, 30 seconds after the one before.
        let ready: Vec<u64> = steps[4..].iter().enumerate().map(|(i, s)| 5_000 + 4 + i as u64 + s.0).collect();
        assert!(ready.windows(2).all(|w| w[1] - w[0] == 30), "{ready:?}");
        assert_eq!(steps.iter().filter(|s| s.1.is_some()).count(), 1, "said once");
        assert!(steps[4].1.is_some());
    }
}
