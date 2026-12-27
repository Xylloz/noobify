//! NetEase Cloud Music's open lyrics: synced words for a great many songs, those sung
//! in Chinese, Japanese and Korean above all, which LRCLIB often lacks. Asked only
//! after LRCLIB found nothing timed (see `lyrics::find`), a search and one song's
//! words, and named only as noobify.

use crate::lyrics::{norm, Line};
use serde_json::Value;

/// One song in NetEase's search answer.
#[derive(Debug, PartialEq)]
pub(crate) struct Song {
    pub id: u64,
    pub name: String,
    pub artists: Vec<String>,
    pub ms: u64,
}

/// One answer of NetEase's: Err when it couldn't be asked or turned the question down.
fn ask(url: &str) -> Result<Value, ()> {
    if cfg!(test) {
        return Err(());
    }
    crate::trace(&format!("netease: {url}"));
    crate::http::get(url)
        .header("User-Agent", crate::http::USER_AGENT)
        .header("Referer", "https://music.163.com/")
        .call()
        .map_err(|_| ())?
        .body_mut()
        .read_json()
        .map_err(|_| ())
}

/// The songs in a search answer.
pub(crate) fn songs(v: &Value) -> Vec<Song> {
    v["result"]["songs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(Song {
                id: s["id"].as_u64()?,
                name: s["name"].as_str()?.to_owned(),
                artists: s["artists"].as_array().or(s["ar"].as_array()).into_iter().flatten().filter_map(|a| a["name"].as_str().map(str::to_owned)).collect(),
                ms: s["duration"].as_u64().or(s["dt"].as_u64()).unwrap_or(0),
            })
        })
        .collect()
}

/// The lines of an LRC text, in order of time: a line sung more than once (several
/// stamps before it) is at each of its times, and the credits NetEase puts first
/// ("作词 : ...", "Composer: ...") are left out.
pub(crate) fn lrc(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some((stamp, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let Some((min, sec)) = stamp.split_once(':') else { break };
            let (Ok(min), Ok(sec)) = (min.trim().parse::<u32>(), sec.trim().parse::<f32>()) else { break };
            // (A stamp no song has, as [999999:00] or [00:-1], ends the stamps.)
            if !(sec.is_finite() && (0.0..3600.0).contains(&sec)) || min >= 600 {
                break;
            }
            stamps.push(min * 60_000 + (sec * 1000.0).round() as u32);
            rest = after;
        }
        let words = rest.trim();
        let credit = ["作词", "作曲", "编曲", "制作", "词", "曲", "lyrics", "composer", "arranger", "producer", "作詞", "編曲", "작사", "작곡", "편곡"]
            .iter()
            .any(|c| words.to_lowercase().strip_prefix(c).is_some_and(|r| r.trim_start().starts_with([':', '：'])));
        if credit {
            continue;
        }
        out.extend(stamps.into_iter().map(|ms| (Some(ms), words.to_owned())));
    }
    out.sort_by_key(|l| l.0);
    // An empty line first is the gap before the words start, not a line.
    while out.first().is_some_and(|l| l.1.is_empty()) {
        out.remove(0);
    }
    out
}

/// The best of `found` for `artist` and `title` (as `norm` has them): the title the
/// same (or within it, when long enough to say so) and an artist the same, nearest in
/// length to `secs` (0 when not known) and no more than 15 s off it.
pub(crate) fn pick<'a>(found: &'a [Song], artist: &str, title: &str, secs: f64) -> Option<&'a Song> {
    let (na, nt) = (norm(artist), norm(title));
    found
        .iter()
        .filter(|s| {
            let ct = norm(&s.name);
            let title_ok = ct == nt || (ct.chars().count().min(nt.chars().count()) >= 5 && (ct.contains(&nt) || nt.contains(&ct)));
            let artist_ok = s.artists.iter().any(|a| {
                let ca = norm(a);
                !ca.is_empty() && !na.is_empty() && (ca.contains(&na) || na.contains(&ca))
            });
            title_ok && artist_ok && (secs == 0.0 || (s.ms as f64 / 1000.0 - secs).abs() <= 15.0)
        })
        .min_by_key(|s| ((s.ms as f64 / 1000.0 - secs).abs() * 1000.0) as u64)
}

/// The words of `artist`'s `title` on NetEase: timed when what is heard (`clock`, in
/// seconds; 0 when that doesn't matter) is as long as the song there, and its lines
/// run no further; without times otherwise. Nothing when there is no confident match.
pub fn find(artist: &str, title: &str, secs: f64, clock: f64) -> Option<Vec<Line>> {
    let q = crate::http::encode(&format!("{artist} {title}"));
    let found = songs(&ask(&format!("https://music.163.com/api/search/get/web?s={q}&type=1&limit=10")).ok()?);
    let song = pick(&found, artist, title, secs)?;
    let v = ask(&format!("https://music.163.com/api/song/lyric?id={}&lv=1&tv=-1", song.id)).ok()?;
    let lines = lrc(v["lrc"]["lyric"].as_str()?);
    if lines.iter().all(|l| l.1.is_empty()) {
        return None;
    }
    Some(timed_for(lines, song.ms as f64 / 1000.0, clock))
}

/// `lines` as they hold for what is heard: with their times when that runs as long as
/// the song they were timed to (`secs`) and no line runs past it, without otherwise.
pub(crate) fn timed_for(mut lines: Vec<Line>, secs: f64, clock: f64) -> Vec<Line> {
    let last = lines.iter().filter_map(|l| l.0).max().unwrap_or(0) as f64 / 1000.0;
    let holds = clock == 0.0 || (secs > 0.0 && (secs - clock).abs() <= 3.0 && last <= clock + 3.0);
    if !holds {
        lines.iter_mut().for_each(|l| l.0 = None);
        lines.retain(|l| !l.1.is_empty());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_lines_come_in_order_without_the_credits() {
        let text = "[00:00.00] 作词 : 某人\n[00:00.50] 作曲 : 某人\n[00:01.00]\n[00:12.34]夜に駆ける\n[00:20.00][01:20.00]沈むように溶けてゆくように\n[ti:none]\n[00:30.5]二人だけの空が広がる夜に";
        let lines = lrc(text);
        assert_eq!(lines, vec![
            (Some(12_340), "夜に駆ける".to_owned()),
            (Some(20_000), "沈むように溶けてゆくように".to_owned()),
            (Some(30_500), "二人だけの空が広がる夜に".to_owned()),
            (Some(80_000), "沈むように溶けてゆくように".to_owned()),
        ]);
    }

    /// Stamps no song has end a line's stamps rather than overflow.
    #[test]
    fn stamps_out_of_reach_are_not_read() {
        let lines = lrc("[999999:00]too far\n[00:-1]before\n[00:NaN]nothing\n[00:inf]never\n[01:02.50]here");
        assert_eq!(lines, vec![(Some(62_500), "here".to_owned())]);
    }

    #[test]
    fn the_song_picked_has_the_title_and_artist_and_the_length() {
        let v = serde_json::json!({"result": {"songs": [
            {"id": 1, "name": "アイドル", "artists": [{"name": "YOASOBI"}], "duration": 213_000},
            {"id": 2, "name": "アイドル", "artists": [{"name": "Cover Singer"}], "duration": 213_000},
            {"id": 3, "name": "アイドル (Live)", "artists": [{"name": "YOASOBI"}], "duration": 260_000},
        ]}});
        let found = songs(&v);
        assert_eq!(found.len(), 3);
        assert_eq!(pick(&found, "YOASOBI", "アイドル", 213.0).map(|s| s.id), Some(1));
        // Too far off the length heard: none.
        assert_eq!(pick(&found[2..], "YOASOBI", "アイドル", 213.0).map(|s| s.id), None);
        assert_eq!(pick(&found, "Someone", "アイドル", 213.0), None);
    }

    #[test]
    fn times_only_hold_for_audio_as_long() {
        let lines = vec![(Some(1000), "a".to_owned()), (Some(200_000), "b".to_owned())];
        assert!(timed_for(lines.clone(), 213.0, 212.0).iter().all(|l| l.0.is_some()));
        assert!(timed_for(lines.clone(), 213.0, 180.0).iter().all(|l| l.0.is_none()));
        assert!(timed_for(lines, 213.0, 0.0).iter().all(|l| l.0.is_some()));
    }
}
