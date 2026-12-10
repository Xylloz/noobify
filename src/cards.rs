//! What can be done with a card (a playlist, an album, an artist, Liked Songs, a
//! crate), in one place, as `songs` has it for a song: each action's words, icon and
//! hint, and the order a card's menu lists them in. Every card's right-click menu,
//! wherever the card is shown (the library, Home, a search, an artist's page, the Dig's
//! crates), and a list page's ⋯ menu, are built from here.

use crate::Kind;
use crate::theme::pal;
use eframe::egui::{self, AtomExt, RichText, Ui, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardAction {
    /// Every song of the list or album, at the end of the queue.
    AddToQueue,
    /// The same, right after the song playing.
    PlayNext,
    /// Songs like the list's (or the artist's), none of a list's own.
    Radio(RadioOf),
    Rename,
    ChangeCover,
    Pin,
    Unpin,
    /// A playlist made here.
    Delete,
    /// One of Spotify's, an album or an artist: out of noobify's library only.
    RemoveFromLibrary,
    /// The same line for an artist, channel or profile followed here only (see
    /// `menu_here`): it stops following them, and nothing of it is Spotify's.
    Unfollow,
}

/// Which radio a card has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RadioOf {
    Playlist,
    Album,
    Artist,
}

use CardAction::*;

impl RadioOf {
    /// A card of `kind`'s radio, if it has one (a radio's own card, or a video's, has not).
    pub fn of(kind: Kind) -> Option<RadioOf> {
        match kind {
            Kind::Album => Some(RadioOf::Album),
            Kind::Artist => Some(RadioOf::Artist),
            Kind::Playlist | Kind::Liked | Kind::YtList => Some(RadioOf::Playlist),
            Kind::Radio | Kind::YtVideo => None,
        }
    }
}

impl CardAction {
    pub fn icon(self) -> &'static str {
        match self {
            AddToQueue => crate::songs::SongAction::AddToQueue.icon(),
            PlayNext => crate::songs::SongAction::PlayNext.icon(),
            Radio(_) => crate::songs::SongAction::Radio.icon(),
            Rename => "\u{f040}",
            ChangeCover => "\u{f03e}",
            Pin | Unpin => "\u{f08d}",
            Delete | RemoveFromLibrary | Unfollow => "\u{f00d}",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            // (A song's own words: the whole of it is queued as a song is.)
            AddToQueue => crate::songs::SongAction::AddToQueue.label(),
            PlayNext => crate::songs::SongAction::PlayNext.label(),
            Radio(RadioOf::Playlist) => "Go to playlist radio",
            Radio(RadioOf::Album) => "Go to album radio",
            Radio(RadioOf::Artist) => "Go to artist radio",
            Rename => "Rename\u{2026}",
            ChangeCover => "Change cover\u{2026}",
            Pin => "Pin",
            Unpin => "Unpin",
            Delete => "Delete playlist",
            RemoveFromLibrary | Unfollow => "Remove from library",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Radio(RadioOf::Playlist) => "Songs like the ones in it, none of its own. It goes on as long as you listen",
            Radio(RadioOf::Album) => "Songs with its sound, by its artist now and then and the artists near them. It goes on as long as you listen",
            Radio(RadioOf::Artist) => "Songs like theirs, with theirs among them",
            Pin => "Keeps it at the top of your library. Pinned ones can be dragged into an order.",
            Unpin => "Takes it off the top of your library.",
            Delete => "Deletes this playlist and what was put in it.",
            RemoveFromLibrary => "Takes it out of noobify only. Nothing changes on Spotify, and it can be brought back from the account menu.",
            Unfollow => "Stops following them. They are followed in noobify only, so nothing changes anywhere else. You can follow them again from their page.",
            AddToQueue => "Adds all of its songs to the end of the queue",
            PlayNext => "Plays all of its songs after this one",
            Rename | ChangeCover => "",
        }
    }
}

/// Where a card is, as far as its menu is concerned.
#[derive(Clone, Copy, Default, Debug)]
pub struct Place {
    /// A playlist made here: it can be renamed, given a cover, and deleted.
    pub own: bool,
    /// In the library's list, pinned or not.
    pub pinned: Option<bool>,
    /// Known to hold no song a radio could start from (see `App::radio_bare`): no
    /// radio is offered, as a song's menu leaves out what doesn't apply.
    pub bare: bool,
    /// A playlist of the library's, whoever made it: one of Spotify's too is given a
    /// name and a cover of noobify's own (Spotify's are as they were).
    pub list: bool,
}

/// Whether a card of `kind` stands for a list of songs that can be queued whole: an
/// album, a playlist, Liked Songs, a crate or a YouTube playlist. (Not an artist, who
/// is not a list; not a radio, which goes on; not a video, which is a song and has a
/// song's menu.)
pub fn queues(kind: Kind) -> bool {
    matches!(kind, Kind::Album | Kind::Playlist | Kind::Liked | Kind::YtList)
}

/// A card's menu, in its one order: the whole of it into the queue (as a song's menu
/// begins), its radio, then what makes it one's own (its name, its cover), then its
/// place in the library.
pub fn menu(kind: Kind, place: &Place) -> Vec<CardAction> {
    let mut out: Vec<CardAction> = if queues(kind) && !place.bare { vec![AddToQueue, PlayNext] } else { Vec::new() };
    out.extend(RadioOf::of(kind).filter(|_| !place.bare).map(Radio));
    if place.own || place.list {
        out.extend([Rename, ChangeCover]);
    }
    if let Some(pinned) = place.pinned {
        out.push(if pinned { Unpin } else { Pin });
        // (A YouTube or SoundCloud playlist comes from the profile in Settings, and
        // goes with it; Liked Songs is always there.)
        if !matches!(kind, Kind::YtList | Kind::Liked) {
            out.push(if place.own { Delete } else { RemoveFromLibrary });
        }
    }
    out
}

/// `menu` for a card of the library's that may be an artist, channel or profile
/// followed here only (`here_only`: not one Spotify lists). Taking that one out is
/// stopping to follow them: the line says so, where it said nothing changes on
/// Spotify and that it comes back from the account menu, neither of which is so.
pub fn menu_here(kind: Kind, place: &Place, here_only: bool) -> Vec<CardAction> {
    menu(kind, place).into_iter().map(|a| if here_only && a == RemoveFromLibrary { Unfollow } else { a }).collect()
}

/// A list page's ⋯ menu: the lines its row in the library has, in the same order and
/// words, from the page. `list`: the page is a playlist of the library's, which is
/// deleted or taken out from here even when it isn't listed to pin; an album's or an
/// artist's page has Save and Follow beside the menu for that, so their line isn't here.
pub fn page_menu(kind: Kind, place: &Place, list: bool) -> Vec<CardAction> {
    let mut out: Vec<CardAction> = menu(kind, place).into_iter().filter(|a| list || !matches!(a, RemoveFromLibrary | Unfollow | Delete)).collect();
    if list && place.pinned.is_none() {
        out.push(if place.own { Delete } else { RemoveFromLibrary });
    }
    out
}

/// A card's lines, drawn: the one picked, its menu closed. Every card's menu and a
/// list page's are drawn by this, whatever each place then does about the pick.
pub fn pick(ui: &mut Ui, lines: &[CardAction]) -> Option<CardAction> {
    let mut picked = None;
    for a in lines {
        if item(ui, *a).clicked() {
            picked = Some(*a);
            ui.close();
        }
    }
    picked
}

/// Whether a line of a card's menu has to ask the internet: its radio.
pub fn needs_net(a: CardAction) -> bool {
    matches!(a, Radio(_))
}

/// One line of a card's menu: its icon, then its words.
pub fn item(ui: &mut Ui, a: CardAction) -> egui::Response {
    // Deleting a playlist of one's own can't be taken back but by its Undo: in the
    // colour that says so.
    let (ink, words) = if a == Delete { (crate::theme::danger(), RichText::new(a.label()).color(crate::theme::danger())) } else { (pal().dim, RichText::new(a.label())) };
    let icon = RichText::new(a.icon()).size(13.0).color(ink).atom_size(vec2(18.0, 14.0));
    // Offline (see `net`), a radio, whose songs have to come from the internet, is
    // shown greyed, saying so: as a song's is (`songs::item`).
    if needs_net(a) && !crate::net::up() {
        return ui.add_enabled(false, egui::Button::new((icon, words))).on_disabled_hover_text(crate::net::NEEDS);
    }
    let resp = ui.add(egui::Button::new((icon, words)));
    if a.hint().is_empty() { resp } else { resp.on_hover_text(a.hint()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cards_menu_is_in_one_order_wherever_it_is() {
        // On Home, a search or an artist's page: its radio.
        assert_eq!(menu(Kind::Album, &Place::default()), [AddToQueue, PlayNext, Radio(RadioOf::Album)]);
        assert_eq!(menu(Kind::Playlist, &Place::default()), [AddToQueue, PlayNext, Radio(RadioOf::Playlist)]);
        assert_eq!(menu(Kind::Artist, &Place::default()), [Radio(RadioOf::Artist)]);
        // A crate, Liked Songs: a playlist's radio.
        assert_eq!(menu(Kind::YtList, &Place::default()), [AddToQueue, PlayNext, Radio(RadioOf::Playlist)]);
        assert_eq!(menu(Kind::Liked, &Place { pinned: Some(false), ..Default::default() }), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Pin]);
        // In the library: one made here, and one of Spotify's.
        assert_eq!(menu(Kind::Playlist, &Place { own: true, pinned: Some(true), bare: false, list: false }), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Rename, ChangeCover, Unpin, Delete]);
        assert_eq!(menu(Kind::Playlist, &Place { own: false, pinned: Some(false), bare: false, list: false }), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Pin, RemoveFromLibrary]);
        assert_eq!(menu(Kind::YtList, &Place { own: false, pinned: Some(false), bare: false, list: false }), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Pin]);
        // A list known to have nothing a radio could start from offers none.
        assert_eq!(menu(Kind::Playlist, &Place { own: true, pinned: Some(false), bare: true, list: false }), [Rename, ChangeCover, Pin, Delete]);
        assert!(menu(Kind::Liked, &Place { bare: true, ..Default::default() }).is_empty());
        // A playlist of Spotify's in the library is renamed and given a cover here too,
        // as its page lets it be; it still only leaves the library.
        assert_eq!(menu(Kind::Playlist, &Place { own: false, pinned: Some(false), bare: false, list: true }), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Rename, ChangeCover, Pin, RemoveFromLibrary]);
        assert_eq!(menu(Kind::Playlist, &Place { own: true, pinned: Some(true), bare: false, list: true }), menu(Kind::Playlist, &Place { own: true, pinned: Some(true), bare: false, list: false }));
        // A video's card and a radio's own have no radio of their own.
        assert!(menu(Kind::YtVideo, &Place::default()).is_empty() && menu(Kind::Radio, &Place::default()).is_empty());
    }

    /// A list of songs is queued whole from its card and its page, by a song's own
    /// two lines and before anything else, as a song's menu begins: an album, a
    /// playlist, Liked Songs, a crate. Not an artist, a radio or a video; and not a
    /// list known to hold nothing.
    #[test]
    fn a_list_s_card_queues_the_whole_of_it() {
        use crate::songs::SongAction as S;
        for kind in [Kind::Album, Kind::Playlist, Kind::Liked, Kind::YtList] {
            assert!(queues(kind));
            for place in [Place::default(), Place { own: true, pinned: Some(true), bare: false, list: true }] {
                assert_eq!(menu(kind, &place)[..2], [AddToQueue, PlayNext]);
                assert_eq!(page_menu(kind, &place, kind == Kind::Playlist)[..2], [AddToQueue, PlayNext]);
                assert_eq!(menu_here(kind, &place, false)[..2], [AddToQueue, PlayNext]);
            }
            let bare = menu(kind, &Place { bare: true, pinned: Some(false), ..Default::default() });
            assert!(!bare.contains(&AddToQueue) && !bare.contains(&PlayNext));
        }
        for kind in [Kind::Artist, Kind::Radio, Kind::YtVideo] {
            assert!(!queues(kind));
            let lines = menu(kind, &Place { pinned: Some(false), ..Default::default() });
            assert!(!lines.contains(&AddToQueue) && !lines.contains(&PlayNext));
        }
        // In a song's words and with its icons, in a song's order.
        assert_eq!((AddToQueue.label(), AddToQueue.icon()), (S::AddToQueue.label(), S::AddToQueue.icon()));
        assert_eq!((PlayNext.label(), PlayNext.icon()), (S::PlayNext.label(), S::PlayNext.icon()));
        assert!(!needs_net(AddToQueue) && !needs_net(PlayNext));
    }

    /// A list page's ⋯ menu is its row's in the library, line for line: a playlist's
    /// (one made here, one of Spotify's), an album's, an artist's and the liked songs'.
    /// Only the page's own way of leaving the library differs for an album and an artist.
    #[test]
    fn a_pages_menu_is_its_library_rows() {
        for (own, pinned) in [(true, true), (true, false), (false, true), (false, false)] {
            let place = Place { own, pinned: Some(pinned), bare: false, list: true };
            assert_eq!(page_menu(Kind::Playlist, &place, true), menu(Kind::Playlist, &place), "own {own} pinned {pinned}");
        }
        // Not listed to pin (opened by a link): renamed, covered and taken out all the same.
        assert_eq!(page_menu(Kind::Playlist, &Place { own: true, pinned: None, bare: false, list: true }, true), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Rename, ChangeCover, Delete]);
        assert_eq!(page_menu(Kind::Playlist, &Place { own: false, pinned: None, bare: true, list: true }, true), [Rename, ChangeCover, RemoveFromLibrary]);
        // An album's and an artist's: their radio and their pin (Save and Follow are beside it).
        let lib = Place { own: false, pinned: Some(false), bare: false, list: false };
        assert_eq!(page_menu(Kind::Album, &lib, false), [AddToQueue, PlayNext, Radio(RadioOf::Album), Pin]);
        assert_eq!(page_menu(Kind::Artist, &Place { bare: true, pinned: Some(true), ..Default::default() }, false), [Unpin]);
        assert_eq!(page_menu(Kind::Liked, &Place::default(), false), [AddToQueue, PlayNext, Radio(RadioOf::Playlist)]);
        assert_eq!(page_menu(Kind::YtList, &lib, false), [AddToQueue, PlayNext, Radio(RadioOf::Playlist), Pin]);
        // No line of a page's menu is written out on the page.
        let views = include_str!("views.rs");
        for words in ["\"Rename playlist\").clicked()", "\"Pin in your library\"", "\"Unpin from your library\"", "\"Remove from your library\"", "ui.button(\"Change cover"] {
            assert!(!views.contains(words), "{words}");
        }
        assert!(views.contains("crate::cards::page_menu(kind, &place, list.is_some())"));
    }

    /// Offline, a card's radio is greyed and says why, as a song's is: it was offered,
    /// and opened a station nothing could be found for. What needs no internet (a pin,
    /// a new name) is as it was.
    #[test]
    fn a_cards_radio_is_greyed_while_offline() {
        let enabled = |a: CardAction| {
            let ctx = egui::Context::default();
            let mut on = None;
            let mut out = ctx.run_ui(Default::default(), |ui| on = Some(item(ui, a).enabled()));
            out.textures_delta.clear();
            on.unwrap()
        };
        for of in [RadioOf::Playlist, RadioOf::Album, RadioOf::Artist] {
            assert!(needs_net(Radio(of)));
            assert!(enabled(Radio(of)));
        }
        // (On this test's thread only.)
        crate::net::offline_here();
        for of in [RadioOf::Playlist, RadioOf::Album, RadioOf::Artist] {
            assert!(!enabled(Radio(of)), "{:?}", Radio(of));
        }
        for a in [AddToQueue, PlayNext, Rename, ChangeCover, Pin, Unpin, Delete, RemoveFromLibrary, Unfollow] {
            assert!(!needs_net(a) && enabled(a), "{a:?}");
        }
    }

    /// Taking an artist followed here only out of the library says what it does: it
    /// made a claim about Spotify, where they never were, and about the account menu,
    /// which has only what was hidden. Spotify's own keep the line they had.
    #[test]
    fn removing_an_artist_followed_here_only_says_nothing_of_spotify() {
        let place = Place { own: false, pinned: Some(false), bare: false, list: false };
        assert_eq!(menu_here(Kind::Artist, &place, true), [Radio(RadioOf::Artist), Pin, Unfollow]);
        assert_eq!(menu_here(Kind::Artist, &place, false), menu(Kind::Artist, &place));
        assert_eq!(menu(Kind::Artist, &place), [Radio(RadioOf::Artist), Pin, RemoveFromLibrary]);
        // The same words and icon on the line; what it says when pointed at differs.
        assert_eq!((Unfollow.label(), Unfollow.icon()), (RemoveFromLibrary.label(), RemoveFromLibrary.icon()));
        assert!(!Unfollow.hint().contains("Spotify") && !Unfollow.hint().contains("account menu"));
        assert!(Unfollow.hint().contains("followed in noobify only"));
        assert!(RemoveFromLibrary.hint().contains("Nothing changes on Spotify"));
        // (Anything else of the library's is as it was, whatever is said of follows.)
        let own = Place { own: true, pinned: Some(true), bare: false, list: false };
        for kind in [Kind::Playlist, Kind::Album, Kind::YtList, Kind::Liked, Kind::Artist] {
            assert_eq!(menu_here(kind, &own, false), menu(kind, &own));
            assert_eq!(menu_here(kind, &Place::default(), true), menu(kind, &Place::default()));
        }
        let views = include_str!("views.rs");
        let code = &views[..views.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("let here_only = kind == Kind::Artist && followed_here_only(crate::library::follows(&c.id), &crate::kinship::pages_of(&c.id), spotify_follows);"));
        assert!(code.contains("if let Some(a) = crate::cards::pick(ui, &crate::cards::menu_here(kind, &place, here_only)) {"));
    }

    /// Card actions are drawn only from here: none of their words is written out
    /// anywhere else, where it could come to read or work differently.
    #[test]
    fn no_card_action_is_drawn_outside_the_registry() {
        let words = ["\"Go to playlist radio\"", "\"Go to album radio\"", "\"Go to artist radio\"", "\"Pin\"", "\"Rename…\"", "\"Remove from library\""];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || name == "cards.rs" {
                continue;
            }
            seen += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for w in &words {
                    assert!(!line.contains(w), "{name}:{}: {w} belongs to `cards`: {line}", n + 1);
                }
            }
        }
        assert!(seen > 20);
    }
}
