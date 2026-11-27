//! Last.fm: songs and artists similar to one, as one more place Up next looks, and
//! scrobbling of what is played. Everything here does nothing until an API key is
//! saved in Settings; scrobbling also needs the account connected.

use crate::api::Track;
use crate::config;
use serde_json::Value;

const ROOT: &str = "https://ws.audioscrobbler.com/2.0/";

/// MD5 of `input` as hex. Last.fm signs requests with it; nothing else here does.
fn md5(input: &[u8]) -> String {
    const TURN: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend((input.len() as u64).wrapping_mul(8).to_le_bytes());
    for block in msg.chunks_exact(64) {
        let m: Vec<u32> = block.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let k = ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32;
            let sum = f.wrapping_add(a).wrapping_add(k).wrapping_add(m[g]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(sum.rotate_left(TURN[i / 16 * 4 + i % 4]));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    state.iter().flat_map(|s| s.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

/// The API key and its secret, when both are saved.
fn keys() -> Option<(String, String)> {
    let c = config::load();
    (!c.lastfm_key.trim().is_empty()).then(|| (c.lastfm_key.trim().to_owned(), c.lastfm_secret.trim().to_owned()))
}

/// Whether an API key is saved, so lookups can be made.
pub fn ready() -> bool {
    keys().is_some()
}

/// The account scrobbles go to, when one is connected.
pub fn user() -> Option<String> {
    let c = config::load();
    (!c.lastfm_session.is_empty()).then_some(c.lastfm_user)
}

/// One call. `signed` adds the signature writes and sign-in need; `post` sends it as
/// a form, which writes must be.
fn call(method: &str, params: &[(&str, &str)], signed: bool, post: bool) -> Result<Value, String> {
    let pass = crate::limits::LASTFM.gate().map_err(|no| no.to_string())?;
    call_with(&pass, method, params, signed, post)
}

/// Whether Last.fm answers again: its top artist, the smallest list it has.
pub(crate) fn probe(pass: &crate::limits::Pass) -> crate::limits::Probe {
    use crate::limits::Probe;
    if cfg!(test) || keys().is_none() {
        return Probe::Back;
    }
    // (A refusal is told through the pass.)
    match call_with(pass, "chart.getTopArtists", &[("limit", "1")], false, false) {
        Ok(_) => Probe::Back,
        Err(e) if e.starts_with("Last.fm:") => Probe::Back,
        Err(_) => Probe::NoAnswer,
    }
}

/// `call`, with leave to ask: Last.fm's gate's. Its "Rate limit exceeded" (error 29,
/// or a 429) closes the gate.
fn call_with(pass: &crate::limits::Pass, method: &str, params: &[(&str, &str)], signed: bool, post: bool) -> Result<Value, String> {
    let (key, secret) = keys().ok_or("No Last.fm API key is saved")?;
    let mut all: Vec<(String, String)> = params.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    all.push(("method".into(), method.into()));
    all.push(("api_key".into(), key));
    if signed {
        if secret.is_empty() {
            return Err("The Last.fm shared secret is not saved".into());
        }
        // Every parameter in name order, name then value, then the secret.
        all.sort();
        let plain: String = all.iter().map(|(k, v)| format!("{k}{v}")).collect();
        all.push(("api_sig".into(), md5(format!("{plain}{secret}").as_bytes())));
    }
    all.push(("format".into(), "json".into()));
    let agent = "noobify (desktop music player)";
    let sent = if post {
        crate::http::post(ROOT).header("User-Agent", agent).send_form(all.iter().map(|(k, v)| (k.as_str(), v.as_str())))
    } else {
        let mut get = crate::http::get(ROOT).header("User-Agent", agent);
        for (k, v) in &all {
            get = get.query(k, v);
        }
        get.call()
    };
    let mut sent = sent.map_err(|e| {
        if matches!(e, ureq::Error::StatusCode(429)) {
            pass.refused(None);
        }
        e.to_string()
    })?;
    let v: Value = sent.body_mut().read_json().map_err(|e| e.to_string())?;
    if v["error"].as_u64() == Some(29) {
        pass.refused(None);
        return Err(crate::limits::words("Last.fm", crate::limits::LASTFM.minutes()));
    }
    match v["message"].as_str().filter(|_| v["error"].is_number()) {
        Some(why) => Err(format!("Last.fm: {why}")),
        None => Ok(v),
    }
}

/// Last.fm gives one thing as itself and several as a list.
fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Null => Vec::new(),
        one => vec![one.clone()],
    }
}

/// Songs listeners of this one also play, as (artist, title), the closest first.
pub fn similar_tracks(artist: &str, title: &str, count: usize) -> Vec<(String, String)> {
    if !ready() || artist.is_empty() || title.is_empty() {
        return Vec::new();
    }
    let found = call("track.getSimilar", &[("artist", artist), ("track", title), ("limit", &count.to_string()), ("autocorrect", "1")], false, false);
    let Ok(v) = found else { return Vec::new() };
    list(&v["similartracks"]["track"]).iter().filter_map(|t| Some((t["artist"]["name"].as_str()?.to_owned(), t["name"].as_str()?.to_owned()))).collect()
}

/// Artists close to this one, the closest first.
pub fn similar_artists(artist: &str, count: usize) -> Vec<String> {
    if !ready() || artist.is_empty() {
        return Vec::new();
    }
    let Ok(v) = call("artist.getSimilar", &[("artist", artist), ("limit", &count.to_string()), ("autocorrect", "1")], false, false) else { return Vec::new() };
    list(&v["similarartists"]["artist"]).iter().filter_map(|a| a["name"].as_str().map(str::to_owned)).collect()
}

/// Starts connecting an account: the page to approve noobify on, and the token that
/// `finish_connect` trades for the account once that is done.
pub fn start_connect() -> Result<(String, String), String> {
    let (key, _) = keys().ok_or("Save the Last.fm API key first")?;
    let v = call("auth.getToken", &[], true, false)?;
    let token = v["token"].as_str().ok_or("Last.fm gave no token")?.to_owned();
    Ok((format!("https://www.last.fm/api/auth/?api_key={key}&token={token}"), token))
}

/// The account's name once the listener has approved noobify on Last.fm's page;
/// an error until then.
pub fn finish_connect(token: &str) -> Result<String, String> {
    let v = call("auth.getSession", &[("token", token)], true, false)?;
    let (name, session) = (v["session"]["name"].as_str().ok_or("Not approved yet")?.to_owned(), v["session"]["key"].as_str().ok_or("Not approved yet")?.to_owned());
    config::update(|c| (c.lastfm_user, c.lastfm_session) = (name.clone(), session));
    Ok(name)
}

pub fn disconnect() {
    config::update(|c| (c.lastfm_user, c.lastfm_session) = (String::new(), String::new()));
}

/// What a write says about a song, or None when scrobbling is off or not connected.
fn about(t: &Track) -> Option<Vec<(&'static str, String)>> {
    let c = config::load();
    if !c.scrobble || c.lastfm_session.is_empty() {
        return None;
    }
    let (artist, title, _) = crate::lyrics::wanted(t);
    let mut said = vec![("artist", artist), ("track", title), ("sk", c.lastfm_session)];
    if !t.album.is_empty() && (!crate::youtube::is_track(&t.uri) || crate::youtube::is_record(&t.uri)) {
        said.push(("album", t.album.clone()));
    }
    if t.duration_ms > 0 {
        said.push(("duration", (t.duration_ms / 1000).to_string()));
    }
    Some(said)
}

fn write(method: &str, said: Vec<(&'static str, String)>) {
    let said: Vec<(&str, &str)> = said.iter().map(|(k, v)| (*k, v.as_str())).collect();
    if let Err(e) = call(method, &said, true, true) {
        crate::trace(&format!("lastfm: {method} failed: {e}"));
    }
}

/// Tells Last.fm what has just started. Returns at once. (Offline, not told: it would
/// be over by the time it could be.)
pub fn now_playing(t: &Track) {
    if !crate::net::up() {
        return;
    }
    if let Some(said) = about(t) {
        crate::pool::spawn(move || write("track.updateNowPlaying", said));
    }
}

/// Records a song as listened to; `began` is when it started (seconds since 1970).
/// Returns at once. Each is kept on this PC (`scrobbles.json`) until Last.fm has it, so
/// one made offline, or while working offline, or that didn't get through, is sent once
/// it can be (see `flush`).
pub fn scrobble(t: &Track, began: u64) {
    if about(t).is_none() {
        return;
    }
    let (artist, track, _) = crate::lyrics::wanted(t);
    let album = (!t.album.is_empty() && (!crate::youtube::is_track(&t.uri) || crate::youtube::is_record(&t.uri))).then(|| t.album.clone());
    let kept = Kept { artist, track, album, duration: (t.duration_ms > 0).then_some(u64::from(t.duration_ms / 1000)), timestamp: began };
    if KEPT.edit(|all| all.push(kept)).is_none() {
        crate::trace("lastfm: the scrobbles waiting couldn't be read; this one isn't kept");
        return;
    }
    crate::pool::spawn(flush);
}

/// A scrobble kept on this PC until Last.fm has it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Kept {
    artist: String,
    track: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    duration: Option<u64>,
    /// When it began, in seconds since 1970.
    timestamp: u64,
}

fn kept_file() -> std::path::PathBuf {
    config::dir().join("scrobbles.json")
}

static KEPT: crate::store::Store<Vec<Kept>> = crate::store::Store::new(kept_file, "the scrobbles waiting for Last.fm");

/// Scrobbles sent in one call: the most Last.fm takes.
const AT_ONCE: usize = 50;
/// The oldest scrobble Last.fm takes (s): older ones are let go of.
const OLDEST: u64 = 14 * 86_400;

/// Whether a scrobble that began at `timestamp` is still taken at `now`.
fn still_taken(timestamp: u64, now: u64) -> bool {
    now < timestamp + OLDEST
}

/// One call's worth of scrobbles, as Last.fm wants them: each numbered.
fn numbered(batch: &[Kept], session: &str) -> Vec<(String, String)> {
    let mut all = vec![("sk".to_owned(), session.to_owned())];
    for (i, k) in batch.iter().enumerate() {
        all.push((format!("artist[{i}]"), k.artist.clone()));
        all.push((format!("track[{i}]"), k.track.clone()));
        all.push((format!("timestamp[{i}]"), k.timestamp.to_string()));
        if let Some(album) = &k.album {
            all.push((format!("album[{i}]"), album.clone()));
        }
        if let Some(secs) = k.duration {
            all.push((format!("duration[{i}]"), secs.to_string()));
        }
    }
    all
}

/// Sends the scrobbles waiting, `AT_ONCE` a call, oldest first, while this PC is
/// online (and, back from offline, once it is the scrobbles' turn: see `net::Turn`).
/// Each sent is let go of once Last.fm answered (it may ignore some, which it would
/// again); one that didn't get through waits for the next time. One at a time.
fn flush() {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = ONE.try_lock() else { return };
    loop {
        let c = config::load();
        if !crate::net::may(crate::net::Turn::Scrobbles) || c.lastfm_session.is_empty() {
            return;
        }
        let now = crate::now_secs();
        let batch = KEPT
            .edit_if(|all| {
                let before = all.len();
                all.retain(|k| still_taken(k.timestamp, now));
                (all.iter().take(AT_ONCE).cloned().collect::<Vec<_>>(), all.len() != before)
            })
            .unwrap_or_default();
        if batch.is_empty() {
            return;
        }
        let said = numbered(&batch, &c.lastfm_session);
        let said: Vec<(&str, &str)> = said.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        match call("track.scrobble", &said, true, true) {
            Ok(_) => {
                crate::trace(&format!("lastfm: {} scrobbled", batch.len()));
                KEPT.edit(|all| all.retain(|k| !batch.contains(k)));
            }
            Err(e) => {
                crate::trace(&format!("lastfm: {} scrobbles wait: {e}", batch.len()));
                return;
            }
        }
    }
}

/// Sends what waited from last time, and each time this PC is back online.
pub fn start() {
    crate::pool::spawn(|| {
        flush();
        let mut seen = crate::net::returns();
        loop {
            crate::net::wait_back(crate::net::Turn::Scrobbles, &mut seen);
            flush();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrobbles_go_numbered_and_only_while_last_fm_takes_them() {
        let k = |t: u64, album: Option<&str>| Kept { artist: "Kanye West".into(), track: "Runaway".into(), album: album.map(Into::into), duration: Some(547), timestamp: t };
        let said = numbered(&[k(100, Some("MBDTF")), k(200, None)], "key");
        let has = |name: &str, value: &str| said.iter().any(|(n, v)| n == name && v == value);
        assert!(has("sk", "key") && has("artist[0]", "Kanye West") && has("timestamp[1]", "200") && has("album[0]", "MBDTF") && has("duration[1]", "547"));
        assert!(!said.iter().any(|(n, _)| n == "album[1]"));
        assert!(still_taken(100, 100 + OLDEST - 1));
        assert!(!still_taken(100, 100 + OLDEST));
    }

    #[test]
    fn md5_matches_known_digests() {
        assert_eq!(super::md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(super::md5(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(super::md5(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        // Longer than one block, to cover the padding spilling into a second one.
        assert_eq!(super::md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"), "57edf4a22be3c955ac49da2e2107b67a");
    }
}
