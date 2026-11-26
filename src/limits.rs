//! The services that now and then limit noobify (YouTube, SoundCloud, Spotify's web
//! API, Last.fm, Deezer's catalogue), each held off the same way.
//!
//! A refusal closes the service's gate: from then on nothing at all is asked of it, by
//! anything (a click on a song, a search, a page, a job in the background), until one
//! small question of noobify's own, the probe, finds it answering again. Only the probe
//! reopens the gate, and only a refused probe makes the next wait longer: whatever the
//! listener does while it holds, or just after, never does. (It did: the first song
//! clicked after a five minute hold asked YouTube, was refused, and the hold went to
//! twenty minutes, several downloads under way each counting as another refusal.)

use std::sync::Mutex;

/// How long a hold lasts before the probe: short at first, as most pass within
/// minutes, and longer for each probe in a row that is refused.
pub const HOLDS: [u64; 5] = [120, 300, 600, 1200, 2400];
/// Open this long after its last hold, a refusal starts again from the shortest.
const SETTLED: u64 = 1800;
/// A probe that got no answer at all (the internet gone) is sent again after this,
/// with the wait as it was: no answer is not a refusal.
const NO_ANSWER: u64 = 60;
/// The longest a service's own "try again after" is taken at its word.
const LONGEST: u64 = 3600;

/// What a probe found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// It answered as usual: the gate opens.
    Back,
    /// Still refused, with how long it said to wait, if it said.
    Refused(Option<u64>),
    /// Nothing came back (offline, or it timed out): asked again shortly.
    NoAnswer,
}

/// One service's hold, as kept (also across restarts: closing and opening noobify
/// while a service refuses it asked again at once, which kept the refusal going).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    /// Held: nothing is asked of it until a probe finds it answering.
    held: bool,
    /// When the probe is due (unix seconds).
    until: u64,
    /// How many probes in a row were refused (which of `HOLDS` is waited).
    level: usize,
    /// When the gate last opened again after a hold (unix seconds).
    opened: u64,
    /// The probe is out.
    probing: bool,
}

impl State {
    /// A refusal: by the probe, or by a request let through while the gate was open.
    /// True when that closed the gate (it was open).
    fn refused(&mut self, by_probe: bool, retry_after: Option<u64>, now: u64) -> bool {
        if by_probe {
            self.probing = false;
            self.level = (self.level + 1).min(HOLDS.len() - 1);
        } else if self.held {
            // Asked before the gate closed, and answered since: it says nothing new.
            return false;
        } else if now.saturating_sub(self.opened) >= SETTLED {
            self.level = 0;
        }
        let opened = !self.held;
        self.held = true;
        self.until = now + retry_after.map_or(HOLDS[self.level], |s| s.clamp(1, LONGEST));
        opened
    }

    fn back(&mut self, now: u64) {
        (self.held, self.probing, self.opened) = (false, false, now);
    }

    fn no_answer(&mut self, now: u64) {
        self.probing = false;
        self.until = self.until.max(now + NO_ANSWER);
    }

    fn due(&self, now: u64) -> bool {
        self.held && !self.probing && now >= self.until
    }
}

/// A service that can limit noobify, with its gate.
pub struct Limiter {
    /// Its name, as said to the listener.
    pub name: &'static str,
    /// The file its hold is kept in (in the settings folder).
    file: &'static str,
    /// The cheapest question that tells whether it answers again. Run only by the
    /// limiter itself, on a thread of its own, with the one pass that gets through.
    probe: fn(&Pass) -> Probe,
    /// What to do once it answers again (let go of stand-ins, say).
    lifted: fn(),
    state: Mutex<Option<State>>,
    /// A refusal told through the probe's pass (with the wait it said, if it said).
    told: Mutex<Option<Option<u64>>>,
}

/// Leave to ask a service one thing (see `Limiter::gate`). Whatever it is asked is
/// told through this when the answer is a refusal.
#[derive(Clone, Copy)]
pub struct Pass {
    of: &'static Limiter,
    probe: bool,
}

impl Pass {
    /// The service refused what was asked: the gate closes, if it was open. Only the
    /// probe's refusal makes the wait longer. (The probe's is kept for what the probe
    /// then finds: one refusal, however it is told.)
    pub fn refused(&self, retry_after: Option<u64>) {
        if self.probe {
            *self.of.told.lock().unwrap() = Some(retry_after);
            return;
        }
        self.of.refused(false, retry_after, crate::now_secs());
    }

    #[cfg(test)]
    pub fn service(&self) -> &'static str {
        self.of.name
    }
}

/// Asked while the gate is closed: nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limited {
    pub service: &'static str,
    pub minutes: u64,
}

impl std::fmt::Display for Limited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&words(self.service, self.minutes))
    }
}

/// Limit mode in words, the same everywhere it is said.
pub fn words(service: &str, minutes: u64) -> String {
    format!("{service} is limiting noobify for now. noobify checks again in about {}", wait(minutes))
}

/// A wait in words: minutes up to an hour and a half, then hours ("1440 min" read as
/// nothing anyone would say).
pub fn wait(minutes: u64) -> String {
    match minutes {
        0..=1 => "a minute".to_owned(),
        2..=90 => format!("{minutes} min"),
        _ => match (minutes + 30) / 60 {
            1 => "an hour".to_owned(),
            h => format!("{h} hours"),
        },
    }
}

#[cfg(test)]
mod wait_tests {
    #[test]
    fn long_waits_are_told_in_hours() {
        assert_eq!(super::wait(1), "a minute");
        assert_eq!(super::wait(38), "38 min");
        assert_eq!(super::wait(90), "90 min");
        assert_eq!(super::wait(100), "2 hours");
        assert_eq!(super::wait(1440), "24 hours");
    }
}

/// Limit mode's end in words.
pub fn back_words(service: &str) -> String {
    format!("{service} is back")
}

/// What has changed since last asked (see `news`): a service that started limiting
/// noobify (true), or answers again (false).
static NEWS: Mutex<Vec<(&'static str, bool)>> = Mutex::new(Vec::new());

/// What changed since this was last asked, for the window to say once each.
pub fn news() -> Vec<(&'static str, bool)> {
    std::mem::take(&mut *NEWS.lock().unwrap())
}

impl Limiter {
    pub const fn new(name: &'static str, file: &'static str, probe: fn(&Pass) -> Probe, lifted: fn()) -> Self {
        Self { name, file, probe, lifted, state: Mutex::new(None), told: Mutex::new(None) }
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut guard = self.state.lock().unwrap();
        let state = guard.get_or_insert_with(|| self.read());
        let before = *state;
        let out = f(state);
        let after = *state;
        drop(guard);
        if (before.held, before.until, before.level, before.opened) != (after.held, after.until, after.level, after.opened) {
            self.write(&after);
        }
        out
    }

    /// The hold kept from before this start. (The tests keep none.) A file from before
    /// the probe says only until when: past that, it was open.
    fn read(&self) -> State {
        if cfg!(test) || self.file.is_empty() {
            return State::default();
        }
        let Ok(v) = std::fs::read_to_string(crate::config::dir().join(self.file)).map(|s| serde_json::from_str::<serde_json::Value>(&s).unwrap_or_default()) else { return State::default() };
        let until = v["until"].as_u64().unwrap_or(0);
        let held = v["held"].as_bool().unwrap_or(until > crate::now_secs());
        let level = v["level"].as_u64().or(v["in_a_row"].as_u64()).unwrap_or(0) as usize;
        State { held, until, level: level.min(HOLDS.len() - 1), opened: v["opened"].as_u64().unwrap_or(0), probing: false }
    }

    fn write(&self, s: &State) {
        if cfg!(test) || self.file.is_empty() {
            return;
        }
        let json = serde_json::json!({ "held": s.held, "until": s.until, "level": s.level, "opened": s.opened });
        let _ = crate::config::save(crate::config::dir().join(self.file), json.to_string());
    }

    /// Leave to ask this service one thing; while it limits noobify, why not, and
    /// nothing is sent. Every request of a service goes through here.
    pub fn gate(&'static self) -> Result<Pass, Limited> {
        if self.limited() || sealed() {
            #[cfg(test)]
            tests::turned_away(self.name);
            return Err(Limited { service: self.name, minutes: self.minutes() });
        }
        Ok(Pass { of: self, probe: false })
    }

    /// Whether this service is limiting noobify: from its refusal until a probe finds
    /// it answering again (also after the wait, while the probe is out), or while a
    /// limit is pretended (see `pretend`).
    pub fn limited(&self) -> bool {
        pretended(self.name).is_some() || self.with(|s| s.held)
    }

    /// Whole minutes until it is asked again (at least one), while it limits noobify.
    pub fn minutes(&self) -> u64 {
        let until = pretended(self.name).unwrap_or_else(|| self.with(|s| s.until));
        until.saturating_sub(crate::now_secs()).div_ceil(60).max(1)
    }

    fn refused(&self, by_probe: bool, retry_after: Option<u64>, now: u64) {
        let (closed, level, until) = self.with(|s| (s.refused(by_probe, retry_after, now), s.level, s.until));
        if closed || by_probe {
            crate::trace(&format!("limits: {} refused {}; asked again in {} min (hold {level})", self.name, if by_probe { "the probe" } else { "noobify" }, until.saturating_sub(now).div_ceil(60)));
        }
        if closed {
            NEWS.lock().unwrap().push((self.name, true));
        }
    }

    /// Sends the probe when it is due, on a thread of its own. (A pretended limit sends
    /// none: it ends by itself, as if a probe had found the service answering.)
    pub fn tick(&'static self) {
        let now = crate::now_secs();
        if pretend_over(self.name, now) {
            crate::trace(&format!("limits: the pretended {} limit is over", self.name));
            NEWS.lock().unwrap().push((self.name, false));
            (self.lifted)();
            return;
        }
        if pretended(self.name).is_some() {
            return;
        }
        if !self.with(|s| s.due(now) && { s.probing = true; true }) {
            return;
        }
        std::thread::spawn(move || {
            *self.told.lock().unwrap() = None;
            let found = (self.probe)(&Pass { of: self, probe: true });
            let found = match self.told.lock().unwrap().take() {
                Some(retry_after) => Probe::Refused(retry_after),
                None => found,
            };
            self.probed(found, crate::now_secs());
        });
    }

    /// What the probe found.
    fn probed(&self, found: Probe, now: u64) {
        match found {
            Probe::Back => {
                self.with(|s| s.back(now));
                crate::trace(&format!("limits: {} answers again", self.name));
                NEWS.lock().unwrap().push((self.name, false));
                (self.lifted)();
            }
            Probe::Refused(retry_after) => self.refused(true, retry_after, now),
            Probe::NoAnswer => self.with(|s| s.no_answer(now)),
        }
    }
}

fn nothing() {}

/// Limits pretended for working on noobify while a service holds it off, without one
/// (`--pretend-limit youtube=30,soundcloud=5`, minutes; a name alone is 30): everything
/// behaves as in a real limit (nothing is asked of it, stand-ins, the notes), but no
/// refusal is kept, no probe is sent, and it ends by itself when its time is up.
static PRETEND: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// Reads `--pretend-limit` (once, at the start).
/// Whether this is a test run (`--offscreen`) that may not reach YouTube, SoundCloud
/// and the rest: none may unless started with `--net`, so tests and screenshots never
/// spend the PC's standing with them (one refused test run limits the player too).
fn sealed() -> bool {
    static SEALED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SEALED.get_or_init(|| crate::offscreen() && !crate::args::all().any(|a| a == "--net"))
}

pub fn pretend_from_args() {
    let Some(list) = crate::args::all().skip_while(|a| a != "--pretend-limit").nth(1) else { return };
    let now = crate::now_secs();
    for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, minutes) = part.split_once('=').map_or((part, 30), |(n, m)| (n, m.trim().parse().unwrap_or(30)));
        pretend(name, minutes, now);
    }
}

/// Pretends `service` (by name, any case) limits noobify for `minutes` from `now`.
pub fn pretend(service: &str, minutes: u64, now: u64) {
    let Some(l) = ALL.iter().find(|l| l.name.eq_ignore_ascii_case(service.trim())) else { return };
    let mut p = PRETEND.lock().unwrap();
    p.retain(|(n, _)| n != l.name);
    p.push((l.name.to_owned(), now + minutes.max(1) * 60));
    crate::trace(&format!("limits: pretending {} limits noobify for {minutes} min", l.name));
    NEWS.lock().unwrap().push((l.name, true));
}

/// Until when a limit of `name` is pretended, if one is.
fn pretended(name: &str) -> Option<u64> {
    PRETEND.lock().unwrap().iter().find(|(n, _)| n == name).map(|(_, until)| *until)
}

/// Ends a pretended limit whose time is up; true when this did.
fn pretend_over(name: &str, now: u64) -> bool {
    let mut p = PRETEND.lock().unwrap();
    let before = p.len();
    p.retain(|(n, until)| n != name || *until > now);
    p.len() != before
}

pub static YOUTUBE: Limiter = Limiter::new("YouTube", "youtube-limited.json", crate::youtube::probe, crate::youtube::lifted);
pub static SOUNDCLOUD: Limiter = Limiter::new("SoundCloud", "soundcloud-limited.json", crate::youtube::sound_probe, nothing);
pub static SPOTIFY: Limiter = Limiter::new("Spotify", "spotify-limited.json", crate::api::probe, nothing);
pub static LASTFM: Limiter = Limiter::new("Last.fm", "lastfm-limited.json", crate::lastfm::probe, nothing);
pub static DEEZER: Limiter = Limiter::new("Deezer", "deezer-limited.json", crate::catalog::probe, nothing);

pub static ALL: [&Limiter; 5] = [&YOUTUBE, &SOUNDCLOUD, &SPOTIFY, &LASTFM, &DEEZER];

/// Starts the keeper that sends each service's probe when it is due.
pub fn start() {
    std::thread::spawn(|| {
        loop {
            for limiter in ALL {
                limiter.tick();
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Requests turned away at a gate, by service, in the tests.
    static TURNED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

    pub(crate) fn turned_away(name: &'static str) {
        TURNED.lock().unwrap().push(name);
    }

    pub(crate) fn turned(name: &str) -> usize {
        TURNED.lock().unwrap().iter().filter(|n| **n == name).count()
    }

    /// Held by every test that changes or relies on the shared gates.
    pub(crate) fn lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Closes a shared gate (as a refusal would), for the length of a test.
    pub(crate) fn hold(l: &'static Limiter) {
        l.with(|s| *s = State { held: true, until: crate::now_secs() + 3600, ..Default::default() });
    }

    pub(crate) fn open(l: &'static Limiter) {
        l.with(|s| *s = State::default());
    }

    #[test]
    fn a_pretended_limit_holds_like_a_real_one_and_ends_by_itself() {
        let _g = lock();
        open(&LASTFM);
        let now = crate::now_secs();
        pretend("last.fm", 2, now);
        assert!(LASTFM.limited() && LASTFM.gate().is_err());
        assert_eq!(LASTFM.minutes(), 2);
        // Nothing of it is kept as a real refusal.
        assert!(!LASTFM.with(|s| s.held));
        assert!(!pretend_over("Last.fm", now + 60) && pretend_over("Last.fm", now + 121));
        assert!(!LASTFM.limited() && LASTFM.gate().is_ok());
    }

    static PROBES: AtomicUsize = AtomicUsize::new(0);
    static ANSWER: Mutex<Probe> = Mutex::new(Probe::Refused(None));
    fn fake_probe(_: &Pass) -> Probe {
        PROBES.fetch_add(1, Ordering::SeqCst);
        *ANSWER.lock().unwrap()
    }
    static LIFTS: AtomicUsize = AtomicUsize::new(0);
    fn fake_lifted() {
        LIFTS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn the_gate_turns_everything_away_while_held_and_sends_nothing() {
        static L: Limiter = Limiter::new("Fake", "", fake_probe, nothing);
        assert!(L.gate().is_ok());
        L.gate().unwrap().refused(None);
        for _ in 0..20 {
            let no = L.gate().err().expect("held");
            assert_eq!(no.service, "Fake");
            assert!(no.to_string().contains("Fake is limiting noobify"));
        }
        assert_eq!(turned("Fake"), 20);
    }

    #[test]
    fn only_the_probe_reopens_and_only_its_refusal_makes_the_wait_longer() {
        let mut s = State::default();
        // A refusal: the shortest hold.
        assert!(s.refused(false, None, 1000));
        assert_eq!((s.held, s.until, s.level), (true, 1000 + HOLDS[0], 0));
        // Answers to what was asked before it closed (several downloads under way)
        // change nothing: not three steps longer at once.
        for at in [1001, 1002, 1050] {
            assert!(!s.refused(false, None, at));
        }
        assert_eq!((s.until, s.level), (1000 + HOLDS[0], 0));
        // The wait is over, and it is still held: only the probe opens it.
        let end = 1000 + HOLDS[0];
        assert!(s.held && s.due(end) && !s.due(end - 1));
        // The probe is refused: longer.
        assert!(!s.refused(true, None, end));
        assert_eq!((s.level, s.until), (1, end + HOLDS[1]));
        // Again: longer still, up to the longest.
        let mut at = s.until;
        for _ in 0..10 {
            s.refused(true, None, at);
            at = s.until;
        }
        assert_eq!(s.level, HOLDS.len() - 1);
        // It answers: open. A refusal soon after starts at the same wait (not longer:
        // that was a request, not the probe); long after, from the shortest.
        s.back(at);
        assert!(!s.held);
        assert!(s.refused(false, None, at + 60));
        assert_eq!(s.until, at + 60 + HOLDS[HOLDS.len() - 1]);
        s.back(at + 100);
        assert!(s.refused(false, None, at + 100 + SETTLED));
        assert_eq!(s.level, 0);
        // No answer to the probe (offline): asked again shortly, the wait as it was.
        let mut s = State { held: true, until: 500, probing: true, level: 2, ..Default::default() };
        s.no_answer(500);
        assert_eq!((s.held, s.level, s.until, s.probing), (true, 2, 500 + NO_ANSWER, false));
    }

    #[test]
    fn a_services_own_wait_is_taken_at_its_word() {
        let mut s = State::default();
        s.refused(false, Some(42), 100);
        assert_eq!(s.until, 142);
        // A refused probe still counts, with the wait it says.
        s.refused(true, Some(7), 142);
        assert_eq!((s.until, s.level), (149, 1));
        // Never longer than an hour.
        let mut s = State::default();
        s.refused(false, Some(86_400), 0);
        assert_eq!(s.until, LONGEST);
    }

    #[test]
    fn each_service_is_held_by_itself() {
        static A: Limiter = Limiter::new("A", "", fake_probe, nothing);
        static B: Limiter = Limiter::new("B", "", fake_probe, nothing);
        A.gate().unwrap().refused(Some(30));
        assert!(A.limited() && A.gate().is_err());
        assert!(!B.limited() && B.gate().is_ok());
        assert!((1..=1).contains(&A.minutes()));
    }

    #[test]
    fn the_probe_goes_once_when_due_and_its_answer_decides() {
        static L: Limiter = Limiter::new("Probed", "", fake_probe, fake_lifted);
        L.gate().unwrap().refused(None);
        // Not due yet: no probe, and nothing a request does sends one.
        L.tick();
        assert!(L.gate().is_err());
        assert_eq!(PROBES.load(Ordering::SeqCst), 0);
        // Due: one probe, refused, held longer.
        L.with(|s| s.until = 0);
        *ANSWER.lock().unwrap() = Probe::Refused(None);
        L.tick();
        L.tick(); // (out already: not sent twice)
        let wait = |n: usize| {
            for _ in 0..200 {
                if PROBES.load(Ordering::SeqCst) >= n && !L.with(|s| s.probing) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait(1);
        assert_eq!(PROBES.load(Ordering::SeqCst), 1);
        assert!(L.limited() && L.with(|s| s.level) == 1);
        // Due again, and it answers: open, said once, and what waited on it is told.
        L.with(|s| s.until = 0);
        *ANSWER.lock().unwrap() = Probe::Back;
        L.tick();
        wait(2);
        assert!(!L.limited() && L.gate().is_ok());
        assert_eq!(LIFTS.load(Ordering::SeqCst), 1);
        let said = news();
        assert!(said.contains(&("Probed", true)) && said.contains(&("Probed", false)));
    }
}
