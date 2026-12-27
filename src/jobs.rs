//! What runs when. What the listener is waiting for (the song they clicked, the page
//! they opened) runs at once, on its own thread, and holds a `Waited` while it does.
//! Everything else is queued behind it:
//!
//! - `Pri::Soon`: what they are likely to want next (a page under the pointer, a
//!   search being typed, the next songs in the queue). Two at a time, each starting
//!   only once nothing is being waited for.
//! - `Pri::Idle`: what has no hurry (Home made again, For You, the next Dig, saved
//!   songs fetched into the bank). One at a time, and only once things have been
//!   quiet for a moment, so it never takes the network or the disk from something
//!   on screen, nor makes the window hitch.
//!
//! Songs fetched into the bank ahead of being played have a line of their own
//! (`fetch`): one song at a time, the queue's next songs (`Soon`) ahead of saved
//! songs (`Idle`), so a download never crowds another.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pri {
    Soon,
    Idle,
}

type Job = (Pri, Box<dyn FnOnce() + Send + 'static>);

/// Things being waited for right now.
static WAITED: AtomicUsize = AtomicUsize::new(0);
/// Of those, songs getting ready to be heard (see `song_waited`).
static SONGS_WAITED: AtomicUsize = AtomicUsize::new(0);
/// When the last of them finished.
static QUIET_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
/// How long things must have been quiet before work with no hurry starts.
const QUIET: Duration = Duration::from_millis(2500);
/// Nothing waits behind a wait longer than this (a page that takes very long to
/// load must not hold everything else back for good).
const PATIENCE: Duration = Duration::from_secs(15);

struct Queue {
    jobs: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

static SOON: Queue = Queue { jobs: Mutex::new(VecDeque::new()), ready: Condvar::new() };
static IDLE: Queue = Queue { jobs: Mutex::new(VecDeque::new()), ready: Condvar::new() };
static SONGS: Queue = Queue { jobs: Mutex::new(VecDeque::new()), ready: Condvar::new() };

fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        for _ in 0..2 {
            crate::pool::spawn(|| work(&SOON));
        }
        crate::pool::spawn(|| work(&IDLE));
        crate::pool::spawn(|| work(&SONGS));
    });
}

/// Fetches a song into the bank when its turn comes: one at a time, `Soon` ahead of
/// every `Idle` one waiting.
pub fn fetch(pri: Pri, job: impl FnOnce() + Send + 'static) {
    start();
    let mut jobs = SONGS.jobs.lock().unwrap();
    let at = if pri == Pri::Soon { jobs.iter().position(|(p, _)| *p == Pri::Idle).unwrap_or(jobs.len()) } else { jobs.len() };
    jobs.insert(at, (pri, Box::new(job)));
    SONGS.ready.notify_one();
}

/// Held while the listener waits for something; work queued behind it starts once
/// it is dropped.
pub struct Waited(bool, bool);

impl Waited {
    /// What was waited for is here (or will not come), before the guard goes.
    pub fn done(&mut self) {
        if std::mem::take(&mut self.0) {
            WAITED.fetch_sub(1, Ordering::Relaxed);
            if std::mem::take(&mut self.1) {
                SONGS_WAITED.fetch_sub(1, Ordering::Relaxed);
            }
            *QUIET_SINCE.lock().unwrap() = Some(Instant::now());
        }
    }
}

impl Drop for Waited {
    fn drop(&mut self) {
        self.done();
    }
}

/// The listener is waiting for something: until the guard goes, queued work holds back.
pub fn waited() -> Waited {
    WAITED.fetch_add(1, Ordering::Relaxed);
    Waited(true, false)
}

/// `waited`, for a song getting ready to be heard (YouTube's until its start is here,
/// Spotify's from its load until it plays or is refused): until the guard goes, work
/// behind it also holds back between its steps (see `foreground_loading`).
pub fn song_waited() -> Waited {
    SONGS_WAITED.fetch_add(1, Ordering::Relaxed);
    WAITED.fetch_add(1, Ordering::Relaxed);
    Waited(true, true)
}

/// Whether something is being waited for.
pub fn busy() -> bool {
    WAITED.load(Ordering::Relaxed) > 0
}

/// Tests that hold a song's wait (or say whether one is held) take turns: the count
/// is the whole process's.
#[cfg(test)]
pub(crate) static SONG_WAIT_TEST: Mutex<()> = Mutex::new(());

/// Whether a song is getting ready to be heard right now (see `song_waited`): work in
/// the background (the library's songs looked up, downloads into the bank) waits
/// between its steps, and starts no new download, while one is.
pub fn foreground_loading() -> bool {
    SONGS_WAITED.load(Ordering::Relaxed) > 0
}

/// How many downloads in the background (not the song being played) run at once.
pub const BACKGROUND_DOWNLOADS: usize = 2;
/// Background downloads running now (see `background_slot`).
static BACKGROUND_RUNNING: Mutex<usize> = Mutex::new(0);
static BACKGROUND_FREED: Condvar = Condvar::new();
/// The most background downloads seen running at once while a song was getting ready.
static BACKGROUND_PEAK_WHILE_LOADING: AtomicUsize = AtomicUsize::new(0);

/// A background download's place among the few allowed at once; given back as it goes.
pub struct Slot(());

impl Drop for Slot {
    fn drop(&mut self) {
        let mut running = BACKGROUND_RUNNING.lock().unwrap();
        *running = running.saturating_sub(1);
        BACKGROUND_FREED.notify_all();
    }
}

/// A place for a background download to start: once no song is getting ready to be
/// heard and fewer than `BACKGROUND_DOWNLOADS` run. `None` once `skip` says it no
/// longer needs one (it was let go of, or the song is now the one being played, which
/// never waits here), or after `most` (a song left loading must not hold everything
/// back for good: it is given up on at the player's limit anyway).
pub fn background_slot(skip: &dyn Fn() -> bool, most: Duration) -> Option<Slot> {
    let began = Instant::now();
    let mut running = BACKGROUND_RUNNING.lock().unwrap();
    loop {
        if skip() {
            return None;
        }
        let over = began.elapsed() >= most;
        if (!foreground_loading() || over) && *running < BACKGROUND_DOWNLOADS {
            *running += 1;
            if foreground_loading() {
                BACKGROUND_PEAK_WHILE_LOADING.fetch_max(*running, Ordering::Relaxed);
            }
            return Some(Slot(()));
        }
        // (Full: waits for one to finish, which each download's stall guard bounds.)
        running = BACKGROUND_FREED.wait_timeout(running, Duration::from_millis(100)).unwrap().0;
    }
}

/// How many background downloads run now, and the most seen at once while a song was
/// getting ready (for the e2e stress test and its asserts).
#[cfg(feature = "e2e")]
pub fn background_counts() -> (usize, usize) {
    (*BACKGROUND_RUNNING.lock().unwrap(), BACKGROUND_PEAK_WHILE_LOADING.load(Ordering::Relaxed))
}

/// Runs `job` when its turn comes (see the module's notes).
pub fn later(pri: Pri, job: impl FnOnce() + Send + 'static) {
    drop(queued(pri, job));
}

/// A queued job that can be told not to wait its turn after all.
pub struct Ticket(std::sync::Arc<Mutex<Option<Box<dyn FnOnce() + Send + 'static>>>>);

impl Ticket {
    /// The listener now waits for it: it starts at once, unless it already has.
    pub fn now(&self) {
        if let Some(job) = self.0.lock().unwrap().take() {
            crate::pool::spawn(job);
        }
    }
}

/// `later`, with a ticket for hurrying it.
pub fn queued(pri: Pri, job: impl FnOnce() + Send + 'static) -> Ticket {
    start();
    // (What the work is for goes with it, see `limits::Tag`.)
    let tag = crate::limits::tag();
    let job = move || crate::limits::with_tag(tag, job);
    let cell: std::sync::Arc<Mutex<Option<Box<dyn FnOnce() + Send + 'static>>>> = std::sync::Arc::new(Mutex::new(Some(Box::new(job))));
    let mine = cell.clone();
    let queue = if pri == Pri::Soon { &SOON } else { &IDLE };
    queue.jobs.lock().unwrap().push_back((
        pri,
        Box::new(move || {
            let job = mine.lock().unwrap().take();
            if let Some(job) = job {
                job();
            }
        }),
    ));
    queue.ready.notify_one();
    Ticket(cell)
}

/// Waits until work of this kind may start.
pub fn wait_turn(pri: Pri) {
    let began = Instant::now();
    loop {
        let quiet = match pri {
            Pri::Soon => !busy(),
            Pri::Idle => !busy() && QUIET_SINCE.lock().unwrap().is_none_or(|at| at.elapsed() >= QUIET),
        };
        if quiet || began.elapsed() > PATIENCE {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn work(queue: &'static Queue) {
    loop {
        let (pri, job) = {
            let mut jobs = queue.jobs.lock().unwrap();
            loop {
                if let Some(job) = jobs.pop_front() {
                    break job;
                }
                jobs = queue.ready.wait(jobs).unwrap();
            }
        };
        wait_turn(pri);
        // A job that panics takes only itself down, not the queue.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    /// While a song gets ready to be heard, a background download starts no yt-dlp
    /// (until `most`, the player's limit); and never more than `BACKGROUND_DOWNLOADS`
    /// run at once. One no longer needing its place (let go of, or now the song played)
    /// stops waiting at once.
    #[test]
    fn background_downloads_hold_back_for_the_song_and_run_a_few_at_a_time() {
        let _turn = SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let song = song_waited();
        assert!(foreground_loading());
        let began = Instant::now();
        let slot = background_slot(&|| false, Duration::from_millis(300));
        assert!(slot.is_some() && began.elapsed() >= Duration::from_millis(300), "started while the song was getting ready ({:?})", began.elapsed());
        let began = Instant::now();
        assert!(background_slot(&|| true, Duration::from_secs(30)).is_none() && began.elapsed() < Duration::from_secs(1));
        drop(song);
        let second = background_slot(&|| false, Duration::from_secs(30));
        assert!(second.is_some());
        // Two running: the third waits for one of them to finish.
        let freed = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(slot);
        });
        let began = Instant::now();
        let third = background_slot(&|| false, Duration::from_millis(50));
        assert!(third.is_some() && began.elapsed() >= Duration::from_millis(400), "a third ran beside two ({:?})", began.elapsed());
        freed.join().unwrap();
        drop((second, third));
    }

    #[test]
    fn queued_work_waits_for_what_is_waited_for() {
        let mut wait = waited();
        let ran = Arc::new(AtomicBool::new(false));
        let flag = ran.clone();
        later(Pri::Soon, move || flag.store(true, Ordering::Relaxed));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!ran.load(Ordering::Relaxed), "ran while something was waited for");
        wait.done();
        let began = Instant::now();
        while !ran.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ran.load(Ordering::Relaxed), "did not run once nothing was waited for");
    }
}
