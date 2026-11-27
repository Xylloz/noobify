//! How shuffle deals its order, and what smart shuffle mixes in.
//!
//! Shuffle is still a shuffle: every song of the queue once a pass, nothing dropped,
//! the song playing first. Within that, the deal leans: a song skipped again and again
//! tends to come later, one not heard for a long while sooner, and the same artist is
//! not put twice in a row where another order avoids it.
//!
//! Smart shuffle is shuffle with songs like the list mixed in, one after every three or
//! four of its own (see `player::State::smart_fill`). The songs come from autoplay's
//! own asking (`autoplay::Picks`, the same batches, the same one-at-a-time, spacing and
//! backoff), seeded on the list's songs in turn; only a song starting asks.

use crate::api::Track;
use std::collections::HashMap;

/// How many of the songs to come smart shuffle keeps its suggestions mixed into.
pub const WINDOW: usize = crate::autoplay::SHOWN;

/// What the deal knows of a song.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Hint {
    /// The lead artist, boiled down: two songs with the same one aren't put together.
    pub artist: String,
    /// Times skipped early lately (see `dig::skip_times`).
    pub skips: u32,
    /// When it was last heard (unix seconds), if ever.
    pub last: Option<u64>,
}

/// The hint for a song nothing is known of beyond itself.
pub fn plain(t: &Track) -> Hint {
    Hint { artist: crate::stats::first_artist(t).to_lowercase(), ..Default::default() }
}

/// What the deal knows of these songs, by uri: their skips and when each was last
/// heard. Reads the listening log (kept read after the first time), so it is gathered
/// before the player's state is locked.
pub fn hints(tracks: &[Track]) -> HashMap<String, Hint> {
    let last = crate::stats::last_played();
    tracks.iter().map(|t| (t.uri.clone(), Hint { skips: crate::dig::skip_times(t), last: crate::stats::played_at(&last, t), ..plain(t) })).collect()
}

/// How much a song leans to coming early: less for each skip, more the longer it has
/// gone unheard (one never heard here as one heard two months ago).
fn weight(h: &Hint, now: u64) -> f64 {
    let days = h.last.map_or(60.0, |at| now.saturating_sub(at) as f64 / 86_400.0);
    (1.0 + days.min(180.0) / 60.0) / (1.0 + h.skips as f64)
}

/// A shuffled order of `hints.len()` songs, by index: `cur` first (when given), then
/// the rest, every one once. Drawn weighted by `weight` (a song of twice the weight is
/// twice as likely to come before another), then the same artist kept apart where the
/// songs left allow it. `random` gives the dice.
pub fn deal(hints: &[Hint], cur: Option<usize>, now: u64, random: &mut dyn FnMut() -> u64) -> Vec<usize> {
    let cur = cur.filter(|i| *i < hints.len());
    // Weighted order (Efraimidis–Spirakis): each draws ln(u)/weight, highest first.
    let mut keyed: Vec<(f64, usize)> = (0..hints.len())
        .filter(|i| Some(*i) != cur)
        .map(|i| {
            let u = ((random() >> 11) as f64 + 1.0) / (1u64 << 53) as f64;
            (u.ln() / weight(&hints[i], now).max(1e-6), i)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut left: Vec<usize> = keyed.into_iter().map(|(_, i)| i).collect();
    let mut count: HashMap<&str, usize> = HashMap::new();
    for &i in &left {
        *count.entry(hints[i].artist.as_str()).or_default() += 1;
    }
    let mut out: Vec<usize> = cur.into_iter().collect();
    let mut prev: Option<&str> = cur.map(|i| hints[i].artist.as_str());
    while !left.is_empty() {
        // The first in the drawn order whose artist differs from the last one's and
        // that leaves the rest still able to keep apart (no artist with more than half
        // of what is left); failing that, the first of another artist; else the first.
        let n = left.len() - 1;
        // (The two artists with the most songs left, once a step: each candidate is
        // then checked at once, not against every artist, so a long list with one
        // artist through much of it still deals in a blink.)
        let (mut top, mut most, mut second) = ("", 0, 0);
        for (a, c) in &count {
            if *c > most {
                (top, most, second) = (*a, *c, most);
            } else if *c > second {
                second = *c;
            }
        }
        let fits = |artist: &str| {
            let own = count.get(artist).copied().unwrap_or(0).saturating_sub(1);
            let others = if artist == top { second } else { most };
            own <= n / 2 && others <= (n + 1) / 2
        };
        let other = |&&i: &&usize| prev != Some(hints[i].artist.as_str()) || hints[i].artist.is_empty();
        // (When one artist has too many left for any song to fit, none is looked for.)
        let any_fits = most <= (n + 1) / 2 || (most.saturating_sub(1) <= n / 2 && second <= (n + 1) / 2);
        let pick = left.iter().position(|i| any_fits && other(&i) && fits(&hints[*i].artist)).or_else(|| left.iter().position(|i| other(&i))).unwrap_or(0);
        let i = left.remove(pick);
        let artist = hints[i].artist.as_str();
        if let Some(c) = count.get_mut(artist) {
            *c -= 1;
        }
        prev = Some(artist);
        out.push(i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    const NOW: u64 = 1_000 * DAY;

    /// Fixed dice (splitmix64): every seed rolls well from its first throw.
    fn dice(seed: u64) -> impl FnMut() -> u64 {
        let mut x = seed;
        move || {
            x = x.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        }
    }

    fn by(artist: &str) -> Hint {
        Hint { artist: artist.into(), skips: 0, last: Some(NOW - 30 * DAY) }
    }

    fn is_permutation(order: &[usize], n: usize) -> bool {
        let mut seen = order.to_vec();
        seen.sort_unstable();
        seen == (0..n).collect::<Vec<_>>()
    }

    #[test]
    fn a_long_list_mostly_one_artist_deals_at_once() {
        // 6,000 songs, most by one artist, the rest by 2,000 others (checking every
        // artist for every song passed over, each step, made this far too slow).
        let hints: Vec<Hint> = (0..6_000).map(|i| if i % 5 < 3 { by("one") } else { by(&format!("a{}", i % 2_000)) }).collect();
        let start = std::time::Instant::now();
        let order = deal(&hints, Some(0), NOW, &mut dice(7));
        assert!(is_permutation(&order, hints.len()));
        assert!(start.elapsed() < std::time::Duration::from_secs(3), "{:?}", start.elapsed());
    }

    #[test]
    fn every_song_once_and_the_song_playing_first() {
        for seed in 1..50 {
            let hints: Vec<Hint> = (0..23).map(|i| Hint { artist: format!("a{}", i % 4), skips: (i % 5) as u32, last: (i % 3 > 0).then(|| NOW - i as u64 * DAY) }).collect();
            let order = deal(&hints, Some(7), NOW, &mut dice(seed));
            assert!(is_permutation(&order, 23), "seed {seed}: {order:?}");
            assert_eq!(order[0], 7);
            let none = deal(&hints, None, NOW, &mut dice(seed));
            assert!(is_permutation(&none, 23));
        }
        assert!(deal(&[], None, NOW, &mut dice(1)).is_empty());
        assert_eq!(deal(&[by("x")], Some(0), NOW, &mut dice(1)), [0]);
    }

    #[test]
    fn the_same_artist_is_not_back_to_back_where_it_can_be_avoided() {
        // Half the list by one artist, the rest by three others: it always fits apart.
        let hints: Vec<Hint> = (0..20).map(|i| by(if i % 2 == 0 { "big" } else { ["b", "c", "d"][i % 3] })).collect();
        for seed in 1..200 {
            let order = deal(&hints, Some(1), NOW, &mut dice(seed));
            assert!(is_permutation(&order, 20));
            for w in order.windows(2) {
                assert_ne!(hints[w[0]].artist, hints[w[1]].artist, "seed {seed}: {order:?}");
            }
        }
        // Where it can't be avoided (three of four by one artist), everything still plays.
        let hints = [by("a"), by("a"), by("a"), by("b")];
        let order = deal(&hints, Some(0), NOW, &mut dice(3));
        assert!(is_permutation(&order, 4));
        assert_eq!(order[0], 0);
    }

    /// The average place each song is dealt to, over many fixed seeds.
    fn mean_places(hints: &[Hint]) -> Vec<f64> {
        let mut sum = vec![0.0; hints.len()];
        let runs = 2_000;
        for seed in 1..=runs {
            for (place, i) in deal(hints, None, NOW, &mut dice(seed)).into_iter().enumerate() {
                sum[i] += place as f64;
            }
        }
        sum.into_iter().map(|s| s / runs as f64).collect()
    }

    #[test]
    fn songs_skipped_often_come_later() {
        // Each by an artist of its own, heard alike; songs 0 and 1 skipped three times.
        let hints: Vec<Hint> = (0..10).map(|i| Hint { skips: if i < 2 { 3 } else { 0 }, ..by(&format!("a{i}")) }).collect();
        let places = mean_places(&hints);
        let rest = places[2..].iter().sum::<f64>() / 8.0;
        assert!(places[0] > rest + 1.5 && places[1] > rest + 1.5, "{places:?}");
    }

    #[test]
    fn songs_not_heard_for_long_come_earlier() {
        // Songs 0 and 1 last heard a year ago, the rest yesterday.
        let hints: Vec<Hint> = (0..10).map(|i| Hint { last: Some(if i < 2 { NOW - 365 * DAY } else { NOW - DAY }), ..by(&format!("a{i}")) }).collect();
        let places = mean_places(&hints);
        let rest = places[2..].iter().sum::<f64>() / 8.0;
        assert!(places[0] + 1.5 < rest && places[1] + 1.5 < rest, "{places:?}");
    }

    #[test]
    fn it_is_still_a_shuffle() {
        // Alike songs come in a different order with different dice, and each place is
        // reached by many songs.
        let hints: Vec<Hint> = (0..12).map(|i| by(&format!("a{i}"))).collect();
        let a = deal(&hints, None, NOW, &mut dice(1));
        let b = deal(&hints, None, NOW, &mut dice(2));
        assert_ne!(a, b);
        let firsts: std::collections::HashSet<usize> = (1..200).map(|s| deal(&hints, None, NOW, &mut dice(s))[0]).collect();
        assert!(firsts.len() >= 10, "{firsts:?}");
    }
}
