//! How shuffle deals its order, and what smart shuffle mixes in.
//!
//! Shuffle is still a shuffle: every song of the queue once a pass, nothing dropped,
//! the song playing first. Within that, the deal leans: a song skipped again and again
//! tends to come later, one not heard for a long while sooner, and the same artist is
//! not put twice in a row where another order avoids it.
//!
//! Smart shuffle is shuffle with songs like the list mixed in, one after every two or
//! three of its own (see `player::State::smart_fill`). The songs come from autoplay's
//! own asking (`autoplay::Picks`, the same batches, the same one-at-a-time, spacing and
//! backoff), seeded on the list's songs in turn; only a song starting asks, or smart
//! shuffle being turned on with none waiting. Those new to the listener, and like the
//! list, go first (see `fit`).

use crate::api::Track;
use std::collections::HashMap;

/// How many of the songs to come smart shuffle keeps its suggestions mixed into.
pub const WINDOW: usize = 28;

/// How many of the list's songs come before a suggestion after `t`: two or three, as
/// the song has it (the same for every fill).
pub fn gap_after(t: &Track) -> usize {
    2 + (t.uri.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) & 1) as usize
}

/// A song as one song, wherever it is from: its lead artist and its title, boiled
/// down (no brackets, no "Artist - " on an upload). A Spotify record and its YouTube
/// upload are one.
pub fn song_key(t: &Track) -> (String, String) {
    let (artist, title, _) = crate::lyrics::wanted(t);
    let lead = artist.split([',', '&']).next().unwrap_or_default();
    (crate::lyrics::norm(lead), crate::lyrics::norm(&crate::lyrics::unbracketed(&title)))
}

/// A song's lead artist, boiled down: two suggestions with the same one aren't put
/// together, nor next to the list's songs by them. Empty when not known.
pub fn artist_of(t: &Track) -> String {
    crate::lyrics::norm(&crate::stats::first_artist(t))
}

/// What is known of a suggestion before it is mixed in (see `fit`).
#[derive(Clone, Default, Debug)]
pub struct Known {
    /// When it was last heard (unix seconds), if ever.
    pub last: Option<u64>,
    /// Liked or saved already: in the listener's library.
    pub saved: bool,
    /// How like the list it is, 0 to 1: by one of its artists, or of their families of
    /// sound (as far as already known here: nothing is looked up for it).
    pub like: f32,
    /// Decayed artist affinity in `[-1.0, +1.0]` from `TasteModel`.
    pub artist_score: f32,
    /// Decayed track affinity in `[-1.0, +1.0]` from `TasteModel`.
    pub track_score: f32,
    /// Soft cooldown multiplier `C(t, now)` in `[0.05, 1.0]`, when known.
    pub cooldown: Option<f32>,
    /// Whether this candidate is a YouTube/SoundCloud upload (not an official record).
    pub upload: bool,
    /// Upload version class when `upload` is true (`None` for studio records).
    pub upload_class: Option<crate::blend::UploadClass>,
    /// Upload intent of the active playlist / session (`Studio` by default).
    pub intent: crate::blend::Intent,
    /// True when >= 50% of the active playlist's tracks are themselves uploads (e.g. a
    /// YouTube playlist), in which case Studio upload discounting is skipped.
    pub list_upload_heavy: bool,
}

/// Heard within this long, a song isn't fully novel yet (seconds).
#[cfg(test)]
pub const FRESH_AFTER: u64 = 60 * 86_400;

/// How far ahead a suggestion goes: smooth novelty (`1.5 * (1 - exp(-days/30))` when not
/// in library), likeness to the list, continuous `TasteModel` artist/track affinity, and
/// intent-aware upload weighting, scaled by soft cooldown `C(t, now)`.
pub fn fit(k: &Known, now: u64) -> f32 {
    let mut novelty = if k.saved {
        0.0
    } else {
        match k.last {
            None => 1.5,
            Some(at) => {
                let days = now.saturating_sub(at) as f32 / 86_400.0;
                1.5 * (1.0 - (-days / 30.0).exp())
            }
        }
    };
    let (upload_scale, intent_bonus) = if k.upload {
        match (k.intent, k.upload_class) {
            (crate::blend::Intent::Studio, _) if k.list_upload_heavy => (1.0, 0.0),
            (crate::blend::Intent::Studio, _) => {
                novelty = novelty.min(0.75);
                (0.65, 0.0)
            }
            (crate::blend::Intent::Unreleased, Some(crate::blend::UploadClass::UnreleasedOrDemo)) => (1.0, 0.35),
            (crate::blend::Intent::Unreleased, Some(crate::blend::UploadClass::RemixOrFlip)) => {
                novelty = novelty.min(0.75);
                (0.50, 0.0)
            }
            (crate::blend::Intent::Unreleased, _) => (1.0, 0.0),
            (crate::blend::Intent::Live, Some(crate::blend::UploadClass::LiveOrSession)) => (1.0, 0.35),
            (crate::blend::Intent::Live, Some(crate::blend::UploadClass::RemixOrFlip)) => {
                novelty = novelty.min(0.75);
                (0.50, 0.0)
            }
            (crate::blend::Intent::Live, _) => (0.85, 0.0),
            (crate::blend::Intent::Remix, Some(crate::blend::UploadClass::RemixOrFlip)) => (1.0, 0.35),
            (crate::blend::Intent::Remix, _) => (0.90, 0.0),
        }
    } else {
        (1.0, 0.0)
    };
    let score = (novelty + 0.9 * k.like.clamp(0.0, 1.0) + 0.6 * k.artist_score.clamp(-1.0, 1.0) + 0.4 * k.track_score.clamp(-1.0, 1.0) + intent_bonus).max(0.01);
    score * upload_scale * k.cooldown.unwrap_or(1.0)
}

/// Strips trailing bracketed or separator-delimited remix suffixes and trailing
/// remix/club marker words from a title for exact normalized title matching.
fn strip_remix_suffix(title: &str) -> String {
    const REMIX_WORDS: [&str; 12] = ["remix", "remixes", "edit", "edits", "flip", "flips", "bootleg", "bootlegs", "vip", "dub", "mashup", "mash"];
    const TRAILING_MODS: [&str; 15] = ["remix", "remixes", "edit", "edits", "flip", "flips", "bootleg", "bootlegs", "vip", "dub", "mashup", "mash", "club", "extended", "dj"];
    let mut base = crate::lyrics::unbracketed(title);
    for sep in [" - ", " | ", " / "] {
        if let Some((head, tail)) = base.rsplit_once(sep) {
            let tail_has_remix = tail.split_whitespace().any(|w| {
                let low: String = w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
                REMIX_WORDS.contains(&low.as_str())
            });
            if tail_has_remix && !head.trim().is_empty() {
                base = head.trim().to_owned();
                break;
            }
        }
    }
    let mut words: Vec<&str> = base.split_whitespace().collect();
    while let Some(last) = words.last() {
        let low: String = last.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        if TRAILING_MODS.contains(&low.as_str()) {
            words.pop();
        } else if low == "up" && words.len() >= 2 && words[words.len() - 2].eq_ignore_ascii_case("mash") {
            // ("Mash up" is a marker; "up" alone is the title's: "Wake Up".)
            words.truncate(words.len() - 2);
        } else {
            break;
        }
    }
    words.join(" ")
}

/// Zero-clone iterator variant of `is_playlist_remix_dup`: matches ONLY by exact
/// normalized `song_key` / title equality (after stripping bracket & trailing remix
/// suffixes), never raw substring `.contains()` or fuzzy recording matching.
pub fn is_playlist_remix_dup_iter<'a>(candidate: &Track, list_tracks: impl IntoIterator<Item = &'a Track>, songs: &std::collections::HashSet<(String, String)>) -> bool {
    if crate::blend::title_class(candidate) != Some(crate::blend::UploadClass::RemixOrFlip) {
        return false;
    }
    let k = song_key(candidate);
    if !k.0.is_empty() && !k.1.is_empty() && songs.contains(&k) {
        return true;
    }
    let (cand_artist, cand_title, _) = crate::lyrics::wanted(candidate);
    let stripped_title = strip_remix_suffix(&cand_title);
    let stripped = Track {
        name: stripped_title.clone(),
        artists: cand_artist.clone(),
        ..candidate.clone()
    };
    let sk = song_key(&stripped);
    if !sk.0.is_empty() && !sk.1.is_empty() && songs.contains(&sk) {
        return true;
    }
    let stripped_norm = crate::lyrics::norm(&stripped_title);
    if stripped_norm.is_empty() {
        return false;
    }
    let cand_all_norm = format!(" {} ", crate::lyrics::norm(&format!("{} {} {}", candidate.name, candidate.artists, cand_artist)));
    let cand_by = crate::catalog::by(candidate);
    list_tracks.into_iter().any(|l| {
        let lk = song_key(l);
        if lk.0.is_empty() || lk.1.is_empty() {
            return false;
        }
        let artist_match = cand_all_norm.contains(&format!(" {} ", lk.0)) || crate::catalog::one_artist(&crate::catalog::by(l), &cand_by);
        artist_match && stripped_norm == lk.1
    })
}

/// Whether `candidate` is a `RemixOrFlip` of a song already in the active playlist.
#[cfg(test)]
pub fn is_playlist_remix_dup(candidate: &Track, list_tracks: &[Track], songs: &std::collections::HashSet<(String, String)>) -> bool {
    is_playlist_remix_dup_iter(candidate, list_tracks.iter(), songs)
}

/// Derives a 7-family vector from cached Discogs styles/genres when `KNOWN_KINDS` is empty.
fn kinds_from_genres(t: &Track) -> Option<[f32; 7]> {
    let g = crate::genres::of(t)?;
    let text: String = g.styles.iter().chain(&g.genres).map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(" ");
    let mut out = crate::dig::families_in(&text);
    let total: f32 = out.iter().sum();
    if total > 0.0 {
        out.iter_mut().for_each(|v| *v /= total);
        Some(out)
    } else {
        None
    }
}

/// How far ahead each of `found` goes as a suggestion for the list whose artists are
/// `list` (boiled down as `artist_of`), by uri (see `fit`): from the listening log,
/// cross-platform library, families of sound (or cached Discogs styles), and `TasteModel`.
/// Nothing is asked of any service; read before the player's state is locked.
pub fn judge(found: &[Track], list: &std::collections::HashSet<String>, intent: crate::blend::Intent, list_upload_heavy: bool, now: u64) -> HashMap<String, f32> {
    if found.is_empty() {
        return HashMap::new();
    }
    let last = crate::stats::last_played();
    let mut list_kinds = [0.0f32; 7];
    // (A long list's artists, as many as tell its sound.)
    for kinds in list.iter().take(60).filter_map(|a| crate::dig::artist_families_known(a)) {
        list_kinds.iter_mut().zip(kinds).for_each(|(k, v)| *k += v);
    }
    found
        .iter()
        .map(|t| {
            let artist = artist_of(t);
            let kinds = (!artist.is_empty()).then(|| crate::dig::artist_families_known(&artist)).flatten().or_else(|| kinds_from_genres(t));
            let (track_score, artist_score, cooldown) = crate::taste::scores_for(t, now);
            let upload = crate::blend::is_upload(t);
            let upload_class = upload.then(|| crate::blend::title_class(t).unwrap_or(crate::blend::UploadClass::UndergroundOriginal));
            let known = Known {
                last: crate::stats::played_at(&last, t),
                saved: crate::taste::in_library(t),
                like: likeness(&artist, kinds, list, list_kinds),
                artist_score,
                track_score,
                cooldown: Some(cooldown),
                upload,
                upload_class,
                intent,
                list_upload_heavy,
            };
            (t.uri.clone(), fit(&known, now))
        })
        .collect()
}

/// How like the list's artists (`list`, boiled down as `artist_of`) a song by `artist`
/// is: 1 by one of them, else how far its families of sound (`kinds`) and theirs
/// (`list_kinds`, summed) go together.
pub fn likeness(artist: &str, kinds: Option<[f32; 7]>, list: &std::collections::HashSet<String>, list_kinds: [f32; 7]) -> f32 {
    if !artist.is_empty() && list.contains(artist) {
        return 1.0;
    }
    let Some(kinds) = kinds else { return 0.0 };
    let dot: f32 = kinds.iter().zip(list_kinds).map(|(a, b)| a * b).sum();
    let size = |v: &[f32; 7]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    let (a, b) = (size(&kinds), size(&list_kinds));
    if a == 0.0 || b == 0.0 { 0.0 } else { (dot / (a * b)).clamp(0.0, 1.0) * 0.9 }
}

/// What the deal knows of a song.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Hint {
    /// The lead artist, boiled down: two songs with the same one aren't put together.
    pub artist: String,
    /// Times skipped early lately (see `dig::skip_times`).
    pub skips: u32,
    /// When it was last heard (unix seconds), if ever.
    pub last: Option<u64>,
    /// Unified `TasteModel` multiplier `M(t, now)` when computed via `hints`.
    pub affinity: Option<f32>,
}

/// The hint for a song nothing is known of beyond itself.
pub fn plain(t: &Track) -> Hint {
    Hint { artist: crate::stats::first_artist(t).to_lowercase(), ..Default::default() }
}

/// What the deal knows of these songs, by uri: their skips, `TasteModel` multiplier,
/// and when each was last heard. Reads the listening log (kept read after the first
/// time), so it is gathered before the player's state is locked.
pub fn hints(tracks: &[Track]) -> HashMap<String, Hint> {
    let last = crate::stats::last_played();
    let now = crate::now_secs();
    tracks
        .iter()
        .map(|t| {
            (
                t.uri.clone(),
                Hint {
                    skips: crate::dig::skip_times(t),
                    last: crate::stats::played_at(&last, t),
                    affinity: Some(crate::taste::multiplier(t, now)),
                    ..plain(t)
                },
            )
        })
        .collect()
}

/// How much a song leans to coming early: recency multiplied by continuous `TasteModel`
/// affinity `M(t, now)` (falling back to `1 / (1 + skips)` when `affinity` is unset).
fn weight(h: &Hint, now: u64) -> f64 {
    let days = h.last.map_or(60.0, |at| now.saturating_sub(at) as f64 / 86_400.0);
    let recency = 1.0 + days.min(180.0) / 60.0;
    match h.affinity {
        Some(m) => recency * (m as f64).max(0.01),
        None => recency / (1.0 + h.skips as f64),
    }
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
        Hint { artist: artist.into(), skips: 0, last: Some(NOW - 30 * DAY), affinity: None }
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
            let hints: Vec<Hint> = (0..23).map(|i| Hint { artist: format!("a{}", i % 4), skips: (i % 5) as u32, last: (i % 3 > 0).then(|| NOW - i as u64 * DAY), affinity: None }).collect();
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

    #[test]
    fn taste_affinity_multiplier_weights_shuffle_and_smart_fit() {
        // Songs 0 and 1 have high positive affinity (1.8), songs 2 and 3 are cooled down (0.05).
        let hints: Vec<Hint> = (0..10)
            .map(|i| Hint {
                affinity: Some(if i < 2 { 1.8 } else if i < 4 { 0.05 } else { 1.0 }),
                ..by(&format!("a{i}"))
            })
            .collect();
        let places = mean_places(&hints);
        let neutral = places[4..].iter().sum::<f64>() / 6.0;
        assert!(places[0] < neutral - 0.5 && places[1] < neutral - 0.5, "loved songs come earlier: {places:?}");
        assert!(places[2] > neutral + 2.0 && places[3] > neutral + 2.0, "cooled songs step back: {places:?}");

        // Smart shuffle fit: smooth novelty + affinity + cooldown scaling.
        let fresh = Known { last: None, saved: false, like: 0.5, artist_score: 0.5, track_score: 0.3, cooldown: Some(1.0), ..Default::default() };
        let cooled = Known { cooldown: Some(0.05), ..fresh.clone() };
        assert!(fit(&fresh, NOW) > fit(&cooled, NOW) * 15.0);
    }

    #[test]
    fn fit_discounts_uploads_on_studio_and_welcomes_leaks_on_unreleased() {
        let studio_record = Known { last: None, saved: false, like: 1.0, artist_score: 0.4, track_score: 0.0, cooldown: Some(1.0), upload: false, upload_class: None, intent: crate::blend::Intent::Studio, list_upload_heavy: false };
        let studio_related = Known { like: 0.5, artist_score: 0.0, ..studio_record.clone() };
        let sc_upload_studio = Known {
            upload: true,
            upload_class: Some(crate::blend::UploadClass::UndergroundOriginal),
            intent: crate::blend::Intent::Studio,
            ..studio_record.clone()
        };
        assert!(fit(&studio_record, NOW) > fit(&sc_upload_studio, NOW), "studio record must outscore unheard upload on Studio");
        assert!(fit(&studio_related, NOW) > fit(&sc_upload_studio, NOW), "related studio record must outscore unheard upload by playlist artist on Studio");

        // On an upload-heavy playlist (e.g. YouTube playlist), Studio upload discount is skipped.
        let yt_playlist_upload = Known { list_upload_heavy: true, ..sc_upload_studio.clone() };
        assert!((fit(&yt_playlist_upload, NOW) - fit(&studio_record, NOW)).abs() < 1e-5, "upload-heavy playlist skips Studio upload discount");

        // On Intent::Unreleased (e.g. Ye leaks playlist), UnreleasedOrDemo is welcomed first-class
        // and boosted above plain records and remixes.
        let leak_unrel = Known {
            upload: true,
            upload_class: Some(crate::blend::UploadClass::UnreleasedOrDemo),
            intent: crate::blend::Intent::Unreleased,
            ..studio_record.clone()
        };
        let remix_unrel = Known {
            upload: true,
            upload_class: Some(crate::blend::UploadClass::RemixOrFlip),
            intent: crate::blend::Intent::Unreleased,
            ..studio_record.clone()
        };
        assert!(fit(&leak_unrel, NOW) > fit(&studio_record, NOW), "UnreleasedOrDemo gets intent boost on Unreleased");
        assert!(fit(&leak_unrel, NOW) > fit(&remix_unrel, NOW) * 2.0, "RemixOrFlip is heavily discounted on Unreleased");
    }

    #[test]
    fn playlist_remix_dup_catches_bracketed_and_unbracketed_flips_without_false_positives() {
        let tr = |uri: &str, name: &str, artists: &str| Track { uri: uri.into(), name: name.into(), artists: artists.into(), ..Default::default() };
        let list = vec![
            tr("spotify:track:1", "Flashing Lights", "Kanye West"),
            tr("spotify:track:2", "Nights", "Frank Ocean"),
            tr("spotify:track:3", "Love", "Kendrick Lamar"),
        ];
        let songs: std::collections::HashSet<(String, String)> = list.iter().map(song_key).collect();

        // Bracketed and unbracketed remixes/flips of songs already in the playlist -> true.
        assert!(is_playlist_remix_dup(&tr("soundcloud:1", "Flashing Lights (Kaytranada Remix)", "Kanye West"), &list, &songs));
        assert!(is_playlist_remix_dup(&tr("soundcloud:2", "Kanye West - Flashing Lights - Kaytranada Flip", "Kaytranada"), &list, &songs));
        assert!(is_playlist_remix_dup(&tr("soundcloud:3", "Frank Ocean - Nights Club Bootleg", "DJ X"), &list, &songs));
        assert!(is_playlist_remix_dup(&tr("soundcloud:7", "Love (Club Remix)", "Kendrick Lamar"), &list, &songs));

        // Exact title equality: "Love Me (Club Remix)" must NOT falsely collide with playlist track "Love".
        assert!(!is_playlist_remix_dup(&tr("soundcloud:8", "Love Me (Club Remix)", "Kendrick Lamar"), &list, &songs));
        assert!(!is_playlist_remix_dup(&tr("soundcloud:9", "Love Me Club Remix", "Kendrick Lamar"), &list, &songs));

        // Different song by same artist, or same title by different artist, or non-remix -> false.
        assert!(!is_playlist_remix_dup(&tr("soundcloud:4", "Kanye West - Street Lights (Remix)", "DJ X"), &list, &songs));
        assert!(!is_playlist_remix_dup(&tr("soundcloud:5", "Other Artist - Flashing Lights (Remix)", "Other Artist"), &list, &songs));
        assert!(!is_playlist_remix_dup(&tr("soundcloud:6", "Kanye West - Flashing Lights (Unreleased Demo)", "vault"), &list, &songs));
    }

    /// A trailing "up" is part of the title ("Wake Up"); only "mash up" is a marker.
    #[test]
    fn a_trailing_up_stays_unless_it_is_a_mash_up() {
        assert_eq!(strip_remix_suffix("Wake Up Remix"), "Wake Up");
        assert_eq!(strip_remix_suffix("Wake Up Mash Up"), "Wake Up");
        assert_eq!(strip_remix_suffix("Wake Up Mashup"), "Wake Up");
        assert_eq!(strip_remix_suffix("Part 1 - Wake Up (Remix)"), "Part 1 - Wake Up");
        assert_eq!(strip_remix_suffix("Wake Up - Mash Up"), "Wake Up");
        let tr = |uri: &str, name: &str, artists: &str| Track { uri: uri.into(), name: name.into(), artists: artists.into(), ..Default::default() };
        let list = vec![tr("spotify:track:w", "Wake Up", "Arcade Fire"), tr("spotify:track:x", "Wake", "Arcade Fire")];
        let songs: std::collections::HashSet<(String, String)> = list[..1].iter().map(song_key).collect();
        assert!(is_playlist_remix_dup(&tr("soundcloud:w", "Wake Up Remix", "Arcade Fire"), &list[..1], &songs));
        let songs: std::collections::HashSet<(String, String)> = list[1..].iter().map(song_key).collect();
        assert!(!is_playlist_remix_dup(&tr("soundcloud:w", "Wake Up Remix", "Arcade Fire"), &list[1..], &songs), "not taken for \"Wake\"");
    }
}
