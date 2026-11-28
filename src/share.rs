//! A song shared from its menu: one link, `<relay>/song?u=<song>&t=<title>&a=<artists>`.
//! The page it opens (relay/, `/song`) plays the song in noobify if a friend has it,
//! or else shows it with the song on Spotify, YouTube, SoundCloud, Deezer and Apple
//! Music (itself where the link says where it is from, a search there by its name
//! elsewhere). Nothing is kept anywhere: the link is all there is of it.
//!
//! A list shared from its page's Share button: its title and its songs (where each
//! plays from, its title, artists and length) are kept by the relay for a year at a
//! random, unlisted link, `<relay>/l/<id>` (relay/src/lists.js). Only what the button
//! was clicked for leaves the PC, and never one of the listener's own files: those are
//! left out of the list before it is sent. Shared again unchanged, the same link is
//! given again (see `reused`), so nothing is kept twice.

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
/// How long a shared list's link is given again: a little less than the year the relay
/// keeps it.
const REUSED_FOR: u64 = 350 * 86_400;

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

/// Where the links of lists shared before are kept, by their `ListShare::key`: (the
/// list's id at the relay, when it was shared).
fn shared_file() -> std::path::PathBuf {
    crate::config::dir().join("shared-lists.json")
}

fn shared_before() -> std::collections::HashMap<String, (String, u64)> {
    std::fs::read(shared_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The id a list of this `key` was shared at before, while the relay still keeps it.
fn reused(key: &str, now: u64) -> Option<String> {
    shared_before().get(key).filter(|(_, at)| now < at + REUSED_FOR).map(|(id, _)| id.clone())
}

fn remember(key: &str, id: &str, now: u64) {
    let mut all = shared_before();
    all.retain(|_, (_, at)| now < *at + REUSED_FOR);
    all.insert(key.to_owned(), (id.to_owned(), now));
    if let Ok(json) = serde_json::to_vec(&all) {
        let _ = crate::config::save(shared_file(), json);
    }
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
    Link(String, usize),
    /// Nothing in it but the listener's own files: nothing was sent.
    OnlyOwn,
    /// No songs at all.
    Empty,
}

/// Shares `tracks` under `title`: the link given before for the same list, or a new
/// one from the relay. Blocks: call from a worker thread. Goes through the one web
/// client (see `http`), so it is refused while working offline and in sealed runs.
pub fn share_list(title: &str, tracks: &[Track]) -> Result<Shared, String> {
    let list = list_share(title, tracks);
    if list.kept == 0 {
        return Ok(if list.skipped > 0 { Shared::OnlyOwn } else { Shared::Empty });
    }
    let now = crate::now_secs();
    if let Some(id) = reused(&list.key, now) {
        return Ok(Shared::Link(list_link(&id), list.skipped));
    }
    let id = send(&list.body)?;
    remember(&list.key, &id, now);
    Ok(Shared::Link(list_link(&id), list.skipped))
}

fn send(body: &serde_json::Value) -> Result<String, String> {
    let url = format!("{}/api/lists", crate::along::site());
    let mut answer = crate::http::post(&url).send_json(body).map_err(|e| match e {
        ureq::Error::StatusCode(429) => "Too many lists shared just now. Try again in a minute".to_owned(),
        ureq::Error::StatusCode(413) => "That playlist is too big to share as a link".to_owned(),
        e if e.to_string().contains(crate::net::OFFLINE) => "noobify is offline, so the playlist couldn't be shared".to_owned(),
        _ => "The playlist couldn't be shared just now".to_owned(),
    })?;
    let said: serde_json::Value = answer.body_mut().read_json().map_err(|_| "The playlist couldn't be shared just now".to_owned())?;
    said["id"].as_str().filter(|id| list_id_ok(id)).map(str::to_owned).ok_or_else(|| "The playlist couldn't be shared just now".to_owned())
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
        ureq::Error::StatusCode(404) => "This shared playlist isn't there any more: links last a year".to_owned(),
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

    #[test]
    fn a_list_shared_before_is_given_its_link_again_until_the_relay_forgets_it() {
        let key = format!("test-{}", crate::now_secs());
        assert_eq!(reused(&key, 1_000), None);
        remember(&key, "AbCdEfGh_-", 1_000);
        assert_eq!(reused(&key, 1_000 + 86_400).as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(reused(&key, 1_000 + REUSED_FOR), None);
    }

    #[test]
    fn nothing_leaves_while_offline() {
        crate::net::offline_here();
        let shared = share_list(&format!("Offline {}", crate::now_secs()), &[track("youtube:dQw4w9WgXcQ", "Never", "Rick")]);
        assert!(shared.as_ref().is_err_and(|e| e.contains("offline")), "{shared:?}");
        assert!(open_list("AbCdEfGh_-").is_err());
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
