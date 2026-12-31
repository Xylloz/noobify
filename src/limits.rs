//! The services that now and then limit noobify (YouTube, SoundCloud, Spotify's web
//! API, Last.fm, Deezer's catalogue), each held off the same way.
//!
//! A refusal of this computer closes the service's gate: from then on nothing in the
//! background is asked of it (a search, a page, a song fetched ahead, a download) until
//! one small question of noobify's own, the probe, finds it answering again. The probe
//! asks what noobify itself asks: for YouTube, yt-dlp finding one video's audio, as a
//! song being played does. (It was a bare question of YouTube's web player, which,
//! asked as a web page that wasn't, was told to prove it wasn't a bot while yt-dlp
//! played as usual: the hold went to 40 minutes, again and again, and never opened.)
//!
//! Only a refused probe makes the next wait longer: whatever the listener does while it
//! holds, or just after, never does. (It did: the first song clicked after a five minute
//! hold asked YouTube, was refused, and the hold went to twenty minutes, several
//! downloads under way each counting as another refusal.) While it holds, nothing at
//! all is asked of it, not even for a song the listener starts themselves: that song
//! is looked for elsewhere (SoundCloud) at once. (It had a real go of its own on
//! YouTube first, once a minute: a request into the very refusal, many seconds lost
//! before the stand-in was even looked for, and the "Try now" turn spent with it.)
//! "Try now" sends the probe at once (`try_now`): getting through opens the gate, a
//! refusal changes nothing but what is said of it.
//!
//! The waits stay short: twelve minutes at most for "Too Many Requests", fifteen for
//! the bot check (`holds`), a step shorter again each time it answers, back to the
//! shortest once it has been open a while (`SETTLED`) or once the last refusal is long
//! past (`FORGOTTEN`, so a hold kept from days ago doesn't go on at the longest), and a
//! hold kept from before this start is probed soon after it (`ON_START`), not after all
//! of the wait it had.
//!
//! YouTube has two gates, each held by itself: `YOUTUBE_MEDIA`, what a song is played
//! from (its player and its audio, all yt-dlp's), and `YOUTUBE_BROWSE`, what is only
//! read (searches, channels, playlists). The bot check is the player's: it closed the
//! lists too, so a channel couldn't be opened nor a playlist's link pasted while YouTube
//! would have answered both as usual.

use std::sync::Mutex;

pub mod flight;

/// How long a hold lasts before the probe: short at first, as most pass within
/// minutes, and longer for each probe in a row that is refused. "Too Many Requests"
/// passes sooner than the bot check, so it is probed sooner (see `holds`).
pub const HOLDS_TOO_MANY: [u64; 4] = [60, 180, 360, 720];
pub const HOLDS_BOT: [u64; 4] = [120, 300, 600, 900];
/// How many steps a hold has (the same for every kind of refusal).
const STEPS: usize = HOLDS_TOO_MANY.len();

/// The hold's lengths for what the service said.
pub fn holds(why: Why) -> &'static [u64; STEPS] {
    match why {
        Why::TooMany => &HOLDS_TOO_MANY,
        Why::Bot => &HOLDS_BOT,
    }
}
/// Open this long after its last hold, a refusal starts again from the shortest.
const SETTLED: u64 = 900;
/// A refusal this long after the last one starts from the shortest too, open or not.
const FORGOTTEN: u64 = 7200;
/// A hold kept from before this start is probed this soon after it.
const ON_START: u64 = 30;
/// A probe that got no answer at all (the internet gone) is sent again after this,
/// with the wait as it was: no answer is not a refusal.
const NO_ANSWER: u64 = 60;
/// The longest a service's own "try again after" is taken at its word.
const LONGEST: u64 = 3600;
/// The listener's own tries while a service holds (a song they start, "Try now"): at
/// most one this often, all of them together.
pub const TURN: u64 = 60;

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

/// What a service said when it refused this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// "Too Many Requests".
    TooMany,
    /// YouTube's "Sign in to confirm you're not a bot".
    Bot,
}

impl Why {
    /// In words, after the service's name.
    pub fn words(self) -> &'static str {
        match self {
            Why::TooMany => "said noobify was asking too much, too quickly",
            Why::Bot => "asked noobify to prove it isn't a bot",
        }
    }

    /// What to do about it, for the listener: the two pass in different ways.
    pub fn advice(self) -> &'static str {
        match self {
            Why::TooMany => "Too many songs were asked for in a short while. It passes by itself, sooner the less is asked: Strict Play-Only asks only for what you play.",
            Why::Bot => "YouTube wants to be sure this isn't a bot asking. It is about the internet connection, not about you or your songs, and it usually passes by itself.",
        }
    }

    /// Its badge.
    pub fn badge(self) -> &'static str {
        match self {
            Why::TooMany => "Rate limited",
            Why::Bot => "YouTube bot check",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Why::TooMany => "too_many",
            Why::Bot => "bot",
        }
    }

    fn from_key(key: &str) -> Option<Why> {
        [Why::TooMany, Why::Bot].into_iter().find(|w| w.key() == key)
    }
}

/// What the listener's "Try now" found, to be said beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Checking,
    /// What the probe found, and when (unix seconds).
    Found(Probe, u64),
}

/// One service's hold, as kept (also across restarts: closing and opening noobify
/// while a service refuses it asked again at once, which kept the refusal going).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    /// Held: nothing is asked of it until a probe finds it answering.
    held: bool,
    /// When the probe is due (unix seconds).
    until: u64,
    /// How many probes in a row were refused (which of `holds` is waited).
    level: usize,
    /// When the gate last opened again after a hold (unix seconds).
    opened: u64,
    /// The probe is out.
    probing: bool,
    /// What it said when it last refused this computer, and when (unix seconds).
    why: Option<Why>,
    refused_at: u64,
    /// How many holds in a row were for the bot check, this one among them: past the
    /// first it isn't passing by itself (see `youtube::health`).
    bot_holds: u32,
}

impl State {
    /// As it is written down.
    fn json(&self) -> serde_json::Value {
        serde_json::json!({ "held": self.held, "until": self.until, "level": self.level, "opened": self.opened, "why": self.why.map(Why::key), "refused_at": self.refused_at, "bot_holds": self.bot_holds })
    }

    /// From what was written down, as noobify starts at `now`.
    fn kept(v: &serde_json::Value, now: u64) -> State {
        let until = v["until"].as_u64().unwrap_or(0);
        let held = v["held"].as_bool().unwrap_or(until > now);
        let level = v["level"].as_u64().or(v["in_a_row"].as_u64()).unwrap_or(0) as usize;
        let why = v["why"].as_str().and_then(Why::from_key);
        State { held, until, level, opened: v["opened"].as_u64().unwrap_or(0), probing: false, why, refused_at: v["refused_at"].as_u64().unwrap_or(0), bot_holds: v["bot_holds"].as_u64().unwrap_or(0) as u32 }.on_start(now)
    }

    /// A refusal: by the probe, or by a request let through while the gate was open.
    /// True when that closed the gate (it was open).
    fn refused(&mut self, by_probe: bool, retry_after: Option<u64>, why: Why, now: u64) -> bool {
        // Long after the last refusal, this one is the first of its own.
        let forgotten = now.saturating_sub(self.refused_at) >= FORGOTTEN;
        self.noted(why, now);
        if by_probe || !self.held {
            let afresh = forgotten || !by_probe && now.saturating_sub(self.opened) >= SETTLED;
            self.bot_holds = match why {
                Why::Bot if afresh => 1,
                Why::Bot => self.bot_holds.saturating_add(1),
                Why::TooMany => 0,
            };
        }
        if by_probe {
            self.probing = false;
            self.level = if forgotten { 0 } else { (self.level + 1).min(STEPS - 1) };
        } else if self.held {
            // Asked before the gate closed, and answered since: it says nothing new.
            return false;
        } else if forgotten || now.saturating_sub(self.opened) >= SETTLED {
            self.level = 0;
        }
        let opened = !self.held;
        self.held = true;
        self.until = now + retry_after.map_or(holds(why)[self.level], |s| s.clamp(1, LONGEST));
        opened
    }

    /// What a refusal said, kept to be told. (A refusal of the listener's own try: the
    /// hold stays as it was.)
    fn noted(&mut self, why: Why, now: u64) {
        (self.why, self.refused_at) = (Some(why), now);
    }

    /// As kept from before this start: a hold is probed soon, not after all of the wait
    /// it had (the listener most likely started noobify again to see if it plays).
    fn on_start(mut self, now: u64) -> State {
        if self.held {
            self.until = self.until.min(now + ON_START);
        }
        self.level = self.level.min(STEPS - 1);
        self
    }

    /// It answers again: open, and a refusal soon after starts a step shorter than the
    /// hold just ended (not straight back at the longest).
    fn back(&mut self, now: u64) {
        (self.held, self.probing, self.opened) = (false, false, now);
        self.level = self.level.saturating_sub(1);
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
    /// Its name: which gate it is.
    pub name: &'static str,
    /// The service's name, as said to the listener (YouTube's, for either of its gates).
    pub service: &'static str,
    /// The file its hold is kept in (in the settings folder).
    file: &'static str,
    /// The cheapest question that tells whether it answers again. Run only by the
    /// limiter itself, on a thread of its own, with the one pass that gets through.
    probe: fn(&Pass) -> Probe,
    /// What to do once it answers again (let go of stand-ins, say).
    lifted: fn(),
    state: Mutex<Option<State>>,
    /// A refusal told through the probe's pass (with the wait it said, if it said).
    told: Mutex<Option<(Option<u64>, Why)>>,
    /// When the listener last pressed "Try now" (see `TURN`).
    tried: Mutex<u64>,
    /// What the listener's "Try now" found.
    check: Mutex<Option<Check>>,
}

/// Leave to ask a service one thing (see `Limiter::gate`). Whatever it is asked is
/// told through this when the answer is a refusal.
#[derive(Clone, Copy)]
pub struct Pass {
    of: &'static Limiter,
    by: By,
}

/// Who a pass is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// Anything, through the open gate.
    Gate,
    /// The probe; whether the listener sent it ("Retry now"), which lengthens no wait.
    Probe { by_listener: bool },
}

impl Pass {
    /// How many holds in a row will have been for the bot check, should this probe be
    /// refused for it (see `State::bot_holds`). None by the listener's own ("Retry now"),
    /// which lengthens no wait and is waited for.
    pub fn bot_holds_if_refused(&self) -> u32 {
        if matches!(self.by, By::Probe { by_listener: true }) { 0 } else { self.of.bot_holds().saturating_add(1) }
    }

    /// The service refused what was asked ("Too Many Requests"): see `refused_for`.
    pub fn refused(&self, retry_after: Option<u64>) {
        self.refused_for(retry_after, Why::TooMany);
    }

    /// The service refused this computer what was asked: the gate closes, if it was
    /// open. Only the probe's refusal makes the wait longer. (The probe's is kept for
    /// what the probe then finds: one refusal, however it is told.)
    pub fn refused_for(&self, retry_after: Option<u64>, why: Why) {
        if self.of_youtube() {
            flight::came(why.into());
        }
        match self.by {
            By::Probe { .. } => *self.of.told.lock().unwrap() = Some((retry_after, why)),
            By::Gate => self.of.refused(false, retry_after, why, crate::now_secs()),
        }
    }

    /// Whether a refusal was told through it (a probe's: see `refused_for`).
    pub(crate) fn was_refused(&self) -> bool {
        self.of.told.lock().unwrap().is_some()
    }

    /// Whether it is YouTube that is asked.
    pub(crate) fn of_youtube(&self) -> bool {
        self.of.service == "YouTube"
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
    /// Not the service's doing: this PC is offline (see `net`). Nothing is held
    /// against the service for it, and it is said as offline, not as a limit.
    pub offline: bool,
}

impl std::fmt::Display for Limited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.offline {
            return write!(f, "{}: {} is asked again once it is back online", crate::net::OFFLINE, self.service);
        }
        f.write_str(&words(self.service, self.minutes))
    }
}

/// Limit mode in words, the same everywhere it is said.
pub fn words(service: &str, minutes: u64) -> String {
    format!("{service} is limiting noobify for now. noobify checks again in about {}", wait(minutes))
}

/// Whether `text` is `service`'s limit mode as `words` says it: a page that couldn't be
/// fetched for it then shows the limit's own state, not an error.
pub fn is_limit_words(text: &str, service: &str) -> bool {
    text.starts_with(&format!("{service} is limiting noobify for now."))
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
        Self::of(name, name, file, probe, lifted)
    }

    /// One gate (`name`) of a service that has several.
    pub const fn of(service: &'static str, name: &'static str, file: &'static str, probe: fn(&Pass) -> Probe, lifted: fn()) -> Self {
        Self { name, service, file, probe, lifted, state: Mutex::new(None), told: Mutex::new(None), tried: Mutex::new(0), check: Mutex::new(None) }
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut guard = self.state.lock().unwrap();
        let state = guard.get_or_insert_with(|| self.read());
        let before = *state;
        let out = f(state);
        let after = *state;
        drop(guard);
        if (State { probing: false, ..before }) != (State { probing: false, ..after }) {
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
        State::kept(&v, crate::now_secs())
    }

    fn write(&self, s: &State) {
        if cfg!(test) || self.file.is_empty() {
            return;
        }
        let _ = crate::config::save(crate::config::dir().join(self.file), s.json().to_string());
    }

    /// Leave to ask this service one thing; while it limits noobify, why not, and
    /// nothing is sent. Every request of a service goes through here.
    /// Offline (see `net`), nothing is sent either, and it is no refusal: the hold
    /// stays as it was.
    pub fn gate(&'static self) -> Result<Pass, Limited> {
        // Counted before anything can turn it away: a sealed run then counts what it
        // would have asked (see `wanted`).
        want(self.service);
        if !crate::net::up() {
            return Err(Limited { service: self.service, minutes: 0, offline: true });
        }
        // (In tests and the e2e stress test, what would have been asked of it, sealed or
        // not: the rate-limit stress test counts that nothing at all is while it holds.)
        #[cfg(any(test, feature = "e2e"))]
        if !self.limited() && !budget_spent(self.service) {
            e2e_counts::attempted(self.name);
        }
        if self.limited() || sealed() || budget_spent(self.service) {
            #[cfg(test)]
            tests::turned_away(self.name);
            // (A sealed run says what it would have asked, for a dry run's count.)
            if sealed() {
                crate::trace(&format!("limits: sealed, not asking {}", self.name));
            }
            return Err(Limited { service: self.service, minutes: self.minutes(), offline: false });
        }
        // (With `--trace`, each request is said, to count what a run asked.)
        crate::trace(&format!("limits: asking {}", self.name));
        Ok(Pass { of: self, by: By::Gate })
    }

    /// Whether it answered again within the last `secs` (and holds nothing now): what
    /// is said just after "YouTube is back" waits a moment (see `say_pace`).
    pub fn back_within(&self, secs: u64) -> bool {
        !self.limited() && self.with(|s| s.opened != 0 && crate::now_secs().saturating_sub(s.opened) < secs)
    }

    /// Takes the listener's "Try now" turn, if a minute has gone since the last.
    fn take_turn(&self, now: u64) -> bool {
        let mut tried = self.tried.lock().unwrap();
        if *tried != 0 && now < *tried + TURN {
            return false;
        }
        *tried = now;
        true
    }

    /// Seconds until the listener may try again (0: now).
    pub fn turn_in(&self) -> u64 {
        let tried = *self.tried.lock().unwrap();
        if tried == 0 { 0 } else { (tried + TURN).saturating_sub(crate::now_secs()) }
    }

    /// "Try now": the probe, sent at once, on a thread of its own; what it finds is
    /// told by `check`. At most one a minute, and
    /// not while the probe is out. A refusal changes nothing but what is said (the
    /// listener's doing never makes the wait longer). False when it wasn't sent.
    pub fn try_now(&'static self) -> bool {
        let now = crate::now_secs();
        if !self.limited() || !crate::net::up() || self.checking() || self.with(|s| s.probing) || !self.take_turn(now) {
            return false;
        }
        *self.check.lock().unwrap() = Some(Check::Checking);
        if pretended(self.name).is_some() {
            // (Pretended: nothing is sent, and it is still limiting noobify.)
            crate::pool::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                *self.check.lock().unwrap() = Some(Check::Found(Probe::Refused(None), crate::now_secs()));
            });
            return true;
        }
        if !self.with(|s| s.held && !s.probing && { s.probing = true; true }) {
            *self.check.lock().unwrap() = None;
            return false;
        }
        crate::trace(&format!("limits: the listener asked to check {} now", self.name));
        crate::pool::spawn(move || {
            let (found, why) = if sealed() { (Probe::NoAnswer, Why::TooMany) } else { self.send_probe(true) };
            self.probed(found, why, true, crate::now_secs());
            *self.check.lock().unwrap() = Some(Check::Found(found, crate::now_secs()));
        });
        true
    }

    /// Asks it once, another way (`how`), while it holds noobify off: answered, the hold is
    /// over; refused or not answered, the wait stays as it was.
    pub fn try_by(&'static self, how: fn(&Pass) -> Probe) {
        if !self.with(|s| s.held && !s.probing && { s.probing = true; true }) {
            return;
        }
        crate::pool::spawn(move || {
            let (found, why) = self.send(how, true);
            self.probed(found, why, true, crate::now_secs());
        });
    }

    fn checking(&self) -> bool {
        *self.check.lock().unwrap() == Some(Check::Checking)
    }

    /// What the last "Try now" found (or that it is out).
    pub fn check(&self) -> Option<Check> {
        *self.check.lock().unwrap()
    }

    /// What the service said when it last refused this computer, and when (unix
    /// seconds). (A pretended limit says what YouTube says most, from its start.)
    pub fn said(&self) -> Option<(Why, u64)> {
        if let Some(from) = PRETEND.lock().unwrap().iter().find(|(n, ..)| n == self.name).map(|(_, _, from)| *from) {
            return Some((Why::Bot, from));
        }
        self.with(|s| s.why.map(|why| (why, s.refused_at)))
    }

    /// What it said when it last refused this computer, and when, in words: "YouTube
    /// asked noobify to prove it isn't a bot at 23:35".
    pub fn said_words(&self) -> Option<String> {
        let (why, at) = self.said()?;
        Some(format!("{} {} {}", self.service, why.words(), crate::stats::when_said(at, crate::now_secs())))
    }

    /// What "Try now" found, in a line, while it limits noobify.
    pub fn check_words(&self) -> Option<String> {
        Some(match self.check()? {
            Check::Checking => "Checking\u{2026}".to_owned(),
            Check::Found(Probe::Back, _) => format!("{}.", back_words(self.service)),
            Check::Found(Probe::Refused(_), _) => format!("Still limited. noobify checks again by itself in about {}.", wait(self.minutes())),
            Check::Found(Probe::NoAnswer, _) => format!(concat!("{} didn't answer. Is ", crate::os::this_pc!(), " online?"), self.service),
        })
    }

    /// The probe, with what was told through its pass (a refusal, however it is told),
    /// and what a refusal said ("Too Many Requests" unless told otherwise).
    fn send_probe(&'static self, by_listener: bool) -> (Probe, Why) {
        // (The e2e stress test's probe: what it was told to find, with nothing sent.)
        #[cfg(feature = "e2e")]
        if let Some(found) = e2e_counts::probe_says(self.name) {
            return (found, Why::TooMany);
        }
        self.send(self.probe, by_listener)
    }

    fn send(&'static self, how: fn(&Pass) -> Probe, by_listener: bool) -> (Probe, Why) {
        *self.told.lock().unwrap() = None;
        let found = how(&Pass { of: self, by: By::Probe { by_listener } });
        match self.told.lock().unwrap().take() {
            Some((retry_after, why)) => (Probe::Refused(retry_after), why),
            None => (found, Why::TooMany),
        }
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

    /// How many holds in a row were for the bot check, while it holds noobify off for it
    /// (0: it doesn't).
    pub fn bot_holds(&self) -> u32 {
        if pretended(self.name).is_some() {
            return pretended_bot_holds();
        }
        self.with(|s| if s.held && s.why == Some(Why::Bot) { s.bot_holds } else { 0 })
    }

    /// Which of `holds` is waited, from 0.
    pub fn level(&self) -> usize {
        self.with(|s| s.level)
    }

    /// How far the hold has come (0 to 1), and the seconds left of it; none while it
    /// holds nothing.
    pub fn waited(&self) -> Option<(f32, u64)> {
        let now = crate::now_secs();
        let (from, until) = match PRETEND.lock().unwrap().iter().find(|(n, ..)| n == self.name) {
            Some((_, until, from)) => (*from, *until),
            None => self.with(|s| s.held.then(|| (s.until.saturating_sub(holds(s.why.unwrap_or(Why::TooMany))[s.level.min(STEPS - 1)]).max(s.opened), s.until)))?,
        };
        let left = until.saturating_sub(now);
        Some((1.0 - (left as f32 / until.saturating_sub(from).max(1) as f32).clamp(0.0, 1.0), left))
    }

    fn refused(&self, by_probe: bool, retry_after: Option<u64>, why: Why, now: u64) {
        let (closed, level, until) = self.with(|s| (s.refused(by_probe, retry_after, why, now), s.level, s.until));
        if closed || by_probe {
            crate::trace(&format!("limits: {} refused {} ({why:?}); asked again in {} min (hold {level})", self.name, if by_probe { "the probe" } else { "noobify" }, until.saturating_sub(now).div_ceil(60)));
        }
        if closed {
            // (What noobify had asked until then, kept for a report: see `flight`.)
            if self.service == "YouTube" {
                flight::freeze(!ALL.iter().any(|l| l.service == self.service && l.name != self.name && l.limited()));
            }
            *self.check.lock().unwrap() = None;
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
        // (Offline, no probe is sent: it would find nothing, and the wait goes on as it was.
        // Nor in a sealed run, which asks nothing of anyone; but for the e2e stress test's
        // own probe, which sends nothing either.)
        #[cfg(feature = "e2e")]
        let sealed = || sealed() && e2e_counts::probe_says(self.name).is_none();
        if !crate::net::up() || sealed() || !self.with(|s| s.due(now) && { s.probing = true; true }) {
            return;
        }
        crate::pool::spawn(move || {
            let (found, why) = self.send_probe(false);
            self.probed(found, why, false, crate::now_secs());
        });
    }

    /// What the probe found: sent when due, or by the listener (`try_now`, or one of
    /// their songs' own tries), whose refusal or lack of an answer changes no wait.
    fn probed(&self, found: Probe, why: Why, by_listener: bool, now: u64) {
        match found {
            Probe::Back => {
                self.with(|s| s.back(now));
                crate::trace(&format!("limits: {} answers again", self.name));
                NEWS.lock().unwrap().push((self.name, false));
                (self.lifted)();
            }
            Probe::Refused(_) if by_listener => {
                self.with(|s| {
                    s.probing = false;
                    s.noted(why, now);
                });
                crate::trace(&format!("limits: {} still refuses ({why:?}); the wait stays as it was", self.name));
            }
            Probe::Refused(retry_after) => self.refused(true, retry_after, why, now),
            Probe::NoAnswer if by_listener => self.with(|s| s.probing = false),
            Probe::NoAnswer => self.with(|s| s.no_answer(now)),
        }
    }
}

fn nothing() {}

/// What the tests and the e2e rate-limit stress test count of the gates: every request
/// that would have been let through (sealed or not), by service. Never in a release.
#[cfg(any(test, feature = "e2e"))]
pub mod e2e_counts {
    use std::sync::Mutex;

    static ATTEMPTS: Mutex<Vec<(&'static str, usize)>> = Mutex::new(Vec::new());

    pub(crate) fn attempted(name: &'static str) {
        let mut all = ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner());
        match all.iter_mut().find(|(n, _)| *n == name) {
            Some((_, count)) => *count += 1,
            None => all.push((name, 1)),
        }
    }

    /// How many requests of `name` were let through the gate (or would have been, in a
    /// sealed run), since the start.
    pub fn attempts(name: &str) -> usize {
        ATTEMPTS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(n, _)| *n == name).map_or(0, |(_, c)| *c)
    }

    /// What the e2e stress test's probe finds, by service (`yt-probe-result`): sent in
    /// place of the real one, with nothing asked of anyone.
    #[cfg(feature = "e2e")]
    static PROBE: Mutex<Vec<(&'static str, super::Probe)>> = Mutex::new(Vec::new());

    #[cfg(feature = "e2e")]
    pub fn probe_finds(name: &'static str, found: super::Probe) {
        let mut all = PROBE.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|(n, _)| *n != name);
        all.push((name, found));
    }

    #[cfg(feature = "e2e")]
    pub(crate) fn probe_says(name: &str) -> Option<super::Probe> {
        PROBE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
    }
}

/// The e2e stress test's pretended limit of `service` ended now (`yt-pretend 0`), with
/// nothing said: a real one may be held beside it.
#[cfg(feature = "e2e")]
pub fn e2e_unpretend(service: &str) {
    PRETEND.lock().unwrap().retain(|(n, ..)| !n.eq_ignore_ascii_case(service));
}

#[cfg(feature = "e2e")]
impl Limiter {
    /// A real refusal for the e2e stress test (`yt-refuse`): held for `secs`, as a
    /// refusal of noobify's own holds it (not a pretended limit), told as one.
    pub fn e2e_hold(&'static self, why: Why, secs: u64) {
        let now = crate::now_secs();
        let opened = self.with(|s| {
            let opened = !s.held;
            s.noted(why, now);
            (s.held, s.probing, s.until) = (true, false, now + secs);
            opened
        });
        if opened {
            *self.check.lock().unwrap() = None;
            NEWS.lock().unwrap().push((self.name, true));
        }
    }
}

/// Limits pretended for working on noobify while a service holds it off, without one
/// (`--pretend-limit youtube=30,soundcloud=5`, minutes; a name alone is 30): everything
/// behaves as in a real limit (nothing is asked of it, stand-ins, the notes), but no
/// refusal is kept, no probe is sent, and it ends by itself when its time is up.
/// (Each by name, until when, and from when.)
static PRETEND: Mutex<Vec<(String, u64, u64)>> = Mutex::new(Vec::new());

use crate::net::sealed;

/// What a piece of work asking a service is for, carried along to the threads and
/// queued jobs it starts (see `pool` and `jobs`): the part of noobify (`area`: Home, the
/// Dig made ahead, the crates, a radio, a search) and what in it (`what`: a crate's
/// cover, a crate's songs…). Only for counting what is asked (see `wanted`); nothing
/// is decided by it but `unchecked`.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Tag {
    pub area: &'static str,
    pub what: &'static str,
    /// Which part of `what` ("search", "lists", "browse").
    pub part: &'static str,
    /// A YouTube player check (see `youtube::player_check`): counted apart from the
    /// lookups, as they have their own allowance.
    pub check: bool,
    /// Worth no music check (see `youtube::music_only`): what isn't known goes unasked.
    pub unchecked: bool,
    /// A test's own run, so tests beside it count (and keep answers) apart.
    pub run: u64,
    /// Which part of noobify asks, for the flight recorder.
    pub lane: flight::Lane,
}

impl Tag {
    /// "home.cover", "dig.ahead.gems.search"; "other…" for work no one labelled.
    #[cfg(any(test, feature = "dev"))]
    pub fn label(&self) -> String {
        let area = if self.area.is_empty() { "other" } else { self.area };
        let mut l = [area, self.what, self.part].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(".");
        if self.check {
            l.push_str(" (check)");
        }
        l
    }
}

thread_local!(static TAG: std::cell::Cell<Tag> = const { std::cell::Cell::new(Tag { area: "", what: "", part: "", check: false, unchecked: false, run: 0, lane: flight::Lane::Other }) });

/// This thread's tag.
pub fn tag() -> Tag {
    TAG.get()
}

/// Runs `f` under `tag`, then puts back the one before.
pub fn with_tag<R>(tag: Tag, f: impl FnOnce() -> R) -> R {
    struct Back(Tag);
    impl Drop for Back {
        fn drop(&mut self) {
            TAG.set(self.0);
        }
    }
    let _back = Back(TAG.replace(tag));
    f()
}

/// Runs `f` as work for `area` ("home", "dig.ahead", "crates"…).
pub fn area<R>(area: &'static str, f: impl FnOnce() -> R) -> R {
    with_tag(Tag { area, what: "", part: "", ..tag() }, f)
}

/// Runs `f` as `what` of the area it is in ("cover", "gems"…).
pub fn labelled<R>(what: &'static str, f: impl FnOnce() -> R) -> R {
    with_tag(Tag { what, part: "", ..tag() }, f)
}

/// Runs `f` as one part of what it is labelled ("search", "lists", "browse").
pub fn part<R>(part: &'static str, f: impl FnOnce() -> R) -> R {
    with_tag(Tag { part, ..tag() }, f)
}

/// Runs `f` as a YouTube player check.
pub fn checking<R>(f: impl FnOnce() -> R) -> R {
    with_tag(Tag { check: true, ..tag() }, f)
}

/// Runs `f` as work of `lane` (see `flight`).
pub fn in_lane<R>(lane: flight::Lane, f: impl FnOnce() -> R) -> R {
    with_tag(Tag { lane, ..tag() }, f)
}

/// Requests wanted of each service so far, by label: every one that came to a gate,
/// let through or not (by the test's run in the tests). Kept in dev builds and the
/// tests only; a public build counts nothing. Pictures (`i.ytimg.com`) never come to a
/// gate, so this is not all the traffic, only the requests a service limits.
#[cfg(any(test, feature = "dev"))]
static WANTED: Mutex<Vec<(u64, &'static str, String, usize)>> = Mutex::new(Vec::new());

fn want(service: &'static str) {
    #[cfg(any(test, feature = "dev"))]
    {
        let tag = tag();
        let label = tag.label();
        crate::trace(&format!("limits: wanted {service} {label}"));
        let mut all = WANTED.lock().unwrap_or_else(|e| e.into_inner());
        match all.iter_mut().find(|(run, s, l, _)| *run == tag.run && *s == service && *l == label) {
            Some(found) => found.3 += 1,
            None => all.push((tag.run, service, label, 1)),
        }
    }
    #[cfg(not(any(test, feature = "dev")))]
    let _ = service;
}

/// How many requests of `service` this thread's run (see `Tag::run`) wanted, by label.
/// (A dev run says each with `--trace`.)
#[cfg(test)]
pub fn wanted(service: &str) -> Vec<(String, usize)> {
    let run = tag().run;
    let mut found: Vec<(String, usize)> = WANTED.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(r, s, ..)| *r == run && *s == service).map(|(_, _, l, n)| (l.clone(), *n)).collect();
    found.sort();
    found
}

/// Reads `--pretend-limit` (once, at the start).
pub fn pretend_from_args() {
    let Some(list) = crate::args::all().skip_while(|a| a != "--pretend-limit").nth(1) else { return };
    let now = crate::now_secs();
    for part in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, minutes) = part.split_once('=').map_or((part, 30), |(n, m)| (n, m.trim().parse().unwrap_or(30)));
        pretend(name, minutes, now);
    }
    if YOUTUBE_MEDIA.limited() {
        flight::pretend();
        if pretended_bot_holds() >= crate::youtube::health::LOOKS_FROM {
            crate::youtube::health::pretend();
        }
    }
}

/// Pretends `service` (by name, any case) limits noobify for `minutes` from `now`.
pub fn pretend(service: &str, minutes: u64, now: u64) {
    let Some(l) = ALL.iter().find(|l| l.name.eq_ignore_ascii_case(service.trim())) else { return };
    let mut p = PRETEND.lock().unwrap();
    p.retain(|(n, ..)| n != l.name);
    p.push((l.name.to_owned(), now + minutes.max(1) * 60, now));
    crate::trace(&format!("limits: pretending {} limits noobify for {minutes} min", l.name));
    NEWS.lock().unwrap().push((l.name, true));
}

/// How many holds in a row a pretended limit is said to be (`--pretend-bot-holds 3`,
/// one unless told), for looking at what is said of one that doesn't pass.
fn pretended_bot_holds() -> u32 {
    crate::args::all().skip_while(|a| a != "--pretend-bot-holds").nth(1).and_then(|n| n.parse().ok()).unwrap_or(1)
}

/// Until when a limit of `name` is pretended, if one is.
fn pretended(name: &str) -> Option<u64> {
    PRETEND.lock().unwrap().iter().find(|(n, ..)| n == name).map(|(_, until, _)| *until)
}

/// Ends a pretended limit whose time is up; true when this did.
fn pretend_over(name: &str, now: u64) -> bool {
    let mut p = PRETEND.lock().unwrap();
    let before = p.len();
    p.retain(|(n, until, _)| n != name || *until > now);
    p.len() != before
}

/// How many requests of one service a test run let onto the internet (`--offscreen
/// --net`) may make when it doesn't say (`--net-budget <n>`): what the agents' rules
/// allow of YouTube in an hour.
pub const NET_BUDGET: usize = 30;

/// The budget a command line asks for: `--net-budget <n>`, else `NET_BUDGET`.
fn budget_of(args: &[String]) -> usize {
    args.iter().position(|a| a == "--net-budget").and_then(|i| args.get(i + 1)).and_then(|n| n.parse().ok()).unwrap_or(NET_BUDGET)
}

/// Whether `asked` requests so far have used a budget of `budget` up: the next is refused.
fn spent(asked: usize, budget: usize) -> bool {
    asked >= budget
}

/// Whether this run has asked `service` as much as a test run may (`--net-budget`):
/// from then on its gate is shut, as in a sealed run. Only test runs on the internet
/// have a budget: the listener's noobify has none, and a sealed run asks nothing. A
/// brief's "at most 30 requests" was twice spent several times over by noobify's own
/// start (Home alone asks over a hundred things), which no agent counting its own
/// requests could see coming: kept here, where every request starts, it can't be.
/// (Counts requests let through the gate: pictures fetched from a service are not.)
fn budget_spent(service: &'static str) -> bool {
    if cfg!(test) || !crate::offscreen() || sealed() {
        return false;
    }
    static BUDGET: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    static ASKED: Mutex<Vec<(&'static str, usize)>> = Mutex::new(Vec::new());
    let budget = *BUDGET.get_or_init(|| budget_of(&crate::args::all().collect::<Vec<_>>()));
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    let at = asked.iter().position(|(name, _)| *name == service).unwrap_or_else(|| {
        asked.push((service, 0));
        asked.len() - 1
    });
    if spent(asked[at].1, budget) {
        if asked[at].1 == budget {
            asked[at].1 += 1;
            crate::trace(&format!("limits: this run's budget of {budget} requests of {service} is spent (--net-budget): refused from here"));
        }
        return true;
    }
    asked[at].1 += 1;
    false
}

/// YouTube's player and what it sends: the audio, a video's own page and its picture,
/// and the checks of what a video is. What it is called everywhere is "YouTube".
pub static YOUTUBE_MEDIA: Limiter = Limiter::new("YouTube", "youtube-limited.json", crate::youtube::probe, crate::youtube::lifted);
/// What is only read of YouTube: searches, channels, playlists (its web service's
/// `search`, `browse` and `next`, a channel's feed, and yt-dlp's flat lists, none of
/// which touches the player).
pub static YOUTUBE_BROWSE: Limiter = Limiter::of("YouTube", "YouTube browse", "youtube-browse-limited.json", crate::youtube::browse::probe, nothing);
pub static SOUNDCLOUD: Limiter = Limiter::new("SoundCloud", "soundcloud-limited.json", crate::youtube::sound_probe, nothing);
pub static SPOTIFY: Limiter = Limiter::new("Spotify", "spotify-limited.json", crate::api::probe, nothing);
pub static LASTFM: Limiter = Limiter::new("Last.fm", "lastfm-limited.json", crate::lastfm::probe, nothing);
pub static DEEZER: Limiter = Limiter::new("Deezer", "deezer-limited.json", crate::catalog::probe, nothing);

pub static ALL: [&Limiter; 6] = [&YOUTUBE_MEDIA, &YOUTUBE_BROWSE, &SOUNDCLOUD, &SPOTIFY, &LASTFM, &DEEZER];

/// Starts the keeper that sends each service's probe when it is due.
pub fn start() {
    crate::pool::spawn(|| {
        loop {
            for limiter in ALL {
                limiter.tick();
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

// ---- Allowances counted over the last hour, kept across restarts.
//
// What noobify allows itself of a service in an hour (YouTube Music's player checks,
// the background downloads) is counted from when each was asked, over the last 60
// minutes, not by clock hour: 60 at 1:59 and 60 more at 2:00 were let through. The
// times are kept in a small file of the profile, read at the first use after the
// start: kept in memory only, every restart gave a fresh hour's worth, while the
// service's own count went on.
//
// Written after every ask, so a close (there is no saving on the way out) or a crash
// forgets none. One write at a time: asks that come while one is on its way (Home
// asks dozens at once) are written together by it once it is done, so a burst is a
// few writes, not one each.
//
// The file is written outside the allowance's lock, from a copy, so nothing waits on
// the disk to count an ask. A write that fails (the disk full, the folder locked) is
// tried again after `RETRY_ASKS` more asks or `RETRY_WRITE` seconds, whichever comes
// first: not on every ask, which wrote again and again.
//
// noobify runs once per profile (see `already_running` in main.rs), so one process
// keeps each file; a clock put back is dealt with by `Hour::settle`.

/// The window everything here is counted over.
const HOUR: u64 = 3600;
/// Asks after a failed write before the file is tried again (unless `RETRY_WRITE`
/// seconds pass first).
const RETRY_ASKS: usize = 4;
/// A file bigger than this is no file of ours (an hour's times are well under 1 KB).
const LARGEST_FILE: u64 = 16 * 1024;
/// Seconds after a failed write before the file is tried again (unless `RETRY_ASKS`
/// more asks come first).
const RETRY_WRITE: u64 = 60;

/// One allowance's last hour: when each was asked (unix seconds, oldest first), and
/// until when the service is left alone (0: not).
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Hour {
    pub times: std::collections::VecDeque<u64>,
    pub hold: u64,
    /// Which of `times` were taken for one song (its uri, when; oldest first), for an
    /// allowance that also caps each song's share (YouTube's checks: see
    /// `youtube::CHECKS_A_SONG`). Kept in the same file, so a restart gives no song a
    /// fresh share either.
    pub songs: Vec<(String, u64)>,
    /// Asked since the file was last written.
    unsaved: usize,
    /// The hold changed since: written at once.
    hold_unsaved: bool,
    /// A write is on its way (see `Hourly::with`): no other is begun meanwhile.
    writing: bool,
    /// The last write failed: when (unix seconds), and how many were unsaved then.
    failed: Option<(u64, usize)>,
}

impl Hour {
    /// Only what can be so at `now`: times of the last hour (a time ahead of now is a
    /// clock put back, and left out), at most `cap` of them, and a hold of an hour at
    /// most from now.
    fn settle(&mut self, now: u64, cap: usize) {
        self.times.retain(|&t| t <= now && t + HOUR > now);
        self.times.make_contiguous().sort_unstable();
        while self.times.len() > cap {
            self.times.pop_front();
        }
        self.songs.retain(|&(_, t)| t <= now && t + HOUR > now);
        self.songs.sort_by_key(|&(_, t)| t);
        if self.songs.len() > cap {
            self.songs.drain(..self.songs.len() - cap);
        }
        self.hold = self.hold.min(now + HOUR);
    }

    /// Times ahead of `now` (the clock was put back) become `now`: what was asked stays
    /// counted, for an hour more at most (see `Hourly::keeping_later`).
    fn pull_back(&mut self, now: u64) {
        let ahead = self.times.iter_mut().chain(self.songs.iter_mut().map(|(_, t)| t)).filter(|t| **t > now);
        self.unsaved += ahead.map(|t| *t = now).count();
    }

    /// How many were asked in the hour up to `now` (once `settle`d).
    pub fn count(&self) -> usize {
        self.times.len()
    }

    /// One asked at `now`.
    pub fn add(&mut self, now: u64) {
        self.times.push_back(now);
        self.unsaved += 1;
    }

    /// One asked at `now` for the song `uri` (see `songs`).
    pub fn add_for(&mut self, uri: &str, now: u64) {
        self.add(now);
        self.songs.push((uri.to_owned(), now));
    }

    /// How many of the hour's were asked for the song `uri` (once `settle`d).
    pub fn count_for(&self, uri: &str) -> usize {
        self.songs.iter().filter(|(u, _)| u == uri).count()
    }

    /// Left alone until `until`.
    pub fn hold_until(&mut self, until: u64) {
        if self.hold != until {
            self.hold = until;
            self.hold_unsaved = true;
        }
    }

    /// Whether the file is to be written at `now`.
    fn due(&self, now: u64) -> bool {
        let wanted = self.hold_unsaved || self.unsaved > 0;
        let retry = self.failed.is_none_or(|(at, unsaved)| now >= at + RETRY_WRITE || self.unsaved >= unsaved + RETRY_ASKS);
        wanted && retry && !self.writing
    }

    /// What to write, taken as written (see `written`).
    fn take_write(&mut self) -> (serde_json::Value, usize, bool) {
        let mut json = serde_json::json!({ "times": self.times, "hold": self.hold });
        if !self.songs.is_empty() {
            json["songs"] = serde_json::json!(self.songs);
        }
        let taken = (json, self.unsaved, self.hold_unsaved);
        (self.unsaved, self.hold_unsaved, self.writing) = (0, false, true);
        taken
    }

    /// How the write `take_write` gave went, at `now`: a failure puts back what it took
    /// as unsaved, to try again later (see `due`).
    fn written(&mut self, ok: bool, took: (usize, bool), now: u64) {
        self.writing = false;
        if ok {
            self.failed = None;
        } else {
            self.unsaved += took.0;
            self.hold_unsaved |= took.1;
            self.failed = Some((now, self.unsaved));
        }
    }

    /// What `file` keeps, as of `now`. Missing, damaged or too big: nothing asked.
    pub(crate) fn read(file: &std::path::Path, now: u64, cap: usize) -> Hour {
        let mut hour = Self::read_as_kept(file);
        hour.settle(now, cap);
        hour
    }

    /// What `file` says, as it says it.
    fn read_as_kept(file: &std::path::Path) -> Hour {
        let v = match std::fs::metadata(file) {
            Ok(m) if m.len() <= LARGEST_FILE => std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).unwrap_or_default(),
            _ => serde_json::Value::Null,
        };
        let times = v["times"].as_array().map(|a| a.iter().filter_map(|t| t.as_u64()).collect()).unwrap_or_default();
        let songs = v["songs"].as_array().map(|a| a.iter().filter_map(|e| Some((e[0].as_str()?.to_owned(), e[1].as_u64()?))).collect()).unwrap_or_default();
        Hour { times, hold: v["hold"].as_u64().unwrap_or(0), songs, ..Default::default() }
    }

    #[cfg(test)]
    pub(crate) fn write(&mut self, file: &std::path::Path) {
        let (json, unsaved, held) = self.take_write();
        let ok = save_hour(file, &json);
        self.written(ok, (unsaved, held), 0);
    }
}

/// Writes an hour's file; whether that worked.
fn save_hour(file: &std::path::Path, json: &serde_json::Value) -> bool {
    #[cfg(test)]
    tests::HOUR_WRITES.with(|n| n.set(n.get() + 1));
    crate::config::save(file, json.to_string()).is_ok()
}

/// An allowance of at most `cap` an hour, its times kept in `file` of the profile.
/// (No file: in memory only. The tests keep none.)
pub struct Hourly {
    file: &'static str,
    cap: usize,
    /// Whether times ahead of now still count (see `keeping_later`).
    later: bool,
    hour: Mutex<Option<Hour>>,
}

impl Hourly {
    pub const fn new(file: &'static str, cap: usize) -> Self {
        Self { file, cap, later: false, hour: Mutex::new(None) }
    }

    /// `new`, of an allowance that a clock put back doesn't give afresh: what was asked
    /// ahead of now counts as asked now, rather than being left out.
    pub const fn keeping_later(file: &'static str, cap: usize) -> Self {
        Self { file, cap, later: true, hour: Mutex::new(None) }
    }

    fn path(&self) -> Option<std::path::PathBuf> {
        (!cfg!(test) && !self.file.is_empty()).then(|| crate::config::dir().join(self.file))
    }

    /// The last hour as of now, to look at or add to; written when due.
    pub fn with<R>(&self, f: impl FnOnce(&mut Hour, u64) -> R) -> R {
        self.with_file(self.path(), crate::now_secs(), f)
    }

    /// `with`, its file `path` (none: in memory only), at `now`. The file is written
    /// after the lock is let go, from what the hour was then.
    fn with_file<R>(&self, path: Option<std::path::PathBuf>, now: u64, f: impl FnOnce(&mut Hour, u64) -> R) -> R {
        let (out, write) = {
            let mut guard = self.hour.lock().unwrap();
            let read = |p: &std::path::PathBuf| if self.later { Hour::read_as_kept(p) } else { Hour::read(p, now, self.cap) };
            let hour = guard.get_or_insert_with(|| path.as_ref().map_or_else(Hour::default, read));
            if self.later {
                hour.pull_back(now);
            }
            hour.settle(now, self.cap);
            let out = f(hour, now);
            let write = match &path {
                Some(_) if hour.due(now) => Some(hour.take_write()),
                Some(_) => None,
                None => {
                    (hour.unsaved, hour.hold_unsaved) = (0, false);
                    None
                }
            };
            (out, write)
        };
        // Then whatever came while it was on its way, until nothing is left unsaved (or
        // a write fails: tried again later, see `due`).
        let mut write = write;
        while let (Some(p), Some((json, unsaved, held))) = (&path, write.take()) {
            let ok = save_hour(p, &json);
            let mut guard = self.hour.lock().unwrap();
            let Some(hour) = guard.as_mut() else { break };
            hour.written(ok, (unsaved, held), now);
            if ok && hour.due(now) {
                write = Some(hour.take_write());
            }
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Requests turned away at a gate, by service, in the tests.
    static TURNED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

    thread_local! {
        /// The hours' files written by this test's thread.
        pub(crate) static HOUR_WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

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

    /// YouTube's two gates are held each by itself, and kept across a restart each in a
    /// file of its own: the player's under the name the one gate had, so a hold from
    /// before there were two is the player's.
    #[test]
    fn songs_and_lists_are_held_apart() {
        let _g = lock();
        open(&YOUTUBE_MEDIA);
        open(&YOUTUBE_BROWSE);
        for (refused, other) in [(&YOUTUBE_MEDIA, &YOUTUBE_BROWSE), (&YOUTUBE_BROWSE, &YOUTUBE_MEDIA)] {
            refused.gate().unwrap().refused_for(None, Why::Bot);
            assert!(refused.limited() && refused.gate().is_err());
            assert!(!other.limited() && other.gate().is_ok());
            assert_eq!(refused.gate().err().unwrap().to_string().split('.').next(), Some("YouTube is limiting noobify for now"));
            open(refused);
        }
        assert_eq!((YOUTUBE_MEDIA.file, YOUTUBE_BROWSE.file), ("youtube-limited.json", "youtube-browse-limited.json"));
        let held = State { held: true, until: 90_000, level: 2, why: Some(Why::Bot), refused_at: 80_000, bot_holds: 3, ..Default::default() };
        let back = State::kept(&held.json(), 80_500);
        assert_eq!((back.held, back.level, back.why, back.bot_holds, back.refused_at), (true, 2, Some(Why::Bot), 3, 80_000));
        assert!(State::kept(&serde_json::json!({ "until": 90_000 }), 80_500).held);
        assert!(!State::kept(&serde_json::json!({}), 80_500).held);
    }

    /// The bot check's holds are counted while they come one after another; "too many
    /// requests", or YouTube answering, starts the count again.
    #[test]
    fn holds_for_the_bot_check_are_counted_in_a_row() {
        let mut s = State::default();
        assert!(s.refused(false, None, Why::Bot, 10_000));
        assert_eq!(s.bot_holds, 1);
        s.refused(true, None, Why::Bot, 10_200);
        s.refused(true, None, Why::Bot, 10_600);
        assert_eq!(s.bot_holds, 3);
        s.refused(true, None, Why::TooMany, 11_000);
        assert_eq!(s.bot_holds, 0);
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
        assert!(s.refused(false, None, Why::TooMany, 1000));
        assert_eq!((s.held, s.until, s.level), (true, 1000 + HOLDS_TOO_MANY[0], 0));
        // Answers to what was asked before it closed (several downloads under way)
        // change nothing: not three steps longer at once.
        for at in [1001, 1002, 1050] {
            assert!(!s.refused(false, None, Why::TooMany, at));
        }
        assert_eq!((s.until, s.level), (1000 + HOLDS_TOO_MANY[0], 0));
        // The wait is over, and it is still held: only the probe opens it.
        let end = 1000 + HOLDS_TOO_MANY[0];
        assert!(s.held && s.due(end) && !s.due(end - 1));
        // The probe is refused: longer.
        assert!(!s.refused(true, None, Why::TooMany, end));
        assert_eq!((s.level, s.until), (1, end + HOLDS_TOO_MANY[1]));
        // Again: longer still, up to the longest.
        let mut at = s.until;
        for _ in 0..10 {
            s.refused(true, None, Why::TooMany, at);
            at = s.until;
        }
        assert_eq!(s.level, STEPS - 1);
        // It answers: open, a step down. A refusal soon after starts a step shorter
        // than the hold that ended (not longer: that was a request, not the probe);
        // long after, from the shortest.
        s.back(at);
        assert!(!s.held && s.level == STEPS - 2);
        assert!(s.refused(false, None, Why::TooMany, at + 60));
        assert_eq!(s.until, at + 60 + HOLDS_TOO_MANY[STEPS - 2]);
        s.back(at + 100);
        assert!(s.refused(false, None, Why::TooMany, at + 100 + SETTLED));
        assert_eq!(s.level, 0);
        // No answer to the probe (offline): asked again shortly, the wait as it was.
        let mut s = State { held: true, until: 500, probing: true, level: 2, ..Default::default() };
        s.no_answer(500);
        assert_eq!((s.held, s.level, s.until, s.probing), (true, 2, 500 + NO_ANSWER, false));
    }

    #[test]
    fn a_services_own_wait_is_taken_at_its_word() {
        let mut s = State::default();
        s.refused(false, Some(42), Why::TooMany, 100);
        assert_eq!(s.until, 142);
        // A refused probe still counts, with the wait it says.
        s.refused(true, Some(7), Why::TooMany, 142);
        assert_eq!((s.until, s.level), (149, 1));
        // Never longer than an hour.
        let mut s = State::default();
        s.refused(false, Some(86_400), Why::TooMany, 0);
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

    #[test]
    fn the_longest_wait_is_twelve_or_fifteen_minutes_and_an_old_level_is_forgotten() {
        assert_eq!((*HOLDS_TOO_MANY.last().unwrap(), *HOLDS_BOT.last().unwrap()), (720, 900));
        // Held at the longest, refused last three hours ago (noobify closed since, say):
        // the probe's refusal starts from the shortest, not longer than the longest.
        let mut s = State { held: true, level: STEPS - 1, refused_at: 1000, until: 2000, ..Default::default() };
        let now = 1000 + FORGOTTEN + 3600;
        s.refused(true, None, Why::Bot, now);
        assert_eq!((s.level, s.until, s.why, s.refused_at), (0, now + HOLDS_BOT[0], Some(Why::Bot), now));
        // Refused again soon after: one step longer, as usual.
        s.refused(true, None, Why::Bot, s.until);
        assert_eq!(s.level, 1);
        // Open again only a moment, but the last refusal long past: the shortest.
        let mut s = State { level: 3, opened: 50_000, refused_at: 40_000, ..Default::default() };
        assert!(s.refused(false, None, Why::TooMany, 50_100));
        assert_eq!(s.level, 0);
    }

    #[test]
    fn a_hold_kept_from_before_is_probed_soon_after_the_start() {
        // As the listener's file had it: held at the longest of the old waits, the
        // probe due long after the start.
        let kept = State { held: true, until: 1_000_000, level: 4, opened: 10, ..Default::default() };
        let s = kept.on_start(500_000);
        assert_eq!((s.held, s.until, s.level), (true, 500_000 + ON_START, STEPS - 1));
        assert!(s.due(500_000 + ON_START) && !s.due(500_000 + ON_START - 1));
        // One already due stays due; none held stays open.
        assert_eq!(State { held: true, until: 100, ..Default::default() }.on_start(500).until, 100);
        assert!(!State::default().on_start(500).held);
    }

    static ASKED: AtomicUsize = AtomicUsize::new(0);
    static SAYS: Mutex<Probe> = Mutex::new(Probe::Refused(None));
    fn asked_probe(_: &Pass) -> Probe {
        ASKED.fetch_add(1, Ordering::SeqCst);
        *SAYS.lock().unwrap()
    }

    fn checked(l: &Limiter) -> Check {
        for _ in 0..300 {
            match l.check() {
                Some(Check::Found(..)) if !l.with(|s| s.probing) => break,
                _ => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
        l.check().unwrap()
    }

    #[test]
    fn too_many_is_probed_sooner_than_the_bot_check_and_each_answer_steps_down() {
        // "Too Many Requests": a minute, then 3, 6, 12. The bot check: 2, 5, 10, 15.
        let mut s = State::default();
        assert!(s.refused(false, None, Why::TooMany, 10_000));
        assert_eq!(s.until, 10_000 + 60);
        let mut b = State::default();
        assert!(b.refused(false, None, Why::Bot, 10_000));
        assert_eq!(b.until, 10_000 + 120);
        // Refused by the probe all the way up, then answering: each answer a step down,
        // so a refusal after a short while open is shorter than the longest.
        let mut at = s.until;
        for _ in 0..5 {
            s.refused(true, None, Why::TooMany, at);
            at = s.until;
        }
        assert_eq!((s.level, s.until - (at - HOLDS_TOO_MANY[3])), (3, HOLDS_TOO_MANY[3]));
        s.back(at);
        assert_eq!(s.level, 2);
        assert!(s.refused(false, None, Why::TooMany, at + 30));
        assert_eq!(s.until, at + 30 + 360);
        // Open fifteen minutes: the shortest again.
        s.back(at + 400);
        assert!(s.refused(false, None, Why::TooMany, at + 400 + 900));
        assert_eq!((s.level, s.until), (0, at + 400 + 900 + 60));
    }

    #[test]
    fn a_sealed_run_never_sends_the_probe_and_back_within_says_when_it_answered() {
        // (A probe and count of its own: `ASKED` is `try_now`'s test's.)
        static PROBED: AtomicUsize = AtomicUsize::new(0);
        fn probe(_: &Pass) -> Probe {
            PROBED.fetch_add(1, Ordering::SeqCst);
            Probe::Back
        }
        static L: Limiter = Limiter::new("Sealedish", "", probe, nothing);
        let _g = lock();
        L.gate().unwrap().refused(None);
        assert!(!L.back_within(30));
        L.with(|s| s.until = 0);
        // Sealed (an off-screen run): due, and still no probe is sent.
        crate::net::SEALED_HERE.with(|s| s.set(true));
        L.tick();
        crate::net::SEALED_HERE.with(|s| s.set(false));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(L.limited() && PROBED.load(Ordering::SeqCst) == 0 && !L.with(|s| s.probing));
        // Not sealed: the probe goes, and finds it back.
        L.tick();
        for _ in 0..300 {
            if !L.limited() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!L.limited() && L.back_within(30) && !L.back_within(0));
    }

    #[test]
    fn try_now_sends_the_probe_at_once_and_its_refusal_lengthens_nothing() {
        static L: Limiter = Limiter::new("Tried", "", asked_probe, nothing);
        let _g = lock();
        L.gate().unwrap().refused(None);
        let held = L.with(|s| *s);
        *SAYS.lock().unwrap() = Probe::Refused(None);
        assert!(L.try_now());
        assert!(matches!(checked(&L), Check::Found(Probe::Refused(None), _)));
        assert_eq!(ASKED.load(Ordering::SeqCst), 1);
        let after = L.with(|s| *s);
        assert_eq!((after.held, after.until, after.level, after.probing), (true, held.until, held.level, false));
        assert!(L.check_words().unwrap().starts_with("Still limited."));
        // Not again within the minute.
        assert!(!L.try_now());
        // A minute on, and it answers: open.
        *L.tried.lock().unwrap() -= TURN;
        *SAYS.lock().unwrap() = Probe::Back;
        assert!(L.try_now());
        checked(&L);
        assert!(!L.limited());
    }

    /// A file of its own for each hourly test, gone when it ends.
    struct HourFile(std::path::PathBuf);

    impl HourFile {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("noobify-test-hour-{name}-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            Self(dir.join("hour.json"))
        }
    }

    impl Drop for HourFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    const T: u64 = 1_000 * 3600;

    /// Counted over the last 60 minutes: one asked at 0:00 still counts at 59:59 and
    /// is gone at 60:00, whatever the clock's hour.
    #[test]
    fn an_hour_is_the_last_sixty_minutes() {
        let mut hour = Hour::default();
        hour.add(T + 1800);
        hour.add(T + 3000);
        hour.settle(T + 1800 + 3599, 60);
        assert_eq!(hour.count(), 2);
        hour.settle(T + 1800 + 3600, 60);
        assert_eq!(hour.count(), 1);
        hour.settle(T + 3000 + 3600, 60);
        assert_eq!(hour.count(), 0);
    }

    /// Closed and opened again, what was asked still counts, and the hold still holds.
    #[test]
    fn an_hour_is_kept_across_a_restart() {
        let file = HourFile::new("restart");
        let mut hour = Hour::default();
        for t in 0..4 {
            hour.add(T + t);
        }
        hour.hold_until(T + 3600);
        assert!(hour.due(T));
        hour.write(&file.0);
        assert!(!hour.due(T));
        let back = Hour::read(&file.0, T + 600, 60);
        assert_eq!((back.count(), back.hold), (4, T + 3600));
        assert_eq!(back.times, hour.times);
        // An hour on, nothing of it.
        let later = Hour::read(&file.0, T + 3600 + 4, 60);
        assert_eq!(later.count(), 0);
    }

    /// What each song took is kept across a restart too, and an hour on is gone.
    #[test]
    fn a_songs_share_is_kept_across_a_restart() {
        let file = HourFile::new("songs");
        let mut hour = Hour::default();
        hour.add(T);
        hour.add_for("youtube:a", T + 1);
        hour.add_for("youtube:a", T + 1200);
        hour.add_for("spotify:track:b", T + 1300);
        assert!(hour.due(T + 1300));
        hour.write(&file.0);
        let back = Hour::read(&file.0, T + 1400, 60);
        assert_eq!((back.count(), back.count_for("youtube:a"), back.count_for("spotify:track:b")), (4, 2, 1));
        assert_eq!(back.songs, hour.songs);
        // The first of the song's is an hour old: only the second still counts.
        let later = Hour::read(&file.0, T + 1 + 3600, 60);
        assert_eq!((later.count(), later.count_for("youtube:a"), later.count_for("spotify:track:b")), (2, 1, 1));
        // A file of an hour without songs (as before) reads as none taken.
        std::fs::write(&file.0, r#"{"times":[3600000],"hold":0}"#).unwrap();
        let old = Hour::read(&file.0, T + 10, 60);
        assert_eq!((old.count(), old.songs.len()), (1, 0));
    }

    /// Every ask is written (a close forgets none), and a hold; asks that come while a
    /// write is on its way are written by it once it is done, not left for the next ask.
    #[test]
    fn every_ask_is_written_and_none_left_behind() {
        let mut hour = Hour::default();
        assert!(!hour.due(T));
        hour.add(T);
        assert!(hour.due(T));
        let mut held = Hour::default();
        held.hold_until(T + 3600);
        assert!(held.due(T));
        // One on its way, two more asked meanwhile: written after it, as it ends.
        let file = HourFile::new("meanwhile");
        let hourly = Hourly::new("", 60);
        hourly.with_file(None::<std::path::PathBuf>, T, |_, _| ());
        let taken = {
            let mut g = hourly.hour.lock().unwrap();
            let h = g.as_mut().unwrap();
            h.add(T);
            h.take_write()
        };
        hourly.with_file(Some(file.0.clone()), T + 1, |h, now| h.add(now));
        hourly.with_file(Some(file.0.clone()), T + 2, |h, now| h.add(now));
        assert!(Hour::read(&file.0, T + 3, 60).count() == 0, "nothing written while one is on its way");
        // The one on its way ends; what came meanwhile is written with it done.
        let (json, unsaved, held) = taken;
        assert!(save_hour(&file.0, &json));
        {
            let mut g = hourly.hour.lock().unwrap();
            g.as_mut().unwrap().written(true, (unsaved, held), T + 3);
        }
        hourly.with_file(Some(file.0.clone()), T + 3, |_, _| ());
        assert_eq!(Hour::read(&file.0, T + 4, 60).count(), 3);
    }

    /// A write that fails is not tried on every ask after it (each did, holding the
    /// lock): again after `RETRY_ASKS` more asks or `RETRY_WRITE` seconds. What it
    /// would have written is still written once the file can be.
    #[test]
    fn a_failed_write_is_tried_again_later_not_every_time() {
        let dir = HourFile::new("failing");
        // A folder where the file should be: every write fails.
        let file = dir.0.clone();
        std::fs::create_dir_all(&file).unwrap();
        let hourly = Hourly::new("", 60);
        let writes = || HOUR_WRITES.with(|n| n.get());
        let ask = |now: u64| hourly.with_file(Some(file.clone()), now, |h, now| h.add(now));
        let before = writes();
        ask(T);
        assert_eq!(writes() - before, 1, "the ask writes, and fails");
        // (Before, each of these wrote again.)
        for t in 0..RETRY_ASKS as u64 - 1 {
            ask(T + 10 + t);
        }
        assert_eq!(writes() - before, 1, "not tried on every ask after a failure");
        ask(T + 20);
        assert_eq!(writes() - before, 2, "tried again after four more");
        // A minute on, tried again with fewer.
        ask(T + 21 + RETRY_WRITE);
        assert_eq!(writes() - before, 3);
        // The folder gone, the next try writes everything counted.
        std::fs::remove_dir(&file).unwrap();
        ask(T + 22 + 2 * RETRY_WRITE);
        assert_eq!(writes() - before, 4);
        let back = Hour::read(&file, T + 30 + 2 * RETRY_WRITE, 60);
        assert_eq!(back.count(), 1 + RETRY_ASKS + 2);
        assert!(!hourly.with_file(Some(file.clone()), T + 23 + 2 * RETRY_WRITE, |h, now| h.due(now)));
    }

    /// Times ahead of now (the clock put back since) are left out, and a hold is never
    /// longer than an hour from now.
    #[test]
    fn an_hour_ignores_times_ahead_of_now() {
        let file = HourFile::new("future");
        std::fs::write(&file.0, format!(r#"{{"times":[{},{},{}],"hold":{}}}"#, T - 10, T + 5, T + 86_400, T + 86_400)).unwrap();
        let hour = Hour::read(&file.0, T, 60);
        assert_eq!(hour.times, [T - 10]);
        assert_eq!(hour.hold, T + 3600);
    }

    /// An allowance that keeps them (`keeping_later`): the clock put back, what was asked
    /// stays counted, in this run and after a start, and is over within the hour.
    #[test]
    fn a_clock_put_back_gives_no_fresh_hour_where_later_times_are_kept() {
        let file = HourFile::new("later");
        let path = || Some(file.0.clone());
        let count = |hourly: &Hourly, now: u64| hourly.with_file(path(), now, |hour, _| hour.count());
        let hourly = Hourly::keeping_later("", 20);
        for i in 0..20 {
            hourly.with_file(path(), T + i, |hour, now| hour.add(now));
        }
        assert_eq!(count(&hourly, T - 7_200), 20, "in this run");
        // (Kept as of then: a start later on doesn't begin their hour anew.)
        assert_eq!(count(&Hourly::keeping_later("", 20), T - 7_200 + 1_800), 20, "after a start");
        assert_eq!(count(&Hourly::keeping_later("", 20), T - 7_200 + 3_600), 0, "an hour on");
        // A file from before the clock was put back.
        std::fs::write(&file.0, format!(r#"{{"times":[{},{},{}],"hold":0}}"#, T - 10, T + 5, T + 86_400)).unwrap();
        assert_eq!(count(&Hourly::keeping_later("", 20), T), 3);
        // The others leave them out, as ever.
        std::fs::write(&file.0, format!(r#"{{"times":[{},{},{}],"hold":0}}"#, T - 10, T + 5, T + 86_400)).unwrap();
        assert_eq!(count(&Hourly::new("", 60), T), 1);
    }

    /// A file missing, damaged, of another shape or far too big is nothing asked.
    #[test]
    fn an_hour_from_a_damaged_or_missing_file_is_empty() {
        let file = HourFile::new("damaged");
        assert_eq!(Hour::read(&file.0, T, 60), Hour::default());
        for damaged in ["", "{\"times\":[1,2", "null", "[1,2,3]", r#"{"times":"x","hold":"y"}"#, r#"{"times":[-1,"a",1.5]}"#] {
            std::fs::write(&file.0, damaged).unwrap();
            assert_eq!(Hour::read(&file.0, T, 60), Hour::default(), "{damaged}");
        }
        let huge = format!(r#"{{"times":[{}],"hold":0}}"#, vec![T.to_string(); 5_000].join(","));
        assert!(huge.len() as u64 > LARGEST_FILE);
        std::fs::write(&file.0, huge).unwrap();
        assert_eq!(Hour::read(&file.0, T, 60), Hour::default());
    }

    /// No more than the allowance's number is kept, the newest, however many the file
    /// says, so what is written stays small.
    #[test]
    fn an_hour_keeps_no_more_than_its_number() {
        let file = HourFile::new("bound");
        let times: Vec<String> = (0..500u64).map(|i| (T - 3000 + i).to_string()).collect();
        std::fs::write(&file.0, format!(r#"{{"times":[{}],"hold":0}}"#, times.join(","))).unwrap();
        let mut hour = Hour::read(&file.0, T, 60);
        assert_eq!(hour.count(), 60);
        assert_eq!((hour.times[0], hour.times[59]), (T - 3000 + 440, T - 3000 + 499));
        hour.write(&file.0);
        assert!(std::fs::metadata(&file.0).unwrap().len() < 1024);
    }

    /// A test run on the internet has a budget of requests for each service: 30 when
    /// it names none, and the request after the last allowed is refused.
    #[test]
    fn a_test_run_on_the_internet_has_a_budget_of_requests() {
        let line = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(budget_of(&line(&["noobify.exe", "--offscreen", "--net"])), NET_BUDGET);
        assert_eq!(budget_of(&line(&["noobify.exe", "--offscreen", "--net", "--net-budget", "12"])), 12);
        assert_eq!(budget_of(&line(&["noobify.exe", "--net-budget", "many"])), NET_BUDGET, "not a number: the usual one");
        assert_eq!(budget_of(&line(&["noobify.exe", "--net-budget"])), NET_BUDGET);
        assert!(!spent(0, 30) && !spent(29, 30) && spent(30, 30) && spent(31, 30));
        assert!(spent(0, 0), "a budget of none lets nothing out");
        // (The tests themselves are sealed another way, and have none.)
        assert!(!budget_spent("YouTube"));
    }
}
