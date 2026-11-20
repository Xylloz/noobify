//! What is new in each version, shown once after an update and from Settings. Written
//! for the person using noobify: what they can now do, newest version first.

/// One thing that is new: what it is in a few words, then a sentence about it.
pub type Item = (&'static str, &'static str);

pub const NEWS: &[(&str, &[Item])] = &[
    (
        "0.3.0",
        &[
            ("Your library is your own", "Playlists you make are kept on this computer and take songs from anywhere, with or without Spotify."),
            ("Spotify is never changed", "Remove a Spotify playlist, take a song out of one, or unlike a song: it only leaves noobify."),
            ("One Liked Songs", "Every liked song in one list, whatever it plays from. The separate Saved list is gone."),
            ("Undo", "Removing a song, a playlist or a like can be taken back from the message that follows."),
            ("Artist pages", "A big picture, popular songs, albums, singles and EPs, guest appearances, radio and similar artists."),
            ("Lyrics your way", "Settings chooses how lyrics are highlighted: line by line, or word by word where the words' timing is known."),
            ("The record under its video", "A song's page shows its official music video while the sound stays the record's, uncensored, when the two can be lined up."),
            ("Dig by Discogs", "A new way to dig: records drawn from Discogs by genre, style, country, years and how few people own them."),
            ("Dig in the top bar", "The dig has its own tab beside Home, with its ways in along the top: Dig, Your crates, Right now, By sound and By place."),
            ("New visualisers", "Stage, a club's wall of light, and Aurora, soft waves of light with sparks on the kicks. Classic is as it was."),
            ("Artists you can click", "An artist's name leads to their page wherever it shows, even for a song playing from someone's upload."),
            ("Back and forward", "The mouse's side buttons, or Alt with the arrow keys. Escape leaves Settings, Stats and the big player."),
            ("Simpler Spotify sign-in", "One button, and no second browser tab."),
        ],
    ),
    ("0.2.1", &[("Spotify sign-in fixed", "It no longer opens a browser tab to ask for approval when a song plays.")]),
    (
        "0.2.0",
        &[
            ("Dig", "An endless shuffle through the crates."),
            ("Listening stats", "A reworked stats page."),
            ("Better matches", "Songs are matched by every credited artist, and the record as it was made is preferred to a cleaned-up one."),
            ("Updates", "New versions install themselves."),
        ],
    ),
];

/// The numbers of a version, to compare two of them.
fn parts(version: &str) -> Vec<u32> {
    version.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

/// What came after the version `seen`, newest first; everything when it is unknown.
pub fn since(seen: &str) -> Vec<&'static (&'static str, &'static [Item])> {
    NEWS.iter().filter(|(version, _)| seen.is_empty() || parts(version) > parts(seen)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_came_after_the_version_last_seen_is_news() {
        let versions = |seen: &str| since(seen).iter().map(|n| n.0).collect::<Vec<_>>();
        assert_eq!(versions("0.2.1"), ["0.3.0"]);
        assert_eq!(versions("0.2.0"), ["0.3.0", "0.2.1"]);
        assert!(versions("0.10.0").is_empty());
        assert_eq!(versions("").len(), NEWS.len());
    }
}
