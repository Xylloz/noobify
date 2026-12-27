//! Lyrics from Spotify (for its own songs), LRCLIB (lrclib.net, a free community
//! lyrics database), NetEase Cloud Music's open lyrics (synced, and strong on songs in
//! Chinese, Japanese and Korean) and, for words alone, Genius: asked in that order
//! until words timed to what is heard are found.

use crate::api::Track;
use serde_json::Value;

/// One line, with the time it is sung at when the lyrics are synced.
pub type Line = (Option<u32>, String);

use crate::http::encode;

/// One answer of LRCLIB's: None when it has no entry there (404). Err when it couldn't
/// be asked or didn't answer (this PC offline, say): nothing is learned, and the song's
/// answer is then "couldn't tell" (see `Found::unsure`), never kept as "no words".
fn get(path: &str) -> Result<Option<Value>, ()> {
    match crate::http::get(&format!("https://lrclib.net/api/{path}")).header("User-Agent", crate::http::USER_AGENT).call() {
        Ok(mut r) => r.body_mut().read_json().map(Some).map_err(|_| ()),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(_) => Err(()),
    }
}

/// The lyrics in `v`. `timed` keeps the timestamps; without it only the words are
/// kept, for when the recording differs enough that the timing would be wrong.
fn parse(v: &Value, timed: bool) -> Option<Vec<Line>> {
    let synced: Vec<Line> = v["syncedLyrics"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (stamp, words) = l.strip_prefix('[')?.split_once(']')?;
            let (min, sec) = stamp.split_once(':')?;
            let ms = min.parse::<u32>().ok()? * 60_000 + (sec.parse::<f32>().ok()? * 1000.0) as u32;
            Some((Some(ms), words.trim().to_owned()))
        })
        .collect();
    if timed && !synced.is_empty() {
        return Some(synced);
    }
    let plain: Vec<Line> = v["plainLyrics"].as_str().unwrap_or_default().lines().map(|l| (None, l.trim().to_owned())).collect();
    if plain.iter().any(|l| !l.1.is_empty()) {
        return Some(plain);
    }
    Some(synced.into_iter().map(|l| (None, l.1)).collect::<Vec<_>>()).filter(|l| !l.is_empty())
}

/// Drops "(Official Video)", "[Remastered]", "【MV】" and the like, and the corner
/// quotes a Japanese title is often put in (「アイドル」 is アイドル).
pub(crate) fn unbracketed(s: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0u32);
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '【' | '（' | '［' | '〔' | '〖' => depth += 1,
            ')' | ']' | '}' | '】' | '）' | '］' | '〕' | '〗' => depth = depth.saturating_sub(1),
            '「' | '」' | '『' | '』' | '〈' | '〉' | '《' | '》' => out.push(' '),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name boiled down for comparing: lower case, no accents (see `fold`), no
/// brackets, no featured artists, no punctuation or spaces.
pub fn norm(s: &str) -> String {
    let mut s = crate::fold::fold(&unbracketed(s));
    for cut in [" feat", " ft.", " ft ", " featuring", " x ", " with "] {
        if let Some(i) = s.find(cut) {
            s.truncate(i);
        }
    }
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The (artist, title) to look for, and whether the artist can be relied on.
pub fn wanted(t: &Track) -> (String, String, bool) {
    if !crate::youtube::is_track(&t.uri) || crate::youtube::is_record(&t.uri) || !t.uploader.is_empty() {
        return (t.credits.first().map(|c| c.0.clone()).unwrap_or_else(|| t.artists.clone()), t.name.clone(), true);
    }
    // Video titles are usually "Artist - Song (Official Video)".
    let base = unbracketed(t.name.split('|').next().unwrap_or(&t.name));
    for dash in [" - ", " – ", " — "] {
        if let Some((artist, title)) = base.split_once(dash) {
            return (artist.trim().to_owned(), title.trim().trim_matches('"').to_owned(), true);
        }
    }
    // Otherwise all there is to go on is the channel, which may not be the artist.
    let channel = t.artists.trim_end_matches(" - Topic").replace("VEVO", "");
    (channel.trim().to_owned(), base, t.artists.ends_with(" - Topic"))
}

/// Lyrics for the track, or nothing when no entry is a confident match: the title and
/// artist must agree, and the length must be close. Timestamps are only kept when the
/// length agrees to within a few seconds, so synced lines never drift.
pub fn fetch(t: &Track) -> Vec<Line> {
    fetch_heard(t, &|_| None).lines
}

/// What was found for a song.
#[derive(Default)]
pub struct Found {
    pub lines: Vec<Line>,
    /// Every word heard in the upload that plays and when (from its automatic
    /// captions): what lets a line light up word by word in time.
    pub heard: Vec<(u32, String)>,
    /// Where the words and their times came from, in a few words.
    pub source: &'static str,
    /// Whether the upload the song plays from was known: its captions time the words.
    /// Fetched before it was, they are for showing now, not for keeping.
    pub timed_to_upload: bool,
    /// A question went unanswered (LRCLIB couldn't be reached): what was found is for
    /// showing now, and none found means "couldn't tell", not "no words". Never kept.
    pub unsure: bool,
}

/// Whether the upload a song will be heard from is known yet (always, for a song that
/// is itself the upload, from SoundCloud or on this PC).
pub fn upload_known(t: &Track) -> bool {
    t.uri.starts_with("youtube:")
        || crate::youtube::is_track(&t.uri)
        || crate::youtube::matched_id(t).is_some()
}

/// The lyrics, with the words heard in the upload the song plays from when YouTube
/// has timed them. `spotify` gives Spotify's own lyrics for a song of theirs, when it
/// can be asked.
pub fn fetch_heard(t: &Track, spotify: &(dyn Fn(&Track) -> Option<Vec<Line>> + Sync)) -> Found {
    let mut found = Found::default();
    let unsure = std::sync::atomic::AtomicBool::new(false);
    found.lines = find(t, spotify, None, &mut found.heard, &mut found.source, &mut found.timed_to_upload, &unsure);
    found.unsure = unsure.into_inner();
    found
}

/// The lyrics timed to the music video `video` (by its captions), for while the song
/// plays the video's own sound: none when they can't be (no captions, or none the
/// words line up with), and the record's words, followed by where the song is in the
/// record (`video::song_clock`), show instead.
pub fn fetch_on_video(t: &Track, spotify: &(dyn Fn(&Track) -> Option<Vec<Line>> + Sync), video: &str) -> Found {
    let mut found = Found::default();
    let unsure = std::sync::atomic::AtomicBool::new(false);
    found.lines = find(t, spotify, Some(video), &mut found.heard, &mut found.source, &mut found.timed_to_upload, &unsure);
    found.unsure = unsure.into_inner();
    found
}

/// The YouTube upload a song is heard from and how long that is (seconds): itself for
/// a video, and for a song matched to one its match, waited for a while since a song
/// that has just started may still be looking for it.
fn heard_from(t: &Track) -> (Option<String>, Option<f64>) {
    if let Some(id) = t.uri.strip_prefix("youtube:") {
        return ((id.len() == 11).then(|| id.to_owned()), None);
    }
    if crate::youtube::is_track(&t.uri) {
        return (None, None);
    }
    for _ in 0..40 {
        if let (Some(id), Some(ms)) = (crate::youtube::matched_id(t), crate::youtube::length_of(t)) {
            return (Some(id).filter(|id| id.len() == 11), Some(ms as f64 / 1000.0));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    (None, None)
}

/// How many of a line's words have begun by `pos`, when that is known: the line
/// starts at `start` and the next one at `end`, and its words are looked for, in
/// order, among those heard in the upload while it is sung. `None` when too few of
/// them were heard to go by. (Nothing else says when a word is sung: a line's own
/// time does not tell where the singer holds a word or waits, and sharing it out
/// among the words runs ahead or behind as often as not.)
pub fn sung(line: &str, start: u32, end: Option<u32>, pos: u32, heard: &[(u32, String)]) -> Option<usize> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let from = heard.partition_point(|(ms, _)| *ms + 400 < start);
    let until = end.unwrap_or(start.saturating_add(12_000));
    let near: Vec<&(u32, String)> = heard[from..].iter().take_while(|(ms, _)| *ms < until).collect();
    let (mut next, mut real) = (0, vec![None; words.len()]);
    for (i, w) in words.iter().enumerate() {
        let want = crate::captions::plain(w);
        if want.is_empty() {
            continue;
        }
        if let Some(j) = near[next.min(near.len())..].iter().take(4).position(|(_, h)| crate::captions::plain(h) == want) {
            real[i] = Some(near[next + j].0);
            next += j + 1;
        }
    }
    if words.is_empty() || real.iter().flatten().count() * 2 < words.len() {
        return None;
    }
    // A word that was not heard goes with the one before it, or with the line's start.
    let mut last = start;
    Some(real.iter().filter(|found| {
        last = found.unwrap_or(last);
        last <= pos + 120
    }).count())
}

/// Seconds into the song of the last timestamp in `lrc`, if it has any.
fn last_stamp(lrc: &str) -> Option<f64> {
    lrc.lines()
        .filter_map(|l| {
            let (min, sec) = l.strip_prefix('[')?.split_once(']')?.0.split_once(':')?;
            Some(min.parse::<f64>().ok()? * 60.0 + sec.parse::<f64>().ok()?)
        })
        .reduce(f64::max)
}

/// How good a match an entry is, or None when it cannot be trusted. `secs` is the
/// catalogue length, `clock` how long what is actually heard runs.
fn rank(v: &Value, na: &str, nt: &str, sure: bool, secs: f64, clock: f64) -> Option<(i64, bool)> {
    let (ct, ca) = (norm(v["trackName"].as_str()?), norm(v["artistName"].as_str().unwrap_or_default()));
    let same_title = ct == nt;
    // A title within another counts when both are long enough to say so (in letters:
    // "アイドル" is four, not twelve bytes); a short one ("Idol") only as the other's
    // first words ("Idol (English Version)" is, "Idolize" isn't).
    // (In Chinese or Japanese a word's end can't be seen: a title of those letters leads
    // only when what follows it isn't more of them, so "夜" doesn't lead "夜に駆ける".)
    let mut joined = String::new();
    let words = crate::fold::tokens(&unbracketed(v["trackName"].as_str()?));
    let unspaced = |w: &String| w.chars().all(crate::fold::unspaced);
    let leads = words.iter().enumerate().any(|(i, w)| {
        joined.push_str(w);
        joined == nt && !(unspaced(w) && words.get(i + 1).is_some_and(unspaced))
    });
    let close_title = same_title || leads || (ct.chars().count().min(nt.chars().count()) >= 5 && (ct.contains(nt) || nt.contains(&ct)));
    let same_artist = !ca.is_empty() && !na.is_empty() && (ca.contains(na) || na.contains(&ca));
    let dur = v["duration"].as_f64().unwrap_or(0.0);
    let off = if secs == 0.0 { 0.0 } else { (dur - secs).abs() };
    // Without a dependable artist name, only an exact title of the same length will do.
    // A matching artist and exact title of another length (a video with an intro, say)
    // is still the right words; it just loses its timing below.
    let trusted = if same_artist { same_title || (close_title && off <= 15.0) } else { !sure && same_title && off <= 3.0 };
    if !trusted {
        return None;
    }
    // The times are the record's: they hold when what is *heard* is as long, whatever
    // length the catalogue lists (an album cut heard as the radio edit, say).
    // An entry whose own lines run past the end of what is heard (LRCLIB holds 323 s of
    // lines filed as 287 s) was timed to another cut, whatever length it claims.
    let timed = clock > 0.0 && (dur - clock).abs() <= 3.0 && v["syncedLyrics"].as_str().is_some_and(|s| last_stamp(s).is_some_and(|t| t <= clock + 3.0));
    Some((timed as i64 * 1000 + same_title as i64 * 100 + same_artist as i64 * 50 - off as i64, timed))
}

/// The best entry's lyrics, timed only when its length matches what is heard.
pub(crate) fn best_of(found: Vec<Value>, na: &str, nt: &str, sure: bool, secs: f64, clock: f64) -> Option<Vec<Line>> {
    found.into_iter().filter_map(|v| rank(&v, na, nt, sure, secs, clock).map(|r| (r, v))).max_by_key(|(r, _)| r.0).and_then(|((_, timed), v)| parse(&v, timed))
}

/// Tries aligning candidate timed lyric lists against `caps`. On success returns the
/// best aligned lines and populates `heard` when `caps.timed`; on failure clears
/// `heard` so stale/unaligned word timings never ride on fallback Spotify/LRCLIB lines.
/// `prior` is where the video's sound says the song lies in it (see `captions::align_with`).
fn align_with_captions(entries: &[(i64, Vec<Line>)], caps: &crate::captions::Captions, heard: &mut Vec<(u32, String)>, prior: &[(u32, i32)]) -> Option<Vec<Line>> {
    let fitted = entries.iter().take(6).filter_map(|(_, lines)| crate::captions::align_with(lines, &caps.words, prior));
    if let Some((_, lines)) = fitted.rev().max_by_key(|(found, _)| *found) {
        if caps.timed {
            *heard = caps.words.clone();
        } else {
            heard.clear();
        }
        return Some(lines);
    }
    heard.clear();
    None
}

fn find(t: &Track, spotify: &(dyn Fn(&Track) -> Option<Vec<Line>> + Sync), on_video: Option<&str>, heard: &mut Vec<(u32, String)>, source: &mut &'static str, known: &mut bool, unsure: &std::sync::atomic::AtomicBool) -> Vec<Line> {
    let secs = (t.duration_ms / 1000) as f64;
    // Songs that have no words to look for have none whichever upload plays: known as
    // final (and noted), else the song was asked about again every second it played.
    if secs > 15.0 * 60.0 {
        *known = true;
        return Vec::new(); // a mix or a full album, not one song
    }
    let (artist, title, sure) = wanted(t);
    let (na, nt) = (norm(&artist), norm(&title));
    if nt.is_empty() {
        *known = true;
        return Vec::new();
    }
    // The upload the song is heard from and Spotify's own words, asked at once.
    let ((upload, heard_secs), own) = crate::pool::scope(|s| {
        let own = s.spawn(|| spotify(t).filter(|l| l.iter().any(|l| !l.1.is_empty())));
        let upload = match on_video {
            Some(id) => (Some(id.to_owned()), None),
            None => heard_from(t),
        };
        (upload, own.join().ok().flatten())
    });
    *known = upload.is_some() || (crate::youtube::is_track(&t.uri) && !t.uri.starts_with("youtube:"));
    // How long what is heard runs: times written for a record of another length are
    // not this audio's.
    let clock = heard_secs.unwrap_or(secs);
    let mut untimed: Option<Vec<Line>> = None;
    // How good a match an entry is, or None when it cannot be trusted.
    let best = |found: Vec<Value>| best_of(found, &na, &nt, sure, secs, clock);
    // (Any question unanswered makes the whole answer unsure: see `Found::unsure`.)
    let get = |path: &str| {
        get(path).unwrap_or_else(|()| {
            unsure.store(true, std::sync::atomic::Ordering::Relaxed);
            None
        })
    };
    let list = |path: String| get(&path).and_then(|v| v.as_array().cloned()).unwrap_or_default();

    // A video is rarely cut like the record: a skit first, a longer ending. Its own
    // captions say when each word is really heard, so the words found for the song are
    // timed against those instead of trusting the record's clock.
    let mut captions = None;
    let mut video_plain: Option<Vec<Line>> = None;
    if let Some(id) = upload.as_deref() {
        let (caps, mut found) = crate::pool::scope(|s| {
            let caps = s.spawn(|| crate::captions::fetch(id, &t.name));
            let found = list(format!("search?track_name={}&artist_name={}", encode(&title), encode(&artist)));
            (caps.join().ok().flatten(), found)
        });
        if let Some(caps) = caps {
            if found.is_empty() {
                found = list(format!("search?q={}", encode(&format!("{artist} {title}"))));
            }
            // Any entry with this title will do, nearest in length first: lining up
            // with what is heard is itself the proof that the words are the right ones.
            let mut entries: Vec<(i64, Vec<Line>)> = found
                .iter()
                .filter(|v| v["trackName"].as_str().is_some_and(|n| norm(n) == nt))
                .filter_map(|v| Some(((v["duration"].as_f64()? - secs).abs() as i64, parse(v, true).filter(|l| l.iter().any(|l| l.0.is_some()))?)))
                .collect();
            entries.sort_by_key(|e| e.0);
            // Spotify's own words for the song lead: they are this very record's.
            if let Some(own) = own.as_ref().filter(|l| l.iter().any(|l| l.0.is_some())) {
                entries.insert(0, (0, own.clone()));
            }
            // Nothing on LRCLIB under this title: NetEase's synced words (in the language
            // sung, as often as not) are lined up instead.
            if entries.is_empty()
                && let Some(lines) = crate::netease::find(&artist, &title, secs, 0.0).filter(|l| l.iter().any(|l| l.0.is_some()))
            {
                entries.push((0, lines));
            }
            entries.dedup_by(|a, b| a.1 == b.1);
            // Where the video's sound says the song lies in it (its cuts and scenes, from
            // the waveforms: see `video::line_up`), when that is known: the frame the
            // words are fitted to, so a skit or a cut never sends the rest adrift.
            let prior = crate::video::known_picture(t).filter(|p| !p.own && p.id == id).map(|p| p.pieces).unwrap_or_default();
            // Of the entries that line up, the one that agrees with the video in the most places.
            if let Some(lines) = align_with_captions(&entries, &caps, heard, &prior) {
                *source = "timed against the captions of the upload heard";
                crate::trace("lyrics: timed against the video's captions");
                return lines;
            }
            if on_video.is_some() {
                video_plain = own.clone().or_else(|| best_of(found, &na, &nt, sure, secs, 0.0));
            }
            captions = Some(caps);
        }
    }
    // Under the music video's own sound, only words timed to it will do (aligned,
    // placed from untimed words, or uploader-written captions).
    if on_video.is_some() {
        if let Some(caps) = captions.as_ref() {
            if let Some(plain) = video_plain.as_deref()
                && let Some(placed) = crate::captions::place(plain, &caps.words)
            {
                if caps.timed {
                    *heard = caps.words.clone();
                }
                *source = "untimed words placed by the video's captions";
                crate::trace("lyrics: untimed words placed by the video's captions");
                return placed;
            }
            if video_plain.is_none() && caps.written && caps.lines.len() >= 8 {
                if caps.timed {
                    *heard = caps.words.clone();
                }
                *source = "uploader's captions of the music video";
                return caps.lines.clone();
            }
        }
        heard.clear();
        if captions.is_none() && (crate::youtube::holding_extras() || !crate::net::up()) {
            unsure.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        *source = "nothing timed to the music video";
        return Vec::new();
    }
    // Words that could not be lined up (or not found at all): captions written by the
    // uploader are the next best thing, and they are timed to this very video.
    let or_captions = |lines: Vec<Line>, heard: &mut Vec<(u32, String)>| {
        let Some(caps) = captions.as_ref().filter(|_| !lines.iter().any(|l| l.0.is_some())) else {
            heard.clear();
            return lines;
        };
        // Words without times are given times from where the captions have them.
        if let Some(placed) = crate::captions::place(&lines, &caps.words) {
            if caps.timed {
                *heard = caps.words.clone();
            }
            crate::trace("lyrics: untimed words placed by the video's captions");
            return placed;
        }
        // No words at all: captions the uploader wrote, which for a freestyle or a live
        // session are the only words there are. YouTube's automatic ones are never
        // shown: they are a machine's guess at the words, and often wrong.
        if lines.is_empty() && caps.written && caps.lines.len() >= 8 {
            if caps.timed {
                *heard = caps.words.clone();
            }
            return caps.lines.clone();
        }
        heard.clear();
        lines
    };

    // Spotify's words for one of its songs, with its times when the audio heard is as
    // long as Spotify's record, and without them otherwise.
    if let Some(mut own) = own {
        let holds = (clock - secs).abs() <= 3.0;
        if holds && own.iter().any(|l| l.0.is_some()) {
            heard.clear();
            *source = "Spotify, timed to the record";
            return own;
        }
        if !holds {
            own.iter_mut().for_each(|l| l.0 = None);
        }
        // (Words alone: an entry with times that hold is still better, below.)
        untimed = Some(own);
    }
    let or_untimed = |lines: Vec<Line>| match untimed.clone() {
        Some(own) if !lines.iter().any(|l| l.0.is_some()) => own,
        _ => lines,
    };
    *source = "LRCLIB";

    let mut exact = format!("get?track_name={}&artist_name={}&duration={}", encode(&title), encode(&artist), if clock > 0.0 { clock } else { secs } as u32);
    if !crate::youtube::is_track(&t.uri) || crate::youtube::is_record(&t.uri) || !t.uploader.is_empty() {
        exact.push_str(&format!("&album_name={}", encode(&t.album)));
    }
    // Words with times for what is heard end the search; words without them are kept
    // (the first found), but only as the last resort: a later source may have times.
    let timed = |lines: &[Line]| lines.iter().any(|l| l.0.is_some());
    let mut plain: Option<Vec<Line>> = None;
    let timed_or_kept = |lines: Option<Vec<Line>>, plain: &mut Option<Vec<Line>>| match lines {
        Some(lines) if timed(&lines) => Some(lines),
        Some(lines) => {
            plain.get_or_insert(lines);
            None
        }
        None => None,
    };
    let search = |artist: &str, title: &str| list(format!("search?track_name={}&artist_name={}", encode(title), encode(artist)));
    if let Some(lines) = timed_or_kept(get(&exact).and_then(|v| best(vec![v])), &mut plain) {
        return or_captions(or_untimed(lines), heard);
    }
    if let Some(lines) = timed_or_kept(best(search(&artist, &title)), &mut plain) {
        return or_captions(or_untimed(lines), heard);
    }
    if let Some(lines) = timed_or_kept(best(list(format!("search?q={}", encode(&format!("{artist} {title}"))))), &mut plain) {
        return or_captions(or_untimed(lines), heard);
    }
    // Under other names: accents left off, the reupload's own "Artist - Title", and
    // what MusicBrainz knows the artist and the song as (in another script, say).
    // Asked only while nothing is found at all: words alone already found are enough
    // to stop at, but for NetEase's synced ones below.
    let mut names = vec![(artist.clone(), title.clone())];
    if plain.is_none() {
        for (a, ti) in other_names(t, &artist, &title) {
            names.push((a.clone(), ti.clone()));
            let found = best_of(search(&a, &ti), &norm(&a), &norm(&ti), true, secs, clock);
            if let Some(lines) = timed_or_kept(found, &mut plain) {
                return or_captions(or_untimed(lines), heard);
            }
            if plain.is_some() {
                break;
            }
        }
    }
    if plain.is_none() {
        let (artists, titles) = crate::brainz::names(&artist, &title);
        for a in artists.iter().take(3) {
            for ti in titles.iter().take(3) {
                if (norm(a), norm(ti)) == (na.clone(), nt.clone()) {
                    continue;
                }
                names.push((a.clone(), ti.clone()));
                let found = best_of(search(a, ti), &norm(a), &norm(ti), true, secs, clock);
                if let Some(lines) = timed_or_kept(found, &mut plain) {
                    return or_captions(or_untimed(lines), heard);
                }
            }
        }
    }
    // NetEase: synced words under any of the names, timed when as long as what is heard.
    for (a, ti) in names.iter().take(4) {
        if let Some(lines) = timed_or_kept(crate::netease::find(a, ti, secs, clock), &mut plain) {
            *source = "NetEase";
            return or_captions(or_untimed(lines), heard);
        }
    }
    // Genius: words alone, when there are none from anywhere else.
    if crate::genius::ENABLED && plain.is_none() && untimed.is_none()
        && let Some(lines) = crate::genius::lyrics(&artist, &title)
    {
        *source = "Genius";
        plain = Some(lines);
    }
    or_captions(or_untimed(plain.unwrap_or_default()), heard)
}

/// Other ways the song `t` (looked for as `artist`, `title`) may be filed: with the
/// accents left off, and as a reupload's title names it ("Artist - Title" on a channel
/// that isn't the artist's, when the uploader's own name led nowhere).
fn other_names(t: &Track, artist: &str, title: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |a: String, ti: String| {
        let (a, ti) = (a.trim().to_owned(), ti.trim().trim_matches('"').to_owned());
        if !a.is_empty() && !ti.is_empty() && (a != artist || ti != title) && !out.contains(&(a.clone(), ti.clone())) {
            out.push((a, ti));
        }
    };
    let (fa, ft) = (crate::fold::fold(artist), crate::fold::fold(title));
    if fa != artist.to_lowercase() || ft != title.to_lowercase() {
        add(fa, ft);
    }
    if let Some((a, ti)) = artist_title(&t.name) {
        add(a, ti);
    }
    out
}

/// The artist and title an upload's own title gives, as "Artist - Title (Official
/// Video)" or "Artist「Title」" (a Japanese upload's way).
pub(crate) fn artist_title(name: &str) -> Option<(String, String)> {
    let first = name.split('|').next().unwrap_or(name);
    for (open, close) in [('「', '」'), ('『', '』')] {
        if let Some((a, rest)) = first.split_once(open)
            && let Some((ti, _)) = rest.split_once(close)
            && !unbracketed(a).is_empty()
        {
            return Some((unbracketed(a), ti.trim().to_owned()));
        }
    }
    let base = unbracketed(first);
    [" - ", " – ", " — ", " / "].iter().find_map(|dash| base.split_once(dash)).map(|(a, ti)| (a.trim().to_owned(), ti.trim().trim_matches('"').to_owned()))
}

/// Whether the record's words of the song `uri` have no times (or there are none), so
/// that only a video's captions could time them: as `here` shows (the record's words
/// where they are on screen or kept), and remembered in `known` for when they are
/// not. Words that came untimed and are not kept (an answer that was unsure, or one
/// since pushed out by later songs') are no longer here once the video's take over:
/// forgetting them then had the record's asked for again, and again as they came.
pub fn untimed(known: &mut std::collections::HashSet<String>, uri: &str, here: Option<&[Line]>) -> bool {
    match here {
        Some(lines) if lines.iter().any(|l| l.0.is_some()) => {
            known.remove(uri);
            false
        }
        Some(_) => {
            known.insert(uri.to_owned());
            true
        }
        None => known.contains(uri),
    }
}

/// The furthest the lyrics are moved either way, in ms.
pub const OFFSET_MAX_MS: i32 = 15_000;
/// How many songs' lyrics offsets are kept: the latest set. An older one goes first.
const KEPT_OFFSETS: usize = 2000;

/// How much later than their times the lyrics show (ms; earlier when less than
/// nothing), as the listener set it, by "<song's uri> <the audio heard>": words timed
/// to one upload are out by another amount under another.
static OFFSETS: std::sync::Mutex<Option<Vec<(String, i32)>>> = std::sync::Mutex::new(None);

fn offsets_file() -> std::path::PathBuf {
    // (The tests' own, never the profile's.)
    #[cfg(test)]
    let file = crate::store::test_run().join("lyrics-offsets.json");
    #[cfg(not(test))]
    let file = crate::config::dir().join("lyrics-offsets.json");
    file
}

fn offset_key(uri: &str, audio: &str) -> String {
    format!("{uri} {audio}")
}

/// What the lyrics of the song `uri` are moved by under the audio `audio` (see
/// `audio_heard`): 0 when not set.
pub fn offset(uri: &str, audio: &str) -> i32 {
    let key = offset_key(uri, audio);
    let mut all = OFFSETS.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(|| std::fs::read(offsets_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    all.iter().find(|(k, _)| *k == key).map_or(0, |(_, ms)| (*ms).clamp(-OFFSET_MAX_MS, OFFSET_MAX_MS))
}

/// Keeps what the lyrics of `uri` are moved by under `audio`, within `OFFSET_MAX_MS`
/// (0: as timed, nothing kept), as the latest set; only the latest `KEPT_OFFSETS`.
pub fn set_offset(uri: &str, audio: &str, ms: i32) {
    let key = offset_key(uri, audio);
    let ms = ms.clamp(-OFFSET_MAX_MS, OFFSET_MAX_MS);
    let mut all = OFFSETS.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(|| std::fs::read(offsets_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    note_offset(all, key, ms);
    if let Ok(json) = serde_json::to_vec(&*all) {
        let _ = crate::config::save(offsets_file(), json);
    }
    crate::store::library_edited();
}

/// Every lyrics offset kept, as (song uri, audio heard, ms), oldest set first: what a
/// linked phone is sent (see `sync`).
pub fn offsets() -> Vec<(String, String, i32)> {
    let mut all = OFFSETS.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(|| std::fs::read(offsets_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    all.iter().filter_map(|(k, ms)| k.rsplit_once(' ').map(|(uri, audio)| (uri.to_owned(), audio.to_owned(), (*ms).clamp(-OFFSET_MAX_MS, OFFSET_MAX_MS)))).collect()
}

/// Puts `key`'s offset last, as the latest (none for 0), and keeps the latest
/// `KEPT_OFFSETS`.
fn note_offset(all: &mut Vec<(String, i32)>, key: String, ms: i32) {
    all.retain(|(k, _)| *k != key);
    if ms != 0 {
        all.push((key, ms));
    }
    let over = all.len().saturating_sub(KEPT_OFFSETS);
    all.drain(..over);
}

/// The audio a song is heard from, as its lyrics offset goes by: the music video whose
/// own sound plays (`voiced`), or the upload it is matched to ("-" when none is
/// known).
pub fn audio_heard(t: &Track, voiced: Option<&str>) -> String {
    if let Some(id) = voiced {
        return id.to_owned();
    }
    if let Some(id) = t.uri.strip_prefix("youtube:") {
        return id.to_owned();
    }
    crate::youtube::matched_id(t).unwrap_or_else(|| "-".into())
}

/// Where the lyrics are at for the song at `pos` (on their own clock), moved by
/// `offset` (later when more than nothing).
pub fn at_offset(pos: u32, offset: i32) -> u32 {
    (pos as i64 - offset as i64).max(0) as u32
}

#[cfg(test)]
mod tests {
    /// A one-letter Chinese or Japanese title leads another only where its word plainly
    /// ends there: "夜" is not "夜に駆ける", though it is "夜 (English ver.)".
    #[test]
    fn a_short_title_in_chinese_or_japanese_leads_only_where_its_word_ends() {
        let entry = |title: &str| serde_json::json!({"trackName": title, "artistName": "YOASOBI", "duration": 200.0});
        let nt = super::norm("夜");
        assert!(super::rank(&entry("夜に駆ける"), "yoasobi", &nt, true, 200.0, 0.0).is_none());
        assert!(super::rank(&entry("夜 (English ver.)"), "yoasobi", &nt, true, 200.0, 0.0).is_some());
        assert!(super::rank(&entry("Idol (English Version)"), "yoasobi", &super::norm("Idol"), true, 200.0, 0.0).is_some());
    }

    #[test]
    fn synced_words_without_any_stamp_or_an_unknown_length_are_never_timed() {
        let mut bad = entry(324.0, true);
        bad["syncedLyrics"] = "no stamps here\nnor here".into();
        let l = pick(vec![bad], 324.0, 324.0).unwrap();
        assert_eq!(first(&l), (None, "plain words"));
        // Neither the song's length nor the entry's is known.
        let mut none = entry(324.0, true);
        none["duration"] = 0.0.into();
        let l = pick(vec![none], 0.0, 0.0).unwrap();
        assert_eq!(first(&l), (None, "plain words"));
    }

    #[test]
    fn an_untimed_exact_answer_gives_way_to_a_timed_candidate_for_what_is_heard() {
        // The exact (plain) answer first, then the list: the timed 287 s entry wins.
        let exact = pick(vec![entry(324.0, true)], 324.0, 287.0).unwrap();
        assert!(exact.iter().all(|l| l.0.is_none()));
        let list = pick(vec![entry(324.0, true), entry(287.0, true)], 324.0, 287.0).unwrap();
        assert!(list.iter().any(|l| l.0.is_some()));
    }

    #[test]
    fn lines_running_past_the_audio_heard_are_not_timed_to_it() {
        // LRCLIB files 324 s worth of lines under 287 s: heard as 287 s they would drift.
        let mut liar = entry(287.0, true);
        liar["syncedLyrics"] = "[00:01.00] synced 287\n[05:23.27] ".into();
        let l = pick(vec![liar.clone()], 324.0, 287.0).unwrap();
        assert_eq!(first(&l), (None, "plain words"));
        // Where the audio is the full 324 s the honest 324 s lines are used.
        let l = pick(vec![liar, entry(324.0, true)], 324.0, 324.0).unwrap();
        assert_eq!(first(&l), (Some(1000), "synced 324"));
    }

    use super::{best_of, Line};
    use serde_json::Value;

    fn entry(dur: f64, synced: bool) -> Value {
        let mut v = serde_json::json!({"trackName": "Cowboys", "artistName": "Fugees", "duration": dur, "plainLyrics": "plain words"});
        if synced {
            let end = dur as u32 - 1;
            v["syncedLyrics"] = format!("[00:01.00] synced {dur}\n[{:02}:{:02}.00] ", end / 60, end % 60).into();
        }
        v
    }
    fn pick(found: Vec<Value>, secs: f64, clock: f64) -> Option<Vec<Line>> {
        best_of(found, "fugees", "cowboys", true, secs, clock)
    }
    fn first(l: &[Line]) -> (Option<u32>, &str) {
        (l[0].0, l[0].1.as_str())
    }

    #[test]
    fn a_synced_entry_matching_the_edit_heard_keeps_its_times() {
        let l = pick(vec![entry(324.0, true), entry(287.0, true)], 324.0, 287.0).unwrap();
        assert_eq!(first(&l), (Some(1000), "synced 287"));
        // Even when the catalogue length only matches the other cut.
        let l = pick(vec![entry(287.0, true)], 324.0, 287.0).unwrap();
        assert_eq!(first(&l).0, Some(1000));
    }

    #[test]
    fn times_of_another_length_than_heard_are_never_applied() {
        let l = pick(vec![entry(324.0, true)], 324.0, 287.0).unwrap();
        assert_eq!(first(&l), (None, "plain words"));
    }

    #[test]
    fn matching_lengths_and_unknown_clock_stay_timed() {
        let l = pick(vec![entry(324.0, true), entry(287.0, true)], 324.0, 324.0).unwrap();
        assert_eq!(first(&l), (Some(1000), "synced 324"));
        // No heard length: the clock is the catalogue's.
        let l = pick(vec![entry(287.0, true), entry(324.0, true)], 324.0, 324.0).unwrap();
        assert_eq!(first(&l), (Some(1000), "synced 324"));
        let l = pick(vec![entry(324.0, false)], 324.0, 324.0).unwrap();
        assert_eq!(first(&l), (None, "plain words"));
    }

    #[test]
    fn a_lyrics_offset_is_kept_by_song_and_audio_within_its_reach() {
        let uri = format!("spotify:track:offset{}", std::process::id());
        assert_eq!(super::offset(&uri, "aud1"), 0);
        super::set_offset(&uri, "aud1", -400);
        assert_eq!(super::offset(&uri, "aud1"), -400);
        // (Another audio, another offset: words timed to one are out by another amount.)
        assert_eq!(super::offset(&uri, "video1"), 0);
        super::set_offset(&uri, "video1", 99_000);
        assert_eq!(super::offset(&uri, "video1"), super::OFFSET_MAX_MS);
        super::set_offset(&uri, "video1", -99_000);
        assert_eq!(super::offset(&uri, "video1"), -super::OFFSET_MAX_MS);
        // Kept on disk, read back as set.
        *super::OFFSETS.lock().unwrap() = None;
        assert_eq!((super::offset(&uri, "aud1"), super::offset(&uri, "video1")), (-400, -super::OFFSET_MAX_MS));
        // Reset: nothing kept.
        super::set_offset(&uri, "aud1", 0);
        let file = std::fs::read_to_string(super::offsets_file()).unwrap();
        assert!(!file.contains(&format!("{uri} aud1")) && file.contains(&format!("{uri} video1")));
        // Later lyrics are behind the song; earlier, ahead of it.
        assert_eq!((super::at_offset(10_000, 500), super::at_offset(10_000, -500), super::at_offset(100, 500)), (9_500, 10_500, 0));
    }

    #[test]
    fn only_the_latest_lyrics_offsets_are_kept() {
        let mut all = Vec::new();
        for n in 0..super::KEPT_OFFSETS + 5 {
            super::note_offset(&mut all, format!("s{n} a"), 100);
        }
        assert_eq!(all.len(), super::KEPT_OFFSETS);
        assert_eq!((all[0].0.as_str(), all.last().unwrap().0.clone()), ("s5 a", format!("s{} a", super::KEPT_OFFSETS + 4)));
        // Set again, a song's offset is the latest; set to nothing, it goes.
        super::note_offset(&mut all, "s5 a".into(), -200);
        assert_eq!(all.last().unwrap(), &("s5 a".to_owned(), -200));
        super::note_offset(&mut all, "s5 a".into(), 0);
        assert!(!all.iter().any(|(k, _)| k == "s5 a"));
    }

    use crate::api::Track;

    /// A mix (or a song with no title) has no words to look for: that answer is final,
    /// so it is kept and not asked for again every second the song plays.
    #[test]
    fn songs_without_words_to_find_are_answered_for_good() {
        let none = |_: &Track| None;
        let mix = Track { uri: "youtube:HIr8vgRllxc".into(), name: "an hour of jungle".into(), duration_ms: 55 * 60_000, ..Default::default() };
        let found = super::fetch_heard(&mix, &none);
        assert!(found.lines.is_empty() && found.timed_to_upload);
        // Words that came without times stay known as untimed once they are no longer
        // here (the video's showing in their place, and they were not kept): the
        // record's are not asked for again every time that is looked at.
        let mut known = std::collections::HashSet::new();
        let (plain, timed): (Vec<super::Line>, Vec<super::Line>) = (vec![(None, "la la la".into())], vec![(Some(1000), "la la la".into())]);
        assert!(!super::untimed(&mut known, "song", None));
        assert!(super::untimed(&mut known, "song", Some(&plain)));
        assert!((0..3).all(|_| super::untimed(&mut known, "song", None)));
        assert!(super::untimed(&mut known, "song", Some(&[])) && !super::untimed(&mut known, "other", None));
        // Until words with times are here for it.
        assert!(!super::untimed(&mut known, "song", Some(&timed)) && !super::untimed(&mut known, "song", None));
        let untitled = Track { uri: "youtube:aaaaaaaaaaa".into(), duration_ms: 180_000, ..Default::default() };
        assert!(super::fetch_heard(&untitled, &none).timed_to_upload);
    }

    /// LRCLIB unreachable (offline) is "couldn't tell": no words found, and unsure, so
    /// the song is never noted as having none (it was, for a week).
    #[test]
    fn lyrics_that_couldnt_be_asked_for_are_unsure() {
        crate::net::offline_here();
        let none = |_: &Track| None;
        let song = Track { uri: "soundcloud:123".into(), name: "Archangel".into(), artists: "Burial".into(), duration_ms: 240_000, ..Default::default() };
        let found = super::fetch_heard(&song, &none);
        assert!(found.lines.is_empty() && found.unsure);
    }

    /// When `captions::align` fails and falls back to Spotify/LRCLIB lines, `heard` must
    /// be cleared so stale/unaligned YouTube caption word timings never ride on unaligned
    /// record lines.
    #[test]
    fn failed_caption_align_clears_heard_so_stale_word_timings_never_ride_on_fallback() {
        let caps = crate::captions::Captions {
            words: (0..25).map(|i| (i * 500, format!("unrelated{i}"))).collect(),
            lines: Vec::new(),
            written: false,
            timed: true,
        };
        let entries = vec![(0, vec![
            (Some(1_000), "one two three four".to_owned()),
            (Some(5_000), "five six seven eight".to_owned()),
            (Some(9_000), "nine ten eleven twelve".to_owned()),
            (Some(13_000), "thirteen fourteen fifteen sixteen".to_owned()),
        ])];
        // Pre-seed `heard` as if an earlier step had populated it: failed alignment must
        // clear it completely.
        let mut heard = caps.words.clone();
        assert!(super::align_with_captions(&entries, &caps, &mut heard, &[]).is_none());
        assert!(heard.is_empty(), "stale word timings survived failed align: {heard:?}");
    }

}
