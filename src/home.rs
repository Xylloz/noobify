//! Home's own rows, made from what is on this PC alone (no service is asked): the
//! quick-access grid at the top, "Jump back in" without what the grid already shows,
//! "Local & imported", and which list "On repeat" shows. Pure, so the tests hold them
//! to it; `main` reads the history, the library and the log and hands them in.

use crate::Kind;
use crate::api::{Card, Track};

/// How many tiles the quick-access grid holds (2 by 3, or 3 by 2).
pub const GRID: usize = 6;

/// Whether two of Home's tiles open the same thing: the same list (its kind and id, as
/// `jump::Source` tells lists apart), Liked Songs however it was reached, or the same song.
pub fn same(a: &(Kind, Card), b: &(Kind, Card)) -> bool {
    (a.0 == Kind::Liked && b.0 == Kind::Liked) || (a.0 == b.0 && a.1.id == b.1.id)
}

/// A song in "Jump back in" (`jump::Entry::Song`), not a list.
fn song(t: &(Kind, Card)) -> bool {
    t.0 == Kind::YtVideo
}

/// The quick-access grid: Liked Songs first, then the lists played from lately, newest
/// first (`recent`: "Jump back in" as `jump::back` gives it; its songs are left to it),
/// then the listener's playlists, then their music folders' playlists, each once and
/// `GRID` in all. Nothing here waits on a service, so the grid shows at once, offline too.
pub fn grid(liked: Card, recent: &[(Kind, Card)], playlists: &[Card], folder_lists: &[Card]) -> Vec<(Kind, Card)> {
    let mut out: Vec<(Kind, Card)> = vec![(Kind::Liked, liked)];
    let lists = recent.iter().filter(|t| !song(t)).cloned();
    let own = playlists.iter().filter(|p| !folder_lists.iter().any(|f| f.id == p.id)).map(|p| (Kind::Playlist, p.clone()));
    let folders = folder_lists.iter().map(|p| (Kind::Playlist, p.clone()));
    for t in lists.chain(own).chain(folders) {
        if out.len() >= GRID {
            break;
        }
        if !out.iter().any(|o| same(o, &t)) {
            out.push(t);
        }
    }
    out
}

/// "Jump back in" without anything the grid shows already.
pub fn jump_back_in(row: Vec<(Kind, Card)>, grid: &[(Kind, Card)]) -> Vec<(Kind, Card)> {
    row.into_iter().filter(|t| !grid.iter().any(|g| same(g, t))).collect()
}

/// "Local & imported": the listener's music folders' playlists, then the playlists
/// brought in by importing (Apple Music, a CSV, an M3U), each once. Empty for someone
/// with neither, and then the row isn't shown.
pub fn local_and_imported(lists: &[Card], is_folder: impl Fn(&str) -> bool, imported: &[String]) -> Vec<Card> {
    let folders = lists.iter().filter(|c| is_folder(&c.id));
    let brought = lists.iter().filter(|c| !is_folder(&c.id) && imported.contains(&c.id));
    folders.chain(brought).cloned().collect()
}

/// Where the songs "On repeat" shows are from, said under the row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RepeatFrom {
    Spotify,
    Here,
}

impl RepeatFrom {
    pub fn said(self) -> &'static str {
        match self {
            RepeatFrom::Spotify => "From Spotify",
            RepeatFrom::Here => "From your noobify history",
        }
    }
}

/// Which list "On repeat" shows: Spotify's for the stretch when signed in and it gave
/// some (`spotify`: None when not signed in), else the one from this PC's log (`here`),
/// at once, whatever went wrong with Spotify's. Never the two mixed, so nothing counts twice.
pub fn on_repeat(spotify: Option<Result<Vec<Track>, String>>, here: Vec<Track>) -> (RepeatFrom, Vec<Track>) {
    match spotify {
        Some(Ok(songs)) if !songs.is_empty() => (RepeatFrom::Spotify, songs),
        _ => (RepeatFrom::Here, here),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str) -> Card {
        Card { id: id.into(), name: id.into(), ..Default::default() }
    }

    fn liked() -> Card {
        Card { id: "liked".into(), name: "Liked Songs".into(), ..Default::default() }
    }

    fn ids(tiles: &[(Kind, Card)]) -> Vec<String> {
        tiles.iter().map(|t| t.1.id.clone()).collect()
    }

    /// Liked Songs first, then the lists played lately (not their songs), six tiles in
    /// all, none twice: a playlist played lately isn't padded in a second time, and
    /// Liked Songs reached from the history is the one tile.
    #[test]
    fn home_grid_has_liked_first_and_six_distinct_tiles() {
        let recent = vec![
            (Kind::Album, card("album-1")),
            (Kind::YtVideo, card("youtube:song")),
            (Kind::Playlist, card("own:1")),
            (Kind::Liked, Card { id: "liked-songs".into(), ..card("x") }),
            (Kind::Album, card("album-1")),
            (Kind::Radio, card("radio-1")),
            (Kind::Artist, card("artist-1")),
            (Kind::Album, card("album-2")),
            (Kind::Album, card("album-3")),
        ];
        let playlists = vec![card("own:1"), card("own:2")];
        let g = grid(liked(), &recent, &playlists, &[]);
        assert_eq!(g.len(), GRID);
        assert!(g[0].0 == Kind::Liked);
        assert_eq!(ids(&g), ["liked", "album-1", "own:1", "radio-1", "artist-1", "album-2"]);
        for (i, a) in g.iter().enumerate() {
            assert!(!g[i + 1..].iter().any(|b| same(a, b)), "{} twice", a.1.id);
        }
    }

    /// Nothing the grid shows is in "Jump back in" again; its songs and the lists the grid
    /// had no room for stay, in their order.
    #[test]
    fn jump_back_in_excludes_every_grid_entry() {
        let row = vec![
            (Kind::Album, card("album-1")),
            (Kind::YtVideo, card("youtube:song")),
            (Kind::Playlist, card("own:1")),
            (Kind::Liked, card("liked-from-history")),
            (Kind::Album, card("album-2")),
            (Kind::Album, card("album-3")),
            (Kind::Album, card("album-4")),
            (Kind::Album, card("album-5")),
            // (An album and a playlist that share an id are two things.)
            (Kind::Playlist, card("album-1")),
        ];
        let g = grid(liked(), &row, &[], &[]);
        let jump = jump_back_in(row, &g);
        assert_eq!(ids(&jump), ["youtube:song", "album-5", "album-1"]);
        assert!(jump.iter().all(|j| !g.iter().any(|t| same(t, j))));
        // Nothing played yet: nothing to jump back in to.
        assert!(jump_back_in(Vec::new(), &g).is_empty());
    }

    /// A new listener, or one without Spotify: short history is padded with their own
    /// playlists, then their music folders' playlists; with nothing at all, Liked Songs.
    #[test]
    fn home_grid_pads_with_playlists_then_folders_when_history_is_short() {
        let recent = vec![(Kind::Album, card("album-1")), (Kind::YtVideo, card("youtube:a"))];
        let playlists = vec![card("own:folder"), card("own:1"), card("37i9spotify")];
        let folders = vec![card("own:folder")];
        let g = grid(liked(), &recent, &playlists, &folders);
        assert_eq!(ids(&g), ["liked", "album-1", "own:1", "37i9spotify", "own:folder"]);
        assert_eq!(ids(&grid(liked(), &[], &[], &[])), ["liked"]);
        let many: Vec<Card> = (0..10).map(|i| card(&format!("own:{i}"))).collect();
        assert_eq!(grid(liked(), &[], &many, &[]).len(), GRID);
    }

    /// "Local & imported": the folders' playlists, then the imported ones, and nothing
    /// for a listener with neither (so the row isn't shown).
    #[test]
    fn local_and_imported_shows_only_folders_and_imports() {
        let lists = vec![card("own:import"), card("own:hand"), card("own:folder"), card("37i9spotify")];
        let got = local_and_imported(&lists, |id| id == "own:folder", &["own:import".to_owned(), "own:gone".to_owned()]);
        assert_eq!(got.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["own:folder", "own:import"]);
        assert!(local_and_imported(&lists, |_| false, &[]).is_empty());
    }

    /// "On repeat" shows Spotify's list only when signed in and it gave one; an error, a
    /// limit, an empty answer or no account at all shows this PC's at once.
    #[test]
    fn on_repeat_uses_local_when_spotify_errors_or_is_absent() {
        let song = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let here = vec![song("youtube:aaaaaaaaaaa")];
        let (from, got) = on_repeat(Some(Ok(vec![song("spotify:track:1")])), here.clone());
        assert_eq!((from, got[0].uri.as_str()), (RepeatFrom::Spotify, "spotify:track:1"));
        for spotify in [None, Some(Err("429".to_owned())), Some(Err("offline".to_owned())), Some(Ok(Vec::new()))] {
            let (from, got) = on_repeat(spotify, here.clone());
            assert_eq!(from, RepeatFrom::Here);
            assert_eq!(got.len(), 1);
        }
        assert_eq!(RepeatFrom::Here.said(), "From your noobify history");
    }

    /// Home's new rows ask YouTube nothing: no lookups and no player checks, for a
    /// returning listener's history and log as for an empty one (the hour's checks stay
    /// as they were; see `dig`'s counts for Home's own YouTube rows).
    #[test]
    fn home_layout_adds_no_player_checks() {
        use crate::stats::{Play, Window, top_tracks_in};
        let _lock = crate::limits::tests::lock();
        let tag = crate::limits::Tag { run: 0x5eed_0000 + std::process::id() as u64, ..Default::default() };
        crate::limits::with_tag(tag, || {
            let before = (crate::youtube::checks_used(), crate::limits::wanted("YouTube"));
            for returning in [false, true] {
                let n = if returning { 300 } else { 0 };
                let plays: Vec<Play> = (0..n).map(|i| Play { at: 1_000_000 + i * 3600, ms: 200_000, dur: 200_000, uri: format!("youtube:{i:011}"), name: format!("Song {}", i % 40), artist: format!("Artist {}", i % 7), ..Default::default() }).collect();
                let recent: Vec<(Kind, Card)> = (0..n.min(20)).map(|i| (if i % 3 == 0 { Kind::YtVideo } else { Kind::Album }, card(&format!("id-{i}")))).collect();
                let g = grid(liked(), &recent, &[card("own:1")], &[card("own:2")]);
                let _ = jump_back_in(recent.clone(), &g);
                let _ = local_and_imported(&[card("own:2")], |id| id == "own:2", &[]);
                for w in Window::ALL {
                    let here: Vec<Track> = top_tracks_in(&plays, 1_000_000 + n * 3600, w, 50).into_iter().map(|t| t.0).collect();
                    let _ = on_repeat(None, here);
                }
            }
            let after = (crate::youtube::checks_used(), crate::limits::wanted("YouTube"));
            assert_eq!(before, after, "Home's own rows asked YouTube something");
        });
    }
}
