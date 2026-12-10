//! Whether this PC can reach the internet: one state that everything asking the web
//! consults, so being offline is learned once and acted on everywhere alike.
//!
//! It is learned from what noobify asks anyway (`failed`, `reached`): a request that
//! can't find its site's address, or can't reach it, is one failure; two on two
//! different sites within `PAIR` and noobify takes the PC as offline (one site down is
//! that site's trouble, not the PC's). One request that gets through and it is online.
//! While offline nothing goes out (`http`'s lookups, the services' gates, Spotify's
//! session and the relay all ask `up` first), but for the check of noobify's own
//! (`probe`, see `Machine::probe_due`): Windows' own test page, never YouTube, Spotify,
//! SoundCloud or the relay. A request that reached something other than what it asked
//! for (a hotel's or a train's sign-in page in its place) says the network wants a
//! sign-in: `Captive`, its own state, as nothing gets through until then either.
//! What Windows says of the connection (`listen`) is heard too, but taken at its word
//! only for no network at all; otherwise it is a reason to check (`windows_says`).
//!
//! Back online, what waited is let go only once the connection has held a while
//! (`SETTLE`), so a flaky one doesn't set everything going and stop it again.
//!
//! "Work offline" (Settings) keeps noobify off the internet whatever the network does.
//! A test run sealed off the network (`sealed`) refuses every site but this PC's own,
//! quietly: it doesn't say it is offline. And `--pretend-offline` (developer builds)
//! acts out being offline for working on all this without unplugging anything.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Where noobify stands with the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Up,
    /// The PC can't reach the internet.
    Down,
    /// The network wants a sign-in (a captive portal) before anything gets through.
    Captive,
    /// "Work offline" is on: noobify stays off the internet by choice.
    WorkingOffline,
}

impl State {
    fn code(self) -> u8 {
        match self {
            State::Up => 0,
            State::Down => 1,
            State::Captive => 2,
            State::WorkingOffline => 3,
        }
    }

    fn from_code(c: u8) -> State {
        match c {
            1 => State::Down,
            2 => State::Captive,
            3 => State::WorkingOffline,
            _ => State::Up,
        }
    }
}

/// What a request that failed says of the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The site's address couldn't be found, or it couldn't be reached at all.
    Unreachable,
    /// Something else answered in its place (a certificate not the site's): a network
    /// that wants a sign-in, likely.
    Captive,
}

/// Why something wasn't asked, said the same everywhere.
pub const OFFLINE: &str = concat!(crate::os::this_pc_cap!(), " is offline");

/// What a control that can't work offline says when pointed at.
pub const NEEDS: &str = "Needs the internet";

/// Two failures on two sites within this (ms) and the PC is taken as offline.
pub const PAIR: u64 = 15_000;
/// Online this long without a failure, what waited is let go (ms).
pub const SETTLE: u64 = 10_000;
/// A change Windows tells of is checked this long after (ms): it tells several at once.
pub const DEBOUNCE: u64 = 3_000;
/// While offline, checked again after these (ms), then every `PROBE_MOST`.
pub const PROBES: [u64; 3] = [30_000, 60_000, 120_000];
pub const PROBE_MOST: u64 = 300_000;

/// The state as learned, on a clock given to it (ms, any start), so tests can drive it.
#[derive(Debug)]
pub struct Machine {
    state: State,
    /// When `state` last changed.
    since: u64,
    /// Recent failures: the site, when, and what kind.
    failures: Vec<(String, u64, Failure)>,
    /// Online, and held `SETTLE` since: what waited has been let go.
    settled: bool,
    /// While offline, when noobify checks for itself next, and how many checks came
    /// to nothing so far.
    probe_at: Option<u64>,
    probes: usize,
    /// What Windows last said of the connection, if it says (see `windows_says`).
    windows: Option<Level>,
}

/// What Windows says of the connection (its "connectivity hint").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Level {
    /// It can't tell, or doesn't say.
    Unknown,
    /// No network at all.
    None,
    /// A network, but (it thinks) not the internet.
    Local,
    Internet,
    /// The internet, held back: most often a network that wants a sign-in.
    Constrained,
}

/// What changed, for what waits on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Offline (or a sign-in wanted) from now.
    Gone,
    /// Back online and held a while: what waited may go.
    Back,
}

impl Machine {
    pub fn new(now: u64) -> Machine {
        Machine { state: State::Up, since: now, failures: Vec::new(), settled: true, probe_at: None, probes: 0, windows: None }
    }

    pub fn state(&self) -> State {
        self.state
    }

    fn set(&mut self, state: State, now: u64) -> Option<Event> {
        if self.state == state {
            return None;
        }
        let was = self.state;
        (self.state, self.since) = (state, now);
        if state == State::Up {
            self.settled = false;
            (self.probe_at, self.probes) = (None, 0);
            self.failures.clear();
            None
        } else {
            self.probe_at = Some(now + PROBES[0]);
            self.probes = 0;
            (was == State::Up).then_some(Event::Gone)
        }
    }

    /// A request to `host` failed as `how`. What changed, if anything.
    pub fn failed(&mut self, host: &str, how: Failure, now: u64) -> Option<Event> {
        self.failures.retain(|(h, at, _)| now.saturating_sub(*at) < PAIR && h != host);
        self.failures.push((host.to_owned(), now, how));
        if self.state != State::Up {
            return None;
        }
        // Online but not yet settled, one failure is enough: it was a flaky return.
        if self.failures.len() < 2 && self.settled {
            return None;
        }
        let captive = self.failures.iter().filter(|f| f.2 == Failure::Captive).count() * 2 > self.failures.len();
        self.set(if captive { State::Captive } else { State::Down }, now)
    }

    /// A request to the internet got through. What changed, if anything.
    pub fn reached(&mut self, now: u64) -> Option<Event> {
        self.failures.clear();
        self.set(State::Up, now)
    }

    /// The network wants a sign-in, as noobify's own check found.
    pub fn captive(&mut self, now: u64) -> Option<Event> {
        let e = self.set(State::Captive, now);
        self.probe_next(now);
        e
    }

    /// noobify's own check came back with nothing.
    pub fn no_answer(&mut self, now: u64) -> Option<Event> {
        let e = self.set(State::Down, now);
        self.probe_next(now);
        e
    }

    /// Windows says the network changed (without saying how): checked shortly, if offline.
    pub fn hint(&mut self, now: u64) {
        if self.state != State::Up {
            self.probe_at = Some(now + DEBOUNCE);
            self.probes = 0;
        }
    }

    /// What Windows says of the connection (`Level`), at the start (`first`: checked at
    /// once) or as it changes (checked after `DEBOUNCE`: it tells several at once). What
    /// changed, if anything.
    ///
    /// Only no network at all is taken at its word. Anything else is a reason to check,
    /// not proof: "local network only" is what Windows says of many a VPN that reaches
    /// the internet fine, and "internet" of a network that wants a sign-in; noobify's
    /// own check settles it, and a check that got through holds over Windows' word until
    /// Windows says something new (the same said again is not news).
    pub fn windows_says(&mut self, level: Level, first: bool, now: u64) -> Option<Event> {
        if self.windows == Some(level) {
            return None;
        }
        self.windows = Some(level);
        let soon = if first { now } else { now + DEBOUNCE };
        match level {
            Level::None => {
                let e = self.set(State::Down, now);
                self.probe_at = Some(soon.max(now + PROBES[0]));
                e
            }
            // Checked even while online: it may be gone, or want a sign-in.
            Level::Local | Level::Constrained => {
                (self.probe_at, self.probes) = (Some(soon), 0);
                None
            }
            Level::Internet | Level::Unknown => {
                if self.state != State::Up {
                    (self.probe_at, self.probes) = (Some(soon), 0);
                }
                None
            }
        }
    }

    fn probe_next(&mut self, now: u64) {
        let wait = PROBES.get(self.probes).copied().unwrap_or(PROBE_MOST);
        self.probes += 1;
        self.probe_at = Some(now + wait);
    }

    /// Whether noobify's own check is due (taken: the next is put off until it answers).
    /// Online, only when Windows' word asked for one (see `windows_says`).
    pub fn probe_due(&mut self, now: u64) -> bool {
        if !self.probe_at.is_some_and(|at| now >= at) {
            return false;
        }
        self.probe_at = None;
        true
    }

    /// noobify goes back on the internet after keeping off it (Work offline turned off,
    /// a pretended spell over): online, what waited goes once it holds; offline, it is
    /// checked shortly.
    pub fn returned(&mut self, now: u64) {
        if self.state == State::Up {
            (self.settled, self.since) = (false, now);
        } else {
            self.hint(now);
        }
    }

    /// The listener turned Work offline off: online, `Back` at once (nothing waits for
    /// it to hold); offline, it is checked shortly, as for any return.
    pub fn resumed(&mut self, now: u64) -> Option<Event> {
        if self.state == State::Up {
            (self.settled, self.since) = (true, now);
            return Some(Event::Back);
        }
        self.hint(now);
        None
    }

    /// Time passing: `Back` once online has held `SETTLE`.
    pub fn tick(&mut self, now: u64) -> Option<Event> {
        if self.state == State::Up && !self.settled && now.saturating_sub(self.since) >= SETTLE {
            self.settled = true;
            return Some(Event::Back);
        }
        None
    }
}

// ---- The state of this run.

/// The state everything reads, kept apart for a cheap look (`State::code`).
static NOW: AtomicU8 = AtomicU8::new(0);
static WORKING_OFFLINE: AtomicBool = AtomicBool::new(false);
static MACHINE: Mutex<Option<Machine>> = Mutex::new(None);
/// Rung at every change, for what waits on the internet (`wait_turn`).
static CHANGED: Condvar = Condvar::new();
static CHANGED_LOCK: Mutex<u64> = Mutex::new(0);

/// ms since this run began: the machine's clock.
fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

fn with<R>(f: impl FnOnce(&mut Machine) -> R) -> R {
    let mut m = MACHINE.lock().unwrap_or_else(|e| e.into_inner());
    f(m.get_or_insert_with(|| Machine::new(now_ms())))
}

/// Whether requests to the internet may go out now: online, not working offline, not
/// pretending otherwise. (A sealed run refuses them besides, see `allows`.)
pub fn up() -> bool {
    #[cfg(test)]
    if OFFLINE_HERE.get() {
        return false;
    }
    NOW.load(Ordering::Relaxed) == 0
}

/// Where noobify stands with the internet, as shown.
pub fn state() -> State {
    State::from_code(NOW.load(Ordering::Relaxed))
}

/// What the player bar's chip says while noobify is off the internet, and what it
/// says when pointed at; nothing while it is on. (A sealed test run is never put off
/// it by what it can't reach, see `failed`, so it shows none unless pretending.)
pub fn chip() -> Option<(&'static str, &'static str)> {
    match state() {
        State::Up => None,
        State::Down => Some(("Offline", concat!(crate::os::this_pc_cap!(), " is offline. Songs on ", crate::os::this_pc!(), " and downloaded songs play; the rest are passed over until it's back online."))),
        State::Captive => Some(("Network sign-in", concat!("This network wants you to sign in (in a browser) before it lets anything through. Songs on ", crate::os::this_pc!(), " and downloaded songs play meanwhile."))),
        State::WorkingOffline => Some(("Working offline", concat!("Working offline: only songs on ", crate::os::this_pc!(), " and downloaded songs play. Click to change it in Settings."))),
    }
}

/// Whether a request to `host` may go out: this PC's own always; the internet only while
/// `up`, and never from a sealed run.
pub fn allows(host: &str) -> bool {
    #[cfg(test)]
    if OFFLINE_HERE.get() {
        return loopback(host) && !LOOPBACK_REFUSED_HERE.get();
    }
    loopback(host) || (up() && !sealed())
}

// A test acting out being offline on its own thread only (see `offline_here`): the
// state of the run is shared by every test at once.
#[cfg(test)]
thread_local!(static OFFLINE_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// This test thread's requests are refused as if offline.
#[cfg(test)]
pub fn offline_here() {
    OFFLINE_HERE.set(true);
}

// (This PC's own too, for a test whose stand-in for a site is this PC: see
// `http::tests`.)
#[cfg(test)]
thread_local!(static LOOPBACK_REFUSED_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Offline on this test thread, this PC's own addresses are refused too.
#[cfg(test)]
pub fn refuse_loopback_here() {
    LOOPBACK_REFUSED_HERE.set(true);
}

/// Whether `host` (a name or an address, with or without its port) is this PC.
pub fn loopback(host: &str) -> bool {
    let h = host.trim_start_matches('[');
    let h = h.split(']').next().unwrap_or(h);
    let h = if h.matches(':').count() == 1 { h.split(':').next().unwrap_or(h) } else { h };
    h.eq_ignore_ascii_case("localhost") || h.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
thread_local! {
    /// A test's own thread taken as a sealed run (see `sealed`), for the code it calls.
    pub(crate) static SEALED_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether this is a test run (`--offscreen`) that may not reach YouTube, SoundCloud
/// and the rest: none may unless started with `--net`, so tests and screenshots never
/// spend the PC's standing with them (one refused test run limits the player too).
/// Sealed runs refuse quietly: they don't say they are offline.
pub(crate) fn sealed() -> bool {
    #[cfg(test)]
    if SEALED_HERE.with(|s| s.get()) {
        return true;
    }
    static SEALED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SEALED.get_or_init(|| crate::offscreen() && !crate::args::all().any(|a| a == "--net"))
}

/// Works the state out again and tells what waits when it changed.
fn refresh(event: Option<Event>) {
    let real = with(|m| m.state());
    let state = if WORKING_OFFLINE.load(Ordering::Relaxed) {
        State::WorkingOffline
    } else {
        pretended(now_ms()).unwrap_or(real)
    };
    let was = State::from_code(NOW.swap(state.code(), Ordering::Relaxed));
    let mut told = was != state;
    if was != state {
        crate::trace(&format!("net: {was:?} -> {state:?}"));
        if was == State::Up {
            *LET_GO.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
    // (Back is told once it has held, whichever way it came back.)
    if event == Some(Event::Back) && state == State::Up {
        crate::trace("net: back, and held: what waited goes, in turn");
        *LET_GO.lock().unwrap_or_else(|e| e.into_inner()) = Some(now_ms());
        RETURNS.fetch_add(1, Ordering::Relaxed);
        told = true;
    }
    if told {
        *CHANGED_LOCK.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        CHANGED.notify_all();
        crate::remote::repaint();
    }
}

/// What waits for the internet, in the order it is let go once back and held a while
/// (`SETTLE`), a `TURN` apart: the song playing or next first, as it is what is heard;
/// then Spotify's sign-in, renewed before the party that may stream from it; downloads;
/// Up next's songs; the page on screen; Last.fm's scrobbles; lyrics and covers.
/// (YouTube's own checks keep their own schedule: none are made up for.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Playing,
    Spotify,
    Party,
    Downloads,
    Autoplay,
    Page,
    Scrobbles,
    Lyrics,
}

/// Between one turn and the next (ms).
pub const TURN: u64 = 1_000;

/// When what waited was let go last (ms on the run's clock: 0, from the start, when the
/// run began online); None from going offline until back and held.
static LET_GO: Mutex<Option<u64>> = Mutex::new(Some(0));
/// How many times what waited was let go, for what acts once each time (`wait_back`).
static RETURNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether `turn` comes, what waited being let go at `let_go` (see `LET_GO`).
fn turn_come(let_go: Option<u64>, turn: Turn, now: u64) -> bool {
    // (0: online from the start, when nothing waited. Never a return: one holds `SETTLE` first.)
    let_go.is_some_and(|at| at == 0 || now >= at + turn as u64 * TURN)
}

/// Whether what waits its `turn` for the internet may go now: online, and (after being
/// offline) back for a while and its turn come.
pub fn may(turn: Turn) -> bool {
    up() && turn_come(*LET_GO.lock().unwrap_or_else(|e| e.into_inner()), turn, now_ms())
}

/// Waits until `turn` may go (`may`), at most `most`. Whether it may.
pub fn wait_turn(turn: Turn, most: Duration) -> bool {
    let until = std::time::Instant::now() + most;
    let mut seen = CHANGED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    while !may(turn) {
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return false;
        }
        // (Turns come by the clock, not by a change: looked at every quarter second.)
        seen = CHANGED.wait_timeout(seen, left.min(Duration::from_millis(250))).unwrap_or_else(|e| e.into_inner()).0;
    }
    true
}

/// How many times what waited was let go so far (see `wait_back`).
pub fn returns() -> u64 {
    RETURNS.load(Ordering::Relaxed)
}

/// Waits for the next return after the one `seen` (from `returns`), then for `turn`:
/// for what is done once each time this PC is back. Keeps `seen` up to date.
pub fn wait_back(turn: Turn, seen: &mut u64) {
    loop {
        let now = returns();
        if now > *seen && wait_turn(turn, Duration::from_secs(60)) {
            *seen = returns();
            return;
        }
        let mut lock = CHANGED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if returns() == *seen {
            lock = CHANGED.wait_timeout(lock, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner()).0;
        }
        drop(lock);
    }
}

/// A request to `host` failed as `how`. (Nothing is learned in a test run: its
/// failures are its own refusals.)
pub fn failed(host: &str, how: Failure) {
    if loopback(host) || sealed() || cfg!(test) {
        return;
    }
    crate::trace(&format!("net: {host} unreachable ({how:?})"));
    let e = with(|m| m.failed(host, how, now_ms()));
    refresh(e);
}

/// A request to `host` got through.
pub fn reached(host: &str) {
    if loopback(host) || sealed() || cfg!(test) {
        return;
    }
    let (e, changed) = with(|m| got_through(m, now_ms()));
    if changed {
        refresh(e);
    }
}

/// A request to the internet got through, told to `m`: (what changed, whether the
/// state did). Told while online too: a site that failed just before is then that
/// site's trouble, not half of a pair with the next one to fail (`Machine::failed`),
/// or two sites down with everything else answering between them would be taken as
/// the PC offline, and songs passed over until noobify's own check said otherwise.
fn got_through(m: &mut Machine, now: u64) -> (Option<Event>, bool) {
    let was = m.state();
    let e = m.reached(now);
    (e, was != m.state())
}

/// What an error on the way to a site says of the connection, if anything: its address
/// not found, the network or the host unreachable, or no answer in time.
pub fn io_failure(e: &std::io::Error) -> Option<Failure> {
    use std::io::ErrorKind as K;
    // WSAHOST_NOT_FOUND, WSATRY_AGAIN, WSAENETUNREACH, WSAEHOSTUNREACH, WSAETIMEDOUT,
    // WSAENETDOWN.
    let wsa = e.raw_os_error().is_some_and(|c| [11001, 11002, 10051, 10065, 10060, 10050].contains(&c));
    (wsa || matches!(e.kind(), K::TimedOut | K::HostUnreachable | K::NetworkUnreachable | K::NetworkDown)).then_some(Failure::Unreachable)
}

/// `io_failure`, for what ureq says.
pub fn ureq_failure(e: &ureq::Error) -> Option<Failure> {
    match e {
        ureq::Error::Io(e) => io_failure(e),
        ureq::Error::Timeout(_) | ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => Some(Failure::Unreachable),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => Some(Failure::Captive),
        _ => None,
    }
}

/// Whether what a program said (yt-dlp, Spotify's session) means the PC couldn't reach
/// the internet at all.
pub fn offline_words(said: &str) -> bool {
    let s = said.to_lowercase();
    ["getaddrinfo failed", "failed to resolve", "name or service not known", "temporary failure in name resolution", "network is unreachable", "no route to host", "errno 11001", "errno 11002", "os error 11001", "os error 11002", "no such host is known"].iter().any(|w| s.contains(w))
}

/// "Work offline" (Settings): on, noobify stays off the internet until it is off.
pub fn work_offline(on: bool) {
    if WORKING_OFFLINE.swap(on, Ordering::Relaxed) == on {
        return;
    }
    crate::trace(&format!("net: working offline {}", if on { "on" } else { "off" }));
    // Turned off by the listener: what waited goes at once if online. (The wait for a
    // connection to hold is for one that came back by itself, not for their own switch.)
    let back = if on { None } else { with(|m| m.resumed(now_ms())) };
    refresh(back);
}

/// Whether "Work offline" is on.
pub fn working_offline() -> bool {
    WORKING_OFFLINE.load(Ordering::Relaxed)
}

// ---- noobify's own check, while offline.

/// What Windows itself asks to tell whether the PC is online (its "network connectivity
/// status indicator"): never YouTube, Spotify, SoundCloud or the relay.
pub const PROBE_URL: &str = "http://www.msftconnecttest.com/connecttest.txt";
/// What it answers when the internet is really there.
const PROBE_SAYS: &str = "Microsoft Connect Test";

/// What the check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probed {
    Online,
    /// Something else answered: a network wanting a sign-in.
    Captive,
    NoAnswer,
}

/// What an answer to the check says: the page as it should be, or something else's
/// (a sign-in page, a redirect to one).
pub fn judge(answer: Option<(u16, &str)>) -> Probed {
    match answer {
        None => Probed::NoAnswer,
        Some((200, body)) if body.trim() == PROBE_SAYS => Probed::Online,
        Some(_) => Probed::Captive,
    }
}

/// Asks Windows' test page once.
fn probe() -> Probed {
    let answer = crate::http::probe_agent().get(PROBE_URL).call().ok().and_then(|mut r| {
        let status = r.status().as_u16();
        r.body_mut().with_config().limit(64 * 1024).read_to_string().ok().map(|body| (status, body))
    });
    judge(answer.as_ref().map(|(s, b)| (*s, b.as_str())))
}

// ---- What Windows says.

/// Windows said `level` (at the start, `first`).
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_said(level: Level, first: bool) {
    crate::trace(&format!("net: Windows says {level:?}"));
    let e = with(|m| m.windows_says(level, first, now_ms()));
    refresh(e);
}

/// The system said the network changed, without saying how (older Windows; macOS and
/// Linux, see `listen` there): a reason to check.
fn windows_changed() {
    with(|m| m.hint(now_ms()));
}

/// Listens to what Windows says of the connection: its connectivity hint (Windows 10
/// 2004 on), read now and heard as it changes; on older Windows, which has none, a
/// network interface changing is a reason to check. What it says at the start is read
/// and traced in a test run too, but acted on only in a real one.
#[cfg(windows)]
fn listen(act: bool) {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, NotifyIpInterfaceChange};
    use windows_sys::Win32::Networking::WinSock::{AF_UNSPEC, NL_NETWORK_CONNECTIVITY_HINT};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

    type Get = unsafe extern "system" fn(*mut NL_NETWORK_CONNECTIVITY_HINT) -> u32;
    type Callback = unsafe extern "system" fn(*const c_void, NL_NETWORK_CONNECTIVITY_HINT);
    type Notify = unsafe extern "system" fn(Option<Callback>, *const c_void, bool, *mut HANDLE) -> u32;

    fn level(h: &NL_NETWORK_CONNECTIVITY_HINT) -> Level {
        match h.ConnectivityLevel {
            1 => Level::None,
            2 => Level::Local,
            3 => Level::Internet,
            4 => Level::Constrained,
            _ => Level::Unknown,
        }
    }
    unsafe extern "system" fn heard(_: *const c_void, h: NL_NETWORK_CONNECTIVITY_HINT) {
        windows_said(level(&h), false);
    }
    unsafe extern "system" fn changed(_: *const c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
        windows_changed();
    }

    // (Looked up, not linked: an older Windows without them would not start at all.)
    let lib = unsafe { LoadLibraryExW(windows_sys::w!("iphlpapi.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    let find = |name: &[u8]| if lib.is_null() { None } else { unsafe { GetProcAddress(lib, name.as_ptr()) } };
    let (get, notify) = (find(b"GetNetworkConnectivityHint\0"), find(b"NotifyNetworkConnectivityHintChange\0"));
    let mut handle: HANDLE = std::ptr::null_mut();
    if let (Some(get), Some(notify)) = (get, notify) {
        let (get, notify): (Get, Notify) = unsafe { (std::mem::transmute(get), std::mem::transmute(notify)) };
        let mut h: NL_NETWORK_CONNECTIVITY_HINT = unsafe { std::mem::zeroed() };
        let now = if unsafe { get(&mut h) } == 0 { level(&h) } else { Level::Unknown };
        if !act {
            crate::trace(&format!("net: Windows says {now:?} (not acted on: a test run)"));
            return;
        }
        windows_said(now, true);
        // (Kept for the whole run: never cancelled.)
        let r = unsafe { notify(Some(heard), std::ptr::null(), false, &mut handle) };
        if r != 0 {
            crate::trace(&format!("net: Windows' connectivity changes not heard ({r})"));
        }
    } else if act {
        let r = unsafe { NotifyIpInterfaceChange(AF_UNSPEC, Some(changed), std::ptr::null(), false, &mut handle) };
        crate::trace(&format!("net: no connectivity hint on this Windows; interface changes {}", if r == 0 { "heard" } else { "not heard" }));
    }
}

/// Listens for the network changing (macOS, Linux): the system's own feed of changes
/// to its interfaces, addresses and routes, which any program may read (Linux: a
/// netlink socket; macOS: a routing socket). It says that something changed, not
/// whether the internet is there: each change is a reason to check, as on an older
/// Windows. Without the feed, a connection lost or back is still found as before, by
/// what fails and by noobify's own check. Not listened to in a test run.
#[cfg(unix)]
fn listen(act: bool) {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    if !act {
        return;
    }
    #[cfg(target_os = "macos")]
    let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
    #[cfg(not(target_os = "macos"))]
    let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_ROUTE) };
    if fd < 0 {
        crate::trace(&format!("net: network changes are not heard ({})", std::io::Error::last_os_error()));
        return;
    }
    // SAFETY: just made, and no one else's.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    #[cfg(target_os = "macos")]
    unsafe {
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Links going up and down, addresses given and taken, routes changing.
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        addr.nl_groups = (libc::RTMGRP_LINK | libc::RTMGRP_IPV4_IFADDR | libc::RTMGRP_IPV6_IFADDR | libc::RTMGRP_IPV4_ROUTE | libc::RTMGRP_IPV6_ROUTE) as u32;
        // SAFETY: the address is a `sockaddr_nl`, of the size said.
        if unsafe { libc::bind(fd.as_raw_fd(), (&addr as *const libc::sockaddr_nl).cast(), std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t) } != 0 {
            crate::trace(&format!("net: network changes are not heard ({})", std::io::Error::last_os_error()));
            return;
        }
    }
    let started = std::thread::Builder::new().name("net-watch".into()).spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            // SAFETY: read into a buffer of the size said.
            let n = unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            // (Linux says so when changes came faster than they were read: a change too.)
            if n <= 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOBUFS) {
                crate::trace("net: network changes are no longer heard");
                return;
            }
            // One change is many messages: they are let arrive, and count as one.
            std::thread::sleep(Duration::from_millis(300));
            while unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) } > 0 {}
            windows_changed();
        }
    });
    crate::trace(&format!("net: network changes {}", if started.is_ok() { "heard" } else { "not heard" }));
}

#[cfg(not(any(windows, unix)))]
fn listen(_act: bool) {}

// ---- Pretending (developer builds): `--pretend-offline` with a timetable of seconds
// from the start, offline within each range ("0-30,90-": the first half minute, and
// from a minute and a half on), or `captive` (a sign-in wanted, all along); alone,
// offline all along. A test can also pretend from now on for a while (`pretend_for`).

/// Each range (ms from the start, the end `None` for for ever), and whether captive.
static PRETEND: Mutex<Vec<(u64, Option<u64>, State)>> = Mutex::new(Vec::new());

/// The timetable `spec` says, as `PRETEND` keeps it.
fn timetable(spec: &str) -> Vec<(u64, Option<u64>, State)> {
    let spec = spec.trim();
    if spec.is_empty() || spec.starts_with("--") {
        return vec![(0, None, State::Down)];
    }
    if spec.eq_ignore_ascii_case("captive") {
        return vec![(0, None, State::Captive)];
    }
    spec.split(',')
        .filter_map(|part| {
            let (from, to) = part.trim().split_once('-')?;
            let from = from.trim().parse::<u64>().ok()? * 1000;
            let to = if to.trim().is_empty() { None } else { Some(to.trim().parse::<u64>().ok()? * 1000) };
            Some((from, to, State::Down))
        })
        .collect()
}

/// What is pretended at `now` (ms from the start), if anything.
fn pretended(now: u64) -> Option<State> {
    PRETEND.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(from, to, _)| now >= *from && to.is_none_or(|t| now < t)).map(|p| p.2)
}

/// Pretends the PC is offline from now for `secs` (a test's `offline`, see `e2e`).
#[cfg(feature = "e2e")]
pub fn pretend_for(secs: u64) {
    let now = now_ms();
    PRETEND.lock().unwrap_or_else(|e| e.into_inner()).push((now, Some(now + secs * 1000), State::Down));
    crate::trace(&format!("net: pretending to be offline for {secs} s"));
    refresh(None);
}

/// Starts keeping the state: `--pretend-offline` read, and the keeper that tells when
/// a return has held and checks for itself while offline (see `probe`).
pub fn start(work_offline_on: bool) {
    let args: Vec<String> = crate::args::all().collect();
    if let Some(i) = args.iter().position(|a| a == "--pretend-offline") {
        let list = timetable(args.get(i + 1).map_or("", String::as_str));
        crate::trace(&format!("net: pretending {list:?}"));
        *PRETEND.lock().unwrap_or_else(|e| e.into_inner()) = list;
    }
    WORKING_OFFLINE.store(work_offline_on, Ordering::Relaxed);
    refresh(None);
    // (Offline at the start, it shows at once: nothing waits on a connection first.)
    listen(!sealed() && !cfg!(test));
    crate::pool::spawn(|| {
        let mut was_pretended = None;
        loop {
            let now = now_ms();
            let e = with(|m| m.tick(now));
            // A pretended spell over is a return like any other: it settles first.
            let pretend = pretended(now);
            if was_pretended.is_some() && pretend.is_none() {
                with(|m| m.returned(now));
            }
            was_pretended = pretend;
            refresh(e);
            // (Never from a test run, while working offline, or while pretending.)
            let may_probe = !sealed() && !cfg!(test) && !working_offline() && pretend.is_none();
            if may_probe && with(|m| m.probe_due(now)) {
                crate::pool::spawn(|| {
                    let found = probe();
                    crate::trace(&format!("net: checked {PROBE_URL}: {found:?}"));
                    let now = now_ms();
                    let e = with(|m| match found {
                        Probed::Online => m.reached(now),
                        Probed::Captive => m.captive(now),
                        Probed::NoAnswer => m.no_answer(now),
                    });
                    refresh(e);
                });
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_site_failing_is_its_own_trouble_two_are_the_pcs() {
        let mut m = Machine::new(0);
        assert_eq!(m.failed("lrclib.net", Failure::Unreachable, 1_000), None);
        assert_eq!(m.failed("lrclib.net", Failure::Unreachable, 2_000), None, "the same site twice is still one site");
        assert_eq!(m.state(), State::Up);
        assert_eq!(m.failed("api.deezer.com", Failure::Unreachable, 3_000), Some(Event::Gone));
        assert_eq!(m.state(), State::Down);
    }

    /// Two sites failing with another answering between them: the internet is there,
    /// each failure its own site's trouble. (Online, a request that got through was
    /// not told at all, so the two made a pair.)
    #[test]
    fn a_request_that_got_through_between_two_failures_keeps_it_online() {
        let mut m = Machine::new(0);
        assert_eq!(m.failed("lrclib.net", Failure::Unreachable, 1_000), None);
        assert_eq!(got_through(&mut m, 2_000), (None, false), "online before and after: nothing to tell");
        assert_eq!(m.failed("api.deezer.com", Failure::Unreachable, 3_000), None);
        assert_eq!(m.state(), State::Up);
        // Nothing got through between the next two: the PC's trouble, as before.
        assert_eq!(m.failed("lrclib.net", Failure::Unreachable, 4_000), Some(Event::Gone));
        // Offline, the first to get through is a change, told.
        assert_eq!(got_through(&mut m, 9_000), (None, true));
        assert_eq!(m.state(), State::Up);
    }

    #[test]
    fn failures_far_apart_are_not_a_pair() {
        let mut m = Machine::new(0);
        m.failed("a.com", Failure::Unreachable, 0);
        assert_eq!(m.failed("b.com", Failure::Unreachable, PAIR + 1), None);
        assert_eq!(m.state(), State::Up);
    }

    #[test]
    fn one_success_is_online_and_what_waited_goes_once_it_held() {
        let mut m = Machine::new(0);
        m.failed("a.com", Failure::Unreachable, 0);
        m.failed("b.com", Failure::Unreachable, 1);
        assert_eq!(m.reached(5_000), None);
        assert_eq!(m.state(), State::Up);
        assert_eq!(m.tick(5_000 + SETTLE - 1), None);
        assert_eq!(m.tick(5_000 + SETTLE), Some(Event::Back));
        assert_eq!(m.tick(5_000 + SETTLE + 1), None, "told once");
    }

    /// Turning Work offline off is the listener's own doing: online, what waited goes
    /// at once, with no wait for the connection to hold.
    #[test]
    fn turning_work_offline_off_lets_what_waited_go_at_once() {
        let mut m = Machine::new(0);
        assert_eq!(m.resumed(60_000), Some(Event::Back));
        assert_eq!(m.tick(60_000 + SETTLE), None, "told once, not again after the settle");
        // Offline, nothing is let go: it is checked again shortly.
        let mut m = Machine::new(0);
        m.failed("a.com", Failure::Unreachable, 0);
        m.failed("b.com", Failure::Unreachable, 1);
        assert_ne!(m.state(), State::Up);
        assert_eq!(m.resumed(5_000), None);
    }

    #[test]
    fn a_flaky_return_goes_down_again_at_the_first_failure() {
        let mut m = Machine::new(0);
        m.failed("a.com", Failure::Unreachable, 0);
        m.failed("b.com", Failure::Unreachable, 1);
        m.reached(5_000);
        assert_eq!(m.failed("a.com", Failure::Unreachable, 6_000), Some(Event::Gone));
        assert_eq!(m.tick(5_000 + SETTLE), None, "nothing let go");
    }

    #[test]
    fn mostly_certificates_not_the_sites_is_a_network_wanting_a_sign_in() {
        let mut m = Machine::new(0);
        m.failed("a.com", Failure::Captive, 0);
        m.failed("b.com", Failure::Captive, 10);
        assert_eq!(m.state(), State::Captive);
    }

    #[test]
    fn checks_while_offline_come_further_apart() {
        let mut m = Machine::new(0);
        m.failed("a.com", Failure::Unreachable, 0);
        m.failed("b.com", Failure::Unreachable, 0);
        assert!(!m.probe_due(PROBES[0] - 1));
        assert!(m.probe_due(PROBES[0]));
        assert!(!m.probe_due(PROBES[0] + 1), "one at a time");
        let mut at = PROBES[0];
        for wait in PROBES.into_iter().chain([PROBE_MOST, PROBE_MOST]) {
            m.no_answer(at);
            assert!(!m.probe_due(at + wait - 1));
            assert!(m.probe_due(at + wait));
            at += wait;
        }
        // Windows telling of a change: checked shortly.
        m.no_answer(at);
        m.hint(at + 5);
        assert!(m.probe_due(at + 5 + DEBOUNCE));
        // Online, nothing is checked.
        m.reached(at + 10_000);
        m.hint(at + 10_000);
        assert!(!m.probe_due(at + 10_000 + PROBE_MOST));
    }

    /// Being offline is kept to where requests start: every web client is made in
    /// `http` (whose lookups refuse the internet while offline), and the relay is
    /// connected to in one place (`along::connect_why`, which asks first). A client made
    /// anywhere else would go round them.
    #[test]
    fn every_request_starts_where_offline_is_kept_to() {
        // (The source as it is in this checkout, wherever the tests are run from.)
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            // (Not this file: its words for what to look for would be found.)
            if path.extension().is_none_or(|e| e != "rs") || name == "net.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            if name != "http.rs" {
                for made in ["with_parts(", "ureq::get(", "ureq::post(", "ureq::put(", "ureq::agent(", "new_with_defaults(", "new_with_config("] {
                    assert!(!code.contains(made), "{name} makes a web client of its own ({made}): make it with http::agent_with");
                }
                for line in code.lines().filter(|l| l.contains("config_builder()")) {
                    assert!(line.contains("http::agent_with("), "{name}: a client's settings not handed to http::agent_with: {line}");
                }
            }
            let connects = code.matches("connect_async").count() + code.matches("tungstenite::connect(").count() + code.matches("client_async").count();
            assert_eq!(connects, usize::from(name == "along.rs"), "{name}: the relay connected to outside along::connect_why");
        }
    }

    #[test]
    fn what_waited_goes_in_turn_the_song_first() {
        // Online from the start: nothing waits.
        assert!(turn_come(Some(0), Turn::Lyrics, 0));
        // Offline: nothing goes.
        assert!(!turn_come(None, Turn::Playing, u64::MAX));
        // Back and held at 50 s: the song at once, Spotify before the party, lyrics last.
        let at = 50_000;
        assert!(turn_come(Some(at), Turn::Playing, at));
        assert!(!turn_come(Some(at), Turn::Spotify, at));
        assert!(turn_come(Some(at), Turn::Spotify, at + TURN) && !turn_come(Some(at), Turn::Party, at + TURN));
        assert!(turn_come(Some(at), Turn::Party, at + 2 * TURN));
        assert!(!turn_come(Some(at), Turn::Lyrics, at + 6 * TURN));
        assert!(turn_come(Some(at), Turn::Lyrics, at + 7 * TURN));
    }

    #[test]
    fn windows_word_is_taken_only_for_no_network_at_all() {
        // No network: offline at once, from the start.
        let mut m = Machine::new(0);
        assert_eq!(m.windows_says(Level::None, true, 0), Some(Event::Gone));
        assert_eq!(m.state(), State::Down);
        // A network again: checked shortly; online only once the check gets through.
        assert_eq!(m.windows_says(Level::Internet, false, 1_000), None);
        assert_eq!(m.state(), State::Down);
        assert!(!m.probe_due(1_000 + DEBOUNCE - 1));
        assert!(m.probe_due(1_000 + DEBOUNCE));
        m.reached(1_000 + DEBOUNCE);
        assert_eq!(m.state(), State::Up);
    }

    #[test]
    fn a_vpn_windows_calls_local_stays_online_once_the_check_got_through() {
        let mut m = Machine::new(0);
        // Local only, at the start: checked at once, still online meanwhile.
        assert_eq!(m.windows_says(Level::Local, true, 0), None);
        assert_eq!(m.state(), State::Up);
        assert!(m.probe_due(0));
        m.reached(100);
        // The same said again is not news: no more checks.
        assert_eq!(m.windows_says(Level::Local, false, 5_000), None);
        assert!(!m.probe_due(5_000 + PROBE_MOST));
        assert_eq!(m.state(), State::Up);
        // Said anew (after something else), checked again; nothing got through: offline.
        m.windows_says(Level::Internet, false, 6_000);
        m.windows_says(Level::Local, false, 7_000);
        assert!(m.probe_due(7_000 + DEBOUNCE));
        assert_eq!(m.no_answer(7_000 + DEBOUNCE + 10), Some(Event::Gone));
    }

    #[test]
    fn internet_held_back_is_checked_and_may_want_a_sign_in() {
        let mut m = Machine::new(0);
        m.windows_says(Level::Constrained, false, 0);
        assert!(m.probe_due(DEBOUNCE));
        assert_eq!(m.captive(DEBOUNCE + 5), Some(Event::Gone));
        assert_eq!(m.state(), State::Captive);
        // Online and Windows says the internet is there: nothing to check.
        let mut m = Machine::new(0);
        m.windows_says(Level::Internet, true, 0);
        assert!(!m.probe_due(PROBE_MOST));
    }

    #[test]
    fn the_check_believes_only_windows_own_answer() {
        assert_eq!(judge(Some((200, "Microsoft Connect Test"))), Probed::Online);
        assert_eq!(judge(Some((200, "<html>Sign in to Hotel Wi-Fi</html>"))), Probed::Captive);
        assert_eq!(judge(Some((302, ""))), Probed::Captive);
        assert_eq!(judge(None), Probed::NoAnswer);
    }

    #[test]
    fn a_timetable_reads_as_seconds_from_the_start() {
        assert_eq!(timetable(""), vec![(0, None, State::Down)]);
        assert_eq!(timetable("--offscreen"), vec![(0, None, State::Down)]);
        assert_eq!(timetable("captive"), vec![(0, None, State::Captive)]);
        assert_eq!(timetable("0-30,90-"), vec![(0, Some(30_000), State::Down), (90_000, None, State::Down)]);
    }

    #[test]
    fn this_pc_is_never_the_internet() {
        for h in ["localhost", "127.0.0.1", "127.0.0.1:8799", "[::1]:80", "::1", "LOCALHOST"] {
            assert!(loopback(h), "{h}");
        }
        for h in ["lrclib.net", "www.youtube.com:443", "10.0.0.1", "192.168.1.1:80"] {
            assert!(!loopback(h), "{h}");
        }
    }

    #[test]
    fn what_offline_looks_like() {
        assert_eq!(io_failure(&std::io::Error::from_raw_os_error(11001)), Some(Failure::Unreachable));
        assert_eq!(io_failure(&std::io::Error::from(std::io::ErrorKind::TimedOut)), Some(Failure::Unreachable));
        assert_eq!(io_failure(&std::io::Error::from(std::io::ErrorKind::ConnectionRefused)), None, "something answered");
        assert!(offline_words("ERROR: [youtube] x: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>"));
        assert!(!offline_words("ERROR: Video unavailable"));
    }
}
