//! What can be done about YouTube's bot check when it doesn't pass by itself. It is
//! mostly about the line noobify asks over, and sometimes about its own helpers:
//!
//! - Over IPv6 a home shares its first half with whoever had it before, and YouTube
//!   refuses all of it; over IPv4 it often answers. That is asked once, at once, and if
//!   it answers yt-dlp keeps to IPv4 until noobify is closed.
//! - From the second hold in a row: whether Deno is here and runs (without it yt-dlp
//!   can't answer what YouTube's player asks), and whether there is a newer yt-dlp, looked
//!   for at most every six hours.
//!
//! What was found is said on the limit's card (`hint`) and in its log (`known`).

use super::*;
use crate::limits::{Probe, Why};

/// How long after yt-dlp was looked for anew it is again.
const ANEW: Duration = Duration::from_secs(6 * 3600);
/// From how many holds in a row for the bot check the helpers are looked at.
pub const LOOKS_FROM: u32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Over IPv4 only was tried, and is kept to.
    pub ipv4_tried: bool,
    pub ipv4_pinned: bool,
    /// Whether Deno is here and runs.
    pub deno: Option<bool>,
    pub yt_dlp: Option<[u32; 4]>,
    /// Whether yt-dlp is as new as there is (its own look for a newer one worked).
    pub current: Option<bool>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known { ipv4_tried: false, ipv4_pinned: false, deno: None, yt_dlp: None, current: None });

pub fn known() -> Known {
    *KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

fn note(f: impl FnOnce(&mut Known)) {
    f(&mut KNOWN.lock().unwrap_or_else(|e| e.into_inner()));
}

/// Whether YouTube is asked over IPv4 only.
pub(crate) fn ipv4_only() -> bool {
    known().ipv4_pinned
}

/// What asks YouTube once, over IPv4 only or as usual, and what it was told.
type AskOnce<'a> = &'a mut dyn FnMut(bool) -> (Probe, Option<Why>);

/// The probe: YouTube asked once as usual (over IPv4 once that is kept to). Refused for
/// the bot check, it is asked over IPv4, the first time only; and from the second hold in
/// a row (`holds`, this refusal's counted) the helpers are looked at (`mend`), and it is
/// asked once more if that brought a newer yt-dlp.
pub(super) fn probe_with(known: &Mutex<Known>, holds: u32, ask: AskOnce, mend: &mut dyn FnMut() -> bool) -> (Probe, Option<Why>) {
    let pinned = || known.lock().unwrap_or_else(|e| e.into_inner()).ipv4_pinned;
    let first = ask(pinned());
    let refused = |found: &(Probe, Option<Why>)| matches!(found.0, Probe::Refused(_)) && found.1 == Some(Why::Bot);
    if !refused(&first) {
        return first;
    }
    if should_try_ipv4(known) && over_ipv4(known, ask).0 == Probe::Back {
        return (Probe::Back, None);
    }
    if holds >= LOOKS_FROM && mend() {
        return ask(pinned());
    }
    first
}

/// Whether YouTube is to be asked over IPv4 now: true the first time alone, which is then
/// taken (whoever asks next, on whatever thread, is told no), and never once that is kept
/// to. However it came out: refused there too, asking it again at each hold would only
/// give YouTube more to refuse.
fn should_try_ipv4(known: &Mutex<Known>) -> bool {
    let mut k = known.lock().unwrap_or_else(|e| e.into_inner());
    if k.ipv4_tried || k.ipv4_pinned {
        return false;
    }
    k.ipv4_tried = true;
    true
}

/// YouTube asked over IPv4 only, which is kept to if it answers (see `should_try_ipv4`,
/// asked first).
pub(super) fn over_ipv4(known: &Mutex<Known>, ask: AskOnce) -> (Probe, Option<Why>) {
    let found = ask(true);
    if found.0 == Probe::Back {
        known.lock().unwrap_or_else(|e| e.into_inner()).ipv4_pinned = true;
        address::forget_all();
        crate::trace("youtube: it answers over IPv4 only, which is kept to");
    }
    found
}

/// The gate has just closed for the bot check: YouTube is asked over IPv4 at once, one
/// time a session, rather than after the hold. Not once it is kept to: it was IPv4 that
/// was refused.
pub(super) fn just_refused() {
    if cfg!(test) || crate::net::sealed() {
        return;
    }
    at_once(&KNOWN, || {
        crate::limits::YOUTUBE_MEDIA.try_by(|pass| {
            let (found, why) = over_ipv4(&KNOWN, &mut |ipv4| probe_once(pass, ipv4));
            if let (Probe::Refused(after), Some(why)) = (found, why) {
                pass.refused_for(after, why);
            }
            found
        });
    });
}

/// `try_it`, if IPv4 is still to be tried.
fn at_once(known: &Mutex<Known>, try_it: impl FnOnce()) {
    if should_try_ipv4(known) {
        try_it();
    }
}

/// The limiter's probe (see `probe_with`).
pub(super) fn probe(pass: &crate::limits::Pass) -> Probe {
    let (found, why) = probe_with(&KNOWN, pass.bot_holds_if_refused(), &mut |ipv4| probe_once(pass, ipv4), &mut mend);
    if let (Probe::Refused(after), Some(why)) = (found, why) {
        pass.refused_for(after, why);
    }
    found
}

/// Looks at the helpers: Deno run, yt-dlp asked its version, and a newer one looked for
/// if that is due. Whether yt-dlp is another than it was.
fn mend() -> bool {
    let deno = has_tool("deno") && crate::procs::output_within(tool("deno").arg("--version"), Duration::from_secs(15)).is_ok_and(|out| out.status.success());
    let before = in_use();
    let current = anew();
    let after = in_use();
    let said = |v: &Option<Vec<u32>>| v.as_ref().map(|v| [0, 1, 2, 3].map(|n| v.get(n).copied().unwrap_or(0)));
    note(|k| {
        k.deno = Some(deno);
        k.yt_dlp = said(&after);
        k.current = current;
    });
    crate::trace(&format!("youtube: deno {deno}, yt-dlp {after:?} (was {before:?}), as new as there is: {current:?}"));
    after.is_some() && after > before
}

/// Whether a newer yt-dlp is looked for at `now`, when it was last at `at` (unix seconds).
fn due(at: Option<u64>, now: u64) -> bool {
    at.is_none_or(|at| at > now || now - at >= ANEW.as_secs())
}

/// Looks for a newer yt-dlp than the one noobify came with, made aside and used only once
/// it runs (see `refreshed`), at most every six hours, whatever came of it. Whether
/// yt-dlp is as new as there is; none when it is the listener's own to update.
fn anew() -> Option<bool> {
    let came = came_with().filter(|exe| runnable(exe))?;
    let stamp = config::dir().join("tools-anew");
    let last = std::fs::read_to_string(&stamp).ok();
    let mut last = last.as_deref().unwrap_or_default().split_whitespace();
    let (at, worked) = (last.next().and_then(|at| at.parse().ok()), last.next() == Some("ok"));
    if !due(at, crate::now_secs()) {
        return Some(worked);
    }
    let write = |said: &str| drop(crate::config::save(&stamp, format!("{} {said}", crate::now_secs())));
    // (Before it is tried: one that hangs or is closed on isn't begun again and again.)
    write("tried");
    let done = made_anew(&came);
    if done {
        write("ok");
    }
    Some(done)
}

/// What the limit's card says of it, from the second hold in a row on: what is wrong with
/// noobify's own helpers, or, with those all right and IPv4 tried, that it is the line.
pub fn hint(holds: u32) -> Option<String> {
    hint_of(holds, known())
}

fn hint_of(holds: u32, k: Known) -> Option<String> {
    if holds < LOOKS_FROM {
        return None;
    }
    if k.deno == Some(false) {
        return Some(format!("A helper file ({}) is missing \u{2014} antivirus sometimes removes it; reinstalling noobify fixes YouTube playback", exe_name("deno")));
    }
    // (Where yt-dlp is the listener's own, that it runs is all there is to know.)
    let all_well = k.deno == Some(true) && k.yt_dlp.is_some() && k.current != Some(false) && (k.ipv4_tried || k.ipv4_pinned);
    all_well.then(|| "This looks like the network's address, which YouTube distrusts: VPNs, game tunnels like ExitLag or WARP, and shared (CGNAT) connections often cause it. Restart the router, turn off the VPN or switch network. SoundCloud and your own files keep playing.".to_owned())
}

/// Everything found to be in order, for looking at what the card says then
/// (`--pretend-bot-holds`).
pub fn pretend() {
    note(|k| *k = Known { ipv4_tried: true, ipv4_pinned: false, deno: Some(true), yt_dlp: Some([2026, 12, 20, 0]), current: Some(true) });
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOT: (Probe, Option<Why>) = (Probe::Refused(None), Some(Why::Bot));
    const BACK: (Probe, Option<Why>) = (Probe::Back, None);

    /// Runs the probe with these answers (as usual, then over IPv4, then after `mend`),
    /// and says how each time was asked.
    fn run(known: &Mutex<Known>, holds: u32, answers: &[(Probe, Option<Why>)], newer: bool) -> (Probe, Vec<bool>, usize) {
        let (mut asked, mut mended) = (Vec::new(), 0);
        let found = probe_with(known, holds, &mut |ipv4| { asked.push(ipv4); answers[asked.len() - 1] }, &mut || { mended += 1; newer });
        assert_eq!(asked.len(), answers.len(), "asked {asked:?}");
        (found.0, asked, mended)
    }

    #[test]
    fn answered_over_ipv4_it_is_kept_to_and_the_limit_is_over() {
        let known = Mutex::new(Known::default());
        assert_eq!(run(&known, 1, &[BOT, BACK], false), (Probe::Back, vec![false, true], 0));
        assert!(known.lock().unwrap().ipv4_pinned);
        // From then on every probe is over IPv4, and a refusal of it is asked no other way.
        assert_eq!(run(&known, 1, &[BOT], false), (Probe::Refused(None), vec![true], 0));
        assert_eq!(run(&known, 1, &[BACK], false), (Probe::Back, vec![true], 0));
    }

    #[test]
    fn refused_over_ipv4_too_nothing_is_kept_to_and_it_is_not_tried_again() {
        let known = Mutex::new(Known::default());
        assert_eq!(run(&known, 1, &[BOT, BOT], false), (Probe::Refused(None), vec![false, true], 0));
        let found = *known.lock().unwrap();
        assert_eq!((found.ipv4_tried, found.ipv4_pinned), (true, false));
        assert_eq!(run(&known, 1, &[BOT], false), (Probe::Refused(None), vec![false], 0));
    }

    /// Asked at once as the gate closes: the one question, over IPv4.
    #[test]
    fn the_gate_just_closed_is_asked_over_ipv4_once() {
        for (says, pinned) in [(BACK, true), (BOT, false), ((Probe::NoAnswer, None), false)] {
            let known = Mutex::new(Known::default());
            let mut asked = Vec::new();
            // (Every later hold of the session closes the gate again: it isn't asked again.)
            for _ in 0..3 {
                at_once(&known, || assert_eq!(over_ipv4(&known, &mut |ipv4| { asked.push(ipv4); says }).0, says.0));
            }
            let found = *known.lock().unwrap();
            assert_eq!((asked, found.ipv4_pinned, found.ipv4_tried), (vec![true], pinned, true));
        }
    }

    /// IPv4 is tried once a session, though nothing came of it and it isn't kept to; by
    /// one of many asking at the same moment; and not at all once it is kept to.
    #[test]
    fn ipv4_is_to_be_tried_once_whatever_came_of_it() {
        let known = Mutex::new(Known::default());
        assert!(should_try_ipv4(&known));
        for _ in 0..3 {
            assert!(!should_try_ipv4(&known), "tried again");
            assert!(!known.lock().unwrap().ipv4_pinned);
        }
        assert!(!should_try_ipv4(&Mutex::new(Known { ipv4_pinned: true, ..Known::default() })));
        let known = Mutex::new(Known::default());
        let many = std::thread::scope(|s| (0..8).map(|_| s.spawn(|| should_try_ipv4(&known))).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).filter(|yes| *yes).count());
        assert_eq!(many, 1);
    }

    #[test]
    fn too_many_requests_is_no_matter_of_the_line_or_the_helpers() {
        let known = Mutex::new(Known::default());
        assert_eq!(run(&known, 5, &[(Probe::Refused(Some(60)), Some(Why::TooMany))], true), (Probe::Refused(Some(60)), vec![false], 0));
        assert_eq!(*known.lock().unwrap(), Known::default());
    }

    #[test]
    fn from_the_second_hold_the_helpers_are_looked_at_and_a_newer_one_is_tried_once() {
        let tried = || Mutex::new(Known { ipv4_tried: true, ..Known::default() });
        assert_eq!(run(&tried(), 1, &[BOT], true).2, 0, "looked at on the first hold");
        assert_eq!(run(&tried(), 2, &[BOT], false), (Probe::Refused(None), vec![false], 1));
        assert_eq!(run(&tried(), 2, &[BOT, BACK], true), (Probe::Back, vec![false, false], 1));
        assert_eq!(run(&tried(), 3, &[BOT, BOT], true), (Probe::Refused(None), vec![false, false], 1));
    }

    #[test]
    fn a_newer_yt_dlp_is_looked_for_every_six_hours_at_most() {
        let now = 1_800_000_000;
        assert!(due(None, now) && due(Some(now - 6 * 3600), now));
        assert!(!due(Some(now), now) && !due(Some(now - 6 * 3600 + 1), now));
        // (Written by a clock that has since been set back.)
        assert!(due(Some(now + 5), now));
    }

    #[test]
    fn what_is_said_of_a_limit_that_stays_is_what_was_found() {
        let well = Known { ipv4_tried: true, ipv4_pinned: false, deno: Some(true), yt_dlp: Some([2026, 12, 20, 0]), current: Some(true) };
        assert_eq!(hint_of(1, well), None, "said on the first hold");
        let network = hint_of(2, well).unwrap();
        assert!(["VPN", "ExitLag", "WARP", "CGNAT", "router", "SoundCloud"].iter().all(|w| network.contains(w)), "{network}");
        let missing = hint_of(2, Known { deno: Some(false), ..well }).unwrap();
        assert_eq!(missing, format!("A helper file ({}) is missing \u{2014} antivirus sometimes removes it; reinstalling noobify fixes YouTube playback", exe_name("deno")));
        // The line isn't blamed before everything else was looked at.
        for unsure in [Known { deno: None, ..well }, Known { yt_dlp: None, ..well }, Known { current: Some(false), ..well }, Known { ipv4_tried: false, ..well }] {
            assert_eq!(hint_of(2, unsure), None, "{unsure:?}");
        }
    }
}
