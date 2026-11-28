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
        let _ = crate::config::save(shared_file(), json);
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

/// Deletes the list of this `key` shared from this PC, at once: the relay forgets it
/// (asked with its delete token), and so does this PC. Blocks: call from a worker thread.
pub fn delete_list(key: &str) -> Result<(), String> {
    let now = crate::now_secs();
    let Some(link) = active(key, now) else {
        forget(key, now);
        return Ok(());
    };
    let url = format!("{}/api/lists/{}", crate::along::site(), link.id);
    match crate::http::delete(&url).header("X-Noobify-Delete", &link.delete_token).call() {
        // (Already gone there: gone.)
        Ok(_) | Err(ureq::Error::StatusCode(404)) => {
            forget(key, now);
            Ok(())
        }
        Err(ureq::Error::StatusCode(403)) => Err("The relay didn't take this PC's token for that link, so it wasn't deleted".to_owned()),
        Err(e) if e.to_string().contains(crate::net::OFFLINE) => Err("noobify is offline, so the link couldn't be deleted".to_owned()),
        Err(_) => Err("The link couldn't be deleted just now".to_owned()),
    }
}

fn send(body: &serde_json::Value, now: u64, expiry: Expiry) -> Result<Link, String> {
    let url = format!("{}/api/lists", crate::along::site());
    let mut answer = crate::http::post(&url).send_json(body).map_err(|e| match e {
        ureq::Error::StatusCode(429) => "Too many lists shared just now. Try again in a minute".to_owned(),
        ureq::Error::StatusCode(413) => "That playlist is too big to share as a link".to_owned(),
        e if e.to_string().contains(crate::net::OFFLINE) => "noobify is offline, so the playlist couldn't be shared".to_owned(),
        _ => "The playlist couldn't be shared just now".to_owned(),
    })?;
    let said: serde_json::Value = answer.body_mut().read_json().map_err(|_| "The playlist couldn't be shared just now".to_owned())?;
    link_said(&said, now, expiry).ok_or_else(|| "The playlist couldn't be shared just now".to_owned())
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
    if !list_id_ok(id) {
        return Err("That isn't a playlist link".into());
    }
    let url = format!("{}/api/lists/{id}", crate::along::site());
    let mut answer = crate::http::get(&url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => "This shared playlist isn't there any more: its link expired or was deleted".to_owned(),
        e if e.to_string().contains(crate::net::OFFLINE) => "noobify is offline, so the shared playlist couldn't be opened".to_owned(),
        _ => "The shared playlist couldn't be opened just now".to_owned(),
    })?;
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
        if !crate::link::linkable(uri) {
            unplayable += 1;
            continue;
        }
        let art = uri.strip_prefix("youtube:").map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        tracks.push(Track { uri: uri.to_owned(), name, artists: text(&t["a"]), duration_ms: t["d"].as_u64().filter(|d| *d < 86_400_000).unwrap_or(0) as _, art, ..Default::default() });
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

    #[test]
    fn a_list_id_is_ten_letters_of_a_url() {
        assert!(list_id_ok("AbCdEfGh_-"));
        assert!(!list_id_ok("AbCdEfGh_") && !list_id_ok("AbCdEfGh_-x") && !list_id_ok("AbCd/fGh_-") && !list_id_ok("AbCd%2fh_-"));
    }
}
