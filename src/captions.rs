//! A YouTube video's captions, used to time lyrics to what is actually heard in that
//! video rather than to the record it was cut from.

use crate::lyrics::Line;
use serde_json::Value;

pub struct Captions {
    /// Every word with the time it is heard (ms), in order.
    pub words: Vec<(u32, String)>,
    /// The captions as lines, without sound descriptions like "(door slams)".
    pub lines: Vec<Line>,
    /// Written by the uploader, as opposed to YouTube's speech recognition. Only
    /// written ones are fit to be read; the automatic ones mishear too much, though
    /// their timing is good enough to place words that are known from elsewhere.
    pub written: bool,
    /// Whether each word carries the time it is really heard at. Captions that only
    /// time their lines have their words spread evenly over them, which is good enough
    /// to find where a line belongs but says nothing of when a word is sung.
    pub timed: bool,
}

/// A word boiled down for comparing.
pub(crate) fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The captions of the video `id`: the uploader's own when there are any (English
/// first), otherwise YouTube's automatic ones in the language of the video.
pub fn fetch(id: &str) -> Option<Captions> {
    // Not while YouTube refuses this computer: asking keeps the refusal going.
    if crate::youtube::holding_extras() {
        return None;
    }
    let pass = crate::limits::YOUTUBE.gate().ok()?;
    crate::youtube::asked("captions");
    let out = crate::procs::output_within(crate::youtube::yt_dlp(&pass)
        .args(["--no-js-runtimes", "--no-warnings", "--no-playlist", "--skip-download", "-J", "--"])
        .arg(format!("https://www.youtube.com/watch?v={id}")), std::time::Duration::from_secs(30))
        .ok()?;
    if let Some(error) = String::from_utf8_lossy(&out.stderr).lines().rev().find(|l| l.contains("ERROR")) {
        crate::youtube::saw_error(&pass, id, error);
    }
    let info: Value = serde_json::from_slice(&out.stdout).ok()?;
    let pick = |tracks: &Value, want: &dyn Fn(&str) -> bool| -> Option<String> {
        let (_, formats) = tracks.as_object()?.iter().find(|(lang, _)| want(lang))?;
        formats.as_array()?.iter().find(|f| f["ext"] == "json3")?["url"].as_str().map(str::to_owned)
    };
    let (subs, auto) = (&info["subtitles"], &info["automatic_captions"]);
    let own = pick(subs, &|l| l.starts_with("en")).or_else(|| pick(subs, &|l| l != "live_chat"));
    let written = own.is_some();
    let url = own.or_else(|| pick(auto, &|l| l.ends_with("-orig")).or_else(|| pick(auto, &|l| l == "en")))?;
    // (YouTube's own: asked through its gate, as everything of YouTube's is.)
    let body: Value = crate::youtube::ask_youtube(&crate::limits::YOUTUBE.gate().ok()?, &url, None, 8)?;
    read(&body, written)
}

/// Captions from YouTube's json3 `body`.
fn read(body: &Value, written: bool) -> Option<Captions> {
    let (mut words, mut lines, mut timed) = (Vec::new(), Vec::new(), 0);
    for event in body["events"].as_array()? {
        let (Some(start), Some(segs)) = (event["tStartMs"].as_u64(), event["segs"].as_array()) else { continue };
        let length = event["dDurationMs"].as_u64().unwrap_or(2000);
        let mut text = String::new();
        for seg in segs {
            let part = seg["utf8"].as_str().unwrap_or_default();
            text.push_str(part);
            let at = start + seg["tOffsetMs"].as_u64().unwrap_or(0);
            // Automatic captions time every word; written ones only the line, so its
            // words are spread evenly over it.
            let said: Vec<String> = part.split_whitespace().map(plain).filter(|w| !w.is_empty()).collect();
            let spread = if segs.len() == 1 { length / said.len().max(1) as u64 } else { 0 };
            if segs.len() > 1 || said.len() == 1 {
                timed += said.len();
            }
            words.extend(said.into_iter().enumerate().map(|(i, w)| ((at + spread * i as u64) as u32, w)));
        }
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let sound = text.starts_with(['(', '[']) && text.ends_with([')', ']']);
        if !text.is_empty() && !sound {
            lines.push((Some(start as u32), text.trim_start_matches("- ").to_owned()));
        }
    }
    // In order of time, as everything after takes them to be: events need not come in
    // order (one overlapping the next), and a word out of place would put a later line
    // before an earlier one.
    words.sort_by_key(|(at, _)| *at);
    let timed = timed * 10 >= words.len() * 9;
    (words.len() >= 20).then_some(Captions { words, lines, written, timed })
}

/// `lyrics` (timed for some other cut of the song) re-timed to the video whose
/// captions are `heard`, or nothing when the two cannot be confidently lined up.
///
/// Each lyric line is looked for in the captions; every place it could be gives a
/// possible shift. The shift most lines agree on is the answer, and it is followed
/// line by line, so a video with a break in the middle shifts again where it resumes.
/// Also says how many lines were found in the captions, to tell a good fit from a poor one.
pub fn align(lyrics: &[Line], heard: &[(u32, String)]) -> Option<(usize, Vec<Line>)> {
    const NEAR: i64 = 1500;
    // For every line, the shifts at which it matches the captions.
    let fits: Vec<Vec<i64>> = lyrics
        .iter()
        .map(|(at, text)| {
            let (Some(at), words) = (*at, text.split_whitespace().map(plain).filter(|w| !w.is_empty()).collect::<Vec<_>>()) else { return Vec::new() };
            if words.len() < 3 {
                return Vec::new();
            }
            let span = words.len() + words.len() / 2 + 1;
            let mut fits: Vec<i64> = Vec::new();
            for (j, (time, word)) in heard.iter().enumerate() {
                if *word != words[0] {
                    continue;
                }
                let window = &heard[j..(j + span).min(heard.len())];
                let same = words.iter().filter(|w| window.iter().any(|(_, h)| h == *w)).count();
                let shift = *time as i64 - at as i64;
                if same * 10 >= words.len() * 7 && fits.last().is_none_or(|last| (shift - last).abs() > NEAR) {
                    fits.push(shift);
                }
            }
            fits
        })
        .collect();
    // How many of the lines `from..to` have a fit near `shift`, and the middle of those fits.
    let support = |from: usize, to: usize, shift: i64| -> (usize, i64) {
        let mut near: Vec<i64> = fits[from..to].iter().filter_map(|f| f.iter().copied().filter(|s| (s - shift).abs() <= NEAR).min_by_key(|s| (s - shift).abs())).collect();
        near.sort_unstable();
        (near.len(), near.get(near.len() / 2).copied().unwrap_or(shift))
    };
    let matchable = fits.iter().filter(|f| !f.is_empty()).count();
    let (votes, overall) = fits.iter().flatten().map(|s| support(0, fits.len(), *s)).max_by_key(|(votes, _)| *votes)?;
    if votes < 4 || votes * 4 < matchable {
        return None;
    }
    // `settled` is the shift agreed on for this stretch of the song; `shift` is that,
    // fine-tuned by the lines close by. Tuning starts from `settled` every time, so a
    // run of repeated lines cannot walk it away step by step.
    let (mut settled, mut shift) = (overall, overall);
    let mut floor = 0u32;
    let mut out = Vec::with_capacity(lyrics.len());
    for (i, (at, text)) in lyrics.iter().enumerate() {
        let (from, to) = (i.saturating_sub(3), (i + 4).min(fits.len()));
        match support(from, to, settled) {
            // The lines around here still agree with the shift in use: keep it, refined.
            (n, middle) if n >= 2 => shift = middle,
            // They do not: move to another shift only when the lines here clearly agree on one.
            _ => {
                if let Some((_, other)) = fits[from..to].iter().flatten().map(|s| support(from, to, *s)).filter(|(n, _)| *n >= 4).max_by_key(|(n, _)| *n) {
                    settled = other;
                    shift = other;
                }
            }
        }
        // A line heard clearly apart from its neighbours (spoken parts are rarely paced
        // as on the record) goes where it is heard within ±3 s; the shift in use stays
        // for the rest. Only when there is one such place: a repeated line has several
        // and proves nothing. Timestamps stay monotonically non-decreasing so an outlier
        // can never invert `rposition` or jump the highlight backward.
        const OWN_MAX_MS: i64 = 3_000;
        let mut close = fits[i].iter().copied().filter(|s| (s - shift).abs() <= OWN_MAX_MS);
        let own = close.next().filter(|s| (s - shift).abs() >= 1200 && close.next().is_none());
        let placed = at.map(|at| {
            let t = ((at as i64 + own.unwrap_or(shift)).max(0) as u32).max(floor);
            floor = t;
            t
        });
        out.push((placed, text.clone()));
    }
    Some((votes, out))
}

/// `lyrics` that have no times at all, timed from the captions: each line is looked for
/// after the one before it, and lines that are not found are spaced between those that
/// are. Nothing when too few lines can be found to trust the result.
pub fn place(lyrics: &[Line], heard: &[(u32, String)]) -> Option<Vec<Line>> {
    let mut times: Vec<Option<u32>> = vec![None; lyrics.len()];
    let (mut from, mut found, mut wordy) = (0usize, 0usize, 0usize);
    for (i, (_, text)) in lyrics.iter().enumerate() {
        let words: Vec<String> = text.split_whitespace().map(plain).filter(|w| !w.is_empty()).collect();
        if words.len() < 3 {
            continue;
        }
        wordy += 1;
        let span = words.len() + words.len() / 2 + 1;
        // Not further on than the next minute or so of the video: a line that is not
        // where it should be is skipped rather than matched to a later repeat.
        let reach = heard.get(from).map_or(0, |(at, _)| at + 75_000);
        let hit = (from..heard.len()).take_while(|j| heard[*j].0 <= reach).find(|j| {
            let window = &heard[*j..(*j + span).min(heard.len())];
            (heard[*j].1 == words[0] || heard[*j].1 == words[1]) && words.iter().filter(|w| window.iter().any(|(_, h)| h == *w)).count() * 10 >= words.len() * 7
        });
        if let Some(j) = hit {
            times[i] = Some(heard[j].0);
            from = j + words.len() / 2;
            found += 1;
        }
    }
    if found < 6 || found * 5 < wordy * 2 {
        return None;
    }
    // Lines between two found ones share the time between them; before the first and
    // after the last there is nothing to go by, so they sit with their neighbour.
    let known: Vec<(usize, u32)> = times.iter().enumerate().filter_map(|(i, t)| t.map(|t| (i, t))).collect();
    for pair in known.windows(2) {
        let ((a, ta), (b, tb)) = (pair[0], pair[1]);
        for i in a + 1..b {
            times[i] = Some(ta + (tb.saturating_sub(ta) as u64 * (i - a) as u64 / (b - a) as u64) as u32);
        }
    }
    let (first, last) = (*known.first()?, *known.last()?);
    Some(lyrics.iter().enumerate().map(|(i, (_, text))| (Some(times[i].unwrap_or(if i < first.0 { first.1 } else { last.1 })), text.clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Events that come out of order (one overlapping the line before) still give their
    /// words in order of time, so lines placed from them never run backwards.
    #[test]
    fn words_come_in_order_of_time_whatever_order_the_events_came_in() {
        let lines = ["one two three four five", "six seven eight nine ten", "eleven twelve thirteen fourteen fifteen", "sixteen seventeen eighteen nineteen twenty"];
        // Each line's event at 10 s apart, given last first.
        let events: Vec<Value> = lines.iter().enumerate().rev().map(|(i, l)| serde_json::json!({ "tStartMs": 1000 + i as u64 * 10_000, "dDurationMs": 4000, "segs": [{ "utf8": l }] })).collect();
        let caps = read(&serde_json::json!({ "events": events }), true).unwrap();
        assert!(caps.words.windows(2).all(|w| w[0].0 <= w[1].0), "{:?}", caps.words);
        // And a word is found by the time it's sung.
        assert_eq!(crate::lyrics::sung("six seven eight", 11_000, Some(15_000), 11_500, &caps.words).map(|n| n > 0), Some(true));
    }

    /// An outlier line 9 s off must NOT hijack its timestamp beyond ±3,000 ms, and
    /// timestamps across lines must remain monotonically non-decreasing so `rposition`
    /// can never invert or jump backward.
    #[test]
    fn align_clamps_outliers_within_three_seconds_and_stays_monotonic() {
        let texts = [
            "alpha beta gamma delta",
            "epsilon zeta eta theta",
            "iota kappa lambda mu",
            "nu xi omicron pi",
            "rho sigma tau upsilon",
            "phi chi psi omega",
        ];
        let lyrics: Vec<Line> = texts.iter().enumerate().map(|(i, t)| (Some((i as u32 + 1) * 10_000), (*t).to_owned())).collect();
        // True shift is +5_000 ms, except line 2 ("iota kappa lambda mu", at 30_000) is
        // heard 9_000 ms late (at 44_000 instead of 35_000).
        let mut heard: Vec<(u32, String)> = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            let base = (i as u32 + 1) * 10_000 + 5_000 + if i == 2 { 9_000 } else { 0 };
            for (k, w) in text.split_whitespace().enumerate() {
                heard.push((base + k as u32 * 200, w.to_owned()));
            }
        }
        heard.sort_by_key(|(ms, _)| *ms);
        let (_, aligned) = align(&lyrics, &heard).expect("should align");
        let times: Vec<u32> = aligned.iter().map(|(ms, _)| ms.unwrap()).collect();
        // Strictly non-decreasing across all lines.
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "non-monotonic: {times:?}");
        // Outlier line 2 (9 s off) stays within ±3_000 ms of its neighbours' shift (35_000).
        assert!(times[2].abs_diff(35_000) <= 3_000, "outlier not clamped: {times:?}");

        // Even when an `own` shift is within ±3_000 ms (+2_500 ms) and the next line is
        // only 1_000 ms later on the record, output timestamps still never go backward.
        let tight: Vec<Line> = vec![
            (Some(10_000), texts[0].into()),
            (Some(20_000), texts[1].into()),
            (Some(30_000), texts[2].into()),
            (Some(31_000), texts[3].into()),
            (Some(50_000), texts[4].into()),
            (Some(60_000), texts[5].into()),
        ];
        let mut heard2: Vec<(u32, String)> = Vec::new();
        for (i, (at, text)) in tight.iter().enumerate() {
            let base = at.unwrap() + 5_000 + if i == 2 { 2_500 } else { 0 };
            for (k, w) in text.split_whitespace().enumerate() {
                heard2.push((base + k as u32 * 100, w.to_owned()));
            }
        }
        heard2.sort_by_key(|(ms, _)| *ms);
        let (_, aligned2) = align(&tight, &heard2).expect("should align tight");
        let times2: Vec<u32> = aligned2.iter().map(|(ms, _)| ms.unwrap()).collect();
        assert!(times2.windows(2).all(|w| w[0] <= w[1]), "inverted after own shift: {times2:?}");
        assert!(times2[2].abs_diff(35_000) <= 3_000, "{times2:?}");
    }
}
