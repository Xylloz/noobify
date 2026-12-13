//! Playing on when a service stops answering.
//!
//! A song that can't be played says whose doing it was (`Failure`): the song's own
//! (gone, private, blocked here), the service's (it timed out, sent nothing, broke off
//! partway), this PC's, or nobody's (offline, or held back and never asked). Only the
//! service's own faults are held against the service.
//!
//! Each service a song's audio is asked of has a breaker. Closed, it is asked as
//! usual. `TRIP` songs in a row failing by the service's doing open it: from then on
//! no song that comes up by itself is asked of it, and the queue goes on with what
//! plays without it. After a wait (`BACKOFF_MS`, a little longer or shorter each time
//! so that many noobifys don't all come back at once) one song is let through as a
//! trial: played, the breaker closes; failed, it opens again for the next, longer
//! wait. A trial always ends (see `TRIAL_MOST_MS`, `Board::release`), and has one
//! holder: the token it was let through with. Only that token ends it; what an older
//! trial says late changes nothing of the one out now. Between two trials there is
//! always `TRIAL_FLOOR_MS`, however the first ended.
//!
//! The waits are counted on a clock that never goes back (`now_ms`): it may stand
//! still while the PC sleeps, which makes a wait longer, never a trial due twice.
//!
//! A song that failed for good is kept out of what plays by itself for the rest of the
//! session (`Board::quarantined`): shuffle, autoplay, radio and Repeat never go back
//! into it. The listener pressing it may always try it; playing, it is let out again.
//!
//! Who writes what: only the player (`player::Engine`) tells the board of songs played
//! and failed, and only it takes and gives back a trial. Everything else only reads.
//! The limits a service sets itself ("Too Many Requests", the bot check) stay with
//! `limits`: a breaker neither counts them nor asks through them.

use std::collections::VecDeque;

/// A service a song's audio is asked of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    YouTube,
    SoundCloud,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::YouTube => "YouTube",
            Provider::SoundCloud => "SoundCloud",
        }
    }

    fn slot(self) -> usize {
        self as usize
    }
}

/// Whose doing it was that a song couldn't be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The song's, whenever asked: taken down, private, blocked here, locked.
    Gone,
    /// The service's, for now: no answer in time, nothing sent, cut off partway.
    Passing,
    /// The service limits noobify (see `limits`): its own hold answers for that.
    Refused,
    /// This PC is offline, as `net` says.
    Offline,
    /// Never asked: its service's breaker is open.
    Held,
    /// This PC's: a file that isn't there or can't be read, no speakers.
    Own,
}

/// Why a song couldn't be played, as far as playing on goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The service asked, if one was.
    pub provider: Option<Provider>,
    pub fault: Fault,
}

impl Failure {
    pub const OWN: Failure = Failure { provider: None, fault: Fault::Own };

    pub fn of(provider: Provider, fault: Fault) -> Failure {
        Failure { provider: Some(provider), fault }
    }
}

/// How many different songs in a row, failing by the service's doing, open its breaker.
pub const TRIP: usize = 3;
/// How long an open breaker waits before its trial, longer for each trial that fails.
pub const BACKOFF_MS: [u64; 6] = [30_000, 60_000, 120_000, 300_000, 600_000, 900_000];
/// The longest a trial may be out before it is taken as never having ended (its song
/// skipped past with nothing said, its window closed): due again.
pub const TRIAL_MOST_MS: u64 = 90_000;
/// The least between two trials of a service, however the first ended: given back (its
/// song skipped past, gone for good, its window closed) or never heard of again. A
/// trial of YouTube takes one of the hour's checks, so one given back is never due
/// again at once. The shortest of the waits: a trial that said nothing of the service
/// is tried again as soon as one that failed for the first time.
pub const TRIAL_FLOOR_MS: u64 = BACKOFF_MS[0];
/// How long a song the listener started, and that failed, counts as failing "a second
/// time" when it fails again (see `player::Engine::song_failed`). Ten minutes: time
/// enough to read why and press Retry, and less than the longest wait of a breaker
/// (fifteen), so a song tried again after its service has had every chance to come
/// back starts as a first try, staying with Retry, not as one to move on from.
pub const SECOND_FAILURE_WITHIN_MS: u64 = 600_000;
/// How many songs coming up by themselves may fail in a row, none of a service's
/// playing between, before the service is left alone as an open breaker is: a long
/// list of dead songs is never asked for one after another to its end.
pub const RUNAWAY: u32 = 8;
/// How many songs are kept out at most; the oldest is let out for a new one.
pub const QUARANTINE_MOST: usize = 512;
const SUSPECTS_MOST: usize = 256;
/// How many songs passed over wait for their service to answer again, at most.
pub const OWED_MOST: usize = 64;

/// What is said of a song the listener started that failed a second time, the service
/// not answering: the next song is on its way.
pub const MOVING_ON: &str = "Not responding right now \u{2014} moving to next song";
/// The same, with no next song to move to.
pub const NOT_RESPONDING: &str = "Not responding right now";
/// How long that is said before the next song starts: a press meanwhile wins.
#[cfg(not(test))]
pub const BEAT: std::time::Duration = std::time::Duration::from_secs(3);
#[cfg(test)]
pub const BEAT: std::time::Duration = std::time::Duration::from_millis(40);

/// What is said, quietly, while songs on this PC play in place of the queue's. Of the
/// services, never of the internet: that is `net`'s to say, and only when it says so.
pub fn bridge_words() -> &'static str {
    match (down(Provider::YouTube), down(Provider::SoundCloud)) {
        (true, false) => concat!("YouTube isn't responding \u{2014} playing songs on ", crate::os::this_pc!(), " until it answers"),
        (false, true) => concat!("SoundCloud isn't responding \u{2014} playing songs on ", crate::os::this_pc!(), " until it answers"),
        _ => concat!("YouTube and SoundCloud aren't responding \u{2014} playing songs on ", crate::os::this_pc!(), " until they answer"),
    }
}

/// What is said of the queue waiting for its services, with nothing on this PC to play.
pub fn parked_words() -> &'static str {
    "Not responding right now. It is tried again by itself, and the music goes on once it answers"
}

/// What is said of a song not asked for because its service's breaker is open.
pub fn held_words(provider: Provider) -> String {
    format!("{} isn't responding right now", provider.name())
}

/// The wait of `step`, by `jitter` (0 to 1): a fifth shorter to a fifth longer.
fn wait(step: usize, jitter: f64) -> u64 {
    let base = BACKOFF_MS[step.min(BACKOFF_MS.len() - 1)];
    (base as f64 * (0.8 + 0.4 * jitter.clamp(0.0, 1.0))) as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Closed,
    /// Until when, and the wait it was opened for (a clock set back never makes it
    /// longer than that).
    Open { until: u64, wait: u64 },
    /// One song is out as the trial, since when, and the token it was let through
    /// with: its holder's alone to end.
    Trial { since: u64, token: u64 },
}

/// Whether a song may be asked of its service now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admit {
    Yes,
    /// As the breaker's one trial, with its token: to be told of (`Board::played`,
    /// `Board::failed`, `Board::answered`) or given back (`Board::release`) with it.
    Trial(u64),
    No,
}

#[derive(Debug)]
struct Breaker {
    gate: Gate,
    /// The songs that failed in a row by the service's doing, each once.
    faults: Vec<String>,
    /// Which of `BACKOFF_MS` the next opening waits.
    step: usize,
    /// How many songs it has played this session.
    played: u64,
    /// How many trials it has let through: the next one's token.
    trials: u64,
    /// Opened for a long run of songs failing one after another (see `RUNAWAY`), not
    /// for the service failing: until a song of its plays, a trial whose song is gone
    /// too is one more of that run, and waits longer.
    tripped: bool,
}

impl Breaker {
    const fn new() -> Self {
        Breaker { gate: Gate::Closed, faults: Vec::new(), step: 0, played: 0, trials: 0, tripped: false }
    }

    fn open(&mut self, now: u64, jitter: f64) {
        let wait = wait(self.step, jitter);
        self.gate = Gate::Open { until: now + wait, wait };
        self.step = (self.step + 1).min(BACKOFF_MS.len() - 1);
        self.faults.clear();
    }

    /// The clock looked at again: set back (or the PC woken a day on), no wait is longer
    /// than the one it was opened for, and a trial out too long is due again.
    fn settle(&mut self, now: u64) {
        match self.gate {
            Gate::Open { until, wait } if until > now + wait => self.gate = Gate::Open { until: now + wait, wait },
            Gate::Trial { since, .. } if now < since || now - since >= TRIAL_MOST_MS => self.gate = Gate::Open { until: now + TRIAL_FLOOR_MS, wait: TRIAL_FLOOR_MS },
            _ => {}
        }
    }

    /// Whether `trial` is the token of the trial out now.
    fn holds(&self, trial: Option<u64>) -> bool {
        matches!(self.gate, Gate::Trial { token, .. } if trial == Some(token))
    }

    fn down(&mut self, now: u64) -> bool {
        self.settle(now);
        match self.gate {
            Gate::Closed => false,
            Gate::Open { until, .. } => now < until,
            Gate::Trial { .. } => true,
        }
    }

    /// Whether its trial is due: open, the wait over, none out.
    fn due(&mut self, now: u64) -> bool {
        self.settle(now);
        matches!(self.gate, Gate::Open { until, .. } if now >= until)
    }

    fn admit(&mut self, now: u64, jitter: f64, budget: &mut dyn FnMut() -> bool) -> Admit {
        self.settle(now);
        match self.gate {
            Gate::Closed => Admit::Yes,
            Gate::Trial { .. } => Admit::No,
            Gate::Open { until, .. } if now < until => Admit::No,
            Gate::Open { .. } => {
                if budget() {
                    self.trials += 1;
                    self.gate = Gate::Trial { since: now, token: self.trials };
                    Admit::Trial(self.trials)
                } else {
                    // Nothing left to spend on a trial: it waits again, no longer each time.
                    let wait = wait(self.step.saturating_sub(1), jitter);
                    self.gate = Gate::Open { until: now + wait, wait };
                    Admit::No
                }
            }
        }
    }

    /// A song failed by the service's doing; whether that opened the breaker. (`trial`:
    /// the token it was let through with, if as a trial. One that is not the trial
    /// out now, an older one heard of late, changes nothing.)
    fn fault(&mut self, uri: &str, trial: Option<u64>, now: u64, jitter: f64) -> bool {
        self.settle(now);
        if trial.is_some() && !self.holds(trial) {
            return false;
        }
        match self.gate {
            Gate::Closed => {
                if !self.faults.iter().any(|u| u == uri) {
                    self.faults.push(uri.to_owned());
                }
                if self.faults.len() >= TRIP {
                    self.open(now, jitter);
                    return true;
                }
                false
            }
            Gate::Trial { .. } if self.holds(trial) => {
                self.open(now, jitter);
                true
            }
            _ => false,
        }
    }

    /// Left alone from now, whatever it was (see `RUNAWAY`).
    fn trip(&mut self, trial: Option<u64>, now: u64, jitter: f64) -> bool {
        self.settle(now);
        if trial.is_some() && !self.holds(trial) {
            return false;
        }
        match self.gate {
            Gate::Closed => {
                self.open(now, jitter);
                self.tripped = true;
                true
            }
            Gate::Trial { .. } if self.holds(trial) => {
                self.open(now, jitter);
                self.tripped = true;
                true
            }
            _ => false,
        }
    }

    /// The trial `token` is given back, counting neither way: the next is due after
    /// `TRIAL_FLOOR_MS`, at the same step. Any other token's: nothing.
    fn release(&mut self, token: u64, now: u64) {
        if self.holds(Some(token)) {
            self.gate = Gate::Open { until: now + TRIAL_FLOOR_MS, wait: TRIAL_FLOOR_MS };
        }
    }

    /// The trial `token` is still under way, says its holder: counted as out from
    /// `now` (see `TRIAL_MOST_MS`). Any other token's: nothing, so a trial that expired
    /// is not brought back by a late word, nor the live one kept by anyone else.
    fn keep(&mut self, token: u64, now: u64) -> bool {
        self.settle(now);
        match &mut self.gate {
            Gate::Trial { since, token: out } if *out == token => {
                *since = now;
                true
            }
            _ => false,
        }
    }

    /// The service answered (the trial `trial`'s song came, or it said plainly that the
    /// song is gone): closed, the waits from the shortest again. While another trial
    /// is out, only its own token closes it.
    fn answered(&mut self, trial: Option<u64>) -> bool {
        if matches!(self.gate, Gate::Trial { .. }) && !self.holds(trial) {
            return false;
        }
        (self.gate, self.step, self.tripped) = (Gate::Closed, 0, false);
        self.faults.clear();
        true
    }

    fn played(&mut self, trial: Option<u64>) {
        self.answered(trial);
        self.played += 1;
    }
}

/// A song that failed by its service's doing, which may yet turn out to be the song's.
#[derive(Debug)]
struct Suspect {
    uri: String,
    provider: Provider,
    fails: u32,
    /// How many songs its service had played when it first failed.
    played_at: u64,
}

/// What a failure came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The song is kept out of what plays by itself from now on.
    pub quarantined: bool,
    /// The breaker this opened.
    pub opened: Option<Provider>,
    /// Too many in a row (see `RUNAWAY`).
    pub runaway: bool,
}

/// The breakers, the songs kept out, and how many failed in a row.
#[derive(Debug)]
pub struct Board {
    breakers: [Breaker; 2],
    quarantine: VecDeque<String>,
    suspects: VecDeque<Suspect>,
    streak: u32,
}

impl Default for Board {
    fn default() -> Self {
        Board::new()
    }
}

impl Board {
    pub const fn new() -> Self {
        Board { breakers: [Breaker::new(), Breaker::new()], quarantine: VecDeque::new(), suspects: VecDeque::new(), streak: 0 }
    }

    /// Whether nothing that comes up by itself is asked of `provider` now.
    pub fn down(&mut self, provider: Provider, now: u64) -> bool {
        self.breakers[provider.slot()].down(now)
    }

    pub fn admit(&mut self, provider: Provider, now: u64, jitter: f64, budget: &mut dyn FnMut() -> bool) -> Admit {
        self.breakers[provider.slot()].admit(now, jitter, budget)
    }

    /// The trial's song was skipped past, replaced or its window closed before it said
    /// anything: it counts neither way, and the trial is due again after the floor.
    pub fn release(&mut self, provider: Provider, token: u64, now: u64) {
        self.breakers[provider.slot()].release(token, now);
    }

    /// The trial `token` of `provider` is still under way (see `Breaker::keep`): a
    /// song coming slowly into the bank, nothing silent meanwhile. Whether it is the
    /// trial out.
    pub fn keep(&mut self, provider: Provider, token: u64, now: u64) -> bool {
        self.breakers[provider.slot()].keep(token, now)
    }

    /// The trial `token` of `provider` brought its song in whole, not played yet (see
    /// `player::Engine::trial_ahead`): the service answers. Whether that closed it.
    pub fn answered(&mut self, provider: Provider, token: u64, now: u64) -> bool {
        self.breakers[provider.slot()].settle(now);
        self.breakers[provider.slot()].holds(Some(token)) && self.breakers[provider.slot()].answered(Some(token))
    }

    pub fn quarantined(&self, uri: &str) -> bool {
        self.quarantine.iter().any(|u| u == uri)
    }

    pub fn quarantine(&mut self, uri: &str) {
        if !self.quarantined(uri) {
            if self.quarantine.len() >= QUARANTINE_MOST {
                self.quarantine.pop_front();
            }
            self.quarantine.push_back(uri.to_owned());
        }
        self.suspects.retain(|s| s.uri != uri);
    }

    /// How long until the first open breaker's trial is due; none open: `None`.
    pub fn due_in(&mut self, now: u64) -> Option<u64> {
        self.breakers
            .iter_mut()
            .filter_map(|b| {
                b.settle(now);
                match b.gate {
                    Gate::Closed => None,
                    Gate::Open { until, .. } => Some(until.saturating_sub(now)),
                    Gate::Trial { since, .. } => Some((since + TRIAL_MOST_MS).saturating_sub(now)),
                }
            })
            .min()
    }

    /// The song `uri` played, from `provider` (`None`: from this PC); `trial`: the
    /// token it was let through with, if as a trial. Any song that really plays ends
    /// the run of failures (see `RUNAWAY`), one of this PC's too.
    pub fn played(&mut self, uri: &str, provider: Option<Provider>, trial: Option<u64>) {
        self.quarantine.retain(|u| u != uri);
        self.suspects.retain(|s| s.uri != uri);
        self.streak = 0;
        let Some(provider) = provider else { return };
        self.breakers[provider.slot()].played(trial);
        // (The service plays other songs: what failed twice by "its" doing is the song.)
        let theirs: Vec<String> = self.suspects.iter().filter(|s| s.provider == provider && s.fails >= 2).map(|s| s.uri.clone()).collect();
        for uri in theirs {
            self.quarantine(&uri);
        }
    }

    /// The song `uri` couldn't be played. `by_itself`: it came up by itself, nobody
    /// pressed it. `trial`: the token it was let through with, if as its breaker's
    /// trial.
    pub fn failed(&mut self, uri: &str, failure: Failure, by_itself: bool, trial: Option<u64>, now: u64, jitter: f64) -> Outcome {
        let mut outcome = Outcome::default();
        let give_back = |board: &mut Board| {
            if let (Some(token), Some(p)) = (trial, failure.provider) {
                board.release(p, token, now);
            }
        };
        if matches!(failure.fault, Fault::Offline | Fault::Held | Fault::Refused) {
            give_back(self);
            return outcome;
        }
        if by_itself {
            self.streak += 1;
        }
        let runaway = by_itself && self.streak >= RUNAWAY;
        match (failure.fault, failure.provider) {
            (Fault::Gone, _) => {
                if by_itself {
                    self.quarantine(uri);
                    outcome.quarantined = true;
                }
                if !runaway {
                    // YouTube saying plainly that a video is gone is YouTube answering:
                    // its trial closes the breaker. Not SoundCloud's, whose 403, 404 and
                    // 429 look alike: its trial is only given back.
                    // (But where it was opened for a long run of songs gone one after
                    // another, this is one more of them: it waits again, longer.)
                    match failure.provider.filter(|p| self.breakers[p.slot()].holds(trial)) {
                        Some(p) if self.breakers[p.slot()].tripped => {
                            self.breakers[p.slot()].open(now, jitter);
                            outcome.opened = Some(p);
                        }
                        Some(Provider::YouTube) => {
                            self.breakers[Provider::YouTube.slot()].answered(trial);
                        }
                        _ => give_back(self),
                    }
                }
            }
            (Fault::Passing, Some(p)) => {
                if self.breakers[p.slot()].fault(uri, trial, now, jitter) {
                    outcome.opened = Some(p);
                }
                let played = self.breakers[p.slot()].played;
                match self.suspects.iter_mut().find(|s| s.uri == uri) {
                    Some(s) => {
                        s.fails += 1;
                        if played > s.played_at {
                            self.quarantine(uri);
                            outcome.quarantined = true;
                        }
                    }
                    None => {
                        if self.suspects.len() >= SUSPECTS_MOST {
                            self.suspects.pop_front();
                        }
                        self.suspects.push_back(Suspect { uri: uri.to_owned(), provider: p, fails: 1, played_at: played });
                    }
                }
            }
            _ => give_back(self),
        }
        if runaway {
            outcome.runaway = true;
            if let Some(p) = failure.provider {
                if self.breakers[p.slot()].trip(trial, now, jitter) {
                    outcome.opened = Some(p);
                }
            }
        }
        outcome
    }
}

#[cfg(not(test))]
static BOARD: std::sync::Mutex<Board> = std::sync::Mutex::new(Board::new());

#[cfg(test)]
thread_local! {
    /// Each test's own board, clock, jitter and allowance: tests run side by side.
    static BOARD: std::cell::RefCell<Board> = const { std::cell::RefCell::new(Board::new()) };
    static NOW: std::cell::Cell<u64> = const { std::cell::Cell::new(1_000_000) };
    static JITTER: std::cell::Cell<f64> = const { std::cell::Cell::new(0.5) };
    /// Units a trial of YouTube may still take, and how many were taken.
    static BUDGET: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((usize::MAX, 0)) };
    /// How many trials of SoundCloud were let through.
    static SOUND_TRIALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// A trial of YouTube takes the hour's real checks (`youtube::player_check`).
    static REAL_BUDGET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The one board of this noobify: every window's player reads and tells the same one,
/// as a service that is down is down for all of them.
fn with<R>(f: impl FnOnce(&mut Board) -> R) -> R {
    #[cfg(not(test))]
    return f(&mut BOARD.lock().unwrap_or_else(|e| e.into_inner()));
    #[cfg(test)]
    BOARD.with(|b| f(&mut b.borrow_mut()))
}

/// The time the waits are counted in, in milliseconds: from a clock that never goes
/// back and that setting the PC's clock doesn't move (`Instant`). It may stand still
/// while the PC sleeps: a wait slept through is then longer, never shorter.
pub(crate) fn now_ms() -> u64 {
    #[cfg(test)]
    return NOW.with(|n| n.get());
    #[cfg(not(test))]
    {
        static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        BEGAN.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
    }
}

fn jitter() -> f64 {
    #[cfg(test)]
    return JITTER.with(|j| j.get());
    #[cfg(not(test))]
    {
        // (No more than a spread is wanted of it: the clock's own small change will do.)
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        f64::from(nanos % 1000) / 1000.0
    }
}

/// One unit of YouTube's hourly allowance for a trial of it, never one of those kept
/// back for the songs played (see `youtube::player_check`). SoundCloud has no such
/// allowance: its trial is the one song.
fn budget(provider: Provider) -> bool {
    // Never while the service limits noobify (see `limits`): a trial let through then
    // is refused at once, given back, and due again, song after song.
    if crate::youtube::limiter(provider).limited() {
        return false;
    }
    #[cfg(test)]
    if !REAL_BUDGET.with(|r| r.get()) {
        return fake_budget(provider);
    }
    match provider {
        Provider::YouTube => crate::youtube::player_check(crate::youtube::CHECKS_KEPT_FOR_SONGS).is_some(),
        Provider::SoundCloud => true,
    }
}

#[cfg(test)]
fn fake_budget(provider: Provider) -> bool {
    BUDGET.with(|b| {
        let (left, taken) = b.get();
        if provider != Provider::YouTube {
            SOUND_TRIALS.with(|n| n.set(n.get() + 1));
            return true;
        }
        if left > 0 {
            b.set((left - 1, taken + 1));
        }
        left > 0
    })
}

pub fn down(provider: Provider) -> bool {
    with(|b| b.down(provider, now_ms()))
}

/// Whether `provider`'s breaker is open with its trial due (see `Breaker::due`).
pub fn due(provider: Provider) -> bool {
    with(|b| b.breakers[provider.slot()].due(now_ms()))
}

pub fn quarantined(uri: &str) -> bool {
    with(|b| b.quarantined(uri))
}

pub fn quarantine(uri: &str) {
    with(|b| b.quarantine(uri));
}

pub fn admit(provider: Provider) -> Admit {
    with(|b| b.admit(provider, now_ms(), jitter(), &mut || budget(provider)))
}

pub fn release(provider: Provider, token: u64) {
    with(|b| b.release(provider, token, now_ms()));
}

/// The trial `token` of `provider` is still under way (see `Board::keep`).
pub fn keep(provider: Provider, token: u64) -> bool {
    with(|b| b.keep(provider, token, now_ms()))
}

/// The trial `token` of `provider` brought its song in whole (see `Board::answered`).
pub fn answered(provider: Provider, token: u64) -> bool {
    let closed = with(|b| b.answered(provider, token, now_ms()));
    if closed {
        crate::trace(&format!("resilience: {} answers again", provider.name()));
    }
    closed
}

pub fn played(uri: &str, provider: Option<Provider>, trial: Option<u64>) {
    with(|b| b.played(uri, provider, trial));
}

pub fn failed(uri: &str, failure: Failure, by_itself: bool, trial: Option<u64>) -> Outcome {
    let outcome = with(|b| b.failed(uri, failure, by_itself, trial, now_ms(), jitter()));
    if let Some(p) = outcome.opened {
        crate::trace(&format!("resilience: {} isn't answering; left alone for now", p.name()));
    }
    if outcome.quarantined {
        crate::trace("resilience: a song that failed for good is kept out of what plays by itself");
    }
    outcome
}

/// How long until an open breaker's trial is due.
pub fn due_in() -> Option<std::time::Duration> {
    with(|b| b.due_in(now_ms())).map(std::time::Duration::from_millis)
}

/// Which of `songs` plays next while the queue waits for its services (see
/// `player::State::bridge`): one not among the `recent`, by `roll`; all of them recent,
/// any but the last.
pub fn bridge_pick<'a, T>(songs: &'a [T], uri: impl Fn(&T) -> &str, recent: &[String], roll: u64) -> Option<&'a T> {
    let fresh: Vec<&T> = songs.iter().filter(|t| !recent.iter().any(|r| r == uri(t))).collect();
    let pool: Vec<&T> = if fresh.is_empty() { songs.iter().filter(|t| recent.last().is_none_or(|r| r != uri(t)) || songs.len() == 1).collect() } else { fresh };
    if pool.is_empty() { None } else { Some(pool[(roll % pool.len() as u64) as usize]) }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    pub fn set_now(ms: u64) {
        NOW.with(|n| n.set(ms));
    }
    pub fn now() -> u64 {
        NOW.with(|n| n.get())
    }
    pub fn pass(ms: u64) {
        NOW.with(|n| n.set(n.get() + ms));
    }
    pub fn set_jitter(j: f64) {
        JITTER.with(|c| c.set(j));
    }
    /// The trial units left; how many were taken is `taken`.
    pub fn set_budget(left: usize) {
        BUDGET.with(|b| b.set((left, 0)));
    }
    pub fn taken() -> usize {
        BUDGET.with(|b| b.get().1)
    }
    /// How many trials of `provider` were let through.
    pub fn taken_of(provider: Provider) -> usize {
        if provider == Provider::YouTube { taken() } else { SOUND_TRIALS.with(|n| n.get()) }
    }
    pub fn fresh() {
        BOARD.with(|b| *b.borrow_mut() = Board::new());
        set_now(1_000_000);
        set_jitter(0.5);
        set_budget(usize::MAX);
        SOUND_TRIALS.with(|n| n.set(0));
        REAL_BUDGET.with(|r| r.set(false));
    }
    /// A trial of YouTube takes the hour's real checks from here on, this test.
    pub fn real_budget() {
        REAL_BUDGET.with(|r| r.set(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YT: Provider = Provider::YouTube;
    const SC: Provider = Provider::SoundCloud;
    fn passing(p: Provider) -> Failure {
        Failure::of(p, Fault::Passing)
    }
    fn free() -> impl FnMut() -> bool {
        || true
    }

    #[test]
    fn three_songs_failing_by_the_services_doing_open_its_breaker_alone() {
        let mut b = Board::new();
        assert_eq!(b.failed("sc:1", passing(SC), true, None, 0, 0.5).opened, None);
        // (The same song again is still one song.)
        assert_eq!(b.failed("sc:1", passing(SC), true, None, 1, 0.5).opened, None);
        assert_eq!(b.failed("sc:2", passing(SC), true, None, 2, 0.5).opened, None);
        assert!(!b.down(SC, 2));
        assert_eq!(b.failed("sc:3", passing(SC), true, None, 3, 0.5).opened, Some(SC));
        assert!(b.down(SC, 3) && !b.down(YT, 3), "only SoundCloud's");
        assert_eq!(b.admit(SC, 4, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(YT, 4, 0.5, &mut free()), Admit::Yes);
    }

    #[test]
    fn a_song_that_plays_starts_the_count_again() {
        let mut b = Board::new();
        b.failed("a", passing(YT), true, None, 0, 0.5);
        b.failed("b", passing(YT), true, None, 0, 0.5);
        b.played("c", Some(YT), None);
        b.failed("d", passing(YT), true, None, 0, 0.5);
        b.failed("e", passing(YT), true, None, 0, 0.5);
        assert!(!b.down(YT, 0));
    }

    #[test]
    fn one_bad_song_never_opens_a_breaker() {
        let mut b = Board::new();
        for (i, fault) in [Fault::Gone, Fault::Gone, Fault::Gone, Fault::Gone, Fault::Refused, Fault::Offline, Fault::Own].into_iter().enumerate() {
            let out = b.failed(&format!("gone{i}"), Failure::of(YT, fault), true, None, 0, 0.5);
            assert_eq!(out.opened, None, "{fault:?}");
        }
        assert!(!b.down(YT, 0));
        // (And one song, however often it fails, is one song.)
        for _ in 0..7 {
            b.failed("same", passing(SC), false, None, 0, 0.5);
        }
        assert!(!b.down(SC, 0));
    }

    #[test]
    fn half_open_lets_one_trial_through_and_closes_or_waits_longer() {
        let mut b = Board::new();
        for i in 0..3 {
            b.failed(&format!("s{i}"), passing(YT), true, None, 0, 0.5);
        }
        assert_eq!(b.admit(YT, BACKOFF_MS[0] - 1, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(YT, BACKOFF_MS[0], 0.5, &mut free()), Admit::Trial(1));
        // (One at a time: a second window's song is not let through beside it.)
        assert_eq!(b.admit(YT, BACKOFF_MS[0], 0.5, &mut free()), Admit::No);
        assert!(b.down(YT, BACKOFF_MS[0]));
        // The trial fails: open again, for the next, longer wait.
        let t = BACKOFF_MS[0] + 5;
        assert_eq!(b.failed("trial", passing(YT), true, Some(1), t, 0.5).opened, Some(YT));
        assert_eq!(b.admit(YT, t + BACKOFF_MS[1] - 1, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(YT, t + BACKOFF_MS[1], 0.5, &mut free()), Admit::Trial(2));
        // It plays: closed, and the waits start from the shortest again.
        b.played("trial", Some(YT), Some(2));
        assert!(!b.down(YT, t + BACKOFF_MS[1]));
        assert_eq!(b.admit(YT, t + BACKOFF_MS[1], 0.5, &mut free()), Admit::Yes);
    }

    #[test]
    fn the_wait_is_jittered_a_fifth_either_way_and_never_past_the_longest() {
        assert_eq!(wait(0, 0.0), 24_000);
        assert_eq!(wait(0, 0.5), 30_000);
        assert_eq!(wait(0, 1.0), 36_000);
        assert_eq!(wait(99, 0.5), 900_000);
        assert_eq!(wait(0, 7.0), 36_000);
    }

    #[test]
    fn a_trial_cut_short_counts_neither_way_and_is_due_again() {
        let mut b = Board::new();
        for i in 0..3 {
            b.failed(&format!("s{i}"), passing(SC), true, None, 0, 0.5);
        }
        assert_eq!(b.admit(SC, BACKOFF_MS[0], 0.5, &mut free()), Admit::Trial(1));
        b.release(SC, 1, BACKOFF_MS[0] + 10);
        // Not due again at once (a trial of YouTube would take another of the hour's
        // checks each time): after the floor, at the same step.
        let t = BACKOFF_MS[0] + 10;
        assert_eq!(b.admit(SC, t, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(SC, t + TRIAL_FLOOR_MS - 1, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(SC, t + TRIAL_FLOOR_MS, 0.5, &mut free()), Admit::Trial(2));
        // (Never said anything at all: taken back after `TRIAL_MOST_MS`, and the floor.)
        let t = t + TRIAL_FLOOR_MS;
        assert_eq!(b.admit(SC, t + TRIAL_MOST_MS - 1, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(SC, t + TRIAL_MOST_MS, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(SC, t + TRIAL_MOST_MS + TRIAL_FLOOR_MS, 0.5, &mut free()), Admit::Trial(3));
        // (The trial's own song gone says nothing of SoundCloud: given back the same.)
        let t = t + TRIAL_MOST_MS + TRIAL_FLOOR_MS;
        b.failed("x", Failure::of(SC, Fault::Gone), true, Some(3), t, 0.5);
        assert_eq!(b.admit(SC, t, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(SC, t + TRIAL_FLOOR_MS, 0.5, &mut free()), Admit::Trial(4));
        // Still at the same step: one that fails now waits the second wait.
        let t = t + TRIAL_FLOOR_MS;
        b.failed("y", passing(SC), true, Some(4), t, 0.5);
        assert_eq!(b.admit(SC, t + BACKOFF_MS[1] - 1, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(SC, t + BACKOFF_MS[1], 0.5, &mut free()), Admit::Trial(5));
    }

    /// A trial that takes long (a song coming slowly into the bank) keeps its token
    /// for as long as its holder says so, and no one else can: any other token keeps
    /// nothing. A holder gone quiet loses it after `TRIAL_MOST_MS`, and its late word
    /// brings nothing back.
    #[test]
    fn a_trial_is_kept_alive_by_its_holder_alone() {
        let mut b = Board::default();
        for i in 0..TRIP {
            b.failed(&format!("yt:{i}"), Failure::of(YT, Fault::Passing), true, None, 0, 0.5);
        }
        let t = BACKOFF_MS[0];
        let Admit::Trial(token) = b.admit(YT, t, 0.5, &mut free()) else { panic!("no trial") };
        // Four minutes, told every minute: still its trial, and no second one.
        for minute in 1..=4 {
            assert!(!b.keep(YT, token + 1, t + minute * 60_000 - 1), "another token kept it");
            assert!(b.keep(YT, token, t + minute * 60_000), "lost at minute {minute}");
            assert_eq!(b.admit(YT, t + minute * 60_000, 0.5, &mut free()), Admit::No);
        }
        let last = t + 4 * 60_000;
        assert!(b.answered(YT, token, last + 1_000));
        assert!(!b.down(YT, last + 1_000));
        // The holder gone quiet: taken back after `TRIAL_MOST_MS`, for good.
        for i in 0..TRIP {
            b.failed(&format!("yt:again{i}"), Failure::of(YT, Fault::Passing), true, None, last + 2_000, 0.5);
        }
        let t = last + 2_000 + BACKOFF_MS[0];
        let Admit::Trial(token) = b.admit(YT, t, 0.5, &mut free()) else { panic!("no trial") };
        assert!(b.keep(YT, token, t + 60_000));
        assert!(!b.keep(YT, token, t + 60_000 + TRIAL_MOST_MS), "kept though its holder said nothing for that long");
        assert!(!b.answered(YT, token, t + 60_000 + TRIAL_MOST_MS + 1) && b.down(YT, t + 60_000 + TRIAL_MOST_MS + 1));
    }

    /// A trial has one holder. One taken back for saying nothing (its window asleep,
    /// say) and heard of late, while the next is out, changes nothing of that one:
    /// not given back, not failed, not closed by it. Only the live token ends it.
    #[test]
    fn a_trial_has_one_holder_and_a_late_result_changes_nothing() {
        let mut b = Board::new();
        for i in 0..3 {
            b.failed(&format!("s{i}"), passing(YT), true, None, 0, 0.5);
        }
        assert_eq!(b.admit(YT, BACKOFF_MS[0], 0.5, &mut free()), Admit::Trial(1));
        let now = BACKOFF_MS[0] + TRIAL_MOST_MS + TRIAL_FLOOR_MS;
        assert_eq!(b.admit(YT, now - TRIAL_FLOOR_MS, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(YT, now, 0.5, &mut free()), Admit::Trial(2));
        // The first trial's holder wakes and says what became of it.
        b.release(YT, 1, now);
        assert_eq!(b.admit(YT, now, 0.5, &mut free()), Admit::No, "given back by another's token: granted twice");
        let out = b.failed("old", passing(YT), true, Some(1), now, 0.5);
        assert_eq!(out.opened, None);
        b.failed("old gone", Failure::of(YT, Fault::Gone), true, Some(1), now, 0.5);
        b.played("old", Some(YT), Some(1));
        assert!(!b.answered(YT, 1, now));
        assert!(b.down(YT, now), "a late result ended the trial out now");
        assert_eq!(b.due_in(now), Some(TRIAL_MOST_MS));
        assert_eq!(b.admit(YT, now, 0.5, &mut free()), Admit::No);
        // Its own holder ends it.
        b.played("new", Some(YT), Some(2));
        assert!(!b.down(YT, now));
    }

    /// YouTube saying plainly that a video is gone is YouTube answering: its trial
    /// closes the breaker. SoundCloud's 403, 404 and 429 look alike: its trial is only
    /// given back.
    #[test]
    fn youtube_saying_a_song_is_gone_ends_its_trial_as_answered() {
        for (p, closes) in [(YT, true), (SC, false)] {
            let mut b = Board::new();
            for i in 0..3 {
                b.failed(&format!("s{i}"), passing(p), true, None, 0, 0.5);
            }
            assert_eq!(b.admit(p, BACKOFF_MS[0], 0.5, &mut free()), Admit::Trial(1));
            let out = b.failed("gone", Failure::of(p, Fault::Gone), true, Some(1), BACKOFF_MS[0], 0.5);
            assert!(out.quarantined && out.opened.is_none());
            assert_eq!(b.down(p, BACKOFF_MS[0]), !closes, "{p:?}");
            assert_eq!(b.admit(p, BACKOFF_MS[0] + 1, 0.5, &mut free()), if closes { Admit::Yes } else { Admit::No });
        }
    }

    /// Any song that really plays ends the run of failures, one of this PC's too: a
    /// file missing from a list under Repeat failed once a lap, and after eight laps
    /// the music stopped.
    #[test]
    fn any_song_that_plays_ends_the_run_of_failures() {
        let mut b = Board::new();
        for lap in 0..RUNAWAY * 3 {
            let out = b.failed("file:missing", Failure::OWN, true, None, u64::from(lap), 0.5);
            assert!(!out.runaway, "lap {lap}");
            b.played("file:here", None, None);
        }
        // Nothing playing between: it still stops.
        let mut b = Board::new();
        let stopped = (0..RUNAWAY).map(|i| b.failed(&format!("file:missing{i}"), Failure::OWN, true, None, 0, 0.5).runaway).collect::<Vec<_>>();
        assert_eq!(stopped.iter().filter(|r| **r).count(), 1);
        assert!(stopped[RUNAWAY as usize - 1]);
    }

    #[test]
    fn a_trial_with_nothing_left_to_spend_waits_again_and_spends_nothing() {
        let mut b = Board::new();
        for i in 0..3 {
            b.failed(&format!("s{i}"), passing(YT), true, None, 0, 0.5);
        }
        let mut asked = 0;
        let mut none = || {
            asked += 1;
            false
        };
        assert_eq!(b.admit(YT, BACKOFF_MS[0], 0.5, &mut none), Admit::No);
        // (Not asked again until that wait is over.)
        assert_eq!(b.admit(YT, BACKOFF_MS[0] + 1, 0.5, &mut none), Admit::No);
        assert_eq!(asked, 1);
        assert_eq!(b.admit(YT, 2 * BACKOFF_MS[0], 0.5, &mut free()), Admit::Trial(1));
    }

    #[test]
    fn a_clock_set_back_or_a_long_sleep_gives_one_trial_and_no_longer_wait() {
        let mut b = Board::new();
        let start = 10_000_000;
        for i in 0..3 {
            b.failed(&format!("s{i}"), passing(YT), true, None, start, 0.5);
        }
        // The clock goes back an hour: the wait is the one it was opened for, from now.
        let back = start - 3_600_000;
        assert!(b.down(YT, back));
        assert_eq!(b.admit(YT, back + BACKOFF_MS[0] - 1, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(YT, back + BACKOFF_MS[0], 0.5, &mut free()), Admit::Trial(1));
        b.failed("t", passing(YT), true, Some(1), back + BACKOFF_MS[0], 0.5);
        // Asleep for a day: one trial is due on waking, not one for each wait slept through.
        let woke = back + 86_400_000;
        assert_eq!(b.admit(YT, woke, 0.5, &mut free()), Admit::Trial(2));
        assert_eq!(b.admit(YT, woke, 0.5, &mut free()), Admit::No);
        // (A trial out when the clock went back is taken back, not left out for good,
        // and the next is not due at once.)
        assert_eq!(b.admit(YT, woke - 50, 0.5, &mut free()), Admit::No);
        assert_eq!(b.admit(YT, woke - 50 + TRIAL_FLOOR_MS, 0.5, &mut free()), Admit::Trial(3));
    }

    #[test]
    fn a_song_gone_for_good_is_kept_out_until_it_plays() {
        let mut b = Board::new();
        assert!(b.failed("gone", Failure::of(YT, Fault::Gone), true, None, 0, 0.5).quarantined);
        assert!(b.quarantined("gone"));
        // One the listener pressed is theirs to try again: not kept out by its first failure.
        assert!(!b.failed("mine", Failure::of(YT, Fault::Gone), false, None, 0, 0.5).quarantined);
        assert!(!b.quarantined("mine"));
        // Pressed and playing after all (another upload found): let out.
        b.played("gone", Some(YT), None);
        assert!(!b.quarantined("gone"));
    }

    #[test]
    fn the_songs_kept_out_are_bounded() {
        let mut b = Board::new();
        for i in 0..QUARANTINE_MOST + 5 {
            b.quarantine(&format!("g{i}"));
        }
        assert_eq!(b.quarantine.len(), QUARANTINE_MOST);
        assert!(!b.quarantined("g0") && b.quarantined(&format!("g{}", QUARANTINE_MOST + 4)));
    }

    /// The second door: a song whose pieces never come is the service's fault each
    /// time it is asked, and would come back every lap. Failing twice while its service
    /// plays other songs (between, or since), it is the song.
    #[test]
    fn a_song_failing_twice_while_its_service_plays_others_is_kept_out() {
        // Another played between its two failures.
        let mut b = Board::new();
        assert!(!b.failed("broken", passing(SC), true, None, 0, 0.5).quarantined);
        b.played("fine", Some(SC), None);
        assert!(b.failed("broken", passing(SC), true, None, 0, 0.5).quarantined);
        assert!(b.quarantined("broken") && !b.down(SC, 0));
        // Another plays only after its second failure.
        let mut b = Board::new();
        b.failed("broken", passing(SC), true, None, 0, 0.5);
        assert!(!b.failed("broken", passing(SC), true, None, 0, 0.5).quarantined);
        assert!(!b.quarantined("broken"), "the service may be down: nothing of its has played");
        b.played("fine", Some(SC), None);
        assert!(b.quarantined("broken"));
        // YouTube playing says nothing of SoundCloud's song; nor does one failure.
        let mut b = Board::new();
        b.failed("broken", passing(SC), true, None, 0, 0.5);
        b.failed("broken", passing(SC), true, None, 0, 0.5);
        b.failed("once", passing(SC), true, None, 0, 0.5);
        b.played("video", Some(YT), None);
        assert!(!b.quarantined("broken"));
        b.played("fine", Some(SC), None);
        assert!(b.quarantined("broken") && !b.quarantined("once"));
    }

    /// With no stop after three, a long list of dead songs would be asked for one
    /// after another: after `RUNAWAY` in a row the service is left alone, and from then
    /// on it is asked once a wait.
    #[test]
    fn a_long_run_of_dead_songs_stops_asking_after_a_fixed_number() {
        let mut b = Board::new();
        let (mut asked, mut now) = (0, 0);
        for i in 0..200 {
            now += 1_000;
            let trial = match b.admit(YT, now, 0.5, &mut free()) {
                Admit::No => continue,
                Admit::Trial(token) => Some(token),
                Admit::Yes => None,
            };
            asked += 1;
            assert_eq!(trial.is_some(), asked > RUNAWAY);
            let out = b.failed(&format!("dead{i}"), Failure::of(YT, Fault::Gone), true, trial, now, 0.5);
            assert_eq!(out.runaway, asked >= RUNAWAY);
        }
        // 200 s: the eight, then a trial at 30 s and one at 60 s after it.
        assert_eq!(asked, RUNAWAY + 2);
        assert!(RUNAWAY <= 10);
        // (A song of the service's playing ends the run.)
        b.played("alive", Some(YT), None);
        assert_eq!(b.admit(YT, now, 0.5, &mut free()), Admit::Yes);
        assert!(!b.failed("dead", Failure::of(YT, Fault::Gone), true, None, now, 0.5).runaway);
    }

    #[test]
    fn the_bridge_picks_a_song_not_just_played() {
        fn uri<'a>(s: &'a &str) -> &'a str {
            s
        }
        let songs = ["a", "b", "c"];
        assert_eq!(bridge_pick(&songs, uri, &["a".into(), "c".into()], 7), Some(&"b"));
        assert_ne!(bridge_pick(&songs, uri, &["a".into(), "b".into(), "c".into()], 2), Some(&"c"), "the same song twice in a row");
        assert_eq!(bridge_pick(&["a"], uri, &["a".into()], 0), Some(&"a"));
        assert_eq!(bridge_pick::<&str>(&[], uri, &[], 0), None);
    }

    #[test]
    fn the_words_for_a_passing_fault_are_as_decided() {
        assert_eq!(MOVING_ON, "Not responding right now — moving to next song");
    }
}
