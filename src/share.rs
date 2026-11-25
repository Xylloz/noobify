//! A song shared from its menu: one link, `<relay>/song?u=<song>&t=<title>&a=<artists>`.
//! The page it opens (relay/, `/song`) plays the song in noobify if a friend has it,
//! or else shows it with the song on Spotify, YouTube, SoundCloud, Deezer and Apple
//! Music (itself where the link says where it is from, a search there by its name
//! elsewhere). Nothing is kept anywhere: the link is all there is of it.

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
}
