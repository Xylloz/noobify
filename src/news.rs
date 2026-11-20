//! What is new in each version, shown once after an update and from Settings. Written
//! for the person using noobify: what they can now do, newest version first.

pub const NEWS: &[(&str, &[&str])] = &[
    (
        "0.3.0",
        &[
            "Your library is your own. Playlists you make are kept on this computer and take songs from anywhere, with or without Spotify.",
            "Nothing you do here changes your Spotify account. Remove a Spotify playlist, take a song out of one, or unlike a song: it only leaves noobify.",
            "One Liked Songs list for every source, in place of the separate Saved list.",
            "Dig has its own button in the top bar.",
            "Removing something can be undone from the message that follows.",
            "Back and forward with the mouse's side buttons or Alt and the arrow keys. Escape leaves Settings, Stats and the big player.",
            "Signing in to Spotify is one button, and it no longer opens a second browser tab.",
        ],
    ),
    ("0.2.1", &["Spotify no longer opens a browser tab to ask for approval when a song plays."]),
    ("0.2.0", &["The Dig page: an endless shuffle through the crates.", "A reworked listening stats page.", "Songs are matched by every credited artist, and the record as it was made is preferred to a cleaned-up one.", "Updates install themselves."]),
];

/// The numbers of a version, to compare two of them.
fn parts(version: &str) -> Vec<u32> {
    version.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

/// What came after the version `seen`, newest first; everything when it is unknown.
pub fn since(seen: &str) -> Vec<&'static (&'static str, &'static [&'static str])> {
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
