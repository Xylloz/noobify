//! MusicBrainz, asked which artist an account's own link (a Spotify artist's, the
//! catalogue's, a YouTube channel's, a SoundCloud profile's) belongs to, and what other
//! links that artist has: one piece of evidence for `kin`. Asked only as a page opens
//! whose accounts are unclear (see `kinship::unclear`), never in a loop: one request a
//! second at most, across noobify (`pace`), as MusicBrainz asks, and named only as
//! noobify and its site, nothing of the listener's. What it answers is kept (see
//! `kinship`), so each link is asked about once in a long while.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Who is asking, as MusicBrainz wants it said: the app, its version and where to find
/// out about it.
pub(crate) const AGENT: &str = concat!("noobify/", env!("NOOBIFY_VERSION"), " ( https://noobify.xyz )");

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
/// the network is one: see `limits::sealed`): nothing is learned, and nothing is kept.
fn ask(path: &str) -> Result<Option<serde_json::Value>, String> {
    if cfg!(test) || crate::limits::sealed() {
        return Err("MusicBrainz isn't asked in a test run".into());
    }
    pace();
    crate::trace(&format!("musicbrainz: {path}"));
    match crate::http::get(&format!("https://musicbrainz.org/ws/2/{path}")).header("User-Agent", AGENT).header("Accept", "application/json").call() {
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
