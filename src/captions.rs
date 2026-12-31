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

/// A word boiled down for comparing (see `fold::plain`): accents folded too, so
/// captions that leave them off still match the words as written.
pub(crate) fn plain(word: &str) -> String {
    crate::fold::plain(word)
}

/// Which captions to time the words by, of the languages a video has them in
/// (`written` by the uploader, `auto` YouTube's speech recognition, whose "-orig" is
/// in the language sung), as (language, written). The words are matched in the
/// language they are sung in, so captions in that language lead: the uploader's,
/// then YouTube's own hearing of it. English comes after: on a song sung in another
/// language it is a translation, whose words are never the ones heard. `native` is
/// the video's language as YouTube files it; else its "-orig" captions say, else
/// the script of the song's title (`script`).
fn choose<'a>(written: &[&'a str], auto: &[&'a str], native: Option<&'a str>, script: Option<&'a str>) -> Option<(String, bool)> {
    let native = native.or_else(|| auto.iter().find_map(|l| l.strip_suffix("-orig"))).or(script);
    let is = |l: &str, want: &str| l == want || l.strip_prefix(want).is_some_and(|rest| rest.starts_with('-'));
    let written: Vec<&str> = written.iter().copied().filter(|l| *l != "live_chat").collect();
    let in_written = |want: &str| written.iter().find(|l| is(l, want)).map(|l| (l.to_string(), true));
    let in_auto = |want: &dyn Fn(&str) -> bool| auto.iter().find(|l| want(l)).map(|l| (l.to_string(), false));
    native
        .and_then(in_written)
        .or_else(|| in_auto(&|l| l.ends_with("-orig")))
        .or_else(|| native.and_then(|n| in_auto(&|l| is(l, n))))
        .or_else(|| in_written("en"))
        .or_else(|| in_auto(&|l| l == "en"))
        .or_else(|| written.first().map(|l| (l.to_string(), true)))
}

/// The captions of the video `id`, in the language it is sung in when it has them
/// (see `choose`): the uploader's own when there are any, otherwise YouTube's
/// automatic ones. `title` is the song's, whose script hints at that language.
pub fn fetch(id: &str, title: &str) -> Option<Captions> {
    // Not while YouTube refuses this computer: asking keeps the refusal going.
    if crate::youtube::holding_extras() {
        return None;
    }
    let pass = crate::limits::YOUTUBE_MEDIA.gate().ok()?;
    crate::youtube::asked("captions");
    let out = crate::procs::output_within(crate::youtube::yt_dlp(&pass)
        .args(["--no-js-runtimes", "--no-warnings", "--no-playlist", "--skip-download", "-J", "--"])
        .arg(format!("https://www.youtube.com/watch?v={id}")), std::time::Duration::from_secs(30))
        .ok()?;
    if let Some(error) = String::from_utf8_lossy(&out.stderr).lines().rev().find(|l| l.contains("ERROR")) {
        crate::youtube::saw_error(&pass, id, error);
    }
    let info: Value = serde_json::from_slice(&out.stdout).ok()?;
    fn langs(v: &Value) -> Vec<&str> {
        v.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default()
    }
    let (subs, auto) = (&info["subtitles"], &info["automatic_captions"]);
    let (lang, written) = choose(&langs(subs), &langs(auto), info["language"].as_str(), crate::fold::script_lang(title))?;
    let tracks = if written { subs } else { auto };
    let url = tracks[lang.as_str()].as_array()?.iter().find(|f| f["ext"] == "json3")?["url"].as_str()?.to_owned();
    // (YouTube's own: asked through its gate, as everything of YouTube's is.)
    let body: Value = crate::youtube::ask_youtube(&crate::limits::YOUTUBE_MEDIA.gate().ok()?, &url, None, 8)?;
    read(&body, written)
}

/// Captions from YouTube's json3 `body`.
fn read(body: &Value, written: bool) -> Option<Captions> {
    let (mut words, mut lines, mut timed) = (Vec::new(), Vec::new(), 0);
    for event in body["events"].as_array()? {
        let (Some(start), Some(segs)) = (event["tStartMs"].as_u64(), event["segs"].as_array()) else { continue };
        let length = event["dDurationMs"].as_u64().unwrap_or(2000);
        let mut text = String::new();
        for (s, seg) in segs.iter().enumerate() {
            let part = seg["utf8"].as_str().unwrap_or_default();
            text.push_str(part);
            let offset = seg["tOffsetMs"].as_u64().unwrap_or(0);
            let at = start + offset;
            // Automatic captions time every word; written ones only the line, so its
            // words are spread evenly over it. A piece of several words (Chinese and
            // Japanese come a character at a time: see `fold::tokens`) is
            // spread over the time until the next piece, as a line is.
            let said: Vec<String> = crate::fold::tokens(part);
            let until = segs.get(s + 1).and_then(|n| n["tOffsetMs"].as_u64()).unwrap_or(length).max(offset);
            let spread = (until - offset) / said.len().max(1) as u64;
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

/// How far apart two lines' shifts (when heard less when written) may be and still be
/// the same stretch of the video.
const NEAR: i64 = 1500;

/// A line's words for matching (see `fold::tokens`), when there are enough of them to
/// find it by: three words, or four characters of a language written without spaces
/// (see `fold::unspaced`).
fn findable(text: &str) -> Option<Vec<String>> {
    let words = crate::fold::tokens(text);
    let unspaced = words.iter().any(|w| w.chars().all(crate::fold::unspaced));
    (words.len() >= if unspaced { 4 } else { 3 }).then_some(words)
}

/// One place a line could be in the captions: when it begins there (ms), the index of
/// the first of its words found there, and how well it matches, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    at: u32,
    j: usize,
    score: f32,
}

/// How alike two words have to be to be taken as the same one heard (see `fold::alike`):
/// a dropped ending ("runnin'") is, a rhyme ("light", "night") isn't.
const SAME_WORD: f32 = 0.8;

/// Every place in `heard` where the words `line` could be, at most the eight best, in
/// order. A stretch of the captions about the line's length is scored by its words
/// there (a misheard one counting as far as it is alike) and by its pairs of words
/// there in order: a word n-gram match, rather than its first word exactly. A stretch
/// may begin at any of the line's first three words, so a line whose first word was
/// misheard or swallowed is still found. `per` is how long a word of it takes on the
/// record (ms), to work back from a later word to when the line begins.
fn spots(line: &[String], heard: &[(u32, String)], per: u32) -> Vec<Spot> {
    spots_from(line, heard, per, 0.55)
}

/// As `spots`, taking places that score `least` or better.
fn spots_from(line: &[String], heard: &[(u32, String)], per: u32, least: f32) -> Vec<Spot> {
    const MOST: usize = 8;
    let n = line.len();
    let span = n + n / 2 + 2;
    let mut out: Vec<Spot> = Vec::new();
    let mut last: Option<usize> = None;
    for j in 0..heard.len() {
        let Some(k) = line.iter().take(3).position(|w| crate::fold::alike(w, &heard[j].1) >= SAME_WORD) else { continue };
        let start = j - k.min(j);
        let window = &heard[start..(start + span).min(heard.len())];
        // Each word in order, a little past the one found before it (as far again as
        // words were missed): a word the line has twice ("game ... game") is its first
        // here, not its second, which would put the line a breath late.
        let (mut uni, mut after, mut missed) = (0.0, 0usize, 0usize);
        let found: Vec<Option<usize>> = line
            .iter()
            .map(|w| {
                let reach = (after + 4 + missed).min(window.len());
                let mut best: Option<(usize, f32)> = None;
                for (p, (_, h)) in window.iter().enumerate().take(reach).skip(after) {
                    let a = crate::fold::alike(w, h);
                    if a >= SAME_WORD && best.is_none_or(|b| a > b.1) {
                        best = Some((p, a));
                    }
                }
                match best {
                    Some((p, a)) => (uni, after, missed) = (uni + a, p + 1, 0),
                    None => missed += 1,
                }
                best.map(|b| b.0)
            })
            .collect();
        let pairs = found.windows(2).filter(|w| matches!((w[0], w[1]), (Some(a), Some(b)) if b > a && b - a <= 3)).count();
        // (Of two places as alike, the one whose words come closer together: a line's
        // first words heard at the end of the line before it aren't where it begins.)
        let at: Vec<usize> = found.iter().flatten().copied().collect();
        let apart: usize = at.windows(2).map(|w| w[1] - w[0] - 1).sum();
        let score = 0.6 * uni / n as f32 + 0.4 * pairs as f32 / (n - 1).max(1) as f32 - 0.05 * apart as f32 / n as f32;
        let Some(p) = found.iter().flatten().next().copied() else { continue };
        if score < least {
            continue;
        }
        // When the line begins, worked back from the first of its words found that agrees
        // with the others (the middle of its first four's, the earlier of two): one word
        // heard early, or a word of the line before's, doesn't move it, and the nearest
        // word to the start gives the time.
        // (At the pace its words are heard: of the paces between words found one after
        // another, the nearest the pace guessed, and within a quarter to twice it. A word
        // the line has twice, as "la la", can't say which of the two was heard, so it
        // goes by those it has once, if any.)
        let once = |m: usize| line.iter().filter(|w| **w == line[m]).count() == 1;
        let any_once = found.iter().enumerate().any(|(m, q)| q.is_some() && once(m));
        let heard_at: Vec<(u32, u32)> = found.iter().enumerate().filter(|(m, _)| !any_once || once(*m)).filter_map(|(m, q)| q.map(|q| (m as u32, window[q].0))).take(4).collect();
        let per = heard_at.windows(2).filter(|w| w[1].1 > w[0].1).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).min_by_key(|p| p.abs_diff(per)).map_or(per, |p| p.clamp(per / 4, per * 2));
        let mut starts: Vec<u32> = heard_at.iter().map(|(m, at)| at.saturating_sub(m * per)).collect();
        starts.sort_unstable();
        let middle = starts[(starts.len() - 1) / 2];
        let at = heard_at.iter().map(|(m, at)| at.saturating_sub(m * per)).find(|s| s.abs_diff(middle) <= per.max(400)).unwrap_or(middle);
        let spot = Spot { at, j: start + p, score };
        // A place a word or two on from the last is that place found again.
        match (last, out.last_mut()) {
            (Some(prev), Some(kept)) if j <= prev + 2 => {
                if score > kept.score {
                    *kept = spot;
                }
            }
            _ => out.push(spot),
        }
        last = Some(j);
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(MOST);
    out.sort_by_key(|s| s.j);
    out.dedup_by_key(|s| s.j);
    out
}

/// Of the places each line could be (`spots`, empty for a line that can't be found),
/// the ones that best go together, as a Viterbi path through them: in the captions'
/// order, as many lines found and as well as can be, and each line's shift (heard less
/// written, `written` its time on the record) that of the line found before it, but
/// for the moves the video's own cuts make (`prior`, of a time on the record: see
/// `video::line_up`), which cost nothing. A move the video's sound didn't make costs
/// as much as nearly two lines found, so a repeated chorus elsewhere never pulls a
/// line out of place, while a cut the waveforms couldn't see (no record to compare)
/// is still followed once the lines after it agree. Lyrics without times (`written`
/// all `None`) go by order alone, within about a minute of the line before.
fn path(spots: &[Vec<Spot>], written: &[Option<u32>], prior: &dyn Fn(u32) -> i64) -> Vec<Option<Spot>> {
    const SKIP: f32 = 0.35;
    const LEAD: f32 = 0.05;
    const BACK: usize = 30;
    // How many lines that could be found come before each line.
    let mut before = Vec::with_capacity(spots.len());
    let mut count = 0usize;
    for s in spots {
        before.push(count);
        count += !s.is_empty() as usize;
    }
    let mut best: Vec<Vec<(f32, Option<(usize, usize)>)>> = spots.iter().map(|s| vec![(f32::MIN, None); s.len()]).collect();
    for i in 0..spots.len() {
        for (a, here) in spots[i].iter().enumerate() {
            let gain = 1.0 + here.score;
            let (mut value, mut from) = (gain - LEAD * before[i] as f32, None);
            for k in i.saturating_sub(BACK)..i {
                for (b, there) in spots[k].iter().enumerate() {
                    if there.j >= here.j || there.at > here.at {
                        continue;
                    }
                    let skipped = (before[i] - before[k] - 1) as f32;
                    let step = match (written[k], written[i]) {
                        (Some(wk), Some(wi)) => {
                            let moved = (here.at as i64 - wi as i64) - (there.at as i64 - wk as i64) - (prior(wi) - prior(wk));
                            match moved.abs() {
                                d if d <= NEAR => d as f32 / 100_000.0,
                                d if d <= 3000 => 0.6,
                                _ => 1.8,
                            }
                        }
                        _ if here.at - there.at > 75_000 + 20_000 * skipped as u32 => continue,
                        _ => 0.0,
                    };
                    let v = best[k][b].0 + gain - SKIP * skipped - step;
                    if v > value {
                        (value, from) = (v, Some((k, b)));
                    }
                }
            }
            best[i][a] = (value, from);
        }
    }
    let mut end = None;
    let mut top = f32::MIN;
    for (i, row) in best.iter().enumerate() {
        for (a, (v, _)) in row.iter().enumerate() {
            let v = v - LEAD * (count - before[i] - 1) as f32;
            if v > top {
                (top, end) = (v, Some((i, a)));
            }
        }
    }
    let mut out = vec![None; spots.len()];
    while let Some((i, a)) = end {
        out[i] = Some(spots[i][a]);
        end = best[i][a].1;
    }
    out
}

/// How many of a line's words are heard from `from` to `to` (ms): to tell which side of
/// a cut a line too short to be found by itself was sung on.
fn heard_near(words: &[String], heard: &[(u32, String)], from: u32, to: u32) -> usize {
    let lo = heard.partition_point(|(at, _)| *at < from);
    let hi = heard.partition_point(|(at, _)| *at <= to);
    words.iter().filter(|w| heard[lo..hi.max(lo)].iter().any(|(_, h)| crate::fold::alike(w, h) >= SAME_WORD)).count()
}

/// `lyrics` (timed for some other cut of the song) re-timed to the video whose
/// captions are `heard`, or nothing when the two cannot be confidently lined up.
/// Also says how many lines were found in the captions, to tell a good fit from a poor one.
/// (With no word from the video's sound of where the song lies in it: see `align_with`.)
#[cfg(test)]
pub fn align(lyrics: &[Line], heard: &[(u32, String)]) -> Option<(usize, Vec<Line>)> {
    align_with(lyrics, heard, &[])
}

/// As `align`, with what the video's sound says of where the song lies in it as the
/// frame the words are fitted to: `prior` is the song's pieces in the video (as
/// `Picture::pieces`, from `video::line_up`), empty when not known.
///
/// Each line is looked for throughout the captions (`spots`), and the places that go
/// together best are taken (`path`), always in order, so a skit or a cut in the middle
/// moves the lines after it once, and only there. A line not found goes with the
/// nearest one found (and the video's pieces between them), so nothing drops out.
pub fn align_with(lyrics: &[Line], heard: &[(u32, String)], prior: &[(u32, i32)]) -> Option<(usize, Vec<Line>)> {
    let prior_at = |ms: u32| -> i64 { prior.iter().rev().find(|(from, _)| *from <= ms).or(prior.first()).map_or(0, |p| p.1 as i64) };
    let written: Vec<Option<u32>> = lyrics.iter().map(|l| l.0).collect();
    let spots: Vec<Vec<Spot>> = lyrics
        .iter()
        .enumerate()
        .map(|(i, (at, text))| {
            let (Some(at), Some(words)) = (*at, findable(text)) else { return Vec::new() };
            let next = lyrics[i + 1..].iter().find_map(|l| l.0).unwrap_or(at + 4000);
            let per = (next.saturating_sub(at).clamp(800, 6000) / words.len() as u32).max(60);
            spots(&words, heard, per)
        })
        .collect();
    let matchable = spots.iter().filter(|s| !s.is_empty()).count();
    let found = path(&spots, &written, &prior_at);
    // Each line found, with its shift less the video's own (see `prior`).
    let marks: Vec<(usize, i64)> = found.iter().enumerate().filter_map(|(i, s)| Some((i, s.as_ref()?.at as i64 - written[i]? as i64 - prior_at(written[i]?)))).collect();
    let votes = marks.len();
    if votes < 4 || votes * 4 < matchable {
        return None;
    }
    // The shift the lines found around each agree on: the middle of those up to three
    // either side that are near it (a stretch of the video, not across a cut).
    let settled: Vec<i64> = (0..marks.len())
        .map(|m| {
            let own = marks[m].1;
            let mut near: Vec<i64> = marks[m.saturating_sub(3)..(m + 4).min(marks.len())].iter().map(|x| x.1).filter(|s| (s - own).abs() <= NEAR).collect();
            near.sort_unstable();
            near[near.len() / 2]
        })
        .collect();
    let mut floor = 0u32;
    let mut out = Vec::with_capacity(lyrics.len());
    for (i, (at, text)) in lyrics.iter().enumerate() {
        let placed = at.map(|at| {
            // The line found nearest: this one, else the one before it, or after it when
            // that is nearer on the record and across a move (a cut both sides of which
            // were found: the line goes with the side it is nearer).
            let m = marks.partition_point(|x| x.0 <= i);
            let k = match (m.checked_sub(1), (m < marks.len()).then_some(m)) {
                (Some(b), Some(a)) if marks[b].0 != i && (settled[a] - settled[b]).abs() > NEAR => {
                    // The side its words are heard on; the nearer on the record if both
                    // or neither.
                    let words = crate::fold::tokens(text);
                    let long = lyrics[i + 1..].iter().find_map(|l| l.0).map_or(3000, |n| n.saturating_sub(at).clamp(800, 6000));
                    let heard_at = |s: i64| {
                        let t = (at as i64 + s + prior_at(at)).max(0) as u32;
                        heard_near(&words, heard, t.saturating_sub(300), t + long)
                    };
                    let (hb, ha) = (heard_at(settled[b]), heard_at(settled[a]));
                    let (wb, wa) = (written[marks[b].0].unwrap_or(at), written[marks[a].0].unwrap_or(at));
                    if ha != hb {
                        if ha > hb { a } else { b }
                    } else if wa.saturating_sub(at) < at.saturating_sub(wb) {
                        a
                    } else {
                        b
                    }
                }
                (Some(b), _) => b,
                (None, _) => 0,
            };
            let mut shift = settled[k];
            // (A line not found before a cut that takes the video back, as one leaving a
            // verse out: never after where the line found after it goes.)
            let ceiling = marks.get(m).filter(|x| x.0 != i && marks[k].0 != i).map(|x| written[x.0].map_or(i64::MAX, |w| w as i64 + settled[m] + prior_at(w)));
            // A line heard clearly apart from its neighbours (spoken parts are rarely
            // paced as on the record) goes where it is heard within ±3 s.
            if marks[k].0 == i && (1200..=3000).contains(&(marks[k].1 - shift).abs()) {
                shift = marks[k].1;
            }
            // Never before the line before: the highlight can't jump back.
            let t = ((at as i64 + shift + prior_at(at)).min(ceiling.unwrap_or(i64::MAX)).max(0) as u32).max(floor);
            floor = t;
            t
        });
        out.push((placed, text.clone()));
    }
    Some((votes, out))
}

/// `lyrics` that have no times at all, timed from the captions: the lines' places that
/// best go together in order (see `path`), and lines not found spaced between those
/// that are. Nothing when too few lines can be found to trust the result.
pub fn place(lyrics: &[Line], heard: &[(u32, String)]) -> Option<Vec<Line>> {
    let words: Vec<Option<Vec<String>>> = lyrics.iter().map(|(_, text)| findable(text)).collect();
    let wordy = words.iter().flatten().count();
    // How long a word takes in this song: the middle of the gaps between words heard
    // one after another (a character, in Chinese or Japanese).
    let mut gaps: Vec<u32> = heard.windows(2).map(|w| w[1].0.saturating_sub(w[0].0)).filter(|g| (60..1500).contains(g)).collect();
    gaps.sort_unstable();
    let pace = |w: &[String]| gaps.get(gaps.len() / 2).copied().unwrap_or(if w.iter().all(|t| t.chars().all(crate::fold::unspaced)) { 220 } else { 320 });
    let spots: Vec<Vec<Spot>> = words.iter().map(|w| w.as_ref().map_or(Vec::new(), |w| spots(w, heard, pace(w)))).collect();
    let found = path(&spots, &vec![None; lyrics.len()], &|_| 0);
    let mut times: Vec<Option<u32>> = found.iter().map(|s| s.map(|s| s.at)).collect();
    let n = times.iter().flatten().count();
    if n < 6 || n * 5 < wordy * 2 {
        return None;
    }
    // A line not found among the whole song may still be in the stretch between the
    // lines found either side of it, where a poorer match will do (a word of it heard).
    let first_found = times.iter().position(Option::is_some)?;
    for i in first_found + 1..lyrics.len() {
        let (Some(words), None) = (&words[i], times[i]) else { continue };
        let Some(hi) = times[i + 1..].iter().flatten().next().copied() else { break };
        let lo = times[..i].iter().rev().flatten().next().copied().unwrap_or(0);
        let (from, to) = (heard.partition_point(|(at, _)| *at <= lo), heard.partition_point(|(at, _)| *at < hi));
        times[i] = spots_from(words, &heard[from..to.max(from)], pace(words), 0.2).into_iter().max_by(|a, b| a.score.total_cmp(&b.score)).map(|s| s.at.clamp(lo + 1, hi.saturating_sub(1).max(lo + 1)));
    }
    // Lines between two found ones share the time between them as long as each is (in
    // letters); before the first and after the last they keep the song's pace (the
    // middle of the found lines').
    let known: Vec<(usize, u32)> = times.iter().enumerate().filter_map(|(i, t)| t.map(|t| (i, t))).collect();
    let long = |i: usize| lyrics[i].1.chars().filter(|c| !c.is_whitespace()).count().max(1) as u64;
    for pair in known.windows(2) {
        let ((a, ta), (b, tb)) = (pair[0], pair[1]);
        let all: u64 = (a..b).map(long).sum();
        let mut so_far = 0;
        for i in a + 1..b {
            so_far += long(i - 1);
            times[i] = Some(ta + (tb.saturating_sub(ta) as u64 * so_far / all) as u32);
        }
    }
    let (first, last) = (*known.first()?, *known.last()?);
    let mut paces: Vec<u32> = known.windows(2).map(|p| p[1].1.saturating_sub(p[0].1) / (p[1].0 - p[0].0) as u32).collect();
    paces.sort_unstable();
    let pace = paces.get(paces.len() / 2).copied().unwrap_or(0).min(8000);
    let beyond = |i: usize| if i < first.0 { first.1.saturating_sub(pace * (first.0 - i) as u32) } else { last.1 + pace * (i - last.0) as u32 };
    Some(lyrics.iter().enumerate().map(|(i, (_, text))| (Some(times[i].unwrap_or_else(|| beyond(i))), text.clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The captions the words are matched in are in the language sung: the uploader's
    /// in it, then YouTube's own hearing of it, and English only after (on a song sung
    /// in Japanese, English captions are a translation).
    #[test]
    fn captions_in_the_language_sung_come_before_english() {
        // A Japanese video with English subtitles written and Japanese heard.
        assert_eq!(choose(&["en", "live_chat"], &["ja-orig", "en", "ja"], Some("ja"), None), Some(("ja-orig".into(), false)));
        assert_eq!(choose(&["en", "ja"], &["ja-orig"], None, None), Some(("ja".into(), true)));
        // Its language not filed: the automatic captions' "-orig" says, or the title's script.
        assert_eq!(choose(&["en-US", "ko"], &[], None, Some("ko")), Some(("ko".into(), true)));
        assert_eq!(choose(&["en"], &["es-orig", "en"], None, None), Some(("es-orig".into(), false)));
        // An English song: English written first, as ever.
        assert_eq!(choose(&["en", "fr"], &["en-orig"], Some("en"), None), Some(("en".into(), true)));
        assert_eq!(choose(&["fr", "en-GB"], &[], None, None), Some(("en-GB".into(), true)));
        // Nothing but a translation into a third language: still better than nothing.
        assert_eq!(choose(&["fr"], &[], Some("ja"), None), Some(("fr".into(), true)));
        assert_eq!(choose(&["live_chat"], &[], None, None), None);
    }

    /// A line whose first word was misheard is still found by the rest of its words,
    /// and Japanese captions in pieces line up with lyrics written without spaces.
    #[test]
    fn lines_are_found_by_their_words_not_their_first_one() {
        let texts = ["sunlight over the harbour wall", "every engine humming low tonight", "paper boats are drifting slowly", "silver rain across the river", "nobody waits for the morning train", "velvet thunder rolling through the hills"];
        let lyrics: Vec<Line> = texts.iter().enumerate().map(|(i, t)| (Some(10_000 + i as u32 * 5_000), (*t).to_owned())).collect();
        let mut heard = Vec::new();
        for (i, t) in texts.iter().enumerate() {
            for (k, w) in t.split_whitespace().enumerate() {
                // Every first word misheard.
                let w = if k == 0 { "mumble" } else { w };
                heard.push((13_000 + i as u32 * 5_000 + k as u32 * 300, w.to_owned()));
            }
        }
        let (found, out) = align(&lyrics, &heard).expect("lines up without their first words");
        assert_eq!(found, 6);
        assert!(out.iter().zip(&lyrics).all(|(o, l)| o.0.unwrap().abs_diff(l.0.unwrap() + 3_000) <= 350), "{out:?}");

        let ja = ["夜に駆ける君の声", "青い空の向こうへ", "忘れない明日の夢", "遠く光る星を見つけた", "抱きしめて離さない", "季節の花が咲いて"];
        let lyrics: Vec<Line> = ja.iter().enumerate().map(|(i, t)| (Some(5_000 + i as u32 * 4_000), (*t).to_owned())).collect();
        let mut events = Vec::new();
        for (i, t) in ja.iter().enumerate() {
            let chars: Vec<char> = t.chars().collect();
            let segs: Vec<Value> = chars.chunks(3).enumerate().map(|(k, c)| serde_json::json!({"utf8": c.iter().collect::<String>(), "tOffsetMs": k * 400})).collect();
            events.push(serde_json::json!({"tStartMs": 9_000 + i * 4_000, "dDurationMs": 3000, "segs": segs}));
        }
        let caps = read(&serde_json::json!({ "events": events }), false).unwrap();
        let (_, out) = align(&lyrics, &caps.words).expect("Japanese lines up character by character");
        assert!(out.iter().zip(&lyrics).all(|(o, l)| o.0.unwrap().abs_diff(l.0.unwrap() + 4_000) <= 350), "{out:?}");
    }

    /// The regression corpus (tests/fixtures/lyrics-corpus, written by
    /// scripts/gen-lyrics-corpus.py): twenty songs, English rap with skits and a cut
    /// verse, Japanese, Korean, Chinese, Spanish and Portuguese videos and uploads,
    /// a YouTube reupload and a SoundCloud one. No line may drop out (missing, or more
    /// than a second off where it is sung), and none may be 350 ms or more off.
    #[test]
    fn the_regression_corpus_drops_no_line_and_drifts_under_350_ms() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lyrics-corpus");
        let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        files.sort();
        assert_eq!(files.len(), 20, "{dir:?}");
        let mut by_lang: std::collections::BTreeMap<String, (usize, usize, Vec<u32>)> = Default::default();
        let mut bad = Vec::new();
        for file in &files {
            let case: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            let name = case["name"].as_str().unwrap().to_owned();
            let lyrics: Vec<Line> = serde_json::from_value(case["lyrics"].clone()).unwrap();
            let truth: Vec<Option<u32>> = serde_json::from_value(case["truth"].clone()).unwrap();
            let placed = match case["mode"].as_str().unwrap() {
                "record" => {
                    let up = &case["upload"];
                    let (artist, title) = crate::lyrics::artist_title(up["name"].as_str().unwrap()).unwrap();
                    let secs = up["secs"].as_f64().unwrap();
                    crate::lyrics::best_of(case["entries"].as_array().unwrap().clone(), &crate::lyrics::norm(&artist), &crate::lyrics::norm(&title), true, secs, secs)
                }
                mode => {
                    let caps = read(&case["captions"], case["written"].as_bool().unwrap()).unwrap();
                    let prior: Vec<(u32, i32)> = serde_json::from_value(case["prior"].clone()).unwrap();
                    if mode == "place" { place(&lyrics, &caps.words) } else { align_with(&lyrics, &caps.words, &prior).map(|(_, l)| l) }
                }
            }
            .unwrap_or_default();
            let (mut drops, mut errs) = (0usize, Vec::new());
            for (i, t) in truth.iter().enumerate() {
                let Some(t) = t else { continue };
                match placed.get(i).and_then(|l| l.0) {
                    Some(at) if at.abs_diff(*t) <= 1000 => {
                        if at.abs_diff(*t) >= 300 && std::env::var_os("CORPUS_DEBUG").is_some() {
                            eprintln!("  late {name} line {i}: truth {t} placed {at} {:?}", lyrics.get(i).map(|l| &l.1));
                        }
                        errs.push(at.abs_diff(*t));
                    }
                    at => {
                        drops += 1;
                        if std::env::var_os("CORPUS_DEBUG").is_some() {
                            eprintln!("  drop {name} line {i}: truth {t} placed {at:?} written {:?} {:?}", lyrics.get(i).and_then(|l| l.0), lyrics.get(i).map(|l| &l.1));
                        }
                    }
                }
            }
            errs.sort_unstable();
            let (max, median) = (errs.last().copied().unwrap_or(0), errs.get(errs.len() / 2).copied().unwrap_or(0));
            eprintln!("corpus {name:32} {:>3} lines  {drops} dropped  max {max:>4} ms  median {median:>3} ms", truth.iter().flatten().count());
            if drops > 0 || max >= 350 {
                bad.push(format!("{name}: {drops} dropped, max {max} ms"));
            }
            let lang = by_lang.entry(case["lang"].as_str().unwrap().to_owned()).or_default();
            lang.0 += 1;
            lang.1 += drops;
            lang.2.extend(errs);
        }
        for (lang, (songs, drops, errs)) in &mut by_lang {
            errs.sort_unstable();
            eprintln!("corpus [{lang}] {songs} songs  {drops} dropped  max {} ms  median {} ms", errs.last().unwrap_or(&0), errs.get(errs.len() / 2).unwrap_or(&0));
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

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
