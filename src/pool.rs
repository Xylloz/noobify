//! Threads kept for reuse. noobify does most of its waiting (the network, the disk,
//! a child process) on a thread of its own, hundreds of them an hour: a song's lyrics,
//! cover, facts and history, every search's three askings, the Dig's fan-outs. A new
//! thread for each is not free: with NVIDIA's OpenGL driver in the process, each thread
//! that comes and goes leaves about 70 KB of memory behind that is never given back (a
//! minimal eframe window does the same; without the driver nothing is left). Over a
//! long session that was hundreds of MB. So these run on threads that wait for the next
//! job instead of ending: as many as are ever busy at once, and no more.
//!
//! `spawn` and `scope` are `std::thread::spawn` and `std::thread::scope`, and are used
//! the same way: each job starts at once, on an idle thread or a new one, never queued
//! behind another. (A thread a job made its own, with a name or a thread-local of its
//! own, is still `std::thread`.)

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Waiting {
    jobs: VecDeque<Job>,
    /// Threads waiting for a job.
    idle: usize,
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting { jobs: VecDeque::new(), idle: 0 });
static READY: Condvar = Condvar::new();
/// Threads made so far, for the trace and the tests.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// How many idle threads are kept. More than this many idle at once (after a burst of
/// more jobs together than ever before) end, rather than be kept for good.
const KEEP: usize = 64;

fn lock() -> std::sync::MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts `job` at once: on a thread waiting for one, else on a new thread.
fn run(job: Job) {
    let mut w = lock();
    w.jobs.push_back(job);
    if w.jobs.len() <= w.idle {
        READY.notify_one();
        return;
    }
    drop(w);
    MADE.fetch_add(1, Ordering::Relaxed);
    #[cfg(test)]
    MADE_HERE.with(|n| n.set(n.get() + 1));
    std::thread::Builder::new().name("noobify-pool".into()).spawn(work).expect("failed to spawn thread");
}

fn work() {
    loop {
        let job = {
            let mut w = lock();
            loop {
                if let Some(job) = w.jobs.pop_front() {
                    break job;
                }
                if w.idle >= KEEP {
                    return;
                }
                w.idle += 1;
                w = READY.wait(w).unwrap_or_else(|e| e.into_inner());
                w.idle -= 1;
            }
        };
        // (A job's panic is its own, told to whoever joins it; the thread goes on.)
        job();
    }
}

/// Threads made so far.
pub fn made() -> usize {
    MADE.load(Ordering::Relaxed)
}

#[cfg(test)]
thread_local! {
    /// Threads made for the jobs this thread started: what a test counts, as the
    /// tests running beside it start jobs of their own on the same pool.
    static MADE_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Threads made so far for jobs this thread started (see `MADE_HERE`).
#[cfg(test)]
pub fn made_here() -> usize {
    MADE_HERE.with(|n| n.get())
}

/// What `spawn` returns: `join` waits for the job's answer, as a thread's does.
pub struct Handle<T>(mpsc::Receiver<std::thread::Result<T>>);

impl<T> Handle<T> {
    pub fn join(self) -> std::thread::Result<T> {
        self.0.recv().unwrap_or_else(|_| Err(Box::new("the job was lost")))
    }
}

/// `std::thread::spawn`, on a kept thread.
pub fn spawn<F, T>(f: F) -> Handle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = mpsc::sync_channel(1);
    // (What the work is for goes with it, see `limits::Tag`.)
    let tag = crate::limits::tag();
    run(Box::new(move || {
        let _ = tx.send(catch_unwind(AssertUnwindSafe(|| crate::limits::with_tag(tag, f))));
    }));
    Handle(rx)
}

struct Scoped {
    /// Jobs not finished yet, and the panics nobody joined.
    left: Mutex<(usize, usize)>,
    done: Condvar,
}

/// `std::thread::Scope`: jobs spawned in it may borrow what outlives the scope, and
/// have all finished when it ends.
pub struct Scope<'scope, 'env: 'scope> {
    data: Arc<Scoped>,
    _scope: PhantomData<&'scope mut &'scope ()>,
    _env: PhantomData<&'env mut &'env ()>,
}

/// What `Scope::spawn` returns.
pub struct ScopedHandle<'scope, T> {
    rx: mpsc::Receiver<std::thread::Result<T>>,
    data: Arc<Scoped>,
    _scope: PhantomData<&'scope ()>,
}

impl<T> ScopedHandle<'_, T> {
    pub fn join(self) -> std::thread::Result<T> {
        let got = self.rx.recv().unwrap_or_else(|_| Err(Box::new("the job was lost")));
        if got.is_err() {
            // A panic joined is the joiner's to deal with, not the scope's.
            self.data.left.lock().unwrap_or_else(|e| e.into_inner()).1 -= 1;
        }
        got
    }
}

impl<'scope> Scope<'scope, '_> {
    pub fn spawn<F, T>(&'scope self, f: F) -> ScopedHandle<'scope, T>
    where
        F: FnOnce() -> T + Send + 'scope,
        T: Send + 'scope,
    {
        let (tx, rx) = mpsc::sync_channel(1);
        self.data.left.lock().unwrap_or_else(|e| e.into_inner()).0 += 1;
        let data = self.data.clone();
        let tag = crate::limits::tag();
        let job: Box<dyn FnOnce() + Send + 'scope> = Box::new(move || {
            let got = catch_unwind(AssertUnwindSafe(|| crate::limits::with_tag(tag, f)));
            // A panic is counted before it can be joined: `join` takes it off again, and
            // counted after, a quick join took it off a count it wasn't on yet.
            if got.is_err() {
                data.left.lock().unwrap_or_else(|e| e.into_inner()).1 += 1;
            }
            let _ = tx.send(got);
            // (Everything of the scope's is let go of before the scope hears it's done.)
            drop(tx);
            let mut left = data.left.lock().unwrap_or_else(|e| e.into_inner());
            left.0 -= 1;
            data.done.notify_all();
        });
        // SAFETY: `scope` doesn't return (nor unwind) before every job spawned in it has
        // finished and let go of what it borrowed (`left` counts them), so nothing the
        // job borrows for 'scope is gone while it runs: what std's scoped threads rely on.
        let job: Job = unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + 'scope>, Job>(job) };
        run(job);
        ScopedHandle { rx, data: self.data.clone(), _scope: PhantomData }
    }
}

/// `std::thread::scope`, on kept threads.
pub fn scope<'env, F, T>(f: F) -> T
where
    F: for<'scope> FnOnce(&'scope Scope<'scope, 'env>) -> T,
{
    let scope = Scope { data: Arc::new(Scoped { left: Mutex::new((0, 0)), done: Condvar::new() }), _scope: PhantomData, _env: PhantomData };
    let got = catch_unwind(AssertUnwindSafe(|| f(&scope)));
    let mut left = scope.data.left.lock().unwrap_or_else(|e| e.into_inner());
    while left.0 > 0 {
        left = scope.data.done.wait(left).unwrap_or_else(|e| e.into_inner());
    }
    let unjoined = left.1;
    drop(left);
    match got {
        Err(panic) => resume_unwind(panic),
        Ok(_) if unjoined > 0 => panic!("a scoped thread panicked"),
        Ok(t) => t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Many short jobs one after another, as a session's lyrics, covers and searches
    /// come: they run on the threads kept, not a new thread each. (Only the threads made
    /// for this test's own jobs are counted: other tests use the pool meanwhile.)
    #[test]
    fn jobs_one_after_another_reuse_their_threads() {
        let before = made_here();
        for _ in 0..300 {
            spawn(|| ()).join().unwrap();
        }
        assert!(made_here() - before < 150, "{} threads made for 300 jobs in turn", made_here() - before);
    }

    /// Jobs at once each start at once, none waiting behind another.
    #[test]
    fn jobs_at_once_all_run_at_once() {
        let began = Instant::now();
        let handles: Vec<_> = (0..40).map(|_| spawn(|| std::thread::sleep(Duration::from_millis(300)))).collect();
        for h in handles {
            h.join().unwrap();
        }
        assert!(began.elapsed() < Duration::from_millis(2500), "took {:?}", began.elapsed());
    }

    #[test]
    fn a_panic_is_the_joiners_and_the_thread_goes_on() {
        let got = spawn(|| -> u32 { panic!("on purpose") }).join();
        assert!(got.is_err());
        assert_eq!(spawn(|| 7).join().unwrap(), 7);
    }

    /// A scope's jobs borrow what is around them, and have all finished when it ends,
    /// joined or not.
    #[test]
    fn a_scope_waits_for_its_jobs() {
        let words = vec!["a".to_owned(), "bb".to_owned(), "ccc".to_owned()];
        let finished = AtomicUsize::new(0);
        let lens = scope(|s| {
            let jobs: Vec<_> = words.iter().map(|w| s.spawn(|| w.len())).collect();
            for _ in 0..5 {
                s.spawn(|| {
                    std::thread::sleep(Duration::from_millis(100));
                    finished.fetch_add(1, Ordering::Relaxed);
                });
            }
            jobs.into_iter().map(|j| j.join().unwrap()).collect::<Vec<_>>()
        });
        assert_eq!(lens, vec![1, 2, 3]);
        assert_eq!(finished.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn a_scope_tells_of_a_panic_nobody_joined() {
        let caught = std::panic::catch_unwind(|| {
            scope(|s| {
                s.spawn(|| panic!("on purpose"));
            })
        });
        assert!(caught.is_err());
        // A joined one is the joiner's.
        let joined = scope(|s| s.spawn(|| -> u32 { panic!("on purpose") }).join().is_err());
        assert!(joined);
    }
}
