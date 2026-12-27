//! What can be done with a song, in one place: each action's icon, words and hint, and
//! the order a song's menu lists them in. Every song's right-click menu and ⋯ button,
//! wherever the song is shown (a playlist, an album, Liked Songs, a search, Dig, a
//! radio, For You, Recent, the queue, the party's queue, Now Playing, the player bar),
//! is built here, and so is the heart beside a song: a heart, a Not interested or an
//! Add to queue looks the same, sits in the same spot and does the same everywhere.

use crate::api::Track;
use crate::theme::pal;
use eframe::egui::{self, AtomExt, Rect, RichText, Ui, vec2};

/// The heart: a song is in Liked Songs (filled), or can be put there (outline).
pub const HEART: &str = "\u{f004}";
pub const HEART_OUTLINE: &str = "\u{f08a}";
/// Everything else that can be done with a song, at the end of its row.
pub const MORE: &str = "\u{f141}";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SongAction {
    AddToQueue,
    PlayNext,
    Radio,
    /// A menu of its own: the listener's playlists, and a new one.
    AddToPlaylist,
    Like,
    Unlike,
    GoToArtist,
    GoToAlbum,
    /// For every streamed song not already liked, wherever it is listed.
    NotInterested,
    Share,
    OpenOnSoundCloud,
    WrongVersion,
    /// A menu of its own: the kinds of file.
    Download,
    // What the place it is listed in offers:
    RemoveFromPlaylist,
    RemoveFromQueue,
    RemoveFromRecent,
    // A file of the listener's own (nothing here changes the file itself):
    EditDetails,
    ChangeCover,
    RemoveCover,
    LocateFile,
    ShowInFolder,
    UseAnotherFile,
}

use SongAction::*;

impl SongAction {
    pub fn icon(self) -> &'static str {
        match self {
            // The queue's own icon: the list it goes into.
            AddToQueue => "\u{f03a}",
            // To the top of what's to come.
            PlayNext => "\u{f062}",
            Radio => "\u{f0439}",
            AddToPlaylist => "\u{f0412}",
            // The song as it is now, as beside it in its row.
            Like => HEART_OUTLINE,
            Unlike => HEART,
            GoToArtist => crate::theme::icons().user,
            GoToAlbum => crate::theme::icons().album,
            NotInterested => "\u{f05e}",
            Share => "\u{f0c1}",
            OpenOnSoundCloud => "\u{f1be}",
            // Another source for the same song.
            WrongVersion | UseAnotherFile => "\u{f0ec}",
            Download => "\u{f019}",
            RemoveFromPlaylist | RemoveFromQueue | RemoveFromRecent | RemoveCover => "\u{f00d}",
            EditDetails => "\u{f040}",
            ChangeCover => "\u{f03e}",
            LocateFile => "\u{f041}",
            ShowInFolder => "\u{f07c}",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AddToQueue => "Add to queue",
            PlayNext => "Play next",
            Radio => "Go to song radio",
            AddToPlaylist => "Add to playlist",
            Like => "Save to Liked Songs",
            Unlike => "Remove from Liked Songs",
            GoToArtist => "Go to artist",
            GoToAlbum => "Go to album",
            NotInterested => "Not interested",
            Share => "Share",
            OpenOnSoundCloud => "Open on SoundCloud",
            WrongVersion => "Wrong version? Choose another",
            Download => "Download",
            RemoveFromPlaylist => "Remove from this playlist",
            RemoveFromQueue => "Remove from queue",
            RemoveFromRecent => "Remove from Recent",
            EditDetails => "Edit details\u{2026}",
            ChangeCover => "Change cover\u{2026}",
            RemoveCover => "Remove cover",
            LocateFile => "Locate file\u{2026}",
            ShowInFolder => "Show in folder",
            UseAnotherFile => "Use another file\u{2026}",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            AddToQueue => "After the songs you queued before it",
            PlayNext => "Right after the song playing",
            Radio => "Songs like this one, it first",
            NotInterested => "Takes it away and stops suggesting it, or songs much like it",
            Share => "Copies a link to this song: it plays in a friend's noobify, or opens on Spotify, YouTube and the like",
            WrongVersion => "Shows the uploads this song could play from. The one you pick is remembered for good",
            EditDetails => "Its title, artist and album as shown in noobify. The file itself isn't changed",
            ChangeCover => "Pick a picture. It's kept by noobify, so it stays if the file moves",
            RemoveCover => "Goes back to no cover, and one is looked for again by its artist and title",
            LocateFile => "Point noobify at where the file is now",
            ShowInFolder => "Opens the folder the file is in",
            UseAnotherFile => "Plays this song from another file (a better copy, say), keeping its name, cover and place in playlists",
            _ => "",
        }
    }
}

/// What a song's menu needs to know of the song itself.
#[derive(Clone, Copy, Default)]
pub struct Song {
    pub liked: bool,
    pub local: bool,
    /// A local song whose file isn't where it was.
    pub missing: bool,
    /// A local song given a cover here, or that found one.
    pub own_cover: bool,
    pub artists: bool,
    pub album: bool,
    pub soundcloud: bool,
    /// Whether it has other uploads to play from.
    pub versions: bool,
    /// Whether it has a link to share (`share::song_link`): never a file of one's own.
    pub link: bool,
}

impl Song {
    pub fn of(t: &Track, liked: bool) -> Song {
        let local = crate::local::is_local(&t.uri);
        Song {
            liked,
            local,
            missing: local && crate::local::missing(&t.uri),
            own_cover: local && crate::local::entry(&t.uri).is_some_and(|e| e.cover.is_some() || e.art.is_some()),
            artists: !t.artists.is_empty(),
            // (An upload's album is looked up when asked for; a file's isn't known.)
            album: !(local && t.album.is_empty()),
            soundcloud: crate::youtube::sound_link(&t.uri).is_some(),
            versions: !local && crate::youtube::can_pick(t),
            link: crate::share::song_link(t).is_some(),
        }
    }
}

/// Where a song is listed, as far as its menu is concerned.
#[derive(Clone, Copy, Default, Debug)]
pub struct Place<'a> {
    /// The playlist it is in, when it can be taken out of it.
    pub playlist: Option<&'a str>,
    /// Its place in the queue, when it can be taken out of it.
    pub queued: Option<usize>,
    /// The queue is the party's (its place there, with `queued`): what's done to it
    /// is asked of the host.
    pub party: bool,
    pub recent: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    Do(SongAction),
    Line,
}

/// A song's menu, in its one order: listening (now-ish, later, more like it), keeping,
/// going to, telling and sharing; then, set apart, what the song itself has (another
/// place it's on, another version, a copy as a file), what the place it's listed in
/// offers, and what a file of the listener's own offers.
pub fn menu(song: &Song, place: &Place) -> Vec<Entry> {
    let when = |on: bool, a: SongAction| on.then_some(a);
    let groups: [Vec<Option<SongAction>>; 7] = [
        vec![Some(AddToQueue), Some(PlayNext), Some(Radio)],
        vec![Some(AddToPlaylist), Some(if song.liked { Unlike } else { Like })],
        vec![when(song.artists, GoToArtist), when(song.album, GoToAlbum)],
        vec![when(!song.liked && !song.local, NotInterested), when(song.link, Share)],
        vec![when(song.soundcloud, OpenOnSoundCloud), when(song.versions, WrongVersion), when(!song.local, Download)],
        vec![when(place.playlist.is_some(), RemoveFromPlaylist), when(place.queued.is_some(), RemoveFromQueue), when(place.recent, RemoveFromRecent)],
        vec![
            when(song.local, EditDetails),
            when(song.local, ChangeCover),
            when(song.own_cover, RemoveCover),
            when(song.missing, LocateFile),
            when(song.local && !song.missing, ShowInFolder),
            when(song.local && !song.missing, UseAnotherFile),
        ],
    ];
    let mut out = Vec::new();
    for group in groups {
        let group: Vec<Entry> = group.into_iter().flatten().map(Entry::Do).collect();
        if group.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(Entry::Line);
        }
        out.extend(group);
    }
    out
}

/// The icon at the start of a menu line, all in one column.
fn icon_atom(a: SongAction) -> egui::Atom<'static> {
    RichText::new(a.icon()).size(13.0).color(pal().dim).atom_size(vec2(18.0, 14.0))
}

/// One line of a song's menu: its icon, then its words.
/// Offline (see `net`), a line whose answer has to come from the internet (a song's
/// radio, its other uploads) is shown greyed, saying so.
pub fn item(ui: &mut Ui, a: SongAction) -> egui::Response {
    if matches!(a, Radio | WrongVersion) && !crate::net::up() {
        return ui.add_enabled(false, egui::Button::new((icon_atom(a), a.label()))).on_disabled_hover_text(crate::net::NEEDS);
    }
    let resp = ui.add(egui::Button::new((icon_atom(a), a.label())));
    if a.hint().is_empty() { resp } else { resp.on_hover_text(a.hint()) }
}

/// A line of a song's menu that opens a menu of its own (Add to playlist, Download).
/// A click inside it (its find box, the box's `×`, its scrollbar) leaves it open: only
/// a click outside closes it, or picking a line, which closes it itself (`ui.close()`).
pub fn submenu<R>(ui: &mut Ui, a: SongAction, contents: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    egui::containers::menu::SubMenuButton::new((icon_atom(a), a.label())).config(sticky_menu()).ui(ui, contents).1.map(|r| r.inner)
}

/// The menu set for a submenu that holds more than buttons (a find box, a scrollbar),
/// so clicking those doesn't close it.
pub fn sticky_menu() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// The same line for something that isn't a song (a crate, an artist) told about the
/// way a song is: Not interested in it.
pub fn item_for(ui: &mut Ui, a: SongAction, label: &str, hint: &str) -> egui::Response {
    let resp = ui.add(egui::Button::new((icon_atom(a), label)));
    if hint.is_empty() { resp } else { resp.on_hover_text(hint) }
}

/// A control's id among the row's (`what`, then what tells the row apart).
fn key(what: &str, id: impl std::hash::Hash) -> String {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    format!("{what}-{:x}", h.finish())
}

/// What the heart was asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HeartDo {
    /// Into Liked Songs, or out of them.
    Toggle,
    /// "Save to": Liked Songs and the playlists, ticked where it is (see `saveto`).
    SaveTo,
}

/// The heart beside a song, the same in every row, the player bar and Now Playing:
/// filled while the song is in Liked Songs, an outline (only while `shown`, say the row
/// is hovered) when it isn't. A click puts it in or takes it out; a right-click opens
/// "Save to".
/// `keys`: the shortcut that does the same, said in its hint.
pub fn heart(ui: &Ui, rect: Rect, id: impl std::hash::Hash, liked: bool, shown: bool, size: f32, keys: Option<crate::keys::Act>) -> Option<HeartDo> {
    if !liked && !shown {
        return None;
    }
    let p = pal();
    let hint = if liked { "In Liked Songs: click to take it out. Right-click to choose playlists" } else { "Save to Liked Songs. Right-click to choose playlists" };
    let hint = keys.map_or(hint.to_owned(), |k| crate::keys::hint(hint, k));
    let resp = crate::views::ctl_at(ui, rect, &key("heart", id), if liked { HEART } else { HEART_OUTLINE }, size, if liked { p.accent } else { p.dim }, &hint);
    if resp.clicked() {
        Some(HeartDo::Toggle)
    } else if resp.secondary_clicked() {
        Some(HeartDo::SaveTo)
    } else {
        None
    }
}

/// Whether the menu of the row's ⋯ (see `more`) is open.
pub fn more_open(ui: &Ui, id: impl std::hash::Hash) -> bool {
    let button = ui.scope_id().with(key("more", id));
    egui::Popup::is_id_open(ui.ctx(), button.with("popup"))
}

/// The ⋯ at the end of a song's row, there while `shown` (the row hovered) or its
/// menu is open: the song's menu, the same as on a right-click.
pub fn more(ui: &Ui, rect: Rect, id: impl std::hash::Hash + Copy, shown: bool, menu: impl FnOnce(&mut Ui)) {
    more_of(ui, rect, id, shown, "More: everything that can be done with this song", menu);
}

/// The same ⋯ for what isn't a song (an artist or an album listened to), saying
/// `hint`: its own short menu.
pub fn more_of(ui: &Ui, rect: Rect, id: impl std::hash::Hash + Copy, shown: bool, hint: &str, menu: impl FnOnce(&mut Ui)) {
    if !shown && !more_open(ui, id) {
        return;
    }
    let button = crate::views::ctl_at(ui, rect, &key("more", id), MORE, 14.0, pal().dim, hint);
    egui::Popup::menu(&button).show(menu);
}

/// One of a row's own buttons (Remove from queue, Not interested…), as its menu has it.
pub fn quick(ui: &Ui, rect: Rect, id: impl std::hash::Hash, a: SongAction) -> egui::Response {
    crate::views::ctl_at(ui, rect, &key("quick", id), a.icon(), 14.0, pal().dim, a.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(song: &Song, place: &Place) -> Vec<Option<SongAction>> {
        menu(song, place).into_iter().map(|e| match e {
            Entry::Do(a) => Some(a),
            Entry::Line => None,
        }).collect()
    }

    const STREAMED: Song = Song { liked: false, local: false, missing: false, own_cover: false, artists: true, album: true, soundcloud: false, versions: true, link: true };

    #[test]
    fn a_songs_menu_is_in_the_same_order_wherever_it_is() {
        let n = None;
        // A playlist's song.
        let place = Place { playlist: Some("own:1"), ..Default::default() };
        assert_eq!(actions(&STREAMED, &place), [
            Some(AddToQueue), Some(PlayNext), Some(Radio), n,
            Some(AddToPlaylist), Some(Like), n,
            Some(GoToArtist), Some(GoToAlbum), n,
            Some(NotInterested), Some(Share), n,
            Some(WrongVersion), Some(Download), n,
            Some(RemoveFromPlaylist),
        ]);
        // Dig's, liked: the heart filled, and no Not interested for what is liked.
        let dug = Song { liked: true, ..STREAMED };
        assert_eq!(actions(&dug, &Place::default()), [
            Some(AddToQueue), Some(PlayNext), Some(Radio), n,
            Some(AddToPlaylist), Some(Unlike), n,
            Some(GoToArtist), Some(GoToAlbum), n,
            Some(Share), n,
            Some(WrongVersion), Some(Download),
        ]);
        // The queue's own pick: the queue's Remove after the rest.
        assert_eq!(actions(&STREAMED, &Place { queued: Some(3), ..Default::default() })[10..], [
            Some(NotInterested), Some(Share), n,
            Some(WrongVersion), Some(Download), n,
            Some(RemoveFromQueue),
        ]);
        // Recent, a SoundCloud upload.
        let sc = Song { soundcloud: true, ..STREAMED };
        assert_eq!(actions(&sc, &Place { recent: true, ..Default::default() })[13..], [Some(OpenOnSoundCloud), Some(WrongVersion), Some(Download), n, Some(RemoveFromRecent)]);
        // A file of the listener's own, in a playlist: nothing to share or download,
        // and the file's own after the playlist's.
        let file = Song { local: true, own_cover: true, album: false, versions: false, link: false, ..STREAMED };
        assert_eq!(actions(&file, &place), [
            Some(AddToQueue), Some(PlayNext), Some(Radio), n,
            Some(AddToPlaylist), Some(Like), n,
            Some(GoToArtist), n,
            Some(RemoveFromPlaylist), n,
            Some(EditDetails), Some(ChangeCover), Some(RemoveCover), Some(ShowInFolder), Some(UseAnotherFile),
        ]);
        let gone = Song { missing: true, own_cover: false, ..file };
        assert_eq!(actions(&gone, &Place::default()).last(), Some(&Some(LocateFile)));
    }

    #[test]
    fn not_interested_is_on_every_streamed_song_not_liked_wherever_it_is() {
        let places = [
            Place::default(),
            Place { playlist: Some("own:1"), ..Default::default() },
            Place { queued: Some(0), ..Default::default() },
            Place { recent: true, ..Default::default() },
            Place { party: true, queued: Some(2), ..Default::default() },
        ];
        for place in places {
            assert!(actions(&STREAMED, &place).contains(&Some(NotInterested)), "missing at {place:?}");
            assert!(!actions(&Song { liked: true, ..STREAMED }, &place).contains(&Some(NotInterested)), "liked at {place:?}");
            assert!(!actions(&Song { local: true, ..STREAMED }, &place).contains(&Some(NotInterested)), "file at {place:?}");
        }
    }

    #[test]
    fn the_first_three_are_the_same_for_every_song() {
        for song in [STREAMED, Song { local: true, ..STREAMED }, Song { artists: false, album: false, ..Song::default() }] {
            for place in [Place::default(), Place { queued: Some(0), ..Default::default() }, Place { recent: true, ..Default::default() }] {
                assert_eq!(actions(&song, &place)[..4], [Some(AddToQueue), Some(PlayNext), Some(Radio), None]);
                // Never two lines together, nor one at either end.
                let m = actions(&song, &place);
                assert!(m.first().unwrap().is_some() && m.last().unwrap().is_some() && !m.windows(2).any(|w| w == [None, None]));
            }
        }
    }

    #[test]
    fn every_action_has_its_own_words() {
        let all = [
            AddToQueue, PlayNext, Radio, AddToPlaylist, Like, Unlike, GoToArtist, GoToAlbum, NotInterested, Share, OpenOnSoundCloud, WrongVersion, Download,
            RemoveFromPlaylist, RemoveFromQueue, RemoveFromRecent, EditDetails, ChangeCover, RemoveCover, LocateFile, ShowInFolder, UseAnotherFile,
        ];
        let mut labels: Vec<&str> = all.iter().map(|a| a.label()).collect();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), all.len());
        assert!(all.iter().all(|a| !a.icon().is_empty()));
    }

    /// Song actions are drawn only from here: none of their words or icons is written
    /// out anywhere else, where it could come to look or work differently.
    #[test]
    fn no_song_action_is_drawn_outside_the_registry() {
        let words = ["\"Add to queue\"", "\"Play next\"", "\"Go to song radio\"", "\"Not interested\"", "\"Go to artist\"", "\"Go to album\"", "\"Add to playlist", "\"Remove from queue\"", "\"Save to your library\""];
        let glyphs = ["\\u{f004}", "\\u{f08a}", "\\u{f05e}", "\\u{f141}", "\\u{f0412}", "\\u{f0439}"];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            // (Settings' list of what was marked Not interested is headed so.)
            if !name.ends_with(".rs") || name == "songs.rs" {
                continue;
            }
            seen += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate() {
                if line.trim_start().starts_with("//") || name == "settings.rs" && line.contains("e(Row::NotInterested, Tab::Library, \"Not interested\"") {
                    continue;
                }
                for w in words.iter().chain(&glyphs) {
                    assert!(!line.contains(w), "{name}:{}: {w} belongs to `songs`: {line}", n + 1);
                }
                // A "+" button that queues a song.
                assert!(!(line.contains("\"+\"") && line.to_lowercase().contains("queue")), "{name}:{}: a song is queued by `songs`' own icon: {line}", n + 1);
            }
        }
        assert!(seen > 20);
    }
}
