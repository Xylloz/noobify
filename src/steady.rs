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

// ---- Songs downloaded in the background.
//
// A downloaded playlist or Liked Songs brings its songs in by itself, for hours: each
// asks YouTube about five times (a search on YouTube and one on YouTube Music to match
// it, then yt-dlp's look at the video and its player before the audio itself), more
// when the quick way fails. So they come one at a time, a steady `DOWNLOAD_GAP` apart,
// and no more than `DOWNLOADS_PER_HOUR` in any hour, whatever else is going on: a
// 500-song list in about half a day, never a burst. The songs the listener plays are
// not counted here and never wait for these.

/// Seconds between two songs downloaded in the background.
pub const DOWNLOAD_GAP: u64 = 90;
/// Songs downloaded in the background in any hour, at most.
pub const DOWNLOADS_PER_HOUR: usize = 40;
const HOUR: u64 = 3600;

/// Given when the background downloads of the last while began (unix seconds, oldest
/// first), how long until the next may begin at `now` (0: now), and whether it is the
/// hour's cap that holds it (said as such), not just the gap between two.
pub fn download_wait(begun: &VecDeque<u64>, now: u64) -> (u64, bool) {
    let recent: Vec<u64> = begun.iter().copied().filter(|&t| t + HOUR > now).collect();
    let gap = recent.last().map_or(0, |&last| (last + DOWNLOAD_GAP).saturating_sub(now));
    if recent.len() >= DOWNLOADS_PER_HOUR {
        let freed = recent[recent.len() - DOWNLOADS_PER_HOUR] + HOUR;
        return (freed.saturating_sub(now).max(gap), true);
    }
    (gap, false)
}

/// How long `songs` background downloads take at the pace above, in seconds: when the
/// last of them begins, each let go as soon as `download_wait` allows (what it takes to
/// come, seconds, is left out). Worked out by that very rule, so it can't drift from it.
pub fn download_time(songs: usize) -> u64 {
    let (mut begun, mut now) = (VecDeque::new(), 0);
    for i in 0..songs {
        if i > 0 {
            now += download_wait(&begun, now).0;
        }
        begun.push_back(now);
        while begun.front().is_some_and(|&t| t + HOUR <= now) {
            begun.pop_front();
        }
    }
    now
}

/// `download_time` in words, rounded as anyone would say it: "about 10 hours for 389
/// songs".
pub fn download_estimate(songs: usize) -> String {
    let secs = download_time(songs);
    let minutes = secs.div_ceil(60);
    let hours = (secs + HOUR / 2) / HOUR;
    let long = match minutes {
        0..=1 => "a minute".to_owned(),
        2..=10 => format!("{minutes} min"),
        // (To the nearest five minutes, up to an hour and a half.)
        11..=89 => format!("{} min", (minutes + 2) / 5 * 5),
        _ if hours < 48 => format!("{hours} hours"),
        _ => format!("{} days", (secs + 12 * HOUR) / (24 * HOUR)),
    };
    let what = if songs == 1 { "song" } else { "songs" };
    format!("about {long} for {songs} {what}")
}

/// When the background downloads of the last hour began, kept in the profile so a
/// restart doesn't give a fresh hour's worth (see `limits::Hourly`).
static BEGUN: crate::limits::Hourly = crate::limits::Hourly::new("youtube-downloads.json", DOWNLOADS_PER_HOUR);

/// How long until the next background download may begin, and whether the hour's cap
/// holds it (see `download_wait`).
pub fn download_turn() -> (u64, bool) {
    BEGUN.with(|begun, now| download_wait(&begun.times, now))
}

/// A background download that asks YouTube begins now.
pub fn download_begun() {
    BEGUN.with(|begun, now| begun.add(now));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloads going on for hours: one at a time, a steady gap apart, never more
    /// than the hour's number, and a list asked for after a quiet spell begins at once.
    #[test]
    fn background_downloads_come_steadily_and_never_past_the_hours_number() {
        let mut begun = VecDeque::new();
        let mut now = 10_000;
        assert_eq!(download_wait(&begun, now), (0, false), "the first at once");
        // As fast as they are let go, for five hours.
        let mut per_hour = std::collections::HashMap::new();
        for _ in 0..200 {
            let (wait, _) = download_wait(&begun, now);
            now += wait;
            assert_eq!(download_wait(&begun, now).0, 0);
            if let Some(&last) = begun.back() {
                assert!(now - last >= DOWNLOAD_GAP, "{} s apart", now - last);
            }
            begun.push_back(now);
            *per_hour.entry((now - 10_000) / HOUR).or_insert(0) += 1;
            // (Each takes a little while to come.)
            now += 7;
        }
        let window = |from: u64| begun.iter().filter(|&&t| t >= from && t < from + HOUR).count();
        assert!(begun.iter().all(|&t| window(t) <= DOWNLOADS_PER_HOUR), "{per_hour:?}");
        // The hour's number holding them back is said; the gap alone is not.
        let full: VecDeque<u64> = (0..DOWNLOADS_PER_HOUR as u64).map(|i| 50_000 + i * 10).collect();
        let (wait, capped) = download_wait(&full, 50_000 + 400);
        assert!(capped && wait == HOUR - 400, "{wait}");
        assert_eq!(download_wait(&VecDeque::from([60_000]), 60_030), (DOWNLOAD_GAP - 30, false));
        // A quiet hour later, the next goes at once.
        assert_eq!(download_wait(&full, 50_000 + 2 * HOUR), (0, false));
    }

    /// What a download is said to take comes from the pace itself: 40 an hour, 90 s
    /// apart, a 389-song library in about 10 hours (not "a few hours").
    #[test]
    fn a_downloads_time_is_told_from_the_pace() {
        assert_eq!(download_time(0), 0);
        assert_eq!(download_time(1), 0);
        assert_eq!(download_time(2), DOWNLOAD_GAP);
        let per_hour = DOWNLOADS_PER_HOUR.min((HOUR / DOWNLOAD_GAP) as usize) as u64;
        // Never faster than the hour's number allows.
        assert!(download_time(389) >= 388 * HOUR / per_hour, "{}", download_time(389));
        assert_eq!(download_estimate(389), "about 10 hours for 389 songs");
        assert_eq!(download_estimate(1), "about a minute for 1 song");
        assert_eq!(download_estimate(5), "about 6 min for 5 songs");
        assert_eq!(download_estimate(50), "about 75 min for 50 songs");
        assert_eq!(download_estimate(500), "about 12 hours for 500 songs");
        assert_eq!(download_estimate(5000), "about 5 days for 5000 songs");
    }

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
