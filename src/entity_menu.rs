//! One menu for every thing that has one (a song, an album, an artist, a playlist, a
//! crate), wherever it is shown. `Surface` names the twelve places; `Site` is where a
//! thing is on one of them, which is all its menu may know of the place; `EntityRef` is
//! the thing. What a song's menu holds is `songs::menu`'s and a card's `cards::menu`'s:
//! this is the one way to them, and `context` the one place a right-click menu is
//! attached, so no surface builds a menu of its own or leaves one out.

use crate::Kind;
use crate::api::{Card, Track};
use crate::songs::{Place, SongAction};
#[cfg(test)]
use crate::songs::{Entry, Song};
use eframe::egui;

/// Where a song or a card is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    Home,
    Search,
    Artist,
    Album,
    Playlist,
    Liked,
    /// The Dig and the crates' pages.
    Crates,
    /// The queue and Up next, the party's too, and Recent beside them.
    Queue,
    ForYou,
    NowPlaying,
    /// The player bar, and the mini player.
    MiniPlayer,
    /// Stats, and a party member's.
    Stats,
}

impl Surface {
    #[cfg(test)]
    pub const ALL: [Surface; 12] = [
        Surface::Home,
        Surface::Search,
        Surface::Artist,
        Surface::Album,
        Surface::Playlist,
        Surface::Liked,
        Surface::Crates,
        Surface::Queue,
        Surface::ForYou,
        Surface::NowPlaying,
        Surface::MiniPlayer,
        Surface::Stats,
    ];

    /// The surface a page is, by its label (`Page::label`) and whether it is the liked
    /// songs: what a page's own rows and cards are on.
    pub fn of_page(label: &str, liked: bool, home: bool) -> Surface {
        match label {
            _ if home => Surface::Home,
            _ if liked => Surface::Liked,
            "search" => Surface::Search,
            "artist" | "channel" => Surface::Artist,
            "album" => Surface::Album,
            "dig" | "crates" | "crate" => Surface::Crates,
            // (A radio, a shared list and a link's list are laid out as a playlist is.)
            _ => Surface::Playlist,
        }
    }
}

/// Where a thing is on a surface, as far as its menu is concerned: the surface, and
/// what only some surfaces have (the playlist it can be taken out of, its place in
/// the queue, that it is listed in Recent).
#[derive(Clone, Copy, Debug)]
pub struct Site<'a> {
    pub surface: Surface,
    playlist: Option<&'a str>,
    queued: Option<usize>,
    party: bool,
    recent: bool,
}

impl<'a> Site<'a> {
    pub fn on(surface: Surface) -> Site<'a> {
        Site { surface, playlist: None, queued: None, party: false, recent: false }
    }

    /// A song of the playlist `id`, which it can be taken out of.
    pub fn in_playlist(surface: Surface, id: Option<&'a str>) -> Site<'a> {
        Site { playlist: id, ..Site::on(surface) }
    }

    /// The queue's song at place `at` (`party`: the party's queue, asked of its host).
    pub fn queued(at: usize, party: bool) -> Site<'a> {
        Site { queued: Some(at), party, ..Site::on(Surface::Queue) }
    }

    /// One of Recent's, beside the queue.
    pub fn recent() -> Site<'a> {
        Site { recent: true, ..Site::on(Surface::Queue) }
    }

    /// What `songs::menu` is told of the place. Only the surface that has a thing
    /// says it: a playlist's id means nothing in the queue, nor a queue's place on a page.
    pub fn place(&self) -> Place<'a> {
        let listed = matches!(self.surface, Surface::Playlist | Surface::Liked | Surface::Album | Surface::Search | Surface::Artist | Surface::Crates | Surface::Home);
        let queue = self.surface == Surface::Queue;
        Place { playlist: self.playlist.filter(|_| listed), queued: self.queued.filter(|_| queue), party: self.party && queue, recent: self.recent && queue }
    }
}

/// The thing a menu is of.
#[derive(Clone, Copy)]
pub enum EntityRef<'a> {
    Track(&'a Track),
    /// An album, an artist, a playlist, the liked songs, a crate or a radio, by its card.
    Card(Kind, &'a Card),
}

/// A card of a row of songs (`Kind::YtVideo`: Home's shelves, an artist's Videos and
/// On SoundCloud, a crate's Long sets) as the song it is, when the card says which
/// (see `dig::card_song`), with the card's cover: it has a song's whole menu.
pub fn song_of_card(kind: Kind, c: &Card) -> Option<Track> {
    if kind != Kind::YtVideo {
        return None;
    }
    let t = crate::dig::card_song(c)?;
    // (Where it is from, as its play button says it: see `App::play_card`.)
    let album = match crate::arrange::Place::of(&t.uri) {
        crate::arrange::Place::YouTube => "YouTube",
        crate::arrange::Place::SoundCloud => "SoundCloud",
        _ => "",
    };
    Some(Track { album: album.into(), art: c.art.clone(), art_big: c.art.clone(), explicit: c.explicit, ..t })
}

/// A song's menu at `spot`, in `songs::menu`'s one order.
#[cfg(test)]
pub fn song_entries(spot: &Site, t: &Track, liked: bool) -> Vec<Entry> {
    crate::songs::menu(&Song::of(t, liked), &spot.place())
}

/// The actions of `song_entries`, without the lines between.
#[cfg(test)]
pub fn song_actions(spot: &Site, t: &Track, liked: bool) -> Vec<SongAction> {
    song_entries(spot, t, liked).into_iter().filter_map(|e| if let Entry::Do(a) = e { Some(a) } else { None }).collect()
}

/// Whether a row offers `a` as a button of its own for this song: Not interested only
/// on a song neither liked nor a file of the listener's own, as its menu has it;
/// anything else as the row asks.
pub fn quick_allowed(a: SongAction, liked: bool, local: bool) -> bool {
    a != SongAction::NotInterested || (!liked && !local)
}

/// A right-click menu on `resp`: the one place one is attached. (A thing's own menu
/// goes in through `views::entity_menu`; what isn't a song or a card, a party's
/// member or the window's pin, says its own lines.)
pub fn context(resp: &egui::Response, add: impl FnOnce(&mut egui::Ui)) -> Option<egui::InnerResponse<()>> {
    resp.context_menu(add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spot_says_only_what_its_surface_has() {
        assert!(Site::on(Surface::Home).place().playlist.is_none());
        let p = Site::in_playlist(Surface::Playlist, Some("own:1")).place();
        assert!(p.playlist == Some("own:1") && p.queued.is_none() && !p.recent && !p.party);
        for s in [Surface::Queue, Surface::ForYou, Surface::NowPlaying, Surface::MiniPlayer, Surface::Stats] {
            assert!(Site::in_playlist(s, Some("own:1")).place().playlist.is_none(), "{s:?}");
        }
        let q = Site::queued(3, true).place();
        assert!(q.queued == Some(3) && q.party && !q.recent && q.playlist.is_none());
        assert!(Site::recent().place().recent && Site::recent().place().queued.is_none());
        assert_eq!(Site::queued(0, false).surface, Surface::Queue);
        // Each page's rows are on its own surface.
        assert_eq!(Surface::of_page("playlist", true, false), Surface::Liked);
        assert_eq!(Surface::of_page("", false, true), Surface::Home);
        for (label, s) in [("search", Surface::Search), ("artist", Surface::Artist), ("channel", Surface::Artist), ("album", Surface::Album), ("dig", Surface::Crates), ("crates", Surface::Crates), ("playlist", Surface::Playlist), ("radio", Surface::Playlist), ("youtube", Surface::Playlist)] {
            assert_eq!(Surface::of_page(label, false, false), s, "{label}");
        }
    }

    /// A row's own Not interested is there only where the menu's is: never on a liked
    /// song, nor on a file of the listener's own, whatever the row asks for.
    #[test]
    fn a_row_s_not_interested_is_only_where_the_menu_has_it() {
        use SongAction::*;
        assert!(quick_allowed(NotInterested, false, false));
        assert!(!quick_allowed(NotInterested, true, false) && !quick_allowed(NotInterested, false, true) && !quick_allowed(NotInterested, true, true));
        for a in [RemoveFromQueue, RemoveFromRecent, AddToQueue, PlayNext] {
            assert!(quick_allowed(a, true, true) && quick_allowed(a, false, false));
        }
    }

    /// A row of songs' card is the song it is: a video, a SoundCloud track or a record,
    /// with the card's cover; no other card is a song.
    #[test]
    fn a_song_s_card_is_its_song() {
        let card = |id: &str| Card { id: id.into(), name: "Tape".into(), sub: "YouTube \u{b7} Low Tide".into(), art: Some("https://i.ytimg.com/vi/x/hq.jpg".into()), ..Default::default() };
        let t = song_of_card(Kind::YtVideo, &card("https://www.youtube.com/watch?v=abcdefghijk")).unwrap();
        assert_eq!((t.uri.as_str(), t.name.as_str(), t.artists.as_str(), t.album.as_str()), ("youtube:abcdefghijk", "Tape", "Low Tide", "YouTube"));
        assert!(t.art.is_some() && t.art == t.art_big);
        let s = song_of_card(Kind::YtVideo, &card("https://api.soundcloud.com/tracks/12345")).unwrap();
        assert_eq!((s.uri.as_str(), s.album.as_str()), ("soundcloud:12345", "SoundCloud"));
        assert_eq!(song_of_card(Kind::YtVideo, &card("deezer:3135556")).unwrap().uri, "deezer:3135556");
        assert!(song_of_card(Kind::YtVideo, &card("https://www.youtube.com/playlist?list=PLx")).is_none());
        assert!(song_of_card(Kind::Album, &card("https://www.youtube.com/watch?v=abcdefghijk")).is_none());
    }
}
