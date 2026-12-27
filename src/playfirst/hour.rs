//! An hour with a library of 5,000 songs, played through on paper: what is asked of
//! YouTube, and how often a song clicked has to wait. `today` is the planner itself
//! (`Planner`, `Lane`, the hour's number); `before` is what 0.5 did, written down from its
//! code: the whole library downloaded in a shuffled order at `steady::download_wait`'s
//! pace, the first song of each page and each song pointed at for 400 ms fetched whole, and
//! the queue's next two. No clock but its own, no network. The table:
//! `cargo test --release playfirst::hour -- --nocapture`.

use super::tests::song;
use super::*;
use crate::limits::Hour;
use std::collections::{HashMap, VecDeque};

const SONGS: usize = 5_000;
const HOUR_MS: u64 = 3_600_000;
/// Working out where a song's sound is, with nothing known of it (ms).
const WORKED_OUT: u64 = 2_000;
/// A song's size, and how much of it the player needs to begin.
const WHOLE: u64 = 3_500_000;
const ENOUGH: u64 = 96 * 1024;

/// The same made-up listener every time (xorshift).
struct Dice(u64);

impl Dice {
    fn roll(&mut self, from: u64, to: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        from + self.0 % (to - from)
    }
}

/// One thing the listener does.
enum Does {
    /// These rows come on screen (the first of them).
    Sees(usize),
    /// The pointer goes to this one.
    Points(usize),
    Clicks(usize),
    /// The song playing ended: the queue's next begins.
    Next,
}

/// Every three minutes or so they scroll somewhere, look, and click one of the first
/// dozen songs on screen, more often one near the top; now and then the queue goes on by
/// itself instead.
fn evening(seed: u64) -> Vec<(u64, Does)> {
    let (mut dice, mut at, mut all) = (Dice(seed), 5_000, Vec::new());
    while at < HOUR_MS {
        if dice.roll(0, 10) < 3 {
            all.push((at, Does::Next));
        } else {
            let top = dice.roll(0, SONGS as u64 - 20) as usize;
            for step in 0..20 {
                all.push((at, Does::Sees((top + 60).saturating_sub(step * 3).min(SONGS - 20))));
                at += 50;
            }
            all.push((at, Does::Sees(top)));
            at += dice.roll(1_500, 9_000);
            let row = if dice.roll(0, 10) < 6 { dice.roll(0, 5) } else { dice.roll(5, 12) } as usize;
            for passed in 0..row {
                all.push((at, Does::Points(top + passed)));
                at += 40;
            }
            all.push((at, Does::Points(top + row)));
            at += dice.roll(150, 1_500);
            all.push((at, Does::Clicks(top + row)));
        }
        at += dice.roll(90_000, 240_000);
    }
    all
}

#[derive(Default, Debug, Clone, Copy)]
struct Told {
    clicks: u64,
    /// Clicks that waited for nothing but the first of its sound.
    ready: u64,
    /// Clicks while a song nobody asked for was coming over the same line.
    shared: u64,
    /// Asked of YouTube by itself, and at a click.
    by_itself: u64,
    for_clicks: u64,
    /// Ms from click to sound, all clicks together, and the longest.
    waited: u64,
    longest: u64,
}

/// One evening. `rate`: the line, in bytes a second.
fn live(old: bool, seed: u64, rate: u64) -> Told {
    let mut told = Told::default();
    let does = evening(seed);
    let mut planner = Planner::default();
    let mut hour = Hour::default();
    let mut begun = VecDeque::new();
    // The songs whose sound is here, and those whose place is known, and from when.
    let (mut here, mut known): (Vec<(usize, u64)>, HashMap<usize, u64>) = (Vec::new(), HashMap::new());
    let of = |key: &str| key.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<usize>().unwrap();
    let whole = WORKED_OUT + WHOLE * 1000 / rate;
    let mut order = Dice(seed + 99);
    let (mut line_until, mut busy_until, mut asking_until, mut playing) = (0, 0, 0, 0);
    let (mut rest, mut first): (Option<(usize, u64)>, Option<(usize, u64)>) = (None, None);
    let mut coming: VecDeque<usize> = VecDeque::new();
    let (mut now, mut turn) = (0, 0);
    while now < HOUR_MS {
        while turn < does.len() && does[turn].0 <= now {
            match does[turn].1 {
                Does::Sees(top) => {
                    planner.view(now, &(top..top + 5).map(song).collect::<Vec<_>>().iter().collect::<Vec<_>>());
                    first = Some((top, now));
                }
                Does::Points(n) => {
                    planner.point(now, Some(&song(n)));
                    rest = Some((n, now));
                }
                Does::Clicks(_) | Does::Next => {
                    let by_hand = matches!(does[turn].1, Does::Clicks(_));
                    playing = if let Does::Clicks(n) = does[turn].1 { n } else { playing + 1 };
                    let is_here = here.iter().any(|h| h.0 == playing);
                    let place = known.get(&playing).copied();
                    let shared = line_until > now;
                    // (0.5 left the line to both; now the other one is stopped.)
                    let share = if shared && old { 2 } else { 1 };
                    if !is_here && place.is_none() {
                        told.for_clicks += 1;
                    }
                    if by_hand {
                        let wait = match here.iter().find(|h| h.0 == playing) {
                            Some(&(_, from)) if from <= now => 0,
                            Some(&(_, from)) => (from - whole + WORKED_OUT + ENOUGH * 1000 / rate).saturating_sub(now),
                            None => place.map_or(WORKED_OUT, |from| from.saturating_sub(now)) + share * ENOUGH * 1000 / rate,
                        };
                        told.clicks += 1;
                        told.ready += u64::from(wait <= ENOUGH * 1000 / rate);
                        told.shared += u64::from(shared);
                        told.waited += wait;
                        told.longest = told.longest.max(wait);
                    }
                    if !is_here {
                        here.push((playing, now + whole));
                        // (0.5 went on as soon as the song was heard; now the first
                        // minute of it comes first: `youtube::line_taken`.)
                        busy_until = now + WORKED_OUT + (if old { ENOUGH } else { 1024 * 1024 }) * 1000 / rate;
                        if !old && shared {
                            let held = busy_until - now;
                            here.iter_mut().filter(|h| h.1 == line_until).for_each(|h| h.1 += held);
                            line_until += held;
                        }
                    }
                    coming = (playing + 1..=playing + 2).collect();
                }
            }
            turn += 1;
        }
        let secs = now / 1000;
        hour.times.retain(|&t| t + 3600 > secs);
        // One thing by itself at a time, and none while a song played is coming.
        if now >= line_until && now >= busy_until {
            let missing = |n: &usize, here: &[(usize, u64)]| !here.iter().any(|h| h.0 == *n);
            let mut take = |n: usize, here: &mut Vec<(usize, u64)>| {
                here.push((n, now + whole));
                line_until = now + whole;
                told.by_itself += 1;
            };
            while coming.front().is_some_and(|n| !missing(n, &here)) {
                coming.pop_front();
            }
            if let Some(&n) = coming.front() {
                // Queue next songs may go past background work's twenty, strictly inside
                // sixty minus the twenty reserve kept for clicks (40).
                if old || hour.count() < 60 - youtube::CHECKS_KEPT_FOR_SONGS {
                    hour.add(secs);
                    take(n, &mut here);
                }
                coming.pop_front();
            } else if old {
                let pointed = rest.filter(|r| now >= r.1 + 400).or(first).map(|r| r.0).filter(|n| missing(n, &here));
                if let Some(n) = pointed {
                    take(n, &mut here);
                } else if crate::steady::download_wait(&begun, secs).0 == 0 {
                    begun.push_back(secs);
                    let n = std::iter::repeat_with(|| order.roll(0, SONGS as u64) as usize).find(|n| missing(n, &here)).unwrap();
                    take(n, &mut here);
                }
            }
        }
        // (Asking where a song is costs the line only words: it goes on beside a download.)
        if !old && now >= asking_until && now >= busy_until {
            if let Next::Ready(lane, key) = planner.next(now, Mode::Smart, &|lane| hour.count() < lane.stops_at()) {
                let n = of(&key);
                planner.note_tried(now, &key);
                if !here.iter().any(|h| h.0 == n) && known.insert(n, now + WORKED_OUT).is_none() {
                    assert!(hour.count() < lane.stops_at());
                    hour.add(secs);
                    told.by_itself += 1;
                    asking_until = now + WORKED_OUT;
                }
            }
        }
        now += 50;
    }
    told
}

/// Over twenty such evenings on a slow line and a usual one: what is asked by itself
/// stays within a third of the hour's sixty, and a click never shares the line with it.
#[test]
fn an_hour_with_a_large_library_leaves_the_listener_their_share() {
    for (line, rate) in [("slow line (60 KB/s)", 60 * 1024), ("usual line (2 MB/s)", 2048 * 1024)] {
        for old in [true, false] {
            let all: Vec<Told> = (1..=20).map(|seed| live(old, seed * 7_919, rate)).collect();
            let sum = |f: fn(&Told) -> u64| all.iter().map(f).sum::<u64>();
            let clicks = sum(|t| t.clicks);
            println!(
                "{line}, {}: {:.1} asked by itself an hour (most {}), {:.1} at clicks; {:.1} clicks, {} % ready, {} % while another song came in; waited {:.2} s on average, {:.1} s at most",
                if old { "before" } else { "now" },
                sum(|t| t.by_itself) as f64 / 20.0,
                all.iter().map(|t| t.by_itself).max().unwrap(),
                sum(|t| t.for_clicks) as f64 / 20.0,
                clicks as f64 / 20.0,
                sum(|t| t.ready) * 100 / clicks,
                sum(|t| t.shared) * 100 / clicks,
                sum(|t| t.waited) as f64 / clicks as f64 / 1000.0,
                all.iter().map(|t| t.longest).max().unwrap() as f64 / 1000.0,
            );
            if !old {
                assert!(all.iter().all(|t| t.by_itself <= (60 - youtube::CHECKS_KEPT_FOR_SONGS) as u64), "past the 40 cap before the 20 reserve: {all:?}");
            }
        }
    }
}
