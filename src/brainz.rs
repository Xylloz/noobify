//! MusicBrainz, asked which artist an account's own link (a Spotify artist's, the
//! catalogue's, a YouTube channel's, a SoundCloud profile's) belongs to, and what other
//! links that artist has: one piece of evidence for `kin`. Asked only as a page opens
//! whose accounts are unclear (see `kinship::unclear`), never in a loop: one request a
//! second at most, across noobify (`pace`), as MusicBrainz asks, and named only as
//! noobify and its site, nothing of the listener's. What it answers is kept (see
//! `kinship`), so each link is asked about once in a long while.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// When MusicBrainz was last asked anything, by anyone here.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Waits until a second has passed since the last request to MusicBrainz, then takes
/// the turn. (Held while waiting, so two asking at once go one after the other.)
pub fn pace() {
    let mut last = crate::lock(&LAST);
    if let Some(at) = *last {
        std::thread::sleep(Duration::from_millis(1000).saturating_sub(at.elapsed()));
    }
    *last = Some(Instant::now());
}

/// One answer of MusicBrainz's web service: None when it doesn't know what was asked
/// about (404). Err when it couldn't be asked or didn't answer (a test run sealed off
/// the network is one: see `net::sealed`): nothing is learned, and nothing is kept.
fn ask(path: &str) -> Result<Option<serde_json::Value>, String> {
    if cfg!(test) || crate::net::sealed() {
        return Err("MusicBrainz isn't asked in a test run".into());
    }
    pace();
    crate::trace(&format!("musicbrainz: {path}"));
    match crate::http::get(&format!("https://musicbrainz.org/ws/2/{path}")).header("User-Agent", crate::http::USER_AGENT).header("Accept", "application/json").call() {
        Ok(mut answer) => answer.body_mut().read_json().map(Some).map_err(|e| e.to_string()),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The MusicBrainz artists whose links include `resource` (an account's own address,
/// as MusicBrainz files it), each with every link it has: as (its id, its links).
/// Empty when MusicBrainz knows no artist there.
pub fn artists_at(resource: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let Some(found) = ask(&format!("url?resource={}&inc=artist-rels&fmt=json", crate::api::encode(resource)))? else { return Ok(Vec::new()) };
    let mut ids: Vec<String> = Vec::new();
    for rel in found["relations"].as_array().into_iter().flatten() {
        if let Some(id) = rel["artist"]["id"].as_str().filter(|id| !ids.iter().any(|i| i == id)) {
            ids.push(id.to_owned());
        }
    }
    // (A link two or three artists claim says as much, enough for `kin` to trust none.)
    let mut out = Vec::new();
    for id in ids.into_iter().take(3) {
        let links = match ask(&format!("artist/{id}?inc=url-rels&fmt=json"))? {
            Some(artist) => artist["relations"].as_array().into_iter().flatten().filter_map(|r| r["url"]["resource"].as_str().map(str::to_owned)).collect(),
            None => Vec::new(),
        };
        out.push((id, links));
    }
    Ok(out)
}

/// The other names an artist and one of their songs go by, as MusicBrainz knows them
/// (in another script, say: YOASOBI's "Idol" is also "アイドル"), as (the artist's,
/// the song's), each with the name asked about first. Asked once per song in a run
/// (two requests, paced), and only when the lyrics could be found under no name the
/// song has here; on any failure, just the names asked about.
pub fn names(artist: &str, title: &str) -> (Vec<String>, Vec<String>) {
    static KNOWN: Mutex<Vec<((String, String), (Vec<String>, Vec<String>))>> = Mutex::new(Vec::new());
    let key = (artist.to_owned(), title.to_owned());
    if let Some((_, found)) = crate::lock(&KNOWN).iter().find(|(k, _)| *k == key) {
        return found.clone();
    }
    let quoted = |s: &str| format!("\"{}\"", s.replace(['"', '\\'], " "));
    let mut artists = vec![artist.to_owned()];
    let mut titles = vec![title.to_owned()];
    if let Ok(Some(found)) = ask(&format!("artist?query={}&limit=3&fmt=json", crate::api::encode(&format!("artist:{} OR alias:{}", quoted(artist), quoted(artist))))) {
        let (a, id) = artist_aliases(&found, artist);
        artists.extend(a);
        if let Some(id) = id
            && let Ok(Some(found)) = ask(&format!("recording?query={}&limit=10&fmt=json", crate::api::encode(&format!("arid:{id} AND (recording:{} OR alias:{})", quoted(title), quoted(title)))))
        {
            titles.extend(recording_names(&found));
        }
    }
    let dedup = |list: &mut Vec<String>| {
        let mut seen = Vec::new();
        list.retain(|n| {
            let k = crate::lyrics::norm(n);
            !k.is_empty() && !seen.contains(&k) && {
                seen.push(k);
                true
            }
        });
    };
    dedup(&mut artists);
    dedup(&mut titles);
    let found = (artists, titles);
    crate::lock(&KNOWN).push((key, found.clone()));
    found
}

/// The best-matching artist of a MusicBrainz artist search `found` for `asked` (scored
/// 90 or more): its name and aliases, and its id.
fn artist_aliases(found: &serde_json::Value, asked: &str) -> (Vec<String>, Option<String>) {
    let Some(best) = found["artists"].as_array().and_then(|a| a.first()).filter(|a| a["score"].as_u64().unwrap_or(0) >= 90) else { return (Vec::new(), None) };
    let mut names: Vec<String> = best["name"].as_str().map(str::to_owned).into_iter().collect();
    names.extend(best["aliases"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(str::to_owned)));
    names.retain(|n| crate::lyrics::norm(n) != crate::lyrics::norm(asked));
    (names, best["id"].as_str().map(str::to_owned))
}

/// The titles and title aliases of a MusicBrainz recording search's results (scored 90
/// or more).
fn recording_names(found: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    for r in found["recordings"].as_array().into_iter().flatten().filter(|r| r["score"].as_u64().unwrap_or(0) >= 90) {
        out.extend(r["title"].as_str().map(str::to_owned));
        out.extend(r["aliases"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(str::to_owned)));
    }
    out
}

#[cfg(test)]
mod name_tests {
    /// MusicBrainz's other names for an artist and a song, from its answers: in
    /// another script, and never the name already asked about.
    #[test]
    fn other_names_come_from_aliases_and_recordings() {
        let artists = serde_json::json!({"artists": [
            {"id": "a1", "score": 100, "name": "YOASOBI", "aliases": [{"name": "ヨアソビ"}, {"name": "yoasobi"}]},
            {"id": "a2", "score": 60, "name": "Someone Else", "aliases": []}
        ]});
        let (names, id) = super::artist_aliases(&artists, "YOASOBI");
        assert_eq!((names, id.as_deref()), (vec!["ヨアソビ".to_owned()], Some("a1")));
        let weak = serde_json::json!({"artists": [{"id": "a2", "score": 60, "name": "Nope"}]});
        assert_eq!(super::artist_aliases(&weak, "x"), (Vec::new(), None));
        let recs = serde_json::json!({"recordings": [
            {"score": 100, "title": "アイドル", "aliases": [{"name": "Idol"}]},
            {"score": 95, "title": "Idol"},
            {"score": 40, "title": "Unrelated"}
        ]});
        assert_eq!(super::recording_names(&recs), ["アイドル", "Idol", "Idol"]);
        // In a test run nothing is asked: the names asked about come back.
        assert_eq!(super::names("YOASOBI", "Idol"), (vec!["YOASOBI".to_owned()], vec!["Idol".to_owned()]));
    }
}
