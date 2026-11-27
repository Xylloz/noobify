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
pub struct Waited(bool);

impl Waited {
    /// What was waited for is here (or will not come), before the guard goes.
    pub fn done(&mut self) {
        if std::mem::take(&mut self.0) {
            WAITED.fetch_sub(1, Ordering::Relaxed);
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
    Waited(true)
}

/// Whether something is being waited for.
pub fn busy() -> bool {
    WAITED.load(Ordering::Relaxed) > 0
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
