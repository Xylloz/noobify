//! What noobify asked of YouTube just before YouTube refused it: the last 64 questions,
//! kept in memory only, for "Send rate-limit log". A report of a limit said nothing of
//! what led to it, and by the time anyone wrote one it had scrolled out of the pace.
//!
//! It can't hold anything of the listener's: an entry is a time and five words from the
//! short lists below, all `Copy`, with nowhere to put a title, a link, an id or an
//! error's text. What is said around them is numbers and words from such lists too.

use super::Why;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How many questions are kept.
pub const KEPT: usize = 64;

/// What was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Audio,
    Page,
    Search,
    Api,
    Video,
    Captions,
    Kind,
    Music,
    Lengths,
    Probe,
    Other,
}

/// Which part of noobify asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lane {
    #[default]
    Other,
    /// The song being played.
    Playing,
    /// Got ready for later: the queue's next songs, those on screen, the one pointed
    /// at, "Choose a version", the trickle.
    Next,
    View,
    Rest,
    Picker,
    Trickle,
}

/// What came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing yet.
    Sent,
    Came,
    TooMany,
    Bot,
    /// "403 Forbidden".
    Forbidden,
    Failed,
}

impl Ask {
    /// From the names `youtube::asked` counts by; anything else is `Other`, never kept
    /// as it was said.
    pub fn of(kind: &str) -> Ask {
        match kind {
            "audio" => Ask::Audio,
            "page" => Ask::Page,
            "search" => Ask::Search,
            "api" => Ask::Api,
            "video" => Ask::Video,
            "captions" => Ask::Captions,
            "kind" => Ask::Kind,
            "music" => Ask::Music,
            "lengths" => Ask::Lengths,
            "probe" => Ask::Probe,
            _ => Ask::Other,
        }
    }

    fn letter(self) -> char {
        match self {
            Ask::Audio => 'A',
            Ask::Page => 'P',
            Ask::Search => 'S',
            Ask::Api => 'I',
            Ask::Video => 'V',
            Ask::Captions => 'C',
            Ask::Kind => 'K',
            Ask::Music => 'M',
            Ask::Lengths => 'L',
            Ask::Probe => 'T',
            Ask::Other => 'O',
        }
    }
}

impl Lane {
    fn letter(self) -> char {
        match self {
            Lane::Other => 'o',
            Lane::Playing => 'p',
            Lane::Next => 'n',
            Lane::View => 'v',
            Lane::Rest => 'r',
            Lane::Picker => 'c',
            Lane::Trickle => 't',
        }
    }
}

impl Outcome {
    fn sign(self) -> char {
        match self {
            Outcome::Sent => '?',
            Outcome::Came => '+',
            Outcome::TooMany => '#',
            Outcome::Bot => '!',
            Outcome::Forbidden => 'x',
            Outcome::Failed => '-',
        }
    }
}

/// One question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// How long before the log was closed (or is looked at), in ms.
    pub dt_ms: u64,
    pub ask_kind: Ask,
    pub lane: Lane,
    /// Answered from this PC: nothing was sent.
    pub cached: bool,
    /// yt-dlp's quick way (see `youtube::quick`).
    pub quick_mode: bool,
    pub outcome: Outcome,
}

struct Kept {
    id: u64,
    at: Instant,
    entry: Entry,
}

struct Ring {
    last: u64,
    kept: VecDeque<Kept>,
}

static RING: Mutex<Ring> = Mutex::new(Ring { last: 0, kept: VecDeque::new() });

/// The questions up to a refusal, as they were when the gate closed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Closed {
    entries: Vec<Entry>,
    ten: usize,
    hour: usize,
    at: Instant,
}

static CLOSED: Mutex<Option<Closed>> = Mutex::new(None);

thread_local! {
    /// The question this thread asked last, whose outcome it then tells.
    static MINE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn add(ask_kind: Ask, cached: bool, outcome: Outcome) -> u64 {
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    ring.last += 1;
    let id = ring.last;
    ring.kept.push_back(Kept { id, at: Instant::now(), entry: Entry { dt_ms: 0, ask_kind, lane: super::tag().lane, cached, quick_mode: false, outcome } });
    while ring.kept.len() > KEPT {
        ring.kept.pop_front();
    }
    id
}

/// YouTube is asked `kind` now, by this thread.
pub fn asked(kind: &str) {
    MINE.set(add(Ask::of(kind), false, Outcome::Sent));
}

/// Something wanted of YouTube was on this PC already.
pub fn kept_here(kind: &str) {
    add(Ask::of(kind), true, Outcome::Came);
}

fn change(id: u64, f: impl FnOnce(&mut Entry)) {
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = ring.kept.iter_mut().find(|k| k.id == id) {
        f(&mut k.entry);
    }
}

/// The question this thread asked last goes yt-dlp's quick way.
pub fn quick(quick: bool) {
    change(MINE.get(), |e| e.quick_mode = quick);
}

/// What came of the question this thread asked last. A refusal said once stays: what is
/// told after it ("nothing came") says less.
pub fn came(outcome: Outcome) {
    change(MINE.get(), |e| {
        if matches!(e.outcome, Outcome::Sent | Outcome::Failed) {
            e.outcome = outcome;
        }
    });
}

impl From<Why> for Outcome {
    fn from(why: Why) -> Self {
        match why {
            Why::TooMany => Outcome::TooMany,
            Why::Bot => Outcome::Bot,
        }
    }
}

fn now() -> Closed {
    let at = Instant::now();
    let ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    let entries = ring.kept.iter().map(|k| Entry { dt_ms: at.saturating_duration_since(k.at).as_millis() as u64, ..k.entry }).collect();
    drop(ring);
    Closed { entries, ten: crate::youtube::asks_in(Duration::from_secs(600)), hour: crate::youtube::asks_in(Duration::from_secs(3600)), at }
}

/// One of YouTube's gates closed: the log is kept as it is. (Not while the other is
/// closed: what led to the first is what is wanted.)
pub(super) fn freeze(first: bool) {
    let mut closed = CLOSED.lock().unwrap_or_else(|e| e.into_inner());
    if first || closed.is_none() {
        *closed = Some(now());
    }
}

/// The questions to report: those before the last refusal, for an hour after it, else
/// the last there were.
fn log() -> Closed {
    let closed = CLOSED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    closed.filter(|c| super::ALL.iter().any(|l| l.service == "YouTube" && l.limited()) || c.at.elapsed() < Duration::from_secs(3600)).unwrap_or_else(now)
}

/// What is said above the questions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    pub ten: usize,
    pub hour: usize,
    pub mode: crate::playfirst::Mode,
    /// Its numbers ("2026.03.17"), when it could be asked.
    pub yt_dlp_version: Option<[u32; 4]>,
    pub deno_ok: Option<bool>,
    pub ipv4_fallback_tried: bool,
    pub ipv4_pinned: bool,
    pub consecutive_bot_holds: u32,
    pub backoff_level: usize,
    pub why: Option<Why>,
    /// Which gates are closed: the player's, the lists'.
    pub closed: (bool, bool),
}

fn yes(b: bool) -> &'static str {
    if b { "yes" } else { "no" }
}

impl Head {
    fn here(ten: usize, hour: usize) -> Head {
        let (media, browse) = (&super::YOUTUBE_MEDIA, &super::YOUTUBE_BROWSE);
        // (The gate the listener is told of: the player's, unless only the lists' is closed.)
        let of = if !media.limited() && browse.limited() { browse } else { media };
        let health = crate::youtube::health::known();
        Head {
            ten,
            hour,
            mode: crate::playfirst::mode(),
            yt_dlp_version: health.yt_dlp,
            deno_ok: health.deno,
            ipv4_fallback_tried: health.ipv4_tried,
            ipv4_pinned: health.ipv4_pinned,
            consecutive_bot_holds: of.bot_holds(),
            backoff_level: of.level(),
            why: of.said().map(|(why, _)| why),
            closed: (media.limited(), browse.limited()),
        }
    }

    fn text(&self) -> String {
        let mode = match self.mode {
            crate::playfirst::Mode::Smart => "smart",
            crate::playfirst::Mode::Strict => "strict",
            crate::playfirst::Mode::Trickle => "trickle",
        };
        let version = self.yt_dlp_version.map_or("unknown".to_owned(), |[y, m, d, n]| if n == 0 { format!("{y}.{m:02}.{d:02}") } else { format!("{y}.{m:02}.{d:02}.{n}") });
        let deno = match self.deno_ok {
            Some(true) => "ok",
            Some(false) => "missing",
            None => "unknown",
        };
        let why = self.why.map_or("none", Why::key);
        format!(
            "asks 10m/60m: {}/{}\nplayfirst: {mode} · yt-dlp: {version} · deno: {deno}\nipv4 fallback tried: {} · pinned: {}\nwhy: {why} · bot holds in a row: {} · backoff level: {} · closed: player {}, lists {}",
            self.ten,
            self.hour,
            yes(self.ipv4_fallback_tried),
            yes(self.ipv4_pinned),
            self.consecutive_bot_holds,
            self.backoff_level,
            yes(self.closed.0),
            yes(self.closed.1),
        )
    }
}

/// What the letters are.
const KEY: &str = "ms before, what (A audio P page S search I api V video C captions K kind M music L lengths T probe O other), for (p playing n next v view r rest c picker t trickle o other), q quick, k kept, then + came # 429 ! bot x 403 - failed ? sent:";

/// The longest time said, in ms: past it, "then or earlier".
const LONGEST: u64 = 9_999_999;

fn line(e: &Entry) -> String {
    format!("{}{}{}{}{}{}", e.dt_ms.min(LONGEST), e.ask_kind.letter(), e.lane.letter(), if e.quick_mode { "q" } else { "" }, if e.cached { "k" } else { "" }, e.outcome.sign())
}

fn told(head: &Head, entries: &[Entry]) -> String {
    let asks: Vec<String> = entries.iter().rev().take(KEPT).map(line).collect();
    format!("{}\n{KEY}\n{}", head.text(), if asks.is_empty() { "nothing asked yet".to_owned() } else { asks.join(" ") })
}

/// The whole log, as it is shown and sent.
pub fn report() -> String {
    let log = log();
    told(&Head::here(log.ten, log.hour), &log.entries)
}

/// Puts a log of `n` made-up questions in place, for looking at the form that sends it
/// (`--pretend-limit`): there was no refusal, so there is no log.
pub fn pretend() {
    let entries = (0..KEPT as u64)
        .map(|n| Entry {
            dt_ms: (KEPT as u64 - n) * 8_731,
            ask_kind: [Ask::Audio, Ask::Page, Ask::Search, Ask::Kind][n as usize % 4],
            lane: [Lane::Playing, Lane::View, Lane::Other, Lane::Rest, Lane::Next][n as usize % 5],
            cached: n % 11 == 3,
            quick_mode: n % 4 < 2,
            outcome: if n == KEPT as u64 - 1 { Outcome::Bot } else { Outcome::Came },
        })
        .collect();
    *CLOSED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Closed { entries, ten: 34, hour: 61, at: Instant::now() });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worst() -> (Head, Vec<Entry>) {
        let head = Head { ten: 9_999, hour: 99_999, mode: crate::playfirst::Mode::Trickle, yt_dlp_version: Some([2026, 12, 28, 232_108]), deno_ok: Some(false), ipv4_fallback_tried: true, ipv4_pinned: true, consecutive_bot_holds: u32::MAX, backoff_level: 3, why: Some(Why::TooMany), closed: (true, true) };
        let e = Entry { dt_ms: u64::MAX, ask_kind: Ask::Captions, lane: Lane::Trickle, cached: true, quick_mode: true, outcome: Outcome::Forbidden };
        (head, vec![e; KEPT])
    }

    /// All 64, with the longest of everything, fit in what the form sends.
    #[test]
    fn the_whole_log_fits_the_form_at_its_longest() {
        let (head, entries) = worst();
        let text = told(&head, &entries);
        let asks = text.lines().last().unwrap().split(' ').count();
        assert_eq!(asks, KEPT, "{text}");
        // (With the form's own lines above it: see `feedback::Draft::rate_limit_log`.)
        assert!(crate::feedback::chars(&text) + 200 <= crate::feedback::DIAGNOSTICS_MAX, "{} characters", crate::feedback::chars(&text));
    }

    #[test]
    fn a_question_is_kept_with_what_came_of_it() {
        crate::limits::in_lane(Lane::Picker, || asked("audio"));
        quick(true);
        came(Outcome::Bot);
        // ("Nothing came" after the refusal says less than it.)
        came(Outcome::Failed);
        let mine = MINE.get();
        let ring = RING.lock().unwrap();
        let e = ring.kept.iter().find(|k| k.id == mine).unwrap().entry;
        drop(ring);
        assert_eq!((e.ask_kind, e.lane, e.cached, e.quick_mode, e.outcome), (Ask::Audio, Lane::Picker, false, true, Outcome::Bot));
        assert_eq!(line(&Entry { dt_ms: 1_234, ..e }), "1234Acq!");
        for _ in 0..KEPT * 2 {
            asked("search");
        }
        assert_eq!(RING.lock().unwrap().kept.len(), KEPT, "more kept than the last {KEPT}");
    }

    /// Whatever noobify is asked for, by whoever's name and from wherever, none of it
    /// is in the log.
    #[test]
    fn nothing_of_the_listeners_can_be_in_the_log() {
        let secrets = ["C:\\Users\\Someone\\Music\\My Song.flac", "/home/someone/.config", "someone@example.com", "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "dQw4w9WgXcQ", "203.0.113.7", "Imogen Heap - Headlock", "Bearer abcdef0123456789", "PLsecretplaylist"];
        for secret in secrets {
            assert_eq!(Ask::of(secret), Ask::Other);
            asked(secret);
            came(Outcome::Failed);
            kept_here(secret);
        }
        let text = report();
        for secret in secrets {
            assert!(!text.contains(secret), "{secret} is in the log: {text}");
        }
        // (Every word of the questions is a number and letters from the lists above.)
        for ask in text.lines().last().unwrap().split(' ') {
            let letters = ask.trim_start_matches(|c: char| c.is_ascii_digit());
            assert!(letters.len() <= 5 && letters.chars().all(|c| "APSIVCKMLTOopnvrctqk+#!x-?".contains(c)), "{ask}");
        }
        assert_eq!(crate::feedback::scrub_strictly(&text), text, "something in the log read as private");
    }
}
