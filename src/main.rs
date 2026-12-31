#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod args;
mod arrange;
mod artists;
mod auth;
mod config;
mod crash;
mod vibe;
mod discord;
mod discord_link;
mod entity_menu;
mod along;
mod attention;
mod autoplay;
mod blend;
#[cfg(feature = "e2e")]
mod e2e;
#[cfg(feature = "e2e")]
mod coldstart;
#[cfg(feature = "e2e")]
mod ratelimit_e2e;
mod decode;
mod profile;
mod link;
mod share;
mod web_card;
mod qr;
mod sync;
mod companion;
mod companion_audio;
mod companion_live;
mod lan;
mod lan_index;
mod lan_server;
mod origin;
mod export;
#[cfg(test)]
mod stress;
#[cfg(test)]
mod ui_probe;
mod bank;
mod bank_place;
mod jobs;
mod downloads;
mod procs;
mod http;
mod store;
mod mem;
mod message_box;
mod keys;
#[cfg(not(windows))]
mod hotkeys;
#[cfg(unix)]
mod keyring;
mod panel;
mod thumbbar;
mod overlay;
mod player;
mod playfirst;
mod pool;
mod probe;
mod secrets;
mod session;
mod spotify_log;
mod youtube;
mod limits;
mod net;
mod standin;
mod jump;
mod home;
mod library;
#[cfg(test)]
mod library_bench;
mod resilience;
mod resolve;
mod importers;
mod local;
mod folders;
mod welcome;
mod pin;
mod radio;
mod react;
mod reactions;
mod party_chat;
mod emoji;
mod rejoin;
mod record;
mod scale;
mod speed;
mod spinner;
mod search;
mod versions;
#[cfg(test)]
mod parity_matrix_tests;
mod pinned;
mod lists;
mod saveto;
mod songs;
mod cards;
mod steady;
mod shelf;
mod shuffle;
mod feedback;
mod news;
mod catalog;
// The matcher of one artist's accounts (some of it, Discogs', not used yet).
#[allow(dead_code)]
mod kin;
mod kinship;
mod brainz;
mod art;
mod os;
mod output;
mod own_wallpaper;
mod transitions;
mod analyze;
mod captions;
mod fluid;
mod barlay;
mod bundle;
mod bundle_clean;
mod fold;
mod genius;
mod netease;
mod dig;
mod taste;
mod discogs;
mod genres;
mod hash;
mod hue;
mod media;
mod pack;
mod themes;
mod eq;
mod video;
mod details;
mod lyrics;
mod said;
mod scenes;
mod flow;
mod feel;
mod fonts;
mod layers;
mod split;
mod mask;
mod barviz;
mod ear;
mod horizon;
mod phase;
mod cover_fade;
mod viz;
#[cfg(feature = "dev")]
mod viz_lab;
mod surface;
mod theme;
mod theme_text;
mod tour;
mod wall;
mod wallpaper;
mod sync_ui;
mod views;
mod settings;
mod lastfm;
mod stats;
mod party_anchors;
mod party_log;
mod poster;
mod recap;
mod stats_card;
mod member_stats;
mod remote;
mod logo;
mod update;

use api::{Api, Card, Track};
use auth::Auth;
use eframe::egui;
use player::PlayerHandle;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// How long a loaded Home screen is reused before it is fetched again.
/// What a playlist page says when Spotify will not share its songs.
pub(crate) const PLAYLIST_GONE: &str = "Spotify won't share this playlist's songs: its owner deleted it or made it private.";

const HOME_TTL: Duration = Duration::from_secs(300);
/// The demo's artist of several accounts (see `App::demo_kin`).
const DEMO_KIN: &str = "demo:kin";

/// Which artist a page is of, and how they are known: one ref for every way an
/// artist's page is opened, each with the card it was opened by (their name, and the
/// picture a click came with).
#[derive(Clone)]
enum ArtistRef {
    /// By their Spotify id.
    Spotify(Card),
    /// By their id in the open catalogue (`catalog::is_found`).
    Catalogue(Card),
    /// The artist of an upload who is whoever put it up (a YouTube channel, a
    /// SoundCloud profile; see `artist_page`): `id` is where to find them, as
    /// `youtube::channel` takes it, `name` their name as the upload says it.
    Channel(Card),
    /// By name, as a Discogs record credits them.
    Discogs(Card),
    /// By name, as a file of the listener's own credits them.
    Local(Card),
    /// By name alone (an upload that names its artist, a friend's stats card).
    ByName(Card),
}

impl ArtistRef {
    /// The artist `card` is, by its id: the catalogue's or Spotify's; by its name,
    /// for a card with no id.
    fn by_id(card: Card) -> ArtistRef {
        if card.id.is_empty() {
            ArtistRef::ByName(card)
        } else if catalog::is_found(&card.id) {
            ArtistRef::Catalogue(card)
        } else {
            ArtistRef::Spotify(card)
        }
    }

    fn card(&self) -> &Card {
        match self {
            ArtistRef::Spotify(c) | ArtistRef::Catalogue(c) | ArtistRef::Channel(c) | ArtistRef::Discogs(c) | ArtistRef::Local(c) | ArtistRef::ByName(c) => c,
        }
    }

    #[cfg(test)]
    fn into_card(self) -> Card {
        match self {
            ArtistRef::Spotify(c) | ArtistRef::Catalogue(c) | ArtistRef::Channel(c) | ArtistRef::Discogs(c) | ArtistRef::Local(c) | ArtistRef::ByName(c) => c,
        }
    }

    fn channel(&self) -> bool {
        matches!(self, ArtistRef::Channel(_))
    }

    /// Known by name alone so far: who that is has still to be found (see `promoted`).
    fn named(&self) -> bool {
        !self.channel() && self.card().id.is_empty()
    }
}

impl std::ops::Deref for ArtistRef {
    type Target = Card;
    fn deref(&self) -> &Card {
        self.card()
    }
}

#[derive(Clone)]
enum Nav {
    Home,
    Liked,
    Playlist(Card),
    Album(String),
    /// An artist's page, however they are known (see `ArtistRef`).
    Artist(ArtistRef),
    Search(String),
    /// Songs similar to the seed in this card (its id is a Spotify uri).
    Radio(Card),
    /// The big player: cover, lyrics and visualiser.
    NowPlaying,
    /// A pasted YouTube link.
    YouTube(String),
    /// "Show all" for one shelf: everything in it, as a grid.
    Shelf(Section),
    Settings,
    /// Listening stats.
    Stats,
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
enum Kind {
    Album,
    Artist,
    Playlist,
    Liked,
    Radio,
    YtVideo,
    YtList,
}

impl Nav {
    /// The page of the artist `card` is, by its id (see `ArtistRef::by_id`).
    fn artist(card: Card) -> Nav {
        Nav::Artist(ArtistRef::by_id(card))
    }

    /// The page of whoever put an upload up (see `ArtistRef::Channel`).
    fn channel(card: Card) -> Nav {
        Nav::Artist(ArtistRef::Channel(card))
    }
}

/// Where clicking a card of this kind leads.
fn nav_for(kind: Kind, card: &Card) -> Nav {
    match kind {
        Kind::Album => Nav::Album(card.id.clone()),
        // An artist known only by their YouTube channel or SoundCloud profile (a
        // search's top card, see `search::Meant`): the channel's way to their page.
        Kind::Artist if card.id.starts_with("https://") => Nav::channel(card.clone()),
        Kind::Artist => Nav::artist(card.clone()),
        Kind::Playlist => Nav::Playlist(card.clone()),
        Kind::Liked => Nav::Liked,
        Kind::Radio => Nav::Radio(card.clone()),
        // A song of the catalogue's (Home's cards of them) opens the album it is on,
        // as an album: kept, played from and laid out as one (see `Nav::Album`).
        Kind::YtVideo if catalog::is_found(&card.id) => Nav::Album(format!("track:{}", card.id)),
        Kind::YtVideo | Kind::YtList => Nav::YouTube(card.id.clone()),
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Section {
    title: String,
    kind: Kind,
    cards: Vec<Card>,
    /// Show a single row with a "Show all" link, instead of the full grid.
    shelf: bool,
    /// Releases that belong here and are known only by id so far: an artist can have
    /// hundreds, so they are looked up a stretch at a time once the row is opened.
    #[serde(default)]
    more: Vec<String>,
    /// Each card's own kind, in a row of several kinds (Jump back in: albums, playlists
    /// and songs); otherwise empty, and every card is of `kind`.
    #[serde(default)]
    kinds: Vec<Kind>,
    /// Home's row of songs from a crate (`HOME_ROW_CRATE`) or a scene
    /// (`HOME_ROW_SCENE`); 0 for any other row.
    #[serde(default)]
    row: u8,
    /// A row of Home's still to be loaded, once it is scrolled near (see `want_row`):
    /// meanwhile it shows what it held last time, if anything.
    #[serde(default)]
    waiting: bool,
    /// Where a search's shelf goes, whenever it arrives (see `SLOT_ARTISTS` and the
    /// rest); 0 for any other row, which goes where it arrives.
    #[serde(default)]
    slot: u8,
    /// A row of songs (a search's "In your library", "From YouTube" and "From SoundCloud",
    /// Home's "On repeat"), each played from its tile; empty for a row of cards.
    #[serde(default)]
    tracks: Vec<Track>,
    /// A line under the row's title (where its songs are from), or nothing.
    #[serde(default)]
    note: String,
    /// The stretch Home's "On repeat" was worked out over, as it arrives: one for a
    /// stretch no longer picked is dropped (see `repeat_is_current`). Not kept.
    #[serde(skip)]
    repeat: Option<stats::Window>,
}

/// Home's rows of songs from a crate and from a scene (see `Section::row`).
const HOME_ROW_CRATE: u8 = 1;
const HOME_ROW_SCENE: u8 = 2;
/// Home's "On repeat", put in again when its stretch is changed (see `Msg::Row`).
const HOME_ROW_REPEAT: u8 = 3;
/// Home's row of what is popular (see `Section::slot`), past a search's own slots.
const HOME_SLOT_POPULAR: u8 = 7;
/// What it is called for someone who has played nothing yet.
const POPULAR_NOW: &str = "Popular this month";

/// A search's shelves, in the order shown under its top result and songs.
const SLOT_ARTISTS: u8 = 1;
const SLOT_ALBUMS: u8 = 2;
const SLOT_PLAYLISTS: u8 = 3;
const SLOT_LIBRARY: u8 = 4;
const SLOT_YOUTUBE: u8 = 5;
const SLOT_SOUNDCLOUD: u8 = 6;
/// A crate's two rows under its songs, each put again in its own place when looking
/// further into the crate finds more for it (see `Msg::CrateMore`).
const SLOT_CRATE_LISTS: u8 = 7;
const SLOT_CRATE_SETS: u8 = 8;

/// A row under a crate's songs (`dig::crate_rows`, `dig::crate_more`) as a section, in
/// its own slot.
fn crate_row(title: &'static str, kind: Kind, cards: Vec<Card>) -> Section {
    Section { slot: if title == dig::ROW_LISTS { SLOT_CRATE_LISTS } else { SLOT_CRATE_SETS }, ..shelf(title, kind, cards) }
}

impl Section {
    /// The kind of card `i`.
    fn kind_of(&self, i: usize) -> Kind {
        self.kinds.get(i).copied().unwrap_or(self.kind)
    }
}

/// How many of an artist's releases of one kind are looked up at a time.
const RELEASES_AT_ONCE: usize = 48;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Page {
    /// Small caption above the title, like "playlist".
    #[serde(skip)]
    label: &'static str,
    title: String,
    sub: String,
    art: Option<String>,
    /// Set on playlist pages, so songs can be removed and the playlist renamed.
    playlist_id: Option<String>,
    /// A playlist not in the library (opened from a link): it can be saved to it whole.
    #[serde(default)]
    keepable: bool,
    /// An artist's page put together from this PC's own songs (see
    /// `artists::ArtistViewModel`): all of them are listed, as what is here.
    #[serde(skip)]
    here: bool,
    /// An artist's page whose songs are those of their newest release, the catalogue
    /// having none of theirs as best known (see `catalog::top_or_newest`): they are
    /// listed as "Songs", not as "Popular".
    #[serde(default)]
    newest: bool,
    /// Quick-access tiles at the top of Home.
    tiles: Vec<(Kind, Card)>,
    tracks: Vec<Track>,
    sections: Vec<Section>,
    /// How many songs the list holds in all, once known: a long one arrives a batch
    /// at a time, and says how far it is.
    #[serde(default)]
    total: usize,
    /// What the list shows differently from Spotify (local files, episodes), or nothing.
    #[serde(default)]
    note: String,
    /// A channel's banner, the wide picture across the top of its page.
    #[serde(default)]
    banner: Option<String>,
    /// A channel's own link (a YouTube channel's or a SoundCloud profile's), wherever
    /// its page was opened from (a link, or one of its uploads): what following it keeps.
    #[serde(default)]
    link: String,
    /// On an artist's page, their other accounts it was put together from (see
    /// `assemble`), in the header's order: empty for a page of one account.
    #[serde(default)]
    kin: Vec<kinship::Member>,
    /// A search's top result, from every source at once (see `search::top_result`).
    #[serde(default)]
    hero: Option<Hero>,
    /// A shared list's mix, as its sharer played it (see `share::Opened::mix`): played
    /// by while it is open, kept with it when saved, and shared again with it.
    #[serde(default)]
    shared_mix: Option<crate::transitions::PlaylistMix>,
    /// On an album's page, the album as the library keeps it: its id is what opens it
    /// again (see `nav_for`), whichever link or song the page was opened from.
    #[serde(default)]
    album: Option<Card>,
}

/// A search's top result as the page shows it: what it is (an artist, an album, a
/// playlist, or a song: `YtVideo` with `track`), its card, and where it is from.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Hero {
    kind: Kind,
    card: Card,
    #[serde(default)]
    track: Option<Track>,
    /// Its source's name as the songs' badges say it ("Spotify", "YouTube", ...).
    #[serde(default)]
    place: String,
}

impl Hero {
    fn of(c: &(search::Cand, search::Pick)) -> Hero {
        let place = if c.0.place == arrange::Place::Release { "Catalogue".to_owned() } else { c.0.place.name().to_owned() };
        match &c.1 {
            search::Pick::Card(artist, card) => Hero { kind: if *artist { Kind::Artist } else { Kind::Album }, card: card.clone(), track: None, place },
            search::Pick::List(card) => Hero { kind: Kind::Playlist, card: card.clone(), track: None, place: "Your library".into() },
            search::Pick::Song(t) => Hero { kind: Kind::YtVideo, card: Card { id: t.uri.clone(), name: t.name.clone(), sub: t.artists.clone(), art: t.art.clone(), ..Default::default() }, track: Some(t.clone()), place },
        }
    }

    /// Whether the search names it exactly (so nothing arriving later takes its place).
    fn named(&self, q: &str) -> bool {
        let kind = match self.kind {
            Kind::Artist => search::Kind4::Artist,
            Kind::Album => search::Kind4::Album,
            Kind::Playlist => search::Kind4::Playlist,
            _ => search::Kind4::Song,
        };
        let by = if self.kind == Kind::Artist { String::new() } else { self.card.sub.clone() };
        let me = search::Cand { kind, name: self.card.name.clone(), by, place: arrange::Place::Spotify, rank: 0, exact_named: false, in_library: false, top: false };
        !search::hero_may_change(q, Some(&me))
    }
}

/// Puts a section into a page: in place of the one with its slot, if any (a search's
/// shelf made again once SoundCloud answered), else after the rest.
fn put_section(page: &mut Page, s: Section) {
    if !repeat_is_current(s.repeat) {
        return;
    }
    let repeat = s.row == HOME_ROW_REPEAT;
    match page.sections.iter().position(|o| (s.slot != 0 && o.slot == s.slot) || (repeat && o.row == HOME_ROW_REPEAT)) {
        Some(at) => page.sections[at] = s,
        None => page.sections.push(s),
    }
}

enum Msg {
    Rice(theme::Rice),
    /// Back online and held a while: what of the window waited takes its turn (see
    /// `net::Turn`).
    Back(net::Turn),
    /// A local song as it is now (its details, cover or file changed).
    Local(Track),
    /// Local songs dropped in, read, for this list (Liked Songs or a playlist; `None`:
    /// "Local files").
    Dropped(Option<Card>, Vec<Track>),
    Auth(Result<Arc<Auth>, String>),
    /// The copy of a page kept from last time, read from disk (see `go`).
    Kept(u64, Page),
    /// How many songs a list holds in all, and its note (see `Page::total`).
    Expect(u64, usize, String),
    /// Spotify could not be reached to renew the saved sign-in (why); trying again.
    Reconnecting(String),
    /// The saved sign-in renewed (Ok), or Spotify turned it down (Err: why).
    Renewed(Result<(), String>),
    Me(String),
    LibraryFailed(String),
    Library(Kind, Vec<Card>),
    Recent(Vec<Track>),
    Page(u64, Page),
    /// The artist a page opened by name alone turned out to be (see `promoted`).
    Named(u64, Card),
    /// The page to show instead of the one loading under this id (see `or_search`):
    /// opened only if that one is still the page on screen.
    Instead(u64, Nav),
    /// The next stretch of a page that grows (see `grows`), for the page it was asked from.
    Grew(u64, Vec<Track>, Option<String>),
    /// What looking further into the crate open found (see `dig::crate_more`).
    CrateMore(u64, dig::More),
    Tiles(u64, Vec<(Kind, Card)>),
    /// A search's top result, given way once to an artist only SoundCloud knows.
    Hero(u64, Hero),
    Tracks(u64, Vec<Track>),
    /// Songs that Spotify wouldn't describe at first, got on asking again: each takes
    /// its gap's place in the list.
    Filled(u64, Vec<Track>),
    /// A search page's next results are in (or there were none).
    MoreDone(u64),
    Section(u64, Section),
    /// Covers found after their cards were shown, matched to them by id.
    Covers(u64, Vec<Card>),
    /// One of Home's rows of songs (`Section::row`), loaded once scrolled near: the
    /// row, or None when it has nothing to show.
    Row(u8, Option<Section>),
    /// Home's "On repeat" over the stretch it was asked for (None: nothing to show),
    /// shown only if that stretch is still the one picked: a slower answer for a
    /// stretch picked before doesn't take the place of the newer one's.
    Repeat(stats::Window, Option<Section>),
    /// The next stretch of the releases a row was opened on.
    Releases(u64, Result<Vec<Card>, String>),
    Done(u64, Result<(), String>),
    Liked(Vec<(String, bool)>),
    /// The lyrics found for a song, and whether to keep them (`Found::timed_to_upload`).
    Lyrics(String, Vec<lyrics::Line>, Vec<(u32, String)>, bool),
    /// Genius's notes on a song's lines (see `App::want_notes`).
    Notes(String, Vec<genius::Note>),
    /// The listening log read and added up for the stats page (see `stats::Board`):
    /// the reading's number, the span and day it is of, the listens and their summary.
    Stats(u64, (u16, i64), Vec<stats::Play>, Box<stats::Summary>),
    /// Portraits, covers and albums for the stats page.
    StatsLooks(stats::Looks),
    /// The page a click on the stats page was looked up for, with the visit and the
    /// click it was asked in: opened only if neither has passed (see `stats::still_wanted`).
    StatsGo(u64, u64, Nav),
    /// A playlist's cover was changed (the toast to show), or couldn't be (why).
    Covered(String, Result<String, String>),
    /// The saved SoundCloud profile's rows for the library.
    SoundCloud(Vec<Card>),
    /// The versions found for the song with this uri, by the lookup with this number.
    Versions(String, u64, Result<versions::Found, String>),
    Chapters(String, Vec<(u32, String)>),
    /// The record an upload plays (by its uri), when the catalogue has it.
    Record(String, Track),
    Suggested(String, Vec<Track>),
    /// What looking for a song's official music video found (by uri).
    VideoKind(String, video::Found),
    /// A song's backdrop is ready: (song uri, its sharpest cover url, blurred cover).
    Backdrop(String, String, egui::ColorImage, Option<theme::Accents>),
    /// No cover could be found for this song.
    NoBackdrop(String),
    Tempo(String, Option<(f32, String)>),
    Samples(String, Vec<details::Link>, Vec<details::Link>),
    Toast(String),
    /// Songs fetched for a cover's play button: play them, from the first.
    PlayAll(Vec<Track>),
    /// Songs fetched for a card's Add to queue or Play next (`true`): queue them all,
    /// said by the name of what they are the songs of.
    QueueAll(Vec<Track>, bool, String),
    /// Open this page: something the listener asked for, looked up in the background,
    /// has been found. With the visit it was asked in: opened (the page it was asked
    /// on kept for the back button) only if the listener has gone nowhere since.
    Open(u64, Nav),
    /// The page loading under this id leads to another (a phone's short share link, to
    /// the page it stands for): gone to only while that load is still the one on
    /// screen (see `still_wanted`), never once the listener has gone elsewhere.
    Leads(u64, Nav),
    /// A list was shared, or its link deleted: the list's `share::ListShare::key`, its
    /// link now (if it has one), whether to copy it, and what to say.
    Shared { key: String, link: Option<crate::share::Link>, copy: bool, said: String },
    /// A portable playlist folder export began on a background thread.
    ExportStarted {
        title: String,
        pending: export::PendingExport,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        progress: Arc<std::sync::Mutex<export::Progress>>,
    },
    /// The export destination folder picker was closed without starting an export.
    ExportPickCancelled(String),
    /// A portable playlist folder export finished (or was cancelled).
    ExportDone(export::ExportSummary, Vec<Track>),
    /// Background count of already-exported tracks for `pending_export` on a page visit.
    PendingExportCount {
        visit: u64,
        tracks_len: usize,
        target_dir: std::path::PathBuf,
        format: export::Format,
        dir_exists: bool,
        existing: usize,
    },
    /// Dropped playlist folders / `.m3u8` / `noobify-playlist.json` files finished reading.
    ImportedPlaylists(Vec<Result<export::ImportedPlaylist, String>>),
    /// A music library from elsewhere was imported (see `importers`): how it went.
    LibraryImported(String),
    /// A playlist's one file, being made or opened (see `views::parcel`).
    Parcel(views::parcel::Parcelled),
    /// A saved theme's file, opened or made (see `views::studio`).
    Studio(views::studio::Said),
    /// What a song known by name may be (see `views::suggest`).
    Guessed(views::suggest::Suggested),
}

/// An edit to the user's playlists.
/// What a removal can be taken back to.
enum Undo {
    /// A song back into a playlist; whether it was one added here.
    Song(String, Track, bool),
    /// A playlist made here, with its songs.
    List(Card, Vec<Track>),
    /// A playlist's songs back in the order they were in (their uris) before one moved.
    Order(String, Vec<String>),
    /// One of Spotify's playlists, albums or artists, shown again.
    Hidden(String),
    /// A song liked again.
    Liked(Track),
    /// The songs Clear took out of the queue, back after the song playing.
    Queue(player::Cleared),
    /// Songs taken out of Recent, back in their places (with when they played).
    Recent(Vec<(u64, jump::Heard)>),
}

enum Edit {
    /// A new playlist holding these songs (played as this mix, for a shared list's).
    Create(String, Vec<Track>, Option<crate::transitions::PlaylistMix>),
    /// A list opened from a link, saved whole as a playlist of the listener's own.
    Keep(Kept),
    /// These songs go into this playlist.
    Add(Card, Vec<Track>),
    Remove(String, Track),
    /// This playlist's songs in this order (their uris), after the song named was moved.
    Order(String, Vec<String>, String),
    Rename(String, String),
    Delete(String),
    /// Pick a picture as this playlist's cover, or (`false`) go back to the one it had.
    Cover(String, bool),
    /// This song's cover as the playlist's, kept as a copy of its own.
    SongCover(String, Track),
}

/// What "Save to library" keeps of the page it is on.
struct Kept {
    name: String,
    songs: Vec<Track>,
    /// A shared list's mix, kept as the new playlist's own.
    mix: Option<crate::transitions::PlaylistMix>,
    /// The page's cover.
    art: Option<String>,
    /// What was saved: the link or id the page opens by (see `kept_source`).
    source: String,
}

/// What a page that can be saved whole is known by once it is: the link or id it
/// opens by. Not its title: another playlist may well be called the same.
fn kept_source(nav: Option<&Nav>) -> Option<String> {
    match nav? {
        Nav::YouTube(link) => Some(link.clone()),
        Nav::Playlist(c) => Some(c.id.clone()),
        _ => None,
    }
}

/// The page's cover, when the playlist made of it would not show it by itself (a
/// playlist made here shows its first song's that has one): what is kept as its own.
fn cover_to_keep(art: Option<&str>, songs: &[Track]) -> Option<String> {
    art.filter(|art| songs.iter().find_map(|t| t.art.as_deref()) != Some(*art)).map(str::to_owned)
}

/// Makes a playlist of these songs (played as this mix, for a shared list's).
fn make_playlist(name: &str, with: Vec<Track>, mix: Option<crate::transitions::PlaylistMix>) -> Card {
    let named = with.iter().any(|t| crate::resolve::is_named(&t.uri));
    let card = library::create(name);
    library::add(&card.id, with);
    // (A shared list's mix, kept as the new playlist's own.)
    if let Some(mix) = mix {
        crate::transitions::import_mix(&card.id, mix);
    }
    // (Songs known by name alone in it, from a page kept whole, are looked up.)
    if named {
        crate::resolve::wake();
    }
    card
}

/// A small window asking for a playlist name.
/// What is known about the playing song. Each part is `None` until its lookup ends.
#[derive(Default)]
struct Facts {
    /// Beats per minute and key, or `None` inside when they could not be worked out.
    tempo: Option<Option<(f32, String)>>,
    /// (songs this one samples, songs that sample this one).
    samples: Option<(Vec<details::Link>, Vec<details::Link>)>,
}

/// The song being listened to, for the listening log: when it began, how long it
/// has really been heard for, and where it was when last looked at.
struct Hearing {
    track: Track,
    began: u64,
    ms: u32,
    pos: u32,
    seen: Instant,
}

/// Where the mouse is over the window, from Windows itself: egui isn't told while a
/// file is dragged in from another app.
fn cursor_at(ctx: &egui::Context) -> Option<egui::Pos2> {
    #[cfg(windows)]
    {
        let mut at = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at) } == 0 {
            return None;
        }
        let (inner, ppp) = ctx.input(|i| (i.viewport().inner_rect, i.pixels_per_point));
        return Some(egui::pos2(at.x as f32 / ppp, at.y as f32 / ppp) - inner?.min.to_vec2());
    }
    #[cfg(not(windows))]
    let _ = ctx;
    #[allow(unreachable_code)]
    None
}

/// The details of a local song, being edited (see `local::edit`).
struct LocalEdit {
    uri: String,
    title: String,
    artist: String,
    album: String,
    /// Title, artist and album as it opened with: changed, it stays open until saved or
    /// cancelled.
    was: [String; 3],
    /// Shown after Esc or a backdrop click while unsaved edits are present.
    warn_unsaved: bool,
}

struct NameDialog {
    heading: &'static str,
    text: String,
    /// The playlist being renamed; `None` creates a new one.
    rename: Option<String>,
    /// Songs to put into the new playlist.
    with: Vec<Track>,
    /// The mix the new playlist plays as (a shared list's, saved).
    mix: Option<crate::transitions::PlaylistMix>,
    /// Focus the input field only on the first open frame so Tab can reach Cancel/Create.
    just_opened: bool,
}

/// The list a song played is noted as played from (for Home's Jump back in, and the
/// library's Recently played): none in a party (everyone's pick, not a list this
/// listener started), nor for a shared list's link, which stops working and is never
/// one to jump back in to.
fn played_from(track: &Track, party: bool) -> Option<jump::Source> {
    track.from.as_deref().filter(|f| !party && !f.card.id.starts_with(SHARED_LIST)).cloned()
}

/// The seed card for a song's radio.
fn radio_card(t: &Track) -> Card {
    radio::card(t)
}

struct App {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    client_id: String,
    signing_in: bool,
    /// When the browser sign-in began, to give up on it after a while; and whether
    /// the listener cancelled it (so its ending says nothing).
    sign_in_began: Option<Instant>,
    sign_in_cancelled: bool,
    /// Running as a YouTube player only, without a Spotify account.
    no_spotify: bool,
    /// The first screen's own state (see `welcome`).
    welcome: welcome::Welcome,
    /// The music folders' changes last shown (see `folders::revision`).
    folders_seen: u64,
    /// The upload whose record was last looked up (see `want_record`).
    record_of: String,
    notice: Option<String>,
    /// Why the Spotify library in the sidebar could not be read, when it could not.
    library_error: Option<String>,
    /// Whether Spotify has answered with the library since noobify started.
    library_read: bool,
    /// Play was pressed on this page (its id) while its songs were still arriving:
    /// the rest join the queue as they come.
    playing_from: Option<u64>,
    /// The page's songs in lower case (name, artists, album), for the filter: made
    /// once per list, not every frame. (How many songs, which visit, the text.)
    lowered: (usize, u64, Vec<String>),
    /// How the page's list is shown (see `arrange`), and the visit it was read for.
    view: (u64, arrange::View),
    /// The row of chips under the page's header is open (shown anyway while one is on).
    chips_open: bool,
    /// The page's list as last arranged, made again only when it changes.
    arranged: arrange::Arranged,
    /// Renewing the saved sign-in is waiting for a network: why it failed last.
    reconnecting: Option<String>,
    api: Option<Api>,
    player: Option<PlayerHandle>,
    user: String,
    playlists: Vec<Card>,
    /// The playlists Spotify lists, less the hidden ones: what `playlists` is laid over.
    spotify_lists: Vec<Card>,
    /// The songs liked on Spotify and unliked here (see `library`).
    unliked: std::collections::HashSet<String>,
    /// The library's albums: those saved here, then Spotify's (see `library::albums`).
    albums: Vec<Card>,
    /// The albums Spotify lists, less the hidden ones: what `albums` is laid over.
    spotify_albums: Vec<Card>,
    artists: Vec<Card>,
    /// The artists Spotify lists as followed, the hidden ones too: kept apart from
    /// `artists` (those followed here, then these less the hidden), so one followed
    /// here and unfollowed is not taken for Spotify's on the next start, and unfollowing
    /// one Spotify lists always hides it.
    spotify_artists: Vec<Card>,
    /// Sidebar chip: show only this kind of library item.
    lib_filter: Option<Kind>,
    /// The library folded into a rail of covers (see `config::lib_rail`).
    lib_rail: bool,
    /// How the library lists what isn't pinned (see `config::lib_sort`).
    lib_sort: arrange::LibSort,
    /// When each thing in the library was last played from, as its Recently played
    /// shows it (held while the pointer is over the library).
    lib_played: arrange::HeldPlays,
    /// The library closed altogether (see `config::lib_hidden`).
    lib_hidden: bool,
    /// The library opened full on Now Playing, where it shows folded at first (and where
    /// it is put away while Theater is on, until asked for).
    lib_open_playing: bool,
    /// Whether Theater is in effect on Now Playing: switched on, with a video showing.
    /// (The switch alone, kept on with no video, hid the library for nothing.)
    theater_lit: bool,
    /// The window is too narrow for the library open: it shows folded, whatever was chosen.
    lib_narrow: bool,
    /// How wide the library is open; and its panel as it is drawn, dragged and folded
    /// (see `split`), as the side panel's is.
    lib_w: f32,
    lib_pane: split::SplitPaneController,
    recent: Vec<Track>,
    /// Every song played in noobify, newest first, with when (seconds since 1970).
    /// Kept on disk, so songs from days ago can be found again.
    history: Vec<(u64, jump::Heard)>,
    /// The song last written to the history.
    heard_uri: String,
    nav: Option<Nav>,
    back: Vec<Been>,
    forward: Vec<Been>,
    /// How far down the page on screen is scrolled, for Back and Forward to return to.
    page_scroll: views::PageScroll,
    page: Page,
    page_error: Option<String>,
    /// The page on screen was (or is still being) got while offline: got again once
    /// back (see `Msg::Back`).
    page_offline: bool,
    loading: bool,
    /// Identifies the newest page load; older workers see it change and stop.
    load_id: Arc<AtomicU64>,
    /// Pages loaded and still fresh (see `HOME_TTL`), by `page_key`: Home, and artist
    /// and album pages, opened before or got ready ahead (`warm_page`).
    ready: std::collections::HashMap<String, (Instant, Page)>,
    /// Pages being got ready in the background, by their load id.
    ahead: std::collections::HashMap<u64, (String, Page)>,
    /// The load id the last page loading ahead was given: each one's own for good, so a
    /// load that was followed (and left `ahead`) never shares its id with a newer one.
    ahead_ids: u64,
    /// For each page loading ahead: starting it at once, and holding the rest back
    /// meanwhile, when it is opened before it is ready.
    hurry: std::collections::HashMap<u64, Hurry>,
    /// A page that was loading ahead when it was opened: the page on screen follows it.
    following: Option<u64>,
    /// How many songs the crate open showed when it was last looked further into by
    /// itself (its end scrolled to): not again until that brought more (see
    /// `dig::looks_further`).
    crate_looked: Option<usize>,
    /// Whether the filters of the crate shuffle are unfolded (see `views::filter_drawer`):
    /// folded as noobify starts, so its songs are what the page opens on.
    dig_filters_open: bool,
    /// The card the pointer rests on and since when: held long enough, its page is
    /// got ready.
    hovering: Option<(String, Instant)>,
    /// Since when the pointer has rested on the way to the Dig (its tab, its pill in
    /// the top bar), and the frame it was last seen there: held long enough, the Dig is
    /// got ready (see `rest_on_dig`).
    dig_rest: Option<(Instant, u64)>,
    /// Home's rows of songs being loaded now (see `want_row`), by `Section::row`.
    rows_loading: Vec<u8>,
    /// The crates whose covers were asked for since noobify started (see `want_covers`):
    /// none is asked for twice, on a page or on coming back to it.
    covers_asked: std::collections::HashSet<String>,
    /// Those of them whose lookup failed, to be asked again on a later visit.
    covers_failed: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// The covers looked up ahead for crates not opened yet (see `want_prefill`): this
    /// run's budget of them, whether one is being looked up now, and when the last was
    /// begun.
    prefill: dig::Prefill,
    prefilling: Arc<std::sync::atomic::AtomicBool>,
    prefill_at: Option<Instant>,
    /// When Home was last got ready again because the song changed.
    home_redone: Option<Instant>,
    home_for: String,
    /// While a page saved from last time is on screen, the fresh copy is gathered
    /// here and swapped in whole, so the page never empties and refills.
    fresh: Option<Page>,
    /// Liked state of the songs seen so far, by uri.
    liked: std::collections::HashMap<String, bool>,
    yt_saved: Vec<Track>,
    toast: Option<(Instant, String)>,
    /// The page's list as its Share shows it, since Share was last opened (see `share`).
    share_seen: Option<ShareSeen>,
    /// How long a list shared next is kept, as last chosen on Share (for this run).
    share_expiry: crate::share::Expiry,
    /// What the message on screen can take back, with the time of that message.
    undo: Option<(Instant, Undo)>,
    /// The time of the message on screen when it is what YouTube's "Try now" found:
    /// the Downloads panel says that itself, beside its Try now, so while it is open
    /// the page doesn't say it too (see `toast_line`).
    check_said: Option<Instant>,
    /// The "what's new" window is open, on what came after this version.
    news: Option<String>,
    /// The feedback form, while open (see `feedback`).
    feedback: Option<feedback::Draft>,
    /// The crash report, while open (see `crash`).
    crash_report: Option<feedback::Draft>,
    /// The error the message on screen is about (when it is one), which its "Report"
    /// opens the feedback form on.
    toast_report: Option<(Instant, String)>,
    /// The "choose a version" window: the song, the search for its versions, and what it found.
    versions: Option<versions::Dialog>,
    dialog: Option<NameDialog>,
    /// "End the party for everyone?" asked, from the party's menu with others in it.
    end_party_ask: bool,
    /// The settings page as it stands: its tab, what is searched for, what is unfolded.
    settings: settings::Page,
    local_edit: Option<LocalEdit>,
    /// A big download waiting to be confirmed: the page's key, its title, its songs.
    download_ask: Option<(String, String, Vec<Track>)>,
    /// Pre-flight modal for exporting the current playlist to a portable folder.
    export_ask: Option<ExportAsk>,
    /// True while the OS folder picker for a playlist export is open (prevents double-start).
    export_picking: bool,
    /// Active background portable playlist export job, if any.
    export_job: Option<ExportJob>,
    /// A playlist's one file being made or opened (see `views::parcel`).
    parcel: views::parcel::Parcel,
    /// What is asked about a saved theme now (see `views::studio`).
    studio: views::studio::Studio,
    /// The clicks on the logo, five of which are Party Mode (see `hue::Clicks`).
    logo_clicks: hue::Clicks,
    /// How the listener's own picture moves with the music now (see `react`).
    body: react::Body,
    /// What the shared playlist's songs known by name may be (see `views::suggest`).
    suggest: views::suggest::Suggest,
    /// Metadata for the latest export completion toast ("Open folder" / Original fallback).
    export_notice: Option<ExportNotice>,
    /// Persisted unfinished playlist folder export (for 1-click "Continue export").
    pending_export: Option<export::PendingExport>,
    /// Cached `(visit, track_count, target_dir, format, dir_exists, existing_count)` for
    /// `pending_export` computed off the UI thread so we never stat disk on the UI thread.
    pending_export_seen: Option<(u64, usize, std::path::PathBuf, export::Format, bool, usize)>,
    /// In-flight background check key `(visit, track_count, target_dir, format)` for `pending_export`.
    pending_export_checking: Option<(u64, usize, std::path::PathBuf, export::Format)>,
    /// The page's songs that couldn't be downloaded are listed, with why (its
    /// Download button opens it).
    download_fails: bool,
    /// The search page asking YouTube for more results, by its id.
    searching_more: Option<u64>,
    /// "Save to": the song whose places are being picked (see `saveto`).
    save_to: Option<saveto::SaveTo>,
    /// Lyrics for the song with this key (see `lyric_key`); `None` while they are
    /// being fetched.
    lyrics: Option<(String, Option<Vec<lyrics::Line>>)>,
    /// Songs' music videos with no words timed to them (by `lyric_key`): under their
    /// own sound the record's words show, followed through `video::song_clock`.
    lyric_video_none: std::collections::HashSet<String>,
    /// Songs (by uri) whose record's words came without times, among those whose
    /// video is in several pieces (see `record_words_untimed`).
    lyric_untimed: std::collections::HashSet<String>,
    /// The lyrics of the last songs played or coming next, fetched as they play so
    /// that opening them is instant, and what is still on its way.
    lyric_kept: std::collections::VecDeque<(String, Vec<lyrics::Line>, Vec<(u32, String)>)>,
    lyric_asked: std::collections::HashSet<String>,
    /// The second of the song `lyrics_ahead` last looked at the next one in.
    lyric_second: u32,
    /// Every word heard in the video playing and when, for lighting lyrics word by word.
    lyric_heard: Vec<(u32, String)>,
    /// Genius's notes on the song whose lyrics show, by its uri (see `want_notes`), and
    /// the song they were last asked for.
    lyric_notes: Option<(String, std::sync::Arc<Vec<genius::Note>>)>,
    notes_asked: String,
    hearing: Option<Hearing>,
    /// The listening log as last read (None: to be read again), what the stats page
    /// shows of it (see `stats::Board`), and which span of it.
    stats: Option<std::rc::Rc<Vec<stats::Play>>>,
    stats_sum: stats::Board,
    /// A place among the page's spans, or a year (2024) for that year alone.
    stats_span: u16,
    stats_looks: stats::Looks,
    stats_looking: bool,
    /// The day opened on the stats page, and which rankings are shown in full.
    stats_day: Option<i64>,
    stats_more: u8,
    /// Which of the stats page's four figures is opened into its list: 0 none, 1 every
    /// listen, 2 every song, 3 every artist, 4 the days listened.
    stats_open: u8,
    /// The opened day was opened from below its list: scroll up to it once it is drawn.
    stats_jump: bool,
    /// The latest click on the stats page that is being looked up (see `App::stats_find`).
    stats_find: u64,
    /// The next stretch of a page that grows (the Dig, a radio) is being fetched.
    growing: bool,
    /// An artist's page shows all ten of the popular songs, not the first five.
    popular_all: bool,
    /// The next stretch of an opened row of releases is being fetched.
    releases_loading: bool,
    /// The last stretch asked for came back empty: it is not asked for again unasked.
    dry: bool,
    /// The SoundCloud profile's rows in the library, and whether they were asked for.
    sc_cards: Vec<Card>,
    sc_asked: bool,
    /// The lyric line last scrolled to.
    lyric_at: usize,
    /// The chapter the side panel last scrolled to.
    chapter_at: usize,
    /// Facts about the song that is playing, filled in as they are found.
    facts: Option<(String, Facts)>,
    /// Chapter markers of the YouTube video that is playing (uri, chapters).
    chapters: Option<(String, Vec<(u32, String)>)>,
    viz: Option<viz::Viz>,
    /// Since when no visualiser has been shown: it is let go of after a while.
    viz_idle: Option<Instant>,
    viz_style: u8,
    /// The player bar's visualiser (see `Config::bar_viz`).
    bar_viz: u8,
    eq_on: bool,
    /// Each equaliser band's gain in dB.
    eq: [f32; 10],
    /// The equaliser changed and is not saved yet.
    eq_dirty: bool,
    /// Which list is unfolded on the settings page.
    unfolded: settings::Unfolded,
    /// This frame's spectrum (bass first) and its peak markers, shared by every
    /// place that draws one.
    spectrum: Vec<f32>,
    spectrum_peaks: Vec<f32>,
    show_lyrics: bool,
    /// How the sung line is lit (see `Config::lyric_words`).
    lyric_words: u8,
    /// How hard the bass is hitting right now (0 to 1), for the background glow.
    pulse: f32,
    /// The visualiser's beat, from 1 as a kick lands down to 0.
    beat: f32,
    /// The big visualiser: Now Playing's, which the visualiser across the app is too,
    /// wherever it is (see `paint_wide_viz`).
    flow: flow::Flow,
    /// The colours of the glow behind Now Playing and of the player bar's visualiser.
    glow_tint: flow::Tinting,
    bar_tint: flow::Tinting,
    /// The player bar's visualiser, and what it hears.
    bar_drawn: barviz::BarViz,
    /// Where what stands over it is.
    bar_words: Vec<barviz::Over>,
    bar_ear: ear::Ear,
    /// Where Now Playing last drew its visualiser (None while it drew none), for the
    /// visualiser across the app to come in onto and open out from.
    np_viz_at: Option<egui::Rect>,
    /// Where Now Playing's visualiser strip last was, kept while Theater gives it no
    /// place: the visualiser eases out of it into the window and back into it.
    np_strip: Option<egui::Rect>,
    /// Whether Now Playing last drew in Theater (the video big, no strip): there the
    /// visualiser lies behind the whole window instead (see `paint_wide_viz`).
    np_theater: bool,
    /// How far into Theater's backdrop the visualiser is this frame, 0 to 1, eased
    /// (see `paint_wide_viz`): until it is 0, Now Playing leaves its strip to it.
    wide_theater: f32,
    /// The look the visualiser across the app was last drawn in: turned Off, it fades
    /// out in it (see `paint_wide_viz`).
    wide_look: u8,
    /// The visualiser across the app (`Config::viz_wide`).
    viz_wide: bool,
    /// The settings' preview of the visualiser, one of its own so no other
    /// moves on twice in a frame, and whether it was drawn last frame (so the sound
    /// is read for it).
    flow_preview: flow::Flow,
    viz_previewed: bool,
    search: String,
    /// The search box's words as last changed, and when: after a pause in typing they
    /// are searched for in the background (`search_ahead`).
    typed: Option<(String, Instant)>,
    filter: String,
    /// The side panel (the queue, or the party): open, folded to its covers, or put away;
    /// how wide it is open; whether it was never touched, and waits for a first song;
    /// its edge being dragged; and it sliding from one to another (see `views::side`).
    side: fluid::Side,
    side_w: f32,
    side_waits: bool,
    side_pane: split::SplitPaneController,
    /// The side panel was asked for on a window too narrow for it beside the page: it
    /// shows as a drawer over the page there. Never on its own (see `views::queue_as`).
    queue_drawer: bool,
    /// What the panel was when that was asked for, and is again once the drawer is shut.
    drawer_from: fluid::Side,
    /// The window is too narrow for even the library's covers beside the page (as last
    /// drawn): it opens over the page, and `lib_drawer` is it asked for there.
    lib_over: bool,
    lib_drawer: bool,
    /// The window is too narrow for the side panel beside the page (as last drawn).
    queue_narrow: bool,
    /// Out of a party, the side panel shows how to start one in place of the queue: the party
    /// button in the player bar opens it, the Queue button goes back. (In one the panel is
    /// the party's, its queue within it: see `views::party`.)
    side_party: bool,
    /// The party's panel is on its chat (see `views::chat`), not its queue.
    side_chat: bool,
    /// The party's panel shows its host's settings (who controls, who the link lets in)
    /// in place of all else: opened from its menu, closed by its back arrow.
    party_settings: bool,
    /// What the side panel was when the party was opened in it: closing the party goes
    /// back to that.
    side_before_party: fluid::Side,
    /// The queue song being dragged to a new place: its place among those to come.
    queue_drag: Option<usize>,
    /// The song of the playlist open being dragged to a new place in it: its row.
    list_drag: Option<usize>,
    /// A song among those to come was just played from the queue: the list goes back to
    /// its top at its next showing, where what now comes next is. Once: scrolling it,
    /// taking a song out or moving one never asks for it (see `queue_ui`).
    queue_to_top: bool,
    /// The library row being dragged to a place among the pins (see `pinned`).
    lib_drag: Option<pinned::Pin>,
    /// A playlist's name being changed where it is, at the top of its page: the visit
    /// to that page, what is typed, and whether the field is yet to take the keys.
    title_edit: Option<(u64, String, bool)>,
    /// Recent's sections folded shut ("Yesterday", "Earlier"…), for this session.
    recent_folded: std::collections::HashSet<&'static str>,
    /// The visit a search's tabs were chosen on, what kind of thing it shows (0 All,
    /// 1 Songs, 2 Artists, 3 Albums, 4 Playlists, 5 Library) and from where (0 All,
    /// 1 Spotify or the catalogue, 2 YouTube, 3 SoundCloud, 4 Local): a new search
    /// starts on All and All.
    search_tab: (u64, u8, u8),
    /// The songs beside a search's top result, and what they were worked out from
    /// (`search::top_songs_key`).
    search_top: (u64, Vec<Track>),
    /// The keyboard shortcut sheet is open (Ctrl+/).
    shortcuts: bool,
    /// noobify in Windows' media panel; None until the window exists, or if it can't be.
    panel: Option<panel::Panel>,
    panel_tried: bool,
    /// Side panel tab: 0 queue, 1 suggestions, 2 recently played.
    queue_tab: usize,
    /// Counts the pages opened, and the side panel's tabs shown: each list is scrolled
    /// by its own id, so a page or tab always opens at its top (egui would otherwise
    /// keep the last one's place, the areas being in the same spot).
    visit: u64,
    side_visit: u64,
    /// Songs like the one playing (its uri, then the songs; None while loading).
    suggested: Option<(String, Option<Vec<Track>>)>,
    volume: f32,
    /// The volume to return to when un-muting.
    muted: Option<f32>,
    /// Fraction of the song the user is dragging the seek bar to.
    seeking: Option<f32>,
    backdrop: Option<surface::Shown>,
    /// The backdrop before a change of wallpaper or theme (None: it had no picture), fading
    /// out, since when, and how solid it had got to when put away. And whether there has
    /// been a theme at all: the first is no change.
    backdrop_was: Option<(Option<surface::Shown>, Instant, f32)>,
    dressed: bool,
    /// A video wallpaper playing (see `wallpaper`): its newest picture, that picture's
    /// number, and when it first showed (it fades in over the still one).
    moving: Option<(egui::TextureHandle, u64, Instant)>,
    /// The playing song's blurred cover, shown instead of the wallpaper once a song
    /// has played, and the song it was last asked for.
    cover_fade: cover_fade::CoverFade,
    art_for: String,
    /// The sharpest cover found for a song: (song uri, image url).
    big_art: Option<(String, String)>,
    /// Show music videos in Now Playing when the song has one.
    video_on: bool,
    /// Theater and the video's share of the width (see `config`).
    theater: bool,
    video_share: f32,
    /// Music videos and visualisers only while the window has the focus (see `Config`).
    video_focus: bool,
    /// The music video fills the screen (see `video_full_ui`).
    video_full: bool,
    /// Whether any `egui::Popup` was open at the start of this frame (guards Esc from
    /// double-acting on the exact frame a popup closes inside a panel).
    popup_was_open: bool,
    calm: bool,
    /// The official music video of each song (by uri), if it has one that can be shown
    /// in step with it, as far as it is known (see `video::Retries`).
    video_kind: video::Retries,
    /// The song switched to another version, whose video is asked about afresh once
    /// the new audio plays; and whether the switch was seen to begin.
    rematched: Option<(String, bool)>,
    /// The song (by uri) asked to switch to its video's own sound (true) or back to
    /// the record's, until it has: asked once (see `revoice`).
    revoicing: Option<(String, bool)>,
    /// The player's count of switches let go and songs started, as last seen (see
    /// `State::revoices`): when it moves on, `revoicing` is no longer on its way.
    revoice_seen: u64,
    /// Since when the window has been focused on the music video (see `video::dwell`).
    focus_since: Option<Instant>,
    /// What decides this frame whether the video is watched and its sound may come in
    /// (see `video::gate`, and `gate_video`, which sets it first thing each frame).
    gate_in: video::GateInput,
    /// The video on screen: its id, the decoder, and the picture last shown.
    video: Option<(String, video::Video, Option<egui::TextureHandle>)>,
    /// Whether the video on screen, failed, was opened once more for its song (see
    /// `video::reopen`).
    video_reopen: video::Reopen,
    /// Offline mode with made-up data, for working on the look.
    demo: bool,
    /// The tour of noobify, while it is open (see `tour`).
    tour: Option<tour::Tour>,
}

/// Records why noobify died in crash.log in the settings folder, and with `tell` says
/// so in a message box. There is no console, so without this a failed start is only a
/// window that never appears. (A crash is told of by `crash::panicked`.)
fn report_fatal(what: &str, tell: bool) {
    crash::log(what);
    if tell {
        message_box::alert(&format!("{what}\n\nThis was saved to {}", config::dir().join("crash.log").display()));
    }
}

/// Whether noobify.exe was opened straight out of the zip: Windows then unpacks the
/// program alone into the temporary folder, without its tools and settings beside it.
///
/// Windows only. Elsewhere running from the temporary folder is ordinary and nothing
/// is missing: macOS runs an app it hasn't cleared yet from a copy it makes there
/// (App Translocation, the tools in the app's own Resources), and on Linux a program
/// may simply be kept there.
#[cfg(windows)]
fn started_inside_zip() -> bool {
    let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) else { return false };
    let Ok(temp) = std::fs::canonicalize(std::env::temp_dir()) else { return false };
    inside_zip(&exe, &temp)
}

/// Whether a program at `exe` was opened straight out of a zip, `temp` being the
/// temporary folder: in it, with no tools beside it. Never so off Windows.
#[cfg(any(windows, test))]
fn inside_zip(exe: &std::path::Path, temp: &std::path::Path) -> bool {
    cfg!(windows) && exe.starts_with(temp) && !exe.with_file_name("tools").is_dir()
}

#[cfg(test)]
mod inside_zip_tests {
    /// A program run from the temporary folder with no tools beside it is one opened
    /// out of a zip on Windows only. On macOS (an app translocated by Gatekeeper) and
    /// Linux it is a start like any other, and noobify must not quit over it.
    #[test]
    fn only_windows_takes_the_temporary_folder_for_a_zip() {
        let temp = std::env::temp_dir().join(format!("noobify-inside-zip-{}", std::process::id()));
        // (As macOS lays a translocated app out: the tools not beside the program.)
        let folder = temp.join("AppTranslocation").join("0000").join("d").join("Noobify.app").join("Contents").join("MacOS");
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("noobify");
        assert!(exe.starts_with(&temp) && !exe.with_file_name("tools").is_dir());
        assert_eq!(super::inside_zip(&exe, &temp), cfg!(windows));
        // With its tools beside it, it is whole: never a zip, on Windows either.
        std::fs::create_dir_all(folder.join("tools")).unwrap();
        assert!(!super::inside_zip(&exe, &temp));
        // Nor anywhere outside the temporary folder.
        assert!(!super::inside_zip(std::path::Path::new("somewhere").join("noobify").as_path(), &temp));
        let _ = std::fs::remove_dir_all(&temp);
    }
}

/// Ends every other running copy of this very noobify.exe (the same file, so never
/// another install or anything else), and waits for them to be gone. How many it ended.
fn close_others() -> usize {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
        use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject};
        let Ok(me) = std::env::current_exe().and_then(std::fs::canonicalize) else { return 0 };
        let mut ids = vec![0u32; 4096];
        let mut got = 0u32;
        if K32EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut got) == 0 {
            return 0;
        }
        let mut ended = 0;
        for &id in &ids[..got as usize / 4] {
            if id == 0 || id == GetCurrentProcessId() {
                continue;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, id);
            if process.is_null() {
                continue;
            }
            let mut name = vec![0u16; 1024];
            let mut len = name.len() as u32;
            let path = (QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut len) != 0).then(|| std::path::PathBuf::from(String::from_utf16_lossy(&name[..len as usize])));
            if path.and_then(|p| std::fs::canonicalize(p).ok()).is_some_and(|p| p == me) && TerminateProcess(process, 1) != 0 {
                WaitForSingleObject(process, 3000);
                ended += 1;
            }
            CloseHandle(process);
        }
        ended
    }
    #[cfg(not(windows))]
    0
}

/// Whether a noobify is running already. Claims the name for this one if not; the
/// claim lasts as long as the program does.
fn already_running() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        let name: Vec<u16> = "Local\\noobify-is-running".encode_utf16().chain([0]).collect();
        windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    }
    // macOS, Linux: a lock on a file in the settings folder, which the system lets go
    // of when the program ends, however it ends. (When the file can't be made or
    // locked for any other reason, this one is taken to be the only one.)
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        static CLAIM: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();
        let dir = config::dir();
        let _ = std::fs::create_dir_all(&dir);
        let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("running.lock")) else { return false };
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            let _ = CLAIM.set(file);
            return false;
        }
        std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock
    }
    #[cfg(not(any(windows, unix)))]
    false
}

/// What is said when a noobify is running but stuck and this one could not close it:
/// how to close it by hand on the system `os` (`std::env::consts::OS`), each in its
/// own words. (Task Manager and noobify.exe are Windows' alone.)
fn stuck_words(os: &str) -> String {
    match os {
        "windows" => "noobify couldn't close the one that's stuck.\n\nClose noobify.exe in Task Manager (Ctrl+Shift+Esc, then End task), and start noobify again.".to_owned(),
        "macos" => "noobify is already open, but it isn't responding.\n\nClose it in Force Quit Applications (Option+Command+Esc, then Force Quit), and start noobify again.".to_owned(),
        _ => "noobify is already open, but it isn't responding.\n\nEnd it in your system monitor, or in a terminal with: pkill -x noobify\nThen start noobify again.".to_owned(),
    }
}

#[cfg(test)]
mod stuck_tests {
    /// How to close a noobify that is stuck is said in the system's own words: Task
    /// Manager and noobify.exe on Windows alone (macOS and Linux were told of them too).
    #[test]
    fn closing_a_stuck_noobify_is_said_for_each_system() {
        let windows = super::stuck_words("windows");
        assert!(windows.contains("Task Manager") && windows.contains("noobify.exe") && windows.contains("Ctrl+Shift+Esc"));
        let mac = super::stuck_words("macos");
        assert!(mac.contains("Force Quit") && mac.contains("Option+Command+Esc"), "{mac}");
        let linux = super::stuck_words("linux");
        assert!(linux.contains("pkill -x noobify") && linux.contains("system monitor"), "{linux}");
        for other in [mac, linux, super::stuck_words("freebsd")] {
            assert!(!other.contains("Task Manager") && !other.contains(".exe") && !other.contains("Ctrl+Shift+Esc"), "{other}");
            assert!(other.contains("isn't responding") && other.contains("start noobify again"), "{other}");
        }
        // (The one for this system is one of them.)
        assert!(!super::stuck_words(std::env::consts::OS).is_empty());
    }
}

fn main() -> eframe::Result {
    procs::join();
    // (macOS: links are handed over as events, the first as noobify starts.)
    link::hear();
    // A crash on the main thread closes noobify, so it is announced; one in a
    // background task is only written down.
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        crash::panicked(info);
    }));
    if let Some(most) = crate::args::all().skip_while(|a| a != "--probe-lyrics").nth(1) {
        return Ok(probe::lyrics(most.parse().unwrap_or(20)));
    }
    if let Some(out) = crate::args::all().skip_while(|a| a != "--bank-report").nth(1) {
        return Ok(probe::bank_report(&out));
    }
    if crate::args::all().any(|a| a == "--probe-library") {
        return Ok(probe::library());
    }
    if crate::args::all().any(|a| a == "--probe-sync") {
        return Ok(probe::sync());
    }
    if crate::args::all().any(|a| a == "--probe-session") {
        return Ok(probe::session());
    }
    if crate::args::all().any(|a| a == "--probe") {
        probe::run();
        return Ok(());
    }
    // (`--trace` only: librespot's warnings and errors go to trace.log too.)
    spotify_log::install();
    // `--offscreen` keeps a test run out of the way: off the desktop, never focused,
    // not on the taskbar. It can still be captured.
    let offscreen = crate::args::all().any(|a| a == "--offscreen");
    // (Windows only: see `started_inside_zip`.)
    #[cfg(windows)]
    if started_inside_zip() {
        message_box::alert("noobify was opened from inside the zip file, so the rest of it is missing.\n\nExtract the whole Noobify folder first (right-click the zip, Extract All), then run noobify.exe from the extracted folder.");
        return Ok(());
    }
    // Two at once would share one settings folder and overwrite each other's saves.
    // A test run off-screen is left alone, so it can run beside the real one.
    // One that is running but stuck (its window gone or frozen) would otherwise swallow
    // every start: it is offered to be closed, and this one carries on.
    let running = !crate::offscreen() && already_running();
    if running && !remote::show_running() {
        // (Asked on Windows alone: elsewhere there is no box to ask in, and no closing
        // the other one from here, so how to close it is said at once.)
        if cfg!(windows) && !message_box::ask("noobify is already open, but it isn't responding.\n\nClose it and start noobify again?") {
            return Ok(());
        }
        if close_others() == 0 {
            message_box::alert(&stuck_words(std::env::consts::OS));
            return Ok(());
        }
        crash::closed_by_choice();
    } else if running {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: if offscreen {
            egui::ViewportBuilder::default().with_position([-6000.0, -6000.0]).with_active(false).with_taskbar(false)
        } else if crate::offscreen() {
            egui::ViewportBuilder::default().with_active(false)
        } else if let Some(at) = pin::start_at() {
            // A pinned window opens where it was left.
            egui::ViewportBuilder::default().with_position(at)
        } else {
            egui::ViewportBuilder::default()
        }
            .with_title("noobify")
            // The app draws its own title bar: the top bar moves the window and holds its buttons.
            .with_decorations(false)
            .with_icon(theme::icon(theme::pal()))
            // See-through where it is drawn so, for the Clear theme's glass and the
            // overlay: only a window opened so can be (the overlay's goes by this one's),
            // and every theme but Clear draws this one solid.
            .with_transparent(true)
            .with_inner_size(start_size())

            .with_min_inner_size(scale::LEAST),
        ..Default::default()
    };
    if config::load().dig_list == 0 {
        config::update(|c| (c.dig.mode, c.dig_list) = (if c.dig.mode == 0 { 1 } else { c.dig.mode }, 1));
    }
    if config::load().bar_viz == 0 {
        config::update(|c| c.bar_viz = if c.viz_in_bar { 1 } else { 3 });
    }
    // The Discord status starts on from 0.3.5, also for those who had never touched it.
    // Music videos start on from 0.3.5, also for those who had never touched them.
    if config::load().video_rev == 0 {
        config::update(|c| (c.video, c.video_rev) = (true, 1));
    }
    if config::load().discord_rev == 0 {
        config::update(|c| (c.discord, c.discord_rev) = (true, 1));
    }
    // The visualiser across the app starts on from beta.20, once (see `viz_wide_once`).
    if config::load().viz_wide_rev == 0 {
        config::update(config::viz_wide_once);
    }
    if config::load().font_list == 0 {
        config::update(|c| (c.font, c.font_list) = (if c.font == 3 { 1 } else { c.font }, 1));
    }
    if config::load().theme_list < 2 {
        config::update(|c| {
            (c.theme, c.theme_list) = (theme::migrated(c.theme, c.theme_list), 2);
            config::settle_theme(c);
        });
    }
    themes::shelve_kept();
    let settings = config::load();
    hue::set(settings.color_motion);
    hue::set_party(settings.party_mode);
    eq::set(settings.eq_on, &settings.eq);
    vibe::ON.store(settings.drift, std::sync::atomic::Ordering::Relaxed);
    vibe::keep(&settings.viz_vibe);
    wallpaper::MOVING.store(settings.moving_wallpaper, std::sync::atomic::Ordering::Relaxed);
    wallpaper::BEAT.store(settings.wallpaper_beat, std::sync::atomic::Ordering::Relaxed);
    output::EXTRA_DELAY_MS.store(settings.sound_delay, std::sync::atomic::Ordering::Relaxed);
    player::set_crossfade(settings.crossfade_secs);
    player::set_crossfade_mode(settings.crossfade_mode);
    player::set_flow_shuffle(settings.flow_shuffle);
    output::choose_device(&settings.output_device);
    crate::pool::spawn(|| {
        youtube::prune_kept();
        // Lyrics of songs not played in six months (each read marks its file used).
        let half_year = std::time::Duration::from_secs(182 * 86_400);
        for entry in std::fs::read_dir(config::dir().join("lyrics")).into_iter().flatten().flatten() {
            if entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > half_year) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    });
    // A video left behind by a run that was cut short.
    let _ = std::fs::remove_dir_all(config::dir().join("video"));
    // Back from an update in a listening party: back into it (before the party's recap
    // is read, which waits for that).
    along::rejoin_read();
    crash::begin();
    let run = eframe::run_native("noobify", options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    if let Err(e) = &run {
        report_fatal(&format!("noobify could not open its window: {e}\n\nThis is often a graphics driver without OpenGL 2.0 or newer: a virtual machine, Remote Desktop, or a missing driver."), true);
    }
    // (The window told it already, unless it never opened.)
    crash::ended();
    overlay::tray::closing();
    // What played in the party so far is written down, for its recap on the next start;
    // and a listening party hosted here carries on without this noobify, at once.
    party_log::closing();
    along::closing();
    // (A playlist file being made or opened stops, and takes away what it had begun.)
    views::parcel::closing();
    // The phone's song copy: the port let go of, its announcement taken back.
    lan_server::closing();
    // The window is closed and everything is saved: the moment to hand over to setup.
    update::finish();
    run
}

/// The window's size at launch. `--size 860x540` sets it, for looking at the layout
/// at a given size.
fn start_size() -> [f32; 2] {
    let asked = crate::args::all().skip_while(|a| a != "--size").nth(1);
    let parsed = asked.as_deref().and_then(|s| s.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]));
    parsed.unwrap_or([1280.0, 800.0])
}

/// A name typed for a saved song without the ending of a kind of audio, in any case.
fn without_ending(typed: &str) -> &str {
    let ending = |(_, e): &(&str, &str)| ["mp3", "wav", "opus", "m4a"].iter().any(|k| e.eq_ignore_ascii_case(k));
    typed.rsplit_once('.').filter(ending).map_or(typed, |(name, _)| name)
}

#[cfg(test)]
#[test]
fn a_typed_name_loses_its_ending_whatever_letters_it_has() {
    for (typed, name) in [("Song.mp3", "Song"), ("Song.MP3", "Song"), ("İİİ.Opus", "İİİ"), ("ẞİ.m4a", "ẞİ"), ("a.b.wav", "a.b"), ("Song", "Song"), ("Vol. 2", "Vol. 2"), ("日本.flac", "日本.flac"), ("İ", "İ"), (".mp3", "")] {
        assert_eq!(without_ending(typed), name, "{typed}");
    }
}

/// Where a song's lyrics are kept.
fn lyrics_file(uri: &str) -> std::path::PathBuf {
    let hash = crate::hash::fnv1a64(uri.bytes());
    config::dir().join("lyrics").join(format!("{hash:016x}.json"))
}

/// What lyrics timed to a song's music video are known by, after the song's uri.
pub(crate) const LYRICS_ON_VIDEO: char = '\u{1}';

/// What a song's lyrics are known by while they are shown, kept and asked for: the
/// song's uri, and for those timed to its music video's captions (`on_video`, by its
/// id) that too, since they run on the video's clock.
pub(crate) fn lyric_key(uri: &str, on_video: Option<&str>) -> String {
    match on_video {
        Some(id) => format!("{uri}{LYRICS_ON_VIDEO}{id}"),
        None => uri.to_owned(),
    }
}

/// Applies an arriving `Msg::Lyrics` to UI lyric state and caches.
///
/// Returns `true` when `keep` was set (cached in `lyric_kept`), or `false` when the
/// caller should record `uri` in `LYRICS_LATELY` to back off transient retries.
///
/// Races guarded against:
/// - A late video-keyed arrival (`song\u{1}vid`) after `voiced_id` is no longer
///   `Some(vid)` or the track changed is cached when `keep` is true, but NEVER
///   overwrites the active record-clock display (nor already-timed record lyrics).
/// - A transient/unsure empty video-caption lookup (`!keep`) NEVER poisons
///   `lyric_video_none`.
#[allow(clippy::too_many_arguments)]
fn apply_lyrics_msg(
    current_uri: Option<&str>,
    voiced_id: Option<&str>,
    uri: String,
    lines: Vec<lyrics::Line>,
    heard: Vec<(u32, String)>,
    keep: bool,
    lyrics_shown: &mut Option<(String, Option<Vec<lyrics::Line>>)>,
    lyric_heard: &mut Vec<(u32, String)>,
    lyric_at: &mut usize,
    lyric_asked: &mut std::collections::HashSet<String>,
    lyric_kept: &mut std::collections::VecDeque<(String, Vec<lyrics::Line>, Vec<(u32, String)>)>,
    lyric_video_none: &mut std::collections::HashSet<String>,
) -> bool {
    lyric_asked.remove(&uri);
    let show_now = if let Some((song, vid)) = uri.split_once(LYRICS_ON_VIDEO) {
        if lines.is_empty() {
            if keep {
                lyric_video_none.insert(uri.clone());
            }
            false
        } else {
            let still_voiced = current_uri == Some(song) && voiced_id == Some(vid);
            let record_already_timed = lyrics_shown
                .as_ref()
                .is_some_and(|(k, shown)| k == song && shown.as_ref().is_some_and(|ls| ls.iter().any(|l| l.0.is_some())));
            still_voiced && !record_already_timed && lyrics_shown.as_ref().is_some_and(|(k, _)| k == song || *k == uri)
        }
    } else {
        lyrics_shown.as_ref().is_some_and(|(u, _)| *u == uri)
    };
    if show_now {
        *lyric_heard = heard.clone();
        *lyrics_shown = Some((uri.clone(), Some(lines.clone())));
        *lyric_at = usize::MAX;
    }
    if !keep {
        return false;
    }
    lyric_kept.retain(|(u, ..)| *u != uri);
    lyric_kept.push_front((uri, lines, heard));
    lyric_kept.truncate(20);
    true
}

/// Where a song's lyrics are kept, for the audio it plays from (the YouTube upload
/// matched to it), since words timed to one upload are out of step with another.
fn lyrics_key_file(track: &Track) -> std::path::PathBuf {
    let audio = youtube::matched_id(track).unwrap_or_default();
    lyrics_file(&format!("{} {audio}", track.uri))
}

/// The words kept for `track` as it is heard here, if any are (none: "it has none" is
/// kept too, and is an empty answer).
pub(crate) fn lyrics_on_disk(track: &Track) -> Option<Vec<lyrics::Line>> {
    let kept = std::fs::read(lyrics_key_file(track)).ok()?;
    serde_json::from_slice::<(u64, Vec<lyrics::Line>, Vec<(u32, String)>)>(&kept).ok().map(|(_, lines, _)| lines)
}

/// Removes cached on-disk lyrics files for `track` (both its record/upload key and,
/// when `voiced` is `Some(id)`, its video-caption key) so "Wrong lyrics?" re-fetches
/// fresh lyrics instead of reloading the cached file on the next frame.
pub(crate) fn forget_kept_lyrics(track: &Track, voiced: Option<&str>) {
    let remove = |path: std::path::PathBuf| {
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                trace(&format!("lyrics: couldn't remove {}: {e}", path.display()));
            }
        }
    };
    remove(lyrics_key_file(track));
    if let Some(id) = voiced {
        remove(lyrics_file(&format!("{} video:{id}", track.uri)));
    }
}

fn history_file() -> std::path::PathBuf {
    config::dir().join("history.json")
}

/// What was played lately, for the Recent tab (see `note_played`).
static HISTORY: store::Store<Vec<(u64, jump::Heard)>> = store::Store::new(history_file, "what you played lately");

/// What was played lately (the Recent tab's), newest first, with when (seconds since 1970).
pub(crate) fn played_lately() -> Vec<(u64, jump::Heard)> {
    HISTORY.read(Vec::clone)
}

/// Goes with a page's loader, and says the page is done (as failed) if the loader goes
/// without saying so itself: a page queued and then let go of without being loaded, or
/// one whose loader died. Otherwise the page waits on it, spinning, for good.
struct PageDone(Option<(std::sync::mpsc::Sender<Msg>, egui::Context, u64)>);

impl PageDone {
    /// The loader said it was done itself.
    fn said(&mut self) {
        self.0 = None;
    }

    /// What a panic said, as the reason a page couldn't be loaded.
    fn why(panic: &(dyn std::any::Any + Send)) -> String {
        let said = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
        trace(&format!("page loader panicked: {said}"));
        format!("Something went wrong loading this page ({said}). Try again.")
    }
}

impl Drop for PageDone {
    fn drop(&mut self) {
        if let Some((tx, ctx, id)) = self.0.take() {
            let _ = tx.send(Msg::Done(id, Err("This page stopped loading before it was done. Try again.".into())));
            ctx.request_repaint();
        }
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The first credited artist of a song, for telling artists apart.
fn lead_artist(t: &Track) -> String {
    t.artists.split([',', '&']).next().unwrap_or_default().trim().to_lowercase()
}

/// Songs like `track` that the listener has most likely not heard.
///
/// What Spotify and YouTube call "similar" is mostly the same few hits. So this goes
/// one step further out (songs similar to the less obvious similar songs), leaves out
/// everything already liked, saved or recently played, gives each artist one song,
/// and puts artists the listener does not have in their library first.
/// Songs Last.fm's listeners play alongside this one, each found on YouTube so it can
/// be played; songs by similar artists when the song itself is not known there.
/// Nothing unless a Last.fm API key is saved.
fn lastfm_similar(track: &Track) -> Vec<Track> {
    if !lastfm::ready() {
        return Vec::new();
    }
    let (artist, title, _) = lyrics::wanted(track);
    let mut wanted: Vec<String> = lastfm::similar_tracks(&artist, &title, 12).into_iter().map(|(a, t)| format!("{a} {t}")).collect();
    if wanted.is_empty() {
        wanted = lastfm::similar_artists(&artist, 6);
    }
    crate::pool::scope(|s| {
        let jobs: Vec<_> = wanted.iter().take(8).map(|q| s.spawn(move || youtube::search_counted(q).into_iter().next().map(|(t, _)| t))).collect();
        jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
    })
}

fn discover(track: &Track, player: &PlayerHandle, heard: &[Track]) -> Vec<Track> {
    let similar = |t: &Track| -> Vec<Track> {
        dig::similar_for(t, |t| player.radio(&t.uri).unwrap_or_default())
    };
    let allowed_mods = dig::track_modifiers(track);
    // What the listener already has: liked songs (the copy kept from the last visit),
    // songs saved from YouTube, and what was played lately.
    let liked: Vec<Track> = snapshot_file(&Nav::Liked)
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| serde_json::from_value(v["tracks"].clone()).ok())
        .unwrap_or_default();
    let saved = youtube::saved();
    let own = || liked.iter().chain(&saved).chain(heard);
    let known_songs: std::collections::HashSet<&str> = own().map(|t| t.uri.as_str()).collect();
    let known_keys: std::collections::HashSet<String> = own().map(taste::song_key).filter(|k| !k.starts_with('|') && !k.ends_with('|')).collect();
    let known_artists: std::collections::HashSet<String> = own().map(lead_artist).chain([lead_artist(track)]).collect();
    let seed_key = taste::song_key(track);

    // Two ways out from this song at once: what plays after it, and songs by the
    // artists that sit next to this one.
    let turn = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as usize);
    let (mut near, dug) = crate::pool::scope(|s| {
        let dug = s.spawn(|| catalog::around(track, turn).1);
        let also = s.spawn(|| lastfm_similar(track));
        let mut near = similar(track);
        // What Last.fm's listeners play alongside takes every other place near the top.
        for (i, t) in also.join().unwrap_or_default().into_iter().enumerate() {
            if !dig::strays_modifier_allowed(&allowed_mods, &t) && !near.iter().any(|n| n.uri == t.uri) {
                near.insert((i * 2 + 1).min(near.len()), t);
            }
        }
        (near, dug.join().unwrap_or_default())
    });
    near.truncate(60);
    // Step outwards from two of the similar songs by artists new to the listener; a
    // different pair each time, so "refresh" really finds a different batch.
    let fresh: Vec<&Track> = near.iter().filter(|t| !known_artists.contains(&lead_artist(t))).collect();
    let seeds: Vec<Track> = (0..fresh.len().min(2)).map(|i| fresh[(turn + i * fresh.len() / 2) % fresh.len()].clone()).collect();
    let far: Vec<Vec<Track>> = crate::pool::scope(|s| {
        let jobs: Vec<_> = seeds.iter().map(|seed| s.spawn(|| similar(seed))).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
    });
    // The plain similar songs first, then those a step further out, taking turns.
    let longest = far.iter().map(Vec::len).max().unwrap_or(0);
    let pool = near.iter().chain((0..longest).flat_map(|i| far.iter().filter_map(move |list| list.get(i))));
    let is_known = |t: &Track| {
        let k = taste::song_key(t);
        t.uri == track.uri || known_songs.contains(t.uri.as_str()) || (!k.starts_with('|') && !k.ends_with('|') && (k == seed_key || known_keys.contains(&k)))
    };
    let mut artists = std::collections::HashSet::new();
    let (mut new, mut familiar) = (Vec::new(), Vec::new());
    for t in pool {
        let artist = lead_artist(t);
        if is_known(t) || dig::unwanted(t) || dig::strays_modifier_allowed(&allowed_mods, t) || !artists.insert(artist.clone()) {
            continue;
        }
        if known_artists.contains(&artist) { familiar.push(t.clone()) } else { new.push(t.clone()) }
    }
    // A neighbouring artist's song and a similar one by a new artist take turns;
    // familiar artists come last, each softly re-ranked by continuous TasteModel affinity.
    let mut dug: Vec<Track> = dug
        .into_iter()
        .filter(|t| !is_known(t) && !dig::unwanted(t) && !dig::strays_modifier_allowed(&allowed_mods, t) && !new.iter().any(|n| n.uri == t.uri))
        .collect();
    let now = now_secs();
    taste::rerank(&mut dug, now);
    taste::rerank(&mut new, now);
    taste::rerank(&mut familiar, now);
    let mut out = Vec::new();
    let mut dug = dug.into_iter();
    for t in new {
        out.extend(dug.next());
        out.push(t);
    }
    out.extend(dug);
    out.extend(familiar);
    out.truncate(40);
    // The listener's share of YouTube and SoundCloud uploads, at no player check.
    blend::blend(track, out, blend::Surface::ForYou, &|t| is_known(t) || dig::strays_modifier_allowed(&allowed_mods, t) || artists.contains(&lead_artist(t)))
}

/// The page a song's artist link opens. A song's own artist, by their id; an upload's
/// artist who is whoever put it up, by their channel (`ArtistRef::Channel`: the catalogue's
/// page of an artist of that name is still preferred, when there is one, see `fetch`);
/// else the first artist, by name (see `artist_named`).
pub(crate) fn artist_page(t: &Track) -> Nav {
    if let Some(at) = youtube::channel_of(t) {
        return Nav::channel(Card { id: at, name: t.artists.clone(), sub: "Channel".into(), ..Default::default() });
    }
    // By id, the page is theirs whatever it is called meanwhile: the name their own
    // credit gives, else the first on the line. By name alone, the whole credit goes
    // on as it is: "Tyler, The Creator" is one artist and "Drake & 21 Savage" two, and
    // which is told only by looking (see `named_in`), never by where a comma falls.
    let name = if t.artist_id.is_empty() {
        t.artists.clone()
    } else {
        t.credits.iter().find(|(_, id)| *id == t.artist_id).map(|(name, _)| name.clone()).unwrap_or_else(|| t.artists.split(", ").next().unwrap_or_default().to_owned())
    };
    let card = Card { id: t.artist_id.clone(), name, sub: "Artist".into(), ..Default::default() };
    // Known by name alone: as a file of the listener's own or a Discogs record credits
    // them, which is where their page is put together from when nobody of that name
    // can be looked up (see `ArtistViewModel`).
    Nav::Artist(match () {
        _ if !card.id.is_empty() => ArtistRef::by_id(card),
        _ if local::is_local(&t.uri) => ArtistRef::Local(card),
        _ if discogs::is_found(&t.uri) => ArtistRef::Discogs(card),
        _ => ArtistRef::ByName(card),
    })
}

/// The artist a credit known only as words means, asking `find` for the artist of each
/// name it may mean (see `catalog::credited`: the whole credit first, then cut short at
/// each "," or "&" from the end back, less whoever it features), the first found. A
/// credit that is a channel's name ("DrakeVEVO", "Drake - Topic") is then read as the
/// artist's (`search::channel_name`): only after the name as written, which an artist
/// may really have.
fn named_in(credit: &str, find: impl Fn(&str) -> Option<Card>) -> Option<Card> {
    let mut names = catalog::credited(credit);
    for name in catalog::credited(search::channel_name(credit)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.iter().find_map(|name| find(name))
}

/// What a page kept from last time is (its label isn't kept with it), by how it was
/// opened. A channel's page that was put together with an artist's entry (see
/// `assemble`: it names a profile among its accounts) is that artist's page still, not
/// a channel's again until the fresh one arrives.
fn kept_label(nav: Option<&Nav>, page: &Page) -> &'static str {
    match nav {
        Some(Nav::Liked | Nav::Playlist(_)) => "playlist",
        Some(Nav::Album(_)) => "album",
        Some(Nav::Artist(ArtistRef::Channel(_))) if page.kin.iter().any(kinship::Member::profile) => "artist",
        Some(Nav::Artist(ArtistRef::Channel(_))) => "channel",
        Some(Nav::Artist(_)) => "artist",
        _ => "",
    }
}

/// The list a page is, when playing from it is starting that list (see
/// `App::page_source`): what kind, and the card that opens it again.
fn source_of(nav: &Nav, page: &Page) -> Option<(Kind, Card)> {
    // Its cover, or the page's, or else its first song's (a radio has none of its own).
    let art = |of: Option<&String>| of.or(page.art.as_ref()).cloned().or_else(|| page.tracks.iter().find_map(|t| t.art_big.clone().or(t.art.clone())));
    let own = |id: &str| Card { id: id.to_owned(), name: page.title.clone(), sub: page.sub.clone(), art: art(None), ..Default::default() };
    let with_art = |c: &Card| Card { art: art(c.art.as_ref()), ..c.clone() };
    Some(match nav {
        Nav::Album(id) => (Kind::Album, own(id)),
        Nav::Playlist(c) => (Kind::Playlist, with_art(c)),
        Nav::Liked => (Kind::Liked, liked_card()),
        // (Not one still known by name alone: there is no id to open it again by.)
        Nav::Artist(c) if !c.channel() && !c.id.is_empty() => (Kind::Artist, with_art(c)),
        // A channel's page is its artist's: opened again by its own link (see
        // `nav_for`), once its page has said it.
        Nav::Artist(ArtistRef::Channel(_)) if page.link.starts_with("https://") => (Kind::Artist, Card { sub: "Artist".into(), ..own(&page.link) }),
        Nav::Radio(c) => (Kind::Radio, with_art(c)),
        // (A release opened from a link is opened again by that link.)
        Nav::YouTube(url) if (page.label == "youtube" && page.keepable) || page.label == "album" => (Kind::YtList, own(url)),
        // (A shared list: its songs played by its mix, see `transitions::list_id`.)
        Nav::YouTube(url) if page.label == "shared list" && url.starts_with(SHARED_LIST) => (Kind::YtList, own(url)),
        _ => return None,
    })
}

/// On the card of an artist opened by name alone (`Card::sub`): when nobody of that
/// name is found, a search for the name is opened instead of a page saying so. For a
/// name that may be nobody's entry anywhere (a friend's stats card names YouTube
/// channels, SoundCloud profiles and local files' artists too).
pub(crate) const OR_SEARCH: &str = "Artist, or a search";

/// Where an artist's page opened by name leads when nobody of that name was found: a
/// search for the name, if its card asks for that (`OR_SEARCH`); else nowhere (the page
/// says nobody was found).
/// Whether a page sent in place of the load `id` is still wanted: that load is the
/// page on screen, both as this round of messages began (`began`) and now (`now`: a
/// page opened since, by a message read before this one, is not replaced).
fn instead_wanted(id: u64, began: u64, now: u64) -> bool {
    id == began && id == now
}

fn or_search(c: &Card) -> Option<Nav> {
    (c.id.is_empty() && c.sub == OR_SEARCH && !c.name.trim().is_empty()).then(|| Nav::Search(c.name.clone()))
}

/// The page of an artist opened by name alone (`nav`, no id: a local file's, a Discogs
/// record's, an upload's that names its artist), once its loader has `found` who that
/// is: the same page, by their id. Until then it has nothing to follow, pin, keep or
/// start a station from. None for any other page, which stays as it is.
fn promoted(nav: &Nav, found: &Card) -> Option<Nav> {
    match nav {
        Nav::Artist(c) if c.named() && !found.id.is_empty() => Some(Nav::artist(Card { sub: "Artist".into(), ..found.clone() })),
        _ => None,
    }
}

/// The artist called `name` (only exactly that, letter case and accents aside): on
/// Spotify when signed in to it, else in the open catalogue.
fn artist_named(api: &api::Api, spotify: bool, name: &str) -> Option<Card> {
    let want = lyrics::norm(name);
    if want.is_empty() {
        return None;
    }
    if spotify {
        if let Some(c) = api.search(name).ok().and_then(|r| r.artists.into_iter().find(|a| lyrics::norm(&a.name) == want)) {
            return Some(c);
        }
    }
    catalog::artist(name)
}

/// Where a page's loader sends what it finds: to the screen, or into a page put
/// together here (see `mirror`).
type Put<'a> = &'a mut dyn FnMut(Msg);

/// Takes in what a loader sends, as the page on screen would.
fn mirror(page: &mut Page, m: &Msg) {
    match m {
        Msg::Page(_, p) => *page = p.clone(),
        Msg::Tracks(_, t) => page.tracks.extend(t.iter().cloned()),
        Msg::Section(_, s) => put_section(page, s.clone()),
        _ => {}
    }
}

/// The catalogue's page of an artist.
fn catalogue_artist(c: &Card, id: u64, put: Put, alive: &dyn Fn() -> bool) -> Result<(), String> {
    put(Msg::Page(id, Page { label: "artist", title: c.name.clone(), art: c.art.clone(), ..Default::default() }));
    // The card that led here may carry a small picture or none (a song's artist link is
    // only a name): the page is filled in from the artist's own entry.
    let about = catalog::about(&c.id);
    let known = about.is_some();
    let (name, art, followers) = about.unwrap_or((c.name.clone(), None, None));
    let art = art.or(c.art.clone());
    let top = catalog::try_top(&c.id, 10);
    put(Msg::Page(id, Page { label: "artist", title: name.clone(), art: art.clone(), tracks: top.clone().unwrap_or_default(), ..Default::default() }));
    let [albums, singles, compilations] = catalog::discography(&c.id);
    // Offline with nothing of the page kept from before: that is said, so what this
    // PC has of them is shown instead of an empty page (see `artists::offline_page`).
    if artists::came_to_nothing(net::up(), known, top.as_ref().map_or(0, Vec::len) + albums.len() + singles.len() + compilations.len()) {
        return Err(net::OFFLINE.into());
    }
    // The same line as every artist page has.
    let since = first_year(&albums.iter().chain(&singles).chain(&compilations).collect::<Vec<_>>());
    let facts = artist_facts(since, [albums.len(), singles.len(), compilations.len(), 0], followers);
    // Their best known songs, asked again when the catalogue didn't answer; with none
    // best known, the songs of their newest release (see `catalog::top_or_newest`).
    let (tracks, newest) = catalog::top_or_newest(top, &mut || catalog::try_top(&c.id, 10), &mut || [albums.clone(), singles.clone(), compilations.clone()], alive, &mut |id| catalog::album(id).map(|a| a.1).unwrap_or_default());
    put(Msg::Page(id, Page { label: "artist", title: name.clone(), sub: facts, art: art.clone(), tracks, newest, ..Default::default() }));
    let station = vec![artist_radio(&c.id, &name, art)];
    let rows = [("Albums", Kind::Album, albums), ("Singles and EPs", Kind::Album, singles), ("Compilations", Kind::Album, compilations), ("Radio", Kind::Radio, station), ("Fans also like", Kind::Artist, catalog::related(&c.id))];
    for (title, kind, cards) in rows {
        if !cards.is_empty() && alive() {
            put(Msg::Section(id, shelf(title, kind, cards)));
        }
    }
    Ok(())
}

/// Spotify's page of an artist. The whole page comes through the playback session; the
/// Web API stopped giving most of it to apps like this one.
fn spotify_artist(c: &Card, id: u64, player: Option<&PlayerHandle>, api: &Api, put: Put, alive: &dyn Fn() -> bool) -> Result<(), String> {
    put(Msg::Page(id, Page { label: "artist", title: c.name.clone(), art: c.art.clone(), ..Default::default() }));
    let (player, artist) = match player.map(|p| (p, p.artist(&c.id))) {
        Some((player, Ok(artist))) => (player, artist),
        // Without a session, the little the Web API still has.
        _ => {
            put(Msg::Tracks(id, api.artist_top_tracks(&c.id).unwrap_or_default()));
            put(Msg::Section(id, shelf("Albums and singles", Kind::Album, api.artist_albums(&c.id)?)));
            return Ok(());
        }
    };
    // The card that led here may carry a small picture or none (a song's artist link is
    // only a name): the page shows the artist's own picture at its largest, and the name
    // as Spotify spells it. (What Spotify's entry lacks, some artists' best known songs
    // or their albums, comes from the catalogue's entry of the same artist once the two
    // are known to be one: see `assemble`.)
    let name = if artist.name.is_empty() { c.name.clone() } else { artist.name.clone() };
    let art = artist.portrait.clone().or(c.art.clone());
    let counts = [artist.groups[0].len(), artist.groups[1].len(), artist.groups[2].len(), artist.groups[3].len()];
    put(Msg::Page(id, Page { label: "artist", title: name.clone(), sub: artist_facts(artist.since, counts, None), art: art.clone(), tracks: artist.top.clone(), ..Default::default() }));
    // A row of each kind of release, as Spotify files them (a mixtape is among the
    // albums there). Only a row's worth is looked up now; the rest wait, by id, for
    // "Show all".
    for (title, ids) in ["Albums", "Singles and EPs", "Compilations", "Appears on"].into_iter().zip(&artist.groups) {
        if ids.is_empty() || !alive() {
            continue;
        }
        let (first, rest) = ids.split_at(ids.len().min(12));
        let cards = player.albums(first)?;
        put(Msg::Section(id, Section { more: rest.to_vec(), ..shelf(title, Kind::Album, cards) }));
    }
    // Stations: the artist's, and one from each of the best known songs.
    let stations: Vec<Card> = [artist_radio(&c.id, &name, art)].into_iter().chain(artist.top.iter().take(5).map(radio_card)).collect();
    put(Msg::Section(id, shelf("Radio", Kind::Radio, stations)));
    let related = player.similar(&c.id, artist.related).unwrap_or_default();
    if !related.is_empty() && alive() {
        put(Msg::Section(id, shelf("Fans also like", Kind::Artist, related)));
    }
    Ok(())
}

/// A YouTube channel's or SoundCloud profile's page, laid out as an artist's: their
/// picture, name and banner, and their latest uploads as the songs. `kept_only`: only
/// as it was kept when last listed, asking nothing (as part of an artist's page).
fn channel_artist(c: &Card, id: u64, kept_only: bool, put: Put) -> Result<(), String> {
    put(Msg::Page(id, Page { label: "channel", title: c.name.clone(), ..Default::default() }));
    let found = if kept_only { youtube::channel_kept(&c.id).ok_or("Not listed here before")? } else { youtube::channel_page(&c.id)? };
    let (service, follow) = if youtube::is_sound_link(&found.link) { ("SoundCloud", "follower") } else { ("YouTube channel", "subscriber") };
    let sub = match found.followers {
        Some(n) => format!("{service} \u{b7} {} {follow}{}", catalog::grouped(n), if n == 1 { "" } else { "s" }),
        None => service.to_owned(),
    };
    let title = if found.name.is_empty() { c.name.clone() } else { found.name };
    put(Msg::Page(id, Page { label: "channel", title, sub, art: found.art, banner: found.banner, tracks: found.tracks, link: found.link, ..Default::default() }));
    Ok(())
}

/// What an artist's page shows of one of their accounts other than the one it was
/// opened by: its own page, loaded as it would be (a channel's only as kept).
fn member_page(m: &kinship::Member, player: Option<&PlayerHandle>, api: &Api, alive: &dyn Fn() -> bool) -> Page {
    let mut page = Page::default();
    let card = Card { id: m.page.clone(), name: m.name.clone(), art: m.art.clone(), ..Default::default() };
    let mut put = |msg: Msg| mirror(&mut page, &msg);
    let done = match m.rank {
        0 => spotify_artist(&card, 0, player, api, &mut put, alive),
        1 => catalogue_artist(&card, 0, &mut put, alive),
        3..=6 => channel_artist(&card, 0, true, &mut put),
        _ => Ok(()),
    };
    if let Err(e) = done {
        trace(&format!("kin: {} not shown: {e}", m.id));
        // (A part that didn't load adds nothing, not even its first guess at a header.)
        return Page::default();
    }
    page
}

/// The rows of an artist's page that are their releases.
const RELEASE_ROWS: [&str; 5] = ["Albums", "Singles and EPs", "Compilations", "Appears on", "Albums and singles"];
/// How many songs an artist's page lists as their best known.
const POPULAR: usize = 10;

/// The page of one artist's accounts (`parts`: each with its page as loaded, in the
/// header's order, see `kinship::rank`), opened by the account `me`.
/// - The header is the first account's that has one: Spotify's, then the catalogue's,
///   an official channel's, a Topic channel's, any other channel's.
/// - It is an artist's page when any account is an artist's entry (Spotify's, the
///   catalogue's): no banner, no "Channel". Otherwise it is the channel's, as ever.
/// - Popular: the best known songs of the first entry that has any, topped up with
///   the Topic channel's songs not among them (each song once, see `youtube::same_song`).
///   When that entry's are its newest release's instead (`Page::newest`), so is the page.
/// - Then the releases (the catalogue's albums when Spotify's entry has none), the
///   channels' uploads ("Videos"), the SoundCloud profile's ("On SoundCloud"), the
///   radio and those fans also like.
fn assemble(me: &str, parts: Vec<(kinship::Member, Page)>) -> Page {
    let own = parts.iter().find(|(m, _)| m.id == me).map(|(_, p)| p.clone()).unwrap_or_default();
    let loaded = |p: &Page| !p.title.is_empty();
    let profiles: Vec<&(kinship::Member, Page)> = parts.iter().filter(|(m, p)| m.profile() && loaded(p)).collect();
    let artist = !profiles.is_empty();
    let head = parts.iter().find(|(_, p)| loaded(p)).map(|(_, p)| p).unwrap_or(&own);
    let based = if artist { profiles.iter().map(|(_, p)| p).find(|p| !p.tracks.is_empty()) } else { Some(&own) };
    let base = based.map(|p| p.tracks.clone()).unwrap_or_default();
    let topic: Vec<Track> = if artist { parts.iter().filter(|(m, _)| m.rank == 4).flat_map(|(_, p)| p.tracks.iter().cloned()).collect() } else { Vec::new() };
    let mut tracks: Vec<Track> = Vec::new();
    for (extra, t) in base.into_iter().map(|t| (false, t)).chain(topic.into_iter().map(|t| (true, t))) {
        if extra && tracks.len() >= POPULAR {
            break;
        }
        if !tracks.iter().any(|o| o.uri == t.uri || youtube::same_song(o, &t)) {
            tracks.push(t);
        }
    }
    let mut sections: Vec<Section> = Vec::new();
    if let Some((m, p)) = profiles.first() {
        let releases: Vec<Section> = p.sections.iter().filter(|s| RELEASE_ROWS.contains(&s.title.as_str())).cloned().collect();
        if m.rank == 0 && !releases.iter().any(|s| s.title == "Albums") {
            let theirs = profiles.iter().filter(|(m, _)| m.rank == 1).flat_map(|(_, p)| &p.sections).find(|s| s.title == "Albums");
            sections.extend(theirs.cloned());
        }
        sections.extend(releases);
    }
    // The uploads of the other accounts, each once and none of the songs above.
    let uploads = |ranks: &[u8]| -> Vec<Card> {
        let mut cards: Vec<Card> = Vec::new();
        for t in parts.iter().filter(|(m, _)| ranks.contains(&m.rank) && (artist || m.id != me)).flat_map(|(_, p)| &p.tracks) {
            let card = youtube::video_card(t);
            if !tracks.iter().any(|o| o.uri == t.uri) && !cards.iter().any(|c| c.id == card.id) {
                cards.push(card);
            }
        }
        cards
    };
    for (title, cards) in [("Videos", uploads(&[3, 5])), ("On SoundCloud", uploads(&[6]))] {
        if !cards.is_empty() {
            sections.push(shelf(title, Kind::YtVideo, cards));
        }
    }
    let first = profiles.first().map(|(_, p)| p).unwrap_or(&own);
    for title in ["Radio", "Fans also like"] {
        sections.extend(first.sections.iter().find(|s| s.title == title).cloned());
    }
    // The line under the name: the entry's, with how many follow them from the
    // catalogue's when Spotify's doesn't say.
    let mut sub = first.sub.clone();
    if artist && !sub.contains("follower") {
        if let Some(f) = profiles.iter().find_map(|(_, p)| p.sub.split(" \u{b7} ").find(|f| f.contains("follower"))) {
            sub = if sub.is_empty() { f.to_owned() } else { format!("{sub} \u{b7} {f}") };
        }
    }
    Page {
        label: if artist { "artist" } else { own.label },
        title: head.title.trim_end_matches(" - Topic").to_owned(),
        sub: if artist { sub } else { own.sub.clone() },
        art: head.art.clone().or_else(|| parts.iter().find_map(|(_, p)| p.art.clone())),
        banner: if artist { None } else { own.banner.clone() },
        link: own.link.clone(),
        tracks,
        // (Songs of the newest release, as the entry they are from says.)
        newest: based.is_some_and(|p| p.newest),
        sections,
        kin: parts.iter().filter(|(m, _)| m.id != me).map(|(m, _)| m.clone()).collect(),
        ..Default::default()
    }
}

/// The pages of each of `group`'s accounts, the one on screen (`shown`, of `me`) as it is.
fn parts_of(me: &str, shown: &Page, group: &[kinship::Member], player: Option<&PlayerHandle>, api: &Api, alive: &dyn Fn() -> bool) -> Vec<(kinship::Member, Page)> {
    group.iter().map(|m| (m.clone(), if m.id == me { shown.clone() } else { member_page(m, player, api, alive) })).collect()
}

/// An artist's page (`Nav::Artist`, a channel's too), in steps, none holding the one
/// before back:
/// 1. the account it was opened by, exactly as ever;
/// 2. when that account is known to be one artist with others (see `kinship`), the
///    page of all of them (`assemble`);
/// 3. for a page opened (`on_screen`, not one got ready ahead): what is told by its
///    songs and by those of the account of its name its page always looked for (the
///    catalogue's, or for a channel Spotify's or the catalogue's), weighed by `kin`:
///    nothing is put together on a name;
/// 4. after the page is done, only when who it is is still unclear: MusicBrainz, its
///    answer kept, and the page sent again (by `late`, while still the one asked for)
///    if that changed who it is.
#[allow(clippy::too_many_arguments)]
fn one_artist(nav: &Nav, id: u64, on_screen: bool, player: Option<PlayerHandle>, api: Api, spotify: bool, send: &dyn Fn(Msg), alive: &dyn Fn() -> bool, late: impl Fn(Msg) + Send + 'static) -> Result<(), String> {
    let Nav::Artist(c) = nav else { return Ok(()) };
    let c = c.card();
    let mut shown = Page::default();
    {
        let mut put = |m: Msg| {
            mirror(&mut shown, &m);
            send(m)
        };
        match nav {
            Nav::Artist(ArtistRef::Channel(_)) => channel_artist(c, id, false, &mut put)?,
            _ if catalog::is_found(&c.id) => catalogue_artist(c, id, &mut put, alive)?,
            _ => spotify_artist(c, id, player.as_ref(), &api, &mut put, alive)?,
        }
    }
    // The account, by its id: a channel by its own link, once its page has said it.
    let page = if matches!(nav, Nav::Artist(ArtistRef::Channel(_))) { shown.link.clone() } else { c.id.clone() };
    if page.is_empty() || !alive() {
        return Ok(());
    }
    let me = kinship::kin_id(&page);
    let name = if shown.title.is_empty() { c.name.clone() } else { shown.title.clone() };
    kinship::note(kinship::seen(&page, &name, shown.art.clone(), &shown.tracks, now_secs()));
    let mut group = kinship::group(&me);
    if group.len() > 1 && alive() {
        send(Msg::Page(id, assemble(&me, parts_of(&me, &shown, &group, player.as_ref(), &api, alive))));
    }
    if !on_screen {
        return Ok(());
    }
    let found = match nav {
        // (By the artist's name, not the channel's: "DrakeVEVO" is looked for as Drake.)
        Nav::Artist(ArtistRef::Channel(_)) => artist_named(&api, spotify, search::channel_name(&name)),
        _ if !catalog::is_found(&c.id) => catalog::artist(&name),
        _ => None,
    };
    if let Some(f) = found.filter(|f| kinship::kin_id(&f.id) != me && !kinship::knows(&kinship::kin_id(&f.id))) {
        let songs = if catalog::is_found(&f.id) { catalog::top(&f.id, 10) } else { player.as_ref().and_then(|p| p.artist(&f.id).ok()).map(|a| a.top).unwrap_or_default() };
        kinship::note(kinship::seen(&f.id, &f.name, f.art.clone(), &songs, now_secs()));
    }
    let now = kinship::group(&me);
    if now != group && alive() {
        send(Msg::Page(id, assemble(&me, parts_of(&me, &shown, &now, player.as_ref(), &api, alive))));
        group = now;
    }
    if kinship::unclear(&me) {
        crate::pool::spawn(move || {
            let Some(at) = kinship::resource(&me) else { return };
            match brainz::artists_at(&at) {
                Ok(artists) => kinship::heard(&me, artists),
                Err(e) => return trace(&format!("kin: MusicBrainz couldn't tell about {me}: {e}")),
            }
            let now = kinship::group(&me);
            if now != group {
                late(Msg::Page(id, assemble(&me, parts_of(&me, &shown, &now, player.as_ref(), &api, &|| true))));
            }
        });
    }
    Ok(())
}

/// The page a link put in the search box stands for: a Spotify playlist, album, artist
/// or song (`open.spotify.com/...` or `spotify:...`), or a YouTube or SoundCloud video,
/// playlist or set. None for anything else, which is searched for.
/// A short Spotify share link, as the phone app gives.
/// Its host is read from the address itself, not looked for anywhere in it: a link
/// elsewhere that only mentions one in its path or query is no share link.
fn short_spotify(text: &str) -> bool {
    let Ok(uri) = text.trim().parse::<::http::Uri>() else { return false };
    let host = uri.host().unwrap_or_default().to_ascii_lowercase();
    // (No name or password before it either: `https://x@spotify.link/` is someone's trick.)
    let bare = uri.authority().is_some_and(|a| !a.as_str().contains('@'));
    uri.scheme_str() == Some("https") && bare && uri.port().is_none() && matches!(host.as_str(), "spotify.link" | "spoti.fi") && uri.path().len() > 1
}

/// Where a short share link leads (its first redirect), without following it further.
fn follow_short(url: &str) -> Option<String> {
    let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().max_redirects(0).http_status_as_error(false).timeout_global(Some(Duration::from_secs(8))));
    let answer = agent.get(url).call().ok()?;
    answer.headers().get("location")?.to_str().ok().map(str::to_owned)
}

/// Puts songs got late into the gaps they left in `tracks` (see `Track::unloaded`).
fn fill_gaps(tracks: &mut [Track], got: Vec<Track>) {
    for t in got {
        if let Some(gap) = tracks.iter_mut().find(|g| g.unloaded() && g.uri == t.uri) {
            // (When it was put in the list is the list's, not the song's.)
            *gap = Track { added_at: gap.added_at, ..t };
        }
    }
}

/// A page's list as its Share popover shows it: what of it would be shared, and its link
/// from before while that still works.
pub(crate) struct ShareSeen {
    pub key: String,
    pub kept: usize,
    pub skipped: usize,
    /// How many of the listener's own files are named in it.
    pub named: usize,
    pub link: Option<crate::share::Link>,
    /// Sharing or deleting, not answered yet.
    pub busy: bool,
    /// When its link was last copied from here (said in the popover for a moment).
    pub copied_at: Option<Instant>,
    /// The page visit (`App::visit`) it was opened on: shown on that one only.
    pub visit: u64,
}

/// Pre-flight modal state for exporting a playlist to a portable folder.
pub(crate) struct ExportAsk {
    pub playlist_key: String,
    pub title: String,
    pub tracks: Vec<Track>,
    pub format: export::Format,
    pub preflight: export::Preflight,
}

/// Active background playlist folder export.
pub(crate) struct ExportJob {
    pub title: String,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    pub progress: Arc<std::sync::Mutex<export::Progress>>,
}

/// Completion toast metadata for the most recent portable playlist export.
pub(crate) struct ExportNotice {
    pub at: Instant,
    pub target_dir: std::path::PathBuf,
    pub ffmpeg_missing: bool,
    pub playlist_key: String,
    pub title: String,
    pub tracks: Vec<Track>,
}

/// Your crates' first row: the crates the listener saved (see `dig::like_crate`).
const SAVED_CRATES: &str = "Saved crates";

/// A playlist shared from noobify, as `Nav::YouTube` names its page: this and its id.
pub(crate) const SHARED_LIST: &str = "shared-list:";
/// The page of a public Apple Music playlist, by its link (see `importers::apple_playlist`).
pub(crate) const APPLE_LIST: &str = "apple-list:";

/// When an album is a one-song release that says which album its song is from ("COUNT
/// UP (from GTAVI: The Album)"), the song on that album as `search` finds it (by its
/// lead artist and title), from the same service the release is from. One search,
/// asked only for such a release.
fn album_of_single(name: &str, tracks: &[Track], search: impl FnOnce(&str) -> Vec<Track>) -> Option<Track> {
    if tracks.len() > 3 {
        return None;
    }
    let from = catalog::said_from(name)?;
    let song = tracks.first()?;
    let lead = catalog::credited(&song.artists).pop()?;
    let query = format!("{lead} {}", lyrics::unbracketed(&song.name).trim());
    catalog::on_its_album(&song.name, &song.artists, &from, &search(&query))
}

fn pasted(text: &str) -> Option<Nav> {
    let text = text.trim();
    // A playlist shared from noobify (see `share`): its page, here.
    if let Some(id) = crate::link::list_id(text) {
        return Some(Nav::YouTube(format!("{SHARED_LIST}{id}")));
    }
    // A public Apple Music playlist: its songs, by name (see `importers::apple_playlist`).
    if let Some(url) = crate::importers::apple_playlist_url(text) {
        return Some(Nav::YouTube(format!("{APPLE_LIST}{url}")));
    }
    // A link pasted without its `https://` (as a browser's address bar shows it) gets
    // one: only a link that starts with it goes on to yt-dlp (see `youtube::is_link`).
    let bare = ["youtube.com/", "www.youtube.com/", "m.youtube.com/", "music.youtube.com/", "youtu.be/", "soundcloud.com/", "on.soundcloud.com/", "m.soundcloud.com/"];
    let with_scheme = bare.iter().any(|h| text.starts_with(h)).then(|| format!("https://{text}"));
    let text = with_scheme.as_deref().unwrap_or(text);
    // A phone's share link (spotify.link/…, spoti.fi/…) is followed to the page it
    // stands for once the page loads (see `Nav::YouTube`).
    // A channel's or a profile's own link is their page (see `ArtistRef::Channel`), with its
    // Follow and its radio, not a list of uploads opened as a playlist.
    if let Some(link) = youtube::channel_at(text) {
        return Some(Nav::channel(Card { id: link, sub: "Channel".into(), ..Default::default() }));
    }
    if youtube::is_link(text) || short_spotify(text) {
        return Some(Nav::YouTube(text.to_owned()));
    }
    let rest = text.strip_prefix("spotify:").map(|r| r.replacen(':', "/", 1)).or_else(|| {
        let after = text.split_once("open.spotify.com/")?.1;
        // A link can carry a language first (`intl-de/`) and a share code after (`?si=`).
        let after = after.split_once('/').filter(|(first, _)| first.starts_with("intl-")).map_or(after, |(_, r)| r);
        Some(after.split(['?', '#']).next().unwrap_or_default().to_owned())
    })?;
    let (kind, id) = rest.split_once('/')?;
    let id = id.trim_end_matches('/');
    if id.len() != 22 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let card = Card { id: id.to_owned(), ..Default::default() };
    match kind {
        "playlist" => Some(Nav::Playlist(card)),
        "album" => Some(Nav::Album(id.to_owned())),
        "artist" => Some(Nav::artist(card)),
        // A song opens on its album, as on Spotify's own page for it.
        "track" => Some(Nav::Album(format!("track:{id}"))),
        _ => None,
    }
}

/// Where the last copy of a page is kept so it can be shown at once next time.
/// Searches and one-off pages are not kept.
fn snapshot_file(nav: &Nav) -> Option<std::path::PathBuf> {
    page_key(nav).as_deref().and_then(snapshot_path)
}

/// The songs kept from a page's last visit (see `snapshot_file`).
fn snapshot_songs(nav: &Nav) -> Vec<Track> {
    snapshot_file(nav)
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| serde_json::from_value(v["tracks"].clone()).ok())
        .unwrap_or_default()
}

/// What an offline search looks through (see `search::on_this_pc`): the listener's own
/// files, Liked Songs (liked here, and Spotify's as last seen), the pages downloaded on
/// purpose, and the songs heard here, as kept on this PC.
fn songs_here() -> Vec<Track> {
    let mut songs = local::all();
    songs.retain(|t| !local::missing(&t.uri));
    songs.extend(youtube::saved());
    songs.extend(snapshot_songs(&Nav::Liked));
    for key in config::load().kept_pages {
        let page = snapshot_path(&key).and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str::<Page>(&s).ok());
        songs.extend(page.map(|p| p.tracks).unwrap_or_default());
    }
    songs.extend(dig::history());
    songs
}

/// Where the songs behind an album's or an artist's card are, when not where
/// `card_songs` otherwise looks (the catalogue by a `deezer:` id, else Spotify): the
/// cards of pages that are neither's, as they are kept in Jump back in and on Home.
#[derive(Debug, PartialEq)]
enum Behind<'a> {
    /// A Discogs release, by one of its songs (`Track::album_id` of a Discogs song).
    Release,
    /// The album one of the catalogue's songs is on (`Nav::Album("track:deezer:…")`,
    /// see `nav_for`): the song's id.
    SongsAlbum(&'a str),
    /// A YouTube channel or SoundCloud profile, by its link (see `source_of`).
    Channel,
    Other,
}

fn behind(kind: Kind, id: &str) -> Behind<'_> {
    match kind {
        Kind::Album if discogs::is_found(id) => Behind::Release,
        Kind::Album => id.strip_prefix("track:").filter(|song| catalog::is_found(song)).map_or(Behind::Other, Behind::SongsAlbum),
        Kind::Artist if id.starts_with("https://") => Behind::Channel,
        _ => Behind::Other,
    }
}

/// The songs behind a card, without opening its page: a playlist's (one made here,
/// or Spotify's less those taken out here), an album's, an artist's best known (the
/// catalogue's newest release's songs when it has none: see `catalog::songs_of`), a
/// crate's, a YouTube or SoundCloud playlist's, Liked Songs (those liked here, and
/// Spotify's as last seen). What its cover's play button plays, and what a list's
/// radio is found around when opened from its card.
fn card_songs(kind: Kind, c: &Card, session_player: Option<&PlayerHandle>, api: Option<&Api>) -> Result<Vec<Track>, String> {
    let need = || api.ok_or("Sign in to Spotify to play this".to_owned());
    // What isn't Spotify's is never asked of Spotify (see `behind`).
    match behind(kind, &c.id) {
        Behind::Release => return discogs::opened(&c.id).map(|r| r.3).ok_or("That release could not be found".to_owned()),
        Behind::SongsAlbum(song) => {
            let album = catalog::song(song).map(|t| t.album_id).filter(|a| !a.is_empty()).ok_or("That song could not be found")?;
            return catalog::album(&album).map(|a| a.1).ok_or("That album could not be found".to_owned());
        }
        // (The music among its latest uploads, as its radio is seeded.)
        Behind::Channel => return youtube::channel_page(&c.id).map(|ch| youtube::music_only(ch.tracks)),
        Behind::Other => {}
    }
    match kind {
        Kind::Liked => {
            let mut songs = youtube::saved();
            let mut have: std::collections::HashSet<String> = songs.iter().map(|t| t.uri.clone()).collect();
            songs.extend(snapshot_songs(&Nav::Liked).into_iter().filter(|t| have.insert(t.uri.clone())));
            // Spotify's liked songs that copy lacks: liked since Liked Songs was last
            // open, or all of them while it never was (just brought in from Spotify).
            // Those looked up already, as the library comes in; and of the rest, the
            // newest fifty asked for now, as Liked Songs itself shows first.
            if let (Some(player), Some(true)) = (session_player, api.map(Api::connected))
                && let Ok(liked) = shelf::liked_shared(player)
            {
                let unliked = library::unliked();
                let missing: Vec<String> = liked.iter().filter(|u| !have.contains(*u) && !unliked.contains(*u)).cloned().collect();
                let known = player::known_tracks(&missing);
                let asked: Vec<String> = player::unknown(&missing).into_iter().take(50).collect();
                songs.extend(known);
                if !asked.is_empty()
                    && let Ok(found) = player.through(|session| async move { shelf::songs(&session, &asked).await })
                {
                    songs.extend(found.into_iter().filter(|t| !t.unloaded()));
                }
            }
            Ok(songs)
        }
        Kind::Playlist if library::is_own(&c.id) => Ok(youtube::extras(&c.id)),
        Kind::YtList => Ok(match c.id.strip_prefix("crate:").and_then(dig::by_name) {
            Some(cr) => dig::crate_songs(cr, 40, &|| true),
            None => youtube::music_only(youtube::playlist_counted(&c.id).into_iter().map(|(t, _)| t).collect()),
        }),
        Kind::Album if catalog::is_found(&c.id) => catalog::album(&c.id).map(|a| a.1).ok_or("That album could not be found".to_owned()),
        Kind::Artist if catalog::is_found(&c.id) => Ok(catalog::songs_of(&c.id, 20)),
        Kind::Album => match session_player.map(|p| p.album(&c.id)) {
            Some(Ok(album)) => Ok(album.tracks),
            _ => need().and_then(|api| api.album(&c.id)).map(|a| a.tracks),
        },
        Kind::Artist => match session_player.map(|p| p.artist(&c.id)) {
            Some(Ok(artist)) => Ok(artist.top),
            _ => need().and_then(|api| api.artist_top_tracks(&c.id)),
        },
        _ => {
            let songs = match session_player {
                Some(player) => player.playlist(&c.id),
                None => need().and_then(|api| {
                    let mut all = Vec::new();
                    api.playlist(&c.id, |t| {
                        all.extend(t);
                        true
                    })
                    .map(|_| all)
                }),
            };
            let dropped = library::dropped(&c.id);
            songs.map(|s| s.into_iter().filter(|t| !dropped.contains(&t.uri)).collect())
        }
    }
}

/// Home's rows that ask YouTube, as last made (see `dig::Asked`): the shelves from the
/// artists played, what is popular around them, and the crates and scenes.
static HOME_SHELVES: dig::Asked<youtube::HomeShelves> = dig::Asked::new();
static HOME_TRENDING: dig::Asked<youtube::Trending> = dig::Asked::new();
/// Home's rows of songs from a crate and from a scene, loaded once scrolled near (see
/// `App::want_row`).
static HOME_ROWS: [dig::Asked<Option<(String, Vec<Track>)>>; 2] = [dig::Asked::new(), dig::Asked::new()];

fn home_row_kept(row: u8) -> &'static dig::Asked<Option<(String, Vec<Track>)>> {
    &HOME_ROWS[if row == HOME_ROW_SCENE { 1 } else { 0 }]
}

/// Home's row `row` of songs as a section, from what was found.
fn home_row_section(row: u8, found: &Option<(String, Vec<Track>)>) -> Option<Section> {
    let (title, songs) = found.as_ref()?;
    Some(Section { row, ..shelf(title, Kind::YtVideo, songs.iter().map(youtube::video_card).collect()) })
}

/// Whether all of Home's rows that ask YouTube were made in the last half hour: else a
/// copy of Home kept in memory is not shown as it is, Home is made again. (Its rows of
/// songs from a crate and a scene are not among them: they load as scrolled near.)
fn home_rows_fresh() -> bool {
    HOME_SHELVES.fresh() && HOME_TRENDING.fresh()
}

/// The file for the page known as `key` (see `page_key`).
/// Its name is `snapshot_name(key)`. A page kept before that, under the name made by
/// dropping what isn't a letter, digit or `-`, is copied to its new name the first time
/// it is asked for, so a downloaded page keeps its songs saved across the upgrade (a
/// copy, not a move: two keys that shared the old name each get it, as each read it).
/// The copy is whole or not there (`config::save`): at the first start after the
/// upgrade, the bank's keeper and the downloads going on ask at once.
fn snapshot_path(key: &str) -> Option<std::path::PathBuf> {
    if is_dig(key) {
        return None;
    }
    let pages = config::dir().join("pages");
    let file = pages.join(format!("{}.json", snapshot_name(key)));
    let old = pages.join(format!("{}.json", old_snapshot_name(key)));
    if old != file && !file.exists() && old.exists() {
        let _ = std::fs::read(&old).and_then(|bytes| config::save(&file, bytes));
    }
    Some(file)
}

/// The name a page's copy was kept under before `snapshot_name`: the key without what
/// isn't a letter, digit or `-`.
fn old_snapshot_name(key: &str) -> String {
    key.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

/// A file name for the page key `key`, a different one for each key: lower case
/// letters, digits and `-` stay, every other byte becomes `_` and its two hex digits.
/// (Upper case letters too, since Windows takes `PLab` and `PLAB` for one file; the
/// old names dropped `_` and `:`, so `PL_ab` and `PLa_b` shared a file.)
fn snapshot_name(key: &str) -> String {
    let mut name = String::with_capacity(key.len());
    for b in key.bytes() {
        if b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' {
            name.push(b as char);
        } else {
            name.push_str(&format!("_{b:02x}"));
        }
    }
    name
}

/// Whether a page as loaded is kept for next time (see `keep_page`): not a blank one,
/// which is a page that could not be read. But a playlist made here holds only what
/// is on this computer: with nothing in it, it was emptied, and its copy says so,
/// rather than the songs it held before being shown each time it is opened.
fn worth_keeping(page: &Page) -> bool {
    !page.tracks.is_empty() || !page.sections.is_empty() || page.playlist_id.as_deref().is_some_and(library::is_own)
}

/// What was changed here, laid over a page as fetched or as kept from last time: both
/// are the page as it was, and neither knows what was done since. On Liked Songs, the
/// songs unliked here stay out. On a playlist, the songs taken out here stay out; one
/// of the library's has the name and the cover given here, and every song put into it
/// here once (one made here, only those: all it holds is kept here).
fn as_changed_here(page: &mut Page, nav: Option<&Nav>, playlists: &[Card], unliked: &std::collections::HashSet<String>) {
    match nav {
        Some(Nav::Liked) => page.tracks.retain(|t| !unliked.contains(&t.uri)),
        Some(Nav::Playlist(c)) => {
            let dropped = library::dropped(&c.id);
            page.tracks.retain(|t| !dropped.contains(&t.uri));
            if page.playlist_id.as_deref() != Some(c.id.as_str()) {
                return;
            }
            if let Some(card) = playlists.iter().find(|p| p.id == c.id) {
                page.title = card.name.clone();
                if library::has_cover(&c.id) {
                    page.art = card.art.clone();
                }
            }
            // (One added while the list loaded is on the page already, and may have
            // arrived with the rest as well: once.)
            let added = youtube::extras(&c.id);
            let here: std::collections::HashSet<&str> = added.iter().map(|t| t.uri.as_str()).collect();
            let own = library::is_own(&c.id);
            let mut seen = std::collections::HashSet::new();
            page.tracks.retain(|t| if here.contains(t.uri.as_str()) { seen.insert(t.uri.clone()) } else { !own });
            show_added(page, &c.id, &added);
        }
        _ => {}
    }
}

/// Writes a page's copy for next time, on a worker: a long playlist's is megabytes.
/// One that came back blank (Home while Spotify could not be reached) is not kept
/// over the last good one.
fn keep_page(file: std::path::PathBuf, page: Page) {
    if !worth_keeping(&page) {
        return;
    }
    // A page downloaded on purpose: songs added to it since come in too.
    // (Kept pages are listed by key; the file's name is the key made safe for a file.)
    if config::load().kept_pages.iter().any(|k| snapshot_path(k).as_ref() == Some(&file)) {
        fetch_missing(&page.tracks, jobs::Pri::Idle);
    }
    crate::pool::spawn(move || {
        if let Ok(json) = serde_json::to_string(&page) {
            let _ = std::fs::create_dir_all(config::dir().join("pages"));
            let _ = crate::config::save(file, json);
        }
    });
}

/// Whether the page open is the playlist `id`'s own: opened as it (`nav`), or showing
/// it as one of the library's (`playlist_id`, the page's).
fn shows_list(nav: Option<&Nav>, playlist_id: Option<&str>, id: &str) -> bool {
    matches!(nav, Some(Nav::Playlist(c)) if c.id == id) || playlist_id == Some(id)
}

/// What was taken out of noobify's library and stays on Spotify (see
/// `App::hide_from_library`), by id.
fn hidden_ids() -> Vec<String> {
    config::load().hidden.iter().map(|(id, _)| id.clone()).collect()
}

/// How pages/library.json is laid out now: Spotify's playlists, albums and followed
/// artists, then this. (Before, it had no number, and its artists were the library's
/// merged list: those followed here among Spotify's, not told apart.)
const LIBRARY_KEPT: u8 = 2;

/// The library kept from last time (pages/library.json, see `Msg::Library`), for the
/// sidebar to show at once: Spotify's playlists and albums less what was taken out of
/// noobify since (`hidden`, by id), and the artists followed on Spotify, all of them
/// (see `App::spotify_artists`; `shown_artists` leaves the hidden out).
/// A copy an older version kept has its artists left out till Spotify lists them
/// again: they were kept merged with those followed here, so one unfollowed here
/// since would come back as Spotify's.
fn library_kept(json: &str, hidden: &[String]) -> Option<(Vec<Card>, Vec<Card>, Vec<Card>)> {
    let (mut lists, mut albums, artists) = match serde_json::from_str::<(Vec<Card>, Vec<Card>, Vec<Card>, u8)>(json) {
        Ok((lists, albums, artists, _)) => (lists, albums, artists),
        Err(_) => {
            let (lists, albums, _merged): (Vec<Card>, Vec<Card>, Vec<Card>) = serde_json::from_str(json).ok()?;
            (lists, albums, Vec::new())
        }
    };
    for list in [&mut lists, &mut albums] {
        list.retain(|c| !hidden.contains(&c.id));
    }
    Some((lists, albums, artists))
}

/// The artists followed on Spotify that the library shows: not the hidden ones.
fn shown_artists(spotify: &[Card], hidden: &[String]) -> Vec<Card> {
    spotify.iter().filter(|c| !hidden.contains(&c.id)).cloned().collect()
}

/// Whether to stop following an artist hides them from the library (see
/// `App::hide_from_library`), rather than only ending the follow kept here: always
/// when Spotify lists them as followed (`on_spotify`), followed here too or not, since
/// Spotify would bring them back on its next answer; and, as before, when they are
/// not followed here at all.
fn unfollow_hides(here: bool, on_spotify: bool) -> bool {
    on_spotify || !here
}

/// Lets go of the page kept ready under `key`, and of any load of it going ahead of a
/// click (their ids are given, for what else is kept by them): it is made again when
/// next opened. What such a load still sends is for no page, and dropped.
fn forget_ready(ready: &mut std::collections::HashMap<String, (Instant, Page)>, ahead: &mut std::collections::HashMap<u64, (String, Page)>, key: &str) -> Vec<u64> {
    ready.remove(key);
    let going: Vec<u64> = ahead.iter().filter(|(_, (k, _))| k == key).map(|(id, _)| *id).collect();
    for id in &going {
        ahead.remove(id);
    }
    going
}

/// One of Home's cards as the library has it now (see `lists_as_now`): whether it
/// stays, a playlist renamed given its new name. So are the lists played from lately
/// before Home's grid and "Jump back in" are made of them: the history still names a
/// playlist deleted or hidden since, under the name it had when it was played.
fn list_as_now(kind: Kind, c: &mut Card, playlists: &[Card], hidden: &[String]) -> bool {
    if kind != Kind::Playlist {
        return true;
    }
    match playlists.iter().find(|p| p.id == c.id) {
        Some(p) => {
            c.name = p.name.clone();
            true
        }
        None => !library::is_own(&c.id) && !hidden.contains(&c.id),
    }
}

/// The playlists on a page of tiles and rows (Home), as the library has them now: one
/// made here and since deleted goes, as does one of Spotify's taken out of the library
/// (`hidden`, by id); one renamed has its new name. (Any other the library doesn't list
/// stays: Home shows those played from a link too.)
fn lists_as_now(page: &mut Page, playlists: &[Card], hidden: &[String]) {
    let stays = |kind: Kind, c: &mut Card| list_as_now(kind, c, playlists, hidden);
    page.tiles.retain_mut(|(kind, c)| stays(*kind, c));
    for s in &mut page.sections {
        // (A row of several kinds says each card's own, in step with its cards.)
        let mixed = s.kinds.len() == s.cards.len() && !s.kinds.is_empty();
        let (kind, kinds) = (s.kind, std::mem::take(&mut s.kinds));
        let mut at = 0;
        let mut kept = Vec::with_capacity(kinds.len());
        s.cards.retain_mut(|c| {
            let k = if mixed { kinds[at] } else { kind };
            at += 1;
            let stay = stays(k, c);
            if stay && mixed {
                kept.push(k);
            }
            stay
        });
        s.kinds = if mixed { kept } else { kinds };
    }
}

/// What is said of songs put into the playlist `name`, by how many it gained: none
/// when it held them all already (as dropping files it holds says, see `App::dropped`).
fn added_said(gained: usize, name: &str) -> String {
    match gained {
        0 => format!("Already in \"{name}\""),
        1 => format!("Added to \"{name}\""),
        n => format!("Added {n} songs to \"{name}\""),
    }
}

/// Songs put into the playlist `list` join its page, when that is `page`: at its end,
/// where they are when it is next opened, each once.
fn show_added(page: &mut Page, list: &str, songs: &[Track]) {
    if page.playlist_id.as_deref() != Some(list) || songs.is_empty() {
        return;
    }
    let mut held: std::collections::HashSet<String> = page.tracks.iter().map(|t| t.uri.clone()).collect();
    for t in songs {
        if held.insert(t.uri.clone()) {
            page.tracks.push(t.clone());
        }
    }
}

/// A song liked or unliked, on Liked Songs when that is `page`: liked, it is the
/// newest, so first (once); unliked, gone.
fn show_liked(page: &mut Page, track: &Track, on: bool) {
    page.tracks.retain(|t| t.uri != track.uri);
    if on {
        page.tracks.insert(0, Track { added_at: now_secs(), ..track.clone() });
    }
}

/// Whether the page with this key (see `page_key`) was downloaded on purpose.
fn kept_page(key: &str) -> bool {
    config::load().kept_pages.iter().any(|k| k == key)
}

/// Downloads the songs of `tracks` not in the bank yet; how many that is.
fn fetch_missing(tracks: &[Track], pri: jobs::Pri) -> usize {
    let sources: Vec<_> = tracks.iter().filter(|t| !t.unloaded() && !youtube::is_own(t)).filter_map(|t| youtube::source_for(t, true)).collect();
    let n = sources.len();
    youtube::preload(pri, sources);
    n
}

/// What a page is known to be the moment it is asked for, before its loader has sent
/// anything: its kind, and the name and picture the card clicked came with. It is put
/// up at once (see `App::go`), so the page is never an empty window while it loads;
/// the loader's own page replaces it. `album`: what is known of an album opened by its
/// id alone (see `album_known`).
fn seed_page(nav: &Nav, album: Option<Card>) -> Page {
    let named = |label: &'static str, c: &Card| Page { label, title: c.name.clone(), art: c.art.clone(), ..Default::default() };
    match nav {
        Nav::Liked => Page { label: "playlist", title: "Liked Songs".into(), ..Default::default() },
        Nav::Playlist(c) => Page { sub: jump::strip_kind_prefix(Kind::Playlist, &c.sub).to_owned(), ..named("playlist", c) },
        Nav::Album(_) => named("album", &album.unwrap_or_default()),
        Nav::Artist(ArtistRef::Channel(c)) => Page { art: None, ..named("channel", c) },
        Nav::Artist(c) => named("artist", c),
        Nav::Radio(c) => {
            let sub = jump::strip_kind_prefix(Kind::Radio, &c.sub);
            Page { sub: if sub.is_empty() { String::new() } else { format!("Songs like {sub}") }, ..named("radio", c) }
        }
        // (Titled as its answers will be: see `search_page`.)
        Nav::Search(q) => Page { label: "search", title: format!("\"{q}\""), ..Default::default() },
        Nav::YouTube(url) if url == "crates:dig" => Page { label: "dig", title: dig::SHUFFLE.into(), ..Default::default() },
        Nav::YouTube(url) => match url.strip_prefix("crate:").and_then(dig::by_name) {
            Some(cr) => Page { label: "crate", title: cr.name.into(), sub: cr.place.into(), ..Default::default() },
            None => Page::default(),
        },
        _ => Page::default(),
    }
}

/// What is already here about the album `id`, for its page's header while it loads
/// (see `seed_page`): its card on the page being left or in the library, else a song
/// from it there, or the one playing.
fn album_known(id: &str, page: &Page, library: &[Card], playing: Option<&Track>) -> Option<Card> {
    let tiles = page.tiles.iter().filter(|(kind, _)| *kind == Kind::Album).map(|(_, c)| c);
    let hero = page.hero.iter().filter(|h| h.kind == Kind::Album).map(|h| &h.card);
    let rows = page.sections.iter().flat_map(|s| s.cards.iter().enumerate().filter(|(i, _)| s.kind_of(*i) == Kind::Album).map(|(_, c)| c));
    if let Some(c) = tiles.chain(hero).chain(rows).chain(library).find(|c| c.id == id) {
        return Some(c.clone());
    }
    let songs = page.tracks.iter().chain(page.sections.iter().flat_map(|s| &s.tracks)).chain(playing);
    songs.filter(|t| !id.is_empty() && t.album_id == id).map(|t| Card { id: id.to_owned(), name: t.album.clone(), art: t.art_big.clone().or(t.art.clone()), ..Default::default() }).next()
}

/// Whether a page has anything of its own to show yet under its header.
fn page_bare(page: &Page) -> bool {
    page.tracks.is_empty() && page.sections.is_empty() && page.tiles.is_empty() && page.hero.is_none()
}

/// What a page says where its songs and rows will be while it loads with none to show
/// yet, so it is never an empty window meanwhile. None once anything is there, when it
/// failed (that is said instead), and for the pages that say it in words of their own
/// (Home, a playlist, a radio, the Dig).
pub(crate) fn loading_line(nav: Option<&Nav>, page: &Page, loading: bool, failed: bool) -> Option<&'static str> {
    if !loading || failed || !page_bare(page) || matches!(nav, Some(Nav::Home)) || matches!(page.label, "playlist" | "radio" | "dig") {
        return None;
    }
    Some(if matches!(nav, Some(Nav::Search(_))) { "Searching\u{2026}" } else { "Loading\u{2026}" })
}

/// Whether two places are the same page: an artist, playlist or channel by its id
/// (by its name, for one known only by name), a row opened in full by its title and
/// what it holds.
fn same_page(a: &Nav, b: &Nav) -> bool {
    let same_card = |a: &Card, b: &Card| a.id == b.id && (!a.id.is_empty() || a.name == b.name);
    match (a, b) {
        (Nav::Home, Nav::Home) | (Nav::Liked, Nav::Liked) | (Nav::NowPlaying, Nav::NowPlaying) | (Nav::Settings, Nav::Settings) | (Nav::Stats, Nav::Stats) => true,
        (Nav::Playlist(a), Nav::Playlist(b)) | (Nav::Radio(a), Nav::Radio(b)) => same_card(a, b),
        // (A channel's page and an artist's are two pages, whatever their ids.)
        (Nav::Artist(a), Nav::Artist(b)) => a.channel() == b.channel() && same_card(a, b),
        (Nav::Album(a), Nav::Album(b)) | (Nav::Search(a), Nav::Search(b)) | (Nav::YouTube(a), Nav::YouTube(b)) => a == b,
        (Nav::Shelf(a), Nav::Shelf(b)) => a.title == b.title && a.cards.len() == b.cards.len() && a.cards.iter().zip(&b.cards).all(|(a, b)| a.id == b.id),
        _ => false,
    }
}

/// A page Back or Forward goes to, and how far down it was scrolled when it was left.
#[derive(Clone)]
struct Been {
    nav: Nav,
    down: f32,
}

impl From<Nav> for Been {
    fn from(nav: Nav) -> Self {
        Been { nav, down: 0.0 }
    }
}

/// Leaving `cur` (scrolled `down` far) for `to` by a click (see `App::open`): the page
/// left is kept for the back button, and what was ahead is let go of. Not when `to` is
/// the page already open (an artist's own name on their page, the Dig's filters
/// changed): that is the same place shown again, and going back from it leads where it
/// led before.
fn leave_for(back: &mut Vec<Been>, forward: &mut Vec<Been>, cur: Option<&Nav>, down: f32, to: &Nav) {
    if cur.is_some_and(|cur| same_page(cur, to)) {
        return;
    }
    back.extend(cur.map(|nav| Been { nav: nav.clone(), down }));
    keep_to_the_limit(back);
    forward.clear();
}

/// How many pages Back (and Forward) keep: as many as a browser's menu shows a long
/// way back, and no more, so a long session browsing does not hold on to every page
/// it passed through. The oldest go first.
const HISTORY_KEPT: usize = 100;

fn keep_to_the_limit(list: &mut Vec<Been>) {
    if list.len() > HISTORY_KEPT {
        list.drain(..list.len() - HISTORY_KEPT);
    }
}

/// A step back (`from` the back list, `to` the forward one) or forward (the other way
/// round), leaving `cur` scrolled `down` far: the page to go to, if there is one.
fn step(from: &mut Vec<Been>, to: &mut Vec<Been>, cur: Option<Nav>, down: f32) -> Option<Been> {
    let next = from.pop()?;
    to.extend(cur.map(|nav| Been { nav, down }));
    keep_to_the_limit(to);
    Some(next)
}

/// Whether what a worker found for the page loading under `id` is still wanted: that
/// load is still the one on screen (`current`, see `App::page_id`). What a page left
/// behind sends late is dropped, never applied to (or gone to from) the next one.
/// So for a page asked for by a click in a visit (`Msg::Open`): by the visit now.
fn still_wanted(id: u64, current: u64) -> bool {
    id == current
}

/// Whether a growing page is (finding its next batch, at its end) once a batch has
/// arrived (`Msg::Grew`): `here`, it is this page's, which is no longer waiting and is
/// at its end if the batch was `empty`. A batch for a page since left changes nothing
/// of this one's (leaving a page lets go of its batch: see `App::go`).
fn grew(now: (bool, bool), here: bool, empty: bool) -> (bool, bool) {
    if here { (false, empty) } else { now }
}

/// Whether the page of this label grows at its end: the Dig as it is listened to, a
/// radio as it is scrolled too (see `Msg::Grew`).
fn grows(label: &str) -> bool {
    matches!(label, "dig" | "radio")
}

/// What a page is known by, for keeping a copy of it; None for one not kept.
fn page_key(nav: &Nav) -> Option<String> {
    Some(match nav {
        Nav::Home => "home".to_owned(),
        Nav::Liked => "liked".to_owned(),
        Nav::Playlist(c) => format!("playlist-{}", c.id),
        Nav::Album(id) => format!("album-{id}"),
        Nav::Artist(c) if !c.channel() && !c.id.is_empty() => format!("artist-{}", c.id),
        // (By a hash of where it is: a link, or an upload's uri.)
        Nav::Artist(ArtistRef::Channel(c)) => {
            let hash = crate::hash::fnv1a64(c.id.bytes());
            format!("channel-{hash:016x}")
        }
        // A shuffle through the crates as the filter is now set.
        Nav::YouTube(url) if url == "crates:dig" => {
            let cfg = config::load();
            dig_key(&cfg.dig, &cfg.discogs)
        }
        _ => return None,
    })
}

/// A page still loading ahead, as it becomes the page on screen: a Dig's songs so far
/// without what was turned down since they were picked (`wanted`: `dig::still_wanted`),
/// as one already made ready is opened; any other page as it is.
fn ahead_as_opened(key: &str, page: Page, wanted: impl FnOnce(Vec<Track>) -> Vec<Track>) -> Page {
    if !is_dig(key) {
        return page;
    }
    Page { tracks: wanted(page.tracks.clone()), ..page }
}

/// What a Dig is kept under: its filter as set, and, when it draws from Discogs, what
/// that draw is kept to (`discogs::Wanted`), which is no part of the crates' filter.
fn dig_key(dig: &dig::Filter, discogs: &discogs::Wanted) -> String {
    let mut said = serde_json::to_string(dig).unwrap_or_default();
    if dig.mode == 4 {
        said.push_str(&serde_json::to_string(discogs).unwrap_or_default());
    }
    let hash = crate::hash::fnv1a64(said.bytes());
    format!("dig-{hash:016x}")
}

/// Stable key identifying an exportable list page for persisted export resume.
pub(crate) fn export_page_key(nav: Option<&Nav>, title: &str) -> String {
    if let Some(k) = nav.and_then(page_key) {
        return k;
    }
    match nav {
        Some(Nav::Radio(c)) => format!("radio-{}", c.id),
        Some(Nav::YouTube(url)) => format!("yt-{url}"),
        _ => format!("title-{}", export::sanitize_folder_name(title)),
    }
}

/// Where the ids of pages loading ahead start: well apart from the page on screen's
/// (which `load_id` counts up from 0).
const AHEAD_IDS: u64 = 1 << 62;

/// A new id for a page loading ahead, never one given before (`last` is the last given).
fn next_ahead_id(last: &mut u64) -> u64 {
    *last += 1;
    *last
}

/// A page loading ahead: its place in the queue, and where it holds a `Waited`.
struct Hurry {
    ticket: jobs::Ticket,
    waited: Arc<std::sync::Mutex<Option<jobs::Waited>>>,
}

/// Where the Dig made ready ahead is kept between runs, so the first Dig after
/// starting opens at once too: (its key, when it was made, the page).
fn dig_file() -> std::path::PathBuf {
    config::dir().join("pages").join("dig-next.json")
}

/// A Dig made ready ahead: a fresh shuffle each time it is opened, so it is used once.
fn is_dig(key: &str) -> bool {
    key.starts_with("dig-")
}

/// How long a page kept in memory is as good as a fresh one. A Dig made ready ahead
/// keeps longer: its songs are counted as dug already, and wasting them costs songs.
fn fresh_for(key: &str) -> Duration {
    if is_dig(key) { Duration::from_secs(1800) } else { HOME_TTL }
}

/// Pages that change little while noobify is open, so a copy a few minutes old is as
/// good as a fresh one: they are kept in memory, and can be got ready ahead.
fn keeps(nav: &Nav) -> bool {
    matches!(nav, Nav::Home | Nav::Album(_)) || matches!(nav, Nav::Artist(c) if c.channel() || !c.id.is_empty()) || matches!(nav, Nav::YouTube(u) if u == "crates:dig")
}

/// With `--trace`, notes how long after launch each step finished, in trace.log
/// in the settings folder. For finding what is slow.
/// A test run (`--offscreen`): off the desktop, and with nothing that reaches past
/// it either. It makes no sound, leaves the media keys and the feed for plugins to
/// the real noobify, shows nothing on Discord and looks for no updates, so a test
/// can never be heard or mistaken for the real one. `--bench` is the same, but the
/// window is on the screen (drawing costs are only real for a window that is seen).
pub(crate) fn offscreen() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFF.get_or_init(|| crate::args::all().any(|a| a == "--offscreen" || a == "--bench"))
}

/// Whether the window can be seen: not minimized (nor covered, where Windows says), nor put
/// away in the tray.
pub(crate) fn in_view(ctx: &egui::Context) -> bool {
    if ctx.viewport_id() == egui::ViewportId::ROOT && overlay::away() {
        return false;
    }
    ctx.input(|i| i.viewport().minimized != Some(true) && i.viewport().occluded != Some(true))
}

/// Whether what moves should move now: while the window can be seen, and, when
/// `only_focused`, while it has the focus. Minimized, everything rests.
pub(crate) fn lively(ctx: &egui::Context, only_focused: bool) -> bool {
    in_view(ctx) && (!only_focused || bench() || ctx.input(|i| i.focused))
}

/// A demo run for screenshots (NOOBIFY_DEMO_ART names a folder of covers): covers on
/// everything, and a visualiser that moves though nothing is heard.
pub(crate) fn showcase() -> bool {
    crate::args::var_os("NOOBIFY_DEMO_ART").is_some()
}

/// Real songs for screenshots, so they look like what people see: `set.json` in the
/// NOOBIFY_DEMO_ART folder, beside the covers it names (fetched from Deezer and
/// LRCLIB). Without it the demo has songs of its own.
#[derive(serde::Deserialize, Default)]
pub(crate) struct ShowSet {
    pub songs: Vec<ShowSong>,
    pub artists: Vec<ShowPic>,
    pub playlists: Vec<ShowPic>,
    /// The first song's lyrics: (ms, line).
    pub lyrics: Vec<(u32, String)>,
    /// Made-up friends for `--party`, in place of the demo's own (see `along::demo_party`).
    #[serde(default)]
    pub party: Vec<ShowFriend>,
    /// The made-up name knocking on that party.
    #[serde(default)]
    pub knock: String,
}

/// A made-up friend in the showcase's party: never a real person.
#[derive(serde::Deserialize, Clone)]
pub(crate) struct ShowFriend {
    pub name: String,
    /// Their picture's file name, beside the covers; none for the letter of their name.
    #[serde(default)]
    pub picture: String,
    /// How the song plays for them: "playing" (the default), "soundcloud" or "ready".
    #[serde(default)]
    pub status: String,
}

/// Whether `size` bytes from `url` are a cover: YouTube answers a still it doesn't have
/// with a tiny grey one. (A file on this PC is what it is, however small.)
fn is_cover(url: &str, size: usize) -> bool {
    url.starts_with("file://") || size > 3000
}

#[derive(serde::Deserialize, Clone)]
pub(crate) struct ShowSong {
    pub name: String,
    pub artist: String,
    pub album: String,
    pub secs: u32,
    pub cover: String,
}

#[derive(serde::Deserialize, Clone)]
pub(crate) struct ShowPic {
    pub name: String,
    pub cover: String,
}

pub(crate) fn show_set() -> Option<&'static ShowSet> {
    static SET: std::sync::OnceLock<Option<(String, ShowSet)>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        let dir = crate::args::var("NOOBIFY_DEMO_ART")?;
        let set: ShowSet = serde_json::from_slice(&std::fs::read(std::path::Path::new(&dir).join("set.json")).ok()?).ok()?;
        (!set.songs.is_empty()).then(|| (dir.replace('\\', "/"), set))
    })
    .as_ref()
    .map(|(_, s)| s)
}

/// A picture of the showcase set, by its file name.
pub(crate) fn show_pic(file: &str) -> Option<String> {
    let dir = crate::args::var("NOOBIFY_DEMO_ART")?;
    Some(format!("file://{}/{file}", dir.replace('\\', "/")))
}

/// The demo's songs a search for `q` finds: those whose title, artist or album hold
/// every word of it, the title's own first.
fn demo_found(tracks: &[Track], q: &str) -> Vec<Track> {
    let mut found: Vec<Track> = tracks.iter().filter(|t| holds_words(q, &format!("{} {} {}", t.name, t.artists, t.album))).cloned().collect();
    found.sort_by_key(|t| !holds_words(q, &t.name));
    found
}

/// The demo's crates, for the site's clips (a developer build's `--demo`): every crate
/// once, under its part of the world (`place`) or its kind of music, as the crates'
/// own pages list them. `art` is the cover for the crate at that place in
/// `dig::CRATES`: one of the demo's, as none is looked up.
#[cfg(any(feature = "dev", test))]
fn demo_crates(place: bool, art: &dyn Fn(usize) -> Option<String>) -> Vec<Section> {
    let groups: &[&str] = if place { &dig::REGIONS } else { &dig::FAMILIES };
    groups
        .iter()
        .enumerate()
        .map(|(g, title)| {
            let of = |c: &dig::Crate| if place { c.region } else { c.family } as usize;
            let cards = dig::CRATES.iter().enumerate().filter(|(_, c)| of(c) == g).map(|(i, c)| dig::card(c, art(i))).collect();
            Section { title: (*title).into(), kind: Kind::YtList, cards, shelf: false, more: Vec::new(), kinds: Vec::new(), row: 0, waiting: false, slot: 0, tracks: Vec::new(), note: String::new(), repeat: None }
        })
        .collect()
}

/// The demo's radio of the song `seed` (its uri), for the site's clips (a developer
/// build's `--demo`): that song first, then the demo's other songs in an order of the
/// radio's own, the same each time, with nothing looked up. A radio of anything else
/// is the demo's songs as they come.
#[cfg(any(feature = "dev", test))]
fn demo_radio(mut tracks: Vec<Track>, seed: &str) -> Vec<Track> {
    let Some(at) = tracks.iter().position(|t| t.uri == seed) else { return tracks };
    let first = tracks.remove(at);
    // (FNV-1a over the seed and the song, its bits then stirred so the last letters
    // count as the first do: a place for each that only the two decide.)
    let place = |t: &Track| {
        let h = crate::hash::fnv1a64(seed.bytes().chain(t.uri.bytes()));
        (h ^ (h >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    };
    tracks.sort_by_key(place);
    tracks.insert(0, first);
    tracks
}

/// Whether `text` holds every word of `q`, in any case.
fn holds_words(q: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    q.split_whitespace().all(|w| text.contains(&w.to_lowercase()))
}

/// A picture of the showcase set itself, by its file name (none for an empty name).
pub(crate) fn show_bytes(file: &str) -> Option<Vec<u8>> {
    let dir = crate::args::var("NOOBIFY_DEMO_ART").filter(|_| !file.is_empty())?;
    std::fs::read(std::path::Path::new(&dir).join(file)).ok()
}

/// A `--bench` run: a test run whose window is on the screen, animating as if it
/// had the focus (with `--blur`, as it does without the focus).
pub(crate) fn bench() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::args::all().any(|a| a == "--bench") && !crate::args::all().any(|a| a == "--blur"))
}

/// Songs whose words came back not to be kept (not timed to the upload yet), with when.
static LYRICS_LATELY: std::sync::Mutex<Option<std::collections::HashMap<String, Instant>>> = std::sync::Mutex::new(None);

/// Whether this song's words came back unkept in the last half minute.
fn lyrics_lately(uri: &str) -> bool {
    LYRICS_LATELY.locked().get_or_insert_with(Default::default).get(uri).is_some_and(|at| at.elapsed() < Duration::from_secs(30))
}

/// Clears any recent lyrics retry backoff for `uri` (both record and video keys) so
/// "Wrong lyrics?" in Sync re-fetches immediately.
pub(crate) fn clear_lyrics_lately(uri: &str) {
    let on_video = format!("{uri}{LYRICS_ON_VIDEO}");
    LYRICS_LATELY.locked().get_or_insert_with(Default::default).retain(|k, _| k != uri && !k.starts_with(&on_video));
}

/// Locks what the screen and the background share. A task that panicked while holding
/// the lock leaves it poisoned, but what it guards is still whole enough to go on
/// with (a list, a few fields): taken up as it is, rather than the panic spreading to
/// whatever locks it next, the screen included.
pub(crate) fn lock<T: ?Sized>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `lock`, as a method: `player.state.locked()`, through an `Arc` as well.
pub(crate) trait Locked<T: ?Sized> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T: ?Sized> Locked<T> for std::sync::Mutex<T> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T> {
        lock(self)
    }
}

fn trace(what: &str) {
    use std::io::Write;
    static START: std::sync::OnceLock<Option<Instant>> = std::sync::OnceLock::new();
    let Some(start) = START.get_or_init(|| crate::args::all().any(|a| a == "--trace").then(Instant::now)) else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config::dir().join("trace.log")) {
        let _ = writeln!(f, "{:7.2}s  {}", start.elapsed().as_secs_f32(), secrets::redacted(what));
    }
}

fn liked_card() -> Card {
    Card { id: "liked".into(), name: "Liked Songs".into(), sub: "Playlist".into(), ..Default::default() }
}

/// send, but only while id is still the page on screen (live): what a search or page left
/// behind, arriving after the user went on, is dropped and never shown on the next one.
fn only_while_live(live: Arc<std::sync::atomic::AtomicU64>, id: u64, send: impl Fn(Msg)) -> impl Fn(Msg) {
    move |m| {
        if live.load(Ordering::Relaxed) == id {
            send(m);
        }
    }
}
/// What `soundcloud_late` goes on from once a search's page is sent: its top cards, and
/// whether they or the top result are named (so neither gives way).
struct SearchSent {
    tiles: Vec<(Kind, Card)>,
    named: bool,
}

/// A search's whole page from what has answered so far (`found`: the record services
/// alone at first, then with YouTube's uploads, see `search::songs_as_found`) and the
/// listener's own songs and playlists that match: its songs, top cards and top result,
/// and each shelf in its slot. Sent whole each time, so a page never shows with half
/// its shelves. `artist_called` asks the catalogue for an artist by name (the artist of
/// the album a search names, when the answers don't have them). `shown`: the top cards
/// and top result of this search's page as sent before; with the same cards named
/// now, that top result stays (YouTube's uploads joining don't change it).
fn search_page(q: &str, found: &search::Songs, own_songs: &[Track], own_lists: &[Card], artist_called: &dyn Fn(&str) -> Option<Card>, shown: Option<&(Vec<(Kind, Card)>, Option<Hero>)>) -> (Page, SearchSent) {
    // The album and the artist the search names, as cards at the top.
    let top = search::top_cards(q, found.meant.as_ref().map(|m| &m.0), found.artist.as_ref());
    let tile = |(artist, c): (bool, Card)| (if artist { Kind::Artist } else { Kind::Album }, c);
    let sub = search::subtitle(found, top.iter().find(|c| c.0).map(|c| &c.1));
    let named_artist = top.iter().any(|c| c.0);
    // The top result, from every source at once (see `search::top_result`).
    let hero = {
        let c = search::candidates(&top, found.artist.as_ref(), &found.tracks, own_songs, own_lists);
        search::top_result(q, &c.iter().map(|x| x.0.clone()).collect::<Vec<_>>()).map(|i| Hero::of(&c[i]))
    };
    let tiles: Vec<(Kind, Card)> = top.into_iter().map(tile).collect();
    let same_cards = |before: &[(Kind, Card)]| before.len() == tiles.len() && before.iter().zip(&tiles).all(|(a, b)| a.0 == b.0 && a.1.id == b.1.id);
    let hero = match shown {
        Some((before, Some(stays))) if same_cards(before) => Some(stays.clone()),
        _ => hero,
    };
    let hero_named = hero.as_ref().is_some_and(|h| h.named(q));
    // YouTube's songs found (remixes, live takes, songs no record service has), for
    // their own shelf.
    let uploads: Vec<Track> = found.tracks.iter().filter(|t| arrange::Place::of(&t.uri) == arrange::Place::YouTube).cloned().collect();
    let mut page = Page { label: "search", title: format!("\"{q}\""), sub, tracks: found.tracks.clone(), tiles: tiles.clone(), hero, ..Default::default() };
    let (from_catalogue, meant) = (found.from_catalogue, &found.meant);
    let r = found.spotify.clone().unwrap_or_default();
    let (mut albums, mut artists) = if from_catalogue { (found.albums.clone(), found.artists.clone()) } else { (r.albums, r.artists) };
    // Naming an album, its artist leads the artists, and those only
    // spelled alike ("O Mandrake" for "drake") go.
    if let Some((m, _)) = meant {
        let words: Vec<String> = q.split_whitespace().map(lyrics::norm).filter(|w| !w.is_empty()).collect();
        let lead = m.sub.split([',', '&']).next().unwrap_or_default().trim().to_owned();
        let found = artists.iter().position(|a| a.name.eq_ignore_ascii_case(&lead)).map(|i| artists.remove(i));
        artists.retain(|a| a.name.split_whitespace().map(lyrics::norm).filter(|w| !w.is_empty()).all(|w| words.iter().any(|q| catalog::near(q, &w))));
        let theirs = found.or_else(|| if from_catalogue { artist_called(&lead) } else { None });
        artists.splice(0..0, theirs);
    }
    // The album meant first, and one card for each album: the
    // catalogue lists the clean and explicit editions apart.
    if let Some((m, _)) = meant {
        albums.sort_by_key(|a| !(lyrics::norm(&a.name) == lyrics::norm(&m.name) && a.sub == m.sub));
    }
    let mut seen = Vec::new();
    albums.retain(|a| {
        let key = (lyrics::norm(&a.name), a.sub.to_lowercase());
        !seen.contains(&key) && { seen.push(key); true }
    });
    // The listener's own playlists first among the playlists.
    // (Each once: a playlist of Spotify's the listener follows is in both.)
    let mut lists: Vec<Card> = Vec::new();
    for c in own_lists.iter().cloned().chain(r.playlists) {
        if !lists.iter().any(|l| l.id == c.id) {
            lists.push(c);
        }
    }
    for (slot, title, kind, cards) in [(SLOT_ARTISTS, "Artists", Kind::Artist, artists), (SLOT_ALBUMS, "Albums", Kind::Album, albums), (SLOT_PLAYLISTS, "Playlists", Kind::Playlist, lists)] {
        if !cards.is_empty() {
            put_section(&mut page, Section { slot, ..shelf(title, kind, cards) });
        }
    }
    if !own_songs.is_empty() {
        put_section(&mut page, Section { slot: SLOT_LIBRARY, tracks: own_songs.to_vec(), ..shelf("In your library", Kind::YtVideo, Vec::new()) });
    }
    if !uploads.is_empty() {
        put_section(&mut page, uploads_shelf(SLOT_YOUTUBE, uploads));
    }
    (page, SearchSent { tiles, named: named_artist || hero_named })
}

/// SoundCloud's part of a search, sent as it arrives, after the page is done: its shelf, the
/// artist only it knows (beside the album's card; a named artist from the record services is
/// never replaced), and its songs for its own tab. late drops what a search left behind.
/// `named`: the record services named the artist, or the top result is named exactly by
/// the search, so neither gives way. Its shelf is "From SoundCloud" (see `uploads_shelf`).
fn soundcloud_late(id: u64, q: &str, mut tiles: Vec<(Kind, Card)>, named: bool, sounds: crate::pool::Handle<Vec<Track>>, late: impl Fn(Msg)) {
    let sound_tracks = sounds.join().unwrap_or_default();
    if !sound_tracks.is_empty() {
        late(Msg::Section(id, uploads_shelf(SLOT_SOUNDCLOUD, sound_tracks.clone())));
    }
    if !named {
        let artist = search::meant_on_soundcloud(q, &sound_tracks);
        let album = tiles.iter().find(|t| t.0 == Kind::Album).map(|t| t.1.clone());
        let top = search::top_cards(q, album.as_ref(), artist.as_ref());
        if top.iter().any(|c| c.0) {
            // The top result gives way to them once (it wasn't named exactly), then stays.
            if let Some((_, c)) = top.iter().find(|c| c.0) {
                late(Msg::Hero(id, Hero { kind: Kind::Artist, card: c.clone(), track: None, place: "SoundCloud".into() }));
            }
            tiles = top.into_iter().map(|(artist, c)| (if artist { Kind::Artist } else { Kind::Album }, c)).collect();
            late(Msg::Tiles(id, tiles));
        }
    }
    if !sound_tracks.is_empty() {
        late(Msg::Tracks(id, sound_tracks));
    }
}
/// A search's "From YouTube" (`SLOT_YOUTUBE`: YouTube's songs found) or "From
/// SoundCloud" (`SLOT_SOUNDCLOUD`: SoundCloud's that play without a subscription, most
/// remixes and edits no record service has), in the search's order, each once.
fn uploads_shelf(slot: u8, songs: Vec<Track>) -> Section {
    let mut tracks: Vec<Track> = Vec::new();
    for t in songs {
        if !tracks.iter().any(|k| k.uri == t.uri) {
            tracks.push(t);
        }
    }
    let title = if slot == SLOT_SOUNDCLOUD { "From SoundCloud" } else { "From YouTube" };
    Section { slot, tracks, ..shelf(title, Kind::YtVideo, Vec::new()) }
}

/// The listener's playlists for a search to look through: those made here and those
/// the sidebar lists (Spotify's, under the names given here), each once.
fn library_lists(sidebar: &[Card]) -> Vec<Card> {
    let mut all = library::playlists(&[]);
    for c in sidebar {
        if !all.iter().any(|k| k.id == c.id) {
            all.push(c.clone());
        }
    }
    all
}

/// The stretch Home's "On repeat" shows (`stats::Window`, by its place in `Window::ALL`),
/// as last picked this session: six months at first.
static REPEAT_WINDOW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

fn repeat_window() -> stats::Window {
    stats::Window::ALL[(REPEAT_WINDOW.load(Ordering::Relaxed) as usize).min(2)]
}

fn set_repeat_window(w: stats::Window) {
    let at = stats::Window::ALL.iter().position(|x| *x == w).unwrap_or(1);
    REPEAT_WINDOW.store(at as u8, Ordering::Relaxed);
}

/// Whether "On repeat" worked out over `w` may be shown: it is the stretch picked now
/// (None: a row that isn't "On repeat").
fn repeat_is_current(w: Option<stats::Window>) -> bool {
    w.is_none_or(|w| w == repeat_window())
}

/// Spotify's most played songs for each stretch, as last answered (when, the songs):
/// asked again after half an hour at most, as Home's other rows are (`dig::HOME_ASKS_EVERY`).
static SPOTIFY_TOP: std::sync::Mutex<Vec<(&'static str, u64, Vec<Track>)>> = std::sync::Mutex::new(Vec::new());

/// Home's "On repeat" over `w`: Spotify's most played songs when signed in and it has
/// some (one request, kept half an hour), else this PC's log's (`stats::top_tracks_in`),
/// at once whatever went wrong with Spotify's (see `home::on_repeat`). None for someone
/// with nothing played anywhere yet. Nothing is asked of YouTube.
fn on_repeat_row(api: Option<&Api>, w: stats::Window) -> Option<Section> {
    let now = now_secs();
    let here: Vec<Track> = stats::top_tracks_in(&stats::shared(), now, w, 30).into_iter().map(|t| t.0).collect();
    let range = w.spotify_range();
    let spotify = api.filter(|a| a.connected()).map(|a| {
        let kept = lock(&SPOTIFY_TOP).iter().find(|k| k.0 == range && now.saturating_sub(k.1) < dig::HOME_ASKS_EVERY).map(|k| k.2.clone());
        kept.map(Ok).unwrap_or_else(|| {
            let got = a.top_tracks_in(range);
            if let Ok(songs) = &got {
                let mut all = lock(&SPOTIFY_TOP);
                all.retain(|k| k.0 != range);
                all.push((range, now, songs.clone()));
            }
            got
        })
    });
    let connected = spotify.is_some();
    let (from, tracks) = home::on_repeat(spotify, here);
    if tracks.is_empty() && !connected && stats::shared().is_empty() {
        return None;
    }
    Some(Section { row: HOME_ROW_REPEAT, tracks, note: from.said().into(), repeat: Some(w), ..shelf("On repeat", Kind::YtVideo, Vec::new()) })
}

/// The albums these tracks come from, in order, without repeats.
fn distinct_albums(tracks: &[Track]) -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    for t in tracks {
        if !t.album_id.is_empty() && !out.iter().any(|c| c.id == t.album_id) {
            out.push(Card {
                id: t.album_id.clone(),
                name: t.album.clone(),
                sub: t.artists.clone(),
                art: t.art_big.clone(),
                date: String::new(),
                by: t.credits.clone(),
                added: 0,
                explicit: false,
            });
        }
    }
    out
}

fn shelf(title: &str, kind: Kind, cards: Vec<Card>) -> Section {
    Section { title: title.into(), kind, cards, shelf: true, more: Vec::new(), kinds: Vec::new(), row: 0, waiting: false, slot: 0, tracks: Vec::new(), note: String::new(), repeat: None }
}

/// The station that plays songs like an artist's.
fn artist_radio(id: &str, name: &str, art: Option<String>) -> Card {
    // (A YouTube channel or SoundCloud profile is known by its link.)
    let uri = if catalog::is_found(id) || id.starts_with("https://") { id.to_owned() } else { format!("spotify:artist:{id}") };
    Card { id: uri, name: format!("{name} Radio"), sub: name.to_owned(), art, date: String::new(), by: vec![(name.to_owned(), id.to_owned())], added: 0, explicit: false }
}

impl App {
    /// Whether the list behind a card is known, without fetching it, to hold no song a
    /// radio could start from (see `radio::bare`): Liked Songs with none liked here and
    /// none on Spotify as last read, a playlist made here with none put in, one of
    /// Spotify's that Spotify says is empty with none added here. An album, a crate or
    /// a YouTube playlist isn't known until opened: its radio says so if it comes to it.
    pub(crate) fn radio_bare(&self, kind: Kind, c: &Card) -> bool {
        radio_bare(kind, c, self.demo, self.no_spotify)
    }
}

/// `App::radio_bare`, for a run with `demo` songs or `no_spotify`.
pub(crate) fn radio_bare(kind: Kind, c: &Card, demo: bool, no_spotify: bool) -> bool {
    if demo {
        return false;
    }
    match kind {
        Kind::Liked => !youtube::saved_usable() && (no_spotify || shelf::liked_count() == Some(0)) && !snapshot_file(&Nav::Liked).is_some_and(|f| f.exists()),
        Kind::Playlist if library::is_own(&c.id) => !youtube::extras_usable(&c.id),
        Kind::Playlist => crate::lists::length(&c.id) == Some(0) && !youtube::extras_usable(&c.id),
        _ => false,
    }
}

/// The radio of a card of `kind`: a list's (see `radio::list_card`), or an artist's.
/// None for a radio's own card, or a video's.
fn list_radio(kind: Kind, c: &Card, songs: Option<&[Track]>) -> Option<Card> {
    let what = match kind {
        Kind::Album => "album",
        Kind::Playlist => "playlist",
        Kind::Liked => "liked",
        Kind::YtList => "list",
        Kind::Artist => return Some(artist_radio(&c.id, &c.name, c.art.clone())),
        Kind::Radio | Kind::YtVideo => return None,
    };
    let id = if kind == Kind::Liked { "" } else { &c.id };
    Some(radio::list_card(what, id, &c.name, c.art.clone(), songs))
}

/// What a radio was started from, as a page to go to, with its name as the radio's
/// page says it: the artist's page, the album or the list itself, a song's artist.
/// None where what it is from has no page (a song that names nobody).
fn radio_seed(c: &Card) -> Option<(String, Nav)> {
    let page = |id: &str, name: &str| Card { id: id.to_owned(), name: name.to_owned(), ..Default::default() };
    match radio::seed_of(c) {
        radio::Seed::Artist(id, name) if !id.is_empty() && !name.is_empty() => {
            let nav = match id.strip_prefix("spotify:artist:") {
                Some(own) => Nav::artist(Card { sub: "Artist".into(), ..page(own, &name) }),
                None if id.starts_with("https://") => Nav::channel(Card { sub: "Channel".into(), ..page(&id, &name) }),
                None => Nav::artist(Card { sub: "Artist".into(), ..page(&id, &name) }),
            };
            Some((name, nav))
        }
        // (A song's radio is said by who the song is by: "Songs like Burial".)
        radio::Seed::Song(t) if !t.artists.is_empty() => Some((t.artists.clone(), artist_page(&t))),
        radio::Seed::List(kind, id, name) => {
            let nav = match kind.as_str() {
                "liked" => Nav::Liked,
                "album" if !id.is_empty() => Nav::Album(id),
                "playlist" if !id.is_empty() => Nav::Playlist(page(&id, &name)),
                "list" if !id.is_empty() => Nav::YouTube(id),
                _ => return None,
            };
            Some((name, nav))
        }
        _ => None,
    }
}

/// The line under an artist's name: only what Spotify's session really says, which
/// is where the work begins and how much of it there is (it gives no listener counts).
/// The line under an artist's name, the same on every artist page whichever service
/// filled it in: since when, how many of each kind of release, and how many follow
/// them. `counts`: albums, singles and EPs, compilations, guest appearances.
fn artist_facts(since: Option<u16>, counts: [usize; 4], followers: Option<u64>) -> String {
    let count = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
    let [albums, singles, compilations, guest] = counts;
    let facts = [
        since.map(|year| format!("Since {year}")),
        count(albums, "album", "albums"),
        count(singles, "single or EP", "singles and EPs"),
        count(compilations, "compilation", "compilations"),
        count(guest, "guest appearance", "guest appearances"),
        followers.map(|n| format!("{} {}", catalog::grouped(n), if n == 1 { "follower" } else { "followers" })),
    ];
    facts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// The library's songs being looked up and kept behind (see `refresh_library`).
static FILLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The earliest year among these releases (their dates start with it).
fn first_year(cards: &[&Card]) -> Option<u16> {
    cards.iter().filter_map(|c| c.date.get(..4)?.parse().ok()).min()
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        egui_extras::install_image_loaders(ctx);
        // Covers come through our own loaders: saved on disk, decoded at the size they
        // are drawn, held once (as the texture) and bounded in memory.
        ctx.add_bytes_loader(Arc::new(art::Loader::new()));
        ctx.add_image_loader(Arc::new(art::Shrink::new()));
        // (Ctrl+= and Ctrl+- are noobify's own, saved: see `scale`.)
        ctx.options_mut(|o| (o.reduce_texture_memory, o.zoom_with_keyboard) = (true, false));
        scale::start(ctx);
        theme::install_fonts(ctx);
        theme::apply(ctx, theme::pal());
        theme::glass::attach(cc);
        attention::attach(cc);
        remote::window(ctx);
        overlay::start(ctx);
        update::start(ctx);

        let (tx, rx) = channel();
        let cfg = config::load();
        theme::set_still(ctx, cfg.reduce_motion.unwrap_or_else(theme::system_still));
        theme::tint_from_song(ctx, cfg.song_accent);
        let mut app = Self {
            tx,
            rx,
            client_id: cfg.client_id.clone(),
            signing_in: false,
            sign_in_began: None,
            sign_in_cancelled: false,
            no_spotify: false,
            welcome: Default::default(),
            folders_seen: 0,
            record_of: String::new(),
            notice: None,
            library_error: None,
            library_read: false,
            reconnecting: None,
            playing_from: None,
            lowered: Default::default(),
            view: Default::default(),
            chips_open: false,
            arranged: Default::default(),
            liked: Default::default(),
            yt_saved: {
                let saved = youtube::saved();
                bank::start();
                limits::pretend_from_args();
                crash::pretend_from_args();
                limits::start();
                net::start(config::load().work_offline);
                // (Only now: it asks GitHub, which a start working offline must not.)
                youtube::keep_current();
                lastfm::start();
                // A linked phone's library, kept in step (nothing until Link Phone).
                sync::start();
                // The phone's copy of the listener's own songs, when they turned it on.
                lan_server::apply_soon();
                // What the app itself fetched and exported, listed once from what is
                // there on the first start with the list (see `origin`), gently.
                let _ = std::thread::Builder::new().name("origin-fill".into()).spawn(|| {
                    lan_index::lower_this_thread();
                    origin::fill_until_kept();
                });
                // Songs imported by name alone are looked up, gently (see `resolve`).
                resolve::start();
                youtube::set_levelling(config::load().level());
                video::set_mv_audio(config::load().video_audio);
                playfirst::set_mode(config::load().fetching);
                // Downloads not finished last time (noobify closed, or the drive was
                // full) go on, from each page's last copy.
                crate::pool::spawn(|| {
                    for key in config::load().kept_pages {
                        let page = snapshot_path(&key).and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str::<Page>(&s).ok());
                        if let Some(page) = page {
                            fetch_missing(&page.tracks, jobs::Pri::Idle);
                        }
                    }
                });
                saved
            },
            toast: None,
            share_seen: None,
            share_expiry: Default::default(),
            undo: None,
            check_said: None,
            // After an update, once: what is new. (Not on a first run, which has no history.)
            // (`--news` shows it whatever was seen, for looking at it.)
            news: (crate::args::all().any(|a| a == "--news") || (cfg.seen_version != update::CURRENT && config::dir().join("history.json").exists() && !crate::args::all().any(|a| a == "--offscreen" || a == "--demo"))).then(|| cfg.seen_version.clone()),
            feedback: None,
            crash_report: None,
            toast_report: None,
            versions: None,
            dialog: None,
            end_party_ask: false,
            settings: Default::default(),
            local_edit: None,
            download_ask: None,
            export_ask: None,
            export_picking: false,
            export_job: None,
            parcel: Default::default(),
            studio: Default::default(),
            logo_clicks: Default::default(),
            body: Default::default(),
            suggest: Default::default(),
            export_notice: None,
            pending_export: export::load_pending(),
            pending_export_seen: None,
            pending_export_checking: None,
            download_fails: false,
            searching_more: None,
            save_to: None,
            lyrics: None,
            lyric_heard: Vec::new(),
            lyric_notes: None,
            notes_asked: String::new(),
            hearing: None,
            stats: None,
            stats_sum: stats::Board::default(),
            stats_span: 1,
            stats_looks: stats::Looks::default(),
            stats_looking: false,
            stats_day: None,
            stats_more: 0,
            stats_open: 0,
            stats_jump: false,
            stats_find: 0,
            growing: false,
            popular_all: false,
            releases_loading: false,
            dry: false,
            sc_cards: Vec::new(),
            sc_asked: false,
            lyric_at: usize::MAX,
            chapter_at: usize::MAX,
            chapters: None,
            facts: None,
            viz: None,
            viz_style: crate::args::all().skip_while(|a| a != "--viz").nth(1).and_then(|n| n.parse().ok()).map_or(crate::scenes::known(config::load().viz_style), crate::scenes::known),
            bar_viz: config::load().bar_viz,
            eq_on: config::load().eq_on,
            eq: config::load().eq,
            eq_dirty: false,
            unfolded: Default::default(),
            spectrum: Vec::new(),
            spectrum_peaks: Vec::new(),
            show_lyrics: config::load().lyrics,
            lyric_words: config::load().lyric_words,
            pulse: 0.0,
            beat: 0.0,
            flow: Default::default(),
            flow_preview: Default::default(),
            glow_tint: Default::default(),
            bar_tint: Default::default(),
            bar_drawn: Default::default(),
            bar_words: Vec::new(),
            bar_ear: Default::default(),
            np_viz_at: None,
            np_strip: None,
            np_theater: false,
            wide_theater: 0.0,
            wide_look: crate::scenes::OFF,
            viz_wide: config::load().viz_wide,
            viz_previewed: false,
            api: None,
            player: None,
            user: String::new(),
            playlists: {
                // Covers and pins of playlists deleted last time go (they stay a while for undo).
                crate::pool::spawn(|| {
                    library::tidy_covers(&[]);
                    pinned::tidy();
                });
                library::playlists(&[])
            },
            spotify_lists: Vec::new(),
            unliked: library::unliked(),
            albums: library::albums(&[]),
            spotify_albums: Vec::new(),
            artists: library::artists(&[]),
            spotify_artists: Vec::new(),
            lib_filter: None,
            lib_rail: config::load().lib_rail,
            lib_sort: config::load().lib_sort,
            lib_hidden: config::load().lib_hidden,
            lib_open_playing: false,
            theater_lit: false,
            lib_narrow: false,
            lib_w: cfg.lib_w,
            lib_pane: Default::default(),
            recent: Vec::new(),
            history: {
                let history = HISTORY.read(Vec::clone);
                arrange::seed_plays(&history);
                history
            },
            lib_played: arrange::HeldPlays::default(),
            heard_uri: String::new(),
            nav: None,
            back: Vec::new(),
            forward: Vec::new(),
            page_scroll: Default::default(),
            page: Page::default(),
            page_error: None,
            page_offline: false,
            loading: false,
            load_id: Arc::new(AtomicU64::new(0)),
            ready: std::collections::HashMap::new(),
            ahead: std::collections::HashMap::new(),
            ahead_ids: AHEAD_IDS,
            hurry: std::collections::HashMap::new(),
            following: None,
            crate_looked: None,
            // (`--dig-filters`: unfolded from the start, for a picture of them.)
            dig_filters_open: crate::args::all().any(|a| a == "--dig-filters"),
            hovering: None,
            dig_rest: None,
            rows_loading: Vec::new(),
            covers_asked: std::collections::HashSet::new(),
            covers_failed: Default::default(),
            prefill: Default::default(),
            prefilling: Default::default(),
            prefill_at: None,
            home_redone: None,
            home_for: String::new(),
            fresh: None,
            search: String::new(),
            typed: None,
            visit: 0,
            side_visit: 0,
            filter: String::new(),
            // (`--no-queue`: shut, for a look at the page without it.)
            side: cfg.side.unwrap_or(fluid::Side::Hidden),
            side_w: cfg.side_w,
            side_waits: cfg.side.is_none() && !crate::args::all().any(|a| a == "--no-queue"),
            side_pane: Default::default(),
            queue_drawer: false,
            drawer_from: fluid::Side::Hidden,
            lib_over: false,
            lib_drawer: false,
            queue_narrow: false,
            side_party: false,
            side_chat: false,
            party_settings: false,
            side_before_party: fluid::Side::Hidden,
            queue_drag: None,
            list_drag: None,
            queue_to_top: false,
            lib_drag: None,
            title_edit: None,
            // The oldest section starts shut: what was just played is what is looked for.
            recent_folded: ["Earlier"].into_iter().collect(),
            search_tab: (0, 0, 0),
            search_top: (u64::MAX, Vec::new()),
            shortcuts: crate::args::all().any(|a| a == "--keys"),
            panel: None,
            panel_tried: false,
            queue_tab: 0,
            suggested: None,
            volume: cfg.volume,
            muted: None,
            seeking: None,
            backdrop: None,
            backdrop_was: None,
            dressed: false,
            moving: None,
            cover_fade: Default::default(),
            art_for: String::new(),
            big_art: None,
            lyric_kept: Default::default(),
            lyric_asked: Default::default(),
            lyric_video_none: Default::default(),
            lyric_untimed: Default::default(),
            lyric_second: u32::MAX,
            video_on: config::load().video,
            theater: config::load().theater,
            video_share: config::load().video_share,
            video_focus: config::load().video_focus,
            video_full: false,
            popup_was_open: false,
            calm: config::load().calm,
            viz_idle: None,
            video_kind: Default::default(),
            rematched: None,
            revoicing: None,
            revoice_seen: 0,
            focus_since: None,
            gate_in: Default::default(),
            video: None,
            video_reopen: Default::default(),
            demo: crate::args::all().any(|a| a == "--demo"),
            // A first run's, once its sign-in is done (until then the start screen is
            // all that shows). `--tour 3` opens it on its third step, for looking at it.
            tour: tour::Tour::wanted(cfg.tour_seen, crate::args::all().skip_while(|a| a != "--tour").nth(1).and_then(|n| n.parse().ok()), crate::offscreen() || crate::args::all().any(|a| a == "--demo")),
        };
        // A first run has nothing to be told about: this is the version it knows.
        if app.news.is_none() && !config::dir().join("history.json").exists() {
            config::update(|c| c.seen_version = update::CURRENT.to_owned());
        }
        app.watch_wallpaper(ctx);
        app.wait_back(ctx);
        // (A test's lines are taken from the first screen on, before there is a player.)
        #[cfg(feature = "e2e")]
        crate::e2e::start();
        if !app.demo {
            app.dig_from_disk();
            // `--add-folder <folder>` (as often as wanted), in a test run: kept as a
            // music folder, as one picked is, with no dialog.
            let mut line = crate::args::all().peekable();
            while let Some(a) = line.next() {
                if a == "--add-folder" && crate::offscreen() && let Some(dir) = line.next() {
                    folders::add(std::path::Path::new(&dir));
                }
            }
            folders::start(ctx.clone());
        }
        if app.demo {
            app.start_demo(ctx);
        } else if cfg.youtube_only {
            app.start_without_spotify(ctx);
        } else if !cfg.client_id.is_empty() && !cfg.refresh_token.is_empty() {
            app.resume(ctx, &cfg.refresh_token);
        }
        app
    }

    /// Each time this PC is back online (see `net`), the window's turns: the page on
    /// screen, then the lyrics shown.
    fn wait_back(&self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let mut seen = net::returns();
            loop {
                net::wait_back(net::Turn::Page, &mut seen);
                if tx.send(Msg::Back(net::Turn::Page)).is_err() {
                    break;
                }
                if net::wait_turn(net::Turn::Lyrics, Duration::from_secs(60)) && tx.send(Msg::Back(net::Turn::Lyrics)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }

    /// Puts a theme's backdrop behind the window. The picture there already is only drawn
    /// with its new glass; another comes in as the old one fades out under it, as the
    /// colours do.
    fn show_backdrop(&mut self, ctx: &egui::Context, rice: theme::Rice) {
        let (glass, bg) = (rice.glass, rice.palette.bg);
        // (The very glow that is there: nothing to put up, nor to fade from.)
        if let (Some(theme::Backdrop::Glow(glow)), Some(now)) = (&rice.backdrop, self.backdrop.as_mut())
            && now.glow == Some(glow.key)
        {
            (now.glass, now.bg) = (glass, bg);
            return;
        }
        let new = match rice.backdrop {
            Some(theme::Backdrop::Picture(p)) => {
                if let Some(now) = self.backdrop.as_mut().filter(|b| b.id == p.id) {
                    (now.glass, now.bg) = (glass, bg);
                    return;
                }
                // (Its copies left out for being on screen, and since then they aren't: read again.)
                if p.levels.is_empty() {
                    theme::ON_SCREEN.store(self.backdrop.as_ref().map_or(0, |b| b.id), std::sync::atomic::Ordering::Relaxed);
                    return self.show_theme_colors(ctx, self.settings.colors_now());
                }
                let levels = p.levels.into_iter().enumerate().map(|(i, img)| ctx.load_texture(format!("wallpaper-{i}"), img, if i == 0 { surface::SHARP } else { egui::TextureOptions::LINEAR })).collect();
                Some(surface::Shown { id: p.id, glow: None, own: p.own, levels, glass, bg })
            }
            Some(theme::Backdrop::Glow(glow)) => Some(surface::Shown { id: 0, glow: Some(glow.key), own: false, levels: vec![ctx.load_texture("backdrop", glow.img, egui::TextureOptions::LINEAR)], glass, bg }),
            None => None,
        };
        theme::ON_SCREEN.store(new.as_ref().map_or(0, |b| b.id), std::sync::atomic::Ordering::Relaxed);
        self.backdrop_was = views::put_away(&mut self.dressed, self.backdrop_was.as_ref(), self.backdrop.take(), Instant::now());
        self.backdrop = new;
    }

    /// Re-derives the theme whenever the desktop wallpaper changes.
    fn watch_wallpaper(&self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let mut seen = None;
            loop {
                let path = theme::picture_path();
                let key = (path.as_deref().and_then(theme::modified), path);
                if seen.as_ref() != Some(&key) {
                    seen = Some(key);
                    if tx.send(Msg::Rice(theme::compute())).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(4));
            }
        });
    }

    /// Opens signed in from the saved sign-in at once: Home, the library and the pages
    /// kept from last time show straight away, while the sign-in is renewed behind
    /// them. Waiting on Spotify first left the start screen up, saying to approve a
    /// browser tab that never opened, and any network trouble at that moment read as
    /// "sign-in expired". Now only Spotify turning the sign-in down asks for it again.
    fn resume(&mut self, ctx: &egui::Context, refresh: &str) {
        let auth = Auth::saved(self.client_id.trim(), refresh);
        self.signed_in(ctx, auth.clone());
        self.artists = library::artists(&self.artists);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let send = |m: Msg| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            let mut wait = 2;
            loop {
                match auth.token() {
                    Ok(_) => return send(Msg::Renewed(Ok(()))),
                    // Offline, nothing is retried (it couldn't be asked): renewed once
                    // this PC is back (see `net`), the Offline chip saying why meanwhile.
                    Err(_) if !crate::net::up() => {
                        while !crate::net::wait_turn(crate::net::Turn::Spotify, Duration::from_secs(3600)) {}
                        wait = 2;
                    }
                    Err(e) if crate::auth::refused(&e) => return send(Msg::Renewed(Err(e))),
                    Err(e) => {
                        send(Msg::Reconnecting(e));
                        std::thread::sleep(Duration::from_secs(wait));
                        wait = (wait * 2).min(60);
                    }
                }
            }
        });
    }

    /// Spotify turned the saved sign-in down: back to the start screen to sign in
    /// again, saying why. Unlike signing out, the pages kept stay for when it is back.
    fn sign_in_ended(&mut self, why: &str) {
        log::warn!("spotify refused the saved sign-in: {why}");
        forget_turned_down_sign_in();
        self.load_id.fetch_add(1, Ordering::Relaxed);
        (self.api, self.player, self.reconnecting) = (None, None, None);
        self.notice = Some("Spotify ended noobify's sign-in (its access was removed, or it was signed in again elsewhere). Sign in to carry on: your library and pages are kept.".into());
        self.welcome.reopen_music();
    }

    /// Signs in on a worker thread: silently with a stored token, else through the browser.
    fn sign_in(&mut self, ctx: &egui::Context, refresh: Option<String>) {
        self.signing_in = true;
        (self.sign_in_began, self.sign_in_cancelled) = (refresh.is_none().then(Instant::now), false);
        self.notice = None;
        let (tx, ctx, id) = (self.tx.clone(), ctx.clone(), self.client_id.trim().to_owned());
        crate::pool::spawn(move || {
            let result = match refresh {
                Some(r) => Auth::resume(&id, &r).map_err(|e| said::with_details("Your Spotify sign-in expired. Sign in again to bring your library back.", e)),
                None => Auth::login(&id),
            };
            let _ = tx.send(Msg::Auth(result));
            ctx.request_repaint();
        });
    }

    /// Stops waiting for the browser sign-in: back to the choices, as before it began.
    pub(crate) fn cancel_sign_in(&mut self, why: Option<&str>) {
        (self.signing_in, self.sign_in_began, self.sign_in_cancelled) = (false, None, true);
        self.notice = why.map(str::to_owned);
        // (A pretended one has no listener waiting: nothing to call.)
        if welcome::pretend_sign_in() {
            return;
        }
        let id = self.client_id.trim().to_owned();
        crate::pool::spawn(move || crate::auth::cancel_login(&id));
    }

    fn signed_in(&mut self, ctx: &egui::Context, auth: Arc<Auth>) {
        self.welcome.left();
        // The library as it was last time, until the fresh one arrives.
        // (Less what was taken out of noobify since it was kept.)
        let hidden = hidden_ids();
        let saved = std::fs::read_to_string(config::dir().join("pages").join("library.json")).ok().and_then(|s| library_kept(&s, &hidden));
        // (Spotify's playlists as Spotify lists them: the names and covers given them
        // here, and the playlists made here, are laid over them as they are now. So
        // with the artists: those followed here as they are now, then Spotify's.)
        if let Some((spotify_lists, albums, spotify_artists)) = saved {
            self.playlists = library::playlists(&spotify_lists.iter().filter(|c| !library::is_own(&c.id)).cloned().collect::<Vec<_>>());
            // (Spotify's albums as it lists them; the ones saved here lead them.)
            self.albums = library::albums(&albums);
            self.artists = library::artists(&shown_artists(&spotify_artists, &hidden));
            (self.spotify_lists, self.spotify_albums, self.spotify_artists) = (spotify_lists, albums, spotify_artists);
            self.spotify_lists.retain(|c| !library::is_own(&c.id));
        }

        let api = Api::new(auth);
        let repaint = ctx.clone();
        match PlayerHandle::start(false, Some(api.clone()), Arc::new(move || repaint.request_repaint()), self.volume) {
            Ok(p) => {
                let repaint = ctx.clone();
                p.media_keys(move || repaint.request_repaint());
                self.player = Some(p);
            }
            Err(e) => self.notice = Some(said::with_details(concat!("noobify can't play sound: no speakers or headphones were found. Plug some in, or pick one in ", crate::os::systems!(), " sound settings, then restart noobify."), e)),
        }
        self.refresh_library(ctx);
        self.api = Some(api);
        self.start_page(ctx);
    }

    /// Opens the page noobify starts on: Home, unless a page was asked for to look at
    /// straight away (`--find "words"` starts on that search).
    fn start_page(&mut self, ctx: &egui::Context) {
        match crate::args::all().skip_while(|a| a != "--find").nth(1) {
            _ if crate::args::all().any(|a| a == "--settings") => self.go(ctx, Nav::Settings),
            // (`--find crates:dig` starts on the Dig page.)
            Some(q) if q.starts_with("crates:") => self.go(ctx, Nav::YouTube(q)),
            // (`--find "radio:album:<id>|<name>"` starts on a list's radio: an album's, a
            // playlist's, Liked Songs' or another list's, as `radio::list_card` has them.)
            Some(q) if ["album", "playlist", "liked", "list"].iter().any(|kind| q.starts_with(&format!("radio:{kind}:"))) => {
                let (id, name) = q.split_once('|').unwrap_or((&q, ""));
                self.go(ctx, Nav::Radio(Card { id: id.to_owned(), name: format!("{name} Radio"), sub: name.to_owned(), ..Default::default() }));
            }
            // (`--find "artist-of:<uri>|<artist>|<channel link>"` starts on the page that
            // song's artist link opens, as a click on it does; the link may be left out.)
            Some(q) if q.starts_with("artist-of:") => {
                let mut said = q["artist-of:".len()..].splitn(3, '|').map(str::to_owned);
                let (uri, artists, channel) = (said.next().unwrap_or_default(), said.next().unwrap_or_default(), said.next().unwrap_or_default());
                self.go(ctx, artist_page(&Track { uri, artists, channel, ..Default::default() }));
            }
            // (`--find "radio:<uri>|<artist>|<title>"` starts on that song's radio.)
            Some(q) if q.starts_with("radio:") => {
                let mut said = q["radio:".len()..].splitn(3, '|').map(str::to_owned);
                let (uri, artists, name) = (said.next().unwrap_or_default(), said.next().unwrap_or_default(), said.next().unwrap_or_default());
                let t = Track { uri, name, credits: vec![(artists.clone(), String::new())], artists, ..Default::default() };
                self.go(ctx, Nav::Radio(radio_card(&t)));
            }
            Some(q) => self.go(ctx, pasted(&q).unwrap_or(Nav::Search(q))),
            None => self.go(ctx, Nav::Home),
        }
    }

    /// Whether the library's songs are still being looked up and kept, from the wait
    /// before it to the last song (`shelf::FILLING` says how far, once it has begun).
    pub(crate) fn library_filling() -> bool {
        FILLING.load(Ordering::SeqCst)
    }

    /// Fetches the library sidebar (playlists, saved albums, followed artists) in the
    /// background, through the playback session (see `shelf`). When it cannot be read
    /// the sidebar says so, with a way to try again.
    fn refresh_library(&mut self, ctx: &egui::Context) {
        let Some(player) = self.player.clone() else { return };
        self.library_error = None;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let send = |m: Msg| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            let read = player.through(|session| async move { (shelf::name(&session).await, shelf::library(&session).await) });
            match read {
                Ok((name, Ok((playlists, albums, artists)))) => {
                    if let Some(name) = name {
                        send(Msg::Me(name));
                    }
                    let lists: Vec<String> = playlists.iter().map(|c| c.id.clone()).filter(|id| !library::is_own(id)).collect();
                    send(Msg::Library(Kind::Playlist, playlists));
                    send(Msg::Library(Kind::Album, albums));
                    send(Msg::Library(Kind::Artist, artists));
                    // Then the liked songs' list, read once for every page that asks
                    // what is liked, and for Liked Songs to open without the wait.
                    let liked = shelf::liked_shared(&player);
                    // Then, quietly, every song of the liked songs and the playlists is
                    // looked up and kept (see `player::tracks_of`), so each of them
                    // opens whole at once, the first time too. Only songs not looked up
                    // before are asked for, and only playlists that changed since they
                    // were kept are asked about (see `lists`): after the first run,
                    // usually nothing at all.
                    // Only one at a time (a retry of the library starts this again).
                    if FILLING.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(15));
                    let mut all: Vec<String> = liked.map(|l| (*l).clone()).unwrap_or_default();
                    let mut asked = 0;
                    for id in lists {
                        if let Ok(Ok((listing, spotify))) = player.through(|session| async move { crate::lists::listing(&session, &id).await }) {
                            all.extend(listing.uris);
                            if spotify {
                                // (Gently, the first time, when every one is read.)
                                asked += 1;
                                std::thread::sleep(Duration::from_millis(1000));
                            }
                        }
                    }
                    log::info!("lists: {asked} playlists asked about, the rest as kept");
                    // A song in several playlists is looked up once.
                    shelf::fill(&player, crate::player::unknown(&all));
                    FILLING.store(false, Ordering::SeqCst);
                }
                Ok((_, Err(e))) | Err(e) => send(Msg::LibraryFailed(e)),
            }
        });
    }

    /// Takes a playlist, album or artist out of noobify's library. Only here: it stays
    /// exactly as it is on Spotify, and can be brought back from the account menu.
    /// A playlist's own page, open, is left for Home, as a deleted one's is: it is no
    /// longer the library's to rename, pin or take out again.
    fn hide_from_library(&mut self, ctx: &egui::Context, c: &Card) {
        let entry = (c.id.clone(), c.name.clone());
        config::update(|cfg| {
            if !cfg.hidden.iter().any(|(id, _)| *id == entry.0) {
                cfg.hidden.push(entry);
            }
        });
        // (Not from `spotify_artists`: Spotify lists them still.)
        for list in [&mut self.playlists, &mut self.spotify_lists, &mut self.albums, &mut self.spotify_albums, &mut self.artists] {
            list.retain(|x| x.id != c.id);
        }
        self.lists_changed();
        for way in [&mut self.back, &mut self.forward] {
            way.retain(|been| !shows_list(Some(&been.nav), None, &c.id));
        }
        if shows_list(self.nav.as_ref(), self.page.playlist_id.as_deref(), &c.id) {
            self.go(ctx, Nav::Home);
        }
        self.say(format!("{} is removed from noobify, not from Spotify", c.name), Some(Undo::Hidden(c.id.clone())));
    }

    /// Notes what the listener is not interested in. It goes from Home, the For You list
    /// and Up next at once (a song playing now is skipped), and counts against its kind
    /// of music from then on.
    fn not_interested(&mut self, what: &[(u8, String, String)]) {
        for (kind, key, label) in what {
            dig::pass(*kind, key, label);
        }
        // A song turned down goes from where it was picked: the queue's songs to come
        // and Dig's or a radio's list.
        let songs: Vec<&str> = what.iter().filter(|(kind, ..)| *kind == 0).map(|(_, uri, _)| uri.as_str()).collect();
        if let Some(pl) = self.player.as_ref().filter(|_| !songs.is_empty()) {
            let mut gone: Vec<usize> = {
                let s = pl.state.locked();
                s.upcoming().into_iter().filter(|&i| s.queue.get(i).is_some_and(|t| songs.contains(&t.uri.as_str()))).collect()
            };
            gone.sort_unstable();
            // (From the last, so the places before it stay as they are.)
            for i in gone.into_iter().rev() {
                pl.remove_passed(i);
            }
            // The song playing now, turned down: on to the next at once, here only (not
            // a Next for a whole listening party) and not counted as a skip of it.
            let playing = pl.state.locked().current().is_some_and(|t| songs.contains(&t.uri.as_str()));
            if playing {
                pl.pass_over();
            }
        }
        let in_crate = matches!(&self.nav, Some(Nav::YouTube(u)) if u.starts_with("crate:"));
        if in_crate || matches!(self.page.label, "dig" | "radio") {
            self.page.tracks.retain(|t| !songs.contains(&t.uri.as_str()));
        }
        if let Some((_, _, label)) = what.iter().rev().find(|(kind, ..)| *kind != dig::SONG_AS_NAMED) {
            let label: String = label.chars().take(40).collect();
            self.toast = Some((Instant::now(), format!("Noted: less like {label}. Take it back in Settings")));
        }
    }

    /// Saves a crate, or takes it out of those saved. On Your crates, its card moves into
    /// Saved crates at the top (or back out of it) at once.
    fn like_crate(&mut self, _ctx: &egui::Context, name: &str, on: bool) {
        dig::like_crate(name, on);
        let id = format!("crate:{name}");
        if matches!(&self.nav, Some(Nav::YouTube(u)) if u == "crates:") {
            let sections = &mut self.page.sections;
            let saved_at = sections.iter().position(|s| s.title == SAVED_CRATES);
            let card = sections.iter().flat_map(|s| s.cards.iter()).find(|c| c.id == id).cloned();
            if let Some(card) = card {
                if on {
                    for s in sections.iter_mut() {
                        s.cards.retain(|c| c.id != id);
                    }
                    match saved_at {
                        Some(i) => sections[i].cards.push(card),
                        None => {
                            if let Some(first) = sections.first() {
                                let mut saved = first.clone();
                                saved.title = SAVED_CRATES.into();
                                saved.cards = vec![card];
                                sections.insert(0, saved);
                            }
                        }
                    }
                } else if let Some(i) = saved_at {
                    sections[i].cards.retain(|c| c.id != id);
                    if sections[i].cards.is_empty() {
                        sections.remove(i);
                    }
                    if let Some(s) = sections.iter_mut().find(|s| s.title != SAVED_CRATES) {
                        s.cards.insert(0, card);
                    }
                }
            }
        }
        self.toast = Some((Instant::now(), if on { format!("Saved {name} to your crates") } else { format!("Removed {name} from your saved crates") }));
    }

    /// Shows a hidden playlist, album or artist again (all of them when `id` is None).
    fn unhide(&mut self, ctx: &egui::Context, id: Option<&str>) {
        config::update(|cfg| cfg.hidden.retain(|(h, _)| id.is_some_and(|id| id != h)));
        self.refresh_library(ctx);
    }

    /// Starts noobify as a YouTube player: everything but the Spotify library, search
    /// and radio. Remembered, until Spotify is connected from the account menu.
    fn start_without_spotify(&mut self, ctx: &egui::Context) {
        self.welcome.left();
        config::update(|c| c.youtube_only = true);
        self.no_spotify = true;
        let_go_of_spotify();
        self.user.clear();
        let repaint = ctx.clone();
        match PlayerHandle::start(true, None, Arc::new(move || repaint.request_repaint()), self.volume) {
            Ok(p) => {
                let repaint = ctx.clone();
                p.media_keys(move || repaint.request_repaint());
                self.player = Some(p);
            }
            Err(e) => self.notice = Some(said::with_details(concat!("noobify can't play sound: no speakers or headphones were found. Plug some in, or pick one in ", crate::os::systems!(), " sound settings, then restart noobify."), e)),
        }
        self.api = Some(Api::new(Auth::none()));
        self.start_page(ctx);
    }

    fn sign_out(&mut self) {
        config::update(|c| {
            c.refresh_token.clear();
            c.youtube_only = false;
        });
        self.no_spotify = false;
        session::forget();
        let_go_of_spotify();
        self.load_id.fetch_add(1, Ordering::Relaxed);
        self.api = None;
        self.player = None; // dropping the last handle stops the engine
        self.spotify_lists.clear();
        self.playlists = library::playlists(&[]);
        // (The albums saved here are the listener's with or without Spotify.)
        self.spotify_albums.clear();
        self.albums = library::albums(&[]);
        self.artists.clear();
        self.spotify_artists.clear();
        self.recent.clear();
        self.back.clear();
        self.forward.clear();
        self.ready.clear();
        self.ahead.clear();
        self.fresh = None;
        // Saved pages belong to the account that was signed in. Not those downloaded on
        // purpose: they stay downloaded (still listed as kept, and their copy is what
        // says their songs are saved), Liked Songs too when it was downloaded. Liked
        // Songs not downloaded goes, as the account's. (A choice made for sign-out: to
        // drop downloaded pages' copies too, this is the one place to change.)
        crate::bank::clear_pages(false);
        self.nav = None;
        self.page = Page::default();
        self.welcome.reopen_music();
    }

    /// Navigates to `nav`, remembering the current page for the back button.
    fn open(&mut self, ctx: &egui::Context, nav: Nav) {
        leave_for(&mut self.back, &mut self.forward, self.nav.as_ref(), self.page_scroll.left(self.visit), &nav);
        self.go(ctx, nav);
    }

    /// Finds the open radio's next batch (see `radio::more`), as a `Msg::Grew`.
    pub(crate) fn more_radio(&mut self, ctx: &egui::Context) {
        let Some(Nav::Radio(c)) = self.nav.clone() else { return };
        self.growing = true;
        let (tx, ctx, id) = (self.tx.clone(), ctx.clone(), self.page_id());
        let have = self.page.tracks.clone();
        let (player, spotify) = (self.player.clone(), !self.no_spotify);
        crate::pool::spawn(move || {
            // Spotify's station for a song of its own, as the radio's first songs had.
            let station = |uri: &str| -> Vec<Track> {
                if !spotify || !uri.starts_with("spotify:") {
                    return Vec::new();
                }
                player.as_ref().and_then(|p| p.radio(uri).inspect_err(|e| trace(&format!("spotify station {uri}: {e}"))).ok()).unwrap_or_default()
            };
            let batch = radio::more(&c, &have, &station);
            trace(&format!("radio batch {}{}", batch.songs.len(), if batch.note.is_some() { ", YouTube stops" } else { "" }));
            let _ = tx.send(Msg::Grew(id, batch.songs, batch.note));
            ctx.request_repaint();
        });
    }

    /// Looks further into the crate open (see `dig::crate_more`): a few more of what
    /// waits there is asked about, and what is music joins the page (`Msg::CrateMore`).
    pub(crate) fn more_crate(&mut self, ctx: &egui::Context) {
        let Some(cr) = self.crate_open() else { return };
        if self.growing {
            return;
        }
        self.growing = true;
        let (tx, ctx, id, live) = (self.tx.clone(), ctx.clone(), self.page_id(), self.load_id.clone());
        crate::pool::spawn(move || {
            let alive = || live.load(Ordering::Relaxed) == id;
            let more = crate::limits::area("crates", || dig::crate_more(cr, &alive));
            trace(&format!("crate more: {} songs, {} rows", more.songs.len(), more.rows.len()));
            let _ = tx.send(Msg::CrateMore(id, more));
            ctx.request_repaint();
        });
    }

    /// The crate whose page is open, if one is.
    pub(crate) fn crate_open(&self) -> Option<&'static dig::Crate> {
        match &self.nav {
            Some(Nav::YouTube(u)) => u.strip_prefix("crate:").and_then(dig::by_name),
            _ => None,
        }
    }

    /// Looks up the next stretch of the releases the open row still has by id only.
    fn more_releases(&mut self, ctx: &egui::Context) {
        let (Some(section), Some(player), false) = (self.page.sections.first_mut(), self.player.clone(), self.releases_loading) else { return };
        if section.more.is_empty() {
            return;
        }
        let ids: Vec<String> = section.more.drain(..section.more.len().min(RELEASES_AT_ONCE)).collect();
        self.releases_loading = true;
        let (tx, ctx, id) = (self.tx.clone(), ctx.clone(), self.page_id());
        crate::pool::spawn(move || {
            // (A panic says so too: the row would otherwise wait on it for good.)
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| player.albums(&ids))).unwrap_or_else(|panic| Err(PageDone::why(panic.as_ref())));
            let _ = tx.send(Msg::Releases(id, found));
            ctx.request_repaint();
        });
    }

    /// Follows an artist, or stops. Like the rest of the library this is kept here:
    /// nothing changes on Spotify, and one followed there is only hidden.
    fn follow(&mut self, ctx: &egui::Context, artist: Card, on: bool) {
        // (Nobody is followed by an empty id: see `library::follow`.)
        if on && artist.id.is_empty() {
            return;
        }
        // An artist of several accounts: stopping stops following each one followed
        // (see `kinship`), whichever it was; following follows the one on screen.
        if !on {
            let pages = kinship::pages_of(&artist.id);
            let followed = kinship::followed_of(&pages, &self.artists);
            if followed.len() > 1 || followed.first().is_some_and(|f| f.id != artist.id) {
                for one in followed {
                    self.follow_one(ctx, one, false);
                }
                self.say(format!("No longer following {}", artist.name), None);
                return;
            }
        }
        self.follow_one(ctx, artist, on);
    }

    fn follow_one(&mut self, ctx: &egui::Context, artist: Card, on: bool) {
        let here = library::artists(&[]).iter().any(|a| a.id == artist.id);
        // (Followed on Spotify too, hidden once and followed again here or not: only
        // hiding keeps them from coming back with Spotify's next answer.)
        let on_spotify = self.spotify_artists.iter().any(|a| a.id == artist.id);
        library::follow(&artist, on);
        if on {
            config::update(|cfg| cfg.hidden.retain(|(id, _)| *id != artist.id));
            self.artists.retain(|a| a.id != artist.id);
            self.say(format!("Following {}", artist.name), None);
            self.artists.insert(0, artist);
        } else if unfollow_hides(here, on_spotify) {
            self.hide_from_library(ctx, &artist);
        } else {
            self.artists.retain(|a| a.id != artist.id);
            self.say(format!("No longer following {}", artist.name), None);
        }
    }

    /// Saves an album to the library, or takes it out. Like the rest of the library
    /// this is kept here: nothing changes on Spotify, and one saved there is only
    /// hidden (it can be brought back from the account menu, or by saving it again).
    fn save_album(&mut self, ctx: &egui::Context, album: Card, on: bool) {
        library::save_album(&album, on);
        if on {
            // (One hidden before stays hidden as Spotify's: it is here as saved here,
            // and taking it out again leaves nothing to come back.)
            self.albums = library::albums(&self.spotify_albums);
            self.say(format!("Saved {} to your library", album.name), None);
        } else if self.spotify_albums.iter().any(|a| a.id == album.id) {
            self.hide_from_library(ctx, &album);
        } else {
            self.albums.retain(|a| a.id != album.id);
            self.say(format!("Removed {} from your library", album.name), None);
        }
    }

    fn go_back(&mut self, ctx: &egui::Context) {
        let down = self.page_scroll.left(self.visit);
        if let Some(prev) = step(&mut self.back, &mut self.forward, self.nav.clone(), down) {
            self.go(ctx, prev.nav);
            self.page_scroll.back_to(self.visit, prev.down);
        }
    }

    fn go_forward(&mut self, ctx: &egui::Context) {
        let down = self.page_scroll.left(self.visit);
        if let Some(next) = step(&mut self.forward, &mut self.back, self.nav.clone(), down) {
            self.go(ctx, next.nav);
            self.page_scroll.back_to(self.visit, next.down);
        }
    }

    fn go(&mut self, ctx: &egui::Context, nav: Nav) {
        let id = self.load_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.following = None;
        self.visit += 1;
        self.nav = Some(nav.clone());
        // What is known of the page already (see `seed_page`), from the one being left.
        let seed = {
            let album = match &nav {
                Nav::Album(id) => {
                    let playing = self.player.as_ref().and_then(|p| p.state.locked().current().cloned());
                    album_known(id, &self.page, &self.albums, playing.as_ref())
                }
                _ => None,
            };
            seed_page(&nav, album)
        };
        self.page = Page::default();
        // The Share popover was about the page left: it never shows (or deletes) that
        // page's link on this one. (A share on its way still finishes, and says so.)
        self.share_seen = None;
        self.fresh = None;
        self.page_error = None;
        self.page_offline = !net::up();
        self.filter.clear();
        // (A song being dragged was the page left's: its row is no place in this one.)
        self.list_drag = None;
        self.chips_open = false;
        self.loading = false;
        // (A batch still on its way was the page left's: see `grew`.)
        (self.growing, self.dry) = (false, false);
        self.crate_looked = None;
        self.popular_all = false;
        self.releases_loading = false;
        self.playing_from = None;
        dig::covers_asked_on_leaving(&mut self.covers_asked, &mut lock(&self.covers_failed));
        // (Home's rows that ask YouTube may be made again while it is being opened.)
        dig::set_home_shown(matches!(nav, Nav::Home) && in_view(ctx));

        // Pages that need no network.
        match &nav {
            Nav::Shelf(s) => {
                self.page = Page { title: s.title.clone(), sections: vec![Section { title: String::new(), shelf: false, ..s.clone() }], ..Default::default() };
                // Unless the row has more behind it than it has shown.
                self.more_releases(ctx);
                return;
            }
            Nav::NowPlaying | Nav::Settings | Nav::Stats => return,
            // A party's mix, as its recap here keeps it (see `recap::mix_page`).
            Nav::YouTube(link) if recap::mix_id(link).is_some() => {
                self.page = recap::mix_page(link);
                let tracks = self.page.tracks.clone();
                self.check_liked(ctx, &tracks);
                return;
            }
            _ => {}
        }
        // Opened a little while ago, or got ready ahead of the click.
        if let Some(key) = page_key(&nav).filter(|_| keeps(&nav)) {
            let dig = is_dig(&key);
            let page = match self.ready.get(&key) {
                Some((at, _)) if at.elapsed() >= fresh_for(&key) => None,
                // Made while Home could not ask YouTube (minimised, say), or long ago.
                Some(_) if key == "home" && !home_rows_fresh() => None,
                // (Without what was turned down since it was made; all of it, a fresh one.)
                Some(_) if dig => self.ready.remove(&key).map(|(_, page)| Page { tracks: dig::still_wanted(page.tracks.clone()), ..page }).filter(|page| !page.tracks.is_empty()),
                found => found.map(|(_, page)| page.clone()),
            };
            if let Some(page) = page {
                self.page = page;
                let tracks = self.page.tracks.clone();
                self.check_liked(ctx, &tracks);
                if dig {
                    let _ = std::fs::remove_file(dig_file());
                    // And the next one, for coming back.
                    if dig::warms_ahead(config::load().dig.mode, net::up(), !self.page.tracks.is_empty()) {
                        self.warm_page(ctx, nav, false, jobs::Pri::Idle);
                    }
                }
                return;
            }
        }
        // Still loading ahead: that load is the page's now, started at once if it had
        // not been, rather than a second one begun beside it.
        if let Some(ahead) = page_key(&nav).and_then(|key| self.ahead.iter().find(|(_, (k, _))| *k == key).map(|(id, _)| *id)) {
            let (key, page) = self.ahead.remove(&ahead).unwrap();
            let page = ahead_as_opened(&key, page, dig::still_wanted);
            if let Some(hurry) = self.hurry.remove(&ahead) {
                if page.tracks.is_empty() && page.sections.is_empty() {
                    *hurry.waited.locked() = Some(jobs::waited());
                }
                hurry.ticket.now();
            }
            trace(&format!("following {key}"));
            let tracks = page.tracks.clone();
            self.check_liked(ctx, &tracks);
            // (One that has sent nothing yet shows what is known of it meanwhile.)
            self.page = if page.label.is_empty() && page_bare(&page) { seed } else { page };
            self.loading = true;
            self.following = Some(ahead);
            return;
        }
        // `--real-search` (with `--net`): the demo's searches are real ones, as a fresh
        // install signed out of Spotify makes them, for filming what a search finds.
        let real = self.demo && matches!(nav, Nav::Search(_)) && crate::args::all().any(|a| a == "--real-search");
        if self.demo && !real {
            self.page = self.demo_page(&nav);
            return;
        }
        let Some(api) = self.api.clone().or_else(|| real.then(|| Api::new(Auth::none()))) else { return };
        self.loading = true;
        // Its header at once, from what is known of it: never an empty window.
        self.page = seed;
        // Show what this page held last time at once; the fresh copy replaces it. A
        // small copy is read here; a big one (a long playlist is megabytes) on a
        // worker, so the click never freezes the window (see `Msg::Kept`).
        if let Some(file) = snapshot_file(&nav) {
            let small = std::fs::metadata(&file).is_ok_and(|m| m.len() < 256 * 1024);
            let read = move || std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str::<Page>(&s).ok());
            if small {
                if let Some(page) = read() {
                    self.show_kept(ctx, page);
                }
            } else {
                let (tx, ctx) = (self.tx.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    if let Some(page) = read() {
                        let _ = tx.send(Msg::Kept(id, page));
                        ctx.request_repaint();
                    }
                });
            }
        }
        self.fetch(ctx, api, nav, id, self.load_id.clone(), None);
    }

    /// Puts up the copy of the page kept from last time while the fresh one loads
    /// behind it. What arrived before it carries on behind it too, and takes over once
    /// it holds more, or is done (see `Msg::Tracks` and `Msg::Done`).
    fn show_kept(&mut self, ctx: &egui::Context, mut page: Page) {
        page.label = kept_label(self.nav.as_ref(), &page);
        // (Home as last kept may show a playlist renamed or deleted since.)
        if matches!(self.nav, Some(Nav::Home)) {
            lists_as_now(&mut page, &self.playlists, &hidden_ids());
        }
        // (And a list, songs taken out of it or unliked since, or its old name.)
        as_changed_here(&mut page, self.nav.as_ref(), &self.playlists, &self.unliked);
        if page.tracks.len() <= self.page.tracks.len() && page.sections.len() <= self.page.sections.len() {
            return;
        }
        self.check_liked(ctx, &page.tracks);
        let arrived = std::mem::replace(&mut self.page, page);
        self.fresh = Some(arrived);
    }

    /// The Dig made ready ahead in an earlier run, if it is for the filter as now set.
    fn dig_from_disk(&mut self) {
        let Some(key) = page_key(&Nav::YouTube("crates:dig".into())) else { return };
        let kept = std::fs::read_to_string(dig_file()).ok().and_then(|s| serde_json::from_str::<(String, u64, Page)>(&s).ok());
        if let Some((k, made, mut page)) = kept {
            // (Its label is not kept on disk, and the Dig's tabs, filters and endless
            // shuffle all go by it.)
            page.label = "dig";
            // A week at most: what the crates hold moves on.
            if k == key && now_secs().saturating_sub(made) < 7 * 86400 && !page.tracks.is_empty() {
                self.ready.insert(key, (Instant::now(), page));
            }
        }
    }

    /// Gets a page ready in the background, so it opens at once when clicked. `again`:
    /// even if a fresh copy is there (Home, once the song changes what it shows).
    /// Whether a load was started.
    fn warm_page(&mut self, ctx: &egui::Context, nav: Nav, again: bool, pri: jobs::Pri) -> bool {
        let (Some(api), Some(key)) = (self.api.clone(), page_key(&nav).filter(|_| keeps(&nav))) else { return false };
        let fresh = self.ready.get(&key).is_some_and(|(at, _)| at.elapsed() < fresh_for(&key));
        // One load of a page at a time: not beside the same page loading on screen (it
        // would ask YouTube for everything a second time).
        let on_screen = self.loading && self.nav.as_ref().and_then(page_key).is_some_and(|k| k == key);
        // A few at a time, so hovering along a row does not start a crowd of loads.
        if self.demo || (fresh && !again) || on_screen || self.ahead.values().any(|(k, _)| *k == key) || self.ahead.len() >= 3 {
            return false;
        }
        // Their own ids, apart from the page on screen (which `load_id` counts).
        let id = next_ahead_id(&mut self.ahead_ids);
        trace(&format!("ahead {key}"));
        self.ahead.insert(id, (key, Page::default()));
        if let Some(hurry) = self.fetch(ctx, api, nav, id, Arc::new(AtomicU64::new(id)), Some(pri)) {
            self.hurry.insert(id, hurry);
        }
        true
    }

    /// The pointer resting on an artist or album: after a moment, their page is got ready.
    fn hover_card(&mut self, ctx: &egui::Context, nav: Nav) {
        let Some(key) = page_key(&nav) else { return };
        match &self.hovering {
            Some((k, since)) if *k == key => {
                if since.elapsed() >= Duration::from_millis(250) {
                    self.warm_page(ctx, nav, false, jobs::Pri::Soon);
                }
            }
            _ => {
                self.hovering = Some((key, Instant::now()));
                ctx.request_repaint_after(Duration::from_millis(260));
            }
        }
    }

    /// A page got ready in the background takes in what its loader sends.
    fn take_ahead(&mut self, id: u64, msg: Msg) {
        let Some((_, page)) = self.ahead.get_mut(&id) else { return };
        match msg {
            Msg::Page(_, p) => *page = p,
            Msg::Tiles(_, tiles) => page.tiles = tiles,
            Msg::Hero(_, hero) => page.hero = Some(hero),
            Msg::Tracks(_, t) => page.tracks.extend(t),
            Msg::Filled(_, t) => fill_gaps(&mut page.tracks, t),
            Msg::Section(_, s) => put_section(page, s),
            Msg::Covers(_, found) => {
                for card in page.sections.iter_mut().flat_map(|s| s.cards.iter_mut()).filter(|c| c.art.is_none()) {
                    if let Some(art) = found.iter().find(|f| f.id == card.id).and_then(|f| f.art.clone()) {
                        card.art = Some(art);
                    }
                }
            }
            Msg::Done(_, result) => {
                let (key, page) = self.ahead.remove(&id).unwrap();
                self.hurry.remove(&id);
                trace(&format!("ready {key}: {} songs, {} rows, {result:?}", page.tracks.len(), page.sections.len()));
                if result.is_ok() && is_dig(&key) && !page.tracks.is_empty() {
                    if let Ok(json) = serde_json::to_string(&(&key, now_secs(), &page)) {
                        let _ = std::fs::create_dir_all(config::dir().join("pages"));
                        let _ = crate::config::save(dig_file(), json);
                    }
                }
                if result.is_ok() {
                    if let Some(file) = snapshot_path(&key) {
                        keep_page(file, page.clone());
                    }
                    self.keep_ready(key, page);
                }
            }
            _ => {}
        }
    }

    /// Keeps a loaded page for opening again, the oldest going past a few dozen.
    fn keep_ready(&mut self, key: String, page: Page) {
        self.ready.insert(key, (Instant::now(), page));
        while self.ready.len() > 40 {
            let Some(oldest) = self.ready.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
            self.ready.remove(&oldest);
        }
    }

    /// Home is made from what you play: once a song has been listened into, Home is
    /// made again in the background, at most every couple of minutes. Only its rows
    /// made from what is on this PC: those that ask YouTube stand as last made, unless
    /// Home is showing and they are half an hour old (see `dig::HOME_ASKS_EVERY`).
    /// (Not beside a load of Home already going: tried again next frame.)
    fn want_home(&mut self, ctx: &egui::Context, t: &Track) {
        if self.home_for == t.uri || self.home_redone.is_some_and(|at| at.elapsed() < Duration::from_secs(120)) {
            return;
        }
        if self.warm_page(ctx, Nav::Home, true, jobs::Pri::Idle) {
            self.home_for = t.uri.clone();
            self.home_redone = Some(Instant::now());
        }
    }

    /// Once typing pauses, the words are searched for on YouTube and in the open
    /// catalogue in the background: Enter then finds the answers already there.
    fn search_ahead(&mut self, ctx: &egui::Context) {
        let Some((words, at)) = &self.typed else { return };
        let wait = Duration::from_millis(450);
        if at.elapsed() < wait {
            ctx.request_repaint_after(wait - at.elapsed());
            return;
        }
        let words = words.clone();
        self.typed = None;
        // (Nor while YouTube refuses this computer: the search asked ahead would only be
        // turned away at its gate, a handful of times per pause in the typing.)
        if words.chars().count() < 3 || pasted(&words).is_some() || self.demo || youtube::refused() {
            return;
        }
        jobs::later(jobs::Pri::Soon, {
            let words = words.clone();
            move || crate::limits::area("search", || drop(youtube::search_songs(&words)))
        });
        if self.no_spotify || self.api.as_ref().is_some_and(|a| !a.connected()) {
            jobs::later(jobs::Pri::Soon, move || drop(catalog::search(&words)));
        }
    }

    /// Loads `nav`'s page on a worker thread, sending it piece by piece under `id`;
    /// it stops early once `live` no longer holds `id`.
    /// `pri`: None for the page on screen, which the listener is waiting for (it holds
    /// queued work back until it has something to show); else when its turn comes.
    /// Loads a page: at once when `pri` is None (it is being waited for), else queued,
    /// returning how to hurry it.
    fn fetch(&self, ctx: &egui::Context, api: Api, nav: Nav, id: u64, live: Arc<AtomicU64>, pri: Option<jobs::Pri>) -> Option<Hurry> {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        let waited = Arc::new(std::sync::Mutex::new(pri.is_none().then(jobs::waited)));
        let held = waited.clone();
        let (playlists, player) = (self.playlists.clone(), self.player.clone());
        let session_player = player.clone();
        let spotify = !self.no_spotify;
        // (Only a page opened, not one got ready ahead, looks further for who its artist is.)
        let on_screen = pri.is_none();
        let radio = move |uri: &str| player.as_ref().ok_or("Audio is unavailable".to_owned()).and_then(|p| p.radio(uri));
        let mut finished = PageDone(Some((tx.clone(), ctx.clone(), id)));
        // What the page's requests are for, for counting them (see `limits::wanted`).
        let area = match &nav {
            Nav::Home => "home",
            Nav::YouTube(u) if u == "crates:dig" => if on_screen { "dig" } else { "dig.ahead" },
            Nav::YouTube(u) if u.starts_with("crate") => "crates",
            Nav::Radio(_) => "radio",
            Nav::Search(_) => "search",
            _ => "page",
        };
        let run = move || {
            let send = |m: Msg| {
                // Something to show: queued work need hold back no longer.
                if matches!(m, Msg::Tracks(..) | Msg::Section(..) | Msg::Tiles(..) | Msg::Done(..)) {
                    lock(&waited).take();
                }
                match &m {
                    Msg::Page(_, p) => trace(&format!("page {}", p.title)),
                    Msg::Section(_, s) => trace(&format!("section {}", s.title)),
                    Msg::Tracks(_, t) => trace(&format!("tracks {}", t.len())),
                    Msg::Done(_, r) => trace(&format!("done {r:?}")),
                    _ => {}
                }
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            let alive = || live.load(Ordering::Relaxed) == id;
            // A page that panics on the way says so, as one that failed does, rather
            // than leaving its spinner on with nothing coming.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
                // A song from an upload knows its artist only by name: their page is
                // found by it, on Spotify when signed in, else in the open catalogue.
                let nav = match nav {
                    Nav::Artist(c) if c.named() => {
                        // (Offline nobody is asked, not even what an earlier search kept:
                        // a page it found could only come up empty. See `artists::asked`.)
                        let Some(found) = artists::asked(net::up(), || named_in(&c.name, |name| artist_named(&api, spotify, name))) else {
                            // Nobody of that name: a search for it, where the card
                            // asks for one (taken only by the page that asked); else
                            // what this PC has of them (offline, nobody could be asked).
                            match artists::unfound(&c, &artists::pool(), net::up()) {
                                artists::Unfound::Search(search) => send(Msg::Instead(id, search)),
                                artists::Unfound::Page(page) => send(Msg::Page(id, page)),
                                artists::Unfound::Nobody => return Err(format!("No page was found for {}", c.name)),
                            }
                            return Ok(());
                        };
                        // The page on screen is theirs by id from here on (see `promoted`).
                        send(Msg::Named(id, found.clone()));
                        Nav::artist(found)
                    }
                    nav => nav,
                };
                match nav {
                    Nav::Shelf(_) | Nav::NowPlaying | Nav::Settings | Nav::Stats => Ok(()),
                    Nav::Radio(mut c) => {
                        c.sub = jump::strip_kind_prefix(Kind::Radio, &c.sub).to_owned();
                        let seed = radio::seed_of(&c);
                        let sub = if c.sub.is_empty() { String::new() } else { format!("Songs like {}", c.sub) };
                        let page = Page { label: "radio", title: c.name.clone(), sub, art: c.art.clone(), ..Default::default() };
                        send(Msg::Page(id, page));
                        // Spotify's own station is one more source, for its own songs and
                        // artists while signed in; what it says when it fails is kept for
                        // the log, as the station is made without it.
                        let station = |uri: &str| -> Vec<Track> {
                            if !spotify || !uri.starts_with("spotify:") {
                                return Vec::new();
                            }
                            radio(uri).inspect_err(|e| trace(&format!("spotify station {uri}: {e}"))).unwrap_or_default()
                        };
                        let songs = match seed {
                            radio::Seed::Song(seed) => {
                                // The song itself at once, the rest as soon as it is found.
                                send(Msg::Tracks(id, vec![seed.clone()]));
                                radio::song(&seed, &|| station(&seed.uri)).into_iter().skip(1).collect()
                            }
                            radio::Seed::Artist(artist, name) => {
                                // Seeded by their best known songs: Spotify's for a Spotify
                                // artist while it answers, else the catalogue's.
                                let theirs = session_player.as_ref().filter(|_| spotify && artist.starts_with("spotify:")).and_then(|p| p.artist(artist.trim_start_matches("spotify:artist:")).ok()).map(|a| a.top).unwrap_or_default();
                                let top = if !theirs.is_empty() {
                                    theirs
                                } else if catalog::is_found(&artist) {
                                    catalog::top(&artist, 10)
                                } else if artist.starts_with("https://") {
                                    // A channel's or SoundCloud profile's: its latest uploads,
                                    // the music among them.
                                    youtube::music_only(youtube::channel_page(&artist).map(|c| c.tracks).unwrap_or_default())
                                } else {
                                    catalog::artist(&name).map(|a| catalog::top(&a.id, 10)).unwrap_or_default()
                                };
                                radio::artist(&artist, top, &|| station(&artist))
                            }
                            radio::Seed::List(kind, list, name) => {
                                // The list's songs as its page had them, or fetched now
                                // (opened from its card, or a card kept from before).
                                let songs = match radio::list_songs(&c) {
                                    Some(songs) => songs,
                                    None => {
                                        let kind = match kind.as_str() {
                                            "album" => Kind::Album,
                                            "liked" => Kind::Liked,
                                            "list" => Kind::YtList,
                                            _ => Kind::Playlist,
                                        };
                                        let songs = card_songs(kind, &Card { id: list, name: name.clone(), ..Default::default() }, session_player.as_ref(), Some(&api))?;
                                        radio::keep_list(&c, songs.clone());
                                        songs
                                    }
                                };
                                // Nothing to find more like: the page says why, calmly, and
                                // makes no radio from nothing. (Liked Songs while Spotify's
                                // are still coming in is not yet empty.)
                                let coming = kind == "liked" && spotify && api.connected() && shelf::liked_count().is_none_or(|n| n > 0 && App::library_filling());
                                if let Some(bare) = radio::bare(&songs, coming) {
                                    let (said, advice) = bare.words(&name);
                                    send(Msg::Page(id, Page { label: "radio", title: c.name.clone(), sub: format!("Songs like {name}"), art: c.art.clone(), note: format!("{said}\n{advice}"), ..Default::default() }));
                                    return Ok(());
                                }
                                // A card that came without the list's cover: its first song's.
                                if c.art.is_none() {
                                    let art = songs.iter().find_map(|t| t.art_big.clone().or(t.art.clone()));
                                    send(Msg::Page(id, Page { label: "radio", title: c.name.clone(), sub: format!("Songs like {name}"), art, ..Default::default() }));
                                }
                                radio::list(&c, &songs, &station)
                            }
                        };
                        send(Msg::Tracks(id, songs));
                        Ok(())
                    }
                    Nav::YouTube(url) if url == "crates:dig" => {
                        // An endless shuffle through the crates the filter takes.
                        let filter = config::load().dig;
                        let among = filter.crates().len();
                        let sub = match filter.mode {
                            3 => "What you saved while digging".to_owned(),
                            4 => discogs::about(),
                            _ if among == 0 => "No crate fits all of that. Take a filter off.".to_owned(),
                            _ => format!("An endless shuffle through {among} crate{}. It keeps going as you listen.", if among == 1 { "" } else { "s" }),
                        };
                        send(Msg::Page(id, Page { label: "dig", title: dig::SHUFFLE.into(), sub, ..Default::default() }));
                        if filter.mode == 3 {
                            let dug = dig::dug();
                            send(Msg::Tracks(id, youtube::saved().into_iter().rev().filter(|t| dug.contains(&t.uri)).collect()));
                        } else {
                            dig::stream_each_while(&filter, &[], &alive, &mut |some| send(Msg::Tracks(id, some)));
                        }
                        Ok(())
                    }
                    Nav::YouTube(url) if url.starts_with("crates:") => {
                        // Every crate, three ways: for this listener, by sound, by place.
                        let grid = |title: &str, cards: Vec<Card>| Section { title: title.into(), kind: Kind::YtList, cards, shelf: false, more: Vec::new(), kinds: Vec::new(), row: 0, waiting: false, slot: 0, tracks: Vec::new(), note: String::new(), repeat: None };
                        // Every crate at once with the covers found before; the rest of the
                        // covers are looked up as their cards are scrolled near (see
                        // `want_covers`), and filled in as they come.
                        let (all, _) = dig::cards_now(&dig::CRATES.iter().collect::<Vec<_>>());
                        let cards = |crates: Vec<&'static dig::Crate>| -> Vec<Card> { crates.iter().filter_map(|cr| all.iter().find(|c| c.name == cr.name).cloned()).collect() };
                        let (title, sub) = match &url[7..] {
                            "now" => ("Right now", "What is being made now, your own kinds of music first"),
                            "sound" => ("Crates by sound", "Every crate, by kind of music"),
                            "place" => ("Crates by place", "Every crate, by part of the world"),
                            _ => ("Your crates", "Picked from what you play here, then further and further out"),
                        };
                        // (Your crates, with nothing played here to pick them by yet: a
                        // storefront to start from, which says so. See `dig::storefront`.)
                        let liked = dig::liked_crates();
                        let front = (!matches!(&url[7..], "now" | "sound" | "place")).then(|| dig::storefront(&liked));
                        let sub = if front.as_ref().is_some_and(|f| f.cold) { dig::START_SUB } else { sub };
                        send(Msg::Page(id, Page { label: "crates", title: title.into(), sub: sub.into(), ..Default::default() }));
                        match &url[7..] {
                            view @ ("sound" | "now") => {
                                // The listener's own kinds of music first.
                                let taste = dig::taste();
                                let mut families: Vec<usize> = (0..dig::FAMILIES.len()).collect();
                                families.sort_by(|a, b| taste[*b].total_cmp(&taste[*a]));
                                for f in families {
                                    send(Msg::Section(id, grid(dig::FAMILIES[f], cards(dig::CRATES.iter().filter(|c| c.family as usize == f && (view == "sound" || c.now)).collect()))));
                                }
                            }
                            "place" => {
                                for (r, name) in dig::REGIONS.iter().enumerate() {
                                    send(Msg::Section(id, grid(name, cards(dig::CRATES.iter().filter(|c| c.region as usize == r).collect()))));
                                }
                            }
                            _ => {
                                // The crates the listener saved first, each once, then the
                                // rest without them.
                                let saved: Vec<Card> = liked.iter().filter_map(|n| all.iter().find(|c| c.name == *n).cloned()).collect();
                                if !saved.is_empty() {
                                    send(Msg::Section(id, grid(SAVED_CRATES, saved)));
                                }
                                for (title, pile) in front.map(|f| f.shelves).unwrap_or_default() {
                                    send(Msg::Section(id, grid(title, cards(pile))));
                                }
                            }
                        }
                        Ok(())
                    }
                    Nav::YouTube(url) if url.starts_with("crate:") => {
                        // A crate to dig through: its little-heard songs, then playlists
                        // and long sets from the same scene.
                        let cr = dig::by_name(&url[6..]).ok_or("That crate is not here any more")?;
                        let songs = dig::crate_songs(cr, 40, &alive);
                        let page = Page { label: "crate", title: cr.name.into(), sub: cr.place.into(), art: songs.first().and_then(|t| t.art.clone()), tracks: songs, ..Default::default() };
                        send(Msg::Page(id, page));
                        dig::crate_rows(cr, &alive, &mut |title, kind, cards| send(Msg::Section(id, crate_row(title, kind, cards))));
                        Ok(())
                    }
                    Nav::YouTube(url) if url.starts_with(SHARED_LIST) => {
                        // A playlist shared from noobify, as its sharer had it: played and
                        // saved as any playlist from a link is (see `share::open_list`).
                        let list = crate::share::open_list(&url[SHARED_LIST.len()..])?;
                        let n = list.tracks.len();
                        let mut sub = format!("Shared playlist \u{b7} {n} song{}", if n == 1 { "" } else { "s" });
                        if !list.by.is_empty() {
                            sub = format!("Shared by {} \u{b7} {n} song{}", list.by, if n == 1 { "" } else { "s" });
                        }
                        if list.unplayable > 0 {
                            sub.push_str(&format!(" \u{b7} {} known only by name left out", list.unplayable));
                        }
                        let title = if list.title.is_empty() { "Shared playlist".to_owned() } else { list.title };
                        // (Its mix played by while it's open, never kept unless it's saved.)
                        crate::transitions::set_ephemeral(&url, list.mix.clone());
                        send(Msg::Page(id, Page { label: "shared list", title, sub, art: list.tracks.iter().find_map(|t| t.art.clone()), tracks: list.tracks, keepable: true, shared_mix: list.mix, ..Default::default() }));
                        Ok(())
                    }
                    Nav::YouTube(url) if url.starts_with(APPLE_LIST) => {
                        // A public Apple Music playlist: its songs by name, each matched
                        // when played and saved as any playlist from a link is.
                        let list = crate::importers::apple_playlist(&url[APPLE_LIST.len()..])?;
                        let n = list.songs.len();
                        let sub = format!("Apple Music playlist \u{b7} {n} song{}", if n == 1 { "" } else { "s" });
                        let tracks: Vec<Track> = list.songs.iter().map(crate::resolve::track_for).collect();
                        send(Msg::Page(id, Page { label: "shared list", title: list.name, sub, tracks, keepable: true, ..Default::default() }));
                        Ok(())
                    }
                    Nav::YouTube(url) if discogs::is_found(&url) => {
                        // A song from Discogs opens as the release it is on.
                        let (title, sub, art, tracks) = discogs::opened(&url).ok_or("That release could not be found")?;
                        let album = discogs::release_of(&url).map(|id| Card { id, name: title.clone(), sub: sub.clone(), art: art.clone(), ..Default::default() });
                        send(Msg::Page(id, Page { label: "album", title, sub, art, tracks, album, ..Default::default() }));
                        Ok(())
                    }
                    Nav::YouTube(url) if catalog::is_found(&url) => {
                        // A song from the catalogue opens as its album.
                        let song = catalog::song(&url).ok_or("That song could not be found")?;
                        let (card, tracks) = catalog::album(&song.album_id).ok_or("That album could not be found")?;
                        let year = card.date.get(..4).unwrap_or_default();
                        let sub = if year.is_empty() { card.sub.clone() } else { format!("{} · {year}", card.sub) };
                        let album = Some(card.clone());
                        send(Msg::Page(id, Page { label: "album", title: card.name, sub, art: card.art, tracks, album, ..Default::default() }));
                        Ok(())
                    }
                    Nav::YouTube(url) if short_spotify(&url) => {
                        let long = follow_short(&url).ok_or("That Spotify link couldn't be opened")?;
                        let nav = pasted(&long).filter(|_| !short_spotify(&long)).ok_or("That Spotify link isn't a playlist, album, artist or song")?;
                        send(Msg::Leads(id, nav));
                        Ok(())
                    }
                    Nav::YouTube(url) => {
                        let found = youtube::open(&url)?;
                        let topic = youtube::topic(&found.title);
                        let seed = found.tracks.first().cloned().unwrap_or_default();
                        let first = seed.uri.clone();
                        let page = Page { label: "youtube", title: found.title, sub: found.sub, art: found.art, tracks: found.tracks, keepable: !found.single, ..Default::default() };
                        send(Msg::Page(id, page));
                        if found.single && alive() {
                            // Similar songs, from YouTube's own mix for this video.
                            let similar: Vec<Track> = dig::similar(&seed).into_iter().filter(|t| t.uri != first).collect();
                            send(Msg::Tracks(id, similar));
                        }
                        // (YouTube's mixes and playlists go with what was opened from
                        // YouTube: a SoundCloud set or track has none of them under it.)
                        let more = if youtube::is_sound_link(&url) { Vec::new() } else { vec![("Long mixes", Kind::YtVideo, youtube::long_mixes(&topic)), ("Playlists", Kind::YtList, youtube::playlists(&topic))] };
                        for (title, kind, cards) in more {
                            if !cards.is_empty() && alive() {
                                send(Msg::Section(id, shelf(title, kind, cards)));
                            }
                        }
                        Ok(())
                    }
                    Nav::Home => {
                        // What was set out to play lately: each list played from once, as
                        // itself, and the songs played on their own (see `jump`).
                        let mut row: Vec<(Kind, Card)> = HISTORY.read(|history| {
                            jump::back(history, 20, |t| youtube::is_track(&t.uri))
                                .into_iter()
                                .map(|e| match e {
                                    jump::Entry::Song(t) => (Kind::YtVideo, youtube::video_card(t)),
                                    jump::Entry::List(l) => (l.kind, l.shown()),
                                })
                                .collect()
                        });
                        // (As the library has them now: a playlist deleted or hidden since
                        // it was played is in neither the grid nor the row, one renamed
                        // has its name. See `list_as_now`.)
                        let hidden = hidden_ids();
                        row.retain_mut(|(kind, c)| list_as_now(*kind, c, &playlists, &hidden));
                        // The quick-access grid, from what is on this PC alone (see `home::grid`):
                        // it shows at once, offline too, and waits for no service.
                        let folder_lists: Vec<Card> = playlists.iter().filter(|c| crate::folders::fills(&c.id)).cloned().collect();
                        let newcomer = dig::newcomer();
                        let grid = home::grid(liked_card(), &row, &playlists, &folder_lists);
                        let quick = |_: &[Card]| -> Vec<(Kind, Card)> { grid.clone() };
                        // `--home-kept` (a developer switch, for filming with `--net`): Home is
                        // the copy kept last time, and its rows ask nothing online (nor is the
                        // Dig got ready after it: see `warm_dig`). So it is in a test run told
                        // `--no-home-fetch` (a build a test drives only: `args::no_home_fetch`).
                        if crate::args::all().any(|a| a == "--home-kept") || crate::args::no_home_fetch() {
                            let kept = snapshot_path("home").and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str::<Page>(&s).ok());
                            send(Msg::Page(id, kept.unwrap_or_else(|| Page { title: "Home".into(), tiles: quick(&[]), ..Default::default() })));
                            return Ok(());
                        }
                        send(Msg::Page(id, Page { title: "Home".into(), tiles: quick(&[]), ..Default::default() }));
                        // Nothing played yet: Home leads with what everyone is playing, its
                        // heading there at once and its songs as they come.
                        let popular = |cards: Vec<Card>, note: &str| Section { slot: HOME_SLOT_POPULAR, note: note.into(), ..shelf(if newcomer { POPULAR_NOW } else { "Popular this month around what you play" }, Kind::YtVideo, cards) };
                        if newcomer {
                            send(Msg::Section(id, popular(Vec::new(), "Finding what people are playing\u{2026}")));
                        }
                        // YouTube's picks take a few seconds, so they are fetched alongside.
                        // They are made again at most every half hour, and only while Home
                        // is being opened or is the page showing (see `dig::HOME_ASKS_EVERY`);
                        // otherwise the rows last made stand. The rest of Home is made from
                        // what is on this PC, every time.
                        let may_ask = |made: bool| dig::home_shown() || (on_screen && !made);
                        let (seed_tx, seed_rx) = channel::<Vec<Track>>();
                        let ask = may_ask(HOME_SHELVES.made());
                        let from_youtube = crate::pool::spawn(move || HOME_SHELVES.get(ask, |y| y.finds.is_empty() && y.long.is_empty() && y.playlists.is_empty() && y.saved.is_none(), || dig::home_shelves(&seed_rx.recv().unwrap_or_default())));
                        // The crates' and scenes' covers not found before, looked up alongside
                        // (their cards show at once without them).
                        let covers = may_ask(true).then(|| {
                            crate::pool::spawn(|| {
                                let mut cards = dig::home_cards(false);
                                cards.extend(dig::home_cards(true));
                                cards
                            })
                        });
                        let ask = may_ask(HOME_TRENDING.made());
                        let trending = crate::pool::spawn(move || HOME_TRENDING.get(ask, |t| t.songs.is_empty() && t.flips.is_empty(), dig::trending));
                        let mut seed_tx = Some(seed_tx);
                        // What was played in noobify itself, on either service, decides what is
                        // suggested; Spotify's own list only stands in before anything was.
                        let spotify_recent = api.recently_played().unwrap_or_default();
                        // Kept in the listening stats too, so what is played on the account
                        // elsewhere builds up here between Spotify's data exports.
                        // (Unless turned off in Settings: see `Config::keep_spotify_recent`.)
                        crate::stats::keep_recent_if(crate::config::load().keep_spotify_recent, &spotify_recent);
                        let spotify_recent: Vec<Track> = spotify_recent.into_iter().map(|(t, _)| t).collect();
                        let recent_cards = distinct_albums(&spotify_recent);
                        send(Msg::Recent(spotify_recent.clone()));
                        // One seed per artist really listened to, newest first (see `dig::seeds`).
                        let seeds = dig::seeds(12, &spotify_recent);
                        let near = {
                            let seeds = seeds.clone();
                            crate::pool::spawn(move || dig::near(&seeds))
                        };
                        if let Some(tx) = seed_tx.take() {
                            let _ = tx.send(seeds.clone());
                        }
                        // Each shelf is optional: one that fails to load is simply left out.
                        // "Jump back in", without what the grid shows already.
                        let row = home::jump_back_in(row, &grid);
                        if !row.is_empty() {
                            let (kinds, cards) = row.into_iter().unzip();
                            send(Msg::Section(id, Section { kinds, ..shelf("Jump back in", Kind::YtVideo, cards) }));
                        }
                        // "On repeat", over the stretch picked last (six months at first):
                        // Spotify's when signed in and it has one, else this PC's own log.
                        if let Some(s) = on_repeat_row(Some(&api), repeat_window()) {
                            send(Msg::Section(id, s));
                        }
                        // First what sits right next to the artists played lately: songs by
                        // their neighbours, and those artists themselves.
                        let (shelves, artists) = near.join().unwrap_or_default();
                        for (title, cards) in shelves {
                            send(Msg::Section(id, shelf(&title, Kind::YtVideo, cards)));
                        }
                        if artists.len() >= 4 {
                            send(Msg::Section(id, shelf("Artists near what you play", Kind::Artist, artists)));
                        }
                        let mut yt = from_youtube.join().ok().flatten().map(|y| (*y).clone()).unwrap_or_default();
                        if !yt.finds.is_empty() {
                            send(Msg::Section(id, shelf("New finds from what you played", Kind::YtVideo, std::mem::take(&mut yt.finds))));
                        }
                        // What is being played a lot right now, around what was played here.
                        let mut trending = trending.join().ok().flatten().map(|t| (*t).clone()).unwrap_or_default();
                        if !trending.songs.is_empty() {
                            send(Msg::Section(id, popular(std::mem::take(&mut trending.songs), "")));
                        } else if newcomer {
                            send(Msg::Section(id, popular(Vec::new(), "Popular songs show up here once you're online.")));
                        }
                        // A couple of them make no shelf.
                        if trending.flips.len() >= 5 {
                            send(Msg::Section(id, shelf("Mashups, edits and remixes", Kind::YtVideo, std::mem::take(&mut trending.flips))));
                        }
                        if !yt.long.is_empty() {
                            send(Msg::Section(id, shelf("Mixes and sets", Kind::YtVideo, std::mem::take(&mut yt.long))));
                        }
                        if !yt.playlists.is_empty() {
                            send(Msg::Section(id, shelf("Playlists around what you played", Kind::YtList, std::mem::take(&mut yt.playlists))));
                        }
                        if let Some((name, cards)) = yt.saved.take() {
                            send(Msg::Section(id, shelf(&format!("Because you saved {name}"), Kind::YtVideo, cards)));
                        }
                        // Last of all here, for digging: scenes of today and crates of old records, near the listener's
                        // taste and further out, each with the songs of one of them. The
                        // cards at once, with the covers found before; each row of songs
                        // as found in the last half hour, or else waiting to be scrolled
                        // near (`want_row`), showing what it held last time meanwhile.
                        let last_home = snapshot_path("home").and_then(|f| std::fs::read_to_string(f).ok()).and_then(|s| serde_json::from_str::<Page>(&s).ok());
                        let row = |row: u8| -> Option<Section> {
                            let kept = home_row_kept(row);
                            // (One that came back empty waits to be tried again when near.)
                            if kept.fresh() && kept.last().is_some_and(|found| found.is_some()) {
                                return kept.last().and_then(|found| home_row_section(row, &found));
                            }
                            let first = dig::home_crates(row == HOME_ROW_SCENE).first().map(|cr| dig::home_row_title(cr)).unwrap_or_default();
                            let before = kept.last().and_then(|found| home_row_section(row, &found)).or_else(|| {
                                let prefix = if row == HOME_ROW_SCENE { "Right now: " } else { "From the crates: " };
                                last_home.as_ref()?.sections.iter().find(|s| s.row == row || (s.row == 0 && s.title.starts_with(prefix))).cloned()
                            });
                            let title = before.as_ref().map_or(first, |b| b.title.clone());
                            Some(Section { row, waiting: true, title, ..before.unwrap_or_else(|| shelf("", Kind::YtVideo, Vec::new())) })
                        };
                        let scenes = dig::home_cards_now(true);
                        if !scenes.is_empty() {
                            send(Msg::Section(id, shelf("Scenes right now", Kind::YtList, scenes)));
                        }
                        if let Some(s) = row(HOME_ROW_SCENE) {
                            send(Msg::Section(id, s));
                        }
                        send(Msg::Section(id, shelf("Crates: dig somewhere new", Kind::YtList, dig::home_cards_now(false))));
                        if let Some(s) = row(HOME_ROW_CRATE) {
                            send(Msg::Section(id, s));
                        }
                        // The listener's music folders and imported playlists, when they have any.
                        let own = home::local_and_imported(&library::playlists(&[]), crate::folders::fills, &library::imported_ids());
                        if !own.is_empty() {
                            send(Msg::Section(id, shelf("Local & imported", Kind::Playlist, own)));
                        }
                        // Spotify's side comes after: what was played there, and its radio for
                        // the Spotify songs among those played here.
                        if !recent_cards.is_empty() {
                            send(Msg::Section(id, shelf("Recently played on Spotify", Kind::Album, recent_cards.clone())));
                        }
                        let mut picks: Vec<Card> = Vec::new();
                        for seed in seeds.iter().filter(|t| !youtube::is_track(&t.uri)).take(2) {
                            for c in distinct_albums(&radio(&seed.uri).unwrap_or_default()) {
                                if !recent_cards.iter().chain(&picks).any(|k| k.id == c.id) {
                                    picks.push(c);
                                }
                            }
                        }
                        if !picks.is_empty() {
                            send(Msg::Section(id, shelf("Recommended on Spotify", Kind::Album, picks)));
                        }
                        let top = api.top_artists().unwrap_or_default();
                        let mut fresh: Vec<Card> = Vec::new();
                        for artist in top.iter().take(6) {
                            if !alive() {
                                return Ok(());
                            }
                            let found = match session_player.as_ref().map(|p| p.releases(&artist.id, 3)) {
                                Some(Ok(cards)) => Ok(cards),
                                _ => api.artist_albums(&artist.id),
                            };
                            if let Ok(mut releases) = found {
                                releases.sort_by(|a, b| b.date.cmp(&a.date));
                                let new: Vec<Card> = releases.into_iter().take(3).filter(|r| !fresh.iter().any(|f| f.id == r.id)).collect();
                                fresh.extend(new);
                            }
                        }
                        fresh.sort_by(|a, b| b.date.cmp(&a.date));
                        if !fresh.is_empty() {
                            send(Msg::Section(id, shelf("New from artists you love", Kind::Album, fresh)));
                        }
                        if !top.is_empty() {
                            send(Msg::Section(id, shelf("Your top artists", Kind::Artist, top)));
                        }
                        if let Some(covers) = covers {
                            send(Msg::Covers(id, covers.join().unwrap_or_default()));
                        }
                        Ok(())
                    }
                    Nav::Liked => {
                        send(Msg::Page(id, Page { label: "playlist", title: "Liked Songs".into(), ..Default::default() }));
                        // Songs liked here (from YouTube, SoundCloud, or Spotify songs liked
                        // in noobify) and Spotify's liked songs, all in one list by when each
                        // was liked, newest first.
                        let saved = youtube::saved();
                        let times = youtube::saved_times(&saved);
                        let mut here: std::collections::VecDeque<(u64, Track)> = times.into_iter().zip(saved).map(|(at, t)| (at, Track { added_at: at, ..t })).collect();
                        if !api.connected() {
                            send(Msg::Tracks(id, here.into_iter().map(|(_, t)| t).collect()));
                            return Ok(());
                        }
                        let player = session_player.as_ref().ok_or("Spotify is not connected")?;
                        let unliked = library::unliked();
                        let mine: std::collections::HashSet<String> = here.iter().map(|(_, t)| t.uri.clone()).collect();
                        let wanted = |uri: &String| !unliked.contains(uri) && !mine.contains(uri);
                        // Sends Spotify's `some` (newest first) with every song liked here
                        // since the oldest of them before it, in order. `last`: nothing older
                        // follows, so the rest of those liked here go too.
                        let send_merged = |here: &mut std::collections::VecDeque<(u64, Track)>, some: &[(String, u64)], last: bool| -> Result<(), String> {
                            let uris: Vec<String> = some.iter().map(|(u, _)| u.clone()).collect();
                            let songs = if uris.is_empty() { Vec::new() } else { player.through(|session| async move { shelf::songs(&session, &uris).await })? };
                            let mut by_uri: std::collections::HashMap<String, Track> = songs.into_iter().map(|t| (t.uri.clone(), t)).collect();
                            let mut out = Vec::new();
                            for (uri, at) in some {
                                while here.front().is_some_and(|(h, _)| h >= at) {
                                    out.push(here.pop_front().unwrap().1);
                                }
                                if let Some(t) = by_uri.remove(uri) {
                                    out.push(Track { added_at: *at, ..t });
                                }
                            }
                            if last {
                                out.extend(here.drain(..).map(|(_, t)| t));
                            }
                            send(Msg::Tracks(id, out));
                            Ok(())
                        };
                        // The newest fifty first, from one page of the collection, so a long
                        // list shows something within a second or two; then the rest, a
                        // hundred at a time, once the whole list is read.
                        let mut shown = std::collections::HashSet::new();
                        if let Ok(Ok(first)) = player.through(|session| async move { shelf::liked_first(&session).await }) {
                            let some: Vec<(String, u64)> = first.into_iter().filter(|(uri, _)| wanted(uri)).take(50).collect();
                            shown.extend(some.iter().map(|(u, _)| u.clone()));
                            send_merged(&mut here, &some, false)?;
                        }
                        let mut rest = (*shelf::liked_timed_shared(player)?).clone();
                        rest.retain(|(uri, _)| wanted(uri) && !shown.contains(uri));
                        send(Msg::Expect(id, mine.len() + shown.len() + rest.len(), String::new()));
                        if rest.is_empty() {
                            send_merged(&mut here, &[], true)?;
                        }
                        let chunks = rest.chunks(100).count();
                        for (n, some) in rest.chunks(100).enumerate() {
                            if !alive() {
                                break;
                            }
                            shelf::busy();
                            send_merged(&mut here, some, n + 1 == chunks)?;
                        }
                        Ok(())
                    }
                    Nav::Playlist(mut c) => {
                        // One that came from a pasted link: its name and picture first, and
                        // it is not the library's (until saved), so it can't be renamed or
                        // taken out, only kept.
                        let mine = library::is_own(&c.id) || playlists.iter().any(|p| p.id == c.id);
                        if c.name.is_empty() {
                            let player = session_player.as_ref().ok_or("Connect Spotify to open Spotify playlists")?;
                            let pid = c.id.clone();
                            let (name, about, art) = player.through(|session| async move { shelf::about_playlist(&session, &pid).await })??;
                            (c.name, c.sub, c.art) = (name, about, art);
                        }
                        let sub = jump::strip_kind_prefix(Kind::Playlist, &c.sub).to_owned();
                        let page = Page { label: "playlist", title: c.name, sub, art: c.art, playlist_id: mine.then(|| c.id.clone()), keepable: !mine, ..Default::default() };
                        send(Msg::Page(id, page));
                        // One made here is only the songs put into it here.
                        if library::is_own(&c.id) {
                            send(Msg::Tracks(id, youtube::extras(&c.id)));
                            return Ok(());
                        }
                        // One of Spotify's: its songs, less the ones taken out here.
                        let dropped = library::dropped(&c.id);
                        let send = |m: Msg| match m {
                            Msg::Tracks(id, mut t) => {
                                t.retain(|t| !dropped.contains(&t.uri));
                                send(Msg::Tracks(id, t))
                            }
                            other => send(other),
                        };
                        // Read through the playback session: Spotify's Web API will not
                        // list other people's playlists for this app, and limits how
                        // often it may be asked at all.
                        // (Spotify's own songs, so a song also added here isn't listed twice.)
                        let mut theirs: Vec<String> = Vec::new();
                        let listed = match &session_player {
                            // Songs looked up before (see `player::tracks_of`) come at
                            // once; the others a batch at a time, in the playlist's order.
                            Some(player) => (|| {
                                let pid = c.id.clone();
                                let (listing, _) = player.through(|session| async move { lists::listing(&session, &pid).await })??;
                                theirs.clone_from(&listing.uris);
                                let total = listing.uris.iter().filter(|u| !dropped.contains(*u)).count();
                                send(Msg::Expect(id, total, listing.note()));
                                let uris = listing.uris;
                                // (A song can be in a playlist twice, each time put in when
                                // it was: the times go with the songs in order.)
                                let mut added = uris.iter().cloned().zip(listing.added).fold(std::collections::HashMap::<String, std::collections::VecDeque<u64>>::new(), |mut all, (uri, at)| {
                                    all.entry(uri).or_default().push_back(at);
                                    all
                                });
                                let mut gaps: Vec<String> = Vec::new();
                                let (first, rest) = uris.split_at(uris.len().min(30));
                                for some in std::iter::once(first).chain(rest.chunks(100)) {
                                    if !alive() {
                                        break;
                                    }
                                    shelf::busy();
                                    let mut songs = player.through(|session| async move { shelf::songs(&session, some).await })?;
                                    for t in &mut songs {
                                        t.added_at = added.get_mut(&t.uri).and_then(|times| times.pop_front()).unwrap_or(0);
                                    }
                                    gaps.extend(songs.iter().filter(|t| t.unloaded()).map(|t| t.uri.clone()));
                                    send(Msg::Tracks(id, songs));
                                }
                                // Songs Spotify wouldn't describe (they stay hidden) are
                                // asked for again, more slowly, while the page is open,
                                // each shown in its place once it comes.
                                for wait in [20, 60, 180] {
                                    if gaps.is_empty() {
                                        break;
                                    }
                                    for _ in 0..wait {
                                        if !alive() {
                                            return Ok(());
                                        }
                                        std::thread::sleep(Duration::from_secs(1));
                                    }
                                    let ask: Vec<librespot_core::SpotifyUri> = gaps.iter().filter_map(|u| librespot_core::SpotifyUri::from_uri(u).ok()).collect();
                                    let got = player.through(|session| async move { player::tracks_of(&session, &ask).await }).unwrap_or_default();
                                    gaps.retain(|u| !got.iter().any(|t| t.uri == *u));
                                    log::info!("playlist: {} songs Spotify didn't describe came on asking again, {} still missing", got.len(), gaps.len());
                                    if !got.is_empty() {
                                        send(Msg::Filled(id, got));
                                    }
                                }
                                Ok(())
                            })(),
                            None => api.playlist(&c.id, |t| {
                                send(Msg::Tracks(id, t));
                                alive()
                            }),
                        };
                        // The songs added to this playlist here follow Spotify's.
                        let mut videos = youtube::extras(&c.id);
                        videos.retain(|t| !theirs.contains(&t.uri));
                        if !videos.is_empty() {
                            send(Msg::Tracks(id, videos));
                        }
                        listed
                    }
                    Nav::Album(album) if discogs::is_found(&album) => {
                        // A Discogs release, by any of its songs (their album link).
                        let (title, sub, art, tracks) = discogs::opened(&album).ok_or("That release could not be found")?;
                        let album = discogs::release_of(&album).map(|id| Card { id, name: title.clone(), sub: sub.clone(), art: art.clone(), ..Default::default() });
                        send(Msg::Page(id, Page { label: "album", title, sub, art, tracks, album, ..Default::default() }));
                        Ok(())
                    }
                    Nav::Album(album) if catalog::is_found(album.strip_prefix("track:").unwrap_or(&album)) => {
                        // One of the catalogue's songs: the album it is on.
                        let album = match album.strip_prefix("track:") {
                            Some(song) => catalog::song(song).map(|t| t.album_id).filter(|a| !a.is_empty()).ok_or("That song could not be found")?,
                            None => album,
                        };
                        let (mut card, mut tracks) = catalog::album(&album).ok_or("That album could not be found")?;
                        // A song's one-song release saying which album it is from: that album.
                        if let Some((c, t)) = album_of_single(&card.name, &tracks, catalog::songs_found).and_then(|t| catalog::album(&t.album_id)) {
                            (card, tracks) = (c, t);
                        }
                        let year = card.date.get(..4).unwrap_or_default();
                        let sub = if year.is_empty() { card.sub.clone() } else { format!("{} · {year}", card.sub) };
                        let album = Some(card.clone());
                        send(Msg::Page(id, Page { label: "album", title: card.name, sub, art: card.art, tracks, album, ..Default::default() }));
                        Ok(())
                    }
                    Nav::Album(album) => {
                        // A pasted link to a song: the album it is on.
                        let album = match album.strip_prefix("track:") {
                            Some(song) => {
                                let player = session_player.as_ref().ok_or("Connect Spotify to open Spotify links")?;
                                let uri = librespot_core::SpotifyUri::from_uri(&format!("spotify:track:{song}")).map_err(|e| e.to_string())?;
                                let found = player.through(|session| async move { crate::player::tracks_of(&session, &[uri]).await })?;
                                found.into_iter().next().map(|t| t.album_id).filter(|a| !a.is_empty()).ok_or("Spotify doesn't know that song")?
                            }
                            None => album,
                        };
                        let open = |album: &str| match (api.album(album), &session_player) {
                            (Err(_), Some(player)) => player.album(album),
                            (a, _) => a,
                        };
                        let mut a = open(&album)?;
                        // A song's one-song release saying which album it is from: that album.
                        if let Some(b) = album_of_single(&a.card.name, &a.tracks, |q| api.search_tracks(q, 10).unwrap_or_default()).and_then(|t| open(&t.album_id).ok()) {
                            a = b;
                        }
                        let year = a.card.date.get(..4).unwrap_or_default();
                        let sub = if year.is_empty() { a.card.sub.clone() } else { format!("{} · {year}", a.card.sub) };
                        // (No id, no saving: it couldn't be opened again from the library.)
                        let album = Some(a.card.clone()).filter(|c| !c.id.is_empty());
                        let page = Page { label: "album", title: a.card.name, sub, art: a.card.art, tracks: a.tracks, album, ..Default::default() };
                        send(Msg::Page(id, page));
                        Ok(())
                    }
                    nav @ Nav::Artist(_) => {
                        let late = {
                            let (tx, ctx, live) = (tx.clone(), ctx.clone(), live.clone());
                            move |m: Msg| {
                                if live.load(Ordering::Relaxed) == id {
                                    let _ = tx.send(m);
                                    ctx.request_repaint();
                                }
                            }
                        };
                        let loaded = one_artist(&nav, id, on_screen, session_player.clone(), api.clone(), spotify, &send, &alive, late);
                        // Offline, a page that couldn't load shows what this PC has of them.
                        let Nav::Artist(shown) = &nav else { return loaded };
                        match loaded.as_ref().err().and_then(|_| artists::offline_page(&shown, &artists::pool(), net::up())) {
                            Some(page) => {
                                send(Msg::Page(id, page));
                                Ok(())
                            }
                            None => loaded,
                        }
                    }
                    // Offline (see `net`), the songs on this PC alone, said so.
                    Nav::Search(q) if !net::up() => {
                        let tracks = search::on_this_pc(&q, songs_here());
                        let lists = search::own_lists_matching(&q, &library_lists(&playlists));
                        let c = search::candidates(&[], None, &[], &tracks, &lists);
                        let hero = search::top_result(&q, &c.iter().map(|x| x.0.clone()).collect::<Vec<_>>()).map(|i| Hero::of(&c[i]));
                        send(Msg::Page(id, Page { label: "search", title: format!("\"{q}\""), sub: concat!("Offline: showing songs on ", crate::os::this_pc!()).into(), tracks, hero, ..Default::default() }));
                        if !lists.is_empty() {
                            send(Msg::Section(id, Section { slot: SLOT_PLAYLISTS, ..shelf("Playlists", Kind::Playlist, lists) }));
                        }
                        Ok(())
                    }
                    Nav::Search(q) => {
                        // The listener's own songs and playlists that match, looked up
                        // alongside: on this PC only, nothing asked of any service.
                        let own = {
                            let (q, lists) = (q.clone(), playlists.clone());
                            crate::pool::spawn(move || (search::on_this_pc(&q, songs_here()).into_iter().take(12).collect::<Vec<Track>>(), search::own_lists_matching(&q, &library_lists(&lists))))
                        };
                        // (Waited for once, by whichever page is put together first.)
                        let (own, mine) = (std::cell::Cell::new(Some(own)), std::cell::OnceCell::<(Vec<Track>, Vec<Card>)>::new());
                        let joined = || own.take().and_then(|h| h.join().ok()).unwrap_or_default();
                        // (The artist of the album a search names, asked for once.)
                        let lead = std::cell::OnceCell::new();
                        let artist_called = |name: &str| -> Option<Card> { lead.get_or_init(|| catalog::artist(name)).clone() };
                        // Everything is asked at the same time (see `search`). What the
                        // record services and this PC have is shown as soon as they
                        // answer: YouTube's search can take seconds, and its uploads
                        // join the page when they come.
                        let shown = std::cell::OnceCell::new();
                        let first = |so_far: &search::Songs| {
                            // (A search let go of meanwhile asks nothing more and sends nothing.)
                            if !alive() {
                                return;
                            }
                            let (own_songs, own_lists) = mine.get_or_init(joined);
                            let page = search_page(&q, so_far, own_songs, own_lists, &artist_called, None).0;
                            let _ = shown.set((page.tiles.clone(), page.hero.clone()));
                            send(Msg::Page(id, page));
                        };
                        let (found, sounds) = search::songs_as_found(Arc::new(search::Web(Some(api.clone()))), &q, true, first)?;
                        let (own_songs, own_lists) = mine.get_or_init(joined);
                        let (page, sent) = search_page(&q, &found, own_songs, own_lists, &artist_called, shown.get());
                        send(Msg::Page(id, page));
                        // SoundCloud's answers come last, in a shelf of their own: its search
                        // takes 3 to 5 seconds, and finding which of its songs anyone may play
                        // (most need a subscription when signed out) about 4 more. So the page
                        // is done (and its spinner gone) without them: they follow on a thread
                        // of their own, into this same search, and only if it is still the one
                        // on screen (live; a newer search or page drops them).
                        let late = {
                            let (tx, ctx) = (tx.clone(), ctx.clone());
                            only_while_live(live.clone(), id, move |m| {
                                let _ = tx.send(m);
                                ctx.request_repaint();
                            })
                        };
                        let q = q.clone();
                        crate::pool::spawn(move || soundcloud_late(id, &q, sent.tiles, sent.named, sounds, late));
                        Ok(())
                    }
                }
            }))
            .unwrap_or_else(|panic| Err(PageDone::why(panic.as_ref())));
            send(Msg::Done(id, result));
            finished.said();
        };
        let run = move || crate::limits::area(area, run);
        match pri {
            None => {
                crate::pool::spawn(run);
                None
            }
            Some(pri) => Some(Hurry { ticket: jobs::queued(pri, run), waited: held }),
        }
    }

    /// The id the page on screen is loaded under.
    fn page_id(&self) -> u64 {
        self.following.unwrap_or_else(|| self.load_id.load(Ordering::Relaxed))
    }

    /// Gets the Dig ready in the background, for whenever it is opened.
    fn warm_dig(&mut self, ctx: &egui::Context) {
        // (Not with `--home-kept`: a filming run asks nothing for the rows it won't show.)
        if crate::args::all().any(|a| a == "--home-kept") {
            return;
        }
        self.warm_page(ctx, Nav::YouTube("crates:dig".into()), false, jobs::Pri::Idle);
    }

    /// One of Home's rows of songs (`Section::row`) has been scrolled near (within a
    /// screen of the view): it is loaded now, as found in the last half hour if it was.
    /// One load of each at a time; one that is still going when Home is left finishes,
    /// and is kept for when it is shown again.
    fn want_row(&mut self, ctx: &egui::Context, row: u8) {
        // (Not in a test run told `--no-home-fetch`: its Home asks nothing online.)
        if crate::args::no_home_fetch() || self.rows_loading.contains(&row) {
            return;
        }
        self.rows_loading.push(row);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let found = crate::limits::area("home", || home_row_kept(row).get(true, Option::is_none, || dig::home_row(row == HOME_ROW_SCENE)));
            let section = found.and_then(|found| home_row_section(row, &found));
            let _ = tx.send(Msg::Row(row, section));
            ctx.request_repaint();
        });
    }

    /// A row of Home's has been loaded: it takes the place of what stood for it, on the
    /// page showing, the one arriving behind it and the copies kept.
    fn fill_row(&mut self, row: u8, section: Option<Section>) {
        self.rows_loading.retain(|r| *r != row);
        if section.as_ref().is_some_and(|s| !repeat_is_current(s.repeat)) {
            return;
        }
        let fill = |page: &mut Page| {
            if let Some(at) = page.sections.iter().position(|s| s.row == row && (s.waiting || row == HOME_ROW_REPEAT)) {
                match &section {
                    Some(s) => page.sections[at] = s.clone(),
                    None => drop(page.sections.remove(at)),
                }
            } else if let (HOME_ROW_REPEAT, Some(s)) = (row, &section) {
                // ("On repeat" goes right after "Jump back in", or first.)
                let at = page.sections.iter().position(|s| s.title == "Jump back in").map_or(0, |i| i + 1);
                page.sections.insert(at, s.clone());
            }
        };
        let home = matches!(self.nav, Some(Nav::Home));
        if home {
            fill(&mut self.page);
            if let Some(fresh) = self.fresh.as_mut() {
                fill(fresh);
            }
        }
        if let Some((_, page)) = self.ready.get_mut("home") {
            fill(page);
        }
        for (key, page) in self.ahead.values_mut() {
            if key == "home" {
                fill(page);
            }
        }
        // (Home's copy for next time holds it too, once Home is all there.)
        if home && !self.loading && self.page_error.is_none() {
            if let Some(file) = snapshot_path("home") {
                keep_page(file, self.page.clone());
            }
        }
    }

    /// Crates' cards without a cover have been scrolled near on a page of crates: their
    /// covers are looked up (those not found without one lately, see `dig::covered`),
    /// rather than every crate's at once.
    fn want_covers(&mut self, ctx: &egui::Context, names: Vec<String>) {
        let crates: Vec<&'static dig::Crate> = names.iter().filter(|n| self.covers_asked.insert((*n).clone())).filter_map(|n| dig::by_name(n)).collect();
        if crates.is_empty() {
            return;
        }
        let (tx, ctx, id, failed) = (self.tx.clone(), ctx.clone(), self.page_id(), self.covers_failed.clone());
        crate::pool::spawn(move || {
            let found = crate::limits::area("crates", || dig::cards_now(&crates).1);
            let cards = crate::limits::area("crates", || dig::covered(found.clone()));
            lock(&failed).extend(dig::covers_failed(&found));
            let _ = tx.send(Msg::Covers(id, cards));
            ctx.request_repaint();
        });
    }

    /// How long after one cover lookup ahead the next may begin.
    const PREFILL_APART: Duration = Duration::from_millis(700);

    /// The first crates of the shelf in view on Your crates (`shelf`, as shown): the
    /// next of them without a collage has its covers looked up in the catalogue, one
    /// crate at a time and a few in a run of noobify (see `dig::Prefill`), and its
    /// card shows them when they are there. A song starting, a page loading and a
    /// crate being dug into go first; nothing is asked in the demo, offline or in a
    /// sealed run, and a crate nothing came of keeps its sleeve.
    fn want_prefill(&mut self, ctx: &egui::Context, shelf: Vec<String>) {
        if self.demo || self.prefill.left() == 0 || self.prefilling.load(Ordering::Relaxed) {
            return;
        }
        if let Some(wait) = self.prefill_at.and_then(|at| Self::PREFILL_APART.checked_sub(at.elapsed())) {
            ctx.request_repaint_after(wait);
            return;
        }
        let busy = self.loading || self.player.as_ref().is_some_and(|p| p.state.locked().loading);
        let Some(cr) = self.prefill.next(&shelf, busy) else { return };
        self.prefilling.store(true, Ordering::Relaxed);
        self.prefill_at = Some(Instant::now());
        let (tx, ctx, id, under_way) = (self.tx.clone(), ctx.clone(), self.page_id(), self.prefilling.clone());
        crate::pool::spawn(move || {
            let found = crate::limits::area("crates", || dig::prefill(cr));
            under_way.store(false, Ordering::Relaxed);
            if found {
                let _ = tx.send(Msg::Covers(id, dig::covered(vec![cr])));
            }
            ctx.request_repaint();
        });
    }

    /// The pointer is on the way to the Dig this frame (its tab, its pill in the top
    /// bar; not a crate's card, which opens the crate): once it has rested there for
    /// about 150 ms, the Dig is got ready, so a click on it opens at once. Only then:
    /// the Dig asks YouTube for five crates' songs, too much to make on every start for
    /// a page that may not be opened. (By keyboard there is nothing to rest on: the page
    /// fills as it loads, as any other does.)
    fn rest_on_dig(&mut self, ctx: &egui::Context) {
        // (Not where a Dig made ahead serves nothing: offline, the saved songs, Discogs.)
        if !dig::warms_ahead(config::load().dig.mode, net::up(), true) {
            return;
        }
        let frame = ctx.cumulative_pass_nr();
        match self.dig_rest {
            Some((since, last)) if last + 1 >= frame => {
                self.dig_rest = Some((since, frame));
                if since.elapsed() >= Duration::from_millis(150) {
                    self.warm_dig(ctx);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(160) - since.elapsed());
                }
            }
            _ => {
                self.dig_rest = Some((Instant::now(), frame));
                ctx.request_repaint_after(Duration::from_millis(160));
            }
        }
    }

    /// Runs `work` against the Web API on a worker thread.
    fn background(&self, ctx: &egui::Context, work: impl FnOnce(&Api, &dyn Fn(Msg)) + Send + 'static) {
        let Some(api) = self.api.clone() else { return };
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            work(&api, &|m| {
                let _ = tx.send(m);
                ctx.request_repaint();
            })
        });
    }

    /// Looks up the liked state of songs not seen before.
    fn check_liked(&mut self, ctx: &egui::Context, tracks: &[Track]) {
        if matches!(self.nav, Some(Nav::Liked)) {
            // (All but the ones liked here are there because Spotify lists them.)
            self.liked.extend(tracks.iter().filter(|t| !self.yt_saved.iter().any(|s| s.uri == t.uri)).map(|t| (t.uri.clone(), true)));
            return;
        }
        let unknown: Vec<String> = tracks.iter().map(|t| &t.uri).filter(|u| u.starts_with("spotify:track:") && !self.liked.contains_key(*u)).cloned().collect();
        if unknown.is_empty() {
            return;
        }
        // Assume "not liked" until the answer arrives, so nothing is asked twice.
        self.liked.extend(unknown.iter().map(|u| (u.clone(), false)));
        let Some(player) = self.player.clone() else { return };
        self.background(ctx, move |_, send| {
            if let Ok(liked) = shelf::liked_shared(&player) {
                send(Msg::Liked(unknown.into_iter().map(|uri| (liked.contains(&uri), uri)).map(|(on, uri)| (uri, on)).collect()));
            }
        });
    }

    /// Likes or unlikes a song, here only: a liked song is kept on this computer, and
    /// one of Spotify's liked songs that is unliked is remembered as such. Spotify's own
    /// list is never changed.
    fn set_liked(&mut self, track: Track, on: bool) {
        let on_spotify = self.liked.get(&track.uri).copied().unwrap_or(false);
        if on && !on_spotify && kept_page("liked") {
            // Liked Songs is downloaded: this one comes in too, ahead of the others.
            youtube::preload(jobs::Pri::Soon, youtube::source_for(&track, true).into_iter().collect());
        } else if !on {
            // (Still kept if it is on a downloaded page: that page wants it again.)
            downloads::unwant(&youtube::source_for(&track, true).map(|s| youtube::key_of(&s)).into_iter().collect::<Vec<_>>());
        }
        // Changed in the list as kept, not written over with the copy on screen: that
        // one is empty if the list couldn't be read when noobify started.
        self.yt_saved = youtube::set_saved(&track, on && !on_spotify);
        // A song of the party liked while in it: for its recap's "Saved by".
        if on {
            crate::party_log::like_here(&track);
            crate::taste::record_like(&track);
        }
        if on_spotify {
            if on { self.unliked.remove(&track.uri) } else { self.unliked.insert(track.uri.clone()) };
            library::set_unliked(&track.uri, !on);
        }
        // Liked Songs, open, shows it at once (the copy loading behind it too).
        if matches!(self.nav, Some(Nav::Liked)) {
            show_liked(&mut self.page, &track, on);
            if let Some(fresh) = self.fresh.as_mut() {
                show_liked(fresh, &track, on);
            }
        }
        if matches!(self.nav, Some(Nav::Liked)) && !on {
            self.say(format!("Removed \"{}\" from Liked Songs", track.name), Some(Undo::Liked(track)));
        }
    }

    /// Shows the lyrics of `track`: at once when they were fetched ahead, or else as
    /// soon as they come. Playing its music video's own sound (`voiced`, by the video's
    /// id), those timed to that video's captions, where it has them.
    /// Those timed to the video are looked for while the record's show (followed by
    /// where the song is in the record): they take over only once some come (see
    /// `Msg::Lyrics`), so a video without captions never blanks the words a moment.
    ///
    /// A video that is the song in several pieces is asked with `voiced` as none: the
    /// record's words then follow the pieces (see `video::Picture::pieced`).
    fn want_lyrics(&mut self, ctx: &egui::Context, track: &Track, voiced: Option<&str>) {
        let video_key = voiced.map(|id| lyric_key(&track.uri, Some(id))).filter(|k| !self.lyric_video_none.contains(k) && !lyrics_lately(k));
        if let Some(vk) = &video_key {
            if self.lyrics.as_ref().is_some_and(|(k, _)| k == vk) {
                return;
            }
            if let Some((_, lines, heard)) = self.lyric_kept.iter().find(|(k, ..)| k == vk) {
                self.lyric_heard = heard.clone();
                self.lyrics = Some((vk.clone(), Some(lines.clone())));
                self.lyric_at = usize::MAX;
                return;
            }
            self.ask_lyrics(ctx, track, voiced.map(str::to_owned));
        }
        let key = track.uri.clone();
        if self.lyrics.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        self.lyrics = Some((key.clone(), None));
        self.lyric_heard.clear();
        if let Some(set) = show_set().filter(|s| self.demo && !s.lyrics.is_empty()) {
            self.lyrics = Some((track.uri.clone(), Some(set.lyrics.iter().map(|(at, line)| (Some(*at), line.clone())).collect())));
            return;
        }
        if self.demo {
            // Words of our own, so the demo looks like a song with lyrics.
            const WORDS: [&str; 16] = [
                "We left the porch light on for you",
                "The harbour hums a song we knew",
                "Salt in the air and static on the line",
                "I count the waves to pass the time",
                "Low tide, low tide",
                "Everything we lost comes washing back tonight",
                "Low tide, low tide",
                "Hold me where the water meets the light",
                "Paper boats and evening news",
                "Neon spilling on our shoes",
                "You said forever like it's easy to say",
                "I said it back, then drifted away",
                "Low tide, low tide",
                "Every little thing is coming back to shore",
                "Low tide, low tide",
                "I don't need the ocean anymore",
            ];
            self.lyrics = Some((track.uri.clone(), Some((0..40).map(|i| (Some(i * 4000), WORDS[i as usize % WORDS.len()].to_owned())).collect())));
            return;
        }
        if let Some((_, lines, heard)) = self.lyric_kept.iter().find(|(k, ..)| *k == key) {
            self.lyric_heard = heard.clone();
            self.lyrics = Some((key, Some(lines.clone())));
            self.lyric_at = usize::MAX;
            return;
        }
        self.ask_lyrics(ctx, track, None);
    }

    /// Fetches the lyrics of the song playing a few seconds in, and of the next one
    /// in its last half minute, so they are there before they are opened. (One small
    /// request to LRCLIB a song, and the captions of its upload.)
    pub(crate) fn lyrics_ahead(&mut self, ctx: &egui::Context) {
        self.say_pace();
        let Some(player) = self.player.clone() else { return };
        if self.demo {
            return;
        }
        let s = player.state.locked();
        let Some(cur) = s.current().cloned() else { return };
        if !s.playing || s.loading {
            return;
        }
        let (pos, dur) = (s.position_ms(), cur.duration_ms);
        let next = (dur > 0 && dur.saturating_sub(pos) < 30_000).then(|| s.coming(1).into_iter().next()).flatten();
        drop(s);
        // A song's words are timed by the upload it plays from, so they wait until that
        // is found (looked at once a second).
        let second = pos / 1000;
        if second == std::mem::replace(&mut self.lyric_second, second) {
            return;
        }
        let wanted = |t: &Track| !self.lyric_kept.iter().any(|(u, ..)| *u == t.uri) && !self.lyric_asked.contains(&t.uri) && lyrics::upload_known(t) && !lyrics_lately(&t.uri);
        let ask: Vec<Track> = [(pos > 3000).then_some(cur), next].into_iter().flatten().filter(|t| wanted(t)).collect();
        for t in ask {
            self.ask_lyrics(ctx, &t, None);
        }
    }

    /// Says so, once each time, when noobify starts asking YouTube fast enough to near
    /// its limit (songs skipped through quickly), and what it does about it. Said
    /// again only after the pace has been back to calm.
    fn say_pace(&mut self) {
        self.say_limits();
        static SAID: std::sync::Mutex<Option<(youtube::Pace, Instant)>> = std::sync::Mutex::new(None);
        let mut said = SAID.lock().unwrap();
        if said.as_ref().is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(2)) {
            return;
        }
        let was = said.map_or(youtube::Pace::Calm, |(p, _)| p);
        // (Nor just after "YouTube is back": the asks counted are from before the hold.)
        let now = if youtube::refused() || limits::YOUTUBE_MEDIA.back_within(30) { youtube::Pace::Calm } else { youtube::pace() };
        // "Changing songs quickly" only when songs are being started quickly: not after
        // opening pages (an artist's or an album's asks YouTube too) or a search.
        let skipping = crate::player::starts_within(Duration::from_secs(60)) >= 4;
        let speak = now > was && (now == youtube::Pace::Hot || skipping);
        // The highest said so far is kept until calm again, so it isn't said twice.
        *said = Some((if now == youtube::Pace::Calm { now } else if speak { now.max(was) } else { was }, Instant::now()));
        if speak {
            drop(said);
            let words = match now {
                youtube::Pace::Busy => concat!("You're changing songs quickly, so noobify waits a moment before loading each one from YouTube. That keeps YouTube from limiting you. Songs on ", crate::os::this_pc!(), " still start at once."),
                _ => concat!("noobify has asked YouTube for a lot in the last few minutes, so for now songs not on ", crate::os::this_pc!(), " take a few seconds to start and music videos wait. That keeps YouTube from limiting you. Songs on ", crate::os::this_pc!(), " still play at once."),
            };
            self.say(words.to_owned(), None);
        }
    }

    /// Says once when a service starts limiting noobify, and once when it is back (see
    /// `limits`); and while YouTube limits it, wants stand-ins for what plays next.
    fn say_limits(&mut self) {
        for (service, held) in limits::news() {
            // (Only YouTube's is the listener's to know: the others' only mean a page or
            // a lookup comes a little later.)
            if service != "YouTube" {
                continue;
            }
            let words = if held { format!(concat!("{}. Songs on ", crate::os::this_pc!(), ", and stand-ins from elsewhere, still play."), limits::words(service, limits::YOUTUBE_MEDIA.minutes())) } else { format!("{}.", limits::back_words(service)) };
            self.say(words, None);
            // Back: a song stopped on YouTube's limit no longer says so (clicked again,
            // it comes from YouTube as usual).
            if !held && let Some(p) = &self.player {
                let mut s = p.state.locked();
                if s.failed && s.error.as_deref().is_some_and(|e| limits::is_limit_words(e, "YouTube") || e == youtube::NO_SOUND_COPY || e == youtube::ONLY_TAKES) {
                    (s.failed, s.error) = (false, None);
                }
            }
        }
        // What the player has to tell of the song playing (SoundCloud's closest take
        // standing in for one it has no copy of), said once.
        for words in youtube::notices() {
            self.say(words.to_owned(), None);
        }
        // (And of a music video YouTube said is gone for good, while the song that
        // would show it plays: one fetched ahead for the next song waits for it.)
        // (Looked at once a second at most, or as the song or the notes change: looking
        // reads the song's notes from disk. See `video::look_for_notices`.)
        static LOOKED: std::sync::Mutex<Option<(String, usize, Instant)>> = std::sync::Mutex::new(None);
        let waiting = video::notices_waiting();
        if waiting > 0 {
            let track = self.player.as_ref().and_then(|p| p.state.locked().current().cloned());
            let uri = track.as_ref().map(|t| t.uri.clone()).unwrap_or_default();
            let now = Instant::now();
            let mut looked = LOOKED.lock().unwrap();
            if video::look_for_notices(looked.as_ref(), &uri, waiting, now) {
                *looked = Some((uri, waiting, now));
                drop(looked);
                let showing = track.as_ref().and_then(|t| video::known_picture(t).map(|p| p.id).or_else(|| t.uri.strip_prefix("youtube:").map(str::to_owned)));
                for words in video::notices_for(showing.as_deref()) {
                    self.say(words, None);
                }
            }
        }
        // What the listener's "Try now" found, said once. (Its being back is said above.)
        static CHECKED: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
        if let Some(limits::Check::Found(found, at)) = limits::YOUTUBE_MEDIA.check()
            && found != limits::Probe::Back
            && std::mem::replace(&mut *CHECKED.lock().unwrap(), at) < at
            && let Some(words) = limits::YOUTUBE_MEDIA.check_words()
        {
            self.say(words, None);
            self.check_said = self.toast.as_ref().map(|(at, _)| *at);
        }
        static WANTED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        let mut wanted = WANTED.lock().unwrap();
        if (!youtube::refused() && crate::net::up()) || wanted.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return;
        }
        *wanted = Some(Instant::now());
        drop(wanted);
        if let Some(p) = &self.player {
            let (playing, next) = p.state.locked().wanted_stand_ins(40);
            standin::want(standin::Tier::Playing, &playing);
            standin::want(standin::Tier::Next, &next);
        }
    }

    /// Fetches lyrics for `track` unless they are already here or on their way.
    /// (`lyrics_lately` keeps an answer that wasn't kept from being asked again at once.)
    /// `on_video`: those timed to the song's music video, by its id (see
    /// `lyrics::fetch_on_video`), kept apart from the record's (see `lyric_key`).
    fn ask_lyrics(&mut self, ctx: &egui::Context, track: &Track, on_video: Option<String>) {
        let key = lyric_key(&track.uri, on_video.as_deref());
        if self.lyric_kept.iter().any(|(k, ..)| *k == key) || !self.lyric_asked.insert(key.clone()) {
            return;
        }
        let (tx, ctx, mut track, player) = (self.tx.clone(), ctx.clone(), track.clone(), self.player.clone().filter(|_| self.api.is_some()));
        crate::pool::spawn(move || {
            // Every song's words are kept on disk once found (a few KB each), so they
            // show at once whenever it plays again and nothing is asked twice. A song
            // with none is noted for a week, so an instrumental isn't asked each play.
            // Kept by the upload the song is heard from too: words timed to one are out
            // of step with another (a version switched, a stand-in replaced).
            let file_of = |track: &Track| match &on_video {
                Some(id) => lyrics_file(&format!("{} video:{id}", track.uri)),
                None => lyrics_key_file(track),
            };
            let file = file_of(&track);
            if let Some((when, lines, heard)) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<(u64, Vec<lyrics::Line>, Vec<(u32, String)>)>(&b).ok()) {
                if !lines.is_empty() || now_secs() < when + 7 * 86_400 {
                    art::used_now(&file);
                    let _ = tx.send(Msg::Lyrics(key, lines, heard, true));
                    ctx.request_repaint();
                    return;
                }
            }
            // The record's own length, which says whether its lyrics' times hold for
            // what is heard. A song from a radio or a cover comes without it, and the
            // one filled in while it plays is the upload's, not the record's: without
            // this, Spotify's timed lyrics were shown untimed.
            if let (Some(p), Ok(uri)) = (player.as_ref(), librespot_core::SpotifyUri::from_uri(&track.uri)) {
                if track.uri.starts_with("spotify:track:") {
                    let uris = [uri];
                    if let Ok(Some(ms)) = p.through(|session| async move { player::tracks_of(&session, &uris).await.first().map(|t| t.duration_ms) }) {
                        if ms > 0 {
                            track.duration_ms = ms;
                        }
                    }
                }
            }
            // Spotify's own words for one of its songs, read through the session.
            let spotify = |t: &Track| {
                let id = t.uri.strip_prefix("spotify:track:")?.to_owned();
                player.as_ref()?.through(|session| async move { shelf::lyrics(&session, &id).await }).ok()?
            };
            let found = match &on_video {
                Some(id) => lyrics::fetch_on_video(&track, &spotify, id),
                None => lyrics::fetch_heard(&track, &spotify),
            };
            trace(&format!("lyrics: {} lines from {}, {} words heard", found.lines.len(), found.source, found.heard.len()));
            // Kept once timed to the upload that plays (fetched before it was known, they
            // are fetched again). Not kept while YouTube refuses: its captions, which time
            // the words one by one, were not asked. Never kept when a question went
            // unanswered: "couldn't tell" isn't "no words" (asked again later).
            let keep = found.timed_to_upload && !found.unsure;
            if keep && !youtube::holding_extras() {
                // (Under the upload they were timed to, found while they were fetched:
                // the key worked out before it was known missed them on every replay.)
                let file = file_of(&track);
                if let Ok(json) = serde_json::to_vec(&(now_secs(), &found.lines, &found.heard)) {
                    let _ = std::fs::create_dir_all(config::dir().join("lyrics"));
                    let _ = config::save(&file, json);
                }
            }
            let _ = tx.send(Msg::Lyrics(key, found.lines, found.heard, keep));
            ctx.request_repaint();
        });
    }

    /// Asks Genius for the notes on `track`'s lines, once its words show (so they never
    /// hold the words up), in the background, unless already here or asked, or turned
    /// off (Settings → Lyric notes). Nothing comes back when they can't be had.
    pub(crate) fn want_notes(&mut self, ctx: &egui::Context, track: &Track) {
        if !genius::on() || self.demo || self.notes_asked == track.uri || self.lyric_notes.as_ref().is_some_and(|(uri, _)| *uri == track.uri) {
            return;
        }
        self.notes_asked = track.uri.clone();
        let (tx, ctx, track) = (self.tx.clone(), ctx.clone(), track.clone());
        jobs::later(jobs::Pri::Idle, move || {
            let (artist, title, _) = lyrics::wanted(&track);
            if let Ok(notes) = genius::notes(&artist, &title) {
                let _ = tx.send(Msg::Notes(track.uri.clone(), notes));
                ctx.request_repaint();
            }
        });
    }

    /// The name the listener goes by: the one they set (in the tour or Settings), else
    /// Spotify's when signed in to it, else their Windows account's.
    pub(crate) fn profile_name(&self) -> String {
        let set = config::load().profile_name;
        if !set.trim().is_empty() {
            return set.trim().to_owned();
        }
        if !self.no_spotify && !self.user.is_empty() {
            return self.user.clone();
        }
        let mut name: Vec<char> = config::user_name().unwrap_or_default().chars().collect();
        if let Some(c) = name.first_mut() {
            *c = c.to_uppercase().next().unwrap_or(*c);
        }
        if name.is_empty() { "You".to_owned() } else { name.into_iter().collect() }
    }

    /// Looks up, once, the record a playing upload is of, so it shows its album and
    /// its artist's page like any record does (see `Msg::Record`).
    fn want_record(&mut self, ctx: &egui::Context, track: &Track) {
        if self.record_of == track.uri || self.demo || !youtube::is_track(&track.uri) || youtube::is_record(&track.uri) || !track.album_id.is_empty() {
            return;
        }
        self.record_of = track.uri.clone();
        let (tx, ctx, track) = (self.tx.clone(), ctx.clone(), track.clone());
        jobs::later(jobs::Pri::Idle, move || {
            // The record has to credit the artist named and carry the title. When the
            // artist is only the channel's name, it also has to be as long as the
            // upload, give or take a few seconds: a video with an intro is left be.
            let (artist, title, sure) = lyrics::wanted(&track);
            let fits = |r: &Track| sure || (track.duration_ms > 0 && r.duration_ms.abs_diff(track.duration_ms) <= 6_000);
            if let Some(record) = catalog::find(&artist, &title).filter(|r| !r.album_id.is_empty() && fits(r)) {
                let _ = tx.send(Msg::Record(track.uri.clone(), record));
                ctx.request_repaint();
            }
        });
    }

    /// Chapters of the track that is playing; empty for anything without them.
    fn chapters_for(&mut self, ctx: &egui::Context, track: &Track) -> Vec<(u32, String)> {
        if let Some((uri, list)) = &self.chapters {
            if *uri == track.uri {
                return list.clone();
            }
        }
        self.chapters = Some((track.uri.clone(), Vec::new()));
        // (Not in screenshots: a single song with chapters would look odd.)
        if self.demo && track.duration_ms > 0 && !showcase() {
            let list = (0..5).map(|i| (track.duration_ms / 5 * i, format!("Demo chapter {}", i + 1))).collect();
            self.chapters = Some((track.uri.clone(), list));
        } else if youtube::is_video(&track.uri) || youtube::is_sound(&track.uri) {
            let (tx, ctx, uri) = (self.tx.clone(), ctx.clone(), track.uri.clone());
            crate::pool::spawn(move || {
                let list = youtube::chapters(uri.trim_start_matches("youtube:"));
                let _ = tx.send(Msg::Chapters(uri, list));
                ctx.request_repaint();
            });
        }
        Vec::new()
    }

    /// Whether the record's words for the song `uri` have no times (or there are
    /// none): only a video's captions could time them then. Remembered for the session
    /// once seen (see `lyrics::untimed`).
    fn record_words_untimed(&mut self, uri: &str) -> bool {
        let shown = self.lyrics.as_ref().filter(|(k, _)| k == uri).and_then(|(_, lines)| lines.as_ref());
        let here = shown.or_else(|| self.lyric_kept.iter().find(|(k, ..)| k == uri).map(|(_, lines, _)| lines));
        lyrics::untimed(&mut self.lyric_untimed, uri, here.map(Vec::as_slice))
    }

    /// The official music video to show for `track`: its own picture when the song is
    /// that video, or the video found for a song that plays from the record (see
    /// `video::picture_for`). Asked the first time (the answer arrives a moment later,
    /// or some seconds later for a record), so this is `None` until it is known. An
    /// answer that couldn't tell (YouTube wouldn't say, say) is asked again a few
    /// times, further apart each time (see `video::Retries`); never while YouTube
    /// refuses this computer, as asking keeps the refusal going.
    fn has_video(&mut self, ctx: &egui::Context, track: &Track) -> Option<video::Picture> {
        // (A demo's `--video <id> --demo-mv`: that upload is its own music video, nothing
        // asked, for a look at the layout.)
        if self.demo
            && crate::args::all().any(|a| a == "--demo-mv")
            && let Some(id) = track.uri.strip_prefix("youtube:")
        {
            return Some(video::Picture::own(id));
        }
        // Synchronously hydrate any picture already noted on disk on the very first frame
        // (pure local read: zero network, zero `banked_within` wait) so MV audio never
        // runs a raw video clock against record lyrics while async lookup runs. If the
        // note is `due_again`, keep showing the existing picture while re-checking.
        if self.video_kind.try_hydrate(&track.uri)
            && let Some(picture) = video::known_picture(track)
        {
            if video::known_picture_due(track) {
                self.video_kind.keep_while_asking(&track.uri, picture);
            } else {
                self.video_kind.set(&track.uri, Some(picture.clone()));
                return Some(picture).filter(|p| !video::gone(&p.id));
            }
        }
        let checks = || youtube::checks_left_for(youtube::Spend::Playing(&track.uri)) > 0;
        let start = || {
            let (tx, ctx, track) = (self.tx.clone(), ctx.clone(), track.clone());
            crate::pool::spawn(move || {
                let _ = tx.send(Msg::VideoKind(track.uri.clone(), video::picture_for(&track, youtube::Spend::Playing(&track.uri))));
                ctx.request_repaint();
            });
        };
        let (picture, again) = self.video_kind.want(&track.uri, Instant::now(), youtube::holding_extras(), checks, start);
        if let Some(after) = again {
            ctx.request_repaint_after(after);
        }
        // A video YouTube said is gone for this computer isn't shown: the song plays on
        // as one with no video (see `video::note_gone`).
        picture.filter(|p| !video::gone(&p.id))
    }

    /// Notes that `track` is playing, in the history the Recent tab shows, with the
    /// list it plays from (for Home's Jump back in). A song played again moves to the
    /// top instead of being listed twice.
    fn note_played(&mut self, track: &Track) {
        if self.heard_uri == track.uri || self.demo {
            return;
        }
        self.heard_uri = track.uri.clone();
        // What a party plays is everyone's pick, not a list this listener started: its
        // songs count one by one.
        let party = along::following().is_some() || along::started();
        let from = played_from(track, party);
        let (at, heard) = (now_secs(), jump::Heard { track: Track { from: None, ..track.clone() }, from });
        // (And the library's Recently played, by the same list.)
        arrange::note_play(heard.from.as_ref(), at);
        self.change_history(move |history| {
            history.retain(|(_, t)| t.uri != heard.uri);
            history.insert(0, (at, heard.clone()));
            // A month of listening, or 600 songs, whichever is less.
            let oldest = at.saturating_sub(30 * 86_400);
            history.retain(|(at, _)| *at >= oldest);
            history.truncate(600);
        });
    }

    /// Changes the history the Recent tab shows: on screen now, and in its file off the
    /// screen's thread. The file is changed by the same steps, not written over with
    /// the copy on screen, which is empty if the file couldn't be read at the start.
    fn change_history(&mut self, change: impl Fn(&mut Vec<(u64, jump::Heard)>) + Send + 'static) {
        change(&mut self.history);
        crate::pool::spawn(move || HISTORY.edit(change));
    }

    /// Takes these songs out of Recent (by uri), with Undo.
    fn forget_played(&mut self, uris: &std::collections::HashSet<String>, what: String) {
        let gone: Vec<_> = self.history.iter().filter(|(_, t)| uris.contains(&t.uri)).cloned().collect();
        if gone.is_empty() {
            return;
        }
        let uris = uris.clone();
        self.change_history(move |history| history.retain(|(_, t)| !uris.contains(&t.uri)));
        self.say(what, Some(Undo::Recent(gone)));
    }

    /// Fetches the sharpest cover of `track` and turns it into the window backdrop,
    /// unless that is already under way.
    fn want_art(&mut self, ctx: &egui::Context, track: &Track) {
        if self.art_for == track.uri {
            return;
        }
        self.art_for = track.uri.clone();
        vibe::song(track);
        // Largest first. Not every video has the 720p still, and Spotify's covers
        // come in three sizes that differ only by a prefix.
        let mut urls = Vec::new();
        let video = track.uri.strip_prefix("youtube:");
        if let Some(id) = video {
            // Not every video has every size; these run from 720 lines down to 360.
            for size in ["hq720", "maxresdefault", "sddefault", "hqdefault"] {
                urls.push(format!("https://i.ytimg.com/vi/{id}/{size}.jpg"));
            }
        }
        for url in [&track.art_big, &track.art].into_iter().flatten() {
            for small in ["ab67616d00001e02", "ab67616d00004851"] {
                if url.contains(small) {
                    urls.push(url.replace(small, "ab67616d0000b273"));
                }
            }
            urls.push(url.clone());
        }
        let (tx, ctx, uri, wide) = (self.tx.clone(), ctx.clone(), track.uri.clone(), video.is_some());
        // A song that came without a cover (one a friend's Join handed over carries only
        // its name) has it looked up by artist and title.
        let lookup = urls.is_empty().then(|| (track.artists.clone(), track.name.clone()));
        crate::pool::spawn(move || {
            if let Some((artist, name)) = lookup {
                if let Some(found) = crate::catalog::find(&artist, &name) {
                    urls.extend([found.art_big, found.art].into_iter().flatten());
                }
            }
            for url in urls {
                // (A file of the listener's own has its cover on this PC.)
                let bytes = if url.starts_with("file://") { crate::art::picture(&url).ok().map(|b| b.to_vec()) } else { crate::http::get(&url).call().ok().and_then(|mut r| r.body_mut().read_to_vec().ok()) };
                let Some(bytes) = bytes.filter(|b| is_cover(&url, b.len())) else { continue };
                if let Some((image, cover, accents)) = theme::art_backdrop(&bytes, wide) {
                    vibe::cover(&uri, cover);
                    let _ = tx.send(Msg::Backdrop(uri, url, image, accents));
                    ctx.request_repaint();
                    return;
                }
            }
            // None to be had: the last song's picture is not left standing in for it.
            let _ = tx.send(Msg::NoBackdrop(uri));
            ctx.request_repaint();
        });
    }

    /// No song's cover behind the window any more, nor its accents.
    fn drop_cover(&mut self, ctx: &egui::Context) {
        theme::song_accents(ctx, None);
        theme::note_cover(None);
        overlay::note_cover(None);
        self.cover_fade.show(None);
        self.big_art = None;
    }

    /// Starts working out the tempo, key and samples of `track`, unless already asked.
    fn want_facts(&mut self, ctx: &egui::Context, track: &Track) {
        if self.facts.as_ref().is_some_and(|(uri, _)| *uri == track.uri) {
            return;
        }
        self.facts = Some((track.uri.clone(), Facts::default()));
        // Mixes and albums in one video are not one song; the demo has no real songs.
        if self.demo || track.duration_ms > 15 * 60 * 1000 {
            self.facts = Some((track.uri.clone(), Facts { tempo: Some(None), samples: Some(Default::default()) }));
            // (`--demo-facts`: made-up ones, for a look at where they go.)
            if self.demo && crate::args::all().any(|a| a == "--demo-facts") {
                let link = |title: &str, by: &str| (title.to_owned(), by.to_owned());
                let uses = vec![link("Harbour Lights", "Sundial Choir"), link("Velvet Static", "Neon Pines")];
                let used_by = vec![link("Paper Moons", "The Wireframes"), link("Northbound", "Sundial Choir"), link("Afterglow Drive", "Neon Pines"), link("Soft Machines", "The Wireframes")];
                self.facts = Some((track.uri.clone(), Facts { tempo: Some(Some((124.0, "A minor".into()))), samples: Some((uses, used_by)) }));
            }
            return;
        }
        for job in 0..2 {
            let (tx, ctx, track) = (self.tx.clone(), ctx.clone(), track.clone());
            crate::pool::spawn(move || {
                let msg = if job == 0 {
                    let found = details::tempo_and_key(&track);
                    if let Some((bpm, _)) = &found {
                        // The map takes a moment longer: the tempo is told first.
                        let (ctx, track, bpm) = (ctx.clone(), track.clone(), *bpm);
                        crate::pool::spawn(move || {
                            if let Some(map) = details::song_map(&track, bpm) {
                                vibe::map(&track.uri, map);
                                ctx.request_repaint();
                            }
                        });
                    }
                    Msg::Tempo(track.uri.clone(), found)
                } else {
                    let (uses, used_by) = details::samples(&track);
                    Msg::Samples(track.uri.clone(), uses, used_by)
                };
                let _ = tx.send(msg);
                ctx.request_repaint();
            });
        }
    }

    /// Starts looking for songs like `track`, unless that is already what is held.
    fn want_suggestions(&mut self, ctx: &egui::Context, track: &Track) {
        if self.suggested.as_ref().is_some_and(|(uri, _)| *uri == track.uri) {
            return;
        }
        self.find_suggestions(ctx, track, false);
    }

    /// Looks for songs like `track` for For You. `anew`: a different batch was asked
    /// for, so what is kept is not it; asked for again and again, each waits its turn
    /// (see `steady`).
    pub(crate) fn find_suggestions(&mut self, ctx: &egui::Context, track: &Track, anew: bool) {
        self.suggested = Some((track.uri.clone(), None));
        let Some(player) = self.player.clone() else { return };
        let (tx, ctx, track, demo) = (self.tx.clone(), ctx.clone(), track.clone(), self.demo);
        let heard: Vec<Track> = self.history.iter().map(|(_, t)| t.track.clone()).chain(self.recent.iter().cloned()).collect();
        let wait = if anew && !demo {
            let (wait, slower) = steady::wait(steady::Flow::Refresh);
            if let Some(words) = slower {
                self.say(words.to_owned(), None);
            }
            wait
        } else {
            Duration::ZERO
        };
        // Made ready while nothing else is going on; at once if For You is on screen.
        let shown = self.queue_shown() && self.queue_tab == 1;
        let find = move || {
            std::thread::sleep(wait);
            let key = format!("for-you {}", track.uri);
            let found = if demo {
                player.state.locked().queue.iter().rev().take(8).filter(|t| t.uri != track.uri).cloned().collect()
            } else if youtube::refused() {
                // Not while YouTube refuses this computer: asking keeps the refusal going.
                Vec::new()
            } else if anew {
                youtube::kept_anew(&key, Vec::is_empty, || discover(&track, &player, &heard))
            } else {
                // Kept for a few days: a song played again doesn't ask again.
                youtube::kept(&key, 72, Vec::is_empty, || discover(&track, &player, &heard))
            };
            let _ = tx.send(Msg::Suggested(track.uri, found));
            ctx.request_repaint();
        };
        if shown || anew {
            crate::pool::spawn(find);
        } else {
            jobs::later(jobs::Pri::Idle, find);
        }
    }

    fn is_liked(&self, uri: &str) -> bool {
        self.yt_saved.iter().any(|t| t.uri == uri) || (self.liked.get(uri).copied().unwrap_or(false) && !self.unliked.contains(uri))
    }

    /// The list the page on screen is, when playing from it is starting that list
    /// (see `jump`): an album, a playlist, the liked songs, a radio, an artist's page,
    /// a YouTube playlist. Not search results, a single video and what is like it, or
    /// the Dig's crates, whose songs each count as themselves.
    fn page_source(&self) -> Option<jump::Source> {
        let (kind, card) = source_of(self.nav.as_ref()?, &self.page)?;
        Some(jump::Source::clean(kind, card))
    }

    /// The play button on a cover. A video plays alone (songs like it follow, as a
    /// radio would pick them); anything else is fetched and played from its first song.
    fn play_card(&mut self, ctx: &egui::Context, kind: Kind, c: Card) {
        if kind == Kind::YtVideo && youtube::is_record(&c.id) {
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            crate::pool::spawn(move || {
                let _ = tx.send(match if discogs::is_found(&c.id) { discogs::song(&c.id) } else { catalog::song(&c.id) } {
                    Some(song) => Msg::PlayAll(vec![song]),
                    None => Msg::Toast(format!("Could not find {}", c.name)),
                });
                ctx.request_repaint();
            });
            return;
        }
        if kind == Kind::YtVideo {
            // The card's link says which song it is, on YouTube or on SoundCloud.
            let video = c.id.split("v=").nth(1).filter(|id| id.len() == 11).map(|id| (format!("youtube:{id}"), "YouTube"));
            let sound = c.id.split("soundcloud.com/tracks/").nth(1).filter(|id| !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit())).map(|id| (format!("soundcloud:{id}"), "SoundCloud"));
            if let (Some(pl), Some((uri, from))) = (&self.player, video.or(sound)) {
                let artists = c.sub.rsplit(" · ").next().unwrap_or_default().to_owned();
                pl.play_tracks(vec![Track { uri, name: c.name.clone(), artists, album: from.into(), art: c.art.clone(), art_big: c.art.clone(), ..Default::default() }], 0);
            }
            return;
        }
        let session_player = self.player.clone();
        let (tx, ctx, api) = (self.tx.clone(), ctx.clone(), self.api.clone());
        // Started whole, it is the list it is (see `jump`); a crate's songs are each
        // their own, as they are played from its page.
        let from = (!c.id.starts_with("crate:")).then(|| jump::Source::clean(kind, c.clone()));
        crate::pool::spawn(move || {
            let found = card_songs(kind, &c, session_player.as_ref(), api.as_ref());
            let _ = tx.send(play_card_msg(&c, found, from));
            ctx.request_repaint();
        });
    }

    /// Puts every song of what a card stands for (an album, a playlist, a crate) in
    /// the queue without opening it: at its end, or right after the song playing
    /// (`next`). Its songs are fetched as its play button fetches them.
    fn queue_card(&mut self, ctx: &egui::Context, kind: Kind, c: Card, next: bool) {
        let session_player = self.player.clone();
        let (tx, ctx, api) = (self.tx.clone(), ctx.clone(), self.api.clone());
        crate::pool::spawn(move || {
            let found = card_songs(kind, &c, session_player.as_ref(), api.as_ref());
            let _ = tx.send(queue_card_msg(&c, found, next));
            ctx.request_repaint();
        });
    }

    /// Queues all of `tracks`, the songs of `name` (see `queue_card`; a page's own
    /// are at hand), and says so as a song queued is said (see `views::queued_words`).
    fn queue_songs(&mut self, tracks: Vec<Track>, next: bool, name: &str) {
        let Some(pl) = &self.player else { return };
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !t.unloaded()).collect();
        if tracks.is_empty() {
            self.toast = Some((Instant::now(), format!("Nothing to queue in {name}")));
            return;
        }
        if let Some(how) = views::queued_words(next, along::capability().plays_next(), along::room_to_add()) {
            self.toast = Some((Instant::now(), queued_all_words(how, name, tracks.len())));
        }
        if next { pl.enqueue_all_next(tracks) } else { pl.enqueue_all(tracks) }
    }

    /// Saves a song as a file. The audio starts downloading at once; meanwhile the
    /// system's Save window asks for the file's name and place (starting in the folder
    /// used last), and closing that window calls the whole thing off. Once saved, the
    /// file is shown in its folder.
    fn export(&mut self, ctx: &egui::Context, track: Track, kind: u8) {
        let what = ["MP3", "WAV", "the original audio"][kind.min(2) as usize];
        self.toast = Some((Instant::now(), format!("Getting {} · choose where to save it", track.name)));
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let say = |text: String| {
                let _ = tx.send(Msg::Toast(text));
                ctx.request_repaint();
            };
            youtube::fetch_for_saving(&track);
            let start = youtube::exports();
            let name = youtube::export_name(&track);
            let picked = {
                // The original keeps whichever ending its audio has, so none is offered.
                let window = rfd::FileDialog::new().set_title(format!("Save \"{}\" as {what}", track.name)).set_directory(start.ancestors().find(|d| d.exists()).unwrap_or(std::path::Path::new(".")));
                match kind {
                    0 => window.set_file_name(format!("{name}.mp3")).add_filter("MP3", &["mp3"]),
                    1 => window.set_file_name(format!("{name}.wav")).add_filter("WAV", &["wav"]),
                    _ => window.set_file_name(&name),
                }
                .save_file()
            };
            let Some(picked) = picked else { return say(format!("Download of {} cancelled", track.name)) };
            let folder = picked.parent().map(|d| d.to_path_buf()).unwrap_or(start);
            // The ending is the kind's own, whatever was typed after the name.
            let typed = picked.file_name().and_then(|n| n.to_str()).unwrap_or(&name);
            let named = without_ending(typed).to_owned();
            config::update(|c| c.seed_exports(&folder));
            say(format!("Saving {} as {what}…", track.name));
            say(match youtube::export(&track, kind, &folder, Some(&named)) {
                Ok(file) => {
                    let _ = procs::reveal(&file);
                    format!("Saved {} to {}", file.file_name().and_then(|n| n.to_str()).unwrap_or_default(), folder.display())
                }
                Err(e) => e,
            });
        });
    }

    /// Picks a destination parent folder off the UI thread and exports the playlist into
    /// `<ChosenDir>/<Sanitized Playlist Name>/` (or `<ChosenDir>` directly if the user
    /// re-picked the playlist folder itself) with live progress, cancellation, and
    /// completion notice.
    fn start_export_folder(&mut self, ctx: &egui::Context, playlist_key: String, title: String, tracks: Vec<Track>, format: export::Format) {
        if self.export_picking || self.export_job.is_some() {
            self.toast = Some((Instant::now(), "A playlist export is already in progress. Finish or cancel it first.".into()));
            return;
        }
        self.export_picking = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let start = export::default_export_dir();
            let dialog = || {
                rfd::FileDialog::new()
                    .set_title(format!("Choose where to export \"{title}\""))
                    .set_directory(start.ancestors().find(|d| d.exists()).unwrap_or(std::path::Path::new(".")))
                    .pick_folder()
            };
            // (A test run opens no dialog: the folder is the one its test said.)
            #[cfg(feature = "e2e")]
            let picked = crate::e2e::picks_folder().unwrap_or_else(dialog);
            #[cfg(not(feature = "e2e"))]
            let picked = dialog();
            let Some(chosen) = picked else {
                let _ = tx.send(Msg::ExportPickCancelled(format!("Export of \"{title}\" cancelled")));
                ctx.request_repaint();
                return;
            };
            let target_dir = export::resolve_target_dir(&chosen, &title);
            let remembered = export::remember_parent_dir(&chosen, &target_dir);
            config::update(|c| c.export_dir = Some(remembered.display().to_string()));
            let pending = export::PendingExport {
                playlist_key,
                playlist_name: title.clone(),
                target_dir,
                format,
            };
            export::save_pending(&pending);
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let progress = Arc::new(std::sync::Mutex::new(export::Progress {
                current: 0,
                total: tracks.len(),
                track_label: String::new(),
                status: "Starting export\u{2026}".to_owned(),
                exported: 0,
                skipped: 0,
                failed: 0,
            }));
            let _ = tx.send(Msg::ExportStarted {
                title: title.clone(),
                pending,
                cancel: cancel.clone(),
                progress: progress.clone(),
            });
            ctx.request_repaint();
            let progress_cb = progress.clone();
            let wake = ctx.clone();
            let summary = export::export_playlist(&title, &tracks, &chosen, format, cancel, move |p| {
                if let Ok(mut guard) = progress_cb.lock() {
                    *guard = p;
                }
                wake.request_repaint();
            });
            let _ = tx.send(Msg::ExportDone(summary, tracks));
            ctx.request_repaint();
        });
    }

    /// Resumes an unfinished playlist folder export directly into `target_dir` without
    /// opening the OS folder picker or re-running `resolve_target_dir` (so even a renamed
    /// playlist resumes in-place without nesting).
    fn start_export_folder_direct(&mut self, ctx: &egui::Context, playlist_key: String, title: String, tracks: Vec<Track>, target_dir: std::path::PathBuf, format: export::Format) {
        if self.export_picking || self.export_job.is_some() {
            self.toast = Some((Instant::now(), "A playlist export is already in progress. Finish or cancel it first.".into()));
            return;
        }
        let pending = export::PendingExport {
            playlist_key,
            playlist_name: title.clone(),
            target_dir: target_dir.clone(),
            format,
        };
        export::save_pending(&pending);
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let progress = Arc::new(std::sync::Mutex::new(export::Progress {
            current: 0,
            total: tracks.len(),
            track_label: String::new(),
            status: "Resuming export\u{2026}".to_owned(),
            exported: 0,
            skipped: 0,
            failed: 0,
        }));
        self.pending_export = Some(pending);
        self.pending_export_seen = None;
        self.pending_export_checking = None;
        self.export_job = Some(ExportJob {
            title: title.clone(),
            cancel: cancel.clone(),
            progress: progress.clone(),
        });
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let progress_cb = progress.clone();
            let wake = ctx.clone();
            let summary = export::export_playlist_to_dir(&title, &tracks, &target_dir, format, cancel, move |p| {
                if let Ok(mut guard) = progress_cb.lock() {
                    *guard = p;
                }
                wake.request_repaint();
            });
            let _ = tx.send(Msg::ExportDone(summary, tracks));
            ctx.request_repaint();
        });
    }

    /// Opens the album a YouTube or SoundCloud upload belongs to, looked up in the
    /// catalogue by its artist and title.
    fn find_album(&mut self, ctx: &egui::Context, track: Track) {
        let (tx, ctx, visit) = (self.tx.clone(), ctx.clone(), self.visit);
        crate::pool::spawn(move || {
            let (artist, title, _) = lyrics::wanted(&track);
            let mut found = catalog::find(&artist, &title).or_else(|| catalog::find(&title, &artist)).filter(|t| !t.album_id.is_empty());
            // Found on a one-song release: the song on its album, when the catalogue has it
            // (named as the title says, if it says).
            if let Some(t) = found.as_ref().filter(|t| catalog::is_single_of(&t.album, &t.name)) {
                let from = catalog::said_from(&title).or_else(|| catalog::said_from(&t.album)).unwrap_or_default();
                let query = format!("{} {}", t.artists, lyrics::unbracketed(&t.name).trim());
                if let Some(on) = catalog::on_its_album(&t.name, &t.artists, &from, &catalog::songs_found(&query)) {
                    found = Some(on);
                }
            }
            let _ = tx.send(find_album_msg(&track, found, visit));
            ctx.request_repaint();
        });
    }

    /// Changes a playlist. All of it is kept here (see `library`): nothing is asked
    /// of Spotify, whose own playlists stay as they are.
    fn edit(&mut self, ctx: &egui::Context, edit: Edit) {
        let mut undo = None;
        // The playlists themselves change (one made, renamed or gone), not only what
        // one holds: Home shows them, so its copy kept ready is let go of below.
        let lists_change = matches!(edit, Edit::Create(..) | Edit::Keep(_) | Edit::Rename(..) | Edit::Delete(_));
        let mut leave = false;
        // A page saved whole: the playlist it became, opened in its place below.
        let mut kept = None;
        let done = match edit {
            Edit::Create(name, with, mix) => {
                make_playlist(&name, with, mix);
                format!("Created \"{name}\"")
            }
            Edit::Keep(Kept { name, songs, mix, art, source }) => {
                // (Saved already, by a second click before the page changed: once.)
                if let Some(id) = library::kept_as(&source) {
                    kept = Some(id);
                    format!("\"{name}\" is in your library")
                } else {
                    let cover = cover_to_keep(art.as_deref(), &songs);
                    let card = make_playlist(&name, songs, mix);
                    library::keep_from(&source, &card.id);
                    let said = format!("Created \"{name}\"");
                    // Its cover is kept as the page had it, as a copy of the playlist's
                    // own (read off this thread; the playlist is there meanwhile).
                    if let Some(cover) = cover {
                        let (tx, wake, id, said) = (self.tx.clone(), ctx.clone(), card.id.clone(), said.clone());
                        crate::pool::spawn(move || {
                            let done = art::picture(&cover).and_then(|bytes| decode::cover(&bytes).map_err(decode::said)).and_then(|picture| library::set_cover_picture(&id, &picture));
                            // Only a cover that was kept is shown (and said, as the
                            // playlist was): one that couldn't be read changes nothing
                            // on screen, so nothing is said over what is there by now.
                            match done {
                                Ok(_) => {
                                    let _ = tx.send(Msg::Covered(id, Ok(said)));
                                    wake.request_repaint();
                                }
                                Err(why) => trace(&format!("kept playlist's cover: {why}")),
                            }
                        });
                    }
                    kept = Some(card.id);
                    said
                }
            }
            Edit::Add(list, songs) => {
                // (A playlist downloaded: what is added to it comes in too.)
                if kept_page(&format!("playlist-{}", list.id)) {
                    fetch_missing(&songs, jobs::Pri::Idle);
                }
                let gained = library::add(&list.id, songs);
                // Its page, open, shows them at once (the copy loading behind it too).
                show_added(&mut self.page, &list.id, &gained);
                if let Some(fresh) = self.fresh.as_mut() {
                    show_added(fresh, &list.id, &gained);
                }
                // (As many as it gained: ones it held already aren't said to be added.)
                added_said(gained.len(), &list.name)
            }
            Edit::Remove(id, t) => {
                self.page.tracks.retain(|x| x.uri != t.uri);
                if let Some(fresh) = self.fresh.as_mut() {
                    fresh.tracks.retain(|x| x.uri != t.uri);
                }
                let added_here = library::remove(&id, &t.uri);
                let said = format!("Removed \"{}\"", t.name);
                undo = Some(Undo::Song(id, t, added_here));
                said
            }
            Edit::Order(id, order, name) => {
                let before: Vec<String> = youtube::extras(&id).iter().map(|t| t.uri.clone()).collect();
                if !library::reorder(&id, &order) {
                    return;
                }
                // Its page, open, lists them so at once (the copy loading behind it too).
                for page in std::iter::once(&mut self.page).chain(self.fresh.as_mut()) {
                    if page.playlist_id.as_deref() == Some(id.as_str()) {
                        library::put_in_order(&mut page.tracks, &order);
                    }
                }
                undo = Some(Undo::Order(id, before));
                format!("Moved \"{name}\"")
            }
            Edit::Cover(id, pick) => {
                let (tx, wake) = (self.tx.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    let path = if pick {
                        let Some(path) = rfd::FileDialog::new().set_title("Pick a picture for the playlist's cover").add_filter("Pictures", &["jpg", "jpeg", "png", "gif", "webp"]).pick_file() else { return };
                        Some(path)
                    } else {
                        None
                    };
                    let said = library::set_cover(&id, path.as_deref()).map(|_| if pick { "Cover changed".to_owned() } else { "Cover put back".to_owned() });
                    let _ = tx.send(Msg::Covered(id, said));
                    wake.request_repaint();
                });
                return;
            }
            Edit::SongCover(id, t) => {
                let (tx, wake) = (self.tx.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    let said = t
                        .art_big
                        .as_deref()
                        .or(t.art.as_deref())
                        .ok_or_else(|| "That song has no cover".to_owned())
                        .and_then(art::picture)
                        .and_then(|bytes| decode::cover(&bytes).map_err(|_| "That song's cover couldn't be read".to_owned()))
                        .and_then(|picture| library::set_cover_picture(&id, &picture))
                        .map(|_| format!("Cover changed to that of \"{}\"", t.name));
                    let _ = tx.send(Msg::Covered(id, said));
                    wake.request_repaint();
                });
                return;
            }
            Edit::Rename(id, name) => {
                // (Renamed from the library, it needn't be the page open.)
                if self.page.playlist_id.as_deref() == Some(id.as_str()) {
                    self.page.title = name.clone();
                    if let Some(Nav::Playlist(c)) = &mut self.nav {
                        c.name = name.clone();
                    }
                }
                // (The copy loading behind the page was asked for under the old name.)
                if let Some(fresh) = self.fresh.as_mut().filter(|f| f.playlist_id.as_deref() == Some(id.as_str())) {
                    fresh.title = name.clone();
                }
                library::rename(&id, &name);
                format!("Renamed to \"{name}\"")
            }
            Edit::Delete(id) => {
                // (Its page is left only once it is gone: Home, opened before, was made
                // with the playlist still there, and showed its tile.)
                leave = self.page.playlist_id.as_deref() == Some(id.as_str());
                if library::is_own(&id) {
                    if let Some(card) = self.playlists.iter().find(|c| c.id == id).cloned() {
                        undo = Some(Undo::List(card, youtube::extras(&id)));
                    }
                    library::delete(&id);
                    // Nor is it gone back or forward to.
                    for way in [&mut self.back, &mut self.forward] {
                        way.retain(|been| !matches!(&been.nav, Nav::Playlist(c) if c.id == id));
                    }
                    "Playlist deleted".to_owned()
                } else {
                    // One of Spotify's: it leaves noobify and stays on Spotify.
                    // (Its page, open, is left there.)
                    if let Some(card) = self.playlists.iter().find(|c| c.id == id).cloned() {
                        self.hide_from_library(ctx, &card);
                    } else if leave {
                        self.go(ctx, Nav::Home);
                    }
                    return;
                }
            }
        };
        self.playlists = library::playlists(&self.spotify_lists);
        if lists_change {
            self.lists_changed();
        }
        if leave {
            self.go(ctx, Nav::Home);
        }
        // The page saved is now a playlist of the library's: that is what is open,
        // to add to, take from and rename, in place of the copy it was read from
        // (which stays a step back).
        if let Some(card) = kept.and_then(|id| self.playlists.iter().find(|c| c.id == id).cloned()) {
            self.open(ctx, Nav::Playlist(card));
        }
        self.say(done, undo);
    }

    /// The library's playlists are no longer those Home was made with (one made,
    /// renamed, deleted, hidden or put back): its copy kept ready is let go of, so it
    /// is made again when next opened, and Home on screen shows them as they are now.
    fn lists_changed(&mut self) {
        for id in forget_ready(&mut self.ready, &mut self.ahead, "home") {
            self.hurry.remove(&id);
        }
        if matches!(self.nav, Some(Nav::Home)) {
            let hidden = hidden_ids();
            lists_as_now(&mut self.page, &self.playlists, &hidden);
            if let Some(fresh) = self.fresh.as_mut() {
                lists_as_now(fresh, &self.playlists, &hidden);
            }
        }
    }

    /// Shows a message for a few seconds, with what it can take back.
    fn say(&mut self, text: String, undo: Option<Undo>) {
        let now = Instant::now();
        // (What the window says, for the e2e tests to see it reach the screen.)
        #[cfg(feature = "e2e")]
        e2e::shown("toast", &text);
        self.toast = Some((now, text));
        self.undo = undo.map(|u| (now, u));
    }

    /// Shows `text`, what went wrong, with "Report" beside it: the feedback form, as a
    /// bug report carrying `error` in its technical details (shown before it's sent).
    fn say_failure(&mut self, text: String, error: &str) {
        feedback::note(error);
        let now = Instant::now();
        self.toast = Some((now, text));
        self.toast_report = Some((now, error.to_owned()));
    }

    /// Opens the feedback form: from Settings (`error` None), or from an error's
    /// "Report", as a bug report about it.
    pub(crate) fn open_feedback(&mut self, error: Option<&str>) {
        if let Some(error) = error {
            feedback::note(error);
        }
        self.feedback = Some(feedback::Draft::new(error));
    }

    /// Takes back the removal the message on screen is about.
    fn undo(&mut self, ctx: &egui::Context) {
        let Some((_, undo)) = self.undo.take() else { return };
        let lists_change = matches!(undo, Undo::List(..) | Undo::Hidden(_));
        match undo {
            Undo::Song(id, t, true) => drop(library::add(&id, vec![t])),
            Undo::Song(id, t, false) => library::undrop(&id, &t.uri),
            Undo::List(card, songs) => library::restore(&card, songs),
            Undo::Order(id, before) => drop(library::reorder(&id, &before)),
            Undo::Hidden(id) => self.unhide(ctx, Some(&id)),
            Undo::Liked(t) => self.set_liked(t, true),
            Undo::Recent(songs) => {
                // One entry a song: one played again since it was taken out keeps that
                // newer play.
                self.change_history(move |history| {
                    let here: std::collections::HashSet<String> = history.iter().map(|(_, t)| t.uri.clone()).collect();
                    history.extend(songs.iter().filter(|(_, t)| !here.contains(&t.uri)).cloned());
                    history.sort_by(|a, b| b.0.cmp(&a.0));
                });
            }
            Undo::Queue(songs) => {
                if let Some(player) = &self.player {
                    player.put_back(songs);
                }
            }
        }
        self.playlists = library::playlists(&self.spotify_lists);
        // (A playlist put back is on Home again.)
        if lists_change {
            self.lists_changed();
        }
        self.toast = None;
        // The page shows what is there again (Home, a playlist put back).
        if let Some(nav) = self.nav.clone().filter(|nav| matches!(nav, Nav::Liked | Nav::Playlist(_)) || (lists_change && matches!(nav, Nav::Home))) {
            self.go(ctx, nav);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        // Songs liked, or no longer, on the linked phone.
        for t in companion_live::take_likes() {
            let on = !self.is_liked(&t.uri);
            self.set_liked(t, on);
        }
        companion_live::liked_there(|| self.liked.iter().filter(|(uri, on)| **on && !self.unliked.contains(*uri)).map(|(uri, _)| uri.clone()).collect());
        // The volume can be set from outside (remote.rs): the slider follows the player.
        if let Some(v) = self.player.as_ref().map(|p| p.volume()).filter(|v| (v - self.volume).abs() > 0.0005) {
            self.volume = v;
            self.muted = None;
        }
        // For measuring noobify while it plays: `--play-page` plays the page opened
        // first, once its songs are in (and with `--now`, then shows Now Playing).
        static PLAYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !self.loading && !self.page.tracks.is_empty() && crate::args::all().any(|a| a == "--play-page") && !PLAYED.swap(true, Ordering::Relaxed) {
            if let Some(player) = &self.player {
                trace(&format!("play-page {}", self.page.tracks[0].name));
                // (As Play on the page would: from the list the page is, if it is one.)
                let mut songs = self.page.tracks.clone();
                jump::tag(&mut songs, self.page_source());
                player.play_tracks(songs, 0);
            }
            if crate::args::all().any(|a| a == "--now") {
                self.open(ctx, Nav::NowPlaying);
            }
        }
        // For testing local files without Explorer: `--drop <files…> [--into <list>]`
        // drops them in as if let go over that list ("liked" or a playlist, by
        // name or id; else over the page open), then opens where they went. (With
        // `--drop-hover` they're only held there: see `file_drop`.)
        // What a test asked of the window itself (`viz`, `resize`).
        #[cfg(feature = "e2e")]
        crate::e2e::window(self, ctx);
        #[cfg(feature = "dev")]
        crate::viz_lab::cues(self, ctx);
        // A test's `click open <list>`: a list opened from the library, by name.
        #[cfg(feature = "e2e")]
        if let Some(name) = crate::e2e::asked("open") {
            ctx.request_repaint_after(Duration::from_millis(200));
            if name == "liked" {
                self.open(ctx, Nav::Liked);
            } else {
                self.playlists = library::playlists(&self.spotify_lists);
                match self.playlists.iter().find(|c| c.name == name).cloned() {
                    Some(card) => self.open(ctx, Nav::Playlist(card)),
                    None => crate::e2e::said(&format!("! no list {name}")),
                }
            }
        }
        static DROP_AT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        static DROPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if crate::args::all().any(|a| a == "--drop") && !crate::args::all().any(|a| a == "--drop-hover") {
            ctx.request_repaint_after(Duration::from_millis(200));
            if DROP_AT.get_or_init(Instant::now).elapsed() > Duration::from_secs(4) && !DROPPED.swap(true, Ordering::Relaxed) {
                let files: Vec<std::path::PathBuf> = crate::args::all().skip_while(|a| a != "--drop").skip(1).take_while(|a| !a.starts_with("--")).map(Into::into).collect();
                let over = crate::args::all().skip_while(|a| a != "--into").nth(1).and_then(|name| std::iter::once(liked_card()).chain(self.playlists.iter().cloned()).find(|c| c.name == name || c.id == name));
                let into = self.drop_into(over.as_ref());
                self.handle_dropped_paths(ctx, into, files, crate::args::all().any(|a| a == "--edit"));
            }
        }
        // For finding memory that grows: `--soak` lives a long session in a few minutes,
        // a new place every 6 seconds (Home, the Dig, searches, Now Playing, Stats),
        // playing the songs of the page it's on every five minutes. `--soak pages` only moves
        // between pages; `--soak songs` stays put and only plays.
        if crate::args::all().any(|a| a == "--soak") {
            let only = crate::args::all().skip_while(|a| a != "--soak").nth(1).unwrap_or_default();
            static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
            static STEP: AtomicU64 = AtomicU64::new(0);
            let step = BEGAN.get_or_init(Instant::now).elapsed().as_secs() / 6 + 1;
            if STEP.swap(step, Ordering::Relaxed) != step {
                const FINDS: [&str; 8] = ["daft punk", "kendrick lamar", "aphex twin", "taylor swift", "burial", "fela kuti", "radiohead", "bad bunny"];
                // (A new song every five minutes, or every 18 s with `--soak songs`: an
                // hour's run asks YouTube for a dozen songs, not two hundred.)
                let every = if only == "songs" { 3 } else { 50 };
                if (step % every == 0 || step == 3) && !self.page.tracks.is_empty() && only != "pages" {
                    if let Some(player) = &self.player {
                        player.play_tracks(self.page.tracks.clone(), 0);
                    }
                }
                let nav = match step % 6 {
                    0 => Nav::Home,
                    1 => Nav::YouTube("crates:dig".into()),
                    3 => Nav::NowPlaying,
                    5 if step % 12 == 5 => Nav::Stats,
                    _ => Nav::Search(FINDS[(step as usize / 2) % FINDS.len()].into()),
                };
                if only != "songs" {
                    trace(&format!("soak {step}: {}", page_key(&nav).unwrap_or_else(|| "now playing or stats".into())));
                    self.open(ctx, nav);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // A file of the listener's that couldn't be read or saved is said once, rather
        // than its changes being lost without a word.
        if let Some(why) = store::said() {
            self.say_failure(why.clone(), &why);
        }
        // So is going back to an older version that didn't happen.
        if let Some(why) = update::said() {
            self.say_failure(why.clone(), &why);
        }
        // A shared playlist a `noobify://list` link asked for (see `link::open`).
        let (parcels, refused): (Vec<_>, Vec<_>) = crate::link::take_bundles().into_iter().partition(Result::is_ok);
        if !parcels.is_empty() {
            self.parcel_open(ctx, parcels.into_iter().flatten().collect());
        }
        if let Some(Err(why)) = refused.first() {
            self.toast = Some((std::time::Instant::now(), (*why).into()));
        }
        if let Some(id) = crate::link::take_opened_list() {
            self.open(ctx, Nav::YouTube(format!("{SHARED_LIST}{id}")));
        }
        while let Ok(msg) = self.rx.try_recv() {
            // (Read for each message: one before it in the same frame may have gone to
            // another page, and what the page left sent is no longer this one's.)
            let current = self.page_id();
            let page_id = match &msg {
                Msg::Page(id, _) | Msg::Tiles(id, _) | Msg::Hero(id, _) | Msg::Tracks(id, _) | Msg::Section(id, _) | Msg::Covers(id, _) | Msg::Done(id, _) | Msg::Grew(id, ..) | Msg::CrateMore(id, _) | Msg::Releases(id, _) => Some(*id),
                _ => None,
            };
            if let Some(id) = page_id.filter(|id| self.ahead.contains_key(id)) {
                self.take_ahead(id, msg);
                continue;
            }
            match msg {
                Msg::Rice(rice) => {
                    // (What the tiles and visualisers are drawn on, to keep their colours off it.)
                    theme::note_backdrop(&rice);
                    if theme::apply(ctx, rice.palette) {
                        self.art_for.clear(); // mixed again, with the new background
                    }
                    // The taskbar icon follows the wallpaper too.
                    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(theme::icon(rice.palette)))));
                    self.show_backdrop(ctx, rice);
                }
                // Approved just as it was dropped for another way in: let go of.
                Msg::Auth(Ok(_)) if !self.signing_in => self.sign_in_cancelled = false,
                Msg::Auth(Ok(auth)) => {
                    self.signing_in = false;
                    let id = self.client_id.trim().to_owned();
                    config::update(|c| c.client_id = id);
                    self.signed_in(ctx, auth);
                    // The artists followed here lead the library's, whether or not
                    // Spotify's own list arrives.
                    self.artists = library::artists(&self.artists);
                    // For looking at an artist's page straight away: `--artist <spotify id>`,
                    // by its id alone, as a song's artist link opens it.
                    if let Some(id) = crate::args::all().skip_while(|a| a != "--artist").nth(1) {
                        self.open(ctx, Nav::artist(Card { id, sub: "Artist".into(), ..Default::default() }));
                    }
                }
                Msg::Auth(Err(e)) => {
                    self.signing_in = false;
                    if !std::mem::take(&mut self.sign_in_cancelled) {
                        self.notice = Some(e);
                        self.welcome.reopen_music();
                    }
                }
                Msg::Me(name) => self.user = name,
                Msg::Reconnecting(why) => self.reconnecting = Some(why),
                Msg::Renewed(Ok(())) => {
                    // Back online: what could not be read meanwhile is read now.
                    if self.reconnecting.take().is_some() {
                        if self.library_error.is_some() || !self.library_read {
                            self.refresh_library(ctx);
                        }
                        if let Some(nav) = self.nav.clone().filter(|_| self.page_error.is_some()) {
                            self.go(ctx, nav);
                        }
                    }
                }
                Msg::Renewed(Err(why)) => self.sign_in_ended(&why),
                Msg::LibraryFailed(why) => self.library_error = Some(why),
                Msg::Library(kind, mut cards) => {
                    self.library_read = true;
                    // What the user hid from noobify stays out, however often Spotify lists it.
                    let hidden = config::load().hidden;
                    // (The artists Spotify lists are kept whole as well: see `spotify_artists`.)
                    if kind == Kind::Artist {
                        self.spotify_artists = cards.clone();
                    }
                    cards.retain(|c| !hidden.iter().any(|(id, _)| *id == c.id));
                    match kind {
                        Kind::Playlist => {
                            self.playlists = library::playlists(&cards);
                            self.spotify_lists = cards;
                        }
                        Kind::Album => {
                            self.albums = library::albums(&cards);
                            self.spotify_albums = cards;
                        }
                        Kind::Artist => self.artists = library::artists(&cards),
                        _ => {}
                    }
                    // Kept for the next start, so the sidebar is there straight away.
                    // (Spotify's own alone: what is saved or followed here is kept by
                    // `library`, and read as it is then.)
                    if let Ok(json) = serde_json::to_string(&(&self.spotify_lists, &self.spotify_albums, &self.spotify_artists, LIBRARY_KEPT)) {
                        let _ = std::fs::create_dir_all(config::dir().join("pages"));
                        let _ = crate::config::save(config::dir().join("pages").join("library.json"), json);
                    }
                }
                Msg::Recent(tracks) => self.recent = tracks,
                // Back online: the page got while offline is got again, whole; then the
                // lyrics that couldn't be asked are.
                Msg::Back(net::Turn::Page) => {
                    if let Some(nav) = self.nav.clone().filter(|_| self.page_offline || self.page_error.is_some()) {
                        self.go(ctx, nav);
                    }
                }
                Msg::Back(net::Turn::Lyrics) => {
                    // (None found offline wasn't kept as none: asked anew when next shown.)
                    if let Some((uri, _)) = self.lyrics.take_if(|(_, lines)| lines.as_ref().is_some_and(|l| l.is_empty())) {
                        LYRICS_LATELY.locked().get_or_insert_with(Default::default).remove(&uri);
                    }
                }
                Msg::Back(_) => {}
                Msg::Page(id, mut page) if id == current => {
                    // (Home made while a playlist was deleted, renamed or hidden: as now.)
                    if matches!(self.nav, Some(Nav::Home)) {
                        lists_as_now(&mut page, &self.playlists, &hidden_ids());
                    }
                    self.page_offline |= !net::up();
                    self.check_liked(ctx, &page.tracks);
                    *self.fresh.as_mut().unwrap_or(&mut self.page) = page;
                    // (A page sent again as more answers, a search's, may hold as many
                    // songs in another order: the filter's lower-cased copy is made again.)
                    self.lowered.0 = usize::MAX;
                }
                Msg::Liked(states) => self.liked.extend(states),
                Msg::SoundCloud(cards) => self.sc_cards = cards,
                Msg::Covered(id, said) => {
                    self.playlists = library::playlists(&self.spotify_lists);
                    self.lists_changed();
                    for page in std::iter::once(&mut self.page).chain(self.fresh.as_mut()) {
                        if page.playlist_id.as_deref() == Some(id.as_str()) {
                            page.art = self.playlists.iter().find(|c| c.id == id).and_then(|c| c.art.clone());
                        }
                    }
                    self.toast = Some((Instant::now(), said.unwrap_or_else(|e| e)));
                }
                Msg::StatsGo(visit, find, nav) => {
                    if stats::still_wanted(self.nav.as_ref(), self.visit, self.stats_find, visit, find) {
                        self.open(ctx, nav);
                    }
                }
                Msg::Stats(n, of, plays, sum) => {
                    // (A listen that ended while it was read leaves the log due again.)
                    if self.stats_sum.answer(n, of, plays, *sum) && self.stats.is_some() {
                        self.stats = Some(self.stats_sum.plays());
                    }
                }
                Msg::StatsLooks(looks) => {
                    self.stats_looking = false;
                    // Only something new is worth reading the log again for.
                    if looks.len() != self.stats_looks.len() {
                        (self.stats_looks, self.stats) = (looks, None);
                    }
                }
                Msg::Lyrics(uri, lines, heard, keep) => {
                    let (cur_uri, voiced_id) = self.player.as_ref().map_or((None, None), |p| {
                        let s = p.state.locked();
                        (s.current().map(|t| t.uri.clone()), s.voiced().map(str::to_owned))
                    });
                    if !apply_lyrics_msg(
                        cur_uri.as_deref(),
                        voiced_id.as_deref(),
                        uri.clone(),
                        lines,
                        heard,
                        keep,
                        &mut self.lyrics,
                        &mut self.lyric_heard,
                        &mut self.lyric_at,
                        &mut self.lyric_asked,
                        &mut self.lyric_kept,
                        &mut self.lyric_video_none,
                    ) {
                        LYRICS_LATELY.locked().get_or_insert_with(Default::default).insert(uri, Instant::now());
                    }
                }
                Msg::Notes(uri, notes) => self.lyric_notes = Some((uri, std::sync::Arc::new(notes))),
                Msg::Record(uri, record) => {
                    // Kept on the song in the queue itself, so everything showing it
                    // (the bar, Now playing, the Discord status) has it.
                    if let Some(player) = &self.player {
                        let mut s = player.state.locked();
                        for t in s.queue.iter_mut().filter(|t| t.uri == uri && t.album_id.is_empty()) {
                            (t.album, t.album_id) = (record.album.clone(), record.album_id.clone());
                            if t.artist_id.is_empty() {
                                (t.artist_id, t.credits) = (record.artist_id.clone(), record.credits.clone());
                            }
                        }
                    }
                }
                Msg::Chapters(uri, list) => {
                    if self.chapters.as_ref().is_some_and(|(u, _)| *u == uri) {
                        self.chapters = Some((uri, list));
                    }
                }
                Msg::VideoKind(uri, found) => {
                    // (One that couldn't tell, YouTube refusing meanwhile among them, is
                    // asked again later.)
                    match &found {
                        video::Found::Unsure => trace(&format!("video: not known yet for {uri}, asked again later")),
                        video::Found::Checks => {
                            trace(&format!("video: no check left for {uri} now, asked once there is"));
                            // Said in words, now and then, while the song it is of plays:
                            // before, the song's video just never came, with nothing said.
                            let playing = self.player.as_ref().is_some_and(|p| p.state.locked().current().is_some_and(|t| t.uri == uri));
                            if playing && self.video_on && video::checks_said_now() {
                                self.say(video::CHECKS_WORDS.to_owned(), None);
                            }
                        }
                        video::Found::Video(pic) => {
                            // Clear any negative video-caption entries for other video IDs of this song.
                            let prefix = format!("{uri}{LYRICS_ON_VIDEO}");
                            let keep_key = lyric_key(&uri, Some(&pic.id));
                            self.lyric_video_none.retain(|k| !k.starts_with(&prefix) || *k == keep_key);
                        }
                        video::Found::NoVideo => {}
                    }
                    self.video_kind.answered(&uri, found, Instant::now(), youtube::holding_extras());
                }
                Msg::Suggested(uri, tracks) => {
                    if self.suggested.as_ref().is_some_and(|(u, _)| *u == uri) {
                        self.suggested = Some((uri, Some(tracks)));
                    }
                }
                Msg::Tempo(uri, found) => {
                    if let Some((bpm, key)) = &found {
                        vibe::tempo(&uri, *bpm, key);
                    }
                    if let Some((_, facts)) = self.facts.as_mut().filter(|(u, _)| *u == uri) {
                        facts.tempo = Some(found);
                    }
                }
                Msg::Samples(uri, uses, used_by) => {
                    if let Some((_, facts)) = self.facts.as_mut().filter(|(u, _)| *u == uri) {
                        facts.samples = Some((uses, used_by));
                    }
                }
                Msg::Backdrop(uri, url, image, accents) => {
                    if uri == self.art_for {
                        theme::song_accents(ctx, accents);
                        theme::note_cover(Some(&image));
                        overlay::note_cover(Some(ctx.load_texture("overlay-cover", theme::art_vivid(&image), egui::TextureOptions::LINEAR)));
                        self.cover_fade.show(Some(ctx.load_texture("art-backdrop", image, egui::TextureOptions::LINEAR)));
                        self.big_art = Some((uri, url));
                    }
                }
                Msg::NoBackdrop(uri) => {
                    if uri == self.art_for {
                        self.drop_cover(ctx);
                    }
                }
                Msg::Toast(text) => {
                    let shown = said::short(&text, "the internet");
                    // One that came with a raw error behind it is a failure: it can be
                    // reported. ("Nothing to play in…" and the like can't.)
                    if said::said(&text, "the internet").detail.is_some() {
                        self.say_failure(shown, &text);
                    } else {
                        self.toast = Some((Instant::now(), shown));
                    }
                }
                Msg::Shared { key, link, copy, said } => {
                    if let (true, Some(l)) = (copy, &link) {
                        ctx.copy_text(l.url.clone());
                    }
                    if let Some(seen) = self.share_seen.as_mut().filter(|s| s.key == key) {
                        if copy && link.is_some() {
                            seen.copied_at = Some(Instant::now());
                        }
                        seen.link = link;
                        seen.busy = false;
                    }
                    self.toast = Some((Instant::now(), said));
                }
                Msg::ExportStarted { title, pending, cancel, progress } => {
                    self.export_picking = false;
                    self.pending_export = Some(pending);
                    self.pending_export_seen = None;
                    self.pending_export_checking = None;
                    self.export_job = Some(ExportJob { title, cancel, progress });
                }
                Msg::ExportPickCancelled(said) => {
                    self.export_picking = false;
                    self.toast = Some((Instant::now(), said));
                }
                Msg::ExportDone(summary, tracks) => {
                    self.export_picking = false;
                    self.export_job = None;
                    self.pending_export_seen = None;
                    self.pending_export_checking = None;
                    let playlist_key = self.pending_export.as_ref().map(|p| p.playlist_key.clone()).unwrap_or_default();
                    if !summary.cancelled && summary.failed.is_empty() {
                        export::clear_pending();
                        self.pending_export = None;
                    }
                    let now = Instant::now();
                    let said = summary.toast_message();
                    self.toast = Some((now, said));
                    self.export_notice = Some(ExportNotice {
                        at: now,
                        target_dir: summary.target_dir,
                        ffmpeg_missing: summary.ffmpeg_missing,
                        playlist_key,
                        title: summary.playlist_name,
                        tracks,
                    });
                }
                Msg::PendingExportCount { visit, tracks_len, target_dir, format, dir_exists, existing } => {
                    if self.pending_export_checking.as_ref().is_some_and(|k| k.0 == visit && k.1 == tracks_len && k.2 == target_dir && k.3 == format) {
                        self.pending_export_checking = None;
                    }
                    self.pending_export_seen = Some((visit, tracks_len, target_dir, format, dir_exists, existing));
                }
                Msg::ImportedPlaylists(results) => self.imported_playlists(ctx, results),
                Msg::Guessed(said) => self.suggested(said),
                Msg::Parcel(said) => self.parcelled(ctx, said),
                Msg::Studio(said) => self.studio_said(ctx, said),
                Msg::LibraryImported(said) => {
                    self.toast = Some((Instant::now(), said));
                    self.stats = None;
                    self.playlists = library::playlists(&self.spotify_lists);
                }
                Msg::Versions(uri, turn, found) => {
                    if let Some(d) = self.versions.as_mut().filter(|d| d.track.uri == uri) {
                        d.answered(turn, found);
                        if let Some(Ok(found)) = &d.found {
                            youtube::picker::likely(versions::likely(&found.versions));
                        }
                    }
                }
                Msg::Open(visit, nav) if still_wanted(visit, self.visit) => self.open(ctx, nav),
                Msg::Leads(id, nav) if still_wanted(id, current) => self.go(ctx, nav),
                Msg::Local(t) => self.local_changed(ctx, t),
                Msg::Dropped(into, songs) => self.dropped(ctx, into, songs),
                Msg::PlayAll(tracks) => {
                    if let Some(pl) = &self.player {
                        pl.play_tracks(tracks, 0);
                    }
                }
                Msg::QueueAll(tracks, next, name) => self.queue_songs(tracks, next, &name),
                Msg::Tiles(id, tiles) if id == current => self.fresh.as_mut().unwrap_or(&mut self.page).tiles = tiles,
                Msg::Hero(id, hero) if id == current => self.fresh.as_mut().unwrap_or(&mut self.page).hero = Some(hero),
                Msg::Kept(id, page) if id == current && self.loading => self.show_kept(ctx, page),
                Msg::Instead(id, nav) if instead_wanted(id, current, self.page_id()) => {
                    // In its place (Back leads to where the click was made), and the
                    // rest of what the old load sent is read against the new page.
                    self.go(ctx, nav);
                    break;
                }
                Msg::Named(id, found) if id == current => {
                    if let Some(nav) = self.nav.as_ref().and_then(|nav| promoted(nav, &found)) {
                        self.nav = Some(nav);
                    }
                    // One followed by name alone before this is followed by id now.
                    if library::settle(&found) {
                        library::settle_in(&mut self.artists, &found);
                    }
                }
                Msg::Expect(id, total, note) if id == current => {
                    let page = self.fresh.as_mut().unwrap_or(&mut self.page);
                    (page.total, page.note) = (total, note);
                }
                Msg::Tracks(id, mut t) if id == current => {
                    // Taken out here while the list was loading: stays out.
                    if let Some(Nav::Playlist(c)) = &self.nav {
                        let dropped = library::dropped(&c.id);
                        t.retain(|t| !dropped.contains(&t.uri));
                    }
                    // Play was pressed before all had arrived: the rest join the queue.
                    if self.playing_from == Some(id) && self.fresh.is_none() {
                        if let Some(player) = &self.player {
                            let mut rest = t.clone();
                            jump::tag(&mut rest, self.page_source());
                            player.enqueue_listed(rest);
                        }
                    }
                    self.check_liked(ctx, &t);
                    self.fresh.as_mut().unwrap_or(&mut self.page).tracks.extend(t);
                    // A saved copy smaller than what is now arriving (one kept from a
                    // load cut short, or from before Spotify was connected) gives way at
                    // once, so the list grows on screen and says it is still loading,
                    // instead of the short copy passing for the whole of it.
                    if self.fresh.as_ref().is_some_and(|f| f.tracks.len() > self.page.tracks.len()) {
                        self.page = self.fresh.take().unwrap();
                        // What was playing came from the copy, which held these too.
                        self.playing_from = None;
                    }
                }
                Msg::MoreDone(id) => {
                    if self.searching_more == Some(id) {
                        self.searching_more = None;
                    }
                }
                Msg::Filled(id, t) if id == current => {
                    let page = self.fresh.as_mut().unwrap_or(&mut self.page);
                    fill_gaps(&mut page.tracks, t);
                    // (The filter's lower-cased copy is made again: the names changed.)
                    self.lowered.0 = usize::MAX;
                }
                Msg::Grew(id, more, note) => {
                    (self.growing, self.dry) = grew((self.growing, self.dry), still_wanted(id, current), more.is_empty());
                    if id == current && grows(&self.page.label) {
                        // Listening from this page, it goes on in the queue too.
                        if let Some(player) = &self.player {
                            let playing = player.state.locked().current().cloned();
                            if let Some(playing) = playing.filter(|p| self.page.tracks.iter().any(|t| t.uri == p.uri)) {
                                // (Part of the same list as the song playing, if that is.)
                                let mut more = more.clone();
                                more.iter_mut().for_each(|t| t.from = playing.from.clone());
                                player.enqueue_listed(more);
                            }
                        }
                        self.check_liked(ctx, &more);
                        self.page.tracks.extend(more);
                        if let Some(note) = note {
                            self.toast = Some((Instant::now(), note));
                        }
                    }
                }
                Msg::CrateMore(id, more) => {
                    if id == current {
                        self.growing = false;
                    }
                    if id == current && self.page.label == "crate" {
                        // Listening from this crate, it goes on in the queue too.
                        if let Some(player) = &self.player {
                            let playing = player.state.locked().current().cloned();
                            if let Some(playing) = playing.filter(|p| self.page.tracks.iter().any(|t| t.uri == p.uri)) {
                                let mut songs = more.songs.clone();
                                songs.iter_mut().for_each(|t| t.from = playing.from.clone());
                                player.enqueue_listed(songs);
                            }
                        }
                        self.check_liked(ctx, &more.songs);
                        if self.page.art.is_none() {
                            self.page.art = more.songs.first().and_then(|t| t.art.clone());
                        }
                        self.page.tracks.extend(more.songs);
                        for (title, kind, cards) in more.rows {
                            put_section(&mut self.page, crate_row(title, kind, cards));
                        }
                    }
                }
                Msg::Section(id, s) if id == current => {
                    let home = matches!(self.nav, Some(Nav::Home));
                    let page = self.fresh.as_mut().unwrap_or(&mut self.page);
                    put_section(page, s);
                    // (A row of Home's made before a playlist was deleted, renamed or
                    // hidden, arriving after: as the library has it now.)
                    if home {
                        lists_as_now(page, &self.playlists, &hidden_ids());
                    }
                }
                Msg::Row(row, section) => self.fill_row(row, section),
                Msg::Repeat(w, section) => {
                    if repeat_is_current(Some(w)) {
                        self.fill_row(HOME_ROW_REPEAT, section);
                    }
                }
                // (Or asked for by a page of crates since left and come back to: its
                // cards are the same crates', and are not asked for again.)
                Msg::Covers(id, found) if id == current || self.page.label == "crates" => {
                    let page = self.fresh.as_mut().unwrap_or(&mut self.page);
                    for card in page.sections.iter_mut().flat_map(|s| s.cards.iter_mut()).filter(|c| c.art.is_none()) {
                        if let Some(art) = found.iter().find(|f| f.id == card.id).and_then(|f| f.art.clone()) {
                            card.art = Some(art);
                        }
                    }
                }
                Msg::Releases(id, found) if id == current => {
                    self.releases_loading = false;
                    match (found, self.page.sections.first_mut()) {
                        (Ok(cards), Some(section)) => section.cards.extend(cards),
                        (Err(e), _) => self.page_error = Some(e),
                        _ => {}
                    }
                }
                Msg::Done(id, result) if id == current => {
                    self.loading = false;
                    if let Some(why) = result.as_ref().err().filter(|e| crate::auth::refused(e)) {
                        let why = why.clone();
                        self.sign_in_ended(&why);
                        continue;
                    }
                    self.playing_from = None;
                    // Much emptier than the copy shown: rows that failed to load (as
                    // Home's do while Spotify can't be reached), not a page that changed.
                    let thin = |new: &Page, old: &Page| new.sections.len() * 2 < old.sections.len() || (new.tiles.is_empty() && !old.tiles.is_empty());
                    match (self.fresh.take(), &result) {
                        // The saved copy stays up if the fresh one could not be fetched,
                        // and says so.
                        // (Offline, the chip says why: nothing more is said.)
                        (Some(_), Err(_)) if !net::up() => {
                            self.page_offline = true;
                            continue;
                        }
                        (Some(_), Err(e)) => {
                            self.say(said::short(&said::with_details("Couldn't check Spotify for changes, so this is the copy from last time. Try the refresh button in a moment.", e), "Spotify"), None);
                            continue;
                        }
                        (Some(fresh), Ok(_)) if thin(&fresh, &self.page) => continue,
                        (Some(fresh), Ok(_)) => self.page = fresh,
                        _ => {}
                    }
                    self.page_error = result.err();
                    // A channel whose uploads couldn't be listed shows what is here of
                    // theirs, under why (see `artists`).
                    if let (Some(Nav::Artist(r @ ArtistRef::Channel(_))), Some(_), true) = (&self.nav, &self.page_error, self.page.tracks.is_empty()) {
                        self.page.tracks = artists::ArtistViewModel::of(r, &artists::pool()).tracks;
                    }
                    if self.page_error.is_none() {
                        // As fetched, it is as it was when asked for: what was changed
                        // here meanwhile (see `as_changed_here`) is still so.
                        as_changed_here(&mut self.page, self.nav.as_ref(), &self.playlists, &self.unliked);
                        if let Some(file) = self.nav.as_ref().and_then(snapshot_file) {
                            keep_page(file, self.page.clone());
                        }
                    }
                    if let Some(key) = self.nav.as_ref().filter(|n| keeps(n) && self.page_error.is_none()).and_then(page_key) {
                        if is_dig(&key) {
                            // Coming back to the Dig finds the next shuffle ready, where
                            // one is worth asking for (see `dig::warms_ahead`).
                            if dig::warms_ahead(config::load().dig.mode, net::up(), !self.page.tracks.is_empty()) {
                                let nav = self.nav.clone().unwrap();
                                self.warm_page(ctx, nav, false, jobs::Pri::Idle);
                            }
                        } else {
                            // (The Dig is no longer got ready after Home: only when the
                            // pointer rests on the way to it, see `rest_on_dig`.)
                            self.keep_ready(key, self.page.clone());
                        }
                    }
                    // For looking at a row opened in full: `--shelf "Appears on"` opens
                    // the row of that name once its page is there.
                    let wanted = crate::args::all().skip_while(|a| a != "--shelf").nth(1);
                    if let Some(row) = wanted.and_then(|title| self.page.sections.iter().find(|s| s.title == title).cloned()) {
                        self.open(ctx, Nav::Shelf(row));
                    }
                }
                _ => {} // results for a page the user already left
            }
        }
    }

    /// A demo cover for the `i`th name, from the pictures in NOOBIFY_DEMO_ART (01.jpg,
    /// 02.jpg...), for screenshots (see `showcase`); none without it.
    pub(crate) fn demo_art(i: usize) -> Option<String> {
        let dir = crate::args::var("NOOBIFY_DEMO_ART")?;
        let count = std::fs::read_dir(&dir).ok()?.filter(|e| e.as_ref().is_ok_and(|e| e.path().extension().is_some_and(|x| x == "jpg"))).count();
        (count > 0).then(|| format!("file://{}/{:02}.jpg", dir.replace('\\', "/"), i % count + 1))
    }

    fn demo_tracks() -> Vec<Track> {
        if let Some(set) = show_set() {
            return set.songs.iter().enumerate().map(|(i, s)| Track {
                uri: match i % 5 {
                    1 => format!("youtube:demo{i}"),
                    3 => format!("soundcloud:demo{i}"),
                    _ => format!("spotify:track:demo{i}"),
                },
                name: s.name.clone(),
                artists: s.artist.clone(),
                album: s.album.clone(),
                duration_ms: s.secs * 1000,
                art: show_pic(&s.cover),
                art_big: show_pic(&s.cover),
                ..Default::default()
            }).collect();
        }
        let names = ["Night Drive", "Paper Lanterns", "Low Tide", "Static Bloom", "Glass Hours", "Ember Line", "Slow Orbit", "Kite Season"];
        let acts = ["The Lamplighters", "Mono Harbor", "Vela", "Quiet Engines"];
        (0..60)
            .map(|i| Track {
                // From each place a song can come from, as a real list would be.
                uri: match i % 5 {
                    1 => format!("youtube:demo{i}"),
                    3 => format!("soundcloud:demo{i}"),
                    _ => format!("spotify:track:demo{i}"),
                },
                name: format!("{} {}", names[i % names.len()], ["", "II", "(Live)", "(Demo)"][i / 8 % 4]).trim().to_owned(),
                artists: acts[i % acts.len()].into(),
                album: names[(i / 4) % names.len()].into(),
                duration_ms: 150_000 + (i as u32 * 7919) % 120_000,
                art: Self::demo_art(i % names.len()),
                art_big: Self::demo_art(i % names.len()),
                // Put in further back down the list, from hours ago to years; every
                // seventh before dates were kept.
                added_at: if i % 7 == 6 { 0 } else { now_secs().saturating_sub(i as u64 * i as u64 * 9_000) },
                ..Default::default()
            })
            .collect()
    }

    fn demo_cards(sub: &str) -> Vec<Card> {
        if let Some(set) = show_set() {
            let card = |name: &str, sub: &str, cover: &str| Card { id: name.to_owned(), name: name.to_owned(), sub: sub.to_owned(), art: show_pic(cover), ..Default::default() };
            return match sub {
                "Artist" => set.artists.iter().map(|a| card(&a.name, "Artist", &a.cover)).collect(),
                "you" => set.playlists.iter().map(|p| card(&p.name, "you", &p.cover)).collect(),
                _ => {
                    // Each album once, in the order its songs come.
                    let mut seen = std::collections::HashSet::new();
                    let rotate = sub.len() % 5;
                    let mut cards: Vec<Card> = set.songs.iter().filter(|s| seen.insert(s.album.clone())).map(|s| card(&s.album, if sub.contains('·') { sub } else { &s.artist }, &s.cover)).collect();
                    // Shelves of the same albums start at different places.
                    let by = rotate.min(cards.len().saturating_sub(1));
                    cards.rotate_left(by);
                    cards
                }
            };
        }
        let names = ["Night Drive", "Paper Lanterns", "Low Tide", "Static Bloom", "Glass Hours", "Ember Line", "Slow Orbit", "Kite Season", "Harbor Lights", "Soft Machines", "Violet Hour", "Tin Roof"];
        names.iter().enumerate().map(|(i, n)| Card { id: n.to_string(), name: n.to_string(), sub: sub.into(), art: Self::demo_art(i), ..Default::default() }).collect()
    }

    fn demo_page(&self, nav: &Nav) -> Page {
        let tracks = Self::demo_tracks();
        match nav {
            Nav::Home => {
                let mut tiles = vec![(Kind::Liked, liked_card())];
                tiles.extend(Self::demo_cards("Vela").into_iter().take(7).map(|c| (Kind::Album, c)));
                let sections = vec![
                    shelf("Recently played", Kind::Album, Self::demo_cards("Mono Harbor")),
                    shelf("New from artists you love", Kind::Album, Self::demo_cards("Vela")),
                    shelf("Your top artists", Kind::Artist, Self::demo_cards("Artist")),
                    shelf("Your playlists", Kind::Playlist, Self::demo_cards("you")),
                ];
                Page { title: "Home".into(), tiles, sections, ..Default::default() }
            }
            Nav::Liked => Page { label: "playlist", title: "Liked Songs".into(), tracks, ..Default::default() },
            // (One made here, in the profile it runs in, can be changed as one is.)
            Nav::Playlist(c) => Page {
                label: "playlist",
                title: c.name.clone(),
                sub: c.sub.clone(),
                // (For the site's clips: its cover, as a playlist's page has one.)
                #[cfg(feature = "dev")]
                art: c.art.clone(),
                tracks,
                playlist_id: library::is_own(&c.id).then(|| c.id.clone()),
                ..Default::default()
            },
            Nav::Album(id) => match show_set() {
                Some(_) => {
                    let first = tracks.first().cloned().unwrap_or_default();
                    Page { label: "album", title: first.album.clone(), sub: first.artists.clone(), tracks: tracks.iter().filter(|t| t.album == first.album).cloned().collect(), ..Default::default() }
                }
                None => Page { label: "album", title: id.clone(), sub: "Vela · 2024".into(), tracks: tracks[..tracks.len().min(12)].to_vec(), ..Default::default() },
            },
            Nav::Artist(c) if c.id == DEMO_KIN => self.demo_kin(c),
            // A channel on its own (`--page channel`), as a YouTube channel's page is.
            Nav::Artist(ArtistRef::Channel(c)) => {
                let uploads = tracks.iter().take(12).enumerate().map(|(i, t)| Track { uri: format!("youtube:demo{i:07}"), name: format!("{} - {} (Official Video)", c.name, t.name), artists: c.name.clone(), album: "YouTube".into(), ..t.clone() }).collect();
                Page { label: "channel", title: c.name.clone(), sub: "YouTube channel \u{b7} 48,210 subscribers".into(), art: Self::demo_art(3), banner: Self::demo_art(5), link: c.id.clone(), tracks: uploads, ..Default::default() }
            }
            Nav::Artist(c) => Page {
                label: "artist",
                title: c.name.clone(),
                sub: "Since 2014 · 12 albums · 12 singles and EPs".into(),
                tracks: match show_set() {
                    Some(_) => tracks.iter().filter(|t| t.artists == c.name).cloned().collect(),
                    None => tracks[..tracks.len().min(10)].to_vec(),
                },
                sections: vec![
                    shelf("Albums", Kind::Album, Self::demo_cards("2024 · Album")),
                    shelf("Singles and EPs", Kind::Album, Self::demo_cards("2023 · Single")),
                    shelf("Radio", Kind::Radio, [artist_radio("demo", &c.name, None)].into_iter().chain(tracks.iter().take(5).map(radio_card)).collect()),
                    shelf("Fans also like", Kind::Artist, Self::demo_cards("Artist")),
                ],
                ..Default::default()
            },
            Nav::Search(q) => {
                // The showcase's songs, albums and artists that the words find, as a
                // search would.
                let found = show_set().map(|_| demo_found(&tracks, q)).filter(|found| !found.is_empty());
                let (mut albums, mut artists) = (Self::demo_cards("Vela"), Self::demo_cards("Artist"));
                if found.is_some() {
                    albums.retain(|c| holds_words(q, &format!("{} {}", c.name, c.sub)));
                    artists.retain(|c| holds_words(q, &c.name));
                }
                Page {
                    label: "search",
                    title: format!("\"{q}\""),
                    // (For the site's clips: an artist the words name, as the card a search
                    // puts at its top.)
                    #[cfg(feature = "dev")]
                    tiles: artists.iter().filter(|c| c.name.eq_ignore_ascii_case(q.trim())).map(|c| (Kind::Artist, Card { sub: String::new(), ..c.clone() })).collect(),
                    tracks: found.unwrap_or_else(|| tracks[..tracks.len().min(6)].to_vec()),
                    sections: [shelf("Albums", Kind::Album, albums), shelf("Artists", Kind::Artist, artists)].into_iter().filter(|s| !s.cards.is_empty()).collect(),
                    ..Default::default()
                }
            }
            Nav::Radio(c) => {
                // (For the site's clips: a run of its own, from the song it is a radio of.)
                #[cfg(feature = "dev")]
                let tracks = demo_radio(tracks, &c.id);
                let radio_sub = jump::strip_kind_prefix(Kind::Radio, &c.sub);
                let sub = if radio_sub.is_empty() { String::new() } else { format!("Songs like {radio_sub}") };
                Page {
                    label: "radio",
                    title: c.name.clone(),
                    sub,
                    // (Its cover, as a radio's page has its song's.)
                    #[cfg(feature = "dev")]
                    art: c.art.clone(),
                    tracks,
                    ..Default::default()
                }
            }
            Nav::YouTube(url) if url == "crates:dig" => Page { label: "dig", title: dig::SHUFFLE.into(), sub: "An endless shuffle through 12 crates. It keeps going as you listen.".into(), tracks, ..Default::default() },
            // (For the site's clips: every crate by sound or by place, as their pages list
            // them, with the demo's covers and nothing looked up.)
            #[cfg(feature = "dev")]
            Nav::YouTube(url) if url == "crates:sound" || url == "crates:place" => {
                let place = url == "crates:place";
                Page {
                    label: "crates",
                    title: if place { "Crates by place" } else { "Crates by sound" }.into(),
                    sub: if place { "Every crate, by part of the world" } else { "Every crate, by kind of music" }.into(),
                    sections: demo_crates(place, &|i| tracks[i % tracks.len()].art.clone()),
                    ..Default::default()
                }
            }
            // (For pictures of them: the listener's crates and the scenes of today as
            // their pages lay them out, and one crate opened, its songs the demo's.
            // Nothing is looked up: a crate's card is its sleeve, or its collage.)
            #[cfg(feature = "dev")]
            Nav::YouTube(url) if url == "crates:" || url == "crates:now" => {
                let grid = |title: &str, crates: Vec<&'static dig::Crate>| Section { title: title.into(), kind: Kind::YtList, cards: dig::cards_now(&crates).0, shelf: false, more: Vec::new(), kinds: Vec::new(), row: 0, waiting: false, slot: 0, tracks: Vec::new(), note: String::new(), repeat: None };
                if url == "crates:now" {
                    let sections = dig::FAMILIES.iter().enumerate().map(|(f, name)| grid(name, dig::CRATES.iter().filter(|c| c.now && c.family as usize == f).collect())).collect();
                    return Page { label: "crates", title: "Right now".into(), sub: "What is being made now, your own kinds of music first".into(), sections, ..Default::default() };
                }
                let liked = dig::liked_crates();
                let front = dig::storefront(&liked);
                let saved: Vec<&'static dig::Crate> = liked.iter().filter_map(|n| dig::by_name(n)).collect();
                let mut sections: Vec<Section> = if saved.is_empty() { Vec::new() } else { vec![grid(SAVED_CRATES, saved)] };
                sections.extend(front.shelves.into_iter().map(|(title, pile)| grid(title, pile)));
                Page { label: "crates", title: "Your crates".into(), sub: if front.cold { dig::START_SUB } else { "Picked from what you play here, then further and further out" }.into(), sections, ..Default::default() }
            }
            #[cfg(feature = "dev")]
            Nav::YouTube(url) if url.starts_with("crate:") => match dig::by_name(&url[6..]) {
                Some(cr) => {
                    let tracks: Vec<Track> = tracks.into_iter().map(|t| Track { album: format!("{} \u{b7} {}", cr.name, cr.place), ..t }).collect();
                    dig::note_collage(cr, &tracks);
                    Page { label: "crate", title: cr.name.into(), sub: cr.place.into(), art: tracks.first().and_then(|t| t.art.clone()), tracks, ..Default::default() }
                }
                None => Page::default(),
            },
            _ => Page::default(),
        }
    }

    /// The demo's artist of several accounts (`--page merged`), put together as a real
    /// one is (`assemble`): Spotify's page, a Topic channel's songs, a channel's videos
    /// and a SoundCloud profile's tracks, made up and asking nothing.
    fn demo_kin(&self, c: &Card) -> Page {
        let tracks = Self::demo_tracks();
        let name = c.name.clone();
        let spotify = self.demo_page(&Nav::artist(Card { id: "demo".into(), ..c.clone() }));
        let upload = |i: usize, t: &Track, title: String, by: String| Track { uri: format!("youtube:kin{i:08}"), name: title, artists: by, album: "YouTube".into(), credits: Vec::new(), artist_id: String::new(), ..t.clone() };
        let topic_songs = tracks.iter().skip(8).take(4).enumerate().map(|(i, t)| upload(i, t, t.name.clone(), format!("{name} - Topic"))).collect();
        let videos = tracks.iter().take(6).enumerate().map(|(i, t)| upload(20 + i, t, format!("{name} - {} (Official Video)", t.name), name.clone())).collect();
        let sounds = tracks.iter().skip(12).take(4).enumerate().map(|(i, t)| Track { uri: format!("https://soundcloud.com/demo/{i}"), album: "SoundCloud".into(), ..t.clone() }).collect();
        let channel = |title: String, sub: &str, tracks: Vec<Track>| Page { label: "channel", title, sub: sub.into(), art: Self::demo_art(4), banner: Self::demo_art(6), tracks, ..Default::default() };
        let member = |id: &str, page: &str, rank: u8, why: &str| kinship::Member { id: id.into(), page: page.into(), name: name.clone(), art: None, rank, why: why.into() };
        let me = kinship::kin_id(&c.id);
        let mut parts = vec![
            (member(&me, &c.id, 0, ""), spotify),
            (member("https://www.youtube.com/channel/UCdemotopic", "https://www.youtube.com/channel/UCdemotopic", 4, "8 of the same songs"), channel(format!("{name} - Topic"), "YouTube channel", topic_songs)),
            (member("https://www.youtube.com/channel/UCdemo", "https://www.youtube.com/channel/UCdemo", 5, "Linked on MusicBrainz"), channel(name.clone(), "YouTube channel \u{b7} 48,210 subscribers", videos)),
            (member("https://soundcloud.com/demo", "https://soundcloud.com/demo", 6, "Linked on MusicBrainz"), channel(name.clone(), "SoundCloud", sounds)),
        ];
        // Known as real accounts are (in the profile it runs in), and kept apart once
        // said not to be the same artist, as a real page would be.
        for (m, p) in &parts {
            kinship::note(kinship::seen(&m.page, &p.title, None, &p.tracks, now_secs()));
        }
        let splits = kinship::splits();
        parts.retain(|(m, _)| m.id == me || !splits.apart(&me, &m.id));
        assemble(&me, parts)
    }

    fn start_demo(&mut self, ctx: &egui::Context) {
        self.user = "demo".into();
        // The demo's playlists stand in for Spotify's, after any made in the profile it
        // runs in (so they stay when the library is listed again, after a change).
        self.spotify_lists = Self::demo_cards("you");
        self.playlists = library::playlists(&self.spotify_lists);
        self.albums = Self::demo_cards("Vela").into_iter().take(5).collect();
        self.artists = Self::demo_cards("Artist").into_iter().take(4).collect();
        self.recent = Self::demo_tracks().into_iter().rev().take(20).collect();
        // (While YouTube limits noobify, some of its songs have stand-ins, none looked up.)
        standin::demo(&Self::demo_tracks());
        let mut queue = Self::demo_tracks();
        // `--long-names`: the queue's songs called as long as real ones are, every other
        // one liked.
        if crate::args::all().any(|a| a == "--long-names") {
            let named = [("Conversations We Never Finished on the Last Train Home (Extended Version)", "Marguerite Delacroix-Whitfield, The Northern Harbour Ensemble"), ("Everything the Lighthouse Keeper Remembered About That Winter", "Sundial Choir, Neon Pines, The Wireframes")];
            for (i, t) in queue.iter_mut().enumerate() {
                (t.name, t.artists) = (format!("{}{}", ["", "Reprise: "][i / 2 % 2], named[i % 2].0), named[i % 2].1.into());
                t.credits.clear();
                self.liked.insert(t.uri.clone(), i % 2 == 0);
            }
        }
        // `--scripts`: the queue's songs in the scripts and signs a font picked may not have.
        if crate::args::all().any(|a| a == "--scripts") {
            let named = [("真夜中のドア", "松原みき"), ("밤편지", "아이유"), ("月亮代表我的心", "鄧麗君"), ("Ночной поезд 🚆", "Кино"), ("Ångström & Çelik", "Sigur Rós"), ("Summer 🌊🌴 ’24", "Ωmega ♥")];
            for (t, (name, by)) in queue.iter_mut().zip(named.into_iter().cycle()) {
                (t.name, t.artists) = (name.into(), by.into());
                t.credits.clear();
            }
        }
        let repaint = ctx.clone();
        if let Ok(p) = PlayerHandle::start(true, None, Arc::new(move || repaint.request_repaint()), self.volume) {
            // `--video <id>` puts a YouTube video on, to look at the music video player;
            // `--video <id> "<title>" "<artist>"` a record by its name, whose video is
            // then looked for and shown under it.
            let named = |n: usize, or: &str| crate::args::all().skip_while(|a| a != "--video").nth(n).filter(|a| !a.starts_with("--")).unwrap_or(or.into());
            match crate::args::all().skip_while(|a| a != "--video").nth(1) {
                Some(id) => {
                    self.video_on = true;
                    let song = Track { uri: format!("youtube:{id}"), name: named(2, "Music video"), artists: named(3, "Demo"), art_big: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")), duration_ms: 240_000, ..Self::demo_tracks().remove(0) };
                    p.play_tracks(vec![song], 0);
                }
                // (The showcase set's lyrics are its first song's.) `--playing 12`: shown
                // playing from 0:12 on, its lyrics and clock moving, though nothing is
                // heard (for the site's clips).
                None => match crate::args::all().skip_while(|a| a != "--playing").nth(1).and_then(|s| s.parse::<f32>().ok()) {
                    Some(from) => p.seem_playing(queue, if show_set().is_some() { 0 } else { 2 }, (from * 1000.0) as u32, !crate::args::all().any(|a| a == "--paused")),
                    None => p.play_tracks(queue, if show_set().is_some() { 0 } else { 2 }),
                },
            }
            // `--shuffle on` / `--shuffle smart`: the demo's list shuffled, or smart
            // shuffled with made-up suggestions mixed in (nothing is asked for).
            match crate::args::all().skip_while(|a| a != "--shuffle").nth(1).as_deref() {
                Some("on") => p.demo_shuffle(false, Vec::new()),
                Some("smart") => {
                    let names = ["Harbour Lights", "Velvet Static", "Northbound", "Paper Moons", "Afterglow Drive", "Soft Machines"];
                    let acts = ["Sundial Choir", "Neon Pines", "The Wireframes"];
                    let like = names.iter().enumerate().map(|(i, n)| Track { uri: format!("spotify:track:suggest{i}"), name: (*n).into(), artists: acts[i % acts.len()].into(), album: (*n).into(), duration_ms: 200_000 + i as u32 * 9_000, ..Default::default() }).collect();
                    p.demo_shuffle(true, like);
                }
                _ => {}
            }
            let repaint = ctx.clone();
            p.media_keys(move || repaint.request_repaint());
            self.player = Some(p);
        }
        self.go(ctx, Nav::Home);
        if crate::args::all().any(|a| a == "--now") {
            self.open(ctx, Nav::NowPlaying);
        }
        // More pages to look at: `--settings`, `--find "words"`, `--page album`.
        if crate::args::all().any(|a| a == "--settings") {
            self.open(ctx, Nav::Settings);
        }
        if let Some(q) = crate::args::all().skip_while(|a| a != "--find").nth(1) {
            // (For the site's clips: the box holds the words, as after typing them.)
            #[cfg(feature = "dev")]
            {
                self.search = q.clone();
            }
            self.open(ctx, Nav::Search(q));
        }
        // `--own-card` opens one's own stats card over the window, for pictures of it.
        if crate::args::all().any(|a| a == "--own-card") {
            crate::member_stats::open_own(ctx, None);
        }
        if crate::args::all().any(|a| a == "--stats") {
            // `--stats 3` opens on the fourth span; `--stats-all` shows every ranking in full.
            self.stats_span = crate::args::all().skip_while(|a| a != "--stats").nth(1).and_then(|n| n.parse().ok()).unwrap_or(1);
            self.stats_more = if crate::args::all().any(|a| a == "--stats-all") { 15 } else { 0 };
            // `--stats-open 2` opens a figure's list (see `stats_open`).
            self.stats_open = crate::args::all().skip_while(|a| a != "--stats-open").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
            self.stats_day = crate::args::all().any(|a| a == "--stats-day").then(|| (now_secs() / 86_400) as i64 - 2);
            self.open(ctx, Nav::Stats);
        }
        match crate::args::all().skip_while(|a| a != "--page").nth(1).as_deref() {
            Some("album") => self.open(ctx, Nav::Album("demo".into())),
            Some("artist") => self.open(ctx, Nav::artist(Self::demo_cards("Artist").remove(0))),
            // An artist put together from several accounts, and a channel on its own.
            Some("merged") => self.open(ctx, Nav::artist(Card { id: DEMO_KIN.into(), ..Self::demo_cards("Artist").remove(0) })),
            Some("channel") => self.open(ctx, Nav::channel(Card { id: "https://www.youtube.com/channel/UCdemochannel".into(), name: "Low Tide Tapes".into(), sub: "Channel".into(), ..Default::default() })),
            Some("liked") => self.open(ctx, Nav::Liked),
            Some("dig") => self.open(ctx, Nav::YouTube("crates:dig".into())),
            // The crates' own pages, and one crate opened (`--page crate "City pop"`,
            // Afrobeat without a name).
            Some("crates") => self.open(ctx, Nav::YouTube("crates:".into())),
            Some("crates-now") => self.open(ctx, Nav::YouTube("crates:now".into())),
            Some("crates-sound") => self.open(ctx, Nav::YouTube("crates:sound".into())),
            Some("crates-place") => self.open(ctx, Nav::YouTube("crates:place".into())),
            Some("crate") => {
                let name = crate::args::all().skip_while(|a| a != "--page").nth(2).filter(|a| !a.starts_with("--")).unwrap_or("Afrobeat".into());
                self.open(ctx, Nav::YouTube(format!("crate:{name}")));
            }
            Some("playlist") => {
                if let Some(c) = self.playlists.first().cloned() {
                    self.open(ctx, Nav::Playlist(c));
                }
            }
            _ => {}
        }
        // `--page-len 6`: the open page's list cut to its first songs (a short playlist).
        if let Some(n) = crate::args::all().skip_while(|a| a != "--page-len").nth(1).and_then(|n| n.parse().ok()) {
            self.page.tracks.truncate(n);
        }
        // `--sort added-desc`: the open page's list sorted, as its headers and its sort
        // menu do (`title`, `artist`, `album`, `added`, `duration`, `platform`, `played`).
        // `--then album-desc`: and, alike in that, by a second column.
        if let Some((sort, desc)) = crate::args::all().skip_while(|a| a != "--sort").nth(1).and_then(|how| arrange::Sort::named(&how)) {
            let mut view = arrange::View { sort, desc, ..self.view.1 };
            if let Some((sort, desc)) = crate::args::all().skip_while(|a| a != "--then").nth(1).and_then(|how| arrange::Sort::named(&how)) {
                view.then = Some(arrange::Then { sort, desc });
            }
            self.view = (self.visit, arrange::View { then: view.second(), ..view });
        }
        // `--lib-sort played|added|name|creator`: the library listed that way.
        if let Some(sort) = crate::args::all().skip_while(|a| a != "--lib-sort").nth(1) {
            self.lib_sort = serde_json::from_value(serde_json::Value::String(sort)).unwrap_or_default();
        }
        // `--compact`: the page's list shown compact.
        if crate::args::all().any(|a| a == "--compact") {
            self.view = (self.visit, arrange::View { compact: true, ..self.view.1 });
        }
        // `--chips`: the filter's chips open under the page's header. `--only youtube,
        // downloaded,video,unplayed`: the list kept to those, as its chips do.
        self.chips_open |= crate::args::all().any(|a| a == "--chips");
        if let Some(only) = crate::args::all().skip_while(|a| a != "--only").nth(1) {
            let mut kept = arrange::Only::default();
            for word in only.split(',') {
                match word {
                    "downloaded" => kept.downloaded = true,
                    "video" => kept.video = true,
                    "unplayed" => kept.unplayed = true,
                    place => kept.places |= arrange::Place::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(place)).map_or(0, arrange::Place::bit),
                }
            }
            self.view = (self.visit, arrange::View { only: kept, ..self.view.1 });
        }
        // `--rename-title`: the open playlist's name being changed in place, to look at.
        if crate::args::all().any(|a| a == "--rename-title") {
            self.title_edit = Some((self.visit, self.page.title.clone(), true));
        }
        // The downloaded page's songs that couldn't be had, as its Download button opens.
        if crate::args::all().any(|a| a == "--download-fails") {
            self.download_fails = true;
        }
        // `--try-now`: "Try now" pressed at the start, while YouTube limits noobify (with
        // `--pretend-limit`, nothing is sent: it is found still limited).
        if crate::args::all().any(|a| a == "--try-now") {
            limits::YOUTUBE_MEDIA.try_now();
        }
        // Looks at a limit (with `--pretend-limit`): `--bar-error only-takes` (or
        // `no-copy`) has the song on now not played for it, `--offer-take` offers its
        // closest take besides, `--unlisted` has the open channel's uploads refused, with
        // songs of theirs kept here, and `--limit-log` opens the log as a report.
        let bar_error = match crate::args::all().skip_while(|a| a != "--bar-error").nth(1).as_deref() {
            Some("only-takes") => Some(youtube::ONLY_TAKES),
            Some(_) => Some(youtube::NO_SOUND_COPY),
            None => None,
        };
        if let (Some(e), Some(player)) = (bar_error, &self.player) {
            let mut s = player.state.locked();
            (s.playing, s.failed, s.error) = (false, true, Some(e.to_owned()));
            if let Some(t) = s.current().cloned() {
                // (As the player does: see `Engine::song_failed`.)
                standin::nobody_has(&t.uri);
                if crate::args::all().any(|a| a == "--offer-take") {
                    youtube::offer_demo(&t, &format!("{} (Hardstyle Remix)", t.name), "Harbour Edits");
                }
            }
        }
        if crate::args::all().any(|a| a == "--unlisted") {
            self.page_error = Some(limits::words("YouTube", 24));
            self.page.tracks.truncate(3);
        }
        if crate::args::all().any(|a| a == "--limit-log") {
            self.feedback = Some(feedback::Draft::rate_limit_log());
        }
        // "Choose a version" for the demo's song, with versions from everywhere (YouTube's
        // left out while it limits noobify); `--versions live` looks them up for real.
        match crate::args::all().skip_while(|a| a != "--versions").nth(1).as_deref() {
            Some("live") => {
                let song = Track { uri: "spotify:track:feelthelovedemo".into(), name: "Feel The Love".into(), artists: "KIDS SEE GHOSTS, Pusha T".into(), credits: vec![("KIDS SEE GHOSTS".into(), String::new()), ("Pusha T".into(), String::new())], duration_ms: 165_000, ..Default::default() };
                self.choose_version(ctx, song);
            }
            _ if crate::args::all().any(|a| a == "--versions") => {
                let own = Self::demo_tracks().remove(2);
                let take = |uri: &str, name: &str, by: &str, secs: u32| Track { uri: uri.into(), name: name.into(), artists: by.into(), duration_ms: secs * 1000, ..own.clone() };
                let songs = vec![
                    take("deezer:demo1", "Low Tide", "Vela", own.duration_ms / 1000 + 1),
                    take("youtube:demoaaaaaa1", "Vela - Low Tide (Official Audio)", "Vela - Topic", own.duration_ms / 1000 + 2),
                    take("youtube:demoaaaaaa2", "Vela - Low Tide (Live at the Harbour)", "Harbour Sessions", own.duration_ms / 1000 + 48),
                    take("spotify:track:demolow2", "Low Tide - 2024 Remaster", "Vela", own.duration_ms / 1000 - 1),
                    take("youtube:demoaaaaaa3", "Low Tide [Lyrics]", "7clouds", own.duration_ms / 1000 + 9),
                ];
                let sounds = vec![take("soundcloud:demo7", "Low Tide (Slowed + Reverb)", "velamusic", own.duration_ms / 1000 + 61), take("soundcloud:demo8", "Vela - Low Tide", "velamusic", own.duration_ms / 1000)];
                let files = vec![take("local:demo9", "Low Tide", "Vela", own.duration_ms / 1000 + 3)];
                let youtube = !youtube::refused();
                let found = versions::Found { query: versions::release_of(&own).query(), versions: versions::merge(&own, None, songs, sounds, files, youtube), youtube_left_out: !youtube };
                let mut d = versions::Dialog::new(own);
                d.answered(0, Ok(found));
                self.versions = Some(d);
            }
            _ => {}
        }
        if crate::args::all().any(|a| a == "--save-to") {
            // "Save to" for the demo's song, as from the player bar's heart.
            self.open_save_to(ctx, Self::demo_tracks().remove(2), egui::Rect::from_center_size(egui::pos2(300.0, 659.0), egui::vec2(26.0, 26.0)));
        }
        if crate::args::all().any(|a| a == "--no-queue") {
            self.side = fluid::Side::Hidden;
        }
        // `--party`: a listening party to look at, hosted here, with friends in it who
        // aren't really there (nothing goes to the relay). `--party queue` opens on its
        // queue, where each song says who added it; `--party calm` has nobody knocking;
        // `--party member` is a friend's party, listened along in (see `demo_party`).
        if crate::args::all().any(|a| a == "--party") {
            let coming = self.player.as_ref().map(|p| p.state.locked().coming(6)).unwrap_or_default();
            crate::along::demo_party(coming.iter().map(|t| t.uri.clone()).collect());
            crate::party_chat::demo();
            let queue = crate::args::all().skip_while(|a| a != "--party").nth(1).as_deref() == Some("queue");
            (self.side, self.queue_drawer, self.side_party) = (fluid::Side::Expanded, true, !queue);
            // (`--party-chat`: on its chat, or on the rail, see `party_chat::demo`.)
            self.side_chat = crate::args::all().skip_while(|a| a != "--party-chat").nth(1).is_some_and(|how| !queue && !matches!(how.as_str(), "bubbles" | "party"));
            if crate::args::all().any(|a| a == "--party-rail") {
                (self.side, self.queue_drawer, self.side_party) = (fluid::Side::Minimized, false, false);
            }
        }
        // `--party-recap [rich|small|old|crowd] [past|mix]`: the recap of a made-up
        // party, as one shows when your time in it ends (see `party_log::demo_recap`);
        // `past` lists it in the party's view, under Past parties; `mix` opens its mix.
        if crate::args::all().any(|a| a == "--party-recap") {
            let words: Vec<String> = crate::args::all().skip_while(|a| a != "--party-recap").skip(1).take(2).take_while(|a| !a.starts_with("--")).collect();
            let has = |w: &str| words.iter().any(|a| a == w);
            let how = ["small", "old", "crowd"].into_iter().find(|w| has(w)).unwrap_or("rich");
            let songs = self.player.as_ref().map(|p| p.state.locked().queue.clone()).unwrap_or_default();
            crate::party_log::demo_recap(&songs, how, !has("past") && !has("mix"));
            if has("past") {
                (self.side, self.queue_drawer, self.side_party) = (fluid::Side::Expanded, true, true);
            }
            if has("mix") && let Some(r) = crate::party_log::past().first() {
                self.open(ctx, Nav::YouTube(crate::recap::mix_link(r.id())));
            }
        }
        // `--poster <recap|stats> <variant>`: a card's picture, saved, then the run
        // closes (see `poster::golden_start`).
        if crate::args::all().any(|a| a == "--poster") {
            let songs = self.player.as_ref().map(|p| p.state.locked().queue.clone()).unwrap_or_default();
            crate::poster::golden_start(&songs);
        }
        // `--fake-ask <name>` (any number of times): someone asking to listen along.
        let args: Vec<String> = crate::args::all().collect();
        for name in args.windows(2).filter(|w| w[0] == "--fake-ask").map(|w| &w[1]) {
            crate::along::fake_ask(name);
        }
        // `--fake-knock <song>`: waiting to be let into a friend's party.
        if let Some(song) = args.windows(2).find(|w| w[0] == "--fake-knock").map(|w| &w[1]) {
            crate::along::fake_knock(song);
        }
        // `--new-playlist`: the dialog that names one, open, to look at.
        if crate::args::all().any(|a| a == "--new-playlist") {
            self.dialog = Some(NameDialog { heading: "New playlist", text: String::new(), rename: None, with: Vec::new(), mix: None, just_opened: true });
        }
        if crate::args::all().any(|a| a == "--no-lyrics") {
            self.show_lyrics = false;
        }
        // `--side 1` or `--side 2` opens the side panel on For You or Recent.
        if let Some(tab) = crate::args::all().skip_while(|a| a != "--side").nth(1).and_then(|t| t.parse().ok()) {
            self.queue_tab = tab;
            self.queue_drawer = true;
            self.side_visit += 1;
        }
    }
}

/// What Spotify turning the saved sign-in down forgets: the refresh token, and the
/// playback session remembered with it (as signing out does). Kept, the next sign-in
/// (perhaps to another account) connected the player with the old account's session
/// first (`session::open`), while the rest of noobify went by the new one.
fn forget_turned_down_sign_in() {
    config::update(|c| c.refresh_token.clear());
    session::forget();
    let_go_of_spotify();
}

/// No Spotify account any more (signed out, its sign-in turned down, or none chosen).
fn let_go_of_spotify() {
    // (Nor the account's most played songs, kept for "On repeat".)
    lock(&SPOTIFY_TOP).clear();
}

/// Outcome message for `App::play_card`: plays the fetched tracks on success,
/// or reports an empty/error toast on failure.
fn play_card_msg(c: &Card, found: Result<Vec<Track>, String>, from: Option<jump::Source>) -> Msg {
    match found {
        Ok(mut tracks) if !tracks.is_empty() => {
            jump::tag(&mut tracks, from);
            Msg::PlayAll(tracks)
        }
        Ok(_) => Msg::Toast(format!("Nothing to play in {}", c.name)),
        Err(e) => Msg::Toast(e),
    }
}

/// Outcome message for `App::queue_card`: the songs to queue, or why there are none.
fn queue_card_msg(c: &Card, found: Result<Vec<Track>, String>, next: bool) -> Msg {
    match found {
        Ok(tracks) if !tracks.is_empty() => Msg::QueueAll(tracks, next, c.name.clone()),
        Ok(_) => Msg::Toast(format!("Nothing to queue in {}", c.name)),
        Err(e) => Msg::Toast(e),
    }
}

/// What the toast says of a whole list queued: how (see `views::queued_words`), what,
/// and how many songs that is.
fn queued_all_words(how: &str, name: &str, songs: usize) -> String {
    format!("{how} \u{b7} {name} \u{b7} {songs} {}", if songs == 1 { "song" } else { "songs" })
}

/// Outcome message for `App::find_album`: opens the found album page on success (from
/// the page it was asked on, in `visit`: see `Msg::Open`), or reports a not-found
/// toast on failure.
fn find_album_msg(track: &Track, found: Option<Track>, visit: u64) -> Msg {
    match found {
        Some(t) => Msg::Open(visit, Nav::Album(t.album_id)),
        None => Msg::Toast(format!("No album was found for {}", track.name)),
    }
}

#[cfg(test)]
mod turned_down_sign_in {
    /// Letting go of the account lets go of its most played songs too: the next
    /// account's "On repeat" isn't the last one's.
    #[test]
    fn letting_go_of_spotify_forgets_its_top_songs() {
        let song = super::Track { uri: "spotify:track:fake".into(), ..Default::default() };
        super::lock(&super::SPOTIFY_TOP).push(("medium_term", super::now_secs(), vec![song]));
        super::let_go_of_spotify();
        assert!(super::lock(&super::SPOTIFY_TOP).is_empty());
    }

    /// "On repeat" worked out over a stretch no longer picked is dropped, however late
    /// it arrives; the one for the stretch picked takes the row's one place.
    #[test]
    fn a_stale_on_repeat_is_dropped() {
        use super::stats::Window;
        let was = super::repeat_window();
        super::set_repeat_window(Window::Weeks4);
        let row = |w: Window, uri: &str| super::Section { row: super::HOME_ROW_REPEAT, repeat: Some(w), tracks: vec![super::Track { uri: uri.into(), ..Default::default() }], ..super::shelf("On repeat", super::Kind::YtVideo, Vec::new()) };
        assert!(super::repeat_is_current(Some(Window::Weeks4)) && super::repeat_is_current(None));
        assert!(!super::repeat_is_current(Some(Window::Months6)));
        let mut page = super::Page::default();
        super::put_section(&mut page, row(Window::Weeks4, "spotify:track:new"));
        super::put_section(&mut page, row(Window::Months6, "spotify:track:old"));
        super::put_section(&mut page, row(Window::Weeks4, "spotify:track:newer"));
        assert_eq!(page.sections.len(), 1);
        assert_eq!(page.sections[0].tracks[0].uri, "spotify:track:newer");
        super::set_repeat_window(was);
    }

    /// Spotify ending the sign-in leaves neither its token nor its session to connect
    /// with: the next sign-in starts afresh.
    #[test]
    fn a_turned_down_sign_in_forgets_its_session_too() {
        super::config::update(|c| {
            c.refresh_token = "fake-turned-down-token".into();
            c.spotify_session = r#"{"username":"fake-old-account"}"#.into();
        });
        super::forget_turned_down_sign_in();
        let cfg = super::config::load();
        assert!(cfg.refresh_token.is_empty() && cfg.spotify_session.is_empty());
    }
}

#[cfg(test)]
mod lyrics_msg_race_tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    /// A late `uri\u{1}vid` arrival after `voiced` returned to `None` (or switched to
    /// another video / song) must NOT hijack active record lyrics, while still caching
    /// cleanly in `lyric_kept` when `keep` is true.
    #[test]
    fn late_video_lyrics_arrival_never_hijacks_active_record_lyrics() {
        let uri = "spotify:track:race1";
        let vid = "vid12345678";
        let vkey = lyric_key(uri, Some(vid));
        let record_lines: Vec<lyrics::Line> = vec![(Some(1_000), "record line one".into())];
        let video_lines: Vec<lyrics::Line> = vec![(Some(14_000), "asr line one".into())];
        let mut shown = Some((uri.to_owned(), Some(record_lines.clone())));
        let mut heard: Vec<(u32, String)> = vec![(1_000, "record".into())];
        let mut lyric_at = 0usize;
        let mut asked: HashSet<String> = [vkey.clone()].into();
        let mut kept: VecDeque<(String, Vec<lyrics::Line>, Vec<(u32, String)>)> = VecDeque::new();
        let mut video_none: HashSet<String> = HashSet::new();

        // 1. Player returned to song audio (`voiced_id == None`): late video arrival must
        // NOT overwrite `shown` or `heard`, but caches in `kept`.
        let kept_ok = apply_lyrics_msg(
            Some(uri),
            None,
            vkey.clone(),
            video_lines.clone(),
            vec![(14_000, "asr".into())],
            true,
            &mut shown,
            &mut heard,
            &mut lyric_at,
            &mut asked,
            &mut kept,
            &mut video_none,
        );
        assert!(kept_ok);
        assert!(!asked.contains(&vkey));
        assert_eq!(shown, Some((uri.to_owned(), Some(record_lines.clone()))));
        assert_eq!(heard, vec![(1_000, "record".into())]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].0, vkey);

        // 2. Player switched to a different track: still does NOT hijack.
        let kept_ok = apply_lyrics_msg(
            Some("spotify:track:other"),
            Some(vid),
            vkey.clone(),
            video_lines.clone(),
            vec![(14_000, "asr".into())],
            true,
            &mut shown,
            &mut heard,
            &mut lyric_at,
            &mut asked,
            &mut kept,
            &mut video_none,
        );
        assert!(kept_ok);
        assert_eq!(shown, Some((uri.to_owned(), Some(record_lines.clone()))));

        // 3. Even while `voiced_id == Some(vid)`, if record lyrics are ALREADY timed,
        // late video-keyed lyrics do not overwrite timed record lyrics.
        let kept_ok = apply_lyrics_msg(
            Some(uri),
            Some(vid),
            vkey.clone(),
            video_lines.clone(),
            vec![(14_000, "asr".into())],
            true,
            &mut shown,
            &mut heard,
            &mut lyric_at,
            &mut asked,
            &mut kept,
            &mut video_none,
        );
        assert!(kept_ok);
        assert_eq!(shown, Some((uri.to_owned(), Some(record_lines))));

        // 4. When record lyrics are UNTIMED and player IS still voiced on `vid`, rescue
        // video lyrics take over cleanly.
        shown = Some((uri.to_owned(), Some(vec![(None, "plain line".into())])));
        let kept_ok = apply_lyrics_msg(
            Some(uri),
            Some(vid),
            vkey.clone(),
            video_lines.clone(),
            vec![(14_000, "asr".into())],
            true,
            &mut shown,
            &mut heard,
            &mut lyric_at,
            &mut asked,
            &mut kept,
            &mut video_none,
        );
        assert!(kept_ok);
        assert_eq!(shown, Some((vkey, Some(video_lines))));
        assert_eq!(heard, vec![(14_000, "asr".into())]);
    }

    /// Transient/failed (`keep == false`) empty video-caption lookups must NEVER poison
    /// `lyric_video_none`, whereas definitive empty (`keep == true`) entries are keyed
    /// per `(song, vid)` so a different `vid` is unaffected.
    #[test]
    fn transient_video_caption_failure_never_poisons_lyric_video_none() {
        let uri = "spotify:track:race2";
        let v1 = lyric_key(uri, Some("vidAAAAAAAA"));
        let v2 = lyric_key(uri, Some("vidBBBBBBBB"));
        let mut shown = Some((uri.to_owned(), Some(vec![(None, "plain".into())])));
        let mut heard = Vec::new();
        let mut lyric_at = 0usize;
        let mut asked: HashSet<String> = [v1.clone()].into();
        let mut kept = VecDeque::new();
        let mut video_none = HashSet::new();

        // Transient failure (`keep == false`): NOT added to `video_none`.
        let kept_ok = apply_lyrics_msg(Some(uri), Some("vidAAAAAAAA"), v1.clone(), Vec::new(), Vec::new(), false, &mut shown, &mut heard, &mut lyric_at, &mut asked, &mut kept, &mut video_none);
        assert!(!kept_ok);
        assert!(!video_none.contains(&v1), "transient failure must not poison lyric_video_none");

        // Definitive empty (`keep == true`): added only for `v1`, leaving `v2` clean.
        let kept_ok = apply_lyrics_msg(Some(uri), Some("vidAAAAAAAA"), v1.clone(), Vec::new(), Vec::new(), true, &mut shown, &mut heard, &mut lyric_at, &mut asked, &mut kept, &mut video_none);
        assert!(kept_ok);
        assert!(video_none.contains(&v1) && !video_none.contains(&v2));
    }
}

#[cfg(test)]
mod demo_crates {
    #[test]
    fn every_crate_is_listed_once_by_sound_and_once_by_place_with_its_cover() {
        for place in [false, true] {
            let sections = super::demo_crates(place, &|i| Some(format!("cover {i}")));
            let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
            assert_eq!(titles, if place { super::dig::REGIONS.to_vec() } else { super::dig::FAMILIES.to_vec() });
            let mut listed: Vec<(String, Option<String>)> = sections.iter().flat_map(|s| s.cards.iter().map(|c| (c.id.clone(), c.art.clone()))).collect();
            listed.sort();
            let mut all: Vec<(String, Option<String>)> = super::dig::CRATES.iter().enumerate().map(|(i, c)| (format!("crate:{}", c.name), Some(format!("cover {i}")))).collect();
            all.sort();
            assert_eq!(listed, all);
            assert!(sections.iter().all(|s| !s.shelf && !s.cards.is_empty()));
        }
    }
}

#[cfg(test)]
mod pasted_links {
    use super::{Nav, pasted};

    #[test]
    fn spotify_links_open_their_page() {
        let id = "37i9dQZF1DXcBWIGoYBM5M";
        assert!(matches!(pasted(&format!("https://open.spotify.com/playlist/{id}?si=abc123")), Some(Nav::Playlist(c)) if c.id == id && c.name.is_empty()));
        assert!(matches!(pasted(&format!("https://open.spotify.com/intl-de/album/{id}")), Some(Nav::Album(a)) if a == id));
        assert!(matches!(pasted(&format!("spotify:artist:{id}")), Some(Nav::Artist(c)) if c.id == id));
        assert!(matches!(pasted(&format!(" https://open.spotify.com/track/{id} ")), Some(Nav::Album(a)) if a == format!("track:{id}")));
        assert!(matches!(pasted("https://www.youtube.com/playlist?list=PL123"), Some(Nav::YouTube(_))));
        assert!(matches!(pasted("https://soundcloud.com/someone/sets/a-set"), Some(Nav::YouTube(_))));
        // Words, and links that only look like one, are searched for.
        for text in ["daft punk", "https://open.spotify.com/playlist/short", "https://open.spotify.com/show/37i9dQZF1DXcBWIGoYBM5M", "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M/../x"] {
            assert!(pasted(text).is_none(), "{text}");
        }
    }
}

#[cfg(test)]
mod link_tests {
    use super::{Nav, pasted};

    #[test]
    fn playlist_links_from_each_service_open() {
        let is_yt = |t: &str| matches!(pasted(t), Some(Nav::YouTube(_)));
        // YouTube: a playlist, one on YouTube Music, a video in a playlist, a short link.
        assert!(is_yt("https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"));
        assert!(is_yt("https://music.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"));
        assert!(is_yt("https://youtu.be/dQw4w9WgXcQ?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"));
        // SoundCloud: a set, and a phone's short link.
        assert!(is_yt("https://soundcloud.com/someone/sets/some-set"));
        assert!(is_yt("https://on.soundcloud.com/abc123"));
        // Spotify: a link with a language and a share code, its uri, and a phone's short link.
        assert!(matches!(pasted("https://open.spotify.com/intl-de/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc"), Some(Nav::Playlist(c)) if c.id == "37i9dQZF1DXcBWIGoYBM5M"));
        assert!(matches!(pasted("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M"), Some(Nav::Playlist(_))));
        assert!(is_yt("https://spotify.link/ZcYhXRbPbBb"));
        assert!(super::short_spotify("https://spoti.fi/3abcDEF") && super::short_spotify("https://SPOTIFY.link/ZcYhXRbPbBb"));
        // Only the host counts: one named in another site's path or query is not a share link.
        for not in ["https://evil.example/?x=spotify.link/", "https://evil.example/spotify.link/ZcYhXRbPbBb", "https://spotify.link.evil.example/ZcYhXRbPbBb", "https://evil.example@spotify.link.evil.example/x", "https://user@spotify.link/ZcYhXRbPbBb", "http://spotify.link/ZcYhXRbPbBb", "https://spotify.link/", "spotify.link/ZcYhXRbPbBb"] {
            assert!(!super::short_spotify(not), "{not}");
        }
        assert!(pasted("just some words").is_none());
    }
}

#[cfg(test)]
mod artist_link_tests {
    use super::{ArtistRef, Card, Nav, Track, artist_page, keeps, page_key};

    #[test]
    fn an_uploads_artist_who_put_it_up_opens_their_channel() {
        // The song in the report: a YouTube upload whose artist is its channel.
        let link = "https://www.youtube.com/channel/UCq4EQ23BlIg0vRf4hG9YqZw";
        let upload = Track { uri: "youtube:_ZUwO-8DNFA".into(), name: "ukg into dreaming♡".into(), artists: "zerofourtwozero".into(), channel: link.into(), ..Default::default() };
        let Nav::Artist(ArtistRef::Channel(c)) = artist_page(&upload) else { panic!("an upload's channel opens") };
        assert_eq!((c.id.as_str(), c.name.as_str()), (link, "zerofourtwozero"));
        // Kept as other pages are, by where the channel is.
        assert!(keeps(&Nav::Artist(ArtistRef::Channel(c.clone()))) && page_key(&Nav::Artist(ArtistRef::Channel(c.clone()))).is_some_and(|k| k.starts_with("channel-")));
        // A song with an artist of its own opens theirs, by id or by name, as before.
        let song = Track { uri: "spotify:track:x".into(), artists: "Odyssey, Someone".into(), artist_id: "abc".into(), ..Default::default() };
        assert!(matches!(artist_page(&song), Nav::Artist(a) if a.id == "abc" && a.name == "Odyssey"));
        let known = Track { artists: "Juice WRLD".into(), uploader: "Lyrical Lemonade".into(), ..upload };
        assert!(matches!(artist_page(&known), Nav::Artist(a) if a.id.is_empty() && a.name == "Juice WRLD"));
    }

    /// An artist's page is opened by one typed ref, which says how the artist is known:
    /// by Spotify's id or the catalogue's, by their channel, or by name alone as a file,
    /// a Discogs record or an upload credits them. A channel's page and an artist's are
    /// never taken for each other, and only one known by id or channel is kept.
    #[test]
    fn an_artist_s_page_is_opened_by_how_the_artist_is_known() {
        use super::{promoted, same_page, seed_page, kept_label, Page};
        let of = |t: Track| match artist_page(&t) {
            Nav::Artist(r) => r,
            _ => panic!("an artist's page"),
        };
        let song = |uri: &str, artist_id: &str| Track { uri: uri.into(), artists: "Vela".into(), artist_id: artist_id.into(), ..Default::default() };
        assert!(matches!(of(song("spotify:track:x", "4MCBfE4596Uoi2O4DtmEMz")), ArtistRef::Spotify(c) if c.id == "4MCBfE4596Uoi2O4DtmEMz" && c.name == "Vela"));
        assert!(matches!(of(song("deezer:track:1", "deezer:artist:9")), ArtistRef::Catalogue(c) if c.id == "deezer:artist:9"));
        assert!(matches!(of(song("discogs:123-0", "")), ArtistRef::Discogs(c) if c.id.is_empty() && c.name == "Vela"));
        assert!(matches!(of(song("spotify:track:y", "")), ArtistRef::ByName(c) if c.name == "Vela"));
        assert!(crate::local::is_local("local:abc") && matches!(of(song("local:abc", "")), ArtistRef::Local(c) if c.name == "Vela"));
        assert!(matches!(of(Track { channel: "https://www.youtube.com/@vela".into(), ..song("youtube:abcdefghijk", "") }), ArtistRef::Channel(c) if c.id == "https://www.youtube.com/@vela"));
        // A card's: by its id, or by its link.
        let card = |id: &str| Card { id: id.into(), name: "Vela".into(), ..Default::default() };
        assert!(matches!(super::nav_for(super::Kind::Artist, &card("abc")), Nav::Artist(ArtistRef::Spotify(_))));
        assert!(matches!(super::nav_for(super::Kind::Artist, &card("deezer:artist:9")), Nav::Artist(ArtistRef::Catalogue(_))));
        assert!(matches!(super::nav_for(super::Kind::Artist, &card("https://soundcloud.com/vela")), Nav::Artist(ArtistRef::Channel(_))));
        assert!(matches!(Nav::artist(card("")), Nav::Artist(ArtistRef::ByName(_))));
        // Named: every ref with no id but a channel; found, the page is theirs by id.
        let by_name = [ArtistRef::Discogs(card("")), ArtistRef::Local(card("")), ArtistRef::ByName(card(""))];
        for r in &by_name {
            assert!(r.named() && !r.channel() && !keeps(&Nav::Artist(r.clone())) && page_key(&Nav::Artist(r.clone())).is_none());
            assert!(matches!(promoted(&Nav::Artist(r.clone()), &card("abc")), Some(Nav::Artist(ArtistRef::Spotify(c))) if c.id == "abc" && c.sub == "Artist"));
            assert_eq!(seed_page(&Nav::Artist(r.clone()), None).label, "artist");
        }
        let channel = ArtistRef::Channel(card(""));
        assert!(!channel.named() && channel.channel() && promoted(&Nav::Artist(channel.clone()), &card("abc")).is_none());
        assert!(!ArtistRef::Spotify(card("abc")).named() && !ArtistRef::Catalogue(card("deezer:artist:9")).named());
        // A channel and an artist of one id are two pages, kept apart and labelled apart.
        let (a, c) = (Nav::artist(card("x")), Nav::channel(card("x")));
        assert!(same_page(&a, &a) && same_page(&c, &c) && !same_page(&a, &c) && !same_page(&c, &a));
        assert!(page_key(&a).as_deref() == Some("artist-x") && page_key(&c).is_some_and(|k| k.starts_with("channel-")));
        assert_eq!((kept_label(Some(&a), &Page::default()), kept_label(Some(&c), &Page::default())), ("artist", "channel"));
        assert_eq!((seed_page(&a, None).label, seed_page(&c, None).label), ("artist", "channel"));
        // No page is a channel's but by this ref.
        let code = include_str!("main.rs");
        assert!(!code[..code.find("mod artist_link_tests").unwrap()].contains("Nav::Channel"));
        assert!(!include_str!("views.rs").contains("Nav::Channel") && !include_str!("stats.rs").contains("Nav::Channel"));
    }

    /// A credit known only as words is never cut at its first comma: the whole of it
    /// goes to the page, which reads it whole first, then shorter, then as a channel's
    /// name. "Tyler, The Creator" was "Tyler", and "Drake & 21 Savage" nobody.
    #[test]
    fn a_credit_by_name_is_read_whole_then_shorter_then_as_a_channel() {
        let by = |artists: &str| match artist_page(&Track { uri: "file:x".into(), artists: artists.into(), ..Default::default() }) {
            Nav::Artist(c) => c.into_card().name,
            _ => panic!("a file's artist opens by name"),
        };
        assert_eq!(by("Tyler, The Creator"), "Tyler, The Creator");
        assert_eq!(by("Earth, Wind & Fire"), "Earth, Wind & Fire");
        // By id, the name is the credit's own, commas and all.
        let song = Track { uri: "spotify:track:x".into(), artists: "Tyler, The Creator, Kali Uchis".into(), artist_id: "t1".into(), credits: vec![("Tyler, The Creator".into(), "t1".into()), ("Kali Uchis".into(), "k1".into())], ..Default::default() };
        assert!(matches!(artist_page(&song), Nav::Artist(a) if a.id == "t1" && a.name == "Tyler, The Creator"));
        // What is asked for, in order, when only `known` exist.
        let found = |credit: &str, known: &[&str]| {
            let asked = std::cell::RefCell::new(Vec::new());
            let got = super::named_in(credit, |name| {
                asked.borrow_mut().push(name.to_owned());
                known.contains(&name).then(|| Card { id: format!("id of {name}"), name: name.to_owned(), ..Default::default() })
            });
            (got.map(|c| c.name), asked.into_inner())
        };
        assert_eq!(found("Tyler, The Creator", &["Tyler", "Tyler, The Creator"]).0.as_deref(), Some("Tyler, The Creator"));
        assert_eq!(found("Earth, Wind & Fire", &["Earth", "Earth, Wind & Fire"]).0.as_deref(), Some("Earth, Wind & Fire"));
        assert_eq!(found("Drake & 21 Savage", &["Drake", "21 Savage"]).0.as_deref(), Some("Drake"));
        assert_eq!(found("Kendrick Lamar feat. SZA", &["Kendrick Lamar", "SZA"]).0.as_deref(), Some("Kendrick Lamar"));
        assert_eq!(found("Kid Francescoli, Julia Minkin", &["Kid Francescoli", "Julia Minkin"]).0.as_deref(), Some("Kid Francescoli"));
        // A channel's name is the artist's, but only after the name as written.
        assert_eq!(found("DrakeVEVO", &["Drake"]), (Some("Drake".to_owned()), vec!["DrakeVEVO".to_owned(), "Drake".to_owned()]));
        assert_eq!(found("Drake - Topic", &["Drake"]).0.as_deref(), Some("Drake"));
        assert_eq!(found("DrakeVEVO", &["Drake", "DrakeVEVO"]).0.as_deref(), Some("DrakeVEVO"));
        assert_eq!(found("Nobody Known", &["Drake"]).0, None);
    }

    /// One of the catalogue's songs on a card opens its album as an album (kept, played
    /// from as one, no cover on every row), not as a pasted link; a video, a playlist
    /// and a Discogs song's card open as they did.
    #[test]
    fn a_catalogue_songs_card_opens_its_album_as_an_album() {
        use super::{Kind, nav_for};
        let card = |id: &str| Card { id: id.into(), ..Default::default() };
        let Nav::Album(id) = nav_for(Kind::YtVideo, &card("deezer:3135556")) else { panic!("its album opens") };
        assert_eq!(id, "track:deezer:3135556");
        assert!(keeps(&Nav::Album(id.clone())) && page_key(&Nav::Album(id.clone())).is_some());
        // Played from, it is an album, opened again the same way.
        let page = super::Page { label: "album", title: "Discovery".into(), ..Default::default() };
        let Some((kind, again)) = super::source_of(&Nav::Album(id.clone()), &page) else { panic!("an album is played from") };
        assert!(kind == Kind::Album && matches!(nav_for(kind, &again), Nav::Album(a) if a == id));
        for other in ["youtube:dQw4w9WgXcQ", "https://www.youtube.com/watch?v=dQw4w9WgXcQ", "discogs:249504-0", "soundcloud:123"] {
            assert!(matches!(nav_for(Kind::YtVideo, &card(other)), Nav::YouTube(u) if u == other), "{other}");
        }
        assert!(matches!(nav_for(Kind::YtList, &card("deezer:1")), Nav::YouTube(_)));
        // What is SoundCloud's is said to be, and has none of YouTube's rows under it.
        for (link, sound) in [("https://soundcloud.com/flume/sets/skin", true), ("https://on.soundcloud.com/abc123", true), ("https://m.soundcloud.com/flume/x", true), ("https://www.youtube.com/playlist?list=PL1", false), ("https://youtu.be/dQw4w9WgXcQ", false), ("https://evil.com/soundcloud.com/x", false), ("crate:Amapiano", false), ("soundcloud.com/flume", false)] {
            assert_eq!(crate::youtube::is_sound_link(link), sound, "{link}");
        }
    }

    /// The cards this branch keeps in Jump back in and on Home for pages that are not
    /// Spotify's (a catalogue song's album, a Discogs release, a channel) are played
    /// from where they are, never asked of Spotify ("Sign in to Spotify to play this").
    #[test]
    fn cards_of_pages_that_arent_spotifys_are_never_played_from_spotify() {
        use super::{Behind, Kind, Page, behind, nav_for, source_of};
        assert_eq!(behind(Kind::Album, "discogs:249504-0"), Behind::Release);
        assert_eq!(behind(Kind::Album, "track:deezer:3135556"), Behind::SongsAlbum("deezer:3135556"));
        assert_eq!(behind(Kind::Artist, "https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ"), Behind::Channel);
        assert_eq!(behind(Kind::Artist, "https://soundcloud.com/flume"), Behind::Channel);
        // Spotify's own, the catalogue's by id, and every other kind: as before.
        for (kind, id) in [(Kind::Album, "4aawyAB9vmqN3uQ7FjRGTy"), (Kind::Album, "track:4aawyAB9vmqN3uQ7FjRGTy"), (Kind::Album, "deezer:302127"), (Kind::Artist, "3TVXtAsR1Inumwj472S9r4"), (Kind::Artist, "deezer:27"), (Kind::Artist, "discogs:1-0"), (Kind::YtList, "https://www.youtube.com/playlist?list=PL1"), (Kind::Playlist, "discogs:1-0"), (Kind::YtVideo, "track:deezer:1")] {
            assert_eq!(behind(kind, id), Behind::Other, "{id}");
        }
        // What the pages themselves write to history plays back.
        let page = Page { label: "album", title: "Discovery".into(), link: "https://soundcloud.com/flume".into(), ..Default::default() };
        let card = |id: &str| Card { id: id.into(), ..Default::default() };
        let discogs_song = Track { uri: "discogs:249504-3".into(), album_id: "discogs:249504-0".into(), ..Default::default() };
        let written = [
            (nav_for(Kind::YtVideo, &card("deezer:3135556")), Behind::SongsAlbum("deezer:3135556")),
            (nav_for(Kind::Album, &card(&discogs_song.album_id)), Behind::Release),
            (Nav::channel(card("https://soundcloud.com/flume")), Behind::Channel),
        ];
        for (nav, from) in written {
            let (kind, kept) = source_of(&nav, &page).expect("played from, it is kept");
            assert_eq!(behind(kind, &kept.id), from, "{}", kept.id);
            // (As it comes back from history.json.)
            let back: Card = serde_json::from_str(&serde_json::to_string(&kept).unwrap()).unwrap();
            assert_eq!(behind(kind, &back.id), from);
        }
    }

    /// An artist opened by name from a stats card (who may be a channel, a SoundCloud
    /// profile or a file's artist, with no entry anywhere) opens a search when nobody is
    /// found, only for the page that asked; any other by-name page still says so.
    #[test]
    fn a_stats_cards_artist_nobody_is_found_for_opens_a_search() {
        use super::{instead_wanted, or_search};
        let Nav::Artist(asked) = crate::stats_card::artist_nav("zerofourtwozero") else { panic!("an artist's page, by name") };
        assert!(asked.id.is_empty() && matches!(or_search(&asked), Some(Nav::Search(q)) if q == "zerofourtwozero"));
        // A file's or an upload's artist link: no search in its place.
        let Nav::Artist(plain) = artist_page(&Track { uri: "file:x".into(), artists: "Nobody Known".into(), ..Default::default() }) else { panic!() };
        assert!(or_search(&plain).is_none());
        assert!(or_search(&Card { id: "abc".into(), ..asked.card().clone() }).is_none() && or_search(&Card { name: " ".into(), ..asked.card().clone() }).is_none());
        // Found, the page is an artist's as any other (the mark is gone).
        let found = Card { id: "abc".into(), name: "Zero".into(), ..Default::default() };
        assert!(matches!(super::promoted(&Nav::Artist(asked), &found), Some(Nav::Artist(c)) if c.sub == "Artist"));
        // Only the load still on screen is replaced.
        assert!(instead_wanted(7, 7, 7) && !instead_wanted(7, 8, 8) && !instead_wanted(7, 7, 8) && !instead_wanted(7, 8, 7));
    }

    /// A pasted channel or profile link opens their page (Follow, radio, their artist),
    /// by one address whatever tab or spelling was pasted; a playlist, a set, a video
    /// and a short link open as they always did.
    #[test]
    fn a_pasted_channel_or_profile_link_opens_their_page() {
        let channel = |text: &str| match super::pasted(text) {
            Some(Nav::Artist(ArtistRef::Channel(c))) => Some(c.id),
            _ => None,
        };
        for (pasted, link) in [
            ("https://www.youtube.com/@Drake", "https://www.youtube.com/@Drake"),
            ("youtube.com/@Drake/videos", "https://www.youtube.com/@Drake"),
            ("https://m.youtube.com/@Drake/featured?si=abc", "https://www.youtube.com/@Drake"),
            ("https://www.youtube.com/@Drake/Videos", "https://www.youtube.com/@Drake"),
            ("https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ/STREAMS", "https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ"),
            ("https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ", "https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ"),
            ("https://www.youtube.com/c/DrakeOfficial/", "https://www.youtube.com/c/DrakeOfficial"),
            ("https://www.youtube.com/user/DrakeVEVO", "https://www.youtube.com/user/DrakeVEVO"),
            ("https://soundcloud.com/flume", "https://soundcloud.com/flume"),
            ("soundcloud.com/Flume/", "https://soundcloud.com/flume"),
            ("https://m.soundcloud.com/flume/tracks?ref=x", "https://soundcloud.com/flume"),
        ] {
            assert_eq!(channel(pasted).as_deref(), Some(link), "{pasted}");
            // (And it is a page kept and opened again as any channel's.)
            assert!(keeps(&Nav::channel(Card { id: link.into(), ..Default::default() })));
        }
        for list in [
            "https://www.youtube.com/playlist?list=PL123",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/@Drake?list=PL123",
            "https://www.youtube.com/@Drake/videos/more",
            "https://www.youtube.com/results?search_query=drake",
            "https://www.youtube.com/channel/notachannel",
            "https://music.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://soundcloud.com/flume/sets/skin",
            "https://soundcloud.com/flume/never-be-like-you",
            "https://soundcloud.com/discover",
            "https://soundcloud.com/search?q=flume",
            "https://on.soundcloud.com/abc123",
        ] {
            assert!(matches!(super::pasted(list), Some(Nav::YouTube(l)) if l == list), "{list}");
        }
        assert!(crate::youtube::channel_at("https://evil.com/?youtube.com/@Drake").is_none() && crate::youtube::channel_at("@Drake").is_none());
    }

    /// A channel's page put together with an artist's entry is that artist's page:
    /// its kept copy comes back as one, and playing from either kind of channel page
    /// is playing from an artist (Jump back in), opened again by the channel's link.
    #[test]
    fn a_channels_page_is_an_artists_kept_and_played_from() {
        use super::{Kind, Page, kept_label, source_of};
        let link = "https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ";
        let nav = Nav::channel(Card { id: link.into(), name: "DrakeVEVO".into(), ..Default::default() });
        let member = |rank: u8, page: &str| crate::kinship::Member { id: crate::kinship::kin_id(page), page: page.into(), name: "Drake".into(), rank, ..Default::default() };
        let plain = Page { title: "DrakeVEVO".into(), link: link.into(), ..Default::default() };
        let merged = Page { title: "Drake".into(), kin: vec![member(0, "3TVXtAsR1Inumwj472S9r4")], ..plain.clone() };
        let with_topic = Page { kin: vec![member(4, "https://www.youtube.com/channel/UCtopic")], ..plain.clone() };
        assert_eq!((kept_label(Some(&nav), &plain), kept_label(Some(&nav), &merged), kept_label(Some(&nav), &with_topic)), ("channel", "artist", "channel"));
        assert_eq!((kept_label(Some(&Nav::artist(Card::default())), &plain), kept_label(Some(&Nav::Album("x".into())), &plain), kept_label(Some(&Nav::Home), &plain)), ("artist", "album", ""));
        for page in [&plain, &merged] {
            let Some((kind, card)) = source_of(&nav, page) else { panic!("a channel's page is played from") };
            assert!(kind == Kind::Artist && card.id == link && card.name == page.title);
            assert!(matches!(super::nav_for(kind, &card), Nav::Artist(ArtistRef::Channel(c)) if c.id == link));
        }
        // Before the page has said its link (opened from an upload), there is nothing to open again.
        assert!(source_of(&Nav::channel(Card { id: "youtube:abcdefghijk".into(), ..Default::default() }), &Page::default()).is_none());
        // An artist by name alone has no id to come back by; one found does.
        assert!(source_of(&Nav::artist(Card { name: "Drake".into(), ..Default::default() }), &merged).is_none());
        assert!(source_of(&Nav::artist(Card { id: "abc".into(), ..Default::default() }), &merged).is_some_and(|(k, c)| k == Kind::Artist && c.id == "abc"));
    }

    /// A page opened by an artist's name alone is theirs by id once the loader has
    /// found them: kept, pinned, followed and highlighted as any artist's. Before
    /// that it has no key; no other page is ever renamed by the answer.
    #[test]
    fn an_artist_opened_by_name_becomes_theirs_by_id_once_found() {
        let named = Nav::artist(Card { name: "juice wrld".into(), ..Default::default() });
        assert!(page_key(&named).is_none() && !keeps(&named));
        let found = Card { id: "4MCBfE4596Uoi2O4DtmEMz".into(), name: "Juice WRLD".into(), ..Default::default() };
        let Some(Nav::Artist(c)) = super::promoted(&named, &found) else { panic!("the page takes the id found") };
        assert_eq!((c.id.as_str(), c.name.as_str(), c.sub.as_str()), ("4MCBfE4596Uoi2O4DtmEMz", "Juice WRLD", "Artist"));
        assert!(keeps(&Nav::Artist(c.clone())) && page_key(&Nav::Artist(c.clone())).as_deref() == Some("artist-4MCBfE4596Uoi2O4DtmEMz"));
        // One with its id, another kind of page, or an answer with no id: left alone.
        assert!(super::promoted(&Nav::Artist(c), &found).is_none());
        assert!(super::promoted(&Nav::channel(Card::default()), &found).is_none() && super::promoted(&Nav::Home, &found).is_none());
        assert!(super::promoted(&named, &Card { name: "Juice WRLD".into(), ..Default::default() }).is_none());
    }

    /// A channel or SoundCloud profile followed is listed as an artist and opens its
    /// own page from the library; its radio is an artist's, seeded by its link.
    #[test]
    fn a_followed_channel_opens_its_page_and_has_an_artist_radio() {
        for link in ["https://www.youtube.com/@zerofourtwozero", "https://soundcloud.com/someone"] {
            let card = Card { id: link.into(), name: "zerofourtwozero".into(), sub: "YouTube channel".into(), ..Default::default() };
            assert!(matches!(super::nav_for(super::Kind::Artist, &card), Nav::Artist(ArtistRef::Channel(c)) if c.id == link));
            let station = super::artist_radio(link, "zerofourtwozero", None);
            assert_eq!(station.id, link);
            assert!(matches!(crate::radio::seed_of(&station), crate::radio::Seed::Artist(id, name) if id == link && name == "zerofourtwozero"));
        }
        // A Spotify artist's, as before.
        assert_eq!(super::artist_radio("4QQgXkCYTt3BlENzhyNETg", "Earth, Wind & Fire", None).id, "spotify:artist:4QQgXkCYTt3BlENzhyNETg");
    }
}

/// The catalogue's artist page and an artist card's songs, answered by kept answers
/// (a test's own, see `youtube::kept`) and counted by the requests that came to
/// Deezer's gate (see `limits::wanted`): a request not kept fails in the tests, as one
/// that times out, is refused or finds the catalogue offline does.
#[cfg(test)]
mod catalogue_artist_songs {
    use super::{Card, Page, catalogue_artist, mirror};
    use serde_json::{Value, json};

    /// Keeps `answer` as the catalogue's to `path`, for this run.
    fn keep(path: &str, answer: Value) {
        crate::youtube::kept_anew(&format!("deezer {path}"), |_: &Value| false, || answer);
    }
    /// An artist `n` with one album, its song "Intro", and kept answers for all but
    /// the best known songs (`top`: kept as given when there is one) and those like them.
    fn artist(n: u64, top: Option<Value>) -> Card {
        keep(&format!("artist/{n}"), json!({"id": n, "name": "Paint The Town Red", "nb_fan": 120}));
        keep(&format!("artist/{n}/albums?limit=100"), json!({"data": [{"id": n * 10, "title": "The Grand Entry", "record_type": "album", "release_date": "2019-03-30", "artist": {"id": n, "name": "Paint The Town Red"}}]}));
        keep(&format!("album/{}", n * 10), json!({"id": n * 10, "title": "The Grand Entry", "tracks": {"data": [{"id": n * 10 + 1, "title": "Intro", "duration": 62, "artist": {"id": n, "name": "Paint The Town Red"}}]}}));
        for count in [10, 20] {
            if let Some(top) = &top {
                keep(&format!("artist/{n}/top?limit={count}"), top.clone());
            }
        }
        Card { id: format!("deezer:{n}"), name: "Paint The Town Red".into(), ..Default::default() }
    }
    /// Runs `f` as a run of its own: what it came to, and how many requests came to
    /// Deezer's gate.
    fn counted<R>(f: impl FnOnce() -> R) -> (R, usize) {
        let run = crate::dig::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let out = f();
            (out, crate::limits::wanted("Deezer").iter().map(|w| w.1).sum())
        })
    }
    fn page_of(c: &Card) -> Page {
        let mut page = Page::default();
        let done = catalogue_artist(c, 1, &mut |m| mirror(&mut page, &m), &|| true);
        assert!(done.is_ok());
        page
    }
    fn names(t: &[crate::api::Track]) -> Vec<&str> {
        t.iter().map(|t| t.name.as_str()).collect()
    }

    /// The catalogue not answering for the best known songs (no answer kept: the test's
    /// request fails): the page asks for them twice, as it always did, and for those
    /// like them, and for no album; no songs, none said to be the newest release's.
    /// The card asks for them once and for nothing else.
    #[test]
    fn no_answer_for_the_best_known_asks_for_no_album() {
        let (page, asked) = counted(|| page_of(&artist(91_000_001, None)));
        assert!(page.tracks.is_empty() && !page.newest);
        assert_eq!(page.title, "Paint The Town Red");
        // The best known twice, those like them once.
        assert_eq!(asked, 3);
        let (songs, asked) = counted(|| crate::catalog::songs_of(&artist(91_000_002, None).id, 20));
        assert!(songs.is_empty());
        assert_eq!(asked, 1);
    }

    /// The catalogue answering that there are none: the newest release's songs, said
    /// to be that; the best known asked for once, the album's songs kept (asked for
    /// once otherwise), those like them asked for.
    #[test]
    fn none_best_known_gives_the_newest_release() {
        let (page, asked) = counted(|| page_of(&artist(91_000_003, Some(json!({"data": [], "total": 0})))));
        assert!(page.newest && names(&page.tracks) == ["Intro"]);
        assert_eq!(asked, 1);
        let (songs, asked) = counted(|| crate::catalog::songs_of(&artist(91_000_004, Some(json!({"data": [], "total": 0}))).id, 20));
        assert_eq!((names(&songs), asked), (vec!["Intro"], 0));
    }

    /// An artist with best known songs: those, asked for once, no album asked for.
    #[test]
    fn best_known_songs_ask_for_no_album() {
        let top = |n: u64| json!({"data": [{"id": n * 10 + 7, "title": "Rez Life", "duration": 255, "artist": {"id": n, "name": "Paint The Town Red"}, "album": {"id": n * 10, "title": "The Grand Entry"}}]});
        let (page, asked) = counted(|| page_of(&artist(91_000_005, Some(top(91_000_005)))));
        assert!(!page.newest && names(&page.tracks) == ["Rez Life"]);
        assert_eq!(asked, 1);
        let (songs, asked) = counted(|| crate::catalog::songs_of(&artist(91_000_006, Some(top(91_000_006))).id, 20));
        assert_eq!((names(&songs), asked), (vec!["Rez Life"], 0));
    }
}

#[cfg(test)]
mod kin_pages {
    use super::{Card, Kind, Page, Section, Track, assemble, shelf};
    use crate::kinship::{self, Book, Member};

    const CHANNEL: &str = "https://www.youtube.com/channel/UCbloom";
    const SPOTIFY: &str = "4Z8W4fKeB5YxbusRsdQVPb";

    fn rec(name: &str, ms: u32) -> Track {
        Track { uri: format!("spotify:track:{name}"), name: name.into(), artists: "Bloom".into(), credits: vec![("Bloom".into(), SPOTIFY.into())], duration_ms: ms, ..Default::default() }
    }
    fn upload(id: &str, name: &str, channel: &str, ms: u32) -> Track {
        Track { uri: format!("youtube:{id:_<11}"), name: name.into(), artists: channel.into(), duration_ms: ms, ..Default::default() }
    }
    fn member(id: &str, rank: u8) -> Member {
        Member { id: kinship::kin_id(id), page: id.into(), name: "Bloom".into(), rank, ..Default::default() }
    }
    fn page(label: &'static str, title: &str, sub: &str, tracks: Vec<Track>, rows: &[&str]) -> Page {
        let sections: Vec<Section> = rows.iter().map(|r| shelf(r, Kind::Album, vec![Card { id: format!("{title} {r}"), ..Default::default() }])).collect();
        Page { label, title: title.into(), sub: sub.into(), art: Some(format!("{title}.jpg")), tracks, sections, ..Default::default() }
    }
    fn titles(p: &Page) -> Vec<&str> {
        p.sections.iter().map(|s| s.title.as_str()).collect()
    }

    /// Opened by a channel, the page is the artist's: Spotify's header, no banner,
    /// Popular from Spotify topped up with the Topic channel's other songs, then the
    /// releases, the channels' uploads, SoundCloud's, the radio, fans also like.
    #[test]
    fn one_artists_page_is_put_together_in_order_each_song_once() {
        let spotify = page("artist", "Bloom", "Since 2014 \u{b7} 3 albums", vec![rec("Glass River", 200_000), rec("Northbound", 180_000)], &["Albums", "Singles and EPs", "Radio", "Fans also like"]);
        let deezer = page("artist", "BLOOM", "Since 2014 \u{b7} 1,200 followers", vec![rec("Paper Moons", 1)], &["Albums", "Radio"]);
        let topic = page("channel", "Bloom - Topic", "YouTube channel", vec![upload("t1", "Northbound", "Bloom - Topic", 181_000), upload("t2", "Hollow Bells", "Bloom - Topic", 1)], &[]);
        let mut channel = page("channel", "Bloom Official", "YouTube channel \u{b7} 90 subscribers", vec![upload("v1", "Bloom - Glass River (Official Video)", "Bloom Official", 1), upload("t2", "Hollow Bells", "Bloom - Topic", 1)], &[]);
        (channel.banner, channel.link) = (Some("banner.jpg".into()), CHANNEL.into());
        let sound = page("channel", "bloom", "SoundCloud", vec![Track { uri: "soundcloud:1".into(), name: "Demo".into(), ..Default::default() }], &[]);
        let parts = vec![(member(SPOTIFY, 0), spotify), (member("deezer:7", 1), deezer), (member("https://www.youtube.com/channel/UCt", 4), topic), (member(CHANNEL, 5), channel), (member("https://soundcloud.com/bloom", 6), sound)];
        let p = assemble(CHANNEL, parts.clone());
        assert_eq!((p.label, p.title.as_str(), p.art.as_deref(), p.banner.as_deref()), ("artist", "Bloom", Some("Bloom.jpg"), None));
        assert_eq!(p.sub, "Since 2014 \u{b7} 3 albums \u{b7} 1,200 followers");
        // Topic's "Northbound" is Spotify's: once.
        assert_eq!(p.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Glass River", "Northbound", "Hollow Bells"]);
        assert_eq!(titles(&p), ["Albums", "Singles and EPs", "Videos", "On SoundCloud", "Radio", "Fans also like"]);
        // The channel's video, not the Topic upload already among the songs.
        assert_eq!(p.sections[2].cards.len(), 1);
        // Followed and opened by the channel's own link still; the rest listed for the menu.
        assert_eq!(p.link, CHANNEL);
        assert_eq!(p.kin.iter().map(|m| m.rank).collect::<Vec<_>>(), [0, 1, 4, 6]);

        // Spotify's entry without albums or best known songs: the catalogue's.
        let mut bare = parts.clone();
        bare[0].1.tracks.clear();
        bare[0].1.sections.retain(|s| s.title != "Albums");
        let p = assemble(&kinship::kin_id(SPOTIFY), bare);
        assert_eq!(p.tracks[0].name, "Paper Moons");
        assert_eq!(p.sections[0].cards[0].id, "BLOOM Albums");
        assert_eq!(p.sections[1].title, "Singles and EPs");
        assert!(!p.newest);
    }

    /// The catalogue's songs of an artist's newest release (none best known) stay
    /// said to be that on the page put together, and only where they are its songs.
    #[test]
    fn songs_of_the_newest_release_stay_so_when_put_together() {
        let spotify = page("artist", "Bloom", "Since 2014", Vec::new(), &["Albums"]);
        let deezer = Page { newest: true, ..page("artist", "BLOOM", "1,200 followers", vec![rec("Intro", 1)], &["Albums"]) };
        let p = assemble(&kinship::kin_id(SPOTIFY), vec![(member(SPOTIFY, 0), spotify.clone()), (member("deezer:7", 1), deezer.clone())]);
        assert!(p.newest && p.tracks[0].name == "Intro");
        // Spotify's best known come first, and are best known.
        let spotify = Page { tracks: vec![rec("Glass River", 1)], ..spotify };
        let p = assemble(&kinship::kin_id(SPOTIFY), vec![(member(SPOTIFY, 0), spotify), (member("deezer:7", 1), deezer)]);
        assert!(!p.newest && p.tracks[0].name == "Glass River");
    }

    /// The catalogue's artist page and an artist card's play button take their songs
    /// through `catalog::top_or_newest` (the page while it is still wanted); the
    /// artist's page sends on whether they are the newest release's. (CRLF or LF.)
    #[test]
    fn the_catalogues_artist_songs_go_through_top_or_newest() {
        let src = include_str!("main.rs").replace("\r\n", "\n");
        // (Each function's own text: this test's would match anything.)
        let body = |name: &str| {
            let at = src.find(&format!("\nfn {name}(")).unwrap() + 1;
            &src[at..at + src[at..].find("\n}\n").unwrap()]
        };
        assert!(body("catalogue_artist").contains("let (tracks, newest) = catalog::top_or_newest(top, &mut || catalog::try_top(&c.id, 10), &mut || [albums.clone(), singles.clone(), compilations.clone()], alive, &mut |id| catalog::album(id).map(|a| a.1).unwrap_or_default());"));
        assert!(body("catalogue_artist").contains("tracks, newest, ..Default::default() }));"));
        assert!(body("card_songs").contains("Kind::Artist if catalog::is_found(&c.id) => Ok(catalog::songs_of(&c.id, 20)),"));
        assert!(body("assemble").contains("newest: based.is_some_and(|p| p.newest),"));
    }

    /// Without an artist's entry among them, a channel's page stays a channel's: its
    /// banner, its label, its uploads as the songs; the other channel's go under Videos.
    #[test]
    fn channels_alone_keep_the_channel_look() {
        let mut own = page("channel", "Bloom - Topic", "YouTube channel", vec![upload("t1", "Northbound", "Bloom - Topic", 1)], &[]);
        own.banner = Some("banner.jpg".into());
        let other = page("channel", "Bloom Official", "YouTube channel", vec![upload("v1", "Bloom - Live", "Bloom Official", 1)], &[]);
        let topic = "https://www.youtube.com/channel/UCt";
        let p = assemble(topic, vec![(member(topic, 4), own), (member(CHANNEL, 5), other)]);
        assert_eq!((p.label, p.banner.as_deref(), p.title.as_str()), ("channel", Some("banner.jpg"), "Bloom"));
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(titles(&p), ["Videos"]);
    }

    /// The name merges are gone: a channel and an artist called the same, with nothing
    /// else in common, are two pages, the channel's as it always was; a Spotify artist's
    /// page takes nothing from the catalogue's namesake.
    #[test]
    fn a_same_named_artist_is_never_put_in_a_channels_place() {
        let mut book = Book::default();
        book.note(kinship::seen(CHANNEL, "Bloom", None, &[upload("v1", "Midnight Drive", "Bloom", 1)], 1));
        book.note(kinship::seen("deezer:7", "Bloom", None, &[rec("Glass River", 1), rec("Northbound", 2)], 1));
        book.note(kinship::seen(SPOTIFY, "Bloom", None, &[rec("Static Hearts", 1)], 1));
        let none = kin::Splits::default();
        assert_eq!(book.group(CHANNEL, &none).len(), 1);
        assert_eq!(book.group(&kinship::kin_id(SPOTIFY), &none).len(), 1);
        // Even with a song in common (a plain channel's songs alone never merge).
        book.note(kinship::seen(CHANNEL, "Bloom", None, &[upload("v1", "Glass River", "Bloom", 1), upload("v2", "Northbound", "Bloom", 2), upload("v3", "Static Hearts", "Bloom", 1)], 2));
        assert_eq!(book.group(CHANNEL, &none).len(), 1);
        // So the page is the channel's alone, as before.
        let own = Page { banner: Some("b.jpg".into()), link: CHANNEL.into(), ..page("channel", "Bloom", "YouTube channel", vec![upload("v1", "Glass River", "Bloom", 1)], &[]) };
        let p = assemble(CHANNEL, vec![(member(CHANNEL, 5), own)]);
        assert_eq!((p.label, p.banner.as_deref(), p.kin.len()), ("channel", Some("b.jpg"), 0));
    }

    use crate::kin;
}

#[cfg(test)]
mod pasting {
    use super::{Nav, pasted};

    /// A YouTube or SoundCloud link pasted bare still opens, with its `https://`; one
    /// that is an option for yt-dlp in disguise opens nothing.
    #[test]
    fn a_pasted_link_opens_and_an_option_never_does() {
        assert!(matches!(pasted("youtube.com/watch?v=dQw4w9WgXcQ"), Some(Nav::YouTube(l)) if l == "https://youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(matches!(pasted(" https://youtu.be/dQw4w9WgXcQ "), Some(Nav::YouTube(l)) if l == "https://youtu.be/dQw4w9WgXcQ"));
        assert!(pasted("--exec=calc youtube.com/").is_none());
    }
}

#[cfg(test)]
mod ahead_ids {
    use super::{AHEAD_IDS, next_ahead_id};

    /// A page loading ahead that was opened (and so left the loads ahead) keeps its id:
    /// the next one loading ahead gets another, or the followed page's answers would go
    /// to it.
    #[test]
    fn a_followed_load_never_shares_its_id_with_a_newer_one() {
        let mut last = AHEAD_IDS;
        let mut ahead = std::collections::HashMap::new();
        let first = next_ahead_id(&mut last);
        ahead.insert(first, ());
        let second = next_ahead_id(&mut last);
        ahead.insert(second, ());
        // The newest is opened: followed, and out of the loads ahead.
        ahead.remove(&second);
        let third = next_ahead_id(&mut last);
        assert!(third != first && third != second);
        assert!(first > AHEAD_IDS && second > first && third > second);
    }
}

#[cfg(test)]
mod demo_search {
    use super::{Track, demo_found};

    #[test]
    fn finds_the_songs_every_word_is_in_titles_first() {
        let song = |name: &str, artists: &str, album: &str| Track { name: name.into(), artists: artists.into(), album: album.into(), ..Default::default() };
        let tracks = [song("Nights", "Frank Ocean", "Blonde"), song("Dreams", "Fleetwood Mac", "Rumours"), song("Blonde Radio", "Somebody", "Frank Ocean Tribute"), song("Ivy", "Frank Ocean", "Blonde")];
        let names = |q: &str| demo_found(&tracks, q).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names("frank ocean"), ["Nights", "Blonde Radio", "Ivy"]);
        assert_eq!(names("blonde"), ["Blonde Radio", "Nights", "Ivy"]);
        assert_eq!(names("DREAMS"), ["Dreams"]);
        assert!(names("nothing like it").is_empty());
    }

    #[test]
    fn a_radio_starts_from_its_song_and_holds_every_song_once() {
        let tracks: Vec<Track> = (0..12).map(|i| Track { uri: format!("spotify:track:demo{i}"), name: format!("Song {i}"), ..Default::default() }).collect();
        let radio = super::demo_radio(tracks.clone(), "spotify:track:demo5");
        assert_eq!(radio[0].uri, "spotify:track:demo5");
        // Every song once, in another order than the list's, and the same each time.
        let mut uris: Vec<&str> = radio.iter().map(|t| t.uri.as_str()).collect();
        assert_ne!(uris[1..], tracks.iter().filter(|t| t.uri != "spotify:track:demo5").map(|t| t.uri.as_str()).collect::<Vec<_>>()[..]);
        assert_eq!(super::demo_radio(tracks.clone(), "spotify:track:demo5").iter().map(|t| &t.uri).collect::<Vec<_>>(), radio.iter().map(|t| &t.uri).collect::<Vec<_>>());
        uris.sort();
        uris.dedup();
        assert_eq!(uris.len(), 12);
        // A radio of anything else (an artist's) is the list as it comes.
        assert_eq!(super::demo_radio(tracks.clone(), "spotify:artist:demo").iter().map(|t| &t.uri).collect::<Vec<_>>(), tracks.iter().map(|t| &t.uri).collect::<Vec<_>>());
    }
}

#[cfg(test)]
mod soundcloud_late_tests {
    use super::{Card, Kind, Msg, Track, only_while_live, soundcloud_late};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    fn upload(who: &str) -> Track {
        Track { uri: "soundcloud:1".into(), name: "Some upload".into(), artists: who.into(), channel: format!("https://soundcloud.com/{}", who.to_lowercase()), ..Default::default() }
    }

    fn kinds(got: &[Msg]) -> Vec<&'static str> {
        got.iter().map(|m| match m { Msg::Section(..) => "section", Msg::Tiles(..) => "tiles", Msg::Hero(..) => "hero", Msg::Tracks(..) => "tracks", _ => "other" }).collect()
    }

    /// SoundCloud still in flight leaves the page free to be done: nothing is sent until
    /// its answer is in, and then it arrives as the shelf, the artist card and its songs.
    #[test]
    fn soundcloud_follows_the_page_done_without_it() {
        let (job_tx, job_rx) = mpsc::channel::<Vec<Track>>();
        let sounds = crate::pool::spawn(move || job_rx.recv().unwrap_or_default());
        let got = Arc::new(Mutex::new(Vec::new()));
        let live = Arc::new(AtomicU64::new(7));
        let sink = got.clone();
        let late = only_while_live(live, 7, move |m| sink.lock().unwrap().push(m));
        let worker = std::thread::spawn(move || soundcloud_late(7, "icemans", Vec::<(Kind, Card)>::new(), false, sounds, late));
        // Still in flight: the caller is not held, and nothing has been sent.
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(got.lock().unwrap().is_empty(), "nothing before SoundCloud answers");
        assert!(!worker.is_finished());
        job_tx.send(vec![upload("ICEMANS")]).unwrap();
        worker.join().unwrap();
        let got = got.lock().unwrap();
        assert_eq!(kinds(&got), ["section", "hero", "tiles", "tracks"]);
        assert!(got.iter().all(|m| matches!(m, Msg::Section(7, _) | Msg::Hero(7, _) | Msg::Tiles(7, _) | Msg::Tracks(7, _))));
    }

    /// A named artist from the record services is never replaced by SoundCloud's.
    #[test]
    fn soundcloud_does_not_replace_a_named_artist() {
        let got = Mutex::new(Vec::new());
        let sounds = crate::pool::spawn(|| vec![upload("ICEMANS")]);
        soundcloud_late(1, "icemans", Vec::new(), true, sounds, |m| got.lock().unwrap().push(m));
        assert_eq!(kinds(&got.lock().unwrap()), ["section", "tracks"]);
    }

    /// The user starts a new search while SoundCloud is in flight: its late answer is dropped.
    #[test]
    fn a_late_soundcloud_for_an_old_search_is_dropped() {
        let (job_tx, job_rx) = mpsc::channel::<Vec<Track>>();
        let sounds = crate::pool::spawn(move || job_rx.recv().unwrap_or_default());
        let got = Arc::new(Mutex::new(Vec::new()));
        let live = Arc::new(AtomicU64::new(7));
        let sink = got.clone();
        let late = only_while_live(live.clone(), 7, move |m| sink.lock().unwrap().push(m));
        let worker = std::thread::spawn(move || soundcloud_late(7, "icemans", Vec::new(), false, sounds, late));
        live.store(8, Ordering::Relaxed); // a new search (or page) took the screen
        job_tx.send(vec![upload("ICEMANS")]).unwrap();
        worker.join().unwrap();
        let got = got.lock().unwrap();
        assert!(got.is_empty(), "stale SoundCloud leaked: {:?}", kinds(&got));
    }

    #[test]
    fn forget_kept_lyrics_deletes_cached_record_and_video_files_and_ignores_missing() {
        let track = Track { uri: "spotify:track:forget_kept_lyrics_test".into(), name: "Test Song".into(), ..Default::default() };
        let vid = "dQw4w9WgXcQ";
        let record_file = super::lyrics_key_file(&track);
        let video_file = super::lyrics_file(&format!("{} video:{vid}", track.uri));
        std::fs::create_dir_all(record_file.parent().unwrap()).unwrap();
        std::fs::write(&record_file, b"[1, [], []]").unwrap();
        std::fs::write(&video_file, b"[1, [], []]").unwrap();
        assert!(record_file.exists());
        assert!(video_file.exists());

        // Clears both cached on-disk lyrics files so "Wrong lyrics?" truly re-fetches.
        super::forget_kept_lyrics(&track, Some(vid));
        assert!(!record_file.exists(), "record lyrics cache file should be deleted");
        assert!(!video_file.exists(), "video-caption lyrics cache file should be deleted");

        // Calling again when neither file exists is a clean no-op (NotFound ignored).
        super::forget_kept_lyrics(&track, Some(vid));
        super::forget_kept_lyrics(&track, None);
    }

    #[test]
    fn play_card_and_find_album_only_toast_on_failure_and_noisy_start_toasts_are_gone() {
        let card = Card { id: "pl1".into(), name: "Ye Leaks".into(), ..Default::default() };
        let song = Track { uri: "local:1".into(), name: "Can U Be".into(), album_id: "alb-42".into(), ..Default::default() };

        // play_card_msg: success sends PlayAll (no toast); empty/error send genuine failure toasts.
        assert!(matches!(super::play_card_msg(&card, Ok(vec![song.clone()]), None), Msg::PlayAll(ts) if ts.len() == 1));
        assert!(matches!(super::play_card_msg(&card, Ok(vec![]), None), Msg::Toast(s) if s == "Nothing to play in Ye Leaks"));
        assert!(matches!(super::play_card_msg(&card, Err("offline".into()), None), Msg::Toast(s) if s == "offline"));

        // queue_card_msg: the same for a card's Add to queue and Play next.
        assert!(matches!(super::queue_card_msg(&card, Ok(vec![song.clone(), song.clone()]), true), Msg::QueueAll(ts, true, name) if ts.len() == 2 && name == "Ye Leaks"));
        assert!(matches!(super::queue_card_msg(&card, Ok(vec![song.clone()]), false), Msg::QueueAll(_, false, _)));
        assert!(matches!(super::queue_card_msg(&card, Ok(vec![]), false), Msg::Toast(s) if s == "Nothing to queue in Ye Leaks"));
        assert!(matches!(super::queue_card_msg(&card, Err("offline".into()), true), Msg::Toast(s) if s == "offline"));
        assert_eq!(super::queued_all_words("Playing next", "Ye Leaks", 12), "Playing next \u{b7} Ye Leaks \u{b7} 12 songs");
        assert_eq!(super::queued_all_words("Added to queue", "Ye Leaks", 1), "Added to queue \u{b7} Ye Leaks \u{b7} 1 song");

        // find_album_msg: success sends Open(visit, Nav::Album) (no toast); miss sends genuine not-found toast.
        assert!(matches!(super::find_album_msg(&song, Some(song.clone()), 5), Msg::Open(5, super::Nav::Album(id)) if id == "alb-42"));
        assert!(matches!(super::find_album_msg(&song, None, 5), Msg::Toast(s) if s == "No album was found for Can U Be"));

        // Guard against re-introducing the 3 removed noisy start toasts while keeping approved toasts.
        let main_src = include_str!("main.rs");
        let main_code = &main_src[..main_src.find("mod turned_down_sign_in").unwrap()];
        assert!(!main_code.contains("Looking for the album of"), "find_album start toast must stay removed");
        assert!(!main_code.contains("format!(\"Starting {}\""), "play_card start toast must stay removed");
        let views_src = include_str!("views.rs");
        let views_code = &views_src[..views_src.find("#[cfg(test)]").unwrap()];
        assert!(!views_code.contains("Switching the version of"), "rematch start toast must stay removed");
        assert!(views_code.contains("Refreshing lyrics\\u{2026}"), "Refreshing lyrics toast must stay intact");
    }
}
#[cfg(test)]
mod cover_size_tests {
    #[test]
    fn a_small_cover_of_ones_own_is_a_cover_and_youtubes_grey_one_is_not() {
        use super::is_cover;
        assert!(is_cover("file:///music/cover.png", 420) && is_cover("https://i.ytimg.com/vi/a/hq720.jpg", 3001));
        assert!(!is_cover("https://i.ytimg.com/vi/a/hq720.jpg", 1097));
    }
}

#[cfg(test)]
mod dig_key_tests {
    use super::{dig, dig_key, discogs};

    /// A Dig through Discogs made ready ahead (in memory, or in dig-next.json) is one
    /// for the Discogs filters it was drawn under: another genre, country, years or
    /// rarity is another Dig. The crates' own shuffles do not go by them.
    #[test]
    fn a_discogs_dig_is_kept_under_its_discogs_filters() {
        let discogs_mode = dig::Filter { mode: 4, ..Default::default() };
        let any = discogs::Wanted::default();
        let jazz = discogs::Wanted { genre: "Jazz".into(), ..Default::default() };
        assert_ne!(dig_key(&discogs_mode, &any), dig_key(&discogs_mode, &jazz));
        assert_ne!(dig_key(&discogs_mode, &jazz), dig_key(&discogs_mode, &discogs::Wanted { country: "Japan".into(), ..jazz.clone() }));
        assert_ne!(dig_key(&discogs_mode, &jazz), dig_key(&discogs_mode, &discogs::Wanted { eras: 2, ..jazz.clone() }));
        assert_ne!(dig_key(&discogs_mode, &jazz), dig_key(&discogs_mode, &discogs::Wanted { rarity: 1, ..jazz.clone() }));
        assert_eq!(dig_key(&discogs_mode, &jazz), dig_key(&discogs_mode, &jazz.clone()));
        for mode in 0..4 {
            let crates = dig::Filter { mode, ..Default::default() };
            assert_eq!(dig_key(&crates, &any), dig_key(&crates, &jazz), "mode {mode}");
            assert_ne!(dig_key(&crates, &any), dig_key(&discogs_mode, &any));
        }
        assert!(super::is_dig(&dig_key(&discogs_mode, &jazz)));
    }

    /// A Dig opened while it is still loading ahead shows the songs it has so far
    /// without what was turned down since, as one made ready does; another page still
    /// loading ahead (an album) is shown as it is.
    #[test]
    fn a_dig_still_loading_ahead_is_opened_without_what_was_turned_down() {
        use super::{Page, Track, ahead_as_opened};
        let song = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let page = || Page { label: "dig", tracks: vec![song("youtube:AheadKeep001"), song("youtube:AheadGone001")], ..Default::default() };
        let wanted = |tracks: Vec<Track>| tracks.into_iter().filter(|t| !t.uri.contains("Gone")).collect::<Vec<_>>();
        let uris = |p: Page| p.tracks.into_iter().map(|t| t.uri).collect::<Vec<_>>();
        let key = dig_key(&dig::Filter::default(), &discogs::Wanted::default());
        let opened = ahead_as_opened(&key, page(), wanted);
        assert_eq!(opened.label, "dig");
        assert_eq!(uris(opened), ["youtube:AheadKeep001"]);
        assert_eq!(uris(ahead_as_opened("album-1", page(), |_| panic!("not a Dig: not filtered"))).len(), 2);
        // (And `go` opens it through this, with the Dig's own filter.)
        let main = include_str!("main.rs");
        assert_eq!(main.matches("ahead_as_opened(&key, page, dig::still_wanted)").count(), 2, "its call, and this line");
    }
}

#[cfg(test)]
mod shared_list_play_tests {
    use super::*;

    /// A shared list's songs play by its sharer's mix (see `transitions::list_id`), but
    /// its link, which stops working, is never noted as a list to jump back in to.
    #[test]
    fn a_shared_list_plays_by_its_mix_but_is_never_jumped_back_in_to() {
        let source = |id: &str, kind| Track { uri: "youtube:dQw4w9WgXcQ".into(), from: Some(std::sync::Arc::new(jump::Source { kind, card: Card { id: id.into(), ..Default::default() } })), ..Default::default() };
        let shared = source(&format!("{SHARED_LIST}AbCdEfGh_-"), Kind::YtList);
        assert!(played_from(&shared, false).is_none());
        assert_eq!(crate::transitions::list_of(shared.from.as_deref()).as_deref(), Some("shared-list:AbCdEfGh_-"));
        let own = source("own:1", Kind::Playlist);
        assert_eq!(played_from(&own, false).map(|f| f.card.id).as_deref(), Some("own:1"));
        assert!(played_from(&own, true).is_none(), "a party's song counts as itself");
        // (Any other list from a link keeps no mix.)
        assert_eq!(crate::transitions::list_id(Kind::YtList, "PLxyz"), None);
    }
}
#[cfg(test)]
mod loading_page_tests {
    use super::*;

    fn card(id: &str, name: &str) -> Card {
        Card { id: id.into(), name: name.into(), art: Some(format!("cover of {name}")), ..Default::default() }
    }

    /// Every page that loads shows something from its first frame: its header, from
    /// what the click knew, or the line said where its rows will be. Never neither.
    #[test]
    fn no_page_is_an_empty_window_while_it_loads() {
        let crate_name = dig::CRATES[0].name;
        let navs = [
            Nav::Liked,
            Nav::Playlist(card("pl", "Road songs")),
            // (From a pasted link: only its id is known.)
            Nav::Playlist(Card { id: "37i9dQZF1DXcBWIGoYBM5M".into(), ..Default::default() }),
            Nav::Album("al-1".into()),
            Nav::Album("track:4uLU6hMCjMI75M1A2tKUQC".into()),
            Nav::artist(card("ar-1", "Ye")),
            // (A song's artist known by name alone.)
            Nav::artist(Card { name: "Ye".into(), sub: "Artist".into(), ..Default::default() }),
            Nav::channel(card("https://www.youtube.com/@someone", "Someone")),
            Nav::Radio(card("spotify:track:fake", "Song Radio")),
            Nav::Search("daft punk".into()),
            Nav::YouTube("crates:dig".into()),
            Nav::YouTube("crates:sound".into()),
            Nav::YouTube(format!("crate:{crate_name}")),
            Nav::YouTube(format!("{SHARED_LIST}AbCdEfGh_-")),
            Nav::YouTube(format!("{APPLE_LIST}https://music.apple.com/us/playlist/x/pl.u-fake")),
            Nav::YouTube("https://www.youtube.com/playlist?list=PL123".into()),
            Nav::YouTube("https://spotify.link/ZcYhXRbPbBb".into()),
        ];
        for nav in navs {
            let page = seed_page(&nav, None);
            let own_words = matches!(page.label, "playlist" | "radio" | "dig");
            assert!(own_words || loading_line(Some(&nav), &page, true, false).is_some(), "{:?} would load as an empty window", page_key(&nav));
            assert!(page_bare(&page), "what is known of a page is its header, never songs or rows");
        }
    }

    #[test]
    fn a_page_opens_with_what_the_click_knew_of_it() {
        let page = seed_page(&Nav::Playlist(Card { sub: "Playlist \u{b7} by someone".into(), ..card("pl", "Road songs") }), None);
        assert_eq!((page.label, page.title.as_str(), page.art.as_deref()), ("playlist", "Road songs", Some("cover of Road songs")));
        // A pasted link's playlist is one too, before its name is known.
        let page = seed_page(&Nav::Playlist(Card { id: "37i9dQZF1DXcBWIGoYBM5M".into(), ..Default::default() }), None);
        assert_eq!((page.label, page.title.as_str()), ("playlist", ""));
        // An artist found by name is headed by that name while their page is looked for.
        let page = seed_page(&Nav::artist(Card { name: "Ye".into(), ..Default::default() }), None);
        assert_eq!((page.label, page.title.as_str()), ("artist", "Ye"));
        let page = seed_page(&Nav::Radio(Card { sub: "Radio \u{b7} Stronger".into(), ..card("spotify:track:fake", "Stronger Radio") }), None);
        assert_eq!((page.label, page.title.as_str()), ("radio", "Stronger Radio"));
        // A crate, by its name and place, before any of its songs is dug up.
        let cr = &dig::CRATES[0];
        let page = seed_page(&Nav::YouTube(format!("crate:{}", cr.name)), None);
        assert_eq!((page.label, page.title.as_str(), page.sub.as_str()), ("crate", cr.name, cr.place));
        // An album, by its card where it was clicked.
        let page = seed_page(&Nav::Album("al-1".into()), Some(card("al-1", "Graduation")));
        assert_eq!((page.label, page.title.as_str(), page.art.as_deref()), ("album", "Graduation", Some("cover of Graduation")));
        assert_eq!(seed_page(&Nav::Album("al-1".into()), None).label, "album");
        // Pages that need no loading, and links nothing is known of, are left alone.
        for nav in [Nav::Home, Nav::Stats, Nav::Settings, Nav::NowPlaying, Nav::YouTube("https://youtu.be/dQw4w9WgXcQ".into())] {
            let page = seed_page(&nav, None);
            assert!(page.label.is_empty() && page.title.is_empty());
        }
    }

    #[test]
    fn an_album_is_known_by_its_card_or_a_song_from_it() {
        let row = Section { cards: vec![card("ar-9", "Not an album"), card("al-2", "Late Registration")], kinds: vec![Kind::Artist, Kind::Album], ..shelf("Mixed", Kind::Album, Vec::new()) };
        let song = Track { uri: "spotify:track:fake".into(), album: "Yeezus".into(), album_id: "al-3".into(), art: Some("small".into()), ..Default::default() };
        let page = Page { tiles: vec![(Kind::Album, card("al-1", "Graduation")), (Kind::Artist, card("al-4", "Same id, an artist"))], sections: vec![row], tracks: vec![song.clone()], ..Default::default() };
        let library = [card("al-5", "Donda")];
        let name = |id: &str, playing: Option<&Track>| album_known(id, &page, &library, playing).map(|c| c.name);
        assert_eq!(name("al-1", None).as_deref(), Some("Graduation"));
        assert_eq!(name("al-2", None).as_deref(), Some("Late Registration"));
        assert_eq!(name("al-5", None).as_deref(), Some("Donda"));
        // A song's "Go to album": the album as the song names it, with its cover.
        let known = album_known("al-3", &page, &library, None).unwrap();
        assert_eq!((known.name.as_str(), known.art.as_deref()), ("Yeezus", Some("small")));
        let playing = Track { album: "808s".into(), album_id: "al-6".into(), ..Default::default() };
        assert_eq!(name("al-6", Some(&playing)).as_deref(), Some("808s"));
        // Cards of another kind, and songs with no album, are never taken for it.
        assert_eq!(name("al-4", None), None);
        assert_eq!(name("ar-9", None), None);
        assert_eq!(album_known("", &Page { tracks: vec![Track::default()], ..Default::default() }, &[], None).map(|c| c.name), None);
    }

    /// The line is for a page with nothing under its header yet, and only then.
    #[test]
    fn the_loading_line_is_said_only_while_nothing_has_come() {
        let nav = Nav::artist(card("ar-1", "Ye"));
        // An artist's header is there, their songs and releases not yet.
        let header = Page { label: "artist", title: "Ye".into(), ..Default::default() };
        assert!(loading_line(Some(&nav), &header, true, false).is_some());
        // Done, failed (that is said instead), or with anything to show: not said.
        assert!(loading_line(Some(&nav), &header, false, false).is_none());
        assert!(loading_line(Some(&nav), &header, true, true).is_none());
        let with_songs = Page { tracks: vec![Track::default()], ..header.clone() };
        let with_rows = Page { sections: vec![shelf("Albums", Kind::Album, vec![card("al-1", "Graduation")])], ..header.clone() };
        assert!(loading_line(Some(&nav), &with_songs, true, false).is_none() && loading_line(Some(&nav), &with_rows, true, false).is_none());
        // Home, a playlist, a radio and the Dig say it in their own words.
        assert!(loading_line(Some(&Nav::Home), &Page::default(), true, false).is_none());
        for label in ["playlist", "radio", "dig"] {
            assert!(loading_line(Some(&Nav::Liked), &Page { label, ..Default::default() }, true, false).is_none());
        }
    }
}
#[cfg(test)]
mod search_loading_tests {
    use super::*;

    /// A search is titled by its words from the click, and says it is searching until
    /// its first answers come: neither waits for a service to answer.
    #[test]
    fn a_search_is_titled_and_says_it_is_searching_at_once() {
        let nav = Nav::Search("daft punk".into());
        let page = seed_page(&nav, None);
        assert_eq!((page.label, page.title.as_str()), ("search", "\"daft punk\""));
        // (The same title its answers come under, so it never changes on arrival.)
        let answered = search_page("daft punk", &search::Songs::default(), &[], &[], &|_| None, None).0;
        assert_eq!((answered.label, answered.title), (page.label, page.title.clone()));
        assert_eq!(loading_line(Some(&nav), &page, true, false), Some("Searching\u{2026}"));
        // Its first answers in, or the search over with none: no longer said.
        let found = Page { tracks: vec![Track::default()], ..page.clone() };
        assert_eq!(loading_line(Some(&nav), &found, true, false), None);
        assert_eq!(loading_line(Some(&nav), &page, false, false), None);
        // Any other page says only that it is loading.
        assert_eq!(loading_line(Some(&Nav::Album("al-1".into())), &seed_page(&Nav::Album("al-1".into()), None), true, false), Some("Loading\u{2026}"));
    }
}
#[cfg(test)]
mod navigation_race_tests {
    use super::*;

    /// A short share link's page (followed for up to 8 s) is gone to only while its
    /// load is still the one on screen: found late, after the listener went elsewhere,
    /// it is dropped instead of pulling them back.
    #[test]
    fn a_short_link_found_late_never_pulls_the_listener_back() {
        let (asked_under, nav) = match Msg::Leads(7, Nav::Album("al-1".into())) {
            Msg::Leads(id, nav) => (id, nav),
            _ => unreachable!(),
        };
        assert!(matches!(nav, Nav::Album(id) if id == "al-1"));
        assert!(still_wanted(asked_under, 7));
        // (Another page opened since: each `go` counts the load id up.)
        assert!(!still_wanted(asked_under, 8));
        // The loader sends it under its own id, and the window checks it.
        let src = include_str!("main.rs");
        let code = &src[..src.find("mod turned_down_sign_in").unwrap()];
        assert!(code.contains("send(Msg::Leads(id, nav));"));
        assert!(code.contains("Msg::Leads(id, nav) if still_wanted(id, current) => self.go(ctx, nav),"));
    }

    /// The page on screen is read again for each message of a frame: a message that
    /// goes to another page (a sign-in, a click answered, a row asked for) is followed
    /// by the page left's own late ones, which are not the new page's.
    #[test]
    fn the_page_on_screen_is_read_for_each_message() {
        let src = include_str!("main.rs");
        let code = &src[..src.find("mod turned_down_sign_in").unwrap()];
        let drain = code.find("while let Ok(msg) = self.rx.try_recv() {").expect("the window's message loop");
        let read = code[drain..].find("let current = self.page_id();").expect("read inside the loop");
        // Before the first message is looked at, and nowhere outside the loop.
        assert!(read < code[drain..].find("match msg {").unwrap());
        assert!(!code[..drain].contains("let current = self.page_id();"));
    }

    /// A batch for a growing page (the Dig, a radio) that arrives after its page was
    /// left changes nothing of the page now open: neither that it is at its end, nor
    /// that its own batch is still being found.
    #[test]
    fn a_batch_for_a_page_left_changes_nothing_of_the_next() {
        // This page's batch: no longer waiting, at its end only if nothing came.
        assert_eq!(grew((true, false), true, false), (false, false));
        assert_eq!(grew((true, false), true, true), (false, true));
        // One for the page left: the open page still waits for its own, and is not
        // told it has run dry (nor that it has not).
        assert_eq!(grew((true, false), false, true), (true, false));
        assert_eq!(grew((false, true), false, false), (false, true));
        // (Leaving a page lets go of the batch it was waiting for.)
        let src = include_str!("main.rs");
        let code = &src[..src.find("mod turned_down_sign_in").unwrap()];
        assert!(code.contains("(self.growing, self.dry) = (false, false);"));
    }
}
#[cfg(test)]
mod history_tests {
    use super::*;

    fn keys(navs: &[Been]) -> Vec<String> {
        navs.iter()
            .map(|b| match &b.nav {
                Nav::Search(q) => format!("search {q}"),
                Nav::YouTube(u) => u.clone(),
                other => page_key(other).unwrap_or_default(),
            })
            .collect()
    }

    fn artist(id: &str, name: &str) -> Nav {
        Nav::artist(Card { id: id.into(), name: name.into(), ..Default::default() })
    }

    /// "Go to album" on an upload looks the album up in the background: once found it
    /// is opened from the page it was asked on, which Back then returns to (it was
    /// dropped, and Back from a search skipped to Home).
    #[test]
    fn an_album_found_for_a_song_is_opened_from_the_page_it_was_asked_on() {
        let song = Track { uri: "youtube:dQw4w9WgXcQ".into(), name: "Song".into(), album_id: "al-1".into(), ..Default::default() };
        let Msg::Open(asked_in, to) = find_album_msg(&song, Some(song.clone()), 4) else { panic!("an album found is opened") };
        assert!(still_wanted(asked_in, 4));
        let (mut back, mut forward) = (vec![Been::from(Nav::Home)], vec![Been::from(Nav::Liked)]);
        let cur = Nav::Search("song".into());
        leave_for(&mut back, &mut forward, Some(&cur), 0.0, &to);
        assert_eq!(keys(&back), ["home", "search song"]);
        assert!(forward.is_empty(), "a click lets go of what was ahead");
        // Found after the listener went elsewhere (each page gone to is a new visit):
        // dropped, as a click on the stats page is (see `stats::still_wanted`).
        assert!(!still_wanted(asked_in, 5));
        // It is opened, not gone to in place, by the window; so is a party member's card.
        let src = include_str!("main.rs");
        let code = &src[..src.find("mod turned_down_sign_in").unwrap()];
        assert!(code.contains("Msg::Open(visit, nav) if still_wanted(visit, self.visit) => self.open(ctx, nav),"));
        assert!(!code.contains("Msg::Go("));
    }

    /// A click on a party member's stats card opens the page it names from where the
    /// listener was, kept for the back button.
    #[test]
    fn a_party_members_stats_card_opens_its_page_with_a_way_back() {
        let code = include_str!("views/party.rs");
        let at = code.find("crate::member_stats::show(ctx, party)").expect("the member's card");
        let then = &code[at..at + 200];
        assert!(then.contains("self.open(ctx, nav);") && !then.contains("self.go("), "{then}");
    }

    /// Back and Forward keep the last `HISTORY_KEPT` pages, the oldest let go of
    /// first: they grew without end, one page more for every click of a long session.
    #[test]
    fn back_and_forward_keep_a_limited_number_of_pages() {
        let (mut back, mut forward) = (Vec::new(), Vec::new());
        let page = |n: usize| artist(&format!("ar-{n}"), &format!("Artist {n}"));
        let mut cur = page(0);
        for n in 1..=HISTORY_KEPT + 30 {
            let to = page(n);
            leave_for(&mut back, &mut forward, Some(&cur), 0.0, &to);
            cur = to;
        }
        assert_eq!(back.len(), HISTORY_KEPT);
        assert_eq!(keys(&back)[0], "artist-ar-30", "the oldest went first");
        assert_eq!(keys(&back)[HISTORY_KEPT - 1], format!("artist-ar-{}", HISTORY_KEPT + 29));
        // All the way back: Forward holds as many, no more.
        while !back.is_empty() {
            cur = step(&mut back, &mut forward, Some(cur), 0.0).unwrap().nav;
        }
        assert_eq!(forward.len(), HISTORY_KEPT);
        // (Forward again, then away by a link: ahead let go of, back as before.)
        let been = step(&mut forward, &mut back, Some(cur), 0.0).unwrap();
        assert_eq!(back.len(), 1);
        leave_for(&mut back, &mut forward, Some(&been.nav), 0.0, &page(999));
        assert!(forward.is_empty() && back.len() == 2);
    }

    /// Opening the page already open (an artist's own credit on their page, the Dig's
    /// filter chips) is not a step in the history: Back leads where it led before.
    #[test]
    fn opening_the_page_already_open_is_no_step_in_the_history() {
        let (mut back, mut forward) = (vec![Been::from(Nav::Home)], vec![Been::from(Nav::Liked)]);
        let ye = artist("ar-1", "Ye");
        // Their own name on their own page, as a song's credit gives it.
        leave_for(&mut back, &mut forward, Some(&ye), 0.0, &Nav::artist(Card { id: "ar-1".into(), name: "Ye".into(), sub: "Artist".into(), ..Default::default() }));
        assert_eq!((keys(&back), keys(&forward)), (vec!["home".to_owned()], vec!["liked".to_owned()]));
        // The Dig drawn again for other filters, however often.
        let dig = Nav::YouTube("crates:dig".into());
        for _ in 0..3 {
            leave_for(&mut back, &mut forward, Some(&dig), 0.0, &dig.clone());
        }
        assert_eq!(back.len(), 1);
        // Anywhere else is a step: the page left is kept, what was ahead let go of.
        leave_for(&mut back, &mut forward, Some(&ye), 0.0, &artist("ar-2", "Jay-Z"));
        assert_eq!(keys(&back), ["home", "artist-ar-1"]);
        assert!(forward.is_empty());
        // (The first page of a run leaves none behind.)
        let (mut back, mut forward) = (Vec::new(), Vec::new());
        leave_for(&mut back, &mut forward, None, 0.0, &Nav::Home);
        assert!(back.is_empty());
    }

    /// The page's list in `visit`, `tall` points of it so far (a page fills in as it
    /// loads), drawn one frame with `events` through what keeps its place: how far down
    /// it is.
    fn page_frame(ctx: &egui::Context, time: &mut f64, scroll: &mut views::PageScroll, visit: u64, tall: f32, events: Vec<egui::Event>) -> f32 {
        *time += 1.0 / 60.0;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), time: Some(*time), predicted_dt: 1.0 / 60.0, events, ..Default::default() };
        let mut down = 0.0;
        let mut out = ctx.run_ui(input, |ui| {
            let area = scroll.area(egui::ScrollArea::vertical().id_salt(("page", visit)).auto_shrink([false, false]), visit);
            let shown = area.show(ui, |ui| {
                ui.allocate_space(egui::vec2(ui.available_width(), tall));
            });
            scroll.shown(ui, visit, &shown);
            down = shown.state.clamped_offset().y;
        });
        out.textures_delta.clear();
        down
    }

    /// Back and Forward return to where the page was scrolled: Back after scrolling a
    /// page 1000 down came back at the top (each visit a new list, and nothing kept of
    /// the old one's place). Its list as it loads in, from a little to all of it; a
    /// page never scrolled comes back at its top, and one opened anew (not by Back)
    /// starts at its top, as it always did (see `every_scrolling_list_keeps_its_own_place`).
    #[test]
    fn back_and_forward_return_to_the_same_scroll_offset() {
        let ctx = egui::Context::default();
        let (mut time, mut scroll, mut visit) = (1.0, views::PageScroll::default(), 1u64);
        let (mut back, mut forward): (Vec<Been>, Vec<Been>) = (Vec::new(), Vec::new());
        let (a, b) = (Nav::Liked, Nav::Stats);
        // On A, scrolled down with the wheel.
        page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0))]);
        for n in 0..90 {
            let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -40.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() };
            page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, if n < 25 { vec![wheel] } else { vec![] });
        }
        let scrolled = page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, vec![]);
        assert!((scrolled - 1000.0).abs() <= 1.0, "scrolled to {scrolled}");
        // A link to B.
        leave_for(&mut back, &mut forward, Some(&a), scroll.left(visit), &b);
        visit += 1;
        for _ in 0..3 {
            page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, vec![]);
        }
        // Back to A, its list filling in over half a second.
        let been = step(&mut back, &mut forward, Some(b.clone()), scroll.left(visit)).expect("a way back");
        assert!(same_page(&been.nav, &a));
        visit += 1;
        scroll.back_to(visit, been.down);
        let mut down = 0.0;
        for n in 0..40 {
            down = page_frame(&ctx, &mut time, &mut scroll, visit, (100.0 + 100.0 * n as f32).min(3000.0), vec![]);
        }
        assert!((down - scrolled).abs() <= 1.0, "Back came to {down}, not {scrolled}");
        // Forward to B, never scrolled: its top.
        let been = step(&mut forward, &mut back, Some(a.clone()), scroll.left(visit)).expect("a way forward");
        assert!(same_page(&been.nav, &b));
        visit += 1;
        scroll.back_to(visit, been.down);
        for _ in 0..5 {
            down = page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, vec![]);
        }
        assert_eq!(down, 0.0, "Forward came to {down}");
        // And Back again to A, as far down as before.
        let been = step(&mut back, &mut forward, Some(b.clone()), scroll.left(visit)).expect("a way back");
        visit += 1;
        scroll.back_to(visit, been.down);
        for _ in 0..5 {
            down = page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, vec![]);
        }
        assert!((down - scrolled).abs() <= 1.0, "Back again came to {down}, not {scrolled}");
        // A opened anew, by a link: its top.
        leave_for(&mut back, &mut forward, Some(&a), scroll.left(visit), &b);
        visit += 1;
        leave_for(&mut back, &mut forward, Some(&b), scroll.left(visit), &a);
        visit += 1;
        for _ in 0..5 {
            down = page_frame(&ctx, &mut time, &mut scroll, visit, 3000.0, vec![]);
        }
        assert_eq!(down, 0.0, "A opened anew came to {down}");
    }

    #[test]
    fn pages_are_the_same_by_what_they_are_of() {
        let by_name = |name: &str| Nav::artist(Card { name: name.into(), ..Default::default() });
        assert!(same_page(&by_name("Ye"), &by_name("Ye")) && !same_page(&by_name("Ye"), &by_name("Jay-Z")));
        assert!(!same_page(&artist("ar-1", "Ye"), &by_name("Ye")), "one known only by name may be another");
        assert!(same_page(&Nav::Album("al-1".into()), &Nav::Album("al-1".into())) && !same_page(&Nav::Album("al-1".into()), &Nav::Album("al-2".into())));
        assert!(same_page(&Nav::Search("a".into()), &Nav::Search("a".into())) && !same_page(&Nav::Search("a".into()), &Nav::Search("b".into())));
        assert!(!same_page(&Nav::Search("al-1".into()), &Nav::Album("al-1".into())));
        assert!(!same_page(&Nav::Playlist(Card { id: "x".into(), ..Default::default() }), &Nav::artist(Card { id: "x".into(), ..Default::default() })));
        let row = |title: &str, ids: &[&str]| Nav::Shelf(shelf(title, Kind::Album, ids.iter().map(|id| Card { id: (*id).into(), ..Default::default() }).collect()));
        assert!(same_page(&row("Albums", &["a", "b"]), &row("Albums", &["a", "b"])));
        assert!(!same_page(&row("Albums", &["a", "b"]), &row("Albums", &["a", "c"])) && !same_page(&row("Albums", &["a"]), &row("Singles", &["a"])));
        assert!(same_page(&Nav::Home, &Nav::Home) && !same_page(&Nav::Home, &Nav::Stats));
    }
}

#[cfg(test)]
mod playlist_page_tests {
    use super::*;

    fn song(uri: &str) -> Track {
        Track { uri: uri.into(), name: uri.into(), ..Default::default() }
    }

    fn uris(page: &Page) -> Vec<&str> {
        page.tracks.iter().map(|t| t.uri.as_str()).collect()
    }

    /// "Save to library" keeps the page whole: its songs, its cover where the new
    /// playlist wouldn't show it by itself, and what it was saved from (the link it
    /// opens by, not its name). Then the playlist it became is the page open, so it
    /// is no longer a read-only copy whose "+" makes another.
    #[test]
    fn a_page_saved_whole_keeps_its_cover_and_becomes_the_playlist_open() {
        crate::store::test_profile();
        let with_art = |uri: &str, art: Option<&str>| Track { art: art.map(str::to_owned), ..song(uri) };
        let songs = vec![with_art("youtube:keptaaaaaaa", None), with_art("youtube:keptbbbbbbb", Some("https://i.example/b.jpg"))];
        // The page's own picture: kept. Its first song's (what a playlist made here
        // shows anyway), or none: nothing to keep.
        assert_eq!(cover_to_keep(Some("https://i.example/list.jpg"), &songs).as_deref(), Some("https://i.example/list.jpg"));
        assert_eq!(cover_to_keep(Some("https://i.example/b.jpg"), &songs), None);
        assert_eq!(cover_to_keep(None, &songs), None);
        assert_eq!(cover_to_keep(Some("https://i.example/list.jpg"), &[]).as_deref(), Some("https://i.example/list.jpg"));
        // Known by the link (or, one of Spotify's, its id): nothing else can be saved whole.
        let link = "https://www.youtube.com/playlist?list=PLkept-page-test";
        assert_eq!(kept_source(Some(&Nav::YouTube(link.into()))).as_deref(), Some(link));
        assert_eq!(kept_source(Some(&Nav::Playlist(Card { id: "37i9dQZF1DXkept".into(), name: "Theirs".into(), ..Default::default() }))).as_deref(), Some("37i9dQZF1DXkept"));
        assert!(kept_source(Some(&Nav::Home)).is_none() && kept_source(Some(&Nav::Liked)).is_none() && kept_source(None).is_none());
        // Saved with a playlist of the same name there already: a playlist of its own,
        // holding the page's songs in the page's order, and the link's from then on.
        let same_name = library::create("Kept page test");
        assert!(library::kept_as(link).is_none());
        let made = make_playlist("Kept page test", songs.clone(), None);
        library::keep_from(link, &made.id);
        assert!(made.id != same_name.id && library::kept_as(link).as_deref() == Some(made.id.as_str()));
        assert_eq!(youtube::extras(&made.id).iter().map(|t| t.uri.clone()).collect::<Vec<_>>(), ["youtube:keptaaaaaaa", "youtube:keptbbbbbbb"]);
        assert!(youtube::extras(&same_name.id).is_empty());
        for id in [&made.id, &same_name.id] {
            library::delete(id);
        }
        let main_src = include_str!("main.rs");
        let keep = &main_src[main_src.find("            Edit::Keep(Kept { name, songs, mix, art, source }) => {").unwrap()..main_src.find("            Edit::Add(list, songs) => {").unwrap()];
        // Once per link, with its cover and under its link.
        assert!(keep.contains("if let Some(id) = library::kept_as(&source) {"));
        assert!(keep.contains("let cover = cover_to_keep(art.as_deref(), &songs);") && keep.contains("library::set_cover_picture(&id, &picture)"));
        assert!(keep.contains("library::keep_from(&source, &card.id);") && keep.contains("kept = Some(card.id);"));
        // A cover that couldn't be read is only noted: nothing is sent to the page (it
        // said "Created" again over a newer message, and made Home's lists anew).
        let sent = keep.find("let _ = tx.send(Msg::Covered(id, Ok(said)));").unwrap();
        assert_eq!(keep.matches("Msg::Covered").count(), 1);
        assert!(keep[..sent].ends_with("Ok(_) => {\n                                    ") && keep.contains("Err(why) => trace(&format!(\"kept playlist's cover: {why}\")),"));
        let after = &main_src[main_src.find("            Edit::Delete(id) => {").unwrap()..main_src.find("    fn lists_changed(&mut self) {").unwrap()];
        assert!(after.contains("if let Some(card) = kept.and_then(|id| self.playlists.iter().find(|c| c.id == id).cloned()) {\n            self.open(ctx, Nav::Playlist(card));"));
    }

    /// An album saved to the library opens again from it, wherever it is from: one
    /// of Spotify's, the catalogue's or a Discogs release (by its first song's link),
    /// each as an album. A page kept from before albums could be
    /// saved reads as one with no album to save.
    #[test]
    fn a_saved_album_opens_again_from_the_library() {
        let album = |id: &str| Card { id: id.into(), ..Default::default() };
        assert!(matches!(nav_for(Kind::Album, &album("4aawyAB9vmqN3uQ7FjRGTy")), Nav::Album(id) if id == "4aawyAB9vmqN3uQ7FjRGTy"));
        assert!(matches!(nav_for(Kind::Album, &album("deezer:302127")), Nav::Album(id) if id == "deezer:302127"));
        let release = discogs::release_of("discogs:249504-3").unwrap();
        assert!(matches!(nav_for(Kind::Album, &album(&release)), Nav::Album(link) if link == "discogs:249504-0" && discogs::is_found(&link)));
        let kept: Page = serde_json::from_str(r#"{"title":"Night Drive","sub":"Vela","art":null,"playlist_id":null,"tiles":[],"tracks":[],"sections":[]}"#).unwrap();
        assert!(kept.album.is_none());
        let page = Page { album: Some(album("deezer:302127")), ..Default::default() };
        let back: Page = serde_json::from_str(&serde_json::to_string(&page).unwrap()).unwrap();
        assert_eq!(back.album.map(|a| a.id).as_deref(), Some("deezer:302127"));
    }

    /// A song put into the playlist open (from the queue, a search, a song's menu,
    /// "Save to" or a file dropped: all `Edit::Add`) shows on its page at once, last,
    /// each one once; a page of another list is left as it is.
    #[test]
    fn songs_added_to_the_playlist_open_show_at_once() {
        crate::store::test_profile();
        let list = library::create("Shows at once").id;
        library::add(&list, vec![song("youtube:aaaaaaaaaa1")]);
        let mut page = Page { playlist_id: Some(list.clone()), tracks: youtube::extras(&list), ..Default::default() };
        let mut other = Page { playlist_id: Some("own:1".into()), ..Default::default() };
        // (One of them twice, and one it holds already.)
        let gained = library::add(&list, vec![song("youtube:aaaaaaaaaa2"), song("youtube:aaaaaaaaaa1"), song("youtube:aaaaaaaaaa3"), song("youtube:aaaaaaaaaa2")]);
        assert_eq!(gained.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["youtube:aaaaaaaaaa2", "youtube:aaaaaaaaaa3"]);
        assert!(gained.iter().all(|t| t.added_at > 0), "put in now, for Date added");
        show_added(&mut page, &list, &gained);
        show_added(&mut other, &list, &gained);
        assert_eq!(uris(&page), ["youtube:aaaaaaaaaa1", "youtube:aaaaaaaaaa2", "youtube:aaaaaaaaaa3"]);
        assert!(other.tracks.is_empty());
        // As the list holds them: what opening it again shows.
        assert_eq!(uris(&page), youtube::extras(&list).iter().map(|t| t.uri.as_str()).collect::<Vec<_>>());
        // Put in again, nothing is gained, and nothing shows twice.
        let again = library::add(&list, vec![song("youtube:aaaaaaaaaa2")]);
        assert!(again.is_empty());
        show_added(&mut page, &list, &[song("youtube:aaaaaaaaaa2")]);
        assert_eq!(page.tracks.len(), 3);
        // One of Spotify's, taken out here and put back: gained, though not added anew.
        let theirs = "37i9dQZF1DXcBWIGoYBM5a".to_owned();
        let listed = song("spotify:track:bbbbbbbbbbbbbbbbbbbbbb");
        crate::lists::keep(&theirs, b"revision", vec![(listed.uri.clone(), 0)]);
        assert!(library::add(&theirs, vec![listed.clone()]).is_empty(), "Spotify lists it already");
        library::remove(&theirs, &listed.uri);
        let back = library::add(&theirs, vec![listed.clone(), song("youtube:aaaaaaaaaa4")]);
        assert_eq!(back.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), [listed.uri.as_str(), "youtube:aaaaaaaaaa4"]);
        assert!(youtube::extras(&theirs).iter().all(|t| t.uri != listed.uri));
        library::delete(&list);
        // Every way of adding goes through `Edit::Add`, which shows them: no page
        // patched beside it (as "Save to" once did, alone).
        let main_src = include_str!("main.rs");
        let edit = &main_src[main_src.find("            Edit::Add(list, songs) => {").unwrap()..main_src.find("            Edit::Remove(id, t) => {").unwrap()];
        assert!(edit.contains("show_added(&mut self.page, &list.id, &gained)") && edit.contains("show_added(fresh, &list.id, &gained)"));
        assert!(!include_str!("saveto.rs").contains("self.page.tracks.push("));
    }

    /// Home's grid and "Jump back in" are made of the lists played from lately as the
    /// library has them now. The history still names a playlist deleted, renamed or
    /// hidden since: a deleted one came back as a tile on Home, a renamed one under
    /// its old name.
    #[test]
    fn home_is_made_of_the_playlists_as_they_are_now() {
        let card = |id: &str, name: &str| Card { id: id.into(), name: name.into(), ..Default::default() };
        let library = [card("own:1", "New name"), card("37i9dQZF1DX0000000000a", "Theirs")];
        let hidden = ["hid".to_owned()];
        // As `jump::back` gives the history: lists and a song, newest first.
        let mut row = vec![(Kind::Playlist, card("own:2", "Deleted")), (Kind::Playlist, card("own:1", "Old name")), (Kind::YtVideo, card("v", "A song")), (Kind::Playlist, card("hid", "Hidden")), (Kind::Album, card("own:2", "An album, whatever its id")), (Kind::Playlist, card("from-a-link", "Played from a link"))];
        row.retain_mut(|(kind, c)| list_as_now(*kind, c, &library, &hidden));
        let grid = home::grid(card("liked", "Liked Songs"), &row, &library, &[]);
        let said = |tiles: &[(Kind, Card)]| tiles.iter().map(|(_, c)| format!("{}={}", c.id, c.name)).collect::<Vec<_>>();
        assert_eq!(said(&grid), ["liked=Liked Songs", "own:1=New name", "own:2=An album, whatever its id", "from-a-link=Played from a link", "37i9dQZF1DX0000000000a=Theirs"]);
        assert_eq!(said(&home::jump_back_in(row, &grid)), ["v=A song"]);
        // Home is made so, and what of it arrives after a change is put right as it lands.
        let src = include_str!("main.rs");
        let code = &src[..src.find("fn home_is_made_of_the_playlists_as_they_are_now()").unwrap()];
        let made = &code[code.find("                    Nav::Home => {").unwrap()..];
        let as_now = made.find("row.retain_mut(|(kind, c)| list_as_now(*kind, c, &playlists, &hidden));").expect("the history's lists as they are now");
        assert!(as_now < made.find("let grid = home::grid(liked_card(), &row, &playlists, &folder_lists);").unwrap());
        assert!(as_now < made.find("let row = home::jump_back_in(row, &grid);").unwrap());
        let page = &code[code.find("                Msg::Page(id, mut page) if id == current => {").unwrap()..];
        assert!(page[..page.find("self.page_offline").unwrap()].contains("lists_as_now(&mut page, &self.playlists, &hidden_ids());"));
        let section = &code[code.find("                Msg::Section(id, s) if id == current => {").unwrap()..];
        assert!(section[..section.find("\n                }\n").unwrap()].contains("lists_as_now(page, &self.playlists, &hidden_ids());"));
    }

    /// Home leads with "Popular this month" for someone who has played nothing: its heading
    /// at once, with a line in place of the songs until they come, and one row of it.
    #[test]
    fn a_newcomers_home_has_what_is_popular_this_month() {
        assert_eq!(POPULAR_NOW, "Popular this month");
        let popular = |cards: Vec<Card>, note: &str| Section { slot: HOME_SLOT_POPULAR, note: note.into(), ..shelf(POPULAR_NOW, Kind::YtVideo, cards) };
        let mut page = Page::default();
        put_section(&mut page, popular(Vec::new(), "Finding"));
        put_section(&mut page, shelf("Scenes right now", Kind::YtList, Vec::new()));
        put_section(&mut page, popular(vec![Card { id: "youtube:popular0001".into(), ..Default::default() }], ""));
        assert_eq!(page.sections.iter().map(|s| (s.title.as_str(), s.cards.len(), s.note.as_str())).collect::<Vec<_>>(), [(POPULAR_NOW, 1, ""), ("Scenes right now", 0, "")]);
        assert!(![SLOT_ARTISTS, SLOT_ALBUMS, SLOT_PLAYLISTS, SLOT_LIBRARY, SLOT_YOUTUBE, SLOT_SOUNDCLOUD].contains(&HOME_SLOT_POPULAR));
    }

    /// The library kept for the next start holds Spotify's own alone. One followed here
    /// (a channel, a profile, an artist of another catalogue) and unfollowed came back on
    /// the next start, offline or before Spotify answered, out of a copy that had
    /// merged them in; and what was hidden since the copy was made came back too.
    #[test]
    fn the_library_kept_holds_spotifys_follows_alone_and_leaves_out_the_hidden() {
        let card = |id: &str| Card { id: id.into(), name: id.to_uppercase(), ..Default::default() };
        let ids = |cards: &[Card]| cards.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let hidden = ["list-hid".to_owned(), "album-hid".to_owned(), "artist-hid".to_owned()];
        // As `Msg::Library` keeps it now.
        let now = serde_json::to_string(&(&[card("list-a"), card("list-hid")], &[card("album-a"), card("album-hid")], &[card("artist-a"), card("artist-hid")], LIBRARY_KEPT)).unwrap();
        let (lists, albums, artists) = library_kept(&now, &hidden).unwrap();
        assert_eq!((ids(&lists), ids(&albums)), (vec!["list-a".to_owned()], vec!["album-a".to_owned()]));
        // Spotify's follows whole (the hidden one is still Spotify's: unfollowing it
        // again must hide it again), shown without the hidden.
        assert_eq!(ids(&artists), ["artist-a", "artist-hid"]);
        assert_eq!(ids(&shown_artists(&artists, &hidden)), ["artist-a"]);
        // As an older version kept it: its artists were the merged list, the ones
        // followed here among them. None of them is taken for Spotify's.
        let old = serde_json::to_string(&(&[card("list-a")], &[card("album-hid"), card("album-a")], &[card("https://www.youtube.com/@unfollowed"), card("artist-a")])).unwrap();
        let (lists, albums, artists) = library_kept(&old, &hidden).unwrap();
        assert_eq!((ids(&lists), ids(&albums)), (vec!["list-a".to_owned()], vec!["album-a".to_owned()]));
        assert!(artists.is_empty());
        assert!(library_kept("not json", &hidden).is_none());
        // What is written is Spotify's list, never the merged one, and it is read back
        // through `library_kept`.
        // (The source above this test: not its own words.)
        let src = include_str!("main.rs");
        let code = &src[..src.find("fn the_library_kept_holds_spotifys_follows_alone_and_leaves_out_the_hidden()").unwrap()];
        assert!(code.contains("serde_json::to_string(&(&self.spotify_lists, &self.spotify_albums, &self.spotify_artists, LIBRARY_KEPT))"));
        // (Nor the merged albums: those saved here are `library`'s to keep too.)
        assert!(!code.contains("&self.spotify_albums, &self.artists)") && !code.contains("&self.albums, &self.artists)") && !code.contains("&self.albums, &self.spotify_artists"));
        assert!(code.contains("(self.spotify_lists, self.spotify_albums, self.spotify_artists) = (spotify_lists, albums, spotify_artists);"));
        assert!(code.contains(".and_then(|s| library_kept(&s, &hidden));"));
        assert!(code.contains("self.artists = library::artists(&shown_artists(&spotify_artists, &hidden));"));
    }

    /// Unfollowing an artist Spotify lists always hides them. Hidden once, followed
    /// again here and unfollowed again, only the follow kept here was ended: Spotify
    /// brought them back on its next answer.
    #[test]
    fn unfollowing_an_artist_spotify_lists_always_hides_them() {
        // Followed here alone (a channel, a profile): the follow ends, nothing hidden.
        assert!(!unfollow_hides(true, false));
        // On Spotify, followed here as well or not: hidden.
        assert!(unfollow_hides(true, true) && unfollow_hides(false, true));
        // (Neither, as before: one the library shows from elsewhere.)
        assert!(unfollow_hides(false, false));
        let src = include_str!("main.rs");
        let code = &src[..src.find("fn the_library_kept_holds_spotifys_follows_alone_and_leaves_out_the_hidden()").unwrap()];
        let follow = &code[code.find("    fn follow_one(&mut self, ctx: &egui::Context, artist: Card, on: bool) {").unwrap()..];
        let follow = &follow[..follow.find("\n    }\n").unwrap()];
        assert!(follow.contains("let on_spotify = self.spotify_artists.iter().any(|a| a.id == artist.id);"));
        assert!(follow.contains("} else if unfollow_hides(here, on_spotify) {\n            self.hide_from_library(ctx, &artist);"));
        // Spotify's list is kept whole, the hidden too, so a hidden artist followed
        // again is still known as Spotify's: before the hidden are left out of what is
        // shown, and not let go of by hiding.
        let got = &code[code.find("                Msg::Library(kind, mut cards) => {").unwrap()..];
        assert!(got.find("self.spotify_artists = cards.clone();").unwrap() < got.find("cards.retain(|c| !hidden.iter().any(|(id, _)| *id == c.id));").unwrap());
        let hide = &code[code.find("    fn hide_from_library(&mut self, ctx: &egui::Context, c: &Card) {").unwrap()..];
        let hide = &hide[..hide.find("\n    }\n").unwrap()];
        assert!(hide.contains("[&mut self.playlists, &mut self.spotify_lists, &mut self.albums, &mut self.spotify_albums, &mut self.artists]") && !hide.contains("&mut self.spotify_artists"));
    }

    /// A playlist made, renamed or deleted: Home, kept ready for five minutes with
    /// the playlists as they were, is let go of (and a load of it going ahead), and
    /// a copy of it shown meanwhile has them as they are now.
    #[test]
    fn home_is_made_again_once_the_playlists_change() {
        let card = |id: &str, name: &str| Card { id: id.into(), name: name.into(), ..Default::default() };
        let mut ready = std::collections::HashMap::from([("home".to_owned(), (Instant::now(), Page::default())), ("album-x".to_owned(), (Instant::now(), Page::default()))]);
        let mut ahead = std::collections::HashMap::from([(7u64, ("home".to_owned(), Page::default())), (9u64, ("artist-a".to_owned(), Page::default()))]);
        assert_eq!(forget_ready(&mut ready, &mut ahead, "home"), [7]);
        assert!(!ready.contains_key("home") && ready.contains_key("album-x"));
        assert!(!ahead.contains_key(&7) && ahead.contains_key(&9));
        assert!(forget_ready(&mut ready, &mut ahead, "home").is_empty());

        // The library now: one renamed, one of Spotify's; "own:2" deleted, "hid" hidden.
        let library = [card("own:1", "New name"), card("37i9dQZF1DX0000000000a", "Theirs")];
        let hidden = ["hid".to_owned()];
        let mut page = Page {
            tiles: vec![(Kind::Liked, card("liked", "Liked Songs")), (Kind::Playlist, card("own:1", "Old name")), (Kind::Playlist, card("own:2", "Deleted")), (Kind::Playlist, card("hid", "Hidden")), (Kind::Playlist, card("from-a-link", "Played from a link")), (Kind::Album, card("own:2", "An album, whatever its id"))],
            sections: vec![
                shelf("Local & imported", Kind::Playlist, vec![card("own:2", "Deleted"), card("own:1", "Old name")]),
                Section { kinds: vec![Kind::Album, Kind::Playlist, Kind::YtVideo, Kind::Playlist], ..shelf("Jump back in", Kind::Album, vec![card("a", "Album"), card("own:2", "Deleted"), card("v", "Video"), card("own:1", "Old name")]) },
                shelf("Albums", Kind::Album, vec![card("own:2", "Not a playlist")]),
            ],
            ..Default::default()
        };
        lists_as_now(&mut page, &library, &hidden);
        let said = |cards: &[Card]| cards.iter().map(|c| format!("{}={}", c.id, c.name)).collect::<Vec<_>>();
        assert_eq!(said(&page.tiles.iter().map(|(_, c)| c.clone()).collect::<Vec<_>>()), ["liked=Liked Songs", "own:1=New name", "from-a-link=Played from a link", "own:2=An album, whatever its id"]);
        assert_eq!(said(&page.sections[0].cards), ["own:1=New name"]);
        // A row of several kinds keeps each card's own kind in step.
        assert_eq!(said(&page.sections[1].cards), ["a=Album", "v=Video", "own:1=New name"]);
        assert!(page.sections[1].kinds == [Kind::Album, Kind::YtVideo, Kind::Playlist]);
        assert_eq!(page.sections[2].cards.len(), 1);

        // A playlist deleted from its own page: Home is opened once it is gone, not
        // before (when it was made, and kept, with the playlist still in it).
        let main_src = include_str!("main.rs");
        let delete = &main_src[main_src.find("            Edit::Delete(id) => {").unwrap()..main_src.find("    fn lists_changed(&mut self) {").unwrap()];
        let (gone, told, left) = (delete.find("library::delete(&id);").unwrap(), delete.rfind("self.lists_changed();").unwrap(), delete.rfind("self.go(ctx, Nav::Home);").unwrap());
        assert!(gone < told && told < left, "Home is opened after the playlist is gone and its kept copy let go of");
    }

    /// One of Spotify's playlists taken out of the library from the sidebar while its
    /// page is open: the page is left, as a deleted playlist's is. An album's or an
    /// artist's page, or another playlist's, stays.
    #[test]
    fn a_playlist_taken_out_of_the_library_is_not_left_on_screen() {
        let card = |id: &str| Card { id: id.into(), ..Default::default() };
        let theirs = "37i9dQZF1DX0000000000a";
        assert!(shows_list(Some(&Nav::Playlist(card(theirs))), Some(theirs), theirs));
        // (Still loading: the page does not say whose it is yet.)
        assert!(shows_list(Some(&Nav::Playlist(card(theirs))), None, theirs));
        assert!(!shows_list(Some(&Nav::Playlist(card("37i9dQZF1DX0000000000b"))), Some("37i9dQZF1DX0000000000b"), theirs));
        assert!(!shows_list(Some(&Nav::Album(theirs.into())), None, theirs));
        assert!(!shows_list(Some(&Nav::artist(card(theirs))), None, theirs));
        assert!(!shows_list(Some(&Nav::Home), None, theirs) && !shows_list(None, None, theirs));
        // `hide_from_library` is what every way of taking one out comes to (the
        // sidebar's menu, the page's, `Edit::Delete`): it leaves the page itself.
        let main_src = include_str!("main.rs");
        let hide = &main_src[main_src.find("    fn hide_from_library(&mut self, ctx: &egui::Context, c: &Card) {").unwrap()..];
        let hide = &hide[..hide.find("\n    }\n").unwrap()];
        assert!(hide.contains("if shows_list(self.nav.as_ref(), self.page.playlist_id.as_deref(), &c.id) {\n            self.go(ctx, Nav::Home);"));
        // The page's own "Remove from your library" (a playlist gone from Spotify) is
        // asked only from that playlist's page, so it leaves it to that: Home once.
        let views_src = include_str!("views.rs");
        let views_code = &views_src[..views_src.find("#[cfg(test)]").unwrap()];
        assert_eq!(views_code.matches("Act::Remove(c.clone())").count(), 1, "asked from one place: the open playlist's page");
        assert!(views_code.contains("Some(Nav::Playlist(c)) if self.page_error.as_deref() == Some(crate::PLAYLIST_GONE) => {"));
        assert!(views_code.contains("Some(Act::Remove(c)) => self.hide_from_library(&ctx, &c),"));
    }

    /// A page as fetched, or as kept from last time, is the page as it was: what was
    /// changed here since (a song unliked or taken out, the playlist renamed, a song
    /// put into it) is laid over it, not undone by it.
    #[test]
    fn a_fresh_or_kept_page_does_not_undo_what_was_changed_here() {
        crate::store::test_profile();
        let none = std::collections::HashSet::new();
        // Liked Songs: one unliked here stays out.
        let unliked = std::collections::HashSet::from(["spotify:track:unliked0000000000000".to_owned()]);
        let mut liked = Page { tracks: vec![song("spotify:track:kept000000000000000000"), song("spotify:track:unliked0000000000000")], ..Default::default() };
        as_changed_here(&mut liked, Some(&Nav::Liked), &[], &unliked);
        assert_eq!(uris(&liked), ["spotify:track:kept000000000000000000"]);

        // One of Spotify's playlists, in the library: renamed here, a song taken out
        // and one put in while it loaded (so on the page, and arrived with the rest).
        let theirs = "37i9dQZF1DXcBWIGoYBM6b".to_owned();
        let (a, b, x) = (song("spotify:track:aaaaaaaaaaaaaaaaaaaa6b"), song("spotify:track:bbbbbbbbbbbbbbbbbbbb6b"), song("youtube:xxxxxxxxx6b"));
        crate::lists::keep(&theirs, b"revision", vec![(a.uri.clone(), 0), (b.uri.clone(), 0)]);
        library::remove(&theirs, &a.uri);
        library::rename(&theirs, "Named here");
        library::add(&theirs, vec![x.clone()]);
        let from_spotify = [Card { id: theirs.clone(), name: "Spotify's name".into(), ..Default::default() }];
        let playlists = library::playlists(&from_spotify);
        let nav = Nav::Playlist(from_spotify[0].clone());
        let fetched = |tracks: Vec<Track>, mine: bool| Page { title: "Spotify's name".into(), playlist_id: mine.then(|| theirs.clone()), tracks, ..Default::default() };
        let mut page = fetched(vec![x.clone(), a.clone(), b.clone(), x.clone()], true);
        as_changed_here(&mut page, Some(&nav), &playlists, &none);
        assert_eq!((page.title.as_str(), uris(&page)), ("Named here", vec![x.uri.as_str(), b.uri.as_str()]));
        // As kept before the song was put in: it is there, last.
        let mut kept = fetched(vec![a.clone(), b.clone()], true);
        as_changed_here(&mut kept, Some(&nav), &playlists, &none);
        assert_eq!(uris(&kept), [b.uri.as_str(), x.uri.as_str()]);
        // Twice over changes nothing more.
        as_changed_here(&mut kept, Some(&nav), &playlists, &none);
        assert_eq!(uris(&kept), [b.uri.as_str(), x.uri.as_str()]);
        // Not the library's (opened from a link): only what was taken out stays out.
        let mut linked = fetched(vec![a.clone(), b.clone()], false);
        as_changed_here(&mut linked, Some(&nav), &playlists, &none);
        assert_eq!((linked.title.as_str(), uris(&linked)), ("Spotify's name", vec![b.uri.as_str()]));

        // A playlist made here holds what is kept here, no more: a copy from before
        // a song was taken out doesn't bring it back, and emptied it shows empty.
        let made = library::create("Made here").id;
        let (p, q, r) = (song("youtube:ppppppppp6b"), song("youtube:qqqqqqqqq6b"), song("youtube:rrrrrrrrr6b"));
        library::add(&made, vec![p.clone(), r.clone(), q.clone()]);
        library::remove(&made, &r.uri);
        let own = Nav::Playlist(Card { id: made.clone(), name: "Made here".into(), ..Default::default() });
        let mut page = Page { playlist_id: Some(made.clone()), tracks: vec![p.clone(), r.clone(), q.clone()], ..Default::default() };
        as_changed_here(&mut page, Some(&own), &library::playlists(&[]), &none);
        assert_eq!(uris(&page), [p.uri.as_str(), q.uri.as_str()]);
        library::remove(&made, &p.uri);
        library::remove(&made, &q.uri);
        as_changed_here(&mut page, Some(&own), &library::playlists(&[]), &none);
        assert!(page.tracks.is_empty());
        // And that is kept: the copy on disk was otherwise its old songs for good.
        assert!(worth_keeping(&page));
        assert!(worth_keeping(&Page { tracks: vec![p.clone()], ..Default::default() }));
        // (Any other page come back blank is one that couldn't be read: not kept.)
        assert!(!worth_keeping(&Page::default()) && !worth_keeping(&fetched(Vec::new(), true)));
        library::delete(&made);

        // Both ways a page as it was reaches the screen go through it.
        let main_src = include_str!("main.rs");
        let code = &main_src[..main_src.find("mod turned_down_sign_in").unwrap()];
        assert_eq!(code.matches("as_changed_here(&mut self.page, self.nav.as_ref(), &self.playlists, &self.unliked);").count(), 1, "when the fresh page is done");
        assert_eq!(code.matches("as_changed_here(&mut page, self.nav.as_ref(), &self.playlists, &self.unliked);").count(), 1, "when the kept copy is shown");
    }

    /// Songs a playlist holds already aren't said to be added to it: the toast counts
    /// what it gained, not what was asked.
    #[test]
    fn adding_says_how_many_the_playlist_gained() {
        crate::store::test_profile();
        let list = library::create("Says the truth").id;
        let said = |songs: Vec<Track>| added_said(library::add(&list, songs).len(), "Says the truth");
        assert_eq!(said(vec![song("youtube:said0000001")]), "Added to \"Says the truth\"");
        assert_eq!(said(vec![song("youtube:said0000001")]), "Already in \"Says the truth\"");
        // Three asked, one of them held and one twice: one gained.
        assert_eq!(said(vec![song("youtube:said0000001"), song("youtube:said0000002"), song("youtube:said0000002")]), "Added to \"Says the truth\"");
        assert_eq!(said(vec![song("youtube:said0000003"), song("youtube:said0000004"), song("youtube:said0000001")]), "Added 2 songs to \"Says the truth\"");
        library::delete(&list);
        let main_src = include_str!("main.rs");
        let edit = &main_src[main_src.find("            Edit::Add(list, songs) => {").unwrap()..main_src.find("            Edit::Remove(id, t) => {").unwrap()];
        assert!(edit.contains("added_said(gained.len(), &list.name)") && !edit.contains("songs.len()"));
    }

    /// A song liked while Liked Songs is open shows there at once, first (the newest),
    /// and once; unliked, it goes.
    #[test]
    fn a_song_liked_shows_first_on_liked_songs_at_once() {
        let mut page = Page { tracks: vec![song("spotify:track:a"), song("youtube:bbbbbbbbbbb")], ..Default::default() };
        let before = now_secs();
        show_liked(&mut page, &song("youtube:ccccccccccc"), true);
        assert_eq!(uris(&page), ["youtube:ccccccccccc", "spotify:track:a", "youtube:bbbbbbbbbbb"]);
        assert!(page.tracks[0].added_at >= before, "liked now, for Date added");
        // Liked again (one unliked and put back): once, and first again.
        show_liked(&mut page, &song("youtube:bbbbbbbbbbb"), true);
        assert_eq!(uris(&page), ["youtube:bbbbbbbbbbb", "youtube:ccccccccccc", "spotify:track:a"]);
        show_liked(&mut page, &song("youtube:ccccccccccc"), false);
        assert_eq!(uris(&page), ["youtube:bbbbbbbbbbb", "spotify:track:a"]);
        // `set_liked` shows both ways, on the page and on the copy loading behind it.
        let main_src = include_str!("main.rs");
        let set = &main_src[main_src.find("    fn set_liked(&mut self, track: Track, on: bool) {").unwrap()..];
        let set = &set[..set.find("\n    }\n").unwrap()];
        assert!(set.contains("show_liked(&mut self.page, &track, on)") && set.contains("show_liked(fresh, &track, on)"));
    }
}
