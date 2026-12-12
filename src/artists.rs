//! An artist's page put together from what this PC already holds, for when nobody of
//! their name can be looked up (offline, or an artist no catalogue has): their songs
//! among the listener's own files, the songs liked here (a Discogs record's, an
//! upload's by whoever put it up), each found by the way the artist is known (see
//! `ArtistRef`). Nothing here asks the internet anything.

use crate::api::Track;
use crate::{ArtistRef, Nav, Page};

/// What is shown of an artist from this PC alone.
pub(crate) struct ArtistViewModel {
    pub name: String,
    pub art: Option<String>,
    /// Their songs here, each once, in the order they were found.
    pub tracks: Vec<Track>,
}

/// A name for comparing, and a channel's as its artist's ("DrakeVEVO" is Drake).
fn plain(name: &str) -> String {
    crate::lyrics::norm(crate::search::channel_name(name))
}

/// Every name a song credits: each on its credit line as written, as a whole and cut
/// at each comma (see `catalog::credited`), the artists it links to, and whoever put
/// it up.
fn names_of(t: &Track) -> Vec<String> {
    let mut out: Vec<String> = crate::catalog::credited(&t.artists);
    out.extend(t.artists.split(", ").map(str::to_owned));
    out.extend(t.credits.iter().map(|(name, _)| name.clone()));
    out.push(t.uploader.clone());
    out.iter().map(|n| plain(n)).filter(|n| !n.is_empty()).collect()
}

/// Whether `t` is a song of the artist `r` is.
fn theirs(r: &ArtistRef, t: &Track) -> bool {
    let c = r.card();
    let named = || {
        let want = plain(&c.name);
        !want.is_empty() && names_of(t).contains(&want)
    };
    match r {
        // Whoever put it up: by where they are, or the upload the page was opened from;
        // else an upload under their name.
        ArtistRef::Channel(_) => (!c.id.is_empty() && (t.channel == c.id || t.uri == c.id)) || ((crate::youtube::is_video(&t.uri) || crate::youtube::is_sound(&t.uri)) && named()),
        ArtistRef::Spotify(_) | ArtistRef::Catalogue(_) => t.artist_id == c.id || t.credits.iter().any(|(_, id)| *id == c.id) || named(),
        ArtistRef::Discogs(_) | ArtistRef::Local(_) | ArtistRef::ByName(_) => named(),
    }
}

impl ArtistViewModel {
    /// The artist `r` as `pool` (the songs this PC holds, see `pool`) has them.
    pub fn of(r: &ArtistRef, pool: &[Track]) -> ArtistViewModel {
        let mut seen = std::collections::HashSet::new();
        let tracks: Vec<Track> = pool.iter().filter(|t| theirs(r, t) && seen.insert(t.uri.clone())).cloned().collect();
        let art = r.card().art.clone().or_else(|| tracks.iter().find_map(|t| t.art_big.clone().or(t.art.clone())));
        let name = if r.card().name.trim().is_empty() { tracks.first().map(|t| t.artists.clone()).unwrap_or_default() } else { r.card().name.clone() };
        ArtistViewModel { name, art, tracks }
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// Their page: what is here of theirs, and why that is all there is.
    pub fn page(self, offline: bool) -> Page {
        let n = self.tracks.len();
        let here = match n {
            0 => concat!("Nothing of theirs is on ", crate::os::this_pc!()).to_owned(),
            1 => concat!("1 song on ", crate::os::this_pc!()).to_owned(),
            n => format!(concat!("{} songs on ", crate::os::this_pc!()), n),
        };
        let why = if offline { "the rest of their page loads once you are back online" } else { "nobody of this name was found to look up" };
        Page { label: "artist", title: self.name, sub: format!("{here} \u{b7} {why}"), art: self.art, tracks: self.tracks, here: true, ..Default::default() }
    }
}

/// The songs this PC holds without asking anyone: the listener's own files, then the
/// songs liked here.
pub(crate) fn pool() -> Vec<Track> {
    let mut out = crate::local::all();
    out.extend(crate::youtube::saved());
    out
}

/// What an artist's page opened by name comes to when nobody of that name was found.
pub(crate) enum Unfound {
    /// What this PC has of them (nothing, offline: the page says so).
    Page(Page),
    /// A search for the name, where the card asks for one (`crate::OR_SEARCH`).
    Search(Nav),
    /// Online, and nothing of theirs anywhere: the page says nobody was found.
    Nobody,
}

/// See `Unfound`. Offline, it is never that nobody was found: nobody could be asked.
pub(crate) fn unfound(r: &ArtistRef, pool: &[Track], online: bool) -> Unfound {
    let vm = ArtistViewModel::of(r, pool);
    let search = crate::or_search(r.card());
    match search {
        // (Online, a card that asks for a search gets one, as ever.)
        Some(search) if online || vm.is_empty() => Unfound::Search(search),
        _ if !vm.is_empty() || !online => Unfound::Page(vm.page(!online)),
        _ => Unfound::Nobody,
    }
}

/// The page of an artist known by id or by their channel whose own page could not be
/// loaded while offline: what this PC has of them, when it has anything (else the
/// trouble is said as it was).
pub(crate) fn offline_page(r: &ArtistRef, pool: &[Track], online: bool) -> Option<Page> {
    let vm = ArtistViewModel::of(r, pool);
    (!online && !vm.is_empty()).then(|| vm.page(true))
}

/// Who an artist known by name is, as `find` looks them up: not looked up at all
/// offline, when nobody can be asked (an answer kept from an earlier search would
/// lead to a page that cannot load; what this PC has of them is shown, see `unfound`).
pub(crate) fn asked<T>(online: bool, find: impl FnOnce() -> Option<T>) -> Option<T> {
    if online { find() } else { None }
}

/// Whether a catalogue's page of an artist came to nothing because this PC is
/// offline: nothing about them was `known` and none of their `things` (songs,
/// releases) were kept from before. Online, an artist with nothing is just that.
pub(crate) fn came_to_nothing(online: bool, known: bool, things: usize) -> bool {
    !online && !known && things == 0
}

/// The link an artist's page is shared by: the artist's own page where they are (on
/// Spotify by their id, a channel's or a profile's own link), as a link pasted into
/// the search box opens it (see `crate::pasted`). None for an artist known only here
/// (the catalogue's, a file's, a name).
pub(crate) fn link(r: &ArtistRef, page_link: &str) -> Option<String> {
    let c = r.card();
    match r {
        ArtistRef::Spotify(_) if c.id.len() == 22 && c.id.chars().all(|ch| ch.is_ascii_alphanumeric()) => Some(format!("https://open.spotify.com/artist/{}", c.id)),
        ArtistRef::Channel(_) if page_link.starts_with("https://") => Some(page_link.to_owned()),
        ArtistRef::Channel(_) if c.id.starts_with("https://") => Some(c.id.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Card;

    /// Offline, an artist clicked by name is never looked up (a hit kept from an
    /// earlier search led to the catalogue's page of them, which came up empty): the
    /// page is what this PC has of them. And a catalogue's page that loads nothing
    /// offline says so, so the same is shown in its place.
    #[test]
    fn an_artist_opened_offline_is_shown_from_this_pc() {
        // By name: nobody is asked offline; online, whoever is found is who they are.
        assert_eq!(asked(false, || -> Option<u8> { panic!("looked up while offline") }), None);
        assert_eq!(asked(true, || Some(7)), Some(7));
        assert_eq!(asked(true, || None::<u8>), None);
        let pool = [song("local:1", "Archangel", "Burial"), song("youtube:abcdefghijk", "Near Dark", "Burial")];
        for r in [ArtistRef::Local(named("Burial")), ArtistRef::Discogs(named("Burial")), ArtistRef::ByName(named("Burial"))] {
            let Unfound::Page(page) = unfound(&r, &pool, false) else { panic!("an offline click on a name is a page") };
            assert_eq!((page.tracks.len(), page.title.as_str()), (2, "Burial"));
        }
        // The loader asks through `asked`, with whether this PC is online.
        let src = include_str!("main.rs").replace("\r\n", "\n");
        assert!(src.contains("let Some(found) = artists::asked(net::up(), || named_in(&c.name, |name| artist_named(&api, spotify, name))) else {"));
        // By the catalogue's id: nothing loaded and offline is a failure, not a page.
        assert!(came_to_nothing(false, false, 0));
        assert!(!came_to_nothing(false, true, 0) && !came_to_nothing(false, false, 3) && !came_to_nothing(true, false, 0));
        let fails = src.find("if artists::came_to_nothing(net::up(), known, top.as_ref().map_or(0, Vec::len) + albums.len() + singles.len() + compilations.len()) {\n        return Err(net::OFFLINE.into());").expect("the catalogue's page says it is offline");
        assert!(src[..fails].rfind("fn catalogue_artist(").is_some_and(|at| !src[at..fails].contains("\nfn ")));
        // And the failure is answered with what this PC has of them.
        assert!(src.contains("match loaded.as_ref().err().and_then(|_| artists::offline_page(&shown, &artists::pool(), net::up())) {"));
        let theirs = ArtistRef::Catalogue(Card { id: "deezer:artist:1".into(), ..named("Burial") });
        let page = offline_page(&theirs, &pool, false).expect("their songs here");
        assert_eq!(page.tracks.len(), 2);
        assert!(page.here);
        assert!(offline_page(&theirs, &pool, true).is_none());
    }

    fn song(uri: &str, name: &str, artists: &str) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artists.into(), ..Default::default() }
    }

    fn named(name: &str) -> Card {
        Card { name: name.into(), sub: "Artist".into(), ..Default::default() }
    }

    fn pool() -> Vec<Track> {
        vec![
            song("file:1", "Seaside", "Kid Francescoli, Julia Minkin"),
            song("file:2", "Moon", "Kid Francescoli"),
            song("file:3", "Igor's Theme", "Tyler, The Creator"),
            song("discogs:123-0", "Dubplate", "Rhythm & Sound"),
            Track { channel: "https://www.youtube.com/@lowtide".into(), ..song("youtube:aaaaaaaaaaa", "Low Tide - Tape 1", "Low Tide Tapes") },
            Track { uploader: "Low Tide Tapes".into(), ..song("youtube:bbbbbbbbbbb", "Tape 2", "Someone Else") },
            Track { artist_id: "4MCBfE4596Uoi2O4DtmEMz".into(), ..song("spotify:track:x", "Lucid Dreams", "Juice WRLD") },
        ]
    }

    /// A file's artist, a Discogs record's and an upload's uploader each have a page of
    /// what this PC holds of them, found by how they are known: a name on the credit
    /// (whole, or one of several), an id, or where the uploader is.
    #[test]
    fn an_artist_s_songs_here_are_found_by_how_the_artist_is_known() {
        let uris = |r: ArtistRef| ArtistViewModel::of(&r, &pool()).tracks.into_iter().map(|t| t.uri).collect::<Vec<_>>();
        assert_eq!(uris(ArtistRef::Local(named("Kid Francescoli"))), ["file:1", "file:2"]);
        assert_eq!(uris(ArtistRef::Local(named("julia minkin"))), ["file:1"]);
        assert_eq!(uris(ArtistRef::Local(named("Tyler, The Creator"))), ["file:3"]);
        assert!(uris(ArtistRef::Local(named("Kid"))).is_empty(), "a name, never a part of one");
        assert_eq!(uris(ArtistRef::Discogs(named("Rhythm & Sound"))), ["discogs:123-0"]);
        assert_eq!(uris(ArtistRef::ByName(named("Juice WRLD"))), ["spotify:track:x"]);
        assert_eq!(uris(ArtistRef::Spotify(Card { id: "4MCBfE4596Uoi2O4DtmEMz".into(), ..Default::default() })), ["spotify:track:x"]);
        // A channel: by its link, and uploads under its name; never a file of that name.
        let channel = Card { id: "https://www.youtube.com/@lowtide".into(), name: "Low Tide Tapes".into(), ..Default::default() };
        assert_eq!(uris(ArtistRef::Channel(channel)), ["youtube:aaaaaaaaaaa", "youtube:bbbbbbbbbbb"]);
        assert_eq!(uris(ArtistRef::Channel(Card { id: "youtube:aaaaaaaaaaa".into(), ..Default::default() })), ["youtube:aaaaaaaaaaa"]);
        assert!(uris(ArtistRef::Channel(named("Kid Francescoli"))).is_empty());
        assert!(uris(ArtistRef::ByName(named(""))).is_empty() && uris(ArtistRef::Local(named("Nobody Known"))).is_empty());
        // Each song once, however often the pool has it.
        let twice: Vec<Track> = pool().into_iter().chain(pool()).collect();
        assert_eq!(ArtistViewModel::of(&ArtistRef::Local(named("Kid Francescoli")), &twice).tracks.len(), 2);
    }

    /// Offline, an artist's page opened by name never says nobody was found: it shows
    /// what is here of them, or says nothing of theirs is, and that the rest waits for
    /// the internet. Online it is as it was, but for an artist with songs here.
    #[test]
    fn offline_an_artist_s_page_is_what_this_pc_has_never_that_nobody_was_found() {
        let pool = pool();
        for r in [ArtistRef::Local(named("Kid Francescoli")), ArtistRef::Discogs(named("Rhythm & Sound")), ArtistRef::ByName(named("Juice WRLD"))] {
            for online in [false, true] {
                let Unfound::Page(page) = unfound(&r, &pool, online) else { panic!("their songs here") };
                assert!(page.label == "artist" && page.title == r.card().name && !page.tracks.is_empty());
                assert_eq!(page.sub.contains("back online"), !online, "{}", page.sub);
                assert!(!page.sub.contains("No page was found"));
            }
        }
        // Nothing of theirs here: offline the page says so; online, that nobody was found.
        let nobody = ArtistRef::Local(named("Nobody Known"));
        let Unfound::Page(page) = unfound(&nobody, &pool, false) else { panic!("offline, a page still") };
        assert!(page.tracks.is_empty() && page.title == "Nobody Known" && page.sub.starts_with(concat!("Nothing of theirs is on ", crate::os::this_pc!())) && page.sub.contains("back online"));
        assert!(matches!(unfound(&nobody, &pool, true), Unfound::Nobody));
        // A card that asks for a search gets one online, and offline when nothing is here.
        let ask = |name: &str| ArtistRef::ByName(Card { name: name.into(), sub: crate::OR_SEARCH.into(), ..Default::default() });
        assert!(matches!(unfound(&ask("Kid Francescoli"), &pool, true), Unfound::Search(Nav::Search(q)) if q == "Kid Francescoli"));
        assert!(matches!(unfound(&ask("Kid Francescoli"), &pool, false), Unfound::Page(p) if p.tracks.len() == 2));
        assert!(matches!(unfound(&ask("zerofourtwozero"), &pool, false), Unfound::Search(_)));
        // An artist known by id or channel whose page couldn't load: only offline, and
        // only with something to show.
        let channel = ArtistRef::Channel(Card { id: "https://www.youtube.com/@lowtide".into(), name: "Low Tide Tapes".into(), ..Default::default() });
        assert!(offline_page(&channel, &pool, false).is_some_and(|p| p.tracks.len() == 2 && p.title == "Low Tide Tapes"));
        assert!(offline_page(&channel, &pool, true).is_none() && offline_page(&ArtistRef::Channel(named("x")), &pool, false).is_none());
        // The loader asks here, and says nobody was found only when told so.
        let main = include_str!("main.rs");
        assert_eq!(main.matches("No page was found for").count(), 1);
        assert!(main.contains("artists::Unfound::Nobody => return Err(format!(\"No page was found for {}\", c.name)),"));
        assert!(main.contains("artists::unfound(&c, &artists::pool(), net::up())"));
        assert!(main.contains("artists::offline_page(&shown, &artists::pool(), net::up())"));
    }

    /// An artist's page is shared by the artist's own link where they are: the form a
    /// pasted link opens, and nothing of the relay's.
    #[test]
    fn an_artist_is_shared_by_their_own_link() {
        let id = "4MCBfE4596Uoi2O4DtmEMz";
        let spotify = ArtistRef::Spotify(Card { id: id.into(), ..Default::default() });
        let url = link(&spotify, "").unwrap();
        assert_eq!(url, format!("https://open.spotify.com/artist/{id}"));
        assert!(matches!(crate::pasted(&url), Some(Nav::Artist(ArtistRef::Spotify(c))) if c.id == id));
        let channel = ArtistRef::Channel(Card { id: "youtube:abcdefghijk".into(), ..Default::default() });
        assert_eq!(link(&channel, "https://www.youtube.com/@lowtide").as_deref(), Some("https://www.youtube.com/@lowtide"));
        assert!(link(&channel, "").is_none(), "not until its page has said where it is");
        let profile = ArtistRef::Channel(Card { id: "https://soundcloud.com/flume".into(), ..Default::default() });
        assert_eq!(link(&profile, "").as_deref(), Some("https://soundcloud.com/flume"));
        for r in [ArtistRef::Local(named("A")), ArtistRef::Discogs(named("A")), ArtistRef::ByName(named("A")), ArtistRef::Catalogue(Card { id: "deezer:artist:1".into(), ..Default::default() }), ArtistRef::Spotify(Card { id: crate::DEMO_KIN.into(), ..Default::default() })] {
            assert!(link(&r, "").is_none());
        }
        assert!(!url.contains(&crate::along::site()));
    }
}
