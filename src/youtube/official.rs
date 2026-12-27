//! The artist's own uploads of a song before the catalogue's copy of it.
//!
//! YouTube makes a video of every record labels deliver ("Provided to YouTube by …", on
//! an "Artist - Topic" channel). Some of those are the cleaned-up record, and nothing
//! says so: a record made clean is only missing the explicit mark, as is every record
//! with nothing to clean. What the artist put up themselves ("Official Audio", a
//! visualizer, the video when it is as long as the record) is the song as it was made,
//! or says it isn't. So that comes first, and the catalogue's when there is none. With
//! music videos off (Settings) the video's turn is after the catalogue's: its sound can
//! have a scene or a mix of its own, and nobody is watching.
//!
//! In a search the catalogue's copy often stands on the artist's own channel (YouTube
//! folds the "- Topic" one into it, and its name is cut to the artist's), so the channel
//! doesn't tell the two apart. The title does: the catalogue's is the song's name alone.

use super::{Mark, bracket_groups, channel_artist_names, title_norm, times_said};

/// What the artist's own upload of a song is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Own {
    /// A music video, or one that doesn't say what it is.
    Video,
    /// The record with a still, a visualizer or its words over it.
    Still,
}

/// Words that say an upload is about the song, or a part of it.
const NOT_WHOLE: [&str; 9] = ["trailer", "teaser", "snippet", "preview", "behind the scenes", "making of", "short film", "performance", "commentary"];

/// Whether the channel `by` is named for the song's artist, or one of them. An artist's
/// own name may have a comma in it ("Tyler, The Creator"): every run of names is tried.
pub(super) fn is_channel_of(artist: &str, by: &str) -> bool {
    let key = crate::search::name_key;
    let channels = channel_artist_names(by);
    let parts: Vec<&str> = artist.split(',').collect();
    (0..parts.len()).any(|from| {
        (from..parts.len()).any(|to| {
            let name = parts[from..=to].join(",");
            let name = name.trim();
            // (A name that is all signs has to be the very name: "¥$" is no "S".)
            !name.is_empty() && channels.iter().any(|c| name.eq_ignore_ascii_case(c) || key(name).chars().count() > 1 && key(name) == key(c))
        })
    })
}

/// What the upload `name` on the channel `by` is, if it is the artist's own of the song
/// "artist - title" and not the catalogue's copy. (That it is the song, and no other
/// take of it, is `fit_detail`'s to say.) `kind`: what YouTube has said it is.
pub(super) fn own(artist: &str, title: &str, name: &str, by: &str, kind: Option<crate::video::Kind>) -> Option<Own> {
    use crate::video::Kind;
    let says = |word: &str| times_said(name, word) > times_said(title, word);
    if kind == Some(Kind::Record) || by.trim().ends_with(" - Topic") || !is_channel_of(artist, by) || NOT_WHOLE.iter().any(|w| says(w)) || !same_take(title, name) {
        return None;
    }
    if ["audio", "visualizer", "visualiser", "lyric", "lyrics"].iter().any(|w| says(w)) {
        return Some(Own::Still);
    }
    let base = super::split_edition(title).0;
    let bare = title_norm(name) == title_norm(base) && !["video", "mv", "official"].iter().any(|w| says(w));
    (!bare || kind == Some(Kind::Video)).then_some(Own::Video)
}

/// Whether what the wanted title says of the take or the edition ("(Kilo Remix)",
/// "- Remastered 2011") is said by the upload too. (The rest of a title is compared
/// without its brackets, so "Glass (Official Audio)" looks like "Glass (Kilo Remix)".)
fn same_take(title: &str, name: &str) -> bool {
    let words = |s: &str| -> Vec<String> { crate::fold::fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect() };
    let there = words(name);
    let guests = |s: &str| ["feat", "ft", "featuring", "with"].iter().any(|w| words(s).first().is_some_and(|first| first == w));
    let mut said: Vec<&str> = bracket_groups(title).into_iter().filter(|s| !guests(s)).collect();
    said.extend([" - ", " – ", " — "].iter().filter_map(|dash| title.split_once(dash)).map(|(_, tail)| tail));
    said.iter().flat_map(|s| words(s)).all(|w| there.contains(&w))
}

/// Whether the upload `name` on the channel `by` is the catalogue's copy of the song
/// "artist - title": its name alone (an edition aside), on the artist's channel or
/// their "- Topic" one. Anybody else's upload is not, whatever it is called.
fn catalogues(artist: &str, title: &str, name: &str, by: &str, kind: Option<crate::video::Kind>) -> bool {
    let bare = |s: &str| title_norm(super::split_edition(s).0);
    kind != Some(crate::video::Kind::Video) && is_channel_of(artist, by) && bare(name) == bare(title) && same_take(title, name) && !NOT_WHOLE.iter().any(|w| times_said(name, w) > times_said(title, w))
}

/// Where an upload stands among those of the song "artist - title", the higher the
/// sooner taken: the artist's own still, then their video, then any other. With music
/// `videos` off the catalogue's copy goes between the two, and anybody else's stays last.
pub(super) fn place(artist: &str, title: &str, name: &str, by: &str, kind: Option<crate::video::Kind>, videos: bool) -> u8 {
    match own(artist, title, name, by, kind) {
        Some(Own::Still) => 3,
        Some(Own::Video) => 1,
        None if !videos && catalogues(artist, title, name, by, kind) => 2,
        None => 0,
    }
}

/// How far the artist's own upload is put ahead of what `fit_detail` makes of it: past
/// any of the catalogue's, a still before a video, as long as it is as long as the
/// record (`off` seconds from it; `secs` 0: not known). A video cut longer (a scene
/// before the song, a film) stays where it was. `explicit`: the explicit record is there.
pub(super) fn ahead(own: Own, secs: u32, off: f64, mark: Mark, explicit: bool) -> f32 {
    match own {
        Own::Still if secs == 0 || off <= 3.0 => 0.70,
        // (Not past the explicit record of a song known to be: that one is sure.)
        Own::Still if off <= 10.0 => 0.45,
        Own::Video if secs > 0 && off <= 3.0 => 0.55,
        // The song is explicit and no record there says it is: the one there is likely
        // the cleaned-up one, and a few seconds more of the video the lesser harm.
        Own::Video if secs > 0 && off <= 10.0 && mark == Mark::Explicit && !explicit => 0.40,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::Kind;

    #[test]
    fn the_artists_own_uploads_are_told_from_the_catalogues() {
        let glass = |name: &str, by: &str| own("Nova Kade", "Glass", name, by, None);
        for still in ["Nova Kade - Glass (Official Audio)", "Glass (Audio)", "Nova Kade - Glass [Official Visualizer]", "Glass (Lyric Video)"] {
            assert_eq!(glass(still, "Nova Kade"), Some(Own::Still), "{still}");
        }
        for video in ["Nova Kade - Glass (Official Music Video)", "Nova Kade - Glass", "Glass (Official Video)"] {
            assert_eq!(glass(video, "NovaKadeVEVO"), Some(Own::Video), "{video}");
        }
        // The catalogue's: the name alone, whatever channel it is shown on.
        assert_eq!(glass("Glass", "Nova Kade"), None);
        assert_eq!(glass("Glass (feat. Mia Rowe)", "Nova Kade"), None);
        assert_eq!(glass("Glass", "Nova Kade - Topic"), None);
        // Unless YouTube says which it is.
        assert_eq!(own("Nova Kade", "Glass", "Glass", "Nova Kade", Some(Kind::Video)), Some(Own::Video));
        assert_eq!(own("Nova Kade", "Glass", "Nova Kade - Glass (Audio)", "Nova Kade", Some(Kind::Record)), None);
        // Somebody else's, and what isn't the song.
        assert_eq!(glass("Nova Kade - Glass (Official Audio)", "Nova Kade Fans"), None);
        assert_eq!(glass("Nova Kade - Glass (Official Trailer)", "Nova Kade"), None);
        // A word of the song's own name says nothing of the upload.
        assert_eq!(own("Nova Kade", "Audio", "Audio", "Nova Kade", None), None);
    }

    #[test]
    fn an_upload_has_to_say_the_take_that_is_wanted() {
        let of = |title: &str, name: &str| own("Nova Kade", title, name, "Nova Kade", None);
        assert_eq!(of("Glass (Kilo Remix)", "Nova Kade - Glass (Official Audio)"), None);
        assert_eq!(of("Glass (Kilo Remix)", "Nova Kade - Glass (Kilo Remix) [Official Audio]"), Some(Own::Still));
        assert_eq!(of("Glass - Remastered 2011", "Nova Kade - Glass (Official Video)"), None);
        assert_eq!(of("Glass (feat. Mia Rowe)", "Nova Kade - Glass (Official Audio)"), Some(Own::Still));
    }

    #[test]
    fn a_channel_is_the_artists_with_a_comma_in_the_name_or_without() {
        for (artist, by) in [("Tyler, The Creator", "Tyler, The Creator"), ("Kali Uchis, Tyler, The Creator", "Tyler, The Creator"), ("A$AP Rocky", "ASAPROCKYVEVO"), ("Future, Metro Boomin", "Metro Boomin")] {
            assert!(is_channel_of(artist, by), "{artist}: {by}");
        }
        for (artist, by) in [("Ren", "Karen"), ("Nova Kade", "Nova Kade Fans"), ("¥$", "S")] {
            assert!(!is_channel_of(artist, by), "{artist}: {by}");
        }
    }
}
