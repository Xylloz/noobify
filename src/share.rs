//! A song shared from its menu: one link, `<relay>/song?u=<song>&t=<title>&a=<artists>`.
//! The page it opens (relay/, `/song`) plays the song in noobify if a friend has it,
//! or else shows it with the song on Spotify, YouTube, SoundCloud, Deezer and Apple
//! Music (itself where the link says where it is from, a search there by its name
//! elsewhere). Nothing is kept anywhere: the link is all there is of it.
//!
//! A list shared from its page's Share button: its title and its songs (where each
//! plays from, its title, artists and length) are kept by the relay at a random,
//! unlisted link, `<relay>/l/<id>` (relay/src/lists.js), for the time the listener chose
//! (`Expiry`: an hour to 30 days, a day unless they choose otherwise), or until they
//! delete it from the same Share. Only what the button was clicked for leaves the PC,
//! and never one of the listener's own files: those are left out of the list before it
//! is sent. Shared again unchanged while its link still works, the same link is given
//! again (see `active`), so nothing is kept twice.

use crate::api::Track;

/// The most of a title or artists a link carries (the page shows no more).
const MOST: usize = 200;

/// The link that shares this song, or None for one with nothing to share: a file of
/// the listener's own (its uri names where it is on this PC, which no link may carry;
/// its menu offers no Share), or a song without a name. A song from somewhere a friend's
/// noobify can't play it from (the catalogue's, Discogs') is shared by its name alone.
pub fn song_link(t: &Track) -> Option<String> {
    if crate::local::is_local(&t.uri) {
        return None;
    }
    let name = crate::along::clean(&t.name, MOST);
    if name.is_empty() {
        return None;
    }
    let artists = crate::along::clean(&t.artists, MOST);
    let uri = if crate::link::linkable(&t.uri) { format!("u={}&", crate::api::encode(&t.uri)) } else { String::new() };
    Some(format!("{}/song?{uri}t={}&a={}", crate::along::site(), crate::api::encode(&name), crate::api::encode(&artists)))
}

/// The most songs a shared list may have (as the relay keeps it).
pub const MOST_SONGS: usize = 2000;

/// How long a shared list's link works, as the listener chooses it on Share (the
/// relay's `TTLS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Expiry {
    Hour,
    #[default]
    Day,
    Week,
    Month,
}

impl Expiry {
    pub const ALL: [Expiry; 4] = [Expiry::Hour, Expiry::Day, Expiry::Week, Expiry::Month];

    pub fn secs(self) -> u64 {
        match self {
            Expiry::Hour => 3600,
            Expiry::Day => 86_400,
            Expiry::Week => 604_800,
            Expiry::Month => 2_592_000,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Expiry::Hour => "1 hour",
            Expiry::Day => "24 hours",
            Expiry::Week => "7 days",
            Expiry::Month => "30 days",
        }
    }
}

/// A song of the listener's own, which never leaves the PC: a file on it (as noobify
/// lists it, or as a uri naming its place), or one in Spotify's list of local files.
fn own_file(uri: &str) -> bool {
    crate::local::is_local(uri) || uri.starts_with("file:") || uri.starts_with("spotify:local:")
}

/// A list as it is shared: what is sent, and how many of its songs are left out for
/// being the listener's own files.
pub struct ListShare {
    pub body: serde_json::Value,
    /// How many songs are in it.
    pub kept: usize,
    /// How many of the listener's own files were left out.
    pub skipped: usize,
    /// The same for the same title and songs, in the same order: what `reused` goes by.
    pub key: String,
}

/// `tracks` under `title` as a list to share: none of the listener's own files, the
/// rest each with where it plays from (when any noobify can find it there, see
/// `link::linkable`; else its name alone), its title, artists and length; at most
/// `MOST_SONGS` of them.
pub fn list_share(title: &str, tracks: &[Track]) -> ListShare {
    let title = crate::along::clean(title.trim_matches('"'), MOST);
    let mut songs = Vec::new();
    let mut skipped = 0;
    let mut hash = 0xcbf29ce484222325u64;
    let mut mix = |s: &str| {
        s.bytes().chain([0]).for_each(|b| hash = (hash ^ b as u64).wrapping_mul(0x100000001b3));
    };
    mix(&title);
    for t in tracks {
        if own_file(&t.uri) {
            skipped += 1;
            continue;
        }
        let name = crate::along::clean(&t.name, MOST);
        if name.is_empty() || songs.len() >= MOST_SONGS {
            continue;
        }
        let mut song = serde_json::json!({ "t": name });
        let artists = crate::along::clean(&t.artists, MOST);
        if !artists.is_empty() {
            song["a"] = artists.clone().into();
        }
        if crate::link::linkable(&t.uri) {
            song["u"] = t.uri.clone().into();
            mix(&t.uri);
        } else {
            mix(&format!("{name}\u{1}{artists}"));
        }
        if t.duration_ms > 0 {
            song["d"] = t.duration_ms.into();
        }
        songs.push(song);
    }
    let kept = songs.len();
    ListShare { body: serde_json::json!({ "title": title, "tracks": songs }), kept, skipped, key: format!("{hash:016x}") }
}

/// A list's link as shared from this PC: what it is, when it stops working, and the
/// token that deletes it (given by the relay this once; it never leaves the PC again
/// but to delete the list).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    pub id: String,
    pub url: String,
    pub expires_at: u64,
    pub delete_token: String,
}

/// Where the links of lists shared from this PC are kept, by their `ListShare::key`.
/// (In a test, a file of its own: tests run side by side, each pruning by its own
/// clock.)
fn shared_file() -> std::path::PathBuf {
    #[cfg(test)]
    {
        let test = std::thread::current().name().unwrap_or("test").replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        return crate::config::dir().join(format!("shared-lists-{test}.json"));
    }
    #[cfg(not(test))]
    crate::config::dir().join("shared-lists.json")
}

/// Held while the file is read, changed and written again, so that two of those
/// at once (a share and a delete) can't lose either's change.
static SHARED_FILE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn shared_before() -> std::collections::HashMap<String, Link> {
    std::fs::read(shared_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Keeps `links`, without any that no longer work.
fn keep(mut links: std::collections::HashMap<String, Link>, now: u64) {
    links.retain(|_, l| now < l.expires_at);
    if let Ok(json) = serde_json::to_vec(&links) {
        // (Its folder too, when nothing has been kept there yet: without it the link
        // just shared would be forgotten at once, its delete token with it.)
        let _ = std::fs::create_dir_all(crate::config::dir());
        let _ =crate::config::save(shared_file(), json);
    }
}

/// The link a list of this `key` was shared at from this PC, while it still works.
pub fn active(key: &str, now: u64) -> Option<Link> {
    shared_before().remove(key).filter(|l| now < l.expires_at)
}

fn remember(key: &str, link: &Link, now: u64) {
    let _held = SHARED_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = shared_before();
    all.insert(key.to_owned(), link.clone());
    keep(all, now);
}

fn forget(key: &str, now: u64) {
    let _held = SHARED_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = shared_before();
    all.remove(key);
    keep(all, now);
}

/// How long until `link` stops working, as Share says it: "23 hours left".
pub fn time_left(link: &Link, now: u64) -> String {
    let secs = link.expires_at.saturating_sub(now);
    let (n, unit) = if secs >= 2 * 86_400 { (secs / 86_400, "day") } else if secs >= 2 * 3600 { (secs / 3600, "hour") } else { ((secs / 60).max(1), "minute") };
    format!("{n} {unit}{} left", if n == 1 { "" } else { "s" })
}

/// A shared list's id: 10 letters, digits, `-` and `_`.
pub fn list_id_ok(id: &str) -> bool {
    id.len() == 10 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The link to a shared list.
pub fn list_link(id: &str) -> String {
    format!("{}/l/{id}", crate::along::site())
}

/// What sharing a list came to.
#[derive(Debug, PartialEq)]
pub enum Shared {
    /// Its link, and how many of the listener's own files were left out of it.
    Link(Link, usize),
    /// Nothing in it but the listener's own files: nothing was sent.
    OnlyOwn,
    /// No songs at all.
    Empty,
}

/// Shares `tracks` under `title` for `expiry`: the link given before for the same list
/// while it still works (for the time it was shared for), or a new one from the relay.
/// Blocks: call from a worker thread. Goes through the one web client (see `http`), so
/// it is refused while working offline and in sealed runs.
pub fn share_list(title: &str, tracks: &[Track], expiry: Expiry) -> Result<Shared, String> {
    let mut list = list_share(title, tracks);
    if list.kept == 0 {
        return Ok(if list.skipped > 0 { Shared::OnlyOwn } else { Shared::Empty });
    }
    let now = crate::now_secs();
    if let Some(link) = active(&list.key, now) {
        return Ok(Shared::Link(link, list.skipped));
    }
    list.body["ttl"] = expiry.secs().into();
    let link = send(&list.body, now, expiry)?;
    remember(&list.key, &link, now);
    Ok(Shared::Link(link, list.skipped))
}

/// What kept a request to the relay's lists from coming to anything, as far as it can
/// be told apart: each is said in its own words (see `said`), with what to do next.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Trouble {
    /// Nothing goes out: offline, working offline, a sealed run.
    Offline,
    /// No answer in the time a request has (see `http`).
    Slow,
    /// No connection: the name not found, refused, or not noobify's certificate.
    Unreachable,
    /// A 404 or 405 that isn't the relay's own: the site didn't pass the request on.
    NotPassedOn,
    /// The relay, or what is in front of it, failing (a 5xx).
    Down(u16),
    /// Any other refusal, by its status.
    Refused(u16),
}

/// What was being asked for, as a sentence about its trouble ends.
#[derive(Clone, Copy)]
enum Asked {
    Share,
    Delete,
    Open,
}

/// The trouble a request that never got an answer met. (Written to the trace, when
/// there is one: the error itself is said nowhere else.)
fn unanswered(e: &ureq::Error) -> Trouble {
    crate::trace(&format!("share: {e}"));
    match e {
        e if e.to_string().contains(crate::net::OFFLINE) => Trouble::Offline,
        ureq::Error::Timeout(_) => Trouble::Slow,
        _ => Trouble::Unreachable,
    }
}

/// The trouble an answer of this `status` (not a success) is, `relays` when it is the
/// relay's own answer (see `from_relay`).
fn refusal(status: u16, relays: bool) -> Trouble {
    crate::trace(&format!("share: answered {status}{}", if relays { "" } else { ", not by the relay" }));
    match status {
        500..=599 => Trouble::Down(status),
        404 | 405 if !relays => Trouble::NotPassedOn,
        _ => Trouble::Refused(status),
    }
}

/// Whether an answer is the relay's own, which answers these paths in JSON alone
/// (relay/src/lists.js): not a page from the site in front of it, a filter or a sign-in.
fn from_relay(answer: &ureq::http::Response<ureq::Body>) -> bool {
    answer.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("application/json"))
}

/// A trouble as the listener is told it: what went wrong, what that came to, and what
/// to do about it where there is something.
fn said(trouble: Trouble, asked: Asked) -> String {
    let so = match asked {
        Asked::Share => "so the playlist wasn't shared",
        Asked::Delete => "so the link wasn't deleted",
        Asked::Open => "so the shared playlist wasn't opened",
    };
    match trouble {
        Trouble::Offline => format!("noobify is offline, {so}"),
        Trouble::Slow => format!("noobify.xyz took too long to answer, {so}. Check your connection and try again"),
        Trouble::Unreachable => format!("Couldn't reach noobify.xyz, {so}. Check your connection or firewall and try again"),
        Trouble::NotPassedOn => format!("noobify's site isn't passing shared playlists on right now, {so}. That's on noobify's side, not your PC: try again later"),
        Trouble::Down(status) => format!("noobify's share service is having trouble (error {status}), {so}. Try again in a few minutes"),
        Trouble::Refused(status) => format!("noobify.xyz refused the request (error {status}), {so}. Try again later"),
    }
}

/// Deletes the list of this `key` shared from this PC, at once: the relay forgets it
/// (asked with its delete token), and so does this PC. Blocks: call from a worker thread.
pub fn delete_list(key: &str) -> Result<(), String> {
    delete_at(&crate::along::site(), key)
}

fn delete_at(site: &str, key: &str) -> Result<(), String> {
    let now = crate::now_secs();
    let Some(link) = active(key, now) else {
        forget(key, now);
        return Ok(());
    };
    let url = format!("{site}/api/lists/{}", link.id);
    let answer = crate::http::delete(&url).config().http_status_as_error(false).build().header("X-Noobify-Delete", &link.delete_token).call().map_err(|e| said(unanswered(&e), Asked::Delete))?;
    match (answer.status().as_u16(), from_relay(&answer)) {
        // (Already gone there, as the relay itself says: gone. A 404 from anything else
        // says nothing of the list, which is kept here to delete later.)
        (200..=299, _) | (404, true) => {
            forget(key, now);
            Ok(())
        }
        (403, true) => Err("The relay didn't take this PC's token for that link, so it wasn't deleted".to_owned()),
        (status, relays) => Err(said(refusal(status, relays), Asked::Delete)),
    }
}

fn send(body: &serde_json::Value, now: u64, expiry: Expiry) -> Result<Link, String> {
    send_to(&crate::along::site(), body, now, expiry)
}

fn send_to(site: &str, body: &serde_json::Value, now: u64, expiry: Expiry) -> Result<Link, String> {
    let url = format!("{site}/api/lists");
    let mut answer = crate::http::post(&url).config().http_status_as_error(false).build().send_json(body).map_err(|e| said(unanswered(&e), Asked::Share))?;
    let (status, relays) = (answer.status().as_u16(), from_relay(&answer));
    if !(200..300).contains(&status) {
        return Err(match (status, relays) {
            (429, _) => "Too many lists shared just now. Try again in a minute".to_owned(),
            (413, _) => format!("That playlist is too big to share as a link ({MOST_SONGS} songs at most)"),
            // (The relay's "not a list": nothing in it that it keeps.)
            (400, true) => "This playlist couldn't be shared: it needs a name and at least one song with a title".to_owned(),
            _ => said(refusal(status, relays), Asked::Share),
        });
    }
    // (A success that isn't the relay's JSON: a sign-in page or a filter answered.)
    let answered: serde_json::Value = answer.body_mut().read_json().map_err(|_| "Something between this PC and noobify.xyz answered in its place (a sign-in page or a filter?), so the playlist wasn't shared. Try another network".to_owned())?;
    link_said(&answered, now, expiry).ok_or_else(|| "noobify's share service answered with something this version can't read, so the playlist wasn't shared. Update noobify and try again".to_owned())
}

/// The link the relay gave, as kept here: its id as an id must be, the link made here
/// (never one the answer names), and no later than the time chosen.
fn link_said(said: &serde_json::Value, now: u64, expiry: Expiry) -> Option<Link> {
    let id = said["id"].as_str().filter(|id| list_id_ok(id))?;
    let delete_token = said["delete_token"].as_str().filter(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))?;
    let latest = now + expiry.secs();
    let expires_at = said["expires_at"].as_u64().filter(|at| *at > now).unwrap_or(latest).min(latest);
    Some(Link { id: id.to_owned(), url: list_link(id), expires_at, delete_token: delete_token.to_owned() })
}

/// A shared list as it opens: its title, who shared it (if it says), its songs that
/// play here, and how many it names that don't (known only by their names).
pub struct Opened {
    pub title: String,
    pub by: String,
    pub tracks: Vec<Track>,
    pub unplayable: usize,
}

/// The list at `id`, from the relay. Blocks: call from a worker thread.
pub fn open_list(id: &str) -> Result<Opened, String> {
    open_at(&crate::along::site(), id)
}

fn open_at(site: &str, id: &str) -> Result<Opened, String> {
    if !list_id_ok(id) {
        return Err("That isn't a playlist link".into());
    }
    let url = format!("{site}/api/lists/{id}");
    let mut answer = crate::http::get(&url).config().http_status_as_error(false).build().call().map_err(|e| said(unanswered(&e), Asked::Open))?;
    match (answer.status().as_u16(), from_relay(&answer)) {
        (200..=299, _) => {}
        (404, true) => return Err("This shared playlist isn't there any more: its link expired or was deleted".to_owned()),
        (status, relays) => return Err(said(refusal(status, relays), Asked::Open)),
    }
    let list: serde_json::Value = answer.body_mut().read_json().map_err(|_| "The shared playlist couldn't be read".to_owned())?;
    Ok(opened(&list))
}

/// What a list as the relay gives it holds, read as noobify reads anything from
/// outside: only songs it can find by their uri, every name cleaned.
pub fn opened(list: &serde_json::Value) -> Opened {
    let text = |v: &serde_json::Value| crate::along::clean(v.as_str().unwrap_or_default(), MOST);
    let mut tracks = Vec::new();
    let mut unplayable = 0;
    for t in list["tracks"].as_array().into_iter().flatten().take(MOST_SONGS) {
        let uri = t["u"].as_str().unwrap_or_default();
        let name = text(&t["t"]);
        if name.is_empty() {
            continue;
        }
        let (artists, duration_ms) = (text(&t["a"]), t["d"].as_u64().filter(|d| *d < 86_400_000).unwrap_or(0) as u32);
        if !crate::link::linkable(uri) {
            // A song known only by its name and artist is kept, as one imported by name
            // is: matched by them when played, and looked up meanwhile (see `resolve`).
            if artists.is_empty() {
                unplayable += 1;
            } else {
                let song = crate::resolve::ImpSong { name, artist: artists, dur_ms: duration_ms, ..Default::default() };
                tracks.push(crate::resolve::track_for(&song));
            }
            continue;
        }
        let art = uri.strip_prefix("youtube:").map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        tracks.push(Track { uri: uri.to_owned(), name, artists, duration_ms, art, ..Default::default() });
    }
    Opened { title: text(&list["title"]), by: crate::along::clean(list["by"].as_str().unwrap_or_default(), 64), tracks, unplayable }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(uri: &str, name: &str, artists: &str) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artists.into(), ..Default::default() }
    }

    #[test]
    fn a_song_is_one_link_with_its_uri_title_and_artists() {
        let site = crate::along::site();
        assert_eq!(song_link(&track("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Let's Groove", "Earth, Wind & Fire")).unwrap(), format!("{site}/song?u=spotify%3Atrack%3A4uLU6hMCjMI75M1A2tKUQC&t=Let%27s%20Groove&a=Earth%2C%20Wind%20%26%20Fire"));
        assert_eq!(song_link(&track("youtube:dQw4w9WgXcQ", "Never", "")).unwrap(), format!("{site}/song?u=youtube%3AdQw4w9WgXcQ&t=Never&a="));
        // And what it says comes back as said, in the link noobify is opened with.
        let link = song_link(&track("deezer:487484152", "A&B=C?#%", "X+Y")).unwrap();
        let query = link.split_once('?').unwrap().1;
        let back = crate::link::song(&format!("noobify://play?{query}")).unwrap();
        assert_eq!((back.uri.as_str(), back.name.as_str(), back.artists.as_str()), ("deezer:487484152", "A&B=C?#%", "X+Y"));
    }

    #[test]
    fn nothing_in_a_title_breaks_out_of_the_link() {
        let link = song_link(&track("youtube:dQw4w9WgXcQ", "\"><script>alert(1)</script>&u=javascript:x", "a\nb\u{202e}c")).unwrap();
        let query = link.split_once('?').unwrap().1;
        assert!(query.chars().all(|c| c.is_ascii_alphanumeric() || "%&=-_.~".contains(c)), "{query}");
        assert_eq!(query.matches('&').count(), 2, "{query}");
        assert!(query.ends_with("&a=a%20bc"), "{query}");
    }

    #[test]
    fn a_long_title_is_cut_to_what_the_page_shows() {
        let link = song_link(&track("youtube:dQw4w9WgXcQ", &"é".repeat(5000), &"x".repeat(5000))).unwrap();
        assert!(link.contains(&format!("t={}&", "%C3%A9".repeat(200))) && link.ends_with(&format!("a={}", "x".repeat(200))));
    }

    #[test]
    fn a_file_of_ones_own_is_never_shared() {
        assert_eq!(song_link(&track("local:C:/Users/me/Music/Song.mp3", "Song", "Me")), None);
        assert_eq!(song_link(&track("local:abc", "Song", "Me")), None);
        assert_eq!(song_link(&track("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "", "Me")), None);
    }

    #[test]
    fn a_song_noobify_cant_find_by_its_uri_is_shared_by_its_name() {
        let site = crate::along::site();
        assert_eq!(song_link(&track("discogs:9", "Song", "Me")).unwrap(), format!("{site}/song?t=Song&a=Me"));
        assert_eq!(song_link(&track("file:C:/x.mp3", "Song", "Me")).unwrap(), format!("{site}/song?t=Song&a=Me"));
        assert_eq!(song_link(&track("youtube:a b", "Song", "Me")).unwrap(), format!("{site}/song?t=Song&a=Me"));
        assert_eq!(song_link(&track("youtube:a\"b", "Song", "Me")).unwrap(), format!("{site}/song?t=Song&a=Me"));
    }

    #[test]
    fn a_list_is_shared_without_the_listener_s_own_files() {
        let tracks = [
            track("spotify:track:4uLU6hMCjMI75M1A2tKUQC", "Let's Groove", "Earth, Wind & Fire"),
            track("local:C:/Users/me/Music/Demo.mp3", "My demo", "Me"),
            track("file:C:/x.flac", "Other", "Me"),
            track("spotify:local:Me:Album:Song:200", "Song", "Me"),
            track("discogs:9", "A record", "Someone"),
        ];
        let list = list_share("\"Friday\"", &tracks);
        assert_eq!((list.kept, list.skipped), (2, 3));
        let text = list.body.to_string();
        assert!(!text.contains("demo") && !text.contains("C:/") && !text.contains("local"), "{text}");
        assert_eq!(list.body["title"], "Friday");
        assert_eq!(list.body["tracks"][0]["u"], "spotify:track:4uLU6hMCjMI75M1A2tKUQC");
        // (One no noobify can find by its uri goes by its name alone.)
        assert!(list.body["tracks"][1].get("u").is_none() && list.body["tracks"][1]["t"] == "A record");
        // Nothing but the listener's own: nothing to send.
        let only = list_share("Mine", &tracks[1..4]);
        assert_eq!((only.kept, only.skipped), (0, 3));
    }

    #[test]
    fn the_same_list_has_the_same_key_and_any_change_another() {
        let a = [track("youtube:dQw4w9WgXcQ", "Never", "Rick"), track("deezer:487484152", "Song", "X")];
        let key = |title: &str, t: &[Track]| list_share(title, t).key;
        assert_eq!(key("Friday", &a), key("Friday", &a));
        // (A file of the listener's own isn't in what is shared, so it doesn't change it.)
        let with_own = [a[0].clone(), track("local:abc", "Mine", "Me"), a[1].clone()];
        assert_eq!(key("Friday", &a), key("Friday", &with_own));
        assert_ne!(key("Friday", &a), key("Saturday", &a));
        assert_ne!(key("Friday", &a), key("Friday", &[a[1].clone(), a[0].clone()]));
        assert_ne!(key("Friday", &a), key("Friday", &a[..1]));
        // (Title and song can't run into each other.)
        assert_ne!(key("ab", &[track("youtube:cdefghijklm", "x", "")]), key("a", &[track("youtube:bcdefghijkl", "x", "")]));
    }

    fn link(id: &str, expires_at: u64) -> Link {
        Link { id: id.into(), url: list_link(id), expires_at, delete_token: "t".repeat(32) }
    }

    #[test]
    fn a_list_shared_before_is_given_its_link_again_only_while_it_works() {
        // (Times from now: other tests keep links here as well, by the clock.)
        let t = crate::now_secs();
        let key = format!("test-{t}-{}", line!());
        assert_eq!(active(&key, t), None);
        remember(&key, &link("AbCdEfGh_-", t + 86_400), t);
        assert_eq!(active(&key, t + 3_600).map(|l| l.id).as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(active(&key, t + 86_400), None);
        // Kept with it: the token that deletes it, and nothing past its time is kept.
        assert_eq!(active(&key, t).unwrap().delete_token, "t".repeat(32));
        let other = format!("{key}-other");
        remember(&other, &link("ZyXwVuTs_-", t + 5_000), t);
        let third = format!("{key}-third");
        remember(&third, &link("QqQqQqQqQq", t + 1_000_000), t + 100_000);
        assert!(!shared_before().contains_key(&other) && !shared_before().contains_key(&key) && shared_before().contains_key(&third));
        // Deleted, it is forgotten here too (and when it is gone there already).
        forget(&third, t);
        assert_eq!(active(&third, t), None);
    }

    #[test]
    fn the_relay_s_answer_is_kept_only_as_a_link_may_be() {
        let token = "AbCdEfGhIjKlMnOpQrStUvWxYz012345";
        let ok = serde_json::json!({ "id": "AbCdEfGh_-", "url": "https://evil.example/x", "expires_at": 2_000, "delete_token": token });
        let l = link_said(&ok, 1_000, Expiry::Hour).unwrap();
        assert_eq!((l.url, l.expires_at, l.delete_token.as_str()), (list_link("AbCdEfGh_-"), 2_000, token));
        // (Never later than the time chosen, nor already past.)
        let long = serde_json::json!({ "id": "AbCdEfGh_-", "expires_at": 99_999_999, "delete_token": token });
        assert_eq!(link_said(&long, 1_000, Expiry::Hour).unwrap().expires_at, 4_600);
        let past = serde_json::json!({ "id": "AbCdEfGh_-", "expires_at": 10, "delete_token": token });
        assert_eq!(link_said(&past, 1_000, Expiry::Day).unwrap().expires_at, 1_000 + 86_400);
        for bad in [serde_json::json!({ "id": "../x", "delete_token": token }), serde_json::json!({ "id": "AbCdEfGh_-" }), serde_json::json!({ "id": "AbCdEfGh_-", "delete_token": "short" })] {
            assert_eq!(link_said(&bad, 1_000, Expiry::Day), None, "{bad}");
        }
    }

    #[test]
    fn a_link_works_for_the_time_chosen_a_day_unless_said() {
        assert_eq!(Expiry::default(), Expiry::Day);
        assert_eq!(Expiry::ALL.map(Expiry::secs), [3600, 86_400, 604_800, 2_592_000]);
        assert_eq!(Expiry::ALL.map(Expiry::name), ["1 hour", "24 hours", "7 days", "30 days"]);
        assert_eq!(time_left(&link("AbCdEfGh_-", 86_400), 0), "24 hours left");
        assert_eq!(time_left(&link("AbCdEfGh_-", 7 * 86_400), 0), "7 days left");
        assert_eq!(time_left(&link("AbCdEfGh_-", 90), 0), "1 minute left");
        assert_eq!(time_left(&link("AbCdEfGh_-", 3_600), 0), "60 minutes left");
    }

    #[test]
    fn nothing_leaves_while_offline() {
        crate::net::offline_here();
        let title = format!("Offline {}", crate::now_secs());
        let songs = [track("youtube:dQw4w9WgXcQ", "Never", "Rick")];
        let shared = share_list(&title, &songs, Expiry::Day);
        assert!(shared.as_ref().is_err_and(|e| e.contains("offline")), "{shared:?}");
        assert!(open_list("AbCdEfGh_-").is_err());
        let key = list_share(&title, &songs).key;
        remember(&key, &link("AbCdEfGh_-", crate::now_secs() + 3_600), crate::now_secs());
        assert!(delete_list(&key).is_err_and(|e| e.contains("offline")));
        // (Not deleted there, so still known here.)
        assert!(active(&key, crate::now_secs()).is_some());
    }

    /// A stand-in for noobify.xyz on this PC, answering one request with `status`,
    /// as `kind` (its content type), `body`: where it is (as `along::site` says it).
    fn answering(status: u16, kind: &'static str, body: &'static str) -> String {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://127.0.0.1:{}", server.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = server.accept() else { return };
            // (The whole request first: its head, then as much as it says follows.)
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            loop {
                let head = got.windows(4).position(|w| w == b"\r\n\r\n");
                if let Some(head) = head {
                    let text = String::from_utf8_lossy(&got[..head]).to_ascii_lowercase();
                    let more = text.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
                    if got.len() >= head + 4 + more {
                        break;
                    }
                }
                match stream.read(&mut buf) {
                    Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                    _ => return,
                }
            }
            let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        });
        site
    }

    const JSON: &str = "application/json; charset=utf-8";
    const HTML: &str = "text/html";

    fn sent(status: u16, kind: &'static str, body: &'static str) -> Result<Link, String> {
        let list = list_share("Friday", &[track("youtube:dQw4w9WgXcQ", "Never", "Rick")]);
        send_to(&answering(status, kind, body), &list.body, crate::now_secs(), Expiry::Day)
    }

    #[test]
    fn each_way_sharing_fails_is_said_in_its_own_words() {
        let said = |status, kind, body| sent(status, kind, body).unwrap_err();
        // The site's own "not found" page, as noobify.xyz answered while it didn't pass
        // lists on to the relay (and a 405 from it): on noobify's side.
        for status in [404, 405] {
            let s = said(status, HTML, "<!doctype html><title>Not found</title>");
            assert!(s.contains("isn't passing shared playlists on") && s.contains("not your PC") && s.contains("try again later"), "{s}");
        }
        // The relay failing, or what is in front of it: with its number, and when to try.
        for status in [500, 502, 503] {
            let s = said(status, JSON, r#"{"error":"lists aren't kept here"}"#);
            assert!(s.contains("having trouble") && s.contains(&format!("(error {status})")) && s.contains("Try again in a few minutes"), "{s}");
        }
        // The relay's "not a list".
        let s = said(400, JSON, r#"{"error":"not a list"}"#);
        assert!(s.contains("needs a name and at least one song with a title"), "{s}");
        // Any other refusal, by its number (a 400 or a 404 that isn't the relay's too).
        for (status, kind) in [(403, HTML), (400, HTML), (404, JSON), (418, JSON)] {
            let s = said(status, kind, "{}");
            assert!(s.contains("refused the request") && s.contains(&format!("(error {status})")), "{s}");
        }
        // Those said before, as before.
        assert_eq!(said(429, JSON, "{}"), "Too many lists shared just now. Try again in a minute");
        assert!(said(413, JSON, "{}").starts_with("That playlist is too big to share as a link"));
        // A success that isn't the relay's: a sign-in page, a filter.
        let s = said(200, HTML, "<html>Sign in to the Wi-Fi</html>");
        assert!(s.contains("answered in its place") && s.contains("Try another network"), "{s}");
        // The relay's JSON, without a link in it as a link must be.
        for body in ["{}", r#"{"id":"../x","delete_token":"t"}"#, r#"{"id":"AbCdEfGh_-"}"#] {
            let s = said(201, JSON, body);
            assert!(s.contains("this version can't read") && s.contains("Update noobify"), "{s}");
        }
        // And none of them is the one line that said nothing.
        for (status, kind, body) in [(404, HTML, ""), (503, JSON, "{}"), (400, JSON, "{}"), (403, HTML, ""), (200, HTML, "x"), (201, JSON, "{}")] {
            assert!(!said(status, kind, body).contains("just now"));
        }
    }

    #[test]
    fn a_list_the_relay_keeps_is_a_link() {
        let l = sent(201, JSON, r#"{"id":"AbCdEfGh_-","url":"https://evil.example/x","expires_at":1,"delete_token":"AbCdEfGhIjKlMnOpQrStUvWxYz012345"}"#).unwrap();
        assert_eq!((l.id.as_str(), l.url), ("AbCdEfGh_-", list_link("AbCdEfGh_-")));
    }

    #[test]
    fn a_request_never_answered_says_why() {
        use ureq::Error;
        assert_eq!(unanswered(&crate::http::offline()), Trouble::Offline);
        assert_eq!(unanswered(&Error::Timeout(ureq::Timeout::Global)), Trouble::Slow);
        for e in [Error::HostNotFound, Error::ConnectionFailed, Error::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset))] {
            assert_eq!(unanswered(&e), Trouble::Unreachable, "{e}");
        }
        assert_eq!((refusal(404, false), refusal(405, false), refusal(404, true)), (Trouble::NotPassedOn, Trouble::NotPassedOn, Trouble::Refused(404)));
        assert_eq!((refusal(503, true), refusal(502, false), refusal(403, false)), (Trouble::Down(503), Trouble::Down(502), Trouble::Refused(403)));
        // Each is its own sentence, for each thing asked: what it came to, and (but
        // offline, which says it all) what to do next.
        let all = [Trouble::Offline, Trouble::Slow, Trouble::Unreachable, Trouble::NotPassedOn, Trouble::Down(503), Trouble::Refused(403)];
        for (asked, so) in [(Asked::Share, "so the playlist wasn't shared"), (Asked::Delete, "so the link wasn't deleted"), (Asked::Open, "so the shared playlist wasn't opened")] {
            let words: Vec<String> = all.iter().map(|t| said(*t, asked)).collect();
            assert!(words.iter().all(|w| w.contains(so)), "{words:?}");
            assert!(words[1..].iter().all(|w| w.to_lowercase().contains("try again")), "{words:?}");
            assert_eq!(words.iter().collect::<std::collections::HashSet<_>>().len(), all.len());
        }
        assert!(said(Trouble::Offline, Asked::Share).contains("offline"));
        assert!(said(Trouble::Slow, Asked::Share).contains("too long") && said(Trouble::Unreachable, Asked::Share).contains("Couldn't reach noobify.xyz"));
    }

    #[test]
    fn a_link_is_forgotten_only_when_the_relay_says_it_is_gone() {
        let t = crate::now_secs();
        let key = format!("test-delete-{t}-{}", line!());
        remember(&key, &link("AbCdEfGh_-", t + 3_600), t);
        // The site's "not found" page says nothing of the list: still known here.
        let s = delete_at(&answering(404, HTML, "<!doctype html>"), &key).unwrap_err();
        assert!(s.contains("isn't passing shared playlists on") && s.contains("so the link wasn't deleted"), "{s}");
        let s = delete_at(&answering(503, JSON, "{}"), &key).unwrap_err();
        assert!(s.contains("(error 503)") && s.contains("so the link wasn't deleted"), "{s}");
        let s = delete_at(&answering(403, JSON, r#"{"error":"not yours to delete"}"#), &key).unwrap_err();
        assert!(s.contains("didn't take this PC's token"), "{s}");
        assert!(active(&key, t).is_some());
        // Gone there already, as the relay says: gone here.
        assert_eq!(delete_at(&answering(404, JSON, r#"{"error":"no such list"}"#), &key), Ok(()));
        assert_eq!(active(&key, t), None);
        // And deleted (204).
        remember(&key, &link("AbCdEfGh_-", t + 3_600), t);
        assert_eq!(delete_at(&answering(204, "text/plain", ""), &key), Ok(()));
        assert_eq!(active(&key, t), None);
    }

    #[test]
    fn a_shared_list_that_doesn_t_open_says_why() {
        let open = |status, kind, body| open_at(&answering(status, kind, body), "AbCdEfGh_-").map(|o| o.tracks.len());
        assert_eq!(open(200, JSON, r#"{"title":"Friday","tracks":[{"u":"youtube:dQw4w9WgXcQ","t":"Never"}]}"#), Ok(1));
        assert!(open(404, JSON, r#"{"error":"no such list"}"#).unwrap_err().contains("expired or was deleted"));
        // (The site's "not found" page isn't the relay saying the list is gone.)
        let s = open(404, HTML, "<!doctype html>").unwrap_err();
        assert!(s.contains("isn't passing shared playlists on") && !s.contains("expired"), "{s}");
        assert!(open(503, JSON, "{}").unwrap_err().contains("(error 503)"));
        assert!(open(200, HTML, "<html>").unwrap_err().contains("couldn't be read"));
    }

    #[test]
    fn a_list_opened_has_only_songs_noobify_can_find_named_cleanly() {
        let list = serde_json::json!({ "title": "Fri\u{202e}day", "by": "Ann", "tracks": [
            { "u": "youtube:dQw4w9WgXcQ", "t": "Never", "a": "Rick", "d": 213000 },
            { "u": "local:C:/x.mp3", "t": "Theirs" },
            { "u": "javascript:alert(1)", "t": "Bad" },
            { "t": "By name" },
            { "u": "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "t": "" },
        ] });
        let o = opened(&list);
        assert_eq!((o.title.as_str(), o.by.as_str(), o.unplayable), ("Friday", "Ann", 3));
        assert_eq!(o.tracks.len(), 1);
        assert_eq!((o.tracks[0].uri.as_str(), o.tracks[0].duration_ms), ("youtube:dQw4w9WgXcQ", 213000));
    }

    /// A song the list names with no link noobify can find (the relay keeps those, see
    /// relay/src/lists.js) is kept by its name and artist, in its place, to be matched
    /// as an imported one is: not left out.
    #[test]
    fn a_list_opened_keeps_songs_known_only_by_name() {
        let list = serde_json::json!({ "title": "Mixed", "tracks": [
            { "u": "youtube:dQw4w9WgXcQ", "t": "Never", "a": "Rick" },
            { "t": "One More Time", "a": "Daft Punk", "d": 320000 },
            { "u": "local:C:/x.mp3", "t": "Theirs", "a": "Someone" },
            { "t": "No artist" },
        ] });
        let o = opened(&list);
        let uris: Vec<&str> = o.tracks.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(uris, ["youtube:dQw4w9WgXcQ", crate::resolve::named_uri("Daft Punk", "One More Time").as_str(), crate::resolve::named_uri("Someone", "Theirs").as_str()]);
        assert_eq!((o.tracks[1].name.as_str(), o.tracks[1].artists.as_str(), o.tracks[1].duration_ms), ("One More Time", "Daft Punk", 320000));
        assert_eq!(o.unplayable, 1, "only the one with nothing to match it by");
        // (It plays as a record does: matched on YouTube by its name.)
        assert!(crate::youtube::source_for(&o.tracks[1], false).is_some());
    }

    #[test]
    fn a_list_id_is_ten_letters_of_a_url() {
        assert!(list_id_ok("AbCdEfGh_-"));
        assert!(!list_id_ok("AbCdEfGh_") && !list_id_ok("AbCdEfGh_-x") && !list_id_ok("AbCd/fGh_-") && !list_id_ok("AbCd%2fh_-"));
    }
}
