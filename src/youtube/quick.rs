//! Whether yt-dlp's quick way (`--no-js-runtimes`, see `download_args`) is worth trying.
//! What it leads to is sometimes turned away with "403 Forbidden" for a while, whatever
//! is asked for (YouTube open in a browser on the same line, seen by a listener): each
//! song then lost three seconds or more to it before the thorough way got its turn.
//! Live home IPs also emit occasional 1-off transient 403s, so the breaker only trips
//! after two consecutive quick 403s (resetting on a clean quick download) and starts
//! with a short cooldown that escalates on repeat (4m -> 15m -> 30m cap). Only with
//! Deno here, as without it there is no other way.

use super::*;
use std::time::Instant;

/// Consecutive quick 403s required to trip the cooldown.
const TRIP_AFTER: u32 = 2;
/// Cooldowns on consecutive trips without a clean quick success in between (4m -> 15m -> 30m cap).
const COOLDOWNS: [Duration; 3] = [
    Duration::from_secs(4 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(30 * 60),
];

#[derive(Default, Clone, Copy)]
struct State {
    streak: u32,
    trips: u32,
    turned_away: Option<Instant>,
}

impl State {
    fn cooldown(trips: u32) -> Duration {
        COOLDOWNS[(trips.saturating_sub(1) as usize).min(COOLDOWNS.len() - 1)]
    }

    fn off_at(self, now: Instant) -> bool {
        self.turned_away.is_some_and(|at| now.saturating_duration_since(at) < Self::cooldown(self.trips))
    }

    fn record_403(&mut self, now: Instant) -> bool {
        if self.off_at(now) {
            return false;
        }
        self.streak = self.streak.saturating_add(1);
        if self.streak >= TRIP_AFTER {
            self.streak = 0;
            self.trips = self.trips.saturating_add(1);
            self.turned_away = Some(now);
            true
        } else {
            false
        }
    }

    fn record_ok(&mut self) {
        self.streak = 0;
        self.trips = 0;
        self.turned_away = None;
    }
}

static STATE: Mutex<State> = Mutex::new(State { streak: 0, trips: 0, turned_away: None });

/// Whether the quick way is left alone now.
pub(super) fn off() -> bool {
    STATE.lock().unwrap().off_at(Instant::now())
}

/// Whether yt-dlp's error lines say its download was forbidden (not asked too often,
/// nor the video's own refusal: see `refusal_of`, `gone_for_good`).
pub(super) fn forbidden(lines: &[&str]) -> bool {
    lines.iter().any(|l| l.contains("HTTP Error 403"))
}

/// The quick way was turned away with a 403.
pub(super) fn turned_away() {
    if !have("deno") {
        return;
    }
    let mut state = STATE.lock().unwrap();
    if state.record_403(Instant::now()) {
        let mins = State::cooldown(state.trips).as_secs() / 60;
        crate::trace(&format!("audio: the quick way was forbidden twice in a row; the thorough way goes first for {mins}m"));
    }
}

/// A quick download succeeded cleanly: reset consecutive 403s and cooldown escalation.
pub(super) fn succeeded() {
    STATE.lock().unwrap().record_ok();
}

#[cfg(test)]
pub(super) fn again() {
    *STATE.lock().unwrap() = State::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_breaker_requires_two_consecutive_403s_escalates_and_resets_on_success() {
        let now = Instant::now();
        let mut s = State::default();
        assert!(!s.off_at(now));

        // 1-off transient 403 keeps the quick way open.
        assert!(!s.record_403(now));
        assert!(!s.off_at(now));

        // A clean quick success resets the consecutive 403 count.
        s.record_ok();
        assert!(!s.record_403(now));
        assert!(!s.off_at(now));

        // A 2nd consecutive 403 trips the short initial cooldown (4m).
        assert!(s.record_403(now));
        assert!(s.off_at(now));
        assert!(s.off_at(now + COOLDOWNS[0] - Duration::from_secs(1)));
        assert!(!s.off_at(now + COOLDOWNS[0]));

        // After the 4m cooldown expires, 2 consecutive 403s escalate to 15m.
        let t1 = now + COOLDOWNS[0];
        assert!(!s.record_403(t1));
        assert!(!s.off_at(t1));
        assert!(s.record_403(t1));
        assert!(s.off_at(t1 + COOLDOWNS[1] - Duration::from_secs(1)));
        assert!(!s.off_at(t1 + COOLDOWNS[1]));

        // After 15m expires, 2 consecutive 403s escalate to the 30m cap (and stay capped).
        let t2 = t1 + COOLDOWNS[1];
        assert!(!s.record_403(t2));
        assert!(s.record_403(t2));
        assert!(s.off_at(t2 + COOLDOWNS[2] - Duration::from_secs(1)));
        assert!(!s.off_at(t2 + COOLDOWNS[2]));

        let t3 = t2 + COOLDOWNS[2];
        assert!(!s.record_403(t3));
        assert!(s.record_403(t3));
        assert!(s.off_at(t3 + COOLDOWNS[2] - Duration::from_secs(1)));
        assert!(!s.off_at(t3 + COOLDOWNS[2]));

        // Clean quick success resets escalation back to the short 4m cooldown.
        let t4 = t3 + COOLDOWNS[2];
        s.record_ok();
        assert!(!s.record_403(t4));
        assert!(s.record_403(t4));
        assert!(s.off_at(t4 + COOLDOWNS[0] - Duration::from_secs(1)));
        assert!(!s.off_at(t4 + COOLDOWNS[0]));

        assert!(forbidden(&["ERROR: unable to download video data: HTTP Error 403: Forbidden"]));
        assert!(!forbidden(&["ERROR: [youtube] aaaaaaaaaaa: Sign in to confirm you're not a bot", "ERROR: HTTP Error 429: Too Many Requests"]));
    }

    /// A 1-off 403 falls back to the thorough way for that song without tripping the
    /// breaker for the next; a 2nd consecutive 403 trips it so the 3rd starts thorough.
    #[test]
    fn two_consecutive_403s_send_the_third_song_the_thorough_way() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        again();
        // (Each notes which way it was asked.)
        WAYS.lock().unwrap().clear();
        let quote = if cfg!(windows) { "" } else { "'" };
        FAKE_PAGES.lock().unwrap().push(("quick403".into(), format!("echo {quote}ERROR: unable to download video data: HTTP Error 403: Forbidden{quote} 1>&2 && exit 1")));
        let job = |name: &str| Cache { path: std::env::temp_dir().join(format!("noobify-test-{name}-{}.audio", std::process::id())), ..Default::default() };
        let ways = |id: &str| WAYS.lock().unwrap().iter().filter(|(asked, _)| asked == id).map(|(_, quick)| *quick).collect::<Vec<_>>();
        let first = job("quick403-1");
        for quick in [true, false] {
            fill_by(&first, &Source::Video("quick403one".into(), None), quick, &mut Vec::new());
        }
        assert_eq!(ways("quick403one"), [true, false]);
        assert!(!off(), "a 1-off 403 should leave the quick way open");
        let second = job("quick403-2");
        for quick in [true, false] {
            fill_by(&second, &Source::Video("quick403two".into(), None), quick, &mut Vec::new());
        }
        assert_eq!(ways("quick403two"), [true, false]);
        assert!(off(), "two consecutive 403s should trip the quick breaker");
        let third = job("quick403-3");
        fill_by(&third, &Source::Video("quick403thr".into(), None), true, &mut Vec::new());
        assert_eq!(ways("quick403thr"), [false], "the song after two 403s starts thorough");
        again();
        FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != "quick403");
        for cache in [first, second, third] {
            let _ = std::fs::remove_file(&cache.path);
        }
    }

    /// P3-1 wiring test: a clean quick yt-dlp download through `fill_by` between two
    /// quick 403s resets the streak so the 2nd 403 does not trip the breaker.
    #[test]
    fn clean_quick_yt_dlp_download_in_fill_by_resets_quick_403_streak() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        again();
        WAYS.lock().unwrap().clear();
        let quote = if cfg!(windows) { "" } else { "'" };
        FAKE_PAGES.lock().unwrap().push(("qreset403".into(), format!("echo {quote}ERROR: unable to download video data: HTTP Error 403: Forbidden{quote} 1>&2 && exit 1")));
        FAKE_PAGES.lock().unwrap().push(("qresetok1".into(), format!("echo {quote}hello quick audio{quote}")));
        let job = |name: &str| Cache { path: std::env::temp_dir().join(format!("noobify-test-{name}-{}.audio", std::process::id())), ..Default::default() };

        let s1 = job("qreset-1");
        fill_by(&s1, &Source::Video("qreset403a1".into(), None), true, &mut Vec::new());
        assert!(!off());

        let ok = job("qreset-ok");
        let sent = fill_by(&ok, &Source::Video("qresetok101".into(), None), true, &mut Vec::new());
        assert!(sent.is_some() && ok.whole.load(Ordering::Relaxed));

        let s2 = job("qreset-2");
        fill_by(&s2, &Source::Video("qreset403b2".into(), None), true, &mut Vec::new());
        let tripped = off();

        again();
        FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != "qreset403" && page != "qresetok1");
        for cache in [s1, ok, s2] {
            let _ = std::fs::remove_file(&cache.path);
        }
        assert!(!tripped, "a clean quick yt-dlp download in fill_by should reset the 403 streak");
    }
}
